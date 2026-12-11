//! The comments pane: what listeners wrote about the song playing, over
//! the main pane, on `W`, where the service keeps comments, as YouTube
//! Music does.
//!
//! As Sonora's Comments panel reads them: a page at a time as the cursor
//! nears the end of what is in hand, and forgotten when the song changes.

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
    /// The comment picked, and the first one in view.
    cursor: usize,
    top: usize,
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
    },
}

/// What is left to read of the comments.
#[derive(Debug)]
enum Next {
    Waiting(CommentFeed),
    Reading,
    End,
}

/// A read the pane wants: the first page of the comments on `id`, or,
/// with `feed`, the next one.
#[derive(Debug, Clone)]
pub struct Ask {
    pub round: u64,
    pub id: TrackId,
    pub feed: Option<CommentFeed>,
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
        };
        if self.of.as_ref() != Some(id) {
            self.of = Some(id.clone());
            self.state = match offering {
                true => State::Loading,
                false => State::Unsupported,
            };
            return offering.then(|| ask(None));
        }
        let State::Ready { comments, next } = &mut self.state else {
            return None;
        };
        let Next::Waiting(feed) = next else {
            return None;
        };
        if self.cursor + AHEAD < comments.len() {
            return None;
        }
        let ask = ask(Some(feed.clone()));
        *next = Next::Reading;
        Some(ask)
    }

    /// Keep what a read for round `round` brought back.
    pub fn arrived(&mut self, round: u64, read: Read) {
        if round != self.round {
            return;
        }
        match (&mut self.state, read) {
            (State::Loading, Read::Failed) => self.state = State::Failed,
            (State::Loading, Read::End) => {
                let (comments, next) = (Vec::new(), Next::End);
                self.state = State::Ready { comments, next };
            }
            (State::Loading, Read::Page(comments, feed)) => {
                let next = Next::Waiting(feed);
                self.state = State::Ready { comments, next };
            }
            (State::Ready { comments, next }, Read::Page(more, feed)) => {
                comments.extend(more);
                *next = Next::Waiting(feed);
            }
            (State::Ready { next, .. }, Read::End | Read::Failed) => *next = Next::End,
            _ => {}
        }
    }

    /// The cursor one comment down, or up.
    pub fn step(&mut self, down: bool) {
        let held = match &self.state {
            State::Ready { comments, .. } => comments.len(),
            _ => 0,
        };
        self.cursor = match down {
            true => (self.cursor + 1).min(held.saturating_sub(1)),
            false => self.cursor.saturating_sub(1),
        };
    }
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

    let (comments, next) = match &pane.state {
        State::Ready { comments, next } if !comments.is_empty() => (comments, next),
        state => {
            let said = Paragraph::new(said(state))
                .style(palette.subtitle())
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true });
            frame.render_widget(said, inner);
            return;
        }
    };
    let rows: Vec<Vec<Line>> = comments
        .iter()
        .enumerate()
        .map(|(at, comment)| row(comment, at == pane.cursor, now, palette))
        .collect();
    let mut heights: Vec<usize> = rows
        .iter()
        .map(|row| wrapped(row.clone()).line_count(inner.width))
        .collect();
    let more = !matches!(next, Next::End);
    // Said under the last comment, and in view with it.
    if let Some(last) = heights.last_mut().filter(|_| more) {
        *last += 1;
    }
    pane.top = top(&heights, pane.cursor, pane.top, inner.height.into());
    let mut lines: Vec<Line> = rows.into_iter().skip(pane.top).flatten().collect();
    if more {
        lines.push(Line::styled("Loading more comments…", palette.subtitle()));
    }
    frame.render_widget(wrapped(lines), inner);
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

/// One comment: who wrote it, the cursor on it or not, then what they
/// wrote, how long ago and how liked, its replies, and a blank line.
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
    if comment.reply_count > 0 {
        lines.push(Line::styled(
            replies(comment.reply_count),
            palette.subtitle(),
        ));
    }
    lines.push(Line::default());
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
