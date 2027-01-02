//! O and I order Albums, Profiles and Playlists by what Sonora orders them
//! by, and each opens in the sort it was left in.

use super::*;
use crate::library::{Album, Artist, Playlist};

const TITLES: [&str; 4] = ["Delta", "Bravo", "Alpha", "Charlie"];

/// Albums on a library that lists them all, where the service says all it
/// can of them, and Alpha and Charlie are favourites.
fn albums() -> App {
    let mut app = on(sidebar::Section::Albums, true);
    let (artists, years) = (
        ["Xeno", "Zulu", "yak", "Wren"],
        ["2001", "1999", "2001", "2010"],
    );
    let day = |month, day| {
        let day = music::ReleaseDate::from_parts(2001, month, day);
        Some(day.expect("a day"))
    };
    let released = [day(9, 1), None, day(2, 3), None];
    let added = ["2026-04-01", "2026-01-01", "2026-03-01", "2026-02-01"];
    let tracks = [3, 12, 7, 9];
    let album = |i: usize| Album {
        id: format!("{}", i + 1),
        title: TITLES[i].into(),
        artist: artists[i].into(),
        artists: Vec::new(),
        year: Some(years[i].into()),
        cover: None,
        track_count: tracks[i],
        explicit: false,
        released: released[i],
        added: Some(added[i].into()),
    };
    app.update(Action::AlbumsLoaded((0..4).map(album).collect()));
    like(&mut app);
    app
}

fn artists(whole: bool) -> App {
    let mut app = on(sidebar::Section::Profiles, whole);
    let artist = |i: usize| Artist {
        id: format!("{}", i + 1),
        name: TITLES[i].into(),
        picture: None,
        added: Some(format!("2026-0{}-01", [4, 1, 3, 2][i])),
    };
    app.update(Action::ArtistsLoaded((0..4).map(artist).collect()));
    like(&mut app);
    app
}

/// Three playlists and two folders, of which the second has Charlie in it.
fn playlists() -> App {
    let mut app = on(sidebar::Section::Playlists, true);
    let owners = ["Me", "You", "her", "Me"];
    let playlist = |i: usize| Playlist {
        uuid: format!("{}", i + 1),
        creator: owners[i].into(),
        modified: Some(format!("2026-0{}-01", [4, 1, 3, 2][i])),
        ..Playlist::sample(TITLES[i], [3, 12, 7, 9][i])
    };
    app.update(Action::PlaylistsLoaded((0..4).map(playlist).collect()));
    let folder = |id: &str, name: &str, entries| {
        crate::library::Filed::Folder(crate::library::Folder {
            id: id.into(),
            name: name.into(),
            entries,
        })
    };
    let charlie = vec![crate::library::Filed::Playlist("4".into())];
    app.outline = vec![
        folder("f1", "Zoo", Vec::new()),
        folder("f2", "Moods", charlie),
    ];
    app
}

fn on(section: sidebar::Section, whole: bool) -> App {
    let shelf = crate::catalogue::Shelf {
        all_tracks: whole.then(Vec::new),
        ..Default::default()
    };
    let mut app = signed_in(section);
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    app
}

/// Alpha and Charlie favourites, Alpha since longer.
fn like(app: &mut App) {
    let day = |day: &str| Some(day.to_owned());
    let ids = vec![
        ("3".to_owned(), day("2026-05-01")),
        ("4".to_owned(), day("2026-06-01")),
    ];
    app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
        albums: Some(ids.clone()),
        artists: Some(ids),
        asked: crate::catalogue::Session::last_asked() + 1,
        ..Default::default()
    }));
}

/// The initials of the cards in the order they are drawn, and what the
/// heading says of it.
fn order(app: &mut App) -> (String, String) {
    app.status = None;
    let screen = drawn_sized(app, 200, 60);
    let names = TITLES.iter().chain(&["Zoo", "Moods"]);
    let mut at: Vec<_> = names
        .filter_map(|t| Some((screen.find(t)?, &t[..1])))
        .collect();
    at.sort();
    let sidebar = app.sidebar.section().label();
    let heading = screen.lines().find_map(|line| {
        let said = line.split('│').nth(1)?.trim();
        said.starts_with(sidebar)
            .then(|| said[sidebar.len()..].trim().to_owned())
    });
    let drawn = at.into_iter().map(|(_, initial)| initial).collect();
    (drawn, heading.expect("the heading"))
}

