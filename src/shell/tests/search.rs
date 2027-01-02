use super::*;

#[test]
fn enter_opens_the_artist_and_album_rows_of_top_results() {
    // Reported: the profiles and albums drawn in Top Results could not
    // be entered. `selected_card` refused the whole tab, so enter had
    // nothing to open — even though Top draws the same cards the
    // Artists and Albums tabs do, and moving through them worked.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    // The results are only taken when they answer the query that is
    // typed, so the query has to be there.
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    assert_eq!(
        searchview::Tab::from_index(app.search.as_ref().unwrap().tab),
        searchview::Tab::Top,
        "search opens on Top"
    );

    // The artist row is drawn first, so that is where the selection is.
    app.search.as_mut().unwrap().top = searchview::TopSection::Artists;
    assert!(
        matches!(app.selected_collection(), Some(Collection::Artist(_))),
        "the highlighted artist is what enter opens, got {:?}",
        app.selected_collection()
    );
    app.update(Action::ActivateSelection);
    assert!(app.open.is_some(), "and it opened");

    // The album row, the other half of the report.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.search.as_mut().unwrap().top = searchview::TopSection::Albums;
    assert!(
        matches!(app.selected_collection(), Some(Collection::Album(_))),
        "the highlighted album, got {:?}",
        app.selected_collection()
    );
    app.update(Action::ActivateSelection);
    assert!(app.open.is_some(), "and it opened too");
}

#[test]
fn top_results_start_on_the_first_section_drawn() {
    // Reported: after a search nothing was highlighted, j and k seemed to
    // do nothing, and Enter played a track nobody could see. The selection
    // started in the tracks, the last of three sections, on a page that
    // shows two from the top.
    let cases = [
        (true, true, "Artist 0"),
        (false, true, "Album 0"),
        (false, false, "Track 0"),
    ];
    for (artists, albums, first) in cases {
        let mut app = signed_in(sidebar::Section::Music);
        app.update(Action::BeginSearch);
        for c in "daft punk".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        let mut results = some_results();
        if !artists {
            results.artists.clear();
        }
        if !albums {
            results.albums.clear();
        }
        key(&mut app, KeyCode::Enter);
        app.update(Action::SearchLoaded(Box::new(results)));
        let screen = drawn(&mut app);
        let chosen = match app.selected_collection() {
            Some(Collection::Artist(_)) => app.selected_card().map(|c| c.title),
            Some(Collection::Album(_)) => app.selected_card().map(|c| c.title),
            _ => app.selected_track().map(|t| t.title),
        };
        assert_eq!(chosen.as_deref(), Some(first), "{screen}");
        assert!(screen.contains(first), "{first} is drawn:\n{screen}");
    }
}

#[test]
fn enter_plays_the_search_row_the_sort_put_under_the_selection() {
    // Enter queued the results in the order they came, at the place the
    // sorted list had the selection: the queue stood on another track
    // than the one lit, and the next key played the results' next.
    // Top's tracks are two sections down; the Tracks tab is the next tab.
    for (tab, keys) in [
        ("Top", vec![KeyCode::Char('j'), KeyCode::Char('j')]),
        ("Tracks", vec![KeyCode::Tab]),
    ] {
        let mut app = signed_in(sidebar::Section::Music);
        app.update(Action::BeginSearch);
        for c in "daft punk".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        key(&mut app, KeyCode::Enter);
        app.update(Action::SearchLoaded(Box::new(some_results())));
        drawn(&mut app);
        for k in keys {
            press(&mut app, k);
        }
        press(&mut app, KeyCode::Char('I'));
        let screen = drawn(&mut app);
        let rows: Vec<&str> = screen.lines().filter(|l| l.contains("Track ")).collect();
        let lit = rows
            .iter()
            .position(|l| l.contains('▐'))
            .unwrap_or_else(|| panic!("{tab}: a lit row:\n{screen}"));
        let title = |row: &str| row.find("Track ").map(|i| row[i..i + 7].to_string());
        let (list, at) = app.selected_list();
        let queued = |i: usize| Some(list[i].title.clone());
        assert_eq!(
            queued(at),
            title(rows[lit]),
            "{tab}: from the lit row:\n{screen}"
        );
        assert_eq!(
            queued(at + 1),
            title(rows[lit + 1]),
            "{tab}: then the next:\n{screen}"
        );
        assert_eq!(list[at].title, "Track 5", "{tab}: sorted Z to A");
    }
}

#[test]
fn a_track_in_top_results_still_plays_rather_than_opening() {
    // The track list is read by `selected_track`; a track has nothing
    // to open, and saying otherwise would have enter open a view for
    // something that should simply play.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.search.as_mut().unwrap().top = searchview::TopSection::Tracks;

    assert!(app.selected_collection().is_none(), "nothing to open");
    assert!(!app.on_grid(), "and the keys move it as a list");
    assert!(
        app.selected_track().is_some(),
        "the highlighted track is what enter plays"
    );
}

#[test]
fn the_search_box_opens_over_a_page_and_closes_back_onto_it() {
    // `s` on an album left the album drawn over the box, with the keys
    // still moving through its tracks.
    let mut app = signed_in(sidebar::Section::Albums);
    app.artist.page = Some(crate::library::ArtistPage {
        name: "Section.80".into(),
        ..Default::default()
    });
    app.last_main_width = 100;
    app.last_main_height = 40;

    app.update(Action::BeginSearch);
    assert!(
        matches!(app.showing(), Showing::Search(_)),
        "the box is on top"
    );
    let text = geometry::text(&geometry::draw(120, 40, |f, _a, _p| draw(f, &mut app)));
    assert!(text.contains("Search"), "the box is drawn:\n{text}");
    assert!(
        !text.contains("Section.80"),
        "and the page is not drawn over it:\n{text}"
    );

    app.update(Action::CloseSearch);
    assert_eq!(
        app.showing(),
        Showing::Artist,
        "closing the box gives the page back"
    );
}

#[test]
fn a_on_a_track_found_opens_the_artists_page_the_search_was_opened_over() {
    // Their page stays open under the search, out of sight: the key took it
    // for the one on screen, and did nothing.
    let mut app = with_artist_open();
    app.artist.page.as_mut().expect("open").id = "42".into();
    let mut results = some_results();
    results.tracks[0].artists = credits(&[("42", "Daft Punk")]);
    search_over(&mut app, results, searchview::Tab::Tracks);
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(app.showing(), Showing::Loading);
    assert!(drawn(&mut app).contains("Daft Punk"));

    // Held down it opens them once, and back goes through the results.
    let depth = app.back.len();
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(app.back.len(), depth);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Tracks));
}

#[test]
fn c_w_and_r_on_a_track_found_open_the_album_song_or_radio_the_search_was_opened_over() {
    let mut results = some_results();
    let track = &mut results.tracks[0];
    (track.id, track.album_id) = ("9".into(), Some("7".into()));
    let under = [
        ('c', Collection::Album("7".into())),
        ('w', Collection::Song("9".into())),
        ('R', Collection::Radio("9".into())),
    ];
    let opened = under.map(|(c, target)| {
        let mut app = signed_in(sidebar::Section::Albums);
        let title = "Discovery".to_string();
        app.open_for(Some(target.clone()), false, title, String::new(), None);
        search_over(&mut app, results.clone(), searchview::Tab::Tracks);
        press(&mut app, KeyCode::Char(c));
        let open = app.open.as_ref().and_then(|open| open.target.as_ref());
        app.showing() == Showing::Loading && open == Some(&target)
    });
    assert_eq!(opened, [true; 3], "c, w and R");
}

#[test]
fn typing_in_the_search_box_is_text_not_commands() {
    // Same trap as the filter box: "q" has to be a letter while a query
    // is being typed, or the app quits mid-word.
    let mut app = signed_in(sidebar::Section::Music);
    assert!(matches!(
        key(&mut app, KeyCode::Char('s')),
        Some(Action::BeginSearch)
    ));
    app.update(Action::BeginSearch);

    for c in ['q', 'u', 'e'] {
        assert!(
            key(&mut app, KeyCode::Char(c)).is_none(),
            "{c} must not act"
        );
    }
    assert_eq!(app.search.as_ref().map(|s| s.query.as_str()), Some("que"));
    assert!(!app.should_quit, "typing q must not have quit");

    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.search.as_ref().map(|s| s.query.as_str()), Some("qu"));
}

