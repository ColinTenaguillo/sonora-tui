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

use super::layout::centred;
use super::theme::Palette;

/// One binding, or a heading when `keys` is empty.
struct Binding {
    keys: &'static str,
    what: &'static str,
}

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
        keys: "1 - 9",
        what: "straight to the nav entry of that number, 1 is Music",
    },
    Binding {
        keys: "enter",
        what: "open a playlist, folder or album, or play a track",
    },
    Binding {
        keys: "esc [",
        what: "back one view, or out of the filter or the bio; esc lets picked tracks go first",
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
        what: "sort a track list by the next column: title, artist, album, date added newest first, plays, time",
    },
    Binding {
        keys: "I",
        what: "reverse the sort of a track list: Z to A, oldest added first, most played first",
    },
    Binding {
        keys: "*",
        what: "keep a playlist's or an album's tracks, or a whole library's, to your favourites; again for all of them",
    },
    Binding {
        keys: "s",
        what: "search the catalogue",
    },
    Binding {
        keys: "o",
        what: "see all of a row, or of an artist's section",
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
        what: "open its album",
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
        keys: "t",
        what: "next tab, in search",
    },
    Binding {
        keys: "v",
        what: "playlists and albums as covers or as a list; in a track list, pick the row or let it go",
    },
    Binding {
        keys: "^a",
        what: "pick every row of a track list, for e E P x and < > to act on them all",
    },
    Binding {
        keys: "u",
        what: "on the home page, Explore or Editors' picks: read it again; in the queue or a playlist: undo x",
    },
    Binding {
        keys: "Q",
        what: "what is playing next",
    },
    Binding {
        keys: "H",
        what: "what has been played",
    },
    Binding {
        keys: "i",
        what: "in the queue: autoplay on or off",
    },
    Binding {
        keys: "e",
        what: "queue the selected track, those picked, the album or the playlist next",
    },
    Binding {
        keys: "E",
        what: "queue it after the rest",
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
            "remove the track, or tracks picked, from the queue or an editable playlist; in Settings, the last folder",
    },
    Binding {
        keys: "< >",
        what: "move the track, or those picked, up / down an editable playlist in its own order, or the queue",
    },
    Binding {
        keys: "N",
        what: "new playlist, or with Tab a folder, in the folder open; on Radio, a new station",
    },
    Binding {
        keys: "m",
        what: "rename the playlist or folder open or selected; on Radio, change the station",
    },
    Binding {
        keys: "D",
        what: "delete it after a y (a folder's playlists stay); on Radio, remove the station",
    },
    Binding {
        keys: "f",
        what: "move the playlist or folder to a folder, or to a new one",
    },
    Binding {
        keys: "V",
        what: "make it private, or public again",
    },
    Binding {
        keys: "M",
        what: "a new playlist from an M3U file or a folder of music",
    },
    Binding {
        keys: "X",
        what: "write the playlist to an M3U8 file",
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
        what: "the rules of the one open or selected, or rules for one of yours",
    },
    Binding { keys: "", what: "" },
    Binding {
        keys: "",
        what: "Playing",
    },
    Binding {
        keys: "space",
        what: "pause or resume",
    },
    Binding {
        keys: "A",
        what: "favourite the track, or take it out again",
    },
    Binding {
        keys: "F",
        what: "favourite the artist, album, playlist or mix, or take it out",
    },
    Binding {
        keys: "!",
        what: "on Spotify and Apple Music: pin it to the top of its list, or unpin it",
    },
    Binding {
        keys: "y",
        what: "copy a link to the selected track, album, playlist or artist",
    },
    Binding {
        keys: "Y",
        what: "copy a link to the track, album or artist that opens on any service",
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
        what: "next or previous in the queue",
    },
    Binding {
        keys: ". ,",
        what: "ten seconds forward or back",
    },
    Binding {
        keys: "z",
        what: "shuffle the queue; in a folder, play every playlist in it shuffled",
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
        what: "the lyrics, synced where they are; j k to scroll, esc to close",
    },
    Binding {
        keys: "W",
        what: "YouTube Music, SoundCloud: the comments on the song playing; j k to move, l h for the replies, m to read a long one in full, enter to play from a comment's moment, esc to close",
    },
    Binding {
        keys: "Z",
        what: "zen: the playing track's cover alone; Z or esc to leave",
    },
    Binding {
        keys: "B",
        what: "put the sidebar away, the pane taking its width; again to bring it back",
    },
    Binding {
        keys: "U",
        what: "Sonora Sessions: listen together; start one, join one by its code, see who is in it, leave it",
    },
    Binding { keys: "", what: "" },
    Binding {
        keys: "?",
        what: "this list",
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

/// The lines a search keeps: each binding it finds, under its heading, and
/// a blank between groups. Everything when there is nothing typed.
fn visible(query: &str) -> Vec<&'static Binding> {
    if query.trim().is_empty() {
        return BINDINGS.iter().collect();
    }
    let mut out: Vec<&Binding> = Vec::new();
    let mut heading = None;
    for b in BINDINGS {
        if b.keys.is_empty() {
            heading = (!b.what.is_empty()).then_some(b);
            continue;
        }
        // Every word found as written, accents and case aside: the
        // filter's looser subsequence match ("favo" in "forward ... views
        // ... sections") lets most of a list this short through.
        if super::fuzzy::rank(query, &[b.keys, b.what]) != Some(0) {
            continue;
        }
        if let Some(h) = heading.take() {
            if !out.is_empty() {
                out.push(&BLANK);
            }
            out.push(h);
        }
        out.push(b);
    }
    out
}

