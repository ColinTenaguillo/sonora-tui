//! The Windows media keys, against Windows' own list of what plays.
//!
//! Registering with Windows is the whole feature, and calling the handlers
//! directly would prove nothing about it: what matters is that the song is
//! in the media widget and that its buttons reach the app. This registers,
//! then reads and presses what the widget would.
#![cfg(windows)]

use std::time::{Duration, Instant};

use sonora_tui::domain::{Track, TrackId};
use sonora_tui::playback::Repeat;
use sonora_tui::shell::mediakeys::{State, StateSender};
use windows::core::{w, Result};
use windows::Foundation::TimeSpan;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
};

/// How long anything here may take before the test gives up on it.
const PATIENCE: Duration = Duration::from_secs(10);

/// What `look` finds, once it does: the app tells Windows on a thread of its
/// own, and Windows tells the widget when it likes.
async fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let began = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(began.elapsed() < PATIENCE, "never came: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The app's entry among everything that plays on this machine, by the title
/// it shows: each test has one of its own.
fn listed(sessions: &Manager, title: &str) -> Result<Option<Session>> {
    let all = sessions.GetSessions()?;
    for at in 0..all.Size()? {
        let session = all.GetAt(at)?;
        // One that left since the list was made answers with an error.
        let shown = session
            .TryGetMediaPropertiesAsync()
            .and_then(|asked| asked.join()?.Title());
        if shown.is_ok_and(|shown| shown == title) {
            return Ok(Some(session));
        }
    }
    Ok(None)
}

/// The app's entry in the media widget, between the app and a listener.
struct Widget {
    /// What plays, as the app says it at every frame.
    states: StateSender,
    /// What the app was asked to do.
    asked: tokio::sync::mpsc::UnboundedReceiver<sonora_tui::shell::Action>,
    sessions: Manager,
    session: Session,
    /// One test at a time: they would be entries of the same program.
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

impl Widget {
    /// The entry the app has once `state` plays.
    async fn showing(state: State) -> Self {
        static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let turn = TURN.lock().await;
        let title = state.track.as_ref().expect("a song").title.clone();
        let (states, watched) = sonora_tui::shell::mediakeys::channel();
        states.send(state).expect("the receiver is alive");
        let (actions, asked) = tokio::sync::mpsc::unbounded_channel();
        sonora_tui::shell::spawn_media_keys(actions, watched);
        let sessions = Manager::RequestAsync().and_then(|asked| asked.join());
        let sessions = sessions.expect("the list of what plays");
        let session = until("the song in the widget", || {
            listed(&sessions, &title).expect("the list")
        });
        Self {
            session: session.await,
            states,
            asked,
            sessions,
            _turn: turn,
        }
    }

    fn plays(&self, state: State) {
        self.states.send(state).expect("the app is registered");
    }

    /// What the app is next asked to do.
    async fn asks(&mut self) -> String {
        let action = tokio::time::timeout(PATIENCE, self.asked.recv()).await;
        format!("{:?}", action.ok().flatten().expect("nothing was asked"))
    }

    fn cover(&self) -> Result<u64> {
        let shown = self.session.TryGetMediaPropertiesAsync()?.join()?;
        shown.Thumbnail()?.OpenReadAsync()?.join()?.Size()
    }
}

/// A song called `title` playing, five seconds in, on repeat and shuffled,
/// with one after it in the queue and none before.
fn playing(title: &str) -> State {
    State {
        track: Some(Track {
            id: TrackId::from(7),
            album: "An Album".into(),
            ..Track::sample(title, "Someone", Duration::from_secs(200))
        }),
        playing: true,
        position: Duration::from_secs(5),
        can_next: true,
        can_seek: true,
        shuffled: true,
        repeat: Repeat::One,
        ..State::default()
    }
}

fn seconds(at: u64) -> TimeSpan {
    TimeSpan::try_from(Duration::from_secs(at)).expect("a short while")
}

#[tokio::test(flavor = "multi_thread")]
async fn windows_lists_the_song_and_what_can_be_done_with_it() -> Result<()> {
    let widget = Widget::showing(playing("A Listed Song")).await;
    let session = &widget.session;
    let shown = session.TryGetMediaPropertiesAsync()?.join()?;
    assert_eq!(shown.Artist()?, "Someone");
    assert_eq!(shown.AlbumTitle()?, "An Album");

    let info = session.GetPlaybackInfo()?;
    assert_eq!(info.PlaybackStatus()?, Status::Playing);
    assert!(info.Controls()?.IsNextEnabled()?);
    assert!(!info.Controls()?.IsPreviousEnabled()?, "none before it");
    assert!(info.IsShuffleActive()?.Value()?);
    let repeat = info.AutoRepeatMode()?.Value()?;
    assert_eq!(repeat, MediaPlaybackAutoRepeatMode::Track);

    let is_at = |at| {
        let line = session.GetTimelineProperties().ok()?;
        (line.Position().ok()? == seconds(at)).then_some(line)
    };
    let line = until("the place in the song", || is_at(5)).await;
    assert_eq!(line.EndTime()?, seconds(200));
    assert_eq!(line.MaxSeekTime()?, seconds(200));
    // The position alone: the widget's clock is ours.
    widget.plays(State {
        position: Duration::from_secs(6),
        ..playing("A Listed Song")
    });
    until("the next second", || is_at(6)).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_widget_s_buttons_and_slider_reach_the_app_as_the_keys_do() -> Result<()> {
    let mut widget = Widget::showing(State {
        can_previous: true,
        ..playing("A Pressed Song")
    })
    .await;
    let session = widget.session.clone();
    session.TryPauseAsync()?.join()?;
    assert_eq!(widget.asks().await, "TogglePause");
    session.TrySkipPreviousAsync()?.join()?;
    assert_eq!(widget.asks().await, "QueuePrevious");
    session
        .TryChangePlaybackPositionAsync(seconds(90).duration)?
        .join()?;
    assert_eq!(widget.asks().await, "Asked(To(90s))");
    session.TryChangeShuffleActiveAsync(false)?.join()?;
    assert_eq!(widget.asks().await, "Asked(Shuffle(false))");
    for (repeat, asked) in [
        (MediaPlaybackAutoRepeatMode::List, "Asked(Repeat(All))"),
        (MediaPlaybackAutoRepeatMode::None, "Asked(Repeat(Off))"),
    ] {
        session.TryChangeAutoRepeatModeAsync(repeat)?.join()?;
        assert_eq!(widget.asks().await, asked);
    }
    // Play, while it plays, is no press of the key that would pause it.
    session.TryPlayAsync()?.join()?;
    session.TrySkipNextAsync()?.join()?;
    assert_eq!(widget.asks().await, "QueueNext");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_has_its_own_cover_and_never_the_last_one_s() {
    let picture = std::env::temp_dir().join(format!("sonora-tui-smtc-{}.png", std::process::id()));
    image::RgbImage::new(4, 4).save(&picture).expect("a cover");
    let mut state = playing("A Covered Song");
    let track = state.track.as_mut().expect("the song");
    track.cover = Some(format!("file://{}", picture.display()));
    let widget = Widget::showing(state).await;
    until("the cover", || {
        widget.cover().is_ok_and(|size| size > 0).then_some(())
    })
    .await;
    let _ = std::fs::remove_file(&picture);

    widget.plays(playing("A Covered Song"));
    until("no cover", || widget.cover().is_err().then_some(())).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_playing_takes_the_app_out_of_the_widget_and_so_does_its_end() {
    const TITLE: &str = "A Passing Song";
    let widget = Widget::showing(playing(TITLE)).await;
    let Widget {
        states,
        sessions,
        _turn,
        ..
    } = widget;
    let is_listed = |wanted: bool| {
        let found = listed(&sessions, TITLE).expect("the list").is_some();
        (found == wanted).then_some(())
    };
    states.send(State::default()).expect("registered");
    until("an empty widget", || is_listed(false)).await;
    states.send(playing(TITLE)).expect("registered");
    until("the song again", || is_listed(true)).await;
    drop(states);
    until("an empty widget after the app", || is_listed(false)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_asked_to_close_by_its_windows_quits() -> Result<()> {
    let mut widget = Widget::showing(playing("A Closed Song")).await;
    // As `taskkill` does: every window of the program, shown or not.
    let mut last = None;
    while let Ok(window) = unsafe { FindWindowExW(None, last, w!("STATIC"), None) } {
        let mut of = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut of)) };
        if of == std::process::id() {
            unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) }?;
        }
        last = Some(window);
    }
    assert_eq!(widget.asks().await, "Quit");
    Ok(())
}
