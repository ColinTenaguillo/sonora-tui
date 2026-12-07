//! The tags of a track's file, field by field: what `T` opens over a
//! folder of music.

use crossterm::event::KeyCode;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use music::TrackTags;

use super::theme::Palette;

/// One line of the form: its label, and how its value is read from the
/// tags and written back into them.
struct Field {
    label: &'static str,
    read: fn(&TrackTags) -> String,
    write: fn(&mut TrackTags, String),
}

/// What Sonora's own editor offers, in its order. The lyrics are left as
/// they are: they are many lines, which a line of a form is not.
const FIELDS: [Field; 14] = [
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
        read: |t| t.year.clone(),
        write: |t, v| t.year = v,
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
pub struct TagForm {
    pub id: crate::domain::TrackId,
    /// The track as listed, which the status names.
    pub title: String,
    /// Where the file is, which heads the form.
    file: String,
    /// As read: what the form leaves alone goes back as it was.
    tags: TrackTags,
    values: Vec<String>,
    at: usize,
}

pub enum Outcome {
    Kept,
    Closed,
    /// The tags to write, which differ from those read.
    Write(Box<TrackTags>),
}

impl TagForm {
    pub fn new(id: crate::domain::TrackId, title: String, file: String, tags: TrackTags) -> Self {
        let values = FIELDS.iter().map(|f| (f.read)(&tags)).collect();
        Self {
            id,
            title,
            file,
            tags,
            values,
            at: 0,
        }
    }

    pub fn on_key(&mut self, key: KeyCode) -> Outcome {
        let last = FIELDS.len() - 1;
        match key {
            KeyCode::Esc => return Outcome::Closed,
            KeyCode::Enter => return self.written(),
            KeyCode::Down | KeyCode::Tab => self.at = if self.at == last { 0 } else { self.at + 1 },
            KeyCode::Up | KeyCode::BackTab => self.at = self.at.checked_sub(1).unwrap_or(last),
            KeyCode::Backspace => {
                self.values[self.at].pop();
            }
            KeyCode::Char(c) => self.values[self.at].push(c),
            _ => {}
        }
        Outcome::Kept
    }

    /// The tags as read, each line whose text changed written back
    /// without the spaces at its ends. A line left alone keeps its tag as
    /// it was, even one the line cannot show exactly: spaces at its ends, a
    /// name with a semicolon in it. Nothing to write where nothing changed.
    fn written(&self) -> Outcome {
        let mut tags = self.tags.clone();
        for (field, value) in FIELDS.iter().zip(&self.values) {
            if *value != (field.read)(&self.tags) {
                (field.write)(&mut tags, value.trim().to_owned());
            }
        }
        match tags == self.tags {
            true => Outcome::Closed,
            false => Outcome::Write(Box::new(tags)),
        }
    }
}

const WIDTH: u16 = 64;
/// The widest label and the space after it.
const LABEL: usize = 15;
/// What a value has room for: the box, less its borders, its padding, the
/// marker, the label and the cursor.
const VALUE: usize = WIDTH as usize - 2 - 2 - 2 - LABEL - 1;
/// The rows around the fields: the borders, the file and a blank line, and
/// a blank line and the two of help.
const AROUND: usize = 2 + 2 + 3;

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, form: &TagForm) {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut lines = vec![
        Line::styled(
            super::playlistedit::typing_end(&form.file, VALUE + LABEL),
            bold,
        ),
        Line::from(""),
    ];
    // On a terminal too short for every field, those that fit down to the
    // lit one, so what is typed is seen.
    let room = usize::from(area.height).saturating_sub(AROUND);
    let room = room.clamp(1, FIELDS.len());
    let fields = FIELDS.iter().zip(&form.values).enumerate();
    for (at, (field, value)) in fields.skip(form.at.saturating_sub(room - 1)).take(room) {
        let here = at == form.at;
        let mut spans = vec![
            Span::raw(if here { "› " } else { "  " }),
            Span::styled(format!("{:<LABEL$}", field.label), palette.subtitle()),
            Span::styled(super::playlistedit::typing_end(value, VALUE), bold),
        ];
        if here {
            spans.push(Span::styled("_", palette.subtitle()));
        }
        lines.push(Line::from(spans));
    }
    lines.extend([
        Line::from(""),
        Line::styled(
            "Artists apart by a semicolon. Up and down to move,",
            palette.subtitle(),
        ),
        Line::styled(
            "Enter to write the file, Esc to leave it as it was.",
            palette.subtitle(),
        ),
    ]);
    let modal = super::layout::centred(area, WIDTH, lines.len() as u16 + 2);
    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(super::playlistedit::frame_block(palette, " Tags ")),
        modal,
    );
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
        TagForm::new(id, "Charlie".into(), "/music/c.flac".into(), read())
    }

    fn press(form: &mut TagForm, code: KeyCode) -> Outcome {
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
            "Enter to write the file, Esc to leave it as it was.",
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
        // Up from the first field is the last: the comment.
        press(&mut form, KeyCode::Up);
        press(&mut form, KeyCode::Up);
        typed(&mut form, "  live  ");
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
            year: "1999".into(),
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
            |t| t.year.push('!'),
            |t| t.genre.push('!'),
            |t| t.composer.push('!'),
            |t| t.publisher.push('!'),
            |t| t.isrc.push('!'),
            |t| t.comment.push('!'),
        ];
        for (at, edit) in edits.iter().enumerate() {
            let id = crate::domain::TrackId("local:/music/c.flac".into());
            let mut form = TagForm::new(id, "t".into(), "/music/c.flac".into(), full.clone());
            (0..at).for_each(|_| drop(press(&mut form, KeyCode::Down)));
            press(&mut form, KeyCode::Char('!'));
            let Outcome::Write(tags) = press(&mut form, KeyCode::Enter) else {
                panic!("{} changed", FIELDS[at].label);
            };
            let mut wanted = full.clone();
            edit(&mut wanted);
            assert_eq!(*tags, wanted, "{}", FIELDS[at].label);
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
        let mut form = TagForm::new(id, "Charlie".into(), "/music/c.flac".into(), read.clone());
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
        assert!(screen.contains("› Comment"), "{screen}");
        assert!(screen.contains("  Year"), "{screen}");
        assert!(!screen.contains("Title"), "{screen}");
        assert!(screen.contains("Enter to write the file"), "{screen}");
        // With no room for a field, the lit one still.
        assert!(drawn_in(&form, 8).contains("› Comment"));
        drawn_in(&form, 3);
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
    fn a_long_value_shows_its_end_where_the_typing_is() {
        let mut form = form();
        typed(&mut form, &" and the rest".repeat(5));
        let screen = drawn(&form);
        assert!(screen.contains("and the rest_"), "{screen}");
        assert!(screen.contains("› Title          …"), "{screen}");
    }
}
