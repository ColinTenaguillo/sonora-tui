//! Sonora Sessions: listening together with other Sonora apps through its
//! session server. One listener starts a session and shares its six-digit
//! code, others join with it, and whatever anyone in it plays, pauses or
//! seeks to plays the same way for everyone. Each member plays it on the
//! service signed in there, finding the others' songs on it; files on a
//! disk are never shared.
//!
//! What is here knows nothing of the screen or the player. It is told what
//! plays here as a [`Here`], and answers with [`Order`]s for the shell to
//! carry out.

pub(crate) mod link;
pub(crate) mod matches;
pub(crate) mod server;
pub(crate) mod wire;

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::sync::{PoisonError, RwLock};
use std::time::{Duration, Instant};

use music::{Track, TrackId};
use tokio::sync::mpsc::UnboundedReceiver;

pub use link::Heard;
pub use matches::{Found, Wanted};
pub use wire::{Capability, Member};

use link::Link;
use matches::{Foreign, Localised, Matches};
use rooms::room::{outgoing, tag};
use rooms::seat::Ticket;
use wire::{Carried, Reason, Reply, Request, Shared, VERSION};

/// What is said of a session that could not be had for no reason the
/// listener can do anything about.
const NOT_LET_IN: &str = "The Session could not be started or joined.";
/// How many digits a session code has.
pub const CODE_LENGTH: usize = 6;
/// How many upcoming tracks are shared. The server keeps no more than this
/// either.
pub const UPCOMING: usize = 100;
/// How many of the list's upcoming tracks are shared after the ones queued
/// by hand. The rest follow as playback reaches them, so starting a song
/// from a big library does not hand the session all of it.
const WINDOW: usize = 20;
/// How far playback here may stray from the session's before it is moved
/// back in step.
const DRIFT: Duration = Duration::from_millis(250);
/// How far it may stray when the session pauses or resumes, or a track here
/// has just loaded, which is when a seek goes unheard or nearly so.
const NUDGE: Duration = Duration::from_millis(80);
/// How near its end the track here may be for the session's move to the
/// next one to wait for it to play out here, rather than cut it short. It
/// is also how long that wait may last.
const LATE: Duration = Duration::from_secs(5);
/// How long after the sleep timer stopped playback here a move to the next
/// track may still be one sent before the others heard of it.
const CROSSED: Duration = Duration::from_secs(2);
/// How often playback here is compared with the session's.
const CHECK: Duration = Duration::from_secs(2);
/// How many readings of the server's clock are kept. The one that took the
/// shortest round trip is trusted.
const SAMPLES: usize = 8;
/// How many times a dropped connection is tried again before the session is
/// given up.
const RETRIES: u32 = 8;
/// How long the session's song may be looked for here before the listener
/// is told that nothing came of it.
const LOOKING: Duration = Duration::from_secs(30);

/// What plays here, as the shell reads it for the session.
#[derive(Clone, Debug, Default)]
pub struct Here {
    /// The service signed in here, by its slug.
    pub provider: &'static str,
    /// Whether its covers can be fetched by anyone, and so be shared.
    pub public_art: bool,
    pub track: Option<Track>,
    /// What is to come, each with whether it was queued by hand: those
    /// queued by hand, then the next of the list.
    pub upcoming: Vec<(Track, bool)>,
    /// Whether it plays, or is to play once it has loaded.
    pub playing: bool,
    pub loading: bool,
    pub position: Duration,
    /// How many seeks, ends, failures and starts there have been here: a
    /// change since the last look is something the listener did.
    pub seeks: u64,
    pub ends: u64,
    pub fails: u64,
    pub starts: u64,
    /// The track that failed last.
    pub failed: Option<TrackId>,
}

impl Here {
    /// Whether an account is in. While none is, nothing can be found or
    /// played here, and a player emptied by leaving a service is not the
    /// listener stopping the music for everyone.
    fn signed_in(&self) -> bool {
        !self.provider.is_empty()
    }
}

/// What the shell is asked to do.
#[derive(Debug)]
pub enum Order {
    /// Hear what the server says on this receiver.
    Hear(UnboundedReceiver<Heard>),
    /// Play `track` from `at`, paused unless `playing`. `ahead` is where it
    /// is among what is to come here, to move on to it rather than start it
    /// alone. What is to come is then `upcoming`.
    Play {
        track: Box<Track>,
        at: Duration,
        playing: bool,
        ahead: Option<usize>,
        upcoming: Vec<(Track, bool)>,
    },
    /// What is to come is this now.
    Upcoming(Vec<(Track, bool)>),
    Resume,
    Pause,
    Seek(Duration),
    /// Look for these songs on the service here.
    Find(Vec<Wanted>),
    /// Something for the listener to read.
    Say(String),
}

impl Order {
    /// Whether carrying it out changes what plays here.
    pub fn moves_playback(&self) -> bool {
        !matches!(self, Order::Hear(_) | Order::Find(_) | Order::Say(_))
    }
}

/// The session the listener is in, as the server last described it.
#[derive(Clone, Debug)]
pub struct Room {
    pub code: String,
    /// The slug of the service the session was started on.
    pub provider: String,
    pub members: Vec<Member>,
    /// What the session asks of every member by now.
    needs: Vec<Capability>,
    /// The id the server knows this app by.
    you: String,
}

impl Room {
    /// Whether the members each play from their own service. Otherwise
    /// every member plays from `provider`.
    pub fn cross_provider(&self) -> bool {
        self.needs.contains(&Capability::CrossProvider)
    }

    /// Whether someone on another service could join: once every member's
    /// app finds the others' songs on its own service, which one too old to
    /// say does not, or once the session asks that of them all.
    pub fn takes_any_provider(&self) -> bool {
        let finds = |member: &Member| member.can(Capability::CrossProvider);
        self.cross_provider() || self.members.iter().all(finds)
    }

    /// Whether this app hosts the session, so leaving it ends it for
    /// everyone.
    pub fn hosting(&self) -> bool {
        self.members.iter().any(|m| m.host && m.id == self.you)
    }

    pub fn is_you(&self, member: &Member) -> bool {
        member.id == self.you
    }
}

/// What playback here looked like when it was last shared or brought in
/// step, so a change made here can be told from one the session made.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mark {
    track: Option<TrackId>,
    playing: bool,
    upcoming: Vec<(TrackId, bool)>,
}

/// What playback here is held for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The song is still being looked for on this service.
    Looking,
    /// Nothing more will come of it here: this service does not have it,
    /// it could not be looked for, or it would not load. The hold lasts
    /// until the session moves on.
    MovingOn,
}

/// Playback here held for a song of the session that cannot play here.
/// Playback let loose would take the listener through their own queue,
/// away from everyone else.
#[derive(Debug)]
struct Hold {
    id: TrackId,
    song: String,
    waiting: Held,
    since: Instant,
    overdue: bool,
    /// `Here::starts` as the hold began, so the listener starting another
    /// song is told from this app holding playback.
    asked: u64,
}

