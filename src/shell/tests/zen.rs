use super::*;

fn playing(section: sidebar::Section) -> App {
    let mut app = signed_in(section);
    app.tracks = some_tracks(&["Hidden Row"]);
    app.now_playing.track = Some(crate::domain::Track::sample(
        "The Boat I Row",
        "Tame Impala",
        std::time::Duration::from_secs(238),
    ));
    app.now_playing.quality = Some("24-bit 44.1kHz".into());
    app
}

fn frame(app: &mut App) -> ratatui::buffer::Buffer {
    frame_of(app, 100)
}

fn frame_of(app: &mut App, width: u16) -> ratatui::buffer::Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 40)).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    terminal.backend().buffer().clone()
}

#[test]
fn b_in_zen_leaves_the_sidebar_as_it_was() {
    // Zen draws no sidebar either way: the key would change, and keep,
    // what nothing on screen shows.
    let mut app = playing(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    assert!(key(&mut app, KeyCode::Char('B')).is_none());
    let back = key(&mut app, KeyCode::Char('Z')).expect("Z leaves zen");
    app.update(back);
    assert!(drawn(&mut app).contains("Playlists"), "still listed");
}

#[test]
fn z_opens_zen_and_the_same_key_closes_it_back_onto_the_view() {
    let mut app = playing(sidebar::Section::Tracks);
    let before = app.showing();
    assert!(key(&mut app, KeyCode::Char('Z')).is_none());
    assert_eq!(app.showing(), Showing::Zen);

    let back = key(&mut app, KeyCode::Char('Z')).expect("Z leaves zen");
    app.update(back);
    assert_eq!(app.showing(), before);
}

#[test]
fn escape_leaves_zen_like_any_other_view() {
    let mut app = playing(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    let back = key(&mut app, KeyCode::Esc).expect("esc leaves zen");
    app.update(back);
    assert_ne!(app.showing(), Showing::Zen);
}

#[test]
fn zen_draws_the_playing_track_centred_with_no_sidebar_and_no_hidden_view() {
    let mut app = playing(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    let buf = frame(&mut app);
    let text = geometry::text(&buf);

    assert!(!text.contains("Hidden Row"), "the view under zen:\n{text}");
    assert!(
        !text.contains(sidebar::Section::Tracks.label()),
        "the sidebar:\n{text}"
    );

    let bar_top = layout::split(buf.area).now_playing.y;
    let title = geometry::find(&buf, "The Boat I Row").expect("the title");
    assert!(title.row < bar_top, "the title above the bar:\n{text}");
    geometry::assert_centred(title, &buf);
    let artist = geometry::find(&buf, "Tame Impala").expect("the artist");
    assert!(artist.row > title.row && artist.row < bar_top);
    geometry::assert_centred(artist, &buf);
    // And the bar is still there, its time and all.
    assert!(text.contains("3:58"), "the bar:\n{text}");
    // Without the names a second time: they are above it.
    let names = text.matches("The Boat I Row").count();
    assert_eq!(names, 1, "the title once:\n{text}");
    // Nor the rule above it, nor the quality badge and the spectrum.
    assert!(
        !geometry::row(&buf, bar_top).contains('─'),
        "the rule:\n{text}"
    );
    assert!(!text.contains("44.1"), "the quality:\n{text}");
}

#[test]
fn zen_with_nothing_playing_says_so() {
    let mut app = signed_in(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    let text = geometry::text(&frame(&mut app));
    assert!(text.contains("Nothing playing"), "{text}");
}

#[test]
fn in_zen_the_track_keys_act_on_the_playing_track() {
    // What the user sees is what `A`, `c` and `a` act on: the hidden
    // list's selection is not on screen.
    let mut app = playing(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    assert_eq!(
        app.selected_track().map(|t| t.title),
        Some("The Boat I Row".to_string())
    );
    assert!(matches!(
        key(&mut app, KeyCode::Char('A')),
        Some(Action::ToggleFavourite)
    ));
}

#[test]
fn z_needs_a_session() {
    let mut app = App::default();
    assert!(key(&mut app, KeyCode::Char('Z')).is_none());
    assert_ne!(app.showing(), Showing::Zen);
}

#[test]
fn in_zen_no_hidden_card_is_selected() {
    // `F` and the rest act on the selected card: in zen there is none.
    let mut app = with_albums(3);
    assert!(app.selected_card().is_some(), "the grid has one");
    app.now_playing = playing(sidebar::Section::Albums).now_playing;
    key(&mut app, KeyCode::Char('Z'));
    assert!(app.selected_card().is_none());
}

#[test]
fn in_zen_the_movement_keys_reach_nothing_hidden() {
    let mut app = playing(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    for code in [KeyCode::Enter, KeyCode::Char('j'), KeyCode::Char('k')] {
        assert!(key(&mut app, code).is_none(), "{code:?}");
    }
    assert_eq!(app.tracklist.selected, 0);
    // The transport still works.
    assert!(matches!(
        key(&mut app, KeyCode::Char(' ')),
        Some(Action::TogglePause)
    ));
}

#[test]
fn a_cover_on_screen_stays_behind_the_box_that_opens_over_it_and_the_next_waits_for_it() {
    // iTerm2 paints a picture over every cell of its cover when it is sent
    // it. One it has already is not sent again, and the box is written over
    // it; the next song's would hide what the box says.
    let mut app = playing(sidebar::Section::Tracks);
    let mut picker = ratatui_image::picker::Picker::halfblocks();
    picker.set_protocol_type(ratatui_image::picker::ProtocolType::Iterm2);
    let picture =
        |c| image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([c; 3])));
    let mut art = artwork::Artwork::holding(picker, "now", picture(0));
    art.hold("next", picture(255));
    app.artwork = Some(art);
    let play = |app: &mut App, cover: &str| {
        let track = app.now_playing.track.as_mut().expect("playing");
        track.cover = Some(cover.into());
    };
    let shown = |app: &mut App| {
        let screen = geometry::text(&frame(app));
        (
            screen.contains("1337;File="),
            screen.contains("to a playlist"),
        )
    };
    play(&mut app, "now");
    key(&mut app, KeyCode::Char('Z'));
    assert_eq!(shown(&mut app), (true, false));
    press(&mut app, KeyCode::Char('P'));
    assert_eq!(shown(&mut app), (true, true), "behind the box");
    assert_eq!(shown(&mut app), (true, true), "and in the next frame");
    play(&mut app, "next");
    assert_eq!(shown(&mut app), (false, true), "the next song's");
    press(&mut app, KeyCode::Esc);
    assert_eq!(shown(&mut app), (true, false), "once the box is closed");
}

/// The columns of `row` in the stand-in for the cover's colour.
fn cover_on(buf: &ratatui::buffer::Buffer, app: &App, row: u16) -> Option<(u16, u16)> {
    let cover = |x: &u16| buf[(*x, row)].bg == app.palette.placeholder;
    let first = (0..buf.area.width).find(cover)?;
    Some((first, (0..buf.area.width).rev().find(cover)? + 1))
}

/// Zen with the lyrics open on forty synced lines, `at` seconds in.
fn reading(at: u64) -> App {
    reading_of(40, "", at)
}

/// As `reading`, on `count` lines ten seconds apart that each end on `more`.
fn reading_of(count: u64, more: &str, at: u64) -> App {
    let mut app = playing(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    let open = key(&mut app, KeyCode::Char('L')).expect("L opens the lyrics");
    app.update(open);
    let lines = (0..count).map(|i| music::LyricsLine {
        start: std::time::Duration::from_secs(i * 10),
        text: format!("Line {i} sung{more}"),
        ..Default::default()
    });
    let lyrics = music::Lyrics::Synced {
        lines: lines.collect(),
    };
    let id = app.now_playing.track.as_ref().unwrap().id.clone();
    let credit = vec!["Lyrics from LrcLib".to_owned()];
    let found = lyricsview::Found::Sheet { lyrics, credit };
    app.update(Action::LyricsLoaded { id, found });
    app.now_playing.position = std::time::Duration::from_secs(at);
    app
}

/// Playing a song whose lyrics are held: one line and how it is read, as
/// a search leaves a Japanese sheet.
fn japanese() -> App {
    let mut app = playing(sidebar::Section::Tracks);
    let read = music::RomanizedText {
        text: "read like this".into(),
        words: None,
        writing_system: music::WritingSystem::Japanese,
    };
    let line = music::LyricsLine {
        text: "Line sung".into(),
        romanized: Some(read),
        ..Default::default()
    };
    let lyrics = music::Lyrics::Synced {
        lines: std::iter::once(line).collect(),
    };
    let id = app.now_playing.track.as_ref().unwrap().id.clone();
    let credit = Vec::new();
    let found = lyricsview::Found::Sheet { lyrics, credit };
    app.update(Action::LyricsLoaded { id, found });
    app
}

#[test]
fn a_line_is_read_romanised_in_the_pane_and_in_zen_until_its_row_in_settings_turns_it_off() {
    let mut app = japanese();
    press(&mut app, KeyCode::Char('L'));
    let pane = drawn(&mut app);
    assert!(pane.contains("read like this"), "as in Sonora:\n{pane}");
    press(&mut app, KeyCode::Char('Z'));
    let zen = geometry::text(&frame(&mut app));
    assert!(zen.contains("read like this"), "beside the cover:\n{zen}");
    assert!(!zen.contains('╭'), "no pane around them:\n{zen}");

    let mut app = japanese();
    app.sidebar.set_offered(&[sidebar::Section::Settings]);
    app.sidebar.select(sidebar::Section::Settings);
    let japanese = settings::Setting::Romanize(music::WritingSystem::Japanese);
    let row = settings::Setting::ALL.iter().position(|s| *s == japanese);
    app.settings.selected = row.expect("listed");
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('L'));
    let pane = drawn(&mut app);
    assert!(pane.contains("Line sung"), "{pane}");
    assert!(!pane.contains("read like this"), "at once:\n{pane}");
    press(&mut app, KeyCode::Char('Z'));
    let zen = geometry::text(&frame(&mut app));
    assert!(zen.contains("Line sung"), "{zen}");
    assert!(!zen.contains("read like this"), "nor in Zen:\n{zen}");
}

#[test]
fn the_lyrics_open_beside_the_cover_and_ask_for_a_redraw_not_a_wipe() {
    // A wipe blanked the screen and the terminal took a moment to put the
    // large cover back. A redraw writes every cell again over what is up.
    let mut app = playing(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    frame(&mut app);
    app.take_repaint();

    let open = key(&mut app, KeyCode::Char('L')).expect("L opens the lyrics");
    app.update(open);
    assert_eq!(app.take_repaint(), Repaint::Redraw);
    let with = frame(&mut app);
    let text = geometry::text(&with);
    assert!(!text.contains('╭'), "no pane around them:\n{text}");
    let words = geometry::find(&with, "Looking for the words").expect("the words");
    let (left, right) = cover_on(&with, &app, words.row).expect("the cover on the same row");
    assert!(right < words.start, "the words on its right:\n{text}");
    let title = geometry::find(&with, "The Boat I Row").expect("the title");
    let cover = geometry::Span {
        start: left,
        end: right,
        row: words.row,
    };
    geometry::assert_centred_on(title, cover, &with);

    // A track whose words are not asked for yet is playing all the same.
    app.lyrics.found.clear();
    assert!(geometry::text(&frame(&mut app)).contains("Looking for the words"));

    let close = key(&mut app, KeyCode::Esc).expect("esc closes them");
    app.update(close);
    assert_eq!(app.take_repaint(), Repaint::Redraw);
    assert_eq!(app.showing(), Showing::Zen, "the lyrics alone closed");
    let without = frame(&mut app);
    let title = geometry::find(&without, "The Boat I Row").expect("the title");
    geometry::assert_centred(title, &without);
}

#[test]
fn in_zen_the_line_sung_is_level_with_the_middle_of_the_cover_until_j_scrolls_by_hand() {
    let mut app = reading(205);
    let buf = frame(&mut app);
    let text = geometry::text(&buf);
    let sung = geometry::find(&buf, "Line 20 sung").expect("the line sung");
    let rows: Vec<u16> = (0..40)
        .filter(|y| cover_on(&buf, &app, *y).is_some())
        .collect();
    let middle = (rows[0] + rows[rows.len() - 1]) / 2;
    assert!(sung.row.abs_diff(middle) <= 2, "{middle}:\n{text}");
    // One edge for every line, as a column beside a picture.
    let next = geometry::find(&buf, "Line 21 sung").expect("the line to come");
    assert_eq!(next.start, sung.start, "{text}");
    // Clear of the window's edge, over them as beside them.
    assert_eq!(geometry::occupied(&buf, 0), None, "{text}");

    assert!(key(&mut app, KeyCode::Char('j')).is_none());
    let buf = frame(&mut app);
    let below = geometry::find(&buf, "Line 21 sung").expect("the next line");
    assert_eq!(below.row, sung.row, "one row further, from where it was");
}

#[test]
fn lines_that_wrap_beside_the_cover_leave_the_one_sung_level_with_its_middle() {
    let mut app = reading_of(40, " on and on past the edge of its half", 205);
    let buf = frame_of(&mut app, 80);
    let sung = geometry::find(&buf, "Line 20 sung").expect("the line sung");
    assert!(sung.row.abs_diff(17) <= 1, "{}", geometry::text(&buf));
}

#[test]
fn a_sheet_short_enough_to_show_whole_in_zen_stays_put_in_the_middle_of_its_half() {
    // Thirty, a blank one and the credit are as many as its rows.
    for count in [20, 30] {
        let mut app = reading_of(count, "", 5);
        let first = geometry::find(&frame(&mut app), "Line 0 sung").expect("the first line");
        app.now_playing.position = std::time::Duration::from_secs(count * 10 - 5);
        let buf = frame(&mut app);
        let text = geometry::text(&buf);
        assert_eq!(geometry::find(&buf, "Line 0 sung"), Some(first), "{text}");
        let credit = geometry::find(&buf, "Lyrics from LrcLib").expect("the credit");
        let under = layout::split(buf.area).now_playing.y - 1 - credit.row;
        assert!(first.row.abs_diff(under) <= 1, "{under} under it:\n{text}");
    }
}

#[test]
fn on_a_terminal_under_80_columns_the_lyrics_take_the_place_of_the_cover_in_zen() {
    let mut app = reading(205);
    let buf = frame_of(&mut app, 79);
    let text = geometry::text(&buf);
    let sung = geometry::find(&buf, "Line 20 sung").expect("the line sung");
    geometry::assert_centred(sung, &buf);
    assert!(
        (0..40).all(|y| cover_on(&buf, &app, y).is_none()),
        "no cover:\n{text}"
    );
    let title = geometry::find(&buf, "The Boat I Row").expect("the title");
    geometry::assert_centred(title, &buf);
    assert!(title.row > sung.row, "under the words:\n{text}");
    assert_eq!(geometry::occupied(&buf, 0), None, "{text}");
    assert!(text.contains("Tame Impala"), "{text}");

    let buf = frame_of(&mut app, 80);
    let sung = geometry::find(&buf, "Line 20 sung").expect("the line sung");
    assert!(cover_on(&buf, &app, sung.row).is_some(), "beside it at 80");
}

#[test]
fn the_lyrics_opened_in_zen_with_nothing_playing_say_so_until_esc_closes_them() {
    let mut app = signed_in(sidebar::Section::Tracks);
    key(&mut app, KeyCode::Char('Z'));
    let open = key(&mut app, KeyCode::Char('L')).expect("L opens the lyrics");
    app.update(open);
    // Never open and out of sight: esc would close what nothing shows.
    let said = geometry::text(&frame(&mut app));
    assert!(said.contains("Nothing is playing."), "{said}");
    let close = key(&mut app, KeyCode::Esc).expect("esc closes them");
    app.update(close);
    let left = geometry::text(&frame(&mut app));
    assert!(!left.contains("Nothing is playing."), "{left}");
    assert!(left.contains("Nothing playing"), "{left}");
}

#[test]
fn what_is_typed_to_sign_in_again_over_the_words_in_zen_keeps_every_letter() {
    // The words are under the sign-in screen with the rest of Zen, and took
    // the j, the k and the L of a password or a cookie.
    let mut app = reading(205);
    app.update(Action::SessionExpired);
    app.update(Action::PasteCookies(None));
    for letter in ['a', 'j', 'k', 'L'] {
        press(&mut app, KeyCode::Char(letter));
    }
    let sent = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(&sent, Some(Action::Answer(typed)) if typed == "ajkL"),
        "{sent:?}"
    );
}

#[test]
fn a_title_cut_at_the_edge_of_its_half_stays_clear_of_the_words_beside_it() {
    let mut app = reading(205);
    let track = app.now_playing.track.as_mut().unwrap();
    track.title = "A title that goes on and on ".repeat(4);
    let buf = frame_of(&mut app, 80);
    let text = geometry::text(&buf);
    let title = geometry::find(&buf, "A title that goes on").expect("the title");
    let words = geometry::find(&buf, "Line 20 sung")
        .expect("the words")
        .start;
    let between = words.saturating_sub(4)..words;
    assert!(title.start < words, "{text}");
    assert_ne!(buf[(words - 5, title.row)].symbol(), " ", "{text}");
    for x in between {
        assert_eq!(buf[(x, title.row)].symbol(), " ", "column {x}:\n{text}");
    }
}
