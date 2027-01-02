use std::path::PathBuf;

use toml_edit::{Item, TableLike};

pub mod log;

pub mod paths {
    use std::path::PathBuf;

    fn project() -> Option<directories::ProjectDirs> {
        let dirs = directories::ProjectDirs::from("", "", "sonora-tui")?;
        // The app was ratidal until it outgrew TIDAL. A config, a session
        // and a cache from then are moved under the new name once, on the
        // first start that finds them and nothing new; a rename across
        // directories on one disk, so nothing is copied.
        if let Some(old) = directories::ProjectDirs::from("", "", "ratidal") {
            for (from, to) in [
                (old.config_dir(), dirs.config_dir()),
                (old.cache_dir(), dirs.cache_dir()),
            ] {
                if from.exists() && !to.exists() {
                    let _ = to.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::rename(from, to);
                }
            }
        }
        Some(dirs)
    }

    pub fn config_file() -> Option<PathBuf> {
        project().map(|p| p.config_dir().join("config.toml"))
    }

    /// The session token, kept beside the config rather than in a separate
    /// data directory. Two locations for a handful of files is a thing to
    /// explain and a thing to get wrong; one is neither.
    pub fn token_file() -> Option<PathBuf> {
        project().map(|p| p.config_dir().join("token.json"))
    }

    /// What the app keeps between starts on its own account, beside the
    /// token for the same reason.
    pub fn state_file() -> Option<PathBuf> {
        project().map(|p| p.config_dir().join("state.json"))
    }

    /// How often each song was played, beside the token too: unlike what is
    /// in the cache, nothing can tell it again.
    pub fn plays_file() -> Option<PathBuf> {
        project().map(|p| p.config_dir().join("plays.json"))
    }

    /// The scrobbling accounts, beside the token for the same reason.
    pub fn scrobble_file() -> Option<PathBuf> {
        project().map(|p| p.config_dir().join("scrobble.json"))
    }

    /// The listens the scrobbling services have yet to take, beside their
    /// accounts: they outlive a run that could not send them.
    pub fn scrobble_backlog_file() -> Option<PathBuf> {
        project().map(|p| p.config_dir().join("scrobble-backlog.json"))
    }

    /// Where the token used to live. Only for migrating it forward on the
    /// first run after the move — a user who is signed in should not be
    /// signed out by a change to where a file sits.
    pub fn legacy_token_file() -> Option<PathBuf> {
        project().map(|p| p.data_dir().join("token.json"))
    }

    pub fn cache_dir() -> Option<PathBuf> {
        project().map(|p| p.cache_dir().to_path_buf())
    }

    /// What was played, in the cache: it fills again as songs are heard.
    pub fn history_file() -> Option<PathBuf> {
        cache_dir().map(|dir| dir.join("history.json"))
    }

    /// What the files of the queues are named after, one an account, each
    /// with where the music was in it, beside the history.
    pub fn queue_file() -> Option<PathBuf> {
        cache_dir().map(|dir| dir.join("queue.json"))
    }

    /// The user's own folder for files that last as long as the session,
    /// where the system keeps one: `$XDG_RUNTIME_DIR` on Linux, none on
    /// macOS and Windows.
    pub fn runtime_dir() -> Option<PathBuf> {
        project().and_then(|p| p.runtime_dir().map(std::path::Path::to_path_buf))
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Config {
    pub audio: AudioConfig,
    pub ui: UiConfig,
    pub playback: PlaybackConfig,
    /// Which service the app signs in to. TIDAL unless said otherwise.
    pub provider: ProviderConfig,
    /// A Subsonic or Navidrome server, for `provider.kind = "subsonic"`.
    pub subsonic: ServerConfig,
    /// A Jellyfin server, for `provider.kind = "jellyfin"`.
    pub jellyfin: ServerConfig,
    /// Where listens are reported. Nothing, unless a service is named.
    pub scrobble: ScrobbleConfig,
    /// The folders to read, for `provider.kind = "local"`.
    pub local: LocalConfig,
    /// What is playing, on a Discord profile. Off until an application is
    /// named.
    pub discord: DiscordConfig,
    /// How the services are reached. Directly, unless a proxy is named.
    pub network: NetworkConfig,
    /// The server Sonora Sessions go through: Sonora's own, unless another
    /// is named.
    pub sessions: SessionsConfig,
    /// How lyrics in another writing system are read.
    pub lyrics: LyricsConfig,
    /// Rebound keys, as `action = "key"`. Empty is the normal case, and the
    /// defaults are in `shell::keymap::ACTIONS`.
    #[serde(default)]
    pub keys: std::collections::HashMap<String, String>,
}

/// Which service this is a client of.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    #[default]
    Tidal,
    /// A Subsonic-compatible server: Navidrome, Gonic, Airsonic and the
    /// like, through sonora's `music` crate.
    Subsonic,
    /// A Jellyfin server's music libraries.
    Jellyfin,
    /// A Plex Media Server's music library: approved on plex.tv in the
    /// browser, then a server and a library of the account picked.
    Plex,
    /// Spotify Premium: authorised in the browser, which calls back to a
    /// port the provider listens on.
    Spotify,
    /// Apple Music: the `Cookie` header of a signed-in music.apple.com tab,
    /// pasted on the login screen. Playback needs the Widevine module.
    Apple,
    /// Deezer: the `arl` cookie of a signed-in deezer.com tab, pasted on
    /// the login screen.
    Deezer,
    /// SoundCloud: signed in to on soundcloud.com in a window, or the
    /// `Cookie` header of a signed-in tab pasted on the login screen.
    Soundcloud,
    /// YouTube Music: as a guest, or with the `Cookie` header of a signed-in
    /// music.youtube.com tab pasted on the login screen.
    Youtube,
    /// Your own files, from the folders `[local]` names. Scanned at each
    /// start, from an index kept between runs.
    Local,
}

impl ProviderKind {
    /// Every service, in the order the Settings row steps through them.
    pub const ALL: [ProviderKind; 10] = [
        ProviderKind::Tidal,
        ProviderKind::Spotify,
        ProviderKind::Apple,
        ProviderKind::Deezer,
        ProviderKind::Soundcloud,
        ProviderKind::Youtube,
        ProviderKind::Subsonic,
        ProviderKind::Jellyfin,
        ProviderKind::Plex,
        ProviderKind::Local,
    ];

    /// What the service is called on screen.
    pub fn label(self) -> &'static str {
        self.names()[0]
    }

    /// What the config calls the service, which is what sonora calls it.
    pub fn slug(self) -> &'static str {
        self.names()[1]
    }

    /// The service sonora calls `slug`, if the config has a name for it.
    pub fn of_slug(slug: &str) -> Option<ProviderKind> {
        Self::ALL.into_iter().find(|kind| kind.slug() == slug)
    }

    fn names(self) -> [&'static str; 2] {
        match self {
            ProviderKind::Tidal => ["TIDAL", "tidal"],
            ProviderKind::Spotify => ["Spotify", "spotify"],
            ProviderKind::Apple => ["Apple Music", "apple"],
            ProviderKind::Deezer => ["Deezer", "deezer"],
            ProviderKind::Soundcloud => ["SoundCloud", "soundcloud"],
            ProviderKind::Youtube => ["YouTube Music", "youtube"],
            ProviderKind::Subsonic => ["Subsonic server", "subsonic"],
            ProviderKind::Jellyfin => ["Jellyfin", "jellyfin"],
            ProviderKind::Plex => ["Plex", "plex"],
            ProviderKind::Local => ["Local files", "local"],
        }
    }

    /// The listener's own server this service runs on, when it is one:
    /// signed in to with its address, a user and a password.
    pub fn server(self) -> Option<Server> {
        match self {
            ProviderKind::Subsonic => Some(Server::Subsonic),
            ProviderKind::Jellyfin => Some(Server::Jellyfin),
            _ => None,
        }
    }

    /// Whether it runs on people's own servers, where the id of a song on
    /// one is another song's on the next, or none's. Plex does too, though
    /// it is signed in to without an address.
    pub fn own_server(self) -> bool {
        matches!(self, Self::Subsonic | Self::Jellyfin | Self::Plex)
    }
}

/// A service on the listener's own server, each with its own section of
/// the config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Server {
    Subsonic,
    Jellyfin,
}

impl Server {
    /// The service's own name, which its section of Settings goes under.
    pub fn name(self) -> &'static str {
        self.labels()[0]
    }

    /// What its address and its user are called in Settings.
    pub fn address_label(self) -> &'static str {
        self.labels()[1]
    }

    pub fn user_label(self) -> &'static str {
        self.labels()[2]
    }

    fn labels(self) -> [&'static str; 3] {
        match self {
            Server::Subsonic => ["Subsonic", "Subsonic server", "Subsonic user"],
            Server::Jellyfin => ["Jellyfin", "Jellyfin server", "Jellyfin user"],
        }
    }
}

