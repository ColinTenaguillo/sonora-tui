//! A desktop notification when the track changes, with its cover where the
//! system takes one.
//!
//! The system wants the picture as a file, so the cover is fetched again
//! here and written to the user's runtime folder, or the temporary one
//! where there is none: the covers the shell draws are decoded for the
//! terminal and kept in memory only. One file, written over
//! at each track, and one notification, replaced where the system allows it,
//! so skipping through an album does not leave a pile of either.

use std::path::{Path, PathBuf};

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

/// How long a cover may take to come: one task shows every notification, and
/// the client has no limit of its own.
pub(crate) const COVER_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The track that just started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Where its cover is: an address, or `file://` and a path.
    pub cover: Option<String>,
}

impl Notice {
    /// The line under the title: who, and on what. A single is an album
    /// named like its track: saying it twice wraps the line, and on macOS
    /// the taller banner leaves the cover off centre.
    fn body(&self) -> String {
        [self.artist.as_str(), self.album.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty() && !part.eq_ignore_ascii_case(&self.title))
            .collect::<Vec<_>>()
            .join(" \u{2014} ")
    }
}

/// Starts the task that shows what it is sent. Dropping the sender ends it.
pub fn spawn() -> UnboundedSender<Notice> {
    let (sender, mut receiver) = unbounded_channel::<Notice>();
    tokio::spawn(async move {
        let http = crate::config::http();
        // Named once: naming it looks on disk for an older app's folders.
        let runtime = crate::config::paths::runtime_dir();
        while let Some(notice) = receiver.recv().await {
            let (http, runtime) = (&http, runtime.as_deref());
            let picture = |cover: Option<String>| async move {
                let cover = cover.filter(|_| takes_pictures())?;
                picture_of(http, runtime, &cover).await
            };
            let (notice, picture) = latest(notice, &mut receiver, picture).await;
            // The system's call blocks, on a bus or on the window server.
            let shown = tokio::task::spawn_blocking(move || show(&notice, picture.as_deref()));
            if let Ok(Err(error)) = shown.await {
                tracing::info!("notification not shown: {error}");
            }
        }
    });
    sender
}

/// The last of `notice` and those sent after it, with its cover. Only the
/// latest matters: a burst of skips is one notification, and a track
/// skipped while its cover was on its way has gone.
async fn latest<P: std::future::Future<Output = Option<PathBuf>>>(
    mut notice: Notice,
    receiver: &mut UnboundedReceiver<Notice>,
    picture: impl Fn(Option<String>) -> P,
) -> (Notice, Option<PathBuf>) {
    loop {
        while let Ok(newer) = receiver.try_recv() {
            notice = newer;
        }
        let picture = picture(notice.cover.clone()).await;
        if receiver.is_empty() {
            return (notice, picture);
        }
    }
}

/// The cover as a file the system can read, or nothing when it cannot be
/// had: the notification is then shown without it.
async fn picture_of(
    http: &reqwest::Client,
    runtime: Option<&Path>,
    cover: &str,
) -> Option<PathBuf> {
    if let Some(path) = cover.strip_prefix("file://") {
        return Some(PathBuf::from(path));
    }
    let bytes = crate::config::picture(http, cover, COVER_WAIT).await?;
    write_first(picture_paths(runtime, "cover", &bytes), &bytes).await
}

/// Writes the picture at the first of `paths` that takes it, for its owner
/// alone to read, making its folder: a runtime folder another user's session
/// left in the environment refuses, and the temporary one is there to fall
/// back on. A folder that cannot be made fails the write that follows, which
/// says why.
pub(crate) async fn write_first(paths: Vec<PathBuf>, bytes: &[u8]) -> Option<PathBuf> {
    for path in paths {
        if let Some(folder) = path.parent() {
            let _ = tokio::fs::create_dir_all(folder).await;
        }
        match crate::config::write_owner_only(&path, bytes) {
            Ok(()) => return Some(path),
            Err(error) => tracing::debug!("cover not written to {}: {error}", path.display()),
        }
    }
    None
}

