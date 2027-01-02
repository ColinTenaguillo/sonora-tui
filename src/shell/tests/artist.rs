use super::*;

#[test]
fn an_artist_card_opens_that_artists_page() {
    // It was the one kind of card the app drew with nowhere to go.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: (1).to_string(),
        name: "2Pac".into(),
        picture: None,
        added: None,
    }];
    assert!(matches!(
        app.selected_collection(),
        Some(Collection::Artist(id)) if id == "1"
    ));
}

#[test]
fn opening_an_artist_waits_rather_than_drawing_a_stand_in_photo() {
    // The flash in the report: opening an artist drew a moment of the
    // collection view -- their photo in a banner over an empty track
    // list -- before their page arrived. There is nothing to show yet,
    // so the pane says so instead of standing something in.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: (1).to_string(),
        name: "13 Block".into(),
        picture: Some("https://example.invalid/a.jpg".into()),
        added: None,
    }];
    app.update(Action::ActivateSelection);

    assert_eq!(
        app.showing(),
        Showing::Loading,
        "the page has not arrived, so neither shape is drawn"
    );

    // And when it does, the artist page takes the pane.
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            name: "13 Block".into(),
            ..Default::default()
        }),
    });
    assert_eq!(app.showing(), Showing::Artist, "the page took the pane");
}

#[test]
fn opening_an_artist_never_asks_for_a_square_photo() {
    // Reported as a flash from round to square and back. Opening an
    // artist shows a moment of the collection view before their page
    // arrives, and that view drew every banner cover square -- so the
    // avatar that was round in the grid turned square, then round again
    // when the page landed. The shape follows the card that was opened.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: (1).to_string(),
        name: "13 Block".into(),
        picture: Some("https://example.invalid/a.jpg".into()),
        added: None,
    }];
    app.update(Action::ActivateSelection);

    let open = app.open.as_ref().expect("the artist opened");
    assert!(
        open.round_cover,
        "the card was a round avatar, so what it opened into is one too"
    );

    // The shape the banner asks for, which is what the terminal draws.
    let asked = std::cell::RefCell::new(Vec::new());
    let banner = tracklist::Banner {
        title: &open.title,
        subtitle: &open.subtitle,
        detail: &open.detail,
        cover: open.cover.as_deref(),
        round: open.round_cover,
        liked: false,
    };
    let state = tracklist::TrackListState::default();
    let favourites = crate::shell::Kept::default();
    geometry::draw(120, 30, |f, area, palette| {
        tracklist::render(
            f,
            area,
            palette,
            tracklist::TrackList {
                labels: tracklist::Labels::TRACKS,
                tracks: &[],
                state: &state,
                focused: true,
                playing: None,
                tier: nowplaying::Tier::Low,
                banner: Some(banner),
                chrome: tracklist::Chrome::Full,
                filtering: false,
                favourites: &favourites,
            },
            |_f, _a, url, shape| {
                asked.borrow_mut().push((url.to_string(), shape));
                false
            },
        )
    });

    let shapes = asked.borrow();
    assert!(
        !shapes.is_empty(),
        "the banner asked for no cover at all, so nothing was checked"
    );
    assert!(
        shapes.iter().all(|(_, s)| *s == artwork::Shape::Round),
        "an artist's photo is round wherever it is drawn, got {shapes:?}"
    );
}

#[test]
fn j_and_k_scroll_an_open_bio_that_runs_past_the_pane() {
    // A blurb TIDAL writes can run to a page and a half, and the pane
    // drew the first screen of it with no way to the rest.
    let mut app = with_artist_open();
    // j and k come back as actions, as from the event loop.
    let press = |app: &mut App, code: KeyCode| {
        if let Some(action) = key(app, code) {
            app.update(action);
        }
    };
    {
        let page = app.artist.page.as_mut().unwrap();
        page.picture = Some("pic".into());
        page.bio = Some(
            (0..600)
                .map(|i| format!("w{i}"))
                .collect::<Vec<_>>()
                .join(" ")
                .into(),
        );
    }
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(130, 40)).unwrap();
    let text = |t: &ratatui::Terminal<ratatui::backend::TestBackend>| {
        t.backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<String>()
    };
    key(&mut app, KeyCode::Char('b'));
    assert!(app.artist.bio_open);
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    assert!(
        text(&terminal).contains("w0 "),
        "the bio starts at its first line"
    );
    let most = artistview::bio_overflow(
        app.artist.page.as_ref().unwrap(),
        app.last_main_width,
        app.last_main_height,
    );
    assert!(most > 0, "the bio runs past the pane");

    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.artist.bio_scroll, 1);
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    assert!(
        !text(&terminal).contains("w0 "),
        "the first line scrolled off"
    );
    assert!(app.artist.page.is_some(), "the page is still up");

    for _ in 0..1000 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(app.artist.bio_scroll, most, "no further than the last line");
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    assert!(
        text(&terminal).contains("w599"),
        "the last line is on screen"
    );
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.artist.bio_scroll, most - 1);

    // Closed and opened again, it starts from the top.
    key(&mut app, KeyCode::Char('b'));
    key(&mut app, KeyCode::Char('b'));
    assert_eq!(app.artist.bio_scroll, 0);
}

#[test]
fn esc_closes_an_open_bio_before_leaving_the_artist() {
    // The blurb is drawn over the page rather than pushed as a view, so
    // escape used to pop the page from under it: a reader who pressed
    // the key everything else answers with "back" landed two views
    // away, on whatever the artist was opened from.
    for code in [KeyCode::Esc, KeyCode::Char('[')] {
        let mut app = with_a_bio_to_open();
        let depth = app.back.len();
        key(&mut app, KeyCode::Char('b'));
        assert!(app.artist.bio_open, "b opens the bio");

        assert!(
            key(&mut app, code).is_none(),
            "{code:?} is spent on the bio"
        );
        assert!(!app.artist.bio_open, "{code:?} closed the bio");
        assert!(
            app.artist.page.is_some(),
            "{code:?} left the artist's page up"
        );
        assert_eq!(app.back.len(), depth, "{code:?} popped nothing");

        // With the bio closed, the same key leaves the page as before.
        assert!(matches!(key(&mut app, code), Some(Action::GoBack)));
    }
}

#[test]
fn b_opens_the_bio_of_an_artist_with_no_picture_too() {
    // Drawn beside a picture alone, it left the page as it was, and took
    // j, k and enter from it.
    let mut app = with_a_bio_to_open();
    let lines: Vec<String> = (1..=60).map(|n| format!("Line {n}.")).collect();
    let artist = app.artist.page.as_mut().unwrap();
    assert!(artist.picture.is_none());
    artist.bio = Some(lines.join("\n").into());
    let page = drawn(&mut app);
    press(&mut app, KeyCode::Char('b'));
    let text = drawn(&mut app);
    assert!(
        text.contains("Daft Punk") && text.contains("Line 1."),
        "{text}"
    );
    assert!(text.contains("j/k to scroll, b to close"), "{text}");
    assert!(!text.contains("One More Time"), "{text}");
    for _ in 0..60 {
        press(&mut app, KeyCode::Char('j'));
    }
    let text = drawn(&mut app);
    assert!(text.contains("Line 60."), "{text}");
    press(&mut app, KeyCode::Char('b'));
    assert_eq!(drawn(&mut app), page);
}

#[test]
fn an_open_bio_keeps_enter_and_o_from_the_page_it_covers() {
    let mut app = with_a_bio_to_open();
    let keys = [KeyCode::Enter, KeyCode::Char('o')];
    for code in keys {
        assert!(key(&mut app, code).is_some(), "{code:?} works the page");
    }
    key(&mut app, KeyCode::Char('b'));
    for code in keys {
        let asked = key(&mut app, code);
        assert!(asked.is_none(), "{code:?}: {asked:?}");
    }
    assert!(app.artist.bio_open);
}

#[test]
fn an_artists_page_is_drawn_over_the_view_behind_it() {
    let mut app = with_artist_open();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 40)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(&terminal.backend().buffer().clone());

    assert!(text.contains("Daft Punk"), "the artist's name:\n{text}");
    assert!(text.contains("One More Time"), "their top tracks:\n{text}");
    assert!(text.contains("Album 0"), "their albums:\n{text}");
}

#[test]
fn see_all_over_an_artists_tracks_opens_every_song_of_theirs_where_there_are_more() {
    let heading = |app: &mut App| {
        let shown = drawn(app);
        let row = shown.lines().find(|row| row.contains("Top Tracks"));
        row.unwrap_or_else(|| panic!("no heading\n{shown}"))
            .to_owned()
    };
    let mut app = with_artist_open();
    assert!(heading(&mut app).contains("See all"));
    app.update(Action::SeeAll);
    let open = app.open.as_ref().expect("their songs");
    let theirs = Collection::ArtistTracks(an_artist_page().id);
    assert_eq!(open.target, Some(theirs));
    assert_eq!(open.title, "Daft Punk — Tracks");

    // Every song of theirs is on the page: nothing is behind the heading,
    // and nothing opens.
    let mut app = with_artist_open();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            more_tracks: false,
            ..an_artist_page()
        }),
    });
    assert!(!heading(&mut app).contains("See all"));
    app.update(Action::SeeAll);
    assert_eq!(app.open.as_ref().expect("their page").target, None);
    assert!(app.artist.page.is_some(), "their page is still up");

    // A page of their singles read since can bring more songs than the
    // page lists: the heading then leads to them.
    let request = open_request(&app);
    let page = an_artist_page();
    let records = crate::catalogue::Discography {
        albums: page.albums,
        singles: page.singles,
        more: false,
        more_tracks: true,
    };
    app.update(Action::SinglesRead { request, records });
    assert!(heading(&mut app).contains("See all"));
}

