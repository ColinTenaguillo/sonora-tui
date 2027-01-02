# worth

Yes, it makes sense in a terminal. It matters more there than in a desktop app: Windows takes the play/pause/next/previous keys before any terminal sees them, so today they do nothing for sonora-tui on Windows, even with the terminal in front.

What the listener gains:
- The keyboard's and headset's media keys work with the terminal in the background.
- The song, artist, album, cover and progress show in Windows' own media widget (quick settings, lock screen), with play/pause, previous/next, a seek slider, and shuffle and repeat where the widget offers them.
- Parity with Linux and macOS, which already have this, and with Sonora.

What it does not bring: volume, because Windows' controls carry none (Sonora's set_volume is empty there too). There is no new key, no config key and no state.json entry.

# sonora

Paths are under <sonora>/.

**Library and window**
- crates/state/src/remote/mod.rs:16-24: souvlaki everywhere but Linux/FreeBSD.
- Cargo.toml:194 pins `souvlaki = "0.9"`. Cargo.toml:74 pins `windows = "0.62"`. crates/state/Cargo.toml adds the windows features Media, Storage_Streams and Win32_System_WinRT.
- mod.rs:69-103 `attach(hwnd)`: on Windows the controls hang off the app's real main or mini window and are re-made when that window changes. The handle comes from crates/sonora/src/main.rs:811-823 `platform_handle`, used at main.rs:599 and 688.
- souvlaki.rs:145-163 `transport`: `factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()` then `GetForWindow(HWND)`. Its comment says Windows hands out one set per window.

**What is asked** (souvlaki.rs:126-138 `command`, :165-201 `listen`; done in mod.rs:190-216 `act`)
- Play resumes. Pause and Stop both pause. Next and Previous.
- The slider seeks to an absolute place (SetPosition).
- FastForward and Rewind step by SEEK_STEP = 5 s (souvlaki.rs:16).
- Shuffle(bool), and Repeat as Track = One, List = All, anything else = Off.

**What is told** (mod.rs:218-322 `publish`, :326-331 `describe`; souvlaki.rs:66-122)
- Title, artists, album, duration, cover.
- Status: Playing or Loading = Playing, Paused = Paused, Idle or Failed = Stopped (souvlaki.rs:92-104).
- A track without a cover clears the previous one with SetThumbnail(None), since souvlaki keeps the last one (souvlaki.rs:79-87).
- SetShuffleEnabled and SetAutoRepeatMode, only when changed (:110-133). Volume is never told (:108).
- Position: again every whole second on Windows. Only macOS is left to run its own clock (mod.rs:301-318, the `cfg!(target_os = "macos") && steady` return). A jump is more than SEEK_SLACK = 2 s off (mod.rs:33).
- Cover: fetched by the app itself, never by the widget from an address (mod.rs:344-368), with a 20 s limit. The title does not wait for it.
- Any failure is a log::warn and the app goes on.

**Confirmed in souvlaki 0.9.3's own source** (src/platform/windows/mod.rs)
- :74-88 enables play, pause, stop, next, previous, fast forward and rewind once, whatever the queue holds.
- :181-221 sets StartTime, MinSeekTime, EndTime and MaxSeekTime, then UpdateTimelineProperties, then DisplayUpdater.Update.

**Microsoft's pages, read for this plan**
- GetForWindow: "must refer to a top-level window that belongs to the calling process".
- Manual control of the SMTC: button events do not come on the UI thread. MinSeekTime and MaxSeekTime must be set for the slider's event. Shuffle and repeat events are only raised once the property has been set. The timeline is to be updated about every 5 s and at each change.

# ours

Root: ./

**Already system-neutral; reuse as is**
- src/shell/mediakeys.rs:29 `State`, :50 `Asked` (Ahead, Back, To, Volume, Shuffle, Repeat), :67 `differs_from`, :80 `cover()`, :99-105 `StateSender`, `StateReceiver`, `channel()`. `jumped` (:94) is not needed on Windows.
- src/shell/mod.rs:46-58 `spawn_media_keys`: Windows falls in the last branch, which drops both channels.
- src/shell/run.rs:1271-1272 makes the channel and calls it on the tokio runtime. :1330 sends the state every frame. :1406 `media_state` builds it. `media_tx` dies when `run` returns, which is how the spawned side learns the app is gone.
- src/shell/mod.rs:9664 `on_asked` does the seek, shuffle and repeat. `Action::TogglePause`, `QueueNext`, `QueuePrevious`, `SeekForward`, `SeekBack` (:955-958) are the keys' own actions.

