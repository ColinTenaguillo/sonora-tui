//! The header of an album, an artist or a playlist, down to three rows once
//! its list is scrolled.

use super::*;
use crate::library::PageKind;

/// `n` tracks named "Track 01" on.
fn numbered(n: u64) -> Vec<crate::domain::Track> {
    let titles: Vec<String> = (1..=n).map(|i| format!("Track {i:02}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut tracks = some_tracks(&titles);
    for (i, t) in tracks.iter_mut().enumerate() {
        t.id = crate::domain::TrackId::from(i as u64 + 1);
    }
    tracks
}

/// A page of `n` tracks with a picture, and two rows of cards under them.
fn a_page(kind: PageKind, n: u64) -> App {
    let mut app = with_artist_open();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            kind,
            name: "Discovery".into(),
            picture: Some("https://example.invalid/a.jpg".into()),
            bio: Some("What was written about it.".into()),
            top_tracks: numbered(n),
            ..an_artist_page()
        }),
    });
    app
}

fn an_album(n: u64) -> App {
    a_page(PageKind::Album, n)
}

fn a_playlist(n: u64) -> App {
    let mut app = signed_in(sidebar::Section::Playlists);
    with_open_playlist(&mut app, "road");
    let open = app.open.as_mut().expect("a playlist");
    open.title = "Discovery".into();
    open.subtitle = "By Sam".into();
    open.cover = Some("https://example.invalid/a.jpg".into());
    app.tracks = numbered(n);
    app
}

