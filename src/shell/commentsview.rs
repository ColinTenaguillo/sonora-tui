//! The comments pane: what listeners wrote about the song playing, over
//! the main pane, on `W`, where the service keeps comments, as YouTube
//! Music and SoundCloud do.
//!
//! As Sonora's Comments panel reads them: a page at a time as the cursor
//! nears the end of what is in hand, and forgotten when the song changes.
//! The replies to a comment are read the first time they are shown, under
//! it, and kept while they are hidden. One that runs past a few rows is
//! cut there until it is asked for in full. The comments left at a moment
//! pop up at the foot of the pane as playback passes them.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use super::keymap::Keymap;
use super::layout::centred;
use super::nowplaying::format_time;
use super::theme::Palette;
use crate::catalogue::CommentFeed;
use crate::domain::{Track, TrackId};
use tokio::time::Instant;

/// How near the end of the comments in hand the cursor comes before the
/// next page is read: Sonora's twenty rows.
const AHEAD: usize = 20;

/// The pane's width, the lyrics pane's.
const WIDTH: u16 = 72;

/// How far in the replies sit, under the text of the comment they answer.
const INDENT: u16 = 4;

/// How long a comment that pops up stays up, as in Sonora.
const LINGER: Duration = Duration::from_secs(5);
/// How many comments stay up at once: a newer one sends the oldest away.
const SHOWN: usize = 3;
/// A move further than this between two positions is a seek, which passes
/// no comment.
const JUMP: Duration = Duration::from_millis(1500);
/// How much of the song a run of comments takes in from its first, so a
/// dense stretch pops up once rather than flickering.
const RUN: Duration = Duration::from_secs(2);
/// How many lines of what a comment that pops up says show.
const POP_LINES: usize = 2;

/// The share of the pane the pop-ups keep to, from its foot: Sonora's
/// third, which leaves the comments above them to read.
const REACH: u16 = 3;
/// How many rows of what a comment in the list says show until the rest
/// is asked for: Sonora's four lines.
const FOLD: usize = 4;

#[derive(Debug, Default)]
pub struct Pane {
    pub open: bool,
    /// Counts the songs the pane was emptied for, so a page read for one
    /// is never taken for the next one's, the same played again after
    /// another included.
    round: u64,
    /// The song the comments are about.
    of: Option<TrackId>,
    /// The song whose comments were asked for from its page, shown in
    /// place of those of the song playing until the pane shuts, as in
    /// Sonora.
    chosen: Option<Track>,
    state: State,
    /// The comment or reply picked, and the first one in view, counted in
    /// the order they are drawn.
    cursor: Spot,
    top: usize,
    /// How many rows of the comment or reply picked are read past, above
    /// the pane, and how many it has more than the pane, as last drawn.
    within: usize,
    over: usize,
    /// The comments and replies read in full, by id.
    unfolded: HashSet<String>,
    /// The comments playback passed, oldest first.
    pops: Vec<Pop>,
    /// Where playback was when last seen with the pane open on comments
    /// read: none before the first time.
    last: Option<Duration>,
}

/// A comment popped up, until `ends`.
#[derive(Debug)]
struct Pop {
    comment: music::Comment,
    ends: Instant,
}

/// A comment, or with `reply`, one of the replies shown under it.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Spot {
    comment: usize,
    reply: Option<usize>,
}

#[derive(Debug, Default)]
enum State {
    /// Nothing playing, or a station.
    #[default]
    Idle,
    /// A service that keeps no comments.
    Unsupported,
    Loading,
    Failed,
    Ready {
        comments: Vec<music::Comment>,
        next: Next,
        /// The replies, by the comment they answer.
        threads: HashMap<String, Thread>,
    },
}

impl State {
    fn ready(page: Vec<music::Comment>, next: Next) -> Self {
        let (mut comments, mut threads) = (Vec::new(), HashMap::new());
        file(&mut comments, &mut threads, page);
        Self::Ready {
            comments,
            next,
            threads,
        }
    }
}

/// A page put away as Sonora puts it: a reply listed among the comments,
/// as SoundCloud lists them, in the thread of the comment it answers. So
/// only the comments pop up as playback passes them, as in Sonora, and
/// not the replies, left at the moment of the comment they answer.
fn file(
    comments: &mut Vec<music::Comment>,
    threads: &mut HashMap<String, Thread>,
    page: Vec<music::Comment>,
) {
    for comment in page {
        match comment.parent.clone() {
            Some(parent) => threads.entry(parent).or_default().replies.push(comment),
            None => comments.push(comment),
        }
    }
}

/// The replies to one comment, kept while they are hidden.
#[derive(Debug, Default)]
struct Thread {
    replies: Vec<music::Comment>,
    open: bool,
    /// What is left to read: none before the first page is asked for, nor
    /// after it failed, so the next showing asks again.
    next: Option<Next>,
}

impl Thread {
    /// Whether replies `comment` counts are left to read.
    fn more(&self, comment: &music::Comment) -> bool {
        let waiting = matches!(self.next, Some(Next::Waiting(_)));
        waiting && self.replies.len() < comment.reply_count
    }
}

/// What is left to read of the comments.
#[derive(Debug)]
enum Next {
    Waiting(CommentFeed),
    Reading,
    End,
}

