//! What fits a search best stands first on Top results, as on Sonora's page.

use super::*;
use crate::search::{Kind, Results};
use searchview::TopSection;

/// The results with what `best` is at its head, and named so.
fn led_by(best: Kind) -> Results {
    let mut results = some_results();
    results.best = Some(best);
    results.tracks[0].title = "Best song".into();
    results.albums[0].title = "Best album".into();
    results.artists[0].name = "Best artist".into();
    results.playlists[0].title = "Best playlist".into();
    if best == Kind::Station {
        results.stations = ["Best station", "Station 1"].map(station).into();
    }
    results
}

fn station(name: &str) -> music::RadioStation {
    music::RadioStation {
        id: name.into(),
        name: name.into(),
        address: format!("http://{}.test/live", name.replace(' ', "")),
        homepage: None,
        cover: None,
        server_cover: None,
    }
}

fn searched(results: Results) -> App {
    let mut app = signed_in(sidebar::Section::Music);
    search_over(&mut app, results, searchview::Tab::Top);
    app
}

fn lit(app: &App) -> Option<String> {
    app.selected_card().map(|card| card.title)
}

#[test]
fn the_best_match_stands_above_the_rows_and_not_again_in_its_own() {
    for (kind, name, said) in [
        (Kind::Track, "Best song", "Song · Daft Punk"),
        (Kind::Album, "Best album", "Album · Daft Punk · 2001"),
        (Kind::Artist, "Best artist", "Artist"),
        (Kind::Playlist, "Best playlist", "Playlist · "),
        (Kind::Station, "Best station", "Station · Beststation.test"),
    ] {
        let mut app = searched(led_by(kind));
        let screen = drawn_sized(&mut app, 120, 90);
        let line = |text: &str| screen.lines().position(|line| line.contains(text));
        let best = line("Best match").expect("the heading");
        let under: Vec<_> = screen.lines().skip(best).take(6).collect();
        let under = under.join("\n");
        assert!(under.contains(name) && under.contains(said), "{screen}");
        // Above the rows, the tracks' being the first.
        assert!(Some(best) < line("Track 1"), "{screen}");
        assert_eq!(screen.matches(name).count(), 1, "{screen}");
    }
    // Where nothing says which is best, there is no such section.
    let screen = drawn_sized(&mut searched(some_results()), 120, 70);
    assert!(!screen.contains("Best match"), "{screen}");
}

/// The title of the track lit, and the one the line lit on `screen` shows.
fn lit_row(app: &App, screen: &str) -> (String, bool) {
    let title = app.selected_track().expect("a track lit").title;
    let lit = |line: &str| line.contains('▐') && line.contains(&title);
    let drawn = screen.lines().any(lit);
    (title, drawn)
}

