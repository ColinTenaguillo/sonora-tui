use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

pub const SIDEBAR_WIDTH: u16 = 26;
/// Border, then five rows of content.
///
/// The web client's bar is 88px with a 52px cover and 18px of clear space
/// above and below it — 59% cover, the rest margin. Five rows is the
/// shortest that divides that way on a character grid: one blank, three of
/// cover, one blank. Four rows can only give 50% or none at all.
pub const NOW_PLAYING_HEIGHT: u16 = 6;

/// The rule between the sidebar and the main pane.
pub const DIVIDER_WIDTH: u16 = 1;

/// A column of clear space between the rule and the content.
///
/// A selected card is shaded a column wider than itself either side, so
/// without this the leftmost card's shade ran over the rule and into the
/// sidebar.
pub const MAIN_GUTTER: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Regions {
    pub sidebar: Rect,
    /// The column between the sidebar and the main pane, for a rule. Zero
    /// width on a terminal too narrow to spare it.
    pub divider: Rect,
    pub main: Rect,
    pub now_playing: Rect,
}

/// Split the frame into the three regions of the web layout: a fixed-width
/// sidebar, the main area, and a fixed-height bar across the bottom.
///
/// All arithmetic saturates: `Rect` uses `u16`, so a terminal smaller than the
/// fixed sizes would otherwise underflow.
pub fn split(area: Rect) -> Regions {
    let bar_height = NOW_PLAYING_HEIGHT.min(area.height);
    let upper_height = area.height.saturating_sub(bar_height);
    let sidebar_width = SIDEBAR_WIDTH.min(area.width);
    // A column for the rule between the two panes, given up on a terminal
    // with nothing to spare — the nav and the content matter more than the
    // line between them.
    let divider_width = DIVIDER_WIDTH.min(area.width.saturating_sub(sidebar_width));
    // Given up on a narrow terminal for the same reason the rule is: the
    // content matters more than the space beside it.
    let gutter = MAIN_GUTTER.min(area.width.saturating_sub(sidebar_width + divider_width));

    Regions {
        sidebar: Rect {
            x: area.x,
            y: area.y,
            width: sidebar_width,
            height: upper_height,
        },
        divider: Rect {
            x: area.x + sidebar_width,
            y: area.y,
            width: divider_width,
            height: upper_height,
        },
        main: Rect {
            x: area.x + sidebar_width + divider_width + gutter,
            y: area.y,
            width: area
                .width
                .saturating_sub(sidebar_width + divider_width + gutter),
            height: upper_height,
        },
        now_playing: Rect {
            x: area.x,
            y: area.y + upper_height,
            width: area.width,
            height: bar_height,
        },
    }
}

/// As [`split`], with no sidebar: the pane takes the whole width above the
/// bar, past the `gutter` columns left clear before it.
pub fn without_sidebar(area: Rect, gutter: u16) -> Regions {
    let full = split(area);
    let none = Rect {
        width: 0,
        ..full.sidebar
    };
    let gutter = gutter.min(area.width);
    Regions {
        sidebar: none,
        divider: none,
        main: Rect {
            x: area.x + gutter,
            width: area.width - gutter,
            ..full.main
        },
        now_playing: full.now_playing,
    }
}

/// `units` laid out on lines no wider than `width`, `gap` blanks between
/// two on a line: each stays whole, and starts a line where it does not
/// fit the one before.
pub fn wrapped(units: Vec<Vec<Span<'static>>>, gap: usize, width: u16) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    for unit in units {
        let wide: usize = unit.iter().map(Span::width).sum();
        match lines.last_mut() {
            Some(line) if line.width() + gap + wide <= usize::from(width) => {
                line.spans.push(Span::raw(" ".repeat(gap)));
                line.spans.extend(unit);
            }
            _ => lines.push(Line::from(unit)),
        }
    }
    lines
}

/// How much of its own chrome a view draws above its content.
///
/// One enum for the grid and the list: search reuses both under its own
/// heading, box and tabs, and a second heading with a second filter box
/// under the search box would be the same furniture twice.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Chrome {
    /// The view's own heading and filter box, and a list's column headers.
    #[default]
    Full,
    /// Only what the caller cannot draw for it — a list's column headers,
    /// nothing at all for a grid.
    Bare,
    /// The items alone, under a heading the caller drew.
    Rows,
}

/// A box of the given size centred inside `area`, clamped so it always
/// fits: where every modal is drawn.
pub fn centred(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    Rect {
        x: area.x + (area.width.saturating_sub(w)) / 2,
        y: area.y + (area.height.saturating_sub(h)) / 2,
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;

    use super::*;

    #[test]
    fn splits_into_sidebar_main_and_now_playing() {
        let r = split(Rect::new(0, 0, 120, 40));

        // Sidebar is a fixed 26 columns, matching the web client's proportions.
        assert_eq!(r.sidebar.width, 26);
        assert_eq!(r.sidebar.x, 0);

        // The now-playing bar is a fixed 6 rows at the bottom, full width:
        // a border, then five of content — a blank row, three of cover and
        // track detail, and a blank row, which is how the web client's 18px
        // margins around a 52px cover come out on a character grid.
        assert_eq!(r.now_playing.height, NOW_PLAYING_HEIGHT);
        assert_eq!(NOW_PLAYING_HEIGHT, 6);
        assert_eq!(r.now_playing.width, 120);
        assert_eq!(r.now_playing.y, 40 - NOW_PLAYING_HEIGHT);

        // Main takes the remaining width, past the sidebar and the rule
        // between them, and whatever height the bar leaves.
        assert_eq!(r.divider.x, 26);
        assert_eq!(r.divider.width, DIVIDER_WIDTH);
        // Past the rule and the clear column beside it.
        assert_eq!(r.main.x, 28);
        assert_eq!(r.main.width, 92);
        assert_eq!(r.main.height, 40 - NOW_PLAYING_HEIGHT);
    }

    #[test]
    fn regions_never_overlap() {
        let r = split(Rect::new(0, 0, 100, 30));
        assert_eq!(
            r.sidebar.right(),
            r.divider.x,
            "the rule follows the sidebar"
        );
        assert_eq!(
            r.divider.right() + MAIN_GUTTER,
            r.main.x,
            "and main starts a column past the rule, so a selected card's \
             shade has somewhere to go"
        );
        assert_eq!(r.sidebar.bottom(), r.now_playing.y);
        assert_eq!(r.main.bottom(), r.now_playing.y);
    }

    #[test]
    fn a_terminal_too_short_for_the_bar_does_not_panic() {
        // Rect arithmetic on u16 underflows if written carelessly; a tiny
        // terminal must degrade, not crash.
        let r = split(Rect::new(0, 0, 20, 3));
        assert!(r.now_playing.height <= 3);
        assert_eq!(r.sidebar.height + r.now_playing.height, 3);
    }

    #[test]
    fn a_terminal_narrower_than_the_sidebar_does_not_panic() {
        let r = split(Rect::new(0, 0, 10, 20));
        assert!(r.sidebar.width <= 10);
        assert_eq!(r.main.width, 10 - r.sidebar.width);
    }
}
