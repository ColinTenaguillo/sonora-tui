//! The lyrics pane: what the track says, over the main pane, on `L`, or
//! within Zen.
//!
//! Synced lyrics follow the position, the line being sung in the middle
//! and lit, or the dots of the break it waits out; plain ones are a page to
//! scroll. Found through sonora's lyrics providers, ranked by its own rules,
//! and kept per track for the session.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use lyrics::romanize::{Reading, Romanizer, Scripts};
use lyrics::Preference;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use super::keymap::Keymap;
use super::layout::centred;
use super::theme::Palette;
use crate::domain::{Track, TrackId};

/// What the search turned up for a track.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Searching,
    Nothing,
    /// Nothing, while a source did not answer: a server down, the network
    /// gone. Asked again when the pane opens again, not on every event,
    /// where a source that stays down would be asked in a loop.
    Unanswered,
    Instrumental,
    /// The words, and the lines under them that say where they came from.
    Sheet {
        lyrics: music::Lyrics,
        credit: Vec<String>,
    },
}

/// The pane's state: open or not, and what it holds for each track asked.
#[derive(Debug, Default)]
pub struct Pane {
    pub open: bool,
    /// By `key`, which is the track's id but for a station's songs, for
    /// the session: a track played twice is not searched twice, and
    /// skipping back lands on lyrics already in hand.
    pub found: HashMap<TrackId, Found>,
    /// Rows of the sheet above the pane, as last drawn. Synced lyrics
    /// follow the music until the user scrolls; a new track starts
    /// following again.
    pub scroll: usize,
    pub following: bool,
}

impl Pane {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.found.retain(|_, found| *found != Found::Unanswered);
        }
        self.scroll = 0;
        self.following = true;
    }

    /// Whether the words kept under `id`, a `key`, still need a search:
    /// nothing held, or a search held that never answered.
    pub fn wants(&self, id: &TrackId) -> bool {
        !matches!(
            self.found.get(id),
            Some(Found::Nothing | Found::Unanswered | Found::Instrumental | Found::Sheet { .. })
        )
    }

    pub fn scroll_by(&mut self, down: bool) {
        self.following = false;
        if down {
            self.scroll += 1;
        } else {
            self.scroll = self.scroll.saturating_sub(1);
        }
    }

    /// What is held for `track`, under its `key`. A station that names no
    /// song has no words to wait for.
    pub fn held(&self, track: &Track) -> Option<&Found> {
        match unnamed(track) {
            true => Some(&Found::Nothing),
            false => self.found.get(&key(track)),
        }
    }

    /// Keep what a search found for `id`, `on_screen` when the pane shows
    /// that track. What takes the place of something else on screen, a
    /// sheet found later above all, starts from the top, following the
    /// music: the place scrolled to was in what went before.
    pub fn arrived(&mut self, id: TrackId, found: Found, on_screen: bool) {
        if on_screen && self.found.get(&id) != Some(&found) {
            self.restart();
        }
        self.found.insert(id, found);
    }

    /// The row scrolled to by hand, none while following the music: kept
    /// as last drawn, so that the first key starts from what is on screen.
    fn by_hand(&self) -> Option<usize> {
        (!self.following).then_some(self.scroll)
    }

    /// Back to the top, following the music, for the track that starts.
    pub fn restart(&mut self) {
        self.scroll = 0;
        self.following = true;
    }
}

/// Whether `track` is a station that names no song to look up. A station
/// lists no song of its own, so an artist over it means one is on air, and
/// Sonora looks up no other.
pub fn unnamed(track: &Track) -> bool {
    crate::catalogue::Session::is_station(&track.id) && track.artist.is_empty()
}

/// What the words of `track` are asked and kept under: its id, and for the
/// song a station says it plays, the song's artist and name with it. A
/// station's songs change under its one id, and the words are the song's:
/// an answer about the last one is not the next one's, and one played
/// again has its words in hand.
pub fn key(track: &Track) -> TrackId {
    match crate::catalogue::Session::is_station(&track.id) {
        true => TrackId(format!(
            "{}\u{1f}{}\u{1f}{}",
            track.id.0, track.artist, track.title
        )),
        false => track.id.clone(),
    }
}

/// The query sonora's providers take, from what the shell knows of a
/// track. `provider` is the account's slug and `kind` the service's, which
/// lets a provider that is the service itself look the track up by id.
///
/// The song a station says it plays is asked by its name and its artist
/// alone, as Sonora asks it: the album holds the station's name, and
/// neither the id nor a length is the song's. A query that names no track
/// of a service is taken by `search` for such a song.
pub fn query(track: &Track, provider: &'static str, kind: &'static str) -> music::LyricsQuery {
    if crate::catalogue::Session::is_station(&track.id) {
        return music::LyricsQuery {
            title: track.title.clone(),
            artist: track.artist.clone(),
            ..Default::default()
        };
    }
    music::LyricsQuery {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: (!track.album.is_empty()).then(|| track.album.clone()),
        duration: track.duration,
        // A source may list the recording under another name.
        isrc: track.isrc.as_deref().and_then(music::Isrc::read),
        track: Some(music::TrackKey {
            provider,
            kind,
            id: track.id.0.clone(),
        }),
    }
}

/// The providers asked, less the ones that need a signed-in service of
/// their own. Their order here is not the one their sheets are ranked by,
/// which is `SONORA_ORDER`. Kugou, NetEase and Genius, which Sonora asks
/// once they are switched on, are always asked, last in that order, as
/// nothing here switches them. Built once and kept: YouTube Music's
/// guest client keeps the visitor id and tokens its first requests got,
/// and a list made afresh for each track asked for them again.
pub fn providers() -> &'static [Arc<dyn music::LyricsProvider>] {
    static PROVIDERS: std::sync::OnceLock<Vec<Arc<dyn music::LyricsProvider>>> =
        std::sync::OnceLock::new();
    PROVIDERS.get_or_init(|| {
        let http = crate::config::http();
        vec![
            // A file's own tags or the `.lrc` beside it; silent for any
            // other track.
            Arc::new(local::LocalLyrics),
            // Public, and asked signed out, whatever the service.
            Arc::new(youtube::YouTubeLyrics::new()),
            Arc::new(lyric_sources::lrcred::LrcRed::new(http.clone())),
            Arc::new(lyric_sources::unison::Unison::new(http.clone())),
            Arc::new(lyric_sources::lrclib::LrcLib::new(http.clone())),
            Arc::new(lyric_sources::kugou::Kugou::new(http.clone())),
            Arc::new(lyric_sources::netease::NetEase::new(http.clone())),
            Arc::new(lyric_sources::genius::Genius::new(http)),
        ]
    })
}

/// What a track's lyrics are asked of: the signed-in service's own, where
/// it keeps any, then the sources every track is asked.
fn sources(own: Option<Arc<dyn music::LyricsProvider>>) -> Vec<Arc<dyn music::LyricsProvider>> {
    own.into_iter().chain(providers().iter().cloned()).collect()
}

/// Ask the service's own source, if any, and every other at once, and keep
/// the best answer. `show` gets the first synced sheet found while slower
/// sources still answer; the answer given may take its place.
pub async fn search(
    query: music::LyricsQuery,
    own: Option<Arc<dyn music::LyricsProvider>>,
    preferred: Preference,
    show: impl FnMut(Found),
) -> Found {
    search_in(query, sources(own), preferred, show).await
}

/// The lyrics sources in the order a fresh install of Sonora prefers them,
/// by the names their providers give. Sonora keeps it in its settings,
/// which this app does not build on; a source missing from it comes last.
const SONORA_ORDER: [&str; 12] = [
    lyrics::LOCAL,
    "Subsonic",
    "Jellyfin",
    "Plex",
    lyrics::UNISON,
    lyrics::LRC_RED,
    "Spotify",
    "YouTube Music",
    "LrcLib",
    "Kugou",
    "NetEase",
    "Genius",
];

/// How long a source may take before it counts as one that did not answer.
/// Most set no limit of their own on their requests, and what waits for
/// every answer would wait for good on a server that never gives one.
const SOURCE_WAIT: Duration = Duration::from_secs(15);

/// A source that answers by `until` or counts as one that did not, however
/// many times it is asked.
struct InTime {
    source: Arc<dyn music::LyricsProvider>,
    until: tokio::time::Instant,
}

#[async_trait::async_trait]
impl music::LyricsProvider for InTime {
    fn name(&self) -> &'static str {
        self.source.name()
    }

    async fn search(&self, query: &music::LyricsQuery) -> anyhow::Result<Vec<music::LyricsHit>> {
        let answer = tokio::time::timeout_at(self.until, self.source.search(query)).await;
        answer.unwrap_or_else(|_| Err(anyhow::anyhow!("nothing in time")))
    }
}

