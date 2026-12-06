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
//!
//! A submission that fails is kept, per service, and goes out again with
//! the next one -- a listen earned on a train is filed when the network
//! is back. One the service rejects for good is dropped once it takes
//! another. Kept in memory: the app's last drain on the way out is the
//! last try, and a backlog is capped so a service that is gone for good
//! cannot grow one without end.
//!
//! The service the track came from hears of it too, through the session,
//! as Sonora tells it: a server of the listener's own keeps its play
//! counts, recently played and now playing from what it hears.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use music::Report;
use scrobbling::{Account, Play, Secret, Service, Threshold};

use crate::catalogue::Session;
use crate::config::ScrobbleConfig;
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

impl std::fmt::Debug for Linked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} as {}", self.service.id(), self.account.name)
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
    match id {
        "lastfm" => config.lastfm.as_ref().map(|keys| Secret::Keys {
            key: keys.key.clone(),
            secret: keys.secret.clone(),
        }),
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
        "maloja" => config.maloja.as_ref().map(|m| Secret::Server {
            url: m.url.clone(),
            key: m.key.clone(),
        }),
        // Half of one is what the Settings rows hold between the first and
        // the second: not tried, so not refused in the status line.
        "tealfm" => config
            .tealfm
            .as_ref()
            .filter(|t| !t.handle.trim().is_empty() && !t.password.trim().is_empty())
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

/// The services the config names, linked: from the account file where one
/// is kept, by `connect` otherwise -- which for Last.fm and Libre.fm opens
/// the browser and waits for the approval, one after the other, since both
/// listen on the same port for it. The accounts are written back.
///
/// `fresh` is the one service a Settings row just changed: only it goes
/// through `connect`, and the others come from the file or wait for the
/// next start. Without it, Enter on the Last.fm row sent an unapproved
/// Libre.fm back to the browser first. At start it is `None`: every
/// service is connected.
///
/// With the accounts come the refusals, in words for the status line: a
/// token typed wrong in Settings showed "set" and nothing else, while the
/// log alone knew it had been turned away.
pub async fn link(
    config: &ScrobbleConfig,
    file: Option<&Path>,
    fresh: Option<&str>,
) -> (Vec<Linked>, Vec<String>) {
    let stored = file.map(load).unwrap_or_default();
    let mut linked = Vec::new();
    let mut refused = Vec::new();
    for service in scrobbling::services() {
        let Some(secret) = secret_for(config, service.id()) else {
            continue;
        };
        if let Some(kept) = still_linked(&stored, service.id(), &secret, fresh) {
            linked.push(Linked {
                service,
                account: kept.account.clone(),
                enabled: kept.enabled,
            });
            continue;
        }
        if fresh.is_some_and(|id| id != service.id()) {
            continue;
        }
        match service.connect(secret).await {
            Ok(account) => {
                tracing::info!("scrobbling: linked {} as {}", service.id(), account.name);
                linked.push(Linked {
                    service,
                    account,
                    enabled: true,
                });
            }
            Err(error) => {
                tracing::warn!("scrobbling: could not link {}: {error:#}", service.id());
                refused.push(format!("{error:#}"));
            }
        }
    }
    store(file, &linked);
    (linked, refused)
}

/// The account kept from the last run for the service `id`, while it still
/// stands: not when a Settings row of the service just changed, which links
/// it again with what was typed, nor for a ListenBrainz account linked with
/// another token, or to another server, than the config now names, nor for
/// a teal.fm account linked with another app password: one revoked and
/// replaced in the file by hand would otherwise be sent for ever.
fn still_linked<'a>(
    stored: &'a HashMap<String, Kept>,
    id: &str,
    secret: &Secret,
    fresh: Option<&str>,
) -> Option<&'a Kept> {
    if fresh == Some(id) {
        return None;
    }
    let kept = stored.get(id).filter(|k| k.account.linked())?;
    let account = &kept.account;
    match secret {
        // sonora keeps the server as it rewrote it -- scheme added, `/1`
        // dropped -- so a host is all the two have in common.
        Secret::Token { token, server }
            if account.session != token.trim() || host(&account.server) != host(server) =>
        {
            None
        }
        // sonora keeps the app password as the session, trimmed, the DID
        // as the key and the handle as the name.
        Secret::Password {
            identifier,
            password,
        } if account.session != password.trim() || !names(account, identifier) => None,
        _ => Some(kept),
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
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(&accounts)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write as _;
    options.open(file)?.write_all(text.as_bytes())?;
    Ok(())
}

