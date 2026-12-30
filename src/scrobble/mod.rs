//! Scrobbling: telling Last.fm, Libre.fm, ListenBrainz, Maloja or teal.fm
//! what played.
//!
//! The services and their protocols come from sonora's `scrobble` crate. This
//! links the ones the config names, keeps their accounts in a file beside
//! the token, turns a track into a listen, and sends what the shell puts in
//! the outbox. Whether a listen counts is sonora's rule, on the time heard:
//! a track of thirty seconds at least, and the config's share of it, half
//! unless it asks for more, or four minutes unless it says they do not
//! count. A service may narrow it, as teal.fm does for a short track.
//! The length a listen is weighed against is the stream's own, when it
//! says it as it opens, a service's figure being rounded or estimated. A
//! stream that breaks ends as one that played out does: what was heard of
//! it is all it counts by.
//!
//! A listen waits in a backlog, per service, until the service takes it,
//! and goes out with the next one if it fails -- a listen earned on a
//! train is filed when the network is back. One the service rejects for
//! good is dropped once it takes another. The backlog is kept in a file
//! beside the accounts, so what the way out could not send goes on the
//! next run, and it is capped so a service that is gone for good cannot
//! grow one without end.
//!
//! A track made a favourite is loved on the services the config names for
//! it: see [`favourites`].
//!
//! The service the track came from hears of it too, through the session,
//! as Sonora tells it: a server of the listener's own keeps its play
//! counts, recently played and now playing from what it hears.

mod favourites;

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use music::Report;
use scrobbling::{Account, Link, Play, Secret, Service, Threshold};

use crate::catalogue::Session;
use crate::config::{same_address, ScrobbleConfig};
use crate::domain::{Track, TrackId};

/// A service with the account it is linked to, and whether listens go to
/// it: the switch of its row in Settings.
#[derive(Clone)]
pub struct Linked {
    pub service: Arc<dyn Service>,
    pub account: Account,
    pub enabled: bool,
}

/// An account as the file keeps it. The switch sits beside the account's
/// own fields, where sonora's `Account` had it until it moved to sonora's
/// settings: a file written before reads the same.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    #[serde(flatten)]
    account: Account,
    #[serde(default)]
    enabled: bool,
}

/// Without the name of the account, as this is logged.
impl std::fmt::Debug for Linked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.service.id())
    }
}

impl Linked {
    /// What the status line calls the account: the service's name, or the
    /// server's for one the user hosts.
    pub fn label(&self) -> String {
        match self.service.id() {
            "lastfm" => "Last.fm".to_string(),
            "librefm" => "Libre.fm".to_string(),
            "tealfm" => "teal.fm".to_string(),
            "listenbrainz" => match host(&self.account.server) {
                "" => "ListenBrainz".to_string(),
                host => format!("ListenBrainz on {host}"),
            },
            _ if !self.account.name.is_empty() => self.account.name.clone(),
            other => other.to_string(),
        }
    }
}

/// What the config gives a service to link with, or nothing when it does
/// not name the service.
pub fn secret_for(config: &ScrobbleConfig, id: &str) -> Option<Secret> {
    // Half of a pair is what the Settings rows hold between the first and
    // the second: not tried, so not refused in the status line.
    let both = |one: &str, other: &str| !one.trim().is_empty() && !other.trim().is_empty();
    match id {
        // With no key of the listener's own, Sonora's: Last.fm refuses a
        // key whose account has no Pro since December 2026.
        "lastfm" => match config.lastfm.as_ref()? {
            keys if keys.key.trim().is_empty() && keys.secret.trim().is_empty() => {
                Some(Secret::None)
            }
            keys => both(&keys.key, &keys.secret).then(|| Secret::Keys {
                key: keys.key.clone(),
                secret: keys.secret.clone(),
            }),
        },
        "librefm" => config.librefm.then_some(Secret::None),
        "listenbrainz" => config
            .listenbrainz
            .as_ref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| Secret::Token {
                token: t.clone(),
                // Empty is listenbrainz.org.
                server: config.listenbrainz_server.clone().unwrap_or_default(),
            }),
        "maloja" => config
            .maloja
            .as_ref()
            .filter(|m| both(&m.url, &m.key))
            .map(|m| Secret::Server {
                url: m.url.clone(),
                key: m.key.clone(),
            }),
        "tealfm" => config
            .tealfm
            .as_ref()
            .filter(|t| both(&t.handle, &t.password))
            .map(|t| Secret::Password {
                identifier: t.handle.clone(),
                password: t.password.clone(),
            }),
        _ => None,
    }
}

/// Whether the config names any service at all, so a run without one
/// never opens the account file or says anything about scrobbling.
pub fn configured(config: &ScrobbleConfig) -> bool {
    scrobbling::services()
        .iter()
        .any(|s| secret_for(config, s.id()).is_some())
}

/// The accounts kept from the last run for the services the config names,
/// those that still stand: they take listens with nothing to wait for.
pub fn kept(config: &ScrobbleConfig, file: Option<&Path>) -> Vec<Linked> {
    let stored = file.map(load).unwrap_or_default();
    let standing = |service: Arc<dyn Service>| {
        let secret = secret_for(config, service.id())?;
        let kept = still_linked(&stored, service.id(), &secret)?.clone();
        Some(Linked {
            service,
            account: kept.account,
            enabled: kept.enabled,
        })
    };
    let services = scrobbling::services().into_iter();
    services.filter_map(standing).collect()
}

/// The services the config names that `linked` lacks. Those approved in the
/// browser come last, as the others would wait behind them.
pub fn unlinked(config: &ScrobbleConfig, linked: &[Linked]) -> Vec<&'static str> {
    let mut services: Vec<_> = scrobbling::services().iter().map(|s| s.id()).collect();
    services.retain(|id| {
        let known = linked.iter().any(|l| l.service.id() == *id);
        !known && secret_for(config, id).is_some()
    });
    services.sort_by_key(|id| approved_in_browser(id));
    services
}

/// Whether linking the service `id` waits for the browser, five minutes at
/// most, where the others answer at once.
pub fn approved_in_browser(id: &str) -> bool {
    let services = scrobbling::services();
    let service = services.iter().find(|s| s.id() == id);
    service.is_some_and(|s| matches!(s.link(), Link::Keys | Link::Browser))
}

/// The service `id` linked with what the config gives it, by `connect`,
/// which for Last.fm and Libre.fm opens the browser and waits for the
/// approval; or nothing when the config does not name it.
///
/// A refusal comes in words for the status line: a token typed wrong in
/// Settings showed "set" and nothing else, while the log alone knew it had
/// been turned away.
pub async fn link(config: &ScrobbleConfig, id: &str) -> Result<Option<Linked>, String> {
    let service = scrobbling::services().into_iter().find(|s| s.id() == id);
    let Some((service, secret)) = service.zip(secret_for(config, id)) else {
        return Ok(None);
    };
    match service.connect(secret).await {
        Ok(account) => {
            tracing::info!("scrobbling: linked {id}");
            Ok(Some(Linked {
                service,
                account,
                enabled: true,
            }))
        }
        Err(error) => {
            let why = format!("{error:#}");
            let typed = config.tealfm.as_ref().filter(|_| id == "tealfm");
            let logged = unnamed(&why, typed.map_or("", |t| t.handle.as_str()));
            tracing::warn!("scrobbling: could not link {id}: {logged}");
            Err(why)
        }
    }
}

/// `said`, why a service could not be linked, for the log: without the
/// teal.fm `handle` typed, which can be an e-mail address, or the identity
/// it stands for. What writes the log hides a name it finds in an address,
/// not one in plain words.
fn unnamed(said: &str, handle: &str) -> String {
    let typed = handle.trim().trim_start_matches('@');
    let mut told = said.to_owned();
    // sonora says a handle in lower case.
    for name in [typed, &typed.to_lowercase()] {
        if !name.is_empty() {
            told = told.replace(name, "<user>");
        }
    }
    // An identity reads `did:plc:...`, on its own or in an address.
    let words = told.split(' ').map(|word| match word.contains("did:") {
        true => "<user>",
        false => word,
    });
    words.collect::<Vec<_>>().join(" ")
}

/// The account kept from the last run for the service `id`, while it still
/// stands: not a ListenBrainz or Maloja account linked with another token or
/// key, or to another server, than the config now names, nor a Last.fm one
/// linked with another API key or secret, nor a teal.fm one linked with
/// another app password: one revoked and replaced in the file by hand would
/// otherwise be sent for ever, and the listens would go on to the old
/// server.
fn still_linked<'a>(
    stored: &'a HashMap<String, Kept>,
    id: &str,
    secret: &Secret,
) -> Option<&'a Kept> {
    let kept = stored.get(id).filter(|k| k.account.linked())?;
    linked_with(id, &kept.account, secret).then_some(kept)
}

/// Whether `account` carries the key the service `id` links with when the
/// listener brings none. sonora names that key nowhere but in the page it
/// has the browser open.
fn linked_with_no_key(id: &str, account: &Account) -> bool {
    let services = scrobbling::services();
    let service = services.iter().find(|s| s.id() == id);
    let page = service.and_then(|s| s.approval(&Secret::None));
    page.is_some_and(|page| page.contains(&format!("api_key={}&", account.key)))
}

/// Whether the account of `l` is one the config still names: a Settings row
/// may have changed since it was linked.
pub fn stands(config: &ScrobbleConfig, l: &Linked) -> bool {
    let secret = secret_for(config, l.service.id());
    secret.is_some_and(|secret| linked_with(l.service.id(), &l.account, &secret))
}

/// Whether `account` was linked with `secret`. Every kind is named: one left
/// to a catch-all would have its account kept whatever the config says.
fn linked_with(id: &str, account: &Account, secret: &Secret) -> bool {
    // The address is kept as sonora rewrote it: with a scheme, and without
    // the `/1` ListenBrainz's API is under.
    let at = |server: &str| {
        let server = server.trim().trim_end_matches('/');
        same_address(server.strip_suffix("/1").unwrap_or(server), &account.server)
    };
    match secret {
        // Libre.fm has one key for everyone. A Last.fm account linked with
        // the listener's own, since taken out of the config, is signed
        // with it for ever unless it is linked again.
        Secret::None => id != "lastfm" || linked_with_no_key(id, account),
        Secret::Keys { key, secret } => {
            (account.key.as_str(), account.secret.as_str()) == (key.trim(), secret.trim())
        }
        Secret::Token { token, server } => account.session == token.trim() && at(server),
        Secret::Server { url, key } => {
            account.session == key.trim() && same_address(url, &account.server)
        }
        // sonora keeps the app password as the session, trimmed, the DID
        // as the key and the handle as the name.
        Secret::Password {
            identifier,
            password,
        } => account.session == password.trim() && names(account, identifier),
    }
}

/// Whether an atproto handle or DID, as the config writes it, is the one
/// `account` was linked as. A handle is matched without its `@` and in any
/// case, as handles are.
fn names(account: &Account, identifier: &str) -> bool {
    let identifier = identifier.trim().trim_start_matches('@');
    identifier.eq_ignore_ascii_case(&account.name) || identifier == account.key
}

/// The host of a server's address, port included: what is left of it
/// without the scheme and the path. Empty for no server.
fn host(server: &str) -> &str {
    let server = server.trim();
    let server = server.split_once("://").map_or(server, |(_, rest)| rest);
    server.split('/').next().unwrap_or_default()
}

/// Write the accounts back, as they are now: linked afresh, or switched
/// off and on from the settings row. A failure is logged and no more --
/// the accounts still stand for this run.
pub fn store(file: Option<&Path>, linked: &[Linked]) {
    if let Some(file) = file {
        if let Err(error) = save(file, linked) {
            tracing::warn!("scrobbling: could not keep the accounts: {error:#}");
        }
    }
}

/// The accounts kept from the last run, by service id.
fn load(file: &Path) -> HashMap<String, Kept> {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The accounts, readable by the owner alone: a session key is a credential.
fn save(file: &Path, linked: &[Linked]) -> anyhow::Result<()> {
    let accounts: HashMap<&str, Kept> = linked
        .iter()
        .map(|l| {
            let kept = Kept {
                account: l.account.clone(),
                enabled: l.enabled,
            };
            (l.service.id(), kept)
        })
        .collect();
    write_private(file, &serde_json::to_string_pretty(&accounts)?)
}

/// `text` in `file`, readable by the owner alone. Written beside it and
/// moved over it, so a run cut short mid-write leaves the old one whole.
fn write_private(file: &Path, text: &str) -> anyhow::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let beside = file.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write as _;
    options.open(&beside)?.write_all(text.as_bytes())?;
    std::fs::rename(&beside, file)?;
    Ok(())
}

