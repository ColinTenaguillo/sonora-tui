//! The favourites shared with the scrobblers that keep any, as loved
//! tracks: Last.fm, Libre.fm and ListenBrainz.
//!
//! Nothing goes unless the config names the service under `favourites`.
//! Then a track made a favourite here, or taken out, is sent once its own
//! service has confirmed it, and those there already are not. Each service
//! is sent the changes one at a time, in order, so a retried one cannot
//! undo a later one. What waits is given up once its account is unlinked,
//! switched off or no longer to have them. Unlike a listen it is kept in
//! memory alone.

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::time::Duration;

use scrobbling::{Account, Play, Temporary};
use tokio::sync::{mpsc, watch};

use super::Linked;
use crate::config::LovedTracks;

/// How long each retry waits after a failure that may pass, the changes
/// behind it with it; after the last one it is given up. Sonora's own.
const RETRIES: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
];

/// A track made a favourite, or taken out of them.
#[derive(Debug, Clone)]
pub struct Change {
    pub track: Play,
    pub loved: bool,
}

/// The changes on their way, a line for each service sent one.
#[derive(Debug, Default)]
pub struct Favourites {
    lines: HashMap<&'static str, Line>,
}

#[derive(Debug)]
struct Line {
    /// The account the changes go to, or none while they are not to go.
    to: Option<Account>,
    /// Which stretch of one account the line is in: a change of an earlier
    /// one is given up. Dropped, no change is tried again.
    turn: watch::Sender<u64>,
    changes: mpsc::UnboundedSender<Queued>,
    sending: tokio::task::JoinHandle<()>,
}

#[derive(Debug)]
struct Queued {
    turn: u64,
    to: Linked,
    change: Change,
}

impl Line {
    fn new() -> Self {
        let (changes, queued) = mpsc::unbounded_channel();
        let (turn, current) = watch::channel(0);
        Self {
            to: None,
            turn,
            changes,
            sending: tokio::spawn(send(queued, current)),
        }
    }

    /// The line goes to `account` from now on, or to none, and gives up
    /// what waited for another.
    fn follow(&mut self, account: Option<&Account>) {
        if self.to.as_ref() != account {
            self.to = account.cloned();
            self.turn.send_modify(|turn| *turn += 1);
        }
    }
}

impl Favourites {
    /// `changes` go to each account linked and switched on whose service
    /// keeps favourites and is among those `chosen`; what waits for one
    /// that no longer is goes nowhere.
    pub fn share(
        &mut self,
        linked: &[Linked],
        chosen: &BTreeSet<LovedTracks>,
        changes: Vec<Change>,
    ) {
        let named = |id: &str| chosen.iter().any(|service| service.id() == id);
        let takes = |l: &&Linked| l.enabled && l.service.favorites() && named(l.service.id());
        let takers: Vec<&Linked> = linked.iter().filter(takes).collect();
        for (id, line) in &mut self.lines {
            let taker = takers.iter().find(|l| l.service.id() == *id);
            line.follow(taker.map(|l| &l.account));
        }
        for change in changes {
            for to in takers.iter().copied() {
                let line = (self.lines.entry(to.service.id())).or_insert_with(Line::new);
                line.follow(Some(&to.account));
                let _ = line.changes.send(Queued {
                    turn: *line.turn.borrow(),
                    to: to.clone(),
                    change: change.clone(),
                });
            }
        }
    }

    /// No more change comes: what is left to send, once each, for the way
    /// out to wait for.
    pub fn close(&mut self) -> impl Future<Output = ()> + Send + 'static {
        let lines = std::mem::take(&mut self.lines);
        let left = lines.into_values().map(|line| async move {
            drop((line.turn, line.changes));
            let _ = line.sending.await;
        });
        let left = futures::future::join_all(left.collect::<Vec<_>>());
        async move {
            left.await;
        }
    }
}

