//! The Settings section: what the app can be told, in the app.
//!
//! Everything here is written straight back to `config.toml`, so a setting
//! changed in a session is still set in the next one. The file stays the
//! authority — this view edits it rather than shadowing it. A service or an
//! output is written once Enter switches to it, not as it is looked at.

use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::theme::Palette;
use crate::domain::Quality;

/// A row of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Service,
    /// Which channel a YouTube Music sign-in acts as.
    Channel,
    Quality,
    Volume,
    Normalisation,
    Gapless,
    Equalizer,
    /// Whether the peaks the equaliser takes over full scale are turned
    /// down rather than clipped.
    Limiter,
    Output,
    MatchRate,
    Autoplay,
    Explicit,
    Ai,
    /// Whether the sections marked on SponsorBlock are jumped over.
    SponsorBlock,
    /// Whether the desktop is told when the track changes.
    Notifications,
    NerdFont,
    Theme,
    /// Whether the system's accent colour takes the place of the theme's.
    SystemAccent,
    /// Which kind of lyrics goes ahead of the others.
    LyricsFirst,
    /// Whether a line in another writing system is drawn with how it is
    /// read in Latin letters.
    Romanized,
    /// Whether the romanisation is the line, and the original stands under
    /// it.
    RomanizedFirst,
    /// Whether the lyrics in one writing system are romanised.
    Romanize(music::WritingSystem),
    /// What the requests to the services go through.
    Proxy,
    /// The Sonora Sessions server of the listener's own.
    SessionServer,
    LastfmKey,
    LastfmSecret,
    LastfmLink,
    Librefm,
    ListenbrainzToken,
    ListenbrainzServer,
    MalojaUrl,
    MalojaKey,
    TealfmHandle,
    TealfmPassword,
    /// Whether a scrobbler is told of the tracks made favourites.
    ShareFavourites(crate::config::LovedTracks),
    /// Whether the plays of the service picked go to the scrobblers.
    ScrobbleService,
    Discord,
    /// What the Discord status is called after "Listening to".
    DiscordName,
    /// What Discord's member list shows of the status.
    DiscordDisplay,
    /// Whether the Discord status stays up while the track is paused.
    ShowPaused,
    /// Whether the Discord status says only that music plays.
    HideDetails,
    /// Whether the Discord status names the album.
    ShowAlbum,
    /// The small picture on the Discord status's cover.
    DiscordBadge,
    /// Whether a button under the Discord status opens the song.
    ServiceButton,
    /// Whether a button under the Discord status opens sonora-tui's page.
    AppButton,
    /// Whether a file's tags may go to public catalogues, to find the
    /// Discord status a cover.
    LocalArtwork,
    /// Where a server of the listener's own is, and who signs in to it.
    ServerAddress(crate::config::Server),
    ServerUser(crate::config::Server),
    /// Which of its server's libraries a Subsonic account reads.
    Library,
    LocalFolders,
}

/// How a row is changed: stepped with h and l, flipped, typed into,
/// grown a folder at a time, or acted on with Enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Cycle,
    Toggle,
    /// Enter opens a box for the text; a secret is drawn as dots.
    Text {
        secret: bool,
    },
    /// Enter adds a folder, x takes the last one out.
    Folders,
    /// Enter does the thing: links the account, or lists the libraries or
    /// the channels.
    Link,
}

impl Setting {
    pub const ALL: [Setting; 60] = [
        Setting::Service,
        Setting::Channel,
        Setting::Quality,
        Setting::Volume,
        Setting::Normalisation,
        Setting::Gapless,
        Setting::Equalizer,
        Setting::Limiter,
        Setting::Output,
        Setting::MatchRate,
        Setting::Autoplay,
        Setting::Explicit,
        Setting::Ai,
        Setting::SponsorBlock,
        Setting::Notifications,
        Setting::NerdFont,
        Setting::Theme,
        Setting::SystemAccent,
        Setting::LyricsFirst,
        Setting::Romanized,
        Setting::RomanizedFirst,
        Setting::Romanize(music::WritingSystem::Japanese),
        Setting::Romanize(music::WritingSystem::Chinese),
        Setting::Romanize(music::WritingSystem::Korean),
        Setting::Romanize(music::WritingSystem::Cyrillic),
        Setting::Romanize(music::WritingSystem::Greek),
        Setting::Romanize(music::WritingSystem::Arabic),
        Setting::Romanize(music::WritingSystem::Other),
        Setting::Proxy,
        Setting::SessionServer,
        Setting::LastfmKey,
        Setting::LastfmSecret,
        Setting::LastfmLink,
        Setting::ShareFavourites(crate::config::LovedTracks::Lastfm),
        Setting::Librefm,
        Setting::ShareFavourites(crate::config::LovedTracks::Librefm),
        Setting::ListenbrainzToken,
        Setting::ListenbrainzServer,
        Setting::ShareFavourites(crate::config::LovedTracks::Listenbrainz),
        Setting::MalojaUrl,
        Setting::MalojaKey,
        Setting::TealfmHandle,
        Setting::TealfmPassword,
        Setting::ScrobbleService,
        Setting::Discord,
        Setting::DiscordName,
        Setting::DiscordDisplay,
        Setting::ShowPaused,
        Setting::HideDetails,
        Setting::ShowAlbum,
        Setting::DiscordBadge,
        Setting::ServiceButton,
        Setting::AppButton,
        Setting::LocalArtwork,
        Setting::ServerAddress(crate::config::Server::Subsonic),
        Setting::ServerUser(crate::config::Server::Subsonic),
        Setting::Library,
        Setting::ServerAddress(crate::config::Server::Jellyfin),
        Setting::ServerUser(crate::config::Server::Jellyfin),
        Setting::LocalFolders,
    ];

    pub fn kind(&self) -> Kind {
        match self {
            Setting::Service
            | Setting::Quality
            | Setting::Volume
            | Setting::Equalizer
            | Setting::Output
            | Setting::Theme
            | Setting::DiscordName
            | Setting::DiscordDisplay
            | Setting::DiscordBadge
            | Setting::LyricsFirst => Kind::Cycle,
            Setting::Normalisation
            | Setting::Gapless
            | Setting::Limiter
            | Setting::MatchRate
            | Setting::Autoplay
            | Setting::Explicit
            | Setting::Ai
            | Setting::SponsorBlock
            | Setting::Notifications
            | Setting::NerdFont
            | Setting::SystemAccent
            | Setting::Romanized
            | Setting::RomanizedFirst
            | Setting::Romanize(_)
            | Setting::Librefm
            | Setting::ShareFavourites(_)
            | Setting::ScrobbleService
            | Setting::ShowPaused
            | Setting::HideDetails
            | Setting::ShowAlbum
            | Setting::ServiceButton
            | Setting::AppButton
            | Setting::LocalArtwork => Kind::Toggle,
            Setting::LastfmKey
            | Setting::ListenbrainzServer
            | Setting::MalojaUrl
            | Setting::TealfmHandle
            | Setting::Discord
            | Setting::Proxy
            | Setting::SessionServer
            | Setting::ServerAddress(_)
            | Setting::ServerUser(_) => Kind::Text { secret: false },
            Setting::LastfmSecret
            | Setting::ListenbrainzToken
            | Setting::MalojaKey
            | Setting::TealfmPassword => Kind::Text { secret: true },
            Setting::LocalFolders => Kind::Folders,
            Setting::LastfmLink | Setting::Library | Setting::Channel => Kind::Link,
        }
    }

