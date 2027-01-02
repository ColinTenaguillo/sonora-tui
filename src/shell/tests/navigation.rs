use super::*;

#[test]
fn a_view_opened_from_another_section_leaves_the_tracks_section_its_rows() {
    // They went as an album or a genre took the pane, read before it was
    // opened or while it was up, and the section stayed empty until every
    // song of the library had been downloaded again.
    let songs = [1, 2, 3, 4];
    for (genre, read_first) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut app = signed_in(sidebar::Section::Explore);
        app.update(Action::ExploreLoaded(rows_of(&["Pop"])));
        if read_first {
            read(&mut app, &songs, 1);
        }
        if genre {
            let card = &mut app.explore.rows[0].cards[0];
            card.target = Some(carousel::Target::Page("pages/pop".into()));
        }
        press(&mut app, KeyCode::Enter);
        if genre {
            let (request, title) = (open_request(&app), "Pop".to_owned());
            let home = rows_of(&["Pop playlists"]);
            app.update(Action::PageLoaded {
                request,
                title,
                home,
            });
        }
        if !read_first {
            read(&mut app, &songs, 1);
        }
        let asked = app.update(Action::GoToSection(sidebar::Section::Tracks));
        let screen = drawn(&mut app);
        assert!(
            screen.contains("Song 1") && screen.contains("Song 4"),
            "genre {genre}, read first {read_first}:\n{screen}"
        );
        // Read again all the same, for a song starred in the view.
        assert!(
            matches!(asked, Some(Action::LoadList(sidebar::Section::Tracks))),
            "{asked:?}"
        );
    }
}

#[test]
fn a_section_being_read_or_read_as_empty_is_asked_for_again_by_u_alone() {
    use sidebar::Section::{Albums, Explore, Music, Playlists, Profiles, Radio, Tracks};
    let session = sample_session();
    let no_tracks = Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: None,
        asked: 1,
    };
    let no_station = Action::StationsLoaded {
        from: session.clone(),
        stations: Vec::new(),
    };
    let lists = [
        (Music, "LoadHome", Action::HomeLoaded(Box::default())),
        (
            Explore,
            "LoadExplore",
            Action::ExploreLoaded(Box::default()),
        ),
        (
            Playlists,
            "LoadList(Playlists)",
            Action::PlaylistsLoaded(Vec::new()),
        ),
        (Albums, "LoadList(Albums)", Action::AlbumsLoaded(Vec::new())),
        (Tracks, "LoadList(Tracks)", no_tracks),
        (
            Profiles,
            "LoadList(Profiles)",
            Action::ArtistsLoaded(Vec::new()),
        ),
        (Radio, "LoadStations", no_station),
    ];
    for (section, load, empty) in lists {
        let mut app = signed_in(section);
        app.session = Some(session.clone());
        let named = |asked: Option<Action>| asked.map(|a| format!("{a:?}")).unwrap_or_default();
        let come_back = |app: &mut App| {
            app.update(Action::GoToSection(sidebar::Section::Settings));
            named(app.update(Action::GoToSection(section)))
        };
        let first = come_back(&mut app);
        let on_its_way = come_back(&mut app);
        app.update(Action::LoadFailed {
            section,
            why: "down".into(),
        });
        let failed = come_back(&mut app);
        app.update(empty);
        let empty = come_back(&mut app);
        let by_u = named(key(&mut app, KeyCode::Char('u')));
        // A home read as empty is drawn from the library, and a list of
        // cards is read with their hearts and pins.
        let again = match section {
            Music => "LoadFavourites".to_owned(),
            Playlists | Albums | Profiles => load.replace("LoadList", "Refresh"),
            _ => load.to_owned(),
        };
        let asked = [first, on_its_way, failed, empty, by_u];
        assert_eq!(asked, [load, "", load, "", again.as_str()]);
    }
}

#[test]
fn a_list_read_as_empty_is_read_again_where_something_of_its_kind_has_a_heart() {
    // Asked for before the heart was given, or read before the service
    // lists it, which Apple Music does only a while after.
    use sidebar::Section::{Albums, Playlists, Profiles, Tracks};
    let followed = |what| Action::FollowChanged {
        what,
        name: "It".into(),
        following: true,
    };
    let hearted = hearted(some_tracks(&["It"]).remove(0).id, true);
    let no_tracks = Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: None,
        asked: 1,
    };
    let it = || "it".to_owned();
    for (section, heart, empty) in [
        (Tracks, hearted, no_tracks),
        (
            Playlists,
            followed(Favourable::Playlist(it())),
            Action::PlaylistsLoaded(Vec::new()),
        ),
        (
            Albums,
            followed(Favourable::Album(it())),
            Action::AlbumsLoaded(Vec::new()),
        ),
        (
            Profiles,
            followed(Favourable::Artist(it())),
            Action::ArtistsLoaded(Vec::new()),
        ),
    ] {
        let mut app = signed_in(section);
        app.update(Action::SessionReady);
        app.update(heart);
        app.update(empty);
        app.update(Action::GoToSection(sidebar::Section::Settings));
        let asked = app.update(Action::GoToSection(section));
        assert!(
            matches!(asked, Some(Action::LoadList(again)) if again == section),
            "{section:?}: {asked:?}"
        );
    }
}

#[test]
fn tracks_in_hand_are_not_read_again_for_the_hearts_among_them() {
    // As they are where they were read as none: this would be the whole
    // library again, at each visit.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::TracksLoaded {
        tracks: vec![song(1)],
        favourites: Some(vec![(vec![song(1).id], None)]),
        asked: 1,
    });
    app.update(Action::GoToSection(sidebar::Section::Settings));
    let asked = app.update(Action::GoToSection(sidebar::Section::Tracks));
    assert!(asked.is_none(), "{asked:?}");
}

#[test]
fn walking_the_sidebar_while_the_whole_library_is_read_starts_no_other_reading() {
    // As it is once signed in, on a service whose module is looked for
    // first, and after `u` on a home page drawn from the library.
    for load in [Action::SessionReady, Action::LoadFavourites] {
        let mut app = signed_in(sidebar::Section::Music);
        app.provider = Some(std::sync::Arc::new(apple::AppleProvider::new()));
        app.update(load);
        let steps = app.sidebar.shown().len() - 1;
        let down = (0..steps).map(|_| Action::SidebarNext);
        let up = (0..steps).map(|_| Action::SidebarPrevious);
        let asked: Vec<String> = (down.chain(up))
            .filter_map(|step| app.update(step))
            .map(|asked| format!("{asked:?}"))
            .collect();
        // Explore is read as it is gone to, and the outputs on each visit.
        assert_eq!(asked, ["LoadExplore", "ListOutputs"]);
    }
}

#[test]
fn escape_clears_the_filter_and_leaves_the_box() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.on_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    for c in ['a', 'b'] {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(app.filter_text(), "ab");

    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!app.filtering);
    assert_eq!(app.filter_text(), "", "escape abandons the filter");
    assert!(!app.should_quit, "escape must leave the box, not the app");
}

#[test]
fn the_home_page_has_no_filter_box() {
    // Only the collection views have one; on home, "/" is not a binding.
    let mut app = signed_in(sidebar::Section::Music);
    app.on_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    assert!(!app.filtering);
}

#[test]
fn neither_settings_nor_the_queue_nor_the_history_has_a_filter_box() {
    let mut app = signed_in(sidebar::Section::Settings);
    press(&mut app, KeyCode::Char('/'));
    assert!(!app.filtering, "settings");
    // The keys went into the filter of the list behind, drawn nowhere,
    // and it came back filtered by what nobody saw typed.
    for list in [KeyCode::Char('Q'), KeyCode::Char('H')] {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.tracks = some_tracks(&["Alpha", "Beta"]);
        press(&mut app, list);
        for code in [KeyCode::Char('/'), KeyCode::Char('ñ'), KeyCode::Enter, list] {
            press(&mut app, code);
        }
        assert!(drawn(&mut app).contains("Alpha"), "{list:?}");
    }
}

#[test]
fn slash_over_the_wait_for_a_genre_leaves_the_keys_to_its_page_which_draws_no_filter_box() {
    // They went into a filter drawn nowhere, q among them, until Enter or
    // Esc.
    let mut app = signed_in(sidebar::Section::Explore);
    app.update(Action::ExploreLoaded(rows_of(&["Pop"])));
    let pop = carousel::Target::Page("pages/pop".into());
    app.explore.rows[0].cards[0].target = Some(pop);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('/'));
    app.update(Action::PageLoaded {
        request: open_request(&app),
        title: "Pop".into(),
        home: rows_of(&["Pop playlists", "Mixes"]),
    });
    press(&mut app, KeyCode::Char('j'));
    let lit = app.selected_card().map(|card| card.title);
    assert_eq!(lit.as_deref(), Some("Mixes album"));
    let asked = key(&mut app, KeyCode::Char('q'));
    assert!(matches!(asked, Some(Action::Quit)), "{asked:?}");
}

#[test]
fn the_filter_finds_a_name_typed_without_its_accents() {
    // Nothing was found: ğ was not among the letters read as a g.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Doğan", "Other"]);
    for typed in "/dogan".chars() {
        press(&mut app, KeyCode::Char(typed));
    }
    let screen = drawn(&mut app);
    assert!(screen.contains("Doğan"), "{screen}");
    assert!(!screen.contains("Other"), "{screen}");
}

#[test]
fn h_and_left_neither_close_an_opened_playlist_nor_move_the_sidebar() {
    // `h` used to close what was open, the one place it meant something
    // other than a direction. Opening an album from the home page and
    // reaching for the left of a row put the user back on the page they
    // came from, so the key now means "left" everywhere and escape is
    // what closes.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![owned_playlist("road", "Road", true)];
    press(&mut app, KeyCode::Enter);
    let go_left = |app: &mut App| {
        for code in [KeyCode::Char('h'), KeyCode::Left] {
            press(app, code);
            let open = app.open.as_ref().map(|open| open.title.as_str());
            assert_eq!(open, Some("Road"), "{code:?}");
            let section = app.sidebar.section();
            assert_eq!(section, sidebar::Section::Playlists, "{code:?}");
        }
    };
    // While its tracks are on their way, and once they are listed.
    go_left(&mut app);
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: some_tracks(&["One", "Two"]),
    });
    go_left(&mut app);
    let screen = drawn(&mut app);
    assert!(screen.contains("Two"), "{screen}");
}

#[test]
fn the_help_opens_on_question_mark_and_any_key_closes_it() {
    let mut app = signed_in(sidebar::Section::Tracks);
    assert!(key(&mut app, KeyCode::Char('?')).is_none());
    assert!(app.showing_help);

    // While it is up, keys dismiss rather than acting — including q,
    // which must not quit out from under the modal.
    assert!(key(&mut app, KeyCode::Char('q')).is_none());
    assert!(!app.showing_help);
    assert!(!app.should_quit, "q must have closed the help, not quit");

    // And the key that opened it closes it too.
    key(&mut app, KeyCode::Char('?'));
    assert!(app.showing_help);
    key(&mut app, KeyCode::Char('?'));
    assert!(!app.showing_help);
}

