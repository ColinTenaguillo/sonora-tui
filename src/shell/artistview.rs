//! An artist's own page: their top tracks, albums, and similar artists.
//!
//! Three stacked sections, like Top results — and drawn the same way, by the
//! app's own track list and card grid rather than by a fourth renderer. The
//! sections are budgeted rather than simply stacked: a terminal has far less
//! room than a page, and the tracks are what someone opening an artist is
//! usually after, so they are reserved first and the covers take what is
//! left.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::carousel::Card;
use super::theme::Palette;
use super::{carousel, compacthead, tracklist};
use crate::catalogue::Discography;
use crate::library::{Album, ArtistPage, PageKind};

/// An artist's page as the pane holds it: the page, once it has arrived,
/// and where the user is on it. Goes onto the history whole, so coming back
/// lands where the user left.
#[derive(Debug, Default)]
pub struct Open {
    /// The page, when its reply has landed.
    pub page: Option<ArtistPage>,
    /// Which section has the selection, and where in it.
    pub section: usize,
    /// The first section that is drawn. The sections and a portrait are
    /// taller than a terminal, so it scrolls.
    pub scroll: usize,
    /// Whether the blurb is open. TIDAL's run to a page of prose, so the
    /// header shows the first lines of it and `b` opens its paragraphs.
    pub bio_open: bool,
    /// Lines of the open bio scrolled off the top.
    pub bio_scroll: u16,
    pub tracks: tracklist::TrackListState,
    /// One carousel state per card section, indexed by `Section::index` —
    /// a field each meant a new one to remember every time a section was
    /// added, and two of them went without.
    pub rows: [carousel::CarouselState; Section::ALL.len()],
    /// Whether a page of the artist's singles is on its way: they are
    /// read one page at a time.
    pub reading: bool,
}

/// How a page's header is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head {
    Whole,
    /// The blurb open, down the pane.
    Bio,
    /// Down to [`compacthead`]'s rows, the list or the sections scrolled.
    Compact,
}

impl Open {
    /// The albums, EPs and singles of the page as `records` lists them,
    /// read with a page of singles more, each row staying on its card.
    pub fn list(&mut self, records: Discography) {
        self.reading = false;
        let Some(page) = self.page.as_mut() else {
            return;
        };
        let albums = std::mem::replace(&mut page.albums, records.albums);
        let singles = std::mem::replace(&mut page.singles, records.singles);
        if !records.more {
            page.releases = None;
        }
        page.more_tracks = records.more_tracks;
        stay_on(
            &mut self.rows[Section::Albums.index()],
            &albums,
            &page.albums,
        );
        stay_on(
            &mut self.rows[Section::Singles.index()],
            &singles,
            &page.singles,
        );
    }

    /// The section the selection is in: the page's first where it is on one
    /// the page has nothing for, as on its tracks, where every page starts.
    /// None before the page has arrived, and on one with nothing at all.
    pub fn lit(&self) -> Option<Section> {
        let present = Section::present(self.page.as_ref()?);
        let wanted = Section::from_index(self.section);
        match present.contains(&wanted) {
            true => Some(wanted),
            false => present.first().copied(),
        }
    }

    /// How the header is drawn in a pane of this size: compact with the
    /// track list scrolled, as the list says, or scrolled away, unless the
    /// whole one is no taller, as that of an artist without a picture.
    pub fn head(&self, width: u16, height: u16) -> Head {
        let taller = |page| {
            let width = super::scrollbar::content_width(width);
            header_height(page, Head::Whole, width, height) > compacthead::ROWS
        };
        let compact = match self.scroll {
            0 => self.tracks.compact,
            _ => compacthead::fits(width) && self.page.as_ref().is_some_and(taller),
        };
        match (self.bio_open, compact) {
            (true, _) => Head::Bio,
            (false, true) => Head::Compact,
            (false, false) => Head::Whole,
        }
    }
}

/// The heading and the blank line under it.
pub const HEADER_ROWS: u16 = carousel::HEADING_ROWS;

/// `row` kept on the record it was on among those listed `before`, where
/// that one is among those listed `now`, and at the same place in the pane;
/// else on the last of them, where it was past it.
fn stay_on(row: &mut carousel::CarouselState, before: &[Album], now: &[Album]) {
    let lit = before.get(row.selected).map(|record| &record.id);
    let at = now.iter().position(|record| Some(&record.id) == lit);
    let at = at.unwrap_or(row.selected.min(now.len().saturating_sub(1)));
    row.offset = (row.offset + at).saturating_sub(row.selected);
    row.selected = at;
}

/// The clear line between one section and the next.
const SECTION_GAP: u16 = 1;

/// Which section holds the selection.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Tracks,
    Albums,
    /// EPs and singles, which the web client draws under the albums. An
    /// album's page keeps the album's other versions there.
    Singles,
    /// The playlists the artist put together, which Sonora draws under
    /// the records.
    Playlists,
    Similar,
    /// Records the artist appears on rather than made.
    AppearsOn,
}

impl Section {
    /// Every section: the web client's in the order it draws them, and
    /// under the records the playlists the artist put together, which the
    /// web has no row for and Sonora draws there.
    ///
    /// Fans Also Like sits between the compilations and them on the web,
    /// with Videos and Credits in between — neither of which this shows —
    /// so the two that remain keep their relative order.
    pub const ALL: [Section; 6] = [
        Section::Tracks,
        Section::Albums,
        Section::Singles,
        Section::Playlists,
        Section::Similar,
        Section::AppearsOn,
    ];

    /// The sections in the order they are drawn, skipping the ones this
    /// page has nothing for. An album's are in Sonora's order: its other
    /// versions first, then the records and the artists like it.
    pub fn present(page: &ArtistPage) -> Vec<Section> {
        let drawn = match page.kind {
            PageKind::Artist => Self::ALL,
            PageKind::Album => [
                Section::Tracks,
                Section::Singles,
                Section::Albums,
                Section::AppearsOn,
                Section::Similar,
                Section::Playlists,
            ],
        };
        drawn.into_iter().filter(|s| !s.is_empty(page)).collect()
    }

    fn is_empty(self, page: &ArtistPage) -> bool {
        match self {
            Section::Tracks => page.top_tracks.is_empty(),
            Section::Albums => page.albums.is_empty(),
            Section::Singles => page.singles.is_empty(),
            Section::Playlists => page.playlists.is_empty(),
            Section::Similar => page.similar.is_empty(),
            Section::AppearsOn => page.appears_on.is_empty(),
        }
    }

    /// What the web client heads this section with, on this kind of page:
    /// an album's rows sit in the artist's slots and are named for what
    /// they hold.
    pub fn heading(self, kind: PageKind) -> &'static str {
        match (kind, self) {
            (PageKind::Artist, Section::Tracks) => "Top Tracks",
            (PageKind::Artist, Section::Albums) => "Albums",
            (PageKind::Artist, Section::Singles) => "EP & Singles",
            (_, Section::Playlists) => "Playlists",
            (PageKind::Artist, Section::Similar) => "Fans Also Like",
            (PageKind::Artist, Section::AppearsOn) => "Appears On",
            (PageKind::Album, Section::Tracks) => "Tracks",
            (PageKind::Album, Section::Albums) => "More by the artist",
            (PageKind::Album, Section::Singles) => "Other versions",
            (PageKind::Album, Section::Similar) => "Related artists",
            (PageKind::Album, Section::AppearsOn) => "Related albums",
        }
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Section::Tracks)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// The artist's picture, name and blurb, as the web client stacks them.
///
/// Returns the rows it used, so the sections below start under it. A
/// portrait is round, as the artist cards are; the blurb is wrapped beside
/// it and cut where the picture ends, since prose that pushes the tracks
/// off the pane is worse than prose the reader can open elsewhere.
/// The artist's name, and beside it the key that plays their radio.
///
/// One line for every way the header is drawn: an artist with no
/// photograph has a radio like any other, and drawing their name alone
/// hid the key on every page TIDAL has no picture for.
///
/// `S`, not `R`: `R` plays the radio of whatever track is selected, from
/// wherever the user is, and this page's own radio moved aside for it.
fn heading_line<'a>(page: &'a ArtistPage, following: bool, palette: &Palette) -> Line<'a> {
    let mut spans = vec![ratatui::text::Span::styled(
        page.name.clone(),
        palette.artist_name(),
    )];
    // "23.8K fans" under the name on the web; beside it here, where the
    // one line is. Followed artists say so, which is what `F` toggles.
    if let Some(fans) = page.fans {
        spans.push(ratatui::text::Span::styled(
            format!("   {} fans", compact(fans)),
            palette.subtitle(),
        ));
    }
    match (page.kind, following) {
        (PageKind::Artist, true) => spans.push(ratatui::text::Span::styled(
            "   following",
            palette.subtitle(),
        )),
        // An album in the favourites carries the heart every other
        // favourite does, with the space kitty needs to draw it full size.
        (PageKind::Album, true) => spans.push(ratatui::text::Span::styled(
            format!(" {} ", super::icons::favourite()),
            palette.mark(),
        )),
        (_, false) => {}
    }
    Line::from(spans)
}

