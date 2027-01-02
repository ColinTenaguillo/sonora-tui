//! The library's records as the shell draws them: playlists, albums,
//! artists, and the page an artist or an album opens.

use crate::catalogue::{RailOf, ReleaseFeed};
use crate::domain::{Credit, Track};

mod account;
pub(crate) mod outline;
mod releases;
mod song;
pub use account::AccountPage;
pub use outline::{Filed, Folder};
pub use releases::{months_before, today, Heard, Release, Releases};
pub use song::{Audience, CreditGroup, Day, Fan, Liker, Person, Place, SongPage, Yours};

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
    /// What that account's page is asked for by, where the service says
    /// who made it.
    pub owner: Option<String>,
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
    /// The service fills it from rules, as Navidrome and Plex do.
    pub smart: bool,
    /// Whether others can find it, which only the owner can change, with
    /// `V`. `None` where there is nothing to change: a playlist on disk.
    pub public: Option<bool>,
    /// When it was last changed, as a track's `added`, where the service
    /// tells.
    pub modified: Option<String>,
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
            owner: None,
            cover: None,
            cover_origin: music::CoverOrigin::Unknown,
            owned: true,
            takes_tracks: true,
            smart: false,
            public: Some(true),
            modified: None,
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
    /// The day it came out, where the service tells more than the year.
    pub released: Option<music::ReleaseDate>,
    /// When it joined the library, as a track's `added`.
    pub added: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
    /// When they joined the library, as a track's `added`.
    pub added: Option<String>,
}

/// The ids of everything the user has favourited, in one reply: albums,
/// playlists and artists. What the key that toggles a favourite reads to
/// know which way to go, without walking the three collections. A kind
/// the service could not list is `None`, so its marks stay as they were:
/// an empty list would take every one of them off.
#[derive(Debug, Clone, Default)]
pub struct FavouriteIds {
    /// Each with when it was liked, where the service tells.
    pub albums: Option<Vec<(String, Option<String>)>>,
    pub playlists: Option<Vec<String>>,
    /// As `albums`.
    pub artists: Option<Vec<(String, Option<String>)>>,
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

/// What a service wrote about an artist, ready to draw: its words, the
/// paragraphs a blank line apart, and the stretches of them it set in
/// italics. Made by [`prose`] alone, so each stretch lies in the words.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Prose {
    text: String,
    slanted: Vec<std::ops::Range<usize>>,
}

impl Prose {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The stretches to slant, in bytes of the text and in its order.
    pub fn slanted(&self) -> &[std::ops::Range<usize>] {
        &self.slanted
    }
}

#[cfg(test)]
impl From<&str> for Prose {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

#[cfg(test)]
impl From<String> for Prose {
    fn from(text: String) -> Self {
        let slanted = Vec::new();
        Self { text, slanted }
    }
}

/// Where italics begin and end in a text whose tags were read: two letters
/// no service writes, taken out of what it wrote before its tags are read.
const SLANT: [char; 2] = ['\u{e000}', '\u{e001}'];

/// What a service `wrote` about an artist as its paragraphs, a blank line
/// apart, divided as Sonora divides it: by the blank lines it has, the
/// single breaks between them kept, and with none every line is a
/// paragraph. Its markup is dropped, as Sonora drops it: the link Last.fm
/// ends a summary with keeps its words, and what Apple sets in italics is
/// slanted. `None` where it wrote no words.
pub fn prose(wrote: &str) -> Option<Prose> {
    let marked = marked(wrote);
    let blank = |line: &&str| {
        line.chars()
            .all(|c| c.is_whitespace() || SLANT.contains(&c))
    };
    let lines: Vec<&str> = marked.lines().map(str::trim).collect();
    let first = lines.iter().position(|line| !blank(line))?;
    let last = lines.iter().rposition(|line| !blank(line))?;
    let lines = &lines[first..=last];
    let paragraphs: Vec<String> = match lines.iter().any(blank) {
        true => {
            let blocks = lines.split(blank);
            let kept = blocks.filter(|block| !block.is_empty());
            kept.map(|block| block.join("\n")).collect()
        }
        false => lines.iter().map(|line| (*line).to_owned()).collect(),
    };
    let (mut text, mut slanted, mut from) = (String::new(), Vec::new(), None);
    for c in paragraphs.join("\n\n").chars() {
        match SLANT.iter().position(|mark| *mark == c) {
            Some(0) => from = Some(text.len()),
            Some(_) => {
                let from = from.take().filter(|from| *from < text.len());
                slanted.extend(from.map(|from| from..text.len()));
            }
            None => text.push(c),
        }
    }
    Some(Prose { text, slanted })
}

/// What a service `wrote` with its tags read: italics become the two marks
/// of [`SLANT`], a tag that ends a line a line break, and any other
/// nothing. A `<` that opens no tag is a letter like any other.
fn marked(wrote: &str) -> String {
    let wrote = wrote.replace(SLANT, "");
    let mut read = String::with_capacity(wrote.len());
    let mut rest = wrote.as_str();
    while let Some(at) = rest.find('<') {
        let (before, after) = rest.split_at(at);
        read.push_str(before);
        let Some((name, len)) = tag(after) else {
            read.push('<');
            rest = &after[1..];
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "i" => read.push(SLANT[0]),
            "/i" => read.push(SLANT[1]),
            "br" | "p" | "/p" | "div" | "/div" | "li" | "/li" => read.push('\n'),
            _ => {}
        }
        rest = &after[len..];
    }
    read + rest
}

/// The tag `text` begins with: its name, after the `/` of one that closes,
/// and how many bytes it takes. A name is a word right after the `<`, so
/// that an address, a link or a heart someone wrote between angle brackets,
/// or "Tyranny >For You<", is none.
fn tag(text: &str) -> Option<(&str, usize)> {
    let inner = text.strip_prefix('<')?;
    let end = inner.find(['<', '>'])?;
    let body = inner[..end].trim_end_matches('/');
    let name = body.split_whitespace().next()?;
    let word = name.strip_prefix('/').unwrap_or(name);
    let named = word.starts_with(|c: char| c.is_ascii_alphabetic())
        && word.chars().all(|c| c.is_ascii_alphanumeric());
    let closed = inner[end..].starts_with('>');
    (closed && named && body.starts_with(name)).then_some((name, end + 2))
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
    pub bio: Option<Prose>,
    pub top_tracks: Vec<Track>,
    /// Whether the artist has more songs than `top_tracks` lists, as far
    /// as their service and their records tell: what "See all" then opens.
    /// Never on an album's page, which lists all of its own.
    pub more_tracks: bool,
    pub albums: Vec<Album>,
    /// EPs and singles, which the web client shows as its own row under the
    /// albums. On an album's page, the album's other versions.
    pub singles: Vec<Album>,
    /// Records the artist appears on rather than made: compilations, other
    /// people's albums.
    pub appears_on: Vec<Album>,
    /// The artists the service lists as similar, which come after an
    /// artist's page as an album's rail does after its own.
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
