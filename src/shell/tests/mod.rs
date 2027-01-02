use super::*;

mod account;
mod artist;
mod bestmatch;
mod cardsorting;
mod collections;
mod compacthead;
mod deletion;
mod discord;
mod draw;
mod favouritesonly;
mod folders;
mod keys;
mod misc;
mod mouse;
mod navigation;
mod picks;
mod playback;
mod playlistfiles;
mod search;
mod session;
mod share;
mod song;
mod sorting;
mod tags;
mod zen;

use crossterm::event::KeyModifiers;

/// Draw `app` and check the pane stopped where the bar begins.
///
/// The bar is drawn last and would cover anything that overran, so the
/// pane is rendered on its own into a buffer the height of the whole
/// frame: whatever appears on the bar's rows got there from above.
#[track_caller]
fn assert_clear_of_the_bar(app: &mut App, height: u16, what: &str) {
    let width = 100u16;
    let regions = layout::split(ratatui::layout::Rect::new(0, 0, width, height));
    let bar_top = regions.now_playing.y;

    // Twice: once as the app draws it, once with the views emptied so
    // only the bar paints. Anything on the bar's rows in the first that
    // is not there in the second came from a view above it.
    let render = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal.backend().buffer().clone()
    };
    let full = render(app);

    let mut bare = App {
        session: app.session.clone(),
        now_playing: app.now_playing.clone(),
        palette: app.palette,
        ..App::default()
    };
    let bar_only = render(&mut bare);

    for y in bar_top..height {
        for x in 0..width {
            let a = &full[(x, y)];
            let b = &bar_only[(x, y)];
            assert!(
                a.symbol() == b.symbol(),
                "{what} at height {height}: ({x},{y}) is inside the \
                 now-playing bar and shows {:?}, where the bar alone \
                 draws {:?}\n{}",
                a.symbol(),
                b.symbol(),
                geometry::text(&full)
            );
        }
    }
}

/// Draw `app` and check the player bar shows shuffle and repeat as on.
#[track_caller]
fn assert_shuffle_and_repeat_lit(app: &mut App, when: &str) {
    let buf = geometry::draw(100, 30, |f, _, _| draw(f, app));
    for button in [icons::shuffle(), icons::repeat()] {
        let at = geometry::find(&buf, button).expect("the button");
        let lit = buf[(at.start, at.row)].fg;
        let text = geometry::text(&buf);
        assert_eq!(lit, app.palette.accent, "{button} {when}:\n{text}");
    }
}

/// The account of `token` on the service of this id, switched on.
pub(super) fn linked_with(id: &str, token: &str) -> crate::scrobble::Linked {
    let mut services = scrobbling::services().into_iter();
    crate::scrobble::Linked {
        service: services.find(|s| s.id() == id).expect("a service"),
        account: scrobbling::Account {
            session: token.into(),
            ..Default::default()
        },
        enabled: true,
    }
}

/// A server provider that holds a sign-in to `at`, as sonora keeps one.
pub(super) struct HeldSignIn {
    pub(super) at: &'static str,
}

/// The server keeps lyrics of its own, as a Jellyfin server does.
impl crate::catalogue::Provider for HeldSignIn {
    fn own_lyrics(&self) -> Option<std::sync::Arc<dyn music::LyricsProvider>> {
        Some(std::sync::Arc::new(ServerLyrics))
    }
}

/// The lyrics a server keeps, which know no track.
pub(super) struct ServerLyrics;

#[async_trait::async_trait]
impl music::LyricsProvider for ServerLyrics {
    fn name(&self) -> &'static str {
        "Server"
    }
    async fn search(&self, _: &music::LyricsQuery) -> anyhow::Result<Vec<music::LyricsHit>> {
        Ok(Vec::new())
    }
}

