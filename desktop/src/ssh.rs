use crate::ssh_settings::{self, Auth, Settings};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::backend::{self, Result};

#[derive(Clone, Debug)]
pub struct Host {
    settings: Settings,
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: u16,
    pub host_key_alias: Option<String>,
    pub known_hosts: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub host: Host,
    pub arch: String,
    pub existing: bool,
    pub version: Option<String>,
}

pub struct HostKeys {
    pub host: Host,
    pub lines: String,
    pub fingerprints: String,
}

#[derive(Clone)]
pub struct Setup {
    pub check: Check,
    pub public_host: String,
    pub tunnel: String,
    pub ports: String,
    pub replace: bool,
}

fn output(command: Command, input: Option<File>, seconds: u64) -> Result<String> {
    command_output(command, input, seconds, false)
}

fn command_output(
    mut command: Command,
    input: Option<File>,
    seconds: u64,
    key_lookup: bool,
) -> Result<String> {
    // File-backed output prevents a full pipe from deadlocking the UI worker.
    let stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    command.stdin(input.map_or_else(Stdio::null, Stdio::from));
    command
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("Could not start the selected SSH client or helper: {err}"))?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The SSH operation timed out. Check the server and retry. If installation had started, check its service before retrying.".into());
        }
        thread::sleep(Duration::from_millis(50));
    };
    fn read(mut file: File) -> Result<String> {
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        file.take(64 * 1024).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    let out = read(stdout)?;
    let err = read(stderr)?;
    // ssh-keygen -F reports a missing entry with a silent exit 1.
    if key_lookup && status.code() == Some(1) && out.is_empty() && err.is_empty() {
        return Ok(String::new());
    }
    if !status.success() || (key_lookup && (!err.is_empty() || out.trim().is_empty())) {
        return Err(format!(
            "SSH setup failed: {}",
            if err.trim().is_empty() {
                out.trim()
            } else {
                err.trim()
            }
        )
        .into());
    }
    Ok(out)
}

fn valid_target(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && value.len() <= 255
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-@[]:".contains(c))
}

fn ssh_config_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escape = false;
    for c in line.chars() {
        if escape {
            word.push(c);
            escape = false;
            continue;
        }
        if c == '\\' {
            escape = true;
            continue;
        }
        if quote == Some(c) {
            quote = None;
            continue;
        }
        if quote.is_none() {
            if c == '#' {
                break;
            }
            if c == '\'' || c == '"' {
                quote = Some(c);
                continue;
            }
            if c.is_whitespace() || c == '=' {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                continue;
            }
        }
        word.push(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn aliases(
    path: &Path,
    ssh_dir: &Path,
    depth: usize,
    seen: &mut BTreeSet<PathBuf>,
    names: &mut BTreeSet<String>,
) -> Result<()> {
    if depth > 12 || !seen.insert(path.to_path_buf()) {
        return Ok(());
    }
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    for line in contents.lines() {
        let words = ssh_config_words(line);
        let Some(key) = words.first() else {
            continue;
        };
        if key.eq_ignore_ascii_case("host") {
            names.extend(words[1..].iter().filter(|v| valid_target(v)).cloned());
        } else if key.eq_ignore_ascii_case("include") {
            for pattern in &words[1..] {
                let path = if let Some(rest) = pattern.strip_prefix("~/") {
                    dirs::home_dir()
                        .ok_or("Cannot locate the home directory.")?
                        .join(rest)
                } else if Path::new(pattern).is_absolute() {
                    PathBuf::from(pattern)
                } else {
                    ssh_dir.join(pattern)
                };
                for entry in glob::glob(path.to_str().ok_or("SSH config paths must be UTF-8.")?)? {
                    aliases(&entry?, ssh_dir, depth + 1, seen, names)?;
                }
            }
        }
    }
    Ok(())
}

pub fn discover() -> Result<Vec<String>> {
    let home = dirs::home_dir().ok_or("Cannot locate your SSH configuration.")?;
    let ssh = home.join(".ssh");
    let mut names = BTreeSet::new();
    let mut seen = BTreeSet::new();
    aliases(&ssh.join("config"), &ssh, 0, &mut seen, &mut names)?;
    #[cfg(unix)]
    aliases(
        Path::new("/etc/ssh/ssh_config"),
        Path::new("/etc/ssh"),
        0,
        &mut seen,
        &mut names,
    )?;
    Ok(names.into_iter().collect())
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

fn is_path_start(token: &str) -> bool {
    token.starts_with('/')
        || token.starts_with("~/")
        || token.starts_with("~\\")
        || token.eq_ignore_ascii_case("none")
        || (token.len() >= 3
            && token.as_bytes()[0].is_ascii_alphabetic()
            && token.as_bytes()[1] == b':'
            && matches!(token.as_bytes()[2], b'/' | b'\\'))
}

fn split_known_hosts_tokens(value: &str) -> Vec<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut starts = Vec::new();
    let mut idx = 0;
    let bytes = trimmed.as_bytes();
    while idx < bytes.len() {
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() {
            break;
        }
        let word_start = idx;
        while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        let word = &trimmed[word_start..idx];
        if starts.is_empty() || is_path_start(word) {
            starts.push(word_start);
        }
    }
    let mut paths = Vec::with_capacity(starts.len());
    for i in 0..starts.len() {
        let end = starts.get(i + 1).copied().unwrap_or(trimmed.len());
        let part = trimmed[starts[i]..end].trim();
        if !part.is_empty() && !part.eq_ignore_ascii_case("none") {
            paths.push(part);
        }
    }
    paths
}

fn parse_known_hosts_line(value: &str) -> Vec<PathBuf> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let single = expand_tilde(trimmed);
    if single.is_file() {
        return vec![single];
    }
    // Preserve inaccessible paths so metadata errors reach the trust decision.
    let paths: Vec<_> = split_known_hosts_tokens(trimmed)
        .into_iter()
        .map(expand_tilde)
        .collect();
    if paths
        .iter()
        .any(|path| !matches!(path.try_exists(), Ok(false)) || path.is_symlink())
    {
        return paths;
    }
    trimmed
        .split_whitespace()
        .filter(|part| !part.eq_ignore_ascii_case("none"))
        .map(expand_tilde)
        .collect()
}

fn host_lookup_name(hostname: &str, port: u16) -> String {
    if port == 22 {
        hostname.to_owned()
    } else {
        format!("[{hostname}]:{port}")
    }
}

fn file_has_known_host(path: &Path, lookup: &str) -> Result<bool> {
    match fs::metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => {
            return Ok(false);
        }
        Ok(meta) if meta.is_file() => {}
        _ => {
            return Err(format!(
                "Cannot read known_hosts at {}. Check the path and permissions.",
                path.display()
            )
            .into());
        }
    }
    let mut cmd = Command::new("ssh-keygen");
    cmd.args(["-F", lookup, "-f"]).arg(path);
    lookup_result(cmd, path, 5)
}

