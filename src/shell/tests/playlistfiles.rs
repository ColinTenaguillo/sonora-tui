use super::*;

/// Signed in to a service whose playlists are files, as a folder of
/// music's are, with `~/Music` as its folder, after a blank entry, and
/// Mine among its playlists.
fn on_files() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    let shelf = crate::catalogue::Shelf {
        files: true,
        ..Default::default()
    };
    app.session = Some(crate::catalogue::Session::sample_with(std::sync::Arc::new(
        shelf,
    )));
    app.config.local.folders = vec![" ".into(), "~/Music".into()];
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    app
}

/// The music folder of `app` moved to one of the test's own, holding
/// `files`: `~/Music` is the user's on Windows, and is not there elsewhere.
fn music_folder(app: &mut App, name: &str, files: &[&str]) -> std::path::PathBuf {
    let folder = format!("sonora-tui-music-{name}-{}", std::process::id());
    let folder = std::env::temp_dir().join(folder);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    for file in files {
        std::fs::write(folder.join(file), "").expect("a file");
    }
    app.config.local.folders = vec![folder.to_string_lossy().into_owned()];
    folder
}

#[test]
fn m_asks_for_a_file_from_the_music_folder_and_makes_a_playlist_of_it() {
    let mut app = on_files();
    assert!(key(&mut app, KeyCode::Char('M')).is_none());
    let screen = drawn(&mut app);
    assert!(screen.contains("file or folder: ~/Music/_"), "{screen}");
    key(&mut app, KeyCode::Esc);
    let folder = music_folder(&mut app, "import", &["mix.m3u"]);
    key(&mut app, KeyCode::Char('M'));
    for c in "mix.m3u".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let wanted = folder.join("mix.m3u");
    let sent = key(&mut app, KeyCode::Enter);
    std::fs::remove_dir_all(&folder).expect("removed");
    assert!(matches!(
        &sent,
        Some(Action::Edit(playlistedit::Edit::Import { path })) if *path == wanted
    ));
    assert!(app.prompt.is_none());
    app.update(sent.expect("sent"));
    let screen = drawn(&mut app);
    assert!(screen.contains("reading "), "said while it reads: {screen}");
    // A folder written with its separator, the root among them, keeps it
    // as it is.
    for (folder, start) in [("/", "/_"), ("~/Music/", "~/Music/_")] {
        app.config.local.folders = vec![folder.into()];
        key(&mut app, KeyCode::Char('M'));
        let screen = drawn(&mut app);
        assert!(
            screen.contains(&format!("file or folder: {start}")),
            "{screen}"
        );
        key(&mut app, KeyCode::Esc);
    }
}

#[test]
fn x_asks_where_the_playlist_in_hand_goes_and_says_where_it_went() {
    let mut app = on_files();
    key(&mut app, KeyCode::Char('X'));
    assert!(
        app.prompt.is_none(),
        "no playlist in hand, nothing to write"
    );
    with_open_playlist(&mut app, "mine");
    key(&mut app, KeyCode::Char('X'));
    let screen = drawn(&mut app);
    assert!(screen.contains("file: ~/Music/Mine.m3u8_"), "{screen}");
    key(&mut app, KeyCode::Esc);
    let folder = music_folder(&mut app, "export", &[]);
    key(&mut app, KeyCode::Char('X'));
    let wanted = folder.join("Mine.m3u8");
    let sent = key(&mut app, KeyCode::Enter);
    std::fs::remove_dir_all(&folder).expect("removed");
    match sent {
        Some(Action::ExportPlaylist { uuid, title, path }) => {
            assert_eq!((uuid.as_str(), title.as_str()), ("mine", "Mine"));
            assert_eq!(path, wanted);
        }
        other => panic!("X wrote {other:?}"),
    }
    assert!(app.prompt.is_none());
    app.update(Action::PlaylistExported {
        title: "Mine".into(),
        path: wanted.clone(),
    });
    // The whole path, longer than the bar here, which shows its start.
    let said = format!("Mine written to {}", wanted.display());
    assert_eq!(app.status.as_deref(), Some(said.as_str()));
    assert!(drawn(&mut app).contains("Mine written to "));
}

/// What Enter sends for the prompt that `letter` opens, `typed` being after
/// the music folder it starts from.
fn sent_for(app: &mut App, letter: char, typed: &str) -> Option<Action> {
    key(app, KeyCode::Char(letter));
    if letter == 'X' {
        for _ in "Mine.m3u8".chars() {
            key(app, KeyCode::Backspace);
        }
    }
    for c in typed.chars() {
        key(app, KeyCode::Char(c));
    }
    key(app, KeyCode::Enter)
}

