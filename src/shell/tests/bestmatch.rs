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
    results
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
    ] {
        let mut app = searched(led_by(kind));
        let screen = drawn_sized(&mut app, 120, 70);
        let line = |text: &str| screen.lines().position(|line| line.contains(text));
        let best = line("Best match").expect("the heading");
        let under: Vec<_> = screen.lines().skip(best).take(6).collect();
        let under = under.join("\n");
        assert!(under.contains(name) && under.contains(said), "{screen}");
        // Above the rows, the artists' being the first.
        assert!(Some(best) < line("Artist 1"), "{screen}");
        // The tracks are their tab's own list, and keep theirs.
        let shown = screen.matches(name).count();
        assert_eq!(shown, if kind == Kind::Track { 2 } else { 1 }, "{screen}");
    }
    // Where nothing says which is best, there is no such section.
    let screen = drawn_sized(&mut searched(some_results()), 120, 70);
    assert!(!screen.contains("Best match"), "{screen}");
}

#[test]
fn a_search_opens_on_the_best_match_and_enter_opens_or_plays_it() {
    for (kind, opens) in [
        (Kind::Album, Collection::Album("0".into())),
        (Kind::Artist, Collection::Artist("0".into())),
        (Kind::Playlist, Collection::Playlist("u0".into())),
    ] {
        let mut app = searched(led_by(kind));
        assert_eq!(app.selected_collection(), Some(opens));
        let buf = geometry::draw(120, 70, |f, _, _| draw(f, &mut app));
        let shaded = geometry::text_on(&buf, app.palette.selection);
        assert!(shaded.contains("Best "), "{shaded}");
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
    assert_eq!(walk('j'), on(TopSection::Artists, "Best artist"));
    // The best album is the one above: its row starts with the next.
    assert_eq!(walk('j'), on(TopSection::Albums, "Album 1"));
    assert_eq!(walk('l'), on(TopSection::Albums, "Album 2"));
    assert_eq!(walk('j'), (TopSection::Tracks, None));
    for _ in 0..3 {
        walk('k');
    }
    assert_eq!(walk('k'), on(TopSection::Best, "Best album"));
}

/// A search whose first rows have landed, the best match still unknown.
fn landing() -> (App, Results) {
    let mut app = signed_in(sidebar::Section::Music);
    send_search(&mut app, "daft punk");
    let mut first = led_by(Kind::Album);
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
    assert_eq!(lit(&app).as_deref(), Some("Best artist"), "the first row");
    app.update(whole(results, Kind::Album));
    assert_eq!(
        (top(&app), lit(&app).as_deref()),
        (TopSection::Best, Some("Best album"))
    );

    // On the third album: the first leaves the row for the best match, or
    // the best is an artist's.
    for best in [Kind::Album, Kind::Artist] {
        let (mut app, results) = landing();
        for key in ['j', 'l', 'l'] {
            press(&mut app, KeyCode::Char(key));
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
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&app).as_deref(), Some("Best album"));
    app.update(whole(results, Kind::Album));
    assert_eq!(
        (top(&app), lit(&app).as_deref()),
        (TopSection::Best, Some("Best album"))
    );

    // And in a row that the whole answer empties, it is on the first left.
    let (mut app, mut results) = landing();
    for key in ['j', 'l'] {
        press(&mut app, KeyCode::Char(key));
    }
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
    assert_eq!(top(&app), TopSection::Artists);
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
fn a_best_song_plays_on_in_the_order_its_list_is_sorted_in() {
    let (mut app, mut results) = landing();
    results.best = Some(Kind::Track);
    app.update(Action::SearchLoaded(Box::new(results)));
    let state = app.search.as_mut().expect("the search");
    // Z to A: the best song comes after every other.
    (state.tracks.sort, state.tracks.reversed) = (Some(tracklist::Column::Title), true);
    let (list, at) = app.selected_list();
    assert_eq!((list[at].title.as_str(), at), ("Best song", 5));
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
