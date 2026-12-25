//! The main pane: the carousel rows.
//!
//! This mirrors the web client's "Music" page — titled rows of covers, the
//! first of them the web's shortcuts.

use ratatui::layout::Rect;
use ratatui::Frame;

use super::carousel::{self, Card, CarouselState, CARD_HEIGHT};
use super::theme::Palette;
use crate::browse::{HomeRow, More};

/// One titled row of the home page.
#[derive(Debug)]
pub struct Row {
    pub heading: String,
    /// Covers in a strip, or a block of links.
    pub kind: crate::browse::RowKind,
    pub cards: Vec<Card>,
    pub state: CarouselState,
    /// The page the row is the first of, where the service links one.
    pub more: Option<crate::browse::More>,
}

impl Row {
    /// Where the card selected is among `cards`, the row's as it is read
    /// again: the one that opens or plays the same, the nearest to its place
    /// where there are two. A song is known by its id: one played since has
    /// one more play to its count. A row left at its first card is to stay
    /// there, showing what is new.
    fn lit_among(&self, cards: &[Card]) -> Option<usize> {
        let at = self.state.selected;
        let lit = self.cards.get(at).filter(|_| at > 0)?.target.as_ref()?;
        let same = |card: &Card| match lit {
            carousel::Target::Track(track) => super::stands_for(card, &track.id),
            lit => card.target.as_ref() == Some(lit),
        };
        let found = cards.iter().enumerate().filter(|(_, card)| same(card));
        found.map(|(i, _)| i).min_by_key(|i| i.abs_diff(at))
    }
}

#[derive(Debug, Default)]
pub struct HomeState {
    /// What this page is called, when it is one opened from Explore rather
    /// than a section of its own. Explore's own list has none: it is named
    /// by the nav entry that is highlighted.
    pub heading: Option<String>,
    pub rows: Vec<Row>,
    /// Which row has the selection.
    pub row: usize,
    /// Rows scrolled past the top of the pane.
    pub scroll: usize,
}

impl HomeState {
    /// Step down a line within a block of links, or on to the next row
    /// when there is no line left below.
    pub fn down(&mut self, visible: usize, width: u16) {
        if !self.step_within(true, width) {
            self.row_down(visible);
        }
    }

    /// As [`down`], upwards.
    pub fn up(&mut self, visible: usize, width: u16) {
        if !self.step_within(false, width) {
            self.row_up(visible);
        }
    }

    /// Move a line inside a block of links. Returns whether it moved —
    /// false means the selection is already at that edge of the block,
    /// or the row is not one, and the caller should leave the row instead.
    fn step_within(&mut self, down: bool, width: u16) -> bool {
        match self.current_row_mut() {
            Some(row) if row.kind == crate::browse::RowKind::Links => {
                step_within_links(row, down, width)
            }
            _ => false,
        }
    }

    pub fn row_down(&mut self, visible: usize) {
        self.step_row(true, visible);
    }

    pub fn row_up(&mut self, visible: usize) {
        self.step_row(false, visible);
    }

    /// Move to the next or previous row and pull `scroll` just far enough
    /// that it is drawn.
    ///
    /// Nothing ever wrote `scroll` before: the renderer read it and the
    /// movement keys did not, so the last rows of the page could not be
    /// reached at all on a short terminal — they were simply never drawn.
    fn step_row(&mut self, down: bool, visible: usize) {
        super::cursor::step(&mut self.row, down, 1, self.rows.len());
        super::cursor::scroll_into_view(&mut self.scroll, self.row, visible);
    }

    /// Scroll to where the selected row is whole in the pane the page is
    /// about to be drawn in, `height` by `width`. The key that moved there
    /// scrolled by the rows drawn before it, and those after may be taller,
    /// or the window smaller since. In a taller one, back up from the blank
    /// under the last row while a row above has the room.
    pub fn settle(&mut self, height: u16, width: u16) {
        let whole_up_to = |page: &Self| page.scroll + rows_to_land_in(height, width, page);
        while self.scroll > 0 {
            self.scroll -= 1;
            if whole_up_to(self) < self.rows.len() {
                self.scroll += 1;
                break;
            }
        }
        // One taller than the pane is drawn from its top.
        while self.row > self.scroll && self.row >= whole_up_to(self) {
            self.scroll += 1;
        }
    }

    /// Take `rows` in place of the page's. A row that was there already
    /// keeps the card it was moved to, wherever that is now, and the
    /// selection stays on its row. Where the one or the other is gone, its
    /// place is kept, or the last when there are fewer now: a page read
    /// again kept a row or a card past its end selected, and enter opened
    /// nothing.
    pub fn replace_rows(&mut self, mut rows: Vec<Row>) {
        // The selection stays on the row it was on, wherever that is now,
        // and the rows scrolled past move with it: a row arriving above it
        // does not slide the page under it. Of two rows of one heading, it
        // stays on the same one.
        if let Some(lit) = self.rows.get(self.row).map(|row| row.heading.clone()) {
            let nth = self.rows[..self.row]
                .iter()
                .filter(|r| r.heading == lit)
                .count();
            let mut same = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.heading == lit);
            if let Some((at, _)) = same.nth(nth) {
                self.scroll = (self.scroll + at).saturating_sub(self.row);
                self.row = at;
            }
        }
        let mut old = std::mem::take(&mut self.rows);
        for row in &mut rows {
            // Taken out as it is matched, so two rows of one heading each
            // find their own.
            let Some(at) = old.iter().position(|r| r.heading == row.heading) else {
                continue;
            };
            let was = old.remove(at);
            let selected = was.lit_among(&row.cards).unwrap_or(was.state.selected);
            row.state.selected = selected.min(row.cards.len().saturating_sub(1));
            row.state.offset = was.state.offset.min(row.state.selected);
        }
        self.rows = rows;
        self.row = self.row.min(self.rows.len().saturating_sub(1));
        self.scroll = self.scroll.min(self.row);
    }

    /// The carousel the user is currently moving through.
    pub fn current_row_mut(&mut self) -> Option<&mut Row> {
        self.rows.get_mut(self.row)
    }

    pub fn current_row(&self) -> Option<&Row> {
        self.rows.get(self.row)
    }
}

