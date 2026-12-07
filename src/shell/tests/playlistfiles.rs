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

fn in_music(file: &str) -> std::path::PathBuf {
    std::env::home_dir()
        .expect("a home")
        .join("Music")
        .join(file)
}

#[test]
fn m_asks_for_a_file_from_the_music_folder_and_makes_a_playlist_of_it() {
    let mut app = on_files();
    assert!(key(&mut app, KeyCode::Char('M')).is_none());
    let screen = drawn(&mut app);
    assert!(screen.contains("file or folder: ~/Music/_"), "{screen}");
    for c in "mix.m3u".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let wanted = in_music("mix.m3u");
    let sent = key(&mut app, KeyCode::Enter);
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
    let wanted = in_music("Mine.m3u8");
    match key(&mut app, KeyCode::Enter) {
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
    for c in "sleeve.png".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let wanted = in_music("sleeve.png");
    let sent = key(&mut app, KeyCode::Enter).expect("the cover is sent");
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
