use super::playback::{highlighted, said, titled, with_mine_holding};
use super::*;

/// The titles of the rows drawn as picked, top down.
fn picked(app: &mut App) -> Vec<String> {
    let text = drawn(app);
    let title = |row: &str| {
        let mut cells = row.split("  ").map(str::trim);
        cells.find(|cell| !cell.is_empty()).map(String::from)
    };
    text.lines()
        .filter_map(|line| line.split_once(icons::picked()))
        .filter_map(|(_, row)| title(row))
        .collect()
}

fn ctrl(app: &mut App, letter: char) -> Option<Action> {
    app.on_key(KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL))
}

/// The queue's rows, by title.
fn queued(app: &App) -> Vec<String> {
    let title = |(track, _): &(&crate::domain::Track, _)| track.title.clone();
    app.queue.entries().iter().map(title).collect()
}

/// The title of the highlighted row as drawn, numbered or picked.
fn cursor(app: &mut App) -> String {
    let text = drawn(app);
    let title = |line: &str| {
        let (_, row) = line.split_once('▐')?;
        let mut cells = row.split("  ").map(str::trim);
        let mut cells = cells.by_ref().filter(|cell| !cell.is_empty());
        let first = cells.next()?;
        let a_row = first == icons::picked() || first.parse::<usize>().is_ok();
        cells.next().filter(|_| a_row).map(String::from)
    };
    let found = text.lines().find_map(title);
    found.unwrap_or_else(|| panic!("no row highlighted\n{text}"))
}

/// The first and the third of Mine's three tracks picked, the cursor on
/// the third.
fn with_one_and_three_picked() -> App {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    app
}

#[test]
fn v_picks_the_row_and_steps_down_and_escape_lets_the_picks_go_before_it_steps_back() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(highlighted(&mut app), "2 Two", "on the next, for its v");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["One", "Three"]);
    // On a picked row it lets it go: the last row, which the cursor
    // cannot step off.
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["One"]);

    assert!(key(&mut app, KeyCode::Esc).is_none(), "escape stays");
    assert!(picked(&mut app).is_empty(), "and lets them go");
    let then = key(&mut app, KeyCode::Esc);
    assert!(matches!(then, Some(Action::GoBack)), "{then:?}");
}

#[test]
fn a_pick_is_of_the_track_and_stays_with_it_through_a_sort_and_a_filter() {
    let mut app = with_mine_holding(&["Bravo", "Alpha", "Charlie"]);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["Bravo"]);
    // By title the first row is Alpha's, which nobody picked.
    press(&mut app, KeyCode::Char('O'));
    assert_eq!(picked(&mut app), ["Bravo"]);
    assert_eq!(cursor(&mut app), "Bravo");
    press(&mut app, KeyCode::Up);
    assert_eq!(highlighted(&mut app), "1 Alpha");

    // Filtered out of sight it is picked still, and e queues what is
    // highlighted and drawn, not it.
    press(&mut app, KeyCode::Char('/'));
    for letter in "alp".chars() {
        press(&mut app, KeyCode::Char(letter));
    }
    press(&mut app, KeyCode::Enter);
    assert!(picked(&mut app).is_empty());
    press(&mut app, KeyCode::Char('/'));
    for _ in 0..3 {
        press(&mut app, KeyCode::Backspace);
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(picked(&mut app), ["Bravo"]);

    // One of two copies picked is not the other.
    let mut app = with_mine_holding(&["Twice", "Other", "Twice"]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    let page = drawn(&mut app);
    assert_eq!(picked(&mut app), ["Twice"], "{page}");
    assert_eq!(cursor(&mut app), "Twice", "the third row, not the first");
}

#[test]
fn what_was_played_is_picked_still_once_another_track_joins_the_history() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let played = titled(&["First", "Second", "Third"]);
    app.queue.remember(&played[0]);
    app.queue.remember(&played[1]);
    press(&mut app, KeyCode::Char('H'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["First"]);
    // Every row steps down for the newest.
    app.queue.remember(&played[2]);
    assert_eq!(picked(&mut app), ["First"]);
}

#[test]
fn v_on_the_last_track_of_a_page_stays_in_its_tracks_and_nothing_is_picked_under_a_biography() {
    let mut app = with_artist_open();
    let page = app.artist.page.as_mut().expect("the page");
    page.top_tracks = titled(&["One More Time", "Aerodynamic"]);
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["One More Time", "Aerodynamic"]);
    // Still in the tracks, where e is theirs: a step further is an
    // album's card, which e would queue instead.
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(said(&app), "2 tracks — next");

    // The biography is drawn over them: v picks nothing from under it.
    app.artist.bio_open = true;
    press(&mut app, KeyCode::Char('v'));
    app.artist.bio_open = false;
    assert!(picked(&mut app).is_empty());
}