/// The track playing, as it is heard of: by its id on the service it came
/// from, and as a listen, which the rule a listen is earned by weighs.
#[derive(Debug)]
pub struct Listen {
    pub id: TrackId,
    pub play: Play,
    /// The session the track plays through, which hears how it goes to the
    /// end: one that expired still does, where no other took over from it.
    pub session: Option<Arc<Session>>,
    /// Where the track was when its service last heard where it was.
    pub told: Duration,
    /// How long it has played, pauses and seeks left out, and where the
    /// bar was when last heard.
    pub played: Duration,
    pub last: Duration,
    /// The parts of it heard so far: TIDAL counts a play from where it
    /// began, paused and jumped.
    pub parts: logic::heard::Heard,
    /// How the listen before it ended, and whether the queue was shuffled.
    pub began: music::Cause,
    pub shuffle: bool,
    /// What it was queued from, read as it begins: the queue has moved on
    /// by the time it ends.
    pub from: Option<crate::catalogue::Context>,
}

impl Listen {
    /// `track`, from `session`, as a listen that started `at`.
    pub fn of(track: &Track, session: Option<Arc<Session>>, at: SystemTime) -> Self {
        let play = Play {
            artist: track.artist.clone(),
            title: track.title.clone(),
            album: (!track.album.trim().is_empty()).then(|| track.album.clone()),
            duration: track.duration,
            at,
            isrc: track.isrc.clone(),
            artists: track.credited.clone(),
            track_number: track.track_number,
            disc_number: track.disc_number,
            source: session.as_ref().and_then(|session| session.source(track)),
        };
        Self {
            id: track.id.clone(),
            play,
            session,
            told: Duration::ZERO,
            played: Duration::ZERO,
            last: Duration::ZERO,
            parts: logic::heard::Heard::default(),
            began: music::Cause::Listener,
            shuffle: false,
            from: None,
        }
    }

    /// The service is signed in to again and the track goes on in `session`,
    /// which tells it the rest: the one that expired is refused whatever it
    /// says, and the play would not count. Another account is not told, or
    /// what this one heard would count as its play.
    pub fn go_on_in(&mut self, session: &Arc<Session>) {
        let before = self.session.as_ref();
        if before.is_some_and(|before| before.same_account(session)) {
            self.session = Some(Arc::clone(session));
        }
    }

    /// The bar is at `at`, and moves or not: where a part heard goes on,
    /// ends or begins.
    pub fn follow(&mut self, playing: bool, at: Duration) {
        self.parts.follow(playing, at, SystemTime::now());
    }

    /// How long it has played once the bar is at `at`. The engine says
    /// where it is four times a second, so a step longer than two seconds
    /// is a seek, and one back is too: neither was heard.
    pub fn heard_at(&self, at: Duration) -> Duration {
        const STEP: Duration = Duration::from_secs(2);
        let step = at.checked_sub(self.last).filter(|s| *s <= STEP);
        self.played + step.unwrap_or_default()
    }

    /// The listen as the scrobblers take it. A track with no artist or no
    /// title is nothing they can file, so it is none of theirs, and nor is
    /// one from a service the config keeps out of them; the server it came
    /// from counts it all the same.
    pub fn scrobbled(&self, config: &ScrobbleConfig) -> Option<&Play> {
        (named(&self.play) && !self.kept_out(config)).then_some(&self.play)
    }

    /// Whether the listen came from a service whose plays the config keeps
    /// out of the scrobblers. A file always goes, as sonora sends it.
    fn kept_out(&self, config: &ScrobbleConfig) -> bool {
        let service = self.session.as_ref().and_then(|session| session.service());
        let skipped = service.is_some_and(|kind| config.skip_providers.contains(&kind));
        skipped && !music::TrackId::from(self.id.as_str()).is_local()
    }
}

/// Whether `play` says who and what, without which no scrobbler files it.
fn named(play: &Play) -> bool {
    !play.artist.trim().is_empty() && !play.title.trim().is_empty()
}

/// A listen that ended, with how long it was heard: each service weighs
/// that by its own rule before it is sent.
#[derive(Debug, Clone)]
pub struct Listened {
    pub play: Play,
    pub played: std::time::Duration,
    /// The share it had to reach, as the config asked when it ended: the
    /// rule a service adds its own to.
    pub rule: Threshold,
}

/// How much of a track has to play before it counts, as the config asks:
/// sonora's rule where it says nothing, and a share held within what the
/// services allow, as sonora holds a hand-edited one.
pub fn threshold(config: &ScrobbleConfig) -> Threshold {
    let default = Threshold::default();
    let range = scrobbling::PERCENT_RANGE;
    Threshold {
        percent: config.percent.map_or(default.percent, |p| {
            let (low, high) = (i64::from(*range.start()), i64::from(*range.end()));
            u8::try_from(p.clamp(low, high)).unwrap_or(default.percent)
        }),
        full_play: config.four_minutes.unwrap_or(default.full_play),
    }
}

/// What the service a track came from hears of it, as Sonora tells it.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// Whether the track plays, is paused or stopped, and where: on every
    /// start, pause, seek and stop, and every ten seconds it plays on.
    /// Never a listen.
    Report(TrackId, Report, Duration),
    /// A finished listen that began then, sent as a scrobble is: once it
    /// ends, and only if it earned one.
    Played(TrackId, SystemTime),
    /// The track began, from the playlist or station it was queued from
    /// if any.
    Began(TrackId, Option<crate::catalogue::Context>),
    /// The track was left, however soon: how long it played, and why it
    /// began and ended.
    Streamed(crate::catalogue::Streamed),
}

/// What a service hears, with the session it goes through: the one the
/// track came from, though the app may have left it since.
pub type Told = (Arc<Session>, Heard);

/// What the services are to show as playing, as Sonora tells them: the
/// track from where it is, as it starts, resumes or moves, and nothing
/// once the music stops.
#[derive(Debug, Clone)]
pub enum Now {
    /// `play` from `at` into it, as of `told`: by the time it goes out the
    /// track has played on.
    Playing {
        play: Box<Play>,
        at: Duration,
        told: std::time::Instant,
    },
    /// Nothing: a pause, the end of the music, the way out.
    Stopped,
}

/// What the shell has decided and not yet sent: what plays now, the
/// listens that earned a submission, and what the service they came from
/// hears, in the order it happened.
#[derive(Debug, Default)]
pub struct Outbox {
    /// What the services are to show next, if it changed.
    pub now_playing: Option<Now>,
    /// Whether they were last told something plays, which only then has
    /// to be taken back.
    showing: bool,
    pub finished: Vec<Listened>,
    pub heard: Vec<Told>,
    /// The listens each service has yet to take, shared with the sends in
    /// flight, which take out what the service took.
    pub backlog: Backlog,
    /// One send at a time per service, held for the whole of it, so the
    /// listens go in the order they ended however long a send takes.
    filing: HashMap<&'static str, Arc<tokio::sync::Mutex<()>>>,
    /// Whether what waits goes with the next drain even with nothing new:
    /// the accounts were just linked, and the last run left some.
    resend: bool,
    /// Why each service that took nothing at the last send refused, by id.
    refusing: HashMap<&'static str, String>,
    hearing: Hearing,
    announcing: Announcing,
    /// The favourites changed since they were last shared.
    loved: Vec<favourites::Change>,
    favourites: favourites::Favourites,
}

/// What plays reaches each service one call at a time, and only while it
/// is still the newest track told: a request for a track skipped past
/// that answered after the next one's would show the skipped track as
/// playing, and the tracks of a burst of skips, queued behind a slow
/// call, would each be shown in turn. Each track told is numbered, and
/// each service has a lock held for the whole of a request.
#[derive(Debug, Default)]
struct Announcing {
    told: Arc<AtomicU64>,
    turn: HashMap<&'static str, Arc<tokio::sync::Mutex<()>>>,
}

/// What the services hear goes out one at a time, in the order it was
/// told, through one queue for the outbox's life: a segue puts one track's
/// stop and the next one's start back to back, and a server that heard the
/// start first would forget the new track.
#[derive(Debug, Default)]
struct Hearing {
    waiting: Arc<Waiting>,
    /// Started by the first of what is heard, on the runtime: an outbox
    /// that hears nothing needs none.
    sending: Option<tokio::task::JoinHandle<()>>,
}

/// What the services are yet to hear, shared with the task that sends it.
#[derive(Debug, Default)]
struct Waiting {
    queue: Mutex<Queue>,
    more: tokio::sync::Notify,
}

impl Waiting {
    fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// What the services are yet to hear, oldest first, and whether more can
/// come.
#[derive(Debug, Default)]
struct Queue {
    told: std::collections::VecDeque<Told>,
    closed: bool,
}

/// The most the services are kept waiting on: a server that answers
/// nothing would otherwise have every move of the day queued for it.
const HEARD_CAP: usize = 64;

/// How long a service has to take what it is told, as the clients of a
/// Subsonic or a Jellyfin server set no limit. Twice the half minute after
/// which Plex's looks for its server elsewhere, and asks again there.
const TELL_WAIT: Duration = Duration::from_secs(60);

impl Queue {
    /// `told` joins the queue. A move not sent yet only says where the
    /// track was, and the next one from the same session for the same
    /// track says it better: it takes its place, so a held seek key sends
    /// where it landed. Past the cap the oldest progress goes first, then
    /// the oldest move, then the oldest start, and only then the oldest of
    /// the rest: a stop is how Jellyfin counts a play.
    fn push(&mut self, told: Told) {
        if self.told.back().is_some_and(|last| outdates(&told, last)) {
            self.told.pop_back();
        }
        self.told.push_back(told);
        if self.told.len() > HEARD_CAP {
            let progress = |(_, h): &Told| matches!(h, Heard::Report(_, Report::Progress, _));
            let moved =
                |(_, h): &Told| matches!(h, Heard::Report(_, Report::Playing | Report::Paused, _));
            let began = |(_, h): &Told| matches!(h, Heard::Began(..));
            let told = &self.told;
            let oldest = told
                .iter()
                .position(progress)
                .or_else(|| told.iter().position(moved))
                .or_else(|| told.iter().position(began));
            self.told.remove(oldest.unwrap_or(0));
        }
    }
}

/// Whether `told` makes `last` pointless to send: both moves of one track
/// on one session. A stop is never outdated: it ends a listen, and Jellyfin
/// counts a play at it. A progress outdates only a progress, as Subsonic
/// and Jellyfin skip it: in place of a start or a resume, they would not
/// hear the track play.
fn outdates(told: &Told, last: &Told) -> bool {
    match (told, last) {
        ((session, Heard::Report(id, now, _)), (to, Heard::Report(was, report, _))) => {
            let gives_way = match now {
                Report::Progress => *report == Report::Progress,
                _ => *report != Report::Stopped,
            };
            id == was && gives_way && Arc::ptr_eq(session, to)
        }
        _ => false,
    }
}

impl Outbox {
    /// `playing`, from that far into it, is what the services show now, or
    /// nothing when it is `None`.
    pub fn show(&mut self, playing: Option<(Play, Duration)>) {
        let told = std::time::Instant::now();
        self.now_playing = match playing {
            Some((play, at)) => Some(Now::Playing {
                play: Box::new(play),
                at,
                told,
            }),
            None if self.showing => Some(Now::Stopped),
            None => return,
        };
        self.showing = matches!(self.now_playing, Some(Now::Playing { .. }));
    }

    /// What the session `listen` came from hears of it, for the loop to send.
    pub fn tell(&mut self, listen: &Listen, heard: Heard) {
        if let Some(session) = &listen.session {
            self.heard.push((Arc::clone(session), heard));
        }
    }

