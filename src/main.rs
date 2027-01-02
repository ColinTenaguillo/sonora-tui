/// On macOS the media keys are only delivered to a process running a Core
/// Foundation run loop on its main thread, so the app runs on a second
/// thread and this one pumps that loop. Everywhere else the app owns the
/// main thread as usual.
#[cfg(target_os = "macos")]
fn main() {
    if version_asked() {
        return;
    }
    probe_webview();
    if host_cdm() {
        return;
    }
    if let Err(e) = use_proxy() {
        eprintln!("{e}");
        std::process::exit(1);
    }
    let code = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let exit = code.clone();
    sonora_tui::shell::mediakeys_macos::run_with_main_loop(move || {
        if let Err(e) = app() {
            // Not `eprintln`, which panics: the terminal closed is one of
            // the ways the app ends.
            use std::io::Write as _;
            let _ = writeln!(std::io::stderr(), "{e}");
            exit.store(1, std::sync::atomic::Ordering::Release);
        }
    });
    std::process::exit(code.load(std::sync::atomic::Ordering::Acquire));
}

#[cfg(not(target_os = "macos"))]
fn main() -> anyhow::Result<()> {
    if version_asked() {
        return Ok(());
    }
    probe_webview();
    if host_cdm() {
        return Ok(());
    }
    use_proxy()?;
    app()
}

/// Answers `--version` and `-V`, before anything that needs a terminal or
/// touches a file. True when that was all this process was started for.
fn version_asked() -> bool {
    let asked = std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version" || arg == "-V");
    if asked {
        println!("{}", sonora_tui::release::NAME_AND_VERSION);
    }
    asked
}

/// Names the config's proxy in the environment, where reqwest looks for one
/// each time a client is built: see `config::NetworkConfig`. Called while
/// this is still the only thread, since the environment is not safe to
/// change under another that reads it.
///
/// A proxy that cannot be used stops the start: carrying on would send the
/// requests directly. A config that cannot be read is left for the app to
/// report when it reads it in turn, with the log up to keep the reason.
fn use_proxy() -> anyhow::Result<()> {
    use sonora_tui::config::{paths, Config};
    let Ok(config) = Config::load() else {
        return Ok(());
    };
    config.network.name_in_environment().map_err(|error| {
        let file = paths::config_file().unwrap_or_default();
        anyhow::anyhow!("proxy, under [network] in {}: {error}", file.display())
    })
}

/// The webkit2gtk check: this executable started again by `webview` on
/// Linux, to learn whether the library loads without risking the app.
/// Exits with its answer; returns at once on any other launch.
fn probe_webview() {
    if let Some(code) = webview::probed() {
        std::process::exit(code);
    }
}

/// The Widevine host: this executable started again by the app, with the
/// module to load after `--widevine-host`. It serves the CDM until the app
/// closes its stdin, and must not touch the terminal, the log or a runtime.
/// True when this process was one, and is done.
fn host_cdm() -> bool {
    let Some(module) = music::drm::hosted() else {
        return false;
    };
    if let Err(error) = music::drm::host(&module) {
        eprintln!("widevine: the cdm host failed: {error:#}");
        std::process::exit(1);
    }
    true
}