#[test]
fn enter_on_an_explore_link_opens_its_page() {
    // Explore did nothing at all: its cards carry a path rather than an
    // id of any kind, so none of them had anything to open.
    let mut app = signed_in(sidebar::Section::Explore);
    let mut card = carousel::Card::new("Hip-Hop", "");
    card.target = Some(carousel::Target::Page("pages/genre_hip_hop".into()));
    app.explore.rows.push(home::Row {
        more: None,
        heading: "Genres".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![card],
        state: carousel::CarouselState::default(),
        stations: false,
    });

    assert!(
        matches!(
            app.selected_collection(),
            Some(Collection::Page { ref path, .. }) if path == "pages/genre_hip_hop"
        ),
        "enter has a page to open, got {:?}",
        app.selected_collection()
    );

    // Opened, and waited on; the reply takes the pane, and the history
    // gets back to Explore.
    app.update(Action::ActivateSelection);
    let mut home = crate::browse::Home::default();
    home.rows.push(crate::browse::HomeRow {
        heading: "Playlists".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![carousel::Card::new("A Playlist", "TIDAL")],
        more: None,
        own_played: false,
        stations: false,
    });
    app.update(Action::PageLoaded {
        request: open_request(&app),
        title: "Hip-Hop".into(),
        home: Box::new(home),
    });
    // Drawn by the rows renderer under its own heading. It used to set
    // `open` instead, which hands the pane to the collection view --
    // and that view draws `open_cards`, which a page of rows never
    // fills, so the pane went empty and enter looked like it did
    // nothing.
    assert!(
        app.open.is_none(),
        "a page of rows is not an opened collection, got {:?}",
        app.open
    );
    // Headed by the genre the user pressed enter on, with the page's own
    // rows in it.
    let text = drawn(&mut app);
    assert!(
        text.contains("Hip-Hop") && text.contains("Playlists") && !text.contains("Genres"),
        "{text}"
    );
    assert!(
        app.on_home(),
        "and the keys drive the rows, as they do on Explore itself"
    );
}

#[test]
fn back_after_forward_to_a_genre_finds_explore_s_list_as_it_was() {
    // Forward to a genre left Explore's list nowhere: the next back drew a
    // blank pane, fetched the list again and put the selection on its
    // first card instead of the genre that was opened.
    let mut app = signed_in(sidebar::Section::Explore);
    let genre = |name: &str| {
        let mut card = carousel::Card::new(name, "");
        card.target = Some(carousel::Target::Page(format!("pages/{name}")));
        card
    };
    app.explore.rows.push(home::Row {
        more: None,
        heading: "Genres".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![genre("Pop"), genre("Hip-Hop")],
        state: carousel::CarouselState::default(),
        stations: false,
    });
    press(&mut app, KeyCode::Char('l'));
    app.update(Action::ActivateSelection);
    app.update(Action::PageLoaded {
        request: open_request(&app),
        title: "Hip-Hop".into(),
        home: rows_of(&["Hip-Hop playlists", "Mixes"]),
    });
    let back_to_explore = |app: &mut App| {
        let asked = app.update(Action::GoBack);
        assert!(asked.is_none(), "nothing fetched: {asked:?}");
        let text = drawn(app);
        assert!(
            text.contains("Genres") && !text.contains("Hip-Hop playlists"),
            "{text}"
        );
        assert_eq!(
            app.selected_card().map(|c| c.title).as_deref(),
            Some("Hip-Hop")
        );
    };
    back_to_explore(&mut app);
    app.update(Action::GoForward);
    assert!(drawn(&mut app).contains("Hip-Hop playlists"));
    // The keys move through the genre's rows, not the list under it.
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(
        app.selected_card().map(|c| c.title).as_deref(),
        Some("Mixes album")
    );
    back_to_explore(&mut app);
}

#[test]
fn a_genre_on_the_home_page_opens_there_and_its_number_comes_back_to_the_list() {
    // A service's home page can hold genres as Explore does: the page
    // loaded and was never drawn, as only Explore showed one.
    let mut app = signed_in(sidebar::Section::Music);
    let mut card = carousel::Card::new("Chill", "");
    card.target = Some(carousel::Target::Page("pages/chill".into()));
    app.home.rows.push(home::Row {
        more: None,
        heading: "Moods".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![card],
        state: carousel::CarouselState::default(),
        stations: false,
    });
    app.update(Action::ActivateSelection);
    app.update(Action::PageLoaded {
        request: open_request(&app),
        title: "Chill".into(),
        home: rows_of(&["Chill playlists"]),
    });
    let text = drawn(&mut app);
    assert!(
        text.contains("Chill playlists") && !text.contains("Moods"),
        "{text}"
    );
    // A page of rows, as a genre on Explore is: `u` reloads no section
    // under it, which would not be what is on screen.
    assert!(key(&mut app, KeyCode::Char('u')).is_none());

    // The section's own number, pressed on a page opened from it, comes
    // back to its rows.
    press(&mut app, KeyCode::Char('1'));
    let text = drawn(&mut app);
    assert!(
        text.contains("Moods") && !text.contains("Chill playlists"),
        "{text}"
    );
}

#[test]
fn the_numbers_reach_every_nav_entry() {
    // A key for each entry listed, Radio or not: 1 is Music and the last
    // is Settings, so the far end is one press rather than seven of J.
    for radio in [false, true] {
        let mut listed = signed_in(sidebar::Section::Music);
        let offered = radio.then_some(sidebar::Section::Radio);
        listed.sidebar.set_offered(offered.as_slice());
        let shown = listed.sidebar.shown();
        assert_eq!(shown.len(), 7 + usize::from(radio));
        for (i, section) in shown.into_iter().enumerate() {
            let mut app = signed_in(sidebar::Section::Music);
            app.sidebar.set_offered(offered.as_slice());
            let digit = char::from_digit(i as u32 + 1, 10).expect("1 to 8");
            let action = key(&mut app, KeyCode::Char(digit)).expect("bound");
            app.update(action);
            assert_eq!(
                app.sidebar.section(),
                section,
                "{digit} reaches {:?}",
                section.label()
            );
        }
    }
}

#[test]
fn a_home_page_drawn_from_the_collection_takes_no_row_of_the_picks_read_meanwhile() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(Box::default()));
    app.update(picks_read(&app, Ok(Box::new(picks_of_one()))));
    assert!(app
        .home
        .rows
        .iter()
        .all(|row| row.heading != "Editors' picks"));
}

#[test]
fn the_picks_the_home_page_asked_for_are_not_asked_for_again_on_their_entry_meanwhile() {
    let mut app = signed_in(sidebar::Section::Music);
    app.session = Some(crate::catalogue::Session::sample_with(std::sync::Arc::new(
        crate::catalogue::Shelf {
            picks: Some(music::GenreDetail::default()),
            ..Default::default()
        },
    )));
    app.sidebar.set_offered(&[sidebar::Section::Picks]);
    let home = crate::browse::Home {
        rows: picks_of_one().rows,
    };
    let asked = app.update(Action::HomeLoaded(Box::new(home)));
    assert!(matches!(asked, Some(Action::LoadPicks)), "{asked:?}");
    let moved = key(&mut app, KeyCode::Char('3')).expect("bound");
    let again = app.update(moved);
    assert!(again.is_none(), "already on its way: {again:?}");
}

#[test]
fn new_releases_the_home_page_could_not_read_say_why_on_their_entry_only() {
    let mut app = signed_in(sidebar::Section::Music);
    let session =
        crate::catalogue::Session::sample_with(std::sync::Arc::new(crate::catalogue::Shelf {
            releases: Some(Default::default()),
            ..Default::default()
        }));
    app.session = Some(std::sync::Arc::clone(&session));
    app.sidebar.set_offered(&[sidebar::Section::Releases]);
    let refused = |asked: Option<Action>| match asked {
        Some(Action::LoadReleases { asked, months, .. }) => Action::ReleasesLoaded {
            from: std::sync::Arc::clone(&session),
            asked,
            months,
            today: jiff::ZonedDateTime::now().date(),
            read: Err("the service is down".into()),
        },
        other => panic!("{other:?}"),
    };
    let home = crate::browse::Home {
        rows: picks_of_one().rows,
    };
    let asked = app.update(Action::HomeLoaded(Box::new(home)));
    app.update(refused(asked));
    assert_eq!(app.status, None);
    let moved = key(&mut app, KeyCode::Char('7')).expect("bound");
    let asked = app.update(moved);
    app.update(refused(asked));
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("the service is down"), "{said}");
}

#[test]
fn the_home_page_opens_with_what_was_played_on_this_service_each_album_once() {
    use crate::domain::Track;
    let mut app = signed_in(sidebar::Section::Music);
    let here = app.session.as_ref().map(|s| s.slug().to_owned());
    let single = Track {
        album_id: None,
        ..song(3)
    };
    let elsewhere = Track {
        album: "Elsewhere".into(),
        album_id: Some("al-9".into()),
        ..song(4)
    };
    let plays = [
        (here.clone(), song(1)),
        (here.clone(), song(2)),
        (here, single),
        (Some("another".to_owned()), elsewhere),
    ];
    for (service, track) in plays {
        app.queue.remember(&Track { service, ..track });
    }
    app.update(Action::HomeLoaded(Box::new(picks_of_one())));
    let headings: Vec<&str> = (app.home.rows.iter())
        .map(|row| row.heading.as_str())
        .collect();
    assert_eq!(headings, ["Recently played", "Featured"]);
    // The newest first, the two songs of one album as that album.
    let cards: Vec<&str> = (app.home.rows[0].cards.iter())
        .map(|card| card.title.as_str())
        .collect();
    assert_eq!(cards, ["Song 3", "Album"]);
    let text = drawn(&mut app);
    let (played, featured) = (text.find("Recently played"), text.find("Featured"));
    assert!(played.is_some() && played < featured, "{text}");
    assert!(text.contains("Song 3") && text.contains("Album"), "{text}");
    assert!(!text.contains("Elsewhere"), "{text}");
    // Its album card opens the album.
    press(&mut app, KeyCode::Char('l'));
    let enter = key(&mut app, KeyCode::Enter).expect("bound");
    app.update(enter);
    let opened = format!("{:?}", app.open.as_ref().map(|open| &open.target));
    assert!(opened.contains("Album(\"al-1\")"), "{opened}");
}

#[test]
fn a_feed_that_arrives_over_the_rows_of_the_collection_opens_with_what_was_played() {
    let mut app = signed_in(sidebar::Section::Music);
    let service = app.session.as_ref().map(|s| s.slug().to_owned());
    app.queue
        .remember(&crate::domain::Track { service, ..song(1) });
    // An empty page is drawn from the collection, which is no page a row
    // could be held in place on.
    app.update(Action::HomeLoaded(Box::default()));
    app.albums = vec![crate::library::Album {
        id: "al-2".into(),
        title: "Kept".into(),
        artist: "Band".into(),
        artists: Vec::new(),
        year: None,
        cover: None,
        track_count: 1,
        explicit: false,
        released: None,
        added: None,
    }];
    app.refresh_collection_home();
    assert!(drawn(&mut app).contains("Favourite albums"));
    app.update(Action::HomeLoaded(Box::new(picks_of_one())));
    let text = drawn(&mut app);
    let (played, featured) = (text.find("Recently played"), text.find("Featured"));
    assert!(played.is_some() && played < featured, "{text}");
}

#[test]
fn u_on_the_home_page_reads_its_new_releases_again_once_another_day_has_come() {
    use super::collections::{answer_releases, heard};
    let mut app = signed_in(sidebar::Section::Music);
    app.session = Some(crate::catalogue::Session::sample_with(std::sync::Arc::new(
        crate::catalogue::Shelf {
            releases: Some(Default::default()),
            ..Default::default()
        },
    )));
    let today = crate::library::today();
    let yesterday = today.yesterday().expect("a day");
    let home_read = |app: &mut App| app.update(Action::HomeLoaded(Box::new(picks_of_one())));
    assert!(home_read(&mut app).is_some(), "with the home page");
    let read = heard("Nina", yesterday, &[("Azure", 1)]);
    answer_releases(&mut app, (6, yesterday), Ok(vec![read]));
    press(&mut app, KeyCode::Char('j'));
    assert!(drawn(&mut app).contains("Azure"));

    let u = key(&mut app, KeyCode::Char('u'));
    assert!(matches!(u, Some(Action::LoadHome)), "{u:?}");
    let asked = home_read(&mut app);
    assert!(
        matches!(asked, Some(Action::LoadReleases { of: None, .. })),
        "{asked:?}"
    );
    let read = heard("Nina", today, &[("Cobalt", 0), ("Azure", 2)]);
    answer_releases(&mut app, (6, today), Ok(vec![read]));
    assert!(drawn(&mut app).contains("Cobalt"));
    // Not again the same day.
    let asked = home_read(&mut app);
    assert!(asked.is_none(), "{asked:?}");
}