    /// `track`, from `session`, was made a favourite there, or taken out,
    /// for the loop to share. One with no artist or no title is nothing a
    /// scrobbler can find.
    pub fn love(&mut self, track: &Track, session: Option<Arc<Session>>, loved: bool) {
        let track = Listen::of(track, session, SystemTime::now()).play;
        if named(&track) {
            self.loved.push(favourites::Change { track, loved });
        }
    }

    /// The favourites changed go to the scrobblers `config` shares them
    /// with, and those that wait for one it no longer does, or that is no
    /// longer in `linked`, are given up.
    pub fn share_favourites(&mut self, linked: &[Linked], config: &ScrobbleConfig) {
        let changes = std::mem::take(&mut self.loved);
        self.favourites.share(linked, &config.favourites, changes);
    }

    /// What the services heard joins their queue.
    fn queue_heard(&mut self) {
        if self.heard.is_empty() {
            return;
        }
        let hearing = &mut self.hearing;
        let waiting = &hearing.waiting;
        hearing
            .sending
            .get_or_insert_with(|| tokio::spawn(send_heard(Arc::clone(waiting))));
        let mut queue = waiting.queue();
        self.heard.drain(..).for_each(|told| queue.push(told));
        drop(queue);
        waiting.more.notify_one();
    }

    /// What waits in the backlog goes with the next drain, new listens or
    /// not: the account it goes to on the service `id` is linked. That it
    /// still refuses it is worth saying again.
    pub fn send_waiting(&mut self, id: &str) {
        self.resend = true;
        self.refusing.remove(id);
    }

    /// Whether the answer of the service `id` is the first to refuse the
    /// listens since it last took one: every track would bring it again.
    pub fn answered(&mut self, id: &'static str, answer: Answer) -> bool {
        match answer {
            Answer::Took => {
                self.refusing.remove(id);
                false
            }
            Answer::Refused(why) => self.refusing.insert(id, why).is_none(),
        }
    }

    /// Why the service `id` refuses the listens, while it does.
    pub fn refusal_of(&self, id: &str) -> Option<&str> {
        self.refusing.get(id).map(String::as_str)
    }

    /// The favourites still to share, for the way out to wait for.
    pub fn close_favourites(&mut self) -> impl Future<Output = ()> + Send + 'static {
        self.favourites.close()
    }

    /// The queue closed, for the way out: what it holds still goes, and
    /// the handle given back ends once it has.
    pub fn close(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        let hearing = std::mem::take(&mut self.hearing);
        hearing.waiting.queue().closed = true;
        hearing.waiting.more.notify_one();
        hearing.sending
    }
}

/// Sends what is queued, one at a time, until the queue is closed and
/// empty.
async fn send_heard(waiting: Arc<Waiting>) {
    loop {
        let next = {
            let mut queue = waiting.queue();
            (queue.told.pop_front(), queue.closed)
        };
        match next {
            (Some((session, heard)), _) => tell(&session, heard).await,
            (None, true) => return,
            (None, false) => waiting.more.notified().await,
        }
    }
}

/// The listens each account has not taken yet, oldest first, by the
/// account they were heard for, and the file they are kept in when there
/// is one.
#[derive(Debug, Clone, Default)]
pub struct Backlog {
    plays: Arc<Mutex<HashMap<String, VecDeque<Play>>>>,
    file: Option<Arc<KeptFile>>,
}

/// The backlog's file, and the lock that makes it this run's alone.
#[derive(Debug)]
struct KeptFile {
    path: PathBuf,
    _lock: std::fs::File,
}

/// The most listens kept back for one account.
const BACKLOG_CAP: usize = 200;

impl Backlog {
    /// The backlog kept beside the accounts.
    pub fn kept() -> Self {
        let file = crate::config::paths::scrobble_backlog_file();
        file.map(Self::kept_in).unwrap_or_default()
    }

    /// The backlog kept in `path`, as the last run left it, if no other
    /// run keeps it: two would send the same listens and write over each
    /// other's. That run's backlog, and one that does not read, which is
    /// set aside rather than written over, leave this one starting empty.
    fn kept_in(path: PathBuf) -> Self {
        let lock = match lock(&path) {
            Ok(lock) => lock,
            Err(error) => {
                tracing::warn!("scrobbling: the listens to send are not kept: {error:#}");
                return Self::default();
            }
        };
        let plays = std::fs::read(&path).map_or_else(
            |_| HashMap::new(),
            |bytes| {
                serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                    let aside = path.with_extension("unreadable");
                    tracing::warn!(
                        "scrobbling: {} does not read, set aside: {error}",
                        path.display()
                    );
                    let _ = std::fs::rename(&path, aside);
                    HashMap::new()
                })
            },
        );
        Self {
            plays: Arc::new(Mutex::new(plays)),
            file: Some(Arc::new(KeptFile { path, _lock: lock })),
        }
    }

    fn plays(&self) -> std::sync::MutexGuard<'_, HashMap<String, VecDeque<Play>>> {
        self.plays.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `plays` after what `account` owes already, the oldest dropped past
    /// the cap.
    fn push(&self, account: &str, plays: impl IntoIterator<Item = Play>) {
        let mut plays = plays.into_iter().peekable();
        if plays.peek().is_none() {
            return;
        }
        let mut all = self.plays();
        let kept = all.entry(account.to_owned()).or_default();
        kept.extend(plays);
        let over = kept.len().saturating_sub(BACKLOG_CAP);
        kept.drain(..over);
        self.save(&all);
    }

    /// The `count` oldest listens `account` owes, but those `passed`.
    fn oldest(&self, account: &str, passed: &[Play], count: usize) -> Vec<Play> {
        let all = self.plays();
        let kept = all.get(account).into_iter().flatten();
        let left = kept.filter(|k| !passed.iter().any(|p| same(k, p)));
        left.take(count).cloned().collect()
    }

    /// `plays` out of what `account` owes: the service took them, or
    /// rejected them for good. Found by what played and when, not by place,
    /// as the cap may have dropped the oldest while they were sent.
    fn remove(&self, account: &str, plays: &[Play]) {
        let mut all = self.plays();
        let Some(kept) = all.get_mut(account) else {
            return;
        };
        let before = kept.len();
        kept.retain(|k| !plays.iter().any(|p| same(k, p)));
        if kept.len() == before {
            return;
        }
        if kept.is_empty() {
            all.remove(account);
        }
        self.save(&all);
    }

    fn owes(&self, account: &str) -> bool {
        self.plays().contains_key(account)
    }

    fn save(&self, all: &HashMap<String, VecDeque<Play>>) {
        let Some(file) = &self.file else {
            return;
        };
        let written = serde_json::to_string(all)
            .map_err(anyhow::Error::from)
            .and_then(|text| write_private(&file.path, &text));
        if let Err(error) = written {
            tracing::warn!("scrobbling: could not keep the listens to send: {error:#}");
        }
    }
}

/// The lock beside `path` that one run holds for as long as it keeps the
/// backlog.
fn lock(path: &Path) -> anyhow::Result<std::fs::File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    lock.try_lock()
        .map_err(|error| anyhow::anyhow!("another run keeps them: {error}"))?;
    Ok(lock)
}

/// Whether two listens are one: what played, and when it began.
fn same(a: &Play, b: &Play) -> bool {
    (a.at, &a.artist, &a.title) == (b.at, &b.artist, &b.title)
}

/// Whom a service's listens are owed to: the account, on its server, so
/// those heard for one are never sent to another linked after it.
fn owed_by(l: &Linked) -> String {
    let account = &l.account;
    format!("{} {} {}", l.service.id(), account.server, account.name)
}

/// What a service made of the listens it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// It took one at least.
    Took,
    /// It took none, and why, in its own words.
    Refused(String),
}

/// One request to a service, and what it answered the account when it was
/// sent listens and could be reached.
type Sending = Pin<Box<dyn Future<Output = Option<(Linked, Answer)>> + Send>>;

/// What plays now, or that nothing does, as one request per service.
fn announce(linked: &[Linked], announcing: &mut Announcing, now: Now) -> Vec<Sending> {
    let order = announcing.told.fetch_add(1, Ordering::Relaxed) + 1;
    let mut sending: Vec<Sending> = Vec::new();
    for l in linked.iter().filter(|l| l.enabled).cloned() {
        let now = now.clone();
        let told = Arc::clone(&announcing.told);
        let turn = Arc::clone(announcing.turn.entry(l.service.id()).or_default());
        sending.push(Box::pin(async move {
            let _turn = turn.lock().await;
            if told.load(Ordering::Relaxed) > order {
                return None;
            }
            let told = match &now {
                // Maybe sent later than told, after its turn: a service
                // that keeps the status for the rest of the track counts
                // from where it is by then.
                Now::Playing { play, at, told } => {
                    let into = *at + told.elapsed();
                    l.service.now_playing(&l.account, play, into).await
                }
                Now::Stopped => l.service.stopped(&l.account).await,
            };
            if let Err(error) = told {
                let what = match now {
                    Now::Playing { .. } => "now playing",
                    Now::Stopped => "taking now playing back",
                };
                tracing::info!("scrobbling: {} {what} failed: {error:#}", l.service.id());
            }
            None
        }));
    }
    sending
}

/// Everything in the outbox, as one request per service, and the outbox
/// emptied. The caller runs them: spawned while the app runs, awaited on
/// the way out. What the services the tracks came from heard goes into
/// their queue instead, which runs on its own.
///
/// A service is sent the listens its own rule counts, which may be fewer
/// than the general one: teal.fm takes a short track only if it ran to the
/// end. They join the backlog of the account they were heard for, which
/// [`file`] sends from, one send at a time per service.
pub fn drain(linked: &[Linked], outbox: &mut Outbox) -> Vec<Sending> {
    outbox.queue_heard();
    let mut sending: Vec<Sending> = Vec::new();
    if let Some(now) = outbox.now_playing.take() {
        sending = announce(linked, &mut outbox.announcing, now);
    }
    let listened: Vec<Listened> = std::mem::take(&mut outbox.finished);
    let resend = std::mem::take(&mut outbox.resend);
    if listened.is_empty() && !resend {
        return sending;
    }
    for l in linked.iter().filter(|l| l.enabled).cloned() {
        let (id, owed) = (l.service.id(), owed_by(&l));
        // Behind what the account is still owed, so the order holds.
        let earned = listened
            .iter()
            .filter(|f| l.service.earned(&f.play, f.played, f.rule));
        outbox.backlog.push(&owed, earned.map(|f| f.play.clone()));
        if !outbox.backlog.owes(&owed) {
            continue;
        }
        let backlog = outbox.backlog.clone();
        let turn = Arc::clone(outbox.filing.entry(id).or_default());
        sending.push(Box::pin(async move {
            let _turn = turn.lock().await;
            let answer = file(&l, backlog).await?;
            Some((l, answer))
        }));
    }
    sending
}

/// Sends what the service owes, oldest first, as many at a time as one of
/// its requests takes, and takes out of the backlog what it took, so a
/// send cut short on the way out leaves the rest for the next run. A lot
/// it rejects goes again a listen at a time. A listen it rejects for good
/// is dropped, so it holds up none after it, but only once the service
/// takes another: teal.fm and Maloja answer a fault of the account or the
/// address as a rejection too, which would drop every listen until it is
/// mended. Any other failure stops here, and what is left waits.
async fn file(l: &Linked, backlog: Backlog) -> Option<Answer> {
    let (id, owed) = (l.service.id(), owed_by(l));
    let batch = l.service.batch().max(1);
    // The listens rejected, at the front, and how many more go one at a time.
    let (mut filed, mut rejected, mut alone) = (0, Vec::new(), 0);
    let mut refused = None;
    loop {
        let size = if alone > 0 { 1 } else { batch };
        let plays = backlog.oldest(&owed, &rejected, size);
        if plays.is_empty() {
            break;
        }
        match l.service.scrobble(&l.account, &plays).await {
            Ok(()) => {
                filed += plays.len();
                rejected.extend(plays.iter().cloned());
                backlog.remove(&owed, &std::mem::take(&mut rejected));
            }
            Err(error) if scrobbling::Rejected::in_error(&error) && plays.len() > 1 => {
                tracing::warn!("scrobbling: {id} rejected a lot, sending it one by one: {error:#}");
                alone = plays.len();
                continue;
            }
            Err(error) if scrobbling::Rejected::in_error(&error) => {
                tracing::warn!("scrobbling: {id} rejected a listen: {error:#}");
                refused = refusal(&error);
                rejected.extend(plays.iter().cloned());
            }
            Err(error) => {
                tracing::warn!("scrobbling: {id} refused a listen: {error:#}");
                refused = refusal(&error);
                break;
            }
        }
        alone = alone.saturating_sub(plays.len());
    }
    let kept = backlog.plays().get(&owed).map_or(0, VecDeque::len);
    tracing::info!("scrobbled {filed} to {id}, {kept} kept for the next try");
    match filed {
        0 => refused.map(Answer::Refused),
        _ => Some(Answer::Took),
    }
}

