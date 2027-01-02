use super::*;

pub(super) fn file(id: &str, title: &str) -> crate::domain::Track {
    crate::domain::Track {
        id: crate::domain::TrackId(format!("local:/music/{id}.flac")),
        ..crate::domain::Track::sample(title, "Band", std::time::Duration::from_secs(60))
    }
}

/// Signed in to a folder of music, with Alpha, Beta and Gamma in the
/// Tracks section and the cursor on `at`.
pub(super) fn on_files(at: usize) -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    let shelf = crate::catalogue::Shelf {
        files: true,
        ..Default::default()
    };
    app.session = Some(crate::catalogue::Session::sample_with(std::sync::Arc::new(
        shelf,
    )));
    app.tracks = vec![file("a", "Alpha"), file("b", "Beta"), file("c", "Gamma")];
    app.tracklist.selected = at;
    app
}

#[test]
fn d_names_the_file_under_the_cursor_and_deletes_it_only_after_a_y() {
    let mut app = on_files(1);
    assert!(key(&mut app, KeyCode::Char('d')).is_none());
    let screen = drawn(&mut app);
    for line in [
        "╭ File ",
        "Delete \"Beta\" from the disk?",
        "/music/b.flac",
        "It cannot be brought back, and leaves every playlist.",
        "y to delete it, anything else to keep it.",
    ] {
        assert!(screen.contains(line), "{line}:\n{screen}");
    }
    // Anything but a y keeps the file.
    assert!(key(&mut app, KeyCode::Enter).is_none());
    assert!(app.prompt.is_none());
    key(&mut app, KeyCode::Char('d'));
    let sent = key(&mut app, KeyCode::Char('y'));
    let wanted = crate::domain::TrackId("local:/music/b.flac".into());
    assert!(
        matches!(&sent, Some(Action::DeleteFile { id, title }) if *id == wanted && title == "Beta"),
        "{sent:?}"
    );
    assert!(app.prompt.is_none());
    app.update(sent.expect("sent"));
    assert_eq!(app.status.as_deref(), Some("deleting Beta…"));
}

#[test]
fn ctrl_y_is_not_the_y_that_deletes_a_file() {
    let mut app = on_files(1);
    press(&mut app, KeyCode::Char('d'));
    let sent = super::picks::ctrl(&mut app, 'y');
    assert!(sent.is_none(), "{sent:?}");
    assert!(app.prompt.is_none(), "kept, as by anything but a y");
}

#[test]
fn d_on_a_service_whose_tracks_are_no_files_says_so_and_asks_nothing() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = vec![file("a", "Alpha")];
    assert!(key(&mut app, KeyCode::Char('d')).is_none());
    assert!(app.prompt.is_none());
    assert_eq!(
        app.status.as_deref(),
        Some(crate::catalogue::NO_FILE_DELETION)
    );
    // Nor with nothing under the cursor.
    let mut app = on_files(0);
    app.tracks.clear();
    assert!(key(&mut app, KeyCode::Char('d')).is_none());
    assert!(app.prompt.is_none());
}

