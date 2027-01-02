//! What the shell asks a signed-in service for, in this crate's own types.
//!
//! Every service comes through sonora's `music` crate: a `MusicProvider`
//! signs in and hands back a `ProviderSession`, whose `MusicApi` the
//! `Session` here reads into the shell's types. The shell holds a `Session`
//! and does not know which service answers.
//!
//! The error is the catalogue's own: the one thing the shell tells apart
//! is a session the service no longer accepts, and everything else is
//! words for the status line.

pub(crate) mod ahead;
mod carried;
mod sample;
pub(crate) mod session;
mod song;
mod tidal_extras;
mod youtube_extras;

use std::sync::Arc;

use music::MusicProvider;

use crate::config::{Config, ProviderKind};
pub use ahead::Peek;
pub use carried::tidal_sign_in as carry_tidal_sign_in_over;
#[doc(hidden)]
pub use sample::Shelf;
pub use session::{
    iso_time, session_track, shared_track, unix_now, unrepeated, CommentFeed, Context, Discography,
    Loved, PeopleFeed, RailOf, ReleaseFeed, Session, Streamed, Waveform, NO_ACCOUNTS,
    NO_FILE_DELETION, NO_FOLDER_EDITS, NO_PINS, NO_PLAYLIST_COVERS, NO_PLAYLIST_FILES, NO_RADIO,
    NO_RELEASES, NO_SMART_PLAYLISTS, NO_TAG_EDITING,
};

/// What a request to the service can fail with, as the shell tells them
/// apart: a session the service no longer accepts, and everything else
/// as words.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    #[error("not authorized — the session may have expired")]
    Unauthorized,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What `F` can favourite: the three kinds the account keeps a list of.
/// A TIDAL mix is a playlist here, under its prefixed id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Favourable {
    Artist(String),
    Album(String),
    Playlist(String),
}

/// A service the shell can sign in to: sonora's own trait, under a name
/// of ours so the shell's state, which derives `Debug`, can print one.
pub trait Provider: MusicProvider {
    /// The lyrics the service keeps itself, asked beside the sources any
    /// track is. Built from this provider so that Spotify's shares its
    /// account: two would each refresh the one stored grant, and Spotify
    /// may then refuse the other's.
    fn own_lyrics(&self) -> Option<Arc<dyn music::LyricsProvider>> {
        None
    }

    /// Another provider on the sign-in this one keeps, for a service whose
    /// provider holds on to the session it opened: asked again, this one
    /// would only hand that session back.
    fn anew(&self) -> Option<Arc<dyn Provider>> {
        None
    }
}

impl Provider for spotify::SpotifyProvider {
    fn own_lyrics(&self) -> Option<Arc<dyn music::LyricsProvider>> {
        Some(Arc::new(spotify::SpotifyProvider::lyrics(self)))
    }

    fn anew(&self) -> Option<Arc<dyn Provider>> {
        Some(Arc::new(spotify::SpotifyProvider::from_env()))
    }
}

/// Subsonic's, Jellyfin's and Plex's read the sign-in sonora stored, and
/// answer only for the server's own tracks.
impl Provider for subsonic::SubsonicProvider {
    fn own_lyrics(&self) -> Option<Arc<dyn music::LyricsProvider>> {
        Some(Arc::new(subsonic::SubsonicLyrics::new()))
    }
}

impl Provider for jellyfin::JellyfinProvider {
    fn own_lyrics(&self) -> Option<Arc<dyn music::LyricsProvider>> {
        Some(Arc::new(jellyfin::JellyfinLyrics::new()))
    }
}

impl Provider for plex::PlexProvider {
    fn own_lyrics(&self) -> Option<Arc<dyn music::LyricsProvider>> {
        Some(Arc::new(plex::PlexLyrics::new()))
    }
}

