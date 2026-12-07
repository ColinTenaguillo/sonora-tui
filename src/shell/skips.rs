//! The sections of the track playing that its service marked as no music,
//! as SponsorBlock marks sponsors and talk in a YouTube video, and where
//! playback jumps to past them.

use std::time::Duration;

use music::SkipSegment;

use crate::domain::TrackId;

/// The sections marked in one track, asked for once as it plays.
#[derive(Debug)]
pub struct Skips {
    id: TrackId,
    segments: Vec<SkipSegment>,
    /// The span last jumped over, until the engine says it is out of it:
    /// it reports a few positions inside before the seek lands, and a seek
    /// that never lands is not tried again and again.
    skipped: Option<(Duration, Duration)>,
}

impl Skips {
    /// The sections of `id`, none known while the service is asked.
    pub fn asking(id: TrackId) -> Self {
        Self {
            id,
            segments: Vec::new(),
            skipped: None,
        }
    }

    pub fn of(&self, id: &TrackId) -> bool {
        self.id == *id
    }

    /// What the service answered, sorted by start.
    pub fn found(&mut self, mut segments: Vec<SkipSegment>) {
        segments.sort_by_key(|s| s.start);
        self.segments = segments;
    }

    /// Where to jump to from `at`, in a recording of `length`, when a
    /// section marked on that recording covers it: past it and past every
    /// section it runs into, no further than the end, where the track
    /// finishes. A section marked on a recording of another length is of
    /// another cut and is left alone.
    pub fn due(&mut self, at: Duration, length: Duration) -> Option<Duration> {
        let inside = |(start, end): (Duration, Duration)| start <= at && at < end;
        if self.skipped.is_some_and(inside) {
            return None;
        }
        self.skipped = None;
        let fits = |s: &&SkipSegment| s.matches_duration(length);
        let mut marked = self.segments.iter().filter(fits);
        let first = marked.find(|s| inside((s.start, s.end)))?;
        let mut end = first.end;
        for next in marked {
            if next.start > end {
                break;
            }
            end = end.max(next.end);
        }
        let span = (first.start, end.min(length));
        if span.1 <= at {
            return None;
        }
        self.skipped = Some(span);
        Some(span.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: Duration = Duration::from_secs(200);

    fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    fn marked(start: u64, end: u64, recording: u64) -> SkipSegment {
        SkipSegment {
            start: s(start),
            end: s(end),
            recording: s(recording),
        }
    }

    fn skips(segments: Vec<SkipSegment>) -> Skips {
        let mut skips = Skips::asking(TrackId::from(1));
        skips.found(segments);
        skips
    }

    #[test]
    fn a_position_inside_a_section_jumps_past_it_and_one_outside_stays() {
        let mut skips = skips(vec![marked(30, 40, 200)]);
        assert_eq!(skips.due(s(29), LENGTH), None, "before it");
        assert_eq!(skips.due(s(30), LENGTH), Some(s(40)), "at its start");
        let mut skips = self::skips(vec![marked(30, 40, 200)]);
        assert_eq!(skips.due(s(39), LENGTH), Some(s(40)), "near its end");
        assert_eq!(skips.due(s(40), LENGTH), None, "at its end, played");
    }

    #[test]
    fn sections_that_run_into_each_other_are_jumped_over_at_once_in_any_order() {
        let mut skips = skips(vec![
            marked(80, 90, 200),
            marked(60, 70, 200),
            marked(65, 80, 200),
        ]);
        assert_eq!(skips.due(s(61), LENGTH), Some(s(90)));
        let mut apart = self::skips(vec![marked(60, 70, 200), marked(71, 80, 200)]);
        assert_eq!(
            apart.due(s(61), LENGTH),
            Some(s(70)),
            "a second of music between"
        );
    }

    #[test]
    fn a_section_of_another_recording_is_left_alone_and_does_not_join_two_others() {
        let mut skips = skips(vec![
            marked(10, 20, 150),
            marked(60, 70, 199),
            marked(70, 80, 150),
        ]);
        assert_eq!(skips.due(s(15), LENGTH), None, "marked on a shorter cut");
        assert_eq!(skips.due(s(61), LENGTH), Some(s(70)), "within rounding");
        assert_eq!(skips.due(s(61), Duration::ZERO), None, "a length unknown");
    }

    #[test]
    fn a_section_running_past_the_end_jumps_to_the_end() {
        let mut skips = skips(vec![marked(190, 202, 200)]);
        assert_eq!(skips.due(s(195), LENGTH), Some(LENGTH));
        assert_eq!(skips.due(s(200), LENGTH), None, "there already");
    }

    #[test]
    fn a_jump_is_made_once_until_the_engine_leaves_the_span_and_again_when_played_back_into() {
        let mut skips = skips(vec![marked(30, 40, 200), marked(40, 50, 200)]);
        assert_eq!(skips.due(s(31), LENGTH), Some(s(50)));
        assert_eq!(skips.due(s(32), LENGTH), None, "still landing");
        assert_eq!(skips.due(s(45), LENGTH), None, "landing, in the second");
        assert_eq!(skips.due(s(50), LENGTH), None, "landed");
        assert_eq!(skips.due(s(42), LENGTH), Some(s(50)), "sought back into");
    }

    #[test]
    fn none_is_due_before_the_service_answered() {
        let mut skips = Skips::asking(TrackId::from(1));
        assert!(skips.of(&TrackId::from(1)));
        assert!(!skips.of(&TrackId::from(2)));
        assert_eq!(skips.due(s(31), LENGTH), None);
    }
}
