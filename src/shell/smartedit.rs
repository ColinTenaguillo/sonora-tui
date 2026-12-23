//! The rules of a smart playlist, edited in a box over the screen: its
//! name, the tree of groups and conditions the server fills it from, and
//! how the matches are sorted and capped. The keys move over the rows and
//! change them; Enter types into the one lit, where it takes text.
//!
//! The tree is sonora's own model, read and written whole: a rule it has
//! no row for stays as the server wrote it and can only be removed.

use crossterm::event::KeyCode;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use music::{
    field_kind, parse_number, Condition, FieldKind, Operand, OperandShape, Operator, Rule,
    RuleGroup, RuleVocabulary, SmartPlaylist, SmartPlaylistUpdate, SmartRules,
};

use super::playlistedit::{inside, note_lines, typing_end};
use super::theme::Palette;
use super::RequestId;

/// One line of the editor, top to bottom. A path is the rule's place
/// down from the top group: `[]` is that group, `[1, 0]` the first rule
/// of the group second in it.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Name,
    Group(Vec<usize>),
    Condition(Vec<usize>),
    Unknown(Vec<usize>),
    Sort,
    Order,
    Limit,
}

/// What a key did to the editor.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// It stays up.
    Kept,
    /// It went, nothing saved.
    Closed,
    /// It stays up, and says why the key did nothing.
    Refused(String),
    /// A new smart playlist, named and filled from rules.
    Create { name: String, rules: SmartRules },
    /// The playlist `id`, now called `name`, changed as `update` says.
    Update {
        id: String,
        name: String,
        update: SmartPlaylistUpdate,
    },
}

/// A smart playlist being made or changed.
#[derive(Debug)]
pub struct SmartForm {
    /// The playlist's id, or none for one the save makes.
    pub about: Option<String>,
    /// Its name as read, to tell a rename from none.
    named: String,
    /// The rules it was filled from as read, sent again only once changed;
    /// none for an ordinary playlist, which opens on one blank condition.
    read: Option<SmartRules>,
    /// It syncs from a file, which the server's next scan reads again
    /// over an edit made here.
    synced: bool,
    name: String,
    rules: SmartRules,
    vocabulary: RuleVocabulary,
    at: usize,
    /// What is being typed into the row lit, or none while moving.
    typing: Option<String>,
    /// The save on its way to the server, until it is answered.
    pub saving: Option<RequestId>,
    /// Why the last key did nothing, or its save was refused, until the
    /// next one.
    pub refused: Option<String>,
}

impl SmartForm {
    /// A new smart playlist: its name typed first, over one blank
    /// condition.
    pub fn new(vocabulary: RuleVocabulary) -> Self {
        Self {
            about: None,
            named: String::new(),
            read: None,
            synced: false,
            name: String::new(),
            rules: SmartRules::new(RuleGroup::All(vec![blank()])),
            vocabulary,
            at: 0,
            typing: Some(String::new()),
            saving: None,
            refused: None,
        }
    }

    /// The playlist as the server reads it.
    pub fn of(playlist: SmartPlaylist, vocabulary: RuleVocabulary) -> Self {
        // One that matches every track, as Plex keeps a list sorted at
        // random, opens on the blank condition too: read so, so that a
        // rename alone does not send that condition, which matches nothing.
        let read = playlist.rules.map(|mut rules| {
            if rules.group.is_empty() {
                rules.group = RuleGroup::All(vec![blank()]);
            }
            rules
        });
        let rules = read
            .clone()
            .unwrap_or_else(|| SmartRules::new(RuleGroup::All(vec![blank()])));
        Self {
            about: Some(playlist.id),
            named: playlist.name.clone(),
            read,
            synced: playlist.synced,
            name: playlist.name,
            rules,
            vocabulary,
            at: 0,
            typing: None,
            saving: None,
            refused: None,
        }
    }

    pub fn on_key(&mut self, code: KeyCode) -> Outcome {
        // A change made now would not be in the save under way, and would
        // go with the editor once the server has taken that.
        if self.saving.is_some() {
            return match code {
                KeyCode::Esc => Outcome::Closed,
                _ => Outcome::Kept,
            };
        }
        let outcome = match self.typing.take() {
            Some(typed) => self.on_typing_key(typed, code),
            None => self.on_row_key(code),
        };
        self.refused = match &outcome {
            Outcome::Refused(why) => Some(why.clone()),
            _ => None,
        };
        outcome
    }

    fn on_typing_key(&mut self, mut typed: String, code: KeyCode) -> Outcome {
        match code {
            KeyCode::Char(c) => typed.push(c),
            KeyCode::Backspace => {
                typed.pop();
            }
            KeyCode::Esc => return Outcome::Kept,
            KeyCode::Enter => match self.write(&typed) {
                Ok(()) => return Outcome::Kept,
                Err(why) => {
                    self.typing = Some(typed);
                    return Outcome::Refused(why);
                }
            },
            _ => {}
        }
        self.typing = Some(typed);
        Outcome::Kept
    }

    fn on_row_key(&mut self, code: KeyCode) -> Outcome {
        let last = self.rows().len() - 1;
        match code {
            KeyCode::Down | KeyCode::Char('j') => self.at = (self.at + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.at = self.at.saturating_sub(1),
            KeyCode::Enter => self.act(),
            KeyCode::Right | KeyCode::Char('l') => self.step(1),
            KeyCode::Left | KeyCode::Char('h') => self.step(-1),
            KeyCode::Char('f') => self.step_field(1),
            KeyCode::Char('F') => self.step_field(-1),
            KeyCode::Char('a') => self.add(blank()),
            KeyCode::Char('g') => self.add(Rule::All(vec![blank()])),
            KeyCode::Char('d' | 'x') => self.remove(),
            KeyCode::Char('s') => return self.save(),
            KeyCode::Esc => return Outcome::Closed,
            _ => {}
        }
        Outcome::Kept
    }

    /// The rows and the note, which give the box its height.
    pub fn shape(&self) -> (usize, String) {
        (self.rows().len(), note(self))
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::Name, Row::Group(Vec::new())];
        walk(self.rules.group.rules(), &mut Vec::new(), &mut rows);
        rows.extend([Row::Sort, Row::Order, Row::Limit]);
        rows
    }

    /// The row lit. `at` is always on one: Down stops at the last row, an
    /// addition lights what it added, and a removal leaves the sort, the
    /// order and the limit below it.
    fn row(&self) -> Row {
        self.rows()[self.at].clone()
    }

    fn condition(&mut self) -> Option<&mut Condition> {
        match self.row() {
            Row::Condition(path) => rule_mut(&mut self.rules, &path)?.condition_mut(),
            _ => None,
        }
    }

    /// Enter on the row lit: typing into one that takes text, flipping one
    /// that is a choice of two or three.
    fn act(&mut self) {
        self.typing = match self.row() {
            Row::Name => Some(self.name.clone()),
            Row::Sort => Some(self.rules.sort.clone().unwrap_or_default()),
            Row::Limit => Some(limit_text(&self.rules)),
            Row::Condition(_) => self.flip_or_type(),
            Row::Group(_) | Row::Order => return self.step(1),
            Row::Unknown(_) => None,
        };
    }