**Models for the new file**
- src/shell/mediakeys_linux.rs:174-190: play and pause are toggles guarded by the state; stop is pause. :55-60 says why a cover is never given as an address (it can carry a Subsonic or Plex sign-in).
- src/shell/mediakeys_macos.rs:106-219: register, tell, cover read aside.
- src/shell/artwork.rs:874 `cover_bytes(url)` handles http and file://. src/notify/mod.rs:17 `COVER_WAIT` = 10 s, pub(crate).

**Windows window code already here**
- src/shell/signin_window.rs:208-251 `mod win`: `apartment` (CoInitializeEx STA, then CoUninitialize) and `pump(wait)` (PeekMessage/Dispatch/MsgWait for the whole of `wait`). This is the whole message loop needed. Only its visibility must widen.
- src/shell/signin_window.rs:635-657, a test that already passes on windows-latest, creates a hidden top-level window of the system class STATIC with `CreateWindowExW(ex, w!("STATIC"), None, style, 0, 0, 0, 0, None, None, None, None)`. So there is no class to register and no window procedure to write.
- The `webview` crate (app-new/crates/webview/src/windows.rs:411-452) registers its own class and keeps its HWND private: nothing to reuse.

**Cargo.toml and Cargo.lock**
- The `[target.'cfg(windows)'.dependencies]` table of Cargo.toml has `windows = "0.101"` with Win32_Foundation, Win32_System_Com and Win32_UI_WindowsAndMessaging.
- Cargo.lock: our crate is the only user of windows 0.101.0. webview, cpal, local, sound and tauri-winrt-notification are on 0.62.2, ratatui-image on 0.58. souvlaki is not in the lockfile.
- windows 0.101.0 already lists windows-time, windows-future, windows-collections and windows-reference as plain dependencies, so new features should not change Cargo.lock.

**Tests and CI**
- tests/mpris.rs is the model: the public `spawn_media_keys`, then the desktop's side.
- .github/workflows/ci.yml runs build --all-targets, test and clippy -D warnings on windows-latest.

# plan

**Decision: no souvlaki.** It would add a dependency and, as Sonora's own code shows, `windows` would still have to be called for shuffle, repeat and clearing the cover. Calling `windows` directly is one file of about 200 lines.

**Decision: a hidden top-level window, not a message-only one.** GetForWindow wants a top-level window of the calling process. The console's belongs to the terminal, and one under HWND_MESSAGE is not top-level.

All signatures below were read in windows 0.101.0's source. Nothing was compiled.

### 1. Cargo.toml
Windows dependency line:
```toml
# ... add to the comment above it: "and of the media controls: see `shell::mediakeys_windows`."
windows = { version = "0.101", features = ["Media", "Storage_Streams", "Win32_Foundation", "Win32_System_Com", "Win32_System_WinRT", "Win32_UI_WindowsAndMessaging"] }

# Only to read and press the media widget from the test suite, as Windows does.
[target.'cfg(windows)'.dev-dependencies]
windows = { version = "0.101", features = ["Media_Control"] }
```
Cargo.lock should not move. If it does, something else changed.

### 2. src/shell/signin_window.rs (3 words)
- `mod win` becomes `pub(super) mod win`.
- Its two `pub(super) fn` become `pub(in crate::shell) fn`.
- Its doc becomes "What WebView2 and the media controls ask of the thread their window is on."

### 3. src/shell/mod.rs
Next to the other two modules:
```rust
#[cfg(windows)]
mod mediakeys_windows;
```
In `spawn_media_keys`, add `#[cfg(windows)] mediakeys_windows::spawn(actions, state);` and turn the last branch into `#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]`.

### 4. src/shell/mediakeys.rs, module doc only
"Linux has MPRIS, ..., macOS has ..., and Windows has the system media transport controls, which hang off a window. The three share nothing but the idea, so they are three implementations behind one function."

