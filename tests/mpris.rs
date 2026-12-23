//! The Linux media keys, against a real D-Bus session.
//!
//! Registering with the desktop is the whole feature, and it cannot be
//! checked by calling the handlers directly: what matters is that the name
//! appears on the bus and that a command sent over it reaches the app. This
//! starts a private session bus and does exactly that.
#![cfg(target_os = "linux")]

use std::time::Duration;

use futures::{Stream, StreamExt as _};
use sonora_tui::domain::{Track, TrackId};
use sonora_tui::shell::mediakeys::{State, StateSender};

/// How long anything here may take before the test gives up on it.
const PATIENCE: Duration = Duration::from_secs(10);

/// A session bus of this test's own, torn down with it.
///
/// The user's own bus is not the place for this: the test registers the
/// same name the running app does, so it would either fail against a
/// running sonora-tui or, worse, be mistaken for it by the desktop. Skipped
/// rather than failed where `dbus-daemon` is not installed: a developer's
/// machine may have none, and this is not what their build should break on.
///
/// It is named in the environment, which the whole process shares, so one
/// test at a time has one.
struct PrivateBus {
    daemon: std::process::Child,
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

impl PrivateBus {
    async fn start() -> Option<Self> {
        use std::io::BufRead;
        static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let turn = TURN.lock().await;
        let mut daemon = std::process::Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .ok()?;
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take()?)
            .read_line(&mut address)
            .ok()?;
        // Read by zbus when the connection is made, so it has to be set
        // before the player registers.
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address.trim());
        Some(Self {
            daemon,
            _turn: turn,
        })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// The player on a bus of its own, between the app and a desktop.
struct Desktop {
    /// What plays, as the app says it at every frame.
    states: StateSender,
    /// What the app was asked to do.
    asked: tokio::sync::mpsc::UnboundedReceiver<sonora_tui::shell::Action>,
    /// The player, as the desktop finds it under its name.
    player: zbus::Proxy<'static>,
    _bus: PrivateBus,
}

impl Desktop {
    /// The player registered while `state` plays, or nothing where there is
    /// no `dbus-daemon`.
    async fn finding(state: State) -> Option<Self> {
        const NAME: &str = "org.mpris.MediaPlayer2.sonora_tui";
        let Some(bus) = PrivateBus::start().await else {
            eprintln!("no dbus-daemon; skipping");
            return None;
        };
        let (states, watched) = sonora_tui::shell::mediakeys::channel();
        states.send(state).expect("the receiver is alive");
        let (actions, asked) = tokio::sync::mpsc::unbounded_channel();
        sonora_tui::shell::spawn_media_keys(actions, watched);

        let connection = zbus::Connection::session().await.expect("session bus");
        let names = zbus::fdo::DBusProxy::new(&connection).await.expect("names");
        let name = zbus::names::BusName::try_from(NAME).expect("a name");
        // Registering is a round trip over the bus.
        let registered = async {
            while !names.name_has_owner(name.clone()).await.expect("an answer") {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(PATIENCE, registered)
            .await
            .expect("the player is on the bus under its own name");
        let player = zbus::Proxy::new(
            &connection,
            NAME,
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
        );
        let player = player.await.expect("a proxy");
        Some(Self {
            states,
            asked,
            player,
            _bus: bus,
        })
    }

    fn plays(&self, state: State) {
        self.states.send(state).expect("the player is listening");
    }

    /// What the app is asked to do when the desktop calls `method`.
    async fn asks(&mut self, method: &str) -> Vec<String> {
        self.player.call_method(method, &()).await.expect(method);
        std::iter::from_fn(|| self.asked.try_recv().ok())
            .map(|action| format!("{action:?}"))
            .collect()
    }
}

/// What comes next, when it does.
async fn next<T>(stream: &mut (impl Stream<Item = T> + Unpin)) -> T {
    let came = tokio::time::timeout(PATIENCE, stream.next()).await;
    came.ok().flatten().expect("nothing came")
}

fn a_track() -> Track {
    Track {
        id: TrackId::from(7),
        album: "An Album".into(),
        ..Track::sample("A Track", "Someone", Duration::from_secs(200))
    }
}

/// `track` playing, with a queue either side of it.
fn playing(track: Track) -> State {
    State {
        track: Some(track),
        playing: true,
        position: Duration::from_secs(5),
        can_next: true,
        can_previous: true,
    }
}

#[tokio::test]
async fn the_player_appears_on_the_bus_and_its_commands_reach_the_app() {
    let Some(mut desktop) = Desktop::finding(playing(a_track())).await else {
        return;
    };

    // What the desktop shows.
    let status: String = desktop
        .player
        .get_property("PlaybackStatus")
        .await
        .expect("status");
    assert_eq!(status, "Playing", "the desktop is told it is playing");

    // And what the keys do: each command arrives as the action the keyboard
    // would have sent.
    assert_eq!(desktop.asks("PlayPause").await, ["TogglePause"]);
    assert_eq!(desktop.asks("Next").await, ["QueueNext"]);
    assert_eq!(desktop.asks("Previous").await, ["QueuePrevious"]);
}

#[tokio::test]
async fn a_jump_is_signalled_and_playing_on_is_not() {
    let Some(mut desktop) = Desktop::finding(playing(a_track())).await else {
        return;
    };
    let seeked = desktop.player.receive_signal("Seeked").await;
    let mut seeked = seeked.expect("subscribed");
    let at = |seconds| State {
        position: Duration::from_secs(seconds),
        ..playing(a_track())
    };

    desktop.plays(at(150));
    let position = next(&mut seeked).await.body().deserialize();
    assert_eq!(position, Ok(150_000_000_i64), "sought ahead");

    // Played on, as the desktop's own clock did, with the time of a command
    // for the player to see it, then begun again.
    desktop.plays(at(151));
    assert_eq!(desktop.asks("Next").await, ["QueueNext"]);
    desktop.plays(at(0));
    let position = next(&mut seeked).await.body().deserialize();
    assert_eq!(position, Ok(0_i64), "and nothing for having played on");

    // A second is no jump, but the desktop is told where a pause was made:
    // that second would be added to the next.
    desktop.plays(State {
        playing: false,
        ..at(1)
    });
    let position = next(&mut seeked).await.body().deserialize();
    assert_eq!(position, Ok(1_000_000_i64), "paused");
}
