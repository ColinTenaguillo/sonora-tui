//! How often each song was played here, and when last, kept between runs.
//!
//! The history names the last few songs played and no more; a song's page
//! says how many times it was, however long ago the first.

use std::collections::HashMap;
use std::path::PathBuf;

use super::history::{load, save};
use crate::domain::TrackId;

/// The plays counted, by service and song, beside the history on disk.
#[derive(Debug, Default)]
pub struct Plays {
    /// Where they are kept: nowhere in a test.
    file: Option<PathBuf>,
    /// How many, and when the last started, in seconds since the Unix
    /// epoch.
    counts: HashMap<String, (u64, i64)>,
}

impl Plays {
    /// Those kept in `file`, none where it is not there. One that cannot
    /// be read is put aside under another name, or the next play would be
    /// written over every count it holds.
    pub fn open(file: PathBuf) -> Self {
        let counts: HashMap<_, _> = load(&file).unwrap_or_default();
        if counts.is_empty() && file.exists() {
            let aside = file.with_extension("unread.json");
            if let Err(e) = std::fs::rename(&file, aside) {
                tracing::warn!("could not put {} aside: {e}", file.display());
            }
        }
        Self {
            file: Some(file),
            counts,
        }
    }

    /// The song `id` of `service` started at `now`. Added to what the file
    /// holds by then, as another window of the app counts there too.
    pub fn count(&mut self, service: &str, id: &TrackId, now: i64) {
        if let Some(kept) = self.file.as_deref().and_then(load) {
            self.counts = kept;
        }
        let (count, last) = self.counts.entry(key(service, id)).or_default();
        (*count, *last) = (*count + 1, now);
        if let Some(file) = &self.file {
            save(file, &self.counts);
        }
    }

    /// How many times the song `id` of `service` was played and when last:
    /// none for one never played here.
    pub fn of(&self, service: &str, id: &TrackId) -> Option<(u64, i64)> {
        self.counts.get(&key(service, id)).copied()
    }
}

/// Two services can number their songs alike.
fn key(service: &str, id: &TrackId) -> String {
    format!("{service}:{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plays_of_a_song_are_counted_per_service_and_come_back_the_next_run() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-plays-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plays.json");
        let _ = std::fs::remove_file(&file);
        let song = TrackId::from(7);
        let mut plays = Plays::open(file.clone());
        assert_eq!(plays.of("tidal", &song), None);
        plays.count("tidal", &song, 100);
        plays.count("tidal", &song, 250);
        plays.count("deezer", &song, 300);
        let back = Plays::open(file.clone());
        assert_eq!(back.of("tidal", &song), Some((2, 250)));
        assert_eq!(back.of("deezer", &song), Some((1, 300)));
        assert_eq!(back.of("tidal", &TrackId::from(8)), None);
        // Two windows of the app count on one another's plays.
        let mut other = Plays::open(file.clone());
        plays.count("tidal", &song, 400);
        other.count("tidal", &song, 500);
        assert_eq!(other.of("tidal", &song), Some((4, 500)));

        // One that cannot be read is put aside, not written over.
        std::fs::write(&file, "{broken").unwrap();
        let mut plays = Plays::open(file.clone());
        plays.count("tidal", &song, 600);
        assert_eq!(Plays::open(file.clone()).of("tidal", &song), Some((1, 600)));
        let aside = std::fs::read_to_string(dir.join("plays.unread.json")).unwrap();
        assert_eq!(aside, "{broken");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
