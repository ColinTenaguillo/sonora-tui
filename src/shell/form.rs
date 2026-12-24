//! A form over the screen, a line of text for each field of what it
//! edits: the tags of a track's file, which `T` opens over a folder of
//! music.

use crossterm::event::KeyCode;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use music::{StationDraft, TrackTags};

use super::theme::Palette;
use super::RequestId;

/// One line of a form: its label, and how its value is read from what
/// the form edits and written back into it.
#[derive(Debug)]
pub struct Field<T> {
    label: &'static str,
    read: fn(&T) -> String,
    write: fn(&mut T, String),
}

/// What a form edits: the name on its frame, a line for each field, and
/// the two lines of help under them.
#[derive(Debug)]
pub struct Kind<T: 'static> {
    name: &'static str,
    fields: &'static [Field<T>],
    help: [&'static str; 2],
}

pub const TAGS: Kind<TrackTags> = Kind {
    name: " Tags ",
    fields: &TAG_FIELDS,
    help: [
        "Artists apart by a semicolon; space on the box ticks it.",
        "Up and down to move, Enter to write, Esc to leave.",
    ],
};

/// What Sonora's own editor offers, in its order. The lyrics are left as
/// they are: they are many lines, which a line of a form is not.
const TAG_FIELDS: [Field<TrackTags>; 14] = [
    Field {
        label: "Title",
        read: |t| t.title.clone(),
        write: |t, v| t.title = v,
    },
    Field {
        label: "Artists",
        read: |t| names(&t.artists),
        write: |t, v| t.artists = split(&v),
    },
    Field {
        label: "Track",
        read: |t| t.track_number.clone(),
        write: |t, v| t.track_number = v,
    },
    Field {
        label: "Track total",
        read: |t| t.track_total.clone(),
        write: |t, v| t.track_total = v,
    },
    Field {
        label: "Disc",
        read: |t| t.disc_number.clone(),
        write: |t, v| t.disc_number = v,
    },
    Field {
        label: "Disc total",
        read: |t| t.disc_total.clone(),
        write: |t, v| t.disc_total = v,
    },
    Field {
        label: "Album",
        read: |t| t.album.clone(),
        write: |t, v| t.album = v,
    },
    Field {
        label: "Album artists",
        read: |t| names(&t.album_artists),
        write: |t, v| t.album_artists = split(&v),
    },
    Field {
        label: "Year",
        read: |t| t.date.clone(),
        write: |t, v| t.date = v,
    },
    Field {
        label: "Genre",
        read: |t| t.genre.clone(),
        write: |t, v| t.genre = v,
    },
    Field {
        label: "Composer",
        read: |t| t.composer.clone(),
        write: |t, v| t.composer = v,
    },
    Field {
        label: "Publisher",
        read: |t| t.publisher.clone(),
        write: |t, v| t.publisher = v,
    },
    Field {
        label: "ISRC",
        read: |t| t.isrc.clone(),
        write: |t, v| t.isrc = v,
    },
    Field {
        label: "Comment",
        read: |t| t.comment.clone(),
        write: |t, v| t.comment = v,
    },
];

pub const STATION: Kind<StationDraft> = Kind {
    name: " Station ",
    fields: &STATION_FIELDS,
    help: [
        "The address is the stream's. Up and down to move,",
        "Enter to keep the station, Esc to leave it as it was.",
    ],
};

/// What a server keeps of a station; the logo is left as it was.
const STATION_FIELDS: [Field<StationDraft>; 3] = [
    Field {
        label: "Name",
        read: |d| d.name.clone(),
        write: |d, v| d.name = v,
    },
    Field {
        label: "Address",
        read: |d| d.address.clone(),
        write: |d, v| d.address = v,
    },
    Field {
        label: "Website",
        read: |d| d.homepage.clone().unwrap_or_default(),
        write: |d, v| d.homepage = Some(v).filter(|v| !v.is_empty()),
    },
];

/// Whether `draft` is a station a server can keep, by Sonora's rule: a
/// name, and a web address to stream from.
pub fn streamable(draft: &StationDraft) -> bool {
    let address = draft.address.to_ascii_lowercase();
    let web = address.starts_with("http://") || address.starts_with("https://");
    !draft.name.is_empty() && web && address.len() > 8
}