/// Why a service that answered refused, and nothing for one that could not
/// be reached: a listen earned on a train waits for the network.
fn refusal(error: &anyhow::Error) -> Option<String> {
    let request = error
        .chain()
        .find_map(|e| e.downcast_ref::<reqwest::Error>());
    // Maloja's and Last.fm's answers are read as JSON whatever the status:
    // a login page put in front of them is an answer all the same.
    if request.is_some_and(|e| e.is_timeout() || !e.is_decode()) {
        return None;
    }
    let said = format!("{error:#}");
    // ListenBrainz's answer and an atproto server's are in the error as
    // they came: JSON, with the words for a person in one field.
    let answer = said
        .find('{')
        .and_then(|at| serde_json::from_str::<serde_json::Value>(&said[at..]).ok());
    let words = answer.as_ref().and_then(|answer| {
        ["message", "error"]
            .iter()
            .find_map(|field| answer.get(field)?.as_str())
    });
    Some(words.map_or_else(|| said.clone(), str::to_owned))
}

/// A failure goes to the log alone: a service's own record of what played
/// is no reason to stop the music, or to say so in the status line. One left
/// unanswered is given up, for what waits behind it, and not sent again, as
/// the service may have counted it.
async fn tell(session: &Session, heard: Heard) {
    let telling = async {
        match &heard {
            Heard::Report(id, report, at) => session.report(id, *report, *at).await,
            Heard::Played(id, at) => session.played(id, *at).await,
            Heard::Began(id, from) => session.report_play(id, from.as_ref()).await,
            Heard::Streamed(stream) => session.streamed(stream).await,
        }
    };
    match tokio::time::timeout(TELL_WAIT, telling).await {
        Ok(Ok(())) => tracing::debug!("{} took {heard:?}", session.name()),
        Ok(Err(error)) => tracing::warn!("{} did not take {heard:?}: {error}", session.name()),
        Err(_) => tracing::warn!("{} did not answer {heard:?} in time", session.name()),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::config::{ApiKeys, MalojaConfig, TealfmConfig};

    #[test]
    fn a_kept_listenbrainz_account_stands_until_the_config_names_another_token_or_server() {
        let token = |token: &str, server: &str| Secret::Token {
            token: token.into(),
            server: server.into(),
        };
        let account = |server: &str| Kept {
            account: Account {
                session: "t".into(),
                server: server.into(),
                ..Account::default()
            },
            enabled: true,
        };
        let stored: HashMap<String, Kept> = [("listenbrainz".to_owned(), account(""))].into();
        let lb = "listenbrainz";
        assert!(still_linked(&stored, lb, &token("t", "")).is_some());
        assert!(
            still_linked(&stored, lb, &token("u", "")).is_none(),
            "another token"
        );
        assert!(
            still_linked(&stored, lb, &token("t", "https://lb.example.org")).is_none(),
            "a server now"
        );
        let own: HashMap<String, Kept> =
            [("listenbrainz".to_owned(), account("https://lb.example.org"))].into();
        assert!(
            still_linked(&own, lb, &token("t", "")).is_none(),
            "none now"
        );
        assert!(still_linked(&own, lb, &token("t", "lb.example.org/1/")).is_some());
        assert!(
            still_linked(&own, lb, &token("t", "https://lb.example.org/other")).is_none(),
            "another server of the same host"
        );

        // Linked over http: the token would go on being sent in clear.
        let plain: HashMap<String, Kept> =
            [("listenbrainz".to_owned(), account("http://lb.example.org"))].into();
        assert!(
            still_linked(&plain, lb, &token("t", "https://lb.example.org")).is_none(),
            "https now"
        );
        assert!(still_linked(&plain, lb, &token("t", "lb.example.org/1/")).is_some());
    }

    #[test]
    fn a_kept_maloja_account_stands_until_the_config_names_another_server_or_key() {
        let account = Account {
            session: "k".into(),
            server: "http://m.example.org".into(),
            ..Account::default()
        };
        let kept = Kept {
            account,
            enabled: true,
        };
        let stored: HashMap<String, Kept> = [("maloja".to_owned(), kept)].into();
        let stands = |url: &str, key: &str| {
            let secret = Secret::Server {
                url: url.into(),
                key: key.into(),
            };
            still_linked(&stored, "maloja", &secret).is_some()
        };
        assert!(stands("http://m.example.org/", " k "));
        assert!(stands("m.example.org", "k"), "with no scheme");
        assert!(!stands("https://m.example.org", "k"), "https now");
        assert!(!stands("http://n.example.org", "k"), "another server");
        assert!(!stands("http://m.example.org", "l"), "another key");
    }

    #[test]
    fn a_kept_lastfm_account_stands_until_the_config_names_another_key_or_secret() {
        let account = Account {
            key: "a".into(),
            secret: "s".into(),
            session: "x".into(),
            ..Account::default()
        };
        let kept = Kept {
            account,
            enabled: true,
        };
        let stored: HashMap<String, Kept> = [("lastfm".to_owned(), kept)].into();
        let named = |key: &str, secret: &str| Secret::Keys {
            key: key.into(),
            secret: secret.into(),
        };
        for (secret, stands) in [
            (named(" a ", "s"), true),
            (named("b", "s"), false),
            (named("a", "t"), false),
        ] {
            let kept = still_linked(&stored, "lastfm", &secret);
            assert_eq!(kept.is_some(), stands, "{secret:?}");
        }
        // Nor once the config names no key at all: that links with
        // sonora's, which an account linked so carries.
        assert!(still_linked(&stored, "lastfm", &Secret::None).is_none());
        let page = scrobbling::services()[0].approval(&Secret::None);
        let page = page.expect("a page to approve on");
        let (_, key) = page.split_once("api_key=").expect("its key");
        let (key, _) = key.split_once('&').expect("then where to come back");
        let mut stored = stored;
        stored.get_mut("lastfm").expect("kept").account.key = key.to_owned();
        assert!(still_linked(&stored, "lastfm", &Secret::None).is_some());
    }

    #[test]
    fn the_account_file_keeps_the_switch_beside_the_account_as_it_always_did() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-scrobble-{}", std::process::id()));
        let file = dir.join("scrobble.json");
        std::fs::create_dir_all(&dir).expect("a folder");
        // As a release before the switch left sonora's `Account` wrote it.
        std::fs::write(
            &file,
            r#"{"listenbrainz":{"session":"t","name":"me","enabled":true},"maloja":{"session":"k","enabled":false}}"#,
        )
        .expect("a file");
        let kept = load(&file);
        assert!(kept["listenbrainz"].enabled && kept["listenbrainz"].account.session == "t");
        assert!(!kept["maloja"].enabled);

        let linked = Linked {
            service: scrobbling::services().remove(2),
            account: kept["listenbrainz"].account.clone(),
            enabled: false,
        };
        save(&file, &[linked]).expect("saved");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&file).expect("there").permissions();
            assert_eq!(mode.mode() & 0o777, 0o600, "its owner's alone");
        }
        let again = load(&file);
        assert!(!again["listenbrainz"].enabled, "the switch is written back");
        assert_eq!(again["listenbrainz"].account.name, "me");
        let config = ScrobbleConfig {
            listenbrainz: Some("t".into()),
            ..ScrobbleConfig::default()
        };
        let next_run = super::kept(&config, Some(&file));
        let _ = std::fs::remove_dir_all(dir);
        assert!(matches!(next_run.as_slice(), [l] if !l.enabled), "and read");
    }

    #[test]
    fn accounts_that_cannot_be_written_leave_the_last_ones() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-accounts-{}", std::process::id()));
        let file = dir.join("scrobble.json");
        // A folder in the place of the new file, written beside it first.
        std::fs::create_dir_all(file.with_extension("tmp")).expect("a folder");
        let kept = r#"{"lastfm":{"session":"s","enabled":true}}"#;
        std::fs::write(&file, kept).expect("a file");
        let saved = save(&file, &[]);
        let left = std::fs::read_to_string(&file).expect("a file");
        let _ = std::fs::remove_dir_all(dir);
        assert!(saved.is_err());
        assert_eq!(left, kept);
    }

    #[test]
    fn a_service_approved_in_the_browser_is_linked_after_those_that_answer_at_once() {
        let config = ScrobbleConfig {
            lastfm: Some(ApiKeys {
                key: "k".into(),
                secret: "s".into(),
            }),
            librefm: true,
            listenbrainz: Some("t".into()),
            tealfm: Some(TealfmConfig {
                handle: "alice.bsky.social".into(),
                password: "p".into(),
            }),
            ..ScrobbleConfig::default()
        };
        assert_eq!(
            unlinked(&config, &[]),
            ["listenbrainz", "tealfm", "lastfm", "librefm"]
        );
        let lastfm = Linked {
            service: scrobbling::services().remove(0),
            account: Account::default(),
            enabled: false,
        };
        assert_eq!(
            unlinked(&config, &[lastfm]),
            ["listenbrainz", "tealfm", "librefm"],
            "linked already, off or not"
        );
    }

    #[test]
    fn a_tealfm_account_links_with_the_handle_and_app_password_the_config_names() {
        let config = ScrobbleConfig {
            tealfm: Some(TealfmConfig {
                handle: "alice.bsky.social".into(),
                password: "abcd-efgh-ijkl-mnop".into(),
            }),
            ..Default::default()
        };
        assert!(configured(&config));
        assert!(matches!(
            secret_for(&config, "tealfm"),
            Some(Secret::Password { identifier, password })
                if identifier == "alice.bsky.social" && password == "abcd-efgh-ijkl-mnop"
        ));

        // sonora keeps the app password as the account's session.
        let kept = |password: &str| Kept {
            account: Account {
                key: "did:plc:alice".into(),
                session: password.into(),
                name: "alice.bsky.social".into(),
                ..Account::default()
            },
            enabled: true,
        };
        let secret = secret_for(&config, "tealfm").expect("a secret");
        let stored: HashMap<String, Kept> =
            [("tealfm".to_owned(), kept("abcd-efgh-ijkl-mnop"))].into();
        assert!(still_linked(&stored, "tealfm", &secret).is_some());
        let revoked: HashMap<String, Kept> = [("tealfm".to_owned(), kept("old"))].into();
        assert!(
            still_linked(&revoked, "tealfm", &secret).is_none(),
            "another app password in the config links the account again"
        );
        let with = |handle: &str| {
            let mut config = config.clone();
            if let Some(t) = config.tealfm.as_mut() {
                t.handle = handle.into();
            }
            secret_for(&config, "tealfm").expect("a secret")
        };
        assert!(
            still_linked(&stored, "tealfm", &with(" @Alice.bsky.social ")).is_some(),
            "the same handle, written as one is shown"
        );
        assert!(still_linked(&stored, "tealfm", &with("did:plc:alice")).is_some());
        assert!(
            still_linked(&stored, "tealfm", &with("bob.example")).is_none(),
            "another account in the config links that one"
        );

        let half = |handle: &str, password: &str| ScrobbleConfig {
            tealfm: Some(TealfmConfig {
                handle: handle.into(),
                password: password.into(),
            }),
            ..Default::default()
        };
        for typed_so_far in [half("alice.bsky.social", " "), half("", "abcd")] {
            assert!(
                secret_for(&typed_so_far, "tealfm").is_none(),
                "half an account is not tried, and not refused at every start"
            );
        }

        let tealfm = scrobbling::services()
            .into_iter()
            .find(|s| s.id() == "tealfm")
            .expect("sonora offers teal.fm");
        let linked = Linked {
            service: tealfm,
            account: kept("p").account,
            enabled: true,
        };
        assert_eq!(linked.label(), "teal.fm");
    }

    #[test]
    fn the_status_line_calls_each_service_by_its_name_or_the_account_by_its_own() {
        let label = |id: &str, name: &str| {
            Linked {
                service: scrobbling::services()
                    .into_iter()
                    .find(|s| s.id() == id)
                    .expect("sonora offers it"),
                account: Account {
                    name: name.into(),
                    ..Account::default()
                },
                enabled: true,
            }
            .label()
        };
        assert_eq!(label("lastfm", "someone"), "Last.fm");
        assert_eq!(label("librefm", "someone"), "Libre.fm");
        assert_eq!(label("tealfm", "alice.bsky.social"), "teal.fm");
        assert_eq!(label("maloja", "My Maloja"), "My Maloja");
        assert_eq!(label("maloja", ""), "maloja", "with no name, the id");
    }

    #[test]
    fn a_listenbrainz_account_on_a_server_of_ones_own_is_named_by_its_host() {
        let on = |server: &str| {
            Linked {
                service: scrobbling::services().remove(2),
                account: Account {
                    server: server.into(),
                    ..Account::default()
                },
                enabled: true,
            }
            .label()
        };
        assert_eq!(on(""), "ListenBrainz");
        assert_eq!(
            on("http://ms.local:9078/api/listenbrainz"),
            "ListenBrainz on ms.local:9078"
        );
    }

    #[test]
    fn a_listenbrainz_server_goes_with_the_token_and_none_is_listenbrainz_org() {
        let mut config = ScrobbleConfig {
            listenbrainz: Some("t".into()),
            ..Default::default()
        };
        assert!(matches!(
            secret_for(&config, "listenbrainz"),
            Some(Secret::Token { token, server }) if token == "t" && server.is_empty()
        ));
        config.listenbrainz_server = Some("https://lb.example.org".into());
        assert!(matches!(
            secret_for(&config, "listenbrainz"),
            Some(Secret::Token { server, .. }) if server == "https://lb.example.org"
        ));
    }

    #[test]
    fn a_librefm_account_is_kept_as_the_config_names_nothing_it_could_differ_from() {
        let account = Account {
            session: "s".into(),
            ..Account::default()
        };
        let kept = Kept {
            account,
            enabled: true,
        };
        let stored = HashMap::from([("librefm".to_owned(), kept)]);
        assert!(still_linked(&stored, "librefm", &Secret::None).is_some());
    }

    #[test]
    fn the_config_gives_each_service_what_it_links_with() {
        let config = ScrobbleConfig {
            lastfm: Some(ApiKeys {
                key: "k".into(),
                secret: "s".into(),
            }),
            librefm: true,
            listenbrainz: Some("  ".into()),
            listenbrainz_server: None,
            maloja: Some(MalojaConfig {
                url: "https://m".into(),
                key: "mk".into(),
            }),
            tealfm: None,
            ..ScrobbleConfig::default()
        };
        assert!(
            matches!(secret_for(&config, "lastfm"), Some(Secret::Keys { key, secret }) if key == "k" && secret == "s")
        );
        assert!(matches!(secret_for(&config, "librefm"), Some(Secret::None)));
        assert!(
            secret_for(&config, "listenbrainz").is_none(),
            "a blank token names nothing"
        );
        assert!(
            matches!(secret_for(&config, "maloja"), Some(Secret::Server { url, .. }) if url == "https://m")
        );
        assert!(secret_for(&ScrobbleConfig::default(), "lastfm").is_none());
        // Named with no key, it is linked in the browser as Libre.fm is;
        // with half a pair, not at all.
        let keys = |key: &str, secret: &str| ScrobbleConfig {
            lastfm: Some(crate::config::ApiKeys {
                key: key.into(),
                secret: secret.into(),
            }),
            ..Default::default()
        };
        assert!(matches!(
            secret_for(&keys("", " "), "lastfm"),
            Some(Secret::None)
        ));
        assert!(approved_in_browser("lastfm"));
        assert!(secret_for(&keys("k", ""), "lastfm").is_none());
        assert!(secret_for(&keys("", "s"), "lastfm").is_none());
    }

    #[test]
    fn half_a_lastfm_or_maloja_pair_is_not_tried() {
        let lastfm = |key: &str, secret: &str| ScrobbleConfig {
            lastfm: Some(ApiKeys {
                key: key.into(),
                secret: secret.into(),
            }),
            ..Default::default()
        };
        let maloja = |url: &str, key: &str| ScrobbleConfig {
            maloja: Some(MalojaConfig {
                url: url.into(),
                key: key.into(),
            }),
            ..Default::default()
        };
        for half in [
            lastfm("k", " "),
            lastfm("", "s"),
            maloja("https://m", ""),
            maloja(" ", "k"),
        ] {
            assert!(!configured(&half), "{half:?}");
        }
    }

    #[test]
    fn each_service_owes_its_own_listens_oldest_first_up_to_a_cap() {
        let backlog = Backlog::default();
        let titles = |plays: Vec<Play>| plays.into_iter().map(|p| p.title).collect::<Vec<_>>();
        backlog.push("lastfm", [song("one"), song("two")]);
        backlog.push("listenbrainz", []);
        assert!(
            !backlog.owes("listenbrainz"),
            "another service owes nothing"
        );
        assert_eq!(titles(backlog.oldest("lastfm", &[], 5)), ["one", "two"]);
        let passed = [song("one")];
        assert_eq!(titles(backlog.oldest("lastfm", &passed, 5)), ["two"]);
        // By what it is, not where: the cap may have moved it.
        let passed = [song("two")];
        assert_eq!(titles(backlog.oldest("lastfm", &passed, 5)), ["one"]);
        backlog.remove("lastfm", &[song("two"), song("one")]);
        assert!(!backlog.owes("lastfm"), "taken out once taken");

        backlog.push("lastfm", (0..BACKLOG_CAP + 5).map(|i| song(&i.to_string())));
        let kept = backlog.oldest("lastfm", &[], BACKLOG_CAP + 5);
        assert_eq!(kept.len(), BACKLOG_CAP);
        assert_eq!(kept[0].title, "5", "the oldest go first");
    }

    #[test]
    fn a_listen_names_every_credited_artist_and_the_tracks_place_on_its_album() {
        let mut track = Track::sample("Song", "Someone, Guest", Duration::from_secs(200));
        let play = play_of(&track, SystemTime::UNIX_EPOCH).expect("a listen");
        assert!(play.artists.is_empty(), "no artist credited apart");
        assert_eq!((play.track_number, play.disc_number), (None, None));

        track.credited = vec!["Someone".into(), "Guest".into()];
        track.track_number = Some(3);
        track.disc_number = Some(2);
        let play = play_of(&track, SystemTime::UNIX_EPOCH).expect("a listen");
        assert_eq!(play.artists, ["Someone", "Guest"]);
        assert_eq!((play.track_number, play.disc_number), (Some(3), Some(2)));
    }

    #[test]
    fn a_listen_of_a_public_service_names_it_and_links_to_the_song_there() {
        use music::features::ServiceIds;
        use scrobbling::SourceIds;
        let mut track = Track {
            id: TrackId::from("tr-1"),
            album_id: Some("al-1".into()),
            artists: ["ar-1", "ar-2"]
                .map(|id| crate::domain::Credit {
                    id: id.into(),
                    name: id.to_uppercase(),
                })
                .into(),
            ..Track::sample("Song", "Someone", Duration::from_secs(200))
        };
        let source = |session: Option<Arc<Session>>, track: &Track| {
            Listen::of(track, session, SystemTime::UNIX_EPOCH)
                .play
                .source
        };
        let page = source(Some(Session::sample_public(ServiceIds::Page)), &track)
            .expect("a song of a public service");
        assert_eq!(
            (page.domain.as_str(), page.name.as_str(), page.url.as_str()),
            ("sample.test", "Sample", "https://sample.test/track/tr-1")
        );
        assert!(matches!(page.ids, SourceIds::None), "the page alone");

        let spotify = source(Some(Session::sample_public(ServiceIds::Spotify)), &track);
        let Some(SourceIds::Spotify { album, artists }) = spotify.map(|s| s.ids) else {
            panic!("Spotify's own links");
        };
        assert_eq!(album.as_deref(), Some("https://sample.test/album/al-1"));
        assert_eq!(
            artists,
            [
                "https://sample.test/artist/ar-1",
                "https://sample.test/artist/ar-2"
            ]
        );
        track.album_id = Some(String::new());
        let spotify = source(Some(Session::sample_public(ServiceIds::Spotify)), &track);
        assert!(
            matches!(
                spotify.map(|s| s.ids),
                Some(SourceIds::Spotify { album: None, .. })
            ),
            "no album, no link to it"
        );

        let youtube = source(Some(Session::sample_public(ServiceIds::YouTube)), &track);
        assert!(
            matches!(youtube.map(|s| s.ids), Some(SourceIds::YouTube(video)) if video == "tr-1"),
            "the video is the song"
        );

        // A server of the listener's own, a file or a song with no id has
        // no public page, and a listen with no session no service.
        let own = Session::sample_sharing(true, false);
        assert!(source(Some(own), &track).is_none());
        assert!(source(None, &track).is_none());
        let public = || Some(Session::sample_public(ServiceIds::Page));
        track.id = TrackId::from("local:/music/song.flac");
        assert!(source(public(), &track).is_none(), "a file");
        track.id = TrackId::from("");
        assert!(source(public(), &track).is_none(), "no id");
    }

    #[test]
    fn a_service_kept_out_of_the_scrobblers_sends_none_of_its_plays_but_a_file_still_goes() {
        use crate::catalogue::Provider;
        use crate::config::ProviderKind;
        let config = ScrobbleConfig {
            skip_providers: [ProviderKind::Tidal].into(),
            ..ScrobbleConfig::default()
        };
        let scrobbled = |provider: Arc<dyn Provider>, track: &Track| {
            let session = Some(Session::sample_on(provider));
            let listen = Listen::of(track, session, SystemTime::UNIX_EPOCH);
            listen.scrobbled(&config).is_some()
        };
        let tidal = || Arc::new(tidal::TidalProvider::new());
        let mut track = Track::sample("Song", "Someone", Duration::from_secs(200));
        assert!(!scrobbled(tidal(), &track), "TIDAL's own");
        let deezer = Arc::new(deezer::DeezerProvider::new());
        assert!(scrobbled(deezer, &track), "another service's");
        assert!(
            Listen::of(&track, None, SystemTime::UNIX_EPOCH)
                .scrobbled(&config)
                .is_some(),
            "from no service"
        );
        track.id = TrackId::from("local:/music/song.flac");
        assert!(scrobbled(tidal(), &track), "a file");
    }

    #[test]
    fn a_track_is_a_listen_only_with_an_artist_and_a_title() {
        let mut track = Track::sample("Song", "Someone", Duration::from_secs(200));
        track.album = String::new();
        let play = play_of(&track, SystemTime::UNIX_EPOCH).expect("a listen");
        assert_eq!(
            (play.artist.as_str(), play.title.as_str()),
            ("Someone", "Song")
        );
        assert!(play.album.is_none(), "an empty album is no album");
        let rule = Threshold::default();
        assert!(play.earned(Duration::from_secs(100), rule), "half of it");
        assert!(!play.earned(Duration::from_secs(99), rule));
        assert!(play.isrc.is_none());

        // Which recording it is, for a service that looks it up by that.
        track.isrc = Some("USCO15900003".into());
        let play = play_of(&track, SystemTime::UNIX_EPOCH).expect("a listen");
        assert_eq!(play.isrc.as_deref(), Some("USCO15900003"));

        track.artist = String::new();
        assert!(play_of(&track, SystemTime::UNIX_EPOCH).is_none());
    }

    #[test]
    fn the_outbox_is_emptied_into_one_request_per_service_and_kind() {
        let service = scrobbling::services().remove(2);
        let linked = Linked {
            service,
            account: Account {
                session: "t".into(),
                ..Account::default()
            },
            enabled: true,
        };
        let play = play_of(
            &Track::sample("Song", "Someone", Duration::from_secs(200)),
            SystemTime::UNIX_EPOCH,
        )
        .expect("a listen");
        let mut outbox = Outbox {
            now_playing: showing("Song"),
            finished: vec![listened(&play, 200), listened(&play, 200)],
            ..Outbox::default()
        };
        let sending = drain(std::slice::from_ref(&linked), &mut outbox);
        assert_eq!(sending.len(), 2, "one now-playing, one batch of listens");
        assert!(outbox.now_playing.is_none() && outbox.finished.is_empty());

        let off = Linked {
            enabled: false,
            ..linked
        };
        let short = play_of(
            &Track::sample("S", "A", Duration::from_secs(60)),
            SystemTime::UNIX_EPOCH,
        )
        .expect("a listen");
        outbox.finished.push(listened(&short, 60));
        assert!(
            drain(&[off], &mut outbox).is_empty(),
            "a switched-off account sends nothing"
        );
        assert_eq!(linked_label(), "ListenBrainz");
    }

    #[test]
    fn the_share_a_listen_needs_is_the_config_s_within_what_the_services_allow() {
        let rule = |percent, four_minutes| {
            threshold(&ScrobbleConfig {
                percent,
                four_minutes,
                ..ScrobbleConfig::default()
            })
        };
        let threshold = |percent, full_play| Threshold { percent, full_play };
        assert_eq!(rule(None, None), Threshold::default(), "none set");
        assert_eq!(rule(Some(80), Some(false)), threshold(80, false));
        assert_eq!(rule(Some(30), None), threshold(50, true), "half at least");
        assert_eq!(rule(Some(120), None), threshold(100, true));
        assert_eq!(rule(Some(300), None), threshold(100, true));
        assert_eq!(rule(Some(-1), None), threshold(50, true));
    }

    fn listened(play: &Play, seconds: u64) -> Listened {
        Listened {
            play: play.clone(),
            played: Duration::from_secs(seconds),
            rule: Threshold::default(),
        }
    }

    /// A service that files what it is sent, refuses the title it is told
    /// to, and with `whole` counts a listen only if it played to the end.
    #[derive(Default)]
    struct Fake {
        whole: bool,
        refuse: Mutex<Option<String>>,
        /// A title it refuses for good, as a service answers a listen it
        /// will never take.
        reject: Mutex<Option<String>>,
        filed: Mutex<Vec<String>>,
        /// What it was told plays now, in the order it heard.
        playing: Mutex<Vec<String>>,
        /// How far into each the track was said to be.
        into: Mutex<Vec<Duration>>,
        /// How many times it was told nothing plays any more.
        stopped: Mutex<usize>,
        /// How many listens one call takes. Unset, it says none, which is
        /// taken as one.
        batch: usize,
        /// Its id, `fake` when unset: a backlog is kept by service.
        name: &'static str,
        /// How many listens each call sent.
        calls: Mutex<Vec<usize>>,
        /// A title whose call does not answer until this is cleared, as a
        /// service gone quiet.
        stall: Mutex<Option<String>>,
        /// Whether no call gets through to it, as with the network down.
        cut_off: std::sync::atomic::AtomicBool,
    }

    #[async_trait::async_trait]
    impl Service for Fake {
        fn id(&self) -> &'static str {
            if self.name.is_empty() {
                "fake"
            } else {
                self.name
            }
        }

        fn link(&self) -> scrobbling::Link {
            scrobbling::Link::Token
        }

        async fn connect(&self, _: Secret) -> anyhow::Result<Account> {
            Ok(Account::default())
        }

        fn earned(&self, play: &Play, played: Duration, rule: Threshold) -> bool {
            play.earned(played, rule) && (!self.whole || played >= play.duration)
        }

        async fn now_playing(&self, _: &Account, play: &Play, at: Duration) -> anyhow::Result<()> {
            self.playing.lock().expect("lock").push(play.title.clone());
            self.into.lock().expect("lock").push(at);
            Ok(())
        }

        async fn stopped(&self, _: &Account) -> anyhow::Result<()> {
            *self.stopped.lock().expect("lock") += 1;
            Ok(())
        }

        fn batch(&self) -> usize {
            self.batch
        }

        /// A call that fails files none of its listens.
        async fn scrobble(&self, _: &Account, plays: &[Play]) -> anyhow::Result<()> {
            self.calls.lock().expect("lock").push(plays.len());
            let is = |of: &Mutex<Option<String>>, play: &Play| {
                of.lock().expect("lock").as_deref() == Some(play.title.as_str())
            };
            for play in plays {
                // Asked again at once, so a test can clear it and see the
                // call answer.
                futures::future::poll_fn(|cx| match is(&self.stall, play) {
                    true => {
                        cx.waker().wake_by_ref();
                        std::task::Poll::Pending
                    }
                    false => std::task::Poll::Ready(()),
                })
                .await;
                if is(&self.refuse, play) {
                    anyhow::bail!("refused {}", play.title);
                }
                if self.cut_off.load(Ordering::Relaxed) {
                    // The one error reqwest gives without a request made.
                    let error = reqwest::Proxy::http("http://[").expect_err("no address");
                    return Err(anyhow::Error::new(error).context("cannot reach fake"));
                }
                if is(&self.reject, play) {
                    let why = format!("rejected {}", play.title);
                    return Err(scrobbling::Rejected(why).into());
                }
            }
            let titles = plays.iter().map(|p| p.title.clone());
            self.filed.lock().expect("lock").extend(titles);
            Ok(())
        }
    }

    fn linked_to(fake: &Arc<Fake>) -> Linked {
        Linked {
            service: Arc::clone(fake) as Arc<dyn Service>,
            account: Account::default(),
            enabled: true,
        }
    }

    /// A track as the scrobblers take it, if they take it.
    fn play_of(track: &Track, at: SystemTime) -> Option<Play> {
        let config = ScrobbleConfig::default();
        Listen::of(track, None, at).scrobbled(&config).cloned()
    }

    fn song(title: &str) -> Play {
        play_of(
            &Track::sample(title, "Someone", Duration::from_secs(100)),
            SystemTime::UNIX_EPOCH,
        )
        .expect("a listen")
    }

    /// `title` shown as playing from its start.
    fn showing(title: &str) -> Option<Now> {
        let mut outbox = Outbox::default();
        outbox.show(Some((song(title), Duration::ZERO)));
        outbox.now_playing
    }

    fn send(linked: &[Linked], outbox: &mut Outbox) {
        futures::executor::block_on(futures::future::join_all(drain(linked, outbox)));
    }

    /// What the services answered to what was in the outbox.
    fn answers(linked: &Linked, outbox: &mut Outbox) -> Vec<(&'static str, Answer)> {
        let sending = drain(std::slice::from_ref(linked), outbox);
        let answered = futures::executor::block_on(futures::future::join_all(sending));
        let answered = answered.into_iter().flatten();
        answered
            .map(|(l, answer)| (l.service.id(), answer))
            .collect()
    }

    #[test]
    fn a_service_that_takes_nothing_says_why_and_one_out_of_reach_says_nothing() {
        let fake = Arc::new(Fake::default());
        let linked = linked_to(&fake);
        let mut outbox = Outbox::default();
        let mut hear = |title: &str| {
            outbox.finished = vec![listened(&song(title), 100)];
            answers(&linked, &mut outbox)
        };

        *fake.refuse.lock().expect("lock") = Some("One".into());
        let refused = |why: &str| vec![("fake", Answer::Refused(why.into()))];
        assert_eq!(hear("One"), refused("refused One"));
        // A fault of the account, which some answer as a listen rejected.
        *fake.refuse.lock().expect("lock") = None;
        *fake.reject.lock().expect("lock") = Some("One".into());
        fake.cut_off.store(true, Ordering::Relaxed);
        assert_eq!(hear("Two"), [], "a train's tunnel is not worth a word");
        fake.cut_off.store(false, Ordering::Relaxed);
        assert_eq!(hear("Three"), [("fake", Answer::Took)]);

        *fake.reject.lock().expect("lock") = Some("Four".into());
        let why = "the scrobbling service rejected the listens: rejected Four";
        assert_eq!(hear("Four"), refused(why));
        assert_eq!(hear("Five"), [("fake", Answer::Took)], "the rest go");
    }

    #[test]
    fn a_refusal_is_told_in_the_words_of_the_service_s_answer() {
        // As ListenBrainz answered an account whose address was not
        // verified, the rest of its message left out.
        let listenbrainz = anyhow::anyhow!(
            "listenbrainz refused the request (401 Unauthorized): {}",
            r#"{"code":401,"error":"The listens were rejected because your MetaBrainz account does not have a verified email address."}"#
        );
        assert_eq!(
            refusal(&listenbrainz).as_deref(),
            Some(
                "The listens were rejected because your MetaBrainz account \
                 does not have a verified email address."
            )
        );
        // An atproto server names the fault in `error` and says it in
        // `message`.
        let atproto = anyhow::anyhow!(
            "the atproto server refused putRecord (403 Forbidden): {}",
            r#"{"error":"AccountTakedown","message":"Account has been taken down"}"#
        );
        assert_eq!(
            refusal(&atproto).as_deref(),
            Some("Account has been taken down")
        );
        for plain in [
            "the scrobbling service refused the request (9): Invalid session key",
            "listenbrainz refused the request (502 Bad Gateway): {oops",
        ] {
            let error = anyhow::anyhow!("{plain}");
            assert_eq!(refusal(&error).as_deref(), Some(plain));
        }
    }

    /// A server on this machine that answers one request, then is gone:
    /// its address, and the thread it runs on.
    fn answers_once(
        status: &'static str,
        page: &'static str,
    ) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}", server.local_addr().expect("address"));
        let answering = std::thread::spawn(move || {
            let (mut client, _) = server.accept().expect("a request");
            let _ = client.read(&mut [0; 1024]);
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}", page.len());
            write!(client, "{head}\r\nConnection: close\r\n\r\n{page}").expect("answered");
        });
        (address, answering)
    }

    #[tokio::test]
    async fn a_page_where_the_answer_should_be_is_a_refusal_and_a_closed_port_is_not() {
        crate::config::install_tls_provider();
        let (address, answering) = answers_once("403 Forbidden", "<html>Sign in</html>");
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client");
        let answer = client.get(&address).send().await.expect("an answer");
        let unread = answer.json::<serde_json::Value>().await;
        let unread = unread.expect_err("no JSON");
        let error = anyhow::Error::new(unread).context("cannot read the maloja answer (403)");
        let said = refusal(&error).expect("a refusal");
        assert!(
            said.starts_with("cannot read the maloja answer (403)"),
            "{said}"
        );

        answering.join().expect("answered");
        let closed = client.get(&address).send().await;
        let closed = anyhow::Error::new(closed.expect_err("nobody listens"));
        assert_eq!(refusal(&closed), None);
    }

    #[tokio::test]
    async fn a_linked_account_is_logged_without_the_name_of_its_user() {
        use crate::config::log;
        crate::config::install_tls_provider();
        let valid = r#"{"valid":true,"user_name":"colin-lb"}"#;
        let (address, answering) = answers_once("200 OK", valid);
        let config = ScrobbleConfig {
            listenbrainz: Some("t".into()),
            listenbrainz_server: Some(address),
            ..Default::default()
        };
        let file = log::tests::Sink::default();
        let logging = tracing::subscriber::set_default(log::to(file.clone()));
        let linked = link(&config, "listenbrainz").await;
        drop(logging);
        answering.join().expect("answered");
        let linked = linked.expect("the token is right").expect("it is named");
        assert_eq!(linked.account.name, "colin-lb", "Settings shows it");
        let written = file.text();
        assert!(written.contains("linked listenbrainz"), "{written}");
        assert!(!written.contains("colin-lb"), "{written}");
        // The actions that carry one are logged as this, at debug level.
        assert_eq!(format!("{linked:?}"), "listenbrainz");
    }

    #[tokio::test]
    async fn a_tealfm_account_that_cannot_be_linked_is_logged_without_naming_it() {
        use crate::config::log;
        // An identity teal.fm has no use for is refused before the network
        // is asked anything. The surname goes only with all that was typed.
        let config = ScrobbleConfig {
            tealfm: Some(TealfmConfig {
                handle: "did:key:Jo Smith".into(),
                password: "p".into(),
            }),
            ..Default::default()
        };
        let file = log::tests::Sink::default();
        let logging = tracing::subscriber::set_default(log::to(file.clone()));
        let refused = link(&config, "tealfm").await.err();
        drop(logging);
        let why = "teal.fm cannot use the identity ";
        assert_eq!(refused, Some(format!("{why}did:key:Jo Smith")));
        let written = file.text();
        let logged = format!("could not link tealfm: {why}<user>");
        assert!(written.contains(&logged), "{written}");
        assert!(!written.contains("Smith"), "{written}");
    }

    #[test]
    fn neither_the_tealfm_handle_typed_nor_its_identity_is_in_the_logged_reason() {
        let typed = " @Jo@Example.org ";
        for (said, logged) in [
            // As sonora says it, and as it was typed.
            (
                "cannot resolve the handle jo@example.org: the atproto server refused",
                "cannot resolve the handle <user>: the atproto server refused",
            ),
            ("no such account: Jo@Example.org", "no such account: <user>"),
            (
                "the did document of did:plc:abc names no pds",
                "the did document of <user> names no pds",
            ),
            (
                "error sending request for url (https://plc.directory/did:plc:abc)",
                "error sending request for url <user>",
            ),
        ] {
            assert_eq!(unnamed(said, typed), logged);
        }
        // Another service's, which names no teal.fm account.
        let maloja = "cannot reach the maloja server";
        assert_eq!(unnamed(maloja, ""), maloja);
    }

    #[test]
    fn a_service_is_sent_only_the_listens_its_own_rule_counts() {
        let loose = Arc::new(Fake::default());
        let strict = Arc::new(Fake {
            whole: true,
            name: "strict",
            ..Fake::default()
        });
        let mut outbox = Outbox {
            finished: vec![listened(&song("Half"), 60), listened(&song("Whole"), 100)],
            ..Outbox::default()
        };
        send(&[linked_to(&loose), linked_to(&strict)], &mut outbox);
        assert_eq!(*loose.filed.lock().expect("lock"), ["Half", "Whole"]);
        assert_eq!(
            *strict.filed.lock().expect("lock"),
            ["Whole"],
            "a listen skipped before the end is not one to this service"
        );

        // Weighed by the rule it was heard under, the config's.
        let stricter = Threshold {
            percent: 80,
            full_play: true,
        };
        let mut outbox = Outbox {
            finished: vec![Listened {
                rule: stricter,
                ..listened(&song("Most"), 60)
            }],
            ..Outbox::default()
        };
        send(&[linked_to(&loose)], &mut outbox);
        assert_eq!(*loose.filed.lock().expect("lock"), ["Half", "Whole"]);
    }

    #[test]
    fn a_service_is_never_told_of_a_track_older_than_the_last_it_heard() {
        let fake = Arc::new(Fake::default());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            now_playing: showing("Skipped"),
            ..Outbox::default()
        };
        let skipped = drain(&linked, &mut outbox);
        outbox.now_playing = showing("Next");
        let next = drain(&linked, &mut outbox);
        // The request for the next track goes out first.
        let both = next.into_iter().chain(skipped);
        futures::executor::block_on(futures::future::join_all(both));
        assert_eq!(*fake.playing.lock().expect("lock"), ["Next"]);
    }

    /// A service whose now-playing calls each wait to be let through.
    struct Gated {
        heard: Mutex<Vec<String>>,
        open: tokio::sync::Semaphore,
    }

    #[async_trait::async_trait]
    impl Service for Gated {
        fn id(&self) -> &'static str {
            "gated"
        }

        fn link(&self) -> scrobbling::Link {
            scrobbling::Link::Token
        }

        async fn connect(&self, _: Secret) -> anyhow::Result<Account> {
            Ok(Account::default())
        }

        async fn now_playing(&self, _: &Account, play: &Play, _: Duration) -> anyhow::Result<()> {
            self.heard.lock().expect("lock").push(play.title.clone());
            self.open.acquire().await?.forget();
            Ok(())
        }

        async fn scrobble(&self, _: &Account, _: &[Play]) -> anyhow::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn skips_made_while_a_track_is_told_send_the_newest_alone_once_it_answers() {
        use futures::FutureExt;
        let gated = Arc::new(Gated {
            heard: Mutex::default(),
            open: tokio::sync::Semaphore::new(0),
        });
        let linked = [Linked {
            service: Arc::clone(&gated) as Arc<dyn Service>,
            account: Account::default(),
            enabled: true,
        }];
        let mut outbox = Outbox::default();
        let mut tell = |title: &str| {
            outbox.now_playing = showing(title);
            drain(&linked, &mut outbox)
        };
        let mut playing = tell("Playing").pop().expect("a request");
        assert!((&mut playing).now_or_never().is_none());
        let mut skips: Vec<Sending> = ["Skipped", "Next"]
            .into_iter()
            .flat_map(&mut tell)
            .collect();
        for skip in &mut skips {
            assert!(skip.now_or_never().is_none());
        }
        assert_eq!(*gated.heard.lock().expect("lock"), ["Playing"]);
        gated.open.add_permits(3);
        futures::executor::block_on(futures::future::join_all(
            skips.into_iter().chain([playing]),
        ));
        assert_eq!(*gated.heard.lock().expect("lock"), ["Playing", "Next"]);
    }

    /// A service whose now-playing request never answers.
    struct Stuck;

    #[async_trait::async_trait]
    impl Service for Stuck {
        fn id(&self) -> &'static str {
            "stuck"
        }

        fn link(&self) -> scrobbling::Link {
            scrobbling::Link::Token
        }

        async fn connect(&self, _: Secret) -> anyhow::Result<Account> {
            Ok(Account::default())
        }

        async fn now_playing(&self, _: &Account, _: &Play, _: Duration) -> anyhow::Result<()> {
            std::future::pending().await
        }

        async fn scrobble(&self, _: &Account, _: &[Play]) -> anyhow::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn what_plays_now_is_told_as_far_in_as_the_track_is_when_it_goes_out() {
        // Sent late, behind a slow request: a service that keeps the
        // status for the rest of the track would keep it past its end.
        let fake = Arc::new(Fake::default());
        let told = std::time::Instant::now() - Duration::from_secs(30);
        let late = Now::Playing {
            play: Box::new(song("Playing")),
            at: Duration::from_secs(5),
            told,
        };
        let mut outbox = Outbox {
            now_playing: Some(late),
            ..Outbox::default()
        };
        send(&[linked_to(&fake)], &mut outbox);
        let into = fake.into.lock().expect("lock")[0];
        assert!((35..45).contains(&into.as_secs()), "{into:?}");
    }

    #[test]
    fn a_service_shows_the_track_from_where_it_plays_and_nothing_once_it_stops() {
        let fake = Arc::new(Fake::default());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox::default();
        outbox.show(Some((song("Playing"), Duration::from_secs(42))));
        send(&linked, &mut outbox);
        outbox.show(None);
        send(&linked, &mut outbox);
        // Showing nothing, it has nothing to take back.
        outbox.show(None);
        send(&linked, &mut outbox);
        assert_eq!(*fake.playing.lock().expect("lock"), ["Playing"]);
        assert_eq!(fake.into.lock().expect("lock")[0].as_secs(), 42);
        assert_eq!(*fake.stopped.lock().expect("lock"), 1);
    }

    #[test]
    fn a_service_that_never_answers_holds_up_no_other() {
        use futures::FutureExt;
        let fake = Arc::new(Fake::default());
        let stuck = Linked {
            service: Arc::new(Stuck),
            account: Account::default(),
            enabled: true,
        };
        let linked = [stuck, linked_to(&fake)];
        let mut outbox = Outbox {
            now_playing: showing("Playing"),
            ..Outbox::default()
        };
        let mut sending = drain(&linked, &mut outbox).into_iter();
        let mut waiting = sending.next().expect("the stuck service's request");
        assert!((&mut waiting).now_or_never().is_none());
        let told = sending.next().expect("the other's request").now_or_never();
        assert!(told.is_some());
        assert_eq!(*fake.playing.lock().expect("lock"), ["Playing"]);
    }

    #[test]
    fn a_batch_refused_partway_keeps_only_what_was_not_filed_yet() {
        let fake = Arc::new(Fake::default());
        *fake.refuse.lock().expect("lock") = Some("Two".into());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            finished: ["One", "Two", "Three"]
                .map(|t| listened(&song(t), 100))
                .into(),
            ..Outbox::default()
        };
        send(&linked, &mut outbox);
        assert_eq!(*fake.filed.lock().expect("lock"), ["One"]);

        *fake.refuse.lock().expect("lock") = None;
        outbox.finished.push(listened(&song("Four"), 100));
        send(&linked, &mut outbox);
        assert_eq!(
            *fake.filed.lock().expect("lock"),
            ["One", "Two", "Three", "Four"],
            "one filed once, the rest in their order"
        );
    }

    #[test]
    fn a_listen_the_service_rejects_for_good_is_dropped_and_the_rest_filed() {
        let fake = Arc::new(Fake::default());
        *fake.reject.lock().expect("lock") = Some("Two".into());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            finished: ["One", "Two", "Three"]
                .map(|t| listened(&song(t), 100))
                .into(),
            ..Outbox::default()
        };
        send(&linked, &mut outbox);
        assert_eq!(*fake.filed.lock().expect("lock"), ["One", "Three"]);

        *fake.reject.lock().expect("lock") = None;
        outbox.finished.push(listened(&song("Four"), 100));
        send(&linked, &mut outbox);
        assert_eq!(
            *fake.filed.lock().expect("lock"),
            ["One", "Three", "Four"],
            "the rejected one is not sent again"
        );
    }

    #[test]
    fn listens_reach_a_service_in_the_order_they_ended_however_the_sends_overlap() {
        use futures::FutureExt;
        let fake = Arc::new(Fake::default());
        *fake.stall.lock().expect("lock") = Some("One".into());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            finished: ["One", "Two"].map(|t| listened(&song(t), 100)).into(),
            ..Outbox::default()
        };
        let mut first = drain(&linked, &mut outbox).pop().expect("a send");
        assert!((&mut first).now_or_never().is_none(), "One is going out");
        outbox.finished.push(listened(&song("Three"), 100));
        let mut second = drain(&linked, &mut outbox).pop().expect("a send");
        assert!((&mut second).now_or_never().is_none(), "behind the first");
        assert_eq!(*fake.calls.lock().expect("lock"), [1], "One sent once");

        *fake.stall.lock().expect("lock") = None;
        futures::executor::block_on(futures::future::join(first, second));
        assert_eq!(*fake.filed.lock().expect("lock"), ["One", "Two", "Three"]);
    }

    #[test]
    fn a_listen_whose_send_is_cut_short_goes_with_the_next() {
        use futures::FutureExt;
        // The way out waits a few seconds, then drops what is still sending.
        let fake = Arc::new(Fake::default());
        *fake.stall.lock().expect("lock") = Some("One".into());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            finished: vec![listened(&song("One"), 100)],
            ..Outbox::default()
        };
        for sending in drain(&linked, &mut outbox) {
            assert!(sending.now_or_never().is_none(), "still sending");
        }
        *fake.stall.lock().expect("lock") = None;
        outbox.finished.push(listened(&song("Two"), 100));
        send(&linked, &mut outbox);
        assert_eq!(*fake.filed.lock().expect("lock"), ["One", "Two"]);
    }

    #[test]
    fn the_listens_a_service_has_not_taken_are_kept_for_the_next_run() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-backlog-{}", std::process::id()));
        let file = dir.join("scrobble-backlog.json");
        let fake = Arc::new(Fake::default());
        *fake.refuse.lock().expect("lock") = Some("One".into());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            finished: vec![listened(&song("One"), 100)],
            backlog: Backlog::kept_in(file.clone()),
            ..Outbox::default()
        };
        send(&linked, &mut outbox);
        assert!(fake.filed.lock().expect("lock").is_empty());
        drop(outbox);

        // The next run, with nothing new to send: what waits goes once the
        // accounts are linked.
        *fake.refuse.lock().expect("lock") = None;
        let mut outbox = Outbox {
            backlog: Backlog::kept_in(file.clone()),
            ..Outbox::default()
        };
        outbox.send_waiting("fake");
        send(&linked, &mut outbox);
        assert_eq!(*fake.filed.lock().expect("lock"), ["One"]);
        let left = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!left.contains("One"), "taken, so no longer kept: {left}");
    }

    #[test]
    fn a_second_run_keeps_its_listens_to_itself_and_leaves_the_file_to_the_first() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-locked-{}", std::process::id()));
        let file = dir.join("scrobble-backlog.json");
        let first = Backlog::kept_in(file.clone());
        first.push("lastfm", [song("First")]);
        let second = Backlog::kept_in(file.clone());
        assert!(!second.owes("lastfm"), "not sent twice");
        second.push("lastfm", [song("Second")]);
        assert!(second.owes("lastfm"), "kept for this run");
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        drop((first, second));
        let after = Backlog::kept_in(file.clone());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(kept.contains("First") && !kept.contains("Second"), "{kept}");
        assert!(
            after.owes("lastfm"),
            "the file is free once the first is done"
        );
    }

    #[test]
    fn a_backlog_that_does_not_read_is_set_aside_rather_than_written_over() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-unread-{}", std::process::id()));
        let file = dir.join("scrobble-backlog.json");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&file, "{\"lastfm\": [half a list");
        let backlog = Backlog::kept_in(file.clone());
        backlog.push("lastfm", [song("New")]);
        let aside = std::fs::read_to_string(file.with_extension("unreadable"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(backlog.owes("lastfm"));
        assert_eq!(aside.ok().as_deref(), Some("{\"lastfm\": [half a list"));
    }

    #[test]
    fn a_write_a_crash_left_halfway_spoils_none_after_it() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-halfway-{}", std::process::id()));
        let file = dir.join("scrobble-backlog.json");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(file.with_extension("tmp"), "x".repeat(4096));
        let backlog = Backlog::kept_in(file.clone());
        backlog.push("lastfm", [song("Kept")]);
        drop(backlog);
        let again = Backlog::kept_in(file.clone());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(again.owes("lastfm"));
    }

    #[test]
    fn listens_heard_for_one_account_never_go_to_another_linked_after_it() {
        let alice = ("alice", "");
        // Someone else, then the same name on another server.
        for after in [("bob", ""), ("alice", "https://lb.example.org")] {
            let fake = Arc::new(Fake::default());
            *fake.refuse.lock().expect("lock") = Some("Alice's".into());
            let linked = |(name, server): (&str, &str)| Linked {
                account: Account {
                    name: name.into(),
                    server: server.into(),
                    ..Account::default()
                },
                ..linked_to(&fake)
            };
            let mut outbox = Outbox {
                finished: vec![listened(&song("Alice's"), 100)],
                ..Outbox::default()
            };
            send(&[linked(alice)], &mut outbox);
            *fake.refuse.lock().expect("lock") = None;

            outbox.send_waiting("fake");
            send(&[linked(after)], &mut outbox);
            let filed = fake.filed.lock().expect("lock").clone();
            assert!(filed.is_empty(), "{filed:?} went to {after:?}");
            outbox.send_waiting("fake");
            send(&[linked(alice)], &mut outbox);
            assert_eq!(*fake.filed.lock().expect("lock"), ["Alice's"]);
        }
    }

    #[test]
    fn a_service_takes_its_listens_as_many_at_a_time_as_it_can_and_a_rejected_lot_one_by_one() {
        let fake = Arc::new(Fake {
            batch: 2,
            ..Fake::default()
        });
        *fake.reject.lock().expect("lock") = Some("Four".into());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            finished: ["One", "Two", "Three", "Four", "Five"]
                .map(|t| listened(&song(t), 100))
                .into(),
            ..Outbox::default()
        };
        send(&linked, &mut outbox);
        assert_eq!(
            *fake.filed.lock().expect("lock"),
            ["One", "Two", "Three", "Five"]
        );
        assert_eq!(*fake.calls.lock().expect("lock"), [2, 2, 1, 1, 1]);
    }

    #[test]
    fn a_rejection_with_nothing_taken_is_kept_as_the_account_may_be_at_fault() {
        // teal.fm answers a repository it does not know as a rejection.
        let fake = Arc::new(Fake::default());
        *fake.reject.lock().expect("lock") = Some("One".into());
        let linked = [linked_to(&fake)];
        let mut outbox = Outbox {
            finished: vec![listened(&song("One"), 100)],
            ..Outbox::default()
        };
        send(&linked, &mut outbox);
        assert!(fake.filed.lock().expect("lock").is_empty());

        *fake.reject.lock().expect("lock") = None;
        outbox.finished.push(listened(&song("Two"), 100));
        send(&linked, &mut outbox);
        assert_eq!(*fake.filed.lock().expect("lock"), ["One", "Two"]);
    }

    #[tokio::test]
    async fn the_services_hear_in_order_and_one_that_fails_holds_up_nothing_after_it() {
        let shelf = Arc::new(crate::catalogue::Shelf::default());
        let heard = crate::catalogue::Session::sample_with(Arc::clone(&shelf));
        // A sample session with nothing on its shelf fails every request.
        let refusing = crate::catalogue::Session::sample();
        let id = || TrackId::from("1");
        let paused = Heard::Report(id(), Report::Paused, Duration::from_secs(5));
        let mut outbox = Outbox {
            heard: vec![
                (Arc::clone(&refusing), Heard::Began(id(), None)),
                (Arc::clone(&heard), paused),
            ],
            ..Outbox::default()
        };
        assert!(
            drain(&[], &mut outbox).is_empty(),
            "nothing for the scrobblers"
        );
        assert!(outbox.heard.is_empty());
        hears(&shelf, 1).await;
        // A second pass joins the same queue, behind the first, and wakes
        // the one task that sends it.
        outbox.heard = vec![
            (refusing, Heard::Played(id(), SystemTime::UNIX_EPOCH)),
            (heard, Heard::Began(id(), None)),
        ];
        drain(&[], &mut outbox);
        hears(&shelf, 2).await;
        assert_eq!(Arc::strong_count(&outbox.hearing.waiting), 2, "one task");
        let sending = outbox.close().expect("a queue was started");
        // Bounded: a queue left open would wait here for good.
        tokio::time::timeout(Duration::from_secs(5), sending)
            .await
            .expect("the queue ends once closed")
            .expect("and does not panic");
        assert_eq!(
            *shelf.heard.lock().expect("heard"),
            ["1 Paused at 5s", "1 began"]
        );
        assert!(outbox.close().is_none(), "closed once");
    }

    #[tokio::test(start_paused = true)]
    async fn a_service_that_never_answers_a_report_holds_up_those_after_it_for_a_while_only() {
        let shelf = Arc::new(crate::catalogue::Shelf::default());
        let session = crate::catalogue::Session::sample_with(Arc::clone(&shelf));
        let unanswered = Heard::Played(TrackId::from("stalled"), SystemTime::UNIX_EPOCH);
        let next = Heard::Began(TrackId::from("1"), None);
        let mut outbox = Outbox {
            heard: vec![(Arc::clone(&session), unanswered), (session, next)],
            ..Outbox::default()
        };
        drain(&[], &mut outbox);
        tokio::time::sleep(Duration::from_secs(300)).await;
        assert_eq!(*shelf.heard.lock().expect("heard"), ["1 began"]);
    }

    /// Waits, a while at most, for `shelf` to have heard `lines`.
    async fn hears(shelf: &crate::catalogue::Shelf, lines: usize) {
        let heard = || shelf.heard.lock().expect("heard").len();
        let waited = tokio::time::timeout(Duration::from_secs(5), async {
            while heard() < lines {
                tokio::task::yield_now().await;
            }
        });
        waited.await.expect("the queue sends what it is given");
    }

    #[test]
    fn a_progress_not_sent_yet_gives_way_only_to_the_next_and_takes_the_place_of_progress_alone() {
        // Subsonic and Jellyfin skip a progress: one sent in place of a
        // start or a resume would leave them showing the track stopped.
        use Report::{Playing, Progress};
        let one = Session::sample();
        let report =
            |report, at| Heard::Report(TrackId::from("1"), report, Duration::from_secs(at));
        let mut queue = Queue::default();
        for told in [
            report(Playing, 30),
            report(Progress, 40),
            report(Progress, 50),
            report(Playing, 55),
        ] {
            queue.push((Arc::clone(&one), told));
        }
        let told: Vec<_> = queue.told.iter().map(|(_, heard)| heard.clone()).collect();
        assert_eq!(told, [report(Playing, 30), report(Playing, 55)]);

        // Full, a progress is the first to go, before the start it follows.
        let mut queue = Queue::default();
        queue.push((Arc::clone(&one), report(Playing, 0)));
        queue.push((Arc::clone(&one), report(Progress, 10)));
        for n in 1..HEARD_CAP as u64 {
            queue.push((Arc::clone(&one), Heard::Began(TrackId::from(n), None)));
        }
        let progress = |(_, heard): &Told| matches!(heard, Heard::Report(_, Progress, _));
        assert!(!queue.told.iter().any(progress));
        assert_eq!(queue.told[0].1, report(Playing, 0));
    }

    #[test]
    fn a_move_not_sent_yet_gives_way_to_the_next_and_a_full_queue_drops_moves_first() {
        use Report::{Paused, Playing, Stopped};
        let (one, other) = (Session::sample(), Session::sample());
        let report = |id: &str, report, at| {
            let at = Duration::from_secs(at);
            Heard::Report(TrackId::from(id), report, at)
        };
        let mut queue = Queue::default();
        for told in [
            (&one, report("1", Playing, 0)),
            (&one, Heard::Began(TrackId::from("1"), None)),
            (&one, report("1", Paused, 1)),
            // A held seek key: only where it landed goes.
            (&one, report("1", Paused, 2)),
            (&other, report("1", Paused, 3)),
            (&other, report("2", Paused, 3)),
            (&other, report("2", Stopped, 4)),
            // A stop is a listen's end, and Jellyfin's count: it stays.
            (&other, report("2", Playing, 0)),
        ] {
            queue.push((Arc::clone(told.0), told.1));
        }
        let sessions = [&one, &one, &one, &other, &other, &other];
        let went_to = queue.told.iter().zip(sessions);
        assert!(went_to
            .into_iter()
            .all(|((to, _), from)| Arc::ptr_eq(to, from)));
        let told: Vec<_> = queue.told.iter().map(|(_, heard)| heard.clone()).collect();
        assert_eq!(
            told,
            [
                report("1", Playing, 0),
                Heard::Began(TrackId::from("1"), None),
                report("1", Paused, 2),
                report("1", Paused, 3),
                report("2", Stopped, 4),
                report("2", Playing, 0),
            ]
        );

        // Full: the oldest move goes first, then the oldest start; a stop,
        // Jellyfin's count, stays.
        let began = |n: usize| {
            (
                Arc::clone(&one),
                Heard::Began(TrackId::from(n as u64), None),
            )
        };
        let mut queue = Queue::default();
        queue.push((Arc::clone(&one), report("1", Stopped, 1)));
        queue.push(began(0));
        queue.push((Arc::clone(&one), report("2", Paused, 1)));
        queue.push((Arc::clone(&one), report("3", Playing, 1)));
        (1..HEARD_CAP - 2).for_each(|n| queue.push(began(n)));
        assert_eq!(queue.told.len(), HEARD_CAP);
        let first = |queue: &Queue| {
            queue
                .told
                .iter()
                .take(3)
                .map(|(_, h)| h.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            first(&queue),
            [report("1", Stopped, 1), began(0).1, report("3", Playing, 1)]
        );
        queue.push(began(HEARD_CAP));
        assert_eq!(
            first(&queue),
            [report("1", Stopped, 1), began(0).1, began(1).1]
        );
        queue.push(began(HEARD_CAP + 1));
        assert_eq!(
            first(&queue),
            [report("1", Stopped, 1), began(1).1, began(2).1]
        );
        // Nothing but what counts: the oldest of it, so the cap holds.
        let mut queue = Queue::default();
        for n in 0..=HEARD_CAP {
            let played = Heard::Played(TrackId::from(n as u64), SystemTime::UNIX_EPOCH);
            queue.push((Arc::clone(&one), played));
        }
        assert_eq!(queue.told.len(), HEARD_CAP);
        let played_one = Heard::Played(TrackId::from(1), SystemTime::UNIX_EPOCH);
        assert_eq!(queue.told[0].1, played_one);
    }

    fn linked_label() -> String {
        Linked {
            service: scrobbling::services().remove(2),
            account: Account::default(),
            enabled: true,
        }
        .label()
    }
}