/// A read the pane wants: the first page of the comments on `id`, or,
/// with `feed`, the next one; of the `replies` to a comment where it says.
#[derive(Debug, Clone)]
pub struct Ask {
    pub round: u64,
    pub id: TrackId,
    pub feed: Option<CommentFeed>,
    pub replies: Option<Replies>,
}

/// The `comment` whose replies are read, from the `thread` it carries.
#[derive(Debug, Clone)]
pub struct Replies {
    pub comment: String,
    pub thread: String,
}

/// What a read brought back: a page and the feed the rest comes from,
/// the end, or a failure, after which nothing more comes.
#[derive(Debug, Clone)]
pub enum Read {
    Page(Vec<music::Comment>, CommentFeed),
    End,
    Failed,
}

impl Pane {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        // A song chosen from its page is let go with the pane.
        if !self.open {
            self.chosen = None;
        }
        // Asked for again once the pane opens, not on every event, where a
        // service that stays down would be asked in a loop.
        if matches!(self.state, State::Failed) {
            self.forget();
        }
        // Shut, the pane is passed nothing; open, playback is seen afresh.
        self.pops.clear();
        self.last = None;
    }

    /// The song `playing` started: what was read about another one is
    /// forgotten, as in Sonora, and kept for the same one started again,
    /// as the engine does when the sound goes to another output.
    pub fn follow(&mut self, playing: Option<&TrackId>) {
        // A chosen song that comes to play is the song playing from then
        // on.
        if self.chosen.as_ref().map(|song| &song.id) == playing {
            self.chosen = None;
        }
        let of = self.chosen.as_ref().map(|song| &song.id).or(playing);
        if self.of.as_ref() != of {
            self.forget();
        }
    }

    /// The comments of `song` shown in place of those of the song
    /// playing, as its page asks, once the pane is open and follows.
    pub fn choose(&mut self, song: Track) {
        self.chosen = Some(song);
    }

    /// The song the comments are of: the one chosen from its page, else
    /// the one `playing`.
    pub fn song<'a>(&'a self, playing: Option<&'a Track>) -> Option<&'a Track> {
        self.chosen.as_ref().or(playing)
    }

    fn forget(&mut self) {
        *self = Self {
            open: self.open,
            chosen: self.chosen.take(),
            round: self.round + 1,
            ..Self::default()
        };
    }

    /// What is to be read, the pane open on the song `of`, from a
    /// service `offering` comments or not: the first page of a song it
    /// holds nothing of, the next once the cursor nears the end, or
    /// nothing. A station's songs change under one id: none is read about.
    pub fn wanted(&mut self, of: Option<&TrackId>, offering: bool) -> Option<Ask> {
        let id = of.filter(|_| self.open)?;
        if crate::catalogue::Session::is_station(id) {
            return None;
        }
        // The song in the bar changes before it starts: a key, or a page
        // that lands, may ask for the next one's before `follow` is told.
        let another = self.of.as_ref() != Some(id);
        if another {
            self.forget();
        }
        let ask = |feed| Ask {
            round: self.round,
            id: id.clone(),
            feed,
            replies: None,
        };
        if another {
            self.of = Some(id.clone());
            self.state = match offering {
                true => State::Loading,
                false => State::Unsupported,
            };
            return offering.then(|| ask(None));
        }
        let State::Ready { comments, next, .. } = &mut self.state else {
            return None;
        };
        let Next::Waiting(feed) = next else {
            return None;
        };
        if self.cursor.comment + AHEAD < comments.len() {
            return None;
        }
        let ask = ask(Some(feed.clone()));
        *next = Next::Reading;
        Some(ask)
    }

    /// The replies to the comment picked shown under it: read the first
    /// time, and the next of them when they show already.
    pub fn unfold(&mut self) -> Option<Ask> {
        let State::Ready {
            comments, threads, ..
        } = &mut self.state
        else {
            return None;
        };
        let comment = comments.get(self.cursor.comment)?;
        let thread = threads.entry(comment.id.clone()).or_default();
        let shown = std::mem::replace(&mut thread.open, true);
        let feed = match &thread.next {
            None if comment.thread.is_some() => None,
            Some(Next::Waiting(feed)) if shown && thread.more(comment) => Some(feed.clone()),
            _ => return None,
        };
        thread.next = Some(Next::Reading);
        let replies = Replies {
            comment: comment.id.clone(),
            thread: comment.thread.clone().unwrap_or_default(),
        };
        Some(Ask {
            round: self.round,
            id: self.of.clone()?,
            feed,
            replies: Some(replies),
        })
    }

    /// The replies to the comment picked hidden, and the cursor on it.
    pub fn fold(&mut self) {
        let State::Ready {
            comments, threads, ..
        } = &mut self.state
        else {
            return;
        };
        let comment = comments.get(self.cursor.comment);
        if let Some(thread) = comment.and_then(|c| threads.get_mut(&c.id)) {
            thread.open = false;
        }
        self.pick(Spot {
            reply: None,
            ..self.cursor
        });
    }

    /// Keep what a read for round `round` brought back: of the comments,
    /// or of the replies to the comment `replies` names.
    pub fn arrived(&mut self, round: u64, replies: Option<String>, read: Read) {
        if round != self.round {
            return;
        }
        if let Some(comment) = replies {
            return self.replied(&comment, read);
        }
        match (&mut self.state, read) {
            (State::Loading, Read::Failed) => self.state = State::Failed,
            (State::Loading, Read::End) => self.state = State::ready(Vec::new(), Next::End),
            (State::Loading, Read::Page(comments, feed)) => {
                self.state = State::ready(comments, Next::Waiting(feed));
            }
            (
                State::Ready {
                    comments,
                    next,
                    threads,
                },
                Read::Page(more, feed),
            ) => {
                file(comments, threads, more);
                *next = Next::Waiting(feed);
            }
            (State::Ready { next, .. }, Read::End | Read::Failed) => *next = Next::End,
            _ => {}
        }
    }

    /// Keep the replies to `comment` a read brought back. As Sonora has
    /// it, an empty page ends them, and a failure before any came lets the
    /// next showing ask again.
    fn replied(&mut self, comment: &str, read: Read) {
        let State::Ready { threads, .. } = &mut self.state else {
            return;
        };
        let Some(thread) = threads.get_mut(comment) else {
            return;
        };
        thread.next = match read {
            Read::Page(replies, feed) if !replies.is_empty() => {
                thread.replies.extend(replies);
                Some(Next::Waiting(feed))
            }
            Read::Failed if thread.replies.is_empty() => None,
            _ => Some(Next::End),
        };
    }

    /// The moment of the song the comment or reply picked was left at,
    /// where the comments are of the song `playing`.
    pub fn moment(&self, playing: Option<&TrackId>) -> Option<Duration> {
        let of = self.of.as_ref().filter(|of| Some(*of) == playing);
        of.and(self.picked())?.at
    }

    /// The comment or reply picked shown in full, or cut to its first
    /// rows again. One that fits is drawn the same either way.
    pub fn read_more(&mut self) {
        let Some(id) = self.picked().map(|comment| comment.id.clone()) else {
            return;
        };
        if !self.unfolded.remove(&id) {
            self.unfolded.insert(id);
        }
    }

    /// The comment or reply picked.
    pub fn picked(&self) -> Option<&music::Comment> {
        let State::Ready {
            comments, threads, ..
        } = &self.state
        else {
            return None;
        };
        let comment = comments.get(self.cursor.comment)?;
        match self.cursor.reply {
            None => Some(comment),
            Some(reply) => shown(threads.get(&comment.id)).get(reply),
        }
    }

    /// The run of the comment or reply picked popped up at `now` in place
    /// of what was up, as though playback had just passed it on its way to
    /// `to`; later than the run's first few, it takes the last place.
    pub fn played_from(&mut self, to: Duration, now: Instant) {
        let (Some(said), State::Ready { comments, .. }) = (self.picked(), &self.state) else {
            return;
        };
        let timed = timed(comments);
        let runs = runs(&timed);
        let mut up = match timed.iter().position(|comment| comment.id == said.id) {
            Some(index) => first_of(&timed, &runs, runs.partition_point(|s| *s <= index) - 1),
            None => Vec::new(),
        };
        if up.iter().all(|comment| comment.id != said.id) {
            up.truncate(SHOWN - 1);
            up.push(said);
        }
        let up: Vec<music::Comment> = up.into_iter().cloned().collect();
        self.pops.clear();
        for comment in up {
            self.put_up(comment, now);
        }
        self.last = Some(to);
    }

    /// Pops up at `now` the comments playback passed on its way to
    /// `position` since last seen, a run at a time, once comments are
    /// read; the pane shut, none is drawn, and opening it takes them down.
    /// A jump passes none, and takes those up down; a small step back is
    /// the position settling.
    pub fn passed(&mut self, position: Duration, now: Instant) {
        // Playback is of another song than the one chosen.
        if self.chosen.is_some() {
            return;
        }
        let State::Ready { comments, .. } = &self.state else {
            return;
        };
        let Some(last) = self.last.replace(position) else {
            return;
        };
        let passed = match (position.checked_sub(last), last.checked_sub(position)) {
            (Some(step), _) if step <= JUMP => passed(comments, last, position),
            (None, Some(back)) if back <= JUMP => Vec::new(),
            _ => {
                self.pops.clear();
                Vec::new()
            }
        };
        for comment in passed {
            self.put_up(comment, now);
        }
    }

    /// `comment` up at the foot of the others, until `LINGER` from `now`,
    /// or for as long again where it is up already; the oldest sent away
    /// past `SHOWN`.
    fn put_up(&mut self, comment: music::Comment, now: Instant) {
        let ends = now + LINGER;
        let up = self
            .pops
            .iter_mut()
            .find(|pop| pop.comment.id == comment.id);
        match up {
            Some(pop) => pop.ends = ends,
            None => self.pops.push(Pop { comment, ends }),
        }
        let crowd = self.pops.len().saturating_sub(SHOWN);
        self.pops.drain(..crowd);
    }

    /// The comments up for long enough taken down, at `now`.
    pub fn expire(&mut self, now: Instant) {
        self.pops.retain(|pop| pop.ends > now);
    }

    /// The cursor one comment or reply down, or up; a row down the one it is
    /// on, or up, while that one, taller than the pane, goes on that way.
    pub fn step(&mut self, down: bool) {
        let within = match down {
            true => self.over.min(self.within + 1),
            false => self.within.saturating_sub(1),
        };
        if within != self.within {
            self.within = within;
            return;
        }
        let spots = self.spots();
        let at = spots.iter().position(|spot| *spot == self.cursor);
        let at = at.unwrap_or_default();
        let to = match down {
            true => (at + 1).min(spots.len().saturating_sub(1)),
            false => at.saturating_sub(1),
        };
        self.pick(spots.get(to).copied().unwrap_or_default());
    }

    /// The cursor on `spot`, from its first row where it was not there yet.
    fn pick(&mut self, spot: Spot) {
        if self.cursor != spot {
            (self.cursor, self.within, self.over) = (spot, 0, 0);
        }
    }

    /// The comments and the replies shown, in the order they are drawn.
    fn spots(&self) -> Vec<Spot> {
        let State::Ready {
            comments, threads, ..
        } = &self.state
        else {
            return Vec::new();
        };
        let mut spots = Vec::new();
        for (at, comment) in comments.iter().enumerate() {
            spots.push(Spot {
                comment: at,
                reply: None,
            });
            let replies = 0..shown(threads.get(&comment.id)).len();
            spots.extend(replies.map(|reply| Spot {
                comment: at,
                reply: Some(reply),
            }));
        }
        spots
    }
}

