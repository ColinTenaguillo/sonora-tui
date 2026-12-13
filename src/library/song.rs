//! A song's own page, as Sonora draws one: what is known about it, who is
//! credited on it, and the artist who made it.

use std::fmt;

use crate::domain::Track;

/// Everything the song page shows, read from its service. A fact the
/// service did not give is `None` or empty, and left off the page rather
/// than shown as missing.
#[derive(Debug, Clone, PartialEq)]
pub struct SongPage {
    /// The song itself, which the keys act on as on any row of it.
    pub track: Track,
    /// The album it is on, by the album's own name where it was read.
    pub album: Option<String>,
    pub released: Option<Day>,
    /// How many times it was played, where the service counts.
    pub plays: Option<u64>,
    pub position: Option<Position>,
    /// The album's record label.
    pub label: Option<String>,
    /// How popular the service says it is, out of a hundred.
    pub popularity: Option<u32>,
    /// Who the album is credited to, where that is not the song's own
    /// artists.
    pub album_artist: Option<String>,
    pub genres: Vec<String>,
    /// Its tempo, in beats a minute.
    pub tempo: Option<u32>,
    pub tags: Vec<String>,
    pub moods: Vec<String>,
    /// The languages it is sung in, as the service codes them: "en".
    pub languages: Vec<String>,
    /// Who is credited, one row per person and group, the song's own
    /// artists leading the performers.
    pub credits: Vec<CreditRow>,
    /// Who its first artist is, where the service has a profile of them.
    pub artist: Option<AboutArtist>,
    /// The album's copyright notice, with its sign.
    pub copyright: Option<String>,
}

/// The day a song came out, as precisely as its service says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub year: u32,
    pub month: Option<u8>,
    /// Only with a month.
    pub day: Option<u8>,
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

/// Where a song sits on its album.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub disc: u32,
    pub track: u32,
}

impl fmt::Display for Position {
    /// The disc is named only on an album of several.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.disc > 1 {
            true => write!(f, "Disc {}, track {}", self.disc, self.track),
            false => write!(f, "Track {}", self.track),
        }
    }
}

/// Someone credited on the song, every role they had in one group joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditRow {
    pub group: CreditGroup,
    pub name: String,
    /// What they did, "Composer, Lyricist". Empty for a label.
    pub roles: String,
    /// Their artist page, where the service links one.
    pub artist: Option<String>,
}

/// The groups of the credits, in the order the page lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CreditGroup {
    /// Who sings and plays on the recording.
    Performance,
    /// Who wrote the music and the lyrics.
    Writing,
    /// Who produced, recorded, mixed and mastered it.
    Production,
    /// The labels and distributors that delivered the credits.
    Source,
}

/// The artist, as their profile has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutArtist {
    pub name: String,
    pub biography: Option<String>,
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
    fn a_position_names_the_disc_only_on_an_album_of_several() {
        let at = |disc, track| Position { disc, track }.to_string();
        assert_eq!(at(1, 3), "Track 3");
        assert_eq!(at(0, 3), "Track 3");
        assert_eq!(at(2, 7), "Disc 2, track 7");
    }
}