#[async_trait::async_trait]
impl music::MusicProvider for HeldSignIn {
    fn name(&self) -> &'static str {
        "Jellyfin"
    }
    fn slug(&self) -> &'static str {
        "jellyfin"
    }
    fn sign_in_options(&self) -> Vec<music::SignIn> {
        vec![music::SignIn::Credentials {
            server: String::new(),
            username: String::new(),
            password: String::new(),
            name: None,
        }]
    }
    fn stored(&self) -> bool {
        true
    }
    fn connection(&self) -> Option<music::Connection> {
        Some(music::Connection {
            server: self.at.into(),
            username: "colin".into(),
            name: None,
        })
    }
    async fn restore(&self) -> anyhow::Result<Option<music::ProviderSession>> {
        Ok(None)
    }
    /// Refuses, saying who it was asked to sign in as, for a test to read.
    async fn sign_in(
        &self,
        method: music::SignIn,
        _: music::PromptSink,
        _: music::InputSource,
    ) -> anyhow::Result<music::ProviderSession> {
        match method {
            music::SignIn::Credentials {
                username, password, ..
            } => anyhow::bail!("asked as {username:?} with {} password", password.len()),
            _ => anyhow::bail!("not in a test"),
        }
    }
    fn sign_out(&self) {}
    fn choose_libraries(&self, libraries: Vec<music::Library>) -> anyhow::Result<()> {
        match libraries.iter().any(|l| l.id < 0) {
            true => anyhow::bail!("no such library"),
            false => Ok(()),
        }
    }
    fn identities(&self) -> Vec<music::Identity> {
        channels()
    }
    fn choose_identity(&self, id: &str) -> anyhow::Result<()> {
        match channels().iter().any(|c| c.account.id == id) {
            true => Ok(()),
            false => anyhow::bail!("no such channel"),
        }
    }
}

/// The channels of a sign-in that reaches three, the second in use.
pub(super) fn channels() -> Vec<music::Identity> {
    let channel = |id: &str, name: &str, detail: Option<&str>, active| music::Identity {
        account: music::AccountChoice {
            id: id.into(),
            name: name.into(),
            detail: detail.map(str::to_owned),
        },
        active,
    };
    vec![
        channel("0", "Jo", Some("jo@mail.test"), false),
        channel("0:p1", "Jo's Band", None, true),
        channel("1", "Jo", Some("jo@work.test"), false),
    ]
}

/// The engine's positions from `from` to `to` seconds, one a second, as
/// the track playing is heard through them.
fn hear(app: &mut App, from: u64, to: u64) {
    for at in from..=to {
        let at = std::time::Duration::from_secs(at);
        app.update(Action::Playback(crate::playback::PlaybackEvent::Position(
            at,
        )));
    }
}

fn signed_in(section: sidebar::Section) -> App {
    let mut app = App {
        session: Some(sample_session()),
        ..App::default()
    };
    // Radio is listed where the service keeps stations: here, where a
    // test asks for it.
    app.sidebar.set_offered(&[section]);
    app.sidebar.select(section);
    // A size the renderer would have measured; the movement keys need it.
    app.last_main_width = 120;
    app.last_main_height = 40;
    app
}