#[test]
fn the_artists_like_one_fill_their_page_when_they_come_wherever_it_is_held() {
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: "ar-1".into(),
        name: "Miles Davis".into(),
        picture: None,
        added: None,
    }];
    app.update(Action::ActivateSelection);
    let request = open_request(&app);
    app.update(Action::ArtistLoaded {
        request,
        page: Box::new(crate::library::ArtistPage {
            similar: Vec::new(),
            ..an_artist_page()
        }),
    });
    let similar_to = |request| Action::SimilarArtistsRead {
        request,
        artists: vec![crate::library::Artist {
            id: "ar-9".into(),
            name: "John Coltrane".into(),
            picture: None,
            added: None,
        }],
    };
    let shown = |app: &mut App| {
        let screen = drawn_sized(app, 120, 80);
        screen.contains("Fans Also Like") && screen.contains("John Coltrane")
    };
    app.update(similar_to(RequestId(request.0 + 1)));
    assert!(!shown(&mut app), "those of another view");
    // Gone back from, the page takes them where it is held.
    press(&mut app, KeyCode::Char('['));
    assert!(app.artist.page.is_none(), "back on the list");
    app.update(similar_to(request));
    press(&mut app, KeyCode::Char(']'));
    assert!(shown(&mut app), "{}", drawn_sized(&mut app, 120, 80));
}

#[test]
fn a_similar_artist_opens_their_own_page() {
    let mut app = with_artist_open();
    app.artist.section = artistview::Section::Similar.index();
    assert!(matches!(
        app.selected_collection(),
        Some(Collection::Artist(id)) if id == "100"
    ));
}

#[test]
fn a_playlist_the_artist_put_together_opens_from_their_page() {
    let mut app = with_artist_open();
    let mut list = crate::library::Playlist::sample("Tour warm-up", 12);
    list.uuid = "pl-9".into();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            playlists: vec![list],
            ..an_artist_page()
        }),
    });
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 60)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(terminal.backend().buffer());
    assert!(text.contains("Tour warm-up"), "{text}");
    // Down from the tracks: the albums, then the playlists.
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Enter);
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert!(
        matches!(&opened, Some(Collection::Playlist(id)) if id == "pl-9"),
        "{opened:?}"
    );
}

/// The page of an artist whose service hands their singles out a page at
/// a time: an album and an EP older than every single come with the page,
/// then a page of singles for each of `pages`, of that many, the newest
/// first. With none, the service has no such pages.
async fn a_paged_artists_page(pages: &[usize]) -> crate::library::ArtistPage {
    use music::ReleaseType::{Album, Ep, Single};
    let record = |name: String, release_type, year: usize| music::Album {
        id: music::ItemId::provider(name.as_str()),
        name,
        release_type,
        release_date: music::ReleaseDate::parse(&format!("{year}-01-01")),
        ..Default::default()
    };
    let single = |n: usize| record(format!("Single {n}"), Single, 2090 - n);
    let mut numbered = 0..;
    let mut page = |of: &usize| numbered.by_ref().take(*of).map(single).collect();
    let overview = vec![
        record("Long player".into(), Album, 2000),
        record("Old EP".into(), Ep, 1990),
    ];
    let paged =
        (!pages.is_empty()).then(|| ("paged".into(), pages.iter().map(&mut page).collect()));
    let shelf = crate::catalogue::Shelf {
        tracks: [("paged".into(), Vec::new())].into(),
        overviews: [("paged".into(), overview)].into(),
        singles: paged.into_iter().collect(),
        ..Default::default()
    };
    let session = crate::catalogue::Session::sample_with(std::sync::Arc::new(shelf));
    session.artist_page("paged").await.expect("a page")
}

/// What `asked` leads to, down to the last action: each page of singles
/// asked for is read and handed back, as the loop does. In more turns
/// than any artist here has pages, so that a read that never ends fails
/// a test instead of hanging it.
async fn read_through(app: &mut App, mut asked: Option<Action>) {
    for _ in 0..20 {
        let Some(action) = asked else {
            return;
        };
        asked = match action {
            Action::ReadSingles { request, feed } => {
                let (records, _) = feed.next().await;
                app.update(Action::SinglesRead { request, records })
            }
            other => app.update(other),
        };
    }
    panic!("still asking: {asked:?}");
}

/// The page of singles the clock's turn asks for, when it asks for one.
fn singles_asked(app: &mut App) -> Option<Action> {
    let asked = app.update(Action::Tick);
    asked.filter(|action| matches!(action, Action::ReadSingles { .. }))
}

/// The EPs and singles the artist's page on screen holds.
fn singles_held(app: &App) -> Vec<&str> {
    let page = app.artist.page.as_ref().expect("an artist's page");
    page.singles.iter().map(|s| s.title.as_str()).collect()
}

/// An artist's page open on the first page of their singles.
async fn with_paged_singles(pages: &[usize]) -> App {
    let mut app = with_artist_open();
    let first = app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(a_paged_artists_page(pages).await),
    });
    read_through(&mut app, first).await;
    app
}

#[tokio::test]
async fn an_artists_singles_are_read_a_page_at_a_time_as_the_cursor_nears_the_last_held() {
    let mut app = with_artist_open();
    let first = app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(a_paged_artists_page(&[30, 30]).await),
    });
    // The first page is asked for as the artist's lands, and one page at
    // a time: none while that one is read.
    assert!(
        matches!(first, Some(Action::ReadSingles { .. })),
        "{first:?}"
    );
    assert_eq!(singles_held(&app), ["Old EP"]);
    assert!(singles_asked(&mut app).is_none());
    read_through(&mut app, first).await;
    // The EP waits for the pages that may hold a single older than it.
    assert_eq!(singles_held(&app).len(), 30);
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 40)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(terminal.backend().buffer());
    assert!(
        text.contains("Single 0") && !text.contains("Old EP"),
        "{text}"
    );

    // From the album down to the EPs and singles, and along them: nothing
    // is asked for until the cursor is twelve cards from the last.
    assert!(singles_asked(&mut app).is_none(), "on the first card");
    press(&mut app, KeyCode::Char('j'));
    for _ in 0..17 {
        press(&mut app, KeyCode::Char('l'));
    }
    assert!(singles_asked(&mut app).is_none(), "thirteen from the last");
    press(&mut app, KeyCode::Char('l'));
    let second = singles_asked(&mut app);
    assert!(second.is_some(), "twelve from the last");
    read_through(&mut app, second).await;
    assert_eq!(singles_held(&app).len(), 60);
    let lit = |app: &App| app.selected_card().map(|card| card.title);
    assert_eq!(lit(&app).as_deref(), Some("Single 18"), "still the one lit");

    // Past the last page the EP is listed, and nothing is left to ask for.
    for _ in 0..30 {
        press(&mut app, KeyCode::Char('l'));
    }
    let last = singles_asked(&mut app);
    assert!(last.is_some(), "twelve from the last again");
    read_through(&mut app, last).await;
    assert_eq!(singles_held(&app).len(), 61);
    assert_eq!(singles_held(&app).last(), Some(&"Old EP"));
    assert_eq!(lit(&app).as_deref(), Some("Single 48"));
    assert!(singles_asked(&mut app).is_none(), "every page is read");
}

#[tokio::test]
async fn few_singles_are_read_to_the_last_page_with_the_cursor_anywhere() {
    // Five singles leave the cursor within twelve cards of the last
    // wherever it is: the read that finds no page after them follows
    // theirs at once, and the EP held back for it is listed.
    let app = with_paged_singles(&[5]).await;
    let held = singles_held(&app);
    assert_eq!(held.len(), 6, "{held:?}");
    assert_eq!(held.last(), Some(&"Old EP"));
}

#[tokio::test]
async fn a_page_with_no_more_singles_to_read_asks_for_none() {
    // A service with no such pages is asked once, and answers the page
    // as it is.
    let mut app = with_paged_singles(&[]).await;
    assert_eq!(singles_held(&app), ["Old EP"]);
    let page = app.artist.page.as_ref().expect("an artist's page");
    assert!(page.releases.is_none() && page.albums.len() == 1);
    assert!(singles_asked(&mut app).is_none());
    // A page that came with nothing to read on asks for nothing at all.
    let mut app = with_artist_open();
    let asked = app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(an_artist_page()),
    });
    assert!(asked.is_none(), "{asked:?}");
    assert!(singles_asked(&mut app).is_none());
}

#[tokio::test]
async fn an_artists_page_landing_again_asks_for_its_singles_again() {
    // A read asked for by the page before it may never be answered.
    let mut app = with_artist_open();
    for _ in 0..2 {
        let asked = app.update(Action::ArtistLoaded {
            request: open_request(&app),
            page: Box::new(a_paged_artists_page(&[30, 30]).await),
        });
        assert!(
            matches!(asked, Some(Action::ReadSingles { .. })),
            "{asked:?}"
        );
    }
}

#[tokio::test]
async fn an_artists_singles_opened_whole_read_on_as_the_cursor_nears_the_last_card() {
    let mut app = with_paged_singles(&[30, 30]).await;
    let request = open_request(&app);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('o'));
    assert_eq!(app.open_cards.len(), 30);
    for _ in 0..17 {
        press(&mut app, KeyCode::Char('l'));
    }
    assert!(singles_asked(&mut app).is_none(), "thirteen from the last");
    press(&mut app, KeyCode::Char('l'));
    // Asked for the page the grid was opened from.
    let second = singles_asked(&mut app);
    assert!(
        matches!(&second, Some(Action::ReadSingles { request: of, .. }) if *of == request),
        "{second:?}"
    );
    read_through(&mut app, second).await;
    assert_eq!(app.open_cards.len(), 60);
    let lit = app.selected_card().map(|card| card.title);
    assert_eq!(lit.as_deref(), Some("Single 18"), "still the one lit");
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 40)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(terminal.backend().buffer());
    assert!(text.contains("Single 18"), "{text}");
    // Back on the page, its row holds them too.
    press(&mut app, KeyCode::Esc);
    assert_eq!(singles_held(&app).len(), 60);
}

