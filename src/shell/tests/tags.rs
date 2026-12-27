use super::deletion::{file, on_files};
use super::*;

fn beta() -> crate::domain::TrackId {
    crate::domain::TrackId("local:/music/b.flac".into())
}

/// What Beta's file says, as the form opens on it.
fn read(app: &mut App) {
    app.update(Action::TagsRead {
        request: app.form_asked,
        id: beta(),
        title: "Beta".into(),
        tags: Box::new(music::TrackTags {
            title: "Beta".into(),
            artists: vec!["Band".into()],
            ..Default::default()
        }),
    });
}

#[test]
fn t_reads_the_tags_of_the_track_under_the_cursor_into_a_form_that_takes_every_key() {
    let mut app = on_files(1);
    let sent = key(&mut app, KeyCode::Char('T'));
    assert!(
        matches!(&sent, Some(Action::ReadTags { id, title, .. }) if *id == beta() && title == "Beta"),
        "{sent:?}"
    );
    app.update(sent.expect("sent"));
    assert_eq!(app.status.as_deref(), Some("reading the tags of Beta…"));
    read(&mut app);
    assert_eq!(app.status, None, "read");
    let screen = drawn(&mut app);
    for line in [
        "╭ Tags ",
        "/music/b.flac",
        "› Title          Beta_",
        "  Artists        Band",
        "Up and down to move, Enter to write, Esc to leave.",
    ] {
        assert!(screen.contains(line), "{line}:\n{screen}");
    }
    // What is typed is text, q and the keymap's letters with it.
    for c in " qd".chars() {
        assert!(key(&mut app, KeyCode::Char(c)).is_none());
    }
    assert!(!app.should_quit);
    assert!(app.prompt.is_none());
    let sent = key(&mut app, KeyCode::Enter);
    let request = match &sent {
        Some(Action::WriteTags {
            request,
            id,
            title,
            tags,
            new_year: false,
        }) if *id == beta() && title == "Beta" && tags.title == "Beta qd" => *request,
        other => panic!("{other:?}"),
    };
    app.update(sent.expect("sent"));
    assert_eq!(app.status.as_deref(), Some("writing the tags of Beta…"));
    // Up until the file has taken them.
    let screen = drawn(&mut app);
    assert!(screen.contains("› Title          Beta qd_"), "{screen}");
    app.update(Action::SaveAnswered {
        request,
        refused: None,
    });
    assert!(app.tag_form.is_none());
    assert_eq!(app.take_repaint(), Repaint::Wipe, "the form wiped off");
    // Esc leaves the file as it was.
    read(&mut app);
    key(&mut app, KeyCode::Char('x'));
    assert!(key(&mut app, KeyCode::Esc).is_none());
    assert!(app.tag_form.is_none());
    assert_eq!(app.take_repaint(), Repaint::Wipe);
    assert!(!drawn(&mut app).contains("╭ Tags "));
}

#[test]
fn tags_asked_for_before_the_last_t_leave_what_is_typed_in_its_form() {
    let mut app = on_files(0);
    // T on Alpha, then on Beta, whose file is read first.
    press(&mut app, KeyCode::Char('T'));
    let alpha = Action::TagsRead {
        request: app.form_asked,
        id: app.tracks[0].id.clone(),
        title: "Alpha".into(),
        tags: Box::default(),
    };
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('T'));
    read(&mut app);
    key(&mut app, KeyCode::Char('x'));
    app.update(alpha);
    let screen = drawn(&mut app);
    assert!(screen.contains("› Title          Betax_"), "{screen}");
}

#[test]
fn t_on_a_service_whose_tracks_are_no_files_says_so_and_reads_nothing() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = vec![file("a", "Alpha")];
    assert!(key(&mut app, KeyCode::Char('T')).is_none());
    assert_eq!(
        app.status.as_deref(),
        Some(crate::catalogue::NO_TAG_EDITING)
    );
    // Nor with nothing under the cursor.
    let mut app = on_files(0);
    app.tracks.clear();
    assert!(key(&mut app, KeyCode::Char('T')).is_none());
    assert!(app.status.is_none());
}

/// The session of `app` with its folders read again, as a write ends.
async fn read_again(app: &App) -> std::sync::Arc<crate::catalogue::Session> {
    let session = app.session.as_ref().expect("a session");
    std::sync::Arc::new(session.rescanned(Vec::new()).await.expect("read again"))
}

