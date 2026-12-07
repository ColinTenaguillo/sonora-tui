//! Editing playlists: a track, or an album's or a playlist's tracks, into
//! one (`P`), a new one (`N`), a rename
//! (`m`), a deletion (`D`). Each asks something first -- which playlist,
//! what name, are you sure -- and the question is a small modal over the
//! view that takes the keys while it is up. Taking a track out (`x`) and
//! making one private or public (`V`) ask nothing, as each is undone as
//! easily, and live with the other keys.
//!
//! A track goes into or out of a playlist that takes tracks: the
//! account's own or one shared with it, never one it follows, a mix, or
//! one the service fills itself. Renaming, deleting and visibility are the
//! owner's alone. The service says which is which.
//!
//! The pick list is the one TIDAL's app shows: a search box, a "create"
//! row, then each playlist with its cover, its name and its size.

use crossterm::event::KeyCode;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::domain::TrackId;
use crate::library::Playlist;

use super::artwork::{Artwork, Shape};
use super::layout::centred;
use super::theme::Palette;
use super::Queueable;

/// What `P` puts into a playlist: the selected track, or every track of
/// the album or playlist whose card is selected, which the card does not
/// carry and the loop fetches once a playlist is picked.
#[derive(Debug, Clone, PartialEq)]
pub enum Addable {
    Track(TrackId),
    Tracks(Queueable),
}

/// The question up, and what has been typed or picked so far.
#[derive(Debug, Clone)]
pub enum Prompt {
    /// Which playlist takes `what`. Row 0 creates one, named in place
    /// once picked; the rest are those taking tracks that match `filter`.
    AddTo {
        what: Addable,
        title: String,
        selected: usize,
        naming: Option<String>,
        filter: String,
        /// Whether keys go into the search box rather than the list.
        typing: bool,
    },
    NewPlaylist {
        name: String,
    },
    Rename {
        uuid: String,
        name: String,
    },
    Delete {
        uuid: String,
        title: String,
    },
}

impl Prompt {
    /// The pick list for `what`, as `P` opens it.
    pub fn add_to(what: Addable, title: String) -> Self {
        Prompt::AddTo {
            what,
            title,
            selected: 0,
            naming: None,
            filter: String::new(),
            typing: false,
        }
    }
}

/// What the user decided, for the loop to send to the service.
#[derive(Debug, Clone)]
pub enum Edit {
    AddTo {
        uuid: String,
        title: String,
        what: Addable,
    },
    Create {
        name: String,
        then_add: Option<Addable>,
    },
    Rename {
        uuid: String,
        name: String,
    },
    Delete {
        uuid: String,
    },
    Visibility {
        uuid: String,
        public: bool,
    },
}

/// What a key did to the prompt.
#[derive(Debug)]
pub enum Outcome {
    Kept,
    Closed,
    Done(Edit),
}

/// The playlists the list shows for `filter`: all of them for none.
fn shown<'a>(takers: &'a [Playlist], filter: &str) -> Vec<&'a Playlist> {
    takers
        .iter()
        .filter(|p| filter.trim().is_empty() || super::fuzzy::matches(filter, &[&p.title]))
        .collect()
}

/// One key into the prompt. `takers` is the playlists that take tracks,
/// the ones `AddTo` lists.
pub fn on_key(prompt: &mut Prompt, key: KeyCode, takers: &[Playlist]) -> Outcome {
    match prompt {
        Prompt::AddTo {
            what,
            selected,
            naming: naming @ None,
            filter,
            typing,
            ..
        } => on_list_key(key, takers, what, selected, naming, filter, typing),
        Prompt::AddTo { what, naming, .. } => naming_key(what, naming, key),
        Prompt::NewPlaylist { name } => field_key(name, key, |name| {
            Outcome::Done(Edit::Create {
                name: name.to_owned(),
                then_add: None,
            })
        }),
        Prompt::Rename { uuid, name } => field_key(name, key, |name| {
            Outcome::Done(Edit::Rename {
                uuid: uuid.clone(),
                name: name.to_owned(),
            })
        }),
        // Anything but a plain yes is a no: a deletion is the one edit
        // the service cannot take back.
        Prompt::Delete { uuid, .. } => match key {
            KeyCode::Char('y') => Outcome::Done(Edit::Delete { uuid: uuid.clone() }),
            _ => Outcome::Closed,
        },
    }
}

