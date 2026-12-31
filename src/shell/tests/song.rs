//! A song's own page, on `w`: the album it stands on, who is credited on
//! it and its small print, as Sonora's song page shows them.

use super::*;
use crate::library::{Audience, CreditGroup, Day, Fan, Person, Place, SongPage};

/// A group of the credits: its roles, and who holds them with the page
/// each has.
fn group(roles: &str, people: &[(&str, Option<&str>)]) -> CreditGroup {
    let person = |(name, artist): &(&str, Option<&str>)| Person {
        name: (*name).into(),
        artist: artist.map(str::to_owned),
    };
    CreditGroup {
        roles: roles.into(),
        people: people.iter().map(person).collect(),
    }
}

/// An album of `count` songs with `track` at `at`, numbered from one.
fn on_an_album_of(count: usize, at: usize, track: &crate::domain::Track) -> Place {
    let titles: Vec<String> = (1..=count).map(|n| format!("Cut {n}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut tracks = some_tracks(&titles);
    for (n, listed) in tracks.iter_mut().enumerate() {
        listed.id = crate::domain::TrackId::from(900 + n as u64);
    }
    tracks[at] = track.clone();
    Place {
        numbers: (1..=count as u32).collect(),
        tracks,
        at,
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
        place: Some(on_an_album_of(3, 1, &track)),
        label: Some("Columbia".into()),
        album_artist: None,
        chips: vec!["Jazz".into()],
        tempo: Some(136),
        languages: vec!["zxx".into()],
        credits: vec![
            group("Main artist", &[("Miles Davis", Some("ar-1"))]),
            group("Composer", &[("Bill Evans", None)]),
        ],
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

/// `j`, so many times.
fn down(app: &mut App, steps: usize) {
    for _ in 0..steps {
        press(app, KeyCode::Char('j'));
    }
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

#[test]
fn every_explicit_song_on_the_page_wears_the_mark_of_the_icon_set_in_use() {
    let fixed = icons::Fixed::at(true);
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    page.track.explicit = true;
    page.place.as_mut().expect("its album").tracks[0].explicit = true;
    let mut like = some_tracks(&["Epsilon"]);
    like[0].explicit = true;
    app.song.like = like;
    for nerd in [true, false] {
        fixed.set(nerd);
        let mark = icons::explicit();
        let screen = drawn_in(&mut app, 120, 60);
        for title in ["Gamma", "Cut 1", "Epsilon"] {
            // A space after it: kitty shrinks a glyph that has none.
            let marked = format!("{title} {mark} ");
            assert!(screen.contains(&marked), "{marked:?} in\n{screen}");
        }
    }
}

#[test]
fn yours_alone_stands_beside_the_column_that_leads() {
    let mut app = on_its_page();
    app.song.page.as_mut().expect("its page").credits.clear();
    app.playlists = vec![crate::library::Playlist::sample("Road", 3)];
    app.song.holding = vec![String::new()];
    let screen = drawn_in(&mut app, 120, 40);
    let line = screen.lines().find(|line| line.contains("YOURS"));
    let line = line.expect("what is theirs");
    assert!(line.contains("ON KIND OF BLUE"), "{screen}");
}

#[test]
fn a_file_on_disk_is_shown_in_its_folder_from_its_page_and_no_other_song_is() {
    let mut app = on_its_page();
    assert!(!drawn(&mut app).contains("Show in folder"));
    let page = app.song.page.as_mut().expect("its page");
    page.track.id = "local:/music/a b.flac".into();
    assert!(drawn(&mut app).contains("Show in folder"));
    down(&mut app, 1);
    let selection = app.palette.selection;
    let lit = painted(&mut app, |cell| cell.bg == selection);
    assert_eq!(lit.trim(), "Show in folder");
    let enter = key(&mut app, KeyCode::Enter);
    let file = std::path::Path::new("/music/a b.flac");
    assert!(
        matches!(&enter, Some(Action::ShowInFolder(shown)) if shown == file),
        "{enter:?}"
    );
}

#[tokio::test]
async fn a_song_a_server_names_as_a_file_is_not_offered_in_its_folder_and_a_file_is() {
    let hostile = music::TrackId::Provider("local:/etc/passwd".into());
    let file = music::TrackId::Local("/music/a.flac".into());
    for (id, offered) in [(hostile, false), (file, true)] {
        let song = music::Track {
            id: Some(id),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            song_pages: [("1".to_owned(), song)].into(),
            ..Default::default()
        };
        let session = crate::catalogue::Session::sample_with(std::sync::Arc::new(shelf));
        let page = session.song(&"1".into()).await.expect("its page");
        let mut app = on_its_page();
        app.song.page = Some(page);
        assert_eq!(drawn(&mut app).contains("Show in folder"), offered);
    }
}

/// The page of a song on no album, two credited on it, in the first and the
/// last of the listener's three playlists.
fn in_two_playlists_of_three() -> App {
    let mut app = with_credits(2);
    let list = |uuid: &str, title: &str| crate::library::Playlist {
        uuid: uuid.into(),
        ..crate::library::Playlist::sample(title, 3)
    };
    app.playlists = vec![list("1", "Road"), list("2", "Rest"), list("3", "Night")];
    app.song.holding = vec!["3".into(), "1".into()];
    app
}

#[test]
fn yours_stands_between_the_credits_and_the_fans_with_every_playlist_holding_the_song() {
    let mut app = in_two_playlists_of_three();
    let fan = crate::library::Fan {
        name: "Ada".into(),
        plays: 4,
        ..Default::default()
    };
    app.song.audience.top_fans = vec![fan];
    let screen = drawn_in(&mut app, 120, 40);
    let mut at = 0;
    for said in [
        "Player 2",
        "YOURS",
        "Road",
        "Night",
        "In your playlists",
        "FANS",
    ] {
        at += screen[at..].find(said).expect(said);
    }
    assert!(!screen.contains("Rest"), "{screen}");
    assert!(!screen.contains("Played once") && !screen.contains("Liked on"));
    // The cursor goes down them, past the credits.
    down(&mut app, 4);
    let selection = app.palette.selection;
    let lit = painted_in(&mut app, 120, 40, |cell| cell.bg == selection);
    assert_eq!(lit.trim(), "Night");
    // Opened with what the library says of it: its name, and who owns it,
    // whose page `@` opens from there.
    app.playlists[2].owner = Some("ana".into());
    press(&mut app, KeyCode::Enter);
    let open = app.open.as_ref().expect("a playlist");
    assert_eq!(
        (open.title.as_str(), open.owner.as_deref()),
        ("Night", Some("ana"))
    );
}

#[test]
fn the_cursor_stays_on_its_playlist_as_the_song_joins_one_listed_above_it() {
    let mut app = in_two_playlists_of_three();
    // Listed as the page is drawn, and only then walked.
    drawn_in(&mut app, 120, 40);
    down(&mut app, 4);
    assert_eq!(highlighted(&mut app), "Night");
    let request = open_request(&app);
    let holding = ["1", "2", "3"].map(String::from).into();
    app.update(Action::SongHeld { request, holding });
    assert!(drawn_in(&mut app, 120, 40).contains("Rest"));
    assert_eq!(highlighted(&mut app), "Night");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.open.as_ref().expect("a playlist").title, "Night");
}

/// What the cursor lights on the page, its words a space apart.
fn highlighted(app: &mut App) -> String {
    let lit = geometry::text_on(&buffer_in(app, 120, 40), app.palette.selection);
    lit.split_whitespace().collect::<Vec<_>>().join(" ")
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
    painted_in(app, 120, 30, paint)
}

fn painted_in(
    app: &mut App,
    width: u16,
    height: u16,
    paint: impl Fn(&ratatui::buffer::Cell) -> bool,
) -> String {
    let buffer = buffer_in(app, width, height);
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
        "An Artist · Kind of Blue · Aug 17, 1959 · 1:40 · 1.2M streams",
        "ON KIND OF BLUE",
        "  1  Cut 1",
        "  2  Gamma",
        "  3  Cut 3",
        "CREDITS",
        "Main artist",
        "Miles Davis",
        "Composer",
        "Bill Evans",
        " Jazz ",
        "Label Columbia   Tempo 136 BPM   Language No linguistic content",
        "© 1959 Columbia Records",
    ] {
        assert!(screen.contains(shown), "{shown:?} in\n{screen}");
    }
    // The rule over the small print, under the kinds of song.
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    assert!(lines[row("Label Columbia") - 1].trim().starts_with("────"));
    assert_eq!(row(" Jazz ") + 3, row("Label Columbia"), "a blank between");
    assert!(lines[row(" Jazz ") + 1].trim().is_empty(), "{screen}");
    // Each time once: the song's row on its album is 1:40 too.
    assert_eq!(screen.matches("1:40").count(), 4, "{screen}");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
}

#[test]
fn a_song_played_once_has_one_stream_and_one_never_counted_none() {
    let mut app = on_its_page();
    app.song.page.as_mut().expect("its page").plays = Some(1);
    assert!(drawn_at(&mut app, 120).contains("1:40 · 1 stream "));
    let page = app.song.page.as_mut().expect("its page");
    (page.plays, page.album, page.released) = (Some(999), None, None);
    let screen = drawn_at(&mut app, 120);
    assert!(
        screen.contains("An Artist · 1:40 · 999 streams"),
        "{screen}"
    );
    app.song.page.as_mut().expect("its page").plays = None;
    assert!(drawn_at(&mut app, 120).contains("An Artist · 1:40  "));
}

#[test]
fn the_credits_stand_beside_the_album_s_songs_where_there_is_room_and_under_them_where_not() {
    let mut app = on_its_page();
    let beside = |screen: &str| {
        screen
            .lines()
            .any(|l| l.contains("ON KIND OF BLUE") && l.contains("CREDITS"))
    };
    let column = |screen: &str, text: &str| {
        let line = pane(screen.lines().find(|l| l.contains(text)).expect(text));
        line.find(text).map(|at| line[..at].chars().count())
    };
    let screen = drawn_at(&mut app, 120);
    assert!(beside(&screen), "{screen}");
    // The pane is 91 wide beside its scrollbar: a third and a bit of what
    // the gap leaves for the credits, the rest for what leads.
    assert_eq!(column(&screen, "CREDITS"), Some(1 + 57 + 3), "{screen}");
    for text in ["Main artist", "Miles Davis", "Bill Evans"] {
        assert_eq!(column(&screen, text), column(&screen, "CREDITS"), "{text}");
    }
    // A row of the album ends where its column does.
    let row = pane(screen.lines().find(|l| l.contains("Cut 1")).expect("a row"));
    assert_eq!(row.find("1:40"), Some(1 + 57 - 4), "{row:?}");

    // Too narrow for both, the credits go under, a blank line between.
    let narrow = drawn_in(&mut app, 100, 40);
    assert!(beside(&narrow), "the narrowest that holds both: {narrow}");
    let narrow = drawn_in(&mut app, 99, 40);
    assert!(narrow.contains("CREDITS") && !beside(&narrow), "{narrow}");
    assert!(blank_before(&narrow, "CREDITS"), "{narrow}");
    // Those who did one thing stand apart from those who did another,
    // under what they did.
    assert!(blank_before(&narrow, "Composer"), "{narrow}");
    assert!(!blank_before(&narrow, "Miles Davis"), "{narrow}");

    // With no album to list, the credits take the page's width.
    app.song.page.as_mut().expect("its page").place = None;
    let screen = drawn_at(&mut app, 120);
    assert!(!screen.contains("ON KIND OF BLUE"), "{screen}");
    assert_eq!(column(&screen, "CREDITS"), Some(1), "{screen}");
    // And a song with nobody to credit lists its album alone.
    let mut app = on_its_page();
    app.song.page.as_mut().expect("its page").credits.clear();
    let screen = drawn_at(&mut app, 120);
    assert!(screen.contains("ON KIND OF BLUE") && !screen.contains("CREDITS"));
    // What is not there leaves no gap of its own: one blank line, then
    // the foot.
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let last = lines.iter().position(|l| l.contains("Cut 3")).expect("it");
    assert!(lines[last + 1].trim().is_empty(), "{screen}");
    assert!(lines[last + 2].contains(" Jazz "), "{screen}");
}

#[test]
fn a_long_album_lists_the_songs_around_the_page_s_own_and_an_unplayable_one_faded() {
    let _plain = icons::Fixed::at(false);
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    let mut place = on_an_album_of(20, 10, &page.track);
    place.numbers[9] = 110;
    place.tracks[9].explicit = true;
    place.tracks[11].unavailable = true;
    page.place = Some(place);
    let screen = drawn_in(&mut app, 120, 40);
    for shown in ["  7  Cut 7", "110  Cut 10 E", " 11  Gamma", " 15  Cut 15"] {
        assert!(screen.contains(shown), "{shown:?} in\n{screen}");
    }
    assert!(
        !screen.contains("Cut 6 ") && !screen.contains("Cut 16"),
        "{screen}"
    );
    let (accent, dim) = (app.palette.accent, app.palette.dim);
    let own = painted(&mut app, |cell| cell.fg == accent);
    assert!(own.contains("Gamma") && !own.contains("Cut"), "{own}");
    let faded = painted(&mut app, |cell| cell.fg == dim);
    assert!(
        faded.contains("Cut 12") && !faded.contains("Cut 13"),
        "{faded}"
    );
}

#[test]
fn enter_on_show_full_album_under_the_songs_of_a_long_one_opens_it() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    page.track.album_id = Some("al-9".into());
    page.place = Some(on_an_album_of(14, 10, &page.track));
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Cut 1 ") && screen.contains("Cut 14"),
        "{screen}"
    );
    assert!(!screen.contains("Show full album"), "{screen}");
    let page = app.song.page.as_mut().expect("its page");
    page.place = Some(on_an_album_of(15, 0, &page.track));
    let screen = drawn_in(&mut app, 120, 40);
    assert!(screen.contains("Show full album"), "{screen}");
    // Past the song and the nine of the album listed.
    down(&mut app, 10);
    assert_eq!(app.song.on(), songview::Item::Album);
    assert!(highlighted(&mut app).contains("Show full album"));
    press(&mut app, KeyCode::Enter);
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert_eq!(opened, Some(Collection::Album("al-9".into())));
    // Back, and a file of the album deleted: all fourteen left are listed.
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.song.on(), songview::Item::Album);
    app.song.without(&crate::domain::TrackId::from(914));
    assert_eq!(app.song.on(), songview::Item::OnAlbum(13));
}