/// A file credits its artists one name each; the form writes them on one
/// line, apart by a semicolon, which a name has less often than a comma.
fn names(names: &[String]) -> String {
    names.join("; ")
}

fn split(line: &str) -> Vec<String> {
    let names = line.split(';').map(str::trim).filter(|n| !n.is_empty());
    names.map(str::to_owned).collect()
}

#[derive(Debug)]
pub struct Form<T: 'static, A> {
    /// What the form is of, which the shell acts on once it is written.
    pub about: A,
    /// What heads it, such as where the file is.
    heading: String,
    kind: &'static Kind<T>,
    /// As read: what the form leaves alone goes back as it was.
    pub read: T,
    values: Vec<String>,
    /// The box under the fields, where the form has one: what it says,
    /// and whether it is ticked.
    check: Option<(&'static str, bool)>,
    at: usize,
    /// The write on its way, until it is answered.
    pub saving: Option<RequestId>,
    /// Why it was refused, until the next key.
    pub refused: Option<String>,
    /// Whether one was asked for. One that failed may be half done: a year
    /// goes into each file of the album in turn.
    tried: bool,
}

/// The track whose file a form of tags is of.
#[derive(Debug)]
pub struct Tagged {
    pub id: crate::domain::TrackId,
    /// The track as listed, which the status names.
    pub title: String,
}

pub type TagForm = Form<TrackTags, Tagged>;

/// The form of a station, about the id the server keeps it under, or
/// none for a new one.
pub type StationForm = Form<StationDraft, Option<String>>;

pub enum Outcome<T> {
    Kept,
    Closed,
    /// What to write, which differs from what was read unless a write
    /// failed before.
    Write(Box<T>),
    /// The box ticked or not, which holds whatever is done with the rest.
    Checked(bool),
}

impl TagForm {
    /// The tags of the file at `file`, of the track `id` listed as `title`.
    pub fn tags(
        id: crate::domain::TrackId,
        title: String,
        file: String,
        tags: TrackTags,
        keep_dates: bool,
    ) -> Self {
        let form = Self::new(Tagged { id, title }, file, &TAGS, tags);
        Self {
            // Sonora's box: the file gets back the date it had, so it
            // keeps its place among what was added last.
            check: Some(("Keep file date", keep_dates)),
            ..form
        }
    }
}

impl<T, A> Form<T, A> {
    /// Its lines: a field each, and the box under them.
    fn lines(&self) -> usize {
        self.values.len() + usize::from(self.check.is_some())
    }
}

impl<T: Clone + PartialEq, A> Form<T, A> {
    pub fn new(about: A, heading: String, kind: &'static Kind<T>, read: T) -> Self {
        let values = kind.fields.iter().map(|f| (f.read)(&read)).collect();
        Self {
            about,
            heading,
            kind,
            read,
            values,
            check: None,
            at: 0,
            saving: None,
            refused: None,
            tried: false,
        }
    }

    pub fn on_key(&mut self, key: KeyCode) -> Outcome<T> {
        let last = self.lines() - 1;
        self.refused = None;
        match key {
            KeyCode::Esc => return Outcome::Closed,
            // What is typed now would not be in the write under way, and
            // would go with the form once that is done.
            _ if self.saving.is_some() => {}
            KeyCode::Enter => return self.written(),
            KeyCode::Down | KeyCode::Tab => self.at = (self.at + 1) % self.lines(),
            KeyCode::Up | KeyCode::BackTab => self.at = self.at.checked_sub(1).unwrap_or(last),
            _ if self.at == self.values.len() => return self.tick(key),
            KeyCode::Backspace => {
                self.values[self.at].pop();
            }
            KeyCode::Char(c) => self.values[self.at].push(c),
            _ => {}
        }
        Outcome::Kept
    }

    /// A key on the box, which takes a space and no text.
    fn tick(&mut self, key: KeyCode) -> Outcome<T> {
        match (&mut self.check, key) {
            (Some((_, ticked)), KeyCode::Char(' ')) => {
                *ticked = !*ticked;
                Outcome::Checked(*ticked)
            }
            _ => Outcome::Kept,
        }
    }

