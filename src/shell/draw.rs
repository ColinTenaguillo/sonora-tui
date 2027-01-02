//! One frame: the sidebar, whichever view the main pane holds, the bar.

use super::*;

/// Whether the account has what a card opens, for the heart on it.
fn liked_in(
    target: &carousel::Target,
    tracks: &Kept,
    followed: &std::collections::HashSet<String>,
    albums: &std::collections::HashSet<String>,
    playlists: &std::collections::HashSet<String>,
) -> bool {
    match target {
        carousel::Target::Artist(id) => followed.contains(id),
        carousel::Target::Album(id) => albums.contains(id),
        carousel::Target::Playlist(uuid) => playlists.contains(uuid),
        carousel::Target::Track(track) => tracks.contains(&track.id),
        carousel::Target::Page(_)
        | carousel::Target::Folder(_)
        | carousel::Target::Station(_)
        | carousel::Target::User(_)
        | carousel::Target::People { .. } => false,
    }
}

/// The closure every renderer draws covers through: the artwork store when
/// there is one, nothing drawn when the terminal has none.
fn cover_drawer(
    art: &mut Option<artwork::Artwork>,
) -> impl FnMut(&mut ratatui::Frame, ratatui::layout::Rect, &str, artwork::Shape) -> bool + '_ {
    move |frame, area, url, shape| {
        art.as_mut()
            .is_some_and(|a| a.render_shaped(frame, area, url, shape))
    }
}

/// A line or two in the middle of a pane with nothing under its first `top`
/// rows: loading, nothing here, no such page on this service.
fn notice(
    frame: &mut ratatui::Frame,
    area: ratatui::layout::Rect,
    top: u16,
    palette: &theme::Palette,
    lines: Vec<String>,
) {
    let area = ratatui::layout::Rect {
        y: area.y + top,
        height: area.height.saturating_sub(top),
        ..area
    };
    // Wrapped, as why a reading failed is often longer than the pane is wide.
    let lines = ratatui::widgets::Paragraph::new(ratatui::text::Text::from_iter(lines))
        .style(palette.subtitle())
        .alignment(ratatui::layout::Alignment::Center)
        .wrap(ratatui::widgets::Wrap { trim: true });
    let height = (lines.line_count(area.width) as u16).min(area.height);
    // Higher up where a short pane has no room for them all a third of the
    // way down: what is under it is the bar's.
    let above = (area.height / 3).min(area.height - height);
    frame.render_widget(
        lines,
        ratatui::layout::Rect {
            y: area.y + above,
            height,
            ..area
        },
    );
}

/// Public so `examples/screenshot.rs` renders what the app actually renders.
/// A preview that assembles the layout itself drifts from the real one, and
/// then it is checking its own copy rather than the UI.
pub fn draw(frame: &mut ratatui::Frame, app: &mut App) {
    // Not this frame's: what a renderer marked outside one, as a test's
    // own drawing does.
    drop(mouse::take());
    let showing = app.showing();
    let regions = match (showing == Showing::Zen, app.state.sidebar_hidden) {
        (true, _) => layout::without_sidebar(frame.area(), 0),
        // The column a selected card's shade takes before the card, as
        // beside the rule.
        (false, true) => layout::without_sidebar(frame.area(), layout::MAIN_GUTTER),
        (false, false) => layout::split(frame.area()),
    };
    let palette = app.palette;
    app.last_main_width = regions.main.width;
    app.last_main_height = regions.main.height;

    // The rule between the panes, drawn before either so neither has to
    // know it is there.
    if regions.divider.width > 0 {
        frame.render_widget(
            ratatui::widgets::Block::default()
                .borders(ratatui::widgets::Borders::LEFT)
                .border_style(palette.rule()),
            regions.divider,
        );
    }

    sidebar::render(
        frame,
        regions.sidebar,
        &palette,
        &app.sidebar,
        // The nav is never the focused pane: J and K move it from
        // wherever the user is, and nothing else drives it, so a highlight
        // that says otherwise points at a mode that does not exist.
        false,
        &app.keymap,
    );

    let message = status_box(app, regions.main);
    if let Some(art) = &mut app.artwork {
        art.next_frame();
        art.covered = message.as_ref().map(|(at, _)| *at).unwrap_or_default();
    }
    // No cover is drawn behind a question: one that arrived late was
    // painted over its box, and none can be darkened with the page.
    let release = app.release_asked_about().map(str::to_owned);
    let asking = release.is_some() || app.cdm.asking();
    let covers = asking.then(|| app.artwork.take()).flatten();
    draw_layers(
        frame,
        app,
        |frame, app| {
            draw_main(frame, app, showing, regions.main);
            draw_bar(frame, app, showing, regions.now_playing);
            if let Some((at, said)) = message {
                mouse::cover(at);
                frame.render_widget(ratatui::widgets::Clear, at);
                frame.render_widget(said, at);
            }
        },
        |frame, app| draw_overlays(frame, app, regions.main),
    );
    if app.artwork.as_ref().is_some_and(|art| art.uncovered()) {
        app.repaint = app.repaint.max(Repaint::Redraw);
    }
    // Over everything, as it takes the keys of everything under it.
    if let Some(tag) = release {
        mouse::cover(frame.area());
        releaseview::render(frame, &palette, &tag);
    }
    app.artwork = covers.or(app.artwork.take());
    app.spots = mouse::take();
}