### 5. New file src/shell/mediakeys_windows.rs
```rust
//! The Windows media keys, through the system media transport controls.
//!
//! Windows hands those out one set per window, and only for a top-level
//! window of the process that asks: the terminal's is the terminal's, and a
//! message-only one is not top-level. So this makes one that is never
//! shown, on a thread of its own that delivers its messages, and the
//! controls are told everything from there. What the widget asks comes on a
//! thread of Windows' and goes straight to the app's channel.

use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc::UnboundedSender, oneshot};
use windows::core::{factory, w, Result, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode, MediaPlaybackStatus,
    MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls as Controls,
    SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::CreateWindowExW;

use super::mediakeys::{Asked, State, StateReceiver};
use super::signin_window::win;
use super::Action;
use crate::notify::COVER_WAIT;
use crate::playback::Repeat;

/// How often what plays is looked at, between two deliveries of messages.
const TURN: Duration = Duration::from_millis(100);

/// Register with Windows, and keep it told what is playing.
///
/// Failure is not fatal: without the controls there are no media keys, and
/// the app is still usable.
pub fn spawn(actions: UnboundedSender<Action>, state: StateReceiver) {
    // The covers are read on the app's runtime, which that thread is not of.
    let runtime = Handle::current();
    let run = move || {
        win::apartment(|| match register(&actions, &state) {
            Ok(controls) => {
                tracing::info!("registered for the Windows media keys");
                tell(&controls, state, &runtime);
            }
            Err(e) => tracing::warn!("could not register for the Windows media keys: {e}"),
        });
    };
    let thread = std::thread::Builder::new().name("media keys".into());
    if let Err(e) = thread.spawn(run) {
        tracing::warn!("no thread for the Windows media keys: {e}");
    }
}

/// The controls of a window made for them, which goes with this thread.
fn register(actions: &UnboundedSender<Action>, state: &StateReceiver) -> Result<Controls> {
    let (ex, class, style) = (Default::default(), w!("STATIC"), Default::default());
    let window =
        unsafe { CreateWindowExW(ex, class, None, style, 0, 0, 0, 0, None, None, None, None) }?;
    let interop = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
    let controls: Controls = unsafe { interop.GetForWindow(window) }?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsStopEnabled(true)?;
    listen(&controls, actions, state)?;
    Ok(controls)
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
    controls.ButtonPressed(&TypedEventHandler::<
        Controls,
        SystemMediaTransportControlsButtonPressedEventArgs,
    >::new(move |_, args| {
        let button = args.ok()?.Button()?;
        let playing = state.borrow().playing;
        if let Some(action) = pressed(button, playing) {
            let _ = sender.send(action);
        }
        Ok(())
    }))?;
    let sender = actions.clone();
    controls.PlaybackPositionChangeRequested(&TypedEventHandler::<
        Controls,
        PlaybackPositionChangeRequestedEventArgs,
    >::new(move |_, args| {
        if let Ok(at) = Duration::try_from(args.ok()?.RequestedPlaybackPosition()?) {
            let _ = sender.send(Action::Asked(Asked::To(at)));
        }
        Ok(())
    }))?;
    let sender = actions.clone();
    controls.ShuffleEnabledChangeRequested(&TypedEventHandler::<
        Controls,
        ShuffleEnabledChangeRequestedEventArgs,
    >::new(move |_, args| {
        let on = args.ok()?.RequestedShuffleEnabled()?;
        let _ = sender.send(Action::Asked(Asked::Shuffle(on)));
        Ok(())
    }))?;
    let sender = actions.clone();
    controls.AutoRepeatModeChangeRequested(&TypedEventHandler::<
        Controls,
        AutoRepeatModeChangeRequestedEventArgs,
    >::new(move |_, args| {
        let repeat = match args.ok()?.RequestedAutoRepeatMode()? {
            MediaPlaybackAutoRepeatMode::Track => Repeat::One,
            MediaPlaybackAutoRepeatMode::List => Repeat::All,
            _ => Repeat::Off,
        };
        let _ = sender.send(Action::Asked(Asked::Repeat(repeat)));
        Ok(())
    }))?;
    Ok(())
}

/// Keep Windows told what plays, and with its cover, for as long as the app
/// runs.
fn tell(controls: &Controls, mut state: StateReceiver, runtime: &Handle) {
    let mut told: Option<State> = None;
    let mut wanted = None;
    let mut reading = None;
    let mut art = None;
    // An error once the app has gone, and its end of the channel with it.
    while state.has_changed().is_ok() {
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
        if changed || told.as_ref().is_none_or(|told| second(told) != second(&now)) {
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
        let bytes = tokio::time::timeout(COVER_WAIT, super::artwork::cover_bytes(&url));
        tokio::select! {
            Ok(Some(bytes)) = bytes => {
                let _ = sender.send(bytes);
            }
            () = sender.closed() => {}
        }
    });
    cover
}

/// A cover as Windows takes one: its bytes, and never its address, which on
/// a Subsonic or Plex server signs in to the account.
fn thumbnail(bytes: &[u8]) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    // The writer closes, as it goes, a stream it still holds.
    writer.DetachStream()?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

/// Put the track in the widget, or take the app out of it when nothing
/// plays: it would show an empty entry, and hold the keys.
fn announce(
    controls: &Controls,
    state: &State,
    art: Option<&RandomAccessStreamReference>,
) -> Result<()> {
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
    music.SetTitle(&HSTRING::from(track.title.as_str()))?;
    music.SetArtist(&HSTRING::from(track.artist.as_str()))?;
    music.SetAlbumTitle(&HSTRING::from(track.album.as_str()))?;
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
    let line = SystemMediaTransportControlsTimelineProperties::new()?;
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
```

