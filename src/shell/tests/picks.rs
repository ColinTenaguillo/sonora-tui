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

pub(super) fn ctrl(app: &mut App, letter: char) -> Option<Action> {
    app.on_key(KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL))
}

/// The queue's rows, by title.
fn queued(app: &App) -> Vec<String> {
    let title = |(track, _): &(&crate::domain::Track, _)| track.title.clone();
    app.queue.entries().iter().map(title).collect()
}

/// The open list's tracks, by title.
fn titles(app: &App) -> Vec<String> {
    app.tracks.iter().map(|track| track.title.clone()).collect()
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

/// A queue of four open, the first playing and the cursor on it.
fn with_the_queue_open() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.queue = crate::playback::Queue::new(titled(&["Playing", "One", "Two", "Three"]), 0);
    press(&mut app, KeyCode::Char('Q'));
    app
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

    // Filtered out of sight it is picked still.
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
fn v_and_x_act_on_the_row_lit_in_a_sorted_playlist_not_on_its_place_in_the_playlists_own_order() {
    for pick in [false, true] {
        let mut app = with_mine_holding(&["Bravo", "Alpha", "Charlie"]);
        assert_eq!(highlighted(&mut app), "1 Bravo");
        press(&mut app, KeyCode::Char('O'));
        assert_eq!(highlighted(&mut app), "1 Alpha");
        if pick {
            press(&mut app, KeyCode::Char('v'));
            assert_eq!(picked(&mut app), ["Alpha"]);
        }
        press(&mut app, KeyCode::Char('x'));
        assert_eq!(said(&app), "Removed Alpha from Road · u to undo");
        assert_eq!(titles(&app), ["Bravo", "Charlie"]);
    }
}

#[test]
fn e_queues_the_row_lit_under_a_filter_not_a_pick_the_filter_hides() {
    let mut app = with_mine_holding(&["Bravo", "Alpha", "Charlie"]);
    app.queue = crate::playback::Queue::new(some_tracks(&["Playing"]), 0);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["Bravo"]);
    press(&mut app, KeyCode::Char('/'));
    for letter in "alp".chars() {
        press(&mut app, KeyCode::Char(letter));
    }
    press(&mut app, KeyCode::Enter);
    assert!(picked(&mut app).is_empty(), "out of sight");
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(said(&app), "Alpha — next");
    assert_eq!(queued(&app), ["Playing", "Alpha"]);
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

#[test]
fn p_with_a_library_of_thousands_picked_opens_its_box_at_once() {
    let mut app = signed_in(sidebar::Section::Tracks);
    // Ids as long as each other, as one service's are: none is told from
    // the next by its length.
    let song = |n: u32| crate::domain::Track {
        id: crate::domain::TrackId(format!("{n:022}")),
        ..crate::domain::Track::sample("Song", "An Artist", Duration::from_secs(100))
    };
    app.tracks = (0..20_000).map(song).collect();
    let timed = || {
        let picking = std::time::Instant::now();
        ctrl(&mut app, 'a');
        let picking = picking.elapsed();
        let asking = std::time::Instant::now();
        press(&mut app, KeyCode::Char('P'));
        let asking = asking.elapsed();
        let text = drawn(&mut app);
        assert!(text.contains("Add 20000 tracks to a playlist"), "{text}");
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Esc);
        [picking, asking]
    };
    let [picking, asking] = crate::shortest_of_three(timed);
    // Both go through the list once: P takes about twice as long, eleven
    // times on a machine out of memory. With each track looked for among
    // those before it, it takes some fifty times longer.
    assert!(asking < picking * 25, "{asking:?} against {picking:?}");
}

