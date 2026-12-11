//! When to read ahead the page of the card the cursor rests on, as Sonora
//! does for the link its pointer rests on: after a short dwell, one page at
//! a time, and no more than a budget a minute, so running the cursor along
//! a row of cards spends little of what the service allows.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use crate::catalogue::Peek;
use crate::catalogue::Session;

/// How long the cursor rests on a card before its page is read. A key held
/// down to run along a row stays on each card for less.
const DWELL: Duration = Duration::from_millis(180);
/// How many pages are read ahead within [`WINDOW`].
const BUDGET: usize = 30;
const WINDOW: Duration = Duration::from_secs(60);
/// The most tracks a playlist's card may say it holds and still be read
/// ahead, as the whole of it is read and some services list a hundred a
/// request. A card that does not say is read, as Sonora reads a link.
pub const ROWS: u32 = 500;

/// Whether `peek`'s page is worth reading ahead: the service reads pages of
/// its kind cheaply, and it is not held already, which would spend the
/// budget on asking the service nothing.
pub fn worth(session: Option<&Session>, peek: &Peek) -> bool {
    session.is_some_and(|session| session.reads_ahead(peek.kind()) && !session.holds_ahead(peek))
}

#[derive(Debug, Default)]
pub struct Ahead {
    /// The card the cursor rests on, since when, and whether its dwell
    /// was seen out: a card rested on for minutes is read once.
    resting: Option<(Peek, Instant, bool)>,
    /// The page being read. It runs to its end, as an opening may be
    /// waiting on it.
    reading: Option<Peek>,
    /// The page rested on while another was read, read once that one ends.
    next: Option<Peek>,
    /// When each read within the last [`WINDOW`] began, oldest first.
    spent: VecDeque<Instant>,
}

impl Ahead {
    /// The cursor at `now` on a card that opens `peek`, or on none. The
    /// page to read now, if any: the one the cursor rested on for
    /// [`DWELL`], unless `wanted` turns it down.
    pub fn rest(
        &mut self,
        peek: Option<Peek>,
        now: Instant,
        wanted: impl Fn(&Peek) -> bool,
    ) -> Option<Peek> {
        let Some(peek) = peek else {
            self.resting = None;
            return None;
        };
        match &mut self.resting {
            Some((resting, since, dwelt)) if *resting == peek => {
                if *dwelt || now.duration_since(*since) < DWELL {
                    return None;
                }
                *dwelt = true;
                self.read(peek, now, wanted)
            }
            _ => {
                self.resting = Some((peek, now, false));
                None
            }
        }
    }

    /// Forgets the page waiting its turn, which was another session's. A
    /// read on its way runs to its end, which `done` tells.
    pub fn stop(&mut self) {
        self.next = None;
    }

    /// The read on its way ended. The page that waited, to read now.
    pub fn done(&mut self, now: Instant, wanted: impl Fn(&Peek) -> bool) -> Option<Peek> {
        self.reading = None;
        let next = self.next.take()?;
        self.read(next, now, wanted)
    }

    /// `peek` to read now, or to wait as the next in place of any page that
    /// waited before it, while another is read.
    fn read(&mut self, peek: Peek, now: Instant, wanted: impl Fn(&Peek) -> bool) -> Option<Peek> {
        if !wanted(&peek) || self.reading.as_ref() == Some(&peek) {
            return None;
        }
        if self.reading.is_some() {
            self.next = Some(peek);
            return None;
        }
        if !self.afford(now) {
            tracing::debug!("ahead: budget spent, reading nothing ahead for now");
            return None;
        }
        self.reading = Some(peek.clone());
        Some(peek)
    }

    /// Counts one more read against [`BUDGET`], or says no once the
    /// window has spent it.
    fn afford(&mut self, now: Instant) -> bool {
        while (self.spent.front()).is_some_and(|began| now.duration_since(*began) >= WINDOW) {
            self.spent.pop_front();
        }
        if self.spent.len() >= BUDGET {
            return false;
        }
        self.spent.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str) -> Option<Peek> {
        Some(Peek::Album(id.to_owned()))
    }

    fn all(_: &Peek) -> bool {
        true
    }

    #[test]
    fn a_card_is_read_once_the_cursor_rested_on_it_and_only_once() {
        let (mut ahead, t) = (Ahead::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(ahead.rest(album("a"), at(0), all), None);
        assert_eq!(ahead.rest(album("a"), at(179), all), None, "still passing");
        assert_eq!(ahead.rest(album("a"), at(180), all), album("a"));
        ahead.done(at(400), all);
        assert_eq!(ahead.rest(album("a"), at(99_000), all), None, "read once");
        // Passed over, the next card's dwell starts when it is reached.
        assert_eq!(ahead.rest(album("b"), at(99_100), all), None);
        assert_eq!(ahead.rest(album("c"), at(99_200), all), None);
        assert_eq!(ahead.rest(album("c"), at(99_390), all), album("c"));
        // Off the cards and back: rested on afresh.
        ahead.done(at(99_400), all);
        assert_eq!(ahead.rest(None, at(99_500), all), None);
        assert_eq!(ahead.rest(album("c"), at(99_600), all), None);
        assert_eq!(ahead.rest(album("c"), at(99_780), all), album("c"));
    }

    #[test]
    fn a_card_turned_down_is_not_read() {
        let (mut ahead, t) = (Ahead::default(), Instant::now());
        let held = |peek: &Peek| *peek != Peek::Album("a".to_owned());
        ahead.rest(album("a"), t, held);
        assert_eq!(ahead.rest(album("a"), t + DWELL, held), None);
        ahead.rest(album("b"), t, held);
        assert_eq!(ahead.rest(album("b"), t + DWELL, held), album("b"));
    }

    #[test]
    fn one_page_is_read_at_a_time_and_the_last_rested_on_waits_its_turn() {
        let (mut ahead, t) = (Ahead::default(), Instant::now());
        let mut rest = |id, ms| {
            let (since, dwelt) = (
                t + Duration::from_millis(ms),
                DWELL + Duration::from_millis(ms),
            );
            ahead.rest(album(id), since, all);
            ahead.rest(album(id), t + dwelt, all)
        };
        assert_eq!(rest("a", 0), album("a"));
        assert_eq!(rest("b", 1_000), None, "a is still read");
        assert_eq!(rest("c", 2_000), None);
        assert_eq!(rest("a", 3_000), None, "a is the one read");
        assert_eq!(ahead.done(t, all), album("c"), "the last that waited");
        assert_eq!(ahead.done(t, all), None);
    }

    #[test]
    fn thirty_pages_are_read_ahead_a_minute_and_no_more() {
        let (mut ahead, t) = (Ahead::default(), Instant::now());
        let mut read = |id: usize, at: Duration| {
            let peek = album(&id.to_string());
            ahead.rest(peek.clone(), t + at, all);
            let read = ahead.rest(peek, t + at + DWELL, all);
            ahead.done(t + at + DWELL, all);
            read.is_some()
        };
        let second = Duration::from_secs(1);
        assert!((0..BUDGET).all(|id| read(id, second * id as u32)));
        assert!(!read(BUDGET, second * 50), "spent");
        assert!(read(BUDGET + 1, WINDOW), "the first read left the window");
    }
}