/// Draw `under`, then `over` above it.
///
/// `over` is laid out first, on a sheet of its own, so that the covers under
/// it know which cells it takes: kitty is sent a picture once, in the first
/// cell of its cover, and iTerm2 and sixel paint it from there over the rest.
fn draw_layers(
    frame: &mut ratatui::Frame,
    app: &mut App,
    under: impl FnOnce(&mut ratatui::Frame, &mut App),
    over: impl FnOnce(&mut ratatui::Frame, &mut App),
) {
    use ratatui::buffer::{Buffer, Cell};
    // No widget writes this in a cell: one that still holds it is not taken.
    let bare = Cell::new("\0");
    let sheet = Buffer::filled(frame.area(), bare.clone());
    let page = std::mem::replace(frame.buffer_mut(), sheet);
    let spots = mouse::marked_by(|| over(frame, app));
    let sheet = std::mem::replace(frame.buffer_mut(), page);
    let cells = sheet.area.positions().zip(sheet.content);
    let above: Vec<_> = cells.filter(|(_, cell)| *cell != bare).collect();
    if let Some(art) = &mut app.artwork {
        art.taken = above.iter().map(|(at, _)| *at).collect();
    }
    under(frame, app);
    // A click lands on it too, as its cells go over the page's.
    mouse::put_back(spots);
    for (at, cell) in above {
        frame.buffer_mut()[at] = cell;
    }
}

/// The heart test the renderers are handed. Borrowed by field, so the
/// closure lives beside the artwork being taken out and put back.
fn liked(favourites: &Favourites) -> impl Fn(&carousel::Target) -> bool + '_ {
    move |t| {
        liked_in(
            t,
            &favourites.tracks,
            &favourites.artists,
            &favourites.albums,
            &favourites.playlists,
        )
    }
}

/// The main pane always has the keys. Tab used to move a highlight onto
/// the nav, where no key did anything — a mode with nothing behind it.
const MAIN_FOCUSED: bool = true;

fn draw_main(
    frame: &mut ratatui::Frame,
    app: &mut App,
    showing: Showing,
    area: ratatui::layout::Rect,
) {
    // Search takes the pane while it is open, ahead of both an opened album
    // and the sidebar's section — it is where the user is looking. Drawn
    // here rather than with an early return, so the now-playing bar and the
    // status line below still get their turn.
    // Asked once, and every branch below reads it: exactly one view is
    // drawn, the one `showing` names, whatever else is set behind it.
    match showing {
        Showing::Search(_) => draw_search(frame, app, area),
        Showing::Artist => draw_artist(frame, app, area),
        Showing::Song => {
            let clock = songview::Clock {
                now: crate::catalogue::unix_now(),
                played: app.song_played(),
            };
            let yours = app.song_yours();
            let mut art = app.artwork.take();
            songview::render(
                frame,
                area,
                &app.palette,
                &mut app.song,
                clock,
                yours,
                cover_drawer(&mut art),
            );
            app.artwork = art;
        }
        // A view opened but not yet filled: its name and a line saying it is
        // on its way. Drawn here rather than by a section's renderer because
        // what it becomes is not known until the reply lands.
        Showing::Loading => {
            let title = app
                .open
                .as_ref()
                .map(|o| o.title.as_str())
                .unwrap_or_default();
            loadingview::render(frame, area, &app.palette, title);
        }
        Showing::Queue | Showing::History => draw_list(frame, app, showing, area),
        Showing::Zen => draw_zen(frame, app, area),
        // An opened row of covers is a grid, not a track list — Albums is
        // the section whose renderer draws two-line cards.
        Showing::Tracks => draw_section(frame, app, sidebar::Section::Tracks, area),
        Showing::Cards => draw_section(frame, app, sidebar::Section::Albums, area),
        // A page of rows is drawn by the home renderer, on whichever state
        // holds it and whichever section it was opened from: an account's
        // page opens from a list of playlists as well.
        Showing::Rows => {
            let section = app.sidebar.section();
            draw_rows(frame, app, section, area);
        }
        Showing::Section(section) => draw_section(frame, app, section, area),
    }
}

