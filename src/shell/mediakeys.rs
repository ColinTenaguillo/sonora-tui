//! The OS media keys, play/pause, next and previous, and what else the
//! desktop's own player asks: a place in the track, the volume, shuffle and
//! repeat.
//!
//! A terminal application never sees these. The keys are captured by the
//! desktop before any terminal gets them, and delivered only to whatever has
//! registered itself as a media player with the system. So this registers.
//!
//! There is no one way to do that. Linux has MPRIS, a D-Bus interface, macOS
//! has `MPRemoteCommandCenter`, which needs a Core Foundation run loop on the
//! main thread, and Windows has the system media transport controls, which
//! hang off a window. The three share nothing but the idea, so they are three
//! implementations behind one function.
//!
//! Both ends are already in the app: a command becomes the [`Action`] the
//! keyboard sends, or does what its key would, and the state comes over a watch channel rather than
//! from `App`, which is not shared across threads.

use std::time::Duration;

use crate::domain::{Track, TrackId};
use crate::playback::Repeat;

/// What the OS shows about the track, and what it needs to decide whether
/// "next" is even offered.
///
/// Sent over a watch channel: the media player lives in its own task, and
/// `App` is owned by the render loop.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub track: Option<Track>,
    pub playing: bool,
    pub position: std::time::Duration,
    /// Whether the queue has anything either side of the current track.
    pub can_next: bool,
    pub can_previous: bool,
    /// Whether the track has places to go to: a live stream has none.
    pub can_seek: bool,
    /// The level set in the app, from 0 to 1.
    pub volume: f32,
    pub shuffled: bool,
    pub repeat: Repeat,
    /// How many seeks there were here. One of a second strays too little to
    /// be told from playing on, and a desktop that asked for it waits.
    pub seeks: u64,
}

/// What the desktop's player asks with a value of its own, which no key
/// carries.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    /// So far on from where the track is, or back.
    Ahead(Duration),
    Back(Duration),
    To(Duration),
    /// From 0 to 1, though a desktop may ask for any number.
    Volume(f64),
    Shuffle(bool),
    Repeat(Repeat),
}

impl State {
    /// Whether the OS needs telling: the track or how it plays changed,
    /// not the position alone, which moves every tick, and re-announcing
    /// that often makes the desktop redraw its player for nothing. The
    /// whole track rather than its id: a station's next song, or a
    /// duration learned once the track plays, comes under the same id.
    pub fn differs_from(&self, other: &State) -> bool {
        self.playing != other.playing
            || self.can_next != other.can_next
            || self.can_previous != other.can_previous
            || self.can_seek != other.can_seek
            || self.volume != other.volume
            || self.shuffled != other.shuffled
            || self.repeat != other.repeat
            || self.seeks != other.seeks
            || self.track != other.track
    }

    /// The track playing and where its cover is, when it has one.
    pub fn cover(&self) -> Option<(TrackId, String)> {
        let track = self.track.as_ref()?;
        Some((track.id.clone(), track.cover.clone()?))
    }
}

/// How far the position may stray from where playing on would have taken
/// it before the OS is told: a tick late is no seek.
const STRAY: Duration = Duration::from_secs(2);

/// Whether the position went elsewhere than playing on from where it was
/// told, `since` ago, would take it: a seek, a track begun again, a
/// stretch skipped. The OS runs its own clock from what it was told, so
/// only such a jump needs telling.
pub fn jumped(told: &State, now: &State, since: Duration) -> bool {
    let ran = if told.playing { since } else { Duration::ZERO };
    now.position.abs_diff(told.position + ran) > STRAY
}

pub type StateSender = tokio::sync::watch::Sender<State>;
pub type StateReceiver = tokio::sync::watch::Receiver<State>;