/// What `Here`'s counters were when playback was last shared or brought in
/// step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counts {
    seeks: u64,
    ends: u64,
    fails: u64,
}

impl Counts {
    fn of(here: &Here) -> Self {
        Self {
            seeks: here.seeks,
            ends: here.ends,
            fails: here.fails,
        }
    }
}

/// The listener's Sonora Session.
#[derive(Debug, Default)]
pub struct Listening {
    room: Option<Room>,
    link: Option<Link>,
    /// The link of a session just left, still telling the server so.
    closing: Option<tokio::task::JoinHandle<()>>,
    /// Whether a start or join waits for the server's answer.
    asking: bool,
    /// When a dropped connection is tried again.
    retry: Option<Instant>,
    retries: u32,
    /// The server sessions go through.
    server: String,
    /// What the server knows this listener's place in the session by.
    /// Whoever has it can take the place, so it goes to that server alone.
    place: Option<Ticket>,
    /// The member this app is in the session, or was before the connection
    /// dropped.
    was: Option<String>,
    /// Who this listener is to the others: a name and a picture.
    me: (String, Option<String>),
    /// The session's playback as last heard or sent.
    shared: Option<Shared>,
    /// A state to bring playback in step with.
    waiting: Option<Shared>,
    baseline: Option<Mark>,
    counts: Counts,
    /// Whether a track this app moved the session to is loading. The
    /// session hears it as paused until it plays here.
    starting: bool,
    /// Whether playback was loading when last looked at.
    loading: bool,
    /// Since when the session's next track waits for the one here to play
    /// out.
    deferred: Option<Instant>,
    /// When the sleep timer stopped playback here at the end of a track, and
    /// the session's next one if it had one, until a move to it that crossed
    /// the timer was answered.
    dozed: Option<(Instant, Option<TrackId>)>,
    /// The last state this app sent, and the last of its own the server
    /// echoed. States from others in between are older than one of ours.
    sent: u64,
    echoed: u64,
    /// Round trips and clock offsets of the latest pings, in milliseconds.
    clock: VecDeque<(u64, i64)>,
    /// When playback here was last compared with the session's.
    checked: Option<Instant>,
    matches: Matches,
    /// Whether a lookup is out.
    finding: bool,
    hold: Option<Hold>,
    /// The song the listener was told cannot play here, so they hear it once.
    told: Option<TrackId>,
    /// The song the listener was told plays here as a clean copy.
    cleaned: Option<TrackId>,
    /// The session's songs that failed to load here: not loaded again.
    unplayable: HashSet<TrackId>,
    /// The stations this app told the session of, by their addresses: it
    /// naming one back does not make it another listener's.
    stations: HashSet<String>,
    orders: Vec<Order>,
}

