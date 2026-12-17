//! A small list over the view: a heading, its rows with one highlighted,
//! and a hint under them. What `a` asks which artist with, and the
//! Library row which libraries.

use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use super::layout::centred;
use super::theme::Palette;

/// One of `rows` to choose, in a list that takes the keys while it is up.
#[derive(Debug, Clone)]
pub struct Pick<T> {
    pub rows: Vec<T>,
    pub selected: usize,
}

/// What a key did to a [`Pick`].
#[derive(Debug, PartialEq)]
pub enum Picked<T> {
    Kept,
    Closed,
    Chosen(T),
}

impl<T: Clone> Pick<T> {
    pub fn new(rows: Vec<T>) -> Self {
        Self { rows, selected: 0 }
    }

    /// Every key is the list's while it is up: one let through would act on
    /// the view behind, which the list covers.
    pub fn on_key(&mut self, code: KeyCode) -> Picked<T> {
        match code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.selected = (self.selected + 1).min(self.rows.len().saturating_sub(1));
            }
            KeyCode::Char('k') | KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Enter => {
                return self
                    .rows
                    .get(self.selected)
                    .cloned()
                    .map_or(Picked::Closed, Picked::Chosen)
            }
            KeyCode::Esc | KeyCode::Char('q') => return Picked::Closed,
            _ => {}
        }
        Picked::Kept
    }
}

pub struct ListBox<'a> {
    pub title: &'a str,
    pub heading: &'a str,
    /// A search line under the heading, for a list that has one.
    pub search: Option<Line<'a>>,
    pub rows: Vec<String>,
    pub selected: usize,
    pub hint: &'a str,
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, list: ListBox) {
    // The rows that fit under the heading and over the hint, moved down
    // with the selection so the one Enter takes is always drawn.
    // As wide as its widest row, heading, line under it or hint, within
    // the screen: two folders deep in the same ones differ by their ends.
    let texts = (list.rows.iter().map(String::as_str)).chain([list.heading, list.hint]);
    let searched = list.search.as_ref().map(Line::width);
    let widest = texts
        .map(|text| Line::from(text).width())
        .chain(searched)
        .max()
        .unwrap_or(0);
    let width = u16::try_from(widest + 4).unwrap_or(u16::MAX).max(44);
    let head = 2 + usize::from(list.search.is_some());
    let fit = usize::from(area.height).saturating_sub(2 + head + 2).max(1);
    let first = list.selected.saturating_sub(fit - 1);
    let rows = list.rows.into_iter().enumerate().skip(first).take(fit);
    let rows = rows.map(|(i, row)| {
        let style = match i == list.selected {
            true => Style::default()
                .bg(palette.selection)
                .add_modifier(Modifier::BOLD),
            false => Style::default(),
        };
        Line::styled(row, style)
    });
    let lines: Vec<Line> = [Line::from(list.heading)]
        .into_iter()
        .chain(list.search)
        .chain([Line::from("")])
        .chain(rows)
        .chain([Line::from(""), Line::styled(list.hint, palette.subtitle())])
        .collect();
    let modal = centred(area, width, lines.len() as u16 + 2);
    if modal.width < 4 || modal.height < 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(palette.rule())
        .padding(ratatui::widgets::Padding::horizontal(1))
        .title(list.title)
        .title_style(palette.page_heading());
    frame.render_widget(Paragraph::new(lines).block(block), modal);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(width: u16, height: u16, selected: usize) -> String {
        drawn_with(width, height, selected, None)
    }

    fn drawn_with(width: u16, height: u16, selected: usize, search: Option<&str>) -> String {
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
        let list = || ListBox {
            title: " T ",
            heading: "Pick one?",
            search: search.map(Line::from),
            rows: vec!["Alpha".into(), "Bravo".into(), "Charlie".into()],
            selected,
            hint: "Esc.",
        };
        terminal
            .draw(|f| render(f, f.area(), &Palette::default(), list()))
            .expect("drawn");
        crate::shell::geometry::text(terminal.backend().buffer())
    }

    #[test]
    fn the_text_sits_a_column_in_from_the_border() {
        assert!(drawn(60, 20, 0).contains("│ Pick one?"));
    }

    #[test]
    fn on_a_screen_too_short_for_every_row_the_one_highlighted_is_drawn() {
        let screen = drawn(60, 5, 2);
        assert!(
            screen.contains("Charlie") && !screen.contains("Alpha"),
            "{screen}"
        );
    }

    #[test]
    fn a_search_line_takes_its_row_from_the_list_rather_than_from_the_hint() {
        let screen = drawn_with(60, 8, 2, Some("Search"));
        let whole = screen.contains("Search") && screen.contains("Esc.");
        assert!(whole && screen.contains("Charlie"), "{screen}");
        assert!(!screen.contains("Bravo"), "{screen}");
    }

    #[test]
    fn a_row_wider_than_the_box_widens_it_to_the_screen() {
        let backend = ratatui::backend::TestBackend::new(100, 12);
        let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
        let row = "Moods / Evenings / Winter / The longest folder of them all".to_string();
        let list = ListBox {
            title: " T ",
            heading: "Pick one?",
            search: None,
            rows: vec!["Alpha".into(), row.clone()],
            selected: 0,
            hint: "Esc.",
        };
        terminal
            .draw(|f| render(f, f.area(), &Palette::default(), list))
            .expect("drawn");
        let screen = crate::shell::geometry::text(terminal.backend().buffer());
        assert!(screen.contains(&row), "{screen}");
        // Left as it was for rows that fit.
        let bottom = format!("╰{}╯", "─".repeat(42));
        assert!(drawn(60, 20, 0).contains(&bottom));
    }

    #[test]
    fn a_box_needs_four_columns_and_three_rows_or_nothing_is_drawn() {
        assert!(drawn(4, 3, 0).contains('╭'));
        assert_eq!(drawn(3, 10, 0).trim(), "");
        assert_eq!(drawn(10, 2, 0).trim(), "");
    }
}
