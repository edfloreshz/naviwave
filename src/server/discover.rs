use anyhow::{Context as _, Result, anyhow, bail};
use reqwest::Url;
use serde_json::Value;

use super::{HTTP, Pending, TIMEOUT, spawn};
use crate::config::Kind;

#[derive(Clone, Debug)]
pub struct Server {
    pub url: String,
    pub name: String,
    pub kind: Kind,
}

impl Server {
    pub fn host(&self) -> String {
        host_of(&self.url)
    }

    pub fn from_url(url: &str, kind: Kind) -> Self {
        Self {
            url: url.into(),
            name: "Your server".into(),
            kind,
        }
    }

    pub fn is_insecure(&self) -> bool {
        let Ok(url) = Url::parse(&self.url) else {
            return false;
        };
        let host = url.host_str().unwrap_or_default();
        url.scheme() == "http" && !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    }
}

pub fn find_server(address: &str) -> Pending<Server> {
    let address = address.trim().to_owned();
    spawn(async move {
        if address.is_empty() {
            bail!("Enter your server's address.");
        }
        if address.contains("://") {
            return probe(&address).await;
        }
        match probe(&format!("https://{address}")).await {
            Ok(server) => Ok(server),
            Err(error) => probe(&format!("http://{address}")).await.or(Err(error)),
        }
    })
}

async fn probe(address: &str) -> Result<Server> {
    let invalid = "That doesn't look like a valid address.";
    let mut url = Url::parse(address).context(invalid)?;
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        bail!(invalid);
    }
    url.set_query(None);
    url.set_fragment(None);
    url.set_username("").ok();
    url.set_password(None).ok();
    let entered = url.clone();
    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix("/app").unwrap_or(path);
    let path = format!("{path}/rest/ping");
    url.set_path(&path);
    url.set_query(Some("v=1.16.1&c=naviwave&f=json"));

    let host = url.host_str().unwrap_or_default().to_owned();
    let (mut url, body) = fetch(url, &host).await?;
    let subsonic = body
        .get("subsonic-response")
        .zip(url.path().strip_suffix("/rest/ping").map(ToOwned::to_owned));
    let Some((info, path)) = subsonic else {
        return probe_jellyfin(entered, &host).await;
    };
    url.set_path(&path);

    let mut name = info["type"].as_str().unwrap_or("Subsonic").to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Ok(found(url, name, Kind::Subsonic))
}

async fn probe_jellyfin(mut url: Url, host: &str) -> Result<Server> {
    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix("/index.html").unwrap_or(path);
    let path = path.strip_suffix("/web").unwrap_or(path);
    let path = format!("{path}/System/Info/Public");
    url.set_path(&path);

    let (mut url, body) = fetch(url, host).await?;
    let missing = || anyhow!("There's no Navidrome, Subsonic or Jellyfin server at {host}.");
    let product = body["ProductName"].as_str().unwrap_or_default();
    if !product.starts_with("Jellyfin") {
        return Err(missing());
    }
    let path = url
        .path()
        .strip_suffix("/System/Info/Public")
        .ok_or_else(missing)?
        .to_owned();
    url.set_path(&path);
    Ok(found(url, "Jellyfin".into(), Kind::Jellyfin))
}

async fn fetch(url: Url, host: &str) -> Result<(Url, Value)> {
    let unreachable = format!("Couldn't reach {host}. Check the address and your connection.");
    let response = HTTP
        .get(url)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| anyhow!(unreachable.clone()))?;
    let url = response.url().clone();
    let body = response.bytes().await.map_err(|_| anyhow!(unreachable))?;
    Ok((url, serde_json::from_slice(&body).unwrap_or_default()))
}

fn found(mut url: Url, name: String, kind: Kind) -> Server {
    url.set_query(None);
    Server {
        url: url.as_str().trim_end_matches('/').into(),
        name,
        kind,
    }
}

pub fn host_of(url: &str) -> String {
    url.split_once("://").map_or(url, |(_, host)| host).into()
}