impl Config {
    /// Where `server` is and who signs in to it.
    pub fn server(&self, server: Server) -> &ServerConfig {
        match server {
            Server::Subsonic => &self.subsonic,
            Server::Jellyfin => &self.jellyfin,
        }
    }

    pub fn server_mut(&mut self, server: Server) -> &mut ServerConfig {
        match server {
            Server::Subsonic => &mut self.subsonic,
            Server::Jellyfin => &mut self.jellyfin,
        }
    }
}

/// Discord Rich Presence. The name shown beside the track is the
/// application's, so it takes one of the user's own, registered at
/// discord.com/developers; empty means off.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DiscordConfig {
    pub application_id: String,
    /// What the status is called after "Listening to".
    pub name: DiscordName,
    /// What Discord's member list shows of the status: the name above, the
    /// track's artists or its title. The profile card is the same
    /// whichever is picked.
    pub display: DiscordDisplay,
    /// Whether the status stays up while the track is paused. Off by
    /// default, as in Sonora.
    pub show_paused: bool,
    /// Whether the status leaves the song out and says only that music
    /// plays.
    pub hide_details: bool,
    /// The small picture on the cover.
    pub badge: DiscordBadge,
    /// Whether a button opens the song on the service it came from.
    pub service_button: bool,
    /// Whether a button opens sonora-tui's page.
    pub app_button: bool,
    /// Whether the album is named on the line under the artists. On by
    /// default, as in Sonora.
    pub show_album: bool,
    /// Whether what a file's tags say of it, its artist, its album and the
    /// MusicBrainz release they name, may go to public catalogues, to find
    /// the status a cover. On by default, as in Sonora.
    pub local_artwork: bool,
}

impl Default for DiscordConfig {
    fn default() -> Self {
        Self {
            application_id: String::new(),
            name: DiscordName::default(),
            display: DiscordDisplay::default(),
            show_paused: false,
            hide_details: false,
            badge: DiscordBadge::default(),
            service_button: true,
            app_button: true,
            show_album: true,
            local_artwork: true,
        }
    }
}

/// What the Discord status is called after "Listening to", as Sonora's
/// Status name setting offers: the application's own name, which is
/// Sonora's there and the one registered for this here, or what is
/// playing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiscordName {
    #[default]
    App,
    Service,
    Music,
    Title,
    Artist,
    AlbumArtist,
    ArtistTitle,
}

/// What Discord's member list shows of the status, as Sonora's Member
/// list setting offers it: the name set by `DiscordName`, the track's
/// artists or its title. The profile card is the same whichever is
/// picked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiscordDisplay {
    #[default]
    Name,
    Artist,
    Title,
}

impl DiscordDisplay {
    pub const ALL: [Self; 3] = [Self::Name, Self::Artist, Self::Title];

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Status name",
            Self::Artist => "Artist",
            Self::Title => "Title",
        }
    }
}

/// The small picture on the Discord status's cover, as Sonora's badge
/// offers it. The service's icon and the application's are images the
/// listener uploads to their Discord application under the service's slug
/// or `sonora-tui`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiscordBadge {
    #[default]
    Off,
    Service,
    Artist,
    App,
}

impl DiscordBadge {
    pub const ALL: [Self; 4] = [Self::Service, Self::Artist, Self::App, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Service => "Service",
            Self::Artist => "Artist's picture",
            Self::App => "sonora-tui",
        }
    }
}

impl DiscordName {
    pub const ALL: [Self; 7] = [
        Self::App,
        Self::Service,
        Self::Music,
        Self::Title,
        Self::Artist,
        Self::AlbumArtist,
        Self::ArtistTitle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::App => "Application",
            Self::Service => "Service",
            Self::Music => "Music",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::AlbumArtist => "Album artist",
            Self::ArtistTitle => "Artist - Title",
        }
    }

    /// Whether this name says which track is playing, so hidden details
    /// must not let it through.
    pub fn names_track(self) -> bool {
        match self {
            Self::App | Self::Service | Self::Music => false,
            Self::Title | Self::Artist | Self::AlbumArtist | Self::ArtistTitle => true,
        }
    }
}

/// Which lyrics are shown where the sources have several, as Sonora's
/// Prioritize offers it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LyricsFirst {
    #[default]
    WordSynced,
    Duets,
    SourceOrder,
}

impl LyricsFirst {
    pub const ALL: [Self; 3] = [Self::SourceOrder, Self::WordSynced, Self::Duets];

    pub fn label(self) -> &'static str {
        match self {
            Self::WordSynced => "Word-synced",
            Self::Duets => "Duets",
            Self::SourceOrder => "Source order",
        }
    }

    /// As sonora's ranking takes it.
    pub fn preference(self) -> lyrics::Preference {
        match self {
            Self::WordSynced => lyrics::Preference::WordSynced,
            Self::Duets => lyrics::Preference::Duets,
            Self::SourceOrder => lyrics::Preference::SourceOrder,
        }
    }
}

/// Which lyrics are shown, and how those in another writing system are
/// read, as Sonora's Lyrics settings have it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LyricsConfig {
    /// The kind of lyrics that goes ahead of the others, whatever source
    /// has them.
    pub prefer: LyricsFirst,
    /// Whether a line in one of the writing systems picked is drawn with
    /// how it is read in Latin letters. On by default, as in Sonora.
    pub romanized: bool,
    /// Whether the romanisation is the line, and the original stands under
    /// it.
    pub romanized_first: bool,
    /// The writing systems romanised: Japanese, Chinese and Korean unless
    /// said otherwise, as in Sonora, whose own table this is.
    pub romanization: logic::lyrics::sources::RomanizationScripts,
}

impl Default for LyricsConfig {
    fn default() -> Self {
        Self {
            prefer: LyricsFirst::default(),
            romanized: true,
            romanized_first: false,
            romanization: Default::default(),
        }
    }
}

impl LyricsConfig {
    /// How the listener reads a sheet: with the romanisation of the
    /// writing systems picked, of none while it is off.
    pub fn reading(&self) -> lyrics::romanize::Reading {
        lyrics::romanize::Reading {
            scripts: match self.romanized {
                true => self.romanization.scripts(),
                false => lyrics::romanize::Scripts::NONE,
            },
            romanized_first: self.romanized_first,
        }
    }
}

/// A Sonora Sessions server of the listener's own, as `wss://host`;
/// empty means Sonora's.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SessionsConfig {
    pub server: String,
}

/// A proxy the requests to the services go through; empty means none.
///
/// sonora builds its own HTTP clients and takes no proxy, so the one way to
/// give them this is the environment reqwest reads when a client is built:
/// `main` calls [`NetworkConfig::name_in_environment`] before anything else
/// runs. That is also why a change is only picked up at the next start.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub proxy: String,
    /// What is reached without the proxy, as `NO_PROXY` is written; absent
    /// means [`DIRECT`], and empty that nothing is exempt.
    pub no_proxy: Option<String>,
}

/// What reqwest reads its proxy from. All three, so that one already set
/// for a single scheme does not win over the config.
const PROXY_VARIABLES: [&str; 3] = ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"];

/// What stays off the proxy: this machine and the private ranges, where a
/// Subsonic, Jellyfin or Maloja server of the listener's own is, and which
/// a proxy elsewhere could not reach. Set over any `NO_PROXY` inherited, so
/// that nothing else is exempt without the config saying so: `no_proxy`
/// there replaces this list.
const DIRECT: &str = "localhost,127.0.0.0/8,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16";

/// The schemes reqwest connects through.
const PROXY_SCHEMES: [&str; 6] = ["socks5h", "socks5", "socks4a", "socks4", "http", "https"];

/// Said without the address, which may hold a password and would follow
/// the message to the status bar and the log.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("that is not a proxy address: write it as socks5h://host:port, or with socks5, socks4a, socks4, http or https")]
pub struct NotAProxy;

impl NetworkConfig {
    /// The proxy to go through, if one is named, as reqwest takes it.
    ///
    /// An address reqwest cannot use is an error rather than no proxy:
    /// reqwest skips one in silence, and the requests would then leave
    /// directly from a machine whose owner asked for the opposite. For the
    /// same reason what comes back is the address parsed and written out
    /// again, not the text typed: reqwest reads the variable more strictly
    /// than `Url` does, and would skip `SOCKS5H://...` or a password with
    /// a `^` in it as typed.
    pub fn proxy(&self) -> Result<Option<String>, NotAProxy> {
        let address = self.proxy.trim();
        if address.is_empty() {
            return Ok(None);
        }
        reqwest::Url::parse(address)
            .ok()
            .filter(|url| PROXY_SCHEMES.contains(&url.scheme()) && url.has_host())
            .map(|url| Some(url.into()))
            .ok_or(NotAProxy)
    }

