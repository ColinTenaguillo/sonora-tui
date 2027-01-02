//! What is sent to the terminal around an emoji of several characters,
//! which terminals draw in as many widths as they have ways of joining
//! its characters, and whether it reports the mouse.

use std::borrow::Cow;
use std::io::Stdout;

use ratatui::backend::{Backend, ClearType, CrosstermBackend, WindowSize};
use ratatui::buffer::{Buffer, Cell, CellDiffOption, CellWidth};
use ratatui::layout::{Position, Size};
use ratatui::Frame;

/// The terminal the app draws on.
pub type Terminal = ratatui::Terminal<Screen<CrosstermBackend<Stdout>>>;

/// The terminal set up for the app, as `ratatui::try_init` leaves it,
/// with what is sent to it going through `Screen`.
pub fn init() -> std::io::Result<Terminal> {
    // try_init enters the alternate screen and restores it on a panic; the
    // terminal it returns is the plain one, and is not kept.
    ratatui::try_init()?;
    Terminal::new(Screen::new(CrosstermBackend::new(std::io::stdout()))).inspect_err(|_| restore())
}

/// The terminal given back as the app found it, the mouse included: left
/// reporting clicks, the shell after it gets their escapes as text.
pub fn restore() {
    release_mouse();
    ratatui::restore();
}

/// The mouse left to the terminal, whether or not the app had it: on a
/// panic there is no telling.
pub fn release_mouse() {
    let _ = capture_mouse(&mut std::io::stdout(), false);
}

/// Whether the terminal reports the mouse's presses, releases and wheel
/// to the app or keeps them for itself, as for selecting text.
pub fn capture_mouse(out: &mut impl std::io::Write, on: bool) -> std::io::Result<()> {
    crossterm::execute!(out, Clicks(on))
}

/// crossterm's `EnableMouseCapture` asks for every move of the pointer as
/// well, and each would wake the loop for a frame it changes nothing in.
/// Windows' console reports the moves all the same: the loop passes them.
struct Clicks(bool);

impl crossterm::Command for Clicks {
    fn write_ansi(&self, f: &mut impl std::fmt::Write) -> std::fmt::Result {
        // Presses and releases, the wheel among them, in SGR's form, which
        // places a click past the 223rd column.
        f.write_str(match self.0 {
            true => "\x1b[?1000h\x1b[?1006h",
            false => "\x1b[?1006l\x1b[?1000l",
        })
    }

    #[cfg(windows)]
    fn execute_winapi(&self) -> std::io::Result<()> {
        match self.0 {
            true => crossterm::event::EnableMouseCapture.execute_winapi(),
            false => crossterm::event::DisableMouseCapture.execute_winapi(),
        }
    }

    #[cfg(windows)]
    fn is_ansi_code_supported(&self) -> bool {
        false
    }
}

/// A frame drawn by `render`, with the cells an emoji's parts may draw
/// over sent again.
pub fn draw<B: Backend>(
    terminal: &mut ratatui::Terminal<Screen<B>>,
    render: impl FnOnce(&mut Frame),
) -> Result<(), B::Error> {
    terminal.draw(|frame| {
        render(frame);
        resend_covered(frame.buffer_mut());
    })?;
    Ok(())
}

/// Every cell an emoji's parts may draw over, sent with every frame.
///
/// ratatui lays out 👍🏽 or 👨‍👩‍👧 two columns wide, as a terminal that joins
/// their characters draws them, and sends only the cells that changed. A
/// terminal that does not join them, as Alacritty, draws the thumb or the
/// family as each of their parts, up to six columns wide, over cells it
/// then had no reason to send again. Sent with every frame, as ratatui
/// sends a frame's cells in order, they are drawn back over the parts
/// after the emoji. A cover's cells are left as they are: its first,
/// sent, has a width of its own, the others are never sent, and neither
/// is taken for an emoji.
fn resend_covered(buf: &mut Buffer) {
    let cells = buf.content.len();
    for at in 0..cells {
        let Some(columns) = columns(&buf.content[at]) else {
            continue;
        };
        // Past the end of its row, a terminal draws on the next, after
        // the last column if a part two columns wide did not fit in it:
        // one cell more is sent for it.
        let first = (at + usize::from(columns.laid)).min(cells);
        let last = (at + usize::from(columns.wide) + 1).min(cells);
        for cell in &mut buf.content[first..last] {
            if cell.diff_option == CellDiffOption::None {
                cell.set_diff_option(CellDiffOption::AlwaysUpdate);
            }
        }
    }
}

