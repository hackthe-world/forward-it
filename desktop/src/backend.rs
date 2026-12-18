use std::{
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Deserialize)]
pub struct AgentSettings {}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(default)]
    #[allow(dead_code)]
    pub version: String,
    pub relay: String,
    pub ports: Ports,
    pub rules: Vec<Rule>,
    pub pending: bool,
    pub engine_ready: bool,
    pub uptime_seconds: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    #[allow(dead_code)]
    pub component: String,
    pub install_mode: String,
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub can_auto_apply: bool,
    pub asset: String,
    pub release_url: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub notes: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownload {
    #[serde(flatten)]
    pub check: UpdateCheck,
    pub artifact_path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePreferences {
    pub auto_update: bool,
}

impl Default for UpdatePreferences {
    fn default() -> Self {
        Self { auto_update: false }
    }
}

#[derive(Clone, Deserialize)]
pub struct Ports {
    pub start: u16,
    pub end: u16,
}

#[derive(Clone, Deserialize)]
pub struct Rule {
    #[serde(default)]
    pub annotations: std::collections::BTreeMap<String, String>,
    pub name: String,
    #[serde(rename = "type")]
    pub protocol: String,
    #[serde(rename = "localIP")]
    pub ip: String,
    #[serde(rename = "localPort")]
    pub local_port: u16,
    #[serde(rename = "remotePort")]
    pub public_port: u16,
    pub enabled: Option<bool>,
    pub endpoint: String,
    pub status: String,
    pub error: Option<String>,
}

pub fn daemon_path() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("FORWARD_IT_TEST_DAEMON") {
        return Ok(path.into());
    }
    let binary = if cfg!(windows) {
        "forwarditd.exe"
    } else {
        "forwarditd"
    };
    Ok(std::env::current_exe()?.with_file_name(binary))
}

pub fn agent_dir() -> Result<PathBuf> {
    let root = if cfg!(windows) {
        dirs::data_local_dir()
    } else {
        dirs::state_dir()
    };
    Ok(root
        .ok_or("Could not locate your local state directory.")?
        .join("forward-it")
        .join("agent"))
}

