use super::*;

#[test]
fn every_card_a_grid_counts_as_visible_is_drawn() {
    // The Feed showed six of fourteen releases: `rows` said how many
    // fit and the loop drew fewer, so the rest were reachable by the
    // keys and invisible on screen. Asked of the albums now, the Feed
    // having become a page of rows -- this is about the grid, and the
    // albums are one.
    let mut app = signed_in(sidebar::Section::Albums);
    app.update(Action::AlbumsLoaded(
        (0..14)
            .map(|i| crate::library::Album {
                id: (i).to_string(),
                title: format!("Release {i}"),
                artist: "An Artist".into(),
                artists: Vec::new(),
                year: None,
                cover: None,
                track_count: 0,
                explicit: false,
                released: None,
                added: None,
            })
            .collect(),
    ));

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 40)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(&terminal.backend().buffer().clone());

    // Counted by title, so this covers the rows drawn whole. The row
    // at the fold is cut off — its title is the first thing to go — so
    // what it holds is that no whole row is missing.
    let drawn = (0..14)
        .filter(|i| text.contains(&format!("Release {i}")))
        .count();
    let (cols, rows) = app.grid_geometry();
    let whole_rows = rows.saturating_sub(1);
    assert!(
        drawn >= (cols * whole_rows).min(14),
        "the grid drew {drawn} cards where {} rows fit whole\n{text}",
        whole_rows
    );
}

#[test]
fn v_shows_the_albums_and_playlists_as_a_list_and_back() {
    let mut app = with_albums(30);
    let kept = std::env::temp_dir().join(format!("cards-{}.json", std::process::id()));
    app.state_path = Some(kept.clone());
    // A column that says the same on every row is dropped, as an album's
    // own track list drops ALBUM.
    app.albums[1].year = Some("1999".into());
    let press = |app: &mut App, c: char| {
        if let Some(action) = key(app, KeyCode::Char(c)) {
            app.update(action);
        }
    };
    let shown = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 40)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        geometry::text(terminal.backend().buffer())
    };
    let grid_rows = shown(&mut app)
        .lines()
        .filter(|l| l.contains("Album "))
        .count();

    press(&mut app, 'v');
    let written = std::fs::read_to_string(&kept).unwrap_or_default();
    let _ = std::fs::remove_file(&kept);
    let written: crate::state::State = serde_json::from_str(&written).expect("the state written");
    assert_eq!(
        written.cards,
        crate::state::CardLayout::List,
        "kept for next time"
    );
    let text = shown(&mut app);
    // The rows every track list draws: numbered, title, artist and year
    // side by side, under the columns they are.
    let header = text
        .lines()
        .find(|l| l.contains("TITLE"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        header.contains("ARTIST") && header.contains("YEAR"),
        "{header}"
    );
    // No service hands an album's length to the list: a column of nothing
    // is not drawn.
    assert!(!header.contains("TIME"), "{header}");
    let row = text
        .lines()
        .find(|l| l.contains("Album 0 "))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        row.contains('1') && row.contains("Artist 0") && row.contains("2026"),
        "{row}"
    );
    assert!(
        !row.contains("0:00"),
        "no length is not a length of nothing: {row}"
    );
    let listed = text.lines().filter(|l| l.contains("Album ")).count();
    assert!(listed > grid_rows, "a list holds more: {listed}\n{text}");

    // j is one album down, not a row of covers.
    press(&mut app, 'j');
    assert_eq!(app.album_grid.selected, 1);
    // And it goes all the way down, scrolled into view.
    for _ in 0..40 {
        press(&mut app, 'j');
    }
    assert_eq!(app.album_grid.selected, 29);
    assert!(shown(&mut app).contains("Album 29 "));

    // The playlists are drawn the same way, by who made them.
    let playlist = |title: &str, count: u32| crate::library::Playlist {
        uuid: title.into(),
        title: title.into(),
        track_count: count,
        duration: Some(std::time::Duration::from_secs(45 * 60)),
        creator: "TIDAL".into(),
        owner: None,
        cover: None,
        cover_origin: music::CoverOrigin::Unknown,
        owned: false,
        takes_tracks: false,
        smart: false,
        public: Some(true),
        modified: None,
    };
    app.playlists = vec![playlist("Road trip", 12), playlist("Focus", 30)];
    press(&mut app, '3');
    assert_eq!(app.state.cards, crate::state::CardLayout::List);
    let text = shown(&mut app);
    let row = text
        .lines()
        .find(|l| l.contains("Road trip"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        row.contains("TIDAL") && row.contains("12 tracks") && row.contains("45:00"),
        "{row}"
    );

    press(&mut app, 'v');
    assert_eq!(
        app.state.cards,
        crate::state::CardLayout::Grid,
        "and back to covers"
    );
}

/// Whether the row lit on the screen is of the album `title`.
fn lights(screen: &str, title: &str) -> bool {
    let lit = |line: &str| line.contains('\u{2590}') && line.contains(&format!("{title} "));
    screen.lines().any(lit)
}

#[test]
fn v_opens_the_list_on_the_album_selected_among_the_covers() {
    // The covers are scrolled by rows of three, the list by one album: it
    // opened on the ninth, with the cursor on the twenty-fifth.
    let mut app = with_albums(30);
    drawn(&mut app);
    for _ in 0..8 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char('v'));
    let screen = drawn(&mut app);
    assert!(lights(&screen, "Album 24"), "{screen}");
}

#[test]
fn a_filter_typed_at_the_end_of_the_albums_list_shows_what_it_matches() {
    // The one row left was above the window, scrolled to the end of all of
    // them: nothing was drawn under the column headers.
    let mut app = with_albums(30);
    app.state.cards = crate::state::CardLayout::List;
    drawn(&mut app);
    for _ in 0..29 {
        press(&mut app, KeyCode::Char('j'));
    }
    for typed in ['/', '2', '9'] {
        press(&mut app, KeyCode::Char(typed));
    }
    let screen = drawn(&mut app);
    assert!(lights(&screen, "Album 29"), "{screen}");
}

#[test]
fn a_filter_that_keeps_no_card_says_no_matches() {
    use crate::state::CardLayout::{Grid, List};
    let type_in = |app: &mut App| {
        for c in "/zzzz".chars() {
            press(app, KeyCode::Char(c));
        }
        drawn(app)
    };
    for layout in [Grid, List] {
        let mut app = with_albums(3);
        app.state.cards = layout;
        let screen = type_in(&mut app);
        assert!(screen.contains("No matches"), "{layout:?}:\n{screen}");
        press(&mut app, KeyCode::Esc);
        let screen = drawn(&mut app);
        assert!(
            screen.contains("Album 0") && !screen.contains("No matches"),
            "{layout:?}:\n{screen}"
        );

        // Typed before the albums came, it was not in vain.
        let mut app = signed_in(sidebar::Section::Albums);
        app.state.cards = layout;
        let screen = type_in(&mut app);
        assert!(
            screen.contains("Loading") && !screen.contains("No matches"),
            "{layout:?}:\n{screen}"
        );
    }
}

