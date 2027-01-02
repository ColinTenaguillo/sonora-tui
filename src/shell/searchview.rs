//! The search box and its results.
//!
//! Tabs across the top, one list under them — the web client's shape. What
//! is under them is not a fifth kind of list: Tracks is the app's own track
//! list, and Albums, Artists and Playlists are its own card grid. A search
//! result should look like the same thing it looks like everywhere else, and
//! a separate renderer here meant a fifth set of the same row arithmetic to
//! keep in step with the other four.
//!
//! The reused views draw their own heading and filter box normally; here
//! they are asked for the bare form, since this view has already drawn a
//! heading and a search box of its own.

use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

use super::theme::Palette;
use super::{artistview, carousel, grid, tracklist};
use crate::domain::Track;
use crate::search::{Kind, Results};

/// The heading, a blank, the box's three rows, a blank, the tabs, a blank.
pub const HEADER_ROWS: u16 = super::inputbox::HEADED_ROWS + 2;

/// The tabs, in the order they are drawn.
///
/// The web client has Top results, Profiles, Albums, Tracks, Playlists,
/// Videos and Uploads. Videos and Uploads are left out: nothing plays a
/// video, and uploads are not on this API at all — a tab that can only ever
/// be empty is worse than no tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Top,
    Tracks,
    Albums,
    Artists,
    Playlists,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Top,
        Tab::Tracks,
        Tab::Albums,
        Tab::Artists,
        Tab::Playlists,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Tab::Top => "Top results",
            Tab::Tracks => "Tracks",
            Tab::Albums => "Albums",
            Tab::Artists => "Artists",
            Tab::Playlists => "Playlists",
        }
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL[i.min(Self::ALL.len() - 1)]
    }

    /// Whether this tab's results are tracks, and so drawn as a track list
    /// rather than a grid of cards. Top results is neither: it stacks a
    /// section of each kind.
    pub fn is_tracks(&self) -> bool {
        matches!(self, Tab::Tracks)
    }
}

/// Which stacked section of Top results has the selection.
///
/// The tab draws what fits best, rows of cards and a track list at once, so a
/// single index cannot say where the cursor is; moving down off the end of
/// one section steps into the next. Results start it on the first section
/// they draw, which the page opens scrolled to; the default stands only for
/// a page with nothing on it yet, where the keys are a list's rather than a
/// grid's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TopSection {
    Best,
    Artists,
    Albums,
    #[default]
    Tracks,
}

impl TopSection {
    /// Every section, in the order they are drawn and declared, which is
    /// the place each has in an array of them.
    pub const ALL: [TopSection; 4] = [
        TopSection::Best,
        TopSection::Artists,
        TopSection::Albums,
        TopSection::Tracks,
    ];

    /// The sections drawn: those this result set has something for.
    pub fn present(results: &Results) -> Vec<TopSection> {
        let filled = |section: &TopSection| match section {
            TopSection::Best => best(results).is_some(),
            TopSection::Tracks => !results.tracks.is_empty(),
            section => !cards(results, *section).is_empty(),
        };
        Self::ALL.into_iter().filter(filled).collect()
    }

    /// The tab that lists all of a row of cards, and the kind they are.
    pub fn listed_in(self) -> Option<(Tab, Kind)> {
        match self {
            TopSection::Artists => Some((Tab::Artists, Kind::Artist)),
            TopSection::Albums => Some((Tab::Albums, Kind::Album)),
            TopSection::Best | TopSection::Tracks => None,
        }
    }
}

/// The cards `section` of Top results shows: the best match stands above
/// them, and not again among its own kind, as in Sonora. The tracks have it
/// still: they are the list of their own tab, place and all.
pub fn cards(results: &Results, section: TopSection) -> Vec<grid::Item<'_>> {
    let Some((tab, kind)) = section.listed_in() else {
        return Vec::new();
    };
    let above = usize::from(results.best == Some(kind));
    items(results, tab).into_iter().skip(above).collect()
}

/// The card of the best match.
pub fn best(results: &Results) -> Option<carousel::Card> {
    let first = |tab| items(results, tab).first().map(grid::Item::card);
    match results.best? {
        Kind::Track => results.tracks.first().map(carousel::track_card),
        Kind::Album => first(Tab::Albums),
        Kind::Artist => first(Tab::Artists),
        Kind::Playlist => first(Tab::Playlists),
    }
}

/// What the best match is, and by whom: an artist has no more to say.
fn byline(kind: Kind, card: &carousel::Card) -> String {
    let noun = match kind {
        Kind::Track => "Song",
        Kind::Album => "Album",
        Kind::Artist => "Artist",
        Kind::Playlist => "Playlist",
    };
    let by = [noun, &card.subtitle, &card.detail];
    let said = by.into_iter().filter(|part| !part.is_empty());
    said.collect::<Vec<_>>().join(" · ")
}

/// The tracks a tab shows.
///
/// Top results carries tracks as well as cards: its track section is the
/// part the selection runs through, so Enter there plays a result rather
/// than needing a second kind of selection.
pub fn track_rows(results: &Results, tab: Tab) -> &[Track] {
    match tab {
        Tab::Top | Tab::Tracks => &results.tracks,
        _ => &[],
    }
}

/// What a tab of cards shows, as the collection grids list it. No pin is
/// marked on what was found.
pub fn items(results: &Results, tab: Tab) -> Vec<grid::Item<'_>> {
    use grid::Item;
    let albums = results.albums.iter().map(|a| Item::Album(a, false));
    let artists = results.artists.iter().map(|a| Item::Artist(a, false));
    let playlists = results.playlists.iter().map(|p| Item::Playlist(p, false));
    match tab {
        Tab::Albums => albums.collect(),
        Tab::Artists => artists.collect(),
        Tab::Playlists => playlists.collect(),
        _ => Vec::new(),
    }
}

