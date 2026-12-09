//! `a` on a track credited to several artists: which one to open. A
//! collaboration or a featuring names each, and opening the first alone
//! left the others out of reach from the track. A small list over the
//! view, as `P`'s is, that takes the keys while it is up.

use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::Frame;

use crate::domain::Credit;

use super::listbox::{self, ListBox};
use super::theme::Palette;

/// The artists up, in the order credited, and the one highlighted.
#[derive(Debug, Clone)]
pub struct Pick {
    pub artists: Vec<Credit>,
    pub selected: usize,
}

impl Pick {
    pub fn new(artists: Vec<Credit>) -> Self {
        Self {
            artists,
            selected: 0,
        }
    }
}

/// What a key did to the list.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Kept,
    Closed,
    Open(Credit),
}

/// Every key is the list's while it is up: one let through would act on
/// the view behind, which the list covers.
pub fn on_key(pick: &mut Pick, code: KeyCode) -> Outcome {
    match code {
        KeyCode::Char('j') | KeyCode::Down => {
            pick.selected = (pick.selected + 1).min(pick.artists.len().saturating_sub(1));
        }
        KeyCode::Char('k') | KeyCode::Up => pick.selected = pick.selected.saturating_sub(1),
        KeyCode::Enter => {
            return pick
                .artists
                .get(pick.selected)
                .cloned()
                .map_or(Outcome::Closed, Outcome::Open)
        }
        KeyCode::Esc | KeyCode::Char('q') => return Outcome::Closed,
        _ => {}
    }
    Outcome::Kept
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, pick: &Pick) {
    let list = ListBox {
        title: " Artist ",
        heading: "Open which artist?",
        search: None,
        rows: pick.artists.iter().map(|a| a.name.clone()).collect(),
        selected: pick.selected,
        hint: "Enter to open, Esc to close.",
    };
    listbox::render(frame, area, palette, list);
}
