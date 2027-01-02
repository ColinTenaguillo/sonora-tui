//! The key bindings, on `?`.
//!
//! The bar at the bottom of the screen only has room for the handful of keys
//! that matter in the current view, and it had been quietly wrong about which
//! pane j and k drove. This is the full list, in one place, so the bar can
//! stay short without the rest being undiscoverable.

use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use super::keymap::Keymap;
use super::layout::{centred, wrapped};
use super::theme::Palette;

/// One binding, or a heading when `keys` is empty. The keys `what` names
/// are marked, as `{x}`, for the keymap to fill in.
struct Binding {
    keys: &'static str,
    what: &'static str,
}

/// The keys of the sidebar's entries.
const NUMBERS: &str = "1 - 9";

const BINDINGS: &[Binding] = &[
    Binding {
        keys: "",
        what: "Moving around",
    },
    Binding {
        keys: "j k",
        what: "down / up in the list or grid",
    },
    Binding {
        keys: "^d ^u",
        what: "half a screen down / up",
    },
    Binding {
        keys: "h l",
        what: "left / right along a row",
    },
    Binding {
        keys: "J K",
        what: "move through the sidebar",
    },
    Binding {
        keys: "B",
        what: "hide the sidebar, the pane taking its width; again to bring it back",
    },
    Binding {
        keys: NUMBERS,
        what: "straight to the sidebar entry of that number, from Music, the first, to Settings, the last",
    },
    Binding {
        keys: "enter",
        what: "open a playlist, folder or album, or play a track",
    },
    Binding {
        keys: "esc [",
        what: "back one view, or out of the filter or the bio; {esc} lets picked tracks go first",
    },
    Binding {
        keys: "]",
        what: "forward again, through views and sections",
    },
    Binding { keys: "", what: "" },
    Binding {
        keys: "",
        what: "Finding things",
    },
    Binding {
        keys: "/",
        what: "filter the current view",
    },
    Binding {
        keys: "O",
        what: "sort a track list, Albums, Profiles or Playlists by the next column: title, artist, genre, year, date added or liked newest first, who added it, plays, track count, at random",
    },
    Binding {
        keys: "I",
        what: "reverse the sort: Z to A, oldest added first, most played first, another random order",
    },
    Binding {
        keys: "*",
        what: "keep a playlist's, an album's or an artist's tracks, or a whole library's tracks, albums or artists, to your favourites, or Playlists to the smart ones; again for all of them",
    },
    Binding {
        keys: "s",
        what: "search the catalogue",
    },
    Binding {
        keys: "o",
        what: "see all of a row, or of an artist's section; the history from Recently played",
    },
    Binding {
        keys: "b",
        what: "open an artist's biography",
    },
    Binding {
        keys: "a",
        what: "open the selected track's or album's artist, or pick one of several",
    },
    Binding {
        keys: "c",
        what: "open the selected track's album, or the album selected",
    },
    Binding {
        keys: "w",
        what: "open the selected track's own page: its album's songs, its credits, its small print",
    },
    Binding {
        keys: "R",
        what: "radio from the selected track, album, playlist or artist",
    },
    Binding {
        keys: "t tab",
        what: "next tab, in search",
    },
    Binding {
        keys: "v",
        what: "playlists and albums as covers or as a list; in a track list, pick the row or let it go",
    },
    Binding {
        keys: "^a",
        what: "pick every row of a track list, to queue, remove, move or add to a playlist all at once",
    },
    Binding {
        keys: "u",
        what: "refresh the sidebar entry on screen; right after a removal from the queue or a playlist: undo it",
    },
    Binding { keys: "", what: "" },
    Binding {
        keys: "",
        what: "Your playlists",
    },
    Binding {
        keys: "P",
        what: "add the selected track, those picked, the album or the playlist to one, or to a new one",
    },
    Binding {
        keys: "x",
        what:
            "remove the track, or tracks picked, from the queue or an editable playlist; in Settings, the last folder, or Last.fm on its account row",
    },
    Binding {
        keys: "< >",
        what: "reorder the queue, or an editable playlist in its own order: move the track, or those picked, up / down",
    },
    Binding {
        keys: "N",
        what: "create a new playlist, or with Tab a folder, in the folder open; on Radio, a new station",
    },
    Binding {
        keys: "m",
        what: "rename the playlist or folder open or selected; on Radio, change the station",
    },
    Binding {
        keys: "D",
        what: "delete the playlist or folder, after a y (a folder's playlists stay); on Radio, remove the station",
    },
    Binding {
        keys: "f",
        what: "move the playlist or folder to a folder, or to a new one",
    },
    Binding {
        keys: "V",
        what: "make the playlist private, or public again",
    },
    Binding {
        keys: "M",
        what: "import an M3U file or a folder of music as a new playlist",
    },
    Binding {
        keys: "X",
        what: "export the playlist to an M3U8 file",
    },
    Binding {
        keys: "C",
        what: "give the playlist a cover from a picture, or none",
    },
    Binding {
        keys: "G",
        what: "new smart playlist, which the server fills from rules",
    },
    Binding {
        keys: "g",
        what: "edit the rules of the smart playlist open or selected, or give rules to one of yours",
    },
    Binding { keys: "", what: "" },
    Binding {
        keys: "",
        what: "Playing",
    },
    Binding {
        keys: "space",
        what: "pause or resume playing",
    },
    Binding {
        keys: "A",
        what: "favourite the track, or take it out again",
    },
    Binding {
        keys: "F",
        what: "favourite the artist, album, mix or someone else's playlist, or take it out; on an account's page, follow that account or stop",
    },
    Binding {
        keys: "!",
        what: "on Spotify and Apple Music: pin the artist, album or playlist to the top of its list, or unpin it",
    },
    Binding {
        keys: "@",
        what: "open the page of an account: who owns the playlist, someone in a list of followers, who wrote the comment picked, liked the song or is its fan; else your own",
    },
    Binding {
        keys: "y",
        what: "copy a link to share the selected track, album, playlist or artist",
    },
    Binding {
        keys: "Y",
        what: "copy a link that opens on any service, to share the track, album or artist",
    },
    Binding {
        keys: "d",
        what: "delete the track's file from the disk, after a y",
    },
    Binding {
        keys: "T",
        what: "edit the tags of the track's file",
    },
    Binding {
        keys: "n p",
        what: "skip to the next or previous track in the queue",
    },
    Binding {
        keys: ". ,",
        what: "seek ten seconds forward or back in the track",
    },
    Binding {
        keys: "+ -",
        what: "turn the volume up or down",
    },
    Binding {
        keys: "0",
        what: "mute, and again to hear it as loud as before",
    },
    Binding {
        keys: "Q",
        what: "the queue: what is playing next",
    },
    Binding {
        keys: "H",
        what: "the history: what has been played, enter to queue a song next",
    },
    Binding {
        keys: "i",
        what: "in the queue: autoplay on or off",
    },
    Binding {
        keys: "O",
        what: "in the queue: put the album or playlist back in its own order, without what was queued by hand or found since",
    },
    Binding {
        keys: "e",
        what: "play next: add the selected track, those picked, the album or the playlist to the queue",
    },
    Binding {
        keys: "E",
        what: "play last: add the selected track, those picked, the album or the playlist to the end of the queue, ahead of what autoplay found",
    },
    Binding {
        keys: "z",
        what: "shuffle the queue, then mix recommended songs into a playlist or the saved songs, then off; in a folder, play every playlist in it shuffled",
    },
    Binding {
        keys: "r",
        what: "repeat: off, all, one",
    },
    Binding {
        keys: "S",
        what: "sleep timer: 15, 30, 45, 60 minutes, end of track, off",
    },
    Binding {
        keys: "L",
        what: "the lyrics, synced where they are; {j} {k} to scroll, {L} again to close",
    },
    Binding {
        keys: "W",
        what: "YouTube Music, SoundCloud: the song's comments; replies on {l} {h}, a long one in full on {m}, its moment on {enter}, who wrote it on {@}",
    },
    Binding {
        keys: "Z",
        what: "zen: the playing track's cover alone; {Z} again to leave",
    },
    Binding {
        keys: "U",
        what: "Sonora Sessions: listen together; start one, join one by its code, see who is in it, leave it",
    },
    Binding { keys: "", what: "" },
    Binding {
        keys: "?",
        what: "help: this list of keys",
    },
    Binding {
        keys: "q",
        what: "quit",
    },
];

