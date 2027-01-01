use std::sync::Arc;

use anyhow::{Context as _, Result, anyhow, ensure};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    Jellyfin,
    wire::{Item, Page},
};
use crate::server::{Pending, Playlist, PlaylistChange, Problem, Song, relocate, spawn};

const SONGS_PER_REQUEST: usize = 100;

impl Jellyfin {
    pub fn playlists(&self) -> Pending<Vec<Playlist>> {
        let server = self.clone();
        spawn(async move {
            let user = server.session().await?.user.clone();
            let query = [
                ("userId", user.as_str()),
                ("includeItemTypes", "Playlist"),
                ("recursive", "true"),
                ("fields", "ChildCount"),
            ];
            let found: Page<Item> = server.get("Items", &query).await?;
            let mut playlists = Vec::new();
            for item in found.items {
                if item.media_type.as_deref() == Some("Video") {
                    continue;
                }
                playlists.push(Playlist {
                    editable: server.editable(&item.id).await?,
                    id: item.id,
                    name: item.name,
                    count: item.child_count.unwrap_or_default(),
                    changed: None,
                    songs: None,
                });
            }
            Ok(playlists)
        })
    }

    pub fn playlist(&self, id: &str) -> Pending<Playlist> {
        let server = self.clone();
        let id = id.to_owned();
        spawn(async move { server.fetch(&id).await })
    }

    pub fn create_playlist(&self, name: &str, songs: &[Arc<Song>]) -> Pending<Playlist> {
        let server = self.clone();
        let name = name.to_owned();
        let songs = ids(songs);
        spawn(async move {
            let user = server.session().await?.user.clone();
            let body = json!({
                "Name": name,
                "Ids": songs,
                "UserId": user,
                "MediaType": "Audio",
                "IsPublic": false,
            });
            let reply = server
                .call(Method::POST, "Playlists", &[], Some(&body))
                .await?;
            let reply: Value = serde_json::from_slice(&reply).unwrap_or_default();
            let id = reply["Id"]
                .as_str()
                .context("the server didn't create the playlist")?;
            server.fetch(id).await
        })
    }

    pub fn change_playlist(
        &self,
        id: &str,
        known: Option<&[Arc<Song>]>,
        change: &PlaylistChange,
    ) -> Pending<Option<Playlist>> {
        let server = self.clone();
        let id = id.to_owned();
        let known = known.map(ids);
        let change = change.clone();
        spawn(async move {
            match change {
                PlaylistChange::Delete => {
                    let path = format!("Items/{id}");
                    server.call(Method::DELETE, &path, &[], None).await?;
                    return Ok(None);
                }
                PlaylistChange::Rename(name) => {
                    server.update(&id, json!({ "Name": name })).await?;
                }
                PlaylistChange::Add(songs) => {
                    let user = server.session().await?.user.clone();
                    let path = format!("Playlists/{id}/Items");
                    for songs in ids(&songs).chunks(SONGS_PER_REQUEST) {
                        let songs = songs.join(",");
                        let query = [("ids", songs.as_str()), ("userId", &user)];
                        server.call(Method::POST, &path, &query, None).await?;
                    }
                }
                PlaylistChange::Remove(removed) => {
                    let mut songs = server.check(&id, known.as_deref()).await?;
                    let mut places = 0..;
                    songs.retain(|_| places.next().is_none_or(|place| !removed.contains(&place)));
                    server.update(&id, json!({ "Ids": songs })).await?;
                }
                PlaylistChange::Move { from, to } => {
                    let mut songs = server.check(&id, known.as_deref()).await?;
                    let last = from.iter().copied().max().unwrap_or(to).max(to);
                    ensure!(last < songs.len(), "that song is gone");
                    relocate(&mut songs, &from, to);
                    server.update(&id, json!({ "Ids": songs })).await?;
                }
            }
            server.fetch(&id).await.map(Some)
        })
    }

    async fn update(&self, id: &str, body: Value) -> Result<()> {
        let path = format!("Playlists/{id}");
        self.call(Method::POST, &path, &[], Some(&body)).await?;
        Ok(())
    }

    async fn editable(&self, id: &str) -> Result<bool> {
        let user = self.session().await?.user.clone();
        let path = format!("Playlists/{id}/Users/{user}");
        match self.get::<Value>(&path, &[]).await {
            Ok(found) => Ok(found["CanEdit"].as_bool().unwrap_or_default()),
            Err(error) if Problem::is_refused(&error) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn entries(&self, id: &str) -> Result<Vec<Item>> {
        let user = self.session().await?.user.clone();
        let path = format!("Playlists/{id}/Items");
        let query = [
            ("userId", user.as_str()),
            ("fields", "Genres,DateCreated,MediaSources"),
        ];
        Ok(self.get::<Page<Item>>(&path, &query).await?.items)
    }

    async fn fetch(&self, id: &str) -> Result<Playlist> {
        let user = self.session().await?.user.clone();
        let path = format!("Items/{id}");
        let item: Item = self.get(&path, &[("userId", &user)]).await?;
        let songs = self.entries(id).await?;
        Ok(Playlist {
            id: item.id,
            name: item.name,
            editable: self.editable(id).await?,
            count: songs.len(),
            changed: None,
            songs: Some(songs.into_iter().map(Song::from).map(Arc::new).collect()),
        })
    }

    async fn check(&self, id: &str, known: Option<&[String]>) -> Result<Vec<String>> {
        let current = self.entries(id).await?;
        let current: Vec<String> = current.into_iter().map(|song| song.id).collect();
        if known != Some(&current) {
            return Err(anyhow!("it was changed somewhere else, please try again"));
        }
        Ok(current)
    }
}

fn ids(songs: &[Arc<Song>]) -> Vec<String> {
    songs.iter().map(|song| song.id.clone()).collect()
}