/// sonora has no lyrics of TIDAL's, Apple Music's, Deezer's or SoundCloud's
/// own. A folder's and YouTube Music's, which need no sign-in, are among
/// the sources every track is asked.
impl Provider for tidal::TidalProvider {}
impl Provider for apple::AppleProvider {}
impl Provider for deezer::DeezerProvider {}
impl Provider for soundcloud::SoundCloudProvider {}
impl Provider for youtube::YouTubeProvider {}
impl Provider for local::LocalProvider {}

/// What a service has that sonora's `MusicApi` has no word for yet. Each
/// answers nothing by default, and the session then makes do with what
/// sonora gives: an adapter says only what its service adds, and goes the
/// day sonora says it itself.
#[async_trait::async_trait]
pub trait Extras: Send + Sync {
    /// The playlist a track's radio is, where the service keeps stations
    /// as playlists: what `F` saves on an open radio.
    async fn radio_playlist(&self, _track_id: &str) -> anyhow::Result<Option<String>> {
        Ok(None)
    }

    /// A larger picture of the `cover` of a track that is on no album,
    /// where its address names one.
    fn larger_cover(&self, _cover: &str) -> Option<String> {
        None
    }
}

/// A service that adds nothing.
struct NoExtras;

impl Extras for NoExtras {}

/// What the service with this slug adds, over its signed-in `api`.
fn extras_for(slug: &str, api: &Arc<dyn music::MusicApi>) -> Arc<dyn Extras> {
    match slug {
        "tidal" => Arc::new(tidal_extras::TidalExtras::new(Arc::clone(api))),
        "youtube" => Arc::new(youtube_extras::YouTubeExtras),
        _ => Arc::new(NoExtras),
    }
}

impl dyn Provider {
    /// What the screen calls the service: its own name, but for TIDAL,
    /// which writes itself in capitals and sonora does not.
    pub fn label(&self) -> &'static str {
        match self.slug() {
            "tidal" => "TIDAL",
            _ => self.name(),
        }
    }
}

/// The shell's state derives `Debug`; a provider prints as its name.
impl std::fmt::Debug for dyn Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The service the config names, signed out.
pub fn provider_for(config: &Config) -> anyhow::Result<Arc<dyn Provider>> {
    Ok(match config.provider.kind {
        ProviderKind::Tidal => Arc::new(tidal::TidalProvider::new()),
        ProviderKind::Subsonic => Arc::new(subsonic::SubsonicProvider::new()),
        ProviderKind::Jellyfin => Arc::new(jellyfin::JellyfinProvider::new()),
        ProviderKind::Plex => Arc::new(plex::PlexProvider::new()),
        ProviderKind::Spotify => Arc::new(spotify::SpotifyProvider::from_env()),
        ProviderKind::Apple => Arc::new(apple::AppleProvider::new()),
        ProviderKind::Deezer => Arc::new(deezer::DeezerProvider::new()),
        ProviderKind::Soundcloud => Arc::new(soundcloud::SoundCloudProvider::new()),
        ProviderKind::Youtube => Arc::new(youtube::YouTubeProvider::new()),
        ProviderKind::Local => Arc::new(local_files()),
    })
}

/// The service of the music folders. Its index and artwork go under this
/// app's own cache rather than sonora's, so the two never read each
/// other's files. Built, it has opened nothing yet.
fn local_files() -> local::LocalProvider {
    let dir = crate::config::paths::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("local");
    local::LocalProvider::new(
        dir.clone(),
        storage::Database::at(dir.join("state.sqlite")),
        storage::Cache::at(dir.join("cache.sqlite")),
    )
}

/// The address of the Subsonic server sonora keeps a sign-in to, whatever
/// the service in use.
pub fn kept_subsonic_server() -> Option<String> {
    subsonic::SubsonicProvider::new().location()
}

/// Reads the sign-ins sonora keeps to a Jellyfin and a Plex server, whatever
/// the service in use: sonora notes a server as the listener's own, to ask
/// for the pictures at its address, as it reads the sign-in, and the history
/// draws covers of a server this run may never open. A Subsonic one is read
/// by [`kept_subsonic_server`].
pub fn trust_kept_servers() {
    let _ = jellyfin::JellyfinProvider::new().location();
    let _ = plex::PlexProvider::new().location();
}