/// The comments playback passed going from `from` to `to`: the first few
/// of each run that starts on the way.
fn passed(comments: &[music::Comment], from: Duration, to: Duration) -> Vec<music::Comment> {
    let timed = timed(comments);
    let runs = runs(&timed);
    let at = |comment: &&music::Comment| comment.at.unwrap_or_default();
    let from = timed.partition_point(|comment| at(comment) <= from);
    let to = timed.partition_point(|comment| at(comment) <= to);
    let first = runs.partition_point(|start| *start < from);
    let end = runs.partition_point(|start| *start < to);
    let runs = (first..end).flat_map(|run| first_of(&timed, &runs, run));
    runs.cloned().collect()
}

/// The comments left at a moment, in the song's order.
fn timed(comments: &[music::Comment]) -> Vec<&music::Comment> {
    let mut timed: Vec<&music::Comment> = comments.iter().filter(|c| c.at.is_some()).collect();
    timed.sort_by_key(|comment| comment.at);
    timed
}

/// Where each run of `timed` starts. A run takes in every comment within
/// `RUN` of its first, and the next starts at the first after it, so every
/// pass through the song pops up the same ones.
fn runs(timed: &[&music::Comment]) -> Vec<usize> {
    let mut runs = Vec::new();
    let mut opened: Option<Duration> = None;
    for (index, comment) in timed.iter().enumerate() {
        let at = comment.at.unwrap_or_default();
        if opened.is_none_or(|start| at >= start + RUN) {
            runs.push(index);
            opened = Some(at);
        }
    }
    runs
}

