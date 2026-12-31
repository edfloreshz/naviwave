use anyhow::{Context as _, Result};
use reqwest::header::{ACCEPT, USER_AGENT};
use serde::Deserialize;

use super::{HTTP, Pending, TIMEOUT, spawn};

const LATEST: &str = "https://api.github.com/repos/edfloreshz/naviwave/releases/latest";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

pub fn latest_version() -> Pending<String> {
    spawn(async {
        let request = HTTP
            .get(LATEST)
            .header(USER_AGENT, "naviwave")
            .header(ACCEPT, "application/vnd.github+json")
            .timeout(TIMEOUT);
        let answer = request.send().await?.error_for_status()?;
        let release: Release = serde_json::from_slice(&answer.bytes().await?)?;
        version(&release.tag_name)
    })
}

fn version(tag: &str) -> Result<String> {
    let version = tag.trim_start_matches('v');
    numbers(version).context("the release has no version number")?;
    Ok(version.to_owned())
}

pub fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}