fn draw_search(frame: &mut ratatui::Frame, app: &mut App, area: ratatui::layout::Rect) {
    let Some(search) = app.search.as_mut() else {
        return;
    };
    // Top results is scrolled to its selection on a key, against the room
    // there was then; a window resized since would leave it off screen.
    let present = searchview::TopSection::present(&search.results);
    if let Some(at) = present.iter().position(|s| *s == search.top) {
        let body = area.height.saturating_sub(searchview::HEADER_ROWS);
        search.top_scroll = searchview::scroll_for(&search.results, at, body);
        // The tracks share their selection with the Tracks tab, whose
        // taller list can leave it below the few rows drawn here; that tab
        // keeps the scroll its own room gives.
        let on_top = searchview::Tab::from_index(search.tab) == searchview::Tab::Top;
        if on_top && search.top == searchview::TopSection::Tracks {
            let height = searchview::tracks_height(&search.results, search.top_scroll, body);
            let rows = tracklist::visible_rows_of(height, None, tracklist::Chrome::Bare);
            let tracks = &mut search.tracks;
            cursor::scroll_into_view(&mut tracks.offset, tracks.selected, rows);
        }
    }
    let search = &*search;
    let liked = liked(&app.favourites);
    // `artwork` needs &mut while the renderer borrows `app`, so take it
    // out for the duration and put it back — as the other views do.
    let mut art = app.artwork.take();
    searchview::render(
        frame,
        area,
        &app.palette,
        searchview::View {
            query: &search.query,
            typing: search.typing,
            pending: search.pending,
            results: &search.results,
            tab: search.tab,
            tracks: &search.tracks,
            // Whichever grid this tab reuses; the others keep their own
            // place for when the user comes back to them.
            grid: match searchview::Tab::from_index(search.tab) {
                searchview::Tab::Albums => &search.albums,
                searchview::Tab::Artists => &search.artists,
                _ => &search.playlists,
            },
            liked: &liked,
            artists: &search.top_artists,
            albums: &search.top_albums,
            top: search.top,
            scroll: search.top_scroll,
            favourites: &app.favourites.tracks,
            playing: app.now_playing.track.as_ref().map(|t| t.id.clone()),
            tier: app.now_playing.tier,
        },
        cover_drawer(&mut art),
    );
    app.artwork = art;
}

fn draw_artist(frame: &mut ratatui::Frame, app: &mut App, area: ratatui::layout::Rect) {
    app.settle_page_window();
    let Some(page) = app.artist.page.as_ref() else {
        return;
    };
    app.artist.tracks.mixes = page.kind == crate::library::PageKind::Album;
    let liked = liked(&app.favourites);
    let mut art = app.artwork.take();
    artistview::render(
        frame,
        area,
        &app.palette,
        artistview::View {
            keymap: &app.keymap,
            page,
            following: app
                .selected_favourable()
                .is_some_and(|(what, _)| app.is_favourite(&what)),
            section: app.artist.lit().unwrap_or_default(),
            tracks: &app.artist.tracks,
            filtering: app.filtering,
            rows: &app.artist.rows,
            scroll: app.artist.scroll,
            head: app.artist.head(area.width, area.height),
            bio_scroll: app.artist.bio_scroll,
            liked: &liked,
            favourites: &app.favourites.tracks,
            playing: app.now_playing.track.as_ref().map(|t| t.id.clone()),
            tier: app.now_playing.tier,
        },
        cover_drawer(&mut art),
    );
    app.artwork = art;
}

