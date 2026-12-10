use std::{
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::Deserialize;
use serde_json::{Value, json};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Deserialize)]
pub struct AgentSettings {}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub relay: String,
    pub ports: Ports,
    pub rules: Vec<Rule>,
    pub pending: bool,
    pub engine_ready: bool,
    pub uptime_seconds: u64,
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