#[test]
fn new_releases_say_on_their_page_that_they_load_why_they_cannot_or_that_there_are_none() {
    let mut app = signed_in(sidebar::Section::Releases);
    let from =
        crate::catalogue::Session::sample_with(std::sync::Arc::new(crate::catalogue::Shelf {
            releases: Some(Default::default()),
            ..Default::default()
        }));
    app.session = Some(std::sync::Arc::clone(&from));
    let answer = |asked: Option<Action>, read| match asked {
        Some(Action::LoadReleases { asked, months, .. }) => Action::ReleasesLoaded {
            from: std::sync::Arc::clone(&from),
            asked,
            months,
            today: jiff::ZonedDateTime::now().date(),
            read,
        },
        other => panic!("{other:?}"),
    };
    let heard = |id: &str, trouble: Option<&str>| crate::library::Heard {
        artist: crate::library::Artist {
            id: id.into(),
            name: id.into(),
            picture: None,
            added: None,
        },
        releases: Vec::new(),
        older: false,
        trouble: trouble.map(Into::into),
    };
    let followed = |what| Action::FollowChanged {
        what,
        name: "It".into(),
        following: true,
    };
    // The page alone: the status line says as much, for a few seconds.
    let says = |app: &mut App, wanted: &[&str]| {
        app.status = None;
        let page = drawn(app);
        assert!(wanted.iter().all(|said| page.contains(said)), "{page}");
    };
    let could_not = "Could not load New releases:";
    let asked = app.update(Action::SessionReady);
    says(&mut app, &["Loading"]);
    app.update(answer(asked, Err("offline".into())));
    says(&mut app, &[could_not, "offline", "u tries again."]);
    // An album starred is none of theirs.
    let starred = app.update(followed(Favourable::Album("so-what".into())));
    assert!(starred.is_none(), "{starred:?}");
    // Read with every artist refused, they are as good as not read.
    let asked = key(&mut app, KeyCode::Char('u'));
    says(&mut app, &["Loading"]);
    app.update(answer(asked, Ok(vec![heard("nina", Some("down"))])));
    says(&mut app, &[could_not, "down", "u tries again."]);
    // With one of them answered for, they are read: none came out since,
    // until `u` looks again.
    let asked = key(&mut app, KeyCode::Char('u'));
    let down = "no answer from https://api.example/v1?token=s3cret";
    let one_of_two = vec![heard("nina", None), heard("tom", Some(down))];
    app.update(answer(asked, Ok(one_of_two)));
    says(&mut app, &["nothing from the artists you follow since"]);
    let page = drawn(&mut app);
    assert!(!page.contains("s3cret"), "{page}");
    let asked = key(&mut app, KeyCode::Char('u'));
    says(&mut app, &["Loading"]);
    app.update(answer(asked, Ok(vec![heard("nina", None)])));
    says(&mut app, &["nothing from the artists you follow since"]);
    // An artist followed as they are on screen: read again with them.
    let asked = app.update(followed(Favourable::Artist("tom".into())));
    says(&mut app, &["Loading"]);
    app.update(answer(asked, Ok(Vec::new())));
    says(&mut app, &["follow artists to see their new releases here"]);
    // Or in a search over them: as it closes.
    app.update(Action::BeginSearch);
    app.update(followed(Favourable::Artist("ella".into())));
    let asked = app.update(Action::CloseSearch);
    says(&mut app, &["Loading"]);
    app.update(answer(asked, Ok(vec![heard("ella", None)])));
    says(&mut app, &["nothing from the artists you follow since"]);
}

#[test]
fn a_home_page_on_a_service_without_picks_or_new_releases_asks_for_neither() {
    let mut app = signed_in(sidebar::Section::Music);
    let home = crate::browse::Home {
        rows: picks_of_one().rows,
    };
    let asked = app.update(Action::HomeLoaded(Box::new(home)));
    assert!(asked.is_none(), "{asked:?}");
}

#[test]
fn a_session_opened_over_editors_picks_reads_them_once_it_is_ready() {
    let mut app = signed_in(sidebar::Section::Picks);
    let read = app.update(Action::SessionReady);
    assert!(matches!(read, Some(Action::LoadPicks)), "{read:?}");
}

#[test]
fn a_session_opened_over_explore_reads_it_once_it_is_ready() {
    // The page an expired session was reading is dropped as it lands: the
    // one signed in to next has to read its own.
    let mut app = signed_in(sidebar::Section::Explore);
    let read = app.update(Action::SessionReady);
    assert!(matches!(read, Some(Action::LoadExplore)), "{read:?}");
    app.update(Action::ExploreLoaded(Box::new(explore_rows())));
    let again = app.update(Action::SessionReady);
    assert!(again.is_none(), "already read: {again:?}");
}

/// A page of editors' picks with one record, "Lead".
/// The editors' picks read by the session signed in now, as the loop
/// sends them.
fn picks_read(app: &App, read: Result<Box<crate::browse::Home>, String>) -> Action {
    let from = app.session.clone().expect("signed in");
    Action::PicksLoaded { from, read }
}

#[test]
fn the_picks_are_asked_for_once_at_a_time_and_those_of_an_account_left_are_dropped() {
    let mut app = signed_in(sidebar::Section::Music);
    app.sidebar.set_offered(&[sidebar::Section::Picks]);
    let go = |app: &mut App, digit| {
        let moved = key(app, KeyCode::Char(digit)).expect("bound");
        app.update(moved)
    };
    assert!(matches!(go(&mut app, '3'), Some(Action::LoadPicks)));
    go(&mut app, '1');
    let again = go(&mut app, '3');
    assert!(again.is_none(), "already on its way: {again:?}");
    // Another account, signed in to while they were on their way, has
    // its own read when they are gone to.
    go(&mut app, '1');
    let left = app.session.clone().expect("signed in");
    let other =
        crate::catalogue::Session::sample_with(std::sync::Arc::new(crate::catalogue::Shelf {
            picks: Some(music::GenreDetail::default()),
            ..Default::default()
        }));
    let ready = app.update(Action::SessionOpened(other)).expect("ready");
    app.update(ready);
    let asked = go(&mut app, '3');
    assert!(matches!(asked, Some(Action::LoadPicks)), "{asked:?}");
    // The first account's, arriving late, are not taken for its.
    app.update(Action::PicksLoaded {
        from: left,
        read: Ok(Box::new(picks_of_one())),
    });
    let text = drawn(&mut app);
    assert!(text.contains("Loading") && !text.contains("Lead"), "{text}");
    app.update(picks_read(&app, Err("down".into())));
    // Read again with u, they are not asked for a second time meanwhile.
    let asked = key(&mut app, KeyCode::Char('u'));
    assert!(matches!(asked, Some(Action::LoadPicks)), "{asked:?}");
    go(&mut app, '1');
    let again = go(&mut app, '3');
    assert!(again.is_none(), "already on its way: {again:?}");
    app.update(picks_read(&app, Ok(Box::new(picks_of_one()))));
    assert!(drawn(&mut app).contains("Lead"));
}

fn picks_of_one() -> crate::browse::Home {
    let mut lead = carousel::Card::new("Lead", "Someone");
    lead.target = Some(carousel::Target::Page("pages/lead".into()));
    crate::browse::Home {
        rows: vec![crate::browse::HomeRow {
            heading: "Featured".into(),
            kind: crate::browse::RowKind::Carousel,
            cards: vec![lead],
            more: None,
            own_played: false,
            stations: false,
        }],
    }
}

#[test]
fn editors_picks_that_fail_say_why_and_are_asked_for_again_on_the_way_back() {
    let mut app = signed_in(sidebar::Section::Music);
    app.sidebar.set_offered(&[sidebar::Section::Picks]);
    let go = |app: &mut App, digit| {
        let moved = key(app, KeyCode::Char(digit)).expect("bound");
        app.update(moved)
    };
    let asked = go(&mut app, '3');
    assert!(matches!(asked, Some(Action::LoadPicks)), "{asked:?}");
    assert!(drawn(&mut app).contains("Loading"));
    app.update(picks_read(&app, Err("the editors' picks are down".into())));
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("could not load the editors' picks"), "{said}");
    let text = drawn(&mut app);
    assert!(
        text.contains("Could not load the editors' picks")
            && text.contains("the editors' picks are down")
            && text.contains("u tries again"),
        "{text}"
    );
    go(&mut app, '1');
    assert!(matches!(go(&mut app, '3'), Some(Action::LoadPicks)));
    // An empty page says so, and is not asked for again on the way back.
    app.update(picks_read(&app, Ok(Box::default())));
    assert!(drawn(&mut app).contains("has nothing to show here yet"));
    go(&mut app, '1');
    assert!(go(&mut app, '3').is_none());
    // Another account's picks are its own.
    app.update(picks_read(&app, Ok(Box::new(picks_of_one()))));
    assert!(drawn(&mut app).contains("Lead"));
    // Read again and refused, they stay up.
    app.update(picks_read(&app, Err("down".into())));
    let text = drawn(&mut app);
    assert!(
        text.contains("Lead") && !text.contains("Could not"),
        "{text}"
    );
    // A page opened from them and found empty says so, not that they
    // could not be read.
    app.update(Action::ActivateSelection);
    app.update(Action::PageLoaded {
        request: open_request(&app),
        title: "Lead".into(),
        home: Box::default(),
    });
    let text = drawn(&mut app);
    assert!(
        text.contains("has nothing to show here yet") && !text.contains("Could not"),
        "{text}"
    );
    // The way back asks for them again, though they stayed up.
    let again = app.update(Action::GoBack);
    assert!(matches!(again, Some(Action::LoadPicks)), "{again:?}");
    let other =
        crate::catalogue::Session::sample_with(std::sync::Arc::new(crate::catalogue::Shelf {
            picks: Some(music::GenreDetail::default()),
            ..Default::default()
        }));
    app.update(Action::SessionOpened(other));
    let text = drawn(&mut app);
    assert!(
        text.contains("Editors' picks") && text.contains("Loading") && !text.contains("Lead"),
        "{text}"
    );
    // A service without them does not list them.
    app.update(Action::SessionOpened(sample_session()));
    assert!(!drawn(&mut app).contains("Editors' picks"));
}

#[test]
fn a_number_leaves_an_opened_view_and_can_be_come_back_from() {
    // The same as J and K: what was on screen goes on the history.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    let title = app.open.as_ref().expect("open").title.clone();

    let action = key(&mut app, KeyCode::Char('7')).expect("bound");
    app.update(action);
    assert_eq!(app.sidebar.section(), sidebar::Section::Settings);
    assert!(app.open.is_none(), "the album closed");

    app.update(Action::GoBack);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some(title.as_str()),
        "back returns to it"
    );
}

#[test]
fn pressing_the_number_of_the_section_already_showing_does_nothing() {
    // Otherwise the history fills with the same place and back walks
    // through a run of identical steps.
    let mut app = signed_in(sidebar::Section::Music);
    let before = app.back.len();
    let action = key(&mut app, KeyCode::Char('1'));
    if let Some(action) = action {
        app.update(action);
    }
    assert_eq!(app.back.len(), before, "nothing was recorded");
    assert_eq!(app.sidebar.section(), sidebar::Section::Music);
}

