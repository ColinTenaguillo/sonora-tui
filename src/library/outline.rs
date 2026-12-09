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

/// A playlist or a folder, by id, as a change to the folders names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Playlist(String),
    Folder(String),
}

impl Entry {
    pub fn of(filed: &Filed) -> Self {
        match filed {
            Filed::Playlist(id) => Entry::Playlist(id.clone()),
            Filed::Folder(folder) => Entry::Folder(folder.id.clone()),
        }
    }

    fn is(&self, filed: &Filed) -> bool {
        match (self, filed) {
            (Entry::Playlist(id), Filed::Playlist(other)) => id == other,
            (Entry::Folder(id), Filed::Folder(folder)) => *id == folder.id,
            _ => false,
        }
    }
}

/// A change to the folders the service confirmed. It is kept until the
/// service's own listing shows it, and played over every listing read
/// before then: Apple Music's trails a change by minutes, and would put
/// back on screen what was just moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// An empty folder, at the end of `parent` or of the top level.
    Add {
        id: String,
        name: String,
        parent: Option<String>,
    },
    Rename {
        id: String,
        name: String,
    },
    /// `entry` moved to the end of `folder`, or of the top level.
    Place {
        entry: Entry,
        folder: Option<String>,
    },
    /// A folder deleted, what it held moved to the folder around it.
    Dissolve(String),
    /// A playlist that left the library.
    Forget(String),
}

/// `outline` with `change` made, as the service will list it. A move into
/// a folder the outline does not know, of a folder it does not know, or of
/// a folder into itself, changes nothing: a listing without the folder
/// holds the truth.
pub fn apply(outline: &mut Vec<Filed>, change: &Change) {
    match change {
        Change::Add { id, name, parent } => add(outline, id, name, parent.as_deref()),
        Change::Rename { id, name } => {
            if let Some(folder) = folder_mut(outline, id) {
                folder.name.clone_from(name);
            }
        }
        Change::Place { entry, folder } => place(outline, entry, folder.as_deref()),
        Change::Dissolve(id) => dissolve(outline, id),
        Change::Forget(id) => drop(take(outline, &Entry::Playlist(id.clone()))),
    }
}

/// A new folder, empty, unless the outline has it already.
fn add(outline: &mut Vec<Filed>, id: &str, name: &str, parent: Option<&str>) {
    if folder_mut(outline, id).is_some() {
        return;
    }
    let (id, name) = (id.to_owned(), name.to_owned());
    let entries = Vec::new();
    attach(outline, Filed::Folder(Folder { id, name, entries }), parent);
}

/// `entry` at the end of `folder`, or of the top level: a playlist the
/// outline does not list yet is filed there all the same.
fn place(outline: &mut Vec<Filed>, entry: &Entry, folder: Option<&str>) {
    if !placeable(outline, entry, folder) {
        return;
    }
    let moved = match (take(outline, entry), entry) {
        (Some(moved), _) => moved,
        (None, Entry::Playlist(id)) => Filed::Playlist(id.clone()),
        (None, Entry::Folder(_)) => return,
    };
    attach(outline, moved, folder);
}

/// The folder `id` gone, what it held at the end of the folder around it.
fn dissolve(outline: &mut Vec<Filed>, id: &str) {
    let entry = Entry::Folder(id.to_owned());
    let parent = parent(outline, &entry).map(String::from);
    if let Some(Filed::Folder(folder)) = take(outline, &entry) {
        for inner in folder.entries {
            attach(outline, inner, parent.as_deref());
        }
    }
}

/// Plays the confirmed `changes` over a listing just read, oldest first,
/// and answers how many leading ones it showed already, which can be let
/// go: a listing shows a change only after those made before it.
pub fn settle(outline: &mut Vec<Filed>, changes: &[Change]) -> usize {
    let shown = (changes.iter())
        .take_while(|change| shows(outline, change))
        .count();
    for change in &changes[shown..] {
        apply(outline, change);
    }
    shown
}

fn shows(outline: &[Filed], change: &Change) -> bool {
    let known = |id: &str| path(outline, id).is_some();
    match change {
        Change::Add { id, .. } => known(id),
        Change::Rename { id, name } => {
            path(outline, id).and_then(|p| p.last().map(|f| f.name == *name)) == Some(true)
        }
        Change::Place {
            entry: Entry::Folder(id),
            ..
        } if !known(id) => false,
        Change::Place { entry, folder } => parent(outline, entry) == folder.as_deref(),
        Change::Dissolve(id) => !known(id),
        Change::Forget(id) => parent(outline, &Entry::Playlist(id.clone())).is_none(),
    }
}