/// Lines of text under each card, matching what the collection grids use for
/// the same kind: albums an artist and a year, playlists a creator and a
/// count, artists just a name.
pub fn card_lines(tab: Tab) -> u16 {
    match tab {
        Tab::Playlists | Tab::Albums => 3,
        Tab::Artists => 1,
        _ => 2,
    }
}

pub struct View<'a> {
    pub query: &'a str,
    /// The heart on a favourited result.
    pub liked: carousel::Liked<'a>,
    pub typing: bool,
    /// A query has been sent and nothing has come back yet.
    pub pending: bool,
    pub results: &'a Results,
    pub tab: usize,
    /// The state of whichever view this tab reuses.
    pub tracks: &'a tracklist::TrackListState,
    pub grid: &'a grid::GridState,
    /// The row of cards of each section of Top results, by its place in
    /// [`TopSection::ALL`]: the page draws several at once.
    ///
    /// Carousels, not grids, as the artist page's sections are: one row of
    /// covers that scrolls sideways and is cut at the pane's edge. As a
    /// grid, each row drew a scrollbar beside its single row and dropped
    /// the card that did not fit across rather than cutting it.
    pub rows: &'a [carousel::CarouselState],
    /// Which of them holds the selection.
    pub top: TopSection,
    /// The first section drawn. The page scrolls by section, as the artist
    /// page does, so the selection is kept on screen rather than running
    /// under the now-playing bar.
    pub scroll: usize,
    /// The user's favourites, for the mark at the end of a track row.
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
    let bottom = area.y + area.height;

    // The same heading and box every filtered page has, so a field looks
    // like a field wherever it is; the tabs come under the box, as pills.
    let under_box = super::inputbox::render_headed(
        frame,
        area,
        palette,
        "Search",
        "Type to search",
        view.query,
        view.typing,
    );
    // Cut at the pane's edge, as the box is: a pane too low for a row has
    // the player bar where it would be.
    let row = |y: u16| {
        Rect {
            y: area.y + y,
            height: 1,
            ..area
        }
        .intersection(area)
    };
    render_tabs(frame, row(under_box), palette, view.tab);
    // While the previous results are still up, the wait for the next shows
    // on the blank row between the box and the tabs, which can take the
    // whole of theirs; with none up, the body says it.
    if view.pending && !view.results.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::styled(
                super::waiting::animated("Searching…").into_owned(),
                palette.subtitle(),
            ))
            .alignment(ratatui::layout::Alignment::Right),
            row(under_box - 1),
        );
    }

    let body_y = area.y + HEADER_ROWS;
    if body_y >= bottom {
        return;
    }
    let body = Rect {
        x: area.x,
        y: body_y,
        width: area.width,
        height: bottom - body_y,
    };

    let tab = Tab::from_index(view.tab);
    if tab == Tab::Top {
        render_top(frame, body, palette, &view, &mut draw_cover);
        return;
    }
    if tab.is_tracks() {
        let tracks = track_rows(view.results, tab);
        if tracks.is_empty() {
            render_empty(frame, body, palette, view.results, view.pending);
            return;
        }
        // The app's own track list, without the heading and filter box it
        // draws for the Tracks section — this view has its own.
        let refs = tracklist::visible(tracks, view.tracks, view.favourites);
        tracklist::render(
            frame,
            body,
            palette,
            tracklist::TrackList {
                labels: tracklist::Labels::TRACKS,
                // Search has its own box above; this list never has the
                // keyboard, so it never shows a caret.
                filtering: false,
                favourites: view.favourites,
                tracks: &refs,
                state: view.tracks,
                focused: true,
                playing: view.playing,
                tier: view.tier,
                banner: None,
                chrome: tracklist::Chrome::Bare,
            },
            &mut draw_cover,
        );
    } else {
        let all = items(view.results, tab);
        if all.is_empty() {
            render_empty(frame, body, palette, view.results, view.pending);
            return;
        }
        // And the app's own card grid, likewise bare.
        grid::render(
            frame,
            body,
            palette,
            grid::Grid {
                filtering: false,
                heading: tab.label(),
                filter_hint: "",
                cards: &all,
                state: view.grid,
                focused: true,
                lines: card_lines(tab),
                chrome: grid::Chrome::Bare,
                liked: view.liked,
            },
            &mut draw_cover,
        );
    }
}

/// Rows a card section takes: the heading, the blank under it, the cards,
/// and the clear line before the next section.
fn card_section_rows(section: TopSection) -> u16 {
    let card = match section.listed_in() {
        Some((tab, _)) => carousel::card_height(card_lines(tab)),
        None => BEST_ROWS,
    };
    artistview::HEADER_ROWS + card + SECTION_GAP
}

/// The best match is one wide card, its name beside its cover rather than
/// under it: as tall as a row of covers, it would leave the rest of the page
/// half the room.
const BEST_ROWS: u16 = 3;

/// The clear line between one section and the next.
const SECTION_GAP: u16 = 1;

