//! Editing playlists: a track, or an album's or a playlist's tracks, into
//! one (`P`), a new one (`N`), a rename
//! (`m`), a deletion (`D`). Each asks something first -- which playlist,
//! what name, are you sure -- and the question is a small modal over the
//! view that takes the keys while it is up. Taking a track out (`x`) and
//! making one private or public (`V`) ask nothing, as each is undone as
//! easily, and live with the other keys.
//!
//! A track goes into or out of a playlist that takes tracks: the
//! account's own or one shared with it, never one it follows, a mix, or
//! one the service fills itself. Renaming, deleting and visibility are the
//! owner's alone. The service says which is which.
//!
//! The pick list is the one TIDAL's app shows: a search box, a "create"
//! row, then each playlist with its cover, its name and its size. A search
//! leaves only the playlists it finds, as in Sonora.

use crossterm::event::KeyCode;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::domain::TrackId;
use crate::library::Playlist;

use super::artwork::{Artwork, Shape};
use super::carousel::wide;
use super::folderedit::{Ask, FolderEdit};
use super::layout::centred;
use super::theme::Palette;
use super::{Queueable, RequestId};

/// What `P` puts into a playlist: the selected track, those picked, or
/// every track of the album or playlist whose card is selected, which the
/// card does not carry and the loop fetches once a playlist is picked.
#[derive(Debug, Clone, PartialEq)]
pub enum Addable {
    Track(TrackId),
    Tracks(Queueable),
    /// The tracks picked with `v`, each once, in the order of their list.
    Picked(Vec<TrackId>),
}

impl Addable {
    /// What a question calls it: its title in quotes, or how many tracks
    /// were picked, which is no name.
    fn called(&self, title: &str) -> String {
        match self {
            Addable::Picked(_) => title.to_owned(),
            Addable::Track(_) | Addable::Tracks(_) => format!("\"{title}\""),
        }
    }
}

/// The question up, and what has been typed or picked so far.
#[derive(Debug, Clone)]
pub enum Prompt {
    /// Which playlist takes `what`: those taking tracks that match
    /// `filter`. With none typed they come after a row that creates one,
    /// named in place once picked.
    AddTo {
        what: Addable,
        title: String,
        selected: usize,
        naming: Option<String>,
        filter: String,
        /// Whether keys go into the search box rather than the list.
        typing: bool,
    },
    /// Where the service keeps folders, Tab makes it an `Ask::New`. It
    /// goes in the folder `within`, by its id and the path drawn, or at
    /// the top.
    NewPlaylist {
        name: String,
        folders: bool,
        within: Option<(String, String)>,
    },
    Rename {
        uuid: String,
        name: String,
    },
    Delete {
        uuid: String,
        title: String,
    },
    Folder(super::folderedit::Ask),
    /// The M3U file or the folder of music a new playlist is made of.
    Import {
        path: String,
    },
    /// Where the playlist `uuid` is written as M3U8; `replacing` once a
    /// file there already waits on a yes.
    Export {
        uuid: String,
        title: String,
        path: String,
        replacing: bool,
    },
    /// The picture the playlist `uuid` takes as its cover; none takes its
    /// cover off, unless `kept` says why it cannot come off. `before` is
    /// the cover it shows as it is asked.
    Cover {
        uuid: String,
        title: String,
        path: String,
        before: Option<String>,
        kept: Option<&'static str>,
    },
    /// Whether the file of the track `id` goes from the disk, `file`
    /// being where it is.
    DeleteFile {
        id: crate::domain::TrackId,
        title: String,
        file: String,
    },
    /// Whether the server forgets the internet radio station `id`.
    RemoveStation {
        id: String,
        name: String,
    },
}

impl Prompt {
    /// Where `X` asks to write the playlist `uuid`, starting from `path`.
    pub fn export(uuid: String, title: String, path: String) -> Self {
        Prompt::Export {
            uuid,
            title,
            path,
            replacing: false,
        }
    }

    /// The pick list for `what`, as `P` opens it.
    pub fn add_to(what: Addable, title: String) -> Self {
        Prompt::AddTo {
            what,
            title,
            selected: 0,
            naming: None,
            filter: String::new(),
            typing: false,
        }
    }

    /// Whether the keys are text to it, of a name, a path or a search,
    /// rather than those of a list or of a question.
    pub fn typing(&self) -> bool {
        match self {
            Prompt::AddTo { naming, typing, .. } => *typing || naming.is_some(),
            Prompt::Folder(Ask::Move(pick)) => pick.typing || pick.naming.is_some(),
            Prompt::Export { replacing, .. } => !replacing,
            Prompt::Delete { .. }
            | Prompt::Folder(Ask::Delete { .. })
            | Prompt::DeleteFile { .. }
            | Prompt::RemoveStation { .. } => false,
            _ => true,
        }
    }
}

/// What the user decided, for the loop to send to the service.
#[derive(Debug, Clone)]
pub enum Edit {
    AddTo {
        uuid: String,
        title: String,
        what: Addable,
    },
    Create {
        name: String,
        then_add: Option<Addable>,
    },
    Rename {
        uuid: String,
        name: String,
    },
    Delete {
        uuid: String,
    },
    Visibility {
        uuid: String,
        public: bool,
    },
    Import {
        path: std::path::PathBuf,
    },
    Cover {
        uuid: String,
        image: Option<std::path::PathBuf>,
        before: Option<String>,
    },
    /// A playlist the server fills from `rules`.
    MakeSmart {
        request: RequestId,
        name: String,
        rules: Box<music::SmartRules>,
    },
    /// The playlist `uuid`, called `name` once saved, changed as `update`
    /// says.
    Rules {
        request: RequestId,
        uuid: String,
        name: String,
        update: Box<music::SmartPlaylistUpdate>,
    },
}

impl Edit {
    /// The request the rules' editor stays up on, for an edit that is a
    /// save of it.
    pub fn request(&self) -> Option<RequestId> {
        match self {
            Edit::MakeSmart { request, .. } | Edit::Rules { request, .. } => Some(*request),
            _ => None,
        }
    }
}

/// What a key did to the prompt.
#[derive(Debug)]
pub enum Outcome {
    Kept,
    /// The path typed cannot work, and why: said while the prompt stays up
    /// on it, to be put right.
    Refused(&'static str),
    Closed,
    Done(Edit),
    /// A write to the folders, which no playlist edit is.
    Folders(super::folderedit::FolderEdit),
    /// The playlist written to a file: an edit of nothing the service
    /// keeps.
    Export {
        uuid: String,
        title: String,
        path: std::path::PathBuf,
    },
    /// The file of a track deleted: no playlist edit, though it leaves
    /// every playlist.
    DeleteFile {
        id: crate::domain::TrackId,
        title: String,
    },
    /// A station removed: an edit of no playlist.
    RemoveStation {
        id: String,
        name: String,
    },
}

/// The playlists the list shows for `filter`, the closest first: all of
/// them for none.
fn shown<'a>(takers: &'a [Playlist], filter: &str) -> Vec<&'a Playlist> {
    super::fuzzy::ranked(takers.iter().enumerate(), filter, |p| {
        vec![p.title.as_str()]
    })
    .into_iter()
    .map(|(_, playlist)| playlist)
    .collect()
}

