use super::*;

#[test]
fn a_scrobbler_that_refused_its_token_is_said_in_the_status_line() {
    // A token typed wrong in Settings read "set" and nothing else: the
    // refusal went to the log, which nobody typing a token is reading.
    let mut app = App {
        session: Some(sample_session()),
        // Libre.fm may wait minutes for the browser: this is said before.
        linking: vec!["listenbrainz", "librefm"],
        ..App::default()
    };
    let refused = Err("listenbrainz refused the token".to_string());
    app.update(Action::ScrobblerLinked("listenbrainz", refused));
    assert_eq!(
        app.status.as_deref(),
        Some("listenbrainz refused the token"),
        "the refusal is said even when nothing was linked before"
    );
    // Nothing refused and nothing linked: nothing said.
    let mut quiet = App {
        session: Some(sample_session()),
        ..App::default()
    };
    quiet.update(Action::ScrobblerLinked("listenbrainz", Ok(None)));
    quiet.update(Action::Tick);
    assert_eq!(quiet.status, None);
    // Nor that scrobbling is off where the one account was off already.
    quiet.scrobblers = vec![crate::scrobble::Linked {
        enabled: false,
        ..linked_with("librefm", "x")
    }];
    let down = Err("maloja is down".to_string());
    quiet.update(Action::ScrobblerLinked("maloja", down));
    assert_eq!(quiet.status.as_deref(), Some("maloja is down"));
}

#[test]
fn a_notice_said_while_signing_in_is_up_once_the_session_opens() {
    // The scrobblers link while the service signs in, and a wrong app
    // password was said under the sign-in screen, then wiped the moment
    // the session opened: nothing on screen said teal.fm was off.
    let mut app = App::default();
    let refused = Err("teal.fm refused the app password".to_string());
    app.update(Action::ScrobblerLinked("tealfm", refused));
    // However long the sign-in takes, and over a change of service.
    app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
    app.update(Action::Tick);
    assert_eq!(app.status, None, "nothing said under the sign-in screen");
    app.update(Action::NextService);
    // A request of the session that ended can still fail under the
    // screen: that is not worth saying on the next session.
    app.say("the stream was refused: 401");

    app.update(Action::SessionOpened(sample_session()));
    app.update(Action::Tick);
    let screen = drawn(&mut app);
    assert!(
        screen.contains("teal.fm refused the app password"),
        "said once the sign-in screen is gone: {screen}"
    );
    assert!(!screen.contains("401"), "the last session's failure is not");

    // The session's own first words come straight after, and would put
    // it out before anyone read it: it comes back once they are done.
    app.say("using a browser's Widevine module");
    app.update(Action::Tick);
    assert_eq!(
        app.status.as_deref(),
        Some("using a browser's Widevine module"),
        "a held notice waits its turn rather than cutting another short"
    );
    let read = |app: &mut App| {
        app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
        app.update(Action::Tick);
        app.status.clone()
    };
    assert_eq!(
        read(&mut app).as_deref(),
        Some("teal.fm refused the app password"),
        "said again in full after what cut it short"
    );
    // Cut short by the session ending, too.
    app.update(Action::SessionExpired);
    read(&mut app);
    app.update(Action::SessionOpened(sample_session()));
    assert_eq!(
        app.status.as_deref(),
        Some("teal.fm refused the app password"),
        "a notice that ran out under the sign-in screen was not read"
    );

    assert_eq!(read(&mut app), None, "read in full, it is done");
    app.update(Action::SessionExpired);
    app.say("the stream was refused: 401");
    app.update(Action::SessionOpened(sample_session()));
    assert_eq!(
        app.status, None,
        "said once, not at every sign-in, and the failure with nothing told is not said either"
    );
}

#[test]
fn browse_keys_do_nothing_before_login() {
    // Every browse arm is guarded on an existing session; without the
    // guards Enter would fire ActivateSelection in every state but
    // logged-out.
    let mut app = App::default();
    assert!(app.session.is_none());

    for code in [KeyCode::Char('j'), KeyCode::Char('k'), KeyCode::Char(' ')] {
        let action = app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        assert!(action.is_none(), "{code:?} must be inert before login");
    }
    // Two exceptions: logged out, Enter starts the login flow and Tab
    // moves to the next service.
    assert!(matches!(
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Some(Action::BeginLogin)
    ));
    assert!(matches!(
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        Some(Action::NextService)
    ));
}

#[test]
fn the_help_is_not_offered_before_signing_in() {
    // The login screen has its own instructions; a key list of bindings
    // that do nothing yet would only confuse.
    let mut app = App::default();
    key(&mut app, KeyCode::Char('?'));
    assert!(!app.showing_help);
}

#[test]
fn the_settings_view_draws_what_the_config_holds() {
    // Read off the buffer, not off the state: every view added so far
    // has had at least one bug where the keys drove something other
    // than what was on screen.
    let mut app = signed_in(sidebar::Section::Settings);
    app.config
        .audio
        .set_quality(crate::domain::Quality::Lossless);

    // Wide enough for the label column and a value beside it: the
    // labels run to "Allow AI-generated content", and the sidebar takes
    // 26 columns before the pane starts.
    let buf = geometry::draw(110, 20, |f, _area, _p| draw(f, &mut app));
    let text = geometry::text(&buf);
    assert!(text.contains("Settings"), "the heading:\n{text}");
    assert!(
        text.contains(settings::describe(crate::domain::Quality::Lossless)),
        "the configured quality is what is shown:\n{text}"
    );
}