#[test]
fn an_empty_list_says_it_is_loading_then_that_there_is_nothing() {
    use crate::state::CardLayout::{Grid, List};
    use sidebar::Section::{Albums, Playlists, Profiles, Radio, Tracks};
    let session = sample_session();
    let no_station = Action::StationsLoaded {
        from: session.clone(),
        stations: Vec::new(),
    };
    let no_track = Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: None,
        asked: 1,
    };
    for (section, empty) in [
        (Playlists, Action::PlaylistsLoaded(Vec::new())),
        (Albums, Action::AlbumsLoaded(Vec::new())),
        (Profiles, Action::ArtistsLoaded(Vec::new())),
        (Radio, no_station),
        (Tracks, no_track),
    ] {
        for layout in [Grid, List] {
            let mut app = signed_in(section);
            app.session = Some(session.clone());
            app.state.cards = layout;
            let screen = drawn(&mut app);
            assert!(screen.contains("Loading"), "{layout:?}:\n{screen}");
            app.update(empty.clone());
            let screen = drawn(&mut app);
            assert!(
                screen.contains("has nothing to show here yet.") && !screen.contains("Loading"),
                "{layout:?}:\n{screen}"
            );
        }
    }
}

#[test]
fn why_a_view_shown_as_a_list_could_not_be_read_stays_off_its_column_headers() {
    let mut app = signed_in(sidebar::Section::Albums);
    app.state.cards = crate::state::CardLayout::List;
    let why = "the server did not answer in time ".repeat(6);
    app.update(Action::LoadFailed {
        section: sidebar::Section::Albums,
        why,
    });
    app.status = None;
    for height in 8..30 {
        let backend = ratatui::backend::TestBackend::new(80, height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let screen = geometry::text(terminal.backend().buffer());
        let headers = screen.lines().find(|line| line.contains("ARTIST"));
        let alone = |line: &str| {
            let said = ["load", " did ", "server", "answer", "time"];
            !said.iter().any(|word| line.contains(word))
        };
        assert!(headers.is_none_or(alone), "{height} rows:\n{screen}");
        // Both are there where there is room.
        let whole = headers.is_some() && screen.contains("server");
        assert!(height < 20 || whole, "{height} rows:\n{screen}");
    }
}

#[test]
fn albums_read_again_in_vain_stay_up_and_nothing_is_said_of_it() {
    // As they are after `F` on one of them, whose own word is up.
    let mut app = with_albums(3);
    app.update(Action::LoadFailed {
        section: sidebar::Section::Albums,
        why: "down".into(),
    });
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Album 0") && !screen.contains("ould not load"),
        "{screen}"
    );
}

#[test]
fn a_list_read_again_in_vain_is_asked_for_by_u_and_by_the_next_visit() {
    // As the albums are after `F` on another one, which the service took and
    // then could not list: what was read before stayed up for good.
    use sidebar::Section::{Albums, Playlists, Profiles, Radio, Settings};
    let in_vain = |section| {
        let mut app = signed_in(section);
        read(&mut app, section, &["One"]);
        app.update(Action::LoadFailed {
            section,
            why: "down".into(),
        });
        app
    };
    let loads = [
        (Playlists, ["Refresh(Playlists)", "LoadList(Playlists)"]),
        (Albums, ["Refresh(Albums)", "LoadList(Albums)"]),
        (Profiles, ["Refresh(Profiles)", "LoadList(Profiles)"]),
        (Radio, ["LoadStations"; 2]),
    ];
    let asked = loads.map(|(section, _)| {
        let mut stayed = in_vain(section);
        let by_u = key(&mut stayed, KeyCode::Char('u'));
        let mut left = in_vain(section);
        left.update(Action::GoToSection(Settings));
        let by_visit = left.update(Action::GoToSection(section));
        for app in [&mut stayed, &mut left] {
            assert!(drawn(app).contains("One"), "{section:?} goes on listing it");
        }
        [by_u, by_visit].map(|asked| format!("{asked:?}"))
    });
    let each = loads.map(|(_, loads)| loads.map(|load| format!("Some({load})")));
    assert_eq!(asked, each);
}

#[test]
fn u_reads_a_list_again_whatever_it_holds_which_stays_up_with_its_cursor_meanwhile() {
    // It did nothing on a list with something in it, and what was saved or
    // followed on another device showed only at the next start.
    use sidebar::Section::{Albums, Playlists, Profiles, Radio};
    let names = ["One", "Two"];
    let loads = [
        (Playlists, "Refresh(Playlists)"),
        (Albums, "Refresh(Albums)"),
        (Profiles, "Refresh(Profiles)"),
        (Radio, "LoadStations"),
    ];
    for (section, load) in loads {
        let mut app = signed_in(section);
        read(&mut app, section, &names);
        press(&mut app, KeyCode::Char('l'));
        // Once at a time.
        let asked = [(); 2].map(|()| key(&mut app, KeyCode::Char('u')));
        assert_eq!(format!("{asked:?}"), format!("[Some({load}), None]"));
        let screen = drawn(&mut app);
        for shown in ["refreshing", "One", "Two"] {
            assert!(screen.contains(shown), "{shown}:\n{screen}");
        }
        assert_eq!(lit(&mut app, &names), Some("Two"));
    }
}

/// The sections whose cards are a list the service keeps.
const LISTED: [sidebar::Section; 5] = [
    sidebar::Section::Playlists,
    sidebar::Section::Albums,
    sidebar::Section::Profiles,
    sidebar::Section::Radio,
    sidebar::Section::Releases,
];

fn an_album(name: &str) -> crate::library::Album {
    crate::library::Album {
        id: name.into(),
        title: name.into(),
        artist: "Band".into(),
        artists: Vec::new(),
        year: None,
        cover: None,
        track_count: 1,
        explicit: false,
        released: None,
        added: None,
    }
}

fn a_station(id: &str, name: &str) -> music::RadioStation {
    music::RadioStation {
        id: id.into(),
        name: name.into(),
        // Its host is drawn under its name: not to be taken for it.
        address: format!("http://{}.test/live", id.to_lowercase()),
        ..Default::default()
    }
}

/// What `artist` is read to have brought out by `today`: albums by name,
/// each with how many days ago it came out.
pub(super) fn heard(
    artist: &str,
    today: jiff::civil::Date,
    records: &[(&str, i64)],
) -> crate::library::Heard {
    let release = |(name, days): &(&str, i64)| crate::library::Release {
        album: an_album(name),
        day: today.saturating_sub(jiff::Span::new().days(*days)),
        kind: "Album",
    };
    crate::library::Heard {
        artist: crate::library::Artist {
            id: artist.into(),
            name: artist.into(),
            picture: None,
            added: None,
        },
        releases: records.iter().map(release).collect(),
        older: false,
        trouble: None,
    }
}

/// New releases as they are answered for, so many months back from that
/// day.
pub(super) fn answer_releases(
    app: &mut App,
    (months, today): (i64, jiff::civil::Date),
    read: Result<Vec<crate::library::Heard>, String>,
) {
    app.releases_waiting = true;
    app.update(Action::ReleasesLoaded {
        from: app.session.clone().expect("signed in"),
        asked: app.releases_asked,
        months,
        today,
        read,
    });
}

/// New releases as they are read: albums by name, each with how many days
/// ago it came out.
fn read_releases(app: &mut App, records: &[(&str, i64)]) {
    let today = crate::library::today();
    answer_releases(app, (6, today), Ok(vec![heard("Band", today, records)]));
}

