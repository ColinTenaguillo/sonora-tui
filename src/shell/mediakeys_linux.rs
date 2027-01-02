//! MPRIS, the D-Bus interface every Linux desktop uses to find media players.
//!
//! Registering here is what makes the keyboard's play/pause and next keys
//! reach this app, and what puts the track in the desktop's own player
//! widget. A command becomes the [`Action`] the keyboard sends, or does what
//! its key would, so there is one path through the app however it arrives.

use std::hash::{BuildHasher as _, RandomState};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures::future::OptionFuture;
use mpris_server::zbus::fdo;
use mpris_server::{
    LoopStatus, Metadata, PlaybackRate, PlaybackStatus, PlayerInterface, Property, RootInterface,
    Server, Signal, Time, TrackId, Volume,
};

use super::mediakeys::{jumped, Asked, State, StateReceiver};
use super::Action;
use crate::notify::{picture_paths, write_first, COVER_WAIT};
use crate::playback::Repeat;

/// The name this appears under on D-Bus. The prefix is fixed by the spec,
/// and a bus name takes no hyphen.
const BUS_NAME: &str = "sonora_tui";

struct Player {
    actions: tokio::sync::mpsc::UnboundedSender<Action>,
    state: StateReceiver,
    /// The last cover fetched.
    art: tokio::sync::watch::Receiver<Art>,
    /// Hashes the track ids, by a key drawn at random: none can be told from
    /// its hash, even by trying likely ones.
    ids: RandomState,
}

/// A cover, after the address it was fetched from.
type Art = Option<(String, Picture)>;

/// The file a cover is in, which goes with this.
struct Picture(PathBuf);

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Player {
    fn now(&self) -> State {
        self.state.borrow().clone()
    }

    /// Where the desktop finds `cover`: always a file. The address of one on
    /// a Subsonic or Plex server signs in to the account, and every program
    /// on the session bus can read what is told here. A public one goes the
    /// same way, since a track that waits in the bar, not loaded yet, does
    /// not say that its cover is private. Nothing for one yet to be fetched.
    fn art_url(&self, cover: &str) -> Option<String> {
        if cover.starts_with("file://") {
            return Some(cover.to_owned());
        }
        let art = self.art.borrow();
        let (_, picture) = art.as_ref().filter(|(of, _)| of == cover)?;
        let file = reqwest::Url::from_file_path(&picture.0);
        file.ok().map(String::from)
    }

    /// Hand a command to the app the way a keystroke would.
    ///
    /// A closed channel means the app is shutting down, which is not worth
    /// reporting to D-Bus as a failure.
    fn send(&self, action: Action) -> fdo::Result<()> {
        let _ = self.actions.send(action);
        Ok(())
    }

    /// Have a property set, and wait until `done` says the app has it: the
    /// bus tells at once what it reads back here, and a slider let go at
    /// eighty would jump to the forty it came from. Not for long, as the app
    /// may have none of it.
    async fn set(
        &self,
        asked: Asked,
        done: impl FnMut(&State) -> bool + Send,
    ) -> mpris_server::zbus::Result<()> {
        const SETTLED: Duration = Duration::from_millis(200);
        self.send(Action::Asked(asked))?;
        let mut state = self.state.clone();
        let _ = tokio::time::timeout(SETTLED, state.wait_for(done)).await;
        Ok(())
    }

    /// What the desktop calls `track`. The spec wants an object path, which
    /// takes letters, digits and `_` alone: not a file's path, nor the hyphen
    /// of a YouTube id. The hash of an id is as unique, and says nothing of a
    /// station's, which is its address and may carry the listener's token.
    fn named(&self, track: &crate::domain::TrackId) -> Option<TrackId> {
        let id = self.ids.hash_one(track);
        TrackId::try_from(format!("/dev/sonora_tui/track/{id:016x}")).ok()
    }
}

fn time(at: Duration) -> Time {
    Time::from_micros(at.as_micros().try_into().unwrap_or(i64::MAX))
}

fn looped(repeat: Repeat) -> LoopStatus {
    match repeat {
        Repeat::Off => LoopStatus::None,
        Repeat::All => LoopStatus::Playlist,
        Repeat::One => LoopStatus::Track,
    }
}