/// Ask `asked` at once and keep the best answer, by Sonora's ranking: a
/// synced sheet over a plain one, the kind `preferred` over any other
/// synced one; of one kind, the source earlier in its order; then a close
/// match over a loose one.
///
/// The asking is sonora's `gather`: a source with nothing under the names
/// as they are is asked once more by the title without its version and the
/// first artist alone, which is how most list a song.
///
/// As in Sonora, the first synced sheet in goes to `show` at once and
/// stays while the other sources answer; the best is given as soon as no
/// source still to answer could beat it, or once all have. A plain sheet
/// waits for every answer, each for `SOURCE_WAIT` at most.
///
/// A query that names no track of a service is the one `query` makes for
/// the song a station plays, and nothing tells how far into it the stream
/// is. As in Sonora, every answer is then waited for, and the best sheet,
/// a synced one over a plain one and then by the order of the sources, is
/// given with its timing taken off: a page to scroll.
async fn search_in(
    query: music::LyricsQuery,
    asked: Vec<Arc<dyn music::LyricsProvider>>,
    preferred: Preference,
    mut show: impl FnMut(Found),
) -> Found {
    let order = SONORA_ORDER.map(String::from);
    let mut pending: Vec<&'static str> = asked.iter().map(|p| p.name()).collect();
    let until = tokio::time::Instant::now() + SOURCE_WAIT;
    let in_time = |source| Arc::new(InTime { source, until }) as Arc<dyn music::LyricsProvider>;
    let asked: Vec<_> = asked.into_iter().map(in_time).collect();
    let sources = asked.len();
    let (heard, mut answers) = tokio::sync::mpsc::unbounded_channel();
    // A task of its own: it gives the sources up once `answers` is let go.
    let asking = tokio::spawn(logic::lyrics::gather(asked, query.clone(), heard));
    let on_air = query.track.is_none();
    // Every writing system is romanised, whichever the listener reads: the
    // pane picks theirs as it draws, so a setting changed shows on a sheet
    // already found.
    let mut romanizer = Romanizer::new(Scripts::ALL);
    let (mut hits, mut shown) = (Vec::new(), false);
    let mut displayed: Option<music::LyricsHit> = None;
    while let Some((name, found)) = answers.recv().await {
        if let Some(at) = pending.iter().position(|p| Some(*p) == name) {
            pending.swap_remove(at);
        }
        hits.extend(found);
        if on_air {
            continue;
        }
        let best_first = ranked(&query, &hits, &order, preferred, &mut romanizer);
        let Some(on) = display(best_first, &mut displayed) else {
            continue;
        };
        if !logic::lyrics::awaits_better(&query, on, &pending, &order, preferred) {
            return sheet(on);
        }
        if !shown {
            shown = true;
            show(sheet(on));
        }
    }
    if on_air {
        let plain = logic::lyrics::unsynced(&query, hits.clone(), &order, &mut romanizer);
        displayed = plain.into_iter().next();
    }
    // Those that answered, which a source that failed or took too long is
    // not among.
    let answered = asking.await.ok().and_then(Result::ok);
    let unanswered = answered.is_none_or(|answered| answered.len() < sources);
    settled(&query, &hits, displayed, unanswered)
}

/// Keep the best of `ranked` as `displayed`, a synced sheet there giving
/// way to a synced one alone; that one, if synced, is to be shown while
/// the others answer.
fn display(
    ranked: Vec<music::LyricsHit>,
    displayed: &mut Option<music::LyricsHit>,
) -> Option<&music::LyricsHit> {
    let best = ranked.into_iter().next();
    let synced = displayed.as_ref().is_some_and(|hit| hit.lyrics.synced());
    if let Some(best) = best.filter(|best| !synced || best.lyrics.synced()) {
        *displayed = Some(best);
    }
    displayed.as_ref().filter(|hit| hit.lyrics.synced())
}

/// What a search ends on once every source has answered and none gave a
/// synced sheet: the best plain one, or why there is none.
fn settled(
    query: &music::LyricsQuery,
    hits: &[music::LyricsHit],
    displayed: Option<music::LyricsHit>,
    unanswered: bool,
) -> Found {
    match displayed {
        Some(hit) => sheet(&hit),
        None if lyrics::instrumental(query, hits) => Found::Instrumental,
        None if unanswered => Found::Unanswered,
        None => Found::Nothing,
    }
}

/// `hits` best first by Sonora's ranking, a word-timed sheet of a source
/// that may be loose fitted to the lines of the best synced one, and each
/// with its lines romanised.
fn ranked(
    query: &music::LyricsQuery,
    hits: &[music::LyricsHit],
    order: &[String],
    preferred: Preference,
    romanizer: &mut Romanizer,
) -> Vec<music::LyricsHit> {
    logic::lyrics::ordered_with_romanizer(query, hits.to_vec(), order, preferred, romanizer)
}

/// `hit`'s words as the pane shows them, with its credit.
fn sheet(hit: &music::LyricsHit) -> Found {
    Found::Sheet {
        lyrics: hit.lyrics.clone(),
        credit: credit(hit),
    }
}

/// The lines under a sheet, as Sonora writes them: where it came from,
/// with the address a source asks to be linked by (lrc.red and Unison
/// ask it of every app that shows their sheets), who wrote it, and who
/// submitted it to a community source, with their page there.
fn credit(hit: &music::LyricsHit) -> Vec<String> {
    let asked = lyrics::credit(hit.source);
    let from = match (hit.source == lyrics::LOCAL, asked) {
        (true, _) => "Lyrics from the local file".to_owned(),
        (false, Some(asked)) => format!("Lyrics from {}", asked.name),
        (false, None) => format!("Lyrics from {}", hit.source),
    };
    let page = hit.attribution.as_ref().map(|a| a.page.as_str());
    let link = page.or(asked.map(|asked| asked.url));
    let mut lines = vec![match link {
        Some(link) => format!("{from} · {link}"),
        None => from,
    }];
    if !hit.writers.is_empty() {
        lines.push(format!("Written by {}", hit.writers.join(", ")));
    }
    let submitter = hit.attribution.as_ref().and_then(|a| a.submitter.as_ref());
    if let Some(submitter) = submitter {
        lines.push(format!(
            "Submitted by {} · {}",
            submitter.name, submitter.page
        ));
    }
    lines
}

/// How long nothing is sung, before a line or after the last one, for the
/// wait to be a break, as in Sonora.
const BREAK: Duration = Duration::from_secs(5);

/// How long before the line after a break, or the end of the song, its last
/// dot lights.
const LEAD: Duration = Duration::from_millis(500);

/// A break's three dots, lit one by one from `from` to `until`, which are
/// `BREAK` apart or more.
fn dots(from: Duration, until: Duration, at: Duration) -> &'static str {
    const LIT: [&str; 4] = ["· · ·", "● · ·", "● ● ·", "● ● ●"];
    let span = (until - from - LEAD).as_millis();
    let lit = at.saturating_sub(from).as_millis() * 3 / span;
    LIT[lit.min(3) as usize]
}

/// How close to the end of its song a line may be closed to say nothing of
/// when its words end: services round a song's length to the second.
const CLOSED_WITH_SONG: Duration = Duration::from_secs(1);

/// What a synced sheet draws, in turn. A break is one of them, so that the
/// line sung before it is over once it starts. None follows a line the
/// source gives no end for: it may be sung until the next, or until the
/// song ends.
#[derive(Default)]
struct Cue<'a> {
    start: Duration,
    text: &'a str,
    /// The romanisation the listener reads, or the original where they read
    /// that first.
    under: Option<&'a str>,
    voice: music::Voice,
    /// What the backing vocals sing over it.
    backing: &'a [music::LyricsLane],
}

/// When the last voice of a sheet falls silent in a song `total` long,
/// where the sheet says.
fn vocals_end(lines: &[music::LyricsLine], total: Duration) -> Option<Duration> {
    let last = lines.last()?;
    let closed = last.end.filter(|end| *end + CLOSED_WITH_SONG < total);
    // A source that times only where the words start leaves the last open.
    let open = |words: &Option<Vec<music::LyricsWord>>| {
        let mut words = words.iter().flatten().rev();
        let word = words.find(|word| !word.text.trim().is_empty());
        word.is_none_or(|word| word.end <= word.start)
    };
    let left_open = open(&last.words) || last.secondary.iter().any(|lane| open(&lane.words));
    let sung = last.sung_end().filter(|_| !left_open);
    let end = sung.max(closed).filter(|end| *end > last.start)?;
    // An earlier line may outlast it.
    let ends = lines.iter().filter_map(music::LyricsLine::sung_end);
    Some(ends.fold(end, Duration::max))
}

fn cues(
    lines: &[music::LyricsLine],
    total: Duration,
    at: Duration,
    reading: Reading,
) -> Vec<Cue<'_>> {
    let rest = |from: Option<Duration>, until: Duration| {
        let from = from.filter(|from| until.saturating_sub(*from) >= BREAK)?;
        Some(Cue {
            start: from,
            text: dots(from, until, at),
            ..Default::default()
        })
    };
    let mut cues = Vec::with_capacity(lines.len());
    // When the last voice falls silent: a line may outlast the next.
    let mut silent = Some(Duration::ZERO);
    for line in lines {
        cues.extend(rest(silent, line.start));
        let ends = line.sung_end();
        silent = ends.map(|end| end.max(silent.unwrap_or_default()));
        let read = reading.line(line);
        let text = match read.main.text.trim().is_empty() {
            true => "♪",
            false => read.main.text,
        };
        cues.push(Cue {
            start: line.start,
            text,
            under: read.under.map(|under| under.text),
            voice: line.voice,
            backing: &line.secondary,
        });
    }
    // A song of unknown length is zero long, which leaves no time for one.
    cues.extend(rest(vocals_end(lines, total), total));
    cues
}

/// The lines a synced sheet draws, the active one marked, with its other
/// text muted under a line read with its romanisation. Where the sheet
/// tells two singers apart, the first is on the left and the one who
/// answers on the right, whichever way their words read.
fn synced_lines<'a>(
    lines: &'a [music::LyricsLine],
    total: Duration,
    at: Duration,
    reading: Reading,
    palette: &Palette,
) -> (Vec<Line<'a>>, Option<usize>) {
    use std::cmp::Ordering;
    let cues = cues(lines, total, at, reading);
    let active = cues.iter().rposition(|cue| cue.start <= at);
    let duet = lines.iter().any(|line| !line.voice.lead());
    let mut out = Vec::with_capacity(cues.len() * 2);
    let mut active_row = None;
    for (i, cue) in cues.into_iter().enumerate() {
        let side = duet.then(|| match cue.voice.lead() {
            true => Alignment::Left,
            false => Alignment::Right,
        });
        let line = |text, style| Line {
            alignment: side,
            ..Line::styled(text, style)
        };
        let style = match active.map(|active| i.cmp(&active)) {
            Some(Ordering::Less) => palette.subtitle(),
            Some(Ordering::Equal) => {
                active_row = Some(out.len());
                palette.title()
            }
            _ => Style::default().fg(palette.text),
        };
        out.push(line(cue.text, style));
        out.extend(cue.under.map(|text| line(text, palette.subtitle())));
        let backing = backing_lines(cue.backing, at, reading, palette);
        out.extend(backing.map(|(text, style)| line(text, style)));
    }
    (out, active_row)
}