#[test]
fn a_changed_setting_is_written_to_the_file() {
    // There is no "apply", so a setting that only lived in memory would
    // be silently lost on quit.
    let dir = std::env::temp_dir().join(format!("sonora-tui-settings-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("config.toml");
    let _ = std::fs::remove_file(&path);

    let mut app = signed_in(sidebar::Section::Settings);
    while app.settings.current() != settings::Setting::Quality {
        app.settings.next();
    }
    app.config_path = Some(path.clone());
    app.config
        .audio
        .set_quality(crate::domain::Quality::HiResLossless);

    app.update(Action::CarouselNext);

    let written = std::fs::read_to_string(&path).expect("the file was written");
    let _ = std::fs::remove_dir_all(dir);
    let back: crate::config::Config = toml::from_str(&written).expect("valid TOML");
    assert_eq!(
        back.audio.quality(),
        app.config.audio.quality(),
        "the file holds what the view shows"
    );
    assert_ne!(
        back.audio.quality(),
        crate::domain::Quality::HiResLossless,
        "and it actually changed"
    );
}

/// The Volume row, on a config read from a file of `text`, in a folder of
/// this test's own.
fn on_the_volume_of(text: &str) -> (App, std::path::PathBuf) {
    let (process, test) = (std::process::id(), std::thread::current().id());
    let dir = std::env::temp_dir().join(format!("sonora-tui-volume-{process}-{test:?}"));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("config.toml");
    std::fs::write(&path, text).expect("a config");
    let mut app = signed_in(sidebar::Section::Settings);
    while app.settings.current() != settings::Setting::Volume {
        app.settings.next();
    }
    app.config = toml::from_str(text).expect("a config");
    app.config_saved = app.config.clone();
    app.config_path = Some(path.clone());
    (app, path)
}

#[test]
fn a_setting_changed_leaves_the_rest_of_the_config_as_it_was_written() {
    let notes = "\n# [jellyfin]\n# server = \"https://second.example.org\"\n";
    let audio = "# my notes\n[audio]\nvolume = 0.5  # quiet\nvolumee = 1\n";
    let (mut app, path) = on_the_volume_of(&format!("{audio}{notes}"));
    let written = || std::fs::read_to_string(&path).expect("a config");

    press(&mut app, KeyCode::Char('l'));
    let louder = audio.replace("0.5", "0.55");
    assert_eq!(app.config.audio.volume, 0.55);
    assert_eq!(written(), format!("{louder}{notes}"));

    // What `i` does in the queue view.
    app.update(Action::ToggleAutoplay);
    assert_eq!(app.status.as_deref(), Some("autoplay off"));
    let playback = "\n[playback]\nautoplay = false\n";
    assert_eq!(written(), format!("{louder}{playback}{notes}"));
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn a_line_edited_by_hand_while_the_app_runs_is_kept() {
    let (mut app, path) = on_the_volume_of("[audio]\nvolume = 0.5\n");
    std::fs::write(&path, "[audio]\nvolume = 0.5\ngapless = false\n").expect("edited");
    press(&mut app, KeyCode::Char('l'));
    let written = || std::fs::read_to_string(&path).expect("a config");
    assert_eq!(written(), "[audio]\nvolume = 0.55\ngapless = false\n");

    // And once the service was left, which drops most of what the app
    // holds.
    app.update(Action::NextService);
    let edited = written().replace("0.55", "0.2");
    std::fs::write(&path, &edited).expect("edited");
    app.update(Action::NextService);
    assert_eq!(written(), edited.replace("spotify", "apple"));
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn a_config_left_broken_by_hand_is_not_written_over_and_its_line_is_named() {
    let (mut app, path) = on_the_volume_of("[audio]\nvolume = 0.5\n");
    let written = || std::fs::read_to_string(&path).expect("a config");
    let broken = "[audio]\nvolume = 0.5\n\n[scrobble]\nlistenbrainz = \"s3cret\n";
    std::fs::write(&path, broken).expect("edited");
    // The line alone, as what it holds may be a password.
    let why = "could not save settings: line 5 of config.toml is not valid TOML";
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(app.status.as_deref(), Some(why));
    app.update(Action::ToggleAutoplay);
    assert_eq!(app.status.as_deref(), Some(why), "not that it is off");
    assert_eq!(written(), broken);

    // What was changed meanwhile is written once the file is mended.
    std::fs::write(&path, "[audio]\nvolume = 0.5\n").expect("mended");
    press(&mut app, KeyCode::Char('l'));
    let all = "[audio]\nvolume = 0.6\n\n[playback]\nautoplay = false\n";
    assert_eq!(written(), all);
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn an_output_looked_at_or_that_would_not_open_is_not_written_to_the_file() {
    let row = ["Output", "System default", "USB DAC"];
    let (mut app, path) = looked_at(settings::Setting::Output, row);
    let written = || std::fs::read_to_string(&path).expect("a config");
    press(&mut app, KeyCode::Enter);
    app.update(Action::OutputOpened(Err("the device is busy".into())));
    assert_eq!(written(), "[audio]\nvolume = 0.55\n");
    let opened = app.outputs[0].clone();
    app.update(Action::OutputOpened(Ok(opened)));
    assert_eq!(written(), "[audio]\nvolume = 0.55\noutput = \"dac\"\n");
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn a_setting_that_could_not_be_saved_is_said_whatever_is_said_or_drawn_over_it() {
    let (mut app, path) = on_the_volume_of("");
    std::fs::write(&path, "[audio\n").expect("edited");
    let why = "could not save settings: line 1 of config.toml is not valid TOML";
    press(&mut app, KeyCode::Char('l'));
    while app.settings.current() != settings::Setting::Service {
        app.settings.previous();
    }
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(read_out(&mut app), ["Enter to switch to Spotify", why]);

    // Tab on the sign-in screen, which covers the status line.
    app.update(Action::NextService);
    app.update(Action::NextService);
    app.update(Action::SessionOpened(sample_session()));
    assert_eq!(read_out(&mut app), [why]);
    let _ = path.parent().map(std::fs::remove_dir_all);
}

/// `l` on the row of `setting`, called `label`, which then shows `picked`:
/// left without Enter, the row is back on `in_use` and the file never held
/// the pick. Picked once more, it waits for Enter.
#[track_caller]
fn looked_at(
    setting: settings::Setting,
    [label, in_use, picked]: [&str; 3],
) -> (App, std::path::PathBuf) {
    let (mut app, path) = on_the_volume_of("[audio]\nvolume = 0.5\n");
    app.outputs = vec![settings::Output {
        id: "dac".into(),
        label: "USB DAC".into(),
    }];
    let written = || std::fs::read_to_string(&path).expect("a config");
    let shows = |app: &mut App, value: &str| {
        go_to_setting(app, setting);
        let row = setting_drawn(app, label);
        assert!(row.contains(value), "{value}: {row}");
    };
    let pick = |app: &mut App| {
        shows(app, in_use);
        press(app, KeyCode::Char('l'));
        shows(app, picked);
    };
    // Left for another row, whose change is saved without it.
    pick(&mut app);
    go_to_setting(&mut app, settings::Setting::Volume);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(written(), "[audio]\nvolume = 0.55\n");
    // Left for another view.
    pick(&mut app);
    press(&mut app, KeyCode::Char('K'));
    press(&mut app, KeyCode::Char('J'));

    pick(&mut app);
    (app, path)
}

#[test]
fn a_service_looked_at_and_not_switched_to_is_not_written_to_the_file() {
    let row = ["Service", "TIDAL", "Spotify"];
    let (mut app, path) = looked_at(settings::Setting::Service, row);
    press(&mut app, KeyCode::Enter);
    let written = std::fs::read_to_string(&path).expect("a config");
    let switched = "[audio]\nvolume = 0.55\n\n[provider]\nkind = \"spotify\"\n";
    assert_eq!(written, switched);
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn j_and_k_move_the_row_lit_in_settings_and_not_the_grid_behind_it() {
    // The fault this app keeps making: a new view is drawn but the keys
    // still drive the last one. Moving in Settings must not disturb the
    // album grid, which has room to move here.
    let mut app = with_albums(20);
    press(&mut app, KeyCode::Char('7'));
    for (letter, row) in [
        ('j', "YouTube channel"),
        ('j', "Audio quality"),
        ('k', "YouTube channel"),
    ] {
        press(&mut app, KeyCode::Char(letter));
        let buf = geometry::draw(110, 30, |f, _area, _p| draw(f, &mut app));
        let lit = geometry::text_on(&buf, app.palette.selection);
        assert!(lit.trim().starts_with(row), "{letter}: {lit}");
    }
    press(&mut app, KeyCode::Char('['));
    let card = app.selected_card().map(|card| card.title);
    assert_eq!(card.as_deref(), Some("Album 0"), "back on the grid");
}

#[test]
fn the_proxy_row_takes_an_address_and_refuses_what_is_not_one() {
    let mut app = signed_in(sidebar::Section::Settings);
    while app.settings.current() != settings::Setting::Proxy {
        app.settings.next();
    }
    // The box opens on what the row holds, so it is emptied first.
    let type_in = |app: &mut App, text: &str| {
        app.update(Action::ActivateSelection);
        while app
            .setting_edit
            .as_ref()
            .is_some_and(|e| !e.typed.is_empty())
        {
            key(app, KeyCode::Backspace);
        }
        for c in text.chars() {
            key(app, KeyCode::Char(c));
        }
        let typed = key(app, KeyCode::Enter).expect("Enter sends the text");
        app.update(typed)
    };

    let next = type_in(&mut app, "socks5h://127.0.0.1:1080");
    assert!(matches!(
        next,
        Some(Action::SettingChanged(settings::Setting::Proxy))
    ));
    assert_eq!(app.config.network.proxy, "socks5h://127.0.0.1:1080");
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Network"),
        "the row has a heading:\n{screen}"
    );
    assert!(
        screen.contains("socks5h://127.0.0.1:1080"),
        "the row shows the address:\n{screen}"
    );

    // Not an address: nothing is written, and the corner says why.
    assert!(type_in(&mut app, "sock5://127.0.0.1").is_none());
    assert_eq!(app.config.network.proxy, "socks5h://127.0.0.1:1080");
    let screen = drawn(&mut app);
    assert!(
        screen.contains("not a proxy address"),
        "the refusal is on screen:\n{screen}"
    );
    // The box is back on what was typed, to be put right.
    assert_eq!(
        app.setting_edit.as_ref().map(|edit| edit.typed.as_str()),
        Some("sock5://127.0.0.1")
    );
    key(&mut app, KeyCode::Esc);

    // A password is in the file, and not on the screen.
    type_in(&mut app, "socks5h://me:hunter2@127.0.0.1:1080");
    assert_eq!(
        app.config.network.proxy,
        "socks5h://me:hunter2@127.0.0.1:1080"
    );
    let screen = drawn(&mut app);
    assert!(
        screen.contains("socks5h://me:"),
        "the row is drawn:\n{screen}"
    );
    assert!(
        !screen.contains("hunter2"),
        "without the password:\n{screen}"
    );

    // Emptied, the proxy is off again.
    type_in(&mut app, "");
    assert_eq!(app.config.network.proxy, "");
}

#[test]
fn the_sessions_server_row_keeps_an_address_that_answers_and_refuses_what_is_not_one() {
    let mut app = signed_in(sidebar::Section::Settings);
    while app.settings.current() != settings::Setting::SessionServer {
        app.settings.next();
    }
    let screen = drawn(&mut app);
    let row = |screen: &str, shown: &str| {
        // What is said of it names it too.
        let mut lines = screen
            .lines()
            .filter(|line| line.contains("Sessions server"));
        lines.any(|line| line.contains(shown))
    };
    assert!(row(&screen, "Sonora's"), "{screen}");
    let type_in = |app: &mut App, text: &str| {
        app.update(Action::ActivateSelection);
        for c in text.chars() {
            key(app, KeyCode::Char(c));
        }
        let typed = key(app, KeyCode::Enter).expect("Enter sends the text");
        app.update(typed)
    };
    assert!(type_in(&mut app, "ftp://sessions.example.com").is_none());
    assert_eq!(app.config.sessions.server, "");
    let screen = drawn(&mut app);
    assert!(
        screen.contains("That does not read as a server address"),
        "{screen}"
    );
    key(&mut app, KeyCode::Esc);
    let answered = |app: &mut App, typed: &str, up| {
        app.update(Action::SessionServerChecked(typed.to_owned(), up));
    };
    let asked = type_in(&mut app, "sessions.example.com");
    assert!(
        matches!(&asked, Some(Action::CheckSessionServer(typed)) if typed == "sessions.example.com"),
        "{asked:?}"
    );
    assert_eq!(app.config.sessions.server, "", "not until it answers");
    answered(&mut app, "sessions.example.com", true);
    assert_eq!(app.config.sessions.server, "sessions.example.com");
    assert!(drawn(&mut app).contains("Sessions server saved"));
    // Kept as it is, it is not looked for again.
    let same = type_in(&mut app, "");
    assert!(matches!(same, Some(Action::SettingChanged(_))), "{same:?}");
    // One that does not answer leaves the one in use, and another setting
    // typed meanwhile takes nothing from it.
    type_in(&mut app, "x");
    app.update(Action::SettingTyped(
        settings::Setting::Proxy,
        String::new(),
    ));
    answered(&mut app, "sessions.example.comx", false);
    let screen = drawn(&mut app);
    assert!(
        screen.contains("No Sonora Sessions server answers"),
        "{screen}"
    );
    assert!(row(&drawn(&mut app), "sessions.example.com"));
    assert_eq!(
        crate::listening::server::address(&app.config.sessions.server),
        "wss://sessions.example.com/ws"
    );
    // It is there to correct as the box opens again, once.
    app.update(Action::ActivateSelection);
    let screen = drawn(&mut app);
    assert!(screen.contains("sessions.example.comx"), "{screen}");
    key(&mut app, KeyCode::Esc);
    app.update(Action::ActivateSelection);
    let screen = drawn(&mut app);
    assert!(!screen.contains("sessions.example.comx"), "{screen}");
    key(&mut app, KeyCode::Esc);
    // One typed after it and refused at once is the last word all the same.
    type_in(&mut app, "y");
    app.update(Action::SettingTyped(
        settings::Setting::SessionServer,
        "ftp://sessions.example.com".into(),
    ));
    answered(&mut app, "sessions.example.comy", true);
    assert_eq!(app.config.sessions.server, "sessions.example.com");
    key(&mut app, KeyCode::Esc);
    // Emptied, it is Sonora's at once, whatever one typed before answers.
    type_in(&mut app, "y");
    app.update(Action::SettingTyped(
        settings::Setting::SessionServer,
        String::new(),
    ));
    answered(&mut app, "sessions.example.comy", true);
    assert_eq!(app.config.sessions.server, "");
}

#[test]
fn the_music_folders_row_refuses_a_path_that_is_no_folder() {
    let home = std::env::home_dir().expect("a home");
    // The tests have one of their own, which may not be made yet.
    std::fs::create_dir_all(home).expect("a home");
    let mut app = signed_in(sidebar::Section::Settings);
    app.config.provider.kind = crate::config::ProviderKind::Local;
    app.config.local.folders = vec!["/music".into()];
    for (typed, why) in [
        ("~/Musci", "~/Musci is not a folder"),
        // It would be found only from where the app was started this time.
        ("src", "src: type the whole path, or one from ~/"),
    ] {
        retype(&mut app, settings::Setting::LocalFolders, typed);
        let screen = drawn(&mut app);
        assert!(screen.contains(why), "{typed}: {screen}");
        // The box is back on what was typed, to be put right.
        let back = format!("│ {typed}_");
        assert!(screen.contains(&back), "{typed}: {screen}");
        assert_eq!(app.config.local.folders, ["/music"], "{typed}");
        press(&mut app, KeyCode::Esc);
    }
    retype(&mut app, settings::Setting::LocalFolders, "~ ");
    assert_eq!(app.config.local.folders, ["/music", "~"]);
}

#[test]
fn the_sign_in_screen_asks_for_the_whole_path_of_a_folder_typed_without_it() {
    let mut app = App::default();
    let next = app.update(Action::Typed(login::Field::Folder, "src".into()));
    assert!(next.is_none(), "{next:?}");
    let screen = drawn(&mut app);
    let why = "src: type the whole path, or one from ~/";
    assert!(screen.contains(why), "{screen}");
    assert!(app.config.local.folders.is_empty());
}

#[test]
fn a_text_setting_is_typed_in_its_box_and_written_on_enter() {
    let mut app = signed_in(sidebar::Section::Settings);
    while app.settings.current() != settings::Setting::Discord {
        app.settings.next();
    }
    app.update(Action::ActivateSelection);
    assert!(matches!(
        &app.setting_edit,
        Some(settings::Edit {
            setting: settings::Setting::Discord,
            ..
        })
    ));
    for c in "12q".chars() {
        assert!(
            key(&mut app, KeyCode::Char(c)).is_none(),
            "{c} is typed, q included"
        );
    }
    key(&mut app, KeyCode::Backspace);
    app.take_repaint();
    let typed = match key(&mut app, KeyCode::Enter) {
        Some(Action::SettingTyped(settings::Setting::Discord, text)) => text,
        other => panic!("Enter sends the text, got {other:?}"),
    };
    assert_eq!(typed, "12");
    assert!(app.setting_edit.is_none());
    assert_eq!(app.take_repaint(), Repaint::Wipe, "the box wiped off");
    let next = app.update(Action::SettingTyped(settings::Setting::Discord, typed));
    assert!(matches!(
        next,
        Some(Action::SettingChanged(settings::Setting::Discord))
    ));
    assert_eq!(app.config.discord.application_id, "12");

    // Esc leaves the value as it was.
    app.update(Action::ActivateSelection);
    for c in "9".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Esc);
    assert!(app.setting_edit.is_none());
    assert_eq!(app.config.discord.application_id, "12");

    // The folders row: Enter adds, x drops the last, and on the local
    // service the library is read again.
    while app.settings.current() != settings::Setting::LocalFolders {
        app.settings.next();
    }
    app.config.provider.kind = crate::config::ProviderKind::Local;
    let here = std::env::temp_dir().display().to_string();
    let next = app.update(Action::SettingTyped(
        settings::Setting::LocalFolders,
        here.clone(),
    ));
    assert!(matches!(
        next,
        Some(Action::SettingChanged(settings::Setting::LocalFolders))
    ));
    assert!(matches!(
        app.update(Action::SettingChanged(settings::Setting::LocalFolders)),
        Some(Action::SwitchProvider)
    ));
    assert_eq!(app.config.local.folders, [here]);
}

#[test]
fn a_secret_is_drawn_as_dots_in_the_box_it_is_typed_in() {
    use settings::Setting::{LastfmSecret, ListenbrainzToken, MalojaKey, TealfmPassword};
    for row in [LastfmSecret, ListenbrainzToken, MalojaKey, TealfmPassword] {
        let mut app = signed_in(sidebar::Section::Settings);
        settings::set_text(&mut app.config, row, "hunter2");
        while app.settings.current() != row {
            app.settings.next();
        }
        // The box opens on the secret the config holds.
        for (code, dots) in [(KeyCode::Enter, 7), (KeyCode::Char('x'), 8)] {
            press(&mut app, code);
            let screen = drawn(&mut app);
            let hidden = format!("│ {}_", "\u{2022}".repeat(dots));
            assert!(screen.contains(&hidden), "{row:?}:\n{screen}");
            assert!(!screen.contains("hunter2"), "{row:?}:\n{screen}");
        }
    }
}

#[test]
fn a_folder_added_is_read_by_the_service_in_use_whatever_the_service_row_was_left_on() {
    use crate::config::ProviderKind::{Local, Tidal};
    let here = std::env::temp_dir().display().to_string();
    for (in_use, step, left_on) in [(Tidal, 'h', "Local files"), (Local, 'l', "TIDAL")] {
        let mut app = signed_in(sidebar::Section::Settings);
        app.config.provider.kind = in_use;
        press(&mut app, KeyCode::Char(step));
        let row = setting_drawn(&mut app, "Service");
        assert!(row.contains(left_on), "{row}");
        retype(&mut app, settings::Setting::LocalFolders, &here);
        assert_eq!(app.config.local.folders, [here.as_str()]);
        let screen = drawn(&mut app);
        let read_again = screen.contains("Reading your music folders…");
        assert_eq!(read_again, in_use == Local, "{in_use:?}: {screen}");
        assert_eq!(app.session.is_none(), in_use == Local, "{in_use:?}");
    }
}

#[test]
fn enter_on_the_empty_music_folders_box_leaves_the_music_and_the_queue_alone() {
    for typed in ["", " "] {
        let mut app = signed_in(sidebar::Section::Settings);
        app.config.provider.kind = crate::config::ProviderKind::Local;
        app.config.local.folders = vec!["/music".into()];
        app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two"]), 0);
        app.now_playing.track = app.queue.current().cloned();
        retype(&mut app, settings::Setting::LocalFolders, typed);
        assert_eq!(app.config.local.folders, ["/music"], "{typed:?}");
        // A key again, and not a letter typed: the box is closed.
        press(&mut app, KeyCode::Char('Q'));
        let screen = drawn(&mut app);
        assert!(screen.contains("Two"), "{typed:?}: {screen}");
        let playing = app.now_playing.track.map(|track| track.title);
        assert_eq!(playing.as_deref(), Some("One"), "{typed:?}");
    }
}

#[test]
fn session_expired_clears_the_session_and_tracks_and_shows_the_login_modal() {
    let mut app = App {
        session: Some(sample_session()),
        tracks: vec![crate::domain::Track::sample(
            "t",
            "a",
            std::time::Duration::ZERO,
        )],
        ..App::default()
    };

    app.update(Action::SessionExpired);

    assert!(app.session.is_none(), "the stale session must be dropped");
    assert!(app.tracks.is_empty(), "stale tracks must not linger");
    assert!(
        matches!(app.login, login::LoginState::Failed(_)),
        "the login modal must reappear so Enter works again"
    );
}

#[test]
fn the_tracks_an_expired_session_took_away_are_said_neither_to_load_nor_to_be_none() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::TracksLoaded {
        tracks: some_tracks(&["One"]),
        favourites: None,
        asked: 1,
    });
    app.update(Action::SessionExpired);
    // Tall enough for the sign-in box to leave what the page says in sight.
    let screen = geometry::text(&geometry::draw(120, 60, |f, _, _| draw(f, &mut app)));
    assert!(screen.contains("your session expired"), "{screen}");
    for said in ["Loading", "nothing to show"] {
        assert!(!screen.contains(said), "{said}:\n{screen}");
    }
}

#[test]
fn enter_signs_in_again_when_the_session_expires_under_the_queue_the_history_or_zen() {
    // The box that says to press Enter is drawn over them, and they took it.
    for letter in ['Q', 'H', 'Z'] {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two"]), 0);
        press(&mut app, KeyCode::Char(letter));
        app.update(Action::SessionExpired);
        let screen = drawn(&mut app);
        assert!(
            screen.contains("your session expired"),
            "{letter}:\n{screen}"
        );
        let enter = key(&mut app, KeyCode::Enter);
        assert!(
            matches!(enter, Some(Action::BeginLogin)),
            "{letter}: {enter:?}"
        );
        let tab = key(&mut app, KeyCode::Tab);
        assert!(
            matches!(tab, Some(Action::NextService)),
            "{letter}: {tab:?}"
        );
        // What the box does not name is still theirs: its letter closes each.
        let closed = key(&mut app, KeyCode::Char(letter));
        assert!(
            matches!(closed, Some(Action::GoBack)),
            "{letter}: {closed:?}"
        );
    }
}

#[test]
fn enter_signs_in_again_when_the_session_expires_while_a_search_or_a_filter_is_typed() {
    // The box typed in kept the keyboard under the sign-in screen.
    for opens in ['s', '/'] {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.tracks = some_tracks(&["One"]);
        press(&mut app, KeyCode::Char(opens));
        press(&mut app, KeyCode::Char('a'));
        app.update(Action::SessionExpired);
        let enter = key(&mut app, KeyCode::Enter);
        assert!(
            matches!(enter, Some(Action::BeginLogin)),
            "{opens}: {enter:?}"
        );
        // Nor does `/` give it back to the box while signed out.
        press(&mut app, KeyCode::Char('/'));
        let enter = key(&mut app, KeyCode::Enter);
        assert!(
            matches!(enter, Some(Action::BeginLogin)),
            "{opens}, then /: {enter:?}"
        );
    }
}

#[test]
fn enter_signs_in_again_when_the_session_expires_under_the_lyrics() {
    // The view they keep it from is gone, and the sign-in screen is up.
    let mut app = signed_in(sidebar::Section::Tracks);
    press(&mut app, KeyCode::Char('L'));
    app.update(Action::SessionExpired);
    let enter = key(&mut app, KeyCode::Enter);
    assert!(matches!(enter, Some(Action::BeginLogin)), "{enter:?}");
    let tab = key(&mut app, KeyCode::Tab);
    assert!(matches!(tab, Some(Action::NextService)), "{tab:?}");
}

#[test]
fn the_computer_slept_as_long_as_the_wall_clock_went_ahead_and_not_where_it_was_set_back() {
    let (wall, awake) = (std::time::SystemTime::now(), tokio::time::Instant::now());
    let minutes = |n: u64| std::time::Duration::from_secs(60 * n);
    let slept = |wall_now, for_awake| suspended_for((wall, awake), (wall_now, awake + for_awake));
    assert_eq!(slept(wall + minutes(90), minutes(30)), minutes(60));
    assert_eq!(slept(wall + minutes(30), minutes(30)), minutes(0));
    assert_eq!(slept(wall - minutes(90), minutes(30)), minutes(0));
}

#[test]
fn a_session_that_expires_is_signed_in_to_again_whatever_the_service_row_was_left_on() {
    let mut app = on_jellyfin();
    press(&mut app, KeyCode::Char('h'));
    let row = setting_drawn(&mut app, "Service");
    assert!(row.contains("Subsonic server"), "{row}");
    app.update(Action::SessionExpired);
    // The sign-in kept is refused as well.
    app.update(Action::SessionReopened(Err(
        crate::catalogue::Error::Unauthorized,
    )));
    press(&mut app, KeyCode::Enter);
    let screen = drawn(&mut app);
    assert!(screen.contains("Contacting Jellyfin…"), "{screen}");
}

#[test]
fn enter_on_a_subsonic_config_asks_for_the_password_and_nothing_else() {
    // The device flow is TIDAL's. With a Subsonic server named, Enter
    // opens the password prompt, and every key after that is a letter
    // of the password -- `q` included -- until Enter sends it.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Subsonic;
    app.config.subsonic.server = "music.example.org".into();
    app.config.subsonic.username = "colin".into();

    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::BeginLogin)
    ));
    app.update(Action::BeginLogin);
    assert!(matches!(app.login, login::LoginState::Password { .. }));

    for c in ['q', 'u', 'i', 't'] {
        assert!(
            key(&mut app, KeyCode::Char(c)).is_none(),
            "{c} is typed, not bound"
        );
    }
    assert!(key(&mut app, KeyCode::Backspace).is_none());
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Connect(secret)) => assert_eq!(secret.0, "qui"),
        other => panic!("Enter sends the password, got {other:?}"),
    }
    assert!(
        matches!(&app.login, login::LoginState::Password { typed, .. } if typed.0.is_empty()),
        "the prompt stays up, emptied, while the connection is made"
    );
}