#[test]
fn a_deleted_file_leaves_the_list_on_screen_and_the_views_gone_back_from() {
    let mut app = on_files(1);
    // A playlist gone back from in the history, Beta twice in it, and an
    // album on screen, their banners counting what they hold.
    with_open_playlist(&mut app, "road");
    app.tracks.push(file("b", "Beta"));
    app.update(Action::CollectionLoaded {
        request: app.open.as_ref().expect("open").request,
        tracks: app.tracks.clone(),
    });
    app.push_level();
    app.cover_section(vec![file("b", "Beta"), file("c", "Gamma")]);
    app.tracklist.selected = 0;
    if let Some(open) = app.open.as_mut() {
        open.detail = "2 tracks".into();
    }
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId("local:/music/b.flac".into()),
        title: "Beta".into(),
    });
    assert_eq!(app.status.as_deref(), Some("Beta deleted from the disk"));
    let titles = |tracks: &[crate::domain::Track]| -> Vec<String> {
        tracks.iter().map(|t| t.title.clone()).collect()
    };
    assert_eq!(titles(&app.tracks), ["Gamma"]);
    assert_eq!(app.tracklist.selected, 0, "on what took its place");
    let banner = |app: &App| app.open.as_ref().map(|o| o.detail.clone());
    assert_eq!(banner(&app).as_deref(), Some("1 track  (1:00)"));
    // The status names it; no row does.
    let listed = |app: &mut App| {
        let screen = drawn(app);
        let rows = screen.lines().filter(|l| l.contains("Band"));
        rows.map(str::trim).collect::<Vec<_>>().join("\n")
    };
    assert!(!listed(&mut app).contains("Beta"), "{}", listed(&mut app));
    app.update(Action::GoBack);
    assert_eq!(titles(&app.tracks), ["Alpha", "Gamma"]);
    assert_eq!(banner(&app).as_deref(), Some("2 tracks  (2:00)"));
    // A list without it keeps its banner, which may count tracks still to
    // come, here and in the view gone back from.
    if let Some(open) = app.open.as_mut() {
        open.detail = "12 tracks".into();
    }
    if let Some(open) = app.forward.last_mut().and_then(|l| l.open.as_mut()) {
        open.detail = "9 tracks".into();
    }
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId("local:/music/z.flac".into()),
        title: "Zulu".into(),
    });
    assert_eq!(banner(&app).as_deref(), Some("12 tracks"));
    app.update(Action::GoForward);
    assert_eq!(banner(&app).as_deref(), Some("9 tracks"));
    assert!(!listed(&mut app).contains("Beta"), "{}", listed(&mut app));
}

#[test]
fn a_file_deleted_from_an_album_is_gone_from_the_tracks_under_it() {
    // Put aside while the album is up, they are among the lists it leaves.
    let mut app = on_files(2);
    press(&mut app, KeyCode::Char('c'));
    assert!(app.open.is_some(), "the album is up");
    app.update(Action::FileDeleted {
        id: file("b", "Beta").id,
        title: "Beta".into(),
    });
    press(&mut app, KeyCode::Esc);
    // The status line names it.
    app.status = None;
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Alpha") && screen.contains("Gamma"),
        "{screen}"
    );
    assert!(!screen.contains("Beta"), "{screen}");
    assert_eq!(app.tracklist.selected, 1, "the cursor is on Gamma still");
}

/// The results of a search over an artist's page gone back from, each
/// listing `tracks`, the second of them highlighted.
fn found_and_on_an_artist_s_page(tracks: &[crate::domain::Track]) -> App {
    let mut app = on_files(0);
    app.artist.page = Some(crate::library::ArtistPage {
        top_tracks: tracks.to_vec(),
        ..Default::default()
    });
    app.artist.tracks.selected = 1;
    app.push_level();
    app.artist = artistview::Open::default();
    app.search = Some(SearchState {
        results: crate::search::Results {
            tracks: tracks.to_vec(),
            ..Default::default()
        },
        ..Default::default()
    });
    if let Some(search) = app.search.as_mut() {
        search.tracks.selected = 1;
        search.top_tracks.selected = 1;
    }
    app
}

#[test]
fn a_file_deleted_above_the_cursor_leaves_it_on_its_track_in_every_list() {
    let lit = |app: &App| app.selected_track().map(|track| track.title);
    // The cursor on the second row: Beta, or the song deleted, listed twice,
    // which Beta comes after.
    let once = &["Alpha", "Beta", "Gamma"][..];
    for listed in [once, &["Alpha", "Alpha", "Beta", "Gamma"]] {
        let mut pane = on_files(1);
        pane.tracks = listed.iter().map(|title| file(title, title)).collect();
        let mut found = found_and_on_an_artist_s_page(&pane.tracks);
        for app in [&mut pane, &mut found] {
            app.update(Action::FileDeleted {
                id: file("Alpha", "").id,
                title: "Alpha".into(),
            });
            assert_eq!(lit(app).as_deref(), Some("Beta"), "{listed:?}");
        }
        found.update(Action::GoBack);
        assert_eq!(lit(&found).as_deref(), Some("Beta"), "{listed:?}, the page");
    }
}

