//! The shell's side of playback: commands in, events out.
//!
//! The engine itself is sonora's (`music::engine`): its threads, its output
//! device, its queue ahead of the decoder. What lives here is the
//! translation between the shell's vocabulary and the engine's.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::catalogue::Session;
use crate::domain::TrackId;
use crate::playback::Shared;

/// What a stream turned out to be, as the quality badge reads it: the
/// depth and the tier from the encoding the service named, the rate from
/// the decoder.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Meta {
    bit_depth: Option<u8>,
    delivered: crate::domain::Quality,
    sample_rate: u32,
}

impl Meta {
    /// A stream nobody described: the badge is left blank rather than
    /// carrying another stream's word.
    const UNDESCRIBED: Self = Self {
        bit_depth: None,
        delivered: crate::domain::Quality::Lossless,
        sample_rate: 0,
    };
}

/// What an engine is started with, from the user's settings. The
/// equaliser is a shared handle: the engine keeps reading it, so a preset
/// chosen later reaches the output without a restart. The rest goes to
/// the engine running through `Cmd::Retune`, and to each one started.
#[derive(Clone, Debug)]
pub struct Options {
    pub normalisation: bool,
    pub gapless: bool,
    /// The level the service is asked for: the one it serves for the
    /// setting, as the session works it out.
    pub quality: music::Quality,
    pub equalizer: music::Equalizer,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            normalisation: false,
            gapless: true,
            quality: music::Quality::default(),
            equalizer: music::equalizer::EqualizerWriter::new(
                false,
                false,
                music::equalizer::Preset::Flat.curve(),
            )
            .reader(),
        }
    }
}

/// The engine's running spectrum, for the bar to draw: thirty-two bands,
/// each 0 to 1, read whenever a frame wants them. A handle to the
/// analyser's own figures rather than a copy, so nothing is sent per frame.
/// It listens for as long as it is kept: sonora's taps feed nothing
/// unless someone holds a `Listening`.
#[derive(Clone)]
pub struct Bands {
    spectrum: music::Spectrum,
    _listening: Arc<music::Listening>,
}

impl std::fmt::Debug for Bands {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Bands")
    }
}

impl Bands {
    fn new(spectrum: music::Spectrum) -> Self {
        Self {
            _listening: Arc::new(spectrum.listen()),
            spectrum,
        }
    }

    pub fn levels(&self) -> Vec<f32> {
        self.spectrum.bands()
    }
}

/// Not `Clone`: a command is consumed by the audio thread exactly once.
pub enum Cmd {
    /// The service's factory, and what its engines start with. The one
    /// running ends, and the next `Play` or `PlayAt` starts another. Sent
    /// once a session is in hand; nothing plays before it.
    Attach {
        factory: Arc<dyn music::PlaybackFactory>,
        options: Options,
    },
    /// New settings, for the engine running and every one started after
    /// it. One that reads them only as it starts ends here, and a new
    /// quality drops what the running one fetched: either way `Reload`
    /// asks for the track again.
    Retune(Options),
    /// Fetch and play a track.
    Play(TrackId),
    /// The same, from a position into it.
    PlayAt(TrackId, Duration),
    /// The same, left paused there: one loaded to play, then paused, was
    /// heard a moment in between.
    PausedAt(TrackId, Duration),
    /// The track playing, fetched again where it was: what a restarted
    /// engine picks it back up with. It does not start over.
    Reload(TrackId, Duration),
    /// The same for one that is paused, and stays so.
    ReloadPaused(TrackId, Duration),
    /// Fetch the track that plays next, so it starts at once and a gapless
    /// engine lines it up behind the one playing.
    Preload(TrackId),
    /// Take back the track lined up: what follows the one playing changed.
    Unline,
    /// The queue, for an engine that shows it to the service's other apps.
    /// Kept for the engines to come, and sent before the track it is of.
    Share(Shared),
    Pause,
    Resume,
    Seek(Duration),
    Volume(f32),
    /// Nothing left to play: the engine ends, and lets go of the stream and
    /// the output until the next track.
    Stop,
}

/// The join between one track and the next, as the two threads see it:
/// the command thread lines a track up, the event thread hears the engine
/// move on to it. Shared, so a `Play` for the track the engine already
/// started by itself is a seamless one, and a skip to a track merely lined
/// up is not -- the engine takes a seamless load of a lined-up track as
/// "already playing" and only resumes, which left the skip waiting for
/// the join.
#[derive(Debug, Default)]
struct Segue {
    lined_up: Option<TrackId>,
    joined: Option<TrackId>,
    /// A track was asked for from scratch and the event thread has yet to
    /// hear from the engine since. It may be the one already playing, which
    /// the engine's words alone do not tell from one that was resumed.
    afresh: bool,
    /// Whether what was asked for last is to be heard, or left paused.
    playing: bool,
}

impl Segue {
    /// The engine says the track ended: whatever was lined up plays now.
    fn ended(&mut self) {
        self.joined = self.lined_up.take();
    }

    /// Whether a play of `id` continues what the engine already joined to.
    /// Any play settles the join either way.
    fn seamless(&mut self, id: &TrackId) -> bool {
        self.lined_up = None;
        let seamless = self.joined.take().is_some_and(|joined| joined == *id);
        self.afresh = !seamless;
        seamless
    }

    /// A load that joins nothing, `afresh` or where the track was.
    fn cut(&mut self, afresh: bool) {
        (self.lined_up, self.joined) = (None, None);
        self.afresh |= afresh;
    }

    /// Whether the track is to be heard once `cmd` is carried out.
    fn ask(&mut self, cmd: &Cmd) {
        self.playing = match cmd {
            Cmd::Play(_) | Cmd::PlayAt(..) | Cmd::Reload(..) | Cmd::Resume => true,
            Cmd::PausedAt(..) | Cmd::ReloadPaused(..) | Cmd::Pause => false,
            _ => self.playing,
        };
    }
}

type SharedSegue = Arc<Mutex<Segue>>;

fn lock(segue: &SharedSegue) -> std::sync::MutexGuard<'_, Segue> {
    segue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Debug, Clone)]
pub enum PlaybackEvent {
    /// Emitted once a stream is decoding, carrying what was actually
    /// delivered — never the requested quality. Named, as the shell may have
    /// moved on to another track since; one that names none is of the track
    /// playing.
    Started {
        id: Option<TrackId>,
        bit_depth: Option<u8>,
        sample_rate: u32,
        delivered: crate::domain::Quality,
    },
    /// What the track playing arrives as now that it was loaded again,
    /// at another quality: the badge's word, and nothing starts over.
    /// Named, as the shell may have moved on to another track since.
    Stream {
        id: TrackId,
        bit_depth: Option<u8>,
        sample_rate: u32,
        delivered: crate::domain::Quality,
    },
    Position(Duration),
    /// How long the stream of the track `id` is, once opened. The only
    /// word on it for a track that came without a duration, as YouTube
    /// Music's quick picks do: the bar had a running clock over nothing
    /// to fill.
    Length {
        id: Option<TrackId>,
        duration: Duration,
    },
    /// The engine that just started, and its spectrum: one per attach.
    Spectrum(Bands),
    /// The whole of this track has arrived, so the next can be fetched
    /// without taking bandwidth from it.
    Downloaded(TrackId),
    /// What the internet radio station `id` says it plays now, such as
    /// `Artist - Title`, or `None` once it names nothing.
    Titled {
        id: TrackId,
        title: Option<String>,
    },
    /// The track played out, named as a start is.
    Finished(Option<TrackId>),
    /// A track that could not be fetched or opened. The shell takes back
    /// the bar it filled when the track was chosen.
    Failed {
        id: TrackId,
        message: String,
    },
    /// The same, of a track the service turned down for now, as too much was
    /// asked of it: it would turn down the next one as well.
    Throttled {
        id: TrackId,
        message: String,
    },
    /// The service wants a sign-in for this track: the stored token is no
    /// good any more, or on YouTube Music the song is kept for accounts.
    SessionExpired,
    /// The audio device went away (a suspend, a headset unplugged) and
    /// the engine ended with it: only a fresh one plays again. `heard` is
    /// the track the output was playing and how far into it, when the
    /// engine knew.
    OutputChanged {
        heard: Option<(TrackId, Duration)>,
    },
    /// The track has to be loaded again, where it was: new settings ended
    /// the engine, or a new quality dropped what it had fetched.
    Reload,
    /// Another app of the service asked this for the player it shows the
    /// queue of.
    Commanded(music::connect::Command),
    Error(String),
}

