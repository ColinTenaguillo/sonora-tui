//! The songs the service marks as made by AI, taken out of what is still
//! to come in the queue while the listener does not allow them, as Sonora
//! does. The song playing stays, so one started by hand plays to its end.

use std::collections::{HashMap, HashSet};

use crate::domain::{Track, TrackId};

/// How many of the songs coming up are asked about at a time. The rest
/// are asked about as the queue moves toward them, so a long playlist
/// costs no more than the stretch about to play.
pub const LOOKAHEAD: usize = 100;

/// What the service said of the songs to come, and the ask under way.
#[derive(Debug, Default)]
pub struct AiFilter {
    /// What the service answered for each copy asked about, true when it
    /// is made by AI.
    verdicts: HashMap<(TrackId, Judged), bool>,
    ask: Ask,
}

/// Where the last ask stands: one at a time, and its answer lets the
/// next go out.
#[derive(Debug, Default)]
enum Ask {
    #[default]
    Answered,
    /// The songs being asked about.
    Asking(Vec<(TrackId, Judged)>),
    /// The songs of an ask the service did not answer, asked about again
    /// once what is to come changes rather than at every frame.
    Unanswered(Vec<TrackId>),
}

impl Ask {
    /// Whether an ask about `unknown` waits: one is out, or the service
    /// just failed to answer for these very songs.
    fn holds(&self, unknown: &[&Track]) -> bool {
        match self {
            Ask::Answered => false,
            Ask::Asking(_) => true,
            Ask::Unanswered(ids) => unknown.iter().map(|t| &t.id).eq(ids),
        }
    }
}

/// What the services judge a song on beside its id. A copy from an older
/// history may lack its year, TIDAL's flag or the channels YouTube
/// credits, so a fresh copy that has them is asked about again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Judged {
    dated: bool,
    flagged: bool,
    channelled: bool,
}

impl Judged {
    fn of(track: &Track) -> Self {
        Self {
            dated: track.released.is_some(),
            flagged: track.ai,
            channelled: !track.channels.is_empty(),
        }
    }
}

