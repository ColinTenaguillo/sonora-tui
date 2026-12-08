//! The macOS media keys, through `MPRemoteCommandCenter`.
//!
//! The keys are delivered to whatever has registered with the system, and
//! registering needs a Core Foundation run loop on the **main** thread. A
//! terminal application has no such loop of its own, so [`run_with_main_loop`]
//! makes one: the loop keeps the main thread and the whole app moves to a
//! second thread with the tokio runtime on it.
//!
//! That is the same shape a windowed application has, without the window.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use apple_cf::cf::CFRunLoop;
use mediaplayer::now_playing::{NowPlayingInfo, NowPlayingInfoCenter, PlaybackState};
use mediaplayer::remote_commands::{
    CommandEvent, CommandToken, HandlerStatus, RemoteCommandCenter,
};
use mediaplayer::Artwork;

use super::mediakeys::{State, StateReceiver};
use super::Action;

/// Run `app` with a Core Foundation run loop on the main thread.
///
/// The media keys are only delivered to a process running such a loop, and
/// it has to be the main thread -- Cocoa refuses anywhere else. So the app
/// itself goes to another thread, and this one does nothing but pump events
/// until the app is done.
pub fn run_with_main_loop<F, Fut>(app: F)
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = ()>,
{
    let finished = Arc::new(AtomicBool::new(false));

    let done = finished.clone();
    std::thread::spawn(move || {
        match tokio::runtime::Runtime::new() {
            Ok(runtime) => runtime.block_on(app()),
            Err(e) => eprintln!("could not start the runtime: {e}"),
        }
        done.store(true, Ordering::Release);
        // Wake the loop below, which is otherwise asleep for up to a second.
        CFRunLoop::main().stop();
    });

    // The sign-in windows the app asks for open here, on the main thread.
    let mut windows = super::signin_window::Host::install();
    // A bounded run rather than a blocking one: the flag above is what ends
    // this, and an unbounded loop would need the stop to land exactly right
    // to be seen. A window asked for stops it too.
    let idle = || {
        let _ = CFRunLoop::run_in_default_mode(Duration::from_secs(1), false);
    };
    while !finished.load(Ordering::Acquire) {
        match windows.as_mut() {
            Some(host) => host.turn(idle),
            None => idle(),
        }
    }
}

/// Hand a command to the app the way a keystroke would.
fn command(
    actions: tokio::sync::mpsc::UnboundedSender<Action>,
    action: Action,
) -> impl FnMut(CommandEvent) -> HandlerStatus + Send + 'static {
    move |_| {
        // A closed channel means the app is shutting down; the system does
        // not need telling that.
        let _ = actions.send(action.clone());
        HandlerStatus::Success
    }
}

/// Play or pause, sent only when it would change something, as on Linux:
/// the system sends pause however things stand, as when headphones come
/// off, and a toggle there would start the music.
fn command_when(
    actions: tokio::sync::mpsc::UnboundedSender<Action>,
    state: StateReceiver,
    playing: bool,
) -> impl FnMut(CommandEvent) -> HandlerStatus + Send + 'static {
    let mut toggle = command(actions, Action::TogglePause);
    move |event| match state.borrow().playing == playing {
        true => toggle(event),
        false => HandlerStatus::Success,
    }
}

/// Register for the media keys, and keep the Control Center told what is
/// playing.
///
/// The tokens have to outlive the handlers, so they are held for the life of
/// the process rather than dropped at the end of this function -- dropping a
/// `CommandToken` unregisters its handler.
pub fn spawn(actions: tokio::sync::mpsc::UnboundedSender<Action>, state: StateReceiver) {
    let center = RemoteCommandCenter::shared();
    let tokens: Result<Vec<CommandToken>, _> = [
        center.on_toggle_play_pause(command(actions.clone(), Action::TogglePause)),
        center.on_play(command_when(actions.clone(), state.clone(), false)),
        center.on_pause(command_when(actions.clone(), state.clone(), true)),
        center.on_next_track(command(actions.clone(), Action::QueueNext)),
        center.on_previous_track(command(actions, Action::QueuePrevious)),
    ]
    .into_iter()
    .collect();
    match tokens {
        // Never dropped: a token that goes out of scope takes its handler
        // with it, and the keys would stop working the moment this returned.
        Ok(tokens) => {
            std::mem::forget(tokens);
            tracing::info!("registered for the macOS media keys");
        }
        Err(e) => tracing::warn!("could not register for the macOS media keys: {e}"),
    }

    tokio::spawn(tell(state, crate::config::http()));
}

