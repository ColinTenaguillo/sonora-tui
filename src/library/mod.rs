//! The library's records as the shell draws them: playlists, albums,
//! artists, and the page an artist or an album opens.

use crate::catalogue::{RailOf, ReleaseFeed};
use crate::domain::{Credit, Track};

pub(crate) mod outline;
mod releases;
mod song;
pub use outline::{Filed, Folder};
pub use releases::{months_before, today, Heard, Release, Releases};
pub use song::{Audience, CreditGroup, Day, Fan, Person, Place, SongPage, Yours};

#[derive(Debug, Clone)]
pub struct Playlist {
    pub uuid: String,
    pub title: String,
    pub track_count: u32,
    /// Running time, as the web client shows under the count.
    pub duration: Option<std::time::Duration>,
    /// Who made it. TIDAL's editorial playlists have no user behind them, so
    /// the web client shows "TIDAL" there and so do we.
    pub creator: String,
    pub cover: Option<String>,
    /// Whose picture the cover is, the listener's or the service's own,
    /// where the service says: only the listener's can be taken off.
    pub cover_origin: music::CoverOrigin,
    /// The account's own, so it can be renamed, deleted or made private:
    /// the service says.
    pub owned: bool,
    /// Whether tracks can be added, taken out or moved by hand: one of the
    /// account's own or one shared with it, less one the service fills
    /// itself, as a Navidrome smart playlist. sonora's rule.
    pub takes_tracks: bool,
    /// Whether others can find it, which only the owner can change, with
    /// `V`. `None` where there is nothing to change: a playlist on disk.
    pub public: Option<bool>,
}

impl Playlist {
    /// A playlist with only the fields a caller cares about set. Tests and
    /// previews want a title and a count, not five fields of ceremony.
    pub fn sample(title: &str, track_count: u32) -> Self {
        Self {
            uuid: String::new(),
            title: title.into(),
            track_count,
            duration: None,
            creator: "Coco".into(),
            cover: None,
            cover_origin: music::CoverOrigin::Unknown,
            owned: true,
            takes_tracks: true,
            public: Some(true),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    /// Those of the artists it is credited to who have a page, in the order
    /// credited: what `a` opens from its card. `artist` names them all.
    pub artists: Vec<Credit>,
    /// Release year. Absent rather than guessed when the date is missing or
    /// malformed — a wrong year is worse than none.
    pub year: Option<String>,
    pub cover: Option<String>,
    pub track_count: u32,
    /// Whether its lyrics are explicit: its card says so among the other
    /// versions of an album, where a clean one often has the same name.
    pub explicit: bool,
}

#[derive(Debug, Clone)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
}

/// The ids of everything the user has favourited, in one reply: albums,
/// playlists and artists. What the key that toggles a favourite reads to
/// know which way to go, without walking the three collections. A kind
/// the service could not list is `None`, so its marks stay as they were:
/// an empty list would take every one of them off.
#[derive(Debug, Clone, Default)]
pub struct FavouriteIds {
    pub albums: Option<Vec<String>>,
    pub playlists: Option<Vec<String>>,
    pub artists: Option<Vec<String>>,
    /// Its place among the readings: see `Session::ask`.
    pub asked: u64,
}

/// Which page this is. An album's page is the artist's shape -- a cover,
/// a name, a blurb, a list of tracks, rows of related records -- so it is
/// the same struct, and this says what the header draws and what `F`
/// favourites.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    #[default]
    Artist,
    Album,
}

/// What Sonora's album page says of the album around its tracks.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AboutAlbum {
    /// What kind of release it is: "Album", "EP".
    pub kind: &'static str,
    /// Who it is credited to, as the service writes it.
    pub artist: String,
    pub released: Option<Day>,
    /// How many of its songs the service counts and does not list, as one
    /// it no longer plays.
    pub unlisted: usize,
    /// Its copyright notices with their sign, or its label where it has
    /// none.
    pub notices: Vec<String>,
}

/// What a service lists under an album's songs. It comes after the page,
/// which does not wait for it.
#[derive(Debug, Default, Clone)]
pub struct AlbumRail {
    /// The album's other versions: its deluxe, clean or remastered ones.
    pub versions: Vec<Album>,
    /// More records by the album's artists, where the service lists no
    /// other: Sonora heads the same records one way or the other.
    pub by_artist: Vec<Album>,
    /// Records like the album, some of them by other artists.
    pub related: Vec<Album>,
    pub artists: Vec<Artist>,
}

/// What a service `wrote` about an artist as its paragraphs, a blank line
/// apart, divided as Sonora divides it: by the blank lines it has, the
/// single breaks between them kept, and with none every line is a
/// paragraph. `None` where it wrote no words.
pub fn prose(wrote: &str) -> Option<String> {
    let lines: Vec<&str> = wrote.trim().lines().map(str::trim).collect();
    let paragraphs: Vec<String> = match lines.contains(&"") {
        true => {
            let blocks = lines.split(|line| line.is_empty());
            let kept = blocks.filter(|block| !block.is_empty());
            kept.map(|block| block.join("\n")).collect()
        }
        false => lines.into_iter().map(str::to_owned).collect(),
    };
    Some(paragraphs.join("\n\n")).filter(|prose| !prose.is_empty())
}

/// Everything an artist's page shows -- or an album's, see [`PageKind`].
#[derive(Debug, Default, Clone)]
pub struct ArtistPage {
    pub kind: PageKind,
    pub id: String,
    pub name: String,
    /// What an album's page says of it under its name. An artist has none.
    pub about: Option<AboutAlbum>,
    /// What an album's page keeps to ask its service, once it is up, for
    /// what it lists under the album's songs. An artist's page has none.
    pub rail: Option<RailOf>,
    /// How many follow them: the "23.8K fans" the web puts under the name.
    /// Only v2 has it, and that request is best-effort.
    pub fans: Option<u64>,
    pub picture: Option<String>,
    /// The artist's own blurb, when TIDAL has one. Editorial rather than
    /// generated, so plenty of artists have none — Prince has six thousand
    /// words and Kaaris nothing at all. Its paragraphs a blank line apart,
    /// as [`prose`] leaves them.
    pub bio: Option<String>,
    pub top_tracks: Vec<Track>,
    pub albums: Vec<Album>,
    /// EPs and singles, which the web client shows as its own row under the
    /// albums. On an album's page, the album's other versions.
    pub singles: Vec<Album>,
    /// Records the artist appears on rather than made: compilations, other
    /// people's albums.
    pub appears_on: Vec<Album>,
    pub similar: Vec<Artist>,
    /// The playlists the artist put together, where the service keeps
    /// them apart from the records, as SoundCloud does.
    pub playlists: Vec<Playlist>,
    /// The rest of the albums, EPs and singles, where the service hands
    /// the singles out a page at a time, until the last page is read. An
    /// album's page has none.
    pub releases: Option<ReleaseFeed>,
}

impl ArtistPage {
    /// Whether this is the page of the album `id`.
    pub fn is_album(&self, id: &str) -> bool {
        self.kind == PageKind::Album && self.id == id
    }
}