#[test]
fn enter_runs_the_query_and_hands_the_keys_back() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "  daft ".chars() {
        key(&mut app, KeyCode::Char(c));
    }

    match key(&mut app, KeyCode::Enter) {
        Some(Action::RunSearch(q)) => assert_eq!(q, "daft", "the words alone"),
        other => panic!("expected a search for \"daft\", got {other:?}"),
    }
    assert!(
        !app.search.as_ref().unwrap().typing,
        "the box gives the keyboard back, so j and k drive the results"
    );
}

#[test]
fn escape_leaves_search_rather_than_only_the_box() {
    // A box with no way back to the app would be a trap.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    assert!(matches!(
        key(&mut app, KeyCode::Esc),
        Some(Action::CloseSearch)
    ));
    app.update(Action::CloseSearch);
    assert!(app.search.is_none());
    assert!(!app.should_quit, "and it did not quit the app");
}

#[test]
fn results_for_a_query_the_user_has_retyped_are_dropped() {
    // The request is slow enough that a reply can land after the query
    // has changed; it must not appear under text that did not produce it.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "kendrick".chars() {
        key(&mut app, KeyCode::Char(c));
    }

    app.update(Action::SearchLoaded(Box::new(some_results())));
    assert!(
        app.search.as_ref().unwrap().results.is_empty(),
        "results for \"daft punk\" do not belong to \"kendrick\""
    );
}

#[test]
fn a_search_still_out_is_waited_for_no_more_once_the_box_reads_other_words() {
    // What it finds is dropped, and its failure names words no longer
    // there: "Searching…" would stay up with nothing on its way.
    let mut app = signed_in(sidebar::Section::Music);
    send_search(&mut app, "daft");
    press(&mut app, KeyCode::Char('s'));
    press(&mut app, KeyCode::Char(' '));
    assert!(drawn(&mut app).contains("Searching"), "the same words");
    press(&mut app, KeyCode::Char('p'));
    app.update(Action::SearchFailed {
        query: "daft".into(),
        message: "rate limited".into(),
    });
    let screen = drawn(&mut app);
    assert!(screen.contains("daft p"), "{screen}");
    assert!(!screen.contains("Searching"), "{screen}");
}

#[test]
fn results_for_the_query_on_screen_are_shown() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    assert_eq!(app.search.as_ref().unwrap().results.tracks.len(), 6);
}

#[test]
fn j_and_k_reach_the_search_list_through_the_keys() {
    // The bug this is here for: the earlier tests called `update`
    // directly, so they never went through `on_key` — where "j" asked
    // `on_home()`, got true because the sidebar was still on Music, and
    // emitted RowNext. That moved the home carousels behind the search
    // view while the results sat still.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Enter);
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.last_main_height = 30;

    assert!(
        matches!(key(&mut app, KeyCode::Char('j')), Some(Action::TrackNext)),
        "j must drive the search list, not the home page behind it"
    );
    assert!(matches!(
        key(&mut app, KeyCode::Char('k')),
        Some(Action::TrackPrevious)
    ));

    // And the action actually moves the search selection: down out of the
    // artists, where Top results starts, into the albums, the tracks, and
    // along them.
    app.last_main_width = 100;
    for (section, track) in [("Albums", 0), ("Tracks", 0), ("Tracks", 1)] {
        app.update(Action::TrackNext);
        let state = app.search.as_ref().unwrap();
        assert_eq!(format!("{:?}", state.top), section);
        assert_eq!(state.tracks.selected, track, "in {section}");
    }
}

#[test]
fn search_is_neither_the_home_page_nor_a_grid() {
    // Both predicates read the sidebar's section, which does not move
    // when search opens.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    assert!(!app.on_home(), "search is not the home page");

    let mut app = signed_in(sidebar::Section::Albums);
    app.update(Action::BeginSearch);
    assert!(!app.on_grid(), "search is not the album grid");
}

#[test]
fn moving_runs_down_the_chosen_tabs_list() {
    // Each tab is one of the app's own views, so the selection lives in
    // that view's state and follows its movement rules.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_height = 30;
    app.last_main_width = 100;

    app.update(Action::NextSearchTab); // Tracks
    assert_eq!(app.search.as_ref().unwrap().tab, 1);

    for _ in 0..3 {
        app.update(Action::TrackNext);
    }
    assert_eq!(app.search.as_ref().unwrap().tracks.selected, 3);

    app.update(Action::TrackPrevious);
    assert_eq!(app.search.as_ref().unwrap().tracks.selected, 2);
}

#[test]
fn the_selection_stops_at_both_ends_of_a_tab() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_height = 30;
    app.last_main_width = 100;
    app.update(Action::NextSearchTab); // Tracks

    for _ in 0..20 {
        app.update(Action::TrackPrevious);
    }
    assert_eq!(
        app.search.as_ref().unwrap().tracks.selected,
        0,
        "stops at the top"
    );

    for _ in 0..40 {
        app.update(Action::TrackNext);
    }
    let len = searchview::track_rows(
        &app.search.as_ref().unwrap().results,
        searchview::Tab::Tracks,
    )
    .len();
    assert_eq!(
        app.search.as_ref().unwrap().tracks.selected,
        len - 1,
        "and at the last row rather than past it"
    );
}

#[test]
fn the_selection_stops_on_the_last_card_of_each_grid() {
    // As many as there are of its kind: past them it would be on no card.
    for (tab, last) in [
        (searchview::Tab::Albums, "Album 6"),
        (searchview::Tab::Artists, "Artist 4"),
        (searchview::Tab::Playlists, "Playlist 2"),
    ] {
        let mut results = some_results();
        results.albums.truncate(7);
        results.artists.truncate(5);
        results.playlists.truncate(3);
        let mut app = signed_in(sidebar::Section::Music);
        search_over(&mut app, results, tab);
        for _ in 0..20 {
            press(&mut app, KeyCode::Char('l'));
        }
        let buf = geometry::draw(100, 40, |f, _, _| draw(f, &mut app));
        let lit = geometry::text_on(&buf, app.palette.selection);
        assert!(lit.contains(last), "{last}: {lit}");
    }
}

#[test]
fn each_tab_keeps_its_own_place() {
    // Every tab is a different view with its own state, so coming back
    // to one finds it where it was left rather than at the top.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_height = 30;
    app.last_main_width = 100;

    app.update(Action::NextSearchTab); // Tracks
    for _ in 0..3 {
        app.update(Action::TrackNext);
    }
    assert_eq!(app.search.as_ref().unwrap().tracks.selected, 3);

    // Round every tab and back to Tracks.
    for _ in 0..searchview::Tab::ALL.len() {
        app.update(Action::NextSearchTab);
    }
    assert_eq!(app.search.as_ref().unwrap().tab, 1, "back on Tracks");
    assert_eq!(
        app.search.as_ref().unwrap().tracks.selected,
        3,
        "and where it was left"
    );
}

#[test]
fn enter_in_search_plays_the_result_not_a_library_track() {
    // Both lists are indexed by the same selection, so reading the
    // library in search played whatever track happened to sit at that
    // index in a list nothing was showing.
    let mut app = signed_in(sidebar::Section::Music);
    app.tracks = some_tracks(&["A library track", "Another", "A third"]);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.update(Action::NextSearchTab); // Tracks
    app.update(Action::TrackNext);

    let picked = app.selected_track().expect("a track");
    assert_eq!(
        picked.title, "Track 1",
        "the highlighted search result, not a library track"
    );
}

#[test]
fn enter_outside_search_still_plays_the_filtered_library_row() {
    // On the Tracks section, where the library is what is drawn. It
    // was asserted on the home page, which is a page of cards: reading
    // the library there was the bug that made `A` and `c` act on a
    // favourite nobody could see.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["A library track", "Another", "A third"]);
    app.update(Action::TrackNext);
    assert_eq!(
        app.selected_track().expect("a track").title,
        "Another",
        "the library list is untouched by the search path"
    );
}