/// How many rows stand over the playlists: the one that creates one, which
/// a search leaves out so that Enter takes the first playlist it found.
fn fixed(filter: &str) -> usize {
    usize::from(filter.trim().is_empty())
}

/// The playlist lit in `P`'s list stays lit as those listed go from
/// `before` to `now`: another in its row would take what the next Enter
/// adds. One no longer listed takes the search with it, which leaves lit
/// the row that creates one: Enter there only asks for a name.
pub fn keep_lit(prompt: &mut Prompt, before: &[Playlist], now: &[Playlist]) {
    let Prompt::AddTo {
        selected, filter, ..
    } = prompt
    else {
        return;
    };
    let fixed = fixed(filter);
    let row = selected.checked_sub(fixed);
    let Some(lit) = row.and_then(|at| shown(before, filter).into_iter().nth(at)) else {
        return;
    };
    match shown(now, filter).iter().position(|p| p.uuid == lit.uuid) {
        Some(at) => *selected = at + fixed,
        None => {
            filter.clear();
            *selected = 0;
        }
    }
}

/// One key into the prompt. `takers` is the playlists that take tracks,
/// the ones `AddTo` lists.
pub fn on_key(prompt: &mut Prompt, key: KeyCode, takers: &[Playlist]) -> Outcome {
    match prompt {
        Prompt::AddTo {
            what,
            selected,
            naming: naming @ None,
            filter,
            typing,
            ..
        } => on_list_key(key, takers, what, selected, naming, filter, typing),
        Prompt::AddTo { what, naming, .. } => naming_key(what, naming, key),
        Prompt::NewPlaylist { name, within, .. } => {
            field_key(name, key, |name| new_playlist(name, within))
        }
        Prompt::Rename { uuid, name } => field_key(name, key, |name| {
            Outcome::Done(Edit::Rename {
                uuid: uuid.clone(),
                name: name.to_owned(),
            })
        }),
        Prompt::Import { path } => field_key(path, key, import),
        Prompt::Export {
            uuid,
            title,
            path,
            replacing,
        } => export_key(uuid, title, path, replacing, key),
        Prompt::Delete { uuid, .. } => {
            yes(key, || Outcome::Done(Edit::Delete { uuid: uuid.clone() }))
        }
        Prompt::Folder(ask) => folder_key(ask, key),
        Prompt::Cover {
            uuid,
            path,
            before,
            kept,
            ..
        } => cover_key(uuid, path, before, kept.is_none(), key),
        Prompt::DeleteFile { id, title, .. } => yes(key, || Outcome::DeleteFile {
            id: id.clone(),
            title: title.clone(),
        }),
        Prompt::RemoveStation { id, name } => yes(key, || Outcome::RemoveStation {
            id: id.clone(),
            name: name.clone(),
        }),
    }
}

/// A new playlist `name`, made in the folder `within` or at the top.
fn new_playlist(name: &str, within: &Option<(String, String)>) -> Outcome {
    let name = name.to_owned();
    match within.clone() {
        Some((folder, into)) => Outcome::Folders(FolderEdit::NewPlaylist { name, folder, into }),
        None => Outcome::Done(Edit::Create {
            name,
            then_add: None,
        }),
    }
}

/// An import of the file or of the folder at `path`, when there is one.
fn import(path: &str) -> Outcome {
    let path = crate::config::home_path(path);
    match missing(&path) {
        true => Outcome::Refused("there is no such file or folder"),
        false => Outcome::Done(Edit::Import { path }),
    }
}

