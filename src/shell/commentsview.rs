//! The comments pane: what listeners wrote about the song playing, over
//! the main pane, on `W`, where the service keeps comments, as YouTube
//! Music does.
//!
//! As Sonora's Comments panel reads them: a page at a time as the cursor
//! nears the end of what is in hand, and forgotten when the song changes.
//! The replies to a comment are read the first time they are shown, under
//! it, and kept while they are hidden.

use std::collections::HashMap;

use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use super::layout::centred;
use super::nowplaying::format_time;
use super::theme::Palette;
use crate::catalogue::CommentFeed;
use crate::domain::TrackId;

/// How near the end of the comments in hand the cursor comes before the
/// next page is read: Sonora's twenty rows.
const AHEAD: usize = 20;

/// The pane's width, the lyrics pane's.
const WIDTH: u16 = 72;

/// How far in the replies sit, under the text of the comment they answer.
const INDENT: u16 = 4;

#[derive(Debug, Default)]
pub struct Pane {
    pub open: bool,
    /// Counts the songs the pane was emptied for, so a page read for one
    /// is never taken for the next one's, the same played again after
    /// another included.
    round: u64,
    /// The song the comments are about.
    of: Option<TrackId>,
    state: State,
    /// The comment or reply picked, and the first one in view, counted in
    /// the order they are drawn.
    cursor: Spot,
    top: usize,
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
    fn ready(comments: Vec<music::Comment>, next: Next) -> Self {
        let threads = HashMap::new();
        Self::Ready {
            comments,
            next,
            threads,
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
    }

    /// The song `playing` started: what was read about another one is
    /// forgotten, as in Sonora, and kept for the same one started again,
    /// as the engine does when the sound goes to another output.
    pub fn follow(&mut self, playing: Option<&TrackId>) {
        if self.of.as_ref() != playing {
            self.forget();
        }
    }

    fn forget(&mut self) {
        *self = Self {
            open: self.open,
            round: self.round + 1,
            ..Self::default()
        };
    }

    /// What is to be read, the pane open on the song `playing`, from a
    /// service `offering` comments or not: the first page of a song it
    /// holds nothing of, the next once the cursor nears the end, or
    /// nothing. A station's songs change under one id: none is read about.
    pub fn wanted(&mut self, playing: Option<&TrackId>, offering: bool) -> Option<Ask> {
        let id = playing.filter(|_| self.open)?;
        if crate::catalogue::Session::is_station(id) {
            return None;
        }
        let ask = |feed| Ask {
            round: self.round,
            id: id.clone(),
            feed,
            replies: None,
        };
        if self.of.as_ref() != Some(id) {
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
        self.cursor.reply = None;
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
            (State::Ready { comments, next, .. }, Read::Page(more, feed)) => {
                comments.extend(more);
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
    pub fn moment(&self, playing: Option<&TrackId>) -> Option<std::time::Duration> {
        let of = self.of.as_ref().filter(|of| Some(*of) == playing);
        of.and(self.picked())?.at
    }

    /// The comment or reply picked.
    fn picked(&self) -> Option<&music::Comment> {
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

    /// The cursor one comment or reply down, or up.
    pub fn step(&mut self, down: bool) {
        let spots = self.spots();
        let at = spots.iter().position(|spot| *spot == self.cursor);
        let at = at.unwrap_or_default();
        let to = match down {
            true => (at + 1).min(spots.len().saturating_sub(1)),
            false => at.saturating_sub(1),
        };
        self.cursor = spots.get(to).copied().unwrap_or_default();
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
pub fn render(frame: &mut Frame, area: Rect, palette: &Palette, pane: &mut Pane, now: i64) {
    let modal = centred(area, WIDTH, area.height.saturating_sub(2));
    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(" Comments ")
        .border_style(palette.rule());
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let (comments, next, threads) = match &pane.state {
        State::Ready {
            comments,
            next,
            threads,
        } if !comments.is_empty() => (comments, next, threads),
        state => {
            let said = Paragraph::new(said(state))
                .style(palette.subtitle())
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true });
            frame.render_widget(said, inner);
            return;
        }
    };
    let pieces = pieces(comments, threads, pane.cursor, now, palette);
    let cursor = pieces.iter().position(|piece| piece.at == pane.cursor);
    let heights: Vec<usize> = pieces
        .iter()
        .map(|piece| piece.height(inner.width))
        .collect();
    let more = !matches!(next, Next::End);
    // Said under the last comment, and in view with it.
    let mut room = heights.clone();
    if let Some(last) = room.last_mut().filter(|_| more) {
        *last += 1;
    }
    let cursor = cursor.unwrap_or_default();
    pane.top = top(&room, cursor, pane.top, inner.height.into());
    let mut y = inner.y;
    for (piece, height) in pieces.into_iter().zip(heights).skip(pane.top) {
        let left = inner.bottom().saturating_sub(y);
        let area = Rect {
            x: inner.x + piece.indent,
            y,
            width: inner.width.saturating_sub(piece.indent),
            height: u16::try_from(height).unwrap_or(u16::MAX).min(left),
        };
        frame.render_widget(wrapped(piece.lines), area);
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
}

/// A comment or a reply as drawn: which, how far in, and its lines.
struct Piece {
    at: Spot,
    indent: u16,
    lines: Vec<Line<'static>>,
}

impl Piece {
    fn height(&self, width: u16) -> usize {
        let width = width.saturating_sub(self.indent);
        wrapped(self.lines.clone()).line_count(width)
    }
}

/// The comments, each with the replies shown under it, the line that
/// tells of them, and a blank line.
fn pieces(
    comments: &[music::Comment],
    threads: &HashMap<String, Thread>,
    cursor: Spot,
    now: i64,
    palette: &Palette,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for (at, comment) in comments.iter().enumerate() {
        let thread = threads.get(&comment.id);
        let replies = shown(thread).iter().enumerate();
        let replies = replies.map(|(reply, said)| (Some(reply), said, INDENT));
        for (reply, said, indent) in [(None, comment, 0)].into_iter().chain(replies) {
            let at = Spot { comment: at, reply };
            let lines = row(said, at == cursor, now, palette);
            pieces.push(Piece { at, indent, lines });
        }
        let Some(last) = pieces.last_mut() else {
            continue;
        };
        if let Some(said) = threaded(comment, thread) {
            let under = " ".repeat(usize::from(INDENT - last.indent));
            let said = Line::styled(format!("{under}{said}"), palette.subtitle());
            last.lines.push(said);
        }
        last.lines.push(Line::default());
    }
    pieces
}

/// The line under a comment's replies, in Sonora's words: how many there
/// are, or, shown, that they can be hidden, and that more can be read or
/// are on their way. None for a comment nobody answered.
fn threaded(comment: &music::Comment, thread: Option<&Thread>) -> Option<String> {
    let count = total(comment, thread);
    if count == 0 {
        return None;
    }
    let Some(thread) = thread.filter(|t| t.open) else {
        return Some(replies(count));
    };
    let reading = matches!(thread.next, Some(Next::Reading));
    let said = [
        Some("Hide replies"),
        thread.more(comment).then_some("More replies"),
        reading.then_some("Loading replies…"),
    ];
    Some(said.into_iter().flatten().collect::<Vec<_>>().join(" · "))
}

fn wrapped(lines: Vec<Line>) -> Paragraph {
    Paragraph::new(lines).wrap(Wrap { trim: false })
}

/// What the pane says in place of comments, in Sonora's words.
fn said(state: &State) -> &'static str {
    match state {
        State::Idle => "Play something to read what listeners say about it",
        State::Unsupported => "This song's service keeps no comments",
        State::Loading => "Loading comments…",
        State::Failed => "Could not load the comments",
        State::Ready { .. } => "Nobody has commented on this song yet",
    }
}

/// The first comment in view: the last one, `top`, unless the cursor went
/// above it, or so far below that the comments from it to the cursor no
/// longer fit `height` rows, `heights` being each comment's.
fn top(heights: &[usize], cursor: usize, top: usize, height: usize) -> usize {
    let mut top = top.min(cursor);
    while top < cursor && heights[top..=cursor].iter().sum::<usize>() > height {
        top += 1;
    }
    top
}

/// One comment or reply: who wrote it, the cursor on it or not, then what
/// they wrote, and how long ago and how liked.
fn row(comment: &music::Comment, picked: bool, now: i64, palette: &Palette) -> Vec<Line<'static>> {
    let mut head = vec![Span::styled(comment.author.name.clone(), palette.title())];
    if comment.by_artist {
        head.push(Span::raw(" · "));
        head.push(Span::styled("Artist", palette.accent_text()));
    }
    if let Some(at) = comment.at {
        head.push(Span::raw(format!(" at {}", format_time(at))));
    }
    let head = Line::from(head);
    let mut lines = vec![match picked {
        true => head.style(palette.row_focused()),
        false => head,
    }];
    lines.extend(comment.body.lines().map(|line| Line::raw(line.to_owned())));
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
    if !notes.is_empty() {
        lines.push(Line::styled(notes.join(" · "), palette.subtitle()));
    }
    lines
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

fn age(posted: Option<i64>, now: i64) -> Option<String> {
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
fn short(count: u64) -> String {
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
    use super::{age, short};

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
