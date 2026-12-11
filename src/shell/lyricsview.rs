//! The lyrics pane: what the track says, over the main pane, on `L`.
//!
//! Synced lyrics follow the position, the line being sung in the middle
//! and lit; plain ones are a page to scroll. Found through sonora's lyrics
//! providers, ranked by its own rules, and kept per track for the session.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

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
    /// By track, for the session: a track played twice is not searched
    /// twice, and skipping back lands on lyrics already in hand.
    pub found: HashMap<TrackId, Found>,
    /// Lines scrolled by hand. Synced lyrics follow the music until the
    /// user scrolls; a new track starts following again.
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

    /// Whether this track still needs a search: nothing held, or a search
    /// held that never answered.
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

    /// Back to the top, following the music, for the track that starts.
    pub fn restart(&mut self) {
        self.scroll = 0;
        self.following = true;
    }
}

/// The query sonora's providers take, from what the shell knows of a
/// track. `provider` is the account's slug and `kind` the service's, which
/// lets a provider that is the service itself look the track up by id.
pub fn query(track: &Track, provider: &'static str, kind: &'static str) -> music::LyricsQuery {
    music::LyricsQuery {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: (!track.album.is_empty()).then(|| track.album.clone()),
        duration: track.duration,
        track: Some(music::TrackKey {
            provider,
            kind,
            id: track.id.0.clone(),
        }),
    }
}

/// The providers asked, less the ones that need a signed-in service of
/// their own. Their order here is not the one their sheets are ranked by,
/// which is `SONORA_ORDER`. Kugou and NetEase, which Sonora asks once they
/// are switched on, are always asked, last in that order, as nothing here
/// switches them. Built once and kept: YouTube Music's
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
            Arc::new(lyric_sources::netease::NetEase::new(http)),
        ]
    })
}

/// What a track's lyrics are asked of: the signed-in service's own, where
/// it keeps any, then the sources every track is asked.
fn sources(own: Option<Arc<dyn music::LyricsProvider>>) -> Vec<Arc<dyn music::LyricsProvider>> {
    own.into_iter().chain(providers().iter().cloned()).collect()
}

/// Ask the service's own source, if any, and every other at once, and keep
/// the best answer.
pub async fn search(
    query: music::LyricsQuery,
    own: Option<Arc<dyn music::LyricsProvider>>,
) -> Found {
    search_in(query, sources(own)).await
}

/// The lyrics sources in the order a fresh install of Sonora prefers them,
/// by the names their providers give. Sonora keeps it in its settings,
/// which this app does not build on; a source missing from it comes last.
const SONORA_ORDER: [&str; 11] = [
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
];

/// Ask `asked` at once and keep the best answer, by Sonora's ranking as a
/// fresh install sets it: a sheet timed word by word over one timed by line, over a
/// plain one; of one kind, the source earlier in its order; then a close
/// match over a loose one.
async fn search_in(query: music::LyricsQuery, asked: Vec<Arc<dyn music::LyricsProvider>>) -> Found {
    let answers = futures::future::join_all(asked.iter().map(|p| p.search(&query))).await;
    let mut hits = Vec::new();
    let mut unanswered = false;
    for (provider, answer) in asked.iter().zip(answers) {
        match answer {
            Ok(found) => hits.extend(found),
            Err(error) => {
                unanswered = true;
                tracing::info!("lyrics: {} answered with {error:#}", provider.name());
            }
        }
    }
    if lyrics::instrumental(&query, &hits) {
        return Found::Instrumental;
    }
    let order = SONORA_ORDER.map(String::from);
    let mut ranked = lyrics::rank_with_priority(&query, hits, &order, true);
    lyrics::reshape(&mut ranked);
    match ranked.into_iter().next() {
        Some(hit) if !hit.lyrics.is_empty() => Found::Sheet {
            credit: credit(&hit),
            lyrics: hit.lyrics,
        },
        _ if unanswered => Found::Unanswered,
        _ => Found::Nothing,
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

/// The lines a synced sheet draws, the active one marked, with the
/// romanisation under a line that has one.
fn synced_lines<'a>(
    lines: &'a [music::LyricsLine],
    at: Duration,
    palette: &Palette,
) -> (Vec<Line<'a>>, Option<usize>) {
    let active = lyrics::active(lines, at);
    let mut out = Vec::with_capacity(lines.len() * 2);
    let mut active_row = None;
    for (i, line) in lines.iter().enumerate() {
        let style = match active {
            Some(a) if a == i => palette.title(),
            Some(a) if i < a => palette.subtitle(),
            _ => palette.row_unfocused(),
        };
        if active == Some(i) {
            active_row = Some(out.len());
        }
        let text = if line.text.trim().is_empty() {
            "♪"
        } else {
            line.text.as_str()
        };
        out.push(Line::from(Span::styled(text, style)));
        if let Some(romanized) = &line.romanized {
            out.push(Line::from(Span::styled(
                romanized.text.as_str(),
                palette.subtitle(),
            )));
        }
    }
    (out, active_row)
}

/// What the pane says of `found`, and the row of the line being sung.
fn body<'a>(
    found: Option<&'a Found>,
    playing: bool,
    at: Duration,
    palette: &Palette,
) -> (Vec<Line<'a>>, Option<usize>) {
    let say = |text: &'static str| (vec![Line::from(text)], None);
    match found {
        None if !playing => say("Nothing is playing."),
        None | Some(Found::Searching) => say("Looking for the words…"),
        Some(Found::Nothing) => say("No lyrics found for this track."),
        Some(Found::Unanswered) => {
            say("No lyrics found, but a source did not answer. L twice asks again.")
        }
        Some(Found::Instrumental) => say("♪ Instrumental ♪"),
        Some(Found::Sheet { lyrics, credit }) => sheet_lines(lyrics, credit, at, palette),
    }
}

