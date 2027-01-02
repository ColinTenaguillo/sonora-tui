//! Discord Rich Presence: what is playing, on the user's Discord profile.
//!
//! Off unless the config names a Discord application, since the name shown
//! beside the track is the application's and only the user can register
//! one. The socket blocks on every round trip, so it lives on a thread of
//! its own, fed over a channel; a Discord that is not running is tried
//! again later rather than reported on every track.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use discord_rich_presence::{activity, error::Error, DiscordIpc, DiscordIpcClient};

use crate::config::{DiscordBadge, DiscordConfig, DiscordDisplay, DiscordName};
use crate::domain::Track;

mod cover;
pub use cover::{shareable, Covers, Found, Portraits, Search};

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
    /// Which line Discord's member list shows.
    pub display: DiscordDisplay,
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
    pub badge: Option<Badge>,
    /// Under the status, for the listener's friends: Discord shows the
    /// listener none of their own.
    pub buttons: Vec<Button>,
    pub links: Links,
}

/// The pages behind the title, the artists and the cover, which a friend
/// clicks through to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Links {
    pub track: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    pub url: String,
}

/// The small picture on the cover, with its tooltip: an image uploaded to
/// the Discord application under a key, or the address of an artist's
/// picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    pub image: String,
    pub text: String,
}

/// The service a track came from, as the status names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// The key of its icon: its slug, the same for each of its accounts.
    pub kind: &'static str,
    pub name: &'static str,
    /// What it calls listening to it.
    pub listening_to: &'static str,
}

/// What a status told to Discord still waits for: a cover to look up,
/// and the artist's picture to ask the service for.
#[derive(Debug, Default)]
pub struct Wanted {
    pub cover: Option<Search>,
    pub portrait: Option<(&'static str, String)>,
}

/// What a status is built from: the track, whether and how far it plays,
/// the cover and the artist's picture Discord may show, and the service
/// it came from, none for a station, which no service plays.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub track: &'a Track,
    pub playing: bool,
    pub position: Duration,
    pub cover: Option<&'a str>,
    pub portrait: Option<&'a str>,
    /// The pages of the song, its first credited artist and its album on
    /// the service it came from, where it has them.
    pub page: Option<&'a str>,
    pub artist_page: Option<&'a str>,
    pub album_page: Option<&'a str>,
    pub source: Option<Source>,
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
    let service = seen.source.map(|s| s.listening_to);
    // Hidden details must not let a name that tells which track plays
    // through, as Sonora's status leaves them out.
    let named = if options.hide_details && options.name.names_track() {
        DiscordName::App
    } else {
        options.name
    };
    let name = listening(named, track, service);
    let badge = badge(options.badge, &seen, options.hide_details);
    let buttons = buttons(options, &seen);
    if options.hide_details {
        return Presence::On(Box::new(Status {
            name,
            display: DiscordDisplay::Name,
            details: ANONYMOUS.to_owned(),
            started: seen.playing.then(|| epoch(seen.since)),
            badge,
            buttons,
            ..Status::default()
        }));
    }
    let started = epoch(now.checked_sub(seen.position).unwrap_or(now));
    let length = i64::try_from(track.duration.as_secs()).unwrap_or(0);
    Presence::On(Box::new(Status {
        name,
        display: options.display,
        details: fit_text(&track.title).unwrap_or_else(|| MUSIC.to_owned()),
        state: fit_text(&track.artist),
        image: seen.cover.map(str::to_owned),
        image_text: options.show_album.then(|| fit_text(&track.album)).flatten(),
        started: seen.playing.then_some(started),
        // A station has no length: its clock counts up, with no end.
        ends: (seen.playing && length > 0).then(|| started.saturating_add(length)),
        badge,
        buttons,
        links: Links {
            track: seen.page.filter(|url| linkable(url)).map(str::to_owned),
            artist: seen
                .artist_page
                .filter(|url| linkable(url))
                .map(str::to_owned),
            album: seen
                .album_page
                .filter(|url| linkable(url))
                .map(str::to_owned),
        },
    }))
}