/// The folder `entry` sits in: none at the top level, or where the
/// outline does not know it.
pub fn parent<'a>(outline: &'a [Filed], entry: &Entry) -> Option<&'a str> {
    folders(outline).find_map(|folder| match folder.entries.iter().any(|e| entry.is(e)) {
        true => Some(folder.id.as_str()),
        false => parent(&folder.entries, entry),
    })
}

/// What sits directly in the folder `id`, by id; nothing for a folder the
/// outline does not know.
pub fn inside(outline: &[Filed], id: &str) -> Vec<Entry> {
    let folder = path(outline, id).and_then(|path| path.last().copied());
    let entries = folder.map(|folder| folder.entries.iter().map(Entry::of));
    entries.into_iter().flatten().collect()
}

/// Every folder `entry` can be moved into, by id and by the names of the
/// folders around it and its own, as "A / B", each before the folders
/// inside it: all of them but, for a folder, itself and those inside it.
pub fn destinations(outline: &[Filed], entry: &Entry) -> Vec<(String, String)> {
    let mut found = Vec::new();
    list_destinations(outline, entry, None, &mut found);
    found
}

fn list_destinations(
    entries: &[Filed],
    moved: &Entry,
    around: Option<&str>,
    found: &mut Vec<(String, String)>,
) {
    for folder in folders(entries) {
        if matches!(moved, Entry::Folder(id) if *id == folder.id) {
            continue;
        }
        let path = match around {
            Some(around) => format!("{around} / {}", folder.name),
            None => folder.name.clone(),
        };
        found.push((folder.id.clone(), path.clone()));
        list_destinations(&folder.entries, moved, Some(&path), found);
    }
}

/// Whether `entry` can go into `folder`: a folder the outline knows, and
/// for a folder moved, one that is not it or inside it.
fn placeable(outline: &[Filed], entry: &Entry, folder: Option<&str>) -> bool {
    let into = folder.map(|id| path(outline, id));
    match (entry, into) {
        (_, Some(None)) => false,
        (Entry::Folder(moved), Some(Some(path))) => path.iter().all(|f| f.id != *moved),
        _ => true,
    }
}

fn folder_mut<'a>(entries: &'a mut [Filed], id: &str) -> Option<&'a mut Folder> {
    entries.iter_mut().find_map(|entry| match entry {
        Filed::Folder(folder) => match folder.id == id {
            true => Some(folder),
            false => folder_mut(&mut folder.entries, id),
        },
        Filed::Playlist(_) => None,
    })
}

/// Takes `entry` out of wherever it sits, with what it holds.
fn take(entries: &mut Vec<Filed>, entry: &Entry) -> Option<Filed> {
    if let Some(at) = entries.iter().position(|e| entry.is(e)) {
        return Some(entries.remove(at));
    }
    entries.iter_mut().find_map(|e| match e {
        Filed::Folder(folder) => take(&mut folder.entries, entry),
        Filed::Playlist(_) => None,
    })
}

