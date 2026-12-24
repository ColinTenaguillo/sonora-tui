//! `*` keeps a list of tracks to its favourites where Sonora offers
//! "Favorites only": a playlist, an album, and Tracks on a library that
//! lists every song rather than the favourites alone.

use super::*;
use crate::library::PageKind;

const MARK: &str = "favourites only";

/// Alpha, Beta and Gamma, numbered from one.
fn tracks() -> Vec<crate::domain::Track> {
    let mut tracks = some_tracks(&["Alpha", "Beta", "Gamma"]);
    for (i, t) in tracks.iter_mut().enumerate() {
        t.id = crate::domain::TrackId::from(i as u64 + 1);
    }
    tracks
}

fn heart(app: &mut App, id: u64, favourite: bool) {
    let id = crate::domain::TrackId::from(id);
    app.update(Action::FavouriteChanged { id, favourite });
}

/// A playlist open on the three tracks, Beta and Gamma favourites.
fn a_playlist() -> App {
    let mut app = signed_in(sidebar::Section::Playlists);
    with_open_playlist(&mut app, "road");
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: tracks(),
    });
    heart(&mut app, 2, true);
    heart(&mut app, 3, true);
    app
}

/// A page of `kind` open on the three tracks, Beta and Gamma favourites.
fn a_page(kind: PageKind) -> App {
    let mut app = with_artist_open();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            kind,
            top_tracks: tracks(),
            ..an_artist_page()
        }),
    });
    heart(&mut app, 2, true);
    heart(&mut app, 3, true);
    app
}

/// Which of the three tracks the screen lists.
fn listed(screen: &str) -> Vec<&'static str> {
    let titles = ["Alpha", "Beta", "Gamma"].into_iter();
    titles.filter(|t| screen.contains(t)).collect()
}

fn lit(app: &App) -> Option<String> {
    app.selected_track().map(|t| t.title.clone())
}

#[test]
fn star_keeps_a_playlist_to_its_favourites_and_says_so_until_it_is_pressed_again() {
    let mut app = a_playlist();
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"]);
    assert!(!screen.contains(MARK), "{screen}");

    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Beta", "Gamma"], "{screen}");
    assert!(screen.contains(MARK), "{screen}");

    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"]);
    assert!(!screen.contains(MARK), "{screen}");
}

#[test]
fn the_cursor_stays_on_its_track_when_the_favourites_alone_are_kept_or_in_the_list_when_it_goes() {
    let mut app = a_playlist();
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&app).as_deref(), Some("Gamma"));
    press(&mut app, KeyCode::Char('*'));
    assert_eq!(lit(&app).as_deref(), Some("Gamma"), "followed up a row");
    press(&mut app, KeyCode::Char('*'));
    assert_eq!(lit(&app).as_deref(), Some("Gamma"), "and back down");

    // On Alpha, which the filter drops: the cursor is on a row that shows.
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Char('*'));
    assert_eq!(lit(&app).as_deref(), Some("Beta"));
}

#[test]
fn a_track_unfavourited_while_the_favourites_alone_show_leaves_the_list_at_once() {
    let mut app = a_playlist();
    press(&mut app, KeyCode::Char('*'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&app).as_deref(), Some("Gamma"));

    heart(&mut app, 3, false);
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Beta"], "{screen}");
    assert_eq!(
        lit(&app).as_deref(),
        Some("Beta"),
        "the cursor is in the list"
    );

    // And one favourited elsewhere meanwhile comes in.
    heart(&mut app, 1, true);
    assert_eq!(listed(&drawn(&mut app)), ["Alpha", "Beta"]);
}