fn draw_section(
    frame: &mut ratatui::Frame,
    app: &mut App,
    section: sidebar::Section,
    area: ratatui::layout::Rect,
) {
    match section {
        // Explore is a page of card rows like the home one, so it is drawn
        // by the same renderer on its own state.
        section @ (sidebar::Section::Music
        | sidebar::Section::Explore
        | sidebar::Section::Picks) => draw_rows(frame, app, section, area),
        sidebar::Section::Settings => {
            let linked: Vec<(String, String, bool)> = app
                .scrobblers
                .iter()
                .map(|l| (l.service.id().to_string(), l.label(), l.enabled))
                .collect();
            let refusing: Vec<(&str, &str)> = app
                .scrobblers
                .iter()
                .filter(|l| l.enabled)
                .map(|l| l.service.id())
                .filter_map(|id| Some((id, app.scrobble_outbox.refusal_of(id)?)))
                .collect();
            settings::render(
                frame,
                area,
                &app.palette,
                &app.keymap,
                &app.config,
                &app.settings,
                MAIN_FOCUSED,
                settings::Live {
                    linked: &linked,
                    refusing: &refusing,
                    outputs: &app.outputs,
                    libraries: app.libraries.as_ref(),
                    channels: &app.channels,
                    service: app.session.as_ref().and_then(|s| s.service()),
                },
            );
        }
        section @ (sidebar::Section::Playlists
        | sidebar::Section::Albums
        | sidebar::Section::Profiles
        | sidebar::Section::Radio
        | sidebar::Section::Releases) => draw_grid(frame, app, section, area),
        _ => draw_tracks(frame, app, area),
    }
}

/// What a page of rows says rather than staying blank: no such page on
/// this service, a reading refused, the reply still on its way, or nothing
/// in it. None when it has rows to draw.
fn rows_notice(app: &App, section: sidebar::Section) -> Option<Vec<String>> {
    let page = app.rows_on_screen();
    // An account's page has who they are to draw, and its own words for
    // nothing under them.
    if !page.rows.is_empty() || page.account.is_some() {
        return None;
    }
    let reading = app.readings.get(&section);
    Some(match (section, reading) {
        // A page opened from one of its cards is drawn only once it is in.
        _ if app.opened_page.is_some() => empty_notice(app, section, Some(&Reading::Read)),
        (sidebar::Section::Explore, Some(Reading::Read)) => vec![
            format!("{} has no Explore page.", app.service_name()),
            app.keymap.fill("Search ({s}) still covers its catalogue."),
        ],
        _ => empty_notice(app, section, reading),
    })
}

/// What `section` says with nothing to show, by how far the `reading` of
/// it has got.
fn empty_notice(app: &App, section: sidebar::Section, reading: Option<&Reading>) -> Vec<String> {
    match reading {
        None | Some(Reading::Asked) => vec![waiting::animated("Loading…").into_owned()],
        Some(Reading::Failed(why)) => vec![
            format!("Could not load {}:", page_name(section)),
            why.clone(),
            app.keymap.fill("{u} tries again."),
        ],
        Some(Reading::Read) if section == sidebar::Section::Releases => {
            vec![releases_said(&app.releases, &app.keymap)]
        }
        Some(Reading::Read) if app.sieved.contains(&section) => {
            let none = match section {
                sidebar::Section::Playlists => "No playlist here is filled from rules any more.",
                _ => "No favourites here.",
            };
            vec![none.to_owned(), app.keymap.fill("{*} shows them all.")]
        }
        Some(Reading::Read) => {
            let none = format!("{} has nothing to show here yet.", app.service_name());
            vec![none]
        }
    }
}

fn draw_rows(
    frame: &mut ratatui::Frame,
    app: &mut App,
    section: sidebar::Section,
    area: ratatui::layout::Rect,
) {
    app.rows_on_screen_mut()
        .settle(area.height, scrollbar::content_width(area.width));
    let palette = app.palette;
    // No early return: the bar below is drawn after this.
    if let Some(lines) = rows_notice(app, section) {
        notice(frame, area, 0, &palette, lines);
    } else {
        // `artwork` needs &mut to cache what it decodes, and the closure
        // is handed to a renderer that also borrows `app` — so take it
        // out for the duration and put it back.
        let liked = liked(&app.favourites);
        let mut art = app.artwork.take();
        home::render(
            frame,
            area,
            &palette,
            app.rows_on_screen(),
            MAIN_FOCUSED,
            &liked,
            cover_drawer(&mut art),
        );
        app.artwork = art;
    }
}

