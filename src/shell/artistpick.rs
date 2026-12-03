//! `a` on a track credited to several artists: which one to open. A
//! collaboration or a featuring names each, and opening the first alone
//! left the others out of reach from the track. A small list over the
//! view, as `P`'s is, that takes the keys while it is up.

use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::domain::Credit;

use super::layout::centred;
use super::theme::Palette;

/// The artists up, in the order credited, and the one highlighted.
#[derive(Debug, Clone)]
pub struct Pick {
    pub artists: Vec<Credit>,
    pub selected: usize,
}

impl Pick {
    pub fn new(artists: Vec<Credit>) -> Self {
        Self {
            artists,
            selected: 0,
        }
    }
}

/// What a key did to the list.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Kept,
    Closed,
    Open(Credit),
}

/// Every key is the list's while it is up: one let through would act on
/// the view behind, which the list covers.
pub fn on_key(pick: &mut Pick, code: KeyCode) -> Outcome {
    match code {
        KeyCode::Char('j') | KeyCode::Down => {
            pick.selected = (pick.selected + 1).min(pick.artists.len().saturating_sub(1));
        }
        KeyCode::Char('k') | KeyCode::Up => pick.selected = pick.selected.saturating_sub(1),
        KeyCode::Enter => {
            return pick
                .artists
                .get(pick.selected)
                .cloned()
                .map_or(Outcome::Closed, Outcome::Open)
        }
        KeyCode::Esc | KeyCode::Char('q') => return Outcome::Closed,
        _ => {}
    }
    Outcome::Kept
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, pick: &Pick) {
    // The names that fit under the heading and over the hint, moved down
    // with the selection so the one Enter opens is always drawn.
    let fit = usize::from(area.height.saturating_sub(2 + 4)).max(1);
    let first = pick.selected.saturating_sub(fit - 1);
    let names = pick.artists.iter().enumerate().skip(first).take(fit);
    let names = names.map(|(i, artist)| {
        let style = match i == pick.selected {
            true => Style::default()
                .bg(palette.selection)
                .add_modifier(Modifier::BOLD),
            false => Style::default(),
        };
        Line::styled(artist.name.clone(), style)
    });
    let lines: Vec<Line> = [Line::from("Open which artist?"), Line::from("")]
        .into_iter()
        .chain(names)
        .chain([
            Line::from(""),
            Line::styled("Enter to open, Esc to close.", palette.subtitle()),
        ])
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
        .title(" Artist ")
        .title_style(palette.page_heading());
    frame.render_widget(Paragraph::new(lines).block(block), modal);
}