#[test]
fn star_keeps_an_album_s_tracks_to_its_favourites_but_not_an_artist_s_songs_or_a_station_s() {
    let mut app = a_page(PageKind::Album);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Beta", "Gamma"], "{screen}");
    assert!(screen.contains(MARK), "{screen}");
    assert_eq!(
        lit(&app).as_deref(),
        Some("Gamma"),
        "the cursor went with it"
    );
    // Its last row goes with the favourite it was: the cursor is on one left.
    heart(&mut app, 3, false);
    assert_eq!(lit(&app).as_deref(), Some("Beta"));

    // Sonora offers the filter on no artist's page,
    let mut app = a_page(PageKind::Artist);
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"], "{screen}");
    assert!(!screen.contains(MARK), "{screen}");

    // nor on a station's tracks.
    let mut app = a_playlist();
    let seed = crate::domain::TrackId::from(9);
    app.open.as_mut().expect("open").target = Some(Collection::Radio(seed));
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"], "{screen}");
    assert!(!screen.contains(MARK), "{screen}");
}

#[test]
fn star_keeps_tracks_to_the_favourites_only_where_the_library_lists_every_song() {
    let loaded = |app: &mut App| {
        app.update(Action::TracksLoaded {
            tracks: tracks(),
            favourites: Some(vec![crate::domain::TrackId::from(2)]),
            asked: crate::catalogue::Session::last_asked() + 1,
        });
    };
    // Where Tracks are the favourites, the filter would drop nothing.
    let mut app = signed_in(sidebar::Section::Tracks);
    loaded(&mut app);
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"], "{screen}");
    assert!(!screen.contains(MARK), "{screen}");

    // A library that lists its songs, whichever they are, is a whole one.
    let shelf = crate::catalogue::Shelf {
        all_tracks: Some(Vec::new()),
        ..Default::default()
    };
    let mut app = signed_in(sidebar::Section::Tracks);
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    loaded(&mut app);
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Beta"], "{screen}");
    assert!(screen.contains(MARK), "{screen}");
}

#[test]
fn a_playlist_or_an_album_whose_filter_or_star_keeps_no_track_says_so() {
    for open in [a_playlist, || a_page(PageKind::Album)] {
        let mut app = open();
        for c in "/zzz".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        let screen = drawn(&mut app);
        assert!(screen.contains("No matches"), "{screen}");

        let mut app = open();
        heart(&mut app, 2, false);
        heart(&mut app, 3, false);
        press(&mut app, KeyCode::Char('*'));
        let screen = drawn(&mut app);
        assert!(screen.contains("No favourites here"), "{screen}");
        assert!(screen.contains(MARK), "{screen}");
    }
}

#[test]
fn a_list_opened_anew_shows_every_track_again() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.state.cards = crate::state::CardLayout::List;
    app.playlists = vec![
        owned_playlist("road", "Road", true),
        owned_playlist("focus", "Focus", true),
    ];
    let open = |app: &mut App| {
        app.update(Action::ActivateSelection);
        app.update(Action::CollectionLoaded {
            request: open_request(app),
            tracks: tracks(),
        });
    };
    open(&mut app);
    heart(&mut app, 2, true);
    press(&mut app, KeyCode::Char('*'));
    assert_eq!(listed(&drawn(&mut app)), ["Beta"]);

    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('j'));
    open(&mut app);
    let screen = drawn(&mut app);
    assert!(screen.contains("Focus"), "{screen}");
    assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"], "{screen}");
}

#[test]
fn a_listing_that_names_fewer_favourites_leaves_the_cursor_on_a_row_that_shows() {
    let mut app = signed_in(sidebar::Section::Playlists);
    with_open_playlist(&mut app, "road");
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: tracks(),
    });
    let asked = crate::catalogue::Session::last_asked();
    let read = |app: &mut App, favourites: &[u64], after: u64| {
        let ids = favourites.iter().copied();
        app.update(Action::TracksLoaded {
            tracks: Vec::new(),
            favourites: Some(ids.map(crate::domain::TrackId::from).collect()),
            asked: asked + after,
        });
    };
    read(&mut app, &[2, 3], 1);
    press(&mut app, KeyCode::Char('*'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&app).as_deref(), Some("Gamma"));

    read(&mut app, &[2], 2);
    assert_eq!(listed(&drawn(&mut app)), ["Beta"]);
    assert_eq!(lit(&app).as_deref(), Some("Beta"));
}

