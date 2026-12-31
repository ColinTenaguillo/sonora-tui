//! A song's own page, on `w`, as Sonora's song page lays it out: under
//! the song's name one column leads with the album it stands on, a
//! narrower one beside it names who made it, and the facts few look for
//! close the page as small print.
//!
//! The cursor walks the song, the songs of its album, its credits and
//! what else the page names, as [`Item`] lists them: enter plays a song,
//! opens the artist page of a credit and the account page of someone who
//! liked the song or is its fan. Past
//! the last of them, `j` reads on down the page, and between two further
//! apart than the pane is tall `j` and `k` read on a pane at a time.

use std::ops::Range;
use std::time::Duration;

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::carousel::{self, truncate, wide};
use super::icons;
use super::layout::wrapped;
use super::nowplaying::format_time;
use super::songwave;
use super::songwords::{self, Pressed, Run};
use super::theme::Palette;
use crate::catalogue::Waveform;
use crate::domain::{Track, TrackId};
use crate::library::{Audience, Fan, Liker, Person, SongPage, Yours};

/// What the cursor stops on, down the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// The song the page is about.
    Song,
    /// One of the people followed who liked it and has a page, by their
    /// place among them.
    Liker(usize),
    /// How loud it is along its length, and the moment picked there.
    Wave,
    /// What shows its file in the system's file manager, where it is one
    /// on disk.
    Folder,
    /// A song of its album, by its place there.
    OnAlbum(usize),
    /// What opens that album, where only some of its songs are listed.
    Album,
    /// A web address or a moment in its description, counted from the
    /// description's start.
    Said(usize),
    /// What shows all of a description folded to its first lines, or
    /// folds it again.
    ReadOn,
    /// The moment of the song one of its first comments was left at, by
    /// the comment's place among them.
    Moment(usize),
    /// What opens every comment on it.
    Comments,
    /// Someone credited, counted down the groups.
    Credit(usize),
    /// What lists every credit where they are folded, or folds them again.
    Fold,
    /// A playlist of the listener's that holds it, by its place among them.
    Playlist(usize),
    /// One of the songs like the page's, by its place among them.
    Like(usize),
    /// One of its fans who has a page, counted down the boards.
    Fan(usize),
}

/// Whether both are of one list: two songs of the album, two playlists.
fn alike(one: &Item, other: &Item) -> bool {
    std::mem::discriminant(one) == std::mem::discriminant(other)
}

/// How many lines of a description show until all of it is asked for,
/// as on Sonora's page.
const SAID: usize = 6;

/// A song's description as its column shows it: the lines of it that
/// show, what enter acts on in them, and whether it runs long enough to
/// fold.
struct Described {
    lines: Vec<Vec<Run>>,
    pressed: Vec<Pressed>,
    folds: bool,
}

/// How many lines of a comment show on the page, as on Sonora's: the
/// pane shows all of it.
const COMMENT_LINES: usize = 3;

/// How many credits show until all of them are asked for.
const CREDITS_SHOWN: usize = 5;
/// How many past those the credits hold before they fold, so that "Show
/// all" never stands in for a row or two it could have shown in its place.
const CREDITS_SPARE: usize = 2;

/// The song's page as the pane holds it, and where the user is on it.
/// Goes onto the history whole, so coming back lands where it was left.
#[derive(Debug, Default)]
pub struct Open {
    /// The page, once its reply has landed.
    pub page: Option<SongPage>,
    /// What its station plays after it, once that is read: Sonora's "More
    /// like this".
    pub like: Vec<Track>,
    /// What listeners made of the song, once that is read.
    pub audience: Audience,
    /// The first comments on it, once they are read.
    pub comments: Vec<music::Comment>,
    /// How loud it is along its length, once that is read, where its
    /// service draws it.
    pub wave: Option<Waveform>,
    /// The listener's playlists that hold it, by id, once that is read.
    pub holding: Vec<String>,
    /// What the listener has to do with it, as the last frame drew it.
    yours: Yours,
    /// The moment picked along it: none until a key moves from the one
    /// playing.
    picked: Option<Duration>,
    /// Where the cursor is among `items`.
    cursor: usize,
    /// Whether every credit is listed, where they are many enough to fold.
    unfolded: bool,
    /// Whether all of a description that folds is shown.
    said_all: bool,
    /// How wide the page under its heading was last drawn: what its
    /// description's lines, and so what the cursor stops on in them, are
    /// laid out for. None before it is drawn.
    width: u16,
    /// Lines of the page under its heading scrolled off the top.
    scroll: usize,
    /// The lines of it the last frame showed: none before it is drawn.
    seen: Range<usize>,
    /// Whether the next frame scrolls to the cursor: after the cursor
    /// moved, and not after a key read on past it.
    follow: bool,
    /// The line the cursor's item was drawn on, under the heading, the last
    /// of the waveform's: none for the song, which brings the page back to
    /// its top.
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