#[test]
fn k_on_the_first_section_and_j_on_the_last_record_no_step() {
    use sidebar::Section::{Explore, Music, Settings};
    let press_all = |app: &mut App, keys: &str| {
        for key in keys.chars() {
            press(app, KeyCode::Char(key));
        }
    };
    // Each K on Music was a step to take back, over the same page.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    let title = app.open.as_ref().expect("open").title.clone();
    press_all(&mut app, "1KKK");
    assert_eq!(app.showing(), Showing::Section(Music));
    press(&mut app, KeyCode::Esc);
    let open = app.open.as_ref().map(|open| open.title.as_str());
    assert_eq!(open, Some(title.as_str()), "the album 1 was pressed over");
    // And it dropped what ] steps forward to.
    let mut app = signed_in(Music);
    press_all(&mut app, "J[K]");
    assert_eq!(app.sidebar.section(), Explore, "after K on the first");
    let mut app = signed_in(Settings);
    press_all(&mut app, "1[J]");
    assert_eq!(app.sidebar.section(), Music, "after J on the last");
    // Over the queue it does lead somewhere: back to the section under it.
    let mut app = signed_in(Music);
    press_all(&mut app, "QK");
    assert_eq!(app.showing(), Showing::Section(Music));
    press_all(&mut app, "[");
    assert_eq!(app.showing(), Showing::Queue, "which back returns to");
}

#[test]
fn the_number_of_the_section_under_a_list_or_a_search_comes_back_to_it() {
    // The queue over the home page is not the home page: 1 did nothing
    // there, where every other number left.
    let mut stuck = Vec::new();
    for opened in ['Q', 'H', 'Z', 's'] {
        let mut app = home_with_a_track_row();
        match opened {
            's' => search_over(&mut app, some_results(), searchview::Tab::Top),
            list => press(&mut app, KeyCode::Char(list)),
        }
        let left = app.showing();
        assert!(!drawn(&mut app).contains("New Tracks"), "{left:?}");
        press(&mut app, KeyCode::Char('1'));
        if !drawn(&mut app).contains("New Tracks") {
            stuck.push(left);
            continue;
        }
        press(&mut app, KeyCode::Char('['));
        assert_eq!(app.showing(), left, "what back returns to");
    }
    assert!(stuck.is_empty(), "1 left {stuck:?} up");
}

#[test]
fn h_and_l_in_a_view_over_the_home_page_leave_its_row_as_it_was() {
    // They stepped along the row under the queue, unseen: Esc came back to
    // another card lit, and Enter opened that one.
    let lit = |app: &App| app.selected_card().map(|card| card.title);
    for over in [KeyCode::Char('Q'), KeyCode::Char('H'), KeyCode::Enter] {
        let mut app = home_with_a_carousel_row();
        press(&mut app, over);
        assert_ne!(app.showing(), Showing::Section(sidebar::Section::Music));
        press(&mut app, KeyCode::Char('l'));
        press(&mut app, KeyCode::Char('l'));
        press(&mut app, KeyCode::Esc);
        assert_eq!(lit(&app).as_deref(), Some("Album 0"), "after {over:?}");
        press(&mut app, KeyCode::Enter);
        let screen = drawn(&mut app);
        assert!(
            screen.contains("Album 0") && !screen.contains("Album 2"),
            "after {over:?}:\n{screen}"
        );
    }
    // The Tracks section is a list as well, with the page under it.
    let mut app = home_with_a_carousel_row();
    app.update(Action::GoToSection(sidebar::Section::Tracks));
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('l'));
    app.update(Action::GoToSection(sidebar::Section::Music));
    assert_eq!(lit(&app).as_deref(), Some("Album 0"), "after Tracks");
}

#[test]
fn escape_steps_back_like_the_bracket_and_never_quits() {
    // Escape and `[` are the same step. Escape is the key people reach
    // for to leave where they are, and leaving should mean one thing
    // whichever of the two is pressed. And it never quits: `q` alone
    // does that, since a key that usually means "leave this view"
    // should not sometimes close the app.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    assert!(app.open.is_some(), "an album is open");

    let action = key(&mut app, KeyCode::Esc).expect("escape is bound");
    assert!(
        matches!(action, Action::GoBack),
        "the same as `[`, got {action:?}"
    );
    app.update(action);
    assert!(app.open.is_none(), "the album closed");
    assert!(!app.should_quit, "escape must not have quit");

    // Both keys ask for the same thing.
    let mut other = with_albums(3);
    other.update(Action::ActivateSelection);
    assert!(
        matches!(key(&mut other, KeyCode::Char('[')), Some(Action::GoBack)),
        "`[` steps back too"
    );

    // With nothing left to step back to it stays put rather than
    // quitting or emptying the pane.
    let action = key(&mut app, KeyCode::Esc).expect("still bound");
    app.update(action);
    assert!(!app.should_quit);

    // `q` is the way out of the app.
    assert!(matches!(
        key(&mut app, KeyCode::Char('q')),
        Some(Action::Quit)
    ));
}

#[test]
fn an_album_card_on_the_home_page_opens_too() {
    // Enter means the same thing wherever there are cards; it used to
    // work only in the Albums grid.
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "New Albums".into(),
        cards: vec![carousel::Card {
            title: "August 26".into(),
            subtitle: "Post Malone".into(),
            target: Some(carousel::Target::Album("42".into())),
            ..Default::default()
        }],
        state: carousel::CarouselState::default(),
        stations: false,
    }];

    assert!(matches!(
        app.selected_collection(),
        Some(Collection::Album(id)) if id == "42"
    ));

    app.update(Action::ActivateSelection);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("August 26"),
        "the home page opens an album like the grid does"
    );
}

#[test]
fn an_album_opened_from_the_home_page_is_not_still_the_home_page() {
    // Same failure through the other door: opening from Music left
    // `on_home` true, so j and k moved the carousel rows underneath.
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "New Albums".into(),
        cards: vec![carousel::Card {
            title: "August 26".into(),
            target: Some(carousel::Target::Album("42".into())),
            ..Default::default()
        }],
        state: carousel::CarouselState::default(),
        stations: false,
    }];
    app.update(Action::ActivateSelection);
    app.tracks = vec![crate::domain::Track::sample(
        "t",
        "a",
        std::time::Duration::ZERO,
    )];

    assert!(app.open.is_some());
    assert!(!app.on_home(), "an opened album is not the home page");
    assert!(matches!(
        key(&mut app, KeyCode::Char('j')),
        Some(Action::TrackNext)
    ));
}

#[test]
fn the_home_rows_are_shown_when_they_land() {
    let mut app = signed_in(sidebar::Section::Music);
    let fresh = crate::browse::Home {
        rows: vec![crate::browse::HomeRow {
            heading: "Songs on repeat".into(),
            kind: crate::browse::RowKind::Carousel,
            cards: vec![carousel::Card::new("A track", "An artist")],
            more: None,
            own_played: false,
            stations: false,
        }],
    };
    app.update(Action::HomeLoaded(Box::new(fresh)));

    assert_eq!(
        app.home.rows.first().map(|r| r.heading.as_str()),
        Some("Songs on repeat")
    );
}

#[test]
fn the_selected_home_row_is_never_the_cut_one() {
    // Reported: arriving on a row cut off at the bottom did not scroll,
    // so the selection sat on a half-drawn row and the page looked
    // stuck. What must hold is that wherever the selection goes, the
    // row it lands on is drawn whole — checked by walking the page
    // from top to bottom at a height that does cut one.
    let mut app = signed_in(sidebar::Section::Music);
    let mut home = home::HomeState::default();
    for i in 0..8 {
        home.rows.push(home::Row {
            more: None,
            heading: format!("Row {i}"),
            kind: crate::browse::RowKind::Carousel,
            cards: (0..6)
                .map(|c| carousel::Card::new(format!("R{i} C{c}"), "artist"))
                .collect(),
            state: carousel::CarouselState::default(),
            stations: false,
        });
    }
    app.home = home;
    app.last_main_width = 120;
    // A height that actually cuts a row, found rather than assumed:
    // the row heights have changed under this test before.
    let width = scrollbar::content_width(app.last_main_width);
    let height = (30..80u16)
        .find(|h| {
            home::rows_to_land_in(*h, width, &app.home)
                < home::visible_rows_of(*h, width, &app.home)
                && home::visible_rows_of(*h, width, &app.home) >= 3
        })
        .expect("some height cuts a row");
    app.last_main_height = height;

    let visible = home::visible_rows_of(height, width, &app.home);
    for step in 0..8 {
        app.update(Action::RowNext);
        // The rows drawn whole are `visible - 1` of them when the last
        // is cut; the selection must be inside that part.
        let whole = app.home.scroll + visible - 1;
        assert!(
            app.home.row < whole,
            "step {step}: selected row {} is the cut one (scroll {}, {visible} visible)",
            app.home.row,
            app.home.scroll
        );
    }
}

/// The home page with `n` rows of covers, their cards named "R0 C0" on.
fn home_of_rows(n: usize) -> App {
    let mut app = signed_in(sidebar::Section::Music);
    let row = |i| home::Row {
        more: None,
        heading: format!("Row {i}"),
        kind: crate::browse::RowKind::Carousel,
        cards: (0..3)
            .map(|c| carousel::Card::new(format!("R{i} C{c}"), "artist"))
            .collect(),
        state: carousel::CarouselState::default(),
        stations: false,
    };
    app.home.rows = (0..n).map(row).collect();
    app
}

/// The whole screen of a terminal this size.
fn screen(app: &mut App, width: u16, height: u16) -> String {
    geometry::text(&geometry::draw(width, height, |f, _, _| draw(f, app)))
}

#[test]
fn the_row_of_covers_moved_into_under_a_block_of_links_is_drawn_whole() {
    // The key scrolls by the rows there were before the move, and the links
    // it scrolls past give the covers less room than they take.
    let mut app = home_of_rows(4);
    app.home.rows[0].kind = crate::browse::RowKind::Links;
    screen(&mut app, 120, 38);
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('j'));
    }
    let moved = screen(&mut app, 120, 38);
    assert!(moved.contains("R3 C0"), "{moved}");
}

#[test]
fn a_window_made_shorter_keeps_the_selected_row_of_covers_drawn_and_a_taller_one_brings_the_rest_back(
) {
    let mut app = home_of_rows(4);
    screen(&mut app, 100, 80);
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('j'));
    }
    let short = screen(&mut app, 100, 30);
    assert!(short.contains("R3 C0"), "{short}");
    let tall = screen(&mut app, 100, 80);
    assert!(tall.contains("R0 C0"), "{tall}");
}

#[test]
fn j_and_k_leave_an_opened_view_for_the_next_section() {
    // They moved the nav and the opened album stayed on top of it, so
    // the keys looked like they did nothing at all.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    assert!(app.open.is_some(), "an album is open");
    let was = app.sidebar.section();

    app.update(Action::SidebarNext);
    assert!(app.open.is_none(), "the album closed");
    assert_ne!(app.sidebar.section(), was, "and the section moved");
}

#[test]
fn back_returns_to_an_opened_view_left_by_the_nav() {
    // The view J and K closed is on the history, so back is how the
    // user gets to it again.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    let title = app.open.as_ref().expect("open").title.clone();

    app.update(Action::SidebarNext);
    assert!(app.open.is_none());

    app.update(Action::GoBack);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some(title.as_str()),
        "the album the nav closed comes back"
    );
}

#[test]
fn o_opens_the_whole_of_a_home_row() {
    // The page hands back six items per row out of hundreds; the web
    // client has a "See all" for the rest and this is it.
    let mut app = home_with_a_track_row();
    assert!(matches!(
        key(&mut app, KeyCode::Char('o')),
        Some(Action::SeeAll)
    ));

    app.update(Action::SeeAll);
    let open = app.open.as_ref().expect("the row is open");
    assert_eq!(open.title, "New Tracks", "under its own heading");
    assert!(app.tracks.is_empty(), "waiting for the reply");
    assert_eq!(app.tracklist.selected, 0, "from the top");
}

