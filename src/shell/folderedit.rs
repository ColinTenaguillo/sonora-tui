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
    /// A new playlist `name`, filed at the end of `folder`, called `into`,
    /// once it is made: Sonora's New playlist then Move to folder.
    NewPlaylist {
        name: String,
        folder: String,
        into: String,
    },
}

/// A question about the folders, up over the view until it is answered.
#[derive(Debug, Clone)]
pub enum Ask {
    /// A folder in the folder `within`, by its id and the path drawn, or
    /// at the top; Tab makes it a playlist again.
    New {
        name: String,
        within: Option<(String, String)>,
    },
    /// Which folder something goes in.
    Move(super::folderpick::Pick),
    Rename {
        id: String,
        name: String,
    },
    Delete {
        id: String,
        name: String,
    },
}

impl FolderEdit {
    /// What the status line says while the service is asked.
    pub fn asking(&self) -> String {
        match self {
            FolderEdit::Create { name, .. } => format!("creating the folder {name}…"),
            FolderEdit::Rename { name, .. } => format!("renaming the folder to {name}…"),
            FolderEdit::Delete { name, .. } => format!("deleting the folder {name}…"),
            FolderEdit::Move { title, .. } => format!("moving {title}…"),
            FolderEdit::NewPlaylist { name, .. } => format!("creating {name}…"),
        }
    }

    /// What it says once the service took it.
    pub fn done(&self) -> String {
        match self {
            FolderEdit::Create { filing: None, .. } => "folder created".into(),
            FolderEdit::Create { name, .. } => format!("moved to {name}"),
            FolderEdit::Rename { .. } => "folder renamed".into(),
            FolderEdit::Delete { .. } => "folder deleted".into(),
            FolderEdit::Move {
                into: Some(into), ..
            } => format!("moved to {into}"),
            FolderEdit::Move { .. } => "moved out of the folder".into(),
            FolderEdit::NewPlaylist { name, into, .. } => format!("created {name} in {into}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_write_says_what_it_asks_and_what_the_service_took() {
        let entry = || Entry::Playlist("p1".into());
        let create = |filing| FolderEdit::Create {
            name: "Moods".into(),
            parent: None,
            filing,
        };
        let moved = |into: Option<&str>| FolderEdit::Move {
            entry: entry(),
            title: "Road".into(),
            folder: into.map(String::from),
            into: into.map(String::from),
        };
        let rename = FolderEdit::Rename {
            id: "f1".into(),
            name: "Calm".into(),
        };
        let delete = FolderEdit::Delete {
            id: "f1".into(),
            name: "Moods".into(),
        };
        let said = [
            create(None),
            create(Some(entry())),
            rename,
            delete,
            moved(Some("Calm")),
            moved(None),
            FolderEdit::NewPlaylist {
                name: "Deep".into(),
                folder: "f1".into(),
                into: "Moods".into(),
            },
        ]
        .map(|edit| format!("{} / {}", edit.asking(), edit.done()));
        assert_eq!(
            said,
            [
                "creating the folder Moods… / folder created",
                "creating the folder Moods… / moved to Moods",
                "renaming the folder to Calm… / folder renamed",
                "deleting the folder Moods… / folder deleted",
                "moving Road… / moved to Calm",
                "moving Road… / moved out of the folder",
                "creating Deep… / created Deep in Moods",
            ]
        );
    }
}
