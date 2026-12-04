use std::{
    ffi::OsString,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clerk {
    pub discovery_url: String,
    pub client_id: String,
}

impl Default for Clerk {
    fn default() -> Self {
        Self {
            discovery_url:
                "https://above-gelding-9749.clerk.accounts.dev/.well-known/openid-configuration"
                    .into(),
            client_id: "2HjPlENIbB16y58U".into(),
        }
    }
}

#[derive(Deserialize)]
pub struct Owner {
    #[serde(flatten)]
    pub clerk: Clerk,
    pub subject: String,
}

#[derive(Deserialize)]
pub struct AgentSettings {
    pub clerk: Option<Owner>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id_token: String,
    pub subject: String,
}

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

pub fn login(clerk: &Clerk) -> Result<Session> {
    let mut child = Command::new(daemon_path()?)
        .args([
            "desktop",
            "login",
            "--discovery",
            &clerk.discovery_url,
            "--client-id",
            &clerk.client_id,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut output = BufReader::new(
        child
            .stdout
            .take()
            .ok_or("Could not start Clerk sign-in.")?,
    );
    let result = (|| -> Result<Option<Session>> {
        let mut line = String::new();
        if output.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let start: Value = serde_json::from_str(&line)?;
        open::that_detached(
            start["url"]
                .as_str()
                .ok_or("Clerk did not provide a sign-in URL.")?,
        )?;
        line.clear();
        if output.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(serde_json::from_str(&line)?))
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let out = child.wait_with_output()?;
    match result? {
        Some(session) if out.status.success() => Ok(session),
        _ => Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .to_owned()
            .into()),
    }
}

pub fn json_request(
    dir: &Path,
    method: &str,
    session: &Session,
    mut data: Value,
) -> Result<Vec<u8>> {
    let args = [
        "desktop".into(),
        "request".into(),
        "--dir".into(),
        dir.as_os_str().into(),
        "--method".into(),
        method.into(),
    ];
    data["idToken"] = json!(session.id_token);
    daemon(&args, Some(data))
}

pub fn status(dir: &Path, session: &Session) -> Result<Status> {
    Ok(serde_json::from_slice(&json_request(
        dir,
        "status",
        session,
        json!({}),
    )?)?)
}

pub fn enroll(dir: &Path, clerk: &Clerk, session: &Session, pairing: Option<&Path>) -> Result<()> {
    let action = if pairing.is_some() { "init" } else { "enroll" };
    let mut args = vec![
        "agent".into(),
        action.into(),
        "--dir".into(),
        dir.as_os_str().into(),
    ];
    if let Some(file) = pairing {
        args.extend([OsString::from("--pairing"), file.as_os_str().into()]);
    }
    daemon(
        &args,
        Some(json!({
            "discoveryUrl": clerk.discovery_url,
            "clientId": clerk.client_id,
            "idToken": session.id_token,
        })),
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
