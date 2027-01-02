//! The Windows media keys, through the system media transport controls.
//!
//! Windows hands those out one set per window, and only for a top-level
//! window of the process that asks: the terminal's is the terminal's, and a
//! message-only one is not top-level. So this makes one that is never shown,
//! on a thread of its own that delivers its messages, and the controls are
//! told everything from there. What the widget asks comes on a thread of
//! Windows' and goes straight to the app's channel.

use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc::UnboundedSender, oneshot};
use windows::core::{factory, w, Ref, Result, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    AutoRepeatModeChangeRequestedEventArgs as RepeatAsked, MediaPlaybackAutoRepeatMode,
    MediaPlaybackStatus, MediaPlaybackType,
    PlaybackPositionChangeRequestedEventArgs as PositionAsked,
    ShuffleEnabledChangeRequestedEventArgs as ShuffleAsked,
    SystemMediaTransportControls as Controls, SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs as ButtonPressed,
    SystemMediaTransportControlsTimelineProperties as Timeline,
};
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference as Picture,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, IsWindow};

use super::mediakeys::{Asked, State, StateReceiver};
use super::signin_window::win;
use super::Action;
use crate::playback::Repeat;

/// How often what plays is looked at, between two deliveries of messages.
const TURN: Duration = Duration::from_millis(100);

/// Register with Windows, and keep it told what is playing.
///
/// Failure is not fatal: without the controls there are no media keys, and
/// the app is still usable.
pub fn spawn(actions: UnboundedSender<Action>, state: StateReceiver) {
    // The covers are read on the app's runtime, which the thread is not of.
    let runtime = Handle::current();
    let run = move || {
        win::apartment(|| match register(&actions, &state) {
            Ok((window, controls)) => {
                tracing::info!("registered for the Windows media keys");
                tell(window, &controls, state, &runtime);
                // Sent for nothing where it is the app that left first.
                let _ = actions.send(Action::Quit);
            }
            Err(e) => tracing::warn!("could not register for the Windows media keys: {e}"),
        });
    };
    let thread = std::thread::Builder::new().name("media keys".into());
    if let Err(e) = thread.spawn(run) {
        tracing::warn!("no thread for the Windows media keys: {e}");
    }
}

/// A window, which goes with this thread, and the controls that hang off it.
fn register(actions: &UnboundedSender<Action>, state: &StateReceiver) -> Result<(HWND, Controls)> {
    let (ex, class, style) = (Default::default(), w!("STATIC"), Default::default());
    let window =
        unsafe { CreateWindowExW(ex, class, None, style, 0, 0, 0, 0, None, None, None, None) }?;
    let interop = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
    let controls: Controls = unsafe { interop.GetForWindow(window) }?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsStopEnabled(true)?;
    listen(&controls, actions, state)?;
    Ok((window, controls))
}

/// What a button does, when it would change something, as on Linux: Windows
/// may send pause to a song already paused, and a toggle would start it.
fn pressed(button: Button, playing: bool) -> Option<Action> {
    match button {
        Button::Play if !playing => Some(Action::TogglePause),
        Button::Pause | Button::Stop if playing => Some(Action::TogglePause),
        Button::Next => Some(Action::QueueNext),
        Button::Previous => Some(Action::QueuePrevious),
        Button::FastForward => Some(Action::SeekForward),
        Button::Rewind => Some(Action::SeekBack),
        _ => None,
    }
}

/// Hand what the widget asks to the app. A closed channel means the app is
/// shutting down, which Windows does not need telling.
fn listen(
    controls: &Controls,
    actions: &UnboundedSender<Action>,
    state: &StateReceiver,
) -> Result<()> {
    let (sender, state) = (actions.clone(), state.clone());
    controls.ButtonPressed(&TypedEventHandler::new(
        move |_, args: Ref<ButtonPressed>| {
            let button = args.ok()?.Button()?;
            let playing = state.borrow().playing;
            if let Some(action) = pressed(button, playing) {
                let _ = sender.send(action);
            }
            Ok(())
        },
    ))?;
    let sender = actions.clone();
    controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
        move |_, args: Ref<PositionAsked>| {
            if let Ok(at) = Duration::try_from(args.ok()?.RequestedPlaybackPosition()?) {
                let _ = sender.send(Action::Asked(Asked::To(at)));
            }
            Ok(())
        },
    ))?;
    let sender = actions.clone();
    controls.ShuffleEnabledChangeRequested(&TypedEventHandler::new(
        move |_, args: Ref<ShuffleAsked>| {
            let on = args.ok()?.RequestedShuffleEnabled()?;
            let _ = sender.send(Action::Asked(Asked::Shuffle(on)));
            Ok(())
        },
    ))?;
    let sender = actions.clone();
    controls.AutoRepeatModeChangeRequested(&TypedEventHandler::new(
        move |_, args: Ref<RepeatAsked>| {
            let repeat = match args.ok()?.RequestedAutoRepeatMode()? {
                MediaPlaybackAutoRepeatMode::Track => Repeat::One,
                MediaPlaybackAutoRepeatMode::List => Repeat::All,
                _ => Repeat::Off,
            };
            let _ = sender.send(Action::Asked(Asked::Repeat(repeat)));
            Ok(())
        },
    ))?;
    Ok(())
}