impl RootInterface for Player {
    async fn identity(&self) -> fdo::Result<String> {
        Ok("sonora-tui".into())
    }
    async fn desktop_entry(&self) -> fdo::Result<String> {
        Ok(String::new())
    }
    async fn supported_uri_schemes(&self) -> fdo::Result<Vec<String>> {
        Ok(Vec::new())
    }
    async fn supported_mime_types(&self) -> fdo::Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// No window to raise: this is a terminal application.
    async fn can_raise(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn raise(&self) -> fdo::Result<()> {
        Ok(())
    }
    /// The desktop must not be able to close the app: `q` does that, and a
    /// stray quit from a player widget would drop the user's session.
    async fn can_quit(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn quit(&self) -> fdo::Result<()> {
        Ok(())
    }
    async fn fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn set_fullscreen(&self, _: bool) -> mpris_server::zbus::Result<()> {
        Ok(())
    }
    async fn can_set_fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn has_track_list(&self) -> fdo::Result<bool> {
        Ok(false)
    }
}

impl PlayerInterface for Player {
    async fn next(&self) -> fdo::Result<()> {
        self.send(Action::QueueNext)
    }
    async fn previous(&self) -> fdo::Result<()> {
        self.send(Action::QueuePrevious)
    }
    async fn play_pause(&self) -> fdo::Result<()> {
        self.send(Action::TogglePause)
    }

    /// Play and pause are one key on a keyboard, but the desktop sends them
    /// separately -- a widget's play button when already playing must not
    /// pause. Both are toggles here, guarded by the state so they only fire
    /// when they would change something.
    async fn play(&self) -> fdo::Result<()> {
        if self.now().playing {
            return Ok(());
        }
        self.send(Action::TogglePause)
    }
    async fn pause(&self) -> fdo::Result<()> {
        if !self.now().playing {
            return Ok(());
        }
        self.send(Action::TogglePause)
    }
    async fn stop(&self) -> fdo::Result<()> {
        // Nothing in the app stops outright; pausing is the nearest thing
        // that leaves the user where they were.
        self.pause().await
    }

    async fn seek(&self, offset: Time) -> fdo::Result<()> {
        let by = Duration::from_micros(offset.as_micros().unsigned_abs());
        self.send(Action::Asked(match offset.is_negative() {
            true => Asked::Back(by),
            false => Asked::Ahead(by),
        }))
    }
    /// One for another track was asked before that one ended, and the spec
    /// has it dropped, as it has a place before the start or past the end.
    async fn set_position(&self, track: TrackId, at: Time) -> fdo::Result<()> {
        let Some(playing) = self.now().track else {
            return Ok(());
        };
        let to = Duration::from_micros(at.as_micros().unsigned_abs());
        let past = !playing.duration.is_zero() && to > playing.duration;
        if self.named(&playing.id) != Some(track) || at.is_negative() || past {
            return Ok(());
        }
        self.send(Action::Asked(Asked::To(to)))
    }
    async fn open_uri(&self, _: String) -> fdo::Result<()> {
        Ok(())
    }

    async fn playback_status(&self) -> fdo::Result<PlaybackStatus> {
        let state = self.now();
        Ok(match (state.track.is_some(), state.playing) {
            (false, _) => PlaybackStatus::Stopped,
            (true, true) => PlaybackStatus::Playing,
            (true, false) => PlaybackStatus::Paused,
        })
    }

    async fn metadata(&self) -> fdo::Result<Metadata> {
        let state = self.now();
        let Some(track) = state.track else {
            return Ok(Metadata::new());
        };
        let mut metadata = Metadata::new();
        metadata.set_title(Some(track.title));
        metadata.set_artist(Some(vec![track.artist]));
        metadata.set_album(Some(track.album));
        metadata.set_length(time(track.duration).into());
        metadata.set_art_url(track.cover.and_then(|cover| self.art_url(&cover)));
        metadata.set_trackid(self.named(&track.id));
        Ok(metadata)
    }

    async fn can_go_next(&self) -> fdo::Result<bool> {
        Ok(self.now().can_next)
    }
    async fn can_go_previous(&self) -> fdo::Result<bool> {
        Ok(self.now().can_previous)
    }
    async fn can_play(&self) -> fdo::Result<bool> {
        Ok(self.now().track.is_some())
    }
    async fn can_pause(&self) -> fdo::Result<bool> {
        Ok(self.now().track.is_some())
    }
    async fn can_seek(&self) -> fdo::Result<bool> {
        Ok(self.now().can_seek)
    }
    async fn can_control(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn position(&self) -> fdo::Result<Time> {
        Ok(time(self.now().position))
    }
    async fn rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(1.0)
    }
    async fn set_rate(&self, _: PlaybackRate) -> mpris_server::zbus::Result<()> {
        Ok(())
    }
    async fn minimum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(1.0)
    }
    async fn maximum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(1.0)
    }
    async fn volume(&self) -> fdo::Result<Volume> {
        Ok(self.now().volume.into())
    }
    async fn set_volume(&self, level: Volume) -> mpris_server::zbus::Result<()> {
        // The app keeps it to the hundredth, from none to full.
        let kept = level.clamp(0.0, 1.0);
        let near = move |state: &State| (f64::from(state.volume) - kept).abs() < 0.01;
        self.set(Asked::Volume(level), near).await
    }
    async fn shuffle(&self) -> fdo::Result<bool> {
        Ok(self.now().shuffled)
    }
    async fn set_shuffle(&self, on: bool) -> mpris_server::zbus::Result<()> {
        self.set(Asked::Shuffle(on), move |state| state.shuffled == on)
            .await
    }
    async fn loop_status(&self) -> fdo::Result<LoopStatus> {
        Ok(looped(self.now().repeat))
    }
    async fn set_loop_status(&self, status: LoopStatus) -> mpris_server::zbus::Result<()> {
        let repeat = match status {
            LoopStatus::None => Repeat::Off,
            LoopStatus::Playlist => Repeat::All,
            LoopStatus::Track => Repeat::One,
        };
        self.set(Asked::Repeat(repeat), move |state| state.repeat == repeat)
            .await
    }
}