fn draw_grid(
    frame: &mut ratatui::Frame,
    app: &mut App,
    section: sidebar::Section,
    area: ratatui::layout::Rect,
) {
    // Taken out before the items are read, as they borrow the rest of `app`
    // until they are drawn, and put back at the end: no early return in
    // between.
    let mut art = app.artwork.take();
    // An opened row brings its own cards and its own heading; the
    // sidebar's section only says which renderer draws them.
    let opened = app.opened_grid();
    let items = app.grid_items(section);
    let any = !items.is_empty();
    let state = app.grid_state(section);
    let visible = grid::kept(items, &state.filter, app.in_a_sort(section));
    if visible.is_empty() {
        draw_empty_grid(frame, app, section, area, any);
    }
    let opened_heading = app.opened_heading();
    let (heading, hint) = match opened {
        true => (opened_heading, "Filter"),
        false => section_heading(app, section),
    };
    let liked = liked(&app.favourites);
    // `lines` comes from the same place the movement keys read it,
    // so the two cannot drift: they disagreed by a whole row of
    // cards, and the keys reached ones that were never drawn.
    match app.grid_shape(section) {
        grid::Shape::List => draw_records(frame, app, section, area, &visible, &mut art),
        grid::Shape::Cards(lines) => grid::render(
            frame,
            area,
            &app.palette,
            grid::Grid {
                filtering: app.filtering,
                chrome: grid::Chrome::Full,
                heading: &heading,
                filter_hint: hint,
                cards: &visible,
                state,
                focused: MAIN_FOCUSED,
                lines,
                liked: &liked,
            },
            cover_drawer(&mut art),
        ),
    }
    app.artwork = art;
}

/// Why a grid has no card, under its heading and filter box: the filter
/// keeps none where there are `any`, the folder open has none or is gone, or
/// how far the reading of the section has got.
fn draw_empty_grid(
    frame: &mut ratatui::Frame,
    app: &App,
    section: sidebar::Section,
    area: ratatui::layout::Rect,
    any: bool,
) {
    let lines = match app.open_folder().map(|id| app.folder_path(id)) {
        _ if any => vec!["No matches".into()],
        Some(Some(_)) => vec!["This folder is empty".into()],
        Some(None) => vec!["This folder is no longer in your library".into()],
        None => match app.open_people() {
            Some(false) => vec!["No followers yet".into()],
            Some(true) => vec!["Not following anyone yet".into()],
            None => empty_notice(app, section, app.readings.get(&section)),
        },
    };
    let top = match app.grid_shape(section) {
        // Under the names of its columns, which are drawn all the same.
        grid::Shape::List => tracklist::header_rows_of(None, tracklist::Chrome::Full),
        grid::Shape::Cards(_) => grid::header_rows_with(grid::Chrome::Full),
    };
    notice(frame, area, top, &app.palette, lines);
}

/// A collection section's heading, with what `*` keeps it to and the sort O
/// left it in, and its filter box's hint.
fn section_heading(app: &App, section: sidebar::Section) -> (String, &'static str) {
    let kept = app.sieved.contains(&section);
    let (heading, hint) = match section {
        sidebar::Section::Playlists if kept => ("Playlists · smart only", "Filter playlists"),
        sidebar::Section::Albums if kept => ("Albums · favourites only", "Filter albums"),
        sidebar::Section::Profiles if kept => ("Profiles · favourites only", "Filter profiles"),
        sidebar::Section::Playlists => ("Playlists", "Filter playlists"),
        sidebar::Section::Albums => ("Albums", "Filter albums"),
        sidebar::Section::Radio => ("Radio", "Filter stations"),
        sidebar::Section::Releases => ("New releases", "Filter releases"),
        _ => ("Profiles", "Filter profiles"),
    };
    let sorted = app.section_sort(section).map(|sorting| {
        let column = match sorting.column {
            CardColumn::Name => "by name",
            CardColumn::Artists => "by artist",
            CardColumn::Owner => "by owner",
            CardColumn::Year => "by year",
            CardColumn::Added => "by date added",
            CardColumn::Liked => "by date liked",
            CardColumn::Modified => "by last change",
            CardColumn::Tracks => "by number of tracks",
            // No order has no way round.
            CardColumn::Random => return " · at random".to_owned(),
        };
        let way = match sorting.order {
            Order::Ascending => '▲',
            Order::Descending => '▼',
        };
        format!(" · {column} {way}")
    });
    (heading.to_owned() + &sorted.unwrap_or_default(), hint)
}