/// What `/` typed into the help, and whether it still has the keyboard.
#[derive(Debug, Default, Clone)]
pub struct Search {
    pub query: String,
    pub typing: bool,
}

/// What a binding's keys are in `keymap`. The sidebar's numbers are listed
/// one by one once an action has taken one of them.
fn column(keys: &str, keymap: &Keymap) -> String {
    if keys != NUMBERS {
        return keymap.named(keys);
    }
    let each: String = (1..=9).map(|n: u8| keymap.named(&n.to_string())).collect();
    match each.contains('–') {
        true => each,
        false => keys.to_owned(),
    }
}

/// The lines a search keeps, each its keys and what they do, as `keymap`
/// has them: each binding it finds, under its heading, and a blank between
/// groups. Everything when there is nothing typed.
fn visible(query: &str, keymap: &Keymap) -> Vec<(String, String)> {
    let all = BINDINGS
        .iter()
        .map(|b| (column(b.keys, keymap), keymap.fill(b.what)));
    if query.trim().is_empty() {
        return all.collect();
    }
    // Spelt as the lines spell it, however the reader does.
    let query = super::fuzzy::fold(query).replace("favor", "favour");
    let mut out: Vec<(String, String)> = Vec::new();
    let mut heading = None;
    for (keys, what) in all {
        if keys.is_empty() {
            heading = (!what.is_empty()).then_some((keys, what));
            continue;
        }
        // Every word found as written, accents and case aside: the
        // filter's looser subsequence match ("favo" in "forward ... views
        // ... sections") lets most of a list this short through.
        if super::fuzzy::rank(&query, &[&keys, &what]) != Some(0) {
            continue;
        }
        if let Some(h) = heading.take() {
            if !out.is_empty() {
                out.push(Default::default());
            }
            out.push(h);
        }
        out.push((keys, what));
    }
    out
}

