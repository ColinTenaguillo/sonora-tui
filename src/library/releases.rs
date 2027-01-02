//! New releases as Sonora keeps them: what each followed artist's answer
//! held, whatever the day, and the listing that makes over the months
//! read, so that reading further back asks the service again only about
//! the artists that have more.

use super::{Album, Artist};
use jiff::civil::Date;

/// An album an artist the listener follows brought out.
#[derive(Debug, Clone)]
pub struct Release {
    pub album: Album,
    /// The day it came out.
    pub day: Date,
    /// What sort of record it is, as its card names it: "Album", "Single",
    /// "EP"...
    pub kind: &'static str,
}

/// What a followed artist's releases were last read as.
#[derive(Debug, Clone)]
pub struct Heard {
    pub artist: Artist,
    /// Every record the service gave with a full day, whatever the day.
    pub releases: Vec<Release>,
    /// Whether the service has some from before the day it was asked about.
    pub older: bool,
    /// Why they could not be read, the last time they were asked for.
    pub trouble: Option<String>,
}

/// The new releases read so far.
#[derive(Debug, Clone, Default)]
pub struct Releases {
    /// Each followed artist, in the order the service lists them, one
    /// followed since the first reading last.
    pub heard: Vec<Heard>,
    /// How many months back from which day the listing reaches: the day
    /// of the last answer. None until there is one.
    pub window: Option<(i64, Date)>,
    /// What came out in the window, newest first and then by title, each
    /// once.
    pub listed: Vec<Release>,
}

/// The day it is where the listener is.
pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// The first day listed `months` back from `today`: each anchored to
/// today, as Sonora counts them, so a shorter month's clamped day does not
/// carry over to the next six.
pub fn months_before(today: Date, months: i64) -> Date {
    today.saturating_sub(jiff::Span::new().months(months))
}

impl Releases {
    /// Takes in what a reading `months` back from `today` heard: an artist
    /// read again replaces what it had, one that could not be read keeps
    /// it and says why.
    pub fn take(&mut self, heard: Vec<Heard>, months: i64, today: Date) {
        for fresh in heard {
            let kept = self
                .heard
                .iter_mut()
                .find(|h| h.artist.id == fresh.artist.id);
            match kept {
                Some(kept) if fresh.trouble.is_some() => kept.trouble = fresh.trouble,
                Some(kept) => *kept = fresh,
                None => self.heard.push(fresh),
            }
        }
        self.reach(months, today);
    }

    /// Lets go of the artists that `heard`, a reading of every one
    /// followed, leaves out: they are followed no more.
    pub fn keep_followed(&mut self, heard: &[Heard]) {
        let followed = |h: &Heard| heard.iter().any(|fresh| fresh.artist.id == h.artist.id);
        self.heard.retain(followed);
    }

    /// The listing `months` back from `today`, out of what was read.
    pub fn reach(&mut self, months: i64, today: Date) {
        self.window = Some((months, today));
        let since = months_before(today, months);
        let mut seen = std::collections::HashSet::new();
        // A record announced for a later day is not out yet: it waits for
        // its day, as on Sonora.
        let mut listed: Vec<Release> = (self.heard.iter())
            .flat_map(|h| &h.releases)
            .filter(|r| (since..=today).contains(&r.day))
            .filter(|r| !r.album.id.is_empty() && seen.insert(r.album.id.as_str()))
            .cloned()
            .collect();
        listed.sort_by(|a, b| {
            (b.day, &a.album.title, &a.album.id).cmp(&(a.day, &b.album.title, &b.album.id))
        });
        self.listed = listed;
    }

    /// Whether reading further back may bring more: a record from before
    /// the first day listed, or a service that has older ones. An artist
    /// that could not be read is asked again with those, and is not one:
    /// one the service never answers for would have it offered for ever.
    pub fn older(&self) -> bool {
        let Some(since) = self.since() else {
            return false;
        };
        let before = |h: &Heard| h.releases.iter().any(|r| r.day < since);
        self.heard.iter().any(|h| h.older || before(h))
    }

    /// The artists that reading further back asks the service about again:
    /// those it has older ones of, and those it could not read.
    pub fn to_ask(&self) -> Vec<Artist> {
        (self.heard.iter())
            .filter(|h| h.older || h.trouble.is_some())
            .map(|h| h.artist.clone())
            .collect()
    }

    /// Whether the artists were read on another day than today: more came
    /// out since, if only what was announced for a day gone by.
    pub fn outdated(&self) -> bool {
        self.window.is_some_and(|(_, day)| day != today())
    }

    /// The first day listed.
    pub fn since(&self) -> Option<Date> {
        let (months, today) = self.window?;
        Some(months_before(today, months))
    }

    /// Whether something was read: a reading in which every artist failed
    /// is read again as one that failed whole.
    pub fn read(&self) -> bool {
        let some = self.heard.is_empty() || self.heard.iter().any(|h| h.trouble.is_none());
        self.window.is_some() && some
    }