fn app() -> anyhow::Result<()> {
    // Before any client is built: reqwest leaves the choice to this, in
    // sonora's crates as in this one, and panics if nothing chose.
    sonora_tui::config::install_tls_provider();
    // File logging: a TUI cannot be debugged with println!.
    if let Some(dir) = sonora_tui::config::paths::cache_dir() {
        std::fs::create_dir_all(&dir)?;
        let appender = tracing_appender::rolling::never(&dir, sonora_tui::config::log::FILE);
        use tracing_subscriber::util::SubscriberInitExt;
        sonora_tui::config::log::to(appender).init();
    }

    // A service signed in to through a window has to name that window's
    // browser in its own requests, or its anti-bot check sees two. Only
    // Windows' has a name to give.
    if let Some(browser) = webview::agent() {
        agent::browse(browser);
    }

    // After the log is up, so what they do is written down, and the log's
    // own file is there to be closed.
    sonora_tui::config::make_owner_only();
    sonora_tui::catalogue::carry_tidal_sign_in_over();

    let runtime = tokio::runtime::Runtime::new()?;

    // Probe for an image protocol BEFORE the terminal is switched to the
    // alternate screen: the query writes an escape to stdout and reads the
    // reply from stdin, which the alternate screen would swallow. Most
    // terminals answer nothing, and covers fall back to blocks.
    //
    // Raw mode comes first, though. crossterm keeps the mode it finds the
    // first time and puts it back on quit, and ratatui-image leaves its own
    // behind (no echo, no line editing) when nothing answers the query: the
    // shell would get that one back. A failure here is try_init's to report.
    let _ = crossterm::terminal::enable_raw_mode();
    let picker = sonora_tui::shell::artwork::Artwork::probe();

    // screen::init goes through ratatui's try_init() rather than init(): the
    // latter panics when there is no terminal, which is what happens if this
    // is piped or run from a script. A Rust backtrace is a poor way to say
    // "I need a terminal".
    let mut terminal = match sonora_tui::shell::screen::init() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("sonora-tui needs an interactive terminal, and could not open one.");
            eprintln!("Run it directly in a terminal rather than through a pipe or a script.");
            eprintln!();
            eprintln!("The underlying error was: {e}");
            std::process::exit(1);
        }
    };
    // After try_init, so its failure message above still reaches the
    // terminal. From here stderr goes to the log: see `divert_stderr`.
    let diverted = divert_stderr();

    // try_init() has installed a panic hook that restores the terminal. Chain
    // an exit onto it: a panic on a detached task does not stop the process
    // (tokio swallows it at the task boundary), but the hook is process-global,
    // so it would restore the terminal while the render loop kept drawing —
    // dropping the user out of the TUI and garbling their shell for the rest
    // of the session. Exiting after the restore is the honest outcome.
    let restore_then_exit = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Log before restoring. The restore repaints the screen, so a panic
        // message printed to the terminal is wiped a moment later and the
        // user sees the app simply vanish — with nothing in the log either,
        // which makes a crash indistinguishable from a clean exit.
        tracing::error!("panic: {info}");
        // Ahead of the restore, for nothing to come between it and the exit.
        sonora_tui::shell::let_output_go();
        // The hook prints the message after the restore, to stderr.
        if let Some(diverted) = diverted {
            diverted.restore();
        }
        sonora_tui::shell::screen::release_mouse();
        restore_then_exit(info);
        std::process::exit(1);
    }));

    let result = runtime.block_on(sonora_tui::shell::run(&mut terminal, picker));
    // A folder still being scanned is left at the next file, and read from
    // its start again another time: the shell's prompt would wait for all of
    // them otherwise.
    music::progress::cancel();
    sonora_tui::shell::screen::restore();
    // While stderr goes to the log: it prints there as it is let go of if
    // its terminal was closed, and panics where that is where stderr goes.
    drop(terminal);
    // Shut down first: what the libraries print on the way out still goes
    // to the log, not under the shell prompt.
    sonora_tui::shell::close_runtime(runtime, sonora_tui::shell::LAST_WAIT);
    if let Some(diverted) = diverted {
        diverted.restore();
    }

    // Once the runtime is closed, on every system: the new version takes
    // this process's place, and would cut short a write to the user's files.
    if result? == sonora_tui::shell::Exit::Update {
        sonora_tui::release::update_and_restart()?;
    }
    Ok(())
}

/// Sends what libraries print to stderr into the log while the TUI is up:
/// see `config::log::divert_stderr`.
fn divert_stderr() -> Option<sonora_tui::config::log::Diverted> {
    use sonora_tui::config::log;
    log::divert_stderr(log::from_stderr)
        .inspect_err(|error| tracing::warn!("stderr stays on the terminal: {error}"))
        .ok()
}