    /// The address as a row may draw it: with the password, if it has one,
    /// as dots.
    pub fn proxy_shown(&self) -> String {
        let address = self.proxy.trim();
        let hidden = address.rsplit_once('@').and_then(|(before, host)| {
            let (scheme, credentials) = before.split_once("://")?;
            let (user, _password) = credentials.split_once(':')?;
            Some(format!("{scheme}://{user}:\u{2022}\u{2022}\u{2022}@{host}"))
        });
        hidden.unwrap_or_else(|| address.to_owned())
    }

    /// Names the proxy in this process's environment, for every client
    /// built from here on. To be called while the process has one thread:
    /// the environment is not safe to change under another that reads it.
    pub fn name_in_environment(&self) -> Result<(), NotAProxy> {
        let Some(proxy) = self.proxy()? else {
            return Ok(());
        };
        for variable in PROXY_VARIABLES {
            std::env::set_var(variable, &proxy);
        }
        std::env::set_var("NO_PROXY", self.no_proxy.as_deref().unwrap_or(DIRECT));
        Ok(())
    }
}

/// A client for the requests this app makes itself, the lyrics among them;
/// a picture goes through [`picture`]. It checks certificates with sonora's
/// one shared verifier, so the system's roots are read once rather than by
/// each client built, and it is built afresh, since reqwest reads the proxy
/// settings as a client is built. reqwest is built without a TLS provider
/// of its own and panics when none is installed: this installs the app's
/// first, which `main` has already done and a test has not.
pub fn http() -> reqwest::Client {
    install_tls_provider();
    music::tls::builder().build().unwrap_or_default()
}

/// The most that is read of a picture, which is what sonora reads of one:
/// the scan of a cover can weigh tens of megabytes.
pub(crate) const LARGEST_PICTURE: usize = 32 * 1024 * 1024;

/// The picture at `url`, as it came, or nothing when it cannot be had in
/// `wait`, is a server's word that it has none (YouTube says so with a
/// picture of its own), is larger than [`LARGEST_PICTURE`] or is not where a picture may
/// be asked for.
///
/// A server, or another member of a Session, chooses the address. sonora
/// asks for it: of any machine where the listener signed in to it, and of
/// public addresses alone anywhere else, at each redirect as well. What
/// comes is counted as it is read, once unpacked: a few kilobytes of a
/// compressed answer can hold gigabytes, and fill the memory long before the
/// wait is over.
pub(crate) async fn picture(url: &str, wait: std::time::Duration) -> Option<Vec<u8>> {
    // Sends nothing: it writes the request, with the name and password of an
    // address in the header a server behind a gate reads them from.
    static WRITER: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(http);
    let request = WRITER.get(url).build().ok()?;
    let read = async {
        let mut answer = music::picture::send(request).await.ok()?;
        if !answer.status().is_success() {
            return None;
        }
        let mut picture = Vec::new();
        while let Some(chunk) = answer.chunk().await.ok()? {
            if picture.len() + chunk.len() > LARGEST_PICTURE {
                return None;
            }
            picture.extend_from_slice(&chunk);
        }
        Some(picture)
    };
    tokio::time::timeout(wait, read).await.ok()?
}

/// Chooses the TLS crypto provider every connection of the process goes
/// through, sonora's included: aws-lc-rs, which offers post-quantum key
/// exchange first. Done once, before any client is built; a second call
/// changes nothing.
pub fn install_tls_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// The folders the local-files provider reads, and how it writes tags.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LocalConfig {
    /// `~` stands for the home directory, as it does in the shell, before
    /// either `/` or `\`.
    pub folders: Vec<String>,
    /// Where an older version kept the box under the tag form, read once
    /// into the state and never written: see [`crate::state::State`].
    #[serde(skip_serializing)]
    pub(crate) keep_tag_dates: bool,
}

impl LocalConfig {
    /// The folders as paths, `~` expanded. Blank entries are skipped, and so
    /// is a folder that another on the list holds or repeats: sonora reads
    /// each to its end, and would list the songs of both twice. Their names
    /// alone say so: a disk asked here would hold up the keys where it is a
    /// network one that no longer answers. One that a link leads to as well
    /// is still read twice.
    pub fn folders(&self) -> Vec<PathBuf> {
        let within = |folder: &std::path::Path, other: &std::path::Path| {
            let up = std::path::Component::ParentDir;
            folder.starts_with(other) && !folder.components().any(|part| part == up)
        };
        let typed = self.folders.iter().map(|f| f.trim());
        let mut read: Vec<PathBuf> = Vec::new();
        for folder in typed.filter(|f| !f.is_empty()).map(home_path) {
            if !read.iter().any(|held| within(&folder, held)) {
                read.retain(|held| !within(held, &folder));
                read.push(folder);
            }
        }
        read
    }
}

/// A path as typed, `~` standing for the home folder: `~\` too, as a
/// Windows user writes the same thing.
pub fn home_path(typed: &str) -> PathBuf {
    let home = std::env::home_dir();
    match (
        typed
            .strip_prefix('~')
            .and_then(|r| r.strip_prefix(['/', '\\'])),
        &home,
    ) {
        (Some(rest), Some(home)) => home.join(rest),
        _ if typed == "~" => home.unwrap_or_else(|| PathBuf::from(typed)),
        _ => PathBuf::from(typed),
    }
}

/// Why `typed` cannot go on the list of music folders, if it cannot: the
/// library would be read without it and nothing said, at once, or from the
/// next start where it is only found from the folder the app is started in.
pub fn check_folder(typed: &str) -> Result<(), String> {
    let path = home_path(typed);
    if path.is_relative() {
        return Err(format!("{typed}: type the whole path, or one from ~/"));
    }
    if !path.is_dir() {
        return Err(format!("{typed} is not a folder"));
    }
    Ok(())
}

/// The scrobbling services to report listens to, each with what it needs
/// to link. The accounts they link to are kept beside the token, not here.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ScrobbleConfig {
    /// Last.fm: the browser approves the account at the first start. With
    /// no key it is linked as Sonora links it, which needs none; a key and
    /// secret of your own from last.fm/api/account/create are used instead.
    pub lastfm: Option<ApiKeys>,
    /// Libre.fm: nothing to create. The browser approves the account at
    /// the first start.
    pub librefm: bool,
    /// ListenBrainz: the user token from listenbrainz.org/settings.
    pub listenbrainz: Option<String>,
    /// A ListenBrainz server of your own, or multi-scrobbler, to send the
    /// listens to instead of listenbrainz.org.
    pub listenbrainz_server: Option<String>,
    /// Maloja: the server and one of its API keys.
    pub maloja: Option<MalojaConfig>,
    /// teal.fm: the account's handle and an app password, which sonora
    /// signs in to the account's own server with.
    pub tealfm: Option<TealfmConfig>,
    /// The services whose plays stay out of the scrobblers, by the name
    /// `provider.kind` takes: one that scrobbles to Last.fm itself would
    /// count each listen twice. The service still hears what it plays, and
    /// local files always go.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub skip_providers: std::collections::BTreeSet<ProviderKind>,
    /// The services a track is loved on once it is made a favourite here,
    /// and no longer once it is taken out. None unless named: scrobbling
    /// to one does not share the favourites with it.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub favourites: std::collections::BTreeSet<LovedTracks>,
    /// The percent of a track that has to play before it scrobbles, from
    /// 50 to 100. Unset, half. A whole number outside that range is held
    /// within it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<i64>,
    /// Whether four minutes of listening scrobble a track however long it
    /// is. Unset, they do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub four_minutes: Option<bool>,
}

impl ScrobbleConfig {
    /// The favourites are no longer shared with the service `id`: its
    /// account is taken out or changed, and the next may be someone else's.
    pub fn keep_favourites_from(&mut self, id: &str) {
        self.favourites.retain(|service| service.id() != id);
    }
}

/// A scrobbling service that keeps the tracks its listener loves.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum LovedTracks {
    Lastfm,
    Librefm,
    Listenbrainz,
}

