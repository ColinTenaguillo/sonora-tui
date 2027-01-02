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
        added: None,
    }];
    assert!(!open(&mut app, PageKind::Artist), "an artist in its own");
}

/// `titles` as songs of their own, each the id of its place.
fn songs(titles: &[&str]) -> Vec<crate::domain::Track> {
    let mut songs = some_tracks(titles);
    for (i, song) in songs.iter_mut().enumerate() {
        song.id = crate::domain::TrackId::from(i as u64);
    }
    songs
}

/// A playlist of `titles` opened and drawn wide, `liked` of them, by their
/// places, having been given their hearts on the days told.
fn playlist_of(titles: &[&str], liked: &[(u64, Option<&str>)]) -> App {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.state.cards = crate::state::CardLayout::List;
    app.playlists = vec![owned_playlist("road", "Road", true)];
    let loved = |(id, day): &(u64, Option<&str>)| {
        (
            vec![crate::domain::TrackId::from(*id)],
            day.map(str::to_owned),
        )
    };
    app.update(Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: Some(liked.iter().map(loved).collect()),
        asked: crate::catalogue::Session::last_asked() + 1,
    });
    open_road(&mut app, titles);
    app
}

fn open_road(app: &mut App, titles: &[&str]) {
    app.update(Action::ActivateSelection);
    let request = open_request(app);
    let tracks = songs(titles);
    app.update(Action::CollectionLoaded { request, tracks });
    settled(app);
}

/// Drawn wide, with the sort kept for the list taken up.
fn settled(app: &mut App) -> String {
    drawn_at(app, 140);
    app.update(Action::Tick);
    drawn_at(app, 140)
}

/// The titles of the open list in the order they stand on screen.
fn rows(app: &App) -> Vec<String> {
    let shown = tracklist::visible(&app.tracks, &app.tracklist, &app.favourites.tracks);
    shown.iter().map(|t| t.title.clone()).collect()
}

/// O until the list is in the order of `column`, or back in its own.
fn sort_by(app: &mut App, column: Column) {
    for _ in Column::ALL {
        act(app, KeyCode::Char('O'));
        if app.tracklist.sort.is_none() || app.tracklist.sort == Some(column) {
            return;
        }
    }
}

const FIVE: [&str; 5] = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"];

#[test]
fn o_puts_a_playlist_in_the_order_its_songs_were_liked_the_last_first() {
    let liked = [
        (1, Some("2021-03-20T13:45:07")),
        (2, None),
        (3, Some("2024-01-02T00:00:00")),
        (4, Some("2021-03-20T13:45:08")),
    ];
    let mut app = playlist_of(&FIVE, &liked);
    sort_by(&mut app, Column::Liked);
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("TITLE · LIKED ▼"), "{screen}");
    // Two liked the same day by the second, and those with no day as they
    // stood, a favourite whose day nobody told among them.
    let last_first = ["Delta", "Epsilon", "Beta", "Alpha", "Gamma"];
    assert_eq!(rows(&app), last_first);
    act(&mut app, KeyCode::Char('I'));
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("TITLE · LIKED ▲"), "{screen}");
    assert_eq!(rows(&app), ["Alpha", "Gamma", "Beta", "Epsilon", "Delta"]);

    // Kept for the playlist, under Sonora's name for it.
    let kept = app.state.sort_of(&SortKey::Playlist("road".into()));
    assert_eq!(kept, Some(&Sorting::new(Column::Liked, true)));
}

