use std::{fs, path::Path};

use anyhow::Result;
use serde::{Serialize, de::DeserializeOwned};

pub const LIBRARY: &str = "library";
pub const PLAYS: &str = "plays";

const FORMAT: u32 = 2;

pub fn load<T: DeserializeOwned>(folder: &Path, name: &str) -> Option<T> {
    let bytes = fs::read(folder.join(name).with_extension("json")).ok()?;
    let (format, contents): (u32, T) = serde_json::from_slice(&bytes).ok()?;
    (format == FORMAT).then_some(contents)
}

pub fn save<T: Serialize>(folder: &Path, name: &str, contents: &T) -> Result<()> {
    fs::create_dir_all(folder)?;
    let partial = folder.join(name).with_extension("partial");
    fs::write(&partial, serde_json::to_vec(&(FORMAT, contents))?)?;
    fs::rename(partial, folder.join(name).with_extension("json"))?;
    Ok(())
}