impl LovedTracks {
    /// The service by the id sonora's `scrobble` crate gives it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Lastfm => "lastfm",
            Self::Librefm => "librefm",
            Self::Listenbrainz => "listenbrainz",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ApiKeys {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub secret: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MalojaConfig {
    pub url: String,
    pub key: String,
}

/// An app password rather than the account's own: it can be revoked alone,
/// and it is what sits in this file.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TealfmConfig {
    /// `alice.bsky.social`, or the account's DID.
    pub handle: String,
    pub password: String,
}

/// Where a Subsonic or Jellyfin server is and who signs in. The password
/// is asked for on the login screen and kept by the provider's own
/// credential store, never written here.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// `https://music.example.org`, scheme optional.
    pub server: String,
    pub username: String,
    /// Whether each of the two was emptied in Settings since the last
    /// sign-in, to be asked for at the next one. Never in the file.
    #[serde(skip)]
    pub server_emptied: bool,
    #[serde(skip)]
    pub username_emptied: bool,
}

impl ServerConfig {
    /// Whether `location`, the address a provider keeps its sign-in under,
    /// is this server.
    pub fn is_at(&self, location: &str) -> bool {
        !self.server.trim().is_empty() && same_address(&self.server, location)
    }

    /// Whether the sign-in a provider keeps, `username`'s at `location`, is
    /// to the account named here. What was never filled in goes with
    /// whichever is kept: a sign-in by Quick Connect, or made in the Sonora
    /// app, writes no name in the config.
    pub fn is_account(&self, location: &str, username: &str) -> bool {
        let any = |named: &str, emptied: bool| named.trim().is_empty() && !emptied;
        let same_user = self.username.trim().eq_ignore_ascii_case(username);
        (any(&self.server, self.server_emptied) || self.is_at(location))
            && (any(&self.username, self.username_emptied) || same_user)
    }
}

/// Whether `named`, an address as the config writes it, is `kept`, the one
/// sonora keeps an account under: a trailing slash and the case aside, and
/// the scheme where the config names none, since sonora adds one. A scheme
/// it does name has to be the one kept, or a server moved from http to
/// https would go on being sent the password or the token in clear.
pub fn same_address(named: &str, kept: &str) -> bool {
    let plain = |address: &str| address.trim().trim_end_matches('/').to_lowercase();
    let (named, kept) = (plain(named), plain(kept));
    match kept.split_once("://") {
        Some((_, bare)) if !named.contains("://") => named == bare,
        _ => named == kept,
    }
}

/// Whether two sign-ins were to the same server, by where each says it was:
/// an address, or a name on Plex. The scheme is nothing to go by here: moved
/// from http to https, a server still knows its songs by the same ids. At
/// another host or port it is taken for another one, as when its address is
/// changed in Settings: nothing says that it is not.
pub fn same_server(one: &str, other: &str) -> bool {
    let bare = one.split_once("://").map_or(one, |(_, bare)| bare);
    same_address(bare, other)
}

/// What may be played, and what happens when the queue ends.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PlaybackConfig {
    /// Whether to keep playing something similar when the queue runs out.
    ///
    /// On by default, as TIDAL, Spotify and Apple Music have it: the music
    /// carrying on is what a player does, and stopping at the end of the
    /// album is the choice.
    pub autoplay: bool,
    /// Whether tracks marked explicit can be played. On, as TIDAL has it --
    /// turning it off is a choice, not a default.
    pub explicit: bool,
    /// Whether songs the service marks as made by AI may come up in the
    /// queue, the radios and autoplay. On, as Sonora has it -- turning it
    /// off is a choice, not a default; a song started by hand plays.
    pub ai: bool,
    /// Whether the sections SponsorBlock's listeners marked as sponsors,
    /// self-promotion or talk are jumped over, on YouTube Music. Off, as
    /// Sonora has it: each video played is looked up on sponsor.ajay.app.
    pub sponsorblock: bool,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            autoplay: true,
            explicit: true,
            ai: true,
            sponsorblock: false,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UiConfig {
    /// Whether to use nerd-font glyphs for the icons.
    ///
    /// On by default, and turned off by hand rather than detected. A
    /// terminal does not say what font it is using, and the glyphs cannot
    /// be measured either: nerd fonts set the x-advance of every glyph to
    /// one cell, which is also what a font without them advances when it
    /// draws a replacement box. So one of the two has to be assumed, and a
    /// terminal set up for a program like this one mostly has the font.
    ///
    /// The Settings row draws the glyphs beside the value, so whoever sees
    /// empty boxes is one keypress from the plain set.
    pub nerd_font: bool,
    /// Whether to draw covers as half blocks rather than as real images.
    ///
    /// Off by default: a terminal that speaks an image protocol should use
    /// it. On for a terminal that answers the capability query saying it
    /// speaks one and then draws it wrong -- WezTerm 20240203 puts the
    /// first row's covers somewhere other than where it was told, leaving
    /// that row blank while every row below it is fine. Half blocks go
    /// through the ordinary diff, so a terminal that cannot be trusted with
    /// images still draws a correct page.
    ///
    /// Read once at startup: the protocol is probed before the terminal is
    /// put into raw mode, so this takes effect at the next start.
    pub halfblocks: bool,
    /// Where an older version kept what `v` toggles, read once into the
    /// state and never written: see [`crate::state::State`].
    #[serde(skip_serializing)]
    pub(crate) list_view: bool,
    /// Whether the desktop is notified when the track changes. Off by
    /// default: a notification nobody asked for is the kind that gets a
    /// program muted.
    pub notifications: bool,
    /// Which set of colours to draw with: "default" or "catppuccin".
    ///
    /// A name rather than a table, so the common case is one word. The
    /// colours themselves can still be set one by one below, and those win
    /// over whichever theme is named.
    pub theme: String,
    /// Whether the system's accent colour takes the place of the theme's,
    /// and of one set by hand below. Off by default, as in Sonora.
    pub system_accent: bool,
    /// Colours set by hand, as `name = "#rrggbb"`.
    ///
    /// Each overrides that one colour of the named theme and leaves the
    /// rest, so a palette can be nudged without restating all eleven. An
    /// unknown name or an unreadable colour is reported and ignored rather
    /// than replacing the theme with something half-applied.
    #[serde(default)]
    pub colors: std::collections::HashMap<String, String>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            nerd_font: true,
            halfblocks: false,
            list_view: false,
            notifications: false,
            theme: String::new(),
            system_accent: false,
            colors: std::collections::HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub quality: String,
    /// Output level, 0.0 to 1.0. Applied to the sink rather than to the
    /// samples, so turning it down costs nothing in fidelity at 1.0.
    pub volume: f32,
    /// Bring every track to one level, from what the service measured: a
    /// quiet record is raised, a loud one brought down. Off by default,
    /// so the stream reaches the output as it was delivered.
    pub normalisation: bool,
    /// Line the next track up behind the one playing, so the join has no
    /// gap. On by default, as every player has it.
    pub gapless: bool,
    /// An equaliser preset by name -- `flat`, `rock`, `bass-boost`,
    /// `vocal`... -- or `off`, which leaves the signal alone.
    pub equalizer: String,
    /// While the equaliser is on, turn the peaks a boost takes over full
    /// scale down instead of letting them clip. Off by default, as in
    /// Sonora.
    pub limiter: bool,
    /// The output to play on, by the id `music::output::devices` gives it,
    /// or empty for the system's default. A direct one is played on past
    /// the sound server, taken from every other app: bit-perfect.
    pub output: String,
    /// On a direct output, run the device at each track's own sample rate,
    /// so nothing resamples it on the way to the DAC.
    pub match_rate: bool,
}

impl AudioConfig {
    /// The configured quality, or the default when the file names one this
    /// build does not know.
    ///
    /// A typo must not silently drop the stream to AAC, and it must not stop
    /// the app either: an unreadable value falls back to the best tier and
    /// says so in the log.
    pub fn quality(&self) -> crate::domain::Quality {
        match self.quality.parse() {
            Ok(q) => q,
            Err(e) => {
                tracing::warn!("{e}; using the default");
                crate::domain::Quality::HiResLossless
            }
        }
    }

    pub fn set_quality(&mut self, q: crate::domain::Quality) {
        self.quality = q.as_param().to_string();
    }
}

