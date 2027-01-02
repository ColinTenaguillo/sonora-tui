//! `*` keeps a list of tracks to its favourites where Sonora offers
//! "Favorites only": a playlist, an album, every song of an artist, and
//! Tracks on a library that lists every song rather than the favourites
//! alone.

use super::playback::highlighted;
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
    app.update(hearted(id, favourite));
}

/// `*` where every track is a favourite, which the key does nothing on:
/// track `id` is none for as long as it is pressed. The cursor stays on its
/// track, a row further down where that one comes back above it. The heart
/// given back here outlasts a listing that leaves `id` out for a while: one
/// that follows must name it.
fn star_over(app: &mut App, id: u64) {
    heart(app, id, false);
    press(app, KeyCode::Char('*'));
    heart(app, id, true);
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

/// Tracks on a service whose library lists every song, not read yet.
fn on_a_whole_library() -> App {
    let shelf = crate::catalogue::Shelf {
        all_tracks: Some(Vec::new()),
        ..Default::default()
    };
    let mut app = signed_in(sidebar::Section::Tracks);
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    app
}

/// The library read, or read again: `tracks`, `hearts` its favourites.
fn listing(app: &mut App, tracks: Vec<crate::domain::Track>, hearts: &[u64]) {
    let hearts = hearts
        .iter()
        .map(|id| (vec![crate::domain::TrackId::from(*id)], None));
    app.update(Action::TracksLoaded {
        tracks,
        favourites: Some(hearts.collect()),
        asked: crate::catalogue::Session::last_asked() + 1,
    });
}

/// The session expired, and the next one ready.
fn next_session(app: &mut App) {
    app.update(Action::SessionExpired);
    let ready = app.update(Action::SessionOpened(sample_session()));
    app.update(ready.expect("the session is ready"));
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
fn star_keeps_the_list_of_all_an_artists_songs_to_the_favourites_among_them() {
    // As Sonora's page of an artist's songs has "Favorites only".
    let mut app = signed_in(sidebar::Section::Profiles);
    app.open = Some(OpenCollection {
        title: "Daft Punk — Tracks".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Profiles,
        request: app.next_request(),
        target: Some(Collection::ArtistTracks("7".into())),
        owner: None,
        people: None,
    });
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: tracks(),
    });
    heart(&mut app, 2, true);
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Beta"], "{screen}");
    assert!(screen.contains(MARK), "{screen}");
}

#[test]
fn star_does_nothing_and_says_so_where_every_track_is_a_favourite_already() {
    // As Sonora leaves "Favorites only" out of its menu there.
    let mut every_song = on_a_whole_library();
    listing(&mut every_song, tracks(), &[2, 3]);
    for mut app in [a_playlist(), a_page(PageKind::Album), every_song] {
        heart(&mut app, 1, true);
        press(&mut app, KeyCode::Char('*'));
        let screen = drawn(&mut app);
        assert!(!screen.contains(MARK), "{screen}");
        let said = "every track here is a favourite already";
        assert!(screen.contains(said), "{screen}");

        // One that is on is still turned off, whatever the list holds.
        heart(&mut app, 1, false);
        press(&mut app, KeyCode::Char('*'));
        heart(&mut app, 1, true);
        assert!(drawn(&mut app).contains(MARK));
        press(&mut app, KeyCode::Char('*'));
        let screen = drawn(&mut app);
        assert!(!screen.contains(MARK), "{screen}");
        assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"]);
    }
}

