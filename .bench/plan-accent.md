# worth

It makes sense, modestly. The accent here marks what is on: favourites, shuffle and repeat, links, the played part of the progress bar, the keys in Help, the values in Settings, and the corner notice. With the switch on, those marks match the desktop around the terminal and change when the desktop's colour does, so nobody has to copy a hex code into [ui.colors].

The gain is largest on GNOME, KDE, macOS and Windows, where people do set an accent. It does nothing where no accent is named, such as a bare window manager without a portal. Over SSH it is the remote machine's accent. Off by default, as in Sonora.

One terminal-specific need: the raw system colour is often too dark as text on black, so it has to be lightened. Sonora does the same on its dark themes.

# sonora

Paths are under <upstream>/app-new.

**Setting**
- `appearance.system_accent: bool` is at crates/state/src/settings.rs:510-511, and false by default at :1087.
- The reported colour is kept apart and never saved: `system_accent_colour: Option<Hsla>` at :1558-1559 and :1705.
- `report_accent` (:3465-3471) stores and notifies only if the value differs from the last one.
- `look()` (:2425) hands the colour on only while the switch is on.

**Watching**
- `accent::watch(cx)` starts at launch whatever the switch says (crates/state/src/lib.rs:404, accent.rs:17-28). Failure is a debug log only (accent.rs:24).
- A channel outside 0..=1, NaN included, means no accent is set (accent.rs:30-36, test :42-48).

**macOS** (accent/macos.rs:15-42)
- Observes `NSSystemColorsDidChangeNotification` on `NSNotificationCenter::defaultCenter()`, then reads `NSColor::controlAccentColor()` converted to sRGB.
- With Multicolour chosen, macOS answers with its blue (:14).

**Linux** (accent/linux.rs:11-27)
- Uses the XDG settings portal through ashpd. It subscribes before the first read, and a first read that errors is ignored because the key may appear later.

**Windows** (accent/windows.rs:13-27)
- Uses `UISettings::GetColorValue(UIColorType::Accent)` and `ColorValuesChanged`. The `UISettings` must stay alive, and the callback comes on a thread of Windows' own (:10-12).

**How the theme wears it** (crates/ui/src/theme.rs)
- It is applied after the listener's own overrides, so it wins over a hand-set primary colour (:995-999, test :1330-1354).
- It is skipped while a cover tints the theme (:997).
- Only hue and saturation are kept. Saturation is capped at 0.85 (:38, :998) and lightness is pinned to 0.72 on a dark theme, 0.42 on a light one (:674).
- The text on it is made dark if contrast falls under 3 (:42, :44, :1000-1002).

**Settings row**
- It sits in the Theme group after Adaptive (crates/views/src/screens/settings/appearance.rs:92-96, :698-709).
- Words at assets/i18n/en-US/settings.ftl:136-137: "System accent colour" / "Use the accent colour set in your system, if it has one".

# ours

Paths are under ~/dev/sonora-tui/.claude/worktrees/feat-who-added.

**Palette**
- src/shell/theme.rs:19 is the struct and :56 is `detect()`, which gives RGB or 256 colours from $COLORTERM.
- :425 is `set`. :448 is `from_config`, the theme then [ui.colors].
- Every built-in theme is dark, with a dark `on_accent`.

**Config**
- src/config/mod.rs:927-990 is `UiConfig` (`#[serde(default)]`).
- The test at :1836 fails until a new key is added to its text.

**Settings row, every place to touch in src/shell/settings.rs**
- enum :18, ALL :115 (59 entries), kind :177, group :247, label :299, explain :367, cycle :709, value_of :1070.

**App**
- src/shell/mod.rs: Action enum :93, `palette` field :2923, change_setting arm :3938, leave_service :3985-4042, route :6011-6018, on_app_action :6311, on_setting_changed :10335-10341.
- leave_service rebuilds `App` from a list of kept fields, so a field left out is lost.

**Loop**
- src/shell/run.rs: run :1213, `spawn_media_keys` :1272, side_effects :1723, SettingChanged arms :1792-1799.

**macOS main thread**
- src/shell/mediakeys_macos.rs:31-56 already turns a Core Foundation run loop in default mode on the main thread.

**Crates already in Cargo.lock that suffice, no new package**
- macOS: objc2-app-kit 0.3.2, objc2-foundation 0.3.2, block2 0.6.2 (through objc2-foundation and webview).
- Linux: zbus 6.12.0, re-exported by mpris-server 0.11.0 and already used as `mpris_server::zbus` in mediakeys_linux.rs:13. ashpd is not in the lock and is not needed.
- Windows: windows 0.101.0, already a direct dependency, one more feature.