impl Default for AudioConfig {
    fn default() -> Self {
        // The best there is: each service serves what the account holds
        // at or below it.
        Self {
            quality: "HI_RES_LOSSLESS".into(),
            volume: 1.0,
            normalisation: false,
            gapless: true,
            equalizer: "off".into(),
            limiter: false,
            output: String::new(),
            match_rate: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not determine a config directory for this platform")]
    NoConfigDir,
    #[error("reading {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("writing {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not valid TOML: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    /// The same, met as a setting is saved: said in the status line and in
    /// the log, so without the line the parser quotes, as it may hold a
    /// password.
    #[error("line {line} of config.toml is not valid TOML")]
    Broken { line: usize },
}

impl Config {
    /// Load the config, creating it with defaults on first run.
    pub fn load() -> Result<Self, ConfigError> {
        let path = paths::config_file().ok_or(ConfigError::NoConfigDir)?;

        // Written as any later save is, so a secret typed into it by hand is
        // not readable by every account on the machine.
        if !path.exists() {
            let config = Self::default();
            config.save_to(&path)?;
            return Ok(config);
        }

        let text = std::fs::read_to_string(&path).map_err(|source| ConfigError::Read {
            path: path.clone(),
            source,
        })?;
        toml::from_str(&text).map_err(|source| ConfigError::Parse { path, source })
    }

    /// Write the whole config to `path`, as the first start does.
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), ConfigError> {
        write_config(path, &self.text())
    }

    /// Write to the file at `path` what changed since `was`, the config as
    /// that file last had it, so a setting changed in the app is still set
    /// on the next run. The rest of the file stays as it is: its comments,
    /// the keys this version does not know, the lines edited since. One
    /// left broken by hand is not written at all, as in Sonora.
    pub fn save_over(&self, was: &Config, path: &std::path::Path) -> Result<(), ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return self.save_to(path),
            read => read.map_err(|source| ConfigError::Read {
                path: path.into(),
                source,
            })?,
        };
        let parsed = text.parse::<toml_edit::DocumentMut>();
        let mut file = parsed.map_err(|e| {
            let before = text.bytes().take(e.span().map_or(0, |span| span.start));
            let line = 1 + before.filter(|byte| *byte == b'\n').count();
            ConfigError::Broken { line }
        })?;
        put_changes(file.as_table_mut(), &was.table(), &self.table());
        write_config(path, &file.to_string())
    }

    fn text(&self) -> String {
        toml::to_string_pretty(self)
            .expect("Config serializes; it has no maps with non-string keys")
    }

    /// The config as a file spells it: taken from the struct itself, a
    /// volume of 0.55 is 0.550000011920929.
    fn table(&self) -> toml::Table {
        self.text().parse().expect("read back as it is written")
    }
}

/// Puts in `file` what `now` has different from `was`, and leaves the rest
/// of it as it is written.
fn put_changes(file: &mut dyn TableLike, was: &toml::Table, now: &toml::Table) {
    for key in was.keys().filter(|key| !now.contains_key(key.as_str())) {
        file.remove(key);
    }
    for (key, value) in now {
        let was = was.get(key);
        match value.as_table() {
            _ if was == Some(value) => {}
            None => put(file, key, value),
            Some(now) => {
                if !file.get(key).is_some_and(Item::is_table_like) {
                    file.insert(key, toml_edit::table());
                }
                let was = was.and_then(toml::Value::as_table);
                if let Some(file) = file.get_mut(key).and_then(Item::as_table_like_mut) {
                    put_changes(file, was.unwrap_or(&toml::Table::new()), now);
                }
            }
        }
    }
}

/// Puts `value` under `key`, whose line keeps the comment it has.
fn put(file: &mut dyn TableLike, key: &str, value: &toml::Value) {
    let written = value.to_string().parse::<toml_edit::Value>();
    let mut value = written.expect("read back as it is written");
    match file.get_mut(key).and_then(Item::as_value_mut) {
        Some(held) => {
            *value.decor_mut() = held.decor().clone();
            *held = value;
        }
        None => {
            file.insert(key, toml_edit::value(value));
        }
    }
}

/// Writes `text` to a temporary file and renames it over the config at
/// `path`: a crash midway through writing would otherwise leave a truncated
/// config, which is worse than the setting not sticking.
///
/// A config that is a link stays one, as Sonora's does: the file it points
/// at is the one written. A link to nothing is replaced, or the app would
/// not start on it.
fn write_config(path: &std::path::Path, text: &str) -> Result<(), ConfigError> {
    let path = match path.is_symlink() {
        true => std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
        false => path.to_path_buf(),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|source| ConfigError::Write {
            path: path.clone(),
            source,
        })?;
    }
    let tmp = path.with_extension("toml.new");
    write_owner_only(&tmp, text).map_err(|source| ConfigError::Write {
        path: tmp.clone(),
        source,
    })?;
    std::fs::rename(&tmp, &path).map_err(|source| ConfigError::Write {
        path: path.clone(),
        source,
    })
}

/// Writes `contents` to a new file only its owner can read: the config
/// holds the scrobbling services' keys, secrets and tokens, and the history
/// the covers of a server, whose addresses can sign in to it. A file already
/// there is removed first, since a mode is only given to a file as it is
/// created.
pub(crate) fn write_owner_only(
    path: &std::path::Path,
    contents: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    use std::io::Write as _;
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(contents.as_ref())
}

