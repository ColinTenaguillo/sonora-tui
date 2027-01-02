//! The main pane: the carousel rows.
//!
//! This mirrors the web client's "Music" page — titled rows of covers, the
//! first of them the web's shortcuts.

use ratatui::layout::Rect;
use ratatui::Frame;

use super::carousel::{self, Card, CarouselState, CARD_HEIGHT};
use super::theme::Palette;
use crate::browse::{HomeRow, More};

/// One titled row of the home page.
#[derive(Debug)]
pub struct Row {
    pub heading: String,
    /// Covers in a strip, or a block of links.
    pub kind: crate::browse::RowKind,
    pub cards: Vec<Card>,
    pub state: CarouselState,
    /// The page the row is the first of, where the service links one.
    pub more: Option<crate::browse::More>,
    /// The row the app makes of stations: none of the service's is it,
    /// whatever it is headed.
    pub stations: bool,
}

impl Row {
    /// Where the card selected is among `cards`, the row's as it is read
    /// again: the one that opens or plays the same, the nearest to its place
    /// where there are two. A song is known by its id: one played since has
    /// one more play to its count. A row left at its first card is to stay
    /// there, showing what is new.
    fn lit_among(&self, cards: &[Card]) -> Option<usize> {
        let at = self.state.selected;
        let lit = self.cards.get(at).filter(|_| at > 0)?.target.as_ref()?;
        let same = |card: &Card| match lit {
            carousel::Target::Track(track) => super::stands_for(card, &track.id),
            lit => card.target.as_ref() == Some(lit),
        };
        let found = cards.iter().enumerate().filter(|(_, card)| same(card));
        found.map(|(i, _)| i).min_by_key(|i| i.abs_diff(at))
    }
}

#[derive(Debug, Default)]
pub struct HomeState {
    /// What this page is called, when it is one opened from Explore rather
    /// than a section of its own. Explore's own list has none: it is named
    /// by the nav entry that is highlighted.
    pub heading: Option<String>,
    /// Whose page this is, when it is an account's: who they are is drawn
    /// over the rows, in place of a heading. Its own `rows` are empty, as
    /// its shelves are the rows of this page.
    pub account: Option<crate::library::AccountPage>,
    pub rows: Vec<Row>,
    /// Which row has the selection.
    pub row: usize,
    /// Rows scrolled past the top of the pane.
    pub scroll: usize,
}

impl HomeState {
    /// Step down a line within a block of links, or on to the next row
    /// when there is no line left below.
    pub fn down(&mut self, visible: usize, width: u16) {
        if !self.step_within(true, width) {
            self.row_down(visible);
        }
    }

    /// As [`down`], upwards.
    pub fn up(&mut self, visible: usize, width: u16) {
        if !self.step_within(false, width) {
            self.row_up(visible);
        }
    }

    /// Move a line inside a block of links. Returns whether it moved —
    /// false means the selection is already at that edge of the block,
    /// or the row is not one, and the caller should leave the row instead.
    fn step_within(&mut self, down: bool, width: u16) -> bool {
        match self.current_row_mut() {
            Some(row) if row.kind == crate::browse::RowKind::Links => {
                step_within_links(row, down, width)
            }
            _ => false,
        }
    }

    pub fn row_down(&mut self, visible: usize) {
        self.step_row(true, visible);
    }

    pub fn row_up(&mut self, visible: usize) {
        self.step_row(false, visible);
    }

    /// Move to the next or previous row and pull `scroll` just far enough
    /// that it is drawn.
    ///
    /// Nothing ever wrote `scroll` before: the renderer read it and the
    /// movement keys did not, so the last rows of the page could not be
    /// reached at all on a short terminal — they were simply never drawn.
    fn step_row(&mut self, down: bool, visible: usize) {
        super::cursor::step(&mut self.row, down, 1, self.rows.len());
        super::cursor::scroll_into_view(&mut self.scroll, self.row, visible);
    }

    /// Scroll to where the selected row is whole in the pane the page is
    /// about to be drawn in, `height` by `width`. The key that moved there
    /// scrolled by the rows drawn before it, and those after may be taller,
    /// or the window smaller since. In a taller one, back up from the blank
    /// under the last row while a row above has the room.
    pub fn settle(&mut self, height: u16, width: u16) {
        let whole_up_to = |page: &Self| page.scroll + rows_to_land_in(height, width, page);
        while self.scroll > 0 {
            self.scroll -= 1;
            if whole_up_to(self) < self.rows.len() {
                self.scroll += 1;
                break;
            }
        }
        // One taller than the pane is drawn from its top.
        while self.row > self.scroll && self.row >= whole_up_to(self) {
            self.scroll += 1;
        }
    }

    /// Take `rows` in place of the page's. A row that was there already
    /// keeps the card it was moved to, wherever that is now, and the
    /// selection stays on its row. Where the one or the other is gone, its
    /// place is kept, or the last when there are fewer now: a page read
    /// again kept a row or a card past its end selected, and enter opened
    /// nothing.
    pub fn replace_rows(&mut self, mut rows: Vec<Row>) {
        // The selection stays on the row it was on, wherever that is now,
        // and the rows scrolled past move with it: a row arriving above it
        // does not slide the page under it. Of two rows of one heading, it
        // stays on the same one.
        if let Some(lit) = self.rows.get(self.row).map(|row| row.heading.clone()) {
            let nth = self.rows[..self.row]
                .iter()
                .filter(|r| r.heading == lit)
                .count();
            let mut same = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.heading == lit);
            if let Some((at, _)) = same.nth(nth) {
                self.scroll = (self.scroll + at).saturating_sub(self.row);
                self.row = at;
            }
        }
        let mut old = std::mem::take(&mut self.rows);
        for row in &mut rows {
            // Taken out as it is matched, so two rows of one heading each
            // find their own.
            let Some(at) = old.iter().position(|r| r.heading == row.heading) else {
                continue;
            };
            let was = old.remove(at);
            let selected = was.lit_among(&row.cards).unwrap_or(was.state.selected);
            row.state.selected = selected.min(row.cards.len().saturating_sub(1));
            row.state.offset = was.state.offset.min(row.state.selected);
        }
        self.rows = rows;
        self.row = self.row.min(self.rows.len().saturating_sub(1));
        self.scroll = self.scroll.min(self.row);
    }

    /// The carousel the user is currently moving through.
    pub fn current_row_mut(&mut self) -> Option<&mut Row> {
        self.rows.get_mut(self.row)
    }

    pub fn current_row(&self) -> Option<&Row> {
        self.rows.get(self.row)
    }
}

/// The heading of the row a service's picks are in, which stays first.
pub const QUICK_PICKS: &str = "Quick picks";

/// The heading of the row the app makes of the stations the service's rows
/// hold and of the playlists it fills from rules.
pub const STATIONS: &str = "Stations";

/// The rows every home page opens with, in this order, as Sonora's does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lead {
    Played,
    Releases,
    Stations,
    Picks,
}

impl Lead {
    /// Which of them a row is, the app's or the service's own under one of
    /// the names services give it: sonora reads every feed in English.
    fn of(heading: &str, more: Option<&More>) -> Option<Self> {
        match more {
            Some(More::Releases) => return Some(Self::Releases),
            Some(More::Picks) => return Some(Self::Picks),
            _ => {}
        }
        match heading.trim().to_lowercase().as_str() {
            "recently played" | "continue streaming" | "continue listening" => Some(Self::Played),
            "new releases" | "new releases for you" | "newest releases" => Some(Self::Releases),
            _ => None,
        }
    }
}

/// The home page's rows: the service's, opened by what was played lately,
/// the new releases, the stations and the editors' picks, after the quick
/// picks where there are any. A row the service has of one of these gives
/// way to the app's, so none is there twice, unless it opens a page and so
/// says more, and leads the page itself where the app has none. Of
/// stations, it is a row of nothing else, all of them on the app's.
///
/// `drawn` is the page while it is looked at: a row of these already on it
/// stays where it is, and one that only arrives now goes to the end, so
/// nothing moves under the listener's eyes, as on Sonora's page. The
/// stations drawn keep their cards as they are, the new ones after them.
pub fn compose(
    mut rows: Vec<HomeRow>,
    added: [Option<HomeRow>; 4],
    drawn: Option<&[Row]>,
) -> Vec<HomeRow> {
    let kinds = [Lead::Played, Lead::Releases, Lead::Stations, Lead::Picks];
    let leads = kinds.into_iter().zip(added).filter_map(|(kind, added)| {
        let held = drawn.into_iter().flatten().find(|row| is_drawn(kind, row));
        // The one row that fills in two lots, the playlists after the
        // page: drawn, it keeps its cards and takes the new ones after them.
        let added = match (kind, held) {
            (Lead::Stations, Some(held)) => Some(extended(held, added)),
            _ => added,
        };
        let is = |row: &HomeRow| match kind {
            Lead::Stations => added.as_ref().is_some_and(|app| stations_on(row, app)),
            kind => Lead::of(&row.heading, row.more.as_ref()) == Some(kind),
        };
        let own = rows.extract_if(.., |row| is(row)).reduce(|first, _| first);
        // The service's row drawn under a heading of its own is not swapped
        // for the app's under the listener's eyes.
        let stays = |own: &HomeRow| {
            let other = added.as_ref().is_some_and(|row| row.heading != own.heading);
            other && held.is_some_and(|held| held.heading == own.heading)
        };
        let row = match own {
            Some(own) if own.more.is_some() || own.own_played || stays(&own) => Some(own),
            own => added.or(own),
        };
        Some((kind, row?))
    });
    let leads: Vec<(Lead, HomeRow)> = leads.collect();
    let Some(drawn) = drawn else {
        let at = usize::from(rows.first().is_some_and(|row| row.heading == QUICK_PICKS));
        rows.splice(at..at, leads.into_iter().map(|(_, row)| row));
        return rows;
    };
    // Quick picks that arrive at the head of a page in view put every
    // row drawn one further down.
    let headed = |heading: Option<&str>| heading == Some(QUICK_PICKS);
    let arrived = headed(rows.first().map(|row| &*row.heading))
        && !headed(drawn.first().map(|row| &*row.heading));
    let place = |kind| {
        let at = drawn.iter().position(|row| is_drawn(kind, row));
        at.map_or(usize::MAX, |at| at + usize::from(arrived))
    };
    let mut leads: Vec<(usize, HomeRow)> = (leads.into_iter())
        .map(|(kind, row)| (place(kind), row))
        .collect();
    // From the top down, so each lands where it was.
    leads.sort_by_key(|(place, _)| *place);
    for (place, row) in leads {
        rows.insert(place.min(rows.len()), row);
    }
    rows
}

