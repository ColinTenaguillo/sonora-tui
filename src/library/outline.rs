//! The folders a service files playlists into, read beside the flat list
//! of playlists rather than in place of it: every view that picks a
//! playlist still reads the whole list, and only Playlists lays them out
//! in their folders.

use std::collections::HashSet;

/// A playlist or a folder, where the service files it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filed {
    /// A playlist, by the id the playlist list knows it by.
    Playlist(String),
    Folder(Folder),
}

/// A folder of playlists, which may hold folders. It has no page on the
/// service, and nothing plays it on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// What sits directly inside, in the service's order.
    pub entries: Vec<Filed>,
}

impl Folder {
    /// The playlists and the folders directly inside.
    pub fn holding(&self) -> (usize, usize) {
        let folders = self.folders().count();
        (self.entries.len() - folders, folders)
    }

    /// The folders directly inside, in order.
    pub fn folders(&self) -> impl Iterator<Item = &Folder> {
        folders(&self.entries)
    }

    /// Every playlist inside, however deep, in the order a reader of the
    /// folder meets them.
    pub fn playlists(&self) -> Vec<&str> {
        let mut found = Vec::new();
        gather(&self.entries, &mut found);
        found
    }
}

/// The folders among `entries`, in order.
pub fn folders(entries: &[Filed]) -> impl Iterator<Item = &Folder> {
    entries.iter().filter_map(|entry| match entry {
        Filed::Folder(folder) => Some(folder),
        Filed::Playlist(_) => None,
    })
}

fn gather<'a>(entries: &'a [Filed], found: &mut Vec<&'a str>) {
    for entry in entries {
        match entry {
            Filed::Playlist(id) => found.push(id),
            Filed::Folder(folder) => gather(&folder.entries, found),
        }
    }
}

/// The folder with `id` in `outline`, the service's top level, and the
/// folders it sits in, outermost first: the folder itself is the last.
pub fn path<'a>(outline: &'a [Filed], id: &str) -> Option<Vec<&'a Folder>> {
    folders(outline).find_map(|folder| match folder.id == id {
        true => Some(vec![folder]),
        false => path(&folder.entries, id).map(|mut inner| {
            inner.insert(0, folder);
            inner
        }),
    })
}

/// Every playlist filed in a folder of `outline`: those Playlists leaves
/// to their folders rather than listing at the top.
pub fn filed(outline: &[Filed]) -> HashSet<&str> {
    folders(outline).flat_map(Folder::playlists).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist(id: &str) -> Filed {
        Filed::Playlist(id.into())
    }

    fn folder(id: &str, entries: Vec<Filed>) -> Filed {
        Filed::Folder(Folder {
            id: id.into(),
            name: id.to_uppercase(),
            entries,
        })
    }

    /// Two playlists at the top, around a folder holding one, and a
    /// folder in it holding two.
    fn outline() -> Vec<Filed> {
        vec![
            playlist("p1"),
            folder(
                "a",
                vec![
                    folder("b", vec![playlist("p3"), playlist("p4")]),
                    playlist("p2"),
                ],
            ),
            playlist("p5"),
        ]
    }

    #[test]
    fn a_folder_counts_what_it_holds_directly_and_lists_every_playlist_inside() {
        let outline = outline();
        let a = folders(&outline).next().expect("a folder");
        assert_eq!(a.holding(), (1, 1));
        assert_eq!(a.playlists(), ["p3", "p4", "p2"]);
        let b = a.folders().next().expect("a folder inside");
        assert_eq!((b.name.as_str(), b.holding()), ("B", (2, 0)));
    }

    #[test]
    fn a_folder_is_found_with_the_folders_around_it_outermost_first() {
        let outline = outline();
        let names = |id| path(&outline, id).map(|p| p.iter().map(|f| f.id.clone()).collect());
        assert_eq!(names("b"), Some(vec!["a".to_string(), "b".to_string()]));
        assert_eq!(names("a"), Some(vec!["a".to_string()]));
        assert_eq!(names("p2"), None, "a playlist is no folder");
        assert_eq!(names("gone"), None);
    }

    #[test]
    fn only_the_playlists_inside_a_folder_are_filed() {
        let outline = outline();
        assert_eq!(filed(&outline), HashSet::from(["p2", "p3", "p4"]));
    }
}