/// What `section` lists as it is read, or read again: these `names`, in
/// this order.
fn read(app: &mut App, section: sidebar::Section, names: &[&str]) {
    use sidebar::Section::{Albums, Playlists, Profiles, Radio};
    let artist = |name: &&str| crate::library::Artist {
        id: (*name).into(),
        name: (*name).into(),
        picture: None,
        added: None,
    };
    let each = names.iter();
    let action = match section {
        Playlists => Action::PlaylistsLoaded(each.map(|n| owned_playlist(n, n, true)).collect()),
        Albums => Action::AlbumsLoaded(each.map(|n| an_album(n)).collect()),
        Profiles => Action::ArtistsLoaded(each.map(artist).collect()),
        Radio => Action::StationsLoaded {
            from: app.session.clone().expect("signed in"),
            stations: each.map(|n| a_station(n, n)).collect(),
        },
        _ => {
            let newest_first: Vec<_> = each.copied().zip(0..).collect();
            return read_releases(app, &newest_first);
        }
    };
    app.update(action);
}

/// Which of `names` is drawn lit.
pub(super) fn lit<'a>(app: &mut App, names: &[&'a str]) -> Option<&'a str> {
    let selection = app.palette.selection;
    let buf = geometry::draw(100, 30, |f, _, _| draw(f, app));
    let lit = geometry::text_on(&buf, selection);
    names.iter().copied().find(|name| lit.contains(name))
}

#[test]
fn a_list_read_again_with_one_more_before_the_card_lit_keeps_that_card_lit() {
    // TIDAL lists what was saved last first: an album saved from its page
    // moved the others on, and left the cursor on the one before.
    let names = ["Zero", "One", "Two", "Three"];
    let lit = LISTED.map(|section| {
        let mut app = signed_in(section);
        read(&mut app, section, &names[1..]);
        press(&mut app, KeyCode::Char('l'));
        read(&mut app, section, &names);
        (section, lit(&mut app, &names))
    });
    assert_eq!(lit, LISTED.map(|section| (section, Some("Two"))));
}

#[test]
fn the_word_of_a_list_read_again_goes_as_it_comes() {
    for section in LISTED {
        let mut app = signed_in(section);
        press(&mut app, KeyCode::Char('u'));
        let screen = drawn(&mut app);
        assert!(screen.contains("refreshing"), "{section:?}:\n{screen}");
        read(&mut app, section, &["One"]);
        let screen = drawn(&mut app);
        assert!(
            screen.contains("One") && !screen.contains("refreshing"),
            "{section:?}:\n{screen}"
        );
    }
}

#[test]
fn a_filtered_list_read_again_without_the_card_lit_lights_another_the_filter_keeps() {
    // Kept within all of the list, the cursor was past the end of what the
    // filter left of it: nothing was lit, and Enter and D did nothing.
    let names = ["Jazz A", "Jazz B", "Rock", "Pop"];
    let lit = LISTED.map(|section| {
        let mut app = signed_in(section);
        read(&mut app, section, &names);
        for c in "/jazz".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('l'));
        read(&mut app, section, &["Jazz A", "Rock", "Pop"]);
        (section, lit(&mut app, &names))
    });
    assert_eq!(lit, LISTED.map(|section| (section, Some("Jazz A"))));
}

#[test]
fn a_list_emptied_to_be_read_again_comes_back_with_its_card_lit() {
    // The stations as signing in again leaves them, New releases as an
    // artist is followed; and another list is read in between.
    let names = ["Zero", "One", "Two", "Three"];
    let keeping = crate::catalogue::Shelf {
        stations: Some(Vec::new().into()),
        ..Default::default()
    };
    let session = crate::catalogue::Session::sample_with(std::sync::Arc::new(keeping));
    let followed = Action::FollowChanged {
        what: Favourable::Artist("nina".into()),
        name: "Nina".into(),
        following: true,
    };
    for (section, emptied) in [
        (sidebar::Section::Radio, Action::SessionOpened(session)),
        (sidebar::Section::Releases, followed),
    ] {
        let mut app = signed_in(section);
        read(&mut app, section, &names[1..]);
        press(&mut app, KeyCode::Char('l'));
        app.update(emptied);
        assert_eq!(lit(&mut app, &names), None, "none is listed: {section:?}");
        read(&mut app, sidebar::Section::Albums, &["Blue"]);
        read(&mut app, section, &names);
        assert_eq!(lit(&mut app, &names), Some("Two"), "{section:?}");
    }
}

#[test]
fn a_station_edited_stays_lit_wherever_its_server_lists_it_now() {
    // Renamed to the end of a list its server keeps by name, it left the
    // cursor on the next one, which D then asked about.
    let mut app = signed_in(sidebar::Section::Radio);
    let names = ["Alpha", "Beta", "Zulu"];
    read(&mut app, sidebar::Section::Radio, &names[..2]);
    let edited = music::RadioStation {
        address: "http://elsewhere.test/live".into(),
        ..a_station("Alpha", "Zulu")
    };
    app.update(Action::StationEdited {
        from: app.session.clone().expect("signed in"),
        said: "Alpha changed".into(),
        stations: vec![a_station("Beta", "Beta"), edited],
    });
    assert_eq!(lit(&mut app, &names), Some("Zulu"));
    press(&mut app, KeyCode::Char('D'));
    let asked = matches!(
        &app.prompt,
        Some(playlistedit::Prompt::RemoveStation { name, .. }) if name == "Zulu"
    );
    assert!(asked, "{:?}", app.prompt);
}

#[test]
fn of_two_stations_with_one_address_the_one_lit_stays_lit() {
    let names = ["Day", "Night"];
    let read = |app: &mut App| {
        let station = |name| music::RadioStation {
            address: "http://one.test/live".into(),
            ..a_station(name, name)
        };
        app.update(Action::StationsLoaded {
            from: app.session.clone().expect("signed in"),
            stations: names.map(station).into(),
        });
    };
    let mut app = signed_in(sidebar::Section::Radio);
    read(&mut app);
    press(&mut app, KeyCode::Char('l'));
    read(&mut app);
    assert_eq!(lit(&mut app, &names), Some("Night"));
}

#[test]
fn older_releases_a_filter_finds_better_leave_the_card_lit_where_it_was() {
    // `j` on the last one reads further back, and those with the word as
    // typed go before those with only its letters.
    let mut app = signed_in(sidebar::Section::Releases);
    let names = ["A big one", "Abba"];
    read_releases(&mut app, &[(names[0], 1), (names[1], 240)]);
    for c in "/ab".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(lit(&mut app, &names), Some("A big one"));
    press(&mut app, KeyCode::Char('j'));
    assert!(drawn(&mut app).contains("Abba"), "read further back");
    assert_eq!(lit(&mut app, &names), Some("A big one"));
}