/// The comment playback at `position` is passing, for as long as one that
/// popped up stays: the first of the last run begun.
pub(super) fn passing(comments: &[music::Comment], position: Duration) -> Option<&music::Comment> {
    let timed = timed(comments);
    let first = |run: usize| timed[run];
    let runs = runs(&timed).into_iter().map(first);
    let mut begun = runs.filter(|first| first.at.is_some_and(|at| at <= position));
    let last = begun.next_back()?;
    (position - last.at? < LINGER).then_some(last)
}

/// The last comment left at `position` or within `reach` before it.
pub(super) fn latest(
    comments: &[music::Comment],
    position: Duration,
    reach: Duration,
) -> Option<&music::Comment> {
    let within = |at: Duration| at <= position && position - at < reach;
    let mut timed = timed(comments).into_iter().rev();
    timed.find(|comment| comment.at.is_some_and(within))
}

/// What the run `run` of `timed` pops up: its first few.
fn first_of<'a>(
    timed: &[&'a music::Comment],
    runs: &[usize],
    run: usize,
) -> Vec<&'a music::Comment> {
    let end = runs.get(run + 1).copied().unwrap_or(timed.len());
    timed[runs[run]..end].iter().take(SHOWN).copied().collect()
}

/// The replies shown of `thread`: none while it is hidden.
fn shown(thread: Option<&Thread>) -> &[music::Comment] {
    thread.filter(|t| t.open).map_or(&[], |t| &t.replies)
}

/// How many replies `comment` has, as far as anyone can tell yet.
fn total(comment: &music::Comment, thread: Option<&Thread>) -> usize {
    let read = thread.map_or(0, |t| t.replies.len());
    comment.reply_count.max(read)
}

/// The page read from `feed`, and the feed for the rest after it.
pub async fn read(feed: CommentFeed) -> Read {
    match feed.next().await {
        Some(Ok(comments)) => Read::Page(comments, feed),
        Some(Err(error)) => {
            tracing::info!(%error, "comments not read");
            Read::Failed
        }
        None => Read::End,
    }
}