    /// Enter on a condition: a truth flipped, any other value typed again.
    fn flip_or_type(&mut self) -> Option<String> {
        let value = &mut self.condition()?.value;
        let text = operand_text(value);
        if let Operand::Boolean(truth) = value {
            *truth = !*truth;
        }
        text
    }

    /// ← or →: the next test on a condition, the other match on a group,
    /// the next order.
    fn step(&mut self, by: isize) {
        let vocabulary = self.vocabulary;
        match self.row() {
            Row::Group(path) => flip(&mut self.rules, &path),
            Row::Order => self.rules.order = next_order(self.rules.order.as_deref(), by),
            Row::Condition(_) => {
                if let Some(condition) = self.condition() {
                    step_operator(condition, &vocabulary, by);
                }
            }
            _ => {}
        }
    }

    /// f or F: the next field a condition tests, in the order the service
    /// lists them.
    fn step_field(&mut self, by: isize) {
        let vocabulary = self.vocabulary;
        let Some(condition) = self.condition() else {
            return;
        };
        let fields = vocabulary.fields;
        let at = fields.iter().position(|f| *f == condition.field);
        let next = at.map_or(0, |at| wrap(at, by, fields.len()));
        if let Some(field) = fields.get(next) {
            set_field(condition, field, &vocabulary);
        }
    }

    /// `rule` after the row lit, in its group, or last in the group lit;
    /// the new row lit.
    fn add(&mut self, rule: Rule) {
        let (group, at) = match self.row() {
            Row::Group(path) => (path, usize::MAX),
            Row::Condition(path) | Row::Unknown(path) => {
                let (last, parent) = path.split_last().expect("a rule has a place");
                (parent.to_vec(), last + 1)
            }
            _ => (Vec::new(), usize::MAX),
        };
        let Some(list) = group_mut(&mut self.rules, &group) else {
            return;
        };
        let at = at.min(list.len());
        list.insert(at, rule);
        let mut added = group;
        added.push(at);
        let rows = self.rows();
        let here = rows.iter().position(|row| path_of(row) == Some(&added));
        self.at = here.unwrap_or(self.at);
    }

    /// The rule lit, and whatever it holds, gone; the top group stays.
    fn remove(&mut self) {
        let row = self.row();
        let Some((last, parent)) = path_of(&row).and_then(|p| p.split_last()) else {
            return;
        };
        if let Some(list) = group_mut(&mut self.rules, parent) {
            list.remove(*last);
        }
    }

    /// What was typed, written into the row it was typed on, or why it
    /// cannot be.
    fn write(&mut self, typed: &str) -> Result<(), String> {
        let typed = typed.trim();
        match self.row() {
            Row::Name => self.name = typed.to_owned(),
            Row::Sort => self.rules.sort = Some(typed.to_owned()).filter(|s| !s.is_empty()),
            Row::Limit => (self.rules.limit, self.rules.limit_percent) = limit(typed)?,
            Row::Condition(_) => {
                if let Some(condition) = self.condition() {
                    condition.value = operand(condition, typed)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// s: what the server is asked to make or change, or why it cannot be.
    fn save(&mut self) -> Outcome {
        if self.name.is_empty() {
            return Outcome::Refused("a smart playlist needs a name".into());
        }
        if let Some(broken) = self.rules.problems().first() {
            return Outcome::Refused(broken.problem.to_string());
        }
        let sent = match self.rules_changed() {
            Ok(sent) => sent,
            Err(why) => return Outcome::Refused(why.into()),
        };
        if let Some(at) = sent.then(|| self.first_blank()).flatten() {
            self.at = at;
            return Outcome::Refused(BLANK.into());
        }
        let Some(id) = self.about.clone() else {
            let (name, rules) = (self.name.clone(), self.rules.clone());
            return Outcome::Create { name, rules };
        };
        let update = SmartPlaylistUpdate {
            name: Some(self.name.clone()).filter(|name| *name != self.named),
            rules: sent.then(|| self.rules.clone()),
            ..SmartPlaylistUpdate::default()
        };
        match update.is_empty() {
            true => Outcome::Closed,
            false => Outcome::Update {
                id,
                name: self.name.clone(),
                update,
            },
        }
    }
}

impl SmartForm {
    /// Whether the rules go to the server: a new playlist's always, a
    /// smart one's once changed from what was read. An ordinary playlist
    /// keeps its own tracks while the blank condition it opened on stays,
    /// as rules that match nothing would empty it; its sort, order or
    /// limit alone would be lost, and is refused.
    fn rules_changed(&self) -> Result<bool, &'static str> {
        let blank = RuleGroup::All(vec![blank()]);
        match &self.read {
            _ if self.about.is_none() => Ok(true),
            Some(read) => Ok(*read != self.rules),
            None if self.rules.group != blank => Ok(true),
            None if self.rules != SmartRules::new(blank) => Err(ORDINARY),
            None => Ok(false),
        }
    }

    /// The row of the first condition still waiting for its value.
    fn first_blank(&self) -> Option<usize> {
        self.rows().iter().position(|row| match row {
            Row::Condition(path) => rule_at(&self.rules, path)
                .and_then(Rule::condition)
                .is_some_and(waiting),
            _ => false,
        })
    }
}

/// A condition compared with nothing. One in a playlist of no name is
/// among the problems the server's checks name.
fn waiting(condition: &Condition) -> bool {
    condition.operator.operand_shape() == OperandShape::Compared
        && matches!(&condition.value, Operand::Text(text) if text.is_empty())
}

const NO_LIMIT: &str =
    "the limit is a number of tracks, or a share of those that match such as 25%";
/// A condition left as it starts matches nothing the server holds.
const BLANK: &str = "a condition has nothing to test yet: type its value, or take it out with d";
/// The sort, the order and the limit of an ordinary playlist go to the
/// server with its rules, which it has none of while its condition is blank.
const ORDINARY: &str =
    "an ordinary playlist is sorted and capped once it has a condition: give it one first";

/// The limit typed: a number of tracks, or a share of those that match as
/// `25%`; none where nothing is, or nought, which the server is sent as
/// none.
fn limit(typed: &str) -> Result<(Option<u32>, Option<u8>), String> {
    let refused = |_| NO_LIMIT.to_owned();
    if let Some(share) = typed.strip_suffix('%') {
        let share: u8 = share.trim().parse().map_err(refused)?;
        if share > 100 {
            return Err(NO_LIMIT.to_owned());
        }
        return Ok((None, Some(share).filter(|share| *share > 0)));
    }
    if typed.is_empty() {
        return Ok((None, None));
    }
    let limit: u32 = typed.parse().map_err(refused)?;
    Ok((Some(limit).filter(|limit| *limit > 0), None))
}

/// The limit as it is typed again, a share with its `%`.
fn limit_text(rules: &SmartRules) -> String {
    match (rules.limit, rules.limit_percent) {
        (Some(limit), _) => limit.to_string(),
        (None, Some(share)) => format!("{share}%"),
        (None, None) => String::new(),
    }
}

/// A condition as Sonora starts one: the title, tested with `is`, against
/// nothing yet.
fn blank() -> Rule {
    Rule::Condition(Condition {
        operator: Operator::Is,
        field: "title".to_owned(),
        value: Operand::Text(String::new()),
    })
}

fn walk(rules: &[Rule], path: &mut Vec<usize>, rows: &mut Vec<Row>) {
    for (at, rule) in rules.iter().enumerate() {
        path.push(at);
        match rule {
            Rule::All(inner) | Rule::Any(inner) => {
                rows.push(Row::Group(path.clone()));
                walk(inner, path, rows);
            }
            Rule::Condition(_) => rows.push(Row::Condition(path.clone())),
            Rule::Unknown(_) => rows.push(Row::Unknown(path.clone())),
        }
        path.pop();
    }
}

fn path_of(row: &Row) -> Option<&Vec<usize>> {
    match row {
        Row::Group(path) | Row::Condition(path) | Row::Unknown(path) => Some(path),
        _ => None,
    }
}

/// The rules of the group at `path`.
fn group_mut<'a>(rules: &'a mut SmartRules, path: &[usize]) -> Option<&'a mut Vec<Rule>> {
    let mut list = rules.group.rules_mut();
    for &at in path {
        list = match list.get_mut(at)? {
            Rule::All(inner) | Rule::Any(inner) => inner,
            _ => return None,
        };
    }
    Some(list)
}

fn rule_mut<'a>(rules: &'a mut SmartRules, path: &[usize]) -> Option<&'a mut Rule> {
    let (last, parent) = path.split_last()?;
    group_mut(rules, parent)?.get_mut(*last)
}

