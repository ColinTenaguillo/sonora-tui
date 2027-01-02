//! The Titres view: every track the user has favourited.
//!
//! Drawn row by row rather than with `Table`, because each row carries a
//! thumbnail. `Table` paints its own cells, leaving nowhere for an image
//! protocol to write, so the columns are laid out here instead.

use ratatui::layout::{Alignment, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::carousel::truncate;
use super::theme::Palette;
use crate::domain::sorting::{SortBy, Sorting};
use crate::domain::Track;

/// Three rows so the text has a row exactly at the thumbnail's middle — two
/// rows have no middle row, which left every row's text aligned with the top
/// of its cover instead. Nothing is added for separation: a trailing blank
/// line cost a quarter of the pane, and the rows are already told apart by
/// their artwork, the selected one by its band.
pub(super) const ROW_HEIGHT: u16 = 3;

/// Three rows of cover, whose width `square_width` derives from them: at a
/// terminal cell's aspect (roughly 7x14px) that comes out about square, and
/// four rows would leave it tall and narrow.
const THUMB_ROWS: u16 = 3;
/// Columns between the thumbnail and the title.
const THUMB_GAP: u16 = 1;

/// The column a row's thumbnail takes, gutter included.
///
/// The artwork itself gets `square_width`, which is what makes it square at
/// this terminal's cell; the gutter is added rather than taken out of it, or
/// the image is fitted to a narrower box and stops short of filling its
/// rows — which showed as a selection band standing well above the cover it
/// was meant to be behind.
fn thumb_width() -> u16 {
    super::carousel::square_width(THUMB_ROWS) + THUMB_GAP
}
/// Rows above the list for the plain Tracks view: the heading, a blank, the
/// filter box's three rows, a blank, then the column headers and a blank.
pub(super) const HEADER_ROWS: u16 = super::inputbox::HEADED_ROWS + 2;

/// Rows above the list when the caller has drawn its own heading and box:
/// just the column headers and a blank line. Search reuses this view under
/// its own tabs, and a second "Tracks" heading with a second filter box
/// under the search box would be the same furniture twice.
const BARE_HEADER_ROWS: u16 = super::carousel::HEADING_ROWS;

/// The column each side of a row that the selection ring is drawn in.
const RING_WIDTH: u16 = 1;

/// An opened album or playlist puts a cover and its details above all that.
/// The cover is 8 rows, plus a blank line under it.
const BANNER_ROWS: u16 = 9;

/// The fewest steps between the track its header goes compact on and the one
/// it is whole again on: with room for a track or two under the whole one,
/// they would be neighbours, and it would come and go from one to the other.
const TURN_STEPS: usize = 3;

/// What its filter box says with nothing typed.
const BANNER_HINT: &str = "Filter this list";

pub use crate::domain::sorting::Column;

#[derive(Debug, Default)]
pub struct TrackListState {
    pub selected: usize,
    /// First visible track.
    pub offset: usize,
    /// Whether the page's header is the compact one, as
    /// [`Self::settle_under`] last left it.
    pub compact: bool,
    pub filter: String,
    /// Whether the rows are kept to the favourites among what the filter
    /// box keeps: Sonora's "Favorites only".
    pub favourites_only: bool,
    /// The column the rows are ordered by, or none for the order the list
    /// came in: an album's track numbers, a playlist's own sequence.
    pub sort: Option<Column>,
    /// Whether I turned the columns the other way from how O orders them.
    pub reversed: bool,
    /// Which of `Column::ALL` the list was last drawn with, which alone
    /// knows: the width, the page around it and the rows the filter
    /// kept each drop some. None while it has no rows, whose heading
    /// alone would settle a kept sort on the two columns it keeps.
    pub(super) drawn: std::cell::Cell<[bool; Column::ALL.len()]>,
    /// What its rows gave the columns to say when it was last drawn with
    /// any: a filter that then finds nothing keeps their columns, as a
    /// search of Sonora's does, rather than fold them all away.
    pub(super) filled: std::cell::Cell<Filled>,
    /// Whether it took up the sort kept for it once it was drawn. From
    /// then on the sort is O and I's alone: a pane narrowed or widened,
    /// or a way back to it, leaves the rows under the cursor as they are.
    pub recalled: bool,
    /// Where the list comes in the order its songs were added and its
    /// service dates none of them, which end is the newest: a sort by
    /// Added then goes by that order, and no date is shown. Set from what
    /// is on screen as it is drawn.
    pub arrival: Option<music::Arrival>,
    /// Whether it can be put in the order of its genres, in the one its
    /// tracks were liked in, or in none at all, as Sonora offers on a
    /// playlist, an album and Tracks but not on an artist's songs or what a
    /// search found. Set as it is drawn.
    pub mixes: bool,
    /// What each track's place in the random order is made with, so the
    /// order holds still from one frame to the next, whatever is filtered
    /// out of it. Another is made each time the list is opened.
    pub(super) seed: std::hash::RandomState,
    /// Whether it holds no track at all, as one still to be read: that it
    /// then draws none is not the filter's doing. Set as it is drawn.
    pub empty: bool,
    /// What `v` picked: each a track, and which of its copies in the
    /// list. Not a row, which a filter, a sort or a queue playing on gives
    /// to another track: what was picked stays picked wherever it is
    /// drawn, and while it is not.
    pub(super) picked: std::collections::HashSet<Pick>,
}

/// A track of a list and which of its copies there, counted from the top:
/// a playlist may hold a song twice, and one copy picked is not the other.
type Pick = (crate::domain::TrackId, usize);

/// What a pick of each of `rows` is kept as, top down.
fn picks_of<'a>(rows: impl IntoIterator<Item = &'a Track>) -> Vec<Pick> {
    let mut copies = std::collections::HashMap::new();
    let pick = |track: &'a Track| {
        let copy: &mut usize = copies.entry(&track.id).or_default();
        *copy += 1;
        (track.id.clone(), *copy - 1)
    };
    rows.into_iter().map(pick).collect()
}

impl TrackListState {
    /// What the rows shown give the columns to say, kept for a filter
    /// that then finds nothing.
    fn filled_by(&self, tracks: &[&Track], favourites: &super::Kept) -> Filled {
        let searched_in_vain = tracks.is_empty() && !self.filter.is_empty();
        let filled = match searched_in_vain {
            true => self.filled.get(),
            false => Filled::by(tracks, favourites),
        };
        let filled = Filled {
            dated: filled.dated && self.arrival.is_none(),
            ..filled
        };
        self.filled.set(filled);
        filled
    }

    /// What is said in place of the rows where the filter, or the switch to
    /// the favourites, keeps none of its tracks.
    fn none_kept(&self) -> Option<&'static str> {
        match self.filter.trim().is_empty() {
            _ if self.empty => None,
            false => Some("No matches"),
            true => self.favourites_only.then_some("No favourites here"),
        }
    }

    /// The columns the sort key walks: those on screen, as a sort by one
    /// that is not would look like a key that scrambles the list. Added
    /// too on a list drawn in the order its songs were added, which that
    /// sort keeps or turns round; and the sorts no column stands for, where
    /// the list has them.
    pub fn sortable(&self) -> Vec<Column> {
        let drawn = self.drawn.get();
        if !drawn.contains(&true) {
            return Vec::new();
        }
        let offered = |(column, drawn): &(Column, bool)| match column {
            Column::Added => *drawn || self.arrival.is_some(),
            Column::Liked => self.mixes && self.filled.get().liked,
            Column::Random => self.mixes,
            Column::Genre => self.mixes && self.filled.get().genred,
            Column::AddedBy => self.filled.get().shared,
            _ => *drawn,
        };
        let columns = Column::ALL.into_iter().zip(drawn).filter(offered);
        columns.map(|(column, _)| column).collect()
    }

    /// Whether a heart given or taken back can move its rows.
    pub(super) fn follows_hearts(&self) -> bool {
        self.favourites_only || self.sort == Some(Column::Liked)
    }

    /// Put the rows in another random order.
    pub fn deal_again(&mut self) {
        self.seed = Default::default();
    }

    /// Order by the next of `available`, starting at the first and ending
    /// back at the list's own order. The direction stays: reversed once,
    /// every column walked after is reversed too. A column the list does
    /// not have -- chosen on a wider one -- starts the walk over.
    pub fn next_sort(&mut self, available: &[Column]) {
        let at = self
            .sort
            .and_then(|current| available.iter().position(|c| *c == current));
        self.sort = match at {
            None => available.first().copied(),
            Some(at) => available.get(at + 1).copied(),
        };
    }

    /// Flip the direction. With no column chosen, it is the title Z to A
    /// rather than nothing, even reversed already by an I that O walked
    /// back past.
    pub fn reverse_sort(&mut self) {
        if self.sort.is_none() {
            self.sort = Some(Column::Title);
            self.reversed = false;
        }
        self.reversed = !self.reversed;
    }

    /// Whether the rows run from `column`'s highest down.
    fn descends(&self, column: Column) -> bool {
        column.descends() != self.reversed
    }

    /// The sort to keep for it; none in the list's own order.
    pub fn sorting(&self) -> Option<Sorting> {
        self.sort.map(|column| Sorting::new(column, self.reversed))
    }

    /// Take up the sort `kept`: the list's own order for none, or for a
    /// column it does not draw, as O walks only those. Before it is first
    /// drawn every column counts, and it is taken up again once it is;
    /// after that, never. The own order leaves the direction be, as O
    /// walking back to it does.
    pub fn recall(&mut self, kept: Option<&Sorting>) {
        if self.recalled {
            return;
        }
        let drawn = self.sortable();
        let waits = kept.is_some_and(|k| k.column == Column::Liked) && !self.filled.get().hearted;
        self.recalled = !drawn.is_empty() && !waits;
        let kept = kept.filter(|k| drawn.is_empty() || drawn.contains(&k.column));
        self.sort = kept.map(|k| k.column);
        if let Some(kept) = kept {
            self.reversed = kept.reversed();
        }
    }

    pub fn step(&mut self, down: bool, len: usize, visible: usize) {
        super::cursor::step(&mut self.selected, down, 1, len);
        self.scroll_into_view(visible);
    }

    /// Whether anything is picked, drawn or not.
    pub fn has_picks(&self) -> bool {
        !self.picked.is_empty()
    }

    /// The picked rows of `rows`, the list as it is drawn, top down.
    pub fn picked_of<'a>(&self, rows: impl IntoIterator<Item = &'a Track>) -> Vec<usize> {
        if self.picked.is_empty() {
            return Vec::new();
        }
        let picked = |(row, pick)| self.picked.contains(&pick).then_some(row);
        let picks = picks_of(rows).into_iter().enumerate();
        picks.filter_map(picked).collect()
    }

    /// Exactly `picked` of `rows` picked, and nothing else.
    pub fn pick(&mut self, rows: &[Track], picked: impl IntoIterator<Item = usize>) {
        let picks = picks_of(rows);
        let pick = |row: usize| picks.get(row).cloned();
        self.picked = picked.into_iter().filter_map(pick).collect();
    }

    /// Every one of `rows` picked, with what was already.
    pub fn pick_all(&mut self, rows: &[Track]) {
        self.picked.extend(picks_of(rows));
    }

    /// The highlighted row of `rows` picked, or let go if it was.
    pub fn toggle_pick(&mut self, rows: &[Track]) {
        let Some(pick) = picks_of(rows).into_iter().nth(self.selected) else {
            return;
        };
        if !self.picked.remove(&pick) {
            self.picked.insert(pick);
        }
    }

    /// A step for `j` or `k` or an arrow, and whether `code` was one.
    pub fn on_step_key(
        &mut self,
        code: crossterm::event::KeyCode,
        len: usize,
        visible: usize,
    ) -> bool {
        use crossterm::event::KeyCode;
        let down = match code {
            KeyCode::Char('j') | KeyCode::Down => true,
            KeyCode::Char('k') | KeyCode::Up => false,
            _ => return false,
        };
        self.step(down, len, visible);
        true
    }

    /// Pull `offset` just far enough that `selected` is on screen.
    pub fn scroll_into_view(&mut self, visible: usize) {
        super::cursor::scroll_into_view(&mut self.offset, self.selected, visible);
    }

    /// The window over the cursor as the list is about to be drawn, `len`
    /// rows long: a key scrolled it against the rows there were then, and
    /// the pane may have been resized since. Its header leaves room for
    /// `whole` rows, and for `compact` once it is down to its compact one,
    /// where the page can draw that. It does not change while its own
    /// filter box is `typing`.
    pub fn settle_under(
        &mut self,
        len: usize,
        (whole, compact): (usize, Option<usize>),
        typing: bool,
    ) {
        let gained = tracks_gained(whole, compact);
        let was = self.compact;
        if !typing {
            self.compact = self.wants_compact(len, whole, gained);
        }
        self.compact &= compact.is_some();
        match (was, self.compact) {
            (false, true) => self.offset = self.offset.saturating_sub(gained),
            (true, false) => self.offset += gained,
            _ => {}
        }
        // Nothing to show may be waiting to be read again: the window is
        // kept for then.
        if len == 0 {
            return;
        }
        let rows = match compact {
            Some(rows) if self.compact => {
                self.offset = self.offset.min(self.selected.saturating_sub(gained));
                rows
            }
            _ => whole,
        };
        self.scroll_into_view(rows);
        self.offset = self.offset.min(len.saturating_sub(rows));
    }

    /// Whether the header is to be the compact one, which `gained` more
    /// tracks show under than the `whole` there is room for otherwise.
    ///
    /// It changes where the tracks stay in place on screen: the rows it
    /// gives up go to as many tracks scrolled past, back above the others.
    /// So it waits for that many to be, and a list with room for all of it
    /// under the compact one never has enough. On the way up that many are
    /// kept over the cursor, for the whole one to take their rows back.
    fn wants_compact(&self, len: usize, whole: usize, gained: usize) -> bool {
        let turn = gained + whole.saturating_sub(1).max(TURN_STEPS);
        let past = self.compact || whole == 0 || self.selected >= turn;
        // Nothing to show may be waiting to be read again.
        let long = len == 0 || len > whole + gained;
        past && self.selected > gained && long
    }

    pub fn clamp(&mut self, len: usize) {
        super::cursor::clamp(&mut self.selected, &mut self.offset, len);
    }
}