/// Tracks named "Track 01" on, numbered from one.
fn numbered(n: u64) -> Vec<crate::domain::Track> {
    let titles: Vec<String> = (1..=n).map(|i| format!("Track {i:02}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut tracks = some_tracks(&titles);
    for (i, t) in tracks.iter_mut().enumerate() {
        t.id = crate::domain::TrackId::from(i as u64 + 1);
    }
    tracks
}

#[test]
fn an_album_scrolled_down_shows_its_favourites_and_its_cursor_when_star_is_pressed() {
    let mut app = with_artist_open();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            kind: PageKind::Album,
            top_tracks: numbered(14),
            ..an_artist_page()
        }),
    });
    heart(&mut app, 2, true);
    heart(&mut app, 13, true);
    drawn(&mut app);
    for _ in 0..12 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(lit(&app).as_deref(), Some("Track 13"));
    assert!(app.artist.tracks.offset > 2, "scrolled down its list");

    // Two rows are left: the window is over them, not past their end.
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Track 02") && screen.contains("Track 13"),
        "{screen}"
    );
    // And all of them again: the cursor's row is one of those drawn.
    press(&mut app, KeyCode::Char('*'));
    assert_eq!(lit(&app).as_deref(), Some("Track 13"));
    let screen = drawn(&mut app);
    assert!(screen.contains("Track 13"), "{screen}");
}

/// How many of the tracks `numbered` names the screen lists.
fn rows_drawn(screen: &str) -> usize {
    let listed = |i: &u64| screen.contains(&format!("Track {i:02}"));
    (1..=60).filter(listed).count()
}

/// An album's page on fourteen tracks, every one a favourite, the cursor
/// taken down `rows` of them.
fn an_album_walked(rows: usize) -> App {
    let mut app = with_artist_open();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            kind: PageKind::Album,
            top_tracks: numbered(14),
            ..an_artist_page()
        }),
    });
    for id in 1..=14 {
        heart(&mut app, id, true);
    }
    drawn(&mut app);
    for _ in 0..rows {
        press(&mut app, KeyCode::Char('j'));
    }
    app
}

#[test]
fn an_album_kept_to_its_favourites_stays_drawn_as_they_go_from_its_end() {
    let mut app = an_album_walked(0);
    press(&mut app, KeyCode::Char('*'));
    for _ in 0..13 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(lit(&app).as_deref(), Some("Track 14"));
    let before = rows_drawn(&drawn(&mut app));
    for id in (9..=14).rev() {
        heart(&mut app, id, false);
    }
    assert_eq!(lit(&app).as_deref(), Some("Track 08"));
    assert_eq!(rows_drawn(&drawn(&mut app)), before, "as many rows");
}

#[test]
fn a_favourite_changed_leaves_the_window_of_an_album_that_shows_every_track() {
    // Down its fourteen tracks and on to the albums under them: the page
    // scrolls its track list away, whose window is as it was left.
    let mut app = an_album_walked(14);
    assert!(lit(&app).is_none(), "on the albums under the tracks");
    let window = app.artist.tracks.offset;
    assert!(window > 0, "its list was scrolled");
    heart(&mut app, 1, false);
    assert_eq!(app.artist.tracks.offset, window);
}

#[test]
fn a_list_kept_to_its_favourites_stays_drawn_as_they_go_from_its_end() {
    let mut app = signed_in(sidebar::Section::Playlists);
    with_open_playlist(&mut app, "road");
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: numbered(20),
    });
    for id in 1..=20 {
        heart(&mut app, id, true);
    }
    press(&mut app, KeyCode::Char('*'));
    drawn(&mut app);
    for _ in 0..19 {
        press(&mut app, KeyCode::Char('j'));
    }
    drawn(&mut app);
    let window = app.tracklist.offset;
    assert!(window > 0, "scrolled to its end");

    // Its last eight go, one after the other, from under the cursor.
    for id in (13..=20).rev() {
        heart(&mut app, id, false);
    }
    assert_eq!(lit(&app).as_deref(), Some("Track 12"));
    let screen = drawn(&mut app);
    assert!(screen.contains("Track 12"), "{screen}");
    assert_eq!(rows_drawn(&screen), 20 - window, "as many rows as before");
}