/// Beta as its file reads once its tags are written.
fn beta_live() -> crate::domain::Track {
    crate::domain::Track {
        id: beta(),
        cover: Some("/music/cover.jpg".into()),
        ..crate::domain::Track::sample(
            "Beta (live)",
            "Other band",
            std::time::Duration::from_secs(60),
        )
    }
}

#[tokio::test]
async fn written_tags_put_the_track_as_read_again_in_every_list_and_card_held_and_the_new_session_in(
) {
    let mut app = on_files(1);
    let both = || vec![file("a", "Alpha"), file("b", "Beta")];
    // An artist page gone back from.
    app.artist.page = Some(crate::library::ArtistPage {
        top_tracks: both(),
        ..Default::default()
    });
    app.push_level();
    app.artist = artistview::Open::default();
    app.tracks = both();
    app.tracks[1].added = Some("2020-01-01".into());
    app.search = Some(SearchState {
        results: crate::search::Results {
            tracks: both(),
            ..Default::default()
        },
        ..Default::default()
    });
    app.home.rows = vec![home::Row {
        more: None,
        heading: "Quick picks".into(),
        kind: crate::browse::RowKind::Carousel,
        state: carousel::CarouselState::default(),
        stations: false,
        cards: (both().into_iter())
            .map(|track| carousel::Card {
                title: track.title.clone(),
                subtitle: track.artist.clone(),
                target: Some(carousel::Target::Track(Box::new(track))),
                ..Default::default()
            })
            .collect(),
    }];
    app.home_feed = vec![crate::browse::HomeRow {
        heading: "Quick picks".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: app.home.rows[0].cards.clone(),
        more: None,
        own_played: false,
        stations: false,
    }];
    app.now_playing.track = Some(file("b", "Beta"));
    let session = read_again(&app).await;
    let next = app.update(Action::TagsWritten {
        session: std::sync::Arc::clone(&session),
        track: Box::new(beta_live()),
        albums: Vec::new(),
    });
    assert!(matches!(next, Some(Action::LoadFavourites)), "{next:?}");
    let in_place = app.session.as_ref().expect("a session");
    assert!(std::sync::Arc::ptr_eq(in_place, &session));
    assert_eq!(app.status.as_deref(), Some("tags of Beta (live) written"));
    let named = |tracks: &[crate::domain::Track]| -> Vec<(String, String)> {
        let each = tracks.iter().map(|t| (t.title.clone(), t.artist.clone()));
        each.collect()
    };
    let renamed = vec![
        ("Alpha".to_owned(), "Band".to_owned()),
        ("Beta (live)".to_owned(), "Other band".to_owned()),
    ];
    assert_eq!(named(&app.tracks), renamed);
    assert_eq!(
        app.tracks[1].added.as_deref(),
        Some("2020-01-01"),
        "when it came into the list stays"
    );
    let search = app.search.as_ref().expect("the search");
    assert_eq!(named(&search.results.tracks), renamed);
    let playing = app.now_playing.track.as_ref().map(|t| &*t.title);
    assert_eq!(playing, Some("Beta (live)"));
    let card = &app.home.rows[0].cards[1];
    let target = match &card.target {
        Some(carousel::Target::Track(t)) => &*t.title,
        _ => "",
    };
    assert_eq!(
        (
            &*card.title,
            &*card.subtitle,
            card.cover_url.as_deref(),
            target
        ),
        (
            "Beta (live)",
            "Other band",
            Some("/music/cover.jpg"),
            "Beta (live)"
        )
    );
    assert_eq!(app.home.rows[0].cards[0].title, "Alpha");
    // Composed again from its feed, as when the next song starts, the home
    // page still names it as its file now reads.
    app.compose_home();
    assert_eq!(app.home.rows[0].cards[1].title, "Beta (live)");
    app.update(Action::GoBack);
    let page = app.artist.page.as_ref().expect("the artist page");
    assert_eq!(named(&page.top_tracks), renamed);
}