#[test]
fn a_shared_playlist_names_who_added_each_song_and_finds_and_groups_them_by_it() {
    let mut app = playlist_of(&FIVE, &[]);
    assert!(!app.tracklist.sortable().contains(&Column::AddedBy));
    let by = [Some("sam"), Some("Alex"), None, Some("Sam"), Some("Alex")];
    for (track, by) in app.tracks.iter_mut().zip(by) {
        track.added = Some("2021-03-20T13:45:07".into());
        track.added_by = by.map(Into::into);
    }
    let screen = drawn_at(&mut app, 140);
    let lines: Vec<&str> = screen.lines().collect();
    let row = lines.iter().position(|line| line.contains("Beta"));
    let row = row.expect("the second song");
    // Under the day, which is on the line of the title.
    let day = lines[row]
        .find("2021-03-20")
        .map(|at| lines[row][..at].chars().count());
    let name = lines[row + 1]
        .find("Alex")
        .map(|at| lines[row + 1][..at].chars().count());
    assert!(day.is_some() && name == day, "{screen}");

    sort_by(&mut app, Column::AddedBy);
    for width in [80, 140] {
        let screen = drawn_at(&mut app, width);
        assert!(screen.contains("TITLE · BY ▲"), "{screen}");
    }
    // Whatever the case, and those nobody is named for first.
    assert_eq!(rows(&app), ["Gamma", "Beta", "Epsilon", "Alpha", "Delta"]);

    app.tracklist.sort = None;
    app.tracklist.filter = "sam".into();
    assert_eq!(rows(&app), ["Alpha", "Delta"]);
    app.tracklist.filter.clear();

    // With no day to name them under, in a column of their own.
    for track in &mut app.tracks {
        track.added = None;
    }
    let screen = drawn_at(&mut app, 140);
    let at = |line: &str, text: &str| line.find(text).map(|at| line[..at].chars().count());
    let head = screen.lines().find_map(|line| at(line, "ADDED BY"));
    let row = screen.lines().find(|line| line.contains("Beta"));
    assert!(head.is_some(), "{screen}");
    assert_eq!(row.and_then(|line| at(line, "Alex")), head, "{screen}");
    let sorts = app.tracklist.sortable();
    assert!(sorts.contains(&Column::AddedBy) && !sorts.contains(&Column::Added));

    // One person's alone has no such order.
    for track in &mut app.tracks {
        track.added_by = Some("Sam".into());
    }
    drawn_at(&mut app, 140);
    assert!(!app.tracklist.sortable().contains(&Column::AddedBy));
}

#[test]
fn a_song_liked_with_its_playlist_in_that_order_goes_on_top_and_the_cursor_stays_on_its_own() {
    let mut app = playlist_of(&FIVE, &[(3, Some("2024-01-02T00:00:00"))]);
    sort_by(&mut app, Column::Liked);
    act(&mut app, KeyCode::Char('j'));
    assert_eq!(app.selected_track().expect("a track").title, "Alpha");
    let track = app.tracks[4].clone();
    app.update(Action::FavouriteChanged {
        track: Box::new(track),
        favourite: true,
    });
    assert_eq!(rows(&app), ["Epsilon", "Delta", "Alpha", "Beta", "Gamma"]);
    assert_eq!(app.selected_track().expect("a track").title, "Alpha");
}

#[test]
fn the_order_songs_were_liked_in_is_offered_only_where_it_says_something() {
    // Nothing liked, or liked on no day known.
    for liked in [&[][..], &[(1, None)][..]] {
        let app = playlist_of(&FIVE, liked);
        assert!(!app.tracklist.sortable().contains(&Column::Liked));
    }
    // The favourites themselves: ADDED is the day each was liked.
    let day = "2024-01-02T00:00:00";
    let mut app = playlist_of(&FIVE, &[(0, Some(day))]);
    assert!(app.tracklist.sortable().contains(&Column::Liked));
    app.tracks.truncate(1);
    app.tracks[0].added = Some(day.into());
    drawn_at(&mut app, 140);
    assert!(!app.tracklist.sortable().contains(&Column::Liked));
}

#[test]
fn a_playlist_kept_in_the_order_it_was_liked_waits_for_the_hearts_to_be_read() {
    // At a start the list can land before they do.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.state.cards = crate::state::CardLayout::List;
    app.playlists = vec![owned_playlist("road", "Road", true)];
    let (key, newest) = (
        SortKey::Playlist("road".into()),
        Sorting::new(Column::Liked, false),
    );
    app.state.keep_sort(key, Some(newest));
    open_road(&mut app, &FIVE);
    assert_eq!(rows(&app), FIVE, "in its own order until then");
    let day = Some("2024-01-02T00:00:00".to_owned());
    app.update(Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: Some(vec![(vec![crate::domain::TrackId::from(3)], day)]),
        asked: crate::catalogue::Session::last_asked() + 1,
    });
    let screen = settled(&mut app);
    assert!(screen.contains("TITLE · LIKED ▼"), "{screen}");
    assert_eq!(rows(&app)[0], "Delta");
}