/// Tracks, sixty of them, left on the fifty-sixth with the window two rows
/// above its foot, then come back to from that track's album, a favourite
/// taken off before they are read again: where the cursor and the window
/// were left, and where they are once they are.
fn left_and_come_back_to(kept_to_favourites: bool) -> [(usize, usize); 2] {
    let asked = crate::catalogue::Session::last_asked();
    let read = |app: &mut App, after: u64| {
        let favourites = (2..=60).map(crate::domain::TrackId::from).collect();
        app.update(Action::TracksLoaded {
            tracks: numbered(60),
            favourites: Some(favourites),
            asked: asked + after,
        });
    };
    let shelf = crate::catalogue::Shelf {
        all_tracks: Some(Vec::new()),
        ..Default::default()
    };
    let mut app = signed_in(sidebar::Section::Tracks);
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    read(&mut app, 1);
    if kept_to_favourites {
        press(&mut app, KeyCode::Char('*'));
    }
    drawn(&mut app);
    for _ in 0..57 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Char('k'));
    let left = (app.tracklist.selected, app.tracklist.offset);

    // Into its album and back, a favourite changed there answered before
    // Tracks are read again.
    press(&mut app, KeyCode::Char('c'));
    press(&mut app, KeyCode::Esc);
    heart(&mut app, 1, false);
    read(&mut app, 2);
    [left, (app.tracklist.selected, app.tracklist.offset)]
}

#[test]
fn tracks_come_back_to_is_where_it_was_left_whatever_the_favourites_read_meanwhile() {
    let [left, back] = left_and_come_back_to(false);
    assert_eq!(left.0, 55);
    assert_eq!(back, left);
    // Kept to the favourites too, which are all but the first track.
    let [left, back] = left_and_come_back_to(true);
    assert_eq!(left.0, 55);
    assert_eq!(back, left);
}

#[test]
fn a_playlist_read_again_on_the_next_session_keeps_its_row_though_tracks_are_read_first() {
    let mut app = a_playlist();
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    app.update(Action::SessionExpired);
    let ready = app.update(Action::SessionOpened(sample_session()));
    app.update(ready.expect("the session is ready"));
    app.update(Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: None,
        asked: crate::catalogue::Session::last_asked() + 1,
    });
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: tracks(),
    });
    assert_eq!(lit(&app).as_deref(), Some("Gamma"));
}

#[test]
fn a_list_gone_back_to_has_its_cursor_on_a_row_though_its_favourite_went_meanwhile() {
    let mut app = a_playlist();
    press(&mut app, KeyCode::Char('*'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&app).as_deref(), Some("Gamma"));

    // Over it, an album's page; under that, the playlist loses its last row.
    press(&mut app, KeyCode::Char('c'));
    heart(&mut app, 3, false);
    press(&mut app, KeyCode::Esc);
    assert_eq!(listed(&drawn(&mut app)), ["Beta"]);
    assert_eq!(lit(&app).as_deref(), Some("Beta"));
}

#[test]
fn a_list_gone_back_to_draws_its_cursor_s_row_though_it_was_scrolled_past_what_is_left() {
    let mut app = signed_in(sidebar::Section::Playlists);
    with_open_playlist(&mut app, "road");
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: numbered(20),
    });
    for id in 1..=20 {
        heart(&mut app, id, true);
    }
    press(&mut app, KeyCode::Char('*'));
    drawn(&mut app);
    for _ in 0..19 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char('c'));
    for id in (3..=20).rev() {
        heart(&mut app, id, false);
    }
    press(&mut app, KeyCode::Esc);
    assert_eq!(lit(&app).as_deref(), Some("Track 02"));
    let screen = drawn(&mut app);
    assert!(screen.contains("Track 02"), "{screen}");
}
