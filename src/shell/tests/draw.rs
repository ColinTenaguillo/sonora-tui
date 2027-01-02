use super::*;

#[test]
fn a_rule_separates_the_sidebar_from_the_main_pane() {
    // The two panes abutted, so a card's left edge sat directly against
    // the nav's text.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two"]);
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let buf = terminal.backend().buffer().clone();

    let regions = layout::split(ratatui::layout::Rect::new(0, 0, 100, 30));
    let x = regions.divider.x;
    let painted = (regions.divider.y..regions.divider.bottom())
        .filter(|y| buf[(x, *y)].symbol() != " ")
        .count();
    assert_eq!(
        painted,
        regions.divider.height as usize,
        "the rule runs the height of the panes\n{}",
        geometry::text(&buf)
    );
}

#[test]
fn the_scrollbar_reaches_the_bottom_of_the_pane() {
    // The pane ends where the now-playing bar begins; the bar has to
    // run all the way to that edge rather than stopping short of it.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = (0..40)
        .map(|i| {
            let mut t = crate::domain::Track::sample(
                &format!("Track {i}"),
                "An Artist",
                std::time::Duration::from_secs(200),
            );
            t.id = crate::domain::TrackId::from(i as u64);
            t
        })
        .collect();

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let buf = terminal.backend().buffer().clone();

    let regions = layout::split(ratatui::layout::Rect::new(0, 0, 100, 30));
    let x = regions.main.x + regions.main.width - scrollbar::WIDTH;
    let last = regions.main.y + regions.main.height - 1;
    assert_ne!(
        buf[(x, last)].symbol(),
        " ",
        "the bar reaches the last row of the pane\n{}",
        geometry::text(&buf)
    );
}

#[test]
fn a_cover_no_edge_of_the_pane_cuts_is_drawn_whole_whatever_the_cell() {
    // A box part of a column short of a square, or wider than one, was taken
    // for a cover cut by the pane's edge. The player's lost its right side in
    // a window under 84 columns, an opened playlist's its right side or its
    // bottom, and those in the list `P` opens their bottom.
    use ratatui::style::Color;
    // Red, but for a blue strip down its right side and along its bottom.
    let strips = |x: u32, y: u32| match x.max(y) < 608 {
        true => image::Rgb([255, 0, 0]),
        false => image::Rgb([0, 0, 255]),
    };
    let picture = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(640, 640, strips));
    let covers: [(&str, super::session::Open); 3] = [
        ("the player's", |app| {
            app.tracks[0].cover = Some("u".into());
            app.now_playing.track = Some(app.tracks.remove(0));
        }),
        ("an opened playlist's", |app| {
            with_open_playlist(app, "mine");
            app.open.as_mut().expect("the playlist").cover = Some("u".into());
        }),
        ("the list P opens", |app| {
            app.playlists = vec![owned_playlist("mine", "Mine", true)];
            app.playlists[0].cover = Some("u".into());
            press(app, KeyCode::Char('P'));
        }),
    ];
    let mut lost = Vec::new();
    for (width, height) in [(9, 19), (10, 22), (8, 20), (19, 30)] {
        carousel::set_cell_size(width, height);
        // The one way to say how large a cell is without a terminal to ask.
        #[allow(deprecated)]
        let mut picker = ratatui_image::picker::Picker::from_fontsize((width, height).into());
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Halfblocks);
        for (cover, open) in covers {
            let mut app = signed_in(sidebar::Section::Tracks);
            app.tracks = some_tracks(&["One"]);
            let art = artwork::Artwork::holding(picker.clone(), "u", picture.clone());
            app.artwork = Some(art);
            open(&mut app);
            let buf = geometry::draw(80, 24, |f, _, _| draw(f, &mut app));

            let red = |at: &_| matches!(buf[*at].fg, Color::Rgb(200.., 0, 0));
            let first = buf.area.positions().find(red).expect(cover);
            let blue = |c: &Color| matches!(c, Color::Rgb(_, 0, 16..));
            let strip = |at| [buf[at].fg, buf[at].bg].iter().any(blue);
            let right = (first.x..80).any(|x| strip((x, first.y)));
            let bottom = (first.y..24).any(|y| strip((first.x, y)));
            if !(right && bottom) {
                lost.push(format!(
                    "{cover}, {width}x{height}: right {right}, bottom {bottom}"
                ));
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

#[test]
fn the_event_loop_clears_before_the_frame_that_needs_it() {
    // The flag is only worth setting if the loop acts on it. The loop
    // itself needs a terminal and a signed-in session to run, so this
    // reads the source: what must hold is that `take_repaint` is asked
    // before the draw and that a clear follows from it.
    let source = include_str!("../run.rs");
    let loop_body = source
        .split("while !app.should_quit {")
        .nth(1)
        .expect("the event loop");
    let take = loop_body
        .find("repaint(terminal, app.take_repaint())")
        .expect("the flag is read and acted on");
    let draw = loop_body
        .find("screen::draw(terminal,")
        .expect("drawn through what sends an emoji's neighbours");
    assert!(take < draw, "before the frame it is for");
}

#[test]
fn a_status_message_sits_in_the_corner() {
    // A transient notice shares the top line with the first row's
    // heading. It used to take the whole line, which hid the heading
    // for as long as the message stood. It sits in the corner instead.
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "The Hits".into(),
        cards: vec![carousel::Card::new("A Card", "An Artist")],
        state: carousel::CarouselState::default(),
        stations: false,
    }];
    app.status = Some("Network error".into());

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    let top = geometry::row(&buf, 0);

    assert!(
        top.contains("Network error"),
        "the message is shown: {top:?}"
    );
    assert!(
        top.contains("The Hits"),
        "and the heading is still readable beside it: {top:?}"
    );

    let notice = geometry::find(&buf, "Network error").expect("the notice");
    let heading = geometry::find(&buf, "The Hits").expect("the heading");
    assert!(
        notice.start > heading.end,
        "the notice sits to the right of the heading: {top:?}"
    );
}