/// Puts `entry` at the end of `folder`, or of the top level when the
/// outline has no such folder.
fn attach(outline: &mut Vec<Filed>, entry: Filed, folder: Option<&str>) {
    let holder = folder.and_then(|id| folder_mut(outline, id));
    match holder {
        Some(holder) => holder.entries.push(entry),
        None => outline.push(entry),
    }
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

    /// Each folder's name and what it holds, as `name[...]`, top level first.
    fn drawn(entries: &[Filed]) -> String {
        let each = entries.iter().map(|entry| match entry {
            Filed::Playlist(id) => id.clone(),
            Filed::Folder(f) => format!("{}[{}]", f.name, drawn(&f.entries)),
        });
        each.collect::<Vec<_>>().join(" ")
    }

    fn applied(changes: &[Change]) -> String {
        let mut outline = outline();
        for change in changes {
            apply(&mut outline, change);
        }
        drawn(&outline)
    }

    fn into(entry: Entry, folder: Option<&str>) -> Change {
        let folder = folder.map(String::from);
        Change::Place { entry, folder }
    }

    #[test]
    fn a_confirmed_change_shows_in_the_outline_as_the_service_will_list_it() {
        assert_eq!(drawn(&outline()), "p1 A[B[p3 p4] p2] p5");
        let made = |parent: Option<&str>| Change::Add {
            id: "x".into(),
            name: "X".into(),
            parent: parent.map(String::from),
        };
        assert_eq!(applied(&[made(Some("b"))]), "p1 A[B[p3 p4 X[]] p2] p5");
        assert_eq!(applied(&[made(None)]), "p1 A[B[p3 p4] p2] p5 X[]");
        assert_eq!(
            applied(&[made(None), made(None)]),
            "p1 A[B[p3 p4] p2] p5 X[]"
        );
        let renamed = Change::Rename {
            id: "b".into(),
            name: "Bee".into(),
        };
        assert_eq!(applied(&[renamed]), "p1 A[Bee[p3 p4] p2] p5");
        let playlist = |id: &str| Entry::Playlist(id.into());
        assert_eq!(
            applied(&[into(playlist("p1"), Some("b"))]),
            "A[B[p3 p4 p1] p2] p5"
        );
        assert_eq!(
            applied(&[into(playlist("p3"), None)]),
            "p1 A[B[p4] p2] p5 p3"
        );
        assert_eq!(
            applied(&[into(playlist("new"), Some("a"))]),
            "p1 A[B[p3 p4] p2 new] p5",
            "a playlist made after the reading"
        );
        let folder = |id: &str| Entry::Folder(id.into());
        assert_eq!(applied(&[into(folder("b"), None)]), "p1 A[p2] p5 B[p3 p4]");
        for ignored in [
            into(folder("a"), Some("b")),
            into(folder("a"), Some("a")),
            into(playlist("p1"), Some("gone")),
            into(folder("gone"), None),
        ] {
            assert_eq!(
                applied(std::slice::from_ref(&ignored)),
                drawn(&outline()),
                "{ignored:?}"
            );
        }
        let dissolved = Change::Dissolve("b".into());
        assert_eq!(applied(&[dissolved]), "p1 A[p2 p3 p4] p5");
        let dissolved = Change::Dissolve("a".into());
        assert_eq!(applied(&[dissolved]), "p1 p5 B[p3 p4] p2");
        let forgotten = Change::Forget("p3".into());
        assert_eq!(applied(&[forgotten]), "p1 A[B[p4] p2] p5");
    }

    #[test]
    fn a_reading_gets_the_changes_it_does_not_show_yet_and_lets_go_of_those_it_does() {
        let changes = [
            into(Entry::Playlist("p1".into()), Some("b")),
            Change::Rename {
                id: "a".into(),
                name: "Aye".into(),
            },
            into(Entry::Playlist("p5".into()), Some("a")),
        ];
        let mut behind = outline();
        assert_eq!(settle(&mut behind, &changes), 0);
        assert_eq!(drawn(&behind), "Aye[B[p3 p4 p1] p2 p5]");
        // The first shows: the service lists changes in the order made.
        let mut caught_up = outline();
        apply(&mut caught_up, &changes[0]);
        assert_eq!(settle(&mut caught_up, &changes), 1);
        assert_eq!(drawn(&caught_up), "Aye[B[p3 p4 p1] p2 p5]");
        let mut listed = caught_up.clone();
        assert_eq!(settle(&mut listed, &changes), 3);
        assert_eq!(drawn(&listed), drawn(&caught_up));
    }

    #[test]
    fn a_reading_shows_a_folder_made_or_dissolved_and_a_playlist_forgotten_once_it_lists_them() {
        let changes = [
            Change::Add {
                id: "c".into(),
                name: "C".into(),
                parent: None,
            },
            Change::Dissolve("b".into()),
            Change::Forget("p5".into()),
            // A folder the service never listed, which no reading shows.
            into(Entry::Folder("gone".into()), None),
        ];
        let mut behind = outline();
        assert_eq!(settle(&mut behind, &changes), 0);
        assert_eq!(drawn(&behind), "p1 A[p2 p3 p4] C[]");
        let mut listed = behind.clone();
        assert_eq!(settle(&mut listed, &changes), 3);
        assert_eq!(drawn(&listed), drawn(&behind));
    }

    #[test]
    fn a_folder_goes_in_any_folder_but_itself_and_those_inside_it_each_by_its_path() {
        let listed = |entry: Entry| {
            let found = destinations(&outline(), &entry).into_iter();
            found
                .map(|(id, path)| format!("{id}={path}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(listed(Entry::Playlist("p3".into())), ["a=A", "b=A / B"]);
        assert_eq!(listed(Entry::Folder("b".into())), ["a=A"]);
        assert!(listed(Entry::Folder("a".into())).is_empty());
    }

    #[test]
    fn only_the_playlists_inside_a_folder_are_filed() {
        let outline = outline();
        assert_eq!(filed(&outline), HashSet::from(["p2", "p3", "p4"]));
    }
}