fn lookup_result(cmd: Command, path: &Path, seconds: u64) -> Result<bool> {
    command_output(cmd, None, seconds, true)
        .map(|out| !out.is_empty())
        .map_err(|err| format!("Cannot check known_hosts at {} with ssh-keygen. Check permissions and retry. {err}", path.display()).into())
}

fn known_hosts_contain(paths: &[PathBuf], host: &Host) -> Result<bool> {
    let primary = host_lookup_name(&host.hostname, host.port);
    let key_alias = host
        .host_key_alias
        .as_deref()
        .map(|name| host_lookup_name(name, host.port));
    let alias_lookup = (!host.alias.contains('@') && host.alias != host.hostname)
        .then(|| host_lookup_name(&host.alias, host.port));
    let mut found = false;
    for path in paths {
        for name in [Some(&primary), key_alias.as_ref(), alias_lookup.as_ref()]
            .into_iter()
            .flatten()
        {
            if file_has_known_host(path, name)? {
                found = true;
                break;
            }
        }
    }
    Ok(found)
}

fn resolve(target: &str, settings: &Settings) -> Result<Host> {
    if !settings.system {
        let (user, hostname) = target
            .split_once('@')
            .ok_or("Enter user@hostname for built-in SSH.")?;
        let hostname = hostname
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(hostname);
        if !valid_target(target)
            || user.is_empty()
            || user.contains([':', '[', ']'])
            || hostname.is_empty()
            || hostname.contains(['@', '[', ']'])
            || settings.port == 0
        {
            return Err("Invalid SSH destination".into());
        }
        return Ok(Host {
            settings: settings.clone(),
            alias: target.into(),
            hostname: hostname.into(),
            user: user.into(),
            port: settings.port,
            host_key_alias: None,
            known_hosts: vec![],
        });
    }

    if !valid_target(target) {
        return Err("Enter an SSH alias or user@hostname without spaces or SSH options.".into());
    }
    let mut command = Command::new("ssh");
    command.args(["-G", "--", target]);
    let resolved = output(command, None, 15)?;
    let value = |name: &str| {
        resolved
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let hostname = value("hostname ");
    let user = value("user ");
    let port = value("port ").parse::<u16>()?;
    if !valid_target(&hostname) || !valid_target(&user) || port == 0 {
        return Err("OpenSSH returned an unsupported destination.".into());
    }
    let host_key_alias = {
        let raw = value("hostkeyalias ");
        (!raw.is_empty() && !raw.eq_ignore_ascii_case("none")).then_some(raw)
    };
    let mut known_hosts = Vec::new();
    for prefix in ["userknownhostsfile ", "globalknownhostsfile "] {
        for line in resolved.lines() {
            if let Some(rest) = line.strip_prefix(prefix) {
                known_hosts.extend(parse_known_hosts_line(rest));
            }
        }
    }
    Ok(Host {
        settings: Settings {
            system: true,
            ..Default::default()
        },
        alias: target.into(),
        hostname,
        user,
        port,
        host_key_alias,
        known_hosts,
    })
}

fn pins() -> Result<PathBuf> {
    Ok(backend::agent_dir()?
        .parent()
        .ok_or("Missing state directory")?
        .join("ssh-known-hosts"))
}

fn ssh_command(host: &Host, script: &str, pin: Option<&Path>) -> Result<Command> {
    let mut command = Command::new("ssh");
    // Keep flags minimal so the user's own ssh config (ControlMaster, ProxyJump,
    // IdentityFile, agent forwarding, IPQoS, etc.) works the same as in a terminal.
    command.args([
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ConnectTimeout=30",
        "-o",
        "ClearAllForwardings=yes",
    ]);
    if let Some(path) = pin {
        let pin = path.to_string_lossy().replace('\\', "/");
        if pin.contains(['"', '\r', '\n']) {
            return Err("SSH state paths cannot contain quotes or line breaks.".into());
        }
        command
            .arg("-o")
            .arg(format!("UserKnownHostsFile=\"{}\"", pin));
    }
    command.env("LC_ALL", "C");
    command.arg("--").arg(&host.alias).arg(script);
    Ok(command)
}

pub fn key(action: &str, path: Option<&Path>) -> Result<String> {
    let mut cmd = ssh_settings::command(action)?;
    if let Some(p) = path {
        ssh_settings::validate_import(p)?;
        cmd.arg("-identity").arg(p);
    }
    output(cmd, None, 10)
}
fn builtin(host: &Host, action: &str) -> Result<Command> {
    let mut cmd = ssh_settings::command(action)?;
    cmd.args([
        "-host",
        &host.hostname,
        "-user",
        &host.user,
        "-port",
        &host.port.to_string(),
    ]);
    match host.settings.auth {
        Auth::App => {}
        Auth::Agent => {
            cmd.args(["-auth", "agent"]);
        }
        Auth::File => {
            cmd.args(["-auth", "file", "-identity"])
                .arg(&host.settings.identity);
        }
    }
    Ok(cmd)
}
fn ssh(host: &Host, script: &str) -> Result<Command> {
    if !host.settings.system {
        let mut cmd = builtin(host, "exec")?;
        cmd.arg("-command").arg(script);
        return Ok(cmd);
    }
    // Decide locally (zero extra network connections) whether to use the app's
    // verified pin file: only when the user's own known_hosts has no entry for
    // this host yet, so a changed key in OpenSSH always fails closed.
    ssh_with_pin(host, script, &pins()?)
}

fn ssh_with_pin(host: &Host, script: &str, path: &Path) -> Result<Command> {
    if path.is_file()
        && !known_hosts_contain(&host.known_hosts, host)?
        && file_has_known_host(path, &host_lookup_name(&host.hostname, host.port))?
    {
        return ssh_command(host, script, Some(path));
    }
    ssh_command(host, script, None)
}

const PROBE: &str = r#"set -eu
[ "$(uname -s)" = Linux ] || { echo 'The relay requires Linux.' >&2; exit 1; }
case "$(uname -m)" in x86_64) arch=amd64;; aarch64|arm64) arch=arm64;; *) echo 'Unsupported server CPU.' >&2; exit 1;; esac
for tool in bash tar systemctl install getent useradd mktemp stat sha256sum; do command -v "$tool" >/dev/null || { echo "Missing server tool: $tool" >&2; exit 1; }; done
if [ "$(id -u)" = 0 ]; then elevate=''; else sudo -n true || { echo 'Use root or an SSH user with passwordless sudo for automatic setup.' >&2; exit 1; }; elevate='sudo -n'; fi
$elevate systemctl show-environment >/dev/null
existing=no
relay_ver=none
if $elevate test -e /var/lib/forward-it/relay/frps.json; then
  existing=yes
  if $elevate test -x /opt/forward-it/forwarditd; then
    relay_ver=$($elevate /opt/forward-it/forwarditd version 2>/dev/null | head -n1 | tr -cd '0-9A-Za-z._-')
    [ -n "$relay_ver" ] || relay_ver=legacy
  fi
