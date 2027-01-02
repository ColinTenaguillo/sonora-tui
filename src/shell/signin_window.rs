//! The service's own sign-in page, in a native window: the cookie sign-ins
//! (Apple Music, Deezer, SoundCloud, YouTube Music) without the devtools.
//! And the anti-bot check a service's api may run into, DataDome's captcha
//! on SoundCloud, which only the listener can pass, in the same window.
//!
//! sonora's `webview` opens a `WKWebView` over a throwaway data store, and
//! hands back the `Cookie` header once the service's proof cookies are in
//! and the page it lands on is reached, or ten seconds after the proof.
//! No browser profile holds that session, so nothing rotates the cookies
//! behind the app's back the way a shared browser session does.
//!
//! AppKit only works on the main thread, and on macOS that thread pumps the
//! run loop for the media keys while the app runs on another (see
//! `mediakeys_macos`). So the app asks for a window with [`open`], and the
//! main thread's [`Host`] opens it, pumps its events and polls it.
//! On Linux `webview` runs GTK on a thread of its own, so a plain thread
//! opens the window and polls it; without webkit2gtk it fails to open, and
//! the pasted header stays the way in. On Windows WebView2 runs on the
//! thread that opens the window, and answers by messages sent to it: that
//! thread is set up for it, and delivers them between two polls.

/// How a sign-in window ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The `Cookie` header for the service's domain, with its proof in it.
    Cookies(String),
    /// The window was closed before the sign-in went through.
    Closed,
    /// No window could be opened.
    Failed(String),
}

/// What `webview` is asked to open for `sign_in`.
fn target(sign_in: &music::WebSignIn, service: &str) -> webview::Target {
    webview::Target {
        url: sign_in.url.to_owned(),
        landing: sign_in.landing.to_owned(),
        domain: sign_in.domain.to_owned(),
        proof: sign_in.proof.iter().map(|p| (*p).to_owned()).collect(),
        title: format!("Sign in to {service}"),
        agent: sign_in.agent.map(str::to_owned),
        script: None,
        style: sign_in.style.map(str::to_owned),
        shown: true,
        sign_in: true,
    }
}

/// How a poll leaves the window: still signing in, closed, or done.
fn settled(poll: webview::Poll) -> Option<Outcome> {
    match poll {
        webview::Poll::Pending => None,
        webview::Poll::Closed => Some(Outcome::Closed),
        webview::Poll::Cookies(header) => Some(Outcome::Cookies(header)),
    }
}

/// What `webview` is asked to open for a check a service's api ran into,
/// as Sonora titles it.
fn check_target(challenge: music::challenge::Challenge) -> webview::Target {
    webview::Target {
        url: challenge.url,
        landing: challenge.landing,
        domain: challenge.domain,
        proof: vec![challenge.proof],
        title: format!("Show {} you are not a robot", challenge.provider),
        agent: challenge.agent,
        script: challenge.script,
        style: None,
        shown: true,
        sign_in: false,
    }
}

/// How often a check's window is looked at for the service having stopped
/// waiting on it.
const LOOK: std::time::Duration = std::time::Duration::from_millis(300);

/// Puts each check a service files in front of the listener, one at a
/// time, for as long as the app runs.
pub fn serve_checks() {
    serve(window);
}

/// Until sonora is told so, it fails a check at once, as a run with no
/// window to show it in must.
fn serve(
    open: impl Fn(webview::Target) -> Option<tokio::sync::oneshot::Receiver<Outcome>> + Send + 'static,
) {
    music::challenge::serve();
    tokio::spawn(checks(open));
}

/// Hands each check filed what its window, opened by `open`, ends with.
async fn checks(open: impl Fn(webview::Target) -> Option<tokio::sync::oneshot::Receiver<Outcome>>) {
    loop {
        music::challenge::asked().await;
        let Some((challenge, answer)) = music::challenge::wanted() else {
            continue;
        };
        // Given up already, it would only flash a window open and shut.
        let cookies = match answer.abandoned() {
            true => None,
            false => match open(check_target(challenge)) {
                Some(window) => answered(window, &answer).await,
                None => None,
            },
        };
        answer.give(cookies);
    }
}

