//! Enter on the Library row: which of its server's libraries the account
//! reads. A server that reads several together takes as many as are
//! ticked, as Sonora's own picker does; any other reads the one picked.
//! A small list over the view, as `a`'s is, that takes the keys while it
//! is up.

use crossterm::event::KeyCode;
use music::Library;
use ratatui::layout::Rect;
use ratatui::Frame;

use super::listbox::{self, ListBox};
use super::settings::{library_name, Libraries};
use super::theme::Palette;

#[derive(Debug, Clone)]
pub struct Pick {
    /// The whole server, then each library offered, then any read that
    /// the server no longer lists, so it can still be unticked.
    rows: Vec<Option<Library>>,
    several: bool,
    /// What the account reads now: keeping it again opens nothing.
    read: Vec<Library>,
    ticked: Vec<Library>,
    selected: usize,
}

impl Pick {
    pub fn new(libraries: &Libraries) -> Self {
        let offered = |l: &&Library| libraries.offered.iter().any(|o| o.id == l.id);
        let gone = libraries.in_use.iter().filter(|l| !offered(l));
        let rows: Vec<Option<Library>> = std::iter::once(None)
            .chain(libraries.offered.iter().chain(gone).cloned().map(Some))
            .collect();
        let read = libraries.read().to_vec();
        // On the first choice in effect, the whole server when none is.
        let selected = rows
            .iter()
            .position(|r| ticks(&read, r))
            .unwrap_or_default();
        Self {
            rows,
            several: libraries.several,
            ticked: read.clone(),
            read,
            selected,
        }
    }

    fn ticks(&self, row: &Option<Library>) -> bool {
        ticks(&self.ticked, row)
    }

    /// Ticks the row highlighted, or unticks it; the whole server clears
    /// the rest.
    fn tick(&mut self) {
        let Some(library) = self.rows[self.selected].clone() else {
            self.ticked.clear();
            return;
        };
        match self.ticked.iter().position(|t| t.id == library.id) {
            Some(at) => {
                self.ticked.remove(at);
            }
            None => {
                self.ticked.push(library);
                self.ticked.sort_by_key(|t| t.id);
            }
        }
    }

    /// What Enter keeps: what is ticked, or on a server that reads one
    /// library at a time, the row highlighted. None is the whole server.
    fn choice(&self) -> Vec<Library> {
        match self.several {
            true => self.ticked.clone(),
            false => self.rows[self.selected].iter().cloned().collect(),
        }
    }
}

/// What a key did to the list.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Kept,
    Closed,
    Read(Vec<Library>),
}

/// Every key is the list's while it is up: one let through would act on
/// the view behind, which the list covers.
pub fn on_key(pick: &mut Pick, code: KeyCode) -> Outcome {
    match code {
        KeyCode::Char('j') | KeyCode::Down => {
            pick.selected = (pick.selected + 1).min(pick.rows.len() - 1);
        }
        KeyCode::Char('k') | KeyCode::Up => pick.selected = pick.selected.saturating_sub(1),
        KeyCode::Char(' ') if pick.several => pick.tick(),
        // Opening the session again stops the music and empties the
        // queue: not for what the account reads already.
        KeyCode::Enter => {
            let choice = pick.choice();
            return match ids(&choice) == ids(&pick.read) {
                true => Outcome::Closed,
                false => Outcome::Read(choice),
            };
        }
        KeyCode::Esc | KeyCode::Char('q') => return Outcome::Closed,
        _ => {}
    }
    Outcome::Kept
}

/// Whether `row` is among `ticked`, the whole server being none.
fn ticks(ticked: &[Library], row: &Option<Library>) -> bool {
    match row {
        None => ticked.is_empty(),
        Some(library) => ticked.iter().any(|t| t.id == library.id),
    }
}

fn ids(libraries: &[Library]) -> Vec<i64> {
    let mut ids: Vec<i64> = libraries.iter().map(|l| l.id).collect();
    ids.sort_unstable();
    ids
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, pick: &Pick) {
    let (heading, hint, [on, off]) = match pick.several {
        true => (
            "Read which libraries?",
            "Space ticks, Enter reads, Esc closes.",
            ["[x]", "[ ]"],
        ),
        false => (
            "Read which library?",
            "Enter reads it, Esc closes.",
            ["(*)", "( )"],
        ),
    };
    let rows = pick.rows.iter().map(|row| {
        let mark = if pick.ticks(row) { on } else { off };
        let name = row
            .as_ref()
            .map_or_else(|| "All libraries".to_string(), library_name);
        format!("{mark} {name}")
    });
    let list = ListBox {
        title: " Library ",
        heading,
        search: None,
        rows: rows.collect(),
        selected: pick.selected,
        hint,
    };
    listbox::render(frame, area, palette, list);
}
