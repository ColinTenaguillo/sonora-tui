# worth

Yes, it makes sense in a terminal. People search mostly for songs, and the page shows them last today.

What is wrong now:
- At 80x24 the pane has 10 rows under the tabs (24, less 6 for the player bar, less `HEADER_ROWS` 8). The best match takes 6 and nothing at all is drawn in the other 4.
- On a tall window the songs come after two rows of covers.
- Playlists found never show on Top results: a search that found only playlists says "Nothing found" there.
- A server's own radio stations can't be found by search at all.

What the listener gets:
- Order on Top results: best match, five tracks, stations, artists, albums, playlists. This is Sonora's order.
- At 80x24, one whole song shows under the best match straight away. `j` into the songs scrolls the best match off and shows three.
- A playlists row.
- On Navidrome/Subsonic, the server's stations are found by name or host, and Enter tunes in.

Form that suits a terminal:
- Sonora's sideways columns of five songs become one list of five. `o` ("See all") opens the Tracks tab for the rest, the way every other section here works.
- Stations and playlists are the existing rows of cards.

# sonora

All paths are under <upstream>.

- **Order:** Best, Songs, Stations, Artists, Albums, Playlists. app-new/crates/views/src/screens/search/walk.rs:10-29 (`enum Part`, `Part::ALL`); results.rs:86 sorts the parts by it.
- **Best match not repeated:** it is left out of its own part, songs included (results.rs:77, `if search.is_best(hit) { continue; }`). A part with no hit is not drawn.
- **Songs and Stations:** a `RowRail`, a column of 5 rows with cover, title and artist, and no column names (results.rs:288; `ROWS = 5` at views/src/shared/picks.rs:14). Right goes to the next five (walk.rs:41 `deep`, and `step`). There is no sort on it.
- **Artists, Albums, Playlists:** one-row `CardRail`s (results.rs:299).
- **Down/Up:** they walk a column, then the next part. Each part remembers where it was left (walk.rs, `Walk.left`, `enter`).
- **Stations:** the listener's own, filtered by name and by host (core-new/crates/logic/src/search.rs:795 `stations_of`: name at weight TITLE, `caption()` at weight ALBUM). They get the same +60 bonus as the library (`MINE` :33, `favored` :1034), at most 20 (`LIMIT` :21).
- **Passing stations in:** they go to `rank_kept` with everything else, so a station can be the best match (app-new/crates/state/src/search.rs:537-547).
- **Where stations come from:** Sonora's own database plus the signed-in server's, read at sign-in (app-new/crates/state/src/radio_stations.rs:441 `fetch_server`). A provider's own stations (Apple Music) are found only through a pasted link, never by name.
- **Choosing a station:** it tunes in (search.rs `open_hit`). Its noun is "Station" (views/src/shared/hits.rs:245).

# ours

All paths are under ./.

**src/shell/searchview.rs**
- `TopSection` :80; `present` :91; `listed_in` :108; `cards` :120 (already drops the best match from its own row).
- `best` :131; `byline` :142; `track_rows` :159; `items` :168; `card_lines` :186; `View` :195.
- `card_section_rows` :347; `BEST_ROWS` :359; `SECTION_GAP` :362; `scroll_for` :371; `sections_in_view` :392; `tracks_height` :419.
- `render_best` :432; `render_top_tracks` :489; `render_top` :550.

**src/shell/mod.rs**
- `SearchState` :1004-1012 (`top`, `top_artists`, `top_albums`, `top_scroll`); `start_place` :1017; `carry_place` :1037; `lit_in_top` :1074; `stay_on_a_section` :1088; `best_deleted` :1097; `top_at_start` :1106; `in_tracks` :1117.
- `lit_track` :1244; `selected_list` :1337; `move_in_top` :1493; `move_in_stack` :1546 (shared with the artist page, needs no change).
- `sort_target` :5274; `pick_target` :5290; `listed_tracks` :5310; `see_all_on_search` :9174; `on_file_deleted` :14037; `without` :14421; `found_again` :2188.