impl Listening {
    /// What the shell is to do, in the order it was asked.
    pub fn orders(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.orders)
    }

    pub fn room(&self) -> Option<&Room> {
        self.room.as_ref()
    }

    /// Whether there is a session, or one is on its way.
    pub fn active(&self) -> bool {
        self.room.is_some() || self.asking
    }

    /// Whether a start or join is on its way.
    pub fn asking(&self) -> bool {
        self.asking && self.room.is_none()
    }

    /// Whether the connection dropped and is being made again.
    pub fn reconnecting(&self) -> bool {
        self.room.is_some() && (self.retry.is_some() || self.asking)
    }

    /// What playback here is held for, in words, while the session plays
    /// a song that cannot play here: play, pause and seeks wait for it.
    pub fn held(&self) -> Option<String> {
        let hold = self.hold.as_ref()?;
        Some(match hold.waiting {
            Held::Looking => format!("Looking for {} on your service", hold.song),
            Held::MovingOn => format!("Waiting until the Session moves on from {}", hold.song),
        })
    }

    /// Whether moving to another song is held too: only the host can move
    /// the session off a song this service lacks.
    pub fn held_from_moving_on(&self) -> bool {
        self.hold.is_some() && !self.room.as_ref().is_some_and(Room::hosting)
    }

    /// Starts a session on `here`'s service, through `server`, as `me`.
    pub fn start(&mut self, server: String, me: (String, Option<String>), here: &Here) {
        if self.room.is_some() || self.asking {
            return;
        }
        (self.server, self.me) = (server, me);
        let Some(place) = self.new_place() else {
            return;
        };
        let request = Request::Create {
            version: VERSION,
            name: self.me.0.clone(),
            image: self.me.1.clone(),
            provider: here.provider.to_owned(),
            features: Capability::supported(),
            token: place.token,
        };
        self.connect(request);
    }

    /// A place of its own for the session about to be started or joined, or
    /// none, said, where the system gives nothing to make its secret of.
    fn new_place(&mut self) -> Option<Ticket> {
        match Ticket::new(self.server.clone()) {
            Ok(place) => self.place = Some(place),
            Err(e) => {
                tracing::warn!("listening: {e:#}");
                self.place = None;
                self.say(NOT_LET_IN);
            }
        }
        self.place.clone()
    }

    /// Joins the session `code` names, on `here`'s service.
    pub fn join(&mut self, code: &str, server: String, me: (String, Option<String>), here: &Here) {
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        if code.len() != CODE_LENGTH || self.asking {
            return;
        }
        if self.room.as_ref().is_some_and(|room| room.code == code) {
            return;
        }
        if self.room.is_some() {
            self.leave();
        }
        (self.server, self.me) = (server, me);
        if let Some(place) = self.new_place() {
            self.connect(self.join_request(code, here.provider, place, None));
        }
    }

    /// The join that takes `place` in the session `code` names, as the
    /// member this app `was` there, if it was.
    fn join_request(
        &self,
        code: String,
        provider: &str,
        place: Ticket,
        was: Option<String>,
    ) -> Request {
        Request::Join {
            version: VERSION,
            code,
            name: self.me.0.clone(),
            image: self.me.1.clone(),
            providers: vec![provider.to_owned()],
            provider: Some(provider.to_owned()),
            features: Capability::supported(),
            token: place.token,
            was,
        }
    }

    /// The join that puts this app back in its place in its session: on the
    /// service here, or while no account is in, on the one the others know
    /// it by.
    fn rejoin(&self, here: &Here) -> Option<Request> {
        let room = self.room.as_ref()?;
        let you = room.members.iter().find(|m| room.is_you(m));
        let left = you.and_then(|you| you.provider.as_deref());
        let provider = match here.signed_in() {
            true => here.provider,
            false => left.unwrap_or(&room.provider),
        };
        let (code, was) = (room.code.clone(), self.was.clone());
        Some(self.join_request(code, provider, self.place.clone()?, was))
    }

    /// Waits a moment for the session left last to have told the server,
    /// so quitting the app leaves it rather than drops out of it.
    pub async fn closed(&mut self) {
        if let Some(task) = self.closing.take() {
            let _ = tokio::time::timeout(Duration::from_secs(1), task).await;
        }
    }

    /// Leaves the session, which ends it for everyone when this app hosts
    /// it.
    pub fn leave(&mut self) {
        let Some(room) = self.room.as_ref() else {
            if self.asking {
                self.reset();
            }
            return;
        };
        let said = match room.hosting() {
            true => "Session ended",
            false => "You left the Session",
        };
        // The end of the code alone: whoever reads the log cannot join.
        tracing::info!("listening {}: {said}", tag(&room.code));
        if let Some(link) = self.link.take() {
            link.send(Request::Leave);
            self.closing = link.close();
        }
        self.reset();
        self.say(said);
    }

    /// Removes the member `id` from the session this app hosts.
    pub fn kick(&self, id: &str) {
        let hosting = self.room.as_ref().is_some_and(Room::hosting);
        if let (true, Some(link)) = (hosting, &self.link) {
            let member = id.to_owned();
            link.send(Request::Kick { member });
        }
    }

    fn connect(&mut self, first: Request) {
        let (link, heard) = Link::open(self.server.clone(), first);
        self.link = Some(link);
        self.asking = true;
        self.orders.push(Order::Hear(heard));
    }

    /// What the server said.
    pub fn heard(&mut self, heard: Heard, here: &Here) {
        match heard {
            Heard::Reply(reply) => self.on_reply(*reply, here),
            Heard::Lost => self.lost(),
        }
    }

    fn on_reply(&mut self, reply: Reply, here: &Here) {
        match reply {
            Reply::Joined {
                code,
                provider,
                needs,
                you,
                members,
                state,
            } => {
                tracing::info!(
                    "listening {}: in a session of {} on {provider}",
                    tag(&code),
                    members.len()
                );
                let needs = asked_for(&needs);
                let room = Room {
                    code,
                    provider,
                    members,
                    needs,
                    you,
                };
                self.on_joined(room, state, here);
            }
            Reply::Members { members, needs } => {
                if let Some(room) = self.room.as_mut() {
                    room.members = members;
                    room.needs = asked_for(&needs);
                }
            }
            Reply::State { state, by, seq } => self.on_state(state, &by, seq, here),
            Reply::Pong { t, now } => self.sample(t, now),
            Reply::Ended => {
                self.reset();
                self.say("Session ended");
            }
            Reply::Kicked => {
                self.reset();
                self.say("The host removed you from the Session");
            }
            Reply::Error { reason, provider } => self.refused(reason, provider),
        }
    }

    /// In the session now: what it plays is played here, or, where it
    /// plays nothing, what plays here is what it plays.
    fn on_joined(&mut self, room: Room, state: Option<Shared>, here: &Here) {
        self.asking = false;
        self.retries = 0;
        self.retry = None;
        self.was = Some(room.you.clone());
        self.room = Some(room);
        self.echoed = self.sent;
        self.baseline = None;
        self.shared = state.clone();
        self.counts = Counts::of(here);
        self.starting = false;
        match state.filter(|state| state.track.is_some()) {
            Some(state) => {
                self.waiting = Some(state);
                self.catch_up(here);
            }
            None => self.publish(here),
        }
    }

    /// A state the server took, numbered `seq` by `by`. This app's own,
    /// echoed, is what the others now play; one of another member's sent
    /// before it is older, and passed over.
    fn on_state(&mut self, state: Shared, by: &str, seq: u64, here: &Here) {
        let Some(room) = &self.room else {
            return;
        };
        if by == room.you {
            self.echoed = self.echoed.max(seq);
            // An earlier one of ours is no longer what the session plays.
            if seq == self.sent {
                self.shared = Some(state);
            }
            return;
        }
        if self.echoed < self.sent {
            tracing::debug!("listening: passing over a state older than our own");
            return;
        }
        // Only the host moves a session on at the end of a track, so what
        // anyone else plays is no such move crossing the sleep timer.
        if !room.members.iter().any(|m| m.host && m.id == by) {
            self.dozed = None;
        }
        self.shared = Some(state.clone());
        self.waiting = Some(state);
        self.catch_up(here);
    }

    /// Says why the server turned down a start or join. A refusal of
    /// anything else only goes to the log, since the session carries on.
    fn refused(&mut self, reason: Reason, provider: Option<String>) {
        if !self.asking {
            tracing::warn!("listening: the server refused a request: {reason:?}");
            // A state of ours turned down is echoed never, and the others'
            // would be passed over for good waiting for it.
            self.echoed = self.sent;
            return;
        }
        let rejoining = self.room.is_some();
        // The place is nobody else's to have: nothing but this app holds its
        // secret. It went to a join of ours whose answer was lost with the
        // connection, under a name this app never heard.
        if rejoining && reason == Reason::Moved && self.was.take().is_some() {
            self.asking = false;
            self.link = None;
            self.retry = Some(Instant::now());
            return;
        }
        self.reset();
        self.say(&refusal(reason, provider.as_deref(), rejoining));
    }

    /// Tries a dropped connection again a little later each time, or gives
    /// up on it.
    fn lost(&mut self) {
        self.link = None;
        if self.room.is_none() {
            if self.asking {
                self.reset();
                self.say("Could not reach Sonora Session. Try again later.");
            }
            return;
        }
        if self.retries >= RETRIES {
            self.reset();
            return self.say("Lost the connection to the Session");
        }
        let wait = Duration::from_secs(1 << self.retries.min(4));
        self.retries += 1;
        self.asking = false;
        tracing::info!("listening: connection lost, trying again in {wait:?}");
        self.retry = Some(Instant::now() + wait);
    }

    /// Drops the session and everything kept about it.
    fn reset(&mut self) {
        let orders = std::mem::take(&mut self.orders);
        *self = Self {
            server: std::mem::take(&mut self.server),
            me: std::mem::take(&mut self.me),
            // A session left may be joined again, and still names them.
            stations: std::mem::take(&mut self.stations),
            closing: self.closing.take(),
            orders,
            ..Self::default()
        };
    }

    /// The clock went on: the connection is tried again when due, the
    /// session is moved on where only this app can, and playback here is
    /// compared with the session's every `CHECK`.
    pub fn tick(&mut self, here: &Here) {
        if self.retry.is_some_and(|at| at <= Instant::now()) {
            self.retry = None;
            if let Some(request) = self.rejoin(here) {
                self.connect(request);
            }
        }
        if self.room.is_none() || self.checked.is_some_and(|at| at.elapsed() < CHECK) {
            return;
        }
        self.checked = Some(Instant::now());
        self.carry_on(here);
        match self.waiting.is_some() {
            true => self.catch_up(here),
            false => self.realign(DRIFT, here),
        }
    }

    /// Follows playback here: a state waiting for its track, a change to
    /// share, and a track that just loaded, brought in step while a seek
    /// still costs nothing heard.
    pub fn playback(&mut self, here: &Here) {
        if self.room.is_none() {
            return;
        }
        let loaded = std::mem::replace(&mut self.loading, here.loading) && !here.loading;
        if self.waiting.is_some() {
            self.catch_up(here);
        }
        // Until the shell has carried that out, `here` is what played before
        // it, and no change of the listener's.
        if !self.orders.iter().any(Order::moves_playback) {
            self.publish(here);
        }
        if loaded {
            self.realign(NUDGE, here);
        }
    }

    /// The sleep timer stopped playback here as its track ended: a pause
    /// like any other, for everyone. A move to the next track may have
    /// waited for that end, or be on its way from the host, whose track
    /// ends too, and would start it here.
    pub fn doze(&mut self) {
        let next = match (&self.waiting, &self.shared) {
            (Some(moved), _) => moved.track.as_ref(),
            (None, Some(shared)) => shared.upcoming.first(),
            // In no session.
            (None, None) => return,
        };
        let next = next.and_then(|carried| carried.id.clone());
        self.dozed = Some((Instant::now(), next));
    }

    /// Takes playback here as what the session plays, once the shell has
    /// carried out what it was asked: what it did is no change of the
    /// listener's.
    pub fn carried_out(&mut self, here: &Here) {
        if self.baseline.is_some() {
            self.counts = Counts::of(here);
            self.baseline = Some(mark(here));
            self.loading = here.loading;
        }
    }

    /// A service was signed in to here: what was found or read for the one
    /// before is not this one's, and the others see where this app listens.
    pub fn signed_in(&mut self, here: &Here) {
        let Some(room) = &self.room else {
            return;
        };
        if !room.cross_provider() && room.provider != here.provider {
            return self.leave();
        }
        self.matches.clear();
        self.own(here);
        self.finding = false;
        self.hold = None;
        self.told = None;
        self.cleaned = None;
        self.unplayable.clear();
        if self.waiting.is_none() {
            self.waiting = self.shared.clone();
        }
        if let Some(link) = &self.link {
            let provider = here.provider.to_owned();
            link.send(Request::Provider { provider });
        }
        self.catch_up(here);
    }

    /// What looking for some of the session's songs came back with, here on
    /// `provider`.
    pub fn found(&mut self, found: Vec<(Wanted, Found)>, provider: &str, here: &Here) {
        self.finding = false;
        if !here.signed_in() || here.provider != provider || self.room.is_none() {
            return;
        }
        let mut fresh = false;
        for (wanted, found) in found {
            note_found(&wanted, &found, provider);
            fresh |= matches!(found, Found::Here(_));
            self.matches.record(wanted, found);
        }
        let Some(shared) = self.shared.clone() else {
            return;
        };
        if fresh && self.waiting.is_none() {
            self.queue_found(&shared, here);
        }
        self.find(&shared, here);
        self.catch_up(here);
    }

    /// Puts the songs of `shared` just found in the queue here, at once: one
    /// known here and not queued reads as one the listener took out, and
    /// goes from everyone's queue with the next change made here. What
    /// plays is left alone, as the session has a track that still loads
    /// here as paused.
    fn queue_found(&mut self, shared: &Shared, here: &Here) {
        let (Some(room), Some(track)) = (&self.room, &here.track) else {
            return;
        };
        let session = room.provider.as_str();
        let plays = |carried: &Carried| {
            let id = self.matches.here_id(carried, session, here.provider);
            id.is_some() && id == track.id
        };
        let playing = shared.track.as_ref().filter(|carried| plays(carried));
        // A song may be over here before the host moves the session on.
        let ahead = || wire::moved_to(shared, shared.upcoming.iter().position(plays)?);
        let Some(state) = playing.map(|_| shared.clone()).or_else(ahead) else {
            return;
        };
        if let Localised::Ready(local) = self.localise(&state, session, here) {
            self.queue_up(&local, here);
        }
    }

    /// Brings playback in step with the state waiting for it. Songs of
    /// other services are looked for here first, and the state waits for
    /// the one playing.
    fn catch_up(&mut self, here: &Here) {
        if !here.signed_in() {
            return;
        }
        let Some(session) = self.room.as_ref().map(|room| room.provider.clone()) else {
            return;
        };
        let Some(state) = self.waiting.take() else {
            return;
        };
        self.find(&state, here);
        // The host started another song here while the session's own was
        // held, or the sleep timer stopped the music here: that is what the
        // session plays now.
        if self.took_over(here) || self.asleep(&state, here) {
            self.hold = None;
            self.told = None;
            self.deferred = None;
            return self.share_here(here);
        }
        let local = match self.localise(&state, &session, here) {
            Localised::Ready(local) => local,
            Localised::Pending(track) => {
                self.stop_for(&track, Held::Looking, here);
                self.note_overdue(&track);
                self.waiting = Some(state);
                return;
            }
            Localised::Missing(track) => {
                self.stop_for(&track, Held::MovingOn, here);
                let why = match shareable(&track) {
                    true => "is not on this service",
                    false => "only plays for the member who shared it",
                };
                self.tell_about(&track, why);
                self.waiting = Some(state);
                return;
            }
            Localised::Unchecked(track) => {
                self.stop_for(&track, Held::MovingOn, here);
                self.tell_about(&track, "could not be looked for on this service");
                self.waiting = Some(state);
                return;
            }
        };
        let failed = local.track.as_ref().filter(|carried| {
            let id = carried.id.as_ref();
            id.is_some_and(|id| self.unplayable.contains(id))
        });
        if let Some(track) = failed.map(|carried| carried.track.clone()) {
            self.stop_for(&track, Held::MovingOn, here);
            self.waiting = Some(state);
            return;
        }
        self.hold = None;
        self.told = None;
        if let (Some(wanted), Some(playing)) = (&state.track, &local.track) {
            self.tell_clean(wanted, playing);
        }
        self.apply(local, state, here);
    }

    /// Whether the host asked for another song here while the session's own
    /// was held back.
    fn took_over(&self, here: &Here) -> bool {
        let started = self
            .hold
            .as_ref()
            .is_some_and(|hold| here.starts != hold.asked);
        started && self.room.as_ref().is_some_and(Room::hosting)
    }

    /// Whether `state` is a move to the next track that crossed the sleep
    /// timer stopping playback here: to any, where the session knew of no
    /// next one. Once: whoever presses play after that is followed.
    fn asleep(&mut self, state: &Shared, here: &Here) -> bool {
        if !state.playing || here.playing {
            return false;
        }
        let to = state.track.as_ref().and_then(|carried| carried.id.clone());
        let dozed = self.dozed.take();
        dozed.is_some_and(|(at, next)| at.elapsed() < CROSSED && (next.is_none() || next == to))
    }

    /// Holds playback here while the session plays `track`, which cannot
    /// play here for now.
    fn stop_for(&mut self, track: &Track, waiting: Held, here: &Here) {
        let Some(id) = track.id.clone() else {
            return;
        };
        match self.hold.as_mut() {
            Some(hold) if hold.id == id => hold.waiting = waiting,
            _ => {
                tracing::info!("listening: {} cannot play here, holding", track.name);
                self.hold = Some(Hold {
                    id,
                    song: track.name.clone(),
                    waiting,
                    since: Instant::now(),
                    overdue: false,
                    asked: here.starts,
                });
            }
        }
        if here.playing {
            self.orders.push(Order::Pause);
        }
    }

    /// Says that the song has been looked for far longer than a lookup may
    /// take, so the listener is not left waiting with nothing said.
    fn note_overdue(&mut self, track: &Track) {
        let Some(hold) = self.hold.as_mut() else {
            return;
        };
        if hold.overdue || hold.since.elapsed() < LOOKING {
            return;
        }
        hold.overdue = true;
        tracing::warn!("listening: {} looked for with no answer", track.name);
        self.tell_about(track, "could not be looked for on this service");
    }

    /// Tells the listener once what keeps the session's song from playing
    /// here.
    fn tell_about(&mut self, track: &Track, what: &str) {
        if track.id.is_none() || self.told == track.id {
            return;
        }
        self.told = track.id.clone();
        self.say(&format!(
            "{} {what}. Playback pauses here until the Session moves on.",
            track.name
        ));
    }

    /// Tells the listener once that only a clean copy of the session's
    /// explicit song is here.
    fn tell_clean(&mut self, wanted: &Track, playing: &Carried) {
        if !wanted.explicit || playing.explicit || playing.id.is_none() {
            return;
        }
        if self.cleaned == playing.id {
            return;
        }
        self.cleaned = playing.id.clone();
        self.say(&format!(
            "Only a clean copy of {} is on this service, so that is the one playing here.",
            wanted.name
        ));
    }

    /// Asks for the songs of `state` from other services to be looked for
    /// here, a few at a time, unless a lookup is out.
    fn find(&mut self, state: &Shared, here: &Here) {
        let Some(room) = self.room.as_ref().filter(|_| !self.finding) else {
            return;
        };
        let wanted = self.matches.wanted(state, &room.provider, here.provider);
        if !wanted.is_empty() {
            self.finding = true;
            self.orders.push(Order::Find(wanted));
        }
    }

    /// `state` as it can play here, with the songs found here for those of
    /// other services and only the covers this app may fetch.
    fn localise(&self, state: &Shared, session: &str, here: &Here) -> Localised {
        let said = state.track.iter().chain(&state.upcoming);
        let named = said.filter_map(|carried| carried.track.cover.as_deref());
        match self.matches.localise(state, session, here.provider) {
            Localised::Ready(local) => {
                let named = named.collect();
                Localised::Ready(with_public_covers(local, here.public_art, &named))
            }
            held => held,
        }
    }

    /// Plays what `state` says, from where the session is now. Only what
    /// differs is touched, so a pause from another member does not load the
    /// track again here. A move that has to wait is kept as the session has
    /// it, `shared`, as more of its songs may be found here meanwhile.
    fn apply(&mut self, state: Shared, shared: Shared, here: &Here) {
        let Some(track) = state.track.as_deref().cloned() else {
            return;
        };
        let Some(id) = track.id.clone() else {
            return;
        };
        if self.waits(&state, &id, here) {
            self.waiting = Some(shared);
            return;
        }
        self.deferred = None;
        let at = self.expected(&state);
        let current = here.track.as_ref().and_then(|track| track.id.clone());
        if current.as_ref() != Some(&id) {
            tracing::info!("listening: playing {id} from {at:?} for the session");
            let ahead = here
                .upcoming
                .iter()
                .position(|(t, _)| t.id.as_ref() == Some(&id));
            let upcoming = state.upcoming_marked();
            let then = upcoming.iter().map(|(track, _)| track);
            self.note_brought(std::iter::once(&track).chain(then));
            self.orders.push(Order::Play {
                track: Box::new(track),
                at,
                playing: state.playing,
                ahead,
                upcoming,
            });
        } else {
            self.keep_in_step(&state, at, here);
        }
        self.starting = false;
        self.settle_on(here, Some(id), state.playing);
    }

    /// Whether the session's move to its playing `id` waits: for the track
    /// here to play out, or, where the copy here is shorter than the one
    /// shared and the session is past its end, paused for the next song.
    fn waits(&mut self, state: &Shared, id: &TrackId, here: &Here) -> bool {
        if !state.playing {
            return false;
        }
        if self.finishing(id, here) {
            return true;
        }
        let over = self.past_end(state);
        if over && here.playing {
            self.orders.push(Order::Pause);
        }
        over
    }

    /// Makes what is to come here what is to come in `state`.
    fn queue_up(&mut self, state: &Shared, here: &Here) {
        let upcoming = state.upcoming_marked();
        if ids(&upcoming) != ids(&here.upcoming) {
            self.note_brought(upcoming.iter().map(|(track, _)| track));
            self.orders.push(Order::Upcoming(upcoming));
        }
    }

    /// Brings the track playing here, the session's, in step with `state`:
    /// what is to come, play or pause, and where it is, `at`.
    fn keep_in_step(&mut self, state: &Shared, at: Duration, here: &Here) {
        self.queue_up(state, here);
        let toggled = state.playing != here.playing;
        if toggled {
            self.orders.push(match state.playing {
                true => Order::Resume,
                false => Order::Pause,
            });
        }
        // A pause or resume lands on the exact spot, where a seek costs
        // nothing heard.
        let tolerance = tolerance(toggled || !state.playing);
        if !here.loading && here.position.abs_diff(at) > tolerance {
            self.orders.push(Order::Seek(at));
        }
    }

    /// The baseline as playback here will be once the orders are carried
    /// out: until then, what it reads is not the listener's doing.
    fn settle_on(&mut self, here: &Here, track: Option<TrackId>, playing: bool) {
        let upcoming = match self.orders.iter().rev().find_map(|order| match order {
            Order::Play { upcoming, .. } | Order::Upcoming(upcoming) => Some(upcoming),
            _ => None,
        }) {
            Some(upcoming) => ids(upcoming),
            None => ids(&here.upcoming),
        };
        self.baseline = Some(Mark {
            track,
            playing,
            upcoming,
        });
        self.counts = Counts::of(here);
    }

    /// Whether the session has moved on to `id` while the track before it
    /// still plays out here, so it is left to end on its own, waiting no
    /// longer than `LATE`.
    fn finishing(&mut self, id: &TrackId, here: &Here) -> bool {
        let next = here.upcoming.first().and_then(|(t, _)| t.id.as_ref());
        let Some(total) = here.track.as_ref().map(|t| t.duration) else {
            return false;
        };
        let near = !total.is_zero() && total.saturating_sub(here.position) < LATE;
        if next != Some(id) || !near || !here.playing || here.loading {
            return false;
        }
        let since = *self.deferred.get_or_insert_with(Instant::now);
        since.elapsed() < LATE
    }

    /// Tells the session what plays here when the listener changed it:
    /// another track, play or pause, a seek, or the queue.
    fn publish(&mut self, here: &Here) {
        if !self.settled() {
            return;
        }
        // A track that failed to load here is this app's own trouble: the
        // session stays on the song, and this app waits for the next one.
        if here.fails != self.counts.fails {
            self.counts.fails = here.fails;
            return self.give_up(here);
        }
        if here.ends != self.counts.ends {
            return self.ended(here);
        }
        let started = self.starting && !here.loading;
        let same = self.baseline.as_ref() == Some(&mark(here)) && here.seeks == self.counts.seeks;
        if started || !same {
            self.share_here(here);
        }
    }

    /// Whether this app is in a session, linked to it and in step with it,
    /// so what plays here is the listener's to share.
    fn settled(&self) -> bool {
        let linked = self.room.is_some() && self.link.is_some() && !self.asking;
        linked && self.waiting.is_none()
    }

    /// A track played out here. That moves every member on by itself, and
    /// the host says where it landed.
    fn ended(&mut self, here: &Here) {
        let hosting = self.room.as_ref().is_some_and(Room::hosting);
        match hosting {
            true => self.advance_session(here),
            false if !here.loading => self.settle(here),
            false => {}
        }
    }

    /// Shares what plays here now.
    fn share_here(&mut self, here: &Here) {
        if !here.signed_in() {
            return;
        }
        let mut state = self.snapshot(here);
        // Nothing plays while the track loads here, so the others load it
        // paused and play once this app says it does.
        self.starting = here.loading && state.playing;
        state.playing &= !here.loading;
        self.share(state, here);
    }

    /// Tells the session that `state` is what it plays now.
    fn share(&mut self, state: Shared, here: &Here) {
        self.own(here);
        let Some(link) = &self.link else {
            return;
        };
        // The server stamps the state as it arrives, by when the track has
        // moved on that far.
        let lead = match state.playing {
            true => self.one_way(),
            false => 0,
        };
        self.sent += 1;
        link.send(Request::State {
            state: Box::new(Shared {
                position: state.position + lead,
                ..state.clone()
            }),
            seq: self.sent,
        });
        self.shared = Some(Shared {
            at: self.server_now(),
            ..state
        });
        self.settle(here);
    }

    /// Takes what plays and is queued here as the listener's: songs of the
    /// server here, and stations. One the session brought was noted as
    /// another listener's as it came, and stays theirs.
    fn own(&mut self, here: &Here) {
        let coming = here.upcoming.iter().map(|(track, _)| track);
        let songs = here.track.iter().chain(coming);
        self.matches.own(songs.clone(), here.provider);
        let stations = songs.filter_map(|track| track.id.as_ref()?.station());
        // As sonora notes one: by its address without the spaces around it.
        self.stations
            .extend(stations.map(|address| address.trim().to_owned()));
    }

    /// Notes the stations among `brought`, which the session has this app
    /// play or queue, as another listener's: sonora then holds them to
    /// public addresses as it tunes in. The listener's own are not, and
    /// play from wherever their names lead at home.
    fn note_brought<'a>(&self, brought: impl Iterator<Item = &'a Track>) {
        brought
            .filter_map(|track| track.id.as_ref()?.station())
            .filter(|address| !self.stations.contains(address.trim()))
            .for_each(music::stations::note_shared);
    }

    /// Takes playback here as what the session plays.
    fn settle(&mut self, here: &Here) {
        self.counts = Counts::of(here);
        self.baseline = Some(mark(here));
    }

    /// Keeps the session on the song that failed to load here, and waits
    /// for the next one.
    fn give_up(&mut self, here: &Here) {
        let Some(session) = self.room.as_ref().map(|room| room.provider.clone()) else {
            return;
        };
        let (Some(shared), Some(failed)) = (self.shared.clone(), here.failed.clone()) else {
            return;
        };
        let Some(carried) = shared.track.clone() else {
            return;
        };
        if self.matches.here_id(&carried, &session, here.provider) != Some(failed.clone()) {
            return;
        }
        self.unplayable.insert(failed);
        self.stop_for(&carried.track, Held::MovingOn, here);
        self.tell_about(&carried.track, "will not play here");
        self.waiting = Some(shared);
    }

    /// Moves the session on to the next track of its own queue, which the
    /// host announces when the one it plays is over.
    fn advance_session(&mut self, here: &Here) {
        let Some(session) = self.room.as_ref().map(|room| room.provider.clone()) else {
            return;
        };
        let Some(next) = self
            .shared
            .as_ref()
            .and_then(|shared| wire::moved_to(shared, 0))
        else {
            return self.share_here(here);
        };
        let mut state = Shared {
            playing: true,
            position: 0,
            at: 0,
            ..next
        };
        // The list here reaches past what the session knows of it, and
        // those songs play on after the session's own.
        let (_, sent) = self.carried(Some(&state), here);
        let tail = self
            .matches
            .with_tail(&sent, &state, &session, here.provider);
        let (upcoming, queued): (Vec<_>, Vec<_>) = tail.into_iter().unzip();
        state.upcoming = upcoming;
        state.queued = marked(queued);
        self.starting = false;
        self.share(state, here);
        self.waiting = self.shared.clone();
        self.catch_up(here);
    }

    /// Moves the session on when its track is over and nothing here will
    /// say so: a host whose song is not on this service hears no end.
    fn carry_on(&mut self, here: &Here) {
        let hosting = self.room.as_ref().is_some_and(Room::hosting);
        let Some(shared) = self.shared.as_ref().filter(|_| hosting && !self.asking) else {
            return;
        };
        if !shared.playing || !self.past_end(shared) || self.playing_along(here) {
            return;
        }
        tracing::info!("listening: the session's song is over here, moving it on");
        self.advance_session(here);
    }

    /// Whether the session's song is the one playing here.
    fn playing_along(&self, here: &Here) -> bool {
        let playing = self.session_id_here(here);
        let current = here.track.as_ref().and_then(|track| track.id.clone());
        playing.is_some() && playing == current && here.playing
    }

    /// Moves playback back in step with the session when it strayed further
    /// than `tolerance`.
    fn realign(&mut self, tolerance: Duration, here: &Here) {
        let Some(state) = self.alongside(here) else {
            return;
        };
        let at = self.unclamped(state);
        let current = here.track.as_ref().map(|track| track.duration);
        let total = current.filter(|total| !total.is_zero());
        // The copy here may be shorter than the one shared, and seeking off
        // its end would play on through the queue here.
        if total.is_some_and(|total| at >= total) {
            if here.playing {
                self.orders.push(Order::Pause);
            }
            return self.settle(here);
        }
        if here.position.abs_diff(at) > tolerance {
            self.orders.push(Order::Seek(at));
        }
    }

    /// The session's state, where its song is the one here, loaded, and
    /// playing or paused as it is, so where it is can be compared.
    fn alongside(&self, here: &Here) -> Option<&Shared> {
        let state = self
            .shared
            .as_ref()
            .filter(|_| !self.asking && self.waiting.is_none())?;
        let current = here.track.as_ref().and_then(|track| track.id.as_ref());
        let same =
            self.session_id_here(here).is_some() && self.session_id_here(here).as_ref() == current;
        let even = here.playing == state.playing && !self.past_end(state);
        (same && !here.loading && even).then_some(state)
    }

    /// The id here of the song the session plays, once it is known.
    fn session_id_here(&self, here: &Here) -> Option<TrackId> {
        let (state, room) = (self.shared.as_ref()?, self.room.as_ref()?);
        let carried = state.track.as_ref()?;
        self.matches.here_id(carried, &room.provider, here.provider)
    }

    /// Where the session's track is now, going by when the server took
    /// `state`, never past the end of the copy it carries.
    fn expected(&self, state: &Shared) -> Duration {
        let at = self.unclamped(state);
        match state.track.as_ref().map(|track| track.duration) {
            Some(total) if !total.is_zero() => at.min(total),
            _ => at,
        }
    }

    /// Never further in than any song runs: the server says when it took
    /// the state, and a song may name no length to hold the count to.
    fn unclamped(&self, state: &Shared) -> Duration {
        let since = match state.playing {
            true => self.server_now().saturating_sub(state.at),
            false => 0,
        };
        music::length(Duration::from_millis(state.position.saturating_add(since)))
    }

    /// Whether `state`'s track would have played out by now.
    fn past_end(&self, state: &Shared) -> bool {
        let total = state.track.as_ref().map(|track| track.duration);
        total.is_some_and(|total| !total.is_zero() && self.unclamped(state) >= total)
    }

    /// Half the round trip of the clock reading that is trusted.
    fn one_way(&self) -> u64 {
        self.clock.iter().map(|(trip, _)| *trip).min().unwrap_or(0) / 2
    }

    /// Notes a reading of the server's clock taken by a ping sent at `t`.
    fn sample(&mut self, t: u64, now: u64) {
        let here = link::now();
        let trip = here.saturating_sub(t);
        // A server can name any time: counted wide, then held to what an
        // offset can be.
        let offset = i128::from(now) + i128::from(trip / 2) - i128::from(here);
        let offset = offset.clamp(i64::MIN.into(), i64::MAX.into()) as i64;
        self.clock.push_back((trip, offset));
        if self.clock.len() > SAMPLES {
            self.clock.pop_front();
        }
    }

    /// The server's clock now, going by the reading with the shortest round
    /// trip.
    fn server_now(&self) -> u64 {
        let best = self.clock.iter().min_by_key(|(trip, _)| *trip);
        link::now().saturating_add_signed(best.map_or(0, |(_, offset)| *offset))
    }

    /// Playback here as the session sees it. What is the listener's alone
    /// stands for nothing shared, and a song found here for another
    /// service's goes as the track the session carries it as.
    fn snapshot(&self, here: &Here) -> Shared {
        let (track, sent) = self.carried(self.shared.as_ref(), here);
        let sent = self.with_unfound(track.as_ref(), sent, here);
        let (upcoming, queued): (Vec<_>, Vec<_>) = sent.into_iter().unzip();
        Shared {
            track,
            upcoming,
            queued: marked(queued),
            playing: here.playing,
            position: here.position.as_millis() as u64,
            at: 0,
        }
    }

    /// `sent`, what is to come here behind `track`, with the session's songs
    /// this service lacks still among it. Moving to another song of the
    /// session changes where its queue is and not what is in it, so what
    /// follows a song here is held against what follows it there. One the
    /// session has more than once is the copy after which both go on alike.
    fn with_unfound(
        &self,
        track: Option<&Carried>,
        mut sent: Vec<(Carried, bool)>,
        here: &Here,
    ) -> Vec<(Carried, bool)> {
        let (Some(shared), Some(room)) = (&self.shared, &self.room) else {
            return sent;
        };
        let session = room.provider.as_str();
        let same = |a: Option<&Carried>, b: &Carried| {
            a.is_some_and(|a| Foreign::of(a, session) == Foreign::of(b, session))
        };
        let was = shared.track.as_ref();
        let playing = track
            .filter(|track| same(was, track))
            .map(|_| shared.clone());
        // Ahead, unless nothing the session has left plays here and yet songs
        // follow: they are another list's, which opens with this song.
        let plays = |next: &Carried| self.matches.here_id(next, session, here.provider).is_some();
        let ahead = (0..shared.upcoming.len())
            .filter(|n| same(track, &shared.upcoming[*n]))
            .filter_map(|n| wire::moved_to(shared, n))
            .filter(|state| sent.is_empty() || state.upcoming.iter().any(plays));
        // Back before the session's song, which plays again on the way, so
        // less of what follows it is shared where the list goes on.
        let back = (1..=sent.len())
            .filter(|from| same(was, &sent[*from - 1].0))
            .map(|from| {
                let left = match goes_on(&here.upcoming) {
                    true => sent.len() - from,
                    false => usize::MAX,
                };
                let seen = self.matches.as_far_as(left, shared, session, here.provider);
                (from, seen)
            });
        // Or the song here is none of the session's and what follows it is,
        // as where the host goes back from a song missing here.
        let own = std::iter::once((0, shared.clone()));
        let on = playing.into_iter().chain(ahead).map(|state| (0, state));
        let mut places = on.chain(back).chain(own);
        let alike = |(from, state): &(usize, Shared)| {
            let tail = self
                .matches
                .tail(&sent[*from..], state, session, here.provider);
            tail.is_some()
        };
        let Some((from, state)) = places.find(alike) else {
            return sent;
        };
        let after = sent.split_off(from);
        let after = self
            .matches
            .keep_unfound(after, &state, session, here.provider);
        sent.extend(after);
        sent
    }

    /// What plays and what is queued here, each as the session's own copy
    /// of it where it has one.
    fn carried(
        &self,
        shared: Option<&Shared>,
        here: &Here,
    ) -> (Option<Carried>, Vec<(Carried, bool)>) {
        let session = self.room.as_ref().map_or("", |room| room.provider.as_str());
        let mut pairing = self.matches.pairing(shared, session, here.provider);
        let mut carried = |track: &Track| match track.id.as_ref().and_then(|id| pairing.take(id)) {
            Some(carried) => carried,
            None => Carried::new(outgoing(track, here.public_art), here.provider),
        };
        let track = here
            .track
            .as_ref()
            .filter(|t| shareable(t))
            .map(&mut carried);
        // With no account in, what is still queued here would go under no
        // service's name, and nobody could play it.
        let upcoming = here
            .upcoming
            .iter()
            .filter(|(t, _)| here.signed_in() && shareable(t));
        let upcoming = upcoming
            .map(|(track, queued)| (carried(track), *queued))
            .collect();
        (track, upcoming)
    }

    fn say(&mut self, said: &str) {
        self.orders.push(Order::Say(said.to_owned()));
    }
}