/// Where a row the app adds goes when the page has no new releases to
/// follow: after the service's first row.
const ADDED_PLACE: usize = 1;

/// The home page's rows: the service's, with the rows the app adds among
/// them, the new releases and then the editors' picks, each unless the
/// service has a row of its own that opens the same page. The new
/// releases go after the service's first row, the picks after the new
/// releases, or there.
pub fn compose(mut rows: Vec<HomeRow>, added: [Option<HomeRow>; 2]) -> Vec<HomeRow> {
    for row in added.into_iter().flatten() {
        if rows.iter().any(|held| held.more == row.more) {
            continue;
        }
        let releases = rows
            .iter()
            .position(|held| held.more == Some(More::Releases));
        let at = releases.map_or(ADDED_PLACE, |at| at + 1);
        rows.insert(at.min(rows.len()), row);
    }
    rows
}

/// Up or down a line in a wrapped block of links. False at the block's
/// edge, where the row is left instead.
fn step_within_links(row: &mut Row, down: bool, width: u16) -> bool {
    let titles = row.cards.iter().map(|c| c.title.as_str());
    let across = carousel::pill_across(titles, row.state.selected, down, width);
    if let Some(at) = across {
        row.state.selected = at;
    }
    across.is_some()
}

/// Rows above the first row: two for a page's own heading, as the renderer
/// draws it. Counted from the page itself, so the keys and the scrollbar
/// cannot assume a header the page has not got.
fn header_height_of(state: &HomeState) -> u16 {
    2 * u16::from(state.heading.is_some())
}

/// How many of `rows` the renderer will draw in `height`, at `width`.
///
/// Counted the same way the renderer lays them out — a block of links is
/// shorter than a carousel and wraps on a narrow pane, so dividing by one
/// row height put the selection on rows that were never drawn.
pub fn visible_rows_of(height: u16, width: u16, state: &HomeState) -> usize {
    let body = height.saturating_sub(header_height_of(state));
    // The last row may be cut off by the pane's edge and still counts —
    // it is drawn, so the keys must be able to reach it.
    visible_and_cut(body, width, state).0
}

/// Where each row from the scroll lands in `body` rows: its index, its top,
/// and the rows it is drawn in, the last cut by the pane's edge.
///
/// The renderer draws from this and the keys count from it, so the two
/// cannot disagree: counting heights apart from the drawing said two rows
/// fitted where one did, and put the selection on rows never drawn.
fn layout(rows: &[Row], scroll: usize, body: u16, width: u16) -> Vec<(usize, u16, u16)> {
    let mut y = 0u16;
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(scroll) {
        if y >= body {
            break;
        }
        let wanted = row_height_of(row, width);
        out.push((i, y, wanted.min(body - y)));
        // The blank line between one row and the next.
        y += wanted + 1;
    }
    out
}

/// How many rows fit in `body`, and whether the last of them is cut off by
/// the pane's edge — which is what stops the selection landing on a
/// half-drawn row: a whole last row needs no scrolling, a cut one does.
fn visible_and_cut(body: u16, width: u16, state: &HomeState) -> (usize, bool) {
    let laid = layout(&state.rows, state.scroll, body, width);
    let cut = laid
        .last()
        .is_some_and(|&(i, _, drawn)| drawn < row_height_of(&state.rows[i], width));
    (laid.len(), cut)
}

/// The rows the selection may land in without scrolling: those drawn, less
/// the last when the pane's edge cuts it. Landing there left the selection
/// half drawn and the page looking stuck; scrolling it up whole is what
/// the web client does.
pub fn rows_to_land_in(height: u16, width: u16, state: &HomeState) -> usize {
    super::cursor::landable(visible_and_cut(
        height.saturating_sub(header_height_of(state)),
        width,
        state,
    ))
}

/// The rows above a page's block of links once it is scrolled to the top,
/// as one taller than the pane is; none with the selection on another row.
pub fn above_links(state: &HomeState) -> Option<u16> {
    let links = state.current_row()?.kind == crate::browse::RowKind::Links;
    links.then(|| header_height_of(state) + carousel::HEADING_ROWS)
}

pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    state: &HomeState,
    focused: bool,
    liked: super::carousel::Liked<'_>,
    mut draw_cover: F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    if area.width == 0 || area.height == 0 {
        return;
    }

    // A column on the right for the scrollbar, so a row's last card does not
    // run under it. Taken whether or not the bar is drawn, or the layout
    // would shift as soon as the page grew past one screen.
    let area = super::scrollbar::reserve(area);

    let mut y = area.y;

    // A page opened from Explore is headed by its own name -- the genre
    // the user pressed enter on. Without it the rows arrived under
    // whatever the nav still highlighted, and a genre page read as though
    // Explore itself had changed.
    if let Some(heading) = state.heading.as_deref() {
        frame.render_widget(
            ratatui::widgets::Paragraph::new(ratatui::text::Line::styled(
                heading.to_string(),
                palette.title(),
            )),
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            },
        );
        y += 2;
    }

    // Each row is a heading plus its items, laid out as the module asked.
    //
    // A row at the bottom of the page shows as much of itself as fits and
    // is cut off by the pane's edge, the way the web client leaves one
    // half-scrolled. Dropping it instead left a band of empty pane, and it
    // is the cut that tells the reader the page carries on. Whatever fits
    // is drawn, down to the heading alone: every view cuts at the edge the
    // same way, and a floor here left a band of pane the others did not.
    let bottom = area.y + area.height;
    let top = y;
    for (i, offset, height) in layout(
        &state.rows,
        state.scroll,
        bottom.saturating_sub(top),
        area.width,
    ) {
        let row = &state.rows[i];
        let y = top + offset;
        let is_focused = focused && i == state.row;

        match row.kind {
            // Page links: pills wrapped over as many lines as they need,
            // headed like any other row. They carry no artwork, so a
            // carousel drew them as empty grey squares -- eight rows of
            // nothing per row of links -- and one line of them cut the
            // rest of Explore's genres behind a "see all".
            crate::browse::RowKind::Links => {
                carousel::render_heading(
                    frame,
                    Rect {
                        x: area.x,
                        y,
                        width: area.width,
                        height: 1,
                    },
                    palette,
                    &row.heading,
                    is_focused,
                    false,
                    false,
                );
                if height > 2 {
                    let cards: Vec<&Card> = row.cards.iter().collect();
                    carousel::render_pills_wrapped(
                        frame,
                        Rect {
                            x: area.x,
                            y: y + 2,
                            width: area.width,
                            height: height - 2,
                        },
                        palette,
                        &cards,
                        is_focused.then_some(row.state.selected),
                    );
                }
            }
            crate::browse::RowKind::Carousel => {
                carousel::render(
                    frame,
                    Rect {
                        x: area.x,
                        y,
                        width: area.width,
                        height,
                    },
                    palette,
                    carousel::Row {
                        heading: &row.heading,
                        cards: &row.cards,
                        state: &row.state,
                        focused: is_focused,
                        always_more: row.more.is_some(),
                        liked,
                    },
                    &mut draw_cover,
                );
            }
        }
    }

    // Beside the rows, below the heading: it does not scroll, so a bar
    // spanning it measures the wrong thing.
    let header = header_height_of(state);
    super::scrollbar::render(
        frame,
        Rect {
            x: area.x,
            y: area.y + header,
            width: area.width,
            height: area.height.saturating_sub(header),
        },
        palette,
        state.rows.len(),
        state.scroll,
        visible_rows_of(area.height, area.width, state),
    );
}

/// How tall a row of each kind wants to be.
///
/// A line of pills is shorter than a strip of covers, so a single height
/// would leave a gap under every block of links.
fn row_height(kind: crate::browse::RowKind) -> u16 {
    // Both are a heading, the blank under it, and the content. The blank is
    // where a selected card's shade reaches, so it can mark the top of the
    // artwork without covering the heading.
    //
    // A carousel used to take one row more than that, which put two blank
    // lines between two carousels — and cost a section on a short terminal. The loop's own gap is
    // the space between rows; the row itself does not carry a second one.
    const HEADING: u16 = carousel::HEADING_ROWS;
    match kind {
        crate::browse::RowKind::Carousel => CARD_HEIGHT + HEADING,
        // One line of pills: the least a block of links takes. The block
        // itself wraps, so `row_height_of` has the real figure.
        crate::browse::RowKind::Links => carousel::PILL_HEIGHT + HEADING,
    }
}

/// How tall this row is at `width`: its kind's height, except a block of
/// links, which wraps and so is as tall as its lines.
fn row_height_of(row: &Row, width: u16) -> u16 {
    match row.kind {
        crate::browse::RowKind::Links => {
            carousel::pill_block_height(&row.cards, width) + carousel::HEADING_ROWS
        }
        kind => row_height(kind),
    }
}

#[cfg(test)]
mod tests {
    use crate::browse::{HomeRow, More, RowKind};

    fn row(heading: &str, more: Option<More>) -> HomeRow {
        HomeRow {
            heading: heading.into(),
            kind: RowKind::Carousel,
            cards: vec![super::Card::new(heading, "")],
            more,
        }
    }

    fn headings(rows: &[HomeRow]) -> Vec<&str> {
        rows.iter().map(|row| row.heading.as_str()).collect()
    }

    #[test]
    fn the_rows_the_app_adds_go_after_the_first_the_picks_after_the_new_releases() {
        let feed = || vec![row("Mixes", None), row("Radio", None)];
        let releases = || Some(row("New releases", Some(More::Releases)));
        let picks = || Some(row("Editors' picks", Some(More::Picks)));
        let both = super::compose(feed(), [releases(), picks()]);
        assert_eq!(
            headings(&both),
            ["Mixes", "New releases", "Editors' picks", "Radio"]
        );
        let alone = super::compose(feed(), [None, picks()]);
        assert_eq!(headings(&alone), ["Mixes", "Editors' picks", "Radio"]);
        // A row of the service's own for a page stands for it, and the
        // picks follow the service's new releases.
        let own = vec![
            row("Mixes", None),
            row("Radio", None),
            row("Out now", Some(More::Releases)),
        ];
        let followed = super::compose(own, [releases(), picks()]);
        assert_eq!(
            headings(&followed),
            ["Mixes", "Radio", "Out now", "Editors' picks"]
        );
        let short = super::compose(vec![row("Mixes", None)], [None, picks()]);
        assert_eq!(headings(&short), ["Mixes", "Editors' picks"]);
        let none = super::compose(Vec::new(), [releases(), picks()]);
        assert_eq!(headings(&none), ["New releases", "Editors' picks"]);
    }