#[test]
fn shift_tab_on_the_password_box_goes_back_to_the_user_then_the_server_to_correct_them() {
    // Each is kept as it is typed, before the server has taken it: a wrong
    // letter, or a server that has moved, was never asked about again.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Subsonic;
    app.config.subsonic.server = "https://musci.example.org".into();
    app.config.subsonic.username = "colni".into();
    app.update(Action::Error("cannot reach the subsonic server".into()));
    let pressed = |app: &mut App, code| {
        press_through(app, code);
        drawn(app)
    };
    let correct = |app: &mut App, wrong: &str, right: &str| {
        let erased = wrong.chars().map(|_| KeyCode::Backspace);
        for code in erased.chain(right.chars().map(KeyCode::Char)) {
            press_through(app, code);
        }
    };

    let screen = pressed(&mut app, KeyCode::Enter);
    let server = "Connect to https://musci.example.org";
    assert!(screen.contains(server), "{screen}");
    let named = "Shift-Tab to change the user or the server.";
    assert!(screen.contains(named), "{screen}");

    let screen = pressed(&mut app, KeyCode::BackTab);
    assert!(screen.contains("Which user on it?"), "{screen}");
    assert!(screen.contains("user: colni"), "{screen}");
    let named = "Shift-Tab to change the server.";
    assert!(screen.contains(named), "{screen}");
    correct(&mut app, "ni", "in");
    let screen = pressed(&mut app, KeyCode::Enter);
    assert!(screen.contains("as colin"), "{screen}");

    // Another one, left without Enter for the server: kept all the same.
    pressed(&mut app, KeyCode::BackTab);
    correct(&mut app, "colin", "sam");
    // The first box: there is none to go back to from it.
    for _ in 0..2 {
        let screen = pressed(&mut app, KeyCode::BackTab);
        let server = "server: https://musci.example.org";
        assert!(screen.contains(server), "{screen}");
        assert!(!screen.contains("Shift-Tab"), "{screen}");
    }
    correct(&mut app, "musci.example.org", "music.example.org");
    let screen = pressed(&mut app, KeyCode::Enter);
    let server = "Connect to https://music.example.org";
    assert!(screen.contains(server), "{screen}");
    assert!(screen.contains("as sam"), "{screen}");
}

#[test]
fn tab_on_the_sign_in_screen_moves_to_the_next_service_without_signing_in() {
    // A failed sign-in offered retry or quit, and quitting was the only
    // way to another service: Settings is behind the session.
    let mut app = App {
        login: login::LoginState::Failed("no network".into()),
        ..App::default()
    };
    assert!(matches!(
        key(&mut app, KeyCode::Tab),
        Some(Action::NextService)
    ));
    let next = app.update(Action::NextService);
    assert_eq!(
        app.config.provider.kind,
        crate::config::ProviderKind::Spotify
    );
    assert!(
        matches!(app.login, login::LoginState::Idle),
        "{:?}",
        app.login
    );
    assert!(next.is_none(), "nothing signs in until Enter, got {next:?}");

    // A sign-in waiting on the browser is left the same way.
    app.login = login::LoginState::Waiting {
        code: "ABCDE".into(),
        url: "https://link.tidal.com/ABCDE".into(),
    };
    assert!(
        key(&mut app, KeyCode::Char('q')).is_none(),
        "q is swallowed while waiting"
    );
    assert!(matches!(
        key(&mut app, KeyCode::Tab),
        Some(Action::NextService)
    ));

    // A folder of files already named is read at once.
    app.config.provider.kind = crate::config::ProviderKind::Plex;
    app.config.local.folders = vec!["~".into()];
    assert!(matches!(
        app.update(Action::NextService),
        Some(Action::BeginLogin)
    ));
    assert_eq!(app.config.provider.kind, crate::config::ProviderKind::Local);
}

#[test]
fn a_service_gone_to_with_tab_is_in_use_on_the_row_that_was_left_waiting_on_it() {
    let mut app = signed_in(sidebar::Section::Settings);
    press(&mut app, KeyCode::Char('l'));
    app.update(Action::SessionExpired);
    press(&mut app, KeyCode::Tab);
    app.update(Action::SessionOpened(sample_session()));
    let row = setting_drawn(&mut app, "Service");
    assert!(row.contains("Spotify"), "{row}");
    assert!(!row.contains("Enter to switch"), "{row}");
}

#[test]
fn a_subsonic_config_without_a_server_asks_for_it_then_the_user_then_the_password() {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Subsonic;
    app.update(Action::BeginLogin);
    assert!(matches!(
        &app.login,
        login::LoginState::Text { field: login::Field::Server(crate::config::Server::Subsonic), typed } if typed.is_empty()
    ));
    let next = app.update(Action::Typed(
        login::Field::Server(crate::config::Server::Subsonic),
        "https://music.example.org".into(),
    ));
    assert!(matches!(next, Some(Action::BeginLogin)));
    app.update(Action::BeginLogin);
    assert!(matches!(
        &app.login,
        login::LoginState::Text {
            field: login::Field::Username(crate::config::Server::Subsonic),
            ..
        }
    ));
    app.update(Action::Typed(
        login::Field::Username(crate::config::Server::Subsonic),
        "colin".into(),
    ));
    app.update(Action::BeginLogin);
    assert!(matches!(
        &app.login,
        login::LoginState::Password { server, username, .. }
            if server == "https://music.example.org" && username == "colin"
    ));
    assert_eq!(app.config.subsonic.server, "https://music.example.org");
    assert_eq!(app.config.subsonic.username, "colin");
}

#[test]
fn a_jellyfin_server_is_asked_for_like_a_subsonic_one_and_kept_apart_from_it() {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
    app.config.subsonic.server = "https://navidrome.example.org".into();
    app.update(Action::BeginLogin);
    assert!(matches!(
        &app.login,
        login::LoginState::Text { field: login::Field::Server(crate::config::Server::Jellyfin), typed } if typed.is_empty()
    ));
    app.update(Action::Typed(
        login::Field::Server(crate::config::Server::Jellyfin),
        "https://jellyfin.example.org".into(),
    ));
    app.update(Action::BeginLogin);
    app.update(Action::Typed(
        login::Field::Username(crate::config::Server::Jellyfin),
        "colin".into(),
    ));
    app.update(Action::BeginLogin);
    assert!(matches!(
        &app.login,
        login::LoginState::Password { server, username, .. }
            if server == "https://jellyfin.example.org" && username == "colin"
    ));
    assert_eq!(app.config.jellyfin.server, "https://jellyfin.example.org");
    assert_eq!(app.config.jellyfin.username, "colin");
    assert_eq!(
        app.config.subsonic.server, "https://navidrome.example.org",
        "the Subsonic server stays as it was"
    );
}

/// What the password box says where an empty one keeps the one held.
const KEEP: &str = "Leave it empty to keep the password you signed in with.";

fn jellyfin_holding(at: &'static str, configured: &str) -> App {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
    app.config.jellyfin.server = configured.into();
    app.config.jellyfin.username = "colin".into();
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at }));
    app
}

/// A session on the account the provider keeps the sign-in of.
fn opened(app: &App) -> std::sync::Arc<crate::catalogue::Session> {
    let provider = app.provider.clone().expect("a provider");
    crate::catalogue::Session::sample_on(provider)
}

/// On Settings, signed in to Jellyfin as colin.
fn on_jellyfin() -> App {
    let mut app = jellyfin_holding("https://jf.example.org", "https://jf.example.org");
    app.session = Some(opened(&app));
    app.sidebar.select(sidebar::Section::Settings);
    app
}

#[test]
fn a_cover_the_service_lists_at_the_address_its_server_left_goes_as_the_session_is_opened_again() {
    // The address signs in to the account, in clear here: the history
    // drawn would send it there again.
    let signed = "http://m.example.org/rest/getCoverArt?u=me&t=s3cret&s=salt&id=1";
    let mut app = signed_in(sidebar::Section::Music);
    app.config.subsonic.server = "https://m.example.org".into();
    let mut play = crate::domain::Track::sample("On the phone", "Someone", Duration::ZERO);
    play.cover = Some(signed.into());
    let (older, plays, next) = (false, vec![play], None);
    app.update(Action::PlaysLoaded { older, plays, next });
    // The same account: what it played is still its own.
    let again = app.session.clone().expect("a session");
    app.update(Action::SessionReopened(Ok(again)));
    let listed = app
        .queue
        .history()
        .map(|song| (&*song.title, song.cover.clone()));
    assert_eq!(listed.collect::<Vec<_>>(), [("On the phone", None)]);
}

#[test]
fn a_session_opened_again_is_asked_anew_for_what_the_account_played() {
    let mut app = signed_in(sidebar::Section::Music);
    let asked = key(&mut app, KeyCode::Char('H'));
    assert!(matches!(asked, Some(Action::LoadPlays(None))), "{asked:?}");
    press(&mut app, KeyCode::Char('H'));
    // The answer was the last session's to give, and is never taken.
    let again = app.session.clone().expect("a session");
    app.update(Action::SessionReopened(Ok(again)));
    let asked = key(&mut app, KeyCode::Char('H'));
    assert!(matches!(asked, Some(Action::LoadPlays(None))), "{asked:?}");
}

#[test]
fn a_user_typed_while_the_session_is_opened_again_is_kept_for_the_next_sign_in() {
    // The account of the session opened again took its place in the config.
    let mut app = on_jellyfin();
    let user = settings::Setting::ServerUser(crate::config::Server::Jellyfin);
    app.update(Action::SettingTyped(user, "someone".into()));
    let again = opened(&app);
    app.update(Action::SessionReopened(Ok(again)));
    assert_eq!(app.config.jellyfin.username, "someone");
}

/// The sign-in screen Enter on the Service row leads to. The provider is
/// made again there, and finds the sign-in the one before it kept.
fn signed_in_again(app: &mut App) -> String {
    go_to_setting(app, settings::Setting::Service);
    let provider = app.provider.clone();
    let enter = key(app, KeyCode::Enter).and_then(|a| app.update(a));
    assert!(matches!(enter, Some(Action::SwitchProvider)), "{enter:?}");
    app.update(Action::SwitchProvider);
    app.provider = provider;
    app.update(Action::BeginLogin);
    drawn(app)
}

#[test]
fn a_sign_in_kept_for_the_configured_server_is_resumed_without_a_password() {
    let mut app = jellyfin_holding("https://jf.example.org", "jf.example.org/");
    app.update(Action::BeginLogin);
    assert!(
        matches!(app.login, login::LoginState::Busy(_)),
        "Enter resumes what is kept, got {:?}",
        app.login
    );
    assert!(app.resumes_kept_sign_in());

    // Kept for another server than the one now configured: that one is
    // signed in to afresh, with its password.
    let mut app = jellyfin_holding("https://old.example.org", "https://new.example.org");
    app.update(Action::BeginLogin);
    assert!(matches!(app.login, login::LoginState::Password { .. }));
    assert!(!app.resumes_kept_sign_in());
}

#[test]
fn a_sign_in_kept_over_http_is_not_resumed_for_the_https_address_the_config_names() {
    // It would go on being sent in clear, with https in Settings.
    let mut app = jellyfin_holding("http://jf.example.org", "https://jf.example.org");
    app.update(Action::BeginLogin);
    assert!(drawn(&mut app).contains(KEEP), "{}", drawn(&mut app));
    assert!(!app.resumes_kept_sign_in());

    // One the config names without a scheme is the address sonora made of
    // it, whichever it is, and the case of a scheme means nothing.
    for (at, configured) in [
        ("http://jf.example.org", "jf.example.org"),
        ("https://jf.example.org", "HTTPS://jf.example.org/"),
    ] {
        let mut app = jellyfin_holding(at, configured);
        app.update(Action::BeginLogin);
        assert!(
            matches!(app.login, login::LoginState::Busy(_)),
            "{configured}: {:?}",
            app.login
        );
        assert!(app.resumes_kept_sign_in(), "{configured}");
    }
}

#[test]
fn another_user_typed_in_settings_is_asked_for_their_password_on_the_same_server() {
    let mut app = on_jellyfin();
    let user = settings::Setting::ServerUser(crate::config::Server::Jellyfin);
    retype(&mut app, user, "sam");
    let screen = signed_in_again(&mut app);
    assert!(screen.contains("as sam"), "{screen}");
    assert!(screen.contains("password:"), "{screen}");
}

#[test]
fn a_jellyfin_user_emptied_in_settings_is_offered_quick_connect_until_one_signs_in() {
    let mut app = on_jellyfin();
    let user = settings::Setting::ServerUser(crate::config::Server::Jellyfin);
    retype(&mut app, user, "");
    let screen = signed_in_again(&mut app);
    let offered = "Leave it empty to sign in by Quick Connect.";
    assert!(screen.contains(offered), "{screen}");

    // Signed in so, coming back to the service asks nothing. The row stays
    // empty, for Quick Connect to be offered again if the server refuses
    // what is kept.
    let session = opened(&app);
    app.update(Action::SessionOpened(session));
    assert_eq!(app.config.jellyfin.username, "");
    app.session = None;
    app.update(Action::BeginLogin);
    let screen = drawn(&mut app);
    assert!(screen.contains("Contacting Jellyfin…"), "{screen}");
}

#[test]
fn a_server_and_a_user_left_as_they_were_in_settings_are_resumed_without_a_password() {
    // Signed in by Quick Connect: no user is named.
    let mut app = on_jellyfin();
    app.config.jellyfin.username.clear();
    let server = crate::config::Server::Jellyfin;
    retype(&mut app, settings::Setting::ServerUser(server), "");
    // Taken out, then thought better of.
    for address in ["", "https://jf.example.org"] {
        retype(&mut app, settings::Setting::ServerAddress(server), address);
    }
    app.session = None;
    app.update(Action::BeginLogin);
    let screen = drawn(&mut app);
    assert!(screen.contains("Contacting Jellyfin…"), "{screen}");
}

#[test]
fn a_sign_in_kept_is_resumed_where_the_config_leaves_its_account_unnamed() {
    // As it does after a sign-in made in the Sonora app, or by Quick
    // Connect. A name is the same in any case, and typed with a space.
    let at = "https://jf.example.org";
    for (server, user) in [("", ""), (at, ""), (at, "Colin ")] {
        let mut app = jellyfin_holding(at, server);
        app.config.jellyfin.username = user.into();
        app.update(Action::BeginLogin);
        let screen = drawn(&mut app);
        let resumed = screen.contains("Contacting Jellyfin…");
        assert!(resumed, "{user:?} at {server:?}: {screen}");
    }
}

#[test]
fn a_user_signed_in_by_e_mail_is_kept_under_the_name_the_server_answers_with() {
    // The account is kept under that name: the address, taken for another
    // user, would have its password asked at every start.
    let account = "server = \"https://jf.example.org\"\nusername = \"colin@example.org\"";
    let config = format!("[provider]\nkind = \"jellyfin\"\n\n[jellyfin]\n{account}\n");
    let (mut app, path) = on_the_volume_of(&config);
    let at = "https://jf.example.org";
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at }));
    let written = || std::fs::read_to_string(&path).expect("a config");
    // One opened too late, on a service left since, is not this account's.
    app.update(Action::SessionOpened(sample_session()));
    assert_eq!(written(), config);
    let session = opened(&app);
    app.update(Action::SessionOpened(session));
    assert_eq!(written(), config.replace("colin@example.org", "colin"));
    app.session = None;
    app.update(Action::BeginLogin);
    let screen = drawn(&mut app);
    assert!(screen.contains("Contacting Jellyfin…"), "{screen}");
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn a_kept_sign_in_that_cannot_be_resumed_asks_for_the_password() {
    let mut app = jellyfin_holding("https://jf.example.org", "https://jf.example.org");
    app.update(Action::BeginLogin);
    app.update(Action::AskPassword);
    assert!(
        matches!(&app.login, login::LoginState::Password { server, .. } if server == "https://jf.example.org"),
        "{:?}",
        app.login
    );
}

