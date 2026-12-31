//! A song's own page, as Sonora draws one: the album it stands on, who is
//! credited on it, and the facts few look for as its small print.

use std::fmt;

use crate::domain::{Track, TrackId};

/// Everything the song page shows that its service says of the song
/// itself. A fact the service did not give is `None` or empty, and left
/// off the page rather than shown as missing.
#[derive(Debug, Clone, PartialEq)]
pub struct SongPage {
    /// The song itself, which the keys act on as on any row of it.
    pub track: Track,
    /// The album it is on, by the album's own name where it was read.
    pub album: Option<String>,
    pub released: Option<Day>,
    /// How many times it was played, where the service counts.
    pub plays: Option<u64>,
    /// Where it stands on its album, where the album lists it among
    /// others.
    pub place: Option<Place>,
    /// The album's record label.
    pub label: Option<String>,
    /// Who the album is credited to, where the song is by someone else,
    /// as on a compilation.
    pub album_artist: Option<String>,
    /// What kind of song it is: its genres, moods and tags, each once.
    pub chips: Vec<String>,
    /// Its tempo, in beats a minute.
    pub tempo: Option<u32>,
    /// The languages it is sung in, as the service codes them: "en".
    pub languages: Vec<String>,
    /// Who is credited, each once, under what they did on it. Empty where
    /// that would only repeat the one artist the page is headed by.
    pub credits: Vec<CreditGroup>,
    /// The album's copyright notice, with its sign.
    pub copyright: Option<String>,
}

/// The songs of an album and the one among them a page is about.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub tracks: Vec<Track>,
    /// The number each is listed under, track for track.
    pub numbers: Vec<u32>,
    /// Where the page's song stands among them.
    pub at: usize,
}

/// The longest album the page lists whole, as Sonora's does.
const WHOLE: usize = 14;

/// How many songs of a longer one it lists.
const AROUND: usize = 9;

impl Place {
    /// Which of the songs the page lists: all of a short album, else
    /// those around the page's own, which stands in their middle unless
    /// it is near either end.
    pub fn shown(&self) -> std::ops::Range<usize> {
        let count = self.tracks.len();
        if count <= WHOLE {
            return 0..count;
        }
        let start = self.at.saturating_sub(AROUND / 2).min(count - AROUND);
        start..start + AROUND
    }

    /// Whether some of the album's songs are left out of those.
    pub fn cut(&self) -> bool {
        self.shown().len() < self.tracks.len()
    }

    /// The album without the song `id`: none once only the page's own is
    /// left, as of a song that came out alone.
    pub fn without(mut self, id: &TrackId) -> Option<Self> {
        if let Some(gone) = self.tracks.iter().position(|track| track.id == *id) {
            self.tracks.remove(gone);
            self.numbers.remove(gone);
            self.at -= usize::from(gone < self.at);
        }
        (self.tracks.len() > 1).then_some(self)
    }
}

/// The day a song came out, as precisely as its service says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub year: u32,
    pub month: Option<u8>,
    /// Only with a month.
    pub day: Option<u8>,
}

impl Day {
    /// The day an ISO 8601 time starts with, "2021-03-20T13:45:07".
    pub fn of(time: &str) -> Option<Self> {
        let mut parts = time.get(..10)?.split('-').map(str::parse::<u32>);
        let mut next = || parts.next()?.ok();
        let (year, month, day) = (next()?, next()?, next()?);
        Some(Self {
            year,
            month: u8::try_from(month).ok(),
            day: u8::try_from(day).ok(),
        })
    }
}

/// What the listener has to do with a song.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Yours {
    /// How many times it was played here, and when last, in seconds since
    /// the Unix epoch.
    pub plays: Option<(u64, i64)>,
    /// The day they liked it, where their library tells it.
    pub liked: Option<Day>,
    /// The playlists of theirs that hold it, by id, with their names.
    pub playlists: Vec<(String, String)>,
}

