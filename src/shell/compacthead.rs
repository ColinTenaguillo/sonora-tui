//! What heads an album, an artist or a playlist once its list is scrolled:
//! a small cover, the name, what it is, and the filter box beside them.
//! The whole header and its box stand as tall as four tracks, which a
//! terminal has better uses for by then.

use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::theme::Palette;
use super::{carousel, inputbox};

/// The cover's rows, which are the filter box's.
const HEIGHT: u16 = inputbox::HEIGHT;

/// The rows it takes, the blank under it counted.
pub const ROWS: u16 = HEIGHT + 1;

/// Between its parts.
const GAP: u16 = 2;

/// How wide its filter box is drawn: a third of the pane, within the hint
/// it says whole and what leaves the name the rest of a wide one.
const BOX_WIDTH: (u16, u16) = (19, 36);

/// Whether a pane this wide holds it, its name in some twenty columns.
pub fn fits(width: u16) -> bool {
    width >= 50
}

pub struct Head<'a> {
    pub cover: Option<&'a str>,
    /// Whether the cover is an avatar rather than a record sleeve, drawn as
    /// a disc even without a picture.
    pub round: bool,
    pub name: &'a str,
    /// The name's, the one it has in the whole header.
    pub style: Style,
    pub liked: bool,
    /// What goes under the name, in rows of the columns it is given. Two
    /// are drawn.
    pub about: &'a dyn Fn(u16) -> Vec<String>,
    /// The filter box's hint, its text and whether it has the keyboard;
    /// none where the list it filters is not on screen.
    pub filter: Option<(&'a str, &'a str, bool)>,
}

pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    head: &Head<'_>,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let area = Rect {
        height: HEIGHT,
        ..area
    }
    .intersection(area);
    let mut text = area;
    if head.cover.is_some() || head.round {
        let width = carousel::square_width(HEIGHT);
        carousel::cover_or_stand_in(
            frame,
            Rect { width, ..area },
            palette,
            head.cover,
            head.round,
            Some(head.name),
            draw_cover,
        );
        text.x += width + GAP;
        text.width = text.width.saturating_sub(width + GAP);
    }
    if let Some((hint, typed, focused)) = head.filter {
        let width = (area.width / 3).clamp(BOX_WIDTH.0, BOX_WIDTH.1);
        let x = area.right() - width;
        inputbox::render(
            frame,
            Rect { x, width, ..area },
            palette,
            hint,
            typed,
            focused,
        );
        text.width = text.width.saturating_sub(width + GAP);
    }
    let heart = carousel::heart(head.liked);
    let mut lines = vec![carousel::marked_title(
        head.name, &heart, text.width, head.style, palette,
    )];
    let about = (head.about)(text.width).into_iter();
    lines.extend(about.filter(|said| !said.is_empty()).map(|said| {
        let said = carousel::truncate(&said, text.width);
        Line::styled(said, palette.subtitle())
    }));
    frame.render_widget(Paragraph::new(lines), text);
}