/// Keep the Control Center told what plays, and with its cover, for as
/// long as the app runs.
async fn tell(mut watch: StateReceiver, http: reqwest::Client) {
    // Held to the end: dropping a center clears what the Control Center
    // shows.
    let center = NowPlayingInfoCenter::default_center();
    let (read, mut covers) = tokio::sync::mpsc::unbounded_channel();
    let mut cover = Cover::default();
    let mut told: Option<(State, std::time::Instant)> = None;
    loop {
        let now = watch.borrow_and_update().clone();
        let wanted = Cover::of(&now);
        if cover.of != wanted {
            let reading = wanted
                .clone()
                .map(|of| tokio::spawn(fetch(http.clone(), of, read.clone())));
            cover = Cover {
                of: wanted,
                art: None,
                reading,
            };
        }
        let stale = |(told, at): &(State, std::time::Instant)| {
            told.differs_from(&now) || jumped(told, &now, at.elapsed())
        };
        if told.as_ref().is_none_or(stale) {
            announce(&center, &now, cover.art.as_ref());
            told = Some((now, std::time::Instant::now()));
        }
        tokio::select! {
            changed = watch.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            Some((of, art)) = covers.recv() => {
                if art.is_some() && cover.of.as_ref() == Some(&of) {
                    cover.art = art;
                    told = None;
                }
            }
        }
    }
}

/// How far the position may stray from where playing on would have taken
/// it before the Control Center is told: a tick late is no seek.
const STRAY: Duration = Duration::from_secs(2);

/// Whether the position went elsewhere than playing on from where it was
/// told, `since` ago, would take it: a seek, a track begun again, a
/// stretch skipped. The Control Center runs its own clock from what it
/// was told, so only such a jump needs telling.
fn jumped(told: &State, now: &State, since: Duration) -> bool {
    let ran = if told.playing { since } else { Duration::ZERO };
    now.position.abs_diff(told.position + ran) > STRAY
}

/// A track, and where its cover is.
type CoverOf = (crate::domain::TrackId, String);

/// Read the cover `of` names and send it back with it, in a task of its
/// own: the track is told at once, and a pause while an address is slow
/// to give its cover is told too.
async fn fetch(
    http: reqwest::Client,
    of: CoverOf,
    read: tokio::sync::mpsc::UnboundedSender<(CoverOf, Option<Artwork>)>,
) {
    let art = Cover::read(&http, &of.1).await;
    let _ = read.send((of, art));
}

/// How long a cover may take to come before it is given up on: the client
/// has no limit of its own.
const COVER_WAIT: Duration = Duration::from_secs(10);

/// The cover the Control Center shows, and the track and address it was
/// read for: read once for each track, so that one that could not be had
/// is tried again for the next track, though it be the same picture.
#[derive(Default)]
struct Cover {
    of: Option<CoverOf>,
    art: Option<Artwork>,
    reading: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for Cover {
    /// A read still under way for a track left, the next one taking its
    /// place, is of no more use.
    fn drop(&mut self) {
        if let Some(reading) = &self.reading {
            reading.abort();
        }
    }
}

impl Cover {
    /// The track playing and where its cover is, when it has one.
    fn of(state: &State) -> Option<CoverOf> {
        let track = state.track.as_ref()?;
        Some((track.id.clone(), track.cover.clone()?))
    }

    async fn read(http: &reqwest::Client, url: &str) -> Option<Artwork> {
        let read = tokio::time::timeout(COVER_WAIT, super::artwork::cover_bytes(http, url));
        let bytes = read.await.ok()??;
        // Decoding is CPU-bound and would stall the runtime's worker.
        let decoded = tokio::task::spawn_blocking(move || Artwork::from_image_data(&bytes, None));
        decoded.await.ok()?.ok()
    }
}

/// Put the track in the Control Center, with `art` for its cover, or say
/// nothing plays.
fn announce(center: &NowPlayingInfoCenter, state: &State, art: Option<&Artwork>) {
    // The Control Center greys out what is not enabled, and nothing else
    // enables these two.
    let commands = RemoteCommandCenter::shared();
    commands.next_track_command().set_enabled(state.can_next);
    commands
        .previous_track_command()
        .set_enabled(state.can_previous);
    let Some(track) = state.track.as_ref() else {
        center.clear();
        center.set_playback_state(PlaybackState::Stopped);
        return;
    };

    let info = NowPlayingInfo {
        title: Some(track.title.clone()),
        artist: Some(track.artist.clone()),
        album_title: Some(track.album.clone()),
        playback_duration: Some(track.duration.as_secs_f64()),
        elapsed_playback_time: Some(state.position.as_secs_f64()),
        // Zero rather than one when paused: the system uses the rate to run
        // its own clock, and a paused track would otherwise keep counting.
        playback_rate: Some(if state.playing { 1.0 } else { 0.0 }),
        ..Default::default()
    };
    if let Err(e) = center.set_now_playing_info_with_artwork(&info, art) {
        tracing::warn!("could not update the Control Center: {e}");
    }
    center.set_playback_state(if state.playing {
        PlaybackState::Playing
    } else {
        PlaybackState::Paused
    });
}

#[cfg(test)]
mod tests {
    use mediaplayer::constants;
    use mediaplayer::now_playing::NowPlayingValue as Value;
    use mediaplayer::remote_commands::Command;

