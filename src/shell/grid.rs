//! A wrapping grid of cover cards: the Playlists, Albums and Profils views.
//!
//! All three are the same picture — a heading, a filter box, then rows of
//! cards that wrap at the pane's width. What differs is the card: playlists
//! carry a track count, albums a year, artists a round avatar and no
//! subtitle. So the grid takes [`Item`]s, each of which knows the card it
//! is drawn as, and makes the cards of those on screen alone: a library
//! holds thousands, and is drawn many times a second.
//!
//! Cards are drawn by `carousel::render_card`, the same routine the home
//! rows use, so a change to how a card looks lands everywhere at once.

use ratatui::layout::Rect;
use ratatui::Frame;

use super::carousel::{self, card_height, card_width, render_card, Card, Target};
use super::theme::Palette;
use crate::domain::Track;
use crate::library::{Album, Artist, Folder, Playlist, Release};

/// The gutter between columns, matching the carousel's.
const GAP: u16 = 3;
/// Blank rows between one row of cards and the next.
const ROW_GAP: u16 = 1;

/// What a grid lists, as the app holds it. A card is made of one only as it
/// is drawn or acted on.
#[derive(Clone)]
pub enum Item<'a> {
    /// A card of a row opened whole, as the page gave it.
    Card(&'a Card),
    /// A folder, and the playlists in it, however deep.
    Folder(&'a Folder, Vec<&'a Playlist>),
    /// A record of the library, and whether it is pinned.
    Album(&'a Album, bool),
    Artist(&'a Artist, bool),
    Playlist(&'a Playlist, bool),
    Station(&'a music::RadioStation),
    Release(&'a Release),
}

impl Item<'_> {
    /// The card it is drawn as, and the keys act on.
    pub fn card(&self) -> Card {
        let (card, pinned) = match self {
            Item::Card(card) => return Card::clone(card),
            Item::Folder(folder, inside) => (carousel::folder_card(folder, inside), false),
            Item::Album(album, pinned) => (carousel::album_card(album), *pinned),
            Item::Artist(artist, pinned) => (carousel::artist_card(artist), *pinned),
            Item::Playlist(playlist, pinned) => (carousel::playlist_card(playlist), *pinned),
            Item::Station(station) => (carousel::station_card(station), false),
            Item::Release(release) => (carousel::release_card(release), false),
        };
        Card { pinned, ..card }
    }

    /// The same as a row of the list `v` shows, which holds albums, or
    /// folders and playlists.
    pub fn row(&self) -> Track {
        let (row, pinned) = match self {
            Item::Album(album, pinned) => (carousel::album_row(album), *pinned),
            Item::Playlist(playlist, pinned) => (carousel::playlist_row(playlist), *pinned),
            _ => (carousel::folder_row(&self.card()), false),
        };
        let title = carousel::pinned_title(&row.title, pinned);
        Track { title, ..row }
    }
}

/// The cards of `items` when all of them, and at least one, are page links
/// rather than things with artwork.
///
/// Explore's genres, moods and decades carry no image of any kind, so drawn
/// as covers they are a grid of empty grey squares. Read off the target
/// rather than off a missing cover: an album whose artwork failed to load
/// is still an album, and gets its placeholder.
pub fn links<'a>(items: &[Item<'a>]) -> Option<Vec<&'a Card>> {
    let link = |item: &Item<'a>| match *item {
        Item::Card(card) if matches!(card.target, Some(Target::Page(_))) => Some(card),
        _ => None,
    };
    let links: Option<Vec<_>> = items.iter().map(link).collect();
    links.filter(|links| !links.is_empty())
}

#[derive(Debug, Default, Clone)]
pub struct GridState {
    pub selected: usize,
    /// First visible row of cards, in card-rows not terminal rows.
    pub offset: usize,
    /// What the user has typed into the filter box.
    pub filter: String,
    /// What the card selected pointed at as the list emptied, for
    /// [`Self::follow`] to find again.
    away: Option<Target>,
}

/// How many cards fit across `width`.
pub fn columns(width: u16) -> usize {
    if width < card_width() {
        return 0;
    }
    // n cards need n*card_width() + (n-1)*GAP columns.
    (((width + GAP) / (card_width() + GAP)) as usize).max(1)
}