/// Sends what is `queued`, one change at a time, until no more can come.
async fn send(mut queued: mpsc::UnboundedReceiver<Queued>, mut current: watch::Receiver<u64>) {
    while let Some(Queued { turn, to, change }) = queued.recv().await {
        let mut waits = RETRIES.into_iter();
        while let Some(Err(error)) = tell(&mut current, turn, &to, &change).await {
            let wait = waits.next().filter(|_| Temporary::in_error(&error));
            let again = match wait {
                Some(wait) => tokio::select! {
                    biased;
                    left = moved_on(&mut current, turn) => match left {
                        Left::Account => break,
                        Left::App => false,
                    },
                    _ = tokio::time::sleep(wait) => true,
                },
                None => false,
            };
            if !again {
                let id = to.service.id();
                tracing::warn!("scrobbling: a favourite was not shared with {id}: {error:#}");
                break;
            }
        }
    }
}

/// Why a change is waited for no longer.
enum Left {
    /// Its account is not the one the line goes to any more.
    Account,
    /// The app quits.
    App,
}

/// Ends once the line has left `turn`, or is closed.
async fn moved_on(current: &mut watch::Receiver<u64>, turn: u64) -> Left {
    match current.wait_for(|now| *now != turn).await {
        Ok(_) => Left::Account,
        Err(_) => Left::App,
    }
}