/// The Albums or Playlists view as a list: the rows every track list
/// draws, a record to a row, under the view's own heading and filter box.
/// `kept` is what the filter left of them.
fn draw_records(
    frame: &mut ratatui::Frame,
    app: &App,
    section: sidebar::Section,
    area: ratatui::layout::Rect,
    kept: &[grid::Item],
    art: &mut Option<artwork::Artwork>,
) {
    let state = app.grid_state(section);
    let rows: Vec<_> = kept.iter().map(grid::Item::row).collect();
    let (heading, hint) = section_heading(app, section);
    let (labels, liked): (_, &std::collections::HashSet<String>) = match section {
        sidebar::Section::Albums => (
            tracklist::Labels {
                artist: "ARTIST",
                album: "YEAR",
            },
            &app.favourites.albums,
        ),
        _ => (
            tracklist::Labels {
                artist: "BY",
                album: "TRACKS",
            },
            &app.favourites.playlists,
        ),
    };
    let favourites = rows
        .iter()
        .filter(|r| liked.contains(r.id.as_str()))
        .map(|r| r.id.clone())
        .collect();
    let area = scrollbar::reserve(area);
    let top = inputbox::render_headed(
        frame,
        area,
        &app.palette,
        &heading,
        hint,
        &state.filter,
        app.filtering,
    );
    let body = ratatui::layout::Rect {
        y: area.y + top,
        height: area.height.saturating_sub(top),
        ..area
    };
    let list_state = tracklist::TrackListState {
        selected: state.selected,
        offset: state.offset,
        ..Default::default()
    };
    let shown: Vec<&crate::domain::Track> = rows.iter().collect();
    tracklist::render(
        frame,
        body,
        &app.palette,
        tracklist::TrackList {
            labels,
            tracks: &shown,
            state: &list_state,
            focused: MAIN_FOCUSED,
            playing: None,
            tier: app.now_playing.tier,
            banner: None,
            chrome: tracklist::Chrome::Bare,
            filtering: app.filtering,
            favourites: &favourites,
        },
        cover_drawer(art),
    );
}

fn draw_tracks(frame: &mut ratatui::Frame, app: &mut App, area: ratatui::layout::Rect) {
    app.tracklist.arrival = app.arrival();
    let target = app.open.as_ref().and_then(|o| o.target.as_ref());
    app.tracklist.mixes = !matches!(target, Some(Collection::ArtistTracks(_)));
    app.tracklist.empty = app.tracks.is_empty();
    // The section alone says how far its reading has got: a view opened over
    // it is drawn here too, and an expired session took its tracks away.
    if app.tracklist.empty && app.open.is_none() && app.session.is_some() {
        let section = sidebar::Section::Tracks;
        let lines = empty_notice(app, section, app.readings.get(&section));
        let top = tracklist::header_rows_of(None, tracklist::Chrome::Full);
        notice(frame, area, top, &app.palette, lines);
    }
    let visible = tracklist::visible(&app.tracks, &app.tracklist, &app.favourites.tracks);
    let rooms = app.list_rooms();
    (app.tracklist).settle_under(visible.len(), rooms, app.filtering);
    let mut art = app.artwork.take();
    tracklist::render(
        frame,
        area,
        &app.palette,
        tracklist::TrackList {
            labels: tracklist::Labels::TRACKS,
            filtering: app.filtering,
            favourites: &app.favourites.tracks,
            chrome: tracklist::Chrome::Full,
            tracks: &visible,
            state: &app.tracklist,
            focused: MAIN_FOCUSED,
            playing: app.now_playing.track.as_ref().map(|t| t.id.clone()),
            tier: app.now_playing.tier,
            banner: app.open.as_ref().map(|o| tracklist::Banner {
                title: &o.title,
                subtitle: &o.subtitle,
                detail: &o.detail,
                cover: o.cover.as_deref(),
                round: o.round_cover,
                liked: app.open_favourable().is_some_and(|w| app.is_favourite(&w)),
            }),
        },
        cover_drawer(&mut art),
    );
    app.artwork = art;
}