#[test]
fn a_kept_order_taken_up_once_the_hearts_are_read_leaves_the_cursor_on_its_track() {
    let newest = Sorting::new(Column::Liked, false);
    let liked = |id: crate::domain::TrackId| Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: Some(vec![(vec![id], Some("2024-01-02T00:00:00".to_owned()))]),
        asked: crate::catalogue::Session::last_asked() + 1,
    };
    let mut app = signed_in(sidebar::Section::Playlists);
    app.state.cards = crate::state::CardLayout::List;
    app.playlists = vec![owned_playlist("road", "Road", true)];
    let key = SortKey::Playlist("road".into());
    app.state.keep_sort(key, Some(newest));
    open_road(&mut app, &FIVE);
    act(&mut app, KeyCode::Char('j'));
    app.update(liked(crate::domain::TrackId::from(3)));
    settled(&mut app);
    assert_eq!(rows(&app)[0], "Delta");
    assert_eq!(app.selected_track().expect("a track").title, "Beta");

    // An album's page too.
    let mut app = with_albums(1);
    app.state.keep_sort(SortKey::Album, Some(newest));
    app.update(Action::ActivateSelection);
    let mut page = crate::library::ArtistPage {
        kind: PageKind::Album,
        ..an_artist_page()
    };
    // Two songs, where the sample ones are copies of one.
    page.top_tracks[1].id = crate::domain::TrackId::from(3);
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(page),
    });
    drawn(&mut app);
    app.update(Action::TrackNext);
    let titles = |app: &App| {
        let page = app.artist.page.as_ref().expect("a page");
        let hearts = &app.favourites.tracks;
        let shown = tracklist::visible(&page.top_tracks, &app.artist.tracks, hearts);
        shown.iter().map(|t| t.title.clone()).collect::<Vec<_>>()
    };
    assert_eq!(titles(&app), ["One More Time", "Aerodynamic"]);
    app.update(liked(crate::domain::TrackId::from(3)));
    drawn(&mut app);
    app.update(Action::Tick);
    drawn(&mut app);
    assert_eq!(app.artist.tracks.sort, Some(Column::Liked));
    assert_eq!(titles(&app), ["Aerodynamic", "One More Time"]);
    let on = app.selected_track().expect("a track").title;
    assert_eq!(on, "Aerodynamic");
}

#[test]
fn a_song_liked_in_a_list_nobody_had_liked_from_does_not_reorder_it() {
    // Kept in the order it was liked, every album is, one with no song
    // liked too: its rows are under the cursor by then.
    let mut app = playlist_of(&FIVE, &[]);
    let (key, newest) = (
        SortKey::Playlist("road".into()),
        Sorting::new(Column::Liked, false),
    );
    app.state.keep_sort(key, Some(newest));
    act(&mut app, KeyCode::Esc);
    open_road(&mut app, &FIVE);
    act(&mut app, KeyCode::Char('j'));
    let track = app.tracks[1].clone();
    app.update(Action::FavouriteChanged {
        track: Box::new(track),
        favourite: true,
    });
    settled(&mut app);
    assert_eq!(rows(&app), FIVE);
}

