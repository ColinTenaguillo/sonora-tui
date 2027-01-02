//! The Linux media keys, against a real D-Bus session.
//!
//! Registering with the desktop is the whole feature, and it cannot be
//! checked by calling the handlers directly: what matters is that the name
//! appears on the bus and that a command sent over it reaches the app. This
//! starts a private session bus and does exactly that.
//!
//! The desktop's accent colour comes over the same bus, so it is read here
//! too.
#![cfg(target_os = "linux")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::{FutureExt as _, Stream, StreamExt as _};
use sonora_tui::domain::{Track, TrackId};
use sonora_tui::shell::mediakeys::{State, StateSender};
use zbus::OwnedVariant;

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
    /// Where the app writes in the meantime, rather than in the user's own
    /// folders.
    home: PathBuf,
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

impl PrivateBus {
    async fn start() -> Option<Self> {
        use std::io::BufRead;
        static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let turn = TURN.lock().await;
        let mut daemon = std::process::Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            // Where it would keep a folder of its own.
            .env_remove("XDG_RUNTIME_DIR")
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
        let home = std::env::temp_dir().join(format!("sonora-tui-mpris-{}", std::process::id()));
        for folder in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_RUNTIME_DIR",
        ] {
            std::env::set_var(folder, &home);
        }
        // The covers are asked of a server on this machine, which a proxy
        // the shell names could not reach.
        std::env::set_var("NO_PROXY", "127.0.0.1");
        Some(Self {
            daemon,
            home,
            _turn: turn,
        })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

type Metadata = HashMap<String, OwnedVariant>;

/// The player on a bus of its own, between the app and a desktop.
struct Desktop {
    /// What plays, as the app says it at every frame.
    states: StateSender,
    /// What the app was asked to do.
    asked: tokio::sync::mpsc::UnboundedReceiver<sonora_tui::shell::Action>,
    /// The player, as the desktop finds it under its name.
    player: zbus::Proxy<'static>,
    metadata: zbus::proxy::PropertyStream<'static, Metadata>,
    bus: PrivateBus,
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
            metadata: player.receive_property_changed("Metadata").await,
            player,
            bus,
        })
    }

    fn plays(&self, state: State) {
        self.states.send(state).expect("the player is listening");
    }

    /// What the app is asked to do when the desktop calls `method`.
    async fn asks(&mut self, method: &str) -> Vec<String> {
        self.player.call_method(method, &()).await.expect(method);
        self.was_asked()
    }

    fn was_asked(&mut self) -> Vec<String> {
        std::iter::from_fn(|| self.asked.try_recv().ok())
            .map(|action| format!("{action:?}"))
            .collect()
    }

    /// The metadata as the desktop next hears of it: what is there first,
    /// then each change the player announces.
    async fn hears_of(&mut self) -> Metadata {
        let metadata = next(&mut self.metadata).await;
        metadata.get().await.expect("the metadata")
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
        ..State::default()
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
async fn play_while_playing_and_pause_or_stop_while_paused_do_nothing() {
    let Some(mut desktop) = Desktop::finding(playing(a_track())).await else {
        return;
    };
    let nothing: [&str; 0] = [];
    assert_eq!(desktop.asks("Play").await, nothing);
    assert_eq!(desktop.asks("Pause").await, ["TogglePause"]);
    assert_eq!(desktop.asks("Stop").await, ["TogglePause"]);

    desktop.plays(State {
        playing: false,
        ..playing(a_track())
    });
    assert_eq!(desktop.asks("Pause").await, nothing);
    assert_eq!(desktop.asks("Stop").await, nothing);
    assert_eq!(desktop.asks("Play").await, ["TogglePause"]);
}

#[tokio::test]
async fn the_desktop_moves_the_song_and_sets_the_volume_shuffle_and_repeat() {
    use sonora_tui::playback::Repeat;
    let Some(mut desktop) = Desktop::finding(playing(a_track())).await else {
        return;
    };
    let player = desktop.player.clone();
    // What it shows, and follows as it changes.
    let mut volume = player.receive_property_changed::<f64>("Volume").await;
    let mut seeked = player.receive_signal("Seeked").await.expect("subscribed");
    assert_eq!(next(&mut volume).await.get().await, Ok(0.0));
    let can_seek = player.get_property::<bool>("CanSeek").await;
    assert_eq!(can_seek, Ok(false));
    desktop.plays(State {
        can_seek: true,
        volume: 0.5,
        shuffled: true,
        repeat: Repeat::One,
        ..playing(a_track())
    });
    assert_eq!(next(&mut volume).await.get().await, Ok(0.5));
    assert_eq!(player.get_property::<bool>("CanSeek").await, Ok(true));
    assert_eq!(player.get_property::<bool>("Shuffle").await, Ok(true));
    let repeat = player.get_property::<String>("LoopStatus").await;
    assert_eq!(repeat.as_deref(), Ok("Track"));

    // A seek of a second, which playing on would not be told from.
    let position = next(&mut seeked).await.body().deserialize();
    assert_eq!(position, Ok(5_000_000_i64), "as of any change");
    let on = State {
        can_seek: true,
        volume: 0.5,
        shuffled: true,
        repeat: Repeat::One,
        seeks: 1,
        position: Duration::from_secs(6),
        ..playing(a_track())
    };
    desktop.plays(on.clone());
    let position = next(&mut seeked).await.body().deserialize();
    assert_eq!(position, Ok(6_000_000_i64));

    // What it asks. A place in another track, before the start or past the
    // end is none.
    let path = desktop.hears_of().await.remove("mpris:trackid");
    let path = path.map(zbus::ObjectPath::try_from).expect("an id");
    let path = path.expect("a path");
    let other = zbus::ObjectPath::from_static_str_unchecked("/another");
    let past = 200_000_001;
    for (track, at) in [
        (&path, 90_000_000_i64),
        (&other, 1),
        (&path, -1),
        (&path, past),
    ] {
        let sent = player.call_method("SetPosition", &(track, at)).await;
        sent.expect("SetPosition");
    }
    for by in [10_000_000_i64, -10_000_000] {
        player.call_method("Seek", &by).await.expect("Seek");
    }
    assert_eq!(
        desktop.was_asked(),
        ["Asked(To(90s))", "Asked(Ahead(10s))", "Asked(Back(10s))"]
    );
    // The bus tells the new level alone, though the app takes a moment.
    while volume.next().now_or_never().is_some() {}
    let taken = async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        desktop.plays(State { volume: 0.25, ..on });
    };
    let (set, ()) = tokio::join!(player.set_property("Volume", 0.25), taken);
    set.expect("Volume");
    assert_eq!(next(&mut volume).await.get().await, Ok(0.25));
    player
        .set_property("Shuffle", false)
        .await
        .expect("Shuffle");
    for repeat in ["None", "Playlist", "Track"] {
        let set = player.set_property("LoopStatus", repeat).await;
        set.expect("LoopStatus");
    }
    assert_eq!(
        desktop.was_asked(),
        [
            "Asked(Volume(0.25))",
            "Asked(Shuffle(false))",
            "Asked(Repeat(Off))",
            "Asked(Repeat(All))",
            "Asked(Repeat(One))",
        ]
    );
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

#[tokio::test]
async fn every_track_has_a_path_of_its_own_whatever_its_id_is_made_of() {
    let of = |id: &str| {
        playing(Track {
            id: TrackId::from(id),
            ..a_track()
        })
    };
    let file = "local:/music/a-b.flac";
    let station = "station:https://radio.test/live?token=s3cret";
    let Some(mut desktop) = Desktop::finding(of(file)).await else {
        return;
    };
    let mut paths = Vec::new();
    for id in [file, "a-b_c1D2e3F", station, file] {
        if !paths.is_empty() {
            desktop.plays(of(id));
        }
        let mut told = desktop.hears_of().await;
        let path = told.remove("mpris:trackid").map(zbus::ObjectPath::try_from);
        let path = path.expect("an id").expect("a path").to_string();
        assert!(path.starts_with("/dev/sonora_tui/track/"), "{path}");
        assert!(!path.contains("music") && !path.contains("s3cret"));
        paths.push(path);
    }
    assert_eq!(paths[0], paths[3], "the same track again");
    paths.truncate(3);
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), 3, "{paths:?}");
}