    /// Everything the cursor stops on, in the order the page reads in one
    /// column.
    fn items(&self) -> Vec<Item> {
        let Some(page) = &self.page else {
            return Vec::new();
        };
        let on_album = page.place.iter().flat_map(|place| place.shown());
        let cut = page.place.as_ref().is_some_and(|place| place.cut());
        let (shown, folds) = self.credits_shown(page);
        let described = self.described(page, self.width);
        let said = described.as_ref().map_or(0, |said| said.pressed.len());
        let reads_on = described.is_some_and(|said| said.folds);
        let timed = |at: &usize| self.comments[*at].at.is_some();
        let moments = (0..self.comments.len()).filter(timed);
        // Someone with no page is no stop: there is nothing to open.
        let audience = &self.audience;
        let paged = |at: &usize| audience.likers[*at].account.is_some();
        let likers = (0..audience.likers.len().min(NAMED)).filter(paged);
        let fans = audience.fans().enumerate();
        let fans = fans.filter_map(|(at, fan)| fan.account.as_ref().map(|_| at));
        // Under the song's album where there is one, the songs like it
        // close the page; where not they lead it, over its credits.
        let (leading, closing) = match page.place {
            Some(_) => (0, self.like.len()),
            None => (self.like.len(), 0),
        };
        std::iter::once(Item::Song)
            .chain(likers.map(Item::Liker))
            .chain(self.wave(page).map(|_| Item::Wave))
            .chain(self.file().map(|_| Item::Folder))
            .chain(on_album.map(Item::OnAlbum))
            .chain(cut.then_some(Item::Album))
            .chain((0..said).map(Item::Said))
            .chain(reads_on.then_some(Item::ReadOn))
            .chain(moments.map(Item::Moment))
            .chain((!self.comments.is_empty()).then_some(Item::Comments))
            .chain((0..leading).map(Item::Like))
            .chain((0..shown).map(Item::Credit))
            .chain(folds.then_some(Item::Fold))
            .chain((0..self.yours.playlists.len()).map(Item::Playlist))
            .chain(fans.map(Item::Fan))
            .chain((0..closing).map(Item::Like))
            .collect()
    }

    /// The file the song is, where it is one on disk.
    pub fn file(&self) -> Option<std::path::PathBuf> {
        let id = &self.page.as_ref()?.track.id;
        let id = music::TrackId::from(id.as_str());
        id.local().map(Into::into)
    }

    /// The waveform where there is a length to lay it along.
    fn wave(&self, page: &SongPage) -> Option<&Waveform> {
        self.wave
            .as_ref()
            .filter(|_| !page.track.duration.is_zero())
    }

    /// The moment picked along the waveform, the cursor on it: the one
    /// `played` until a key moves from there, or the song's start.
    pub fn picked(&self, played: Option<Duration>) -> Option<Duration> {
        let at = self.picked.or(played).unwrap_or_default();
        (self.on() == Item::Wave).then_some(at)
    }

    /// `h` and `l` on the waveform: the moment picked a step on, or back.
    pub fn pick(&mut self, on: bool, played: Option<Duration>) {
        let length = self.page.as_ref().map(|page| page.track.duration);
        self.picked =
            (self.picked(played).zip(length)).map(|(at, length)| songwave::stepped(at, length, on));
    }

    /// The moment picked let go of, once it plays.
    pub fn let_go(&mut self) {
        self.picked = None;
    }

    /// How many of the credits are listed, and whether they fold.
    fn credits_shown(&self, page: &SongPage) -> (usize, bool) {
        let total: usize = page.credits.iter().map(|group| group.people.len()).sum();
        let folds = total > CREDITS_SHOWN + CREDITS_SPARE;
        match folds && !self.unfolded {
            true => (CREDITS_SHOWN, folds),
            false => (total, folds),
        }
    }

    /// How wide the column that leads and the narrower one are on a page
    /// `width` wide, and whether they stand side by side: where each has
    /// something to show and there is room.
    fn columns(&self, page: &SongPage, width: u16) -> (u16, u16, bool) {
        let leads =
            page.place.is_some() || !self.like.is_empty() || self.audience.description.is_some();
        let railed = !page.credits.is_empty() || !self.yours.is_none() || self.audience.has_fans();
        columns(width, leads && railed)
    }

    /// The song's description as a page `width` wide shows it, folded to
    /// its first lines until all of it is asked for. None where the song
    /// has none, or before the page was drawn.
    fn described(&self, page: &SongPage, width: u16) -> Option<Described> {
        let text = self.audience.description.as_deref().filter(|_| width > 0)?;
        let (main, _, _) = self.columns(page, width);
        // A song of unknown length runs for none, so no moment is in it.
        let length = Some(page.track.duration);
        let (mut lines, mut pressed) = songwords::laid(text, length, main);
        let folds = lines.len() > SAID;
        if folds && !self.said_all {
            lines.truncate(SAID);
            let shown = lines.iter().flatten().filter_map(|run| run.pressed).max();
            pressed.truncate(shown.map_or(0, |last| last + 1));
        }
        Some(Described {
            lines,
            pressed,
            folds,
        })
    }

    /// What enter would act on, the cursor on something the description
    /// names or on the moment a comment was left at.
    pub fn pressed(&self) -> Option<Pressed> {
        match self.on() {
            Item::Said(at) => {
                let described = self.described(self.page.as_ref()?, self.width)?;
                described.pressed.get(at).cloned()
            }
            Item::Moment(at) => self.comments.get(at)?.at.map(Pressed::Moment),
            _ => None,
        }
    }

    /// What the cursor is on.
    pub fn on(&self) -> Item {
        let items = self.items();
        items.get(self.cursor).copied().unwrap_or(Item::Song)
    }

    /// `j` and `k`: down what the cursor stops on, then on down the page;
    /// and back up, or down again, to the cursor first where it was read
    /// past.
    pub fn step(&mut self, down: bool) {
        let (from, last) = (self.cursor, self.items().len().saturating_sub(1));
        self.let_go();
        match down {
            _ if self.read_past(down) => {}
            true if from < last => self.cursor += 1,
            true => {
                self.scroll += 1;
                self.follow = false;
                return;
            }
            false => self.cursor = from.saturating_sub(1),
        }
        self.go(from, down);
    }

    /// Whether the cursor is out of sight on the way `down` the page, or up
    /// it: never before the page is drawn.
    fn read_past(&self, down: bool) -> bool {
        let (line, rows) = (self.drawn_at.unwrap_or_default(), self.seen.len());
        let past = match down {
            true => line >= self.scroll + rows,
            false => line < self.scroll,
        };
        rows > 0 && past
    }