/// Whether `row` of a page as drawn is the leading row of this `kind`. Of
/// stations it is the app's own: no row of a service's is one by its name.
fn is_drawn(kind: Lead, row: &Row) -> bool {
    match kind {
        Lead::Stations => row.stations,
        kind => Lead::of(&row.heading, row.more.as_ref()) == Some(kind),
    }
}

/// Whether `row` of the service's holds nothing but stations that are all
/// on `app`, the app's row of them, and opens no page of its own: the
/// app's then stands for it. The quick picks stay first whatever they are.
fn stations_on(row: &HomeRow, app: &HomeRow) -> bool {
    let on = |card: &Card| {
        let station = matches!(card.target, Some(carousel::Target::Station(_)));
        station && app.cards.iter().any(|held| held.target == card.target)
    };
    let theirs = row.more.is_none() && row.heading != QUICK_PICKS;
    theirs && row.cards.iter().all(on)
}

/// The app's row of stations as `held` on the page looked at, with the
/// cards of `fresh` it lacks after its own: none on it moves or changes.
fn extended(held: &Row, fresh: Option<HomeRow>) -> HomeRow {
    let mut cards = held.cards.clone();
    for card in fresh.into_iter().flat_map(|row| row.cards) {
        let room = cards.len() < super::ADDED_LIMIT;
        if room && !cards.iter().any(|held| held.target == card.target) {
            cards.push(card);
        }
    }
    HomeRow {
        heading: held.heading.clone(),
        kind: held.kind,
        cards,
        more: None,
        own_played: false,
        stations: true,
    }
}

/// Whether the app's row opening `more` would be drawn among `rows`: none
/// of the service's own of that kind opens a page, and so stands for it.
pub fn lacks(rows: &[HomeRow], more: &More) -> bool {
    let kind = Lead::of("", Some(more));
    let own = |row: &HomeRow| Lead::of(&row.heading, row.more.as_ref()) == kind;
    !rows.iter().any(|row| row.more.is_some() && own(row))
}

/// The cards of what `plays` came from, the newest play first: each album
/// once, and the song itself where it names no album, as Sonora's shelf of
/// what was played lately holds them.
pub fn played<'a>(plays: impl Iterator<Item = &'a crate::domain::Track>) -> Vec<Card> {
    // An album and a song may go by the same id.
    let mut seen = std::collections::HashSet::new();
    plays
        .filter_map(|track| {
            let album = (track.album_id.as_ref()).filter(|_| !track.album.trim().is_empty());
            let Some(id) = album else {
                return seen.insert((false, &track.id.0)).then(|| Card {
                    title: track.title.clone(),
                    subtitle: track.artist.clone(),
                    cover_url: track.cover.clone(),
                    target: Some(crate::domain::Target::Track(Box::new(track.clone()))),
                    ..Card::default()
                });
            };
            // Credited to others than the song, as a compilation is, the
            // album is not the song's artists' to open.
            let credited = !track.album_artist.is_empty() && track.album_artist != track.artist;
            let (subtitle, artists) = match credited {
                true => (track.album_artist.clone(), Vec::new()),
                false => (track.artist.clone(), track.artists.clone()),
            };
            seen.insert((true, id)).then(|| Card {
                title: track.album.clone(),
                subtitle,
                detail: (track.released).map_or_else(String::new, |date| date.year().to_string()),
                cover_url: track.cover.clone(),
                target: Some(crate::domain::Target::Album(id.clone())),
                artists,
                ..Card::default()
            })
        })
        .collect()
}

/// Up or down a line in a wrapped block of links. False at the block's
/// edge, where the row is left instead.
fn step_within_links(row: &mut Row, down: bool, width: u16) -> bool {
    let titles = row.cards.iter().map(|c| c.title.as_str());
    let across = carousel::pill_across(titles, row.state.selected, down, width);
    if let Some(at) = across {
        row.state.selected = at;
    }
    across.is_some()
}

/// Rows above the first row: two for a page's own heading, or as many as
/// an account's head takes in a pane `width` by `height`, as the renderer
/// draws it. Counted from the page itself, so the keys and the scrollbar
/// cannot assume a header the page has not got.
fn header_height_of(state: &HomeState, width: u16, height: u16) -> u16 {
    head_of(state, width, height).height
}

/// How many lines of what an account wrote its page draws: Sonora folds it
/// to three.
const ABOUT_LINES: u16 = 3;

/// Where the head of a page goes in a pane `width` by `height`.
///
/// Worked out once, without drawing, so the keys count the rows under it
/// the way the renderer draws them.
struct Head {
    /// The rows and columns of an account's picture, where the pane has
    /// room for one.
    portrait: Option<(u16, u16)>,
    /// The column its text starts at, past the picture.
    text: u16,
    /// The lines drawn of what the account wrote.
    about: u16,
    /// The lines at its foot that say a page with no shelf has none, with
    /// the blank under them.
    vacant: u16,
    /// With the blank under it.
    height: u16,
}

fn head_of(state: &HomeState, width: u16, height: u16) -> Head {
    let Some(who) = state.account.as_ref() else {
        return Head {
            portrait: None,
            text: 0,
            about: 0,
            vacant: 0,
            height: 2 * u16::from(state.heading.is_some()),
        };
    };
    let rows = carousel::COVER_HEIGHT;
    let cols = carousel::square_width(rows);
    // What the head leaves whole under it: the links to those around the
    // account, where the page starts with them, and a row of cards, as the
    // shelves are what the page was opened for, or the two lines a page
    // with none says. In a short pane the picture gives way to it, then
    // what the account wrote, a line at a time.
    let cards = crate::browse::RowKind::Carousel;
    let shelves = state.rows.iter().any(|row| row.kind == cards);
    let links = state.rows.first().filter(|row| row.kind != cards);
    let links = links.map_or(0, |row| row_height_of(row, width) + 1);
    let under = links + if shelves { row_height(cards) } else { 2 };
    // Those two lines stand over the links, a blank between.
    let vacant = if shelves { 0 } else { 3 };
    let room = height > rows + under && cols + 2 < width;
    let portrait = room.then_some((rows, cols));
    let text = portrait.map_or(0, |(_, cols)| cols + 2);
    let named = 1 + u16::from(!facts(who).is_empty());
    let left = height.saturating_sub(named + 1 + under);
    let wrapped = |about: &String| super::artistview::bio_rows(about.as_str().into(), width - text);
    let about = (who.about.as_ref().map_or(0, wrapped)).min(ABOUT_LINES.min(left));
    let said = named + about;
    Head {
        portrait,
        text,
        about,
        vacant,
        // The picture is taller than the most that is said beside it.
        height: portrait.map_or(said, |(rows, _)| rows) + 1 + vacant,
    }
}