/// What each press of O leaves the section in, back to its own order.
fn walked(app: &mut App) -> Vec<(String, String)> {
    let mut walked = Vec::new();
    loop {
        press(app, KeyCode::Char('O'));
        let (drawn, said) = order(app);
        if said.is_empty() {
            assert_eq!(drawn, own(app), "its own order again");
            return walked;
        }
        walked.push((drawn, said));
    }
}

fn own(app: &App) -> &'static str {
    match app.sidebar.section() {
        sidebar::Section::Playlists => "ZMDBA",
        _ => "DBAC",
    }
}

fn expected(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |(drawn, said): &(&str, &str)| ((*drawn).to_owned(), (*said).to_owned());
    rows.iter().map(owned).collect()
}

#[test]
fn o_orders_albums_by_each_thing_sonora_does_and_then_as_the_service_lists_them() {
    let mut app = albums();
    for cards in [
        crate::state::CardLayout::Grid,
        crate::state::CardLayout::List,
    ] {
        app.state.cards = cards;
        assert_eq!(order(&mut app), ("DBAC".into(), String::new()));
        let mut walked = walked(&mut app);
        let (_, random) = walked.pop().expect("the last");
        assert_eq!(random, "· at random");
        let all = [
            ("ABCD", "· by name ▲"),
            ("CDAB", "· by artist ▲"),
            // Two of one year by the day.
            ("BADC", "· by year ▲"),
            ("DACB", "· by date added ▼"),
            // The others keep the order they had.
            ("CADB", "· by date liked ▼"),
            ("DACB", "· by number of tracks ▲"),
        ];
        assert_eq!(walked, expected(&all));
    }
}

#[test]
fn o_orders_profiles_and_by_the_day_liked_only_where_the_library_lists_everyone() {
    let mut app = artists(true);
    let mut all = walked(&mut app);
    assert_eq!(all.pop().expect("the last").1, "· at random");
    let (by_name, by_day) = (("ABCD", "· by name ▲"), ("DACB", "· by date added ▼"));
    let liked = ("CADB", "· by date liked ▼");
    assert_eq!(all, expected(&[by_name, by_day, liked]));

    let mut listed_as_liked = walked(&mut artists(false));
    listed_as_liked.pop();
    assert_eq!(listed_as_liked, expected(&[by_name, by_day]));
}

#[test]
fn o_orders_playlists_under_their_folders_which_only_the_name_orders() {
    let mut app = playlists();
    let all = [
        ("MZABD", "· by name ▲"),
        ("ZMADB", "· by owner ▲"),
        ("ZMBAD", "· by last change ▲"),
        ("ZMDAB", "· by number of tracks ▲"),
    ];
    assert_eq!(walked(&mut app), expected(&all));
    press(&mut app, KeyCode::Char('I'));
    let z_to_a = ("ZMDBA".to_owned(), "· by name ▼".to_owned());
    assert_eq!(order(&mut app), z_to_a);
}

#[test]
fn i_turns_a_section_s_sort_round_and_deals_a_random_one_again() {
    let mut app = albums();
    // From the service's order, the name from Z to A.
    press(&mut app, KeyCode::Char('I'));
    assert_eq!(order(&mut app), ("DCBA".into(), "· by name ▼".into()));
    // It stays turned round as O walks on.
    press(&mut app, KeyCode::Char('O'));
    assert_eq!(order(&mut app), ("BADC".into(), "· by artist ▼".into()));
    press(&mut app, KeyCode::Char('I'));
    assert_eq!(order(&mut app), ("CDAB".into(), "· by artist ▲".into()));

    while !order(&mut app).1.contains("random") {
        press(&mut app, KeyCode::Char('O'));
    }
    let dealt = order(&mut app);
    assert_eq!(order(&mut app), dealt, "it holds still");
    let again = (0..64).any(|_| {
        press(&mut app, KeyCode::Char('I'));
        order(&mut app) != dealt
    });
    assert!(again, "never dealt another way");
    assert_eq!(order(&mut app).1, dealt.1);
}