#[test]
fn new_releases_of_another_day_are_read_again_by_a_visit_by_u_and_by_j_past_the_last() {
    // They were read once: in an app left open, what came out since, or was
    // announced for a day gone by, waited for the next start.
    let today = crate::library::today();
    let yesterday = today.yesterday().expect("a day");
    let names = ["Announced", "One", "Two"];
    let records = [(names[0], -1), (names[1], 1), (names[2], 2), ("Old", 240)];
    let read = || Ok(vec![heard("Band", yesterday, &records)]);
    let visit = |app: &mut App| {
        app.update(Action::GoToSection(sidebar::Section::Albums));
        app.update(Action::GoToSection(sidebar::Section::Releases))
    };
    for (way, back) in [("visit", 6), ("u", 6), ("j", 12)] {
        let mut app = signed_in(sidebar::Section::Releases);
        app.update(Action::SessionReady);
        answer_releases(&mut app, (6, yesterday), read());
        assert!(!drawn(&mut app).contains("Announced"), "out tomorrow");
        press(&mut app, KeyCode::Char('l'));
        let asked = match way {
            "visit" => visit(&mut app),
            "u" => key(&mut app, KeyCode::Char('u')),
            _ => key(&mut app, KeyCode::Char('j')).and_then(|down| app.update(down)),
        };
        assert!(
            matches!(asked, Some(Action::LoadReleases { months, of: None, .. }) if months == back),
            "{way}: {asked:?}"
        );
        // What was read stays up until the answer is in, and the cursor on
        // its card.
        assert_eq!(lit(&mut app, &names), Some("Two"), "{way}");
        answer_releases(&mut app, (back, today), read());
        assert!(drawn(&mut app).contains("Announced"), "out today");
        assert_eq!(lit(&mut app, &names), Some("Two"), "{way}");
        // Once a day.
        let asked = visit(&mut app);
        assert!(asked.is_none(), "{asked:?}");
    }
}

#[test]
fn u_reads_new_releases_again_as_far_back_as_they_are_listed_and_keeps_them_up_when_it_cannot() {
    let today = crate::library::today();
    // Band has older ones still each time.
    let read = |records: &[(&str, i64)]| {
        let older = true;
        let band = heard("Band", today, records);
        Ok(vec![crate::library::Heard { older, ..band }])
    };
    let mut app = signed_in(sidebar::Section::Releases);
    app.update(Action::SessionReady);
    answer_releases(&mut app, (6, today), read(&[("Fresh", 1)]));
    let shows = |app: &mut App, wanted: &[&str]| {
        let screen = drawn(app);
        assert!(
            wanted.iter().all(|shown| screen.contains(shown)),
            "{screen}"
        );
    };
    let further = |app: &mut App, months, records: &[(&str, i64)]| {
        shows(app, &["Fresh"]);
        press(app, KeyCode::Char('j'));
        answer_releases(app, (months, today), read(records));
    };
    let both = [("Fresh", 1), ("Older", 240)];
    further(&mut app, 12, &both);
    let all_since = |asked: Option<Action>, back: i64| {
        let all =
            matches!(asked, Some(Action::LoadReleases { months, of: None, .. }) if months == back);
        assert!(all, "{back} months back: {asked:?}");
    };
    all_since(key(&mut app, KeyCode::Char('u')), 12);
    shows(&mut app, &["refreshing New releases", "Fresh", "Older"]);
    let twice = key(&mut app, KeyCode::Char('u'));
    assert!(twice.is_none(), "on its way: {twice:?}");
    answer_releases(&mut app, (12, today), Err("offline".into()));
    shows(&mut app, &["offline", "Fresh", "Older"]);
    // Asked for again as they are gone back to, as any list is, whatever
    // was read further back in between of the one with older ones.
    further(&mut app, 18, &both);
    app.update(Action::GoToSection(sidebar::Section::Albums));
    all_since(
        app.update(Action::GoToSection(sidebar::Section::Releases)),
        18,
    );
}

#[test]
fn new_releases_read_again_lose_an_artist_let_go_since_and_keep_what_one_that_fails_had() {
    let today = crate::library::today();
    let names = ["Azure", "Golden", "Ancient"];
    let listed = |app: &mut App| {
        let screen = drawn(app);
        names.map(|name| screen.contains(name))
    };
    let mut app = signed_in(sidebar::Section::Releases);
    let nina = crate::library::Heard {
        older: true,
        ..heard("Nina", today, &[(names[0], 1)])
    };
    let omar = heard("Omar", today, &[(names[1], 2)]);
    answer_releases(&mut app, (6, today), Ok(vec![nina, omar]));
    assert_eq!(listed(&mut app), [true, true, false]);
    // Further back, Nina alone is asked about: Omar keeps his.
    let down = key(&mut app, KeyCode::Char('j')).expect("bound");
    assert!(app.update(down).is_some(), "further back");
    let nina = heard("Nina", today, &[(names[0], 1), (names[2], 240)]);
    answer_releases(&mut app, (12, today), Ok(vec![nina]));
    assert_eq!(listed(&mut app), [true; 3]);
    // Omar let go on another device since, Lea followed, and Nina not
    // answered for.
    let asked = key(&mut app, KeyCode::Char('u'));
    assert!(asked.is_some(), "read again");
    let nina = crate::library::Heard {
        trouble: Some("busy".into()),
        ..heard("Nina", today, &[])
    };
    let lea = heard("Lea", today, &[]);
    answer_releases(&mut app, (12, today), Ok(vec![lea, nina]));
    assert_eq!(listed(&mut app), [true, false, true]);
    let said = app.status.clone().unwrap_or_default();
    let refused = "1 of 2 artists could not be read: busy";
    assert!(said.contains(refused), "{said}");
}

#[test]
fn a_playlist_with_no_track_says_nothing_of_how_the_tracks_section_was_read() {
    // An open playlist is drawn by what draws the section under it.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::LoadFailed {
        section: sidebar::Section::Tracks,
        why: "down".into(),
    });
    with_open_playlist(&mut app, "road");
    let request = open_request(&app);
    app.update(Action::CollectionLoaded {
        request,
        tracks: Vec::new(),
    });
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Road") && !screen.contains("Could not load"),
        "{screen}"
    );
}

#[test]
fn why_a_page_is_empty_is_never_drawn_over_the_player_bar() {
    use sidebar::Section::{Albums, Music, Tracks};
    for section in [Music, Albums, Tracks] {
        let mut told = Vec::new();
        for rows in 6..=20 {
            let mut app = signed_in(section);
            app.update(Action::LoadFailed {
                section,
                why: "down".into(),
            });
            let backend = ratatui::backend::TestBackend::new(100, rows);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let text = geometry::text(terminal.backend().buffer());
            let at = text.lines().position(|line| line.contains("tries again"));
            let bar = usize::from(rows) - usize::from(layout::NOW_PLAYING_HEIGHT);
            assert!(at.is_none_or(|at| at < bar), "{rows} rows:\n{text}");
            told.extend(at.map(|_| rows));
        }
        // From where its three lines fit, under the box and, on a list of
        // tracks, the column headers.
        let head = match section {
            Music => 0,
            Tracks => tracklist::header_rows_of(None, tracklist::Chrome::Full),
            _ => grid::header_rows_with(grid::Chrome::Full),
        };
        let first = layout::NOW_PLAYING_HEIGHT + head + 3;
        assert_eq!(told.first(), Some(&first), "{section:?}");
    }
}

#[test]
fn tracks_that_claim_more_than_a_length_holds_are_counted_up_to_it_in_a_banner() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![owned_playlist("u1", "Road", false)];
    with_open_playlist(&mut app, "u1");
    let request = open_request(&app);
    let endless = |title: &str| crate::domain::Track {
        id: crate::domain::TrackId(format!("local:/music/{title}.flac")),
        ..crate::domain::Track::sample(title, "Band", Duration::MAX)
    };
    let tracks = vec![endless("A"), endless("B"), endless("C")];
    app.update(Action::CollectionLoaded { request, tracks });
    assert_eq!(app.playlists[0].duration, Some(Duration::MAX));
    let screen = drawn(&mut app);
    assert!(screen.contains("3 tracks  ("), "{screen}");

    // Counted again as one is taken out of the list on screen.
    app.update(Action::FileDeleted {
        id: app.tracks[0].id.clone(),
        title: "A".into(),
    });
    let screen = drawn(&mut app);
    assert!(screen.contains("2 tracks  ("), "{screen}");
}