**Tests to reuse**
- src/shell/tests/draw.rs:210 (colours really painted), `go_to_setting` and `press_through` in src/shell/tests/mod.rs:244-260, and `PrivateBus` in tests/mpris.rs:31.

# plan

One commit: `feat(theme): take the system's accent colour over the theme's with [ui] system_accent or Settings › System accent colour, on macOS, Windows and the Linux desktops that name one, as Sonora does`.

There is no new key, so help.rs, keymap.rs and the README key table do not change. Nothing goes in state.json: the colour read is never saved.

### 1. Cargo.toml
- macOS section: add `block2 = "0.6"`.
- objc2-app-kit features: add `"NSColor", "NSColorSpace", "objc2-core-foundation"`.
- objc2-foundation features: add `"NSNotification", "NSOperation", "block2"`.
- Windows section: add `"UI_ViewManagement"` to the `windows` features, and name the accent colour in the comment above it.
- Linux: nothing.

Let `cargo check` write Cargo.lock, never `cargo update`. Expect two added lines only: `"block2"` under sonora-tui and `"objc2-core-foundation"` under objc2-app-kit.

### 2. src/config/mod.rs
In `UiConfig`, after `theme`:
```rust
    /// Whether the system's accent colour takes the place of the theme's,
    /// and of one set by hand below. Off by default, as in Sonora.
    pub system_accent: bool,
```
Add `system_accent: false` to `Default`, and `system_accent = true` to the `[ui]` text of the test at :1853.

### 3. src/shell/accent.rs (new), with `pub mod accent;` first in src/shell/mod.rs
```rust
//! The system's accent colour, which the palette wears while `[ui]
//! system_accent` is on. macOS and Windows name it to whoever asks and say when
//! it changes; a Linux desktop does through the XDG settings portal.

use super::Action;

/// Keeps the app told of the system's accent colour for as long as it runs.
/// Called once the switch is on and not before: on Linux, asking starts the
/// desktop's portal. Calls after the first do nothing.
pub fn follow(actions: &tokio::sync::mpsc::UnboundedSender<Action>) {
    static FOLLOWED: std::sync::Once = std::sync::Once::new();
    let actions = actions.clone();
    FOLLOWED.call_once(move || {
        let tell = move |accent| actions.send(Action::SystemAccent(accent)).is_ok();
        #[cfg(target_os = "linux")]
        tokio::spawn(async move { ended(system::watch(tell).await) });
        #[cfg(any(target_os = "macos", windows))]
        std::thread::spawn(move || ended(system::watch(tell)));
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        drop(tell);
    });
}

/// The theme keeps its own accent, so the log alone says why.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn ended(watched: anyhow::Result<()>) {
    if let Err(error) = watched {
        tracing::info!("the system's accent colour cannot be followed: {error:#}");
    }
}

/// The colour the sRGB channels name. A channel outside 0 to 1 is how the XDG
/// settings portal says that no accent is set.
fn colour(channels: [f64; 3]) -> Option<[u8; 3]> {
    let set = channels.iter().all(|channel| (0.0..=1.0).contains(channel));
    set.then(|| channels.map(|channel| (channel * 255.0).round() as u8))
}
```
Then one `mod system` per platform in the same file. Each has `pub(super) fn watch(tell: impl Fn(Option<[u8; 3]>) -> bool) -> anyhow::Result<()>`, async on Linux. Each tells the colour first, then again on every change, until `tell` answers false.

**macOS** (Sonora's code with a std channel, on a plain thread)
```rust
#[cfg(target_os = "macos")]
mod system {
    use std::ptr::NonNull;
    use block2::RcBlock;
    use objc2_app_kit::{NSColor, NSColorSpace, NSSystemColorsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter};