    /// How many artists could not be read, and why the first could not.
    pub fn failed(&self) -> (usize, Option<&str>) {
        let mut troubles = self.heard.iter().filter_map(|h| h.trouble.as_deref());
        let first = troubles.next();
        (first.map_or(0, |_| 1 + troubles.count()), first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(id: &str, day: &str) -> Release {
        Release {
            album: Album {
                id: id.into(),
                title: id.to_uppercase(),
                artist: "Nina".into(),
                artists: Vec::new(),
                year: None,
                cover: None,
                track_count: 1,
                explicit: false,
                released: None,
                added: None,
            },
            day: day.parse().expect("a day"),
            kind: "Album",
        }
    }

    fn heard(id: &str, releases: Vec<Release>, older: bool, trouble: Option<&str>) -> Heard {
        Heard {
            artist: Artist {
                id: id.into(),
                name: id.into(),
                picture: None,
                added: None,
            },
            releases,
            older,
            trouble: trouble.map(Into::into),
        }
    }

    fn day(day: &str) -> Date {
        day.parse().expect("a day")
    }

    fn listed(read: &Releases) -> Vec<&str> {
        read.listed.iter().map(|r| r.album.id.as_str()).collect()
    }

    #[test]
    fn the_listing_holds_the_window_newest_first_each_once_and_nothing_not_out_yet() {
        let mut read = Releases::default();
        assert!(!read.older(), "nothing read, nothing older");
        assert!(!read.read());
        read.take(
            vec![
                heard(
                    "nina",
                    vec![
                        release("b", "2026-11-20"),
                        // Out the day the window opens and the day it
                        // closes: both in.
                        release("edge", "2026-06-08"),
                        release("now", "2026-12-08"),
                        // Announced for next year.
                        release("soon", "2027-02-01"),
                        release("old", "2026-01-10"),
                        // Twelve months back to the day.
                        release("first", "2025-12-08"),
                        // No id to open it by.
                        release("", "2026-10-01"),
                    ],
                    false,
                    None,
                ),
                // A record both credit, and one of the same day sorted by
                // its title.
                heard(
                    "ada",
                    vec![release("b", "2026-11-20"), release("a", "2026-11-20")],
                    false,
                    None,
                ),
            ],
            6,
            day("2026-12-08"),
        );
        assert_eq!(listed(&read), ["now", "a", "b", "edge"]);
        assert_eq!(read.since(), Some(day("2026-06-08")));
        assert!(read.read());
        assert!(read.older(), "the old one is before the window");
        assert!(read.to_ask().is_empty(), "and already read");
        assert_eq!(read.failed(), (0, None));

        // Wider, out of what was read.
        read.reach(12, day("2026-12-08"));
        assert_eq!(listed(&read), ["now", "a", "b", "edge", "old", "first"]);
        assert!(!read.older(), "the first day listed is not older");
    }

    #[test]
    fn a_reading_every_artist_failed_is_none_and_one_of_no_artist_is_one() {
        let mut read = Releases::default();
        let failing = vec![heard("tom", vec![], false, Some("down"))];
        read.take(failing, 6, day("2026-12-08"));
        assert!(!read.read());
        // An artist that cannot be read is asked again with those that
        // have older ones, but is no older one itself: down from the last
        // row would ask about it six months further back for ever.
        assert!(!read.older());
        assert_eq!(read.to_ask().len(), 1);
        let mut read = Releases::default();
        read.take(Vec::new(), 6, day("2026-12-08"));
        assert!(read.read());
        // A month's last day: six months back clamps to the shorter
        // month's, twelve back does not carry that over.
        assert_eq!(months_before(day("2026-08-31"), 6), day("2026-02-28"));
        assert_eq!(months_before(day("2026-08-31"), 12), day("2025-08-31"));
    }

    #[test]
    fn reading_further_asks_again_only_who_has_more_and_one_failing_keeps_what_it_had() {
        let mut read = Releases::default();
        read.take(
            vec![
                heard("nina", vec![release("n1", "2026-11-01")], true, None),
                heard("ada", vec![release("a1", "2026-10-01")], true, None),
                heard("tom", vec![], false, Some("rate limited")),
                heard("lea", vec![], false, Some("not found")),
            ],
            6,
            day("2026-12-08"),
        );
        assert!(read.older());
        let asked: Vec<_> = read.to_ask().into_iter().map(|a| a.id).collect();
        assert_eq!(asked, ["nina", "ada", "tom", "lea"]);
        assert_eq!(read.failed(), (2, Some("rate limited")));

        // Nina read further back; Ada failing now keeps what she had, and
        // Tom still failing; Lea read.
        read.take(
            vec![
                heard(
                    "nina",
                    vec![release("n1", "2026-11-01"), release("n0", "2026-03-01")],
                    false,
                    None,
                ),
                heard("ada", vec![], false, Some("busy")),
                heard("tom", vec![], false, Some("rate limited again")),
                heard("lea", vec![release("l1", "2026-01-01")], false, None),
            ],
            12,
            day("2026-12-08"),
        );
        assert_eq!(listed(&read), ["n1", "a1", "n0", "l1"]);
        assert_eq!(read.failed(), (2, Some("busy")));
        let asked: Vec<_> = read.to_ask().into_iter().map(|a| a.id).collect();
        assert_eq!(asked, ["ada", "tom"]);
    }
}