fi
printf 'FORWARD_IT_CHECK %s %s %s\n' "$arch" "$existing" "$relay_ver"
"#;

pub fn check(target: &str, settings: &Settings) -> Result<Check> {
    let host = resolve(target, settings)?;
    let out = output(ssh(&host, PROBE)?, None, 45)?;
    let fields: Vec<_> = out
        .lines()
        .find_map(|line| line.strip_prefix("FORWARD_IT_CHECK "))
        .ok_or("The server did not return a valid setup check.")?
        .split_whitespace()
        .collect();
    if !(fields.len() == 2 || fields.len() == 3)
        || !["amd64", "arm64"].contains(&fields[0])
        || !["yes", "no"].contains(&fields[1])
    {
        return Err("Invalid server check.".into());
    }
    let payload = payload(fields[0])?;
    for name in ["frps", "forwarditd"] {
        if !payload.join(name).is_file() {
            return Err(format!(
                "The {} relay payload is missing. Reinstall the complete desktop package.",
                fields[0]
            )
            .into());
        }
    }
    let version = fields
        .get(2)
        .copied()
        .filter(|v| *v != "none" && !v.is_empty())
        .map(str::to_owned);
    Ok(Check {
        host,
        arch: fields[0].into(),
        existing: fields[1] == "yes",
        version,
    })
}