    use super::*;

    fn event(command: Command) -> CommandEvent {
        CommandEvent {
            command,
            timestamp: 0.0,
            skip_interval: None,
            seek_type: None,
            position: None,
            rating: None,
            playback_rate: None,
            feedback_negative: None,
            shuffle_type: None,
            repeat_type: None,
            preserves_shuffle_mode: None,
            preserves_repeat_mode: None,
            language_option: None,
            language_option_setting: None,
        }
    }

    type Shown = std::collections::BTreeMap<String, Value>;

    /// What the Control Center reads. Never dropped: dropping a center
    /// clears what it shows.
    fn shown() -> Shown {
        let center = std::mem::ManuallyDrop::new(NowPlayingInfoCenter::default_center());
        center.now_playing_info().unwrap_or_default()
    }

    /// The process has one Control Center entry, so one test at a time
    /// tells it anything.
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Tell the Control Center what the sender is given, until `done`.
    fn telling() -> (
        super::super::mediakeys::StateSender,
        tokio::task::JoinHandle<()>,
    ) {
        let (states, state) = super::super::mediakeys::channel();
        (states, tokio::spawn(tell(state, crate::config::http())))
    }

    /// Stop telling, the center dropped before the next test takes its turn.
    async fn done(task: tokio::task::JoinHandle<()>) {
        task.abort();
        let _ = task.await;
    }

    fn a_track(cover: String) -> crate::domain::Track {
        crate::domain::Track {
            cover: Some(cover),
            ..crate::domain::Track::sample("A Track", "Someone", Duration::from_secs(200))
        }
    }

    #[tokio::test]
    async fn what_plays_stays_in_the_control_center_with_its_cover_until_it_stops() {
        let _turn = TURN.lock().await;
        let cover = std::env::temp_dir().join(format!("cover-{}.png", std::process::id()));
        image::RgbImage::new(4, 4)
            .save(&cover)
            .expect("a cover written");
        let (states, task) = telling();
        let playing = State {
            track: Some(a_track(format!("file://{}", cover.display()))),
            playing: true,
            can_previous: true,
            ..State::default()
        };
        let _ = states.send(playing.clone());

        // Still there a while after it was told: the center that told it is
        // held, and dropping one clears what it told.
        let title = Value::String("A Track".into());
        until(|shown| shown.contains_key(constants::ARTWORK)).await;
        tokio::time::sleep(Duration::from_millis(700)).await;
        let _ = std::fs::remove_file(&cover);
        let told = shown();
        assert_eq!(told.get(constants::TITLE), Some(&title), "{told:?}");
        let artist = Value::String("Someone".into());
        assert_eq!(told.get(constants::ARTIST), Some(&artist), "{told:?}");
        assert!(told.contains_key(constants::ARTWORK), "{told:?}");
        let commands = RemoteCommandCenter::shared();
        assert!(commands.previous_track_command().is_enabled());
        assert!(!commands.next_track_command().is_enabled());

        // Paused, the cover stays: the one read for the track, not read
        // again, its file being gone by now.
        let paused = State {
            playing: false,
            can_next: true,
            can_previous: false,
            ..playing
        };
        let _ = states.send(paused);
        let still = Value::Double(0.0);
        until(|shown| shown.get(constants::PLAYBACK_RATE) == Some(&still)).await;
        let told = shown();
        assert!(told.contains_key(constants::ARTWORK), "{told:?}");
        assert!(!commands.previous_track_command().is_enabled());
        assert!(commands.next_track_command().is_enabled());

        // Stopped, it is gone.
        let _ = states.send(State::default());
        until(Shown::is_empty).await;
        assert_eq!(shown(), Shown::new());
        done(task).await;
    }