/// The buttons the config asks for, as Sonora's status offers them: the
/// song on sono.rs, but for one with no page on a service or while hidden
/// details would give the song away, and the application's own page.
fn buttons(options: &DiscordConfig, seen: &Seen<'_>) -> Vec<Button> {
    let wanted = options.service_button && !options.hide_details;
    let page = seen.page.filter(|url| wanted && openable(url));
    let page = page.filter(|_| seen.source.is_some());
    let song = page.and_then(anywhere).map(|url| Button {
        label: "Open on sono.rs".to_owned(),
        url,
    });
    let app = options.app_button.then(|| Button {
        label: format!("Get {APP}"),
        url: HOME.to_owned(),
    });
    song.into_iter().chain(app).collect()
}

/// The page of sono.rs that finds the song at `page` on every service, so
/// a friend opens it on theirs. It looks the song up once it is opened:
/// nothing is sent there while music plays.
fn anywhere(page: &str) -> Option<String> {
    let url = reqwest::Url::parse_with_params(SONG_FINDER, [("url", page)]).ok()?;
    openable(url.as_str()).then(|| url.into())
}

/// The small picture `choice` asks for, as Sonora's status picks it. The
/// artist's is the first credited artist's, where Discord can fetch it;
/// without it, as while it is looked up or where hidden details would
/// give the artist away, the service's icon stands in.
fn badge(choice: DiscordBadge, seen: &Seen<'_>, hidden: bool) -> Option<Badge> {
    let service = || {
        seen.source.map(|s| Badge {
            image: s.kind.to_owned(),
            text: s.name.to_owned(),
        })
    };
    match choice {
        DiscordBadge::Off => None,
        DiscordBadge::Service => service(),
        DiscordBadge::App => Some(Badge {
            image: APP.to_owned(),
            text: APP.to_owned(),
        }),
        DiscordBadge::Artist => {
            let picture = seen.portrait.filter(|url| !hidden && shareable(url));
            let artist = seen.track.artists.first().and_then(|a| fit_text(&a.name));
            match picture.zip(artist) {
                Some((image, text)) => Some(Badge {
                    image: image.to_owned(),
                    text,
                }),
                None => service(),
            }
        }
    }
}

/// Whether Discord takes `url` behind a button: an https address within
/// its length limit. It turns the whole status down over one it refuses.
fn openable(url: &str) -> bool {
    url.starts_with("https://") && url.encode_utf16().count() <= MAX_BUTTON_UNITS
}

/// The same, behind a line or the cover, where it takes less.
fn linkable(url: &str) -> bool {
    url.starts_with("https://") && url.encode_utf16().count() <= MAX_LINK_UNITS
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
/// The longest address Discord takes behind a button, in UTF-16 units.
const MAX_BUTTON_UNITS: usize = 512;
/// The longest address Discord takes behind a line or the cover.
const MAX_LINK_UNITS: usize = 256;
/// What the status says where the track names nothing.
const MUSIC: &str = "Music";
/// What a status without details says, as Sonora's does.
const ANONYMOUS: &str = "Listening to music";
/// The key of the application's own badge, and its tooltip.
const APP: &str = "sonora-tui";
/// Where the application's button takes a friend who presses it.
const HOME: &str = "https://github.com/ColinTenaguillo/sonora-tui";
/// Where sono.rs finds a song from its page on any service.
const SONG_FINDER: &str = "https://sono.rs/t";

/// How long before a status Discord could not be given is offered again. A
/// newer one does not wait for that.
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
        .spawn(move || {
            run(
                DiscordIpcClient::new(&application_id),
                receiver,
                SETTLE,
                RETRY,
            )
        })
    {
        tracing::warn!("discord: cannot start the presence thread: {error}");
    }
    sender
}