    /// Scrolls the page to the cursor, which went `down` it, or up, from
    /// `from`. Where lines between would go by unseen, the page goes a pane
    /// that way instead, and the cursor back to `from`.
    fn go(&mut self, from: usize, down: bool) {
        let (seen, rows) = (self.seen.clone(), self.seen.len());
        if seen.is_empty() {
            self.follow = true;
            return;
        }
        let line = self.line();
        let to = self.reach(line, rows);
        let skips = match down {
            true => to > seen.end,
            false => to + rows < seen.start,
        };
        if !skips {
            (self.scroll, self.drawn_at, self.follow) = (to, line, true);
            return;
        }
        (self.cursor, self.follow) = (from, false);
        // A pane from what the last frame showed, however many steps come
        // before the next one: half a screen is several.
        let pane = (rows - 1).max(1);
        self.scroll = match down {
            true => self.scroll.max(seen.start + pane),
            false => self.scroll.min(seen.start - pane),
        };
    }

    /// The line the cursor's item is on, the page laid out as last drawn.
    fn line(&self) -> Option<usize> {
        // Neither the time nor the colours move a line.
        let clock = Clock {
            now: 0,
            played: None,
        };
        let page = self.page.as_ref()?;
        body_lines(self, page, self.width, clock, &Palette::default()).lit
    }

    /// Where the page scrolls to for `line`, the cursor's, to be among the
    /// `rows` in sight: no further than it takes, and back to its top for
    /// what stands above it. The waveform, several lines tall, brings it as
    /// near its top as shows them all.
    fn reach(&self, line: Option<usize>, rows: usize) -> usize {
        let Some(line) = line else { return 0 };
        let least = (line + 1).saturating_sub(rows);
        match self.on() {
            Item::Wave => least,
            _ => self.scroll.min(line).max(least),
        }
    }

    /// Every credit listed, or folded again, the cursor still on what
    /// asked for it.
    pub fn fold(&mut self) {
        self.unfolded = !self.unfolded;
        self.turned(Item::Fold);
    }

    /// All of the description shown, or folded again, the cursor still on
    /// what asked for it.
    pub fn read_on(&mut self) {
        self.said_all = !self.said_all;
        self.turned(Item::ReadOn);
    }

    /// `change` made to the page, the cursor still on what it was on: more
    /// of the page lands once it shows, above the cursor as below it, and a
    /// song or a playlist may leave the list the cursor is in, or join it.
    pub fn let_in(&mut self, change: impl FnOnce(&mut Self)) {
        let on = self.on();
        let name = self.named(on).map(str::to_owned);
        change(self);
        let again = |item: &Item| alike(item, &on) && self.named(*item) == name.as_deref();
        // Its own row first: a station may list a song twice, and each
        // frame drawn would take the cursor back to the first of them.
        let found = match again(&on) {
            true => on,
            false => self.items().into_iter().find(again).unwrap_or(on),
        };
        self.rest_on(found);
    }

    /// What tells a song or a playlist from the others of its list, on
    /// whatever row it is. None for the rest, which keep their rows.
    fn named(&self, item: Item) -> Option<&str> {
        match item {
            Item::Playlist(at) => Some(&self.yours.playlists.get(at)?.0),
            _ => Some(self.listed(item)?.id.as_str()),
        }
    }

    /// Every list of songs the page holds, its own song among them.
    pub fn each_list(&mut self, change: &mut dyn FnMut(&mut [Track])) {
        if let Some(page) = &mut self.page {
            change(std::slice::from_mut(&mut page.track));
            if let Some(place) = &mut page.place {
                change(&mut place.tracks);
            }
        }
        change(&mut self.like);
    }

    /// The song `id` gone from the songs of the album and from those like
    /// this one: its file is.
    pub fn without(&mut self, id: &TrackId) {
        self.let_in(|song| {
            song.like.retain(|track| track.id != *id);
            if let Some(page) = &mut song.page {
                page.place = page.place.take().and_then(|place| place.without(id));
            }
        });
    }

    /// The cursor on `item`, which folded or unfolded what is above it,
    /// and the page scrolled to it even where it was read on past.
    fn turned(&mut self, item: Item) {
        self.rest_on(item);
        self.follow = true;
    }

    /// The cursor on `item`, wherever what changed above it has put that, or
    /// on the last of its list where that is shorter now.
    fn rest_on(&mut self, item: Item) {
        let items = self.items();
        let at = items.iter().position(|other| *other == item);
        // What opens the album goes once all its songs are listed.
        let item = match item {
            Item::Album => Item::OnAlbum(0),
            other => other,
        };
        let last = || items.iter().rposition(|other| alike(other, &item));
        self.cursor = at.or_else(last).unwrap_or_default();
    }

    /// The song of the album, or among those like it, that `item` is.
    fn listed(&self, item: Item) -> Option<&Track> {
        match (item, &self.page.as_ref()?.place) {
            (Item::OnAlbum(at), Some(place)) => place.tracks.get(at),
            (Item::Like(at), _) => self.like.get(at),
            _ => None,
        }
    }

    /// The song the keys act on: the one of its album the cursor is on,
    /// else the page's own.
    pub fn track(&self) -> Option<Track> {
        let own = &self.page.as_ref()?.track;
        Some(self.listed(self.on()).unwrap_or(own).clone())
    }

    /// What enter plays: the album from the song of it the cursor is on,
    /// so the queue runs on as it would from the album's own page; the
    /// songs like it from the one the cursor is on, as its radio; else
    /// the page's song alone, as Sonora's play button starts it.
    pub fn queued(&self) -> (Vec<Track>, usize) {
        let Some(page) = &self.page else {
            return (Vec::new(), 0);
        };
        match (self.on(), &page.place) {
            (Item::OnAlbum(at), Some(place)) => (place.tracks.clone(), at),
            (Item::Like(at), _) => (self.like.clone(), at),
            _ => (vec![page.track.clone()], 0),
        }
    }