/// How far playback here may be from the session's: no further than a
/// seek nobody hears, where it was just paused, resumed or is paused.
fn tolerance(at_rest: bool) -> Duration {
    match at_rest {
        true => NUDGE,
        false => DRIFT,
    }
}

/// Why the server turned down a start or join, in the listener's words.
/// A refused rejoin is a session that ended while the link was down.
fn refusal(reason: Reason, provider: Option<&str>, rejoining: bool) -> String {
    let said = match reason {
        Reason::NotFound if rejoining => "Session ended",
        Reason::NotFound => "No Session goes by that code.",
        Reason::Full => "That Session is full.",
        Reason::RateLimited => "Too many wrong codes. Try again in a few minutes.",
        Reason::TooMany => {
            "Your network already hosts as many Sessions as it may. End one to start another."
        }
        Reason::Provider => {
            let name = provider.map_or("another service", service_name);
            return format!("This Session plays from {name}. Sign in to {name} to join it.");
        }
        Reason::Unsupported => {
            "This Session's members listen on different services, which this app cannot join."
        }
        Reason::Busy | Reason::Version | Reason::Moved | Reason::Invalid | Reason::Unknown => {
            NOT_LET_IN
        }
    };
    said.to_owned()
}

/// What a service is called on screen, by the slug the server knows it by.
pub fn service_name(slug: &str) -> &str {
    crate::config::ProviderKind::of_slug(slug).map_or(slug, |kind| kind.label())
}