/// The queue and the history take the pane, as the artist page does,
/// and draw the list the Tracks section draws: a row here is a row like
/// any other, and the keys act on it. They were modals with a list of
/// their own, and a modal that closed on any key was one no key could
/// act in.
fn draw_list(
    frame: &mut ratatui::Frame,
    app: &mut App,
    showing: Showing,
    area: ratatui::layout::Rect,
) {
    let marks = queueview::Marks {
        favourites: &app.favourites.tracks,
        playing: app.now_playing.track.as_ref().map(|t| &t.id),
        tier: app.now_playing.tier,
    };
    let entries = app.queue.entries();
    // The heading says whether the queue has an end: what follows the
    // last row is either silence or more of the same, and the list
    // itself cannot show which.
    let queue_heading = match app.config.playback.autoplay {
        _ if app.nothing_follows().is_some() => "Queue",
        true => "Queue · autoplay on",
        false => "Queue · autoplay off",
    };
    // A song smart shuffle mixed in says so before its title, as on the
    // bar: the row is drawn from a copy that carries the star.
    let starred = |(row, (track, _)): (usize, &(&crate::domain::Track, _))| {
        let starred = || crate::domain::Track {
            title: format!("{} {}", super::icons::recommended(), track.title),
            ..(*track).clone()
        };
        app.queue.recommended_at(row).then(starred)
    };
    let starred: Vec<Option<crate::domain::Track>> = match showing == Showing::Queue {
        true => entries.iter().enumerate().map(starred).collect(),
        false => Vec::new(),
    };
    let (heading, tracks, state): (&str, Vec<&crate::domain::Track>, _) =
        if showing == Showing::Queue {
            (
                queue_heading,
                (entries.iter().zip(&starred))
                    .map(|((track, _), starred)| starred.as_ref().unwrap_or(track))
                    .collect(),
                &app.queue_list,
            )
        } else {
            ("History", app.queue.history().collect(), &app.history_list)
        };
    let mut art = app.artwork.take();
    queueview::render(
        frame,
        area,
        &app.palette,
        heading,
        &tracks,
        state,
        marks,
        cover_drawer(&mut art),
    );
    app.artwork = art;
}

fn draw_zen(frame: &mut ratatui::Frame, app: &mut App, mut area: ratatui::layout::Rect) {
    let track = app.now_playing.track.as_ref();
    let liked = track.is_some_and(|t| app.favourites.tracks.contains(&t.id));
    if let Some(track) = track.filter(|_| app.lyrics.open) {
        let (beside, words, alignment) = zenview::with_words(area);
        let at = app.now_playing.position;
        lyricsview::render_bare(
            frame,
            words,
            alignment,
            &app.palette,
            &app.keymap,
            &mut app.lyrics,
            track,
            at,
            app.config.lyrics.reading(),
        );
        area = beside;
    }
    let mut art = app.artwork.take();
    zenview::render(
        frame,
        area,
        &app.palette,
        app.now_playing.track.as_ref(),
        liked,
        |frame, area, url, shape| {
            art.as_mut()
                .is_some_and(|a| a.render_largest(frame, area, url, shape))
        },
    );
    app.artwork = art;
}

fn draw_bar(
    frame: &mut ratatui::Frame,
    app: &mut App,
    showing: Showing,
    area: ratatui::layout::Rect,
) {
    // Straight from the queue, so the bar cannot disagree with what
    // actually plays next.
    let modes = nowplaying::Modes {
        shuffled: app.queue.shuffled(),
        smart: app.shuffles_smartly(),
        recommended: app.plays_recommended(),
        repeat: app.queue.repeat,
        sleep: app.sleep_mark(),
        muted: app.muted,
        // Only while something plays: a paused track's last frame
        // frozen under the badge read as the music still going.
        spectrum: match (&app.spectrum, app.now_playing.playing) {
            (Some(bands), true) => bands.levels(),
            _ => Vec::new(),
        },
    };
    if showing == Showing::Zen {
        nowplaying::render_transport_only(frame, area, &app.palette, &app.now_playing, modes);
    } else {
        let mut art = app.artwork.take();
        nowplaying::render_with_cover(
            frame,
            area,
            &app.palette,
            &app.now_playing,
            modes,
            // Whole: its box is not cut by an edge, but a narrow window can
            // leave it a part of a column short of a square.
            |frame, area, url, shape| {
                art.as_mut()
                    .is_some_and(|a| a.render_cut(frame, area, url, shape, area.into()))
            },
        );
        app.artwork = art;
    }
}

/// What `app` has to say, and where on the main pane it is said.
fn status_box(
    app: &App,
    main: ratatui::layout::Rect,
) -> Option<(ratatui::layout::Rect, Paragraph<'static>)> {
    use ratatui::widgets::{Block, Padding, Wrap};

    let said = waiting::animated(app.status.as_deref()?).into_owned();
    let said = ratatui::text::Text::from(said);
    // Tucked into the top right rather than laid across the whole line.
    // Taking the line meant covering the heading that lives there: drawn
    // over it the two read as one garbled line, and clearing it first hid
    // the heading for as long as the message stood. One too long for the
    // line does take it, and those under it, for the seconds it is up: a
    // link, the key that undoes or what to do about an error is what it
    // ends with.
    let width = (said.width() + 2).min(main.width.into()) as u16;
    let said = Paragraph::new(said)
        .style(app.palette.notice())
        .wrap(Wrap { trim: true })
        .block(Block::new().padding(Padding::horizontal(1)));
    // Of the columns within the padding, which it would count in.
    let rows = said.line_count(width.saturating_sub(2));
    let at = ratatui::layout::Rect {
        x: main.right() - width,
        width,
        height: rows.min(main.height.into()) as u16,
        ..main
    };
    Some((at, said))
}

