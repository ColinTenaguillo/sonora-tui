//! What plays next.
//!
//! The engine plays one track and stops; everything about "next" lives here.
//! Kept apart from both the engine and the shell so the rules — what shuffle
//! does to an order, what repeat does at the end of a list — can be tested
//! without a sound card or a network.
//!
//! Shuffle reorders a *view* of what is to come rather than the queue
//! itself. The alternative, shuffling the list in place, loses the original
//! order, so turning shuffle off afterwards cannot put it back.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use logic::smart::{self, Mixed, Supply};
use music::connect::{self, Collection, QueuedTrack};

use super::covers::CoverKeys;
use super::history::{self, Kept};
use crate::catalogue::{shared_track, unrepeated, Context};
use crate::domain::{Track, TrackId};
use crate::listening::UPCOMING;

/// What happens at the end of the queue.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Repeat {
    /// Stop at the end.
    #[default]
    Off,
    /// Start the queue again.
    All,
    /// Play the same track again.
    One,
}

impl Repeat {
    /// The next mode, as pressing the button cycles them.
    ///
    /// Not `next`: a queue has a `next` track, and a method of the same name
    /// on the mode reads as iteration.
    pub fn cycle(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }
}

impl From<connect::Repeat> for Repeat {
    fn from(mode: connect::Repeat) -> Self {
        match mode {
            connect::Repeat::Off => Self::Off,
            connect::Repeat::All => Self::All,
            connect::Repeat::One => Self::One,
        }
    }
}

impl From<Repeat> for connect::Repeat {
    fn from(mode: Repeat) -> Self {
        match mode {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

/// What a service's own player is told of the queue, so the account's other
/// apps show it as it is here.
#[derive(Clone, Default, PartialEq)]
pub struct Shared {
    pub queue: connect::QueueWindow,
    /// The album or playlist playing in its own order.
    pub within: Option<Collection>,
    pub repeat: connect::Repeat,
}

/// The queue as how long it is each way: `Action` prints itself to the log.
impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (past, ahead) = (self.queue.previous.len(), self.queue.upcoming.len());
        write!(f, "{past} played, {ahead} to come, in {:?}", self.within)
    }
}

/// The album, playlist or station a list played from comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub from: Context,
    /// Whether the list is all of it, in its own order.
    pub whole: bool,
}

/// How many of the list's songs play between two of the songs smart
/// shuffle mixes in, and how far ahead those reach before more are asked
/// for: Sonora's numbers.
const SMART_SPACING: usize = 3;
const SMART_REACH: usize = 4 * SMART_SPACING;

/// What smart shuffle asks the service for: songs to mix into `mixed`,
/// from where the ones before left off.
#[derive(Debug, Clone, PartialEq)]
pub struct Draw {
    /// Which run of recommendations it is for: an answer to an older one
    /// is for a list or an order the queue no longer has.
    pub round: u64,
    pub mixed: Mixed,
    pub from: smart::Source,
}

/// A track another app of the service put in what is to come.
#[derive(Debug, Clone)]
pub enum Wanted {
    /// One queued here, by the name it was told under.
    Here(String),
    /// One it added.
    Added(Box<Track>),
}

/// Where a queued track came from, which decides what outlives what.
///
/// Every player worth copying keeps these apart. Apple Music draws "Playing
/// Next" above "AutoPlay"; TIDAL's own client does the same. One flat list
/// cannot: starting a new album has to replace the album you were on
/// without throwing away the track you queued by hand, and it has to drop
/// the radio the last album trailed rather than resurrecting it later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Source {
    /// Asked for by name -- "play this next". Survives a change of context,
    /// because the user meant this track rather than this album.
    User,
    /// The album, playlist or mix the current track was started from.
    /// Replaced wholesale when another is started.
    Context,
    /// Filled in by autoplay when everything else ran out. Behind what was
    /// asked for and is still to come, and dropped the moment there is
    /// anything real to play.
    Autoplay,
}

/// One track queued: a track queued twice is two of these.
#[derive(Debug, Clone)]
struct Entry {
    /// Boxed, as a track is some 400 bytes and taking one out moves every
    /// entry behind it.
    track: Box<Track>,
    source: Source,
    /// What tells this one from every other queued since the app started,
    /// another copy of its track included, wherever it moves to.
    uid: u64,
    /// Whether it ever started.
    heard: bool,
    /// Whether smart shuffle mixed it into the list, which does not have
    /// it: it leaves with smart shuffle.
    recommended: bool,
    /// Whether it stands before the track playing without having played, as
    /// shuffle was turned off past its place: the next shuffle plays it.
    passed_over: bool,
}

impl Entry {
    fn new(track: Track, source: Source) -> Self {
        static QUEUED: AtomicU64 = AtomicU64::new(0);
        let uid = QUEUED.fetch_add(1, Ordering::Relaxed);
        let track = Box::new(track);
        Self {
            track,
            source,
            uid,
            heard: false,
            recommended: false,
            passed_over: false,
        }
    }

    /// Whether smart shuffle put it in the queue and the listener left it
    /// where it was put: it has no place there without smart shuffle.
    fn mixed_in(&self) -> bool {
        self.recommended && self.source != Source::User
    }

    /// The same for the service's player. None for a file or a station,
    /// which the service does not have.
    fn shared(&self) -> Option<QueuedTrack> {
        let id = music::TrackId::from(self.track.id.as_str());
        Some(QueuedTrack {
            uid: self.uid.to_string(),
            suggested: self.source == Source::Autoplay,
            recommended: self.recommended,
            ..QueuedTrack::new(id.provider()?.to_owned(), self.source == Source::User)
        })
    }
}

/// A track taken out of the queue, and where it sat, for putting back.
#[derive(Debug, Clone)]
pub struct Taken {
    entry: Entry,
    /// Its index in the queue's tracks, and its place in play order.
    index: usize,
    place: usize,
    was: Was,
}

/// Where a track taken out of the queue stood against the one playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Was {
    Played,
    Playing,
    Coming,
}

impl Taken {
    pub fn track(&self) -> &Track {
        &self.entry.track
    }

    /// Whether it was the track playing, which the player has to leave.
    pub fn was_playing(&self) -> bool {
        self.was == Was::Playing
    }
}

/// The tracks queued up, and where in them the player is.
///
/// One list of all three sources, rather than three lists to keep in step:
/// shuffle, repeat and the position cursor all work on indices, and three
/// of everything would mean three of those too.
#[derive(Debug, Default, Clone)]
pub struct Queue {
    list: Vec<Entry>,
    /// Position in `order`, not in `list` — with shuffle on they differ.
    at: usize,
    /// The order to play in. Indices into `list`.
    order: Vec<usize>,
    shuffled: bool,
    pub repeat: Repeat,
    /// The album or playlist the context was started from, told to the
    /// service as its tracks play: Apple Music files a play under its
    /// playlist, and Spotify's other apps show what it plays from.
    origin: Option<Context>,
    /// The entries that are all of `origin` in its order, by their uids,
    /// where it was started so.
    whole: Vec<u64>,
    /// The uids of `list` as it was queued, where turning shuffle off left
    /// what had played out of that order: repeat starts it again in it.
    home: Vec<u64>,
    /// The album's or the playlist's own entries in its order, which
    /// `reset` puts back, whatever moved or left `list` since.
    laid: Vec<Entry>,
    /// What has been played, newest first.
    ///
    /// Kept rather than dropped so the user can see what a track was --
    /// "what was that?" is a question a player should be able to answer,
    /// and the web keeps a History section for it. Capped: this is a
    /// convenience, not a listening log, and an unbounded one would grow
    /// for the life of the process.
    history: std::collections::VecDeque<Track>,
    /// What the service lists of the account's plays and this app did not
    /// play itself, newest first: shown after the history, never kept.
    elsewhere: Vec<Track>,
    /// The tracks whose radio had nothing to add, so autoplay does not ask
    /// the same question on every tick. A new context forgets them: what is
    /// new depends on the queue and the history, and both have moved.
    dead_ends: std::collections::HashSet<TrackId>,
    /// The tracks no radio came back for, led nowhere for now: the network
    /// may have been out, which some services answer as if they had none.
    unanswered: std::collections::HashSet<TrackId>,
    /// The entry that started last, by its uid: the one the queue is on,
    /// unless that one waits to start.
    started: Option<u64>,
    /// Whether shuffle mixes recommended songs in, where the list is a
    /// playlist or the saved songs. On only with shuffle; over anything
    /// else it stays on and does nothing, as in Sonora.
    smart: bool,
    /// How far the service's recommendations have been drawn.
    supply: Supply,
    /// Counts the lists and orders recommendations were drawn for.
    round: u64,
    /// Whether recommendations are on their way.
    drawing: bool,
    /// The entry playing as a draw failed: no other is tried before the
    /// next one plays.
    missed: Option<u64>,
}

/// The queue as its file holds it between two runs.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved<T> {
    /// The sign-in its tracks are of, as `Session::signed_in_as` names it.
    of: String,
    /// How far along the track it is on the music was.
    position: std::time::Duration,
    list: Vec<SavedEntry<T>>,
    at: usize,
    order: Vec<usize>,
    shuffled: bool,
    smart: bool,
    repeat: Repeat,
    origin: Option<Context>,
    /// Whether the entry it is on had started.
    started: bool,
    /// The places in `list` of what the queue was started with, in its order.
    #[serde(default)]
    laid: Vec<usize>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedEntry<T> {
    #[serde(flatten)]
    kept: Kept<T>,
    source: Source,
    heard: bool,
    recommended: bool,
    #[serde(default)]
    passed_over: bool,
    /// One of the entries that are all of `origin`.
    whole: bool,
}

impl<T> Saved<T> {
    /// Whether every place in it is one: a file edited by hand may say
    /// anything.
    fn holds_together(&self) -> bool {
        let mut rows = self.order.clone();
        rows.sort_unstable();
        rows.into_iter().eq(0..self.list.len()) && self.at < self.list.len()
    }
}

/// Which sign-in the queue in a file is of.
#[derive(serde::Deserialize)]
struct SavedFor {
    of: String,
}

/// The sign-in `of` whichever way it was written: a server is the same one
/// moved from http to https, as in `config::same_server`, and a user name the
/// same in capitals.
fn plain(of: &str) -> String {
    let of = of.to_ascii_lowercase();
    let of = of
        .replacen(" https://", " ", 1)
        .replacen(" http://", " ", 1);
    of.trim_end_matches('/').to_owned()
}

/// The file beside `path` the queue of the sign-in `of` is kept in. Each has
/// its own, so that one left for another is there on the way back. Named by
/// FNV-1a, which stays the same from one build to the next, as the standard
/// library's hash need not.
fn file_of(path: &Path, of: &str) -> PathBuf {
    let hash = plain(of)
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    path.with_extension(format!("{hash:016x}.json"))
}

/// Gives the one queue earlier versions kept at `path`, whoever was signed
/// in, to the sign-in it is of.
pub fn give_back(path: &Path) {
    if let Some(SavedFor { of }) = history::load(path) {
        if let Err(e) = std::fs::rename(path, file_of(path, &of)) {
            tracing::warn!("could not move {}: {e}", path.display());
        }
    }
}

/// The most songs one answer adds to the queue, as in Sonora: a server may
/// name any number of them.
const LONGEST_STRETCH: usize = 500;

/// Writes the queue files beside `path` that earlier versions left with what
/// signs in to a server in them again without, those of other accounts, which
/// this run may never open, too. What they held is let go of: it may be
/// another account's of the same server.
pub fn bare_files(path: &Path) {
    let keys = &CoverKeys::default();
    let files = path.parent().and_then(|dir| std::fs::read_dir(dir).ok());
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let one_of = |file: &PathBuf| {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(&format!("{stem}.")) && name.ends_with(".json")
    };
    let files = files.into_iter().flatten().flatten().map(|f| f.path());
    for file in files.filter(one_of) {
        let saved: Option<Saved<Track>> = history::load(&file);
        let Some(mut saved) = saved else { continue };
        if history::bare(saved.list.iter_mut().map(|entry| &mut entry.kept), keys) {
            history::save(&file, &saved);
        }
    }
}

/// How many played tracks to remember.
///
/// Enough to answer "what was the one before last"; not so many that the
/// list becomes something to scroll through rather than glance at.
const HISTORY: usize = 50;

impl Queue {
    /// Queue `tracks` and start at `start`.
    ///
    /// Playing a track from a list queues the whole list, which is what
    /// makes an album play on rather than stopping after one track.
    pub fn new(tracks: Vec<Track>, start: usize) -> Self {
        let list = queued(tracks, Source::Context);
        let mut q = Queue {
            at: start.min(list.len().saturating_sub(1)),
            order: (0..list.len()).collect(),
            laid: list.clone(),
            list,
            shuffled: false,
            repeat: Repeat::Off,
            origin: None,
            whole: Vec::new(),
            home: Vec::new(),
            history: std::collections::VecDeque::new(),
            elsewhere: Vec::new(),
            dead_ends: std::collections::HashSet::new(),
            unanswered: std::collections::HashSet::new(),
            started: None,
            smart: false,
            supply: Supply::default(),
            round: 0,
            drawing: false,
            missed: None,
        };
        q.at = q.position_of_track(q.at);
        q
    }

    /// Start a new context, keeping what the user queued by hand.
    ///
    /// This is what playing a track from a list does. The album that was
    /// playing goes, and so does any autoplay trailing it -- that radio was
    /// chosen to follow a track nobody is listening to any more. What the
    /// user asked for by name stays, right after the track the new context
    /// starts on, because they asked for the track rather than for the
    /// album it came from.
    pub fn start_context(&mut self, tracks: Vec<Track>, start: usize, origin: Option<Origin>) {
        self.begin(tracks, start, origin, |_| {});
    }

    /// The same with shuffle on. The track at `start` plays first all the
    /// same, and what was queued by hand next, not dealt in with the rest.
    pub fn start_context_shuffled(
        &mut self,
        tracks: Vec<Track>,
        start: usize,
        origin: Option<Origin>,
        rng: &mut impl FnMut(usize) -> usize,
    ) {
        self.begin(tracks, start, origin, |q| q.mix(|_| true, rng));
    }

    /// `tracks` started as a new list, shuffle on, the first to play as
    /// random as the rest: a context started and then shuffled keeps the
    /// track it was started from first. Shuffle off gives them back in the
    /// order they came.
    pub fn start_shuffled(&mut self, tracks: Vec<Track>, rng: &mut impl FnMut(usize) -> usize) {
        self.begin(tracks, 0, None, |q| {
            shuffle(&mut q.order, rng);
            q.shuffled = true;
        });
    }

    /// `tracks` in place of the queue, starting at `start` and in the order
    /// `lay_out` gives them, then what was queued by hand put next.
    fn begin(
        &mut self,
        tracks: Vec<Track>,
        start: usize,
        origin: Option<Origin>,
        lay_out: impl FnOnce(&mut Self),
    ) {
        // Only what is still ahead: a hand-queued track already played is
        // as done as any other. So is the one the queue is on, unless it
        // waits to start: queued with nothing playing, or the next one as
        // the sleep timer stopped the music.
        let heard = self.playing().map(|entry| entry.uid) == self.started;
        let ahead = self.order.iter().skip(self.at + usize::from(heard));
        let by_hand: Vec<Entry> = ahead
            .map(|i| &self.list[*i])
            .filter(|entry| entry.source == Source::User)
            .cloned()
            .collect();
        let kept = by_hand.len();

        self.list = queued(tracks, Source::Context);
        self.laid = self.list.clone();
        // Its entries by name: they are numbered from a count every queue
        // shares, so another one filled meanwhile leaves gaps between them.
        self.whole = match &origin {
            Some(Origin { whole: true, .. }) => self.list.iter().map(|e| e.uid).collect(),
            _ => Vec::new(),
        };
        self.order = (0..self.list.len()).collect();
        self.shuffled = false;
        self.home.clear();
        self.at = start.min(self.list.len().saturating_sub(1));
        self.origin = origin.map(|origin| origin.from);
        self.forget_dead_ends();
        self.forget_recommendations();
        lay_out(self);
        self.put_next(by_hand);
        tracing::debug!(
            tracks = self.list.len(),
            kept,
            at = self.at,
            origin = ?self.origin,
            "queue: context started"
        );
    }

    /// Put a track next, ahead of everything but what is playing.
    ///
    /// Several in a row keep the order they were asked for, which is what
    /// "play next" means everywhere else.
    pub fn play_next(&mut self, track: Track) {
        self.play_next_all(vec![track]);
    }

    /// Put a track at the end of what was asked for, the context included,
    /// ahead of what autoplay found. "Play last" in every other player.
    pub fn play_last(&mut self, track: Track) {
        self.play_last_all(vec![track]);
    }

    /// Put several tracks next, in their order. In one go: one at a time, a
    /// playlist of thousands moved the rest of the queue and rebuilt its
    /// order once for each.
    pub fn play_next_all(&mut self, tracks: Vec<Track>) {
        self.put_next(queued(tracks, Source::User));
    }

    fn put_next(&mut self, entries: Vec<Entry>) {
        let at = self.insert_point();
        let mut place = (self.at + 1).min(self.order.len());
        while self.source_at(place) == Some(Source::User) {
            place += 1;
        }
        self.insert_by_hand(at, place, entries);
    }

    /// Put several tracks last, in their order.
    pub fn play_last_all(&mut self, tracks: Vec<Track>) {
        let place = self.end_of_asked_for();
        // In the list, which is the order once shuffle is off, behind the
        // one playing as well: autoplay may have found that one.
        let playing = self.order.get(self.at).copied();
        let ahead =
            |(i, entry): (usize, &Entry)| Some(i) == playing || entry.source != Source::Autoplay;
        let last = self.list.iter().enumerate().rposition(ahead);
        let at = last.map_or(0, |i| i + 1);
        self.insert_by_hand(at, place, queued(tracks, Source::User));
    }

    /// The gap in play order right after the last track to come that was
    /// asked for, or after the one playing where there is none: where
    /// autoplay's begin.
    fn end_of_asked_for(&self) -> usize {
        let first = (self.at + 1).min(self.order.len());
        let last = (first..self.order.len()).rfind(|row| asked_for_at(self, *row));
        last.map_or(first, |row| row + 1)
    }

    /// Put `entries` in the list at `at`, and in play order at `place`, past
    /// what is playing: shuffled, everything else plays in the order it did.
    fn insert_by_hand(&mut self, at: usize, place: usize, entries: Vec<Entry>) {
        let added = at..at + entries.len();
        self.list.splice(at..at, entries);
        for i in self.order.iter_mut().filter(|i| **i >= at) {
            *i += added.len();
        }
        self.order.splice(place..place, added);
    }

    /// Where a "play next" track goes: after the current one, and after any
    /// hand-queued tracks already waiting behind it.
    fn insert_point(&self) -> usize {
        let playing = self.order.get(self.at).copied().unwrap_or(0);
        let mut at = playing + 1;
        while self.source(at) == Some(Source::User) {
            at += 1;
        }
        at.min(self.list.len())
    }

    fn source(&self, at: usize) -> Option<Source> {
        self.list.get(at).map(|entry| entry.source)
    }

    /// Add tracks autoplay found, behind everything else.
    ///
    /// Autoplay tracks already heard go as new ones come in, so a queue fed
    /// all evening does not grow all evening; the history keeps them. What
    /// is already queued or was already heard is not added again, which is
    /// what stops radio A naming B naming A. The cursor and the shuffle are
    /// left exactly where they are: this is appended to, never restarted.
    pub fn append_autoplay(&mut self, tracks: Vec<Track>) {
        let played: Vec<usize> = self.order.iter().take(self.at).copied().collect();
        self.drop_tracks(|i, source| source == Source::Autoplay && played.contains(&i));

        for track in self.unheard(tracks) {
            self.order.push(self.list.len());
            self.list.push(Entry::new(track, Source::Autoplay));
        }
    }

    /// Those of `tracks`, found for the listener, that bring no song queued
    /// or heard already, nor one of them twice, whichever release each is
    /// from. One queued that will not play stands for no other.
    fn unheard(&self, mut tracks: Vec<Track>) -> Vec<Track> {
        let queued = self.list.iter().map(|entry| &*entry.track);
        let known = || self.history.iter().chain(queued.clone());
        let mut ids: std::collections::HashSet<_> = known().map(|t| t.id.clone()).collect();
        tracks.retain(|track| ids.insert(track.id.clone()));
        tracks.truncate(LONGEST_STRETCH);
        let playable = known().filter(|track| !track.unavailable);
        let held: Vec<_> = playable.map(shared_track).collect();
        let songs = unrepeated(tracks.iter().map(shared_track).collect(), &held);
        let fresh: std::collections::HashSet<_> = songs.into_iter().filter_map(|s| s.id).collect();
        tracks.retain(|track| fresh.contains(&music::TrackId::from(track.id.0.as_str())));
        tracks
    }

    /// Whether shuffle is asked to mix recommended songs in.
    pub fn smart(&self) -> bool {
        self.smart
    }

    /// Whether it does: a shuffled playlist, or the saved songs.
    pub fn mixes(&self) -> bool {
        self.smart && self.shuffled && self.mixable()
    }

    /// Whether the list is one recommended songs can be mixed into: only
    /// a playlist and the saved songs are.
    pub fn mixable(&self) -> bool {
        let origin = self.origin.as_ref().and_then(Context::collection);
        matches!(origin, Some(Collection::Playlist(_) | Collection::Saved))
    }

    /// Have shuffle mix recommended songs in, or no longer: those mixed
    /// in leave with it.
    pub fn set_smart(&mut self, on: bool) {
        if on == self.smart {
            return;
        }
        self.smart = on;
        self.drop_mixed_in();
    }

    /// Take out the songs smart shuffle mixed in, and start recommending
    /// over. The one playing plays on, and one the listener has since put
    /// among those queued by hand was asked for: both stay.
    fn drop_mixed_in(&mut self) {
        let playing = self.order.get(self.at).copied();
        let mixed_in = |(i, entry): (usize, &Entry)| entry.mixed_in() && Some(i) != playing;
        let gone: Vec<bool> = self.list.iter().enumerate().map(mixed_in).collect();
        self.drop_tracks(|i, _| gone[i]);
        self.forget_recommendations();
    }

    /// The queue moved to another song. A song mixed in that played on
    /// as smart shuffle went leaves now; and as repeat starts the list
    /// `again` they all do, for others to be mixed in. The list is then
    /// shuffled anew behind its first track, as in Sonora, or, shuffle off,
    /// back in the order it was queued in.
    fn moved_on(&mut self, again: bool) {
        let mixed_in = self.list.iter().any(Entry::mixed_in);
        if mixed_in && (again || !self.mixes()) {
            self.drop_mixed_in();
        }
        if again && self.shuffled {
            self.mix(|_| true, &mut clock_rng());
        } else if again && !self.home.is_empty() {
            let home = std::mem::take(&mut self.home);
            let places: std::collections::HashMap<u64, usize> = home.into_iter().zip(0..).collect();
            // Those queued since stay behind it.
            let place = |entry: &Entry| places.get(&entry.uid).copied().unwrap_or(usize::MAX);
            self.list.sort_by_key(place);
        }
    }

