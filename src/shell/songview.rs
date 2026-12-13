//! A song's own page, on `w`: what is known about it, who is credited on
//! it, and the artist who made it, as Sonora's song page shows them.
//!
//! The cursor walks the song, then its credits: enter plays the one and
//! opens the artist page of the other. Past the last credit, `j` reads on
//! down the page.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Frame;

use super::carousel::{self, truncate};
use super::nowplaying::format_time;
use super::theme::Palette;
use crate::library::{CreditGroup, CreditRow, SongPage};

/// The song's page as the pane holds it, and where the user is on it.
/// Goes onto the history whole, so coming back lands where it was left.
#[derive(Debug, Default)]
pub struct Open {
    /// The page, once its reply has landed.
    pub page: Option<SongPage>,
    /// The song itself at 0, then each credit in turn.
    pub cursor: usize,
    /// Lines of the page under its heading scrolled off the top.
    scroll: usize,
    /// Whether the next frame scrolls to the cursor: after the cursor
    /// moved, and not after `j` read on past it.
    follow: bool,
    /// The line the cursor's credit was drawn on, under the heading.
    drawn_at: Option<usize>,
}

impl Open {
    /// The page as it lands, the cursor on the song.
    pub fn of(page: SongPage) -> Self {
        Self {
            page: Some(page),
            ..Self::default()
        }
    }

    /// `j` and `k`: down the song and its credits, then on down the page;
    /// and back up, to the cursor first where it was read past.
    pub fn step(&mut self, down: bool) {
        let Some(page) = &self.page else { return };
        let last = page.credits.len();
        let read_past = self.drawn_at.is_some_and(|line| line < self.scroll);
        self.follow = true;
        match down {
            true if self.cursor < last => self.cursor += 1,
            true => {
                self.scroll += 1;
                self.follow = false;
            }
            false if read_past => {}
            false => self.cursor = self.cursor.saturating_sub(1),
        }
    }

    /// What enter on the song plays: the song alone, as Sonora's play
    /// button starts it.
    pub fn queued(&self) -> (Vec<crate::domain::Track>, usize, Option<String>) {
        let song = self.page.as_ref().map(|page| page.track.clone());
        let title = song.as_ref().map(|track| track.title.clone());
        (song.into_iter().collect(), 0, title)
    }

    /// The credit the cursor is on, none on the song itself.
    pub fn credit(&self) -> Option<&CreditRow> {
        let at = self.cursor.checked_sub(1)?;
        self.page.as_ref()?.credits.get(at)
    }
}

/// The cover's rows beside the song's name.
const COVER_ROWS: u16 = 6;
/// The narrowest the facts and the credits are drawn side by side.
const COLUMN: u16 = 34;
const GAP: u16 = 3;
/// A song with no more facts and details than these lists them all under
/// one heading, as Sonora does.
const FEW_FACTS: usize = 6;

pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    open: &mut Open,
    mut draw_cover: F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let Some(page) = open.page.as_ref() else {
        return;
    };
    // A column on the right for the scrollbar, taken whether or not the
    // bar is drawn, or the page would reflow the moment it outgrew the pane.
    let area = super::scrollbar::reserve(area);
    let top = hero(
        frame,
        area,
        palette,
        page,
        open.cursor == 0,
        &mut draw_cover,
    );
    let body = Rect {
        y: area.y + top,
        height: area.height.saturating_sub(top),
        ..area
    };
    let (lines, drawn_at) = body_lines(page, open.cursor, body.width, palette);
    let text = Paragraph::new(lines).wrap(Wrap { trim: false });
    let height = usize::from(body.height);
    let total = text.line_count(body.width);
    let most = total.saturating_sub(height);
    if open.follow {
        // The cursor's credit in sight, scrolled no further than it takes;
        // the song, above the page, brings it back to its top.
        open.scroll = match drawn_at {
            Some(line) => open.scroll.min(line).max((line + 1).saturating_sub(height)),
            None => 0,
        };
    }
    open.scroll = open.scroll.min(most);
    open.drawn_at = drawn_at;
    let scroll = u16::try_from(open.scroll).unwrap_or(u16::MAX);
    frame.render_widget(text.scroll((scroll, 0)), body);
    // Beside the page under the hero, which stays put: the bar measures
    // what scrolls, as the track list's does.
    super::scrollbar::render(frame, body, palette, total, open.scroll, height);
}

/// The cover beside the song's title lines: Sonora's hero. Gives the rows
/// it took and the blank one under them.
fn hero<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    page: &SongPage,
    lit: bool,
    draw_cover: &mut F,
) -> u16
where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let rows = COVER_ROWS.min(area.height);
    let cols = carousel::square_width(rows).min(area.width);
    let cover = page.track.cover.as_deref();
    let (text_x, used) = match cover {
        Some(_) => (cols + 2, rows),
        None => (0, 3),
    };
    if cover.is_some() {
        let at = Rect {
            width: cols,
            height: rows,
            ..area
        };
        carousel::cover_or_stand_in(frame, at, palette, cover, false, None, draw_cover);
    }
    let width = area.width.saturating_sub(text_x);
    let text = Rect {
        x: area.x + text_x,
        width,
        height: 3.min(area.height),
        ..area
    };
    let lines = title_lines(page, lit, width, palette);
    frame.render_widget(Paragraph::new(lines), text);
    (used + 1).min(area.height)
}

