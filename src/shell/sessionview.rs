//! `U`: Sonora Sessions, as the box over the view shows them. Out of a
//! session, it starts one or takes the code of a friend's; in one, it
//! shows the code to read out, who is in it, and leaves it. What it shows
//! is `Listening`'s, and this only draws it and reads the keys.

use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::Frame;

use super::listbox::{self, ListBox};
use super::theme::Palette;
use crate::listening::{service_name, Listening, Room, CODE_LENGTH};

/// The box, and the row highlighted. `code` is what was typed of a
/// friend's code, while it is being typed.
#[derive(Debug, Clone, Default)]
pub struct SessionBox {
    pub selected: usize,
    pub code: Option<String>,
}

/// What a row does.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Start,
    Join,
    /// A member: the host may remove them.
    Member(String),
    Copy,
    Leave,
}

/// What a key asks of the session.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Kept,
    Closed,
    Start,
    Join(String),
    Kick(String),
    Copy(String),
    Leave,
}

fn rows(listening: &Listening) -> Vec<Row> {
    match listening.room() {
        Some(room) => {
            let members = room.members.iter().map(|m| Row::Member(m.id.clone()));
            members.chain([Row::Copy, Row::Leave]).collect()
        }
        None if listening.asking() => vec![Row::Leave],
        None => vec![Row::Start, Row::Join],
    }
}

/// Every key is the box's while it is up: one let through would act on
/// the view behind, which the box covers.
pub fn on_key(open: &mut SessionBox, listening: &Listening, code: KeyCode) -> Outcome {
    if let Some(typed) = open.code.as_mut() {
        let outcome = on_code_key(typed, code);
        if outcome != Some(Outcome::Kept) {
            open.code = None;
        }
        return outcome.unwrap_or(Outcome::Kept);
    }
    let rows = rows(listening);
    let last = rows.len().saturating_sub(1);
    open.selected = open.selected.min(last);
    match code {
        KeyCode::Char('j') | KeyCode::Down => open.selected = (open.selected + 1).min(last),
        KeyCode::Char('k') | KeyCode::Up => open.selected = open.selected.saturating_sub(1),
        KeyCode::Esc | KeyCode::Char('q') => return Outcome::Closed,
        _ => return on_row(open, listening, rows.get(open.selected), code),
    }
    Outcome::Kept
}

/// What a key does to the row highlighted: Enter acts on it, and `x`
/// takes the member out, where the host presses it on someone else.
fn on_row(
    open: &mut SessionBox,
    listening: &Listening,
    row: Option<&Row>,
    code: KeyCode,
) -> Outcome {
    let room = listening.room();
    match (code, row) {
        (KeyCode::Enter, Some(Row::Start)) => Outcome::Start,
        (KeyCode::Enter, Some(Row::Join)) => {
            open.code = Some(String::new());
            Outcome::Kept
        }
        (KeyCode::Enter, Some(Row::Leave)) => Outcome::Leave,
        (KeyCode::Enter, Some(Row::Copy)) => {
            room.map_or(Outcome::Kept, |room| Outcome::Copy(room.code.clone()))
        }
        (KeyCode::Char('x'), Some(Row::Member(id)))
            if room.is_some_and(|room| removable(room, id)) =>
        {
            Outcome::Kick(id.clone())
        }
        _ => Outcome::Kept,
    }
}

/// Whether the host may take `id` out: anyone but themselves.
fn removable(room: &Room, id: &str) -> bool {
    let other = room.members.iter().any(|m| m.id == id && !room.is_you(m));
    room.hosting() && other
}

/// A key while a code is typed: digits go in, Enter joins once there are
/// enough of them. None goes back to the rows.
fn on_code_key(typed: &mut String, code: KeyCode) -> Option<Outcome> {
    match code {
        KeyCode::Char(digit) if digit.is_ascii_digit() && typed.len() < CODE_LENGTH => {
            typed.push(digit)
        }
        KeyCode::Backspace => {
            typed.pop();
        }
        KeyCode::Enter if typed.len() == CODE_LENGTH => return Some(Outcome::Join(typed.clone())),
        KeyCode::Esc => return None,
        _ => {}
    }
    Some(Outcome::Kept)
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    open: &SessionBox,
    listening: &Listening,
    remove: &str,
) {
    if let Some(typed) = &open.code {
        let shown = Line::from(format!("Code: {}", grouped(typed, '_')));
        let list = ListBox {
            title: " Join a Session ",
            heading: "Enter the code a friend shared with you",
            search: Some(shown),
            rows: Vec::new(),
            selected: 0,
            hint: "Enter to join, Esc to go back.",
        };
        return listbox::render(frame, area, palette, list);
    }
    let (heading, detail) = match listening.room() {
        Some(room) => in_room(room, listening),
        None if listening.asking() => ("Connecting…".to_owned(), None),
        None => ("Listen together with others on Sonora".to_owned(), None),
    };
    let hosting = listening.room().is_some_and(Room::hosting);
    // Enter and Esc do their own here, and an action may have no key.
    let removes = !["enter", "esc", "–"].contains(&remove);
    let hosting_hint = format!("Enter on a row, {remove} to remove someone, Esc to close.");
    let list = ListBox {
        title: " Session ",
        heading: &heading,
        search: detail.map(Line::from),
        rows: rows(listening)
            .iter()
            .map(|row| said(row, listening))
            .collect(),
        selected: open.selected,
        hint: match hosting && removes {
            true => &hosting_hint,
            false => "Enter on a row, Esc to close.",
        },
    };
    listbox::render(frame, area, palette, list);
}