/// How many more tracks show under the compact header, with room for
/// `compact` of them, than under the whole one, with room for `whole`.
/// None counts where the whole one leaves room for no track: there is none
/// to keep in place, and it is given up as soon as the first is left.
fn tracks_gained(whole: usize, compact: Option<usize>) -> usize {
    match whole {
        0 => 0,
        _ => compact.unwrap_or(whole).saturating_sub(whole),
    }
}

/// The rows the selection may land in under the header: the whole ones,
/// the cut row at the fold being scrolled up rather than landed on.
///
/// `banner` is `Some(has_cover)` when an opened album or playlist heads
/// the list. Counted from the same header the renderer draws under, or
/// the keys ran the selection below the last row drawn.
pub fn visible_rows_of(height: u16, banner: Option<bool>, chrome: Chrome) -> usize {
    let body = height.saturating_sub(header_rows_of(banner, chrome));
    super::cursor::landable(super::cursor::fit(body, ROW_HEIGHT, 0))
}

/// The tracks the filter box keeps, each with where it stands in the
/// list: title, artist, album or who added it, matched as
/// [`super::fuzzy::rank`] matches -- without case or accents, a word at a
/// time.
pub fn filter<'a>(tracks: &'a [Track], needle: &str) -> Vec<(usize, &'a Track)> {
    super::fuzzy::ranked(tracks.iter().enumerate(), needle, |t| {
        let by = t.added_by.iter().map(String::as_str);
        [&*t.title, &t.artist, &t.album]
            .into_iter()
            .chain(by)
            .collect()
    })
}

/// The rows the list shows: what the filter keeps, the `favourites` alone
/// among them where the list is kept to those, in the order the sort asks
/// for. Every reader of the list goes through here, or the keys would
/// move through one order while the screen showed another.
pub fn visible<'a>(
    tracks: &'a [Track],
    state: &TrackListState,
    favourites: &super::Kept,
) -> Vec<&'a Track> {
    let mut kept = filter(tracks, &state.filter);
    if state.favourites_only {
        kept.retain(|(_, t)| favourites.contains(&t.id));
    }
    if let (Some(Column::Added), Some(arrival)) = (state.sort, state.arrival) {
        // The rows came in the order they were added, newest at one end;
        // the filter ranked them by how well they match.
        kept.sort_by_key(|(at, _)| *at);
        let newest_first = arrival == music::Arrival::NewestFirst;
        if newest_first != state.descends(Column::Added) {
            kept.reverse();
        }
    } else if let Some(column) = state.sort {
        let descends = state.descends(column);
        let fold = super::fuzzy::fold;
        match column {
            Column::Title => order_by(&mut kept, descends, |t| fold(&t.title)),
            Column::Artist => order_by(&mut kept, descends, |t| fold(&t.artist)),
            Column::Album => order_by(&mut kept, descends, |t| fold(&t.album)),
            Column::Genre => order_by(&mut kept, descends, |t| {
                t.genres.iter().map(|g| fold(g)).collect::<Vec<_>>()
            }),
            Column::Year => order_by(&mut kept, descends, |t| {
                t.released.map(music::ReleaseDate::parts)
            }),
            Column::Added => order_by(&mut kept, descends, |t| t.added.as_deref()),
            Column::AddedBy => order_by(&mut kept, descends, |t| t.added_by.as_deref().map(fold)),
            Column::Liked => order_by(&mut kept, descends, |t| favourites.since(&t.id)),
            Column::Random => {
                use std::hash::BuildHasher;
                kept.sort_by_cached_key(|(_, t)| state.seed.hash_one(&t.id));
            }
            Column::Plays => order_by(&mut kept, descends, |t| t.plays),
            Column::Duration => order_by(&mut kept, descends, |t| t.duration),
        }
    }
    kept.into_iter().map(|(_, t)| t).collect()
}

/// Put the rows `kept` in the order of their `key`, from the highest down
/// when it `descends`; rows with the same one stay in the order they had. The
/// key is made once a row, as in Sonora, rather than at every comparison: a
/// list is sorted anew on every frame.
fn order_by<'a, K: Ord>(
    kept: &mut [(usize, &'a Track)],
    descends: bool,
    key: impl Fn(&'a Track) -> K,
) {
    match descends {
        true => kept.sort_by_cached_key(|&(_, t)| std::cmp::Reverse(key(t))),
        false => kept.sort_by_cached_key(|&(_, t)| key(t)),
    }
}

/// Column widths for a given pane width.
///
/// Title, artist and album share what is left after the fixed columns, in
/// the same proportions the web client uses. Returned rather than computed
/// inline so the header and the rows cannot drift apart.
struct Columns {
    number: u16,
    thumb: u16,
    title: u16,
    artist: u16,
    album: u16,
    year: u16,
    added: u16,
    /// Who added it, where no day is drawn to name them under.
    added_by: u16,
    plays: u16,
    duration: u16,
}

impl Columns {
    /// Which of `Column::ALL` have room, in its order.
    fn drawn(&self) -> [bool; Column::ALL.len()] {
        let widths = [
            self.title,
            self.artist,
            self.album,
            0,
            self.year,
            self.added,
            self.added_by,
            0,
            self.plays,
            self.duration,
            0,
        ];
        widths.map(|w| w > 0)
    }
}

/// Whether any row can say when it was added: favourites and playlist
/// items carry a date, an album's tracks do not.
fn any_added(tracks: &[&Track]) -> bool {
    tracks.iter().any(|t| t.added.is_some())
}

/// Whether any row knows its length. An album or playlist drawn as a row
/// comes without one from every service, and a TIME column of blanks is a
/// column that says nothing.
fn any_timed(tracks: &[&Track]) -> bool {
    tracks.iter().any(|t| !t.duration.is_zero())
}

/// The room the plays column takes: its widest count or its header, the
/// header's sort arrow, and a blank after it, which keeps the TIME header
/// beside it apart when that one is sorted. None when no row is counted:
/// TIDAL, YouTube and the rest count nothing, and a column of blanks says
/// nothing.
fn plays_width(tracks: &[&Track]) -> u16 {
    let widest = tracks.iter().filter_map(|t| t.plays).max();
    widest.map_or(0, |n| 3 + grouped(n).len().max("PLAYS".len()) as u16)
}

/// A count in threes, "1,234,567", as Sonora writes it.
pub(super) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// The day a track was added, out of the timestamp TIDAL sends.
fn added_day(track: &Track) -> &str {
    track
        .added
        .as_deref()
        .map_or("", |d| d.get(..10).unwrap_or(d))
}

/// Whether every track here belongs to the same record.
///
/// True for an opened album, where the column would repeat one title down
/// the whole list; false for a playlist or a curated row, where it is what
/// tells the tracks apart. An empty list has no column to justify either.
///
/// Tracks with no album at all do not count against it: the API leaves the
/// field empty on some rows, and one blank should not cost the column for
/// every other track.
fn one_album(tracks: &[&Track]) -> bool {
    let mut named = tracks
        .iter()
        .map(|t| t.album.as_str())
        .filter(|a| !a.is_empty());
    match named.next() {
        None => true,
        Some(first) => named.all(|a| a == first),
    }
}

/// What the rows shown give the columns to say. One with nothing in it
/// on any row is left out, as Sonora leaves out a column its rows leave
/// empty: a column of blanks says nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Filled {
    /// Every row is of the same album, which the heading names.
    one_album: bool,
    credited: bool,
    /// Not every row is filed under the same genres, as an album's are.
    genred: bool,
    /// Not every row came out the same year, as those of one album do.
    released: bool,
    dated: bool,
    /// A row names who added it.
    named: bool,
    /// Not every row was added by the same person, as in a shared playlist.
    shared: bool,
    /// A row is a favourite whose day is known, and not the very day ADDED
    /// goes by, as on a list of the favourites themselves.
    liked: bool,
    /// Whether the favourites were read by then: until they are, a list has
    /// no day to go by.
    hearted: bool,
    /// The room the counts take, none when no row is counted.
    plays: u16,
    timed: bool,
}

impl Filled {
    fn by(tracks: &[&Track], favourites: &super::Kept) -> Self {
        Self {
            one_album: one_album(tracks),
            // A list with no rows keeps the column for the ones to come.
            credited: tracks.is_empty() || tracks.iter().any(|t| !t.artist.is_empty()),
            genred: tracks.windows(2).any(|two| two[0].genres != two[1].genres),
            released: tracks.windows(2).any(|two| {
                let [one, next] =
                    [two[0], two[1]].map(|t| t.released.map(music::ReleaseDate::year));
                one != next
            }),
            dated: any_added(tracks),
            named: tracks.iter().any(|t| t.added_by.is_some()),
            shared: (tracks.windows(2)).any(|two| two[0].added_by != two[1].added_by),
            liked: tracks.iter().any(|t| {
                let since = favourites.since(&t.id);
                since.is_some() && since != t.added.as_deref()
            }),
            hearted: favourites.read,
            plays: plays_width(tracks),
            timed: any_timed(tracks),
        }
    }
}

/// The room title, artist and album need to all be drawn.
const THREE_TEXTS: u16 = 50;

/// How title, artist and album share the `flexible` room the other
/// columns leave.
fn text_columns(flexible: u16, one_album: bool, credited: bool) -> (u16, u16, u16) {
    // Below this there is no room for three text columns; drop the album
    // first, then the artist, rather than squeezing all three to nothing.
    let (title, artist, album) = if one_album {
        // No album column: it is the same album on every row.
        let title = flexible * 60 / 100;
        (title, flexible - title, 0)
    } else if flexible < 30 {
        (flexible, 0, 0)
    } else if flexible < THREE_TEXTS {
        (flexible / 2, flexible - flexible / 2, 0)
    } else {
        let title = flexible * 40 / 100;
        let artist = flexible * 30 / 100;
        (title, artist, flexible - title - artist)
    };
    match credited {
        true => (title, artist, album),
        // The title has the room of an artist no row names.
        false => (title + artist, 0, album),
    }
}

fn columns(width: u16, filled: Filled) -> Columns {
    let width = width.saturating_sub(RING_WIDTH * 2);
    let number = 4;
    let duration = if filled.timed { 6 } else { 0 };
    // A day, "2020-04-04", and the gap before TIME. Neither it nor the
    // count in a narrow pane, where the title needs the room more.
    let roomy = width >= 70;
    let added = if filled.dated && roomy { 12 } else { 0 };
    let added_by = if filled.named && !filled.dated && roomy {
        12
    } else {
        0
    };
    let plays = if roomy { filled.plays } else { 0 };
    let fixed = number + thumb_width() + duration + added + added_by + plays;
    let flexible = width.saturating_sub(fixed);
    // A year and the gap after it, or its sorted header. The first to go:
    // only where the three text columns keep their room.
    let year = match filled.released && flexible >= THREE_TEXTS + 8 {
        true => 8,
        false => 0,
    };
    let flexible = flexible - year;
    let (title, artist, album) = text_columns(flexible, filled.one_album, filled.credited);

    Columns {
        number,
        thumb: thumb_width(),
        title,
        artist,
        album,
        year,
        added,
        added_by,
        plays,
        duration,
    }
}

pub struct TrackList<'a> {
    pub labels: Labels,
    pub tracks: &'a [&'a Track],
    pub state: &'a TrackListState,
    pub focused: bool,
    /// The track currently playing, marked in place of its number.
    pub playing: Option<crate::domain::TrackId>,
    /// What quality that track is playing at, which is the colour the web
    /// client tints the row with.
    pub tier: super::nowplaying::Tier,
    /// Set when the user opened a playlist or album, rather than looking at
    /// their favourites. Without it an opened album was indistinguishable
    /// from the Tracks view: same heading, same everything.
    pub banner: Option<Banner<'a>>,
    /// Whether this list draws its own heading and filter box, or the
    /// caller has already drawn them.
    pub chrome: Chrome,
    /// Whether the filter box has the keyboard, so it can show a caret.
    /// Without one there is nothing to say a keystroke goes into the box
    /// rather than driving the list.
    pub filtering: bool,
    /// The ids of the user's favourites, for the mark at the end of a row.
    /// A track reached through an album, a playlist or a search carries no
    /// `added` date of its own, so membership is the only thing that says
    /// whether it is one.
    pub favourites: &'a super::Kept,
}

/// What the text columns after the title are headed: a track's artist and
/// album, or what stands in them on a row that is a record of its own --
/// the Albums and Playlists views drawn as a list.
#[derive(Debug, Clone, Copy)]
pub struct Labels {
    pub artist: &'static str,
    pub album: &'static str,
}

impl Labels {
    pub const TRACKS: Self = Self {
        artist: "ARTIST",
        album: "ALBUM",
    };
}

/// The header an opened album or playlist gets: its cover and what it is.
pub struct Banner<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub detail: &'a str,
    pub cover: Option<&'a str>,
    /// Whether the cover is an avatar rather than a record sleeve. An
    /// artist opens into a moment of this view before their own page
    /// arrives, and their photo drawn square here flashed from round to
    /// square and back again.
    pub round: bool,
    /// Whether the account has this collection: the heart after its name.
    pub liked: bool,
}

