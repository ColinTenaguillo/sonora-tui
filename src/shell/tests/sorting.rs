//! A track list opens in the sort it was left in, as in Sonora: each
//! playlist its own, every album the one, Tracks and an artist's page one
//! each, kept in the state so a new start opens them the same way.

use super::*;
use crate::domain::sorting::{Column, SortKey, Sorting};
use crate::library::PageKind;

/// A key as the event loop hands it over, through `update`, and what it
/// asks for next.
fn act(app: &mut App, code: KeyCode) {
    if let Some(next) = app.update(Action::Key(KeyEvent::new(code, KeyModifiers::NONE))) {
        app.update(next);
    }
}

/// Open the card under the cursor and let its tracks in, then draw it wide
/// enough for every column.
fn opened(app: &mut App) -> String {
    app.update(Action::ActivateSelection);
    let request = open_request(app);
    app.update(Action::CollectionLoaded {
        request,
        tracks: some_tracks(&["Beta", "Gamma", "Alpha"]),
    });
    drawn_at(app, 140)
}

fn first(app: &App) -> String {
    app.selected_track().expect("a track").title
}

fn by_title() -> Sorting {
    Sorting::new(Column::Title, false)
}

#[test]
fn a_playlist_opens_in_the_sort_it_was_left_in_and_another_in_its_own_order() {
    // #168: a playlist kept newest first had to be sorted again, O after
    // O, every time it was opened.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.state.cards = crate::state::CardLayout::List;
    app.playlists = vec![
        owned_playlist("road", "Road", true),
        owned_playlist("focus", "Focus", true),
    ];
    let screen = opened(&mut app);
    assert!(!screen.contains("TITLE ▲"), "{screen}");
    act(&mut app, KeyCode::Char('O'));
    act(&mut app, KeyCode::Esc);

    let screen = opened(&mut app);
    assert!(screen.contains("TITLE ▲"), "{screen}");
    assert_eq!(first(&app), "Alpha");

    act(&mut app, KeyCode::Esc);
    act(&mut app, KeyCode::Char('j'));
    let screen = opened(&mut app);
    assert!(screen.contains("Focus"), "{screen}");
    assert!(!screen.contains("TITLE ▲"), "{screen}");
    assert_eq!(first(&app), "Beta", "another playlist in its own order");

    // Kept in the state, which a new start reads.
    assert_eq!(
        app.state.sort_of(&SortKey::Playlist("road".into())),
        Some(&by_title())
    );
    let mut restarted = signed_in(sidebar::Section::Playlists);
    restarted.state = app.state.clone();
    restarted.playlists = app.playlists.clone();
    let screen = opened(&mut restarted);
    assert!(screen.contains("TITLE ▲"), "{screen}");
}

#[test]
fn back_in_its_own_order_a_playlist_is_kept_in_it() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.state.cards = crate::state::CardLayout::List;
    app.playlists = vec![owned_playlist("road", "Road", true)];
    app.state
        .keep_sort(SortKey::Playlist("road".into()), Some(by_title()));
    opened(&mut app);
    // On through the columns drawn, then its own order.
    for _ in tracklist::Column::ALL {
        act(&mut app, KeyCode::Char('O'));
        if app.tracklist.sort.is_none() {
            break;
        }
    }
    assert_eq!(app.tracklist.sort, None);
    assert_eq!(app.state.sort_of(&SortKey::Playlist("road".into())), None);
    act(&mut app, KeyCode::Esc);
    opened(&mut app);
    assert_eq!(first(&app), "Beta");
}

#[test]
fn o_on_a_list_its_filter_leaves_empty_keeps_the_sort_it_was_in() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta", "Alpha"]);
    app.state.keep_sort(SortKey::Songs, Some(by_title()));
    drawn_at(&mut app, 140);
    app.update(Action::Tick);
    for code in ['/', 'z', 'z'].map(KeyCode::Char) {
        act(&mut app, code);
    }
    act(&mut app, KeyCode::Enter);
    let screen = drawn_at(&mut app, 140);
    assert!(!screen.contains("Alpha"), "{screen}");
    act(&mut app, KeyCode::Char('O'));
    assert_eq!(app.state.sort_of(&SortKey::Songs), Some(&by_title()));
    act(&mut app, KeyCode::Char('/'));
    act(&mut app, KeyCode::Esc);
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("TITLE ▲"), "{screen}");
}