/// A music server on this machine: its address, each request it is sent, and
/// where to hand it the picture it answers that one with.
fn music_server() -> (
    String,
    std::sync::mpsc::Receiver<String>,
    std::sync::mpsc::Sender<Vec<u8>>,
) {
    use std::io::{Read as _, Write as _};
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", server.local_addr().expect("its address"));
    // The listener's own server: no other of this machine is asked for a
    // picture.
    music::picture::trust(&address);
    let (heard, requests) = std::sync::mpsc::channel();
    let (answer, answers) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        for mut client in server.incoming().flatten() {
            let mut request = [0; 4096];
            let read = client.read(&mut request).unwrap_or_default();
            let _ = heard.send(String::from_utf8_lossy(&request[..read]).into_owned());
            let Ok(picture) = answers.recv() else {
                return;
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                picture.len()
            );
            let _ = client.write_all(&[head.as_bytes(), &picture].concat());
        }
    });
    (address, requests, answer)
}

/// A picture `side` pixels wide, so that two of them differ.
fn picture(side: u32) -> Vec<u8> {
    let mut file = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(side, side)
        .write_to(&mut file, image::ImageFormat::Png)
        .expect("a png");
    file.into_inner()
}

/// Where the desktop is told the cover is, once checked that nothing it is
/// told would let it in to the server.
fn cover(told: &Metadata) -> Option<String> {
    let text = format!("{told:?}");
    assert!(text.contains("A Track"), "{text}");
    assert!(!text.contains("s3cret"), "{text}");
    let address = told.get("mpris:artUrl")?;
    Some(address.try_clone().ok()?.try_into().expect("an address"))
}

