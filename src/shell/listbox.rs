//! A small list over the view: a heading, its rows with one highlighted,
//! and a hint under them. What `a` asks which artist with, and the
//! Library row which libraries.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use super::layout::centred;
use super::theme::Palette;

pub struct ListBox<'a> {
    pub title: &'a str,
    pub heading: &'a str,
    pub rows: Vec<String>,
    pub selected: usize,
    pub hint: &'a str,
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, list: ListBox) {
    // The rows that fit under the heading and over the hint, moved down
    // with the selection so the one Enter takes is always drawn.
    let fit = usize::from(area.height.saturating_sub(2 + 4)).max(1);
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
    let lines: Vec<Line> = [Line::from(list.heading), Line::from("")]
        .into_iter()
        .chain(rows)
        .chain([Line::from(""), Line::styled(list.hint, palette.subtitle())])
        .collect();
    let modal = centred(area, 44, lines.len() as u16 + 2);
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
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
        let list = || ListBox {
            title: " T ",
            heading: "Pick one?",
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
    fn a_box_needs_four_columns_and_three_rows_or_nothing_is_drawn() {
        assert!(drawn(4, 3, 0).contains('╭'));
        assert_eq!(drawn(3, 10, 0).trim(), "");
        assert_eq!(drawn(10, 2, 0).trim(), "");
    }
}