/// What playback here is, to tell a change of the listener's.
fn mark(here: &Here) -> Mark {
    let track = here.track.as_ref().and_then(|t| t.id.clone());
    Mark {
        track: track.filter(|id| !private(id)),
        playing: here.playing,
        upcoming: ids(&here.upcoming),
    }
}

/// The upcoming tracks of a queue a session sees: those queued by hand and
/// the next `WINDOW` of the list's, no more than `UPCOMING` in all. What is
/// the listener's alone is none of them, and stays in the queue here.
pub fn shared_upcoming(upcoming: impl Iterator<Item = (Track, bool)>) -> Vec<(Track, bool)> {
    let mut listed = 0;
    let within = |(_, queued): &(Track, bool)| {
        listed += usize::from(!queued);
        *queued || listed <= WINDOW
    };
    let upcoming = upcoming.filter(|(track, _)| shareable(track));
    upcoming.take_while(within).take(UPCOMING).collect()
}

/// Whether the queue may go on past `upcoming`, what a session sees of it.
fn goes_on(upcoming: &[(Track, bool)]) -> bool {
    let listed = upcoming.iter().filter(|(_, queued)| !queued).count();
    listed == WINDOW || upcoming.len() == UPCOMING
}

/// The capabilities of `needs` this app knows.
fn asked_for(needs: &[String]) -> Vec<Capability> {
    let read = |name: &String| {
        let read = Capability::read(name);
        if read.is_none() {
            tracing::warn!("listening: the session asks for {name}, unknown here");
        }
        read
    };
    needs.iter().filter_map(read).collect()
}