#[test]
fn a_server_moved_in_settings_offers_to_keep_the_password_it_was_signed_in_with() {
    // Sonora fills an empty password with the one it keeps for the user.
    let mut app = jellyfin_holding("https://old.example.org", "https://new.example.org");
    app.update(Action::BeginLogin);
    assert!(drawn(&mut app).contains(KEEP), "{}", drawn(&mut app));
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Connect(secret)) => {
            assert!(secret.0.is_empty());
            app.update(Action::Connect(secret));
        }
        other => panic!("Enter signs in with no password, got {other:?}"),
    }
    // Refused there: what is kept is not what the new address takes.
    let refused = Action::SignInFailed {
        sign_in: app.start_signing_in(),
        message: "Wrong username or password".into(),
    };
    app.update(refused);
    app.update(Action::BeginLogin);
    assert!(matches!(app.login, login::LoginState::Password { .. }));
    assert!(!drawn(&mut app).contains(KEEP));
    // Nor once the user is gone back to, and left as it was; but at an
    // address corrected since, it was refused by nobody.
    press_through(&mut app, KeyCode::BackTab);
    press_through(&mut app, KeyCode::Enter);
    let screen = drawn(&mut app);
    assert!(screen.contains("as colin"), "{screen}");
    assert!(!screen.contains(KEEP), "{screen}");
    let corrected = ".uk".chars().map(KeyCode::Char);
    for code in [KeyCode::BackTab; 2].into_iter().chain(corrected) {
        press_through(&mut app, code);
    }
    press_through(&mut app, KeyCode::Enter);
    let screen = drawn(&mut app);
    let server = "Connect to https://new.example.org.uk";
    assert!(screen.contains(server), "{screen}");
    assert!(screen.contains(KEEP), "{screen}");

    // Another user has a password of their own.
    let mut app = jellyfin_holding("https://old.example.org", "https://new.example.org");
    app.config.jellyfin.username = "sam".into();
    app.update(Action::BeginLogin);
    assert!(!drawn(&mut app).contains(KEEP));

    // Asked again on the same server, the kept one is what was refused.
    let mut app = jellyfin_holding("https://jf.example.org", "https://jf.example.org");
    app.update(Action::BeginLogin);
    app.update(Action::AskPassword);
    assert!(matches!(app.login, login::LoginState::Password { .. }));
    assert!(!drawn(&mut app).contains(KEEP));
}

#[test]
fn a_cover_put_aside_is_back_on_the_home_page_once_a_song_read_again_tells_what_signs_it() {
    let signed = |who: &str| format!("https://nd.test/rest/getCoverArt?u={who}&t={who}&s={who}");
    let mut app = signed_in(sidebar::Section::Music);
    app.home_feed = vec![crate::browse::HomeRow {
        heading: "Mixes".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![crate::shell::carousel::Card::new("Mix", "")],
        more: None,
        own_played: false,
        stations: false,
    }];
    let song = crate::domain::Track::sample("Song", "Someone", Duration::ZERO);
    let slug = app.session.as_ref().expect("a session").slug();
    app.queue.restore_history([crate::domain::Track {
        unsigned_cover: Some(signed("")),
        service: Some(slug.to_owned()),
        ..song.clone()
    }]);
    app.update(Action::CoverSigned(Box::new(crate::domain::Track {
        cover: Some(signed("me")),
        ..song
    })));
    let rows = app.home.rows.iter();
    let mut played = rows.filter(|row| row.heading == "Recently played");
    let card = &played.next().expect("the row").cards[0];
    assert_eq!(card.cover_url.as_deref(), Some(&*signed("me")));
}

#[test]
fn a_cover_put_aside_is_let_go_of_too_once_its_server_has_moved() {
    let blank = |at: &str| format!("{at}/rest/getCoverArt?u=&t=&s=&id=1");
    let servers = ["http://old.example.org", "https://new.example.org"];
    let mut app = App::default();
    app.config.subsonic.server = servers[1].into();
    app.queue.restore_history(servers.map(|at| {
        let mut song = crate::domain::Track::sample("Song", "Someone", Duration::ZERO);
        song.unsigned_cover = Some(blank(at));
        song
    }));
    app.update(Action::SessionOpened(sample_session()));
    let aside = app.queue.history().map(|song| song.unsigned_cover.clone());
    assert!(aside.eq([None, Some(blank(servers[1]))]));
}

#[test]
fn the_history_lets_go_of_the_covers_of_an_address_the_server_is_no_longer_at() {
    // A whole request, with what signs in to the account until its password
    // is changed: drawing the row sends it.
    let signed = "http://m.example.org/rest/getCoverArt?u=me&t=s3cret&s=salt&id=1";
    let streamed = "https://i.scdn.co/image/ab67616d0000b273";
    let on_disk = "file:///music/cover.jpg";
    let file = std::env::temp_dir().join(format!("moved-{}.json", std::process::id()));
    // Whether the first keeps its cover: read back at start, then signed in
    // with the config naming `server` and sonora keeping a sign-in to the
    // one at `kept`, at once or from another service.
    let keeps = |server: &str, kept: Option<&str>, switched: bool| {
        let played = [signed, streamed, on_disk].map(|cover| {
            let mut song = crate::domain::Track::sample("Song", "Someone", Duration::ZERO);
            song.cover = Some(cover.into());
            song
        });
        let cover_keys = crate::playback::CoverKeys::default();
        crate::playback::save_history(&file, played.iter(), &cover_keys);
        let read = crate::playback::load_history(&file, &cover_keys);
        let mut app = App {
            cover_keys,
            history_file: Some(file.clone()),
            subsonic_kept_at: kept.map(str::to_owned),
            ..App::default()
        };
        app.config.subsonic.server = server.into();
        app.queue.restore_history(read);
        // Out of the way, to see whether it is written again: another copy
        // of the app may have added to it since, and would lose that.
        std::fs::remove_file(&file).expect("the file");
        if switched {
            app.update(Action::SwitchProvider);
        }
        app.update(Action::SessionOpened(sample_session()));
        let covers: Vec<_> = app.queue.history().map(|song| song.cover.clone()).collect();
        assert_eq!(covers.len(), 3, "{server:?}: every song is still listed");
        assert_eq!(covers[1].as_deref(), Some(streamed), "{server:?}");
        assert_eq!(covers[2].as_deref(), Some(on_disk), "{server:?}");
        let saved = std::fs::read_to_string(&file).ok();
        let shown = covers[0].is_some();
        // Written without that cover, or not at all.
        let named = saved.map(|saved| saved.contains("m.example.org"));
        assert_eq!(named, (!shown).then_some(false), "{server:?}: on disk");
        shown
    };
    for (server, kept, stays) in [
        ("http://m.example.org", None, true),
        ("m.example.org/", None, true),
        ("https://m.example.org", None, false),
        ("http://new.example.org", None, false),
        ("https://m.example.org", Some("http://m.example.org"), false),
        // Without the scheme it says nothing of a move to https, made in
        // the Sonora app.
        ("m.example.org", Some("http://m.example.org"), true),
        ("m.example.org", Some("https://m.example.org"), false),
        // The config names none: signed in to in the Sonora app, or not a
        // server the listener has any more.
        ("", Some("http://m.example.org"), true),
        ("", Some("https://m.example.org"), false),
        ("", None, false),
    ] {
        for switched in [false, true] {
            let shown = keeps(server, kept, switched);
            assert_eq!(shown, stays, "{server:?}, {kept:?}, {switched}");
        }
    }
    let _ = std::fs::remove_file(&file);
}

#[test]
fn an_empty_password_is_sent_for_a_server_that_takes_none() {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
    app.config.jellyfin.server = "https://jf.example.org".into();
    app.config.jellyfin.username = "colin".into();
    app.update(Action::BeginLogin);
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Connect(secret)) => assert!(secret.0.is_empty()),
        other => panic!("Enter signs in with no password, got {other:?}"),
    }
}

#[test]
fn enter_with_no_user_signs_in_to_jellyfin_by_quick_connect() {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
    app.config.jellyfin.server = "https://jf.example.org".into();
    app.update(Action::BeginLogin);
    assert!(drawn(&mut app).contains("Leave it empty to sign in by Quick Connect"));
    match key(&mut app, KeyCode::Enter).and_then(|typed| app.update(typed)) {
        Some(Action::Connect(secret)) => {
            assert!(secret.0.is_empty());
            app.update(Action::Connect(secret));
        }
        other => panic!("Enter with no user starts Quick Connect, got {other:?}"),
    }
    // The prompt is taken down: a second Enter would start a second one.
    assert!(drawn(&mut app).contains("Signing in…"));
    assert!(key(&mut app, KeyCode::Enter).is_none());

    // Subsonic has no Quick Connect: its user is still asked for.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Subsonic;
    app.config.subsonic.server = "https://music.example.org".into();
    app.update(Action::BeginLogin);
    assert!(!drawn(&mut app).contains("Quick Connect"));
    assert!(key(&mut app, KeyCode::Enter).is_none());
    assert!(drawn(&mut app).contains("Which user on it?"));
}

#[test]
fn a_jellyfin_user_emptied_on_the_sign_in_screen_is_taken_out_of_the_file_too() {
    // Left there, the next start would ask for that user's password again.
    let account = "server = \"https://jf.example.org\"\nusername = \"colin\"\n";
    let config = format!("[provider]\nkind = \"jellyfin\"\n\n[jellyfin]\n{account}");
    let (mut app, path) = on_the_volume_of(&config);
    app.session = None;
    app.update(Action::BeginLogin);
    let erased = "colin".chars().map(|_| KeyCode::Backspace);
    for code in [KeyCode::BackTab].into_iter().chain(erased) {
        press_through(&mut app, code);
    }
    press_through(&mut app, KeyCode::Enter);
    let written = std::fs::read_to_string(&path).expect("a config");
    assert!(written.contains("jf.example.org"), "{written}");
    assert!(!written.contains("colin"), "{written}");

    // With none named there is nothing to write, nor to say of a file that
    // could not be written.
    std::fs::write(&path, "[jellyfin\n").expect("edited");
    app.update(Action::BeginLogin);
    press_through(&mut app, KeyCode::Enter);
    assert!(drawn(&mut app).contains("Signing in…"));
    assert!(app.held.is_empty(), "{:?}", app.held);
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn a_session_opened_elsewhere_is_readied_like_a_login() {
    let mut app = App::default();
    let next = app.update(Action::SessionOpened(sample_session()));
    assert!(matches!(next, Some(Action::SessionReady)));
    assert!(app.session.is_some());
}

#[test]
fn without_a_session_an_error_routes_to_the_login_modal() {
    // status is drawn under the full-screen login modal and is invisible
    // there; the message must go somewhere the user can actually see it.
    let mut app = App::default();
    assert!(app.session.is_none());

    app.update(Action::Error("network unreachable".into()));

    assert!(
        app.status.is_none(),
        "status is painted over and must stay empty"
    );
    match app.login {
        login::LoginState::Failed(ref msg) => assert_eq!(msg, "network unreachable"),
        other => panic!("expected LoginState::Failed, got {other:?}"),
    }
}

#[test]
fn an_error_from_elsewhere_leaves_the_password_being_typed_and_the_code_to_confirm() {
    // A request of the service just left can fail while the next is signed
    // in to. Taken for that sign-in's own failure, it took the prompt down:
    // the rest of a password was then read as keys, and a q in it quit.
    let late = || Action::Error("tidal timed out".into());
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Subsonic;
    app.config.subsonic.server = "music.example.org".into();
    app.config.subsonic.username = "colin".into();
    app.update(Action::BeginLogin);
    key(&mut app, KeyCode::Char('a'));
    app.update(late());
    let typed = key(&mut app, KeyCode::Char('q'));
    assert!(typed.is_none(), "{typed:?}");
    let text = drawn(&mut app);
    assert!(text.contains("password: \u{2022}\u{2022}"), "{text}");
    assert!(!text.contains("tidal timed out"), "{text}");

    let mut app = App::default();
    let code = music::SignInPrompt::Code {
        code: "ABCDE".into(),
        url: "https://link.tidal.com/ABCDE".into(),
    };
    prompted(&mut app, code);
    app.update(late());
    let text = drawn(&mut app);
    assert!(text.contains("code: ABCDE"), "{text}");
}

#[test]
fn with_a_session_an_error_still_routes_to_the_status_bar() {
    let mut app = App {
        session: Some(sample_session()),
        ..App::default()
    };

    app.update(Action::Error("playback failed".into()));

    assert_eq!(app.status.as_deref(), Some("playback failed"));
    assert!(
        matches!(app.login, login::LoginState::Idle),
        "an in-session error must not disturb login state"
    );
}

#[test]
fn an_error_is_shown_without_the_token_in_its_address() {
    let mut app = App {
        session: Some(sample_session()),
        ..App::default()
    };

    app.update(Action::Error(
        "error sending request for url (https://api.example/v1/me?token=s3cret)".into(),
    ));

    assert_eq!(
        app.status.as_deref(),
        Some("error sending request for url (https://api.example/v1/me?<redacted>)")
    );
}

#[test]
fn the_cookie_prompt_opens_the_sign_in_window_and_closing_it_leaves_the_paste_box() {
    // The service wants cookies: its own sign-in page opens in a window
    // at once, with no key to press. Closing the window brings the paste
    // box up instead; Enter on it, empty, opens the window again.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Deezer;

    assert!(matches!(
        prompted(&mut app, music::SignInPrompt::Secret),
        Some(Action::OpenSignInWindow)
    ));
    app.update(Action::OpenSignInWindow);
    assert!(
        matches!(&app.login, login::LoginState::Busy(m) if m.contains("window")),
        "{:?}",
        app.login
    );
    assert!(
        key(&mut app, KeyCode::Enter).is_none(),
        "Enter while the window is up opens no second one"
    );

    app.update(Action::PasteCookies(None));
    assert!(matches!(app.login, login::LoginState::Secret { .. }));
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::OpenSignInWindow)
    ));
}

#[test]
fn behind_a_proxy_the_cookie_prompt_goes_to_the_paste_box_and_opens_no_window() {
    // The window is the system's web view, which the proxy of `[network]`
    // does not reach: opened unasked, it would leave directly. Enter on the
    // empty box still opens it, for whoever wants it anyway.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Deezer;
    app.config.network.proxy = " socks5h://127.0.0.1:1080 ".into();

    assert!(prompted(&mut app, music::SignInPrompt::Secret).is_none());
    assert!(matches!(app.login, login::LoginState::Secret { .. }));
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::OpenSignInWindow)
    ));

    // Blank is no proxy: the window opens as it does without the key.
    app.config.network.proxy = "  ".into();
    assert!(matches!(
        prompted(&mut app, music::SignInPrompt::Secret),
        Some(Action::OpenSignInWindow)
    ));
}

#[test]
fn a_cookie_sign_in_takes_what_is_pasted_and_sends_it_as_the_answer() {
    // Deezer, Apple and YouTube want the cookies of a signed-in tab.
    // Enter contacts the service; its Secret prompt opens the box;
    // every key after that is part of the paste -- `q` included --
    // until Enter sends it and the box is taken down.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Deezer;

    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::BeginLogin)
    ));
    app.update(Action::BeginLogin);
    assert!(
        matches!(app.login, login::LoginState::Busy(_)),
        "{:?}",
        app.login
    );
    assert!(
        key(&mut app, KeyCode::Enter).is_none(),
        "Enter while the service is contacted does not start a second sign-in"
    );

    app.update(Action::PasteCookies(None));
    assert!(matches!(app.login, login::LoginState::Secret { .. }));
    for c in ['a', 'r', 'l', '=', 'q'] {
        assert!(
            key(&mut app, KeyCode::Char(c)).is_none(),
            "{c} is typed, not bound"
        );
    }
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Answer(text)) => assert_eq!(text, "arl=q"),
        other => panic!("Enter sends the cookies, got {other:?}"),
    }
    app.update(Action::Answer("arl=q".into()));
    assert!(
        matches!(app.login, login::LoginState::Busy(_)),
        "{:?}",
        app.login
    );
}

#[test]
fn a_tab_inside_pasted_cookies_does_not_leave_for_the_next_service() {
    // A paste comes in as key presses, and a cookie copied out of a table has
    // a tab between its name and its value: the rest of it would be typed on
    // the next service's screen, where q quits.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Deezer;
    app.update(Action::PasteCookies(None));
    let text = drawn(&mut app);
    let named = "Tab with nothing pasted changes service.";
    assert!(text.contains(named), "{text}");
    let tab = key(&mut app, KeyCode::Tab);
    assert!(matches!(tab, Some(Action::NextService)), "{tab:?}");

    for c in "Cookie\tarl=q".chars() {
        let code = match c {
            '\t' => KeyCode::Tab,
            c => KeyCode::Char(c),
        };
        let taken = key(&mut app, code);
        assert!(taken.is_none(), "{code:?}: {taken:?}");
    }
    let text = drawn(&mut app);
    assert!(text.contains("cookies: 11 characters"), "{text}");
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Answer(text)) => assert_eq!(text, "Cookiearl=q"),
        other => panic!("Enter sends the cookies, got {other:?}"),
    }
}