/// The pane, centred over `area`, `now` being the time in seconds since
/// the Unix epoch the comments' ages are counted to.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    keymap: &Keymap,
    pane: &mut Pane,
    now: i64,
) {
    let modal = centred(area, WIDTH, area.height.saturating_sub(2));
    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(" Comments ")
        .border_style(palette.rule());
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let spots = pane.spots();
    let (comments, next, threads) = match &pane.state {
        State::Ready {
            comments,
            next,
            threads,
        } if !comments.is_empty() => (comments, next, threads),
        _ => {
            let said = Paragraph::new(keymap.fill(said(pane)))
                .style(palette.subtitle())
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true });
            frame.render_widget(said, inner);
            return;
        }
    };
    let drawn = Drawn {
        cursor: pane.cursor,
        unfolded: &pane.unfolded,
        width: inner.width,
        now,
        palette,
    };
    let cursor = spots.iter().position(|spot| *spot == pane.cursor);
    let cursor = cursor.unwrap_or_default();
    let more = !matches!(next, Next::End);
    // Said under the last comment, and in view with it.
    let footer = u16::from(more && cursor + 1 == spots.len());
    let room = Rect {
        height: inner.height.saturating_sub(footer),
        ..inner
    };
    let piece = |at| piece_at(&spots, at, comments, threads, &drawn);
    let (top, pieces) = in_view(spots.len(), cursor, pane.top, room, piece);
    // Taller than the pane, the one picked is the first in view.
    let height = pieces[0].height(room.width);
    pane.top = top;
    pane.over = height.saturating_sub(usize::from(room.height));
    pane.within = pane.within.min(pane.over);
    let mut above = pane.within;
    let mut y = inner.y;
    for piece in pieces {
        let skip = std::mem::take(&mut above);
        let height = piece.height(room.width).saturating_sub(skip);
        let left = inner.bottom().saturating_sub(y);
        let area = Rect {
            x: inner.x + piece.indent,
            y,
            width: inner.width.saturating_sub(piece.indent),
            height: u16::try_from(height).unwrap_or(u16::MAX).min(left),
        };
        // What it says stops at its rows, cut or not; the rest is under.
        let rows = piece.rows.saturating_sub(skip);
        let rows = u16::try_from(rows).unwrap_or(u16::MAX);
        let said = Rect {
            height: area.height.min(rows),
            ..area
        };
        let under = Rect {
            y: said.bottom(),
            height: area.height - said.height,
            ..area
        };
        let past = |lines, rows: usize| {
            let rows = u16::try_from(rows).unwrap_or(u16::MAX);
            wrapped(lines).scroll((rows, 0))
        };
        frame.render_widget(past(piece.said, skip), said);
        let skip = skip.saturating_sub(piece.rows);
        frame.render_widget(past(piece.under, skip), under);
        y += area.height;
    }
    if more && y < inner.bottom() {
        let footer = Line::styled("Loading more comments…", palette.subtitle());
        frame.render_widget(
            footer,
            Rect {
                y,
                height: 1,
                ..inner
            },
        );
    }
    draw_pops(frame, inner, palette, &pane.pops);
}

/// The comments that popped up, over the foot of the list, the newest
/// lowest: that one whatever the pane, where it fits, and those before it
/// as far up as the lowest `REACH`th of the pane.
fn draw_pops(frame: &mut Frame, area: Rect, palette: &Palette, pops: &[Pop]) {
    let reach = area.bottom() - area.height / REACH;
    let mut bottom = area.bottom();
    for (before, pop) in pops.iter().rev().enumerate() {
        let mut lines = vec![head(&pop.comment, palette)];
        lines.extend(body(&pop.comment));
        let shown = wrapped(lines.clone()).line_count(area.width.saturating_sub(2));
        let height = u16::try_from(shown.min(1 + POP_LINES) + 2).unwrap_or(u16::MAX);
        let highest = match before {
            0 => area.y,
            _ => reach,
        };
        let Some(top) = bottom.checked_sub(height).filter(|top| *top >= highest) else {
            break;
        };
        let card = Rect {
            y: top,
            height,
            ..area
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(palette.rule());
        frame.render_widget(Clear, card);
        frame.render_widget(wrapped(lines).block(block), card);
        bottom = top;
    }
}

/// A comment or a reply as drawn: how far in, who wrote it and what it
/// says on the `rows` that show of it, and what stands under.
struct Piece {
    indent: u16,
    said: Vec<Line<'static>>,
    rows: usize,
    under: Vec<Line<'static>>,
}

impl Piece {
    fn height(&self, width: u16) -> usize {
        let width = width.saturating_sub(self.indent);
        self.rows + wrapped(self.under.clone()).line_count(width)
    }
}

/// How the comments are drawn: where the cursor is, which are read in
/// full, how wide the pane is, and the time their ages are counted to.
struct Drawn<'a> {
    cursor: Spot,
    unfolded: &'a HashSet<String>,
    width: u16,
    now: i64,
    palette: &'a Palette,
}

/// The pieces in view, of the `count` that `piece` lays out by their place,
/// and the place of the first: the last one, `top`, unless the cursor went
/// above it, or so far below that those from it to the cursor no longer fit
/// `area`. The others are not laid out: thousands may have been read.
fn in_view(
    count: usize,
    cursor: usize,
    top: usize,
    area: Rect,
    piece: impl Fn(usize) -> Piece,
) -> (usize, VecDeque<Piece>) {
    let height = usize::from(area.height);
    let mut pieces = VecDeque::from([piece(cursor)]);
    let (mut first, mut rows) = (cursor, pieces[0].height(area.width));
    while first > top {
        let above = piece(first - 1);
        let taller = rows + above.height(area.width);
        if taller > height {
            break;
        }
        pieces.push_front(above);
        (first, rows) = (first - 1, taller);
    }
    while rows < height && first + pieces.len() < count {
        let below = piece(first + pieces.len());
        rows += below.height(area.width);
        pieces.push_back(below);
    }
    (first, pieces)
}

