//! sonora-tui — a terminal music player over sonora's services.
//!
//! Modules are business capabilities, each exposing a facade while its
//! submodules stay `pub(crate)`. `domain` is the dependency-free core that
//! everything else points at.

pub mod browse;
pub mod catalogue;
pub mod config;
pub mod domain;
pub mod library;
pub mod listening;
pub mod notify;
pub mod playback;
pub mod presence;
pub mod release;
pub mod scrobble;
pub mod search;
pub mod shell;
pub mod state;

/// Every test runs in a home folder of its own, named before the first
/// test thread starts, so the environment is written while nothing reads
/// it. Every folder sonora and this app keep follows `HOME` once the XDG
/// variables are gone. Windows names its folders by an API no variable
/// moves, so there the tests still see the user's own.
#[cfg(all(test, unix))]
#[ctor::ctor(unsafe)]
fn tests_away_from_home() {
    let home = std::env::temp_dir().join(format!("sonora-tui-tests-{}", std::process::id()));
    // Emptied first: a run that wrote there and was given the same pid
    // would hand this one its config, cache or history.
    let _ = std::fs::remove_dir_all(&home);
    std::env::set_var("HOME", home);
    for xdg in [
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        std::env::remove_var(xdg);
    }
}

/// No unit test follows what the shell that runs it exports: a Sessions
/// server, asked in place of the one the test starts; a log filter, which
/// leaves out lines it reads; a proxy, asked for the servers it runs on this
/// machine.
#[cfg(test)]
#[ctor::ctor(unsafe)]
fn tests_deaf_to_the_shell() {
    std::env::remove_var(listening::server::VARIABLE);
    std::env::remove_var("RUST_LOG");
    std::env::set_var("NO_PROXY", "127.0.0.1");
}

/// The two times `round` takes, each the shortest of three rounds, as a busy
/// machine can hold up any of them.
#[cfg(test)]
pub(crate) fn shortest_of_three(
    mut round: impl FnMut() -> [std::time::Duration; 2],
) -> [std::time::Duration; 2] {
    let rounds = [round(), round(), round()];
    [0, 1].map(|i| rounds.iter().map(|times| times[i]).min().expect("three"))
}

#[cfg(test)]
mod tests {
    /// The first time a provider names its accounts folder, sonora moves
    /// the sign-ins an older Sonora left in the cache, and the first time
    /// the app names its own folders it moves ratidal's: a test that
    /// reached either on the user's home folder would move the user's files.
    #[test]
    #[cfg(unix)]
    fn the_tests_run_in_a_home_folder_of_their_own() {
        let home = std::env::home_dir().expect("a home");
        assert!(home.starts_with(std::env::temp_dir()), "{}", home.display());
        // sonora's cache, where the sign-ins are moved from; the data
        // folder, where they are moved to and the app kept its token; the
        // app's cache and config.
        let folders = [
            Some(music::credentials::root()),
            crate::config::paths::legacy_token_file(),
            crate::config::paths::cache_dir(),
            crate::config::paths::config_file(),
        ];
        for folder in folders {
            let folder = folder.expect("a folder");
            assert!(folder.starts_with(&home), "{}", folder.display());
        }
        // The runtime folder, where a notification's cover goes, follows
        // no HOME: gone, so the cover falls back on the temporary folder.
        assert_eq!(crate::config::paths::runtime_dir(), None);
    }

    /// A test that reads the log, one that asks a server on this machine and
    /// one that reads the Sessions server's address, run again from a shell
    /// that exports what would fail each.
    #[test]
    fn the_tests_do_not_follow_the_variables_of_the_shell() {
        let readers = [
            "config::log::tests::a_line_with_nothing_to_hide_is_written_as_it_is",
            "listening::link::tests::the_link_asks_hears_and_says_when_the_server_hangs_up",
            "shell::tests::session::the_sessions_server_row_keeps_an_address_that_answers_and_refuses_what_is_not_one",
        ];
        let run = std::process::Command::new(std::env::current_exe().expect("this binary"))
            .arg("--exact")
            .args(readers)
            .env("RUST_LOG", "off")
            .env("SONORA_SESSION_SERVER", "ws://127.0.0.1:9/ws")
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            // Set in this process by now, and handed down otherwise.
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .output()
            .expect("run again");
        let said = String::from_utf8_lossy(&run.stdout);
        // Counted: one renamed is passed over without a word.
        assert!(run.status.success() && said.contains("3 passed"), "{said}");
    }
}