/// Start the command thread. Commands in on a std channel (the shell
/// sends from wherever it is); events out on a tokio channel (the shell
/// awaits it). An engine starts on the first track after `Cmd::Attach`.
pub fn spawn() -> (
    Sender<Cmd>,
    tokio::sync::mpsc::UnboundedReceiver<PlaybackEvent>,
) {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();
    let (evt_tx, evt_rx) = tokio::sync::mpsc::unbounded_channel::<PlaybackEvent>();
    std::thread::Builder::new()
        .name("sonora-tui-commands".into())
        .spawn(move || forward_commands(cmd_rx, evt_tx))
        .expect("spawning the command thread");
    (cmd_tx, evt_rx)
}

fn config(options: &Options) -> music::PlaybackConfig {
    music::PlaybackConfig {
        tuning: music::Tuning {
            normalisation: options.normalisation,
            gapless: options.gapless,
            ask: music::Ask {
                quality: options.quality,
                // The server-side conversion is one of sonora's desktop
                // features the TUI has no screen for yet, as below.
                transcode: music::Transcode::default(),
            },
        },
        // ~4Hz progress updates, as before.
        position_interval: Duration::from_millis(250),
        gain: 1.0,
        equalizer: options.equalizer.clone(),
        // The level meter, the spectrum analyzer and the download vault
        // are sonora's desktop features; the TUI has no screen for any of
        // them yet.
        meter: music::Meter::default(),
        analyzer: music::Analyzer::default(),
        vault: None,
    }
}

/// The shell's id as the engine takes it, read back from its text form.
fn engine_id(id: &TrackId) -> music::TrackId {
    music::TrackId::from(id.as_str())
}

/// The engine's id as the shell keeps it: its text form.
fn shell_id(id: &music::TrackId) -> TrackId {
    TrackId(id.to_string())
}

/// The engine's `Player` is fire-and-forget, so each command is one call.
fn forward_commands(
    cmds: Receiver<Cmd>,
    events: tokio::sync::mpsc::UnboundedSender<PlaybackEvent>,
) {
    let mut commands = Commands::new(events);
    while let Ok(cmd) = cmds.recv() {
        commands.handle(cmd);
    }
}

/// What the command thread keeps between commands. An engine runs only
/// while there is a track: `Play` and `PlayAt` start one on the factory
/// attached, and dropping it ends it, so between a `Stop` and the next
/// track nothing holds the stream or the output.
struct Commands {
    /// The running engine.
    engine: Option<Box<dyn music::Player>>,
    /// Whether the engine running is the one of stations.
    tuned_in: bool,
    /// What the next engine starts with.
    attached: Option<Attached>,
    /// What plays an internet radio station, which belongs to no account:
    /// sonora's engine of files and stations, whatever the service. None
    /// only were sonora to stop handing it over.
    stations: Option<Arc<dyn music::PlaybackFactory>>,
    /// Kept across engines: the level is set once at startup, before any
    /// session, and a fresh engine starts at full.
    volume: f32,
    segue: SharedSegue,
    /// The queue as the shell last told of it.
    shared: Shared,
    events: tokio::sync::mpsc::UnboundedSender<PlaybackEvent>,
}

impl Commands {
    fn new(events: tokio::sync::mpsc::UnboundedSender<PlaybackEvent>) -> Self {
        Self {
            engine: None,
            tuned_in: false,
            attached: None,
            stations: crate::catalogue::station_engine(),
            volume: 1.0,
            segue: Arc::default(),
            shared: Shared::default(),
            events,
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Attach { factory, options } => {
                self.engine = None;
                self.attached = Some(Attached { factory, options });
            }
            Cmd::Retune(options) => self.retune(options),
            Cmd::Stop => self.engine = None,
            Cmd::Share(shared) => {
                let told = std::mem::replace(&mut self.shared, shared);
                self.share(&told);
            }
            // Lined up on one engine, a track would never join one
            // playing on the other.
            Cmd::Preload(id) if Session::is_station(&id) != self.tuned_in => {}
            cmd => {
                if let Some(station) = loads_station(&cmd) {
                    if self.tuned_in != station {
                        self.engine = None;
                    }
                    if self.engine.is_none() {
                        self.engine = self.start(station);
                        self.tuned_in = station;
                        self.share(&Shared::default());
                    }
                    // Told before each load, as it is of that one alone.
                    if let Some(player) = &self.engine {
                        player.within(self.shared.within.as_ref());
                    }
                }
                let gapless = self.attached.as_ref().is_some_and(|a| a.options.gapless);
                let (volume, segue) = (&mut self.volume, &self.segue);
                command(
                    self.engine.as_deref(),
                    cmd,
                    gapless,
                    volume,
                    segue,
                    &self.events,
                );
            }
        }
    }

    /// What of the queue the engine running was not `told` yet.
    fn share(&self, told: &Shared) {
        let Some(player) = &self.engine else {
            return;
        };
        if told.queue != self.shared.queue {
            player.lineup(self.shared.queue.clone());
        }
        if told.repeat != self.shared.repeat {
            player.repeat(self.shared.repeat);
        }
    }

    /// An engine on the factory attached, or on the one of stations.
    fn start(&self, station: bool) -> Option<Box<dyn music::Player>> {
        let attached = self.attached.as_ref()?;
        let factory = match station {
            true => self.stations.as_deref()?,
            false => &*attached.factory,
        };
        let (volume, segue, events) = (self.volume, &self.segue, &self.events);
        Some(attach(factory, &attached.options, volume, segue, events))
    }

    /// New settings, kept for the engines to come and handed to the one
    /// running. Sonora's own takes them as it plays, though a new quality
    /// reaches only what it fetches next; Spotify's Soloist reads them only
    /// as it starts, and ends here for the reload to start another.
    fn retune(&mut self, options: Options) {
        let Some(attached) = self.attached.as_mut() else {
            return;
        };
        let asked_anew = attached.options.quality != options.quality;
        attached.options = options;
        let Some(player) = self.engine.as_ref() else {
            return;
        };
        let taken = player.retune(config(&attached.options).tuning);
        if !taken {
            self.engine = None;
        }
        if asked_anew || !taken {
            let _ = self.events.send(PlaybackEvent::Reload);
        }
    }
}

/// What an engine was started with.
struct Attached {
    factory: Arc<dyn music::PlaybackFactory>,
    options: Options,
}

/// Whether the track `cmd` loads is a station's, for a command that loads
/// one.
fn loads_station(cmd: &Cmd) -> Option<bool> {
    match cmd {
        Cmd::Play(id)
        | Cmd::PlayAt(id, _)
        | Cmd::PausedAt(id, _)
        | Cmd::Reload(id, _)
        | Cmd::ReloadPaused(id, _) => Some(Session::is_station(id)),
        _ => None,
    }
}

/// A fresh engine at the kept level, its events on a thread of their own.
fn attach(
    factory: &dyn music::PlaybackFactory,
    options: &Options,
    volume: f32,
    segue: &SharedSegue,
    events: &tokio::sync::mpsc::UnboundedSender<PlaybackEvent>,
) -> Box<dyn music::Player> {
    *lock(segue) = Segue::default();
    let (fresh, stream) = factory.start(config(options));
    fresh.set_gain(volume);
    if let Some(spectrum) = fresh.spectrum() {
        let _ = events.send(PlaybackEvent::Spectrum(Bands::new(spectrum)));
    }
    let (out, joins) = (events.clone(), segue.clone());
    if let Err(error) = std::thread::Builder::new()
        .name("sonora-tui-events".into())
        .spawn(move || forward_events(stream, out, joins))
    {
        let _ = events.send(PlaybackEvent::Error(format!(
            "could not start the playback event thread: {error}"
        )));
    }
    fresh
}