#[test]
fn an_opened_playlist_gives_the_list_its_length_and_a_reload_keeps_it() {
    // No service lists a playlist's length the same way, so it is added up
    // from the tracks once they are here -- and the list's TIME column has
    // it from then on, rather than only the banner of the open playlist.
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Playlists);
    // Two tracks each, which is what opening one brings below.
    let two = |uuid: &str, title: &str| {
        let mut p = owned_playlist(uuid, title, false);
        p.track_count = 2;
        p
    };
    app.playlists = vec![two("u1", "Road"), two("u2", "Focus")];
    assert_eq!(app.playlists[0].duration, None);

    with_open_playlist(&mut app, "u1");
    let request = open_request(&app);
    let tracks = vec![
        crate::domain::Track::sample("A", "Band", secs(200)),
        crate::domain::Track::sample("B", "Band", secs(100)),
    ];
    app.update(Action::CollectionLoaded { request, tracks });
    assert_eq!(app.playlists[0].duration, Some(secs(300)));
    assert_eq!(app.playlists[1].duration, None, "only the one opened");

    // The list comes again -- after a favourite, say -- without lengths:
    // what was added up stays.
    app.update(Action::PlaylistsLoaded(vec![
        two("u1", "Road"),
        two("u2", "Focus"),
    ]));
    assert_eq!(app.playlists[0].duration, Some(secs(300)));

    // And the list draws it, on that row alone.
    app.open = None;
    app.state.cards = crate::state::CardLayout::List;
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(terminal.backend().buffer());
    let row = |title: &str| {
        text.lines()
            .find(|l| l.contains(title))
            .unwrap_or_else(|| panic!("{text}"))
            .to_owned()
    };
    assert!(row("Road").contains("5:00"), "{text}");
    assert!(!row("Focus").contains(':'), "{text}");
}

#[test]
fn a_playlist_length_is_only_kept_while_it_still_adds_up() {
    let secs = std::time::Duration::from_secs;
    let tracks = |n: u64| -> Vec<crate::domain::Track> {
        (0..n)
            .map(|i| crate::domain::Track::sample(&format!("T{i}"), "Band", secs(60)))
            .collect()
    };
    let open = |app: &mut App, uuid: &str, got: Vec<crate::domain::Track>| {
        with_open_playlist(app, uuid);
        app.open.as_mut().unwrap().request = app.next_request();
        let request = open_request(app);
        app.update(Action::CollectionLoaded {
            request,
            tracks: got,
        });
    };
    let mut app = signed_in(sidebar::Section::Playlists);
    let mut road = owned_playlist("u1", "Road", true);
    road.track_count = 3;
    app.playlists = vec![road];

    // Some services send only a first page of a long playlist: what came
    // is not the length of the whole.
    open(&mut app, "u1", tracks(2));
    assert_eq!(
        app.playlists[0].duration, None,
        "a first page is not the whole"
    );
    open(&mut app, "u1", tracks(3));
    assert_eq!(app.playlists[0].duration, Some(secs(180)));

    // Tracks that carry no length add up to nothing, which says nothing.
    let silent = vec![crate::domain::Track::sample("S", "Band", secs(0)); 3];
    open(&mut app, "u1", silent);
    assert_eq!(
        app.playlists[0].duration,
        Some(secs(180)),
        "a known length stays"
    );

    // A track added here changes the count, and the length with it.
    app.update(Action::PlaylistEdited {
        message: "added".into(),
        uuid: "u1".into(),
        deleted: false,
        count_delta: 1,
    });
    assert_eq!(
        app.playlists[0].duration, None,
        "no longer the length of it"
    );

    // Nor is a length carried over a reload that counts other tracks.
    open(&mut app, "u1", tracks(4));
    assert_eq!(app.playlists[0].duration, Some(secs(240)));
    let mut grown = owned_playlist("u1", "Road", true);
    grown.track_count = 30;
    app.update(Action::PlaylistsLoaded(vec![grown]));
    assert_eq!(app.playlists[0].duration, None, "edited elsewhere");
}

#[test]
fn a_selected_cards_shade_stays_out_of_the_sidebar() {
    // The shade is a column wider than the card, so the leftmost card's
    // ran over the rule and into the nav beside it.
    let palette = theme::Palette::detect();
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = (0..3)
        .map(|i| crate::library::Playlist {
            uuid: format!("u{i}"),
            title: format!("Playlist {i}"),
            track_count: 10,
            duration: None,
            creator: "TIDAL".into(),
            owner: None,
            cover: None,
            cover_origin: music::CoverOrigin::Unknown,
            owned: false,
            takes_tracks: false,
            smart: false,
            public: Some(true),
            modified: None,
        })
        .collect();

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let buf = terminal.backend().buffer().clone();

    let regions = layout::split(ratatui::layout::Rect::new(0, 0, 100, 30));
    let card = geometry::find(&buf, "Playlist 0").expect("the selected card");

    // Nothing shaded at or before the rule, on the card's own rows.
    for x in 0..=regions.divider.x {
        assert_ne!(
            buf[(x, card.row)].bg,
            palette.selection,
            "column {x} is shaded, at or before the rule at {}\n{}",
            regions.divider.x,
            geometry::text(&buf)
        );
    }
}

#[test]
fn a_selected_cards_shade_has_a_column_before_the_card_with_the_sidebar_away_too() {
    let palette = theme::Palette::detect();
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![owned_playlist("u0", "Playlist 0", false)];
    // The column after the first one shaded on the card's row, and the
    // card's own first.
    let shade_and_card = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let card = geometry::find(&buf, "Playlist 0").expect("the selected card");
        let shaded = (0..buf.area.width).find(|x| buf[(*x, card.row)].bg == palette.selection);
        (shaded.map(|x| x + 1), card.start)
    };
    let (past_the_shade, card) = shade_and_card(&mut app);
    assert_eq!(past_the_shade, Some(card), "beside the sidebar");
    key(&mut app, KeyCode::Char('B'));
    let (past_the_shade, card) = shade_and_card(&mut app);
    assert_eq!(past_the_shade, Some(card), "the pane keeps a column for it");
}

#[test]
fn a_terminal_too_narrow_for_a_rule_gives_it_up() {
    // The nav and the content matter more than the line between them.
    let r = layout::split(ratatui::layout::Rect::new(0, 0, 20, 10));
    assert_eq!(r.divider.width, 0);
    assert_eq!(r.main.x, r.sidebar.right(), "the panes abut again");
}