#[test]
fn a_status_message_naming_a_japanese_title_is_drawn_whole() {
    // Its letters are two columns wide each: a box as wide as they are many
    // lost as many columns off the end of what is said.
    let mut app = signed_in(sidebar::Section::Music);
    app.say("夜に駆ける deleted from the disk");
    let screen = drawn(&mut app);
    let top = screen.lines().next().unwrap_or_default();
    assert!(top.contains("deleted from the disk "), "{screen}");
}

#[test]
fn a_waiting_message_shows_its_whole_spinner() {
    // The dots are three columns wider than the ellipsis they stand for.
    let mut app = signed_in(sidebar::Section::Music);
    app.say("queueing Road…");
    let screen = drawn(&mut app);
    let top = screen.lines().next().unwrap_or_default();
    assert!(top.contains("queueing Road ●·· "), "{screen}");
}

#[test]
fn a_message_of_several_lines_is_as_wide_as_the_longest() {
    // What a server answered may break its lines: as wide as all of them
    // end to end, the box took the heading beside it off.
    let mut app = home_with_a_carousel_row();
    let heading = app.home.rows[0].heading.clone();
    app.say(["could not read the answer"; 3].join("\n"));
    let screen = drawn(&mut app);
    let top = screen.lines().next().unwrap_or_default();
    assert!(top.contains(&heading), "{screen}");
    assert_eq!(screen.matches("could not read the answer ").count(), 3);
}

#[test]
fn a_theme_is_what_the_screen_is_actually_painted_in() {
    // The palette could be read from the config correctly and still
    // never reach the buffer -- a renderer holding its own colours
    // would look right in every unit test of the parser.
    use crate::shell::theme;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.palette = theme::named("catppuccin").expect("the theme");
    app.update(Action::TracksLoaded {
        tracks: some_tracks(&["A Track", "Another"]),
        favourites: Some(Vec::new()),
        asked: 0,
    });

    let buf = geometry::draw(100, 20, |f, _a, _p| draw(f, &mut app));
    let mut drawn = std::collections::HashSet::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            drawn.insert(buf[(x, y)].fg);
        }
    }

    assert!(
        drawn.contains(&app.palette.text),
        "the theme's own text colour is on the screen: {drawn:?}"
    );
    // And nothing of the default palette is left behind it.
    assert!(
        !drawn.contains(&theme::Palette::detect().dim),
        "no colour from the palette it replaced: {drawn:?}"
    );
}