/// Rows above the cards: the heading, a blank, the filter box, a blank.
///
/// Shared with the shell, which has to agree with the renderer about how
/// many cards are on screen — when they disagreed the keys reached cards
/// that were never drawn.
pub fn header_rows_with(chrome: Chrome) -> u16 {
    match chrome {
        Chrome::Bare => 0,
        Chrome::Full => super::inputbox::HEADED_ROWS,
    }
}

/// How a grid draws its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Cards with this many lines of text under the cover: 2 for albums, 3
    /// for playlists, 1 for profiles. Fixed per view so rows line up.
    Cards(u16),
    /// The rows every track list draws, a record to a row: a long
    /// collection read at a glance rather than by its covers.
    List,
}

/// The card grid a section draws: its columns, and the rows the selection
/// may land in.
pub fn geometry_with(width: u16, height: u16, shape: Shape, chrome: Chrome) -> (usize, usize) {
    let body = height.saturating_sub(header_rows_with(chrome));
    let Shape::Cards(lines) = shape else {
        let rows = super::tracklist::visible_rows_of(body, None, super::tracklist::Chrome::Bare);
        return (1, rows);
    };
    // Beside the scrollbar's column, which the renderer holds back before
    // it counts: measured against the whole pane the keys counted one
    // column more at the widths where one more just fit, and each press
    // of j moved the selection down a row and along by one.
    let width = width.saturating_sub(super::scrollbar::WIDTH);
    (columns(width), rows_to_land_in(body, lines))
}

/// The rows the selection may land in without scrolling: those drawn, less
/// the one cut at the fold. Landing on that one scrolls it up whole.
pub fn rows_to_land_in(height: u16, lines: u16) -> usize {
    super::cursor::landable(super::cursor::fit(height, card_height(lines), ROW_GAP))
}

/// How many rows of cards fit in `height`, given cards `lines` tall.
pub fn rows(height: u16, lines: u16) -> usize {
    super::cursor::fit(height, card_height(lines), ROW_GAP).0
}

impl GridState {
    /// Move one card along, or a whole row down or up — which is what `j`
    /// does in a grid: one card at a time down a 6-wide grid would take six
    /// presses per line. `rows` is what [`rows_to_land_in`] says, so the
    /// row at the fold is scrolled up whole rather than landed on.
    pub fn step(&mut self, down: bool, by_row: bool, len: usize, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let by = if by_row { cols } else { 1 };
        super::cursor::step(&mut self.selected, down, by, len);
        super::cursor::scroll_into_view(&mut self.offset, self.selected / cols, rows);
    }

    /// Whether the selection is on the last row of `len` cards laid out
    /// `cols` to a row; with none, it is.
    pub fn on_last_row(&self, len: usize, cols: usize) -> bool {
        let cols = cols.max(1);
        self.selected / cols >= len.saturating_sub(1) / cols
    }

    pub fn clamp(&mut self, len: usize) {
        super::cursor::clamp(&mut self.selected, &mut self.offset, len);
    }

    /// Stay on the card selected among those listed `before`, wherever it is
    /// among those listed `now`; where it is gone, on its row, within the
    /// cards the filter keeps. When there is none now, as in a list emptied
    /// to be read again, that card is looked for among the next to come.
    pub fn follow(&mut self, before: &[Card], now: &[Card]) {
        self.follow_in([(before, false), (now, false)]);
    }

    /// The same of two lists, each with whether the listener has sorted it.
    pub fn follow_in(&mut self, lists: [(&[Card], bool); 2]) {
        let [before, now] = lists.map(|(cards, sorted)| filter(cards, &self.filter, sorted));
        let away = self.away.take();
        let lit = before
            .get(self.selected)
            .map_or(away, |card| card.target.clone());
        match now.iter().position(|card| card.target == lit) {
            Some(at) => self.selected = at,
            None if now.is_empty() => self.away = lit,
            None => self.clamp(now.len()),
        }
    }
}