    /// What was read, each line whose text changed written back without
    /// the spaces at its ends. A line left alone keeps its value as it
    /// was, even one the line cannot show exactly: spaces at its ends, a
    /// name with a semicolon in it. Nothing to write where nothing changed,
    /// unless a write failed before.
    fn written(&mut self) -> Outcome<T> {
        let mut written = self.read.clone();
        for (field, value) in self.kind.fields.iter().zip(&self.values) {
            if *value != (field.read)(&self.read) {
                (field.write)(&mut written, value.trim().to_owned());
            }
        }
        let tried = std::mem::replace(&mut self.tried, true);
        match written == self.read && !tried {
            true => Outcome::Closed,
            false => Outcome::Write(Box::new(written)),
        }
    }
}

const WIDTH: u16 = 64;
/// The widest label and the space after it.
const LABEL: usize = 15;
/// The rows around the fields but the note's: the borders, the heading and
/// a blank line, and a blank line and the two of help.
const AROUND: usize = 2 + 2 + 3;

pub fn render<T, A>(frame: &mut Frame, area: Rect, palette: &Palette, form: &Form<T, A>) {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let inside = super::playlistedit::inside(area, WIDTH);
    let mut lines = vec![
        Line::styled(super::playlistedit::typing_end(&form.heading, inside), bold),
        Line::from(""),
    ];
    let note = note(form, inside, palette);
    // On a terminal too short for every line, those that fit down to the
    // lit one, so what is typed is seen.
    let room = usize::from(area.height).saturating_sub(AROUND + note.len());
    let room = room.clamp(1, form.lines());
    let shown = (0..form.lines()).skip(form.at.saturating_sub(room - 1));
    lines.extend(shown.take(room).map(|at| line(form, palette, at, inside)));
    let [first, second] = form.kind.help;
    lines.push(Line::from(""));
    lines.extend(note);
    lines.extend([
        Line::styled(first, palette.subtitle()),
        Line::styled(second, palette.subtitle()),
    ]);
    let modal = super::layout::centred(area, WIDTH, lines.len() as u16 + 2);
    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(super::playlistedit::frame_block(palette, form.kind.name)),
        modal,
    );
}

/// That a write is under way, or why it was refused: no line for neither.
fn note<T, A>(form: &Form<T, A>, inside: usize, palette: &Palette) -> Vec<Line<'static>> {
    let said = match (form.saving, &form.refused) {
        (Some(_), _) => super::waiting::animated("saving…"),
        (None, Some(why)) => why.into(),
        (None, None) => return Vec::new(),
    };
    super::playlistedit::note_lines(&said, inside, palette)
}