fn rule_at<'a>(rules: &'a SmartRules, path: &[usize]) -> Option<&'a Rule> {
    let (last, parent) = path.split_last()?;
    let mut list = rules.group.rules();
    for &at in parent {
        list = match list.get(at)? {
            Rule::All(inner) | Rule::Any(inner) => inner,
            _ => return None,
        };
    }
    list.get(*last)
}

/// The group at `path` matching any of its rules where it matched all,
/// and all where any.
fn flip(rules: &mut SmartRules, path: &[usize]) {
    if path.is_empty() {
        rules.group = match std::mem::take(&mut rules.group) {
            RuleGroup::All(inner) => RuleGroup::Any(inner),
            RuleGroup::Any(inner) => RuleGroup::All(inner),
        };
    } else if let Some(rule) = rule_mut(rules, path) {
        flip_rule(rule);
    }
}

fn flip_rule(rule: &mut Rule) {
    *rule = match rule {
        Rule::All(inner) => Rule::Any(std::mem::take(inner)),
        Rule::Any(inner) => Rule::All(std::mem::take(inner)),
        // A condition has no match to flip.
        _ => return,
    };
}

/// `by` steps on from `at` in a list of `len`, round from one end to the
/// other. Only called with an `at` found in the list, which is not empty.
fn wrap(at: usize, by: isize, len: usize) -> usize {
    (at as isize + by).rem_euclid(len as isize) as usize
}

/// The server's own order, then ascending, then descending. An order the
/// server wrote in capitals is the same order; one unknown here steps on
/// as the server's own would.
fn next_order(order: Option<&str>, by: isize) -> Option<String> {
    const ORDERS: [Option<&str>; 3] = [None, Some("asc"), Some("desc")];
    let order = order.map(str::to_ascii_lowercase);
    let at = ORDERS
        .iter()
        .position(|o| *o == order.as_deref())
        .unwrap_or(0);
    ORDERS[wrap(at, by, ORDERS.len())].map(str::to_owned)
}

/// The next test the service allows on the condition's field. One that
/// takes another kind of value starts that value over.
fn step_operator(condition: &mut Condition, vocabulary: &RuleVocabulary, by: isize) {
    let operators = (vocabulary.operators)(&condition.field);
    let at = operators.iter().position(|o| *o == condition.operator);
    let Some(&next) = operators.get(at.map_or(0, |at| wrap(at, by, operators.len()))) else {
        return;
    };
    // On a truth field, is and is not take a truth where the rest take text.
    let truth = field_kind(&condition.field) == FieldKind::Boolean;
    if truth || next.operand_shape() != condition.operator.operand_shape() {
        condition.value = fresh(next, &condition.field);
    }
    condition.operator = next;
}

/// `field` tested in place of the condition's, by a test the service
/// allows on it, and against a value of its kind.
fn set_field(condition: &mut Condition, field: &str, vocabulary: &RuleVocabulary) {
    let kind_changed = field_kind(field) != field_kind(&condition.field);
    condition.field = field.to_owned();
    if !vocabulary.allows(field, condition.operator) {
        if let Some(&first) = (vocabulary.operators)(field).first() {
            condition.operator = first;
            condition.value = fresh(first, field);
        }
    } else if kind_changed && condition.operator.operand_shape() == OperandShape::Compared {
        condition.value = fresh(condition.operator, field);
    }
}

/// The value a condition starts from under `operator`, as Sonora starts it.
fn fresh(operator: Operator, field: &str) -> Operand {
    match operator.operand_shape() {
        OperandShape::Truth => Operand::Boolean(true),
        OperandShape::Range => Operand::Range(0.into(), 100.into()),
        OperandShape::Days => Operand::Number(30.into()),
        OperandShape::Playlist => Operand::Text(String::new()),
        OperandShape::Compared => match field_kind(field) {
            FieldKind::Boolean if matches!(operator, Operator::Is | Operator::IsNot) => {
                Operand::Boolean(true)
            }
            FieldKind::Number => Operand::Number(0.into()),
            _ => Operand::Text(String::new()),
        },
    }
}

/// The value as it is typed again: a range's two bounds with a space
/// between them. A truth is flipped, not typed.
fn operand_text(value: &Operand) -> Option<String> {
    match value {
        Operand::Range(low, high) => Some(format!("{low} {high}")),
        Operand::Number(number) => Some(number.to_string()),
        Operand::Text(text) => Some(text.clone()),
        Operand::Boolean(_) => None,
    }
}

/// What `typed` makes of the condition's value, or why it makes nothing.
fn operand(condition: &Condition, typed: &str) -> Result<Operand, String> {
    let number = |text: &str, why: String| parse_number(text).ok_or(why);
    match condition.operator.operand_shape() {
        OperandShape::Range => {
            let bounds: Vec<&str> = typed
                .split_whitespace()
                .filter(|word| !word.eq_ignore_ascii_case("and"))
                .collect();
            let why = || "a range is two numbers, such as 1990 1999".to_owned();
            let [low, high] = bounds[..] else {
                return Err(why());
            };
            Ok(Operand::Range(number(low, why())?, number(high, why())?))
        }
        OperandShape::Days => Ok(Operand::Number(number(
            typed,
            "a day count is a number".into(),
        )?)),
        OperandShape::Compared if field_kind(&condition.field) == FieldKind::Number => {
            let why = format!("{} takes a number", condition.field);
            Ok(Operand::Number(number(typed, why)?))
        }
        _ => Ok(Operand::Text(typed.to_owned())),
    }
}

