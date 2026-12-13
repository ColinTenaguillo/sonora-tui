//! A song's own page, on `w`: what is known about it and who is credited
//! on it, as Sonora's song page shows them.

use super::*;
use crate::library::{AboutArtist, CreditGroup, CreditRow, Day, Position, SongPage};

fn credit(group: CreditGroup, name: &str, roles: &str, artist: Option<&str>) -> CreditRow {
    CreditRow {
        group,
        name: name.into(),
        roles: roles.into(),
        artist: artist.map(str::to_owned),
    }
}

/// The page of `track` as a service with all of it answers.
fn page_of(track: crate::domain::Track) -> SongPage {
    SongPage {
        album: Some("Kind of Blue".into()),
        released: Some(Day {
            year: 1959,
            month: Some(8),
            day: Some(17),
        }),
        plays: Some(1_234_567),
        position: Some(Position { disc: 1, track: 1 }),
        label: Some("Columbia".into()),
        popularity: Some(87),
        album_artist: None,
        genres: vec!["Jazz".into()],
        tempo: Some(136),
        tags: Vec::new(),
        moods: Vec::new(),
        languages: vec!["zxx".into()],
        credits: vec![
            credit(
                CreditGroup::Performance,
                "Miles Davis",
                "Main artist",
                Some("ar-1"),
            ),
            credit(CreditGroup::Writing, "Bill Evans", "Composer", None),
        ],
        artist: Some(AboutArtist {
            name: "Miles Davis".into(),
            biography: Some("Born in Alton, Illinois.".into()),
        }),
        copyright: Some("© 1959 Columbia Records".into()),
        track,
    }
}

/// On Tracks, `w` on the second track, and its page let in.
fn on_its_page() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta", "Gamma", "Alpha"]);
    press(&mut app, KeyCode::Char('j'));
    let gamma = app.tracks[1].clone();
    press(&mut app, KeyCode::Char('w'));
    let request = open_request(&app);
    let page = Box::new(page_of(gamma));
    app.update(Action::SongLoaded { request, page });
    assert_eq!(app.showing(), Showing::Song);
    app
}

/// The pane's part of a drawn line, right of the sidebar.
fn pane(line: &str) -> &str {
    line.split('│').nth(1).unwrap_or_default()
}

/// Whether the pane's line above `text` is blank over it and to its left.
fn blank_before(screen: &str, text: &str) -> bool {
    let lines: Vec<&str> = screen.lines().collect();
    let at = lines.iter().position(|l| l.contains(text)).expect(text);
    let end = pane(lines[at]).find(text).expect(text) + text.len();
    pane(lines[at - 1])[..end].trim().is_empty()
}

/// The screen drawn at `width` by `height`.
fn buffer_in(app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let backend = ratatui::backend::TestBackend::new(width, height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    terminal.backend().buffer().clone()
}

/// What the screen draws in cells that `paint` picks, row by row.
fn painted(app: &mut App, paint: impl Fn(&ratatui::buffer::Cell) -> bool) -> String {
    let buffer = buffer_in(app, 120, 30);
    let area = buffer.area;
    let mut words = String::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if paint(&buffer[(x, y)]) {
                words.push_str(buffer[(x, y)].symbol());
            }
        }
    }
    words
}

fn drawn_in(app: &mut App, width: u16, height: u16) -> String {
    geometry::text(&buffer_in(app, width, height))
}

#[test]
fn w_opens_the_highlighted_song_s_page_and_escape_goes_back_to_it() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta", "Gamma", "Alpha"]);
    press(&mut app, KeyCode::Char('j'));
    let gamma = app.tracks[1].clone();
    press(&mut app, KeyCode::Char('w'));
    // Named while it is on its way.
    assert_eq!(app.showing(), Showing::Loading);
    assert!(drawn(&mut app).contains("Gamma"));
    let request = open_request(&app);
    let page = Box::new(page_of(gamma));
    app.update(Action::SongLoaded { request, page });
    let screen = drawn_at(&mut app, 120);
    for shown in [
        "SONG",
        "Gamma",
        "An Artist · Aug 17, 1959 · 1:40",
        "ABOUT THIS SONG",
        "Album       Kind of Blue",
        "Released    Aug 17, 1959",
        "Streams     1,234,567",
        "Position    Track 1",
        "Label       Columbia",
        "Popularity  87%",
        "GENRES & DETAILS",
        "Tempo     136 BPM",
        "Language  No linguistic content",
        "Content   Clean",
        "CREDITS",
        "Performers",
        "Miles Davis  Main artist",
        "Composition & lyrics",
        "Bill Evans  Composer",
        "ABOUT THE ARTIST",
        "Born in Alton, Illinois.",
        "© 1959 Columbia Records",
    ] {
        assert!(screen.contains(shown), "{shown:?} in\n{screen}");
    }
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
}