fn buffer(app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let backend = ratatui::backend::TestBackend::new(width, height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    terminal.backend().buffer().clone()
}

/// The main pane's rows on a terminal this size.
fn pane(app: &mut App, width: u16, height: u16) -> Vec<String> {
    let buf = buffer(app, width, height);
    let main = layout::split(ratatui::layout::Rect::new(0, 0, width, height)).main;
    let row = |y| -> String {
        let cells = main.x..main.right();
        cells.map(|x| buf[(x, y)].symbol()).collect()
    };
    (main.y..main.bottom()).map(row).collect()
}

/// The number of the track a row is the middle of, in its first column.
fn number(row: &str) -> Option<usize> {
    let column = String::from_iter(row.strip_prefix([' ', '▐'])?.chars().take(4));
    column.trim().parse().ok()
}

/// The numbers of the tracks those rows list.
fn listed(rows: &[String]) -> Vec<usize> {
    rows.iter().filter_map(|r| number(r)).collect()
}

/// The row `what` is first on.
fn row_of(rows: &[String], what: &str) -> Option<usize> {
    rows.iter().position(|r| r.contains(what))
}

/// Whether the header is the compact one: the column headers are on the
/// fifth row, under its three and a blank.
fn is_compact(rows: &[String]) -> bool {
    row_of(rows, "TITLE") == Some(4)
}

fn walk(app: &mut App, code: KeyCode, presses: usize) {
    for _ in 0..presses {
        press(app, code);
        pane(app, 100, 40);
    }
}

/// The row the cursor's track is drawn on, by its middle one.
fn cursor_row(rows: &[String]) -> Option<usize> {
    (rows.iter()).position(|r| r.starts_with('▐') && number(r).is_some())
}

#[test]
fn a_list_walked_down_takes_the_rows_of_its_header_and_gives_them_back_on_the_way_up() {
    // The first track under the whole header once it is back: it takes the
    // rows of those before, four for an album and three for a playlist,
    // whose own is a row shorter.
    for (mut app, first) in [(an_album(30), 5), (a_playlist(30), 4)] {
        let whole = pane(&mut app, 100, 40);
        assert!(!is_compact(&whole), "{whole:#?}");
        let rows = listed(&whole).len();
        walk(&mut app, KeyCode::Char('j'), rows);
        assert!(!is_compact(&pane(&mut app, 100, 40)), "scrolled too little");

        // As soon as its rows hold all the tracks scrolled past.
        while !is_compact(&pane(&mut app, 100, 40)) {
            walk(&mut app, KeyCode::Char('j'), 1);
        }
        let compact = pane(&mut app, 100, 40);
        assert!(listed(&compact).len() >= rows + 3, "{compact:#?}");
        assert_eq!(listed(&compact)[0], 1, "{compact:#?}");
        // The name and the box share its three rows.
        assert!(compact[0].starts_with("        Discovery "), "{compact:#?}");
        assert_eq!(row_of(&compact, "│ Filter t"), Some(1), "{compact:#?}");

        walk(&mut app, KeyCode::Char('j'), 10);
        while is_compact(&pane(&mut app, 100, 40)) {
            walk(&mut app, KeyCode::Char('k'), 1);
        }
        let back = pane(&mut app, 100, 40);
        assert_eq!(listed(&back)[0], first, "{back:#?}");
        walk(&mut app, KeyCode::Char('k'), 30);
        assert_eq!(pane(&mut app, 100, 40), whole);
    }
}

#[test]
fn the_cursor_stays_in_place_while_the_header_changes_whatever_the_height() {
    // Each of the rows a track may be cut at by the pane's edge.
    for height in [30, 34, 38, 42, 59] {
        for mut app in [an_album(40), a_playlist(40)] {
            let mut before = pane(&mut app, 100, height);
            let mut changes = 0;
            for (code, presses) in [('j', 39), ('k', 39), ('j', 25), ('k', 25)] {
                for _ in 0..presses {
                    press(&mut app, KeyCode::Char(code));
                    let after = pane(&mut app, 100, height);
                    let at = format!("{code} at {height}: {before:#?} {after:#?}");
                    let was = cursor_row(&before).expect(&at);
                    let is = cursor_row(&after).expect(&at);
                    // A track is three rows: the two headers are not always
                    // a whole number of them apart.
                    match code {
                        'j' => assert!(is + 2 >= was, "{at}"),
                        _ => assert!(is <= was + 2, "{at}"),
                    }
                    changes += usize::from(is_compact(&before) != is_compact(&after));
                    before = after;
                }
            }
            assert_eq!(changes, 4, "once each way at {height}");
        }
    }
}

#[test]
fn a_step_back_where_the_header_changed_does_not_change_it_again() {
    // The shortest leaves room for a single track under the whole header.
    for height in 26..=40 {
        for mut app in [an_album(30), a_playlist(30)] {
            for code in ['j', 'k'] {
                let was = is_compact(&pane(&mut app, 100, height));
                while is_compact(&pane(&mut app, 100, height)) == was {
                    press(&mut app, KeyCode::Char(code));
                }
                for back in ['k', 'j', 'k', 'j'] {
                    press(&mut app, KeyCode::Char(back));
                    let is = is_compact(&pane(&mut app, 100, height));
                    assert_ne!(is, was, "{code} then {back} at {height}");
                }
            }
        }
    }
}

#[test]
fn a_terminal_the_whole_header_fills_has_the_compact_one_from_the_second_track() {
    for mut app in [an_album(30), a_playlist(30)] {
        pane(&mut app, 100, 24);
        for _ in 0..6 {
            press(&mut app, KeyCode::Char('j'));
            let rows = pane(&mut app, 100, 24);
            assert!(is_compact(&rows), "{rows:#?}");
            let ring = rows.iter().filter(|r| r.starts_with('▐'));
            assert_eq!(ring.count(), 3, "whole: {rows:#?}");
        }
    }
}

#[test]
fn the_name_keeps_its_look_and_its_heart_from_one_header_to_the_other() {
    for mut app in [an_album(30), a_playlist(30)] {
        app.favourites.albums.mark("7".into(), true);
        app.favourites.playlists.mark("road".into(), true);
        if let Some(page) = app.artist.page.as_mut() {
            page.id = "7".into();
        }
        let mut look = || {
            let buf = buffer(&mut app, 100, 40);
            let at = geometry::find(&buf, "Discovery").expect("its name");
            let heart = (at.end..at.end + 3).map(|x| buf[(x, at.row)].clone());
            press(&mut app, KeyCode::Char('j'));
            (buf[(at.start, at.row)].style(), Vec::from_iter(heart))
        };
        let whole = look();
        assert_eq!(whole.1[1].symbol(), icons::favourite(), "{whole:?}");
        let looks = Vec::from_iter((0..20).map(|_| look()));
        assert_eq!(looks.last(), Some(&whole));
        assert!(is_compact(&pane(&mut app, 100, 40)));
    }
}

#[test]
fn a_list_the_compact_header_leaves_room_for_scrolls_under_the_whole_one() {
    for page in [an_album, a_playlist] {
        let rows = listed(&pane(&mut page(30), 100, 40)).len();
        let mut long = page(30);
        walk(&mut long, KeyCode::Char('j'), 20);
        // The last one it draws is cut off by the pane's edge.
        let room = listed(&pane(&mut long, 100, 40)).len();
        for n in rows as u64..30 {
            let mut app = page(n);
            walk(&mut app, KeyCode::Char('j'), n as usize - 1);
            let end = pane(&mut app, 100, 40);
            assert_eq!(listed(&end).last(), Some(&(n as usize)), "{end:#?}");
            assert_eq!(is_compact(&end), n as usize > room, "{n}: {end:#?}");
        }
    }
}

#[test]
fn a_resized_terminal_is_drawn_once_as_it_stays() {
    for height in 28..60 {
        for mut app in [an_album(30), a_playlist(30)] {
            for _ in 0..4 {
                press(&mut app, KeyCode::Char('j'));
                pane(&mut app, 100, 70);
            }
            let first = pane(&mut app, 100, height);
            assert_eq!(pane(&mut app, 100, height), first, "{height} rows");
        }
    }
}

#[test]
fn the_row_under_the_cursor_is_drawn_whatever_the_size_of_the_terminal() {
    let mut tracks = signed_in(sidebar::Section::Tracks);
    tracks.tracks = numbered(20);
    for mut app in [an_album(20), a_playlist(20), tracks] {
        // Down to the end and back up, the terminal resized under it.
        for (code, presses) in [('j', 19), ('k', 19)] {
            for _ in 0..presses {
                press(&mut app, KeyCode::Char(code));
                for (width, height) in [(100, 34), (60, 40), (100, 72), (70, 44), (100, 28)] {
                    let rows = pane(&mut app, width, height);
                    let at = format!("{width}x{height}: {rows:#?}");
                    let ring = Vec::from_iter(rows.iter().filter(|r| r.starts_with('▐')));
                    assert_eq!(ring.len(), 3, "whole, at {at}");
                    // Filled to its foot while there are tracks above.
                    let end = rows.iter().position(|r| number(r) == Some(20));
                    let end = end.filter(|_| listed(&rows)[0] > 1);
                    assert!(end.is_none_or(|at| at + 5 > rows.len()), "{at}");
                }
            }
        }
    }
}

#[test]
fn k_from_the_end_of_a_list_moves_the_cursor_and_not_the_list() {
    // The keys count the rows a header leaves, and one row too many has the
    // list move under a cursor that stays put. The header of a playlist
    // without a cover is as tall as neither the one with a cover nor none.
    let mut bare = a_playlist(20);
    bare.open.as_mut().expect("a playlist").cover = None;
    let mut tracks = signed_in(sidebar::Section::Tracks);
    tracks.tracks = numbered(20);
    for mut app in [an_album(20), a_playlist(20), bare, tracks] {
        // Too narrow for the compact header, which would come and go.
        let mut after = |code| {
            press(&mut app, KeyCode::Char(code));
            pane(&mut app, 70, 44)
        };
        for _ in 0..18 {
            after('j');
        }
        let (end, up) = (after('j'), after('k'));
        assert_eq!(listed(&up), listed(&end), "{end:#?} {up:#?}");
        let row = |rows| cursor_row(rows).expect("the cursor's track");
        assert_eq!(row(&up) + 3, row(&end), "{end:#?} {up:#?}");
    }
}

#[test]
fn a_pane_too_narrow_for_the_compact_header_keeps_the_whole_one() {
    let mut app = an_album(30);
    walk(&mut app, KeyCode::Char('j'), 20);
    assert!(is_compact(&pane(&mut app, 78, 40)), "fifty columns");
    assert!(!is_compact(&pane(&mut app, 77, 40)));
    assert!(is_compact(&pane(&mut app, 100, 40)));

    // Past its tracks too.
    let mut app = an_album(2);
    walk(&mut app, KeyCode::Char('j'), 3);
    assert!(app.artist.scroll > 0, "the tracks are scrolled away");
    assert_eq!(row_of(&pane(&mut app, 78, 40), "More by"), Some(4));
    assert!(row_of(&pane(&mut app, 77, 40), "More by") > Some(4));
}

#[test]
fn a_long_name_stops_short_of_the_compact_filter_box_whatever_its_width() {
    for (width, boxed) in [(78, 19), (100, 23), (200, 36)] {
        let mut app = an_album(30);
        walk(&mut app, KeyCode::Char('j'), 20);
        app.artist.page.as_mut().expect("a page").name = "A long name ".repeat(20);
        let rows = pane(&mut app, width, 40);
        let side = "─".repeat(boxed - 2);
        assert!(rows[0].contains(&format!("…  ╭{side}╮")), "{rows:#?}");
    }
}

#[test]
fn the_filter_box_stays_where_it_is_while_it_is_typed_in() {
    for mut app in [an_album(30), a_playlist(30)] {
        walk(&mut app, KeyCode::Char('j'), 20);
        press(&mut app, KeyCode::Char('/'));
        for c in "track 07".chars() {
            press(&mut app, KeyCode::Char(c));
            let rows = pane(&mut app, 100, 40);
            assert!(is_compact(&rows), "{rows:#?}");
        }
        let rows = pane(&mut app, 100, 40);
        assert_eq!(row_of(&rows, "track 07"), Some(1), "{rows:#?}");
        assert!(row_of(&rows, "Track 07").is_some(), "{rows:#?}");
        assert_eq!(listed(&rows), [1], "{rows:#?}");
        // Taken, what is left fits under the whole header.
        press(&mut app, KeyCode::Enter);
        assert!(!is_compact(&pane(&mut app, 100, 40)));
    }
}

#[test]
fn what_is_written_about_an_album_opens_from_its_compact_header() {
    let mut app = an_album(30);
    walk(&mut app, KeyCode::Char('j'), 20);
    let about = |rows: &[String]| row_of(rows, "What was written").is_some();
    assert!(!about(&pane(&mut app, 100, 40)));
    press(&mut app, KeyCode::Char('b'));
    assert!(about(&pane(&mut app, 100, 40)));
    press(&mut app, KeyCode::Char('b'));
    assert!(is_compact(&pane(&mut app, 100, 40)));
}

#[test]
fn the_sections_under_the_tracks_are_headed_by_the_compact_header_without_the_tracks_filter() {
    let mut app = a_page(PageKind::Artist, 2);
    let page = app.artist.page.as_mut().expect("a page");
    (page.fans, page.name) = (Some(3701), "Daft Punk".into());
    app.favourites.artists.mark(page.id.clone(), true);
    let whole = pane(&mut app, 100, 40);
    walk(&mut app, KeyCode::Char('j'), 3);
    let rows = pane(&mut app, 100, 40);
    assert!(app.artist.scroll > 0, "the tracks are scrolled away");
    assert_eq!(row_of(&rows, "Daft Punk"), Some(0), "{rows:#?}");
    assert_eq!(row_of(&rows, "3.7K fans"), Some(1), "{rows:#?}");
    assert_eq!(row_of(&rows, "Albums"), Some(4), "{rows:#?}");
    assert_eq!(row_of(&rows, "Filter"), None, "{rows:#?}");
    // Their picture is a disc, and following them is said, not a heart.
    assert!(rows[0].starts_with("▄████▄  Daft Punk  "), "{rows:#?}");
    assert!(rows[2].contains("following"), "{rows:#?}");
    walk(&mut app, KeyCode::Char('k'), 3);
    assert_eq!(pane(&mut app, 100, 40), whole);
}

#[test]
fn a_window_made_shorter_under_a_pages_cards_scrolls_to_the_selected_section() {
    // Only a key scrolled the page: Enter opened an album drawn nowhere.
    let mut app = with_artist_open();
    pane(&mut app, 100, 60);
    for _ in 0..2 {
        press(&mut app, KeyCode::Char('j'));
    }
    let rows = pane(&mut app, 100, 20);
    assert!(row_of(&rows, "Album 0").is_some(), "{rows:#?}");
}

#[test]
fn a_bio_opened_over_a_pages_cards_and_closed_leaves_the_page_where_it_was() {
    // Down the whole pane, it leaves no section room to be scrolled to.
    let mut app = a_page(PageKind::Artist, 2);
    let mut after = |code| {
        press(&mut app, KeyCode::Char(code));
        pane(&mut app, 100, 60)
    };
    after('j');
    let cards = after('j');
    after('b');
    assert_eq!(after('b'), cards);
}

#[test]
fn slash_from_the_cards_under_a_pages_tracks_takes_the_selection_back_to_their_filter() {
    // It typed into a box drawn nowhere: the keys did nothing to be seen.
    let mut app = a_page(PageKind::Artist, 2);
    walk(&mut app, KeyCode::Char('j'), 3);
    press(&mut app, KeyCode::Char('/'));
    for c in "track 02".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let rows = pane(&mut app, 100, 40);
    assert!(rows.iter().any(|r| r.contains("track 02█")), "{rows:#?}");
    let shown = |title| row_of(&rows, title).is_some();
    assert!(shown("Track 02") && !shown("Track 01"), "{rows:#?}");
}

#[test]
fn slash_on_a_page_without_tracks_leaves_the_keys_to_its_cards() {
    let mut app = a_page(PageKind::Artist, 0);
    pane(&mut app, 100, 40);
    press(&mut app, KeyCode::Char('/'));
    let asked = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(asked, Some(Action::ActivateSelection)),
        "{asked:?}"
    );
}

