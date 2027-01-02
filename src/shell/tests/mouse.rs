use super::*;

/// Draw `app` as a frame of the loop does, and click the first cell of
/// `text` on it.
fn click_at(app: &mut App, text: &str) -> Option<Action> {
    click_on(app, text, 30)
}

/// As [`click_at`], on a screen `height` rows tall.
fn click_on(app: &mut App, text: &str, height: u16) -> Option<Action> {
    let buf = geometry::draw(100, height, |f, _, _| draw(f, app));
    let shown = geometry::text(&buf);
    let at = geometry::find(&buf, text).unwrap_or_else(|| panic!("no {text} in\n{shown}"));
    app.update(Action::Click(ratatui::layout::Position::new(
        at.start, at.row,
    )))
}

/// Click `text` and carry out what it leads to, down to the last action.
fn click(app: &mut App, text: &str) {
    let mut next = click_at(app, text);
    while let Some(action) = next {
        next = app.update(action);
    }
}

/// A track playing, of the hundred seconds `some_tracks` gives each.
fn playing() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two"]);
    app.queue = crate::playback::Queue::new(app.tracks.clone(), 0);
    app.now_playing.track = Some(app.tracks[0].clone());
    app.now_playing.playing = true;
    app
}

#[test]
fn a_click_on_an_entry_of_the_nav_goes_to_its_section() {
    let mut app = signed_in(sidebar::Section::Music);
    click(&mut app, "Albums");
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Albums));
    click(&mut app, "Settings");
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Settings));
}

#[test]
fn a_click_on_the_bar_s_shuffle_and_repeat_turns_them_on_and_on_play_pauses() {
    let mut app = playing();
    click(&mut app, icons::shuffle());
    click(&mut app, icons::repeat());
    assert_shuffle_and_repeat_lit(&mut app, "clicked");
    // The play mark and a cell either side of it; its padding is none.
    let buf = geometry::draw(100, 30, |f, _, _| draw(f, &mut app));
    let play = geometry::find(&buf, icons::play()).expect("the play mark");
    for (x, pauses) in [(-2, false), (-1, true), (0, true), (1, true), (2, false)] {
        let at = ratatui::layout::Position::new(play.start.saturating_add_signed(x), play.row);
        let clicked = app.update(Action::Click(at));
        let paused = matches!(clicked, Some(Action::TogglePause));
        assert_eq!(paused, pauses, "{x} from the mark: {clicked:?}");
    }
}

#[test]
fn a_click_along_the_progress_bar_plays_the_track_from_as_far_along() {
    let mut app = playing();
    let buf = geometry::draw(100, 30, |f, _, _| draw(f, &mut app));
    // The bar lies between the times, two columns from each.
    let elapsed = geometry::find(&buf, "0:00").expect("the time played");
    let line = geometry::row(&buf, elapsed.row);
    let total = line.find("1:40").expect("the length, on the bar's row");
    let (start, end) = (elapsed.end + 2, line[..total].chars().count() as u16 - 2);
    let at = |x| ratatui::layout::Position::new(x, elapsed.row);
    let mut from = |x| match app.update(Action::Click(at(x))) {
        Some(Action::PlayFrom(to)) => Some(to.as_secs()),
        _ => None,
    };
    assert_eq!(from(start), Some(0));
    assert_eq!(from(start + (end - start) / 2), Some(50));
    assert_eq!(from(end), None, "past the bar");
}

#[test]
fn a_click_on_the_progress_bar_of_a_track_of_no_known_length_goes_nowhere() {
    // A fraction of nothing is the start: the song began again.
    let mut app = playing();
    let track = app.now_playing.track.as_mut().expect("a track");
    track.duration = std::time::Duration::ZERO;
    let buf = geometry::draw(100, 30, |f, _, _| draw(f, &mut app));
    let elapsed = geometry::find(&buf, "0:00").expect("the time played");
    let along = ratatui::layout::Position::new(elapsed.end + 10, elapsed.row);
    let clicked = app.update(Action::Click(along));
    assert!(clicked.is_none(), "{clicked:?}");
}

#[test]
fn a_box_or_a_pane_over_the_page_keeps_the_clicks_from_what_is_under_it() {
    // The help, a question, the Session box: each takes the keys of all
    // under it, and the clicks with them. The lyrics take the page's and
    // leave the bar, still in sight under them, its own.
    for (opens, bar) in [('?', false), ('N', false), ('U', false), ('L', true)] {
        let mut app = playing();
        let buf = geometry::draw(100, 30, |f, _, _| draw(f, &mut app));
        let spot = |text| {
            let at = geometry::find(&buf, text).expect(text);
            ratatui::layout::Position::new(at.start, at.row)
        };
        let (albums, shuffle) = (spot("Albums"), spot(icons::shuffle()));
        press_through(&mut app, KeyCode::Char(opens));
        let shown = geometry::draw(100, 30, |f, _, _| draw(f, &mut app));
        let shown = geometry::text(&shown);
        let clicked = app.update(Action::Click(albums));
        assert!(clicked.is_none(), "{opens}: {clicked:?}\n{shown}");
        let clicked = app.update(Action::Click(shuffle));
        let shuffled = matches!(clicked, Some(Action::ToggleShuffle));
        assert_eq!(shuffled, bar, "{opens}: {clicked:?}\n{shown}");
    }
}