#[test]
fn plex_s_sign_in_page_is_opened_in_the_browser_and_shown_while_it_waits() {
    // Plex hands its page to the app to open, where the other services
    // open theirs themselves: the app has to, or the sign-in waits on a
    // page nobody sees.
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Plex;
    let page = "https://app.plex.tv/auth#?clientID=abc&code=xyz";
    let asked = prompted(&mut app, music::SignInPrompt::Window(page.into()));
    assert!(
        matches!(&asked, Some(Action::OpenInBrowser(url)) if url == page),
        "{asked:?}"
    );
    let text = drawn(&mut app);
    assert!(text.contains("app.plex.tv"), "{text}");
    assert!(text.contains("opening it now"), "{text}");
    assert!(key(&mut app, KeyCode::Enter).is_none(), "nothing but wait");

    // A page the service opens itself is not opened a second time, and
    // is said to be opening.
    let asked = prompted(&mut app, music::SignInPrompt::Url(page.into()));
    assert!(asked.is_none(), "{asked:?}");
    assert!(drawn(&mut app).contains("opening it now"));

    // Behind a proxy, which the browser does not go through, it is shown
    // and not opened, and the screen says to open it rather than that it
    // is opening.
    let mut app = App::default();
    app.config.network.proxy = "socks5h://127.0.0.1:1080".into();
    let asked = prompted(&mut app, music::SignInPrompt::Window(page.into()));
    assert!(asked.is_none(), "{asked:?}");
    let text = drawn(&mut app);
    assert!(text.contains("app.plex.tv"), "{text}");
    assert!(text.contains("Open this address in a browser"), "{text}");
    assert!(text.contains("Waiting for authorisation"), "{text}");
    assert!(!text.contains("opening it now"), "{text}");
    assert!(!text.contains("Waiting for the browser"), "{text}");
}

#[test]
fn plex_s_sign_in_page_is_drawn_so_that_a_drag_across_it_copies_the_address_alone() {
    // Behind a proxy, copying the address is the only way to the page.
    let page = "https://app.plex.tv/auth#?clientID=3f9c2a1b7e4d4c0a9b8e6f5d2c1a0b9e\
                &code=8x7y6z5w4v3u2t1s0r9q8p7o6&context%5Bdevice%5D%5Bproduct%5D=Sonora";
    // At 120 columns the address takes two rows, the second ending before
    // the rule between the panes, which must not show beside it.
    let buffer = plex_page_drawn_behind_a_proxy(page, 120);
    let text = geometry::text(&buffer);
    let rows: Vec<&str> = text.lines().collect();
    let at = rows
        .iter()
        .position(|row| row.starts_with("https://"))
        .expect(&text);
    // A drag from its first character to its last takes every cell
    // between, row after row, and one over its rows takes them whole:
    // nothing but the address may sit in them.
    let copied: String = rows[at..at + 2].iter().map(|row| row.trim_end()).collect();
    assert_eq!(copied, page, "{text}");
    // Right under the box that says to go to it, and drawn as a link.
    assert!(rows[at - 1].contains('╰'), "{text}");
    let first = &buffer[(0, at as u16)];
    assert!(first
        .modifier
        .contains(ratatui::style::Modifier::UNDERLINED));
}

#[test]
fn a_sign_in_address_narrower_than_the_screen_has_its_row_to_itself() {
    // A triple-click, or a drag over the row, copies the whole row.
    let page = "https://app.plex.tv/auth#?clientID=abc&code=xyz";
    let text = geometry::text(&plex_page_drawn_behind_a_proxy(page, 120));
    let row = text.lines().find(|row| row.contains(page)).expect(&text);
    assert_eq!(row.trim(), page, "{text}");
}

/// Plex's sign-in screen behind a proxy, `width` columns wide.
fn plex_page_drawn_behind_a_proxy(page: &str, width: u16) -> ratatui::buffer::Buffer {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Plex;
    app.config.network.proxy = "socks5h://127.0.0.1:1080".into();
    prompted(&mut app, music::SignInPrompt::Window(page.into()));
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    terminal.backend().buffer().clone()
}

#[test]
fn a_prompt_from_a_sign_in_that_was_left_is_dropped() {
    let page = "https://app.plex.tv/auth#?clientID=abc&code=xyz";
    let window = || music::SignInPrompt::Window(page.into());

    // Cancelled with its prompt on the way: nothing opens, and the screen
    // stays where Esc left it.
    let mut app = App::default();
    let left = app.start_signing_in();
    app.update(Action::CancelLogin);
    let asked = app.update(Action::LoginPrompt {
        sign_in: left,
        prompt: window(),
    });
    assert!(asked.is_none(), "{asked:?}");
    assert!(
        matches!(app.login, login::LoginState::Idle),
        "{:?}",
        app.login
    );

    // Nor is it taken for the sign-in that followed.
    let next = app.start_signing_in();
    app.login = login::LoginState::Busy("Contacting Local files…".into());
    let asked = app.update(Action::LoginPrompt {
        sign_in: left,
        prompt: window(),
    });
    assert!(asked.is_none(), "{asked:?}");
    assert!(
        matches!(app.login, login::LoginState::Busy(_)),
        "{:?}",
        app.login
    );
    let asked = app.update(Action::LoginPrompt {
        sign_in: next,
        prompt: window(),
    });
    assert!(asked.is_some(), "its own still is");
}

#[test]
fn a_sign_in_that_failed_says_so_and_one_that_was_left_does_not() {
    let failed = |sign_in, message: &str| Action::SignInFailed {
        sign_in,
        message: message.into(),
    };
    let mut app = App::default();
    let left = app.start_signing_in();
    app.update(Action::CancelLogin);
    app.update(failed(left, "cancelled"));
    let text = drawn(&mut app);
    assert!(text.contains("Press Enter to begin."), "{text}");

    // Nor is its failure taken for that of the one that followed, whose own
    // is shown, without the token in its address.
    let next = app.start_signing_in();
    app.login = login::LoginState::Busy("Contacting Spotify…".into());
    app.update(failed(left, "cancelled"));
    let text = drawn(&mut app);
    assert!(text.contains("Contacting Spotify…"), "{text}");
    app.update(failed(
        next,
        "no answer from https://api.example/v1?token=s3cret",
    ));
    let text = drawn(&mut app);
    assert!(text.contains("Sign-in failed"), "{text}");
    assert!(text.contains("no answer from"), "{text}");
    assert!(!text.contains("s3cret"), "{text}");
}

#[test]
fn a_link_prompt_waits_on_the_browser_and_a_guest_key_needs_a_guest_service() {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Spotify;
    prompted(
        &mut app,
        music::SignInPrompt::Url("https://accounts.spotify.com/authorize".into()),
    );
    assert!(matches!(app.login, login::LoginState::Url { .. }));
    assert!(
        key(&mut app, KeyCode::Enter).is_none(),
        "nothing to do but wait"
    );
    // Esc steps back to the start of the screen, as everywhere else;
    // it quit the app, which nothing else in it does.
    assert!(matches!(
        key(&mut app, KeyCode::Esc),
        Some(Action::CancelLogin)
    ));
    app.update(Action::CancelLogin);
    assert!(matches!(app.login, login::LoginState::Idle));
    assert!(
        matches!(key(&mut app, KeyCode::Char('q')), Some(Action::Quit)),
        "q still quits"
    );

    // `g` is a guest sign-in only where the service has one.
    let mut app = App::default();
    let g = KeyCode::Char(App::GUEST_KEY);
    assert!(key(&mut app, g).is_none(), "TIDAL has no guest");
    app.provider = Some(std::sync::Arc::new(youtube::YouTubeProvider::new()));
    assert!(app.guest_allowed());
    assert!(matches!(key(&mut app, g), Some(Action::BeginGuest)));
    // The screen names `g`, so it stays `g` where the action it has once
    // signed in was moved.
    let binds = [("playlist_rules".to_string(), "$".to_string())].into();
    app.keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
    assert!(matches!(key(&mut app, g), Some(Action::BeginGuest)));
    assert!(key(&mut app, KeyCode::Char('$')).is_none());
    app.update(Action::BeginGuest);
    assert!(matches!(app.login, login::LoginState::Busy(_)));
}

#[test]
fn a_refused_account_sign_in_still_offers_the_guest_way_in() {
    let refused = |app: &mut App| {
        let sign_in = app.start_signing_in();
        let message = "cookies were not accepted; sign in to the browser first".into();
        app.update(Action::SignInFailed { sign_in, message });
        let text = drawn(app);
        assert!(text.contains("cookies were not accepted"), "{text}");
        assert!(text.contains("Enter to retry"), "{text}");
        text
    };
    let mut app = App {
        provider: Some(std::sync::Arc::new(youtube::YouTubeProvider::new())),
        ..App::default()
    };
    let text = refused(&mut app);
    assert!(text.contains("g to continue as a guest"), "{text}");
    let guest = key(&mut app, KeyCode::Char(App::GUEST_KEY));
    assert!(matches!(guest, Some(Action::BeginGuest)), "{guest:?}");

    // Named only where the service has one, which TIDAL does not.
    let text = refused(&mut App::default());
    assert!(!text.contains("guest"), "{text}");
}

/// Not on Windows, where sonora's folder is the user's own.
#[cfg(unix)]
#[test]
fn a_guest_signs_in_to_an_account_from_the_service_row_and_stays_one_from_another_service() {
    use crate::config::ProviderKind::{Tidal, Youtube};
    use music::MusicProvider;
    // What `g` leaves on the disk, which no other test reads.
    let kept = music::credentials::dir("youtube").join(music::credentials::FILE);
    music::credentials::write(&kept, br#"{"kind":"guest"}"#).expect("kept");
    let guest = std::sync::Arc::new(youtube::YouTubeProvider::new());
    assert!(guest.stored_guest());

    // It said "already on YouTube Music", and no other key asked for one.
    let mut app = signed_in(sidebar::Section::Settings);
    app.config.provider.kind = Youtube;
    app.provider = Some(guest);
    go_to_setting(&mut app, settings::Setting::Service);
    for code in [KeyCode::Char('l'), KeyCode::Char('h')] {
        press(&mut app, code);
    }
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Enter to sign in to an account"),
        "{screen}"
    );
    let enter = key(&mut app, KeyCode::Enter).and_then(|a| app.update(a));
    assert!(matches!(enter, Some(Action::SwitchProvider)), "{enter:?}");
    let next = app.update(Action::SwitchProvider);
    assert!(matches!(next, Some(Action::BeginLogin)), "{next:?}");

    // Back from another service, nothing is asked.
    let mut app = signed_in(sidebar::Section::Settings);
    app.config.provider.kind = Tidal;
    app.settings.service = Some(Youtube);
    go_to_setting(&mut app, settings::Setting::Service);
    let enter = key(&mut app, KeyCode::Enter).and_then(|a| app.update(a));
    let next = enter.and_then(|a| app.update(a)).expect("the guest again");
    app.update(next);
    let screen = drawn(&mut app);
    assert!(screen.contains("Continuing as a guest"), "{screen}");
    music::credentials::remove(&kept);
}

#[test]
fn a_protected_service_opened_over_new_releases_reads_them_once_the_module_is_looked_for() {
    let mut app = signed_in(sidebar::Section::Releases);
    app.provider = Some(std::sync::Arc::new(apple::AppleProvider::new()));
    assert!(matches!(
        app.update(Action::SessionReady),
        Some(Action::LookForCdm)
    ));
    let read = app.update(Action::CdmFound(None));
    assert!(
        matches!(read, Some(Action::LoadReleases { of: None, .. })),
        "{read:?}"
    );
    // Being read already when it is found, by going to the entry: not
    // read again.
    let mut app = signed_in(sidebar::Section::Releases);
    app.provider = Some(std::sync::Arc::new(apple::AppleProvider::new()));
    app.update(Action::SessionReady);
    assert!(app.read_releases(6, None).is_some());
    assert!(app.update(Action::CdmFound(None)).is_none());
}

#[test]
fn a_protected_service_asks_for_the_module_and_the_keys_answer_it() {
    // Apple Music's streams are encrypted and need Widevine; a Jellyfin
    // server's are not, so the machine is never searched for it.
    let mut app = signed_in(sidebar::Section::Tracks);
    let at = "https://jf.example.org";
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at }));
    let searched = app.update(Action::SessionReady);
    assert!(searched.is_none(), "{searched:?}");
    assert_eq!(app.cdm, drmview::Cdm::Unneeded);

    app.provider = Some(std::sync::Arc::new(apple::AppleProvider::new()));
    assert!(matches!(
        app.update(Action::SessionReady),
        Some(Action::LookForCdm)
    ));
    assert_eq!(app.cdm, drmview::Cdm::Looking);
    assert!(
        app.update(Action::SessionReady).is_none(),
        "searched once a run"
    );

    app.take_repaint();
    app.update(Action::CdmFound(None));
    assert_eq!(app.cdm, drmview::Cdm::Wanted);
    assert_eq!(
        app.take_repaint(),
        Repaint::Wipe,
        "every cover goes as the question comes up"
    );
    assert!(
        key(&mut app, KeyCode::Char('q')).is_none(),
        "the question takes every key"
    );
    // Spelt as a constant: the help's scan reads every `Char('x')` in
    // this file as a binding, and this one is the modal's own.
    const YES: char = 'y';
    let asked = key(&mut app, KeyCode::Char(YES)).and_then(|a| app.update(a));
    assert!(matches!(asked, Some(Action::DownloadCdm)), "got {asked:?}");
    assert_eq!(app.cdm, drmview::Cdm::Offering);

    app.take_repaint();
    app.update(Action::CdmOffered {
        version: "4.10".into(),
        license: "terms".into(),
    });
    assert_eq!(
        app.take_repaint(),
        Repaint::Wipe,
        "every cover goes as the terms come up"
    );
    assert!(app.cdm.asking());
    assert!(matches!(
        key(&mut app, KeyCode::Char('n')),
        Some(Action::AnswerCdm(false))
    ));
    app.update(Action::AnswerCdm(false));
    assert_eq!(app.cdm, drmview::Cdm::Declined);
    assert!(!app.cdm.shown(), "and the screen is clear again");
    // SoundCloud asks too, for its label releases alone.
    let text = drawn(&mut app);
    assert!(text.contains("encrypted tracks will not play"), "{text}");
    assert!(!text.contains("this service will not play"), "{text}");

    let mut app = signed_in(sidebar::Section::Tracks);
    app.cdm = drmview::Cdm::Looking;
    app.update(Action::CdmFound(Some(music::drm::Origin::Installed)));
    assert_eq!(app.cdm, drmview::Cdm::Ready(music::drm::Origin::Installed));
    assert!(app.status.as_deref().unwrap_or("").contains("browser"));

    // A download that finished says where the module came from, and one that
    // failed says why and leaves it missing; both clear the offer off the
    // covers.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.cdm = drmview::Cdm::Installing;
    app.update(Action::CdmReady(music::drm::Origin::Fetched));
    assert_eq!(app.cdm, drmview::Cdm::Ready(music::drm::Origin::Fetched));
    assert!(app.status.as_deref().unwrap_or("").contains("from Google"));
    assert_eq!(app.take_repaint(), Repaint::Wipe);

    app.update(Action::CdmFailed("the download broke off".into()));
    assert_eq!(app.cdm, drmview::Cdm::Missing);
    assert_eq!(app.status.as_deref(), Some("the download broke off"));
    assert_eq!(app.take_repaint(), Repaint::Wipe);
}

#[test]
fn enter_on_the_service_in_use_offers_again_the_module_said_no_to_or_not_downloaded() {
    let apple = std::sync::Arc::new(apple::AppleProvider::new());
    for without in [
        Action::AnswerCdm(false),
        Action::CdmFailed("no answer".into()),
    ] {
        let what = format!("{without:?}");
        let mut app = signed_in(sidebar::Section::Settings);
        app.config.provider.kind = crate::config::ProviderKind::Apple;
        app.provider = Some(apple.clone());
        app.session = Some(opened(&app));
        app.update(Action::SessionReady);
        app.update(Action::CdmFound(None));
        app.update(without);
        let offer = "It can be downloaded from Google's update service";
        assert!(!drawn(&mut app).contains(offer), "{what}");
        let enter = key(&mut app, KeyCode::Enter).and_then(|a| app.update(a));
        assert!(matches!(enter, Some(Action::LookForCdm)), "{enter:?}");
        app.update(Action::CdmFound(None));
        let screen = drawn(&mut app);
        assert!(screen.contains(offer), "{what}: {screen}");
    }
}