/// The cookies the window ends with, or none: closed, failed to open, or
/// given up by the service, which drops `window` and so closes it.
async fn answered(
    mut window: tokio::sync::oneshot::Receiver<Outcome>,
    answer: &music::challenge::Answer,
) -> Option<String> {
    loop {
        tokio::select! {
            outcome = &mut window => return match outcome {
                Ok(Outcome::Cookies(header)) => Some(header),
                // The service only says its check went unanswered.
                Ok(Outcome::Failed(why)) => {
                    tracing::warn!("no window to show the check in: {why}");
                    None
                }
                _ => None,
            },
            () = tokio::time::sleep(LOOK) => {
                if answer.abandoned() {
                    return None;
                }
            }
        }
    }
}

/// Ask for a window on `sign_in`. `None` where there is none to open, as
/// in a test.
pub fn open(
    sign_in: &music::WebSignIn,
    service: &str,
) -> Option<tokio::sync::oneshot::Receiver<Outcome>> {
    window(target(sign_in, service))
}

/// Ask the main thread for a window on `target`. `None` where there is no
/// main-thread host to open one, as in a test.
#[cfg(target_os = "macos")]
fn window(target: webview::Target) -> Option<tokio::sync::oneshot::Receiver<Outcome>> {
    let (reply, outcome) = tokio::sync::oneshot::channel();
    mac::REQUESTS
        .get()?
        .send(mac::Request { target, reply })
        .ok()?;
    // The main thread may be asleep in the run loop for up to a second.
    apple_cf::cf::CFRunLoop::main().stop();
    Some(outcome)
}

/// Open a window on `target`, driven by a thread of its own.
#[cfg(not(target_os = "macos"))]
fn window(target: webview::Target) -> Option<tokio::sync::oneshot::Receiver<Outcome>> {
    let (reply, outcome) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("sign-in window".into())
        .spawn(move || {
            #[cfg(windows)]
            win::apartment(|| {
                drive(target, reply);
                // A page closes by messages too: its window at once, and a
                // browser that was still starting when it has started.
                win::pump(std::time::Duration::from_secs(10));
            });
            #[cfg(not(windows))]
            drive(target, reply);
        })
        .ok()?;
    Some(outcome)
}

/// Opens the window and polls it until it settles, or until the sign-in is
/// cancelled in the app: dropping the page closes it.
#[cfg(not(target_os = "macos"))]
fn drive(target: webview::Target, reply: tokio::sync::oneshot::Sender<Outcome>) {
    let mut page = match webview::Page::open(target) {
        Ok(page) => page,
        Err(error) => {
            let _ = reply.send(Outcome::Failed(format!("{error:#}")));
            return;
        }
    };
    while !reply.is_closed() {
        if let Some(outcome) = settled(page.poll()) {
            let _ = reply.send(outcome);
            return;
        }
        let wait = std::time::Duration::from_millis(100);
        #[cfg(windows)]
        win::pump(wait);
        #[cfg(not(windows))]
        std::thread::sleep(wait);
    }
}