#[test]
fn a_click_selects_a_row_of_a_track_list_and_a_second_click_plays_it() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two", "Three"]);
    assert!(click_at(&mut app, "Three").is_none());
    assert_eq!(app.tracklist.selected, 2);
    let played = click_at(&mut app, "Three");
    assert!(
        matches!(played, Some(Action::ActivateSelection)),
        "{played:?}"
    );
}

#[test]
fn a_second_click_on_a_row_of_the_queue_jumps_to_it() {
    let mut app = playing();
    press(&mut app, KeyCode::Char('Q'));
    assert!(click_at(&mut app, "Two").is_none());
    let jumped = click_at(&mut app, "Two");
    assert!(matches!(jumped, Some(Action::JumpInQueue(1))), "{jumped:?}");
}

#[test]
fn a_click_on_a_row_lets_go_of_the_filter_box_and_keeps_its_text() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Char('/'));
    for c in "thr".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert!(app.filtering);
    click_at(&mut app, "Three");
    assert!(!app.filtering, "the box let go");
    assert_eq!(app.filter_text(), "thr");
    assert_eq!(app.tracklist.selected, 0, "the only one kept");
}

#[test]
fn a_click_on_a_card_of_a_grid_opens_it() {
    let mut app = with_albums(3);
    click(&mut app, "Album 2");
    assert_eq!(app.open.as_ref().map(|o| o.title.as_str()), Some("Album 2"));
}

/// The home page with a row of one card, then one of twelve, too many for
/// the pane: it has arrows and a "See all".
fn with_a_long_row() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    let mut home = super::navigation::rows_of(&["Quick picks", "Mixes"]);
    home.rows[1].cards = (0..12)
        .map(|n| {
            let mut card = carousel::Card::new(format!("Mix {n}"), "Someone");
            card.target = Some(carousel::Target::Album(format!("mix-{n}")));
            card
        })
        .collect();
    app.update(Action::HomeLoaded(home));
    app
}

#[test]
fn a_click_on_a_card_of_a_row_of_the_home_page_opens_it() {
    let mut app = with_a_long_row();
    // Tall enough for the second row's titles.
    let mut next = click_on(&mut app, "Mix 2", 40);
    while let Some(action) = next {
        next = app.update(action);
    }
    assert_eq!(app.home.row, 1);
    assert_eq!(app.open.as_ref().map(|o| o.title.as_str()), Some("Mix 2"));
}

#[test]
fn a_click_on_a_row_s_arrows_moves_along_it_and_on_see_all_opens_it_whole() {
    let mut app = with_a_long_row();
    click(&mut app, "›");
    click(&mut app, "›");
    assert_eq!(app.home.rows[1].state.selected, 2);
    click(&mut app, "‹");
    assert_eq!((app.home.row, app.home.rows[1].state.selected), (1, 1));
    press(&mut app, KeyCode::Char('k'));
    click(&mut app, "See all");
    assert_eq!(app.open.as_ref().map(|o| o.title.as_str()), Some("Mixes"));
}

#[test]
fn a_click_on_see_all_or_an_arrow_of_a_row_of_an_artist_page_does_nothing() {
    let mut app = with_artist_open();
    // Enough of the second row for it to have arrows.
    let page = app.artist.page.as_mut().expect("the page");
    page.similar = vec![page.similar[0].clone(); 12];
    app.artist.section = artistview::Section::Albums.index();
    // The list the page was opened from, out of sight under it.
    app.artists = (0..3)
        .map(|n| crate::library::Artist {
            id: n.to_string(),
            name: format!("Followed {n}"),
            picture: None,
        })
        .collect();
    let buf = geometry::draw(100, 80, |f, _, _| draw(f, &mut app));
    let row = geometry::find(&buf, "Fans Also Like")
        .expect("the second row of cards")
        .row;
    let line = geometry::row(&buf, row);
    let mut click = |text| {
        let until = line.find(text).expect(text);
        let x = line[..until].chars().count() as u16;
        app.update(Action::Click(ratatui::layout::Position::new(x, row)))
    };
    let clicked = click("See all");
    assert!(clicked.is_none(), "{clicked:?}");
    click("\u{203a}");
    let hidden = app.grid_state_mut(sidebar::Section::Profiles).selected;
    assert_eq!(hidden, 0, "the arrow moved the list under the page");
}