/// The backing vocals under the line they are sung over: each in the colour
/// of the words while it sings, muted before and after, and its other text
/// muted under it. Sonora shows them while their line is sung and no longer;
/// here the rows under them would jump at each, with no motion to follow.
fn backing_lines<'a>(
    backing: &'a [music::LyricsLane],
    at: Duration,
    reading: Reading,
    palette: &Palette,
) -> impl Iterator<Item = (&'a str, Style)> {
    let (sung, muted) = (Style::default().fg(palette.text), palette.subtitle());
    let worded = |lane: &&music::LyricsLane| !lane.text.trim().is_empty();
    backing.iter().filter(worded).flat_map(move |lane| {
        let singing = lane.start <= at && lane.sung_end().is_none_or(|end| at < end);
        let read = reading.lane(lane);
        let main = (read.main.text, if singing { sung } else { muted });
        std::iter::once(main).chain(read.under.map(|under| (under.text, muted)))
    })
}

/// What the pane says of `found`, the lyrics of `track`, and the row of the
/// line being sung.
fn body<'a>(
    keymap: &Keymap,
    found: Option<&'a Found>,
    track: Option<&Track>,
    at: Duration,
    reading: Reading,
    palette: &Palette,
) -> (Vec<Line<'a>>, Option<usize>) {
    let say = |text: &str| (vec![Line::from(keymap.fill(text))], None);
    match found {
        None if track.is_none() => say("Nothing is playing."),
        None | Some(Found::Searching) => say("Looking for the words…"),
        Some(Found::Nothing) => say("No lyrics found for this track."),
        Some(Found::Unanswered) => {
            say("No lyrics found, but a source did not answer. {L} twice asks again.")
        }
        Some(Found::Instrumental) => say("♪ Instrumental ♪"),
        Some(Found::Sheet { lyrics, credit }) => {
            let total = track.map(|track| track.duration).unwrap_or_default();
            sheet_lines(lyrics, credit, total, at, reading, palette)
        }
    }
}

/// A sheet's lines, then its credit, muted, after a blank line. A plain
/// line read with its romanisation has its other text muted under it, as
/// a synced one has.
fn sheet_lines<'a>(
    lyrics: &'a music::Lyrics,
    credit: &'a [String],
    total: Duration,
    at: Duration,
    reading: Reading,
    palette: &Palette,
) -> (Vec<Line<'a>>, Option<usize>) {
    let (mut lines, active) = match lyrics {
        music::Lyrics::Plain { text, romanized } => {
            let read = reading.plain(text, romanized.as_ref()).flat_map(|line| {
                let under = line.under.map(|under| under.text);
                let under = under.map(|text| Line::styled(text, palette.subtitle()));
                std::iter::once(Line::from(line.main.text)).chain(under)
            });
            (read.collect(), None)
        }
        music::Lyrics::Synced { lines } => synced_lines(lines, total, at, reading, palette),
    };
    lines.push(Line::from(""));
    let credit = credit
        .iter()
        .map(|l| Span::styled(l.as_str(), palette.subtitle()));
    lines.extend(credit.map(Line::from));
    (lines, active)
}