pub fn scan(target: &str, settings: &Settings) -> Result<HostKeys> {
    let host = resolve(target, settings)?;
    if !host.settings.system {
        let fingerprints = output(builtin(&host, "probe")?, None, 45)?;
        return Ok(HostKeys {
            host,
            lines: String::new(),
            fingerprints,
        });
    }
    // If OpenSSH already has a saved key for this host, never mask a changed key via app pins.
    if known_hosts_contain(&host.known_hosts, &host)? {
        return Err("This host already has a saved SSH key in your OpenSSH known_hosts file. If the server's key changed, verify it with your provider and update OpenSSH's known_hosts entry before retrying.".into());
    }
    let mut scan = Command::new("ssh-keyscan");
    scan.args([
        "-T",
        "8",
        "-t",
        "ed25519",
        "-p",
        &host.port.to_string(),
        "--",
        &host.hostname,
    ]);
    let lines = output(scan, None, 15)?;
    if lines.trim().is_empty() {
        return Err("No Ed25519 SSH host key was found. For a host behind a jump server, verify it once with OpenSSH, then retry Check connection.".into());
    }
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(lines.as_bytes())?;
    let mut fingerprint = Command::new("ssh-keygen");
    fingerprint
        .args(["-l", "-E", "sha256", "-f"])
        .arg(file.path());
    let fingerprints = output(fingerprint, None, 10)?;
    Ok(HostKeys {
        host,
        lines,
        fingerprints,
    })
}

pub fn trust(keys: HostKeys) -> Result<()> {
    if !keys.host.settings.system {
        let mut cmd = builtin(&keys.host, "trust")?;
        cmd.arg("-fingerprint").arg(keys.fingerprints.trim());
        output(cmd, None, 45)?;
        return Ok(());
    }
    let path = pins()?;
    fs::create_dir_all(path.parent().ok_or("Missing SSH state directory.")?)?;
    // Never store a wildcard or an unreviewed host name from keyscan output.
    let name = if keys.host.port == 22 {
        keys.host.hostname.clone()
    } else {
        format!("[{}]:{}", keys.host.hostname, keys.host.port)
    };
    let mut trusted = String::new();
    for line in keys
        .lines
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
    {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() != 3 || fields[0] != name || fields[1] != "ssh-ed25519" {
            return Err("Unexpected SSH key scan output. Nothing was trusted.".into());
        }
        trusted.push_str(line);
        trusted.push('\n');
    }
    if trusted.is_empty() {
        return Err("No SSH keys were selected.".into());
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(trusted.as_bytes())?;
    Ok(())
}

fn payload(arch: &str) -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("FORWARD_IT_TEST_PAYLOAD") {
        return Ok(PathBuf::from(path).join(arch));
    }
    Ok(std::env::current_exe()?
        .parent()
        .ok_or("Missing application directory.")?
        .join("relay-payload")
        .join(arch))
}

pub fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn archive_file(
    builder: &mut tar::Builder<File>,
    name: &str,
    bytes: &[u8],
    mode: u32,
) -> Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_size(bytes.len() as u64);
    header.set_mode(mode);
    header.set_cksum();
    builder.append_data(&mut header, name, bytes)?;
    Ok(())
}

// Stream directly into root-private staging. The expected digest travels in
// the SSH command, independently of the archive, and is checked before tar.
const ROOT_INSTALL: &str = include_str!("ssh-install.sh");

fn upload_bundle(
    host: &Host,
    mut input: File,
    arch: &str,
    existing: bool,
    upgrade: bool,
) -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::io::Seek;
    input.rewind()?;
    let mut digest = Sha256::new();
    std::io::copy(&mut input, &mut digest)?;
    input.rewind()?;
    let script = format!(
        r#"set -eu
case "$(uname -m)" in x86_64) arch=amd64;; aarch64|arm64) arch=arm64;; *) echo 'Unsupported server CPU.' >&2; exit 1;; esac
[ "$arch" = {} ] || {{ echo 'Server CPU changed. Review setup again.' >&2; exit 1; }}
if [ "$(id -u)" = 0 ]; then elevate=''; else elevate='sudo -n'; fi
exec $elevate sh -c {} sh {:x} {} {}
"#,
        quote(arch),
        quote(ROOT_INSTALL),
        digest.finalize(),
        if existing { "yes" } else { "no" },
        if upgrade { "upgrade" } else { "install" },
    );
    output(ssh(host, &script)?, Some(input), 180)?;
    Ok(())
}