/// What WebView2 and the media controls ask of the thread their window is on.
#[cfg(windows)]
pub(super) mod win {
    use std::time::{Duration, Instant};

    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG,
        PM_REMOVE, QS_ALLINPUT,
    };

    /// Runs `drive` with this thread a single-threaded apartment, the only
    /// kind WebView2 opens on. Where it cannot be made one, the page does
    /// not open and says why.
    pub(in crate::shell) fn apartment(drive: impl FnOnce()) {
        let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        drive();
        if entered.is_ok() {
            unsafe { CoUninitialize() };
        }
    }

    /// Delivers what this thread's windows are sent for the whole of `wait`,
    /// as it comes: the page's setup and its cookies, the clicks, the keys
    /// and the close button.
    pub(in crate::shell) fn pump(wait: Duration) {
        let until = Instant::now() + wait;
        loop {
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            // Rounded up: the last millisecond is waited for, not spun.
            let left = left.as_millis() as u32 + 1;
            unsafe { MsgWaitForMultipleObjects(None, false, left, QS_ALLINPUT) };
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::Host;

#[cfg(target_os = "macos")]
mod popups;

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::mpsc;
    use std::sync::OnceLock;
    use std::time::Duration;

    use objc2::rc::Retained;
    use objc2::runtime::Sel;
    use objc2::{sel, MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSEventMask, NSMenu, NSMenuItem,
    };
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSString};

    use super::{settled, Outcome};

    pub(super) struct Request {
        pub target: webview::Target,
        pub reply: tokio::sync::oneshot::Sender<Outcome>,
    }

    /// Where the app's requests go. Set once, by the main thread's host.
    pub(super) static REQUESTS: OnceLock<mpsc::Sender<Request>> = OnceLock::new();

    /// The window up, who waits on it, and the delegate opening its popups.
    struct Open {
        page: webview::Page,
        reply: tokio::sync::oneshot::Sender<Outcome>,
        popups: Option<Retained<super::popups::Popups>>,
    }

    /// The main thread's side: the window up, if any, and who waits on it.
    pub struct Host {
        requests: mpsc::Receiver<Request>,
        open: Option<Open>,
        mtm: MainThreadMarker,
    }

    impl Host {
        /// Start taking requests. `None` off the main thread, or when a
        /// host is already installed.
        pub fn install() -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let (tx, requests) = mpsc::channel();
            REQUESTS.set(tx).ok()?;
            Some(Self {
                requests,
                open: None,
                mtm,
            })
        }

        /// Whether a window is up, and so wants its events pumped.
        pub fn busy(&self) -> bool {
            self.open.is_some()
        }

        /// Deliver the window's clicks and keys for up to `wait`. The run
        /// loop turns inside, so the media keys keep working meanwhile.
        pub fn pump(&self, wait: Duration) {
            let app = app(self.mtm);
            let until = NSDate::dateWithTimeIntervalSinceNow(wait.as_secs_f64());
            while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&until),
                unsafe { NSDefaultRunLoopMode },
                true,
            ) {
                app.sendEvent(&event);
            }
        }

        /// One turn of the main loop: the window's events while one is
        /// up, `idle` otherwise, then what was asked for and where the
        /// window is.
        pub fn turn(&mut self, idle: impl FnOnce()) {
            match self.busy() {
                true => self.pump(Duration::from_millis(100)),
                false => idle(),
            }
            self.take_request();
            if let Some(outcome) = self.check() {
                self.finish(outcome);
            }
        }

        fn take_request(&mut self) {
            if self.open.is_some() {
                return;
            }
            if let Ok(request) = self.requests.try_recv() {
                self.start(request);
            }
        }

        /// How the window up has ended, if it has. A sign-in cancelled in
        /// the app ends it too.
        fn check(&mut self) -> Option<Outcome> {
            let open = self.open.as_mut()?;
            match open.reply.is_closed() {
                true => Some(Outcome::Closed),
                false => settled(open.page.poll()),
            }
        }

        /// Hands the outcome over, closes the window, and gives the
        /// keyboard back to the terminal the user came from.
        fn finish(&mut self, outcome: Outcome) {
            if let Some(open) = self.open.take() {
                if let Some(popups) = &open.popups {
                    popups.close(None);
                }
                let _ = open.reply.send(outcome);
            }
            app(self.mtm).hide(None);
        }

        fn start(&mut self, request: Request) {
            // Waited behind another window, and given up meanwhile.
            if request.reply.is_closed() {
                return;
            }
            // A terminal process is no app to AppKit until it says so; an
            // accessory one has no Dock icon, and still takes the keyboard.
            let app = app(self.mtm);
            app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            if app.mainMenu().is_none() {
                app.setMainMenu(Some(&menu(self.mtm)));
            }
            let title = request.target.title.clone();
            match webview::Page::open(request.target) {
                Ok(page) => {
                    #[allow(deprecated)]
                    app.activateIgnoringOtherApps(true);
                    self.open = Some(Open {
                        page,
                        reply: request.reply,
                        popups: super::popups::Popups::attach(self.mtm, &title),
                    });
                }
                Err(error) => {
                    let _ = request.reply.send(Outcome::Failed(format!("{error:#}")));
                }
            }
        }
    }

    /// The menu bar AppKit reads key equivalents from. Without one, ⌘V
    /// pastes nothing into the page -- a password manager's paste included
    /// -- and ⌘W does not close the window.
    fn menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
        let item = |title: &str, action: Sel, key: &str| unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        let submenu = |title: &str, items: &[Retained<NSMenuItem>]| {
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
            for item in items {
                menu.addItem(item);
            }
            let holder = NSMenuItem::new(mtm);
            holder.setSubmenu(Some(&menu));
            holder
        };
        let bar = NSMenu::new(mtm);
        // The first menu is the application's, named by the system.
        bar.addItem(&submenu(
            "sonora-tui",
            &[item("Close Window", sel!(performClose:), "w")],
        ));
        bar.addItem(&submenu(
            "Edit",
            &[
                item("Cut", sel!(cut:), "x"),
                item("Copy", sel!(copy:), "c"),
                item("Paste", sel!(paste:), "v"),
                item("Select All", sel!(selectAll:), "a"),
            ],
        ));
        bar
    }

    fn app(mtm: MainThreadMarker) -> Retained<NSApplication> {
        NSApplication::sharedApplication(mtm)
    }
}

