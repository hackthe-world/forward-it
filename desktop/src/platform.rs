use std::path::Path;

use crate::backend::Result;
#[cfg(target_os = "linux")]
use crate::backend::daemon_path;

#[cfg(target_os = "linux")]
mod os {
    use super::*;
    use std::{fs, process::Command};

    fn systemctl(args: &[&str]) -> Result<()> {
        let result = Command::new("systemctl")
            .arg("--user")
            .args(args)
            .output()?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr)
                .trim()
                .to_owned()
                .into());
        }
        Ok(())
    }

    fn systemd_argument(value: &Path) -> Result<String> {
        let value = value
            .to_str()
            .ok_or("Service paths must use valid UTF-8.")?;
        if value.contains(['\r', '\n']) {
            return Err("Service paths cannot contain line breaks.".into());
        }
        Ok(format!(
            "\"{}\"",
            value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('%', "%%")
                .replace('$', "$$")
        ))
    }

    pub fn start(dir: &Path) -> Result<()> {
        let units = dirs::config_dir()
            .ok_or("Could not locate the systemd user unit directory.")?
            .join("systemd/user");
        fs::create_dir_all(&units)?;
        let unit = units.join("forward-it-agent.service");
        let content = format!(
            "[Unit]\nDescription=Forward It agent\n\n[Service]\nExecStart={} agent run --dir {}\nRestart=on-failure\nRestartSec=3s\nNoNewPrivileges=yes\n\n[Install]\nWantedBy=default.target\n",
            systemd_argument(&daemon_path()?)?,
            systemd_argument(dir)?
        );
        if fs::read_to_string(&unit).ok().as_deref() != Some(&content) {
            let staged = units.join("forward-it-agent.service.new");
            fs::write(&staged, content)?;
            fs::rename(staged, unit)?;
        }
        systemctl(&["daemon-reload"])?;
        systemctl(&["enable", "--now", "forward-it-agent.service"])
    }

    pub fn stop(_dir: &Path) -> Result<()> {
        systemctl(&["stop", "forward-it-agent.service"])
    }
}

#[cfg(windows)]
mod os {
    use super::*;

    fn session(action: &str, dir: &Path) -> Result<()> {
        crate::backend::daemon(
            &[
                "agent".into(),
                action.into(),
                "--dir".into(),
                dir.as_os_str().into(),
            ],
            None,
        )?;
        Ok(())
    }

    pub fn start(dir: &Path) -> Result<()> {
        session("service-install", dir)
    }

    pub fn stop(dir: &Path) -> Result<()> {
        session("service-stop", dir)
    }
}

pub use os::{start, stop};
