//! `sonora-tui --version` answers from any shell: no terminal to draw on,
//! and nothing read or written in the user's folders.

use std::process::{Command, Stdio};

#[test]
fn version_is_printed_without_a_terminal_and_leaves_no_file() {
    let home = std::env::temp_dir().join(format!("sonora-tui-version-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    for flag in ["--version", "-V"] {
        let told = Command::new(env!("CARGO_BIN_EXE_sonora-tui"))
            .arg(flag)
            .env("HOME", &home)
            .env_remove("XDG_CACHE_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(told.status.success(), "{flag}: {told:?}");
        assert_eq!(
            String::from_utf8_lossy(&told.stdout),
            format!("sonora-tui {}\n", env!("CARGO_PKG_VERSION")),
            "{flag}"
        );
    }
    let left = std::fs::read_dir(&home).unwrap().count();
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(left, 0, "nothing is written");
}