#[test]
fn enter_plays_the_song_or_its_album_from_the_row_the_cursor_is_on_and_opens_a_credit_s_page() {
    let mut app = on_its_page();
    let request = open_request(&app);
    let queued = |app: &App| {
        let (list, at) = app.selected_list();
        let titles: Vec<String> = list.iter().map(|t| t.title.clone()).collect();
        (titles.join(" "), at)
    };
    // On the song itself, enter plays it, and it alone.
    let enter = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(enter, Some(Action::ActivateSelection)),
        "{enter:?}"
    );
    assert_eq!(queued(&app), ("Gamma".into(), 0));
    // On a song of its album, the album from there; and the song's keys
    // are that row's.
    down(&mut app, 3);
    let enter = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(enter, Some(Action::ActivateSelection)),
        "{enter:?}"
    );
    assert_eq!(queued(&app), ("Cut 1 Gamma Cut 3".into(), 2));
    assert_eq!(
        app.selected_track().map(|t| t.title).as_deref(),
        Some("Cut 3")
    );
    // Down to a credit with a page: enter opens it.
    down(&mut app, 1);
    press(&mut app, KeyCode::Enter);
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert_eq!(opened, Some(Collection::Artist("ar-1".into())));
    assert_eq!(app.showing(), Showing::Loading);
    // Back, to the page as it was: not asked for again, and down to a
    // credit without a page: nothing.
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.showing(), Showing::Song);
    assert_eq!(open_request(&app), request);
    down(&mut app, 1);
    assert!(key(&mut app, KeyCode::Enter).is_none());
    // On a credit the song's keys are the page's song's: its album, its
    // favourite, its queue.
    assert_eq!(
        app.selected_track().map(|t| t.title).as_deref(),
        Some("Gamma")
    );
    assert_eq!(queued(&app).0, "Gamma");
}

#[test]
fn the_cursor_lights_the_song_the_row_of_its_album_or_the_credit_it_is_on() {
    let mut app = on_its_page();
    let (selection, accent) = (app.palette.selection, app.palette.accent);
    // A credit with a page to open reads as a link.
    let linked = painted(&mut app, |cell| cell.fg == accent);
    assert!(
        linked.contains("Miles Davis") && !linked.contains("Bill Evans"),
        "{linked}"
    );
    // The roles they stand under are said quietly.
    let dim = app.palette.dim;
    let quiet = painted(&mut app, |cell| cell.fg == dim);
    assert!(quiet.contains("Main artist") && quiet.contains("Composer"));
    let lit = |app: &mut App| painted(app, |cell| cell.bg == selection);
    assert_eq!(lit(&mut app).trim(), "Gamma");
    down(&mut app, 1);
    let shown = lit(&mut app);
    assert!(
        shown.contains("1  Cut 1") && shown.contains("1:40") && !shown.contains("Gamma"),
        "{shown}"
    );
    down(&mut app, 3);
    assert_eq!(lit(&mut app).trim(), "Miles Davis");
    down(&mut app, 1);
    assert_eq!(lit(&mut app).trim(), "Bill Evans");
}

/// The page with as many people credited, each for something else.
fn with_credits(count: usize) -> App {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    let names: Vec<String> = (1..=count).map(|n| format!("Player {n}")).collect();
    page.credits = (names.iter())
        .map(|name| group(&format!("Role of {name}"), &[(name, None)]))
        .collect();
    // In one group all but the first two.
    let rest: Vec<Person> = (page.credits.drain(2..))
        .flat_map(|group| group.people)
        .collect();
    if !rest.is_empty() {
        page.credits.push(CreditGroup {
            roles: "Strings".into(),
            people: rest,
        });
    }
    page.place = None;
    app
}

#[test]
fn credits_past_seven_show_five_until_enter_on_show_all_and_fold_again_on_show_less() {
    // Seven are all listed: a button would stand where two of them can.
    let mut app = with_credits(7);
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Player 7") && !screen.contains("Show"),
        "{screen}"
    );

    let mut app = with_credits(8);
    let page = app.song.page.as_mut().expect("its page");
    page.credits.push(group("Brass", &[("Horn", None)]));
    let selection = app.palette.selection;
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Player 5") && !screen.contains("Player 6"),
        "{screen}"
    );
    assert!(screen.contains("Show all"), "{screen}");
    // A group none of which shows is not named either.
    assert!(!screen.contains("Brass"), "{screen}");
    // The song, the five, then what unfolds them.
    down(&mut app, 6);
    let lit = painted(&mut app, |cell| cell.bg == selection);
    assert_eq!(lit.trim(), "Show all");
    assert!(key(&mut app, KeyCode::Enter).is_none());
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Player 8") && !screen.contains("Show all"),
        "{screen}"
    );
    assert!(screen.contains("Brass"), "{screen}");
    // The cursor is on it still, under the four more.
    let lit = painted_in(&mut app, 120, 40, |cell| cell.bg == selection);
    assert_eq!(lit.trim(), "Show less");
    press(&mut app, KeyCode::Char('k'));
    let lit = painted_in(&mut app, 120, 40, |cell| cell.bg == selection);
    assert_eq!(lit.trim(), "Horn");
    down(&mut app, 1);
    press(&mut app, KeyCode::Enter);
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Show all") && !screen.contains("Player 6"),
        "{screen}"
    );
    let lit = painted(&mut app, |cell| cell.bg == selection);
    assert_eq!(lit.trim(), "Show all");
    // A group cut by the fold keeps its heading over those of it shown.
    assert!(screen.contains("Strings"), "{screen}");
}

#[test]
fn j_reads_on_past_the_last_credit_and_k_comes_back_to_it() {
    let mut app = on_its_page();
    let screen = drawn_in(&mut app, 70, 16);
    assert!(!screen.contains("© 1959"), "{screen}");
    for _ in 0..30 {
        press(&mut app, KeyCode::Char('j'));
        drawn_in(&mut app, 70, 16);
    }
    let screen = drawn_in(&mut app, 70, 16);
    assert!(
        screen.contains("© 1959") && !screen.contains("Bill Evans"),
        "{screen}"
    );
    assert_eq!(app.song.on(), songview::Item::Credit(1), "the last credit");
    // Up again: back to the credit read past, then on up from it.
    press(&mut app, KeyCode::Char('k'));
    let screen = drawn_in(&mut app, 70, 16);
    assert!(screen.contains("Bill Evans"), "{screen}");
    assert_eq!(app.song.on(), songview::Item::Credit(1));
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.song.on(), songview::Item::Credit(0));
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

/// Songs by those titles, each another than any on the page.
fn songs_like(titles: &[&str]) -> Vec<crate::domain::Track> {
    let mut tracks = some_tracks(titles);
    for (n, track) in tracks.iter_mut().enumerate() {
        track.id = crate::domain::TrackId::from(700 + n as u64);
        track.artist = format!("Band {}", n + 1);
    }
    tracks
}

#[test]
fn the_songs_like_it_are_asked_for_once_the_page_shows_and_listed_for_that_page_alone() {
    let _plain = icons::Fixed::at(false);
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta", "Gamma"]);
    let beta = app.tracks[1].clone();
    press(&mut app, KeyCode::Char('w'));
    let left = open_request(&app);
    // Read for a page left since: let into no other.
    press(&mut app, KeyCode::Esc);
    app.tracks = some_tracks(&["Beta", "Gamma"]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('w'));
    let request = open_request(&app);
    assert_ne!(request, left);
    let tracks = songs_like(&["Late"]);
    app.update(Action::SongsLike {
        request: left,
        tracks,
    });
    let page = Box::new(page_of(beta.clone()));
    let asked = app.update(Action::SongLoaded { request, page });
    assert!(
        matches!(&asked, Some(Action::ReadListening { request: of, seed })
            if *of == request && *seed == beta.id),
        "{asked:?}"
    );
    let tracks = songs_like(&["Late"]);
    app.update(Action::SongsLike {
        request: left,
        tracks,
    });
    let screen = drawn_in(&mut app, 120, 40);
    assert!(!screen.contains("MORE LIKE THIS"), "{screen}");
    let mut tracks = songs_like(&["Delta", "Epsilon"]);
    tracks[1].explicit = true;
    app.update(Action::SongsLike { request, tracks });
    let screen = drawn_in(&mut app, 120, 40);
    // Under the album's songs and the credits beside them, the pane's
    // width theirs: the name, who it is by, and the time at its end.
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    assert!(row("MORE LIKE THIS") > row("Bill Evans"), "{screen}");
    assert!(
        lines[row("MORE LIKE THIS") - 1].trim().is_empty(),
        "{screen}"
    );
    assert_eq!(row("Delta  Band 1"), row("MORE LIKE THIS") + 1, "{screen}");
    assert_eq!(row("Epsilon E  Band 2"), row("Delta") + 1, "{screen}");
    assert!(lines[row("Delta")].trim_end().ends_with("1:40"), "{screen}");
    assert_eq!(lines[row("Delta")].trim_end().chars().count(), 1 + 91);
    assert!(row(" Jazz ") > row("Epsilon"), "{screen}");
}