    /// The heading a row sits under.
    pub fn group(&self) -> &'static str {
        match self {
            Setting::Service | Setting::Channel => "Streaming",
            Setting::Proxy | Setting::SessionServer => "Network",
            Setting::Quality
            | Setting::Volume
            | Setting::Normalisation
            | Setting::Gapless
            | Setting::Equalizer
            | Setting::Limiter
            | Setting::Output
            | Setting::MatchRate
            | Setting::Autoplay
            | Setting::Explicit
            | Setting::Ai
            | Setting::SponsorBlock
            | Setting::Notifications => "Playback",
            Setting::NerdFont | Setting::Theme | Setting::SystemAccent => "Appearance",
            Setting::LyricsFirst
            | Setting::Romanized
            | Setting::RomanizedFirst
            | Setting::Romanize(_) => "Lyrics",
            Setting::LastfmKey
            | Setting::LastfmSecret
            | Setting::LastfmLink
            | Setting::Librefm
            | Setting::ListenbrainzToken
            | Setting::ListenbrainzServer
            | Setting::MalojaUrl
            | Setting::MalojaKey
            | Setting::TealfmHandle
            | Setting::TealfmPassword
            | Setting::ShareFavourites(_)
            | Setting::ScrobbleService => "Scrobbling",
            Setting::Discord
            | Setting::DiscordName
            | Setting::DiscordDisplay
            | Setting::ShowPaused
            | Setting::HideDetails
            | Setting::ShowAlbum
            | Setting::DiscordBadge
            | Setting::ServiceButton
            | Setting::AppButton
            | Setting::LocalArtwork => "Discord",
            Setting::ServerAddress(server) | Setting::ServerUser(server) => server.name(),
            Setting::Library => crate::config::Server::Subsonic.name(),
            Setting::LocalFolders => "Local files",
        }
    }

    /// Whether changing this row touches a scrobbler's account, which is
    /// linked again when it does.
    pub fn is_scrobbling(&self) -> bool {
        self.scrobbler().is_some()
    }

    /// The scrobbling service a row is about, by its id in the `music`
    /// crate: the one a change to the row may link afresh.
    pub fn scrobbler(&self) -> Option<&'static str> {
        match self {
            Setting::LastfmKey | Setting::LastfmSecret | Setting::LastfmLink => Some("lastfm"),
            Setting::Librefm => Some("librefm"),
            Setting::ListenbrainzToken | Setting::ListenbrainzServer => Some("listenbrainz"),
            Setting::MalojaUrl | Setting::MalojaKey => Some("maloja"),
            Setting::TealfmHandle | Setting::TealfmPassword => Some("tealfm"),
            _ => None,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Setting::Service => "Service",
            Setting::Channel => "YouTube channel",
            Setting::Proxy => "Proxy",
            Setting::SessionServer => "Sessions server",
            Setting::Quality => "Audio quality",
            Setting::Volume => "Volume",
            Setting::Normalisation => "Normalise loudness",
            Setting::Gapless => "Gapless playback",
            Setting::Equalizer => "Equaliser",
            Setting::Limiter => "Limiter",
            Setting::Output => "Output",
            Setting::MatchRate => "Match sample rate",
            Setting::Autoplay => "Autoplay",
            Setting::Explicit => "Allow explicit content",
            Setting::Ai => "Allow AI-generated content",
            Setting::SponsorBlock => "Skip SponsorBlock sections",
            Setting::Notifications => "Notify on track change",
            Setting::NerdFont => "Nerd font icons",
            Setting::Theme => "Theme",
            Setting::SystemAccent => "System accent colour",
            Setting::LyricsFirst => "Lyrics first",
            Setting::Romanized => "Romanised lyrics",
            Setting::RomanizedFirst => "Romanisation first",
            Setting::Romanize(system) => match system {
                music::WritingSystem::Japanese => "Romanise Japanese",
                music::WritingSystem::Chinese => "Romanise Chinese",
                music::WritingSystem::Korean => "Romanise Korean",
                music::WritingSystem::Cyrillic => "Romanise Cyrillic",
                music::WritingSystem::Greek => "Romanise Greek",
                music::WritingSystem::Arabic => "Romanise Arabic",
                music::WritingSystem::Other => "Romanise other scripts",
            },
            Setting::LastfmKey => "Last.fm API key",
            Setting::LastfmSecret => "Last.fm API secret",
            Setting::LastfmLink => "Last.fm account",
            Setting::Librefm => "Libre.fm",
            Setting::ListenbrainzToken => "ListenBrainz token",
            Setting::ListenbrainzServer => "ListenBrainz server",
            Setting::MalojaUrl => "Maloja server",
            Setting::MalojaKey => "Maloja API key",
            Setting::TealfmHandle => "teal.fm handle",
            Setting::TealfmPassword => "teal.fm app password",
            Setting::ShareFavourites(service) => match service {
                crate::config::LovedTracks::Lastfm => "Favourites to Last.fm",
                crate::config::LovedTracks::Librefm => "Favourites to Libre.fm",
                crate::config::LovedTracks::Listenbrainz => "Favourites to ListenBrainz",
            },
            Setting::ScrobbleService => "Scrobble service plays",
            Setting::Discord => "Discord application id",
            Setting::DiscordName => "Status name",
            Setting::DiscordDisplay => "Member list",
            Setting::ShowPaused => "Show when paused",
            Setting::HideDetails => "Hide details",
            Setting::ShowAlbum => "Show album",
            Setting::DiscordBadge => "Badge",
            Setting::ServiceButton => "Listen on button",
            Setting::AppButton => "Get sonora-tui button",
            Setting::LocalArtwork => "Covers of local files",
            Setting::ServerAddress(server) => server.address_label(),
            Setting::ServerUser(server) => server.user_label(),
            Setting::Library => "Subsonic library",
            Setting::LocalFolders => "Music folders",
        }
    }

    /// What the setting does, in the words a person would use.
    /// Its keys are marked, for the keymap to fill in.
    fn explain(&self) -> &'static str {
        match self {
            Setting::Service => "{h} or {l} to pick one, {Enter} to switch to it and sign in. A guest of YouTube Music signs in to an account with {Enter}.",
            Setting::Channel => "{Enter} lists the channels and accounts of a YouTube Music sign-in, to switch.",
            Setting::Proxy => "As socks5h://host:port, or http://; empty is none. Used from the next start. Spotify's audio does not go through it. {Enter} to type it.",
            Setting::SessionServer => "A Sonora Sessions server of your own, as wss://sessions.example.com; empty is Sonora's. Used from the next Session started or joined ({U}). {Enter} to type it.",
            Setting::Quality => "What is asked for. The bar shows what arrived.",
            Setting::Volume => "Applied to the output, so full is untouched audio.",
            Setting::Normalisation => {
                "Bring every track to one level, from what the service measured."
            }
            Setting::Gapless => "Line the next track up behind this one, so the join has no gap.",
            Setting::Equalizer => "A preset, or off to leave the signal alone.",
            Setting::Limiter => "Turn peaks over full scale down instead of clipping them, while the equaliser is on.",
            Setting::Output => "{h} or {l} to pick one, {Enter} to play on it. A direct one is bit-perfect, with the volume full and the equaliser and loudness off.",
            Setting::MatchRate => "On a direct output, the device follows each track's sample rate, so nothing resamples it.",
            Setting::Autoplay => "Keep playing something similar when the queue runs out.",
            Setting::Explicit => "Off, tracks marked E will not play.",
            Setting::Ai => "Off, songs marked as made by AI leave the queue and radios; one you start still plays.",
            Setting::SponsorBlock => "On YouTube Music, jump over the sponsors, self-promotion and talk listeners marked. Each video is looked up on sponsor.ajay.app.",
            Setting::Notifications => "A desktop notification, with the cover, when a track starts.",
            Setting::NerdFont => "Needs a nerd font. Empty boxes mean you have none: turn it off.",
            Setting::Theme => "{h} or {l} to pick one; the colours change at once.",
            Setting::SystemAccent => "Take the accent colour set in your system, where it has one, over the theme's, and follow it as it changes.",
            Setting::LyricsFirst => "Timed by word, or with two singers told apart, whichever source has them; or the first source with synced ones. {h} or {l} to pick.",
            Setting::Romanized => "Under a line of the lyrics ({L}) in a writing system picked below, how it is read in Latin letters, worked out on this machine.",
            Setting::RomanizedFirst => "Make the romanisation the line, with the original under it.",
            Setting::Romanize(_) => "Romanise the lyrics written in it, while Romanised lyrics is on.",
            Setting::LastfmKey => "Not needed. One of your own, from last.fm/api/account/create, is used with its secret. {Enter} to type it.",
            Setting::LastfmSecret => "Its secret. {Enter} to type it; shown as dots.",
            Setting::LastfmLink => "{Enter} to approve the account in the browser, with no API key or with yours above. Linked, {Enter} switches it off and on; {x} forgets Last.fm, its key and the favourites row too.",
            Setting::Librefm => "On, the account is approved in the browser at the next link.",
            Setting::ListenbrainzToken => "The user token from listenbrainz.org/settings, or your own server's. {Enter} to type it.",
            Setting::ListenbrainzServer => "Your own server or multi-scrobbler; empty is listenbrainz.org. {Enter} to type it.",
            Setting::MalojaUrl => "Your Maloja server, with its scheme. {Enter} to type it.",
            Setting::MalojaKey => "Its API key. {Enter} to type it; shown as dots.",
            Setting::TealfmHandle => "Your Bluesky or other atproto handle, or its DID. {Enter} to type it.",
            Setting::TealfmPassword => "An app password from bsky.app/settings/app-passwords, not your own. {Enter} to type it; shown as dots.",
            Setting::ShareFavourites(_) => "A track you favourite here from now on is loved there too, and no longer once you take it out.",
            Setting::ScrobbleService => {
                "Off if the service scrobbles to Last.fm itself, so no listen counts twice."
            }
            Setting::Discord => "From discord.com/developers; empty turns the presence off. {Enter} to type it.",
            Setting::DiscordName => "After \"Listening to\": the application, the service, or what plays. {h} or {l} to pick one.",
            Setting::DiscordDisplay => "What friends see under your name in the member list: the status name, the artist or the title. {h} or {l} to pick one.",
            Setting::ShowPaused => "Keep the status on your Discord profile while the track is paused, its clock stopped.",
            Setting::HideDetails => "Say only that music is playing, without the title, artists, album or cover.",
            Setting::ShowAlbum => "Name the album on the line under the artists.",
            Setting::DiscordBadge => "The service's icon, the artist's picture or sonora-tui's. {h} or {l} to pick one.",
            Setting::ServiceButton => "A button that opens the song on its service, for your friends: you never see your own.",
            Setting::AppButton => "A button under the status that opens sonora-tui's page.",
            Setting::LocalArtwork => "Look a file up for its cover: the release its MusicBrainz tags name, else its artist and album on Deezer, iTunes and MusicBrainz.",
            Setting::ServerAddress(_) => "Used at the next sign-in. {Enter} to type it.",
            Setting::ServerUser(_) => "The password is asked on the sign-in screen. {Enter} to type it.",
            Setting::Library => "{Enter} lists them: tick several where the server reads them together, or pick one.",
            Setting::LocalFolders => "{Enter} adds a folder, {x} takes the last one out; the library is read again.",
        }
    }
}

/// What a text row holds now, as the box opens on it.
pub fn text_of(config: &crate::config::Config, setting: Setting) -> String {
    match setting {
        _ if setting.is_scrobbling() => scrobble_text_of(&config.scrobble, setting),
        Setting::Discord => config.discord.application_id.clone(),
        Setting::Proxy => config.network.proxy.clone(),
        Setting::SessionServer => config.sessions.server.clone(),
        Setting::ServerAddress(server) => config.server(server).server.clone(),
        Setting::ServerUser(server) => config.server(server).username.clone(),
        // A folder row opens on an empty box: the text is a new folder.
        _ => String::new(),
    }
}

fn scrobble_text_of(scrobble: &crate::config::ScrobbleConfig, setting: Setting) -> String {
    let lastfm = scrobble.lastfm.as_ref();
    let maloja = scrobble.maloja.as_ref();
    let tealfm = scrobble.tealfm.as_ref();
    let text = match setting {
        Setting::LastfmKey => lastfm.map(|k| &k.key),
        Setting::LastfmSecret => lastfm.map(|k| &k.secret),
        Setting::ListenbrainzToken => scrobble.listenbrainz.as_ref(),
        Setting::ListenbrainzServer => scrobble.listenbrainz_server.as_ref(),
        Setting::MalojaUrl => maloja.map(|m| &m.url),
        Setting::MalojaKey => maloja.map(|m| &m.key),
        Setting::TealfmHandle => tealfm.map(|t| &t.handle),
        Setting::TealfmPassword => tealfm.map(|t| &t.password),
        _ => None,
    };
    text.cloned().unwrap_or_default()
}

/// Why what was typed cannot go into the row, in words for the corner: an
/// address that is not one (see `NetworkConfig::proxy`), or a path that is
/// no music folder.
pub fn check_text(setting: Setting, text: &str) -> Result<(), String> {
    let unread = !text.trim().is_empty() && crate::listening::server::socket(text).is_none();
    if setting == Setting::SessionServer && unread {
        return Err("That does not read as a server address".to_owned());
    }
    if setting == Setting::LocalFolders {
        return crate::config::check_folder(text.trim());
    }
    if setting != Setting::Proxy {
        return Ok(());
    }
    let typed = crate::config::NetworkConfig {
        proxy: text.into(),
        ..Default::default()
    };
    typed
        .proxy()
        .map(drop)
        .map_err(|refusal| refusal.to_string())
}

/// Write what was typed into the row.
pub fn set_text(config: &mut crate::config::Config, setting: Setting, text: &str) {
    let text = text.trim();
    match setting {
        _ if setting.is_scrobbling() => {
            let before = config.scrobble.clone();
            set_scrobble_text(&mut config.scrobble, setting, text);
            let relinked = setting.scrobbler().filter(|_| config.scrobble != before);
            if let Some(id) = relinked {
                config.scrobble.keep_favourites_from(id);
            }
        }
        Setting::Discord => config.discord.application_id = text.to_owned(),
        Setting::Proxy => config.network.proxy = text.to_owned(),
        Setting::SessionServer => config.sessions.server = text.to_owned(),
        Setting::ServerAddress(server) => {
            let named = config.server_mut(server);
            named.server_emptied |= overwrite(&mut named.server, text);
        }
        Setting::ServerUser(server) => {
            let named = config.server_mut(server);
            named.username_emptied |= overwrite(&mut named.username, text);
        }
        Setting::LocalFolders if !text.is_empty() => config.local.folders.push(text.to_owned()),
        _ => {}
    }
}

/// Writes `text` in place of what `held` holds, and says whether that took
/// something out and put nothing in.
fn overwrite(held: &mut String, text: &str) -> bool {
    let emptied = text.is_empty() && !held.is_empty();
    *held = text.to_owned();
    emptied
}

/// A pair that is empty on both sides -- Maloja's server and key,
/// teal.fm's handle and app password -- is no service at all, and is
/// written as none; so is an empty ListenBrainz token or server. Last.fm's
/// key and secret, emptied, are none as well, but named with neither it is
/// linked without, and a box confirmed empty leaves it so.
fn set_scrobble_text(scrobble: &mut crate::config::ScrobbleConfig, setting: Setting, text: &str) {
    let typed = (!text.is_empty()).then(|| text.to_owned());
    match setting {
        Setting::LastfmKey | Setting::LastfmSecret => {
            let first = setting == Setting::LastfmKey;
            let keyless = scrobble.lastfm == Some(Default::default());
            scrobble.lastfm = set_pair(
                scrobble.lastfm.take(),
                |k| (&mut k.key, &mut k.secret),
                first,
                text,
            )
            .or_else(|| keyless.then(Default::default));
        }
        Setting::MalojaUrl | Setting::MalojaKey => {
            let first = setting == Setting::MalojaUrl;
            scrobble.maloja = set_pair(
                scrobble.maloja.take(),
                |m| (&mut m.url, &mut m.key),
                first,
                text,
            );
        }
        Setting::TealfmHandle | Setting::TealfmPassword => {
            let first = setting == Setting::TealfmHandle;
            scrobble.tealfm = set_pair(
                scrobble.tealfm.take(),
                |t| (&mut t.handle, &mut t.password),
                first,
                text,
            );
        }
        Setting::ListenbrainzToken => scrobble.listenbrainz = typed,
        Setting::ListenbrainzServer => scrobble.listenbrainz_server = typed,
        _ => {}
    }
}