    /// The main thread's run loop, turned for the media keys, is what brings
    /// the change in.
    pub(super) fn watch(tell: impl Fn(Option<[u8; 3]>) -> bool) -> anyhow::Result<()> {
        let (changed, changes) = std::sync::mpsc::channel();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| { let _ = changed.send(()); });
        let center = NSNotificationCenter::defaultCenter();
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSSystemColorsDidChangeNotification), None, None, &block)
        };
        while tell(accent()) && changes.recv().is_ok() {}
        unsafe { center.removeObserver((*observer).as_ref()) };
        Ok(())
    }

    /// With Multicolour chosen, macOS answers with its blue.
    fn accent() -> Option<[u8; 3]> {
        let accent = NSColor::controlAccentColor()
            .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        super::colour([accent.redComponent(), accent.greenComponent(), accent.blueComponent()])
    }
}
```

**Windows**
```rust
#[cfg(windows)]
mod system {
    use windows::Foundation::TypedEventHandler;
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    /// Windows says so on a thread of its own, and only while the settings it
    /// was asked on are alive.
    pub(super) fn watch(tell: impl Fn(Option<[u8; 3]>) -> bool) -> anyhow::Result<()> {
        let settings = UISettings::new()?;
        let (changed, changes) = std::sync::mpsc::channel();
        let _registered = settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = changed.send(());
            Ok(())
        }))?;
        loop {
            let accent = settings.GetColorValue(UIColorType::Accent)?;
            if !tell(Some([accent.R, accent.G, accent.B])) || changes.recv().is_err() {
                return Ok(());
            }
        }
    }
}
```

**Linux**
```rust
#[cfg(target_os = "linux")]
mod system {
    use futures::StreamExt as _;
    use mpris_server::zbus::{self, OwnedVariant};

    /// Where the portal keeps the accent colour: its namespace and its key.
    const ACCENT: (&str, &str) = ("org.freedesktop.appearance", "accent-color");

    pub(super) async fn watch(tell: impl Fn(Option<[u8; 3]>) -> bool) -> anyhow::Result<()> {
        let bus = zbus::Connection::session().await?;
        let portal = zbus::Proxy::new(&bus, "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings").await?;
        // Before the first read, so that a change between the two is not missed.
        let mut changes = portal.receive_signal("SettingChanged").await?;
        // A portal without the key answers with an error, and may gain it later.
        if let Ok(answer) = portal.call_method("ReadOne", &ACCENT).await {
            if !tell(named(answer.body().deserialize()?)?) {
                return Ok(());
            }
        }
        while let Some(change) = changes.next().await {
            let (namespace, key, value): (String, String, OwnedVariant) =
                change.body().deserialize()?;
            if (namespace.as_str(), key.as_str()) == ACCENT && !tell(named(value)?) {
                return Ok(());
            }
        }
        Ok(())
    }

    fn named(value: OwnedVariant) -> anyhow::Result<Option<[u8; 3]>> {
        let (r, g, b): (f64, f64, f64) = value.try_into()?;
        Ok(super::colour([r, g, b]))
    }
}
```

### 4. src/shell/theme.rs, in the `impl Palette` that holds `set`
```rust
    /// Puts the system's accent colour in place of this palette's, as light as
    /// Sonora makes it on its dark themes: a navy could not be read on a
    /// terminal. White is mixed in, which keeps the hue. Where the accent it
    /// replaces is one of the 256 colours, so is this.
    pub fn wear(&mut self, accent: [u8; 3]) {
        const LIGHTNESS: f32 = 0.72 * 255.0;
        let most = accent.into_iter().fold(0, u8::max);
        let least = accent.into_iter().fold(255, u8::min);
        let lightness = (f32::from(most) + f32::from(least)) / 2.0;
        let white = ((LIGHTNESS - lightness) / (255.0 - lightness)).max(0.0);
        let [r, g, b] = accent.map(|channel| {
            let channel = f32::from(channel);
            (channel + (255.0 - channel) * white).round() as u8
        });
        // The steps of their cube are 0, 95, 135, 175, 215 and 255.
        let step = |channel: u8| match channel {
            0..48 => 0,
            48..115 => 1,
            _ => (channel - 35) / 40,
        };
        self.accent = match self.accent {
            Color::Indexed(_) => Color::Indexed(16 + 36 * step(r) + 6 * step(g) + step(b)),
            _ => Color::Rgb(r, g, b),
        };
    }
```
`on_accent` stays as it is: it is dark in every theme and the accent is now always light. By hand, the worst case (pure blue on Nord) is 3.2, over Sonora's floor of 3. Pure white divides by zero to minus infinity, which `.max(0.0)` turns into 0.

### 5. src/shell/mod.rs
- Action, after `TerminalAttached`:
```rust
    /// The system's accent colour, as it is first read and at each change;
    /// `None` while it has none set.
    SystemAccent(Option<[u8; 3]>),
```
- App field after `palette`:
```rust
    /// The accent colour the system last told, which nothing saves.
    pub system_accent: Option<[u8; 3]>,
```
- leave_service (:4002): add `system_accent: kept.system_accent,` after `palette`. Without it a switch of service forgets the colour, and the system does not tell it again.
- route (:6018): add `| Action::SystemAccent(..)` to the `on_app_action` group.
- on_app_action, after `TerminalAttached`:
```rust
            // Windows tells of every colour that changes, the accent or not.
            Action::SystemAccent(accent) if accent == self.system_accent => None,
            Action::SystemAccent(accent) => {
                self.system_accent = accent;
                self.on_setting_changed(settings::Setting::SystemAccent)
            }