#[test]
fn every_album_opens_in_the_sort_the_last_was_left_in_and_an_artist_in_its_own() {
    // An album is a page, the artist's shape, but Sonora keeps one sort
    // for every album and another for every artist.
    let mut app = with_albums(2);
    app.state.cards = crate::state::CardLayout::List;
    let open = |app: &mut App, kind| {
        app.update(Action::ActivateSelection);
        let page = crate::library::ArtistPage {
            kind,
            ..an_artist_page()
        };
        app.update(Action::ArtistLoaded {
            request: open_request(app),
            page: Box::new(page),
        });
        let screen = drawn(app);
        screen.find("Aerodynamic") < screen.find("One More Time")
    };
    assert!(!open(&mut app, PageKind::Album), "its own order");
    act(&mut app, KeyCode::Char('O'));
    act(&mut app, KeyCode::Esc);
    act(&mut app, KeyCode::Char('j'));
    assert!(open(&mut app, PageKind::Album), "the next album by title");
    assert_eq!(app.state.sort_of(&SortKey::Album), Some(&by_title()));

    act(&mut app, KeyCode::Esc);
    app.update(Action::GoToSection(sidebar::Section::Profiles));
    app.artists = vec![crate::library::Artist {
        id: "1".into(),
        name: "Daft Punk".into(),
        picture: None,
    }];
    assert!(!open(&mut app, PageKind::Artist), "an artist in its own");
}

/// Tracks, newest first kept for it, drawn first at `width` and then at
/// `then`, the cursor moved down one in between: what is drawn at each,
/// and the track under the cursor at the end.
fn tracks_drawn_at(width: u16, then: u16) -> (String, String, String) {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Old", "New"]);
    app.tracks[0].added = Some("2019-01-01".into());
    app.tracks[1].added = Some("2024-06-01".into());
    let newest = Sorting::new(Column::Added, false);
    app.state.keep_sort(SortKey::Songs, Some(newest));
    let at = |app: &mut App, width| {
        drawn_at(app, width);
        app.update(Action::Tick);
        drawn_at(app, width)
    };
    let first = at(&mut app, width);
    act(&mut app, KeyCode::Char('j'));
    let then = at(&mut app, then);
    (first, then, app.selected_track().expect("a track").title)
}

#[test]
fn a_kept_sort_waits_for_its_column_to_be_drawn() {
    // As O walks only the columns drawn: rows ordered by one the pane
    // has no room for would look scrambled.
    let (narrow, _, _) = tracks_drawn_at(100, 100);
    assert!(!narrow.contains("ADDED"), "{narrow}");
    assert!(
        narrow.find("Old") < narrow.find("New"),
        "in its own order\n{narrow}"
    );
    let (wide, _, _) = tracks_drawn_at(140, 140);
    assert!(wide.contains("ADDED ▼"), "{wide}");
    assert!(wide.find("New") < wide.find("Old"), "{wide}");
}

#[test]
fn a_kept_sort_once_taken_up_stays_as_the_pane_narrows_and_widens() {
    // Taken up again on every frame, a sort went with the column the
    // pane dropped, and the cursor's row with it, and came back when
    // the pane grew: the cursor named another track each time.
    let (wide, narrow, under) = tracks_drawn_at(140, 100);
    assert!(wide.contains("ADDED ▼"), "{wide}");
    assert!(narrow.find("New") < narrow.find("Old"), "{narrow}");
    assert_eq!(under, "Old", "the cursor on the track it was on");
    let (narrow, wide, under) = tracks_drawn_at(100, 140);
    assert!(!narrow.contains("ADDED"), "{narrow}");
    assert!(wide.find("Old") < wide.find("New"), "{wide}");
    assert_eq!(under, "New");
}

#[test]
fn tracks_up_before_its_rows_arrive_takes_up_its_sort_with_them() {
    // Drawn empty, its heading has only TITLE and ARTIST: the sort was
    // settled on those, and the rows came in their own order.
    let mut app = signed_in(sidebar::Section::Tracks);
    let newest = Sorting::new(Column::Added, false);
    app.state.keep_sort(SortKey::Songs, Some(newest));
    drawn_at(&mut app, 140);
    app.update(Action::Tick);
    app.tracks = some_tracks(&["Old", "New"]);
    app.tracks[0].added = Some("2019-01-01".into());
    app.tracks[1].added = Some("2024-06-01".into());
    drawn_at(&mut app, 140);
    app.update(Action::Tick);
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("ADDED ▼"), "{screen}");
    assert!(screen.find("New") < screen.find("Old"), "{screen}");
}