#[test]
fn explore_is_its_own_page_rather_than_the_favourites_list() {
    // It fell through to the arm that draws the track list, so three
    // sidebar entries showed the same thing and none said what it was.
    let mut app = signed_in(sidebar::Section::Explore);
    app.update(Action::ExploreLoaded(Box::new(explore_rows())));

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(&terminal.backend().buffer().clone());

    assert!(text.contains("Genres"), "explore's own rows:\n{text}");
    assert!(!text.contains("TITLE"), "not the track list:\n{text}");
}

#[test]
fn reaching_explore_asks_for_its_page() {
    // Nothing else fetches it, so without this the section drew an
    // empty page until something unrelated happened to load it.
    let mut app = signed_in(sidebar::Section::Music);
    let mut asked = false;
    for _ in 0..sidebar::Section::ALL.len() {
        if matches!(app.update(Action::SidebarNext), Some(Action::LoadExplore)) {
            asked = true;
            break;
        }
    }
    assert!(asked, "moving onto Explore asks for its page");
}

#[test]
fn explore_is_not_asked_for_twice() {
    // Its rows do not change under us, and a fetch on every pass of the
    // sidebar would be a request per keystroke.
    let mut app = signed_in(sidebar::Section::Explore);
    app.update(Action::ExploreLoaded(Box::new(explore_rows())));

    app.update(Action::SidebarNext);
    let mut again = false;
    for _ in 0..sidebar::Section::ALL.len() {
        if matches!(
            app.update(Action::SidebarPrevious),
            Some(Action::LoadExplore)
        ) {
            again = true;
        }
    }
    assert!(!again, "the page it already has is not fetched again");
}

#[test]
fn the_movement_keys_drive_explores_own_rows() {
    // `on_home` read the section rather than what is drawn, which is
    // the fault that has come back four times: j and k would have moved
    // the home page behind Explore.
    let mut app = signed_in(sidebar::Section::Explore);
    let mut home = explore_rows();
    home.rows.push(crate::browse::HomeRow {
        kind: crate::browse::RowKind::Carousel,
        heading: "Decades".into(),
        cards: vec![carousel::Card::new("80s", "")],
        more: None,
        own_played: false,
        stations: false,
    });
    app.update(Action::ExploreLoaded(Box::new(home)));
    app.last_main_height = 40;

    assert!(app.on_home(), "explore moves like a page of rows");
    app.update(Action::RowNext);
    assert_eq!(app.explore.row, 1, "explore's own selection moved");
    assert_eq!(app.home.row, 0, "and the home page's did not");
    app.update(Action::RowPrevious);
    assert_eq!(app.explore.row, 0, "and back up it goes");
}

#[test]
fn a_key_sent_as_an_action_is_the_key_and_quit_quits() {
    // The loop hands keys to `update` like any other action, not to
    // `on_key` directly as the other tests here do.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::Key(KeyEvent::new(
        KeyCode::Char('?'),
        KeyModifiers::NONE,
    )));
    assert!(app.showing_help);
    assert!(!app.should_quit);
    assert!(app.update(Action::Quit).is_none());
    assert!(app.should_quit);
}

#[test]
fn escape_goes_back_one_view_at_a_time() {
    // Escape used to drop straight to the sidebar's section from any
    // depth: a single `came_from` is all one level can remember. Opening
    // from inside an opened view is the ordinary case — a profile, an
    // artist, then one of their albums — and each of those is a step
    // back, not a jump out.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: (1).to_string(),
        name: "A Profile".into(),
        picture: None,
        added: None,
    }];

    // Into the profile.
    app.update(Action::ActivateSelection);
    let first = app.open.as_ref().expect("the profile opened").title.clone();
    assert_eq!(first, "A Profile");

    // From inside it, into something else — the cards an opened view
    // holds are what enter opens next.
    app.open_cards = vec![{
        let mut c = carousel::Card::new("An Album", "An Artist");
        c.target = Some(carousel::Target::Album("7".into()));
        c
    }];
    app.update(Action::ActivateSelection);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("An Album"),
        "the second view is what is open now"
    );

    // Back out one: the profile again, not the sidebar.
    app.update(Action::CloseCollection);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("A Profile"),
        "escape goes back one view, not all the way out"
    );

    // And once more: out to the section.
    app.update(Action::CloseCollection);
    assert!(app.open.is_none(), "the last escape leaves the stack");
    assert_eq!(app.sidebar.section(), sidebar::Section::Profiles);
}

#[test]
fn moving_down_the_page_walks_out_of_one_section_into_the_next() {
    // Every section is drawn, so every section has to take the keys —
    // the fault that has come back five times now.
    let mut app = with_artist_open();
    assert_eq!(app.artist.section, artistview::Section::Tracks.index());

    // Two tracks: one press moves within them, the next leaves.
    app.update(Action::TrackNext);
    assert_eq!(
        app.artist.section,
        artistview::Section::Tracks.index(),
        "still in the tracks"
    );
    assert_eq!(app.artist.tracks.selected, 1, "on the second of them");
    app.update(Action::TrackNext);
    assert_eq!(
        app.artist.section,
        artistview::Section::Albums.index(),
        "off the end of the tracks and into the albums"
    );
    app.update(Action::TrackNext);
    assert_eq!(
        app.artist.section,
        artistview::Section::Similar.index(),
        "and on to the similar artists"
    );

    // And back up.
    app.update(Action::TrackPrevious);
    assert_eq!(app.artist.section, artistview::Section::Albums.index());
}

#[test]
fn h_and_l_run_along_the_pages_card_rows() {
    let mut app = with_artist_open();
    app.artist.section = artistview::Section::Albums.index();

    assert!(matches!(
        key(&mut app, KeyCode::Char('l')),
        Some(Action::ArtistRight)
    ));
    app.update(Action::ArtistRight);
    assert_eq!(
        app.artist.rows[artistview::Section::Albums.index()].selected,
        1,
        "along the album row"
    );
    app.update(Action::ArtistLeft);
    assert_eq!(
        app.artist.rows[artistview::Section::Albums.index()].selected,
        0
    );
}

#[test]
fn every_overlay_asks_for_a_repaint_when_it_closes() {
    // An overlay writes over cells the image protocols marked `Skip`.
    // The next frame marks them `Skip` again and writes nothing, so
    // whatever the modal put there stays on the artwork until a full
    // repaint.
    let up = |app: &App| app.keys_are_spoken_for() || app.list_is_covered();
    let mut left = Vec::new();
    for (name, open) in super::session::overlays() {
        let mut app = signed_in(sidebar::Section::Tracks);
        open(&mut app);
        // Twice at most: a new smart playlist opens on its name, which the
        // first Esc only stops typing.
        for _ in 0..2 {
            if up(&app) {
                app.take_repaint();
                press(&mut app, KeyCode::Esc);
            }
        }
        assert!(!up(&app), "Esc closes {name}");
        if app.take_repaint() == Repaint::None {
            left.push(name);
        }
    }
    assert!(left.is_empty(), "left on the artwork: {left:?}");

    // The queue is a view now, and escape is a step back out of it.
    let mut app = signed_in(sidebar::Section::Music);
    key(&mut app, KeyCode::Char('Q'));
    let _ = app.take_repaint();
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    app.update(back);
    assert!(app.list != Some(List::Queue), "escape leaves the queue");
    assert!(
        app.take_repaint() == Repaint::Wipe,
        "leaving the queue leaves it on the artwork without one"
    );
}

#[test]
fn see_all_on_a_home_row_opens_what_is_already_held() {
    // A row is whole in hand, so there is no path to fetch: `o` opens the
    // cards held. Without this the key did nothing at all.
    let mut app = home_with_a_long_row();

    app.update(Action::SeeAll);
    let open = app.open.as_ref().expect("the row opened");
    assert_eq!(open.title, "New releases", "under its own heading");
    assert_eq!(
        app.open_cards.len(),
        12,
        "with the whole of what the row holds"
    );
}

#[test]
fn see_all_on_the_app_s_recently_played_row_opens_the_history() {
    let mut app = signed_in(sidebar::Section::Music);
    let here = app.session.as_ref().map(|s| s.slug().to_owned());
    let mut heard = some_tracks(&["Heard"]);
    heard[0].service = here;
    app.queue.restore_history(heard);
    app.update(Action::HomeLoaded(rows_of(&["Quick picks", "Mixes"])));
    press(&mut app, KeyCode::Char('j'));
    // One card, with nothing behind the edge: the heading leads somewhere
    // all the same, and says so.
    let shown = drawn(&mut app);
    assert!(shown.contains("Recently played"), "{shown}");
    assert_eq!(shown.matches("See all").count(), 1, "{shown}");
    let home = app.showing();
    // As from `H`, the service's list of the account's plays is read again.
    let asked = key(&mut app, KeyCode::Char('o')).and_then(|see_all| app.update(see_all));
    assert!(matches!(asked, Some(Action::LoadPlays(None))), "{asked:?}");
    assert_eq!(app.showing(), Showing::History);
    assert!(app.open.is_none(), "no page of the row");
    // A level of its own, as from `H`: back is the home page.
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.showing(), home);

    // A service's own row of that name holds albums and mixes too, where
    // the history lists songs: it opens as any row.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(rows_of(&[
        "Quick picks",
        "Recently played",
    ])));
    press(&mut app, KeyCode::Char('j'));
    let shown = drawn(&mut app);
    assert_eq!(shown.matches("See all").count(), 0, "{shown}");
    press(&mut app, KeyCode::Char('o'));
    let open = app.open.as_ref().expect("the row opened");
    assert_eq!(open.title, "Recently played");
}

/// A home page of Quick picks, of Mixes with a station among its albums,
/// and of a row of nothing but stations.
fn rows_with_stations() -> Box<crate::browse::Home> {
    let station = |id: &str| {
        let mut card = carousel::Card::new(format!("{id} fm"), "");
        card.target = Some(carousel::Target::Station(id.into()));
        card
    };
    let mut home = rows_of(&["Quick picks", "Mixes"]);
    home.rows[0].cards.push(station("news"));
    home.rows[1].cards.push(station("jazz"));
    home.rows.push(crate::browse::HomeRow {
        heading: "Radio for you".into(),
        cards: vec![station("jazz"), station("rock")],
        ..home.rows[1].clone()
    });
    home
}