    #[tokio::test]
    async fn once_spawned_the_control_center_hears_what_plays_until_the_app_ends() {
        let _turn = TURN.lock().await;
        let (states, state) = super::super::mediakeys::channel();
        let (actions, _heard) = tokio::sync::mpsc::unbounded_channel();
        // What main calls, so the test binary has the media keys while it
        // runs: calling it is the one way to see it set the Control Center
        // going.
        spawn(actions, state);
        let track = crate::domain::Track::sample("A Track", "Someone", Duration::from_secs(200));
        let _ = states.send(State {
            track: Some(track),
            playing: true,
            ..State::default()
        });
        let title = Value::String("A Track".into());
        until(|shown| shown.get(constants::TITLE) == Some(&title)).await;
        assert_eq!(shown().get(constants::TITLE), Some(&title));

        // The app gone, its center goes too, and takes what it showed.
        drop(states);
        until(Shown::is_empty).await;
        assert_eq!(shown(), Shown::new());
    }

    #[tokio::test]
    async fn a_cover_slow_to_come_holds_back_neither_the_title_nor_a_pause() {
        let _turn = TURN.lock().await;
        // Takes the request and never answers it.
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = server.local_addr().expect("its address").port();
        let (states, task) = telling();
        let playing = State {
            track: Some(a_track(format!("http://127.0.0.1:{port}/cover.jpg"))),
            playing: true,
            ..State::default()
        };
        let _ = states.send(playing.clone());
        let title = Value::String("A Track".into());
        until(|shown| shown.get(constants::TITLE) == Some(&title)).await;
        assert_eq!(shown().get(constants::TITLE), Some(&title));

        let _ = states.send(State {
            playing: false,
            ..playing
        });
        let still = Value::Double(0.0);
        until(|shown| shown.get(constants::PLAYBACK_RATE) == Some(&still)).await;
        let told = shown();
        assert_eq!(told.get(constants::PLAYBACK_RATE), Some(&still), "{told:?}");
        assert!(!told.contains_key(constants::ARTWORK), "{told:?}");
        done(task).await;
    }

    #[tokio::test]
    async fn a_cover_that_comes_once_its_track_has_gone_is_not_the_next_ones() {
        use std::io::{Read, Write};
        let _turn = TURN.lock().await;
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = server.local_addr().expect("its address").port();
        // Answers with a picture, half a second late.
        std::thread::spawn(move || {
            let mut picture = std::io::Cursor::new(Vec::new());
            let image = image::RgbImage::new(4, 4);
            image
                .write_to(&mut picture, image::ImageFormat::Png)
                .expect("a png");
            let picture = picture.into_inner();
            let Ok((mut client, _)) = server.accept() else {
                return;
            };
            let _ = client.read(&mut [0; 4096]);
            std::thread::sleep(Duration::from_millis(500));
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                picture.len()
            );
            let _ = client.write_all(head.as_bytes());
            let _ = client.write_all(&picture);
        });
        let (states, task) = telling();
        let _ = states.send(State {
            track: Some(a_track(format!("http://127.0.0.1:{port}/cover.png"))),
            playing: true,
            ..State::default()
        });
        let title = Value::String("A Track".into());
        until(|shown| shown.get(constants::TITLE) == Some(&title)).await;

        let next = crate::domain::Track {
            id: crate::domain::TrackId::from(2),
            ..crate::domain::Track::sample("Next", "Someone", Duration::from_secs(200))
        };
        let _ = states.send(State {
            track: Some(next),
            playing: true,
            ..State::default()
        });
        let title = Value::String("Next".into());
        until(|shown| shown.get(constants::TITLE) == Some(&title)).await;
        tokio::time::sleep(Duration::from_millis(1000)).await;
        let told = shown();
        assert_eq!(told.get(constants::TITLE), Some(&title), "{told:?}");
        assert!(!told.contains_key(constants::ARTWORK), "{told:?}");
        done(task).await;
    }