pub fn install(setup: Setup) -> Result<PathBuf> {
    if setup.check.existing && !setup.replace {
        return Err("Review and approve replacing the existing relay configuration first.".into());
    }
    // Verify the SSH alias locally without opening an extra TCP connection; the remote
    // install script verifies CPU architecture and existing-relay state atomically.
    let current_host = resolve(&setup.check.host.alias, &setup.check.host.settings)?;
    if current_host.hostname != setup.check.host.hostname
        || current_host.user != setup.check.host.user
        || current_host.port != setup.check.host.port
    {
        return Err(
            "The SSH destination changed. Check the connection and review it again.".into(),
        );
    }
    let exports = backend::agent_dir()?
        .parent()
        .ok_or("Missing state directory.")?
        .join("relay-exports");
    fs::create_dir_all(&exports)?;
    let directory = tempfile::Builder::new()
        .prefix("relay-")
        .tempdir_in(exports)?;
    // Keep a private recovery copy even if the remote installation or local pairing fails.
    let saved = directory.keep();
    let config = saved.join("config");
    backend::relay_export(
        &config,
        &setup.public_host,
        "::",
        &setup.tunnel,
        &setup.ports,
    )?;
    backend::check_pairing(&backend::agent_dir()?, &config.join("pairing.json"))?;
    let run = || -> Result<()> {
        let mut tar = tar::Builder::new(tempfile::tempfile()?);
        for name in ["frps", "forwarditd"] {
            archive_file(
                &mut tar,
                name,
                &fs::read(payload(&setup.check.arch)?.join(name))?,
                0o700,
            )?;
        }
        archive_file(
            &mut tar,
            "install-relay.sh",
            include_bytes!("../../packaging/install-relay.sh"),
            0o700,
        )?;
        archive_file(
            &mut tar,
            "forward-it-relay.service",
            include_bytes!("../../packaging/forward-it-relay.service"),
            0o600,
        )?;
        for name in ["frps.json", "relay.pem", "relay.key"] {
            archive_file(
                &mut tar,
                &format!("config/{name}"),
                &fs::read(config.join(name))?,
                0o600,
            )?;
        }
        upload_bundle(
            &current_host,
            tar.into_inner()?,
            &setup.check.arch,
            setup.check.existing,
            false,
        )
    };
    if let Err(err) = run() {
        return Err(format!(
            "{err}\nPrivate recovery files are in {}. The local agent has not been re-paired.",
            config.display()
        )
        .into());
    }
    Ok(config.join("pairing.json"))
}

/// Upgrade an existing relay's binaries and systemd units in place over SSH without rotating keys.
pub fn upgrade(previous: Check) -> Result<String> {
    if !previous.existing {
        return Err("No existing Forward It relay configuration was found on this server.".into());
    }
    let current_host = resolve(&previous.host.alias, &previous.host.settings)?;
    if current_host.hostname != previous.host.hostname
        || current_host.user != previous.host.user
        || current_host.port != previous.host.port
    {
        return Err(
            "The SSH destination changed. Check the connection and review it again.".into(),
        );
    }
    let mut tar = tar::Builder::new(tempfile::tempfile()?);
    for name in ["frps", "forwarditd"] {
        archive_file(
            &mut tar,
            name,
            &fs::read(payload(&previous.arch)?.join(name))?,
            0o700,
        )?;
    }
    archive_file(
        &mut tar,
        "install-relay.sh",
        include_bytes!("../../packaging/install-relay.sh"),
        0o700,
    )?;
    archive_file(
        &mut tar,
        "forward-it-relay.service",
        include_bytes!("../../packaging/forward-it-relay.service"),
        0o600,
    )?;
    upload_bundle(&current_host, tar.into_inner()?, &previous.arch, true, true)?;
    Ok(format!(
        "{}@{} upgraded to v{} (existing keys preserved)",
        current_host.user,
        current_host.hostname,
        env!("CARGO_PKG_VERSION")
    ))
}

#[cfg(windows)]
fn local_shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(not(windows))]
fn local_shell_quote(value: &str) -> String {
    quote(value)
}

fn terminal_options(settings: &Settings, port_flag: &str) -> String {
    if settings.system {
        return String::new();
    }
    let mut options = if settings.port != 22 {
        format!(" {port_flag} {}", settings.port)
    } else {
        String::new()
    };
    let identity = match settings.auth {
        Auth::App => ssh_settings::state().ok().map(|dir| dir.join("ssh-key")),
        Auth::File if !settings.identity.as_os_str().is_empty() => Some(settings.identity.clone()),
        _ => None,
    };
    if let Some(path) = identity {
        options.push_str(" -i ");
        options.push_str(&local_shell_quote(&path.to_string_lossy()));
    }
    options
}