const BLANK: Binding = Binding { keys: "", what: "" };

/// What the bottom of the frame says: the search, when there is one, and
/// the keys. In the frame rather than at the end of the list, where a list
/// that overhangs would have scrolled it out of sight.
fn footer(search: &Search, overhang: u16) -> (String, &'static str) {
    let hint = match (search.typing, overhang) {
        (true, _) => " enter to keep, esc to clear ",
        (false, 0) => " / to search, any key to close ",
        (false, _) => " j k to scroll, / to search, any key to close ",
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

/// How many lines the list overhangs a terminal `height` rows tall: what
/// `j` can scroll it by.
pub fn overflow(height: u16, query: &str) -> u16 {
    (visible(query).len().max(1) as u16 + 2).saturating_sub(height)
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, scroll: u16, search: &Search) {
    let shown = visible(&search.query);
    // Two for the border; the closing hint sits in it. The whole list's
    // height whatever a search found: a box that shrank as you typed left
    // the rest of itself on the covers behind, which the image protocols
    // never draw over again.
    let height = BINDINGS.len() as u16 + 2;
    let overhang = overflow(area.height, &search.query);
    // As wide as the longest line wants, plus the border and a column of
    // air each side: a fixed width cut the end off the longer descriptions.
    // Measured on the whole list, so the box does not narrow as you type.
    let longest = BINDINGS
        .iter()
        .map(|b| match b.keys.is_empty() {
            true => b.what.chars().count(),
            false => KEY_WIDTH + 2 + b.what.chars().count(),
        })
        .max()
        .unwrap_or(0) as u16;
    let modal = centred(area, longest + 4, height);
    if modal.width == 0 || modal.height == 0 {
        return;
    }

    let mut lines: Vec<Line> = shown
        .iter()
        .map(|b| {
            if b.keys.is_empty() {
                // A heading, or a blank spacer.
                return Line::styled(b.what, palette.section_heading());
            }
            Line::from(vec![
                Span::styled(format!("{:>KEY_WIDTH$}  ", b.keys), palette.accent_text()),
                Span::styled(b.what, palette.title()),
            ])
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::styled("no key matches", palette.subtitle()));
    }

    let (query, hint) = footer(search, overhang);

    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .scroll((scroll.min(overhang), 0))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(palette.rule())
                    .padding(ratatui::widgets::Padding::horizontal(1))
                    .title(" Keys ")
                    .title_style(palette.page_heading())
                    .title_bottom(Line::styled(query, palette.title()).left_aligned())
                    .title_bottom(Line::styled(hint, palette.subtitle()).right_aligned()),
            ),
        modal,
    );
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
                render(f, a, p, scroll, &Search::default())
            });
            crate::shell::geometry::text(&buf)
        };
        let over = overflow(20, "");
        assert!(over > 0);
        let top = draw(0);
        assert!(
            top.contains("Moving around") && !top.contains("quit"),
            "{top}"
        );
        assert!(top.contains("j k to scroll"), "{top}");
        let bottom = draw(over);
        assert!(
            bottom.contains("quit") && !bottom.contains("Moving around"),
            "{bottom}"
        );
        // As tall as the whole list and its border.
        let tall = BINDINGS.len() as u16 + 2;
        assert_eq!(
            overflow(tall, ""),
            0,
            "a tall terminal has nothing to scroll"
        );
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
            let buf = crate::shell::geometry::draw(140, 60, |f, a, p| render(f, a, p, 0, &search));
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
        let buf = crate::shell::geometry::draw(140, 60, |f, a, p| render(f, a, p, 0, &search));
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
    fn the_longest_line_is_drawn_to_its_end() {
        let tall = BINDINGS.len() as u16 + 2;
        let buf = crate::shell::geometry::draw(120, tall, |f, a, p| {
            render(f, a, p, 0, &Search::default())
        });
        let text = crate::shell::geometry::text(&buf);
        for b in BINDINGS.iter().filter(|b| !b.what.is_empty()) {
            let tail: String = b
                .what
                .chars()
                .rev()
                .take(12)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            assert!(text.contains(&tail), "{:?} is cut short:\n{text}", b.what);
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
            term.draw(|f| render(f, f.area(), &palette, 3, &Search::default()))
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

        let mut missing = Vec::new();
        for line in source.lines() {
            // `KeyCode::Char('x')` in the key handler, not in a test.
            let Some(rest) = line.split("KeyCode::Char('").nth(1) else {
                continue;
            };
            let Some(key) = rest.chars().next() else {
                continue;
            };
            if key == ' ' {
                continue; // listed as "space"
            }
            if !listed.contains(key.to_string().as_str()) {
                missing.push(key);
            }
        }
        missing.sort_unstable();
        missing.dedup();
        assert!(
            missing.is_empty(),
            "these keys are bound but not in the help: {missing:?}"
        );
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