#[test]
fn a_notice_comes_down_on_its_own() {
    // It never did: nothing cleared the status but a fresh login, so a
    // message about one failed track stood in the corner for the rest of
    // the session.
    let mut app = signed_in(sidebar::Section::Music);
    app.say("could not play that");
    assert_eq!(app.status.as_deref(), Some("could not play that"));

    // A tick straight away leaves it up: it has to be readable.
    app.update(Action::Tick);
    assert!(app.status.is_some(), "still up a moment later");

    // Old enough, and the next tick takes it down.
    app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
    app.update(Action::Tick);
    assert!(app.status.is_none(), "gone once it has been read");
    assert!(app.status_since.is_none(), "and its clock with it");
}

#[test]
fn a_message_that_waits_stays_up_until_its_answer_or_for_a_minute() {
    // Gone after six seconds, an album still being added to a playlist
    // looked dropped, and asked for again went in twice.
    let up_for = |app: &mut App, seconds| {
        let since = std::time::Instant::now() - std::time::Duration::from_secs(seconds);
        app.status_since = Some(since);
        app.update(Action::Tick);
        drawn(app)
    };
    let edited = |said: &str, count_delta| Action::PlaylistEdited {
        message: said.into(),
        uuid: "mine".into(),
        deleted: false,
        count_delta,
    };
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::Edit(playlistedit::Edit::AddTo {
        uuid: "mine".into(),
        title: "Mine".into(),
        what: playlistedit::Addable::Track(crate::domain::TrackId::from(1)),
    }));
    // The answer to a track taken out, which has no word, is not its own.
    app.update(edited("", -1));
    let screen = up_for(&mut app, 10);
    assert!(screen.contains("adding to Mine"), "{screen}");
    app.update(edited("added to Mine", 1));
    assert!(drawn(&mut app).contains("added to Mine"));
    let screen = up_for(&mut app, 10);
    assert!(!screen.contains("added to Mine"), "{screen}");

    // An answer may never come.
    app.say("adding to Mine…");
    let screen = up_for(&mut app, 60);
    assert!(!screen.contains("adding to Mine"), "{screen}");
}

#[test]
fn a_second_notice_gets_the_whole_time_to_itself() {
    // The clock is the message's, not the app's: a new one arriving
    // late in the last one's life would otherwise vanish immediately.
    let mut app = signed_in(sidebar::Section::Music);
    app.say("the first");
    app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));

    app.say("the second");
    app.update(Action::Tick);
    assert_eq!(
        app.status.as_deref(),
        Some("the second"),
        "the new message starts its own clock"
    );
}

#[test]
fn every_line_of_a_wrapped_message_starts_a_column_in() {
    // The pane has a blank column of its own beside the rule.
    let mut app = signed_in(sidebar::Section::Music);
    // The last line is indented, as those of a server's answer may be.
    app.say(format!("{}\n   unreadable", "unreadable ".repeat(20)));
    let screen = drawn(&mut app);
    let lines = || screen.lines().filter(|line| line.contains("unreadable"));
    assert!(lines().count() > 2, "{screen}");
    let start = "\u{2502}  unreadable";
    assert!(lines().all(|line| line.contains(start)), "{screen}");
}

#[test]
fn a_message_longer_than_the_pane_stops_above_the_bar() {
    // An error may quote the whole page a server answered with.
    let mut app = signed_in(sidebar::Section::Music);
    let bar = |app: &mut App| -> String { drawn(app).lines().skip(24).collect() };
    let was = bar(&mut app);
    app.say("could not read that ".repeat(200));
    assert_eq!(bar(&mut app), was);
}