#[test]
fn a_filter_begun_over_the_wait_for_an_album_goes_on_in_the_box_of_its_page() {
    // The page came up with its box empty and every track listed, and the
    // next letter began the filter anew.
    let mut app = with_albums(3);
    press(&mut app, KeyCode::Enter);
    for c in "/aero".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(an_artist_page()),
    });
    press(&mut app, KeyCode::Char('d'));
    let rows = pane(&mut app, 100, 40);
    assert!(rows.iter().any(|r| r.contains("aerod█")), "{rows:#?}");
    let shown = |title| row_of(&rows, title).is_some();
    assert!(shown("Aerodynamic") && !shown("One More Time"), "{rows:#?}");
}

#[test]
fn a_filter_typed_over_the_wait_for_a_page_without_tracks_leaves_the_albums_behind_it() {
    // The page draws no box, and has its keys back: Enter is its card's.
    // Nor do the letters go to the filter of the albums it was opened from,
    // drawn nowhere, where they would leave none of them.
    let mut app = with_albums(3);
    for code in [KeyCode::Enter, KeyCode::Char('/'), KeyCode::Char('z')] {
        press(&mut app, code);
    }
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            kind: PageKind::Album,
            top_tracks: Vec::new(),
            ..an_artist_page()
        }),
    });
    let asked = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(asked, Some(Action::ActivateSelection)),
        "{asked:?}"
    );
    press(&mut app, KeyCode::Esc);
    let screen = drawn(&mut app);
    assert!(screen.contains("Artist 2"), "{screen}");
}