/// Enter sends nothing, says `why` and leaves the prompt up on the path.
#[track_caller]
fn assert_refused(app: &mut App, letter: char, typed: &str, why: &str) {
    app.status = None;
    let sent = sent_for(app, letter, typed);
    assert!(sent.is_none(), "{letter} {typed}: {sent:?}");
    let screen = drawn(app);
    for shown in [format!("/{typed}_"), why.to_owned()] {
        assert!(screen.contains(&shown), "{letter} {shown}: {screen}");
    }
}

#[test]
fn a_path_that_names_nothing_is_said_and_keeps_the_prompt_on_it() {
    let mut app = on_files();
    let folder = music_folder(&mut app, "refused", &[]);
    with_open_playlist(&mut app, "mine");
    let no_folder = "there is no such folder to write it in";
    for (letter, typed, why) in [
        ('M', "gone.m3u", "there is no such file or folder"),
        ('C', "gone.png", "there is no such file"),
        // The music folder itself is no picture, nor a file to write.
        ('C', "", "that is a folder: add a file name"),
        ('X', "", "that is a folder: add a file name"),
        ('X', "gone/", no_folder),
    ] {
        assert_refused(&mut app, letter, typed, why);
        key(&mut app, KeyCode::Esc);
    }
    assert_refused(&mut app, 'X', "gone/Mine.m3u8", no_folder);
    // Once the folder is there the same path is taken: the file itself is
    // yet to be written.
    std::fs::create_dir(folder.join("gone")).expect("a folder");
    let sent = key(&mut app, KeyCode::Enter);
    std::fs::remove_dir_all(&folder).expect("removed");
    let wanted = folder.join("gone/Mine.m3u8");
    let taken = matches!(&sent, Some(Action::ExportPlaylist { path, .. }) if *path == wanted);
    assert!(taken && app.prompt.is_none(), "{sent:?}");
}

#[cfg(unix)]
#[test]
fn a_path_that_may_not_be_looked_at_is_not_said_to_be_missing() {
    use std::os::unix::fs::PermissionsExt;
    let mut app = on_files();
    let folder = music_folder(&mut app, "shut", &[]);
    with_open_playlist(&mut app, "mine");
    let shut = folder.join("shut");
    std::fs::create_dir_all(shut.join("in")).expect("a folder");
    std::fs::write(shut.join("in/mix"), "").expect("a file");
    let open_to = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&shut, mode).expect("the folder's mode");
    };
    open_to(0o000);
    let sent = [('M', "mix"), ('C', "mix"), ('X', "Mine.m3u8")]
        .map(|(letter, file)| sent_for(&mut app, letter, &format!("shut/in/{file}")));
    open_to(0o700);
    std::fs::remove_dir_all(&folder).expect("removed");
    // Reading or writing it says why it cannot.
    assert!(sent.iter().all(Option::is_some), "{sent:?}");
}

#[test]
fn x_starts_from_a_file_name_with_no_folder_in_it() {
    let mut app = on_files();
    app.playlists = vec![owned_playlist("acdc", "AC/DC: Live", true)];
    with_open_playlist(&mut app, "acdc");
    key(&mut app, KeyCode::Char('X'));
    let screen = drawn(&mut app);
    assert!(
        screen.contains("file: ~/Music/AC_DC_ Live.m3u8_"),
        "{screen}"
    );
}

#[test]
fn m_and_x_say_a_service_keeps_no_playlists_in_files() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    with_open_playlist(&mut app, "mine");
    for letter in ['M', 'X'] {
        key(&mut app, KeyCode::Char(letter));
        assert!(app.prompt.is_none(), "{letter}");
        let screen = drawn(&mut app);
        assert!(
            screen.contains("this service keeps no playlists in files"),
            "{letter}: {screen}"
        );
        app.status = None;
    }
}