/// Writes `text` to the first of the pair `fields` picks out, or to the
/// second, and keeps the pair only while one of the two is set.
fn set_pair<T: Default>(
    pair: Option<T>,
    fields: fn(&mut T) -> (&mut String, &mut String),
    first: bool,
    text: &str,
) -> Option<T> {
    let mut pair = pair.unwrap_or_default();
    let (a, b) = fields(&mut pair);
    *(if first { &mut *a } else { &mut *b }) = text.to_owned();
    let set = !a.is_empty() || !b.is_empty();
    set.then_some(pair)
}

/// `x` on the folders row.
pub fn remove_last_folder(config: &mut crate::config::Config) -> Option<String> {
    config.local.folders.pop()
}

/// A text row being typed into.
#[derive(Debug, Clone)]
pub struct Edit {
    pub setting: Setting,
    pub typed: String,
}

/// The box a text row opens: its label, what is typed, and the keys.
pub fn render_edit(frame: &mut Frame, area: Rect, palette: &Palette, edit: &Edit) {
    use super::playlistedit::{inside, typing_end};
    use ratatui::style::{Modifier, Style};
    use ratatui::widgets::{Block, BorderType, Borders, Clear};
    const WIDTH: u16 = 62;
    let secret = matches!(edit.setting.kind(), Kind::Text { secret: true });
    let shown = match secret {
        true => "\u{2022}".repeat(edit.typed.chars().count()),
        false => edit.typed.clone(),
    };
    // The cursor after it takes a column.
    let shown = typing_end(&shown, inside(area, WIDTH).saturating_sub(1));
    let lines = vec![
        Line::from(edit.setting.label()),
        Line::from(""),
        Line::from(vec![
            Span::styled(shown, Style::default().add_modifier(Modifier::BOLD)),
            Span::styled("_", palette.subtitle()),
        ]),
        Line::from(""),
        Line::styled(
            "Enter to save, Esc to leave it as it was.",
            palette.subtitle(),
        ),
    ];
    let modal = super::layout::centred(area, WIDTH, lines.len() as u16 + 2);
    if modal.width < 4 || modal.height < 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(palette.rule())
                .padding(ratatui::widgets::Padding::horizontal(1))
                .title(" Setting ")
                .title_style(palette.page_heading()),
        ),
        modal,
    );
}

/// The qualities in the order the view steps through them, best first.
///
/// TIDAL's own order, and the one that matters: a user moving down this
/// list is giving something up, and it should read that way.
pub const QUALITIES: [Quality; 4] = [
    Quality::HiResLossless,
    Quality::Lossless,
    Quality::High,
    Quality::Low,
];

/// How each quality reads to someone who is not reading the API docs.
pub fn describe(q: Quality) -> &'static str {
    match q {
        Quality::HiResLossless => "Max — FLAC up to 24-bit",
        Quality::Lossless => "High — FLAC, CD quality",
        Quality::High => "Low — AAC 320k",
        Quality::Low => "Lowest — AAC 96k",
    }
}

#[derive(Debug, Default)]
pub struct SettingsState {
    pub selected: usize,
    /// The service picked on its row and waiting for Enter: switching signs
    /// the account in again, which is not something to do at every step
    /// through the list. The config names the one in use until then, and
    /// the pick is forgotten once the row is left.
    pub service: Option<crate::config::ProviderKind>,
    /// The output picked on its row, the same way: a device opened at every
    /// step would be taken from the other apps.
    pub output: Option<String>,
    /// The first row drawn. Set while drawing, since only the renderer
    /// knows how many rows the pane holds, and kept between frames so the
    /// window only moves when the selection leaves it: computed afresh each
    /// frame, `k` from the bottom scrolled the list on every press with the
    /// selection pinned to the last line.
    pub first: std::cell::Cell<usize>,
}

impl SettingsState {
    pub fn next(&mut self) {
        self.step(true);
    }

    pub fn previous(&mut self) {
        self.step(false);
    }

    fn step(&mut self, down: bool) {
        let from = self.selected;
        super::cursor::step(&mut self.selected, down, 1, Setting::ALL.len());
        if self.selected != from {
            self.forget_picks();
        }
    }

    /// The Service and Output rows back on what is in use.
    pub fn forget_picks(&mut self) {
        self.service = None;
        self.output = None;
    }

    pub fn current(&self) -> Setting {
        Setting::ALL
            .get(self.selected)
            .copied()
            .unwrap_or(Setting::Quality)
    }
}

/// Step the current setting's value along by one, and say what it became.
///
/// Wrapping rather than stopping at the ends: there are four qualities and
/// a list that stops needs two keys to walk, which is more chrome than the
/// setting is worth.
pub fn cycle(config: &mut crate::config::Config, setting: Setting, forward: bool) {
    match setting {
        Setting::Quality => {
            let current = config.audio.quality();
            let at = QUALITIES.iter().position(|q| *q == current).unwrap_or(0);
            let n = QUALITIES.len();
            let next = if forward { at + 1 } else { at + n - 1 };
            config.audio.set_quality(QUALITIES[next % n]);
        }
        // A step rather than a wrap: turning the volume up past full and
        // round to silence is not what anyone means by the key.
        Setting::Volume => {
            let step = if forward { VOLUME_STEP } else { -VOLUME_STEP };
            config.audio.volume = (config.audio.volume + step).clamp(0.0, 1.0);
        }
        // Toggles: either direction flips them, since there are two states
        // and a key that only turned one on would be half a key.
        Setting::Normalisation => config.audio.normalisation = !config.audio.normalisation,
        Setting::Gapless => config.audio.gapless = !config.audio.gapless,
        Setting::Equalizer => {
            let at = EQUALIZERS
                .iter()
                .position(|id| *id == config.audio.equalizer)
                .unwrap_or(0);
            let n = EQUALIZERS.len();
            let next = if forward { at + 1 } else { at + n - 1 };
            config.audio.equalizer = EQUALIZERS[next % n].to_string();
        }
        // The service and the output are stepped by the app, which holds
        // what is picked until Enter, and the scrobble row by the app, which
        // knows the service signed in to; the libraries and the channel are
        // picked from the list Enter opens.
        Setting::Service
        | Setting::Output
        | Setting::Library
        | Setting::Channel
        | Setting::ScrobbleService => {}
        Setting::MatchRate => config.audio.match_rate = !config.audio.match_rate,
        Setting::Limiter => config.audio.limiter = !config.audio.limiter,
        Setting::Autoplay => config.playback.autoplay = !config.playback.autoplay,
        Setting::Explicit => config.playback.explicit = !config.playback.explicit,
        Setting::Ai => config.playback.ai = !config.playback.ai,
        Setting::SponsorBlock => config.playback.sponsorblock = !config.playback.sponsorblock,
        Setting::Notifications => config.ui.notifications = !config.ui.notifications,
        Setting::NerdFont => {
            config.ui.nerd_font = !config.ui.nerd_font;
            // Applied at once rather than at the next start: the icons are
            // on screen while the setting is being changed, and seeing
            // whether the font has them is the whole point of the row.
            super::icons::set_nerd_font(config.ui.nerd_font);
        }
        Setting::Theme => {
            let themes = super::theme::THEMES;
            let at = themes
                .iter()
                .position(|t| *t == config.ui.theme)
                .unwrap_or(0);
            let n = themes.len();
            let next = if forward { at + 1 } else { at + n - 1 };
            config.ui.theme = themes[next % n].to_string();
        }
        Setting::SystemAccent => config.ui.system_accent = !config.ui.system_accent,
        Setting::LyricsFirst => {
            let all = &crate::config::LyricsFirst::ALL;
            config.lyrics.prefer = step(all, config.lyrics.prefer, forward);
        }
        Setting::Romanized => config.lyrics.romanized = !config.lyrics.romanized,
        Setting::RomanizedFirst => config.lyrics.romanized_first = !config.lyrics.romanized_first,
        Setting::Romanize(system) => {
            let on = config.lyrics.romanization.contains(system);
            config.lyrics.romanization.set(system, !on);
        }
        Setting::Librefm => {
            config.scrobble.librefm = !config.scrobble.librefm;
            config.scrobble.keep_favourites_from("librefm");
        }
        Setting::ShareFavourites(service) => {
            let shared = &mut config.scrobble.favourites;
            if !shared.remove(&service) {
                shared.insert(service);
            }
        }
        Setting::LocalArtwork => config.discord.local_artwork = !config.discord.local_artwork,
        Setting::ShowPaused => config.discord.show_paused = !config.discord.show_paused,
        Setting::HideDetails => config.discord.hide_details = !config.discord.hide_details,
        Setting::ShowAlbum => config.discord.show_album = !config.discord.show_album,
        Setting::ServiceButton => config.discord.service_button = !config.discord.service_button,
        Setting::AppButton => config.discord.app_button = !config.discord.app_button,
        Setting::DiscordBadge => {
            let all = &crate::config::DiscordBadge::ALL;
            config.discord.badge = step(all, config.discord.badge, forward);
        }
        Setting::DiscordName => {
            let all = &crate::config::DiscordName::ALL;
            config.discord.name = step(all, config.discord.name, forward);
        }
        Setting::DiscordDisplay => {
            let all = &crate::config::DiscordDisplay::ALL;
            config.discord.display = step(all, config.discord.display, forward);
        }
        // Typed into, grown, or acted on: h and l do nothing here.
        Setting::LastfmKey
        | Setting::LastfmSecret
        | Setting::LastfmLink
        | Setting::ListenbrainzToken
        | Setting::ListenbrainzServer
        | Setting::MalojaUrl
        | Setting::MalojaKey
        | Setting::TealfmHandle
        | Setting::TealfmPassword
        | Setting::Discord
        | Setting::Proxy
        | Setting::SessionServer
        | Setting::ServerAddress(_)
        | Setting::ServerUser(_)
        | Setting::LocalFolders => {}
    }
}

/// `service`, the one signed in to, into or out of the services whose
/// plays stay out of the scrobblers: the one playing, as Sonora switches
/// the active provider, not the one the Service row has picked. A file
/// always goes: there is nothing to switch.
pub fn switch_scrobbled(
    config: &mut crate::config::Config,
    service: Option<crate::config::ProviderKind>,
) {
    let skipped = &mut config.scrobble.skip_providers;
    match service {
        Some(crate::config::ProviderKind::Local) | None => {}
        Some(kind) => {
            if !skipped.remove(&kind) {
                skipped.insert(kind);
            }
        }
    }
}

/// How the scrobble row reads: whether the plays of `service`, the one
/// signed in to, go, named after it.
fn scrobbled_value(
    config: &crate::config::Config,
    service: Option<crate::config::ProviderKind>,
) -> String {
    match service {
        None => "not signed in".to_string(),
        Some(crate::config::ProviderKind::Local) => "Always for local files".to_string(),
        Some(kind) => {
            let on = !config.scrobble.skip_providers.contains(&kind);
            format!("{} for {}", on_off(on), kind.label())
        }
    }
}

/// The equaliser's choices, in the order the row steps through them:
/// off, then every preset sonora's equaliser knows, by the id the config
/// file takes.
const EQUALIZERS: [&str; 13] = [
    "off",
    "flat",
    "bass-boost",
    "bass-reducer",
    "treble-boost",
    "vocal",
    "rock",
    "pop",
    "jazz",
    "classical",
    "electronic",
    "acoustic",
    "loudness",
];

