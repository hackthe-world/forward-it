//! OpenSSH-backed relay provisioning. No private keys or passwords are read by the app.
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
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: u16,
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

fn output(mut command: Command, input: Option<File>, seconds: u64) -> Result<String> {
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
    let mut child = command.spawn().map_err(|err| format!("Could not start OpenSSH or a required tool: {err}. Install the OpenSSH client and try again."))?;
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
    if !status.success() {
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

pub fn resolve(target: &str) -> Result<Host> {
    if !valid_target(target) {
        return Err("Enter an SSH alias or user@hostname without spaces or SSH options.".into());
    }
    let mut command = Command::new("ssh");
    command.args(["-G", "-o", "BatchMode=yes", "--", target]);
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
    Ok(Host {
        alias: target.into(),
        hostname,
        user,
        port,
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
    command.args([
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=10",
        "-o",
        "ServerAliveCountMax=3",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "ForwardAgent=no",
        "-o",
        "PermitLocalCommand=no",
        "-o",
        "UpdateHostKeys=no",
        "-o",
        "ControlMaster=no",
        "-o",
        "ControlPath=none",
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

fn ssh(host: &Host, script: &str) -> Result<Command> {
    let path = pins()?;
    if path.exists() {
        // Preserve OpenSSH's original known-host configuration, including quoted paths.
        // The app's verified pins are a fallback for an unknown host, never a way to
        // bypass a changed key in the user's existing configuration.
        if let Err(err) = output(ssh_command(host, "true", None)?, None, 30) {
            let message = err.to_string();
            if message.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
                return Err("This host's saved SSH key changed. Verify the change and correct its OpenSSH known-host entry before retrying.".into());
            }
            if message.contains("Host key verification failed") {
                return ssh_command(host, script, Some(&path));
            }
        }
    }
    ssh_command(host, script, None)
}

const PROBE: &str = r#"set -eu
[ "$(uname -s)" = Linux ] || { echo 'The relay requires Linux.' >&2; exit 1; }
case "$(uname -m)" in x86_64) arch=amd64;; aarch64|arm64) arch=arm64;; *) echo 'Unsupported server CPU.' >&2; exit 1;; esac
for tool in bash tar systemctl install getent useradd mktemp; do command -v "$tool" >/dev/null || { echo "Missing server tool: $tool" >&2; exit 1; }; done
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

pub fn check(target: &str) -> Result<Check> {
    let host = resolve(target)?;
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

pub fn scan(target: &str) -> Result<HostKeys> {
    let host = resolve(target)?;
    // A changed known key must be corrected in OpenSSH, not approved away in this dialog.
    let check = output(ssh(&host, "true")?, None, 30);
    if check.as_ref().err().is_some_and(|err| {
        err.to_string()
            .contains("REMOTE HOST IDENTIFICATION HAS CHANGED")
    }) {
        return Err("This host's saved SSH key has changed. Verify the change with your server provider and update OpenSSH's known-host entry before retrying.".into());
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

pub fn install(setup: Setup) -> Result<PathBuf> {
    if setup.check.existing && !setup.replace {
        return Err("Review and approve replacing the existing relay configuration first.".into());
    }
    let current = check(&setup.check.host.alias)?;
    if current.arch != setup.check.arch
        || current.host.hostname != setup.check.host.hostname
        || current.host.user != setup.check.host.user
        || current.host.port != setup.check.host.port
        || current.existing != setup.check.existing
    {
        return Err("The SSH destination or relay installation changed. Check the connection and review it again.".into());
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
                &fs::read(payload(&current.arch)?.join(name))?,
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
        let mut input = tar.into_inner()?;
        use std::io::{Seek, SeekFrom};
        input.seek(SeekFrom::Start(0))?;
        let expected = if setup.check.existing { "yes" } else { "no" };
        let script = format!(
            r#"set -eu
umask 077
work=$(mktemp -d /tmp/forward-it.XXXXXXXXXX)
trap 'rm -rf "$work"' EXIT HUP INT TERM
tar -xf - -C "$work"
if [ "$(id -u)" = 0 ]; then elevate=''; else elevate='sudo -n'; fi
existing=no
if $elevate test -e /var/lib/forward-it/relay/frps.json; then existing=yes; fi
[ "$existing" = {} ] || {{ echo 'Relay configuration changed. Review setup again.' >&2; exit 1; }}
$elevate bash "$work/install-relay.sh" --config "$work/config"
"#,
            quote(expected)
        );
        output(ssh(&current.host, &script)?, Some(input), 180)?;
        Ok(())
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
    let current = check(&previous.host.alias)?;
    if !current.existing {
        return Err("No existing Forward It relay configuration was found on this server.".into());
    }
    if current.arch != previous.arch
        || current.host.hostname != previous.host.hostname
        || current.host.user != previous.host.user
        || current.host.port != previous.host.port
    {
        return Err("The SSH destination changed. Check the connection and review it again.".into());
    }
    let mut tar = tar::Builder::new(tempfile::tempfile()?);
    for name in ["frps", "forwarditd"] {
        archive_file(
            &mut tar,
            name,
            &fs::read(payload(&current.arch)?.join(name))?,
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
    let mut input = tar.into_inner()?;
    use std::io::{Seek, SeekFrom};
    input.seek(SeekFrom::Start(0))?;
    let script = r#"set -eu
umask 077
work=$(mktemp -d /tmp/forward-it.XXXXXXXXXX)
trap 'rm -rf "$work"' EXIT HUP INT TERM
tar -xf - -C "$work"
if [ "$(id -u)" = 0 ]; then elevate=''; else elevate='sudo -n'; fi
$elevate bash "$work/install-relay.sh" --upgrade
"#;
    output(ssh(&current.host, script)?, Some(input), 180)?;
    Ok(format!(
        "{}@{} upgraded to v{} (existing keys preserved)",
        current.host.user,
        current.host.hostname,
        env!("CARGO_PKG_VERSION")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    #[ignore = "Run through tests/ssh-provision.sh in an isolated Linux namespace"]
    fn provisions_relay_over_real_ssh() {
        let host = std::env::var("FORWARD_IT_TEST_HOST").unwrap();
        let user_known = dirs::home_dir().unwrap().join(".ssh/known hosts");
        fs::write(&user_known, "").unwrap();
        assert!(check(&host).is_err(), "An untrusted host must fail closed");
        let keys = scan(&host).unwrap();
        assert!(keys.fingerprints.contains("SHA256:"));
        let reviewed_keys = keys.lines.clone();
        trust(keys).unwrap();
        check(&host).unwrap(); // The app pin verifies a previously unknown host.
        fs::write(&user_known, reviewed_keys).unwrap();
        let checked = check(&host).unwrap(); // OpenSSH's quoted path also stays valid.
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
        let existing = check(&host).unwrap();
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