    /// The playlist holding the song the cursor is on, by its id.
    pub fn held_by(&self) -> Option<String> {
        let Item::Playlist(at) = self.on() else {
            return None;
        };
        self.yours.playlists.get(at).map(|(uuid, _)| uuid.clone())
    }

    /// The comment the cursor is on, one of the first few the page shows.
    pub fn comment(&self) -> Option<&music::Comment> {
        match self.on() {
            Item::Moment(at) => self.comments.get(at),
            _ => None,
        }
    }

    /// What the page of the one the cursor is on is asked for by: someone
    /// who liked the song, or one of its fans.
    pub fn account(&self) -> Option<&str> {
        let audience = &self.audience;
        let theirs = match self.on() {
            Item::Liker(at) => audience.likers.get(at)?.account.as_ref(),
            Item::Fan(at) => audience.fans().nth(at)?.account.as_ref(),
            _ => None,
        };
        theirs.map(String::as_str)
    }

    /// The credit the cursor is on.
    pub fn credit(&self) -> Option<&Person> {
        let Item::Credit(at) = self.on() else {
            return None;
        };
        let mut people = (self.page.as_ref()?.credits.iter()).flat_map(|group| &group.people);
        people.nth(at)
    }
}

/// How many of those who liked the song its page names, as Sonora's line.
const NAMED: usize = 2;
/// The cover's rows beside the song's name.
const COVER_ROWS: u16 = 6;
/// The narrowest the leading column is drawn with another beside it.
const MAIN: u16 = 40;
/// The narrowest that other column is drawn, and its share of the page in
/// hundredths, as Sonora's.
const SIDE: u16 = 28;
const SIDE_SHARE: u16 = 36;
const GAP: u16 = 3;

/// What time it is for the page: `now`, in seconds since the Unix epoch,
/// which its comments' ages are counted to, and how far its song has
/// `played` where it is the one playing.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub now: i64,
    pub played: Option<Duration>,
}

pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    open: &mut Open,
    clock: Clock,
    yours: Yours,
    mut draw_cover: F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    // A column on the right for the scrollbar, taken whether or not the
    // bar is drawn, or the page would reflow the moment it outgrew the pane.
    let area = super::scrollbar::reserve(area);
    // Another width lays the description's lines out anew, and with them
    // what the cursor stops on; another playlist is one stop more.
    open.let_in(|open| (open.width, open.yours) = (area.width, yours));
    let Some(page) = open.page.as_ref() else {
        return;
    };
    let on = open.on();
    let top = hero(
        frame,
        area,
        palette,
        page,
        on == Item::Song,
        &mut draw_cover,
    );
    let body = Rect {
        y: area.y + top,
        height: area.height.saturating_sub(top),
        ..area
    };
    let drawn = body_lines(open, page, body.width, clock, palette);
    let height = usize::from(body.height);
    let total = drawn.lines.len();
    let most = total.saturating_sub(height);
    if open.follow {
        open.scroll = open.reach(drawn.lit, height);
    }
    open.scroll = open.scroll.min(most);
    open.seen = open.scroll..open.scroll + height;
    open.drawn_at = drawn.lit;
    let scroll = u16::try_from(open.scroll).unwrap_or(u16::MAX);
    frame.render_widget(Paragraph::new(drawn.lines).scroll((scroll, 0)), body);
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
/// song, and what Sonora's hero says of it: who it is by, the album it is
/// on, when it came out, how long it runs and how often it was played.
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
        truncate(&track.title, width.saturating_sub(3)),
        name,
    )];
    if track.explicit {
        // With the space kitty needs to draw the mark full size.
        title.push(Span::styled(format!(" {} ", icons::explicit()), dim));
    }
    let streams = page.plays.map(|plays| match plays {
        1 => "1 stream".to_owned(),
        plays => format!("{} streams", super::commentsview::short(plays)),
    });
    let meta = [
        Some(track.artist.clone()),
        page.album.clone(),
        page.released.map(|day| day.to_string()),
        Some(format_time(track.duration)),
        streams,
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    vec![
        Line::styled("SONG", dim.add_modifier(Modifier::BOLD)),
        Line::from(title),
        Line::styled(truncate(&meta, width), dim),
    ]
}

/// A column of the page as it is built: its lines, and the one the
/// cursor's item is on.
#[derive(Default)]
struct Column {
    lines: Vec<Line<'static>>,
    lit: Option<usize>,
}

impl Column {
    /// A row the cursor stops on, `lit` when it is there.
    fn item(&mut self, line: Line<'static>, lit: bool) {
        if lit {
            self.lit = Some(self.lines.len());
        }
        self.lines.push(line);
    }

    /// `section` under what the column holds, a blank line between them.
    fn section(&mut self, section: Column) {
        if section.lines.is_empty() {
            return;
        }
        if !self.lines.is_empty() {
            self.lines.push(Line::default());
        }
        let above = self.lines.len();
        self.lit = self.lit.or(section.lit.map(|line| line + above));
        self.lines.extend(section.lines);
    }

    /// `side` to the right of this one, which is `width` wide, line for
    /// line.
    fn beside(self, side: Column, width: u16) -> Column {
        let rows = self.lines.len().max(side.lines.len());
        let mut left = self.lines.into_iter();
        let mut right = side.lines.into_iter();
        // A line's own style goes with its spans: joined to another's,
        // the line they make has none.
        let spans = |line: Line<'static>| {
            let whole = line.style;
            let styled = |span: Span<'static>| {
                let style = whole.patch(span.style);
                span.style(style)
            };
            line.spans.into_iter().map(styled).collect::<Vec<_>>()
        };
        let lines = (0..rows).map(|_| {
            let left = left.next().unwrap_or_default();
            let pad = usize::from(width + GAP).saturating_sub(left.width());
            let mut joined = spans(left);
            joined.push(Span::raw(" ".repeat(pad)));
            joined.extend(spans(right.next().unwrap_or_default()));
            Line::from(joined)
        });
        Column {
            lines: lines.collect(),
            lit: self.lit.or(side.lit),
        }
    }
}