/// Makes what can hold a secret readable by its owner alone: the config, the
/// history and the log. One left by an older version, or made in an editor,
/// stays open to the machine's other accounts until it is written anew, and
/// the log never is. Called by `main`, once a start, rather than wherever
/// the config is read: one that is a link into a read-only place keeps its
/// mode, and a line in the log says so.
pub fn make_owner_only() {
    let log = paths::cache_dir().map(|dir| dir.join(log::FILE));
    let kept = [paths::config_file(), paths::history_file(), log];
    for file in kept.into_iter().flatten() {
        music::credentials::secure(&file);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn the_discord_badge_reads_as_written_and_is_off_unset() {
        let read = |toml: &str| -> Option<DiscordBadge> {
            Some(toml::from_str::<Config>(toml).ok()?.discord.badge)
        };
        assert_eq!(read(""), Some(DiscordBadge::Off));
        assert_eq!(
            read("[discord]\nbadge = \"service\""),
            Some(DiscordBadge::Service)
        );
        assert_eq!(
            read("[discord]\nbadge = \"artist\""),
            Some(DiscordBadge::Artist)
        );
        assert_eq!(read("[discord]\nbadge = \"app\""), Some(DiscordBadge::App));
    }

    #[test]
    fn the_discord_status_name_reads_as_written_and_is_the_applications_own_unset() {
        let read = |text: &str| toml::from_str::<Config>(text).map(|c| c.discord.name);
        assert_eq!(read("").ok(), Some(DiscordName::App));
        let named = read("[discord]\nname = \"album-artist\"\n");
        assert_eq!(named.ok(), Some(DiscordName::AlbumArtist));
        let named = read("[discord]\nname = \"artist-title\"\n");
        assert_eq!(named.ok(), Some(DiscordName::ArtistTitle));
        assert!(
            read("[discord]\nname = \"Artist\"\n").is_err(),
            "as written"
        );
        let written = toml::to_string(&Config::default()).unwrap_or_default();
        assert!(written.contains("name = \"app\""), "{written}");
    }

    #[cfg(unix)]
    #[test]
    fn the_config_is_written_readable_by_its_owner_alone_as_it_holds_secrets() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sonora-tui-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let path = dir.join("config.toml");
        // As a release before this one left it, or as a hand made it.
        std::fs::write(&path, "").expect("a config");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
            .expect("readable by all");
        // And a temporary file a crash left behind, readable by all too.
        std::fs::write(path.with_extension("toml.new"), "").expect("a leftover");

        let mut config = Config::default();
        config.scrobble.lastfm = Some(ApiKeys {
            key: "k".into(),
            secret: "a secret".into(),
        });
        config.save_over(&Config::default(), &path).expect("saved");
        let mode = std::fs::metadata(&path)
            .expect("there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_config_that_is_a_link_stays_one_and_the_file_behind_it_takes_the_change() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in ["dotfiles", "config"] {
            std::fs::create_dir_all(dir.join(folder)).expect("a folder");
        }
        let (real, link) = (
            dir.join("dotfiles/tui.toml"),
            dir.join("config/config.toml"),
        );
        std::fs::write(&real, "").expect("a config");
        // As stow makes them: from where the link is.
        std::os::unix::fs::symlink("../dotfiles/tui.toml", &link).expect("a link to it");

        let mut config = Config::default();
        config.audio.volume = 0.4;
        config.save_over(&Config::default(), &link).expect("saved");
        assert!(link.is_symlink(), "replaced by a file of its own");
        let text = std::fs::read_to_string(&real).expect("a config");
        let read: Config = toml::from_str(&text).expect("a config");
        assert_eq!(read.audio.volume, 0.4, "{text}");

        // One to nothing is no config yet, and the first start writes one.
        std::fs::remove_file(&real).expect("gone");
        config.save_to(&link).expect("saved");
        assert!(link.is_file() && !link.is_symlink());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_config_a_history_and_a_log_left_readable_by_others_are_their_owner_s_alone_once_started() {
        use std::os::unix::fs::PermissionsExt;
        let cache = paths::cache_dir().expect("a cache");
        let files = [
            paths::config_file().expect("a config"),
            cache.join("history.json"),
            cache.join("sonora-tui.log"),
        ];
        for file in &files {
            // They are written over: never the user's own.
            assert!(file.starts_with(std::env::temp_dir()), "{file:?}");
            std::fs::create_dir_all(file.parent().expect("a folder")).expect("made");
            std::fs::write(file, "kept").expect("written");
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o644))
                .expect("readable by all");
        }
        make_owner_only();
        let left = files.map(|file| {
            let mode = std::fs::metadata(&file).expect("there").permissions();
            let text = std::fs::read_to_string(&file).expect("read");
            let _ = std::fs::remove_file(&file);
            format!("{:o} {text}", mode.mode() & 0o777)
        });
        assert_eq!(left, ["600 kept", "600 kept", "600 kept"]);
    }

    #[test]
    fn a_config_that_cannot_be_written_is_left_as_it_was() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-unwritten-{}", std::process::id()));
        let path = dir.join("config.toml");
        // A folder in the place of the new file, written beside it first.
        std::fs::create_dir_all(path.with_extension("toml.new")).expect("a folder");
        let text = "[keys]\ndown = \"J\"\n";
        std::fs::write(&path, text).expect("a config");
        let mut config = Config::default();
        config.audio.volume = 0.4;
        let saved = config.save_over(&Config::default(), &path);
        let left = std::fs::read_to_string(&path).expect("a config");
        let _ = std::fs::remove_dir_all(dir);
        assert!(saved.is_err());
        assert_eq!(left, text);
    }

    /// What is read of the music folders written as `typed`.
    fn folders_read(typed: &[&str]) -> Vec<PathBuf> {
        let folders = typed.iter().map(|folder| (*folder).to_owned());
        LocalConfig {
            folders: folders.collect(),
            ..Default::default()
        }
        .folders()
    }

    #[test]
    fn local_folders_expand_the_tilde_and_skip_blanks() {
        let home = std::env::home_dir().expect("a home");
        assert_eq!(
            folders_read(&["~/Music", " ", "/media/flac", "~\\Videos"]),
            [
                home.join("Music"),
                PathBuf::from("/media/flac"),
                home.join("Videos"),
            ]
        );
        assert_eq!(folders_read(&["~"]), [home]);
    }

    #[test]
    fn a_music_folder_inside_another_or_there_twice_is_read_once() {
        let jazz = PathBuf::from("/music/jazz");
        for twice in [
            ["/music/jazz", "/music/jazz/live"],
            ["/music/jazz/live", "/music/jazz"],
            ["/music/jazz", "/music/jazz/"],
        ] {
            assert_eq!(
                folders_read(&twice),
                std::slice::from_ref(&jazz),
                "{twice:?}"
            );
        }
        // Whatever it is called, neither of these holds the other.
        for beside in ["/music/jazzy", "/music/jazz/../rock"] {
            let both = [jazz.clone(), beside.into()];
            assert_eq!(folders_read(&["/music/jazz", beside]), both);
        }
        let music = std::env::home_dir().expect("a home").join("Music");
        let spelt_out = music.display().to_string();
        assert_eq!(folders_read(&["~/Music", &spelt_out]), [music]);
    }

    #[test]
    fn a_music_folder_is_one_that_is_there_and_typed_whole() {
        let here = env!("CARGO_MANIFEST_DIR");
        assert_eq!(check_folder(here), Ok(()));
        let file = format!("{here}/Cargo.toml");
        let refused = Err(format!("{file} is not a folder"));
        assert_eq!(check_folder(&file), refused);
        // There or not from where the app was started, it is the whole path
        // that is missing.
        for typed in ["src", "Music"] {
            let refused = format!("{typed}: type the whole path, or one from ~/");
            assert_eq!(check_folder(typed), Err(refused));
        }
    }

    #[test]
    fn a_tealfm_account_is_read_from_the_scrobble_table_as_the_readme_writes_it() {
        let config: Config = toml::from_str(
            r#"
            [scrobble]
            tealfm = { handle = "alice.bsky.social", password = "abcd-efgh-ijkl-mnop" }
            "#,
        )
        .expect("the README's line parses");
        assert_eq!(
            config.scrobble.tealfm,
            Some(TealfmConfig {
                handle: "alice.bsky.social".into(),
                password: "abcd-efgh-ijkl-mnop".into(),
            })
        );
    }

    #[test]
    fn the_services_kept_out_of_the_scrobblers_are_named_as_the_service_is_picked() {
        let config: Config = toml::from_str(
            r#"
            [scrobble]
            skip_providers = ["tidal", "youtube"]
            "#,
        )
        .expect("the README's line parses");
        assert_eq!(
            config.scrobble.skip_providers,
            [ProviderKind::Tidal, ProviderKind::Youtube].into()
        );
        for kind in ProviderKind::ALL {
            assert_eq!(
                toml::Value::try_from(kind).expect("a name"),
                toml::Value::String(kind.slug().into()),
                "{kind:?} is written as its slug"
            );
        }
        let none = toml::to_string(&Config::default()).expect("written");
        assert!(
            !none.contains("skip_providers"),
            "none is not written:\n{none}"
        );
    }

    #[test]
    fn the_services_sent_the_favourites_are_read_as_the_readme_writes_them() {
        let config: Config = toml::from_str(
            r#"
            [scrobble]
            favourites = ["lastfm", "librefm", "listenbrainz"]
            "#,
        )
        .expect("the README's line parses");
        use LovedTracks::{Lastfm, Librefm, Listenbrainz};
        let all = [Lastfm, Librefm, Listenbrainz].into();
        assert_eq!(config.scrobble.favourites, all);
        let none = toml::to_string(&Config::default()).expect("written");
        assert!(
            !none.contains("favourites ="),
            "none is not written:\n{none}"
        );
    }

    #[test]
    fn a_proxy_is_an_address_reqwest_can_connect_through_or_nothing() {
        let proxy = |address: &str| {
            NetworkConfig {
                proxy: address.into(),
                ..NetworkConfig::default()
            }
            .proxy()
        };
        let is = |address: &str| Ok(Some(address.to_owned()));

        assert_eq!(proxy(""), Ok(None));
        assert_eq!(proxy("  "), Ok(None));
        for address in [
            "socks5h://127.0.0.1:1080",
            "socks5://user:secret@proxy.example:1080",
            "socks4a://proxy.example",
        ] {
            assert_eq!(proxy(address), is(address));
        }
        assert_eq!(
            proxy(" socks5h://127.0.0.1:1080 "),
            is("socks5h://127.0.0.1:1080")
        );
        // Each of these would be skipped in silence further down, and the
        // requests would leave without the proxy.
        for address in [
            "sock5://127.0.0.1:1080",
            "127.0.0.1:1080",
            "localhost:1080",
            "socks5h://",
        ] {
            assert_eq!(proxy(address), Err(NotAProxy), "{address}");
        }
    }

    #[test]
    fn a_proxy_is_handed_on_the_way_reqwest_reads_it_not_the_way_it_was_typed() {
        let proxy = |address: &str| {
            NetworkConfig {
                proxy: address.into(),
                ..NetworkConfig::default()
            }
            .proxy()
            .unwrap()
            .unwrap()
        };

        assert_eq!(
            proxy("SOCKS5H://127.0.0.1:1080"),
            "socks5h://127.0.0.1:1080"
        );
        assert_eq!(
            proxy("socks5h://user:p^s s@host:1080"),
            "socks5h://user:p%5Es%20s@host:1080"
        );
        assert_eq!(
            proxy("http:proxy.example:3128"),
            "http://proxy.example:3128/"
        );
    }

    /// The address of a server of the listener's own on this machine, which
    /// answers one request with these headers and `body`.
    fn answering(headers: &str, body: Vec<u8>) -> String {
        let url = serving(headers, body);
        music::picture::trust(&url);
        url
    }

    /// The same of a server nobody signed in to.
    fn serving(headers: &str, body: Vec<u8>) -> String {
        use std::io::{Read as _, Write as _};
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = server.local_addr().expect("its address");
        let head = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\n");
        std::thread::spawn(move || {
            let Ok((mut client, _)) = server.accept() else {
                return;
            };
            let _ = client.read(&mut [0; 4096]);
            // Neither goes through once it is hung up on midway.
            let _ = client.write_all(head.as_bytes());
            let _ = client.write_all(&body);
        });
        format!("http://{address}/cover")
    }

    /// The side of a [`scan`] just past what is read of one.
    pub(crate) const TOO_LARGE: usize = (LARGEST_PICTURE / 3).isqrt() + 1;

    /// The address of a black square, `side` pixels wide, three bytes each.
    pub(crate) fn scan(side: usize) -> String {
        let mut file = format!("P6 {side} {side} 255\n").into_bytes();
        file.resize(file.len() + 3 * side * side, 0);
        answering(&format!("Content-Length: {}", file.len()), file)
    }

    #[tokio::test]
    async fn a_picture_is_counted_once_unpacked_and_given_up_on_past_the_limit() {
        let read = async |headers: &str, body: &[u8]| {
            let url = answering(headers, body.to_vec());
            let wait = std::time::Duration::from_secs(60);
            let read = picture(&url, wait).await;
            read.map(|picture| picture.len())
        };
        assert_eq!(read("Content-Length: 1000", &[7; 1000]).await, Some(1000));
        // 32 MiB of zeros as brotli packs them, sonora's own limit whatever
        // is written here, and one byte more.
        let most: &[u8] =
            b"\xcf\xff\xff\x7f\xf8\x27\x00\xe2\xb1\x40\x20\xf7\xfe\x3f\xff\xff\xff\xf1\x4f\
            \x00\xc4\x61\x01\x80\xee\xfd\x3f";
        let one_more: &[u8] =
            b"\xcf\xff\xff\x7f\xf8\x27\x00\xe2\xb1\x40\x20\xf7\xfe\x9f\xff\xff\xff\xf0\x4f\
            \x00\xc4\x61\x01\x80\xee\xfd\x3f\x00\x00\x02\x00\x03";
        for (packed, found) in [(most, Some(32 * 1024 * 1024)), (one_more, None)] {
            let headers = format!("Content-Encoding: br\r\nContent-Length: {}", packed.len());
            assert_eq!(read(&headers, packed).await, found);
        }
    }

    /// Whoever picks a picture's address, a service or a member of a Session,
    /// would otherwise have this app ask any machine of this network for it.
    #[tokio::test]
    async fn a_picture_of_this_network_is_asked_only_of_a_server_signed_in_to() {
        let wait = std::time::Duration::from_secs(60);
        let url = serving("Content-Length: 4", vec![7; 4]);
        // By a name no test signs in to: the ports of this machine come
        // round again, and another test may have signed in to this one.
        let unsigned = url.replace("127.0.0.1", "localhost");
        assert_eq!(picture(&unsigned, wait).await, None);
        music::picture::trust(&url);
        assert_eq!(picture(&url, wait).await, Some(vec![7; 4]));
    }

    #[tokio::test]
    async fn the_picture_a_server_sends_with_not_found_is_not_the_one_asked_for() {
        use std::io::{Read as _, Write as _};
        for (status, found) in [("200 OK", Some(vec![b'7'])), ("404 Not Found", None)] {
            let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
            let port = server.local_addr().expect("its address").port();
            std::thread::spawn(move || {
                let (mut client, _) = server.accept().expect("a request");
                let _ = client.read(&mut [0; 4096]);
                let said = format!("HTTP/1.1 {status}\r\nContent-Length: 1\r\n\r\n7");
                let _ = client.write_all(said.as_bytes());
            });
            let url = format!("http://127.0.0.1:{port}/cover");
            music::picture::trust(&url);
            let wait = std::time::Duration::from_secs(60);
            assert_eq!(picture(&url, wait).await, found, "{status}");
        }
    }

    /// A server behind a gate that asks for a name and password is signed
    /// in to at an address that carries them, and so are its covers.
    #[tokio::test]
    async fn a_name_and_password_in_a_picture_s_address_go_with_the_request() {
        use std::io::{Read as _, Write as _};
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = server.local_addr().expect("its address").port();
        let (heard, asked) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut client, _)) = server.accept() else {
                return;
            };
            let mut request = [0; 4096];
            let read = client.read(&mut request).unwrap_or_default();
            let _ = heard.send(String::from_utf8_lossy(&request[..read]).into_owned());
            let _ = client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n7");
        });
        let url = format!("http://me:secret@127.0.0.1:{port}/cover");
        music::picture::trust(&url);
        let wait = std::time::Duration::from_secs(60);
        assert_eq!(picture(&url, wait).await, Some(vec![b'7']));
        let asked = asked.recv().expect("a request");
        assert!(asked.contains("Basic bWU6c2VjcmV0"), "{asked}");
    }

    #[test]
    fn a_proxy_password_is_drawn_as_dots() {
        let shown = |address: &str| {
            NetworkConfig {
                proxy: address.into(),
                ..NetworkConfig::default()
            }
            .proxy_shown()
        };

        assert_eq!(
            shown("socks5h://user:secret@host:1080"),
            "socks5h://user:\u{2022}\u{2022}\u{2022}@host:1080"
        );
        assert_eq!(
            shown("socks5h://user@host:1080"),
            "socks5h://user@host:1080"
        );
        assert_eq!(shown("socks5h://host:1080"), "socks5h://host:1080");
    }

    #[test]
    fn the_proxy_is_read_from_the_network_table() {
        let c: Config = toml::from_str("[network]\nproxy = \"socks5h://127.0.0.1:1080\"").unwrap();
        assert_eq!(
            c.network.proxy(),
            Ok(Some("socks5h://127.0.0.1:1080".to_owned()))
        );
        assert_eq!(Config::default().network.proxy(), Ok(None));
    }

    #[test]
    fn no_proxy_is_kept_as_written_when_the_config_is_saved_again() {
        // An empty list must not come back as an absent one, which stands
        // for the built-in list.
        for (written, read) in [
            ("", None),
            ("no_proxy = \"\"", Some("")),
            ("no_proxy = \"10.1.0.0/16\"", Some("10.1.0.0/16")),
        ] {
            let c: Config = toml::from_str(&format!("[network]\n{written}")).unwrap();
            assert_eq!(c.network.no_proxy.as_deref(), read);
            let saved = toml::to_string_pretty(&c).unwrap();
            let back: Config = toml::from_str(&saved).unwrap();
            assert_eq!(back.network, c.network, "{saved}");
        }
    }

    /// What a config.toml of `text` holds once `change` was made in the
    /// app and saved over it.
    fn saved_over(text: &str, change: impl FnOnce(&mut Config)) -> String {
        let (process, test) = (std::process::id(), std::thread::current().id());
        let dir = std::env::temp_dir().join(format!("sonora-tui-over-{process}-{test:?}"));
        std::fs::create_dir_all(&dir).expect("a folder");
        let path = dir.join("config.toml");
        std::fs::write(&path, text).expect("a config");
        let was: Config = toml::from_str(text).expect("a config");
        let mut now = was.clone();
        change(&mut now);
        now.save_over(&was, &path).expect("saved");
        let written = std::fs::read_to_string(&path).expect("a config");
        let read: Config = toml::from_str(&written).expect("a config");
        assert_eq!(read.table(), now.table(), "{written}");
        let _ = std::fs::remove_dir_all(dir);
        written
    }

    #[test]
    fn a_setting_taken_out_leaves_the_file() {
        let written = saved_over(
            "[scrobble]\nlibrefm = true\ntealfm = { handle = \"a\", password = \"b\" }  # mine\n\n\
             [keys]\nquit = \"Q\"  # as in vim\n",
            |config| {
                config.scrobble.tealfm = None;
                config.keys.insert("quit".into(), "X".into());
            },
        );
        assert_eq!(
            written,
            "[scrobble]\nlibrefm = true\n\n[keys]\nquit = \"X\"  # as in vim\n"
        );
    }

    #[test]
    fn a_setting_the_file_leaves_out_is_written_into_its_table_however_that_is_spelt() {
        let tealfm = |config: &mut Config| {
            config.scrobble.tealfm = Some(TealfmConfig {
                handle: "a".into(),
                password: "b".into(),
            });
        };
        let quieter = |config: &mut Config| config.audio.volume = 0.4;
        assert_eq!(saved_over("", quieter), "[audio]\nvolume = 0.4\n");
        // A table on one line, less the space left before the comma.
        assert_eq!(
            saved_over("audio = { gapless = false } # mine\n", quieter).replace(" ,", ","),
            "audio = { gapless = false, volume = 0.4 } # mine\n"
        );
        assert_eq!(
            saved_over("scrobble = { librefm = true }\n", tealfm).replace(" ,", ","),
            "scrobble = { librefm = true, tealfm = { handle = \"a\", password = \"b\" } }\n"
        );
        // Last.fm named with no key of one's own, read back as named.
        let named = |config: &mut Config| config.scrobble.lastfm = Some(ApiKeys::default());
        let written = saved_over("", named);
        assert!(written.contains("lastfm"), "{written}");
        assert!(!written.contains("key"), "{written}");
        let nested = "[scrobble.tealfm]\nhandle = \"a\"\npassword = \"b\"\n";
        assert_eq!(
            saved_over("[scrobble]\nlibrefm = true\n", tealfm),
            format!("[scrobble]\nlibrefm = true\n\n{nested}")
        );
        assert_eq!(
            saved_over(nested, |config| config.scrobble.librefm = true),
            format!("[scrobble]\nlibrefm = true\n{nested}")
        );
        assert_eq!(
            saved_over("local.folders = [\"~/Music\"]\n", |config| {
                config.local.folders.push("/media".into());
            }),
            "local.folders = [\"~/Music\", \"/media\"]\n"
        );
    }

    #[test]
    fn the_nerd_font_icons_are_on_unless_the_config_turns_them_off() {
        let read = |text: &str| toml::from_str::<Config>(text).unwrap().ui.nerd_font;
        assert!(read(""), "no config at all");
        assert!(
            read("[ui]\nlist_view = true"),
            "a [ui] table without the key"
        );
        assert!(!read("[ui]\nnerd_font = false"), "turned off by hand");
    }

    #[test]
    fn every_setting_read_from_the_file_is_written_back_to_it() {
        // Each is away from its default. A new one goes here too: the test
        // fails until it does, but for one written only once it is set, an
        // Option or a list skipped while empty. The two an older version
        // kept, `ui.list_view` and `local.keep_tag_dates`, are read and never
        // written.
        let text = r##"
            [audio]
            quality = "LOSSLESS"
            volume = 0.5
            normalisation = true
            gapless = false
            equalizer = "rock"
            limiter = true
            output = "hw:1"
            match_rate = true

            [ui]
            nerd_font = false
            halfblocks = true
            notifications = true
            theme = "catppuccin"
            system_accent = true
            colors = { accent = "#ff0000" }

            [playback]
            autoplay = false
            explicit = false
            ai = false
            sponsorblock = true

            [provider]
            kind = "subsonic"

            [subsonic]
            server = "https://nd.example.org"
            username = "alice"

            [jellyfin]
            server = "https://jf.example.org"
            username = "bob"

            [scrobble]
            lastfm = { key = "k", secret = "s" }
            librefm = true
            listenbrainz = "t"
            listenbrainz_server = "https://lb.example.org"
            maloja = { url = "https://m.example.org", key = "k" }
            tealfm = { handle = "alice.bsky.social", password = "p" }
            favourites = ["lastfm"]
            skip_providers = ["tidal", "youtube"]
            percent = 80
            four_minutes = false

            [local]
            folders = ["~/Music"]

            [discord]
            application_id = "1"
            name = "artist"
            display = "title"
            show_paused = true
            hide_details = true
            badge = "service"
            service_button = false
            app_button = false
            show_album = false
            local_artwork = false

            [network]
            proxy = "socks5h://127.0.0.1:1080"
            no_proxy = "localhost"

            [sessions]
            server = "wss://sessions.example.org"

            [lyrics]
            prefer = "duets"
            romanized = false
            romanized_first = true

            [lyrics.romanization]
            japanese = false
            chinese = false
            korean = false
            cyrillic = true
            greek = true
            arabic = true
            other = true

            [keys]
            down = "J"
        "##;
        let all: toml::Table = text.parse().unwrap();
        let read: Config = toml::from_str(text).unwrap();
        assert_eq!(read.table(), all);
        // Changed in the app, over a file that has none of them. One at its
        // default above would be no change, and missing here.
        let written = saved_over("", |config| *config = read);
        assert_eq!(written.parse::<toml::Table>().unwrap(), all);
    }

    #[test]
    fn lyrics_are_romanised_for_japanese_chinese_and_korean_unless_the_config_says_otherwise() {
        use music::WritingSystem as System;
        let read = |text: &str| toml::from_str::<Config>(text).unwrap().lyrics.reading();
        let romanised = |text: &str| {
            let all = System::ALL.into_iter();
            all.filter(|system| read(text).scripts.contains(*system))
                .collect::<Vec<_>>()
        };
        let sonoras = vec![System::Japanese, System::Chinese, System::Korean];
        assert_eq!(romanised(""), sonoras, "no config at all");
        assert!(!read("").romanized_first);
        assert_eq!(
            romanised("[lyrics.romanization]\ncyrillic = true"),
            [sonoras.clone(), vec![System::Cyrillic]].concat(),
            "one picked by hand keeps the others as they were"
        );
        assert_eq!(
            romanised("[lyrics.romanization]\njapanese = false\nother = true"),
            vec![System::Chinese, System::Korean, System::Other]
        );
        let off = "[lyrics]\nromanized = false\n[lyrics.romanization]\ngreek = true";
        assert_eq!(romanised(off), vec![], "off, whatever is picked");
        assert!(read("[lyrics]\nromanized_first = true").romanized_first);
        assert_eq!(
            romanised("[lyrics]\nromanized_first = true"),
            sonoras,
            "a [lyrics] table without the keys"
        );
    }

    #[test]
    fn the_lyrics_shown_first_are_named_as_the_readme_names_them() {
        let read = |name: &str| {
            let text = format!("[lyrics]\nprefer = \"{name}\"");
            let config: Config = toml::from_str(&text).expect("a name of the README's");
            config.lyrics.prefer.preference()
        };
        use lyrics::Preference::{Duets, SourceOrder, WordSynced};
        assert_eq!(
            ["word-synced", "duets", "source-order"].map(read),
            [WordSynced, Duets, SourceOrder]
        );
    }

    #[test]
    fn the_readme_shows_every_key_of_the_lyrics_table_at_its_default() {
        let readme = include_str!("../../README.md");
        let block = (readme.split("[lyrics]").nth(1)).and_then(|s| s.split("```").next());
        let shown: toml::Table = toml::from_str(block.unwrap()).unwrap();
        let ours = toml::Table::try_from(LyricsConfig::default()).unwrap();
        assert_eq!(shown, ours);
    }

    #[test]
    fn default_quality_is_hires() {
        assert_eq!(Config::default().audio.quality, "HI_RES_LOSSLESS");
    }

    #[test]
    fn the_readme_shows_every_key_of_the_audio_table_at_its_default() {
        // The one place that lists what the table takes.
        let readme = include_str!("../../README.md");
        let block = (readme.split("[audio]").nth(1)).and_then(|s| s.split("```").next());
        let shown: toml::Table = toml::from_str(block.unwrap()).unwrap();
        let ours = toml::Table::try_from(AudioConfig::default()).unwrap();
        assert_eq!(shown, ours);
    }

    #[test]
    fn partial_config_fills_missing_fields_from_defaults() {
        // A user editing one key must not have to restate everything. The
        // `[auth]` table is one earlier versions read, for TIDAL's client
        // id: a file that still has it loads all the same.
        let text = r#"
            [auth]
            client_id = "replaced"

            [audio]
            volume = 0.5
        "#;
        let c: Config = toml::from_str(text).unwrap();
        assert_eq!(c.audio.volume, 0.5);
        assert_eq!(c.audio.quality, "HI_RES_LOSSLESS");
    }

    #[test]
    fn plex_is_read_as_the_readme_writes_it_and_asks_for_no_server_address() {
        let c: Config = toml::from_str("[provider]\nkind = \"plex\"").unwrap();
        assert_eq!(c.provider.kind, ProviderKind::Plex);
        assert_eq!(c.provider.kind.label(), "Plex");
        assert!(
            ProviderKind::ALL.contains(&ProviderKind::Plex),
            "in Settings"
        );
        // The account names its servers on plex.tv: none is typed in.
        assert_eq!(ProviderKind::Plex.server(), None);
    }

    #[test]
    fn the_issue_forms_offer_every_service() {
        for form in [
            include_str!("../../.github/ISSUE_TEMPLATE/bug.yml"),
            include_str!("../../.github/ISSUE_TEMPLATE/feature.yml"),
        ] {
            for kind in ProviderKind::ALL {
                // The forms say "Subsonic", as the README does.
                let option = format!("- {}", kind.label().trim_end_matches(" server"));
                assert!(
                    form.lines().any(|line| line.trim() == option),
                    "no {option:?} in:\n{form}"
                );
            }
        }
    }

    #[test]
    fn the_tls_provider_every_client_is_built_on_offers_post_quantum_key_exchange_first() {
        let _client = http();
        let provider = rustls::crypto::CryptoProvider::get_default().expect("installed");
        let first = provider.kx_groups.first().map(|group| group.name());
        assert_eq!(first, Some(rustls::NamedGroup::X25519MLKEM768));
    }
}
