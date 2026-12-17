//! Enter on the YouTube channel row: which of the channels and Google
//! accounts its sign-in reaches to go on as, without signing in again. A
//! small list over the view, as `a`'s is, that takes the keys while it is
//! up.

use music::Identity;
use ratatui::layout::Rect;
use ratatui::Frame;

use super::listbox::{self, ListBox};
use super::theme::Palette;

pub type Pick = listbox::Pick<Identity>;

/// How a channel reads: two Google accounts can go by one name, but not by
/// one address.
pub fn named(channel: &Identity) -> String {
    let account = &channel.account;
    match &account.detail {
        Some(detail) => format!("{} — {detail}", account.name),
        None => account.name.clone(),
    }
}

/// The list of `channels`, on the one in use.
pub fn new(channels: Vec<Identity>) -> Pick {
    let selected = channels.iter().position(|c| c.active).unwrap_or_default();
    Pick {
        rows: channels,
        selected,
    }
}

pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, pick: &Pick) {
    let rows = pick.rows.iter().map(|channel| {
        let mark = if channel.active { "(*)" } else { "( )" };
        format!("{mark} {}", named(channel))
    });
    let list = ListBox {
        title: " Channel ",
        heading: "Go on as which channel?",
        search: None,
        rows: rows.collect(),
        selected: pick.selected,
        hint: "Enter switches to it, Esc closes.",
    };
    listbox::render(frame, area, palette, list);
}