/// The cards the filter box keeps: title, subtitle or an album's year,
/// matched as [`super::fuzzy::rank`] matches -- without case or accents, a
/// word at a time. The best match is first, unless they are `sorted`: they
/// stay in that order then, as the tracks of a list do.
pub fn filter<'a>(cards: &'a [Card], needle: &str, sorted: bool) -> Vec<&'a Card> {
    filter_indices(cards, needle, sorted)
        .into_iter()
        .map(|i| &cards[i])
        .collect()
}

/// The `items` the filter box keeps, in its order. It reads their cards, so
/// one is made of each while there is text in the box, and none without.
pub fn kept<'a>(items: Vec<Item<'a>>, needle: &str, sorted: bool) -> Vec<Item<'a>> {
    if needle.trim().is_empty() {
        return items;
    }
    let cards: Vec<Card> = items.iter().map(Item::card).collect();
    filter_indices(&cards, needle, sorted)
        .into_iter()
        .map(|i| items[i].clone())
        .collect()
}

/// The positions in `cards` that a filter keeps, in order. Callers that need
/// to map a selection back to the item behind it use this rather than
/// searching the filtered list.
fn filter_indices(cards: &[Card], needle: &str, sorted: bool) -> Vec<usize> {
    let typed = needle.trim();
    let ranked = super::fuzzy::ranked(cards.iter().enumerate(), needle, |c| {
        let mut fields = vec![c.title.as_str(), c.subtitle.as_str()];
        fields.extend(c.inside.iter().map(String::as_str));
        // An album's year, where all that is typed is in it: a word at a
        // time, the 2 of "Volume 2" would be in every year since 2000. A
        // playlist's count or the day of a release is no year.
        if c.detail.contains(typed) && c.detail.parse::<u16>().is_ok() {
            fields.push(&c.detail);
        }
        fields
    });
    let mut kept: Vec<usize> = ranked.into_iter().map(|(i, _)| i).collect();
    if sorted {
        kept.sort_unstable();
    }
    kept
}

pub use super::layout::Chrome;

pub struct Grid<'a> {
    pub heading: &'a str,
    /// Placeholder text for the filter box, e.g. "Filtrer playlists".
    pub filter_hint: &'a str,
    pub cards: &'a [Item<'a>],
    pub state: &'a GridState,
    pub focused: bool,
    /// Lines of text under each cover: 2 for albums, 3 for playlists, 1 for
    /// profiles. Fixed per view so rows line up.
    pub lines: u16,
    pub chrome: Chrome,
    /// Whether the filter box has the keyboard, so it can show a caret.
    pub filtering: bool,
    pub liked: super::carousel::Liked<'a>,
}

/// Render heading, filter box and the visible page of cards.
///
/// `draw_cover` matches the carousel's: it is handed each cover's area and
/// returns whether it drew a real image, so a terminal that cannot show
/// pictures gets the same layout with placeholders.
pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    grid: Grid<'_>,
    mut draw_cover: F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let Grid {
        cards,
        state,
        focused,
        lines,
        liked,
        ..
    } = grid;
    if area.width == 0 || area.height == 0 {
        return;
    }
    // A column for the scrollbar, held back whether or not it is drawn.
    let area = super::scrollbar::reserve(area);

    let Some(body) = draw_chrome(frame, area, palette, &grid) else {
        return;
    };

    // Page links have no artwork at all -- Explore's genres and the like --
    // so they are drawn as the pills their own row uses rather than as a
    // grid of empty grey squares. They wrap by their titles and scroll by
    // those lines: what is counted in covers below is not theirs.
    if let Some(links) = links(cards) {
        carousel::render_pills_wrapped(
            frame,
            body,
            palette,
            &links,
            focused.then_some(state.selected),
        );
        return;
    }

    let cols = columns(body.width);
    let visible_rows = rows(body.height, lines);
    if cols == 0 || visible_rows == 0 {
        return;
    }

    // In rows of cards, which is what `offset` counts. A scroll left by a
    // narrower layout may be past the rows of this one: drawn from no
    // further down than the last page, and with the selected card whole,
    // in whole rows as the keys count them, until a key moves it.
    let total_rows = cards.len().div_ceil(cols.max(1));
    let whole = rows_to_land_in(body.height, lines);
    let mut offset = state.offset.min(total_rows.saturating_sub(whole));
    super::cursor::scroll_into_view(&mut offset, state.selected / cols, whole);
    // Beside the cards, not the whole pane: the heading and filter box do
    // not scroll, so a bar spanning them measures the wrong thing.
    super::scrollbar::render(
        frame,
        Rect {
            y: body.y,
            height: body.height,
            ..area
        },
        palette,
        total_rows,
        offset,
        visible_rows,
    );

    let first = offset * cols;
    for (i, item) in cards
        .iter()
        .enumerate()
        .skip(first)
        .take(visible_rows * cols)
    {
        let Some(card_area) = card_area(i - first, cols, lines, body) else {
            continue;
        };
        let card = item.card();
        let spot = super::mouse::Spot::Card { row: None, card: i };
        super::mouse::mark(card_area, spot);
        render_card(
            frame,
            card_area,
            palette,
            &card,
            focused && i == state.selected,
            card.target.as_ref().is_some_and(liked),
            &mut draw_cover,
        );
    }
}