/// Whether the track `id` names is the listener's alone: a file on this
/// disk or a station of this network, which mean nothing to the other
/// members, or a station whose address signs in to it, which would hand
/// them the name and password. A session is told of none, and names none.
pub fn private(id: &TrackId) -> bool {
    let signs_in = |address: &str| {
        let read = reqwest::Url::parse(address);
        read.is_ok_and(|url| !url.username().is_empty() || url.password().is_some())
    };
    id.is_private() || id.station().is_some_and(signs_in)
}

/// The covers this app took on a member's word, by address.
static PICKED: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// Notes the cover at `address` as another listener's pick: sonora then
/// looks its host up here before a proxy is asked for it, and the history
/// marks it, to be asked for as carefully in a later run.
pub fn pick(address: &str) {
    music::picture::distrust(address);
    let mut picked = PICKED.write().unwrap_or_else(PoisonError::into_inner);
    picked.insert(address.to_owned());
}

/// Whether the cover at `address` is one another listener picked.
pub fn picked(address: &str) -> bool {
    let picked = PICKED.read().unwrap_or_else(PoisonError::into_inner);
    picked.contains(address)
}

/// Whether a track is one to tell the other members of, or to take from
/// them.
fn shareable(track: &Track) -> bool {
    track.id.as_ref().is_some_and(|id| !private(id))
}