#[test]
fn each_grid_keeps_its_own_place() {
    // Moving around Albums must not disturb where the user was in
    // Playlists — they are separate views, not one list.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = (0..30)
        .map(|i| crate::library::Playlist::sample(&format!("P{i}"), i))
        .collect();
    app.albums = (0..30)
        .map(|i| crate::library::Album {
            id: (i as u64).to_string(),
            title: format!("A{i}"),
            artist: "x".into(),
            artists: Vec::new(),
            year: None,
            cover: None,
            track_count: 10,
            explicit: false,
            released: None,
            added: None,
        })
        .collect();

    app.update(Action::TrackNext);
    let playlist_row = app.playlist_grid.selected;
    assert!(playlist_row > 0, "the playlist grid moved");

    while app.sidebar.section() != sidebar::Section::Albums {
        app.sidebar.next();
    }
    app.update(Action::TrackNext);
    assert!(app.album_grid.selected > 0, "the album grid moved");
    assert_eq!(
        app.playlist_grid.selected, playlist_row,
        "the playlist grid must not have moved with it"
    );
}

#[test]
fn a_grid_moves_by_rows_down_and_by_cards_sideways() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = (0..40)
        .map(|i| crate::library::Playlist::sample(&format!("P{i}"), i))
        .collect();

    let (cols, _) = app.grid_geometry();
    assert!(cols > 1, "120 columns must fit several cards");

    app.update(Action::TrackNext);
    assert_eq!(app.playlist_grid.selected, cols, "j moves a whole row");

    app.update(Action::CarouselNext);
    assert_eq!(app.playlist_grid.selected, cols + 1, "l moves one card");

    app.update(Action::CarouselPrevious);
    assert_eq!(app.playlist_grid.selected, cols);
}

#[test]
fn a_filtered_grid_opens_the_card_that_is_highlighted() {
    // The selection indexes the filtered list. Using it against the full
    // list would open a different playlist than the one shown selected.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![
        crate::library::Playlist::sample("Alpha", 1),
        crate::library::Playlist::sample("Beta", 2),
        crate::library::Playlist::sample("Gamma", 3),
    ];
    for (i, p) in app.playlists.iter_mut().enumerate() {
        p.uuid = format!("uuid-{i}");
    }

    // Filter to the one playlist whose title contains "amm": Gamma, at
    // index 2 of the full list but index 0 of the filtered one.
    app.set_filter("amm".into());
    assert_eq!(app.playlist_grid.selected, 0);

    match app.selected_collection() {
        Some(Collection::Playlist(uuid)) => {
            assert_eq!(uuid, "uuid-2", "must open Gamma, not the first playlist");
        }
        other => panic!("expected a playlist, got {other:?}"),
    }
}

/// How many albums `work` makes a card of.
fn album_cards_made(work: impl FnOnce()) -> usize {
    let before = carousel::ALBUM_CARDS.get();
    work();
    carousel::ALBUM_CARDS.get() - before
}

#[test]
fn a_grid_of_thousands_makes_only_the_cards_it_draws() {
    // It is drawn ten times a second at rest and thirty while a track
    // plays: a card made of each album every time was that much work for a
    // large library merely left on screen.
    let mut app = with_albums(5_000);
    let mut text = String::new();
    let made = album_cards_made(|| text = drawn(&mut app));
    assert!(text.contains("Album 0"), "{text}");
    assert!(made < 100, "{made} cards made for one frame");
}

#[test]
fn a_tick_or_a_key_makes_no_card_but_the_one_under_the_cursor() {
    // Each tick asks what the cursor rests on, whose page is read ahead,
    // and a move asks how many cards there are.
    let mut app = with_albums(5_000);
    app.album_grid.selected = 4_321;
    let made = album_cards_made(|| {
        app.update(Action::Tick);
    });
    assert!(made <= 1, "{made} cards made for one tick");
    let made = album_cards_made(|| press(&mut app, KeyCode::Char('l')));
    assert!(made <= 1, "{made} cards made for one move");
    let lit = app.selected_card().map(|card| card.title);
    assert_eq!(lit.as_deref(), Some("Album 4322"));
}

#[test]
fn the_albums_drawn_as_a_list_make_no_card() {
    let mut app = with_albums(5_000);
    app.state.cards = crate::state::CardLayout::List;
    let mut text = String::new();
    let made = album_cards_made(|| text = drawn(&mut app));
    assert!(text.contains("Album 0"), "{text}");
    assert_eq!(made, 0, "a row is made of each, and no card");
}

#[test]
fn opening_an_album_names_it_from_the_card_that_was_selected() {
    // The header has to say which album this is. Taking the name from
    // the card means it is right immediately, without waiting on the
    // request that fetches the tracks.
    let mut app = with_albums(5);
    app.album_grid.selected = 2;

    let open = app.selected_identity().expect("an album is selected");
    assert_eq!(open.title, "Album 2");
    assert_eq!(open.subtitle, "Artist 2");
    assert_eq!(open.detail, "2026");
    assert_eq!(open.came_from, sidebar::Section::Albums);
}

#[test]
fn an_opened_album_does_not_move_the_sidebar() {
    // It used to jump to Tracks, which highlighted the wrong nav entry
    // and made the album indistinguishable from the favourites view.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);

    assert_eq!(
        app.sidebar.section(),
        sidebar::Section::Albums,
        "the sidebar stays on Albums while an album is open"
    );
    assert!(app.open.is_some());
}

#[test]
fn closing_returns_to_the_grid_it_was_opened_from() {
    let mut app = with_albums(9);
    app.album_grid.selected = 4;
    app.update(Action::ActivateSelection);
    // Pretend the fetch landed.
    app.tracks = vec![crate::domain::Track::sample(
        "t",
        "a",
        std::time::Duration::ZERO,
    )];
    // And that the user moved around inside it.
    app.tracklist.selected = 0;

    app.update(Action::CloseCollection);

    assert!(app.open.is_none());
    assert_eq!(app.sidebar.section(), sidebar::Section::Albums);
    assert_eq!(
        app.album_grid.selected, 4,
        "the grid selection is where it was left"
    );
    assert!(
        app.tracks.is_empty(),
        "the album's tracks are not left behind as favourites"
    );
}

#[test]
fn opening_an_album_gives_it_the_keyboard() {
    // Without this the opened view could not be moved around in: focus
    // stayed on the grid behind it, so j and k drove a list nobody could
    // see any more.
    let mut app = with_albums(3);

    app.update(Action::ActivateSelection);

    assert!(app.open.is_some());
    assert!(
        matches!(key(&mut app, KeyCode::Char('j')), Some(Action::TrackNext)),
        "and j moves through its tracks"
    );
}

#[test]
fn a_track_card_is_not_a_collection() {
    // A track plays; it has no track list to open.
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "New Tracks".into(),
        cards: vec![track_card("Bass Persuades", "", "9")],
        state: carousel::CarouselState::default(),
        stations: false,
    }];

    assert!(app.selected_collection().is_none());
    assert_eq!(
        app.selected_track_id(),
        Some(crate::domain::TrackId::from(9))
    );

    app.update(Action::ActivateSelection);
    assert!(app.open.is_none(), "a track does not open a view");
}

#[test]
fn a_card_with_no_identifier_does_nothing() {
    // Mixes and some modules come back without an id; enter on one must
    // not open an empty view.
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "My Mixes".into(),
        cards: vec![carousel::Card {
            title: "My Mix 1".into(),
            ..Default::default()
        }],
        state: carousel::CarouselState::default(),
        stations: false,
    }];

    assert!(app.selected_collection().is_none());
    app.update(Action::ActivateSelection);
    assert!(app.open.is_none());
}