#[tokio::test]
async fn singles_read_while_their_grid_is_left_are_in_it_on_the_way_back() {
    let mut app = with_paged_singles(&[30, 30]).await;
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('o'));
    for _ in 0..18 {
        press(&mut app, KeyCode::Char('l'));
    }
    let second = singles_asked(&mut app);
    assert!(second.is_some());
    // The single lit is opened before the page asked for is read.
    press(&mut app, KeyCode::Enter);
    assert!(app.open_cards.is_empty(), "the single's own view");
    read_through(&mut app, second).await;
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.open_cards.len(), 60);
    let lit = app.selected_card().map(|card| card.title);
    assert_eq!(lit.as_deref(), Some("Single 18"), "still the one lit");
    // Another row opened whole is no place to read the singles on from.
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Char('o'));
    assert_eq!(app.open_cards.len(), 1, "the albums");
    assert!(singles_asked(&mut app).is_none());
}

#[tokio::test]
async fn a_single_opened_from_its_row_is_not_taken_for_the_row_opened_whole() {
    let mut app = with_paged_singles(&[30, 30]).await;
    press(&mut app, KeyCode::Char('j'));
    for _ in 0..18 {
        press(&mut app, KeyCode::Char('l'));
    }
    let second = singles_asked(&mut app);
    assert!(second.is_some());
    // The page read lands under the single's own view: it stays that
    // view, and asks for no page of its own.
    press(&mut app, KeyCode::Enter);
    read_through(&mut app, second).await;
    assert!(app.open_cards.is_empty());
    assert!(singles_asked(&mut app).is_none());
    press(&mut app, KeyCode::Esc);
    assert_eq!(singles_held(&app).len(), 60);
}

#[tokio::test]
async fn a_grid_of_singles_reads_on_from_the_cards_its_filter_keeps() {
    let mut app = with_paged_singles(&[30, 30]).await;
    let request = open_request(&app);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('o'));
    // Eleven of the thirty cards are kept: the first is near the last.
    app.open_grid.filter = "Single 2".into();
    let second = singles_asked(&mut app);
    assert!(second.is_some(), "{:?}", app.open_cards.len());
    // A page that leaves no EP or single to list leaves the grid its
    // cards, and the albums it brings are the page's.
    let album = |title: &str| crate::library::Album {
        id: title.into(),
        title: title.into(),
        ..an_artist_page().albums.remove(0)
    };
    let records = crate::catalogue::Discography {
        albums: vec![album("Brought"), album("Long player")],
        singles: Vec::new(),
        more: true,
        more_tracks: false,
    };
    app.update(Action::SinglesRead { request, records });
    assert_eq!(app.open_cards.len(), 30);
    press(&mut app, KeyCode::Esc);
    let page = app.artist.page.as_ref().expect("an artist's page");
    let albums: Vec<_> = page.albums.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(albums, ["Brought", "Long player"]);
}

#[tokio::test]
async fn a_grid_of_singles_stays_on_its_card_when_a_page_goes_above_it() {
    let mut app = with_paged_singles(&[30, 30]).await;
    let request = open_request(&app);
    let page = app.artist.page.clone().expect("an artist's page");
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('o'));
    press(&mut app, KeyCode::Char('l'));
    let lit = |app: &App| app.selected_card().map(|card| card.title);
    assert_eq!(lit(&app).as_deref(), Some("Single 1"));
    // A single put out since the first page was read comes with the next.
    let newer = crate::library::Album {
        id: "newer".into(),
        title: "Newer".into(),
        ..page.singles[0].clone()
    };
    let records = crate::catalogue::Discography {
        albums: page.albums,
        singles: [vec![newer], page.singles].concat(),
        more: true,
        more_tracks: false,
    };
    app.update(Action::SinglesRead { request, records });
    assert_eq!(app.open_cards.len(), 31);
    assert_eq!(lit(&app).as_deref(), Some("Single 1"), "still the one lit");
}

#[tokio::test]
async fn another_row_opened_whole_before_the_singles_land_is_not_taken_for_theirs() {
    // With no track, album or EP, the playlists are the row lit as the
    // page lands, and the EPs and singles once their first page is read.
    let mut app = with_artist_open();
    let mut list = crate::library::Playlist::sample("Tour warm-up", 12);
    list.uuid = "pl-9".into();
    let first = app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            albums: Vec::new(),
            singles: Vec::new(),
            playlists: vec![list],
            ..a_paged_artists_page(&[30]).await
        }),
    });
    let Some(Action::ReadSingles { request, feed }) = first else {
        panic!("{first:?}");
    };
    press(&mut app, KeyCode::Char('o'));
    let (mut records, _) = feed.next().await;
    records.albums.clear();
    app.update(Action::SinglesRead { request, records });
    let cards: Vec<_> = app.open_cards.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(cards, ["Tour warm-up"]);
    assert!(singles_asked(&mut app).is_none());
    // The page left is on the row opened, not on the one that landed.
    press(&mut app, KeyCode::Esc);
    assert_eq!(singles_held(&app).len(), 30);
    assert_eq!(app.artist.lit(), Some(artistview::Section::Playlists));
}

#[tokio::test]
async fn singles_read_for_a_page_gone_back_from_are_on_it_on_the_way_forward() {
    // Opened from the artists, so that going back leaves a view to
    // come forward to.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: "paged".into(),
        name: "Paged".into(),
        picture: None,
        added: None,
    }];
    app.update(Action::ActivateSelection);
    let first = app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(a_paged_artists_page(&[30, 30]).await),
    });
    press(&mut app, KeyCode::Char('['));
    assert!(app.artist.page.is_none(), "back on the artists");
    read_through(&mut app, first).await;
    press(&mut app, KeyCode::Char(']'));
    assert_eq!(singles_held(&app).len(), 30);
    // Its read is over: the next page is asked for from there.
    press(&mut app, KeyCode::Char('j'));
    for _ in 0..18 {
        press(&mut app, KeyCode::Char('l'));
    }
    assert!(singles_asked(&mut app).is_some());
}

#[test]
fn a_page_without_tracks_opens_on_its_first_card() {
    // A page starts on its tracks, and a service may have none to give of
    // an artist: no card was lit, and Enter did nothing until j or k.
    let mut app = with_artist_open();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            top_tracks: Vec::new(),
            ..an_artist_page()
        }),
    });
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 40)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let buf = terminal.backend().buffer();
    let lit = |card: &str| {
        let at = geometry::find(buf, card).unwrap_or_else(|| panic!("{card} is drawn"));
        buf[(at.start, at.row)].bg == app.palette.selection
    };
    assert!(lit("Album 0"), "{}", geometry::text(buf));
    assert!(!lit("Album 1") && !lit("Similar 0"));
    press(&mut app, KeyCode::Enter);
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert!(
        matches!(&opened, Some(Collection::Album(id)) if id == "0"),
        "{opened:?}"
    );
}

#[test]
fn opening_another_artist_clears_the_last_ones_page() {
    // Left behind, it would show under the new artist's name until
    // their own reply arrived.
    let mut app = with_artist_open();
    app.artist.section = artistview::Section::Albums.index();
    app.update(Action::ActivateSelection);
    assert!(app.artist.page.is_none(), "the old page is gone");
    assert_eq!(app.artist.section, 0, "and its selection with it");
}

#[test]
fn a_page_for_an_artist_the_user_has_left_is_dropped() {
    let mut app = with_artist_open();
    let mut other = an_artist_page();
    other.name = "Someone Else".into();
    // A request the view on screen is not waiting on.
    let left = RequestId(open_request(&app).0 + 1);
    app.update(Action::ArtistLoaded {
        request: left,
        page: Box::new(other),
    });
    assert_eq!(
        app.artist.page.as_ref().map(|p| p.name.as_str()),
        Some("Daft Punk"),
        "not shown under the wrong heading"
    );
}