#[tokio::test]
async fn a_cover_is_published_as_a_file_and_never_as_the_address_that_carries_the_sign_in() {
    use std::os::unix::fs::PermissionsExt as _;
    let (server, requests, answer) = music_server();
    let track = |id: u64, cover: u64| {
        playing(Track {
            id: TrackId::from(id),
            cover: Some(format!(
                "{server}/rest/getCoverArt?u=me&t=s3cret&s=salt&id={cover}"
            )),
            ..a_track()
        })
    };
    let Some(mut desktop) = Desktop::finding(track(1, 1)).await else {
        return;
    };

    // The title is not held back until the server answers.
    assert_eq!(cover(&desktop.hears_of().await), None);
    answer.send(picture(1)).expect("asked for");
    let first = cover(&desktop.hears_of().await).expect("a cover");
    let file = first.strip_prefix("file://").map(Path::new);
    let file = file.expect("a file").to_owned();
    assert!(file.starts_with(&desktop.bus.home), "{first}");
    assert_eq!(std::fs::read(&file).ok(), Some(picture(1)));
    let mode = std::fs::metadata(&file).expect("there").permissions();
    assert_eq!(mode.mode() & 0o777, 0o600, "its owner's alone");

    // The album's next track has the same one at once, and the one after it
    // another, which takes its place.
    desktop.plays(track(2, 1));
    assert_eq!(cover(&desktop.hears_of().await), Some(first.clone()));
    desktop.plays(track(3, 3));
    assert_eq!(cover(&desktop.hears_of().await), None);
    answer.send(picture(3)).expect("asked for");
    let last = cover(&desktop.hears_of().await).expect("a cover");
    assert_ne!(last, first);
    assert!(!file.exists(), "nothing shows it any more");
    let asked: Vec<String> = requests.try_iter().collect();
    assert_eq!(asked.len(), 2, "each cover once: {asked:?}");

    // One already on disk is told where it is.
    let on_disk = "file:///music/album/cover.jpg";
    desktop.plays(playing(Track {
        cover: Some(on_disk.into()),
        ..a_track()
    }));
    assert_eq!(cover(&desktop.hears_of().await).as_deref(), Some(on_disk));

    // The app closed, it leaves nothing behind.
    drop(desktop.states);
    let folder = file.parent().expect("a folder");
    let left = || std::fs::read_dir(folder).expect("read").count();
    let cleared = async {
        while left() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let cleared = tokio::time::timeout(PATIENCE, cleared).await;
    assert_eq!(cleared, Ok(()), "{last} is still there");
}

/// Where a desktop's portal keeps its settings.
const PORTAL: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";

const APPEARANCE: &str = "org.freedesktop.appearance";
const ORANGE: (f64, f64, f64) = (1.0, 0.5, 0.0);
const BLUE: (f64, f64, f64) = (0.0, 0.0, 1.0);

/// The settings of a desktop, with its accent colour. Where it has none yet,
/// it is set to blue just as it is asked for.
struct Portal(Option<(f64, f64, f64)>);

#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl Portal {
    async fn read_one(
        &self,
        #[zbus(connection)] bus: &zbus::Connection,
        namespace: &str,
        key: &str,
    ) -> zbus::fdo::Result<OwnedVariant> {
        assert_eq!((namespace, key), (APPEARANCE, "accent-color"));
        if let Some(accent) = self.0 {
            return Ok(a_colour(accent));
        }
        changed(bus, APPEARANCE, "accent-color", a_colour(BLUE)).await;
        Err(zbus::fdo::Error::Failed("no such setting".into()))
    }
}