#[test]
fn enter_on_a_song_like_it_plays_them_from_there_as_its_radio() {
    let mut app = on_its_page();
    let request = open_request(&app);
    let tracks = songs_like(&["Delta", "Epsilon", "Zeta"]);
    app.update(Action::SongsLike { request, tracks });
    // The song, the three of its album, the two credited, then these.
    down(&mut app, 7);
    let selection = app.palette.selection;
    let lit = painted_in(&mut app, 120, 40, |cell| cell.bg == selection);
    assert!(
        lit.contains("Epsilon  Band 2") && lit.contains("1:40") && !lit.contains("Delta"),
        "{lit}"
    );
    let enter = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(enter, Some(Action::ActivateSelection)),
        "{enter:?}"
    );
    let (list, at) = app.selected_list();
    let titles: Vec<&str> = list.iter().map(|t| t.title.as_str()).collect();
    assert_eq!((titles, at), (vec!["Delta", "Epsilon", "Zeta"], 1));
    // And the song's keys are that row's.
    assert_eq!(
        app.selected_track().map(|t| t.title).as_deref(),
        Some("Epsilon")
    );
}

#[test]
fn a_song_on_no_album_lists_those_like_it_beside_its_credits() {
    let mut app = on_its_page();
    let request = open_request(&app);
    app.song.page.as_mut().expect("its page").place = None;
    let mut tracks = songs_like(&["Delta"]);
    tracks[0].artist = "x".repeat(200);
    app.update(Action::SongsLike { request, tracks });
    let screen = drawn_in(&mut app, 120, 40);
    let heads = screen
        .lines()
        .find(|l| l.contains("MORE LIKE THIS"))
        .expect("its heading");
    assert!(heads.contains("CREDITS"), "{screen}");
    // Who it is by is cut to the column, the time at its end.
    let row = pane(screen.lines().find(|l| l.contains("Delta")).expect("it"));
    let before = row.split("1:40").next().expect("its start");
    assert_eq!(before.chars().count(), 1 + 57 - 4, "{row:?}");
    assert!(
        row.contains("Delta  xxx") && row.contains("x…  1:40"),
        "{row:?}"
    );
    // With nobody credited they take the page's width.
    app.song.page.as_mut().expect("its page").credits.clear();
    let screen = drawn_in(&mut app, 120, 40);
    let row = pane(screen.lines().find(|l| l.contains("Delta")).expect("it"));
    assert_eq!(row.trim_end().chars().count(), 1 + 91, "{row:?}");
}

/// The page with what listeners made of its song let in.
fn heard(app: &mut App, audience: Audience) {
    let request = open_request(app);
    let audience = Box::new(audience);
    app.update(Action::SongAudience { request, audience });
}

#[test]
fn how_listeners_took_to_the_song_is_said_under_its_name_once_read_for_that_page() {
    let mut app = on_its_page();
    let liker = |name: &&str| crate::library::Liker {
        name: (*name).into(),
        account: None,
    };
    let names = |likers: &[&str]| likers.iter().map(liker).collect();
    let audience = Audience {
        likes: Some(2_700),
        reposts: Some(1),
        comments: Some(87),
        likers: names(&["Ana", "Ben", "Cy", "Di", "Ed"]),
        ..Default::default()
    };
    heard(&mut app, audience.clone());
    let screen = drawn_at(&mut app, 120);
    let lines: Vec<&str> = screen.lines().map(|line| pane(line).trim_end()).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    // Under the song's name and the blank line after it, over the page.
    let tally = row("2.7K likes");
    assert_eq!(lines[tally], " 2.7K likes · 1 repost · 87 comments");
    assert_eq!(tally, row("An Artist · Kind of Blue") + 2, "{screen}");
    assert_eq!(lines[tally + 1], " Liked by Ana, Ben and 3 more you follow");
    assert!(lines[tally + 2].is_empty(), "{screen}");
    assert_eq!(row("ON KIND OF BLUE"), tally + 3, "{screen}");
    // Said quietly.
    let dim = app.palette.dim;
    let quiet = painted(&mut app, |cell| cell.fg == dim);
    assert!(quiet.contains("2.7K likes"), "{quiet}");
    // Word by word: the blanks between them take no colour.
    assert!(quiet.contains("LikedbyAna,Benand3moreyoufollow"), "{quiet}");
    // Fewer who liked it are all named, and a count the service keeps
    // no tally of is not said.
    for (likers, said) in [
        (&["Ana"][..], "Liked by Ana"),
        (&["Ana", "Ben"], "Liked by Ana and Ben"),
        (
            &["Ana", "Ben", "Cy"],
            "Liked by Ana, Ben and one more you follow",
        ),
    ] {
        let heard_of = Audience {
            likes: None,
            reposts: Some(2),
            likers: names(likers),
            ..audience.clone()
        };
        heard(&mut app, heard_of);
        let screen = drawn_at(&mut app, 120);
        let lines: Vec<&str> = screen.lines().map(|line| pane(line).trim_end()).collect();
        assert!(lines.contains(&" 2 reposts · 87 comments"), "{screen}");
        assert!(lines.contains(&format!(" {said}").as_str()), "{screen}");
    }
    // Nobody followed liked it: the counts alone, and with neither the
    // page starts where it did.
    let counts = Audience {
        likers: Vec::new(),
        ..audience.clone()
    };
    heard(&mut app, counts);
    let screen = drawn_at(&mut app, 120);
    assert!(screen.contains("2.7K likes") && !screen.contains("Liked by"));
    heard(&mut app, Audience::default());
    let screen = drawn_at(&mut app, 120);
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    assert_eq!(row("ON KIND OF BLUE"), row("An Artist · Kind of Blue") + 2);

    // Read for a page left since: let into no other.
    let left = open_request(&app);
    press(&mut app, KeyCode::Esc);
    app.tracks = some_tracks(&["Beta", "Gamma"]);
    let beta = app.tracks[0].clone();
    press(&mut app, KeyCode::Char('w'));
    let request = open_request(&app);
    let page = Box::new(page_of(beta));
    app.update(Action::SongLoaded { request, page });
    let audience = Box::new(audience);
    app.update(Action::SongAudience {
        request: left,
        audience,
    });
    assert!(!drawn_at(&mut app, 120).contains("2.7K likes"));
}

#[test]
fn the_song_s_fans_are_ranked_under_its_credits_each_board_under_what_it_ranks() {
    let mut app = on_its_page();
    let fan = |name: &str, plays| Fan {
        name: name.into(),
        plays,
        verified: name.starts_with("Zed"),
        account: None,
    };
    let audience = Audience {
        top_fans: vec![fan("Zed", 1_200), fan("Yan", 1)],
        first_fans: vec![fan("Xi", 30)],
        first_days: 7,
        ..Default::default()
    };
    heard(&mut app, audience.clone());
    let screen = drawn_in(&mut app, 120, 40);
    // In the credits' column, under them, a blank line between.
    let column = |text: &str| {
        let line = pane(screen.lines().find(|l| l.contains(text)).expect(text));
        line.find(text).map(|at| line[..at].chars().count())
    };
    assert_eq!(column("FANS"), column("CREDITS"), "{screen}");
    let side: Vec<&str> = screen
        .lines()
        .map(|line| pane(line).chars().skip(1 + 57 + 3).collect::<String>())
        .map(|line| Box::leak(line.into_boxed_str()).trim_end())
        .collect();
    let row = |text: &str| side.iter().position(|l| *l == text).expect(text);
    let fans = row("FANS");
    assert_eq!(side[fans - 2..fans], ["Bill Evans", ""], "{screen}");
    assert_eq!(
        side[fans + 1..fans + 8],
        [
            "Played it the most",
            " 1  Zed ✓            1.2K plays",
            " 2  Yan                  1 play",
            "",
            "Played it the most in its first",
            "7 days",
            " 1  Xi                 30 plays",
        ],
        "{screen}"
    );
    // The names in the text's colour, the rest quiet.
    let dim = app.palette.dim;
    let quiet = painted_in(&mut app, 120, 40, |cell| cell.fg == dim);
    assert!(
        quiet.contains("1.2K plays") && quiet.contains("Played") && !quiet.contains("Zed"),
        "{quiet}"
    );
    // One board alone, of a song out a day: no blank line over it; and
    // a long name is cut before the mark and the plays.
    let first = Audience {
        top_fans: Vec::new(),
        first_fans: vec![fan(&"Zed".repeat(20), 30)],
        first_days: 1,
        ..audience.clone()
    };
    heard(&mut app, first);
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Played it the most in its first")
            && !screen.contains("Played it the most  "),
        "{screen}"
    );
    let cut = pane(screen.lines().find(|l| l.contains("30 plays")).expect("it"));
    assert!(
        cut.trim_end().ends_with(" 1  ZedZedZedZedZe… ✓  30 plays"),
        "{cut:?}"
    );
    let above = screen.lines().position(|l| l.contains("30 plays"));
    let above = pane(screen.lines().nth(above.expect("it") - 1).expect("a line"));
    assert!(above.trim_end().ends_with("   day"), "{above:?}");
    // With nobody credited the fans still stand beside the album's songs.
    app.song.page.as_mut().expect("its page").credits.clear();
    let screen = drawn_in(&mut app, 120, 40);
    let heads = screen.lines().find(|l| l.contains("FANS")).expect("fans");
    assert!(heads.contains("ON KIND OF BLUE"), "{screen}");
    // The other board alone.
    let top = Audience {
        first_fans: Vec::new(),
        ..audience.clone()
    };
    heard(&mut app, top);
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("FANS") && screen.contains("Zed ✓") && !screen.contains("in its first"),
        "{screen}"
    );
    // None ranked: no board.
    heard(&mut app, Audience::default());
    assert!(!drawn_in(&mut app, 120, 40).contains("FANS"));
}

#[test]
fn the_fans_between_the_last_credit_and_the_songs_like_it_are_passed_over_on_one_column() {
    use songview::Item;
    let mut app = on_its_page();
    let board = |name: &str| -> Vec<Fan> {
        let fan = |n| Fan {
            name: format!("{name} {n}."),
            plays: 4,
            ..Default::default()
        };
        (1..=10).map(fan).collect()
    };
    let audience = Audience {
        top_fans: board("Most"),
        first_fans: board("First"),
        first_days: 7,
        ..Default::default()
    };
    let fans = audience.top_fans.iter().chain(&audience.first_fans);
    let names: Vec<String> = fans.map(|fan| fan.name.clone()).collect();
    heard(&mut app, audience);
    app.song.like = songs_like(&["Delta"]);
    let size = (70, 20);
    shown_on_the_way(&mut app, Item::Credit(1), size, pressing('j'));
    for (code, to) in [('j', Item::Like(0)), ('k', Item::Credit(1))] {
        let shown = shown_on_the_way(&mut app, to, size, pressing(code));
        assert_eq!(unseen(&names, &shown), Vec::<&str>::new(), "on {code}");
    }
}