/// The scroll that shows section `at`, as near the top as shows it. The
/// tracks take the rest of the page, so they are shown once they get the
/// rows they would under the row of cards right above them, or all they
/// need: in less, the list is a line or two under sections the page could
/// scroll off. The sections differ in height, so how many a body shows
/// depends on where it is scrolled to. Worked out from the selection and
/// the height alone, so a window made taller brings back what a shorter
/// one scrolled off.
pub fn scroll_for(results: &Results, at: usize, body: u16) -> usize {
    let mut scroll = 0;
    if TopSection::present(results).get(at) == Some(&TopSection::Tracks) {
        let rows = |from| {
            let height = tracks_height(results, from, body);
            tracklist::visible_rows_of(height, None, tracklist::Chrome::Bare)
        };
        let under_cards = at.saturating_sub(1);
        let wanted = rows(under_cards).min(results.tracks.len());
        scroll = (0..under_cards)
            .find(|&from| rows(from) >= wanted)
            .unwrap_or(under_cards);
    }
    while at >= scroll + sections_in_view(results, scroll, body).max(1) {
        scroll += 1;
    }
    scroll
}

/// How many sections from `scroll` a body this high shows: a row of cards
/// once it is drawn whole, names and all, and the tracks once a row of them
/// is, as `render_top` draws them.
fn sections_in_view(results: &Results, scroll: usize, body: u16) -> usize {
    let mut y = 0;
    let mut shown = 0;
    for section in TopSection::present(results).into_iter().skip(scroll) {
        let fits = match section {
            TopSection::Tracks => {
                let rows = body.saturating_sub(y + 1);
                tracklist::visible_rows_of(rows, None, tracklist::Chrome::Bare) > 0
            }
            _ => y + card_section_rows(section) - SECTION_GAP <= body,
        };
        if !fits {
            break;
        }
        shown += 1;
        y += card_section_rows(section);
    }
    shown
}

/// The rows the track list has once the sections above it are drawn.
///
/// The list starts wherever the covers end, not at the top of the body, so
/// the keys have to scroll it against this rather than the whole pane —
/// against the pane, the selection ran under the now-playing bar.
pub fn tracks_height(results: &Results, scroll: usize, body: u16) -> u16 {
    let above: u16 = TopSection::present(results)
        .into_iter()
        .skip(scroll)
        .take_while(|s| *s != TopSection::Tracks)
        .map(card_section_rows)
        .sum();
    // And the section's own heading.
    body.saturating_sub(above + 1)
}

/// The best match under its heading: its cover, its name, and what it is.
fn render_best<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    view: &View<'_>,
    focused: bool,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let Some((kind, card)) = view.results.best.zip(best(view.results)) else {
        return;
    };
    let heading = Rect { height: 1, ..area };
    carousel::render_heading(frame, heading, palette, "Best match", focused, false, false);
    let row = Rect {
        y: area.y + artistview::HEADER_ROWS,
        height: BEST_ROWS,
        ..area
    };
    if focused {
        // The whole of what Enter opens, as a selected card is shaded.
        let shade = Rect {
            x: row.x.saturating_sub(1),
            width: row.width + 1,
            ..row
        };
        frame.render_widget(
            Block::default().style(Style::default().bg(palette.selection)),
            shade,
        );
    }
    let cover = Rect {
        width: carousel::square_width(BEST_ROWS).min(row.width),
        ..row
    };
    carousel::cover_or_stand_in(
        frame,
        cover,
        palette,
        card.cover_url.as_deref(),
        card.round,
        Some(&card.title),
        draw_cover,
    );
    let beside = cover.width + 2;
    let text = Rect {
        x: row.x + beside,
        width: row.width.saturating_sub(beside + 1),
        height: 2,
        ..row
    };
    let heart = carousel::heart(card.target.as_ref().is_some_and(view.liked));
    let title = carousel::marked_title(&card.title, &heart, text.width, palette.title(), palette);
    let byline = carousel::truncate(&byline(kind, &card), text.width);
    let lines = vec![title, Line::styled(byline, palette.subtitle())];
    frame.render_widget(Paragraph::new(lines), text);
}

/// Top results: a section of each kind, stacked.
///
/// The tracks at the foot of the top results: a heading over the list,
/// which takes the rest of `area`.
fn render_top_tracks<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    view: &View<'_>,
    focused: bool,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    // The same heading a home row draws, so a section reads the
    // same wherever it is.
    carousel::render_heading(
        frame,
        Rect { height: 1, ..area },
        palette,
        "Tracks",
        focused,
        false,
        false,
    );
    let tracks = track_rows(view.results, Tab::Top);
    let refs = tracklist::visible(tracks, view.tracks, view.favourites);
    tracklist::render(
        frame,
        Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        },
        palette,
        tracklist::TrackList {
            labels: tracklist::Labels::TRACKS,
            filtering: false,
            favourites: view.favourites,
            tracks: &refs,
            state: view.tracks,
            focused,
            playing: view.playing.clone(),
            tier: view.tier,
            banner: None,
            chrome: tracklist::Chrome::Bare,
        },
        &mut *draw_cover,
    );
}