#[test]
fn o_puts_a_playlist_in_a_random_order_that_holds_still_and_i_deals_another() {
    let titles: Vec<String> = (0..40).map(|i| format!("Song {i:02}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut app = playlist_of(&titles, &[]);
    sort_by(&mut app, Column::Random);
    let screen = drawn_at(&mut app, 140);
    let header = screen.lines().find(|l| l.contains("TITLE · RANDOM"));
    let header = header.unwrap_or_else(|| panic!("{screen}"));
    assert!(!header.contains('▲') && !header.contains('▼'), "{header}");
    let dealt = rows(&app);
    assert_ne!(dealt, titles, "one in forty factorial");
    let mut every = dealt.clone();
    every.sort();
    assert_eq!(every, titles, "each once");
    settled(&mut app);
    assert_eq!(rows(&app), dealt, "the same from one frame to the next");

    // Filtered, those left keep the order they were in.
    app.tracklist.filter = "1".into();
    let left = dealt.iter().filter(|t| t.contains('1'));
    assert_eq!(rows(&app), left.cloned().collect::<Vec<_>>());
    app.tracklist.filter.clear();

    act(&mut app, KeyCode::Char('I'));
    let again = rows(&app);
    assert_ne!(again, dealt);
    assert!(!app.tracklist.reversed, "the next column is as O orders it");
    // Opened again it is in another.
    act(&mut app, KeyCode::Esc);
    open_road(&mut app, &titles);
    assert!(drawn_at(&mut app, 140).contains("TITLE · RANDOM"));
    assert_ne!(rows(&app), again);
}

#[test]
fn an_album_can_be_mixed_but_not_an_artists_songs_nor_what_a_search_found() {
    let day = || Some("2024-01-02T00:00:00".to_owned());
    for (kind, offered) in [(PageKind::Album, true), (PageKind::Artist, false)] {
        let mut app = with_albums(1);
        app.update(Action::ActivateSelection);
        let page = crate::library::ArtistPage {
            kind,
            ..an_artist_page()
        };
        let first = page.top_tracks[0].id.clone();
        app.update(Action::ArtistLoaded {
            request: open_request(&app),
            page: Box::new(page),
        });
        app.change_hearts(|hearts| hearts.read_dated(vec![(vec![first], day())], u64::MAX));
        drawn(&mut app);
        let sorts = app.artist.tracks.sortable();
        for column in [Column::Liked, Column::Random] {
            assert_eq!(sorts.contains(&column), offered, "{kind:?} {column:?}");
        }
    }
    let app = on_search_results_in_tracks();
    let found = app.search.as_ref().expect("open").tracks.sortable();
    assert!(found.contains(&Column::Title) && !found.contains(&Column::Random));

    let mut app = playlist_of(&FIVE, &[(0, Some("2024-01-02T00:00:00"))]);
    assert!(app.tracklist.sortable().contains(&Column::Random));
    app.open.as_mut().expect("open").target = Some(Collection::ArtistTracks("7".into()));
    drawn_at(&mut app, 140);
    let sorts = app.tracklist.sortable();
    assert!(!sorts.contains(&Column::Random) && !sorts.contains(&Column::Liked));
}

#[test]
fn a_list_is_put_in_the_order_of_its_genres_where_one_of_its_songs_has_any() {
    let mut app = playlist_of(&["Alpha", "Bravo", "Coco", "Delta"], &[]);
    assert!(!app.tracklist.sortable().contains(&Column::Genre));
    for (track, genres) in [
        (0, &["soul"][..]),
        (1, &["Jazz", "Soul"]),
        (3, &["jazz", "Bop"]),
    ] {
        app.tracks[track].genres = genres.iter().map(|g| (*g).to_owned()).collect();
    }
    drawn_at(&mut app, 140);
    assert!(app.tracklist.sortable().contains(&Column::Genre));
    // All of one genre, it has nothing to order.
    let filed: Vec<_> = app.tracks.iter().map(|t| t.genres.clone()).collect();
    app.tracks
        .iter_mut()
        .for_each(|t| t.genres = vec!["Jazz".to_owned()]);
    drawn_at(&mut app, 140);
    assert!(!app.tracklist.sortable().contains(&Column::Genre));
    let back = app.tracks.iter_mut().zip(filed);
    back.for_each(|(track, genres)| track.genres = genres);
    drawn_at(&mut app, 140);
    sort_by(&mut app, Column::Genre);
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("TITLE · GENRE ▲"), "{screen}");
    // One with none first, then by the first genre and the next, whatever
    // their case.
    assert_eq!(rows(&app), ["Coco", "Delta", "Bravo", "Alpha"]);
    act(&mut app, KeyCode::Char('I'));
    assert_eq!(rows(&app), ["Alpha", "Bravo", "Delta", "Coco"]);
    // Not an artist's songs, as in Sonora.
    app.open.as_mut().expect("open").target = Some(Collection::ArtistTracks("7".into()));
    drawn_at(&mut app, 140);
    assert!(!app.tracklist.sortable().contains(&Column::Genre));
}

#[test]
fn a_heart_given_here_keeps_its_day_until_a_listing_tells_its_own() {
    let a = || crate::domain::TrackId::from("a");
    let day = "2021-03-20T13:45:07";
    let listed = |day: Option<&str>| vec![(vec![a()], day.map(str::to_owned))];
    let asked = || crate::catalogue::Session::last_asked() + 1;
    let mut hearts = Kept::default();
    hearts.mark(a(), true);
    let given = hearts.since(&a()).expect("the day it was given").to_owned();
    assert!(given.as_str() > "2026", "{given}");
    // Not listed yet, then listed with no day, as some services do.
    hearts.read_dated(Vec::new(), asked());
    assert_eq!(hearts.since(&a()), Some(&*given));
    hearts.read_dated(listed(None), asked());
    assert_eq!(hearts.since(&a()), Some(&*given));
    hearts.read_dated(listed(Some(day)), asked());
    assert_eq!(hearts.since(&a()), Some(day));
    // Given anew here while a reading that still has the old one is out.
    let before = asked();
    hearts.mark(a(), false);
    hearts.mark(a(), true);
    let anew = hearts.since(&a()).expect("the day it was given").to_owned();
    hearts.read_dated(listed(Some(day)), before - 1);
    assert_eq!(hearts.since(&a()), Some(&*anew));
    hearts.read_dated(listed(Some(day)), asked());
    assert_eq!(hearts.since(&a()), Some(day));
    // Taken back elsewhere, then here.
    let elsewhere = {
        let mut hearts = hearts.clone();
        hearts.read_dated(Vec::new(), asked());
        hearts
    };
    assert_eq!(elsewhere.since(&a()), None);
    hearts.mark(a(), false);
    assert_eq!(hearts.since(&a()), None);
    hearts.read_dated(Vec::new(), asked());
    // Given again elsewhere, where no day is told.
    hearts.read_dated(listed(None), asked());
    assert!(hearts.contains(&a()));
    assert_eq!(hearts.since(&a()), None, "its day went with it");
}

#[test]
fn a_heart_given_to_a_video_is_its_song_s_too_and_leaves_both_at_once() {
    let [song, video] = ["song", "video"].map(crate::domain::TrackId::from);
    let day = || Some("2024-01-02T00:00:00".to_owned());
    let asked = || crate::catalogue::Session::last_asked() + 1;
    for taken_back in [&song, &video] {
        let mut hearts = Kept::default();
        hearts.mark(video.clone(), true);
        assert!(hearts.contains(&video) && !hearts.contains(&song));
        hearts.read_dated(vec![(vec![song.clone(), video.clone()], day())], asked());
        for id in [&song, &video] {
            assert!(hearts.contains(id), "{id:?}");
            assert_eq!(hearts.since(id), day().as_deref(), "{id:?}");
        }
        hearts.mark(taken_back.clone(), false);
        assert!(!hearts.contains(&song) && !hearts.contains(&video));
        // Given again, the service has that one alone.
        hearts.mark(taken_back.clone(), true);
        hearts.read_dated(vec![(vec![taken_back.clone()], day())], asked());
        assert_eq!(hearts.len(), 1);
        assert!(hearts.contains(taken_back));
    }
    // Taken back before the listing that says what it goes by is in.
    let mut hearts = Kept::default();
    let (both, before) = (vec![(vec![song.clone(), video.clone()], day())], asked());
    hearts.mark(video.clone(), true);
    hearts.mark(video.clone(), false);
    hearts.read_dated(both.clone(), before - 1);
    assert!(hearts.is_empty(), "{:?}", *hearts);
    // And one of the two given since.
    hearts.mark(song.clone(), true);
    hearts.read_dated(both, before - 1);
    assert!(hearts.contains(&song) && !hearts.contains(&video));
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
            added: None,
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
