use super::*;

/// Draw `app` as a frame of the loop does, and click the first cell of
/// `text` on it.
fn click_at(app: &mut App, text: &str) -> Option<Action> {
    let buf = geometry::draw(100, 30, |f, _, _| draw(f, app));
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