/// Builds a copyable single-line `ssh -t` command the user can run in their own terminal.
pub fn terminal_install_command(
    target: &str,
    host: &str,
    tunnel: &str,
    ports: &str,
    settings: &Settings,
) -> String {
    let target = if target.trim().is_empty() {
        "root@relay.example.com"
    } else {
        target.trim()
    };
    let host = if host.trim().is_empty() {
        "relay.example.com"
    } else {
        host.trim()
    };
    let tunnel = if tunnel.trim().is_empty() {
        "7000"
    } else {
        tunnel.trim()
    };
    let ports = if ports.trim().is_empty() {
        "20000-20100"
    } else {
        ports.trim()
    };
    // Avoid double quotes inside the remote script so both POSIX shells and Windows PowerShell
    // pass the command string verbatim to ssh.
    let remote = format!(
        "set -eu; f=$(mktemp); trap 'rm -f $f' EXIT; curl -fsSL https://github.com/hackthe-world/forward-it/releases/latest/download/Forward-It-Relay.sh -o $f; s=; [ $(id -u) = 0 ] || s=sudo; $s bash $f --host {} --tunnel-port {} --ports {}; $s install -m 0600 -o $(id -un) /var/lib/forward-it/relay/pairing.json ~/pairing.json",
        quote(host),
        quote(tunnel),
        quote(ports)
    );
    format!(
        "ssh -t{} -- {} {}",
        terminal_options(settings, "-p"),
        local_shell_quote(target),
        local_shell_quote(&remote)
    )
}