/// The page under its hero: how listeners took to the song, then the
/// column that leads beside the narrower one where there is room for
/// both, over it where not, then the small print. The songs like it lead
/// where its album does not, and stand under both columns where it does,
/// as on Sonora's page.
fn body_lines(open: &Open, page: &SongPage, width: u16, clock: Clock, palette: &Palette) -> Column {
    let (on, like, audience) = (open.on(), open.like.as_slice(), &open.audience);
    let (shown, folds) = open.credits_shown(page);
    let credits = (shown, folds.then_some(open.unfolded));
    let placed = page.place.is_some();
    let (main, side, beside) = open.columns(page, width);
    let mut leading = place_lines(page, on, main, palette);
    if let Some(described) = open.described(page, width) {
        leading.section(said_lines(&described, on, open.said_all, palette));
    }
    let heard = Heard {
        comments: &open.comments,
        total: audience.comments,
        now: clock.now,
    };
    leading.section(comment_lines(&heard, on, main, palette));
    if !placed {
        leading.section(like_lines(like, on, main, palette));
    }
    let mut rail = credit_lines(page, on, credits, side, palette);
    rail.section(yours_lines(&open.yours, on, clock.now, side, palette));
    rail.section(fan_lines(audience, on, side, palette));
    let mut body = listener_lines(audience, on, width, palette);
    body.section(wave_lines(open, page, clock.played, width, palette));
    body.section(folder_line(open, on, palette));
    body.section(match beside {
        true => leading.beside(rail, main),
        false => {
            let mut column = leading;
            column.section(rail);
            column
        }
    });
    if placed {
        body.section(like_lines(like, on, width, palette));
    }
    let label = page.label.as_ref().or(audience.label.as_ref());
    body.section(fine_print(page, label, width, palette));
    body
}

/// What whoever uploaded the song wrote about it, without a heading, as
/// the first thing said about it: its lines, a web address or a moment of
/// the song standing out in them, then what shows all of it where it
/// folds. The cursor's is lit.
fn said_lines(described: &Described, on: Item, all: bool, palette: &Palette) -> Column {
    let mut column = Column::default();
    let text = Style::default().fg(palette.text);
    let link = Style::default()
        .fg(palette.accent)
        .add_modifier(Modifier::UNDERLINED);
    for line in &described.lines {
        let lit = |run: &Run| run.pressed.is_some_and(|at| on == Item::Said(at));
        let span = |run: &Run| match run.pressed {
            Some(_) => Span::styled(run.text.clone(), lit_or(link, lit(run), palette)),
            None => Span::styled(run.text.clone(), text),
        };
        let spans: Vec<Span<'static>> = line.iter().map(span).collect();
        column.item(Line::from(spans), line.iter().any(lit));
    }
    if described.folds {
        let lit = on == Item::ReadOn;
        column.item(fold_line(all, lit, palette), lit);
    }
    column
}

/// The first comments on a song, how many it has in all where its
/// service counts them, and the time their ages are counted to, in
/// seconds since the Unix epoch.
struct Heard<'a> {
    comments: &'a [music::Comment],
    total: Option<u64>,
    now: i64,
}

/// The first comments on the song under "Comments" and how many there
/// are in all: who wrote each and at which moment of the song, which
/// stands out as what plays it from there, the first lines of what they
/// wrote, then how long ago and how liked; under them, what opens them
/// all. Nothing until some are read.
fn comment_lines(heard: &Heard, on: Item, width: u16, palette: &Palette) -> Column {
    let mut column = Column::default();
    if heard.comments.is_empty() {
        return column;
    }
    let dim = Style::default().fg(palette.dim);
    let mut head = heading("Comments", width, palette);
    if let Some(total) = heard.total {
        let count = format!("  {}", super::commentsview::short(total));
        head.push_span(Span::styled(count, dim.remove_modifier(Modifier::BOLD)));
    }
    column.lines.push(head);
    for (at, comment) in heard.comments.iter().enumerate() {
        let lit = on == Item::Moment(at);
        column.item(comment_head(comment, lit, width, palette), lit);
        let text = Style::default().fg(palette.text);
        let said = said_cut(&comment.body, width);
        column
            .lines
            .extend(said.into_iter().map(|line| Line::styled(line, text)));
        let notes = super::commentsview::notes(comment, heard.now);
        column
            .lines
            .extend(notes.map(|notes| Line::styled(truncate(&notes, width), dim)));
        column.lines.push(Line::default());
    }
    let lit = on == Item::Comments;
    column.item(fold_line(false, lit, palette), lit);
    column
}

/// Who wrote a comment, the song's own artist marked, and the moment of
/// the song it was left at, `lit` where the cursor is on it.
fn comment_head(
    comment: &music::Comment,
    lit: bool,
    width: u16,
    palette: &Palette,
) -> Line<'static> {
    let moment = comment.at.map(format_time);
    let mark = match comment.by_artist {
        true => " · Artist",
        false => "",
    };
    // The name gives way to what follows it.
    let after = mark.chars().count() + moment.as_ref().map_or(0, |time| 4 + time.len());
    let room = usize::from(width).saturating_sub(after);
    let name = truncate(
        &comment.author.name,
        u16::try_from(room).unwrap_or(u16::MAX),
    );
    let mut head = vec![Span::styled(name, palette.title())];
    if comment.by_artist {
        head.push(Span::raw(" · "));
        head.push(Span::styled("Artist", palette.accent_text()));
    }
    if let Some(time) = moment {
        let link = Style::default()
            .fg(palette.accent)
            .add_modifier(Modifier::UNDERLINED);
        head.push(Span::raw(" at "));
        head.push(Span::styled(time, lit_or(link, lit, palette)));
    }
    Line::from(head)
}