/// The services on a server of the listener's own whose covers name what
/// signs in to it, each by its slug, and whether sonora keeps a sign-in to
/// it.
pub fn cover_sign_ins() -> [(&'static str, bool); 2] {
    use music::MusicProvider as _;
    let subsonic = subsonic::SubsonicProvider::new();
    let plex = plex::PlexProvider::new();
    [
        (subsonic.slug(), subsonic.stored()),
        (plex.slug(), plex.stored()),
    ]
}

/// What plays an internet radio station, whatever the service: sonora's
/// engine of files and stations, which needs no sign-in.
pub fn station_engine() -> Option<Arc<dyn music::PlaybackFactory>> {
    use music::MusicProvider as _;
    local_files().playback_factory()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Spotify provider whose sign-in would be kept in a folder of the
    /// test's: `from_env`, and YouTube Music's `new`, name sonora's own
    /// folder, which moves the sign-ins an older Sonora left in the cache.
    pub(crate) fn spotify_away_from_home() -> spotify::SpotifyProvider {
        spotify::SpotifyProvider::new(spotify::AuthConfig {
            client_id: "test".into(),
            redirect_uri: "http://127.0.0.1:1/".into(),
            cache_dir: std::env::temp_dir().join("sonora-tui-test-spotify"),
        })
    }

    #[test]
    fn the_services_with_lyrics_of_their_own_hand_them_over_and_the_others_none() {
        let own = |provider: &dyn Provider| provider.own_lyrics().map(|l| l.name());
        assert_eq!(own(&spotify_away_from_home()), Some("Spotify"));
        assert_eq!(own(&subsonic::SubsonicProvider::new()), Some("Subsonic"));
        assert_eq!(own(&jellyfin::JellyfinProvider::new()), Some("Jellyfin"));
        assert_eq!(own(&plex::PlexProvider::new()), Some("Plex"));
        for none in [
            own(&tidal::TidalProvider::new()),
            own(&apple::AppleProvider::new()),
            own(&deezer::DeezerProvider::new()),
            own(&soundcloud::SoundCloudProvider::new()),
        ] {
            assert_eq!(none, None);
        }
    }

    /// Not on Windows, where building one reaches the user's own sign-ins.
    #[cfg(unix)]
    #[test]
    fn a_spotify_session_is_opened_again_by_another_provider_than_the_one_holding_it() {
        // That one gives back the session it opened, which was refused.
        let anew = spotify_away_from_home().anew();
        assert_eq!(anew.map(|provider| provider.slug()), Some("spotify"));
        assert!(tidal::TidalProvider::new().anew().is_none());
    }

    #[test]
    fn a_service_is_named_in_the_config_as_sonora_names_it() {
        for kind in ProviderKind::ALL {
            let mut config = Config::default();
            config.provider.kind = kind;
            let provider: Arc<dyn Provider> = match kind {
                ProviderKind::Spotify => Arc::new(spotify_away_from_home()),
                _ => provider_for(&config).unwrap(),
            };
            assert_eq!(ProviderKind::of_slug(provider.kind()), Some(kind));
        }
        assert_eq!(ProviderKind::of_slug("sample"), None);
    }

    #[test]
    fn soundcloud_is_a_service_the_config_can_name() {
        let config: Config =
            toml::from_str("[provider]\nkind = \"soundcloud\"").expect("a service of the config's");
        let provider = provider_for(&config).unwrap();
        assert_eq!(provider.label(), "SoundCloud");
        assert_eq!(
            ProviderKind::of_slug(provider.kind()),
            Some(ProviderKind::Soundcloud),
            "among the services Settings steps through"
        );
        assert!(
            provider.web_sign_in().is_some(),
            "signed in to on its own page, in a window"
        );
    }

    #[test]
    fn the_service_the_config_names_is_the_one_built() {
        let mut config = Config::default();
        config.provider.kind = ProviderKind::Plex;
        let provider = provider_for(&config).unwrap();
        assert_eq!(provider.label(), "Plex");
    }
}