/// "Song", the name with E when explicit, lit when the cursor is on the
/// song, and what it is by, when and how long.
fn title_lines(page: &SongPage, lit: bool, width: u16, palette: &Palette) -> Vec<Line<'static>> {
    let track = &page.track;
    let dim = Style::default().fg(palette.dim);
    let name = Style::default()
        .fg(palette.text)
        .add_modifier(Modifier::BOLD);
    let name = match lit {
        true => name.bg(palette.selection),
        false => name,
    };
    let mut title = vec![Span::styled(
        truncate(&track.title, width.saturating_sub(2)),
        name,
    )];
    if track.explicit {
        title.push(Span::styled(" E", dim));
    }
    let by = [
        Some(track.artist.clone()),
        page.released.map(|day| day.to_string()),
    ]
    .into_iter()
    .flatten()
    .chain([format_time(track.duration)])
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    vec![
        Line::styled("SONG", dim.add_modifier(Modifier::BOLD)),
        Line::from(title),
        Line::styled(truncate(&by, width), dim),
    ]
}

/// The page under its hero: the facts beside the credits where there is
/// room for both, under them where not, then the artist and the
/// copyright. Gives the line the cursor's credit is on.
fn body_lines(
    page: &SongPage,
    cursor: usize,
    width: u16,
    palette: &Palette,
) -> (Vec<Line<'static>>, Option<usize>) {
    let side_by_side = width >= COLUMN * 2 + GAP;
    let column = match side_by_side {
        true => (width - GAP) / 2,
        false => width,
    };
    let facts = fact_lines(page, column, palette);
    let (credits, at) = credit_lines(page, cursor, column, palette);
    let (mut lines, drawn_at) = match side_by_side {
        true => {
            let rows = facts.len().max(credits.len());
            let mut left = facts.into_iter();
            let mut right = credits.into_iter();
            let beside = (0..rows).map(|_| {
                let left = left.next().unwrap_or_default();
                let pad = usize::from(column + GAP).saturating_sub(left.width());
                let mut spans = left.spans;
                spans.push(Span::raw(" ".repeat(pad)));
                spans.extend(right.next().unwrap_or_default().spans);
                Line::from(spans)
            });
            (beside.collect::<Vec<_>>(), at)
        }
        false => {
            let below = facts.len() + 1;
            let mut lines = facts;
            lines.push(Line::default());
            lines.extend(credits);
            (lines, at.map(|line| line + below))
        }
    };
    if let Some(artist) = &page.artist {
        lines.push(Line::default());
        lines.push(heading("About the artist", palette));
        let name = Style::default()
            .fg(palette.text)
            .add_modifier(Modifier::BOLD);
        lines.push(Line::styled(truncate(&artist.name, width), name));
        let biography = artist.biography.as_deref().unwrap_or_default().trim();
        let biography = match biography.is_empty() {
            true => "Explore the artist's popular songs and releases.",
            false => biography,
        };
        let text = Style::default().fg(palette.text);
        lines.extend(
            biography
                .lines()
                .map(|line| Line::styled(line.to_owned(), text)),
        );
    }
    if let Some(copyright) = &page.copyright {
        lines.push(Line::default());
        lines.push(Line::styled(
            truncate(copyright, width),
            Style::default().fg(palette.dim),
        ));
    }
    (lines, drawn_at)
}

fn heading(text: &str, palette: &Palette) -> Line<'static> {
    let style = Style::default()
        .fg(palette.heading)
        .add_modifier(Modifier::BOLD);
    Line::styled(text.to_uppercase(), style)
}

/// The facts and the details, each under its heading, or all under the
/// first where they are few.
fn fact_lines(page: &SongPage, width: u16, palette: &Palette) -> Vec<Line<'static>> {
    let facts = facts(page);
    let details = details(page);
    let (facts, details) = match facts.len() + details.len() <= FEW_FACTS {
        true => (facts.into_iter().chain(details).collect(), Vec::new()),
        false => (facts, details),
    };
    let mut lines = Vec::new();
    for (title, rows) in [("About this song", facts), ("Genres & details", details)] {
        if rows.is_empty() {
            continue;
        }
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(heading(title, palette));
        let names = rows
            .iter()
            .map(|(name, _)| name.len() + 2)
            .max()
            .unwrap_or_default();
        let room = usize::from(width).saturating_sub(names);
        for (name, value) in rows {
            let room = u16::try_from(room).unwrap_or(u16::MAX);
            lines.push(Line::from(vec![
                Span::styled(format!("{name:names$}"), Style::default().fg(palette.dim)),
                Span::styled(truncate(&value, room), Style::default().fg(palette.text)),
            ]));
        }
    }
    lines
}