/// A sheet's lines, then its credit, muted, after a blank line.
fn sheet_lines<'a>(
    lyrics: &'a music::Lyrics,
    credit: &'a [String],
    at: Duration,
    palette: &Palette,
) -> (Vec<Line<'a>>, Option<usize>) {
    let (mut lines, active) = match lyrics {
        music::Lyrics::Plain { text, .. } => (text.lines().map(Line::from).collect(), None),
        music::Lyrics::Synced { lines } => synced_lines(lines, at, palette),
    };
    lines.push(Line::from(""));
    let credit = credit
        .iter()
        .map(|l| Span::styled(l.as_str(), palette.subtitle()));
    lines.extend(credit.map(Line::from));
    (lines, active)
}

/// Draw the pane over `area`. `at` is the position in the track, which a
/// synced sheet follows.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    pane: &Pane,
    track: Option<&Track>,
    at: Duration,
) {
    let found = track.and_then(|t| pane.found.get(&t.id));
    let modal = centred(area, width(found), area.height.saturating_sub(2));
    if modal.width < 4 || modal.height < 3 {
        return;
    }
    frame.render_widget(Clear, modal);
    let title = match track {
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

    let (lines, active_row) = body(found, track.is_some(), at, palette);
    // Following: the active line sits in the middle of the pane. Scrolled
    // by hand: wherever the user put it.
    let height = inner.height as usize;
    let scroll = match (pane.following, active_row) {
        (true, Some(row)) => row.saturating_sub(height / 2),
        _ => pane.scroll.min(lines.len().saturating_sub(1)),
    };
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true })
            .scroll((scroll as u16, 0)),
        inner,
    );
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
        assert_eq!(first.len(), 7);
        assert!(
            first.iter().zip(again).all(|(a, b)| Arc::ptr_eq(a, b)),
            "a source made afresh asks again for what it was given"
        );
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

    #[test]
    fn nothing_found_while_a_source_did_not_answer_is_not_taken_for_no_lyrics() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(30));
        let ask = |asked: Vec<Arc<dyn music::LyricsProvider>>| {
            futures::executor::block_on(search_in(query(&track, "own", "own"), asked))
        };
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
        let ask = |own: Own| {
            futures::executor::block_on(search_in(query(&track, "own", "own"), vec![Arc::new(own)]))
        };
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

    fn drawn(pane: &Pane, track: Option<&Track>, at: Duration) -> String {
        drawn_in(80, pane, track, at)
    }

    fn drawn_in(width: u16, pane: &Pane, track: Option<&Track>, at: Duration) -> String {
        let buf = crate::shell::geometry::draw(width, 12, |f, area, p| {
            render(f, area, p, pane, track, at)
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
            drawn_in(120, &pane, Some(&track), Duration::ZERO)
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
        let (lines, active) = synced_lines(lines, Duration::from_secs(12), &Palette::detect());
        assert_eq!(lines.len(), 3);
        assert_eq!(active, Some(1), "ten seconds in: the second line");
    }

    #[test]
    fn the_pane_says_what_it_is_doing_and_then_what_it_found() {
        let track = Track::sample("Song", "Someone", Duration::from_secs(100));
        let mut pane = Pane::default();
        assert!(pane.wants(&track.id), "nothing held: ask");
        assert!(drawn(&pane, Some(&track), Duration::ZERO).contains("Looking"));

        pane.found.insert(track.id.clone(), Found::Instrumental);
        assert!(!pane.wants(&track.id));
        assert!(drawn(&pane, Some(&track), Duration::ZERO).contains("Instrumental"));

        let found = Found::Sheet {
            lyrics: sheet(),
            credit: Vec::new(),
        };
        pane.found.insert(track.id.clone(), found);
        let text = drawn(&pane, Some(&track), Duration::from_secs(12));
        assert!(text.contains("Second"), "{text}");
        assert!(
            text.contains("Song — Someone"),
            "headed by the track:\n{text}"
        );

        assert!(drawn(&pane, None, Duration::ZERO).contains("Nothing is playing"));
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
            let found =
                futures::executor::block_on(search_in(asked.clone(), vec![Arc::new(Answers(hit))]));
            let mut pane = Pane::default();
            pane.found.insert(track.id.clone(), found);
            drawn(&pane, Some(&track), Duration::ZERO)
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
            let found = futures::executor::block_on(search_in(asked.clone(), sources));
            pane.found.insert(track.id.clone(), found);
            drawn(&pane, Some(&track), Duration::ZERO)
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
}