/// Whether nothing is at `path`. One that may not be looked at is left to
/// the task that opens it, which says why it cannot.
fn missing(path: &std::path::Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

/// Said of a folder where a file is asked for.
const A_FOLDER: &str = "that is a folder: add a file name";

/// A key into the path of a cover. Enter with nothing typed takes the
/// cover off when it `comes_off`, where any other field waits for
/// something.
fn cover_key(
    uuid: &str,
    path: &mut String,
    before: &Option<String>,
    comes_off: bool,
    key: KeyCode,
) -> Outcome {
    let cover = |image| {
        Outcome::Done(Edit::Cover {
            uuid: uuid.to_owned(),
            image,
            before: before.clone(),
        })
    };
    match key {
        KeyCode::Enter if comes_off && path.trim().is_empty() => cover(None),
        _ => field_key(path, key, |path| {
            let picture = crate::config::home_path(path);
            match (picture.is_dir(), missing(&picture)) {
                (true, _) => Outcome::Refused(A_FOLDER),
                (_, true) => Outcome::Refused("there is no such file"),
                _ => cover(Some(picture)),
            }
        }),
    }
}

/// What a y to a deletion gives. Anything but a plain yes is a no: a
/// deletion is the one thing nothing takes back.
fn yes(key: KeyCode, then: impl FnOnce() -> Outcome) -> Outcome {
    match key {
        KeyCode::Char('y') => then(),
        _ => Outcome::Closed,
    }
}

/// A key into the pick list, before a name is asked for.
fn on_list_key(
    key: KeyCode,
    takers: &[Playlist],
    what: &Addable,
    selected: &mut usize,
    naming: &mut Option<String>,
    filter: &mut String,
    typing: &mut bool,
) -> Outcome {
    let fixed = fixed(filter);
    let rows = fixed + shown(takers, filter).len();
    match browse(key, rows, selected, filter, typing) {
        Browse::Kept => Outcome::Kept,
        Browse::Closed => Outcome::Closed,
        Browse::Picked if *selected < fixed => {
            *naming = Some(String::new());
            Outcome::Kept
        }
        Browse::Picked => match shown(takers, filter).get(*selected - fixed) {
            Some(p) => Outcome::Done(Edit::AddTo {
                uuid: p.uuid.clone(),
                title: p.title.clone(),
                what: what.clone(),
            }),
            // Nothing found: the search stays, to be typed again.
            None => Outcome::Kept,
        },
    }
}

/// What a key did to a pick list with a search box.
pub(super) enum Browse {
    Kept,
    Closed,
    /// Enter, on the row `selected`.
    Picked,
}

/// One key into a pick list of `rows` rows, the search box over them
/// filtering `filter` while `typing`.
pub(super) fn browse(
    key: KeyCode,
    rows: usize,
    selected: &mut usize,
    filter: &mut String,
    typing: &mut bool,
) -> Browse {
    // The list moves from the box too: a search that leaves three rows
    // should not need a second mode to pick one.
    let step = match (key, *typing) {
        (KeyCode::Down, _) | (KeyCode::Char('j'), false) => Some(true),
        (KeyCode::Up, _) | (KeyCode::Char('k'), false) => Some(false),
        _ => None,
    };
    match (step, key) {
        (Some(true), _) => *selected = (*selected + 1).min(rows.saturating_sub(1)),
        (Some(false), _) => *selected = selected.saturating_sub(1),
        (None, KeyCode::Enter) => return Browse::Picked,
        (None, KeyCode::Esc) => return back_out(selected, filter, typing),
        (None, _) => search_key(key, selected, filter, typing),
    }
    Browse::Kept
}

/// Esc backs out one step: the box, then the search, then the list.
fn back_out(selected: &mut usize, filter: &mut String, typing: &mut bool) -> Browse {
    match (*typing, filter.is_empty()) {
        (true, _) => *typing = false,
        (false, false) => {
            filter.clear();
            *selected = 0;
        }
        (false, true) => return Browse::Closed,
    }
    Browse::Kept
}

/// `/` opens the search box, in which a key types and Backspace rubs out,
/// the cursor going back to the first row.
fn search_key(key: KeyCode, selected: &mut usize, filter: &mut String, typing: &mut bool) {
    match (key, *typing) {
        (KeyCode::Char('/'), false) => *typing = true,
        (KeyCode::Char(c), true) => {
            filter.push(c);
            *selected = 0;
        }
        (KeyCode::Backspace, true) => {
            filter.pop();
            *selected = 0;
        }
        _ => {}
    }
}

/// A key into the name of the playlist the pick list's first row makes
/// for `what`.
fn naming_key(what: &Addable, naming: &mut Option<String>, key: KeyCode) -> Outcome {
    let Some(name) = naming.as_mut() else {
        return Outcome::Kept;
    };
    match typed(name, key) {
        Typed::Sent => Outcome::Done(Edit::Create {
            name: name.trim().to_owned(),
            then_add: Some(what.clone()),
        }),
        // Back to the list rather than out: the name was a second step,
        // so Esc undoes one.
        Typed::Left => {
            *naming = None;
            Outcome::Kept
        }
        Typed::Kept => Outcome::Kept,
    }
}

/// A key into where a playlist is written. A file already there is written
/// over only after a y: it may be the one the playlist was made from,
/// which named tracks the library lacks. Any other key goes back to the
/// path, to change it.
fn export_key(
    uuid: &str,
    title: &str,
    path: &mut String,
    replacing: &mut bool,
    key: KeyCode,
) -> Outcome {
    let to = |path: &str| Outcome::Export {
        uuid: uuid.to_owned(),
        title: title.to_owned(),
        path: crate::config::home_path(path),
    };
    if std::mem::take(replacing) {
        return match key {
            KeyCode::Char('y') => to(path.trim()),
            _ => Outcome::Kept,
        };
    }
    field_key(path, key, |path| {
        *replacing = crate::config::home_path(path).is_file();
        match (*replacing, no_place(path)) {
            (true, _) => Outcome::Kept,
            (false, Some(why)) => Outcome::Refused(why),
            (false, None) => to(path),
        }
    })
}

/// Why no file can be made at `path`: it is a folder, or in one that is not
/// there. A name alone is in the folder the app was started in.
fn no_place(path: &str) -> Option<&'static str> {
    if crate::config::home_path(path).is_dir() {
        return Some(A_FOLDER);
    }
    let last = path.rfind(std::path::is_separator)?;
    let folder = crate::config::home_path(&path[..=last]);
    missing(&folder).then_some("there is no such folder to write it in")
}

/// `title` as the name of a file: no separator to make folders of it,
/// nor a character Windows refuses in one.
pub fn file_name(title: &str) -> String {
    let refused = |c: char| r#"/\:*?"<>|"#.contains(c) || c.is_control();
    title
        .chars()
        .map(|c| if refused(c) { '_' } else { c })
        .collect()
}

/// A key into a prompt that is one field: Enter sends what `sent` makes
/// of the text, trimmed, and Esc closes it.
fn field_key(text: &mut String, key: KeyCode, sent: impl FnOnce(&str) -> Outcome) -> Outcome {
    match typed(text, key) {
        Typed::Sent => sent(text.trim()),
        Typed::Left => Outcome::Closed,
        Typed::Kept => Outcome::Kept,
    }
}

pub(super) enum Typed {
    Kept,
    /// Enter on a non-blank name.
    Sent,
    /// Esc.
    Left,
}

pub(super) fn typed(text: &mut String, key: KeyCode) -> Typed {
    match key {
        KeyCode::Char(c) => {
            text.push(c);
            Typed::Kept
        }
        KeyCode::Backspace => {
            text.pop();
            Typed::Kept
        }
        KeyCode::Enter if !text.trim().is_empty() => Typed::Sent,
        KeyCode::Esc => Typed::Left,
        _ => Typed::Kept,
    }
}

/// The columns a box `width` wide leaves inside its borders and its
/// padding, cut to `area` as a box is.
pub(super) fn inside(area: Rect, width: u16) -> usize {
    usize::from(width.min(area.width)).saturating_sub(2 + 2)
}

/// `text` in `room` columns: its end, where the typing is, when it is
/// wider.
pub(super) fn typing_end(text: &str, room: usize) -> String {
    if wide(text) <= room {
        return text.to_owned();
    }
    // One of the columns is the "…"'s.
    let ends = text.char_indices().rev().map(|(at, _)| &text[at..]);
    let end = ends.take_while(|end| wide(end) < room).last();
    format!("…{}", end.unwrap_or_default())
}

/// What a box says of itself, in lines of `inside` columns: the last three
/// of a long reason, as the rows need the room and an error ends with what
/// went wrong, after the path or the address it went wrong at. Of a word
/// longer than a line, its end too.
pub(super) fn note_lines(said: &str, inside: usize, palette: &Palette) -> Vec<Line<'static>> {
    let word = |word: &str| vec![Span::styled(typing_end(word, inside), palette.subtitle())];
    let words = said.split(char::is_whitespace).map(word);
    let mut lines = super::layout::wrapped(words.collect(), 1, inside as u16);
    lines.split_off(lines.len().saturating_sub(3))
}

/// The pick list's shape: each row is two lines, a cover beside them.
const ROW: u16 = 2;
const COVER_COLS: u16 = 5;
const WIDTH: u16 = 62;
/// Title, blank, the search box, blank.
const HEAD: u16 = 1 + 1 + 3 + 1;