#[test]
fn opening_an_album_or_artist_takes_the_pane_so_the_reply_lands() {
    // Reported: `c` and `a` did nothing, from every list. The log said
    // why -- "dropping tracks for ..., no longer open": the reply is
    // only accepted for the title that is open, and nothing had opened
    // one. Every album and artist a key asked for came back and was
    // thrown away.
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = crate::domain::Track {
        id: crate::domain::TrackId::from(1),
        album: "The Record".into(),
        album_id: Some("77".into()),
        artist: "Someone, Else".into(),
        artists: vec![crate::domain::Credit {
            id: "88".into(),
            name: "Someone".into(),
        }],
        ..crate::domain::Track::sample("Song", "Someone", std::time::Duration::from_secs(1))
    };
    app.tracks = vec![track.clone()];

    let open = key(&mut app, KeyCode::Char('c')).expect("c opens the album");
    assert!(matches!(open, Action::OpenTrackAlbum));
    app.update(open);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("The Record"),
        "the album is what is open, so its tracks are accepted"
    );
    // The loop fetches what the open names; a wait with nothing to fetch
    // was a pane stuck on loading until escape.
    assert_eq!(
        app.open.as_ref().and_then(|o| o.target.clone()),
        Some(Collection::Album("77".into())),
        "and the open names the album to fetch"
    );
    assert_eq!(
        app.showing(),
        Showing::Loading,
        "and the pane says it is on its way"
    );
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: vec![crate::domain::Track::sample(
            "1",
            "x",
            std::time::Duration::from_secs(1),
        )],
    });
    assert_eq!(app.showing(), Showing::Tracks, "the reply landed");
    assert_eq!(app.tracks.len(), 1);

    // Back to the list, and the artist the same way -- headed by the
    // first credited name, which is the page the reply is named for.
    // The section fetches its list again on the way back; here it is
    // put back by hand.
    app.update(Action::GoBack);
    app.tracks = vec![track.clone()];
    let open = key(&mut app, KeyCode::Char('a')).expect("a opens the artist");
    app.update(open);
    let open = app.open.as_ref().expect("an artist is open");
    assert_eq!(open.title, "Someone");
    assert!(open.round_cover, "an artist's picture is round");
    assert_eq!(
        open.target,
        Some(Collection::Artist("88".into())),
        "and the open names the artist to fetch"
    );

    // When the row carries no id, the pane is taken as the fetch is
    // asked for, under the name the row knows -- and what the fetch
    // hands back renames the wait rather than opening a second view.
    app.update(Action::GoBack);
    app.tracks = vec![track.clone()];
    app.update(Action::FetchTrackAlbum(crate::domain::TrackId::from(1)));
    assert_eq!(
        app.showing(),
        Showing::Loading,
        "waiting from the first key"
    );
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("The Record")
    );
    assert_eq!(
        app.open.as_ref().and_then(|o| o.target.clone()),
        Some(Collection::TrackAlbum(crate::domain::TrackId::from(1))),
        "the wait names the track to look up, which is what the loop fetches"
    );
    let depth = app.back.len();
    app.update(Action::OpenTarget {
        request: open_request(&app),
        target: Collection::Album("5".into()),
        title: "Fetched".into(),
        subtitle: "By".into(),
        cover: None,
    });
    let open = app.open.as_ref().expect("still open");
    assert_eq!(
        (open.title.as_str(), open.subtitle.as_str()),
        ("Fetched", "By")
    );
    assert_eq!(app.back.len(), depth, "renamed, not stacked");

    // Left before the track came back: the reply is dropped, as any
    // other late reply is.
    app.update(Action::GoBack);
    assert!(app.open.is_none());
    app.update(Action::OpenTarget {
        request: RequestId(0),
        target: Collection::Album("6".into()),
        title: "Late".into(),
        subtitle: String::new(),
        cover: None,
    });
    assert!(app.open.is_none(), "nothing was waiting for it");

    // A wait for another track, opened since, is not it either: the
    // lookup is a reply like any other, and names the request it answers.
    app.tracks = vec![track.clone()];
    app.update(Action::FetchTrackAlbum(crate::domain::TrackId::from(1)));
    let first = open_request(&app);
    app.update(Action::GoBack);
    app.tracks = vec![track.clone()];
    app.update(Action::FetchTrackArtist(crate::domain::TrackId::from(1)));
    app.update(Action::OpenTarget {
        request: first,
        target: Collection::Album("6".into()),
        title: "Late".into(),
        subtitle: String::new(),
        cover: None,
    });
    let open = app.open.as_ref().expect("the artist wait is still up");
    assert_eq!(open.title, "Someone", "and the late album did not take it");
    assert_eq!(
        open.target,
        Some(Collection::TrackArtist(crate::domain::TrackId::from(1)))
    );
}

#[test]
fn an_album_in_the_favourites_opens_with_its_heart() {
    // The album's page is built from its detail, which never says whether
    // it is a favourite, so the header drew no heart on an album opened
    // from the Albums section itself. The ids fetched at sign-in know.
    let mut app = signed_in(sidebar::Section::Albums);
    app.favourites.albums.read(["20556792".into()], 0);
    app.open = Some(OpenCollection {
        title: "good kid".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Albums,
        request: RequestId::default(),
        target: Some(Collection::Album("20556792".into())),
        owner: None,
        people: None,
    });
    let mut page = an_artist_page();
    page.kind = crate::library::PageKind::Album;
    page.id = "20556792".into();
    page.name = "good kid".into();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(page),
    });
    let heading = heading(&mut app, "good kid");
    assert!(heading.contains(icons::favourite()), "{heading}");
}

/// The heading of the page on screen, the line that names `name`.
fn heading(app: &mut App, name: &str) -> String {
    let text = drawn(app);
    let line = text.lines().find(|line| line.contains(name));
    line.unwrap_or_default().to_owned()
}

#[test]
fn an_artist_the_account_follows_opens_with_its_heart() {
    // An artist's page does not say whether the account follows them
    // either: read as not followed, opening it would take the heart off,
    // and `F` there would follow again.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
        artists: Some(vec![("42".into(), None)]),
        ..Default::default()
    }));
    app.open = Some(OpenCollection {
        title: "Daft Punk".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Profiles,
        request: RequestId::default(),
        target: Some(Collection::Artist("42".into())),
        owner: None,
        people: None,
    });
    let mut page = an_artist_page();
    page.id = "42".into();
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(page),
    });
    assert!(drawn(&mut app).contains("following"), "the header says so");
    assert!(
        app.is_favourite(&Favourable::Artist("42".into())),
        "and F unfollows"
    );

    // Unfollowed on another device, read with the page open: the header
    // says what F now does.
    app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
        artists: Some(Vec::new()),
        ..Default::default()
    }));
    assert!(!drawn(&mut app).contains("following"), "nor any more");
    assert!(!app.is_favourite(&Favourable::Artist("42".into())));
}

#[test]
fn back_onto_an_artists_page_lands_where_the_user_left() {
    // The history carries the whole page, not just its contents: the
    // section and the scroll come back with it.
    let mut app = with_artist_open();
    app.artist.section = artistview::Section::Albums.index();
    app.artist.scroll = 2;
    key(&mut app, KeyCode::Char('Q'));
    assert_eq!(app.showing(), Showing::Queue);
    app.update(Action::GoBack);
    assert_eq!(app.showing(), Showing::Artist);
    assert_eq!(app.artist.section, artistview::Section::Albums.index());
    assert_eq!(app.artist.scroll, 2);
}

#[test]
fn a_track_card_without_ids_still_opens_its_album_and_artist() {
    // Reported: `a` and `c` did nothing, on every page. A card's track
    // can name its album and artist and carry the id of neither, so the
    // guards that need one failed and the key fell through in silence.
    // `R` had the same gap and filled it by fetching the track; these do
    // the same.
    let mut app = signed_in(sidebar::Section::Music);
    app.last_main_width = 120;
    let card = track_card("Song", "Someone", "42");
    app.home.rows = vec![home::Row {
        more: None,
        heading: "Songs".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![card],
        state: Default::default(),
        stations: false,
    }];
    app.home.row = 0;
    assert!(
        app.selected_track().and_then(|t| album_of(&t)).is_none(),
        "the card carries no album id"
    );

    assert!(
        matches!(
            key(&mut app, KeyCode::Char('c')),
            Some(Action::FetchTrackAlbum(ref id)) if id.0 == "42"
        ),
        "c fetches the track to find its album"
    );
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('a')),
            Some(Action::FetchTrackArtist(ref id)) if id.0 == "42"
        ),
        "a fetches the track to find its artist"
    );

    // Asked for, and still on its way: a repeat of the key does nothing.
    // The row has no id to match on, so the wait is matched by the track
    // it looks up.
    app.update(Action::FetchTrackArtist("42".into()));
    let depth = app.back.len();
    assert!(
        key(&mut app, KeyCode::Char('a')).is_none(),
        "the artist is already on its way"
    );
    assert_eq!(app.back.len(), depth, "and nothing was stacked");
}

#[test]
fn a_on_an_artists_own_album_does_not_open_their_page_again() {
    // The same as their tracks: the albums on the page are credited to
    // the artist whose page it is.
    let mut app = with_artist_open();
    let page = app.artist.page.as_mut().expect("open");
    let me = crate::domain::Credit {
        id: page.id.clone(),
        name: page.name.clone(),
    };
    for album in &mut page.albums {
        album.artists = vec![me.clone()];
    }
    app.artist.section = artistview::Section::Albums.index();
    assert_eq!(
        app.selected_card().map(|card| card.artists),
        Some(vec![me]),
        "an album of theirs is highlighted"
    );
    let depth = app.back.len();
    assert!(
        key(&mut app, KeyCode::Char('a')).is_none(),
        "already looking at them"
    );
    assert_eq!(app.back.len(), depth);
}

#[test]
fn a_on_an_artists_own_track_does_not_open_their_page_again() {
    // The page is up and its top tracks name the artist whose page it
    // is; `a` on one of them reopened the page, by id as by name.
    let mut app = with_artist_open();
    let page = app.artist.page.as_ref().expect("open");
    let (id, name) = (page.id.clone(), page.name.clone());
    app.artist.section = artistview::Section::Tracks.index();
    app.artist.page.as_mut().expect("open").top_tracks = vec![crate::domain::Track {
        id: crate::domain::TrackId::from(1),
        artist: name.clone(),
        artists: vec![crate::domain::Credit { id, name }],
        ..crate::domain::Track::sample("Hit", "x", std::time::Duration::from_secs(1))
    }];
    assert!(
        app.selected_track().and_then(|t| artist_of(&t)).is_some(),
        "the row names the artist"
    );
    let depth = app.back.len();
    assert!(
        key(&mut app, KeyCode::Char('a')).is_none(),
        "already looking at them"
    );
    assert_eq!(app.back.len(), depth);
}