/// The comment or reply at `at` of `spots`; under the last of a comment's,
/// the line that tells of its replies, and a blank line.
fn piece_at(
    spots: &[Spot],
    at: usize,
    comments: &[music::Comment],
    threads: &HashMap<String, Thread>,
    drawn: &Drawn,
) -> Piece {
    let spot = spots[at];
    let comment = &comments[spot.comment];
    let thread = threads.get(&comment.id);
    let (said, indent) = match spot.reply {
        None => (comment, 0),
        Some(reply) => (&shown(thread)[reply], INDENT),
    };
    let mut piece = piece(said, spot, indent, drawn);
    let next = spots.get(at + 1);
    if next.is_none_or(|next| next.comment != spot.comment) {
        if let Some(said) = threaded(comment, thread) {
            let under = " ".repeat(usize::from(INDENT - indent));
            let said = Line::styled(format!("{under}{said}"), drawn.palette.subtitle());
            piece.under.push(said);
        }
        piece.under.push(Line::default());
    }
    piece
}

/// One comment or reply: who wrote it, the cursor on it or not, and what
/// they wrote, cut at `FOLD` rows of the pane until it is read in full;
/// under it, the way to the rest or back, how long ago and how liked.
fn piece(comment: &music::Comment, at: Spot, indent: u16, drawn: &Drawn) -> Piece {
    let palette = drawn.palette;
    let head = head(comment, palette);
    let head = match at == drawn.cursor {
        true => head.style(palette.row_focused()),
        false => head,
    };
    let width = drawn.width.saturating_sub(indent);
    let named = wrapped(vec![head.clone()]).line_count(width);
    let mut said = vec![head];
    said.extend(body(comment));
    let whole = wrapped(said.clone()).line_count(width);
    let open = drawn.unfolded.contains(&comment.id);
    let long = whole > named + FOLD;
    let rows = match long && !open {
        true => named + FOLD,
        false => whole,
    };
    let way = long.then_some(match open {
        true => "Show less",
        false => "… Read more",
    });
    let mut under: Vec<Line> = Vec::new();
    under.extend(way.map(|way| Line::styled(way, palette.subtitle())));
    under.extend(notes(comment, drawn.now).map(|notes| Line::styled(notes, palette.subtitle())));
    Piece {
        indent,
        said,
        rows,
        under,
    }
}

/// The line under a comment's replies, in Sonora's words: how many there
/// are, or, shown, that they can be hidden, and that more can be read or
/// are on their way; and, as Sonora does not say, that they could not be
/// read. None for a comment nobody answered.
fn threaded(comment: &music::Comment, thread: Option<&Thread>) -> Option<String> {
    let count = total(comment, thread);
    if count == 0 {
        return None;
    }
    let Some(thread) = thread.filter(|t| t.open) else {
        return Some(replies(count));
    };
    let reading = matches!(thread.next, Some(Next::Reading));
    // Shown, they were asked for where there is a thread to read.
    let failed = thread.next.is_none() && comment.thread.is_some();
    let said = [
        Some("Hide replies"),
        thread.more(comment).then_some("More replies"),
        reading.then_some("Loading replies…"),
        failed.then_some("Could not load the replies"),
    ];
    Some(said.into_iter().flatten().collect::<Vec<_>>().join(" · "))
}

fn wrapped(lines: Vec<Line>) -> Paragraph {
    Paragraph::new(lines).wrap(Wrap { trim: false })
}

/// What the pane says in place of comments, in Sonora's words, and how
/// those that could not be read are asked for again: not those of a song
/// chosen from its page, which the pane lets go of as it shuts.
fn said(pane: &Pane) -> &'static str {
    match pane.state {
        State::Idle => "Play something to read what listeners say about it",
        State::Unsupported => "This song's service keeps no comments",
        State::Loading => "Loading comments…",
        State::Failed if pane.chosen.is_some() => "Could not load the comments",
        State::Failed => "Could not load the comments. {W} twice asks again.",
        State::Ready { .. } => "Nobody has commented on this song yet",
    }
}

/// How long ago a comment was left and how liked, where anything is said.
pub(super) fn notes(comment: &music::Comment, now: i64) -> Option<String> {
    let notes: Vec<String> = [
        age(comment.posted, now),
        comment.likes.filter(|n| *n > 0).map(likes),
        comment
            .artist_liked
            .as_ref()
            .map(|a| format!("Liked by {}", a.name)),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!notes.is_empty()).then(|| notes.join(" · "))
}

/// Who wrote a comment, the artist's own marked, and the moment of the
/// song it was left at.
fn head(comment: &music::Comment, palette: &Palette) -> Line<'static> {
    let mut head = vec![Span::styled(comment.author.name.clone(), palette.title())];
    if comment.by_artist {
        head.push(Span::raw(" · "));
        head.push(Span::styled("Artist", palette.accent_text()));
    }
    if let Some(at) = comment.at {
        head.push(Span::raw(format!(" at {}", format_time(at))));
    }
    Line::from(head)
}

/// What a comment says, a line to each of its own.
fn body(comment: &music::Comment) -> impl Iterator<Item = Line<'static>> + '_ {
    comment.body.lines().map(|line| Line::raw(line.to_owned()))
}