#[test]
fn the_search_selection_stays_inside_the_rows_that_are_drawn() {
    // The view draws into the pane minus its own header, but scrolling
    // was measured against the whole pane — so the selection ran below
    // the last drawn row, which is where the now-playing bar is.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let mut results = some_results();
    results.tracks = some_tracks(&["T0", "T1", "T2", "T3", "T4", "T5", "T6", "T7", "T8", "T9"]);
    app.update(Action::SearchLoaded(Box::new(results)));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 24;
    app.update(Action::NextSearchTab); // Tracks

    // Walk to the bottom of the list.
    for _ in 0..20 {
        app.update(Action::TrackNext);
    }

    let state = app.search.as_ref().unwrap();
    let body = app.last_main_height - searchview::HEADER_ROWS;
    let drawn = tracklist::visible_rows_of(body, None, tracklist::Chrome::Bare);
    assert!(drawn > 0, "the pane draws some rows");
    assert!(
        state.tracks.selected < state.tracks.offset + drawn,
        "selected row {} is past the last drawn row ({} + {}), so it sits \
         under the now-playing bar",
        state.tracks.selected,
        state.tracks.offset,
        drawn
    );
}

#[test]
fn moving_down_top_results_walks_out_of_one_section_into_the_next() {
    // Every section was drawn but only the tracks took the keys, so the
    // cursor could never reach the artists or albums above them.
    use searchview::TopSection;
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 40;
    // Top results is tab 0, where the selection starts.
    assert_eq!(app.search.as_ref().unwrap().tab, 0);

    // Starts in the artists, the first section drawn.
    app.search.as_mut().unwrap().top = TopSection::Artists;
    app.update(Action::TrackNext);
    assert_eq!(
        app.search.as_ref().unwrap().top,
        TopSection::Albums,
        "down out of the artists lands in the albums"
    );
    app.update(Action::TrackNext);
    assert_eq!(
        app.search.as_ref().unwrap().top,
        TopSection::Tracks,
        "and again into the tracks"
    );

    // Back up through them.
    app.update(Action::TrackPrevious);
    assert_eq!(
        app.search.as_ref().unwrap().top,
        TopSection::Albums,
        "up off the first track returns to the albums"
    );
    app.update(Action::TrackPrevious);
    assert_eq!(app.search.as_ref().unwrap().top, TopSection::Artists);
}

#[test]
fn moving_into_top_results_scrolls_each_section_into_a_short_window() {
    // The page was taken to show two sections whatever its height: in a
    // window of thirty rows the albums filled it, and j moved into tracks
    // drawn below the bar.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Enter);
    app.update(Action::SearchLoaded(Box::new(some_results())));
    drawn(&mut app);
    for (section, name) in [("Albums", "Album 0"), ("Tracks", "Track 0")] {
        press(&mut app, KeyCode::Char('j'));
        let screen = drawn(&mut app);
        assert!(
            screen.contains(section),
            "{section} is on screen:\n{screen}"
        );
        assert!(screen.contains(name), "{name} is on screen:\n{screen}");
    }
    let screen = drawn(&mut app);
    let lit = screen
        .lines()
        .find(|l| l.contains('\u{2590}') && l.contains("Track "));
    assert!(lit.is_some_and(|l| l.contains("Track 0")), "{screen}");
}

/// The search page drawn in a window `height` rows high.
fn drawn_at(app: &mut App, height: u16) -> String {
    let backend = ratatui::backend::TestBackend::new(100, height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    geometry::text(terminal.backend().buffer())
}

/// Whether a section's heading is drawn: the first word on its line of the
/// main pane, which the tab of the same name never is.
fn heading_drawn(screen: &str, name: &str) -> bool {
    screen.lines().any(|line| {
        let pane = line.split_once('\u{2502}').map_or(line, |(_, pane)| pane);
        pane.split_whitespace().next() == Some(name)
    })
}

/// The search for "daft punk" with an artist, an album and tracks found.
fn searched() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Enter);
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app
}

/// The track lit on the screen, if one is.
fn lit_track(screen: &str) -> Option<&str> {
    screen
        .lines()
        .find(|l| l.contains('\u{2590}') && l.contains("Track "))
}

#[test]
fn a_window_resized_under_top_results_keeps_the_selection_drawn_and_brings_back_what_fits() {
    // The page was scrolled only on a key: shrunk under a selection in the
    // tracks, it went on showing the artists and albums, and Enter played
    // a track off screen. Then it only ever scrolled down: made taller
    // again, it left the artists off the top over empty rows.
    let mut app = searched();
    drawn_at(&mut app, 70);
    press(&mut app, KeyCode::Char('j'));
    let tall = drawn_at(&mut app, 70);
    assert!(heading_drawn(&tall, "Artists"), "all of it fits:\n{tall}");
    let short = drawn_at(&mut app, 30);
    assert!(!heading_drawn(&short, "Artists"), "{short}");
    assert!(short.contains("Album 0"), "the albums whole:\n{short}");
    let tall = drawn_at(&mut app, 70);
    assert!(
        heading_drawn(&tall, "Artists"),
        "back with the room:\n{tall}"
    );
    press(&mut app, KeyCode::Char('j'));
    drawn_at(&mut app, 70);
    let short = drawn_at(&mut app, 30);
    assert!(
        lit_track(&short).is_some_and(|l| l.contains("Track 0")),
        "{short}"
    );
}

#[test]
fn a_track_picked_down_the_tracks_tab_is_drawn_lit_when_top_results_moves_into_them() {
    // Top's tracks share their selection with the Tracks tab, whose taller
    // list can leave it below the few rows Top draws: j into them lit a
    // track no one could see, and Enter played it.
    for height in 30..=70 {
        let mut app = searched();
        drawn_at(&mut app, height);
        press(&mut app, KeyCode::Tab);
        for _ in 0..5 {
            press(&mut app, KeyCode::Char('j'));
        }
        drawn_at(&mut app, height);
        for _ in 1..searchview::Tab::ALL.len() {
            press(&mut app, KeyCode::Tab);
        }
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('j'));
        let screen = drawn_at(&mut app, height);
        let lit = lit_track(&screen);
        assert!(
            lit.is_some_and(|l| l.contains("Track 5")),
            "{height} rows:\n{screen}"
        );
    }
}

#[test]
fn the_tracks_tab_keeps_its_own_room_after_the_selection_was_in_top_results_tracks() {
    // The list is scrolled to the selection as Top results draws it, in
    // the few rows Top leaves it; the Tracks tab, sharing the list, was
    // scrolled the same way and hid its first tracks with room to spare.
    for height in 30..=70 {
        let tracks_tab = |through_top: bool| {
            let mut app = searched();
            drawn_at(&mut app, height);
            if through_top {
                press(&mut app, KeyCode::Char('j'));
                press(&mut app, KeyCode::Char('j'));
                drawn_at(&mut app, height);
            }
            press(&mut app, KeyCode::Tab);
            for _ in 0..5 {
                press(&mut app, KeyCode::Char('j'));
            }
            drawn_at(&mut app, height)
        };
        assert_eq!(tracks_tab(true), tracks_tab(false), "{height} rows");
    }
}