#[test]
fn the_terms_scroll_no_further_than_their_last_line() {
    // `j` held past them left an empty box, the line that names y and n
    // gone with them, and `k` had to be pressed as many times to come back.
    let mut app = signed_in(sidebar::Section::Tracks);
    let terms: Vec<String> = (0..40).map(|n| format!("line {n}")).collect();
    app.cdm = drmview::Cdm::Offering;
    app.update(Action::CdmOffered {
        version: "4.10".into(),
        license: terms.join("\n"),
    });
    for _ in 0..200 {
        press(&mut app, KeyCode::Char('j'));
    }
    let end = drawn(&mut app);
    assert!(
        end.contains("line 39") && end.contains("accept and install"),
        "{end}"
    );
    assert!(!end.contains("line 15"), "scrolled to their end:\n{end}");
    press(&mut app, KeyCode::Char('k'));
    let up = drawn(&mut app);
    assert!(up.contains("line 15"), "one line up at once:\n{up}");
}

#[test]
fn word_of_widevine_for_a_service_since_left_is_not_taken_for_the_next_one_s() {
    // On its way as the listener switched. The terms came up over the next
    // service, where a yes installed nothing and "Installing" stayed up for
    // good; a failure kept the next one from looking for the module.
    for said in [
        Action::CdmFound(None),
        Action::CdmOffered {
            version: "4.10".into(),
            license: "terms".into(),
        },
        Action::CdmFailed("no answer".into()),
    ] {
        let what = format!("{said:?}");
        let mut app = signed_in(sidebar::Section::Tracks);
        app.provider = Some(std::sync::Arc::new(soundcloud::SoundCloudProvider::new()));
        app.update(Action::SessionReady);
        // As on Linux: elsewhere SoundCloud refuses the app with or without
        // the module, which is not looked for.
        app.cdm = drmview::Cdm::Looking;
        app.config.provider.kind = crate::config::ProviderKind::Apple;
        app.update(Action::SwitchProvider);
        app.update(said);
        app.update(Action::SessionOpened(sample_session()));
        let text = drawn(&mut app);
        assert!(!text.contains("Widevine"), "{what}: {text}");
        let next = app.update(Action::SessionReady);
        assert!(matches!(next, Some(Action::LookForCdm)), "{what}: {next:?}");
    }
}

#[test]
fn the_service_row_picks_a_service_and_enter_switches_to_it() {
    let mut app = signed_in(sidebar::Section::Settings);
    app.config_path = None;
    assert_eq!(
        app.settings.current(),
        settings::Setting::Service,
        "the first row"
    );
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Song",
        "A",
        std::time::Duration::from_secs(1),
    ));
    app.tracks = some_tracks(&["One"]);

    // Picking changes the row and nothing else yet. There is nothing above
    // it to leave it for.
    app.update(Action::CarouselNext);
    press(&mut app, KeyCode::Char('k'));
    let row = setting_drawn(&mut app, "Service");
    assert!(row.contains("Spotify  (Enter to switch)"), "{row}");
    app.update(Action::CarouselPrevious);
    let row = setting_drawn(&mut app, "Service");
    assert!(row.contains("TIDAL") && !row.contains("(Enter"), "{row}");
    app.update(Action::CarouselNext);
    assert_eq!(app.config.provider.kind, crate::config::ProviderKind::Tidal);
    assert!(app.session.is_some(), "still signed in to the old one");
    assert!(app.status.as_deref().unwrap_or("").contains("Spotify"));

    // Enter is the switch: the session, the lists and the bar go, the
    // config stays, and the new service is asked to sign in.
    let next = app.update(Action::ActivateSelection);
    assert!(matches!(next, Some(Action::SwitchProvider)), "got {next:?}");
    // Stamped a few opens on the old service.
    app.requests = 7;
    let kept = std::env::temp_dir().join(format!("switch-{}.json", std::process::id()));
    app.state.cards = crate::state::CardLayout::List;
    app.state_path = Some(kept.clone());
    app.scrobble_file = Some(kept.clone());
    app.linking = vec!["librefm"];
    app.link_refusals = vec!["maloja is down".into()];
    let next = app.update(Action::SwitchProvider);
    assert_eq!(
        (app.state.cards, app.state_path.as_ref()),
        (crate::state::CardLayout::List, Some(&kept)),
        "how the views were left is the app's, not the service's"
    );
    let kept = (Some(kept), vec!["librefm"], vec!["maloja is down".into()]);
    let scrobblers = (app.scrobble_file, app.linking, app.link_refusals);
    assert_eq!(scrobblers, kept, "and so are the scrobblers");
    assert!(
        app.requests >= 7,
        "the request counter survives the switch: the loop drops any open stamped below what it last fetched"
    );
    assert!(matches!(next, Some(Action::BeginLogin)), "got {next:?}");
    assert!(app.session.is_none());
    assert!(app.tracks.is_empty());
    assert!(app.now_playing.track.is_none());
    assert_eq!(
        app.config.provider.kind,
        crate::config::ProviderKind::Spotify
    );
    assert_eq!(app.provider.as_ref().map(|p| p.name()), Some("Spotify"));
    assert_eq!(
        app.settings.current(),
        settings::Setting::Service,
        "the row keeps its place"
    );
}

#[test]
fn enter_on_the_service_in_use_leaves_the_music_and_the_queue_alone() {
    let tidal = std::sync::Arc::new(tidal::TidalProvider::new());
    let mut on_tidal = signed_in(sidebar::Section::Settings);
    on_tidal.session = Some(crate::catalogue::Session::sample_on(tidal));
    for (mut app, service) in [(on_tidal, "TIDAL"), (on_jellyfin(), "Jellyfin")] {
        app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two"]), 0);
        app.now_playing.track = app.queue.current().cloned();
        press_through(&mut app, KeyCode::Enter);
        let screen = drawn(&mut app);
        let said = format!("already on {service}");
        assert!(screen.contains(&said), "{screen}");
        assert!(screen.contains("One"), "still in the bar: {screen}");
        assert_eq!(app.queue.upcoming().map(|t| &*t.title), Some("Two"));
    }

    // A server moved in Settings is signed in to again from the same row.
    let mut app = on_jellyfin();
    let address = settings::Setting::ServerAddress(crate::config::Server::Jellyfin);
    retype(&mut app, address, "https://new.example.org");
    let screen = signed_in_again(&mut app);
    let asked = screen.contains("Connect to https://new.example.org");
    assert!(asked, "{screen}");
}

#[test]
fn shuffle_and_repeat_outlive_a_change_of_service_which_empties_the_queue() {
    // Another service, then the same one over another library or channel.
    for leave in [Action::SwitchProvider, Action::ReloadSession] {
        let left = format!("{leave:?}");
        let mut app = signed_in(sidebar::Section::Tracks);
        app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two"]), 0);
        press(&mut app, KeyCode::Char('z'));
        press(&mut app, KeyCode::Char('r'));
        app.update(leave);
        assert!(app.queue.is_empty(), "{left}");
        app.update(Action::SessionOpened(sample_session()));
        app.now_playing.track = some_tracks(&["Three"]).pop();
        assert_shuffle_and_repeat_lit(&mut app, &format!("after {left}"));
    }
}

#[test]
fn soundcloud_comes_after_deezer_on_the_service_row() {
    let mut app = signed_in(sidebar::Section::Settings);
    app.config_path = None;
    app.config.provider.kind = crate::config::ProviderKind::Deezer;
    app.update(Action::CarouselNext);
    let screen = drawn(&mut app);
    let row = screen.lines().find(|l| l.contains("Service")).unwrap_or("");
    assert!(row.contains("SoundCloud"), "the row names it: {row:?}");
}

#[test]
fn discord_is_sent_a_cover_only_where_anyone_can_fetch_it() {
    // A server's cover address signs in to it: shown on a profile, it
    // would let anyone in.
    let shown = |session| {
        let mut app = App {
            session: Some(session),
            ..App::default()
        };
        let (told, presence) = std::sync::mpsc::channel();
        app.presence = Some(told);
        let mut track =
            crate::domain::Track::sample("So What", "Miles Davis", Duration::from_secs(60));
        track.cover = Some("https://nd.test/rest/getCoverArt?u=me&t=token&s=salt".into());
        app.now_playing.track = Some(track);
        app.now_playing.playing = true;
        app.tell_presence();
        match presence.try_recv() {
            Ok(crate::presence::Presence::On(status)) => status.image,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(shown(sample_session()), None);
    let public = crate::catalogue::Session::sample_public(music::features::ServiceIds::Page);
    assert!(shown(public).is_some(), "a streaming service's cover goes");
}

#[test]
fn the_sound_server_calls_the_stream_after_the_song_playing() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let song = crate::domain::Track::sample("So What", "Miles Davis", Duration::from_secs(60));
    app.now_playing.track = Some(song);
    app.name_stream();
    let named = "sonora-tui · So What - Miles Davis";
    assert_eq!(app.stream_named.as_deref(), Some(named));
    let station = crate::domain::Track::sample("FIP", "", Duration::ZERO);
    app.now_playing.track = Some(station);
    app.name_stream();
    assert_eq!(app.stream_named.as_deref(), Some("sonora-tui · FIP"));
}

#[test]
fn the_equaliser_setting_reaches_the_shared_equaliser_at_once() {
    let mut app = signed_in(sidebar::Section::Settings);
    app.config_path = None;
    while app.settings.current() != settings::Setting::Equalizer {
        app.settings.next();
    }
    // From off, where the row starts, through every preset there is.
    for preset in music::equalizer::Preset::ALL {
        press(&mut app, KeyCode::Char('l'));
        let step = preset.id();
        assert!(app.equalizer.0.enabled(), "{step}");
        assert_eq!(*app.equalizer.0.curve(), preset.curve(), "{step}");
    }

    // And back round to off.
    press(&mut app, KeyCode::Char('l'));
    assert!(!app.equalizer.0.enabled());
    assert_eq!(
        *app.equalizer.0.curve(),
        music::equalizer::Preset::Flat.curve(),
        "flat for next time"
    );
}

#[test]
fn a_follow_made_on_a_session_is_not_laid_over_the_next_ones_hearts() {
    // Another service, or the same one signed in again: what was made on
    // the session that ended is the listing's to say.
    for ended in [
        Action::SessionExpired,
        Action::SessionOpened(sample_session()),
    ] {
        let named = format!("{ended:?}");
        let mut app = signed_in(sidebar::Section::Profiles);
        app.update(Action::FollowChanged {
            what: Favourable::Artist("42".into()),
            name: "Daft Punk".into(),
            following: true,
        });
        app.update(ended);
        let followed = |app: &App| app.is_favourite(&Favourable::Artist("42".into()));
        assert!(!followed(&app), "after {named}, before any listing");
        // Asked for since, or it would be dropped as the last session's.
        app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
            artists: Some(Vec::new()),
            asked: sample_session().ask(),
            ..Default::default()
        }));
        assert!(!followed(&app), "after {named}, once listed");
    }
}

#[test]
fn a_reading_the_last_session_asked_for_lands_on_nothing() {
    // Apple Music's walks can still be under way when Jellyfin opens.
    for ended in [
        Action::SessionExpired,
        Action::SessionOpened(sample_session()),
    ] {
        let named = format!("{ended:?}");
        let mut app = signed_in(sidebar::Section::Tracks);
        let asked = sample_session().ask();
        app.update(ended);
        app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
            artists: Some(vec![("42".into(), None)]),
            asked,
            ..Default::default()
        }));
        app.update(Action::TracksLoaded {
            tracks: some_tracks(&["Gone"]),
            favourites: None,
            asked,
        });
        assert!(
            !app.is_favourite(&Favourable::Artist("42".into())),
            "after {named}"
        );
        assert!(app.tracks.is_empty(), "after {named}");
    }
}

/// A Last.fm that files what it is sent, or refuses it while told to.
#[derive(Default)]
struct Taker {
    refusing: std::sync::atomic::AtomicBool,
    filed: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl scrobbling::Service for Taker {
    fn id(&self) -> &'static str {
        "lastfm"
    }

    fn link(&self) -> scrobbling::Link {
        scrobbling::Link::Token
    }

    async fn connect(&self, _: scrobbling::Secret) -> anyhow::Result<scrobbling::Account> {
        Ok(scrobbling::Account::default())
    }

    async fn now_playing(
        &self,
        _: &scrobbling::Account,
        _: &scrobbling::Play,
        _: std::time::Duration,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    async fn scrobble(
        &self,
        _: &scrobbling::Account,
        plays: &[scrobbling::Play],
    ) -> anyhow::Result<()> {
        if self.refusing.load(std::sync::atomic::Ordering::Relaxed) {
            anyhow::bail!("offline");
        }
        let titles = plays.iter().map(|p| p.title.clone());
        self.filed.lock().expect("filed").extend(titles);
        Ok(())
    }
}

/// `title` heard to its end, for the loop to send.
fn play_out(app: &mut App, title: &str) {
    let length = std::time::Duration::from_secs(200);
    let track = crate::domain::Track::sample(title, "Someone", length);
    let listen = crate::scrobble::Listen::of(&track, None, std::time::SystemTime::UNIX_EPOCH);
    let play = listen.scrobbled(&app.config.scrobble).cloned();
    app.scrobble_outbox
        .finished
        .push(crate::scrobble::Listened {
            play: play.expect("a listen"),
            played: length,
            rule: scrobbling::Threshold::default(),
        });
}

/// What waits sent to the scrobblers, and what they answer heard, as the
/// loop does both.
fn send_listens(app: &mut App) {
    let sending = crate::scrobble::drain(&app.scrobblers, &mut app.scrobble_outbox);
    let answers = futures::executor::block_on(futures::future::join_all(sending));
    for (linked, answer) in answers.into_iter().flatten() {
        app.update(Action::ScrobblerAnswered(linked, answer));
    }
}

/// `linked` answers that it takes none of the listens.
fn refuse(app: &mut App, linked: &crate::scrobble::Linked, why: &str) {
    let answer = crate::scrobble::Answer::Refused(why.into());
    app.update(Action::ScrobblerAnswered(linked.clone(), answer));
}

/// Every message the status line shows from now on, each read to its end.
fn read_out(app: &mut App) -> Vec<String> {
    let mut said = Vec::new();
    while let Some(status) = app.status.clone().filter(|_| said.len() < 9) {
        said.push(status);
        app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(6));
        app.update(Action::Tick);
    }
    said
}

#[test]
fn a_scrobbler_that_refuses_the_listens_is_said_once_until_it_takes_one() {
    // A ListenBrainz account whose address was not verified refused every
    // listen for days under "scrobbling to ListenBrainz".
    use std::sync::atomic::Ordering::Relaxed;
    let taker = std::sync::Arc::new(Taker::default());
    taker.refusing.store(true, Relaxed);
    let mut app = signed_in(sidebar::Section::Music);
    app.scrobblers = vec![crate::scrobble::Linked {
        service: taker.clone(),
        account: scrobbling::Account::default(),
        enabled: true,
    }];
    let refused = "Last.fm refuses your listens, see Settings";
    play_out(&mut app, "One");
    send_listens(&mut app);
    let screen = drawn(&mut app);
    assert!(screen.contains(refused), "{screen}");
    assert_eq!(read_out(&mut app), [refused]);

    play_out(&mut app, "Two");
    send_listens(&mut app);
    assert_eq!(app.status, None, "not again with every track");

    // Nor with what another service answers.
    let down = Err("maloja is down".to_owned());
    app.update(Action::ScrobblerLinked("maloja", down));
    send_listens(&mut app);
    let said = "scrobbling to Last.fm; maloja is down";
    assert_eq!(read_out(&mut app), [said]);

    // Linked again, as with another token: what it answers now is news.
    let again = app.scrobblers.first().cloned();
    app.update(Action::ScrobblerLinked("lastfm", Ok(again)));
    send_listens(&mut app);
    assert_eq!(read_out(&mut app), ["scrobbling to Last.fm", refused]);

    taker.refusing.store(false, Relaxed);
    play_out(&mut app, "Three");
    send_listens(&mut app);
    assert_eq!(app.status, None, "nothing to say of a listen taken");
    taker.refusing.store(true, Relaxed);
    play_out(&mut app, "Four");
    send_listens(&mut app);
    assert_eq!(read_out(&mut app), [refused], "refusing anew");
}