fn key(app: &mut App, code: KeyCode) -> Option<Action> {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Press a key and carry out what it asks for, as the event loop does.
fn press(app: &mut App, code: KeyCode) {
    if let Some(action) = key(app, code) {
        app.update(action);
    }
}

/// Press a key and carry out what it leads to, down to the last action.
fn press_through(app: &mut App, code: KeyCode) {
    let mut next = key(app, code);
    while let Some(action) = next {
        next = app.update(action);
    }
}

/// `j` or `k` as far as the row of `setting`.
fn go_to_setting(app: &mut App, setting: settings::Setting) {
    let row = settings::Setting::ALL.iter().position(|s| *s == setting);
    let row = row.expect("a row of Settings");
    while app.settings.selected < row {
        press(app, KeyCode::Char('j'));
    }
    while app.settings.selected > row {
        press(app, KeyCode::Char('k'));
    }
}

/// `text` typed on the row of `setting` in place of what it held.
fn retype(app: &mut App, setting: settings::Setting, text: &str) {
    go_to_setting(app, setting);
    press(app, KeyCode::Enter);
    while (app.setting_edit.as_ref()).is_some_and(|edit| !edit.typed.is_empty()) {
        press(app, KeyCode::Backspace);
    }
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
    press_through(app, KeyCode::Enter);
}

/// The row of Settings called `label`, as drawn.
fn setting_drawn(app: &mut App, label: &str) -> String {
    let screen = drawn(app);
    let row = screen.lines().find(|line| line.contains(label));
    row.unwrap_or_default().to_owned()
}

/// `app` with the keys `binds` gives its actions, all of them read: what is
/// said of them is at most that another action has none now.
fn bound(mut app: App, binds: &[(&str, &str)]) -> App {
    let binds = binds.iter().map(|(a, k)| (a.to_string(), k.to_string()));
    let (keymap, problems) = crate::shell::keymap::Keymap::from_config(&binds.collect());
    let read = problems.iter().all(|p| p.ends_with("has none now"));
    assert!(read, "{problems:?}");
    app.keymap = keymap;
    app
}

fn drawn(app: &mut App) -> String {
    drawn_at(app, 100)
}

fn drawn_at(app: &mut App, width: u16) -> String {
    drawn_sized(app, width, 30)
}

/// The screen at a `height` that shows more of a page than two of its rows.
fn drawn_sized(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    geometry::text(terminal.backend().buffer())
}

/// The artists a track or an album is credited to, each with a page:
/// `(id, name)`.
fn credits(artists: &[(&str, &str)]) -> Vec<crate::domain::Credit> {
    artists
        .iter()
        .map(|(id, name)| crate::domain::Credit {
            id: (*id).into(),
            name: (*name).into(),
        })
        .collect()
}

fn with_albums(n: u64) -> App {
    let mut app = signed_in(sidebar::Section::Albums);
    app.albums = (0..n)
        .map(|i| crate::library::Album {
            id: (i + 1).to_string(),
            title: format!("Album {i}"),
            artist: format!("Artist {i}"),
            artists: Vec::new(),
            year: Some("2026".into()),
            cover: None,
            track_count: 10,
            explicit: false,
            released: None,
            added: None,
        })
        .collect();
    app
}

fn some_tracks(titles: &[&str]) -> Vec<crate::domain::Track> {
    titles
        .iter()
        .map(|t| crate::domain::Track::sample(t, "An Artist", std::time::Duration::from_secs(100)))
        .collect()
}

/// Tracks from three albums: two added on a day and counted, two plain.
fn counted_tracks() -> Vec<crate::domain::Track> {
    let mut tracks = some_tracks(&["Counted one", "Counted two", "Plain one", "Plain two"]);
    for (i, t) in tracks.iter_mut().enumerate() {
        t.id = crate::domain::TrackId::from(i as u64 + 1);
        t.album = format!("Album {}", i % 3);
        if i < 2 {
            (t.added, t.plays) = (Some("2020-01-01".into()), Some(10 + i as u64));
        }
    }
    tracks
}

/// The list drawn `width` wide, then walked by O from its own order: for
/// ADDED and for PLAYS, whether the header showed it and whether O
/// stopped on it.
fn drawn_and_walked(
    app: &mut App,
    width: u16,
    sort: fn(&App) -> Option<tracklist::Column>,
) -> [(bool, bool); 2] {
    let backend = ratatui::backend::TestBackend::new(width, 60);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    let shown = geometry::text(terminal.backend().buffer());
    let mut walked = Vec::new();
    key(app, KeyCode::Char('O'));
    while let Some(column) = sort(app) {
        walked.push(column);
        key(app, KeyCode::Char('O'));
    }
    let both = |header: &str, column| (shown.contains(header), walked.contains(&column));
    [
        both("ADDED", tracklist::Column::Added),
        both("PLAYS", tracklist::Column::Plays),
    ]
}

fn some_results() -> crate::search::Results {
    crate::search::Results {
        query: "daft punk".into(),
        tracks: (0..6)
            .map(|i| {
                crate::domain::Track::sample(
                    &format!("Track {i}"),
                    "Daft Punk",
                    std::time::Duration::from_secs(200),
                )
            })
            .collect(),
        // Enough of each kind to move within: a section holding one
        // card cannot move, so a shared selection would look correct.
        albums: (0..8)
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
        artists: (0..8)
            .map(|i| crate::library::Artist {
                id: (i).to_string(),
                name: format!("Artist {i}"),
                picture: None,
                added: None,
            })
            .collect(),
        playlists: (0..8)
            .map(|i| crate::library::Playlist {
                uuid: format!("u{i}"),
                title: format!("Playlist {i}"),
                track_count: 10,
                duration: None,
                creator: "TIDAL".into(),
                owner: None,
                cover: None,
                cover_origin: music::CoverOrigin::Unknown,
                owned: false,
                takes_tracks: false,
                smart: false,
                public: Some(true),
                modified: None,
            })
            .collect(),
        stations: Vec::new(),
        best: None,
    }
}

/// A search for `query` over whatever `app` shows: sent, and nothing of it
/// in yet.
fn send_search(app: &mut App, query: &str) {
    press(app, KeyCode::Char('s'));
    for c in query.chars() {
        press(app, KeyCode::Char(c));
    }
    press(app, KeyCode::Enter);
}

/// The search that found `results`, opened over whatever `app` shows: its
/// box left, on the tab `tab`.
fn search_over(app: &mut App, results: crate::search::Results, tab: searchview::Tab) {
    send_search(app, &results.query);
    app.update(Action::SearchLoaded(Box::new(results)));
    for _ in searchview::Tab::ALL.iter().take_while(|t| **t != tab) {
        press(app, KeyCode::Tab);
    }
    assert_eq!(app.showing(), Showing::Search(tab));
}

/// `j` until the cursor is in `section` of a search's Top results.
fn down_to(app: &mut App, section: searchview::TopSection) {
    for _ in 0..20 {
        if app.search.as_ref().is_some_and(|s| s.top == section) {
            return;
        }
        press(app, KeyCode::Char('j'));
    }
    panic!("{section:?} is never reached");
}

/// A card for the track `id`, named as the card is.
fn track_card(title: &str, subtitle: &str, id: &str) -> carousel::Card {
    let track = crate::domain::Track {
        id: crate::domain::TrackId::from(id),
        ..crate::domain::Track::sample(title, subtitle, std::time::Duration::ZERO)
    };
    carousel::Card {
        target: Some(carousel::Target::Track(Box::new(track))),
        ..carousel::Card::new(title, subtitle)
    }
}

fn home_with_a_track_row() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "New Tracks".into(),
        cards: (0..6)
            .map(|i| track_card(&format!("Track {i}"), "", &i.to_string()))
            .collect(),
        state: carousel::CarouselState::default(),
        stations: false,
    }];
    app
}