    #[test]
    fn rows_read_again_keep_the_selection_on_the_row_it_was_on() {
        let rows =
            |names: &[&str]| super::super::home_rows(names.iter().map(|n| row(n, None)).collect());
        let mut state = super::HomeState::default();
        state.replace_rows(rows(&["A", "B", "C"]));
        (state.row, state.scroll) = (2, 1);
        // A row arriving above it moves it down, and the rows scrolled past
        // with it, so the pane shows what it showed.
        state.replace_rows(rows(&["A", "New", "B", "C"]));
        assert_eq!((state.row, state.scroll), (3, 2));
        // Gone, its place is kept, within the rows left.
        state.replace_rows(rows(&["A", "B"]));
        assert_eq!((state.row, state.scroll), (1, 1));
        // Of two rows of one heading, the one it was on.
        state.replace_rows(rows(&["A", "B", "A"]));
        (state.row, state.scroll) = (2, 0);
        state.replace_rows(rows(&["New", "A", "B", "A"]));
        assert_eq!(state.row, 3);
    }

    #[test]
    fn a_row_read_again_finds_a_song_by_its_id_and_the_second_of_two_and_stays_at_its_start() {
        let row = |songs: &[(&str, u64)]| {
            let card = |&(id, plays): &(&str, u64)| {
                let track = crate::domain::Track {
                    id: id.into(),
                    plays: Some(plays),
                    ..crate::domain::Track::sample(id, "", std::time::Duration::ZERO)
                };
                Card {
                    target: Some(carousel::Target::Track(Box::new(track))),
                    ..Card::new(id, "")
                }
            };
            let cards = songs.iter().map(card).collect();
            let row = row("Listen again", None);
            super::super::home_rows(vec![HomeRow { cards, ..row }])
        };
        let selected = |was: &[(&str, u64)], at, now: &[(&str, u64)]| {
            let mut state = HomeState::default();
            state.replace_rows(row(was));
            state.rows[0].state.selected = at;
            state.replace_rows(row(now));
            state.rows[0].state.selected
        };
        // Played since, a song comes first with one more play to its count.
        let first = [("c", 2), ("a", 1), ("b", 1)];
        let played = selected(&[("a", 1), ("b", 1), ("c", 1)], 2, &first);
        // Left on that one, the row goes on to show the next one played.
        let start = selected(&first, 0, &[("b", 2), ("c", 2), ("a", 1)]);
        // In a row that is as it was, the second of two is that one still.
        let twice = [("c", 2), ("a", 1), ("c", 2)];
        let second = selected(&twice, 2, &twice);
        assert_eq!([played, start, second], [0, 0, 2]);
    }