/// How many accounts follow this one and how many it follows, then its
/// handle, each where the service says: Sonora's line under the name.
fn facts(who: &crate::library::AccountPage) -> String {
    use super::artistview::compact;
    let followers = |n| match n {
        1 => "1 follower".to_owned(),
        _ => format!("{} followers", compact(n)),
    };
    let facts = [
        who.followers.map(followers),
        who.following.map(|n| format!("{} following", compact(n))),
        who.handle.as_ref().map(|handle| format!("@{handle}")),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// What a page with no shelf says, in Sonora's words: an account's own is
/// waiting on its service, anyone else's shares nothing.
fn nothing_public(own: bool) -> [&'static str; 2] {
    let why = match own {
        true => "What your service puts on your profile shows here.",
        false => "This account shares no songs or playlists.",
    };
    ["Nothing public yet", why]
}

/// Who an account is, over its shelves: its picture where `head` has room
/// for one, then its name, its facts and the first lines of what it wrote.
fn render_account<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    (who, head): (&crate::library::AccountPage, &Head),
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    use ratatui::text::{Line, Span};
    use ratatui::widgets::{Paragraph, Wrap};
    if let Some((rows, cols)) = head.portrait {
        let at = Rect {
            width: cols,
            height: rows.min(area.height),
            ..area
        };
        let (picture, name) = (who.picture.as_deref(), Some(who.name.as_str()));
        carousel::cover_or_stand_in(frame, at, palette, picture, true, name, draw_cover);
    }
    let beside = Rect {
        x: area.x + head.text,
        width: area.width - head.text,
        ..area
    };
    let facts = Some(facts(who)).filter(|facts| !facts.is_empty());
    // Beside the name, as an artist's page says it: what `F` changes
    // there. Nothing where the key is for the card under the cursor, and
    // a long name gives way to it.
    let follows = who.followed.map(|followed| match followed {
        true => "   following",
        false => "   not following",
    });
    let room = beside
        .width
        .saturating_sub(follows.map_or(0, |said| said.len() as u16));
    let name = Span::styled(carousel::truncate(&who.name, room), palette.title());
    let follows = follows.map(|said| Span::styled(said, palette.faded()));
    let mut said = vec![Line::from_iter([name].into_iter().chain(follows))];
    said.extend(facts.map(|facts| Line::styled(facts, palette.faded())));
    let under = said.len() as u16;
    frame.render_widget(Paragraph::new(said), beside);
    if let Some(about) = who.about.as_deref().filter(|_| under < area.height) {
        let at = Rect {
            y: area.y + under,
            height: head.about.min(area.height - under),
            ..beside
        };
        frame.render_widget(Paragraph::new(about).wrap(Wrap { trim: true }), at);
    }
}

/// How many of `rows` the renderer will draw in `height`, at `width`.
///
/// Counted the same way the renderer lays them out — a block of links is
/// shorter than a carousel and wraps on a narrow pane, so dividing by one
/// row height put the selection on rows that were never drawn.
pub fn visible_rows_of(height: u16, width: u16, state: &HomeState) -> usize {
    let body = height.saturating_sub(header_height_of(state, width, height));
    // The last row may be cut off by the pane's edge and still counts —
    // it is drawn, so the keys must be able to reach it.
    visible_and_cut(body, width, state).0
}

/// Where each row from the scroll lands in `body` rows: its index, its top,
/// and the rows it is drawn in, the last cut by the pane's edge.
///
/// The renderer draws from this and the keys count from it, so the two
/// cannot disagree: counting heights apart from the drawing said two rows
/// fitted where one did, and put the selection on rows never drawn.
fn layout(rows: &[Row], scroll: usize, body: u16, width: u16) -> Vec<(usize, u16, u16)> {
    let mut y = 0u16;
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(scroll) {
        if y >= body {
            break;
        }
        let wanted = row_height_of(row, width);
        out.push((i, y, wanted.min(body - y)));
        // The blank line between one row and the next.
        y += wanted + 1;
    }
    out
}

/// How many rows fit in `body`, and whether the last of them is cut off by
/// the pane's edge — which is what stops the selection landing on a
/// half-drawn row: a whole last row needs no scrolling, a cut one does.
fn visible_and_cut(body: u16, width: u16, state: &HomeState) -> (usize, bool) {
    let laid = layout(&state.rows, state.scroll, body, width);
    let cut = laid
        .last()
        .is_some_and(|&(i, _, drawn)| drawn < row_height_of(&state.rows[i], width));
    (laid.len(), cut)
}

/// The rows the selection may land in without scrolling: those drawn, less
/// the last when the pane's edge cuts it. Landing there left the selection
/// half drawn and the page looking stuck; scrolling it up whole is what
/// the web client does.
pub fn rows_to_land_in(height: u16, width: u16, state: &HomeState) -> usize {
    super::cursor::landable(visible_and_cut(
        height.saturating_sub(header_height_of(state, width, height)),
        width,
        state,
    ))
}

/// The rows above a page's block of links once it is scrolled to the top,
/// as one taller than the pane is; none with the selection on another row.
/// In a pane `height` by `width`, which is what says how tall the page's
/// head is.
pub fn above_links(height: u16, width: u16, state: &HomeState) -> Option<u16> {
    let links = state.current_row()?.kind == crate::browse::RowKind::Links;
    links.then(|| header_height_of(state, width, height) + carousel::HEADING_ROWS)
}

pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    state: &HomeState,
    focused: bool,
    liked: super::carousel::Liked<'_>,
    mut draw_cover: F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    if area.width == 0 || area.height == 0 {
        return;
    }

    // A column on the right for the scrollbar, so a row's last card does not
    // run under it. Taken whether or not the bar is drawn, or the layout
    // would shift as soon as the page grew past one screen.
    let area = super::scrollbar::reserve(area);

    let mut y = area.y;

    // A page opened from Explore is headed by its own name -- the genre
    // the user pressed enter on. Without it the rows arrived under
    // whatever the nav still highlighted, and a genre page read as though
    // Explore itself had changed.
    let head = head_of(state, area.width, area.height);
    if let Some(who) = state.account.as_ref() {
        let said = head.height - head.vacant;
        let under = Rect {
            height: (said - 1).min(area.height),
            ..area
        };
        render_account(frame, under, palette, (who, &head), &mut draw_cover);
        if head.vacant > 0 && said < area.height {
            let at = Rect {
                y: area.y + said,
                height: (head.vacant - 1).min(area.height - said),
                ..area
            };
            let said = nothing_public(who.own).map(ratatui::text::Line::from);
            frame.render_widget(ratatui::widgets::Paragraph::new(said.to_vec()), at);
        }
    } else if let Some(heading) = state.heading.as_deref() {
        frame.render_widget(
            ratatui::widgets::Paragraph::new(ratatui::text::Line::styled(
                heading.to_string(),
                palette.title(),
            )),
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            },
        );
    }
    y += head.height;

    // Each row is a heading plus its items, laid out as the module asked.
    //
    // A row at the bottom of the page shows as much of itself as fits and
    // is cut off by the pane's edge, the way the web client leaves one
    // half-scrolled. Dropping it instead left a band of empty pane, and it
    // is the cut that tells the reader the page carries on. Whatever fits
    // is drawn, down to the heading alone: every view cuts at the edge the
    // same way, and a floor here left a band of pane the others did not.
    let bottom = area.y + area.height;
    let top = y;
    for (i, offset, height) in layout(
        &state.rows,
        state.scroll,
        bottom.saturating_sub(top),
        area.width,
    ) {
        let row = &state.rows[i];
        let y = top + offset;
        let is_focused = focused && i == state.row;

        // A card row does not know which of the page's rows it is.
        super::mouse::in_row(i, || match row.kind {
            // Page links: pills wrapped over as many lines as they need,
            // headed like any other row. They carry no artwork, so a
            // carousel drew them as empty grey squares -- eight rows of
            // nothing per row of links -- and one line of them cut the
            // rest of Explore's genres behind a "see all".
            crate::browse::RowKind::Links => {
                carousel::render_heading(
                    frame,
                    Rect {
                        x: area.x,
                        y,
                        width: area.width,
                        height: 1,
                    },
                    palette,
                    &row.heading,
                    is_focused,
                    false,
                    false,
                );
                if height > 2 {
                    let cards: Vec<&Card> = row.cards.iter().collect();
                    carousel::render_pills_wrapped(
                        frame,
                        Rect {
                            x: area.x,
                            y: y + 2,
                            width: area.width,
                            height: height - 2,
                        },
                        palette,
                        &cards,
                        is_focused.then_some(row.state.selected),
                    );
                }
            }
            crate::browse::RowKind::Carousel => {
                carousel::render(
                    frame,
                    Rect {
                        x: area.x,
                        y,
                        width: area.width,
                        height,
                    },
                    palette,
                    carousel::Row {
                        heading: &row.heading,
                        cards: &row.cards,
                        state: &row.state,
                        focused: is_focused,
                        always_more: row.more.is_some(),
                        liked,
                    },
                    &mut draw_cover,
                );
            }
        });
    }

    // Beside the rows, below the heading: it does not scroll, so a bar
    // spanning it measures the wrong thing.
    let header = head.height;
    super::scrollbar::render(
        frame,
        Rect {
            x: area.x,
            y: area.y + header,
            width: area.width,
            height: area.height.saturating_sub(header),
        },
        palette,
        state.rows.len(),
        state.scroll,
        visible_rows_of(area.height, area.width, state),
    );
}

/// How tall a row of each kind wants to be.
///
/// A line of pills is shorter than a strip of covers, so a single height
/// would leave a gap under every block of links.
fn row_height(kind: crate::browse::RowKind) -> u16 {
    // Both are a heading, the blank under it, and the content. The blank is
    // where a selected card's shade reaches, so it can mark the top of the
    // artwork without covering the heading.
    //
    // A carousel used to take one row more than that, which put two blank
    // lines between two carousels — and cost a section on a short terminal. The loop's own gap is
    // the space between rows; the row itself does not carry a second one.
    const HEADING: u16 = carousel::HEADING_ROWS;
    match kind {
        crate::browse::RowKind::Carousel => CARD_HEIGHT + HEADING,
        // One line of pills: the least a block of links takes. The block
        // itself wraps, so `row_height_of` has the real figure.
        crate::browse::RowKind::Links => carousel::PILL_HEIGHT + HEADING,
    }
}

/// How tall this row is at `width`: its kind's height, except a block of
/// links, which wraps and so is as tall as its lines.
fn row_height_of(row: &Row, width: u16) -> u16 {
    match row.kind {
        crate::browse::RowKind::Links => {
            carousel::pill_block_height(&row.cards, width) + carousel::HEADING_ROWS
        }
        kind => row_height(kind),
    }
}

#[cfg(test)]
mod tests {
    use crate::browse::{HomeRow, More, RowKind};

    fn row(heading: &str, more: Option<More>) -> HomeRow {
        HomeRow {
            heading: heading.into(),
            kind: RowKind::Carousel,
            cards: vec![super::Card::new(heading, "")],
            more,
            own_played: false,
            stations: false,
        }
    }

    fn headings(rows: &[HomeRow]) -> Vec<&str> {
        rows.iter().map(|row| row.heading.as_str()).collect()
    }

    #[test]
    fn the_page_opens_with_what_was_played_the_new_releases_and_the_picks_after_the_quick_picks() {
        let feed = || vec![row("Quick picks", None), row("Mixes", None)];
        let played = || Some(row("Recently played", None));
        let releases = || Some(row("New releases", Some(More::Releases)));
        let picks = || Some(row("Editors' picks", Some(More::Picks)));
        let all = super::compose(feed(), [played(), releases(), None, picks()], None);
        let leads = ["Recently played", "New releases", "Editors' picks"];
        assert_eq!(
            headings(&all),
            [&["Quick picks"], &leads[..], &["Mixes"]].concat()
        );
        // Nothing picked: they open the page.
        let unpicked = super::compose(
            vec![row("Mixes", None)],
            [played(), releases(), None, picks()],
            None,
        );
        assert_eq!(headings(&unpicked), [&leads[..], &["Mixes"]].concat());
        let alone = super::compose(feed(), [None, None, None, picks()], None);
        assert_eq!(headings(&alone), ["Quick picks", "Editors' picks", "Mixes"]);
        let none = super::compose(Vec::new(), [None, releases(), None, picks()], None);
        assert_eq!(headings(&none), ["New releases", "Editors' picks"]);
    }