/// The track playing, as it is heard of: by its id on the service it came
/// from, and as a listen, which the rule a listen is earned by weighs.
#[derive(Debug, Clone)]
pub struct Listen {
    pub id: TrackId,
    pub play: Play,
    /// The session the track came from, which hears how it goes to the
    /// end: one that expired, or was signed in again, still hears it stop.
    pub session: Option<Arc<Session>>,
    /// Where the track was when its service last heard where it was.
    pub told: Duration,
    /// How long it has played, pauses and seeks left out, and where the
    /// bar was when last heard.
    pub played: Duration,
    pub last: Duration,
    /// How the listen before it ended, and whether the queue was shuffled.
    pub began: music::Cause,
    pub shuffle: bool,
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
        };
        Self {
            id: track.id.clone(),
            play,
            session,
            told: Duration::ZERO,
            played: Duration::ZERO,
            last: Duration::ZERO,
            began: music::Cause::Listener,
            shuffle: false,
        }
    }

    /// How long it has played once the bar is at `at`. The engine says
    /// where it is four times a second, so a step longer than two seconds
    /// is a seek, and one back is too: neither was heard.
    pub fn heard_at(&self, at: Duration) -> Duration {
        const STEP: Duration = Duration::from_secs(2);
        let step = at.checked_sub(self.last).filter(|s| *s <= STEP);
        self.played + step.unwrap_or_default()
    }

    /// The audio ran out where the bar was last heard. A service's length
    /// can run past it, a rounded or estimated one, and the listen is
    /// weighed against what there was to hear.
    pub fn ran_out(&mut self) {
        self.play.duration = self.play.duration.min(self.last);
    }

    /// The listen as the scrobblers take it. A track with no artist or no
    /// title is nothing they can file, so it is none of theirs; the server
    /// it came from counts it all the same.
    pub fn scrobbled(&self) -> Option<&Play> {
        let play = &self.play;
        let named = !play.artist.trim().is_empty() && !play.title.trim().is_empty();
        named.then_some(play)
    }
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
    /// The track began.
    Began(TrackId),
    /// The track was left, however soon: how long it played, and why it
    /// began and ended.
    Streamed(crate::catalogue::Streamed),
}

/// What a service hears, with the session it goes through: the one the
/// track came from, though the app may have left it since.
pub type Told = (Arc<Session>, Heard);