/// `state` with only the covers this app may fetch on another member's word:
/// none where this service keeps its own private, as they carry that
/// member's address, and elsewhere those sonora takes from another listener:
/// short https ones that name neither a private address nor a server of
/// this listener's own. A `file://` one would be read from this disk, and a
/// plain http one asked of any host on this network. Each kept that a
/// member `named` is noted as their pick; the cover of a song found here
/// for theirs is this service's own.
fn with_public_covers(mut state: Shared, public_art: bool, named: &HashSet<&str>) -> Shared {
    let public = |mut carried: Carried| {
        let cover = carried.track.cover.take();
        let cover = cover.filter(|url| public_art && music::picture::accepts(url));
        let theirs = cover.as_deref().filter(|url| named.contains(url));
        theirs.into_iter().for_each(pick);
        carried.track.cover = cover;
        carried
    };
    state.track = state.track.map(public);
    state.upcoming = state.upcoming.into_iter().map(public).collect();
    state
}

/// Which of the upcoming tracks were queued by hand, by index.
fn marked(queued: Vec<bool>) -> Vec<usize> {
    let marked = queued.into_iter().enumerate();
    marked
        .filter_map(|(at, queued)| queued.then_some(at))
        .collect()
}

fn ids(tracks: &[(Track, bool)]) -> Vec<(TrackId, bool)> {
    let id = |(track, queued): &(Track, bool)| Some((track.id.clone()?, *queued));
    tracks.iter().filter_map(id).collect()
}

/// Says in the log what looking for a song came back with.
fn note_found(wanted: &Wanted, found: &Found, here: &str) {
    let song = wanted.song();
    match found {
        Found::Here(hit) if hit.track.id == song.id => {
            tracing::info!("listening: {} is on this server too, by its id", song.name);
        }
        Found::Here(hit) => tracing::info!(
            "listening: {} by {} plays here as {} from {}, by {}",
            song.name,
            song.artists,
            hit.track.name,
            hit.track.album,
            hit.proof
        ),
        Found::Missing => tracing::info!("listening: {} is not on {here}", song.name),
        Found::Failed => tracing::info!("listening: looking for {} on {here} failed", song.name),
    }
}

#[cfg(test)]
mod tests;