#[test]
fn a_song_on_no_album_that_names_one_shows_the_label_it_names_as_its_own() {
    let mut app = on_its_page();
    let own = Audience {
        label: Some("Own Records".into()),
        ..Default::default()
    };
    heard(&mut app, own);
    let screen = drawn_at(&mut app, 120);
    assert!(screen.contains("Label Columbia") && !screen.contains("Own Records"));
    app.song.page.as_mut().expect("its page").label = None;
    let screen = drawn_at(&mut app, 120);
    assert!(screen.contains("Label Own Records   Tempo"), "{screen}");
}

/// The page with what its uploader wrote about the song let in, and
/// drawn, so its lines are laid out.
fn described(app: &mut App, description: &str) -> String {
    let audience = Audience {
        description: Some(description.into()),
        ..Default::default()
    };
    heard(app, audience);
    drawn_in(app, 120, 40)
}

#[test]
fn what_its_uploader_wrote_about_the_song_leads_the_page_under_the_album_s_songs() {
    let mut app = on_its_page();
    let screen = described(
        &mut app,
        "Recorded in one take, late.\n\nIntro (0:10), solo at 1:05, out by 2:00. More: https://example.com/so-what.",
    );
    // Without a heading, in the column that leads, on lines of whole
    // words no wider than it.
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    let first = row("Recorded in one take, late.");
    assert_eq!(first, row("Cut 3") + 2, "{screen}");
    assert!(lines[first - 1][..58].trim().is_empty(), "{screen}");
    assert!(
        lines[first + 1][..58].trim().is_empty(),
        "a line of its own left blank"
    );
    let said: Vec<&str> = (first + 2..first + 4)
        .map(|at| lines[at][..58].trim())
        .collect();
    assert_eq!(
        said,
        [
            "Intro (0:10), solo at 1:05, out by 2:00. More:",
            "https://example.com/so-what."
        ],
        "{screen}"
    );
    // The credits still beside it.
    assert!(lines[first].contains("Bill Evans"), "{screen}");
    // An address and a moment within the song stand out as links: 2:00
    // is past the end of a song 1:40 long.
    let accent = app.palette.accent;
    let underlined = |cell: &ratatui::buffer::Cell| {
        cell.fg == accent && cell.modifier.contains(ratatui::style::Modifier::UNDERLINED)
    };
    let links = painted_in(&mut app, 120, 40, underlined);
    assert_eq!(links, "0:101:05https://example.com/so-what", "{links}");
}

#[test]
fn enter_on_what_a_description_names_opens_the_address_or_plays_the_song_from_the_moment() {
    let mut app = on_its_page();
    // Until the page is drawn its description is on no lines, and the
    // cursor's stops are those it has without them.
    let said = "Intro (0:10), solo at 1:05. More: https://example.com/so-what.";
    let audience = Audience {
        description: Some(said.into()),
        ..Default::default()
    };
    heard(&mut app, audience);
    down(&mut app, 4);
    assert_eq!(app.song.on(), songview::Item::Credit(0));
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('k'));
    }
    described(&mut app, said);
    let selection = app.palette.selection;
    let lit = |app: &mut App| painted_in(app, 120, 40, |cell| cell.bg == selection);
    // After the album's songs, before the credits.
    down(&mut app, 4);
    assert_eq!(lit(&mut app), "0:10");
    // The song is not the one playing: enter starts it there.
    let enter = key(&mut app, KeyCode::Enter);
    let at = std::time::Duration::from_secs(10);
    assert!(
        matches!(enter, Some(Action::StartFrom(from)) if from == at),
        "{enter:?}"
    );
    assert_eq!(app.selected_list().0.len(), 1, "the song alone");
    assert_eq!(
        app.selected_track().map(|t| t.title).as_deref(),
        Some("Gamma")
    );
    // Playing, it goes on from there, once it is loaded.
    app.now_playing.track = app.song.page.as_ref().map(|page| page.track.clone());
    // Ended and left in the bar, it is loaded again from there.
    app.unloaded = true;
    let enter = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(enter, Some(Action::StartFrom(from)) if from == at),
        "{enter:?}"
    );
    app.unloaded = false;
    down(&mut app, 1);
    // The bar's progress is on the same ground, hence the trim.
    assert_eq!(lit(&mut app).trim(), "1:05");
    let enter = key(&mut app, KeyCode::Enter);
    let at = std::time::Duration::from_secs(65);
    assert!(
        matches!(enter, Some(Action::ResumeFrom(to)) if to == at),
        "{enter:?}"
    );
    down(&mut app, 1);
    assert_eq!(lit(&mut app).trim(), "https://example.com/so-what");
    let enter = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(&enter, Some(Action::OpenInBrowser(address))
            if address == "https://example.com/so-what"),
        "{enter:?}"
    );
    down(&mut app, 1);
    assert_eq!(lit(&mut app).trim(), "Miles Davis");
}

#[test]
fn a_description_past_six_lines_shows_six_until_enter_on_show_all_and_folds_again() {
    let mut app = on_its_page();
    let long: Vec<String> = (1..=8).map(|n| format!("Line {n} at 0:0{n}")).collect();
    // Six lines are all shown.
    let screen = described(&mut app, &long[..6].join("\n"));
    assert!(
        screen.contains("Line 6") && !screen.contains("Show"),
        "{screen}"
    );
    let screen = described(&mut app, &long.join("\n"));
    assert!(
        screen.contains("Line 6") && !screen.contains("Line 7"),
        "{screen}"
    );
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    assert_eq!(row("Show all"), row("Line 6") + 1, "right under it");
    // The song, its album's three, the six moments in sight, then what
    // shows the rest: a moment under the fold is no stop.
    let selection = app.palette.selection;
    let lit = |app: &mut App| painted_in(app, 120, 40, |cell| cell.bg == selection);
    down(&mut app, 9);
    assert_eq!(lit(&mut app), "0:06");
    down(&mut app, 1);
    assert_eq!(lit(&mut app), "Show all");
    assert!(key(&mut app, KeyCode::Enter).is_none());
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Line 8") && !screen.contains("Show all"),
        "{screen}"
    );
    // The cursor on it still, under the two more, which are stops now.
    assert_eq!(lit(&mut app), "Show less");
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(lit(&mut app), "0:08");
    down(&mut app, 1);
    press(&mut app, KeyCode::Enter);
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Show all") && !screen.contains("Line 7"),
        "{screen}"
    );
    assert_eq!(lit(&mut app), "Show all");
    // The credits fold apart from it.
    down(&mut app, 1);
    assert_eq!(lit(&mut app).trim(), "Miles Davis");
}

/// Every screen drawn, `width` by `height`, as `pressed` goes on until the
/// cursor is on `to`: the one there was, then one after each key.
fn shown_on_the_way(
    app: &mut App,
    to: songview::Item,
    (width, height): (u16, u16),
    pressed: impl Fn(&mut App),
) -> String {
    let mut shown = drawn_in(app, width, height);
    for _ in 0..40 {
        if app.song.on() == to {
            return shown;
        }
        pressed(app);
        shown += &drawn_in(app, width, height);
    }
    panic!("still on {:?}, not {to:?}", app.song.on());
}

/// Presses the key `code` each time it is called.
fn pressing(code: char) -> impl Fn(&mut App) {
    move |app| press(app, KeyCode::Char(code))
}

/// The page with a description of sixty lines, all of it shown and the
/// cursor on "Show less" under it, drawn on a screen of `size`; and its lines.
fn with_a_long_description(size: (u16, u16)) -> (App, Vec<String>) {
    let mut app = on_its_page();
    let lines: Vec<String> = (1..=60).map(|n| format!("Line {n}.")).collect();
    described(&mut app, &lines.join("\n"));
    shown_on_the_way(&mut app, songview::Item::ReadOn, size, pressing('j'));
    press(&mut app, KeyCode::Enter);
    let screen = drawn_in(&mut app, size.0, size.1);
    assert!(screen.contains("Show less"), "{screen}");
    (app, lines)
}

/// Those of `lines` that no screen of `shown` has.
fn unseen<'a>(lines: &'a [String], shown: &str) -> Vec<&'a str> {
    let unseen = lines.iter().filter(|line| !shown.contains(*line));
    unseen.map(String::as_str).collect()
}

#[test]
fn every_line_of_a_long_description_is_passed_over_going_up_and_down() {
    use songview::Item;
    let size = (120, 30);
    let (mut app, lines) = with_a_long_description(size);
    for (code, to) in [('k', Item::Song), ('j', Item::ReadOn)] {
        let shown = shown_on_the_way(&mut app, to, size, pressing(code));
        assert_eq!(unseen(&lines, &shown), Vec::<&str>::new(), "on {code}");
    }
    // The credits stand beside it from the top of the page, not under it: a
    // key goes to the first of them, and one comes back.
    press(&mut app, KeyCode::Char('j'));
    assert!(drawn_in(&mut app, 120, 30).contains("Miles Davis"));
    assert_eq!(app.song.on(), Item::Credit(0));
    press(&mut app, KeyCode::Char('k'));
    assert!(drawn_in(&mut app, 120, 30).contains("Show less"));
    assert_eq!(app.song.on(), Item::ReadOn);
}