#[test]
fn j_and_k_move_through_an_opened_album_not_the_grid_behind_it() {
    // The bug this is here for: the sidebar deliberately stays on Albums
    // while an album is open, and `on_grid` read only the sidebar — so
    // j moved the grid's selection, which was no longer on screen, and
    // the track list never budged.
    let mut app = with_albums(9);
    app.album_grid.selected = 3;
    app.update(Action::ActivateSelection);

    // Stand in for the fetch that fills the view.
    app.tracks = (0..6)
        .map(|i| {
            crate::domain::Track::sample(
                &format!("Track {i}"),
                "An Artist",
                std::time::Duration::from_secs(100),
            )
        })
        .collect();

    assert!(!app.on_grid(), "an opened album is a list, not a grid");

    app.update(Action::TrackNext);
    assert_eq!(app.tracklist.selected, 1, "j moves down the album's tracks");
    app.update(Action::TrackNext);
    assert_eq!(app.tracklist.selected, 2);
    app.update(Action::TrackPrevious);
    assert_eq!(app.tracklist.selected, 1);

    assert_eq!(
        app.album_grid.selected, 3,
        "and the grid behind it has not moved"
    );
}

#[test]
fn favourites_landing_late_do_not_replace_an_open_album() {
    // Both fetches used to report through one action, so the startup
    // favourites request finishing after an album was opened would
    // silently swap the album's tracks for the user's whole library.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);

    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: some_tracks(&["Album track"]),
    });
    assert_eq!(app.tracks.len(), 1);

    // The startup fetch lands now.
    app.update(Action::TracksLoaded {
        tracks: some_tracks(&["Fav 1", "Fav 2", "Fav 3"]),
        favourites: Some(Vec::new()),
        asked: 0,
    });

    assert_eq!(
        app.tracks.len(),
        1,
        "the album's tracks are still what is shown"
    );
    assert_eq!(app.tracks[0].title, "Album track");
}

#[test]
fn a_reply_for_an_album_that_was_left_is_dropped() {
    // Open one album, leave it before the response arrives: the tracks
    // must not appear under whatever is on screen now.
    let mut app = with_albums(5);
    app.update(Action::ActivateSelection);
    let first = open_request(&app);
    app.update(Action::CloseCollection);

    app.update(Action::CollectionLoaded {
        request: first,
        tracks: some_tracks(&["Late", "Reply"]),
    });

    assert!(
        app.tracks.is_empty(),
        "a reply for a closed view is dropped"
    );
}

#[test]
fn a_view_left_while_loading_is_asked_for_again_on_the_way_back() {
    // Its reply was dropped as a late one for a view that had been left,
    // so coming back to it found an empty list and nothing on its way.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    let first = open_request(&app);
    assert!(app.awaiting, "nothing has arrived");
    app.update(Action::GoBack);
    assert!(app.open.is_none());
    app.update(Action::GoForward);
    let open = app.open.as_ref().expect("the album is back");
    assert!(app.awaiting, "and still waiting");
    assert!(
        open.request > first,
        "stamped afresh, so the loop fetches it again"
    );
    assert!(open.target.is_some(), "with something to fetch");
}

#[test]
fn a_reply_for_the_previous_album_does_not_fill_the_current_one() {
    let mut app = with_albums(5);
    app.update(Action::ActivateSelection);
    let first = open_request(&app);

    // Straight on to another album.
    app.update(Action::CloseCollection);
    app.album_grid.selected = 2;
    app.update(Action::ActivateSelection);
    let second = open_request(&app);
    assert_ne!(first, second);

    // The first album's reply arrives now.
    app.update(Action::CollectionLoaded {
        request: first,
        tracks: some_tracks(&["Wrong album"]),
    });
    assert!(app.tracks.is_empty(), "the stale reply is dropped");

    // And the right one still fills it.
    app.update(Action::CollectionLoaded {
        request: second,
        tracks: some_tracks(&["Right album"]),
    });
    assert_eq!(app.tracks[0].title, "Right album");
}

#[test]
fn favourites_still_fill_the_tracks_view_when_nothing_is_open() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::TracksLoaded {
        tracks: some_tracks(&["Fav 1", "Fav 2"]),
        favourites: Some(Vec::new()),
        asked: 0,
    });
    assert_eq!(app.tracks.len(), 2);
}

#[test]
fn every_way_of_opening_a_view_leaves_the_same_state_behind() {
    // The four of these were written out by hand and had drifted: one
    // pushed no level at all, so the view it opened could not be left;
    // one kept the artist page it covered; one reset the track list by
    // its selection alone. Whatever opens a view, the state behind it
    // has to be the same, or the keys act on the view underneath.
    let opens = [
        ("Enter on a card", with_albums(3), KeyCode::Enter),
        ("o on a row", home_with_a_carousel_row(), KeyCode::Char('o')),
    ];

    for (what, mut app, code) in opens {
        // State the view being left had, which must not survive it.
        app.artist.scroll = 4;
        app.artist.bio_open = true;
        app.tracklist.offset = 9;
        app.tracklist.filter = "leftover".into();
        app.tracks = some_tracks(&["Left behind"]);

        let before = app.back.len();
        press(&mut app, code);
        assert!(app.open.is_some(), "{what}: nothing opened");

        assert_eq!(
            app.back.len(),
            before + 1,
            "{what}: one level on the history, for the one step back"
        );
        // Whichever cleared it, the level on its way out or `open_view`,
        // nothing of the view left is still there.
        assert_eq!(app.artist.scroll, 0, "{what}: the artist scroll survived");
        assert!(!app.artist.bio_open, "{what}: an open bio survived");
        assert_eq!(
            app.tracklist.offset, 0,
            "{what}: the list's scroll survived"
        );
        assert_eq!(
            app.tracklist.filter, "",
            "{what}: the list's filter survived"
        );
        assert!(
            app.tracks.is_empty(),
            "{what}: the section's tracks survived"
        );

        // And it can be left again, which is what the history is for.
        assert!(app.go_back(), "{what}: back found nothing to return to");
        assert!(app.open.is_none(), "{what}: back did not close it");
        assert_eq!(app.tracks.len(), 1, "{what}: the section lost its tracks");
    }
}

#[test]
fn a_row_that_fits_offers_nothing_but_still_opens() {
    // A row of one card: nothing is behind it, so the hint stays off.
    // The key still opens it as a grid of what is held, which is the
    // same cards drawn larger -- harmless, and cheaper than a key that
    // works on some rows and not others.
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows.push(home::Row {
        more: None,
        heading: "A short row".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![carousel::Card::new("The only card", "artist")],
        state: carousel::CarouselState::default(),
        stations: false,
    });

    let buf = geometry::draw(120, 30, |f, _area, _p| draw(f, &mut app));
    let text = geometry::text(&buf);
    assert!(
        !text.contains("See all"),
        "nothing is behind it, so nothing offers to show it:\n{text}"
    );
    assert!(
        matches!(key(&mut app, KeyCode::Char('o')), Some(Action::SeeAll)),
        "and o still opens it"
    );
    app.update(Action::SeeAll);
    assert_eq!(app.open_cards.len(), 1, "as a grid of what is held");
}

#[test]
fn opening_something_new_drops_what_was_ahead() {
    // A browser does the same: following a link after going back means
    // the forward arrow has nowhere to go.
    let mut app = with_albums(3);
    app.update(Action::SidebarNext);
    app.update(Action::GoBack);
    assert!(!app.forward.is_empty(), "there is something ahead");

    app.update(Action::ActivateSelection);
    assert!(
        app.forward.is_empty(),
        "opening something is a new branch, so what was ahead is gone"
    );
}

