//! The writes to the folders playlists are filed in, on Spotify, Apple
//! Music and TIDAL, as Sonora makes them: one at a time, each shown once
//! the service took it.

use crate::library::outline::Entry;

/// A write to the folders, as a prompt decided it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderEdit {
    /// A new folder `name` in `parent`, or at the top, and `filing` moved
    /// into it once it is made.
    Create {
        name: String,
        parent: Option<String>,
        filing: Option<Entry>,
    },
    Rename {
        id: String,
        name: String,
    },
    /// The folder `id` deleted, once what it holds is moved to the folder
    /// around it: none of its playlists goes with it.
    Delete {
        id: String,
        name: String,
    },
    /// `entry`, called `title`, moved to the end of `folder`, called
    /// `into`, or to the top.
    Move {
        entry: Entry,
        title: String,
        folder: Option<String>,
        into: Option<String>,
    },
}

/// A question about the folders, up over the view until it is answered.
#[derive(Debug, Clone)]
pub enum Ask {
    Rename { id: String, name: String },
    Delete { id: String, name: String },
}

impl FolderEdit {
    /// What the status line says while the service is asked.
    pub fn asking(&self) -> String {
        match self {
            FolderEdit::Create { name, .. } => format!("making the folder {name}…"),
            FolderEdit::Rename { name, .. } => format!("renaming the folder to {name}…"),
            FolderEdit::Delete { name, .. } => format!("deleting the folder {name}…"),
            FolderEdit::Move { title, .. } => format!("moving {title}…"),
        }
    }

    /// What it says once the service took it.
    pub fn done(&self) -> String {
        match self {
            FolderEdit::Create { filing: None, .. } => "folder made".into(),
            FolderEdit::Create { name, .. } => format!("moved to {name}"),
            FolderEdit::Rename { .. } => "folder renamed".into(),
            FolderEdit::Delete { .. } => "folder deleted".into(),
            FolderEdit::Move {
                into: Some(into), ..
            } => format!("moved to {into}"),
            FolderEdit::Move { .. } => "moved out of the folder".into(),
        }
    }
}