#[test]
fn half_a_screen_up_or_down_the_page_passes_over_every_line_too() {
    use songview::Item;
    // One column, and more under it than half a screen of keys goes through.
    let size = (70, 30);
    let (mut app, lines) = with_a_long_description(size);
    let titles: Vec<String> = (1..=20).map(|n| format!("Other {n}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    app.song.like = songs_like(&titles);
    for (letter, to) in [('u', Item::Song), ('d', Item::Like(19)), ('u', Item::Song)] {
        let half = |app: &mut App| {
            let action = super::picks::ctrl(app, letter).expect("half a screen");
            app.update(action);
        };
        let shown = shown_on_the_way(&mut app, to, size, half);
        assert_eq!(unseen(&lines, &shown), Vec::<&str>::new(), "on ^{letter}");
    }
}

#[test]
fn a_page_read_away_from_the_cursor_goes_back_to_it_on_the_key_the_other_way() {
    use songview::Item;
    let size = (120, 30);
    let (mut app, _) = with_a_long_description(size);
    let selection = app.palette.selection;
    let lit = |app: &mut App| painted_in(app, 120, 30, |cell| cell.bg == selection);
    assert_eq!(lit(&mut app), "Show less");
    // The next stop up is more than a pane away: the page goes up a pane,
    // and the cursor waits under it.
    press(&mut app, KeyCode::Char('k'));
    assert_eq!((lit(&mut app).as_str(), app.song.on()), ("", Item::ReadOn));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(lit(&mut app), "Show less");
    // The same from the song over it, down.
    shown_on_the_way(&mut app, Item::OnAlbum(2), size, pressing('k'));
    assert!(lit(&mut app).contains("Cut 3"));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(
        (lit(&mut app).as_str(), app.song.on()),
        ("", Item::OnAlbum(2))
    );
    press(&mut app, KeyCode::Char('k'));
    assert!(lit(&mut app).contains("Cut 3"));
}

#[test]
fn a_song_on_no_album_leads_with_its_description_over_the_songs_like_it() {
    let mut app = on_its_page();
    let request = open_request(&app);
    app.song.page.as_mut().expect("its page").place = None;
    let tracks = songs_like(&["Delta"]);
    app.update(Action::SongsLike { request, tracks });
    let audience = Audience {
        description: Some("Out now.".into()),
        ..Default::default()
    };
    heard(&mut app, audience.clone());
    let screen = drawn_in(&mut app, 120, 40);
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    assert_eq!(row("Out now."), row("CREDITS"), "beside the credits");
    assert_eq!(row("MORE LIKE THIS"), row("Out now.") + 2, "{screen}");
    // Alone with the credits it still stands beside them, and alone on
    // the page it takes its width.
    app.song.like.clear();
    let screen = drawn_in(&mut app, 120, 40);
    let line = screen.lines().find(|l| l.contains("Out now.")).expect("it");
    assert!(line.contains("CREDITS"), "{screen}");
    app.song.page.as_mut().expect("its page").credits.clear();
    let wide = "word ".repeat(30);
    heard(
        &mut app,
        Audience {
            description: Some(wide),
            ..audience
        },
    );
    let screen = drawn_in(&mut app, 120, 40);
    let line = pane(screen.lines().find(|l| l.contains("word")).expect("it"));
    assert_eq!(line.trim().chars().count(), 18 * 5 - 1, "{line:?}");
}

/// A comment by `name` saying `body`, left at `at` seconds into the song
/// where it is pinned to a moment.
fn comment(name: &str, body: &str, at: Option<u64>) -> music::Comment {
    music::Comment {
        id: format!("{name}: {body}"),
        author: music::Contributor {
            name: name.to_owned(),
            ..Default::default()
        },
        body: body.to_owned(),
        at: at.map(std::time::Duration::from_secs),
        ..Default::default()
    }
}

/// The first comments on the page's song let in.
fn commented(app: &mut App, comments: Vec<music::Comment>) {
    let request = open_request(app);
    app.update(Action::SongComments { request, comments });
}

/// A singer's, a fan's left at 1:23 and a lurker's left at 0:07.
fn three_comments() -> Vec<music::Comment> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_secs() as i64);
    let mut thanks = comment("Singer", "Thanks for listening\nSee you on tour\n\n", None);
    thanks.by_artist = true;
    thanks.likes = Some(12_345);
    thanks.posted = Some(now - 3 * 3600 - 30);
    let long = format!("One\nTwo\n{}\nFour", "x".repeat(57));
    let bridge = comment("Fan", &long, Some(83));
    let quiet = comment("Lurker", "Just\nthree\nlines", Some(7));
    vec![thanks, bridge, quiet]
}

#[test]
fn the_first_comments_on_the_song_stand_under_the_album_s_songs_three_lines_of_each() {
    let mut app = on_its_page();
    let before = drawn_in(&mut app, 120, 40);
    assert!(!before.contains("COMMENTS"), "{before}");
    heard(
        &mut app,
        Audience {
            comments: Some(2_700),
            ..Default::default()
        },
    );
    commented(&mut app, three_comments());
    let screen = drawn_in(&mut app, 120, 40);
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    let first = row("COMMENTS");
    assert_eq!(first, row("Cut 3") + 2, "{screen}");
    let cut = format!("{}…", "x".repeat(56));
    // The column that leads, whatever the bytes of its letters.
    let lead = |line: &str| line.chars().take(58).collect::<String>().trim().to_owned();
    let said: Vec<String> = (first..first + 16).map(|at| lead(lines[at])).collect();
    assert_eq!(
        said,
        [
            "COMMENTS  2.7K",
            "Singer · Artist",
            "Thanks for listening",
            "See you on tour",
            "3 hours ago · 12K likes",
            "",
            "Fan at 1:23",
            "One",
            "Two",
            cut.as_str(),
            "",
            "Lurker at 0:07",
            "Just",
            "three",
            "lines",
            "",
        ],
        "{screen}"
    );
    assert_eq!(lead(lines[first + 16]), "Show all", "{screen}");
    // How many there are in all is said quietly beside the heading, as
    // it is among the counts under the song's name.
    let dim = app.palette.dim;
    let quiet = painted_in(&mut app, 120, 40, |cell| {
        cell.fg == dim && !cell.modifier.contains(ratatui::style::Modifier::BOLD)
    });
    assert_eq!(quiet.matches("2.7K").count(), 2, "{quiet}");
    // Beside the credits, in the column that leads.
    assert!(lines[row("CREDITS")].find("CREDITS") > Some(58), "{screen}");
    // The moments stand out as what plays the song from them, and the
    // artist's own comment is marked.
    let accent = app.palette.accent;
    let underlined = |cell: &ratatui::buffer::Cell| {
        cell.fg == accent && cell.modifier.contains(ratatui::style::Modifier::UNDERLINED)
    };
    assert_eq!(painted_in(&mut app, 120, 40, underlined), "1:230:07");
    let marked = painted_in(&mut app, 120, 40, |cell| {
        cell.fg == accent && cell.modifier.is_empty()
    });
    assert!(marked.contains("Artist"), "{marked}");
    // Without a count from the service the heading stands alone; a long
    // name gives way to what follows it, and nothing runs past the
    // column.
    heard(&mut app, Audience::default());
    let mut loud = comment(&"N".repeat(80), "Hi", Some(5));
    loud.by_artist = true;
    loud.artist_liked = Some(music::Contributor {
        name: "M".repeat(80),
        ..Default::default()
    });
    commented(&mut app, vec![loud]);
    let screen = drawn_in(&mut app, 120, 40);
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
    assert_eq!(lead(lines[row("COMMENTS")]), "COMMENTS");
    let head = format!("{}… · Artist at 0:05", "N".repeat(39));
    assert_eq!(lead(lines[row("NNN")]), head, "{screen}");
    let liked = format!("Liked by {}…", "M".repeat(47));
    assert_eq!(lead(lines[row("MMM")]), liked, "{screen}");
}

#[test]
fn enter_on_a_comment_s_moment_plays_the_song_from_it_and_on_show_all_opens_its_comments() {
    let mut app = on_its_page();
    commented(&mut app, three_comments());
    let song = app.song.page.as_ref().expect("its page").track.clone();
    drawn_in(&mut app, 120, 40);
    let selection = app.palette.selection;
    let lit = |app: &mut App| painted_in(app, 120, 40, |cell| cell.bg == selection);
    // After the album's songs: the moments, the comment pinned to none
    // being no stop, then what opens them all, then the credits.
    down(&mut app, 4);
    assert_eq!(lit(&mut app), "1:23");
    let enter = key(&mut app, KeyCode::Enter);
    let at = std::time::Duration::from_secs(83);
    assert!(
        matches!(enter, Some(Action::StartFrom(from)) if from == at),
        "{enter:?}"
    );
    down(&mut app, 1);
    assert_eq!(lit(&mut app), "0:07");
    app.now_playing.track = Some(song.clone());
    let enter = key(&mut app, KeyCode::Enter);
    let at = std::time::Duration::from_secs(7);
    assert!(
        matches!(enter, Some(Action::ResumeFrom(to)) if to == at),
        "{enter:?}"
    );
    down(&mut app, 1);
    assert_eq!(lit(&mut app).trim(), "Show all");
    down(&mut app, 1);
    assert_eq!(lit(&mut app).trim(), "Miles Davis");
    press(&mut app, KeyCode::Char('k'));
    // Another song plays: the pane opens on the page's all the same, the
    // lyrics shut under it.
    let mut other = song.clone();
    other.id = crate::domain::TrackId::from(42);
    app.now_playing.track = Some(other.clone());
    let enter = key(&mut app, KeyCode::Enter);
    assert!(matches!(enter, Some(Action::ToggleComments)), "{enter:?}");
    app.lyrics.open = true;
    let read = app.update(Action::ToggleComments);
    assert!(app.comments.open && !app.lyrics.open);
    // No service is signed in to here, so nothing is read: the pane
    // says of which song it would be.
    assert!(read.is_none(), "{read:?}");
    let of = app.comments.song(app.now_playing.track.as_ref());
    assert_eq!(of.map(|song| &song.id), Some(&song.id));
    // Shut, it is back on the song playing.
    app.update(Action::ToggleComments);
    let of = app.comments.song(app.now_playing.track.as_ref());
    assert_eq!(of.map(|song| &song.id), Some(&other.id));
}

#[test]
fn the_cursor_stays_on_what_it_is_on_as_the_rest_of_the_page_lands_or_is_laid_out_anew() {
    let mut app = on_its_page();
    down(&mut app, 4);
    assert_eq!(app.song.on(), songview::Item::Credit(0));
    commented(&mut app, three_comments());
    assert_eq!(app.song.on(), songview::Item::Credit(0));
    // Seven moments on lines of their own where the page is narrow, four
    // of them under the fold; all in sight where it is wide.
    let long = (1..=9).map(|n| format!("{} 0:0{n}", "word ".repeat(5)));
    let audience = Audience {
        description: Some(long.collect::<Vec<_>>().join(" ")),
        ..Default::default()
    };
    heard(&mut app, audience);
    for width in [120, 100, 200, 120] {
        drawn_in(&mut app, width, 40);
        assert_eq!(app.song.on(), songview::Item::Credit(0), "{width} wide");
    }
    let request = open_request(&app);
    let tracks = songs_like(&["Delta"]);
    app.update(Action::SongsLike { request, tracks });
    assert_eq!(app.song.on(), songview::Item::Credit(0));
}

#[test]
fn credits_unfolded_once_read_on_past_scroll_back_to_what_unfolded_them() {
    let mut app = with_credits(40);
    let (width, height) = (70, 16);
    drawn_in(&mut app, width, height);
    // To "Show all", the last stop, then on down the page.
    while app.song.on() != songview::Item::Fold {
        down(&mut app, 1);
        drawn_in(&mut app, width, height);
    }
    down(&mut app, 30);
    let screen = drawn_in(&mut app, width, height);
    assert!(!screen.contains("Show all"), "read past: {screen}");
    press(&mut app, KeyCode::Enter);
    let screen = drawn_in(&mut app, width, height);
    assert!(screen.contains("Show less"), "{screen}");
}

/// The page with its song drawn along its length, quiet but for a loud
/// middle, and three comments pinned along it.
fn with_a_waveform() -> App {
    let mut app = on_its_page();
    let mut levels = vec![0.2; 100];
    levels[40..60].fill(1.);
    let wave = Box::new(crate::catalogue::Waveform {
        levels,
        pinned: vec![
            comment("Ana", "What an\nintro", Some(10)),
            comment("Ben", "Same", Some(11)),
            comment("Cy", "The drop", Some(50)),
        ],
    });
    let request = open_request(&app);
    app.update(Action::SongWaveform { request, wave });
    app
}

/// The pane's `count` lines under the song's name, from the waveform's
/// first.
fn waveform_rows(app: &mut App, count: usize) -> Vec<String> {
    let screen = drawn_in(app, 120, 40);
    let lines: Vec<&str> = screen.lines().map(pane).collect();
    let first = lines.iter().position(|l| l.contains('█')).expect("bars");
    let row = |line: &&str| line.trim_end().to_owned();
    lines[first..first + count].iter().map(row).collect()
}