#[test]
fn a_terminal_attaching_to_the_tmux_session_is_sent_every_cover_again() {
    // Kitty keeps a picture sent once, and the app sends each one once.
    // A terminal attaching to the session later got the cells that place
    // the pictures but never the pictures, and showed blank cards. The
    // cut one too: the last card of a row is drawn from its own picture.
    let mut picker = ratatui_image::picker::Picker::halfblocks();
    picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(640, 640));
    let mut app = signed_in(sidebar::Section::Tracks);
    app.artwork = Some(artwork::Artwork::holding(picker, "u", image));
    let (whole, cut) = (
        ratatui::layout::Rect::new(0, 0, 16, 8),
        ratatui::layout::Rect::new(16, 0, 16, 4),
    );
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(32, 8)).unwrap();
    let mut sent = |app: &mut App| {
        let art = app.artwork.as_mut().unwrap();
        terminal
            .draw(|f| {
                assert!(art.render_shaped(f, whole, "u", artwork::Shape::Square));
                let full = ratatui::layout::Size::new(16, 8);
                assert!(art.render_cut(f, cut, "u", artwork::Shape::Square, full));
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        [whole, cut].map(|a| buf[(a.x, a.y)].symbol().contains("\x1b_G"))
    };
    assert_eq!(sent(&mut app), [true, true], "the first frame sends both");
    assert_eq!(sent(&mut app), [false, false], "and the next sends neither");

    app.update(Action::TerminalAttached);

    assert_eq!(
        app.take_repaint(),
        Repaint::Redraw,
        "the whole screen is written to the new terminal"
    );
    assert_eq!(sent(&mut app), [true, true], "with both pictures in it");
}

#[test]
fn a_cover_that_comes_in_under_a_pane_or_a_box_waits_for_it_to_close() {
    // Kitty is sent a picture once, in the first cell of its cover: a pane
    // took that cell, and the cover stayed blank until the app was started
    // again. iTerm2 paints a picture from there over all the other cells,
    // those the pane had written on too.
    use ratatui::buffer::CellDiffOption::Skip;
    use ratatui::layout::Rect;
    use ratatui_image::picker::ProtocolType::{Iterm2, Kitty};
    let picture = || image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8));
    let mut wrong = Vec::new();
    for (protocol, mark) in [(Kitty, "\x1b_G"), (Iterm2, "1337;File=")] {
        let mut picker = ratatui_image::picker::Picker::halfblocks();
        picker.set_protocol_type(protocol);
        // How many pictures a frame sends, and whether the terminal shows
        // the right part of them in every cell of theirs, and there alone.
        let sent = |app: &mut App| {
            let (mut pictures, mut right) = (0, true);
            geometry::draw(140, 36, |frame, _, _| {
                draw(frame, app);
                let buf = frame.buffer_mut();
                for at in buf.area.positions() {
                    let first = buf[at].symbol().contains(mark);
                    pictures += usize::from(first);
                    let mut others = Rect::new(at.x, at.y, 16, 8).positions().skip(1);
                    right &= match protocol {
                        // A cell that does not say which part it shows is
                        // read as the one after its neighbour's.
                        Kitty if buf[at].symbol() == "\u{10EEEE}" => {
                            buf[(at.x - 1, at.y)].fg == buf[at].fg
                        }
                        // The cells painted over are the cover's own, which
                        // the diff skips.
                        Iterm2 if first => others.all(|at| buf[at].diff_option == Skip),
                        _ => true,
                    };
                }
            });
            (pictures, right)
        };
        for (name, open) in super::session::overlays() {
            let mut app = with_albums(12);
            let mut art = artwork::Artwork::holding(picker.clone(), "0", picture());
            for (i, album) in app.albums.iter_mut().enumerate() {
                art.hold(&i.to_string(), picture());
                album.cover = Some(i.to_string());
            }
            app.artwork = Some(art);

            open(&mut app);
            let (under, right) = sent(&mut app);
            assert!(under < 12, "{name} is over no cover");
            // Twice: a new smart playlist opens on its name, which the first
            // only stops typing.
            press(&mut app, KeyCode::Esc);
            press(&mut app, KeyCode::Esc);
            // What is said of a no to Widevine is over the covers too.
            app.status = None;
            let (after, _) = sent(&mut app);

            // Once each in kitty, which keeps them.
            let all = after + if protocol == Kitty { under } else { 0 };
            if (all, right) != (12, true) {
                wrong.push(format!("{protocol:?}, {name}: {all} of 12, right: {right}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_box_that_gets_smaller_has_the_covers_behind_it_written_again() {
    // The cells of a cover are written once, in its first: those a box gives
    // back would keep its border and its words until it closes.
    for (protocol, wanted) in [
        (ratatui_image::picker::ProtocolType::Iterm2, Repaint::Redraw),
        // Each cell of a cover is written here, as any other.
        (
            ratatui_image::picker::ProtocolType::Halfblocks,
            Repaint::None,
        ),
    ] {
        let mut picker = ratatui_image::picker::Picker::halfblocks();
        picker.set_protocol_type(protocol);
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8));
        let mut app = with_albums(12);
        for album in &mut app.albums {
            album.cover = Some("u".into());
        }
        app.artwork = Some(artwork::Artwork::holding(picker, "u", image));
        app.playlists = (0..20)
            .map(|i| owned_playlist(&format!("p{i}"), &format!("Mine {i}"), true))
            .collect();
        let shown = |app: &mut App| geometry::draw(140, 36, |frame, _, _| draw(frame, app));
        shown(&mut app);
        press(&mut app, KeyCode::Char('P'));
        shown(&mut app);
        shown(&mut app);
        assert_eq!(app.take_repaint(), Repaint::None, "{protocol:?}: as it was");
        // The one that asks for the name of a new playlist.
        press(&mut app, KeyCode::Enter);
        shown(&mut app);
        assert_eq!(app.take_repaint(), wanted, "{protocol:?}: smaller");
        shown(&mut app);
        assert_eq!(app.take_repaint(), Repaint::None, "{protocol:?}: once");
    }
}

#[test]
fn the_list_of_playlists_keeps_its_size_whatever_its_search_leaves_out() {
    // Centred, it would move under what is typed.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.playlists = (0..5)
        .map(|i| owned_playlist(&format!("p{i}"), &format!("Mine {i}"), true))
        .collect();
    app.tracks = some_tracks(&["Get Lucky"]);
    press(&mut app, KeyCode::Char('P'));
    let edges = |app: &mut App| {
        let screen = drawn(app);
        let line = |what: &str| screen.lines().position(|line| line.contains(what));
        let edges = [line("╭ Playlist "), line("Enter pick")];
        assert!(edges.iter().all(Option::is_some), "{screen}");
        edges
    };
    let whole = edges(&mut app);
    for typed in ["/", "Mine 4", "zz"] {
        for c in typed.chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(edges(&mut app), whole, "{typed}");
    }
}

#[test]
fn a_cover_behind_the_lyrics_goes_when_the_window_changes_size() {
    // The window is wiped then, and each picture on it sent again. iTerm2
    // paints it over the pane, whose blank cells are not written after it:
    // they are what a wipe leaves.
    let mut app = with_albums(1);
    app.albums[0].cover = Some("u".into());
    let mut picker = ratatui_image::picker::Picker::halfblocks();
    picker.set_protocol_type(ratatui_image::picker::ProtocolType::Iterm2);
    let picture = image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8));
    app.artwork = Some(artwork::Artwork::holding(picker, "u", picture));
    let shown = |app: &mut App, height| {
        let buf = geometry::draw(140, height, |f, _, _| draw(f, app));
        geometry::text(&buf).contains("1337;File=")
    };
    assert!(shown(&mut app, 36), "with nothing over it");
    press(&mut app, KeyCode::Char('L'));
    assert!(shown(&mut app, 36), "behind the lyrics");
    assert!(!shown(&mut app, 37), "in a taller window");
    press(&mut app, KeyCode::Char('L'));
    assert!(shown(&mut app, 37), "once they are closed");
}