fn home_with_a_carousel_row() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "New Albums".into(),
        cards: (0..3)
            .map(|i| carousel::Card {
                title: format!("Album {i}"),
                target: Some(carousel::Target::Album(i.to_string())),
                ..Default::default()
            })
            .collect(),
        state: carousel::CarouselState::default(),
        stations: false,
    }];
    app
}

/// A home page of one row with more cards than a pane shows across.
fn home_with_a_long_row() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.home.rows = vec![home::Row {
        more: None,
        kind: crate::browse::RowKind::Carousel,
        heading: "New releases".into(),
        cards: (0..12)
            .map(|i| carousel::Card::new(format!("Release {i}"), "An Artist"))
            .collect(),
        state: carousel::CarouselState::default(),
        stations: false,
    }];
    app.last_main_width = 100;
    app.last_main_height = 40;
    app
}

fn explore_rows() -> crate::browse::Home {
    crate::browse::Home {
        rows: vec![crate::browse::HomeRow {
            kind: crate::browse::RowKind::Carousel,
            heading: "Genres".into(),
            cards: vec![carousel::Card::new("Rock", "")],
            more: None,
            own_played: false,
            stations: false,
        }],
    }
}

fn an_artist_page() -> crate::library::ArtistPage {
    crate::library::ArtistPage {
        name: "Daft Punk".into(),
        picture: None,
        top_tracks: some_tracks(&["One More Time", "Aerodynamic"]),
        more_tracks: true,
        albums: (0..3)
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
        similar: (0..2)
            .map(|i| crate::library::Artist {
                id: (100 + i).to_string(),
                name: format!("Similar {i}"),
                picture: None,
                added: None,
            })
            .collect(),
        ..Default::default()
    }
}

