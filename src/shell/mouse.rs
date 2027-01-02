//! What a click does, marked on the screen by what each frame draws.
//!
//! Each renderer knows where it put a row, a card or a button, and nothing
//! else does: the geometry lives in the code that draws it, and a click
//! read against a copy of it would land a row off as soon as the two
//! drifted. So the renderers mark their spots as they draw them, and the
//! click is looked up among those of the last frame.

use ratatui::layout::{Position, Rect};

use super::Action;

/// What a click on a spot of the screen does.
#[derive(Debug, Clone)]
pub enum Spot {
    /// Nothing: drawn over what is under it, and keeping the click from
    /// it as it keeps the keys.
    Covered,
    /// What the key drawn there does: an entry of the nav, a button of
    /// the bar.
    Does(Action),
    /// Along the progress bar: the point of the track as far along it.
    Along,
    /// The `n`th row of the list the keys move. A first click selects it,
    /// one on the row selected opens or plays it, as a double click does
    /// in Sonora.
    Row(usize),
    /// A card of the grid the keys move, or of the `row`th row of a page
    /// of rows: opened, as one click opens a card in Sonora.
    Card { row: Option<usize>, card: usize },
    /// One card along a row of cards, to the right or the left.
    Step { row: Option<usize>, right: bool },
    /// What a row of cards has behind its edge, as "See all".
    SeeAll { row: Option<usize> },
}

impl Spot {
    /// The spot as one of the `at`th row of a page of rows, where the
    /// card row drawing it did not know which it was.
    fn in_row(self, at: usize) -> Spot {
        let row = Some(at);
        match self {
            Spot::Card { card, .. } => Spot::Card { row, card },
            Spot::Step { right, .. } => Spot::Step { row, right },
            Spot::SeeAll { .. } => Spot::SeeAll { row },
            other => other,
        }
    }
}

thread_local! {
    /// The spots marked so far in the frame being drawn, in the order they
    /// were drawn. A global rather than a parameter, as the icons are: the
    /// renderers are many and nested, and threading it through each would
    /// change every signature in the shell for what the click alone reads.
    /// Each thread has its own, as the tests draw on several at once.
    static MARKED: std::cell::RefCell<Vec<(Rect, Spot)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Mark `area` as where a click does what `spot` says, over what was
/// marked there before.
pub fn mark(area: Rect, spot: Spot) {
    MARKED.with_borrow_mut(|marked| marked.push((area, spot)));
}

/// Mark `area` as drawn over: a click there reaches nothing under it.
pub fn cover(area: Rect) {
    mark(area, Spot::Covered);
}

/// What `draw` marks, taken aside to be put back with [`put_back`] over what
/// is marked after it: a layer drawn first that lies above the next.
pub fn marked_by(draw: impl FnOnce()) -> Vec<(Rect, Spot)> {
    let before = MARKED.take();
    draw();
    MARKED.replace(before)
}

/// What `draw` marks, as spots of the `at`th row of a page of rows.
pub fn in_row(at: usize, draw: impl FnOnce()) {
    let marked = marked_by(draw);
    put_back(
        marked
            .into_iter()
            .map(|(area, spot)| (area, spot.in_row(at)))
            .collect(),
    );
}

/// `spots` put back over what is marked now.
pub fn put_back(spots: Vec<(Rect, Spot)>) {
    MARKED.with_borrow_mut(|marked| marked.extend(spots));
}

/// Every spot marked since the last call, for the frame they were drawn in.
pub fn take() -> Spots {
    Spots(MARKED.take())
}

/// The spots of one frame.
#[derive(Debug, Default)]
pub struct Spots(Vec<(Rect, Spot)>);

impl Spots {
    /// The spot a click at `at` lands on, the last drawn there, and the
    /// area it was marked over.
    pub fn at(&self, at: Position) -> Option<(Rect, &Spot)> {
        let mut over = self.0.iter().rev();
        over.find(|(area, _)| area.contains(at))
            .map(|(area, spot)| (*area, spot))
    }
}

/// How far along `area` the column `x` is, from 0 at its first cell.
pub fn along(area: Rect, x: u16) -> f64 {
    let into = x.saturating_sub(area.x).min(area.width);
    f64::from(into) / f64::from(area.width.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_lands_on_the_spot_drawn_last_there() {
        drop(take());
        mark(Rect::new(0, 0, 10, 2), Spot::Does(Action::Quit));
        let over = marked_by(|| cover(Rect::new(0, 1, 10, 1)));
        mark(Rect::new(0, 1, 10, 1), Spot::Along);
        put_back(over);
        let spots = take();
        let at = |x, y| spots.at(Position::new(x, y)).map(|(_, spot)| spot);
        assert!(matches!(at(3, 0), Some(Spot::Does(Action::Quit))));
        // Drawn first, a layer put back is over what came after it.
        assert!(matches!(at(3, 1), Some(Spot::Covered)));
        assert!(at(10, 0).is_none(), "past the right edge");
        assert!(take().at(Position::new(3, 0)).is_none(), "taken");
    }

    #[test]
    fn along_runs_from_the_first_cell() {
        let bar = Rect::new(10, 0, 20, 1);
        assert_eq!(along(bar, 10), 0.0);
        assert_eq!(along(bar, 20), 0.5);
        assert_eq!(along(bar, 29), 0.95);
        assert_eq!(along(Rect::new(10, 0, 0, 1), 10), 0.0, "a bar of no width");
    }
}
