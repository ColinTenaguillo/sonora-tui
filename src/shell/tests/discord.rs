//! What the shell tells Discord: the status the listener's friends see.

use super::*;
use crate::presence::{Found, Presence, Search};

/// A server of the listener's own signs its cover addresses with the
/// account's sign-in.
const SIGNED: &str = "https://nd.test/rest/getCoverArt?u=me&t=token&s=salt&id=al-1";
const FOUND: &str = "https://cdn-images.dzcdn.net/images/cover/kind-of-blue/1000x1000.jpg";

/// Signed in to `session`, playing So What, with Discord listening.
fn playing(
    session: std::sync::Arc<crate::catalogue::Session>,
    id: &str,
    cover: &str,
) -> (App, std::sync::mpsc::Receiver<Presence>) {
    let mut app = App {
        session: Some(session),
        ..App::default()
    };
    let (told, presence) = std::sync::mpsc::channel();
    app.presence = Some(told);
    let mut track =
        crate::domain::Track::sample("So What", "Miles Davis", Duration::from_secs(545));
    track.id = id.into();
    track.album = "Kind of Blue".into();
    track.cover = Some(cover.into());
    app.now_playing.track = Some(track);
    app.now_playing.playing = true;
    (app, presence)
}

fn public() -> std::sync::Arc<crate::catalogue::Session> {
    crate::catalogue::Session::sample_public(music::features::ServiceIds::Page)
}

/// The cover the last word to Discord showed.
fn cover(presence: &std::sync::mpsc::Receiver<Presence>) -> Option<String> {
    match presence.try_iter().last() {
        Some(Presence::On(status)) => status.image,
        other => panic!("{other:?}"),
    }
}

/// The search for a cover Discord was told without, answered `with`.
fn answered(app: &mut App, search: Search, with: Result<Option<&str>, &str>) {
    let cover = with.map(|found| found.map(Into::into)).map_err(Into::into);
    let found = Found {
        query: search.query,
        cover,
    };
    app.update(Action::CoverFound(found));
}

#[test]
fn a_cover_no_one_else_may_fetch_is_looked_up_by_name_and_shown_once_found() {
    let (mut app, presence) = playing(sample_session(), "t-1", SIGNED);
    let search = app.tell_presence().cover.expect("looked up");
    assert_eq!(cover(&presence), None, "never the signed address");
    // Told again while the search runs, it is not started twice.
    app.presence_shown = None;
    assert!(app.tell_presence().cover.is_none());
    answered(&mut app, search, Ok(Some(FOUND)));
    assert!(app.tell_presence().cover.is_none(), "found once for good");
    assert_eq!(cover(&presence).as_deref(), Some(FOUND));
}

#[test]
fn a_song_of_a_servers_history_shows_discord_no_cover_of_its_own() {
    // Queued again from the history, once signed in to a public service.
    let (mut app, presence) = playing(public(), "t-1", SIGNED);
    if let Some(track) = app.now_playing.track.as_mut() {
        track.private_art = true;
    }
    let search = app.tell_presence().cover;
    assert_eq!(cover(&presence), None, "never the signed address");
    assert!(search.is_some(), "looked up by name instead");
}

#[test]
fn a_cover_anyone_may_fetch_is_the_services_own_where_discord_takes_it() {
    let open = "https://i.scdn.co/image/ab67616d0000b273";
    let (mut app, presence) = playing(public(), "t-1", open);
    assert!(app.tell_presence().cover.is_none(), "nothing to look up");
    assert_eq!(cover(&presence).as_deref(), Some(open));
    // Discord fetches https alone, and refuses an address past 300 units:
    // the cover is looked up instead.
    let longest = format!("https://i.example/{}", "a".repeat(282));
    let (mut app, presence) = playing(public(), "t-1", &longest);
    assert!(app.tell_presence().cover.is_none());
    assert_eq!(cover(&presence), Some(longest.clone()));
    for unshown in ["http://i.example/c.jpg".to_owned(), format!("{longest}a")] {
        let (mut app, presence) = playing(public(), "t-1", &unshown);
        assert!(app.tell_presence().cover.is_some(), "{unshown}");
        assert_eq!(cover(&presence), None);
    }
}