/// `lines` as they are drawn: a long one on several rows.
fn wrapped(lines: Vec<Line<'_>>) -> Paragraph<'_> {
    Paragraph::new(lines).wrap(Wrap { trim: true })
}

/// Draw the pane over `area`. `at` is the position in the track, which a
/// synced sheet follows, and `reading` the romanisation the listener
/// reads.
#[allow(clippy::too_many_arguments)]
pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    keymap: &Keymap,
    pane: &mut Pane,
    track: Option<&Track>,
    at: Duration,
    reading: Reading,
) {
    let found = track.and_then(|t| pane.held(t));
    let modal = centred(area, width(found), area.height.saturating_sub(2));
    if modal.width < 4 || modal.height < 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    let title = match track {
        // A station that names no song, or a file with no tag for it.
        Some(t) if t.artist.is_empty() => format!(" {} ", t.title),
        Some(t) => format!(" {} — {} ", t.title, t.artist),
        None => " Lyrics ".to_string(),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(title)
        .border_style(palette.rule());
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let words = body(keymap, found, track, at, reading, palette);
    pane.scroll = draw_words(frame, inner, Alignment::Center, pane.by_hand(), words);
}

/// Draw the words of `track` with no pane around them, as Zen shows them.
/// What takes fewer rows than `area` has sits in the middle of it.
#[allow(clippy::too_many_arguments)]
pub fn render_bare(
    frame: &mut Frame,
    area: Rect,
    alignment: Alignment,
    palette: &Palette,
    keymap: &Keymap,
    pane: &mut Pane,
    track: &Track,
    at: Duration,
    reading: Reading,
) {
    let words = body(keymap, pane.held(track), Some(track), at, reading, palette);
    let rows = wrapped(words.0.clone()).line_count(area.width);
    let spare = (area.height as usize).saturating_sub(rows) as u16;
    let area = Rect {
        y: area.y + spare / 2,
        height: area.height - spare / 2,
        ..area
    };
    pane.scroll = draw_words(frame, area, alignment, pane.by_hand(), words);
}

/// Draw `lines` over `area` from the row scrolled to by hand, or else with
/// the active line in the middle where they do not all fit, and give back
/// the row drawn first. Counted in the rows drawn, as a long line takes
/// several.
fn draw_words(
    frame: &mut Frame,
    area: Rect,
    alignment: Alignment,
    by_hand: Option<usize>,
    (lines, active_row): (Vec<Line>, Option<usize>),
) -> usize {
    let rows = |lines: &[Line]| wrapped(lines.to_vec()).line_count(area.width);
    let (all, height) = (rows(&lines), area.height as usize);
    let scroll = match (by_hand, active_row) {
        (Some(row), _) => row.min(all.saturating_sub(1)),
        (None, Some(row)) if all > height => rows(&lines[..row]).saturating_sub(height / 2),
        _ => 0,
    };
    let words = wrapped(lines).alignment(alignment);
    frame.render_widget(words.scroll((scroll as u16, 0)), area);
    scroll
}

/// The pane's width: 72 columns, or as wide as the longest word under a
/// sheet where the screen allows, since a link cut over two rows no longer
/// opens. A Unison submitter's page runs past a hundred columns.
fn width(found: Option<&Found>) -> u16 {
    let credit = match found {
        Some(Found::Sheet { credit, .. }) => credit.as_slice(),
        _ => &[],
    };
    let words = credit.iter().flat_map(|line| line.split_whitespace());
    let widest = words
        .map(|word| Span::raw(word).width() + 2)
        .fold(72, usize::max);
    u16::try_from(widest).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_lyrics_sources_are_asked_from_one_track_to_the_next() {
        let (first, again) = (providers(), providers());
        let names: Vec<&str> = first.iter().map(|p| p.name()).collect();
        assert!(names.contains(&lyrics::UNISON), "{names:?}");
        assert_eq!(first.len(), 8);
        assert!(
            first.iter().zip(again).all(|(a, b)| Arc::ptr_eq(a, b)),
            "a source made afresh asks again for what it was given"
        );
    }

    #[test]
    fn genius_is_asked_and_its_sheet_ranks_after_every_other_source() {
        let names: Vec<&str> = providers().iter().map(|p| p.name()).collect();
        assert!(names.contains(&"Genius"), "{names:?}");
        assert_eq!(SONORA_ORDER.last(), Some(&"Genius"));
    }

    /// A service's own lyrics source that knows one sheet.
    struct Own(Option<music::Lyrics>);

    #[async_trait::async_trait]
    impl music::LyricsProvider for Own {
        fn name(&self) -> &'static str {
            "Own"
        }

        async fn search(
            &self,
            query: &music::LyricsQuery,
        ) -> anyhow::Result<Vec<music::LyricsHit>> {
            Ok(self
                .0
                .clone()
                .map(|sheet| lyrics::catalog::hit("Own", query, sheet))
                .into_iter()
                .collect())
        }
    }

    #[test]
    fn the_signed_in_services_own_lyrics_are_asked_first_beside_the_others() {
        let own: Arc<dyn music::LyricsProvider> = Arc::new(Own(None));
        let asked = sources(Some(Arc::clone(&own)));
        assert_eq!(asked.len(), providers().len() + 1);
        assert!(Arc::ptr_eq(&asked[0], &own));
        assert_eq!(sources(None).len(), providers().len());
    }

    /// A source that cannot be reached.
    struct Down;

    #[async_trait::async_trait]
    impl music::LyricsProvider for Down {
        fn name(&self) -> &'static str {
            "Down"
        }

        async fn search(&self, _: &music::LyricsQuery) -> anyhow::Result<Vec<music::LyricsHit>> {
            anyhow::bail!("unreachable")
        }
    }

    /// What a search of `asked` ends on, the clock run on for what it waits
    /// for: one still going after a minute never ends.
    fn ends_on(query: music::LyricsQuery, asked: Vec<Arc<dyn music::LyricsProvider>>) -> Found {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("a runtime")
            .block_on(async {
                let search = search_in(query, asked, Preference::default(), |_| ());
                tokio::time::timeout(Duration::from_secs(60), search).await
            })
            .expect("the search never ends")
    }

    #[test]
    fn nothing_found_while_a_source_did_not_answer_is_not_taken_for_no_lyrics() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let ask = |asked| ends_on(query(&track, "own", "own"), asked);
        assert!(matches!(
            ask(vec![Arc::new(Own(None)), Arc::new(Down)]),
            Found::Unanswered
        ));
        assert!(matches!(ask(vec![Arc::new(Own(None))]), Found::Nothing));
        assert!(
            matches!(
                ask(vec![Arc::new(Own(Some(sheet()))), Arc::new(Down)]),
                Found::Sheet { .. }
            ),
            "a sheet found elsewhere is shown all the same"
        );
    }

    #[test]
    fn a_sheet_the_service_has_is_the_one_shown() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let ask = |own: Own| ends_on(query(&track, "own", "own"), vec![Arc::new(own)]);
        assert!(matches!(ask(Own(Some(sheet()))), Found::Sheet { .. }));
        assert!(matches!(ask(Own(None)), Found::Nothing));
    }

    fn sheet() -> music::Lyrics {
        timed(["First", "Second", "Third"], false)
    }

    /// A synced sheet of three lines ten seconds apart, each line one word
    /// when `worded`.
    fn timed(texts: [&str; 3], worded: bool) -> music::Lyrics {
        let line = |at: usize, text: &str| {
            let start = Duration::from_secs(at as u64 * 10);
            let word = music::LyricsWord {
                start,
                end: start + Duration::from_secs(1),
                text: text.into(),
            };
            music::LyricsLine {
                start,
                end: None,
                text: text.into(),
                romanized: None,
                words: worded.then(|| vec![word]),
                secondary: Vec::new(),
                voice: music::Voice::default(),
            }
        };
        let lines = texts.iter().enumerate().map(|(at, text)| line(at, text));
        music::Lyrics::Synced {
            lines: lines.collect(),
        }
    }

    fn drawn(pane: &mut Pane, track: Option<&Track>, at: Duration) -> String {
        drawn_in(80, pane, track, at)
    }

    fn drawn_in(width: u16, pane: &mut Pane, track: Option<&Track>, at: Duration) -> String {
        let buf = crate::shell::geometry::draw(width, 12, |f, area, p| {
            let as_written = Reading::default();
            render(f, area, p, &Keymap::default(), pane, track, at, as_written)
        });
        crate::shell::geometry::text(&buf)
    }

    #[test]
    fn a_link_longer_than_the_pane_widens_it_where_the_screen_allows_so_it_stays_on_one_row() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        // A Unison submitter's page, as long as they come.
        let curator = format!(
            "https://unison.betterlyrics.org/curator/{}",
            "5e".repeat(32)
        );
        let credited = |line: String| {
            let mut pane = Pane::default();
            let credit = vec!["Lyrics from Unison".to_owned(), line];
            let found = Found::Sheet {
                lyrics: sheet(),
                credit,
            };
            pane.found.insert(track.id.clone(), found);
            drawn_in(120, &mut pane, Some(&track), Duration::ZERO)
        };
        let left = |rows: &str| {
            rows.lines()
                .find_map(|row| row.chars().position(|c| c == '╭'))
        };
        let short = credited("Submitted by Jo".to_owned());
        assert_eq!(left(&short), Some(24), "72 columns, centred:\n{short}");
        let long = credited(format!("Submitted by omnyx · {curator}"));
        assert!(long.lines().any(|row| row.contains(&curator)), "{long}");
        assert_eq!(
            left(&long),
            Some(7),
            "two columns wider than the link:\n{long}"
        );
    }

    #[test]
    fn a_synced_sheet_marks_the_line_being_sung() {
        let sheet = sheet();
        let music::Lyrics::Synced { lines } = &sheet else {
            unreachable!()
        };
        let (at, as_written) = (Duration::from_secs(12), Reading::default());
        let (lines, active) =
            synced_lines(lines, Duration::ZERO, at, as_written, &Palette::detect());
        assert_eq!(lines.len(), 3);
        assert_eq!(active, Some(1), "ten seconds in: the second line");
        let backs = lines.iter().map(|line| line.spans[0].style.bg);
        assert!(backs.eq([None; 3]), "no block of colour behind the words");
    }

    #[test]
    fn the_pane_says_what_it_is_doing_and_then_what_it_found() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(100));
        let mut pane = Pane::default();
        assert!(pane.wants(&track.id), "nothing held: ask");
        assert!(drawn(&mut pane, Some(&track), Duration::ZERO).contains("Looking"));

        pane.found.insert(track.id.clone(), Found::Instrumental);
        assert!(!pane.wants(&track.id));
        assert!(drawn(&mut pane, Some(&track), Duration::ZERO).contains("Instrumental"));

        let found = Found::Sheet {
            lyrics: sheet(),
            credit: Vec::new(),
        };
        pane.found.insert(track.id.clone(), found);
        let text = drawn(&mut pane, Some(&track), Duration::from_secs(12));
        assert!(text.contains("Second"), "{text}");
        assert!(
            text.contains("Song — Someone"),
            "headed by the track:\n{text}"
        );

        assert!(drawn(&mut pane, None, Duration::ZERO).contains("Nothing is playing"));
    }

    /// A source that answers `hit` for any track.
    struct Answers(music::LyricsHit);

    #[async_trait::async_trait]
    impl music::LyricsProvider for Answers {
        fn name(&self) -> &'static str {
            self.0.source
        }

        async fn search(&self, _: &music::LyricsQuery) -> anyhow::Result<Vec<music::LyricsHit>> {
            Ok(vec![self.0.clone()])
        }
    }

    #[test]
    fn under_the_sheet_its_source_its_writers_and_its_submitter_with_the_links_they_ask_for() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let asked = query(&track, "own", "own");
        let hit = |source| lyrics::catalog::hit(source, &asked, sheet());
        let shown = |hit: music::LyricsHit| {
            let found = ends_on(asked.clone(), vec![Arc::new(Answers(hit))]);
            let mut pane = Pane::default();
            pane.found.insert(track.id.clone(), found);
            drawn(&mut pane, Some(&track), Duration::ZERO)
        };
        // Unison's license asks for the sheet's own page and its submitter.
        let unison = music::LyricsHit {
            writers: vec!["A Writer".into(), "Another".into()],
            attribution: Some(music::LyricsAttribution {
                page: "https://unison.betterlyrics.org/l/42".into(),
                submitter: Some(music::LyricsSubmitter {
                    name: "Jo".into(),
                    page: "https://unison.betterlyrics.org/u/jo".into(),
                }),
            }),
            ..hit(lyrics::UNISON)
        };
        let text = shown(unison);
        for line in [
            "First",
            "Lyrics from Unison · https://unison.betterlyrics.org/l/42",
            "Written by A Writer, Another",
            "Submitted by Jo · https://unison.betterlyrics.org/u/jo",
        ] {
            assert!(text.contains(line), "{line}:\n{text}");
        }
        // lrc.red asks for a link to itself; the others are only named.
        let text = shown(hit(lyrics::LRC_RED));
        assert!(
            text.contains("Lyrics from lrc.red · https://lrc.red"),
            "{text}"
        );
        let text = shown(hit("LrcLib"));
        assert!(text.contains("Lyrics from LrcLib"), "{text}");
        assert!(!text.contains("·") && !text.contains("Written"), "{text}");
        let text = shown(hit(lyrics::LOCAL));
        assert!(text.contains("Lyrics from the local file"), "{text}");
    }

    #[test]
    fn a_sheet_from_a_source_sonora_prefers_wins_one_of_its_kind_and_one_timed_word_by_word_wins_all(
    ) {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let asked = query(&track, "own", "own");
        let from = |source, sheet| -> Arc<dyn music::LyricsProvider> {
            Arc::new(Answers(lyrics::catalog::hit(source, &asked, sheet)))
        };
        let shown = |sources| {
            let mut pane = Pane::default();
            let found = ends_on(asked.clone(), sources);
            pane.found.insert(track.id.clone(), found);
            drawn(&mut pane, Some(&track), Duration::ZERO)
        };
        let other = || timed(["One", "Two", "Three"], false);
        // By name lrc.red's comes first; Sonora asks for Unison's.
        let text = shown(vec![
            from(lyrics::LRC_RED, sheet()),
            from(lyrics::UNISON, other()),
        ]);
        assert!(
            text.contains("One") && text.contains("Lyrics from Unison"),
            "{text}"
        );
        let worded = timed(["One", "Two", "Three"], true);
        let text = shown(vec![
            from(lyrics::LRC_RED, worded),
            from(lyrics::UNISON, sheet()),
        ]);
        assert!(
            text.contains("One") && text.contains("Lyrics from lrc.red"),
            "{text}"
        );
    }

    /// A source that answers `hits` once `ready` has come.
    struct Later {
        name: &'static str,
        hits: Vec<music::LyricsHit>,
        ready: std::sync::Mutex<Option<futures::future::BoxFuture<'static, ()>>>,
    }

    fn later(
        name: &'static str,
        hits: Vec<music::LyricsHit>,
        ready: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Arc<dyn music::LyricsProvider> {
        let ready = std::sync::Mutex::new(Some(futures::FutureExt::boxed(ready)));
        Arc::new(Later { name, hits, ready })
    }

    #[async_trait::async_trait]
    impl music::LyricsProvider for Later {
        fn name(&self) -> &'static str {
            self.name
        }

        async fn search(&self, _: &music::LyricsQuery) -> anyhow::Result<Vec<music::LyricsHit>> {
            let ready = self.ready.lock().unwrap().take();
            if let Some(ready) = ready {
                ready.await;
            }
            Ok(self.hits.clone())
        }
    }

    /// What a search of `asked` shows as the sources answer, and then
    /// once it is done, as the pane draws them; a search still waiting
    /// after five seconds waits on a source it need not.
    async fn arriving(
        track: &Track,
        asked: Vec<Arc<dyn music::LyricsProvider>>,
        mut on_show: impl FnMut(),
    ) -> (Vec<String>, String) {
        let drawn_of = |found: Found| {
            let mut pane = Pane::default();
            pane.found.insert(track.id.clone(), found);
            drawn(&mut pane, Some(track), Duration::ZERO)
        };
        let mut shown = Vec::new();
        let search = search_in(
            query(track, "own", "own"),
            asked,
            Preference::default(),
            |found| {
                shown.push(found);
                on_show();
            },
        );
        let last = tokio::time::timeout(Duration::from_secs(5), search)
            .await
            .expect("the search waited on a source it need not have");
        (shown.into_iter().map(drawn_of).collect(), drawn_of(last))
    }

    #[tokio::test]
    async fn the_first_synced_sheet_shows_while_a_better_source_answers_and_its_sheet_then_replaces_it(
    ) {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let asked = query(&track, "own", "own");
        // Unison, which Sonora prefers, answers once the pane shows a sheet.
        let (release, released) = futures::channel::oneshot::channel::<()>();
        let unison = lyrics::catalog::hit(lyrics::UNISON, &asked, sheet());
        let unison = later(lyrics::UNISON, vec![unison], async {
            let _ = released.await;
        });
        let other = timed(["One", "Two", "Three"], false);
        let lrclib = Arc::new(Answers(lyrics::catalog::hit("LrcLib", &asked, other)));
        // Kugou, which could still beat a sheet timed by line, answers
        // last: Unison's sheet waits for it, LrcLib's staying on screen.
        let kugou = later("Kugou", Vec::new(), async {
            tokio::time::sleep(Duration::from_millis(50)).await;
        });
        let mut release = Some(release);
        let on_show = || {
            release.take().map(|release| release.send(()));
        };
        let (shown, last) = arriving(&track, vec![kugou, unison, lrclib], on_show).await;
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(shown[0].contains("One") && shown[0].contains("Lyrics from LrcLib"));
        assert!(
            last.contains("First") && last.contains("Lyrics from Unison"),
            "{last}"
        );
    }

    #[tokio::test]
    async fn the_kind_of_lyrics_preferred_is_shown_whichever_source_has_it() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let asked = query(&track, "own", "own");
        let by_line = || timed(["One", "Two", "Three"], false);
        let mut two_singers = by_line();
        if let music::Lyrics::Synced { lines } = &mut two_singers {
            let mut answered = lines.to_vec();
            answered[1].voice = music::Voice::Counter;
            *lines = answered.into();
        }
        // From the source Sonora puts first to the one it puts last. The
        // last to answer has what is asked for, and is waited for.
        let sheets = [
            (lyrics::UNISON, by_line()),
            (lyrics::LRC_RED, timed(["One", "Two", "Three"], true)),
            ("LrcLib", two_singers),
        ];
        for (preferred, from) in [
            (Preference::SourceOrder, lyrics::UNISON),
            (Preference::WordSynced, lyrics::LRC_RED),
            (Preference::Duets, "LrcLib"),
        ] {
            let sources = sheets.clone().map(|(name, sheet)| {
                let wait = Duration::from_millis(if name == from { 50 } else { 0 });
                let hit = lyrics::catalog::hit(name, &asked, sheet);
                later(name, vec![hit], tokio::time::sleep(wait))
            });
            let found = search_in(asked.clone(), sources.into(), preferred, |_| ()).await;
            let hit = lyrics::catalog::hit(from, &asked, by_line());
            let Found::Sheet { credit: shown, .. } = found else {
                panic!("{found:?}")
            };
            assert_eq!(shown, credit(&hit), "{preferred:?}");
        }
    }

    #[tokio::test]
    async fn the_song_a_station_plays_waits_for_every_source_and_shows_the_best_sheet_plain() {
        let on_air = Track {
            id: TrackId::from("station:http://jazz.test/live"),
            ..Track::sample("Song", "Someone", Duration::ZERO)
        };
        let asked = query(&on_air, "own", "own");
        // LrcLib's synced sheet comes at once, and would show there and
        // then for any other song; Unison, which Sonora prefers, is slower.
        let other = timed(["One", "Two", "Three"], false);
        let lrclib = Arc::new(Answers(lyrics::catalog::hit("LrcLib", &asked, other)));
        let unison = lyrics::catalog::hit(lyrics::UNISON, &asked, sheet());
        let unison = later(lyrics::UNISON, vec![unison], async {
            tokio::time::sleep(Duration::from_millis(50)).await;
        });
        let mut shown = 0;
        let found = search_in(asked, vec![unison, lrclib], Preference::default(), |_| {
            shown += 1
        })
        .await;
        assert_eq!(shown, 0, "nothing shows before every source answered");
        let Found::Sheet { lyrics, credit } = found else {
            panic!("{found:?}")
        };
        assert!(!lyrics.synced(), "{lyrics:?}");
        assert!(lyrics.text().contains("First"), "{lyrics:?}");
        assert!(credit[0].starts_with("Lyrics from Unison"), "{credit:?}");
    }

    #[tokio::test]
    async fn the_page_of_a_song_a_station_plays_is_found_with_how_each_line_is_read() {
        let on_air = Track {
            id: TrackId::from("station:http://jazz.test/live"),
            ..Track::sample("Song", "Someone", Duration::ZERO)
        };
        let asked = query(&on_air, "own", "own");
        let sheet = timed(["Привет", "Hello", "мир"], false);
        let lrclib = Arc::new(Answers(lyrics::catalog::hit("LrcLib", &asked, sheet)));
        let found = search_in(asked, vec![lrclib], Preference::default(), |_| ()).await;
        let Found::Sheet { lyrics, .. } = found else {
            panic!("{found:?}")
        };
        let music::Lyrics::Plain { romanized, .. } = lyrics else {
            panic!("{lyrics:?}")
        };
        let read = romanized.map(|read| read.text);
        assert_eq!(read.as_deref(), Some("Privet\n\nmir"));
    }

    #[test]
    fn a_sheet_in_another_writing_system_is_found_with_how_each_line_is_read() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let read = |texts: [&str; 3]| {
            let own: Arc<dyn music::LyricsProvider> = Arc::new(Own(Some(timed(texts, false))));
            let found = ends_on(query(&track, "own", "own"), vec![own]);
            let Found::Sheet { lyrics, .. } = found else {
                panic!("{found:?}")
            };
            let music::Lyrics::Synced { lines } = lyrics else {
                panic!("{lyrics:?}")
            };
            let read = |line: &music::LyricsLine| line.romanized.as_ref().map(|r| r.text.clone());
            lines.iter().map(read).collect::<Vec<_>>()
        };
        let read_as = |texts: [Option<&str>; 3]| texts.map(|text| text.map(str::to_owned));
        assert_eq!(
            read(["こんにちは世界", "Hello", "Third"]),
            read_as([Some("konnichiwa sekai"), None, None])
        );
        assert_eq!(
            read(["Привет", "мир", "Third"]),
            read_as([Some("Privet"), Some("mir"), None]),
            "one the listener may not read: the pane picks as it draws"
        );
    }

    /// A pane on `lyrics` as a search leaves them, every line romanised,
    /// over a line of credit: the last row drawn, muted.
    fn romanised(mut lyrics: music::Lyrics) -> Pane {
        Romanizer::new(Scripts::ALL).sheet(&mut lyrics);
        holding(lyrics, vec!["From a test".to_owned()])
    }

    /// How a listener reads who picked `system` alone.
    fn reads(system: music::WritingSystem, romanized_first: bool) -> Reading {
        Reading {
            scripts: std::iter::once(system).collect(),
            romanized_first,
        }
    }

    /// The rows `rows_read` gives, without their styles.
    fn texts_read(pane: &Pane, reading: Reading) -> Vec<String> {
        let rows = rows_read(pane, 0.0, reading).into_iter();
        rows.map(|(text, _)| text).collect()
    }

    #[test]
    fn a_line_is_drawn_over_how_it_is_read_in_the_writing_systems_the_listener_picked() {
        use music::WritingSystem::{Cyrillic, Greek};
        let pane = romanised(timed(["Привет", "Hello", "мир"], false));
        let under = reads(Cyrillic, false);
        assert_eq!(
            texts_read(&pane, under),
            ["Привет", "Privet", "Hello", "мир", "mir", "From a test"]
        );
        let rows = rows_read(&pane, 0.0, under);
        assert!(is_lit(&rows[0]) && !is_lit(&rows[1]), "sung as written");
        assert_eq!(rows[1].1, rows[5].1, "muted under the line sung");
        assert_eq!(rows[4].1, rows[5].1, "and under one to come");
        assert_ne!(rows[3].1, rows[4].1, "a line to come and what is under it");
        assert_eq!(
            texts_read(&pane, reads(Greek, false)),
            ["Привет", "Hello", "мир", "From a test"],
            "not in one the listener picked"
        );

        let over = reads(Cyrillic, true);
        assert_eq!(
            texts_read(&pane, over),
            ["Privet", "Привет", "Hello", "mir", "мир", "From a test"]
        );
        let rows = rows_read(&pane, 0.0, over);
        assert!(is_lit(&rows[0]) && !is_lit(&rows[1]), "sung as read");
        assert_eq!(rows[1].1, rows[5].1, "the original muted under it");
    }

    #[test]
    fn a_page_of_plain_lyrics_has_how_each_line_is_read_under_it() {
        use music::WritingSystem::{Cyrillic, Greek};
        let pane = romanised(lyrics::plain("Привет\nHello\nмир"));
        let under = reads(Cyrillic, false);
        assert_eq!(
            texts_read(&pane, under),
            ["Привет", "Privet", "Hello", "мир", "mir", "From a test"]
        );
        let rows = rows_read(&pane, 0.0, under);
        assert_eq!(rows[0].1, rows[2].1, "as any line of the page");
        assert_eq!(rows[1].1, rows[5].1, "muted");
        assert_eq!(rows[4].1, rows[5].1, "each of them");
        assert_ne!(rows[0].1, rows[1].1, "a line and what is under it");
        assert_eq!(
            texts_read(&pane, reads(Greek, false)),
            ["Привет", "Hello", "мир", "From a test"],
            "not in one the listener picked"
        );
        let over = reads(Cyrillic, true);
        assert_eq!(
            texts_read(&pane, over),
            ["Privet", "Привет", "Hello", "mir", "мир", "From a test"]
        );
        let rows = rows_read(&pane, 0.0, over);
        assert_eq!(rows[0].1, rows[2].1, "the romanisation as any line");
        assert_eq!(rows[1].1, rows[5].1, "the original muted under it");
    }

    #[tokio::test]
    async fn a_sheet_shows_once_the_sources_that_could_beat_it_answered_without_waiting_for_the_rest(
    ) {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let asked = query(&track, "own", "own");
        let worded = timed(["One", "Two", "Three"], true);
        let lrclib = Arc::new(Answers(lyrics::catalog::hit("LrcLib", &asked, worded)));
        // Unison, ahead of LrcLib in Sonora's order, finds nothing once
        // asked; Kugou, behind it, never answers.
        let (release, released) = futures::channel::oneshot::channel::<()>();
        let unison = later(lyrics::UNISON, Vec::new(), async {
            let _ = released.await;
        });
        let kugou = later("Kugou", Vec::new(), futures::future::pending());
        let mut release = Some(release);
        let on_show = || {
            release.take().map(|release| release.send(()));
        };
        let (shown, last) = arriving(&track, vec![kugou, unison, lrclib], on_show).await;
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(last.contains("Lyrics from LrcLib"), "{last}");
    }

    #[test]
    fn a_track_a_source_calls_instrumental_and_none_has_words_for_is_shown_as_one() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let asked = query(&track, "own", "own");
        let marked = music::LyricsHit {
            instrumental: true,
            ..lyrics::catalog::hit("LrcLib", &asked, lyrics::plain(""))
        };
        let found = ends_on(asked, vec![Arc::new(Answers(marked))]);
        assert_eq!(found, Found::Instrumental);
    }

    #[tokio::test]
    async fn a_synced_sheet_on_display_gives_way_to_a_synced_one_alone() {
        // Twenty seconds of a hundred: a synced sheet cut short, which
        // ranks below a plain one.
        let track = Track::sample("Song", "Someone", Duration::from_secs(100));
        let asked = query(&track, "own", "own");
        let (release, released) = futures::channel::oneshot::channel::<()>();
        let plain = lyrics::plain("Words that are not timed\nand go on for a while");
        let plain = lyrics::catalog::hit("LrcLib", &asked, plain);
        let lrclib = later("LrcLib", vec![plain], async {
            let _ = released.await;
        });
        let short = lyrics::catalog::hit("NetEase", &asked, sheet());
        let netease = Arc::new(Answers(short));
        let mut release = Some(release);
        let on_show = || {
            release.take().map(|release| release.send(()));
        };
        let (shown, last) = arriving(&track, vec![lrclib, netease], on_show).await;
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(
            last.contains("First") && last.contains("Lyrics from NetEase"),
            "{last}"
        );
    }

    #[tokio::test]
    async fn a_plain_sheet_waits_for_every_source_before_it_shows() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let asked = query(&track, "own", "own");
        let plain = lyrics::plain("Words that are not timed\nand go on for a while");
        let lrclib = Arc::new(Answers(lyrics::catalog::hit("LrcLib", &asked, plain)));
        let wait = tokio::time::sleep(Duration::from_millis(20));
        let unison = later(lyrics::UNISON, Vec::new(), wait);
        let (shown, last) = arriving(&track, vec![unison, lrclib], || ()).await;
        assert!(shown.is_empty(), "{shown:?}");
        assert!(last.contains("Words that are not timed"), "{last}");
        assert!(last.contains("Lyrics from LrcLib"), "{last}");
    }

    /// The pane of `track` once a search of `other` ends, beside a Kugou
    /// that takes the question and never answers it.
    fn drawn_beside_a_silent_source(
        track: &Track,
        other: Arc<dyn music::LyricsProvider>,
    ) -> String {
        let kugou = later("Kugou", Vec::new(), futures::future::pending());
        let found = ends_on(query(track, "own", "own"), vec![kugou, other]);
        let mut pane = Pane::default();
        pane.found.insert(track.id.clone(), found);
        drawn(&mut pane, Some(track), Duration::ZERO)
    }

    /// A source that lists a song by its name and its first artist alone,
    /// each answer `after` a while, and what it was asked by.
    struct Bare {
        sheet: music::LyricsHit,
        after: Duration,
        asked: std::sync::Mutex<Vec<(String, String)>>,
    }

    #[async_trait::async_trait]
    impl music::LyricsProvider for Bare {
        fn name(&self) -> &'static str {
            "LrcLib"
        }

        async fn search(
            &self,
            query: &music::LyricsQuery,
        ) -> anyhow::Result<Vec<music::LyricsHit>> {
            let by = (query.title.clone(), query.artist.clone());
            let listed = by == ("Song".to_owned(), "Someone".to_owned());
            self.asked.lock().unwrap().push(by);
            tokio::time::sleep(self.after).await;
            Ok(listed.then(|| self.sheet.clone()).into_iter().collect())
        }
    }

    /// What a search of a `Bare` source ends on for a track of these
    /// names, and what the source was asked by.
    fn asked_bare(title: &str, artist: &str, after: Duration) -> (Found, Vec<(String, String)>) {
        let sample = |title, artist| Track::sample(title, artist, Duration::from_secs(30));
        let asked = query(&sample(title, artist), "own", "own");
        // Listed as the source has it, not as the track is named.
        let listed = query(&sample("Song", "Someone"), "own", "own");
        let source = Arc::new(Bare {
            sheet: lyrics::catalog::hit("LrcLib", &listed, sheet()),
            after,
            asked: Default::default(),
        });
        let found = ends_on(
            asked,
            vec![source.clone() as Arc<dyn music::LyricsProvider>],
        );
        let by = source.asked.lock().unwrap().clone();
        (found, by)
    }

    const VERSION: (&str, &str) = ("Song (feat. Other) - Live", "Someone, Other");

    #[test]
    fn a_source_with_nothing_under_a_title_with_its_version_is_asked_again_by_the_song_alone() {
        let asked_by = |(title, artist)| asked_bare(title, artist, Duration::ZERO);
        let named = |(title, artist): (&str, &str)| (title.to_owned(), artist.to_owned());

        let (found, by) = asked_by(VERSION);
        assert!(matches!(found, Found::Sheet { .. }), "{found:?}");
        assert_eq!(by, [named(VERSION), named(("Song", "Someone"))]);

        // One that answers by the names as they are is asked once, and so
        // is one with nothing under names that are bare already.
        assert_eq!(asked_by(("Song", "Someone")).1.len(), 1);
        let (found, by) = asked_by(("Other", "Someone"));
        assert!(matches!(found, Found::Nothing), "{found:?}");
        assert_eq!(by.len(), 1);
    }

    #[test]
    fn a_source_asked_again_has_what_is_left_of_its_time_for_the_second_answer() {
        let ends = |after| asked_bare(VERSION.0, VERSION.1, Duration::from_secs(after)).0;
        let found = ends(7);
        assert!(matches!(found, Found::Sheet { .. }), "{found:?}");
        // Each answer in time, and the two of them over it.
        let found = ends(10);
        assert!(matches!(found, Found::Unanswered), "{found:?}");
    }

    #[test]
    fn a_plain_sheet_shows_though_a_source_never_answers() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let plain = lyrics::plain("Words that are not timed\nand go on for a while");
        let plain = lyrics::catalog::hit("LrcLib", &query(&track, "own", "own"), plain);
        let text = drawn_beside_a_silent_source(&track, Arc::new(Answers(plain)));
        assert!(text.contains("Words that are not timed"), "{text}");
        assert!(text.contains("Lyrics from LrcLib"), "{text}");
    }

    #[test]
    fn a_source_that_never_answers_is_said_when_no_other_has_the_words() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let text = drawn_beside_a_silent_source(&track, Arc::new(Own(None)));
        assert!(text.contains("a source did not answer"), "{text}");
        assert!(!text.contains("Looking for the words"), "{text}");
    }

    #[test]
    fn a_sheet_that_takes_the_place_of_another_on_screen_starts_from_the_top_following_the_music() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let sheet_of = |texts| Found::Sheet {
            lyrics: timed(texts, false),
            credit: Vec::new(),
        };
        let mut pane = Pane::default();
        pane.toggle();
        pane.arrived(
            track.id.clone(),
            sheet_of(["First", "Second", "Third"]),
            true,
        );
        let scrolled = |pane: &mut Pane| {
            pane.scroll_by(true);
            pane.scroll_by(true);
        };
        scrolled(&mut pane);
        // The same sheet again, as the search ends on it: left where it is.
        pane.arrived(
            track.id.clone(),
            sheet_of(["First", "Second", "Third"]),
            true,
        );
        assert_eq!((pane.scroll, pane.following), (2, false));
        // Another track's: this one's place is kept.
        pane.arrived(track.id.clone(), sheet_of(["One", "Two", "Three"]), false);
        assert_eq!((pane.scroll, pane.following), (2, false));
        scrolled(&mut pane);
        pane.arrived(track.id.clone(), sheet_of(["Uno", "Dos", "Tres"]), true);
        assert_eq!((pane.scroll, pane.following), (0, true));
        let text = drawn(&mut pane, Some(&track), Duration::from_secs(12));
        assert!(text.contains("Dos"), "{text}");
    }

    /// A sheet whose lines are sung from and to the seconds given.
    fn sung(lines: &[(u64, Option<u64>, &str)]) -> Pane {
        let lines = lines
            .iter()
            .map(|&(start, end, text)| music::LyricsLine {
                start: Duration::from_secs(start),
                end: end.map(Duration::from_secs),
                text: text.into(),
                ..Default::default()
            })
            .collect();
        holding(music::Lyrics::Synced { lines }, Vec::new())
    }

    /// A pane that follows the music, on `lyrics` and their `credit`.
    fn holding(lyrics: music::Lyrics, credit: Vec<String>) -> Pane {
        let mut pane = Pane {
            following: true,
            ..Pane::default()
        };
        let track = Track::sample("Song", "Someone", Duration::from_secs(60));
        pane.found.insert(track.id, Found::Sheet { lyrics, credit });
        pane
    }

    /// What the pane draws of `pane` at `at` seconds: each row of the sheet
    /// with something on it, and the style of its words.
    fn rows_at(pane: &Pane, at: f64) -> Vec<(String, ratatui::style::Style)> {
        rows_read(pane, at, Reading::default())
    }

    /// As `rows_at`, for a listener who reads lyrics as `reading` says.
    fn rows_read(pane: &Pane, at: f64, reading: Reading) -> Vec<(String, ratatui::style::Style)> {
        rows_in(pane, 0, at, reading)
    }

    /// As `rows_read`, in a song `total` seconds long, none being unknown.
    fn rows_in(
        pane: &Pane,
        total: u64,
        at: f64,
        reading: Reading,
    ) -> Vec<(String, ratatui::style::Style)> {
        let track = Track::sample("Song", "Someone", Duration::from_secs(total));
        let at = Duration::from_secs_f64(at);
        let mut pane = Pane {
            found: pane.found.clone(),
            following: pane.following,
            ..Pane::default()
        };
        let buf = crate::shell::geometry::draw(80, 14, |f, area, p| {
            let keys = Keymap::default();
            render(f, area, p, &keys, &mut pane, Some(&track), at, reading)
        });
        let inside = buf.area.inner(ratatui::layout::Margin::new(5, 2));
        inside
            .rows()
            .filter_map(|row| {
                let cells = || row.columns().map(|cell| &buf[(cell.x, cell.y)]);
                let text: String = cells().map(|cell| cell.symbol()).collect();
                let word = cells().find(|cell| cell.symbol() != " ")?;
                Some((text.trim().to_owned(), word.style()))
            })
            .collect()
    }

    /// Whether a row is drawn as the one being sung, in bold.
    fn is_lit((_, style): &(String, ratatui::style::Style)) -> bool {
        style.add_modifier.contains(ratatui::style::Modifier::BOLD)
    }

    /// The one row lit at `at` seconds.
    fn lit_at(pane: &Pane, at: f64) -> Option<String> {
        let mut lit = rows_at(pane, at).into_iter().filter(is_lit);
        let row = lit.next().map(|(text, _)| text);
        assert_eq!(lit.next(), None, "two rows lit at {at}");
        row
    }

    /// A sheet of two singers, the second with backing vocals of their own.
    fn duet() -> Pane {
        let line = |start, text: &str, voice, secondary| music::LyricsLine {
            start: Duration::from_secs(start),
            end: Some(Duration::from_secs(start + 4)),
            text: text.into(),
            voice,
            secondary,
            ..Default::default()
        };
        let backing = music::LyricsLane {
            start: Duration::from_secs(5),
            end: Some(Duration::from_secs(6)),
            text: "Да".into(),
            ..Default::default()
        };
        // As a server may send one, with a time and no words.
        let blank = music::LyricsLane::default();
        let lines = vec![
            line(0, "Lead", music::Voice::Lead, Vec::new()),
            line(4, "Answer", music::Voice::Counter, vec![backing, blank]),
            line(8, "Again", music::Voice::Lead, Vec::new()),
        ];
        let credit = vec!["Lyrics from a test".to_owned()];
        holding(
            music::Lyrics::Synced {
                lines: lines.into(),
            },
            credit,
        )
    }

    #[test]
    fn a_second_singer_answers_from_the_right_of_the_pane_and_the_first_sings_on_the_left() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(60));
        let text = drawn(&mut duet(), Some(&track), Duration::from_secs(4));
        let row = |words: &str| {
            let row = text.lines().find(|row| row.contains(words));
            row.unwrap_or_else(|| panic!("{words} in {text}")).trim()
        };
        assert!(row("Lead").starts_with("│Lead "), "{text}");
        assert!(row("Answer").ends_with(" Answer│"), "{text}");
        assert!(row("Да").ends_with(" Да│"), "with their line: {text}");
        assert!(row("Again").starts_with("│Again "), "{text}");
        let at = |words: &str| text.lines().position(|row| row.contains(words));
        assert_eq!(at("Again"), at("Да").map(|row| row + 1), "{text}");
        // The credit is no one's voice.
        assert!(row("Lyrics from").starts_with("│  "), "{text}");
        // One singer alone stays in the middle.
        let mut alone = sung(&[(0, None, "Lead"), (4, None, "Answer")]);
        let text = drawn(&mut alone, Some(&track), Duration::from_secs(4));
        assert!(text.contains("  Answer  "), "{text}");
    }

    #[test]
    fn backing_vocals_light_under_their_line_as_they_sing_and_move_no_row() {
        let pane = duet();
        let rows = |at| rows_at(&pane, at);
        let drawn = ["Lead", "Answer", "Да", "Again", "Lyrics from a test"];
        for at in [0.0, 5.0, 8.0] {
            let texts: Vec<String> = rows(at).into_iter().map(|(text, _)| text).collect();
            assert_eq!(texts, drawn, "at {at}");
        }
        // As the lines to come are, and as the credit is.
        let (words, muted) = (rows(4.0)[3].1, rows(4.0)[4].1);
        assert_ne!(words, muted);
        let backing = |at: f64| rows(at)[2].1;
        let over = [0.0, 4.9, 5.0, 5.9, 6.0].map(backing);
        assert_eq!(over, [muted, muted, words, words, muted]);
    }

    #[test]
    fn backing_vocals_are_read_with_their_romanisation_muted_under_them() {
        let mut pane = duet();
        let Some(Found::Sheet { lyrics, .. }) = pane.found.values_mut().next() else {
            panic!("a sheet");
        };
        Romanizer::new(Scripts::ALL).sheet(lyrics);
        let reading = Reading {
            scripts: Scripts::ALL,
            romanized_first: false,
        };
        let rows = rows_read(&pane, 5.0, reading);
        let texts: Vec<&str> = rows.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(texts[1..5], ["Answer", "Да", "Da", "Again"]);
        assert_eq!(rows[3].1, rows[5].1, "muted as the credit is");
    }

    #[test]
    fn a_break_of_five_seconds_lights_three_dots_one_by_one_in_place_of_the_line_sung_before_it() {
        let pane = sung(&[(1, Some(4), "First"), (14, Some(16), "Second")]);
        let order: Vec<String> = rows_at(&pane, 2.0).into_iter().map(|(t, _)| t).collect();
        assert_eq!(order, ["First", "· · ·", "Second"]);
        let lit = |at| lit_at(&pane, at);
        assert_eq!(lit(3.9).as_deref(), Some("First"));
        // Ten seconds to wait, the last dot half a second before the words.
        assert_eq!(lit(4.0).as_deref(), Some("· · ·"));
        assert_eq!(lit(7.1).as_deref(), Some("· · ·"));
        assert_eq!(lit(7.2).as_deref(), Some("● · ·"));
        assert_eq!(lit(10.3).as_deref(), Some("● · ·"));
        assert_eq!(lit(10.4).as_deref(), Some("● ● ·"));
        assert_eq!(lit(13.4).as_deref(), Some("● ● ·"));
        assert_eq!(lit(13.5).as_deref(), Some("● ● ●"));
        assert_eq!(lit(13.9).as_deref(), Some("● ● ●"));
        assert_eq!(lit(14.0).as_deref(), Some("Second"));
    }

    #[test]
    fn only_a_wait_of_five_seconds_the_source_gives_both_ends_of_is_a_break() {
        let texts = |pane: &Pane| -> Vec<String> {
            rows_at(pane, 0.0).into_iter().map(|(t, _)| t).collect()
        };
        // The wait for the first line is one, from the start of the song.
        let intro = sung(&[(5, Some(6), "First")]);
        assert_eq!(texts(&intro), ["· · ·", "First"]);
        assert_eq!(lit_at(&intro, 0.0).as_deref(), Some("· · ·"));
        let short = sung(&[(4, Some(6), "First"), (10, None, "Second")]);
        assert_eq!(texts(&short), ["First", "Second"], "four seconds each");
        // A line no end is given for may be sung until the next.
        let open = sung(&[(0, None, "First"), (20, None, "Second")]);
        assert_eq!(texts(&open), ["First", "Second"]);
        assert_eq!(lit_at(&open, 19.0).as_deref(), Some("First"));
        // Nor is there one while a voice of an earlier line still sings.
        let duet = sung(&[
            (0, Some(20), "First"),
            (5, Some(8), "Second"),
            (16, None, "Third"),
        ]);
        assert_eq!(texts(&duet), ["First", "Second", "Third"]);
    }

    #[test]
    fn what_follows_the_last_line_for_five_seconds_or_more_is_a_break_until_the_song_ends() {
        let pane = sung(&[(1, Some(4), "First"), (5, Some(9), "Last")]);
        let rows = |total, at| rows_in(&pane, total, at, Reading::default());
        let texts = |total, at| -> Vec<String> {
            let rows = rows(total, at).into_iter();
            rows.map(|(text, _)| text).collect()
        };
        let lit = |at| -> Vec<String> {
            let lit = rows(20, at).into_iter().filter(is_lit);
            lit.map(|(text, _)| text).collect()
        };
        assert_eq!(texts(20, 2.0), ["First", "Last", "· · ·"]);
        assert_eq!(lit(8.9), ["Last"]);
        assert_eq!(lit(9.0), ["· · ·"], "the last line is over");
        assert_eq!(lit(19.4), ["● ● ·"]);
        assert_eq!(lit(19.5), ["● ● ●"]);
        assert_eq!(lit(21.0), ["● ● ●"], "past the length it gives");
        assert_eq!(texts(14, 2.0), ["First", "Last", "· · ·"]);
        assert_eq!(texts(13, 2.0), ["First", "Last"], "four seconds");
        assert_eq!(texts(0, 2.0), ["First", "Last"], "an unknown length");
    }

    #[test]
    fn the_break_after_the_last_line_starts_where_the_sheet_says_its_singing_ends() {
        let secs = Duration::from_secs;
        // One line, closed at `closed`, whose one word runs to `word`.
        let line = |closed: Option<u64>, word: Option<u64>| music::LyricsLine {
            start: secs(2),
            end: closed.map(secs),
            text: "held".into(),
            words: word.map(|end| {
                let word = music::LyricsWord {
                    start: secs(2),
                    end: secs(end),
                    text: "held".into(),
                };
                let blank = music::LyricsWord {
                    end: secs(2),
                    text: " ".into(),
                    ..word.clone()
                };
                vec![word, blank]
            }),
            ..Default::default()
        };
        let starts = |last: music::LyricsLine, before: &[music::LyricsLine]| {
            let lines = [before, &[last]].concat();
            let cues = cues(&lines, secs(60), Duration::ZERO, Reading::default());
            let dots = cues.last().filter(|cue| cue.text == "· · ·");
            dots.map(|cue| cue.start.as_secs())
        };
        // Closed with the song, which its service rounds to the second, a
        // line says nothing of its last word.
        assert_eq!(starts(line(Some(60), Some(9)), &[]), Some(9));
        assert_eq!(starts(line(Some(59), Some(9)), &[]), Some(9));
        assert_eq!(starts(line(Some(12), Some(9)), &[]), Some(12));
        // A word without an end has none of its own.
        assert_eq!(starts(line(Some(12), Some(2)), &[]), Some(12));
        assert_eq!(starts(line(Some(60), Some(2)), &[]), None);
        assert_eq!(starts(line(None, Some(2)), &[]), None);
        assert_eq!(starts(line(None, None), &[]), None);
        assert_eq!(starts(line(Some(2), None), &[]), None);
        // So has the last of a backing voice, and a main one with no words
        // timed is not over as the backing is.
        let backed = |closed, words: Option<u64>, backing: u64| {
            let backing = music::LyricsLane {
                start: secs(2),
                words: line(None, Some(backing)).words,
                ..Default::default()
            };
            music::LyricsLine {
                secondary: vec![backing],
                ..line(closed, words)
            }
        };
        assert_eq!(starts(backed(None, Some(9), 11), &[]), Some(11));
        assert_eq!(starts(backed(None, Some(9), 2), &[]), None);
        assert_eq!(starts(backed(None, None, 11), &[]), None);
        assert_eq!(starts(backed(Some(12), None, 11), &[]), Some(12));
        // The voice of an earlier line may be the last to fall silent.
        let earlier = line(Some(30), None);
        assert_eq!(starts(line(Some(12), None), &[earlier]), Some(30));
    }

    #[test]
    fn a_break_is_dimmed_with_the_lines_gone_by_or_with_the_ones_to_come() {
        let pane = sung(&[
            (5, Some(6), "First"),
            (11, Some(12), "Second"),
            (17, Some(20), "Third"),
        ]);
        let styles = |at| -> Vec<_> { rows_at(&pane, at).into_iter().map(|(_, s)| s).collect() };
        // A break and its line, three times over, in the second line.
        let [gone, first, over, lit, to_come, third] = styles(11.5)[..] else {
            panic!("{:?}", rows_at(&pane, 11.5));
        };
        assert_eq!((gone, over), (first, first), "the breaks gone by");
        assert_eq!(to_come, third, "the break to come");
        assert!(first != third && first != lit && third != lit);
        // In the second break, the line sung before it is gone by too.
        let [gone, first, waited, second, ..] = styles(8.0)[..] else {
            panic!("{:?}", rows_at(&pane, 8.0));
        };
        assert_eq!(gone, first);
        assert_eq!((waited, second), (lit, third));
    }

    #[test]
    fn the_dots_of_a_break_stand_in_the_middle_of_a_long_sheet_while_it_lasts() {
        let lines: Vec<(u64, Option<u64>, &str)> = (0..40)
            .map(|i| (i * 10, Some(i * 10 + 2), "Words"))
            .collect();
        let pane = sung(&lines);
        let rows = rows_at(&pane, 205.0);
        let at = rows.iter().position(is_lit);
        assert_eq!(at, Some(5), "{rows:?}");
        assert_eq!(rows[5].0, "● · ·");
    }

    #[test]
    fn scrolling_by_hand_stops_following_until_the_next_track() {
        let mut pane = Pane::default();
        pane.toggle();
        assert!(pane.open && pane.following);
        pane.scroll_by(true);
        pane.scroll_by(true);
        pane.scroll_by(false);
        assert_eq!((pane.scroll, pane.following), (1, false));
        pane.restart();
        assert!(pane.following);
        assert_eq!(pane.scroll, 0);
    }

    #[test]
    fn the_words_of_a_station_are_kept_by_the_song_it_names_in_the_pane_and_in_zen() {
        let on_air = |artist: &str, title: &str| Track {
            id: TrackId::from("station:http://jazz.test/live"),
            ..Track::sample(title, artist, Duration::ZERO)
        };
        let so_what = on_air("Miles Davis", "So What");
        // Another song of the artist, and one of that name by another,
        // are other songs.
        assert_eq!(key(&so_what), key(&on_air("Miles Davis", "So What")));
        assert_ne!(key(&so_what), key(&on_air("Miles Davis", "Blue in Green")));
        assert_ne!(key(&so_what), key(&on_air("Ronny Jordan", "So What")));
        // Any other track's are kept by its id, whatever its tags.
        let file = Track::sample("Song", "Someone", Duration::from_secs(30));
        assert_eq!(key(&file), file.id);

        let mut pane = Pane::default();
        let found = Found::Sheet {
            lyrics: lyrics::plain("So what"),
            credit: Vec::new(),
        };
        pane.found.insert(key(&so_what), found);
        let zen = |pane: &mut Pane, track: &Track| {
            let buf = crate::shell::geometry::draw(60, 12, |f, area, p| {
                let (keys, at) = (Keymap::default(), Duration::ZERO);
                let as_written = Reading::default();
                render_bare(
                    f,
                    area,
                    Alignment::Center,
                    p,
                    &keys,
                    pane,
                    track,
                    at,
                    as_written,
                )
            });
            crate::shell::geometry::text(&buf)
        };
        assert!(zen(&mut pane, &so_what).contains("So what"));
        assert!(drawn(&mut pane, Some(&so_what), Duration::ZERO).contains("So what"));
        // The station alone names no song, and has no words to wait for.
        let bare = on_air("", "Jazz FM");
        let pane_drawn = drawn(&mut pane, Some(&bare), Duration::ZERO);
        assert!(pane_drawn.contains(" Jazz FM "), "{pane_drawn}");
        assert!(!pane_drawn.contains('—'), "{pane_drawn}");
        for drawn in [zen(&mut pane, &bare), pane_drawn] {
            assert!(drawn.contains("No lyrics found"), "{drawn}");
        }
    }

    #[test]
    fn the_query_carries_the_service_and_the_id_so_a_provider_can_look_it_up() {
        let mut track = Track::sample("Song", "Someone", Duration::from_secs(100));
        track.album = String::new();
        let q = query(&track, "tidal", "tidal");
        assert_eq!(q.title, "Song");
        assert!(q.album.is_none(), "an empty album is no album");
        assert_eq!(q.track.as_ref().map(|k| k.provider), Some("tidal"));
        assert_eq!(q.id_for("tidal"), Some(track.id.as_str()));

        // A second account of a server: its own lyrics are the service's.
        let q = query(&track, "plex-2", "plex");
        assert_eq!(q.track.as_ref().map(|k| k.provider), Some("plex-2"));
        assert_eq!(q.id_for("plex"), Some(track.id.as_str()));
    }

    #[test]
    fn a_sheet_listed_under_the_tracks_isrc_is_its_own_whatever_the_song_is_called_there() {
        let mut track = Track::sample("Song", "Someone", Duration::from_secs(100));
        let renamed = |code: &str| music::LyricsHit {
            title: "歌".into(),
            artist: "誰か".into(),
            isrc: music::Isrc::read(code),
            ..lyrics::catalog::hit("LrcLib", &query(&track, "own", "own"), sheet())
        };
        let (same, other) = (renamed("USRC12100001"), renamed("USRC12100002"));
        let ask = |track: &Track, hit: &music::LyricsHit| {
            let source = Arc::new(Answers(hit.clone()));
            ends_on(query(track, "own", "own"), vec![source])
        };
        assert!(matches!(ask(&track, &same), Found::Nothing), "no code");

        // As a file's tags or a service may write it.
        track.isrc = Some("us-rc1-21-00001".into());
        assert!(matches!(ask(&track, &same), Found::Sheet { .. }));
        assert!(matches!(ask(&track, &other), Found::Nothing));

        track.isrc = Some("no code".into());
        assert_eq!(query(&track, "own", "own").isrc, None);
    }

    /// An open pane on `lyrics`, and the track they are of.
    fn on(lyrics: music::Lyrics) -> (Pane, Track) {
        let track = Track::sample("Song", "Someone", Duration::from_secs(400));
        let mut pane = Pane::default();
        pane.toggle();
        let credit = vec!["Lyrics from a test".to_owned()];
        pane.found
            .insert(track.id.clone(), Found::Sheet { lyrics, credit });
        (pane, track)
    }

    /// What a pane 40 columns wide draws at `at` seconds, one string for
    /// each row inside its border.
    fn narrow((pane, track): &mut (Pane, Track), at: u64) -> Vec<String> {
        let buf = crate::shell::geometry::draw(40, 23, |f, area, p| {
            render(
                f,
                area,
                p,
                &Keymap::default(),
                pane,
                Some(track),
                Duration::from_secs(at),
                Reading::default(),
            )
        });
        let text = crate::shell::geometry::text(&buf);
        let rows = text.lines().map(|row| row.trim_matches([' ', '│']));
        // The margin and the border, over and under.
        rows.skip(2).take(19).map(str::to_owned).collect()
    }

    /// Words that take two rows of that pane, the first naming `i`.
    fn long(i: u64) -> String {
        format!(
            "Line {i} {}",
            "goes on past the edge of the pane ".repeat(2)
        )
    }

    /// Thirty lines of `words`, one every ten seconds.
    fn thirty(words: fn(u64) -> String) -> music::Lyrics {
        let lines = (0..30).map(|i| music::LyricsLine {
            start: Duration::from_secs(i * 10),
            text: words(i),
            ..Default::default()
        });
        music::Lyrics::Synced {
            lines: lines.collect(),
        }
    }

    #[test]
    fn the_line_being_sung_stays_in_the_middle_under_lines_that_wrap() {
        let rows = narrow(&mut on(thirty(long)), 205);
        assert!(rows[9].starts_with("Line 20 "), "{rows:#?}");
    }

    #[test]
    fn scrolling_by_hand_starts_from_the_rows_on_screen() {
        let mut open = on(thirty(|i| format!("Line {i}")));
        assert_eq!(narrow(&mut open, 205)[9], "Line 20");
        open.0.scroll_by(true);
        assert_eq!(narrow(&mut open, 205)[9], "Line 21", "one row further");
        // Held down past the end, then back up.
        for _ in 0..100 {
            open.0.scroll_by(true);
        }
        assert_eq!(narrow(&mut open, 205)[0], "Lyrics from a test");
        open.0.scroll_by(false);
        assert_eq!(narrow(&mut open, 205)[1], "Lyrics from a test");
    }

    #[test]
    fn a_sheet_whose_lines_wrap_scrolls_by_hand_to_its_last_row() {
        let text: Vec<String> = (0..30).map(long).collect();
        let mut open = on(lyrics::plain(text.join("\n")));
        for _ in 0..500 {
            open.0.scroll_by(true);
        }
        let rows = narrow(&mut open, 0);
        assert_eq!(rows[0], "Lyrics from a test", "{rows:#?}");
        assert!(rows[1..].iter().all(String::is_empty), "{rows:#?}");
    }
}
