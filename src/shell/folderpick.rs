//! `f`: the folder a playlist or a folder goes in, as Sonora's "Move to
//! folder" asks it: no folder, a new one, or any folder by its path, the
//! one it is in ticked.

use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::Frame;

use super::folderedit::FolderEdit;
use super::listbox::{self, ListBox};
use super::playlistedit::{browse, inside, typed, typing_end, Browse, Outcome, Typed};
use super::theme::Palette;
use crate::library::outline::Entry;

/// "No folder" and "New folder", over the folders until a search is typed.
const FIXED: usize = 2;

#[derive(Debug, Clone)]
pub struct Pick {
    pub entry: Entry,
    pub title: String,
    /// The folders it can go in, by id and path, each before those
    /// inside it.
    pub folders: Vec<(String, String)>,
    /// The folder it is in, none at the top.
    pub current: Option<String>,
    pub selected: usize,
    pub filter: String,
    /// Whether keys go into the search box rather than the list.
    pub typing: bool,
    /// The name of a new folder for it, once "New folder" is picked.
    pub naming: Option<String>,
}

impl Pick {
    pub fn new(
        entry: Entry,
        title: String,
        folders: Vec<(String, String)>,
        current: Option<String>,
    ) -> Self {
        Self {
            entry,
            title,
            folders,
            current,
            selected: 0,
            filter: String::new(),
            typing: false,
            naming: None,
        }
    }

    /// How many rows stand over the folders. A search leaves none, as in
    /// Sonora: Enter takes the first folder it found. With no folder there
    /// is nothing to search, and they stay.
    fn fixed(&self) -> usize {
        match self.folders.is_empty() || self.filter.trim().is_empty() {
            true => FIXED,
            false => 0,
        }
    }

    /// The folders the search leaves, the closest first: all of them for
    /// none.
    fn shown(&self) -> Vec<&(String, String)> {
        let folders = self.folders.iter().enumerate();
        super::fuzzy::ranked(folders, &self.filter, |(_, path)| vec![path.as_str()])
            .into_iter()
            .map(|(_, folder)| folder)
            .collect()
    }

    /// Enter on the row selected: a move, unless to where it is already.
    /// Nothing for a search that finds no folder.
    fn picked(&mut self) -> Outcome {
        let folder = match self.selected.checked_sub(self.fixed()) {
            Some(at) => match self.shown().get(at) {
                Some(&folder) => Some(folder.clone()),
                None => return Outcome::Kept,
            },
            None if self.selected == 0 => None,
            None => {
                self.naming = Some(String::new());
                return Outcome::Kept;
            }
        };
        if folder.as_ref().map(|(id, _)| id) == self.current.as_ref() {
            return Outcome::Closed;
        }
        let (folder, into) = folder.unzip();
        Outcome::Folders(FolderEdit::Move {
            entry: self.entry.clone(),
            title: self.title.clone(),
            folder,
            into,
        })
    }
}

pub fn on_key(pick: &mut Pick, key: KeyCode) -> Outcome {
    let Some(name) = &mut pick.naming else {
        let rows = pick.fixed() + pick.shown().len();
        let (selected, filter, typing) = (&mut pick.selected, &mut pick.filter, &mut pick.typing);
        return match browse(key, rows, selected, filter, typing) {
            Browse::Kept => Outcome::Kept,
            Browse::Closed => Outcome::Closed,
            Browse::Picked => pick.picked(),
        };
    };
    match typed(name, key) {
        Typed::Sent => Outcome::Folders(FolderEdit::Create {
            name: name.trim().to_owned(),
            parent: None,
            filing: Some(pick.entry.clone()),
        }),
        // Back to the list: the name was a second step.
        Typed::Left => {
            pick.naming = None;
            Outcome::Kept
        }
        Typed::Kept => Outcome::Kept,
    }
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, pick: &Pick) {
    let ticked = |id: Option<&String>| match id == pick.current.as_ref() {
        true => " ✓",
        false => "",
    };
    let shown = pick.shown();
    let fixed = [format!("No folder{}", ticked(None)), "New folder".into()];
    let folders = shown
        .iter()
        .map(|(id, path)| format!("{path}{}", ticked(Some(id))));
    let fixed = fixed.into_iter().take(pick.fixed());
    let mut rows: Vec<String> = fixed.chain(folders).collect();
    let none = rows.is_empty();
    if none {
        rows.push("No matches".into());
    }
    // The list widens with the search until it fills the screen, less what
    // the label and the cursor take.
    let room = inside(area, area.width).saturating_sub("Search: ".len() + 1);
    let search = match (pick.typing, pick.filter.is_empty()) {
        (false, true) => Line::styled("Search a folder, with /", palette.subtitle()),
        (typing, _) => Line::from(format!(
            "Search: {}{}",
            typing_end(&pick.filter, room),
            if typing { "█" } else { "" }
        )),
    };
    let list = ListBox {
        title: " Folder ",
        heading: &format!("Move \"{}\" to a folder", pick.title),
        search: (!pick.folders.is_empty()).then_some(search),
        rows,
        // "No matches" is no row to pick, so it is not lit.
        selected: pick.selected + usize::from(none),
        hint: match pick.typing {
            true => "type to search · ↑↓ move · Enter pick · Esc leave the box",
            false => "j/k move · Enter pick · / search · Esc close",
        },
    };
    listbox::render(frame, area, palette, list);
}