#[test]
fn a_terminal_of_80_by_24_shows_a_song_under_the_best_match_and_three_once_in_them() {
    let mut app = searched(led_by(Kind::Album));
    let shows = |screen: &str, what: [&str; 5]| what.map(|text| screen.contains(text));
    let names = ["Best match", "Best song", "Track 1", "Track 2", "Track 3"];
    let screen = drawn_sized(&mut app, 80, 24);
    assert_eq!(
        shows(&screen, names),
        [true, true, false, false, false],
        "{screen}"
    );
    assert!(!screen.contains("TITLE"), "no names of columns: {screen}");
    press(&mut app, KeyCode::Char('j'));
    let screen = drawn_sized(&mut app, 80, 24);
    assert_eq!(
        shows(&screen, names),
        [false, true, true, true, false],
        "{screen}"
    );
    for name in ["Best song", "Track 1", "Track 2", "Track 3", "Track 4"] {
        let screen = drawn_sized(&mut app, 80, 24);
        assert_eq!(lit_row(&app, &screen), (name.into(), true), "{screen}");
        // The rows move once the cursor is past the last one drawn whole.
        let moved = !["Best song", "Track 1", "Track 2"].contains(&name);
        assert_eq!(screen.contains("Best song"), !moved, "{screen}");
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(top(&app), TopSection::Artists);
}

#[test]
fn the_best_song_is_not_listed_again_and_the_five_after_it_are() {
    let mut app = searched(led_by(Kind::Track));
    let screen = drawn_sized(&mut app, 120, 80);
    assert_eq!(screen.matches("Best song").count(), 1, "{screen}");
    for n in 1..=5 {
        assert!(screen.contains(&format!("Track {n}")), "{n}:\n{screen}");
    }
    // Enter plays the one lit, and every song found after it.
    press(&mut app, KeyCode::Char('j'));
    let (list, at) = app.selected_list();
    assert_eq!((list[at].title.as_str(), list.len()), ("Track 1", 6));
    let screen = drawn_sized(&mut app, 120, 80);
    assert_eq!(lit_row(&app, &screen), ("Track 1".into(), true), "{screen}");
}

#[test]
fn only_five_songs_are_listed_and_the_heading_says_where_the_rest_are() {
    // Six found, one of them the best match: none is left for the tab.
    for (best, more) in [(Kind::Album, true), (Kind::Track, false)] {
        let screen = drawn_sized(&mut searched(led_by(best)), 120, 80);
        assert_eq!(screen.contains("Track 5"), !more, "{screen}");
        let heading = |line: &&str| line.contains("Tracks") && !line.contains("Top results");
        let heading = screen.lines().rfind(heading).expect("the heading");
        assert_eq!(heading.contains("See all"), more, "{heading:?}\n{screen}");
    }
}

#[test]
fn a_cursor_on_a_song_stays_on_it_as_the_best_lands_and_goes_up_with_the_best() {
    let song = |app: &App| app.selected_track().map(|track| track.title);
    for (best, ends_on, section) in [
        // The song above it goes up, and leaves it the first of its row.
        (0, "Track 1", TopSection::Tracks),
        (1, "Track 1", TopSection::Best),
    ] {
        let (mut app, mut results) = landing();
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(song(&app).as_deref(), Some("Track 1"));
        results.tracks.swap(0, best);
        results.best = Some(Kind::Track);
        app.update(Action::SearchLoaded(Box::new(results)));
        assert_eq!(top(&app), section);
        let lit = match section {
            TopSection::Best => lit(&app),
            _ => song(&app),
        };
        assert_eq!(lit.as_deref(), Some(ends_on));
    }
}

#[test]
fn a_low_window_shows_the_first_song_again_once_the_one_scrolled_to_goes_up_as_the_best() {
    let (mut app, mut results) = landing();
    drawn_sized(&mut app, 80, 24);
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert!(!drawn_sized(&mut app, 80, 24).contains("Best song"));
    results.tracks.rotate_left(4);
    results.best = Some(Kind::Track);
    app.update(Action::SearchLoaded(Box::new(results)));
    let screen = drawn_sized(&mut app, 80, 24);
    let under = screen.lines().skip_while(|line| !line.contains("Song · "));
    let first = under.skip(1).find(|line| line.contains("3:20"));
    assert!(first.is_some_and(|l| l.contains("Track 5")), "{screen}");
}

#[test]
fn a_search_opens_on_the_best_match_and_enter_opens_or_plays_it() {
    for (kind, opens) in [
        (Kind::Album, Collection::Album("0".into())),
        (Kind::Artist, Collection::Artist("0".into())),
        (Kind::Playlist, Collection::Playlist("u0".into())),
    ] {
        let app = searched(led_by(kind));
        assert_eq!(app.selected_collection(), Some(opens));
    }
    // A song plays, and the others found after it, as from the list of them.
    let mut app = searched(led_by(Kind::Track));
    let plays = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(plays, Some(Action::ActivateSelection)),
        "{plays:?}"
    );
    let playing = app.selected_track().map(|track| track.title);
    assert_eq!(playing.as_deref(), Some("Best song"));
    let (list, at) = app.selected_list();
    assert_eq!((list[at].title.as_str(), list.len()), ("Best song", 6));
}

#[test]
fn j_and_k_walk_through_the_best_match_and_h_and_l_stay_on_it() {
    let mut app = searched(led_by(Kind::Album));
    let mut walk = |key| {
        press(&mut app, KeyCode::Char(key));
        (app.search.as_ref().expect("the search").top, lit(&app))
    };
    let on = |section, card: &str| (section, Some(card.to_owned()));
    assert_eq!(walk('l'), on(TopSection::Best, "Best album"));
    for _ in 0..5 {
        assert_eq!(walk('j'), (TopSection::Tracks, None));
    }
    assert_eq!(walk('j'), on(TopSection::Artists, "Best artist"));
    // The best album is the one above: its row starts with the next.
    assert_eq!(walk('j'), on(TopSection::Albums, "Album 1"));
    assert_eq!(walk('l'), on(TopSection::Albums, "Album 2"));
    assert_eq!(walk('j'), on(TopSection::Playlists, "Best playlist"));
    // The last row of all: no further.
    assert_eq!(walk('j'), on(TopSection::Playlists, "Best playlist"));
    for _ in 0..7 {
        walk('k');
    }
    assert_eq!(walk('k'), on(TopSection::Best, "Best album"));
}

