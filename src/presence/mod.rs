//! Discord Rich Presence: what is playing, on the user's Discord profile.
//!
//! Off unless the config names a Discord application, since the name shown
//! beside the track is the application's and only the user can register
//! one. The socket blocks on every round trip, so it lives on a thread of
//! its own, fed over a channel; a Discord that is not running is tried
//! again later rather than reported on every track.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};

use crate::config::{DiscordConfig, DiscordName};
use crate::domain::Track;

mod cover;
pub use cover::{shareable, Covers, Found, Search};

/// What to show, or that there is nothing to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    On(Box<Status>),
    Off,
}

/// The status as Discord draws it, line by line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// What it is called after "Listening to"; none leaves the
    /// application's own name.
    pub name: Option<String>,
    /// The first line: the title.
    pub details: String,
    /// The second: the artists.
    pub state: Option<String>,
    pub image: Option<String>,
    /// The album, under the artists.
    pub image_text: Option<String>,
    /// When the clock started and when it ends, in seconds since the
    /// epoch: none while nothing plays.
    pub started: Option<i64>,
    pub ends: Option<i64>,
}

/// What a status is built from: the track, whether and how far it plays,
/// the cover Discord may show, and what the service it came from calls
/// listening to it, none for a station, which no service plays.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub track: &'a Track,
    pub playing: bool,
    pub position: Duration,
    pub cover: Option<&'a str>,
    pub service: Option<&'a str>,
    /// When the listener began, which a status without details counts
    /// from rather than from the track.
    pub since: SystemTime,
}

/// The status for what is `seen`, as `[discord]` asks for it, at `now`:
/// none while paused unless it is asked to stay, as in Sonora, and then
/// with no clock, so nothing goes on counting.
pub fn status(seen: Seen<'_>, options: &DiscordConfig, now: SystemTime) -> Presence {
    let track = seen.track;
    if !seen.playing && !options.show_paused {
        return Presence::Off;
    }
    let name = listening(options.name, track, seen.service);
    if options.hide_details {
        return Presence::On(Box::new(Status {
            name,
            details: ANONYMOUS.to_owned(),
            started: seen.playing.then(|| epoch(seen.since)),
            ..Status::default()
        }));
    }
    let started = epoch(now.checked_sub(seen.position).unwrap_or(now));
    let length = i64::try_from(track.duration.as_secs()).unwrap_or(0);
    Presence::On(Box::new(Status {
        name,
        details: fit_text(&track.title).unwrap_or_else(|| MUSIC.to_owned()),
        state: fit_text(&track.artist),
        image: seen.cover.map(str::to_owned),
        image_text: options.show_album.then(|| fit_text(&track.album)).flatten(),
        started: seen.playing.then_some(started),
        // A station has no length: its clock counts up, with no end.
        ends: (seen.playing && length > 0).then(|| started.saturating_add(length)),
    }))
}

/// What the status calls itself for `name`, or none to leave the
/// application's own name. A value the track leaves empty, such as an
/// album artist the service does not name, says Music rather than
/// borrowing another field, as Sonora's status does.
fn listening(name: DiscordName, track: &Track, service: Option<&str>) -> Option<String> {
    let music = || Some(MUSIC.to_owned());
    match name {
        DiscordName::App => None,
        DiscordName::Service => service.map(str::to_owned),
        DiscordName::Music => music(),
        DiscordName::Title => fit_text(&track.title).or_else(music),
        DiscordName::Artist => fit_text(&track.artist).or_else(music),
        DiscordName::AlbumArtist => fit_text(&track.album_artist).or_else(music),
        DiscordName::ArtistTitle => {
            let both = [track.artist.trim(), track.title.trim()];
            let named: Vec<&str> = both.into_iter().filter(|s| !s.is_empty()).collect();
            fit_text(&named.join(" - ")).or_else(music)
        }
    }
}

/// Cuts a value to what Discord takes in a line, or drops it if nothing
/// is left: Discord turns the whole status down over one line too long.
/// A lone character is padded with a no-break space, which Discord counts
/// as the second it insists on and draws as nothing.
fn fit_text(value: &str) -> Option<String> {
    let mut units = 0;
    let fitted: String = value
        .trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_TEXT_UNITS
        })
        .collect();
    let mut fitted = fitted.trim_end().to_owned();
    match fitted.chars().count() {
        0 => None,
        1 => {
            fitted.push('\u{a0}');
            Some(fitted)
        }
        _ => Some(fitted),
    }
}

