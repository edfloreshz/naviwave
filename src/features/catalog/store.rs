use std::{fs, path::Path};

use anyhow::Result;

use crate::subsonic::Contents;

const FORMAT: u32 = 1;
const FILE: &str = "library.json";

pub fn load(folder: &Path) -> Option<Contents> {
    let bytes = fs::read(folder.join(FILE)).ok()?;
    let (format, contents): (u32, Contents) = serde_json::from_slice(&bytes).ok()?;
    (format == FORMAT).then_some(contents)
}

pub fn save(folder: &Path, contents: &Contents) -> Result<()> {
    fs::create_dir_all(folder)?;
    let partial = folder.join("library.partial");
    fs::write(&partial, serde_json::to_vec(&(FORMAT, contents))?)?;
    fs::rename(partial, folder.join(FILE))?;
    Ok(())
}