#[test]
fn a_window_made_shorter_keeps_the_selected_track_of_the_tracks_tab_drawn() {
    // Scrolled on a key alone, the tab went on drawing its first tracks,
    // and Enter played one off the screen.
    let mut app = searched();
    let titles: Vec<String> = (0..30).map(|i| format!("Track {i}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    app.search.as_mut().unwrap().results.tracks = some_tracks(&titles);
    drawn_at(&mut app, 60);
    press(&mut app, KeyCode::Tab);
    for _ in 0..12 {
        press(&mut app, KeyCode::Char('j'));
    }
    let short = drawn_at(&mut app, 24);
    assert!(
        lit_track(&short).is_some_and(|l| l.contains("Track 12 ")),
        "{short}"
    );
}

#[test]
fn the_tracks_of_top_results_do_not_scroll_to_the_cursor_of_the_tracks_tab() {
    // They share it, but the keys are on the artists here, and the few rows
    // under those are for the best tracks found.
    let mut app = searched();
    drawn_at(&mut app, 50);
    press(&mut app, KeyCode::Tab);
    for _ in 0..5 {
        press(&mut app, KeyCode::Char('j'));
    }
    drawn_at(&mut app, 50);
    for _ in 1..searchview::Tab::ALL.len() {
        press(&mut app, KeyCode::Tab);
    }
    let top = drawn_at(&mut app, 50);
    assert!(!top.contains("Track 5"), "only a few fit:\n{top}");
    assert!(top.contains("Track 0"), "{top}");
}

/// The search for "daft punk" with nothing but playlists found.
fn found_only_playlists() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Enter);
    let mut results = some_results();
    results.tracks.clear();
    results.albums.clear();
    results.artists.clear();
    app.update(Action::SearchLoaded(Box::new(results)));
    app
}

#[test]
fn a_search_that_found_only_playlists_says_nothing_found_on_top_results() {
    // Top results draws no playlists, and with nothing else found it said
    // the pane was too short, in a pane of any height, where any other tab
    // with nothing of its kind says nothing was found.
    let mut app = found_only_playlists();
    let screen = drawn_at(&mut app, 50);
    assert!(!screen.contains("Pane too short"), "{screen}");
    assert!(screen.contains("Nothing found"), "{screen}");
}

#[test]
fn a_search_still_out_is_said_on_the_row_above_the_tabs() {
    let mut app = searched();
    app.update(Action::BeginSearch);
    for c in " live".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    let screen = drawn_at(&mut app, 50);
    let row = |what: &str| screen.lines().position(|line| line.contains(what));
    let tabs = row(" Top results ").expect("the tabs");
    assert_eq!(row("Searching"), Some(tabs - 1), "{screen}");
}

#[test]
fn no_card_found_is_marked_as_pinned() {
    let mut app = searched();
    press(&mut app, KeyCode::Tab);
    // Past the tracks, the three tabs of cards.
    for card in ["Album 0", "Artist 0", "Playlist 0"] {
        press(&mut app, KeyCode::Tab);
        let screen = drawn_at(&mut app, 50);
        assert!(screen.contains(card), "{screen}");
        assert!(!screen.contains('↥'), "{screen}");
    }
}

#[test]
fn a_tab_with_nothing_of_its_kind_says_searching_once_while_older_results_are_up() {
    // The row above the tabs says a search is out while older results are
    // up, and a tab with none of its kind among them said so again in its
    // body.
    let mut app = found_only_playlists();
    app.update(Action::BeginSearch);
    for c in " live".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    for tab in searchview::Tab::ALL {
        let screen = drawn_at(&mut app, 50);
        assert_eq!(screen.matches("Searching").count(), 1, "{tab:?}:\n{screen}");
        press(&mut app, KeyCode::Tab);
    }
}

#[test]
fn moving_into_top_results_tracks_gives_them_the_room_they_have_under_the_albums_alone() {
    // Counted on as soon as a row of them fit, the tracks could be left a
    // single line under the artists and the albums.
    let tracks = |screen: &str| screen.lines().filter(|l| l.contains("Track ")).count();
    let mut kept = Vec::new();
    for height in 30..=70 {
        // The page with the selection in the tracks.
        let page = |artists: bool| {
            let mut app = signed_in(sidebar::Section::Music);
            app.update(Action::BeginSearch);
            for c in "daft punk".chars() {
                key(&mut app, KeyCode::Char(c));
            }
            key(&mut app, KeyCode::Enter);
            let mut results = some_results();
            if !artists {
                results.artists.clear();
            }
            app.update(Action::SearchLoaded(Box::new(results)));
            drawn_at(&mut app, height);
            for _ in 0..1 + usize::from(artists) {
                press(&mut app, KeyCode::Char('j'));
            }
            let screen = drawn_at(&mut app, height);
            assert!(
                lit_track(&screen).is_some_and(|l| l.contains("Track 0")),
                "{height} rows:\n{screen}"
            );
            screen
        };
        let screen = page(true);
        assert_eq!(
            tracks(&screen),
            tracks(&page(false)),
            "{height} rows:\n{screen}"
        );
        // The artists stay in view where the tracks lose nothing to them.
        let artists = heading_drawn(&screen, "Artists");
        assert!(!artists || tracks(&screen) == 6, "{height} rows:\n{screen}");
        kept.push(artists);
    }
    assert!(
        kept.is_sorted() && kept[kept.len() - 1],
        "kept from some height on: {kept:?}"
    );
}

#[test]
fn moving_down_the_top_results_tracks_keeps_the_selection_on_screen() {
    // Reported: the selection ran below the pane instead of the list
    // scrolling to keep it in view. The list was scrolled against the
    // whole body, but it starts under two rows of covers.
    use searchview::TopSection;
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 30;
    app.search.as_mut().unwrap().top = TopSection::Albums;

    // Into the tracks: the page scrolls so they are on screen.
    app.update(Action::TrackNext);
    let state = app.search.as_ref().unwrap();
    assert_eq!(state.top, TopSection::Tracks);
    assert_eq!(state.top_scroll, 1, "the artists scroll off to make room");

    let body = app.search_body_height();
    let visible = tracklist::visible_rows_of(
        searchview::tracks_height(&state.results, state.top_scroll, body),
        None,
        tracklist::Chrome::Bare,
    );
    assert!(
        visible < some_results().tracks.len(),
        "the list has to scroll"
    );
    for _ in 0..some_results().tracks.len() {
        app.update(Action::TrackNext);
        let t = &app.search.as_ref().unwrap().tracks;
        assert!(
            t.selected >= t.offset && t.selected < t.offset + visible,
            "track {} is drawn: offset {} with {visible} visible",
            t.selected,
            t.offset
        );
    }
}

#[test]
fn see_all_on_a_top_results_row_opens_that_kinds_tab() {
    // The row's heading offers it when the cards run past the edge, and
    // the whole of what was found is on the kind's own tab.
    use searchview::TopSection;
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.search.as_mut().unwrap().top = TopSection::Albums;
    app.update(Action::SeeAll);
    assert_eq!(
        searchview::Tab::from_index(app.search.as_ref().unwrap().tab),
        searchview::Tab::Albums
    );
}

#[test]
fn h_and_l_run_along_a_top_results_card_row() {
    use searchview::TopSection;
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 40;
    app.search.as_mut().unwrap().top = TopSection::Artists;

    app.update(Action::SearchRight);
    assert_eq!(
        app.search.as_ref().unwrap().top_rows[searchview::TopSection::Artists as usize].selected,
        1,
        "l moves along the artist row"
    );
    app.update(Action::SearchLeft);
    assert_eq!(
        app.search.as_ref().unwrap().top_rows[searchview::TopSection::Artists as usize].selected,
        0
    );
}

#[test]
fn a_top_section_with_no_results_is_skipped_rather_than_entered() {
    // Moving into a section that is not drawn would park the cursor
    // somewhere invisible.
    use searchview::TopSection;
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let mut results = some_results();
    results.albums.clear();
    app.update(Action::SearchLoaded(Box::new(results)));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 40;
    app.search.as_mut().unwrap().top = TopSection::Artists;

    app.update(Action::TrackNext);
    assert_eq!(
        app.search.as_ref().unwrap().top,
        TopSection::Tracks,
        "with no albums, down from the artists reaches the tracks"
    );
}

#[test]
fn the_transport_keys_are_letters_while_a_query_is_being_typed() {
    // n, p, z and r are all letters someone will type into the search
    // box; bound unconditionally they would skip tracks mid-word.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in ['n', 'p', 'z', 'r'] {
        let action = key(&mut app, KeyCode::Char(c));
        assert!(
            !matches!(
                action,
                Some(Action::QueueNext)
                    | Some(Action::QueuePrevious)
                    | Some(Action::ToggleShuffle)
                    | Some(Action::CycleRepeat)
            ),
            "{c:?} types rather than driving the transport"
        );
    }
    assert_eq!(
        app.search.as_ref().unwrap().query,
        "npzr",
        "they all reached the box"
    );
}