/// What the bottom of the frame says: the search, when there is one, and
/// the keys. In the frame rather than at the end of the list, where a list
/// that overhangs would have scrolled it out of sight.
fn footer(search: &Search, overhang: u16) -> (String, &'static str) {
    let hint = match (search.typing, overhang) {
        (true, _) => " enter to keep, esc to clear ",
        (false, 0) => " {/} to search, any key to close ",
        (false, _) => " {j} {k} to scroll, {/} to search, any key to close ",
    };
    let caret = if search.typing { "█" } else { "" };
    let query = match search.typing || !search.query.is_empty() {
        true => format!(" /{}{caret} ", search.query),
        false => String::new(),
    };
    (query, hint)
}

/// Width of the key column, so the descriptions line up.
const KEY_WIDTH: usize = 7;

/// `shown` drawn `width` columns wide, the words after a column of keys
/// `column` wide: what does not fit beside its keys goes on under itself,
/// as a narrow terminal would cut what tells two keys apart.
fn laid_out(
    shown: Vec<(String, String)>,
    palette: &Palette,
    column: usize,
    width: u16,
) -> Vec<Line<'static>> {
    let room = width.saturating_sub(column as u16 + 2);
    let mut lines = Vec::new();
    for (mut keys, what) in shown {
        if keys.is_empty() {
            // A heading, or a blank spacer.
            lines.push(Line::styled(what, palette.section_heading()));
            continue;
        }
        let word = |word: &str| vec![Span::styled(word.to_owned(), palette.title())];
        for row in wrapped(what.split(' ').map(word).collect(), 1, room) {
            let keys = format!("{:>column$}  ", std::mem::take(&mut keys));
            let mut spans = vec![Span::styled(keys, palette.accent_text())];
            spans.extend(row.spans);
            lines.push(Line::from(spans));
        }
    }
    lines
}