/// How long before `now` a comment was `posted`, as Sonora puts it, both
/// in seconds since the Unix epoch: nothing where the service gave no date.
/// Sonora's units of age, in minutes, the largest first: a year of 365
/// days, a month of 30.
const UNITS: [(i64, &str); 6] = [
    (365 * 1440, "year"),
    (30 * 1440, "month"),
    (7 * 1440, "week"),
    (1440, "day"),
    (60, "hour"),
    (1, "minute"),
];

pub(super) fn age(posted: Option<i64>, now: i64) -> Option<String> {
    // A date ahead of the clock is no minute ago, and said as just now.
    let minutes = (now - posted?) / 60;
    let Some((count, unit)) = UNITS
        .iter()
        .find(|(size, _)| minutes >= *size)
        .map(|(size, unit)| (minutes / size, *unit))
    else {
        return Some("Just now".to_owned());
    };
    Some(match (count, unit) {
        (1, "hour") => "An hour ago".to_owned(),
        (1, _) => format!("A {unit} ago"),
        _ => format!("{count} {unit}s ago"),
    })
}

fn likes(count: u64) -> String {
    match count {
        1 => "1 like".to_owned(),
        _ => format!("{} likes", short(count)),
    }
}

fn replies(count: usize) -> String {
    match count {
        1 => "1 reply".to_owned(),
        _ => format!("{count} replies"),
    }
}