#[test]
fn ctrl_a_picks_every_row_of_the_list_on_screen() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    assert!(ctrl(&mut app, 'a').is_none());
    assert_eq!(picked(&mut app), ["One", "Two", "Three"]);
    // In the queue too, whose rows are its own.
    app.queue = crate::playback::Queue::new(some_tracks(&["Playing", "After"]), 0);
    press(&mut app, KeyCode::Char('Q'));
    assert!(picked(&mut app).is_empty());
    ctrl(&mut app, 'a');
    assert_eq!(picked(&mut app), ["Playing", "After"]);
}

#[test]
fn e_and_capital_e_queue_every_picked_track_in_the_lists_order_and_the_picks_go() {
    let mut app = with_one_and_three_picked();
    app.queue = crate::playback::Queue::new(some_tracks(&["Playing", "After"]), 0);
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(said(&app), "2 tracks — next");
    assert_eq!(queued(&app), ["Playing", "One", "Three", "After"]);
    assert!(picked(&mut app).is_empty());

    ctrl(&mut app, 'a');
    press(&mut app, KeyCode::Char('E'));
    assert_eq!(said(&app), "3 tracks — queued");
    let rows = queued(&app);
    assert_eq!(rows[4..], ["One", "Two", "Three"], "{rows:?}");

    // One picked is said by its name, and is the one queued, wherever
    // the cursor went since.
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(highlighted(&mut app), "3 Three");
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(said(&app), "Two — next");
    // After those asked for before it.
    assert_eq!(queued(&app)[..4], ["Playing", "One", "Three", "Two"]);
}

#[test]
fn p_adds_every_picked_track_once_to_the_playlist_chosen() {
    use playlistedit::{Addable, Edit};
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = titled(&["One", "Two", "One", "Three", "A file"]);
    // One the service gives no id, which names nothing to add.
    app.tracks[4].id = crate::domain::TrackId(String::new());
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    ctrl(&mut app, 'a');
    press(&mut app, KeyCode::Char('P'));
    let text = drawn(&mut app);
    assert!(text.contains("Add 3 tracks to a playlist"), "{text}");
    press(&mut app, KeyCode::Down);
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Edit(Edit::AddTo {
            uuid,
            what: Addable::Picked(ids),
            ..
        })) => {
            let ids: Vec<&str> = ids.iter().map(|id| id.0.as_str()).collect();
            assert_eq!((uuid.as_str(), ids), ("mine", vec!["One", "Two", "Three"]));
        }
        other => panic!("expected the three into Mine, got {other:?}"),
    }
    assert!(
        picked(&mut app).is_empty(),
        "added, they are picked no more"
    );

    // Into a new playlist the same, named in place.
    ctrl(&mut app, 'a');
    press(&mut app, KeyCode::Char('P'));
    press(&mut app, KeyCode::Enter);
    let text = drawn(&mut app);
    assert!(text.contains("A new playlist for 3 tracks"), "{text}");
    press(&mut app, KeyCode::Char('N'));
    let made = key(&mut app, KeyCode::Enter);
    let then_add = match &made {
        Some(Action::Edit(Edit::Create { then_add, .. })) => then_add.as_ref(),
        _ => None,
    };
    assert!(
        matches!(then_add, Some(Addable::Picked(ids)) if ids.len() == 3),
        "{made:?}"
    );
    assert!(picked(&mut app).is_empty());
}