Notes for whoever writes it:
- Keep the explicit `TypedEventHandler::<Controls, X>` types. In 0.101 the closure's argument type is an associated type, so leaving them to inference may not compile.
- The handlers must be Send + Sync. `UnboundedSender<Action>` and the watch receiver are.
- The edition is 2021, so no let-chains.
- No `.unwrap()`: tests/architecture.rs reads this file on all three systems. `unwrap_or` and `unwrap_or_default` are fine.
- Nothing to do in main.rs, help.rs, keymap.rs or the config.

**Departures from Sonora, all from our own rules**
- Previous, next and seek are greyed out where they lead nowhere, as on macOS here.
- The entry is taken out when nothing plays, where Sonora leaves a stopped, blank one.
- Fast forward and rewind move by our key's 10 s step, not 5 s.

### 6. README.md
- :108-109: "— MPRIS on Linux, Now Playing on macOS, the system media controls on Windows".
- :639-640: "The desktop's player can also move the song to another place, set shuffle and repeat on Linux and Windows, and the volume on Linux."

### 7. CONTRIBUTING.md
- Test table: "| `tests/smtc.rs` | Registers with Windows' media controls and presses the widget's buttons |".
- Media keys section: "- **Windows** — the system media transport controls, in `src/shell/mediakeys_windows.rs`. They hang off a top-level window of the process, so a hidden one is made on a thread of its own." Then "Both turn a command" becomes "All three turn a command".

### 8. Order of work
1. Write steps 1 to 5 and run `cargo clippy --target x86_64-pc-windows-msvc --all-targets` from the Mac, with the stand-ins already used for that. This catches type errors without a Windows machine.
2. Add tests/smtc.rs and push the branch. Windows CI gives the first real run.
3. Write the README once that run is green.

Commit: `feat(mediakeys): answer the keyboard's media keys on Windows and show the song, its cover and its place in the system's media widget, with its buttons, slider, shuffle and repeat, as Sonora's does`

# tests

**A. tests/smtc.rs (new, `#![cfg(windows)]`), the twin of tests/mpris.rs.**

It goes through the public `sonora_tui::shell::spawn_media_keys`, then takes Windows' side with `windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager`, the public API for listing and pressing what plays.

Helpers:
- `Desktop::finding(state)`: make the channel, send `state`, spawn, then `RequestAsync()?.join()?`. Poll `GetSessions()` (by `Size()` and `GetAt(i)`) every 50 ms for up to 10 s, until one session's `TryGetMediaPropertiesAsync()?.join()?.Title()` is this test's own title.
- Each test uses a different title, since the tests share one process and run at once.
- `until(what, look)`: async polling with a deadline that fails by name.
- `asks(call)`: runs a `Try...Async()` call, joins it, and returns the next action received, as `{action:?}`.

Tests are `#[tokio::test(flavor = "multi_thread")]`, because `.join()` blocks.

1. `windows_lists_the_song_and_what_can_be_done_with_it`
   - Send: playing, at 5 s of 200, can_next, not can_previous, can_seek, shuffled, Repeat::One.
   - Assert: title, artist and album; PlaybackStatus Playing; Controls().IsNextEnabled true and IsPreviousEnabled false; IsShuffleActive().Value() true; AutoRepeatMode().Value() Track; EndTime 200 s; Position 5 s.
   - Then send position 6 s alone and wait for Position to be 6 s.