pub use super::layout::Chrome;

/// The rows a banner takes: its cover's height, or just its lines of text
/// when it has no cover.
///
/// A row opened with "see all" is not a record and has no artwork, so it is
/// a heading over its contents rather than a picture with text beside it --
/// reserving the cover's rows for it left a band of empty pane.
pub fn banner_rows(has_cover: bool) -> u16 {
    if has_cover {
        BANNER_ROWS
    } else {
        // The title and the detail under it, then the blank the cover's own
        // height would have carried.
        3
    }
}

/// Rows above the track list, which depends on its chrome and its banner.
/// Rows above the first track. `banner` is `Some(has_cover)` when an
/// opened album or playlist heads the list.
pub fn header_rows_of(banner: Option<bool>, chrome: Chrome) -> u16 {
    match (chrome, banner) {
        (Chrome::Bare, _) => BARE_HEADER_ROWS,
        // The banner stands in for the heading rather than sitting above
        // it, so it costs one row less than its own height. Counting both
        // put the body a row below where the columns were drawn, and with a
        // banner up an album showed its cover and not one track.
        (Chrome::Full, Some(has_cover)) => HEADER_ROWS + banner_rows(has_cover) - 1,
        (Chrome::Full, None) => HEADER_ROWS,
    }
}

/// The rows the selection may land in under the compact header.
pub fn rows_under_compact(height: u16) -> usize {
    let height = height.saturating_sub(super::compacthead::ROWS);
    visible_rows_of(height, None, Chrome::Bare)
}

pub fn render<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    list: TrackList<'_>,
    mut draw_cover: F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    if area.width == 0 || area.height == 0 {
        return;
    }

    // A column for the scrollbar, held back whether or not it is drawn.
    let area = super::scrollbar::reserve(area);
    let bottom = area.y + area.height;

    // Whether the album column is worth its width is asked of the tracks,
    // not of the banner: a row like "TIDAL's Top Hits" opens with a banner
    // and every track on it comes from a different record, so keying on the
    // banner dropped the one column that told them apart.
    let tracks = list.tracks;
    let cols = columns(area.width, list.state.filled_by(tracks, list.favourites));
    list.state.drawn.set(match tracks.is_empty() {
        true => [false; Column::ALL.len()],
        false => cols.drawn(),
    });
    let columns_y = render_heading(frame, area, palette, &list, &mut draw_cover);
    if columns_y < bottom {
        render_header(
            frame,
            area,
            columns_y,
            palette,
            &cols,
            list.state,
            list.labels,
        );
    }

    // Measured from where the body actually starts, not from a header of an
    // assumed shape: a banner with no cover is shorter than one with, and
    // reserving the cover's rows anyway left the list stopping short of the
    // player with a band of empty pane under it.
    let has_cover = |b: &Banner<'_>| b.cover.is_some() || b.round;
    let body_y = match &list.banner {
        Some(_) if list.state.compact => columns_y + BARE_HEADER_ROWS,
        banner => area.y + header_rows_of(banner.as_ref().map(has_cover), list.chrome),
    };
    let Some(height) = bottom.checked_sub(body_y) else {
        return;
    };
    let body = Rect {
        y: body_y,
        height,
        ..area
    };
    render_rows(frame, body, palette, &list, &cols, &mut draw_cover);
}

/// What heads the list, and the row its column headers go on. An opened
/// album leads with its cover and details and the plain Tracks view just
/// names itself, each over its filter box; a bare list, whose caller drew
/// all that, puts the headers on its first row.
fn render_heading<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    list: &TrackList<'_>,
    draw_cover: &mut F,
) -> u16
where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let (filter, filtering) = (&list.state.filter, list.filtering);
    match (list.chrome, &list.banner) {
        (Chrome::Bare, _) => area.y,
        (Chrome::Full, Some(b)) if list.state.compact => {
            let head = super::compacthead::Head {
                cover: b.cover,
                round: b.round,
                name: b.title,
                style: palette.page_heading(),
                liked: b.liked,
                about: &|_| vec![b.subtitle.to_owned(), b.detail.to_owned()],
                filter: Some((BANNER_HINT, filter, filtering)),
            };
            super::compacthead::render(frame, area, palette, &head, draw_cover);
            area.y + super::compacthead::ROWS
        }
        (Chrome::Full, Some(b)) => {
            render_banner(frame, area, palette, b, draw_cover);
            let y = area.y + banner_rows(b.cover.is_some() || b.round);
            // Cut at the list's bottom, as the heading's own box is.
            let input = Rect {
                y: y + 2,
                height: super::inputbox::HEIGHT,
                ..area
            }
            .intersection(area);
            super::inputbox::render(frame, input, palette, BANNER_HINT, filter, filtering);
            y + 2 + super::inputbox::HEIGHT + 1
        }
        (Chrome::Full, None) => {
            let hint = "Filter tracks";
            let headed = super::inputbox::render_headed;
            area.y + headed(frame, area, palette, "Tracks", hint, filter, filtering)
        }
    }
}

/// The rows from the top of `area` down, from the list's offset, with the
/// scrollbar beside them.
fn render_rows<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    list: &TrackList<'_>,
    cols: &Columns,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    let (tracks, state) = (list.tracks, list.state);
    if let Some(said) = state.none_kept().filter(|_| tracks.is_empty()) {
        let said = Paragraph::new(said).style(palette.subtitle());
        frame.render_widget(said, area.inner(Margin::new(RING_WIDTH, 0)));
    }
    let bottom = area.y + area.height;
    // A row at the fold shows as much of itself as fits, cut off by the
    // pane's edge the way the web client leaves one half-scrolled -- and the
    // way the home page's own rows do. Counting whole rows alone ended the
    // list on a hard edge with a band of pane under it, which reads as the
    // list having stopped rather than carrying on.
    let fits = super::cursor::fit(area.height, ROW_HEIGHT, 0);
    let visible = fits.0;

    // Only a key scrolls the list, and since the last one it may have lost
    // rows, or room, or taken the place of a grid of covers: the window is
    // put over the cursor as it is drawn, no further down than the last page.
    // Only where the cursor shows: the tracks of a search's top results have
    // the one of its Tracks tab, and would scroll to it with the keys on the
    // artists above them.
    let whole = super::cursor::landable(fits);
    let mut offset = state.offset;
    if list.focused {
        super::cursor::scroll_into_view(&mut offset, state.selected, whole);
    }
    offset = offset.min(tracks.len().saturating_sub(whole));

    // Beside the rows themselves, not the whole pane: the bar marks how far
    // down the list you are, and a bar that started at the heading and
    // stopped short of the player was measuring something nobody scrolls.
    super::scrollbar::render(frame, area, palette, tracks.len(), offset, visible);

    let picked = state.picked_of(tracks.iter().copied());
    for (i, track) in tracks.iter().enumerate().skip(offset).take(visible) {
        // Every row `fit` counts starts above the bottom.
        let y = area.y + (i - offset) as u16 * ROW_HEIGHT;
        let row = Rect {
            x: area.x,
            y,
            width: area.width,
            // The last may be cut by the bottom.
            height: ROW_HEIGHT.min(bottom - y),
        };
        super::mouse::mark(row, super::mouse::Spot::Row(i));
        render_row(
            frame,
            row,
            palette,
            cols,
            track,
            i + 1,
            picked.binary_search(&i).is_ok(),
            list.focused && i == state.selected,
            list.playing.as_ref() == Some(&track.id),
            list.favourites.contains(&track.id),
            list.tier,
            draw_cover,
        );
    }
}

/// The cover and details of an opened album or playlist.
fn render_banner<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    banner: &Banner<'_>,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    const COVER_HEIGHT: u16 = 8;

    // A row opened with "see all" has no artwork of its own -- a row is not
    // a record -- so it gets no cover box at all rather than a grey square
    // standing in for a picture that was never coming. The web does the
    // same: "Custom mixes" is a heading over its contents, with nothing
    // beside it.
    // The text sits beside the cover, two columns from it.
    let (cover_w, cover_h, gap) = if banner.cover.is_some() || banner.round {
        (
            super::carousel::square_width(COVER_HEIGHT).min(area.width),
            COVER_HEIGHT.min(area.height),
            2,
        )
    } else {
        (0, 0, 0)
    };
    let cover = Rect {
        x: area.x,
        y: area.y,
        width: cover_w,
        height: cover_h,
    };

    super::carousel::cover_or_stand_in(
        frame,
        cover,
        palette,
        banner.cover,
        banner.round,
        Some(banner.title),
        draw_cover,
    );

    // Bottom-aligned with the cover, the way the web client stacks it.
    let text_x = area.x + cover_w + gap;
    let Some(text_w) = (area.x + area.width).checked_sub(text_x) else {
        return;
    };

    let lines: [(&str, ratatui::style::Style); 3] = [
        (banner.title, palette.page_heading()),
        (banner.subtitle, palette.title()),
        (banner.detail, palette.subtitle()),
    ];
    // Bottom-aligned against the cover, when there is one: the title sits
    // three rows up from its base. With no cover the heading starts at the
    // top, where a heading belongs.
    let first_y = area.y + cover_h.saturating_sub(3);
    for (i, (text, style)) in lines.iter().enumerate() {
        let y = first_y + i as u16;
        if text.is_empty() || y >= area.y + area.height {
            continue;
        }
        // The heart after the title, in the dimmed colour every other
        // heart has, rather than in the heading's own.
        let heart = super::carousel::heart(i == 0 && banner.liked);
        frame.render_widget(
            Paragraph::new(super::carousel::marked_title(
                text, &heart, text_w, *style, palette,
            )),
            Rect {
                x: text_x,
                y,
                width: text_w,
                height: 1,
            },
        );
    }
}