/// Keep Windows told what plays, and with its cover, until the app has gone or
/// its window has: `taskkill` and the like ask a program to close by closing
/// its windows, shown or not, and this is the only one.
fn tell(window: HWND, controls: &Controls, mut state: StateReceiver, runtime: &Handle) {
    let mut told: Option<State> = None;
    let mut wanted = None;
    let mut reading = None;
    let mut art = None;
    // An error once the app has gone, and its end of the channel with it.
    while state.has_changed().is_ok() && unsafe { IsWindow(Some(window)) }.as_bool() {
        let now = state.borrow_and_update().clone();
        let cover = now.cover();
        if cover != wanted {
            reading = cover.as_ref().map(|(_, url)| read(runtime, url.clone()));
            art = None;
            wanted = cover;
        }
        let came = reading.as_mut().and_then(|cover| cover.try_recv().ok());
        let changed = came.is_some() || told.as_ref().is_none_or(|told| told.differs_from(&now));
        if let Some(bytes) = came {
            art = thumbnail(&bytes)
                .inspect_err(|e| tracing::warn!("could not hand Windows the cover: {e}"))
                .ok();
        }
        if changed {
            if let Err(e) = announce(controls, &now, art.as_ref()) {
                tracing::warn!("could not update the Windows media controls: {e}");
            }
        }
        // At every second too, as Sonora does: the widget's clock is ours,
        // and Microsoft asks for it at least every five.
        let second = |state: &State| state.position.as_secs();
        if changed
            || told
                .as_ref()
                .is_none_or(|told| second(told) != second(&now))
        {
            // Not a warning: one a second would fill the log.
            if let Err(e) = place(controls, &now) {
                tracing::debug!("could not tell Windows where the track is: {e}");
            }
            told = Some(now);
        }
        win::pump(TURN);
    }
}

/// The cover at `url` once it has come, so that the title does not wait for
/// it. Given up when what this returns is dropped, its track left.
fn read(runtime: &Handle, url: String) -> oneshot::Receiver<Vec<u8>> {
    let (mut sender, cover) = oneshot::channel();
    runtime.spawn(async move {
        tokio::select! {
            Some(bytes) = super::artwork::cover_bytes(&url) => {
                let _ = sender.send(bytes);
            }
            () = sender.closed() => {}
        }
    });
    cover
}

/// A cover as Windows takes one: its bytes, and never its address, which on
/// a Subsonic or Plex server signs in to the account.
fn thumbnail(bytes: &[u8]) -> Result<Picture> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    // The writer closes, as it goes, a stream it still holds.
    writer.DetachStream()?;
    Picture::CreateFromStream(&stream)
}

/// Put the track in the widget, or take the app out of it when nothing
/// plays: it would show an empty entry, and hold the keys.
fn announce(controls: &Controls, state: &State, art: Option<&Picture>) -> Result<()> {
    let display = controls.DisplayUpdater()?;
    let Some(track) = &state.track else {
        controls.SetPlaybackStatus(MediaPlaybackStatus::Stopped)?;
        display.ClearAll()?;
        display.Update()?;
        return controls.SetIsEnabled(false);
    };
    controls.SetIsEnabled(true)?;
    controls.SetIsNextEnabled(state.can_next)?;
    controls.SetIsPreviousEnabled(state.can_previous)?;
    controls.SetIsFastForwardEnabled(state.can_seek)?;
    controls.SetIsRewindEnabled(state.can_seek)?;
    controls.SetShuffleEnabled(state.shuffled)?;
    controls.SetAutoRepeatMode(match state.repeat {
        Repeat::Off => MediaPlaybackAutoRepeatMode::None,
        Repeat::All => MediaPlaybackAutoRepeatMode::List,
        Repeat::One => MediaPlaybackAutoRepeatMode::Track,
    })?;
    controls.SetPlaybackStatus(match state.playing {
        true => MediaPlaybackStatus::Playing,
        false => MediaPlaybackStatus::Paused,
    })?;
    // `ClearAll` forgets the type, and the music's fields need it.
    display.SetType(MediaPlaybackType::Music)?;
    let music = display.MusicProperties()?;
    music.SetTitle(&HSTRING::from(&track.title))?;
    music.SetArtist(&HSTRING::from(&track.artist))?;
    music.SetAlbumTitle(&HSTRING::from(&track.album))?;
    // None too: the last track's would stay.
    display.SetThumbnail(art)?;
    display.Update()
}

/// Say where the track is, and how far the slider goes: nowhere in a live
/// stream.
fn place(controls: &Controls, state: &State) -> Result<()> {
    let length = state.track.as_ref().map(|track| track.duration);
    let length = length.unwrap_or_default();
    let span = |at: Duration| TimeSpan::try_from(at).unwrap_or(TimeSpan::MAX);
    let line = Timeline::new()?;
    line.SetStartTime(TimeSpan::ZERO)?;
    line.SetEndTime(span(length))?;
    line.SetMinSeekTime(TimeSpan::ZERO)?;
    line.SetMaxSeekTime(match state.can_seek {
        true => span(length),
        false => TimeSpan::ZERO,
    })?;
    line.SetPosition(span(state.position.min(length)))?;
    controls.UpdateTimelineProperties(&line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_does_what_its_key_would_and_only_when_it_changes_something() {
        let does = |button, playing| format!("{:?}", pressed(button, playing));
        for (button, playing, paused) in [
            (Button::Play, "None", "Some(TogglePause)"),
            (Button::Pause, "Some(TogglePause)", "None"),
            (Button::Stop, "Some(TogglePause)", "None"),
            (Button::Next, "Some(QueueNext)", "Some(QueueNext)"),
            (
                Button::Previous,
                "Some(QueuePrevious)",
                "Some(QueuePrevious)",
            ),
            (
                Button::FastForward,
                "Some(SeekForward)",
                "Some(SeekForward)",
            ),
            (Button::Rewind, "Some(SeekBack)", "Some(SeekBack)"),
            (Button::Record, "None", "None"),
        ] {
            assert_eq!(does(button, true), playing, "{button:?} while playing");
            assert_eq!(does(button, false), paused, "{button:?} while paused");
        }
    }
}