/// The value as a row shows it.
fn shown(condition: &Condition) -> String {
    match (&condition.value, condition.operator.operand_shape()) {
        (Operand::Number(days), OperandShape::Days) => format!("{days} days"),
        (value, _) => value.describe(),
    }
}

/// The box's width: a condition's field, its test and a value side by side.
const WIDTH: u16 = 76;
/// The label before a value on the name, sort, order and limit rows.
const LABEL: usize = 10;
/// A field's column and a test's, wide enough for most.
const FIELD: usize = 13;
const TEST: usize = 21;
/// The lines around the rows but the note's: the frame, the gaps and the
/// help.
const AROUND: usize = 2 + 3 + 2;

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, form: &SmartForm) {
    let inside = inside(area, WIDTH);
    let note = note_lines(&note(form), inside, palette);
    let around = AROUND + note.len();
    let room = usize::from(area.height).saturating_sub(around).max(1);
    let mut lines = row_lines(form, room, inside, palette);
    let help = match form.typing {
        Some(_) => ["Enter keeps what is typed, Esc leaves it as it was.", ""],
        None => [
            "↑↓ row  ←→ test  f F field  Enter edit  a rule  g group  d remove",
            "s save  Esc leave",
        ],
    };
    lines.push(Line::from(""));
    lines.extend(note);
    lines.extend(help.map(|line| Line::styled(line, palette.subtitle())));
    let modal = super::layout::centred(area, WIDTH, lines.len() as u16 + 2);
    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(super::playlistedit::frame_block(
                palette,
                " Smart playlist ",
            )),
        modal,
    );
}

/// The rows that fit in `room`, down to the one lit, a gap before the
/// rules and another after them, each `inside` columns wide. The lit one
/// is marked, and so is each the server would refuse.
fn row_lines(
    form: &SmartForm,
    room: usize,
    inside: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let first = (form.at + 1).saturating_sub(room);
    let broken: Vec<String> = form.rules.problems().into_iter().map(|p| p.path).collect();
    let mut lines = Vec::new();
    for (at, row) in form.rows().iter().enumerate().skip(first).take(room) {
        let here = at == form.at;
        let wrong = path_of(row).is_some_and(|p| broken.contains(&wire_path(&form.rules, p)));
        let mark = format!(
            "{}{}",
            if here { '›' } else { ' ' },
            if wrong { '!' } else { ' ' }
        );
        let mut spans = vec![Span::raw(mark)];
        spans.extend(row_spans(form, row, palette));
        if let Some(typed) = form.typing.as_deref().filter(|_| here) {
            type_over(&mut spans, typed, inside);
        }
        if row == &Row::Group(Vec::new()) || row == &Row::Sort {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(spans));
    }
    lines
}

/// What is being typed, with the cursor after it, in place of the value,
/// which is last on every row that takes text. Its end alone, where the
/// row would pass `inside` columns.
fn type_over(row: &mut Vec<Span<'static>>, typed: &str, inside: usize) {
    row.pop();
    let before: usize = row.iter().map(Span::width).sum();
    let end = typing_end(typed, inside.saturating_sub(before + 1));
    row.push(bold(format!("{end}_")));
}

/// That a save is under way, else why the last key or save was refused,
/// else what the server would refuse first, else a warning of a sync that
/// may undo the edit.
fn note(form: &SmartForm) -> String {
    if form.saving.is_some() {
        return super::waiting::animated("saving…").into_owned();
    }
    if let Some(why) = &form.refused {
        return why.clone();
    }
    match form.rules.problems().first() {
        Some(broken) => broken.problem.to_string(),
        None if form.synced => "It syncs from a file: the server's next scan may undo this.".into(),
        None => String::new(),
    }
}

/// The path the server's checks name a rule by, as `all[1][0]`.
fn wire_path(rules: &SmartRules, path: &[usize]) -> String {
    let top = match rules.group {
        RuleGroup::All(_) => "all",
        RuleGroup::Any(_) => "any",
    };
    path.iter()
        .fold(top.to_owned(), |at, i| format!("{at}[{i}]"))
}

fn row_spans(form: &SmartForm, row: &Row, palette: &Palette) -> Vec<Span<'static>> {
    let rules = &form.rules;
    let labelled = |label: &str, value: String| labelled(label, value, palette);
    match row {
        Row::Name => labelled("Name", form.name.clone()),
        Row::Sort => labelled(
            "Sort",
            rules.sort.clone().unwrap_or("as the server sorts".into()),
        ),
        Row::Order => labelled("Order", order_shown(rules.order.as_deref())),
        Row::Limit => labelled("Limit", limit_shown(rules)),
        Row::Group(path) if path.is_empty() => {
            vec![bold(matching(matches!(rules.group, RuleGroup::Any(_))))]
        }
        Row::Group(path) | Row::Condition(path) | Row::Unknown(path) => {
            let mut spans = vec![Span::raw(indent(path.len()))];
            let rule = rule_at(rules, path);
            spans.extend(
                rule.map(|rule| rule_spans(rule, palette))
                    .unwrap_or_default(),
            );
            spans
        }
    }
}

/// A rule's row, after its indent.
fn rule_spans(rule: &Rule, palette: &Palette) -> Vec<Span<'static>> {
    match rule {
        Rule::All(_) => vec![bold(matching(false))],
        Rule::Any(_) => vec![bold(matching(true))],
        Rule::Condition(condition) => vec![
            Span::raw(format!("{:<FIELD$}", condition.field)),
            Span::styled(
                format!("{:<TEST$}", condition.operator.label()),
                palette.subtitle(),
            ),
            bold(shown(condition)),
        ],
        Rule::Unknown(raw) => vec![Span::styled(
            format!("kept as written: {raw}"),
            palette.subtitle(),
        )],
    }
}

fn labelled(label: &str, value: String, palette: &Palette) -> Vec<Span<'static>> {
    vec![
        Span::styled(format!("{label:<LABEL$}"), palette.subtitle()),
        bold(value),
    ]
}

fn bold(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::default().add_modifier(Modifier::BOLD))
}

fn matching(any: bool) -> &'static str {
    if any {
        "Match any of:"
    } else {
        "Match all of:"
    }
}

fn indent(depth: usize) -> String {
    "  ".repeat(depth)
}

fn order_shown(order: Option<&str>) -> String {
    match order.map(str::to_ascii_lowercase).as_deref() {
        Some("asc") => "ascending".into(),
        Some("desc") => "descending".into(),
        Some(other) => other.to_owned(),
        None => "as the server orders".into(),
    }
}

