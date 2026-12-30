use anyhow::{Context as _, Result, anyhow, bail};
use reqwest::Url;
use serde_json::Value;

use super::{HTTP, TIMEOUT, spawn};

#[derive(Clone, Debug)]
pub struct Server {
    pub url: String,
    pub name: String,
}

impl Server {
    pub fn from_url(url: &str) -> Self {
        Self {
            url: url.into(),
            name: "Your server".into(),
        }
    }

    pub fn host(&self) -> String {
        self.url
            .split_once("://")
            .map_or(self.url.as_str(), |(_, host)| host)
            .into()
    }

    pub fn is_insecure(&self) -> bool {
        let Ok(url) = Url::parse(&self.url) else {
            return false;
        };
        let host = url.host_str().unwrap_or_default();
        url.scheme() == "http" && !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    }
}

pub fn find_server(address: &str) -> impl Future<Output = Result<Server>> + use<> {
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
    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix("/app").unwrap_or(path);
    let path = format!("{path}/rest/ping");
    url.set_path(&path);
    url.set_query(Some("v=1.16.1&c=naviwave&f=json"));
    url.set_fragment(None);
    url.set_username("").ok();
    url.set_password(None).ok();

    let host = url.host_str().unwrap_or_default().to_owned();
    let unreachable = format!("Couldn't reach {host}. Check the address and your connection.");
    let response = HTTP
        .get(url)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| anyhow!(unreachable.clone()))?;
    let mut url = response.url().clone();
    let body = response.bytes().await.map_err(|_| anyhow!(unreachable))?;
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let missing = || anyhow!("There's no Navidrome or Subsonic server at {host}.");
    let info = body.get("subsonic-response").ok_or_else(missing)?;
    let path = url
        .path()
        .strip_suffix("/rest/ping")
        .ok_or_else(missing)?
        .to_owned();
    url.set_path(&path);
    url.set_query(None);

    let mut name = info["type"].as_str().unwrap_or("Subsonic").to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Ok(Server {
        url: url.as_str().trim_end_matches('/').into(),
        name,
    })
}