/// What fits best leads, then a row of artists, one of albums, and the
/// tracks. Drawn as the artist page draws its sections: each a carousel or
/// the track list, the one at the foot cut by the pane's edge, and the page
/// scrolling by section so the selection stays on screen. Each section used
/// to be budgeted into one screen instead, which dropped whole rows of
/// covers and let the selection run off the bottom of the tracks.
fn render_top<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    view: &View<'_>,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let results = view.results;
    let present = TopSection::present(results);
    // Nothing of a kind this tab draws reads as on any other tab, whatever
    // the others found: Top draws no row of playlists.
    if present.is_empty() {
        render_empty(frame, area, palette, results, view.pending);
        return;
    }

    let bottom = area.y + area.height;
    let mut y = area.y;

    for section in present.into_iter().skip(view.scroll) {
        if y >= bottom {
            break;
        }
        let focused = view.top == section;
        let label = match section {
            TopSection::Best => {
                let height = BEST_ROWS + artistview::HEADER_ROWS;
                let area = Rect { y, height, ..area };
                // Whole or not at all: it is three rows.
                if y + height > bottom {
                    break;
                }
                render_best(frame, area, palette, view, focused, draw_cover);
                y += height + SECTION_GAP;
                continue;
            }
            TopSection::Artists => "Artists",
            TopSection::Albums => "Albums",
            TopSection::Tracks => {
                // A TRACKS heading with nothing under it is worse than no
                // section: it reads as a list that failed to load.
                let height = bottom - y - 1;
                debug_assert_eq!(
                    height,
                    tracks_height(results, view.scroll, area.height),
                    "the keys and the renderer disagree on where the tracks start"
                );
                if tracklist::visible_rows_of(height, None, tracklist::Chrome::Bare) == 0 {
                    break;
                }
                let rest = Rect {
                    x: area.x,
                    y,
                    width: area.width,
                    height: height + 1,
                };
                render_top_tracks(frame, rest, palette, view, focused, draw_cover);
                y = bottom;
                break;
            }
        };
        let needed = card_section_rows(section) - SECTION_GAP;
        // The section at the bottom shows as much of itself as fits and is
        // cut by the pane's edge, the way a row of the home page is. Below
        // a heading and a row of artwork there is nothing to see.
        let drawn = needed.min(bottom - y);
        if drawn < artistview::HEADER_ROWS + 1 {
            break;
        }
        carousel::render(
            frame,
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: drawn,
            },
            palette,
            carousel::Row {
                heading: label,
                cards: &(cards(results, section).iter().map(grid::Item::card)).collect::<Vec<_>>(),
                state: &view.rows[section as usize],
                focused,
                // "See all" only when cards run past the edge: it opens the
                // section's own tab, which is the whole of what was found.
                always_more: false,
                liked: view.liked,
            },
            &mut *draw_cover,
        );
        y += needed + SECTION_GAP;
    }

    // Nothing drawn at all, in a pane too short for any section, looks
    // like a search that found nothing rather than one with no room.
    if y == area.y {
        frame.render_widget(
            Paragraph::new(Line::styled("Pane too short", palette.subtitle())),
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            },
        );
    }
}

/// Say nothing before a search has run, that one is running while it is,
/// and so after one that found nothing — "Nothing found" over an empty
/// box, or over a query still out, would be a lie. With older results up,
/// the row above the tabs is where a search out is told.
fn render_empty(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    results: &Results,
    pending: bool,
) {
    let word = match (pending, results.query.is_empty()) {
        (true, _) if !results.is_empty() => return,
        (true, _) => super::waiting::animated("Searching…").into_owned(),
        (false, true) => return,
        (false, false) => "Nothing found".to_string(),
    };
    frame.render_widget(
        Paragraph::new(Line::styled(word, palette.subtitle())),
        Rect { height: 1, ..area },
    );
}