    /// No favourites, nothing playing — what most of these tests want.
    #[test]
    fn the_last_row_is_cut_at_the_pane_rather_than_dropped() {
        // The page used to drop a row that did not fit whole, which left a
        // band of empty pane below the last one drawn. The cut is what says
        // the page carries on — and now that a cover can be cut rather than
        // shrunk, the row at the bottom shows as much of itself as fits.
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        use std::cell::RefCell;

        let cards: Vec<Card> = (0..6)
            .map(|i| {
                let mut c = Card::new(format!("T{i}"), "artist");
                c.cover_url = Some("http://x".into());
                c
            })
            .collect();
        let mut state = HomeState::default();
        state.rows = (0..8)
            .map(|i| Row {
                more: None,
                heading: format!("Row {i}"),
                kind: crate::browse::RowKind::Carousel,
                cards: cards.clone(),
                state: CarouselState::default(),
            })
            .collect();

        // A height whose last row lands part-way through its covers.
        let heights = RefCell::new(Vec::<u16>::new());
        let mut term = Terminal::new(TestBackend::new(100, 60)).unwrap();
        term.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 100, 48),
                &Palette::detect(),
                &state,
                true,
                &carousel::nobody,
                |_f, area, _url, _shape| {
                    heights.borrow_mut().push(area.height);
                    true
                },
            );
        })
        .unwrap();

        let hs = heights.borrow();
        assert!(
            hs.iter().any(|&h| h > 0 && h < carousel::COVER_HEIGHT),
            "no row was cut at the pane's edge; heights were {hs:?}"
        );
        assert!(
            hs.iter().all(|&h| h >= 2),
            "a row was drawn too short to read as artwork: {hs:?}"
        );
    }
    use super::*;

    fn home_with_rows(n: usize) -> HomeState {
        HomeState {
            rows: (0..n)
                .map(|i| Row {
                    more: None,
                    kind: crate::browse::RowKind::Carousel,
                    heading: format!("Row {i}"),
                    cards: vec![carousel::Card::new("Card", "Artist")],
                    state: carousel::CarouselState::default(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn page_links_are_pills_wrapped_rather_than_empty_covers() {
        // Explore's genres carry no artwork: their `imageId` is a name like
        // "hiphop", not a uuid, and nothing is served for it. Drawn as
        // covers they were a row of empty grey squares eight rows tall.
        // Pills, then -- and every service's Explore is one row of them, so
        // they wrap rather than hiding the rest behind a "see all".
        let mut home = home_with_rows(1);
        home.rows[0].kind = crate::browse::RowKind::Links;
        home.rows[0].heading = "Genres".into();
        home.rows[0].cards = ["Hip-Hop", "Pop", "Jazz", "Classical", "Electronic", "Metal"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();

        let buf = crate::shell::geometry::draw(40, 12, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);

        for title in ["Hip-Hop", "Pop", "Jazz", "Classical", "Electronic", "Metal"] {
            assert!(text.contains(title), "{title} is drawn, not cut:\n{text}");
        }
        let with_titles = text
            .lines()
            .filter(|l| l.contains("Hip-Hop") || l.contains("Metal"))
            .count();
        assert_eq!(
            with_titles, 2,
            "forty columns: the six wrap onto more than one line:\n{text}"
        );
        assert!(
            !text.contains("See all"),
            "nothing is cut, so nothing offers more:\n{text}"
        );

        // And the row is as tall as its lines, no more: three short titles
        // fit one line on a wide pane, and take two on a narrow one.
        let mut row = home_with_rows(1).rows.remove(0);
        row.kind = crate::browse::RowKind::Links;
        row.cards = ["Hip-Hop", "Pop", "Jazz"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();
        assert_eq!(
            row_height_of(&row, 100),
            carousel::PILL_HEIGHT + 2,
            "a row of links that fits is its heading and one line"
        );
        assert_eq!(
            row_height_of(&row, 20),
            2 * carousel::PILL_HEIGHT + 1 + 2,
            "two lines and the gap"
        );
        assert!(
            row_height_of(&row, 100) < row_height(crate::browse::RowKind::Carousel),
            "and shorter than a row of covers"
        );
    }

    #[test]
    fn down_and_up_walk_the_lines_of_a_wrapped_block_of_links() {
        // In a block of links, j goes to the pill under the one selected,
        // not straight to the next row; k the same upwards; and at the
        // block's edge the row is left as any other.
        let mut home = home_with_rows(2);
        home.rows[0].kind = crate::browse::RowKind::Links;
        home.rows[0].cards = ["Hip-Hop", "Pop", "Jazz", "Classical", "Electronic", "Metal"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();
        let width = 30;
        let laid =
            carousel::pill_layout(home.rows[0].cards.iter().map(|c| c.title.as_str()), width);
        assert!(
            laid.last().is_some_and(|&(line, _, _)| line >= 1),
            "they wrap at thirty: {laid:?}"
        );

        home.down(5, width);
        assert_eq!(home.row, 0, "still in the block");
        let (line, _, _) = laid[home.rows[0].state.selected];
        assert_eq!(line, 1, "on the line below");

        home.up(5, width);
        assert_eq!(
            (home.row, home.rows[0].state.selected),
            (0, 0),
            "back to the first pill"
        );

        home.up(5, width);
        assert_eq!(home.row, 0, "the top of the page is the top");
        let last_line = laid.last().map(|&(l, _, _)| l).unwrap_or(0);
        for _ in 0..=last_line {
            home.down(5, width);
        }
        assert_eq!(home.row, 1, "past the last line, the next row");
    }

    #[test]
    fn a_block_of_links_taller_than_the_pane_scrolls_to_the_one_selected() {
        let palette = crate::shell::theme::Palette::detect();
        let block = |selected| {
            let mut home = home_with_rows(1);
            home.rows[0].kind = crate::browse::RowKind::Links;
            home.rows[0].cards = (0..40)
                .map(|n| carousel::Card::new(format!("Genre {n:02}"), ""))
                .collect();
            home.rows[0].state.selected = selected;
            crate::shell::geometry::draw(52, 18, move |f, area, p| {
                render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                    false
                })
            })
        };
        // The bar runs beside the links, under their heading.
        for (selected, bar) in [(0, 2), (39, 17)] {
            let buf = block(selected);
            let text = crate::shell::geometry::text(&buf);
            let title = format!("Genre {selected:02}");
            let link = crate::shell::geometry::find(&buf, &title)
                .unwrap_or_else(|| panic!("{title} is drawn:\n{text}"));
            assert_eq!(buf[(link.start, link.row)].bg, palette.selection, "{title}");
            assert_eq!(buf[(51, bar)].symbol(), "\u{2588}", "{title}:\n{text}");
        }
    }

    #[test]
    fn pills_wrap_by_the_width_of_their_titles() {
        // Pills are as wide as their titles, so where a line breaks depends
        // on the titles rather than on a fixed card width.
        let short: Vec<carousel::Card> = ["A", "B", "C", "D"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();
        let long: Vec<carousel::Card> = ["Reggae / Dancehall", "Dance & Electronic"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();

        assert_eq!(
            carousel::pill_block_height(&short, 40),
            1,
            "four short ones share a line"
        );
        assert_eq!(
            carousel::pill_block_height(&long, 40),
            3,
            "two long ones take two, and the gap"
        );
        assert_eq!(
            carousel::pill_block_height(&short, 1),
            7,
            "a pane too narrow for any puts one on each line, clipped, rather than dropping them"
        );
        assert_eq!(
            carousel::pill_block_height(&[], 40),
            1,
            "nothing still takes a line"
        );
    }

    #[test]
    fn a_row_offers_to_show_the_rest_only_when_there_is_a_rest() {
        // A row whose cards all fit points at a key that would show the
        // same cards again, so the hint appears only when something is off
        // the edge.
        let mut home = home_with_rows(2);
        // More than a carousel's width.
        home.rows[0].cards = (0..20)
            .map(|i| carousel::Card::new(format!("Track {i}"), "Artist"))
            .collect();
        home.rows[1].cards = (0..20)
            .map(|i| carousel::Card::new(format!("Card {i}"), "Artist"))
            .collect();
        let buf = crate::shell::geometry::draw(80, 40, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);
        assert_eq!(
            text.matches("See all").count(),
            2,
            "both rows overflow:\n{text}"
        );

        // And with rows that fit, neither offers it.
        let mut home = home_with_rows(2);
        home.rows[0].cards = vec![carousel::Card::new("Track", "Artist")];
        home.rows[1].cards = vec![carousel::Card::new("Card", "Artist")];
        let buf = crate::shell::geometry::draw(80, 40, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);
        assert_eq!(
            text.matches("See all").count(),
            0,
            "nothing is behind the edge, so nothing offers to show it:\n{text}"
        );
    }

    #[test]
    fn a_page_scrolled_down_stays_where_it_is_when_drawn_again() {
        let mut home = home_with_rows(10);
        (home.row, home.scroll) = (5, 5);
        home.settle(40, 80);
        assert_eq!(home.scroll, 5);
    }

    #[test]
    fn a_row_the_service_has_more_of_offers_see_all_even_when_its_cards_fit() {
        let mut home = home_with_rows(3);
        home.rows[0].more = Some(More::Shelf("s1".into()));
        home.rows[1].cards = vec![carousel::Card::new("Card", "Artist"); 9];
        let buf = crate::shell::geometry::draw(80, 45, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);
        let offering: Vec<&str> = text.lines().filter(|l| l.contains("See all")).collect();
        let [linked, cut] = offering[..] else {
            panic!("the first two:\n{text}");
        };
        // The arrows are for a row that scrolls.
        assert!(
            linked.contains("Row 0") && !linked.contains("‹ ›"),
            "{linked}"
        );
        assert!(cut.contains("Row 1") && cut.contains("‹ ›"), "{cut}");
    }

    #[test]
    fn one_blank_line_between_every_pair_of_rows() {
        // Whatever the kinds, one clear line parts two rows: a row that
        // counted a gap under its last line left two.
        for kinds in [
            [
                crate::browse::RowKind::Carousel,
                crate::browse::RowKind::Carousel,
            ],
            [
                crate::browse::RowKind::Carousel,
                crate::browse::RowKind::Links,
            ],
            [
                crate::browse::RowKind::Links,
                crate::browse::RowKind::Carousel,
            ],
            [crate::browse::RowKind::Links, crate::browse::RowKind::Links],
        ] {
            let mut state = HomeState::default();
            for (i, kind) in kinds.iter().enumerate() {
                state.rows.push(Row {
                    more: None,
                    heading: format!("Row {i}"),
                    kind: *kind,
                    cards: (0..9)
                        .map(|c| {
                            let mut card = Card::new(format!("R{i}C{c}"), "artist");
                            // A cover, so the artwork rows are painted and
                            // "blank" means blank rather than "no picture";
                            // a year, so the card's third line is written.
                            card.cover_url = Some("http://x".into());
                            card.detail = "2001".into();
                            card
                        })
                        .collect(),
                    state: CarouselState::default(),
                });
            }
            let buf = crate::shell::geometry::draw(120, 60, move |f, area, p| {
                // `false`, so the placeholder is painted: an image
                // protocol writes nothing a test buffer can see, and every
                // artwork row would read as blank.
                render(
                    f,
                    area,
                    p,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            });
            let a = crate::shell::geometry::find(&buf, "Row 0")
                .expect("first")
                .row;
            let b = crate::shell::geometry::find(&buf, "Row 1")
                .expect("second")
                .row;

            // Counting up from the second heading: exactly one clear line
            // before the first row's content starts again.
            let clear = |y: u16| {
                (0..120u16).all(|x| {
                    let c = &buf[(x, y)];
                    c.symbol().trim().is_empty() && c.bg == ratatui::style::Color::Reset
                })
            };
            assert!(
                clear(b - 1),
                "{kinds:?}: a clear line above the next heading"
            );
            assert!(
                !clear(b - 2),
                "{kinds:?}: and only one — row {} is blank too",
                b - 2
            );
            let _ = a;
        }
    }

    #[test]
    fn a_selected_cards_shade_never_reaches_the_next_rows_heading() {
        // The rows sit one line closer together than they did. What that
        // must not cost is the clear line under a selected card: its shade
        // touching the heading below would read as one band across two
        // rows.
        let palette = crate::shell::theme::Palette::detect();
        let mut home = home_with_rows(3);
        home.row = 0;
        let buf = crate::shell::geometry::draw(60, 60, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });

        // The heading of the row under the selected one.
        let next = crate::shell::geometry::find(&buf, "Row 1").expect("the next heading");
        let shaded_on_that_row = (0..60u16)
            .filter(|x| buf[(*x, next.row)].bg == palette.selection)
            .count();
        assert_eq!(
            shaded_on_that_row, 0,
            "the shade stops short of the next row's heading"
        );
        // And the line above it is clear too, or the band would touch.
        let above = next.row.saturating_sub(1);
        let shaded_above = (0..60u16)
            .filter(|x| buf[(*x, above)].bg == palette.selection)
            .count();
        assert_eq!(shaded_above, 0, "with a clear line between them");
    }

    #[test]
    fn a_selected_cards_shade_is_even_on_all_four_sides() {
        // A row of margin above and below, a column either side. It reached
        // up but not down, so the band sat heavier at the bottom.
        let palette = crate::shell::theme::Palette::detect();
        let mut home = home_with_rows(2);
        home.row = 1;
        home.rows[1].cards = vec![carousel::Card {
            detail: "2001".into(),
            ..carousel::Card::new("Card A", "Artist")
        }];
        let buf = crate::shell::geometry::draw(60, 40, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });

        // Only the selected row's band: a cover placeholder is the same
        // colour, so the rows either side would be counted too. The window
        // is the card itself and a row of margin, no wider — with the rows
        // now one line closer together, a wider one reaches the next row.
        let title = crate::shell::geometry::find(&buf, "Card A").expect("the card");
        let shaded: Vec<(u16, u16)> = (title.row.saturating_sub(carousel::CARD_HEIGHT)
            ..(title.row + 3))
            .flat_map(|y| (0..60).map(move |x| (x, y)))
            .filter(|(x, y)| buf[(*x, *y)].bg == palette.selection)
            .collect();
        assert!(!shaded.is_empty(), "the card is shaded");

        let top = shaded.iter().map(|(_, y)| *y).min().unwrap();
        let bottom = shaded.iter().map(|(_, y)| *y).max().unwrap();
        let left = shaded.iter().map(|(x, _)| *x).min().unwrap();
        let right = shaded.iter().map(|(x, _)| *x).max().unwrap();

        // The card itself: its cover is CARD_HEIGHT tall and card_width()
        // wide, and the band is a row and a column past it either way.
        // No margin above or below: a terminal cell is about 19x30 pixels,
        // so a row of margin is far thicker than the column beside it, and
        // the grid has no half rows to split the difference with.
        assert_eq!(
            bottom - top + 1,
            carousel::CARD_HEIGHT,
            "the band is the card's own height"
        );
        assert_eq!(
            right - left + 1,
            carousel::card_width() + 2,
            "and a column either side, which is the closer match to none \
             above than a whole row would be"
        );
    }

    #[test]
    fn a_selected_cards_shade_clears_its_rows_heading() {
        // The shade reaches a row above the cover so the card is marked all
        // round; the row leaves a blank line under its heading for exactly
        // that, and without it the shade landed on the heading.
        let palette = crate::shell::theme::Palette::detect();
        let mut home = home_with_rows(2);
        home.row = 1;
        home.rows[1].cards = vec![carousel::Card {
            detail: "2001".into(),
            ..carousel::Card::new("Card A", "Artist")
        }];
        let buf = crate::shell::geometry::draw(40, 32, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });

        let heading = crate::shell::geometry::find(&buf, "Row 1").expect("the heading");
        let title = crate::shell::geometry::find(&buf, "Card A").expect("the card");
        assert_ne!(
            buf[(heading.start, heading.row)].bg,
            palette.selection,
            "the heading is left alone\n{}",
            crate::shell::geometry::text(&buf)
        );
        assert_ne!(
            buf[(title.start, heading.row + 1)].bg,
            palette.selection,
            "the blank line under the heading stays clear too"
        );
        // The card's own title row, which is the shade's colour rather than
        // the artwork's: the cover's rows carry a placeholder, or real
        // pixels, over the shade. That showed once the greys stopped
        // rounding together -- in 256 colours they are one index apart.
        assert_eq!(
            buf[(title.start, title.row)].bg,
            palette.selection,
            "and the card itself is shaded\n{}",
            crate::shell::geometry::text(&buf)
        );
    }

    #[test]
    fn the_last_row_drawn_shows_its_heading() {
        // From the report: on a 61-line terminal the home page's last row
        // showed nothing at all, not even its heading, because the floor
        // for a part-drawn row was too high. Whichever row the height puts
        // at the bottom, it names itself.
        // Rebuilt per height, since a Row is not Clone.
        fn the_page() -> HomeState {
            let mut state = HomeState::default();
            for (heading, kind) in [
                ("The Hits", crate::browse::RowKind::Carousel),
                ("New Tracks", crate::browse::RowKind::Links),
                ("New Albums", crate::browse::RowKind::Carousel),
                ("Spotlighted Uploads", crate::browse::RowKind::Links),
                ("From our editors", crate::browse::RowKind::Carousel),
            ] {
                state.rows.push(Row {
                    more: None,
                    heading: heading.into(),
                    kind,
                    cards: (0..9)
                        .map(|i| Card::new(format!("{heading} {i}"), "artist"))
                        .collect(),
                    state: CarouselState::default(),
                });
            }
            state
        }

        // Every height that draws more than one row: the last of them must
        // carry its heading, whichever it turns out to be.
        for height in 30..60u16 {
            let state = the_page();
            let n = visible_rows_of(height, 199, &state);
            if n < 2 {
                continue;
            }
            let last = state.rows[n - 1].heading.clone();
            let buf = crate::shell::geometry::draw(199, height, move |f, area, p| {
                render(
                    f,
                    area,
                    p,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            });
            let text = crate::shell::geometry::text(&buf);
            assert!(
                text.contains(&last),
                "at height {height}: the last of {n} rows, {last:?}, drew no heading:\n{text}"
            );
        }
    }

    #[test]
    fn a_row_with_only_its_heading_left_still_shows_it() {
        // The pane's edge cuts the page the way a browser's does: whatever
        // is left is drawn, down to a heading alone. A floor here ended the
        // page in a band of empty pane that no other view had.
        let home = home_with_rows(6);
        let full = row_height(crate::browse::RowKind::Carousel);

        // Room for one whole row and one line of the next: its heading.
        let height = header_height_of(&home) + full + 1 + 1;
        let buf = crate::shell::geometry::draw(60, height, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);

        assert!(
            text.contains("Row 0"),
            "the row that fits is drawn:\n{text}"
        );
        assert!(
            text.contains("Row 1"),
            "and the next shows its heading at the fold:\n{text}"
        );
    }

    #[test]
    fn the_count_matches_what_is_drawn_for_rows_of_different_heights() {
        // A block of links is not as tall as a carousel, so dividing the
        // pane by one row height put the selection on rows never drawn.
        let mut home = home_with_rows(4);
        home.rows[1].kind = crate::browse::RowKind::Links;

        for height in 12..50u16 {
            let n = visible_rows_of(height, 80, &home);
            let mut state = home_with_rows(4);
            state.rows[1].kind = crate::browse::RowKind::Links;
            let buf = crate::shell::geometry::draw(80, height, move |f, area, p| {
                render(
                    f,
                    area,
                    p,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            });
            let text = crate::shell::geometry::text(&buf);
            let drawn = (0..4)
                .filter(|i| text.contains(&format!("Row {i}")))
                .count();
            assert_eq!(
                drawn, n,
                "at height {height}: drew {drawn}, the count said {n}\n{text}"
            );
        }
    }

    #[test]
    fn links_are_counted_from_where_they_are_drawn() {
        let mut home = home_with_rows(1);
        assert_eq!(above_links(&home), None, "a row of covers");
        home.rows[0].kind = crate::browse::RowKind::Links;
        for heading in [None, Some("Moods".to_string())] {
            home.heading = heading;
            let buf = crate::shell::geometry::draw(80, 24, |f, area, p| {
                render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                    false
                })
            });
            let link = crate::shell::geometry::find(&buf, "Card").expect("drawn");
            assert_eq!(above_links(&home), Some(link.row), "{:?}", home.heading);
        }
        home.rows.extend(home_with_rows(1).rows);
        home.row = 1;
        assert_eq!(above_links(&home), None, "on the row of covers under them");
    }

    #[test]
    fn a_carousel_row_moves_a_whole_row_at_a_time() {
        let mut home = home_with_rows(3);
        home.down(10, 80);
        assert_eq!(home.row, 1, "one row, not one card");
    }

    #[test]
    fn the_last_row_can_be_reached_on_a_short_pane() {
        // `scroll` was read by the renderer and written by nothing, so rows
        // past the fold were never drawn and never reachable — the bottom
        // row of the page was invisible on any terminal too short for it.
        let mut home = home_with_rows(5);
        let visible = rows_to_land_in(30, 80, &home);
        assert!(
            visible < 5,
            "the pane is too short for every row: {visible}"
        );

        for _ in 0..4 {
            home.row_down(visible);
        }
        assert_eq!(home.row, 4, "the selection reached the last row");
        assert!(
            home.row < home.scroll + visible,
            "row {} is past the last drawn row (scroll {}, {visible} visible)",
            home.row,
            home.scroll,
        );
    }

    #[test]
    fn scrolling_back_up_brings_the_first_row_with_it() {
        let mut home = home_with_rows(6);
        let visible = rows_to_land_in(30, 80, &home);
        for _ in 0..5 {
            home.row_down(visible);
        }
        assert!(home.scroll > 0, "the page scrolled");

        for _ in 0..5 {
            home.row_up(visible);
        }
        assert_eq!(home.row, 0);
        assert_eq!(home.scroll, 0, "and the page came back to the top");
    }

    #[test]
    fn a_page_that_fits_never_scrolls() {
        let mut home = home_with_rows(2);
        let visible = rows_to_land_in(60, 80, &home);
        assert!(visible >= 2);
        for _ in 0..2 {
            home.row_down(visible);
        }
        assert_eq!(home.scroll, 0, "nothing to scroll past");
    }
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn sample() -> HomeState {
        HomeState {
            heading: None,
            rows: vec![
                Row {
                    more: None,
                    kind: crate::browse::RowKind::Carousel,
                    heading: "New albums for you".into(),
                    cards: (0..8)
                        .map(|i| Card::new(format!("Album {i}"), "Artist"))
                        .collect(),
                    state: CarouselState::default(),
                },
                Row {
                    more: None,
                    kind: crate::browse::RowKind::Carousel,
                    heading: "Mixes made for you".into(),
                    cards: (0..6)
                        .map(|i| Card::new(format!("My Mix {i}"), "Various"))
                        .collect(),
                    state: CarouselState::default(),
                },
            ],
            row: 0,
            scroll: 0,
        }
    }

    fn flatten(t: &Terminal<TestBackend>) -> String {
        let b = t.backend().buffer().clone();
        (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| b[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_page_shows_its_row_headings_and_their_cards() {
        let palette = Palette::detect();
        let state = sample();
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    &state,
                    true,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            })
            .unwrap();

        let text = flatten(&terminal);
        assert!(
            text.contains("New albums for you"),
            "first row heading missing:\n{text}"
        );
        assert!(text.contains("Album 0"), "carousel cards missing:\n{text}");
    }

    #[test]
    fn row_selection_clamps() {
        let mut s = sample();
        // A pane tall enough for both rows, so this tests the clamp and not
        // the scrolling.
        let visible = 4;
        for _ in 0..10 {
            s.row_down(visible);
        }
        assert_eq!(s.row, 1, "two rows, so index stops at 1");
        for _ in 0..10 {
            s.row_up(visible);
        }
        assert_eq!(s.row, 0);
    }

    #[test]
    fn a_short_pane_drops_what_does_not_fit_rather_than_panicking() {
        let palette = Palette::detect();
        let state = sample();
        let mut terminal = Terminal::new(TestBackend::new(60, 6)).unwrap();
        terminal
            .draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    &state,
                    true,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            })
            .unwrap();
    }

    #[test]
    fn a_one_cell_pane_does_not_panic() {
        let palette = Palette::detect();
        let state = sample();
        let mut terminal = Terminal::new(TestBackend::new(1, 1)).unwrap();
        terminal
            .draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            })
            .unwrap();
    }
}