/// What a comment says on lines of whole words no wider than `width`,
/// its first `COMMENT_LINES`: the last of them ends on "…" where more
/// follows.
fn said_cut(body: &str, width: u16) -> Vec<String> {
    let (lines, _) = songwords::laid(body.trim(), None, width);
    let whole = |line: &Vec<Run>| line.iter().map(|run| run.text.as_str()).collect::<String>();
    let mut said: Vec<String> = lines.iter().take(COMMENT_LINES).map(whole).collect();
    if let Some(last) = said.last_mut().filter(|_| lines.len() > COMMENT_LINES) {
        *last = truncate(&format!("{last}…"), width);
    }
    said
}

/// So many of `one`, as Sonora counts them: "1 like", "2.7K likes".
fn counted(count: u64, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        _ => format!("{} {one}s", super::commentsview::short(count)),
    }
}

/// How listeners took to the song: how many liked it, reposted it and
/// commented on it, and who of the people followed liked it. Nothing
/// where its service counts none of it.
fn listener_lines(audience: &Audience, on: Item, width: u16, palette: &Palette) -> Column {
    let dim = Style::default().fg(palette.dim);
    let tally: Vec<String> = [
        (audience.likes, "like"),
        (audience.reposts, "repost"),
        (audience.comments, "comment"),
    ]
    .into_iter()
    .filter_map(|(count, one)| Some(counted(count?, one)))
    .collect();
    let said = (!tally.is_empty()).then(|| tally.join(" · "));
    let said = said.map(|line| Line::styled(truncate(&line, width), dim));
    let mut column = Column {
        lines: said.into_iter().collect(),
        lit: None,
    };
    let liked = liked_by(&audience.likers, on, width, palette);
    column.lit = liked.lit.map(|line| line + column.lines.len());
    column.lines.extend(liked.lines);
    column
}

/// Who of the people followed liked the song: the first of them by name,
/// one with a page standing out and lit under the cursor, then how many
/// more did. Said in full on as many lines as the column takes, as
/// Sonora's line wraps rather than cut the count off.
fn liked_by(likers: &[Liker], on: Item, width: u16, palette: &Palette) -> Column {
    let dim = Style::default().fg(palette.dim);
    let word = |word: &str| vec![Span::styled(word.to_owned(), dim)];
    let name = |at: usize, after: &'static str| {
        let liker = &likers[at];
        let style = match liker.account.is_some() {
            true => Style::default().fg(palette.accent),
            false => dim,
        };
        let style = lit_or(style, on == Item::Liker(at), palette);
        // A comma after it stays on its line.
        let name = truncate(&liker.name, width.saturating_sub(1));
        vec![Span::styled(name, style), Span::styled(after, dim)]
    };
    let mut said = vec![word("Liked"), word("by")];
    match likers.len() {
        0 => return Column::default(),
        1 => said.push(name(0, "")),
        NAMED => said.extend([name(0, ""), word("and"), name(1, "")]),
        all => {
            let more = match all - NAMED {
                1 => "one".to_owned(),
                more => more.to_string(),
            };
            said.extend([name(0, ","), name(1, ""), word("and"), word(&more)]);
            said.extend(["more", "you", "follow"].map(word));
        }
    }
    let lines = wrapped(said, 1, width);
    let lit = |line: &Line| line.spans.iter().any(|span| span.style.bg.is_some());
    Column {
        lit: lines.iter().position(lit),
        lines,
    }
}

/// How loud the song is along its length, filled as far as it `played`.
fn wave_lines(
    open: &Open,
    page: &SongPage,
    played: Option<Duration>,
    width: u16,
    palette: &Palette,
) -> Column {
    let Some(wave) = open.wave(page) else {
        return Column::default();
    };
    let (length, picked) = (page.track.duration, open.picked(played));
    let lines = songwave::lines(wave, length, played, picked, width, palette);
    // Its last line, for the page to scroll until all of it shows.
    let last = lines.len().checked_sub(1);
    Column {
        lit: last.filter(|_| open.on() == Item::Wave),
        lines,
    }
}

/// What the listener has to do with the song, under "Yours": how often
/// they played it and when last, the day they liked it, and which of their
/// playlists hold it, each opened by enter.
fn yours_lines(yours: &Yours, on: Item, now: i64, width: u16, palette: &Palette) -> Column {
    let mut column = Column::default();
    if yours.is_none() {
        return column;
    }
    let (text, dim) = (
        Style::default().fg(palette.text),
        Style::default().fg(palette.dim),
    );
    column.lines.push(heading("Yours", width, palette));
    if let Some((count, last)) = yours.plays {
        column.lines.push(Line::styled(played(count), text));
        let ago = super::commentsview::age(Some(last), now);
        column.lines.extend(ago.map(|ago| Line::styled(ago, dim)));
    }
    if let Some(day) = yours.liked {
        column
            .lines
            .push(Line::styled(format!("Liked on {day}"), text));
    }
    for (at, (_, name)) in yours.playlists.iter().enumerate() {
        let lit = on == Item::Playlist(at);
        let name = truncate(name, width);
        let link = Style::default().fg(palette.accent);
        column.item(Line::styled(name, lit_or(link, lit, palette)), lit);
    }
    match yours.playlists.len() {
        0 => {}
        1 => column.lines.push(Line::styled("In your playlist", dim)),
        _ => column.lines.push(Line::styled("In your playlists", dim)),
    }
    column
}

