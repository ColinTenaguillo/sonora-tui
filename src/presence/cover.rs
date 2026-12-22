//! The cover a status shows when the service's own may not go to Discord:
//! one found by name in the public catalogues Sonora's status asks,
//! Deezer, then iTunes, then MusicBrainz.

use std::collections::HashMap;
use std::time::Duration;

use artwork::{ArtworkQuery, ArtworkSearch};

/// The longest image address Discord takes, in UTF-16 units.
const MAX_IMAGE_UNITS: usize = 300;
/// How long a search may take before it counts as failed: a catalogue
/// that never answers would otherwise hold the album's cover back for as
/// long as it plays.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);
/// How many covers found are kept. Any of them is only a search saved, so
/// which one goes when the cache is full does not matter.
const KEPT: usize = 128;

/// Whether Discord can show the picture at `url`: it fetches https
/// alone, and refuses an address past its length limit.
pub fn shareable(url: &str) -> bool {
    url.starts_with("https://") && url.encode_utf16().count() <= MAX_IMAGE_UNITS
}

/// A search to make, for the cover of a track whose own may not go.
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

/// The covers found by name, so that none is searched for twice.
#[derive(Debug, Default)]
pub struct Covers {
    found: HashMap<ArtworkQuery, Option<String>>,
    /// The search under way: a status told meanwhile does not start it
    /// again.
    asked: Option<ArtworkQuery>,
    /// The search that failed last, which counts as a miss until another
    /// starts: an outage is not asked about on every word to Discord.
    failed: Option<ArtworkQuery>,
}

impl Covers {
    /// The cover found for `track`, or none yet, and the search to make
    /// for it when none was made.
    pub fn of(&mut self, track: &music::Track) -> (Option<String>, Option<Search>) {
        let Some(query) = ArtworkQuery::for_track(track) else {
            return (None, None);
        };
        if let Some(found) = self.found.get(&query) {
            return (found.clone(), None);
        }
        if [&self.asked, &self.failed].contains(&&Some(query.clone())) {
            return (None, None);
        }
        self.asked = Some(query.clone());
        self.failed = None;
        (None, Some(Search { query }))
    }

    /// Keeps what a search came back with, and says whether it is a cover
    /// for the search under way, which the status is to be told again
    /// with. One for a track no longer playing is kept as well: it is just
    /// as true.
    pub fn found(&mut self, found: Found) -> bool {
        let latest = self.asked.as_ref() == Some(&found.query);
        if latest {
            self.asked = None;
        }
        let shown = latest && matches!(found.cover, Ok(Some(_)));
        match found.cover {
            Ok(cover) => {
                tracing::debug!(?cover, "cover looked up for Discord");
                if self.found.len() >= KEPT && !self.found.contains_key(&found.query) {
                    let evicted = self.found.keys().next().cloned();
                    evicted.map(|key| self.found.remove(&key));
                }
                self.found.insert(found.query, cover);
            }
            Err(why) => {
                tracing::info!(%why, "no cover looked up for Discord");
                self.failed = Some(found.query);
            }
        }
        shown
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
            let (_, search) = covers.of(&track(album));
            let query = search.expect("searched").query;
            let shown = covers.found(Found {
                query,
                cover: Ok(None),
            });
            assert!(!shown, "nothing to show");
            assert_eq!(covers.found.len(), (album + 1).min(KEPT), "{album}");
        }
        let kept = covers.found.keys().next().cloned().expect("kept");
        let cover = Ok(Some("https://e-cdns-images.dzcdn.net/1.jpg".into()));
        assert!(!covers.found(Found { query: kept, cover }), "not asked");
        assert_eq!(covers.found.len(), KEPT, "nothing else let go");
    }
}