#[test]
fn c_asks_for_a_picture_from_the_music_folder_for_the_playlist_in_hand_and_an_emptied_path_takes_its_cover_off(
) {
    let mut app = on_files();
    key(&mut app, KeyCode::Char('C'));
    assert!(
        app.prompt.is_none(),
        "no playlist in hand, nothing to cover"
    );
    app.playlists[0].cover = Some("https://covers.test/mine.jpg".into());
    with_open_playlist(&mut app, "mine");
    assert!(key(&mut app, KeyCode::Char('C')).is_none());
    let screen = drawn(&mut app);
    assert!(screen.contains("A cover for \"Mine\""), "{screen}");
    assert!(screen.contains("picture: ~/Music/_"), "{screen}");
    key(&mut app, KeyCode::Esc);
    let folder = music_folder(&mut app, "cover", &["sleeve.png"]);
    key(&mut app, KeyCode::Char('C'));
    for c in "sleeve.png".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let wanted = folder.join("sleeve.png");
    let sent = key(&mut app, KeyCode::Enter).expect("the cover is sent");
    std::fs::remove_dir_all(&folder).expect("removed");
    assert!(
        matches!(
            &sent,
            Action::Edit(playlistedit::Edit::Cover { uuid, image: Some(at), before })
                if uuid == "mine"
                    && *at == wanted
                    && before.as_deref() == Some("https://covers.test/mine.jpg")
        ),
        "{sent:?}"
    );
    assert!(app.prompt.is_none(), "the question is gone");
    // As it was sent: on Windows the music folder's "/" stays in it.
    let Action::Edit(playlistedit::Edit::Cover {
        image: Some(at), ..
    }) = &sent
    else {
        unreachable!("a cover is sent")
    };
    let said = format!("setting the cover to {}…", at.display());
    app.update(sent);
    assert_eq!(app.status.as_deref(), Some(said.as_str()));
    app.config.local.folders = vec!["~/Music".into()];
    key(&mut app, KeyCode::Char('C'));
    for _ in "~/Music/".chars() {
        key(&mut app, KeyCode::Backspace);
    }
    let sent = key(&mut app, KeyCode::Enter).expect("no cover is sent");
    assert!(
        matches!(
            &sent,
            Action::Edit(playlistedit::Edit::Cover { uuid, image: None, .. }) if uuid == "mine"
        ),
        "{sent:?}"
    );
    app.update(sent);
    assert_eq!(app.status.as_deref(), Some("taking the cover off…"));
    let screen = drawn(&mut app);
    assert!(screen.contains("taking the cover off"), "{screen}");
}

/// `C` on the playlist in hand with its path emptied: what is drawn, and
/// what Enter sends.
fn asked_for_no_cover(app: &mut App) -> (String, Option<Action>) {
    key(app, KeyCode::Char('C'));
    for _ in "~/Music/".chars() {
        key(app, KeyCode::Backspace);
    }
    let screen = drawn(app);
    let sent = key(app, KeyCode::Enter);
    if app.prompt.is_some() {
        key(app, KeyCode::Esc);
    }
    (screen, sent)
}

fn covered(cover: Option<&str>, given: bool) -> Action {
    Action::PlaylistCovered {
        uuid: "mine".into(),
        cover: cover.map(Into::into),
        given,
    }
}

#[test]
fn c_takes_off_only_a_cover_of_the_listener_s_own_and_says_when_it_is_the_service_s() {
    let mut app = on_files();
    app.playlists[0].cover_origin = music::CoverOrigin::Provider;
    with_open_playlist(&mut app, "mine");
    let (screen, sent) = asked_for_no_cover(&mut app);
    let why = "This playlist has no cover of yours to take off.";
    assert!(screen.contains(why), "{screen}");
    assert!(!screen.contains("the cover goes"), "{screen}");
    assert!(sent.is_none(), "{sent:?}");

    // One given is the listener's, and comes off.
    app.update(covered(Some("file:///covers/new.jpg"), true));
    let (screen, sent) = asked_for_no_cover(&mut app);
    assert!(screen.contains("With none, the cover goes."), "{screen}");
    let off = matches!(
        &sent,
        Some(Action::Edit(playlistedit::Edit::Cover { image: None, .. }))
    );
    assert!(off, "{sent:?}");

    // Taken off, what shows is the service's again.
    app.update(covered(None, false));
    let (screen, sent) = asked_for_no_cover(&mut app);
    assert!(screen.contains(why), "{screen}");
    assert!(sent.is_none(), "{sent:?}");
}

#[test]
fn a_cover_whose_origin_the_service_does_not_say_can_always_be_taken_off() {
    let mut app = on_files();
    with_open_playlist(&mut app, "mine");
    for given in [true, false] {
        app.update(covered(None, given));
        let (screen, sent) = asked_for_no_cover(&mut app);
        assert!(
            screen.contains("With none, the cover goes."),
            "{given}: {screen}"
        );
        assert!(sent.is_some(), "{given}");
    }
}