/// The form's line `at`, `inside` columns wide: a field with its label and
/// value, the cursor after the lit one, or past the fields the box.
fn line<'a, T, A>(form: &'a Form<T, A>, palette: &Palette, at: usize, inside: usize) -> Line<'a> {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    // What the marker, the label and the cursor leave a value.
    let room = inside.saturating_sub(2 + LABEL + 1);
    let here = at == form.at;
    let mut spans = vec![Span::raw(if here { "› " } else { "  " })];
    match (form.kind.fields.get(at), form.values.get(at)) {
        (Some(field), Some(value)) => {
            spans.push(Span::styled(
                format!("{:<LABEL$}", field.label),
                palette.subtitle(),
            ));
            spans.push(Span::styled(
                super::playlistedit::typing_end(value, room),
                bold,
            ));
            if here {
                spans.push(Span::styled("_", palette.subtitle()));
            }
        }
        _ => {
            let (label, ticked) = form.check.unwrap_or_default();
            spans.push(Span::styled(if ticked { "[x] " } else { "[ ] " }, bold));
            spans.push(Span::styled(label, palette.subtitle()));
        }
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read() -> TrackTags {
        TrackTags {
            title: "Charlie".into(),
            artists: vec!["Tester".into(), "Earth, Wind & Fire".into()],
            album: "Gapless Test".into(),
            track_number: "3".into(),
            lyrics: "la la\nla".into(),
            ..Default::default()
        }
    }

    fn form() -> TagForm {
        let id = crate::domain::TrackId("local:/music/c.flac".into());
        TagForm::tags(id, "Charlie".into(), "/music/c.flac".into(), read(), false)
    }

    fn press<T: Clone + PartialEq, A>(form: &mut Form<T, A>, code: KeyCode) -> Outcome<T> {
        form.on_key(code)
    }

    fn typed(form: &mut TagForm, text: &str) {
        for c in text.chars() {
            press(form, KeyCode::Char(c));
        }
    }

    fn drawn(form: &TagForm) -> String {
        drawn_in(form, 30)
    }

    fn drawn_in(form: &TagForm, height: u16) -> String {
        let backend = ratatui::backend::TestBackend::new(80, height);
        let mut terminal = ratatui::Terminal::new(backend).expect("a terminal");
        let palette = Palette::default();
        terminal
            .draw(|f| render(f, f.area(), &palette, form))
            .expect("drawn");
        let buffer = terminal.backend().buffer();
        let rows = (0..buffer.area.height).map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        });
        rows.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn the_form_draws_the_file_and_each_field_as_read_the_first_one_lit() {
        let screen = drawn(&form());
        for line in [
            "╭ Tags ",
            "/music/c.flac",
            "› Title          Charlie_",
            "  Artists        Tester; Earth, Wind & Fire",
            "  Track          3",
            "  Album          Gapless Test",
            "  Comment",
            "Artists apart by a semicolon; space on the box ticks it.",
            "Up and down to move, Enter to write, Esc to leave.",
        ] {
            assert!(screen.contains(line), "{line}:\n{screen}");
        }
    }

    #[test]
    fn typing_goes_into_the_lit_field_and_enter_writes_what_changed_and_keeps_the_rest() {
        let mut form = form();
        typed(&mut form, " (Take 2)");
        press(&mut form, KeyCode::Down);
        typed(&mut form, "; Sax  ;");
        // Up from the first line is the last, whether to keep the file's
        // date, and the comment above it.
        press(&mut form, KeyCode::Up);
        press(&mut form, KeyCode::Up);
        press(&mut form, KeyCode::Up);
        typed(&mut form, "  live  ");
        press(&mut form, KeyCode::Tab);
        press(&mut form, KeyCode::Tab);
        press(&mut form, KeyCode::Tab);
        assert!(drawn(&form).contains("› Artists"), "{}", drawn(&form));
        press(&mut form, KeyCode::Char('x'));
        press(&mut form, KeyCode::Backspace);
        let Outcome::Write(tags) = press(&mut form, KeyCode::Enter) else {
            panic!("the tags changed");
        };
        assert_eq!(tags.title, "Charlie (Take 2)");
        assert_eq!(tags.artists, ["Tester", "Earth, Wind & Fire", "Sax"]);
        assert_eq!(tags.comment, "live");
        assert_eq!(
            (tags.album.as_str(), tags.track_number.as_str()),
            ("Gapless Test", "3")
        );
        assert_eq!(tags.lyrics, "la la\nla", "the lyrics as they were");
    }

    #[test]
    fn each_line_reads_its_own_tag_and_writes_it_back_alone() {
        let full = TrackTags {
            title: "t".into(),
            artists: vec!["a".into()],
            track_number: "1".into(),
            track_total: "2".into(),
            disc_number: "3".into(),
            disc_total: "4".into(),
            album: "al".into(),
            album_artists: vec!["aa".into()],
            date: "1999".into(),
            genre: "g".into(),
            composer: "c".into(),
            publisher: "p".into(),
            isrc: "i".into(),
            comment: "co".into(),
            lyrics: "l".into(),
        };
        let edits: [fn(&mut TrackTags); 14] = [
            |t| t.title.push('!'),
            |t| t.artists[0].push('!'),
            |t| t.track_number.push('!'),
            |t| t.track_total.push('!'),
            |t| t.disc_number.push('!'),
            |t| t.disc_total.push('!'),
            |t| t.album.push('!'),
            |t| t.album_artists[0].push('!'),
            |t| t.date.push('!'),
            |t| t.genre.push('!'),
            |t| t.composer.push('!'),
            |t| t.publisher.push('!'),
            |t| t.isrc.push('!'),
            |t| t.comment.push('!'),
        ];
        for (at, edit) in edits.iter().enumerate() {
            let id = crate::domain::TrackId("local:/music/c.flac".into());
            let file = "/music/c.flac".into();
            let mut form = TagForm::tags(id, "t".into(), file, full.clone(), false);
            (0..at).for_each(|_| drop(press(&mut form, KeyCode::Down)));
            press(&mut form, KeyCode::Char('!'));
            let Outcome::Write(tags) = press(&mut form, KeyCode::Enter) else {
                panic!("{} changed", TAG_FIELDS[at].label);
            };
            let mut wanted = full.clone();
            edit(&mut wanted);
            assert_eq!(*tags, wanted, "{}", TAG_FIELDS[at].label);
        }
    }

    #[test]
    fn a_line_left_alone_keeps_its_tag_as_read_though_the_line_cannot_show_it() {
        let read = TrackTags {
            title: "Charlie".into(),
            artists: vec!["Earth; Wind".into()],
            comment: " 0042 ".into(),
            ..Default::default()
        };
        let id = crate::domain::TrackId("local:/music/c.flac".into());
        let file = "/music/c.flac".into();
        let mut form = TagForm::tags(id, "Charlie".into(), file, read.clone(), false);
        assert!(matches!(press(&mut form, KeyCode::Enter), Outcome::Closed));
        typed(&mut form, "!");
        let Outcome::Write(tags) = press(&mut form, KeyCode::Enter) else {
            panic!("the title changed");
        };
        let wanted = TrackTags {
            title: "Charlie!".into(),
            ..read
        };
        assert_eq!(*tags, wanted);
    }

    #[test]
    fn a_terminal_too_short_for_every_field_shows_those_down_to_the_lit_one() {
        let mut form = form();
        let screen = drawn_in(&form, 14);
        assert!(screen.contains("› Title"), "{screen}");
        assert!(screen.contains("  Album          Gapless Test"), "{screen}");
        assert!(!screen.contains("Album artists"), "{screen}");
        // Up from the first is the last, drawn as it is lit.
        press(&mut form, KeyCode::Up);
        let screen = drawn_in(&form, 14);
        assert!(screen.contains("› [ ] Keep file date"), "{screen}");
        assert!(screen.contains("  Comment"), "{screen}");
        press(&mut form, KeyCode::Up);
        let screen = drawn_in(&form, 14);
        assert!(screen.contains("› Comment"), "{screen}");
        assert!(screen.contains("  Year"), "{screen}");
        assert!(!screen.contains("Title"), "{screen}");
        assert!(screen.contains("Enter to write"), "{screen}");
        // With no room for a field, the lit one still.
        assert!(drawn_in(&form, 8).contains("› Comment"));
        drawn_in(&form, 3);
    }

    #[test]
    fn the_last_line_keeps_the_file_s_date_and_space_there_ticks_it_and_types_nothing() {
        let mut form = form();
        let screen = drawn(&form);
        assert!(screen.contains("  [ ] Keep file date"), "{screen}");
        press(&mut form, KeyCode::Up);
        assert!(matches!(
            press(&mut form, KeyCode::Char('x')),
            Outcome::Kept
        ));
        press(&mut form, KeyCode::Backspace);
        let ticked = press(&mut form, KeyCode::Char(' '));
        assert!(matches!(ticked, Outcome::Checked(true)));
        let screen = drawn(&form);
        assert!(screen.contains("› [x] Keep file date"), "{screen}");
        let unticked = press(&mut form, KeyCode::Char(' '));
        assert!(matches!(unticked, Outcome::Checked(false)));
        // What it says goes with the tags: written alone, nothing is.
        press(&mut form, KeyCode::Down);
        let screen = drawn(&form);
        assert!(screen.contains("› Title          Charlie_"), "{screen}");
        assert!(matches!(press(&mut form, KeyCode::Enter), Outcome::Closed));
        // A form opened with it ticked shows it so.
        let id = crate::domain::TrackId("local:/music/c.flac".into());
        let file = "/music/c.flac".into();
        let kept = TagForm::tags(id, "Charlie".into(), file, read(), true);
        let screen = drawn(&kept);
        assert!(screen.contains("  [x] Keep file date"), "{screen}");
    }

    #[test]
    fn enter_with_nothing_changed_and_esc_write_nothing() {
        let mut form = form();
        typed(&mut form, "x");
        press(&mut form, KeyCode::Backspace);
        press(&mut form, KeyCode::Down);
        typed(&mut form, " ");
        assert!(matches!(press(&mut form, KeyCode::Enter), Outcome::Closed));
        let mut form = self::form();
        typed(&mut form, "new");
        assert!(matches!(press(&mut form, KeyCode::Esc), Outcome::Closed));
        assert!(matches!(press(&mut form, KeyCode::Left), Outcome::Kept));
    }

    #[test]
    fn a_station_is_kept_with_a_name_and_a_web_address_to_stream_from() {
        let draft = |name: &str, address: &str| StationDraft {
            name: name.into(),
            address: address.into(),
            ..Default::default()
        };
        assert!(streamable(&draft("Jazz", "http://jazz.test/live")));
        assert!(streamable(&draft("Jazz", "HTTPS://j.test")));
        assert!(!streamable(&draft("", "http://jazz.test/live")), "no name");
        assert!(
            !streamable(&draft("Jazz", "ftp://jazz.test/live")),
            "not the web"
        );
        assert!(!streamable(&draft("Jazz", "jazz.test/live")), "no scheme");
        assert!(!streamable(&draft("Jazz", "https://")), "no host");
        assert!(!streamable(&draft("Jazz", "http://j")), "next to none");
    }

    #[test]
    fn a_website_emptied_in_a_station_is_none_and_the_logo_stays() {
        let read = StationDraft {
            name: "Jazz".into(),
            address: "http://jazz.test/live".into(),
            homepage: Some("https://jazz.test".into()),
            cover: Some("https://jazz.test/logo.png".into()),
        };
        let mut form: StationForm =
            Form::new(Some("1".into()), "Jazz".into(), &STATION, read.clone());
        press(&mut form, KeyCode::Up);
        for _ in 0.."https://jazz.test".len() {
            press(&mut form, KeyCode::Backspace);
        }
        let Outcome::Write(written) = press(&mut form, KeyCode::Enter) else {
            panic!("the website changed");
        };
        assert_eq!(
            *written,
            StationDraft {
                homepage: None,
                ..read
            }
        );
    }

    #[test]
    fn a_long_value_shows_its_end_where_the_typing_is() {
        let mut form = form();
        typed(&mut form, &" and the rest".repeat(5));
        let screen = drawn(&form);
        assert!(screen.contains("and the rest_"), "{screen}");
        assert!(screen.contains("› Title          …"), "{screen}");
    }

    #[test]
    fn a_long_title_in_japanese_or_on_a_narrow_terminal_shows_its_end_where_the_typing_is() {
        let drawn = |width: u16, title: String| {
            let id = crate::domain::TrackId("local:/music/c.flac".into());
            let file = format!("/{}c.flac", "music/".repeat(12));
            let tags = TrackTags { title, ..read() };
            let form = TagForm::tags(id, "Charlie".into(), file, tags, false);
            let buf =
                crate::shell::geometry::draw(width, 30, |f, area, p| render(f, area, p, &form));
            crate::shell::geometry::text(&buf)
        };
        // Each letter takes two columns.
        let screen = drawn(80, format!("{}end", "音".repeat(30)));
        assert!(screen.contains("› Title          …"), "{screen}");
        assert!(screen.contains("end_"), "{screen}");
        for width in [64, 63, 50, 36] {
            let screen = drawn(width, format!("{}end", "and the ".repeat(6)));
            assert!(screen.contains("end_ │"), "{width}: {screen}");
            // The file's own name, which is at the end of its path.
            assert!(screen.contains("/c.flac │"), "{width}: {screen}");
        }
    }
}