#[test]
fn angle_brackets_move_the_picked_rows_of_a_playlist_together_and_the_service_hears_the_order() {
    let mut app = with_mine_holding(&["One", "Two", "Three", "Four", "Five"]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["Two", "Four"]);

    // Down: together, a row below where the last of them was.
    let asked = key(&mut app, KeyCode::Char('>'));
    let down = ["One", "Three", "Five", "Two", "Four"];
    assert!(
        matches!(&asked, Some(Action::ReorderPlaylist { seen, wanted, .. })
            if seen[..] == ["One", "Two", "Three", "Four", "Five"] && wanted[..] == down),
        "{asked:?}"
    );
    assert_eq!(titles(&app), down);
    assert_eq!(picked(&mut app), ["Two", "Four"], "picked still, there");
    assert_eq!(cursor(&mut app), "Four", "the cursor on the one ahead");

    // Up: a row above where the first of them is. The service has the
    // last order to answer before it hears the next.
    assert!(key(&mut app, KeyCode::Char('<')).is_none());
    assert_eq!(titles(&app), ["One", "Three", "Two", "Four", "Five"]);
    assert_eq!(cursor(&mut app), "Two");
    key(&mut app, KeyCode::Char('<'));
    key(&mut app, KeyCode::Char('<'));
    let top = ["Two", "Four", "One", "Three", "Five"];
    assert_eq!(titles(&app), top);
    // At the top there is nowhere further up to go.
    key(&mut app, KeyCode::Char('<'));
    assert_eq!(titles(&app), top);
    assert_eq!(picked(&mut app), ["Two", "Four"]);

    // The answer to the first sends the last made, from what it took.
    let then = app.update(Action::PlaylistReordered {
        uuid: "mine".into(),
        wanted: down.map(String::from).to_vec(),
        refused: None,
    });
    assert!(
        matches!(&then, Some(Action::ReorderPlaylist { seen, wanted, .. })
            if seen[..] == down && wanted[..] == top),
        "{then:?}"
    );
}

#[test]
fn angle_brackets_move_the_highlighted_row_of_the_queue_or_those_picked_among_what_is_to_come() {
    let mut app = with_the_queue_open();
    // What plays stays where it plays, and the key says so.
    press(&mut app, KeyCode::Char('>'));
    assert_eq!(queued(&app), ["Playing", "One", "Two", "Three"]);
    assert_eq!(said(&app), "only what is still to come moves");

    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('>'));
    assert_eq!(queued(&app), ["Playing", "Two", "One", "Three"]);
    assert_eq!(cursor(&mut app), "One", "the cursor goes with it");

    // Two and Three, to the top of what is to come and no higher.
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["Two", "Three"]);
    press(&mut app, KeyCode::Char('<'));
    assert_eq!(queued(&app), ["Playing", "Two", "Three", "One"]);
    assert_eq!(picked(&mut app), ["Two", "Three"], "picked still, there");
    assert_eq!(cursor(&mut app), "Two");
    press(&mut app, KeyCode::Char('<'));
    assert_eq!(queued(&app), ["Playing", "Two", "Three", "One"]);
}

#[test]
fn a_copy_of_a_song_moved_past_the_other_is_the_one_picked_still() {
    let mut app = with_mine_holding(&["Twice", "Other", "Twice"]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    key(&mut app, KeyCode::Char('<'));
    key(&mut app, KeyCode::Char('<'));
    assert_eq!(titles(&app), ["Twice", "Twice", "Other"]);
    // The one that moved is the first of the two now, and the marked one.
    let text = drawn(&mut app);
    let marked: Vec<bool> = (text.lines().filter(|line| line.contains("Twice")))
        .map(|line| line.contains(icons::picked()))
        .collect();
    assert_eq!(marked, [true, false], "{text}");
}

#[test]
fn a_row_picked_that_cannot_move_stays_and_the_others_go_one_step() {
    let mut app = with_the_queue_open();
    // What plays, picked with the last row.
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["Playing", "Three"]);
    press(&mut app, KeyCode::Char('<'));
    // One row up, not to the top of what is to come.
    assert_eq!(queued(&app), ["Playing", "One", "Three", "Two"]);
    assert_eq!(picked(&mut app), ["Playing", "Three"], "both picked still");
}

#[test]
fn x_takes_every_picked_row_out_of_a_playlist_and_u_puts_them_all_back() {
    let mut app = with_one_and_three_picked();
    assert!(key(&mut app, KeyCode::Char('x')).is_none(), "held back");
    assert_eq!(said(&app), "Removed 2 tracks from Road · u to undo");
    assert_eq!(titles(&app), ["Two"]);
    let page = drawn(&mut app);
    assert!(!page.contains("Three"), "{page}");
    assert!(picked(&mut app).is_empty());

    press(&mut app, KeyCode::Char('u'));
    assert_eq!(titles(&app), ["One", "Two", "Three"]);
}

#[test]
fn x_in_the_queue_asks_for_every_picked_row_and_leaves_the_cursor_where_the_first_was() {
    let mut app = with_the_queue_open();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(picked(&mut app), ["One", "Three"]);
    let asked = key(&mut app, KeyCode::Char('x'));
    assert!(
        matches!(&asked, Some(Action::RemoveQueued(rows)) if rows[..] == [1, 3]),
        "{asked:?}"
    );
    assert!(picked(&mut app).is_empty());
    assert_eq!(cursor(&mut app), "One");
}