#[test]
fn star_counts_every_track_of_the_list_whatever_the_filter_shows_of_them() {
    // Gamma alone shows, a favourite; Alpha, behind the filter, is none.
    let mut app = a_playlist();
    for c in "/gamma".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Gamma"], "{screen}");
    assert!(screen.contains(MARK), "{screen}");

    // A library still to be read: nothing to keep, and nothing to say.
    let mut app = on_a_whole_library();
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert!(!screen.contains(MARK), "{screen}");
    assert_eq!(app.status, None);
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
fn a_heart_given_or_taken_off_above_the_cursor_leaves_it_on_its_track() {
    // The rows under that one move: the cursor kept its number, and Enter
    // played, or `x` took out, the track beside the one that was lit.
    let change = |app: &mut App, way: &str, on: bool| match way {
        "on the list" => heart(app, 1, on),
        "on another device" => listing(app, tracks(), if on { &[1, 2, 3] } else { &[2, 3] }),
        _ => {
            press(app, KeyCode::Char('w'));
            heart(app, 1, on);
            press(app, KeyCode::Esc);
        }
    };
    let starred = |app: &mut App| {
        press(app, KeyCode::Char('*'));
        press(app, KeyCode::Char('j'));
    };
    let every_song = || {
        let mut app = on_a_whole_library();
        listing(&mut app, tracks(), &[2, 3]);
        app
    };
    for open in [a_playlist, || a_page(PageKind::Album), every_song] {
        for way in ["on the list", "on another device", "on a page over it"] {
            // Alpha comes in above Gamma.
            let mut app = open();
            starred(&mut app);
            change(&mut app, way, true);
            let (row, list) = (highlighted(&mut app), app.showing());
            assert!(row.starts_with("3 Gamma"), "{list:?}, {way}: {row}");
            // And goes from above Beta.
            let mut app = open();
            change(&mut app, way, true);
            // Gamma, whose heart no way changes: one given or taken here
            // outlasts what another device says of it.
            star_over(&mut app, 3);
            press(&mut app, KeyCode::Char('j'));
            change(&mut app, way, false);
            let row = highlighted(&mut app);
            assert!(row.starts_with("1 Beta"), "{list:?}, {way}: {row}");
        }
    }
}

#[test]
fn hearts_changed_leave_the_cursor_on_the_very_row_or_on_the_next_one_left() {
    let holding = |tracks: Vec<crate::domain::Track>| {
        let mut app = a_playlist();
        let request = open_request(&app);
        app.update(Action::CollectionLoaded { request, tracks });
        app
    };
    // Beta twice, and Alpha between the two.
    let mut app = holding([1, 0, 1].map(|i| tracks().remove(i)).into());
    press(&mut app, KeyCode::Char('*'));
    press(&mut app, KeyCode::Char('j'));
    heart(&mut app, 1, true);
    let second = highlighted(&mut app);

    // The third of five goes, with the first: on another device, and on a
    // page opened from Tracks.
    let third = |app: &mut App| {
        star_over(app, 5);
        press(app, KeyCode::Char('j'));
        press(app, KeyCode::Char('j'));
    };
    let mut app = holding(numbered(5));
    listing(&mut app, tracks(), &[1, 2, 3, 4, 5]);
    third(&mut app);
    listing(&mut app, tracks(), &[2, 4, 5]);
    let elsewhere = highlighted(&mut app);
    let mut app = on_a_whole_library();
    listing(&mut app, numbered(5), &[1, 2, 3, 4, 5]);
    third(&mut app);
    press(&mut app, KeyCode::Char('w'));
    heart(&mut app, 1, false);
    heart(&mut app, 3, false);
    press(&mut app, KeyCode::Esc);
    let rows = [second, elsewhere, highlighted(&mut app)];
    let right = ["3 Beta", "2 Track 04", "2 Track 04"];
    let kept = rows
        .iter()
        .zip(right)
        .all(|(row, right)| row.starts_with(right));
    assert!(kept, "{rows:?}");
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
    // Where Tracks are the favourites, the filter would drop nothing.
    let mut app = signed_in(sidebar::Section::Tracks);
    listing(&mut app, tracks(), &[2]);
    press(&mut app, KeyCode::Char('*'));
    let screen = drawn(&mut app);
    assert_eq!(listed(&screen), ["Alpha", "Beta", "Gamma"], "{screen}");
    assert!(!screen.contains(MARK), "{screen}");

    // A library that lists its songs, whichever they are, is a whole one.
    let mut app = on_a_whole_library();
    listing(&mut app, tracks(), &[2]);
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
    listing(&mut app, tracks(), &[2, 3]);
    press(&mut app, KeyCode::Char('*'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&app).as_deref(), Some("Gamma"));

    listing(&mut app, tracks(), &[2]);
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
    star_over(&mut app, 14);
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
    star_over(&mut app, 20);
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
        let favourites = (2..=60).map(|id| (vec![crate::domain::TrackId::from(id)], None));
        app.update(Action::TracksLoaded {
            tracks: numbered(60),
            favourites: Some(favourites.collect()),
            asked: asked + after,
        });
    };
    let mut app = on_a_whole_library();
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
    next_session(&mut app);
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
fn a_list_kept_to_its_favourites_keeps_its_row_until_the_next_session_has_read_them() {
    // They go with the session that expired, and every row with them.
    let mut app = a_page(PageKind::Album);
    heart(&mut app, 1, true);
    star_over(&mut app, 1);
    assert_eq!(lit(&app).as_deref(), Some("Beta"));
    next_session(&mut app);
    assert!(drawn(&mut app).contains("No favourites here"));
    // One given meanwhile to a song of another album.
    heart(&mut app, 9, true);
    listing(&mut app, tracks(), &[1, 2, 3, 9]);
    let row = highlighted(&mut app);
    assert!(row.starts_with("2 Beta"), "{row}");

    // Tracks, under a page opened from Beta, whose heart is gone by then.
    let mut app = on_a_whole_library();
    listing(&mut app, tracks(), &[1, 2, 3]);
    star_over(&mut app, 1);
    assert_eq!(lit(&app).as_deref(), Some("Beta"));
    press(&mut app, KeyCode::Char('w'));
    next_session(&mut app);
    listing(&mut app, tracks(), &[1, 3]);
    press(&mut app, KeyCode::Esc);
    let row = highlighted(&mut app);
    assert!(row.starts_with("2 Gamma"), "{row}");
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
    star_over(&mut app, 20);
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

/// The grid of `section`, on a library that lists every album and artist,
/// with three cards: One, then Two and Three, of which Two is a favourite.
fn on_three_cards(section: sidebar::Section) -> App {
    let mut app = on_a_whole_library();
    app.sidebar.select(section);
    let album = |id: &str, title: &str| crate::library::Album {
        id: id.into(),
        title: title.into(),
        artist: "Someone".into(),
        artists: Vec::new(),
        year: None,
        cover: None,
        track_count: 1,
        explicit: false,
        released: None,
        added: None,
    };
    app.update(Action::AlbumsLoaded(vec![
        album("1", "One"),
        album("2", "Two"),
        album("3", "Three"),
    ]));
    let artist = |id: &str, name: &str| crate::library::Artist {
        id: id.into(),
        name: name.into(),
        picture: None,
        added: None,
    };
    app.update(Action::ArtistsLoaded(vec![
        artist("1", "One"),
        artist("2", "Two"),
        artist("3", "Three"),
    ]));
    favour(&mut app, &["2"]);
    app
}

/// The favourite albums and artists read again: `ids`.
fn favour(app: &mut App, ids: &[&str]) {
    let ids: Vec<_> = ids.iter().map(|id| ((*id).to_owned(), None)).collect();
    app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
        albums: Some(ids.clone()),
        artists: Some(ids),
        asked: crate::catalogue::Session::last_asked() + 1,
        ..Default::default()
    }));
}