#[test]
fn a_song_with_few_facts_lists_them_under_one_heading_and_a_narrow_pane_stacks_the_credits() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    (page.plays, page.popularity, page.tempo) = (None, None, None);
    page.languages.clear();
    // Performers alone are not headed as such.
    page.credits.truncate(1);
    // Album, released, position, label, genres and content: six, the
    // most Sonora lists under one heading.
    let screen = drawn_at(&mut app, 120);
    assert!(screen.contains("ABOUT THIS SONG"), "{screen}");
    assert!(!screen.contains("GENRES & DETAILS"), "{screen}");
    assert!(!screen.contains("Performers"), "{screen}");
    assert!(screen.contains("Content   Clean"), "{screen}");
    // Beside the facts where there is room, under them where not.
    let beside = |screen: &str| {
        screen
            .lines()
            .any(|l| l.contains("ABOUT THIS SONG") && l.contains("CREDITS"))
    };
    assert!(beside(&screen), "{screen}");
    let narrow = drawn_in(&mut app, 70, 40);
    assert!(narrow.contains("CREDITS") && !beside(&narrow), "{narrow}");
    assert!(blank_before(&narrow, "CREDITS"), "{narrow}");
}

#[test]
fn enter_plays_the_song_and_opens_the_page_of_a_credit_that_has_one() {
    let mut app = on_its_page();
    let request = open_request(&app);
    // On the song itself, enter plays it, and it alone.
    let enter = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(enter, Some(Action::ActivateSelection)),
        "{enter:?}"
    );
    let (list, at, _) = app.selected_list();
    let titles: Vec<_> = list.iter().map(|t| t.title.as_str()).collect();
    assert_eq!((titles, at), (vec!["Gamma"], 0));
    // Down to a credit with a page: enter opens it.
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert_eq!(opened, Some(Collection::Artist("ar-1".into())));
    assert_eq!(app.showing(), Showing::Loading);
    // Back, to the page as it was: not asked for again, and down to a
    // credit without a page: nothing.
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.showing(), Showing::Song);
    assert_eq!(open_request(&app), request);
    press(&mut app, KeyCode::Char('j'));
    assert!(key(&mut app, KeyCode::Enter).is_none());
    // The song's keys work from anywhere on its page: its album, its
    // favourite, its queue.
    assert_eq!(
        app.selected_track().map(|t| t.title).as_deref(),
        Some("Gamma")
    );
}

#[test]
fn the_cursor_lights_the_song_or_the_credit_it_is_on() {
    let mut app = on_its_page();
    let (selection, accent) = (app.palette.selection, app.palette.accent);
    // A credit with a page to open reads as a link.
    let linked = painted(&mut app, |cell| cell.fg == accent);
    assert!(
        linked.contains("Miles Davis") && !linked.contains("Bill Evans"),
        "{linked}"
    );
    assert!(painted(&mut app, |cell| cell.bg == selection).contains("Gamma"));
    press(&mut app, KeyCode::Char('j'));
    let shown = painted(&mut app, |cell| cell.bg == selection);
    assert!(
        shown.contains("Miles Davis  Main artist") && !shown.contains("Gamma"),
        "{shown}"
    );
}