pub(super) fn frame_block(palette: &Palette, title: &'static str) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(palette.rule())
        .padding(ratatui::widgets::Padding::horizontal(1))
        .title(title)
        .title_style(palette.page_heading())
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    prompt: &Prompt,
    takers: &[Playlist],
    artwork: Option<&mut Artwork>,
) {
    if let Prompt::AddTo {
        what,
        title,
        selected,
        naming: None,
        filter,
        typing,
    } = prompt
    {
        let adding = what.called(title);
        return render_list(
            frame, area, palette, &adding, *selected, filter, *typing, takers, artwork,
        );
    }
    if let Prompt::Folder(Ask::Move(pick @ super::folderpick::Pick { naming: None, .. })) = prompt {
        return super::folderpick::render(frame, area, palette, pick);
    }
    let lines = question(prompt, inside(area, WIDTH), palette);
    let modal = centred(area, WIDTH, lines.len() as u16 + 2);
    if modal.width < 4 || modal.height < 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(frame_block(palette, heading(prompt))),
        modal,
    );
}

/// Tab in a new playlist's prompt, where the service keeps folders, makes
/// it one for a folder, keeping the name typed and the folder it goes in,
/// and back. Whether it did.
pub fn swap_kind(prompt: &mut Prompt) -> bool {
    let swapped = match prompt {
        Prompt::NewPlaylist {
            name,
            folders: true,
            within,
        } => Prompt::Folder(Ask::New {
            name: std::mem::take(name),
            within: within.take(),
        }),
        Prompt::Folder(Ask::New { name, within }) => Prompt::NewPlaylist {
            name: std::mem::take(name),
            folders: true,
            within: within.take(),
        },
        _ => return false,
    };
    *prompt = swapped;
    true
}

/// What heads a prompt's frame: what it is about.
fn heading(prompt: &Prompt) -> &'static str {
    match prompt {
        Prompt::DeleteFile { .. } => " File ",
        Prompt::RemoveStation { .. } => " Station ",
        Prompt::Folder(_) => " Folder ",
        _ => " Playlist ",
    }
}

/// A field being typed in, after its label, in a box `inside` columns wide.
fn field_line(label: &str, text: &str, inside: usize, palette: &Palette) -> Line<'static> {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    // The ": " and the cursor are beside it too.
    let room = inside.saturating_sub(label.len() + 2 + 1);
    Line::from(vec![
        Span::raw(format!("{label}: ")),
        Span::styled(typing_end(text, room), bold),
        Span::styled("_", palette.subtitle()),
    ])
}

/// One key into a question about the folders.
fn folder_key(ask: &mut Ask, key: KeyCode) -> Outcome {
    match ask {
        Ask::New { name, within } => field_key(name, key, |name| {
            Outcome::Folders(FolderEdit::Create {
                name: name.to_owned(),
                parent: within.as_ref().map(|(id, _)| id.clone()),
                filing: None,
            })
        }),
        Ask::Move(pick) => super::folderpick::on_key(pick, key),
        Ask::Rename { id, name } => field_key(name, key, |name| {
            Outcome::Folders(FolderEdit::Rename {
                id: id.clone(),
                name: name.to_owned(),
            })
        }),
        Ask::Delete { id, name } => yes(key, || {
            Outcome::Folders(FolderEdit::Delete {
                id: id.clone(),
                name: name.clone(),
            })
        }),
    }
}

/// What a question about the folders asks, line by line.
fn folder_question(ask: &Ask, inside: usize, palette: &Palette) -> Vec<Line<'static>> {
    let field = |label: &str, text: &str| field_line(label, text, inside, palette);
    match ask {
        Ask::New { name, within } => vec![
            Line::from(match within {
                Some((_, path)) => format!("New folder in {path}"),
                None => "New folder".into(),
            }),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled(
                "Enter to create, Tab for a playlist, Esc to close.",
                palette.subtitle(),
            ),
        ],
        // The pick list draws itself: this is the name of a new folder.
        Ask::Move(pick) => vec![
            Line::from(format!("Move \"{}\" to a new folder", pick.title)),
            Line::from(""),
            field("name", pick.naming.as_deref().unwrap_or_default()),
            Line::from(""),
            Line::styled(
                "Enter to create and move, Esc to go back.",
                palette.subtitle(),
            ),
        ],
        Ask::Rename { name, .. } => vec![
            Line::from("Rename the folder"),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled("Enter to rename, Esc to close.", palette.subtitle()),
        ],
        Ask::Delete { name, .. } => vec![
            Line::from(format!("Delete \"{name}\"?")),
            Line::from(""),
            Line::from("The playlists in it stay in your library."),
            Line::from(""),
            Line::styled("y to delete, anything else to keep it.", palette.subtitle()),
        ],
    }
}

/// What a prompt other than the pick list asks, line by line, in a box
/// `inside` columns wide.
fn question(prompt: &Prompt, inside: usize, palette: &Palette) -> Vec<Line<'static>> {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let field = |label: &str, text: &str| field_line(label, text, inside, palette);
    match prompt {
        Prompt::AddTo {
            what,
            title,
            naming: Some(name),
            ..
        } => vec![
            Line::from(format!("A new playlist for {}", what.called(title))),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled(
                "Enter to create and add, Esc to go back.",
                palette.subtitle(),
            ),
        ],
        Prompt::NewPlaylist {
            name,
            folders,
            within,
        } => vec![
            Line::from(match within {
                Some((_, path)) => format!("New playlist in {path}"),
                None => "New playlist".into(),
            }),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled(
                match folders {
                    true => "Enter to create, Tab for a folder, Esc to close.",
                    false => "Enter to create, Esc to close.",
                },
                palette.subtitle(),
            ),
        ],
        Prompt::Rename { name, .. } => vec![
            Line::from("Rename the playlist"),
            Line::from(""),
            field("name", name),
            Line::from(""),
            Line::styled("Enter to rename, Esc to close.", palette.subtitle()),
        ],
        Prompt::Delete { title, .. } => vec![
            Line::from(format!("Delete \"{title}\"?")),
            Line::from(""),
            Line::from("The service cannot take this back."),
            Line::from(""),
            Line::styled("y to delete, anything else to keep it.", palette.subtitle()),
        ],
        Prompt::Folder(ask) => folder_question(ask, inside, palette),
        Prompt::DeleteFile { title, file, .. } => vec![
            Line::from(format!("Delete \"{title}\" from the disk?")),
            Line::from(""),
            Line::styled(typing_end(file, inside), bold),
            Line::from(""),
            Line::from("It cannot be brought back, and leaves every playlist."),
            Line::styled(
                "y to delete it, anything else to keep it.",
                palette.subtitle(),
            ),
        ],
        Prompt::RemoveStation { name, .. } => vec![
            Line::from(format!("Remove \"{name}\"?")),
            Line::from(""),
            Line::from("The server forgets the station."),
            Line::from(""),
            Line::styled(
                "y to remove it, anything else to keep it.",
                palette.subtitle(),
            ),
        ],
        Prompt::Import { path } => vec![
            Line::from("A new playlist from a file"),
            Line::from(""),
            field("file or folder", path),
            Line::from(""),
            Line::styled(
                "An M3U file, or a folder of music and those inside it.",
                palette.subtitle(),
            ),
            Line::styled("Enter to read it, Esc to close.", palette.subtitle()),
        ],
        Prompt::Export {
            title,
            path,
            replacing,
            ..
        } => {
            let [there, keys] = export_hint(*replacing);
            vec![
                Line::from(format!("Write \"{title}\" to a file")),
                Line::from(""),
                field("file", path),
                Line::styled(there, palette.subtitle()),
                Line::styled(keys, palette.subtitle()),
            ]
        }
        Prompt::Cover {
            title, path, kept, ..
        } => cover_question(title, field("picture", path), *kept, palette),
        Prompt::AddTo { .. } => unreachable!("drawn by render_list"),
    }
}