impl Yours {
    /// Whether they neither played nor kept it in any way.
    pub fn is_none(&self) -> bool {
        self.plays.is_none() && self.liked.is_none() && self.playlists.is_empty()
    }
}

impl fmt::Display for Day {
    /// As Sonora writes it: "Jan 5, 2024", "Jan 2024" or "2024".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let month = self
            .month
            .and_then(|m| MONTHS.get(usize::from(m).checked_sub(1)?));
        match (month, self.day) {
            (Some(month), Some(day)) => write!(f, "{month} {day}, {:04}", self.year),
            (Some(month), None) => write!(f, "{month} {:04}", self.year),
            (None, _) => write!(f, "{:04}", self.year),
        }
    }
}

/// Everyone credited with the same roles on a song, under those roles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditGroup {
    /// What they did, "Composer, Lyricist".
    pub roles: String,
    pub people: Vec<Person>,
}

/// Someone credited on a song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    /// Their artist page, where the service links one.
    pub artist: Option<String>,
}

/// What listeners made of a song, as its service counts it: read apart
/// from the page, since it changes with every play, like and comment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Audience {
    /// How many liked it, reposted it and commented on it, each where the
    /// service keeps a tally.
    pub likes: Option<u64>,
    pub reposts: Option<u64>,
    pub comments: Option<u64>,
    /// What whoever uploaded it wrote about it, where the service keeps
    /// that.
    pub description: Option<String>,
    /// The record label the song names as its own, for one out on no
    /// album that names one.
    pub label: Option<String>,
    /// The people the listener follows who liked it.
    pub likers: Vec<Liker>,
    /// Who played it the most of all, the most first.
    pub top_fans: Vec<Fan>,
    /// Who played it the most in its first `first_days` days out.
    pub first_fans: Vec<Fan>,
    pub first_days: u32,
}

impl Audience {
    /// Whether the service ranks anyone as a fan of the song.
    pub fn has_fans(&self) -> bool {
        !self.top_fans.is_empty() || !self.first_fans.is_empty()
    }

    /// Its fans down the boards, the one of all time first.
    pub fn fans(&self) -> impl Iterator<Item = &Fan> {
        self.top_fans.iter().chain(&self.first_fans)
    }
}

/// One of the people followed who liked a song.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Liker {
    pub name: String,
    /// What their page is asked for by, where their service keeps one.
    pub account: Option<String>,
}

/// One of a song's fans and how many times they played it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fan {
    pub name: String,
    pub plays: u64,
    /// The service vouches that the account is who it says.
    pub verified: bool,
    /// What their page is asked for by, where their service keeps one.
    pub account: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_reads_as_sonora_writes_it_as_precisely_as_it_is_known() {
        let day = |month, day| Day {
            year: 2024,
            month,
            day,
        };
        assert_eq!(day(Some(1), Some(5)).to_string(), "Jan 5, 2024");
        assert_eq!(day(Some(12), None).to_string(), "Dec 2024");
        assert_eq!(day(None, None).to_string(), "2024");
        // A month no calendar has names the year alone.
        assert_eq!(day(Some(13), Some(1)).to_string(), "2024");
        assert_eq!(day(Some(0), None).to_string(), "2024");
    }

    #[test]
    fn a_long_album_lists_nine_songs_around_the_page_s_own() {
        let place = |at, count: usize| Place {
            tracks: vec![Track::sample("A", "B", Default::default()); count],
            numbers: vec![0; count],
            at,
        };
        assert_eq!(place(0, 4).shown(), 0..4);
        assert_eq!(place(8, 14).shown(), 0..14);
        assert_eq!(place(14, 15).shown(), 6..15);
        assert!(place(8, 15).cut() && !place(8, 14).cut());
        // In the middle of those shown, but for an end of the album.
        assert_eq!(place(10, 20).shown(), 6..15);
        assert_eq!(place(2, 20).shown(), 0..9);
        assert_eq!(place(19, 20).shown(), 11..20);
    }
}