/// Draws the list scrolled `scroll` lines down, or as far as it goes, and
/// says how far that was: the key handler only counts.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    keymap: &Keymap,
    scroll: u16,
    search: &Search,
) -> u16 {
    // As wide as the longest line wants, plus the border and a column of
    // air each side. Measured on the whole list, so the box does not narrow
    // as you type.
    let all = visible("", keymap);
    let wide = all.iter().map(|(keys, _)| keys.chars().count());
    let column = wide.fold(KEY_WIDTH, usize::max);
    let lay_out = |shown, width| laid_out(shown, palette, column, width);
    let whole = lay_out(all.clone(), u16::MAX);
    let longest = whole.iter().map(Line::width).max().unwrap_or(0) as u16;
    let width = (longest + 4).min(area.width);
    let inner = width.saturating_sub(4);
    // Two for the border; the closing hint sits in it. The whole list's
    // height whatever a search found: a box that shrank as you typed left
    // the rest of itself on the covers behind, which the image protocols
    // never draw over again.
    let height = lay_out(all, inner).len() as u16 + 2;
    let modal = centred(area, width, height);
    if modal.width == 0 || modal.height == 0 {
        return 0;
    }

    let mut lines = lay_out(visible(&search.query, keymap), inner);
    if lines.is_empty() {
        lines.push(Line::styled("no key matches", palette.subtitle()));
    }
    let overhang = (lines.len() as u16 + 2).saturating_sub(modal.height);
    let scroll = scroll.min(overhang);

    let (query, hint) = footer(search, overhang);

    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .scroll((scroll, 0))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(palette.rule())
                    .padding(ratatui::widgets::Padding::horizontal(1))
                    .title(" Keys ")
                    .title_style(palette.page_heading())
                    .title_bottom(Line::styled(query, palette.title()).left_aligned())
                    .title_bottom(
                        Line::styled(keymap.fill(hint), palette.subtitle()).right_aligned(),
                    ),
            ),
        modal,
    );
    scroll
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_binding_has_a_description() {
        for b in BINDINGS {
            if !b.keys.is_empty() {
                assert!(!b.what.is_empty(), "{:?} has no description", b.keys);
            }
        }
    }

    #[test]
    fn a_short_terminal_scrolls_to_the_end_of_the_list() {
        // At twenty rows the list overhangs: unscrolled, the top is drawn
        // and "quit" is not; scrolled by the overhang, the reverse.
        let draw = |scroll| {
            let buf = crate::shell::geometry::draw(120, 20, |f, a, p| {
                render(f, a, p, &Keymap::default(), scroll, &Search::default());
            });
            crate::shell::geometry::text(&buf)
        };
        let top = draw(0);
        assert!(
            top.contains("Moving around") && !top.contains("quit"),
            "{top}"
        );
        assert!(top.contains("j k to scroll"), "{top}");
        let bottom = draw(u16::MAX);
        assert!(
            bottom.contains("quit") && !bottom.contains("Moving around"),
            "{bottom}"
        );
        // As tall as the whole list and its border.
        let tall = BINDINGS.len() as u16 + 2;
        crate::shell::geometry::draw(200, tall, |f, a, p| {
            let keymap = Keymap::default();
            let scrolled = render(f, a, p, &keymap, u16::MAX, &Search::default());
            assert_eq!(scrolled, 0, "a tall terminal has nothing to scroll");
        });
    }

    #[test]
    fn a_search_keeps_the_box_where_the_whole_list_drew_it() {
        // Shrunk to what it found, the box left the rest of the larger one
        // on the covers behind, which the image protocols never redraw.
        let frame_rows = |query: &str| {
            let search = Search {
                query: query.into(),
                typing: true,
            };
            let buf = crate::shell::geometry::draw(140, 60, |f, a, p| {
                render(f, a, p, &Keymap::default(), 0, &search);
            });
            let text = crate::shell::geometry::text(&buf);
            let rows: Vec<usize> = text
                .lines()
                .enumerate()
                .filter(|(_, l)| l.contains('╭') || l.contains('╰'))
                .map(|(i, _)| i)
                .collect();
            rows
        };
        assert_eq!(frame_rows("next"), frame_rows(""));
    }

    /// The key list as drawn once `query` is searched for.
    fn found(query: &str) -> String {
        let search = Search {
            query: query.into(),
            typing: false,
        };
        let buf = crate::shell::geometry::draw(140, 60, |f, a, p| {
            render(f, a, p, &Keymap::default(), 0, &search);
        });
        crate::shell::geometry::text(&buf)
    }

    #[test]
    fn a_search_for_sorting_finds_both_sort_keys() {
        // A search shows a key without the line above it and matches words
        // as written, so each line names what it does in the words someone
        // looking for it would type.
        for query in ["sort", "sort added", "date", "newest"] {
            let text = found(query);
            assert!(text.contains("by the next column"), "{query}: {text}");
        }
        for query in ["sort", "reverse", "oldest"] {
            let text = found(query);
            assert!(text.contains("reverse the sort"), "{query}: {text}");
        }
    }

    #[test]
    fn a_search_for_removing_a_track_from_a_playlist_finds_x() {
        for query in ["remove tracks", "remove track playlist", "remove queue"] {
            let text = found(query);
            assert!(text.contains("x  remove the track"), "{query}: {text}");
            // And read through rather than searched, it is where the other
            // keys that change a playlist are.
            assert!(text.contains("Your playlists"), "{query}: {text}");
        }
    }

    #[test]
    fn a_key_is_found_by_the_words_for_what_it_does() {
        for (query, key) in [
            ("settings", "1 - 9"),
            ("hide sidebar", "B"),
            ("track album", "c"),
            ("refresh", "u"),
            ("queue", "Q"),
            ("history", "H"),
            ("history queue", "H"),
            ("add to queue", "e"),
            ("add to queue", "E"),
            ("end of queue", "E"),
            ("play next", "e"),
            ("play last", "E"),
            ("reorder playlist", "< >"),
            ("create playlist", "N"),
            ("delete playlist", "D"),
            ("delete folder", "D"),
            ("private playlist", "V"),
            ("import", "M"),
            ("export playlist", "X"),
            ("edit rules", "g"),
            ("smart playlist", "g"),
            ("play pause", "space"),
            ("favor", "A"),
            ("favorite track", "A"),
            ("Favorite album", "F"),
            ("pin playlist", "!"),
            ("account page", "@"),
            ("follow account", "F"),
            ("share", "y"),
            ("share", "Y"),
            ("skip", "n p"),
            ("next track", "n p"),
            ("seek", ". ,"),
            ("next tab", "t tab"),
            ("help", "?"),
        ] {
            let text = found(query);
            let row = format!("{key:>KEY_WIDTH$}  ");
            assert!(text.contains(&row), "{query} does not find {key}: {text}");
        }
    }

    #[test]
    fn every_line_is_drawn_whole_beside_its_key_however_narrow_the_terminal() {
        // `space` in a key's place is wider than the column was made for.
        let binds = [("queue_previous", "space"), ("play_pause", "p")];
        let binds = binds.map(|(action, key)| (action.to_string(), key.to_string()));
        for keymap in [Keymap::default(), Keymap::from_config(&binds.into()).0] {
            for width in [60, 80, 120, 200] {
                let buf = crate::shell::geometry::draw(width, 200, |f, a, p| {
                    render(f, a, p, &keymap, 0, &Search::default());
                });
                let text = crate::shell::geometry::text(&buf);
                let mut read: Vec<(&str, String, usize)> = Vec::new();
                for row in text.lines().filter_map(|row| row.split('│').nth(1)) {
                    let at = row.chars().take_while(|c| *c == ' ').count();
                    match (row.trim().split_once("  "), read.last_mut()) {
                        (Some((keys, what)), _) => {
                            read.push((keys, what.into(), at + keys.chars().count() + 2));
                        }
                        // No key, and no heading's place: the rest of the
                        // row above, under where its words start.
                        (None, Some((_, what, start))) if at > 1 && !row.trim().is_empty() => {
                            assert_eq!(at, *start, "{row:?} on {width} columns:\n{text}");
                            *what += &format!(" {}", row.trim());
                        }
                        _ => {}
                    }
                }
                for (keys, what) in visible("", &keymap).iter().filter(|(k, _)| !k.is_empty()) {
                    // A key has a row for each view it means something in.
                    let mut drawn = read.iter().filter(|(k, ..)| k == keys);
                    let whole = drawn.any(|(_, drawn, _)| drawn == what);
                    assert!(whole, "{keys}, {what:?} on {width} columns:\n{text}");
                }
            }
        }
    }

    #[test]
    fn no_key_overflows_its_column() {
        // The descriptions line up only if every key string fits.
        for b in BINDINGS {
            assert!(
                b.keys.chars().count() <= KEY_WIDTH,
                "{:?} is wider than the key column",
                b.keys
            );
        }
    }

    #[test]
    fn rendering_into_a_pane_smaller_than_the_modal_does_not_panic() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let palette = Palette::detect();
        for (w, h) in [(1, 1), (10, 4), (56, 24), (200, 60)] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    &Keymap::default(),
                    3,
                    &Search::default(),
                );
            })
            .unwrap();
        }
    }

    #[test]
    fn every_key_the_app_binds_is_listed() {
        // The guard below checks that what is documented exists. This is
        // the other direction: a key nobody can discover is a key nobody
        // uses, and four have been added since the list was written.
        let source = include_str!("mod.rs");
        // `^d` lists the `d` that ctrl is held with.
        let listed: std::collections::HashSet<&str> = BINDINGS
            .iter()
            .flat_map(|b| b.keys.split_whitespace())
            .map(|k| k.strip_prefix('^').unwrap_or(k))
            .collect();

        // Every key quoted in a `KeyCode::Char(…)` of the key handler, not
        // the first of its line alone: one pattern binds several, as
        // `Char('.') | Char(',')` and `Char(c @ '1'..='9')` do.
        let bound: std::collections::HashSet<&str> = source
            .split("KeyCode::Char(")
            .skip(1)
            .filter_map(|rest| rest.split(')').next())
            .flat_map(|keys| keys.split('\'').skip(1).step_by(2))
            .collect();
        assert!(bound.contains(",") && bound.contains("9"), "{bound:?}");

        // The space is listed as "space".
        let unlisted = bound.difference(&listed).filter(|key| **key != " ");
        let mut missing: Vec<_> = unlisted.collect();
        missing.sort_unstable();
        assert!(
            missing.is_empty(),
            "these keys are bound but not in the help: {missing:?}"
        );
    }

    #[test]
    fn every_listed_key_has_an_action_to_rebind_it_by_and_the_readme_names_it() {
        // A key with no name could not be moved, and one bound over it went
        // without the word the others get.
        let actions = crate::shell::keymap::ACTIONS;
        let readme = include_str!("../../README.md");
        for (name, _) in actions {
            assert!(readme.contains(&format!("`{name}`")), "{name}");
        }
        // The sidebar's numbers are its entries', and ctrl is not rebound.
        let groups = BINDINGS.iter().filter(|b| b.keys != NUMBERS);
        for key in groups.flat_map(|b| b.keys.split_whitespace()) {
            let mut chars = key.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                let named = actions.iter().any(|(_, default)| *default == c);
                assert!(named, "{c} has no action");
            }
        }
    }

    #[test]
    fn the_listed_keys_are_the_ones_the_app_binds() {
        // A help screen that drifts from the bindings is worse than none:
        // this is the list people will trust. Every key here must appear in
        // `on_key`, and the ones that move around must be listed here.
        let source = include_str!("mod.rs");
        for keys in BINDINGS.iter().filter(|b| !b.keys.is_empty()) {
            for key in keys.keys.split_whitespace() {
                let bound = match key {
                    "tab" => source.contains("KeyCode::Tab"),
                    "enter" => source.contains("KeyCode::Enter"),
                    "esc" => source.contains("KeyCode::Esc"),
                    "space" => source.contains("KeyCode::Char(' ')"),
                    // A run of keys bound as one pattern: the nav numbers
                    // are `'1'..='7'`, not seven separate arms.
                    "-" => true,
                    // With ctrl held: the arm is on the letter, under a
                    // check of the modifier.
                    k if k.starts_with('^') => {
                        source.contains(&format!("KeyCode::Char('{}')", &k[1..]))
                            && source.contains("KeyModifiers::CONTROL")
                    }
                    k => {
                        source.contains(&format!("KeyCode::Char('{k}')"))
                            || source.contains(&format!("'{k}'..="))
                            || source.contains(&format!("..='{k}'"))
                    }
                };
                assert!(bound, "{key:?} is documented but not bound in on_key");
            }
        }
    }
}