/// The columns an emoji takes that terminals draw otherwise than ratatui
/// lays it out: one with the variation selector that asks for an emoji, a
/// skin tone, or others joined to it.
struct Columns {
    /// As ratatui lays it out, and a terminal that joins it all draws it.
    laid: u16,
    /// As a terminal drawing each character alone draws it, as Alacritty.
    narrow: u16,
    /// As one that draws a character with the variation selector as an
    /// emoji, but joins nothing else.
    wide: u16,
}

/// The columns of the emoji in `cell`, or nothing for any other cell, a
/// cover's escape sequence among them.
fn columns(cell: &Cell) -> Option<Columns> {
    // Read on every frame, and a cover drawn by an image protocol, sixel,
    // iTerm2 or kitty, can hold its whole picture in its first cell:
    // hundreds of kilobytes walked for nothing.
    if matches!(
        cell.diff_option,
        CellDiffOption::ForcedWidth(_) | CellDiffOption::Skip
    ) {
        return None;
    }
    let symbol = cell.symbol();
    let joined =
        |c: char| c == '\u{FE0F}' || c == '\u{200D}' || ('\u{1F3FB}'..='\u{1F3FF}').contains(&c);
    if !symbol.contains(joined) {
        return None;
    }
    // Saturating: a joined emoji is laid out two columns wide however many
    // parts a title gives it, and tens of thousands of them drawn alone
    // count past sixteen bits, which panics a debug build in the middle of
    // a frame. At the largest count every cell after it is sent again.
    let (mut narrow, mut wide) = (0u16, 0u16);
    let mut chars = symbol.chars().peekable();
    while let Some(c) = chars.next() {
        let alone = c.to_string().cell_width();
        narrow = narrow.saturating_add(alone);
        wide = wide.saturating_add(match chars.peek() {
            Some('\u{FE0F}') => format!("{c}\u{FE0F}").cell_width(),
            _ => alone,
        });
    }
    Some(Columns {
        laid: cell.cell_width(),
        narrow,
        wide,
    })
}

/// A terminal behind what it takes to draw an emoji the width ratatui laid
/// it out, whether the terminal joins its characters or not.
///
/// When an emoji with the variation selector replaces text, ratatui sends
/// the column after it again, right after it, for a terminal that draws
/// it one column wide, as Alacritty. The crossterm backend writes a cell
/// that follows the last one without moving the cursor, and a terminal
/// that drew it two columns wide, as kitty, had its cursor one column
/// further: the rest of the row landed one column to the right. So the
/// columns such an emoji may leave are blanked before it, in its style,
/// where every terminal draws the emoji over them or leaves them blank,
/// and ratatui's own sending of them is dropped.
pub struct Screen<B> {
    terminal: B,
}

impl<B> Screen<B> {
    pub fn new(terminal: B) -> Self {
        Self { terminal }
    }
}

impl<B: Backend> Backend for Screen<B> {
    type Error = B::Error;

    fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let mut out: Vec<(u16, u16, Cow<Cell>)> = Vec::new();
        let mut covered = None;
        for (x, y, cell) in content {
            if covered.is_some_and(|(row, end)| row == y && x < end) {
                continue;
            }
            // Kept past the cells it covers: the next ones ratatui sends
            // are further along, or on a later row.
            if let Some(columns) = columns(cell) {
                covered = Some((y, x + columns.laid));
                for dx in columns.narrow..columns.laid {
                    let mut blank = cell.clone();
                    blank.set_symbol(" ");
                    out.push((x + dx, y, Cow::Owned(blank)));
                }
            }
            out.push((x, y, Cow::Borrowed(cell)));
        }
        self.terminal
            .draw(out.iter().map(|(x, y, cell)| (*x, *y, cell.as_ref())))
    }

    fn hide_cursor(&mut self) -> Result<(), Self::Error> {
        self.terminal.hide_cursor()
    }

    fn show_cursor(&mut self) -> Result<(), Self::Error> {
        self.terminal.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
        self.terminal.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, at: P) -> Result<(), Self::Error> {
        self.terminal.set_cursor_position(at)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.terminal.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
        self.terminal.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        self.terminal.size()
    }

    fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
        self.terminal.window_size()
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        Backend::flush(&mut self.terminal)
    }
}