#[test]
fn the_home_page_has_a_row_of_the_stations_its_rows_hold_then_of_the_playlists_filled_from_rules() {
    // Every row of it at once.
    let page = |app: &mut App| drawn_sized(app, 160, 90);
    let mut app = signed_in(sidebar::Section::Music);
    let own = crate::catalogue::Shelf {
        own_stations: true,
        ..Default::default()
    };
    app.session = Some(crate::catalogue::Session::sample_with(own.into()));
    app.update(Action::HomeLoaded(rows_with_stations()));
    let shown = page(&mut app);
    let at = |what: &str| {
        shown
            .find(what)
            .unwrap_or_else(|| panic!("{what}: {shown}"))
    };
    // After the quick picks, each station once; the service's row of
    // nothing else gave way, and Mixes keeps the one among its albums.
    assert!(at("Quick picks") < at("Stations"), "{shown}");
    assert!(at("Stations") < at("Mixes"), "{shown}");
    assert!(!shown.contains("Radio for you"), "{shown}");
    assert_eq!(shown.matches("jazz fm").count(), 2, "{shown}");
    assert_eq!(shown.matches("rock fm").count(), 1, "{shown}");
    // Those of the quick picks, played lately, come after the others'.
    let row = &shown[at("Stations")..at("Mixes")];
    let on = |what: &str| row.find(what).unwrap_or_else(|| panic!("{what}: {row}"));
    assert!(on("jazz fm") < on("rock fm"), "{row}");
    assert!(on("rock fm") < on("news fm"), "{row}");
    // The playlists filled from rules arrive after them, on the row drawn.
    let mut smart = carousel::Card::new("Workout", "");
    smart.target = Some(carousel::Target::Playlist("workout".into()));
    app.update(Action::SmartLoaded(vec![smart.clone()]));
    let shown = page(&mut app);
    let at = |what: &str| {
        shown
            .find(what)
            .unwrap_or_else(|| panic!("{what}: {shown}"))
    };
    assert!(at("rock fm") < at("Workout"), "{shown}");
    assert!(at("Workout") < at("Mixes"), "{shown}");
    assert_eq!(shown.matches("Stations").count(), 1, "{shown}");
    // Read again with the page out of sight, they are after every station.
    press(&mut app, KeyCode::Char('5'));
    app.update(Action::HomeLoaded(rows_with_stations()));
    press(&mut app, KeyCode::Char('1'));
    let shown = page(&mut app);
    let row = &shown[shown.find("Stations").expect("the row")..];
    let on = |what: &str| row.find(what).unwrap_or_else(|| panic!("{what}: {row}"));
    assert!(on("news fm") < on("Workout"), "{row}");
    // Deleted, a playlist is no station of the page's any more.
    press(&mut app, KeyCode::Char('5'));
    let mut kept = carousel::Card::new("Focus", "");
    kept.target = Some(carousel::Target::Playlist("focus".into()));
    app.update(Action::SmartLoaded(vec![smart.clone(), kept]));
    app.update(Action::PlaylistEdited {
        message: String::new(),
        uuid: "workout".into(),
        deleted: true,
        count_delta: 0,
    });
    press(&mut app, KeyCode::Char('1'));
    let shown = page(&mut app);
    assert!(!shown.contains("Workout"), "{shown}");
    assert!(shown.contains("Focus"), "{shown}");
    // Another account's stations are not this one's, nor its playlists.
    app.update(Action::SmartLoaded(vec![smart.clone()]));
    let other = crate::catalogue::Shelf {
        own_stations: true,
        ..Default::default()
    };
    let other = crate::catalogue::Session::sample_with(other.into());
    app.update(Action::SessionOpened(other));
    let mut home = rows_with_stations();
    home.rows.pop();
    home.rows[0].cards.pop();
    app.update(Action::HomeLoaded(home));
    let shown = page(&mut app);
    assert_eq!(shown.matches("jazz fm").count(), 2, "{shown}");
    for theirs in ["rock fm", "news fm", "Workout"] {
        assert!(!shown.contains(theirs), "{theirs}: {shown}");
    }

    // A service with no stations of its own to play shows its rows as
    // they are, and the playlists alone make the row.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(rows_with_stations()));
    let shown = page(&mut app);
    assert!(!shown.contains("Stations"), "{shown}");
    assert!(shown.contains("Radio for you"), "{shown}");
    app.update(Action::SmartLoaded(vec![smart]));
    // Arrived on the page looked at, it is under the others.
    let shown = page(&mut app);
    let at = |what: &str| {
        shown
            .find(what)
            .unwrap_or_else(|| panic!("{what}: {shown}"))
    };
    assert!(at("Radio for you") < at("Stations"), "{shown}");
    assert!(at("Stations") < at("Workout"), "{shown}");
    // Another account's playlists are not this one's.
    app.update(Action::SessionOpened(sample_session()));
    app.update(Action::HomeLoaded(rows_with_stations()));
    assert!(!page(&mut app).contains("Workout"));
}

#[test]
fn the_app_s_recently_played_row_shows_what_the_service_lists_as_played_too() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(rows_of(&["Quick picks", "Mixes"])));
    let shown = drawn(&mut app);
    assert!(!shown.contains("Recently played"), "{shown}");
    // Played on another device: the service says so, stamped as its own.
    let mut plays = some_tracks(&["On the phone"]);
    plays[0].service = app.session.as_ref().map(|s| s.slug().to_owned());
    let (older, next) = (false, None);
    app.update(Action::PlaysLoaded { older, plays, next });
    // A row that arrives while the page is looked at goes under the others.
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    let shown = drawn(&mut app);
    assert!(shown.contains("Recently played"), "{shown}");
    assert!(shown.contains("On the phone"), "{shown}");
}

#[test]
fn the_history_opens_over_a_page_and_from_its_newest_song_each_time() {
    let mut app = signed_in(sidebar::Section::Music);
    let played = some_tracks(&["Newest", "Older", "Oldest"]);
    app.queue.restore_history(played);
    // A row of the home page opened as a page of its own.
    app.update(Action::HomeLoaded(rows_of(&["Quick picks", "Mixes"])));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('o'));
    assert!(drawn(&mut app).contains("Mixes album"), "the page is up");
    press(&mut app, KeyCode::Char('H'));
    let shown = drawn(&mut app);
    assert!(shown.contains("Newest"), "{shown}");
    assert!(!shown.contains("Mixes"), "the page gave way:\n{shown}");
    assert!(app.open.is_none(), "and takes no key meant for the history");
    // Walked down and left: the next look starts from the top again.
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.history_list.selected, 2);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('H'));
    assert_eq!(app.history_list.selected, 0);
}

/// A page of rows headed `headings`, an album card in each.
pub(super) fn rows_of(headings: &[&str]) -> Box<crate::browse::Home> {
    let row = |heading: &&str| {
        let mut card = carousel::Card::new(format!("{heading} album"), "Someone");
        card.target = Some(carousel::Target::Album((*heading).into()));
        crate::browse::HomeRow {
            heading: (*heading).into(),
            kind: crate::browse::RowKind::Carousel,
            cards: vec![card],
            more: None,
            own_played: false,
            stations: false,
        }
    };
    Box::new(crate::browse::Home {
        rows: headings.iter().map(row).collect(),
    })
}

#[test]
fn u_reads_the_home_page_or_explore_again_and_keeps_the_selection_on_it() {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(rows_of(&[
        "Quick picks",
        "Mixes",
        "New",
    ])));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    let asked = key(&mut app, KeyCode::Char('u'));
    assert!(matches!(asked, Some(Action::LoadHome)), "{asked:?}");
    assert_eq!(app.status.as_deref(), Some("refreshing the home page…"));

    // Fewer rows this time: the selection comes up to the last, which
    // enter opens.
    app.update(Action::HomeLoaded(rows_of(&["Fresh picks"])));
    let text = drawn(&mut app);
    assert!(text.contains("Fresh picks"), "{text}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("Fresh picks album")
    );

    // A home the service leaves empty is drawn from the collection, so
    // that is what is read again.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(rows_of(&[])));
    assert!(matches!(
        key(&mut app, KeyCode::Char('u')),
        Some(Action::LoadFavourites)
    ));

    // Explore the same way.
    let mut app = signed_in(sidebar::Section::Explore);
    app.update(Action::ExploreLoaded(rows_of(&["Genres", "Moods"])));
    press(&mut app, KeyCode::Char('j'));
    assert!(matches!(
        key(&mut app, KeyCode::Char('u')),
        Some(Action::LoadExplore)
    ));
    assert_eq!(app.status.as_deref(), Some("refreshing Explore…"));
    app.update(Action::ExploreLoaded(rows_of(&["Decades"])));
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("Decades album")
    );

    // And a list, for what was added elsewhere since.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::TracksLoaded {
        tracks: some_tracks(&["Get Lucky"]),
        favourites: None,
        asked: 1,
    });
    let asked = key(&mut app, KeyCode::Char('u'));
    assert!(
        matches!(asked, Some(Action::LoadList(sidebar::Section::Tracks))),
        "{asked:?}"
    );
    assert!(drawn(&mut app).contains("Get Lucky"), "until it is in");
    assert!(key(&mut app, KeyCode::Char('u')).is_none(), "on its way");

    // Nor signed out, where there is nothing to read it with.
    let mut app = signed_in(sidebar::Section::Music);
    app.session = None;
    assert!(key(&mut app, KeyCode::Char('u')).is_none());
    assert_eq!(app.status, None);
}

#[test]
fn the_word_of_a_page_read_again_goes_as_it_comes_or_fails() {
    use sidebar::Section::{Explore, Music, Picks, Settings, Tracks};
    for section in [Music, Explore, Picks, Tracks] {
        let refreshing = || {
            let mut app = signed_in(section);
            press(&mut app, KeyCode::Char('u'));
            let screen = drawn(&mut app);
            assert!(screen.contains("refreshing"), "{section:?}:\n{screen}");
            app
        };
        let mut app = refreshing();
        let read = match section {
            Music => Action::HomeLoaded(rows_of(&["Fresh"])),
            Explore => Action::ExploreLoaded(rows_of(&["Fresh"])),
            Picks => picks_read(&app, Ok(rows_of(&["Fresh"]))),
            _ => Action::TracksLoaded {
                tracks: some_tracks(&["Fresh"]),
                favourites: None,
                asked: 1,
            },
        };
        app.update(read);
        let screen = drawn(&mut app);
        assert!(
            screen.contains("Fresh") && !screen.contains("refreshing"),
            "{section:?}:\n{screen}"
        );

        // One that fails is told of on its page alone, left since.
        let mut app = refreshing();
        app.update(Action::GoToSection(Settings));
        app.update(Action::LoadFailed {
            section,
            why: "down".into(),
        });
        assert_eq!(app.status, None, "{section:?}");
    }
}

/// A home page of one row, "Mixes", of `n` album cards.
fn mixes(n: usize) -> Box<crate::browse::Home> {
    let card = |i: usize| {
        let mut card = carousel::Card::new(format!("Mix {i}"), "Someone");
        card.target = Some(carousel::Target::Album(i.to_string()));
        card
    };
    Box::new(crate::browse::Home {
        rows: vec![crate::browse::HomeRow {
            heading: "Mixes".into(),
            kind: crate::browse::RowKind::Carousel,
            cards: (0..n).map(card).collect(),
            more: None,
            own_played: false,
            stations: false,
        }],
    })
}