2. `the_widgets_buttons_and_slider_reach_the_app_as_the_keys_do`
   - TryPauseAsync gives "TogglePause"; TrySkipNextAsync "QueueNext"; TrySkipPreviousAsync "QueuePrevious".
   - TryChangePlaybackPositionAsync(900_000_000) gives "Asked(To(90s))".
   - TryChangeShuffleActiveAsync(false) gives "Asked(Shuffle(false))"; TryChangeAutoRepeatModeAsync(List) gives "Asked(Repeat(All))".
   - TryPlayAsync while playing, followed by TrySkipNextAsync: only "QueueNext" comes.
3. `a_song_has_its_own_cover_and_never_the_last_ones`
   - A 4x4 PNG in the temp folder, given as `file://{path}`: wait until Thumbnail() is Ok and its OpenReadAsync stream has a Size above 0. Do not compare bytes, as Windows may re-encode.
   - Then a track without a cover: wait until Thumbnail() is an error, which is how the crate returns null.
4. `nothing_playing_takes_the_app_out_of_the_widget`
   - Send `State::default()`: no session has the title any more.
   - Send a song again: it is back.
   - Drop the sender: gone again. This also proves the thread ends with the app.

**B. One unit test in src/shell/mediakeys_windows.rs**, which needs no media service:
- `a_button_does_what_its_key_would_and_only_when_it_changes_something`: a table over `pressed(button, playing)`. Play while playing and Pause or Stop while paused give None; the others give TogglePause, QueueNext, QueuePrevious, SeekForward, SeekBack; Record gives None.

The existing signin_window tests already cover `win::pump`, `win::apartment` and the hidden STATIC window on CI.

**Checking the tests fail:** nobody can run them locally, so use two throwaway pushes. First, drop the `listen(...)` call (test 2 must go red). Second, pass `None` to `SetThumbnail` always (test 3 must go red).

**What windows-latest can really check**
- For certain: that it compiles and passes clippy on Windows, and test B. Hidden windows and message delivery already work there.
- Probably: group A. The runner is Windows Server, and Microsoft documents that per-user services exist on Server with the Desktop Experience; NPSMSvc, which keeps the list of what plays, is one of them. I found nothing that confirms it runs in the runner's session. The windows-2025 image does not install Server-Media-Foundation, which may or may not matter.

**If the first run is red, decide from the error; never skip silently**
- `GetForWindow` or `register` fails: Server has no controls. Keep B and say so in CONTRIBUTING.
- It registers but `RequestAsync` or the list fails: move group A into unit tests that call `register` and `announce` inside `win::apartment`, and read back `PlaybackStatus()`, `IsNextEnabled()`, `DisplayUpdater()?.MusicProperties()?.Title()` and `Thumbnail()`. That checks what we set, not that Windows shows it. The buttons are then covered by B alone.

**Never checked by CI**
- A physical media key, the widget's look, the name and icon it shows for the app, which player wins the keys when several run, and Windows 10 against 11. One try by someone with Windows is still needed.

# risks

**Nobody can try it before release.** Everything past compiling rests on CI or on a Windows listener's report. If group A cannot run on the runner, I would ship it with the README saying it has not been tried on a real machine.

**The app's name in the widget.** Windows takes it from an app identity that a bare .exe does not have. From memory, Windows 11 then shows "Unknown app" or the file's name. Sonora's crates set no identity in code either. Fixing it means an app ID plus a Start-menu shortcut, which I left out.

**Hidden window.** The documentation only asks for a top-level window of the process, not a visible one. From memory, the terminal player spotify-player works this way on Windows with a dummy window. Here the class is STATIC instead of one of our own. If Windows refuses it, register a class with DefWindowProcW as webview/src/windows.rs:411-452 does, about 10 lines.

**Stop and remove.** `SetIsEnabled(false)` when nothing plays is our choice, not Sonora's. If a widget does not come back after it, test 4 shows it. The fallback is Sonora's way: always enabled, status Stopped.

**Small costs**
- A thread that wakes 10 times a second while the app runs.
- A change can reach the widget up to 100 ms late.
- Two more windows crate modules to compile on Windows builds.

**Privacy.** The song, album and cover become readable by any program in the user's session, as on Linux. The cover goes as bytes, so no server address or token leaves the app.

**Version pin.** Our `windows` is 0.101, Sonora's 0.62. A copy of Sonora's code would not compile as is (`TimeSpan` now converts with try_from). Dependabot moves the dependency and dev-dependency lines together.

**What I read beyond the named paths:** single source files of windows 0.101, its helper crates and souvlaki 0.9.3, by exact path in the local cargo registry, and four public web pages (three Microsoft, one GitHub runner image list). Nothing was built, run or changed.