    #[test]
    fn a_row_of_the_service_s_own_gives_way_to_the_app_s_unless_it_opens_a_page() {
        let played = || Some(row("Recently played", None));
        let releases = || Some(row("New releases", Some(More::Releases)));
        let picks = || Some(row("Editors' picks", Some(More::Picks)));
        // The service's names for the same rows, in any case, each drawn once.
        let own = vec![
            row("Mixes", None),
            row("Continue Listening", None),
            row(" new releases for you ", None),
            row("Recently Played", None),
        ];
        let page = super::compose(own.clone(), [played(), releases(), None, picks()], None);
        assert_eq!(
            headings(&page),
            ["Recently played", "New releases", "Editors' picks", "Mixes"]
        );
        // Where the app has none, the service's first of the kind leads.
        let theirs = super::compose(own, [None, None, None, None], None);
        assert_eq!(
            headings(&theirs),
            ["Continue Listening", " new releases for you ", "Mixes"]
        );
        // A row that opens a page says more than the app's.
        let linked = vec![
            row("Mixes", None),
            row("Out now", Some(More::Releases)),
            row("Recently played", Some(More::Shelf("played".into()))),
            row("Staff picks", Some(More::Picks)),
        ];
        let kept = super::compose(linked, [played(), releases(), None, picks()], None);
        let cards = |at: usize| kept[at].cards[0].title.as_str();
        assert_eq!(
            headings(&kept),
            ["Recently played", "Out now", "Staff picks", "Mixes"]
        );
        assert_eq!(kept[0].more, Some(More::Shelf("played".into())));
        assert_eq!((cards(1), cards(2)), ("Out now", "Staff picks"));
    }

    #[test]
    fn on_a_page_in_view_a_leading_row_stays_where_it_is_and_a_new_one_goes_to_the_end() {
        let feed = || {
            vec![
                row("Quick picks", None),
                row("Mixes", None),
                row("Radio", None),
            ]
        };
        let played = || Some(row("Recently played", None));
        let releases = || Some(row("New releases", Some(More::Releases)));
        let picks = || Some(row("Editors' picks", Some(More::Picks)));
        let seen = |headings: &[&str]| -> Vec<super::Row> {
            let rows = headings.iter().map(|heading| match *heading {
                "New releases" => row(heading, Some(More::Releases)),
                "Editors' picks" => row(heading, Some(More::Picks)),
                heading => row(heading, None),
            });
            rows.map(|row| super::Row {
                heading: row.heading,
                kind: row.kind,
                cards: row.cards,
                state: Default::default(),
                stations: false,
                more: row.more,
            })
            .collect()
        };
        // Only what was played is drawn: the two that arrive go below.
        let drawn = seen(&["Quick picks", "Recently played", "Mixes", "Radio"]);
        let page = super::compose(feed(), [played(), releases(), None, picks()], Some(&drawn));
        assert_eq!(
            headings(&page),
            [
                "Quick picks",
                "Recently played",
                "Mixes",
                "Radio",
                "New releases",
                "Editors' picks"
            ]
        );
        // Quick picks that arrive over it put each one row further down.
        let drawn = seen(&["Recently played", "Mixes", "Radio", "New releases"]);
        let page = super::compose(feed(), [played(), releases(), None, None], Some(&drawn));
        assert_eq!(
            headings(&page),
            [
                "Quick picks",
                "Recently played",
                "Mixes",
                "Radio",
                "New releases"
            ]
        );
        // Drawn there, they stay there, and what was played arrives last.
        let drawn = seen(&[
            "Quick picks",
            "Mixes",
            "Editors' picks",
            "Radio",
            "New releases",
        ]);
        let page = super::compose(feed(), [played(), releases(), None, picks()], Some(&drawn));
        assert_eq!(
            headings(&page),
            [
                "Quick picks",
                "Mixes",
                "Editors' picks",
                "Radio",
                "New releases",
                "Recently played"
            ]
        );
    }

    /// A row of stations, each a card named and known by its id.
    fn stations(heading: &str, ids: &[&str]) -> HomeRow {
        let card = |id: &&str| super::Card {
            target: Some(super::carousel::Target::Station((*id).to_owned())),
            ..super::Card::new(*id, "")
        };
        HomeRow {
            cards: ids.iter().map(card).collect(),
            ..row(heading, None)
        }
    }

    /// The row the app makes of them.
    fn own_stations(ids: &[&str]) -> HomeRow {
        HomeRow {
            stations: true,
            ..stations(super::STATIONS, ids)
        }
    }

    fn titles(row: &HomeRow) -> Vec<&str> {
        row.cards.iter().map(|card| card.title.as_str()).collect()
    }

    #[test]
    fn the_stations_follow_what_was_played_and_the_new_releases_and_stand_for_a_row_of_them() {
        let played = || Some(row("Recently played", None));
        let releases = || Some(row("New releases", Some(More::Releases)));
        let picks = || Some(row("Editors' picks", Some(More::Picks)));
        let app = || Some(own_stations(&["jazz", "rock", "smart"]));
        let feed = || {
            vec![
                row("Quick picks", None),
                // Nothing but stations that are all on the app's row.
                stations("Radio for you", &["jazz", "rock"]),
                row("Mixes", None),
            ]
        };
        let page = super::compose(feed(), [played(), releases(), app(), picks()], None);
        assert_eq!(
            headings(&page),
            [
                "Quick picks",
                "Recently played",
                "New releases",
                "Stations",
                "Editors' picks",
                "Mixes"
            ]
        );
        // With no row of the app's, the service's is all there is of them.
        let theirs = super::compose(feed(), [played(), None, None, None], None);
        assert_eq!(
            headings(&theirs),
            ["Quick picks", "Recently played", "Radio for you", "Mixes"]
        );
        // One that opens a page says more, as does one with a station the
        // app's row has no room for, or with a card that is no station.
        let paged = HomeRow {
            more: Some(More::Shelf("radio".into())),
            ..stations("All stations", &["jazz"])
        };
        let mut mixed = stations("Mixed", &["jazz"]);
        mixed.cards.push(super::Card::new("An album", ""));
        let kept = vec![paged, stations("More stations", &["jazz", "folk"]), mixed];
        let page = super::compose(kept, [None, None, app(), None], None);
        assert_eq!(
            headings(&page),
            ["Stations", "All stations", "More stations", "Mixed"]
        );
        // Quick picks of nothing but stations are still the quick picks.
        let picked = vec![stations("Quick picks", &["jazz"])];
        let page = super::compose(picked, [None, None, app(), None], None);
        assert_eq!(headings(&page), ["Quick picks", "Stations"]);
        // A playlist the app's row holds is no station: a row with it stays.
        let playlist = || {
            let target = Some(super::carousel::Target::Playlist("workout".into()));
            let card = super::Card::new("Workout", "");
            super::Card { target, ..card }
        };
        let mut filled = own_stations(&["jazz"]);
        filled.cards.push(playlist());
        let mut theirs = stations("For you", &["jazz"]);
        theirs.cards.push(playlist());
        let page = super::compose(vec![theirs], [None, None, Some(filled), None], None);
        assert_eq!(headings(&page), ["Stations", "For you"]);
    }