#[cfg(test)]
mod tests {
    use super::{check_target, serve, settled, target, Outcome};

    #[test]
    fn the_window_opens_on_the_services_page_and_waits_for_its_proof() {
        let sign_in = music::WebSignIn {
            url: "https://www.deezer.com/login",
            landing: "www.deezer.com",
            domain: "deezer.com",
            proof: &["arl"],
            agent: None,
            style: Some("form { width: 100% }"),
        };
        let target = target(&sign_in, "Deezer");
        assert_eq!(target.url, "https://www.deezer.com/login");
        assert_eq!(target.landing, "www.deezer.com");
        assert_eq!(target.domain, "deezer.com");
        assert_eq!(target.proof, ["arl"]);
        assert_eq!(target.title, "Sign in to Deezer");
        assert_eq!(target.style.as_deref(), Some("form { width: 100% }"));
        assert!(
            target.shown && target.sign_in,
            "a sign-in window is put on the screen, and loaded again if its hand-off skips the proof"
        );
        assert_eq!(target.script, None, "a sign-in window is never scripted");
    }

    fn check() -> music::challenge::Challenge {
        music::challenge::Challenge {
            url: "https://geo.captcha-delivery.com/captcha/?initialCid=x".into(),
            landing: "geo.captcha-delivery.com".into(),
            domain: "captcha-delivery.com".into(),
            proof: "passed".into(),
            script: Some("window.android = {}".into()),
            agent: Some("Safari".into()),
            provider: "SoundCloud",
        }
    }

    #[test]
    fn a_check_opens_on_its_page_as_the_service_asks_and_is_never_a_sign_in() {
        let target = check_target(check());
        assert_eq!(
            target.url,
            "https://geo.captcha-delivery.com/captcha/?initialCid=x"
        );
        assert_eq!(target.landing, "geo.captcha-delivery.com");
        assert_eq!(target.domain, "captcha-delivery.com");
        assert_eq!(target.proof, ["passed"]);
        assert_eq!(target.title, "Show SoundCloud you are not a robot");
        assert_eq!(target.script.as_deref(), Some("window.android = {}"));
        assert_eq!(target.agent.as_deref(), Some("Safari"));
        assert_eq!(target.style, None);
        assert!(target.shown, "the listener has to see it to answer it");
        assert!(!target.sign_in, "its hand-off is a cookie, not a session");
    }

