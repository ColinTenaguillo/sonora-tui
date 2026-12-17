//! `a` on a track credited to several artists: which one to open. A
//! collaboration or a featuring names each, and opening the first alone
//! left the others out of reach from the track. A small list over the
//! view, as `P`'s is, that takes the keys while it is up.

use ratatui::layout::Rect;
use ratatui::Frame;

use crate::domain::Credit;

use super::listbox::{self, ListBox};
use super::theme::Palette;

/// The artists up, in the order credited, and the one highlighted.
pub type Pick = listbox::Pick<Credit>;

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, pick: &Pick) {
    let list = ListBox {
        title: " Artist ",
        heading: "Open which artist?",
        search: None,
        rows: pick.rows.iter().map(|a| a.name.clone()).collect(),
        selected: pick.selected,
        hint: "Enter to open, Esc to close.",
    };
    listbox::render(frame, area, palette, list);
}