#[test]
fn j_reads_on_past_the_last_credit_and_k_comes_back_to_it() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    let born = (1..=30)
        .map(|n| format!("Line {n} of the life."))
        .collect::<Vec<_>>();
    page.artist.as_mut().expect("its artist").biography = Some(born.join("\n"));
    let screen = drawn_in(&mut app, 120, 30);
    assert!(!screen.contains("© 1959"), "{screen}");
    for _ in 0..60 {
        press(&mut app, KeyCode::Char('j'));
        drawn_in(&mut app, 120, 30);
    }
    let screen = drawn_in(&mut app, 120, 30);
    assert!(
        screen.contains("© 1959") && screen.contains("Line 30"),
        "{screen}"
    );
    assert_eq!(app.song.cursor, 2, "on the last credit");
    // Up again: back to the credit read past, then on up from it.
    press(&mut app, KeyCode::Char('k'));
    let screen = drawn_in(&mut app, 120, 30);
    assert!(screen.contains("Bill Evans"), "{screen}");
    assert_eq!(app.song.cursor, 2);
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.song.cursor, 1);
}

#[test]
fn w_opens_a_song_named_as_the_album_it_is_on_but_not_a_station_or_the_page_shown() {
    let mut app = on_its_page();
    assert!(
        key(&mut app, KeyCode::Char('w')).is_none(),
        "the song shown"
    );
    // The title track, on its album's page: another view.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Thriller"]);
    app.open = app.heading_only("Thriller".into());
    app.open.as_mut().expect("its heading").target = Some(Collection::Album("al".into()));
    let w = key(&mut app, KeyCode::Char('w'));
    assert!(matches!(w, Some(Action::OpenSong)), "{w:?}");
    // A radio station has no page.
    let mut app = signed_in(sidebar::Section::Tracks);
    let station = music::RadioStation {
        id: "st-1".into(),
        name: "FIP".into(),
        ..Default::default()
    };
    app.tracks = vec![crate::catalogue::Session::station_track(&station)];
    assert!(key(&mut app, KeyCode::Char('w')).is_none());
}

#[test]
fn a_song_s_page_that_lands_after_it_was_left_is_dropped() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta"]);
    let beta = app.tracks[0].clone();
    press(&mut app, KeyCode::Char('w'));
    let request = open_request(&app);
    press(&mut app, KeyCode::Esc);
    let page = Box::new(page_of(beta.clone()));
    app.update(Action::SongLoaded { request, page });
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
    // Nor is it let into the page of another song, asked for since.
    app.tracks = some_tracks(&["Beta", "Gamma"]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('w'));
    let page = Box::new(page_of(beta));
    app.update(Action::SongLoaded { request, page });
    assert_eq!(app.showing(), Showing::Loading);
}

#[test]
fn every_fact_the_service_gives_is_listed_and_every_group_of_credits_headed() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    page.track.explicit = true;
    page.track.isrc = Some("USSM15900113".into());
    page.album_artist = Some("The Miles Davis Sextet".into());
    page.tags = vec!["modal".into(), "cool".into()];
    page.moods = vec!["calm".into()];
    page.languages = vec!["fr".into(), "xx".into()];
    page.album =
        Some("Kind of Blue (Legacy Edition, remastered in 2008 from the session tapes)".into());
    page.credits.extend([
        credit(CreditGroup::Production, "Teo Macero", "Producer", None),
        credit(
            CreditGroup::Production,
            "Fred Plaut",
            "Recording engineer",
            None,
        ),
        credit(CreditGroup::Source, "Sony", "Publisher", None),
    ]);
    // No biography: Sonora points at the artist's releases instead.
    page.artist.as_mut().expect("its artist").biography = Some(" ".into());
    let screen = drawn_in(&mut app, 120, 40);
    for shown in [
        "Gamma E",
        "Album artist  The Miles Davis Sextet",
        "ISRC          USSM15900113",
        "Tags      modal, cool",
        "Moods     calm",
        "Language  French, xx",
        "Content   Explicit",
        "Production & engineering",
        "Teo Macero  Producer",
        "Sources",
        "Sony  Publisher",
        "Explore the artist's popular songs and releases.",
    ] {
        assert!(screen.contains(shown), "{shown:?} in\n{screen}");
    }
    assert_eq!(screen.matches("Production & engineering").count(), 1);
    assert!(blank_before(&screen, "GENRES & DETAILS"), "{screen}");
    // The album's long name is cut where the credits begin, which stand in
    // a column of their own.
    let column = |text: &str| {
        let line = pane(screen.lines().find(|l| l.contains(text)).expect(text));
        line.find(text).map(|at| line[..at].chars().count())
    };
    assert!(screen.contains("Kind of Blue (Legacy"), "{screen}");
    assert!(!screen.contains("session tapes"), "{screen}");
    for text in ["Performers", "Miles Davis", "Teo Macero", "Sony"] {
        assert_eq!(column(text), column("CREDITS"), "{text} in\n{screen}");
    }
}