/// The longest line Discord takes, in UTF-16 units.
const MAX_TEXT_UNITS: usize = 128;
/// What the status says where the track names nothing.
const MUSIC: &str = "Music";
/// What a status without details says, as Sonora's does.
const ANONYMOUS: &str = "Listening to music";

/// How long to leave Discord alone after it could not be reached.
const RETRY: Duration = Duration::from_secs(15);
/// How long a status has to stay wanted before it is sent, as Sonora's
/// status waits: Discord takes a few updates a minute and drops the rest,
/// so a row stepped through in Settings, or tracks skipped through, would
/// leave it showing one passed on the way.
const SETTLE: Duration = Duration::from_secs(1);

/// Starts the presence thread for `application_id`. Dropping the sender
/// ends it, clearing what was shown.
pub fn spawn(application_id: String) -> Sender<Presence> {
    let (sender, receiver) = channel();
    if let Err(error) = std::thread::Builder::new()
        .name("sonora-tui-presence".into())
        .spawn(move || run(application_id, receiver))
    {
        tracing::warn!("discord: cannot start the presence thread: {error}");
    }
    sender
}

fn run(application_id: String, receiver: Receiver<Presence>) {
    let mut client = DiscordIpcClient::new(&application_id);
    let mut connected = false;
    let mut failed_at: Option<Instant> = None;
    // What Discord shows, so the same status is not sent twice.
    let mut shown: Option<Presence> = None;
    while let Ok(first) = receiver.recv() {
        let Some(wanted) = settled(&receiver, first, SETTLE) else {
            break;
        };
        if shown.as_ref() == Some(&wanted) {
            continue;
        }
        if !connected {
            if failed_at.is_some_and(|at| at.elapsed() < RETRY) {
                continue;
            }
            match client.connect() {
                Ok(()) => {
                    connected = true;
                    failed_at = None;
                    tracing::info!("discord: connected");
                }
                Err(error) => {
                    tracing::info!("discord: not reachable ({error}); trying again later");
                    failed_at = Some(Instant::now());
                    continue;
                }
            }
        }
        let sent = match &wanted {
            Presence::Off => client.clear_activity(),
            Presence::On(status) => client.set_activity(activity_of(status)),
        };
        match sent {
            Ok(()) => shown = Some(wanted),
            Err(error) => {
                tracing::info!("discord: lost ({error}); trying again later");
                connected = false;
                failed_at = Some(Instant::now());
                shown = None;
            }
        }
    }
    if connected {
        let _ = client.clear_activity();
        let _ = client.close();
    }
}

