mod links;
mod page;

use crate::subsonic::Artist;

pub use links::{ArtistHandler, artist_handler, artist_links, song_credits};
pub use page::ArtistsPage;

pub struct OpenArtist(pub Artist);