#[test]
fn a_files_cover_is_looked_up_by_its_tags_unless_the_config_keeps_them_home() {
    let file = "local:/music/Kind of Blue/01 So What.flac";
    let (mut app, presence) = playing(public(), file, "file:///music/Kind of Blue/cover.jpg");
    assert!(app.tell_presence().cover.is_some());
    assert_eq!(cover(&presence), None);
    let (mut app, presence) = playing(public(), file, "file:///music/Kind of Blue/cover.jpg");
    app.config.discord.local_artwork = false;
    assert!(app.tell_presence().cover.is_none(), "its tags stay home");
    assert_eq!(cover(&presence), None);
}

#[test]
fn a_file_whose_tags_name_its_musicbrainz_release_has_that_releases_cover_asked_for() {
    let file = "local:/music/Kind of Blue/01 So What.flac";
    let asked = |release: &str| {
        let (mut app, _presence) = playing(public(), file, "file:///music/Kind of Blue/cover.jpg");
        let track = app.now_playing.track.as_mut().expect("playing");
        track.musicbrainz.release = release.into();
        app.tell_presence().cover.expect("looked up").query
    };
    // What the search asks of a file tagged so: the release by its id
    // before any by name.
    let mut tagged = music::Track {
        name: "So What".into(),
        artists: "Miles Davis".into(),
        album: "Kind of Blue".into(),
        ..Default::default()
    };
    tagged
        .meta
        .edit(|meta| meta.musicbrainz.release = "r-1".into());
    assert_eq!(
        Some(asked("r-1")),
        ::artwork::ArtworkQuery::for_track(&tagged)
    );
    assert_ne!(asked("r-1"), asked(""), "by name alone without");
    assert_ne!(asked("r-1"), asked("r-2"), "each edition has its own");
}

#[test]
fn a_search_that_failed_or_found_nothing_is_not_made_again_for_that_cover() {
    for answer in [Err("Deezer cannot be reached"), Ok(None)] {
        let (mut app, presence) = playing(sample_session(), "t-1", SIGNED);
        let search = app.tell_presence().cover.expect("looked up");
        assert_eq!(cover(&presence), None);
        answered(&mut app, search, answer);
        assert!(app.tell_presence().cover.is_none(), "{answer:?}");
        // Discord takes a few updates a minute: nothing new, none sent.
        assert!(presence.try_recv().is_err(), "{answer:?} told again");
        app.presence_shown = None;
        assert!(
            app.tell_presence().cover.is_none(),
            "{answer:?} asked again"
        );
        assert_eq!(cover(&presence), None);
    }
}

#[test]
fn an_answer_for_another_track_leaves_the_one_playing_without_its_cover() {
    let (mut app, presence) = playing(sample_session(), "t-1", SIGNED);
    let earlier = app.tell_presence().cover.expect("looked up");
    let mut next = crate::domain::Track::sample(
        "Freddie Freeloader",
        "Miles Davis",
        Duration::from_secs(586),
    );
    next.album = "Someday My Prince Will Come".into();
    app.now_playing.track = Some(next);
    let search = app.tell_presence().cover.expect("the next one looked up");
    assert_eq!(cover(&presence), None);
    answered(&mut app, earlier, Ok(Some(FOUND)));
    assert!(
        app.tell_presence().cover.is_none(),
        "its own search still runs"
    );
    assert!(presence.try_recv().is_err(), "not told of another's cover");
    answered(&mut app, search, Ok(Some(FOUND)));
    app.tell_presence();
    assert_eq!(cover(&presence).as_deref(), Some(FOUND));
}