fn played(count: u64) -> String {
    match count {
        1 => "Played once".to_owned(),
        count => format!("Played {count} times"),
    }
}

/// What shows the song's file in its folder, where it is one on disk.
fn folder_line(open: &Open, on: Item, palette: &Palette) -> Column {
    let mut column = Column::default();
    if open.file().is_some() {
        let lit = on == Item::Folder;
        let link = Style::default().fg(palette.accent);
        let said = Line::styled("Show in folder", lit_or(link, lit, palette));
        column.item(said, lit);
    }
    column
}

/// Who played the song the most, of all time and in its first days out,
/// each board under what it ranks: Sonora's fans board, both its tabs.
fn fan_lines(audience: &Audience, on: Item, width: u16, palette: &Palette) -> Column {
    let mut column = Column::default();
    if !audience.has_fans() {
        return column;
    }
    column.lines.push(heading("Fans", width, palette));
    let first = match audience.first_days {
        1 => "Played it the most in its first day".to_owned(),
        days => format!("Played it the most in its first {days} days"),
    };
    let boards = [
        ("Played it the most".to_owned(), &audience.top_fans),
        (first, &audience.first_fans),
    ];
    // Counted down both boards, as the cursor's stops are.
    let mut at = 0;
    for (caption, fans) in boards.into_iter().filter(|(_, fans)| !fans.is_empty()) {
        if column.lines.len() > 1 {
            column.lines.push(Line::default());
        }
        // Said in full, on as many lines as the column takes.
        let dim = Style::default().fg(palette.dim);
        let words = caption
            .split(' ')
            .map(|word| vec![Span::styled(word.to_owned(), dim)]);
        column.lines.extend(wrapped(words.collect(), 1, width));
        for (place, fan) in fans.iter().enumerate() {
            let lit = on == Item::Fan(at);
            column.item(fan_line(place + 1, fan, lit, width, palette), lit);
            at += 1;
        }
    }
    column
}

/// A fan's place on the board, their name, marked where the service
/// vouches for the account, and how many times they played the song. The
/// name of one with a page stands out, as a credit's does, `lit` under
/// the cursor.
fn fan_line(place: usize, fan: &Fan, lit: bool, width: u16, palette: &Palette) -> Line<'static> {
    let plays = counted(fan.plays, "play");
    let taken = u16::try_from(2 + 2 + 2 + plays.chars().count()).unwrap_or(u16::MAX);
    let room = width.saturating_sub(taken);
    let name = match fan.verified {
        true => format!("{} ✓", truncate(&fan.name, room.saturating_sub(2))),
        false => truncate(&fan.name, room),
    };
    let dim = Style::default().fg(palette.dim);
    let style = match fan.account.is_some() {
        true => Style::default().fg(palette.accent),
        false => Style::default().fg(palette.text),
    };
    let blanks = (usize::from(room) + 2).saturating_sub(wide(&name));
    Line::from(vec![
        Span::styled(format!("{place:>2}  "), dim),
        Span::styled(name, lit_or(style, lit, palette)),
        Span::raw(" ".repeat(blanks)),
        Span::styled(plays, dim),
    ])
}

/// How wide the leading column and the narrower one are in a pane `width`
/// wide, and whether they stand side by side: where both are `filled` and
/// there is room. Else each has the pane's width.
fn columns(width: u16, filled: bool) -> (u16, u16, bool) {
    let side = (width.saturating_sub(GAP) * SIDE_SHARE / 100).max(SIDE);
    let main = width.saturating_sub(GAP + side);
    match filled && main >= MAIN {
        true => (main, side, true),
        false => (width, width, false),
    }
}

/// The songs the page's station plays after it, under "More like this":
/// each with who it is by, and how long it runs.
fn like_lines(like: &[Track], on: Item, width: u16, palette: &Palette) -> Column {
    let mut column = Column::default();
    if like.is_empty() {
        return column;
    }
    column.lines.push(heading("More like this", width, palette));
    let dim = Style::default().fg(palette.dim);
    for (at, track) in like.iter().enumerate() {
        let lit = on == Item::Like(at);
        let time = format_time(track.duration);
        // The name and who it is by share what the time leaves.
        let taken = u16::try_from(2 + time.chars().count()).unwrap_or(u16::MAX);
        let room = width.saturating_sub(taken);
        let name = marked(track, room);
        let left = usize::from(room).saturating_sub(wide(&name) + 2);
        let by = truncate(&track.artist, u16::try_from(left).unwrap_or(u16::MAX));
        let named = Style::default().fg(palette.text);
        let line = Line::from(vec![
            Span::styled(format!("{name}  "), lit_or(named, lit, palette)),
            Span::styled(padded(by, left), lit_or(dim, lit, palette)),
            Span::styled(format!("  {time}"), lit_or(dim, lit, palette)),
        ]);
        column.item(line, lit);
    }
    column
}

/// `text` with blanks after it up to `room` columns.
fn padded(text: String, room: usize) -> String {
    let blanks = room.saturating_sub(wide(&text));
    text + &" ".repeat(blanks)
}

fn heading(text: &str, width: u16, palette: &Palette) -> Line<'static> {
    let style = Style::default()
        .fg(palette.heading)
        .add_modifier(Modifier::BOLD);
    Line::styled(truncate(&text.to_uppercase(), width), style)
}

/// A song's name cut to `room`, its explicit mark in it.
fn marked(track: &Track, room: u16) -> String {
    match track.explicit {
        true => {
            let name = truncate(&track.title, room.saturating_sub(2));
            format!("{name} {}", icons::explicit())
        }
        false => truncate(&track.title, room),
    }
}