#[test]
fn what_is_pinned_stays_first_in_the_order_it_was_pinned() {
    let mut app = albums();
    let pins = ["3", "2"].map(|id| Favourable::Album(id.into()));
    app.pins.take(PinsRead {
        pins: pins.to_vec(),
        asked: crate::catalogue::Session::last_asked() + 1,
    });
    assert_eq!(order(&mut app).0, "ABDC");
    press(&mut app, KeyCode::Char('I'));
    assert_eq!(order(&mut app).0, "ABDC");
    press(&mut app, KeyCode::Char('I'));
    assert_eq!(order(&mut app).0, "ABCD");
}

#[test]
fn a_section_opens_in_the_sort_it_was_left_in_and_each_has_its_own() {
    let mut app = albums();
    press(&mut app, KeyCode::Char('O'));
    let kept = serde_json::to_string(&app.state).expect("written");
    assert!(
        kept.contains(r#""cards_sorting":{"albums":{"column":"name","order":"ascending"}}"#),
        "{kept}"
    );
    let mut again = albums();
    again.state = serde_json::from_str(&kept).expect("read");
    assert_eq!(order(&mut again), ("ABCD".into(), "· by name ▲".into()));
    let mut another = artists(true);
    another.state = again.state;
    assert_eq!(order(&mut another), ("DBAC".into(), String::new()));
}

#[test]
fn a_sort_by_what_the_service_does_not_say_leaves_the_section_as_it_is_and_is_kept() {
    let mut app = albums();
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('O'));
    }
    assert_eq!(order(&mut app).1, "· by date added ▼");
    for album in &mut app.albums {
        (album.added, album.year, album.track_count) = (None, None, 0);
    }
    assert_eq!(order(&mut app), ("DBAC".into(), String::new()));
    // Nor does O stop on any of the three.
    let said: Vec<_> = walked(&mut app).into_iter().map(|(_, said)| said).collect();
    let offered = [
        "· by name ▲",
        "· by artist ▲",
        "· by date liked ▼",
        "· at random",
    ];
    assert_eq!(said, offered);

    // With nothing listed yet there is nothing to order, and the sort kept
    // is not forgotten.
    press(&mut app, KeyCode::Char('O'));
    let kept = app.state.clone();
    app.albums.clear();
    for key in ['O', 'I'] {
        press(&mut app, KeyCode::Char(key));
        assert_eq!(app.state, kept);
    }
}

/// Press O until the heading says `sort`, and have `card` lit there.
fn sorted_on(app: &mut App, sort: &str, card: &str) {
    while !order(app).1.contains(sort) {
        press(app, KeyCode::Char('O'));
    }
    while lit(app).as_deref() != Some(card) {
        press(app, KeyCode::Char('l'));
    }
}

fn lit(app: &App) -> Option<String> {
    app.selected_card().map(|card| card.title)
}

#[test]
fn the_filter_keeps_a_section_in_the_sort_its_heading_says_and_the_cursor_on_its_card() {
    let filtered = |app: &mut App| {
        for c in "/al".chars() {
            press(app, KeyCode::Char(c));
        }
        press(app, KeyCode::Enter);
    };
    // Alpha is the better match: the two others have the letters apart.
    let mut app = albums();
    filtered(&mut app);
    assert_eq!(order(&mut app).0, "ABC");

    let mut app = albums();
    press(&mut app, KeyCode::Char('I'));
    filtered(&mut app);
    assert_eq!(order(&mut app), ("CBA".into(), "· by name ▼".into()));
    assert_eq!(lit(&app).as_deref(), Some("Charlie"));
    // Alpha pinned comes in above it.
    let from = app.session.clone().expect("a session");
    let read = PinsRead {
        pins: vec![Favourable::Album("3".into())],
        asked: crate::catalogue::Session::last_asked() + 1,
    };
    app.update(Action::PinsLoaded { from, read });
    assert_eq!(order(&mut app).0, "ACB");
    assert_eq!(lit(&app).as_deref(), Some("Charlie"));
}