/// Where the picture may go, in the order tried: the user's own runtime
/// folder where the system keeps one (`$XDG_RUNTIME_DIR` on Linux), then the
/// temporary directory. In that one, a folder of the app's on macOS and
/// Windows, where it is the user's own; a file of its own elsewhere, as
/// before, since /tmp is shared by every user and a folder made in it
/// belongs to whoever made it first, beyond the reach of the guards most
/// Linux systems give /tmp's own files. Called `name`, and for this process,
/// so two of them do not write over each other, with the extension its bytes
/// call for, which Windows reads the format from; nothing for bytes that are
/// no picture.
pub(crate) fn picture_paths(runtime: Option<&Path>, name: &str, bytes: &[u8]) -> Vec<PathBuf> {
    let Some(extension) = image::guess_format(bytes)
        .ok()
        .and_then(|format| format.extensions_str().first())
    else {
        return Vec::new();
    };
    let name = format!("{name}-{}.{extension}", std::process::id());
    let app = env!("CARGO_PKG_NAME");
    let temp = std::env::temp_dir();
    let fallback = match cfg!(any(target_os = "macos", windows)) {
        true => temp.join(app).join(&name),
        false => temp.join(format!("{app}-{name}")),
    };
    let first = runtime.map(|folder| folder.join(&name));
    first.into_iter().chain([fallback]).collect()
}

/// Set once `terminal-notifier` was looked for and is not installed: the
/// cover is then not fetched on macOS, where nothing else can show it.
static NO_NOTIFIER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the notification can carry a picture here.
fn takes_pictures() -> bool {
    !cfg!(target_os = "macos") || !NO_NOTIFIER.load(std::sync::atomic::Ordering::Relaxed)
}

/// macOS accepts a notification from a program that is not an application
/// bundle and then shows nothing: the call notify-rust makes there returned
/// success on macOS 27 and no banner came. So it goes through one of two
/// programs that are: `terminal-notifier` when it is installed, which takes
/// the cover and replaces its last notification, and AppleScript otherwise,
/// shown under Script Editor's name with no picture.
#[cfg(target_os = "macos")]
fn show(notice: &Notice, picture: Option<&Path>) -> Result<(), String> {
    match through_terminal_notifier(notice, picture) {
        Ok(()) => Ok(()),
        Err(why) => {
            tracing::debug!("terminal-notifier: {why}; AppleScript instead");
            through_applescript(notice)
        }
    }
}

#[cfg(target_os = "macos")]
fn through_terminal_notifier(notice: &Notice, picture: Option<&Path>) -> Result<(), String> {
    let mut command = std::process::Command::new("terminal-notifier");
    command
        .args(["-title", &for_terminal_notifier(&notice.title)])
        .args(["-message", &for_terminal_notifier(&notice.body())])
        // One group, so each notification takes the place of the last.
        .args(["-group", "sonora-tui"]);
    if let Some(path) = picture {
        command.arg("-contentImage").arg(path);
    }
    // It answers on stderr when the system refuses it; the terminal is the
    // app's, so nothing of it may be written there.
    let output = command.output().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            NO_NOTIFIER.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        error.to_string()
    })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

/// A text as `terminal-notifier` takes it: it refuses one that opens with a
/// bracket, a quote or a dash ("Could not read the -message value") unless
/// a backslash is first, which it takes off again.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn for_terminal_notifier(text: &str) -> String {
    match text.chars().next() {
        Some('-' | '[' | '(' | '{' | '<' | '"' | '\'') => format!("\\{text}"),
        _ => text.to_owned(),
    }
}

/// The body as the desktop takes it, by what it says it reads. One that
/// reads markup, or that does not say, would take a `<` or a `&` in a name
/// for its own: a name is shown as it is, and cannot carry a link.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn for_desktop(body: &str, reads: Option<&[String]>) -> String {
    match reads.is_none_or(|reads| reads.iter().any(|what| what == "body-markup")) {
        true => body
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;"),
        false => body.to_owned(),
    }
}