/// The rows of text a page is headed by on `width` columns: its name, and
/// around an album's what Sonora says of the album, the copyright lines
/// included: under the tracks as Sonora has them, they would stand past
/// the fold of nearly every terminal. No more than `rows`, the name first.
fn head_lines<'a>(
    page: &'a ArtistPage,
    following: bool,
    (width, rows): (u16, u16),
    palette: &Palette,
) -> Vec<Line<'a>> {
    let name = heading_line(page, following, palette);
    if page.kind == PageKind::Artist || rows < 2 {
        return vec![name];
    }
    let said = |text: &str| Line::styled(carousel::truncate(text, width), palette.subtitle());
    let mut lines = vec![name];
    if let Some(about) = &page.about {
        let kind = palette.subtitle().add_modifier(Modifier::BOLD);
        lines.insert(0, Line::styled(about.kind.to_uppercase(), kind));
    }
    lines.extend(facts(page, width).iter().map(|row| said(row)));
    let notices = page.about.iter().flat_map(|about| &about.notices);
    for (at, notice) in notices.enumerate() {
        if at == 0 {
            lines.push(Line::default());
        }
        lines.push(said(notice));
    }
    lines.truncate(rows.into());
    lines
}

/// Who an album is by, when it came out, how many songs it has and how
/// long they run, in rows of `width` columns: one that does not fit its
/// row starts the next whole.
fn facts(page: &ArtistPage, width: u16) -> Vec<String> {
    let about = page.about.as_ref();
    // Counted from the list, so a file deleted from it is no longer.
    let count = page.top_tracks.len() + about.map_or(0, |about| about.unlisted);
    let songs = match count {
        1 => "1 song".to_owned(),
        _ => format!("{count} songs"),
    };
    let length = crate::domain::running(&page.top_tracks);
    let facts = [
        about.map(|about| about.artist.clone()),
        about.and_then(|about| Some(about.released?.to_string())),
        (count > 0).then_some(songs),
        (!length.is_zero()).then(|| runtime(length)),
    ];
    let mut rows: Vec<String> = Vec::new();
    for fact in facts.into_iter().flatten().filter(|fact| !fact.is_empty()) {
        match rows.last_mut() {
            Some(row) if carousel::wide(row) + 3 + carousel::wide(&fact) <= width.into() => {
                row.push_str(" · ");
                row.push_str(&fact);
            }
            _ => rows.push(fact),
        }
    }
    rows
}

/// How long a whole album runs, in words as Sonora writes it: "46m 15s",
/// or "1h 2m" past an hour. "46:15" would read as a track's.
fn runtime(length: std::time::Duration) -> String {
    let seconds = length.as_secs();
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    match (hours, minutes) {
        (0, 0) => format!("{seconds}s"),
        (0, _) => format!("{minutes}m {}s", seconds % 60),
        _ => format!("{hours}h {minutes}m"),
    }
}

/// A count the way the web writes it: 3701 as "3.7K", 1.2M past a million,
/// and under a thousand as it is.
pub(super) fn compact(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}K", n as f64 / 1_000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

/// Where the header's parts go and how tall it is.
///
/// Worked out once, without drawing, so the keys can count the tracks
/// under the header the way the renderer draws them: the two used to do
/// this arithmetic apart and disagreed on where the list started.
struct Header {
    /// The portrait's rows and columns, when there is a picture and room.
    portrait: Option<(u16, u16)>,
    /// Where the name and blurb start, as an offset from the left, and the
    /// columns they have.
    text: Option<(u16, u16)>,
    /// Lines of blurb drawn.
    bio: Option<u16>,
    height: u16,
}

fn header_layout(page: &ArtistPage, bio_open: bool, width: u16, height: u16) -> Header {
    // Down the pane when it is open, under the name and a blank, with a row
    // for the keys that scroll it. The whole of one of these is a page of
    // prose; the header is not where a page of prose belongs unless it was
    // asked for.
    let open = (bio_open && page.bio.is_some())
        .then(|| height.saturating_sub(3))
        .filter(|lines| *lines > 0);
    let rows = PORTRAIT_ROWS.min(height);
    let cols = carousel::square_width(rows).min(width);
    if page.picture.is_none() || rows < 2 || cols == 0 {
        return bare_header(page, open, width, height);
    }
    let portrait = Some((rows, cols));
    let text_x = cols + 2;
    if text_x >= width {
        if open.is_some() {
            return bare_header(page, open, width, height);
        }
        return Header {
            portrait,
            text: None,
            bio: None,
            height: rows + 1,
        };
    }
    let text_w = width - text_x;
    let text = Some((text_x, text_w));
    let bio = match bio_open {
        true => open,
        // Shut, as much of it as stands beside the portrait.
        false => (page.bio.is_some() && rows > 2).then(|| rows - 2),
    };
    Header {
        portrait,
        text,
        bio,
        height: open.map_or(rows, |lines| rows.max(lines + 3)) + 1,
    }
}

/// The header without a picture: the name alone, over the first lines of the
/// biography, or the `open` ones of it.
fn bare_header(page: &ArtistPage, open: Option<u16>, width: u16, height: u16) -> Header {
    // What the blank row under it, the list's own head and a first song
    // leave of the pane, and no taller than a page with its picture.
    let rows = height.saturating_sub(1 + tracklist::HEADER_ROWS + tracklist::ROW_HEIGHT);
    let rows = rows.min(PORTRAIT_ROWS);
    let said = head_lines(page, false, (width, rows), &Palette::default()).len() as u16;
    let bio = open.or_else(|| {
        // Under a name alone: an album has its artist and year there.
        let bio = page.bio.as_ref().filter(|_| said == 1)?;
        let lines = bio_rows(blurb(bio, false), width);
        Some(lines.min(rows.saturating_sub(2))).filter(|lines| *lines > 0)
    });
    Header {
        portrait: None,
        text: Some((0, width)),
        bio,
        height: bio.map_or(said, |lines| 2 + lines + u16::from(open.is_some())) + 1,
    }
}

/// How many wrapped lines of the open blurb lie past the pane, which is
/// as far as `j` scrolls it. Zero for one that fits, or a page without one.
pub fn bio_overflow(page: &ArtistPage, width: u16, height: u16) -> u16 {
    // Beside the scrollbar's column, as `layout` and the renderer count.
    let width = super::scrollbar::content_width(width);
    bio_cut(page, &header_layout(page, true, width, height), true)
}

/// How many wrapped lines of the blurb, `open` or shut, lie past those
/// `header` draws.
fn bio_cut(page: &ArtistPage, header: &Header, open: bool) -> u16 {
    match (header.text, header.bio, page.bio.as_ref()) {
        (Some((_, width)), Some(lines), Some(bio)) => {
            bio_rows(blurb(bio, open), width).saturating_sub(lines)
        }
        _ => 0,
    }
}

/// The blurb as the header draws it: its paragraphs once `open`, and shut
/// one running text, as in Sonora, so that its line breaks take none of the
/// few lines there are for it. Its lines are joined as they are: the spaces
/// that hold two words together stay.
fn blurb(bio: &crate::library::Prose, open: bool) -> Text<'_> {
    if open {
        return slanted(bio).into();
    }
    let lines = bio.text().lines().filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ").into()
}

/// The blurb's lines, with what its service set in italics slanted: the
/// titles in one of Apple's.
fn slanted(bio: &crate::library::Prose) -> Vec<Line<'_>> {
    let (text, italic) = (bio.text(), Style::new().add_modifier(Modifier::ITALIC));
    let (mut next, mut ahead) = (0, bio.slanted());
    let lines = text.split('\n').map(|line| {
        let (start, end) = (next, next + line.len());
        next = end + 1;
        // They come in order: one that ends before this line is behind for
        // good, and a long text is not searched again at each line.
        let behind = ahead.iter().take_while(|stretch| stretch.end <= start);
        ahead = &ahead[behind.count()..];
        let (mut spans, mut drawn) = (Vec::new(), start);
        for stretch in ahead.iter().take_while(|stretch| stretch.start < end) {
            let (from, to) = (stretch.start.max(drawn), stretch.end.min(end));
            spans.push(Span::raw(&text[drawn..from]));
            spans.push(Span::styled(&text[from..to], italic));
            drawn = to;
        }
        spans.push(Span::raw(&text[drawn..end]));
        Line::from(spans)
    });
    lines.collect()
}

