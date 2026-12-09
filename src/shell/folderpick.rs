//! `f`: the folder a playlist or a folder goes in, as Sonora's "Move to
//! folder" asks it: no folder, a new one, or any folder by its path, the
//! one it is in ticked.

use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::Frame;

use super::folderedit::FolderEdit;
use super::listbox::{self, ListBox};
use super::playlistedit::{browse, typed, Browse, Outcome, Typed};
use super::theme::Palette;
use crate::library::outline::Entry;

/// "No folder" and "New folder", over the folders.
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

    /// The folders the search leaves: all of them for none.
    fn shown(&self) -> Vec<&(String, String)> {
        let found = |path: &str| super::fuzzy::matches(&self.filter, &[path]);
        let all = self.filter.trim().is_empty();
        self.folders
            .iter()
            .filter(|(_, p)| all || found(p))
            .collect()
    }

    /// Enter on the row selected: a move, unless to where it is already.
    fn picked(&mut self) -> Outcome {
        let folder = match self.selected {
            0 => None,
            1 => {
                self.naming = Some(String::new());
                return Outcome::Kept;
            }
            n => self.shown().get(n - FIXED).map(|&folder| folder.clone()),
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
        let rows = FIXED + pick.shown().len();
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
    let mut rows: Vec<String> = fixed.into_iter().chain(folders).collect();
    if shown.is_empty() && !pick.filter.trim().is_empty() {
        rows.push("No matches".into());
    }
    let search = match (pick.typing, pick.filter.is_empty()) {
        (false, true) => Line::styled("Search a folder, with /", palette.subtitle()),
        (typing, _) => Line::from(format!(
            "Search: {}{}",
            pick.filter,
            if typing { "█" } else { "" }
        )),
    };
    let list = ListBox {
        title: " Folder ",
        heading: &format!("Move \"{}\" to a folder", pick.title),
        search: (!pick.folders.is_empty()).then_some(search),
        rows,
        selected: pick.selected,
        hint: match pick.typing {
            true => "type to search · ↑↓ move · Enter pick · Esc leave the box",
            false => "j/k move · Enter pick · / search · Esc close",
        },
    };
    listbox::render(frame, area, palette, list);
}