#[test]
fn l_on_the_covers_of_local_files_row_keeps_a_files_tags_home_from_the_next_word_to_discord() {
    let file = "local:/music/Kind of Blue/01 So What.flac";
    let (mut app, presence) = playing(public(), file, "file:///music/Kind of Blue/cover.jpg");
    app.sidebar.set_offered(&[sidebar::Section::Settings]);
    app.sidebar.select(sidebar::Section::Settings);
    app.last_main_width = 120;
    app.last_main_height = 40;
    let row = settings::Setting::ALL
        .iter()
        .position(|s| *s == settings::Setting::LocalArtwork);
    app.settings.selected = row.expect("listed");
    assert!(app.tell_presence().cover.is_some(), "looked up while on");
    assert_eq!(cover(&presence), None);
    let row = |app: &mut App| {
        let screen = drawn(app);
        let line = screen
            .lines()
            .find_map(|l| l.split("Covers of local files").nth(1));
        line.and_then(|after| after.split_whitespace().next().map(str::to_owned))
    };
    assert_eq!(row(&mut app).as_deref(), Some("On"));
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(row(&mut app).as_deref(), Some("Off"));
    assert!(app.tell_presence().cover.is_none(), "its tags stay home");
    assert_eq!(cover(&presence), None, "told again at once");
}

#[test]
fn l_on_the_status_name_row_renames_the_status_at_once() {
    let (mut app, presence) = playing(public(), "t-1", "https://i.scdn.co/image/kind");
    app.sidebar.set_offered(&[sidebar::Section::Settings]);
    app.sidebar.select(sidebar::Section::Settings);
    app.last_main_width = 120;
    app.last_main_height = 40;
    let row = settings::Setting::ALL
        .iter()
        .position(|s| *s == settings::Setting::DiscordName);
    app.settings.selected = row.expect("listed");
    app.tell_presence();
    let name = |presence: &std::sync::mpsc::Receiver<Presence>| match presence.try_iter().last() {
        Some(Presence::On(status)) => status.name,
        other => panic!("{other:?}"),
    };
    assert_eq!(name(&presence), None, "the application's own");
    let row = |app: &mut App| {
        let screen = drawn(app);
        let line = screen.lines().find_map(|l| l.split("Status name").nth(1));
        line.map(|after| after.trim().split("  ").next().unwrap_or("").to_owned())
    };
    assert_eq!(row(&mut app).as_deref(), Some("Application"));
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(row(&mut app).as_deref(), Some("Service"));
    app.tell_presence();
    assert_eq!(name(&presence).as_deref(), Some("Sample"));
    press(&mut app, KeyCode::Char('l'));
    app.tell_presence();
    assert_eq!(name(&presence).as_deref(), Some("Music"));
}

#[test]
fn l_on_the_member_list_row_changes_what_discord_shows_in_the_member_list_at_once() {
    let (mut app, presence) = playing(public(), "t-1", "https://i.scdn.co/image/kind");
    app.sidebar.set_offered(&[sidebar::Section::Settings]);
    app.sidebar.select(sidebar::Section::Settings);
    app.last_main_width = 120;
    app.last_main_height = 40;
    let row = settings::Setting::ALL
        .iter()
        .position(|s| *s == settings::Setting::DiscordDisplay);
    app.settings.selected = row.expect("listed");
    let display = |presence: &std::sync::mpsc::Receiver<Presence>| match presence.try_iter().last()
    {
        Some(Presence::On(status)) => status.display,
        other => panic!("{other:?}"),
    };
    let row = |app: &mut App| {
        let screen = drawn(app);
        let line = screen.lines().find_map(|l| l.split("Member list").nth(1));
        line.map(|after| after.trim().split("  ").next().unwrap_or("").to_owned())
    };
    app.tell_presence();
    assert_eq!(display(&presence), crate::config::DiscordDisplay::Name);
    assert_eq!(row(&mut app).as_deref(), Some("Status name"));
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(row(&mut app).as_deref(), Some("Artist"));
    app.tell_presence();
    assert_eq!(display(&presence), crate::config::DiscordDisplay::Artist);
    press(&mut app, KeyCode::Char('l'));
    app.tell_presence();
    assert_eq!(display(&presence), crate::config::DiscordDisplay::Title);
    press(&mut app, KeyCode::Char('l'));
    app.tell_presence();
    assert_eq!(display(&presence), crate::config::DiscordDisplay::Name);
}