/// How many lines the blurb wraps to in `width` columns. Counted as they
/// are drawn: a line break ends one short, and a Japanese letter takes two
/// columns.
pub(super) fn bio_rows(said: Text<'_>, width: u16) -> u16 {
    let lines = Paragraph::new(said)
        .wrap(ratatui::widgets::Wrap { trim: true })
        .line_count(width);
    u16::try_from(lines).unwrap_or(u16::MAX)
}

/// The rows the header takes at this size.
pub fn header_height(page: &ArtistPage, head: Head, width: u16, height: u16) -> u16 {
    match head {
        Head::Compact => compacthead::ROWS,
        _ => header_layout(page, head == Head::Bio, width, height).height,
    }
}

/// The page's compact header: the tracks' filter box in it while they are
/// on screen.
fn render_compact<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    view: &View<'_>,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let page = view.page;
    let about = |width| match page.kind {
        PageKind::Album => facts(page, width),
        PageKind::Artist => {
            let fans = page.fans.map(|n| format!("{} fans", compact(n)));
            let following = view.following.then(|| "following".to_owned());
            fans.into_iter().chain(following).collect()
        }
    };
    let tracks = view.tracks;
    let head = compacthead::Head {
        cover: page.picture.as_deref(),
        round: page.kind == PageKind::Artist && page.picture.is_some(),
        name: &page.name,
        style: palette.artist_name(),
        liked: page.kind == PageKind::Album && view.following,
        about: &about,
        filter: (view.scroll == 0).then_some((FILTER_HINT, &tracks.filter, view.filtering)),
    };
    compacthead::render(frame, area, palette, &head, draw_cover);
}

fn render_header<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    view: &View<'_>,
    draw_cover: &mut F,
) -> u16
where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let (page, bio_open, bio_scroll) = (view.page, view.head == Head::Bio, view.bio_scroll);
    let header = header_layout(page, bio_open, area.width, area.height);
    if let Some((rows, cols)) = header.portrait {
        // A face is round, a record sleeve square -- and each stands in
        // with the shape it will have.
        carousel::cover_or_stand_in(
            frame,
            Rect {
                width: cols,
                height: rows,
                ..area
            },
            palette,
            page.picture.as_deref(),
            page.kind == PageKind::Artist,
            Some(&page.name),
            draw_cover,
        );
    }
    let Some((x, text_w)) = header.text else {
        return header.height;
    };
    let text_x = area.x + x;
    // The last row is the blank one over the sections.
    let rows = header.height - 1;
    let lines = head_lines(page, view.following, (text_w, rows), palette);
    frame.render_widget(
        Paragraph::new(lines),
        Rect {
            x: text_x,
            y: area.y,
            width: text_w,
            height: rows,
        },
    );
    if let (Some(lines), Some(bio)) = (header.bio, page.bio.as_ref()) {
        frame.render_widget(
            Paragraph::new(blurb(bio, bio_open))
                .style(palette.subtitle())
                .wrap(ratatui::widgets::Wrap { trim: true })
                .scroll((if bio_open { bio_scroll } else { 0 }, 0)),
            Rect {
                x: text_x,
                y: area.y + 2,
                width: text_w,
                height: lines,
            },
        );
        // Only worth offering when there is more than what is drawn: a short
        // blurb that already fits points at a key that would change nothing.
        if bio_cut(page, &header, bio_open) > 0 {
            let hint = if bio_open {
                "  {j}/{k} to scroll, {b} to close"
            } else {
                "  {b} for more"
            };
            frame.render_widget(
                Paragraph::new(Line::styled(view.keymap.fill(hint), palette.accent_text())),
                Rect {
                    x: text_x,
                    y: area.y + 2 + lines,
                    width: text_w,
                    height: 1,
                },
            );
        }
    }
    header.height
}

/// How tall the artist's portrait is.
///
/// The same height a card's cover gets: an artist's page leads with the
/// picture on the web, and anything shorter reads as a thumbnail rather
/// than a portrait.
const PORTRAIT_ROWS: u16 = carousel::COVER_HEIGHT;

/// The cards a section shows.
///
/// Empty for `Tracks`, which is a list of tracks rather than a row of
/// covers: the callers that draw or open a section skip it before asking,
/// and the sideways move reads the empty length as nothing to scroll.
pub fn cards(page: &ArtistPage, section: Section) -> Vec<Card> {
    match section {
        Section::Albums => page.albums.iter().map(carousel::album_card).collect(),
        Section::Singles => (page.singles.iter())
            .map(|record| Card {
                // Said of a version alone, as in Sonora: a clean and an
                // explicit one often have one name between them.
                explicit: page.kind == PageKind::Album && record.explicit,
                ..carousel::album_card(record)
            })
            .collect(),
        Section::Playlists => (page.playlists.iter())
            .map(carousel::playlist_card)
            .collect(),
        Section::AppearsOn => page.appears_on.iter().map(carousel::album_card).collect(),
        Section::Similar => page.similar.iter().map(carousel::artist_card).collect(),
        Section::Tracks => Vec::new(),
    }
}

/// Lines of text under a section's covers: a record's artist and year,
/// an artist's name alone.
fn card_lines(section: Section) -> u16 {
    match section {
        Section::Similar => 1,
        _ => 3,
    }
}

pub struct View<'a> {
    /// What the keys its hints name were moved to.
    pub keymap: &'a super::keymap::Keymap,
    /// The heart on a favourited record among the sections.
    pub liked: carousel::Liked<'a>,
    pub page: &'a ArtistPage,
    /// Whether the account follows the artist or has the album, drawn in
    /// the heading: from the favourites as they are now, as `F` reads
    /// them, since the page itself does not say.
    pub following: bool,
    pub section: Section,
    pub tracks: &'a tracklist::TrackListState,
    /// Whether the filter box under the Tracks heading has the keyboard.
    pub filtering: bool,
    /// One per card section, indexed by `Section::index`.
    ///
    /// A carousel, not a grid: these are one row of covers that scrolls
    /// sideways, and a grid scrolls by whole rows — so a section of one row
    /// could never scroll at all, and the cards past the pane's edge were
    /// unreachable.
    pub rows: &'a [carousel::CarouselState; Section::ALL.len()],
    /// The first section drawn. The sections and a portrait come to more
    /// than a terminal holds, so the page scrolls rather than budgeting
    /// them all into one screen — which left the tracks showing one row of
    /// five under a full set of covers.
    pub scroll: usize,
    /// How the header is drawn. Beside the portrait the blurb gets six
    /// lines, which is a paragraph of the several TIDAL writes — 2Pac's runs
    /// to a page — so `b` opens the rest rather than the page carrying it all.
    pub head: Head,
    /// How many lines of the open blurb are scrolled off the top: the
    /// longest run to a page and a half, which no pane holds at once.
    pub bio_scroll: u16,
    pub favourites: &'a super::Kept,
    pub playing: Option<crate::domain::TrackId>,
    pub tier: super::nowplaying::Tier,
}

pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    view: View<'_>,
    mut draw_cover: F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    if area.width == 0 || area.height == 0 {
        return;
    }
    // A column on the right for the scrollbar, so a row's last card does not
    // run under it. Taken whether or not the bar is drawn, or the layout
    // would shift as soon as the page grew past one screen. `layout` takes
    // the same column off, so the keys count beside it too.
    // What the filter keeps, in the sort's order: the list drawn, and what
    // the sections under it are laid out against.
    let shown = tracklist::visible(&view.page.top_tracks, view.tracks, view.favourites);
    let laid = layout(
        view.page,
        shown.len(),
        view.scroll,
        view.head,
        area.width,
        area.height,
    );
    let full = area;
    let area = super::scrollbar::reserve(area);
    let bottom = area.y + area.height;

    // The header stays put while the sections scroll under it, as the
    // banner over an opened radio does: the cover and the name are what
    // says which page this is, and they went with the first section.
    // Where the sections start under it is `layout`'s to say.
    let list_top = list_top(view.head);
    if view.head == Head::Compact {
        render_compact(frame, area, palette, &view, &mut draw_cover);
    } else {
        render_header(frame, area, palette, &view, &mut draw_cover);
    }
    for (section, offset, wants) in laid {
        let y = area.y + offset;
        // The section at the bottom shows as much of itself as fits and is
        // cut by the pane's edge, the way a row of the home page is.
        let height = wants.min(bottom - y);
        if section == Section::Tracks {
            if view.head != Head::Compact {
                render_tracks_top(frame, Rect { y, height, ..area }, palette, &view);
            }
            if height <= list_top {
                continue;
            }
            tracklist::render(
                frame,
                Rect {
                    y: y + list_top,
                    height: height - list_top,
                    ..area
                },
                palette,
                tracklist::TrackList {
                    labels: tracklist::Labels::TRACKS,
                    filtering: false,
                    favourites: view.favourites,
                    tracks: &shown,
                    state: view.tracks,
                    focused: view.section == Section::Tracks,
                    playing: view.playing.clone(),
                    tier: view.tier,
                    banner: None,
                    chrome: tracklist::Chrome::Bare,
                },
                &mut draw_cover,
            );
        } else {
            carousel::render(
                frame,
                Rect { y, height, ..area },
                palette,
                carousel::Row {
                    heading: section.heading(view.page.kind),
                    cards: &cards(view.page, section),
                    state: &view.rows[section.index()],
                    focused: view.section == section,
                    always_more: true,
                    liked: view.liked,
                },
                &mut draw_cover,
            );
        }
    }

    // The page scrolls by section, so the bar measures sections: how many
    // there are, how many are scrolled past, how many are drawn whole.
    super::scrollbar::render(
        frame,
        area,
        palette,
        Section::present(view.page).len(),
        view.scroll,
        sections_in_view(
            view.page,
            shown.len(),
            view.scroll,
            view.head,
            full.width,
            full.height,
        ),
    );
}

