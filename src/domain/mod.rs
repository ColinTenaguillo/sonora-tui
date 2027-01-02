pub mod card;
pub mod section;
pub mod sorting;

pub use card::{Card, Target};
pub use section::Section;

use std::str::FromStr;
use std::time::Duration;

/// A track's id as its provider writes it. TIDAL numbers its tracks; a
/// Subsonic server or Spotify names them, so this is text, and the number a
/// TIDAL request wants is parsed back out at the request.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
pub struct TrackId(pub String);

impl TrackId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<u64> for TrackId {
    fn from(id: u64) -> Self {
        Self(id.to_string())
    }
}

impl From<&str> for TrackId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

impl From<String> for TrackId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

/// Read from a number or a string: the history on disk was written when
/// ids were numbers, and it still has to load.
impl<'de> serde::Deserialize<'de> for TrackId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(u64),
            Text(String),
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Number(n) => Self::from(n),
            Raw::Text(s) => Self(s),
        })
    }
}

impl std::fmt::Display for TrackId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    HiResLossless,
    Lossless,
    High,
    Low,
}

impl Quality {
    pub fn as_param(&self) -> &'static str {
        match self {
            Quality::HiResLossless => "HI_RES_LOSSLESS",
            Quality::Lossless => "LOSSLESS",
            Quality::High => "HIGH",
            Quality::Low => "LOW",
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("unknown audio quality: {0}")]
pub struct UnknownQuality(String);

impl FromStr for Quality {
    type Err = UnknownQuality;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "HI_RES_LOSSLESS" => Ok(Quality::HiResLossless),
            "LOSSLESS" => Ok(Quality::Lossless),
            "HIGH" => Ok(Quality::High),
            "LOW" => Ok(Quality::Low),
            other => Err(UnknownQuality(other.to_string())),
        }
    }
}

// Serialised as the history, which outlives the run that played it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Track {
    pub id: TrackId,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
    pub cover: Option<String>,
    /// The cover's address without what signs in to its server, while that
    /// is not known: nothing to draw, and the address again once it is. See
    /// `playback::CoverKeys`.
    #[serde(skip)]
    pub unsigned_cover: Option<String>,
    /// The cover is on a server of the listener's own, whose address names
    /// the server and may sign in to it: drawn here, and given to no one
    /// else. Marked as the track is read from its service, as another may be
    /// signed in to by the time it is told of: the queue and the history
    /// outlive a session. A history saved before this was kept does not
    /// say, and all its songs count as marked.
    #[serde(default = "unsaid_is_private")]
    pub private_art: bool,
    pub tags: Vec<String>,
    /// When the user added this to their favourites, ISO 8601. Only
    /// favourites carry it; a track reached through an album or playlist has
    /// none.
    pub added: Option<String>,
    /// TIDAL's explicit-content flag, shown as the E badge.
    pub explicit: bool,
    /// TIDAL's own mark of a track made by AI, which its marks of AI music
    /// read. No other service sets it.
    pub ai: bool,
    /// The service lists it and will not stream it: a song pulled in this
    /// country, or an upload its owner keeps from being played. Its row
    /// draws faded and nothing starts it: choosing it says so, and the
    /// queue passes over it, as Sonora does. A history, which keeps what
    /// started, has none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unavailable: bool,
    /// When the service says the track came out, to the day where it says
    /// it: Apple Music's community list of AI music only counts songs from
    /// the years it has been made in. A history saved before it was kept
    /// has none.
    #[serde(
        default,
        alias = "year",
        deserialize_with = "date_or_year",
        skip_serializing_if = "Option::is_none"
    )]
    pub released: Option<music::ReleaseDate>,
    /// The album this track is on, so a key can open it. The name alone
    /// was carried for years and could only ever be printed.
    pub album_id: Option<String>,
    /// The credited artists whose page a key can open, in the order
    /// credited: a collaboration or a featuring names several, and the
    /// first is the one the row shows first. A history saved before they
    /// were kept has none, and its rows look their artists up again.
    #[serde(default)]
    pub artists: Vec<Credit>,
    /// Every artist credited, by name and in order, with a page or not:
    /// what a scrobbler lists. A history saved before they were kept has
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credited: Vec<String>,
    /// The ids of the plain video channels credited, as YouTube credits a
    /// fan upload: no page to open, but what a list of channels known for
    /// AI music is matched against.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<String>,
    /// The recording's ISRC, when the service or the file's tags give one,
    /// as they write it: what a scrobbler looks the listen up on MusicBrainz
    /// by before its artist and title, and what a lyrics source knows the
    /// recording by under another name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    /// Where it sits on its album, when the service says: a scrobbler
    /// sends it beside the album's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_number: Option<u32>,
    /// Who the album is credited to, when the service says: what the
    /// Discord status can be named after.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub album_artist: String,
    /// The genres its service files it under, in its order. Left out of the
    /// history, which is never put in the order of them.
    #[serde(skip)]
    pub genres: Vec<String>,
    /// Who put it in the playlist it is listed in, where several people put
    /// songs there: a shared playlist or a blend on Spotify. Left out of the
    /// history, which is of no playlist, and of the queue kept between runs.
    #[serde(skip)]
    pub added_by: Option<String>,
    /// How many times it was played, when the service counts: the user's
    /// own plays on a server of theirs, everyone's on Spotify. Left out of
    /// the history, where it would only go stale.
    #[serde(skip)]
    pub plays: Option<u64>,
    /// The service it was played on, by its slug: set as the track starts,
    /// for the history, which outlives a change of service, where its ids
    /// name nothing or another song. Two servers of one kind share a slug,
    /// as they do in the play counts. A radio station, which plays on any
    /// service, has none, nor has a history saved before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// The release a file's tags name on MusicBrainz: the cover shown on
    /// Discord is asked for by it before any search by name, which may
    /// find another edition's. A service's track has none, nor has one a
    /// Sonora Session handed over, nor a history saved before it was kept.
    #[serde(default, skip_serializing_if = "MusicBrainz::is_empty")]
    pub musicbrainz: MusicBrainz,
}