#[cfg(target_os = "macos")]
fn through_applescript(notice: &Notice) -> Result<(), String> {
    let output = applescript(notice)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "osascript: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(target_os = "macos")]
fn applescript(notice: &Notice) -> std::process::Command {
    // The texts are arguments rather than spliced into the script, so a
    // title with a quote in it is still a title. After `--`, or osascript
    // takes one that opens with a dash for an option of its own, and runs
    // the rest of a title in `-e` as a line of the script.
    let mut command = std::process::Command::new("osascript");
    command.args([
        "-e",
        "on run argv",
        "-e",
        "display notification (item 2 of argv) with title (item 1 of argv)",
        "-e",
        "end run",
        "--",
        &notice.title,
        &notice.body(),
    ]);
    command
}

#[cfg(not(target_os = "macos"))]
fn show(notice: &Notice, picture: Option<&Path>) -> Result<(), String> {
    let mut notification = notify_rust::Notification::new();
    notification
        .appname("sonora-tui")
        .summary(&notice.title)
        .body(&notice.body());
    if let Some(path) = picture.and_then(Path::to_str) {
        notification.image_path(path);
    }
    replacing_the_last(&mut notification).map_err(|error| error.to_string())
}

/// On the desktops that speak the notification bus, each one takes the
/// place of the one before, by the id the server gave it; and it is marked
/// transient, so the history keeps none of them.
#[cfg(all(unix, not(target_os = "macos")))]
fn replacing_the_last(
    notification: &mut notify_rust::Notification,
) -> notify_rust::error::Result<()> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static LAST: AtomicU32 = AtomicU32::new(0);

    let reads = notify_rust::get_capabilities().ok();
    notification.body = for_desktop(&notification.body, reads.as_deref());
    notification.hint(notify_rust::Hint::Transient(true));
    match LAST.load(Ordering::Relaxed) {
        0 => {}
        last => {
            notification.id(last);
        }
    }
    let handle = notification.show()?;
    LAST.store(handle.id(), Ordering::Relaxed);
    Ok(())
}