/// What its filter box says with nothing typed.
const FILTER_HINT: &str = "Filter tracks";

/// The track list's heading and its filter box, over the list in `area`.
fn render_tracks_top(frame: &mut Frame, area: Rect, palette: &Palette, view: &View<'_>) {
    carousel::render_heading(
        frame,
        Rect { height: 1, ..area },
        palette,
        Section::Tracks.heading(view.page.kind),
        view.section == Section::Tracks,
        view.page.more_tracks,
        false,
    );
    // The box the Tracks view filters with, a blank under the heading, so
    // typing to filter reads the same on every page.
    super::inputbox::render(
        frame,
        Rect {
            y: area.y + 2,
            height: super::inputbox::HEIGHT.min(area.height.saturating_sub(2)),
            ..area
        },
        palette,
        FILTER_HINT,
        &view.tracks.filter,
        view.filtering,
    );
}

/// The rows over the track list: its heading, a blank, the filter box and
/// a blank, as the Tracks view stacks them. None under the compact header,
/// which has the box.
fn list_top(head: Head) -> u16 {
    match head {
        Head::Compact => 0,
        _ => super::inputbox::HEADED_ROWS,
    }
}

/// Rows a section wants: a card section's heading, the blank under it and
/// its cards; the track list's heading, column headers and every row.
/// `shown` is the rows the list draws, which is fewer than the page's
/// tracks while a filter is typed; none leave the room of one, where that
/// is said.
fn section_rows(section: Section, shown: usize, head: Head) -> u16 {
    match section {
        Section::Tracks => {
            list_top(head)
                + tracklist::header_rows_of(None, tracklist::Chrome::Bare)
                + shown.max(1) as u16 * tracklist::ROW_HEIGHT
        }
        s => HEADER_ROWS + carousel::card_height(card_lines(s)),
    }
}

/// Where each section from the scroll lands in a pane this size: the
/// section, its top as an offset from the pane's, and the rows it wants.
/// `width` and `height` are the whole pane's; the scrollbar's column is
/// taken off here.
///
/// The page is laid out as the web lays it: the header, the whole list,
/// then the card sections one under the other, and the pane's edge cuts
/// whatever it reaches — a list longer than the pane scrolls within it,
/// and the sections past the fold come up when the selection moves into
/// them. The renderer draws from this and the keys count from it, so a
/// section the keys land on is one the renderer drew. Capping the list at
/// half the pane, or pinning the sections to its foot, left the one thing
/// the web never shows: blank pane between a list and what follows it.
pub fn layout(
    page: &ArtistPage,
    shown: usize,
    scroll: usize,
    head: Head,
    width: u16,
    height: u16,
) -> Vec<(Section, u16, u16)> {
    // Beside the scrollbar's column, which the renderer holds back.
    let width = super::scrollbar::content_width(width);
    // Under the header, which stays put while the sections scroll.
    let mut y = header_height(page, head, width, height);
    let mut out = Vec::new();
    for (k, section) in Section::present(page).into_iter().enumerate().skip(scroll) {
        if k > scroll {
            y += SECTION_GAP;
        }
        if y >= height {
            break;
        }
        let wants = section_rows(section, shown, head);
        out.push((section, y, wants));
        y += wants;
    }
    out
}

/// The rows the track list is drawn in, under its heading and box, or zero
/// when it is scrolled off the page. What the keys scroll the list against.
pub fn tracks_height(
    page: &ArtistPage,
    shown: usize,
    scroll: usize,
    head: Head,
    width: u16,
    height: u16,
) -> u16 {
    layout(page, shown, scroll, head, width, height)
        .into_iter()
        .find(|(s, _, _)| *s == Section::Tracks)
        .map_or(0, |(_, y, wants)| {
            let top = list_top(head);
            (wants - top).min(height.saturating_sub(y + top))
        })
}

