//! A release newer than this build, offered to install there and then.
//!
//! Yes quits the app as `q` does; `main` then runs `sonora-tui-update` on
//! the terminal the app gave back, and starts the new version in its place.

use ratatui::layout::Alignment;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use super::layout::centred;
use super::login::{app_box, BOX_WIDTH};
use super::theme::Palette;

/// Where a newer release stands this run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Release {
    /// None heard of, or the user said not now.
    #[default]
    Current,
    /// This tag is out: asking whether to update to it.
    Offered(String),
    /// Yes: the app quits to update and start again.
    Accepted,
}

/// Asks whether to update to `tag`, in the sign-in's box over the whole
/// terminal, with everything behind it gone dark: it comes up on its own,
/// a moment after the start, where a box like the others went unseen.
pub fn render(frame: &mut Frame, palette: &Palette, tag: &str) {
    let area = frame.area();
    for cell in &mut frame.buffer_mut().content {
        // The shape standing in for a cover is made of solid blocks, which
        // no colour makes quiet.
        if cell
            .symbol()
            .contains(|c| ('\u{2580}'..='\u{259f}').contains(&c))
        {
            cell.set_symbol(" ");
        }
        cell.set_style(Style::reset().fg(palette.placeholder));
    }

    let key = palette.accent_text().add_modifier(Modifier::BOLD);
    let lines = vec![
        Line::from(""),
        Line::styled(format!("sonora-tui {tag} is out"), palette.title()),
        Line::styled(
            concat!("You have ", env!("CARGO_PKG_VERSION"), "."),
            palette.subtitle(),
        ),
        Line::from(""),
        Line::from(vec![
            Span::styled("y", key),
            Span::raw("  update and restart     "),
            Span::styled("n", key),
            Span::raw("  not now"),
        ]),
        Line::from(""),
    ];
    let modal = centred(area, BOX_WIDTH, lines.len() as u16 + 2);
    frame.render_widget(Clear, modal);
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .block(app_box().border_style(palette.accent_text())),
        modal,
    );
}