#[test]
fn s_puts_the_keyboard_back_in_the_search_box() {
    // With search already open it did nothing, so the only way back to
    // the query was to close search and start over.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    // Enter runs the search and hands the keys to the results.
    key(&mut app, KeyCode::Enter);
    app.search.as_mut().unwrap().typing = false;

    assert!(
        matches!(key(&mut app, KeyCode::Char('s')), Some(Action::BeginSearch)),
        "s reaches the box from the results"
    );
    app.update(Action::BeginSearch);
    assert!(
        app.search.as_ref().unwrap().typing,
        "and it has the keyboard"
    );
    assert_eq!(
        app.search.as_ref().unwrap().query,
        "daft",
        "with the query still there to refine"
    );
}

#[test]
fn enter_opens_an_album_from_the_search_results() {
    // Search draws the app's own card grid, but the selection path did
    // not know it: `on_grid` was guarded on search being closed, so
    // enter fell through and opened nothing.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 30;
    for _ in 0..2 {
        app.update(Action::NextSearchTab); // Albums
    }

    assert!(app.on_grid(), "a card tab of search is a grid");
    let card = app.selected_card().expect("the highlighted card");
    assert!(
        card.title.starts_with("Album"),
        "and it is the one search is showing, found {:?}",
        card.title
    );
    assert!(
        matches!(app.selected_collection(), Some(Collection::Album(_))),
        "which enter opens"
    );

    // And it must actually open: the checks above stopped at the
    // selection, so enter opening nothing went unnoticed.
    app.update(Action::ActivateSelection);
    assert!(app.open.is_some(), "the album opened");
    assert!(
        app.search.is_none(),
        "and search stepped aside, or it draws over the view it opened"
    );

    // Escape comes back to the results, not to the section behind them:
    // the search was what the user was looking at.
    app.update(Action::CloseCollection);
    assert!(app.open.is_none(), "the album closed");
    let search = app.search.as_ref().expect("back in the results");
    assert_eq!(search.query, "daft punk", "with the query still typed");
    assert_eq!(
        searchview::Tab::from_index(search.tab),
        searchview::Tab::Albums,
        "and on the tab it was opened from"
    );
}

#[test]
fn enter_opens_a_playlist_and_an_artist_from_search_too() {
    // Albums were wired and checked; the other two card tabs go through
    // the same path, so they are held here rather than assumed.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 30;

    // Artists is tab 3, Playlists tab 4.
    for _ in 0..3 {
        app.update(Action::NextSearchTab);
    }
    assert!(
        matches!(app.selected_collection(), Some(Collection::Artist(_))),
        "an artist card opens their page"
    );

    app.update(Action::NextSearchTab);
    assert!(
        matches!(app.selected_collection(), Some(Collection::Playlist(_))),
        "and a playlist card opens the playlist"
    );
}

#[test]
fn enter_on_a_track_tab_of_search_is_not_a_card() {
    // Tracks and Top draw a list, so there is no card to open — enter
    // plays the row instead.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.update(Action::NextSearchTab); // Tracks

    assert!(!app.on_grid(), "a track tab is not a grid");
    assert!(app.selected_card().is_none(), "and has no card");
}

#[test]
fn a_is_a_letter_while_a_query_is_being_typed() {
    // Same trap as q: a binding that works everywhere would put an "a"
    // out of reach of the search box.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    assert!(
        !matches!(
            key(&mut app, KeyCode::Char('A')),
            Some(Action::ToggleFavourite)
        ),
        "A types rather than toggling while the box has the keyboard"
    );
}

#[test]
fn h_and_l_move_within_a_search_grid() {
    // They used to fall through to CarouselNext, which moved a row of
    // the home page that search was not drawing — so the keys did
    // nothing visible at all.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_height = 30;
    app.last_main_width = 100;
    for _ in 0..2 {
        app.update(Action::NextSearchTab); // Albums
    }

    // Through on_key, so the routing is what is under test and not just
    // the handler behind it.
    assert!(
        matches!(key(&mut app, KeyCode::Char('l')), Some(Action::SearchRight)),
        "l moves right in search, not along a home carousel"
    );
    app.update(Action::SearchRight);
    assert_eq!(
        app.search.as_ref().unwrap().albums.selected,
        1,
        "and lands on the next card"
    );

    assert!(matches!(
        key(&mut app, KeyCode::Char('h')),
        Some(Action::SearchLeft)
    ));
    app.update(Action::SearchLeft);
    assert_eq!(app.search.as_ref().unwrap().albums.selected, 0, "and back");
}

#[test]
fn an_album_opened_from_search_can_still_be_left() {
    // A result opened by mistake must not be a dead end. `h` is a
    // direction rather than a way out, so escape is what does it --
    // and it leaves the album rather than the search underneath, which
    // would take away both views at once.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 30;
    for _ in 0..2 {
        app.update(Action::NextSearchTab); // Albums
    }
    app.update(Action::ActivateSelection);
    assert!(app.open.is_some(), "the album is open");
    assert!(
        app.search.is_none(),
        "with the results on the stack under it"
    );
    assert!(matches!(key(&mut app, KeyCode::Esc), Some(Action::GoBack)));
    app.update(Action::GoBack);
    // And the search is still there, gone back to.
    assert!(app.search.is_some(), "the results were not closed as well");
}

#[test]
fn a_playlist_deleted_from_a_search_over_the_tracks_leaves_them_to_be_read_again() {
    // Closed by its deletion, it is stepped back from all the same: the
    // tracks under the search are read again, for one starred in it.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["A Song"]);
    let mut results = some_results();
    results.playlists = vec![owned_playlist("mine", "Mine", true)];
    search_over(&mut app, results, searchview::Tab::Playlists);
    press(&mut app, KeyCode::Enter);
    let close = app.update(Action::PlaylistEdited {
        message: "playlist deleted".into(),
        uuid: "mine".into(),
        deleted: true,
        count_delta: 0,
    });
    let read = app.update(close.expect("the playlist closes"));
    assert!(
        matches!(read, Some(Action::LoadList(sidebar::Section::Tracks))),
        "{read:?}"
    );
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Playlists));
}

/// Tracks holding Own Song, and Mine, a playlist holding Its Song, opened
/// over it from a search.
fn mine_opened_from_a_search() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Own Song"]);
    let mut results = some_results();
    results.playlists = vec![owned_playlist("mine", "Mine", true)];
    search_over(&mut app, results, searchview::Tab::Playlists);
    press(&mut app, KeyCode::Enter);
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: some_tracks(&["Its Song"]),
    });
    assert!(drawn(&mut app).contains("Its Song"));
    app
}

#[test]
fn a_search_begun_over_a_playlist_goes_on_as_the_playlist_is_deleted() {
    // Asked for before `s`, the deletion is answered as the words are typed:
    // the box went with the page under it, and the rest of them were
    // commands.
    let mut app = mine_opened_from_a_search();
    press(&mut app, KeyCode::Char('s'));
    press(&mut app, KeyCode::Char('d'));
    let close = app.update(playlist_deleted("mine"));
    app.update(close.expect("the playlist closes"));
    press(&mut app, KeyCode::Char('u'));
    let query = app.search.as_ref().map(|search| search.query.as_str());
    assert_eq!(query, Some("du"));
    press(&mut app, KeyCode::Esc);
    assert!(drawn(&mut app).contains("Own Song"));
    // The search the playlist was opened from is a step back, as it was.
    press(&mut app, KeyCode::Char('['));
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Playlists));
}

#[test]
fn a_search_left_over_a_playlist_deleted_since_is_come_back_to_without_it() {
    let mut app = mine_opened_from_a_search();
    // Its filter is not for the section's tracks either.
    for c in "/its".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    search_over(&mut app, some_results(), searchview::Tab::Albums);
    press(&mut app, KeyCode::Enter);
    app.update(playlist_deleted("mine"));
    press(&mut app, KeyCode::Char('['));
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Albums));
    press(&mut app, KeyCode::Esc);
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Own Song") && !screen.contains("Its Song"),
        "{screen}"
    );
}