/// What opens over the page, each over those whose keys it takes first:
/// the panes, the question about Widevine, then the boxes.
fn draw_overlays(frame: &mut ratatui::Frame, app: &mut App, main: ratatui::layout::Rect) {
    draw_panes(frame, app, main);
    if app.cdm.shown() {
        mouse::cover(frame.area());
        drmview::render(frame, frame.area(), &app.palette, &mut app.cdm);
    }
    // Tags read late come up over the list of playlists, which has covers.
    if app.prompt.is_some() {
        draw_layers(frame, app, draw_prompt, draw_boxes);
    } else {
        draw_boxes(frame, app);
    }
}

/// The sign-in, the lyrics, the comments and the help.
fn draw_panes(frame: &mut ratatui::Frame, app: &mut App, main: ratatui::layout::Rect) {
    let palette = app.palette;
    // Not under the question about a release, which stands in its place.
    if app.session.is_none() && app.release_asked_about().is_none() {
        mouse::cover(frame.area());
        login::render(
            frame,
            frame.area(),
            &app.login,
            app.service_name(),
            app.guest_allowed(),
        );
    }

    // The lyrics and the comments: centred on the whole terminal's width,
    // not the main pane's, but above the now-playing bar so the progress
    // stays in sight.
    let across = ratatui::layout::Rect {
        x: frame.area().x,
        width: frame.area().width,
        ..main
    };
    if app.lyrics.open && !app.words_within_zen() {
        mouse::cover(across);
        lyricsview::render(
            frame,
            across,
            &palette,
            &app.keymap,
            &mut app.lyrics,
            app.now_playing.track.as_ref(),
            app.now_playing.position,
            app.config.lyrics.reading(),
        );
    }

    if app.comments.open {
        mouse::cover(across);
        commentsview::render(
            frame,
            across,
            &palette,
            &app.keymap,
            &mut app.comments,
            crate::catalogue::unix_now(),
        );
    }

    if app.showing_help {
        mouse::cover(frame.area());
        app.help_scroll = help::render(
            frame,
            frame.area(),
            &palette,
            &app.keymap,
            app.help_scroll,
            &app.help_search,
        );
    }
}

/// The prompts, the list of playlists among them.
fn draw_prompt(frame: &mut ratatui::Frame, app: &mut App) {
    let palette = app.palette;
    if let Some(prompt) = &app.prompt {
        mouse::cover(frame.area());
        let takers = app.playlists_taking_tracks();
        let mut art = app.artwork.take();
        playlistedit::render(frame, frame.area(), &palette, prompt, &takers, art.as_mut());
        app.artwork = art;
    }
}

/// The pickers and the forms.
fn draw_boxes(frame: &mut ratatui::Frame, app: &mut App) {
    let palette = app.palette;
    if let Some(pick) = &app.artist_pick {
        mouse::cover(frame.area());
        artistpick::render(frame, frame.area(), &palette, pick);
    }
    if let Some(pick) = &app.library_pick {
        mouse::cover(frame.area());
        super::librarypick::render(frame, frame.area(), &palette, pick);
    }
    if let Some(pick) = &app.channel_pick {
        mouse::cover(frame.area());
        super::channelpick::render(frame, frame.area(), &palette, pick);
    }
    if let Some(edit) = &app.setting_edit {
        mouse::cover(frame.area());
        settings::render_edit(frame, frame.area(), &palette, edit);
    }
    if let Some(open) = &app.session_box {
        mouse::cover(frame.area());
        super::sessionview::render(
            frame,
            frame.area(),
            &palette,
            open,
            &app.listening,
            &app.keymap.named("x"),
        );
    }
    // Over the boxes, as it takes the keys first.
    if let Some(form) = &app.tag_form {
        mouse::cover(frame.area());
        super::form::render(frame, frame.area(), &palette, form);
    }
    if let Some(form) = &app.station_form {
        mouse::cover(frame.area());
        super::form::render(frame, frame.area(), &palette, form);
    }
    if let Some(form) = &app.smart_form {
        mouse::cover(frame.area());
        super::smartedit::render(frame, frame.area(), &palette, form);
    }
}