/// The commands for the engine, on whichever is running. The level
/// and the end of a join are kept whether or not there is one; a `Play`
/// with none fails, so the shell takes back the bar it filled. With
/// `gapless` off the next track is fetched but not lined up, as sonora's
/// engine joins whatever track it is handed as the segue.
fn command(
    player: Option<&dyn music::Player>,
    cmd: Cmd,
    gapless: bool,
    volume: &mut f32,
    segue: &SharedSegue,
    events: &tokio::sync::mpsc::UnboundedSender<PlaybackEvent>,
) {
    match &cmd {
        Cmd::Volume(v) => *volume = v.clamp(0.0, 1.0),
        Cmd::PlayAt(..) | Cmd::PausedAt(..) => lock(segue).cut(true),
        Cmd::Reload(..) | Cmd::ReloadPaused(..) => lock(segue).cut(false),
        _ => {}
    }
    lock(segue).ask(&cmd);
    let Some(player) = player else {
        if let Cmd::Play(id) = cmd {
            let _ = events.send(PlaybackEvent::Failed {
                id,
                message: "no playback engine: sign in first".into(),
            });
        }
        return;
    };
    match cmd {
        // Taken by `Commands::handle` before it gets here.
        Cmd::Attach { .. } | Cmd::Retune(_) | Cmd::Stop | Cmd::Share(_) => {}
        Cmd::Play(id) => {
            let seamless = lock(segue).seamless(&id);
            if let Err(error) = player.load(&engine_id(&id), Duration::ZERO, seamless) {
                tracing::error!("could not ask for track {id}: {error}");
            }
        }
        Cmd::PlayAt(id, at) | Cmd::Reload(id, at) => {
            if let Err(error) = player.load(&engine_id(&id), at, false) {
                tracing::error!("could not ask for track {id}: {error}");
            }
        }
        Cmd::PausedAt(id, at) | Cmd::ReloadPaused(id, at) => {
            if let Err(error) = player.load_paused_at(&engine_id(&id), at) {
                tracing::error!("could not ask for track {id}: {error}");
            }
        }
        Cmd::Preload(id) => match player.preload(&engine_id(&id), gapless) {
            Ok(()) if gapless => lock(segue).lined_up = Some(id),
            Ok(()) => {}
            Err(error) => tracing::warn!("could not preload track {id}: {error}"),
        },
        Cmd::Unline => {
            player.unline();
            lock(segue).lined_up = None;
        }
        Cmd::Pause => player.pause(),
        Cmd::Resume => player.play(),
        Cmd::Seek(to) => player.seek(to),
        Cmd::Volume(_) => player.set_gain(*volume),
    }
}

/// Turns the engine's events into the shell's. The engine says a track is
/// playing at every start, resume and seek; the shell wants `Started` once.
fn forward_events(
    mut events: Box<dyn music::PlaybackEvents>,
    out: tokio::sync::mpsc::UnboundedSender<PlaybackEvent>,
    segue: SharedSegue,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = out.send(PlaybackEvent::Error(format!(
                "could not build the event runtime: {error}"
            )));
            return;
        }
    };
    let mut starts = Starts::default();
    runtime.block_on(async {
        while let Some(event) = events.next().await {
            // Before the shell hears of it: its `Play` for what follows
            // reads this.
            if matches!(event, music::PlaybackEvent::Ended { .. }) {
                lock(&segue).ended();
            }
            // Asked for again, the track playing starts again too.
            {
                let mut asked = lock(&segue);
                if std::mem::take(&mut asked.afresh) {
                    starts.announced = None;
                }
                starts.playing = asked.playing;
            }
            let Some(event) = translate(event, &mut starts) else {
                continue;
            };
            if out.send(event).is_err() {
                return;
            }
        }
    });
}

/// What the event thread remembers between the engine's events, to tell
/// the shell of each start once and with what the stream is.
#[derive(Default)]
struct Starts {
    /// The track whose `Started` has gone out, so a resume or a seek on it
    /// does not reset the badge and the position.
    announced: Option<music::TrackId>,
    /// Whether the shell wants it heard: see [`Segue::playing`].
    playing: bool,
    /// What the engine said of each track it opened and has not yet
    /// played: it opens the next one while this one is still heard.
    // A track opened and never played, or sought in, keeps its
    // entry until the engine is replaced. A few bytes each; drop them on
    // `Ended` if a session ever shows it matters.
    signals: HashMap<music::TrackId, Meta>,
}

impl Starts {
    /// The `Started` of a track the shell has not been told of yet.
    fn start(&mut self, id: music::TrackId) -> PlaybackEvent {
        // A stream nobody described still started, rather than the track
        // left looking stopped.
        let found = self.signals.remove(&id).unwrap_or(Meta::UNDESCRIBED);
        let id = self.announced.insert(id);
        PlaybackEvent::Started {
            id: Some(shell_id(id)),
            bit_depth: found.bit_depth,
            sample_rate: found.sample_rate,
            delivered: found.delivered,
        }
    }
}

/// The engine's word on a stream, as the badge reads one, where the
/// service named its encoding or the decoder found it. Without a name the
/// rate alone would be drawn as lossy or as lossless, and either may be
/// wrong: no badge. The
/// tier above lossless follows from the depth and the rate.
fn signal_meta(track: &music::TrackSignal) -> Option<Meta> {
    use crate::domain::Quality;
    use music::Encoding;
    let delivered = match track.encoding? {
        Encoding::Flac { .. } | Encoding::Alac { .. } | Encoding::Pcm { .. } => Quality::Lossless,
        Encoding::Aac { .. }
        | Encoding::Vorbis { .. }
        | Encoding::Mp3 { .. }
        | Encoding::Opus { .. } => Quality::High,
        Encoding::Other => return None,
    };
    Some(Meta {
        bit_depth: track.encoding.and_then(Encoding::depth),
        delivered,
        sample_rate: track.rate,
    })
}