#[test]
fn the_three_grid_tabs_each_hold_their_own_selection() {
    // Albums, Artists and Playlists are three separate grids. Pointing
    // them at one state looks right until you move in two of them.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_height = 30;
    app.last_main_width = 100;

    // Albums (tab 2): move down one row.
    for _ in 0..2 {
        app.update(Action::NextSearchTab);
    }
    assert_eq!(app.search.as_ref().unwrap().tab, 2, "on Albums");
    app.update(Action::TrackNext);
    let albums_at = app.search.as_ref().unwrap().albums.selected;
    assert!(albums_at > 0, "the album grid moved");

    // Artists (tab 3) starts at the top regardless of what Albums did.
    app.update(Action::NextSearchTab);
    assert_eq!(app.search.as_ref().unwrap().tab, 3, "on Artists");
    assert_eq!(
        app.search.as_ref().unwrap().artists.selected,
        0,
        "the artist grid has its own selection, untouched by Albums"
    );

    // Moving here must not disturb the album grid.
    app.update(Action::TrackNext);
    assert!(app.search.as_ref().unwrap().artists.selected > 0);
    assert_eq!(
        app.search.as_ref().unwrap().albums.selected,
        albums_at,
        "and Albums stayed where it was"
    );

    // Playlists (tab 4) is a third, independent grid.
    app.update(Action::NextSearchTab);
    assert_eq!(app.search.as_ref().unwrap().tab, 4, "on Playlists");
    assert_eq!(
        app.search.as_ref().unwrap().playlists.selected,
        0,
        "untouched by either of the other two"
    );
}

#[test]
fn new_results_start_every_tab_from_its_first_row() {
    // New results are a different list, even for the same query; a
    // position kept from the last one would point at something unrelated.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_height = 30;
    app.last_main_width = 100;
    app.update(Action::NextSearchTab);
    for _ in 0..3 {
        app.update(Action::TrackNext);
    }
    assert!(app.search.as_ref().unwrap().tracks.selected > 0);

    app.search.as_mut().unwrap().top = searchview::TopSection::Tracks;
    app.search.as_mut().unwrap().top_scroll = 2;

    // The same query sent again, with fresh results.
    app.update(Action::RunSearch("daft punk".into()));
    app.update(Action::SearchLoaded(Box::new(some_results())));
    let state = app.search.as_ref().unwrap();
    assert_eq!(state.tracks.selected, 0);
    assert_eq!(
        state.top,
        searchview::TopSection::Artists,
        "Top results starts where a first search does, on its first section"
    );
    assert_eq!(state.top_scroll, 0, "scrolled to its top");
}

#[test]
fn t_is_a_letter_while_a_query_is_being_typed() {
    // Searching for "the strokes" must not change tab three times.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "the".chars() {
        assert!(key(&mut app, KeyCode::Char(c)).is_none(), "{c} is text");
    }
    assert_eq!(app.search.as_ref().map(|s| s.query.as_str()), Some("the"));
    assert_eq!(app.search.as_ref().unwrap().tab, 0, "and no tab changed");
}

#[test]
fn tab_cycles_round_the_result_tabs() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    app.search.as_mut().unwrap().typing = false;

    for expected in 1..searchview::Tab::ALL.len() {
        assert!(matches!(
            key(&mut app, KeyCode::Tab),
            Some(Action::NextSearchTab)
        ));
        app.update(Action::NextSearchTab);
        assert_eq!(app.search.as_ref().unwrap().tab, expected);
    }
    app.update(Action::NextSearchTab);
    assert_eq!(app.search.as_ref().unwrap().tab, 0, "round to the first");
}

#[test]
fn o_on_the_search_tracks_tab_walks_only_the_columns_the_results_draw() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let mut results = some_results();
    for (i, t) in results.tracks.iter_mut().enumerate() {
        t.album = format!("Album {i}");
    }
    app.update(Action::SearchLoaded(Box::new(results)));
    app.search.as_mut().unwrap().typing = false;
    app.update(Action::NextSearchTab); // Tracks

    drawn(&mut app);
    for _ in 0..3 {
        key(&mut app, KeyCode::Char('O'));
    }
    let sort = app.search.as_ref().unwrap().tracks.sort;
    assert_eq!(
        sort,
        Some(tracklist::Column::Album),
        "results span albums, so the album column is there"
    );
    key(&mut app, KeyCode::Char('O'));
    let sort = app.search.as_ref().unwrap().tracks.sort;
    assert_eq!(
        sort,
        Some(tracklist::Column::Duration),
        "but no result carries an added date, so that column is skipped"
    );
}

/// Search for "daft punk" from the results, with `found` coming back.
fn search_again(app: &mut App, found: crate::search::Results) {
    press(app, KeyCode::Char('s'));
    press(app, KeyCode::Enter);
    app.update(Action::SearchLoaded(Box::new(found)));
}

/// Search results for "daft punk", turned to the Artists tab.
fn on_artists() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    app.update(Action::SearchLoaded(Box::new(some_results())));
    // Only Top results' rows have a "See all".
    let screen = drawn(&mut app);
    assert!(
        screen.contains("See all"),
        "the first search opens on Top results\n{screen}"
    );
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('t'));
    }
    app
}

#[test]
fn a_new_search_lands_on_the_tab_that_was_showing() {
    // Every result reset the view to Top results, so a run of artist
    // searches meant pressing t back to Artists after each one.
    let mut app = on_artists();
    press(&mut app, KeyCode::Char('j'));
    assert_ne!(app.search.as_ref().unwrap().artists.selected, 0);

    search_again(&mut app, some_results());
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Artist 0") && !screen.contains("See all"),
        "still on Artists, not back on Top results\n{screen}"
    );
    assert_eq!(
        app.search.as_ref().unwrap().artists.selected,
        0,
        "the new results start from their first artist"
    );
}

#[test]
fn a_kept_tab_the_new_search_left_empty_says_so() {
    let mut app = on_artists();
    let no_artists = crate::search::Results {
        artists: Vec::new(),
        ..some_results()
    };
    search_again(&mut app, no_artists);
    let screen = drawn(&mut app);
    assert!(screen.contains("Nothing found"), "{screen}");
}

#[test]
fn a_kind_a_search_failed_for_is_said_beside_the_results_it_still_shows() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.update(Action::Error(
        "the playlist search failed: rate limited".into(),
    ));
    let screen = drawn(&mut app);
    assert!(screen.contains("Artist 0"), "the results stay:\n{screen}");
    assert!(
        screen.contains("the playlist search failed: rate limited"),
        "and the failure is said:\n{screen}"
    );
}

/// The Albums tab of a search for "daft punk", the first album crediting
/// `artists`.
fn on_albums_found(artists: Vec<crate::domain::Credit>) -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let mut results = some_results();
    results.albums[0].artists = artists;
    app.update(Action::SearchLoaded(Box::new(results)));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 30;
    for _ in 0..2 {
        app.update(Action::NextSearchTab);
    }
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Albums));
    app
}

#[test]
fn c_and_a_on_an_album_found_open_the_album_and_its_artist() {
    // Reported: both keys did nothing on the albums of a search. They
    // read the selected track, and an album's card is none.
    let mut app = on_albums_found(credits(&[("ar-1", "Daft Punk")]));
    let open = key(&mut app, KeyCode::Char('c')).expect("c on the album");
    app.update(open);
    assert_eq!(
        app.open.as_ref().and_then(|o| o.target.clone()),
        Some(Collection::Album("0".into())),
        "the album, as enter opens it"
    );
    assert!(drawn(&mut app).contains("Album 0"));

    app.update(Action::CloseCollection);
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Albums));
    let open = key(&mut app, KeyCode::Char('a')).expect("a on the album");
    app.update(open);
    let open = app.open.as_ref().expect("an artist is open");
    assert_eq!(open.target, Some(Collection::Artist("ar-1".into())));
    assert!(open.round_cover, "an artist's picture is round");
    assert!(drawn(&mut app).contains("Daft Punk"));
}