#[test]
fn a_cut_row_of_profiles_shows_circles_without_names() {
    // The row at the fold shows as much of its circles as fits and
    // nothing of its names: a name squeezed onto a cut avatar read as
    // the text cutting into the picture. The keys still count that row
    // as visible, and moving into it scrolls it up whole.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = (0..9)
        .map(|i| crate::library::Artist {
            id: (i).to_string(),
            name: format!("Artist {i}"),
            picture: None,
            added: None,
        })
        .collect();
    app.last_main_width = 100;
    app.last_main_height = 30;

    let text = geometry::text(&geometry::draw(100, 30, |f, _a, _p| draw(f, &mut app)));
    let named = (0..9)
        .filter(|i| text.contains(&format!("Artist {i}")))
        .count();
    let (cols, landable) = app.grid_geometry();
    let drawn = grid::rows(
        30 - grid::header_rows_with(grid::Chrome::Full),
        app.grid_lines(sidebar::Section::Profiles),
    );

    assert!(
        drawn > landable,
        "the last row drawn is the cut one: {drawn} vs {landable}"
    );
    // Only the whole rows carry names; the cut one at the fold does not.
    assert_eq!(
        named,
        (cols * landable).min(9),
        "the grid says {cols}x{landable} but {named} names are drawn:\n{text}"
    );
}

#[test]
fn f_follows_the_artist_whose_page_is_open_whatever_is_selected() {
    // `A` on an artist's page is the top track under the selection, so
    // following gets a key of its own -- one that names the page's
    // artist from any section of it.
    let mut app = signed_in(sidebar::Section::Tracks);
    assert!(
        key(&mut app, KeyCode::Char('F')).is_none(),
        "no artist in sight"
    );

    let mut page = an_artist_page();
    page.id = "42".into();
    app.open = Some(OpenCollection {
        title: "Daft Punk".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Tracks,
        request: RequestId::default(),
        target: None,
        owner: None,
        people: None,
    });
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(page),
    });
    assert_eq!(
        app.selected_favourable(),
        Some((Favourable::Artist("42".into()), "Daft Punk".to_string()))
    );
    assert!(
        !app.favourites.artists.contains("42"),
        "the page said not followed"
    );

    // The reply keeps the page in step: flag and count.
    app.artist.page.as_mut().unwrap().fans = Some(100);
    app.update(Action::FollowChanged {
        what: Favourable::Artist("42".into()),
        name: "Daft Punk".into(),
        following: true,
    });
    let fans = app.artist.page.as_ref().and_then(|page| page.fans);
    assert_eq!(fans, Some(101));
    assert!(drawn(&mut app).contains("following"), "the heading says so");
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('F')),
            Some(Action::ToggleFollow)
        ),
        "F on the page follows its artist"
    );
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('A')),
            Some(Action::ToggleFavourite)
        ),
        "and A still favourites the track"
    );
}

#[test]
fn f_and_the_pin_key_act_on_the_result_lit_not_on_the_page_under_the_search() {
    // The page stays open under the search, out of sight: both keys took
    // its artist, whatever was lit in the results.
    let mut app = with_artist_open();
    app.artist.page.as_mut().expect("open").id = "42".into();
    search_over(&mut app, some_results(), searchview::Tab::Top);
    for _ in 0..5 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(
        app.selected_favourable(),
        Some((Favourable::Artist("0".into()), "Artist 0".to_string()))
    );

    // A track is neither followed nor pinned.
    press(&mut app, KeyCode::Tab);
    let asked = key(&mut app, KeyCode::Char('F'));
    assert!(asked.is_none(), "{asked:?}");
    press(&mut app, KeyCode::Char('!'));
    assert_eq!(app.status, None, "nothing to say of a pin");

    press(&mut app, KeyCode::Esc);
    assert_eq!(
        app.selected_favourable(),
        Some((Favourable::Artist("42".into()), "Daft Punk".to_string())),
        "the page again, the search closed"
    );
}

#[test]
fn f_follows_the_artist_whose_card_is_selected() {
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: (7).to_string(),
        name: "Kaaris".into(),
        picture: None,
        added: None,
    }];
    assert_eq!(
        app.selected_favourable(),
        Some((Favourable::Artist("7".into()), "Kaaris".to_string()))
    );
    assert!(matches!(
        key(&mut app, KeyCode::Char('F')),
        Some(Action::ToggleFollow)
    ));
}

#[test]
fn an_album_page_takes_what_its_service_lists_under_its_songs_when_that_comes() {
    // The page is drawn as soon as it lands: the records and artists like
    // it come in a reply of their own. Opened from the albums, so that
    // going back leaves a view to come forward to.
    use crate::library::PageKind;
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    let request = open_request(&app);
    let page = crate::library::ArtistPage {
        kind: PageKind::Album,
        id: "1".into(),
        name: "Album 0".into(),
        top_tracks: some_tracks(&["So What"]),
        ..Default::default()
    };
    app.update(Action::ArtistLoaded {
        request,
        page: Box::new(page),
    });
    let record = |title: &str| crate::library::Album {
        id: title.into(),
        title: title.into(),
        ..an_artist_page().albums.remove(0)
    };
    let rail = crate::library::AlbumRail {
        versions: vec![record("Deluxe")],
        by_artist: vec![record("Milestones")],
        related: vec![record("Giant Steps")],
        artists: vec![crate::library::Artist {
            id: "ar-9".into(),
            name: "John Coltrane".into(),
            picture: None,
            added: None,
        }],
    };
    let rail_of = |request| Action::AlbumRailRead {
        request,
        rail: rail.clone(),
    };
    // In Sonora's order: the album's own versions first, then the records
    // and the artists like it.
    let rows = [
        ("Other versions", "Deluxe"),
        ("More by the artist", "Milestones"),
        ("Related albums", "Giant Steps"),
        ("Related artists", "John Coltrane"),
    ];
    // Each row's heading, then its card, down the page.
    let shown = |app: &mut App| {
        let screen = drawn_sized(app, 120, 80);
        let said: Vec<&str> = rows
            .iter()
            .flat_map(|(head, card)| [*head, *card])
            .collect();
        let at: Vec<_> = said.iter().map(|said| screen.find(said)).collect();
        at.iter().all(Option::is_some) && at.is_sorted()
    };
    assert!(!shown(&mut app), "not before it comes");

    // What comes for a view since closed is for no page.
    app.update(rail_of(RequestId(request.0 + 1)));
    assert!(!shown(&mut app), "another view's");

    // Gone back from, the page takes it where it is held.
    press(&mut app, KeyCode::Char('['));
    assert!(app.artist.page.is_none(), "back on the albums");
    app.update(rail_of(request));
    press(&mut app, KeyCode::Char(']'));
    assert!(shown(&mut app), "{}", drawn_sized(&mut app, 120, 80));
}

#[test]
fn an_album_page_lists_its_other_versions_and_marks_the_explicit_one() {
    // A clean and an explicit master often have one name between them:
    // the mark is all that tells their two cards apart.
    use crate::library::PageKind;
    let mut app = signed_in(sidebar::Section::Albums);
    app.open = Some(OpenCollection {
        title: "good kid".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Albums,
        request: RequestId::default(),
        target: Some(Collection::Album("20556792".into())),
        owner: None,
        people: None,
    });
    let version = |id: &str, explicit| crate::library::Album {
        id: id.into(),
        title: "m.A.A.d city".into(),
        artist: "Kendrick Lamar".into(),
        artists: Vec::new(),
        year: Some("2012".into()),
        cover: None,
        track_count: 12,
        explicit,
        released: None,
        added: None,
    };
    let page = crate::library::ArtistPage {
        kind: PageKind::Album,
        id: "20556792".into(),
        name: "good kid".into(),
        top_tracks: some_tracks(&["Money Trees"]),
        ..Default::default()
    };
    let request = open_request(&app);
    app.update(Action::ArtistLoaded {
        request,
        page: Box::new(page),
    });
    let rail = crate::library::AlbumRail {
        versions: vec![version("clean", false), version("explicit", true)],
        ..Default::default()
    };
    app.update(Action::AlbumRailRead { request, rail });

    let screen = drawn_sized(&mut app, 120, 50);
    assert!(screen.contains("Other versions"), "{screen}");
    let titles = (screen.lines())
        .find(|line| line.matches("m.A.A.d city").count() == 2)
        .unwrap_or_else(|| panic!("the two cards side by side:\n{screen}"));
    let after: Vec<&str> = titles.split("m.A.A.d city").skip(1).collect();
    let marks: Vec<&str> = after.iter().map(|rest| rest.trim()).collect();
    assert_eq!(marks, ["", icons::explicit()], "{titles}");

    // The same records under an artist are their singles, which Sonora
    // does not mark.
    let mut page = app.artist.page.clone().expect("the page");
    page.kind = PageKind::Artist;
    let singles = artistview::cards(&page, artistview::Section::Singles);
    assert_eq!(singles.iter().filter(|card| card.explicit).count(), 0);
}