#[test]
fn a_deleted_file_leaves_the_search_results_and_the_artist_page_held() {
    // Beta last in both.
    let mut app = found_and_on_an_artist_s_page(&[file("a", "Alpha"), file("b", "Beta")]);
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId("local:/music/b.flac".into()),
        title: "Beta".into(),
    });
    let titles = |tracks: &[crate::domain::Track]| -> Vec<String> {
        tracks.iter().map(|t| t.title.clone()).collect()
    };
    let search = app.search.as_ref().expect("the search");
    assert_eq!(titles(&search.results.tracks), ["Alpha"]);
    let places = [search.tracks.selected, search.top_tracks.selected];
    assert_eq!(places, [0, 0], "on what is left");
    app.update(Action::GoBack);
    let page = app.artist.page.as_ref().expect("the artist page");
    assert_eq!(titles(&page.top_tracks), ["Alpha"]);
    assert_eq!(app.artist.tracks.selected, 0, "on what is left");
}

#[test]
fn a_page_whose_last_track_is_deleted_lights_its_first_card() {
    let mut app = with_artist_open();
    let only = file("a", "Alpha");
    let page = app.artist.page.as_mut().expect("the artist page");
    page.top_tracks = vec![only.clone()];
    app.update(Action::FileDeleted {
        id: only.id,
        title: only.title,
    });
    let lit = app.selected_card().map(|card| card.title);
    assert_eq!(lit.as_deref(), Some("Album 0"));
}

#[test]
fn a_deleted_file_s_card_does_not_come_back_when_the_home_page_is_composed_again() {
    let mut app = on_files(0);
    let row = |heading: &str, tracks: Vec<crate::domain::Track>| crate::browse::HomeRow {
        heading: heading.into(),
        kind: crate::browse::RowKind::Carousel,
        cards: (tracks.into_iter())
            .map(|track| carousel::Card {
                title: track.title.clone(),
                target: Some(carousel::Target::Track(Box::new(track))),
                ..Default::default()
            })
            .collect(),
        more: None,
        own_played: false,
        stations: false,
    };
    let rows = vec![
        row("Quick picks", vec![file("a", "Alpha"), file("b", "Beta")]),
        row("Only it", vec![file("b", "Beta")]),
    ];
    app.update(Action::HomeLoaded(Box::new(crate::browse::Home { rows })));
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId("local:/music/b.flac".into()),
        title: "Beta".into(),
    });
    // As when the next song starts.
    app.compose_home();
    let left: Vec<(&str, Vec<&str>)> = (app.home.rows.iter())
        .map(|row| {
            let cards = row.cards.iter().map(|card| card.title.as_str());
            (row.heading.as_str(), cards.collect())
        })
        .collect();
    assert_eq!(left, [("Quick picks", vec!["Alpha"])]);
}