/// The preset the config names, or none for `off` and anything misspelt.
pub fn equalizer_preset(config: &crate::config::Config) -> Option<music::equalizer::Preset> {
    music::equalizer::Preset::ALL
        .into_iter()
        .find(|p| p.id() == config.audio.equalizer)
}

/// How the equaliser row reads: the preset's id, or Off.
fn equalizer_value(config: &crate::config::Config) -> String {
    match equalizer_preset(config) {
        Some(preset) => preset.id().to_string(),
        None => "Off".to_string(),
    }
}

/// A toggle's value column.
fn on_off(on: bool) -> String {
    if on { "On" } else { "Off" }.to_string()
}

/// How much one press moves the volume. A twentieth: ten steps end to end
/// is a lot of pressing, and a hundred is a key that does nothing.
const VOLUME_STEP: f32 = 0.05;

/// The value column, as drawn.
/// A secret's value: whether there is one, never what it is.
fn set_or_not(text: &str) -> String {
    match text.is_empty() {
        true => "not set".to_string(),
        false => "set".to_string(),
    }
}

/// What the rows show that the config does not hold: each scrobbler
/// linked now, as (service id, label, whether it is on), why each that
/// refuses the listens does, as (service id, reason), the outputs the
/// system offers, and the service signed in to.
#[derive(Debug, Default, Clone, Copy)]
pub struct Live<'a> {
    pub linked: &'a [(String, String, bool)],
    pub refusing: &'a [(&'a str, &'a str)],
    pub outputs: &'a [Output],
    pub libraries: Option<&'a Libraries>,
    pub channels: &'a [music::Identity],
    pub service: Option<crate::config::ProviderKind>,
}

impl Live<'_> {
    /// What the row of `setting` shows: read off the app where the config
    /// alone does not say it.
    fn value_of(&self, config: &crate::config::Config, setting: Setting) -> String {
        match setting {
            Setting::Output => output_label(&config.audio.output, self.outputs),
            Setting::Library => library_label(self.libraries),
            Setting::Channel => channel_label(self.channels),
            Setting::ScrobbleService => scrobbled_value(config, self.service),
            _ => value_of(config, setting, self.linked),
        }
    }

    /// Why the scrobbler of `setting` refuses the listens, on the first of
    /// its rows alone.
    fn refusal(&self, setting: Setting) -> Option<&str> {
        let id = setting.scrobbler()?;
        let first = Setting::ALL.iter().find(|s| s.scrobbler() == Some(id));
        let (_, why) = self.refusing.iter().find(|(service, _)| *service == id)?;
        (first == Some(&setting)).then_some(why)
    }
}

/// The libraries of the server signed in to, for the Library row: those
/// it offers, whether it reads several together, and those the account
/// reads, none being the whole server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Libraries {
    pub offered: Vec<music::Library>,
    pub several: bool,
    pub in_use: Vec<music::Library>,
}

impl Libraries {
    /// Those the account reads: a server that reads one library at a
    /// time reads the first one kept.
    pub fn read(&self) -> &[music::Library] {
        match self.several {
            true => &self.in_use,
            false => &self.in_use[..self.in_use.len().min(1)],
        }
    }
}

/// A library by its name, or its number when the server gives it none.
pub fn library_name(library: &music::Library) -> String {
    library
        .name
        .clone()
        .unwrap_or_else(|| format!("Library {}", library.id))
}

/// How the Library row reads: every library the account reads, as Sonora
/// can keep several, by the name the server gives it now as the list does.
pub fn library_label(libraries: Option<&Libraries>) -> String {
    let Some(libraries) = libraries else {
        return "not on this service".into();
    };
    let now = |l: &music::Library| {
        let offered = libraries.offered.iter().find(|o| o.id == l.id);
        library_name(offered.unwrap_or(l))
    };
    match libraries.read() {
        [] => "All libraries".into(),
        read => read.iter().map(now).collect::<Vec<_>>().join(", "),
    }
}

/// How the YouTube channel row reads: the one in use, by name.
fn channel_label(channels: &[music::Identity]) -> String {
    let used = channels.iter().find(|c| c.active);
    used.map_or_else(|| "none to pick from".into(), super::channelpick::named)
}

/// An output the Output row can pick: its id, as the config keeps it,
/// and how the row reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub id: String,
    pub label: String,
}

/// The outputs as the system lists them, a direct one marked as such: it
/// is the same device, played on bit-perfect and taken from other apps.
pub fn listed(devices: Vec<music::output::DeviceOption>) -> Vec<Output> {
    devices
        .into_iter()
        .map(|device| Output {
            label: match device.direct {
                true => format!("{} \u{b7} direct", device.name),
                false => device.name,
            },
            id: device.id,
        })
        .collect()
}

/// The choice after (or before) `current` in `all`, round at either end;
/// one no longer offered steps from the first.
fn step<T: Copy + PartialEq>(all: &[T], current: T, forward: bool) -> T {
    let at = all.iter().position(|c| *c == current).unwrap_or(0);
    let n = all.len();
    let next = if forward { at + 1 } else { at + n - 1 };
    all[next % n]
}

/// The service after (or before) `current`.
pub fn step_service(
    current: crate::config::ProviderKind,
    forward: bool,
) -> crate::config::ProviderKind {
    step(&crate::config::ProviderKind::ALL, current, forward)
}

/// The output after (or before) `current`, with the system's default,
/// empty, ahead of the listed ones. One no longer listed steps from the
/// default.
pub fn step_output(outputs: &[Output], current: &str, forward: bool) -> String {
    let ids: Vec<&str> = std::iter::once("")
        .chain(outputs.iter().map(|o| o.id.as_str()))
        .collect();
    let at = ids.iter().position(|id| *id == current).unwrap_or(0);
    let n = ids.len();
    let next = if forward { at + 1 } else { at + n - 1 };
    ids[next % n].to_owned()
}

/// How the Output row names `id`: the system's default, a listed output,
/// or one that is saved but not connected now.
pub fn output_label(id: &str, outputs: &[Output]) -> String {
    if id.is_empty() {
        return "System default".to_owned();
    }
    outputs
        .iter()
        .find(|o| o.id == id)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| format!("{id} (not connected)"))
}

/// `linked` is each scrobbler linked right now, as (service id, label,
/// whether it is on).
fn value_of(
    config: &crate::config::Config,
    setting: Setting,
    linked: &[(String, String, bool)],
) -> String {
    let linked_as = |id: &str| {
        linked
            .iter()
            .find(|(service, _, _)| service == id)
            .map(|(_, label, on)| match on {
                true => format!("linked as {label}"),
                false => format!("linked as {label}, off"),
            })
    };
    match setting {
        Setting::Theme => match config.ui.theme.is_empty() {
            true => "default".to_string(),
            false => config.ui.theme.clone(),
        },
        Setting::LastfmSecret
        | Setting::ListenbrainzToken
        | Setting::MalojaKey
        | Setting::TealfmPassword => set_or_not(&text_of(config, setting)),
        Setting::ListenbrainzServer => match text_of(config, setting) {
            server if server.is_empty() => "listenbrainz.org".to_string(),
            server => server,
        },
        Setting::LastfmLink => match crate::scrobble::secret_for(&config.scrobble, "lastfm") {
            // Half a pair of the listener's own links nothing.
            None if config.scrobble.lastfm.is_some() => {
                "set both the key and the secret, or neither".to_string()
            }
            _ => linked_as("lastfm").unwrap_or_else(|| "not linked".to_string()),
        },
        Setting::Librefm => match (config.scrobble.librefm, linked_as("librefm")) {
            (false, _) => "Off".to_string(),
            (true, Some(as_who)) => format!("On, {as_who}"),
            (true, None) => "On, not linked".to_string(),
        },
        Setting::LastfmKey
        | Setting::MalojaUrl
        | Setting::TealfmHandle
        | Setting::Discord
        | Setting::ServerAddress(_)
        | Setting::ServerUser(_) => {
            let text = text_of(config, setting);
            match text.is_empty() {
                true => "not set".to_string(),
                false => text,
            }
        }
        Setting::SessionServer => match config.sessions.server.trim() {
            "" => "Sonora's".to_string(),
            address => address.to_string(),
        },
        Setting::Proxy => match config.network.proxy_shown() {
            address if address.is_empty() => "none".to_string(),
            address => address,
        },
        Setting::LocalFolders => match config.local.folders.len() {
            0 => "none".to_string(),
            _ => config.local.folders.join(", "),
        },
        Setting::Service => config.provider.kind.label().to_string(),
        Setting::Quality => describe(config.audio.quality()).to_string(),
        Setting::Volume => volume_bar(config.audio.volume),
        Setting::Normalisation => on_off(config.audio.normalisation),
        Setting::Gapless => on_off(config.audio.gapless),
        Setting::Equalizer => equalizer_value(config),
        Setting::Limiter => on_off(config.audio.limiter),
        Setting::Output => output_label(&config.audio.output, &[]),
        Setting::Library => library_label(None),
        Setting::Channel => channel_label(&[]),
        Setting::MatchRate => on_off(config.audio.match_rate),
        Setting::Autoplay => on_off(config.playback.autoplay),
        Setting::Explicit => on_off(config.playback.explicit),
        Setting::Ai => on_off(config.playback.ai),
        Setting::SponsorBlock => on_off(config.playback.sponsorblock),
        Setting::Notifications => on_off(config.ui.notifications),
        Setting::SystemAccent => on_off(config.ui.system_accent),
        Setting::LyricsFirst => config.lyrics.prefer.label().to_string(),
        Setting::Romanized => on_off(config.lyrics.romanized),
        Setting::RomanizedFirst => on_off(config.lyrics.romanized_first),
        Setting::Romanize(system) => on_off(config.lyrics.romanization.contains(system)),
        Setting::LocalArtwork => on_off(config.discord.local_artwork),
        Setting::ShowPaused => on_off(config.discord.show_paused),
        Setting::HideDetails => on_off(config.discord.hide_details),
        Setting::ShowAlbum => on_off(config.discord.show_album),
        Setting::ServiceButton => on_off(config.discord.service_button),
        Setting::AppButton => on_off(config.discord.app_button),
        Setting::DiscordName => config.discord.name.label().to_string(),
        Setting::DiscordDisplay => config.discord.display.label().to_string(),
        Setting::DiscordBadge => config.discord.badge.label().to_string(),
        Setting::ShareFavourites(service) => {
            let account = linked.iter().find(|(id, _, _)| id == service.id());
            match (config.scrobble.favourites.contains(&service), account) {
                (false, _) => "Off".to_string(),
                (true, Some((_, _, true))) => "On".to_string(),
                (true, Some((_, _, false))) => "On, account off".to_string(),
                (true, None) => "On, not linked".to_string(),
            }
        }
        Setting::ScrobbleService => scrobbled_value(config, None),
        // Drawn with the icons themselves: a terminal cannot be asked what
        // font it has, so the row shows the glyphs and lets the user see.
        // The trailing space lets kitty draw the last one full size.
        Setting::NerdFont => {
            if config.ui.nerd_font {
                format!(
                    "On   {} {} {} ",
                    super::icons::music(),
                    super::icons::albums(),
                    super::icons::favourite()
                )
            } else {
                "Off".to_string()
            }
        }
    }
}

/// The volume as a bar and a percentage.
///
/// A number alone says what it is; the bar says where it sits between the
/// ends, which is what the key is moving.
fn volume_bar(v: f32) -> String {
    const CELLS: usize = 10;
    let v = v.clamp(0.0, 1.0);
    let full = (v * CELLS as f32).round() as usize;
    format!(
        "{}{}  {:>3}%",
        "█".repeat(full),
        "░".repeat(CELLS - full),
        (v * 100.0).round() as u32
    )
}