#[test]
fn an_album_opens_as_a_page_in_the_artists_shape() {
    // Its rows sit in the artist page's slots, headed for what they
    // hold, and F on the page favourites the album rather than an
    // artist. A cut section names where its rest lives, which is what
    // See all fetches.
    use crate::library::PageKind;
    let mut app = signed_in(sidebar::Section::Albums);
    app.open = Some(OpenCollection {
        title: "good kid".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Albums,
        request: RequestId::default(),
        target: Some(Collection::Album("20556792".into())),
        owner: None,
        people: None,
    });
    let mut page = an_artist_page();
    page.kind = PageKind::Album;
    page.id = "20556792".into();
    page.name = "good kid".into();
    app.favourites.albums.read(["20556792".into()], 0);
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(page),
    });
    assert!(app.artist.page.is_some(), "the page took the pane");

    assert_eq!(
        app.selected_favourable(),
        Some((Favourable::Album("20556792".into()), "good kid".to_string()))
    );
    assert_eq!(
        artistview::Section::Albums.heading(PageKind::Album),
        "More by the artist"
    );
    assert_eq!(
        artistview::Section::AppearsOn.heading(PageKind::Album),
        "Related albums"
    );

    // Taking the album out of the favourites updates the page's heart.
    app.update(Action::FollowChanged {
        what: Favourable::Album("20556792".into()),
        name: "good kid".into(),
        following: false,
    });
    let heading = heading(&mut app, "good kid");
    assert!(!heading.contains(icons::favourite()), "{heading}");
}

#[test]
fn the_reply_marks_the_artist_and_says_so() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::FollowChanged {
        what: Favourable::Artist("42".into()),
        name: "Daft Punk".into(),
        following: true,
    });
    assert!(app.favourites.artists.contains("42"), "followed");
    assert_eq!(app.status.as_deref(), Some("Following Daft Punk"));

    app.update(Action::FollowChanged {
        what: Favourable::Artist("42".into()),
        name: "Daft Punk".into(),
        following: false,
    });
    assert!(!app.favourites.artists.contains("42"), "and not any more");
    assert_eq!(app.status.as_deref(), Some("Unfollowed Daft Punk"));

    // The Artists section's reply is not the list of them: on a server it
    // holds every artist. The favourites' ids are, each time they are read.
    app.update(Action::ArtistsLoaded(vec![crate::library::Artist {
        id: (9).to_string(),
        name: "Prince".into(),
        picture: None,
        added: None,
    }]));
    assert!(app.favourites.artists.is_empty(), "listed, not followed");
    let followed = |ids: &[&str]| crate::library::FavouriteIds {
        artists: Some(ids.iter().map(|id| (id.to_string(), None)).collect()),
        ..Default::default()
    };
    app.update(Action::FavouriteIdsLoaded(followed(&["9"])));
    assert_eq!(
        *app.favourites.artists,
        std::collections::HashSet::from(["9".to_string()])
    );
    app.update(Action::FavouriteIdsLoaded(followed(&[])));
    assert!(app.favourites.artists.is_empty(), "unfollowed elsewhere");
}

#[test]
fn o_sorts_an_album_page_by_title_and_keeps_track_order_until_then() {
    // Reported: O sorted the Tracks section and a playlist but not an
    // album. An album is a page, like an artist's, with the tracks in
    // `top_tracks` and the cursor in `artist.tracks` -- neither of which
    // the sort reached.
    let mut app = signed_in(sidebar::Section::Albums);
    app.open = Some(OpenCollection {
        title: "good kid".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Albums,
        request: RequestId::default(),
        target: Some(Collection::Album("20556792".into())),
        owner: None,
        people: None,
    });
    let mut page = an_artist_page();
    page.kind = crate::library::PageKind::Album;
    page.top_tracks = some_tracks(&["Beta", "Alpha", "Gamma"]);
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(page),
    });
    app.artist.section = artistview::Section::Tracks.index();
    assert_eq!(app.showing(), Showing::Artist, "an album is a page");

    let first = |app: &App| app.selected_track().expect("a track").title;
    assert_eq!(
        first(&app),
        "Beta",
        "the album keeps its track order until O"
    );
    drawn(&mut app);
    key(&mut app, KeyCode::Char('O'));
    assert_eq!(first(&app), "Alpha", "O sorts the album by title");
    key(&mut app, KeyCode::Char('I'));
    assert_eq!(first(&app), "Gamma", "I reverses it");
    // Enter plays from the same order the screen shows.
    let (list, at) = app.selected_list();
    assert_eq!(list[at].title, "Gamma");
}

fn an_album_page_of(titles: &[&str]) -> App {
    let mut app = signed_in(sidebar::Section::Albums);
    app.open = Some(OpenCollection {
        title: "good kid".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Albums,
        request: RequestId::default(),
        target: Some(Collection::Album("20556792".into())),
        owner: None,
        people: None,
    });
    let mut page = an_artist_page();
    page.kind = crate::library::PageKind::Album;
    page.top_tracks = some_tracks(titles);
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(page),
    });
    app.artist.section = artistview::Section::Tracks.index();
    app
}

#[test]
fn o_walks_a_column_exactly_where_an_artist_page_draws_it() {
    // The page holds back a scrollbar column of its own, so its list is a
    // column narrower than the Tracks section's in the same window.
    let mut app = an_album_page_of(&[]);
    let mut page = app.artist.page.take().expect("a page");
    page.kind = crate::library::PageKind::Artist;
    page.top_tracks = counted_tracks();
    app.artist.page = Some(page);
    let mut widths = std::collections::HashSet::new();
    for width in 80..=130 {
        for filter in ["", "plain"] {
            app.artist.tracks.filter = filter.into();
            let [added, plays] = drawn_and_walked(&mut app, width, |a| a.artist.tracks.sort);
            assert_eq!(added.0, added.1, "ADDED at {width} filtered by {filter:?}");
            assert_eq!(plays.0, plays.1, "PLAYS at {width} filtered by {filter:?}");
            widths.insert(plays.0);
        }
    }
    assert_eq!(widths.len(), 2, "drawn at some widths and not at others");
}

#[test]
fn the_filter_narrows_an_album_page_and_o_walks_only_its_columns() {
    // `/` on an album page typed into the Tracks section's filter, which
    // the page never read: the box took the keys and nothing changed.
    let mut app = an_album_page_of(&["Beta", "Alpha", "Gamma"]);
    let first = |app: &App| app.selected_track().expect("a track").title;

    key(&mut app, KeyCode::Char('/'));
    assert!(app.filtering);
    key(&mut app, KeyCode::Char('g'));
    assert_eq!(app.filter_text(), "g", "the page has a filter of its own");
    assert_eq!(first(&app), "Gamma", "and the keys act on what it keeps");
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.filter_text(), "");
    assert_eq!(first(&app), "Beta");

    // One album, no dates: the album and added columns are not drawn, so
    // the walk goes title, artist, time, at random and back.
    drawn(&mut app);
    key(&mut app, KeyCode::Char('O'));
    key(&mut app, KeyCode::Char('O'));
    assert_eq!(app.artist.tracks.sort, Some(tracklist::Column::Artist));
    key(&mut app, KeyCode::Char('O'));
    assert_eq!(app.artist.tracks.sort, Some(tracklist::Column::Duration));
    key(&mut app, KeyCode::Char('O'));
    assert_eq!(app.artist.tracks.sort, Some(tracklist::Column::Random));
    key(&mut app, KeyCode::Char('O'));
    assert_eq!(app.artist.tracks.sort, None);
}

/// Which of the first `count` rows of the artist list are shaded as the
/// one Enter opens, top first.
fn shaded_artists(app: &mut App, count: u16) -> Vec<bool> {
    let palette = theme::Palette::detect();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    let buf = terminal.backend().buffer();
    let heading = geometry::find(buf, "Open which artist?").expect("the list is up");
    (0..count)
        .map(|i| buf[(heading.start, heading.row + 2 + i)].bg == palette.selection)
        .collect()
}

/// The Tracks section, listing one song by Daft Punk, Pharrell Williams
/// and Nile Rodgers.
fn with_a_collaboration_listed() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = vec![crate::domain::Track {
        id: crate::domain::TrackId::from(1),
        artists: credits(&[
            ("1", "Daft Punk"),
            ("2", "Pharrell Williams"),
            ("3", "Nile Rodgers"),
        ]),
        ..crate::domain::Track::sample(
            "Get Lucky",
            "Daft Punk, Pharrell Williams, Nile Rodgers",
            std::time::Duration::from_secs(1),
        )
    }];
    app
}

#[test]
fn a_on_a_track_credited_to_several_artists_asks_which_one_to_open() {
    // Reported: `a` opened the first credited artist, and the others on a
    // collaboration could not be reached from the track at all.
    let mut app = with_a_collaboration_listed();
    press(&mut app, KeyCode::Char('a'));
    assert!(app.open.is_none(), "nothing opens before one is picked");
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Open which artist?") && screen.contains("Nile Rodgers"),
        "the artists are listed:\n{screen}"
    );
    assert_eq!(shaded_artists(&mut app, 3), [true, false, false]);

    // Past the last and back up one: the second.
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(shaded_artists(&mut app, 3), [false, true, false]);
    press(&mut app, KeyCode::Enter);
    let open = app.open.as_ref().expect("the artist picked is open");
    assert_eq!(open.title, "Pharrell Williams");
    assert_eq!(open.target, Some(Collection::Artist("2".into())));
    assert!(open.round_cover, "an artist's picture is round");
    assert!(
        !drawn(&mut app).contains("Open which artist?"),
        "and the list is gone"
    );
}

#[test]
fn the_artist_pick_takes_the_keys_until_escape_closes_it() {
    let mut app = with_a_collaboration_listed();
    press(&mut app, KeyCode::Char('a'));
    // `q` would quit and `j` move the list behind, were they let through.
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.tracklist.selected, 0, "the list behind did not move");
    app.repaint = Repaint::default();
    press(&mut app, KeyCode::Esc);
    assert_eq!(
        app.take_repaint(),
        Repaint::Redraw,
        "a cover under the list is written again"
    );
    assert!(app.open.is_none(), "nothing was opened");
    assert!(!app.should_quit);
    assert!(!drawn(&mut app).contains("Open which artist?"));

    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::Char('q'));
    assert!(!app.should_quit, "q closes the list, not the app");
    assert!(!drawn(&mut app).contains("Open which artist?"));
}