#[test]
fn slash_over_an_open_bio_leaves_the_keys_to_it() {
    let mut app = an_album(5);
    press(&mut app, KeyCode::Char('b'));
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Char('b'));
    let rows = pane(&mut app, 100, 40);
    assert!(
        row_of(&rows, "Track 01").is_some(),
        "b closed it: {rows:#?}"
    );
}

#[test]
fn slash_under_the_lyrics_leaves_the_keys_to_them() {
    for mut app in [an_album(5), a_playlist(5)] {
        press(&mut app, KeyCode::Char('L'));
        assert!(row_of(&pane(&mut app, 100, 40), "Track 01").is_none());
        press(&mut app, KeyCode::Char('/'));
        press(&mut app, KeyCode::Char('L'));
        let rows = pane(&mut app, 100, 40);
        assert!(
            row_of(&rows, "Track 01").is_some(),
            "L closed them: {rows:#?}"
        );
    }
}

#[test]
fn the_end_of_what_is_typed_and_the_caret_stay_in_the_compact_filter_box() {
    let mut app = an_album(30);
    walk(&mut app, KeyCode::Char('j'), 20);
    pane(&mut app, 80, 40);
    press(&mut app, KeyCode::Char('/'));
    for c in "dark side of the moon".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let rows = pane(&mut app, 80, 40);
    assert!(rows[1].contains("of the moon█"), "{rows:#?}");
}