/// The last of a burst: what is wanted once nothing newer came for
/// `wait`, or none once the app has let go of the channel. Nothing to
/// show goes at once.
fn settled(
    receiver: &Receiver<Presence>,
    mut wanted: Presence,
    wait: Duration,
) -> Option<Presence> {
    while wanted != Presence::Off {
        match receiver.recv_timeout(wait) {
            Ok(newer) => wanted = newer,
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
    Some(wanted)
}

/// Seconds since the epoch, as Discord's clock reads them.
fn epoch(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// The activity Discord is sent for `status`: listening, its lines in
/// their places, the cover and the album on the artwork, and the clock.
fn activity_of(status: &Status) -> activity::Activity<'_> {
    let mut activity = activity::Activity::new()
        .activity_type(activity::ActivityType::Listening)
        .details(status.details.as_str());
    if let Some(name) = &status.name {
        activity = activity.name(name.as_str());
    }
    if let Some(state) = &status.state {
        activity = activity.state(state.as_str());
    }
    if status.image.is_some() || status.image_text.is_some() {
        let mut assets = activity::Assets::new();
        if let Some(image) = &status.image {
            assets = assets.large_image(image.as_str());
        }
        if let Some(text) = &status.image_text {
            assets = assets.large_text(text.as_str());
        }
        activity = activity.assets(assets);
    }
    if let Some(started) = status.started {
        let mut timestamps = activity::Timestamps::new().start(started);
        if let Some(ends) = status.ends {
            timestamps = timestamps.end(ends);
        }
        activity = activity.timestamps(timestamps);
    }
    activity
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-23, noon UTC: a clock reading for the tests to count from.
    const NOON: u64 = 1_798_027_200;

    fn so_what() -> Track {
        Track {
            album: "Kind of Blue".into(),
            album_artist: "Miles Davis".into(),
            ..Track::sample(
                "So What",
                "Miles Davis, John Coltrane",
                Duration::from_secs(545),
            )
        }
    }

    fn seen(track: &Track) -> Seen<'_> {
        Seen {
            track,
            playing: true,
            position: Duration::from_secs(30),
            cover: Some("https://i.scdn.co/image/kind-of-blue"),
            service: Some("Spotify"),
            since: UNIX_EPOCH + Duration::from_secs(NOON - 600),
        }
    }

    fn at_noon() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(NOON)
    }

    /// What Discord is sent, as it reads it.
    fn sent(presence: &Presence) -> serde_json::Value {
        match presence {
            Presence::On(status) => serde_json::to_value(activity_of(status)).expect("an activity"),
            Presence::Off => serde_json::Value::Null,
        }
    }

    fn on(presence: Presence) -> Status {
        match presence {
            Presence::On(status) => *status,
            Presence::Off => panic!("nothing shown"),
        }
    }

    #[test]
    fn a_playing_track_is_sent_with_its_lines_its_cover_and_a_clock_from_where_it_is() {
        let track = so_what();
        let shown = status(seen(&track), &DiscordConfig::default(), at_noon());
        let noon = NOON as i64;
        assert_eq!(
            sent(&shown),
            serde_json::json!({
                "type": 2,
                "details": "So What",
                "state": "Miles Davis, John Coltrane",
                "assets": {
                    "large_image": "https://i.scdn.co/image/kind-of-blue",
                    "large_text": "Kind of Blue",
                },
                "timestamps": { "start": noon - 30, "end": noon - 30 + 545 },
            })
        );
    }

    #[test]
    fn a_paused_track_leaves_the_profile_unless_asked_to_stay_and_then_stops_the_clock() {
        let track = so_what();
        let paused = Seen {
            playing: false,
            ..seen(&track)
        };
        let gone = status(paused, &DiscordConfig::default(), at_noon());
        assert_eq!(gone, Presence::Off, "off by default, as in Sonora");
        let stays = DiscordConfig {
            show_paused: true,
            ..DiscordConfig::default()
        };
        assert_eq!(
            sent(&status(paused, &stays, at_noon())),
            serde_json::json!({
                "type": 2,
                "details": "So What",
                "state": "Miles Davis, John Coltrane",
                "assets": {
                    "large_image": "https://i.scdn.co/image/kind-of-blue",
                    "large_text": "Kind of Blue",
                },
            })
        );
        let playing = status(seen(&track), &stays, at_noon());
        assert!(sent(&playing).get("timestamps").is_some(), "counts again");
    }

    #[test]
    fn without_details_the_status_says_only_that_music_plays_since_listening_began() {
        let track = so_what();
        let hidden = DiscordConfig {
            hide_details: true,
            name: DiscordName::Service,
            ..DiscordConfig::default()
        };
        let noon = NOON as i64;
        assert_eq!(
            sent(&status(seen(&track), &hidden, at_noon())),
            serde_json::json!({
                "type": 2,
                "name": "Spotify",
                "details": "Listening to music",
                "timestamps": { "start": noon - 600 },
            })
        );
        let paused = Seen {
            playing: false,
            ..seen(&track)
        };
        let kept = DiscordConfig {
            show_paused: true,
            ..hidden.clone()
        };
        assert_eq!(on(status(paused, &kept, at_noon())).started, None);
        assert_eq!(status(paused, &hidden, at_noon()), Presence::Off);
    }

    #[test]
    fn the_album_line_goes_when_the_config_leaves_it_out() {
        let track = so_what();
        let bare = DiscordConfig {
            show_album: false,
            ..DiscordConfig::default()
        };
        let cover = serde_json::json!({ "large_image": "https://i.scdn.co/image/kind-of-blue" });
        assert_eq!(
            sent(&status(seen(&track), &bare, at_noon()))["assets"],
            cover
        );
    }

    #[test]
    fn a_station_counts_up_with_no_end() {
        let station = Track {
            duration: Duration::ZERO,
            ..so_what()
        };
        let shown = status(seen(&station), &DiscordConfig::default(), at_noon());
        assert_eq!(
            sent(&shown)["timestamps"],
            serde_json::json!({ "start": NOON as i64 - 30 })
        );
        let jingle = Track {
            duration: Duration::from_secs(1),
            ..so_what()
        };
        let shown = on(status(seen(&jingle), &DiscordConfig::default(), at_noon()));
        assert_eq!(shown.ends, Some(NOON as i64 - 29));
    }

    #[test]
    fn the_album_is_on_the_artwork_with_no_cover_and_the_cover_with_no_album() {
        let track = so_what();
        let bare = Seen {
            cover: None,
            ..seen(&track)
        };
        let shown = status(bare, &DiscordConfig::default(), at_noon());
        let album = serde_json::json!({ "large_text": "Kind of Blue" });
        assert_eq!(sent(&shown)["assets"], album);
        let single = Track {
            album: String::new(),
            ..so_what()
        };
        let shown = status(seen(&single), &DiscordConfig::default(), at_noon());
        let cover = serde_json::json!({ "large_image": "https://i.scdn.co/image/kind-of-blue" });
        assert_eq!(sent(&shown)["assets"], cover);
    }

    #[test]
    fn the_status_is_named_as_the_config_asks_and_music_where_the_track_names_nothing() {
        let track = so_what();
        let named = |name, track: &Track, service| {
            let seen = Seen {
                service,
                ..seen(track)
            };
            let options = DiscordConfig {
                name,
                ..DiscordConfig::default()
            };
            let shown = status(seen, &options, at_noon());
            sent(&shown)
                .get("name")
                .map(|n| n.as_str().unwrap_or_default().to_owned())
        };
        let spotify = Some("Spotify");
        let all = [
            (DiscordName::App, None),
            (DiscordName::Service, Some("Spotify")),
            (DiscordName::Music, Some("Music")),
            (DiscordName::Title, Some("So What")),
            (DiscordName::Artist, Some("Miles Davis, John Coltrane")),
            (DiscordName::AlbumArtist, Some("Miles Davis")),
            (
                DiscordName::ArtistTitle,
                Some("Miles Davis, John Coltrane - So What"),
            ),
        ];
        for (name, said) in all {
            assert_eq!(named(name, &track, spotify).as_deref(), said, "{name:?}");
        }
        // A station is played by no service, and its artists are the
        // song's it says it plays, which may be none.
        assert_eq!(named(DiscordName::Service, &track, None), None);
        let bare = Track {
            artist: " ".into(),
            album_artist: String::new(),
            ..Track::sample("", "", Duration::ZERO)
        };
        for name in [
            DiscordName::Title,
            DiscordName::Artist,
            DiscordName::AlbumArtist,
            DiscordName::ArtistTitle,
        ] {
            assert_eq!(
                named(name, &bare, spotify).as_deref(),
                Some("Music"),
                "{name:?}"
            );
        }
        let untitled = Track {
            title: String::new(),
            ..so_what()
        };
        let artist = named(DiscordName::ArtistTitle, &untitled, spotify);
        assert_eq!(artist.as_deref(), Some("Miles Davis, John Coltrane"));
        let anonymous = Track {
            artist: String::new(),
            ..so_what()
        };
        let title = named(DiscordName::ArtistTitle, &anonymous, spotify);
        assert_eq!(title.as_deref(), Some("So What"));
    }

    #[test]
    fn a_status_is_sent_once_it_stays_wanted_and_nothing_to_show_at_once() {
        let named = |name: &str| {
            Presence::On(Box::new(Status {
                details: name.to_owned(),
                ..Status::default()
            }))
        };
        let wait = Duration::from_millis(20);
        let (sender, receiver) = channel();
        for name in ["Music", "Title", "Artist"] {
            let _ = sender.send(named(name));
        }
        let first = receiver.recv().ok();
        let last = first.and_then(|first| settled(&receiver, first, wait));
        assert_eq!(last, Some(named("Artist")), "the one stopped on");
        let _ = sender.send(named("Title"));
        let _ = sender.send(Presence::Off);
        let off = settled(&receiver, Presence::Off, wait);
        assert_eq!(off, Some(Presence::Off), "not held back");
        assert_eq!(receiver.try_iter().count(), 2, "nor waiting on these");
        drop(sender);
        assert_eq!(
            settled(&receiver, named("Music"), wait),
            None,
            "the app is gone"
        );
    }

    #[test]
    fn a_line_is_cut_to_what_discord_takes_and_a_lone_character_padded() {
        let long = "a".repeat(127) + "é" + "b";
        assert_eq!(fit_text(&long), Some("a".repeat(127) + "é"));
        // Units, not characters: an emoji is two.
        let emoji = "a".repeat(127) + "🎷";
        assert_eq!(fit_text(&emoji), Some("a".repeat(127)));
        assert_eq!(fit_text("  X  "), Some("X\u{a0}".to_owned()));
        assert_eq!(fit_text("   "), None);
        let track = Track {
            title: "x".repeat(200),
            ..so_what()
        };
        let shown = on(status(seen(&track), &DiscordConfig::default(), at_noon()));
        assert_eq!(shown.details.len(), 128);
    }
}
