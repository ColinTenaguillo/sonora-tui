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
    /// Those kept in `file`, none where it is not there or cannot be read.
    pub fn open(file: PathBuf) -> Self {
        let counts = load(&file).unwrap_or_default();
        Self {
            file: Some(file),
            counts,
        }
    }

    /// The song `id` of `service` started at `now`.
    pub fn count(&mut self, service: &str, id: &TrackId, now: i64) {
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
        std::fs::remove_dir_all(dir).unwrap();
    }
}