/// The clipboard is written to the terminal as an escape sequence.
impl<B: std::io::Write> std::io::Write for Screen<B> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.terminal.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        std::io::Write::flush(&mut self.terminal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::{Color, Style};
    use ratatui::widgets::Paragraph;

    /// What a terminal joins of an emoji's characters.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Joins {
        /// Nothing, as Alacritty: ☀️ one column wide, 👍🏽 as a thumb and
        /// a skin tone side by side.
        Nothing,
        /// A character and the variation selector after it, ☀️ two columns
        /// wide, but 🏳️‍🌈 as a flag and a rainbow.
        VariationSelector,
        /// Everything, as kitty.
        Everything,
    }

    /// A terminal behind ratatui's crossterm backend, which moves the
    /// cursor only to a cell that does not follow the last one it sent.
    #[derive(Clone)]
    struct Fake {
        joins: Joins,
        size: Size,
        cells: Vec<Cell>,
        /// Where the last frame wrote.
        sent: Vec<(u16, u16)>,
    }

    impl Fake {
        fn row(&self, y: usize) -> Vec<&str> {
            let width = usize::from(self.size.width);
            let row = &self.cells[y * width..(y + 1) * width];
            row.iter().map(Cell::symbol).collect()
        }

        /// `glyph` drawn at `at`, over whatever wide character it lands
        /// on.
        fn put(&mut self, at: usize, glyph: &str, style: Style) {
            let wide = glyph.cell_width() == 2;
            if at >= self.cells.len() {
                return;
            }
            let end = (at + 1 + usize::from(wide)).min(self.cells.len());
            for p in at..end {
                if self.cells[p].symbol().is_empty() {
                    self.cells[p - 1] = Cell::EMPTY;
                }
                if self.cells.get(p + 1).is_some_and(|c| c.symbol().is_empty()) {
                    self.cells[p + 1] = Cell::EMPTY;
                }
            }
            self.cells[at].set_symbol(glyph).set_style(style);
            if wide && at + 1 < self.cells.len() {
                self.cells[at + 1].set_symbol("").set_style(style);
            }
        }

        /// What this terminal draws as one glyph of `symbol`.
        fn glyphs(&self, symbol: &str) -> Vec<String> {
            if self.joins == Joins::Everything {
                return vec![symbol.to_owned()];
            }
            let mut glyphs: Vec<String> = Vec::new();
            for c in symbol.chars() {
                match glyphs.last_mut() {
                    Some(last) if c == '\u{FE0F}' && self.joins == Joins::VariationSelector => {
                        last.push(c);
                    }
                    _ => glyphs.push(c.to_string()),
                }
            }
            glyphs
        }
    }

    impl Backend for Fake {
        type Error = std::io::Error;

        fn draw<'a, I>(&mut self, content: I) -> std::io::Result<()>
        where
            I: Iterator<Item = (u16, u16, &'a Cell)>,
        {
            let mut last = None;
            let mut cursor = 0;
            self.sent.clear();
            for (x, y, cell) in content {
                self.sent.push((x, y));
                if last.is_none_or(|(lx, ly)| (x, y) != (lx + 1, ly)) {
                    cursor = usize::from(y) * usize::from(self.size.width) + usize::from(x);
                }
                last = Some((x, y));
                for glyph in self.glyphs(cell.symbol()) {
                    let width = usize::from(glyph.cell_width());
                    // A glyph two columns wide that does not fit in the
                    // last one is drawn on the next row, past a blank.
                    let row = usize::from(self.size.width);
                    if width == 2 && cursor % row == row - 1 && cursor < self.cells.len() {
                        self.put(cursor, " ", cell.style());
                        cursor += 1;
                    }
                    if width > 0 {
                        self.put(cursor, &glyph, cell.style());
                        cursor += width;
                    }
                }
            }
            Ok(())
        }

        fn hide_cursor(&mut self) -> std::io::Result<()> {
            Ok(())
        }

        fn show_cursor(&mut self) -> std::io::Result<()> {
            Ok(())
        }

        fn get_cursor_position(&mut self) -> std::io::Result<Position> {
            Ok(Position::ORIGIN)
        }

        fn set_cursor_position<P: Into<Position>>(&mut self, _: P) -> std::io::Result<()> {
            Ok(())
        }

        fn clear(&mut self) -> std::io::Result<()> {
            self.cells.fill(Cell::EMPTY);
            Ok(())
        }

        fn clear_region(&mut self, _: ClearType) -> std::io::Result<()> {
            self.clear()
        }

        fn size(&self) -> std::io::Result<Size> {
            Ok(self.size)
        }

        fn window_size(&mut self) -> std::io::Result<WindowSize> {
            Ok(WindowSize {
                columns_rows: self.size,
                pixels: Size::default(),
            })
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    const JOINS: [Joins; 3] = [Joins::Nothing, Joins::VariationSelector, Joins::Everything];

    /// Two rows of twelve columns.
    fn terminal(joins: Joins) -> ratatui::Terminal<Screen<Fake>> {
        let fake = Fake {
            joins,
            size: Size::new(12, 2),
            cells: vec![Cell::EMPTY; 24],
            sent: Vec::new(),
        };
        ratatui::Terminal::new(Screen::new(fake)).expect("a terminal")
    }

    fn show(terminal: &mut ratatui::Terminal<Screen<Fake>>, text: &str) {
        let paragraph = Paragraph::new(text).style(Style::new().bg(Color::Blue));
        draw(terminal, |frame| {
            frame.render_widget(paragraph, frame.area())
        })
        .expect("drawn");
    }

    fn shown(terminal: &ratatui::Terminal<Screen<Fake>>, row: usize) -> Vec<&str> {
        terminal.backend().terminal.row(row)
    }

    #[test]
    fn an_emoji_of_several_characters_leaves_every_cell_where_it_was_laid_out() {
        let emoji = [
            "☀\u{FE0F}",
            "1\u{FE0F}\u{20E3}",
            "👍🏽",
            "👨\u{200D}👩\u{200D}👧",
            "🏳\u{FE0F}\u{200D}🌈",
        ];
        for (emoji, joins) in emoji.into_iter().flat_map(|e| JOINS.map(|j| (e, j))) {
            // Over a frame whose columns after it were the same, so ratatui
            // sends none of them, and over one where they all change, on
            // either row.
            for before in ["abXYefghijkl", "abXYZWXYZWXY"] {
                let text = format!("ab{emoji}efgh\nab{emoji}efgh");
                let mut over = terminal(joins);
                show(&mut over, &format!("{before}\n{before}"));
                show(&mut over, &text);
                let mut fresh = terminal(joins);
                show(&mut fresh, &text);
                for row in [0, 1] {
                    let what = format!("{emoji:?} over {before}, {joins:?}, row {row}");
                    let drawn = shown(&over, row);
                    assert_eq!(
                        drawn[4..],
                        ["e", "f", "g", "h", " ", " ", " ", " "],
                        "{what}"
                    );
                    let stale = drawn[2..4].iter().any(|c| matches!(*c, "X" | "Y"));
                    assert!(!stale, "{what}: {drawn:?}");
                    assert_eq!(shown(&fresh, row), drawn, "{what}, on a blank screen");
                }
            }
        }
    }

    #[test]
    fn a_terminal_that_joins_an_emoji_draws_it_whole() {
        let mut terminal = terminal(Joins::Everything);
        show(&mut terminal, "ab🏳\u{FE0F}\u{200D}🌈efgh");
        assert_eq!(shown(&terminal, 0)[2], "🏳\u{FE0F}\u{200D}🌈");
    }

    #[test]
    fn the_column_an_emoji_leaves_is_blanked_in_its_style() {
        let mut terminal = terminal(Joins::Nothing);
        show(&mut terminal, "ab☀\u{FE0F}efgh");
        let fake = &terminal.backend().terminal;
        assert_eq!(fake.cells[3].symbol(), " ");
        assert_eq!(fake.cells[3].bg, Color::Blue);
    }

    #[test]
    fn a_wide_character_among_the_cells_an_emoji_covers_is_sent_again_whole() {
        let text = "ab👨\u{200D}👩\u{200D}👧😭ghijkl";
        for joins in JOINS {
            let mut over = terminal(joins);
            show(&mut over, "abXY😭ghijkl");
            show(&mut over, text);
            let mut fresh = terminal(joins);
            show(&mut fresh, text);
            assert_eq!(shown(&over, 0), shown(&fresh, 0), "{joins:?}");
            assert_eq!(
                shown(&over, 0)[4..],
                ["😭", "", "g", "h", "i", "j", "k", "l"]
            );
        }
    }

    #[test]
    fn an_emoji_at_the_end_of_a_row_leaves_the_next_one_as_it_was_laid_out() {
        let text = "abcdefghij👍🏽\nefghijklmnop";
        for joins in JOINS {
            // The next row unchanged, so ratatui sends none of it, or all
            // changed.
            for before in ["abcdefghijXY\nefghijklmnop", "abcdefghijXY\nXYZWXYZWXYZW"] {
                let mut over = terminal(joins);
                show(&mut over, before);
                show(&mut over, text);
                let what = format!("over {before}, {joins:?}");
                assert_eq!(shown(&over, 1).concat(), "efghijklmnop", "{what}");
            }
        }
    }

    #[test]
    fn an_emoji_at_the_start_of_the_screen_leaves_the_cells_after_it_as_laid_out() {
        for joins in JOINS {
            let mut over = terminal(joins);
            show(&mut over, "XYefghijklmn");
            show(&mut over, "👍🏽efgh");
            assert_eq!(shown(&over, 0)[2..6], ["e", "f", "g", "h"], "{joins:?}");
        }
    }

    #[test]
    fn an_emoji_whose_part_does_not_fit_in_its_row_leaves_the_next_as_laid_out() {
        // The skin tone, two columns wide, cannot start in the last one.
        let text = "abcdefghi👍🏽j\nefghijklmnop";
        for joins in JOINS {
            let mut over = terminal(joins);
            show(&mut over, "abcdefghiXYj\nefghijklmnop");
            show(&mut over, text);
            let what = format!("{joins:?}");
            assert_eq!(shown(&over, 0)[11], "j", "{what}");
            assert_eq!(shown(&over, 1).concat(), "efghijklmnop", "{what}");
        }
    }

    #[test]
    fn an_emoji_at_the_end_of_the_screen_sends_nothing_past_it() {
        let mut terminal = terminal(Joins::Nothing);
        show(&mut terminal, "abcdefghijkl\nabcdefghij👍🏽");
        assert_eq!(shown(&terminal, 1).concat(), "abcdefghij👍");
    }

    #[test]
    fn a_cover_beside_an_emoji_is_left_as_it_drew_itself() {
        // A cover over the four columns after the emoji: ratatui sends
        // none of its cells, and the picture is drawn by the terminal.
        fn with_cover(text: &str) -> impl FnOnce(&mut Frame) + '_ {
            move |frame| {
                frame.render_widget(Paragraph::new(text), frame.area());
                for x in 4..8 {
                    frame.buffer_mut()[(x, 0)].set_diff_option(CellDiffOption::Skip);
                }
            }
        }
        let mut terminal = terminal(Joins::Everything);
        draw(&mut terminal, with_cover("abXYtext")).expect("drawn");
        for cell in &mut terminal.backend_mut().terminal.cells[4..8] {
            cell.set_symbol("▒");
        }
        draw(&mut terminal, with_cover("ab👨\u{200D}👩\u{200D}👧text")).expect("drawn");
        assert_eq!(shown(&terminal, 0)[4..8], ["▒"; 4]);
    }

    #[test]
    fn an_emoji_of_thousands_of_joined_parts_is_drawn_as_its_first() {
        // A title tag can hold anything: a joined emoji is laid out two
        // columns wide however many parts it has, and each part drawn
        // alone adds two columns to count.
        let mut terminal = terminal(Joins::Nothing);
        // 65,536 columns: one past sixteen bits, where a count wrapping
        // round would come back to nothing.
        let family = format!("{}👧", "👨\u{200D}".repeat(32_767));
        show(&mut terminal, &format!("ab{family}efgh"));
        // Its parts fill the screen, and what follows is sent back over
        // them.
        let after = ["e", "f", "g", "h", " ", " ", " ", " "];
        assert_eq!(shown(&terminal, 0)[..4], ["a", "b", "👨", ""]);
        assert_eq!(shown(&terminal, 0)[4..], after);
        assert_eq!(shown(&terminal, 1), [" "; 12]);
    }

    #[test]
    fn a_cover_is_sent_as_ratatui_sends_it_whatever_its_cells_hold() {
        // A cover's first cell has a width of its own, and the others are
        // never sent: neither is taken for an emoji.
        fn cover(how: CellDiffOption) -> impl Fn(&mut Frame) {
            move |frame| {
                frame.render_widget(Paragraph::new("ab☀\u{FE0F}efgh"), frame.area());
                frame.buffer_mut()[(2, 0)].set_diff_option(how);
            }
        }
        let one = CellDiffOption::ForcedWidth(std::num::NonZeroU16::MIN);
        for how in [one, CellDiffOption::Skip] {
            let mut terminal = terminal(Joins::Nothing);
            draw(&mut terminal, cover(how)).expect("drawn");
            draw(&mut terminal, cover(how)).expect("drawn again");
            let sent = &terminal.backend().terminal.sent;
            assert_eq!(sent, &[], "nothing is sent again, {how:?}");
        }
    }

    #[test]
    fn only_an_emoji_drawn_otherwise_by_some_terminals_has_its_columns() {
        let columns_of = |symbol: &str| {
            let mut cell = Cell::EMPTY;
            cell.set_symbol(symbol);
            columns(&cell).map(|c| (c.laid, c.narrow, c.wide))
        };
        assert_eq!(columns_of("☀\u{FE0F}"), Some((2, 1, 2)));
        assert_eq!(columns_of("👍🏽"), Some((2, 4, 4)));
        assert_eq!(columns_of("👨\u{200D}👩\u{200D}👧"), Some((2, 6, 6)));
        assert_eq!(columns_of("🏳\u{FE0F}\u{200D}🌈"), Some((2, 3, 4)));
        // Letters, a wide one, and a cover's escape sequence.
        for alone in ["e", "コ", "\u{1b}_Gf=100;AAAA\u{1b}\\"] {
            assert_eq!(columns_of(alone), None, "{alone:?}");
        }
    }
}