    #[test]
    fn the_stations_drawn_stay_where_they_are_and_take_the_new_ones_after_their_own() {
        let feed = || vec![row("Quick picks", None), row("Mixes", None)];
        let seen = |rows: Vec<HomeRow>| super::super::home_rows(rows);
        let app = |ids: &[&str]| Some(own_stations(ids));
        // Drawn under Mixes with two cards: a third arrives, in another
        // order, and one it has is no longer listed.
        let drawn = seen(vec![
            row("Quick picks", None),
            row("Mixes", None),
            own_stations(&["jazz", "rock"]),
        ]);
        let fresh = app(&["smart", "rock"]);
        let page = super::compose(feed(), [None, None, fresh, None], Some(&drawn));
        assert_eq!(headings(&page), ["Quick picks", "Mixes", "Stations"]);
        assert_eq!(titles(&page[2]), ["jazz", "rock", "smart"]);
        // Drawn so, it is still the row that keeps its cards.
        let again = seen(page);
        let page = super::compose(feed(), [None, None, app(&["folk"]), None], Some(&again));
        assert_eq!(titles(&page[2]), ["jazz", "rock", "smart", "folk"]);
        // With nothing listed any more, it stays as it is drawn.
        let page = super::compose(feed(), [None, None, None, None], Some(&drawn));
        assert_eq!(headings(&page), ["Quick picks", "Mixes", "Stations"]);
        assert_eq!(titles(&page[2]), ["jazz", "rock"]);
        // It holds no more than a row of the app's does.
        let many: Vec<String> = (0..30).map(|n| format!("station {n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let page = super::compose(feed(), [None, None, app(&many), None], Some(&drawn));
        assert_eq!(page[2].cards.len(), super::super::ADDED_LIMIT);
        // Arriving on a page looked at, it goes under the others.
        let drawn = seen(feed());
        let fresh = app(&["jazz"]);
        let page = super::compose(feed(), [None, None, fresh, None], Some(&drawn));
        assert_eq!(headings(&page), ["Quick picks", "Mixes", "Stations"]);
        // A row of a service's own under that name is not the app's, which
        // arrives under it, and is the one of the two to keep its cards.
        let theirs = || stations(super::STATIONS, &["folk"]);
        let feed = || vec![theirs(), row("Mixes", None)];
        let drawn = seen(feed());
        let page = super::compose(feed(), [None, None, app(&["jazz"]), None], Some(&drawn));
        assert_eq!(headings(&page), ["Stations", "Mixes", "Stations"]);
        assert_eq!(titles(&page[0]), ["folk"]);
        assert_eq!(titles(&page[2]), ["jazz"]);
        let drawn = seen(page);
        let fresh = app(&["rock", "jazz"]);
        let page = super::compose(feed(), [None, None, fresh, None], Some(&drawn));
        assert_eq!(headings(&page), ["Stations", "Mixes", "Stations"]);
        assert_eq!(titles(&page[0]), ["folk"]);
        assert_eq!(titles(&page[2]), ["jazz", "rock"]);
    }

    #[test]
    fn the_service_s_account_of_what_was_played_everywhere_stands_for_the_app_s() {
        let own = HomeRow {
            own_played: true,
            stations: false,
            ..row("Recently played", None)
        };
        let mut added = row("Recently played", None);
        added.cards[0].title = "here".into();
        let page = super::compose(
            vec![row("Mixes", None), own],
            [Some(added), None, None, None],
            None,
        );
        assert_eq!(headings(&page), ["Recently played", "Mixes"]);
        assert_eq!(page[0].cards[0].title, "Recently played");
    }

    #[test]
    fn a_row_of_the_service_s_drawn_under_its_own_heading_stays_until_the_page_is_left() {
        let feed = || vec![row("Continue listening", None), row("Mixes", None)];
        let played = || Some(row("Recently played", None));
        let seen = |heading: &str| {
            let rows = vec![row(heading, None), row("Mixes", None)];
            super::super::home_rows(rows)
        };
        let drawn = seen("Continue listening");
        let held = super::compose(feed(), [played(), None, None, None], Some(&drawn));
        assert_eq!(headings(&held), ["Continue listening", "Mixes"]);
        let left = super::compose(feed(), [played(), None, None, None], None);
        assert_eq!(headings(&left), ["Recently played", "Mixes"]);
        // The app's own, drawn there, is not given up for the service's.
        let drawn = seen("Recently played");
        let kept = super::compose(feed(), [played(), None, None, None], Some(&drawn));
        assert_eq!(headings(&kept), ["Recently played", "Mixes"]);
    }

    #[test]
    fn the_app_s_row_is_lacking_unless_the_service_s_of_its_kind_opens_a_page() {
        let lacks = |rows: Vec<HomeRow>| super::lacks(&rows, &More::Releases);
        assert!(lacks(vec![row("Mixes", None)]));
        assert!(lacks(vec![row("New releases", None)]));
        assert!(lacks(vec![row("Staff picks", Some(More::Picks))]));
        assert!(!lacks(vec![row("Out now", Some(More::Releases))]));
        let shelf = || Some(More::Shelf("new".into()));
        assert!(!lacks(vec![row("New Releases For You", shelf())]));
        assert!(lacks(vec![row("Mixes", shelf())]));
    }

    #[test]
    fn what_was_played_is_each_album_once_and_the_song_where_it_names_none() {
        use crate::domain::{Target, Track, TrackId};
        let song = |id: &str, album: Option<(&str, &str)>| Track {
            id: TrackId(id.into()),
            album: album.map(|(_, name)| name.into()).unwrap_or_default(),
            album_id: album.map(|(id, _)| id.into()),
            released: Some(music::ReleaseDate::Year(1999)),
            ..Track::sample(
                &format!("song {id}"),
                "Band",
                std::time::Duration::from_secs(60),
            )
        };
        let plays = [
            song("1", Some(("a", "First"))),
            song("2", Some(("a", "First"))),
            song("3", None),
            song("4", Some(("b", " "))),
            song("3", None),
            song("5", Some(("c", "Third"))),
            // A song that goes by the id of an album, and a compilation.
            song("a", None),
            Track {
                album_artist: "Various".into(),
                artists: vec![crate::domain::Credit {
                    id: "band".into(),
                    name: "Band".into(),
                }],
                ..song("6", Some(("d", "Hits")))
            },
        ];
        let cards = super::played(plays.iter());
        let shown: Vec<_> = (cards.iter())
            .map(|card| {
                (
                    card.title.as_str(),
                    card.detail.as_str(),
                    card.target.clone(),
                )
            })
            .collect();
        let album = |id: &str| Some(Target::Album(id.into()));
        let track = |at: usize| Some(Target::Track(Box::new(plays[at].clone())));
        assert_eq!(
            shown,
            [
                ("First", "1999", album("a")),
                ("song 3", "", track(2)),
                ("song 4", "", track(3)),
                ("Third", "1999", album("c")),
                ("song a", "", track(6)),
                ("Hits", "1999", album("d")),
            ]
        );
        assert_eq!(cards[0].subtitle, "Band");
        assert_eq!(
            (cards[5].subtitle.as_str(), cards[5].artists.len()),
            ("Various", 0)
        );
    }

    #[test]
    fn rows_read_again_keep_the_selection_on_the_row_it_was_on() {
        let rows =
            |names: &[&str]| super::super::home_rows(names.iter().map(|n| row(n, None)).collect());
        let mut state = super::HomeState::default();
        state.replace_rows(rows(&["A", "B", "C"]));
        (state.row, state.scroll) = (2, 1);
        // A row arriving above it moves it down, and the rows scrolled past
        // with it, so the pane shows what it showed.
        state.replace_rows(rows(&["A", "New", "B", "C"]));
        assert_eq!((state.row, state.scroll), (3, 2));
        // Gone, its place is kept, within the rows left.
        state.replace_rows(rows(&["A", "B"]));
        assert_eq!((state.row, state.scroll), (1, 1));
        // Of two rows of one heading, the one it was on.
        state.replace_rows(rows(&["A", "B", "A"]));
        (state.row, state.scroll) = (2, 0);
        state.replace_rows(rows(&["New", "A", "B", "A"]));
        assert_eq!(state.row, 3);
    }

    #[test]
    fn a_row_read_again_finds_a_song_by_its_id_and_the_second_of_two_and_stays_at_its_start() {
        let row = |songs: &[(&str, u64)]| {
            let card = |&(id, plays): &(&str, u64)| {
                let track = crate::domain::Track {
                    id: id.into(),
                    plays: Some(plays),
                    ..crate::domain::Track::sample(id, "", std::time::Duration::ZERO)
                };
                Card {
                    target: Some(carousel::Target::Track(Box::new(track))),
                    ..Card::new(id, "")
                }
            };
            let cards = songs.iter().map(card).collect();
            let row = row("Listen again", None);
            super::super::home_rows(vec![HomeRow { cards, ..row }])
        };
        let selected = |was: &[(&str, u64)], at, now: &[(&str, u64)]| {
            let mut state = HomeState::default();
            state.replace_rows(row(was));
            state.rows[0].state.selected = at;
            state.replace_rows(row(now));
            state.rows[0].state.selected
        };
        // Played since, a song comes first with one more play to its count.
        let first = [("c", 2), ("a", 1), ("b", 1)];
        let played = selected(&[("a", 1), ("b", 1), ("c", 1)], 2, &first);
        // Left on that one, the row goes on to show the next one played.
        let start = selected(&first, 0, &[("b", 2), ("c", 2), ("a", 1)]);
        // In a row that is as it was, the second of two is that one still.
        let twice = [("c", 2), ("a", 1), ("c", 2)];
        let second = selected(&twice, 2, &twice);
        assert_eq!([played, start, second], [0, 0, 2]);
    }

    /// No favourites, nothing playing — what most of these tests want.
    #[test]
    fn the_last_row_is_cut_at_the_pane_rather_than_dropped() {
        // The page used to drop a row that did not fit whole, which left a
        // band of empty pane below the last one drawn. The cut is what says
        // the page carries on — and now that a cover can be cut rather than
        // shrunk, the row at the bottom shows as much of itself as fits.
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        use std::cell::RefCell;

        let cards: Vec<Card> = (0..6)
            .map(|i| {
                let mut c = Card::new(format!("T{i}"), "artist");
                c.cover_url = Some("http://x".into());
                c
            })
            .collect();
        let mut state = HomeState::default();
        state.rows = (0..8)
            .map(|i| Row {
                more: None,
                heading: format!("Row {i}"),
                kind: crate::browse::RowKind::Carousel,
                cards: cards.clone(),
                state: CarouselState::default(),
                stations: false,
            })
            .collect();

        // A height whose last row lands part-way through its covers.
        let heights = RefCell::new(Vec::<u16>::new());
        let mut term = Terminal::new(TestBackend::new(100, 60)).unwrap();
        term.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 100, 48),
                &Palette::detect(),
                &state,
                true,
                &carousel::nobody,
                |_f, area, _url, _shape| {
                    heights.borrow_mut().push(area.height);
                    true
                },
            );
        })
        .unwrap();

        let hs = heights.borrow();
        assert!(
            hs.iter().any(|&h| h > 0 && h < carousel::COVER_HEIGHT),
            "no row was cut at the pane's edge; heights were {hs:?}"
        );
        assert!(
            hs.iter().all(|&h| h >= 2),
            "a row was drawn too short to read as artwork: {hs:?}"
        );
    }
    use super::*;

    fn home_with_rows(n: usize) -> HomeState {
        HomeState {
            rows: (0..n)
                .map(|i| Row {
                    more: None,
                    kind: crate::browse::RowKind::Carousel,
                    heading: format!("Row {i}"),
                    cards: vec![carousel::Card::new("Card", "Artist")],
                    state: carousel::CarouselState::default(),
                    stations: false,
                })
                .collect(),
            ..Default::default()
        }
    }

    /// An account's page of `rows` shelves: a name, a line of facts and
    /// one of what they wrote.
    fn account_s_page(rows: usize) -> HomeState {
        let who = crate::library::AccountPage {
            name: "Ana Lima".into(),
            handle: Some("ana.l".into()),
            about: Some("Sets from the cellar.".into()),
            ..Default::default()
        };
        HomeState {
            account: Some(who),
            ..home_with_rows(rows)
        }
    }

    /// The line `said` is drawn on, in a pane 80 columns by `height`.
    fn line_of(page: &HomeState, height: u16, said: &str) -> Option<u16> {
        let buf = crate::shell::geometry::draw(80, height, |f, area, p| {
            render(f, area, p, page, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        crate::shell::geometry::find(&buf, said).map(|found| found.row)
    }

    #[test]
    fn the_rows_under_an_account_s_head_are_counted_from_where_they_are_drawn() {
        // Counted under a heading of two lines, the cursor would go to rows
        // the head pushes out of the pane.
        let page = account_s_page(3);
        let full = row_height(crate::browse::RowKind::Carousel);
        let portrait = carousel::COVER_HEIGHT + 1;
        // Room for the picture: two rows whole under it, and not in a line
        // less.
        let tall = portrait + full + 1 + full;
        assert_eq!(rows_to_land_in(tall, 80, &page), 2);
        assert_eq!(rows_to_land_in(tall - 1, 80, &page), 1);
        assert_eq!(line_of(&page, tall, "Row 0"), Some(portrait));
        // The tallest pane without it: the head is its three lines and a
        // blank, over one row whole and the top of the next.
        let short = portrait + full - 1;
        assert_eq!(line_of(&page, short, "Row 0"), Some(4));
        assert_eq!(visible_rows_of(short, 80, &page), 2);
        assert_eq!(rows_to_land_in(short, 80, &page), 1);
        assert_eq!(line_of(&page, short + 1, "Row 0"), Some(portrait));
        // The picture is asked for round, at the pane's corner, and only
        // where it is drawn. Too narrow a pane for a letter beside it, the
        // scrollbar's column apart, has none whatever its height.
        let picture = "https://pictures.test/ana.jpg";
        let cols = carousel::square_width(carousel::COVER_HEIGHT);
        let asked = |width: u16, height: u16| {
            let mut page = account_s_page(3);
            page.account.as_mut().expect("an account").picture = Some(picture.into());
            let mut asked = Vec::new();
            let buf = crate::shell::geometry::draw(width, height, |f, area, p| {
                render(
                    f,
                    area,
                    p,
                    &page,
                    true,
                    &carousel::nobody,
                    |_, at, url, shape| {
                        asked.push((at, url.to_owned(), shape));
                        true
                    },
                )
            });
            let name = crate::shell::geometry::find(&buf, "Ana Lima");
            (asked, name.map(|name| (name.row, name.start)))
        };
        let at = Rect::new(0, 0, cols, carousel::COVER_HEIGHT);
        let round = super::super::artwork::Shape::Round;
        let beside = Some((0, cols + 2));
        assert_eq!(
            asked(80, tall),
            (vec![(at, picture.to_owned(), round)], beside)
        );
        assert_eq!(asked(80, short), (Vec::new(), Some((0, 0))));
        assert_eq!(asked(cols + 2 + 1, tall), (Vec::new(), Some((0, 0))));
        // A block of links under the head is counted from there too.
        let mut links = account_s_page(1);
        links.rows[0].kind = crate::browse::RowKind::Links;
        for height in [short, tall] {
            let drawn = line_of(&links, height, "Card");
            assert_eq!(above_links(height, 80, &links), drawn, "{height}");
        }
    }

    #[test]
    fn in_a_short_pane_what_an_account_wrote_gives_way_to_a_whole_row_of_cards() {
        // The head does not scroll: three lines of it over a row of cards
        // cut at the names under its covers would leave them unread.
        let full = row_height(crate::browse::RowKind::Carousel);
        let mut page = account_s_page(2);
        let words: Vec<String> = (0..80).map(|i| format!("word{i}")).collect();
        page.account.as_mut().expect("an account").about = Some(words.join(" "));
        // The name, the facts and a blank are three rows before a word of
        // it: each line of pane less takes one of its lines.
        for (lines, row) in [(3, 6), (2, 5), (1, 4), (0, 3)] {
            let height = 3 + lines + full;
            assert_eq!(line_of(&page, height, "Row 0"), Some(row), "{lines}");
            assert_eq!(rows_to_land_in(height, 80, &page), 1, "{lines}");
            let written = line_of(&page, height, "word0").is_some();
            assert_eq!(written, lines > 0, "{lines}");
        }
        // Shorter still, the name and the facts stay.
        assert_eq!(line_of(&page, full, "Row 0"), Some(3));
        // Without a line of facts there is one more for it.
        page.account.as_mut().expect("an account").handle = None;
        assert_eq!(line_of(&page, 2 + 3 + full, "Row 0"), Some(5));
        assert_eq!(line_of(&page, 2 + 2 + full, "Row 0"), Some(4));
    }

    #[test]
    fn an_account_s_page_with_no_shelf_keeps_its_picture_over_the_two_lines_it_says() {
        // Nothing else wants the room a row of cards would.
        let page = account_s_page(0);
        let portrait = carousel::COVER_HEIGHT;
        let name_at = |height: u16| {
            let buf = crate::shell::geometry::draw(80, height, |f, area, p| {
                render(f, area, p, &page, true, &carousel::nobody, |_, _, _, _| {
                    false
                })
            });
            crate::shell::geometry::find(&buf, "Ana Lima").map(|name| name.start)
        };
        let tall = portrait + 1 + 2;
        assert_eq!(name_at(tall), Some(carousel::square_width(portrait) + 2));
        assert_eq!(
            line_of(&page, tall, "Nothing public yet"),
            Some(portrait + 1)
        );
        assert_eq!(
            line_of(&page, tall, "This account shares"),
            Some(portrait + 2)
        );
        // A line shorter, the picture goes and the words keep their place
        // under the name, the facts and what the account wrote.
        assert_eq!(name_at(tall - 1), Some(0));
        assert_eq!(line_of(&page, tall - 1, "Nothing public yet"), Some(4));
        assert_eq!(line_of(&page, tall - 1, "This account shares"), Some(5));
    }

    #[test]
    fn an_account_s_head_says_what_its_service_says_of_it_and_three_lines_of_what_it_wrote() {
        let short = carousel::COVER_HEIGHT + row_height(crate::browse::RowKind::Carousel);
        let said = |page: &HomeState| {
            let buf = crate::shell::geometry::draw(80, short, |f, area, p| {
                render(f, area, p, page, true, &carousel::nobody, |_, _, _, _| {
                    false
                })
            });
            crate::shell::geometry::text(&buf)
        };
        // Nothing but a name: the rows start under it and a blank.
        let mut page = account_s_page(1);
        let who = page.account.as_mut().expect("an account");
        (who.handle, who.about) = (None, None);
        assert_eq!(line_of(&page, short, "Row 0"), Some(2));
        // One follower is not "1 followers", and none is said as none.
        let who = page.account.as_mut().expect("an account");
        (who.followers, who.following) = (Some(1), Some(0));
        assert!(said(&page).contains("1 follower · 0 following  "));
        let who = page.account.as_mut().expect("an account");
        (who.followers, who.handle) = (Some(3_701), Some("ana.l".into()));
        assert!(said(&page).contains("3.7K followers · 0 following · @ana.l"));
        assert_eq!(line_of(&page, short, "Row 0"), Some(3));
        // What they wrote, folded to three lines however long it is.
        let words: Vec<String> = (0..80).map(|i| format!("word{i}")).collect();
        let who = page.account.as_mut().expect("an account");
        who.about = Some(words.join(" "));
        let text = said(&page);
        // Its third line starts at the twenty-fourth word, its fourth is
        // not drawn.
        assert!(text.contains("word0 word1") && text.contains("word30"));
        assert!(!text.contains("word40"), "{text}");
        assert_eq!(line_of(&page, short, "Row 0"), Some(6), "{text}");
        // A page of rows that is no account's keeps its heading of two.
        let mut genre = home_with_rows(1);
        genre.heading = Some("Pop".into());
        assert_eq!(line_of(&genre, short, "Pop"), Some(0));
        assert_eq!(line_of(&genre, short, "Row 0"), Some(2));
    }

    #[test]
    fn page_links_are_pills_wrapped_rather_than_empty_covers() {
        // Explore's genres carry no artwork: their `imageId` is a name like
        // "hiphop", not a uuid, and nothing is served for it. Drawn as
        // covers they were a row of empty grey squares eight rows tall.
        // Pills, then -- and every service's Explore is one row of them, so
        // they wrap rather than hiding the rest behind a "see all".
        let mut home = home_with_rows(1);
        home.rows[0].kind = crate::browse::RowKind::Links;
        home.rows[0].heading = "Genres".into();
        home.rows[0].cards = ["Hip-Hop", "Pop", "Jazz", "Classical", "Electronic", "Metal"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();

        let buf = crate::shell::geometry::draw(40, 12, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);

        for title in ["Hip-Hop", "Pop", "Jazz", "Classical", "Electronic", "Metal"] {
            assert!(text.contains(title), "{title} is drawn, not cut:\n{text}");
        }
        let with_titles = text
            .lines()
            .filter(|l| l.contains("Hip-Hop") || l.contains("Metal"))
            .count();
        assert_eq!(
            with_titles, 2,
            "forty columns: the six wrap onto more than one line:\n{text}"
        );
        assert!(
            !text.contains("See all"),
            "nothing is cut, so nothing offers more:\n{text}"
        );

        // And the row is as tall as its lines, no more: three short titles
        // fit one line on a wide pane, and take two on a narrow one.
        let mut row = home_with_rows(1).rows.remove(0);
        row.kind = crate::browse::RowKind::Links;
        row.cards = ["Hip-Hop", "Pop", "Jazz"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();
        assert_eq!(
            row_height_of(&row, 100),
            carousel::PILL_HEIGHT + 2,
            "a row of links that fits is its heading and one line"
        );
        assert_eq!(
            row_height_of(&row, 20),
            2 * carousel::PILL_HEIGHT + 1 + 2,
            "two lines and the gap"
        );
        assert!(
            row_height_of(&row, 100) < row_height(crate::browse::RowKind::Carousel),
            "and shorter than a row of covers"
        );
    }

    #[test]
    fn down_and_up_walk_the_lines_of_a_wrapped_block_of_links() {
        // In a block of links, j goes to the pill under the one selected,
        // not straight to the next row; k the same upwards; and at the
        // block's edge the row is left as any other.
        let mut home = home_with_rows(2);
        home.rows[0].kind = crate::browse::RowKind::Links;
        home.rows[0].cards = ["Hip-Hop", "Pop", "Jazz", "Classical", "Electronic", "Metal"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();
        let width = 30;
        let laid =
            carousel::pill_layout(home.rows[0].cards.iter().map(|c| c.title.as_str()), width);
        assert!(
            laid.last().is_some_and(|&(line, _, _)| line >= 1),
            "they wrap at thirty: {laid:?}"
        );

        home.down(5, width);
        assert_eq!(home.row, 0, "still in the block");
        let (line, _, _) = laid[home.rows[0].state.selected];
        assert_eq!(line, 1, "on the line below");

        home.up(5, width);
        assert_eq!(
            (home.row, home.rows[0].state.selected),
            (0, 0),
            "back to the first pill"
        );

        home.up(5, width);
        assert_eq!(home.row, 0, "the top of the page is the top");
        let last_line = laid.last().map(|&(l, _, _)| l).unwrap_or(0);
        for _ in 0..=last_line {
            home.down(5, width);
        }
        assert_eq!(home.row, 1, "past the last line, the next row");
    }

    #[test]
    fn a_block_of_links_taller_than_the_pane_scrolls_to_the_one_selected() {
        let palette = crate::shell::theme::Palette::detect();
        let block = |selected| {
            let mut home = home_with_rows(1);
            home.rows[0].kind = crate::browse::RowKind::Links;
            home.rows[0].cards = (0..40)
                .map(|n| carousel::Card::new(format!("Genre {n:02}"), ""))
                .collect();
            home.rows[0].state.selected = selected;
            crate::shell::geometry::draw(52, 18, move |f, area, p| {
                render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                    false
                })
            })
        };
        // The bar runs beside the links, under their heading.
        for (selected, bar) in [(0, 2), (39, 17)] {
            let buf = block(selected);
            let text = crate::shell::geometry::text(&buf);
            let title = format!("Genre {selected:02}");
            let link = crate::shell::geometry::find(&buf, &title)
                .unwrap_or_else(|| panic!("{title} is drawn:\n{text}"));
            assert_eq!(buf[(link.start, link.row)].bg, palette.selection, "{title}");
            assert_eq!(buf[(51, bar)].symbol(), "\u{2588}", "{title}:\n{text}");
        }
    }

    #[test]
    fn pills_wrap_by_the_width_of_their_titles() {
        // Pills are as wide as their titles, so where a line breaks depends
        // on the titles rather than on a fixed card width.
        let short: Vec<carousel::Card> = ["A", "B", "C", "D"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();
        let long: Vec<carousel::Card> = ["Reggae / Dancehall", "Dance & Electronic"]
            .iter()
            .map(|t| carousel::Card::new(*t, ""))
            .collect();

        assert_eq!(
            carousel::pill_block_height(&short, 40),
            1,
            "four short ones share a line"
        );
        assert_eq!(
            carousel::pill_block_height(&long, 40),
            3,
            "two long ones take two, and the gap"
        );
        assert_eq!(
            carousel::pill_block_height(&short, 1),
            7,
            "a pane too narrow for any puts one on each line, clipped, rather than dropping them"
        );
        assert_eq!(
            carousel::pill_block_height(&[], 40),
            1,
            "nothing still takes a line"
        );
    }

    #[test]
    fn a_row_offers_to_show_the_rest_only_when_there_is_a_rest() {
        // A row whose cards all fit points at a key that would show the
        // same cards again, so the hint appears only when something is off
        // the edge.
        let mut home = home_with_rows(2);
        // More than a carousel's width.
        home.rows[0].cards = (0..20)
            .map(|i| carousel::Card::new(format!("Track {i}"), "Artist"))
            .collect();
        home.rows[1].cards = (0..20)
            .map(|i| carousel::Card::new(format!("Card {i}"), "Artist"))
            .collect();
        let buf = crate::shell::geometry::draw(80, 40, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);
        assert_eq!(
            text.matches("See all").count(),
            2,
            "both rows overflow:\n{text}"
        );

        // And with rows that fit, neither offers it.
        let mut home = home_with_rows(2);
        home.rows[0].cards = vec![carousel::Card::new("Track", "Artist")];
        home.rows[1].cards = vec![carousel::Card::new("Card", "Artist")];
        let buf = crate::shell::geometry::draw(80, 40, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);
        assert_eq!(
            text.matches("See all").count(),
            0,
            "nothing is behind the edge, so nothing offers to show it:\n{text}"
        );
    }

    #[test]
    fn a_page_scrolled_down_stays_where_it_is_when_drawn_again() {
        let mut home = home_with_rows(10);
        (home.row, home.scroll) = (5, 5);
        home.settle(40, 80);
        assert_eq!(home.scroll, 5);
    }

    #[test]
    fn a_row_the_service_has_more_of_offers_see_all_even_when_its_cards_fit() {
        let mut home = home_with_rows(3);
        home.rows[0].more = Some(More::Shelf("s1".into()));
        home.rows[1].cards = vec![carousel::Card::new("Card", "Artist"); 9];
        let buf = crate::shell::geometry::draw(80, 45, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);
        let offering: Vec<&str> = text.lines().filter(|l| l.contains("See all")).collect();
        let [linked, cut] = offering[..] else {
            panic!("the first two:\n{text}");
        };
        // The arrows are for a row that scrolls.
        assert!(
            linked.contains("Row 0") && !linked.contains("‹ ›"),
            "{linked}"
        );
        assert!(cut.contains("Row 1") && cut.contains("‹ ›"), "{cut}");
    }

    #[test]
    fn one_blank_line_between_every_pair_of_rows() {
        // Whatever the kinds, one clear line parts two rows: a row that
        // counted a gap under its last line left two.
        for kinds in [
            [
                crate::browse::RowKind::Carousel,
                crate::browse::RowKind::Carousel,
            ],
            [
                crate::browse::RowKind::Carousel,
                crate::browse::RowKind::Links,
            ],
            [
                crate::browse::RowKind::Links,
                crate::browse::RowKind::Carousel,
            ],
            [crate::browse::RowKind::Links, crate::browse::RowKind::Links],
        ] {
            let mut state = HomeState::default();
            for (i, kind) in kinds.iter().enumerate() {
                state.rows.push(Row {
                    more: None,
                    heading: format!("Row {i}"),
                    kind: *kind,
                    cards: (0..9)
                        .map(|c| {
                            let mut card = Card::new(format!("R{i}C{c}"), "artist");
                            // A cover, so the artwork rows are painted and
                            // "blank" means blank rather than "no picture";
                            // a year, so the card's third line is written.
                            card.cover_url = Some("http://x".into());
                            card.detail = "2001".into();
                            card
                        })
                        .collect(),
                    state: CarouselState::default(),
                    stations: false,
                });
            }
            let buf = crate::shell::geometry::draw(120, 60, move |f, area, p| {
                // `false`, so the placeholder is painted: an image
                // protocol writes nothing a test buffer can see, and every
                // artwork row would read as blank.
                render(
                    f,
                    area,
                    p,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            });
            let a = crate::shell::geometry::find(&buf, "Row 0")
                .expect("first")
                .row;
            let b = crate::shell::geometry::find(&buf, "Row 1")
                .expect("second")
                .row;

            // Counting up from the second heading: exactly one clear line
            // before the first row's content starts again.
            let clear = |y: u16| {
                (0..120u16).all(|x| {
                    let c = &buf[(x, y)];
                    c.symbol().trim().is_empty() && c.bg == ratatui::style::Color::Reset
                })
            };
            assert!(
                clear(b - 1),
                "{kinds:?}: a clear line above the next heading"
            );
            assert!(
                !clear(b - 2),
                "{kinds:?}: and only one — row {} is blank too",
                b - 2
            );
            let _ = a;
        }
    }

    #[test]
    fn a_selected_cards_shade_never_reaches_the_next_rows_heading() {
        // The rows sit one line closer together than they did. What that
        // must not cost is the clear line under a selected card: its shade
        // touching the heading below would read as one band across two
        // rows.
        let palette = crate::shell::theme::Palette::detect();
        let mut home = home_with_rows(3);
        home.row = 0;
        let buf = crate::shell::geometry::draw(60, 60, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });

        // The heading of the row under the selected one.
        let next = crate::shell::geometry::find(&buf, "Row 1").expect("the next heading");
        let shaded_on_that_row = (0..60u16)
            .filter(|x| buf[(*x, next.row)].bg == palette.selection)
            .count();
        assert_eq!(
            shaded_on_that_row, 0,
            "the shade stops short of the next row's heading"
        );
        // And the line above it is clear too, or the band would touch.
        let above = next.row.saturating_sub(1);
        let shaded_above = (0..60u16)
            .filter(|x| buf[(*x, above)].bg == palette.selection)
            .count();
        assert_eq!(shaded_above, 0, "with a clear line between them");
    }

    #[test]
    fn a_selected_cards_shade_is_even_on_all_four_sides() {
        // A row of margin above and below, a column either side. It reached
        // up but not down, so the band sat heavier at the bottom.
        let palette = crate::shell::theme::Palette::detect();
        let mut home = home_with_rows(2);
        home.row = 1;
        home.rows[1].cards = vec![carousel::Card {
            detail: "2001".into(),
            ..carousel::Card::new("Card A", "Artist")
        }];
        let buf = crate::shell::geometry::draw(60, 40, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });

        // Only the selected row's band: a cover placeholder is the same
        // colour, so the rows either side would be counted too. The window
        // is the card itself and a row of margin, no wider — with the rows
        // now one line closer together, a wider one reaches the next row.
        let title = crate::shell::geometry::find(&buf, "Card A").expect("the card");
        let shaded: Vec<(u16, u16)> = (title.row.saturating_sub(carousel::CARD_HEIGHT)
            ..(title.row + 3))
            .flat_map(|y| (0..60).map(move |x| (x, y)))
            .filter(|(x, y)| buf[(*x, *y)].bg == palette.selection)
            .collect();
        assert!(!shaded.is_empty(), "the card is shaded");

        let top = shaded.iter().map(|(_, y)| *y).min().unwrap();
        let bottom = shaded.iter().map(|(_, y)| *y).max().unwrap();
        let left = shaded.iter().map(|(x, _)| *x).min().unwrap();
        let right = shaded.iter().map(|(x, _)| *x).max().unwrap();

        // The card itself: its cover is CARD_HEIGHT tall and card_width()
        // wide, and the band is a row and a column past it either way.
        // No margin above or below: a terminal cell is about 19x30 pixels,
        // so a row of margin is far thicker than the column beside it, and
        // the grid has no half rows to split the difference with.
        assert_eq!(
            bottom - top + 1,
            carousel::CARD_HEIGHT,
            "the band is the card's own height"
        );
        assert_eq!(
            right - left + 1,
            carousel::card_width() + 2,
            "and a column either side, which is the closer match to none \
             above than a whole row would be"
        );
    }

    #[test]
    fn a_selected_cards_shade_clears_its_rows_heading() {
        // The shade reaches a row above the cover so the card is marked all
        // round; the row leaves a blank line under its heading for exactly
        // that, and without it the shade landed on the heading.
        let palette = crate::shell::theme::Palette::detect();
        let mut home = home_with_rows(2);
        home.row = 1;
        home.rows[1].cards = vec![carousel::Card {
            detail: "2001".into(),
            ..carousel::Card::new("Card A", "Artist")
        }];
        let buf = crate::shell::geometry::draw(40, 32, move |f, area, p| {
            render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                false
            })
        });

        let heading = crate::shell::geometry::find(&buf, "Row 1").expect("the heading");
        let title = crate::shell::geometry::find(&buf, "Card A").expect("the card");
        assert_ne!(
            buf[(heading.start, heading.row)].bg,
            palette.selection,
            "the heading is left alone\n{}",
            crate::shell::geometry::text(&buf)
        );
        assert_ne!(
            buf[(title.start, heading.row + 1)].bg,
            palette.selection,
            "the blank line under the heading stays clear too"
        );
        // The card's own title row, which is the shade's colour rather than
        // the artwork's: the cover's rows carry a placeholder, or real
        // pixels, over the shade. That showed once the greys stopped
        // rounding together -- in 256 colours they are one index apart.
        assert_eq!(
            buf[(title.start, title.row)].bg,
            palette.selection,
            "and the card itself is shaded\n{}",
            crate::shell::geometry::text(&buf)
        );
    }

    #[test]
    fn the_last_row_drawn_shows_its_heading() {
        // From the report: on a 61-line terminal the home page's last row
        // showed nothing at all, not even its heading, because the floor
        // for a part-drawn row was too high. Whichever row the height puts
        // at the bottom, it names itself.
        // Rebuilt per height, since a Row is not Clone.
        fn the_page() -> HomeState {
            let mut state = HomeState::default();
            for (heading, kind) in [
                ("The Hits", crate::browse::RowKind::Carousel),
                ("New Tracks", crate::browse::RowKind::Links),
                ("New Albums", crate::browse::RowKind::Carousel),
                ("Spotlighted Uploads", crate::browse::RowKind::Links),
                ("From our editors", crate::browse::RowKind::Carousel),
            ] {
                state.rows.push(Row {
                    more: None,
                    heading: heading.into(),
                    kind,
                    cards: (0..9)
                        .map(|i| Card::new(format!("{heading} {i}"), "artist"))
                        .collect(),
                    state: CarouselState::default(),
                    stations: false,
                });
            }
            state
        }

        // Every height that draws more than one row: the last of them must
        // carry its heading, whichever it turns out to be.
        for height in 30..60u16 {
            let state = the_page();
            let n = visible_rows_of(height, 199, &state);
            if n < 2 {
                continue;
            }
            let last = state.rows[n - 1].heading.clone();
            let buf = crate::shell::geometry::draw(199, height, move |f, area, p| {
                render(
                    f,
                    area,
                    p,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            });
            let text = crate::shell::geometry::text(&buf);
            assert!(
                text.contains(&last),
                "at height {height}: the last of {n} rows, {last:?}, drew no heading:\n{text}"
            );
        }
    }

    #[test]
    fn a_row_with_only_its_heading_left_still_shows_it() {
        // The pane's edge cuts the page the way a browser's does: whatever
        // is left is drawn, down to a heading alone. A floor here ended the
        // page in a band of empty pane that no other view had.
        let home = home_with_rows(6);
        let full = row_height(crate::browse::RowKind::Carousel);

        // Room for one whole row and one line of the next: its heading.
        let height = header_height_of(&home, 60, 0) + full + 1 + 1;
        let buf = crate::shell::geometry::draw(60, height, move |f, area, p| {
            render(f, area, p, &home, false, &carousel::nobody, |_, _, _, _| {
                false
            })
        });
        let text = crate::shell::geometry::text(&buf);

        assert!(
            text.contains("Row 0"),
            "the row that fits is drawn:\n{text}"
        );
        assert!(
            text.contains("Row 1"),
            "and the next shows its heading at the fold:\n{text}"
        );
    }

    #[test]
    fn the_count_matches_what_is_drawn_for_rows_of_different_heights() {
        // A block of links is not as tall as a carousel, so dividing the
        // pane by one row height put the selection on rows never drawn.
        let mut home = home_with_rows(4);
        home.rows[1].kind = crate::browse::RowKind::Links;

        for height in 12..50u16 {
            let n = visible_rows_of(height, 80, &home);
            let mut state = home_with_rows(4);
            state.rows[1].kind = crate::browse::RowKind::Links;
            let buf = crate::shell::geometry::draw(80, height, move |f, area, p| {
                render(
                    f,
                    area,
                    p,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            });
            let text = crate::shell::geometry::text(&buf);
            let drawn = (0..4)
                .filter(|i| text.contains(&format!("Row {i}")))
                .count();
            assert_eq!(
                drawn, n,
                "at height {height}: drew {drawn}, the count said {n}\n{text}"
            );
        }
    }

    #[test]
    fn links_are_counted_from_where_they_are_drawn() {
        let mut home = home_with_rows(1);
        assert_eq!(above_links(24, 80, &home), None, "a row of covers");
        home.rows[0].kind = crate::browse::RowKind::Links;
        for heading in [None, Some("Moods".to_string())] {
            home.heading = heading;
            let buf = crate::shell::geometry::draw(80, 24, |f, area, p| {
                render(f, area, p, &home, true, &carousel::nobody, |_, _, _, _| {
                    false
                })
            });
            let link = crate::shell::geometry::find(&buf, "Card").expect("drawn");
            assert_eq!(
                above_links(24, 80, &home),
                Some(link.row),
                "{:?}",
                home.heading
            );
        }
        home.rows.extend(home_with_rows(1).rows);
        home.row = 1;
        assert_eq!(
            above_links(24, 80, &home),
            None,
            "on the row of covers under them"
        );
    }

    #[test]
    fn a_carousel_row_moves_a_whole_row_at_a_time() {
        let mut home = home_with_rows(3);
        home.down(10, 80);
        assert_eq!(home.row, 1, "one row, not one card");
    }

    #[test]
    fn the_last_row_can_be_reached_on_a_short_pane() {
        // `scroll` was read by the renderer and written by nothing, so rows
        // past the fold were never drawn and never reachable — the bottom
        // row of the page was invisible on any terminal too short for it.
        let mut home = home_with_rows(5);
        let visible = rows_to_land_in(30, 80, &home);
        assert!(
            visible < 5,
            "the pane is too short for every row: {visible}"
        );

        for _ in 0..4 {
            home.row_down(visible);
        }
        assert_eq!(home.row, 4, "the selection reached the last row");
        assert!(
            home.row < home.scroll + visible,
            "row {} is past the last drawn row (scroll {}, {visible} visible)",
            home.row,
            home.scroll,
        );
    }

    #[test]
    fn scrolling_back_up_brings_the_first_row_with_it() {
        let mut home = home_with_rows(6);
        let visible = rows_to_land_in(30, 80, &home);
        for _ in 0..5 {
            home.row_down(visible);
        }
        assert!(home.scroll > 0, "the page scrolled");

        for _ in 0..5 {
            home.row_up(visible);
        }
        assert_eq!(home.row, 0);
        assert_eq!(home.scroll, 0, "and the page came back to the top");
    }

    #[test]
    fn a_page_that_fits_never_scrolls() {
        let mut home = home_with_rows(2);
        let visible = rows_to_land_in(60, 80, &home);
        assert!(visible >= 2);
        for _ in 0..2 {
            home.row_down(visible);
        }
        assert_eq!(home.scroll, 0, "nothing to scroll past");
    }
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn sample() -> HomeState {
        HomeState {
            heading: None,
            account: None,
            rows: vec![
                Row {
                    more: None,
                    kind: crate::browse::RowKind::Carousel,
                    heading: "New albums for you".into(),
                    cards: (0..8)
                        .map(|i| Card::new(format!("Album {i}"), "Artist"))
                        .collect(),
                    state: CarouselState::default(),
                    stations: false,
                },
                Row {
                    more: None,
                    kind: crate::browse::RowKind::Carousel,
                    heading: "Mixes made for you".into(),
                    cards: (0..6)
                        .map(|i| Card::new(format!("My Mix {i}"), "Various"))
                        .collect(),
                    state: CarouselState::default(),
                    stations: false,
                },
            ],
            row: 0,
            scroll: 0,
        }
    }

    fn flatten(t: &Terminal<TestBackend>) -> String {
        let b = t.backend().buffer().clone();
        (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| b[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_page_shows_its_row_headings_and_their_cards() {
        let palette = Palette::detect();
        let state = sample();
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    &state,
                    true,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            })
            .unwrap();

        let text = flatten(&terminal);
        assert!(
            text.contains("New albums for you"),
            "first row heading missing:\n{text}"
        );
        assert!(text.contains("Album 0"), "carousel cards missing:\n{text}");
    }

    #[test]
    fn row_selection_clamps() {
        let mut s = sample();
        // A pane tall enough for both rows, so this tests the clamp and not
        // the scrolling.
        let visible = 4;
        for _ in 0..10 {
            s.row_down(visible);
        }
        assert_eq!(s.row, 1, "two rows, so index stops at 1");
        for _ in 0..10 {
            s.row_up(visible);
        }
        assert_eq!(s.row, 0);
    }

    #[test]
    fn a_short_pane_drops_what_does_not_fit_rather_than_panicking() {
        let palette = Palette::detect();
        let state = sample();
        let mut terminal = Terminal::new(TestBackend::new(60, 6)).unwrap();
        terminal
            .draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    &state,
                    true,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            })
            .unwrap();
    }

    #[test]
    fn a_one_cell_pane_does_not_panic() {
        let palette = Palette::detect();
        let state = sample();
        let mut terminal = Terminal::new(TestBackend::new(1, 1)).unwrap();
        terminal
            .draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    &state,
                    false,
                    &carousel::nobody,
                    |_, _, _, _| false,
                )
            })
            .unwrap();
    }
}
