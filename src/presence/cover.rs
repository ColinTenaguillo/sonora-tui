//! The pictures a status shows that have to be looked up: the cover,
//! when the service's own may not go to Discord, found as Sonora's status
//! finds it, by the MusicBrainz release a file's tags name, then by name
//! on Deezer, iTunes and MusicBrainz; and the artist's picture, which the
//! service gives.

use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::time::Duration;

use artwork::{ArtworkQuery, ArtworkSearch};

/// The longest image address Discord takes, in UTF-16 units.
const MAX_IMAGE_UNITS: usize = 300;
/// How long a search may take before it counts as failed: a catalogue
/// that never answers would otherwise hold the album's cover back for as
/// long as it plays. Long enough for the Cover Art Archive to give up on
/// both ids of a file's tags, ten seconds each, and the catalogues still
/// to be asked by name.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(45);
/// How many pictures found are kept, of each kind. Any of them is only a
/// lookup saved, so which one goes when the cache is full does not
/// matter.
const KEPT: usize = 128;

/// Whether Discord can show the picture at `url`: it fetches https
/// alone, and refuses an address past its length limit.
pub fn shareable(url: &str) -> bool {
    url.starts_with("https://") && url.encode_utf16().count() <= MAX_IMAGE_UNITS
}

/// A search to make, for the cover of a track whose own may not go.
#[derive(Debug)]
pub struct Search {
    pub query: ArtworkQuery,
}

impl Search {
    /// Its client is made here rather than kept: one cannot be made before
    /// the TLS provider is installed, and a search is made once an album.
    pub async fn run(self) -> Found {
        let search = ArtworkSearch::new();
        let cover = match tokio::time::timeout(SEARCH_TIMEOUT, search.find(&self.query)).await {
            Ok(found) => found.map_err(|error| format!("{error:#}")),
            Err(_) => Err(format!("no answer in {SEARCH_TIMEOUT:?}")),
        };
        Found {
            query: self.query,
            cover,
        }
    }
}

/// What a search came back with: a cover, none trusted, or why no
/// catalogue could say.
#[derive(Debug, Clone)]
pub struct Found {
    pub query: ArtworkQuery,
    pub cover: Result<Option<String>, String>,
}

/// Pictures looked up by what finds them, so that none is looked up
/// twice.
#[derive(Debug)]
pub struct Looked<K> {
    found: HashMap<K, Option<String>>,
    /// The lookup under way: a status told meanwhile does not start it
    /// again.
    asked: Option<K>,
    /// The lookup that failed last, which counts as a miss until another
    /// starts: an outage is not asked about on every word to Discord.
    failed: Option<K>,
}

/// The covers looked up.
pub type Covers = Looked<ArtworkQuery>;
/// The artists' pictures, by the service's slug and the artist's id there.
pub type Portraits = Looked<(&'static str, String)>;

impl<K> Default for Looked<K> {
    fn default() -> Self {
        Self {
            found: HashMap::new(),
            asked: None,
            failed: None,
        }
    }
}

impl<K: Eq + Hash + Clone + Debug> Looked<K> {
    /// The picture found for `key`, or none yet, and whether to look it
    /// up now.
    pub fn of(&mut self, key: &K) -> (Option<String>, bool) {
        if let Some(found) = self.found.get(key) {
            return (found.clone(), false);
        }
        if [&self.asked, &self.failed].contains(&&Some(key.clone())) {
            return (None, false);
        }
        self.asked = Some(key.clone());
        self.failed = None;
        (None, true)
    }

    /// Keeps what a lookup came back with, and says whether it is a
    /// picture for the lookup under way, which the status is to be told
    /// again with. One for a track no longer playing is kept as well: it
    /// is just as true.
    pub fn found(&mut self, key: K, answer: Result<Option<String>, String>) -> bool {
        let latest = self.asked.as_ref() == Some(&key);
        if latest {
            self.asked = None;
        }
        let shown = latest && matches!(answer, Ok(Some(_)));
        match answer {
            Ok(picture) => {
                tracing::debug!(?key, ?picture, "picture looked up for Discord");
                if self.found.len() >= KEPT && !self.found.contains_key(&key) {
                    let evicted = self.found.keys().next().cloned();
                    evicted.map(|evicted| self.found.remove(&evicted));
                }
                self.found.insert(key, picture);
            }
            Err(why) => {
                tracing::info!(?key, %why, "no picture looked up for Discord");
                self.failed = Some(key);
            }
        }
        shown
    }
}

impl Covers {
    /// The cover found for `track`, or none yet, and the search to make
    /// for it when none was made.
    pub fn of_track(&mut self, track: &music::Track) -> (Option<String>, Option<Search>) {
        let Some(query) = ArtworkQuery::for_track(track) else {
            return (None, None);
        };
        let (cover, ask) = self.of(&query);
        (cover, ask.then_some(Search { query }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(album: usize) -> music::Track {
        music::Track {
            artists: "Miles Davis".into(),
            album: format!("Album {album}").into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_covers_kept_stop_at_their_cap_and_one_answered_again_takes_no_room() {
        let mut covers = Covers::default();
        for album in 0..=KEPT {
            let (_, search) = covers.of_track(&track(album));
            let query = search.expect("searched").query;
            let shown = covers.found(query, Ok(None));
            assert!(!shown, "nothing to show");
            assert_eq!(covers.found.len(), (album + 1).min(KEPT), "{album}");
        }
        let kept = covers.found.keys().next().cloned().expect("kept");
        let cover = Ok(Some("https://e-cdns-images.dzcdn.net/1.jpg".into()));
        assert!(!covers.found(kept, cover), "not asked");
        assert_eq!(covers.found.len(), KEPT, "nothing else let go");
    }
}