    /// One test for every way a check ends: they share the one process-wide
    /// place a service files its checks in. Served once, it stays served
    /// for the whole test binary, and nothing serves it after this test:
    /// no other test may reach `music::challenge::pass`, or it waits five
    /// minutes for a window.
    #[tokio::test]
    async fn a_check_hands_the_service_what_its_window_ends_with() {
        use std::sync::{Arc, Mutex};
        use tokio::sync::oneshot;

        /// What the checks write to the log.
        struct Log(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Log {
            fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().write(line)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let log: Arc<Mutex<Vec<u8>>> = Arc::default();
        let sink = log.clone();
        let logger = tracing_subscriber::fmt().with_writer(move || Log(sink.clone()));
        let _logging = tracing::subscriber::set_default(logger.finish());

        // What each window does, in turn: `None` is one that cannot be
        // asked for, a failure one the engine could not open.
        let windows: Arc<Mutex<Vec<Option<Outcome>>>> = Arc::default();
        let held: Arc<Mutex<Option<oneshot::Sender<Outcome>>>> = Arc::default();
        let titles: Arc<Mutex<Vec<String>>> = Arc::default();
        let open = {
            let (windows, held, titles) = (windows.clone(), held.clone(), titles.clone());
            move |target: webview::Target| {
                titles.lock().unwrap().push(target.title);
                let ends = windows.lock().unwrap().remove(0)?;
                let (tx, rx) = oneshot::channel();
                match ends {
                    // Left open, held here to see whether it gets closed.
                    Outcome::Failed(why) if why == "left open" => {
                        *held.lock().unwrap() = Some(tx);
                    }
                    ends => tx.send(ends).unwrap(),
                }
                Some(rx)
            }
        };
        serve(open);
        let pass = || {
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                music::challenge::pass(check()),
            )
        };

        windows.lock().unwrap().extend([
            Some(Outcome::Cookies("datadome=passed".into())),
            Some(Outcome::Closed),
            None,
            Some(Outcome::Failed("no webkit".into())),
        ]);
        assert_eq!(pass().await, Ok(Some("datadome=passed".into())));
        assert_eq!(pass().await, Ok(None), "closed unanswered");
        assert_eq!(pass().await, Ok(None), "no window to show it in");
        assert_eq!(pass().await, Ok(None), "the window failed");
        let logged = String::from_utf8(log.lock().unwrap().clone()).unwrap();
        assert!(logged.contains("no webkit"), "why it failed: {logged}");
        assert_eq!(
            *titles.lock().unwrap(),
            ["Show SoundCloud you are not a robot"; 4]
        );

        // The service gives up while the window is still up.
        windows
            .lock()
            .unwrap()
            .push(Some(Outcome::Failed("left open".into())));
        let gave_up = tokio::time::timeout(
            std::time::Duration::from_millis(50),
            music::challenge::pass(check()),
        );
        assert!(gave_up.await.is_err(), "still waiting on the listener");
        let closed = async {
            while !held.lock().unwrap().as_ref().is_some_and(|w| w.is_closed()) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(5), closed)
            .await
            .expect("the window is closed once the service stops waiting");
    }

    #[test]
    fn checks_are_served_before_the_kept_sign_in_is_resumed_and_never_behind_a_proxy() {
        // `run` needs a terminal to start, so this reads the source. A
        // check met before it is served fails, and the resume with it. A
        // Windows checkout ends its lines in "\r\n", which the pattern
        // does not.
        let source = include_str!("run.rs").replace("\r\n", "\n");
        let serve =
            source.find("if !app.behind_proxy() {\n        super::signin_window::serve_checks();");
        let resume = source.find("resume_session(&mut app, &config, &action_tx);");
        assert!(serve.expect("checks are served") < resume.expect("the sign-in is resumed"));
    }

    /// WebView2 calls back by messages to the window's thread, as Windows
    /// calls a timer's function.
    #[cfg(windows)]
    #[test]
    fn the_window_s_thread_is_called_back_while_it_waits_for_the_next_poll() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::SetTimer};
        static CALLED: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn call(_: HWND, _: u32, _: usize, _: u32) {
            CALLED.store(true, Ordering::Relaxed);
        }
        let (began, wait) = (Instant::now(), Duration::from_millis(100));
        unsafe { SetTimer(None, 0, 1, Some(call)) };
        super::win::pump(wait);
        assert!(CALLED.load(Ordering::Relaxed));
        // What a poll asks for comes back as a message too: a wait cut short
        // by it would poll again and again without a rest.
        assert!(began.elapsed() >= wait);
    }

    #[cfg(windows)]
    #[test]
    fn the_window_s_thread_is_one_webview2_takes_and_closes_the_window_when_asked() {
        use windows::core::w;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::System::Com::{
            CoGetApartmentType, APTTYPE_MAINSTA, APTTYPE_MTA, APTTYPE_STA,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, IsWindow, PostMessageW, WM_CLOSE,
        };
        let (mut kind, mut left) = (APTTYPE_MTA, true);
        super::win::apartment(|| unsafe {
            CoGetApartmentType(&mut kind, &mut Default::default()).expect("COM is set up");
            let (ex, class, style) = (Default::default(), w!("STATIC"), Default::default());
            let made = CreateWindowExW(ex, class, None, style, 0, 0, 0, 0, None, None, None, None);
            let window = made.expect("a window");
            // All `webview` does to close its own.
            PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).expect("asked to close");
            super::win::pump(std::time::Duration::ZERO);
            left = IsWindow(Some(window)).as_bool();
        });
        assert!([APTTYPE_STA, APTTYPE_MAINSTA].contains(&kind), "{kind:?}");
        assert!(!left);
    }

    #[test]
    fn a_window_settles_on_its_cookies_or_on_being_closed() {
        assert_eq!(settled(webview::Poll::Pending), None, "still signing in");
        assert_eq!(settled(webview::Poll::Closed), Some(Outcome::Closed));
        assert_eq!(
            settled(webview::Poll::Cookies("arl=q".into())),
            Some(Outcome::Cookies("arl=q".into()))
        );
    }
}