#[test]
fn the_song_s_cover_stands_beside_its_name() {
    let column = |app: &mut App| {
        let screen = drawn_at(app, 120);
        let line = screen
            .lines()
            .find(|l| l.contains("SONG"))
            .expect("its eyebrow");
        pane(line).find("SONG").expect("SONG")
    };
    // How far under the eyebrow the page goes on.
    let under = |app: &mut App| {
        let screen = drawn_at(app, 120);
        let row = |text: &str| screen.lines().position(|l| l.contains(text));
        Option::zip(row("ABOUT THIS SONG"), row("SONG")).map(|(facts, song)| facts - song)
    };
    let mut app = on_its_page();
    let bare = column(&mut app);
    assert_eq!(bare, 1, "where the pane begins");
    let placeholder = app.palette.placeholder;
    let stand_in = |app: &mut App| painted(app, |cell| cell.bg == placeholder).chars().count();
    let before = stand_in(&mut app);
    assert_eq!(under(&mut app), Some(4));
    let page = app.song.page.as_mut().expect("its page");
    page.track.cover = Some("https://covers.example/kind-of-blue.jpg".into());
    // The cover six rows high, square, then two columns to the name.
    let width = usize::from(carousel::square_width(6));
    assert_eq!(
        column(&mut app),
        bare + width + 2,
        "the name moved over for it"
    );
    assert_eq!(
        stand_in(&mut app) - before,
        width * 6,
        "a square, not a disc"
    );
    assert_eq!(under(&mut app), Some(7), "the page goes on under the cover");
}

#[test]
fn a_short_narrow_pane_scrolls_to_the_credit_the_cursor_is_on_and_back_to_the_top() {
    let mut app = on_its_page();
    let screen = drawn_in(&mut app, 70, 24);
    assert!(!screen.contains("Bill Evans"), "{screen}");
    for _ in 0..2 {
        press(&mut app, KeyCode::Char('j'));
        drawn_in(&mut app, 70, 24);
    }
    let screen = drawn_in(&mut app, 70, 24);
    assert!(
        screen.contains("Bill Evans") && !screen.contains("ABOUT THIS SONG"),
        "{screen}"
    );
    for _ in 0..2 {
        press(&mut app, KeyCode::Char('k'));
        drawn_in(&mut app, 70, 24);
    }
    let screen = drawn_in(&mut app, 70, 24);
    assert!(screen.contains("ABOUT THIS SONG"), "{screen}");
}

#[test]
fn the_song_s_page_opens_on_the_key_it_was_rebound_to() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta"]);
    let beta = app.tracks[0].id.clone();
    let binds = [("song".to_string(), "U".to_string())]
        .into_iter()
        .collect();
    app.keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
    press(&mut app, KeyCode::Char('U'));
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert_eq!(opened, Some(Collection::Song(beta)));
}

#[test]
fn on_a_title_track_s_page_c_and_a_open_what_share_its_name() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    (page.track.album, page.track.artist) = ("Gamma".into(), "Gamma".into());
    page.credits[0] = credit(
        CreditGroup::Performance,
        "Gamma",
        "Main artist",
        Some("ar-9"),
    );
    let c = key(&mut app, KeyCode::Char('c'));
    assert!(matches!(c, Some(Action::FetchTrackAlbum(_))), "{c:?}");
    let a = key(&mut app, KeyCode::Char('a'));
    assert!(matches!(a, Some(Action::FetchTrackArtist(_))), "{a:?}");
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert_eq!(opened, Some(Collection::Artist("ar-9".into())));
}