fn translate(event: music::PlaybackEvent, starts: &mut Starts) -> Option<PlaybackEvent> {
    use music::PlaybackEvent as Engine;
    // A load that failed stopped whatever played before it, so the track
    // announced last is no longer on: played again, it starts again.
    if matches!(
        event,
        Engine::Unavailable { .. }
            | Engine::Throttled { .. }
            | Engine::Refused
            | Engine::Unsubscribed { .. }
            | Engine::Blocked
            | Engine::Gated
    ) {
        starts.announced = None;
    }
    match event {
        // The track playing, loaded again at another quality, is not
        // started again: its new signal alone says what it is now.
        Engine::Signal { id, track } if starts.announced.as_ref() == Some(&id) => {
            let found = signal_meta(&track).unwrap_or(Meta::UNDESCRIBED);
            Some(PlaybackEvent::Stream {
                id: shell_id(&id),
                bit_depth: found.bit_depth,
                sample_rate: found.sample_rate,
                delivered: found.delivered,
            })
        }
        Engine::Signal { id, track } => {
            starts.signals.insert(id, signal_meta(&track)?);
            None
        }
        Engine::Playing { id: Some(id), .. } if starts.announced.as_ref() != Some(&id) => {
            Some(starts.start(id))
        }
        // Sought before it was heard at all, a track is heard from where
        // that landed, and the engine says nothing else of its start. One
        // sought while paused has not started.
        Engine::Seeked { id: Some(id), .. }
            if starts.playing && starts.announced.as_ref() != Some(&id) =>
        {
            Some(starts.start(id))
        }
        Engine::Position { at, .. } => Some(PlaybackEvent::Position(at)),
        Engine::Downloaded { id: Some(id) } => Some(PlaybackEvent::Downloaded(shell_id(&id))),
        Engine::Ended { id } => {
            starts.announced = None;
            Some(PlaybackEvent::Finished(id.as_ref().map(shell_id)))
        }
        Engine::Unavailable {
            id: Some(id),
            cause: music::Unplayable::TimedOut,
        } => Some(failed(
            &id,
            "the service did not answer in time; check the connection".into(),
        )),
        // SoundCloud does, for its label releases on macOS and Windows.
        Engine::Unavailable {
            id: Some(id),
            cause: music::Unplayable::Unverified,
        } => Some(failed(
            &id,
            "the service plays this track only in apps Widevine has verified".into(),
        )),
        // Apple Music does, on an account whose parental controls allow clean
        // songs only: its other songs still play.
        Engine::Unavailable {
            id: Some(id),
            cause: music::Unplayable::ExplicitBlocked { settings },
        } => Some(failed(
            &id,
            format!("the service blocks explicit songs for this account; its settings: {settings}"),
        )),
        Engine::Unavailable { id: Some(id), .. } => {
            Some(failed(&id, "track not available for playback".into()))
        }
        Engine::Throttled { id: Some(id) } => Some(PlaybackEvent::Throttled {
            id: shell_id(&id),
            message: "the service is rate limiting playback; try again shortly".into(),
        }),
        Engine::Gated => Some(PlaybackEvent::SessionExpired),
        // Only Spotify sends this, when its audio key is denied, as it is
        // to a Premium account Spotify moved to its newer sign-in flow. A
        // free account is told `Unsubscribed` instead. Nothing on this side
        // fixes it.
        Engine::Refused => Some(PlaybackEvent::Error(
            "Spotify is not granting this account playback keys: it is on a sign-in flow Spotify gives none to".into(),
        )),
        // A free Spotify account, or a TIDAL plan that plays previews: every
        // track would fail the same way, so the engine stops.
        Engine::Unsubscribed { upgrade } => Some(PlaybackEvent::Error(format!(
            "the account's plan streams no full tracks; one that does: {upgrade}"
        ))),
        // Only YouTube Music sends this, for an address it turns away.
        Engine::Blocked => Some(PlaybackEvent::Error(
            "the service refuses this network; no track will load until it changes".into(),
        )),
        Engine::Commanded(command) => Some(PlaybackEvent::Commanded(command)),
        Engine::Length { id, duration } => Some(PlaybackEvent::Length {
            id: id.as_ref().map(shell_id),
            duration,
        }),
        Engine::OutputChanged { heard } => Some(PlaybackEvent::OutputChanged {
            heard: heard.map(|(id, at)| (shell_id(&id), at)),
        }),
        Engine::Titled {
            id: Some(id),
            title,
        } => Some(PlaybackEvent::Titled {
            id: shell_id(&id),
            title,
        }),
        // A resume, a seek and a pause are things the shell already knows.
        // A step back is another app's, which Spotify's player says as a
        // command for the track before.
        Engine::Playing { .. }
        | Engine::Loading { .. }
        | Engine::Paused { .. }
        | Engine::Seeked { .. }
        | Engine::SteppedBack { .. }
        | Engine::Titled { id: None, .. }
        | Engine::Downloaded { id: None }
        | Engine::Unavailable { id: None, .. }
        | Engine::Throttled { id: None } => None,
    }
}