#[test]
fn picking_the_artist_whose_page_is_up_opens_it_no_second_time() {
    let mut app = with_artist_open();
    let page = app.artist.page.as_ref().expect("open");
    let (id, name) = (page.id.clone(), page.name.clone());
    app.artist.section = artistview::Section::Tracks.index();
    app.artist.page.as_mut().expect("open").top_tracks = vec![crate::domain::Track {
        id: crate::domain::TrackId::from(1),
        artists: credits(&[(&id, &name), ("2", "Pharrell Williams")]),
        ..crate::domain::Track::sample("Hit", "x", std::time::Duration::from_secs(1))
    }];
    let depth = app.back.len();
    press(&mut app, KeyCode::Char('a'));
    assert!(
        drawn(&mut app).contains("Open which artist?"),
        "on the first one's page, the others are what a is there for"
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.back.len(), depth, "nothing was stacked");
    assert!(!drawn(&mut app).contains("Open which artist?"));
}

#[test]
fn a_track_card_credited_to_several_artists_asks_once_the_track_names_them() {
    // A card whose track carries no ids: the track is fetched, and the
    // wait it opened gives way to the list when the track names several.
    let mut app = signed_in(sidebar::Section::Music);
    let card = track_card("Get Lucky", "Daft Punk, Pharrell Williams", "42");
    app.home.rows = vec![home::Row {
        more: None,
        heading: "Songs".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![card],
        state: Default::default(),
        stations: false,
    }];
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(app.showing(), Showing::Loading, "the track is looked up");

    app.update(Action::ArtistsCredited {
        request: open_request(&app),
        artists: credits(&[("1", "Daft Punk"), ("2", "Pharrell Williams")]),
    });
    assert!(app.open.is_none(), "the wait is gone");
    assert!(app.forward.is_empty(), "and is not a view to step into");
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Open which artist?") && screen.contains("Pharrell Williams"),
        "the artists are listed:\n{screen}"
    );
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.open.as_ref().and_then(|o| o.target.clone()),
        Some(Collection::Artist("2".into()))
    );
}

#[test]
fn a_late_list_of_artists_for_a_wait_since_left_is_dropped() {
    // Left for another view, which the late reply must not step out of.
    let mut app = with_artist_open();
    let depth = app.back.len();
    app.update(Action::ArtistsCredited {
        request: RequestId(99),
        artists: credits(&[("1", "Daft Punk"), ("2", "Pharrell Williams")]),
    });
    assert_eq!(app.back.len(), depth, "the view up is kept");
    assert!(app.open.is_some());
    assert!(!drawn(&mut app).contains("Open which artist?"));

    let mut app = with_a_collaboration_listed();
    app.update(Action::ArtistsCredited {
        request: RequestId(99),
        artists: credits(&[("1", "Daft Punk"), ("2", "Pharrell Williams")]),
    });
    assert!(!drawn(&mut app).contains("Open which artist?"));
}

/// The home page, `a` pressed on a song by two artists whose card carries
/// no ids: the wait is up while the track is looked up.
fn waiting_on_a_collaborations_artists() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    let card = track_card("Get Lucky", "Daft Punk, Pharrell Williams", "42");
    app.home.rows = vec![home::Row {
        more: None,
        heading: "Songs".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![card],
        state: Default::default(),
        stations: false,
    }];
    press(&mut app, KeyCode::Char('a'));
    app
}

#[test]
fn artists_that_arrive_under_something_opened_over_the_wait_open_the_first() {
    // The help, a search, a new playlist's name, the filter or the Session
    // box, opened while the track was looked up, are what the user is busy
    // with: stepping out of the wait from under them lost a search typed
    // into, and a list drawn over the help or under a box took keys meant
    // for those.
    for (opened, over) in [
        ('?', "help"),
        ('s', "search"),
        ('N', "prompt"),
        ('/', "filter"),
        ('U', "Session box"),
    ] {
        let mut app = waiting_on_a_collaborations_artists();
        let request = open_request(&app);
        press(&mut app, KeyCode::Char(opened));
        app.update(Action::ArtistsCredited {
            request,
            artists: credits(&[("1", "Daft Punk"), ("2", "Pharrell Williams")]),
        });
        assert!(app.artist_pick.is_none(), "no list under the {over}");
        assert_eq!(
            app.open.as_ref().and_then(|o| o.target.clone()),
            Some(Collection::Artist("1".into())),
            "the first artist's page is what the wait becomes, under the {over}"
        );
        if opened == 'U' {
            assert!(app.session_box.is_some(), "the {over} is still up");
            press(&mut app, KeyCode::Esc);
            assert!(app.session_box.is_none(), "and has the keys");
        }
    }
}

#[test]
fn a_list_of_artists_taller_than_the_screen_keeps_the_one_picked_in_sight() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let names: Vec<(String, String)> = (0..30)
        .map(|i| (i.to_string(), format!("Name {i:02}")))
        .collect();
    let pairs: Vec<(&str, &str)> = names
        .iter()
        .map(|(i, n)| (i.as_str(), n.as_str()))
        .collect();
    app.tracks = vec![crate::domain::Track {
        artists: credits(&pairs),
        ..crate::domain::Track::sample("Charity", "Many", std::time::Duration::from_secs(1))
    }];
    press(&mut app, KeyCode::Char('a'));
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Name 00") && screen.contains("Enter to open"),
        "as many names as fit, over the hint:\n{screen}"
    );
    for _ in 0..29 {
        press(&mut app, KeyCode::Char('j'));
    }
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Name 29") && !screen.contains("Name 00"),
        "the list moved down with the selection:\n{screen}"
    );
    assert!(
        screen.contains("Enter to open"),
        "and its hint is not cut off"
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.open.as_ref().map(|o| o.title.as_str()), Some("Name 29"));
}

#[test]
fn the_artist_list_moves_on_rebound_keys_and_esc_and_enter_answer_it_whatever_they_are_bound_to() {
    let mut app = with_a_collaboration_listed();
    let binds = [("back", "esc"), ("search", "enter"), ("down", "n")]
        .into_iter()
        .map(|(action, key)| (action.to_string(), key.to_string()))
        .collect();
    app.keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::Esc);
    assert!(app.artist_pick.is_none(), "Esc closes the list");
    press(&mut app, KeyCode::Char('a'));
    // The moves are the user's own keys.
    press(&mut app, KeyCode::Char('n'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("Pharrell Williams"),
        "Enter opens the one picked"
    );
}

#[test]
fn a_track_that_names_nothing_to_open_steps_back_out_of_the_wait_and_says_so() {
    // The wait was renamed into an empty album, headed by its name over
    // no tracks, and stayed in the history as one.
    let mut app = waiting_on_a_collaborations_artists();
    app.update(Action::OpenFailed {
        request: open_request(&app),
        message: "Get Lucky names no artist".into(),
    });
    assert!(app.open.is_none(), "the wait is gone");
    assert!(app.forward.is_empty(), "and is not a view to step into");
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Music));
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Get Lucky names no artist"),
        "it is said:\n{screen}"
    );
}

#[test]
fn a_failure_for_a_wait_since_left_leaves_the_view_up_waiting() {
    // An error carried no request: one for a view the user had left ended
    // the wait of whichever view was up when it landed, which then drew an
    // empty list.
    let mut app = waiting_on_a_collaborations_artists();
    let left = open_request(&app);
    app.update(Action::GoBack);
    press(&mut app, KeyCode::Char('c'));
    assert_eq!(app.showing(), Showing::Loading, "another wait is up");
    app.update(Action::OpenFailed {
        request: left,
        message: "Get Lucky names no artist".into(),
    });
    assert_eq!(app.showing(), Showing::Loading, "and still waits");
    assert!(!drawn(&mut app).contains("names no artist"));

    // Nor does an error about something else, a like that failed.
    app.update(Action::Error("could not add it to your favourites".into()));
    assert_eq!(app.showing(), Showing::Loading);
}

#[test]
fn a_failure_under_a_search_ends_the_wait_and_keeps_the_search() {
    let mut app = waiting_on_a_collaborations_artists();
    let request = open_request(&app);
    press(&mut app, KeyCode::Char('s'));
    app.update(Action::OpenFailed {
        request,
        message: "no answer in time".into(),
    });
    assert!(app.search.is_some(), "the search opened over it is kept");
    assert!(!app.awaiting, "and the view under it waits no more");
}

/// The Tracks section, `opened` (`c` or `a`) pressed on a favourite that
/// names its album and two artists and carries the id of none: the wait is
/// up.
fn waiting_on_a_favourites(opened: char) -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = vec![crate::domain::Track {
        id: crate::domain::TrackId::from(42),
        album: "Random Access Memories".into(),
        ..crate::domain::Track::sample(
            "Get Lucky",
            "Daft Punk, Pharrell Williams",
            std::time::Duration::from_secs(1),
        )
    }];
    press(&mut app, KeyCode::Char(opened));
    assert_eq!(app.showing(), Showing::Loading);
    app
}

#[test]
fn a_wait_stepped_out_of_onto_the_tracks_reads_them_again() {
    // Back from any view opened over the favourites reads them again, for
    // a song starred in it, and stepping out of the wait is a step back.
    type Reply = fn(RequestId) -> Action;
    let replies: [(char, Reply); 2] = [
        ('c', |request| Action::OpenFailed {
            request,
            message: "Get Lucky names no album".into(),
        }),
        ('a', |request| Action::ArtistsCredited {
            request,
            artists: credits(&[("1", "Daft Punk"), ("2", "Pharrell Williams")]),
        }),
    ];
    for (opened, reply) in replies {
        let mut app = waiting_on_a_favourites(opened);
        let next = app.update(reply(open_request(&app)));
        assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
        assert!(
            matches!(next, Some(Action::LoadList(sidebar::Section::Tracks))),
            "the favourites are read again: {next:?}"
        );
    }
}