#[test]
fn an_album_without_a_cover_keeps_its_compact_header_past_its_tracks() {
    let mut app = an_album(2);
    let page = app.artist.page.as_mut().expect("a page");
    page.picture = None;
    page.about = Some(crate::library::AboutAlbum {
        kind: "Album",
        artist: "Daft Punk".into(),
        notices: vec!["2001 A label".into()],
        ..Default::default()
    });
    let whole = pane(&mut app, 100, 30);
    assert!(row_of(&whole, "Tracks") > Some(4), "{whole:#?}");
    walk(&mut app, KeyCode::Char('j'), 2);
    let rows = pane(&mut app, 100, 30);
    assert!(app.artist.scroll > 0, "the tracks are scrolled away");
    assert_eq!(row_of(&rows, "More by"), Some(4), "{rows:#?}");
    assert!(rows[0].starts_with("Discovery "), "{rows:#?}");

    // With no notice its whole one is no taller, and says more.
    let page = app.artist.page.as_mut().expect("a page");
    page.about.as_mut().expect("about it").notices.clear();
    let rows = pane(&mut app, 100, 30);
    assert_eq!(row_of(&rows, "ALBUM"), Some(0), "{rows:#?}");
    assert_eq!(row_of(&rows, "More by"), Some(4), "{rows:#?}");
}