/// Shows on `client` what the app sends, once it stays wanted for `settle`.
/// What Discord could not be given is offered again every `retry`.
fn run(
    mut client: impl DiscordIpc,
    receiver: Receiver<Presence>,
    settle: Duration,
    retry: Duration,
) {
    // What Discord shows, so the same status is not sent twice: nothing
    // without a connection.
    let mut shown = Presence::Off;
    let mut owed = None;
    let mut away = false;
    while let Some(wanted) = next_wanted(&receiver, owed.take(), settle, retry) {
        if wanted == shown {
            continue;
        }
        match offer(&mut client, &wanted) {
            Ok(()) => (shown, away) = (wanted, false),
            Err(error) => {
                // Said once, however long Discord stays closed.
                if !away {
                    tracing::info!("discord: not reachable ({error}); trying again later");
                }
                (shown, away) = (Presence::Off, true);
                owed = Some(wanted);
            }
        }
    }
    let _ = client.clear_activity();
    let _ = client.close();
}

/// The last of what the app sends next, or what Discord is still `owed` once
/// `retry` passed with nothing newer. None once the app has let go of the
/// channel.
fn next_wanted(
    receiver: &Receiver<Presence>,
    owed: Option<Presence>,
    settle: Duration,
    retry: Duration,
) -> Option<Presence> {
    let came = match owed {
        Some(_) => receiver.recv_timeout(retry),
        None => receiver.recv().map_err(RecvTimeoutError::from),
    };
    match came {
        Ok(first) => settled(receiver, first, settle),
        Err(RecvTimeoutError::Timeout) => owed,
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

/// `wanted` given to Discord, over a new connection where there is none: the
/// first one, or the next after a Discord that restarted closed its own.
fn offer<C: DiscordIpc>(client: &mut C, wanted: &Presence) -> Result<(), Error> {
    let give = |client: &mut C| match wanted {
        Presence::Off => client.clear_activity(),
        Presence::On(status) => client.set_activity(activity_of(status)),
    };
    give(client).or_else(|_| {
        client.connect()?;
        give(client).inspect(|()| tracing::info!("discord: connected"))
    })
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
    // The member list names the status itself when there is no artist to
    // show.
    let display = match status.display {
        DiscordDisplay::Artist if status.state.is_some() => activity::StatusDisplayType::State,
        DiscordDisplay::Title => activity::StatusDisplayType::Details,
        DiscordDisplay::Name | DiscordDisplay::Artist => activity::StatusDisplayType::Name,
    };
    let mut activity = activity::Activity::new()
        .activity_type(activity::ActivityType::Listening)
        .status_display_type(display)
        .details(status.details.as_str());
    if let Some(name) = &status.name {
        activity = activity.name(name.as_str());
    }
    if let Some(url) = &status.links.track {
        activity = activity.details_url(url.as_str());
    }
    if let Some(state) = &status.state {
        activity = activity.state(state.as_str());
        if let Some(url) = &status.links.artist {
            activity = activity.state_url(url.as_str());
        }
    }
    if status.image.is_some() || status.image_text.is_some() || status.badge.is_some() {
        let mut assets = activity::Assets::new();
        if let Some(image) = &status.image {
            assets = assets.large_image(image.as_str());
            if let Some(url) = &status.links.album {
                assets = assets.large_url(url.as_str());
            }
        }
        if let Some(text) = &status.image_text {
            assets = assets.large_text(text.as_str());
        }
        if let Some(badge) = &status.badge {
            assets = assets
                .small_image(badge.image.as_str())
                .small_text(badge.text.as_str());
        }
        activity = activity.assets(assets);
    }
    if !status.buttons.is_empty() {
        let buttons = status.buttons.iter();
        let buttons = buttons.map(|b| activity::Button::new(b.label.as_str(), b.url.as_str()));
        activity = activity.buttons(buttons.collect());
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
        let credit = |id: &str, name: &str| crate::domain::Credit {
            id: id.into(),
            name: name.into(),
        };
        Track {
            album: "Kind of Blue".into(),
            album_artist: "Miles Davis".into(),
            artists: vec![credit("a-1", "Miles Davis"), credit("a-2", "John Coltrane")],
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
            portrait: Some("https://i.scdn.co/image/miles"),
            page: None,
            artist_page: None,
            album_page: None,
            source: Some(Source {
                kind: "spotify",
                name: "Spotify",
                listening_to: "Spotify",
            }),
            since: UNIX_EPOCH + Duration::from_secs(NOON - 600),
        }
    }

    /// The same, on a service with pages for the song, its artist and its
    /// album.
    fn paged(track: &Track) -> Seen<'_> {
        Seen {
            page: Some("https://open.spotify.com/track/so-what"),
            artist_page: Some("https://open.spotify.com/artist/miles"),
            album_page: Some("https://open.spotify.com/album/kind-of-blue"),
            ..seen(track)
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

    /// The status itself, without the buttons under it.
    fn drawn(presence: &Presence) -> serde_json::Value {
        let mut sent = sent(presence);
        sent.as_object_mut().map(|status| status.remove("buttons"));
        sent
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
            drawn(&shown),
            serde_json::json!({
                "type": 2,
                "status_display_type": 0,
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
            drawn(&status(paused, &stays, at_noon())),
            serde_json::json!({
                "type": 2,
                "status_display_type": 0,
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
            drawn(&status(seen(&track), &hidden, at_noon())),
            serde_json::json!({
                "type": 2,
                "status_display_type": 0,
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
    fn the_member_list_shows_the_chosen_field_and_falls_back_to_the_status_name() {
        let track = so_what();
        let field = |display: DiscordDisplay, state: Option<&str>| {
            let mut status = on(status(seen(&track), &DiscordConfig::default(), at_noon()));
            status.display = display;
            status.state = state.map(str::to_owned);
            sent(&Presence::On(Box::new(status)))["status_display_type"].clone()
        };
        assert_eq!(field(DiscordDisplay::Name, Some("Miles Davis")), 0);
        assert_eq!(field(DiscordDisplay::Artist, Some("Miles Davis")), 1);
        assert_eq!(field(DiscordDisplay::Title, Some("Miles Davis")), 2);
        assert_eq!(field(DiscordDisplay::Artist, None), 0);
    }

    #[test]
    fn hidden_details_drop_a_status_name_that_would_give_the_track_away() {
        let track = so_what();
        let named = |choice: DiscordName| {
            let options = DiscordConfig {
                hide_details: true,
                name: choice,
                display: DiscordDisplay::Title,
                ..DiscordConfig::default()
            };
            let shown = status(seen(&track), &options, at_noon());
            let shown_name = on(shown.clone()).name;
            let display = sent(&shown)["status_display_type"].clone();
            (shown_name, display)
        };
        assert_eq!(named(DiscordName::Title), (None, serde_json::json!(0)));
        for choice in [
            DiscordName::Artist,
            DiscordName::AlbumArtist,
            DiscordName::ArtistTitle,
        ] {
            assert_eq!(named(choice).0, None, "{choice:?}");
        }
        assert_eq!(named(DiscordName::Music).0.as_deref(), Some("Music"));
        assert_eq!(named(DiscordName::Service).0.as_deref(), Some("Spotify"));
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
    fn the_badge_is_the_services_icon_the_artists_picture_or_the_apps_as_the_config_asks() {
        let track = so_what();
        let small = |choice: DiscordBadge, seen: Seen<'_>, hidden: bool| {
            let options = DiscordConfig {
                badge: choice,
                hide_details: hidden,
                ..DiscordConfig::default()
            };
            let assets = &sent(&status(seen, &options, at_noon()))["assets"];
            let field = |key: &str| assets.get(key).and_then(|v| v.as_str()).map(str::to_owned);
            field("small_image").zip(field("small_text"))
        };
        let owned = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        let icon = owned("spotify", "Spotify");
        assert_eq!(small(DiscordBadge::Off, seen(&track), false), None);
        assert_eq!(small(DiscordBadge::Service, seen(&track), false), icon);
        let app = owned("sonora-tui", "sonora-tui");
        assert_eq!(small(DiscordBadge::App, seen(&track), false), app);
        let artist = owned("https://i.scdn.co/image/miles", "Miles Davis");
        assert_eq!(small(DiscordBadge::Artist, seen(&track), false), artist);
        // The service's icon stands in for a picture there is not yet, one
        // Discord cannot fetch, one hidden details would give away, and an
        // artist the service does not credit.
        let without = |portrait| Seen {
            portrait,
            ..seen(&track)
        };
        assert_eq!(small(DiscordBadge::Artist, without(None), false), icon);
        let unfetchable = without(Some("http://nd.test/portrait"));
        assert_eq!(small(DiscordBadge::Artist, unfetchable, false), icon);
        assert_eq!(small(DiscordBadge::Artist, seen(&track), true), icon);
        let uncredited = Track {
            artists: Vec::new(),
            ..so_what()
        };
        assert_eq!(small(DiscordBadge::Artist, seen(&uncredited), false), icon);
        // And a station, which no service plays, has none.
        let station = Seen {
            source: None,
            ..seen(&track)
        };
        assert_eq!(small(DiscordBadge::Service, station, false), None);
    }

    #[test]
    fn the_buttons_open_the_song_on_sono_rs_and_the_applications_page_as_the_config_asks() {
        let track = so_what();
        let labels = |options: DiscordConfig, seen: Seen<'_>| -> serde_json::Value {
            sent(&status(seen, &options, at_noon()))["buttons"].clone()
        };
        let both = serde_json::json!([
            {
                "label": "Open on sono.rs",
                "url": "https://sono.rs/t?url=https%3A%2F%2Fopen.spotify.com%2Ftrack%2Fso-what",
            },
            { "label": "Get sonora-tui", "url": "https://github.com/ColinTenaguillo/sonora-tui" },
        ]);
        assert_eq!(
            labels(DiscordConfig::default(), paged(&track)),
            both,
            "both by default"
        );
        let app = serde_json::json!([both[1].clone()]);
        let hidden = DiscordConfig {
            hide_details: true,
            ..DiscordConfig::default()
        };
        assert_eq!(labels(hidden, paged(&track)), app, "the song stays hidden");
        let unpaged = Seen {
            page: None,
            ..paged(&track)
        };
        assert_eq!(labels(DiscordConfig::default(), unpaged), app, "no page");
        // Too long for Discord in the address of sono.rs, where a "/" takes
        // three characters.
        let long = format!("https://open.spotify.com/track/{}", "a".repeat(450));
        let slashes = format!("https://open.spotify.com/track/{}", "/".repeat(150));
        for refused in ["http://open.spotify.com/track/so-what", &long, &slashes] {
            let refused = Seen {
                page: Some(refused),
                ..paged(&track)
            };
            assert_eq!(labels(DiscordConfig::default(), refused), app, "refused");
        }
        let (song, spotify) = ("a".repeat(449), "https%3A%2F%2Fopen.spotify.com%2Ftrack%2F");
        let longest = format!("https://open.spotify.com/track/{song}");
        let query = "https://music.youtube.com/watch?v=abc&list=RD+1";
        for (page, whole) in [
            (&*longest, format!("https://sono.rs/t?url={spotify}{song}")),
            (
                query,
                "https://sono.rs/t?url=https%3A%2F%2Fmusic.youtube.com%2Fwatch%3Fv%3Dabc%26list%3DRD%2B1"
                    .to_owned(),
            ),
        ] {
            let taken = Seen {
                page: Some(page),
                ..paged(&track)
            };
            assert_eq!(labels(DiscordConfig::default(), taken)[0]["url"], whole);
        }
        let station = Seen {
            source: None,
            ..paged(&track)
        };
        assert_eq!(labels(DiscordConfig::default(), station), app, "no service");
        let no_service = DiscordConfig {
            service_button: false,
            ..DiscordConfig::default()
        };
        assert_eq!(labels(no_service.clone(), paged(&track)), app);
        let none = DiscordConfig {
            app_button: false,
            ..no_service
        };
        assert_eq!(
            labels(none, paged(&track)),
            serde_json::Value::Null,
            "none sent"
        );
        let listen = DiscordConfig {
            app_button: false,
            ..DiscordConfig::default()
        };
        let alone = serde_json::json!([both[0].clone()]);
        assert_eq!(labels(listen, paged(&track)), alone);
    }

    #[test]
    fn the_title_the_artists_and_the_cover_open_their_pages_where_discord_takes_them() {
        let track = so_what();
        let linked = |options: &DiscordConfig, seen: Seen<'_>| -> [serde_json::Value; 3] {
            let sent = sent(&status(seen, options, at_noon()));
            let at = |v: &serde_json::Value| v.clone();
            [
                at(&sent["details_url"]),
                at(&sent["state_url"]),
                at(&sent["assets"]["large_url"]),
            ]
        };
        let all = [
            "https://open.spotify.com/track/so-what",
            "https://open.spotify.com/artist/miles",
            "https://open.spotify.com/album/kind-of-blue",
        ]
        .map(serde_json::Value::from);
        let options = DiscordConfig::default();
        assert_eq!(linked(&options, paged(&track)), all);
        let null = serde_json::Value::Null;
        // The artists' line and the cover only link where they are shown.
        let bare = Track {
            artist: String::new(),
            ..so_what()
        };
        let uncovered = Seen {
            cover: None,
            ..paged(&bare)
        };
        let title = [all[0].clone(), null.clone(), null.clone()];
        assert_eq!(linked(&options, uncovered), title);
        // An address Discord refuses is left out, not the status with it.
        let long = format!("https://open.spotify.com/artist/{}", "a".repeat(225));
        let refused = Seen {
            artist_page: Some(&long),
            album_page: Some("http://open.spotify.com/album/kind-of-blue"),
            ..paged(&track)
        };
        let unlinked = [all[0].clone(), null.clone(), null.clone()];
        assert_eq!(linked(&options, refused), unlinked);
        let longest = format!("https://open.spotify.com/artist/{}", "a".repeat(224));
        assert_eq!(longest.encode_utf16().count(), 256);
        let taken = Seen {
            artist_page: Some(&longest),
            ..paged(&track)
        };
        assert_eq!(linked(&options, taken)[1], longest.as_str());
        // Hidden details give nothing away.
        let hidden = DiscordConfig {
            hide_details: true,
            ..DiscordConfig::default()
        };
        assert_eq!(
            linked(&hidden, paged(&track)),
            [null.clone(), null.clone(), null]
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
                source: service,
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
        let spotify = seen(&track).source;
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

    /// A status that says `title`.
    fn named(title: &str) -> Presence {
        Presence::On(Box::new(Status {
            details: title.to_owned(),
            ..Status::default()
        }))
    }

    #[test]
    fn a_status_is_sent_once_it_stays_wanted_and_nothing_to_show_at_once() {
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

    /// A Discord at the other end of the socket.
    #[derive(Default)]
    struct Fake {
        /// Whether it turns each connection away, in turn, as while it is
        /// closed. The ones after them it takes.
        away: std::vec::IntoIter<bool>,
        /// What the app goes on to as the first is turned away.
        meanwhile: Option<(Sender<Presence>, Presence)>,
        /// Whether it restarts after each status, which ends the connection.
        restarts: bool,
        connected: bool,
        /// Where each title it is given goes, "nothing" once it is cleared.
        given: Option<Sender<String>>,
    }

    impl DiscordIpc for Fake {
        fn get_client_id(&self) -> &str {
            "12"
        }

        fn connect_ipc(&mut self) -> Result<(), Error> {
            self.connected = !self.away.next().unwrap_or(false);
            if self.connected {
                return Ok(());
            }
            if let Some((app, next)) = self.meanwhile.take() {
                let _ = app.send(next);
            }
            Err(Error::IPCNotFound)
        }

        fn write(&mut self, data: &[u8]) -> Result<(), Error> {
            if !self.connected {
                return Err(Error::NotConnected);
            }
            // The head of a frame is no JSON, and a handshake no status.
            let sent: serde_json::Value = serde_json::from_slice(data).unwrap_or_default();
            if let Some(args) = sent.get("args") {
                let title = args["activity"]["details"].as_str().unwrap_or("nothing");
                let given = self.given.as_ref();
                let _ = given.map(|given| given.send(title.to_owned()));
                self.connected = !self.restarts;
            }
            Ok(())
        }

        /// Its answer to a handshake: the head of a frame, then `{}`.
        fn read(&mut self, part: &mut [u8]) -> Result<(), Error> {
            let head = [1, 0, 0, 0, 2, 0, 0, 0];
            part.copy_from_slice(match part.len() == head.len() {
                true => &head,
                false => b"{}",
            });
            Ok(())
        }

        fn close(&mut self) -> Result<(), Error> {
            Ok(())
        }
    }

    /// The thread at work, with `fake` for its Discord, tried again after
    /// `retry`: where the app sends what plays, and what Discord is given.
    /// As a connection is first turned away, the app goes on to `meanwhile`.
    fn at_work(
        mut fake: Fake,
        meanwhile: Option<Presence>,
        retry: Duration,
    ) -> (Sender<Presence>, Receiver<String>) {
        let (app, receiver) = channel();
        let (given, titles) = channel();
        fake.meanwhile = meanwhile.map(|next| (app.clone(), next));
        fake.given = Some(given);
        std::thread::spawn(move || run(fake, receiver, Duration::from_millis(1), retry));
        (app, titles)
    }

    /// The next title Discord is given, waited for as long as a loaded
    /// machine may take.
    fn next(titles: &Receiver<String>) -> Option<String> {
        titles.recv_timeout(Duration::from_secs(10)).ok()
    }

    #[test]
    fn a_status_discord_was_not_there_for_is_sent_once_it_is() {
        let closed = Fake {
            away: vec![true, true].into_iter(),
            ..Fake::default()
        };
        let (app, titles) = at_work(closed, None, Duration::from_millis(5));
        let _ = app.send(named("So What"));
        assert_eq!(next(&titles).as_deref(), Some("So What"));
        drop(app);
        assert_eq!(next(&titles).as_deref(), Some("nothing"), "as the app ends");
    }

    #[test]
    fn a_status_sent_to_a_discord_that_restarted_goes_out_on_a_new_connection_at_once() {
        let restarting = Fake {
            restarts: true,
            ..Fake::default()
        };
        let (app, titles) = at_work(restarting, None, Duration::from_secs(3_600));
        for (status, title) in [
            (named("So What"), "So What"),
            (named("Freddie Freeloader"), "Freddie Freeloader"),
            (Presence::Off, "nothing"),
        ] {
            let _ = app.send(status);
            assert_eq!(next(&titles).as_deref(), Some(title));
        }
    }

    #[test]
    fn the_song_skipped_to_while_discord_was_away_is_the_one_shown() {
        let closing = Fake {
            away: vec![false, true].into_iter(),
            restarts: true,
            ..Fake::default()
        };
        let back = Some(named("So What"));
        let (app, titles) = at_work(closing, back, Duration::from_secs(3_600));
        let _ = app.send(named("So What"));
        assert_eq!(next(&titles).as_deref(), Some("So What"));
        // Turned away with this one, it shows nothing by the time the app
        // is back on the one it had.
        let _ = app.send(named("Freddie Freeloader"));
        assert_eq!(next(&titles).as_deref(), Some("So What"));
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