#[test]
fn back_onto_a_page_opened_from_the_tracks_does_not_read_them_under_it() {
    // The pane is the page's: the tracks under it are read again on the
    // way out of it, once.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.update(Action::TracksLoaded {
        tracks: some_tracks(&["Get Lucky"]),
        favourites: None,
        asked: 1,
    });
    for (id, name) in [("1", "Daft Punk"), ("2", "Pharrell Williams")] {
        app.open_artist(credits(&[(id, name)]).remove(0));
        app.update(Action::ArtistLoaded {
            request: open_request(&app),
            page: Box::new(an_artist_page()),
        });
    }
    let asked = app.update(Action::GoBack);
    assert_eq!(app.showing(), Showing::Artist);
    assert!(asked.is_none(), "{asked:?}");
    let asked = app.update(Action::GoBack);
    assert!(
        matches!(asked, Some(Action::LoadList(sidebar::Section::Tracks))),
        "{asked:?}"
    );
}

#[test]
fn a_wait_with_nothing_under_it_is_closed_where_it_stands() {
    // The level under it can be gone, past the history's length: the
    // wait closes, and what was ahead is kept.
    let mut app = waiting_on_a_favourites('c');
    let under = app.back.pop().expect("the section is under the wait");
    app.forward.push(under);
    let read = app.update(Action::OpenFailed {
        request: open_request(&app),
        message: "Get Lucky names no album".into(),
    });
    assert!(app.open.is_none(), "the wait is closed");
    assert_ne!(app.showing(), Showing::Loading);
    assert_eq!(app.forward.len(), 1, "and what was ahead is kept");
    // The favourites are back in the pane, and read again.
    let screen = drawn(&mut app);
    assert!(screen.contains("Daft Punk"), "{screen}");
    assert!(
        matches!(read, Some(Action::LoadList(sidebar::Section::Tracks))),
        "{read:?}"
    );
}

#[test]
fn the_favourites_arriving_during_a_wait_leave_it_waiting() {
    // Read at sign-in, or on going back to an empty section, they can land
    // while a view waits on its own reply, which then drew an empty list.
    let mut app = waiting_on_a_favourites('c');
    app.update(Action::TracksLoaded {
        tracks: Vec::new(),
        favourites: None,
        asked: 0,
    });
    assert_eq!(app.showing(), Showing::Loading);
}

#[test]
fn a_and_c_on_a_page_reached_through_a_track_know_it_by_its_kind_id_and_name() {
    // A row with no id opens a wait headed by the track it looks up, so
    // the view's heading names neither: the page that landed tells what is
    // on screen.
    let mut app = with_artist_open();
    let open = app.open.as_mut().expect("open");
    (open.title, open.target) = ("Hit".into(), Some(Collection::TrackArtist("42".into())));
    app.artist.section = artistview::Section::Tracks.index();
    let page = app.artist.page.as_mut().expect("open");
    let me = crate::domain::Credit {
        id: page.id.clone(),
        name: page.name.clone(),
    };
    let hit = crate::domain::Track {
        id: crate::domain::TrackId::from(1),
        artist: me.name.clone(),
        // Spelt otherwise than the page: told by its id.
        artists: vec![crate::domain::Credit {
            id: me.id.clone(),
            name: me.name.to_uppercase(),
        }],
        album: "Discovery".into(),
        album_id: Some(me.id.clone()),
        ..crate::domain::Track::sample("Hit", "x", std::time::Duration::from_secs(1))
    };
    page.top_tracks = vec![hit.clone()];
    // An artist's page: their own track's artist is up, its album is not,
    // nor another artist's.
    assert!(key(&mut app, KeyCode::Char('a')).is_none());
    let page = app.artist.page.as_mut().expect("open");
    page.top_tracks[0].artists[0].id = "someone-else".into();
    let a = key(&mut app, KeyCode::Char('a'));
    assert!(matches!(a, Some(Action::OpenArtist)), "{a:?}");
    let page = app.artist.page.as_mut().expect("open");
    page.top_tracks[0].artists[0].id = page.id.clone();
    let c = key(&mut app, KeyCode::Char('c'));
    assert!(matches!(c, Some(Action::OpenTrackAlbum)), "{c:?}");
    // An album's page of the same id: the album is up.
    let page = app.artist.page.as_mut().expect("open");
    page.kind = crate::library::PageKind::Album;
    assert!(key(&mut app, KeyCode::Char('c')).is_none());
    // A track naming its artist without an id: told by the page's name.
    let page = app.artist.page.as_mut().expect("open");
    page.kind = crate::library::PageKind::Artist;
    page.top_tracks[0].artists.clear();
    assert!(key(&mut app, KeyCode::Char('a')).is_none());
    let page = app.artist.page.as_mut().expect("open");
    page.top_tracks[0].artist = "Someone else".into();
    let a = key(&mut app, KeyCode::Char('a'));
    assert!(matches!(a, Some(Action::FetchTrackArtist(_))), "{a:?}");
}

#[test]
fn c_on_a_track_of_the_album_shown_does_nothing_told_by_its_id_or_by_its_title() {
    let does_nothing_on = |id: &str, name: &str| {
        let mut app = on_a_page_named_weezer(crate::library::PageKind::Album, true);
        let open = app.open.as_mut().expect("open");
        (open.title, open.target) = (name.into(), Some(Collection::Album(id.into())));
        let page = app.artist.page.as_mut().expect("landed");
        (page.id, page.name) = (id.into(), name.into());
        key(&mut app, KeyCode::Char('c')).is_none()
    };
    // Under a heading of its own, by its id.
    assert!(does_nothing_on("al-1", "Weezer (Deluxe Edition)"));
    // Opened by the id a track of SoundCloud gives, which the album's own
    // tracks do not have, by its title.
    assert!(does_nothing_on("track-album:1", "Weezer"));
    // Neither: another album is shown.
    assert!(!does_nothing_on("al-2", "Pinkerton"));
}

/// The page of Weezer, or of their album of that name, whose track names
/// both, with their `ids` or without.
fn on_a_page_named_weezer(up: crate::library::PageKind, ids: bool) -> App {
    use crate::library::PageKind;
    let mut track = super::playback::titled(&["Buddy Holly"]).remove(0);
    (track.artist, track.album) = ("Weezer".into(), "Weezer".into());
    if ids {
        track.artists = credits(&[("42", "Weezer")]);
        track.album_id = Some("al-1".into());
    }
    let (id, target) = match up {
        PageKind::Artist => ("42", Collection::Artist("42".into())),
        PageKind::Album => ("al-1", Collection::Album("al-1".into())),
    };
    let mut app = signed_in(sidebar::Section::Profiles);
    app.open_for(Some(target), false, "Weezer".into(), String::new(), None);
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(crate::library::ArtistPage {
            kind: up,
            id: id.into(),
            name: "Weezer".into(),
            top_tracks: vec![track],
            ..Default::default()
        }),
    });
    app
}

#[test]
fn a_self_titled_album_and_its_artist_open_from_each_other_s_page() {
    // One name for two pages: each was taken for the other, and the key
    // that opens it did nothing. Without ids, the track is looked up.
    use crate::library::PageKind::{Album, Artist};
    let track = crate::domain::TrackId("Buddy Holly".into());
    let mut wrong = Vec::new();
    for (up, ids, c, opens) in [
        (Artist, true, 'a', None),
        (Artist, false, 'a', None),
        (Artist, true, 'c', Some(Collection::Album("al-1".into()))),
        (
            Artist,
            false,
            'c',
            Some(Collection::TrackAlbum(track.clone())),
        ),
        (Album, true, 'c', None),
        (Album, false, 'c', None),
        (Album, true, 'a', Some(Collection::Artist("42".into()))),
        (Album, false, 'a', Some(Collection::TrackArtist(track))),
    ] {
        let mut app = on_a_page_named_weezer(up, ids);
        press(&mut app, KeyCode::Char(c));
        let left = app.showing() != Showing::Artist;
        let opened = app.open.take().and_then(|open| open.target);
        let opened = opened.filter(|_| left);
        if opened != opens {
            wrong.push(format!("{c} on the {up:?}'s, ids {ids}: {opened:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn c_in_a_playlist_named_as_the_album_opens_the_album() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let mut track = some_tracks(&["Aerodynamic"]).remove(0);
    (track.album, track.album_id) = ("Road".into(), Some("al-1".into()));
    app.tracks = vec![track];
    with_open_playlist(&mut app, "mine");
    let c = key(&mut app, KeyCode::Char('c'));
    assert!(matches!(c, Some(Action::OpenTrackAlbum)), "{c:?}");
}

#[test]
fn a_in_a_row_headed_as_the_artist_opens_their_page() {
    // A row about an artist can have their name for a heading, and it is
    // what heads the view the row is opened whole in.
    let mut app = home_with_a_carousel_row();
    let row = &mut app.home.rows[0];
    row.heading = "Daft Punk".into();
    row.cards[0].artists = credits(&[("42", "Daft Punk")]);
    press(&mut app, KeyCode::Char('o'));
    assert_eq!(app.showing(), Showing::Cards);
    let a = key(&mut app, KeyCode::Char('a'));
    assert!(matches!(a, Some(Action::OpenArtist)), "{a:?}");
}