#[test]
fn a_deleted_file_leaves_the_cards_of_the_home_page_and_of_a_page_gone_back_from() {
    let mut app = on_files(0);
    let row = |tracks: Vec<crate::domain::Track>| home::Row {
        stations: false,
        more: None,
        heading: "Quick picks".into(),
        kind: crate::browse::RowKind::Carousel,
        state: carousel::CarouselState {
            offset: tracks.len() - 1,
            selected: tracks.len() - 1,
        },
        cards: (tracks.into_iter())
            .map(|track| carousel::Card {
                title: track.title.clone(),
                target: Some(carousel::Target::Track(Box::new(track))),
                ..Default::default()
            })
            .collect(),
    };
    let picks = || row(vec![file("a", "Alpha"), file("b", "Beta")]);
    app.opened_page = Some(home::HomeState {
        rows: vec![picks()],
        ..Default::default()
    });
    app.push_level();
    // A row Beta alone filled goes with it, and the selection on it moves up.
    app.home.rows = vec![picks(), row(vec![file("b", "Beta")])];
    app.home.row = 1;
    app.home.scroll = 1;
    app.explore.rows = vec![picks()];
    // The page on screen, opened from that one.
    app.opened_page = Some(home::HomeState {
        rows: vec![picks()],
        ..Default::default()
    });
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId("local:/music/b.flac".into()),
        title: "Beta".into(),
    });
    let left = |page: &home::HomeState| -> Vec<(String, usize, usize)> {
        let rows = page.rows.iter();
        let titles = |row: &home::Row| {
            row.cards
                .iter()
                .map(|c| c.title.clone())
                .collect::<Vec<_>>()
        };
        rows.map(|row| (titles(row).join(" "), row.state.selected, row.state.offset))
            .collect()
    };
    let alone = vec![("Alpha".to_owned(), 0, 0)];
    assert_eq!(left(&app.home), alone);
    assert_eq!((app.home.row, app.home.scroll), (0, 0));
    assert_eq!(left(&app.explore), alone);
    assert_eq!(left(app.opened_page.as_ref().expect("the page")), alone);
    app.update(Action::GoBack);
    assert_eq!(left(app.opened_page.as_ref().expect("the page")), alone);
}

/// The file of the song `id` deleted.
fn deleted(app: &mut App, id: &str) {
    app.update(Action::FileDeleted {
        id: id.into(),
        title: "One".into(),
    });
}

/// The card the cursor is on.
fn lit(app: &App) -> Option<String> {
    app.selected_card().map(|card| card.title)
}

#[test]
fn a_file_deleted_from_a_row_of_songs_leaves_the_cursor_on_its_card_and_on_its_row() {
    let mut app = home_with_a_track_row();
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('l'));
    deleted(&mut app, "0");
    assert_eq!(lit(&app).as_deref(), Some("Track 2"));
    // Its own: the one after it.
    deleted(&mut app, "2");
    assert_eq!(lit(&app).as_deref(), Some("Track 3"));
    // The row over the cursor's, gone with the one song it held.
    let mut app = home_with_a_track_row();
    app.home.rows[0].cards.truncate(1);
    app.home.rows.extend(home_with_a_carousel_row().home.rows);
    app.home.rows.extend(home_with_a_long_row().home.rows);
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&app).as_deref(), Some("Album 0"));
    deleted(&mut app, "0");
    assert_eq!(lit(&app).as_deref(), Some("Album 0"));
}

#[test]
fn a_file_deleted_leaves_a_row_opened_whole_and_its_cursor_on_its_card() {
    let mut app = home_with_a_track_row();
    app.home.rows[0].cards[0] = track_card("Other", "", "0");
    press(&mut app, KeyCode::Char('o'));
    // Kept to the songs named Track, the cursor on the third.
    for code in "/track".chars().map(KeyCode::Char) {
        press(&mut app, code);
    }
    for code in [KeyCode::Enter, KeyCode::Char('l'), KeyCode::Char('l')] {
        press(&mut app, code);
    }
    assert_eq!(lit(&app).as_deref(), Some("Track 3"));
    // One the filter hides, then one before the cursor with a view over the
    // row, then the cursor's own.
    deleted(&mut app, "0");
    assert_eq!(lit(&app).as_deref(), Some("Track 3"));
    press(&mut app, KeyCode::Char('w'));
    deleted(&mut app, "1");
    press(&mut app, KeyCode::Esc);
    assert_eq!(lit(&app).as_deref(), Some("Track 3"));
    deleted(&mut app, "3");
    assert_eq!(lit(&app).as_deref(), Some("Track 4"));
    app.status = None;
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Track 2") && !screen.contains("Track 1") && !screen.contains("Track 3"),
        "{screen}"
    );
}