/// Builds a copyable command to fetch `~/pairing.json` from the VPS and delete the temporary copy.
pub fn terminal_fetch_pairing_command(target: &str, settings: &Settings) -> String {
    let target = if target.trim().is_empty() {
        "root@relay.example.com"
    } else {
        target.trim()
    };
    let quoted_target = local_shell_quote(target);
    let source = local_shell_quote(&format!("{target}:pairing.json"));
    let scp = terminal_options(settings, "-P");
    let ssh = terminal_options(settings, "-p");
    #[cfg(windows)]
    {
        format!(
            "scp{scp} -- {source} ./pairing.json; if ($?) {{ ssh{ssh} -- {quoted_target} 'rm -f ~/pairing.json' }}"
        )
    }
    #[cfg(not(windows))]
    {
        format!("scp{scp} -- {source} ./pairing.json && ssh{ssh} -- {quoted_target} 'rm -f ~/pairing.json'")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn unreadable_known_hosts_is_not_a_miss() {
        for script in [
            "echo 'Permission denied' >&2; exit 1",
            "echo error; exit 1",
            "exit 2",
        ] {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", script]);
            assert!(lookup_result(cmd, Path::new("known_hosts"), 5).is_err());
        }
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "exit 1"]);
        assert!(!lookup_result(cmd, Path::new("known_hosts"), 5).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn ssh_keygen_timeout_is_not_a_miss() {
        let mut cmd = Command::new("sleep");
        cmd.arg("10");
        let err = lookup_result(cmd, Path::new("known_hosts"), 0).unwrap_err();
        assert!(err.to_string().contains("timed out"));
    }

    #[test]
    fn pin_cannot_override_unreadable_known_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let pin = dir.path().join("pins");
        fs::write(&pin, "prod ssh-ed25519 AAAA\n").unwrap();
        // A directory is unreadable as a key file even when tests run as root.
        let host = Host {
            settings: Settings {
                system: true,
                ..Default::default()
            },
            alias: "prod".into(),
            hostname: "prod".into(),
            user: "root".into(),
            port: 22,
            host_key_alias: None,
            known_hosts: parse_known_hosts_line(&dir.path().display().to_string()),
        };
        let err = ssh_with_pin(&host, "true", &pin).unwrap_err();
        assert!(err.to_string().contains("known_hosts"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn staging_rejects_unsafe_metadata_and_incomplete_uploads() {
        for metadata in ["1000:0:700", "0:1000:700", "0:0:755", "0:0:700"] {
            let dir = tempfile::tempdir().unwrap();
            let work = dir.path().join("stage");
            let script = format!(
                "mktemp() {{ mkdir \"$STAGE\" && echo \"$STAGE\"; }}\nstat() {{ echo {metadata}; }}\n{ROOT_INSTALL}"
            );
            let out = Command::new("sh")
                .env("STAGE", &work)
                .args(["-c", &script, "sh", &"0".repeat(64), "no", "install"])
                .output()
                .unwrap();
            assert!(!out.status.success());
            let err = String::from_utf8_lossy(&out.stderr);
            if metadata == "0:0:700" {
                assert!(err.contains("sha256sum"), "{err}");
            } else {
                assert!(err.contains("Unsafe staging"), "{err}");
            }
            assert!(!work.exists());
        }
    }

    #[test]
    fn targets_do_not_become_options_or_shell_code() {
        for name in ["prod", "root@vps.example", "user@2001:db8::1"] {
            assert!(valid_target(name));
        }
        for name in [
            "",
            "-oProxyCommand=evil",
            "x;touch /tmp/no",
            "x\ny",
            "x y",
            "$(id)",
        ] {
            assert!(!valid_target(name));
        }
        assert_eq!(quote("that's safe"), "'that'\\''s safe'");
    }

    #[test]
    fn discovers_includes_and_ignores_patterns_negations_and_cycles() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("parts")).unwrap();
        fs::write(
            root.path().join("config"),
            "Host primary *.internal !excluded\nInclude \"parts/*.conf\"\n",
        )
        .unwrap();
        fs::write(
            root.path().join("parts/a.conf"),
            "Host=backup second # comment\nInclude config\nHost \"quoted-host\"\n",
        )
        .unwrap();
        let mut names = BTreeSet::new();
        aliases(
            &root.path().join("config"),
            root.path(),
            0,
            &mut BTreeSet::new(),
            &mut names,
        )
        .unwrap();
        assert_eq!(
            names.into_iter().collect::<Vec<_>>(),
            ["backup", "primary", "quoted-host", "second"]
        );
    }

    #[test]
    fn archive_keeps_private_file_permissions() {
        let file = tempfile::tempfile().unwrap();
        let mut builder = tar::Builder::new(file);
        archive_file(&mut builder, "config/relay.key", b"private", 0o600).unwrap();
        let mut file = builder.into_inner().unwrap();
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::Start(0)).unwrap();
        let mut archive = tar::Archive::new(file);
        let entry = archive.entries().unwrap().next().unwrap().unwrap();
        assert_eq!(entry.header().mode().unwrap(), 0o600);
        assert_eq!(entry.path().unwrap().to_str().unwrap(), "config/relay.key");
    }

    #[test]
    fn parses_known_hosts_with_spaces_and_multiple_files() {
        assert_eq!(
            split_known_hosts_tokens("/home/alice/.ssh/known_hosts /home/alice/.ssh/known_hosts2"),
            vec![
                "/home/alice/.ssh/known_hosts",
                "/home/alice/.ssh/known_hosts2"
            ]
        );
        assert_eq!(
            split_known_hosts_tokens("/tmp/sub dir/known hosts"),
            vec!["/tmp/sub dir/known hosts"]
        );
        assert_eq!(
            split_known_hosts_tokens(
                r"C:\Users\John Doe\.ssh/known_hosts C:\Users\John Doe\.ssh/known_hosts2"
            ),
            vec![
                r"C:\Users\John Doe\.ssh/known_hosts",
                r"C:\Users\John Doe\.ssh/known_hosts2"
            ]
        );
        assert!(split_known_hosts_tokens("none").is_empty());

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("with space");
        fs::create_dir(&dir).unwrap();
        let first = dir.join("known hosts");
        let second = dir.join("known hosts 2");
        fs::write(&first, "").unwrap();
        fs::write(&second, "").unwrap();
        let combined = format!("{} {}", first.display(), second.display());
        assert_eq!(
            parse_known_hosts_line(&combined),
            vec![first.clone(), second]
        );
        assert_eq!(
            parse_known_hosts_line(&first.display().to_string()),
            vec![first]
        );
    }

    #[test]
    fn ssh_command_uses_minimal_flags_and_preserves_user_config() {
        let host = Host {
            settings: Settings {
                system: true,
                ..Default::default()
            },
            alias: "prod".into(),
            hostname: "203.0.113.10".into(),
            user: "root".into(),
            port: 22,
            host_key_alias: None,
            known_hosts: Vec::new(),
        };
        let cmd = ssh_command(&host, "echo ok", None).unwrap();
        assert_eq!(cmd.get_program(), "ssh");
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"-T".to_string()));
        assert!(args.contains(&"BatchMode=yes".to_string()));
        assert!(args.contains(&"StrictHostKeyChecking=yes".to_string()));
        assert!(args.contains(&"ConnectTimeout=30".to_string()));
        assert!(args.contains(&"ClearAllForwardings=yes".to_string()));
        // Must NOT fight the user's ~/.ssh/config multiplexing, agent, or keepalive settings.
        for forbidden in [
            "ControlMaster=no",
            "ControlPath=none",
            "ForwardAgent=no",
            "PermitLocalCommand=no",
            "UpdateHostKeys=no",
            "ConnectTimeout=10",
        ] {
            assert!(
                !args.iter().any(|a| a == forbidden),
                "unexpected ssh override: {forbidden}"
            );
        }
        assert_eq!(args[args.len() - 3..], ["--", "prod", "echo ok"]);
    }

    #[test]
    fn builtin_keeps_identity_and_upload_command_as_separate_arguments() {
        let settings = Settings {
            auth: Auth::File,
            identity: "/home/test/.ssh/a key".into(),
            port: 2222,
            ..Default::default()
        };
        assert!(resolve("alias", &settings).is_err());
        let host = resolve("deploy@[::1]", &settings).unwrap();
        let cmd = ssh(&host, ROOT_INSTALL).unwrap();
        assert_eq!(cmd.get_program(), backend::daemon_path().unwrap());
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            &args[4..],
            [
                "-host",
                "::1",
                "-user",
                "deploy",
                "-port",
                "2222",
                "-auth",
                "file",
                "-identity",
                "/home/test/.ssh/a key",
                "-command",
                ROOT_INSTALL
            ]
        );
    }

    #[test]
    fn terminal_install_command_builds_copyable_ssh_invocation() {
        let system = Settings {
            system: true,
            ..Default::default()
        };
        let cmd = terminal_install_command(
            "user@147.5.113.21",
            "147.5.113.21",
            "7000",
            "20000-20100",
            &system,
        );
        assert!(cmd.starts_with("ssh -t -- "));
        assert!(cmd.contains("user@147.5.113.21"));
        assert!(cmd.contains("Forward-It-Relay.sh"));
        assert!(cmd.contains("147.5.113.21"));
        assert!(cmd.contains("20000-20100"));
        assert!(cmd.contains("~/pairing.json"));

        let fetch = terminal_fetch_pairing_command("user@147.5.113.21", &system);
        assert!(fetch.starts_with("scp -- "));
        assert!(fetch.contains("user@147.5.113.21:pairing.json"));
        assert!(fetch.contains("rm -f ~/pairing.json"));

        let builtin = Settings {
            port: 2222,
            auth: Auth::File,
            identity: "private key".into(),
            ..Default::default()
        };
        let cmd = terminal_install_command("user@relay", "relay", "7000", "20000-20100", &builtin);
        assert!(cmd.starts_with("ssh -t -p 2222 -i 'private key' -- "));
        let fetch = terminal_fetch_pairing_command("user@relay", &builtin);
        assert!(fetch.starts_with("scp -P 2222 -i 'private key' -- "));
        assert!(fetch.contains("ssh -p 2222 -i 'private key' -- "));
    }

    #[test]
    #[ignore = "Run through tests/ssh-provision.sh in an isolated Linux namespace"]
    fn provisions_relay_over_real_ssh() {
        let system = Settings {
            system: true,
            ..Default::default()
        };
        let host = std::env::var("FORWARD_IT_TEST_HOST").unwrap();
        let user_known = dirs::home_dir().unwrap().join(".ssh/known hosts");
        fs::write(&user_known, "").unwrap();
        assert!(
            check(&host, &system).is_err(),
            "An untrusted host must fail closed"
        );
        let keys = scan(&host, &system).unwrap();
        assert!(keys.fingerprints.contains("SHA256:"));
        let reviewed_keys = keys.lines.clone();
        trust(keys).unwrap();
        check(&host, &system).unwrap(); // The app pin verifies a previously unknown host.
        // A changed key in OpenSSH's own known_hosts must still fail closed even when an app pin exists.
        let bogus_key = reviewed_keys
            .lines()
            .find(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
            .expect("ssh-keyscan must return a host key")
            .split_whitespace()
            .next()
            .unwrap();
        fs::write(
            &user_known,
            format!("{bogus_key} ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n"),
        )
        .unwrap();
        assert!(
            check(&host, &system).is_err(),
            "A changed key in user known_hosts must never be masked by an app pin"
        );
        assert!(
            scan(&host, &system).is_err(),
            "scan must refuse to mask an existing user known_hosts entry"
        );
        fs::write(&user_known, reviewed_keys).unwrap();
        let checked = check(&host, &system).unwrap(); // OpenSSH's quoted path also stays valid.
        assert!(!checked.existing);
        let pairing = install(Setup {
            check: checked,
            public_host: "127.0.0.1".into(),
            tunnel: "7000".into(),
            ports: "20000-20100".into(),
            replace: false,
        })
        .unwrap();
        assert!(pairing.is_file());
        assert!(!Path::new("/var/lib/forward-it/relay/pairing.json").exists());
        backend::pair(&backend::agent_dir().unwrap(), &pairing).unwrap();
        assert!(
            backend::settings(&backend::agent_dir().unwrap())
                .unwrap()
                .is_some()
        );
        let existing = check(&host, &system).unwrap();
        assert!(existing.existing);
        assert_eq!(existing.version.as_deref(), Some(env!("CARGO_PKG_VERSION")));
        let before_cfg = fs::read("/var/lib/forward-it/relay/frps.json").unwrap();
        assert!(upgrade(existing.clone()).unwrap().contains("upgraded to"));
        assert_eq!(
            fs::read("/var/lib/forward-it/relay/frps.json").unwrap(),
            before_cfg
        );
        assert!(
            install(Setup {
                check: existing,
                public_host: "127.0.0.1".into(),
                tunnel: "7000".into(),
                ports: "20000-20100".into(),
                replace: false,
            })
            .unwrap_err()
            .to_string()
            .contains("approve replacing")
        );
    }
}