#[test]
fn o_opens_a_carousel_row_too() {
    // Every module on the page carries a paging path, not just the
    // track grids: New Albums shows ten of a hundred and sixty-six.
    let mut app = home_with_a_carousel_row();
    assert!(matches!(
        key(&mut app, KeyCode::Char('o')),
        Some(Action::SeeAll)
    ));
    app.update(Action::SeeAll);
    assert_eq!(
        app.open.as_ref().expect("opened").title,
        "New Albums",
        "under its own heading"
    );
}

#[test]
fn a_row_of_covers_opens_as_a_grid_not_a_track_list() {
    // A cover has no track to show in a list, so the row keeps its
    // cards and gets the grid the collection views use.
    let mut app = home_with_a_carousel_row();
    app.update(Action::SeeAll);

    assert_eq!(app.open_cards.len(), 3, "the cards are held");
    assert!(app.on_grid(), "and the movement keys drive a grid");
    assert_eq!(
        app.grid_items(app.sidebar.section()).len(),
        3,
        "which reads the opened row rather than the section behind it"
    );
}

#[test]
fn closing_a_row_takes_its_cards_with_it() {
    // Left behind, they would show under whatever view was drawn next.
    let mut app = home_with_a_carousel_row();
    app.update(Action::SeeAll);
    assert!(!app.open_cards.is_empty());

    app.update(Action::CloseCollection);
    assert!(app.open.is_none());
    assert!(app.open_cards.is_empty(), "and its cards are gone");
}

#[test]
fn a_liked_track_on_the_home_page_carries_the_heart() {
    let _plain = crate::shell::icons::Fixed::at(false);
    let mut app = home_with_a_track_row();
    app.favourites
        .tracks
        .read([crate::domain::TrackId::from("2")], 0);

    let text = drawn(&mut app);
    let heart = crate::shell::icons::favourite();
    assert!(
        text.contains(&format!("Track 2 {heart}")),
        "the liked track has its heart:\n{text}"
    );
    assert!(
        !text.contains(&format!("Track 1 {heart}")),
        "the one beside it has none:\n{text}"
    );
}

#[test]
fn the_rows_tracks_arrive_under_its_heading() {
    let mut app = home_with_a_track_row();
    app.update(Action::SeeAll);
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: some_tracks(&["One", "Two", "Three"]),
    });
    assert_eq!(app.tracks.len(), 3, "the row's tracks are shown");
}

#[test]
fn a_reply_for_a_row_the_user_has_left_is_dropped() {
    // Same race as an album: the reply names what it was for.
    let mut app = home_with_a_track_row();
    app.update(Action::SeeAll);
    let other_row = RequestId(open_request(&app).0 + 1);
    app.update(Action::CollectionLoaded {
        request: other_row,
        tracks: some_tracks(&["One", "Two"]),
    });
    assert!(app.tracks.is_empty(), "not shown under the wrong heading");
}

#[test]
fn a_key_that_would_open_what_is_showing_does_nothing() {
    // Seven presses of `c` on a one-track single stacked the same album
    // seven times, and it took eight steps back to leave it.
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = crate::domain::Track {
        id: crate::domain::TrackId::from(1),
        album: "Single".into(),
        album_id: Some("7".into()),
        ..crate::domain::Track::sample("Song", "Someone", std::time::Duration::from_secs(1))
    };
    app.tracks = vec![track.clone()];
    let open = key(&mut app, KeyCode::Char('c')).expect("opens the album");
    app.update(open);
    // Still loading: a repeat of the key must not open it again. Held
    // down, it opened the album once per repeat, each a level and a
    // request of its own.
    let depth = app.back.len();
    let request = open_request(&app);
    assert!(
        key(&mut app, KeyCode::Char('c')).is_none(),
        "already on its way"
    );
    assert_eq!(app.back.len(), depth, "nothing stacked while it loads");
    assert_eq!(open_request(&app), request, "and nothing asked for again");
    app.update(Action::CollectionLoaded {
        request,
        tracks: vec![track],
    });
    assert_eq!(app.showing(), Showing::Tracks);

    assert!(
        key(&mut app, KeyCode::Char('c')).is_none(),
        "already looking at it"
    );
    assert_eq!(app.back.len(), depth, "and nothing was stacked");
}

#[test]
fn a_reaches_the_favourite_toggle() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two"]);
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('A')),
            Some(Action::ToggleFavourite)
        ),
        "A toggles the favourite"
    );
}

#[test]
fn v_makes_your_playlist_private_or_public_and_the_list_says_which() {
    let mut app = signed_in(sidebar::Section::Playlists);
    let private = |uuid: &str, title: &str, owned: bool| {
        let mut p = owned_playlist(uuid, title, owned);
        p.public = Some(false);
        p
    };
    let mut on_disk = owned_playlist("disk", "On disk", true);
    on_disk.public = None;
    // A service that names no maker: no separator hanging before it.
    let mut nameless = private("nameless", "Nameless", true);
    nameless.creator.clear();
    app.playlists = vec![
        owned_playlist("mine", "Mine", true),
        private("hidden", "Hidden", true),
        nameless,
        // Someone else's, followed by a link: private is theirs to know.
        private("shared", "Shared", false),
        on_disk,
    ];
    app.state.cards = crate::state::CardLayout::List;
    let text = drawn(&mut app);
    let row = |name: &str| {
        text.lines()
            .find(|l| l.contains(name))
            .unwrap_or_else(|| panic!("{text}"))
            .to_owned()
    };
    assert!(row("Hidden").contains("Coco · private"), "{text}");
    assert!(!row("Nameless").contains("· private"), "{text}");
    assert!(row("Nameless").contains("private"), "{text}");
    for public in ["Mine", "Shared", "On disk"] {
        assert!(!row(public).contains("private"), "{text}");
    }

    // Only on yours, and without a question: it is undone the same way.
    app.playlists
        .push(owned_playlist("theirs", "Theirs", false));
    with_open_playlist(&mut app, "theirs");
    assert!(key(&mut app, KeyCode::Char('V')).is_none());
    assert_eq!(app.status.as_deref(), Some("not one of your playlists"));
    with_open_playlist(&mut app, "disk");
    assert!(key(&mut app, KeyCode::Char('V')).is_none());
    assert_eq!(
        app.status.as_deref(),
        Some("a playlist on disk is neither public nor private")
    );
    with_open_playlist(&mut app, "mine");
    let Some(Action::Edit(edit)) = key(&mut app, KeyCode::Char('V')) else {
        panic!("V asks for no edit");
    };
    assert!(
        matches!(&edit, playlistedit::Edit::Visibility { uuid, public: false } if uuid == "mine"),
        "{edit:?}"
    );
    app.update(Action::Edit(edit));
    assert_eq!(app.status.as_deref(), Some("making the playlist private…"));

    // The service took it: the open playlist's banner says so under its
    // name, without reopening it.
    app.update(Action::PlaylistsLoaded(vec![private("mine", "Mine", true)]));
    app.update(Action::PlaylistEdited {
        message: "done".into(),
        uuid: "mine".into(),
        deleted: false,
        count_delta: 0,
    });
    let text = drawn(&mut app);
    let byline = text.lines().nth(1).unwrap_or_default();
    assert!(byline.contains("Coco · private"), "{text}");
}