/// How many sections from the scroll are drawn whole, so a move into one
/// that is cut off, or below the fold, scrolls the page up to it.
pub fn sections_in_view(
    page: &ArtistPage,
    shown: usize,
    scroll: usize,
    head: Head,
    width: u16,
    height: u16,
) -> usize {
    layout(page, shown, scroll, head, width, height)
        .into_iter()
        .filter(|(_, y, wants)| y + wants <= height)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Track;
    use crate::shell::geometry;
    use std::time::Duration;

    /// An album's page with all its service says of it.
    fn an_album() -> ArtistPage {
        let length = Duration::from_secs(1387);
        ArtistPage {
            kind: PageKind::Album,
            name: "Kind of Blue".into(),
            about: Some(crate::library::AboutAlbum {
                kind: "Album",
                artist: "Miles Davis".into(),
                released: Some(crate::library::Day {
                    year: 1959,
                    month: Some(8),
                    day: Some(17),
                }),
                unlisted: 0,
                notices: vec!["© 1959 Columbia".into(), "℗ 1959 Sony".into()],
            }),
            top_tracks: ["So What", "Blue in Green"]
                .map(|title| Track::sample(title, "Miles Davis", length))
                .into(),
            ..ArtistPage::default()
        }
    }

    /// The rows over an album's tracks, right of column `from`.
    fn head(page: &ArtistPage, from: usize) -> Vec<String> {
        let text = geometry::text(&draw_page(page, 40));
        let rows = text.lines().map(|row| row.chars().skip(from).collect());
        let rows = rows.map(|row: String| row.trim_end().to_owned());
        rows.take_while(|row| row != "Tracks").collect()
    }

    #[test]
    fn an_album_s_page_says_what_it_is_whose_when_how_long_and_its_notices() {
        let mut page = an_album();
        let said = [
            "ALBUM",
            "Kind of Blue",
            "Miles Davis · Aug 17, 1959 · 2 songs · 46m 14s",
            "",
            "© 1959 Columbia",
            "℗ 1959 Sony",
            "",
        ];
        assert_eq!(head(&page, 0), said, "over the tracks without a cover");
        page.picture = Some("http://x".into());
        let beside = usize::from(carousel::square_width(PORTRAIT_ROWS)) + 2;
        assert_eq!(head(&page, beside)[..said.len()], said, "beside its cover");
    }

    #[test]
    fn an_album_whose_songs_claim_more_than_a_length_holds_is_drawn_all_the_same() {
        let mut page = an_album();
        for track in &mut page.top_tracks {
            track.duration = Duration::MAX;
        }
        let facts = &head(&page, 0)[2];
        let counted = "Miles Davis · Aug 17, 1959 · 2 songs · ";
        assert!(facts.starts_with(counted), "{facts}");
    }

    #[test]
    fn an_album_s_page_leaves_out_what_its_service_does_not_say() {
        let mut page = an_album();
        page.about = Some(crate::library::AboutAlbum {
            kind: "Single",
            ..Default::default()
        });
        page.top_tracks.truncate(1);
        page.top_tracks[0].duration = Duration::from_secs(3725);
        let said = ["SINGLE", "Kind of Blue", "1 song · 1h 2m", ""];
        assert_eq!(head(&page, 0), said);
    }

    #[test]
    fn an_album_listing_no_song_says_neither_their_number_nor_their_length() {
        let mut page = an_album();
        page.top_tracks.clear();
        assert_eq!(facts(&page, 80), ["Miles Davis · Aug 17, 1959"]);
        assert!(facts(&ArtistPage::default(), 80).is_empty());
        page.about.as_mut().expect("what it says").unlisted = 2;
        let counted = ["Miles Davis · Aug 17, 1959 · 2 songs"];
        assert_eq!(facts(&page, 80), counted, "those it counts and lists not");
    }

    #[test]
    fn an_artist_s_page_is_headed_by_their_name_alone() {
        let page = page();
        let said = head_lines(&page, false, (80, 8), &Palette::detect());
        assert_eq!(said.len(), 1, "not how many of their songs it shows");
    }

    #[test]
    fn an_album_s_notices_stop_where_its_cover_would_and_stay_in_the_pane() {
        let mut page = an_album();
        let about = page.about.as_mut().expect("what it says");
        about.notices = (1..=9).map(|n| format!("© Notice {n}")).collect();
        for picture in [None, Some("http://x".into())] {
            page.picture = picture;
            let text = geometry::text(&draw_page(&page, 40));
            assert!(text.contains("© Notice 4"), "{text}");
            assert!(!text.contains("© Notice 5"), "{text}");
        }
    }

    #[test]
    fn an_album_s_head_leaves_a_short_pane_its_first_song() {
        let page = an_album();
        for height in 12..30 {
            let text = geometry::text(&draw_page(&page, height));
            assert!(text.contains("Kind of Blue"), "{height} rows:\n{text}");
            assert!(text.contains("So What"), "{height} rows:\n{text}");
        }
        let text = geometry::text(&draw_page(&page, 15));
        assert!(text.contains("2 songs"), "what fits is said:\n{text}");
    }

    #[test]
    fn what_an_album_s_page_says_wraps_whole_where_the_pane_is_narrow() {
        let rows = |width| facts(&an_album(), width);
        assert_eq!(rows(46).len(), 1, "it fits to the column");
        assert_eq!(
            rows(45),
            ["Miles Davis · Aug 17, 1959 · 2 songs", "46m 14s"]
        );
        assert_eq!(
            rows(15),
            ["Miles Davis", "Aug 17, 1959", "2 songs", "46m 14s"]
        );
    }

    #[test]
    fn the_length_of_an_album_is_in_words() {
        let words = [
            (59, "59s"),
            (60, "1m 0s"),
            (3599, "59m 59s"),
            (3600, "1h 0m"),
        ];
        for (seconds, said) in words {
            assert_eq!(runtime(Duration::from_secs(seconds)), said);
        }
    }

    #[test]
    fn a_favourite_albums_heart_is_followed_by_a_space_in_its_style() {
        // kitty shrinks a nerd-font glyph wider than its cell unless a
        // space follows it, and the space has to carry the heart's DIM.
        let fixed = crate::shell::icons::Fixed::at(true);
        let page = ArtistPage {
            kind: PageKind::Album,
            name: "Kind of Blue".into(),
            ..ArtistPage::default()
        };
        let buf = geometry::draw(40, 1, |f, area, palette| {
            f.render_widget(Paragraph::new(heading_line(&page, true, palette)), area)
        });
        let heart = geometry::find(&buf, crate::shell::icons::favourite()).expect("the heart");
        let next = &buf[(heart.end, 0)];
        assert!(
            next.symbol() == " " && next.style() == buf[(heart.start, 0)].style(),
            "the heart is followed by {next:?}\n{}",
            geometry::text(&buf)
        );
        drop(fixed);
    }

    /// A page with something in every section, as a real one has.
    fn full_page() -> ArtistPage {
        let album = |i: u64, title: &str| crate::library::Album {
            id: (i).to_string(),
            title: title.into(),
            artist: "Daft Punk".into(),
            artists: Vec::new(),
            year: Some("2001".into()),
            cover: None,
            track_count: 10,
            explicit: false,
            released: None,
            added: None,
        };
        ArtistPage {
            id: (0).to_string(),
            fans: None,
            kind: PageKind::Artist,
            name: "Daft Punk".into(),
            about: None,
            rail: None,
            picture: Some("http://x".into()),
            bio: Some("A duo from Paris.".into()),
            top_tracks: (0..4)
                .map(|i| {
                    Track::sample(&format!("Track {i}"), "Daft Punk", Duration::from_secs(200))
                })
                .collect(),
            more_tracks: true,
            albums: (0..3).map(|i| album(i, &format!("Album {i}"))).collect(),
            singles: (0..3)
                .map(|i| album(10 + i, &format!("Single {i}")))
                .collect(),
            appears_on: (0..3)
                .map(|i| album(20 + i, &format!("Compilation {i}")))
                .collect(),
            similar: (0..3)
                .map(|i| crate::library::Artist {
                    id: (i).to_string(),
                    name: format!("Artist {i}"),
                    picture: None,
                    added: None,
                })
                .collect(),
            playlists: (0..3)
                .map(|i| crate::library::Playlist::sample(&format!("Playlist {i}"), 3))
                .collect(),
            releases: None,
        }
    }

    #[test]
    fn a_row_stays_on_its_card_when_a_page_of_singles_goes_above_it() {
        let named = |names: &[&str]| -> Vec<Album> {
            let record = |name: &&str| Album {
                id: (*name).into(),
                title: (*name).into(),
                ..full_page().albums.remove(0)
            };
            names.iter().map(record).collect()
        };
        let mut open = Open {
            page: Some(ArtistPage {
                albums: named(&["a", "b"]),
                singles: named(&["x", "y", "z"]),
                ..full_page()
            }),
            reading: true,
            ..Default::default()
        };
        let (albums, singles) = (Section::Albums.index(), Section::Singles.index());
        let on = |selected, offset| carousel::CarouselState { offset, selected };
        (open.rows[albums], open.rows[singles]) = (on(1, 0), on(2, 1));
        open.list(Discography {
            albums: named(&["b", "a"]),
            singles: named(&["new", "newer", "x", "y", "z"]),
            more: true,
            more_tracks: false,
        });
        // On the same cards, as far from the left of the pane as before.
        let at = |open: &Open, row: usize| (open.rows[row].selected, open.rows[row].offset);
        assert_eq!((at(&open, albums), at(&open, singles)), ((0, 0), (4, 3)));
        assert!(!open.reading);
        // Its card gone, a row is on the last one left.
        open.list(Discography {
            albums: named(&["b", "a"]),
            singles: named(&["newer"]),
            more: true,
            more_tracks: false,
        });
        assert_eq!(at(&open, singles), (0, 0));
        assert_eq!(at(&open, albums), (0, 0));
    }

    #[test]
    fn every_section_the_web_shows_is_drawn() {
        // The EPs and the compilations were once fetched and never shown.
        let p = full_page();
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(120, 100, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        });
        let text = geometry::text(&buf);
        for section in Section::ALL {
            assert!(
                text.contains(section.heading(PageKind::Artist)),
                "{:?} is drawn:\n{text}",
                section.heading(PageKind::Artist)
            );
        }
        // The playlists the artist put together come after their records,
        // as on Sonora's page.
        let row = |card: &str| geometry::find(&buf, card).expect(card).row;
        assert!(row("Single 0") < row("Playlist 0"), "{text}");
        assert!(row("Playlist 0") < row("Compilation 0"), "{text}");
    }

    #[test]
    fn the_headings_are_the_ones_the_web_uses() {
        // Read off the running client: "Top Tracks", not "Tracks"; "Fans
        // Also Like", not "Similar artists".
        assert_eq!(Section::Tracks.heading(PageKind::Artist), "Top Tracks");
        assert_eq!(Section::Albums.heading(PageKind::Artist), "Albums");
        assert_eq!(Section::Singles.heading(PageKind::Artist), "EP & Singles");
        assert_eq!(Section::Similar.heading(PageKind::Artist), "Fans Also Like");
        assert_eq!(Section::AppearsOn.heading(PageKind::Artist), "Appears On");
        // Sonora's own heading: the web has no such row.
        assert_eq!(Section::Playlists.heading(PageKind::Artist), "Playlists");
    }

    #[test]
    fn the_header_leads_with_the_picture_and_the_blurb() {
        // The web page leads with a portrait, the name beside it and the
        // artist's own blurb under that.
        let p = full_page();
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let asked = std::cell::RefCell::new(Vec::<(u16, super::super::artwork::Shape)>::new());
        let buf = geometry::draw(120, 60, |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_f, a, _url, shape| {
                    asked.borrow_mut().push((a.height, shape));
                    false
                },
            )
        });
        let text = geometry::text(&buf);
        assert!(text.contains("Daft Punk"), "the name:\n{text}");
        assert!(text.contains("A duo from Paris"), "and the blurb:\n{text}");

        let first = asked
            .borrow()
            .first()
            .copied()
            .expect("a cover was asked for");
        assert_eq!(
            first.1,
            super::super::artwork::Shape::Round,
            "the portrait is round, as an artist's cards are"
        );
        assert!(first.0 > 1, "and a portrait rather than a thumbnail");
    }

    #[test]
    fn the_portrait_stands_in_with_a_disc_rather_than_a_square() {
        // Reported as a flash on opening an artist: the placeholder was a
        // filled rectangle, so the pane showed a grey square that turned
        // round the moment the photo arrived. The photo is masked to a
        // circle, so what stands in for it has to be one too.
        let p = full_page();
        let tracks = super::tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(80, 24, |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                // Nothing drawn, which is the pane while the download is
                // still in flight.
                |_f, _a, _url, _shape| false,
            )
        });

        // The corners of the portrait's own box: a disc leaves them clear,
        // a rectangle fills them.
        let filled = |x: u16, y: u16| {
            crate::shell::geometry::is_disc(&buf, x, y, Palette::detect().placeholder)
        };
        let rows = PORTRAIT_ROWS;
        let width = carousel::square_width(rows);
        assert!(
            width >= 4 && rows >= 4,
            "the portrait is big enough to test"
        );

        assert!(
            !filled(0, 0),
            "the top-left corner is painted, so this is a square:\n{}",
            geometry::text(&buf)
        );
        assert!(
            !filled(width - 1, 0),
            "the top-right corner is painted:\n{}",
            geometry::text(&buf)
        );
        // And the body of it is filled, or nothing stood in at all. Read
        // near the left edge rather than the centre: the initial sits in
        // the middle, and its own colour is the text's rather than the
        // disc's.
        assert!(
            filled(1, rows / 2),
            "the body of the disc is not painted, so nothing stood in:\n{}",
            geometry::text(&buf)
        );
    }

    #[test]
    fn a_section_scrolls_sideways_through_its_cards() {
        // These were drawn as grids, which scroll by whole rows — so a
        // section one row tall could never scroll at all and the cards past
        // the pane's edge were unreachable.
        let mut p = full_page();
        p.albums = (0..30)
            .map(|i| crate::library::Album {
                id: (i).to_string(),
                title: format!("Album {i}"),
                artist: "Daft Punk".into(),
                artists: Vec::new(),
                year: None,
                cover: None,
                track_count: 1,
                explicit: false,
                released: None,
                added: None,
            })
            .collect();

        let mut rows: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        // Past what fits across a narrow pane.
        let visible = carousel::visible_cards(60);
        for _ in 0..visible + 2 {
            rows[Section::Albums.index()].step(true, 30, visible);
        }
        assert!(
            rows[Section::Albums.index()].offset > 0,
            "the row scrolled rather than running off the edge"
        );

        let tracks = tracklist::TrackListState::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(60, 60, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Albums,
                    tracks: &tracks,
                    filtering: false,
                    rows: &rows,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                },
                |_, _, _, _| false,
            )
        });
        let text = geometry::text(&buf);
        assert!(
            !text.contains("Album 0 "),
            "the row has scrolled past its first card:\n{text}"
        );
    }

    #[test]
    fn every_section_offers_to_show_the_rest_of_itself() {
        // The web has "View all" on each of them, Top Tracks included:
        // these are an artist's top few and there are always more behind.
        let p = full_page();
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(120, 100, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                },
                |_, _, _, _| false,
            )
        });
        let text = geometry::text(&buf);
        assert_eq!(
            text.matches("See all").count(),
            Section::ALL.len(),
            "the tracks and each of the card rows offer it:\n{text}"
        );
    }

    #[test]
    fn a_clear_line_sits_above_every_section() {
        // The last track sat against the Albums heading: the track budget
        // was capped at half the pane and the cap took the gap with it,
        // and the list was then drawn into the whole of what was left.
        // Every height: the cap on the track budget is what took the gap,
        // and it only bites at some of them.
        for height in 30..60u16 {
            let p = full_page();
            let tracks = tracklist::TrackListState::default();
            let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
            let favourites = crate::shell::Kept::default();
            let buf = geometry::draw(120, height, move |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    View {
                        keymap: &Default::default(),
                        page: &p,
                        following: false,
                        section: Section::Tracks,
                        tracks: &tracks,
                        filtering: false,
                        rows: &g,
                        favourites: &favourites,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        scroll: 0,
                        head: Head::Whole,
                        bio_scroll: 0,
                        liked: &carousel::nobody,
                    },
                    |_, _, _, _| false,
                )
            });
            // Every heading, not just the albums: the same gap belongs
            // above each of them.
            for section in Section::ALL.into_iter().skip(1) {
                let Some(at) = geometry::find(&buf, section.heading(PageKind::Artist)) else {
                    continue;
                };
                let above = at.row.saturating_sub(1);
                // Beside the scrollbar's column, which is the bar's to fill.
                let content = super::super::scrollbar::content_width(120);
                let clear = (0..content).all(|x| buf[(x, above)].symbol().trim().is_empty());
                assert!(
                    clear,
                    "at height {height}, row {above} above {:?} is not clear:\n{}",
                    section.heading(PageKind::Artist),
                    geometry::text(&buf)
                );
            }
        }
    }

    #[test]
    fn the_artists_name_is_white_not_grey() {
        // It is the subject of the page, not a label for part of it — the
        // grey a section heading gets made it read as furniture.
        let palette = Palette::detect();
        let p = full_page();
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(120, 44, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                },
                |_, _, _, _| false,
            )
        });
        let at = geometry::find(&buf, "Daft Punk").expect("the name");
        assert_eq!(
            buf[(at.start, at.row)].fg,
            palette.text,
            "the name is drawn in the primary text colour"
        );
        assert_ne!(
            buf[(at.start, at.row)].fg,
            palette.heading,
            "and not the grey a section heading gets"
        );
    }

    #[test]
    fn a_long_blurb_is_cut_until_it_is_opened() {
        // TIDAL's run to a page of prose — 2Pac's fills the header and
        // pushes the tracks off the pane. The header shows what fits beside
        // the portrait and offers the rest.
        let long = "word ".repeat(400);
        let mut p = full_page();
        p.bio = Some(long.clone().into());
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();

        let shown = |open: bool| {
            let p = &p;
            let tracks = &tracks;
            let g = &g;
            let favourites = &favourites;
            let buf = geometry::draw(120, 44, move |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    View {
                        keymap: &Default::default(),
                        page: p,
                        following: false,
                        section: Section::Tracks,
                        tracks,
                        filtering: false,
                        rows: g,
                        favourites,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        scroll: 0,
                        head: if open { Head::Bio } else { Head::Whole },
                        bio_scroll: 0,
                        liked: &carousel::nobody,
                    },
                    |_, _, _, _| false,
                )
            });
            geometry::text(&buf).matches("word").count()
        };

        let closed = shown(false);
        let opened = shown(true);
        assert!(closed > 0, "some of the blurb is drawn closed");
        assert!(
            opened > closed,
            "and more of it when opened: {closed} then {opened}"
        );
    }

    #[test]
    fn a_short_blurb_offers_nothing_to_open() {
        // The hint points at a key; a blurb that already fits would have it
        // change nothing, whatever blank lines were left after it.
        let mut p = full_page();
        p.bio = Some(format!("Two words.{}", "\n".repeat(9)).into());
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(120, 44, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                },
                |_, _, _, _| false,
            )
        });
        let text = geometry::text(&buf);
        assert!(text.contains("Two words"), "the blurb is drawn:\n{text}");
        assert!(
            !text.contains("b for more"),
            "with nothing behind it:\n{text}"
        );
    }

    /// `n` short lines, as someone lists their dates or their links.
    fn short_lines(n: usize) -> Option<crate::library::Prose> {
        let lines: Vec<String> = (0..n).map(|i| format!("line {i}")).collect();
        Some(lines.join("\n").into())
    }

    #[test]
    fn a_blurb_cut_by_its_wide_letters_says_there_is_more() {
        // It has fewer letters than the six lines beside the portrait have
        // columns: a Japanese letter takes two.
        let mut p = full_page();
        p.bio = Some("あ".repeat(400).into());
        let text = geometry::text(&draw_page(&p, 44));
        assert!(text.contains("b for more"), "{text}");
    }

    #[test]
    fn an_open_blurb_slants_what_its_service_set_in_italics_and_a_shut_one_nothing() {
        let slanted = |wrote: &str, head| {
            let mut p = full_page();
            p.bio = crate::library::prose(wrote);
            let buf = draw_headed(&p, head, 44);
            let slanted = |cell: &&ratatui::buffer::Cell| cell.modifier.contains(Modifier::ITALIC);
            let cells = buf.content().iter().filter(slanted);
            let slanted = cells.map(|cell| cell.symbol()).collect::<String>();
            (slanted, geometry::text(&buf))
        };
        let wrote = "Their debut <i>Homework</i> came out.\n\nThen <i>Discovery</i>, in 2001.";
        let (titles, text) = slanted(wrote, Head::Bio);
        assert_eq!(titles, "HomeworkDiscovery");
        // Each word once: the title, what leads to it and what follows.
        for said in ["Their debut Homework came out.", "Then Discovery, in 2001."] {
            assert!(text.contains(said), "{said}\n{text}");
        }
        for word in ["Their", "Homework", "Then", "2001"] {
            assert_eq!(text.matches(word).count(), 1, "{word}\n{text}");
        }
        let (titles, text) = slanted(wrote, Head::Whole);
        assert_eq!(titles, "");
        let said = "Their debut Homework came out. Then Discovery, in 2001.";
        assert!(text.contains(said), "{text}");
        // Italics left open over a paragraph's end go on in the next.
        let (words, text) = slanted("One <i>two.\n\nThree</i> four.", Head::Bio);
        assert_eq!(words, "two.Three");
        assert!(
            text.contains("One two.") && text.contains("Three four."),
            "{text}"
        );
    }

    #[test]
    fn a_shut_blurb_keeps_the_spaces_that_hold_two_words_on_a_line() {
        // As French writes a number or a colon: a plain space in their
        // place would let the line end between them.
        let mut p = full_page();
        p.bio = Some("Sold 10\u{a0}000 copies.\nParis\u{a0}: 1997.".into());
        let text = geometry::text(&draw_page(&p, 44));
        let said = "Sold 10\u{a0}000 copies. Paris\u{a0}: 1997.";
        assert!(text.contains(said), "{text}");
    }

    #[test]
    fn a_shut_blurb_runs_on_so_its_line_breaks_take_none_of_the_lines_beside_the_portrait() {
        // Ten short lines and two paragraphs would each fill the six rows
        // with a few words; all of either is said in one.
        for bio in [short_lines(10), Some("line 0\n\nline 1".into())] {
            let mut p = full_page();
            p.bio = bio;
            let text = geometry::text(&draw_page(&p, 44));
            assert!(text.contains("line 0 line 1"), "{text}");
            assert!(!text.contains("b for more"), "{text}");
        }
    }

    #[test]
    fn an_open_blurb_of_many_short_lines_names_the_keys_that_scroll_it() {
        let mut p = full_page();
        p.bio = short_lines(60);
        let text = geometry::text(&draw_headed(&p, Head::Bio, 44));
        assert!(text.contains("to scroll, b to close"), "{text}");
    }

    #[test]
    fn an_artist_with_no_picture_has_the_start_of_the_blurb_under_the_name() {
        // Such a page said nothing of it.
        let mut p = full_page();
        p.picture = None;
        p.bio = short_lines(200);
        let text = geometry::text(&draw_page(&p, 44));
        let rows = |text: &str| -> Vec<String> {
            let rows = text.lines().map(|row| row.trim_end_matches(['█', ' ']));
            rows.map(str::to_owned).collect()
        };
        let drawn = rows(&text);
        assert!(drawn[2].starts_with("line 0 line 1 "), "{text}");
        assert!(drawn[7].starts_with("line "), "six rows of it\n{text}");
        assert!(drawn[8].contains("b for more"), "{text}");
        assert!(!text.contains("line 199"), "{text}");
        // A short one takes the rows it needs, and the first section follows.
        p.bio = short_lines(2);
        let text = geometry::text(&draw_page(&p, 44));
        let drawn = rows(&text);
        assert_eq!(drawn[..4], ["Daft Punk", "", "line 0 line 1", ""], "{text}");
        assert!(drawn[4].starts_with("Top Tracks"), "{text}");
        assert!(!text.contains("b for more"), "{text}");
        // On a short pane the songs come first.
        assert_eq!(header_layout(&p, false, 80, 12).bio, None);
    }

    #[test]
    fn a_blurb_of_one_line_is_drawn_under_the_name_of_an_artist_with_no_picture() {
        let mut p = full_page();
        p.picture = None;
        p.bio = Some("Two words.".into());
        let text = geometry::text(&draw_page(&p, 44));
        assert!(text.contains("Two words."), "{text}");
    }

    #[test]
    fn an_open_blurb_scrolls_by_the_lines_past_the_pane_and_a_page_without_one_by_none() {
        let mut p = full_page();
        p.bio = short_lines(30);
        // The name, a blank and the keys take three rows of the thirty.
        assert_eq!(bio_overflow(&p, 120, 30), 3);
        p.bio = None;
        assert_eq!(bio_overflow(&p, 120, 30), 0);
    }

    #[test]
    fn a_blurb_opened_with_no_room_beside_the_picture_has_the_pane_to_itself() {
        // Opened there it was not drawn, and took j, k and enter from the
        // page all the same.
        let p = full_page();
        let beside = carousel::square_width(PORTRAIT_ROWS) + 2;
        for (width, portrait) in [(beside, false), (beside + 1, true)] {
            let header = header_layout(&p, true, width, 30);
            assert_eq!(
                (header.bio, header.portrait.is_some()),
                (Some(27), portrait)
            );
        }
        assert!(header_layout(&p, false, beside, 30).portrait.is_some());
    }

    #[test]
    fn an_artist_with_no_blurb_still_gets_a_header() {
        // Kaaris has no blurb; the name and picture must still be drawn.
        let mut p = full_page();
        p.bio = None;
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(120, 60, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    scroll: 0,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        });
        let text = geometry::text(&buf);
        assert!(text.contains("Daft Punk"), "the name is drawn:\n{text}");
        assert!(
            text.contains("Top Tracks"),
            "and the sections under it:\n{text}"
        );
    }

    fn page() -> ArtistPage {
        ArtistPage {
            id: (0).to_string(),
            fans: None,
            kind: PageKind::Artist,
            name: "Daft Punk".into(),
            picture: None,
            top_tracks: (0..6)
                .map(|i| {
                    Track::sample(&format!("Track {i}"), "Daft Punk", Duration::from_secs(200))
                })
                .collect(),
            albums: (0..4)
                .map(|i| crate::library::Album {
                    id: (i).to_string(),
                    title: format!("Album {i}"),
                    artist: "Daft Punk".into(),
                    artists: Vec::new(),
                    year: Some("2001".into()),
                    cover: None,
                    track_count: 10,
                    explicit: false,
                    released: None,
                    added: None,
                })
                .collect(),
            similar: (0..3)
                .map(|i| crate::library::Artist {
                    id: (i).to_string(),
                    name: format!("Artist {i}"),
                    picture: None,
                    added: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn draw(height: u16) -> ratatui::buffer::Buffer {
        draw_page(&page(), height)
    }

    fn draw_page(p: &ArtistPage, height: u16) -> ratatui::buffer::Buffer {
        draw_headed(p, Head::Whole, height)
    }

    fn draw_headed(p: &ArtistPage, head: Head, height: u16) -> ratatui::buffer::Buffer {
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        geometry::draw(100, height, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: p,
                    following: false,
                    section: Section::Tracks,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    scroll: 0,
                    head,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        })
    }

    #[test]
    fn the_tracks_get_the_room_the_covers_do_not_need() {
        // Reserving only the minimum for them showed one track of ten with
        // blank pane under the artwork: on an artist's page the tracks are
        // the section, not a footnote to the covers.
        let buf = draw(44);
        let text = geometry::text(&buf);
        let drawn = (0..10)
            .filter(|i| text.contains(&format!("Track {i}")))
            .count();
        assert!(drawn > 1, "more than one track fits in 44 rows:\n{text}");

        // And a card section still starts under them. The rest are reached
        // by scrolling — five sections and a portrait are taller than any
        // terminal, so the page does not try to fit them all at once.
        assert!(
            text.contains("Albums"),
            "the albums are still drawn:\n{text}"
        );
    }

    #[test]
    fn a_page_taller_than_the_pane_shows_a_scrollbar_and_one_that_fits_does_not() {
        // The page scrolls by section, and nothing said so: a page that
        // ended because it ran out of pane looked like one that had ended.
        let bar_column = |buf: &ratatui::buffer::Buffer| {
            (0..buf.area.height).any(|y| buf[(buf.area.width - 1, y)].symbol() != " ")
        };
        let tall = draw_page(&full_page(), 44);
        assert!(
            bar_column(&tall),
            "five sections in 44 rows scroll:\n{}",
            geometry::text(&tall)
        );
        let short = draw_page(&page(), 60);
        assert!(
            !bar_column(&short),
            "a page that fits has no bar:\n{}",
            geometry::text(&short)
        );
    }

    #[test]
    fn the_header_stays_while_the_sections_scroll_under_it() {
        // As the banner over an opened radio does: the cover and the name
        // say which page this is, and they used to go with the first
        // section.
        let p = full_page();
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(100, 44, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                View {
                    keymap: &Default::default(),
                    page: &p,
                    following: false,
                    section: Section::Albums,
                    tracks: &tracks,
                    filtering: false,
                    rows: &g,
                    scroll: 2,
                    head: Head::Whole,
                    bio_scroll: 0,
                    liked: &carousel::nobody,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        });
        let text = geometry::text(&buf);
        assert!(text.contains("Daft Punk"), "the name is still up:\n{text}");
        assert!(
            !text.contains("Track 0"),
            "and the tracks have scrolled off:\n{text}"
        );
    }

    #[test]
    fn a_long_list_is_drawn_whole_with_the_sections_right_under_it() {
        // An album of fifteen tracks showed twelve, capped at half the pane,
        // with its card sections under the cap and the rest of the list
        // scrolling behind them; pinned to the pane's foot instead, the
        // sections left a band of blank pane after the last track. The
        // page is the web's: the whole list, then the sections, and the
        // fold cuts whatever it reaches.
        let mut p = page();
        p.kind = PageKind::Album;
        p.top_tracks = (0..15)
            .map(|i| Track::sample(&format!("Track {i}"), "Daft Punk", Duration::from_secs(200)))
            .collect();
        let buf = draw_page(&p, 70);
        let text = geometry::text(&buf);
        let last = geometry::find(&buf, "Track 14").expect("every track is drawn");
        let albums = geometry::find(&buf, Section::Albums.heading(PageKind::Album))
            .expect("the albums follow");
        // The track's text is on the middle of its three rows, then the
        // clear line, then the heading.
        assert_eq!(
            albums.row,
            last.row + 3,
            "no blank band between them:\n{text}"
        );
        assert!(
            geometry::find(&buf, "Artist 0").is_none(),
            "the similar artists are past the fold, reached by scrolling:\n{text}"
        );
    }

    #[test]
    fn scrolling_reaches_the_sections_below_the_fold() {
        // Five sections do not fit at once, so the page scrolls by section
        // — otherwise Fans Also Like and Appears On could never be seen.
        let p = full_page();
        let tracks = tracklist::TrackListState::default();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();

        let mut seen = std::collections::HashSet::new();
        for scroll in 0..Section::ALL.len() {
            let p = &p;
            let tracks = &tracks;
            let g = &g;
            let favourites = &favourites;
            let buf = geometry::draw(120, 44, move |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    View {
                        keymap: &Default::default(),
                        page: p,
                        following: false,
                        section: Section::Tracks,
                        tracks,
                        filtering: false,
                        rows: g,
                        favourites,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        scroll,
                        head: Head::Whole,
                        bio_scroll: 0,
                        liked: &carousel::nobody,
                    },
                    |_, _, _, _| false,
                )
            });
            let text = geometry::text(&buf);
            for section in Section::ALL {
                if text.contains(section.heading(PageKind::Artist)) {
                    seen.insert(section);
                }
            }
        }
        for section in Section::ALL {
            assert!(
                seen.contains(&section),
                "{:?} is reachable by scrolling",
                section.heading(PageKind::Artist)
            );
        }
    }

    #[test]
    fn the_page_leads_with_the_artists_name() {
        let text = geometry::text(&draw(40));
        assert!(text.contains("Daft Punk"), "the heading:\n{text}");
    }

    #[test]
    fn the_heading_carries_the_fans_and_whether_they_are_followed() {
        let palette = Palette::detect();
        let mut p = page();
        assert!(
            !heading_line(&p, false, &palette)
                .to_string()
                .contains("fans"),
            "no count, no claim"
        );
        p.fans = Some(23_812);
        let line = heading_line(&p, true, &palette).to_string();
        assert!(line.contains("23.8K fans"), "{line}");
        assert!(line.contains("following"), "{line}");
        assert_eq!(compact(999), "999");
        assert_eq!(compact(3_701), "3.7K");
        assert_eq!(compact(1_260_000), "1.3M");
    }

    #[test]
    fn it_stacks_tracks_then_albums_then_similar_artists() {
        let buf = draw(56);
        let text = geometry::text(&buf);
        let tracks = geometry::find(&buf, "Track 0").expect("the tracks");
        let albums = geometry::find(&buf, "Album 0").expect("the albums");
        let similar = geometry::find(&buf, "Artist 0").expect("the similar artists");
        assert!(tracks.row < albums.row, "tracks first:\n{text}");
        assert!(
            albums.row < similar.row,
            "then albums, then similar:\n{text}"
        );
    }

    #[test]
    fn a_short_pane_keeps_the_tracks_and_drops_the_covers() {
        // The covers are the expensive part; a page of artwork with no
        // tracks under it is not what someone opening an artist came for.
        let text = geometry::text(&draw(16));
        assert!(text.contains("Track 0"), "the tracks survive:\n{text}");
        assert!(!text.contains("Album 0"), "the albums give way:\n{text}");
    }

    #[test]
    fn a_section_the_artist_has_nothing_for_is_left_out() {
        let mut p = page();
        p.albums.clear();
        let present = Section::present(&p);
        assert_eq!(present, vec![Section::Tracks, Section::Similar]);
    }

    #[test]
    fn similar_artists_are_round_and_albums_are_not() {
        let p = page();
        assert!(cards(&p, Section::Similar)[0].round);
        assert!(!cards(&p, Section::Albums)[0].round);
    }

    #[test]
    fn a_card_carries_what_it_opens() {
        let p = page();
        assert!(matches!(
            &cards(&p, Section::Albums)[0].target,
            Some(carousel::Target::Album(id)) if id == "0"
        ));
        assert!(matches!(
            &cards(&p, Section::Similar)[0].target,
            Some(carousel::Target::Artist(id)) if id == "0"
        ));
    }

    #[test]
    fn rendering_into_any_size_does_not_panic() {
        for h in [1u16, 3, 8, 16, 30, 60] {
            let _ = draw(h);
        }
    }

    #[test]
    fn the_tracks_carry_the_same_filter_box_as_the_tracks_view_and_the_list_shrinks_to_it() {
        // The filter is the box the Tracks view has, under the heading,
        // not text tacked onto the heading; and the sections under the
        // list move up with it rather than leaving the filtered-out rows
        // blank.
        let p = full_page();
        let g: [carousel::CarouselState; Section::ALL.len()] = Default::default();
        let favourites = crate::shell::Kept::default();
        let draw = |tracks: &tracklist::TrackListState, filtering: bool| {
            geometry::draw(120, 80, |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    View {
                        keymap: &Default::default(),
                        page: &p,
                        following: false,
                        section: Section::Tracks,
                        tracks,
                        rows: &g,
                        scroll: 0,
                        head: Head::Whole,
                        bio_scroll: 0,
                        liked: &carousel::nobody,
                        favourites: &favourites,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        filtering,
                    },
                    |_, _, _, _| false,
                )
            })
        };
        let plain = draw(&tracklist::TrackListState::default(), false);
        let hint = geometry::find(&plain, "Filter tracks").expect("the box's hint while idle");
        let heading = geometry::find(&plain, "Top Tracks").expect("the tracks heading");
        let corner = geometry::find(&plain, "╭").expect("a rounded box");
        assert_eq!(hint.row, corner.row + 1, "the hint sits inside the box");
        assert_eq!(
            corner.row,
            heading.row + 2,
            "a blank between the heading and the box"
        );
        let albums_at = geometry::find(&plain, "Albums")
            .expect("the albums heading")
            .row;

        let state = tracklist::TrackListState {
            filter: "track 1".into(),
            ..Default::default()
        };
        let filtered = draw(&state, true);
        let text = geometry::text(&filtered);
        let typed = geometry::find(&filtered, "track 1█").expect("what is typed, in the box");
        assert_eq!(typed.row, hint.row, "on the box's line, not the heading's");
        assert!(
            !text.contains("/track 1"),
            "the heading carries nothing:\n{text}"
        );
        assert!(text.contains("Track 1"), "{text}");
        assert!(!text.contains("Track 2"), "{text}");
        let moved_to = geometry::find(&filtered, "Albums")
            .expect("the albums heading")
            .row;
        assert!(
            moved_to < albums_at,
            "the next section moves up under the shorter list ({moved_to} vs {albums_at})"
        );
    }
}