/// Windows stacks its own, and hands back no id to replace.
#[cfg(windows)]
fn replacing_the_last(
    notification: &mut notify_rust::Notification,
) -> notify_rust::error::Result<()> {
    notification.show().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(artist: &str, album: &str) -> Notice {
        Notice {
            title: "Song".into(),
            artist: artist.into(),
            album: album.into(),
            cover: None,
        }
    }

    #[test]
    fn the_body_names_the_artist_and_the_album_and_leaves_out_what_is_empty() {
        assert_eq!(notice("Someone", "Album").body(), "Someone \u{2014} Album");
        assert_eq!(notice("Someone", "").body(), "Someone");
        assert_eq!(notice("Someone", "SONG").body(), "Someone", "a single");
        assert_eq!(notice("", "").body(), "");
    }

    #[test]
    fn the_picture_is_named_for_the_format_its_bytes_are_in() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let jpeg = [0xff, 0xd8, 0xff, 0xe0];
        let named = |bytes: &[u8]| {
            let paths = picture_paths(None, "cover", bytes);
            paths.first().and_then(|path| {
                path.extension()
                    .map(|extension| extension.to_string_lossy().into_owned())
            })
        };
        assert_eq!(named(&png).as_deref(), Some("png"));
        assert_eq!(named(&jpeg).as_deref(), Some("jpg"));
        assert_eq!(named(b"<html>not a picture"), None);
    }

    #[test]
    fn the_picture_goes_in_the_users_own_runtime_folder_first_and_the_temporary_one_after() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let runtime = Path::new("/run/user/1000/sonora-tui");
        let name = format!("cover-{}.png", std::process::id());
        let temp = std::env::temp_dir();
        let fallback = match cfg!(any(target_os = "macos", windows)) {
            // The user's own temporary folder: a folder of the app's in it.
            true => temp.join("sonora-tui").join(&name),
            // A /tmp every user shares: a file of its own, as /tmp guards.
            false => temp.join(format!("sonora-tui-{name}")),
        };
        assert_eq!(
            picture_paths(Some(runtime), "cover", &png),
            [runtime.join(&name), fallback.clone()]
        );
        assert_eq!(picture_paths(None, "cover", &png), [fallback]);
    }

    #[tokio::test]
    async fn a_picture_that_cannot_be_written_in_one_place_is_written_in_the_next() {
        // In the temporary folder: on Windows the tests have no home of
        // their own, and the user's is not theirs to write in.
        let scratch =
            std::env::temp_dir().join(format!("sonora-tui-notify-test-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).expect("a scratch folder");
        // A file where the first folder would be: nothing can be made in it.
        let blocked = scratch.join("blocked");
        std::fs::write(&blocked, b"").expect("a file in the way");
        let next = scratch.join("covers").join("cover.png");
        let paths = vec![blocked.join("cover.png"), next.clone()];
        assert_eq!(write_first(paths, b"picture").await, Some(next.clone()));
        assert_eq!(std::fs::read(&next).ok().as_deref(), Some(&b"picture"[..]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&next).expect("there").permissions();
            assert_eq!(mode.mode() & 0o777, 0o600, "for its owner alone");
        }
        assert_eq!(write_first(vec![blocked.join("x.png")], b"p").await, None);
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn a_text_terminal_notifier_would_refuse_is_escaped_and_the_rest_left_alone() {
        assert_eq!(for_terminal_notifier("[Live] Song"), "\\[Live] Song");
        assert_eq!(for_terminal_notifier("-1"), "\\-1");
        assert_eq!(
            for_terminal_notifier("(What's the Story)"),
            "\\(What's the Story)"
        );
        assert_eq!(for_terminal_notifier("\"Heroes\""), "\\\"Heroes\"");
        assert_eq!(for_terminal_notifier("Song [Live]"), "Song [Live]");
        assert_eq!(for_terminal_notifier(""), "");
    }

    #[test]
    fn a_name_with_markup_in_it_is_escaped_for_a_desktop_that_reads_markup() {
        let name = "<a href=\"x\">Simon & Garfunkel</a>";
        let escaped = "&lt;a href=\"x\"&gt;Simon &amp; Garfunkel&lt;/a&gt;";
        let reads = |what: &str| vec!["actions".to_owned(), what.to_owned()];
        assert_eq!(for_desktop(name, Some(&reads("body-markup"))), escaped);
        assert_eq!(for_desktop(name, Some(&reads("body"))), name);
        assert_eq!(for_desktop(name, None), escaped, "it did not say");
        assert_eq!(for_desktop("&lt;", None), "&amp;lt;");
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_whose_server_never_answers_is_given_up_on() {
        // Takes the request and never answers it.
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = server.local_addr().expect("its address").port();
        let cover = format!("http://127.0.0.1:{port}/cover.jpg");
        let http = crate::config::http();
        let given_up = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            picture_of(&http, None, &cover),
        );
        assert_eq!(given_up.await, Ok(None));
    }

    #[tokio::test]
    async fn a_cover_past_the_limit_is_left_out_of_the_notification() {
        use crate::config::tests::{scan, TOO_LARGE};
        let folder =
            std::env::temp_dir().join(format!("sonora-tui-notify-scan-{}", std::process::id()));
        let http = crate::config::http();
        let mut written = Vec::new();
        for side in [8, TOO_LARGE] {
            let picture = picture_of(&http, Some(&folder), &scan(side)).await;
            written.push(picture.is_some());
        }
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(written, [true, false]);
    }

    #[tokio::test]
    async fn a_track_skipped_while_its_cover_was_on_its_way_is_not_announced() {
        let (sender, mut receiver) = unbounded_channel();
        let covered = |cover: &str| Notice {
            cover: Some(cover.into()),
            ..notice("Someone", "Album")
        };
        // The next track starts while the cover of the first one comes.
        let picture = |cover: Option<String>| {
            if cover.as_deref() == Some("skipped") {
                let _ = sender.send(covered("playing"));
            }
            std::future::ready(cover.map(PathBuf::from))
        };
        let shown = latest(covered("skipped"), &mut receiver, picture).await;
        assert_eq!(shown, (covered("playing"), Some("playing".into())));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_title_that_opens_with_a_dash_is_not_an_option_of_osascript() {
        let notice = Notice {
            title: "-eproperty x : 1".into(),
            ..notice("Someone", "Album")
        };
        let command = applescript(&notice);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(
            args[args.len() - 4..],
            [
                "end run",
                "--",
                "-eproperty x : 1",
                "Someone \u{2014} Album"
            ]
        );
    }

    #[tokio::test]
    async fn a_cover_already_on_disk_is_handed_over_where_it_is() {
        let http = crate::config::http();
        assert_eq!(
            picture_of(&http, None, "file:///music/album/cover.jpg").await,
            Some(PathBuf::from("/music/album/cover.jpg"))
        );
    }
}
