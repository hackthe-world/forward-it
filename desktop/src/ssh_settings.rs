use crate::backend::{self, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Auth {
    #[default]
    App,
    File,
    Agent,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub system: bool,
    pub auth: Auth,
    pub identity: PathBuf,
    pub port: u16,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            system: false,
            auth: Auth::App,
            identity: PathBuf::new(),
            port: 22,
        }
    }
}
pub fn state() -> Result<PathBuf> {
    Ok(backend::agent_dir()?
        .parent()
        .ok_or("Missing state directory")?
        .to_owned())
}
impl Settings {
    pub fn load() -> Result<Self> {
        let path = state()?.join("ssh-settings.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
    pub fn save(&self) -> Result<()> {
        let dir = state()?;
        fs::create_dir_all(&dir)?;
        self.write_to(&dir)
    }
    fn write_to(&self, dir: &Path) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(self)?)?;
        tmp.persist(dir.join("ssh-settings.json"))?;
        Ok(())
    }
}
pub fn command(action: &str) -> Result<Command> {
    let mut cmd = Command::new(backend::daemon_path()?);
    cmd.args(["ssh", action, "-dir"]).arg(state()?);
    Ok(cmd)
}
pub fn validate_import(path: &Path) -> Result<()> {
    let info = fs::metadata(path)?;
    if !info.is_file() || info.len() == 0 || info.len() > 65536 {
        return Err("Choose a private key up to 64 KiB.".into());
    }
    let text = fs::read_to_string(path)?;
    if !text
        .lines()
        .next()
        .is_some_and(|s| s.starts_with("-----BEGIN ") && s.ends_with("PRIVATE KEY-----"))
    {
        return Err("Choose a private key, not a public key.".into());
    }
    // The daemon parses the key before writing anything.
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::default();
        assert!(!s.system);
        assert_eq!(s.auth, Auth::App);
        s.system = true;
        s.port = 2222;
        s.auth = Auth::Agent;
        s.write_to(dir.path()).unwrap();
        assert_eq!(
            s,
            serde_json::from_slice::<Settings>(
                &fs::read(dir.path().join("ssh-settings.json")).unwrap()
            )
            .unwrap()
        );
    }
    #[test]
    fn import_rejects_public_and_large_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("key");
        for input in ["ssh-rsa AAA".to_owned(), "a".repeat(65537)] {
            fs::write(&p, input).unwrap();
            assert!(validate_import(&p).is_err())
        }
    }
}