/// A row's style, on the selection where the cursor is on it.
fn lit_or(style: Style, lit: bool, palette: &Palette) -> Style {
    match lit {
        true => style.bg(palette.selection),
        false => style,
    }
}

/// The songs of the album around the page's own, which is marked, under
/// "On" and the album's name: Sonora's place of a song on its album.
fn place_lines(page: &SongPage, on: Item, width: u16, palette: &Palette) -> Column {
    let mut column = Column::default();
    let (Some(place), Some(album)) = (&page.place, &page.album) else {
        return column;
    };
    column
        .lines
        .push(heading(&format!("On {album}"), width, palette));
    for at in place.shown() {
        let (Some(track), Some(number)) = (place.tracks.get(at), place.numbers.get(at)) else {
            continue;
        };
        let lit = on == Item::OnAlbum(at);
        let time = format_time(track.duration);
        // The number, the name and the time, each a gap from the next.
        let taken = u16::try_from(3 + 2 + 2 + time.chars().count()).unwrap_or(u16::MAX);
        let room = width.saturating_sub(taken);
        let name = marked(track, room);
        let own = at == place.at;
        let named = match (own, track.unavailable) {
            (true, _) => Style::default()
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD),
            (false, true) => Style::default().fg(palette.dim),
            (false, false) => Style::default().fg(palette.text),
        };
        let dim = Style::default().fg(palette.dim);
        let line = Line::from(vec![
            Span::styled(format!("{number:>3}  "), lit_or(dim, lit, palette)),
            Span::styled(
                padded(name, usize::from(room) + 2),
                lit_or(named, lit, palette),
            ),
            Span::styled(time, lit_or(dim, lit, palette)),
        ]);
        column.item(line, lit);
    }
    if place.cut() {
        column.lines.push(Line::default());
        let lit = on == Item::Album;
        column.item(pressed_line("Show full album", lit, palette), lit);
    }
    column
}

/// Who made the song, under what they did on it, the first of them where
/// they fold, over what unfolds them. A credit with a page reads as a
/// link; the cursor's is lit.
fn credit_lines(
    page: &SongPage,
    on: Item,
    (shown, fold): (usize, Option<bool>),
    width: u16,
    palette: &Palette,
) -> Column {
    let mut column = Column::default();
    if page.credits.is_empty() {
        return column;
    }
    column.lines.push(heading("Credits", width, palette));
    let mut at = 0;
    for group in &page.credits {
        if at >= shown {
            break;
        }
        if at > 0 {
            column.lines.push(Line::default());
        }
        let roles = Style::default().fg(palette.dim);
        column
            .lines
            .push(Line::styled(truncate(&group.roles, width), roles));
        for person in group.people.iter().take(shown - at) {
            let lit = on == Item::Credit(at);
            let name = match person.artist.is_some() {
                true => Style::default().fg(palette.accent),
                false => Style::default().fg(palette.text),
            };
            let name = lit_or(name, lit, palette);
            column.item(Line::styled(truncate(&person.name, width), name), lit);
            at += 1;
        }
    }
    if let Some(unfolded) = fold {
        column.lines.push(Line::default());
        let lit = on == Item::Fold;
        column.item(fold_line(unfolded, lit, palette), lit);
    }
    column
}

/// What unfolds the credits, or folds them again once `unfolded`.
fn fold_line(unfolded: bool, lit: bool, palette: &Palette) -> Line<'static> {
    let said = match unfolded {
        true => "Show less",
        false => "Show all",
    };
    pressed_line(said, lit, palette)
}

/// What enter on it does to the page, or opens.
fn pressed_line(said: &'static str, lit: bool, palette: &Palette) -> Line<'static> {
    let style = Style::default()
        .fg(palette.dim)
        .add_modifier(Modifier::UNDERLINED);
    Line::styled(said, lit_or(style, lit, palette))
}

/// The foot of the page: what kind of song it is, then under a rule the
/// facts few look for, each a name and its value, and the copyright
/// notice last. A page with none of it has no foot.
fn fine_print(page: &SongPage, label: Option<&String>, width: u16, palette: &Palette) -> Column {
    let dim = Style::default().fg(palette.dim);
    let text = Style::default().fg(palette.text);
    let chips = page.chips.iter().map(|chip| {
        let chip = truncate(chip, width.saturating_sub(2));
        vec![Span::styled(format!(" {chip} "), text.bg(palette.surface))]
    });
    let mut lines = wrapped(chips.collect(), 1, width);
    let facts = facts(page, label).into_iter().map(|(name, value)| {
        let room = width.saturating_sub(u16::try_from(name.len() + 1).unwrap_or(u16::MAX));
        vec![
            Span::styled(format!("{name} "), dim),
            Span::styled(truncate(&value, room), text),
        ]
    });
    let mut small = wrapped(facts.collect(), 3, width);
    if let Some(notice) = &page.copyright {
        small.push(Line::styled(truncate(notice, width), dim));
    }
    if !small.is_empty() {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        let rule = Style::default().fg(palette.border);
        lines.push(Line::styled("─".repeat(usize::from(width)), rule));
        lines.extend(small);
    }
    Column { lines, lit: None }
}

/// The small print's facts, in Sonora's order, those the service gave.
/// `label` is the album's, else the song's own.
fn facts(page: &SongPage, label: Option<&String>) -> Vec<(&'static str, String)> {
    let languages: Vec<&str> = page.languages.iter().map(|code| language(code)).collect();
    [
        ("Label", label.cloned()),
        ("Album artist", page.album_artist.clone()),
        ("Tempo", page.tempo.map(|bpm| format!("{bpm} BPM"))),
        (
            "Language",
            (!languages.is_empty()).then(|| languages.join(", ")),
        ),
        ("ISRC", page.track.isrc.clone()),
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