```
- change_setting (:3938): `settings::Setting::Theme | settings::Setting::SystemAccent | settings::Setting::Librefm => Some(Action::SettingChanged(which))`.
- on_setting_changed (:10337):
```rust
            settings::Setting::Theme | settings::Setting::SystemAccent => {
                self.palette = theme::Palette::from_config(&self.config.ui).0;
                let worn = self.system_accent.filter(|_| self.config.ui.system_accent);
                if let Some(accent) = worn {
                    self.palette.wear(accent);
                }
                self.repaint = Repaint::Wipe;
                None
            }
```

### 6. src/shell/run.rs
- In `run`, right after `spawn_media_keys(...)`:
```rust
    if config.ui.system_accent {
        super::accent::follow(&action_tx);
    }
```
- In `side_effects`, beside the other `SettingChanged` arms:
```rust
        Action::SettingChanged(settings::Setting::SystemAccent) if app.config.ui.system_accent => {
            super::accent::follow(action_tx);
        }
```
The config is already changed when this arm runs. The theme's accent shows for the instant before the first answer.

### 7. src/shell/settings.rs
- Variant after `Theme`: `/// Whether the system's accent colour takes the place of the theme's.` then `SystemAccent,`.
- `ALL: [Setting; 60]`, with `Setting::SystemAccent` right after `Setting::Theme`.
- kind: `Kind::Toggle`. group: `Setting::NerdFont | Setting::Theme | Setting::SystemAccent => "Appearance"`.
- label: `"System accent colour"`.
- explain: `"Take the accent colour set in your system, where it has one, over the theme's, and follow it as it changes."`
- cycle: `Setting::SystemAccent => config.ui.system_accent = !config.ui.system_accent,`
- value_of: `Setting::SystemAccent => on_off(config.ui.system_accent),`

### 8. README.md
- Line 113: `- Seven themes, any colour by hand, and your system's accent colour if you want it`.
- Themes, after the paragraph on the eleven names:
```toml
[ui]
system_accent = true   # off by default
```
"The accent colour set in your system, over the theme's and over one set by hand; Settings › System accent colour is the same key. It changes as the system's does, and is lightened where it would be too dark to read. macOS and Windows have one; on Linux the desktop names it through the XDG settings portal, as GNOME and KDE do. Where there is none, the theme keeps its own."

### How a change is learnt while running
- macOS: the notification wakes a thread, which reads the colour again.
- Windows: the same, from `ColorValuesChanged`.
- Linux: the portal's `SettingChanged` signal.
- All three send `Action::SystemAccent`, and the next frame is repainted. Nothing polls.

### Before merging
1. Run the four checks of CLAUDE.md, plus the Windows clippy from the Mac.
2. Take a WezTerm screenshot with the switch on.
3. Do the live macOS check described under risks.

# tests

Break the covered line after writing each test and watch it fail.

**1. src/shell/tests/draw.rs**: `the_system_s_accent_colour_is_drawn_while_its_row_is_on_and_follows_each_change`
- Setup: `signed_in(Section::Settings)`, theme `catppuccin` so colours are RGB whatever terminal runs the test, `[ui.colors] accent = "#ff0000"`, then `SettingChanged(Theme)`. A closure collects every `fg` drawn at 120x40, as the test at :223 does. `go_to_setting(SystemAccent)`.
- `SystemAccent(Some([0, 122, 255]))` with the row off: red is drawn, `Rgb(112, 181, 255)` is not.
- `press_through('l')`: the row reads On, the config is true, `Rgb(112, 181, 255)` is drawn and red is gone. This proves it wins over a hand-set colour.
- `SystemAccent(Some([255, 149, 0]))`: `Rgb(255, 196, 112)` is drawn and `take_repaint()` is `Wipe`. The same again gives `Repaint::None`.
- `SystemAccent(None)`: red is back.
- Give blue again, then `l`: off, and red is drawn.

**2. Same file**: `the_system_s_accent_colour_is_kept_when_the_service_is_switched`
- Row on, blue told, `Action::SwitchProvider`, then `theme = "nord"` and `SettingChanged(Theme)`. Assert `app.palette.accent == Rgb(112, 181, 255)`. It fails if leave_service drops the field.