/// The column headers, on the row `y` of the list in `area`.
fn render_header(
    frame: &mut Frame,
    area: Rect,
    y: u16,
    palette: &Palette,
    cols: &Columns,
    state: &TrackListState,
    labels: Labels,
) {
    let style = palette.subtitle();
    // The sorted column says so, and which way.
    let label = |text: &str, column: Column| match state.sort {
        // No order has no way round.
        Some(sorted) if sorted == column && column != Column::Random => {
            format!("{text} {}", if state.descends(column) { '▼' } else { '▲' })
        }
        _ => text.to_string(),
    };
    // Over the rows' own columns, which sit inside the selection ring.
    let mut cells = Cells::new(area, y, true);
    let mut put = |frame: &mut Frame, text: &str, width: u16, align: Alignment| {
        cells.text(frame, text, width, style, align);
    };

    let (left, centre, right) = (Alignment::Left, Alignment::Center, Alignment::Right);
    put(frame, "#", cols.number, left);
    put(frame, "", cols.thumb, left);
    // A sort by a column not drawn is said beside the title, or the rows
    // would look shuffled.
    let hidden = Column::ALL
        .into_iter()
        .zip(cols.drawn())
        .find(|(column, drawn)| state.sort == Some(*column) && !drawn);
    let title = match hidden {
        Some((column, _)) => {
            let name = match column {
                Column::Title => "TITLE",
                Column::Artist => "ARTIST",
                Column::Album => "ALBUM",
                Column::Genre => "GENRE",
                Column::Year => "YEAR",
                Column::Added => "ADDED",
                // Short: ADDED BY would hide the arrow in 80 columns.
                Column::AddedBy => "BY",
                Column::Liked => "LIKED",
                Column::Plays => "PLAYS",
                Column::Duration => "TIME",
                Column::Random => "RANDOM",
            };
            format!("TITLE · {}", label(name, column))
        }
        None => label("TITLE", Column::Title),
    };
    // Said over the rows it shortens, on every page that lists tracks.
    let title = match state.favourites_only {
        true => format!("{title} · favourites only"),
        false => title,
    };
    put(frame, &title, cols.title, left);
    put(
        frame,
        &label(labels.artist, Column::Artist),
        cols.artist,
        left,
    );
    put(frame, &label(labels.album, Column::Album), cols.album, left);
    put(frame, &label("YEAR", Column::Year), cols.year, left);
    put(frame, &label("ADDED", Column::Added), cols.added, left);
    let by = label("ADDED BY", Column::AddedBy);
    put(frame, &by, cols.added_by, left);
    // Right-aligned, over counts that line up by their last digit, a
    // blank short of the column's edge.
    let plays = format!("{} ", label("PLAYS", Column::Plays));
    put(frame, &plays, cols.plays, right);
    // Centred, so the header sits over the times rather than off to one side.
    put(
        frame,
        &label("TIME", Column::Duration),
        cols.duration,
        centre,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_row<F>(
    frame: &mut Frame,
    area: Rect,
    palette: &Palette,
    cols: &Columns,
    track: &Track,
    number: usize,
    picked: bool,
    selected: bool,
    playing: bool,
    favourite: bool,
    tier: super::nowplaying::Tier,
    draw_cover: &mut F,
) where
    F: FnMut(&mut Frame, Rect, &str, super::artwork::Shape) -> bool,
{
    if selected {
        // The row's content, not its whole pitch: the last of the four rows
        // is the blank line between one row and the next.
        super::theme::selection_band(
            frame,
            Rect {
                height: area.height.min(THUMB_ROWS),
                ..area
            },
            palette,
        );
    }

    // The thumbnail spans the row's three content rows and the text sits on
    // the middle one, which is what puts every cell of the row on the
    // cover's centre line rather than its top edge. A row cut at the fold
    // keeps that line where it is: past the edge, it is not drawn, rather
    // than climbing onto the top of the artwork.
    let mut cells = Cells::new(area, area.y + THUMB_ROWS / 2, THUMB_ROWS / 2 < area.height);

    // A playing track shows a speaker where its number would be, as the web
    // client does — the number is the less useful of the two. A single-cell
    // glyph: an emoji speaker is two cells wide and shunts the title out of
    // line with every other row. And the playing row is lit end to end: its
    // title alone, in white at the plain tier, was any other title.
    let (number, mark, title_style, detail) = if playing {
        let speaker = super::icons::playing().to_string();
        let lit = (palette.playing_row(tier), palette.playing_detail());
        (speaker, palette.playing_mark(tier), lit.0, lit.1)
    } else if track.unavailable {
        let faded = palette.faded();
        (number.to_string(), faded, faded, faded)
    } else {
        let plain = (palette.title(), palette.subtitle());
        (number.to_string(), palette.subtitle(), plain.0, plain.1)
    };
    // A picked row shows that before anything else its number's place
    // could say: it is what the next key acts on.
    let (number, mark) = match picked {
        true => (super::icons::picked().to_string(), palette.accent_text()),
        false => (number, mark),
    };
    cells.put(frame, cols.number, |_| {
        Paragraph::new(Line::styled(number, mark))
    });

    if cells.x + cols.thumb <= cells.right {
        let thumb = Rect {
            x: cells.x,
            y: area.y,
            width: cols.thumb.saturating_sub(THUMB_GAP),
            height: area.height.min(THUMB_ROWS),
        };
        super::carousel::cover_or_stand_in(
            frame,
            thumb,
            palette,
            track.cover.as_deref(),
            false,
            None,
            draw_cover,
        );
    }
    cells.x += cols.thumb;

    // The title carries its marks, so it gets built from spans rather than
    // being one truncated string. A column short of the width, so the marks
    // never touch the artist.
    let marks = marks(track, favourite);
    cells.put(frame, cols.title, |width| {
        let title = &track.title;
        let shown = width.saturating_sub(1);
        Paragraph::new(super::carousel::marked_title(
            title,
            &marks,
            shown,
            title_style,
            palette,
        ))
    });

    let left = Alignment::Left;
    cells.text(frame, &track.artist, cols.artist, detail, left);
    cells.text(frame, &track.album, cols.album, detail, left);
    let year = track.released.map(|date| date.year().to_string());
    cells.text(frame, &year.unwrap_or_default(), cols.year, detail, left);
    // Who added it goes under the day, on the last line of the row.
    let by = track.added_by.as_deref().unwrap_or_default();
    let mut under = Cells {
        x: cells.x,
        ..Cells::new(area, cells.y + 1, area.height >= THUMB_ROWS)
    };
    under.text(frame, by, cols.added.saturating_sub(1), detail, left);
    cells.text(frame, added_day(track), cols.added, detail, left);
    cells.text(frame, by, cols.added_by, detail, left);
    let plays = track.plays.map(grouped).unwrap_or_default();
    let plays = format!(
        "{plays:>w$} ",
        w = usize::from(cols.plays.saturating_sub(1))
    );
    cells.text(frame, &plays, cols.plays, detail, left);

    // Centred in its column: right-aligned, the times sat hard against the
    // pane's edge with the TIME header floating away from them.
    // A length nobody knows is left blank rather than written "0:00": an
    // album the service gave no running time, a quick pick before it plays.
    let time = match track.duration.is_zero() {
        true => String::new(),
        false => super::nowplaying::format_time(track.duration),
    };
    let time = format!("{time:^w$}", w = usize::from(cols.duration));
    cells.text(frame, &time, cols.duration, detail, left);
}

/// Where the next cell of a row goes: along one line, left to right from
/// inside the selection ring, each cell cut at the pane's edge.
struct Cells {
    x: u16,
    right: u16,
    y: u16,
    /// Whether the line is in the pane at all: a row cut at the fold still
    /// moves along it, so what it draws below stays in its columns.
    shown: bool,
}

impl Cells {
    fn new(area: Rect, y: u16, shown: bool) -> Self {
        let (x, right) = (area.x + RING_WIDTH, area.x + area.width);
        Cells { x, right, y, shown }
    }

    /// A cell `width` wide, as `cell` draws it at the width that fits.
    fn put<W>(&mut self, frame: &mut Frame, width: u16, cell: impl FnOnce(u16) -> W)
    where
        W: ratatui::widgets::Widget,
    {
        let fits = width.min(self.right.saturating_sub(self.x));
        if self.shown {
            let at = Rect {
                x: self.x,
                y: self.y,
                width: fits,
                height: 1,
            };
            frame.render_widget(cell(fits), at);
        }
        self.x += width;
    }

    /// Text cut to the cell, placed in it as `align` says.
    fn text(&mut self, frame: &mut Frame, text: &str, width: u16, style: Style, align: Alignment) {
        self.put(frame, width, |width| {
            Paragraph::new(Line::styled(truncate(text, width), style)).alignment(align)
        });
    }
}

/// The marks that follow a title: explicit, then favourite.
///
/// One place, so a change of icon set lands everywhere at once. Both go
/// through `icons`, so they follow whichever set is configured — the plain
/// ones draw on any terminal, the nerd-font ones only where the font is. A
/// favourite marks itself; nothing is drawn when it is not one, so a list
/// with no favourites in it carries no column of empty circles.
fn marks(track: &Track, favourite: bool) -> String {
    let mut out = String::new();
    if track.explicit {
        out.push(' ');
        out.push_str(super::icons::explicit());
    }
    if favourite {
        out.push(' ');
        out.push_str(super::icons::favourite());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode;
    use std::time::Duration;

    fn tracks(n: usize) -> Vec<Track> {
        (0..n)
            .map(|i| Track::sample(&format!("Track {i}"), "An Artist", Duration::from_secs(200)))
            .collect()
    }

    /// Rows that name their artist and their length, of one album or
    /// several, with a date or a count where asked.
    fn filled(one_album: bool, dated: bool, plays: u16) -> Filled {
        Filled {
            one_album,
            credited: true,
            genred: false,
            released: false,
            dated,
            named: false,
            shared: false,
            liked: false,
            hearted: true,
            plays,
            timed: true,
        }
    }

    #[test]
    fn selection_moves_and_clamps_to_the_list() {
        let mut s = TrackListState::default();
        s.on_step_key(KeyCode::Char('j'), 3, 5);
        assert_eq!(s.selected, 1);
        s.on_step_key(KeyCode::Char('j'), 3, 5);
        s.on_step_key(KeyCode::Char('j'), 3, 5);
        assert_eq!(s.selected, 2, "must not run past the last row");
        s.on_step_key(KeyCode::Up, 3, 5);
        assert_eq!(s.selected, 1);
        s.on_step_key(KeyCode::Char('k'), 3, 5);
        s.on_step_key(KeyCode::Char('k'), 3, 5);
        assert_eq!(s.selected, 0, "must not go below zero");
    }

    #[test]
    fn selection_on_an_empty_list_stays_at_zero() {
        let mut s = TrackListState::default();
        s.on_step_key(KeyCode::Down, 0, 5);
        assert_eq!(s.selected, 0);
        assert!(!s.on_step_key(KeyCode::Enter, 0, 5), "not a step");
    }

    #[test]
    fn scrolling_follows_the_selection_and_comes_back() {
        let mut s = TrackListState::default();
        for _ in 0..10 {
            s.on_step_key(KeyCode::Down, 100, 5);
        }
        assert_eq!(s.selected, 10);
        assert_eq!(s.offset, 6, "the window shows 6..11");

        for _ in 0..10 {
            s.on_step_key(KeyCode::Up, 100, 5);
            s.scroll_into_view(5);
        }
        assert_eq!(s.selected, 0);
        assert_eq!(s.offset, 0);
    }

    #[test]
    fn filtering_pulls_the_selection_back_into_the_list() {
        let mut s = TrackListState {
            selected: 90,
            offset: 80,
            ..Default::default()
        };
        s.clamp(4);
        assert_eq!(s.selected, 3);
        s.clamp(0);
        assert_eq!(s.selected, 0);
        assert_eq!(s.offset, 0);
    }

    #[test]
    fn the_filter_matches_title_artist_and_album() {
        let mut t = tracks(3);
        t[0].title = "Dear Mama".into();
        t[1].artist = "2Pac".into();
        t[2].album = "All Eyez On Me".into();

        assert_eq!(filter(&t, "dear").len(), 1);
        assert_eq!(filter(&t, "2PAC").len(), 1, "matching must ignore case");
        assert_eq!(filter(&t, "eyez").len(), 1, "the album counts too");
        assert_eq!(filter(&t, "").len(), 3);
    }

    #[test]
    fn a_rows_cover_has_its_full_width_and_its_text_sits_past_the_gutter_on_its_middle() {
        // The cover used to be two rows with the text on the first, so every
        // row read as top-aligned against its artwork with a blank line
        // hanging under it. Two rows have no middle row; three do.
        let mut all = tracks(2);
        let mut covers: Vec<Rect> = Vec::new();
        for (i, t) in all.iter_mut().enumerate() {
            t.id = crate::domain::TrackId::from(i as u64);
            t.cover = Some("x".into());
        }
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        // A cell on which two columns a row would not be square.
        crate::shell::carousel::set_cell_size(19, 30);
        let buf = crate::shell::geometry::draw(60, 12, |f, area, palette| {
            let refs: Vec<&Track> = all.iter().collect();
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: false,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, r, _, _| {
                    covers.push(r);
                    true
                },
            )
        });

        let cover = covers.first().copied().expect("a cover was drawn");
        // Stated, not read back off the cover: deriving the middle from
        // whatever height was drawn holds for a two-row cover too, which is
        // the geometry this replaced.
        assert_eq!(cover.height, 3, "the cover is three rows tall");
        // The gutter used to be taken out of the artwork's own columns, so
        // the image was fitted to a narrower box and stopped short of
        // filling its rows.
        assert_eq!(cover.width, 5, "all the width that makes it square");

        let title = crate::shell::geometry::find(&buf, "Track 0").expect("its title");
        let past = cover.x + cover.width + THUMB_GAP;
        assert_eq!(title.start, past, "the title is past the gutter");
        let middle = cover.y + cover.height / 2;
        assert_eq!(
            title.row,
            middle,
            "the title sits on the cover's middle row ({}..{}), not at {}\n{}",
            cover.y,
            cover.y + cover.height,
            title.row,
            crate::shell::geometry::text(&buf)
        );
    }

    #[test]
    fn a_song_the_service_will_not_stream_draws_faded() {
        let mut all = tracks(2);
        all[1].unavailable = true;
        all[1].artist = "Someone Else".into();
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let buf = crate::shell::geometry::draw(80, 12, |f, area, palette| {
            let refs: Vec<&Track> = all.iter().collect();
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: false,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, _, _, _| true,
            )
        });
        let faded = |text: &str| {
            let found = crate::shell::geometry::find(&buf, text).expect(text);
            buf[(found.start, found.row)]
                .modifier
                .contains(ratatui::style::Modifier::DIM)
        };
        assert!(faded("Track 1"), "its title");
        let row = crate::shell::geometry::find(&buf, "Track 1")
            .expect("its row")
            .row;
        let number = (0..buf.area.width)
            .find(|&x| buf[(x, row)].symbol() == "2")
            .expect("its number");
        let dim = ratatui::style::Modifier::DIM;
        assert!(buf[(number, row)].modifier.contains(dim), "its number");
        assert!(faded("Someone Else"), "and its artist");
        assert!(!faded("Track 0"), "a song it streams is drawn as ever");
        assert!(!faded("An Artist"));
    }

    #[test]
    fn every_cell_of_a_row_shares_one_line() {
        // The number, title, artist and time all have to sit on the same row
        // as each other, or the row reads as several.
        let mut all = tracks(1);
        all[0].cover = Some("x".into());
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let buf = crate::shell::geometry::draw(80, 12, |f, area, palette| {
            let refs: Vec<&Track> = all.iter().collect();
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: false,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, _, _, _| true,
            )
        });

        let title = crate::shell::geometry::find(&buf, "Track 0").expect("the title");
        let artist = crate::shell::geometry::find(&buf, "An Artist").expect("the artist");
        let time = crate::shell::geometry::find(&buf, "3:20").expect("the time");
        assert_eq!(artist.row, title.row, "the artist shares the title's row");
        assert_eq!(time.row, title.row, "and so does the time");
    }

    #[test]
    fn the_selected_band_is_capped_at_both_ends() {
        // A background fills whole cells, so a band on its own is a
        // hard-edged rectangle. A half block is inked over half its cell,
        // which softens each end into something nearer a rounded edge.
        let all = tracks(3);
        let favourites = crate::shell::Kept::default();
        let state = TrackListState {
            selected: 1,
            ..Default::default()
        };
        let refs: Vec<&Track> = all.iter().collect();
        let buf = crate::shell::geometry::draw(56, 16, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, _, _, _| false,
            )
        });
        let text = crate::shell::geometry::text(&buf);

        assert!(text.contains('▐'), "a cap on the left:\n{text}");
        assert!(text.contains('▌'), "and one on the right:\n{text}");

        // The band between them is filled, not outlined.
        let row = crate::shell::geometry::find(&buf, "Track 1").expect("the row");
        assert_ne!(
            buf[(30, row.row)].bg,
            ratatui::style::Color::Reset,
            "the band is filled:\n{text}"
        );
    }

    #[test]
    fn a_row_is_exactly_its_own_content() {
        // It used to carry a blank line after it, which cost a quarter of
        // the pane for separation the rows do not need — and left the
        // selection band standing above the artwork it marks.
        assert_eq!(ROW_HEIGHT, THUMB_ROWS, "no spare row in a row's pitch");
    }

    #[test]
    fn the_selection_stops_at_the_row_and_not_the_gap_below_it() {
        // A row is four rows tall and the last is the blank line between one
        // row and the next; shading it made the highlight look like it had
        // spilled past the track it marks.
        let all = tracks(3);
        let favourites = crate::shell::Kept::default();
        let state = TrackListState {
            selected: 1,
            ..Default::default()
        };
        let refs: Vec<&Track> = all.iter().collect();
        let buf = crate::shell::geometry::draw(60, 20, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, _, _, _| false,
            )
        });

        // The shaded rows, read off a column past the thumbnail so a cover
        // placeholder is not mistaken for the highlight.
        let x = 30;
        let shaded: Vec<u16> = (0..20)
            .filter(|y| buf[(x, *y)].bg != ratatui::style::Color::Reset)
            .collect();
        assert_eq!(
            shaded.len(),
            THUMB_ROWS as usize,
            "the highlight covers the row's content and nothing else: {shaded:?}\n{}",
            crate::shell::geometry::text(&buf)
        );
        assert!(
            shaded.windows(2).all(|w| w[1] == w[0] + 1),
            "and they are the row's own, unbroken: {shaded:?}"
        );
    }

    #[test]
    fn the_scrollbar_spans_the_rows_and_nothing_else() {
        // It marks how far down the list you are, so it belongs beside the
        // rows: drawn against the whole pane it started at the heading and
        // measured something nobody scrolls.
        let all = tracks(30);
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let refs: Vec<&Track> = all.iter().collect();
        let buf = crate::shell::geometry::draw(70, 20, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Full,
                },
                |_, _, _, _| false,
            )
        });

        let x = 70 - crate::shell::scrollbar::WIDTH;
        let painted: Vec<u16> = (0..20).filter(|y| buf[(x, *y)].symbol() != " ").collect();
        assert!(!painted.is_empty(), "the bar is drawn");

        let first = *painted.first().unwrap();
        let last = *painted.last().unwrap();
        assert_eq!(
            first,
            HEADER_ROWS,
            "it starts at the first row, not at the heading\n{}",
            crate::shell::geometry::text(&buf)
        );
        assert_eq!(last, 19, "and runs to the bottom of the pane");
    }

    #[test]
    fn an_opened_album_shows_its_tracks_under_the_banner() {
        // The banner stands in for the heading rather than sitting above it,
        // so counting both put the body a row below where the columns were
        // drawn — an opened album showed its cover and not one track.
        let all = tracks(3);
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let refs: Vec<&Track> = all.iter().collect();
        // Tight: room for the banner, the filter box, the columns and one
        // row. A row of slack here and the off-by-one does not show.
        let buf = crate::shell::geometry::draw(90, 20, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: Some(Banner {
                        title: "An Album",
                        subtitle: "An Artist",
                        detail: "2026",
                        cover: None,
                        round: false,
                        liked: false,
                    }),
                    chrome: Chrome::Full,
                },
                |_, _, _, _| false,
            )
        });
        let text = crate::shell::geometry::text(&buf);

        assert!(text.contains("An Album"), "the banner is drawn:\n{text}");
        assert!(
            text.contains("Track 0"),
            "and the tracks under it, not just the cover:\n{text}"
        );
    }

    #[test]
    fn an_opened_row_shows_which_album_each_track_is_from() {
        // Straight from the report: opening "TIDAL's Top Hits" listed the
        // tracks with no album. A row opens with a banner, and the column
        // was dropped whenever there was one — but the whole point of that
        // row is that every track comes from somewhere different.
        let mut all = tracks(3);
        for (i, t) in all.iter_mut().enumerate() {
            t.album = format!("Record {i}");
        }
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let refs: Vec<&Track> = all.iter().collect();
        // Tall enough for all three rows: the column is drawn per row, so
        // a pane that fits one would pass on the first alone.
        let buf = crate::shell::geometry::draw(140, 32, move |f, area, palette| {
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: Some(Banner {
                        title: "TIDAL's Top Hits",
                        subtitle: "",
                        detail: "",
                        cover: None,
                        round: false,
                        liked: false,
                    }),
                    chrome: Chrome::Full,
                },
                |_, _, _, _| false,
            )
        });
        let text = crate::shell::geometry::text(&buf);

        for i in 0..3 {
            assert!(
                text.contains(&format!("Record {i}")),
                "every track says which record it is from:\n{text}"
            );
        }
    }

    #[test]
    fn the_filter_box_shows_a_caret_while_it_has_the_keyboard() {
        // Nothing said whether a keystroke went into the box or drove the
        // list; the search box has had a caret for exactly that reason.
        let all = tracks(2);
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let draw = |filtering: bool| {
            let refs: Vec<&Track> = all.iter().collect();
            let state = &state;
            let favourites = &favourites;
            crate::shell::geometry::draw(80, 20, move |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    TrackList {
                        labels: Labels::TRACKS,
                        filtering,
                        favourites,
                        tracks: &refs,
                        state,
                        focused: true,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        banner: None,
                        chrome: Chrome::Full,
                    },
                    |_, _, _, _| false,
                )
            })
        };

        // On the filter's own line, since a frame holds other marks too.
        let buf = draw(true);
        let caret = crate::shell::geometry::find(&buf, "█").expect("a caret while typing");
        // Inside the box, which starts two rows under the heading.
        assert_eq!(caret.row, 3, "on the filter box's own line");

        let idle = crate::shell::geometry::text(&draw(false));
        let idle_line = idle.lines().nth(3).unwrap_or_default();
        assert!(
            !idle_line.contains('█'),
            "and none when it does not: {idle_line:?}"
        );
        assert!(idle.contains("Filter tracks"), "the hint is back:\n{idle}");
    }

    #[test]
    fn the_list_reaches_the_bottom_of_the_pane_with_or_without_a_cover() {
        // Reported as a band of empty pane between the last track and the
        // player. How many rows fit was worked out from a header of an
        // assumed shape -- one with a cover -- while the body started higher
        // when there was none, so six rows of pane went unused.
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let all = tracks(40);

        let bottom_row = |banner: Banner<'_>| {
            let buf = crate::shell::geometry::draw(100, 40, |f, area, palette| {
                let refs: Vec<&Track> = all.iter().collect();
                render(
                    f,
                    area,
                    palette,
                    TrackList {
                        labels: Labels::TRACKS,
                        tracks: &refs,
                        state: &state,
                        focused: false,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        banner: Some(banner),
                        chrome: Chrome::Full,
                        filtering: false,
                        favourites: &favourites,
                    },
                    |_, _, _, _| false,
                )
            });
            crate::shell::geometry::text(&buf)
                .lines()
                .enumerate()
                .filter(|(_, l)| l.contains("Track "))
                .map(|(i, _)| i)
                .last()
                .expect("some tracks are drawn")
        };

        let without = bottom_row(Banner {
            title: "New Tracks",
            subtitle: "",
            detail: "150 tracks",
            cover: None,
            round: false,
            liked: false,
        });
        let with = bottom_row(Banner {
            title: "An Album",
            subtitle: "Someone",
            detail: "12 tracks",
            cover: Some("x"),
            round: false,
            liked: false,
        });

        // Both fill the pane: the last row a track can occupy is the same
        // whichever banner is above it, since the rows below the banner are
        // what is left of the pane either way.
        assert_eq!(
            without, with,
            "a list with no cover stops short of the one with"
        );
        assert!(
            without >= 36,
            "the list stops at row {without} of 40, leaving the pane empty \
             above the player"
        );
    }

    #[test]
    fn a_banner_with_no_cover_paints_no_placeholder() {
        // Reported as a big grey square at the top of "see all". A row is
        // not a record and has no artwork, so the placeholder stood in for
        // a picture that was never coming -- and the box reserved eight
        // rows of pane for it. The web heads these pages with their name
        // and nothing else.
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let all = tracks(3);
        let buf = crate::shell::geometry::draw(80, 20, |f, area, palette| {
            let refs: Vec<&Track> = all.iter().collect();
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    tracks: &refs,
                    state: &state,
                    focused: false,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: Some(Banner {
                        title: "New Tracks",
                        subtitle: "",
                        detail: "150 tracks",
                        cover: None,
                        round: false,
                        liked: false,
                    }),
                    chrome: Chrome::Full,
                    filtering: false,
                    favourites: &favourites,
                },
                |_, _, _, _| false,
            )
        });

        // The placeholder is a background, not a character, so this reads
        // the cells rather than the text.
        let placeholder = Palette::detect().placeholder;
        let painted = (0..8u16)
            .flat_map(|y| (0..16u16).map(move |x| (x, y)))
            .filter(|(x, y)| buf[(*x, *y)].bg == placeholder)
            .count();
        assert_eq!(
            painted,
            0,
            "a cover's worth of placeholder is painted for artwork that does \
             not exist:\n{}",
            crate::shell::geometry::text(&buf)
        );

        // And the heading is still drawn, at the top of the pane.
        let text = crate::shell::geometry::text(&buf);
        assert!(text.contains("New Tracks"), "headed by its name:\n{text}");
        assert_eq!(
            text.lines().position(|l| l.contains("New Tracks")),
            Some(0),
            "on the first row, not pushed down by a cover box:\n{text}"
        );
    }

    #[test]
    fn rows_that_know_when_they_were_added_get_a_column_for_it() {
        // Favourites and playlist items carry a date; an album's tracks do
        // not, and a column of blanks would cost the title its room.
        let mut all = tracks(3);
        all[0].added = Some("2020-04-04T15:12:17.000+0000".into());
        let state = TrackListState::default();
        let favourites = crate::shell::Kept::default();
        let buf = crate::shell::geometry::draw(100, 16, |f, area, palette| {
            let refs: Vec<&Track> = all.iter().collect();
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, _, _, _| false,
            )
        });
        let text = crate::shell::geometry::text(&buf);
        assert!(text.contains("ADDED"), "headed:\n{text}");
        assert!(text.contains("2020-04-04"), "the day it was added:\n{text}");
        assert!(!text.contains("15:12"), "the time of day is noise:\n{text}");
        let header = text.lines().find(|l| l.contains("ADDED")).unwrap();
        assert!(
            header.find("ADDED") < header.find("TIME"),
            "before the time, which stays at the edge:\n{header}"
        );
    }

    #[test]
    fn a_list_in_the_order_its_songs_were_added_sorts_by_that_order_and_shows_no_dates() {
        // A Navidrome playlist dates each song by when it reached the
        // library; when it reached the playlist is where it stands. The
        // first one here reached the library last, which a sort by its
        // date would put on top.
        let mut all = tracks(3);
        for (t, day) in all
            .iter_mut()
            .zip(["2024-01-01", "2020-01-01", "2021-01-01"])
        {
            t.added = Some(format!("{day}T00:00:00.000+0000"));
        }
        let favourites = crate::shell::Kept::default();
        let drawn = |state: &TrackListState| {
            let refs = visible(&all, state, &favourites);
            let buf = crate::shell::geometry::draw(100, 16, |f, area, palette| {
                render(
                    f,
                    area,
                    palette,
                    TrackList {
                        labels: Labels::TRACKS,
                        filtering: false,
                        favourites: &favourites,
                        tracks: &refs,
                        state,
                        focused: true,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        banner: None,
                        chrome: Chrome::Bare,
                    },
                    |_, _, _, _| false,
                )
            });
            let text = crate::shell::geometry::text(&buf);
            let order: Vec<usize> = ["Track 0", "Track 1", "Track 2"]
                .iter()
                .map(|t| text.find(t).expect(t))
                .collect();
            let mut ranked = [0, 1, 2];
            ranked.sort_by_key(|i| order[*i]);
            (text, ranked)
        };
        let mut state = TrackListState {
            arrival: Some(music::Arrival::OldestFirst),
            ..TrackListState::default()
        };
        let (text, _) = drawn(&state);
        assert!(!text.contains("ADDED"), "no dates column:\n{text}");
        assert!(!text.contains("2024"), "no dates:\n{text}");
        assert!(
            state.sortable().contains(&Column::Added),
            "O still offers it"
        );

        state.sort = Some(Column::Added);
        let (text, ranked) = drawn(&state);
        assert_eq!(ranked, [2, 1, 0], "the last added on top:\n{text}");
        assert!(text.contains("TITLE · ADDED ▼"), "the sort said:\n{text}");
        state.reversed = true;
        assert_eq!(drawn(&state).1, [0, 1, 2], "the first added on top");

        // A service that lists its newest first.
        state.arrival = Some(music::Arrival::NewestFirst);
        assert_eq!(drawn(&state).1, [2, 1, 0], "the first added is last");
        state.reversed = false;
        assert_eq!(drawn(&state).1, [0, 1, 2], "as it came");
    }

    #[test]
    fn a_filter_leaves_a_sort_by_arrival_in_the_order_the_songs_were_added() {
        // The filter puts "lve" in Valve above the letters spread through
        // the others; the sort goes by the list.
        let all: Vec<Track> = ["Love Song", "Valve", "Love"]
            .into_iter()
            .map(|t| Track::sample(t, "An Artist", Duration::from_secs(200)))
            .collect();
        let state = TrackListState {
            arrival: Some(music::Arrival::OldestFirst),
            sort: Some(Column::Added),
            filter: "lve".into(),
            ..TrackListState::default()
        };
        let favourites = crate::shell::Kept::default();
        let shown: Vec<&str> = visible(&all, &state, &favourites)
            .iter()
            .map(|t| t.title.as_str())
            .collect();
        assert_eq!(
            shown,
            ["Love", "Valve", "Love Song"],
            "the last added on top"
        );
    }

    #[test]
    fn a_list_in_the_order_its_songs_were_added_takes_up_its_kept_sort_once_it_has_rows() {
        let mut state = TrackListState {
            arrival: Some(music::Arrival::OldestFirst),
            ..TrackListState::default()
        };
        let kept = Sorting::new(Column::Title, false);
        state.recall(Some(&kept));
        assert!(
            !state.recalled,
            "nothing drawn yet: kept for the rows to come"
        );
        state.drawn.set(Column::ALL.map(|c| c != Column::Added));
        state.recall(Some(&kept));
        assert_eq!(state.sort, Some(Column::Title));
    }

    #[test]
    fn the_plays_header_stays_apart_from_a_sorted_time_and_keeps_its_own_arrow() {
        // TIME sorted fills its column to the edge, and PLAYS, flush right
        // over its counts, read as one word with it.
        let mut all = tracks(2);
        all[0].plays = Some(3);
        let refs: Vec<&Track> = all.iter().collect();
        let header = |sort: Column| {
            let state = TrackListState {
                sort: Some(sort),
                ..TrackListState::default()
            };
            let favourites = crate::shell::Kept::default();
            let buf = crate::shell::geometry::draw(100, 16, |f, area, palette| {
                let list = TrackList {
                    labels: Labels::TRACKS,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                    filtering: false,
                    favourites: &favourites,
                };
                render(f, area, palette, list, |_, _, _, _| false)
            });
            let text = crate::shell::geometry::text(&buf);
            text.lines()
                .find(|l| l.contains("TITLE"))
                .unwrap_or_default()
                .to_string()
        };
        let by_time = header(Column::Duration);
        assert!(by_time.contains("PLAYS TIME ▲"), "{by_time}");
        let by_plays = header(Column::Plays);
        assert!(by_plays.contains("PLAYS ▲ "), "{by_plays}");
    }

    #[test]
    fn rows_whose_plays_the_service_counts_get_a_column_for_them() {
        // Navidrome, Jellyfin and Plex count the user's own plays, Spotify
        // everyone's; TIDAL and the rest count none, and a column of
        // blanks would cost the title its room.
        let draw = |all: &[Track]| {
            let state = TrackListState::default();
            let favourites = crate::shell::Kept::default();
            let buf = crate::shell::geometry::draw(100, 16, |f, area, palette| {
                let refs: Vec<&Track> = all.iter().collect();
                render(
                    f,
                    area,
                    palette,
                    TrackList {
                        labels: Labels::TRACKS,
                        filtering: false,
                        favourites: &favourites,
                        tracks: &refs,
                        state: &state,
                        focused: true,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        banner: None,
                        chrome: Chrome::Bare,
                    },
                    |_, _, _, _| false,
                )
            });
            crate::shell::geometry::text(&buf)
        };
        let mut all = tracks(3);
        assert!(!draw(&all).contains("PLAYS"), "none counted");

        all[0].plays = Some(1_234_567);
        all[1].plays = Some(3);
        let text = draw(&all);
        let header = text.lines().find(|l| l.contains("PLAYS")).unwrap();
        assert!(
            header.find("PLAYS") < header.find("TIME"),
            "before the time, which stays at the edge:\n{header}"
        );
        let end = |line: &str, s: &str| line.find(s).map(|at| line[..at].chars().count() + s.len());
        let row = |title: &str| text.lines().find(|l| l.contains(title)).unwrap();
        let header_end = end(header, "PLAYS");
        assert_eq!(
            end(row("Track 0"), "1,234,567"),
            header_end,
            "grouped in threes, and flush with its header:\n{text}"
        );
        assert_eq!(end(row("Track 1"), " 3"), header_end, "{text}");
        assert!(
            !row("Track 2").contains(" 0 "),
            "an uncounted row is blank, not a zero:\n{text}"
        );
    }

    #[test]
    fn every_mark_is_followed_by_a_space_in_its_own_style() {
        // kitty draws a nerd-font glyph wider than its cell over the next
        // one only when that holds a space, and shrinks it into one cell
        // otherwise -- the heart came out a size apart. The part over the
        // second cell takes that cell's attributes: a space without the
        // mark's DIM drew the explicit box with a bright edge.
        let fixed = crate::shell::icons::Fixed::at(true);
        let mut all = tracks(3);
        for (i, t) in all.iter_mut().enumerate() {
            t.id = crate::domain::TrackId::from(i as u64);
        }
        // The first row is the selected one, explicit alone; the second
        // carries both marks, the third the heart alone.
        all[0].explicit = true;
        all[1].explicit = true;
        let favourites: crate::shell::Kept =
            [all[1].id.clone(), all[2].id.clone()].into_iter().collect();
        let state = TrackListState::default();
        let buf = crate::shell::geometry::draw(100, 16, |f, area, palette| {
            let refs: Vec<&Track> = all.iter().collect();
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, _, _, _| false,
            )
        });

        let mut seen = 0;
        for y in 0..buf.area.height {
            for x in 0..buf.area.width - 1 {
                let cell = &buf[(x, y)];
                if cell.symbol() != super::super::icons::explicit()
                    && cell.symbol() != super::super::icons::favourite()
                {
                    continue;
                }
                seen += 1;
                let next = &buf[(x + 1, y)];
                assert!(
                    next.symbol() == " " && next.style() == cell.style(),
                    "{:?} at ({x}, {y}) is followed by {next:?}, not a space like {cell:?}\n{}",
                    cell.symbol(),
                    crate::shell::geometry::text(&buf)
                );
            }
        }
        assert_eq!(seen, 4, "two explicit marks and two hearts are drawn");
        drop(fixed);
    }

    #[test]
    fn a_favourite_is_marked_beside_its_title() {
        // Beside the title rather than in a column of its own: a column
        // reserves two cells on every row to say "not a favourite", which is
        // most of them.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut all = tracks(3);
        for (i, t) in all.iter_mut().enumerate() {
            t.id = crate::domain::TrackId::from(i as u64);
        }
        all[2].explicit = true;
        all[1].explicit = true;
        let favourites: crate::shell::Kept = [all[1].id.clone()].into_iter().collect();
        let state = TrackListState::default();
        let buf = crate::shell::geometry::draw(100, 16, |f, area, palette| {
            let refs: Vec<&Track> = all.iter().collect();
            render(
                f,
                area,
                palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                },
                |_, _, _, _| false,
            )
        });
        let text = crate::shell::geometry::text(&buf);

        assert_eq!(
            text.matches('\u{2665}').count(),
            1,
            "only the favourite is marked:\n{text}"
        );
        assert!(!text.contains("ADDED"), "the added column is gone:\n{text}");

        // It follows the title it belongs to, well before the duration.
        let mark = crate::shell::geometry::find(&buf, "\u{2665}").expect("the mark");
        let title = crate::shell::geometry::find(&buf, "Track 1").expect("its title");
        let time = crate::shell::geometry::find(&buf, "3:20").expect("a time");
        assert_eq!(mark.row, title.row, "on the same row as its title");
        assert!(mark.start > title.start, "after the title");
        assert!(mark.start < time.start, "and before the duration:\n{text}");
    }

    #[test]
    fn the_marks_follow_a_title_in_a_fixed_order() {
        // Explicit then favourite, so a track carrying both does not shuffle
        // its marks between rows.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut t = Track::sample("A Title", "An Artist", Duration::from_secs(200));
        assert_eq!(marks(&t, false), "", "an ordinary track carries none");
        assert_eq!(marks(&t, true), " \u{2665}");

        t.explicit = true;
        assert_eq!(marks(&t, false), " E");
        assert_eq!(
            marks(&t, true),
            " E \u{2665}",
            "explicit first, then favourite"
        );
    }

    #[test]
    fn narrow_panes_drop_columns_rather_than_squeezing_them_all() {
        // Three text columns in 40 cells would leave each unreadable.
        let wide = columns(140, filled(false, false, 0));
        assert!(wide.album > 0, "a wide pane shows everything");

        let medium = columns(80, filled(false, false, 0));
        assert!(medium.artist > 0);

        let narrow = columns(50, filled(false, false, 0));
        assert_eq!(narrow.album, 0, "then the album");

        let tiny = columns(40, filled(false, false, 0));
        assert_eq!(tiny.artist, 0, "then the artist, leaving the title");
        assert!(tiny.title > 0, "the title always survives");
    }

    #[test]
    fn a_row_of_different_albums_keeps_the_album_column() {
        // Opening "TIDAL's Top Hits" showed no album, because the column
        // was dropped whenever the view had a banner — and a row opens with
        // one. Every track there is from a different record, which is
        // exactly when the column earns its width.
        let mut mixed = tracks(3);
        for (i, t) in mixed.iter_mut().enumerate() {
            t.album = format!("Album {i}");
        }
        let refs: Vec<&Track> = mixed.iter().collect();
        assert!(!one_album(&refs), "three records are not one album");

        // And the opposite: an opened album repeats one name down the list.
        let mut same = tracks(3);
        for t in same.iter_mut() {
            t.album = "One Record".into();
        }
        let refs: Vec<&Track> = same.iter().collect();
        assert!(one_album(&refs), "one record on every row");
    }

    #[test]
    fn a_missing_album_does_not_cost_the_column() {
        // The API leaves the field empty on some rows. One blank among
        // several records must not read as "they are all the same".
        let mut mixed = tracks(3);
        mixed[0].album = String::new();
        mixed[1].album = "Album A".into();
        mixed[2].album = "Album B".into();
        let refs: Vec<&Track> = mixed.iter().collect();
        assert!(!one_album(&refs), "two records are still two records");

        // Nothing named at all: there is no column to justify.
        let mut blank = tracks(2);
        for t in blank.iter_mut() {
            t.album = String::new();
        }
        let refs: Vec<&Track> = blank.iter().collect();
        assert!(one_album(&refs), "no album is named anywhere");
    }

    #[test]
    fn an_album_drops_the_columns_that_repeat_on_every_row() {
        // Inside an album every row carries the same album name and no added
        // date. Two columns of identical text push the title into an
        // ellipsis for nothing.
        let inside = columns(140, filled(true, false, 0));
        assert_eq!(inside.album, 0, "the album column repeats itself");
        assert!(
            inside.artist > 0,
            "the artist still varies, on compilations"
        );

        let outside = columns(140, filled(false, false, 0));
        assert!(
            inside.title > outside.title,
            "the reclaimed space goes to the title: {} vs {}",
            inside.title,
            outside.title
        );
    }

    #[test]
    fn each_column_comes_and_goes_at_its_own_width() {
        // Past the ring on each side, the number, the thumbnail and the
        // time are fixed; what is left is shared by the text columns.
        let edge = |flexible: u16| RING_WIDTH * 2 + 4 + thumb_width() + 6 + flexible;
        let text = |c: Columns| (c.title, c.artist, c.album);
        assert_eq!(text(columns(edge(29), filled(false, false, 0))), (29, 0, 0));
        assert_eq!(
            text(columns(edge(30), filled(false, false, 0))),
            (15, 15, 0)
        );
        assert_eq!(
            text(columns(edge(49), filled(false, false, 0))),
            (24, 25, 0)
        );
        assert_eq!(
            text(columns(edge(50), filled(false, false, 0))),
            (20, 15, 15)
        );
        // A list of nothing timed gives TIME no room at all.
        let untimed = Filled {
            timed: false,
            ..filled(false, false, 0)
        };
        assert_eq!(columns(200, untimed).duration, 0);
        // Nor one for the artist where no row names one: the title has
        // its room.
        let uncredited = Filled {
            credited: false,
            ..filled(false, false, 0)
        };
        assert_eq!(text(columns(edge(50), uncredited)), (35, 0, 15));
        assert_eq!(columns(200, filled(false, false, 0)).duration, 6);
        // ADDED and PLAYS go together below seventy columns.
        let wide = RING_WIDTH * 2 + 70;
        let at = |w| {
            let c = columns(w, filled(false, true, 9));
            (c.added, c.plays)
        };
        assert_eq!(at(wide), (12, 9));
        assert_eq!(at(wide - 1), (0, 0));
    }

    #[test]
    fn tracks_are_ordered_by_the_day_they_came_out_and_show_its_year() {
        let mut all = tracks(5);
        let days = ["2020-12-01", "2020-01-20", "2020", "2020-01-02", ""];
        for (i, (track, day)) in all.iter_mut().zip(days).enumerate() {
            track.id = crate::domain::TrackId::from(i as u64);
            track.released = music::ReleaseDate::parse(day);
        }
        let mut state = TrackListState {
            sort: Some(Column::Year),
            ..TrackListState::default()
        };
        let favourites = crate::shell::Kept::default();
        let order = |state: &TrackListState| -> Vec<&str> {
            let rows = visible(&all, state, &favourites).into_iter();
            rows.map(|t| days[all.iter().position(|a| a.id == t.id).unwrap()])
                .collect()
        };
        let oldest = ["", "2020", "2020-01-02", "2020-01-20", "2020-12-01"];
        assert_eq!(order(&state), oldest);
        state.reversed = true;
        assert!(order(&state).iter().eq(oldest.iter().rev()));

        let shown = |width: u16, all: &[Track]| {
            let refs: Vec<&Track> = all.iter().collect();
            let buf = crate::shell::geometry::draw(width, 30, |f, area, palette| {
                let list = TrackList {
                    labels: Labels::TRACKS,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Max,
                    banner: None,
                    chrome: Chrome::Bare,
                    filtering: false,
                    favourites: &favourites,
                };
                render(f, area, palette, list, |_, _, _, _| false)
            });
            crate::shell::geometry::text(&buf)
        };
        let text = shown(140, &all);
        assert!(text.contains("YEAR ▼"), "{text}");
        assert!(!text.contains("TITLE ·"), "{text}");
        assert_eq!(text.matches(" 2020 ").count(), 4, "{text}");
        // An album's all came out the same day: its page says it once.
        let text = shown(140, &[all[0].clone(), all[0].clone()]);
        assert!(!text.contains("2020"), "{text}");
        // Drawn too narrow for the column since, the sort is still said.
        let text = shown(50, &all);
        assert!(text.contains("TITLE · YEAR ▼"), "{text}");
        assert!(!text.contains("2020"), "{text}");
        // One year told to the day on a row and not on the next is one year.
        let mut again = all[0].clone();
        again.released = Some(music::ReleaseDate::Year(2020));
        let mut whole = all[0].clone();
        whole.released = music::ReleaseDate::parse("2020-01-02");
        let text = shown(140, &[again, whole]);
        assert!(!text.contains("2020"), "{text}");
    }

    #[test]
    fn a_count_is_grouped_in_threes_from_its_last_digit() {
        let counts = [0, 7, 250, 1_000, 123_456, 1_234_567];
        assert_eq!(
            counts.map(grouped),
            ["0", "7", "250", "1,000", "123,456", "1,234,567"]
        );
    }

    #[test]
    fn column_widths_never_exceed_the_pane() {
        for w in [20u16, 40, 60, 80, 100, 140, 200] {
            for (in_collection, dated, plays) in [
                (false, false, 0),
                (true, false, 0),
                (false, true, 15),
                (true, true, 15),
            ] {
                let filled = Filled {
                    released: true,
                    named: true,
                    ..filled(in_collection, dated, plays)
                };
                let c = columns(w, filled);
                let total = c.number
                    + c.thumb
                    + c.title
                    + c.artist
                    + c.album
                    + c.year
                    + c.added
                    + c.added_by
                    + c.plays
                    + c.duration;
                assert!(
                    total <= w,
                    "columns for {w} (collection {in_collection}, dated {dated}, plays {plays}) sum to {total}"
                );
            }
        }
    }

    #[test]
    fn who_added_a_song_is_not_named_under_the_list_where_the_fold_cuts_its_row() {
        let mut all = tracks(9);
        for track in &mut all {
            track.added = Some("2021-03-20".into());
            track.added_by = Some("Sam".into());
        }
        let refs: Vec<&Track> = all.iter().collect();
        let state = TrackListState::default();
        let favourites = crate::shell::Kept::default();
        let named = (4..16).map(|height| {
            let buf = crate::shell::geometry::draw(140, height + 1, |f, area, palette| {
                let list = TrackList {
                    labels: Labels::TRACKS,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Low,
                    banner: None,
                    chrome: Chrome::Bare,
                    filtering: false,
                    favourites: &favourites,
                };
                render(f, Rect { height, ..area }, palette, list, |_, _, _, _| {
                    false
                })
            });
            let under = crate::shell::geometry::row(&buf, height);
            assert_eq!(under.trim(), "", "a list {height} rows high");
            crate::shell::geometry::text(&buf).matches("Sam").count()
        });
        assert!(named.max() > Some(2), "one on each whole row");
    }

    #[test]
    fn rendering_does_not_panic_at_any_size() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let palette = Palette::detect();
        let favourites = crate::shell::Kept::default();
        let all = tracks(30);
        let refs: Vec<&Track> = all.iter().collect();
        let state = TrackListState::default();

        for (w, h) in [(1, 1), (20, 5), (80, 24), (200, 60), (40, 9)] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| {
                render(
                    f,
                    f.area(),
                    &palette,
                    TrackList {
                        labels: Labels::TRACKS,
                        filtering: false,
                        favourites: &favourites,
                        chrome: Chrome::Full,
                        tracks: &refs,
                        state: &state,
                        focused: true,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Max,
                        banner: None,
                    },
                    |_, _, _, _| false,
                )
            })
            .unwrap();
        }
    }

    #[test]
    fn the_playing_track_is_marked_in_place_of_its_number() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let palette = Palette::detect();
        let favourites = crate::shell::Kept::default();
        // Told apart by id: `tracks` gives every sample the same one, and
        // with that every row was the playing row.
        let mut all = tracks(3);
        for (i, t) in all.iter_mut().enumerate() {
            t.id = crate::domain::TrackId::from(i as u64);
        }
        let refs: Vec<&Track> = all.iter().collect();
        let state = TrackListState::default();

        let mut term = Terminal::new(TestBackend::new(100, 20)).unwrap();
        term.draw(|f| {
            render(
                f,
                f.area(),
                &palette,
                TrackList {
                    labels: Labels::TRACKS,
                    filtering: false,
                    favourites: &favourites,
                    chrome: Chrome::Full,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: Some(all[1].id.clone()),
                    tier: super::super::nowplaying::Tier::Max,
                    banner: None,
                },
                |_, _, _, _| false,
            )
        })
        .unwrap();

        let buf = term.backend().buffer();
        let text: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        // The row's own mark, not the Play pill that used to sit in the
        // header: this passed on that instead for as long as it was there.
        assert!(
            text.contains(crate::shell::icons::playing()),
            "the playing row must be marked"
        );
        assert!(text.contains("Track 0"));

        // And lit end to end: at the plain tier the title is white and
        // bold like every other, so the artist cell and the underline are
        // what tell the row apart.
        // Cells, not bytes: the thumbnail placeholder and the icons are
        // multi-byte, so a byte offset into the line lands a column off.
        let column_of = |y: u16, needle: &str| -> u16 {
            let cells: Vec<&str> = (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect();
            let n = needle.chars().count();
            (0..cells.len().saturating_sub(n))
                .find(|x| cells[*x..*x + n].concat() == needle)
                .unwrap_or_else(|| panic!("{needle} on line {y}")) as u16
        };
        let cell_at = |needle: &str| {
            let y = (0..buf.area.height)
                .find(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, *y)].symbol())
                        .collect::<String>()
                        .contains(needle)
                })
                .expect(needle);
            (
                buf[(column_of(y, "An Artist"), y)].clone(),
                buf[(column_of(y, needle), y)].clone(),
            )
        };
        let (artist_playing, title_playing) = cell_at("Track 1");
        let (artist_other, _) = cell_at("Track 2");
        assert_eq!(
            artist_playing.fg, palette.text,
            "the playing row's artist is lit"
        );
        assert_eq!(artist_other.fg, palette.dim, "the others are dimmed");
        assert!(
            title_playing
                .modifier
                .contains(ratatui::style::Modifier::UNDERLINED),
            "and its title is underlined"
        );
    }

    #[test]
    fn a_cover_is_never_handed_a_box_that_runs_past_the_pane() {
        // The artwork is drawn by the caller, straight to the terminal, so
        // it is the one thing here that ratatui's clipping does not catch:
        // handed a box wider than the pane it paints over whatever is
        // beside it, and on the protocols that refuse to scale it paints
        // nothing at all. A narrow pane has to drop the column instead.
        let favourites = crate::shell::Kept::default();
        for (width, height) in (1..46u16).flat_map(|w| (4..14u16).map(move |h| (w, h))) {
            let mut all = tracks(4);
            for t in all.iter_mut() {
                t.cover = Some("x".into());
            }
            let state = TrackListState::default();
            let mut covers: Vec<Rect> = Vec::new();
            crate::shell::geometry::draw(width, height, |f, area, palette| {
                let refs: Vec<&Track> = all.iter().collect();
                render(
                    f,
                    area,
                    palette,
                    TrackList {
                        labels: Labels::TRACKS,
                        filtering: false,
                        favourites: &favourites,
                        tracks: &refs,
                        state: &state,
                        focused: false,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        banner: None,
                        chrome: Chrome::Bare,
                    },
                    |_, r, _, _| {
                        covers.push(r);
                        true
                    },
                )
            });
            // And one that just fits is drawn, up to the scrollbar's column.
            let fits = RING_WIDTH + 4 + thumb_width() < width;
            assert_eq!(!covers.is_empty(), fits, "at {width}x{height}: {covers:?}");
            for c in &covers {
                assert!(
                    c.x + c.width <= width,
                    "at {width}x{height} a cover was given {c:?}, which ends past the pane"
                );
                assert!(
                    c.y + c.height <= height,
                    "at {width}x{height} a cover was given {c:?}, which ends below the pane"
                );
                assert!(
                    c.width > 0 && c.height > 0,
                    "at {width}x{height} an empty cover box"
                );
            }
        }
    }

    /// The list drawn in the top left `w` by `h` of a terminal larger on
    /// both sides, so what it draws past its own edges shows there, with
    /// `banner` over it when given.
    fn drawn_in(
        w: u16,
        h: u16,
        chrome: Chrome,
        banner: Option<Banner<'_>>,
    ) -> ratatui::buffer::Buffer {
        let favourites = crate::shell::Kept::default();
        let state = TrackListState::default();
        let mut all = tracks(30);
        all[1].title = "A title long enough to be cut at any width here".into();
        let refs: Vec<&Track> = all.iter().collect();
        crate::shell::geometry::draw(w + 8, h + 4, |f, _, palette| {
            let list = TrackList {
                labels: Labels::TRACKS,
                tracks: &refs,
                state: &state,
                focused: true,
                playing: None,
                tier: super::super::nowplaying::Tier::Max,
                banner,
                chrome,
                filtering: false,
                favourites: &favourites,
            };
            let area = Rect::new(0, 0, w, h);
            render(f, area, palette, list, |_, _, _, _| false)
        })
    }

    fn page(cover: bool, round: bool, liked: bool) -> Banner<'static> {
        Banner {
            title: "A Long Album Title",
            subtitle: "Someone",
            detail: "2020 · 30 tracks",
            cover: cover.then_some("c"),
            round,
            liked,
        }
    }

    #[test]
    fn an_opened_page_stacks_banner_filter_headers_and_rows_where_the_layout_says() {
        use crate::shell::geometry::find;
        // A cover, an artist's round photo before it arrives, and neither.
        for (cover, round) in [(true, false), (false, true), (false, false)] {
            let has = cover || round;
            let buf = drawn_in(100, 40, Chrome::Full, Some(page(cover, round, false)));
            let at = |text: &str| find(&buf, text).map(|s| (s.start, s.row));
            // Beside the cover, its last line on the cover's last row; or
            // at the top left, where a heading belongs.
            let title = if has { (18, 5) } else { (0, 0) };
            assert_eq!(at("A Long Album Title"), Some(title), "{cover} {round}");
            let filter = banner_rows(has) + 2 + 1;
            assert_eq!(at("Filter this list").map(|a| a.1), Some(filter));
            let columns = banner_rows(has) + 2 + super::super::inputbox::HEIGHT + 1;
            assert_eq!(at("TITLE").map(|a| a.1), Some(columns));
            // Where the keys and the mouse take the rows to be.
            let first = header_rows_of(Some(has), Chrome::Full) + THUMB_ROWS / 2;
            assert_eq!(at("Track 0").map(|a| a.1), Some(first), "{cover} {round}");
        }
    }

    #[test]
    fn nothing_is_drawn_past_the_lists_own_edges() {
        // The pane is one of several on screen: past its bottom is the
        // player, past its right the edge or another pane.
        let shapes = [
            (Chrome::Bare, None),
            (Chrome::Full, None),
            (Chrome::Full, Some(true)),
            (Chrome::Full, Some(false)),
        ];
        for (chrome, banner) in shapes {
            for (w, h) in [8u16, 13, 20, 30, 70, 100]
                .into_iter()
                .flat_map(|w| (1..32u16).map(move |h| (w, h)))
            {
                let banner_of = |cover| page(cover, false, true);
                let buf = drawn_in(w, h, chrome, banner.map(banner_of));
                let painted = |x: u16, y: u16| {
                    let cell = &buf[(x, y)];
                    cell.symbol() != " " || cell.bg != ratatui::style::Color::Reset
                };
                let area = buf.area;
                let outside = (0..area.height)
                    .flat_map(|y| (0..area.width).map(move |x| (x, y)))
                    .filter(|&(x, y)| x >= w || y >= h)
                    .find(|&(x, y)| painted(x, y));
                assert_eq!(
                    outside,
                    None,
                    "{chrome:?} {:?} at {w}x{h}:\n{}",
                    banner,
                    crate::shell::geometry::text(&buf)
                );
            }
        }
    }

    #[test]
    fn the_heart_follows_a_liked_pages_title_and_nothing_else() {
        let heart = super::super::icons::favourite();
        for liked in [true, false] {
            let buf = drawn_in(100, 40, Chrome::Full, Some(page(true, false, liked)));
            let rows: Vec<String> = (0..9)
                .map(|y| crate::shell::geometry::row(&buf, y))
                .collect();
            let hearts: Vec<usize> = (0..9).filter(|&y| rows[y].contains(heart)).collect();
            let title = rows.iter().position(|r| r.contains("A Long Album Title"));
            let want = if liked {
                title.into_iter().collect()
            } else {
                vec![]
            };
            assert_eq!(hearts, want, "liked: {liked}");
        }
    }

    #[test]
    fn a_list_one_row_high_still_shows_the_top_of_its_heading() {
        use crate::shell::geometry::find;
        let full = drawn_in(60, 1, Chrome::Full, None);
        assert_eq!(find(&full, "Tracks").map(|s| s.row), Some(0));
        let bare = drawn_in(60, 1, Chrome::Bare, None);
        assert_eq!(find(&bare, "TITLE").map(|s| s.row), Some(0));
    }

    #[test]
    fn a_plain_rows_title_is_in_the_title_colour_and_the_rest_dimmed() {
        use crate::shell::geometry::find;
        let palette = Palette::detect();
        assert_ne!(
            palette.title().fg,
            palette.subtitle().fg,
            "two colours to tell apart"
        );
        let buf = drawn_in(100, 20, Chrome::Bare, None);
        let title = find(&buf, "Track 2").expect("a row");
        let artist = find(&buf, "An Artist").expect("its artist");
        assert_eq!(
            buf[(title.start, title.row)].fg,
            palette.title().fg.unwrap()
        );
        assert_eq!(
            buf[(artist.start, artist.row)].fg,
            palette.subtitle().fg.unwrap()
        );
    }

    #[test]
    fn a_title_as_wide_as_its_column_stops_a_column_short_of_the_artist() {
        use crate::shell::geometry::find;
        // The sample tracks share one album, so the title has its column.
        let cols = columns(80 - 1, filled(true, false, 0));
        let buf = drawn_in(80, 20, Chrome::Bare, None);
        let cut = find(&buf, "A title long").expect("the long title");
        assert!(cols.title < 48, "a title longer than its column");
        let last = cut.start + cols.title - 1;
        assert_eq!(
            buf[(last, cut.row)].symbol(),
            " ",
            "{:?}",
            crate::shell::geometry::row(&buf, cut.row)
        );
        assert_ne!(buf[(last - 1, cut.row)].symbol(), " ");
    }

    fn titles<'a>(v: &[&'a Track]) -> Vec<&'a str> {
        v.iter().map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn sorting_orders_the_filtered_tracks_by_the_chosen_column() {
        let all = vec![
            Track::sample("Beta", "Zed", Duration::from_secs(1)),
            Track::sample("Alpha", "Yan", Duration::from_secs(2)),
            Track::sample("Gamma", "Xu", Duration::from_secs(3)),
            Track::sample("Other", "Wu", Duration::from_secs(4)),
        ];
        let mut s = TrackListState::default();
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Beta", "Alpha", "Gamma", "Other"],
            "until a sort is asked for, the list keeps its own order"
        );
        s.next_sort(&Column::ALL);
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Alpha", "Beta", "Gamma", "Other"]
        );
        s.reverse_sort();
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Other", "Gamma", "Beta", "Alpha"]
        );
        // The filter narrows, then the sort orders what is left.
        s.filter = "a".into();
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Gamma", "Beta", "Alpha"]
        );
        // Duration, descending: the longest first.
        s.sort = Some(Column::Duration);
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Gamma", "Alpha", "Beta"]
        );

        // Plays, descending: the most played first, the uncounted last.
        let mut counted = all.clone();
        counted[0].plays = Some(9);
        counted[1].plays = Some(250);
        counted[3].plays = Some(40);
        s.filter.clear();
        s.sort = Some(Column::Plays);
        assert_eq!(
            titles(&visible(&counted, &s, &Default::default())),
            ["Alpha", "Other", "Beta", "Gamma"]
        );
    }

    #[test]
    fn a_sort_by_name_folds_each_row_once() {
        // Folded in every comparison, a list of ten thousand tracks kept a
        // core busy, sorted anew as it is on every frame.
        let mut named: Vec<String> = (0..1000).map(|n| format!("Track {n:03}")).collect();
        let shuffled = (0..1000).map(|i| &named[i * 919 % 1000]);
        let all: Vec<Track> = shuffled
            .map(|name| Track {
                album: name.clone(),
                ..Track::sample(name, name, Duration::from_secs(1))
            })
            .collect();
        let folded = |sort, reversed| {
            let state = TrackListState {
                sort,
                reversed,
                ..Default::default()
            };
            crate::shell::fuzzy::FOLDED.set(0);
            let shown = titles(&visible(&all, &state, &Default::default()));
            (crate::shell::fuzzy::FOLDED.get(), shown)
        };
        let (unsorted, _) = folded(None, false);
        for reversed in [false, true] {
            for column in [Column::Title, Column::Artist, Column::Album] {
                let (sorted, shown) = folded(Some(column), reversed);
                assert!(shown == named, "{column:?}, reversed: {reversed}");
                assert_eq!(sorted - unsorted, all.len(), "{column:?}");
            }
            named.reverse();
        }
    }

    #[test]
    fn rows_of_the_same_name_keep_the_order_of_the_list_both_ways() {
        let row = |title, artist| Track::sample(title, artist, Duration::from_secs(1));
        let all = [
            row("Same", "A"),
            row("Zed", "Z"),
            row("same", "B"),
            row("Sâme", "C"),
        ];
        let artists = |reversed| {
            let state = TrackListState {
                sort: Some(Column::Title),
                reversed,
                ..Default::default()
            };
            let shown = visible(&all, &state, &Default::default());
            shown
                .iter()
                .map(|t| t.artist.as_str())
                .collect::<Vec<&str>>()
        };
        assert_eq!(artists(false), ["A", "B", "C", "Z"]);
        assert_eq!(artists(true), ["Z", "A", "B", "C"]);
    }

    #[test]
    fn the_sort_key_walks_the_columns_from_title_and_back_to_none() {
        let mut s = TrackListState::default();
        assert_eq!(s.sort, None);
        let walk = [
            Some(Column::Title),
            Some(Column::Artist),
            Some(Column::Album),
            Some(Column::Genre),
            Some(Column::Year),
            Some(Column::Added),
            Some(Column::AddedBy),
            Some(Column::Liked),
            Some(Column::Plays),
            Some(Column::Duration),
            Some(Column::Random),
            None,
        ];
        for want in walk {
            s.next_sort(&Column::ALL);
            assert_eq!(s.sort, want);
            assert!(!s.reversed, "nothing has reversed it yet");
        }
        s.reverse_sort();
        assert_eq!(
            s.sort,
            Some(Column::Title),
            "reversing nothing sorts by title"
        );
        assert!(s.reversed);
        s.reverse_sort();
        assert!(!s.reversed);
        s.next_sort(&Column::ALL);
        s.reverse_sort();
        assert!(s.reversed);
        s.next_sort(&Column::ALL);
        assert!(s.reversed, "moving on keeps the direction");
    }

    #[test]
    fn i_on_the_list_own_order_sorts_by_title_z_to_a_even_after_an_earlier_i() {
        let all = vec![
            Track::sample("Beta", "x", Duration::from_secs(1)),
            Track::sample("Alpha", "x", Duration::from_secs(1)),
            Track::sample("Gamma", "x", Duration::from_secs(1)),
        ];
        let mut s = TrackListState::default();
        s.reverse_sort();
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Gamma", "Beta", "Alpha"]
        );
        // Walked back to the list's own order, still reversed.
        while s.sort.is_some() {
            s.next_sort(&Column::ALL);
        }
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Beta", "Alpha", "Gamma"]
        );
        s.reverse_sort();
        assert_eq!(
            titles(&visible(&all, &s, &Default::default())),
            ["Gamma", "Beta", "Alpha"]
        );
    }

    #[test]
    fn a_kept_sort_is_taken_up_once_the_list_is_drawn_and_left_be_after() {
        let newest = Sorting::new(Column::Added, false);
        let mut s = TrackListState::default();
        // Not drawn yet: every column counts, and it is not settled.
        s.recall(Some(&newest));
        assert_eq!(s.sort, Some(Column::Added));
        // Drawn without ADDED: its own order, settled.
        s.drawn.set(Column::ALL.map(|c| c != Column::Added));
        s.recall(Some(&newest));
        assert_eq!(s.sort, None);
        // From then on it is O and I's: a wider pane, a way back.
        s.drawn.set([true; Column::ALL.len()]);
        s.recall(Some(&newest));
        assert_eq!(s.sort, None);
    }

    #[test]
    fn a_kept_sort_comes_back_as_it_was_left() {
        for column in Column::ALL {
            for reversed in [false, true] {
                let left = TrackListState {
                    sort: Some(column),
                    reversed,
                    ..Default::default()
                };
                let mut back = TrackListState::default();
                back.recall(left.sorting().as_ref());
                assert_eq!((back.sort, back.reversed), (Some(column), reversed));
            }
        }
        // Its own order keeps nothing, and taking it up leaves I's
        // direction be, as O walking back to it does.
        assert_eq!(TrackListState::default().sorting(), None);
        let mut s = TrackListState {
            sort: Some(Column::Title),
            reversed: true,
            ..Default::default()
        };
        s.recall(None);
        assert_eq!((s.sort, s.reversed), (None, true));
    }

    #[test]
    fn the_header_marks_the_sorted_column_and_its_direction() {
        let all = tracks(2);
        let favourites = crate::shell::Kept::default();
        let draw = |state: &TrackListState| {
            crate::shell::geometry::draw(80, 10, |f, area, palette| {
                let refs: Vec<&Track> = all.iter().collect();
                render(
                    f,
                    area,
                    palette,
                    TrackList {
                        labels: Labels::TRACKS,
                        filtering: false,
                        favourites: &favourites,
                        tracks: &refs,
                        state,
                        focused: false,
                        playing: None,
                        tier: super::super::nowplaying::Tier::Low,
                        banner: None,
                        chrome: Chrome::Bare,
                    },
                    |_, _, _, _| true,
                )
            })
        };
        let mut state = TrackListState::default();
        let text = crate::shell::geometry::text(&draw(&state));
        assert!(!text.contains('▲') && !text.contains('▼'), "{text}");

        state.sort = Some(Column::Title);
        let text = crate::shell::geometry::text(&draw(&state));
        assert!(text.contains("TITLE ▲"), "{text}");

        state.reversed = true;
        let text = crate::shell::geometry::text(&draw(&state));
        assert!(text.contains("TITLE ▼"), "{text}");

        state.sort = Some(Column::Duration);
        let text = crate::shell::geometry::text(&draw(&state));
        assert!(text.contains("TIME ▼"), "{text}");
    }

    #[test]
    fn the_sort_walks_only_the_columns_the_list_draws() {
        // An album's tracks share one album and carry no date, so the list
        // draws neither column -- and O must not stop on a column that is
        // not there. Nor on one a narrow pane drops for room.
        let one_album = vec![
            Track::sample("B", "y", Duration::from_secs(1)),
            Track::sample("A", "x", Duration::from_secs(2)),
        ];
        let sortable = |tracks: &[Track], width: u16| {
            let refs: Vec<&Track> = tracks.iter().collect();
            let (state, favourites) = (TrackListState::default(), Default::default());
            crate::shell::geometry::draw(width, 30, |f, area, palette| {
                let list = TrackList {
                    labels: Labels::TRACKS,
                    tracks: &refs,
                    state: &state,
                    focused: true,
                    playing: None,
                    tier: super::super::nowplaying::Tier::Max,
                    banner: None,
                    chrome: Chrome::Bare,
                    filtering: false,
                    favourites: &favourites,
                };
                render(f, area, palette, list, |_, _, _, _| false)
            });
            state.sortable()
        };
        assert_eq!(
            sortable(&one_album, 200),
            [Column::Title, Column::Artist, Column::Duration]
        );
        let mut mixed = one_album.clone();
        mixed[0].album = "X".into();
        mixed[1].album = "Y".into();
        mixed[0].added = Some("2020-01-01T00:00:00".into());
        mixed[1].plays = Some(0);
        mixed[1].released = Some(music::ReleaseDate::Year(1999));
        mixed[0].genres = vec!["Jazz".into()];
        // None of those no column stands for: the list has to offer them,
        // or several people to have added to it.
        let hidden = [
            Column::Genre,
            Column::AddedBy,
            Column::Liked,
            Column::Random,
        ];
        let every = Column::ALL.into_iter().filter(|c| !hidden.contains(c));
        let every: Vec<Column> = every.collect();
        assert_eq!(sortable(&mixed, 200), every);
        // Seventy columns inside the ring, past the scrollbar's: room for
        // a date and a count, which take the album's. One fewer is not.
        let roomy = 1 + RING_WIDTH * 2 + 70;
        let (title, artist, time) = (Column::Title, Column::Artist, Column::Duration);
        let narrow = [title, artist, Column::Album, time];
        assert_eq!(sortable(&mixed, roomy - 1), narrow);
        let roomy_walk = [title, artist, Column::Added, Column::Plays, time];
        assert_eq!(sortable(&mixed, roomy), roomy_walk);

        // The year takes no room from the three names: it is there from
        // eight columns past what they and the others need.
        let has_year = |width: &u16| sortable(&mixed, *width).contains(&Column::Year);
        let from = (roomy..200).find(has_year).expect("a width with a year");
        let without = sortable(&mixed, from - 1);
        assert!(without.contains(&Column::Album), "{without:?}");
        assert_eq!(sortable(&mixed, from), every);

        let cols = sortable(&one_album, 200);
        let mut s = TrackListState::default();
        s.next_sort(&cols);
        assert_eq!(s.sort, Some(Column::Title));
        s.next_sort(&cols);
        assert_eq!(s.sort, Some(Column::Artist));
        s.next_sort(&cols);
        assert_eq!(
            s.sort,
            Some(Column::Duration),
            "album, year, added and plays are skipped"
        );
        s.next_sort(&cols);
        assert_eq!(s.sort, None);
        // A column chosen on a wider list, then the list changed under it:
        // the walk goes on from the first column it does have.
        s.sort = Some(Column::Album);
        s.next_sort(&cols);
        assert_eq!(s.sort, Some(Column::Title));
    }
}