/// A count as Sonora shortens it: in full under a thousand, else in
/// thousands or millions, with a tenth under ten of them, as in 2.7K.
pub(super) fn short(count: u64) -> String {
    let tenths = |unit: u64| {
        let scaled = count * 10 / unit;
        match scaled.is_multiple_of(10) || scaled >= 100 {
            true => (scaled / 10).to_string(),
            false => format!("{}.{}", scaled / 10, scaled % 10),
        }
    };
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{}K", tenths(1_000)),
        _ => format!("{}M", tenths(1_000_000)),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        age, in_view, piece_at, render, short, Drawn, Duration, Instant, Next, Pane, Rect, Spot,
        State, LINGER,
    };
    use crate::shell::geometry;
    use crate::shell::theme::Palette;

    /// A pane holding comments left at `moments`, in seconds, each named
    /// by its moment, with playback seen last at `from`.
    fn pane_at(moments: &[f64], from: f64) -> Pane {
        let comments = moments.iter().map(|at| music::Comment {
            id: at.to_string(),
            at: Some(Duration::from_secs_f64(*at)),
            ..Default::default()
        });
        let mut pane = Pane {
            state: State::ready(comments.collect(), Next::End),
            ..Default::default()
        };
        pane.passed(Duration::from_secs_f64(from), Instant::now());
        pane
    }

    /// Playback reported at `position`, in seconds, and the comments up.
    fn played(pane: &mut Pane, position: f64, now: Instant) -> Vec<String> {
        pane.passed(Duration::from_secs_f64(position), now);
        pane.pops.iter().map(|pop| pop.comment.id.clone()).collect()
    }

    #[test]
    fn a_song_chosen_from_its_page_is_shown_until_it_plays_or_the_pane_shuts() {
        let song = |id: u64| {
            let mut song = crate::domain::Track::sample("Song", "Singer", Duration::ZERO);
            song.id = crate::domain::TrackId::from(id);
            song
        };
        let (chosen, playing, third, now) = (song(1), song(2), song(3), Instant::now());
        let of = |pane: &Pane, playing| pane.song(Some(playing)).map(|song| song.id.clone());
        let mut pane = Pane::default();
        pane.choose(chosen.clone());
        pane.toggle();
        pane.follow(Some(&playing.id));
        assert_eq!(of(&pane, &playing), Some(chosen.id.clone()));
        let ask = pane.wanted(Some(&chosen.id), true).expect("a first read");
        assert_eq!(ask.id, chosen.id);
        let comments = vec![music::Comment {
            id: "2".into(),
            at: Some(Duration::from_secs(2)),
            ..Default::default()
        }];
        pane.state = State::ready(comments, Next::End);
        // What plays is another song: it passes none of these, and a
        // comment's moment is none of it.
        pane.passed(Duration::from_millis(1500), now);
        assert!(played(&mut pane, 2.5, now).is_empty());
        assert_eq!(pane.moment(Some(&playing.id)), None);
        // Another song starting leaves the pane on the chosen one.
        pane.follow(Some(&third.id));
        assert_eq!(pane.round, ask.round);
        assert_eq!(of(&pane, &third), Some(chosen.id.clone()));
        // Once it plays it is the song playing: what was read of it
        // stays, and playback passes its comments.
        pane.follow(Some(&chosen.id));
        assert_eq!(pane.round, ask.round);
        assert_eq!(of(&pane, &playing), Some(playing.id.clone()));
        assert_eq!(pane.moment(Some(&chosen.id)), Some(Duration::from_secs(2)));
        pane.passed(Duration::from_millis(1500), now);
        assert_eq!(played(&mut pane, 2.5, now), ["2"]);
        // Chosen again and the pane shut, it is let go, and what was
        // read of it forgotten once another plays.
        pane.choose(chosen.clone());
        pane.toggle();
        assert_eq!(of(&pane, &playing), Some(playing.id.clone()));
        pane.follow(Some(&playing.id));
        assert_eq!(pane.round, ask.round + 1);
    }

    #[test]
    fn a_step_as_long_as_a_jump_is_playback_and_passes_the_comment_it_lands_on() {
        let now = Instant::now();
        let mut pane = pane_at(&[2.0], 0.5);
        assert_eq!(played(&mut pane, 2.0, now), ["2"]);
        // As far back is the position settling, and takes nothing down.
        assert_eq!(played(&mut pane, 0.5, now), ["2"]);
    }

    #[test]
    fn a_comment_where_playback_was_last_seen_is_not_passed_again() {
        let now = Instant::now();
        let mut pane = pane_at(&[2.0], 2.0);
        assert_eq!(played(&mut pane, 3.0, now), Vec::<String>::new());
    }

    #[test]
    fn a_comment_two_seconds_after_a_run_s_first_starts_the_next_run() {
        let now = Instant::now();
        let mut pane = pane_at(&[1.0, 1.1, 1.2, 3.0], 0.5);
        assert_eq!(played(&mut pane, 1.5, now), ["1", "1.1", "1.2"]);
        assert_eq!(played(&mut pane, 2.5, now), ["1", "1.1", "1.2"]);
        assert_eq!(played(&mut pane, 3.0, now), ["1.1", "1.2", "3"]);
    }

    #[test]
    fn a_comment_is_taken_down_once_it_has_been_up_five_seconds() {
        let now = Instant::now();
        let mut pane = pane_at(&[2.0], 0.5);
        assert_eq!(played(&mut pane, 2.0, now), ["2"]);
        pane.expire(now + LINGER - Duration::from_millis(1));
        assert_eq!(pane.pops.len(), 1, "up a moment less");
        pane.expire(now + LINGER);
        assert!(pane.pops.is_empty(), "taken down");
    }

    /// A pane holding five thousand comments of one line, each three rows
    /// with the blank one under it.
    fn many() -> Pane {
        let comments = (0..5_000).map(|n| music::Comment {
            id: n.to_string(),
            author: music::Contributor {
                name: format!("Listener {n}."),
                ..Default::default()
            },
            body: "Hello".to_owned(),
            ..Default::default()
        });
        Pane {
            state: State::ready(comments.collect(), Next::End),
            ..Default::default()
        }
    }

    #[test]
    fn only_the_comments_in_view_are_laid_out_however_many_were_read() {
        let pane = many();
        let State::Ready {
            comments, threads, ..
        } = &pane.state
        else {
            panic!("comments");
        };
        let spots = pane.spots();
        let drawn = Drawn {
            cursor: spots[4_990],
            unfolded: &pane.unfolded,
            width: 70,
            now: 0,
            palette: &Palette::default(),
        };
        let laid = std::cell::Cell::new(0);
        let piece = |at| {
            laid.set(laid.get() + 1);
            piece_at(&spots, at, comments, threads, &drawn)
        };
        let area = Rect::new(0, 0, 70, 20);
        let (top, pieces) = in_view(spots.len(), 4_990, 4_985, area, piece);
        assert_eq!((laid.get(), top, pieces.len()), (7, 4_985, 7));
    }

    #[test]
    fn the_comment_picked_is_in_view_wherever_it_stands_among_many() {
        let mut pane = many();
        for comment in [0, 2_500, 4_999, 2_499, 0] {
            pane.cursor = Spot {
                comment,
                reply: None,
            };
            let mut lit = None;
            let screen = geometry::draw(80, 24, |frame, area, palette| {
                lit = Some(palette.selection);
                render(frame, area, palette, &Default::default(), &mut pane, 0);
            });
            let name = geometry::find(&screen, &format!("Listener {comment}."));
            let at = name.map(|name| screen[(name.start, name.row)].bg);
            assert_eq!(at, lit, "{}", geometry::text(&screen));
        }
    }

    #[test]
    fn a_comment_s_age_is_said_as_sonora_says_it() {
        let now = 2_000_000_000;
        let (minute, hour, day) = (60, 3600, 86_400);
        let said = |ago: i64| age(Some(now - ago), now).unwrap_or_default();
        let ages = [
            (-100, "Just now"),
            (59, "Just now"),
            (minute, "A minute ago"),
            (59 * minute, "59 minutes ago"),
            (hour, "An hour ago"),
            (23 * hour, "23 hours ago"),
            (day, "A day ago"),
            (6 * day, "6 days ago"),
            (7 * day, "A week ago"),
            (29 * day, "4 weeks ago"),
            (30 * day, "A month ago"),
            (364 * day, "12 months ago"),
            (365 * day, "A year ago"),
            (800 * day, "2 years ago"),
        ];
        for (ago, words) in ages {
            assert_eq!(said(ago), words, "{ago} seconds ago");
        }
        assert_eq!(age(None, now), None, "a service that gave no date");
    }

    #[test]
    fn counts_are_shortened_as_sonora_shortens_them() {
        let counts = [
            (0, "0"),
            (999, "999"),
            (1_000, "1K"),
            (1_234, "1.2K"),
            (9_999, "9.9K"),
            (12_345, "12K"),
            (999_999, "999K"),
            (1_000_000, "1M"),
            (2_750_000, "2.7M"),
            (25_000_000, "25M"),
        ];
        for (count, said) in counts {
            assert_eq!(short(count), said);
        }
    }
}