    #[tokio::test]
    async fn a_cover_still_coming_when_its_track_is_left_is_read_no_further() {
        use std::io::Read;
        let _turn = TURN.lock().await;
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = server.local_addr().expect("its address").port();
        // Takes the request, never answers it, and says when it is taken
        // and when it is hung up on.
        let (heard, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut client, _)) = server.accept() else {
                return;
            };
            let _ = heard.send("taken");
            while matches!(client.read(&mut [0; 4096]), Ok(n) if n > 0) {}
            let _ = heard.send("hung up");
        });
        let said = std::sync::Arc::new(std::sync::Mutex::new(said));
        let next_word = || {
            let said = said.clone();
            tokio::task::spawn_blocking(move || {
                let said = said.lock().expect("one reader");
                said.recv_timeout(Duration::from_secs(2)).ok()
            })
        };
        let (states, task) = telling();
        let _ = states.send(State {
            track: Some(a_track(format!("http://127.0.0.1:{port}/cover.png"))),
            playing: true,
            ..State::default()
        });
        assert_eq!(next_word().await.ok().flatten(), Some("taken"));

        let next = crate::domain::Track {
            id: crate::domain::TrackId::from(2),
            ..crate::domain::Track::sample("Next", "Someone", Duration::from_secs(200))
        };
        let _ = states.send(State {
            track: Some(next),
            playing: true,
            ..State::default()
        });
        assert_eq!(next_word().await.ok().flatten(), Some("hung up"));
        done(task).await;
    }

    #[tokio::test]
    async fn a_cover_that_could_not_be_read_is_read_again_for_the_next_track() {
        let _turn = TURN.lock().await;
        let cover = std::env::temp_dir().join(format!("late-{}.png", std::process::id()));
        let _ = std::fs::remove_file(&cover);
        let (states, task) = telling();
        let first = a_track(format!("file://{}", cover.display()));
        let _ = states.send(State {
            track: Some(first.clone()),
            playing: true,
            ..State::default()
        });
        let title = Value::String("A Track".into());
        until(|shown| shown.get(constants::TITLE) == Some(&title)).await;
        // Time for the read of a file that is not there to come back.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!shown().contains_key(constants::ARTWORK));

        // The album's next track, its picture there by now.
        image::RgbImage::new(4, 4)
            .save(&cover)
            .expect("a cover written");
        let next = crate::domain::Track {
            id: crate::domain::TrackId::from(2),
            title: "Next".into(),
            ..first
        };
        let _ = states.send(State {
            track: Some(next),
            playing: true,
            ..State::default()
        });
        until(|shown| shown.contains_key(constants::ARTWORK)).await;
        let _ = std::fs::remove_file(&cover);
        let told = shown();
        assert!(told.contains_key(constants::ARTWORK), "{told:?}");
        done(task).await;
    }

    /// Wait, for up to two seconds, for the Control Center to show what
    /// `shows` looks for.
    async fn until(shows: impl Fn(&Shown) -> bool) {
        for _ in 0..40 {
            if shows(&shown()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[test]
    fn a_position_jumped_to_is_told_and_one_played_on_to_is_not() {
        let at = |secs: u64, playing: bool| State {
            position: Duration::from_secs(secs),
            playing,
            ..State::default()
        };
        let five = Duration::from_secs(5);
        assert!(!jumped(&at(10, true), &at(15, true), five), "played on");
        assert!(
            !jumped(&at(10, true), &at(17, true), five),
            "two seconds off"
        );
        assert!(jumped(&at(10, true), &at(150, true), five), "sought ahead");
        assert!(jumped(&at(190, true), &at(0, true), five), "begun again");
        assert!(
            !jumped(&at(10, false), &at(10, false), five),
            "still paused"
        );
        assert!(
            jumped(&at(10, false), &at(60, false), five),
            "sought, paused"
        );
    }

    #[tokio::test]
    async fn a_seek_sets_the_control_centers_clock_where_the_track_now_is() {
        let _turn = TURN.lock().await;
        let (states, task) = telling();
        let track = crate::domain::Track::sample("A Track", "Someone", Duration::from_secs(200));
        let playing = State {
            track: Some(track),
            playing: true,
            position: Duration::from_secs(10),
            ..State::default()
        };
        let _ = states.send(playing.clone());
        let ten = Value::Double(10.0);
        until(|shown| shown.get(constants::ELAPSED_PLAYBACK_TIME) == Some(&ten)).await;

        let _ = states.send(State {
            position: Duration::from_secs(150),
            ..playing
        });
        let there = Value::Double(150.0);
        until(|shown| shown.get(constants::ELAPSED_PLAYBACK_TIME) == Some(&there)).await;
        let told = shown();
        assert_eq!(
            told.get(constants::ELAPSED_PLAYBACK_TIME),
            Some(&there),
            "{told:?}"
        );
        done(task).await;
    }

    #[test]
    fn play_and_pause_from_the_system_go_only_when_they_change_something() {
        let (states, state) = super::super::mediakeys::channel();
        let (actions, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let mut play = command_when(actions.clone(), state.clone(), false);
        let mut pause = command_when(actions, state, true);
        let mut told = || std::iter::from_fn(|| heard.try_recv().ok()).count();

        // Headphones taken off a player already paused, or stopped by the
        // sleep timer: nothing starts.
        pause(event(Command::Pause));
        assert_eq!(told(), 0);
        play(event(Command::Play));
        assert_eq!(told(), 1);

        let _ = states.send(State {
            playing: true,
            ..State::default()
        });
        play(event(Command::Play));
        assert_eq!(told(), 0);
        pause(event(Command::Pause));
        assert_eq!(told(), 1);
    }
}