#[tokio::test]
async fn tags_written_show_on_the_card_of_a_row_opened_whole_and_leave_its_cursor_on_its_card() {
    let mut app = on_files(0);
    app.sidebar.select(sidebar::Section::Music);
    app.home.rows = home_with_a_track_row().home.rows;
    press(&mut app, KeyCode::Char('o'));
    assert!(drawn(&mut app).contains("Track 0"));
    let session = read_again(&app).await;
    let renamed = |app: &mut App, id: &str| {
        app.update(Action::TagsWritten {
            session: session.clone(),
            track: Box::new(crate::domain::Track {
                id: id.into(),
                ..beta_live()
            }),
            albums: Vec::new(),
        });
    };
    renamed(&mut app, "0");
    // The status line names it too.
    app.status = None;
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Beta (live)") && !screen.contains("Track 0"),
        "{screen}"
    );
    // Kept to those named Track, the cursor on the last: one before it takes
    // another name, then it does itself.
    for code in "/track".chars().map(KeyCode::Char) {
        press(&mut app, code);
    }
    press(&mut app, KeyCode::Enter);
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('l'));
    }
    let lit = |app: &App| app.selected_card().map(|card| card.title);
    renamed(&mut app, "1");
    assert_eq!(lit(&app).as_deref(), Some("Track 5"));
    renamed(&mut app, "5");
    assert_eq!(lit(&app).as_deref(), Some("Track 4"));
}

#[tokio::test]
async fn explore_on_its_way_as_tags_are_written_is_asked_of_the_folders_read_again() {
    // The answer owed to the session put aside is not taken.
    let mut app = on_files(1);
    app.update(Action::GoToSection(sidebar::Section::Explore));
    let session = read_again(&app).await;
    let next = app.update(Action::TagsWritten {
        session,
        track: Box::new(beta_live()),
        albums: Vec::new(),
    });
    let asked = app.update(next.expect("the library read again"));
    assert!(matches!(asked, Some(Action::LoadExplore)), "{asked:?}");
}

#[tokio::test]
async fn a_playlist_made_before_the_folders_were_read_again_is_listed_and_the_albums_of_then_are_not(
) {
    let mut app = on_files(1);
    let before = app.session.clone().expect("a session");
    let session = read_again(&app).await;
    app.update(Action::TagsWritten {
        session,
        track: Box::new(beta_live()),
        albums: Vec::new(),
    });
    // What was made is there all the same; the albums are as the tags were.
    let albums = with_albums(1).albums;
    for answer in [
        Action::PlaylistsLoaded(vec![owned_playlist("road", "Road", true)]),
        Action::AlbumsLoaded(albums),
    ] {
        let from = std::sync::Arc::clone(&before);
        let answer = Box::new(answer);
        if let Some(taken) = app.update(Action::FromSession { from, answer }) {
            app.update(taken);
        }
    }
    let listed: Vec<&str> = app.playlists.iter().map(|p| &*p.title).collect();
    assert_eq!(listed, ["Road"]);
    assert!(app.albums.is_empty(), "{:?}", app.albums);
}

#[tokio::test]
async fn in_a_list_in_the_order_of_its_titles_the_cursor_goes_with_the_track_its_tags_move() {
    let mut app = on_files(1);
    // Sorted as O sorts it, which keeps the sort for Tracks.
    app.tracklist.sort = Some(crate::shell::tracklist::Column::Title);
    app.state.keep_sort(
        crate::domain::sorting::SortKey::Songs,
        app.tracklist.sorting(),
    );
    // The search results too, Beta first and lit.
    app.search = Some(SearchState {
        results: crate::search::Results {
            tracks: vec![file("b", "Beta"), file("c", "Gamma")],
            ..Default::default()
        },
        ..Default::default()
    });
    if let Some(search) = app.search.as_mut() {
        search.tracks.sort = Some(crate::shell::tracklist::Column::Title);
    }
    let session = read_again(&app).await;
    let fresh = crate::domain::Track {
        title: "Zulu".into(),
        ..file("b", "Beta")
    };
    app.update(Action::TagsWritten {
        session,
        track: Box::new(fresh),
        albums: Vec::new(),
    });
    let lit = |tracks: &[crate::domain::Track], list: &tracklist::TrackListState| {
        let shown = tracklist::visible(tracks, list, &Default::default());
        shown.get(list.selected).map(|t| t.title.clone())
    };
    assert_eq!(lit(&app.tracks, &app.tracklist).as_deref(), Some("Zulu"));
    let search = app.search.as_ref().expect("the search");
    let found = lit(&search.results.tracks, &search.tracks);
    assert_eq!(found.as_deref(), Some("Zulu"));
}