/// The tabs, two columns apart where the pane is wide enough, and closer
/// where the last one would be cut: beside the sidebar, an 80-column
/// terminal has just the room for their names.
fn render_tabs(frame: &mut Frame, area: Rect, palette: &Palette, active: usize) {
    let names: usize = Tab::ALL.iter().map(|tab| tab.label().len() + 2).sum();
    let gap = usize::from(area.width).saturating_sub(names) / (Tab::ALL.len() - 1);
    let mut spans: Vec<Span> = Vec::new();
    for (i, tab) in Tab::ALL.iter().enumerate() {
        // A pill, as the web client draws them: the active one filled.
        let style = if i == active {
            palette.on_accent_pill()
        } else {
            palette.pill()
        };
        spans.push(Span::styled(format!(" {} ", tab.label()), style));
        spans.push(Span::raw(" ".repeat(gap.min(2))));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::geometry;
    use std::time::Duration;

    fn results() -> Results {
        Results {
            query: "daft punk".into(),
            tracks: (0..8)
                .map(|i| {
                    crate::domain::Track::sample(
                        &format!("Track {i}"),
                        "Daft Punk",
                        Duration::from_secs(200),
                    )
                })
                .collect(),
            albums: (0..2)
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
            artists: (0..6)
                .map(|i| crate::library::Artist {
                    id: (i).to_string(),
                    name: format!("Artist {i}"),
                    picture: None,
                    added: None,
                })
                .collect(),
            playlists: vec![crate::library::Playlist::sample("Essentials", 30)],
            best: None,
        }
    }

    fn draw(tab: usize) -> ratatui::buffer::Buffer {
        let r = results();
        let tracks = tracklist::TrackListState::default();
        let g = grid::GridState::default();
        let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
        let favourites = crate::shell::Kept::default();
        geometry::draw(100, 30, move |f, area, p| {
            render(
                f,
                area,
                p,
                View {
                    query: "daft punk",
                    typing: false,
                    pending: false,
                    results: &r,
                    tab,
                    tracks: &tracks,
                    grid: &g,
                    liked: &carousel::nobody,
                    rows: &c,
                    top: TopSection::default(),
                    scroll: 0,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        })
    }

    #[test]
    fn the_tracks_tab_is_the_apps_own_track_list() {
        // Not a fifth kind of list: the same columns the Tracks section
        // draws, so a result looks like what it is everywhere else.
        let buf = draw(1);
        let text = geometry::text(&buf);
        assert!(
            text.contains("TITLE"),
            "the track list's own columns:\n{text}"
        );
        assert!(text.contains("ARTIST"));
        assert!(text.contains("Track 0"));
    }

    #[test]
    fn the_album_tab_is_the_apps_own_grid() {
        let buf = draw(2);
        let text = geometry::text(&buf);
        assert!(text.contains("Album 0"), "{text}");
        assert!(
            text.contains("Daft Punk"),
            "with its artist under it:\n{text}"
        );
    }

    #[test]
    fn a_search_still_out_says_so() {
        // Before the reply the body was blank, or showed "Nothing found"
        // for a query that had not been answered yet.
        let empty = Results {
            query: "daft".into(),
            ..Results::default()
        };
        let full = results();
        let tracks = tracklist::TrackListState::default();
        let g = grid::GridState::default();
        let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
        let favourites = crate::shell::Kept::default();
        let draw = |r: &Results, pending: bool| {
            // The pane of an 80-column terminal, which the tabs all but fill.
            let buf = geometry::draw(52, 30, |f, area, p| {
                render(
                    f,
                    area,
                    p,
                    View {
                        query: "daft",
                        typing: false,
                        pending,
                        results: r,
                        tab: 1,
                        tracks: &tracks,
                        grid: &g,
                        liked: &carousel::nobody,
                        rows: &c,
                        top: TopSection::default(),
                        scroll: 0,
                        favourites: &favourites,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                    },
                    |_, _, _, _| false,
                )
            });
            geometry::text(&buf)
        };
        let text = draw(&empty, true);
        assert!(
            text.contains("Searching ") && !text.contains("Nothing found"),
            "{text}"
        );
        let text = draw(&empty, false);
        assert!(text.contains("Nothing found"), "{text}");
        let text = draw(&full, true);
        assert!(
            text.contains("Searching ") && text.contains("Daft"),
            "old results stay up:\n{text}"
        );
        for tab in Tab::ALL {
            assert!(text.contains(tab.label()), "and every tab's name:\n{text}");
        }
    }

    #[test]
    fn a_reused_view_does_not_draw_a_second_heading() {
        // Both views draw their own heading and filter box normally; under
        // the search box that would be the same furniture twice.
        let buf = draw(1);
        let text = geometry::text(&buf);
        assert_eq!(
            text.matches("Search").count(),
            1,
            "one heading, not two:\n{text}"
        );
        assert!(
            !text.contains("Filter tracks"),
            "and no second filter box under the search box:\n{text}"
        );
    }

    #[test]
    fn the_artist_and_playlist_tabs_draw_their_own_grids_too() {
        // Albums was the only grid tab with a rendering test, and the three
        // differ: a playlist card is three lines to an artist's one.
        let artists = geometry::text(&draw(3));
        assert!(artists.contains("Artist 0"), "the artist grid:\n{artists}");

        let playlists = geometry::text(&draw(4));
        assert!(
            playlists.contains("Essentials"),
            "the playlist grid:\n{playlists}"
        );
    }

    #[test]
    fn every_tab_draws_inside_the_pane() {
        // A card taller than the space left under the tabs used to run off
        // the bottom, which a terminal shows as nothing at all.
        for tab in 0..Tab::ALL.len() {
            for height in [10, 14, 30] {
                let r = results();
                let tracks = tracklist::TrackListState::default();
                let g = grid::GridState::default();
                let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
                let favourites = crate::shell::Kept::default();
                let buf = geometry::draw(100, height, move |f, area, p| {
                    render(
                        f,
                        area,
                        p,
                        View {
                            query: "daft punk",
                            typing: false,
                            pending: false,
                            results: &r,
                            tab,
                            tracks: &tracks,
                            grid: &g,
                            liked: &carousel::nobody,
                            rows: &c,
                            top: TopSection::default(),
                            scroll: 0,
                            favourites: &favourites,
                            playing: None,
                            tier: super::super::nowplaying::Tier::Low,
                        },
                        |_, _, _, _| false,
                    )
                });
                // The heading always paints, so checking the frame is not
                // blank proves nothing. What matters is that the body under
                // the tabs holds the results rather than running off the
                // bottom, which a terminal shows as an empty pane.
                let body = (HEADER_ROWS..height)
                    .filter(|y| geometry::occupied(&buf, *y).is_some())
                    .count();
                assert!(
                    body > 0,
                    "tab {tab} at height {height} drew nothing under its tabs:\n{}",
                    geometry::text(&buf)
                );
            }
        }
    }

    fn draw_at(tab: usize, height: u16) -> ratatui::buffer::Buffer {
        let r = results();
        let tracks = tracklist::TrackListState::default();
        let g = grid::GridState::default();
        let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
        let favourites = crate::shell::Kept::default();
        geometry::draw(100, height, move |f, area, p| {
            render(
                f,
                area,
                p,
                View {
                    query: "daft punk",
                    typing: false,
                    pending: false,
                    results: &r,
                    tab,
                    tracks: &tracks,
                    grid: &g,
                    liked: &carousel::nobody,
                    rows: &c,
                    top: TopSection::default(),
                    scroll: 0,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        })
    }

    #[test]
    fn top_results_stacks_a_section_of_each_kind() {
        // It used to be the track list twice over: the same rows under two
        // tabs, so one of the five did nothing.
        let buf = draw_at(0, 40);
        let text = geometry::text(&buf);
        assert!(
            section_at(&buf, "Artists").is_some(),
            "leads with artists:\n{text}"
        );
        assert!(section_at(&buf, "Albums").is_some(), "then albums:\n{text}");
        assert!(section_at(&buf, "Tracks").is_some(), "then tracks:\n{text}");

        let artist = section_at(&draw_at(0, 40), "Artists").unwrap();
        let albums = section_at(&draw_at(0, 40), "Albums").unwrap();
        let tracks = section_at(&draw_at(0, 40), "Tracks").unwrap();
        for (at, section) in TopSection::ALL.into_iter().enumerate() {
            assert_eq!(section as usize, at, "{section:?}'s place in View::rows");
        }
        assert!(artist.row < albums.row, "in that order");
        assert!(albums.row < tracks.row);
    }

    #[test]
    fn top_results_is_no_longer_the_tracks_tab_over_again() {
        let top = geometry::text(&draw_at(0, 40));
        let tracks = geometry::text(&draw_at(1, 40));
        assert_ne!(top, tracks, "the two tabs show different things");
    }

    #[test]
    fn a_section_counts_as_shown_exactly_when_it_is_drawn_whole() {
        // The keys scroll by this count, so it has to agree with what is
        // drawn: a row of cards down to its last line of text, the tracks
        // once a row of them shows.
        let r = results();
        let last_lines = ["Artist 0", "2001", "Track 0"];
        for scroll in 0..3 {
            for body in 1..50 {
                let text = geometry::text(&draw_top(100, HEADER_ROWS + body, scroll));
                let drawn = last_lines.iter().skip(scroll);
                let drawn = drawn.take_while(|line| text.contains(*line)).count();
                let counted = sections_in_view(&r, scroll, body);
                assert_eq!(counted, drawn, "scroll {scroll}, body {body}:\n{text}");
            }
        }
        // Too short for any of them, the page still stops at the one moved
        // into rather than running past it.
        assert_eq!(scroll_for(&r, 1, 2), 1);
    }

    #[test]
    fn the_tracks_leave_the_page_at_its_top_from_the_height_where_all_of_them_fit_there() {
        // The cards above are scrolled off only for rows the list would
        // lose to them: from the first body that holds every track under
        // every section, nothing moves.
        let r = results();
        let rows = |body| {
            let height = tracks_height(&r, 0, body);
            tracklist::visible_rows_of(height, None, tracklist::Chrome::Bare)
        };
        let fits = (1..200).find(|&body| rows(body) >= r.tracks.len()).unwrap();
        assert_eq!(scroll_for(&r, 2, fits), 0);
        assert_eq!(scroll_for(&r, 2, fits - 1), 1);
    }

    /// Top results scrolled to its `scroll`th section.
    fn draw_scrolled(height: u16, scroll: usize) -> ratatui::buffer::Buffer {
        draw_top(100, height, scroll)
    }

    fn draw_top(width: u16, height: u16, scroll: usize) -> ratatui::buffer::Buffer {
        draw_over(width, height, 0, scroll)
    }

    /// The same in a pane that ends `below` rows before the screen does, as
    /// it does over the player bar.
    fn draw_over(width: u16, height: u16, below: u16, scroll: usize) -> ratatui::buffer::Buffer {
        let r = results();
        let tracks = tracklist::TrackListState::default();
        let g = grid::GridState::default();
        let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
        let favourites = crate::shell::Kept::default();
        geometry::draw(width, height + below, move |f, area, p| {
            render(
                f,
                Rect { height, ..area },
                p,
                View {
                    query: "daft punk",
                    typing: false,
                    pending: false,
                    results: &r,
                    tab: 0,
                    tracks: &tracks,
                    grid: &g,
                    liked: &carousel::nobody,
                    rows: &c,
                    top: TopSection::default(),
                    scroll,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        })
    }

    #[test]
    fn a_short_pane_cuts_the_section_at_the_fold_and_scrolls_to_the_rest() {
        // As the artist page and the home rows do: the section at the foot
        // shows as much of itself as fits, and the sections past it come
        // up when the selection moves into them. The covers used to be
        // dropped whole to make room for the tracks, so a short pane showed
        // a tab with no artists on it at all.
        let buf = draw_at(0, 16);
        let text = geometry::text(&buf);
        assert!(
            section_at(&buf, "Artists").is_some(),
            "the artists lead:\n{text}"
        );
        // A cut card keeps its cover and loses its name, as the home rows
        // do: a label over a squeezed circle read as text cutting the art.
        assert!(
            geometry::find(&buf, "Artist 0").is_none(),
            "the name is below the fold:\n{text}"
        );
        assert!(
            section_at(&buf, "Tracks").is_none(),
            "the tracks are below the fold:\n{text}"
        );

        let buf = draw_scrolled(16, 2);
        let text = geometry::text(&buf);
        assert!(
            section_at(&buf, "Tracks").is_some(),
            "scrolled to, the tracks show:\n{text}"
        );
        assert!(
            text.contains("Track 0"),
            "with a row under the heading:\n{text}"
        );
        assert!(
            section_at(&buf, "Artists").is_none(),
            "and the artists have scrolled off:\n{text}"
        );
    }

    #[test]
    fn the_card_rows_have_no_scrollbar_and_cut_the_card_at_the_edge() {
        // Reported: a scrollbar beside each single row of covers, and the
        // card that did not fit across dropped rather than cut the way
        // every other row of covers is. Both came from drawing the rows as
        // grids; they are carousels now, like the artist page's.
        // At 95 wide five cards fit with three columns over: too few for a
        // sixth, so nothing but a scrollbar could reach the last column.
        let buf = draw_top(95, 40, 0);
        let text = geometry::text(&buf);
        let heading = section_at(&buf, "Artists").expect("the artist row");
        let label = geometry::find(&buf, "Artist 0").expect("its first card");
        let last = buf.area.width - 1;
        // Under the heading, whose "See all" hint reaches the edge.
        for y in heading.row + 1..=label.row {
            assert_eq!(
                buf[(last, y)].symbol(),
                " ",
                "no scrollbar in the last column on row {y}:\n{text}"
            );
        }
        // At 100 wide the eight columns over are enough of a sixth card to
        // be worth cutting rather than dropping: its name starts where the
        // five whole cards end.
        let buf = draw_top(100, 40, 0);
        let text = geometry::text(&buf);
        let label = geometry::find(&buf, "Artist 0").expect("the first card");
        let five = 5 * usize::from(carousel::card_width() + 3);
        assert!(
            geometry::row(&buf, label.row)
                .chars()
                .skip(five)
                .any(|c| c != ' '),
            "the sixth card is cut at the edge, not dropped:\n{text}"
        );
    }

    #[test]
    fn the_keys_and_the_renderer_agree_on_where_the_tracks_start() {
        // The list starts wherever the covers end, and the keys scroll it
        // against that height. Read off the drawing rather than trusting
        // the sum: at scroll 0 the two card sections are above it, at
        // scroll 1 one is, at scroll 2 none.
        for scroll in 0..3 {
            let buf = draw_scrolled(60, scroll);
            let heading = section_at(&buf, "Tracks").expect("the tracks");
            let body = 60 - HEADER_ROWS;
            assert_eq!(
                buf.area.height - heading.row - 1,
                tracks_height(&results(), scroll, body),
                "at scroll {scroll}:\n{}",
                geometry::text(&buf)
            );
        }
    }

    #[test]
    fn no_section_heading_is_ever_left_without_its_content() {
        // A heading with nothing under it reads as a list that failed to
        // load, which is worse than the section not being there. The least
        // there is to see under each: for the tracks the names of the columns
        // and a track, and for the others a row of the covers. From the foot
        // of the page up, as each ends where the one below it starts.
        let sections = [("Tracks", 2), ("Albums", 1), ("Artists", 1)];
        for scroll in 0..3 {
            let mut shown = std::collections::HashSet::new();
            for height in HEADER_ROWS + 1..60 {
                let buf = draw_scrolled(height, scroll);
                let mut end = height;
                for (name, least) in sections {
                    let Some(heading) = section_at(&buf, name) else {
                        continue;
                    };
                    shown.insert(name);
                    let under = (heading.row + 1..end)
                        .filter(|y| geometry::occupied(&buf, *y).is_some())
                        .count();
                    assert!(
                        under >= least,
                        "{under} rows under {name} at scroll {scroll}, height {height}:\n{}",
                        geometry::text(&buf)
                    );
                    end = heading.row;
                }
            }
            assert_eq!(shown.len(), 3 - scroll, "at scroll {scroll}: {shown:?}");
        }
    }

    #[test]
    fn top_results_never_draws_past_its_pane() {
        // The pane ends where the now-playing bar begins: anything drawn
        // below it is on the bar, or hidden under it.
        for scroll in 0..3 {
            for height in 1..60 {
                let buf = draw_over(100, height, 20, scroll);
                let past = (height..height + 20).find(|y| geometry::occupied(&buf, *y).is_some());
                let text = geometry::text(&buf);
                assert_eq!(past, None, "scroll {scroll}, height {height}:\n{text}");
            }
        }
    }

    /// Where a section heading sits, ignoring the tab strip above it,
    /// which now carries the same words in the same case.
    fn section_at(buf: &ratatui::buffer::Buffer, name: &str) -> Option<geometry::Span> {
        (HEADER_ROWS..buf.area.height).find_map(|y| {
            let line = geometry::row(buf, y);
            line.trim_start().starts_with(name).then(|| geometry::Span {
                start: line.len() as u16 - line.trim_start().len() as u16,
                end: 0,
                row: y,
            })
        })
    }

    /// The search view with the box focused or not.
    fn with_box(typing: bool) -> ratatui::buffer::Buffer {
        let r = results();
        let tracks = tracklist::TrackListState::default();
        let g = grid::GridState::default();
        let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
        let favourites = crate::shell::Kept::default();
        geometry::draw(64, 20, move |f, area, p| {
            render(
                f,
                area,
                p,
                View {
                    query: "daft punk",
                    typing,
                    pending: false,
                    results: &r,
                    tab: 0,
                    tracks: &tracks,
                    grid: &g,
                    liked: &carousel::nobody,
                    rows: &c,
                    top: TopSection::default(),
                    scroll: 0,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        })
    }

    #[test]
    fn the_query_sits_inside_a_rounded_box() {
        let buf = with_box(true);
        let text = geometry::text(&buf);
        for corner in ['╭', '╮', '╰', '╯'] {
            assert!(text.contains(corner), "the box has its {corner}:\n{text}");
        }

        // The query is inside it, not above or below.
        let query = geometry::find(&buf, "daft punk").expect("the query");
        let top = geometry::find(&buf, "╭").expect("the top edge");
        let bottom = geometry::find(&buf, "╰").expect("the bottom edge");
        assert!(
            top.row < query.row && query.row < bottom.row,
            "the query is between the edges:\n{text}"
        );
    }

    #[test]
    fn the_tabs_clear_the_box_rather_than_overwriting_it() {
        // The box is three rows where the field was one; drawn at the old
        // offset the tabs landed on its bottom edge.
        let buf = with_box(false);
        let bottom = geometry::find(&buf, "╰").expect("the bottom edge");
        let tabs = geometry::find(&buf, "Top results").expect("the tabs");
        assert!(
            tabs.row > bottom.row,
            "the tabs sit below the box:\n{}",
            geometry::text(&buf)
        );
    }

    #[test]
    fn artists_are_round_and_albums_are_not() {
        let r = results();
        assert!(items(&r, Tab::Artists)[0].card().round);
        assert!(!items(&r, Tab::Albums)[0].card().round);
    }

    #[test]
    fn a_card_carries_what_it_opens() {
        // Enter on a search result has to reach the same album the
        // collection grid would open.
        let r = results();
        assert!(matches!(
            &items(&r, Tab::Albums)[0].card().target,
            Some(super::super::carousel::Target::Album(id)) if id == "0"
        ));
        assert!(matches!(
            items(&r, Tab::Playlists)[0].card().target,
            Some(super::super::carousel::Target::Playlist(_))
        ));
    }

    #[test]
    fn top_results_leads_with_tracks() {
        // The web client mixes the kinds there. A terminal tab that mixed
        // them would need the fifth renderer this rewrite removed, so Top
        // gives the tracks — what someone searching a song wants first.
        let r = results();
        assert_eq!(track_rows(&r, Tab::Top).len(), 8);
        assert!(items(&r, Tab::Top).is_empty());
    }

    #[test]
    fn the_tracks_found_are_read_where_they_are() {
        // Asked for on every frame and key: a local library answers with
        // every track that matches, thousands of them for a short word.
        let r = results();
        for tab in [Tab::Top, Tab::Tracks] {
            let rows = track_rows(&r, tab);
            assert_eq!((rows.as_ptr(), rows.len()), (r.tracks.as_ptr(), 8));
        }
        assert!(track_rows(&r, Tab::Albums).is_empty());
    }

    #[test]
    fn the_active_tab_is_marked() {
        let buf = draw(1);
        let tracks = geometry::find(&buf, "Tracks").expect("the Tracks tab");
        let albums = geometry::find(&buf, "Albums").expect("the Albums tab");
        assert_ne!(
            buf[(tracks.start, tracks.row)].bg,
            buf[(albums.start, albums.row)].bg,
            "the chosen tab is filled and the others are not"
        );
    }

    #[test]
    fn a_query_that_found_nothing_says_so() {
        let empty = Results {
            query: "zzz".into(),
            ..Default::default()
        };
        let tracks = tracklist::TrackListState::default();
        let g = grid::GridState::default();
        let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(100, 30, move |f, area, p| {
            render(
                f,
                area,
                p,
                View {
                    query: "zzz",
                    liked: &carousel::nobody,
                    typing: false,
                    pending: false,
                    results: &empty,
                    tab: 0,
                    tracks: &tracks,
                    grid: &g,
                    rows: &c,
                    top: TopSection::default(),
                    scroll: 0,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        });
        assert!(geometry::text(&buf).contains("Nothing found"));
    }

    #[test]
    fn before_any_search_the_pane_is_quiet() {
        let tracks = tracklist::TrackListState::default();
        let g = grid::GridState::default();
        let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
        let favourites = crate::shell::Kept::default();
        let buf = geometry::draw(100, 30, move |f, area, p| {
            render(
                f,
                area,
                p,
                View {
                    query: "",
                    liked: &carousel::nobody,
                    typing: true,
                    pending: false,
                    results: &Results::default(),
                    tab: 0,
                    tracks: &tracks,
                    grid: &g,
                    rows: &c,
                    top: TopSection::default(),
                    scroll: 0,
                    favourites: &favourites,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                },
                |_, _, _, _| false,
            )
        });
        let text = geometry::text(&buf);
        assert!(
            !text.contains("Nothing found"),
            "nothing was searched for yet:\n{text}"
        );
    }

    #[test]
    fn rendering_into_any_size_does_not_panic() {
        for (w, h) in [(1u16, 1u16), (20, 5), (100, 30), (200, 60)] {
            let r = results();
            let tracks = tracklist::TrackListState::default();
            let g = grid::GridState::default();
            let c = <[carousel::CarouselState; TopSection::ALL.len()]>::default();
            let favourites = crate::shell::Kept::default();
            let _ = geometry::draw(w, h, move |f, area, p| {
                render(
                    f,
                    area,
                    p,
                    View {
                        query: "q",
                        liked: &carousel::nobody,
                        typing: true,
                        pending: false,
                        results: &r,
                        tab: 0,
                        tracks: &tracks,
                        grid: &g,
                        rows: &c,
                        top: TopSection::default(),
                        scroll: 0,
                        favourites: &favourites,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                    },
                    |_, _, _, _| false,
                )
            });
        }
    }

    #[test]
    fn each_part_of_the_header_waits_until_the_pane_can_hold_it() {
        // A short pane drops the header from the bottom up: the search box
        // at three rows, the tabs at seven, the body at nine. Nothing said
        // where those steps fall, so a part could start appearing a row
        // earlier or later and only a squashed terminal would show it.
        let seen = |height: u16| geometry::text(&draw_at(0, height));

        assert!(
            !seen(2).contains('\u{256d}'),
            "the box needs three rows, not two"
        );
        assert!(seen(3).contains('\u{256d}'), "at three rows the box starts");

        assert!(
            !seen(6).contains("Top results"),
            "the tabs need seven rows, not six"
        );
        assert!(
            seen(7).contains("Top results"),
            "at seven rows the tabs fit"
        );

        // The body sits under HEADER_ROWS, so it needs one row more again.
        assert!(
            !seen(8).contains("Pane too short"),
            "no body above HEADER_ROWS"
        );
        assert!(
            seen(9).contains("Pane too short"),
            "at nine rows the body starts"
        );
    }
}