/// The request the open view waits on: what a reply names to be taken.
fn open_request(app: &App) -> RequestId {
    app.open.as_ref().expect("something is open").request
}

/// `prompt` from the sign-in under way, as the loop sends it; one is
/// started for it when none is.
fn prompted(app: &mut App, prompt: music::SignInPrompt) -> Option<Action> {
    let sign_in = app.signing_in.unwrap_or_else(|| app.start_signing_in());
    app.update(Action::LoginPrompt { sign_in, prompt })
}

/// An artist's page open, the service having written about the artist.
fn with_a_bio_to_open() -> App {
    let mut app = with_artist_open();
    if let Some(page) = app.artist.page.as_mut() {
        page.bio = Some("Two words.".into());
    }
    app
}

fn with_artist_open() -> App {
    let mut app = signed_in(sidebar::Section::Profiles);
    app.open = Some(OpenCollection {
        title: "Daft Punk".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Profiles,
        request: RequestId::default(),
        target: None,
        owner: None,
        people: None,
    });
    app.update(Action::ArtistLoaded {
        request: open_request(&app),
        page: Box::new(an_artist_page()),
    });
    app.last_main_width = 100;
    app.last_main_height = 40;
    app
}

/// A signed-in TIDAL session on no token, asking nothing of the
/// network until a fetch is awaited.
fn sample_session() -> std::sync::Arc<crate::catalogue::Session> {
    crate::catalogue::Session::sample()
}

fn owned_playlist(uuid: &str, title: &str, owned: bool) -> crate::library::Playlist {
    let mut p = crate::library::Playlist::sample(title, 3);
    p.uuid = uuid.into();
    p.owned = owned;
    p.takes_tracks = owned;
    p
}

/// The word that the playlist `uuid` was deleted, as the loop sends it.
fn playlist_deleted(uuid: &str) -> Action {
    Action::PlaylistEdited {
        message: "playlist deleted".into(),
        uuid: uuid.into(),
        deleted: true,
        count_delta: 0,
    }
}

fn with_open_playlist(app: &mut App, uuid: &str) {
    app.open = Some(OpenCollection {
        title: "Road".into(),
        subtitle: String::new(),
        detail: String::new(),
        cover: None,
        round_cover: false,
        came_from: sidebar::Section::Playlists,
        request: RequestId::default(),
        target: Some(Collection::Playlist(uuid.into())),
        owner: None,
        people: None,
    });
    // As `open_view` leaves them: the pane's tracks are the playlist's.
    app.section_tracks = Some(Vec::new());
}

/// The reply to `A`: track `id` is a favourite now, or no longer.
fn hearted(id: crate::domain::TrackId, favourite: bool) -> Action {
    let mut track = crate::domain::Track::sample("Song", "Someone", std::time::Duration::ZERO);
    track.id = id;
    Action::FavouriteChanged {
        track: Box::new(track),
        favourite,
    }
}