/// The heading of a session's box, and what is said under it: who can
/// join, or what playback here waits for.
fn in_room(room: &Room, listening: &Listening) -> (String, Option<String>) {
    let mut heading = format!("Session {}", grouped(&room.code, '_'));
    if listening.reconnecting() {
        heading.push_str(" · Reconnecting…");
    }
    let detail = listening
        .held()
        .unwrap_or_else(|| match room.cross_provider() {
            true => "Anyone can join with this code, whichever service they listen on".to_owned(),
            false => format!(
                "Anyone signed in to {} can join with this code",
                service_name(&room.provider)
            ),
        });
    (heading, Some(detail))
}

fn said(row: &Row, listening: &Listening) -> String {
    let hosting = listening.room().is_some_and(Room::hosting);
    match row {
        Row::Start => "Start a Session".to_owned(),
        Row::Join => "Join a Session…".to_owned(),
        Row::Copy => "Copy code".to_owned(),
        Row::Leave if listening.room().is_none() => "Cancel".to_owned(),
        Row::Leave if hosting => "End Session".to_owned(),
        Row::Leave => "Leave Session".to_owned(),
        Row::Member(id) => {
            let room = listening.room();
            let member = room.and_then(|room| room.members.iter().find(|m| &m.id == id));
            let Some((room, member)) = room.zip(member) else {
                return String::new();
            };
            let marks = [(member.host, "Host"), (room.is_you(member), "You")];
            let marks = marks.iter().filter(|(on, _)| *on).map(|(_, mark)| *mark);
            let service = member.provider.as_deref().map(service_name);
            let said: Vec<&str> = marks.chain(service).collect();
            format!("{}  {}", member.name, said.join(" · "))
        }
    }
}

/// A code as it is read out: two groups of three, `blank` where a digit
/// is still to come.
fn grouped(code: &str, blank: char) -> String {
    let digits = code
        .chars()
        .chain(std::iter::repeat(blank))
        .take(CODE_LENGTH);
    let digits: Vec<char> = digits.collect();
    let (first, second) = digits.split_at(CODE_LENGTH / 2);
    let half = |part: &[char]| part.iter().collect::<String>();
    format!("{}-{}", half(first), half(second))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listening::{Heard, Here};

    /// In session 123456 with Kim, hosting it or not.
    fn in_session(hosting: bool) -> Listening {
        let mut listening = Listening::default();
        let joined = serde_json::json!({
            "type": "joined", "code": "123456", "provider": "deezer", "you": "me",
            "members": [
                {"id": "me", "name": "Sam", "host": hosting},
                {"id": "kim", "name": "Kim", "host": !hosting},
            ],
        });
        let reply = serde_json::from_value(joined).expect("a reply");
        listening.heard(Heard::Reply(Box::new(reply)), &Here::default());
        listening
    }

    fn pressed(open: &mut SessionBox, listening: &Listening, keys: &[KeyCode]) -> Vec<Outcome> {
        keys.iter()
            .map(|key| on_key(open, listening, *key))
            .collect()
    }

    #[test]
    fn only_the_host_takes_someone_else_out_and_the_code_is_copied_from_its_row() {
        use KeyCode::{Char, Enter};
        for hosting in [true, false] {
            let listening = in_session(hosting);
            let mut open = SessionBox::default();
            // On themselves, then on Kim, then on Copy code.
            let keys = [Char('x'), Char('j'), Char('x'), Char('j'), Enter];
            let kicked = match hosting {
                true => Outcome::Kick("kim".into()),
                false => Outcome::Kept,
            };
            let expected = [Outcome::Kept, Outcome::Kept, kicked, Outcome::Kept];
            let outcomes = pressed(&mut open, &listening, &keys);
            assert_eq!(outcomes[..4], expected);
            assert_eq!(outcomes[4], Outcome::Copy("123456".into()));
            // The last row leaves, and the cursor stops there.
            let outcomes = pressed(&mut open, &listening, &[Char('j'), Char('j'), Enter]);
            assert_eq!(outcomes[2], Outcome::Leave);
            assert_eq!(
                pressed(&mut open, &listening, &[Char('k'), Char('q')])[1],
                Outcome::Closed
            );
        }
    }

    #[test]
    fn a_code_is_typed_in_digits_and_joins_once_it_is_whole() {
        use KeyCode::{Backspace, Char, Enter, Esc};
        let listening = Listening::default();
        let mut open = SessionBox::default();
        assert_eq!(on_key(&mut open, &listening, Enter), Outcome::Start);
        pressed(&mut open, &listening, &[Char('j'), Enter]);
        assert_eq!(open.code.as_deref(), Some(""));
        let typed = [
            Char('1'),
            Char('a'),
            Char('2'),
            Backspace,
            Char('2'),
            Char('3'),
            Enter,
        ];
        assert!(pressed(&mut open, &listening, &typed)
            .iter()
            .all(|o| *o == Outcome::Kept));
        assert_eq!(open.code.as_deref(), Some("123"), "too short to join");
        assert_eq!(grouped("123", '_'), "123-___");
        let rest = [Char('4'), Char('5'), Char('6'), Char('7'), Enter];
        let outcomes = pressed(&mut open, &listening, &rest);
        assert_eq!(
            outcomes[4],
            Outcome::Join("123456".into()),
            "six digits at most"
        );
        assert_eq!(open.code, None, "back on the rows");
        pressed(&mut open, &listening, &[Enter]);
        assert_eq!(on_key(&mut open, &listening, Esc), Outcome::Kept);
        assert_eq!(open.code, None, "Esc goes back to the rows");
    }
}