    /// The row of play order repeat starts again from, which `moved_on`
    /// then has first.
    fn first_again(&self) -> usize {
        let row = |uid: &u64| {
            let mut rows = 0..self.order.len();
            rows.find(|row| self.entry_at(*row).is_some_and(|entry| entry.uid == *uid))
        };
        self.home.iter().find_map(row).unwrap_or(0)
    }

    /// Recommendations start over, and one on its way is for nothing.
    fn forget_recommendations(&mut self) {
        self.round += 1;
        self.supply = Supply::default();
        self.drawing = false;
        self.missed = None;
    }

    /// Whether smart shuffle mixed in the track at `row` of the queue.
    pub fn recommended_at(&self, row: usize) -> bool {
        self.entry_at(row).is_some_and(|entry| entry.recommended)
    }

    fn entry_at(&self, row: usize) -> Option<&Entry> {
        self.list.get(*self.order.get(row)?)
    }

    /// What to ask the service for now, for smart shuffle: nothing while
    /// the songs mixed in reach far enough ahead, too little of the list
    /// follows them to take another, an answer is on its way or the
    /// service has no more to give. Once given, it is on its way.
    pub fn draw(&mut self) -> Option<Draw> {
        let playing = self.playing().map(|entry| entry.uid);
        if self.drawing || !self.mixes() || (self.missed.is_some() && self.missed == playing) {
            return None;
        }
        let from = self.supply.next()?.clone();
        let (first, mixed_end) = (self.first_to_come(), self.mixed_end());
        let unmixed = (mixed_end..self.end_of_asked_for()).filter(|row| self.spaces(*row));
        if mixed_end - first >= SMART_REACH || unmixed.count() < SMART_SPACING {
            return None;
        }
        let mixed = self.mixed()?;
        self.drawing = true;
        let round = self.round;
        Some(Draw { round, mixed, from })
    }

    /// What recommendations are drawn for. The saved songs have no name
    /// at the service, so the queue's own stand for them.
    fn mixed(&self) -> Option<Mixed> {
        match self.origin.as_ref()?.collection()? {
            Collection::Playlist(id) => Some(Mixed::Playlist(id.clone())),
            Collection::Saved => {
                let listed = |entry: &&Entry| entry.source == Source::Context && !entry.recommended;
                let id = |entry: &Entry| {
                    let id = music::TrackId::from(entry.track.id.as_str());
                    id.provider().map(str::to_owned)
                };
                Some(Mixed::Songs(
                    self.list.iter().filter(listed).filter_map(id).collect(),
                ))
            }
            _ => None,
        }
    }

    /// The row after the one playing.
    fn first_to_come(&self) -> usize {
        (self.at + 1).min(self.order.len())
    }

    /// The gap right after the last song mixed in ahead, or after the one
    /// playing where there is none.
    fn mixed_end(&self) -> usize {
        let first = self.first_to_come();
        let last = (first..self.order.len()).rfind(|row| self.recommended_at(*row));
        last.map_or(first, |row| row + 1)
    }

    /// Whether the track at `row`, past the last song mixed in, counts
    /// toward the next: one of the list that can play, not one queued by
    /// hand.
    fn spaces(&self, row: usize) -> bool {
        let listed = |entry: &Entry| entry.source == Source::Context && !entry.track.unavailable;
        self.entry_at(row).is_some_and(listed)
    }

    /// Mix `tracks` into what is to come, one after every third song of
    /// the list from the last one mixed in on, and keep `next` as where
    /// the service goes on from. Those queued or heard already are left
    /// out, and so are those the list has no room for. An answer to an
    /// older `round` is dropped.
    pub fn recommend(&mut self, round: u64, tracks: Vec<Track>, next: Option<smart::Source>) {
        if round != self.round {
            return;
        }
        self.drawing = false;
        let fresh = self.unheard(tracks);
        self.supply.landed(fresh.len(), next);
        let mut fresh = fresh.into_iter();
        // In the list right behind all that was asked for, which leaves
        // every song of it the place a track taken out goes back to by.
        let asked_for = |entry: &Entry| entry.source != Source::Autoplay;
        let mut at = self.list.iter().rposition(asked_for).map_or(0, |i| i + 1);
        let (mut row, mut end, mut counted) = (self.mixed_end(), self.end_of_asked_for(), 0);
        while row < end {
            let song = self.spaces(row);
            row += 1;
            counted += usize::from(song);
            if !song || counted < SMART_SPACING {
                continue;
            }
            let Some(track) = fresh.next() else {
                break;
            };
            let entry = Entry {
                recommended: true,
                ..Entry::new(track, Source::Context)
            };
            self.insert_by_hand(at, row, vec![entry]);
            (at, row, end, counted) = (at + 1, row + 1, end + 1, 0);
        }
    }

    /// The recommendations asked for in `round` did not come.
    pub fn draw_failed(&mut self, round: u64) {
        if round == self.round {
            self.drawing = false;
            self.missed = self.playing().map(|entry| entry.uid);
        }
    }

    /// Autoplay found nothing to add after `seed`.
    pub fn mark_dead_end(&mut self, seed: TrackId) {
        self.dead_ends.insert(seed);
    }

    /// No radio came back for `seed`.
    pub fn mark_unanswered(&mut self, seed: TrackId) {
        self.unanswered.insert(seed);
    }

    /// A radio came back for `seed`, whatever an earlier ask came to.
    pub fn mark_answered(&mut self, seed: &TrackId) {
        self.unanswered.remove(seed);
    }

    /// Autoplay may find something after the seeds it had after all.
    pub fn forget_dead_ends(&mut self) {
        self.dead_ends.clear();
        self.unanswered.clear();
    }

    /// A radio may come back now for the seeds that had none.
    pub fn forget_unanswered(&mut self) {
        self.unanswered.clear();
    }

    /// Whether autoplay already found nothing to add after `id`.
    pub fn leads_nowhere(&self, id: &TrackId) -> bool {
        self.dead_ends.contains(id) || self.unanswered.contains(id)
    }

    /// Take out every track `drop` names, keeping the cursor on the track
    /// that is playing -- which `drop` must not name.
    fn drop_tracks(&mut self, mut drop: impl FnMut(usize, Source) -> bool) {
        let playing = self.order.get(self.at).copied();
        let gone: Vec<bool> = (self.list.iter().enumerate())
            .map(|(i, entry)| drop(i, entry.source))
            .collect();
        if !gone.iter().any(|g| *g) {
            return;
        }
        let mut new_index = vec![0usize; self.list.len()];
        let mut kept = 0;
        for (i, gone) in gone.iter().enumerate() {
            if !gone {
                new_index[i] = kept;
                kept += 1;
            }
        }
        let mut i = 0;
        self.list.retain(|_| {
            i += 1;
            !gone[i - 1]
        });
        self.order = self
            .order
            .iter()
            .filter(|o| !gone[**o])
            .map(|o| new_index[*o])
            .collect();
        if let Some(p) = playing.filter(|p| !gone[*p]) {
            self.at = self.position_of_track(new_index[p]);
        }
        self.at = self.at.min(self.order.len().saturating_sub(1));
    }

    /// What is still to come, in play order: the track playing left out,
    /// and those already played in when the whole queue repeats.
    pub fn coming(&self) -> impl Iterator<Item = &Track> {
        self.to_come().filter_map(|i| self.track(*i))
    }

    fn track(&self, at: usize) -> Option<&Track> {
        self.list.get(at).map(|entry| &*entry.track)
    }

    fn to_come(&self) -> impl Iterator<Item = &usize> {
        let again = if self.repeat == Repeat::All {
            self.at
        } else {
            0
        };
        let after = self.order.iter().skip(self.at + 1);
        after.chain(self.order.iter().take(again))
    }

    /// Take out of what is still to come every track `ids` names, the
    /// track playing kept, and answer where the list's `row` now is: on
    /// its track, or on the one that took its place. `reset` does not bring
    /// them back.
    pub fn leave_out(&mut self, ids: &std::collections::HashSet<TrackId>, row: usize) -> usize {
        let named = |entry: &Entry| ids.contains(&entry.track.id);
        let row = self.take_out(named, row);
        let here: std::collections::HashSet<u64> = self.list.iter().map(|e| e.uid).collect();
        self.laid
            .retain(|entry| here.contains(&entry.uid) || !named(entry));
        row
    }

    /// The same for every track autoplay found: what leaves with it once
    /// it is turned off.
    pub fn leave_autoplay_out(&mut self, row: usize) -> usize {
        self.take_out(|entry| entry.source == Source::Autoplay, row)
    }

    fn take_out(&mut self, named: impl Fn(&Entry) -> bool, row: usize) -> usize {
        let named = |i: &&usize| self.list.get(**i).is_some_and(&named);
        let gone: std::collections::HashSet<usize> =
            self.to_come().filter(named).copied().collect();
        let above = self
            .order
            .iter()
            .take(row)
            .filter(|i| gone.contains(i))
            .count();
        self.drop_tracks(|i, _| gone.contains(&i));
        (row - above).min(self.order.len().saturating_sub(1))
    }

    /// What `id` was queued from, while it is the track playing and came
    /// with the context: not one queued by hand or by autoplay.
    pub fn context_of(&self, id: &TrackId) -> Option<&Context> {
        let context = self.origin_of(self.playing()?)?;
        (self.current()?.id == *id).then_some(context)
    }

    /// What `entry` was queued from, where it came with the context.
    fn origin_of(&self, entry: &Entry) -> Option<&Context> {
        let origin = self.origin.as_ref();
        origin.filter(|_| entry.source == Source::Context)
    }

    /// The queue around the track playing as a service's player is told of
    /// it: the last few played and those to come which `plays` allows, up
    /// to the first one the service does not have.
    pub fn shared(&self, plays: impl Fn(&Track) -> bool) -> Shared {
        let entries = |order: &[usize]| -> Vec<&Entry> {
            order.iter().filter_map(|i| self.list.get(*i)).collect()
        };
        let (before, ahead) = self.order.split_at(self.at.min(self.order.len()));
        // One not allowed is no track to go back to either.
        let mut previous = entries(before);
        previous.retain(|entry| plays(&entry.track));
        let recent = previous.len().saturating_sub(connect::RECENT_QUEUE_LIMIT);
        let previous = previous.split_off(recent);
        let upcoming = entries(ahead.get(1..).unwrap_or_default());
        let playing = self.playing();
        let in_order = playing.filter(|_| self.follows_origin());
        Shared {
            queue: connect::QueueWindow {
                previous: previous.into_iter().filter_map(Entry::shared).collect(),
                current_uid: playing.map(|entry| entry.uid.to_string()),
                upcoming: (upcoming.into_iter())
                    .filter(|entry| plays(&entry.track))
                    .map_while(Entry::shared)
                    .take(connect::UPCOMING_QUEUE_LIMIT)
                    .collect(),
            },
            within: (in_order.and_then(|e| self.origin_of(e)))
                .and_then(Context::collection)
                .cloned(),
            repeat: self.repeat.into(),
        }
    }

    /// Whether the context still plays as its album or playlist does: all
    /// of it, in its order. A player told it plays inside one goes on to
    /// the songs of it the queue leaves out.
    fn follows_origin(&self) -> bool {
        // A song smart shuffle mixed in, still playing with shuffle off,
        // is none of the album's or playlist's.
        let listed = |e: &&Entry| e.source == Source::Context && !e.recommended;
        let context: Vec<u64> = self.list.iter().filter(listed).map(|e| e.uid).collect();
        // What has played may be out of it, as shuffle left it.
        let to_come = self.order.iter().skip(self.at).map(|i| &self.list[*i]);
        let to_come: Vec<u64> = to_come.filter(listed).map(|e| e.uid).collect();
        let goes_on = !to_come.is_empty() && self.whole.ends_with(&to_come);
        let all = context.len() == self.whole.len();
        !self.shuffled && (context == self.whole || (all && goes_on))
    }

    /// Where the track `id` is among what is to come, in play order.
    pub fn row_ahead(&self, id: &str) -> Option<usize> {
        let ahead = self.order.iter().enumerate().skip(self.at + 1);
        let mut ahead = ahead.filter_map(|(row, i)| Some((row, self.track(*i)?)));
        ahead.find_map(|(row, track)| (track.id.as_str() == id).then_some(row))
    }

    /// Where the track told of as `uid` is in play order.
    pub fn row_of(&self, uid: &str) -> Option<usize> {
        let named = |i: &usize| self.list.get(*i).is_some_and(|e| e.uid.to_string() == uid);
        self.order.iter().position(named)
    }

    /// What the track at `row` of play order is told of as: `row_of` finds
    /// it by that once the rows have moved.
    pub fn uid_at(&self, row: usize) -> Option<String> {
        let entry = self.list.get(*self.order.get(row)?)?;
        Some(entry.uid.to_string())
    }

    /// What is to come, put in the order another app gave it: `wanted`, in
    /// place of what it was `told` of. What it was not told of, as a track
    /// not allowed here, stays after that.
    pub fn rearrange(&mut self, told: &connect::QueueWindow, wanted: Vec<Wanted>) {
        let next = (self.at + 1).min(self.order.len());
        let ahead = self.order.split_off(next);
        let uid = |list: &[Entry], i: usize| list[i].uid.to_string();
        let (mut known, untold): (Vec<usize>, Vec<usize>) = ahead
            .into_iter()
            .partition(|i| told.upcoming.iter().any(|t| t.uid == uid(&self.list, *i)));
        for track in wanted {
            let at = match track {
                Wanted::Here(named) => {
                    let at = known.iter().position(|i| uid(&self.list, *i) == named);
                    at.map(|at| known.remove(at))
                }
                Wanted::Added(track) => {
                    self.list.push(Entry::new(*track, Source::User));
                    Some(self.list.len() - 1)
                }
            };
            self.order.extend(at);
        }
        self.order.extend(untold);
        self.drop_tracks(|i, _| known.contains(&i));
        // Out of shuffle, the list is in the order it plays in.
        self.home.clear();
        if !self.shuffled {
            self.list = self.order.iter().map(|i| self.list[*i].clone()).collect();
            self.order = (0..self.list.len()).collect();
        }
    }

    fn playing(&self) -> Option<&Entry> {
        self.list.get(*self.order.get(self.at)?)
    }

    fn playing_mut(&mut self) -> Option<&mut Entry> {
        self.list.get_mut(*self.order.get(self.at)?)
    }

    /// What has been played, newest first: here, then what the service
    /// lists of the account's plays on any device, as Sonora's history
    /// puts them.
    pub fn history(&self) -> impl Iterator<Item = &Track> {
        self.history.iter().chain(&self.elsewhere)
    }

    /// What this app played, newest first: what it keeps between runs. The
    /// service's list is read again at each sign-in.
    pub fn played_here(&self) -> impl Iterator<Item = &Track> {
        self.history.iter()
    }

    /// Take up what the service says the account played, newest first, in
    /// place of what it said last. A song played here is listed there
    /// already, and one the service lists twice is listed once.
    pub fn heard_elsewhere(&mut self, plays: Vec<Track>) {
        self.elsewhere.clear();
        self.heard_before(plays);
    }

    /// Take up an older page of what the service says the account played,
    /// after what is held of it. A song left out as played here is not put
    /// back when its row here goes, the oldest of a full history: the next
    /// reading of the list has it again.
    pub fn heard_before(&mut self, plays: Vec<Track>) {
        for play in plays {
            let listed = self.history().any(|known| same_song(known, &play));
            if !listed {
                self.elsewhere.push(play);
            }
        }
    }

    /// Remember a track as played.
    ///
    /// Called as each one starts rather than as it ends: a track skipped
    /// half way through is still one the user heard and may want to name.
    /// The same track twice in a row is recorded once -- repeat-one would
    /// otherwise fill the history with a single title -- and a row saved
    /// with no service takes the one it plays on now. Its cover goes to
    /// every row of the track that has none, by its title too: a row with no
    /// service may be another's track of that number. Its play count stays
    /// behind: it was one short as soon as the track played. So does who
    /// added it to the playlist it played from: the history is of none.
    ///
    /// Gives nothing where it took no row, else how the rows of the history
    /// moved for it.
    pub fn remember(&mut self, track: &Track) -> Option<Moved> {
        // The queue is on it, unless it was started from no list.
        let on = self.playing_mut();
        if let Some(entry) = on.filter(|entry| entry.track.id == track.id) {
            entry.heard = true;
            entry.passed_over = false;
            self.started = Some(entry.uid);
        }
        let again = |last: &Track| {
            last.id == track.id && (last.service.is_none() || last.service == track.service)
        };
        for row in &mut self.history {
            if row.cover.is_none() && row.title == track.title && again(row) {
                row.cover.clone_from(&track.cover);
                row.unsigned_cover.clone_from(&track.unsigned_cover);
                row.private_art = track.private_art;
            }
        }
        if let Some(last) = self.history.front_mut().filter(|last| again(last)) {
            last.service.clone_from(&track.service);
            return None;
        }
        let played = Track {
            plays: None,
            added_by: None,
            ..track.clone()
        };
        let left = (self.elsewhere.iter()).position(|row| same_song(row, &played));
        if let Some(at) = left {
            self.elsewhere.remove(at);
        }
        let here = self.history.len();
        self.history.push_front(played);
        self.history.truncate(HISTORY);
        Some(Moved {
            here,
            full: here == HISTORY,
            left,
        })
    }

    /// Every track queued or played, here or as the service lists it, each
    /// copy of it.
    pub fn copies(&mut self) -> impl Iterator<Item = &mut Track> {
        let queued = self.list.iter_mut().chain(&mut self.laid);
        let queued = queued.map(|entry| &mut *entry.track);
        queued.chain(&mut self.history).chain(&mut self.elsewhere)
    }

    /// `fresh` in place of every copy queued or played, as its file reads
    /// after its tags were written.
    pub fn retag(&mut self, fresh: &Track) {
        self.copies()
            .filter(|t| t.id == fresh.id)
            .for_each(|t| t.retag(fresh));
    }

    /// Every play of `id` forgotten, and its place in the album: a track
    /// whose file is gone has nothing to come back to.
    pub fn forget(&mut self, id: &TrackId) {
        self.laid.retain(|entry| entry.track.id != *id);
        self.history.retain(|t| t.id != *id);
        self.elsewhere.retain(|t| t.id != *id);
    }

    /// Take up what a previous run played, newest first, behind anything
    /// this one already has. Capped as the live history is.
    pub fn restore_history(&mut self, played: impl IntoIterator<Item = Track>) {
        self.history.extend(played);
        self.history.truncate(HISTORY);
    }

