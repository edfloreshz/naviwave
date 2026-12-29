use std::sync::Arc;

use anyhow::{Result, anyhow, ensure};
use opensubsonic::{
    Client,
    data::{Playlist as Listed, PlaylistWithSongs},
};

use super::{Playlist, PlaylistChange, Song, Subsonic, relocate, request, spawn};
use opensubsonic::UpdatePlaylistOptions;

const SONGS_PER_REQUEST: usize = 100;

impl Subsonic {
    pub fn playlists(&self) -> impl Future<Output = Result<Vec<Playlist>>> + use<> {
        let client = self.client.clone();
        let user = self.username.clone();
        spawn(async move {
            let found = request(client.get_playlists(None)).await?;
            Ok(found
                .into_iter()
                .map(|listed| described(listed, &user))
                .collect())
        })
    }

    pub fn playlist(&self, id: &str) -> impl Future<Output = Result<Playlist>> + use<> {
        let client = self.client.clone();
        let user = self.username.clone();
        let id = id.to_owned();
        spawn(async move { fetch(&client, &id, &user).await })
    }

    pub fn create_playlist(
        &self,
        name: &str,
        songs: &[Arc<Song>],
    ) -> impl Future<Output = Result<Playlist>> + use<> {
        let client = self.client.clone();
        let user = self.username.clone();
        let name = name.to_owned();
        let songs = ids(songs);
        spawn(async move {
            let first: Vec<&str> = songs
                .iter()
                .take(SONGS_PER_REQUEST)
                .map(String::as_str)
                .collect();
            let created = request(client.create_playlist(None, Some(&name), &first)).await?;
            let rest = songs.get(SONGS_PER_REQUEST..).unwrap_or_default();
            add(&client, &created.id, rest).await?;
            fetch(&client, &created.id, &user).await
        })
    }

    pub fn change_playlist(
        &self,
        id: &str,
        known: Option<&[Arc<Song>]>,
        change: &PlaylistChange,
    ) -> impl Future<Output = Result<Option<Playlist>>> + use<> {
        let client = self.client.clone();
        let user = self.username.clone();
        let id = id.to_owned();
        let known = known.map(ids);
        let change = change.clone();
        spawn(async move {
            let options = UpdatePlaylistOptions::new();
            match change {
                PlaylistChange::Delete => {
                    request(client.delete_playlist(&id)).await?;
                    return Ok(None);
                }
                PlaylistChange::Rename(name) => {
                    request(client.update_playlist(&id, &options.name(name))).await?;
                }
                PlaylistChange::Add(songs) => add(&client, &id, &ids(&songs)).await?,
                PlaylistChange::Remove(mut removed) => {
                    check(&client, &id, known.as_deref()).await?;
                    removed.sort_unstable_by(|a, b| b.cmp(a));
                    for removed in removed.chunks(SONGS_PER_REQUEST) {
                        let removed = removed.iter().map(|index| *index as i32);
                        let options = UpdatePlaylistOptions::new().remove_indexes(removed);
                        request(client.update_playlist(&id, &options)).await?;
                    }
                }
                PlaylistChange::Move { from, to } => {
                    let mut songs = check(&client, &id, known.as_deref()).await?;
                    let last = from.iter().copied().max().unwrap_or(to).max(to);
                    ensure!(last < songs.len(), "that song is gone");
                    relocate(&mut songs, &from, to);
                    let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
                    request(client.create_playlist(Some(&id), None, &songs)).await?;
                }
            }
            fetch(&client, &id, &user).await.map(Some)
        })
    }
}

async fn fetch(client: &Client, id: &str, user: &str) -> Result<Playlist> {
    let PlaylistWithSongs {
        id,
        name,
        owner,
        song_count,
        changed,
        readonly,
        entry,
        ..
    } = request(client.get_playlist(id)).await?;
    Ok(Playlist {
        id,
        name,
        editable: editable(readonly, owner, user),
        count: song_count.unwrap_or(entry.len() as i64).max(0) as usize,
        changed,
        songs: Some(entry.into_iter().map(Song::from).map(Arc::new).collect()),
    })
}

async fn add(client: &Client, id: &str, songs: &[String]) -> Result<()> {
    for songs in songs.chunks(SONGS_PER_REQUEST) {
        let options = UpdatePlaylistOptions::new().add_songs(songs);
        request(client.update_playlist(id, &options)).await?;
    }
    Ok(())
}

async fn check(client: &Client, id: &str, known: Option<&[String]>) -> Result<Vec<String>> {
    let current = request(client.get_playlist(id)).await?.entry;
    let current: Vec<String> = current.into_iter().map(|song| song.id).collect();
    if known != Some(&current) {
        return Err(anyhow!("it was changed somewhere else, please try again"));
    }
    Ok(current)
}

fn described(listed: Listed, user: &str) -> Playlist {
    Playlist {
        id: listed.id,
        name: listed.name,
        editable: editable(listed.readonly, listed.owner, user),
        count: listed.song_count.unwrap_or_default().max(0) as usize,
        changed: listed.changed,
        songs: None,
    }
}

fn editable(readonly: Option<bool>, owner: Option<String>, user: &str) -> bool {
    match readonly {
        Some(readonly) => !readonly,
        None => owner.is_none_or(|owner| owner.eq_ignore_ascii_case(user)),
    }
}

fn ids(songs: &[Arc<Song>]) -> Vec<String> {
    songs.iter().map(|song| song.id.clone()).collect()
}