/// A search whose first rows have landed, the best match still unknown.
fn landing() -> (App, Results) {
    let mut app = signed_in(sidebar::Section::Music);
    send_search(&mut app, "daft punk");
    let mut first = led_by(Kind::Album);
    for (i, track) in first.tracks.iter_mut().enumerate() {
        track.id = crate::domain::TrackId::from(i as u64 + 1);
    }
    first.best = None;
    app.update(Action::SearchPreview(Box::new(first.clone())));
    (app, first)
}

fn top(app: &App) -> TopSection {
    app.search.as_ref().expect("the search").top
}

#[test]
fn the_best_match_lands_under_a_cursor_never_moved_and_leaves_one_moved_on_its_card() {
    let whole = |mut results: Results, best| {
        results.best = Some(best);
        Action::SearchLoaded(Box::new(results))
    };
    let (mut app, results) = landing();
    assert_eq!(top(&app), TopSection::Tracks, "the first row");
    app.update(whole(results, Kind::Album));
    assert_eq!(
        (top(&app), lit(&app).as_deref()),
        (TopSection::Best, Some("Best album"))
    );

    // On the third album: the first leaves the row for the best match, or
    // the best is an artist's.
    for best in [Kind::Album, Kind::Artist] {
        let (mut app, results) = landing();
        down_to(&mut app, TopSection::Albums);
        for _ in 0..2 {
            press(&mut app, KeyCode::Char('l'));
        }
        assert_eq!(lit(&app).as_deref(), Some("Album 2"));
        app.update(whole(results, best));
        assert_eq!(
            (top(&app), lit(&app).as_deref()),
            (TopSection::Albums, Some("Album 2")),
            "{best:?}"
        );
    }

    // On the album that is the best match, it goes up with it.
    let (mut app, results) = landing();
    down_to(&mut app, TopSection::Albums);
    assert_eq!(lit(&app).as_deref(), Some("Best album"));
    app.update(whole(results, Kind::Album));
    assert_eq!(
        (top(&app), lit(&app).as_deref()),
        (TopSection::Best, Some("Best album"))
    );

    // And in a row that the whole answer empties, it is on the first left.
    let (mut app, mut results) = landing();
    down_to(&mut app, TopSection::Albums);
    press(&mut app, KeyCode::Char('l'));
    results.albums.clear();
    app.update(whole(results, Kind::Artist));
    assert_eq!(top(&app), TopSection::Best);
}

#[test]
fn a_best_song_deleted_leaves_no_other_as_the_best_and_the_cursor_on_a_row() {
    let delete = |app: &mut App| {
        let song = app.selected_track().expect("the best song");
        let (id, title) = (song.id, song.title);
        app.update(Action::FileDeleted { id, title });
    };
    let (mut app, mut results) = landing();
    results.best = Some(Kind::Track);
    app.update(Action::SearchLoaded(Box::new(results.clone())));
    // One of the others goes, and the best stays.
    let other = results.tracks[3].clone();
    app.update(Action::FileDeleted {
        id: other.id,
        title: other.title,
    });
    assert_eq!(lit(&app).as_deref(), Some("Best song"));
    delete(&mut app);
    assert_eq!(top(&app), TopSection::Tracks);
    let screen = drawn_sized(&mut app, 120, 70);
    assert!(!screen.contains("Best match"), "{screen}");
    assert!(screen.contains("Track 1"), "{screen}");

    // The only thing found.
    let only = Results {
        query: results.query.clone(),
        tracks: vec![results.tracks[0].clone()],
        best: Some(Kind::Track),
        ..Default::default()
    };
    let mut app = searched(only);
    delete(&mut app);
    assert!(!drawn_sized(&mut app, 120, 70).contains("Best match"));
}

#[test]
fn a_song_deleted_above_the_cursor_in_top_results_leaves_it_on_its_own() {
    let (mut app, mut results) = landing();
    results.best = Some(Kind::Track);
    app.update(Action::SearchLoaded(Box::new(results.clone())));
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('j'));
    }
    let song = |app: &App| app.selected_track().map(|track| track.title);
    let mut delete = |at: usize| {
        let track = results.tracks[at].clone();
        let (id, title) = (track.id, track.title);
        app.update(Action::FileDeleted { id, title });
        song(&app)
    };
    // One above it, the best match, then the last one it is on itself.
    assert_eq!(delete(1).as_deref(), Some("Track 4"));
    assert_eq!(delete(0).as_deref(), Some("Track 4"));
    assert_eq!(delete(5).as_deref(), Some("Track 4"));
    assert_eq!(delete(4).as_deref(), Some("Track 3"));
}