#[test]
fn a_write_that_ends_after_the_service_was_left_changes_nothing() {
    let mut app = on_files(1);
    let before = app.session.clone().expect("a session");
    // Another service's session: another folder signed in to since.
    let other = crate::catalogue::Session::sample_with(Default::default());
    let next = app.update(Action::TagsWritten {
        session: other,
        track: Box::new(beta_live()),
        albums: Vec::new(),
    });
    assert!(next.is_none(), "{next:?}");
    let now = app.session.as_ref().expect("a session");
    assert!(std::sync::Arc::ptr_eq(now, &before));
    assert_eq!(app.tracks[1].title, "Beta");
    assert!(app.status.is_none());
}

#[test]
fn tags_that_arrive_over_a_question_come_up_over_it_and_take_the_keys() {
    let mut app = on_files(1);
    key(&mut app, KeyCode::Char('d'));
    read(&mut app);
    assert!(key(&mut app, KeyCode::Char('y')).is_none(), "no deletion");
    let screen = drawn(&mut app);
    assert!(screen.contains("› Title          Betay_"), "{screen}");
    key(&mut app, KeyCode::Esc);
    // The question is back, as it was.
    assert!(drawn(&mut app).contains("Delete \"Beta\" from the disk?"));
}

#[test]
fn tags_that_arrive_while_text_is_typed_elsewhere_open_no_form_and_name_the_key_that_does() {
    // The rest of the text went into the title, and its Enter wrote that to
    // the file.
    use KeyCode::{Char, Enter};
    let mut lost = Vec::new();
    let mut check = |name: &str, open: &dyn Fn(&mut App)| {
        let typed = |arrive: fn(&mut App)| {
            let mut app = on_files(1);
            press(&mut app, Char('T'));
            open(&mut app);
            press(&mut app, Char('1'));
            arrive(&mut app);
            let said = app.status.take();
            press(&mut app, Char('2'));
            (drawn(&mut app), said)
        };
        let (kept, _) = typed(|_| ());
        assert!(kept.contains("12"), "{name}:\n{kept}");
        let (screen, said) = typed(read);
        if screen != kept || said.as_deref() != Some("T again opens the tags of Beta") {
            lost.push(format!("{name}, saying {said:?}:\n{screen}"));
        }
    };
    let fields: [(&str, &[KeyCode]); 6] = [
        ("the filter", &[Char('/')]),
        ("the search", &[Char('s')]),
        ("the search of the keys", &[Char('?'), Char('/')]),
        ("the search for a playlist", &[Char('P'), Char('/')]),
        ("the name of a playlist", &[Char('P'), Enter]),
        ("the code of a Session", &[Char('U'), Char('j'), Enter]),
    ];
    for (name, keys) in fields {
        check(name, &|app| keys.iter().for_each(|code| press(app, *code)));
    }
    for (name, open) in super::session::boxes() {
        if ["a station", "a setting"].contains(&name) {
            check(name, &open);
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn tags_that_arrive_over_a_list_to_pick_from_come_up_over_it() {
    let lists = [
        "a playlist to add to",
        "an artist to open",
        "the libraries",
        "the channels",
        "a session",
    ];
    let boxes: std::collections::HashMap<_, _> = super::session::boxes().into_iter().collect();
    for name in lists {
        let mut app = on_files(1);
        press(&mut app, KeyCode::Char('T'));
        boxes[name](&mut app);
        read(&mut app);
        let screen = drawn(&mut app);
        assert!(screen.contains("╭ Tags "), "{name}:\n{screen}");
    }
}

#[test]
fn a_cover_in_the_list_p_opens_waits_for_the_tags_over_it_to_close() {
    // Kitty is sent a picture once, in the first cell of its cover, which the
    // form had taken. The list takes that cell of the page as well, and must
    // not be counted as over its own covers.
    let mut app = on_files(1);
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    app.playlists[0].cover = Some("u".into());
    let mut picker = ratatui_image::picker::Picker::halfblocks();
    picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
    let picture = image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8));
    app.artwork = Some(artwork::Artwork::holding(picker, "u", picture));
    press(&mut app, KeyCode::Char('T'));
    press(&mut app, KeyCode::Char('P'));
    read(&mut app);
    let screen = drawn(&mut app);
    assert!(screen.contains("╭ Tags "), "{screen}");

    press(&mut app, KeyCode::Esc);
    // Sent, then only placed.
    for mark in ["\x1b_G", "\u{10EEEE}"] {
        let screen = drawn(&mut app);
        assert!(screen.contains(mark), "{mark:?}:\n{screen}");
    }
}
