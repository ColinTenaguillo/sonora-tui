//! What the log file is written through.

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::LazyLock;

use tracing::Subscriber;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::EnvFilter;

/// What is logged when `RUST_LOG` does not say. sonora's crates are in it
/// at `warn`, each under its own name: the engine tells the shell only that
/// a track could not play, and writes why here. A crate of sonora's
/// workspace that comes to be built in goes here too, or what it warns of
/// is dropped: a test checks it.
const DEFAULT_FILTER: &str = "sonora_tui=info,music=warn,storage=warn,webview=warn,rodio=warn,\
    engine=warn,sound=warn,soloist=warn,spotify=warn,spotiffi=warn,tidal=warn,apple=warn,\
    deezer=warn,soundcloud=warn,youtube=warn,jellyfin=warn,plex=warn,subsonic=warn,local=warn,\
    logic=warn,scrobble=warn,lyrics=warn,lyric_sources=warn,artwork=warn,widevine=warn,\
    rooms=warn,agent=warn,tls=warn,ytmusic=warn";

/// The log's name, in the cache folder.
pub const FILE: &str = "sonora-tui.log";

/// The subscriber that writes the log to `file`, to be installed by `main`.
pub fn to<M>(file: M) -> impl Subscriber + Send + Sync
where
    M: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    tracing_subscriber::fmt()
        .with_writer(Redacted(file))
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| DEFAULT_FILTER.into()),
        )
        .finish()
}

/// A log writer that passes each record through [`redact`]: an address
/// loses its user info, query and fragment, the name after `user:` or
/// `/user/` is hidden and the home folder reads as `~`. The `music` crate
/// logs those as they are and leaves the hiding to whoever owns the log, and
/// the file gets attached to bug reports. A name or a secret written as
/// plain words is not recognised and still gets through.
struct Redacted<W>(W);

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for Redacted<M> {
    type Writer = Redacted<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        Redacted(self.0.make_writer())
    }
}