fn unsaid_is_private() -> bool {
    true
}

/// The MusicBrainz release and release group a file's tags name, each
/// empty where they name none.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MusicBrainz {
    pub release: String,
    pub group: String,
}

impl MusicBrainz {
    pub fn is_empty(&self) -> bool {
        self.release.is_empty() && self.group.is_empty()
    }
}

/// An artist a track is credited to, and the id of their page.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Credit {
    pub id: String,
    pub name: String,
}

/// How long `tracks` run together, stopping at what a length holds where
/// `sum` would panic. sonora holds each length it reads to thirty days;
/// a track kept in a file of the app's own came past that.
pub fn running(tracks: &[Track]) -> Duration {
    let lengths = tracks.iter().map(|track| track.duration);
    lengths.fold(Duration::ZERO, Duration::saturating_add)
}

/// A release date, or the bare year a file of an earlier version holds. One
/// that is neither reads as none: an error would lose the whole file.
fn date_or_year<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<music::ReleaseDate>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Date(String),
        Year(i32),
        Odd(serde::de::IgnoredAny),
    }
    let kept: Option<Kept> = serde::Deserialize::deserialize(from)?;
    Ok(kept.and_then(|kept| match kept {
        Kept::Date(date) => music::ReleaseDate::parse(&date),
        Kept::Year(year) => music::ReleaseDate::from_parts(year, 0, 0),
        Kept::Odd(_) => None,
    }))
}

impl Track {
    /// `fresh` in this copy's place, as its file reads after its tags were
    /// written. When it came into the list it is in, and where it was played
    /// in the history, stay this copy's.
    pub fn retag(&mut self, fresh: &Track) {
        let (added, service) = (self.added.take(), self.service.take());
        *self = Track {
            added,
            service,
            ..fresh.clone()
        };
    }

    /// A track with only the fields a caller cares about set. Tests and
    /// previews want a title and an artist, not eight fields of ceremony.
    pub fn sample(title: &str, artist: &str, duration: Duration) -> Self {
        Self {
            id: TrackId::from(0),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration,
            cover: None,
            unsigned_cover: None,
            private_art: false,
            tags: Vec::new(),
            added: None,
            explicit: false,
            ai: false,
            unavailable: false,
            released: None,
            album_id: None,
            artists: Vec::new(),
            credited: Vec::new(),
            channels: Vec::new(),
            isrc: None,
            track_number: None,
            disc_number: None,
            album_artist: String::new(),
            plays: None,
            service: None,
            genres: Vec::new(),
            added_by: None,
            musicbrainz: MusicBrainz::default(),
        }
    }