#[test]
fn how_loud_the_song_is_stands_under_its_name_with_a_mark_where_someone_commented() {
    let mut app = on_its_page();
    assert!(!drawn_in(&mut app, 120, 40).contains('█'));
    let mut app = with_a_waveform();
    let rows = waveform_rows(&mut app, 6);
    let at = |row: &str, c: char| row.chars().position(|x| x == c);
    let count = |row: &str, c: char| row.chars().filter(|x| *x == c).count();
    // 91 columns for 1:40: the loud fifth stands two rows tall, the rest
    // keeps the share a quiet stretch has.
    assert!(count(&rows[0], '█') == 18, "{rows:#?}");
    assert_eq!(count(&rows[1], '█'), count(&rows[0], '█'));
    assert_eq!(count(&rows[1], '▃') + count(&rows[1], '█'), 91, "{rows:#?}");
    // A mark under each moment, 0:10 and 0:11 being two columns.
    assert_eq!(count(&rows[2], '•'), 3, "{rows:#?}");
    let (mark, loud) = (at(&rows[2], '•'), at(&rows[0], '█'));
    assert_eq!(mark, Some(1 + 9), "a tenth of the way: {rows:#?}");
    assert_eq!(loud, Some(1 + 37), "{rows:#?}");
    // Nothing is said until it plays, its row left for that.
    assert_eq!(rows[3], "");
    assert_eq!(rows[4], "");
    assert!(rows[5].contains("ON KIND OF BLUE"), "{rows:#?}");
    // A song of unknown length has nothing to lay it along.
    app.song.page.as_mut().expect("its page").track.duration = std::time::Duration::ZERO;
    assert!(!drawn_in(&mut app, 120, 40).contains('█'));
    down(&mut app, 1);
    assert_eq!(app.song.on(), songview::Item::OnAlbum(0));
}

#[test]
fn the_waveform_fills_as_the_song_plays_and_says_what_was_commented_at_that_moment() {
    let mut app = with_a_waveform();
    let accent = app.palette.accent;
    let filled = |app: &mut App| {
        let bar =
            |cell: &ratatui::buffer::Cell| cell.fg == accent && matches!(cell.symbol(), "▃" | "█");
        painted_in(app, 120, 40, bar).chars().count()
    };
    assert_eq!(filled(&mut app), 0, "it is not the song playing");
    let playing = |app: &mut App, seconds| {
        app.now_playing.track = app.song.page.as_ref().map(|page| page.track.clone());
        app.now_playing.position = std::time::Duration::from_secs(seconds);
    };
    playing(&mut app, 25);
    assert_eq!(filled(&mut app), 23, "a quarter of 91 and the one it is in");
    assert_eq!(waveform_rows(&mut app, 4)[3], "", "no one commented there");
    // The first of two a second apart, for five seconds.
    for (at, said) in [
        (9, ""),
        (10, " Ana: What an intro"),
        (12, " Ana: What an intro"),
        (14, " Ana: What an intro"),
        (15, ""),
        (50, " Cy: The drop"),
    ] {
        playing(&mut app, at);
        assert_eq!(waveform_rows(&mut app, 4)[3], said, "at {at} seconds");
    }
    // Past the song's end the last bar is lit, and no further.
    playing(&mut app, 400);
    assert_eq!(filled(&mut app), 91 + 18);
}

#[test]
fn h_and_l_on_the_waveform_pick_a_moment_and_enter_plays_the_song_from_it() {
    let mut app = with_a_waveform();
    let selection = app.palette.selection;
    // The picked column lit over both rows of bars.
    let lit = |app: &mut App| {
        let bar = |cell: &ratatui::buffer::Cell| cell.bg == selection && cell.symbol() != "━";
        painted_in(app, 120, 40, bar)
    };
    // Off it, the keys pick nothing.
    press(&mut app, KeyCode::Char('l'));
    down(&mut app, 1);
    assert_eq!(app.song.on(), songview::Item::Wave);
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:00");
    assert_eq!(lit(&mut app).trim(), "▃");
    // Its bar stands out where it is full, over ground it covers.
    let text = app.palette.text;
    let bar = |cell: &ratatui::buffer::Cell| cell.bg == selection && cell.fg == text;
    assert_eq!(painted_in(&mut app, 120, 40, bar).trim(), "▃");
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:05");
    press(&mut app, KeyCode::Right);
    // What was said on the way there.
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:10  Ana: What an intro");
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:15  Ben: Same");
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Left);
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:05");
    let enter = key(&mut app, KeyCode::Enter);
    let at = std::time::Duration::from_secs(5);
    assert!(
        matches!(enter, Some(Action::StartFrom(from)) if from == at),
        "{enter:?}"
    );
    // Playing, the moment is the one playing until a key moves from it,
    // and again once it was played from.
    app.now_playing.track = app.song.page.as_ref().map(|page| page.track.clone());
    app.now_playing.position = std::time::Duration::from_secs(40);
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:40");
    press(&mut app, KeyCode::Char('l'));
    app.now_playing.position = std::time::Duration::from_secs(41);
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:45");
    let enter = key(&mut app, KeyCode::Enter);
    let at = std::time::Duration::from_secs(45);
    assert!(
        matches!(enter, Some(Action::ResumeFrom(to)) if to == at),
        "{enter:?}"
    );
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:41");
    // Two said within a step: the last of them. One said a whole step
    // before was told at that step.
    for (at, said) in [(12, " 0:12  Ben: Same"), (55, " 0:55")] {
        app.now_playing.position = std::time::Duration::from_secs(at);
        assert_eq!(waveform_rows(&mut app, 4)[3], said);
    }
    app.now_playing.position = std::time::Duration::from_secs(41);
    // Left for another row, a moment picked is let go of.
    press(&mut app, KeyCode::Char('l'));
    down(&mut app, 1);
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:41");
    // Another song playing has no moment in this one.
    if let Some(playing) = app.now_playing.track.as_mut() {
        playing.id = crate::domain::TrackId::from(42);
    }
    assert_eq!(waveform_rows(&mut app, 4)[3], " 0:00");
    // To the song's end, its last column, where one can be marked too.
    for _ in 0..21 {
        press(&mut app, KeyCode::Char('l'));
    }
    if let Some(wave) = app.song.wave.as_mut() {
        wave.pinned.push(comment("Di", "Encore", Some(100)));
    }
    let rows = waveform_rows(&mut app, 4);
    assert_eq!(rows[3], " 1:40  Di: Encore");
    assert_eq!(rows[2].chars().count(), 1 + 91, "{rows:#?}");
    assert_eq!(lit(&mut app).trim(), "▃");
    app.now_playing.track = app.song.page.as_ref().map(|page| page.track.clone());
    app.song.let_go();
    // What was said is cut to the pane.
    if let Some(wave) = app.song.wave.as_mut() {
        wave.pinned[2].body = "x".repeat(200);
    }
    app.now_playing.position = std::time::Duration::from_secs(50);
    let said = waveform_rows(&mut app, 4).remove(3);
    assert_eq!(said.chars().count(), 1 + 91, "{said}");
    assert!(said.ends_with('…'), "{said}");
}

#[test]
fn the_first_comments_read_for_a_page_that_was_left_are_dropped() {
    let mut app = on_its_page();
    let stale = open_request(&app);
    press(&mut app, KeyCode::Esc);
    app.tracks = some_tracks(&["Beta", "Gamma", "Alpha"]);
    let beta = app.tracks[0].clone();
    press(&mut app, KeyCode::Char('w'));
    let request = open_request(&app);
    let page = Box::new(page_of(beta));
    app.update(Action::SongLoaded { request, page });
    let comments = three_comments();
    app.update(Action::SongComments {
        request: stale,
        comments,
    });
    let screen = drawn_in(&mut app, 120, 40);
    assert!(!screen.contains("COMMENTS"), "{screen}");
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
fn slash_over_the_wait_for_a_song_leaves_the_keys_to_its_page_which_draws_no_filter_box() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Beta"]);
    let beta = app.tracks[0].clone();
    press(&mut app, KeyCode::Char('w'));
    press(&mut app, KeyCode::Char('/'));
    let request = open_request(&app);
    let page = Box::new(page_of(beta));
    app.update(Action::SongLoaded { request, page });
    down(&mut app, 1);
    let lit = highlighted(&mut app);
    assert!(lit.contains("Cut 1"), "{lit}");
}

#[test]
fn the_small_print_lists_what_the_service_gave_and_wraps_it_whole_fact_by_fact() {
    let _plain = icons::Fixed::at(false);
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    page.track.explicit = true;
    page.track.isrc = Some("USSM15900113".into());
    page.album_artist = Some("The Miles Davis Sextet".into());
    page.chips = ["Jazz", "modal", "cool", "calm"].map(String::from).to_vec();
    page.languages = vec!["fr".into(), "xx".into()];
    let screen = drawn_in(&mut app, 120, 40);
    for shown in [
        "Gamma E",
        " Jazz   modal   cool   calm ",
        "Label Columbia   Album artist The Miles Davis Sextet   Tempo 136 BPM   Language French, xx",
        "ISRC USSM15900113",
        "© 1959 Columbia Records",
    ] {
        assert!(screen.contains(shown), "{shown:?} in\n{screen}");
    }
    // Each kind of song on a ground of its own, the blank between them not.
    let surface = app.palette.surface;
    let chips = painted_in(&mut app, 120, 40, |cell| cell.bg == surface);
    assert!(chips.contains(" Jazz  modal  cool  calm "), "{chips:?}");
    // A fact that does not fit the line starts the next one whole.
    let narrow = drawn_in(&mut app, 70, 60);
    let lines: Vec<&str> = narrow.lines().map(|line| pane(line).trim()).collect();
    for whole in [
        "Label Columbia",
        "Album artist The Miles Davis Sextet",
        "Tempo 136 BPM   Language French, xx",
        "ISRC USSM15900113",
    ] {
        assert!(lines.contains(&whole), "{whole:?} in\n{narrow}");
    }

    // Nothing but what kind of song it is: no rule under it.
    let page = app.song.page.as_mut().expect("its page");
    (page.label, page.album_artist, page.tempo) = (None, None, None);
    (page.track.isrc, page.copyright) = (None, None);
    page.languages.clear();
    let screen = drawn_in(&mut app, 120, 40);
    let foot: Vec<&str> = screen.lines().map(pane).collect();
    let chips = foot
        .iter()
        .position(|l| l.contains(" Jazz "))
        .expect("chips");
    assert!(foot[chips + 1].trim().is_empty(), "{screen}");
    // And a copyright alone under its rule, no blank line over that.
    let page = app.song.page.as_mut().expect("its page");
    page.chips.clear();
    page.copyright = Some("© 1959 Columbia Records".into());
    let screen = drawn_in(&mut app, 120, 40);
    let foot: Vec<&str> = screen.lines().map(pane).collect();
    let notice = foot.iter().position(|l| l.contains("© 1959")).expect("it");
    assert!(foot[notice - 1].trim().starts_with("────"), "{screen}");
    assert!(foot[notice - 2].trim().is_empty(), "{screen}");
    assert!(foot[notice - 3].contains("Bill Evans") || foot[notice - 3].contains("Cut 3"));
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
        Option::zip(row("ON KIND OF BLUE"), row("SONG")).map(|(page, song)| page - song)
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
    let page = app.song.page.as_mut().expect("its page");
    page.place = Some(on_an_album_of(9, 4, &page.track));
    let screen = drawn_in(&mut app, 70, 24);
    assert!(!screen.contains("Bill Evans"), "{screen}");
    for _ in 0..11 {
        press(&mut app, KeyCode::Char('j'));
        drawn_in(&mut app, 70, 24);
    }
    let screen = drawn_in(&mut app, 70, 24);
    assert!(
        screen.contains("Bill Evans") && !screen.contains("ON KIND OF BLUE"),
        "{screen}"
    );
    for _ in 0..11 {
        press(&mut app, KeyCode::Char('k'));
        drawn_in(&mut app, 70, 24);
    }
    let screen = drawn_in(&mut app, 70, 24);
    assert!(screen.contains("ON KIND OF BLUE"), "{screen}");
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
    page.credits[0] = group("Main artist", &[("Gamma", Some("ar-9"))]);
    let c = key(&mut app, KeyCode::Char('c'));
    assert!(matches!(c, Some(Action::FetchTrackAlbum(_))), "{c:?}");
    let a = key(&mut app, KeyCode::Char('a'));
    assert!(matches!(a, Some(Action::FetchTrackArtist(_))), "{a:?}");
    down(&mut app, 4);
    press(&mut app, KeyCode::Enter);
    let opened = app.open.as_ref().and_then(|open| open.target.clone());
    assert_eq!(opened, Some(Collection::Artist("ar-9".into())));
}