impl AiFilter {
    /// Of `coming`, the songs still to come in play order, the ones known
    /// to be made by AI, and the next ones to ask the service about: none
    /// while an ask is under way, or when they are the ones it last failed
    /// to answer for.
    pub fn sift<'a>(
        &mut self,
        coming: impl Iterator<Item = &'a Track>,
    ) -> (HashSet<TrackId>, Option<Vec<Track>>) {
        let mut known = HashSet::new();
        let mut unknown: Vec<&Track> = Vec::new();
        let mut seen = HashSet::new();
        for track in coming.take(LOOKAHEAD) {
            match self.made_by_ai(track) {
                Some(true) => {
                    known.insert(track.id.clone());
                }
                Some(false) => {}
                None if seen.insert((&track.id, Judged::of(track))) => unknown.push(track),
                None => {}
            }
        }
        if unknown.is_empty() || self.ask.holds(&unknown) {
            return (known, None);
        }
        let asked = unknown.iter().map(|t| (t.id.clone(), Judged::of(t)));
        self.ask = Ask::Asking(asked.collect());
        (known, Some(unknown.into_iter().cloned().collect()))
    }

    /// What the service said of this copy of `track`.
    fn made_by_ai(&self, track: &Track) -> Option<bool> {
        let key = (track.id.clone(), Judged::of(track));
        self.verdicts.get(&key).copied()
    }

    /// The service's answer to the ask under way: the songs it marks as
    /// made by AI, or why it could not say.
    pub fn answered(&mut self, read: Result<Vec<TrackId>, String>) {
        let Ask::Asking(asked) = std::mem::take(&mut self.ask) else {
            return;
        };
        match read {
            Ok(marked) => {
                for (id, judged) in asked {
                    let made_by_ai = marked.contains(&id);
                    self.verdicts.insert((id, judged), made_by_ai);
                }
            }
            Err(why) => {
                tracing::warn!("the service did not say which songs are made by AI: {why}");
                self.ask = Ask::Unanswered(asked.into_iter().map(|(id, _)| id).collect());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn song(n: u64) -> Track {
        Track {
            id: TrackId::from(n),
            ..Track::sample(&format!("Song {n}"), "Someone", Duration::from_secs(9))
        }
    }

    fn ids(n: &[u64]) -> HashSet<TrackId> {
        n.iter().copied().map(TrackId::from).collect()
    }

    fn asked(ask: Option<Vec<Track>>) -> Vec<TrackId> {
        ask.into_iter().flatten().map(|t| t.id).collect()
    }

    #[test]
    fn the_songs_to_come_are_asked_about_once_a_hundred_at_a_time() {
        let mut filter = AiFilter::default();
        let coming: Vec<Track> = (1..=150).map(song).collect();
        let (known, ask) = filter.sift(coming.iter());
        assert!(known.is_empty());
        let first = asked(ask);
        assert_eq!((first.len(), first.first()), (100, Some(&TrackId::from(1))));
        let (_, ask) = filter.sift(coming.iter());
        assert!(ask.is_none(), "one ask at a time");

        filter.answered(Ok(vec![TrackId::from(2), TrackId::from(7)]));
        assert_eq!(filter.sift(coming.iter()), (ids(&[2, 7]), None));
        // Fifty songs on, the last fifty come into sight.
        let (known, ask) = filter.sift(coming[50..].iter());
        assert!(known.is_empty(), "the marked ones went by");
        let next = asked(ask);
        assert_eq!((next.len(), next.first()), (50, Some(&TrackId::from(101))));
    }

    #[test]
    fn a_song_listed_twice_is_asked_about_once_and_left_out_twice() {
        let mut filter = AiFilter::default();
        let coming = [song(1), song(2), song(1)];
        let (_, ask) = filter.sift(coming.iter());
        assert_eq!(asked(ask), [TrackId::from(1), TrackId::from(2)]);
        filter.answered(Ok(vec![TrackId::from(1)]));
        assert_eq!(filter.sift(coming.iter()), (ids(&[1]), None));
    }

    #[test]
    fn songs_the_service_did_not_answer_for_are_asked_about_again_once_what_is_to_come_changes() {
        let mut filter = AiFilter::default();
        let coming = [song(1), song(2)];
        let _ = filter.sift(coming.iter());
        filter.answered(Err("the service is down".into()));
        assert_eq!(filter.sift(coming.iter()), (HashSet::new(), None));
        let more = [song(1), song(2), song(3)];
        let (_, ask) = filter.sift(more.iter());
        assert_eq!(asked(ask).len(), 3);
        filter.answered(Ok(vec![TrackId::from(3)]));
        assert_eq!(filter.sift(more.iter()), (ids(&[3]), None), "and heard");
        // An answer no ask is waiting on says nothing.
        filter.answered(Ok(vec![TrackId::from(1)]));
        assert_eq!(filter.sift(more.iter()), (ids(&[3]), None));
    }

    #[test]
    fn two_copies_of_a_song_judged_on_different_grounds_are_asked_about_together_then_left_alone() {
        let mut filter = AiFilter::default();
        let coming = [
            song(1),
            Track {
                released: Some(music::ReleaseDate::Year(2024)),
                ..song(1)
            },
        ];
        let (_, ask) = filter.sift(coming.iter());
        assert_eq!(asked(ask), [TrackId::from(1), TrackId::from(1)]);
        filter.answered(Ok(Vec::new()));
        // Each copy keeps its answer: one overwriting the other would ask
        // about them in turn for as long as both are to come.
        assert_eq!(filter.sift(coming.iter()), (HashSet::new(), None));
    }

    #[test]
    fn a_copy_that_now_has_its_year_tidal_s_mark_or_its_channels_is_asked_about_again() {
        let mut filter = AiFilter::default();
        let bare = [song(1)];
        let _ = filter.sift(bare.iter());
        filter.answered(Ok(Vec::new()));
        assert_eq!(filter.sift(bare.iter()), (HashSet::new(), None));
        for fresh in [
            Track {
                released: Some(music::ReleaseDate::Year(2024)),
                ..song(1)
            },
            Track {
                released: Some(music::ReleaseDate::Year(2024)),
                ai: true,
                ..song(1)
            },
            Track {
                released: Some(music::ReleaseDate::Year(2024)),
                ai: true,
                channels: vec!["UC-1".into()],
                ..song(1)
            },
        ] {
            let (_, ask) = filter.sift([fresh.clone()].iter());
            assert_eq!(asked(ask), [TrackId::from(1)]);
            filter.answered(Ok(vec![TrackId::from(1)]));
            assert_eq!(filter.sift([fresh].iter()), (ids(&[1]), None));
        }
    }
}