#[test]
fn a_scrobbler_s_refusal_waits_for_what_the_status_line_says() {
    // Cut short, the word of a track taken out could not be taken back
    // with `u`, and the first of two refusals was never read.
    let (one, two) = (linked_with("lastfm", "a"), linked_with("maloja", "b"));
    let mut app = signed_in(sidebar::Section::Music);
    app.scrobblers = vec![one.clone(), two.clone()];
    app.say("One is out of Mix, u puts it back");
    refuse(&mut app, &one, "Invalid session key");
    refuse(&mut app, &two, "Invalid key");
    let refuses = |l: &crate::scrobble::Linked| {
        let label = l.label();
        format!("{label} refuses your listens, see Settings")
    };
    assert_eq!(
        read_out(&mut app),
        [
            "One is out of Mix, u puts it back".to_string(),
            refuses(&one),
            refuses(&two)
        ]
    );
}

#[test]
fn settings_says_why_a_scrobbler_refuses_the_listens_while_it_does() {
    let why = "The listens were rejected because your MetaBrainz account does \
               not have a verified email address.";
    let mut app = signed_in(sidebar::Section::Settings);
    // Both of the service's rows are in sight, and one says it.
    let last = settings::Setting::ListenbrainzServer;
    let at = settings::Setting::ALL.iter().position(|s| *s == last);
    app.settings.selected = at.expect("the row");
    let old = linked_with("listenbrainz", "old");
    app.scrobblers = vec![old.clone()];
    let told = |app: &mut App| drawn(app).matches("verified email address.").count();
    assert_eq!(told(&mut app), 0);
    refuse(&mut app, &old, why);
    assert_eq!(told(&mut app), 1, "whole, on one row: {}", drawn(&mut app));

    // Switched off, it is sent nothing to refuse.
    app.scrobblers[0].enabled = false;
    assert_eq!(told(&mut app), 0);
    read_out(&mut app);
    app.scrobble_outbox.send_waiting("listenbrainz");
    refuse(&mut app, &old, why);
    assert_eq!(app.status, None, "nor is a late answer worth a word");
    app.scrobblers[0].enabled = true;

    // An answer still on its way when another token was linked is not
    // that token's.
    let new = linked_with("listenbrainz", "new");
    let linked = Ok(Some(new.clone()));
    app.update(Action::ScrobblerLinked("listenbrainz", linked));
    assert_eq!(told(&mut app), 0);
    refuse(&mut app, &old, why);
    assert_eq!(told(&mut app), 0);
    refuse(&mut app, &new, why);
    assert_eq!(told(&mut app), 1);
    app.update(Action::ScrobblerAnswered(
        new,
        crate::scrobble::Answer::Took,
    ));
    assert_eq!(told(&mut app), 0);
}

#[test]
fn enter_on_the_last_fm_account_links_it_with_no_api_key() {
    let (mut app, path) = on_the_volume_of("");
    go_to_setting(&mut app, settings::Setting::LastfmLink);
    assert!(crate::scrobble::unlinked(&app.config.scrobble, &[]).is_empty());

    // The action is not carried out: the loop would open the browser.
    let asked = key(&mut app, KeyCode::Enter).and_then(|enter| app.update(enter));
    assert!(
        matches!(
            asked,
            Some(Action::SettingChanged(settings::Setting::LastfmLink))
        ),
        "{asked:?}"
    );
    assert_eq!(
        crate::scrobble::unlinked(&app.config.scrobble, &[]),
        ["lastfm"]
    );

    // Kept for the next start, with no key in it.
    let written = std::fs::read_to_string(&path).expect("a config");
    let read: crate::config::Config = toml::from_str(&written).expect("a config");
    assert_eq!(read.scrobble.lastfm, Some(Default::default()), "{written}");
    assert!(
        !written.contains("key") && !written.contains("secret"),
        "{written}"
    );

    // A key typed alone is kept as it is, and links nothing.
    app.config.scrobble.lastfm = Some(crate::config::ApiKeys {
        key: "k".into(),
        secret: String::new(),
    });
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.config.scrobble.lastfm.as_ref().map(|k| k.key.as_str()),
        Some("k")
    );
    assert!(crate::scrobble::unlinked(&app.config.scrobble, &[]).is_empty());

    // `x` forgets it, in the file too, and has the account dropped: the
    // next one may be someone else's, so it shares no favourite with it.
    use crate::config::LovedTracks::{Lastfm, Librefm};
    app.config.scrobble.favourites = [Lastfm, Librefm].into();
    let asked = key(&mut app, KeyCode::Char('x'));
    assert!(
        matches!(
            asked,
            Some(Action::SettingChanged(settings::Setting::LastfmLink))
        ),
        "{asked:?}"
    );
    assert_eq!(app.config.scrobble.lastfm, None);
    assert_eq!(app.config.scrobble.favourites, [Librefm].into());
    let written = std::fs::read_to_string(&path).expect("a config");
    assert!(!written.contains("lastfm"), "{written}");
    let again = key(&mut app, KeyCode::Char('x'));
    assert!(again.is_none(), "{again:?}");

    // A config that cannot be written sends no one to the browser: the
    // account approved would be dropped at the next start.
    std::fs::write(&path, "[scrobble\n").expect("a config broken by hand");
    let asked = key(&mut app, KeyCode::Enter).and_then(|enter| app.update(enter));
    assert!(asked.is_none(), "{asked:?}");
    assert_eq!(app.config.scrobble.lastfm, None);
    let _ = path.parent().map(std::fs::remove_dir_all);
}

#[test]
fn a_scrobbler_switched_back_on_is_sent_at_once_what_it_was_owed() {
    let taker = std::sync::Arc::new(Taker::default());
    taker
        .refusing
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let mut app = signed_in(sidebar::Section::Settings);
    while app.settings.current() != settings::Setting::LastfmLink {
        app.settings.next();
    }
    app.scrobblers = vec![crate::scrobble::Linked {
        service: taker.clone(),
        account: scrobbling::Account::default(),
        enabled: true,
    }];
    play_out(&mut app, "Owed");
    send_listens(&mut app);

    press(&mut app, KeyCode::Enter);
    taker
        .refusing
        .store(false, std::sync::atomic::Ordering::Relaxed);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.status.as_deref(), Some("scrobbling to Last.fm again"));
    send_listens(&mut app);
    assert_eq!(*taker.filed.lock().expect("filed"), ["Owed"]);
}

#[test]
fn y_and_n_answer_the_widevine_question_whatever_the_keymap_moved() {
    // The question shows its own letters; with quit bound to y, a y came
    // to it as q and answered nothing.
    let binds = [("quit".to_string(), "y".to_string())]
        .into_iter()
        .collect();
    let mut app = signed_in(sidebar::Section::Tracks);
    app.keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
    app.provider = Some(std::sync::Arc::new(apple::AppleProvider::new()));
    app.update(Action::SessionReady);
    app.update(Action::CdmFound(None));
    assert!(app.cdm.asking());
    const YES: char = 'y';
    let answered = key(&mut app, KeyCode::Char(YES));
    assert!(
        matches!(answered, Some(Action::AnswerCdm(true))),
        "{answered:?}"
    );
}

/// What the server said, as the link hands it on.
fn heard(said: serde_json::Value) -> crate::listening::link::Heard {
    crate::listening::link::Heard::said(serde_json::from_value(said).expect("a reply"))
}

/// Joined to the session `123456` on `provider`, hosting it or not, while
/// it plays `playing` from Spotify.
fn joined(hosting: bool, provider: &str, playing: Option<&str>) -> crate::listening::link::Heard {
    let track = |name: &str| {
        serde_json::json!({"id": "sp-1", "name": name, "playable": true, "provider": "spotify",
            "duration": {"secs": 200, "nanos": 0}})
    };
    let state = playing.map(|name| {
        serde_json::json!({"track": track(name), "upcoming": [], "playing": true,
            "position": 0, "at": crate::listening::link::now()})
    });
    let needs: &[&str] = match provider {
        "sample" => &["cross-provider"],
        _ => &[],
    };
    heard(serde_json::json!({
        "type": "joined", "code": "123456", "provider": provider, "needs": needs,
        "you": "me", "state": state,
        "members": [
            {"id": "me", "name": "Sam", "host": hosting, "provider": "sample"},
            {"id": "them", "name": "Kim", "host": !hosting, "provider": "spotify"},
        ],
    }))
}

fn in_session() -> App {
    App {
        session: Some(sample_session()),
        ..App::default()
    }
}

#[test]
fn a_reply_of_a_session_left_before_is_not_heard_and_one_of_this_one_is() {
    let mut app = in_session();
    let link = app.session_link;
    let late = joined(false, "sample", None);
    app.update(Action::SessionHeard {
        link: link + 1,
        heard: late,
    });
    assert!(app.listening.room().is_none());
    let heard = joined(false, "sample", None);
    app.update(Action::SessionHeard { link, heard });
    assert!(app.listening.room().is_some());
}

#[test]
fn while_a_song_is_looked_for_play_waits_and_only_the_host_may_move_on() {
    for hosting in [true, false] {
        let mut app = in_session();
        let heard = joined(hosting, "sample", Some("Gone"));
        let link = app.session_link;
        app.update(Action::SessionHeard { link, heard });
        let held = app.session_holds(&Action::TogglePause);
        assert_eq!(held.as_deref(), Some("Looking for Gone on your service"));
        let next = app.session_holds(&Action::QueueNext);
        assert_eq!(next.is_some(), !hosting, "hosting: {hosting}");
    }
}

#[test]
fn signed_in_to_another_service_than_the_session_s_own_leaves_it() {
    let mut app = in_session();
    let heard = joined(false, "spotify", None);
    let link = app.session_link;
    app.update(Action::SessionHeard { link, heard });
    assert!(app.listening.room().is_some());
    app.on_session_ready();
    assert!(app.listening.room().is_none());
}

#[test]
fn tab_passes_over_the_music_folders_in_a_session_which_enter_there_would_leave() {
    let mut app = in_session();
    let heard = joined(true, "sample", None);
    let link = app.session_link;
    app.update(Action::SessionHeard { link, heard });
    app.update(Action::SessionExpired);
    app.config.provider.kind = crate::config::ProviderKind::Plex;
    app.config.local.folders = vec!["~".into()];
    let next = app.update(Action::NextService);
    assert!(next.is_none(), "{next:?}");
    let text = drawn(&mut app);
    assert!(text.contains("Press Enter to begin."), "{text}");
    assert!(app.listening.room().is_some());
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::BeginLogin)
    ));
}

#[tokio::test(start_paused = true)]
async fn the_session_is_told_where_the_song_is_now_not_where_it_was_last_reported() {
    let mut app = in_session();
    app.now_playing.playing = true;
    app.now_playing.place(Duration::from_secs(10));
    tokio::time::advance(Duration::from_millis(30)).await;
    assert_eq!(app.session_here().position, Duration::from_millis(10_030));
}

#[test]
fn a_session_is_not_started_from_the_music_folders() {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Local;
    let local = crate::catalogue::provider_for(&app.config).expect("the folders");
    app.session = Some(crate::catalogue::Session::sample_on(local));
    app.update(Action::ToggleSession);
    key(&mut app, KeyCode::Enter);
    let said = "Sign in to a streaming service to start or join a Session.";
    assert_eq!(app.status.as_deref(), Some(said));
    assert!(!app.listening.active());
}

/// The app as it stands once it heard of v9.1.0.
fn told_of_a_release() -> App {
    let mut app = App {
        session: Some(sample_session()),
        ..App::default()
    };
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    app
}

#[cfg(not(windows))]
#[test]
fn a_newer_release_asks_to_update_and_y_quits_to_update_and_restart() {
    let mut app = told_of_a_release();
    let screen = drawn(&mut app);
    let now = concat!("You have ", env!("CARGO_PKG_VERSION"), ".");
    for said in [
        "sonora-tui v9.1.0 is out",
        now,
        "y  update and restart     n  not now",
    ] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    read_the_question(&mut app);
    press(&mut app, KeyCode::Char('y'));
    assert!(app.should_quit);
    assert_eq!(app.release, releaseview::Release::Accepted);
}

#[cfg(not(windows))]
#[test]
fn n_puts_the_release_question_away_and_the_app_carries_on() {
    let mut app = told_of_a_release();
    // The question takes the keys: n is its answer, not the app's binding.
    read_the_question(&mut app);
    press(&mut app, KeyCode::Char('n'));
    let screen = drawn(&mut app);
    assert!(!screen.contains("is out"), "{screen}");
    assert!(!app.should_quit);
    assert_eq!(app.release, releaseview::Release::Current);
}

/// The question about a release drawn, and up long enough to be read.
#[cfg(not(windows))]
fn read_the_question(app: &mut App) {
    app.take_repaint();
    let since = app.release_since.as_mut().expect("the question is up");
    *since -= std::time::Duration::from_secs(5);
}

/// One album, with a cover all black.
fn with_a_black_cover(app: &mut App) {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64));
    let picker = ratatui_image::picker::Picker::halfblocks();
    app.artwork = Some(artwork::Artwork::holding(picker, "u", image));
    app.albums = vec![crate::library::Album {
        id: "1".to_string(),
        title: "An Album".into(),
        artist: "An Artist".into(),
        artists: Vec::new(),
        year: None,
        cover: Some("u".into()),
        track_count: 1,
        explicit: false,
        released: None,
        added: None,
    }];
}

/// How many cells of the screen are of that cover.
fn black_cells(app: &mut App) -> usize {
    let black = ratatui::style::Color::Rgb(0, 0, 0);
    (cells(app).content.iter())
        .filter(|c| c.fg == black || c.bg == black)
        .count()
}

/// What is on a 110 by 30 terminal, cell by cell.
fn cells(app: &mut App) -> ratatui::buffer::Buffer {
    geometry::draw(110, 30, |f, _, _| draw(f, app))
}

#[cfg(not(windows))]
#[test]
fn the_release_question_stands_in_the_sign_in_box_s_place_over_the_whole_terminal() {
    // The columns of the box's top corners, on the row of its title.
    let corners = |screen: &str| -> (usize, usize) {
        let top = screen.lines().find(|row| row.contains("╭ sonora-tui "));
        let top: Vec<char> = top.unwrap_or_else(|| panic!("{screen}")).chars().collect();
        let at = |corner| top.iter().position(|c| *c == corner).unwrap();
        (at('╭'), at('╮'))
    };
    let sign_in = corners(&geometry::text(&cells(&mut App::default())));
    let asked = corners(&geometry::text(&cells(&mut told_of_a_release())));
    assert_eq!(asked, sign_in);
    assert_eq!(asked.0, 109 - asked.1, "as far from one edge as the other");
}

#[cfg(not(windows))]
#[test]
fn the_page_goes_dark_behind_the_release_question_and_comes_back_after() {
    let mut app = signed_in(sidebar::Section::Albums);
    with_a_black_cover(&mut app);
    let before = cells(&mut app);
    assert!(black_cells(&mut app) > 0, "a cover to hide");
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    let asked = cells(&mut app);
    let dark = app.palette.placeholder;
    // The sidebar, outside the box: still there, in the dark.
    assert!(geometry::text(&asked).contains("Collection"));
    let outside = (asked.content.iter())
        .filter(|c| c.symbol() != " " && c.fg == dark)
        .count();
    assert!(outside > 50, "{outside} cells in the dark");
    assert_eq!(asked[(0, 0)].bg, ratatui::style::Color::Reset);
    assert_eq!(
        black_cells(&mut app),
        0,
        "no picture is brighter than the question"
    );

    read_the_question(&mut app);
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(cells(&mut app), before);

    let mut artists = signed_in(sidebar::Section::Profiles);
    artists.artists = vec![crate::library::Artist {
        id: "1".to_string(),
        name: "An Artist".into(),
        picture: None,
        added: None,
    }];
    let blocks = |app: &mut App| geometry::text(&cells(app)).matches('█').count();
    assert!(blocks(&mut artists) > 0, "the shape of a missing picture");
    artists.update(Action::ReleaseOut("v9.1.0".to_string()));
    assert_eq!(blocks(&mut artists), 0);
}

#[cfg(not(windows))]
#[test]
fn the_screen_is_wiped_as_the_release_question_comes_and_goes() {
    // A cover drawn by an image protocol is a cell the diff skips: what
    // stood over one stayed there once the question was answered.
    let mut app = told_of_a_release();
    assert_eq!(app.take_repaint(), Repaint::Wipe, "as it comes");
    assert_eq!(app.take_repaint(), Repaint::None, "once");
    read_the_question(&mut app);
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(app.take_repaint(), Repaint::Wipe, "as it goes");
    assert_eq!(app.take_repaint(), Repaint::None, "once");
}