**Other shell code to reuse**
- src/shell/draw.rs:258 `draw_search`.
- src/shell/layout.rs:125 `Chrome` (Full, Bare); src/shell/tracklist.rs:767 `header_rows_of`, :785 `render`, :861 `render_heading`, `ROW_HEIGHT` = 3; src/shell/grid.rs:114 and :364 match on `Chrome`.
- src/shell/carousel.rs:152 `station_card` (name, host, logo; its target is the station's track, so Enter already plays it from Radio). `grid::Item::Station` at grid.rs:38.
- The house pattern for rows of cards indexed by section: `self.artist.rows[section.index()]`.

**Service side**
- src/search/mod.rs: `Kind`, `Results`.
- src/catalogue/session.rs: `kind_of` :1558; `keeps_stations` :2484; `radio_stations` :2490; `search` :3427; `ranked` :3478, which passes `&[]` as stations at :3496. The pinned `logic` rev 107daff already takes stations there.

**Test helpers**
- src/shell/tests/mod.rs: `some_results` :386, `send_search` :445, `search_over` :455, `press`, `drawn_sized` :303.
- src/shell/run.rs: `stations(true)` :9476, `played` :9505, `holding` :12245, `JAZZ` :11677.

# plan

**Decisions**
- The five songs of Top results get their own cursor, separate from the Tracks tab's. That removes the cursor-sharing workaround in draw.rs, and the five are always the best ones, unsorted, as in Sonora.
- The section is still called "Tracks", like the tab `o` opens.
- No new key and no new config key.

Four commits, each green on its own.

---

### Commit 1: `refactor(search): keep Top results' rows of cards in one array indexed by section instead of a field each`

**src/shell/searchview.rs**
- Add `impl TopSection { pub const ALL: [TopSection; 4] = [Best, Artists, Albums, Tracks]; }`. `present` filters `Self::ALL`. The enum's order is the drawn order, so `section as usize` is the index.
- `View`: replace `artists` and `albums` by `pub rows: &'a [carousel::CarouselState]`, with the doc "The row of cards of each section, by `TopSection`", and keep the carousel-not-grid note.
- `render_top` reads `&view.rows[section as usize]`.

**src/shell/mod.rs**
- `SearchState`: replace `top_artists` and `top_albums` by `pub top_rows: [carousel::CarouselState; searchview::TopSection::ALL.len()]`. `Default` works for arrays.
- `start_place`: `self.top_rows = Default::default();`
- `carry_place`: the loop becomes
```rust
for section in TopSection::ALL {
    let [before, after] = [shown, now].map(|results| searchview::cards(results, section));
    let row = &mut self.top_rows[section as usize];
    row.selected = found_again(row.selected, &before, &after, |item| item.card().target);
}
```
  `cards()` is empty for Best and Tracks, so those slots stay at 0.
- `lit_in_top`: return `searchview::best(results)` for Best, otherwise `cards(results, self.top).get(self.top_rows[self.top as usize].selected).map(grid::Item::card)`. Tracks has no cards, so it gives None as today.
- `top_at_start`: `Tracks => self.tracks.selected == 0, section => self.top_rows[section as usize].selected == 0`.
- `move_in_top`: `let row = &mut state.top_rows[present[at] as usize];` and pass `row: Some((row, len, carousel::cards_to_land_in(width)))`. `move_in_stack` already ignores `len == 0`.

**src/shell/draw.rs**: `rows: &search.top_rows`.

**Tests (mechanical)**
- In every `View` literal of searchview.rs: `let c: [carousel::CarouselState; TopSection::ALL.len()] = Default::default();` and `rows: &c`.
- In tests/search.rs: `top_artists` becomes `top_rows[TopSection::Artists as usize]`, and the same for albums.

---

### Commit 2: `feat(search): list the five best tracks right under the best match on Top results, one of them on an 80x24 terminal where none was drawn, as Sonora's page does`

**src/shell/layout.rs**: add to `Chrome`
```rust
/// The rows alone, under a heading the caller drew.
Rows,
```

**src/shell/grid.rs**: `Chrome::Bare | Chrome::Rows => 0` at :114 and `=> area.y` at :364.

**src/shell/tracklist.rs**
- `header_rows_of`: first arm `(Chrome::Rows, _) => 0`.
- `render_heading`: `(Chrome::Bare | Chrome::Rows, _) => area.y`.
- `render`: `if columns_y < bottom && list.chrome != Chrome::Rows { render_header(..) }`.

**src/shell/searchview.rs**
- Reorder the enum and `ALL` to Best, Tracks, Artists, Albums. Keep `#[default]` on Tracks.
- Add
```rust
/// How many tracks Top results lists, as many as stand under one another
/// on Sonora's page: `o` opens the tab with all of them.
const SONGS: usize = 5;

/// How many of `kind` stand above its own section: the best match, which
/// is not listed again there, as in Sonora.
pub fn above(results: &Results, kind: Kind) -> usize {
    usize::from(results.best == Some(kind))
}
```
- `cards` uses `above(results, kind)`. Its doc loses the sentence saying the tracks keep the best match.
- `track_rows`:
```rust
match tab {
    Tab::Top => {
        let under = results.tracks.get(above(results, Kind::Track)..).unwrap_or_default();
        &under[..under.len().min(SONGS)]
    }
    Tab::Tracks => &results.tracks,
    _ => &[],
}
```
  Use `.get(..)`: `best` may say Track while the list is empty.
- `present`: `TopSection::Tracks => !track_rows(results, Tab::Top).is_empty()`.
- `listed_in` returns `Option<Tab>`: Tracks gives `Some(Tab::Tracks)`, Artists and Albums their tab, Best None. `cards` then names the kind itself:
```rust
let (kind, tab) = match section {
    TopSection::Artists => (Kind::Artist, Tab::Artists),
    TopSection::Albums => (Kind::Album, Tab::Albums),
    TopSection::Best | TopSection::Tracks => return Vec::new(),
};
items(results, tab).into_iter().skip(above(results, kind)).collect()
```
- Replace `card_section_rows` by a count without the gap:
```rust
/// Rows a section takes: its heading, and the cards or the songs under it.
/// No blank between the songs and their heading: with it, a terminal of 24
/// rows has no room for a whole one under the best match.
fn section_rows(results: &Results, section: TopSection) -> u16 {
    match section {
        TopSection::Best => artistview::HEADER_ROWS + BEST_ROWS,
        TopSection::Tracks => {
            1 + track_rows(results, Tab::Top).len() as u16 * tracklist::ROW_HEIGHT
        }
        section => {
            artistview::HEADER_ROWS
                + carousel::card_height(section.listed_in().map_or(2, card_lines))
        }
    }
}
```
- `scroll_for`: delete the special rule for tracks, keep only `while at >= scroll + sections_in_view(results, scroll, body).max(1) { scroll += 1; }`. Rewrite its doc: a section is shown once it is whole, and one taller than the body from its top.
- `sections_in_view`: for each section from `scroll`, `if y + section_rows(results, section) > body { break; } shown += 1; y += section_rows(results, section) + SECTION_GAP;`
- `tracks_height` (the rows the songs have under their heading, what the keys scroll against):
```rust
let above: u16 = TopSection::present(results).into_iter().skip(scroll)
    .take_while(|s| *s != TopSection::Tracks)
    .map(|s| section_rows(results, s) + SECTION_GAP).sum();
section_rows(results, TopSection::Tracks).min(body.saturating_sub(above)).saturating_sub(1)
```
- `render_top_tracks`: `area` is now the section alone.
```rust
let results = view.results;
let songs: Vec<&Track> = track_rows(results, Tab::Top).iter().collect();
let more = results.tracks.len() > songs.len() + above(results, Kind::Track);
```
  Call `render_heading(.., "Tracks", focused, more, false)`, then `tracklist::render` at `area.y + 1`, height `area.height - 1`, with `tracks: &songs`, `state: view.tracks`, `chrome: tracklist::Chrome::Rows`.
- `render_top` loop:
```rust
for section in present.into_iter().skip(view.scroll) {
    if y >= bottom { break; }
    let focused = view.top == section;
    let wanted = section_rows(results, section);
    let at = Rect { y, height: wanted.min(bottom - y), ..area };
    match section {
        // Whole or not at all: it is three rows.
        TopSection::Best if at.height < wanted => break,
        TopSection::Best => render_best(frame, at, palette, view, focused, draw_cover),
        TopSection::Tracks => {
            debug_assert_eq!(at.height - 1, tracks_height(results, view.scroll, area.height),
                "the keys and the renderer disagree on the rows the tracks have");
            // A heading with no whole song under it reads as a list that failed to load.
            if tracklist::visible_rows_of(at.height - 1, None, tracklist::Chrome::Rows) == 0 { break; }
            render_top_tracks(frame, at, palette, view, focused, draw_cover);
        }
        // Below a heading and a row of artwork there is nothing to see.
        _ if at.height <= artistview::HEADER_ROWS => break,
        _ => carousel::render(frame, at, palette, carousel::Row {
            heading: section.label(),
            cards: &cards(results, section).iter().map(grid::Item::card).collect::<Vec<_>>(),
            state: &view.rows[section as usize],
            focused, always_more: false, liked: view.liked,
        }, &mut *draw_cover),
    }
    y += wanted + SECTION_GAP;
}
```
  Add `TopSection::label(self) -> &'static str` ("Best match", "Tracks", "Artists", "Albums"). `render_best` and `render_top_tracks` use it too. Keep the "Pane too short" end as it is.

**src/shell/mod.rs**
- `SearchState`: add
```rust
/// The few songs of Top results: a place of their own, in the order they
/// fit best whatever the Tracks tab is sorted by.
pub top_tracks: tracklist::TrackListState,
```
  and
```rust
/// The list `tab` draws its songs with.
fn list(&self, tab: searchview::Tab) -> &tracklist::TrackListState {
    match tab {
        searchview::Tab::Top => &self.top_tracks,
        _ => &self.tracks,
    }
}
```
- `start_place`: reset `top_tracks`.
- `carry_place`:
  - Carry it: `let songs = |results| searchview::track_rows(results, searchview::Tab::Top); self.top_tracks.selected = found_again(self.top_tracks.selected, songs(shown), songs(now), |t| t.id.clone());`. If the closure's lifetimes don't infer, call `track_rows` twice inline.
  - `lit`, taken first, must also know the song, so a cursor on a song that turns out to be the best goes up with it as an album's does:
```rust
let lit = match self.top {
    TopSection::Tracks => searchview::track_rows(shown, searchview::Tab::Top)
        .get(self.top_tracks.selected).map(carousel::track_card),
    _ => self.lit_in_top(shown),
};
let lit = lit.and_then(|card| card.target);
```
- `top_at_start`: Tracks reads `top_tracks.selected`.
- `stay_on_a_section`: add `let songs = searchview::track_rows(&self.results, searchview::Tab::Top).len(); self.top_tracks.clamp(songs);`
- Rename `best_deleted` to `file_deleted`, called before the lists lose the row. Before its current body add
```rust
let songs = searchview::track_rows(&self.results, searchview::Tab::Top);
let above = songs.iter().take(self.top_tracks.selected);
self.top_tracks.selected -= above.filter(|song| song.id == *id).count();
```
  This is the same rule as `without`. Deleting the best song needs nothing more: `best` becomes None and the same five rows stay listed. Update the call in `on_file_deleted`.
- `lit_track`, Search arm: `let list = state.list(tab);` then `tracklist::visible(rows, list, &self.favourites.tracks).get(list.selected)`.
- `selected_list`, Search arm:
```rust
let found = &state.results;
let best = tab == searchview::Tab::Top
    && state.top == searchview::TopSection::Best
    && found.best == Some(crate::search::Kind::Track);
if tab.is_tracks() {
    // In the order drawn: the results as they came put the selection on
    // another track than the one a sort lit.
    let listed = tracklist::visible(&found.tracks, &state.tracks, &self.favourites.tracks);
    (listed.into_iter().cloned().collect(), state.tracks.selected)
} else if best || state.in_tracks(tab) {
    // All that was found plays on, past the few listed there.
    let at = match best {
        true => 0,
        false => searchview::above(found, crate::search::Kind::Track) + state.top_tracks.selected,
    };
    (found.tracks.clone(), at)
} else {
    self.selected_card_list()
}
```
- `move_in_top`: pass `&mut state.top_tracks`. `tracks_visible` uses `tracklist::Chrome::Rows`. `tracks_len` is already `track_rows(.., Tab::Top).len()`.
- `sort_target`, Search arm: `tab.is_tracks().then_some(&mut state.tracks)`, with the comment "Top results keep the order they fit in: nothing there would say they are sorted."
- `pick_target`: add before `_`
```rust
Showing::Search(searchview::Tab::Top) => {
    let state = self.search.as_mut()?;
    state.in_tracks(searchview::Tab::Top).then_some(&mut state.top_tracks)
}
```
- `listed_tracks`: add `Showing::Search(tab @ searchview::Tab::Top) => self.search.as_ref().map_or_else(Vec::new, |s| searchview::track_rows(&s.results, tab).to_vec()),`. Picks are counted by row, and `selected_list` gives the whole list, offset by the best song.
- `see_all_on_search`: `let tab = state.top.listed_in()?;`

**src/shell/draw.rs**, `draw_search`
- Delete the whole `on_top` block (the cursor is no longer shared, and `render_rows` already scrolls its own copy to the cursor). If `cursor` is then unused in the file, drop its import.
- Pass `tracks: search.list(searchview::Tab::from_index(search.tab))`.

**README.md**
- Key table, `O` / `I` row: add "Of a search, only its Tracks tab is sorted: Top results keep the order they fit in."
- `o` row: add "on a search's Top results, the tab of that kind".

---

### Commit 3: `feat(search): show a row of the playlists found under the albums on Top results, which said "Nothing found" when a search found only playlists`

**src/shell/searchview.rs**
- Add `Playlists` last in the enum and in `ALL` (length 5).
- `label` "Playlists"; `listed_in` gives `Some(Tab::Playlists)`; `cards` gets `(Kind::Playlist, Tab::Playlists)`.
- `section_rows` needs nothing: `card_lines(Playlists)` is 3.
- Fix the comment in `render_top` that says Top draws no row of playlists.

---

### Commit 4: `feat(search): find the radio stations your server keeps (Navidrome, Subsonic) by name or host, as a row of Top results or its best match, as Sonora's search does`

**src/search/mod.rs**
- `Kind::Station`, documented "An internet radio station the listener's server keeps".
- `Results.stations: Vec<music::RadioStation>`, counted in `is_empty` and `total`.

**src/catalogue/session.rs**
- `kind_of`: `Hit::Radio(_) => Some(Kind::Station)`. `Station` and `Account` stay None ("Only a link finds these").
- `ranked(&self, query, found, mine, stations: &[music::RadioStation])`:
  - `let stations: Vec<&music::RadioStation> = stations.iter().collect();` passed to `rank_kept` in place of `&[]`.
  - `let mut listed_stations = Vec::new();` and the arm `Hit::Radio(station) => listed_stations.push(*station)`. It goes into `Results.stations`.
- `search`: previews pass `&[]`. The rest:
```rust
let stations = async {
    match self.keeps_stations() {
        true => self.radio_stations().await
            .inspect_err(|error| tracing::warn!("no stations to search: {error}"))
            .unwrap_or_default(),
        false => Vec::new(),
    }
};
let (found, (), stations) =
    tokio::join!(self.api.search_with_preview(query, preview), showing, stations);
```
  Say in the function's doc that the stations are read beside the search, as no service searches them, and that one that cannot list them fails nothing.
- The nine test calls of `ranked` get `, &[]`.

**src/shell/searchview.rs**
- Add `Stations` between Tracks and Artists in the enum and `ALL` (length 6).
- `label` "Stations"; `listed_in` None, documented "Radio lists the stations, and no tab does".
- `cards`: let the match return the items instead of a tab, with `TopSection::Stations => (Kind::Station, results.stations.iter().map(grid::Item::Station).collect())`.
- `best`: `Kind::Station => results.stations.first().map(carousel::station_card)`.
- `byline`: noun "Station".
- `section_rows`: `map_or(2, ..)` is already right (name and host).

**src/shell/mod.rs**, `see_all_on_search`, before `listed_in`
```rust
if state.top == searchview::TopSection::Stations {
    return Some(Action::GoToSection(sidebar::Section::Radio));
}
```
Enter needs nothing: the card's target is the station's track, as on Radio.

**Test fixtures**: `stations: Vec::new()` in `some_results()` (src/shell/tests/mod.rs) and in `results()` (searchview.rs tests).

**README.md**
- Features, the line on search: after "the best match of all above the rest" add "the five best tracks right under it, then your server's radio stations found by name, artists, albums and playlists".
- `o` row: add "and Radio from the stations found".

**Left out on purpose**
- Paging sideways through the songs in fives: `o` opens all of them.
- A Stations tab.
- Stations kept by the app itself: this app only lists the server's.
- Holding back a kind until the ones above it have landed: the cursor is already carried.

# tests

After each new test, break the line it covers and watch it fail. Useful sizes for `some_results()` without stations: the sections take 16, 11, 13 and 13 rows, so everything fits from a window of 70 rows.

### New tests

**src/shell/tests/bestmatch.rs**
1. `a_terminal_of_80_by_24_shows_a_song_under_the_best_match_and_three_once_in_them`
   - `drawn_sized(&mut searched(led_by(Kind::Album)), 80, 24)` contains "Best match" and "Best song", not "Track 1".
   - `j`, draw again: no "Best match"; "Best song", "Track 1" and "Track 2" shown; "Track 3" not.
   - `j` four more times, drawing each time: the lit row (the line with `▐`) is the selected track. One more `j`: `top` is Artists.
2. `the_best_song_is_not_listed_again_and_the_five_after_it_are`
   - `led_by(Kind::Track)` at 120x80: "Best song" appears once; "Track 1" to "Track 5" are shown.
   - `j`, then `selected_list()` gives `list[at].title == "Track 1"` and `list.len() == 6`.
3. `a_cursor_on_a_song_that_turns_out_the_best_goes_up_with_it`
   - `landing()`, `j` twice (on "Track 2"), then the whole answer with `tracks.swap(0, 2)` and best Track.
   - `top == Best` and the lit card is "Track 2".
4. `the_songs_of_top_results_stay_best_first_whatever_the_tracks_tab_is_sorted_by`
   - Replaces `a_best_song_plays_on_in_the_order_its_list_is_sorted_in`.
   - Sort `state.tracks` by Title reversed, go back to Top and draw: the first song listed is still the first found. `O` on Top changes nothing. On the best song, `selected_list` has `at == 0` with the order found.

**src/shell/tests/search.rs**
5. `v_on_top_results_picks_the_song_lit`: best Track, `j`, `v`, then `app.picked_or_selected()` is "Track 1" alone. Guards the one-row offset.
6. `a_search_that_found_only_playlists_shows_them_on_top_results`: replaces the one saying "Nothing found". At height 50, "Playlist 0" is shown, "Nothing found" is not, and Enter's `selected_collection()` is that playlist.
7. Extend `see_all_on_a_top_results_row_opens_that_kinds_tab` to a table: Tracks, Artists, Albums and Playlists each open their own tab with `o`.

**src/catalogue/session.rs**
8. `a_search_finds_the_listener_s_stations_by_name_or_host_and_one_can_be_the_best_match`
   - Two stations (Jazz FM at jazz.test, Talk at talk.test), nothing else found.
   - `ranked("jazz", ..)`: only "Jazz FM", and `best == Some(Kind::Station)`.
   - `ranked("talk.test", ..)`: only "Talk". `ranked("blue", ..)`: none.
9. `a_server_that_cannot_list_its_stations_still_answers_a_search` (tokio)
   - Shelf with one track and a station named "down".
   - `search` is Ok, the track is there, no stations, and the trouble is None.

**src/shell/run.rs**
10. `a_search_finds_a_station_the_server_keeps_enter_tunes_in_and_o_opens_radio` (`#[tokio::test(start_paused = true)]`)
    - Shelf `Shelf { all_tracks: holding("Jazz").all_tracks, ..stations(true) }`. The track is needed: without it the sample's track search fails, and the harness panics on errors.
    - `s`, "jazz", Enter, `j`. The screen has "Stations", "Jazz FM" and "jazz.test", and not "Talk".
    - Enter: `played(&looped) == [JAZZ]`. Then `o`: the sidebar section is Radio.

### Existing tests to change

**src/shell/searchview.rs**
- `top_results_stacks_a_section_of_each_kind`: height 70, order Tracks, Artists, Albums, Playlists.
- `a_section_counts_as_shown_exactly_when_it_is_drawn_whole`: keep the loop for the card sections (scroll 1 to 3, last lines "Artist 0", "2001", "30 tracks"). For the tracks, assert `sections_in_view(&r, 0, 15) == 0` and `(&r, 0, 16) == 1`.
- `the_tracks_leave_the_page_at_its_top...`: delete, its rule is gone.
- `a_short_pane_cuts_the_section_at_the_fold...`: height 16 shows Tracks with "Track 0" and no Artists; scrolled to 1 it shows Artists and no Tracks.
- `the_keys_and_the_renderer_agree_on_where_the_tracks_start`: add a best album; for scroll 0 and 1 and several heights, the landable rows of `tracks_height` equal the whole songs drawn.
- `no_section_heading_is_ever_left_without_its_content`: sections from the foot up are Playlists 1, Albums 1, Artists 1, Tracks 1; scroll 0..4; `shown.len() == 4 - scroll`.
- `top_results_leads_with_tracks` and `the_tracks_found_are_read_where_they_are`: 5 rows on Top, 8 on Tracks.

**src/shell/tracklist.rs**: add `(Chrome::Rows, None)` to the shapes of `nothing_is_drawn_past_the_lists_own_edges`.

**src/shell/tests/search.rs**
- `top_results_start_on_the_first_section_drawn`: cases all kinds "Track 0", no tracks "Artist 0", no tracks or artists "Album 0".
- `enter_plays_the_search_row_the_sort_put_under_the_selection`: the Tracks tab only.
- `moving_down_top_results_walks_out...`: five steps through the songs, then Artists, Albums, Playlists, and back up to Tracks with `top_tracks.selected == 4`.
- `moving_into_top_results_scrolls...`: Tracks with "Track 4", Artists, Albums, Playlists at 100x30.
- `a_window_resized_under_top_results...`: six `j` to the albums. At 30 rows "Album 0" shows without the Tracks heading; at 70 it is back.
- `a_track_picked_down_the_tracks_tab...` and `the_tracks_tab_keeps_its_own_room...`: replace both by one test that five `j` on Tracks leave Top's cursor on its first song, and the other way round.
- `moving_into_top_results_tracks_gives_them_the_room...`: delete.
- `moving_down_the_top_results_tracks_keeps_the_selection_on_screen`: best album, pane height 18. After `j`, `top_scroll == 1` and 3 rows are visible; follow `top_tracks`.
- `a_top_section_with_no_results_is_skipped...`: with no albums, Artists goes to Playlists.
- `new_results_start_every_tab_from_its_first_row`: starts on Tracks.
- `a_place_stays_on_its_row...`: add `top_tracks`.
- `a_place_the_keys_left_on_the_first_section...`: unmoved cursors end in Tracks; albums moved by 1 stay in Albums; add playlists moved by 1.
- `a_place_in_a_section_no_longer_drawn...`: go to the artists first, then expect Tracks.

**src/shell/tests/bestmatch.rs**
- The name shows once for every kind.
- The walk goes through five songs before Artists. Use a small helper pressing `j` until a section, at most 20 times.
- After the best song is deleted, `top` is Tracks.

**Others**
- src/shell/tests/artist.rs `f_and_the_pin_key...`: five `j` before reading the artist.
- src/shell/tests/deletion.rs `found_and_on_an_artist_s_page`: also set `search.top_tracks.selected = 1`, and check it in `a_deleted_file_leaves_the_search_results...`.

### Run
`cargo test --lib search`, `cargo test --lib bestmatch`, then the four CI checks. Take a screenshot at 80x24 and at a large size before merging, since the page changes.

# risks

**Changes the listener will notice**
- `O` and `I` no longer sort Top results, only the Tracks tab. The list there has no column names to say it is sorted, and Sonora has no sort there either.
- Reaching the artists now takes up to five more `j`, because the songs come first.
- Cursors: Top results and the Tracks tab no longer share one.

**Cost**
- On Navidrome/Subsonic every search makes one more request (the station list), and the final answer waits for it. Kinds already landed still show meanwhile. Other services make none.

**Known limits, left as they are**
- At 80x24 a row of covers needs 11 to 13 rows and the body has 10, so names under artist, album, playlist and station cards stay cut there, as artists and albums are today.
- A search that is still landing can push rows down when the tracks or stations arrive after the artists. The cursor stays on its row, but the page moves. Sonora holds later kinds back instead.
- Stations edited or removed on Radio stay as they were in a search already on screen.

**Traps for whoever writes it**
- `track_rows(Top)` skips the best song, so an index there is one less than in `results.tracks`. `selected_list` and `listed_tracks` must each use the right one; test 5 and test 2 guard it.
- The size of `top_rows` follows `TopSection::ALL`, and the enum order must match `ALL`, since `section as usize` is the index.
- In test 10 the song "Jazz" should rank above the station "Jazz FM" because the name is exact. If it does not, the station is the best match and there is no Stations row: pick another station name.

**Not checked**
- Nothing was compiled or run; this comes from reading only.
- This worktree has unmerged `wip` commits (ranked search, best match) that the plan builds on. Line numbers are from commit 22ce287 and will move after a rebase.