#[test]
fn the_songs_of_top_results_stay_best_first_whatever_the_tracks_tab_is_sorted_by() {
    let mut app = searched(led_by(Kind::Track));
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('I'));
    let sorted = |screen: &str| screen.find("Track 5") < screen.find("Track 1");
    let tab = drawn_sized(&mut app, 120, 80);
    assert!(sorted(&tab), "Z to A:\n{tab}");
    for _ in 1..searchview::Tab::ALL.len() {
        press(&mut app, KeyCode::Tab);
    }
    let screen = drawn_sized(&mut app, 120, 80);
    assert!(!sorted(&screen), "{screen}");
    // The best song plays on in the order found, and no key sorts the few.
    let titles = |app: &App| {
        let (list, at) = app.selected_list();
        (list[at].title.clone(), list[at + 1].title.clone())
    };
    assert_eq!(titles(&app), ("Best song".into(), "Track 1".into()));
    press(&mut app, KeyCode::Char('j'));
    for key in ['O', 'I'] {
        press(&mut app, KeyCode::Char(key));
        let screen = drawn_sized(&mut app, 120, 80);
        assert!(!sorted(&screen), "{key}:\n{screen}");
        assert_eq!(titles(&app), ("Track 1".into(), "Track 2".into()));
    }
    // Nor do they sort the tab, which is out of sight.
    press(&mut app, KeyCode::Tab);
    assert_eq!(drawn_sized(&mut app, 120, 80), tab);
}

#[test]
fn the_stations_found_stand_under_the_songs_and_a_low_window_scrolls_to_them() {
    let mut app = searched(led_by(Kind::Station));
    let screen = drawn_sized(&mut app, 120, 90);
    let line = |text: &str| screen.lines().position(|line| line.contains(text));
    let order = [
        "Best match",
        "Track 4",
        "Stations",
        "Station 1",
        "Best artist",
    ]
    .map(line);
    assert!(
        order[0].is_some() && order.is_sorted(),
        "{order:?}:\n{screen}"
    );
    down_to(&mut app, TopSection::Stations);
    assert_eq!(lit(&app).as_deref(), Some("Station 1"));
    let screen = drawn_sized(&mut app, 100, 30);
    assert!(screen.contains("Station1.test"), "whole:\n{screen}");
}

#[test]
fn the_cursor_shows_at_every_step_down_the_page_however_low_the_window() {
    let _plain = crate::shell::icons::Fixed::at(false);
    for (width, height) in [(80, 24), (100, 30), (140, 50)] {
        let mut app = searched(led_by(Kind::Station));
        // The best match, five songs and a row each of four kinds.
        for step in 0..10 {
            let backend = ratatui::backend::TestBackend::new(width, height);
            let mut terminal = ratatui::Terminal::new(backend).expect("a terminal");
            terminal.draw(|f| draw(f, &mut app)).expect("drawn");
            let buf = terminal.backend().buffer();
            // Past the sidebar, which shades the entry it is on, and from the
            // gutter, where the shade of the first card starts.
            let pane = width - app.last_main_width - 1;
            let shaded = (0..height)
                .flat_map(|y| (pane..width).map(move |x| (x, y)))
                .filter(|&at| buf[at].bg == app.palette.selection)
                .count();
            let screen = geometry::text(buf);
            // A card cut under its cover has a column each side of that.
            assert!(shaded >= 16, "{width}x{height}, step {step}:\n{screen}");
            press(&mut app, KeyCode::Char('j'));
        }
        assert_eq!(top(&app), TopSection::Playlists);
    }
}

#[test]
fn a_window_too_low_for_the_rest_shows_the_best_match_whole() {
    let mut app = searched(led_by(Kind::Album));
    for height in 12..30 {
        let screen = drawn_sized(&mut app, 100, height);
        let drawn = ["Best match", "Album · Daft Punk"].map(|text| screen.contains(text));
        assert_eq!(drawn[0], drawn[1], "{height}\n{screen}");
        assert!(drawn[0] || height < 24, "{height}\n{screen}");
    }
    // And `o` on it, which has nothing more behind it, changes no tab.
    press(&mut app, KeyCode::Char('o'));
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Top));
}

#[test]
fn half_a_screen_down_or_up_top_results_goes_no_further_than_the_next_section() {
    // Tall enough for half a screen to be more rows than there are songs.
    let mut app = searched(led_by(Kind::Album));
    drawn_sized(&mut app, 140, 60);
    let mut half = |letter| {
        let action = super::picks::ctrl(&mut app, letter).expect("half a screen");
        app.update(action);
        top(&app)
    };
    let down = [(); 5].map(|()| half('d'));
    use TopSection::{Albums, Artists, Best, Playlists, Tracks};
    assert_eq!(down, [Tracks, Artists, Albums, Playlists, Playlists]);
    let up = [(); 4].map(|()| half('u'));
    assert_eq!(up, [Albums, Artists, Tracks, Best]);
}