/// Tells the service of one change, or none where the turn is over before
/// the request goes out. What the service has to look up first is given up
/// at once; the request itself is let finish, so a later change cannot
/// overtake it.
async fn tell(
    current: &mut watch::Receiver<u64>,
    turn: u64,
    to: &Linked,
    change: &Change,
) -> Option<anyhow::Result<()>> {
    let left = async {
        if let Left::App = moved_on(current, turn).await {
            // What is left to send still goes, once.
            std::future::pending::<()>().await;
        }
    };
    let found = tokio::select! {
        biased;
        () = left => return None,
        found = to.service.find_favorite(&change.track) => found,
    };
    if found.is_err() {
        return Some(found);
    }
    let Change { track, loved } = change;
    Some(to.service.favorite(&to.account, track, *loved).await)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use scrobbling::{Secret, Service};

    use super::*;

    /// How a service answers one request.
    #[derive(Clone, Copy)]
    enum Reply {
        Takes,
        /// It is down, which passes.
        Down,
        /// It will never take the change.
        Refuses,
        /// It answers after a minute.
        Slow,
    }

    impl Reply {
        async fn given(self) -> anyhow::Result<()> {
            match self {
                Reply::Takes => Ok(()),
                Reply::Down => Err(Temporary("down".into()).into()),
                Reply::Refuses => Err(scrobbling::Rejected("no".into()).into()),
                Reply::Slow => {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    Ok(())
                }
            }
        }
    }

    /// A service that keeps what it took, with the account and the second
    /// it did at.
    struct Hearts {
        id: &'static str,
        keeps: bool,
        start: tokio::time::Instant,
        /// The answers to its next requests and lookups; then it takes all.
        replies: Mutex<Vec<Reply>>,
        lookups: Mutex<Vec<Reply>>,
        took: Mutex<Vec<String>>,
    }

    impl Hearts {
        fn new(id: &'static str) -> Arc<Self> {
            Arc::new(Self {
                id,
                keeps: true,
                start: tokio::time::Instant::now(),
                replies: Mutex::default(),
                lookups: Mutex::default(),
                took: Mutex::default(),
            })
        }

        fn answering(self: &Arc<Self>, replies: &[Reply]) {
            *self.replies.lock().expect("lock") = replies.to_vec();
        }

        fn took(&self) -> Vec<String> {
            self.took.lock().expect("lock").clone()
        }

        fn next(of: &Mutex<Vec<Reply>>) -> Reply {
            let mut left = of.lock().expect("lock");
            match left.is_empty() {
                true => Reply::Takes,
                false => left.remove(0),
            }
        }
    }

    #[async_trait::async_trait]
    impl Service for Hearts {
        fn id(&self) -> &'static str {
            self.id
        }

        fn link(&self) -> scrobbling::Link {
            scrobbling::Link::Token
        }

        async fn connect(&self, _: Secret) -> anyhow::Result<Account> {
            Ok(Account::default())
        }

        async fn now_playing(&self, _: &Account, _: &Play, _: Duration) -> anyhow::Result<()> {
            Ok(())
        }

        async fn scrobble(&self, _: &Account, _: &[Play]) -> anyhow::Result<()> {
            Ok(())
        }

        fn favorites(&self) -> bool {
            self.keeps
        }

        async fn find_favorite(&self, _: &Play) -> anyhow::Result<()> {
            Self::next(&self.lookups).given().await
        }

        async fn favorite(&self, to: &Account, play: &Play, saved: bool) -> anyhow::Result<()> {
            Self::next(&self.replies).given().await?;
            let sign = if saved { '+' } else { '-' };
            let at = self.start.elapsed().as_secs();
            let took = format!("{sign}{} {}@{at}", play.title, to.session);
            self.took.lock().expect("lock").push(took);
            Ok(())
        }
    }

    fn linked(service: &Arc<Hearts>, account: &str) -> Linked {
        Linked {
            service: Arc::clone(service) as Arc<dyn Service>,
            account: Account {
                session: account.into(),
                ..Account::default()
            },
            enabled: true,
        }
    }

    fn change(title: &str, loved: bool) -> Change {
        let track = crate::domain::Track::sample(title, "Someone", Duration::from_secs(100));
        let listen = super::super::Listen::of(&track, None, std::time::SystemTime::UNIX_EPOCH);
        Change {
            track: listen.play,
            loved,
        }
    }

    fn lastfm() -> BTreeSet<LovedTracks> {
        [LovedTracks::Lastfm].into()
    }

    async fn after(seconds: u64) {
        tokio::time::sleep(Duration::from_secs(seconds)).await;
    }

    #[test]
    fn the_config_names_each_service_that_keeps_favourites_and_no_other() {
        let services = scrobbling::services();
        let keeping = services.iter().filter(|s| s.favorites()).map(|s| s.id());
        let named = [
            LovedTracks::Lastfm,
            LovedTracks::Librefm,
            LovedTracks::Listenbrainz,
        ];
        let keeping: BTreeSet<&str> = keeping.collect();
        assert_eq!(keeping, named.map(LovedTracks::id).into());
        for service in named {
            let written = toml::Value::try_from(service).expect("a name");
            assert_eq!(written, toml::Value::String(service.id().into()));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_favourite_goes_to_the_services_named_that_are_linked_on_and_keep_them() {
        let [named, unnamed, off] = ["lastfm", "librefm", "listenbrainz"].map(Hearts::new);
        let none_kept = Arc::new(Hearts {
            keeps: false,
            ..Arc::into_inner(Hearts::new("lastfm")).expect("one holder")
        });
        let mut switched_off = linked(&off, "me");
        switched_off.enabled = false;
        let accounts = [
            linked(&named, "me"),
            linked(&unnamed, "me"),
            switched_off,
            linked(&none_kept, "me"),
        ];
        let chosen = [LovedTracks::Lastfm, LovedTracks::Listenbrainz].into();
        let mut favourites = Favourites::default();
        let changes = vec![change("One", true), change("One", false)];
        favourites.share(&accounts, &chosen, changes);
        favourites.close().await;
        assert_eq!(named.took(), ["+One me@0", "-One me@0"]);
        for other in [unnamed, off, none_kept] {
            assert!(other.took().is_empty(), "{:?}", other.took());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_that_may_pass_is_tried_again_ahead_of_what_waits_behind_it() {
        let service = Hearts::new("lastfm");
        service.answering(&[Reply::Down, Reply::Down]);
        let mut favourites = Favourites::default();
        let changes = vec![change("One", true), change("One", false)];
        favourites.share(&[linked(&service, "me")], &lastfm(), changes);
        after(12).await;
        assert_eq!(service.took(), ["+One me@11", "-One me@11"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lookup_that_fails_is_made_again_before_the_service_is_told() {
        let service = Hearts::new("listenbrainz");
        service.lookups.lock().expect("lock").push(Reply::Down);
        let mut favourites = Favourites::default();
        let chosen = [LovedTracks::Listenbrainz].into();
        let changes = vec![change("One", true)];
        favourites.share(&[linked(&service, "me")], &chosen, changes);
        after(2).await;
        assert_eq!(service.took(), ["+One me@1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn closed_it_sends_what_is_left_once_and_waits_for_no_retry() {
        let service = Hearts::new("listenbrainz");
        service.answering(&[Reply::Down, Reply::Down]);
        let chosen = [LovedTracks::Listenbrainz].into();
        let mut favourites = Favourites::default();
        let changes = ["Waits", "Down", "Looked up"].map(|title| change(title, true));
        favourites.share(&[linked(&service, "me")], &chosen, changes.into());
        tokio::time::sleep(Duration::from_millis(500)).await;
        service
            .lookups
            .lock()
            .expect("lock")
            .extend([Reply::Takes, Reply::Slow]);
        favourites.close().await;
        assert_eq!(service.took(), ["+Looked up me@60"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_refused_or_failed_too_often_is_given_up_and_the_next_one_goes() {
        let service = Hearts::new("lastfm");
        let mut replies = vec![Reply::Refuses];
        replies.extend([Reply::Down; RETRIES.len() + 1]);
        service.answering(&replies);
        let mut favourites = Favourites::default();
        let changes = ["Refused", "Failed", "Next"].map(|title| change(title, true));
        favourites.share(&[linked(&service, "me")], &lastfm(), changes.into());
        let waited: u64 = RETRIES.iter().map(Duration::as_secs).sum();
        after(waited + 1).await;
        assert_eq!(service.took(), [format!("+Next me@{waited}")]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_waits_for_an_account_left_or_no_longer_to_have_it_is_given_up() {
        let service = Hearts::new("lastfm");
        let mine = [linked(&service, "me")];
        let mut off = linked(&service, "me");
        off.enabled = false;
        let nobody = BTreeSet::new();
        let left: [(&str, &[Linked], &BTreeSet<LovedTracks>); 4] = [
            ("unlinked", &[], &lastfm()),
            ("switched off", &[off], &lastfm()),
            ("no longer named", &mine, &nobody),
            ("another account", &[linked(&service, "other")], &lastfm()),
        ];
        for (how, now, chosen) in left {
            let mut favourites = Favourites::default();
            service.answering(&[Reply::Down]);
            let changes = vec![change("Waits", true), change("Behind", true)];
            favourites.share(&mine, &lastfm(), changes);
            tokio::time::sleep(Duration::from_millis(500)).await;
            favourites.share(now, chosen, Vec::new());
            // Back before it would have been tried again: it stays given up.
            favourites.share(&mine, &lastfm(), Vec::new());
            after(5).await;
            assert!(service.took().is_empty(), "{how}: {:?}", service.took());
            favourites.share(&mine, &lastfm(), vec![change("Later", true)]);
            favourites.close().await;
            let took = std::mem::take(&mut *service.took.lock().expect("lock"));
            let later = took.len() == 1 && took[0].starts_with("+Later me@");
            assert!(later, "{how}: {took:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_lookup_is_given_up_with_its_account_but_a_request_sent_is_let_finish() {
        let service = Hearts::new("listenbrainz");
        let mine = [linked(&service, "me")];
        let chosen = [LovedTracks::Listenbrainz].into();
        let mut favourites = Favourites::default();
        let changes = || vec![change("One", true)];

        service.lookups.lock().expect("lock").push(Reply::Slow);
        favourites.share(&mine, &chosen, changes());
        after(1).await;
        favourites.share(&[], &chosen, Vec::new());
        // Sent at once, not once the lookup given up has answered.
        service.answering(&[Reply::Slow]);
        favourites.share(&mine, &chosen, changes());
        after(1).await;
        favourites.share(&[], &chosen, Vec::new());
        favourites.close().await;
        assert_eq!(service.took(), ["+One me@61"]);
    }
}