#[test]
fn the_status_is_named_after_the_service_the_song_came_from() {
    let named = |id: &str| {
        let (mut app, presence) = playing(public(), id, "https://i.scdn.co/image/kind");
        app.config.discord.name = crate::config::DiscordName::Service;
        app.tell_presence();
        match presence.try_iter().last() {
            Some(Presence::On(status)) => status.name,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(named("t-1").as_deref(), Some("Sample"));
    let file = named("local:/music/Kind of Blue/01 So What.flac");
    assert_eq!(file.as_deref(), Some("Local Music"), "the listener's own");
    assert_eq!(named("station:http://jazz.test/live"), None, "no service's");
}

#[test]
fn a_pause_takes_the_status_off_unless_the_show_when_paused_row_keeps_it_up() {
    let (mut app, presence) = playing(public(), "t-1", "https://i.scdn.co/image/kind");
    app.sidebar.set_offered(&[sidebar::Section::Settings]);
    app.sidebar.select(sidebar::Section::Settings);
    app.last_main_width = 120;
    app.last_main_height = 40;
    let row = settings::Setting::ALL
        .iter()
        .position(|s| *s == settings::Setting::ShowPaused);
    app.settings.selected = row.expect("listed");
    app.now_playing.playing = false;
    app.tell_presence();
    assert_eq!(presence.try_iter().last(), Some(Presence::Off));
    press(&mut app, KeyCode::Char('l'));
    app.tell_presence();
    match presence.try_iter().last() {
        Some(Presence::On(status)) => {
            assert_eq!(status.details, "So What");
            assert_eq!(
                status.image.as_deref(),
                Some("https://i.scdn.co/image/kind")
            );
            assert_eq!(status.started, None, "its clock stopped");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn hide_details_leaves_the_song_out_counts_from_when_listening_began_and_looks_nothing_up() {
    let (mut app, presence) = playing(sample_session(), "t-1", SIGNED);
    app.sidebar.set_offered(&[sidebar::Section::Settings]);
    app.sidebar.select(sidebar::Section::Settings);
    app.last_main_width = 120;
    app.last_main_height = 40;
    let row = settings::Setting::ALL
        .iter()
        .position(|s| *s == settings::Setting::HideDetails);
    app.settings.selected = row.expect("listed");
    press(&mut app, KeyCode::Char('l'));
    assert!(app.tell_presence().cover.is_none(), "no cover to look up");
    let shown = |presence: &std::sync::mpsc::Receiver<Presence>| match presence.try_iter().last() {
        Some(Presence::On(status)) => *status,
        other => panic!("{other:?}"),
    };
    let first = shown(&presence);
    assert_eq!(first.details, "Listening to music");
    assert_eq!(
        (first.state, first.image, first.image_text),
        (None, None, None)
    );
    assert!(first.started.is_some(), "it counts");
    // The next song is no news: the clock goes on from where it began, put
    // back here for a clock started now not to read the same.
    app.listening_since = Some(std::time::UNIX_EPOCH + Duration::from_secs(1_000));
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Freddie Freeloader",
        "Miles Davis",
        Duration::from_secs(586),
    ));
    app.tell_presence();
    assert_eq!(shown(&presence).started, Some(1_000));
    // Once nothing plays, the next listening begins afresh.
    app.now_playing.track = None;
    app.tell_presence();
    assert_eq!(app.listening_since, None);
    // And once the status is turned off, whatever went on meanwhile.
    app.now_playing.track = Some(crate::domain::Track::sample(
        "So What",
        "Miles Davis",
        Duration::from_secs(562),
    ));
    app.tell_presence();
    assert!(app.listening_since.is_some());
    app.presence = None;
    app.tell_presence();
    assert_eq!(app.listening_since, None, "off ends it");
}

#[test]
fn l_on_the_show_album_row_takes_the_album_off_the_status_at_once() {
    let (mut app, presence) = playing(public(), "t-1", "https://i.scdn.co/image/kind");
    app.sidebar.set_offered(&[sidebar::Section::Settings]);
    app.sidebar.select(sidebar::Section::Settings);
    app.last_main_width = 120;
    app.last_main_height = 40;
    let row = settings::Setting::ALL
        .iter()
        .position(|s| *s == settings::Setting::ShowAlbum);
    app.settings.selected = row.expect("listed");
    let album = |presence: &std::sync::mpsc::Receiver<Presence>| match presence.try_iter().last() {
        Some(Presence::On(status)) => status.image_text,
        other => panic!("{other:?}"),
    };
    app.tell_presence();
    assert_eq!(album(&presence).as_deref(), Some("Kind of Blue"));
    press(&mut app, KeyCode::Char('l'));
    app.tell_presence();
    assert_eq!(album(&presence), None);
}

/// Playing So What, credited to Miles Davis, with the artist's picture
/// asked for as the badge.
fn credited(
    session: std::sync::Arc<crate::catalogue::Session>,
) -> (App, std::sync::mpsc::Receiver<Presence>) {
    let (mut app, presence) = playing(session, "t-1", "https://i.scdn.co/image/kind");
    if let Some(track) = app.now_playing.track.as_mut() {
        track.artists = vec![crate::domain::Credit {
            id: "a-1".into(),
            name: "Miles Davis".into(),
        }];
    }
    app.config.discord.badge = crate::config::DiscordBadge::Artist;
    (app, presence)
}

fn badge(presence: &std::sync::mpsc::Receiver<Presence>) -> Option<crate::presence::Badge> {
    match presence.try_iter().last() {
        Some(Presence::On(status)) => status.badge,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_artist_badge_asks_the_service_for_the_picture_once_and_shows_it_when_it_comes() {
    let (mut app, presence) = credited(public());
    let key = app.tell_presence().portrait.expect("asked");
    assert_eq!(key.1, "a-1", "the first credited artist's");
    let standing_in = badge(&presence).expect("a badge");
    assert_eq!(standing_in.text, "Sample", "the service's icon meanwhile");
    app.presence_shown = None;
    assert_eq!(app.tell_presence().portrait, None, "not asked twice");
    let picture = "https://i.scdn.co/image/miles";
    app.update(Action::PortraitFound(key, Ok(Some(picture.into()))));
    assert_eq!(app.tell_presence().portrait, None, "kept");
    let shown = badge(&presence).expect("a badge");
    assert_eq!(
        (shown.image.as_str(), shown.text.as_str()),
        (picture, "Miles Davis")
    );
}

#[test]
fn a_servers_artist_picture_is_not_asked_for_and_its_icon_stands_in() {
    let (mut app, presence) = credited(sample_session());
    assert_eq!(app.tell_presence().portrait, None, "its address signs in");
    let icon = badge(&presence).expect("a badge");
    assert_eq!(
        icon.image,
        app.session.as_ref().map(|s| s.kind()).unwrap_or_default()
    );
}

#[test]
fn a_file_is_named_and_badged_as_the_listeners_own_whatever_the_service() {
    let (mut app, presence) = playing(public(), "local:/music/So What.flac", "");
    app.config.discord.badge = crate::config::DiscordBadge::Service;
    app.config.discord.name = crate::config::DiscordName::Service;
    app.tell_presence();
    match presence.try_iter().last() {
        Some(Presence::On(status)) => {
            assert_eq!(status.name.as_deref(), Some("Local Music"));
            let badge = status.badge.expect("a badge");
            assert_eq!(
                (badge.image.as_str(), badge.text.as_str()),
                ("local", "Local Files")
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_song_s_button_opens_it_on_sono_rs_and_a_file_gets_none() {
    let buttons = |id: &str| {
        let (mut app, presence) = playing(public(), id, "https://i.scdn.co/image/kind");
        app.tell_presence();
        match presence.try_iter().last() {
            Some(Presence::On(status)) => status.buttons,
            other => panic!("{other:?}"),
        }
    };
    let song = buttons("t-1");
    assert_eq!(song.len(), 2, "{song:?}");
    assert_eq!(song[0].label, "Open on sono.rs");
    let page = "https://sono.rs/t?url=https%3A%2F%2Fsample.test%2Ftrack%2Ft-1";
    assert_eq!(song[0].url, page);
    let file = buttons("local:/music/So What.flac");
    assert_eq!(file.len(), 1, "the application's alone: {file:?}");
}

#[test]
fn a_song_playing_on_after_another_service_is_signed_in_to_keeps_its_own_button() {
    let (mut app, presence) = playing(public(), "t-1", "https://i.scdn.co/image/kind");
    let listen = |presence: &std::sync::mpsc::Receiver<Presence>| match presence.try_iter().last() {
        Some(Presence::On(status)) => status.buttons.first().map(|b| b.url.clone()),
        other => panic!("{other:?}"),
    };
    app.tell_presence();
    let page = "https://sono.rs/t?url=https%3A%2F%2Fsample.test%2Ftrack%2Ft-1";
    let page = Some(page.to_owned());
    assert_eq!(listen(&presence), page);
    app.session = Some(crate::catalogue::Session::sample_sharing(true, false));
    app.presence_shown = None;
    app.tell_presence();
    assert_eq!(listen(&presence), page, "still the service it plays from");
    // The next song is the new service's, which is a server of the
    // listener's own: its page would give the server's address away.
    let next = app.now_playing.track.as_mut().map(|t| t.id = "t-2".into());
    assert!(next.is_some());
    app.tell_presence();
    let buttons = match presence.try_iter().last() {
        Some(Presence::On(status)) => status.buttons,
        other => panic!("{other:?}"),
    };
    assert_eq!(buttons.len(), 1, "the application's alone: {buttons:?}");
}

#[test]
fn leaving_the_service_takes_the_song_off_discord() {
    for leave in [
        Action::SwitchProvider,
        Action::ReloadSession,
        Action::NextService,
    ] {
        let left = format!("{leave:?}");
        let (mut app, presence) = playing(public(), "t-1", "https://i.scdn.co/image/kind");
        app.tell_presence();
        let shown = presence.try_iter().last();
        assert!(matches!(shown, Some(Presence::On(_))), "{shown:?}");
        app.update(leave);
        app.tell_presence();
        assert_eq!(presence.try_iter().last(), Some(Presence::Off), "{left}");
    }
}

#[test]
fn a_public_services_song_links_its_title_artist_and_cover_and_a_servers_does_not() {
    let links = |session, id: &str| {
        let (mut app, presence) = playing(session, id, "https://i.scdn.co/image/kind");
        if let Some(track) = app.now_playing.track.as_mut() {
            track.artists = vec![crate::domain::Credit {
                id: "a-1".into(),
                name: "Miles Davis".into(),
            }];
            track.album_id = Some("al-1".into());
        }
        app.tell_presence();
        match presence.try_iter().last() {
            Some(Presence::On(status)) => status.links,
            other => panic!("{other:?}"),
        }
    };
    let song = links(public(), "t-1");
    assert_eq!(song.track.as_deref(), Some("https://sample.test/track/t-1"));
    assert_eq!(
        song.artist.as_deref(),
        Some("https://sample.test/artist/a-1")
    );
    assert_eq!(
        song.album.as_deref(),
        Some("https://sample.test/album/al-1")
    );
    let server = links(
        crate::catalogue::Session::sample_sharing(true, false),
        "t-1",
    );
    assert_eq!(
        server,
        crate::presence::Links::default(),
        "its pages give it away"
    );
    let file = links(public(), "local:/music/So What.flac");
    assert_eq!(
        file,
        crate::presence::Links::default(),
        "none on the service"
    );
}