fn failed(id: &music::TrackId, message: String) -> PlaybackEvent {
    PlaybackEvent::Failed {
        id: shell_id(id),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Quality;

    #[test]
    fn the_length_of_a_stream_reaches_the_shell() {
        let got = translate(
            music::PlaybackEvent::Length {
                id: Some("t".into()),
                duration: Duration::from_secs(90),
            },
            &mut Starts::default(),
        );
        assert!(matches!(
            got,
            Some(PlaybackEvent::Length { id: Some(id), duration })
                if id == TrackId::from("t") && duration == Duration::from_secs(90)
        ));
    }

    #[test]
    fn what_a_station_says_it_plays_reaches_the_shell() {
        let titled = |title: Option<&str>| {
            let event = music::PlaybackEvent::Titled {
                id: Some(music::TrackId::Station("http://jazz.test/live".into())),
                title: title.map(Into::into),
            };
            translate(event, &mut Starts::default())
        };
        let station = TrackId::from("station:http://jazz.test/live");
        assert!(matches!(titled(Some("So What")),
            Some(PlaybackEvent::Titled { id, title: Some(t) }) if id == station && t == "So What"));
        assert!(matches!(titled(None),
            Some(PlaybackEvent::Titled { id, title: None }) if id == station));
    }

    #[test]
    fn the_bands_move_while_music_reaches_the_spectrum() {
        let spectrum = music::Spectrum::new();
        let bands = Bands::new(spectrum.clone());
        let mut tap = spectrum.attach();
        tap.format(44_100, 1);
        // A second of a 1 kHz tone, more than the analyser's window, one
        // frame of one sample at a time, as an output feeds its tap.
        for i in 0..44_100 {
            tap.begin();
            tap.push(
                0,
                (std::f32::consts::TAU * 1_000.0 * i as f32 / 44_100.0).sin(),
            );
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while bands.levels().iter().all(|&level| level == 0.0) {
            assert!(
                std::time::Instant::now() < deadline,
                "the spectrum never moved: nothing listens to its taps"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_lost_output_reaches_the_shell() {
        // The engine ends after it: dropped here, every later play
        // fails with "cannot reach the playback engine".
        let heard = Some(("t".into(), Duration::from_secs(31)));
        let got = translate(
            music::PlaybackEvent::OutputChanged { heard },
            &mut Starts::default(),
        );
        assert!(
            matches!(&got, Some(PlaybackEvent::OutputChanged { heard: Some((id, at)) })
                if *id == TrackId::from("t") && *at == Duration::from_secs(31)),
            "{got:?}"
        );
    }

    #[test]
    fn a_skip_to_the_track_lined_up_is_a_fresh_load_and_the_join_is_seamless() {
        let (a, b) = (TrackId::from("a"), TrackId::from("b"));
        // The engine joined to b by itself: play it seamlessly, once.
        let mut segue = Segue {
            lined_up: Some(b.clone()),
            ..Segue::default()
        };
        segue.ended();
        assert!(segue.seamless(&b));
        assert!(!segue.seamless(&b), "settled");
        // Skipped to b while a still played: b is lined up, not playing.
        let mut segue = Segue {
            lined_up: Some(b.clone()),
            ..Segue::default()
        };
        assert!(!segue.seamless(&b));
        segue.ended();
        assert!(!segue.seamless(&b), "the skip dropped the line-up");
        // Joined to b, but the queue went elsewhere.
        let mut segue = Segue {
            lined_up: Some(b),
            ..Segue::default()
        };
        segue.ended();
        assert!(!segue.seamless(&a));
    }

    #[test]
    fn a_track_is_announced_once_however_often_the_engine_says_playing() {
        // `Started` resets the position and the badge. The engine says
        // `Playing` on every resume and after every seek, and a resume
        // that drew the bar back to zero would be a bug the user sees.
        let mut starts = Starts::default();
        let playing = |at| music::PlaybackEvent::Playing {
            id: Some("1".into()),
            at,
        };
        let flac = music::Encoding::Flac {
            depth: 24,
            rate: 96_000,
        };
        assert!(translate(signal("1", Some(flac), 96_000), &mut starts).is_none());
        match translate(playing(Duration::ZERO), &mut starts) {
            Some(PlaybackEvent::Started {
                bit_depth,
                sample_rate,
                delivered,
                ..
            }) => {
                assert_eq!(
                    (bit_depth, sample_rate, delivered),
                    (Some(24), 96_000, Quality::Lossless)
                );
            }
            other => panic!("expected Started, got {other:?}"),
        }
        assert_eq!(starts.announced, Some("1".into()));

        // A resume, or the engine confirming a seek: same track, no badge reset.
        assert!(translate(playing(Duration::from_secs(30)), &mut starts).is_none());
        assert!(translate(playing(Duration::ZERO), &mut starts).is_none());
    }

    #[test]
    fn the_track_playing_loaded_again_at_another_quality_says_what_it_now_is() {
        // A new quality loads the track playing again where it was, which
        // starts nothing: the new stream's signal alone says what arrived.
        let mut starts = Starts {
            announced: Some("1".into()),
            ..Starts::default()
        };
        let aac = Some(music::Encoding::Aac { kbps: 320 });
        let event = translate(signal("1", aac, 44_100), &mut starts);
        assert!(
            matches!(
                &event,
                Some(PlaybackEvent::Stream {
                    id,
                    bit_depth: None,
                    sample_rate: 44_100,
                    delivered: Quality::High,
                }) if id.as_str() == "1"
            ),
            "{event:?}"
        );
        // One that names no encoding clears the badge, as a start does,
        // rather than leave the old stream's word on the new one.
        let event = translate(signal("1", None, 44_100), &mut starts);
        assert!(
            matches!(
                event,
                Some(PlaybackEvent::Stream {
                    bit_depth: None,
                    sample_rate: 0,
                    ..
                })
            ),
            "{event:?}"
        );
        // The track after it says so ahead of its start, which tells it.
        assert!(translate(signal("2", aac, 48_000), &mut starts).is_none());
        let next = music::PlaybackEvent::Playing {
            id: Some("2".into()),
            at: Duration::ZERO,
        };
        let event = translate(next, &mut starts);
        assert!(
            matches!(
                event,
                Some(PlaybackEvent::Started {
                    sample_rate: 48_000,
                    ..
                })
            ),
            "{event:?}"
        );
    }

    #[test]
    fn a_stream_that_says_nothing_about_itself_is_still_announced() {
        // The track started all the same, and a shell that never hears so
        // draws it stopped.
        let mut starts = Starts::default();
        let event = translate(
            music::PlaybackEvent::Playing {
                id: Some("sub-1".into()),
                at: Duration::ZERO,
            },
            &mut starts,
        );
        assert!(
            matches!(event, Some(PlaybackEvent::Started { sample_rate: 0, .. })),
            "{event:?}"
        );
        assert_eq!(starts.announced, Some("sub-1".into()));
    }

    fn signal(id: &str, encoding: Option<music::Encoding>, rate: u32) -> music::PlaybackEvent {
        music::PlaybackEvent::Signal {
            id: id.into(),
            track: music::TrackSignal {
                encoding,
                converted: None,
                rate,
                channels: 2,
                normalisation: music::Normalisation::Off,
                direct: false,
            },
        }
    }

    /// What the shell is told once `id` plays, after the engine's events
    /// before it.
    fn started(before: Vec<music::PlaybackEvent>, id: &str) -> (Option<u8>, u32, Quality) {
        let mut starts = Starts::default();
        for event in before {
            assert!(translate(event, &mut starts).is_none());
        }
        let playing = music::PlaybackEvent::Playing {
            id: Some(id.into()),
            at: Duration::ZERO,
        };
        match translate(playing, &mut starts) {
            Some(PlaybackEvent::Started {
                bit_depth,
                sample_rate,
                delivered,
                ..
            }) => (bit_depth, sample_rate, delivered),
            other => panic!("expected Started, got {other:?}"),
        }
    }

    #[test]
    fn what_the_engine_says_of_a_stream_fills_the_badge_of_any_service() {
        let flac = music::Encoding::Flac {
            depth: 24,
            rate: 96_000,
        };
        assert_eq!(
            started(vec![signal("a", Some(flac), 96_000)], "a"),
            (Some(24), 96_000, Quality::Lossless)
        );
        let vorbis = music::Encoding::Vorbis { kbps: 320 };
        assert_eq!(
            started(vec![signal("a", Some(vorbis), 44_100)], "a"),
            (None, 44_100, Quality::High),
            "lossy, whatever its bit rate"
        );
        for unnamed in [None, Some(music::Encoding::Other)] {
            assert_eq!(
                started(vec![signal("a", unnamed, 48_000)], "a"),
                (None, 0, Quality::Lossless),
                "an encoding nobody named is drawn as nothing, not guessed"
            );
        }
    }

    #[test]
    fn a_track_lined_up_keeps_its_own_signal_until_it_plays() {
        // The engine opens the next track while this one plays, at times
        // before it has said this one plays, and a seek opens this one
        // again: each start reads its own track's signal.
        let alac = music::Encoding::Alac { depth: 16 };
        let mp3 = music::Encoding::Mp3 { kbps: 128 };
        let mut starts = Starts::default();
        let play = |starts: &mut Starts, events: Vec<music::PlaybackEvent>| {
            events
                .into_iter()
                .filter_map(|event| translate(event, starts))
                .last()
        };
        let playing = |id: &str| music::PlaybackEvent::Playing {
            id: Some(id.into()),
            at: Duration::ZERO,
        };
        play(
            &mut starts,
            vec![
                signal("a", Some(mp3), 44_100),
                signal("b", Some(alac), 44_100),
                playing("a"),
            ],
        );
        let next = play(
            &mut starts,
            vec![signal("a", Some(mp3), 44_100), playing("b")],
        );
        assert!(
            matches!(
                next,
                Some(PlaybackEvent::Started {
                    bit_depth: Some(16),
                    delivered: Quality::Lossless,
                    ..
                })
            ),
            "{next:?}"
        );
        assert!(!starts.signals.contains_key(&"b".into()), "read once");
    }

    #[test]
    fn an_engine_starts_at_the_level_it_is_asked_for() {
        let engine = Recorder::default();
        let (out, _events) = tokio::sync::mpsc::unbounded_channel();
        let options = Options {
            quality: music::Quality::Low,
            ..Options::default()
        };
        attach(&engine, &options, 1.0, &Arc::default(), &out);
        assert_eq!(
            engine.0.lock().unwrap().first().map(String::as_str),
            Some("start low")
        );
    }

    #[test]
    fn a_failed_load_names_the_track_and_the_reason() {
        let event = translate(
            music::PlaybackEvent::Unavailable {
                id: Some("655911".into()),
                cause: music::Unplayable::Failed,
            },
            &mut Starts::default(),
        );
        match event {
            Some(PlaybackEvent::Failed { id, message }) => {
                assert_eq!(id, TrackId::from(655911));
                assert_eq!(message, "track not available for playback");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn a_track_kept_to_verified_apps_says_so_and_not_that_it_is_unavailable() {
        let refused = music::PlaybackEvent::Unavailable {
            id: Some("655911".into()),
            cause: music::Unplayable::Unverified,
        };
        let event = translate(refused, &mut Starts::default());
        assert!(
            matches!(&event, Some(PlaybackEvent::Failed { message, .. }) if message.contains("Widevine has verified")),
            "{event:?}"
        );
    }

    #[test]
    fn an_explicit_song_the_account_blocks_says_so_and_where_that_is_set() {
        let refused = music::PlaybackEvent::Unavailable {
            id: Some("655911".into()),
            cause: music::Unplayable::ExplicitBlocked {
                settings: "https://music.test/account/settings",
            },
        };
        match translate(refused, &mut Starts::default()) {
            Some(PlaybackEvent::Failed { id, message }) => {
                assert_eq!(id, TrackId::from(655911));
                assert_eq!(
                    message,
                    "the service blocks explicit songs for this account; its settings: https://music.test/account/settings"
                );
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn a_track_keeps_the_name_the_shell_gave_it_on_the_way_through_the_engine() {
        // Named otherwise, its end is taken for another track's, and the
        // queue stops after each song.
        for id in [
            music::TrackId::Provider("655911".into()),
            music::TrackId::Local("/music/A song.flac".into()),
            music::TrackId::Station("http://jazz.test/live".into()),
        ] {
            let asked = shell_id(&id);
            assert_eq!(shell_id(&engine_id(&asked)), asked);
        }
    }

    #[test]
    fn a_track_played_again_after_another_failed_to_load_starts_again() {
        let playing = |id: &str| music::PlaybackEvent::Playing {
            id: Some(id.into()),
            at: Duration::ZERO,
        };
        let mut starts = Starts::default();
        assert!(translate(playing("1"), &mut starts).is_some());
        let failed = music::PlaybackEvent::Unavailable {
            id: Some("2".into()),
            cause: music::Unplayable::Failed,
        };
        assert!(translate(failed, &mut starts).is_some());
        assert!(
            matches!(
                translate(playing("1"), &mut starts),
                Some(PlaybackEvent::Started { id: Some(id), .. }) if id == TrackId::from("1")
            ),
            "the engine loaded it afresh: a new listen, the position back at nought"
        );
    }

    /// What the shell hears of `script`: each time what it asks, if
    /// anything, then what the engine says.
    fn heard(script: Vec<(Option<Cmd>, music::PlaybackEvent)>) -> Vec<&'static str> {
        type Step = Box<dyn FnMut() -> music::PlaybackEvent + Send>;
        struct Scripted(std::vec::IntoIter<Step>);
        #[async_trait::async_trait]
        impl music::PlaybackEvents for Scripted {
            async fn next(&mut self) -> Option<music::PlaybackEvent> {
                Some(self.0.next()?())
            }
        }
        let segue = SharedSegue::default();
        let (out, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let steps = script.into_iter().map(|(cmd, said)| {
            let (segue, events) = (segue.clone(), out.clone());
            let mut step = Some((cmd, said));
            Box::new(move || {
                let (cmd, said) = step.take().expect("each step once");
                if let Some(cmd) = cmd {
                    let engine = Recorder::default();
                    command(Some(&engine), cmd, true, &mut 1.0, &segue, &events);
                }
                said
            }) as Step
        });
        let steps: Vec<Step> = steps.collect();
        forward_events(Box::new(Scripted(steps.into_iter())), out, segue);
        std::iter::from_fn(|| heard.try_recv().ok())
            .map(|event| match event {
                PlaybackEvent::Started {
                    bit_depth: Some(24),
                    ..
                } => "started",
                PlaybackEvent::Stream {
                    bit_depth: Some(24),
                    ..
                } => "stream",
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// The engine opening the stream of the song "1".
    fn opened() -> music::PlaybackEvent {
        let flac = music::Encoding::Flac {
            depth: 24,
            rate: 96_000,
        };
        signal("1", Some(flac), 96_000)
    }

    #[test]
    fn the_track_playing_chosen_again_starts_again_and_one_loaded_again_where_it_was_does_not() {
        let one = || TrackId::from("1");
        let at = Duration::from_secs(30);
        // What the shell asks, then the engine opening a stream and playing
        // it: once its own start, then for each of the loads of it again.
        let asked = [
            Some(Cmd::Play(one())),
            None,
            Some(Cmd::Play(one())),
            Some(Cmd::PlayAt(one(), at)),
            Some(Cmd::PausedAt(one(), at)),
            Some(Cmd::Reload(one(), at)),
            Some(Cmd::ReloadPaused(one(), at)),
        ];
        let playing = || music::PlaybackEvent::Playing {
            id: Some("1".into()),
            at,
        };
        let loads = asked.into_iter();
        let script = loads.flat_map(|cmd| [(cmd, opened()), (None, playing())]);
        let (started, stream) = ("started", "stream");
        assert_eq!(
            heard(script.collect()),
            [started, stream, started, started, started, stream, stream]
        );
    }

    #[test]
    fn a_track_sought_before_it_is_heard_starts_where_that_lands_once_it_plays() {
        let at = Duration::from_secs(10);
        let landed = || music::PlaybackEvent::Seeked {
            id: Some("1".into()),
            at,
        };
        let one = || TrackId::from("1");
        let played = vec![
            (Some(Cmd::Play(one())), opened()),
            (Some(Cmd::Seek(at)), landed()),
            (Some(Cmd::Seek(at)), landed()),
        ];
        assert_eq!(heard(played), ["started"], "once");
        let paused = vec![
            (Some(Cmd::PausedAt(one(), Duration::ZERO)), opened()),
            (Some(Cmd::Seek(at)), landed()),
        ];
        assert!(heard(paused).is_empty(), "not while it is paused");
        let resumed = vec![
            (Some(Cmd::PausedAt(one(), Duration::ZERO)), opened()),
            (Some(Cmd::Seek(at)), landed()),
            (Some(Cmd::Resume), landed()),
        ];
        assert_eq!(heard(resumed), ["started"], "but as it is resumed");
    }

    #[test]
    fn a_load_that_timed_out_points_at_the_connection_not_the_track() {
        let event = translate(
            music::PlaybackEvent::Unavailable {
                id: Some("655911".into()),
                cause: music::Unplayable::TimedOut,
            },
            &mut Starts::default(),
        );
        assert!(
            matches!(&event, Some(PlaybackEvent::Failed { message, .. }) if message.contains("connection")),
            "got {event:?}"
        );
        assert!(matches!(
            translate(music::PlaybackEvent::Blocked, &mut Starts::default()),
            Some(PlaybackEvent::Error(message)) if message.contains("network")
        ));
    }

    #[test]
    fn the_rest_of_what_the_engine_says_reaches_the_shell_in_its_own_words() {
        let tell = |event| translate(event, &mut Starts::default());
        let id = || Some("7".into());
        let at = Duration::from_secs(12);
        assert!(matches!(
            tell(music::PlaybackEvent::Position { id: id(), at }),
            Some(PlaybackEvent::Position(got)) if got == at
        ));
        assert!(matches!(
            tell(music::PlaybackEvent::Downloaded { id: id() }),
            Some(PlaybackEvent::Downloaded(got)) if got == TrackId::from("7")
        ));
        assert!(matches!(
            tell(music::PlaybackEvent::Throttled { id: id() }),
            Some(PlaybackEvent::Throttled { id, message })
                if id == TrackId::from("7") && message.contains("rate limiting")
        ));
        assert!(matches!(
            tell(music::PlaybackEvent::Refused),
            Some(PlaybackEvent::Error(message)) if message.contains("playback keys")
        ));
        let plans = "https://tidal.com/pricing";
        assert!(matches!(
            tell(music::PlaybackEvent::Unsubscribed { upgrade: plans }),
            Some(PlaybackEvent::Error(message)) if message.contains(plans)
        ));
    }

    /// Track 1 already announced to the shell.
    fn playing_one() -> Starts {
        Starts {
            announced: Some("1".into()),
            ..Starts::default()
        }
    }

    #[test]
    fn a_gated_load_expires_the_session() {
        let mut starts = playing_one();
        assert!(matches!(
            translate(music::PlaybackEvent::Gated, &mut starts),
            Some(PlaybackEvent::SessionExpired)
        ));
    }

    #[test]
    fn the_end_of_a_track_clears_the_announcement() {
        // So the same track played twice in a row is announced twice.
        let mut starts = playing_one();
        assert!(matches!(
            translate(
                music::PlaybackEvent::Ended {
                    id: Some("1".into())
                },
                &mut starts
            ),
            Some(PlaybackEvent::Finished(Some(id))) if id == TrackId::from("1")
        ));
        assert_eq!(starts.announced, None);
    }

    #[test]
    fn what_the_shell_already_knows_is_not_repeated() {
        let mut starts = playing_one();
        for event in [
            music::PlaybackEvent::Paused {
                id: Some("1".into()),
                at: Duration::ZERO,
            },
            music::PlaybackEvent::Seeked {
                id: Some("1".into()),
                at: Duration::from_secs(3),
            },
            music::PlaybackEvent::Playing {
                id: Some("1".into()),
                at: Duration::from_secs(3),
            },
        ] {
            assert!(
                translate(event.clone(), &mut starts).is_none(),
                "{event:?} reached the shell"
            );
        }
    }

    /// An engine that writes down what it was asked, and a stream that
    /// ends at once, so the command thread can be driven to the end. The
    /// `true` ones are engines a factory started, and note when they end;
    /// the fixed ones read their settings only as they start, as Spotify's
    /// Soloist does.
    #[derive(Clone, Default)]
    struct Recorder(Arc<Mutex<Vec<String>>>, bool, bool);

    impl Drop for Recorder {
        fn drop(&mut self) {
            // Not through a lock that unwraps: a failed assertion holds
            // it poisoned, and a panic in a drop aborts the whole run.
            if let (true, Ok(mut calls)) = (self.1, self.0.lock()) {
                calls.push("end".into());
            }
        }
    }

    impl Recorder {
        fn note(&self, call: String) {
            self.0.lock().unwrap().push(call);
        }
    }

    impl music::Player for Recorder {
        fn load(&self, id: &music::TrackId, at: Duration, seamless: bool) -> anyhow::Result<()> {
            self.note(format!("load {id} {}s seamless={seamless}", at.as_secs()));
            Ok(())
        }
        fn load_paused_at(&self, id: &music::TrackId, at: Duration) -> anyhow::Result<()> {
            self.note(format!("load {id} {}s paused", at.as_secs()));
            Ok(())
        }
        fn preload(&self, id: &music::TrackId, segue: bool) -> anyhow::Result<()> {
            self.note(format!("preload {id} segue={segue}"));
            Ok(())
        }
        fn unline(&self) {
            self.note("unline".into());
        }
        fn within(&self, collection: Option<&music::connect::Collection>) {
            if let Some(collection) = collection {
                self.note(format!("within {collection:?}"));
            }
        }
        fn lineup(&self, queue: music::connect::QueueWindow) {
            let ahead: Vec<String> = queue.upcoming.into_iter().map(|t| t.id).collect();
            self.note(format!("then {}", ahead.join(" ")));
        }
        fn repeat(&self, mode: music::connect::Repeat) {
            self.note(format!("repeat {mode:?}"));
        }
        fn play(&self) {
            self.note("play".into());
        }
        fn pause(&self) {
            self.note("pause".into());
        }
        fn seek(&self, to: Duration) {
            self.note(format!("seek {}s", to.as_secs()));
        }
        fn set_gain(&self, gain: f32) {
            self.note(format!("gain {gain}"));
        }
        fn retune(&self, tuning: music::Tuning) -> bool {
            let (normalised, quality) = (tuning.normalisation, tuning.ask.quality.id());
            self.note(format!("retune normalisation={normalised} {quality}"));
            !self.2
        }
    }

    struct Silent;

    #[async_trait::async_trait]
    impl music::PlaybackEvents for Silent {
        async fn next(&mut self) -> Option<music::PlaybackEvent> {
            None
        }
    }

    impl music::PlaybackFactory for Recorder {
        fn start(
            &self,
            config: music::PlaybackConfig,
        ) -> (Box<dyn music::Player>, Box<dyn music::PlaybackEvents>) {
            self.note(format!("start {}", config.tuning.ask.quality.id()));
            (
                Box::new(Recorder(self.0.clone(), true, self.2)),
                Box::new(Silent),
            )
        }
    }

    #[test]
    fn a_stop_ends_the_engine_and_the_next_track_starts_another_like_it() {
        // Stopped, nothing holds the stream or the output; what follows
        // starts afresh, at the quality and level the last one had.
        let engine = Recorder::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let (out, _events) = tokio::sync::mpsc::unbounded_channel();
        let id = |s: &str| TrackId::from(s);
        for cmd in [
            Cmd::Volume(0.5),
            Cmd::Attach {
                factory: Arc::new(engine.clone()),
                options: Options::default(),
            },
            Cmd::Play(id("a")),
            Cmd::Stop,
            // Nothing to act on, and no engine started for it.
            Cmd::Pause,
            Cmd::Resume,
            Cmd::Seek(Duration::from_secs(3)),
            Cmd::Preload(id("x")),
            // Kept for the next one.
            Cmd::Volume(0.25),
            Cmd::PlayAt(id("b"), Duration::from_secs(9)),
        ] {
            tx.send(cmd).unwrap();
        }
        drop(tx);
        forward_commands(rx, out);

        assert_eq!(
            *engine.0.lock().unwrap(),
            [
                "start hi-res",
                "gain 0.5",
                "load a 0s seamless=false",
                "end",
                "start hi-res",
                "gain 0.25",
                "load b 9s seamless=false",
                "end",
            ]
        );
    }

    #[test]
    fn what_another_app_asks_of_the_engine_reaches_the_shell() {
        use music::connect::Command;
        let asked = music::PlaybackEvent::Commanded(Command::Next);
        let told = translate(asked, &mut Starts::default());
        let next = |event| matches!(event, PlaybackEvent::Commanded(Command::Next));
        assert!(told.is_some_and(next));
    }

    #[test]
    fn the_queue_is_told_to_the_engine_before_its_track_and_to_the_next_engine_as_it_starts() {
        use music::connect::{Collection, QueuedTrack, Repeat};
        let engine = Recorder::default();
        let mut commands = Commands::new(tokio::sync::mpsc::unbounded_channel().0);
        let shared = |ahead: &[&str], repeat| {
            let mut shared = Shared {
                within: Some(Collection::Album("al".into())),
                repeat,
                ..Shared::default()
            };
            let ahead = ahead.iter().map(|id| QueuedTrack::new((*id).into(), false));
            shared.queue.upcoming = ahead.collect();
            Cmd::Share(shared)
        };
        let play = |id: &str| Cmd::Play(TrackId::from(id));
        let mut asked = |cmds: Vec<Cmd>| {
            cmds.into_iter().for_each(|cmd| commands.handle(cmd));
            std::mem::take(&mut *engine.0.lock().unwrap())
        };
        let attach = Cmd::Attach {
            factory: Arc::new(engine.clone()),
            options: Options::default(),
        };
        let heard = asked(vec![attach, shared(&["b", "c"], Repeat::All), play("a")]);
        let within = r#"within Album("al")"#;
        let load = "load a 0s seamless=false";
        let start = ["start hi-res", "gain 1", "then b c", "repeat All"];
        assert_eq!(heard, [&start[..], &[within, load]].concat());
        // Each change by itself, as it plays.
        assert_eq!(asked(vec![shared(&["c"], Repeat::All)]), ["then c"]);
        assert_eq!(asked(vec![shared(&["c"], Repeat::One)]), ["repeat One"]);
        // What it plays inside is of one load: said again before the next.
        assert_eq!(asked(vec![play("a")]), [within, load]);
        let heard = asked(vec![Cmd::Stop, play("a")]);
        let again = ["end", "start hi-res", "gain 1", "then c", "repeat One"];
        assert_eq!(heard, [&again[..], &[within, load]].concat());
    }

    #[test]
    fn an_attach_starts_nothing_until_a_track_plays_and_ends_the_one_running() {
        // Signed in, or a setting changed, with nothing to play: the output
        // stays free. With a track, the shell picks it up where it was.
        let engine = Recorder::default();
        let mut commands = Commands::new(tokio::sync::mpsc::unbounded_channel().0);
        let attach = |quality| Cmd::Attach {
            factory: Arc::new(engine.clone()),
            options: Options {
                quality,
                ..Options::default()
            },
        };
        commands.handle(attach(music::Quality::Lossless));
        assert!(engine.0.lock().unwrap().is_empty());
        commands.handle(Cmd::Play(TrackId::from("a")));
        commands.handle(attach(music::Quality::Low));
        commands.handle(Cmd::Reload(TrackId::from("a"), Duration::from_secs(5)));
        assert_eq!(
            *engine.0.lock().unwrap(),
            [
                "start lossless",
                "gain 1",
                "load a 0s seamless=false",
                "end",
                "start low",
                "gain 1",
                "load a 5s seamless=false",
            ]
        );
    }

    #[test]
    fn a_station_plays_on_the_engine_of_stations_and_a_track_after_it_on_the_services() {
        // A station belongs to no account: sonora's engine of files and
        // stations plays it, whatever the service, at the level kept.
        let (service, radio) = (Recorder::default(), Recorder::default());
        let mut commands = Commands {
            stations: Some(Arc::new(radio.clone())),
            ..Commands::new(tokio::sync::mpsc::unbounded_channel().0)
        };
        let station = || TrackId::from("station:http://radio.test/live");
        for cmd in [
            Cmd::Volume(0.5),
            Cmd::Attach {
                factory: Arc::new(service.clone()),
                options: Options::default(),
            },
            Cmd::Play(TrackId::from("a")),
            // Nothing is lined up behind a track on another engine.
            Cmd::Preload(station()),
            Cmd::Play(station()),
            Cmd::Pause,
            Cmd::Preload(TrackId::from("b")),
            Cmd::Resume,
            Cmd::PausedAt(station(), Duration::ZERO),
            Cmd::Play(TrackId::from("b")),
        ] {
            commands.handle(cmd);
        }
        assert_eq!(
            *service.0.lock().unwrap(),
            [
                "start hi-res",
                "gain 0.5",
                "load a 0s seamless=false",
                "end",
                "start hi-res",
                "gain 0.5",
                "load b 0s seamless=false",
            ]
        );
        assert_eq!(
            *radio.0.lock().unwrap(),
            [
                "start hi-res",
                "gain 0.5",
                "load station:http://radio.test/live 0s seamless=false",
                "pause",
                "play",
                "load station:http://radio.test/live 0s paused",
                "end",
            ]
        );
    }

    #[test]
    fn a_track_loaded_again_paused_starts_an_engine_and_stays_paused_on_it() {
        // Loaded to play and paused after, it was heard a moment.
        let engine = Recorder::default();
        let mut commands = Commands::new(tokio::sync::mpsc::unbounded_channel().0);
        commands.handle(Cmd::Attach {
            factory: Arc::new(engine.clone()),
            options: Options::default(),
        });
        commands.handle(Cmd::ReloadPaused(
            TrackId::from("a"),
            Duration::from_secs(5),
        ));
        assert_eq!(
            *engine.0.lock().unwrap(),
            ["start hi-res", "gain 1", "load a 5s paused"]
        );
    }

    /// The settings by default, with these two changed.
    fn tuned(normalisation: bool, quality: music::Quality) -> Options {
        Options {
            normalisation,
            quality,
            ..Options::default()
        }
    }

    #[test]
    fn the_engine_running_takes_new_settings_and_a_new_quality_asks_for_its_track_again() {
        // Normalisation is heard as the track plays. A new quality reaches
        // only what is fetched next, so the track is asked for again, on
        // the same engine. Before any engine, they are the first one's.
        let engine = Recorder::default();
        let (out, mut events) = tokio::sync::mpsc::unbounded_channel();
        let mut commands = Commands::new(out);
        let id = |s: &str| TrackId::from(s);
        commands.handle(Cmd::Attach {
            factory: Arc::new(engine.clone()),
            options: Options::default(),
        });
        for cmd in [
            Cmd::Retune(tuned(false, music::Quality::Lossless)),
            Cmd::Play(id("a")),
            Cmd::Retune(tuned(true, music::Quality::Lossless)),
        ] {
            commands.handle(cmd);
        }
        assert!(events.try_recv().is_err(), "nothing to ask for again");
        commands.handle(Cmd::Retune(tuned(true, music::Quality::Low)));
        assert!(matches!(events.try_recv(), Ok(PlaybackEvent::Reload)));
        commands.handle(Cmd::Reload(id("a"), Duration::from_secs(5)));
        assert_eq!(
            *engine.0.lock().unwrap(),
            [
                "start lossless",
                "gain 1",
                "load a 0s seamless=false",
                "retune normalisation=true lossless",
                "retune normalisation=true low",
                "load a 5s seamless=false",
            ]
        );
    }

    #[test]
    fn an_engine_that_reads_its_settings_only_as_it_starts_ends_for_one_that_has_them() {
        let engine = Recorder(Arc::default(), false, true);
        let (out, mut events) = tokio::sync::mpsc::unbounded_channel();
        let mut commands = Commands::new(out);
        let id = |s: &str| TrackId::from(s);
        commands.handle(Cmd::Attach {
            factory: Arc::new(engine.clone()),
            options: Options::default(),
        });
        commands.handle(Cmd::Play(id("a")));
        commands.handle(Cmd::Retune(tuned(true, music::Quality::Low)));
        assert!(matches!(events.try_recv(), Ok(PlaybackEvent::Reload)));
        commands.handle(Cmd::Reload(id("a"), Duration::from_secs(5)));
        assert_eq!(
            *engine.0.lock().unwrap(),
            [
                "start hi-res",
                "gain 1",
                "load a 0s seamless=false",
                "retune normalisation=true low",
                "end",
                "start low",
                "gain 1",
                "load a 5s seamless=false",
            ]
        );
    }

    #[test]
    fn a_track_taken_back_is_no_longer_joined() {
        // Lined up, then what follows changed: the next play of it is a
        // fresh load, not the join the engine no longer has.
        let engine = Recorder::default();
        let mut commands = Commands::new(tokio::sync::mpsc::unbounded_channel().0);
        let id = |s: &str| TrackId::from(s);
        commands.handle(Cmd::Attach {
            factory: Arc::new(engine.clone()),
            options: Options::default(),
        });
        for cmd in [Cmd::Play(id("a")), Cmd::Preload(id("b")), Cmd::Unline] {
            commands.handle(cmd);
        }
        lock(&commands.segue).ended();
        commands.handle(Cmd::Play(id("b")));
        assert_eq!(
            engine.0.lock().unwrap()[3..],
            ["preload b segue=true", "unline", "load b 0s seamless=false"]
        );
    }

    #[test]
    fn with_gapless_off_the_next_track_is_fetched_but_not_joined() {
        // Fetched ahead, so it starts at once, but not lined up: the
        // engine joins whatever track it is given as the segue.
        let engine = Recorder::default();
        let mut commands = Commands::new(tokio::sync::mpsc::unbounded_channel().0);
        let id = |s: &str| TrackId::from(s);
        commands.handle(Cmd::Attach {
            factory: Arc::new(engine.clone()),
            options: Options {
                gapless: false,
                ..Options::default()
            },
        });
        commands.handle(Cmd::Play(id("a")));
        commands.handle(Cmd::Preload(id("b")));
        lock(&commands.segue).ended();
        commands.handle(Cmd::Play(id("b")));
        assert_eq!(
            *engine.0.lock().unwrap(),
            [
                "start hi-res",
                "gain 1",
                "load a 0s seamless=false",
                "preload b segue=false",
                "load b 0s seamless=false",
            ]
        );
    }

    #[test]
    fn a_play_at_an_offset_forgets_the_track_lined_up() {
        // Joined by the engine, then started over at an offset, playing or
        // paused: a later play of the same track is a fresh load, not a
        // seamless join.
        let b = TrackId::from("b");
        let at = Duration::from_secs(5);
        for load in [
            Cmd::PlayAt(b.clone(), at),
            Cmd::PausedAt(b.clone(), at),
            Cmd::Reload(b.clone(), at),
            Cmd::ReloadPaused(b.clone(), at),
        ] {
            let segue: SharedSegue = Arc::new(Mutex::new(Segue {
                lined_up: Some(b.clone()),
                joined: Some(b.clone()),
                ..Segue::default()
            }));
            let (out, _events) = tokio::sync::mpsc::unbounded_channel();
            let mut volume = 1.0;
            command(None, load, true, &mut volume, &segue, &out);
            let after = lock(&segue);
            assert_eq!(
                (after.lined_up.as_ref(), after.joined.as_ref()),
                (None, None)
            );
        }
    }

    #[test]
    fn each_command_reaches_the_engine_as_one_call_and_a_play_before_sign_in_fails() {
        let engine = Recorder::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let (out, mut events) = tokio::sync::mpsc::unbounded_channel();
        let id = |s: &str| TrackId::from(s);
        for cmd in [
            Cmd::Play(id("early")),
            // Kept for the engine that starts later, clamped.
            Cmd::Volume(0.25),
            Cmd::Pause,
            Cmd::Attach {
                factory: Arc::new(engine.clone()),
                options: Options::default(),
            },
            // Nothing running to take it: kept for the one that starts.
            Cmd::Retune(Options::default()),
            Cmd::Play(id("a")),
            Cmd::Preload(id("b")),
            // Lined up but not joined: a skip to it is a fresh load.
            Cmd::Play(id("b")),
            Cmd::PlayAt(id("c"), Duration::from_secs(30)),
            Cmd::Pause,
            Cmd::Resume,
            Cmd::Seek(Duration::from_secs(12)),
            Cmd::Volume(4.0),
            Cmd::Stop,
            // Another one: a fresh engine, at the level kept, for the
            // track that follows.
            Cmd::Retune(tuned(false, music::Quality::Low)),
            Cmd::Play(id("d")),
            // Changed while one plays: the same engine takes it.
            Cmd::Retune(tuned(false, music::Quality::High)),
            Cmd::Play(id("e")),
        ] {
            tx.send(cmd).unwrap();
        }
        drop(tx);
        forward_commands(rx, out);

        assert_eq!(
            *engine.0.lock().unwrap(),
            [
                "start hi-res",
                "gain 0.25",
                "load a 0s seamless=false",
                "preload b segue=true",
                "load b 0s seamless=false",
                "load c 30s seamless=false",
                "pause",
                "play",
                "seek 12s",
                "gain 1",
                "end",
                "start low",
                "gain 1",
                "load d 0s seamless=false",
                "retune normalisation=false high",
                "load e 0s seamless=false",
                "end",
            ]
        );
        assert!(matches!(
            events.try_recv(),
            Ok(PlaybackEvent::Failed { id, message })
                if id.as_str() == "early" && message.contains("sign in")
        ));
    }
}