/// What is known about the song, in Sonora's order.
fn facts(page: &SongPage) -> Vec<(&'static str, String)> {
    let isrc = page.track.isrc.clone();
    [
        ("Album", page.album.clone()),
        ("Released", page.released.map(|day| day.to_string())),
        ("Streams", page.plays.map(super::tracklist::grouped)),
        ("Position", page.position.map(|at| at.to_string())),
        ("Label", page.label.clone()),
        ("Popularity", page.popularity.map(|n| format!("{n}%"))),
        ("Album artist", page.album_artist.clone()),
        ("ISRC", isrc),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
    .collect()
}

/// What kind of song it is, and always whether it is explicit.
fn details(page: &SongPage) -> Vec<(&'static str, String)> {
    let listed = |values: &[String]| (!values.is_empty()).then(|| values.join(", "));
    let languages: Vec<String> = page
        .languages
        .iter()
        .map(|code| language(code).to_owned())
        .collect();
    let content = match page.track.explicit {
        true => "Explicit",
        false => "Clean",
    };
    [
        ("Genres", listed(&page.genres)),
        ("Tempo", page.tempo.map(|bpm| format!("{bpm} BPM"))),
        ("Tags", listed(&page.tags)),
        ("Moods", listed(&page.moods)),
        ("Language", listed(&languages)),
        ("Content", Some(content.to_owned())),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
    .collect()
}

/// The languages Sonora names, by their codes.
const LANGUAGES: &[(&str, &str)] = &[
    ("ar", "Arabic"),
    ("de", "German"),
    ("en", "English"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("hi", "Hindi"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("pt", "Portuguese"),
    ("ru", "Russian"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("zh", "Chinese"),
    ("zxx", "No linguistic content"),
];

/// A language Sonora names, by its code, and any other by the code.
fn language(code: &str) -> &str {
    let known = LANGUAGES.iter().find(|(known, _)| *known == code);
    known.map_or(code, |(_, name)| name)
}

/// The credits under their heading, grouped where any is not a
/// performer's. A credit with a page reads as a link; the cursor's is lit.
/// Gives the line the cursor's credit is on.
fn credit_lines(
    page: &SongPage,
    cursor: usize,
    width: u16,
    palette: &Palette,
) -> (Vec<Line<'static>>, Option<usize>) {
    let mut lines = vec![heading("Credits", palette)];
    let grouped = page
        .credits
        .iter()
        .any(|row| row.group != CreditGroup::Performance);
    let mut drawn_at = None;
    let mut previous = None;
    for (at, row) in page.credits.iter().enumerate() {
        if grouped && previous != Some(row.group) {
            lines.push(Line::styled(
                group_heading(row.group),
                Style::default().fg(palette.dim),
            ));
        }
        previous = Some(row.group);
        let lit = cursor == at + 1;
        if lit {
            drawn_at = Some(lines.len());
        }
        lines.push(credit_line(row, lit, width, palette));
    }
    (lines, drawn_at)
}

/// A group's heading, as Sonora names it.
fn group_heading(group: CreditGroup) -> &'static str {
    match group {
        CreditGroup::Performance => "Performers",
        CreditGroup::Writing => "Composition & lyrics",
        CreditGroup::Production => "Production & engineering",
        CreditGroup::Source => "Sources",
    }
}

fn credit_line(row: &CreditRow, lit: bool, width: u16, palette: &Palette) -> Line<'static> {
    let name = match row.artist.is_some() {
        true => Style::default().fg(palette.accent),
        false => Style::default().fg(palette.text),
    };
    let roles = Style::default().fg(palette.dim);
    let (name, roles) = match lit {
        true => (name.bg(palette.selection), roles.bg(palette.selection)),
        false => (name, roles),
    };
    let shown = truncate(&row.name, width);
    let room = width.saturating_sub(u16::try_from(shown.chars().count()).unwrap_or(u16::MAX));
    let after = truncate(&format!("  {}", row.roles), room);
    Line::from(vec![Span::styled(shown, name), Span::styled(after, roles)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_credits_stand_beside_the_facts_from_two_columns_of_34_and_their_gap() {
        let track = crate::domain::Track::sample("So What", "Miles Davis", Default::default());
        let page = SongPage {
            album: Some("Kind of Blue".into()),
            released: None,
            plays: None,
            position: None,
            label: None,
            popularity: None,
            album_artist: None,
            genres: Vec::new(),
            tempo: None,
            tags: Vec::new(),
            moods: Vec::new(),
            languages: Vec::new(),
            credits: Vec::new(),
            artist: None,
            copyright: None,
            track,
        };
        let palette = Palette::default();
        let first = |width| {
            let (lines, _) = body_lines(&page, 0, width, &palette);
            lines[0].to_string()
        };
        // Each column half of what the gap leaves.
        assert_eq!(first(71).find("CREDITS"), Some(37), "{:?}", first(71));
        assert_eq!(first(70).find("CREDITS"), None, "{:?}", first(70));
    }
}