/// The heading and filter box over a grid that has them, and the area left
/// under them for the items; nothing when they took it all.
fn draw_chrome(frame: &mut Frame, area: Rect, palette: &Palette, grid: &Grid<'_>) -> Option<Rect> {
    let body_y = match grid.chrome {
        Chrome::Bare => area.y,
        Chrome::Full => {
            area.y
                + super::inputbox::render_headed(
                    frame,
                    area,
                    palette,
                    grid.heading,
                    grid.filter_hint,
                    &grid.state.filter,
                    grid.filtering,
                )
        }
    };
    (body_y < area.y + area.height).then(|| Rect {
        y: body_y,
        height: area.y + area.height - body_y,
        ..area
    })
}

/// Where the `at`th card drawn goes in `body`, or nowhere when it does not
/// fit.
fn card_area(at: usize, cols: usize, lines: u16, body: Rect) -> Option<Rect> {
    let x = body.x + (at % cols) as u16 * (card_width() + GAP);
    let y = body.y + (at / cols) as u16 * (card_height(lines) + ROW_GAP);
    // A card that does not fit across is not drawn: clipped to what was
    // left it painted a sliver of cover under a truncated title, which
    // reads as a fault rather than as a grid that continues. `columns`
    // already says how many fit, so this only catches the rounding.
    if x + card_width() > body.x + body.width || y >= body.y + body.height {
        return None;
    }
    // Height clips: the bottom row shows as much of itself as fits, cut
    // off by the pane's edge. Anything past it is not drawn at all, which
    // the `y >=` guard above catches.
    Some(Rect {
        x,
        y,
        width: card_width(),
        height: card_height(lines).min(body.y + body.height - y),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_last_row_is_the_one_the_last_card_is_on() {
        let at = |selected| GridState {
            selected,
            ..GridState::default()
        };
        // Six cards three to a row: the second row is the last.
        assert!(!at(2).on_last_row(6, 3));
        assert!(at(3).on_last_row(6, 3));
        assert!(at(5).on_last_row(6, 3));
        // Seven: the seventh alone on the third.
        assert!(!at(5).on_last_row(7, 3));
        assert!(at(6).on_last_row(7, 3));
        // None, or a grid not drawn yet, its columns unknown.
        assert!(at(0).on_last_row(0, 3));
        assert!(!at(0).on_last_row(2, 0));
        assert!(at(1).on_last_row(2, 0));
    }

    #[test]
    fn any_line_of_a_row_at_the_fold_is_drawn() {
        // The pane's edge cuts the grid the way a browser's does: whatever
        // is left under the last whole row is a row, one line of it or all
        // but one. A floor here left a blank band no other view had.
        let lines = 2;
        let step = card_height(lines) + ROW_GAP;

        // Exactly two whole rows and nothing over.
        let whole = step * 2 - ROW_GAP;
        assert_eq!(rows(whole, lines), 2, "two rows and no remainder");
        assert_eq!(
            rows(whole + ROW_GAP, lines),
            2,
            "the gap alone is not a row"
        );
        assert_eq!(
            rows(whole + ROW_GAP + 1, lines),
            3,
            "one line of the next is"
        );
    }

    #[test]
    fn a_pane_too_short_for_anything_shows_nothing() {
        let lines = 2;
        assert_eq!(rows(0, lines), 0, "no pane, no rows");
        assert_eq!(rows(1, lines), 1, "one line is a cut row");
    }
    use super::*;

    fn cards(n: usize) -> Vec<Card> {
        (0..n)
            .map(|i| Card::new(format!("Item {i}"), "Coco"))
            .collect()
    }

    #[test]
    fn a_folder_a_station_or_a_new_release_is_never_marked_as_pinned() {
        let folder = Folder {
            id: "f".into(),
            name: "Moods".into(),
            entries: Vec::new(),
        };
        let station = music::RadioStation {
            name: "FIP".into(),
            ..Default::default()
        };
        let release = Release {
            album: Album {
                id: "9".into(),
                title: "Discovery".into(),
                artist: "Daft Punk".into(),
                artists: Vec::new(),
                year: None,
                cover: None,
                track_count: 14,
                explicit: false,
                released: None,
                added: None,
            },
            day: jiff::civil::date(2026, 12, 4),
            kind: "Album",
        };
        let cards = [
            Item::Folder(&folder, Vec::new()).card(),
            Item::Station(&station).card(),
            Item::Release(&release).card(),
        ];
        assert!(cards.iter().all(|card| !card.pinned));
        let row = Item::Folder(&folder, Vec::new()).row();
        assert_eq!(row.title, carousel::folder_row(&cards[0]).title);
    }

    #[test]
    fn a_selected_cards_shade_is_even_on_both_sides() {
        // A column either side of the card, taken from the three-column
        // gutter between them. Uneven, the card looks nudged out of its own
        // highlight.
        let palette = crate::shell::theme::Palette::detect();
        let cards: Vec<Card> = (0..3)
            .map(|i| Card::new(format!("Card {i}"), "TIDAL"))
            .collect();
        let refs: Vec<Item> = cards.iter().map(Item::Card).collect();
        let state = GridState {
            selected: 1,
            ..Default::default()
        };
        let buf = crate::shell::geometry::draw(80, 24, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                Grid {
                    filtering: false,
                    heading: "Albums",
                    filter_hint: "Filter",
                    cards: &refs,
                    state: &state,
                    focused: true,
                    lines: 2,
                    chrome: Chrome::Full,
                    liked: &crate::shell::carousel::nobody,
                },
                |_, _, _, _| false,
            )
        });

        // On the title's row, where only the shade paints a background —
        // a cover row would also carry the neighbours' placeholders.
        let title = crate::shell::geometry::find(&buf, "Card 1").expect("the card");
        let shaded: Vec<u16> = (0..80)
            .filter(|x| buf[(*x, title.row)].bg == palette.selection)
            .collect();

        let first = *shaded.first().expect("the shade");
        let last = *shaded.last().expect("the shade");
        assert_eq!(
            title.start - first,
            1,
            "a column to the left of the card, found {}",
            title.start - first
        );
        assert_eq!(
            last - (title.start + card_width() - 1),
            1,
            "and one to its right, found {}",
            last - (title.start + card_width() - 1)
        );
    }

    #[test]
    fn columns_account_for_the_gutters() {
        // Same geometry as the carousel: 16-wide cards, 3-column gutter.
        assert_eq!(columns(16), 1);
        assert_eq!(columns(34), 1);
        assert_eq!(columns(35), 2);
        assert_eq!(columns(114), 6);
        assert_eq!(columns(15), 0);
    }

    #[test]
    fn geometry_counts_columns_beside_the_scrollbar() {
        // The renderer holds a column back for the scrollbar before it
        // counts cards, so the keys have to count the same way. At 92 wide,
        // 95 / 19 says five columns fit; beside the bar only four are drawn.
        // Counting five moved the selection diagonally down a wide screen.
        let (cols, _) = geometry_with(92, 24, Shape::Cards(1), Chrome::Full);
        let beside_bar = super::super::scrollbar::reserve(Rect::new(0, 0, 92, 24)).width;
        assert_eq!(cols, columns(beside_bar));
        assert_eq!(cols, 4);
    }

    #[test]
    fn rows_account_for_the_row_gap() {
        // A 3-line card is 8 + 3 = 11 tall, plus 1 blank between rows.
        assert_eq!(rows(11, 3), 1, "one whole card");
        assert_eq!(rows(23, 3), 2, "two, with the gap between them");
    }

    #[test]
    fn a_row_at_the_fold_shows_as_much_of_itself_as_fits() {
        // Dropping it left a band of empty pane under the grid. The web
        // client cuts the row off at the edge instead, which is what makes
        // it obvious the grid continues — selecting it scrolls it in whole.
        assert_eq!(rows(2, 3), 1, "two rows of cover is a row beginning");
        assert_eq!(
            rows(1, 3),
            1,
            "so is one: the edge cuts, nothing is dropped"
        );
        assert_eq!(rows(16, 3), 2, "a whole row and the top of the next");
        assert_eq!(rows(23, 3), 2, "two whole rows, nothing left over");
    }

    #[test]
    fn moving_down_advances_a_whole_row() {
        // One card at a time down a 6-wide grid would be six presses a line.
        let mut s = GridState::default();
        s.step(true, true, 30, 6, 2);
        assert_eq!(s.selected, 6);
        s.step(true, true, 30, 6, 2);
        assert_eq!(s.selected, 12);
        s.step(false, true, 0, 6, 2);
        assert_eq!(s.selected, 6);
    }

    #[test]
    fn moving_down_stops_on_the_last_card_not_past_it() {
        // A short final row must not let the selection leave the list.
        let mut s = GridState::default();
        for _ in 0..10 {
            s.step(true, true, 14, 6, 2);
        }
        assert_eq!(s.selected, 13);
    }

    #[test]
    fn scrolling_follows_the_selection_down_and_back() {
        let mut s = GridState::default();
        // 6 columns, two rows to land in: a third is drawn cut off at the
        // fold, and `rows_to_land_in` has already left it out.
        for _ in 0..3 {
            s.step(true, true, 60, 6, 2);
        }
        assert_eq!(s.selected, 18, "row 3");
        assert_eq!(s.offset, 2, "pulled down so the selected row is whole");

        for _ in 0..3 {
            s.step(false, true, 0, 6, 2);
        }
        assert_eq!(s.selected, 0);
        assert_eq!(s.offset, 0, "the window follows back to the top");
    }

    #[test]
    fn selecting_the_row_at_the_fold_scrolls_it_into_view_whole() {
        // The bottom row is drawn cut off. Landing on it has to pull the
        // window, or the selected card is the one card you cannot see.
        let mut s = GridState::default();
        // Two rows to land in; the third drawn is the sliver.
        s.step(true, true, 60, 6, 2); // row 1 — inside the whole part
        assert_eq!(s.offset, 0, "no need to scroll yet");

        s.step(true, true, 60, 6, 2); // row 2 — the sliver
        assert_eq!(
            s.offset, 1,
            "the window moved so the selected row is drawn whole"
        );
        let row = s.selected / 6;
        assert!(
            row < s.offset + 2,
            "row {row} is inside the two whole rows at offset {}",
            s.offset
        );
    }

    #[test]
    fn a_grid_scrolled_for_another_width_still_shows_the_selected_card_whole() {
        let drawn = |n, selected, offset, height| {
            let all = cards(n);
            let refs: Vec<Item> = all.iter().map(Item::Card).collect();
            let state = GridState {
                selected,
                offset,
                ..GridState::default()
            };
            let buf = crate::shell::geometry::draw(100, height, |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    Grid {
                        filtering: false,
                        chrome: Chrome::Full,
                        heading: "Albums",
                        filter_hint: "Filter",
                        cards: &refs,
                        state: &state,
                        focused: true,
                        lines: 3,
                        liked: &crate::shell::carousel::nobody,
                    },
                    |_, _, _, _| false,
                )
            });
            crate::shell::geometry::text(&buf)
        };
        // Scrolled to the last of six cards in a narrow pane, a row each;
        // widened, the rows are fewer than that scroll, which only a key
        // pressed would have moved back. They all fit now.
        let tall = drawn(6, 5, 5, 40);
        assert!(tall.contains("Item 5"), "{tall}");
        assert!(tall.contains("Item 0"), "{tall}");
        // One whole row high and part of a second: the selected card's row
        // is the one drawn whole.
        let short = drawn(6, 5, 5, 20);
        assert!(short.contains("Item 5"), "{short}");
        // Narrowed the other way, its row below the scroll: drawn whole.
        let below = drawn(15, 12, 0, 20);
        assert!(below.contains("Item 12"), "{below}");
    }

    #[test]
    fn a_grid_stacks_its_header_in_order() {
        // The box could be drawn over the heading or down into the cards
        // and nothing would say so. The order is the web client's: heading,
        // blank, the box, blank, then the cards.
        let all = cards(6);
        let refs: Vec<Item> = all.iter().map(Item::Card).collect();
        let state = GridState::default();
        let buf = crate::shell::geometry::draw(60, 20, |f, area, palette| {
            render(
                f,
                area,
                palette,
                Grid {
                    filtering: false,
                    chrome: Chrome::Full,
                    heading: "Playlists",
                    filter_hint: "Filtrer",
                    cards: &refs,
                    state: &state,
                    focused: true,
                    lines: 3,
                    liked: &crate::shell::carousel::nobody,
                },
                |_, _, _, _| false,
            )
        });
        let row = |y: u16| crate::shell::geometry::row(&buf, y).trim_end().to_string();

        assert!(row(0).contains("Playlists"), "the heading is the first row");
        assert_eq!(row(1), "", "a blank line before the box");
        assert!(row(2).starts_with('\u{256d}'), "the box opens on row 2");
        assert!(row(3).contains("Filtrer"), "its text on row 3");
        assert!(row(4).starts_with('\u{2570}'), "and it closes on row 4");
        assert_eq!(row(5), "", "a blank line before the cards");
    }

    #[test]
    fn going_up_from_the_top_row_stays_on_it() {
        // A step up subtracts a whole row. From the first row there is
        // no row to subtract, and the selection has to hold at the top
        // rather than wrap to the end of the list.
        let mut s = GridState::default();
        s.step(false, true, 0, 6, 2);
        assert_eq!(s.selected, 0, "already at the top");
        assert_eq!(s.offset, 0);

        // From part-way along the first row, the same: up leaves the grid,
        // it does not walk backwards through it.
        let mut s = GridState {
            selected: 3,
            ..Default::default()
        };
        s.step(false, true, 0, 6, 2);
        assert_eq!(s.selected, 0, "the row above the first is the first");
    }

    #[test]
    fn scrolling_back_up_pulls_the_window_with_the_selection() {
        // Coming back up to a row above the window has to move the window
        // too, or the selected card sits off the top of the pane. The test
        // that walks back to the very top passes whether or not this fires,
        // because the offset ends at zero either way -- this stops part-way
        // instead, where the window has to have moved but not to the top.
        let mut s = GridState::default();
        for _ in 0..4 {
            s.step(true, true, 60, 6, 2);
        }
        assert_eq!((s.selected, s.offset), (24, 3), "row 4, window pulled down");

        s.step(false, true, 0, 6, 2);
        assert_eq!(
            (s.selected, s.offset),
            (18, 3),
            "row 3 is still drawn whole"
        );

        s.step(false, true, 0, 6, 2);
        assert_eq!(
            (s.selected, s.offset),
            (12, 2),
            "row 2 is above the window, so the window came up with it"
        );
    }

    #[test]
    fn a_selection_level_with_the_length_is_still_out_of_bounds() {
        // `clamp` takes a length, not a last index. A selection equal to it
        // is one past the end -- the boundary a filter lands on when it
        // trims the list to exactly the cards above the cursor.
        let mut s = GridState {
            selected: 10,
            ..Default::default()
        };
        s.clamp(10);
        assert_eq!(s.selected, 9, "ten cards, so the last is nine");

        let mut s = GridState {
            selected: 9,
            ..Default::default()
        };
        s.clamp(10);
        assert_eq!(s.selected, 9, "already inside, so left alone");
    }

    #[test]
    fn a_pane_with_no_room_counted_still_tracks_the_selection() {
        // `rows` returns zero for a pane too short to draw anything, and
        // the keyboard still works while the window is that small. One less
        // than no rows must hold at zero rather than wrap into a count so
        // large that the window never follows the selection again -- which
        // is what you would see on the next resize: a grid scrolled to the
        // top with the cursor somewhere far below it.
        let mut s = GridState::default();
        s.step(true, true, 60, 6, 0);
        assert_eq!(s.selected, 6, "moved a row");
        assert_eq!(s.offset, 1, "and the window followed");
    }

    #[test]
    fn a_pane_with_only_a_sliver_still_scrolls() {
        // One row to land in: the selection has to scroll a row at a time
        // rather than divide by nothing.
        let mut s = GridState::default();
        s.step(true, true, 60, 6, 1);
        assert_eq!(s.selected, 6, "moved a row");
        assert_eq!(s.offset, 1, "and the window came with it");
    }

    #[test]
    fn the_filter_matches_title_and_subtitle_ignoring_case() {
        let mut c = cards(3);
        c[0].title = "Coco summer".into();
        c[1].title = "Jazzy".into();
        c[1].subtitle = "TIDAL".into();
        c[2].title = "Chill".into();

        // "Coco" is c[0]'s title and c[2]'s subtitle, so it matches both.
        assert_eq!(filter(&c, "coco", false).len(), 2);
        assert_eq!(
            filter(&c, "SUMMER", false).len(),
            1,
            "matching must ignore case"
        );
        assert_eq!(
            filter(&c, "tidal", false).len(),
            1,
            "the subtitle counts too"
        );
        assert_eq!(
            filter(&c, "", false).len(),
            3,
            "an empty filter keeps everything"
        );
        assert_eq!(filter(&c, "zzzz", false).len(), 0);
    }

    #[test]
    fn filtering_pulls_the_selection_back_into_the_list() {
        // Typing in the filter box shrinks the list under the selection; a
        // stale index would point past the end and select nothing.
        let mut s = GridState {
            selected: 40,
            offset: 6,
            ..Default::default()
        };
        s.clamp(3);
        assert_eq!(s.selected, 2);
        s.clamp(0);
        assert_eq!(s.selected, 0);
        assert_eq!(s.offset, 0);
    }

    #[test]
    fn rendering_into_a_pane_too_small_for_a_card_does_not_panic() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let palette = Palette::detect();
        let all = cards(20);
        let refs: Vec<Item> = all.iter().map(Item::Card).collect();
        let state = GridState::default();

        for (w, h) in [(1, 1), (10, 30), (120, 3), (16, 12), (2, 2)] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    Grid {
                        filtering: false,
                        chrome: Chrome::Full,
                        heading: "Playlists",
                        filter_hint: "Filtrer playlists",
                        cards: &refs,
                        state: &state,
                        focused: true,
                        lines: 3,
                        liked: &crate::shell::carousel::nobody,
                    },
                    |_, _, _, _| false,
                )
            })
            .unwrap();
        }
    }

    #[test]
    fn the_grid_wraps_onto_several_rows() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let palette = Palette::detect();
        let all = cards(12);
        let refs: Vec<Item> = all.iter().map(Item::Card).collect();
        let state = GridState::default();

        // Wide enough for 2 columns, tall enough for 2 rows of cards.
        // Two cards wide plus the column the scrollbar holds back.
        let mut term = Terminal::new(TestBackend::new(36, 30)).unwrap();
        term.draw(|f| {
            render(
                f,
                f.area(),
                &palette,
                Grid {
                    filtering: false,
                    chrome: Chrome::Full,
                    heading: "Albums",
                    filter_hint: "Filtrer Albums",
                    cards: &refs,
                    state: &state,
                    focused: true,
                    lines: 2,
                    liked: &crate::shell::carousel::nobody,
                },
                |_, _, _, _| false,
            )
        })
        .unwrap();

        let text = buffer_text(term.backend().buffer());
        assert!(text.contains("Albums"), "the heading must be drawn");
        assert!(text.contains("Item 0"));
        // Item 1 sits in the second column, Item 2 wraps to the next row.
        assert!(text.contains("Item 1"));
        assert!(
            text.contains("Item 2"),
            "the grid must wrap, not run off the edge"
        );
    }

    fn buffer_text(buf: &ratatui::buffer::Buffer) -> String {
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