impl Portal {
    /// On the bus before it is asked for, or asking would start the real one.
    async fn open(self) -> zbus::Connection {
        let bus = zbus::connection::Builder::session()
            .name("org.freedesktop.portal.Desktop")
            .serve_at(PORTAL, self);
        bus.build().await.expect("a portal")
    }
}

/// The portal on `bus` says that a setting is now `value`.
async fn changed(bus: &zbus::Connection, namespace: &str, key: &str, value: OwnedVariant) {
    let signal = (namespace, key, value);
    let sent = bus.emit_signal(None::<&str>, PORTAL, SETTINGS, "SettingChanged", &signal);
    sent.await.expect("SettingChanged");
}

fn a_colour(channels: (f64, f64, f64)) -> OwnedVariant {
    let colour = zbus::Variant::from(channels);
    colour.try_into().expect("a colour holds no file")
}

type Told = tokio::sync::mpsc::UnboundedReceiver<sonora_tui::shell::Action>;

async fn next_told(told: &mut Told) -> String {
    let action = tokio::time::timeout(PATIENCE, told.recv()).await;
    format!("{:?}", action.ok().flatten().expect("nothing was told"))
}

#[tokio::test]
async fn the_accent_colour_is_read_from_the_desktop_s_portal_and_followed() {
    let Some(_bus) = PrivateBus::start().await else {
        eprintln!("no dbus-daemon; skipping");
        return;
    };
    let portal = Portal(Some(ORANGE)).open().await;
    let (actions, mut told) = tokio::sync::mpsc::unbounded_channel();
    // The second time, as the row in Settings is turned on again, does
    // nothing: the colour would be told twice.
    sonora_tui::shell::accent::follow(&actions);
    sonora_tui::shell::accent::follow(&actions);
    assert_eq!(
        next_told(&mut told).await,
        "SystemAccent(Some([255, 128, 0]))"
    );

    // Neither is the accent colour of the desktop.
    let dark = OwnedVariant::from(1_u32);
    changed(&portal, APPEARANCE, "color-scheme", dark).await;
    changed(&portal, "org.example", "accent-color", a_colour(ORANGE)).await;
    changed(&portal, APPEARANCE, "accent-color", a_colour(BLUE)).await;
    assert_eq!(
        next_told(&mut told).await,
        "SystemAccent(Some([0, 0, 255]))"
    );
    // How a portal says that none is set.
    let none = a_colour((-1.0, -1.0, -1.0));
    changed(&portal, APPEARANCE, "accent-color", none).await;
    assert_eq!(next_told(&mut told).await, "SystemAccent(None)");
}

#[tokio::test]
async fn an_accent_colour_first_set_as_the_portal_is_asked_for_it_is_told() {
    let Some(_bus) = PrivateBus::start().await else {
        eprintln!("no dbus-daemon; skipping");
        return;
    };
    let _portal = Portal(None).open().await;
    let (actions, mut told) = tokio::sync::mpsc::unbounded_channel();
    sonora_tui::shell::accent::watch(actions);
    assert_eq!(
        next_told(&mut told).await,
        "SystemAccent(Some([0, 0, 255]))"
    );
}
