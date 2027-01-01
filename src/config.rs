use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

use crate::{
    features::{library::Panes, settings::Settings, sorting::Orders},
    server::host_of,
    store,
};

const NAME: &str = "naviwave";
const FORMER_NAME: &str = "naviui";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Subsonic,
    Jellyfin,
}

impl Kind {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub url: String,
    pub username: String,
    #[serde(default, skip_serializing_if = "Kind::is_default")]
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub account: Option<Account>,
    pub accounts: Vec<Account>,
    pub volume: Option<f32>,
    pub skipped_version: Option<String>,
    #[serde(flatten)]
    pub settings: Settings,
    #[serde(flatten)]
    pub orders: Orders,
    #[serde(flatten)]
    pub panes: Panes,
}

impl Config {
    pub fn load() -> (Self, Result<()>) {
        let (mut config, read) = match path().and_then(|path| read_config(&path)) {
            Ok(config) => (config, Ok(())),
            Err(error) => (Self::default(), Err(error)),
        };
        if let Some(account) = config.account.clone() {
            config.select(account);
        }
        (config, read)
    }

    pub fn select(&mut self, account: Account) {
        if !self.accounts.contains(&account) {
            self.accounts.push(account.clone());
        }
        self.account = Some(account);
    }

    pub fn remove(&mut self, account: &Account) {
        self.accounts.retain(|other| other != account);
        if self.account.as_ref() == Some(account) {
            self.account = self.accounts.first().cloned();
        }
    }

    pub fn save(&self) -> impl Future<Output = Result<()>> + Send + 'static {
        let config = self.clone();
        let saved = path().map(|path| {
            store::run_later(path, move |path| {
                store::replace(path, &serde_json::to_vec_pretty(&config)?, true)?;
                Ok(())
            })
        });
        async move { saved?.await }
    }
}

impl Account {
    pub fn host(&self) -> String {
        host_of(&self.url)
    }

    pub fn password(&self) -> Result<Option<String>> {
        if let Some(password) = read(&self.entry(NAME)?)? {
            return Ok(Some(password));
        }
        let password = read(&self.entry(FORMER_NAME)?)?;
        if let Some(password) = &password {
            self.set_password(password).ok();
        }
        Ok(password)
    }

    pub fn set_password(&self, password: &str) -> Result<()> {
        self.entry(NAME)?
            .set_password(password)
            .context("couldn't save your password")?;
        self.entry(FORMER_NAME)?.delete_credential().ok();
        Ok(())
    }

    pub fn forget_password(&self) -> Result<()> {
        for name in [NAME, FORMER_NAME] {
            match self.entry(name)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(error) => return Err(error).context("couldn't remove the saved password"),
            }
        }
        Ok(())
    }

    pub fn cache_folder(&self) -> Option<PathBuf> {
        Some(folder_in(&dirs::cache_dir()?).join(self.folder_name()))
    }

    pub fn downloads_folder(&self) -> Option<PathBuf> {
        let folder = folder_in(&dirs::data_local_dir()?).join("downloads");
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

    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        let user = format!("{}@{}", self.username, self.url);
        keyring::Entry::new(name, &user).context("couldn't open the keychain")
    }
}

pub fn device_id() -> String {
    let saved = path().map(|path| path.with_file_name("device-id"));
    if let Ok(path) = &saved
        && let Ok(id) = fs::read_to_string(path)
        && !id.trim().is_empty()
    {
        return id.trim().to_owned();
    }
    let id = format!("naviwave-{:032x}", fastrand::u128(..));
    if let Ok(path) = saved {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).ok();
        }
        fs::write(path, &id).ok();
    }
    id
}

fn read_config(path: &Path) -> Result<Config> {
    let found = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(Config::default()),
        Err(_) => None,
    };
    if let Some(config) = found {
        return Ok(config);
    }
    let kept = path.with_file_name("config.damaged.json");
    fs::rename(path, &kept).context("Your settings couldn't be read, so they were reset.")?;
    let kept = kept.display();
    bail!("Your settings couldn't be read, so they were reset. The old file is {kept}.")
}

fn read(entry: &keyring::Entry) -> Result<Option<String>> {
    match entry.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error).context("couldn't read the saved password"),
    }
}

fn folder_in(directory: &Path) -> PathBuf {
    let folder = directory.join(NAME);
    let former = directory.join(FORMER_NAME);
    if !folder.exists() && former.exists() && fs::rename(&former, &folder).is_err() {
        return former;
    }
    folder
}

pub fn folder() -> Result<PathBuf> {
    let directory = dirs::config_dir().context("no configuration folder")?;
    Ok(folder_in(&directory))
}

fn path() -> Result<PathBuf> {
    Ok(folder()?.join("config.json"))
}