#[test]
fn what_is_read_for_a_page_gone_from_is_there_when_it_is_gone_back_to() {
    let mut app = on_its_page();
    let request = open_request(&app);
    app.open_artist(crate::domain::Credit {
        id: "ar-1".into(),
        name: "Miles Davis".into(),
    });
    app.update(Action::SongsLike {
        request,
        tracks: songs_like(&["Delta"]),
    });
    app.update(Action::GoBack);
    assert!(drawn_in(&mut app, 120, 40).contains("Delta"));
}

#[test]
fn the_lyrics_over_the_comments_of_a_page_s_song_let_go_of_it() {
    let mut app = on_its_page();
    let song = app.song.page.as_ref().expect("its page").track.clone();
    app.comments.choose(song);
    app.update(Action::ToggleComments);
    assert!(app.comments.open && app.comments.song(None).is_some());
    app.update(Action::ToggleLyrics);
    assert!(app.lyrics.open && !app.comments.open);
    assert!(app.comments.song(None).is_none());
    // Shut already, it stays so.
    app.update(Action::ToggleLyrics);
    app.update(Action::ToggleLyrics);
    assert!(!app.comments.open);
}

#[test]
fn a_song_picked_at_its_very_end_starts_a_second_short_of_it() {
    let mut app = with_a_waveform();
    down(&mut app, 1);
    for _ in 0..25 {
        press(&mut app, KeyCode::Char('l'));
    }
    assert_eq!(waveform_rows(&mut app, 4)[3].trim(), "1:40");
    let enter = key(&mut app, KeyCode::Enter);
    let short = std::time::Duration::from_secs(99);
    assert!(
        matches!(enter, Some(Action::StartFrom(from)) if from == short),
        "{enter:?}"
    );
}

#[test]
fn a_song_chosen_and_not_yet_started_stands_where_it_is_to_start() {
    let mut app = with_a_waveform();
    let secs = std::time::Duration::from_secs;
    down(&mut app, 1);
    app.now_playing.track = app.song.page.as_ref().map(|page| page.track.clone());
    // Where the song before it was.
    app.now_playing.position = secs(40);
    app.starting = Some(secs(15));
    assert!(waveform_rows(&mut app, 4)[3].starts_with(" 0:15"));
    app.update(Action::ResumeFrom(secs(30)));
    assert!(waveform_rows(&mut app, 4)[3].starts_with(" 0:30"));
    assert_eq!(app.starting, Some(secs(30)));
    let started = crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    };
    app.update(Action::Playback(started));
    app.now_playing.position = secs(31);
    assert!(waveform_rows(&mut app, 4)[3].starts_with(" 0:31"));
    app.update(Action::ResumeFrom(secs(50)));
    assert_eq!(app.starting, None);
}

#[test]
fn the_songs_like_one_on_no_album_come_before_its_credits() {
    let mut app = on_its_page();
    app.song.page.as_mut().expect("its page").place = None;
    app.song.like = songs_like(&["Delta", "Epsilon"]);
    let mut on = Vec::new();
    for _ in 0..5 {
        on.push(app.song.on());
        down(&mut app, 1);
    }
    use songview::Item;
    let order = [Item::Song, Item::Like(0), Item::Like(1), Item::Credit(0)];
    assert_eq!(on[..4], order);
}

#[test]
fn names_two_columns_a_letter_keep_the_plays_in_their_column() {
    let mut app = on_its_page();
    let fan = |name: &str| Fan {
        name: name.into(),
        plays: 4,
        ..Default::default()
    };
    app.song.audience.top_fans = vec![fan("Ada"), fan("夜に駆ける")];
    let buffer = buffer_in(&mut app, 120, 40);
    let column = |row: u16| {
        let cell = |x: u16| buffer[(x, row)].symbol();
        (0..114).find(|x| (0..7).map(|n| cell(x + n)).collect::<String>() == "4 plays")
    };
    let columns: Vec<u16> = (0..40).filter_map(column).collect();
    assert_eq!(columns.len(), 2);
    assert_eq!(columns[0], columns[1]);
}

#[test]
fn a_file_deleted_leaves_the_songs_of_the_album_and_those_like_it() {
    let mut app = on_its_page();
    let mut like = songs_like(&["Delta", "Epsilon"]);
    like[0].id = crate::domain::TrackId::from(900);
    app.song.like = like;
    let deleted = |app: &mut App, id: u64| {
        app.update(Action::FileDeleted {
            id: crate::domain::TrackId::from(id),
            title: "One".into(),
        })
    };
    // The cursor on the page's own song there, below the one to go.
    down(&mut app, 2);
    deleted(&mut app, 900);
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        !screen.contains("Cut 1") && !screen.contains("Delta"),
        "{screen}"
    );
    // Each still under its number, the page's own still marked.
    assert!(screen.contains("2  Gamma") && screen.contains("3  Cut 3"));
    let accent = app.palette.accent;
    let own = painted_in(&mut app, 120, 40, |cell| cell.fg == accent);
    assert!(own.contains("Gamma"), "{own}");
    // The last of the others gone, there is no album around it to show.
    deleted(&mut app, 902);
    let screen = drawn_in(&mut app, 120, 40);
    assert!(!screen.contains("ON KIND OF BLUE"), "{screen}");
}

#[test]
fn the_cursor_stays_on_its_song_as_a_file_listed_above_it_is_deleted_and_near_its_own() {
    // The cursor `steps` down the page of the second of an album of `count`,
    // whose first and third are among the songs like it too: the row it
    // lights once the file of the song `gone` is deleted.
    let lit_without = |count: usize, steps: usize, gone: u64| {
        let mut app = on_its_page();
        let page = app.song.page.as_mut().expect("its page");
        page.place = Some(on_an_album_of(count, 1, &page.track));
        app.song.like = songs_like(&["Cut 1", "Cut 3", "Zeta"]);
        app.song.like[0].id = crate::domain::TrackId::from(900);
        app.song.like[1].id = crate::domain::TrackId::from(902);
        down(&mut app, steps);
        app.update(Action::FileDeleted {
            id: crate::domain::TrackId::from(gone),
            title: "One".into(),
        });
        highlighted(&mut app)
    };
    // One above it on the album, then among those like it.
    assert_eq!(lit_without(3, 2, 900), "2 Gamma 1:40");
    assert_eq!(lit_without(3, 7, 900), "Cut 3 Band 2 1:40");
    // Its own: the one after it, or before it where it was the last.
    assert_eq!(lit_without(4, 3, 902), "4 Cut 4 1:40");
    assert_eq!(lit_without(3, 3, 902), "2 Gamma 1:40");
}

#[test]
fn j_goes_past_a_song_listed_twice_among_those_like_the_page_s() {
    let mut app = on_its_page();
    let mut like = songs_like(&["Delta", "Epsilon"]);
    like.push(like[0].clone());
    app.song.like = like;
    down(&mut app, 8);
    // Drawn, which lays the page out anew and finds the cursor its row.
    assert_eq!(highlighted(&mut app), "Delta Band 1 1:40");
    assert_eq!(app.song.on(), songview::Item::Like(2), "the second of them");
}

#[test]
fn tags_written_show_on_the_page_gone_back_to_in_every_list_it_holds() {
    let mut app = on_its_page();
    app.song.like = songs_like(&["Delta"]);
    app.open_artist(crate::domain::Credit {
        id: "ar-1".into(),
        name: "Miles Davis".into(),
    });
    let own = app.back.last().and_then(|level| level.song.page.as_ref());
    let own = own.expect("its page").track.id.clone();
    let each = [
        (own, "Gamma, live"),
        (crate::domain::TrackId::from(700), "Like, live"),
        (crate::domain::TrackId::from(900), "Cut, live"),
    ];
    for (id, title) in each {
        let mut fresh = some_tracks(&[title]).remove(0);
        fresh.id = id;
        app.update(Action::TagsWritten {
            session: app.session.clone().expect("signed in"),
            track: Box::new(fresh),
            albums: Vec::new(),
        });
    }
    app.update(Action::GoBack);
    // The status line names the last one written.
    app.status = None;
    let screen = drawn_in(&mut app, 120, 40);
    assert!(
        screen.contains("Like, live") && screen.contains("Cut, live"),
        "{screen}"
    );
    // In its name and in its place on the album.
    assert_eq!(screen.matches("Gamma, live").count(), 2, "{screen}");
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
    let read = app.update(close);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
    // Read again, as on any way back, for a song starred on the page.
    let the_tracks =
        |read: &Option<Action>| matches!(read, Some(Action::LoadList(sidebar::Section::Tracks)));
    assert!(the_tracks(&read), "{read:?}");
    // With nothing left under it in the history, too.
    let mut app = on_its_page();
    app.back.clear();
    let close = app.update(deleted(&id)).expect("the page closed");
    let read = app.update(close);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
    assert!(the_tracks(&read), "{read:?}");
}