#[test]
fn a_page_read_again_keeps_each_row_on_its_card_and_explore_comes_back_refreshed() {
    let selected = |app: &App| app.selected_card().map(|c| c.title);

    // A row keeps the card it had selected, or its last when it has fewer.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(mixes(4)));
    drawn(&mut app);
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('l'));
    app.update(Action::HomeLoaded(mixes(4)));
    assert_eq!(selected(&app).as_deref(), Some("Mix 2"));
    app.update(Action::HomeLoaded(mixes(2)));
    assert_eq!(selected(&app).as_deref(), Some("Mix 1"));

    // Scrolled along a long row that comes back short: drawn from its
    // start again, its last card in sight.
    app.update(Action::HomeLoaded(mixes(12)));
    drawn(&mut app);
    for _ in 0..10 {
        press(&mut app, KeyCode::Char('l'));
    }
    assert!(!drawn(&mut app).contains("Mix 1 "), "scrolled past it");
    app.update(Action::HomeLoaded(mixes(2)));
    let text = drawn(&mut app);
    assert!(text.contains("Mix 1"), "{text}");

    // A home drawn from the collection: the service's empty page arriving
    // again leaves the selection on its row, and a row gone brings it up
    // to the last.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(rows_of(&[])));
    app.update(Action::PlaylistsLoaded(vec![
        crate::library::Playlist::sample("Mine", 3),
    ]));
    app.update(Action::AlbumsLoaded(vec![crate::library::Album {
        id: "a1".into(),
        title: "Blue".into(),
        artist: "Miles".into(),
        artists: Vec::new(),
        year: None,
        cover: None,
        track_count: 5,
        explicit: false,
        released: None,
        added: None,
    }]));
    app.update(Action::ArtistsLoaded(vec![crate::library::Artist {
        id: "7".into(),
        name: "Daft Punk".into(),
        picture: None,
        added: None,
    }]));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('u'));
    app.update(Action::HomeLoaded(rows_of(&[])));
    assert_eq!(selected(&app).as_deref(), Some("Daft Punk"));
    app.update(Action::ArtistsLoaded(Vec::new()));
    assert_eq!(selected(&app).as_deref(), Some("Blue"));

    // Explore's list, read again while an album opened from it is up: the
    // album stays, and back finds the new list.
    let mut app = signed_in(sidebar::Section::Explore);
    app.update(Action::ExploreLoaded(rows_of(&["Genres", "Moods"])));
    key(&mut app, KeyCode::Char('u'));
    press(&mut app, KeyCode::Enter);
    app.update(Action::ExploreLoaded(rows_of(&["Decades"])));
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("Genres album")
    );
    app.update(Action::GoBack);
    let text = drawn(&mut app);
    assert!(
        text.contains("Decades") && !text.contains("Moods"),
        "{text}"
    );

    // A genre in the pane and one on a level: Explore's reply goes to its
    // own list, and over neither.
    let mut app = signed_in(sidebar::Section::Explore);
    let genre = |app: &mut App, name: &str| {
        app.opened_page = Some(home::HomeState {
            heading: Some(name.into()),
            rows: crate::shell::home_rows(rows_of(&[&format!("{name} playlists")]).rows),
            ..Default::default()
        });
    };
    genre(&mut app, "Hip-Hop");
    let level = app.take_level();
    app.remember(level);
    genre(&mut app, "Jazz");
    app.update(Action::ExploreLoaded(rows_of(&["Decades"])));
    let text = drawn(&mut app);
    assert!(
        text.contains("Jazz playlists") && !text.contains("Decades"),
        "{text}"
    );
    app.update(Action::GoBack);
    let text = drawn(&mut app);
    assert!(
        text.contains("Hip-Hop playlists") && !text.contains("Decades"),
        "{text}"
    );

    // An Explore that comes back empty says so on Explore, not over a genre.
    app.update(Action::ExploreLoaded(rows_of(&[])));
    let text = drawn(&mut app);
    assert!(
        text.contains("Hip-Hop playlists") && !text.contains("no Explore page"),
        "{text}"
    );
}

#[test]
fn a_row_read_again_in_another_order_keeps_its_card_lit_and_enter_opens_it() {
    // What was played last comes first in a row of what was. The cursor
    // kept its number, which the card before its own had by then.
    use sidebar::Section::{Explore, Music, Picks};
    let read = |app: &mut App, section, page| {
        let read = match section {
            Music => Action::HomeLoaded(page),
            Explore => Action::ExploreLoaded(page),
            _ => picks_read(app, Ok(page)),
        };
        app.update(read);
    };
    for section in [Music, Explore, Picks] {
        let mut app = signed_in(section);
        read(&mut app, section, mixes(4));
        press(&mut app, KeyCode::Char('l'));
        let mut again = mixes(4);
        again.rows[0].cards.rotate_right(1);
        read(&mut app, section, again);
        let names = ["Mix 0", "Mix 1", "Mix 2", "Mix 3"];
        let lit = super::collections::lit(&mut app, &names);
        assert_eq!(lit, Some("Mix 1"), "{section:?}");
        press(&mut app, KeyCode::Enter);
        let opened = app.open.map(|open| open.title);
        assert_eq!(opened.as_deref(), Some("Mix 1"), "{section:?}");
    }
}

#[test]
fn an_empty_home_is_built_from_the_collection_as_it_loads() {
    // Deezer answers its home page with no rows at all, so the Music
    // page was blank while Playlists and Albums had plenty.
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::HomeLoaded(Box::new(crate::browse::Home {
        rows: Vec::new(),
    })));
    assert!(app.home.rows.is_empty());
    app.update(Action::PlaylistsLoaded(vec![crate::library::Playlist {
        uuid: "p1".into(),
        title: "Mine".into(),
        track_count: 3,
        duration: None,
        creator: "me".into(),
        owner: None,
        cover: None,
        cover_origin: music::CoverOrigin::Unknown,
        owned: false,
        takes_tracks: false,
        smart: false,
        public: Some(true),
        modified: None,
    }]));
    app.update(Action::AlbumsLoaded(vec![crate::library::Album {
        id: "a1".into(),
        title: "Blue".into(),
        artist: "Miles".into(),
        artists: Vec::new(),
        year: Some("1959".into()),
        cover: None,
        track_count: 5,
        explicit: false,
        released: None,
        added: None,
    }]));
    let headings: Vec<&str> = app.home.rows.iter().map(|r| r.heading.as_str()).collect();
    assert_eq!(headings, ["Playlists", "Favourite albums"]);
    assert_eq!(app.home.rows[1].cards[0].title, "Blue");

    // A home page with rows of its own is left alone.
    app.update(Action::HomeLoaded(Box::new(crate::browse::Home {
        rows: vec![crate::browse::HomeRow {
            heading: "Picks".into(),
            kind: Default::default(),
            cards: vec![carousel::Card::new("x", "y")],
            more: None,
            own_played: false,
            stations: false,
        }],
    })));
    app.update(Action::AlbumsLoaded(Vec::new()));
    assert_eq!(app.home.rows.len(), 1);
    assert_eq!(app.home.rows[0].heading, "Picks");
}

#[test]
fn an_empty_home_says_loading_until_the_reply_and_nothing_after() {
    let text_of = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        geometry::text(terminal.backend().buffer())
    };
    let mut app = signed_in(sidebar::Section::Music);
    assert!(text_of(&mut app).contains("Loading"), "before the reply");
    app.update(Action::HomeLoaded(Box::new(crate::browse::Home {
        rows: Vec::new(),
    })));
    let text = text_of(&mut app);
    assert!(
        !text.contains("Loading") && text.contains("nothing to show"),
        "{text}"
    );
}

#[test]
fn a_home_or_explore_page_that_fails_says_why_until_u_asks_again_and_keeps_the_rows_it_had() {
    for (section, name, load) in [
        (sidebar::Section::Music, "the home page", "LoadHome"),
        (sidebar::Section::Explore, "Explore", "LoadExplore"),
    ] {
        let mut app = signed_in(section);
        let ask_and_fail = |app: &mut App| {
            let asked = key(app, KeyCode::Char('u'));
            assert_eq!(format!("{asked:?}"), format!("Some({load})"));
            assert!(!drawn(app).contains("Could not load"), "on its way");
            app.update(Action::LoadFailed {
                section,
                why: "error sending request for url \
                      (https://api.example/v1/pages/home?token=s3cret): operation timed out"
                    .into(),
            });
            let said = app.status.clone().unwrap_or_default();
            let wanted = format!("could not load {name}: error sending request");
            assert!(said.starts_with(&wanted), "{said}");
        };
        // Refused twice: asked for again, it says so rather than why it
        // failed before.
        for _ in 0..2 {
            ask_and_fail(&mut app);
            let text = drawn(&mut app);
            for shown in [
                &*format!("Could not load {name}:"),
                // Longer than the pane is wide.
                "error sending request for url",
                "(https://api.example/v1/pages/home?<redacted>): operation timed out",
                "u tries again.",
            ] {
                assert!(text.contains(shown), "{shown}:\n{text}");
            }
            assert!(!text.contains("Loading"), "{text}");
        }

        let page = Box::new(picks_of_one());
        app.update(match section {
            sidebar::Section::Music => Action::HomeLoaded(page),
            _ => Action::ExploreLoaded(page),
        });
        ask_and_fail(&mut app);
        let text = drawn(&mut app);
        assert!(
            text.contains("Lead") && !text.contains("Could not load"),
            "{text}"
        );
        // A page opened from one of its cards and found empty is another.
        app.update(Action::ActivateSelection);
        app.update(Action::PageLoaded {
            request: open_request(&app),
            title: "Lead".into(),
            home: Box::default(),
        });
        let text = drawn(&mut app);
        assert!(
            text.contains("has nothing to show here yet") && !text.contains("Could not load"),
            "{text}"
        );
        // Its rows up, the page that failed is asked for again all the same
        // once it is gone back to.
        app.update(Action::GoToSection(sidebar::Section::Settings));
        let back = app.update(Action::GoToSection(section));
        assert_eq!(format!("{back:?}"), format!("Some({load})"));
    }
}

#[test]
fn an_empty_explore_says_the_service_has_none_and_leaves_the_home_page_to_its_rows() {
    let mut app = signed_in(sidebar::Section::Explore);
    app.update(Action::ExploreLoaded(Box::new(crate::browse::Home {
        rows: Vec::new(),
    })));
    assert!(drawn(&mut app).contains("has no Explore page"));
    // Read again, it says how far that has got instead.
    key(&mut app, KeyCode::Char('u'));
    assert!(drawn(&mut app).contains("Loading"));
    app.update(Action::HomeLoaded(Box::new(picks_of_one())));
    let moved = key(&mut app, KeyCode::Char('1')).expect("bound");
    app.update(moved);
    let text = drawn(&mut app);
    assert!(
        text.contains("Lead") && !text.contains("no Explore page"),
        "{text}"
    );
}

#[test]
fn local_files_without_a_folder_ask_for_one_and_write_it() {
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Local;
    app.update(Action::BeginLogin);
    assert!(matches!(
        &app.login,
        login::LoginState::Text { field: login::Field::Folder, typed } if typed == "~/Music"
    ));

    for _ in 0..7 {
        key(&mut app, KeyCode::Backspace);
    }
    // Whole on each system: with no drive, a path is not on Windows.
    let nowhere = if cfg!(windows) {
        r"C:\nowhere"
    } else {
        "/nowhere"
    };
    for c in nowhere.chars() {
        assert!(
            key(&mut app, KeyCode::Char(c)).is_none(),
            "{c} is typed, not bound"
        );
    }
    let sent = match key(&mut app, KeyCode::Enter) {
        Some(Action::Typed(login::Field::Folder, path)) => path,
        other => panic!("Enter sends the folder, got {other:?}"),
    };
    assert_eq!(sent, nowhere);
    assert!(app
        .update(Action::Typed(login::Field::Folder, sent))
        .is_none());
    assert!(
        matches!(app.login, login::LoginState::Failed(_)),
        "{:?}",
        app.login
    );
    assert!(
        app.config.local.folders.is_empty(),
        "nothing is written for a path that is not there"
    );
    let screen = drawn(&mut app);
    let refused = format!("{nowhere} is not a folder");
    assert!(screen.contains(&refused), "{screen}");
    // Asked again, the box holds that path, to put right rather than type
    // whole.
    press(&mut app, KeyCode::Enter);
    let screen = drawn(&mut app);
    let again = format!("folder: {nowhere} ");
    assert!(screen.contains(&again), "{screen}");
    assert!(!screen.contains("~/Music"), "{screen}");
    key(&mut app, KeyCode::Backspace);
    let sent = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(&sent, Some(Action::Typed(login::Field::Folder, path)) if format!("{path}e") == nowhere),
        "{sent:?}"
    );

    let here = std::env::temp_dir().display().to_string();
    assert!(matches!(
        app.update(Action::Typed(login::Field::Folder, here.clone())),
        Some(Action::BeginLogin)
    ));
    assert_eq!(app.config.local.folders, vec![here]);
}

