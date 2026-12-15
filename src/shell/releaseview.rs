//! A release newer than this build, offered to install there and then.
//!
//! Yes quits the app as `q` does; `main` then runs `sonora-tui-update` on
//! the terminal the app gave back, and starts the new version in its place.

use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use super::layout::centred;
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

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, release: &Release) {
    let Release::Offered(tag) = release else {
        return;
    };
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let lines = vec![
        Line::from(format!("sonora-tui {tag} is out.")),
        Line::from(""),
        Line::from(vec![
            Span::styled("y", bold),
            Span::raw(" update and restart   "),
            Span::styled("n", bold),
            Span::raw(" not now"),
        ]),
    ];
    let modal = centred(area, 44, lines.len() as u16 + 2);
    if modal.width < 4 || modal.height < 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(" Update ")
        .border_style(palette.rule());
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), inner);
}