/// What the shell has decided and not yet sent: the track that just
/// started, the listens that earned a submission, and what the service
/// they came from hears, in the order it happened.
#[derive(Debug, Default)]
pub struct Outbox {
    pub now_playing: Option<Play>,
    pub finished: Vec<Listened>,
    pub heard: Vec<Told>,
    /// The listens a service refused, by its id, to go out again with
    /// the next batch. Shared with the requests in flight, which put a
    /// batch back here when it fails.
    pub backlog: Backlog,
    hearing: Hearing,
    announcing: Announcing,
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
            let began = |(_, h): &Told| matches!(h, Heard::Began(_));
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
    /// What the session `listen` came from hears of it, for the loop to send.
    pub fn tell(&mut self, listen: &Listen, heard: Heard) {
        if let Some(session) = &listen.session {
            self.heard.push((Arc::clone(session), heard));
        }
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

/// Listens a service has not taken yet, by service id.
pub type Backlog = Arc<Mutex<HashMap<String, Vec<Play>>>>;

/// The most listens kept back for one service.
const BACKLOG_CAP: usize = 200;

/// `plays` back into the backlog for `service`, oldest dropped past the cap.
fn keep(backlog: &Backlog, service: &str, plays: Vec<Play>) {
    let mut all = backlog.lock().unwrap_or_else(|p| p.into_inner());
    let kept = all.entry(service.to_owned()).or_default();
    kept.extend(plays);
    if kept.len() > BACKLOG_CAP {
        let over = kept.len() - BACKLOG_CAP;
        kept.drain(..over);
    }
}

/// What `service` still owes, taken out to be sent.
fn owed(backlog: &Backlog, service: &str) -> Vec<Play> {
    backlog
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(service)
        .unwrap_or_default()
}

type Sending = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Everything in the outbox, as one request per service, and the outbox
/// emptied. The caller runs them: spawned while the app runs, awaited on
/// the way out. What the services the tracks came from heard goes into
/// their queue instead, which runs on its own.
///
/// A service is sent the listens its own rule counts, which may be fewer
/// than the general one: teal.fm takes a short track only if it ran to the
/// end. They go one at a time, as sonora sends them, so a service that
/// refuses one partway has filed the ones before it, and only that one and
/// those after it are kept, rather than sending again what was filed.
pub fn drain(linked: &[Linked], outbox: &mut Outbox) -> Vec<Sending> {
    outbox.queue_heard();
    let mut sending: Vec<Sending> = Vec::new();
    if let Some(play) = outbox.now_playing.take() {
        let announcing = &mut outbox.announcing;
        let order = announcing.told.fetch_add(1, Ordering::Relaxed) + 1;
        for l in linked.iter().filter(|l| l.enabled).cloned() {
            let play = play.clone();
            let told = Arc::clone(&announcing.told);
            let turn = Arc::clone(announcing.turn.entry(l.service.id()).or_default());
            sending.push(Box::pin(async move {
                let _turn = turn.lock().await;
                if told.load(Ordering::Relaxed) > order {
                    return;
                }
                // Told once, as the listen begins, but maybe sent later,
                // after its turn: a service that keeps the status for the
                // rest of the track counts from where it is by then.
                let into = SystemTime::now().duration_since(play.at);
                let into = into.unwrap_or_default();
                let told = l.service.now_playing(&l.account, &play, into);
                if let Err(error) = told.await {
                    tracing::info!(
                        "scrobbling: {} now playing failed: {error:#}",
                        l.service.id()
                    );
                }
            }));
        }
    }
    let listened: Vec<Listened> = std::mem::take(&mut outbox.finished);
    if !listened.is_empty() {
        for l in linked.iter().filter(|l| l.enabled).cloned() {
            // What the service still owes goes first, so the order holds.
            let backlog = Arc::clone(&outbox.backlog);
            let mut batch = owed(&backlog, l.service.id());
            batch.extend(
                listened
                    .iter()
                    .filter(|f| l.service.earned(&f.play, f.played, f.rule))
                    .map(|f| f.play.clone()),
            );
            if batch.is_empty() {
                continue;
            }
            sending.push(Box::pin(file_one_by_one(l, batch, backlog)));
        }
    }
    sending
}

/// Sends `batch` to the service a listen at a time, and keeps for the next
/// try the one that fails and every one after it. A listen the service
/// rejects for good is dropped, so it holds up none after it, but only
/// when the service took another: teal.fm and Maloja answer a fault of the
/// account or the address as a rejection too, which would drop every
/// listen until it is mended.
async fn file_one_by_one(l: Linked, batch: Vec<Play>, backlog: Backlog) {
    let id = l.service.id();
    let (mut filed, mut rejected, mut unsent) = (0, Vec::new(), Vec::new());
    let mut left = batch.into_iter();
    while let Some(play) = left.next() {
        let one = std::slice::from_ref(&play);
        match l.service.scrobble(&l.account, one).await {
            Ok(()) => filed += 1,
            Err(error) if scrobbling::Rejected::in_error(&error) => {
                tracing::warn!("scrobbling: {id} rejected a listen: {error:#}");
                rejected.push(play);
            }
            Err(error) => {
                tracing::warn!("scrobbling: {id} refused a listen: {error:#}");
                unsent = std::iter::once(play).chain(left).collect();
                break;
            }
        }
    }
    let mut kept = if filed > 0 { Vec::new() } else { rejected };
    kept.append(&mut unsent);
    tracing::info!(
        "scrobbled {filed} to {id}, {} kept for the next try",
        kept.len()
    );
    keep(&backlog, id, kept);
}

/// A failure goes to the log alone: a service's own record of what played
/// is no reason to stop the music, or to say so in the status line.
async fn tell(session: &Session, heard: Heard) {
    let told = match &heard {
        Heard::Report(id, report, at) => session.report(id, *report, *at).await,
        Heard::Played(id, at) => session.played(id, *at).await,
        Heard::Began(id) => session.report_play(id).await,
        Heard::Streamed(stream) => session.streamed(stream).await,
    };
    if let Err(error) = told {
        tracing::warn!("{} did not take {heard:?}: {error}", session.name());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::config::{ApiKeys, MalojaConfig, TealfmConfig};

    #[test]
    fn a_kept_account_stands_until_its_row_changes_or_its_token_or_server_does() {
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
        assert!(still_linked(&stored, lb, &token("t", ""), None).is_some());
        assert!(
            still_linked(&stored, lb, &token("t", ""), Some(lb)).is_none(),
            "its row just changed"
        );
        assert!(
            still_linked(&stored, lb, &token("t", ""), Some("maloja")).is_some(),
            "another's row changed"
        );
        assert!(
            still_linked(&stored, lb, &token("u", ""), None).is_none(),
            "another token"
        );
        assert!(
            still_linked(&stored, lb, &token("t", "https://lb.example.org"), None).is_none(),
            "a server now"
        );
        let own: HashMap<String, Kept> =
            [("listenbrainz".to_owned(), account("https://lb.example.org"))].into();
        assert!(
            still_linked(&own, lb, &token("t", ""), None).is_none(),
            "none now"
        );
        assert!(still_linked(&own, lb, &token("t", "lb.example.org/1/"), None).is_some());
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
        let again = load(&file);
        assert!(!again["listenbrainz"].enabled, "the switch is written back");
        assert_eq!(again["listenbrainz"].account.name, "me");
        let _ = std::fs::remove_dir_all(dir);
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
        assert!(still_linked(&stored, "tealfm", &secret, None).is_some());
        let revoked: HashMap<String, Kept> = [("tealfm".to_owned(), kept("old"))].into();
        assert!(
            still_linked(&revoked, "tealfm", &secret, None).is_none(),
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
            still_linked(&stored, "tealfm", &with(" @Alice.bsky.social "), None).is_some(),
            "the same handle, written as one is shown"
        );
        assert!(still_linked(&stored, "tealfm", &with("did:plc:alice"), None).is_some());
        assert!(
            still_linked(&stored, "tealfm", &with("bob.example"), None).is_none(),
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
    }

    #[test]
    fn a_refused_batch_is_kept_and_goes_out_first_next_time_up_to_a_cap() {
        let backlog = Backlog::default();
        let play = |title: &str| Play {
            artist: "A".into(),
            title: title.into(),
            album: None,
            duration: Duration::from_secs(200),
            at: SystemTime::UNIX_EPOCH,
            isrc: None,
        };
        keep(&backlog, "lastfm", vec![play("one"), play("two")]);
        assert!(
            owed(&backlog, "listenbrainz").is_empty(),
            "another service owes nothing"
        );
        let again = owed(&backlog, "lastfm");
        assert_eq!(
            again.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert!(owed(&backlog, "lastfm").is_empty(), "taken out once");

        keep(
            &backlog,
            "lastfm",
            (0..BACKLOG_CAP + 5).map(|i| play(&i.to_string())).collect(),
        );
        let kept = owed(&backlog, "lastfm");
        assert_eq!(kept.len(), BACKLOG_CAP);
        assert_eq!(kept[0].title, "5", "the oldest go first");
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
            now_playing: Some(play.clone()),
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
    }

    #[async_trait::async_trait]
    impl Service for Fake {
        fn id(&self) -> &'static str {
            "fake"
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

        async fn scrobble(&self, _: &Account, plays: &[Play]) -> anyhow::Result<()> {
            for play in plays {
                if self.refuse.lock().expect("lock").as_deref() == Some(play.title.as_str()) {
                    anyhow::bail!("refused {}", play.title);
                }
                if self.reject.lock().expect("lock").as_deref() == Some(play.title.as_str()) {
                    let why = format!("rejected {}", play.title);
                    return Err(scrobbling::Rejected(why).into());
                }
                self.filed.lock().expect("lock").push(play.title.clone());
            }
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
        Listen::of(track, None, at).scrobbled().cloned()
    }

    fn song(title: &str) -> Play {
        play_of(
            &Track::sample(title, "Someone", Duration::from_secs(100)),
            SystemTime::UNIX_EPOCH,
        )
        .expect("a listen")
    }

    fn send(linked: &[Linked], outbox: &mut Outbox) {
        futures::executor::block_on(futures::future::join_all(drain(linked, outbox)));
    }

    #[test]
    fn a_service_is_sent_only_the_listens_its_own_rule_counts() {
        let loose = Arc::new(Fake::default());
        let strict = Arc::new(Fake {
            whole: true,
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
            now_playing: Some(song("Skipped")),
            ..Outbox::default()
        };
        let skipped = drain(&linked, &mut outbox);
        outbox.now_playing = Some(song("Next"));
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
            outbox.now_playing = Some(song(title));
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
        let mut late = song("Playing");
        late.at = SystemTime::now() - Duration::from_secs(30);
        let mut outbox = Outbox {
            now_playing: Some(late),
            ..Outbox::default()
        };
        send(&[linked_to(&fake)], &mut outbox);
        let into = fake.into.lock().expect("lock")[0];
        assert!((30..40).contains(&into.as_secs()), "{into:?}");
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
            now_playing: Some(song("Playing")),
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
                (Arc::clone(&refusing), Heard::Began(id())),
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
            (heard, Heard::Began(id())),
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
            queue.push((Arc::clone(&one), Heard::Began(TrackId::from(n))));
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
            (&one, Heard::Began(TrackId::from("1"))),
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
                Heard::Began(TrackId::from("1")),
                report("1", Paused, 2),
                report("1", Paused, 3),
                report("2", Stopped, 4),
                report("2", Playing, 0),
            ]
        );

        // Full: the oldest move goes first, then the oldest start; a stop,
        // Jellyfin's count, stays.
        let began = |n: usize| (Arc::clone(&one), Heard::Began(TrackId::from(n as u64)));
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