impl<W: Write> Write for Redacted<W> {
    /// The formatter hands over a whole record at a time, so an address is
    /// never split across two calls.
    fn write(&mut self, record: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(record);
        self.0.write_all(redact(&text).as_bytes())?;
        Ok(record.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// `text` as the log may have it: without the home folder, however it is
/// written there, then passed through `music::redact`.
pub(crate) fn redact(text: &str) -> String {
    static HOME: LazyLock<PathBuf> = LazyLock::new(|| std::env::home_dir().unwrap_or_default());
    music::redact(&without_home(text, &HOME.to_string_lossy())).into_owned()
}

/// `text` with `~` for the folder `home`, which has the account's name in
/// it. On Windows `{:?}` doubles its backslashes, and a music folder can be
/// typed with slashes: `music::redact` finds neither.
fn without_home(text: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    let mut text = text.to_owned();
    // A shorter one would be found all over the line.
    if home.len() > 1 {
        let quoted = format!("{home:?}");
        for home in [home, quoted.trim_matches('"'), &home.replace('\\', "/")] {
            text = text.replace(home, "~");
        }
    }
    text
}

/// Takes over stderr while the TUI owns the terminal: each line written to
/// it is handed to `line`, and what comes back points it at the terminal
/// again. Libraries write warnings straight to fd 2, which is the terminal
/// the TUI draws on, so their lines landed across the screen; GTK,
/// WebKitGTK and GStreamer do it in the Linux sign-in window and the web
/// processes it starts, which inherit fd 2 and keep writing to the pipe.
#[cfg(unix)]
pub fn divert_stderr(mut line: impl FnMut(String) + Send + 'static) -> io::Result<Diverted> {
    use std::io::BufRead;
    use std::os::fd::{AsFd, AsRawFd, IntoRawFd};
    // Close-on-exec, unlike `dup`: a child the app starts gets no handle on
    // the terminal through it. Kept open for as long as the process lives.
    let terminal = io::stderr().as_fd().try_clone_to_owned()?.into_raw_fd();
    let (reader, writer) = io::pipe()?;
    if unsafe { libc::dup2(writer.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
        return Err(io::Error::last_os_error());
    }
    std::thread::Builder::new()
        .name("stderr".into())
        .spawn(move || {
            for text in io::BufReader::new(reader)
                .split(b'\n')
                .map_while(Result::ok)
            {
                line(String::from_utf8_lossy(&text).into_owned());
            }
        })?;
    Ok(Diverted { terminal })
}

/// Logs a line a library wrote to stderr, as a warning, under the app's own
/// target so the default filter keeps it. The redaction applies: such a line
/// can name a stream's signed address or a path under the home folder.
pub fn from_stderr(line: String) {
    tracing::warn!(target: "sonora_tui::stderr", "{line}");
}

/// Elsewhere stderr stays where it is: nothing there is known to write to it.
#[cfg(not(unix))]
pub fn divert_stderr(_line: impl FnMut(String) + Send + 'static) -> io::Result<Diverted> {
    Ok(Diverted {})
}

/// The terminal's stderr, kept open while fd 2 points at the pipe.
#[derive(Clone, Copy)]
pub struct Diverted {
    #[cfg(unix)]
    terminal: std::os::raw::c_int,
}

impl Diverted {
    /// Points stderr at the terminal again, for what is printed once the
    /// TUI is gone: a panic's message, or the error the app ends on. Calling
    /// it twice does no harm.
    pub fn restore(self) {
        #[cfg(unix)]
        unsafe {
            libc::dup2(self.terminal, libc::STDERR_FILENO)
        };
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A log kept in memory, for whichever test reads one.
    #[derive(Clone, Default)]
    pub(crate) struct Sink(Arc<Mutex<Vec<u8>>>);

    impl Sink {
        pub(crate) fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Sink {
        fn write(&mut self, record: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(record)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl MakeWriter<'_> for Sink {
        type Writer = Sink;

        fn make_writer(&self) -> Sink {
            self.clone()
        }
    }

    /// The log of every test that reads none. While tracing knows of a single
    /// log, the first thread to reach a line says once and for all whether
    /// it is wanted: one with no log of its own said no for the test that was
    /// to read the line in its own.
    #[ctor::ctor(unsafe)]
    fn a_log_for_the_tests_that_read_none() {
        use tracing::subscriber::{set_global_default, NoSubscriber};
        let _ = set_global_default(NoSubscriber::new());
    }

    /// What writes the log where `RUST_LOG` asks for its debug level.
    pub(crate) fn at_debug(file: Sink) -> impl Subscriber + Send + Sync {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(Redacted(file))
            .finish()
    }

    fn logged(emit: impl FnOnce()) -> String {
        let file = Sink::default();
        tracing::subscriber::with_default(to(file.clone()), emit);
        file.text()
    }

    #[test]
    fn a_line_first_reached_by_a_thread_that_reads_no_log_is_written_for_one_that_does() {
        let line = || tracing::warn!("reached");
        let log = logged(|| {
            std::thread::scope(|other| other.spawn(line).join().expect("it only logs"));
            line();
        });
        assert!(log.contains("reached"), "{log}");
    }

    #[test]
    fn every_crate_taken_from_sonora_s_workspace_logs_its_warnings() {
        // The lockfile's, as one of them can bring another that Cargo.toml
        // does not name.
        let locked = include_str!("../../Cargo.lock").replace('\r', "");
        // By whole name: `lyrics=` holds `ics=` too.
        let filtered: Vec<&str> = DEFAULT_FILTER
            .split(',')
            .filter_map(|directive| directive.split('=').next())
            .map(str::trim)
            .collect();
        // Its app's repository, the one of the crates its apps share, or
        // the one of what YouTube Music is asked through.
        let ours = |package: &&str| {
            let from = |repo: &str| package.contains(&format!("github.com/sonorahq/{repo}?rev="));
            ["sonora", "sonora-core", "ytmusic-rs"]
                .into_iter()
                .any(from)
        };
        let named = |package: &str| {
            let name = package.split("name = \"").nth(1)?.split('"').next()?;
            Some(name.replace('-', "_"))
        };
        let crates: Vec<String> = locked
            .split("[[package]]")
            .filter(ours)
            .filter_map(named)
            .collect();
        assert!(crates.iter().any(|name| name == "music"), "{crates:?}");
        let missing = crates.iter().filter(|name| !filtered.contains(&&***name));
        let missing: Vec<&String> = missing.collect();
        assert!(missing.is_empty(), "not in the filter: {missing:?}");
    }

    #[test]
    fn a_logged_account_name_and_token_do_not_reach_the_file() {
        let line = logged(|| {
            tracing::warn!(
                "play in spotify:user:colin:collection from https://api.example/v1/me?token=s3cret"
            )
        });

        assert!(line.contains("spotify:user:<user>:collection"), "{line}");
        assert!(line.contains("https://api.example/v1/me?"), "{line}");
        assert!(!line.contains("colin"), "{line}");
        assert!(!line.contains("s3cret"), "{line}");
    }

    #[test]
    fn a_path_quoted_in_the_log_does_not_say_the_home_folder() {
        // On Windows, where the tests see the user's own, its backslashes
        // are doubled in the quotes.
        let song = std::env::home_dir().expect("a home").join("a.mp3");
        let line = logged(|| tracing::info!("no songs like {song:?}"));
        assert!(line.contains("no songs like \"~"), "{line}");
    }

    #[test]
    fn a_windows_home_folder_is_taken_out_of_a_path_however_it_is_written() {
        let home = r"C:\Users\Jane Doe";
        let song = crate::domain::TrackId(format!(r"local:{home}\Music\a.mp3"));
        let line = without_home(&format!("{song} is {song:?}"), home);
        assert_eq!(
            line,
            r#"local:~\Music\a.mp3 is TrackId("local:~\\Music\\a.mp3")"#
        );
        // As a music folder can be typed in the config.
        let typed = without_home("cannot read folder C:/Users/Jane Doe/Music", home);
        assert_eq!(typed, "cannot read folder ~/Music");
        // No folder, or one that is all over the line.
        for home in ["", "/", "."] {
            assert_eq!(without_home("/srv/a.mp3", home), "/srv/a.mp3");
        }
    }

    #[test]
    fn a_library_line_from_stderr_is_kept_and_redacted() {
        let line = logged(|| {
            from_stderr("Could not open resource https://cdn.example/a.flac?token=s3cret".into())
        });

        assert!(
            line.contains("Could not open resource https://cdn.example/a.flac?"),
            "{line}"
        );
        assert!(!line.contains("s3cret"), "{line}");
    }

    #[test]
    fn a_line_with_nothing_to_hide_is_written_as_it_is() {
        let line = logged(|| tracing::info!("queue: 12 tracks"));

        assert!(line.contains("queue: 12 tracks"), "{line}");
    }
}