#[test]
fn star_keeps_albums_and_profiles_to_the_favourites_where_the_library_lists_them_all() {
    for (section, heading) in [
        (sidebar::Section::Albums, "Albums · favourites only"),
        (sidebar::Section::Profiles, "Profiles · favourites only"),
    ] {
        let mut app = on_three_cards(section);
        press(&mut app, KeyCode::Char('l'));
        press(&mut app, KeyCode::Char('*'));
        let screen = drawn(&mut app);
        assert!(screen.contains(heading), "{screen}");
        assert!(
            !screen.contains("One") && screen.contains("Two"),
            "{screen}"
        );
        let lit = |app: &App| app.selected_card().map(|c| c.title);
        assert_eq!(lit(&app).as_deref(), Some("Two"), "the cursor stays");

        // One read since comes in above the cursor, which stays.
        favour(&mut app, &["1", "2", "3"]);
        assert!(drawn(&mut app).contains("One"));
        assert_eq!(lit(&app).as_deref(), Some("Two"));
        press(&mut app, KeyCode::Char('l'));
        // One taken back leaves at once.
        let what = match section {
            sidebar::Section::Albums => Favourable::Album("1".into()),
            _ => Favourable::Artist("1".into()),
        };
        app.update(Action::FollowChanged {
            what,
            name: "the first".into(),
            following: false,
        });
        assert!(!drawn(&mut app).contains("One"));
        assert_eq!(lit(&app).as_deref(), Some("Three"));
        // With none left the page says what shows them all.
        favour(&mut app, &[]);
        app.status = None;
        let screen = drawn(&mut app);
        assert!(screen.contains("No favourites here"), "{screen}");
        assert!(screen.contains("* shows them all"), "{screen}");

        press(&mut app, KeyCode::Char('*'));
        let screen = drawn(&mut app);
        assert!(
            screen.contains("One") && !screen.contains(heading),
            "{screen}"
        );
    }
}

#[test]
fn star_turns_nothing_on_over_albums_or_profiles_that_are_all_favourites() {
    for section in [sidebar::Section::Albums, sidebar::Section::Profiles] {
        let mut app = on_three_cards(section);
        favour(&mut app, &["1", "2", "3"]);
        press(&mut app, KeyCode::Char('*'));
        let screen = drawn(&mut app);
        assert!(!screen.contains(MARK), "{screen}");
        assert!(screen.contains("is a favourite already"), "{screen}");

        // Nor where the section lists the favourites alone.
        let mut app = on_three_cards(section);
        app.session = Some(crate::catalogue::Session::sample());
        press(&mut app, KeyCode::Char('*'));
        let screen = drawn(&mut app);
        assert!(screen.contains("One") && !screen.contains(MARK), "{screen}");
    }
}

#[test]
fn each_section_is_kept_by_star_on_its_own_and_none_for_the_next_account() {
    let mut app = on_three_cards(sidebar::Section::Albums);
    press(&mut app, KeyCode::Char('*'));
    app.sidebar.select(sidebar::Section::Profiles);
    let screen = drawn(&mut app);
    assert!(screen.contains("One") && !screen.contains(MARK), "{screen}");
    app.sidebar.select(sidebar::Section::Albums);
    assert!(drawn(&mut app).contains(MARK));
    app.update(Action::SessionOpened(sample_session()));
    assert!(!drawn(&mut app).contains(MARK));
}
