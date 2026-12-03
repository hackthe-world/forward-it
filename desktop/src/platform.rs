use std::path::Path;

use crate::backend::{Result, daemon_path};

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
    use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    };

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn elevate(action: &str, dir: &Path) -> Result<()> {
        let exe = wide(daemon_path()?.as_os_str());
        let verb = wide(OsStr::new("runas"));
        let args = wide(OsStr::new(&format!(
            "agent {action} --dir \"{}\"",
            dir.display()
        )));
        // Keep the UTF-16 strings alive until ShellExecuteExW returns.
        unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
            info.lpVerb = verb.as_ptr();
            info.lpFile = exe.as_ptr();
            info.lpParameters = args.as_ptr();
            info.nShow = SW_HIDE;
            if ShellExecuteExW(&mut info) == 0 {
                return Err(io::Error::last_os_error().into());
            }
            let waited = WaitForSingleObject(info.hProcess, u32::MAX);
            let mut code = 0;
            let got_code = GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
            if waited != WAIT_OBJECT_0 || got_code == 0 || code != 0 {
                return Err("Windows could not change the Forward It service. Check whether it is already paired with a different Windows user.".into());
            }
        }
        Ok(())
    }

    pub fn start(dir: &Path) -> Result<()> {
        elevate("service-install", dir)
    }

    pub fn stop(dir: &Path) -> Result<()> {
        elevate("service-stop", dir)
    }
}

pub use os::{start, stop};
