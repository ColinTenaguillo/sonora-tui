//! The system's accent colour, which the palette wears while `[ui]
//! system_accent` is on. macOS and Windows name it to whoever asks and say
//! when it changes; a Linux desktop does through the XDG settings portal.

use tokio::sync::mpsc::UnboundedSender;

use super::Action;

/// Keeps the app told of the system's accent colour for as long as it runs.
/// Called once the switch is on and not before: on Linux, asking starts the
/// desktop's portal. Calls after the first do nothing.
pub fn follow(actions: &UnboundedSender<Action>) {
    static FOLLOWED: std::sync::Once = std::sync::Once::new();
    FOLLOWED.call_once(|| watch(actions.clone()));
}

/// Public so the integration test can have a desktop of its own followed
/// after another.
pub fn watch(actions: UnboundedSender<Action>) {
    // A closed channel means the app is shutting down.
    let tell = move |accent| {
        let _ = actions.send(Action::SystemAccent(accent));
    };
    #[cfg(target_os = "linux")]
    tokio::spawn(async move { ended(system::watch(tell).await) });
    #[cfg(any(target_os = "macos", windows))]
    std::thread::spawn(move || ended(system::watch(tell)));
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    drop(tell);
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
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn colour(channels: [f64; 3]) -> Option<[u8; 3]> {
    let set = channels.iter().all(|channel| (0.0..=1.0).contains(channel));
    set.then(|| channels.map(|channel| (channel * 255.0).round() as u8))
}

#[cfg(target_os = "linux")]
mod system {
    use futures::StreamExt as _;
    use mpris_server::zbus::{Connection, OwnedVariant, Proxy};

    /// Where the portal keeps the accent colour.
    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "accent-color";

    /// Tells the accent colour, then again at each change.
    pub(super) async fn watch(tell: impl Fn(Option<[u8; 3]>)) -> anyhow::Result<()> {
        let bus = Connection::session().await?;
        let portal = Proxy::new(
            &bus,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        );
        let portal = portal.await?;
        // Before the first read, so that a change between the two is not
        // missed. The portal tells of every setting; the bus lets this one
        // alone through.
        let changes =
            portal.receive_signal_with_args("SettingChanged", &[(0, NAMESPACE), (1, KEY)]);
        let mut changes = changes.await?;
        // A portal without the key answers with an error, and may gain it
        // later.
        if let Ok(answer) = portal.call_method("ReadOne", &(NAMESPACE, KEY)).await {
            tell(named(answer.body().deserialize()?)?);
        }
        while let Some(change) = changes.next().await {
            let (_, _, value): (String, String, OwnedVariant) = change.body().deserialize()?;
            tell(named(value)?);
        }
        Ok(())
    }

    fn named(value: OwnedVariant) -> anyhow::Result<Option<[u8; 3]>> {
        let (r, g, b): (f64, f64, f64) = value.try_into()?;
        Ok(super::colour([r, g, b]))
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSColor, NSColorSpace, NSSystemColorsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter};

    /// Tells the accent colour, then again at each change. The main thread's
    /// run loop, turned for the media keys, is what brings a change in.
    pub(super) fn watch(tell: impl Fn(Option<[u8; 3]>)) -> anyhow::Result<()> {
        let (changed, changes) = std::sync::mpsc::channel();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            let _ = changed.send(());
        });
        let center = NSNotificationCenter::defaultCenter();
        // Before the first read, so that a change between the two is not
        // missed.
        let name = unsafe { NSSystemColorsDidChangeNotification };
        // The center keeps what it is given until told otherwise.
        unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block);
        }
        loop {
            tell(accent());
            changes.recv()?;
        }
    }

    /// With Multicolour chosen, macOS answers with its blue.
    fn accent() -> Option<[u8; 3]> {
        let srgb = NSColorSpace::sRGBColorSpace();
        let accent = NSColor::controlAccentColor().colorUsingColorSpace(&srgb)?;
        super::colour([
            accent.redComponent(),
            accent.greenComponent(),
            accent.blueComponent(),
        ])
    }
}

#[cfg(windows)]
mod system {
    use windows::Foundation::TypedEventHandler;
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    /// Tells the accent colour, then again at each change. Windows says so on
    /// a thread of its own, and only while the settings it was asked on are
    /// alive.
    pub(super) fn watch(tell: impl Fn(Option<[u8; 3]>)) -> anyhow::Result<()> {
        let settings = UISettings::new()?;
        let (changed, changes) = std::sync::mpsc::channel();
        settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = changed.send(());
            Ok(())
        }))?;
        loop {
            let accent = settings.GetColorValue(UIColorType::Accent)?;
            tell(Some([accent.R, accent.G, accent.B]));
            changes.recv()?;
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_channel_out_of_range_means_no_accent() {
        use super::colour;
        assert_eq!(colour([0.0, 0.5, 1.0]), Some([0, 128, 255]));
        for out in [-1.0, 1.1, f64::NAN] {
            assert_eq!(colour([out, 0.5, 0.5]), None, "{out}");
            assert_eq!(colour([0.5, 0.5, out]), None, "{out}");
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn the_accent_is_told_at_once() {
        use std::time::Duration;
        let (told, tells) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            super::system::watch(|accent| {
                let _ = told.send(accent);
            })
        });
        let first = tells.recv_timeout(Duration::from_secs(10));
        assert!(matches!(first, Ok(Some(_))), "{first:?}");
        // What macOS tells an app when the colour changes, told to this
        // process alone: nothing changes on the machine.
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSSystemColorsDidChangeNotification;
            use objc2_foundation::NSNotificationCenter;
            let center = NSNotificationCenter::defaultCenter();
            unsafe {
                center.postNotificationName_object(NSSystemColorsDidChangeNotification, None);
            }
            assert_eq!(tells.recv_timeout(Duration::from_secs(10)), first);
        }
    }
}