#[test]
fn a_on_an_album_crediting_several_artists_asks_which() {
    let mut app = on_albums_found(credits(&[
        ("ar-1", "Daft Punk"),
        ("ar-2", "Pharrell Williams"),
    ]));
    let open = key(&mut app, KeyCode::Char('a')).expect("a on the album");
    app.update(open);
    assert!(app.open.is_none(), "nothing opened yet");
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Pharrell Williams"),
        "the list of both is up:\n{screen}"
    );
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.open.as_ref().and_then(|o| o.target.clone()),
        Some(Collection::Artist("ar-2".into())),
        "the one picked"
    );
}

#[test]
fn a_on_an_album_whose_artists_have_no_page_does_nothing() {
    let mut app = on_albums_found(Vec::new());
    assert!(key(&mut app, KeyCode::Char('a')).is_none());
    assert!(app.artist_pick.is_none());
}

#[test]
fn c_on_an_artist_or_a_playlist_found_does_nothing() {
    // `c` opens an album: on a card that is none, it is not enter.
    let mut app = on_albums_found(Vec::new());
    for tab in [searchview::Tab::Artists, searchview::Tab::Playlists] {
        app.update(Action::NextSearchTab);
        assert_eq!(app.showing(), Showing::Search(tab));
        assert!(app.what_enter_opens().is_some(), "enter would open it");
        assert!(key(&mut app, KeyCode::Char('c')).is_none(), "on {tab:?}");
    }
}

#[test]
fn what_a_search_found_shows_as_it_lands_and_its_whole_answer_keeps_the_place_reached() {
    // Sonora shows each kind a search finds as it lands, rather than
    // nothing until the slowest has answered.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    let mut tracks = some_results();
    tracks.albums.clear();
    tracks.artists.clear();
    app.update(Action::SearchPreview(Box::new(tracks)));
    let screen = drawn(&mut app);
    assert!(screen.contains("Track 0"), "{screen}");
    assert!(
        screen.contains("Searching"),
        "and more is on its way:\n{screen}"
    );
    // The rest lands: the place starts on the first section drawn.
    app.update(Action::SearchPreview(Box::new(some_results())));
    let lit = |app: &App| app.selected_card().map(|c| c.title);
    assert_eq!(lit(&app).as_deref(), Some("Artist 0"));
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Artist 1"));
    // The whole answer, the same rows with their portraits, leaves the
    // place where the keys took it.
    app.update(Action::SearchLoaded(Box::new(some_results())));
    assert_eq!(lit(&app).as_deref(), Some("Artist 1"));
    let screen = drawn(&mut app);
    assert!(!screen.contains("Searching"), "{screen}");
    // Searched again and answered whole at once, nothing shown before:
    // new rows, and the place starts over.
    press(&mut app, KeyCode::Char('l'));
    app.update(Action::RunSearch("daft punk".into()));
    app.update(Action::SearchLoaded(Box::new(some_results())));
    assert_eq!(lit(&app).as_deref(), Some("Artist 0"));
}

#[test]
fn the_place_starts_over_in_rows_not_shown_before_their_whole_answer() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let lit = |app: &App| app.selected_card().map(|c| c.title);
    let moved = |app: &mut App| {
        press(app, KeyCode::Char('l'));
        assert_eq!(lit(app).as_deref(), Some("Artist 1"));
    };
    press(&mut app, KeyCode::Enter);
    app.update(Action::SearchPreview(Box::new(some_results())));
    moved(&mut app);
    // The search failed half way; the next one answers whole at once.
    app.update(Action::SearchFailed {
        query: "daft punk".into(),
        message: "down".into(),
    });
    app.update(Action::RunSearch("daft punk".into()));
    app.update(Action::SearchLoaded(Box::new(some_results())));
    assert_eq!(lit(&app).as_deref(), Some("Artist 0"));
    // A second whole answer, as a query sent twice brings, has rows of its
    // own.
    moved(&mut app);
    let mut fewer = some_results();
    fewer.artists.truncate(1);
    app.update(Action::SearchLoaded(Box::new(fewer)));
    assert_eq!(lit(&app).as_deref(), Some("Artist 0"));
}

/// A search for "daft punk" left for the second artist it had found, its
/// albums and playlists still on their way.
fn left_for_an_artist_found() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    send_search(&mut app, "daft punk");
    let mut first = some_results();
    first.albums.clear();
    first.playlists.clear();
    app.update(Action::SearchPreview(Box::new(first)));
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Enter);
    assert!(app.open.is_some() && app.search.is_none(), "the artist's");
    app
}

#[test]
fn a_search_left_for_a_result_is_whole_once_come_back_to() {
    // The rest of its answer went to the search on screen alone: come back
    // to, it had what it was left with, and "Searching…" up for good.
    let mut app = left_for_an_artist_found();
    app.update(Action::SearchLoaded(Box::new(some_results())));
    press(&mut app, KeyCode::Esc);
    let screen = drawn_at(&mut app, 70);
    assert!(screen.contains("Album 0"), "{screen}");
    assert!(!screen.contains("Searching"), "{screen}");
    let lit = app.selected_card().map(|c| c.title);
    assert_eq!(lit.as_deref(), Some("Artist 1"), "the one it was left for");
}

#[test]
fn a_search_left_before_anything_landed_shows_what_it_found_once_come_back_to() {
    // Left for another section and come back to with `[`; left with `[`
    // for what was up before it and come back to with `]`.
    for (leave, back) in [('4', '['), ('[', ']')] {
        let mut app = signed_in(sidebar::Section::Music);
        press(&mut app, KeyCode::Char('3'));
        send_search(&mut app, "daft punk");
        press(&mut app, KeyCode::Char(leave));
        assert!(app.search.is_none(), "{leave} leaves it");
        app.update(Action::SearchLoaded(Box::new(some_results())));
        press(&mut app, KeyCode::Char(back));
        let screen = drawn(&mut app);
        assert!(screen.contains("Artist 0"), "with {back}:\n{screen}");
        assert!(!screen.contains("Searching"), "with {back}:\n{screen}");
    }
}

#[test]
fn a_search_that_failed_while_out_of_sight_no_longer_says_it_is_searching() {
    let mut app = left_for_an_artist_found();
    app.update(Action::SearchFailed {
        query: "daft punk".into(),
        message: "rate limited".into(),
    });
    let screen = drawn(&mut app);
    assert!(screen.contains("rate limited"), "{screen}");
    press(&mut app, KeyCode::Esc);
    let screen = drawn(&mut app);
    assert!(screen.contains("Artist 1"), "what it had found:\n{screen}");
    assert!(!screen.contains("Searching"), "{screen}");
}

#[test]
fn a_search_an_expired_session_was_refused_no_longer_says_it_is_searching() {
    // Its refusal says only that the session expired. On screen, then left
    // for an artist it had found.
    let mut app = signed_in(sidebar::Section::Music);
    send_search(&mut app, "daft punk");
    assert!(drawn(&mut app).contains("Searching"));
    app.update(Action::SessionExpired);
    app.update(Action::SessionOpened(sample_session()));
    let screen = drawn(&mut app);
    assert!(!screen.contains("Searching"), "{screen}");

    let mut app = left_for_an_artist_found();
    app.update(Action::SessionExpired);
    app.update(Action::SessionOpened(sample_session()));
    press(&mut app, KeyCode::Esc);
    let screen = drawn(&mut app);
    assert!(screen.contains("Artist 1"), "what it had found:\n{screen}");
    assert!(!screen.contains("Searching"), "{screen}");
}

#[test]
fn an_unrelated_error_does_not_end_the_wait_of_a_search() {
    // Whatever failed ended it: the page went blank with the answer still
    // on its way.
    let mut app = signed_in(sidebar::Section::Music);
    send_search(&mut app, "daft punk");
    app.update(Action::Error("the playlist could not be renamed".into()));
    let screen = drawn(&mut app);
    assert!(screen.contains("Searching"), "{screen}");
}