#[test]
fn a_song_s_page_closes_once_its_file_is_deleted() {
    let mut app = on_its_page();
    let id = app.song.page.as_ref().expect("its page").track.id.clone();
    let deleted = |id: &crate::domain::TrackId| Action::FileDeleted {
        id: id.clone(),
        title: "Gamma".into(),
    };
    // Another file: the page stays.
    let other = app.update(deleted(&crate::domain::TrackId::from(999)));
    assert!(other.is_none());
    assert_eq!(app.showing(), Showing::Song);
    let close = app.update(deleted(&id)).expect("the page closed");
    app.update(close);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
    // With nothing left under it in the history, too.
    let mut app = on_its_page();
    app.back.clear();
    let close = app.update(deleted(&id)).expect("the page closed");
    app.update(close);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
}

#[test]
fn a_credit_just_under_the_pane_is_scrolled_to_and_no_further() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    page.credits.insert(
        1,
        credit(CreditGroup::Performance, "Wynton Kelly", "Piano", None),
    );
    // The pane's last row, above the line over the player.
    let bottom = |screen: &str| {
        let lines: Vec<&str> = screen.lines().collect();
        let rule = lines
            .iter()
            .position(|l| l.starts_with('─'))
            .expect("the rule");
        lines[rule - 1].to_owned()
    };
    for name in ["Miles Davis", "Wynton Kelly", "Bill Evans"] {
        press(&mut app, KeyCode::Char('j'));
        let screen = drawn_in(&mut app, 70, 24);
        assert!(
            bottom(&screen).contains(name),
            "{name} at the bottom of\n{screen}"
        );
    }
}

#[test]
fn a_tiny_terminal_draws_the_page_without_a_fault() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    page.track.cover = Some("https://covers.example/kind-of-blue.jpg".into());
    for (width, height) in [(30, 3), (32, 6), (40, 8), (45, 12), (60, 2)] {
        drawn_in(&mut app, width, height);
    }
}

#[test]
fn a_page_longer_than_the_pane_has_a_scrollbar_beside_what_scrolls() {
    // The pane's last column, row by row, down to the rule over the player.
    let last_column = |app: &mut App, width: u16, height: u16| {
        let buffer = buffer_in(app, width, height);
        let rule = (0..height)
            .find(|&y| buffer[(0, y)].symbol() == "─")
            .expect("the rule");
        (0..rule)
            .map(|y| buffer[(width - 1, y)].symbol().to_owned())
            .collect::<Vec<_>>()
    };
    let mut app = on_its_page();
    // A biography long enough to run into the last column if it could.
    let page = app.song.page.as_mut().expect("its page");
    page.artist = Some(AboutArtist {
        name: "Miles Davis".into(),
        biography: Some("x".repeat(400)),
    });
    let column = last_column(&mut app, 70, 24);
    // The hero stays put above the page, so the bar starts under it and
    // the blank line after it.
    assert!(column[..4].iter().all(|cell| cell == " "), "{column:?}");
    let bar = &column[4..];
    assert!(
        bar.iter().all(|cell| cell == "█" || cell == "║"),
        "only the bar in its column: {column:?}"
    );
    assert_eq!(bar.first().map(String::as_str), Some("█"), "at the top");
    for _ in 0..40 {
        press(&mut app, KeyCode::Char('j'));
        last_column(&mut app, 70, 24);
    }
    let column = last_column(&mut app, 70, 24);
    // Read down no further than the page goes: its last line on the
    // pane's, with no blank under it.
    let screen = drawn_in(&mut app, 70, 24);
    let lines: Vec<&str> = screen.lines().collect();
    let rule = lines
        .iter()
        .position(|l| l.starts_with('─'))
        .expect("the rule");
    assert!(
        lines[rule - 1].contains("© 1959 Columbia Records"),
        "{screen}"
    );
    assert_eq!(
        column.last().map(String::as_str),
        Some("█"),
        "at the end: {column:?}"
    );
    assert_eq!(column[4], "║", "{column:?}");
    // A page that fits has none: a bar the length of the pane would say
    // there is more.
    let mut app = on_its_page();
    let column = last_column(&mut app, 160, 60);
    assert!(column.iter().all(|cell| cell == " "), "{column:?}");
}
