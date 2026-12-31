mod artist;
mod links;
mod page;
mod saved;

use crate::server::Artist;

pub use artist::ArtistPage;
pub use links::{ArtistHandler, artist_handler, artist_links, song_credits};
pub use page::ArtistsPage;
pub use saved::forget as forget_saved;

pub struct OpenArtist(pub Artist);