/// A key into the pick list, before a name is asked for.
fn on_list_key(
    key: KeyCode,
    takers: &[Playlist],
    what: &Addable,
    selected: &mut usize,
    naming: &mut Option<String>,
    filter: &mut String,
    typing: &mut bool,
) -> Outcome {
    let listed = shown(takers, filter).len();
    match key {
        // The list moves from the box too: a search that leaves
        // three rows should not need a second mode to pick one.
        KeyCode::Down => *selected = (*selected + 1).min(listed),
        KeyCode::Up => *selected = selected.saturating_sub(1),
        KeyCode::Char('j') if !*typing => *selected = (*selected + 1).min(listed),
        KeyCode::Char('k') if !*typing => *selected = selected.saturating_sub(1),
        KeyCode::Char('/') if !*typing => *typing = true,
        KeyCode::Char(c) if *typing => {
            filter.push(c);
            *selected = 0;
        }
        KeyCode::Backspace if *typing => {
            filter.pop();
            *selected = 0;
        }
        KeyCode::Enter if *selected == 0 => *naming = Some(String::new()),
        KeyCode::Enter => {
            return match shown(takers, filter).get(*selected - 1) {
                Some(p) => Outcome::Done(Edit::AddTo {
                    uuid: p.uuid.clone(),
                    title: p.title.clone(),
                    what: what.clone(),
                }),
                None => Outcome::Closed,
            };
        }
        // Esc backs out one step: the box, then the search, then
        // the prompt.
        KeyCode::Esc if *typing => *typing = false,
        KeyCode::Esc if !filter.is_empty() => {
            filter.clear();
            *selected = 0;
        }
        KeyCode::Esc => return Outcome::Closed,
        _ => {}
    }
    Outcome::Kept
}

/// A key into the name of the playlist the pick list's first row makes
/// for `what`.
fn naming_key(what: &Addable, naming: &mut Option<String>, key: KeyCode) -> Outcome {
    let Some(name) = naming.as_mut() else {
        return Outcome::Kept;
    };
    match typed(name, key) {
        Typed::Sent => Outcome::Done(Edit::Create {
            name: name.trim().to_owned(),
            then_add: Some(what.clone()),
        }),
        // Back to the list rather than out: the name was a second step,
        // so Esc undoes one.
        Typed::Left => {
            *naming = None;
            Outcome::Kept
        }
        Typed::Kept => Outcome::Kept,
    }
}

/// A key into a prompt that is one field: Enter sends what `sent` makes
/// of the text, trimmed, and Esc closes it.
fn field_key(text: &mut String, key: KeyCode, sent: impl FnOnce(&str) -> Outcome) -> Outcome {
    match typed(text, key) {
        Typed::Sent => sent(text.trim()),
        Typed::Left => Outcome::Closed,
        Typed::Kept => Outcome::Kept,
    }
}

enum Typed {
    Kept,
    /// Enter on a non-blank name.
    Sent,
    /// Esc.
    Left,
}

fn typed(text: &mut String, key: KeyCode) -> Typed {
    match key {
        KeyCode::Char(c) => {
            text.push(c);
            Typed::Kept
        }
        KeyCode::Backspace => {
            text.pop();
            Typed::Kept
        }
        KeyCode::Enter if !text.trim().is_empty() => Typed::Sent,
        KeyCode::Esc => Typed::Left,
        _ => Typed::Kept,
    }
}

/// The pick list's shape: each row is two lines, a cover beside them.
const ROW: u16 = 2;
const COVER_COLS: u16 = 5;
const WIDTH: u16 = 62;
/// Title, blank, the search box, blank.
const HEAD: u16 = 1 + 1 + 3 + 1;