/// Width of the label column, so the values line up in one column.
///
/// Measured from the labels rather than written down: a fixed width was one
/// short of the longest label, so two rows had their value pressed against
/// the text with no gap at all. Adding a setting cannot break the alignment
/// now.
fn label_width() -> usize {
    const GAP: usize = 2;
    Setting::ALL
        .iter()
        .map(|s| s.label().chars().count())
        .max()
        .unwrap_or(0)
        + GAP
}

/// The first row drawn on a pane `fits` lines tall, with `selected`
/// picked and `first` drawn first last time, each row taking its `lines`.
fn first_shown(selected: usize, first: usize, fits: usize, lines: &[usize]) -> usize {
    let last = Setting::ALL.len() - 1;
    let height_of = |from: usize, to: usize| -> usize {
        // One line more wherever a heading comes.
        let headings = Setting::ALL[from..=to]
            .windows(2)
            .filter(|w| w[0].group() != w[1].group())
            .count()
            + 1;
        lines[from..=to].iter().sum::<usize>() + headings
    };
    // The window moves only when the selection leaves it: up to the
    // selection, or down just far enough that the selected row is whole.
    // And back up when the pane has grown, rather than leave the bottom of
    // the list hanging over blank lines.
    let selected = selected.min(last);
    let mut first = first.min(selected);
    while first < selected && height_of(first, selected) > fits {
        first += 1;
    }
    while first > 0 && height_of(first - 1, last) <= fits {
        first -= 1;
    }
    first
}

/// The columns what is said of a row needs to go under its value. With
/// fewer it starts at the margin, rather than run down a narrow column.
const PROSE: u16 = 60;

/// What is said under the row of `setting`: what it does, or why what it
/// holds was refused.
fn said_under(
    setting: Setting,
    keymap: &super::keymap::Keymap,
    live: &Live,
    palette: &Palette,
) -> Paragraph<'static> {
    match live.refusal(setting) {
        Some(why) => wrapped(why, palette.accent_text()),
        None => wrapped(&keymap.fill(setting.explain()), palette.subtitle()),
    }
}

/// `text` over as many lines as it needs, up to 240 columns of it: a refusal
/// can be the whole page that a proxy before the server answers with.
fn wrapped(text: &str, style: ratatui::style::Style) -> Paragraph<'static> {
    let text = super::carousel::truncate(text, 240);
    let wrap = ratatui::widgets::Wrap { trim: true };
    Paragraph::new(Line::styled(text, style)).wrap(wrap)
}