fn limit_shown(rules: &SmartRules) -> String {
    match (rules.limit, rules.limit_percent) {
        (Some(1), _) => "1 track".into(),
        (Some(limit), _) => format!("{limit} tracks"),
        (None, Some(share)) => format!("{share}% of those that match"),
        (None, None) => "none".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(form: &mut SmartForm, codes: &[KeyCode]) -> Outcome {
        let mut last = Outcome::Kept;
        for code in codes {
            last = form.on_key(*code);
        }
        last
    }

    fn typed(form: &mut SmartForm, text: &str) {
        for c in text.chars() {
            form.on_key(KeyCode::Char(c));
        }
    }

    fn keys(text: &str) -> Vec<KeyCode> {
        text.chars().map(KeyCode::Char).collect()
    }

    fn drawn(form: &SmartForm) -> String {
        drawn_in(form, 30)
    }

    fn drawn_in(form: &SmartForm, height: u16) -> String {
        let backend = ratatui::backend::TestBackend::new(90, height);
        let mut terminal = ratatui::Terminal::new(backend).expect("a terminal");
        let palette = Palette::default();
        terminal
            .draw(|f| render(f, f.area(), &palette, form))
            .expect("drawn");
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                let row: String = (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                row.trim_end().to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A condition's row as drawn, without its indent.
    fn line(field: &str, test: &str, value: &str) -> String {
        format!("{field:<FIELD$}{test:<TEST$}{value}")
    }

    fn condition(field: &str, operator: Operator, value: Operand) -> Rule {
        Rule::Condition(Condition {
            operator,
            field: field.into(),
            value,
        })
    }

    /// Workout: rock that was loved, or faster than 120 beats a minute.
    fn workout() -> SmartPlaylist {
        let rules = SmartRules {
            sort: Some("random".into()),
            limit: Some(50),
            ..SmartRules::new(RuleGroup::All(vec![
                condition("genre", Operator::Contains, Operand::Text("rock".into())),
                Rule::Any(vec![
                    condition("loved", Operator::Is, Operand::Boolean(true)),
                    condition("bpm", Operator::GreaterThan, Operand::Number(120.into())),
                ]),
            ]))
        };
        SmartPlaylist {
            id: "pl-1".into(),
            name: "Workout".into(),
            owned: true,
            rules: Some(rules),
            ..SmartPlaylist::default()
        }
    }

    fn open() -> SmartForm {
        SmartForm::of(workout(), RuleVocabulary::NAVIDROME)
    }

    /// Workout with its rules changed by `change`.
    fn workout_with(change: impl FnOnce(&mut SmartRules)) -> SmartForm {
        let mut playlist = workout();
        if let Some(rules) = &mut playlist.rules {
            change(rules);
        }
        SmartForm::of(playlist, RuleVocabulary::NAVIDROME)
    }

    fn saved_rules(form: &mut SmartForm) -> SmartRules {
        match form.on_key(KeyCode::Char('s')) {
            Outcome::Update { update, .. } => update.rules.expect("rules sent"),
            other => panic!("not saved: {other:?}"),
        }
    }

    #[test]
    fn the_rules_read_are_drawn_a_row_each_under_the_name_with_the_sort_and_the_limit() {
        let drawn = drawn(&open());
        for line in [
            "Smart playlist",
            "› Name      Workout",
            "Match all of:",
            &line("genre", "contains", "\"rock\""),
            "Match any of:",
            &line("loved", "is", "true"),
            &line("bpm", "is greater than", "120"),
            "Sort      random",
            "Order     as the server orders",
            "Limit     50 tracks",
            "s save  Esc leave",
        ] {
            assert!(drawn.contains(line), "{line}:\n{drawn}");
        }
        // A nested group's rules sit deeper than the group.
        let depth = |text: &str| {
            let line = drawn.lines().find(|l| l.contains(text)).expect("drawn");
            line.len() - line.trim_start_matches(['│', ' ', '›']).len()
        };
        assert!(depth("Match any of") < depth("bpm"));
        assert!(depth("genre") == depth("Match any of"));
    }

    #[test]
    fn s_with_nothing_changed_closes_and_sends_nothing() {
        assert_eq!(open().on_key(KeyCode::Char('s')), Outcome::Closed);
    }

    #[test]
    fn enter_types_a_value_and_enter_again_keeps_it_while_esc_leaves_it() {
        let mut form = open();
        // Down to genre's condition.
        press(&mut form, &[KeyCode::Down, KeyCode::Down, KeyCode::Enter]);
        assert!(drawn(&form).contains(&line("genre", "contains", "rock_")));
        press(&mut form, &[KeyCode::Backspace; 4]);
        typed(&mut form, "jazz");
        assert!(drawn(&form).contains("jazz_"), "{}", drawn(&form));
        // s is text while typing.
        typed(&mut form, "s");
        press(&mut form, &[KeyCode::Backspace, KeyCode::Enter]);
        let rules = saved_rules(&mut form);
        assert_eq!(
            rules.group.rules()[0],
            condition("genre", Operator::Contains, Operand::Text("jazz".into()))
        );

        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down, KeyCode::Enter]);
        typed(&mut form, "pop");
        press(&mut form, &[KeyCode::Esc]);
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Closed,
            "unchanged"
        );
    }

    #[test]
    fn a_long_value_typed_shows_its_end_and_the_cursor() {
        // A field longer than its column leaves its value less room, and
        // so does the indent of a group in another.
        let field = "a field longer than its column";
        let mut form = workout_with(|rules| {
            let long = condition(field, Operator::Contains, Operand::Text("x".into()));
            rules.group.rules_mut().push(Rule::Any(vec![long]));
        });
        let long = format!("{}end", "and the ".repeat(9));
        // The name, genre's condition, the long field's, the sort and the
        // limit, each typed into and left.
        for down in [0, 2, 5, 1, 2] {
            press(&mut form, &vec![KeyCode::Down; down]);
            form.on_key(KeyCode::Enter);
            typed(&mut form, &long);
            for width in [76, 75, 90] {
                let buf = crate::shell::geometry::draw(width, 30, |f, a, p| render(f, a, p, &form));
                let text = crate::shell::geometry::text(&buf);
                let row = text.lines().find(|line| line.contains('›'));
                let row = row.expect("the row lit").trim_end();
                assert!(row.ends_with("end_ │"), "{width}:\n{text}");
                assert!(row.contains('…'), "{width}:\n{text}");
            }
            form.on_key(KeyCode::Esc);
        }
    }

    #[test]
    fn the_arrows_change_a_conditions_test_and_f_its_field_by_the_services_list() {
        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down, KeyCode::Right]);
        assert!(drawn(&form).contains(&line("genre", "does not contain", "\"rock\"")));
        press(&mut form, &[KeyCode::Left, KeyCode::Left]);
        assert!(drawn(&form).contains(&line("genre", "is less than", "\"rock\"")));
        // A test of another kind starts its value over.
        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down]);
        for _ in 0..4 {
            form.on_key(KeyCode::Right);
        }
        assert!(drawn(&form).contains(&line("genre", "is in the range", "0 and 100")));
        form.on_key(KeyCode::Right);
        assert!(drawn(&form).contains("is before"));
        press(&mut form, &[KeyCode::Right, KeyCode::Right]);
        assert!(drawn(&form).contains(&line("genre", "is in the last", "30 days")));
        // f walks the fields in the service's order, F back.
        let mut form = open();
        press(
            &mut form,
            &[KeyCode::Down, KeyCode::Down, KeyCode::Char('f')],
        );
        assert!(drawn(&form).contains(&line("mood", "contains", "\"rock\"")));
        press(&mut form, &[KeyCode::Char('F'), KeyCode::Char('F')]);
        assert!(drawn(&form).contains(&line("composer", "contains", "\"rock\"")));
        // A number field starts its value over, and the list wraps.
        press(&mut form, &[KeyCode::Char('F'); 5]);
        assert!(drawn(&form).contains(&line("hascoverart", "contains", "\"\"")));
        // A truth field tested with is takes a truth, and text otherwise.
        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down]);
        press(&mut form, &[KeyCode::Char('f'); 15]);
        assert!(drawn(&form).contains(&line("compilation", "contains", "\"\"")));
        press(&mut form, &[KeyCode::Left; 4]);
        assert!(
            drawn(&form).contains(&line("compilation", "is", "true")),
            "{}",
            drawn(&form)
        );
    }

    #[test]
    fn enter_flips_a_truth_and_a_group_and_steps_the_order() {
        let mut form = open();
        // The loved condition, then its group, then the top group.
        press(&mut form, &[KeyCode::Down; 4]);
        form.on_key(KeyCode::Enter);
        assert!(drawn(&form).contains(&line("loved", "is", "false")));
        press(&mut form, &[KeyCode::Up, KeyCode::Enter]);
        assert_eq!(drawn(&form).matches("Match all of:").count(), 2);
        press(&mut form, &[KeyCode::Up, KeyCode::Up, KeyCode::Right]);
        assert!(drawn(&form).contains("Match any of:"));
        let rules = saved_rules(&mut form);
        assert!(matches!(rules.group, RuleGroup::Any(_)));
        assert!(matches!(rules.group.rules()[1], Rule::All(_)));

        let mut form = open();
        press(&mut form, &keys("jjjjjjj"));
        form.on_key(KeyCode::Enter);
        assert!(
            drawn(&form).contains("Order     ascending"),
            "{}",
            drawn(&form)
        );
        form.on_key(KeyCode::Right);
        assert!(drawn(&form).contains("Order     descending"));
        assert_eq!(saved_rules(&mut form).order.as_deref(), Some("desc"));
    }

    #[test]
    fn a_adds_a_condition_after_the_one_lit_g_a_group_and_d_removes_either() {
        let mut form = open();
        press(
            &mut form,
            &[KeyCode::Down, KeyCode::Down, KeyCode::Char('a')],
        );
        // The new one is lit, and typed into.
        press(&mut form, &[KeyCode::Enter]);
        typed(&mut form, "Hey");
        press(&mut form, &[KeyCode::Enter, KeyCode::Char('g')]);
        // Its blank condition is not saved, and is lit to be filled.
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Refused(BLANK.into())
        );
        assert_eq!(form.row(), Row::Condition(vec![2, 0]));
        let rules = form.rules.clone();
        let top = rules.group.rules();
        assert_eq!(top.len(), 4);
        assert_eq!(
            top[1],
            condition("title", Operator::Is, Operand::Text("Hey".into()))
        );
        assert_eq!(top[2], Rule::All(vec![blank()]));

        // On a group, a goes last inside it; d on a group takes it whole.
        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down, KeyCode::Down]);
        form.on_key(KeyCode::Char('a'));
        let rules = form.rules.clone();
        let Rule::Any(inner) = &rules.group.rules()[1] else {
            panic!("the group stays");
        };
        assert_eq!(inner.len(), 3);
        assert_eq!(inner[2], blank());
        let mut form = open();
        press(
            &mut form,
            &[
                KeyCode::Down,
                KeyCode::Down,
                KeyCode::Down,
                KeyCode::Char('d'),
            ],
        );
        assert_eq!(saved_rules(&mut form).group.rules().len(), 1);
        // The top group stays, and the name is no rule.
        let mut form = open();
        press(
            &mut form,
            &[
                KeyCode::Down,
                KeyCode::Char('d'),
                KeyCode::Up,
                KeyCode::Char('x'),
            ],
        );
        assert_eq!(form.on_key(KeyCode::Char('s')), Outcome::Closed);
    }

    #[test]
    fn a_value_that_is_no_number_where_one_is_wanted_is_refused_and_stays_typed() {
        let mut form = open();
        // bpm is greater than 120.
        press(&mut form, &[KeyCode::Down; 5]);
        form.on_key(KeyCode::Enter);
        press(&mut form, &[KeyCode::Backspace; 3]);
        typed(&mut form, "many");
        assert_eq!(
            form.on_key(KeyCode::Enter),
            Outcome::Refused("bpm takes a number".into())
        );
        assert!(drawn(&form).contains("many_"));
        press(&mut form, &[KeyCode::Backspace; 4]);
        typed(&mut form, "25");
        form.on_key(KeyCode::Enter);
        let rules = saved_rules(&mut form);
        let Rule::Any(inner) = &rules.group.rules()[1] else {
            panic!("the group stays");
        };
        assert_eq!(
            inner[1],
            condition("bpm", Operator::GreaterThan, Operand::Number(25.into()))
        );
        // A range takes two numbers, and the limit a whole one.
        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down]);
        press(&mut form, &[KeyCode::Right; 4]);
        form.on_key(KeyCode::Enter);
        press(&mut form, &[KeyCode::Backspace; 5]);
        typed(&mut form, "1990");
        let refused = form.on_key(KeyCode::Enter);
        assert_eq!(
            refused,
            Outcome::Refused("a range is two numbers, such as 1990 1999".into())
        );
        typed(&mut form, " and 1999");
        form.on_key(KeyCode::Enter);
        let rules = saved_rules(&mut form);
        let range = Operand::Range(1990.into(), 1999.into());
        assert_eq!(
            rules.group.rules()[0],
            condition("genre", Operator::InTheRange, range)
        );
        let mut form = open();
        press(&mut form, &keys("jjjjjjjj"));
        form.on_key(KeyCode::Enter);
        typed(&mut form, "x");
        assert_eq!(
            form.on_key(KeyCode::Enter),
            Outcome::Refused(NO_LIMIT.into())
        );
        press(&mut form, &[KeyCode::Backspace; 3]);
        form.on_key(KeyCode::Enter);
        assert_eq!(saved_rules(&mut form).limit, None);
        // Nought is no limit, which the server is not sent.
        press(
            &mut form,
            &[KeyCode::Enter, KeyCode::Char('0'), KeyCode::Enter],
        );
        assert!(drawn(&form).contains("Limit     none"), "{}", drawn(&form));
    }

    #[test]
    fn rules_the_server_would_refuse_are_marked_said_and_not_saved() {
        let mut form = open();
        // The group of two loses both.
        press(&mut form, &[KeyCode::Down; 4]);
        press(&mut form, &[KeyCode::Char('d'), KeyCode::Char('d')]);
        let drawn = drawn(&form);
        let marked = |l: &&str| l.contains("Match any of:") && l.contains("! ");
        assert!(drawn.lines().any(|l| marked(&l)), "{drawn}");
        assert!(drawn.contains("the group holds no rules"), "{drawn}");
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Refused("the group holds no rules".into())
        );
    }

    #[test]
    fn a_new_smart_playlist_is_named_first_and_made_from_its_rules() {
        let mut form = SmartForm::new(RuleVocabulary::NAVIDROME);
        assert!(drawn(&form).contains("Name      _"), "{}", drawn(&form));
        assert!(!drawn(&form).contains("It syncs from a file"));
        form.on_key(KeyCode::Enter);
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Refused("a smart playlist needs a name".into())
        );
        form.on_key(KeyCode::Enter);
        typed(&mut form, " Fresh ");
        form.on_key(KeyCode::Enter);
        // Left blank, the condition would match nothing: refused, and lit.
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Refused(BLANK.into())
        );
        form.on_key(KeyCode::Char('f'));
        form.on_key(KeyCode::Enter);
        typed(&mut form, "Thriller");
        form.on_key(KeyCode::Enter);
        // So is one added beside a filled one and left blank.
        form.on_key(KeyCode::Char('a'));
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Refused(BLANK.into())
        );
        form.on_key(KeyCode::Char('d'));
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Create {
                name: "Fresh".into(),
                rules: SmartRules::new(RuleGroup::All(vec![condition(
                    "album",
                    Operator::Is,
                    Operand::Text("Thriller".into())
                )])),
            }
        );
    }

    #[test]
    fn an_ordinary_playlist_keeps_its_tracks_until_its_blank_condition_is_changed() {
        let ordinary = SmartPlaylist {
            id: "pl-2".into(),
            name: "Mine".into(),
            owned: true,
            ..SmartPlaylist::default()
        };
        let mut form = SmartForm::of(ordinary.clone(), RuleVocabulary::NAVIDROME);
        assert!(drawn(&form).contains(&line("title", "is", "\"\"")));
        // A sort alone would be lost: the blank condition sends no rules.
        press(&mut form, &keys("jjj"));
        form.on_key(KeyCode::Enter);
        typed(&mut form, "random");
        form.on_key(KeyCode::Enter);
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Refused(ORDINARY.into())
        );
        // Emptied again, the name alone is a rename.
        form.on_key(KeyCode::Enter);
        press(&mut form, &[KeyCode::Backspace; 6]);
        press(
            &mut form,
            &[KeyCode::Enter, KeyCode::Up, KeyCode::Up, KeyCode::Up],
        );
        form.on_key(KeyCode::Enter);
        typed(&mut form, "s");
        form.on_key(KeyCode::Enter);
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Update {
                id: "pl-2".into(),
                name: "Mines".into(),
                update: SmartPlaylistUpdate {
                    name: Some("Mines".into()),
                    ..SmartPlaylistUpdate::default()
                },
            }
        );
        let mut form = SmartForm::of(ordinary, RuleVocabulary::NAVIDROME);
        press(&mut form, &[KeyCode::Down, KeyCode::Down, KeyCode::Enter]);
        typed(&mut form, "Hey");
        form.on_key(KeyCode::Enter);
        let rules = saved_rules(&mut form);
        assert_eq!(
            rules.group.rules(),
            [condition(
                "title",
                Operator::Is,
                Operand::Text("Hey".into())
            )]
        );
    }

    #[test]
    fn a_rule_sonora_has_no_row_for_is_drawn_as_written_and_kept() {
        let mut playlist = workout();
        let raw: serde_json::Value = serde_json::json!({"notAThing": {"title": "x"}});
        if let Some(rules) = &mut playlist.rules {
            rules.group.rules_mut().push(Rule::Unknown(raw.clone()));
        }
        let mut form = SmartForm::of(playlist, RuleVocabulary::NAVIDROME);
        assert!(drawn(&form).contains("kept as written: {\"notAThing\":{\"title\":\"x\"}}"));
        // Moved past and changed around, it is written back as it came.
        press(&mut form, &[KeyCode::Down, KeyCode::Down, KeyCode::Right]);
        let rules = saved_rules(&mut form);
        assert_eq!(rules.group.rules().last(), Some(&Rule::Unknown(raw)));
    }

    #[test]
    fn the_rows_stop_at_either_end_and_a_gap_sets_the_rules_apart() {
        let mut form = open();
        press(&mut form, &[KeyCode::Up; 3]);
        form.on_key(KeyCode::Enter);
        assert!(drawn(&form).contains("Name      Workout_"));
        form.on_key(KeyCode::Esc);
        press(&mut form, &[KeyCode::Down; 20]);
        press(&mut form, &[KeyCode::Up, KeyCode::Enter]);
        assert!(
            drawn(&form).contains("Order     ascending"),
            "{}",
            drawn(&form)
        );
        // A blank line after the name, and another before the sort.
        let drawn = drawn(&form);
        let lines: Vec<&str> = drawn.lines().collect();
        let at = |text: &str| lines.iter().position(|l| l.contains(text)).expect(text);
        let blank = |line: &str| line.trim_matches(['│', ' ']).is_empty();
        assert!(blank(lines[at("Name      Workout") + 1]), "{drawn}");
        assert!(blank(lines[at("Sort      random") - 1]), "{drawn}");
        assert_eq!(at("Match all of:"), at("Name      Workout") + 2, "{drawn}");
        // The help says what the keys do, and while typing how it ends.
        assert!(drawn.contains("↑↓ row  ←→ test  f F field  Enter edit"));
        form.on_key(KeyCode::Up);
        form.on_key(KeyCode::Enter);
        let typing = super::tests::drawn(&form);
        assert!(typing.contains("Enter keeps what is typed, Esc leaves it as it was."));
        assert!(!typing.contains("s save  Esc leave"));
    }

    #[test]
    fn a_short_terminal_shows_the_rows_down_to_the_one_lit() {
        let mut form = open();
        assert!(drawn_in(&form, 6).contains("Name      Workout"));
        press(&mut form, &[KeyCode::Down; 8]);
        // Room for three rows, the last of them the limit.
        let drawn = drawn_in(&form, 11);
        assert!(drawn.contains("Limit     50 tracks"), "{drawn}");
        assert!(drawn.contains("Sort      random"), "{drawn}");
        assert!(!drawn.contains("bpm"), "{drawn}");
    }

    #[test]
    fn the_sort_and_the_limit_are_typed_and_emptied_back_to_the_servers_own() {
        let mut form = open();
        press(&mut form, &keys("jjjjjj"));
        form.on_key(KeyCode::Enter);
        press(&mut form, &[KeyCode::Backspace; 6]);
        typed(&mut form, "title");
        form.on_key(KeyCode::Enter);
        assert_eq!(saved_rules(&mut form).sort.as_deref(), Some("title"));
        form.on_key(KeyCode::Enter);
        press(&mut form, &[KeyCode::Backspace; 5]);
        form.on_key(KeyCode::Enter);
        assert!(drawn(&form).contains("Sort      as the server sorts"));
        assert_eq!(saved_rules(&mut form).sort, None);
        press(&mut form, &keys("jj"));
        form.on_key(KeyCode::Enter);
        press(&mut form, &[KeyCode::Backspace, KeyCode::Backspace]);
        press(&mut form, &[KeyCode::Char('1'), KeyCode::Enter]);
        let drawn = drawn(&form);
        assert!(drawn.contains("Limit     1 track  "), "{drawn}");
        assert_eq!(saved_rules(&mut form).limit, Some(1));
    }

    #[test]
    fn an_order_read_in_capitals_or_unknown_steps_on_from_where_it_is() {
        let mut form = workout_with(|rules| rules.order = Some("Desc".into()));
        press(&mut form, &keys("jjjjjjj"));
        assert!(drawn(&form).contains("Order     descending"));
        form.on_key(KeyCode::Right);
        assert!(drawn(&form).contains("Order     as the server orders"));
        let mut form = workout_with(|rules| rules.order = Some("sideways".into()));
        press(&mut form, &keys("jjjjjjj"));
        assert!(drawn(&form).contains("Order     sideways"));
        form.on_key(KeyCode::Right);
        assert!(drawn(&form).contains("Order     ascending"));
    }

    #[test]
    fn a_test_that_takes_no_value_starts_from_true_and_a_number_field_from_nought() {
        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down]);
        press(&mut form, &[KeyCode::Left; 5]);
        assert!(
            drawn(&form).contains(&line("genre", "has a", "true")),
            "{}",
            drawn(&form)
        );
        let mut form = open();
        press(&mut form, &[KeyCode::Down, KeyCode::Down]);
        press(&mut form, &[KeyCode::Char('f'); 14]);
        assert!(
            drawn(&form).contains(&line("bpm", "contains", "0")),
            "{}",
            drawn(&form)
        );
        // A field the service does not list starts the list over.
        let mut form = workout_with(|rules| {
            rules.group = RuleGroup::All(vec![condition(
                "energy",
                Operator::Is,
                Operand::Text("high".into()),
            )]);
        });
        press(
            &mut form,
            &[KeyCode::Down, KeyCode::Down, KeyCode::Char('f')],
        );
        assert!(
            drawn(&form).contains(&line("title", "is", "\"high\"")),
            "{}",
            drawn(&form)
        );
    }

    #[test]
    fn a_service_that_allows_some_tests_on_a_field_offers_those_alone() {
        // As Plex: text fields are tested for what they are or hold, years
        // compared.
        fn operators(field: &str) -> &'static [Operator] {
            match field {
                "title" => &[Operator::Is, Operator::IsNot, Operator::Contains],
                _ => &[Operator::GreaterThan, Operator::LessThan],
            }
        }
        let vocabulary = RuleVocabulary {
            fields: &["title", "year"],
            operators,
            converts: false,
            custom_fields: false,
        };
        let mut playlist = workout();
        playlist.rules = Some(SmartRules::new(RuleGroup::All(vec![condition(
            "title",
            Operator::StartsWith,
            Operand::Text("Hey".into()),
        )])));
        let mut form = SmartForm::of(playlist, vocabulary);
        press(&mut form, &[KeyCode::Down, KeyCode::Down, KeyCode::Right]);
        assert!(
            drawn(&form).contains(&line("title", "is", "\"Hey\"")),
            "{}",
            drawn(&form)
        );
        press(&mut form, &[KeyCode::Right, KeyCode::Right, KeyCode::Right]);
        assert!(drawn(&form).contains(&line("title", "is", "\"Hey\"")));
        form.on_key(KeyCode::Left);
        assert!(drawn(&form).contains(&line("title", "contains", "\"Hey\"")));
        form.on_key(KeyCode::Char('f'));
        assert!(
            drawn(&form).contains(&line("year", "is greater than", "\"\"")),
            "{}",
            drawn(&form)
        );
    }

    #[test]
    fn a_smart_playlist_read_with_no_condition_is_renamed_without_the_blank_one_it_opens_on() {
        // As Plex reads one of every track, sorted at random.
        let mut form = workout_with(|rules| {
            rules.group = RuleGroup::All(Vec::new());
        });
        assert!(drawn(&form).contains(&line("title", "is", "\"\"")));
        form.on_key(KeyCode::Enter);
        typed(&mut form, "!");
        form.on_key(KeyCode::Enter);
        assert_eq!(
            form.on_key(KeyCode::Char('s')),
            Outcome::Update {
                id: "pl-1".into(),
                name: "Workout!".into(),
                update: SmartPlaylistUpdate {
                    name: Some("Workout!".into()),
                    ..SmartPlaylistUpdate::default()
                },
            }
        );
    }

    #[test]
    fn a_limit_is_a_number_of_tracks_or_a_share_of_those_that_match() {
        let mut form = workout_with(|rules| {
            rules.limit = None;
            rules.limit_percent = Some(25);
        });
        press(&mut form, &keys("jjjjjjjj"));
        assert!(drawn(&form).contains("Limit     25% of those that match"));
        // Typed again as it reads, it is the same limit.
        press(&mut form, &[KeyCode::Enter]);
        assert!(drawn(&form).contains("Limit     25%_"));
        form.on_key(KeyCode::Enter);
        assert_eq!(form.on_key(KeyCode::Char('s')), Outcome::Closed);
        let set = |typed_in: &str| {
            let mut form = workout_with(|rules| rules.limit_percent = Some(25));
            press(&mut form, &keys("jjjjjjjj"));
            form.on_key(KeyCode::Enter);
            press(&mut form, &[KeyCode::Backspace; 4]);
            typed(&mut form, typed_in);
            match form.on_key(KeyCode::Enter) {
                Outcome::Kept => {
                    let rules = saved_rules(&mut form);
                    Ok((rules.limit, rules.limit_percent))
                }
                Outcome::Refused(why) => Err(why),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(set(""), Ok((None, None)));
        assert_eq!(set("10%"), Ok((None, Some(10))));
        assert_eq!(set("30"), Ok((Some(30), None)));
        assert_eq!(set("100%"), Ok((None, Some(100))));
        assert_eq!(set("1%"), Ok((None, Some(1))));
        assert_eq!(set("0%"), Ok((None, None)));
        assert_eq!(set("101%"), Err(NO_LIMIT.into()));
    }

    #[test]
    fn a_playlist_synced_from_a_file_says_a_scan_may_undo_the_edit() {
        let mut playlist = workout();
        playlist.synced = true;
        let form = SmartForm::of(playlist, RuleVocabulary::NAVIDROME);
        assert!(
            drawn(&form).contains("It syncs from a file: the server's next scan may undo this.")
        );
        assert!(!drawn(&open()).contains("It syncs from a file"));
    }
}