#[test]
fn the_first_kinds_a_search_finds_do_not_empty_a_finished_one_of_the_same_words() {
    let mut app = searched();
    press(&mut app, KeyCode::Enter);
    // Searched for again over the artist opened from the first.
    send_search(&mut app, "daft punk");
    let mut first = some_results();
    first.albums.clear();
    app.update(Action::SearchPreview(Box::new(first)));
    press(&mut app, KeyCode::Char('['));
    let screen = drawn_at(&mut app, 70);
    assert!(screen.contains("Album 0"), "{screen}");
    assert!(!screen.contains("Searching"), "{screen}");
}

#[test]
fn keys_pressed_while_a_search_lands_keep_their_place_in_the_rows_already_shown() {
    // Each kind that landed sent the place back to the first section, so
    // a key pressed meanwhile was lost and Enter opened a card never lit.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    let lit = |app: &App| app.selected_card().map(|c| c.title);
    let mut first = some_results();
    first.albums.clear();
    app.update(Action::SearchPreview(Box::new(first)));
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Artist 1"));
    // The albums land; the artists drawn are the same ones.
    app.update(Action::SearchPreview(Box::new(some_results())));
    assert_eq!(lit(&app).as_deref(), Some("Artist 1"));
    // An artist lands ahead of them, and the place is a card further on.
    let mut ahead = some_results();
    for (i, track) in ahead.tracks.iter_mut().enumerate() {
        track.id = crate::domain::TrackId::from(i as u64 + 1);
    }
    ahead.artists.insert(
        0,
        crate::library::Artist {
            id: "x".into(),
            name: "Artist X".into(),
            picture: None,
            added: None,
        },
    );
    app.update(Action::SearchPreview(Box::new(ahead.clone())));
    assert_eq!(lit(&app).as_deref(), Some("Artist 1"));
    // In the tracks too, through the whole answer.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('j'));
    let lit_track = |app: &App| app.selected_track().map(|t| t.title);
    assert_eq!(lit_track(&app).as_deref(), Some("Track 1"));
    app.update(Action::SearchLoaded(Box::new(ahead.clone())));
    assert_eq!(lit_track(&app).as_deref(), Some("Track 1"));
    // A track the answer no longer holds, as one deleted meanwhile.
    ahead.tracks.remove(1);
    app.update(Action::SearchLoaded(Box::new(ahead)));
    assert_eq!(lit_track(&app).as_deref(), Some("Track 0"));
}

#[test]
fn a_place_stays_on_its_row_as_others_land_around_it_and_on_the_first_where_it_was() {
    use searchview::TopSection;
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    let mut whole = some_results();
    for (i, track) in whole.tracks.iter_mut().enumerate() {
        track.id = crate::domain::TrackId::from(format!("t{i}").as_str());
    }
    let mut first = whole.clone();
    first.tracks.truncate(4);
    first.albums.truncate(4);
    first.artists.truncate(4);
    first.playlists.truncate(4);
    app.update(Action::SearchPreview(Box::new(first)));
    let state = app.search.as_mut().unwrap();
    (
        state.tracks.selected,
        state.albums.selected,
        state.artists.selected,
    ) = (1, 2, 3);
    let [artists, albums] = [TopSection::Artists, TopSection::Albums].map(|s| s as usize);
    (state.playlists.selected, state.top_rows[albums].selected) = (1, 2);
    state.top_rows[artists].selected = 3;
    state.top = searchview::TopSection::Tracks;
    let places = |app: &App| {
        let s = app.search.as_ref().unwrap();
        let rows = [s.tracks.selected, s.albums.selected, s.artists.selected];
        let cards = [s.playlists.selected, s.top_rows[albums].selected];
        (s.top, rows, cards, s.top_rows[artists].selected)
    };
    // Every kind grows behind the rows shown: every place stands, in Top
    // results' tracks too.
    app.update(Action::SearchPreview(Box::new(whole.clone())));
    let tracks = searchview::TopSection::Tracks;
    assert_eq!(places(&app), (tracks, [1, 2, 3], [1, 2], 3));
    // A row lands ahead of the ones shown in every kind: each place is a
    // row further, on the one it was on.
    let turn = |results: &mut crate::search::Results, by: usize| {
        results.tracks.rotate_right(by);
        results.albums.rotate_right(by);
        results.artists.rotate_right(by);
        results.playlists.rotate_right(by);
    };
    turn(&mut whole, 1);
    app.update(Action::SearchPreview(Box::new(whole.clone())));
    assert_eq!(places(&app), (tracks, [2, 3, 4], [2, 3], 4));
    // Sorted by O, it is on its song there as well.
    let state = app.search.as_mut().unwrap();
    state.tracks.sort = Some(tracklist::Column::Title);
    let lit = |app: &App| app.selected_track().map(|track| track.title);
    let was = lit(&app);
    turn(&mut whole, 1);
    app.update(Action::SearchPreview(Box::new(whole.clone())));
    assert_eq!(lit(&app), was);
    app.search.as_mut().unwrap().tracks.sort = None;
    // One on the first row is on the first still, which now fits better,
    // and one whose row is gone goes back there.
    let state = app.search.as_mut().unwrap();
    (state.tracks.selected, state.albums.selected) = (0, 0);
    turn(&mut whole, 1);
    whole.artists.clear();
    whole.playlists.truncate(1);
    app.update(Action::SearchLoaded(Box::new(whole)));
    let (_, rows, cards, artist) = places(&app);
    assert_eq!((rows, cards[0], artist), ([0, 0, 0], 0, 0));
}

#[test]
fn a_place_the_keys_left_on_the_first_section_follows_the_sections_landing_above_it() {
    use searchview::TopSection::{Albums, Artists, Tracks};
    let only = |kind: &str| {
        let mut results = some_results();
        if kind != "tracks" {
            results.tracks.clear();
        }
        if kind != "albums" {
            results.albums.clear();
        }
        results.artists.clear();
        if kind != "playlists" {
            results.playlists.clear();
        }
        results
    };
    // What landed first, the row the keys took the place to in Top
    // results, and the section it is in once the rest has landed.
    let cases = [
        ("playlists", None, Artists),
        ("tracks", None, Artists),
        ("tracks", Some(1), Tracks),
        ("albums", None, Artists),
        ("albums", Some(1), Albums),
    ];
    for (first, moved, ends_in) in cases {
        let mut app = signed_in(sidebar::Section::Music);
        app.update(Action::BeginSearch);
        for c in "daft punk".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        app.update(Action::SearchPreview(Box::new(only(first))));
        let state = app.search.as_mut().unwrap();
        if let Some(row) = moved {
            state.tracks.selected = row;
            state.top_rows[searchview::TopSection::Albums as usize].selected = row;
        }
        app.update(Action::SearchPreview(Box::new(some_results())));
        let top = app.search.as_ref().unwrap().top;
        assert_eq!(top, ends_in, "{first} first, moved to {moved:?}");
    }
}

#[test]
fn a_place_in_a_section_no_longer_drawn_goes_to_the_first_one_drawn() {
    // As when the second answer to a query sent twice has no artists.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    app.update(Action::SearchLoaded(Box::new(some_results())));
    let mut no_artists = some_results();
    no_artists.artists.clear();
    app.update(Action::SearchLoaded(Box::new(no_artists)));
    let lit = app.selected_card().map(|c| c.title);
    assert_eq!(lit.as_deref(), Some("Album 0"));
}

#[test]
fn s_over_the_lyrics_or_the_comments_shuts_them_as_the_box_opens() {
    // What was typed went into a box out of sight under them, and the keys
    // that shut them were letters of it.
    for pane in ['L', 'W'] {
        let mut app = signed_in(sidebar::Section::Tracks);
        press(&mut app, KeyCode::Char(pane));
        let under = drawn(&mut app);
        press(&mut app, KeyCode::Char('s'));
        for c in "Lola".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        let text = drawn(&mut app);
        assert!(!under.contains("Lola") && text.contains("Lola"), "{text}");
        assert!(!text.contains("Nothing is playing"), "{text}");
        press(&mut app, KeyCode::Esc);
        assert!(!drawn(&mut app).contains("Nothing is playing"), "{pane}");
    }
}