#[test]
fn neither_back_nor_forward_comes_to_the_page_of_a_song_whose_file_was_deleted_since() {
    let mut found = Vec::new();
    for (left_by, looked_for_by) in [("", "]"), ("[", "]"), ("75", "[[")] {
        let mut app = on_its_page();
        // Moved since its row was read: the page was asked for by the id it
        // had, and has the one it has now.
        let id = crate::domain::TrackId::from("local:/music/moved.flac");
        app.song.page.as_mut().expect("its page").track.id = id.clone();
        for c in left_by.chars() {
            press(&mut app, KeyCode::Char(c));
        }
        let title = "Gamma".into();
        if let Some(close) = app.update(Action::FileDeleted { id, title }) {
            app.update(close);
        }
        for c in looked_for_by.chars() {
            press(&mut app, KeyCode::Char(c));
            if app.showing() == Showing::Song {
                found.push((left_by, looked_for_by));
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_search_left_over_the_page_of_a_song_whose_file_was_deleted_since_is_come_back_to_without_it() {
    let mut app = on_its_page();
    let id = app.song.page.as_ref().expect("its page").track.id.clone();
    search_over(&mut app, some_results(), searchview::Tab::Albums);
    press(&mut app, KeyCode::Enter);
    let title = "Gamma".into();
    app.update(Action::FileDeleted { id, title });
    press(&mut app, KeyCode::Char('['));
    assert_eq!(app.showing(), Showing::Search(searchview::Tab::Albums));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Tracks));
}

#[test]
fn a_row_just_under_the_pane_is_scrolled_to_and_no_further() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    page.place = Some(on_an_album_of(9, 4, &page.track));
    // The pane's last row, above the line over the player.
    let bottom = |screen: &str| {
        let lines: Vec<&str> = screen.lines().collect();
        let rule = lines
            .iter()
            .position(|l| l.starts_with('─'))
            .expect("the rule");
        lines[rule - 1].to_owned()
    };
    down(&mut app, 9);
    drawn_in(&mut app, 70, 24);
    for name in ["Miles Davis", "Bill Evans"] {
        press(&mut app, KeyCode::Char('j'));
        let screen = drawn_in(&mut app, 70, 24);
        assert!(
            bottom(&screen).contains(name),
            "{name} at the bottom of\n{screen}"
        );
    }
}

#[test]
fn a_credit_beside_the_album_s_songs_is_scrolled_to_as_well() {
    let mut app = on_its_page();
    let page = app.song.page.as_mut().expect("its page");
    let names: Vec<String> = (1..=7).map(|n| format!("Player {n}")).collect();
    page.credits = (names.iter())
        .map(|name| group(&format!("Role of {name}"), &[(name, None)]))
        .collect();
    // Seven of them in their column, three lines each: more than the
    // pane has under the song's name.
    let screen = drawn_in(&mut app, 120, 20);
    assert!(
        screen.contains("CREDITS") && !screen.contains("Player 7"),
        "{screen}"
    );
    for _ in 0..10 {
        press(&mut app, KeyCode::Char('j'));
        drawn_in(&mut app, 120, 20);
    }
    let screen = drawn_in(&mut app, 120, 20);
    assert!(
        screen.contains("Player 7") && !screen.contains("CREDITS"),
        "{screen}"
    );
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
    // Names long enough to run into the last column if they could.
    let page = app.song.page.as_mut().expect("its page");
    page.place = Some(on_an_album_of(9, 4, &page.track));
    page.credits[1].people[0].name = "x".repeat(400);
    page.album = Some("y".repeat(400));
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

#[test]
fn at_on_a_comment_of_the_page_opens_the_page_of_whoever_wrote_it() {
    let mut app = on_its_page();
    let shelf = crate::catalogue::Shelf {
        accounts: [("fan".to_owned(), music::UserDetail::default())].into(),
        own_page: Some("sam".into()),
        ..Default::default()
    };
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    let mut comments = three_comments();
    comments[1].author.id = "fan".into();
    commented(&mut app, comments);
    // The lurker's comment is the page's, on no other.
    let on_the_song = |app: &mut App| drawn_in(app, 120, 40).contains("Lurker");
    assert!(on_the_song(&mut app));
    let asked = |app: &App| app.open.as_ref().and_then(|open| open.target.clone());
    // On the fan's, left at 1:23: their page, a step from the song's.
    down(&mut app, 4);
    assert_eq!(app.song.on(), songview::Item::Moment(1));
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked(&app), Some(Collection::User("fan".into())));
    let request = open_request(&app);
    let page = Box::new(crate::library::AccountPage {
        id: "fan".into(),
        name: "Fanny Mae".into(),
        ..Default::default()
    });
    app.update(Action::AccountLoaded { request, page });
    let screen = drawn_in(&mut app, 120, 40);
    assert!(screen.contains("Fanny Mae"), "{screen}");
    press(&mut app, KeyCode::Esc);
    assert!(on_the_song(&mut app));
    // Under a search the page is out of sight: the key is for what was
    // found, songs that name no one.
    search_over(&mut app, some_results(), searchview::Tab::Tracks);
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked(&app), Some(Collection::User("sam".into())));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    assert!(on_the_song(&mut app));
    // The lurker goes by no id: no page, and not the listener's own.
    down(&mut app, 1);
    press(&mut app, KeyCode::Char('@'));
    let screen = drawn_in(&mut app, 120, 40);
    let unsaid = "this comment does not say whose it is";
    assert!(
        screen.contains(unsaid) && screen.contains("Lurker"),
        "{screen}"
    );
    // Off the comments, the key is what it is anywhere.
    down(&mut app, 1);
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked(&app), Some(Collection::User("sam".into())));
}

/// On the page of a song that three of the people followed liked and
/// three fans played, where some of them have a page.
fn with_listeners_who_have_pages() -> App {
    let mut app = on_its_page();
    let shelf = crate::catalogue::Shelf {
        accounts: [("ben".to_owned(), music::UserDetail::default())].into(),
        own_page: Some("sam".into()),
        ..Default::default()
    };
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    let liker = |name: &str, account: Option<&str>| crate::library::Liker {
        name: name.into(),
        account: account.map(str::to_owned),
    };
    let fan = |name: &str, account: Option<&str>| Fan {
        name: name.into(),
        plays: 4,
        account: account.map(str::to_owned),
        ..Default::default()
    };
    let audience = Audience {
        likers: vec![
            liker("Ana", None),
            liker("Ben", Some("ben")),
            liker("Cy", Some("cy")),
        ],
        top_fans: vec![fan("Zed", None), fan("Yan", Some("yan"))],
        first_fans: vec![fan("Xi", Some("xi"))],
        first_days: 7,
        ..Default::default()
    };
    heard(&mut app, audience);
    app
}

#[test]
fn enter_on_someone_who_liked_the_song_or_on_one_of_its_fans_opens_their_page() {
    use songview::Item;
    let mut app = with_listeners_who_have_pages();
    let (selection, accent) = (app.palette.selection, app.palette.accent);
    let lit = |app: &mut App| painted_in(app, 120, 40, |cell| cell.bg == selection);
    let asked = |app: &App| app.open.as_ref().and_then(|open| open.target.clone());
    // Those with a page stand out, as a credit with an artist's does.
    let linked = painted_in(&mut app, 120, 40, |cell| cell.fg == accent);
    for name in ["Ben", "Yan", "Xi"] {
        assert!(linked.contains(name), "{name} in {linked}");
    }
    assert!(
        !linked.contains("Ana") && !linked.contains("Zed"),
        "{linked}"
    );
    // Of the two the line names, Ana has no page; Cy is one of the "more".
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.song.on(), Item::Liker(1));
    assert_eq!(lit(&mut app), "Ben");
    press(&mut app, KeyCode::Enter);
    assert_eq!(asked(&app), Some(Collection::User("ben".into())));
    let request = open_request(&app);
    let page = Box::new(crate::library::AccountPage {
        id: "ben".into(),
        name: "Benjamin".into(),
        ..Default::default()
    });
    app.update(Action::AccountLoaded { request, page });
    let screen = drawn_in(&mut app, 120, 40);
    assert!(screen.contains("Benjamin"), "{screen}");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('j'));
    assert!(!matches!(app.song.on(), Item::Liker(_)), "no one else");
    // Among the fans, Zed has no page; Xi is on the other board.
    shown_on_the_way(&mut app, Item::Fan(1), (120, 40), pressing('j'));
    assert_eq!(lit(&mut app), "Yan");
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked(&app), Some(Collection::User("yan".into())));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.song.on(), Item::Fan(2));
    assert_eq!(lit(&mut app), "Xi");
    press(&mut app, KeyCode::Enter);
    assert_eq!(asked(&app), Some(Collection::User("xi".into())));
}

#[test]
fn those_who_liked_the_song_are_said_in_full_on_the_lines_a_narrow_pane_takes() {
    let mut app = with_listeners_who_have_pages();
    let audience = &mut app.song.audience;
    audience.likers[0].name = "Anastasia Lima-Costa".into();
    audience.likers[1].name = "Benedict Montgomery".into();
    let screen = drawn_in(&mut app, 70, 24);
    // Without the scroll bar at the pane's edge.
    let text = |line| pane(line).trim_matches([' ', '█', '║']);
    let lines: Vec<&str> = screen.lines().map(text).collect();
    let first = lines
        .iter()
        .position(|line| line.starts_with("Liked by"))
        .expect("who liked it");
    let said: Vec<&str> = (lines[first..].iter().copied())
        .take_while(|line| !line.is_empty())
        .collect();
    let whole = "Liked by Anastasia Lima-Costa, Benedict Montgomery and one more you follow";
    assert!(said.len() > 1, "{screen}");
    assert_eq!(said.join(" "), whole, "{screen}");
    // On a pane too short for it, the line of the name the cursor is on is
    // scrolled to, under the one the sentence starts on.
    app.song.audience.likes = Some(2_700);
    let short = drawn_in(&mut app, 70, 12);
    assert!(!short.contains("Benedict"), "{short}");
    press(&mut app, KeyCode::Char('j'));
    let short = drawn_in(&mut app, 70, 12);
    assert!(short.contains("Benedict"), "{short}");
    // A name wider than the pane is cut where it can be seen to be.
    app.song.audience.likers[0].name = "Ana".repeat(30);
    let screen = drawn_in(&mut app, 70, 24);
    assert!(screen.contains("Ana…,"), "{screen}");
}

#[test]
fn the_people_a_song_s_page_names_are_come_to_in_the_order_they_are_drawn() {
    use songview::Item;
    let mut app = with_listeners_who_have_pages();
    app.song.like = songs_like(&["Delta"]);
    drawn_in(&mut app, 120, 60);
    let mut stops = vec![app.song.on()];
    for _ in 0..20 {
        press(&mut app, KeyCode::Char('j'));
        if stops.last() != Some(&app.song.on()) {
            stops.push(app.song.on());
        }
    }
    assert_eq!(stops[..2], [Item::Song, Item::Liker(1)]);
    let last = [Item::Credit(1), Item::Fan(1), Item::Fan(2), Item::Like(0)];
    assert!(stops.ends_with(&last), "{stops:?}");
    // Under a search the page is out of sight, and the key not for them.
    while app.song.on() != Item::Fan(1) {
        press(&mut app, KeyCode::Char('k'));
    }
    search_over(&mut app, some_results(), searchview::Tab::Tracks);
    press(&mut app, KeyCode::Char('@'));
    let asked = app.open.as_ref().and_then(|open| open.target.clone());
    assert_eq!(asked, Some(Collection::User("sam".into())));
}

#[test]
fn the_waveform_is_whole_under_the_cursor_below_a_sentence_that_takes_several_lines() {
    let mut app = with_listeners_who_have_pages();
    let audience = &mut app.song.audience;
    audience.likes = Some(2_700);
    audience.likers[0].name = "Anastasia Lima-Costa".into();
    audience.likers[1].name = "Benedict Montgomery".into();
    let request = open_request(&app);
    let wave = Box::new(crate::catalogue::Waveform {
        levels: vec![1.; 40],
        pinned: Vec::new(),
    });
    app.update(Action::SongWaveform { request, wave });
    let size = (70, 14);
    // The rows of the pane the waveform takes, all of them full.
    let rows = |app: &mut App| {
        let screen = drawn_in(app, size.0, size.1);
        let full = |line: &&str| pane(line).contains("████");
        (screen.lines().filter(full).count(), screen)
    };
    let tall = drawn_in(&mut app, 70, 40);
    let whole = tall.lines().filter(|l| pane(l).contains("████")).count();
    assert!(whole > 1, "{tall}");
    shown_on_the_way(&mut app, songview::Item::Wave, size, pressing('j'));
    let (drawn, screen) = rows(&mut app);
    assert_eq!(drawn, whole, "{screen}");
    // Come back to from under it as well.
    shown_on_the_way(&mut app, songview::Item::Credit(0), size, pressing('j'));
    let screen = drawn_in(&mut app, size.0, size.1);
    assert!(screen.contains("Miles Davis"), "{screen}");
    shown_on_the_way(&mut app, songview::Item::Wave, size, pressing('k'));
    let (drawn, screen) = rows(&mut app);
    assert_eq!(drawn, whole, "{screen}");
}