/// What the row of `setting` shows. A service or an output picked and not
/// switched to comes with the key that does it, as the one in use is still
/// on.
fn value_shown(
    config: &crate::config::Config,
    state: &SettingsState,
    keymap: &super::keymap::Keymap,
    live: &Live,
    setting: Setting,
) -> String {
    let output = state.output.as_deref();
    let picked = match setting {
        Setting::Service => state.service.map(|kind| kind.label().to_owned()),
        Setting::Output => output.map(|id| output_label(id, live.outputs)),
        _ => None,
    };
    match picked {
        Some(picked) => picked + &keymap.fill("  ({Enter} to switch)"),
        None => live.value_of(config, setting),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    keymap: &super::keymap::Keymap,
    config: &crate::config::Config,
    state: &SettingsState,
    focused: bool,
    live: Live,
) {
    if area.is_empty() {
        return;
    }

    frame.render_widget(
        Paragraph::new(Line::styled("Settings", palette.page_heading())),
        Rect { height: 1, ..area },
    );

    // The bar's column is reserved like everywhere else: the rows overhang
    // most panes, and the page gave no sign.
    let area = super::scrollbar::reserve(area);
    let mut y = area.y + 2;
    let bottom = area.y + area.height;
    let from = |x: u16| Rect {
        x: area.x + x.min(area.width),
        width: area.width.saturating_sub(x),
        ..area
    };
    let margin = from(2);
    let values = from(2 + label_width() as u16);
    let prose = match values.width >= PROSE {
        true => values,
        false => margin,
    };
    // What each row holds, what is said under it, and the lines of each.
    let rows = Setting::ALL.map(|setting| {
        let value = value_shown(config, state, keymap, &live, setting);
        let value = wrapped(&value, palette.accent_text());
        let said = said_under(setting, keymap, &live, palette);
        let tall = value.line_count(values.width).max(1);
        let under = said.line_count(prose.width);
        (value, tall, said, under)
    });
    let keys = [
        "{h} {l}  change",
        "{Enter}  type or do",
        "{x}  drop a folder",
        "saved to config.toml",
    ];
    let keys = keys.map(|text| vec![Span::raw(keymap.fill(text))]);
    let mut footer = super::layout::wrapped(keys.into(), 3, margin.width);
    footer.push(Line::raw(crate::release::NAME_AND_VERSION));
    // And a blank line after each. The last brings the footer: the keys reach
    // no further, so a pane that left it out there would never show it.
    let mut lines = (rows.each_ref()).map(|(_, tall, _, under)| tall + under + 1);
    lines[Setting::ALL.len() - 1] += footer.len();
    // On a pane too short for them all, the list is scrolled just far enough
    // that the selected row is drawn: a setting the keys can reach but the
    // screen cannot show is a setting nobody can read while changing it.
    let fits = area.height.saturating_sub(2) as usize;
    let first = first_shown(state.selected, state.first.get(), fits, &lines);
    state.first.set(first);
    let mut group: Option<&str> = None;
    let mut shown = 0;
    for (i, setting) in Setting::ALL.iter().enumerate().skip(first) {
        if y >= bottom {
            break;
        }
        shown += 1;
        // A heading where the group changes, so twenty-five rows read as
        // seven short lists.
        if group != Some(setting.group()) {
            group = Some(setting.group());
            frame.render_widget(
                Paragraph::new(Line::styled(
                    format!("  {}", setting.group()),
                    palette.section_heading(),
                )),
                Rect {
                    x: area.x,
                    y,
                    width: area.width,
                    height: 1,
                },
            );
            y += 1;
            if y >= bottom {
                break;
            }
        }
        let (value, tall, said, under) = &rows[i];
        let within = |part: Rect, y: u16, lines: usize| {
            let height = lines as u16;
            Rect { y, height, ..part }.intersection(area)
        };
        let selected = focused && i == state.selected;
        // The same grey band a selected row gets everywhere else, so a
        // selection here reads as the selections do in the rest of the app.
        if selected {
            frame.render_widget(
                ratatui::widgets::Block::default()
                    .style(ratatui::style::Style::default().bg(palette.selection)),
                within(area, y, *tall),
            );
        }
        let label = Paragraph::new(Line::styled(setting.label(), palette.title()));
        frame.render_widget(label, within(margin, y, 1));
        frame.render_widget(value, within(values, y, *tall));
        y += *tall as u16;
        frame.render_widget(said, within(prose, y, *under));
        y += *under as u16 + 1;
    }

    super::scrollbar::render(
        frame,
        Rect {
            y: area.y + 2,
            height: area.height.saturating_sub(2),
            ..area
        },
        palette,
        Setting::ALL.len(),
        first,
        shown,
    );

    let height = bottom.saturating_sub(y);
    frame.render_widget(
        Paragraph::new(footer).style(palette.subtitle()),
        Rect {
            y,
            height,
            ..margin
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pane that holds the whole page at 120 columns: three lines a row,
    /// and what wraps, the headings and the footer come to less than a
    /// fourth. Measured from the rows, so that adding one cannot break a
    /// test.
    fn tall() -> u16 {
        (Setting::ALL.len() * 4) as u16
    }

    #[test]
    fn the_settings_window_follows_the_selection_and_shows_all_it_can() {
        let n = Setting::ALL.len();
        // Three lines a row, and two of footer with the last.
        let mut lines = vec![3; n];
        lines[n - 1] += 2;
        let first_shown = |selected, first, fits| super::first_shown(selected, first, fits, &lines);
        // Twelve lines hold three rows of three lines and their heading.
        let down: Vec<usize> = (0..n)
            .scan(0, |first, selected| {
                *first = first_shown(selected, *first, 12);
                Some(*first)
            })
            .collect();
        // The last row brings the footer with it, which costs one row more.
        let mut expected: Vec<usize> = (0..n).map(|s| s.saturating_sub(2)).collect();
        expected[n - 1] += 1;
        assert_eq!(
            down, expected,
            "moving down scrolls only once the row would be cut"
        );
        let up: Vec<usize> = (0..n)
            .rev()
            .scan(n, |first, selected| {
                *first = first_shown(selected, *first, 12);
                Some(*first)
            })
            .collect();
        let expected: Vec<usize> = (0..n).rev().map(|s| s.min(n - 2)).collect();
        assert_eq!(up, expected, "moving up scrolls with the selection");

        // Three lines a row, one per heading and the footer: the whole list,
        // and one line less leaves the first row off.
        let groups = 1 + Setting::ALL
            .windows(2)
            .filter(|w| w[0].group() != w[1].group())
            .count();
        let whole = n * 3 + groups + 2;
        assert_eq!(
            first_shown(n - 1, n - 1, whole),
            0,
            "a pane that grew shows it all"
        );
        assert_eq!(first_shown(n - 1, n - 1, whole - 1), 1);
        assert_eq!(
            first_shown(n - 1, n - 1, 1),
            n - 1,
            "the selection is never left"
        );
        assert_eq!(
            first_shown(n + 5, 0, whole),
            0,
            "past the end is the last row"
        );
    }

    #[test]
    fn a_typed_pair_is_one_service_and_an_emptied_pair_is_none() {
        let mut config = crate::config::Config::default();
        set_text(&mut config, Setting::LastfmKey, " abc ");
        assert_eq!(
            config.scrobble.lastfm.as_ref().map(|k| k.key.as_str()),
            Some("abc")
        );
        assert_eq!(
            value_of(&config, Setting::LastfmLink, &[]),
            "set both the key and the secret, or neither",
            "the key alone links nothing"
        );
        set_text(&mut config, Setting::LastfmSecret, "s3");
        assert_eq!(
            config.scrobble.lastfm.as_ref().map(|k| k.secret.as_str()),
            Some("s3")
        );
        assert_eq!(
            value_of(&config, Setting::LastfmSecret, &[]),
            "set",
            "a secret is never shown"
        );
        assert_eq!(value_of(&config, Setting::LastfmLink, &[]), "not linked");
        let linked = vec![("lastfm".to_string(), "Last.fm".to_string(), true)];
        assert_eq!(
            value_of(&config, Setting::LastfmLink, &linked),
            "linked as Last.fm"
        );
        let off = vec![("lastfm".to_string(), "Last.fm".to_string(), false)];
        assert_eq!(
            value_of(&config, Setting::LastfmLink, &off),
            "linked as Last.fm, off"
        );
        set_text(&mut config, Setting::LastfmKey, "");
        set_text(&mut config, Setting::LastfmSecret, "");
        assert!(config.scrobble.lastfm.is_none(), "both empty is no service");
        assert_eq!(value_of(&config, Setting::LastfmLink, &[]), "not linked");
        // Named with no key, a box opened and confirmed empty changes
        // nothing; a key typed and taken back is no service again.
        config.scrobble.lastfm = Some(Default::default());
        set_text(&mut config, Setting::LastfmSecret, "");
        assert_eq!(config.scrobble.lastfm, Some(Default::default()));
        set_text(&mut config, Setting::LastfmKey, "k");
        set_text(&mut config, Setting::LastfmKey, "");
        assert!(config.scrobble.lastfm.is_none());

        set_text(&mut config, Setting::MalojaUrl, "https://maloja");
        set_text(&mut config, Setting::MalojaKey, "k");
        assert_eq!(text_of(&config, Setting::MalojaUrl), "https://maloja");
        assert_eq!(text_of(&config, Setting::MalojaKey), "k");
        set_text(&mut config, Setting::MalojaUrl, "");
        assert!(config.scrobble.maloja.is_some(), "the key alone is kept");
        set_text(&mut config, Setting::MalojaKey, " ");
        assert!(config.scrobble.maloja.is_none(), "both empty is no service");

        set_text(&mut config, Setting::ListenbrainzToken, "t");
        assert_eq!(text_of(&config, Setting::ListenbrainzToken), "t");
        set_text(&mut config, Setting::ListenbrainzToken, "");
        assert_eq!(config.scrobble.listenbrainz, None);

        set_text(&mut config, Setting::LocalFolders, "~/Music");
        set_text(&mut config, Setting::LocalFolders, "/media/flac");
        assert_eq!(
            value_of(&config, Setting::LocalFolders, &[]),
            "~/Music, /media/flac"
        );
        assert_eq!(
            remove_last_folder(&mut config).as_deref(),
            Some("/media/flac")
        );
        assert_eq!(config.local.folders, ["~/Music"]);

        cycle(&mut config, Setting::Theme, true);
        assert_eq!(config.ui.theme, super::super::theme::THEMES[1]);
        cycle(&mut config, Setting::Theme, false);
        assert_eq!(config.ui.theme, super::super::theme::THEMES[0]);

        assert_eq!(Setting::SystemAccent.kind(), Kind::Toggle);
        assert_eq!(value_of(&config, Setting::SystemAccent, &[]), "Off");
        cycle(&mut config, Setting::SystemAccent, true);
        assert_eq!(value_of(&config, Setting::SystemAccent, &[]), "On");
        cycle(&mut config, Setting::SystemAccent, false);
        assert_eq!(value_of(&config, Setting::SystemAccent, &[]), "Off");
    }

    #[test]
    fn each_servers_rows_write_its_own_section_of_the_config() {
        use crate::config::Server;
        let mut config = crate::config::Config::default();
        set_text(
            &mut config,
            Setting::ServerAddress(Server::Jellyfin),
            " https://jf ",
        );
        set_text(&mut config, Setting::ServerUser(Server::Jellyfin), "colin");
        set_text(
            &mut config,
            Setting::ServerAddress(Server::Subsonic),
            "https://nd",
        );
        assert_eq!(config.jellyfin.server, "https://jf");
        assert_eq!(config.jellyfin.username, "colin");
        assert_eq!(config.subsonic.server, "https://nd");
        assert_eq!(
            value_of(&config, Setting::ServerUser(Server::Subsonic), &[]),
            "not set"
        );
        assert_eq!(
            value_of(&config, Setting::ServerUser(Server::Jellyfin), &[]),
            "colin"
        );
        let jellyfin = Setting::ALL
            .iter()
            .filter(|row| row.group() == "Jellyfin")
            .map(|row| row.label())
            .collect::<Vec<_>>();
        assert_eq!(jellyfin, ["Jellyfin server", "Jellyfin user"]);
    }

    #[test]
    fn the_box_of_a_setting_shows_the_end_of_a_long_text_and_the_cursor() {
        let drawn = |width: u16, setting: Setting| {
            let edit = Edit {
                setting,
                typed: format!("/{}the-end", "folder/".repeat(9)),
            };
            let buf = crate::shell::geometry::draw(width, 24, |f, area, palette| {
                render_edit(f, area, palette, &edit)
            });
            crate::shell::geometry::text(&buf)
        };
        for width in [80, 62, 61, 30] {
            let text = drawn(width, Setting::LocalFolders);
            assert!(text.contains("│ …"), "{width}: {text}");
            assert!(text.contains("/the-end_ │"), "{width}: {text}");
            // A secret's dots, so that a letter typed is seen to be taken.
            let text = drawn(width, Setting::MalojaKey);
            assert!(text.contains("\u{2022}_ │"), "{width}: {text}");
        }
    }

    #[test]
    fn the_library_row_names_each_library_read_and_none_is_the_whole_server() {
        assert_eq!(library_label(None), "not on this service");
        let mut libraries = Libraries::default();
        assert_eq!(library_label(Some(&libraries)), "All libraries");
        libraries.in_use = vec![
            music::Library {
                id: 1,
                name: Some("Jazz".into()),
            },
            music::Library { id: 2, name: None },
        ];
        assert_eq!(
            library_label(Some(&libraries)),
            "Jazz",
            "read one at a time"
        );
        libraries.several = true;
        assert_eq!(library_label(Some(&libraries)), "Jazz, Library 2");
        // Named as the server names it now, as the list does.
        libraries.offered = vec![music::Library {
            id: 2,
            name: Some("Blues".into()),
        }];
        assert_eq!(library_label(Some(&libraries)), "Jazz, Blues");
    }

    #[test]
    fn the_listenbrainz_server_row_is_listenbrainz_org_until_one_is_typed() {
        let mut config = crate::config::Config::default();
        let row = Setting::ListenbrainzServer;
        assert_eq!(value_of(&config, row, &[]), "listenbrainz.org");
        set_text(&mut config, row, " https://lb.example.org ");
        assert_eq!(
            config.scrobble.listenbrainz_server.as_deref(),
            Some("https://lb.example.org")
        );
        assert_eq!(value_of(&config, row, &[]), "https://lb.example.org");
        assert_eq!(row.scrobbler(), Some("listenbrainz"), "relinks the account");
        set_text(&mut config, row, "");
        assert_eq!(config.scrobble.listenbrainz_server, None);
    }

    #[test]
    fn every_scrobbling_row_relinks_a_service_sonora_offers_and_no_other_row_does() {
        let offered: Vec<&str> = scrobbling::services().iter().map(|s| s.id()).collect();
        for setting in Setting::ALL {
            match (setting.group() == "Scrobbling", setting.scrobbler()) {
                (true, Some(id)) => assert!(offered.contains(&id), "{setting:?} names {id}"),
                (true, None) => assert!(
                    matches!(
                        setting,
                        Setting::ScrobbleService | Setting::ShareFavourites(_)
                    ),
                    "{setting:?} relinks nothing"
                ),
                (false, Some(id)) => panic!("{setting:?} is not a scrobbling row but names {id}"),
                (false, None) => {}
            }
        }
        let named: Vec<&str> = Setting::ALL.iter().filter_map(|s| s.scrobbler()).collect();
        for id in offered {
            assert!(named.contains(&id), "{id} has no row in Settings");
        }
    }

    #[test]
    fn each_favourites_row_is_off_until_stepped_and_shares_with_its_service_alone() {
        use crate::config::LovedTracks::{Lastfm, Librefm, Listenbrainz};
        for service in [Lastfm, Librefm, Listenbrainz] {
            let mut config = crate::config::Config::default();
            let row = Setting::ShareFavourites(service);
            assert!(Setting::ALL.contains(&row), "{row:?} is in Settings");
            let linked = |on| [(service.id().to_owned(), "me".to_owned(), on)];
            assert_eq!(value_of(&config, row, &linked(true)), "Off");
            cycle(&mut config, row, true);
            assert_eq!(config.scrobble.favourites, [service].into());
            assert_eq!(value_of(&config, row, &linked(true)), "On");
            assert_eq!(value_of(&config, row, &linked(false)), "On, account off");
            assert_eq!(value_of(&config, row, &[]), "On, not linked");
            cycle(&mut config, row, true);
            assert_eq!(value_of(&config, row, &linked(true)), "Off");
        }
    }

    #[test]
    fn a_scrobbling_account_changed_in_settings_is_shared_no_favourite_until_asked_again() {
        use crate::config::LovedTracks::{Lastfm, Librefm, Listenbrainz};
        let all = [Lastfm, Librefm, Listenbrainz];
        let mut config = crate::config::Config::default();
        set_text(&mut config, Setting::ListenbrainzToken, "mine");
        config.scrobble.favourites = all.into();
        // The same token confirmed, or another service's, changes no account.
        set_text(&mut config, Setting::ListenbrainzToken, "mine");
        set_text(&mut config, Setting::MalojaKey, "k");
        assert_eq!(config.scrobble.favourites, all.into());

        for (row, theirs) in [
            (Setting::ListenbrainzToken, Listenbrainz),
            (Setting::ListenbrainzServer, Listenbrainz),
            (Setting::LastfmKey, Lastfm),
            (Setting::LastfmSecret, Lastfm),
        ] {
            config.scrobble.favourites = all.into();
            set_text(&mut config, row, "another");
            let left: Vec<_> = all.into_iter().filter(|s| *s != theirs).collect();
            assert!(config.scrobble.favourites.iter().eq(&left), "{row:?}");
        }
        config.scrobble.favourites = all.into();
        cycle(&mut config, Setting::Librefm, true);
        assert_eq!(config.scrobble.favourites, [Lastfm, Listenbrainz].into());
    }

    #[test]
    fn the_tealfm_rows_take_a_handle_and_an_app_password_and_relink_the_account() {
        let mut config = crate::config::Config::default();
        assert_eq!(value_of(&config, Setting::TealfmHandle, &[]), "not set");
        set_text(&mut config, Setting::TealfmHandle, " alice.bsky.social ");
        set_text(&mut config, Setting::TealfmPassword, "abcd-efgh-ijkl-mnop");
        let tealfm = config.scrobble.tealfm.clone().expect("a teal.fm account");
        assert_eq!(
            (tealfm.handle.as_str(), tealfm.password.as_str()),
            ("alice.bsky.social", "abcd-efgh-ijkl-mnop")
        );
        assert_eq!(
            value_of(&config, Setting::TealfmHandle, &[]),
            "alice.bsky.social"
        );
        assert_eq!(
            value_of(&config, Setting::TealfmPassword, &[]),
            "set",
            "an app password is never shown"
        );
        assert_eq!(Setting::TealfmPassword.scrobbler(), Some("tealfm"));
        assert!(Setting::TealfmHandle.is_scrobbling());

        let buf = crate::shell::geometry::draw(120, tall(), |f, area, palette| {
            render(
                f,
                area,
                palette,
                &Default::default(),
                &config,
                &SettingsState::default(),
                true,
                Live::default(),
            );
        });
        let text = crate::shell::geometry::text(&buf);
        assert!(text.contains("teal.fm handle"), "{text}");
        assert!(text.contains("teal.fm app password"), "{text}");

        set_text(&mut config, Setting::TealfmHandle, "");
        set_text(&mut config, Setting::TealfmPassword, "");
        assert!(config.scrobble.tealfm.is_none(), "both empty is no service");
    }

    #[test]
    fn every_row_has_a_group_and_the_groups_are_contiguous() {
        let mut seen: Vec<&str> = Vec::new();
        for s in Setting::ALL {
            match seen.last() {
                Some(last) if *last == s.group() => {}
                _ => {
                    assert!(
                        !seen.contains(&s.group()),
                        "{:?} is split in two",
                        s.group()
                    );
                    seen.push(s.group());
                }
            }
        }
        let buf = crate::shell::geometry::draw(120, tall(), |f, area, palette| {
            render(
                f,
                area,
                palette,
                &Default::default(),
                &crate::config::Config::default(),
                &SettingsState::default(),
                true,
                Live::default(),
            );
        });
        let text = crate::shell::geometry::text(&buf);
        for group in [
            "Lyrics",
            "Network",
            "Scrobbling",
            "Discord",
            "Local files",
            "TIDAL",
        ] {
            assert!(text.contains(group), "{group} is headed:\n{text}");
        }
    }

    #[test]
    fn the_three_content_settings_are_toggles_with_tidals_own_defaults() {
        let mut config = crate::config::Config::default();

        // TIDAL's own: explicit and AI allowed, autoplay on. Turning
        // something off is a choice the user makes.
        assert!(config.playback.explicit, "explicit starts allowed");
        assert!(config.playback.ai, "so does AI");
        assert!(config.playback.autoplay, "the music carries on by default");

        for (setting, read) in [
            (
                Setting::Autoplay,
                (|c: &crate::config::Config| c.playback.autoplay)
                    as fn(&crate::config::Config) -> bool,
            ),
            (Setting::Explicit, |c| c.playback.explicit),
            (Setting::Ai, |c| c.playback.ai),
        ] {
            let before = read(&config);
            cycle(&mut config, setting, true);
            assert_ne!(read(&config), before, "{setting:?} did not flip");
            // Either direction: two states, so a key that only turned it on
            // would be half a key.
            cycle(&mut config, setting, false);
            assert_eq!(read(&config), before, "{setting:?} did not flip back");
        }
    }

    #[test]
    fn skipping_sponsorblock_sections_is_a_playback_toggle_left_off_until_turned_on() {
        let mut config = crate::config::Config::default();
        assert!(
            !config.playback.sponsorblock,
            "nothing is looked up unasked"
        );
        assert_eq!(Setting::SponsorBlock.kind(), Kind::Toggle);
        assert_eq!(Setting::SponsorBlock.group(), "Playback");
        assert_eq!(value_of(&config, Setting::SponsorBlock, &[]), "Off");
        cycle(&mut config, Setting::SponsorBlock, true);
        assert_eq!(value_of(&config, Setting::SponsorBlock, &[]), "On");
        cycle(&mut config, Setting::SponsorBlock, false);
        assert!(!config.playback.sponsorblock);
    }

    #[test]
    fn the_status_name_steps_through_sonoras_seven_and_round_either_way() {
        let mut config = crate::config::Config::default();
        assert_eq!(Setting::DiscordName.kind(), Kind::Cycle);
        assert_eq!(Setting::DiscordName.group(), "Discord");
        let read = |config: &crate::config::Config| value_of(config, Setting::DiscordName, &[]);
        assert_eq!(read(&config), "Application", "Discord's own, as in Sonora");
        let mut seen = vec![read(&config)];
        for _ in 0..7 {
            cycle(&mut config, Setting::DiscordName, true);
            seen.push(read(&config));
        }
        let all = [
            "Application",
            "Service",
            "Music",
            "Title",
            "Artist",
            "Album artist",
            "Artist - Title",
            "Application",
        ];
        assert_eq!(seen, all);
        cycle(&mut config, Setting::DiscordName, false);
        assert_eq!(read(&config), "Artist - Title");
    }

    #[test]
    fn the_member_list_steps_through_sonoras_three_and_round_either_way() {
        let mut config = crate::config::Config::default();
        assert_eq!(Setting::DiscordDisplay.kind(), Kind::Cycle);
        assert_eq!(Setting::DiscordDisplay.group(), "Discord");
        let read = |config: &crate::config::Config| value_of(config, Setting::DiscordDisplay, &[]);
        assert_eq!(read(&config), "Status name");
        let mut seen = vec![read(&config)];
        for _ in 0..3 {
            cycle(&mut config, Setting::DiscordDisplay, true);
            seen.push(read(&config));
        }
        assert_eq!(seen, ["Status name", "Artist", "Title", "Status name"]);
        cycle(&mut config, Setting::DiscordDisplay, false);
        assert_eq!(read(&config), "Title");
    }

    #[test]
    fn showing_the_status_while_paused_is_a_discord_toggle_off_until_turned_on() {
        let mut config = crate::config::Config::default();
        assert!(!config.discord.show_paused, "off, as in Sonora");
        assert_eq!(Setting::ShowPaused.kind(), Kind::Toggle);
        assert_eq!(Setting::ShowPaused.group(), "Discord");
        cycle(&mut config, Setting::ShowPaused, true);
        assert_eq!(value_of(&config, Setting::ShowPaused, &[]), "On");
        cycle(&mut config, Setting::ShowPaused, false);
        assert!(!config.discord.show_paused);
    }

    #[test]
    fn hiding_the_details_is_a_discord_toggle_off_until_turned_on() {
        let mut config = crate::config::Config::default();
        assert!(!config.discord.hide_details);
        assert_eq!(Setting::HideDetails.kind(), Kind::Toggle);
        assert_eq!(Setting::HideDetails.group(), "Discord");
        cycle(&mut config, Setting::HideDetails, true);
        assert_eq!(value_of(&config, Setting::HideDetails, &[]), "On");
        cycle(&mut config, Setting::HideDetails, false);
        assert!(!config.discord.hide_details);
    }

    #[test]
    fn the_lyrics_rows_start_as_sonoras_do_and_pick_the_kind_shown_first() {
        use music::WritingSystem as System;
        let mut config = crate::config::Config::default();
        let rows = Setting::ALL
            .iter()
            .filter(|row| row.group() == "Lyrics")
            .map(|row| (row.kind(), value_of(&config, *row, &[])))
            .collect::<Vec<_>>();
        let (on, off) = ((Kind::Toggle, "On".into()), (Kind::Toggle, "Off".into()));
        let first = (Kind::Cycle, "Word-synced".to_owned());
        assert_eq!(
            rows,
            [&first, &on, &off, &on, &on, &on, &off, &off, &off, &off].map(Clone::clone),
            "timed by word, romanised, not above, then the seven writing systems"
        );
        let mut picked = |forward| {
            cycle(&mut config, Setting::LyricsFirst, forward);
            value_of(&config, Setting::LyricsFirst, &[])
        };
        let round = [true, true, true, false].map(&mut picked);
        assert_eq!(
            round,
            ["Duets", "Source order", "Word-synced", "Source order"]
        );
        for system in System::ALL {
            assert!(
                Setting::ALL.contains(&Setting::Romanize(system)),
                "{system:?} has a row"
            );
        }
        let buf = crate::shell::geometry::draw(120, tall(), |f, area, palette| {
            let (keys, state) = (Default::default(), SettingsState::default());
            render(
                f,
                area,
                palette,
                &keys,
                &config,
                &state,
                true,
                Live::default(),
            );
        });
        let page = crate::shell::geometry::text(&buf);
        let named = [
            "Lyrics first",
            "Romanised lyrics",
            "Romanisation first",
            "Romanise Japanese",
            "Romanise Chinese",
            "Romanise Korean",
            "Romanise Cyrillic",
            "Romanise Greek",
            "Romanise Arabic",
            "Romanise other scripts",
        ];
        let places = named.map(|name| page.find(name));
        assert!(places.iter().all(Option::is_some), "{places:?}\n{page}");
        assert!(places.is_sorted(), "in Sonora's order: {places:?}");

        cycle(&mut config, Setting::RomanizedFirst, true);
        assert!(config.lyrics.reading().romanized_first);
        assert_eq!(value_of(&config, Setting::RomanizedFirst, &[]), "On");
        cycle(&mut config, Setting::Romanize(System::Greek), true);
        cycle(&mut config, Setting::Romanize(System::Chinese), false);
        let read = |config: &crate::config::Config| {
            let all = System::ALL.into_iter();
            all.filter(|system| config.lyrics.reading().scripts.contains(*system))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            read(&config),
            [System::Japanese, System::Korean, System::Greek],
            "each row flips its own"
        );
        assert_eq!(
            value_of(&config, Setting::Romanize(System::Greek), &[]),
            "On"
        );
        assert_eq!(
            value_of(&config, Setting::Romanize(System::Chinese), &[]),
            "Off"
        );
        cycle(&mut config, Setting::Romanized, true);
        assert_eq!(value_of(&config, Setting::Romanized, &[]), "Off");
        assert_eq!(read(&config), [], "off, whatever is picked");
        cycle(&mut config, Setting::Romanized, false);
        assert_eq!(read(&config).len(), 3, "and back");
    }

    #[test]
    fn showing_the_album_is_a_discord_toggle_on_until_turned_off() {
        let mut config = crate::config::Config::default();
        assert!(config.discord.show_album, "on, as in Sonora");
        assert_eq!(Setting::ShowAlbum.kind(), Kind::Toggle);
        assert_eq!(Setting::ShowAlbum.group(), "Discord");
        cycle(&mut config, Setting::ShowAlbum, true);
        assert_eq!(value_of(&config, Setting::ShowAlbum, &[]), "Off");
        cycle(&mut config, Setting::ShowAlbum, false);
        assert!(config.discord.show_album);
    }

    #[test]
    fn the_badge_steps_through_sonoras_four_and_round_either_way() {
        use crate::config::DiscordBadge;
        let mut config = crate::config::Config::default();
        assert_eq!(Setting::DiscordBadge.kind(), Kind::Cycle);
        assert_eq!(Setting::DiscordBadge.group(), "Discord");
        assert_eq!(value_of(&config, Setting::DiscordBadge, &[]), "Off");
        cycle(&mut config, Setting::DiscordBadge, true);
        assert_eq!(config.discord.badge, DiscordBadge::Service);
        for _ in 0..2 {
            cycle(&mut config, Setting::DiscordBadge, true);
        }
        assert_eq!(value_of(&config, Setting::DiscordBadge, &[]), "sonora-tui");
        cycle(&mut config, Setting::DiscordBadge, false);
        assert_eq!(
            value_of(&config, Setting::DiscordBadge, &[]),
            "Artist's picture"
        );
        cycle(&mut config, Setting::DiscordBadge, true);
        cycle(&mut config, Setting::DiscordBadge, true);
        assert_eq!(config.discord.badge, DiscordBadge::Off, "round");
    }

    #[test]
    fn the_two_buttons_are_discord_toggles_on_until_turned_off() {
        let mut config = crate::config::Config::default();
        type On = fn(&crate::config::Config) -> bool;
        let rows: [(Setting, On); 2] = [
            (Setting::ServiceButton, |c| c.discord.service_button),
            (Setting::AppButton, |c| c.discord.app_button),
        ];
        for (row, on) in rows {
            assert!(on(&config), "on, as in Sonora: {row:?}");
            assert_eq!(row.kind(), Kind::Toggle);
            assert_eq!(row.group(), "Discord");
            cycle(&mut config, row, true);
            assert_eq!(value_of(&config, row, &[]), "Off", "{row:?}");
            assert!(!on(&config));
        }
    }

    #[test]
    fn the_covers_of_local_files_are_a_discord_toggle_on_until_turned_off() {
        let mut config = crate::config::Config::default();
        assert!(config.discord.local_artwork, "on, as in Sonora");
        assert_eq!(Setting::LocalArtwork.kind(), Kind::Toggle);
        assert_eq!(Setting::LocalArtwork.group(), "Discord");
        cycle(&mut config, Setting::LocalArtwork, true);
        assert!(!config.discord.local_artwork);
        assert_eq!(value_of(&config, Setting::LocalArtwork, &[]), "Off");
        cycle(&mut config, Setting::LocalArtwork, false);
        assert_eq!(value_of(&config, Setting::LocalArtwork, &[]), "On");
    }

    #[test]
    fn the_scrobble_row_switches_the_service_signed_in_to_but_never_local_files() {
        use crate::config::ProviderKind::{Local, Spotify, Tidal};
        let mut config = crate::config::Config::default();
        let skipped = |config: &crate::config::Config| config.scrobble.skip_providers.clone();
        assert_eq!(scrobbled_value(&config, Some(Tidal)), "On for TIDAL");
        switch_scrobbled(&mut config, Some(Tidal));
        assert_eq!(scrobbled_value(&config, Some(Tidal)), "Off for TIDAL");
        let spotify = scrobbled_value(&config, Some(Spotify));
        assert_eq!(spotify, "On for Spotify", "each its own");
        switch_scrobbled(&mut config, Some(Spotify));
        assert_eq!(skipped(&config), [Tidal, Spotify].into());
        switch_scrobbled(&mut config, Some(Tidal));
        assert_eq!(skipped(&config), [Spotify].into(), "and back on");
        let local = scrobbled_value(&config, Some(Local));
        assert_eq!(local, "Always for local files");
        assert_eq!(scrobbled_value(&config, None), "not signed in");
        switch_scrobbled(&mut config, Some(Local));
        switch_scrobbled(&mut config, None);
        assert_eq!(skipped(&config), [Spotify].into(), "nothing to switch");
    }

    #[test]
    fn a_toggle_reads_on_or_off_rather_than_true_or_false() {
        let mut config = crate::config::Config::default();
        config.playback.autoplay = false;
        assert_eq!(value_of(&config, Setting::Autoplay, &[]), "Off");
        config.playback.autoplay = true;
        assert_eq!(value_of(&config, Setting::Autoplay, &[]), "On");
    }

    #[test]
    fn a_short_pane_scrolls_to_the_selected_row() {
        // The rows do not all fit a 24-line terminal; the last setting was
        // reachable with the keys and never drawn.
        let config = crate::config::Config::default();
        let mut state = SettingsState::default();
        for _ in 0..Setting::ALL.len() {
            state.next();
        }
        let last = state.current();
        assert_eq!(Some(last), Setting::ALL.last().copied());
        let buf = crate::shell::geometry::draw(120, 24, |f, area, palette| {
            render(
                f,
                area,
                palette,
                &Default::default(),
                &config,
                &state,
                true,
                Live::default(),
            );
        });
        let text = crate::shell::geometry::text(&buf);
        assert!(
            text.contains(last.label()),
            "the selected row is drawn:\n{text}"
        );
        assert!(
            !text.contains(Setting::Quality.label()),
            "and the top scrolled off:\n{text}"
        );
    }

    #[test]
    fn the_selected_row_is_read_to_its_end_whatever_the_width_of_the_pane() {
        // Each line was cut by the pane's edge: on a terminal of 80 columns,
        // all but the first words of most.
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (config, keymap) = (crate::config::Config::default(), Default::default());
        let why = "The server did not take the listen: this key was made for another \
            account. Make one on the page of your own, then type it here and link again.";
        let refusing = [("maloja", why)];
        let live = || Live {
            refusing: &refusing,
            ..Live::default()
        };
        // What is said goes under the value where the pane has the room, the
        // scrollbar's column aside, else from the margin.
        let value = 2 + label_width();
        let wide = value as u16 + PROSE + 1;
        for (width, starts) in [(52, 2), (wide - 1, 2), (wide, value), (120, value)] {
            let mut state = SettingsState::default();
            for setting in Setting::ALL {
                let buf = crate::shell::geometry::draw(width, 20, |f, area, palette| {
                    render(f, area, palette, &keymap, &config, &state, true, live());
                });
                let text = crate::shell::geometry::text(&buf);
                let lines = text
                    .lines()
                    .map(|row| row.trim_end_matches(['█', '║', ' ']));
                let lines: Vec<&str> = lines.collect();
                let said = match setting {
                    Setting::MalojaUrl => why.to_owned(),
                    _ => words(&keymap.fill(setting.explain())),
                };
                let held = value_shown(&config, &state, &keymap, &live(), setting);
                let row = words(&format!("{} {held} {said}", setting.label()));
                assert!(words(&lines.join(" ")).contains(&row), "{row}\n{text}");
                let first = &said[..said.len().min(12)];
                let at = lines.iter().find_map(|line| line.find(first));
                assert_eq!(at, Some(starts), "{text}");
                state.next();
            }
        }
    }

    #[test]
    fn a_refusal_as_long_as_a_page_leaves_the_rows_around_it_on_screen() {
        let page = "<html> 502 Bad Gateway ".repeat(400);
        let state = SettingsState {
            selected: Setting::ALL
                .iter()
                .position(|s| *s == Setting::MalojaUrl)
                .expect("the row"),
            ..SettingsState::default()
        };
        let buf = crate::shell::geometry::draw(52, 20, |f, area, palette| {
            let live = Live {
                refusing: &[("maloja", &page)],
                ..Live::default()
            };
            let (config, keymap) = (Default::default(), Default::default());
            render(f, area, palette, &keymap, &config, &state, true, live);
        });
        let text = crate::shell::geometry::text(&buf);
        assert!(text.contains("502 Bad Gateway"), "{text}");
        assert!(text.contains('…'), "{text}");
        assert!(text.contains(Setting::MalojaKey.label()), "{text}");
    }

    #[test]
    fn the_page_ends_on_the_version_whatever_the_height_of_the_pane() {
        let config = crate::config::Config::default();
        let version = format!("sonora-tui {}", env!("CARGO_PKG_VERSION"));
        // Under so many lines the title, a heading, a row and the footer do
        // not fit together: the row is kept, and nothing is drawn outside.
        for (width, fewest) in [(120, 8), (52, 10)] {
            for height in 1..140 {
                let state = SettingsState {
                    selected: Setting::ALL.len() - 1,
                    ..SettingsState::default()
                };
                let buf = crate::shell::geometry::draw(width, height, |f, area, palette| {
                    render(
                        f,
                        area,
                        palette,
                        &Default::default(),
                        &config,
                        &state,
                        true,
                        Live::default(),
                    );
                });
                if height < fewest {
                    continue;
                }
                let text = crate::shell::geometry::text(&buf);
                let end = text
                    .lines()
                    .rfind(|line| line.contains(char::is_alphanumeric));
                assert!(
                    end.is_some_and(|line| line.contains(&version)),
                    "{height} lines tall:\n{text}"
                );
                // Each key with what it does.
                assert!(text.contains("x  drop a folder"), "{text}");
                assert!(
                    text.contains(state.current().label()),
                    "the last row stays beside it, {height} lines tall:\n{text}"
                );
            }
        }
    }

    #[test]
    fn the_window_moves_only_when_the_selection_leaves_it() {
        // From the bottom, `k` scrolled the list on every press, with the
        // selection pinned to the last line, instead of walking up the rows
        // on screen and scrolling once the top one was reached.
        let config = crate::config::Config::default();
        let mut state = SettingsState::default();
        let draw = |state: &SettingsState| {
            crate::shell::geometry::draw(120, 24, |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    &Default::default(),
                    &config,
                    state,
                    true,
                    Live::default(),
                );
            });
            state.first.get()
        };
        for _ in 0..Setting::ALL.len() - 1 {
            state.next();
            draw(&state);
        }
        let at_bottom = draw(&state);
        assert!(at_bottom > 0, "the last row needs a scrolled window");
        state.previous();
        assert_eq!(draw(&state), at_bottom, "one up stays in the window");
        while state.selected > at_bottom {
            state.previous();
            assert_eq!(
                draw(&state),
                at_bottom,
                "still in the window at {}",
                state.selected
            );
        }
        state.previous();
        assert_eq!(
            draw(&state),
            state.selected,
            "past the top, the window follows by one"
        );
    }

    #[test]
    fn a_short_pane_shows_a_scrollbar_and_a_tall_one_does_not() {
        // The page overhangs most terminals and gave no sign of it: a list
        // that ended because the pane did looked like one at its end.
        let config = crate::config::Config::default();
        let thumb = |state: &SettingsState, height: u16| -> Vec<u16> {
            let buf = crate::shell::geometry::draw(120, height, |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    &Default::default(),
                    &config,
                    state,
                    true,
                    Live::default(),
                );
            });
            (0..height)
                .filter(|y| buf[(119, *y)].symbol() == "\u{2588}")
                .collect()
        };
        let mut state = SettingsState::default();
        let top = thumb(&state, 24);
        assert_eq!(
            top.first(),
            Some(&2),
            "the thumb starts under the title: {top:?}"
        );
        for _ in 0..Setting::ALL.len() {
            state.next();
        }
        let bottom = thumb(&state, 24);
        assert_eq!(
            bottom.last(),
            Some(&23),
            "and reaches the bottom at the last row: {bottom:?}"
        );
        assert!(
            thumb(&state, tall()).is_empty(),
            "a pane that holds it all has no bar"
        );
    }

    #[test]
    fn every_value_starts_on_the_same_column() {
        // Reported as the value pressed against the label with no gap. The
        // label column was a fixed 16, one short of "Allow AI-generated
        // content" at 26 -- so two rows ran into their own value. Measured
        // from the labels now, so adding a setting cannot break it.
        let fixed = crate::shell::icons::Fixed::at(false);
        let _ = &fixed;
        let config = crate::config::Config::default();
        let state = SettingsState::default();
        let buf = crate::shell::geometry::draw(120, tall(), |f, area, palette| {
            render(
                f,
                area,
                palette,
                &Default::default(),
                &config,
                &state,
                false,
                Live::default(),
            );
        });
        let text = crate::shell::geometry::text(&buf);

        let mut columns = Vec::new();
        for setting in Setting::ALL {
            let label = setting.label();
            let row = text
                .lines()
                .find(|l| l.contains(label))
                .unwrap_or_else(|| panic!("{label} is drawn"));
            let at = row.find(label).expect("the label");
            // Byte offsets added to a char count: they agree only while
            // nothing left of the value is multi-byte, which is why the
            // labels are all ASCII.
            let value_at = row[at + label.len()..]
                .find(|c: char| !c.is_whitespace())
                .map(|off| at + label.chars().count() + off);
            columns.push((label, value_at));
        }

        let first = columns[0]
            .1
            .unwrap_or_else(|| panic!("the first row has a value:\n{text}"));
        for (label, at) in &columns {
            let at = at.unwrap_or_else(|| panic!("{label} has no value beside it"));
            assert_eq!(
                at, first,
                "{label:?} starts its value at {at}, the first row at {first}:\n{text}"
            );
        }

        // And there is a gap: a value against the text is what was reported.
        let longest = Setting::ALL
            .iter()
            .map(|s| s.label().chars().count())
            .max()
            .unwrap_or(0);
        assert!(
            first > longest,
            "the value column starts at {first}, inside the longest label at {longest}"
        );
    }

    #[test]
    fn the_nerd_font_row_toggles_the_icons_as_it_is_changed() {
        // The point of the row is finding out whether the font is
        // installed, so the icons change while it is being chosen rather
        // than at the next start. There is no detecting it: a terminal does
        // not say what font it has, and a nerd font advances one cell just
        // as the replacement box does.
        let fixed = crate::shell::icons::Fixed::at(true);
        let _ = &fixed;
        let mut config = crate::config::Config::default();
        assert!(config.ui.nerd_font, "on by default");

        let nerd = crate::shell::icons::music();
        cycle(&mut config, Setting::NerdFont, true);
        assert!(!config.ui.nerd_font, "the setting turned off");
        assert_ne!(
            crate::shell::icons::music(),
            nerd,
            "and the icons changed with it"
        );

        // Either direction flips it: two states, so a key that only turned
        // it off would be half a key.
        cycle(&mut config, Setting::NerdFont, false);
        assert!(config.ui.nerd_font, "and back again");
        assert_eq!(crate::shell::icons::music(), nerd);
    }

    #[test]
    fn the_row_shows_the_icons_it_is_offering() {
        // "On" alone says nothing about whether they will draw. The row
        // carries a few of the glyphs so the answer is on screen -- which
        // is the whole reason there is no auto-detection here.
        let fixed = crate::shell::icons::Fixed::at(false);
        let mut config = crate::config::Config::default();

        config.ui.nerd_font = false;
        assert_eq!(value_of(&config, Setting::NerdFont, &[]), "Off");

        config.ui.nerd_font = true;
        fixed.set(true);
        let on = value_of(&config, Setting::NerdFont, &[]);
        assert!(on.starts_with("On"), "it says so: {on:?}");
        assert!(
            on.chars().any(|c| (0xE000..=0xF8FF).contains(&(c as u32))),
            "and shows the glyphs themselves: {on:?}"
        );
        // kitty shrinks a nerd-font glyph wider than its cell unless a
        // space follows it, and the heart ends the row.
        assert!(on.ends_with(' '), "the last glyph has its space: {on:?}");
    }
}