    /// Writes the queue of the sign-in `of` to its own file beside `path`,
    /// the track it is on `position` along. An empty one leaves no file, so
    /// the one emptied does not come back. What signs in to the servers its
    /// covers are on goes to `keys` and not to the file.
    pub fn save(&self, path: &Path, of: &str, position: std::time::Duration, keys: &CoverKeys) {
        let path = &file_of(path, of);
        if self.list.is_empty() {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    tracing::warn!("could not remove {}: {e}", path.display());
                }
                _ => {}
            }
            return;
        }
        let places = self.list.iter().map(|entry| entry.uid).zip(0..);
        let places: std::collections::HashMap<u64, usize> = places.collect();
        // One of them taken out, those left are not all of it: the next start
        // could not tell.
        let all = self.whole.iter().all(|uid| places.contains_key(uid));
        let whole = self.whole.iter().copied().filter(|_| all);
        let whole: std::collections::HashSet<u64> = whole.collect();
        let list = self.list.iter().map(|entry| SavedEntry {
            kept: Kept::new(&entry.track, keys, false),
            source: entry.source,
            heard: entry.heard,
            recommended: entry.recommended,
            passed_over: entry.passed_over,
            whole: whole.contains(&entry.uid),
        });
        let playing = self.playing().map(|entry| entry.uid);
        let saved = Saved {
            of: of.to_owned(),
            position,
            list: list.collect(),
            at: self.at,
            order: self.order.clone(),
            shuffled: self.shuffled,
            smart: self.smart,
            repeat: self.repeat,
            origin: self.origin.clone(),
            started: playing.is_some() && playing == self.started,
            laid: (self.laid.iter())
                .filter_map(|entry| places.get(&entry.uid).copied())
                .collect(),
        };
        history::save(path, &saved);
    }

    /// Takes up the queue the sign-in `of` was left with, kept beside `path`,
    /// with its shuffle and repeat, and says how far along its track it was.
    pub fn restore(
        &mut self,
        path: &Path,
        of: &str,
        keys: &CoverKeys,
    ) -> Option<std::time::Duration> {
        let path = &file_of(path, of);
        let saved: Saved<Track> = history::load(path)?;
        if plain(&saved.of) != plain(of) || !saved.holds_together() {
            tracing::warn!("ignoring the queue {} holds", path.display());
            return None;
        }
        self.whole.clear();
        self.home.clear();
        self.list.clear();
        for kept in saved.list {
            let entry = Entry {
                heard: kept.heard,
                recommended: kept.recommended,
                passed_over: kept.passed_over,
                ..Entry::new(kept.kept.taken_up(keys), kept.source)
            };
            if kept.whole {
                self.whole.push(entry.uid);
            }
            self.list.push(entry);
        }
        let laid = saved.laid.iter().filter_map(|i| self.list.get(*i));
        self.laid = laid.cloned().collect();
        // `list` has the order it was left in, which may not be the album's.
        let places = self.laid.iter().map(|entry| entry.uid).zip(0..);
        let places: std::collections::HashMap<u64, usize> = places.collect();
        self.whole.sort_by_key(|uid| places.get(uid));
        (self.at, self.order) = (saved.at, saved.order);
        (self.shuffled, self.smart) = (saved.shuffled, saved.smart);
        (self.repeat, self.origin) = (saved.repeat, saved.origin);
        let playing = self.playing().map(|entry| entry.uid);
        self.started = playing.filter(|_| saved.started);
        self.forget_dead_ends();
        self.forget_recommendations();
        Some(saved.position)
    }

    /// What outlives the service its tracks came from: shuffle and repeat,
    /// which are the player's, and the history.
    pub fn emptied(self) -> Self {
        Self {
            shuffled: self.shuffled,
            smart: self.smart,
            repeat: self.repeat,
            history: self.history,
            ..Self::default()
        }
    }

    /// Move the cursor to a position in play order and return what is
    /// there. What the queue view's enter does.
    pub fn jump_to(&mut self, at: usize) -> Option<&Track> {
        if at >= self.order.len() {
            return None;
        }
        self.at = at;
        self.moved_on(false);
        self.current()
    }

    /// The queue as a Sonora Session plays it: `now`, when it moves to
    /// another song, which is the `n`th of what is to come or one it starts,
    /// and then `upcoming`, each with whether it was queued by hand. The
    /// session shares only the next stretch of a list: the rest of the list
    /// here past the last of it plays on after it, but none of it after a
    /// song started with no list behind. What autoplay added is not shared,
    /// so it does not count in `n`, and it stays last until the session
    /// plays another list. A file or a station of this network is not
    /// shared either, and stays behind the session's songs. A session plays
    /// the order it shares, so the shuffle is dropped. A stretch with songs
    /// the list here lacks is of another list, and nothing says where that
    /// one is from.
    pub fn follow(&mut self, now: Option<(Track, Option<usize>)>, upcoming: Vec<(Track, bool)>) {
        self.set_smart(false);
        let known = self.list.iter().filter(|e| e.source != Source::User);
        let known: std::collections::HashMap<_, _> =
            known.map(|e| (&e.track.id, e.source)).collect();
        let from = |track: &Track| known.get(&track.id).copied();
        // What each song it shares of a list was queued from here, if it was.
        let listed = upcoming.iter().filter(|(_, queued)| !queued);
        let mut sources: Vec<_> = listed.map(|(track, _)| from(track)).collect();
        // The song it starts, where no list follows: as many queued by hand
        // as are ever shared may hide one. The host's radio comes so, a song
        // at a time, so one this queue has counts as of the radio here.
        let ends = sources.is_empty() && upcoming.len() < UPCOMING;
        let alone = now.iter().find(|(_, ahead)| ahead.is_none() && ends);
        let alone = alone.map(|(track, _)| from(track).map(|_| Source::Autoplay));
        sources.extend(alone);
        let elsewhere = |source: &Option<Source>| *source != Some(Source::Context);
        if sources.iter().any(elsewhere) {
            self.origin = None;
            self.laid.clear();
        }
        let mut list: Vec<Option<Entry>> = self.list.drain(..).map(Some).collect();
        let played = match self.order.is_empty() {
            true => 0,
            false => self.at + 1,
        };
        let (before, after) = self.order.split_at(played.min(self.order.len()));
        let mut behind: Vec<Entry> = before.iter().filter_map(|i| list[*i].take()).collect();
        let coming = after.iter().filter_map(|i| list[*i].take());
        let (mut found, coming): (Vec<Entry>, Vec<Entry>) =
            coming.partition(|entry| entry.source == Source::Autoplay);
        // What the session is never told of is none of what it counts or
        // names, and not its to drop.
        let (kept, mut coming): (Vec<Entry>, Vec<Entry>) =
            (coming.into_iter()).partition(|entry| unshared(&entry.track));
        // Another list drops the radio that was to follow the one here, as
        // one started here does, even where a song of that radio opens it.
        let first = sources.iter().find(|s| **s != Some(Source::Autoplay));
        if first == Some(&None) {
            found.clear();
        }
        match now {
            Some((_, Some(n))) if n < coming.len() => {
                behind.extend(passed_over(&mut coming, n, &upcoming));
            }
            Some((track, _)) => {
                // What follows it may be songs of the list played before,
                // queued anew: it is no longer the list started here.
                self.laid.clear();
                // Here once, where autoplay found it as well.
                take_named(&mut found, &mut 0, &track.id);
                // The host's radio comes alone, and nobody queued it by hand.
                let source = alone.map_or(Source::User, |_| Source::Context);
                behind.push(Entry::new(track, source));
            }
            None => {}
        }
        let found = kept.into_iter().chain(found).collect();
        let coming = as_shared(coming, found, upcoming, alone.is_some());
        self.at = behind.len().saturating_sub(1);
        self.list = behind.into_iter().chain(coming).collect();
        self.order = (0..self.list.len()).collect();
        self.shuffled = false;
        self.home.clear();
    }

    /// How many tracks are still to play after this one.
    ///
    /// What autoplay watches: waiting for the queue to empty means the
    /// fetch starts at the silence, and the user hears the gap. The web
    /// client fills its "up next" while the current track is still going.
    pub fn remaining(&self) -> usize {
        self.order.len().saturating_sub(self.at + 1)
    }

    /// Take a track out of the queue, by its place in play order.
    ///
    /// Returns whether the track that was playing is now gone, which is the
    /// one thing the caller cannot work out afterwards.
    pub fn remove(&mut self, at: usize) -> bool {
        self.take(at).is_some_and(|taken| taken.was_playing())
    }

    /// Take a track out of the queue, by its place in play order, and say
    /// what it was and where it sat, for `put_back`.
    ///
    /// Removing what is playing is the caller's business rather than
    /// forbidden here: the queue says what is left and moves the cursor to
    /// whatever now sits in that place, and the shell decides whether that
    /// means starting it or stopping.
    pub fn take(&mut self, at: usize) -> Option<Taken> {
        let track = *self.order.get(at)?;
        let was = match at.cmp(&self.at) {
            std::cmp::Ordering::Less => Was::Played,
            std::cmp::Ordering::Equal => Was::Playing,
            std::cmp::Ordering::Greater => Was::Coming,
        };
        let taken = Taken {
            entry: self.list.remove(track),
            index: track,
            place: at,
            was,
        };
        // `order` holds indices into `list`, so everything past the hole
        // shifts down with it.
        self.order.remove(at);
        for i in self.order.iter_mut() {
            if *i > track {
                *i -= 1;
            }
        }
        // A track taken from behind the cursor shifts everything after it
        // down, the cursor included, or it would land one place further on
        // and play something nobody chose. One from ahead leaves it where
        // it is, and one at the cursor gives its place to whatever
        // followed -- except at the end, where it steps back onto the last,
        // done with if it was heard.
        if at < self.at {
            self.at -= 1;
        }
        let row = self.at;
        self.at = row.min(self.order.len().saturating_sub(1));
        if self.at < row {
            let heard = self.playing().filter(|entry| entry.heard);
            self.started = heard.map(|entry| entry.uid);
        }
        Some(taken)
    }

    /// What `take` took out, back where it sat, the last taken first, as
    /// Sonora's Undo puts them back: a track that was still to come goes
    /// back among what is to come, and one played among what was played,
    /// however far playback moved meanwhile. A place past the end of the
    /// queue as it is now is its end.
    pub fn put_back(&mut self, taken: Vec<Taken>) {
        // A song smart shuffle mixed in has nowhere to go back to once it
        // mixes no more.
        let mixes = self.mixes();
        let kept = |taken: &Taken| mixes || !taken.entry.mixed_in();
        for taken in taken.into_iter().rev().filter(kept) {
            let place = match taken.was {
                Was::Played => taken.place.min(self.at),
                // Where it was, among what is to come once playback went
                // back, as repeat takes it to the first track, and among
                // what was played once it went on.
                Was::Playing => taken.place,
                Was::Coming => taken.place.max(self.at + 1),
            };
            let place = place.min(self.order.len());
            // In play order, `order` is every index in turn, and keeps so.
            let index = match self.shuffled {
                true => taken.index.min(self.list.len()),
                false => place,
            };
            let behind = !self.order.is_empty() && place <= self.at;
            self.list.insert(index, taken.entry);
            self.order
                .iter_mut()
                .filter(|i| **i >= index)
                .for_each(|i| *i += 1);
            self.order.insert(place, index);
            if behind {
                self.at += 1;
            }
        }
    }

    /// The rows `rows` of the queue's list moved together to `gap`, the
    /// gap before the row at that index as the list stood, in the order
    /// they had. Says the row the first of them lands at, or nothing where
    /// none moves. Only what is still to come moves, and stays among what
    /// is to come.
    ///
    /// The rules are Sonora's. A run that lands in the stretch asked for
    /// by hand, or right after it, joins it, and one moved out of it is
    /// the album's again. A run holding a track that was asked for stops
    /// where autoplay's begin, which a new album drops; an autoplay moved
    /// ahead of one that was asked for is kept as the album's own.
    pub fn move_rows(&mut self, rows: &[usize], gap: usize) -> Option<usize> {
        let first = self.at + 1;
        let to_come = first..self.order.len();
        let mut rows = rows.to_vec();
        rows.retain(|row| to_come.contains(row));
        rows.sort_unstable();
        rows.dedup();
        let gap = match rows.iter().any(|row| asked_for_at(self, *row)) {
            true => gap.min(self.end_of_asked_for()),
            false => gap,
        };
        let landed = music::order::move_items(&mut self.order, &rows, gap.max(first))?;
        self.count_as_moved(landed..landed + rows.len());
        // The listener's order from here on.
        self.home.clear();
        if !self.shuffled {
            self.lay_out_as_played();
        }
        Some(landed)
    }

    /// Where the rows of `run`, just moved there, count as from. Asked
    /// for by hand, all of them, where the run landed among those that
    /// were, right after the last of them, or with none at the top of
    /// what is to come: the rows around the gap decide, the run is not
    /// part of the stretch it joins.
    fn count_as_moved(&mut self, run: std::ops::Range<usize>) {
        let first = self.at + 1;
        let others = (first..self.order.len()).filter(|row| !run.contains(row));
        let by_hand = |(_, row): &(usize, usize)| self.source_at(*row) == Some(Source::User);
        let mut by_hand = others.enumerate().filter(by_hand).map(|(place, _)| place);
        let stretch = by_hand
            .next()
            .map(|from| (from, by_hand.last().unwrap_or(from)));
        let place = run.start - first;
        let joins = match stretch {
            Some((from, to)) => (from..=to + 1).contains(&place),
            None => place == 0,
        };
        for row in run {
            let followed = (row + 1..self.order.len()).any(|later| asked_for_at(self, later));
            let Some(entry) = self.order.get(row).and_then(|i| self.list.get_mut(*i)) else {
                continue;
            };
            entry.source = match (joins, entry.source) {
                (true, _) => Source::User,
                (false, Source::User) => Source::Context,
                (false, Source::Autoplay) if followed => Source::Context,
                (false, kept) => kept,
            };
        }
    }

    /// Where the track at `row` of the list came from.
    fn source_at(&self, row: usize) -> Option<Source> {
        self.list
            .get(*self.order.get(row)?)
            .map(|entry| entry.source)
    }

    /// The tracks put in the order they play in, which `order` then counts
    /// through: shuffle off, the list is its own order, and a track put in
    /// by hand goes by its place in it.
    fn lay_out_as_played(&mut self) {
        let mut list: Vec<Option<Entry>> = self.list.drain(..).map(Some).collect();
        let played = |i: &usize| list.get_mut(*i)?.take();
        self.list = self.order.iter().filter_map(played).collect();
        self.order = (0..self.list.len()).collect();
    }

    /// Every queued track's id, in play order.
    pub fn ids(&self) -> Vec<TrackId> {
        let entries = self.entries().into_iter();
        entries.map(|(track, _)| track.id.clone()).collect()
    }

    /// What each queued track is, in play order. For the queue view.
    pub fn entries(&self) -> Vec<(&Track, Source)> {
        self.order
            .iter()
            .filter_map(|i| self.list.get(*i))
            .map(|entry| (&*entry.track, entry.source))
            .collect()
    }

    /// How far into the queue the player is, in play order.
    pub fn position(&self) -> usize {
        self.at
    }

    /// Where a track index sits in the current order.
    fn position_of_track(&self, track: usize) -> usize {
        self.order.iter().position(|i| *i == track).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn shuffled(&self) -> bool {
        self.shuffled
    }

    /// The track playing now.
    pub fn current(&self) -> Option<&Track> {
        self.playing().map(|entry| &*entry.track)
    }

    /// Step forward, honouring repeat. `None` means the queue is finished.
    ///
    /// Named for the button rather than for iteration: it borrows `self`
    /// mutably and returns a reference, which no `Iterator` does.
    ///
    /// `Repeat::One` is deliberately not applied here: it belongs to a track
    /// ending on its own, not to someone pressing next — pressing next on a
    /// repeating track should still move.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&Track> {
        let after = self.after()?;
        let again = after <= self.at;
        self.at = after;
        self.moved_on(again);
        self.current()
    }

    /// Step back. Stops at the first track rather than wrapping, unless the
    /// whole queue repeats.
    pub fn previous(&mut self) -> Option<&Track> {
        self.at = self.before()?;
        self.moved_on(false);
        self.current()
    }

    /// Whether `next` would move, for the desktop to offer it or not.
    pub fn has_next(&self) -> bool {
        self.after().is_some()
    }

    /// Whether `previous` would move.
    pub fn has_previous(&self) -> bool {
        self.before().is_some()
    }

    /// Where `next` goes: the track after this one, or the first when the
    /// whole queue repeats.
    fn after(&self) -> Option<usize> {
        if self.list.is_empty() {
            None
        } else if self.at + 1 < self.order.len() {
            Some(self.at + 1)
        } else {
            (self.repeat == Repeat::All).then_some(0)
        }
    }

    /// Where `previous` goes: the track before this one, or the last when
    /// the whole queue repeats.
    fn before(&self) -> Option<usize> {
        if self.list.is_empty() {
            None
        } else if self.at > 0 {
            Some(self.at - 1)
        } else {
            (self.repeat == Repeat::All).then_some(self.order.len().saturating_sub(1))
        }
    }

    /// What follows the track that just ended on its own.
    ///
    /// Unlike `next`, this honours `Repeat::One`, which is the difference
    /// between the mode and the button.
    pub fn advance(&mut self) -> Option<&Track> {
        if self.repeat == Repeat::One {
            return self.current();
        }
        self.next()
    }

    /// What `advance` will answer, without moving: the track to fetch
    /// ahead so it starts at once when this one ends.
    pub fn upcoming(&self) -> Option<&Track> {
        if self.list.is_empty() {
            return None;
        }
        let at = match self.repeat {
            Repeat::One => self.at,
            _ if self.at + 1 < self.order.len() => self.at + 1,
            Repeat::All if self.shuffled => 0,
            Repeat::All => self.first_again(),
            Repeat::Off => return None,
        };
        self.track(*self.order.get(at)?)
    }

    /// Turn shuffle on or off, as Sonora does: the track playing stays, what
    /// was played stays behind it, and only what is to come changes order.
    ///
    /// Reordering a view rather than the list itself: turning shuffle off
    /// has to restore the order it was queued in, which shuffling in place
    /// would have thrown away.
    pub fn set_shuffled(&mut self, on: bool, rng: &mut impl FnMut(usize) -> usize) {
        if on == self.shuffled {
            return;
        }
        if on {
            self.mix(|entry| entry.passed_over, rng);
        } else {
            self.set_smart(false);
            self.unmix();
        }
    }

    /// What is to come shuffled, with the tracks before the one playing that
    /// `again` names.
    fn mix(&mut self, again: impl Fn(&Entry) -> bool, rng: &mut impl FnMut(usize) -> usize) {
        let next = self.first_to_come();
        let mut ahead = self.order.split_off(next);
        let playing = self.order.pop();
        let named = |i: &mut usize| again(&self.list[*i]);
        ahead.extend(self.order.extract_if(.., named));
        shuffle(&mut ahead, rng);
        // What autoplay found stays behind everything else.
        ahead.sort_by_key(|i| self.list[*i].source == Source::Autoplay);
        self.at = self.order.len();
        self.order.extend(playing);
        self.order.append(&mut ahead);
        self.shuffled = true;
    }

    /// What is to come back in the order it was queued in, without what
    /// played meanwhile. The list goes on after the last of its tracks that
    /// played: those before it that did not are passed over, until shuffle
    /// mixes them in again.
    fn unmix(&mut self) {
        let mut ahead = self.order.split_off(self.first_to_come());
        ahead.sort_unstable();
        let listed = |i: &usize| self.list[*i].source == Source::Context;
        // Not one jumped over, which takes nothing with it.
        let played = |(row, i): &(usize, &usize)| {
            let entry = &self.list[**i];
            listed(i) && !entry.recommended && (entry.heard || *row == self.at)
        };
        let reached = self.order.iter().enumerate().rfind(played);
        let reached = reached.map(|(_, i)| *i);
        let passed = |i: &mut usize| listed(i) && Some(*i) < reached;
        let passed: Vec<usize> = ahead.extract_if(.., passed).collect();
        for i in &passed {
            self.list[*i].passed_over = true;
        }
        self.at += passed.len();
        self.order.splice(..0, passed);
        self.order.append(&mut ahead);
        self.shuffled = false;
        if !self.order.is_sorted() && self.home.is_empty() {
            self.home = self.list.iter().map(|entry| entry.uid).collect();
        }
        self.lay_out_as_played();
    }

    /// What is still to come, by its uids.
    fn ahead(&self) -> std::collections::HashSet<u64> {
        let rows = self.first_to_come()..self.order.len();
        rows.filter_map(|row| Some(self.entry_at(row)?.uid))
            .collect()
    }

    /// The track playing, where it does not play in its turn as one of the
    /// album or the playlist the queue was started from: queued by hand,
    /// found since, or moved up ahead of others of it. In its own place, it
    /// would leave behind it those that have yet to play. Shuffled, every
    /// turn is as good.
    fn playing_aside(&self) -> Option<u64> {
        let playing = self.playing()?;
        let place = self.laid.iter().position(|e| e.uid == playing.uid);
        let place = place.filter(|_| playing.source == Source::Context);
        let ahead = self.ahead();
        let waits = |entry: &Entry| ahead.contains(&entry.uid);
        let in_turn = |at: usize| self.shuffled || !self.laid[..at].iter().any(waits);
        (!place.is_some_and(in_turn)).then_some(playing.uid)
    }

    /// Whether what plays is anything but the album or the playlist it was
    /// started from, in its own order: what `reset` undoes.
    pub fn reordered(&self) -> bool {
        let aside = self.playing_aside();
        let uids = |entry: &Entry| Some(entry.uid).filter(|uid| Some(*uid) != aside);
        let now = (0..self.order.len()).filter_map(|row| self.entry_at(row).and_then(uids));
        let laid = self.laid.iter().filter_map(uids);
        !self.laid.is_empty() && self.playing().is_some() && !now.eq(laid)
    }

    /// The album or the playlist as it was started, as Sonora's Reset puts
    /// it back: in its own order, with what was taken out of it, and without
    /// what was queued by hand or found since. The track playing plays on;
    /// one that plays aside from the list stands after the last of it that
    /// played, and before any still to come, for none of it to be skipped.
    /// Shuffle stays, and mixes the list anew. Says whether there was
    /// anything to put back.
    pub fn reset(&mut self, rng: &mut impl FnMut(usize) -> usize) -> bool {
        if !self.reordered() {
            return false;
        }
        let (aside, ahead) = (self.playing_aside(), self.ahead());
        let playing = self.playing().map(|entry| entry.uid);
        // One moved up before its turn is not how far the list had played.
        let own = |entry: &&Entry| entry.source == Source::Context;
        let played = (0..self.at).filter_map(|row| self.entry_at(row).filter(own));
        let played: std::collections::HashSet<u64> = played.map(|entry| entry.uid).collect();
        let here = self.list.drain(..).map(|entry| (entry.uid, entry));
        let mut here: std::collections::HashMap<u64, Entry> = here.collect();
        let laid = self.laid.iter().filter(|entry| Some(entry.uid) != aside);
        self.list = laid
            .map(|entry| Entry {
                source: Source::Context,
                passed_over: false,
                ..here.remove(&entry.uid).unwrap_or_else(|| entry.clone())
            })
            .collect();
        let at = self.list.iter().position(|e| Some(e.uid) == playing);
        self.at = at.unwrap_or_else(|| {
            let last = self.list.iter().rposition(|e| played.contains(&e.uid));
            let after = last.map_or(0, |at| at + 1);
            // Moved or shuffled, the list may have played past some of it.
            let next = self.list.iter().position(|e| ahead.contains(&e.uid));
            next.map_or(after, |next| next.min(after))
        });
        let aside = aside.and_then(|uid| here.remove(&uid));
        self.list.splice(self.at..self.at, aside);
        self.order = (0..self.list.len()).collect();
        self.home.clear();
        // What autoplay found left with the rest: it may ask again.
        self.forget_dead_ends();
        self.forget_recommendations();
        if std::mem::take(&mut self.shuffled) {
            self.mix(|_| true, rng);
        }
        true
    }
}

/// How the rows of the history moved for a track remembered at their top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    /// How many rows this app's plays took before it.
    here: usize,
    /// Whether those were as many as are kept: the last then went out, and
    /// the service's rows stayed where they were.
    full: bool,
    /// The row the track left in the service's list, from its first.
    left: Option<usize>,
}

impl Moved {
    /// Where the song of the row `at` is now: a step down, or not, and at
    /// the top for the one remembered. The row that went out has none: the
    /// one that took its place stands for it.
    pub fn row(self, at: usize) -> usize {
        let Some(listed) = at.checked_sub(self.here) else {
            return at + 1;
        };
        let down = at + usize::from(!self.full);
        match self.left.map(|left| listed.cmp(&left)) {
            Some(std::cmp::Ordering::Equal) => 0,
            Some(std::cmp::Ordering::Greater) => down - 1,
            _ => down,
        }
    }
}

/// Whether two rows of the history are one song: the same id on the same
/// service. A row with no service named may be any service's song of that
/// number, and is the same one only under the same title.
fn same_song(known: &Track, other: &Track) -> bool {
    let anywhere = known.service.is_none() || other.service.is_none();
    let same = known.service == other.service || (anywhere && known.title == other.title);
    known.id == other.id && same
}

/// Whether a Sonora Session is never told of `track`, and so never names
/// it.
fn unshared(track: &Track) -> bool {
    crate::listening::private(&music::TrackId::from(track.id.as_str()))
}

/// Whether the track at `row` of the queue's list was asked for, by hand
/// or with its album, rather than found by autoplay.
fn asked_for_at(queue: &Queue, row: usize) -> bool {
    queue.source_at(row) != Some(Source::Autoplay)
}

/// `tracks`, each queued from `source`.
fn queued(tracks: Vec<Track>, source: Source) -> Vec<Entry> {
    let entry = |track| Entry::new(track, source);
    tracks.into_iter().map(entry).collect()
}

/// What a session leaves behind as it moves on to the `n`th of `coming`:
/// those before it, then that one. One queued by hand may be `upcoming`
/// still, as Sonora keeps it when a track of the list is picked.
fn passed_over(coming: &mut Vec<Entry>, n: usize, upcoming: &[(Track, bool)]) -> Vec<Entry> {
    let now = coming.remove(n);
    let still = |entry: &Entry| {
        let named = |(track, queued): &(Track, bool)| *queued && track.id == entry.track.id;
        entry.source == Source::User && upcoming.iter().any(named)
    };
    let passed = coming.extract_if(..n, |entry| !still(entry));
    passed.chain([now]).collect()
}

/// What is to come once a session shares `upcoming`: those tracks, then the
/// ones of `coming` past the last it shares of the list, and last what
/// autoplay `found`. None of the list here is left where `coming` lacks that
/// last one, which is of another list, nor behind a song started `alone`.
/// What was queued by hand is the session's to share. A track that was to
/// come already, one autoplay found included, stays the entry it was, for
/// the queue's cursor to find it in its new row.
fn as_shared(
    coming: Vec<Entry>,
    mut found: Vec<Entry>,
    upcoming: Vec<(Track, bool)>,
    alone: bool,
) -> Vec<Entry> {
    let (mut by_hand, mut listed): (Vec<Entry>, Vec<Entry>) =
        (coming.into_iter()).partition(|entry| entry.source == Source::User);
    let (mut kept, mut past, mut beyond) = (Vec::new(), 0, 0);
    for (track, queued) in &upcoming {
        let (source, among, at) = match queued {
            true => (Source::User, &mut by_hand, &mut past),
            false => (Source::Context, &mut listed, &mut beyond),
        };
        kept.push((source, take_named(among, at, &track.id)));
    }
    let mut tail = listed.split_off(beyond);
    // The others were taken out, or moved in among those queued by hand or
    // out of them.
    let mut others = by_hand;
    others.append(&mut listed);
    let (mut shared, mut another) = (Vec::new(), alone);
    for ((track, _), (source, kept)) in upcoming.into_iter().zip(kept) {
        let known = kept.or_else(|| take_named(&mut others, &mut 0, &track.id));
        if source != Source::User {
            another = known.is_none();
        }
        let known = known.or_else(|| take_named(&mut found, &mut 0, &track.id));
        shared.push(match known {
            Some(entry) => Entry { source, ..entry },
            None => Entry::new(track, source),
        });
    }
    if !another {
        shared.append(&mut tail);
    }
    shared.append(&mut found);
    shared
}