#[test]
fn a_message_over_a_cover_is_drawn_whole_and_the_cover_again_once_it_goes() {
    // A picture is sent in the first cell of its cover alone: it was painted
    // over the message, or never sent when a letter took that cell.
    use ratatui_image::picker::ProtocolType::{Iterm2, Kitty};
    let mut album = with_artist_open();
    let page = album.artist.page.as_mut().expect("a page");
    (page.kind, page.picture) = (crate::library::PageKind::Album, Some("u".into()));
    let mut music = home_with_a_carousel_row();
    music.home.rows[0].cards[0].cover_url = Some("u".into());
    for (mut app, words, row, protocol, pictures) in [
        // On one row, over the right of the album's cover.
        (album, 3, 0, Iterm2, ["1337;File="; 2]),
        // On three, down to the home page's covers. Kitty keeps the picture
        // it was sent, and is told where it goes from then on.
        (music, 8, 2, Kitty, ["\x1b_G", "\u{10EEEE}"]),
    ] {
        let mut picker = ratatui_image::picker::Picker::halfblocks();
        picker.set_protocol_type(protocol);
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64));
        app.artwork = Some(artwork::Artwork::holding(picker, "u", image));

        let size = ratatui::layout::Rect::new(0, 0, 80, 30);
        let backend = ratatui::backend::TestBackend::new(size.width, size.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        let first = (layout::split(size).main.x, row);
        let mut drawn = |app: &mut App| {
            terminal.draw(|f| draw(f, app)).unwrap();
            let buf = terminal.backend().buffer();
            (geometry::text(buf), buf[first].symbol().to_owned())
        };
        for picture in pictures {
            app.say(vec!["notification"; words].join(" "));
            let (screen, cell) = drawn(&mut app);
            assert_eq!(screen.matches("notification").count(), words, "{screen}");
            assert!(!cell.contains(picture), "{screen}");

            app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
            app.update(Action::Tick);
            let (screen, cell) = drawn(&mut app);
            assert!(cell.contains(picture), "{screen}");
        }
    }
}

