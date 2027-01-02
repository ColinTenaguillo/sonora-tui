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

/// The box, and the row highlighted as of the last key: which one it is, as
/// members come and go over it. `code` is what was typed of a friend's
/// code, while it is being typed.
#[derive(Debug, Clone)]
pub struct SessionBox {
    selected: Option<Row>,
    pub code: Option<String>,
}

impl SessionBox {
    /// The box as it opens, on its first row.
    pub fn new(listening: &Listening) -> Self {
        Self {
            selected: rows(listening).into_iter().next(),
            code: None,
        }
    }
}

/// What a row does.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Start,
    Join,
    /// Gives up on a start or join on its way.
    Cancel,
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
        None if listening.asking() => vec![Row::Cancel],
        None => vec![Row::Start, Row::Join],
    }
}

/// Where the row highlighted is among `rows`. Once it is gone, that is where
/// a key meant for it does least: on the listener's own row, or out of a
/// session on the last one, Join, which only asks for a code.
fn cursor(open: &SessionBox, listening: &Listening, rows: &[Row]) -> usize {
    let own = |room: &Room| room.members.iter().position(|m| room.is_you(m));
    let gone = || match listening.room() {
        Some(room) => own(room).unwrap_or(0),
        None => rows.len().saturating_sub(1),
    };
    let selected = open.selected.as_ref();
    let at = rows.iter().position(|row| Some(row) == selected);
    at.unwrap_or_else(gone)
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
    let at = cursor(open, listening, &rows);
    let at = match code {
        KeyCode::Char('j') | KeyCode::Down => (at + 1).min(rows.len().saturating_sub(1)),
        KeyCode::Char('k') | KeyCode::Up => at.saturating_sub(1),
        KeyCode::Esc | KeyCode::Char('q') => return Outcome::Closed,
        _ => at,
    };
    open.selected = rows.get(at).cloned();
    on_row(open, listening, rows.get(at), code)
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
        (KeyCode::Enter, Some(Row::Cancel | Row::Leave)) => Outcome::Leave,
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
    let rows = rows(listening);
    let list = ListBox {
        title: " Session ",
        heading: &heading,
        search: detail.map(Line::from),
        rows: rows.iter().map(|row| said(row, listening)).collect(),
        selected: cursor(open, listening, &rows),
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
        .unwrap_or_else(|| match room.takes_any_provider() {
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
        Row::Cancel => "Cancel".to_owned(),
        Row::Copy => "Copy code".to_owned(),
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
        listening.heard(Heard::said(reply), &Here::default());
        listening
    }

    #[test]
    fn the_code_is_for_anyone_once_every_member_s_app_finds_the_others_songs() {
        let said = |needs: &[&str], features: [&[&str]; 2]| {
            let mut listening = Listening::default();
            // A session just started asks nothing of its members yet.
            let joined = serde_json::json!({
                "type": "joined", "code": "123456", "provider": "deezer", "you": "me",
                "needs": needs,
                "members": [
                    {"id": "me", "name": "Sam", "host": true, "features": features[0]},
                    {"id": "kim", "name": "Kim", "host": false, "features": features[1]},
                ],
            });
            let reply = serde_json::from_value(joined).expect("a reply");
            listening.heard(Heard::said(reply), &Here::default());
            let open = SessionBox::new(&listening);
            let buf = crate::shell::geometry::draw(100, 20, |f, area, p| {
                render(f, area, p, &open, &listening, "x")
            });
            crate::shell::geometry::text(&buf)
        };
        let finds: &[&str] = &["cross-provider"];
        let anyone = "Anyone can join with this code, whichever service they listen on";
        let drawn = said(&[], [finds, finds]);
        assert!(drawn.contains(anyone), "{drawn}");
        // An older app tells nothing of what it can do.
        let drawn = said(finds, [&[], &[]]);
        assert!(drawn.contains(anyone), "already on several: {drawn}");
        let drawn = said(&[], [finds, &[]]);
        assert!(
            drawn.contains("Anyone signed in to Deezer can join"),
            "{drawn}"
        );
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
            let mut open = SessionBox::new(&listening);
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

    /// The server lists `members`, among them the listener, "me", who hosts.
    fn lists(listening: &mut Listening, members: &[&str]) {
        let member = |id| serde_json::json!({"id": id, "name": id, "host": id == &"me"});
        let members: Vec<_> = members.iter().map(member).collect();
        let reply = serde_json::json!({"type": "members", "members": members});
        let reply = serde_json::from_value(reply).expect("a reply");
        listening.heard(Heard::said(reply), &Here::default());
    }

    #[test]
    fn x_removes_the_member_the_cursor_was_put_on_or_no_one_once_they_left() {
        use KeyCode::{Char, Enter};
        let mut listening = in_session(true);
        lists(&mut listening, &["ana", "me", "kim", "lee"]);
        let mut open = SessionBox::new(&listening);
        pressed(&mut open, &listening, &[Char('j'), Char('j')]);
        lists(&mut listening, &["me", "kim", "lee"]);
        let removed = on_key(&mut open, &listening, Char('x'));
        assert_eq!(removed, Outcome::Kick("kim".into()));
        lists(&mut listening, &["ana", "me", "lee"]);
        let gone = pressed(&mut open, &listening, &[Char('x'), Enter]);
        assert_eq!(gone, [Outcome::Kept, Outcome::Kept]);
        // Nor whoever comes first now, in a box opened on the one before.
        let mut open = SessionBox::new(&listening);
        lists(&mut listening, &["lee", "me"]);
        assert_eq!(on_key(&mut open, &listening, Char('x')), Outcome::Kept);
    }

    #[test]
    fn enter_pressed_again_as_a_session_ends_does_not_start_or_leave_another() {
        use KeyCode::{Char, Enter};
        let (none, session) = (Listening::default(), in_session(true));
        let mut open = SessionBox::new(&session);
        let to_the_last = [Char('j'), Char('j'), Char('j'), Enter];
        let ended = pressed(&mut open, &session, &to_the_last);
        assert_eq!(ended[3], Outcome::Leave);
        assert_eq!(on_key(&mut open, &none, Enter), Outcome::Kept);
        assert_eq!(open.code.as_deref(), Some(""), "a code to type");
        // Nor is it on End Session in the next one, joined from there.
        let code = "123456".chars().map(Char).chain([Enter]);
        let joined = pressed(&mut open, &none, &code.collect::<Vec<_>>());
        assert_eq!(joined.last(), Some(&Outcome::Join("123456".into())));
        assert_eq!(on_key(&mut open, &session, Enter), Outcome::Kept);
    }

    #[test]
    fn a_code_is_typed_in_digits_and_joins_once_it_is_whole() {
        use KeyCode::{Backspace, Char, Enter, Esc};
        let listening = Listening::default();
        let mut open = SessionBox::new(&listening);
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