/// The track `id` out of `entries`: the one at `past`, where the last one
/// taken out was, or else the first, as of two copies the first may be the
/// one that went. `past` is then where it was.
fn take_named(entries: &mut Vec<Entry>, past: &mut usize, id: &TrackId) -> Option<Entry> {
    let named = |entry: &Entry| entry.track.id == *id;
    if !entries.get(*past).is_some_and(named) {
        *past = entries.iter().position(named)?;
    }
    Some(entries.remove(*past))
}

/// `items` in a random order: Fisher-Yates, with the caller's source of
/// randomness so the shuffle can be made deterministic in a test.
fn shuffle<T>(items: &mut [T], rng: &mut impl FnMut(usize) -> usize) {
    for i in (1..items.len()).rev() {
        items.swap(i, rng(i + 1));
    }
}

/// A shuffle source that needs no dependency.
///
/// A xorshift seeded from the clock. Nothing here needs cryptographic
/// randomness or an even distribution to three decimal places — it needs a
/// different order each time the button is pressed, which this gives without
/// pulling in a crate for it.
pub fn clock_rng() -> impl FnMut(usize) -> usize {
    let mut state = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0x2545_F491_4F6C_DD1D, |d| d.as_nanos() as u64)
        | 1;
    move |bound| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        if bound == 0 {
            0
        } else {
            (state % bound as u64) as usize
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_and_previous_are_offered_where_they_would_move() {
        let track = |n: u64| Track {
            id: TrackId::from(n),
            ..Track::sample(&format!("T{n}"), "A", Duration::from_secs(1))
        };
        let mut q = Queue::new(vec![track(1), track(2), track(3)], 0);
        assert!(q.has_next() && !q.has_previous(), "the first track");
        q.next();
        assert!(q.has_next() && q.has_previous(), "the middle one");
        q.next();
        assert!(!q.has_next() && q.has_previous(), "the last, repeat off");
        assert!(q.next().is_none(), "where next does not move");
        q.repeat = Repeat::All;
        assert!(q.has_next() && q.has_previous(), "the last, repeat all");

        let mut one = Queue::new(vec![track(1)], 0);
        assert!(
            !one.has_next() && !one.has_previous(),
            "one track, repeat off"
        );
        one.repeat = Repeat::All;
        assert!(
            one.has_next() && one.has_previous(),
            "one track, repeat all"
        );
        assert!(one.next().is_some(), "next plays it again");
        let none = Queue::new(Vec::new(), 0);
        assert!(!none.has_next() && !none.has_previous(), "an empty queue");
    }

    #[test]
    fn upcoming_is_what_advance_will_answer_without_moving() {
        let track = |n: u64| Track {
            id: TrackId::from(n),
            ..Track::sample(&format!("T{n}"), "A", Duration::from_secs(1))
        };
        let mut q = Queue::new(vec![track(1), track(2)], 0);
        assert_eq!(q.upcoming().map(|t| t.id.clone()), Some(TrackId::from(2)));
        assert_eq!(
            q.current().map(|t| t.id.clone()),
            Some(TrackId::from(1)),
            "did not move"
        );
        q.next();
        assert!(q.upcoming().is_none(), "the end, with repeat off");
        q.repeat = Repeat::All;
        assert_eq!(
            q.upcoming().map(|t| t.id.clone()),
            Some(TrackId::from(1)),
            "round again"
        );
        q.repeat = Repeat::One;
        assert_eq!(
            q.upcoming().map(|t| t.id.clone()),
            Some(TrackId::from(2)),
            "the same one"
        );
    }
    use std::time::Duration;

    /// A track that is not from `tracks(n)`, so it is told apart by title.
    fn named(title: &str, id: u64) -> Track {
        let mut t = Track::sample(title, "Someone", Duration::from_secs(100));
        t.id = TrackId::from(id);
        t
    }

    #[test]
    fn a_song_queued_or_heard_is_not_found_again_under_the_id_of_another_release() {
        let by = |artist: &str, title: &str, id: u64, secs: u64| Track {
            artist: artist.into(),
            duration: Duration::from_secs(secs),
            ..named(title, id)
        };
        let found = || {
            vec![
                by("Someone", "Night Bus", 11, 201),
                by("Someone", "Night Bus - Remastered 2011", 12, 203),
                by("Someone", "Heard", 13, 100),
                // Another take, another artist's song, and a new one, once.
                by("Someone", "Night Bus", 14, 340),
                by("Another", "Night Bus", 15, 200),
                by("Someone", "Fresh", 16, 180),
                by("Someone", "Fresh", 17, 181),
                // The clean version of one plays where that may not.
                Track {
                    explicit: true,
                    ..by("Someone", "Fresh", 18, 180)
                },
                // The one queued of this is gone from the service.
                by("Someone", "Pulled", 19, 150),
            ]
        };
        let pulled = Track {
            unavailable: true,
            ..by("Someone", "Pulled", 3, 150)
        };
        let mut q = Queue::new(vec![by("Someone", "Night Bus", 1, 200), pulled], 0);
        q.remember(&by("Someone", "Heard", 2, 100));
        q.append_autoplay(found());
        assert_eq!(
            q.ids(),
            ["1", "3", "14", "15", "16", "18", "19"].map(TrackId::from)
        );

        // Nor by smart shuffle.
        let mut q = smart(10);
        q.remember(&by("Someone", "Heard", 102, 100));
        q.recommend(
            q.round,
            vec![by("Someone", "Heard", 113, 100), named("New", 114)],
            None,
        );
        let mixed: Vec<_> = q.list.iter().filter(|e| e.recommended).collect();
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed[0].track.title, "New");
    }

    #[test]
    fn songs_left_out_go_from_what_is_still_to_come_and_not_from_what_played() {
        let mut q = Queue::new(tracks(5), 2);
        q.play_next(named("By hand", 1));
        let gone = [1, 2, 3].map(TrackId::from).into();
        q.leave_out(&gone, 0);
        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert_eq!(titles, ["Track 0", "Track 1", "Track 2", "Track 4"]);
        assert_eq!(
            q.current().map(|t| &*t.title),
            Some("Track 2"),
            "still playing"
        );
        let coming: Vec<&str> = q.coming().map(|t| t.title.as_str()).collect();
        assert_eq!(coming, ["Track 4"]);
    }

    #[test]
    fn under_repeat_all_what_played_is_still_to_come_and_leaves_with_the_rest() {
        let mut q = Queue::new(tracks(4), 2);
        q.repeat = Repeat::All;
        let coming: Vec<&str> = q.coming().map(|t| t.title.as_str()).collect();
        assert_eq!(coming, ["Track 3", "Track 0", "Track 1"]);
        q.leave_out(&[0, 3].map(TrackId::from).into(), 0);
        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert_eq!(titles, ["Track 1", "Track 2"]);
        assert_eq!(q.current().map(|t| &*t.title), Some("Track 2"));
    }

    #[test]
    fn the_row_the_list_is_on_stays_on_its_song_as_songs_above_it_leave() {
        let gone: std::collections::HashSet<TrackId> = [1, 2, 4].map(TrackId::from).into();
        let row_after = |row| Queue::new(tracks(6), 0).leave_out(&gone, row);
        // Track 0, Track 3 and Track 5 are left; a row whose song went
        // lands on the one that took its place.
        assert_eq!([0, 1, 3, 4, 5, 9].map(row_after), [0, 1, 1, 2, 2, 2]);
    }

    /// The titles in play order, the one playing between brackets.
    fn lined_up(q: &Queue) -> String {
        let title = |(row, (track, _)): (usize, &(&Track, Source))| {
            let title = track.title.trim_start_matches("Track ");
            match row == q.position() {
                true => format!("[{title}]"),
                false => title.to_owned(),
            }
        };
        let titles = q
            .entries()
            .iter()
            .enumerate()
            .map(title)
            .collect::<Vec<_>>();
        titles.join(" ")
    }

    #[test]
    fn a_queue_put_back_is_the_album_in_its_order_and_nothing_else() {
        let never = &mut |_: usize| panic!("nothing to shuffle");
        let mut q = Queue::default();
        assert!(!q.reset(never), "nothing queued");
        q.start_context(tracks(5), 1, None);
        assert!(!q.reset(never), "as it was started");
        let playing = q.current().cloned().expect("a track");
        q.remember(&playing);

        q.play_next(named("By hand", 50));
        q.append_autoplay(vec![named("Found", 51)]);
        q.move_rows(&[5], 3);
        q.take(4);
        assert_eq!(lined_up(&q), "0 [1] By hand 4 3 Found");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "0 [1] 2 3 4");
        assert!(q.playing().is_some_and(|entry| entry.heard), "it started");
        let listed = |(_, source): &(&Track, Source)| *source == Source::Context;
        assert!(q.entries().iter().all(listed));
        assert!(!q.reset(never), "and once is enough");

        // One moved up to play next is the album's all the same, and one
        // put back by Undo is there once.
        q.move_rows(&[4], 2);
        let taken = q.take(3).expect("a track");
        q.put_back(vec![taken]);
        assert_eq!(lined_up(&q), "0 [1] 4 2 3");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "0 [1] 2 3 4");
    }

    #[test]
    fn a_track_that_is_not_the_album_s_plays_on_after_the_last_of_it_that_played() {
        let never = &mut |_: usize| panic!("nothing to shuffle");
        let mut q = Queue::default();
        q.start_context(tracks(4), 0, None);
        q.next();
        q.play_next(named("By hand", 50));
        q.play_last(named("Later", 51));
        q.next();
        assert_eq!(lined_up(&q), "0 1 [By hand] 2 3 Later");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "0 1 [By hand] 2 3");
        assert_eq!(q.entries()[2].1, Source::User);

        // Taken out with the track playing, the whole album is back.
        for _ in 0..2 {
            q.take(3);
        }
        q.take(0);
        q.take(0);
        assert_eq!(lined_up(&q), "[By hand]");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "[By hand] 0 1 2 3");
        while q.take(0).is_some() {}
        assert!(!q.reset(never), "nothing plays");
    }

    #[test]
    fn a_shuffled_queue_put_back_stays_shuffled_over_the_whole_album() {
        let mut q = Queue::default();
        q.start_context(tracks(4), 1, None);
        q.set_shuffled(true, &mut fixed(vec![0, 0, 0]));
        q.play_next(named("By hand", 50));
        assert!(q.reset(&mut fixed(vec![0, 0, 0])));
        assert!(q.shuffled());
        let mut titles: Vec<_> = q.entries().iter().map(|(t, _)| &t.title[6..]).collect();
        assert_eq!(titles.remove(0), "1", "still playing, and first");
        assert_ne!(titles, ["0", "2", "3"], "mixed anew");
        titles.sort_unstable();
        assert_eq!(titles, ["0", "2", "3"]);
    }

    #[test]
    fn a_track_moved_up_to_play_before_its_turn_skips_none_of_the_album_once_put_back() {
        let never = &mut |_: usize| panic!("nothing to shuffle");
        let mut q = Queue::default();
        q.start_context(tracks(5), 0, None);
        q.move_rows(&[3], 1);
        q.play_last(named("Later", 50));
        q.next();
        assert_eq!(lined_up(&q), "0 [3] 1 2 4 Later");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "0 [3] 1 2 4");
        assert!(!q.reset(never), "and once is enough");
        q.next();
        assert!(q.reset(never), "its turn is still to come");
        assert_eq!(lined_up(&q), "0 [1] 2 3 4");

        // Nor does one queued by hand behind it.
        q.move_rows(&[4], 2);
        q.play_next(named("By hand", 51));
        q.next();
        q.next();
        assert_eq!(lined_up(&q), "0 1 4 [By hand] 2 3");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "0 1 [By hand] 2 3 4");

        // Nor one moved up, but not to the top, which is the album's still.
        let moved = |rows: usize| {
            let mut q = Queue::default();
            q.start_context(tracks(5), 0, None);
            q.move_rows(&[4], rows);
            q
        };
        let mut q = moved(2);
        q.jump_to(2);
        assert_eq!(lined_up(&q), "0 1 [4] 2 3");
        q.play_last(named("Later", 52));
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "0 1 [4] 2 3");
        let mut q = moved(3);
        q.jump_to(3);
        q.play_next(named("By hand", 53));
        q.next();
        assert_eq!(lined_up(&q), "0 1 2 4 [By hand] 3");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "0 1 2 [By hand] 3 4");
    }

    #[test]
    fn what_plays_stands_after_the_last_of_the_album_to_have_played_whatever_was_taken_out() {
        let by_hand = || named("By hand", 50);
        type Done = fn(&mut Queue, Track);
        let cases: [(usize, Done, &str); 4] = [
            // The one moved up played before its turn.
            (
                5,
                |q, by_hand| {
                    q.move_rows(&[4], 1);
                    q.play_next(by_hand);
                    for _ in 0..3 {
                        q.take(3);
                    }
                    q.next();
                    q.next();
                },
                "0 [By hand] 1 2 3 4",
            ),
            // The one playing was filtered out, and is none to put back.
            (
                4,
                |q, by_hand| {
                    q.leave_out(&[0, 2].map(TrackId::from).into(), 0);
                    q.next();
                    q.play_next(by_hand);
                },
                "0 [1] 3",
            ),
            (
                4,
                |q, _| {
                    q.move_rows(&[3], 1);
                    q.take(2);
                    q.take(2);
                    q.next();
                },
                "0 [3] 1 2",
            ),
            // The one right after the last that played was taken out.
            (
                4,
                |q, by_hand| {
                    q.take(1);
                    q.play_next(by_hand);
                    q.next();
                },
                "0 [By hand] 1 2 3",
            ),
        ];
        for (count, done, put_back) in cases {
            let mut q = Queue::default();
            q.start_context(tracks(count), 0, None);
            done(&mut q, by_hand());
            assert!(q.reset(&mut |_| panic!("nothing to shuffle")));
            assert_eq!(lined_up(&q), put_back);
        }
    }

    #[test]
    fn an_album_put_back_keeps_what_it_played_through_shuffle_on_and_off() {
        let first = &mut |_: usize| 0;
        let mut q = Queue::default();
        q.start_context(tracks(5), 0, None);
        q.set_shuffled(true, first);
        let next = q.next().cloned().expect("a track");
        q.remember(&next);
        q.set_shuffled(false, first);
        q.play_last(named("Later", 50));
        assert!(q.reset(first));
        q.set_shuffled(true, first);
        assert_eq!(
            lined_up(&q),
            "0 1 [2] 4 3",
            "those before it are not to come"
        );

        // Put back while shuffled, it is in its order once shuffle is off.
        let mut q = Queue::default();
        q.start_context(tracks(5), 0, None);
        q.set_shuffled(true, first);
        q.next();
        q.play_last(named("Later", 50));
        assert!(q.reset(first));
        q.set_shuffled(false, first);
        assert_eq!(lined_up(&q), "0 1 [2] 3 4");

        // And the next time round too.
        let mut q = Queue::default();
        q.start_context(tracks(4), 1, None);
        q.take(0);
        q.set_shuffled(true, first);
        q.next();
        q.set_shuffled(false, first);
        q.repeat = Repeat::All;
        assert!(q.reset(first));
        while q.position() + 1 < q.entries().len() {
            q.next();
        }
        q.next();
        assert_eq!(lined_up(&q), "[0] 1 2 3");
    }

    #[test]
    fn a_track_put_back_says_what_was_learnt_of_it_meanwhile() {
        let never = &mut |_: usize| panic!("nothing to shuffle");
        let mut q = Queue::default();
        q.start_context(tracks(4), 0, None);
        q.take(2);
        q.copies().for_each(|track| track.unavailable = true);
        q.mark_dead_end(TrackId::from(3));
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "[0] 1 2 3");
        assert!(q.entries().iter().all(|(track, _)| track.unavailable));
        // But not that no similar songs follow it: those found for the rest
        // left with the reset, and are asked for again.
        assert!(!q.leads_nowhere(&TrackId::from(3)));
    }

    #[test]
    fn a_track_whose_file_is_gone_or_that_is_filtered_out_does_not_come_back_with_the_album() {
        let never = &mut |_: usize| panic!("nothing to shuffle");
        let mut q = Queue::default();
        q.start_context(tracks(6), 0, None);
        q.take(4);
        q.leave_out(&[0, 2, 4].map(TrackId::from).into(), 0);
        assert_eq!(lined_up(&q), "[0] 1 3 5", "the one playing stays");
        assert!(!q.reset(never), "what is left is in its order");
        q.take(3);
        q.forget(&TrackId::from(5));
        assert!(!q.reset(never), "nor is a file deleted missing");
        q.play_next(named("By hand", 50));
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "[0] 1 3");
    }

    #[test]
    fn a_track_another_app_or_a_session_took_out_comes_back_with_the_album() {
        let never = &mut |_: usize| panic!("nothing to shuffle");
        let mut q = Queue::default();
        q.start_context(tracks(4), 0, None);
        let told = q.shared(|_| true).queue;
        let here = |at: usize| Wanted::Here(told.upcoming[at].uid.clone());
        q.rearrange(&told, vec![here(0), here(2)]);
        assert_eq!(lined_up(&q), "[0] 1 3");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "[0] 1 2 3");

        let shares = |ids: &[u64]| -> Vec<(Track, bool)> {
            let track = |id: &u64| (named(&format!("Track {id}"), *id), false);
            ids.iter().map(track).collect()
        };
        q.follow(None, shares(&[1, 3]));
        assert_eq!(lined_up(&q), "[0] 1 3");
        assert!(q.reset(never));
        assert_eq!(lined_up(&q), "[0] 1 2 3");

        // Gone back to one played, the next plays again: it is not skipped.
        q.jump_to(2);
        let back = shares(&[1]).remove(0).0;
        q.follow(Some((back, None)), shares(&[2, 3]));
        assert_eq!(lined_up(&q), "0 1 2 [1] 2 3");
        assert!(!q.reset(never));
        assert_eq!(lined_up(&q), "0 1 2 [1] 2 3");
    }

    #[test]
    fn an_album_less_one_song_is_not_told_of_as_the_album_at_the_next_start_either() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-whole-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let file = dir.join("queue.json");
        let album = Collection::Album("al-1".into());
        for (out, within) in [(None, Some(&album)), (Some(2), None)] {
            let from = Context::Collection(album.clone());
            let mut q = Queue::default();
            q.start_context(tracks(4), 0, Some(Origin { from, whole: true }));
            if let Some(row) = out {
                q.take(row);
            }
            q.save(&file, "tidal", Duration::ZERO, &CoverKeys::default());
            let mut again = Queue::default();
            let at = again.restore(&file, "tidal", &CoverKeys::default());
            at.expect("saved");
            for q in [q, again] {
                assert_eq!(q.shared(|_| true).within.as_ref(), within, "{out:?}");
            }
        }
        std::fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_queue_of_another_run_is_put_back_and_one_a_session_replaced_is_not() {
        let never = &mut |_: usize| panic!("nothing to shuffle");
        let dir = std::env::temp_dir().join(format!("sonora-tui-laid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let file = dir.join("queue.json");
        let album = Collection::Album("al-1".into());
        let from = Context::Collection(album.clone());
        let mut q = Queue::default();
        q.start_context(tracks(4), 0, Some(Origin { from, whole: true }));
        q.move_rows(&[1], 4);
        q.play_last(named("By hand", 50));
        q.save(&file, "tidal", Duration::ZERO, &CoverKeys::default());
        let mut again = Queue::default();
        again
            .restore(&file, "tidal", &CoverKeys::default())
            .expect("saved");
        std::fs::remove_dir_all(&dir).expect("removed");
        // Other apps are told it plays in the album once it does so.
        let within = |q: &Queue| q.shared(|_| true).within;
        assert_eq!(lined_up(&again), "[0] 2 3 1 By hand");
        assert_eq!(within(&again), None);
        assert!(again.reset(never));
        assert_eq!(lined_up(&again), "[0] 1 2 3");
        assert_eq!(within(&again), Some(album));

        let theirs = || vec![(named("Theirs", 60), false)];
        q.follow(Some((named("Now", 61), None)), theirs());
        assert!(!q.reset(never), "the album here is not what plays");
        // Nor what comes after the song playing here already.
        again.follow(None, theirs());
        assert!(!again.reset(never));
    }

    #[test]
    fn a_song_left_out_under_shuffle_does_not_come_back_with_the_order() {
        let mut q = Queue::new(tracks(4), 0);
        q.set_shuffled(true, &mut fixed(vec![2, 1, 0]));
        let coming: std::collections::HashSet<TrackId> = q.coming().map(|t| t.id.clone()).collect();
        assert!(!coming.is_empty());
        q.leave_out(&coming, 0);
        assert_eq!(q.coming().count(), 0);
        q.set_shuffled(false, &mut fixed(Vec::new()));
        let left: Vec<TrackId> = q.entries().iter().map(|(t, _)| t.id.clone()).collect();
        let all = tracks(4).into_iter().map(|t| t.id);
        let kept: Vec<TrackId> = all.filter(|id| !coming.contains(id)).collect();
        assert_eq!(left, kept);
    }

    #[test]
    fn a_track_playing_from_a_playlist_names_it_and_one_queued_by_hand_does_not() {
        let mut q = Queue::new(tracks(3), 0);
        let of = |q: &Queue, id: u64| q.context_of(&TrackId::from(id)).cloned();
        assert_eq!(of(&q, 0), None, "no playlist");

        let road = Context::Collection(Collection::Playlist("pl-9".into()));
        let from = Some(Origin {
            from: road.clone(),
            whole: false,
        });
        q.start_context(tracks(2), 0, from);
        assert_eq!(of(&q, 0), Some(road.clone()));
        assert_eq!(of(&q, 1), None, "not playing");
        q.play_next(named("By hand", 99));
        q.next();
        assert_eq!(of(&q, 99), None, "queued by hand");
        q.next();
        assert_eq!(of(&q, 1), Some(road), "the next");
        q.append_autoplay(vec![named("Radio", 50)]);
        q.next();
        assert_eq!(of(&q, 50), None, "autoplay");

        q.start_context(tracks(1), 0, None);
        assert_eq!(of(&q, 0), None, "another context");
    }

    #[test]
    fn a_session_s_songs_from_elsewhere_name_no_playlist_and_the_listener_s_own_still_do() {
        let road = Context::Collection(Collection::Playlist("pl-9".into()));
        let on_the_road = || {
            let mut q = Queue::default();
            let from = Some(Origin {
                from: road.clone(),
                whole: true,
            });
            q.start_context(tracks(3), 0, from);
            q
        };
        let elsewhere = || vec![(named("Y", 71), false)];
        let y = TrackId::from(71);
        // Started alone, whether the list here has it or not, then behind a
        // song it does not have, and behind one it does.
        for song in [named("Y", 71), tracks(3).remove(2)] {
            let mut q = on_the_road();
            q.follow(Some((song.clone(), None)), Vec::new());
            assert_eq!(q.context_of(&song.id), None);
        }
        let mut q = on_the_road();
        q.follow(Some((named("X", 70), None)), elsewhere());
        q.follow(Some((named("Y", 71), Some(0))), Vec::new());
        assert_eq!(q.context_of(&y), None);
        let mut q = on_the_road();
        q.follow(None, elsewhere());
        q.next();
        assert_eq!(q.context_of(&y), None);
        // Moved on inside the playlist, then back, with a song queued by
        // hand on the way, which is gone back to first.
        let mut q = on_the_road();
        let [first, second, third] = [0, 1, 2].map(|n| tracks(3).remove(n));
        let by_hand = named("By hand", 72);
        let ahead = vec![(by_hand.clone(), true), (third.clone(), false)];
        q.follow(Some((second.clone(), Some(0))), ahead);
        assert_eq!(q.context_of(&second.id), Some(&road));
        q.follow(Some((third.clone(), Some(1))), Vec::new());
        q.follow(Some((by_hand.clone(), None)), vec![(third.clone(), false)]);
        assert_eq!(q.context_of(&by_hand.id), None);
        q.next();
        assert_eq!(q.context_of(&third.id), Some(&road));
        q.follow(
            Some((first, None)),
            vec![(second.clone(), false), (third, false)],
        );
        q.next();
        assert_eq!(q.context_of(&second.id), Some(&road));
        // Near its end, with a song autoplay added behind it, which a friend
        // then puts last in the list.
        let mut q = on_the_road();
        let radio = named("Radio", 73);
        q.append_autoplay(vec![radio.clone()]);
        let last = tracks(3).split_off(1).into_iter();
        let mut ahead: Vec<_> = last.map(|track| (track, false)).collect();
        q.follow(None, ahead.clone());
        q.next();
        assert_eq!(q.context_of(&second.id), Some(&road));
        q.previous();
        ahead.push((radio.clone(), false));
        q.follow(None, ahead);
        q.jump_to(3);
        assert_eq!(q.context_of(&radio.id), None);
    }

    /// The queue as a service's player is told of it: the tracks played,
    /// then those to come, `+` before one queued by hand and `~` before
    /// one autoplay found.
    fn told(q: &Queue) -> (Vec<String>, Vec<String>) {
        let name = |track: QueuedTrack| match (track.queued, track.suggested) {
            (true, _) => format!("+{}", track.id),
            (_, true) => format!("~{}", track.id),
            _ => track.id,
        };
        let queue = q.shared(|track| track.title != "Not allowed").queue;
        let [previous, upcoming] = [queue.previous, queue.upcoming]
            .map(|list| list.into_iter().map(name).collect::<Vec<_>>());
        (previous, upcoming)
    }

    #[test]
    fn a_service_s_player_is_told_of_the_tracks_around_the_one_playing() {
        assert!(Queue::default().shared(|_| true) == Shared::default());
        let mut q = Queue::new(tracks(100), 12);
        let ids = |range: std::ops::Range<u64>| range.map(|i| i.to_string()).collect::<Vec<_>>();
        assert_eq!(told(&q), (ids(2..12), ids(13..93)));

        // One not allowed is not gone back to, nor counted among the last.
        q.list[11].track.title = "Not allowed".into();
        assert_eq!(told(&q).0, ids(1..11));

        // Up to the first the service does not have, past one not allowed.
        q = Queue::new(tracks(2), 1);
        q.play_next_all(vec![named("By hand", 7), named("Not allowed", 8)]);
        let mut file = named("A file", 10);
        file.id = TrackId("local:/music/a.flac".into());
        q.append_autoplay(vec![named("Radio", 9), file, named("Radio 2", 11)]);
        let of = |list: &[&str]| list.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        assert_eq!(told(&q), (of(&["0"]), of(&["+7", "~9"])));
    }

    #[test]
    fn a_queued_track_is_told_apart_from_its_copies_wherever_it_moves() {
        let uids = |q: &Queue| -> Vec<String> {
            let queue = q.shared(|_| true).queue;
            let uid = |track: QueuedTrack| track.uid;
            (queue.previous.into_iter().map(uid))
                .chain(queue.current_uid)
                .chain(queue.upcoming.into_iter().map(uid))
                .collect()
        };
        let mut q = Queue::new(tracks(3), 1);
        let before = uids(&q);
        q.play_next(named("Track 0", 0));
        let with_copy = uids(&q);
        assert_eq!([&with_copy[..2], &with_copy[3..]].concat(), before);
        assert!(!before.contains(&with_copy[2]), "another play of its own");
        // Out and put back, it is the same one.
        let taken = q.take(3).expect("the last");
        q.put_back(vec![taken]);
        q.next();
        q.remember(&named("Track 0", 0));
        assert_eq!(uids(&q), with_copy);
        // A list started over is of other plays.
        q.start_context(tracks(3), 1, None);
        assert!(uids(&q).iter().all(|uid| !with_copy.contains(uid)));
    }

    #[test]
    fn a_track_plays_within_its_album_while_in_the_album_s_order() {
        let album = || Some(Collection::Album("al-1".into()));
        let of = |whole| {
            let from = Context::Collection(album()?);
            Some(Origin { from, whole })
        };
        let within = |q: &Queue| q.shared(|_| true).within;
        let mut q = Queue::default();
        // A filter left some of it out: the player would go on to those.
        q.start_context(tracks(3), 0, of(false));
        assert_eq!(within(&q), None);
        q.start_context(tracks(1), 0, of(true));
        assert_eq!(within(&q), album());
        q.start_context(tracks(3), 0, of(true));
        assert_eq!(within(&q), album());
        q.play_next(named("By hand", 99));
        q.next();
        assert_eq!(within(&q), None, "queued by hand");
        q.next();
        assert_eq!(within(&q), album());
        q.set_shuffled(true, &mut clock_rng());
        assert_eq!(within(&q), None);
        q.set_shuffled(false, &mut clock_rng());
        assert_eq!(within(&q), album());
        q.remove(3);
        assert_eq!(within(&q), None, "one of it taken out");
        let modes = [Repeat::Off, Repeat::All, Repeat::One].map(|mode| {
            q.repeat = mode;
            q.shared(|_| true).repeat
        });
        use connect::Repeat as Shown;
        assert_eq!(modes, [Shown::Off, Shown::All, Shown::One]);
    }

    #[test]
    fn what_another_app_orders_next_plays_next_and_what_it_was_not_told_of_after_it() {
        for shuffled in [false, true] {
            let mut q = Queue::new(tracks(6), 0);
            q.set_shuffled(shuffled, &mut fixed(vec![0, 1, 2, 3, 0]));
            q.jump_to(1);
            let order = |q: &Queue| -> Vec<String> {
                let entries = q.entries().into_iter();
                entries.map(|(t, _)| t.id.to_string()).collect()
            };
            let was = order(&q);
            let allowed = |track: &Track| track.id.as_str() != was[3];
            let told = q.shared(allowed).queue;
            let here = |at: usize| Wanted::Here(told.upcoming[at].uid.clone());
            // The last told first, one added, the first told; the one
            // between them gone, and a name nothing here goes by.
            let added = Wanted::Added(named("Added", 99).into());
            let gone = Wanted::Here("of another run".into());
            q.rearrange(&told, vec![here(2), added, gone, here(0)]);
            let now = [&was[0], &was[1], &was[5], "99", &was[2], &was[3]];
            assert_eq!(order(&q), now, "shuffled: {shuffled}");
            assert_eq!(q.position(), 1);
            assert_eq!(q.shuffled(), shuffled);
            assert_eq!(q.entries()[3].1, Source::User, "asked for by name");
            let row = q.row_of(&told.upcoming[2].uid);
            assert_eq!(row, Some(2), "the same play of it");
            assert_eq!(q.row_of(&told.upcoming[1].uid), None);
            // Out of shuffle: the one gone does not come back, and an order
            // chosen out of it is kept.
            q.set_shuffled(true, &mut clock_rng());
            q.set_shuffled(false, &mut clock_rng());
            assert_eq!(q.len(), now.len());
            assert!(!order(&q).contains(&was[4]), "shuffled: {shuffled}");
            assert!(shuffled || order(&q) == now);
        }
        // Nothing queued, nothing to move.
        let mut q = Queue::default();
        q.rearrange(&Default::default(), Vec::new());
        assert!(q.is_empty());
    }

    #[test]
    fn starting_an_album_drops_the_one_before_it() {
        // The reported fault: changing track mid-album, then hearing the
        // old album resume when the new one ended. A queue is what is
        // playing now, not everything ever played.
        let mut q = Queue::new(tracks(3), 0);
        q.start_context(vec![named("New 0", 10), named("New 1", 11)], 0, None);

        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert_eq!(titles, ["New 0", "New 1"], "only the album just started");
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("New 0"));
    }

    #[test]
    fn what_the_user_queued_by_hand_outlives_the_album_it_was_queued_over() {
        // The whole reason the three sources exist. "Play this next" is
        // about the track, so changing album must not throw it away --
        // Apple Music and TIDAL both keep it, above the new context.
        let mut q = Queue::new(tracks(3), 0);
        q.play_next(named("By hand", 99));
        q.start_context(tracks(2), 0, None);

        let entries = q.entries();
        assert_eq!(
            entries[1].0.title,
            "By hand",
            "still next: {:?}",
            entries.iter().map(|(t, _)| &t.title).collect::<Vec<_>>()
        );
        assert_eq!(entries[1].1, Source::User);
        assert_eq!(entries[2].1, Source::Context, "then the new album");
    }

    #[test]
    fn a_hand_queued_track_that_already_played_is_not_kept() {
        // It is as done as any other played track; keeping it would replay
        // it every time the user started something new.
        let mut q = Queue::new(tracks(2), 0);
        q.play_next(named("By hand", 99));
        q.next();
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("By hand"));
        q.remember(&named("By hand", 99));

        q.start_context(tracks(2), 0, None);
        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert!(!titles.contains(&"By hand"), "played, so gone: {titles:?}");
    }

    #[test]
    fn a_new_list_drops_the_hand_queued_song_the_queue_is_on_only_if_it_was_heard() {
        let list = || vec![named("X", 10), named("Y", 11)];
        let (b, c) = (named("B", 90), named("C", 91));
        let queued = || {
            let mut q = Queue::new(tracks(1), 0);
            q.play_last_all(vec![b.clone(), c.clone()]);
            q
        };
        // Both played, then the last taken out as it plays, which leaves
        // the queue on the one before.
        let mut q = queued();
        for played in [&b, &c] {
            q.next();
            q.remember(played);
        }
        q.take(2);
        q.start_context(list(), 0, None);
        assert_eq!(rows(&q), ["X", "Y"]);

        // That one passed over, never to play.
        let mut q = queued();
        q.jump_to(2);
        q.remember(&c);
        q.take(2);
        q.start_context(list(), 0, None);
        assert_eq!(rows(&q), ["X", "B+", "Y"]);

        // Played and gone back past, B waits once the one before it ends
        // with the sleep timer on, or is taken out with no one signed in.
        for taken_out in [false, true] {
            let mut q = queued();
            q.next();
            q.remember(&b);
            q.previous();
            q.remember(&tracks(1)[0]);
            if taken_out {
                q.take(0);
            } else {
                q.next();
            }
            q.start_context(list(), 0, None);
            assert_eq!(rows(&q), ["X", "B+", "C+", "Y"]);
        }

        // Queued with nothing playing, the last one the run before played.
        // It waits there as another is started from no list, too.
        for started in [None, Some(&c)] {
            let mut q = Queue::default();
            q.restore_history([b.clone()]);
            q.play_next(b.clone());
            started.map(|track| q.remember(track));
            q.start_context(list(), 0, None);
            assert_eq!(rows(&q), ["X", "B+", "Y"]);
        }
    }

    #[test]
    fn what_was_queued_by_hand_plays_right_after_the_track_a_new_list_starts_on() {
        let list = || vec![named("X", 10), named("Y", 11), named("Z", 12)];
        let playing = |q: &Queue| q.current().map(|t| t.title.clone()).unwrap_or_default();
        let mut q = Queue::new(tracks(3), 0);
        q.play_next(named("By hand", 99));
        let told = q.shared(|_| true).queue.upcoming[0].uid.clone();
        q.start_context(list(), 1, None);
        assert_eq!(rows(&q), ["X", "Y", "By hand+", "Z"]);
        assert_eq!(playing(&q), "Y");
        assert_eq!(q.row_of(&told), Some(2), "the same play of it");

        // As much with the list shuffled from its first track on.
        let mut q = Queue::new(tracks(3), 0);
        q.play_next(named("By hand", 99));
        q.start_shuffled(list(), &mut |_| 0);
        assert_eq!(rows(&q), ["Y", "By hand+", "Z", "X"]);
        assert_eq!(playing(&q), "Y");
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(rows(&q), ["X", "Y", "By hand+", "Z"]);

        // Several, in the order they were to play in, which under shuffle
        // is not the one they were queued in.
        let mut q = Queue::new(tracks(3), 0);
        q.set_shuffled(true, &mut |_| 0);
        q.play_next_all(vec![named("A", 50), named("B", 51)]);
        assert_eq!(q.move_rows(&[2], 1), Some(1));
        assert_eq!(rows(&q)[..3], ["0", "B+", "A+"]);
        q.start_context(list(), 0, None);
        assert_eq!(rows(&q), ["X", "B+", "A+", "Y", "Z"]);
    }

    #[test]
    fn starting_a_song_over_a_long_queue_does_not_search_it_once_per_track() {
        let timed = || {
            let filling = std::time::Instant::now();
            let mut q = Queue::new(tracks(40_000), 0);
            let filling = filling.elapsed();
            q.play_next(named("By hand", 99_999));
            let starting = std::time::Instant::now();
            q.start_context(tracks(1), 0, None);
            let starting = starting.elapsed();
            assert_eq!(rows(&q), ["0", "By hand+"]);
            [filling, starting]
        };
        let [filling, starting] = crate::shortest_of_three(timed);
        // Gone through once, the old queue goes about as fast as it filled;
        // searched for each of its tracks, a hundred times slower.
        assert!(starting < filling * 20, "{starting:?} against {filling:?}");
    }

    #[test]
    fn play_next_goes_after_the_current_track_and_keeps_its_order() {
        let mut q = Queue::new(tracks(3), 0);
        q.play_next(named("First asked", 90));
        q.play_next(named("Second asked", 91));

        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Track 0",
                "First asked",
                "Second asked",
                "Track 1",
                "Track 2"
            ],
            "the order they were asked for, not reversed"
        );
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 0"));
    }

    #[test]
    fn several_tracks_go_next_or_last_in_one_go_and_in_their_order() {
        let mut q = Queue::new(tracks(3), 1);
        q.play_next_all(vec![named("A", 90), named("B", 91)]);
        q.play_last_all(vec![named("C", 92)]);

        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert_eq!(titles, ["Track 0", "Track 1", "A", "B", "Track 2", "C"]);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 1"));
        let by_hand = q
            .entries()
            .iter()
            .filter(|(_, s)| *s == Source::User)
            .count();
        assert_eq!(by_hand, 3, "all three asked for by hand");
    }

    #[test]
    fn autoplay_appends_behind_the_cursor_and_forgets_what_it_played() {
        // Fed all evening, a queue must not grow all evening: the radio
        // tracks already heard go as new ones come in. What is playing
        // stays, wherever it came from.
        let mut q = Queue::new(tracks(2), 1);
        q.append_autoplay(vec![named("Radio A", 50)]);
        let titles = |q: &Queue| -> Vec<String> {
            q.entries().iter().map(|(t, _)| t.title.clone()).collect()
        };
        assert_eq!(titles(&q), ["Track 0", "Track 1", "Radio A"]);
        assert_eq!(q.entries()[2].1, Source::Autoplay);
        assert_eq!(
            q.current().map(|t| t.title.as_str()),
            Some("Track 1"),
            "did not move"
        );

        q.next();
        q.append_autoplay(vec![named("Radio B", 51)]);
        assert_eq!(
            titles(&q),
            ["Track 0", "Track 1", "Radio A", "Radio B"],
            "the radio playing is kept"
        );
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Radio A"));

        q.next();
        q.append_autoplay(vec![named("Radio C", 52)]);
        assert_eq!(
            titles(&q),
            ["Track 0", "Track 1", "Radio B", "Radio C"],
            "the radio heard is gone, the album is not"
        );
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Radio B"));
        assert_eq!(q.remaining(), 1);
    }

    #[test]
    fn autoplay_skips_what_is_queued_or_was_heard() {
        // Radio A names B, B names A: without this the evening is two
        // tracks long.
        let mut q = Queue::new(tracks(2), 0);
        q.remember(&named("Heard", 40));
        q.append_autoplay(vec![
            named("Track 0", 0),
            named("Heard", 40),
            named("New", 50),
            named("New", 50),
        ]);
        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert_eq!(titles, ["Track 0", "Track 1", "New"]);
    }

    #[test]
    fn a_radio_answer_of_any_size_adds_five_hundred_songs_at_most() {
        let mut q = Queue::new(tracks(1), 0);
        // A server that pays no heed to how many it is asked for. Under one
        // title, "Jaded", they are all to be told apart from one another.
        let guest = |n| named(&format!("Jaded (feat. Guest {n})"), n);
        let found = (1..=20_000).map(|n| Track {
            duration: Duration::from_secs(n * 10),
            ..guest(n)
        });
        q.append_autoplay(found.collect());
        assert_eq!(q.entries().len(), 1 + 500);
        // The ones held already, by their ids, are not counted among them.
        q.append_autoplay(
            (2..=20_000)
                .map(|n| named(&format!("Song {n}"), n))
                .collect(),
        );
        assert_eq!(q.entries().len(), 1 + 500 + 500);
        let last = q.entries().last().map(|(track, _)| track.title.clone());
        assert_eq!(last.as_deref(), Some("Song 1000"));
    }

    #[test]
    fn autoplay_keeps_a_shuffled_order() {
        let mut q = Queue::new(tracks(4), 0);
        q.set_shuffled(true, &mut |bound| bound - 1);
        let before: Vec<TrackId> = q.entries().iter().map(|(t, _)| t.id.clone()).collect();
        q.append_autoplay(vec![named("Radio", 50)]);
        let after: Vec<TrackId> = q.entries().iter().map(|(t, _)| t.id.clone()).collect();
        assert!(q.shuffled(), "still shuffled");
        assert_eq!(&after[..4], &before[..], "the order was not touched");
        assert_eq!(after[4], TrackId::from(50), "the radio is last");
        assert_eq!(after.len(), 5, "and nothing after it");
    }

    #[test]
    fn shuffle_leaves_what_autoplay_found_behind_the_rest() {
        let mut q = Queue::new(tracks(4), 0);
        q.append_autoplay(vec![named("A", 50), named("B", 51)]);
        q.set_shuffled(true, &mut |_| 0);
        assert_eq!(rows(&q), ["0", "2", "3", "1", "A~", "B~"]);
    }

    #[test]
    fn what_has_been_played_is_remembered_newest_first() {
        let mut q = Queue::new(tracks(3), 0);
        for i in 0..3 {
            let t = q.entries()[i].0.clone();
            q.remember(&t);
        }
        let played: Vec<&str> = q.history().map(|t| t.title.as_str()).collect();
        assert_eq!(played, ["Track 2", "Track 1", "Track 0"], "newest first");
    }

    #[test]
    fn the_history_keeps_no_play_count_and_not_who_added_the_song() {
        // Counted as the list was loaded, it is one short once the track
        // has played, and a history read back from disk has none: a column
        // of them would be stale on some rows and blank on the rest.
        let mut q = Queue::new(tracks(1), 0);
        let mut t = q.entries()[0].0.clone();
        t.plays = Some(10);
        t.added_by = Some("Sam".into());
        q.remember(&t);
        let kept = q.history().next().expect("played");
        assert_eq!((kept.plays, kept.added_by.as_deref()), (None, None));
    }

    #[test]
    fn the_same_track_twice_running_is_remembered_once() {
        // Repeat-one would otherwise fill the history with one title.
        let mut q = Queue::new(tracks(1), 0);
        let t = q.entries()[0].0.clone();
        q.remember(&t);
        q.remember(&t);
        assert_eq!(q.history().count(), 1);
    }

    #[test]
    fn a_track_played_again_is_kept_with_its_service_and_apart_from_another_s_of_its_id() {
        // The row of a version that kept no service, its song played three
        // times more, then the song another service has under the same id.
        let on = |service: Option<&str>| Track {
            service: service.map(str::to_owned),
            ..Track::sample("Song", "Band", std::time::Duration::from_secs(1))
        };
        let mut q = Queue::default();
        q.restore_history([on(None)]);
        for service in ["tidal", "tidal", "tidal", "deezer"] {
            q.remember(&on(Some(service)));
        }
        let kept: Vec<_> = q.history().map(|t| t.service.as_deref()).collect();
        assert_eq!(kept, [Some("deezer"), Some("tidal")]);
    }

    #[test]
    fn a_song_whose_picture_was_let_go_of_has_one_again_once_played_again() {
        let song = |cover: Option<&str>, private_art| Track {
            cover: cover.map(str::to_owned),
            private_art,
            ..Track::sample("Song", "Band", std::time::Duration::from_secs(1))
        };
        // Another service's, under the same number.
        let other = Track {
            title: "Another".into(),
            ..song(None, false)
        };
        let mut q = Queue::default();
        q.restore_history([song(None, false), other, song(None, false)]);
        q.remember(&song(Some("https://m.test/1"), true));
        // A Session's copy of it, which comes without one here.
        q.remember(&song(None, false));
        let covers = q.history().map(|t| (t.cover.as_deref(), t.private_art));
        let covers: Vec<_> = covers.collect();
        let again = (Some("https://m.test/1"), true);
        assert_eq!(covers, [again, (None, false), again], "in every row of it");
    }

    #[test]
    fn what_the_service_lists_as_played_comes_after_what_was_played_here_each_song_once() {
        let song = |t: &str| Track {
            id: crate::domain::TrackId(t.into()),
            ..Track::sample(t, "Band", std::time::Duration::from_secs(1))
        };
        let titles = |q: &Queue| -> Vec<String> { q.history().map(|t| t.title.clone()).collect() };
        let mut q = Queue::default();
        q.restore_history([song("Here"), song("Both")]);
        q.heard_elsewhere(vec![
            song("Both"),
            song("There"),
            song("There"),
            song("Far"),
        ]);
        assert_eq!(titles(&q), ["Here", "Both", "There", "Far"]);
        // Only what this app played is its own to keep.
        let here: Vec<&str> = q.played_here().map(|t| t.title.as_str()).collect();
        assert_eq!(here, ["Here", "Both"]);
        // Played here in turn, a song is listed once, where it was played.
        assert!(q.remember(&song("There")).is_some());
        assert_eq!(titles(&q), ["There", "Here", "Both", "Far"]);
        assert_eq!(q.remember(&song("There")), None, "twice in a row");
        // A song of another service under the same id is another song.
        let mut other = song("Far");
        other.service = Some("deezer".into());
        q.heard_elsewhere(vec![Track {
            service: Some("tidal".into()),
            ..song("Far")
        }]);
        assert!(q.remember(&other).is_some());
        assert_eq!(titles(&q), ["Far", "There", "Here", "Both", "Far"]);
        // A row kept before the service was is that song under its title
        // alone: another service may number another song the same.
        let unnamed = |title: &str| Track {
            service: None,
            title: title.into(),
            ..song("7")
        };
        let mut old = Queue::default();
        old.restore_history([unnamed("Seven")]);
        old.heard_elsewhere(vec![
            Track {
                service: Some("tidal".into()),
                ..unnamed("Seven")
            },
            Track {
                service: Some("tidal".into()),
                ..unnamed("Another song")
            },
        ]);
        assert_eq!(titles(&old), ["Seven", "Another song"]);
        // A newer answer stands for the last one, and a song whose file is
        // gone leaves both lists.
        q.heard_elsewhere(vec![song("Gone"), song("Kept")]);
        q.forget(&song("Gone").id);
        q.forget(&song("Here").id);
        assert_eq!(titles(&q), ["Far", "There", "Both", "Kept"]);
        // Another service's account played none of it.
        assert_eq!(titles(&q.emptied()), ["Far", "There", "Both"]);
    }

    #[test]
    fn each_row_of_the_history_is_found_again_once_a_track_is_remembered() {
        let song = |t: &str| Track {
            id: crate::domain::TrackId(t.into()),
            ..Track::sample(t, "Band", std::time::Duration::from_secs(1))
        };
        let titles = |q: &Queue| -> Vec<String> { q.history().map(|t| t.title.clone()).collect() };
        // Every song still listed is on the row its old one is said to be.
        let follows = |q: &mut Queue, played: &str| {
            let before = titles(q);
            let moved = q.remember(&song(played)).expect("it took a row");
            let after = titles(q);
            assert_eq!(after[0], played);
            for (at, title) in before.iter().enumerate() {
                if after.contains(title) {
                    assert_eq!(&after[moved.row(at)], title, "{played}: row {at}");
                }
            }
            before.len().abs_diff(after.len())
        };
        let listed = ["A", "B", "C"].map(song).to_vec();
        // A short history: a new song, then one of the service's list.
        let mut q = Queue::default();
        q.restore_history([song("1"), song("2")]);
        q.heard_elsewhere(listed.clone());
        assert_eq!(follows(&mut q, "new"), 1, "one row more");
        assert_eq!(follows(&mut q, "B"), 0, "it only moved");
        // A full one: its oldest song goes out as another comes in, and
        // the service's rows stay where they are.
        let mut q = Queue::default();
        q.restore_history((0..HISTORY).map(|n| song(&format!("old {n}"))));
        q.heard_elsewhere(listed);
        assert_eq!(follows(&mut q, "new"), 0, "one in, one out");
        assert_eq!(q.history().nth(HISTORY).map(|t| &*t.title), Some("A"));
        assert_eq!(follows(&mut q, "B"), 1, "the oldest out, and B only moved");
        assert_eq!(titles(&q)[HISTORY..], ["A", "C"]);
    }

    #[test]
    fn a_restored_history_comes_behind_what_this_run_played() {
        let song =
            |t: &str| crate::domain::Track::sample(t, "Band", std::time::Duration::from_secs(1));
        let mut q = Queue::default();
        q.remember(&song("Now"));
        q.restore_history(vec![song("Earlier"), song("Earliest")]);
        let played: Vec<&str> = q.history().map(|t| t.title.as_str()).collect();
        assert_eq!(played, ["Now", "Earlier", "Earliest"]);

        q.restore_history((0..HISTORY * 2).map(|i| song(&format!("Old {i}"))));
        assert_eq!(
            q.history().count(),
            HISTORY,
            "capped as the live history is"
        );
    }

    #[test]
    fn the_history_stops_growing_at_its_cap() {
        // A convenience, not a listening log: unbounded it would grow for
        // the life of the process.
        let mut q = Queue::new(tracks(1), 0);
        for i in 0..HISTORY + 20 {
            let mut t = q.entries()[0].0.clone();
            t.id = TrackId::from(i as u64 + 1000);
            t.title = format!("Played {i}");
            q.remember(&t);
        }
        assert_eq!(q.history().count(), HISTORY);
        assert_eq!(
            q.history().next().map(|t| t.title.as_str()),
            Some(format!("Played {}", HISTORY + 19).as_str()),
            "and the newest survived rather than the oldest"
        );
    }

    #[test]
    fn removing_a_track_ahead_leaves_the_rest_in_order() {
        let mut q = Queue::new(tracks(4), 0);
        assert!(!q.remove(2), "what is playing was not the one removed");

        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert_eq!(titles, ["Track 0", "Track 1", "Track 3"]);
        assert_eq!(
            q.current().map(|t| t.title.as_str()),
            Some("Track 0"),
            "and the cursor did not move"
        );
    }

    #[test]
    fn removing_a_track_behind_keeps_the_cursor_on_what_is_playing() {
        // `at` is a position in the order, so dropping something before it
        // shifts everything down -- forgetting that plays the wrong track.
        let mut q = Queue::new(tracks(4), 0);
        q.next();
        q.next();
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 2"));

        assert!(!q.remove(0), "Track 0 was not playing");
        assert_eq!(
            q.current().map(|t| t.title.as_str()),
            Some("Track 2"),
            "still the same track, one place earlier"
        );
    }

    #[test]
    fn removing_what_is_playing_says_so_and_moves_on() {
        let mut q = Queue::new(tracks(3), 0);
        q.next();
        assert!(q.remove(1), "the playing track went");
        assert_eq!(
            q.current().map(|t| t.title.as_str()),
            Some("Track 2"),
            "whatever followed takes its place"
        );
    }

    #[test]
    fn removing_the_last_track_steps_back_rather_than_off_the_end() {
        let mut q = Queue::new(tracks(2), 0);
        q.next();
        assert!(q.remove(1));
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 0"));
    }

    #[test]
    fn removing_the_only_track_empties_the_queue() {
        let mut q = Queue::new(tracks(1), 0);
        assert!(q.remove(0));
        assert!(q.is_empty(), "nothing left");
        assert!(q.current().is_none(), "and nothing playing");
    }

    #[test]
    fn removing_out_of_range_changes_nothing() {
        let mut q = Queue::new(tracks(2), 0);
        assert!(!q.remove(9));
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn removing_from_a_shuffled_queue_takes_the_track_that_was_shown() {
        // `order` is a permutation, so the position the view drew is not
        // the index into `tracks`. Removing the wrong one is invisible
        // until the queue plays something nobody asked for.
        let mut q = Queue::new(tracks(4), 0);
        q.set_shuffled(true, &mut |n| n - 1);
        let shown: Vec<String> = q.entries().iter().map(|(t, _)| t.title.clone()).collect();

        q.remove(2);
        let after: Vec<String> = q.entries().iter().map(|(t, _)| t.title.clone()).collect();
        let mut expected = shown.clone();
        expected.remove(2);
        assert_eq!(
            after, expected,
            "the one at that position, not at that index"
        );
    }

    #[test]
    fn an_entry_is_small_enough_to_move_as_tracks_are_taken_out_one_by_one() {
        // `take` and `put_back` move every entry behind the one they touch:
        // emptying a shuffled queue of ten thousand moves twenty-five
        // million, some ten gigabytes were the track itself in each.
        let size = std::mem::size_of::<Entry>();
        assert!(size <= 48, "{size} bytes");
    }

    /// The titles in play order, and the one playing.
    fn played_now(q: &Queue) -> (Vec<&str>, Option<&str>) {
        let titles = q.entries().into_iter().map(|(t, _)| t.title.as_str());
        (titles.collect(), q.current().map(|t| t.title.as_str()))
    }

    #[test]
    fn what_was_taken_out_goes_back_where_it_was_the_last_taken_first() {
        // Two played, as in Sonora's own test, then two still to come.
        let mut q = Queue::new(tracks(6), 3);
        let played = vec![q.take(1).expect("Track 1"), q.take(1).expect("Track 2")];
        let coming = vec![q.take(2).expect("Track 4"), q.take(2).expect("Track 5")];
        assert_eq!(
            played_now(&q),
            (vec!["Track 0", "Track 3"], Some("Track 3"))
        );
        q.put_back(coming);
        q.put_back(played);
        let all = [
            "Track 0", "Track 1", "Track 2", "Track 3", "Track 4", "Track 5",
        ];
        assert_eq!(played_now(&q), (all.to_vec(), Some("Track 3")));
    }

    #[test]
    fn a_track_goes_back_among_what_is_to_come_or_what_was_played_as_it_was() {
        // Playback moved past where the next one sat: it is still next.
        let mut q = Queue::new(tracks(4), 0);
        let next = q.take(1).expect("Track 1");
        q.next();
        q.put_back(vec![next]);
        let titles = vec!["Track 0", "Track 2", "Track 1", "Track 3"];
        assert_eq!(played_now(&q), (titles, Some("Track 2")));
        // Gone back past where a played one sat: it is still behind.
        let mut q = Queue::new(tracks(4), 3);
        let heard = q.take(1).expect("Track 1");
        q.previous();
        q.previous();
        q.put_back(vec![heard]);
        let titles = vec!["Track 1", "Track 0", "Track 2", "Track 3"];
        assert_eq!(played_now(&q), (titles, Some("Track 0")));
    }

    #[test]
    fn the_track_taken_out_as_it_played_goes_back_before_what_followed_it() {
        let mut q = Queue::new(tracks(3), 1);
        let playing = q.take(1).expect("Track 1");
        assert!(playing.was_playing());
        q.put_back(vec![playing]);
        let all = vec!["Track 0", "Track 1", "Track 2"];
        assert_eq!(played_now(&q), (all, Some("Track 2")));
        // The last one, which the cursor stepped back from, goes after it.
        let mut q = Queue::new(tracks(2), 1);
        let last = q.take(1).expect("Track 1");
        q.put_back(vec![last]);
        assert_eq!(
            played_now(&q),
            (vec!["Track 0", "Track 1"], Some("Track 0"))
        );
        // And the only one comes back as the queue's.
        let mut q = Queue::new(tracks(1), 0);
        let only = q.take(0).expect("Track 0");
        assert!(q.is_empty() && q.take(0).is_none());
        q.put_back(vec![only]);
        assert_eq!(played_now(&q), (vec!["Track 0"], Some("Track 0")));
    }

    #[test]
    fn a_shuffled_queue_takes_back_the_track_where_it_was_shown_and_stays_shuffled() {
        let mut q = Queue::new(tracks(5), 0);
        q.set_shuffled(true, &mut |_| 0);
        let all = ["Track 0", "Track 1", "Track 2", "Track 3", "Track 4"];
        let shown: Vec<String> = played_now(&q).0.into_iter().map(str::to_owned).collect();
        assert_ne!(shown, all, "shuffled");
        let taken = vec![q.take(3).expect("a track"), q.take(1).expect("another")];
        q.put_back(taken);
        assert_eq!(
            played_now(&q),
            (shown.iter().map(|t| &**t).collect(), Some("Track 0"))
        );
        assert!(q.shuffled());
        // And in the album's own order where it was too.
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(played_now(&q).0, all);
    }

    #[test]
    fn a_track_whose_place_is_gone_goes_back_at_the_end() {
        let mut q = Queue::new(tracks(4), 0);
        let last = q.take(3).expect("Track 3");
        assert!(!q.remove(2));
        q.put_back(vec![last]);
        let titles = vec!["Track 0", "Track 1", "Track 3"];
        assert_eq!(played_now(&q), (titles, Some("Track 0")));
    }

    #[test]
    fn autoplay_added_to_a_finished_queue_is_what_plays_next() {
        // The last resort: the queue ran out before the radio landed, and
        // what it appends has to be reachable with a `next`.
        let mut q = Queue::new(tracks(2), 0);
        q.next();
        assert!(q.next().is_none(), "the queue is finished");

        q.append_autoplay(vec![named("Radio", 50)]);
        assert_eq!(
            q.next().map(|t| t.title.as_str()),
            Some("Radio"),
            "the radio is the next thing to play"
        );
    }

    #[test]
    fn starting_an_album_drops_the_radio_that_trailed_the_last_one() {
        // That radio was picked to follow a track nobody is listening to.
        let mut q = Queue::new(tracks(2), 0);
        q.append_autoplay(vec![named("Radio", 50)]);
        q.start_context(tracks(2), 0, None);

        let titles: Vec<&str> = q.entries().iter().map(|(t, _)| t.title.as_str()).collect();
        assert!(!titles.contains(&"Radio"), "the old radio went: {titles:?}");
    }

    #[test]
    fn a_session_s_queue_is_followed_with_the_rest_of_the_list_and_autoplay_behind_it() {
        let named = |q: &Queue| {
            let entries = q.entries();
            let row = |(t, s): &(&Track, Source)| {
                format!("{}{}", t.title, if *s == Source::User { "*" } else { "" })
            };
            let mut rows: Vec<String> = entries.iter().map(row).collect();
            rows[q.position()] = format!("[{}]", rows[q.position()]);
            rows.join(" ")
        };
        let titled = |n: &str| Track {
            id: TrackId::from(n),
            ..Track::sample(n, "A", Duration::from_secs(1))
        };
        let mut q = Queue::new(["T0", "T1", "T2", "T3", "T4", "T5"].map(titled).to_vec(), 0);
        q.append_autoplay(vec![titled("R")]);
        assert_eq!(named(&q), "[T0] T1 T2 T3 T4 T5 R");
        let session = |names: &[(&str, bool)]| -> Vec<(Track, bool)> {
            let track = |n: &str| Track {
                id: TrackId::from(n),
                ..Track::sample(n, "A", Duration::from_secs(1))
            };
            names.iter().map(|(n, q)| (track(n), *q)).collect()
        };
        // What is to come shared as: one queued by hand, then the list's
        // next two. The rest of the list follows the last of them.
        let t = |n: usize| format!("T{n}");
        let (t1, t2, t3) = (t(1), t(2), t(3));
        let shared = session(&[("X", true), (&t1, false), (&t2, false)]);
        q.follow(None, shared);
        assert_eq!(named(&q), "[T0] X* T1 T2 T3 T4 T5 R");
        // Moved on to the second of what is to come: those before it are
        // behind, or still to come where Sonora kept one queued by hand.
        let now = q.entries()[2].0.clone();
        let mut picked = q.clone();
        let kept = session(&[("X", true), (&t2, false), (&t3, false)]);
        picked.follow(Some((now.clone(), Some(1))), kept);
        assert_eq!(named(&picked), "T0 [T1] X* T2 T3 T4 T5 R");
        // Another one queued by hand does not keep it.
        let mut other = q.clone();
        let kept = session(&[("Z", true), (&t2, false)]);
        other.follow(Some((now.clone(), Some(1))), kept);
        assert_eq!(named(&other), "T0 X* [T1] Z* T2 T3 T4 T5 R");
        q.follow(Some((now, Some(1))), session(&[(&t2, false), (&t3, false)]));
        assert_eq!(named(&q), "T0 X* [T1] T2 T3 T4 T5 R");
        // A song the queue does not have plays after what played. With no
        // list behind it, only what is queued by hand follows it here.
        let mut alone = picked.clone();
        alone.follow(Some((titled("Y"), None)), session(&[("X", true)]));
        assert_eq!(named(&alone), "T0 T1 [Y] X*");
        assert_eq!(alone.uid_at(3), picked.uid_at(2), "the same X");
        // A list may, behind as many of those as a session is told of.
        let mut hidden = picked.clone();
        hidden.follow(
            Some((titled("Y"), None)),
            vec![(titled("H"), true); UPCOMING],
        );
        let rows = named(&hidden);
        assert!(rows.ends_with(" H* T2 T3 T4 T5 R"), "{rows}");
        // The list plays on where nothing of it is shared behind its song.
        picked.follow(Some((titled("T3"), Some(2))), Vec::new());
        assert_eq!(named(&picked), "T0 T1 X* T2 [T3] T4 T5 R");
        q.follow(Some((titled("Y"), None)), session(&[("T4", false)]));
        assert_eq!(named(&q), "T0 X* T1 [Y*] T4 T5 R");
        // What autoplay added stays last, but for S, which a friend put in
        // the list, and R, which a friend plays before going back to Y.
        q.append_autoplay(["S", "U"].map(titled).to_vec());
        q.follow(None, session(&[("T5", false), ("S", false), ("Z", true)]));
        assert_eq!(named(&q), "T0 X* T1 [Y*] T5 S Z* R U");
        q.follow(Some((titled("R"), None)), Vec::new());
        assert_eq!(named(&q), "T0 X* T1 Y* [R] U");
        // The host goes back from there to the list, telling of no radio.
        let mut back = q.clone();
        back.follow(Some((titled("T1"), None)), Vec::new());
        assert_eq!(named(&back), "T0 X* T1 Y* R [T1] U");
        q.follow(Some((titled("Y"), None)), session(&[("R", false)]));
        assert_eq!(named(&q), "T0 X* T1 Y* R [Y*] R U");
        // Another list drops it, from another song or from the one playing.
        for (now, played) in [(Some((titled("V"), None)), "Y* [V*]"), (None, "[Y*]")] {
            let mut q = q.clone();
            q.follow(now, session(&[("W", false)]));
            assert_eq!(named(&q), format!("T0 X* T1 Y* R {played} W"));
        }
        let mut empty = Queue::default();
        empty.set_shuffled(true, &mut |_| 0);
        let first = session(&[("Z", false)]).remove(0).0;
        empty.follow(Some((first, Some(0))), session(&[("W", false)]));
        assert_eq!(named(&empty), "[Z*] W");
        assert!(!empty.shuffled());
    }

    /// A session names nothing it was not told of, and it is told of no
    /// station of this network: that one is not the session's to drop.
    #[test]
    fn a_station_of_this_network_stays_in_a_queue_that_follows_a_session() {
        let station = |name: &str, address: &str| Track {
            id: TrackId(format!("station:{address}")),
            ..Track::sample(name, "", Duration::ZERO)
        };
        let listed = tracks(4);
        let of_list = |rows: &[usize]| -> Vec<(Track, bool)> {
            rows.iter()
                .map(|row| (listed[*row].clone(), false))
                .collect()
        };
        let mut q = Queue::new(listed.clone(), 0);
        let open = station("Open", "http://radio.example/live");
        q.play_next(open.clone());
        q.play_next(station("Home", "http://192.168.1.20:8000/live"));
        q.append_autoplay(vec![Track {
            id: TrackId::from("found"),
            ..Track::sample("Found", "A", Duration::from_secs(1))
        }]);
        assert_eq!(rows(&q), ["0", "Open+", "Home+", "1", "2", "3", "Found~"]);
        // What a member shares back: all it was told of, in another order.
        let mut shared = of_list(&[1, 2]);
        shared.push((open, true));
        q.follow(None, shared);
        assert_eq!(rows(&q), ["0", "1", "2", "Open+", "3", "Home+", "Found~"]);
        // The session moves on to its second: the station is not counted.
        q.follow(Some((listed[2].clone(), Some(1))), Vec::new());
        assert_eq!(rows(&q), ["0", "1", "2", "3", "Home+", "Found~"]);
        assert_eq!(q.position(), 2);
        // Another list drops what autoplay found, and not the station.
        let other = Track {
            id: TrackId::from("other"),
            ..Track::sample("Other", "A", Duration::from_secs(1))
        };
        q.follow(Some((other.clone(), None)), vec![(other, false)]);
        let left = rows(&q);
        assert!(
            left.ends_with(&["Other".into(), "Home+".into()]),
            "{left:?}"
        );
    }

    #[test]
    fn a_song_still_to_come_is_the_same_one_wherever_a_session_s_queue_moves_it() {
        let song = |title: &str| {
            let (name, by_hand) = (title.trim_end_matches(['+', '~']), title.ends_with('+'));
            (named(name, name.as_bytes()[0].into()), by_hand)
        };
        let songs = |titles: &str| titles.split(' ').map(song).collect();
        // What is to come after A, what a session then shares of it, and
        // what is to come then: each song with the row it had, unless it is
        // a new one.
        let cases = [
            // One of two copies taken out: the one queued by hand, the
            // list's, the first of two in the list or of two by hand.
            ("X+ B X C", "B X C", "B2 X3 C4"),
            ("X+ B X C", "X+ B C", "X+1 B2 C4"),
            ("B C B D", "C B", "C2 B3 D4"),
            ("X+ Y+ X+ B", "Y+ X+ B", "Y+2 X+3 B4"),
            // Moved to the top, or to the end of what is shared: one queued
            // by hand, and one the list has again further on.
            ("B X C", "X+ B C", "X+2 B1 C3"),
            ("X+ B C D", "B C X", "B2 C3 X1 D4"),
            ("B C D B", "C B", "C2 B1 D3 B4"),
            // Queued by hand as well, out of what is shared or from further
            // down the list, which keeps its own.
            ("B X C", "X+ B X C", "X+ B1 X2 C3"),
            ("B C X", "X+ B C", "X+ B1 C2 X3"),
            // The last one shared has a copy above it, in the list or queued
            // by hand: only what is past it stays behind.
            ("B C B D", "B C B", "B1 C2 B3 D4"),
            ("X+ B X C", "X+ Y+ B X", "X+1 Y+ B2 X3 C4"),
            // Another list, with nothing of this one behind it, nor of the
            // songs autoplay added where one of them opens it.
            ("B C", "Y Z", "Y Z"),
            ("B C~ D~", "C Y", "C Y"),
            // What autoplay added, behind a song queued by hand and one put
            // last in the list.
            ("B C~ D~", "B X+", "B1 X+ C~2 D~3"),
            ("B C~ D~", "B X", "B1 X C~2 D~3"),
            // One of them queued by hand, or put last in the list, in place
            // of the song that was, or alone.
            ("B C~ D~", "D+ B", "D+3 B1 C~2"),
            ("B C D~ E~", "B E", "B1 E4 D~3"),
            ("X+ C~ D~", "D", "D3 C~2"),
        ];
        for (before, shared, after) in cases {
            let mut q = Queue::default();
            let (found, queued): (Vec<&str>, Vec<&str>) =
                before.split(' ').partition(|title| title.ends_with('~'));
            q.follow(Some((named("A", 0), None)), songs(&queued.join(" ")));
            q.append_autoplay(found.into_iter().map(|title| song(title).0).collect());
            let had: Vec<_> = (0..q.len()).map(|row| q.uid_at(row)).collect();
            q.follow(None, songs(shared));
            let row = |(row, title): (usize, String)| {
                let was = had.iter().position(|uid| *uid == q.uid_at(row));
                title + &was.map(|was| was.to_string()).unwrap_or_default()
            };
            let now: Vec<String> = rows(&q).into_iter().enumerate().map(row).collect();
            assert_eq!(now[1..].join(" "), after, "{before}, shared as {shared}");
        }
    }

    fn tracks(n: usize) -> Vec<Track> {
        (0..n)
            .map(|i| {
                let mut t =
                    Track::sample(&format!("Track {i}"), "An Artist", Duration::from_secs(100));
                t.id = TrackId::from(i as u64);
                t
            })
            .collect()
    }

    /// Ten songs of the playlist "p", shuffled into the order they have,
    /// the first playing, with smart shuffle on.
    fn smart(n: usize) -> Queue {
        let mut q = Queue::default();
        let from = Context::Collection(Collection::Playlist("p".into()));
        q.start_context(tracks(n), 0, Some(Origin { from, whole: true }));
        q.set_shuffled(true, &mut |bound| bound - 1);
        q.set_smart(true);
        q
    }

    /// The queue's rows, the songs smart shuffle mixed in starred.
    fn mixed(q: &Queue) -> Vec<String> {
        let star = |(row, title): (usize, String)| match q.recommended_at(row) {
            true => format!("{title}*"),
            false => title,
        };
        rows(q).into_iter().enumerate().map(star).collect()
    }

    fn found(names: &[&str]) -> Vec<Track> {
        // Named by its letter, so that two answers bring different songs.
        let named = |name: &&str| named(name, 100 + u64::from(name.as_bytes()[0]));
        names.iter().map(named).collect()
    }

    #[test]
    fn smart_shuffle_asks_for_songs_for_a_shuffled_playlist_one_ask_at_a_time() {
        let mut q = smart(10);
        let draw = q.draw().expect("asks");
        assert_eq!(draw.mixed, Mixed::Playlist("p".into()));
        assert_eq!(draw.from, smart::Source::Provider);
        assert_eq!(q.draw(), None, "the first is still out");

        // The queue put back holds none of that answer's songs: it is not
        // waited for.
        q.play_last(named("By hand", 50));
        assert!(q.reset(&mut |_| 0));
        assert!(q.draw().is_some());

        // Not with plain shuffle, nor with shuffle off.
        let mut plain = smart(10);
        plain.set_smart(false);
        assert_eq!(plain.draw(), None);
        let mut unshuffled = smart(10);
        unshuffled.set_shuffled(false, &mut |_| 0);
        assert!(!unshuffled.smart(), "smart shuffle goes with shuffle");
        assert_eq!(unshuffled.draw(), None);
        // Nor for an album, where it stays on for the next playlist.
        let mut album = smart(10);
        let from = Context::Collection(Collection::Album("a".into()));
        let origin = Some(Origin { from, whole: true });
        album.start_context_shuffled(tracks(10), 0, origin, &mut |bound| bound - 1);
        assert!(album.smart() && !album.mixes());
        assert_eq!(album.draw(), None);
        // Nor with fewer than three of the list's songs to come.
        assert_eq!(smart(3).draw(), None);
        assert!(smart(4).draw().is_some());
        // Nor over a playlist started in its own order.
        let mut ordered = smart(10);
        let from = Context::Collection(Collection::Playlist("p".into()));
        ordered.start_context(tracks(10), 0, Some(Origin { from, whole: true }));
        assert_eq!(ordered.draw(), None);
        // What the service's songs leave behind keeps it on, as shuffle.
        assert!(smart(4).emptied().smart());
    }

    #[test]
    fn the_saved_songs_are_named_to_the_service_by_the_songs_queued() {
        let mut q = Queue::default();
        let from = Context::Collection(Collection::Saved);
        q.start_context(tracks(4), 0, Some(Origin { from, whole: true }));
        q.set_shuffled(true, &mut |bound| bound - 1);
        q.set_smart(true);
        q.play_next(named("By hand", 50));
        let ids = ["0", "1", "2", "3"].map(String::from).to_vec();
        assert_eq!(q.draw().map(|draw| draw.mixed), Some(Mixed::Songs(ids)));
    }

    #[test]
    fn a_recommended_song_follows_every_third_song_of_the_list() {
        let mut q = smart(11);
        let draw = q.draw().expect("asks");
        q.recommend(draw.round, found(&["A", "B", "C", "D"]), None);
        assert_eq!(
            mixed(&q),
            ["0", "1", "2", "3", "A*", "4", "5", "6", "B*", "7", "8", "9", "C*", "10"],
            "and the one there is no room for is dropped"
        );
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 0"));
        // A service's player is told which ones were mixed in.
        let told = q.shared(|_| true).queue.upcoming;
        let starred: Vec<&str> = (told.iter().filter(|t| t.recommended))
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(starred, ["165", "166", "167"]);
        // They reach twelve songs ahead: enough, whatever follows them.
        assert_eq!(q.draw(), None);
        let mut long = smart(20);
        let draw = long.draw().expect("asks");
        long.recommend(draw.round, found(&["A", "B", "C"]), None);
        assert!(long.recommended_at(12));
        assert_eq!(long.draw(), None);
        long.next();
        assert!(long.draw().is_some(), "eleven is not");
        // Shuffle off, the list is as it was, in its order.
        q.next();
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(
            mixed(&q),
            (0..11).map(|i| i.to_string()).collect::<Vec<_>>()
        );
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 1"));
    }

    #[test]
    fn more_are_asked_for_from_where_the_last_left_off_and_follow_those_mixed_in() {
        let mut list = tracks(12);
        list[8].unavailable = true;
        let mut q = Queue::default();
        let from = Context::Collection(Collection::Playlist("p".into()));
        q.start_context(list, 0, Some(Origin { from, whole: true }));
        q.set_shuffled(true, &mut |bound| bound - 1);
        q.set_smart(true);
        q.play_next(named("By hand", 50));
        let draw = q.draw().expect("asks");
        let next = Some(smart::Source::Radio(None));
        // One queued, one heard and one named twice: only "A" is new.
        q.remember(&named("Heard", 40));
        let answer = vec![
            named("Track 5", 5),
            named("Heard", 40),
            named("A", 60),
            named("A", 60),
        ];
        q.recommend(draw.round, answer, next.clone());
        // The one queued by hand does not count among the three.
        assert_eq!(mixed(&q)[..6], ["0", "By hand+", "1", "2", "3", "A*"]);

        let draw = q.draw().expect("one song does not reach far enough");
        assert_eq!(Some(draw.from), next);
        q.recommend(draw.round, found(&["B", "C", "D"]), None);
        assert_eq!(
            mixed(&q)[5..],
            ["A*", "4", "5", "6", "B*", "7", "8", "9", "10", "C*", "11"],
            "nor does the ninth song, which cannot play"
        );
    }

    #[test]
    fn the_songs_mixed_in_leave_with_smart_shuffle_but_for_the_one_playing() {
        let mut q = smart(12);
        let draw = q.draw().expect("asks");
        q.recommend(draw.round, found(&["A"]), None);
        q.jump_to(4);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("A"));
        let draw = q.draw().expect("asks for more");
        let next = Some(smart::Source::Radio(None));
        q.recommend(draw.round, found(&["B"]), next);
        assert_eq!(mixed(&q)[4..9], ["A*", "4", "5", "6", "B*"]);
        let late = q.draw().expect("and more");
        q.set_smart(false);
        let mut left: Vec<String> = (0..12).map(|i| i.to_string()).collect();
        left.insert(4, "A*".into());
        assert_eq!(mixed(&q), left);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("A"));
        assert!(q.shuffled(), "plain shuffle is left");
        // What was on its way is for a queue that mixes no longer.
        q.set_smart(true);
        q.recommend(late.round, found(&["C"]), None);
        assert_eq!(mixed(&q).len(), 13);
        let again = q.draw().expect("asks again");
        assert_eq!(again.from, smart::Source::Provider, "from the start");
        // Shuffle off as it plays, the playlist goes on after its last song
        // played, and a service's player is told the playlist plays.
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(mixed(&q)[..6], ["0", "1", "2", "3", "A*", "4"]);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("A"));
        let within = Some(Collection::Playlist("p".into()));
        assert_eq!(q.shared(|_| true).within, within);
        // Once it has played it is gone, whichever way the queue moves.
        for step in [Queue::next, Queue::previous] {
            let mut q = q.clone();
            q.repeat = Repeat::All;
            step(&mut q);
            let left: Vec<String> = (0..12).map(|i| i.to_string()).collect();
            assert_eq!(mixed(&q), left);
        }
        assert_eq!(q.next().map(|t| t.title.as_str()), Some("Track 4"));
        // Nor does it play on behind a plain shuffle.
        let mut plain = smart(12);
        let draw = plain.draw().expect("asks");
        plain.recommend(draw.round, found(&["A"]), None);
        plain.jump_to(4);
        plain.set_smart(false);
        plain.set_shuffled(false, &mut |_| 0);
        plain.jump_to(3);
        assert_eq!(plain.current().map(|t| t.title.as_str()), Some("Track 3"));
        assert_eq!(plain.len(), 12);
    }

    #[test]
    fn repeat_starting_the_playlist_again_has_other_songs_mixed_in() {
        let mut q = smart(5);
        q.repeat = Repeat::All;
        let draw = q.draw().expect("asks");
        q.recommend(draw.round, found(&["A"]), Some(smart::Source::Radio(None)));
        while q.position() < 5 {
            q.next();
        }
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 4"));
        assert_eq!(q.next().map(|t| t.title.as_str()), Some("Track 0"));
        // Shuffled anew behind the first.
        let mut songs = mixed(&q);
        songs[1..].sort_unstable();
        assert_eq!(songs, ["0", "1", "2", "3", "4"]);
        let again = q.draw().expect("asks again");
        assert_eq!(again.from, smart::Source::Provider);
        assert_ne!(again.round, draw.round);
    }

    #[test]
    fn a_song_mixed_in_and_then_queued_by_hand_outlives_smart_shuffle() {
        let mut q = smart(8);
        let draw = q.draw().expect("asks");
        q.recommend(draw.round, found(&["A"]), None);
        q.play_next(named("By hand", 50));
        assert_eq!(mixed(&q)[..6], ["0", "By hand+", "1", "2", "3", "A*"]);
        // Moved up beside the one queued by hand, it is queued by hand.
        assert_eq!(q.move_rows(&[5], 2), Some(2));
        assert_eq!(mixed(&q)[..3], ["0", "By hand+", "A+*"]);
        q.set_shuffled(false, &mut |_| 0);
        assert!(mixed(&q).contains(&"A+*".to_owned()), "{:?}", mixed(&q));
        assert_eq!(q.len(), 10);
    }

    #[test]
    fn a_song_mixed_in_and_taken_out_goes_back_only_while_smart_shuffle_is_on() {
        let mut q = smart(8);
        let draw = q.draw().expect("asks");
        q.recommend(draw.round, found(&["A"]), None);
        let taken = vec![q.take(4).expect("the song mixed in")];
        q.put_back(taken.clone());
        assert_eq!(mixed(&q)[3..6], ["3", "A*", "4"]);
        // A song of the playlist taken out before others were mixed in
        // goes back to its place in the playlist.
        let mut q = smart(8);
        let song = vec![q.take(5).expect("the sixth song")];
        let draw = q.draw().expect("asks");
        q.recommend(draw.round, found(&["A"]), None);
        q.put_back(song);
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(mixed(&q), (0..8).map(|i| i.to_string()).collect::<Vec<_>>());
        // Smart shuffle off, the one mixed in stays out.
        q.put_back(taken);
        assert_eq!(q.len(), 8);
    }

    #[test]
    fn a_session_s_order_takes_none_of_the_songs_smart_shuffle_asked_for() {
        let mut q = smart(8);
        let late = q.draw().expect("asks");
        q.follow(None, vec![(named("Track 1", 1), false)]);
        assert!(!q.smart() && !q.shuffled());
        q.recommend(late.round, found(&["A"]), None);
        assert!(mixed(&q).iter().all(|row| !row.ends_with('*')));
    }

    #[test]
    fn a_new_list_takes_none_of_the_songs_found_for_the_one_before() {
        let mut q = smart(8);
        let late = q.draw().expect("asks");
        let from = Context::Collection(Collection::Playlist("other".into()));
        let origin = Some(Origin { from, whole: true });
        q.start_context_shuffled(tracks(8), 0, origin, &mut |bound| bound - 1);
        q.recommend(late.round, found(&["A"]), None);
        assert_eq!(mixed(&q).len(), 8);
        // Nor does it wait for the next song as that ask fails.
        q.draw_failed(late.round);
        let draw = q.draw().expect("asks for the new one");
        assert_eq!(draw.mixed, Mixed::Playlist("other".into()));
    }

    #[test]
    fn recommendations_that_did_not_come_are_asked_for_again_with_the_next_song() {
        let mut q = smart(8);
        let draw = q.draw().expect("asks");
        q.draw_failed(draw.round);
        assert_eq!(q.draw(), None, "not at once");
        q.next();
        assert!(q.draw().is_some());
    }

    #[test]
    fn a_service_with_nothing_left_to_recommend_is_asked_no_more() {
        let mut q = smart(8);
        // It brought some and ran out, started over and brought nothing.
        for answer in [found(&["A"]), vec![]] {
            let draw = q.draw().expect("asks");
            q.recommend(draw.round, answer, None);
        }
        assert_eq!(q.draw(), None);
    }

    /// A deterministic stand-in for a random number source.
    fn fixed(values: Vec<usize>) -> impl FnMut(usize) -> usize {
        let mut it = values.into_iter();
        move |bound| it.next().unwrap_or(0).min(bound.saturating_sub(1))
    }

    #[test]
    fn playing_a_track_queues_the_list_it_came_from() {
        // The point of the queue: an album played from its third track goes
        // on to the fourth rather than stopping.
        let q = Queue::new(tracks(5), 2);
        assert_eq!(q.current().unwrap().title, "Track 2");
        assert_eq!(q.len(), 5, "the whole list is queued, not just one track");
    }

    #[test]
    fn next_runs_to_the_end_and_then_stops() {
        let mut q = Queue::new(tracks(3), 0);
        assert_eq!(q.next().unwrap().title, "Track 1");
        assert_eq!(q.next().unwrap().title, "Track 2");
        assert!(q.next().is_none(), "the queue is finished");
    }

    #[test]
    fn previous_stops_at_the_first_track() {
        let mut q = Queue::new(tracks(3), 1);
        assert_eq!(q.previous().unwrap().title, "Track 0");
        assert!(q.previous().is_none(), "there is nothing before the first");
    }

    #[test]
    fn repeat_all_wraps_at_both_ends() {
        let mut q = Queue::new(tracks(3), 2);
        q.repeat = Repeat::All;
        assert_eq!(
            q.next().unwrap().title,
            "Track 0",
            "past the end is the start"
        );
        assert_eq!(
            q.previous().unwrap().title,
            "Track 2",
            "and before the start is the end"
        );
    }

    #[test]
    fn repeat_one_holds_a_track_that_ends_but_not_the_next_button() {
        // The mode is about a track finishing on its own. Pressing next on a
        // repeating track that would not move is a button that does nothing.
        let mut q = Queue::new(tracks(3), 0);
        q.repeat = Repeat::One;
        assert_eq!(
            q.advance().unwrap().title,
            "Track 0",
            "a track that ends plays again"
        );
        assert_eq!(
            q.next().unwrap().title,
            "Track 1",
            "but next still moves on"
        );
    }

    #[test]
    fn a_finished_queue_advances_to_nothing() {
        let mut q = Queue::new(tracks(1), 0);
        assert!(q.advance().is_none(), "one track, no repeat, nothing after");
    }

    #[test]
    fn shuffle_keeps_the_track_that_is_playing() {
        // Turning shuffle on mid-track must not jump to something else.
        let mut q = Queue::new(tracks(5), 3);
        let before = q.current().unwrap().id.clone();
        q.set_shuffled(true, &mut fixed(vec![0, 1, 0, 1]));
        assert_eq!(q.current().unwrap().id, before, "still on the same track");
        assert!(q.shuffled());
    }

    #[test]
    fn turning_shuffle_off_restores_the_order_it_was_queued_in() {
        // Shuffling the list in place would lose the original order, so
        // there would be nothing to go back to.
        let mut q = Queue::new(tracks(5), 0);
        q.set_shuffled(true, &mut fixed(vec![3, 2, 1, 0]));
        q.set_shuffled(false, &mut fixed(vec![]));

        let titles: Vec<String> = (0..5)
            .map(|_| {
                let t = q.current().unwrap().title.clone();
                q.next();
                t
            })
            .collect();
        assert_eq!(
            titles,
            vec!["Track 0", "Track 1", "Track 2", "Track 3", "Track 4"],
            "back in the order it was queued"
        );
    }

    /// Every track `q` plays from the one it is on to its end, sorted.
    fn played_out(mut q: Queue) -> Vec<String> {
        let mut seen: Vec<String> = vec![q.current().unwrap().id.0.clone()];
        while let Some(t) = q.next() {
            seen.push(t.id.0.clone());
        }
        seen.sort_unstable();
        seen
    }

    /// `q` on its next track, which starts.
    fn play_on(q: &mut Queue) {
        let track = q.next().cloned().expect("a next track");
        q.remember(&track);
    }

    /// An album on its second track, then four queued by hand, on the first
    /// of these.
    fn queued_over_an_album() -> Queue {
        let mut q = Queue::new(tracks(4), 0);
        play_on(&mut q);
        let by_hand = ["A", "B", "C", "D"].into_iter().zip(50..);
        q.play_next_all(by_hand.map(|(title, id)| named(title, id)).collect());
        play_on(&mut q);
        q
    }

    #[test]
    fn shuffle_moves_only_what_is_to_come_and_turned_off_puts_it_back() {
        let mut q = queued_over_an_album();
        q.play_last(named("Last", 60));
        let before = rows(&q);
        assert_eq!(
            before,
            ["0", "1", "A+", "B+", "C+", "D+", "2", "3", "Last+"]
        );
        for _ in 0..3 {
            q.set_shuffled(true, &mut |_| 0);
            let shuffled = rows(&q);
            assert_eq!(shuffled[..3], before[..3], "what has played stays");
            assert_ne!(shuffled[3..], before[3..]);
            assert_eq!(q.position(), 2);
            q.set_shuffled(false, &mut |_| 0);
            assert_eq!(rows(&q), before);
            assert_eq!(q.position(), 2);
        }
    }

    #[test]
    fn a_track_played_under_shuffle_does_not_come_again_once_it_is_off() {
        let mut q = queued_over_an_album();
        q.set_shuffled(true, &mut |_| 0);
        assert_eq!(rows(&q)[3..], ["C+", "D+", "2", "3", "B+"]);
        while q.current().unwrap().title != "Track 2" {
            play_on(&mut q);
        }
        q.set_shuffled(false, &mut |_| 0);
        let left = ["0", "1", "A+", "C+", "D+", "2", "B+", "3"];
        assert_eq!(rows(&q), left);
        assert_eq!(q.current().unwrap().title, "Track 2");
    }

    #[test]
    fn a_track_jumped_over_under_shuffle_takes_none_of_the_list_with_it() {
        let mut q = Queue::new(tracks(6), 0);
        q.set_shuffled(true, &mut fixed(vec![0, 1, 2, 3]));
        // On the last of the list, which never starts, then past it.
        assert_eq!(q.next().map(|t| t.title.as_str()), Some("Track 5"));
        q.play_next(named("By hand", 50));
        play_on(&mut q);
        assert_eq!(rows(&q)[..3], ["0", "5", "By hand+"]);
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(rows(&q)[3..], ["1", "2", "3", "4"]);
    }

    #[test]
    fn a_list_the_listener_ordered_after_a_shuffle_is_repeated_in_their_order() {
        let mut q = Queue::new(tracks(6), 3);
        q.repeat = Repeat::All;
        q.set_shuffled(true, &mut |_| 0);
        q.set_shuffled(false, &mut |_| 0);
        q.play_next_all(vec![named("A", 50), named("B", 51)]);
        q.set_shuffled(true, &mut |_| 0);
        play_on(&mut q);
        q.set_shuffled(false, &mut |_| 0);
        q.move_rows(&[q.len() - 1], q.position() + 1);
        let ordered = rows(&q);
        while q.next().is_some() && q.position() > 0 {}
        assert_eq!(rows(&q), ordered);
    }

    #[test]
    fn a_list_repeated_after_a_shuffle_starts_again_in_the_order_it_was_queued_in() {
        let from = Context::Collection(Collection::Playlist("p".into()));
        let within = Some(Collection::Playlist("p".into()));
        let mut q = Queue::default();
        q.start_context(tracks(6), 3, Some(Origin { from, whole: true }));
        q.repeat = Repeat::All;
        // On 3, then 0, and out of it: 1, 2, 4 and 5 are left.
        q.set_shuffled(true, &mut |_| 0);
        assert_eq!(q.next().map(|t| t.title.clone()), Some("Track 5".into()));
        q.set_shuffled(false, &mut |_| 0);
        let last = q.current().cloned().expect("a track");
        assert_eq!(last.title, "Track 5");
        assert_eq!(rows(&q), ["4", "0", "1", "2", "3", "5"]);
        assert_eq!(q.shared(|_| true).within, within, "it goes on as listed");
        // The one fetched ahead is the one that plays.
        assert_eq!(q.upcoming().map(|t| t.title.as_str()), Some("Track 0"));
        assert_eq!(q.next().map(|t| t.title.as_str()), Some("Track 0"));
        assert_eq!(rows(&q), ["0", "1", "2", "3", "4", "5"]);
        assert_eq!(q.position(), 0);
    }

    #[test]
    fn a_service_is_told_no_playlist_that_would_play_a_track_of_it_twice() {
        let from = Context::Collection(Collection::Playlist("p".into()));
        let mut q = Queue::default();
        q.start_context(tracks(6), 0, Some(Origin { from, whole: true }));
        q.set_shuffled(true, &mut fixed(vec![0, 1, 2, 3]));
        play_on(&mut q);
        play_on(&mut q);
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(rows(&q), ["1", "2", "3", "0", "5", "4"][..].to_vec());
        assert_eq!(q.shared(|_| true).within, None, "5 has played");
    }

    #[test]
    fn a_shuffled_queue_repeated_is_shuffled_whole_though_shuffle_came_near_its_end() {
        let mut q = Queue::new(tracks(40), 38);
        q.repeat = Repeat::All;
        q.set_shuffled(true, &mut |_| 0);
        assert_eq!(rows(&q)[..39], rows(&Queue::new(tracks(39), 0))[..]);
        q.next();
        let first = q.upcoming().cloned().expect("it repeats");
        assert_eq!(q.next().map(|t| t.id.clone()), Some(first.id));
        assert_eq!(q.position(), 0);
        assert_ne!(rows(&q), rows(&Queue::new(tracks(40), 0)));
        assert_eq!(q.len(), 40);
        q.repeat = Repeat::Off;
        assert_eq!(played_out(q).len(), 40);
    }

    #[test]
    fn a_shuffled_list_goes_on_after_the_track_playing_and_is_shuffled_whole_again() {
        let mut q = Queue::default();
        q.start_context_shuffled(tracks(6), 3, None, &mut |_| 0);
        assert_eq!(q.remaining(), 5);
        q.set_shuffled(false, &mut |_| 0);
        let ahead = |q: &Queue| q.coming().map(|t| t.title.clone()).collect::<Vec<_>>();
        assert_eq!(ahead(&q), ["Track 4", "Track 5"]);
        // Those it passed over are heard with the next shuffle, a start of
        // the app between the two or not.
        let dir = std::env::temp_dir().join(format!("sonora-tui-passed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let path = dir.join("queue.json");
        q.save(
            &path,
            "me",
            std::time::Duration::ZERO,
            &CoverKeys::default(),
        );
        let mut again = Queue::default();
        assert!(again.restore(&path, "me", &CoverKeys::default()).is_some());
        let _ = std::fs::remove_dir_all(dir);
        for mut q in [q, again] {
            q.set_shuffled(true, &mut |_| 0);
            assert_eq!(q.remaining(), 5);
            q.set_shuffled(false, &mut |_| 0);
            assert_eq!(ahead(&q), ["Track 4", "Track 5"]);
            // One gone back to since has played, and comes no more.
            let back = q.jump_to(1).cloned().expect("a track passed over");
            q.remember(&back);
            q.jump_to(3);
            q.set_shuffled(true, &mut |_| 0);
            assert_eq!(q.remaining(), 4, "all but {}", back.title);
        }
    }

    #[test]
    fn shuffle_still_reaches_every_track_exactly_once() {
        // A shuffle that drops or repeats a track is worse than none. What
        // is before the track playing stays there, unless the list is
        // started shuffled: one left before it would never play.
        for start in 0..6 {
            let mut q = Queue::new(tracks(6), start);
            q.set_shuffled(true, &mut fixed(vec![4, 0, 2, 1, 0]));
            let ahead: Vec<String> = (start..6).map(|i| i.to_string()).collect();
            assert_eq!(played_out(q), ahead, "from track {start}");
            let mut q = Queue::default();
            q.start_context_shuffled(tracks(6), start, None, &mut fixed(vec![4, 0, 2, 1, 0]));
            assert_eq!(q.current().unwrap().id.0, start.to_string());
            assert_eq!(played_out(q), ["0", "1", "2", "3", "4", "5"]);
        }
    }

    #[test]
    fn a_track_queued_by_hand_goes_into_a_shuffled_order_and_leaves_the_rest_of_it_to_come() {
        let mut q = Queue::new(tracks(6), 0);
        q.set_shuffled(true, &mut fixed(vec![0, 1, 2, 3, 0]));
        q.next();
        q.next();
        assert_eq!(rows(&q), ["0", "5", "4", "3", "2", "1"]);
        q.play_next(named("Next", 90));
        q.play_next(named("Then", 91));
        q.play_last(named("Last", 92));
        let shuffled = ["0", "5", "4", "Next+", "Then+", "3", "2", "1", "Last+"];
        assert_eq!(rows(&q), shuffled);
        assert!(q.shuffled());
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 4"));
        // Out of shuffle too, behind the track they were put behind: the
        // album has gone past the first ones, which did not play.
        q.set_shuffled(false, &mut fixed(vec![]));
        let queued = ["1", "2", "3", "0", "5", "4", "Next+", "Then+", "Last+"];
        assert_eq!(rows(&q), queued);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 4"));
    }

    #[test]
    fn an_empty_queue_does_nothing_rather_than_panicking() {
        let mut q = Queue::new(Vec::new(), 0);
        assert!(q.is_empty());
        assert!(q.current().is_none());
        assert!(q.next().is_none());
        assert!(q.previous().is_none());
        assert!(q.advance().is_none());
    }

    #[test]
    fn an_empty_queue_survives_every_mode() {
        // Repeat-all wraps `previous` to the last track, which on an empty
        // queue is one before the first. Nothing walked that path.
        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            let mut q = Queue::new(Vec::new(), 0);
            q.repeat = repeat;
            assert!(q.previous().is_none(), "previous with {repeat:?}");
            assert!(q.next().is_none(), "next with {repeat:?}");
            assert!(q.advance().is_none(), "advance with {repeat:?}");
            // And the position stayed sane: wrapping past zero leaves an
            // index no later track could ever be at.
            assert_eq!(q.at, 0, "the position after {repeat:?}");
        }
    }

    #[test]
    fn starting_past_the_end_of_an_empty_queue_is_the_start_of_nothing() {
        // `start.min(len - 1)` on an empty queue subtracts below zero;
        // wrapping there gives an enormous index and `current` reads past
        // the end of the order.
        let q = Queue::new(Vec::new(), 5);
        assert!(q.current().is_none(), "there is nothing to be at");
        // `current` reads with `get`, so a wrapped index is `None` all the
        // same — the position itself is what must not be enormous, or the
        // first track queued after this lands unreachable.
        assert_eq!(q.at, 0, "the position is the start, not a wrapped one");
    }

    #[test]
    fn a_shuffle_can_reach_every_position() {
        // Fisher-Yates swaps each element with one at or below it, so the
        // range passed to the source of randomness is `i + 1` — one short
        // and the first element never moves; one long and it indexes past
        // the end.
        let tracks: Vec<Track> = (0..8)
            .map(|i| Track::sample(&format!("T{i}"), "An Artist", Duration::from_secs(1)))
            .collect();
        let mut q = Queue::new(tracks, 0);

        // A source that always picks the top of the range: every element
        // swaps with itself, so the order is unchanged and nothing is out
        // of bounds.
        q.set_shuffled(true, &mut |n| n - 1);
        assert_eq!(
            q.order,
            (0..8).collect::<Vec<_>>(),
            "each swapped with itself"
        );

        // And one that always picks the bottom: every element swaps with
        // the first, which reaches position zero.
        q.set_shuffled(false, &mut |_| 0);
        q.set_shuffled(true, &mut |_| 0);
        assert_ne!(q.order, (0..8).collect::<Vec<_>>(), "the order moved");
        assert_eq!(q.order.len(), 8, "and kept every track");
    }

    #[test]
    fn a_start_past_the_end_lands_on_the_last_track() {
        let q = Queue::new(tracks(3), 99);
        assert_eq!(q.current().unwrap().title, "Track 2");
    }

    #[test]
    fn the_clock_shuffle_stays_inside_its_bound() {
        // An index past the end would panic on the swap.
        let mut rng = clock_rng();
        for bound in 1..50usize {
            let v = rng(bound);
            assert!(v < bound, "{v} is not below {bound}");
        }
        assert_eq!(rng(0), 0, "a zero bound is not a division by zero");
    }

    #[test]
    fn the_clock_shuffle_actually_mixes() {
        // A source that returns the same value every time would leave the
        // order untouched and shuffle would do nothing.
        let mut rng = clock_rng();
        let values: Vec<usize> = (0..20).map(|_| rng(100)).collect();
        assert!(
            values.iter().any(|v| *v != values[0]),
            "every draw came back the same: {values:?}"
        );
    }

    #[test]
    fn the_repeat_button_cycles_the_three_modes() {
        assert_eq!(Repeat::Off.cycle(), Repeat::All);
        assert_eq!(Repeat::All.cycle(), Repeat::One);
        assert_eq!(Repeat::One.cycle(), Repeat::Off, "and back round");
    }

    /// The queue's rows as its list shows them: each title, `Track 3`
    /// as `3`, with `+` where it was asked for by hand and `~` where
    /// autoplay found it.
    fn rows(q: &Queue) -> Vec<String> {
        let mark = |source| match source {
            Source::User => "+",
            Source::Context => "",
            Source::Autoplay => "~",
        };
        let row = |(track, source): &(&Track, Source)| {
            let title = track.title.strip_prefix("Track ").unwrap_or(&track.title);
            format!("{title}{}", mark(*source))
        };
        q.entries().iter().map(row).collect()
    }

    #[test]
    fn rows_to_come_move_together_in_the_order_they_had() {
        let mut q = Queue::new(tracks(6), 0);
        // The second and the fourth, to before the last.
        assert_eq!(q.move_rows(&[3, 1], 5), Some(3));
        assert_eq!(rows(&q), ["0", "2", "4", "1", "3", "5"]);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 0"));
        // What plays next is what the list shows next.
        assert_eq!(q.next().map(|t| t.title.as_str()), Some("Track 2"));
        // Where they are already, nothing moves.
        assert_eq!(q.move_rows(&[3, 4], 5), None);
        assert_eq!(q.move_rows(&[9], 2), None, "no such row");
    }

    #[test]
    fn what_plays_and_what_was_played_stay_where_they_are() {
        let mut q = Queue::new(tracks(5), 2);
        assert_eq!(q.move_rows(&[0, 2], 5), None, "neither is to come");
        // A row to come goes no further up than right after what plays.
        assert_eq!(q.move_rows(&[4], 0), Some(3));
        assert_eq!(rows(&q), ["0", "1", "2", "4+", "3"]);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("Track 2"));
    }

    #[test]
    fn a_run_landing_in_the_stretch_asked_for_by_hand_or_right_after_it_joins_it() {
        let mut q = Queue::new(tracks(4), 0);
        q.play_next(named("Hand", 9));
        assert_eq!(rows(&q), ["0", "Hand+", "1", "2", "3"]);
        assert_eq!(q.move_rows(&[3, 4], 2), Some(2));
        assert_eq!(rows(&q), ["0", "Hand+", "2+", "3+", "1"]);
        // One moved out of it is the album's again.
        assert_eq!(q.move_rows(&[1], 5), Some(4));
        assert_eq!(rows(&q), ["0", "2+", "3+", "1", "Hand"]);
        // With none asked for by hand, the top of what is to come is where
        // one starts.
        let mut q = Queue::new(tracks(3), 0);
        assert_eq!(q.move_rows(&[2], 1), Some(1));
        assert_eq!(rows(&q), ["0", "2+", "1"]);
        // And a track put next by hand goes after it, not before.
        q.play_next(named("Hand", 9));
        assert_eq!(rows(&q), ["0", "2+", "Hand+", "1"]);
    }

    #[test]
    fn the_stretch_asked_for_by_hand_is_where_it_is_not_only_right_after_what_plays() {
        // Asked for last, they wait behind the album.
        let mut q = Queue::new(tracks(3), 0);
        q.play_last(named("A", 50));
        q.play_last(named("B", 51));
        q.play_last(named("C", 52));
        assert_eq!(rows(&q), ["0", "1", "2", "A+", "B+", "C+"]);
        // One moved among them is asked for still.
        assert_eq!(q.move_rows(&[5], 4), Some(4));
        assert_eq!(rows(&q), ["0", "1", "2", "A+", "C+", "B+"]);
        // The album's, moved in among them or right after, joins them.
        assert_eq!(q.move_rows(&[1], 5), Some(4));
        assert_eq!(rows(&q), ["0", "2", "A+", "C+", "1+", "B+"]);
        // Above the album's own that come before them it is not among
        // them, and is the album's again: the top is where one starts only
        // with none asked for.
        assert_eq!(q.move_rows(&[5], 1), Some(1));
        assert_eq!(rows(&q), ["0", "B", "2", "A+", "C+", "1+"]);
    }

    #[test]
    fn a_track_asked_for_stops_where_autoplays_begin_and_an_autoplay_moved_up_is_kept() {
        let mut q = Queue::new(tracks(3), 0);
        q.append_autoplay(vec![named("A", 50), named("B", 51)]);
        assert_eq!(rows(&q), ["0", "1", "2", "A~", "B~"]);
        assert_eq!(q.move_rows(&[1], 5), Some(2));
        assert_eq!(rows(&q), ["0", "2", "1", "A~", "B~"]);
        // Among themselves, autoplay's stay autoplay's.
        assert_eq!(q.move_rows(&[4], 3), Some(3));
        assert_eq!(rows(&q), ["0", "2", "1", "B~", "A~"]);
        // Ahead of one that was asked for, it is the album's.
        assert_eq!(q.move_rows(&[3], 2), Some(2));
        assert_eq!(rows(&q), ["0", "2", "B", "1", "A~"]);
    }

    #[test]
    fn a_track_queued_last_goes_ahead_of_what_autoplay_found() {
        let radio = || vec![named("A", 50), named("B", 51)];
        let mut q = Queue::new(tracks(2), 0);
        q.append_autoplay(radio());
        q.play_last(named("Hand", 9));
        q.play_last(named("Then", 10));
        assert_eq!(rows(&q), ["0", "1", "Hand+", "Then+", "A~", "B~"]);
        // The album over, it is what plays next.
        let mut q = Queue::new(tracks(2), 0);
        q.append_autoplay(radio());
        q.jump_to(2);
        q.play_last(named("Hand", 9));
        assert_eq!(rows(&q), ["0", "1", "A~", "Hand+", "B~"]);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("A"));

        // Shuffled as one of autoplay's plays, the album stays behind it,
        // and the track goes ahead of what else autoplay found, out of
        // shuffle too.
        let mut q = Queue::new(tracks(3), 0);
        q.append_autoplay(radio());
        q.jump_to(3);
        q.set_shuffled(true, &mut |_| 0);
        assert_eq!(rows(&q), ["0", "1", "2", "A~", "B~"]);
        q.play_last(named("Hand", 9));
        assert_eq!(rows(&q), ["0", "1", "2", "A~", "Hand+", "B~"]);
        q.set_shuffled(false, &mut |_| 0);
        assert_eq!(rows(&q), ["0", "1", "2", "A~", "Hand+", "B~"]);
        assert_eq!(q.current().map(|t| t.title.as_str()), Some("A"));
    }

    #[test]
    fn a_shuffled_queue_moves_in_the_order_it_plays_in_and_keeps_the_one_it_was_queued_in() {
        let mut q = Queue::new(tracks(4), 0);
        q.set_shuffled(true, &mut fixed(vec![3, 2, 1, 0]));
        let shuffled = rows(&q);
        let last = shuffled[3].clone();
        assert_eq!(q.move_rows(&[3], 1), Some(1));
        let moved = rows(&q);
        assert_eq!(moved[0], shuffled[0], "what plays stays");
        assert_eq!(moved[1], format!("{last}+"), "the last plays next");
        assert_eq!(moved[2..], shuffled[1..3], "the rest follow as they did");
        q.set_shuffled(false, &mut fixed(vec![]));
        let queued: Vec<String> = rows(&q).iter().map(|r| r.replace('+', "")).collect();
        assert_eq!(queued, ["0", "1", "2", "3"]);
    }

    #[test]
    fn any_sequence_of_operations_keeps_the_queue_consistent() {
        // A random evening: tracks queued by hand, radios appended, skips,
        // removals, shuffles. Nothing may panic, and the view must stay a
        // permutation of what is in the queue.
        let mut seed: u64 = 0x9E3779B97F4A7C15;
        let mut rng = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for round in 0..200u64 {
            let mut q = Queue::default();
            let mut next_id = round * 100_000;
            for step in 0..300 {
                let op = rng() % 13;
                let fresh = |n: usize, next_id: &mut u64| -> Vec<Track> {
                    (0..n)
                        .map(|_| {
                            *next_id += 1;
                            named(&format!("T{next_id}"), *next_id)
                        })
                        .collect()
                };
                match op {
                    0 => {
                        let n = (rng() % 6) as usize;
                        let start = (rng() % 6) as usize;
                        q.start_context(fresh(n, &mut next_id), start, None);
                    }
                    1 => q.play_next(fresh(1, &mut next_id).remove(0)),
                    2 => q.play_last(fresh(1, &mut next_id).remove(0)),
                    3 => {
                        // A radio: some new, some the queue already holds.
                        let mut tracks = fresh((rng() % 4) as usize, &mut next_id);
                        if let Some((t, _)) = q.entries().last() {
                            tracks.push((*t).clone());
                        }
                        q.append_autoplay(tracks);
                    }
                    4 => {
                        let tracks = fresh((rng() % 6) as usize, &mut next_id);
                        let mut r = |n: usize| (rng() % n as u64) as usize;
                        q.start_shuffled(tracks, &mut r);
                    }
                    5 => {
                        if let Some(t) = q.advance().cloned() {
                            q.remember(&t);
                        }
                    }
                    6 => {
                        q.next();
                    }
                    7 => {
                        q.previous();
                    }
                    8 => {
                        let n = q.len().max(1) as u64;
                        q.remove((rng() % (n + 1)) as usize);
                    }
                    9 => {
                        let on = rng() % 2 == 0;
                        let mut r = |n: usize| (rng() % n as u64) as usize;
                        q.set_shuffled(on, &mut r);
                    }
                    10 => {
                        let n = q.len() as u64 + 2;
                        let rows = [(rng() % n) as usize, (rng() % n) as usize];
                        q.move_rows(&rows, (rng() % n) as usize);
                    }
                    11 => {
                        let tracks = fresh((rng() % 6) as usize, &mut next_id);
                        let start = (rng() % 6) as usize;
                        let mut r = |n: usize| (rng() % n as u64) as usize;
                        q.start_context_shuffled(tracks, start, None, &mut r);
                    }
                    _ => {
                        q.repeat = q.repeat.cycle();
                        let n = q.len().max(1) as u64;
                        q.jump_to((rng() % (n + 1)) as usize);
                    }
                }
                let _ = q.current();
                let _ = q.entries();
                let _ = q.remaining();
                let mut seen = q.order.clone();
                seen.sort_unstable();
                assert_eq!(
                    seen,
                    (0..q.list.len()).collect::<Vec<_>>(),
                    "round {round} step {step} op {op}: order is not a permutation"
                );
                assert!(
                    q.shuffled || q.order.is_sorted(),
                    "round {round} step {step} op {op}: out of shuffle, not the list's order"
                );
                assert!(
                    q.order.is_empty() || q.at < q.order.len(),
                    "round {round} step {step} op {op}: cursor {} past {}",
                    q.at,
                    q.order.len()
                );
            }
        }
    }

    #[test]
    fn a_song_played_again_gives_its_cover_to_a_row_whose_own_was_put_aside() {
        let mut queue = Queue::default();
        let row = Track {
            unsigned_cover: Some("http://old.test/rest/getCoverArt?u=&t=&s=".into()),
            ..tracks(1).remove(0)
        };
        queue.restore_history([row.clone()]);
        let played = Track {
            cover: Some("https://new.test/rest/getCoverArt?u=me&t=new&s=salt".into()),
            unsigned_cover: None,
            ..row
        };
        queue.remember(&played);
        // Signed by nothing, the old one would take its place again.
        queue
            .copies()
            .for_each(|track| CoverKeys::default().sign(track));
        let covers = queue.history().map(|row| row.cover.clone());
        assert!(covers.eq([played.cover]));
    }

    #[test]
    fn the_queue_files_earlier_versions_left_lose_what_signs_in_to_a_server() {
        let dir = std::env::temp_dir().join(format!("queues-{}-bare", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("queue.json");
        let signed = "https://nd.test/rest/getCoverArt?u=me&t=token&s=salt&id=1";
        let blank = "https://nd.test/rest/getCoverArt?u=&t=&s=&id=1";
        let song = Track {
            cover: Some(signed.into()),
            ..tracks(1).remove(0)
        };
        let queue = Queue::new(vec![song.clone()], 0);
        // Of two accounts, and only one of them is opened again.
        let accounts = [
            "subsonic me https://nd.test",
            "subsonic ana https://nd.test",
        ];
        let own = accounts.map(|of| file_of(&file, of));
        for of in accounts {
            queue.save(&file, of, Duration::ZERO, &CoverKeys::default());
        }
        let bare = own
            .each_ref()
            .map(|own| std::fs::read_to_string(own).unwrap());
        for (own, bare) in own.iter().zip(&bare) {
            assert!(bare.contains(blank), "{bare}");
            std::fs::write(own, bare.replace(blank, signed)).unwrap();
        }
        // What is no queue is left alone.
        let other = dir.join("history.json");
        std::fs::write(&other, signed).unwrap();
        bare_files(&file);
        let read = own
            .each_ref()
            .map(|own| std::fs::read_to_string(own).unwrap());
        assert_eq!(read, bare);
        assert_eq!(std::fs::read_to_string(&other).unwrap(), signed);
        // Drawn again once a song read from the server tells what signs it.
        let keys = CoverKeys::default();
        let mut back = Queue::default();
        back.restore(&file, accounts[0], &keys);
        assert_eq!(back.entries()[0].0.cover, None);
        keys.learn(&song);
        back.copies().for_each(|track| keys.sign(track));
        assert_eq!(back.entries()[0].0, &song);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_queue_saved_comes_back_as_it_was_and_one_that_makes_no_sense_does_not() {
        let keys = CoverKeys::default;
        let file = format!("queue-{}-unit.json", std::process::id());
        let file = std::env::temp_dir().join(file);
        let song = |n: u64| Track {
            id: TrackId::from(n),
            ..Track::sample(&format!("Song {n}"), "Band", Duration::from_secs(60))
        };
        let mut queue = Queue::default();
        let origin = Origin {
            from: Context::Collection(Collection::Playlist("road".into())),
            whole: true,
        };
        queue.start_context((0..5).map(song).collect(), 1, Some(origin));
        queue.set_smart(true);
        queue.set_shuffled(true, &mut |n| n - 1);
        queue.repeat = Repeat::All;
        queue.play_next(song(8));
        queue.remember(&song(1));
        queue.append_autoplay(vec![song(9)]);
        queue.list[2].recommended = true;
        let at = Duration::from_millis(12_345);
        queue.save(&file, "tidal", at, &keys());

        let mut back = Queue::default();
        assert_eq!(back.restore(&file, "tidal", &keys()), Some(at));
        assert_eq!(back.entries(), queue.entries());
        assert_eq!(
            (back.position(), back.repeat),
            (queue.position(), Repeat::All)
        );
        assert!(back.shuffled() && back.smart() && back.mixes());
        assert_eq!(back.origin, queue.origin);
        assert_eq!(back.whole.len(), 5);
        assert_eq!(back.started.is_some(), queue.started.is_some());
        let flags =
            |q: &Queue| -> Vec<_> { q.list.iter().map(|e| (e.heard, e.recommended)).collect() };
        assert_eq!(flags(&back), flags(&queue));
        // Shuffle turned off gives the list's own order back.
        back.set_shuffled(false, &mut |n| n - 1);
        queue.set_shuffled(false, &mut |n| n - 1);
        assert_eq!(back.ids(), queue.ids());

        // One queued with nothing playing has yet to start.
        let mut waiting = Queue::default();
        waiting.play_last(song(1));
        waiting.save(&file, "tidal", at, &keys());
        back.restore(&file, "tidal", &keys());
        assert_eq!((back.len(), back.started), (1, None));

        // The file earlier versions kept is taken up by the one it is of.
        let own = file_of(&file, "tidal");
        std::fs::rename(&own, &file).unwrap();
        assert_eq!(Queue::default().restore(&file, "tidal", &keys()), None);
        give_back(&file);
        assert_eq!(Queue::default().restore(&file, "tidal", &keys()), Some(at));
        assert!(!file.exists());
        // One server and one user, however they are typed.
        let there = |of: &str| Queue::default().restore(&file, of, &keys()).is_some();
        queue.save(&file, "subsonic Sam http://nd.test/", at, &keys());
        assert!(there("subsonic sam https://nd.test"));
        for other in [
            "subsonic ana http://nd.test/",
            "subsonic sam http://nd2.test",
        ] {
            assert!(!there(other), "{other}");
        }
        Queue::default().save(&file, "subsonic sam https://nd.test", at, &keys());
        assert!(!there("subsonic Sam http://nd.test/"));

        let text = std::fs::read_to_string(&own).unwrap();
        // Nor is one of another sign-in taken up, whatever its file's name.
        let theirs = ("\"of\":\"tidal", "\"of\":\"deezer");
        for (was, broken) in [
            theirs,
            ("\"at\":", "\"at\":9"),
            ("\"order\":[", "\"order\":[7,"),
        ] {
            assert!(text.contains(was));
            std::fs::write(&own, text.replacen(was, broken, 1)).unwrap();
            assert_eq!(
                Queue::default().restore(&file, "tidal", &keys()),
                None,
                "{broken}"
            );
        }
        let _ = std::fs::remove_file(&own);
    }
}