/// Every colour something is drawn in.
fn inks(app: &mut App) -> std::collections::HashSet<ratatui::style::Color> {
    let buf = geometry::draw(120, 40, |f, _a, _p| draw(f, app));
    buf.content.iter().map(|cell| cell.fg).collect()
}

/// Settings, in a theme drawn in truecolor whatever terminal runs the test,
/// with an accent set by hand.
fn with_a_red_accent() -> App {
    let mut app = signed_in(sidebar::Section::Settings);
    app.config.ui.theme = "catppuccin".into();
    (app.config.ui.colors).insert("accent".into(), "#ff0000".into());
    app.update(Action::SettingChanged(settings::Setting::Theme));
    app
}

#[test]
fn the_system_s_accent_colour_is_drawn_while_its_row_is_on_and_follows_each_change() {
    use crate::shell::Repaint;
    use ratatui::style::Color;
    const RED: Color = Color::Rgb(255, 0, 0);
    // The system's blue and orange, as light as the theme's own accents.
    const BLUE: Color = Color::Rgb(112, 181, 255);
    const ORANGE: Color = Color::Rgb(255, 196, 112);
    let mut app = with_a_red_accent();
    go_to_setting(&mut app, settings::Setting::SystemAccent);

    app.update(Action::SystemAccent(Some([0, 122, 255])));
    let drawn = inks(&mut app);
    assert!(drawn.contains(&RED) && !drawn.contains(&BLUE), "{drawn:?}");

    press_through(&mut app, KeyCode::Char('l'));
    assert!(app.config.ui.system_accent);
    let row = setting_drawn(&mut app, "System accent colour");
    assert!(row.contains("On"), "{row}");
    let drawn = inks(&mut app);
    assert!(drawn.contains(&BLUE) && !drawn.contains(&RED), "{drawn:?}");

    app.take_repaint();
    app.update(Action::SystemAccent(Some([255, 149, 0])));
    assert!(inks(&mut app).contains(&ORANGE));
    assert!(app.take_repaint() == Repaint::Wipe);
    app.update(Action::SystemAccent(Some([255, 149, 0])));
    assert!(app.take_repaint() == Repaint::None, "the same colour again");

    app.update(Action::SystemAccent(None));
    assert!(
        inks(&mut app).contains(&RED),
        "the system has none any more"
    );

    app.update(Action::SystemAccent(Some([0, 122, 255])));
    press_through(&mut app, KeyCode::Char('l'));
    assert!(!app.config.ui.system_accent);
    let drawn = inks(&mut app);
    assert!(drawn.contains(&RED) && !drawn.contains(&BLUE), "{drawn:?}");
}

#[test]
fn the_system_s_accent_colour_is_kept_when_the_service_is_switched() {
    // The system tells it once, and again only when it changes.
    let mut app = with_a_red_accent();
    app.config.ui.system_accent = true;
    app.update(Action::SystemAccent(Some([0, 122, 255])));
    app.update(Action::SwitchProvider);
    app.config.ui.theme = "nord".into();
    app.update(Action::SettingChanged(settings::Setting::Theme));
    let blue = ratatui::style::Color::Rgb(112, 181, 255);
    assert_eq!(app.palette.accent, blue);
}