#[test]
fn an_artist_without_a_picture_has_no_disc_in_the_compact_header() {
    let mut app = a_page(PageKind::Artist, 30);
    app.artist.page.as_mut().expect("a page").picture = None;
    walk(&mut app, KeyCode::Char('j'), 20);
    let rows = pane(&mut app, 100, 40);
    assert!(is_compact(&rows), "{rows:#?}");
    assert!(rows[0].starts_with("Discovery "), "{rows:#?}");
}

#[test]
fn a_radio_without_a_picture_yet_keeps_its_disc_in_the_compact_header() {
    let mut app = a_playlist(30);
    let open = app.open.as_mut().expect("a playlist");
    (open.cover, open.round_cover) = (None, true);
    walk(&mut app, KeyCode::Char('j'), 20);
    let rows = pane(&mut app, 100, 40);
    assert!(rows[0].starts_with("▄████▄  Discovery "), "{rows:#?}");
}

#[test]
fn a_playlist_emptied_under_its_compact_header_keeps_it_until_its_tracks_are_read_again() {
    let mut app = a_playlist(30);
    walk(&mut app, KeyCode::Char('j'), 20);
    while is_compact(&pane(&mut app, 100, 40)) {
        press(&mut app, KeyCode::Char('k'));
    }
    // As near the top as it goes under the compact one.
    let nearest = app.tracklist.selected + 1;
    walk(&mut app, KeyCode::Char('j'), 10);
    while app.tracklist.selected > nearest {
        walk(&mut app, KeyCode::Char('k'), 1);
    }
    let left = pane(&mut app, 100, 40);
    assert!(is_compact(&left), "{left:#?}");

    let tracks = std::mem::take(&mut app.tracks);
    let empty = pane(&mut app, 100, 40);
    assert_eq!(row_of(&empty, "Filter"), Some(1), "{empty:#?}");
    app.tracks = tracks;
    assert_eq!(pane(&mut app, 100, 40), left);

    // With the cursor back on the first row there is nothing to keep.
    app.tracks.clear();
    app.tracklist.selected = 0;
    assert!(row_of(&pane(&mut app, 100, 40), "Filter") > Some(4));
}

#[test]
fn the_compact_header_says_all_the_whole_one_does_of_an_album_on_two_rows() {
    let mut app = an_album(30);
    let page = app.artist.page.as_mut().expect("a page");
    page.about = Some(crate::library::AboutAlbum {
        artist: "Miles Davis".into(),
        ..Default::default()
    });
    walk(&mut app, KeyCode::Char('j'), 20);
    let rows = pane(&mut app, 80, 40);
    assert!(is_compact(&rows), "{rows:#?}");
    assert!(rows[1].contains("Miles Davis · 30 songs "), "{rows:#?}");
    assert!(rows[2].contains("50m 0s"), "{rows:#?}");
}