#[test]
fn a_cover_given_here_comes_off_while_the_listing_goes_on_naming_the_service_s_own() {
    let mut app = on_files();
    app.playlists[0].cover_origin = music::CoverOrigin::Provider;
    with_open_playlist(&mut app, "mine");
    app.update(covered(Some("file:///covers/new.jpg"), true));
    // Read again, as after any edit, from a listing that lags.
    let mut lagging = owned_playlist("mine", "Mine", true);
    lagging.cover_origin = music::CoverOrigin::Provider;
    app.update(Action::PlaylistsLoaded(vec![lagging.clone()]));
    let (screen, sent) = asked_for_no_cover(&mut app);
    assert!(screen.contains("With none, the cover goes."), "{screen}");
    assert!(sent.is_some());

    // Taken off here, the listing's word holds again.
    app.update(covered(None, false));
    app.update(Action::PlaylistsLoaded(vec![lagging]));
    let (screen, sent) = asked_for_no_cover(&mut app);
    assert!(screen.contains("no cover of yours"), "{screen}");
    assert!(sent.is_none(), "{sent:?}");
}

#[test]
fn a_cover_that_may_have_landed_before_its_edit_failed_can_be_taken_off() {
    let mut app = on_files();
    app.playlists[0].cover_origin = music::CoverOrigin::Provider;
    with_open_playlist(&mut app, "mine");
    app.update(Action::CoverReplaceFailed("mine".into()));
    let (screen, sent) = asked_for_no_cover(&mut app);
    assert!(screen.contains("With none, the cover goes."), "{screen}");
    assert!(sent.is_some());
}

#[test]
fn c_takes_no_cover_off_on_a_service_that_only_replaces_them() {
    let mut app = on_files();
    let shelf = crate::catalogue::Shelf {
        files: true,
        covers_fixed: true,
        ..Default::default()
    };
    app.session = Some(crate::catalogue::Session::sample_with(std::sync::Arc::new(
        shelf,
    )));
    with_open_playlist(&mut app, "mine");
    let (screen, sent) = asked_for_no_cover(&mut app);
    let why = "This service replaces a cover and takes none off.";
    assert!(screen.contains(why), "{screen}");
    assert!(!screen.contains("the cover goes"), "{screen}");
    assert!(sent.is_none(), "{sent:?}");
}

#[test]
fn c_says_a_service_keeps_no_covers_and_takes_none_for_a_playlist_of_someone_else() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    with_open_playlist(&mut app, "mine");
    key(&mut app, KeyCode::Char('C'));
    assert!(app.prompt.is_none());
    let screen = drawn(&mut app);
    assert!(
        screen.contains("this service keeps no playlist covers"),
        "{screen}"
    );
    let mut app = on_files();
    app.playlists = vec![owned_playlist("theirs", "Theirs", false)];
    with_open_playlist(&mut app, "theirs");
    key(&mut app, KeyCode::Char('C'));
    assert!(app.prompt.is_none());
    let screen = drawn(&mut app);
    assert!(screen.contains("not one of your playlists"), "{screen}");
}

#[test]
fn a_cover_answered_once_the_playlist_was_left_shows_on_its_heading_back_there_and_at_home() {
    let mut app = on_files();
    // The home page made of the library, as a folder of music has.
    app.home_from_collection = true;
    app.update(Action::PlaylistsLoaded(app.playlists.clone()));
    with_open_playlist(&mut app, "mine");
    key(&mut app, KeyCode::Char('Q'));
    assert!(app.open.is_none(), "the queue is up");
    app.update(Action::PlaylistCovered {
        uuid: "mine".into(),
        cover: Some("file:///covers/new.jpg".into()),
        given: true,
    });
    let mine = app.playlists.iter().find(|p| p.uuid == "mine");
    assert_eq!(
        mine.and_then(|p| p.cover.as_deref()),
        Some("file:///covers/new.jpg")
    );
    let at_home = app.home.rows.iter().flat_map(|row| &row.cards);
    let card = at_home
        .filter(|c| c.title == "Mine")
        .map(|c| c.cover_url.as_deref());
    assert_eq!(card.collect::<Vec<_>>(), [Some("file:///covers/new.jpg")]);
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    app.update(back);
    let heading = app.open.as_ref().and_then(|o| o.cover.as_deref());
    assert_eq!(heading, Some("file:///covers/new.jpg"));
}