    /// Whether this track may be played, given whether the user allows
    /// explicit content.
    ///
    /// TIDAL's own setting, and its own wording: a blocked track is not
    /// hidden, it refuses to start. Hiding it would leave holes in an
    /// album with no way to tell why. A song made by AI is another matter:
    /// it is left out of what is still to come, and one started by hand
    /// plays, as in Sonora.
    pub fn allowed(&self, allow_explicit: bool) -> bool {
        allow_explicit || !self.explicit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_date_is_kept_to_the_day_and_a_bare_year_kept_before_is_still_read() {
        let mut track = Track::sample("Song", "Someone", std::time::Duration::ZERO);
        let dates = ["2020-01-02", "2020"].map(music::ReleaseDate::parse);
        for released in dates.into_iter().chain([None]) {
            track.released = released;
            let kept = serde_json::to_string(&track).expect("written");
            let read: Track = serde_json::from_str(&kept).expect("read");
            assert_eq!(read.released, released, "{kept}");
        }
        track.released = music::ReleaseDate::parse("2020-01-02");
        let mut kept = serde_json::to_value(&track).expect("written");
        let kept = kept.as_object_mut().expect("a table");
        kept.remove("released").expect("its date");
        kept.insert("year".into(), 1999.into());
        let read: Track = serde_json::from_value(kept.clone().into()).expect("read");
        assert_eq!(read.released, Some(music::ReleaseDate::Year(1999)));
        // One odd value never loses the history it is in.
        for odd in [
            0.into(),
            12345.into(),
            "".into(),
            "soon".into(),
            true.into(),
        ] {
            kept.insert("year".into(), odd);
            let read: Track = serde_json::from_value(kept.clone().into()).unwrap();
            assert_eq!(read.released, None, "{kept:?}");
        }
    }

    #[test]
    fn quality_maps_to_api_param() {
        assert_eq!(Quality::HiResLossless.as_param(), "HI_RES_LOSSLESS");
        assert_eq!(Quality::Lossless.as_param(), "LOSSLESS");
        assert_eq!(Quality::High.as_param(), "HIGH");
        assert_eq!(Quality::Low.as_param(), "LOW");
    }

    #[test]
    fn quality_parses_from_api_response() {
        // The API echoes back what it actually delivered, which may be lower
        // than requested — that value must round-trip.
        assert_eq!(
            "HI_RES_LOSSLESS".parse::<Quality>().unwrap(),
            Quality::HiResLossless
        );
        assert_eq!("HIGH".parse::<Quality>().unwrap(), Quality::High);
        assert!("NONSENSE".parse::<Quality>().is_err());
    }
    #[test]
    fn a_track_is_blocked_only_when_explicit_and_explicit_is_off() {
        let flagged = |explicit, ai| Track {
            explicit,
            ai,
            ..Track::sample("A Track", "Someone", std::time::Duration::from_secs(200))
        };
        assert!(flagged(true, false).allowed(true), "explicit allowed");
        assert!(!flagged(true, false).allowed(false), "explicit is off");
        assert!(flagged(false, false).allowed(false), "this is not explicit");
        // A song made by AI is left out of what is to come, not refused:
        // started by hand, it plays.
        assert!(flagged(false, true).allowed(false));
    }

    #[test]
    fn a_track_id_reads_from_a_number_or_a_string() {
        // The history on disk was written when ids were numbers. It still
        // loads, and what is written from now on is text, as a Subsonic
        // or Spotify id has to be.
        let old: TrackId = serde_json::from_str("655911").unwrap();
        let new: TrackId = serde_json::from_str("\"655911\"").unwrap();
        let named: TrackId = serde_json::from_str("\"al-1f3a\"").unwrap();
        assert_eq!(old, new);
        assert_eq!(old, TrackId::from(655911));
        assert_eq!(named.as_str(), "al-1f3a");
        assert_eq!(serde_json::to_string(&old).unwrap(), "\"655911\"");
    }
}
