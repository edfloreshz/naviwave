use std::{fs, path::PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::features::{settings::Settings, sorting::Orders};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub url: String,
    pub username: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub account: Option<Account>,
    pub volume: Option<f32>,
    #[serde(flatten)]
    pub settings: Settings,
    #[serde(flatten)]
    pub orders: Orders,
}

impl Config {
    pub fn load() -> Self {
        path()
            .and_then(|path| Ok(fs::read(path)?))
            .and_then(|bytes| Ok(serde_json::from_slice(&bytes)?))
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

impl Account {
    pub fn password(&self) -> Result<Option<String>> {
        match self.entry()?.get_password() {
            Ok(password) => Ok(Some(password)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error).context("couldn't read the saved password"),
        }
    }

    pub fn set_password(&self, password: &str) -> Result<()> {
        self.entry()?
            .set_password(password)
            .context("couldn't save your password")
    }

    pub fn forget_password(&self) -> Result<()> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error).context("couldn't remove the saved password"),
        }
    }

    pub fn cache_folder(&self) -> Option<PathBuf> {
        Some(dirs::cache_dir()?.join("naviui").join(self.folder_name()))
    }

    pub fn downloads_folder(&self) -> Option<PathBuf> {
        let folder = dirs::data_dir()?.join("naviui").join("downloads");
        Some(folder.join(self.folder_name()))
    }

    fn folder_name(&self) -> String {
        format!("{}@{}", self.username, self.url)
            .chars()
            .map(|character| match character {
                '@' | '.' => character,
                _ if character.is_alphanumeric() => character,
                _ => '-',
            })
            .collect()
    }

    fn entry(&self) -> Result<keyring::Entry> {
        let user = format!("{}@{}", self.username, self.url);
        keyring::Entry::new("naviui", &user).context("couldn't open the keychain")
    }
}

fn path() -> Result<PathBuf> {
    let directory = dirs::config_dir().context("no configuration folder")?;
    Ok(directory.join("naviui").join("config.json"))
}