#[cfg(not(windows))]
#[test]
fn the_release_question_waits_for_what_is_being_typed() {
    // A password or a search with a y in it would have quit the app to
    // update it.
    let offered = |app: &mut App| {
        app.update(Action::ReleaseOut("v9.1.0".to_string()));
        assert!(!drawn(app).contains("is out"), "held back");
        press(app, KeyCode::Char('y'));
        assert!(!app.should_quit, "y is a letter");
        press(app, KeyCode::Esc);
        assert!(drawn(app).contains("is out"), "asked once it is done");
        read_the_question(app);
        press(app, KeyCode::Char('y'));
        assert!(app.should_quit, "and then y is the answer");
    };
    let mut signing_in = App {
        login: login::LoginState::Password {
            server: "music.test".into(),
            username: "me".into(),
            typed: login::Secret::default(),
            keeps: false,
        },
        ..App::default()
    };
    offered(&mut signing_in);
    let mut filtering = signed_in(sidebar::Section::Tracks);
    filtering.filtering = true;
    offered(&mut filtering);
    let mut station = signed_in(sidebar::Section::Settings);
    while station.settings.current() != settings::Setting::Proxy {
        station.settings.next();
    }
    press(&mut station, KeyCode::Enter);
    offered(&mut station);
}

pub(super) type Open = fn(&mut App);

/// Every box that takes the keyboard, and how it comes up.
pub(super) fn boxes() -> Vec<(&'static str, Open)> {
    vec![
        ("a smart playlist", |app| {
            let vocabulary = music::RuleVocabulary::NAVIDROME;
            app.smart_form = Some(smartedit::SmartForm::new(vocabulary));
        }),
        ("the tags", |app| {
            let (id, tags) = (crate::domain::TrackId("1".into()), Default::default());
            let file = "/music/one.flac".to_string();
            app.tag_form = Some(form::TagForm::tags(id, "One".into(), file, tags, false));
        }),
        ("a station", |app| {
            let draft = music::StationDraft::default();
            let heading = "A new station".to_string();
            app.station_form = Some(form::Form::new(None, heading, &form::STATION, draft));
        }),
        ("a playlist to add to", |app| {
            app.prompt = Some(playlistedit::Prompt::AddTo {
                what: playlistedit::Addable::Track(crate::domain::TrackId("1".into())),
                title: "One".into(),
                selected: 0,
                naming: None,
                filter: String::new(),
                typing: false,
            });
        }),
        ("an artist to open", |app| {
            let two = credits(&[("1", "One"), ("2", "Two")]);
            app.artist_pick = Some(artistpick::Pick::new(two));
        }),
        ("the libraries", |app| {
            let libraries = settings::Libraries {
                offered: Vec::new(),
                several: true,
                in_use: Vec::new(),
            };
            app.library_pick = Some(librarypick::Pick::new(&libraries));
        }),
        ("the channels", |app| {
            app.channel_pick = Some(channelpick::new(channels()));
        }),
        ("a session", |app| {
            app.session_box = Some(sessionview::SessionBox::new(&app.listening));
        }),
        ("Widevine", |app| app.cdm = drmview::Cdm::Wanted),
        ("a setting", |app| {
            app.setting_edit = Some(settings::Edit {
                setting: settings::Setting::Proxy,
                typed: String::new(),
            });
        }),
    ]
}

/// The boxes, and the panes that open over the page as they do.
pub(super) fn overlays() -> Vec<(&'static str, Open)> {
    let mut all = boxes();
    all.extend::<[(&str, Open); 3]>([
        ("the help", |app| app.showing_help = true),
        ("the lyrics", |app| app.lyrics.open = true),
        ("the comments", |app| app.comments.open = true),
    ]);
    all
}

#[test]
fn every_box_stands_in_the_middle_of_the_whole_terminal() {
    let mut all = overlays();
    all.extend::<[(&str, Open); 5]>([
        ("the sign-in", |app| app.session = None),
        ("Widevine on its way", |app| {
            app.cdm = drmview::Cdm::Offering
        }),
        ("Widevine's terms", |app| {
            app.cdm = drmview::Cdm::Offered {
                version: "1".into(),
                license: "a term\n".repeat(80),
                scroll: 0,
            };
        }),
        ("a playlist to name", |app| {
            app.prompt = Some(playlistedit::Prompt::NewPlaylist {
                name: String::new(),
                folders: false,
                within: None,
            });
        }),
        ("a release", |app| {
            app.release = releaseview::Release::Offered("v9.1.0".into());
        }),
    ]);
    let mut off = Vec::new();
    for (name, open) in all {
        let (width, height) = (131, 45);
        let drawn = |app: &mut App| geometry::draw(width, height, |f, _, _| draw(f, app));
        let mut app = signed_in(sidebar::Section::Tracks);
        let page = &drawn(&mut app);
        open(&mut app);
        let buf = &drawn(&mut app);
        let cells = || (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        // The page has a box too, the search's.
        let is = |symbol: &'static str| {
            move |at: &(u16, u16)| buf[*at].symbol() == symbol && page[*at].symbol() != symbol
        };
        // The outer ones, as a form has boxes of its own inside.
        let (left, top) = cells().find(is("╭")).expect(name);
        let (right, bottom) = cells().rfind(is("╯")).expect(name);
        // An odd cell left over goes after the box.
        let middle = |before: u16, after: u16| after.wrapping_sub(before) <= 1;
        // These two leave the bar of what is playing in sight.
        let over_the_bar = ["the lyrics", "the comments"].contains(&name);
        if !middle(left, width - 1 - right) || !(over_the_bar || middle(top, height - 1 - bottom)) {
            off.push(format!("{name}: {left},{top} to {right},{bottom}"));
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

#[test]
fn the_box_that_takes_the_keys_is_the_one_on_top() {
    // Under the comments, y accepted terms nobody could read.
    let panes: [(&str, Open); 3] = [
        ("the lyrics", |app| app.lyrics.open = true),
        ("the comments", |app| app.comments.open = true),
        ("the help", |app| app.showing_help = true),
    ];
    for (pane, open) in panes {
        let mut app = signed_in(sidebar::Section::Tracks);
        open(&mut app);
        app.cdm = drmview::Cdm::Wanted;
        assert!(drawn(&mut app).contains("y download   n not now"), "{pane}");
        // Each of the panes closes on Esc, so it tells which is asked first.
        let no = key(&mut app, KeyCode::Esc);
        assert!(
            matches!(no, Some(Action::AnswerCdm(false))),
            "{pane}: {no:?}"
        );
        // A box opened by an answer that came late is asked before both.
        let heading = "A new station".to_string();
        let draft = music::StationDraft::default();
        app.station_form = Some(form::Form::new(None, heading, &form::STATION, draft));
        assert!(drawn(&mut app).contains("A new station"), "{pane}");
        let closed = key(&mut app, KeyCode::Esc);
        assert!(closed.is_none(), "{pane}: {closed:?}");
        let screen = drawn(&mut app);
        assert!(
            !screen.contains("A new station") && screen.contains("y download   n not now"),
            "{pane}: {screen}"
        );
    }
}

#[test]
fn no_box_takes_a_letter_held_with_ctrl_for_the_letter() {
    // Typed where a box takes text, and elsewhere a way down, out or yes.
    let mut all = boxes();
    all.push(("the help", |app| app.showing_help = true));
    let mut took = Vec::new();
    for (name, open) in all {
        let mut app = signed_in(sidebar::Section::Tracks);
        open(&mut app);
        let before = drawn(&mut app);
        for c in "wjqy".chars() {
            let asked = super::picks::ctrl(&mut app, c);
            if asked.is_some() || drawn(&mut app) != before {
                took.push(format!("Ctrl-{c} in {name}"));
                break;
            }
        }
    }
    assert!(took.is_empty(), "{took:#?}");
}

#[cfg(not(windows))]
#[test]
fn no_picture_is_sent_to_the_terminal_behind_the_release_question() {
    // Darkening the page hides a cover made of characters, not one the
    // terminal is sent as a picture.
    let mut app = signed_in(sidebar::Section::Albums);
    with_a_black_cover(&mut app);
    let mut picker = ratatui_image::picker::Picker::halfblocks();
    picker.set_protocol_type(ratatui_image::picker::ProtocolType::Iterm2);
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64));
    app.artwork = Some(artwork::Artwork::holding(picker, "u", image));
    let sent = |app: &mut App| {
        let buf = cells(app);
        let picture = |c: &&ratatui::buffer::Cell| c.symbol().contains('\x1b');
        buf.content.iter().filter(picture).count()
    };
    assert!(sent(&mut app) > 0, "a picture to hold back");
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    assert_eq!(sent(&mut app), 0);
}

#[test]
fn no_cover_is_drawn_while_widevine_is_asked_about() {
    // One that arrived late was painted over the box.
    let mut app = signed_in(sidebar::Section::Albums);
    with_a_black_cover(&mut app);
    let page = black_cells(&mut app);
    assert!(page > 0, "a cover to hide");
    app.cdm = drmview::Cdm::Wanted;
    assert_eq!(black_cells(&mut app), 0);
    app.update(Action::AnswerCdm(false));
    // What it says of the answer is written in black.
    app.status = None;
    assert_eq!(black_cells(&mut app), page, "back once it is answered");
}

#[cfg(not(windows))]
#[test]
fn no_box_with_the_keyboard_loses_it_to_the_release_question() {
    let mut all = boxes();
    all.extend::<[(&str, Open); 3]>([
        ("a search of the help", |app| {
            app.showing_help = true;
            app.help_search.typing = true;
        }),
        ("a search", |app| {
            app.search = Some(SearchState {
                typing: true,
                ..SearchState::default()
            });
        }),
        ("a filter", |app| app.filtering = true),
    ]);
    for (name, open) in all {
        let mut app = signed_in(sidebar::Section::Tracks);
        open(&mut app);
        app.update(Action::ReleaseOut("v9.1.0".to_string()));
        assert!(!drawn(&mut app).contains("is out"), "{name}");
    }
}

#[cfg(not(windows))]
#[test]
fn nothing_under_the_release_question_shows_through_it_or_takes_a_key() {
    // A sign-in that failed has the taller box of the two.
    let mut signed_out = App {
        login: login::LoginState::Failed("no answer from the server ".repeat(8)),
        ..App::default()
    };
    assert!(drawn(&mut signed_out).contains("no answer"));
    signed_out.update(Action::ReleaseOut("v9.1.0".to_string()));
    let screen = drawn(&mut signed_out);
    assert_eq!(screen.matches('╭').count(), 1, "{screen}");

    let mut app = super::playback::with_mine_holding(&["A song"; 40]);
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    let screen = drawn(&mut app);
    let blank = |row: &&str| row.contains(&format!("│{}│", " ".repeat(58)));
    assert_eq!(screen.lines().filter(blank).count(), 3, "{screen}");
    app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    read_the_question(&mut app);
    press(&mut app, KeyCode::Char('n'));
    assert!(!drawn(&mut app).contains(icons::picked()), "no row picked");
}

#[cfg(not(windows))]
#[test]
fn a_key_already_on_its_way_does_not_answer_the_release_question() {
    // Enter closes the filter, y shares the track: the question comes up
    // between the two, unseen.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.filtering = true;
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    press(&mut app, KeyCode::Enter);
    for code in [KeyCode::Char('y'), KeyCode::Char('n'), KeyCode::Esc] {
        press(&mut app, code);
        app.take_repaint();
        press(&mut app, code);
        assert!(!app.should_quit, "{code:?}");
        assert!(drawn(&mut app).contains("is out"), "{code:?}");
    }
    read_the_question(&mut app);
    press(&mut app, KeyCode::Char('n'));
    assert!(!drawn(&mut app).contains("is out"), "answered once read");
}

#[cfg(not(windows))]
#[test]
fn a_notice_gone_dark_behind_the_release_question_is_shown_in_full_after_it() {
    let long_ago = || Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
    let mut app = signed_in(sidebar::Section::Tracks);
    app.say("config: unknown key");
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    app.status_since = long_ago();
    app.update(Action::Tick);
    read_the_question(&mut app);
    press(&mut app, KeyCode::Char('n'));
    app.update(Action::Tick);
    assert!(drawn(&mut app).contains("config: unknown key"));
    app.status_since = long_ago();
    app.update(Action::Tick);
    assert!(!drawn(&mut app).contains("config: unknown key"));
}

#[cfg(not(windows))]
#[test]
fn the_release_question_is_drawn_over_the_panes_whose_keys_it_takes() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.lyrics.open = true;
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    assert!(drawn(&mut app).contains("v9.1.0 is out"));
    app.showing_help = true;
    assert!(drawn(&mut app).contains("v9.1.0 is out"));
}

#[cfg(not(windows))]
#[test]
fn a_release_held_back_is_still_offered_after_a_change_of_service() {
    let mut app = App {
        login: login::LoginState::Busy("Connecting".into()),
        ..App::default()
    };
    app.update(Action::ReleaseOut("v9.1.0".to_string()));
    app.update(Action::SwitchProvider);
    app.login = login::LoginState::Idle;
    assert!(drawn(&mut app).contains("v9.1.0 is out"));
}

/// On Windows the running .exe cannot be overwritten, so the updater
/// cannot run under the app: it is only named.
#[cfg(windows)]
#[test]
fn a_newer_release_is_said_with_the_command_that_installs_it() {
    let mut app = told_of_a_release();
    let screen = drawn(&mut app);
    assert!(
        screen.contains("sonora-tui v9.1.0 is out: run sonora-tui-update"),
        "{screen}"
    );
}

#[test]
fn a_digit_is_a_key_like_another_in_the_session_box_until_a_code_is_typed() {
    let mut app = bound(in_session(), &[("down", "2"), ("quit", "0")]);
    app.session_box = Some(sessionview::SessionBox::new(&app.listening));
    key(&mut app, KeyCode::Char('2'));
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char('2'));
    key(&mut app, KeyCode::Char('0'));
    let code = app.session_box.as_ref().and_then(|b| b.code.clone());
    assert_eq!(code.as_deref(), Some("20"), "on Join, then typed");
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('0'));
    assert!(app.session_box.is_none(), "0 closes it, as q did");
}

#[test]
fn the_session_box_s_cursor_stays_on_copy_code_when_a_member_leaves() {
    let mut app = in_session();
    let link = app.session_link;
    let hosting = joined(true, "sample", None);
    app.update(Action::SessionHeard {
        link,
        heard: hosting,
    });
    app.session_box = Some(sessionview::SessionBox::new(&app.listening));
    // Down past Sam and Kim, and then Kim leaves.
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('j'));
    let alone = heard(serde_json::json!({
        "type": "members", "needs": ["cross-provider"],
        "members": [{"id": "me", "name": "Sam", "host": true, "provider": "sample"}],
    }));
    app.update(Action::SessionHeard { link, heard: alone });
    let buf = geometry::draw(100, 30, |f, _, _| draw(f, &mut app));
    let lit = geometry::text_on(&buf, app.palette.selection);
    assert_eq!(lit, "Copy code", "{}", geometry::text(&buf));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.clipboard.as_deref(), Some("123456"));
    assert!(app.listening.room().is_some(), "the Session goes on");
}

#[test]
fn the_session_box_says_reconnecting_from_the_drop_until_the_session_is_joined_again() {
    use crate::listening::Heard;
    let mut app = in_session();
    press(&mut app, KeyCode::Char('U'));
    let link = app.session_link;
    for (heard, reconnecting) in [
        (joined(false, "sample", None), false),
        (Heard::Lost, true),
        (joined(false, "sample", None), false),
    ] {
        app.update(Action::SessionHeard { link, heard });
        let text = drawn(&mut app);
        assert!(text.contains("Session 123-456"), "{text}");
        let said = text.contains("Session 123-456 · Reconnecting…");
        assert_eq!(said, reconnecting, "{text}");
    }
}

#[test]
fn the_session_box_names_the_key_that_removes_someone_only_where_one_does() {
    for (remove, hint) in [
        ("0", "Enter on a row, 0 to remove someone, Esc to close."),
        // Enter acts on the row highlighted there, and Esc closes.
        ("enter", "Enter on a row, Esc to close."),
        ("esc", "Enter on a row, Esc to close."),
    ] {
        let mut app = bound(in_session(), &[("remove", remove)]);
        let heard = joined(true, "sample", None);
        let link = app.session_link;
        app.update(Action::SessionHeard { link, heard });
        app.session_box = Some(sessionview::SessionBox::new(&app.listening));
        let text = drawn_at(&mut app, 130);
        assert!(text.contains(hint), "{remove}: {text}");
    }
}