pub fn settings(dir: &Path) -> Result<Option<AgentSettings>> {
    match File::open(dir.join("agent.json")) {
        Ok(file) => Ok(Some(serde_json::from_reader(file)?)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

pub fn daemon(args: &[OsString], payload: Option<Value>) -> Result<Vec<u8>> {
    let mut child = Command::new(daemon_path()?)
        .args(args)
        .stdin(if payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(data) = payload {
        let mut input = child
            .stdin
            .take()
            .ok_or("Could not open the service input.")?;
        let result = serde_json::to_writer(&mut input, &data);
        if let Err(err) = result {
            drop(input);
            let _ = child.wait();
            return Err(err.into());
        }
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        let error = String::from_utf8_lossy(&out.stderr);
        return Err(if error.trim().is_empty() {
            "The Forward It backend could not complete this operation.".into()
        } else {
            error.trim().into()
        });
    }
    Ok(out.stdout)
}

pub fn json_request(dir: &Path, method: &str, data: Value) -> Result<Vec<u8>> {
    let args = [
        "desktop".into(),
        "request".into(),
        "--dir".into(),
        dir.as_os_str().into(),
        "--method".into(),
        method.into(),
    ];
    daemon(&args, Some(data))
}

pub fn status(dir: &Path) -> Result<Status> {
    Ok(serde_json::from_slice(&json_request(
        dir,
        "status",
        json!({}),
    )?)?)
}

pub fn pair(dir: &Path, pairing: &Path) -> Result<()> {
    daemon(
        &[
            "agent".into(),
            "init".into(),
            "--dir".into(),
            dir.as_os_str().into(),
            "--pairing".into(),
            pairing.as_os_str().into(),
        ],
        None,
    )?;
    Ok(())
}

pub fn relay_export(dir: &Path, host: &str, ip: &str, port: &str, range: &str) -> Result<()> {
    daemon(
        &[
            "relay".into(),
            "init".into(),
            "--dir".into(),
            dir.as_os_str().into(),
            "--host".into(),
            host.into(),
            "--bind".into(),
            ip.into(),
            "--tunnel-port".into(),
            port.into(),
            "--ports".into(),
            range.into(),
        ],
        None,
    )?;
    Ok(())
}

/// Validate saved forwards against the replacement pairing before changing a remote relay.
pub fn check_pairing(dir: &Path, pairing: &Path) -> Result<()> {
    if !dir.join("agent.json").exists() {
        return Ok(());
    }
    let temporary = tempfile::tempdir()?;
    for name in ["agent.json", "forwards.json"] {
        std::fs::copy(dir.join(name), temporary.path().join(name))?;
    }
    pair(temporary.path(), pairing)
}

fn update_prefs_path(dir: &Path) -> PathBuf {
    dir.parent()
        .unwrap_or(dir)
        .join("update-settings.json")
}

pub fn load_update_prefs(dir: &Path) -> UpdatePreferences {
    let path = update_prefs_path(dir);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_update_prefs(dir: &Path, prefs: &UpdatePreferences) -> Result<()> {
    let path = update_prefs_path(dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(prefs)?;
    std::fs::write(path, bytes)?;
    Ok(())
}

#[test]
fn desktop_updates_require_persisted_opt_in() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("agent");
    assert!(!load_update_prefs(&dir).auto_update);
    for auto_update in [true, false] {
        save_update_prefs(&dir, &UpdatePreferences { auto_update }).unwrap();
        assert_eq!(load_update_prefs(&dir).auto_update, auto_update);
    }
}

pub fn check_update(dir: &Path) -> Result<UpdateCheck> {
    let out = daemon(
        &[
            "update".into(),
            "check".into(),
            "--component".into(),
            "desktop".into(),
            "--dir".into(),
            dir.as_os_str().into(),
            "--json".into(),
        ],
        None,
    )?;
    Ok(serde_json::from_slice(&out)?)
}

pub fn download_update(dir: &Path, version: &str) -> Result<UpdateDownload> {
    let out = daemon(
        &[
            "update".into(),
            "download".into(),
            "--expected-version".into(),
            version.into(),
            "--component".into(),
            "desktop".into(),
            "--dir".into(),
            dir.as_os_str().into(),
            "--json".into(),
        ],
        None,
    )?;
    Ok(serde_json::from_slice(&out)?)
}

pub fn launch_apply_update(dir: &Path, download: &UpdateDownload) -> Result<()> {
    let pid = std::process::id().to_string();
    let install_dir = std::env::current_exe()?
        .parent()
        .ok_or("Could not locate installation directory.")?
        .to_path_buf();
    daemon(
        &[
            "update".into(),
            "launch-apply".into(),
            "--component".into(),
            "desktop".into(),
            "--dir".into(),
            dir.as_os_str().into(),
            "--install-dir".into(),
            install_dir.as_os_str().into(),
            "--artifact".into(),
            download.artifact_path.clone().into(),
            "--sha256".into(),
            download.sha256.clone().into(),
            "--wait-pid".into(),
            pid.into(),
            "--relaunch".into(),
        ],
        None,
    )?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn install_deb_update(download: &UpdateDownload) -> Result<()> {
    let out = Command::new("pkexec")
        .args([
            "/opt/forward-it/forwarditd",
            "update",
            "apply",
            "--component",
            "desktop",
        ])
        .arg("--artifact")
        .arg(&download.artifact_path)
        .arg("--sha256")
        .arg(&download.sha256)
        .output()
        .map_err(|err| format!("Could not launch system package installer ({err})"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(if stderr.trim().is_empty() {
            "Package installation did not complete.".into()
        } else {
            stderr.trim().into()
        });
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn install_deb_update(_download: &UpdateDownload) -> Result<()> {
    Err("Package updates are only used on Debian/Ubuntu Linux.".into())
}

impl Rule {
    pub fn application_id(&self) -> &str {
        self.annotations
            .get("forward-it/application-id")
            .map(String::as_str)
            .unwrap_or(&self.name)
    }
    pub fn application_name(&self) -> &str {
        self.annotations
            .get("forward-it/application-name")
            .map(String::as_str)
            .unwrap_or(&self.name)
    }
}
