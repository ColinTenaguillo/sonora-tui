use super::*;

#[test]
fn r_does_nothing_where_there_is_no_track() {
    // It is repeat's own key in capitals, so a stray press with no
    // track selected and nothing playing falls through rather than
    // opening an empty view.
    let mut app = signed_in(sidebar::Section::Profiles);
    assert!(app.track_radio().is_none());
    assert!(key(&mut app, KeyCode::Char('R')).is_none());
}

/// The column headers of the list drawn.
fn headers(app: &mut App) -> String {
    let screen = drawn(app);
    let line = screen.lines().find(|line| line.contains("TITLE"));
    line.unwrap_or_default().to_owned()
}

#[test]
fn a_column_no_row_fills_is_left_out_and_a_filter_that_finds_nothing_keeps_the_ones_it_had() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let song = |title: &str, album: &str| {
        let lasts = std::time::Duration::from_secs(200);
        let mut track = crate::domain::Track::sample(title, "", lasts);
        track.album = album.into();
        track
    };
    // No row names an artist: a column of blanks says nothing.
    app.tracks = vec![song("One", "First"), song("Two", "Second")];
    let shown = headers(&mut app);
    assert!(!shown.contains("ARTIST"), "{shown}");
    assert!(shown.contains("ALBUM"), "{shown}");
    app.tracks[1].artist = "Someone".into();
    let shown = headers(&mut app);
    assert!(shown.contains("ARTIST"), "{shown}");
    assert!(shown.contains("TIME"), "{shown}");

    // A filter that finds nothing says so, and keeps the columns of the
    // rows it was typed over, rather than fold them away under the box.
    let type_in = |app: &mut App| {
        for letter in "/zzz".chars() {
            press(app, KeyCode::Char(letter));
        }
        drawn(app)
    };
    let screen = type_in(&mut app);
    assert!(screen.contains("No matches"), "{screen}");
    assert!(!screen.contains("Two"), "nothing is found");
    assert_eq!(headers(&mut app), shown);

    // A list that has no rows at all is not one searched in vain: it
    // has the columns of an empty list, the artist's among them.
    press(&mut app, KeyCode::Esc);
    assert!(drawn(&mut app).contains("Two"), "the filter is gone");
    app.tracks.clear();
    let empty = headers(&mut app);
    assert!(empty.contains("ARTIST"), "{empty}");
    assert!(!empty.contains("TIME"), "{empty}");
    // Nor is it with a filter typed over it, as the tracks may be on their
    // way.
    let screen = type_in(&mut app);
    assert!(
        screen.contains("Loading") && !screen.contains("No matches"),
        "{screen}"
    );
}

#[test]
fn b_puts_the_sidebar_away_and_brings_it_back() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = vec![crate::domain::Track::sample(
        "A Song",
        "Someone",
        std::time::Duration::ZERO,
    )];
    // Where a line of the screen has the song, and whether the sidebar
    // names its sections beside it.
    let song_at = |app: &mut App| {
        let screen = drawn(app);
        let line = screen.lines().find(|l| l.contains("A Song"));
        let at = line
            .and_then(|l| l.find("A Song"))
            .expect("the song is drawn");
        (at, screen.contains("Playlists"))
    };
    let (beside, listed) = song_at(&mut app);
    assert!(listed, "the sidebar lists the sections");
    assert!(key(&mut app, KeyCode::Char('B')).is_none());
    let (alone, listed) = song_at(&mut app);
    assert!(!listed, "put away");
    assert!(alone < beside, "the pane has its width: {alone} < {beside}");
    assert!(app.state.sidebar_hidden, "kept for the next start");
    key(&mut app, KeyCode::Char('B'));
    assert_eq!(song_at(&mut app), (beside, true));
}

#[test]
fn a_key_that_cannot_act_says_why() {
    // R where the service has no radio.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.session = Some(crate::catalogue::Session::sample_without_radio());
    app.tracks = vec![crate::domain::Track::sample(
        "A Song",
        "Someone",
        std::time::Duration::ZERO,
    )];
    assert!(key(&mut app, KeyCode::Char('R')).is_none());
    assert_eq!(app.status.as_deref(), Some("the service has no radio"));
    // Signed out, there is no service to say it of.
    app.status = None;
    app.session = None;
    assert!(key(&mut app, KeyCode::Char('R')).is_none());
    assert_eq!(app.status, None);

    // w on a radio station, which has no page.
    let mut app = signed_in(sidebar::Section::Tracks);
    let station = music::RadioStation {
        id: "st-1".into(),
        name: "FIP".into(),
        ..Default::default()
    };
    app.tracks = vec![crate::catalogue::Session::station_track(&station)];
    assert!(key(&mut app, KeyCode::Char('w')).is_none());
    assert_eq!(
        app.status.as_deref(),
        Some("a radio station has no page of its own")
    );

    // b on an artist the service wrote nothing about: nothing opens, so
    // Esc leaves the page at once.
    let mut app = with_artist_open();
    if let Some(page) = app.artist.page.as_mut() {
        page.bio = None;
    }
    assert!(key(&mut app, KeyCode::Char('b')).is_none());
    assert!(!app.artist.bio_open);
    assert_eq!(
        app.status.as_deref(),
        Some("the service wrote nothing about this one")
    );
    assert!(matches!(key(&mut app, KeyCode::Esc), Some(Action::GoBack)));
}

#[test]
fn h_does_not_shut_a_see_all_that_is_still_arriving() {
    // The window between pressing `o` and the reply landing: the view
    // is open and carries no cards, which reads as a track list. `h`
    // shut it there -- and that is the whole of the time the user is
    // waiting, so the key appeared to close the page at random.
    // Opened by the key rather than by hand: what `o` builds is the
    // thing under test, and a view assembled here would not have caught
    // this.
    let mut app = home_with_a_long_row();
    // The row holds its first cards: the service is asked for the rest.
    app.home.rows[0].more = Some(crate::browse::More::Shelf("new".into()));
    press(&mut app, KeyCode::Char('o'));
    assert_eq!(app.showing(), Showing::Loading);
    press(&mut app, KeyCode::Char('h'));
    assert!(app.open.is_some(), "still open");
}