#[test]
fn back_on_an_album_it_is_as_it_was_left_though_another_was_sorted_since() {
    // Every album shares one sort, so one sorted further down the way
    // re-sorted the album gone back to, under its cursor.
    let mut app = with_albums(1);
    let page = |app: &mut App| {
        app.update(Action::ArtistLoaded {
            request: open_request(app),
            page: Box::new(crate::library::ArtistPage {
                kind: PageKind::Album,
                ..an_artist_page()
            }),
        });
        drawn(app);
        app.update(Action::Tick);
    };
    app.update(Action::ActivateSelection);
    page(&mut app);
    // On its second track, then down onto the albums, and into one.
    app.update(Action::TrackNext);
    app.update(Action::TrackNext);
    app.update(Action::ActivateSelection);
    page(&mut app);
    act(&mut app, KeyCode::Char('O'));
    assert_eq!(app.state.sort_of(&SortKey::Album), Some(&by_title()));

    act(&mut app, KeyCode::Esc);
    drawn(&mut app);
    app.update(Action::Tick);
    let page = app.artist.page.as_ref().expect("the first album's page");
    let tracks = tracklist::visible(&page.top_tracks, &app.artist.tracks, &app.favourites.tracks);
    let titles: Vec<_> = tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["One More Time", "Aerodynamic"], "its own order");
    assert_eq!(tracks[app.artist.tracks.selected].title, "Aerodynamic");
}

#[test]
fn tracks_keeps_its_sort_while_another_section_is_up() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta", "Gamma", "Alpha"]);
    drawn_at(&mut app, 140);
    act(&mut app, KeyCode::Char('O'));
    app.update(Action::GoToSection(sidebar::Section::Albums));
    app.update(Action::GoToSection(sidebar::Section::Tracks));
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("TITLE ▲"), "{screen}");
    assert_eq!(first(&app), "Alpha");
}

#[test]
fn an_artist_page_opens_in_the_sort_the_last_was_left_in() {
    let mut app = signed_in(sidebar::Section::Profiles);
    app.state.cards = crate::state::CardLayout::List;
    app.artists = ["Daft Punk", "Air"]
        .iter()
        .enumerate()
        .map(|(id, name)| crate::library::Artist {
            id: id.to_string(),
            name: (*name).into(),
            picture: None,
        })
        .collect();
    let open = |app: &mut App| {
        app.update(Action::ActivateSelection);
        app.update(Action::ArtistLoaded {
            request: open_request(app),
            page: Box::new(an_artist_page()),
        });
        let screen = drawn(app);
        screen.find("Aerodynamic") < screen.find("One More Time")
    };
    assert!(!open(&mut app), "the popular first");
    act(&mut app, KeyCode::Char('O'));
    assert!(drawn(&mut app).find("Aerodynamic") < drawn(&mut app).find("One More Time"));

    act(&mut app, KeyCode::Esc);
    act(&mut app, KeyCode::Char('j'));
    assert!(open(&mut app), "the next artist's tracks by title too");
    assert_eq!(app.state.sort_of(&SortKey::Artist), Some(&by_title()));
}

#[test]
fn a_sort_of_the_search_results_is_not_kept() {
    // Sonora keeps no sort for them: they are a different list each time.
    let mut app = on_search_results_in_tracks();
    act(&mut app, KeyCode::Char('O'));
    assert_eq!(
        app.search.as_ref().expect("search is open").tracks.sort,
        Some(tracklist::Column::Title)
    );
    assert_eq!(app.state, crate::state::State::default());
}

#[test]
fn a_station_keeps_no_sort() {
    // Nor for a station, a different list each time too.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.open = Some(OpenCollection {
        title: "Radio".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Tracks,
        request: app.next_request(),
        target: Some(Collection::Radio(crate::domain::TrackId::from(1))),
        owner: None,
        people: None,
    });
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: some_tracks(&["Beta", "Gamma", "Alpha"]),
    });
    drawn_at(&mut app, 140);
    act(&mut app, KeyCode::Char('O'));
    assert_eq!(app.tracklist.sort, Some(tracklist::Column::Title));
    assert_eq!(app.state, crate::state::State::default());
}

#[test]
fn an_artists_songs_keep_one_sort_for_every_artist() {
    // As Sonora keeps the order of its page of an artist's songs.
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
        tracks: some_tracks(&["Beta", "Gamma", "Alpha"]),
    });
    drawn_at(&mut app, 140);
    act(&mut app, KeyCode::Char('O'));
    assert_eq!(app.state.sort_of(&SortKey::ArtistSongs), Some(&by_title()));
}

#[test]
fn the_sort_is_written_to_the_state_file_as_it_is_made() {
    // Held in memory alone, it was gone at the next start.
    let path = std::env::temp_dir().join(format!("sorting-{}.json", std::process::id()));
    let mut app = signed_in(sidebar::Section::Tracks);
    app.state_path = Some(path.clone());
    app.tracks = some_tracks(&["Beta", "Gamma", "Alpha"]);
    drawn_at(&mut app, 140);
    act(&mut app, KeyCode::Char('O'));
    let written = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    let back: crate::state::State = serde_json::from_str(&written).expect("the state written");
    assert_eq!(back.sort_of(&SortKey::Songs), Some(&by_title()));
}

fn on_search_results_in_tracks() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(some_results())));
    app.search.as_mut().expect("search is open").typing = false;
    app.update(Action::NextSearchTab);
    drawn_at(&mut app, 140);
    app
}