#[test]
fn slash_in_the_help_searches_the_keys() {
    let shown = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(130, 60)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        crate::shell::geometry::text(terminal.backend().buffer())
    };
    let mut app = signed_in(sidebar::Section::Music);
    // A rebound key is still its own letter in the search.
    let binds = [("quit".to_string(), "x".to_string())]
        .into_iter()
        .collect();
    app.keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
    key(&mut app, KeyCode::Char('?'));
    key(&mut app, KeyCode::Char('/'));
    assert!(app.showing_help, "`/` searches rather than closing");
    // Typed as most people type: no accent, any case, and `q` a letter.
    for c in "SECONDS q".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    assert_eq!(app.help_search.query, "SECONDS q");
    key(&mut app, KeyCode::Backspace);
    key(&mut app, KeyCode::Backspace);
    assert!(
        app.showing_help && !app.should_quit,
        "q was typed, not obeyed"
    );
    let help = shown(&mut app);
    assert!(help.contains("ten seconds forward or back"), "{help}");
    assert!(help.contains("Playing"), "under its heading: {help}");
    assert!(
        !help.contains("pause or resume"),
        "the rest is filtered out: {help}"
    );
    assert!(
        !help.contains("Moving around"),
        "and so are empty headings: {help}"
    );

    // Enter keeps the result and gives the keys back: j scrolls, others close.
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char('j'));
    assert!(app.showing_help);
    assert!(shown(&mut app).contains("ten seconds forward"));
    key(&mut app, KeyCode::Char('x'));
    assert!(!app.showing_help);

    // Opened again, the whole list; esc while typing clears the search.
    key(&mut app, KeyCode::Char('?'));
    assert!(shown(&mut app).contains("pause or resume"));
    key(&mut app, KeyCode::Char('/'));
    key(&mut app, KeyCode::Char('z'));
    key(&mut app, KeyCode::Esc);
    assert!(app.showing_help);
    assert!(shown(&mut app).contains("Moving around"));
}

#[test]
fn what_opens_over_the_panes_is_drawn_on_top_of_them() {
    let shown = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(130, 40)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<String>()
    };

    let mut app = signed_in(sidebar::Section::Music);
    assert!(!shown(&mut app).contains("Nothing is playing."));
    app.lyrics.open = true;
    assert!(
        shown(&mut app).contains("Nothing is playing."),
        "the lyrics pane"
    );

    let mut app = signed_in(sidebar::Section::Music);
    assert!(!shown(&mut app).contains(" Keys "));
    app.showing_help = true;
    app.help_scroll = u16::MAX;
    let help = shown(&mut app);
    assert!(help.contains(" Keys "), "the help sheet");
    assert!(
        app.help_scroll < u16::MAX,
        "the scroll is clamped to the sheet"
    );

    let mut app = signed_in(sidebar::Section::Music);
    app.session = None;
    app.login = login::LoginState::Failed("network unreachable".into());
    assert!(
        shown(&mut app).contains("network unreachable"),
        "the sign-in"
    );
}

/// Song `n` of an album, which `c` opens.
fn song(n: u64) -> crate::domain::Track {
    crate::domain::Track {
        id: crate::domain::TrackId::from(n),
        album_id: Some("al-1".into()),
        album: "Album".into(),
        ..crate::domain::Track::sample(&format!("Song {n}"), "Band", Duration::from_secs(60))
    }
}

/// The Tracks section's answer: `songs`, as asked for at `asked`.
fn read(app: &mut App, songs: &[u64], asked: u64) {
    app.update(Action::TracksLoaded {
        tracks: songs.iter().copied().map(song).collect(),
        favourites: None,
        asked,
    });
}

#[test]
fn the_tracks_section_keeps_its_rows_on_the_way_back_from_an_album() {
    // Opening it emptied the section, which on a large library is read
    // over dozens of requests: nothing was drawn until the last was in.
    let mut app = signed_in(sidebar::Section::Tracks);
    read(&mut app, &[1, 2, 3, 4], 1);
    for _ in 0..2 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char('c'));
    let back = |app: &mut App| {
        assert!(app.open.is_some(), "the album is up");
        let back = key(app, KeyCode::Esc).expect("escape steps back");
        let reading = app.update(back);
        assert_eq!(lit_song(app).as_deref(), Some("Song 3"));
        reading
    };
    let readings: [&[u64]; 2] = [&[5, 1, 2, 3, 4], &[6, 5, 1, 2, 3, 4]];
    for (asked, songs) in (2..).zip(readings) {
        // Read again all the same, for a song starred in the album.
        let reading = back(&mut app);
        assert!(
            matches!(reading, Some(Action::LoadList(sidebar::Section::Tracks))),
            "{reading:?}"
        );
        // On into the album and back before the answer is in: it is waited
        // for, and no other is asked for.
        press(&mut app, KeyCode::Char(']'));
        let another = back(&mut app);
        assert!(another.is_none(), "{another:?}");
        read(&mut app, songs, asked);
        assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"));
        let screen = drawn(&mut app);
        assert!(screen.contains(&format!("Song {}", songs[0])), "{screen}");
        press(&mut app, KeyCode::Char(']'));
    }
}

#[test]
fn u_reads_the_tracks_again_after_a_reading_that_failed_over_their_rows() {
    let mut app = signed_in(sidebar::Section::Tracks);
    read(&mut app, &[1, 2], 1);
    press(&mut app, KeyCode::Char('c'));
    press(&mut app, KeyCode::Esc);
    app.update(Action::LoadFailed {
        section: sidebar::Section::Tracks,
        why: "down".into(),
    });
    let screen = drawn(&mut app);
    assert!(screen.contains("Song 2"), "{screen}");
    let asked = [(); 2].map(|()| key(&mut app, KeyCode::Char('u')));
    let tracks = sidebar::Section::Tracks;
    assert!(
        matches!(&asked, [Some(Action::LoadList(list)), None] if *list == tracks),
        "{asked:?}"
    );
}

#[test]
fn tracks_read_while_a_radio_is_open_are_in_the_section_after_it() {
    // The pane is the radio's, or the queue's opened over it: written there,
    // they would take the place of what it lists, and they were dropped.
    for queue in [false, true] {
        let mut app = signed_in(sidebar::Section::Tracks);
        read(&mut app, &[1, 2], 1);
        press(&mut app, KeyCode::Char('R'));
        app.update(Action::CollectionLoaded {
            request: open_request(&app),
            tracks: vec![song(9)],
        });
        if queue {
            press(&mut app, KeyCode::Char('Q'));
        }
        read(&mut app, &[1, 2, 3], 2);
        if queue {
            press(&mut app, KeyCode::Esc);
        }
        let radio = drawn(&mut app);
        assert!(
            radio.contains("Song 9") && !radio.contains("Song 3"),
            "queue {queue}:\n{radio}"
        );
        press(&mut app, KeyCode::Esc);
        let section = drawn(&mut app);
        assert!(
            section.contains("Song 3") && !section.contains("Song 9"),
            "queue {queue}:\n{section}"
        );
    }
}

#[test]
fn the_tracks_under_an_album_go_with_an_expired_session_and_come_back_with_the_next() {
    // Read before the album is left, and after.
    for left_first in [false, true] {
        let mut app = signed_in(sidebar::Section::Tracks);
        read(&mut app, &[1, 2, 3, 4], 1);
        for _ in 0..2 {
            press(&mut app, KeyCode::Char('j'));
        }
        press(&mut app, KeyCode::Char('c'));
        app.update(Action::SessionExpired);
        // Another account's, it may be.
        let ready = app.update(Action::SessionOpened(sample_session()));
        app.update(ready.expect("the session is ready"));
        if left_first {
            press(&mut app, KeyCode::Esc);
            assert!(app.open.is_none(), "the album is left");
        }
        let unread = drawn(&mut app);
        assert!(!unread.contains("Song "), "{unread}");
        let asked = crate::catalogue::Session::last_asked() + 1;
        read(&mut app, &[5, 1, 2, 3, 4], asked);
        if !left_first {
            let album = drawn(&mut app);
            assert!(
                !album.contains("Song "),
                "the pane is the album's:\n{album}"
            );
            press(&mut app, KeyCode::Esc);
        }
        assert_eq!(
            lit_song(&mut app).as_deref(),
            Some("Song 3"),
            "left first {left_first}"
        );
    }
}

#[test]
fn the_tracks_section_read_again_after_an_album_lights_its_track_though_a_row_above_it_went() {
    let back_from_its_album = |app: &mut App| {
        press(app, KeyCode::Char('c'));
        assert!(app.open.is_some(), "the album is open");
        let back = key(app, KeyCode::Esc).expect("escape steps back");
        app.update(back);
    };
    let mut app = signed_in(sidebar::Section::Tracks);
    read(&mut app, &[1, 2, 3, 4], 1);
    for _ in 0..2 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"));
    back_from_its_album(&mut app);
    // Song 1 deleted while the album was up: Song 3 is a row higher.
    read(&mut app, &[2, 3, 4], 1);
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"));
    // Song 2 deleted before the section is read again, with two tracks come
    // in above.
    back_from_its_album(&mut app);
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId::from(2),
        title: "Song 2".into(),
    });
    read(&mut app, &[6, 7, 3, 4], 1);
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"), "deleted");
    // The queue opened and left before it is, a track come in above.
    back_from_its_album(&mut app);
    key(&mut app, KeyCode::Char('Q'));
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    app.update(back);
    read(&mut app, &[5, 6, 7, 3, 4], 1);
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"), "queue");
}

/// The track lit in the Tracks section as drawn, if one is.
fn lit_song(app: &mut App) -> Option<String> {
    let screen = drawn(app);
    let line = screen
        .lines()
        .find(|l| l.contains('\u{2590}') && l.contains("Song "))?;
    let at = line.find("Song ")?;
    Some(
        line[at..]
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[test]
fn the_tracks_section_comes_back_from_the_queue_and_the_history_on_the_track_it_was_on() {
    let mut app = signed_in(sidebar::Section::Tracks);
    read(&mut app, &[1, 2, 3, 4], 1);
    for _ in 0..2 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"));
    // Nothing is read again: the section's tracks stayed in the pane.
    for list in ['Q', 'H'] {
        key(&mut app, KeyCode::Char(list));
        let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
        let asked = app.update(back);
        assert!(asked.is_none(), "{list}: nothing to read again: {asked:?}");
        assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"), "{list}");
    }
    // An album opened over it takes the pane: the section is read again on
    // the way back, and the cursor is on its track still once it is.
    press(&mut app, KeyCode::Char('c'));
    assert!(app.open.is_some(), "the album is open");
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    let asked = app.update(back);
    assert!(
        matches!(asked, Some(Action::LoadList(sidebar::Section::Tracks))),
        "{asked:?}"
    );
    read(&mut app, &[1, 2, 3, 4], 2);
    assert_eq!(
        lit_song(&mut app).as_deref(),
        Some("Song 3"),
        "after the album"
    );
    // Read again with a track come in above it, the cursor stays on it,
    // here and in the section seen from the queue.
    read(&mut app, &[5, 1, 2, 3, 4], 2);
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"));
    key(&mut app, KeyCode::Char('Q'));
    read(&mut app, &[6, 5, 1, 2, 3, 4], 3);
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    app.update(back);
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 3"), "found again");
    // Its file deleted from the history, the cursor is on what took its
    // place.
    key(&mut app, KeyCode::Char('H'));
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId::from(3),
        title: "Song 3".into(),
    });
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    app.update(back);
    assert_eq!(
        lit_song(&mut app).as_deref(),
        Some("Song 4"),
        "the next one"
    );
    // And the last row gone, the cursor is on the row left last.
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(
        lit_song(&mut app).as_deref(),
        Some("Song 4"),
        "already last"
    );
    key(&mut app, KeyCode::Char('Q'));
    app.update(Action::FileDeleted {
        id: crate::domain::TrackId::from(4),
        title: "Song 4".into(),
    });
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    app.update(back);
    assert_eq!(lit_song(&mut app).as_deref(), Some("Song 2"));
}

#[test]
fn a_list_filtered_by_romaji_shows_the_song_whose_title_is_read_so() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Kirari", "群青"]);
    press(&mut app, KeyCode::Char('/'));
    for letter in "gunjou".chars() {
        press(&mut app, KeyCode::Char(letter));
    }
    // A wide letter takes two columns, the second left blank.
    let shown = drawn(&mut app);
    assert!(shown.contains('群') && !shown.contains("Kirari"), "{shown}");
}