/// Register with the desktop, and keep it told what is playing.
///
/// Failure is not fatal: a machine with no session bus -- a container, a
/// headless box -- simply has no media keys, and the app is still usable.
pub fn spawn(actions: tokio::sync::mpsc::UnboundedSender<Action>, state: StateReceiver) {
    tokio::spawn(async move {
        let watch = state.clone();
        // Before the name is on the bus: what changes while it is being
        // registered is told once it is.
        let told = (watch.borrow().clone(), Instant::now());
        let (fetched, art) = tokio::sync::watch::channel(None);
        let player = Player {
            actions,
            state,
            art,
            ids: RandomState::new(),
        };
        let server = match Server::new(BUS_NAME, player).await {
            Ok(server) => server,
            Err(e) => {
                tracing::info!("no media-key integration: {e}");
                return;
            }
        };
        tracing::info!("registered with the desktop as {BUS_NAME}");
        tell(server, watch, told, fetched).await;
    });
}

/// Keep the desktop told what plays, and with its cover, for as long as the
/// app runs.
async fn tell(
    server: Server<Player>,
    mut watch: StateReceiver,
    mut told: (State, Instant),
    fetched: tokio::sync::watch::Sender<Art>,
) {
    // Named once: naming it looks on disk for an older app's folders.
    let runtime = crate::config::paths::runtime_dir();
    let mut wanted = None;
    let mut fetching = OptionFuture::default();
    loop {
        let now = watch.borrow_and_update().clone();
        let cover = now.cover();
        if cover != wanted {
            // One on disk already, or that the last track had too, is there.
            let missing = cover
                .clone()
                .filter(|(_, url)| server.imp().art_url(url).is_none());
            fetching = missing
                .map(|(_, url)| Box::pin(fetch(runtime.as_deref(), url)))
                .into();
            wanted = cover;
        }
        announce(&server, &mut told, now).await;
        tokio::select! {
            changed = watch.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            Some(art) = &mut fetching => {
                fetching = None.into();
                if art.is_some() {
                    fetched.send_replace(art);
                    if let Ok(metadata) = server.imp().metadata().await {
                        let _ = server.properties_changed([Property::Metadata(metadata)]).await;
                    }
                }
            }
        }
    }
}

/// The cover at `url` in a file, or nothing when it cannot be had. Given up
/// midway, for a track skipped, it leaves no file: nothing waits between the
/// writing of one and the [`Picture`] that removes it.
async fn fetch(runtime: Option<&Path>, url: String) -> Art {
    let read = tokio::time::timeout(COVER_WAIT, super::artwork::cover_bytes(&url));
    let bytes = read.await.ok()??;
    // A name of its own, since desktops keep a picture by where it is, and
    // one drawn at random, that says nothing of the address.
    let name = format!("mpris-{:016x}", RandomState::new().hash_one(()));
    let file = write_first(picture_paths(runtime, &name, &bytes), &bytes).await?;
    Some((url, Picture(file)))
}

/// Tell the desktop what `now` has that it was not `told`, with when it was.
async fn announce(server: &Server<Player>, told: &mut (State, Instant), now: State) {
    let changed = told.0.differs_from(&now);
    if !changed && !jumped(&told.0, &now, told.1.elapsed()) {
        return;
    }
    if changed {
        // Every property carries its value on this bus, so they are
        // built from the state that just arrived rather than read back.
        let player = server.imp();
        let status = player.playback_status().await;
        if let (Ok(status), Ok(metadata)) = (status, player.metadata().await) {
            let _ = server
                .properties_changed([
                    Property::PlaybackStatus(status),
                    Property::Metadata(metadata),
                    Property::CanGoNext(now.can_next),
                    Property::CanGoPrevious(now.can_previous),
                    Property::CanPlay(now.track.is_some()),
                    Property::CanPause(now.track.is_some()),
                    Property::CanSeek(now.can_seek),
                    Property::Volume(now.volume.into()),
                    Property::Shuffle(now.shuffled),
                    Property::LoopStatus(looped(now.repeat)),
                ])
                .await;
        }
    }
    // With every change too: no property announces the position, and a
    // desktop's own clock would add up the strays too short to be jumps.
    // Last, so that a new track is known before where it is.
    let position = time(now.position);
    let _ = server.emit(Signal::Seeked { position }).await;
    *told = (now, Instant::now());
}