/// The two lines under the path of an export: the box cuts a longer one.
/// The first is blank rather than missing when no file would be written
/// over: the box, centred, would move under the path being typed.
fn export_hint(replacing: bool) -> [&'static str; 2] {
    match replacing {
        true => [
            "A file is there already.",
            "y to write over it, any other key to change the path.",
        ],
        false => ["", "Enter to write it as M3U8, Esc to close."],
    }
}

/// What the prompt for a cover asks. Why the cover cannot come off, when
/// it cannot, has a line of its own: the box cuts a longer one.
fn cover_question(
    title: &str,
    picture: Line<'static>,
    kept: Option<&'static str>,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let said = |text: &'static str| Line::styled(text, palette.subtitle());
    let taking_off = match kept {
        Some(why) => vec![said("A JPEG, PNG or WebP file."), said(why)],
        None => vec![said("A JPEG, PNG or WebP file. With none, the cover goes.")],
    };
    let mut lines = vec![
        Line::from(format!("A cover for \"{title}\"")),
        Line::from(""),
        picture,
        Line::from(""),
    ];
    lines.extend(taking_off);
    lines.push(said("Enter to set it, Esc to close."));
    lines
}

#[allow(clippy::too_many_arguments)]
fn render_list(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    adding: &str,
    selected: usize,
    filter: &str,
    typing: bool,
    takers: &[Playlist],
    mut artwork: Option<&mut Artwork>,
) {
    let listed = shown(takers, filter);
    let fixed = fixed(filter);
    let rows = fixed + listed.len();
    // As tall as every row wants, within the screen, whatever the search
    // leaves out: centred, the box would move under what is typed, and the
    // covers behind it be sent again over its own. One row creates a playlist;
    // the hint takes a line.
    let all = 1 + takers.len();
    let wanted = HEAD + all as u16 * ROW + 1 + 2;
    let modal = centred(area, WIDTH, wanted.min(area.height.saturating_sub(2)));
    if modal.width < 12 || modal.height < HEAD + ROW + 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    let block = frame_block(palette, " Playlist ");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let heading = Paragraph::new(Line::from(format!("Add {adding} to a playlist")));
    frame.render_widget(heading, Rect { height: 1, ..inner });
    super::inputbox::render(
        frame,
        Rect {
            y: inner.y + 2,
            height: 3,
            ..inner
        },
        palette,
        "Search, with /",
        filter,
        typing,
    );

    // The window of rows that keeps the selection on screen.
    let body = Rect {
        y: inner.y + HEAD,
        height: inner.height.saturating_sub(HEAD + 1),
        ..inner
    };
    if rows == 0 {
        frame.render_widget(Paragraph::new("No matches").style(palette.subtitle()), body);
    }
    let fit = (body.height / ROW).max(1) as usize;
    let first = selected
        .saturating_sub(fit - 1)
        .min(rows.saturating_sub(fit));
    for (slot, row) in (first..rows.min(first + fit)).enumerate() {
        let y = body.y + slot as u16 * ROW;
        let cover = Rect {
            x: body.x,
            y,
            width: COVER_COLS,
            height: ROW,
        };
        let text_area = Rect {
            x: body.x + COVER_COLS + 1,
            y,
            width: body.width.saturating_sub(COVER_COLS + 1),
            height: ROW,
        };
        let style = match row == selected {
            true => Style::default().bg(palette.selection),
            false => Style::default(),
        };
        // None on the create row.
        let playlist = row.checked_sub(fixed).map(|at| listed[at]);
        let (name, detail) = match playlist {
            None => ("Create a playlist".to_string(), String::new()),
            Some(p) => (
                p.title.clone(),
                super::carousel::collection_detail(p.track_count, p.duration),
            ),
        };
        let url = playlist.and_then(|p| p.cover.as_ref());
        let drawn = match (url, artwork.as_deref_mut()) {
            // Whole: its box is wider than a square, not cut by an edge.
            (Some(url), Some(art)) => {
                art.render_cut(frame, cover, url, Shape::Square, cover.into())
            }
            _ => false,
        };
        if !drawn {
            // A plus for the create row, a blank sleeve for a playlist
            // whose cover has not arrived.
            let glyph = match playlist {
                None => " + ",
                Some(_) => "   ",
            };
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(glyph, palette.accent_text().add_modifier(Modifier::BOLD)),
                    Line::from(""),
                ])
                .alignment(Alignment::Center),
                cover,
            );
        }
        frame.render_widget(
            Paragraph::new(vec![
                Line::styled(name, style.add_modifier(Modifier::BOLD)),
                Line::styled(detail, style.patch(palette.subtitle())),
            ]),
            text_area,
        );
    }
    // Short enough for the box: the long form was cut at "Esc to".
    let hint = match typing {
        true => "type to search · ↑↓ move · Enter pick · Esc leave the box",
        false => "j/k move · Enter pick · / search · Esc close",
    };
    frame.render_widget(
        Paragraph::new(Line::styled(hint, palette.subtitle())),
        Rect {
            y: inner.y + inner.height.saturating_sub(1),
            height: 1,
            ..inner
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned() -> Vec<Playlist> {
        let mut a = Playlist::sample("Mine", 3);
        a.uuid = "a".into();
        let mut b = Playlist::sample("Also mine", 9);
        b.uuid = "b".into();
        vec![a, b]
    }

    fn adding() -> Prompt {
        Prompt::add_to(Addable::Track(TrackId("t1".into())), "A Song".into())
    }

    #[test]
    fn in_the_search_box_the_list_keys_are_letters() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('/'), &lists);
        for c in "jk/".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        match &p {
            Prompt::AddTo {
                filter,
                selected,
                typing,
                ..
            } => {
                assert_eq!(filter, "jk/");
                assert_eq!(*selected, 0, "the selection did not move");
                assert!(*typing);
            }
            _ => panic!("still adding"),
        }
    }

    #[test]
    fn picking_a_playlist_adds_to_it_and_the_first_row_makes_a_new_one() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('j'), &lists);
        on_key(&mut p, KeyCode::Char('j'), &lists);
        on_key(&mut p, KeyCode::Char('j'), &lists);
        assert!(
            matches!(p, Prompt::AddTo { selected: 2, .. }),
            "stops at the last row"
        );
        match on_key(&mut p, KeyCode::Enter, &lists) {
            Outcome::Done(Edit::AddTo { uuid, title, what }) => {
                assert_eq!(
                    (uuid.as_str(), title.as_str(), what),
                    ("b", "Also mine", Addable::Track(TrackId("t1".into())))
                );
            }
            other => panic!("expected an add, got {other:?}"),
        }

        let mut p = adding();
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &lists),
            Outcome::Kept
        ));
        for c in "Road".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        assert!(
            matches!(on_key(&mut p, KeyCode::Esc, &lists), Outcome::Kept),
            "Esc backs out of the name"
        );
        assert!(matches!(p, Prompt::AddTo { naming: None, .. }));
        on_key(&mut p, KeyCode::Enter, &lists);
        for c in "Road".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        match on_key(&mut p, KeyCode::Enter, &lists) {
            Outcome::Done(Edit::Create { name, then_add }) => {
                assert_eq!(name, "Road");
                assert_eq!(then_add, Some(Addable::Track(TrackId("t1".into()))));
            }
            other => panic!("expected a create, got {other:?}"),
        }
    }

    #[test]
    fn the_search_box_narrows_the_list_and_esc_backs_out_a_step_at_a_time() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('/'), &lists);
        for c in "also".chars() {
            on_key(&mut p, KeyCode::Char(c), &lists);
        }
        assert!(matches!(&p, Prompt::AddTo { filter, typing: true, .. } if filter == "also"));
        // Down stops on the one match: no row creates one over it.
        on_key(&mut p, KeyCode::Down, &lists);
        on_key(&mut p, KeyCode::Down, &lists);
        assert!(
            matches!(p, Prompt::AddTo { selected: 0, .. }),
            "one match, so one row"
        );
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &lists),
            Outcome::Done(Edit::AddTo { uuid, .. }) if uuid == "b"
        ));

        let mut p = adding();
        on_key(&mut p, KeyCode::Char('/'), &lists);
        on_key(&mut p, KeyCode::Char('m'), &lists);
        assert!(
            matches!(on_key(&mut p, KeyCode::Esc, &lists), Outcome::Kept),
            "out of the box"
        );
        assert!(matches!(&p, Prompt::AddTo { typing: false, filter, .. } if filter == "m"));
        assert!(
            matches!(on_key(&mut p, KeyCode::Esc, &lists), Outcome::Kept),
            "the search cleared"
        );
        assert!(matches!(&p, Prompt::AddTo { filter, .. } if filter.is_empty()));
        assert!(matches!(
            on_key(&mut p, KeyCode::Esc, &lists),
            Outcome::Closed
        ));
    }

    #[test]
    fn k_and_up_move_back_and_a_letter_in_the_list_is_not_typed() {
        let lists = owned();
        let mut p = adding();
        on_key(&mut p, KeyCode::Char('j'), &lists);
        on_key(&mut p, KeyCode::Down, &lists);
        on_key(&mut p, KeyCode::Char('k'), &lists);
        assert!(matches!(p, Prompt::AddTo { selected: 1, .. }));
        on_key(&mut p, KeyCode::Up, &lists);
        on_key(&mut p, KeyCode::Up, &lists);
        assert!(
            matches!(p, Prompt::AddTo { selected: 0, .. }),
            "stops at create"
        );
        on_key(&mut p, KeyCode::Char('x'), &lists);
        assert!(matches!(&p, Prompt::AddTo { filter, .. } if filter.is_empty()));

        // In the box, j is a letter and Backspace takes one off and starts
        // the list over.
        on_key(&mut p, KeyCode::Char('/'), &lists);
        on_key(&mut p, KeyCode::Char('m'), &lists);
        on_key(&mut p, KeyCode::Char('j'), &lists);
        assert!(matches!(&p, Prompt::AddTo { filter, .. } if filter == "mj"));
        on_key(&mut p, KeyCode::Backspace, &lists);
        on_key(&mut p, KeyCode::Down, &lists);
        assert!(matches!(p, Prompt::AddTo { selected: 1, .. }));
        on_key(&mut p, KeyCode::Backspace, &lists);
        assert!(
            matches!(&p, Prompt::AddTo { filter, selected: 0, .. } if filter.is_empty()),
            "{p:?}"
        );
    }

    #[test]
    fn a_name_a_path_and_a_search_are_typed_and_a_list_or_a_question_is_not() {
        use crate::shell::folderpick::Pick;
        let playlist = crate::library::outline::Entry::Playlist("a".into());
        let filing = Pick::new(playlist, "Mine".into(), Vec::new(), None);
        // The row that makes a new one is the first here, the second there.
        let lists = [
            (adding(), vec![KeyCode::Enter]),
            (
                Prompt::Folder(Ask::Move(filing)),
                vec![KeyCode::Down, KeyCode::Enter],
            ),
        ];
        for (mut p, new_one) in lists {
            assert!(!p.typing(), "a list: {p:?}");
            on_key(&mut p, KeyCode::Char('/'), &[]);
            assert!(p.typing(), "its search: {p:?}");
            on_key(&mut p, KeyCode::Esc, &[]);
            assert!(!p.typing(), "the list again: {p:?}");
            for code in new_one {
                on_key(&mut p, code, &[]);
            }
            assert!(p.typing(), "a name: {p:?}");
        }
        let export = |replacing| Prompt::Export {
            uuid: "a".into(),
            title: "Mine".into(),
            path: "mine.m3u8".into(),
            replacing,
        };
        assert!(export(false).typing(), "a path");
        let (id, name) = ("a".to_owned(), "Mine".to_owned());
        for question in [
            export(true),
            Prompt::Delete {
                uuid: id.clone(),
                title: name.clone(),
            },
            Prompt::Folder(Ask::Delete {
                id: id.clone(),
                name: name.clone(),
            }),
            Prompt::RemoveStation { id, name },
        ] {
            assert!(!question.typing(), "{question:?}");
        }
    }

    #[test]
    fn a_cover_is_the_picture_at_the_path_typed_and_nothing_typed_takes_it_off() {
        let cover = |path: &str| Prompt::Cover {
            uuid: "a".into(),
            title: "Mine".into(),
            path: path.into(),
            before: Some("old".into()),
            kept: None,
        };
        // `~` is a home folder of the tests' own, but on Windows the user's:
        // the picture is in the temporary folder there.
        let (typed, folder) = match cfg!(windows) {
            true => (
                std::env::temp_dir().display().to_string(),
                std::env::temp_dir(),
            ),
            false => ("~".into(), std::env::home_dir().expect("a home")),
        };
        std::fs::create_dir_all(&folder).expect("a folder");
        let sleeve = folder.join(format!("sleeve-{}.png", std::process::id()));
        std::fs::write(&sleeve, "").expect("a file");
        let mut p = cover(&format!("{typed}/sleeve-{}.pn", std::process::id()));
        on_key(&mut p, KeyCode::Char('g'), &[]);
        let set = on_key(&mut p, KeyCode::Enter, &[]);
        std::fs::remove_file(&sleeve).expect("removed");
        assert!(
            matches!(
                &set,
                Outcome::Done(Edit::Cover { uuid, image: Some(at), before })
                    if uuid == "a" && *at == sleeve && before.as_deref() == Some("old")
            ),
            "{set:?}"
        );
        let mut p = cover(" x");
        on_key(&mut p, KeyCode::Backspace, &[]);
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &[]),
            Outcome::Done(Edit::Cover { uuid, image: None, before })
                if uuid == "a" && before.as_deref() == Some("old")
        ));
        let left = on_key(&mut cover("x"), KeyCode::Esc, &[]);
        assert!(matches!(left, Outcome::Closed), "{left:?}");
        let buf = crate::shell::geometry::draw(90, 30, |f, a, pal| {
            render(f, a, pal, &cover("~/a.png"), &[], None)
        });
        let text = crate::shell::geometry::text(&buf);
        for line in [
            "A cover for \"Mine\"",
            "picture: ~/a.png_",
            "A JPEG, PNG or WebP file. With none, the cover goes.",
            "Enter to set it, Esc to close.",
        ] {
            assert!(text.contains(line), "{line}: {text}");
        }
    }

    #[test]
    fn a_cover_that_cannot_come_off_waits_for_a_path_and_says_why() {
        let kept = "This playlist has no cover of yours to take off.";
        let mut p = Prompt::Cover {
            uuid: "a".into(),
            title: "Mine".into(),
            path: " ".into(),
            before: None,
            kept: Some(kept),
        };
        let waited = on_key(&mut p, KeyCode::Enter, &[]);
        assert!(matches!(waited, Outcome::Kept), "{waited:?}");
        let buf =
            crate::shell::geometry::draw(90, 30, |f, a, pal| render(f, a, pal, &p, &[], None));
        let text = crate::shell::geometry::text(&buf);
        for line in ["A JPEG, PNG or WebP file.", kept, "Enter to set it"] {
            assert!(text.contains(line), "{line}: {text}");
        }
        assert!(!text.contains("the cover goes"), "{text}");
        // Any file will do: whether it is a picture is seen as it is read.
        let there = std::env::current_exe().expect("a file");
        for c in there.to_string_lossy().chars() {
            on_key(&mut p, KeyCode::Char(c), &[]);
        }
        let set = on_key(&mut p, KeyCode::Enter, &[]);
        let given = matches!(&set, Outcome::Done(Edit::Cover { image: Some(_), .. }));
        assert!(given, "a picture still replaces it: {set:?}");
    }

    #[test]
    fn a_blank_name_is_not_sent_and_a_deletion_needs_a_plain_y() {
        let mut p = Prompt::NewPlaylist {
            name: "  ".into(),
            folders: false,
            within: None,
        };
        assert!(matches!(on_key(&mut p, KeyCode::Enter, &[]), Outcome::Kept));
        on_key(&mut p, KeyCode::Char('R'), &[]);
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &[]),
            Outcome::Done(Edit::Create { name, then_add: None }) if name == "R"
        ));
        let mut p = Prompt::Rename {
            uuid: "a".into(),
            name: "Mine".into(),
        };
        on_key(&mut p, KeyCode::Backspace, &[]);
        on_key(&mut p, KeyCode::Char('x'), &[]);
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &[]),
            Outcome::Done(Edit::Rename { name, .. }) if name == "Minx"
        ));
        let mut p = Prompt::Delete {
            uuid: "a".into(),
            title: "Mine".into(),
        };
        assert!(
            matches!(on_key(&mut p, KeyCode::Enter, &[]), Outcome::Closed),
            "Enter is not a yes"
        );
        assert!(matches!(
            on_key(&mut p, KeyCode::Char('y'), &[]),
            Outcome::Done(Edit::Delete { uuid }) if uuid == "a"
        ));
    }

    #[test]
    fn a_path_is_sent_with_the_home_folder_spelt_out_and_a_blank_one_is_not() {
        let home = std::env::home_dir().expect("a home");
        // The tests have one of their own, which may not be made yet.
        std::fs::create_dir_all(&home).expect("a home");
        // Spaces around it are not part of it: the ~ is still the home.
        let mut p = Prompt::Import { path: " ~".into() };
        for c in "/ ".chars() {
            on_key(&mut p, KeyCode::Char(c), &[]);
        }
        assert!(matches!(
            on_key(&mut p, KeyCode::Enter, &[]),
            Outcome::Done(Edit::Import { path }) if path == home
        ));
        // A name alone is a file where the app was started.
        let file = format!("Mine-{}.m3u", std::process::id());
        let named = [
            (format!("~/{file}8"), home.join(&file)),
            (format!("{file}8"), file.into()),
        ];
        for (typed, wanted) in named {
            let mut p = Prompt::export("a".into(), "Mine".into(), typed);
            on_key(&mut p, KeyCode::Backspace, &[]);
            assert!(matches!(
                on_key(&mut p, KeyCode::Enter, &[]),
                Outcome::Export { uuid, title, path } if uuid == "a" && title == "Mine" && path == wanted
            ));
        }
        let mut p = Prompt::Import { path: " ".into() };
        assert!(matches!(on_key(&mut p, KeyCode::Enter, &[]), Outcome::Kept));
        assert!(matches!(on_key(&mut p, KeyCode::Esc, &[]), Outcome::Closed));
    }

    #[test]
    fn a_file_already_there_is_written_over_only_after_a_y() {
        // It may be the very file the playlist was made from, which named
        // tracks the library lacks, and writing it would lose them.
        let there = std::env::temp_dir().join(format!("sonora-there-{}.m3u8", std::process::id()));
        std::fs::write(&there, "#EXTM3U\n").expect("a file");
        let typed = there.to_string_lossy().into_owned();
        let mut p = Prompt::export("a".into(), "Mine".into(), typed);
        let draw = |p: &Prompt| {
            let buf =
                crate::shell::geometry::draw(90, 30, |f, a, pal| render(f, a, pal, p, &[], None));
            crate::shell::geometry::text(&buf)
        };
        // Anything but y goes back to the path, which is kept to change: Enter
        // too, which asked the question and is easily pressed twice.
        for no in [KeyCode::Enter, KeyCode::Esc] {
            assert!(matches!(on_key(&mut p, KeyCode::Enter, &[]), Outcome::Kept));
            let asked = draw(&p);
            for line in [
                "A file is there already.",
                "y to write over it, any other key to change the path.",
            ] {
                assert!(asked.contains(line), "{line}: {asked}");
            }
            let answered = on_key(&mut p, no, &[]);
            assert!(matches!(answered, Outcome::Kept), "{no:?}: {answered:?}");
            let back = draw(&p);
            assert!(!back.contains("already"), "{no:?}: {back}");
            let rows = |text: &str| text.lines().filter(|l| l.contains('│')).count();
            assert_eq!(rows(&asked), rows(&back), "the box keeps its height");
        }
        on_key(&mut p, KeyCode::Enter, &[]);
        let sent = on_key(&mut p, KeyCode::Char('y'), &[]);
        std::fs::remove_file(&there).expect("removed");
        assert!(
            matches!(&sent, Outcome::Export { path, .. } if *path == there),
            "{sent:?}"
        );
    }

    #[test]
    fn a_title_is_a_file_name_with_no_folder_in_it_and_nothing_a_system_refuses() {
        assert_eq!(file_name("AC/DC: Live?"), "AC_DC_ Live_");
        assert_eq!(file_name(r#"a\b*c"d<e>f|g"#), "a_b_c_d_e_f_g");
        assert_eq!(file_name("Road trip"), "Road trip");
    }

    #[test]
    fn a_reason_too_long_for_its_three_lines_keeps_its_end_where_what_went_wrong_is() {
        for path in ["/a long folder", "/a-long-folder"].map(|p| p.repeat(20)) {
            let said = format!("cannot save the tags in {path}: permission denied");
            let lines = note_lines(&said, 60, &Palette::default());
            assert_eq!(lines.len(), 3, "{lines:?}");
            assert!(lines.iter().all(|line| line.width() <= 60), "{lines:?}");
            let last = lines[2].to_string();
            assert!(last.ends_with("permission denied"), "{last}");
        }
        // The rules' editor keeps a line for a note with nothing to say.
        assert_eq!(note_lines("", 60, &Palette::default()).len(), 1);
    }

    #[test]
    fn the_prompts_draw_what_they_ask() {
        let lists = owned();
        let draw = |p: &Prompt| {
            let buf = crate::shell::geometry::draw(90, 30, |f, a, pal| {
                render(f, a, pal, p, &lists, None)
            });
            crate::shell::geometry::text(&buf)
        };
        let text = draw(&adding());
        assert!(text.contains("A Song"), "{text}");
        assert!(
            text.contains("Create a playlist") && text.contains("Also mine"),
            "{text}"
        );
        assert!(
            text.contains("9 tracks"),
            "a row says how big the playlist is:\n{text}"
        );
        let text = draw(&Prompt::Delete {
            uuid: "a".into(),
            title: "Mine".into(),
        });
        assert!(text.contains("Delete \"Mine\"?"), "{text}");
        let text = draw(&Prompt::NewPlaylist {
            name: "Mi".into(),
            folders: false,
            within: None,
        });
        assert!(
            text.contains("New playlist") && text.contains("name: Mi_"),
            "{text}"
        );
        assert!(text.contains("Enter to create, Esc to close."), "{text}");
        let mut naming = adding();
        if let Prompt::AddTo { naming: n, .. } = &mut naming {
            *n = Some("Mi".into());
        }
        let text = draw(&naming);
        assert!(text.contains("A new playlist for \"A Song\""), "{text}");
        assert!(text.contains("name: Mi_"), "{text}");
        assert!(
            text.contains("Enter to create and add, Esc to go back."),
            "{text}"
        );
        let text = draw(&Prompt::Rename {
            uuid: "a".into(),
            name: "Mi".into(),
        });
        assert!(text.contains("name: Mi"), "{text}");
        let text = draw(&Prompt::Import {
            path: "~/Music/".into(),
        });
        assert!(text.contains("file or folder: ~/Music/"), "{text}");
        let text = draw(&Prompt::export(
            "a".into(),
            "Mine".into(),
            "~/Music/Mine.m3u8".into(),
        ));
        assert!(text.contains("Write \"Mine\" to a file"), "{text}");
        assert!(text.contains("file: ~/Music/Mine.m3u8"), "{text}");
        // The box holds 41 columns of a path beside its label: all of one
        // that long, and of a longer one its end, where the typing is, the
        // last 40 after a "…".
        let full = format!("/{}a.m3u", "folder/".repeat(5));
        assert_eq!(full.chars().count(), 41);
        let text = draw(&Prompt::Import { path: full.clone() });
        assert!(
            text.contains(&format!("file or folder: {full}_ │")),
            "{text}"
        );
        let deep = format!("/{}end.m3u8", "folder/".repeat(12));
        let text = draw(&Prompt::Import { path: deep });
        let end = "der/folder/folder/folder/folder/end.m3u8";
        assert_eq!(end.len(), 40);
        assert!(
            text.contains(&format!("file or folder: …{end}_ │")),
            "{text}"
        );
    }

    #[test]
    fn a_prompt_shows_the_end_of_a_wide_name_and_of_a_path_on_a_narrow_terminal() {
        let draw = |width: u16, p: Prompt| {
            let buf = crate::shell::geometry::draw(width, 30, |f, a, pal| {
                render(f, a, pal, &p, &[], None)
            });
            crate::shell::geometry::text(&buf)
        };
        // Letters of two columns each, of which the box holds half as many.
        let name = format!("{}end", "あ".repeat(40));
        let text = draw(
            90,
            Prompt::Rename {
                uuid: "a".into(),
                name,
            },
        );
        assert!(text.contains("name: …"), "{text}");
        assert!(text.contains("end_"), "{text}");
        // The box is as narrow as the terminal: a path ends beside the
        // border there too, the one typed as the one a deletion names.
        let file = format!("/{}end.flac", "folder/".repeat(8));
        for width in [62, 61, 50, 30] {
            let text = draw(width, Prompt::Import { path: file.clone() });
            assert!(text.contains("end.flac_ │"), "{width}: {text}");
            let delete = Prompt::DeleteFile {
                id: TrackId("t1".into()),
                title: "A Song".into(),
                file: file.clone(),
            };
            let text = draw(width, delete);
            assert!(text.contains("end.flac │"), "{width}: {text}");
        }
    }
}