/// A channel for the state the OS shows.
pub fn channel() -> (StateSender, StateReceiver) {
    tokio::sync::watch::channel(State::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_track() -> Track {
        Track {
            id: crate::domain::TrackId::from(1),
            album: "An Album".into(),
            ..crate::domain::Track::sample(
                "A Track",
                "Someone",
                std::time::Duration::from_secs(200),
            )
        }
    }

    #[test]
    fn the_state_starts_empty_so_nothing_is_announced_before_a_track() {
        // The player registers with the OS at startup, before anything is
        // playing. Announcing a blank track there would put an empty entry
        // in the Control Center.
        let (_tx, rx) = channel();
        let state = rx.borrow();
        assert!(state.track.is_none(), "nothing to show yet");
        assert!(!state.playing);
        assert!(!state.can_next, "an empty queue offers no next");
    }

    #[test]
    fn a_sent_state_reaches_the_receiver() {
        let (tx, rx) = channel();
        tx.send(State {
            track: Some(a_track()),
            playing: true,
            position: std::time::Duration::from_secs(5),
            can_next: true,
            ..State::default()
        })
        .expect("the receiver is alive");

        let state = rx.borrow();
        assert_eq!(
            state.track.as_ref().map(|t| t.title.as_str()),
            Some("A Track")
        );
        assert!(state.playing);
        assert!(state.can_next);
        assert!(!state.can_previous);
    }

    #[test]
    fn only_a_real_change_is_worth_announcing() {
        // The position moves on every tick. Announcing that as a metadata
        // change makes the desktop redraw its player thirty times a second,
        // and souvlaki's own D-Bus handler is documented as coping with one
        // event a second.
        let base = State {
            track: Some(a_track()),
            playing: true,
            position: std::time::Duration::from_secs(5),
            can_next: true,
            can_previous: true,
            ..State::default()
        };

        let moved_on = State {
            position: std::time::Duration::from_secs(6),
            ..base.clone()
        };
        assert!(
            !base.differs_from(&moved_on),
            "the position alone is not a change worth sending"
        );

        let paused = State {
            playing: false,
            ..base.clone()
        };
        assert!(base.differs_from(&paused), "play to pause is");

        let mut other = a_track();
        other.id = crate::domain::TrackId::from(2);
        let next_track = State {
            track: Some(other),
            ..base.clone()
        };
        assert!(
            base.differs_from(&next_track),
            "and so is a different track"
        );

        let same_track_retitled = State {
            track: Some(Track {
                title: "Renamed".into(),
                ..a_track()
            }),
            ..base.clone()
        };
        assert!(
            base.differs_from(&same_track_retitled),
            "and so is a station's next song, under the station's id"
        );

        let ran_out = State {
            can_next: false,
            ..base.clone()
        };
        assert!(
            base.differs_from(&ran_out),
            "the end of the queue is a change"
        );

        let changes: [fn(&mut State); 5] = [
            |state| state.can_seek = true,
            |state| state.volume = 0.5,
            |state| state.shuffled = true,
            |state| state.repeat = Repeat::One,
            |state| state.seeks = 1,
        ];
        for change in changes {
            let mut changed = base.clone();
            change(&mut changed);
            assert!(base.differs_from(&changed), "{changed:?}");
        }
    }

    #[test]
    fn a_position_jumped_to_is_told_and_one_played_on_to_is_not() {
        let at = |secs: u64, playing: bool| State {
            position: Duration::from_secs(secs),
            playing,
            ..State::default()
        };
        let five = Duration::from_secs(5);
        assert!(!jumped(&at(10, true), &at(15, true), five), "played on");
        assert!(
            !jumped(&at(10, true), &at(17, true), five),
            "two seconds off"
        );
        assert!(jumped(&at(10, true), &at(150, true), five), "sought ahead");
        assert!(jumped(&at(190, true), &at(0, true), five), "begun again");
        assert!(
            !jumped(&at(10, false), &at(10, false), five),
            "still paused"
        );
        assert!(
            jumped(&at(10, false), &at(60, false), five),
            "sought, paused"
        );
    }
}