fn frame_block(palette: &Palette) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(palette.rule())
        .padding(ratatui::widgets::Padding::horizontal(1))
        .title(" Playlist ")
        .title_style(palette.page_heading())
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    prompt: &Prompt,
    takers: &[Playlist],
    artwork: Option<&mut Artwork>,
) {
    if let Prompt::AddTo {
        title,
        selected,
        naming: None,
        filter,
        typing,
        ..
    } = prompt
    {
        return render_list(
            frame, area, palette, title, *selected, filter, *typing, takers, artwork,
        );
    }
    let lines = question(prompt, palette);
    let modal = centred(area, WIDTH, lines.len() as u16 + 2);
    if modal.width < 4 || modal.height < 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(frame_block(palette)),
        modal,
    );
}

/// What a prompt other than the pick list asks, line by line.
fn question(prompt: &Prompt, palette: &Palette) -> Vec<Line<'static>> {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let field = |label: &str, text: &str| {
        Line::from(vec![
            Span::raw(format!("{label}: ")),
            Span::styled(text.to_owned(), bold),
            Span::styled("_", palette.subtitle()),
        ])
    };
    match prompt {
        Prompt::AddTo {
            title,
            naming: Some(name),
            ..
        } => vec![
            Line::from(format!("A new playlist for \"{title}\"")),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled(
                "Enter to create and add, Esc to go back.",
                palette.subtitle(),
            ),
        ],
        Prompt::NewPlaylist { name } => vec![
            Line::from("New playlist"),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled("Enter to create, Esc to close.", palette.subtitle()),
        ],
        Prompt::Rename { name, .. } => vec![
            Line::from("Rename the playlist"),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled("Enter to rename, Esc to close.", palette.subtitle()),
        ],
        Prompt::Delete { title, .. } => vec![
            Line::from(format!("Delete \"{title}\"?")),
            Line::from(""),
            Line::from("The service cannot take this back."),
            Line::from(""),
            Line::styled("y to delete, anything else to keep it.", palette.subtitle()),
        ],
        Prompt::AddTo { .. } => unreachable!("drawn by render_list"),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_list(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    title: &str,
    selected: usize,
    filter: &str,
    typing: bool,
    takers: &[Playlist],
    mut artwork: Option<&mut Artwork>,
) {
    let listed = shown(takers, filter);
    let rows = 1 + listed.len();
    // As tall as the rows want, within the screen; the hint takes a line.
    let wanted = HEAD + rows as u16 * ROW + 1 + 2;
    let modal = centred(area, WIDTH, wanted.min(area.height.saturating_sub(2)));
    if modal.width < 12 || modal.height < HEAD + ROW + 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    let block = frame_block(palette);
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let heading = Paragraph::new(Line::from(format!("Add \"{title}\" to a playlist")));
    frame.render_widget(heading, Rect { height: 1, ..inner });
    super::inputbox::render(
        frame,
        Rect {
            y: inner.y + 2,
            height: 3,
            ..inner
        },
        palette,
        "Search, with /",
        filter,
        typing,
    );

    // The window of rows that keeps the selection on screen.
    let body = Rect {
        y: inner.y + HEAD,
        height: inner.height.saturating_sub(HEAD + 1),
        ..inner
    };
    let fit = (body.height / ROW).max(1) as usize;
    let first = selected
        .saturating_sub(fit - 1)
        .min(rows.saturating_sub(fit));
    for (slot, row) in (first..rows.min(first + fit)).enumerate() {
        let y = body.y + slot as u16 * ROW;
        let cover = Rect {
            x: body.x,
            y,
            width: COVER_COLS,
            height: ROW,
        };
        let text_area = Rect {
            x: body.x + COVER_COLS + 1,
            y,
            width: body.width.saturating_sub(COVER_COLS + 1),
            height: ROW,
        };
        let style = match row == selected {
            true => Style::default().bg(palette.selection),
            false => Style::default(),
        };
        let (name, detail) = match row {
            0 => ("Create a playlist".to_string(), String::new()),
            n => {
                let p = listed[n - 1];
                (
                    p.title.clone(),
                    super::carousel::collection_detail(p.track_count, p.duration),
                )
            }
        };
        let drawn = match row {
            0 => false,
            n => match (&listed[n - 1].cover, artwork.as_deref_mut()) {
                (Some(url), Some(art)) => art.render_shaped(frame, cover, url, Shape::Square),
                _ => false,
            },
        };
        if !drawn {
            // A plus for the create row, a blank sleeve for a playlist
            // whose cover has not arrived.
            let glyph = match row {
                0 => " + ",
                _ => "   ",
            };
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(glyph, palette.accent_text().add_modifier(Modifier::BOLD)),
                    Line::from(""),
                ])
                .alignment(Alignment::Center),
                cover,
            );
        }
        frame.render_widget(
            Paragraph::new(vec![
                Line::styled(name, style.add_modifier(Modifier::BOLD)),
                Line::styled(detail, style.patch(palette.subtitle())),
            ]),
            text_area,
        );
    }
    // Short enough for the box: the long form was cut at "Esc to".
    let hint = match typing {
        true => "type to search · ↑↓ move · Enter pick · Esc leave the box",
        false => "j/k move · Enter pick · / search · Esc close",
    };
    frame.render_widget(
        Paragraph::new(Line::styled(hint, palette.subtitle())),
        Rect {
            y: inner.y + inner.height.saturating_sub(1),
            height: 1,
            ..inner
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned() -> Vec<Playlist> {
        let mut a = Playlist::sample("Mine", 3);
        a.uuid = "a".into();
        let mut b = Playlist::sample("Also mine", 9);
        b.uuid = "b".into();
        vec![a, b]
    }

    fn adding() -> Prompt {
        Prompt::add_to(Addable::Track(TrackId("t1".into())), "A Song".into())
    }

    #[test]
    fn in_the_search_box_the_list_keys_are_letters() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('/'), &lists);
        for c in "jk/".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        match &p {
            Prompt::AddTo {
                filter,
                selected,
                typing,
                ..
            } => {
                assert_eq!(filter, "jk/");
                assert_eq!(*selected, 0, "the selection did not move");
                assert!(*typing);
            }
            _ => panic!("still adding"),
        }
    }

    #[test]
    fn picking_a_playlist_adds_to_it_and_the_first_row_makes_a_new_one() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('j'), &lists);
        on_key(&mut p, KeyCode::Char('j'), &lists);
        on_key(&mut p, KeyCode::Char('j'), &lists);
        assert!(
            matches!(p, Prompt::AddTo { selected: 2, .. }),
            "stops at the last row"
        );
        match on_key(&mut p, KeyCode::Enter, &lists) {
            Outcome::Done(Edit::AddTo { uuid, title, what }) => {
                assert_eq!(
                    (uuid.as_str(), title.as_str(), what),
                    ("b", "Also mine", Addable::Track(TrackId("t1".into())))
                );
            }
            other => panic!("expected an add, got {other:?}"),
        }

        let mut p = adding();
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &lists),
            Outcome::Kept
        ));
        for c in "Road".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        assert!(
            matches!(on_key(&mut p, KeyCode::Esc, &lists), Outcome::Kept),
            "Esc backs out of the name"
        );
        assert!(matches!(p, Prompt::AddTo { naming: None, .. }));
        on_key(&mut p, KeyCode::Enter, &lists);
        for c in "Road".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        match on_key(&mut p, KeyCode::Enter, &lists) {
            Outcome::Done(Edit::Create { name, then_add }) => {
                assert_eq!(name, "Road");
                assert_eq!(then_add, Some(Addable::Track(TrackId("t1".into()))));
            }
            other => panic!("expected a create, got {other:?}"),
        }
    }

    #[test]
    fn the_search_box_narrows_the_list_and_esc_backs_out_a_step_at_a_time() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('/'), &lists);
        for c in "also".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        assert!(matches!(&p, Prompt::AddTo { filter, typing: true, .. } if filter == "also"));
        // Down works from the box, and the one match is row 1.
        on_key(&mut p, KeyCode::Down, &lists);
        on_key(&mut p, KeyCode::Down, &lists);
        assert!(
            matches!(p, Prompt::AddTo { selected: 1, .. }),
            "one match, so one row past create"
        );
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &lists),
            Outcome::Done(Edit::AddTo { uuid, .. }) if uuid == "b"
        ));

        let mut p = adding();
        on_key(&mut p, KeyCode::Char('/'), &lists);
        on_key(&mut p, KeyCode::Char('m'), &lists);
        assert!(
            matches!(on_key(&mut p, KeyCode::Esc, &lists), Outcome::Kept),
            "out of the box"
        );
        assert!(matches!(&p, Prompt::AddTo { typing: false, filter, .. } if filter == "m"));
        assert!(
            matches!(on_key(&mut p, KeyCode::Esc, &lists), Outcome::Kept),
            "the search cleared"
        );
        assert!(matches!(&p, Prompt::AddTo { filter, .. } if filter.is_empty()));
        assert!(matches!(
            on_key(&mut p, KeyCode::Esc, &lists),
            Outcome::Closed
        ));
    }

    #[test]
    fn k_and_up_move_back_and_a_letter_in_the_list_is_not_typed() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('j'), &lists);
        on_key(&mut p, KeyCode::Down, &lists);
        on_key(&mut p, KeyCode::Char('k'), &lists);
        assert!(matches!(p, Prompt::AddTo { selected: 1, .. }));
        on_key(&mut p, KeyCode::Up, &lists);
        on_key(&mut p, KeyCode::Up, &lists);
        assert!(
            matches!(p, Prompt::AddTo { selected: 0, .. }),
            "stops at create"
        );
        on_key(&mut p, KeyCode::Char('x'), &lists);
        assert!(matches!(&p, Prompt::AddTo { filter, .. } if filter.is_empty()));

        // In the box, j is a letter and Backspace takes one off and starts
        // the list over.
        on_key(&mut p, KeyCode::Char('/'), &lists);
        on_key(&mut p, KeyCode::Char('m'), &lists);
        on_key(&mut p, KeyCode::Char('j'), &lists);
        assert!(matches!(&p, Prompt::AddTo { filter, .. } if filter == "mj"));
        on_key(&mut p, KeyCode::Backspace, &lists);
        on_key(&mut p, KeyCode::Down, &lists);
        assert!(matches!(p, Prompt::AddTo { selected: 1, .. }));
        on_key(&mut p, KeyCode::Backspace, &lists);
        assert!(
            matches!(&p, Prompt::AddTo { filter, selected: 0, .. } if filter.is_empty()),
            "{p:?}"
        );
    }

    #[test]
    fn a_blank_name_is_not_sent_and_a_deletion_needs_a_plain_y() {
        let mut p = Prompt::NewPlaylist { name: "  ".into() };
        assert!(matches!(on_key(&mut p, KeyCode::Enter, &[]), Outcome::Kept));
        on_key(&mut p, KeyCode::Char('R'), &[]);
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &[]),
            Outcome::Done(Edit::Create { name, then_add: None }) if name == "R"
        ));
        let mut p = Prompt::Rename {
            uuid: "a".into(),
            name: "Mine".into(),
        };
        on_key(&mut p, KeyCode::Backspace, &[]);
        on_key(&mut p, KeyCode::Char('x'), &[]);
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &[]),
            Outcome::Done(Edit::Rename { name, .. }) if name == "Minx"
        ));
        let mut p = Prompt::Delete {
            uuid: "a".into(),
            title: "Mine".into(),
        };
        assert!(
            matches!(on_key(&mut p, KeyCode::Enter, &[]), Outcome::Closed),
            "Enter is not a yes"
        );
        assert!(matches!(
            on_key(&mut p, KeyCode::Char('y'), &[]),
            Outcome::Done(Edit::Delete { uuid }) if uuid == "a"
        ));
    }

    #[test]
    fn the_prompts_draw_what_they_ask() {
        let lists = owned();
        let draw = |p: &Prompt| {
            let buf = crate::shell::geometry::draw(90, 30, |f, a, pal| {
                render(f, a, pal, p, &lists, None)
            });
            crate::shell::geometry::text(&buf)
        };
        let text = draw(&adding());
        assert!(text.contains("A Song"), "{text}");
        assert!(
            text.contains("Create a playlist") && text.contains("Also mine"),
            "{text}"
        );
        assert!(
            text.contains("9 tracks"),
            "a row says how big the playlist is:\n{text}"
        );
        let text = draw(&Prompt::Delete {
            uuid: "a".into(),
            title: "Mine".into(),
        });
        assert!(text.contains("Delete \"Mine\"?"), "{text}");
        let text = draw(&Prompt::Rename {
            uuid: "a".into(),
            name: "Mi".into(),
        });
        assert!(text.contains("name: Mi"), "{text}");
    }
}