#[test]
fn the_filter_finds_albums_by_their_year_but_not_by_a_number_beside_a_word() {
    let filtered = |app: &mut App, text: &str| {
        for c in format!("/{text}").chars() {
            press(app, KeyCode::Char(c));
        }
        order(app).0
    };
    for cards in [
        crate::state::CardLayout::Grid,
        crate::state::CardLayout::List,
    ] {
        for (text, kept) in [
            ("2001", "DA"),
            // Part of a year, its digits together: 2001 has them apart.
            ("201", "C"),
            ("99", "B"),
            ("delta 2", ""),
        ] {
            let mut app = albums();
            app.state.cards = cards;
            assert_eq!(filtered(&mut app, text), kept, "{text}");
        }
    }
    // Bravo has 12 tracks, which its card says where an album says its year.
    assert_eq!(filtered(&mut playlists(), "12"), "");
}

#[test]
fn a_track_out_of_a_playlist_leaves_the_cursor_on_it_where_that_moves_it() {
    let mut app = playlists();
    sorted_on(&mut app, "by number of tracks", "Alpha");
    assert_eq!(order(&mut app).0, "ZMDAB");
    app.update(Action::PlaylistEdited {
        message: String::new(),
        uuid: "3".into(),
        deleted: false,
        count_delta: -5,
    });
    assert_eq!(order(&mut app).0, "ZMADB");
    assert_eq!(lit(&app).as_deref(), Some("Alpha"));
}

#[test]
fn a_section_left_by_the_day_liked_opens_on_its_first_card_and_keeps_its_row_over_a_session() {
    let mut app = albums();
    sorted_on(&mut app, "by date liked", "Alpha");
    let kept = app.state.clone();
    // Opened again after a refusal, until the hearts are read there is
    // nothing to sort by.
    let again = app.session.clone().expect("a session");
    app.update(Action::SessionExpired);
    app.update(Action::SessionOpened(again));
    assert_eq!(order(&mut app).0, "DBAC");
    like(&mut app);
    assert_eq!(order(&mut app).0, "CADB");
    assert_eq!(lit(&app).as_deref(), Some("Alpha"));
    // A reading after that moves the cards, and the cursor with its own.
    app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
        albums: Some(vec![("3".to_owned(), Some("2026-05-01".to_owned()))]),
        asked: crate::catalogue::Session::last_asked() + 1,
        ..Default::default()
    }));
    assert_eq!(order(&mut app).0, "ADBC");
    assert_eq!(lit(&app).as_deref(), Some("Alpha"));

    // At the start the albums can come in first.
    let mut app = on(sidebar::Section::Albums, true);
    app.state = kept;
    app.update(Action::AlbumsLoaded(albums().albums));
    assert_eq!(lit(&app).as_deref(), Some("Delta"));
    like(&mut app);
    assert_eq!(lit(&app).as_deref(), Some("Charlie"), "the one liked last");
}

#[test]
fn o_passes_over_the_owner_where_no_playlist_names_one() {
    let mut app = playlists();
    for playlist in &mut app.playlists {
        playlist.creator.clear();
    }
    let said: Vec<_> = walked(&mut app).into_iter().map(|(_, said)| said).collect();
    let offered = [
        "· by name ▲",
        "· by last change ▲",
        "· by number of tracks ▲",
    ];
    assert_eq!(said, offered);
}

#[test]
fn o_and_i_change_no_sort_behind_the_sign_in_screen() {
    let mut app = albums();
    press(&mut app, KeyCode::Char('O'));
    let kept = app.state.clone();
    app.session = None;
    for key in ['O', 'I'] {
        press(&mut app, KeyCode::Char(key));
        assert_eq!(app.state, kept, "{key}");
    }
}