**3. src/shell/theme.rs**: `a_system_accent_is_lightened_until_it_reads_and_keeps_its_hue`
- On catppuccin: navy `[0, 0, 128]` becomes `Rgb(160, 160, 208)`; black becomes `Rgb(184, 184, 184)`; `[255, 224, 160]` and `[255; 3]` are left alone.
- On a palette whose accent is `Color::Indexed(48)`: `[0, 122, 255]` becomes `Indexed(75)`.

**4. src/shell/settings.rs**
- Add `SystemAccent` to the existing step test at :1578: Off by default, On after a step either way, `Kind::Toggle`.
- The tests over `Setting::ALL` (alignment, words under the row, groups in one piece) cover the rest.

**5. src/config/mod.rs:1836**
- The added line makes the existing round-trip test cover the key.

**6. src/shell/accent.rs, in-file**
- `a_channel_out_of_range_means_no_accent`: `[0.0, 0.5, 1.0]` gives `[0, 128, 255]`; -1, 1.1 and NaN give `None`.
- `#[cfg(any(target_os = "macos", windows))] the_accent_is_told_at_once`: run `system::watch` on a thread with a channel, and expect `Some` within 10 s. On macOS, then post `NSSystemColorsDidChangeNotification` on the default centre and expect a second answer. That reaches this process alone and changes nothing on the machine. It calls `watch`, not `follow`, because of the `Once`.

**7. tests/mpris.rs, Linux only**: `the_accent_colour_is_read_from_the_desktop_s_portal_and_followed`
- Reuse `PrivateBus`, and return early when there is no `dbus-daemon`. Say in the file header that it covers the accent colour too.
- A fake portal made with `zbus::interface` owns `org.freedesktop.portal.Desktop` before `follow` is called, so a real portal is never started. Its `ReadOne` answers `(1.0, 0.5, 0.0)`.
- Call `sonora_tui::shell::accent::follow(&actions)`; the first action's Debug is `SystemAccent(Some([255, 128, 0]))`.
- Emit `SettingChanged` for `color-scheme`, then for `accent-color` with `(0.0, 0.0, 1.0)`: the next action is `SystemAccent(Some([0, 0, 255]))`, so the first signal was passed over.
- Emit `(-1.0, -1.0, -1.0)`: `SystemAccent(None)`.

**Not covered by a test**: the two calls to `follow` in run.rs. `run` needs a terminal, and a loop test pressing the row would reach the real system, so do not write one. Check them in the live run, once with the key set at start and once switched on in Settings.

# risks

**Not verified, because this pass was read-only**

1. **macOS, a change while running.** Sonora is a real NSApplication; this app has none until a sign-in window opens. Reading the colour should work without one. I have not confirmed that AppKit posts `NSSystemColorsDidChangeNotification`, or refreshes the colour, in such a process. Test 6 posts the notification itself, so it does not prove this.
   - Live check: with the switch on, the owner changes System Settings › Appearance › Accent colour and watches the app. It is their machine's setting, so it is theirs to change.
   - If nothing moves, create the application object at the top of the macOS `watch`. The features needed are already on: `NSOperationQueue::mainQueue().addOperationWithBlock(&RcBlock::new(|| { if let Some(mtm) = MainThreadMarker::new() { NSApplication::sharedApplication(mtm); } }))`.
   - It is not in the plan from the start because it contacts the window server, which may fail over SSH. Without it, the worst case is a colour that updates at the next start.

2. **zbus 6 names.** This repo already uses `Connection::session`, `Proxy::new`, `call_method`, `receive_signal`, `body().deserialize()` and `OwnedVariant`. Not seen in use here: `OwnedVariant` into `(f64, f64, f64)`, and in the test the `interface` macro, building a variant and `emit_signal`. They compile on Linux only, so CI is the first to say.

3. **windows 0.101.** Sonora's code is written for 0.62. Binding the result of `ColorValuesChanged` keeps it registered whichever type that version returns. Run the Windows clippy from the Mac before the pull request.

**Behaviour to know**
- The system colour wins over `[ui.colors] accent`, as in Sonora. Otherwise the row would seem dead to anyone who set one by hand.
- The lossless badge is drawn in the accent, so an orange or yellow system accent sits close to the amber of hi-res. Graphite sits close to the dimmed text. The Gruvbox theme already has the first of these.
- A Linux portal older than `ReadOne` gives no colour at start, only at the next change.
- The theme's own accent shows for an instant at launch before the system answers.

**Left out**
- Sonora's 0.85 cap on saturation: barely visible once the colour is lightened.
- The selection band in the accent's colour: this app keeps it grey on purpose (theme.rs, `row_focused`).
- Sonora's rule that a cover's tint comes first: there is no such tint here.
- Watching from launch whatever the switch says: on Linux that could start a portal nobody asked for.