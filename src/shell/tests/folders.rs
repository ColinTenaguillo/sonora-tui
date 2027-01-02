//! Playlists filed in folders, as Spotify, Apple Music and TIDAL keep them.

use super::*;
use crate::library::outline::{Change, Entry};
use crate::library::{Filed, Folder};
use crate::shell::folderedit::{Ask, FolderEdit};

fn playlist(uuid: &str, title: &str) -> crate::library::Playlist {
    let mut p = crate::library::Playlist::sample(title, 3);
    p.uuid = uuid.into();
    p
}

fn folder(id: &str, name: &str, entries: Vec<Filed>) -> Filed {
    Filed::Folder(Folder {
        id: id.into(),
        name: name.into(),
        entries,
    })
}

fn filed(uuid: &str) -> Filed {
    Filed::Playlist(uuid.into())
}

/// The folders as the session signed in reads them.
fn read_folders(app: &App, outline: Vec<Filed>) -> Action {
    let from = app.session.clone().expect("signed in");
    Action::OutlineLoaded { from, outline }
}

/// Road and Noon at the top, around Moods, which holds Rain and Calm,
/// which holds Dawn and Dusk.
fn moods() -> Vec<Filed> {
    let calm = folder("f2", "Calm", vec![filed("p3"), filed("p4")]);
    let moods = folder("f1", "Moods", vec![calm, filed("p2")]);
    vec![filed("p1"), moods, filed("p5")]
}

/// Playlists on a service whose folders take writes, filed as `moods`.
fn with_folders() -> App {
    let mut app = signed_in(sidebar::Section::Playlists);
    let shelf = crate::catalogue::Shelf {
        outline: Some(std::sync::Mutex::new(Vec::new())),
        ..Default::default()
    };
    let session = crate::catalogue::Session::sample_with(std::sync::Arc::new(shelf));
    app.session = Some(session);
    let titles = [("p1", "Road"), ("p2", "Rain"), ("p3", "Dawn")];
    let more = [("p4", "Dusk"), ("p5", "Noon")];
    let playlists = titles.iter().chain(&more).map(|(u, t)| playlist(u, t));
    app.update(Action::PlaylistsLoaded(playlists.collect()));
    app.update(read_folders(&app, moods()));
    app
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        key(app, KeyCode::Char(c));
    }
}

/// The write the key sent to the folders.
fn written(asked: Option<Action>) -> FolderEdit {
    match asked {
        Some(Action::EditFolders(edit)) => edit,
        other => panic!("{other:?}"),
    }
}

#[test]
fn playlists_lists_its_folders_first_and_leaves_the_playlists_filed_in_them_to_their_folders() {
    let mut app = with_folders();
    for list_view in [false, true] {
        app.state.cards = [
            crate::state::CardLayout::Grid,
            crate::state::CardLayout::List,
        ][list_view as usize];
        let text = drawn(&mut app);
        let at = |title| {
            text.find(title)
                .unwrap_or_else(|| panic!("{title}:\n{text}"))
        };
        assert!(
            at("Moods") < at("Road") && at("Road") < at("Noon"),
            "{text}"
        );
        // The card has room for less of it than the row.
        let holding = ["1 playlist · 1…", "1 playlist · 1 folder"][list_view as usize];
        assert!(text.contains(holding), "{text}");
        for inside in ["Rain", "Calm", "Dawn", "Dusk"] {
            assert!(!text.contains(inside), "{inside} is in its folder:\n{text}");
        }
        // Lit before the folders landed, and still.
        assert_eq!(
            app.selected_card().map(|c| c.title).as_deref(),
            Some("Road")
        );
    }
}

#[test]
fn star_on_playlists_keeps_the_smart_ones_in_a_folder_or_not_and_star_again_shows_them_all() {
    let mut app = with_folders();
    let star = KeyCode::Char('*');
    // None is smart: the key turns nothing on, and says so.
    press(&mut app, star);
    let text = drawn(&mut app);
    assert!(text.contains("Moods") && text.contains("Road"), "{text}");
    assert!(
        text.contains("no playlist here is filled from rules"),
        "{text}"
    );
    // Dusk is two folders deep, Noon in none.
    for playlist in &mut app.playlists {
        playlist.smart = matches!(playlist.title.as_str(), "Dusk" | "Noon");
    }
    app.status = None;
    let noon = |app: &App| app.selected_card().map(|c| c.title);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(noon(&app).as_deref(), Some("Noon"));
    press(&mut app, star);
    let text = drawn(&mut app);
    assert!(text.contains("Playlists · smart only"), "{text}");
    assert!(text.contains("Dusk") && text.contains("Noon"), "{text}");
    assert!(!text.contains("Moods") && !text.contains("Road"), "{text}");
    assert_eq!(noon(&app).as_deref(), Some("Noon"), "the cursor stays");
    press(&mut app, star);
    let text = drawn(&mut app);
    assert!(
        text.contains("Moods") && !text.contains("smart only"),
        "{text}"
    );
    assert_eq!(noon(&app).as_deref(), Some("Noon"));
    // Turned off still once the last of them has gone.
    press(&mut app, star);
    app.playlists.retain(|playlist| !playlist.smart);
    let text = drawn(&mut app);
    assert!(text.contains("* shows them all"), "{text}");
    press(&mut app, star);
    assert!(drawn(&mut app).contains("Road"));
    // Nor is it the next account's, or turned on behind the sign-in screen.
    app.sieved.insert(sidebar::Section::Playlists);
    app.update(Action::SessionOpened(sample_session()));
    assert!(app.sieved.is_empty());
    app.playlists = vec![crate::library::Playlist {
        smart: true,
        ..playlist("p6", "Rules")
    }];
    app.session = None;
    press(&mut app, star);
    assert!(app.sieved.is_empty());
}

#[test]
fn the_filter_keeps_a_folder_when_a_playlist_inside_it_however_deep_passes() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('/'));
    for c in "dusk".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let text = drawn(&mut app);
    assert!(text.contains("Moods"), "{text}");
    assert!(!text.contains("Road") && !text.contains("Noon"), "{text}");
}

#[test]
fn the_card_lit_stays_lit_when_the_folders_land_and_no_playlist_filed_away_is_lit() {
    let mut app = signed_in(sidebar::Section::Playlists);
    let playlists = vec![playlist("p1", "Road"), playlist("p2", "Rain")];
    app.update(Action::PlaylistsLoaded(playlists));
    app.playlist_grid.selected = 1;
    let moods = folder("f1", "Moods", Vec::new());
    app.update(read_folders(
        &app,
        vec![filed("p1"), moods.clone(), filed("p2")],
    ));
    assert_eq!(
        app.selected_card().map(|c| c.title).as_deref(),
        Some("Rain")
    );
    let rain = folder("f1", "Moods", vec![filed("p2")]);
    app.update(read_folders(&app, vec![filed("p1"), rain]));
    let lit = app.selected_card().map(|c| c.title);
    assert_eq!(lit.as_deref(), Some("Road"), "the last card, as Rain left");
}

#[test]
fn another_account_comes_without_the_folders_of_the_one_left_however_late_they_land() {
    let mut app = with_folders();
    let left = app.session.clone().expect("signed in");
    app.update(Action::SessionOpened(sample_session()));
    app.update(Action::PlaylistsLoaded(vec![playlist("p2", "Rain")]));
    let shown = |app: &mut App| {
        let text = drawn(app);
        assert!(text.contains("Rain") && !text.contains("Moods"), "{text}");
    };
    shown(&mut app);
    let outline = vec![folder("f1", "Moods", vec![filed("p2")])];
    app.update(Action::OutlineLoaded {
        from: left,
        outline,
    });
    shown(&mut app);
}

#[test]
fn a_folder_carries_no_heart_where_a_playlist_the_account_likes_does() {
    let mut app = with_folders();
    app.favourites.playlists.mark("p1".into(), true);
    let text = drawn(&mut app);
    let heart = crate::shell::icons::favourite();
    assert!(text.contains(&format!("Road {heart}")), "{text}");
    assert!(!text.contains(&format!("Moods {heart}")), "{text}");
}

#[test]
fn a_folder_has_the_cover_of_its_first_playlist_with_one_in_its_own_order_not_the_librarys() {
    let mut app = signed_in(sidebar::Section::Playlists);
    let covered = |uuid, title, cover: &str| crate::library::Playlist {
        cover: Some(cover.into()),
        ..playlist(uuid, title)
    };
    let dusk = covered("p4", "Dusk", "dusk.jpg");
    let dawn = covered("p3", "Dawn", "dawn.jpg");
    app.update(Action::PlaylistsLoaded(vec![
        playlist("p2", "Rain"),
        dusk,
        dawn,
    ]));
    let moods = folder("f1", "Moods", vec![filed("p2"), filed("p3"), filed("p4")]);
    app.update(read_folders(&app, vec![moods]));
    let card = app.selected_card().expect("Moods");
    assert_eq!(card.cover_url.as_deref(), Some("dawn.jpg"));
}

/// The title of the card lit.
fn lit(app: &App) -> Option<String> {
    app.selected_card().map(|c| c.title)
}

#[test]
fn enter_on_a_folder_opens_its_folders_then_its_playlists_under_the_folders_above_it() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    assert_eq!(lit(&app).as_deref(), Some("Moods"));
    press(&mut app, KeyCode::Enter);
    let text = drawn(&mut app);
    let heading = text.lines().next().unwrap_or_default();
    assert!(heading.contains("Moods"), "{text}");
    assert!(text.find("Calm") < text.find("Rain"), "{text}");
    assert!(text.contains("2 playlists"), "{text}");
    for outside in ["Road", "Noon", "Dawn"] {
        assert!(
            !text.contains(outside),
            "{outside} is not in Moods:\n{text}"
        );
    }

    press(&mut app, KeyCode::Enter);
    let text = drawn(&mut app);
    let heading = text.lines().next().unwrap_or_default();
    assert!(heading.contains("Moods / Calm"), "{text}");
    assert!(text.find("Dawn") < text.find("Dusk"), "{text}");
    assert!(!text.contains("Rain"), "{text}");

    // Back out, one folder at a time, to the card each was opened from.
    press(&mut app, KeyCode::Esc);
    assert_eq!(lit(&app).as_deref(), Some("Calm"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(lit(&app).as_deref(), Some("Moods"));
    assert!(drawn(&mut app).contains("Road"));
}

#[test]
fn a_folder_s_page_follows_the_folders_as_they_are_read_again_and_says_when_it_is_empty_or_gone() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.update(Action::PlaylistsLoaded(vec![playlist("p1", "Road")]));
    let moods = |entries| vec![folder("f1", "Moods", entries)];
    app.update(read_folders(&app, moods(vec![filed("p1")])));
    press(&mut app, KeyCode::Enter);
    assert!(drawn(&mut app).contains("Road"));

    app.update(read_folders(&app, moods(Vec::new())));
    let text = drawn(&mut app);
    assert!(text.contains("This folder is empty"), "{text}");
    assert!(!text.contains("Road"), "{text}");

    app.update(read_folders(&app, vec![filed("p1")]));
    let text = drawn(&mut app);
    assert!(
        text.contains("This folder is no longer in your library"),
        "{text}"
    );
    assert!(
        text.lines().next().unwrap_or_default().contains("Moods"),
        "{text}"
    );
}

#[test]
fn a_playlist_in_a_folder_is_the_one_the_playlist_keys_act_on() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Rain"));
    press(&mut app, KeyCode::Char('D'));
    let asked = matches!(
        &app.prompt,
        Some(playlistedit::Prompt::Delete { uuid, .. }) if uuid == "p2"
    );
    assert!(asked, "{:?}", app.prompt);
}

#[test]
fn on_a_track_found_the_keys_of_the_folder_under_the_search_leave_it_alone() {
    // A search opened in a folder is drawn over it: z shuffled what the
    // folder holds, m, f and D asked about it, and N made a playlist in it.
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    search_over(&mut app, some_results(), searchview::Tab::Tracks);
    let names_it = |c: &char| {
        let asked = key(&mut app, KeyCode::Char(*c));
        let said = format!("{asked:?}{}", drawn(&mut app));
        app.prompt = None;
        said.contains("Moods")
    };
    let named: Vec<char> = "zmfDN".chars().filter(names_it).collect();
    assert!(named.is_empty(), "of Moods, out of sight: {named:?}");
    let z = key(&mut app, KeyCode::Char('z'));
    assert!(matches!(z, Some(Action::ToggleShuffle)), "{z:?}");
}

#[test]
fn a_folder_open_keeps_a_card_lit_when_a_reading_leaves_it_fewer() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Rain"));
    let moods = folder("f1", "Moods", vec![filed("p3")]);
    app.update(read_folders(&app, vec![moods]));
    assert_eq!(lit(&app).as_deref(), Some("Dawn"));
}

#[test]
fn a_folder_read_again_keeps_its_card_lit_or_once_gone_another_its_filter_keeps() {
    let mut app = with_folders();
    let read = |app: &mut App, held: &[&str]| {
        let held = held.iter().map(|id| filed(id)).collect();
        app.update(read_folders(app, vec![folder("f1", "Moods", held)]));
    };
    read(&mut app, &["p2", "p3", "p4"]);
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Dawn"));
    read(&mut app, &["p4", "p2", "p3"]);
    assert_eq!(lit(&app).as_deref(), Some("Dawn"), "wherever it is now");

    // Dusk and Dawn, of the three.
    for c in "/d".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Dawn"));
    read(&mut app, &["p4", "p2"]);
    assert_eq!(lit(&app).as_deref(), Some("Dusk"), "the one kept, not none");
}

#[test]
fn the_card_lit_stays_lit_as_a_playlist_filed_in_a_folder_leaves_the_library() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Noon"), "the last");
    app.update(Action::FollowChanged {
        what: Favourable::Playlist("p2".into()),
        name: "Rain".into(),
        following: false,
    });
    assert_eq!(lit(&app).as_deref(), Some("Noon"));

    // Once its folder is read without it, it is at the top level for as
    // long as the library lists it still: before Noon.
    let calm = folder("f2", "Calm", vec![filed("p3"), filed("p4")]);
    let moods = folder("f1", "Moods", vec![calm]);
    app.update(read_folders(&app, vec![filed("p1"), moods, filed("p5")]));
    let text = drawn(&mut app);
    let before_noon = text.split("Noon").next().unwrap_or_default();
    assert!(before_noon.contains("Rain"), "{text}");
    assert_eq!(lit(&app).as_deref(), Some("Noon"));
}

#[test]
fn signing_in_again_leaves_the_card_lit_while_the_folders_and_the_pins_are_read_again() {
    // Neither moved the cursor with the playlists it takes out of their
    // place: on Road, it came back on Noon.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.update(Action::PlaylistsLoaded(vec![
        playlist("p1", "Road"),
        playlist("p5", "Noon"),
    ]));
    let outline = || vec![folder("f1", "Moods", Vec::new()), filed("p1"), filed("p5")];
    app.update(read_folders(&app, outline()));
    app.pins.kept = Some(vec![Favourable::Playlist("p5".into())]);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Road"), "after Moods and Noon");
    app.update(Action::SessionOpened(sample_session()));
    assert_eq!(lit(&app).as_deref(), Some("Road"));
    app.update(read_folders(&app, outline()));
    assert_eq!(lit(&app).as_deref(), Some("Road"));
}

/// Rain opened from Moods, where it is the last card.
fn rain_opened_from_moods() -> App {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Enter);
    let open = app.open.as_ref().map(|open| open.title.as_str());
    assert_eq!(open, Some("Rain"));
    app
}

#[test]
fn a_folder_read_again_while_a_playlist_opened_from_it_is_up_is_gone_back_to_on_that_one() {
    let mut app = rain_opened_from_moods();
    let calm = folder("f2", "Calm", vec![filed("p3")]);
    let moods = folder("f1", "Moods", vec![calm, filed("p4"), filed("p2")]);
    app.update(read_folders(&app, vec![filed("p1"), moods, filed("p5")]));
    press(&mut app, KeyCode::Esc);
    assert_eq!(lit(&app).as_deref(), Some("Rain"), "after Dusk now");
}

#[test]
fn a_folder_gone_back_to_from_the_playlist_deleted_last_in_it_has_a_card_lit() {
    let mut app = rain_opened_from_moods();
    let closing = app.update(Action::PlaylistEdited {
        message: "deleted".into(),
        uuid: "p2".into(),
        deleted: true,
        count_delta: 0,
    });
    app.update(closing.expect("its page closes"));
    assert_eq!(lit(&app).as_deref(), Some("Calm"), "what Moods has left");
}

/// Moods open, holding Calm (Dawn, Dusk, and one the library does not
/// list) and Rain; Road outside it.
fn in_moods() -> App {
    let mut app = signed_in(sidebar::Section::Playlists);
    let playlists = [
        ("p1", "Road"),
        ("p2", "Rain"),
        ("p3", "Dawn"),
        ("p4", "Dusk"),
    ];
    let playlists = playlists.iter().map(|(u, t)| playlist(u, t)).collect();
    app.update(Action::PlaylistsLoaded(playlists));
    let calm = folder("f2", "Calm", vec![filed("p3"), filed("gone"), filed("p4")]);
    let moods = folder("f1", "Moods", vec![calm, filed("p2")]);
    app.update(read_folders(&app, vec![moods, filed("p1")]));
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    app
}

#[test]
fn z_in_a_folder_asks_once_for_every_playlist_inside_it_that_the_library_lists() {
    let mut app = in_moods();
    let asked = key(&mut app, KeyCode::Char('z'));
    let Some(Action::ShuffleFolder {
        playlists, name, ..
    }) = asked.clone()
    else {
        panic!("{asked:?}");
    };
    assert_eq!(
        (name.as_str(), playlists),
        ("Moods", vec!["p3".to_string(), "p4".into(), "p2".into()])
    );
    app.update(asked.expect("asked"));
    assert_eq!(
        app.status.as_deref(),
        Some("reading the playlists in Moods…")
    );
    let again = key(&mut app, KeyCode::Char('z'));
    assert!(again.is_none(), "while they are read: {again:?}");
}

#[test]
fn z_over_the_lyrics_is_the_queue_s_shuffle_and_not_that_of_the_folder_under_them() {
    let mut app = in_moods();
    app.update(Action::ToggleLyrics);
    let asked = key(&mut app, KeyCode::Char('z'));
    assert!(matches!(asked, Some(Action::ToggleShuffle)), "{asked:?}");
}

#[test]
fn the_tracks_read_play_shuffled_with_every_one_ahead_and_an_answer_not_awaited_plays_nothing() {
    let mut app = in_moods();
    let asked = key(&mut app, KeyCode::Char('z')).expect("asked");
    let Action::ShuffleFolder { request, .. } = asked else {
        panic!("{asked:?}");
    };
    app.update(asked);
    // Twenty, so the order they come in is not the order they play in by
    // chance: one time in twenty factorial.
    let titles: Vec<String> = (10..30).map(|n| format!("T{n}")).collect();
    let tracks = some_tracks(&titles.iter().map(String::as_str).collect::<Vec<_>>());
    let gathered = |request| Action::FolderGathered {
        request,
        name: "Moods".into(),
        tracks: Ok(tracks.clone()),
    };
    assert!(app.update(gathered(RequestId(request.0 + 1))).is_none());
    assert!(app.queue.current().is_none(), "an answer to nothing asked");

    let play = app.update(gathered(request));
    assert!(matches!(play, Some(Action::PlayQueued)), "{play:?}");
    assert_eq!(app.status.as_deref(), Some("Moods, shuffled"));
    let mut heard = vec![app.queue.current().expect("playing").title.clone()];
    while let Some(next) = app.queue.next() {
        heard.push(next.title.clone());
    }
    assert_ne!(heard, titles, "shuffled");
    heard.sort();
    assert_eq!(heard, titles, "every one of them ahead");
    assert!(app.queue.shuffled(), "shuffle on, as for any list shuffled");

    // Taken: the same answer again plays nothing, and z asks anew.
    assert!(app.update(gathered(request)).is_none());
    assert!(key(&mut app, KeyCode::Char('z')).is_some());
}

#[test]
fn a_folder_shuffled_leaves_out_what_the_service_will_not_stream_and_says_when_that_is_all() {
    let gathered = |app: &mut App, titles: &[&str], playable: &[&str]| {
        let asked = key(app, KeyCode::Char('z')).expect("asked");
        let Action::ShuffleFolder { request, .. } = asked else {
            panic!("{asked:?}");
        };
        app.update(asked);
        let mut tracks = some_tracks(titles);
        for track in &mut tracks {
            track.unavailable = !playable.contains(&track.title.as_str());
        }
        app.update(Action::FolderGathered {
            request,
            name: "Moods".into(),
            tracks: Ok(tracks),
        })
    };
    let mut app = in_moods();
    let play = gathered(&mut app, &["Gone", "Kept", "Pulled"], &["Kept"]);
    assert!(matches!(play, Some(Action::PlayQueued)), "{play:?}");
    assert_eq!(app.queue.len(), 1, "the one it streams, alone");
    assert_eq!(app.queue.current().map(|t| &*t.title), Some("Kept"));

    // One the user does not allow is stepped over, wherever the shuffle
    // put it: thirty of them and one plain song.
    let mut app = in_moods();
    app.config.playback.explicit = false;
    let asked = key(&mut app, KeyCode::Char('z')).expect("asked");
    let Action::ShuffleFolder { request, .. } = asked else {
        panic!("{asked:?}");
    };
    app.update(asked);
    let titles: Vec<String> = (0..31).map(|n| format!("T{n}")).collect();
    let mut tracks = some_tracks(&titles.iter().map(String::as_str).collect::<Vec<_>>());
    for track in &mut tracks[1..] {
        track.explicit = true;
    }
    let play = app.update(Action::FolderGathered {
        request,
        name: "Moods".into(),
        tracks: Ok(tracks),
    });
    assert!(matches!(play, Some(Action::PlayQueued)), "{play:?}");
    assert_eq!(app.queue.current().map(|t| &*t.title), Some("T0"));

    let mut app = in_moods();
    assert!(gathered(&mut app, &["Gone", "Pulled"], &[]).is_none());
    assert!(app.queue.is_empty());
    assert_eq!(
        app.status.as_deref(),
        Some("none of the songs in Moods are available to stream")
    );
}

#[test]
fn the_open_queue_s_cursor_goes_to_the_song_a_shuffled_folder_starts_on() {
    let mut app = in_moods();
    app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two", "Three"]), 0);
    let asked = key(&mut app, KeyCode::Char('z')).expect("asked");
    let Action::ShuffleFolder { request, .. } = asked else {
        panic!("{asked:?}");
    };
    app.update(asked);
    press(&mut app, KeyCode::Char('Q'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    app.update(Action::FolderGathered {
        request,
        name: "Moods".into(),
        tracks: Ok(some_tracks(&["Four", "Five"])),
    });
    let first = app.queue.current().expect("playing").title.clone();
    assert_eq!(super::playback::highlighted(&mut app), format!("1 {first}"));
}

#[test]
fn a_folder_with_nothing_the_library_lists_says_so_and_asks_for_nothing() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.update(read_folders(
        &app,
        vec![folder("f1", "Moods", vec![filed("gone")])],
    ));
    press(&mut app, KeyCode::Enter);
    assert!(key(&mut app, KeyCode::Char('z')).is_none());
    assert_eq!(app.status.as_deref(), Some("nothing in Moods to play"));
}

#[test]
fn a_folder_read_for_the_account_left_plays_nothing_on_the_next() {
    let mut app = in_moods();
    let asked = key(&mut app, KeyCode::Char('z')).expect("asked");
    let Action::ShuffleFolder { request, .. } = asked else {
        panic!("{asked:?}");
    };
    app.update(asked);
    app.update(Action::SessionOpened(sample_session()));
    let tracks = Ok(some_tracks(&["T1", "T2"]));
    let name = "Moods".into();
    let late = app.update(Action::FolderGathered {
        request,
        name,
        tracks,
    });
    assert!(late.is_none() && app.queue.current().is_none(), "{late:?}");
}

#[test]
fn a_folder_whose_playlists_give_no_track_says_there_is_nothing_to_play_or_why_without_a_token() {
    let refused = "refused at https://nd.test/rest/getPlaylist?u=me&t=token";
    let unread = "Moods could not be read: refused at https://nd.test/rest/getPlaylist?<redacted>";
    for (tracks, said) in [
        (Ok(Vec::new()), "nothing in Moods to play"),
        (Err(refused.to_string()), unread),
    ] {
        let mut app = in_moods();
        let asked = key(&mut app, KeyCode::Char('z')).expect("asked");
        let Action::ShuffleFolder { request, .. } = asked else {
            panic!("{asked:?}");
        };
        app.update(asked);
        let name = "Moods".into();
        let gathered = Action::FolderGathered {
            request,
            name,
            tracks,
        };
        assert!(app.update(gathered).is_none());
        assert_eq!(app.status.as_deref(), Some(said));
    }
}

#[test]
fn m_on_a_folder_asks_for_its_new_name_and_d_for_a_yes_and_each_sends_its_write() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('m'));
    let text = drawn(&mut app);
    assert!(
        text.contains("Rename the folder") && text.contains("Moods"),
        "{text}"
    );
    // The name it has already: nothing to write.
    assert!(key(&mut app, KeyCode::Enter).is_none() && app.prompt.is_none());
    press(&mut app, KeyCode::Char('m'));
    for _ in "Moods".chars() {
        key(&mut app, KeyCode::Backspace);
    }
    typed(&mut app, "Sounds");
    let renamed = FolderEdit::Rename {
        id: "f1".into(),
        name: "Sounds".into(),
    };
    assert_eq!(written(key(&mut app, KeyCode::Enter)), renamed);

    press(&mut app, KeyCode::Char('D'));
    let text = drawn(&mut app);
    assert!(text.contains("Delete \"Moods\"?"), "{text}");
    assert!(
        text.contains("The playlists in it stay in your library."),
        "{text}"
    );
    assert!(key(&mut app, KeyCode::Char('n')).is_none() && app.prompt.is_none());
    press(&mut app, KeyCode::Char('D'));
    let deleted = FolderEdit::Delete {
        id: "f1".into(),
        name: "Moods".into(),
    };
    assert_eq!(written(key(&mut app, KeyCode::Char('y'))), deleted);
}

#[test]
fn the_folder_keys_act_on_an_empty_folder_open_and_say_when_the_service_keeps_no_folders() {
    let mut app = with_folders();
    let mut outline = moods();
    outline.insert(2, folder("f3", "Spare", Vec::new()));
    app.update(read_folders(&app, outline));
    press(&mut app, KeyCode::Char('h'));
    assert_eq!(lit(&app).as_deref(), Some("Spare"));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('m'));
    let asked = matches!(
        &app.prompt,
        Some(playlistedit::Prompt::Folder(Ask::Rename { id, .. })) if id == "f3"
    );
    assert!(asked, "{:?}", app.prompt);
    press(&mut app, KeyCode::Esc);

    app.session = Some(sample_session());
    press(&mut app, KeyCode::Char('D'));
    assert!(app.prompt.is_none(), "{:?}", app.prompt);
    let said = app.status.as_deref();
    assert_eq!(said, Some(crate::catalogue::NO_FOLDER_EDITS));
}

#[test]
fn a_folder_change_shows_once_taken_and_over_readings_that_trail_it_one_change_at_a_time() {
    let mut app = with_folders();
    let renamed = FolderEdit::Rename {
        id: "f1".into(),
        name: "Sounds".into(),
    };
    app.update(Action::EditFolders(renamed));
    let said = app.status.as_deref();
    assert_eq!(said, Some("renaming the folder to Sounds…"));
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('m'));
    assert!(app.prompt.is_none(), "{:?}", app.prompt);
    let said = app.status.as_deref();
    assert_eq!(said, Some("another change to the folders is still running"));

    let taken = |app: &App| Action::FoldersEdited {
        from: app.session.clone().expect("signed in"),
        changes: vec![Change::Rename {
            id: "f1".into(),
            name: "Sounds".into(),
        }],
        said: Some("folder renamed".into()),
    };
    app.update(taken(&app));
    let shown = |app: &mut App, name: &str| {
        let text = drawn(app);
        assert!(text.contains(name), "{name}:\n{text}");
    };
    shown(&mut app, "Sounds");
    assert_eq!(app.status.as_deref(), Some("folder renamed"));
    // A listing that trails the change, as Apple Music's does.
    app.update(read_folders(&app, moods()));
    shown(&mut app, "Sounds");
    // Once one lists it, the change is let go: a reading after that is
    // what the service says.
    let mut listed = moods();
    let changed = Change::Rename {
        id: "f1".into(),
        name: "Sounds".into(),
    };
    crate::library::outline::apply(&mut listed, &changed);
    app.update(read_folders(&app, listed));
    app.update(read_folders(&app, moods()));
    shown(&mut app, "Moods");
    // And one the service never lists is let go after a while.
    app.update(taken(&app));
    for (until, _) in &mut app.unlisted {
        *until = std::time::Instant::now();
    }
    app.update(read_folders(&app, moods()));
    shown(&mut app, "Moods");
    // The write done, the next one is taken.
    press(&mut app, KeyCode::Char('m'));
    assert!(app.prompt.is_some(), "{:?}", app.status);
}

#[test]
fn another_account_gets_none_of_the_folder_changes_of_the_one_left_nor_waits_on_its_write() {
    let mut app = with_folders();
    let renamed = Change::Rename {
        id: "f1".into(),
        name: "Sounds".into(),
    };
    let from = app.session.clone().expect("signed in");
    let said = None;
    app.update(Action::FoldersEdited {
        from,
        changes: vec![renamed],
        said,
    });
    let deleted = FolderEdit::Delete {
        id: "f2".into(),
        name: "Calm".into(),
    };
    app.update(Action::EditFolders(deleted));
    // The same folders on the next account, which edits them too.
    let session = app.session.clone().expect("signed in");
    app.update(Action::SessionOpened(session));
    app.update(read_folders(&app, moods()));
    press(&mut app, KeyCode::Char('h'));
    assert_eq!(lit(&app).as_deref(), Some("Moods"));
    press(&mut app, KeyCode::Char('m'));
    assert!(app.prompt.is_some(), "{:?}", app.status);
}

#[test]
fn a_folder_prompt_refused_while_a_write_runs_keeps_what_was_typed() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('m'));
    typed(&mut app, "s");
    let elsewhere = FolderEdit::Rename {
        id: "f2".into(),
        name: "Quiet".into(),
    };
    app.update(Action::EditFolders(elsewhere));
    assert!(key(&mut app, KeyCode::Enter).is_none());
    let kept = matches!(
        &app.prompt,
        Some(playlistedit::Prompt::Folder(Ask::Rename { name, .. })) if name == "Moodss"
    );
    assert!(kept, "{:?}", app.prompt);
    let said = app.status.as_deref();
    assert_eq!(said, Some("another change to the folders is still running"));
    let from = app.session.clone().expect("signed in");
    app.update(Action::FoldersEdited {
        from,
        changes: Vec::new(),
        said: None,
    });
    let renamed = FolderEdit::Rename {
        id: "f1".into(),
        name: "Moodss".into(),
    };
    assert_eq!(written(key(&mut app, KeyCode::Enter)), renamed);
}

#[test]
fn a_write_answered_for_the_account_left_frees_none_of_the_next_ones_folders() {
    let mut app = with_folders();
    let left = app.session.clone().expect("signed in");
    let rename = |id: &str| {
        Action::EditFolders(FolderEdit::Rename {
            id: id.into(),
            name: "Quiet".into(),
        })
    };
    app.update(rename("f1"));
    let shelf = crate::catalogue::Shelf {
        outline: Some(std::sync::Mutex::new(Vec::new())),
        ..Default::default()
    };
    let next = crate::catalogue::Session::sample_with(std::sync::Arc::new(shelf));
    app.update(Action::SessionOpened(next));
    app.update(read_folders(&app, moods()));
    app.update(rename("f2"));
    app.update(Action::FoldersEdited {
        from: left,
        changes: Vec::new(),
        said: None,
    });
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('m'));
    assert!(app.prompt.is_none(), "{:?}", app.prompt);
    let said = app.status.as_deref();
    assert_eq!(said, Some("another change to the folders is still running"));
}

#[test]
fn the_folder_open_closes_once_the_service_deleted_it() {
    let mut app = with_folders();
    let mut outline = moods();
    outline.insert(2, folder("f3", "Spare", Vec::new()));
    app.update(read_folders(&app, outline));
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    let deleted = |app: &App, id: &str| Action::FoldersEdited {
        from: app.session.clone().expect("signed in"),
        changes: vec![Change::Dissolve(id.into())],
        said: Some("folder deleted".into()),
    };
    // Another folder: Spare stays open.
    assert!(app.update(deleted(&app, "f2")).is_none());
    let closed = app.update(deleted(&app, "f3"));
    assert!(
        matches!(closed, Some(Action::CloseCollection)),
        "{closed:?}"
    );
    // For good: forward does not come to it again.
    app.update(closed.expect("its page closes"));
    press(&mut app, KeyCode::Char(']'));
    let section = Showing::Section(sidebar::Section::Playlists);
    assert_eq!(app.showing(), section);
}

#[test]
fn back_does_not_come_to_a_folder_deleted_since_it_was_left() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    let heading = |app: &mut App| {
        let screen = drawn(app);
        screen.lines().next().unwrap_or_default().to_owned()
    };
    assert!(heading(&mut app).contains("Moods"));
    app.update(Action::GoToSection(sidebar::Section::Settings));
    app.update(Action::GoToSection(sidebar::Section::Playlists));
    app.update(Action::FoldersEdited {
        from: app.session.clone().expect("signed in"),
        changes: vec![Change::Dissolve("f1".into())],
        said: None,
    });
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('['));
        let heading = heading(&mut app);
        assert!(!heading.contains("Moods"), "{heading}");
    }
}

#[test]
fn tab_in_the_new_playlist_prompt_makes_it_a_folder_in_the_folder_open_and_back() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('N'));
    let text = drawn(&mut app);
    assert!(text.contains("Tab for a folder"), "{text}");
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "Spare");
    let text = drawn(&mut app);
    assert!(
        text.contains("New folder") && text.contains("Spare"),
        "{text}"
    );
    let made = |name: &str, parent: Option<&str>| FolderEdit::Create {
        name: name.into(),
        parent: parent.map(String::from),
        filing: None,
    };
    assert_eq!(written(key(&mut app, KeyCode::Enter)), made("Spare", None));

    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('N'));
    typed(&mut app, "Deep");
    press(&mut app, KeyCode::Tab);
    let text = drawn(&mut app);
    assert!(text.contains("New folder in Moods"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = drawn(&mut app);
    assert!(
        text.contains("New playlist") && text.contains("Deep"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        written(key(&mut app, KeyCode::Enter)),
        made("Deep", Some("f1"))
    );

    // A service without folders has the prompt make a playlist only,
    // and at the top: the folder still open is none of its own.
    app.session = Some(sample_session());
    press(&mut app, KeyCode::Char('N'));
    press(&mut app, KeyCode::Tab);
    let text = drawn(&mut app);
    assert!(
        text.contains("New playlist") && !text.contains("Tab for"),
        "{text}"
    );
    assert!(!text.contains("New playlist in"), "{text}");
}

#[test]
fn tab_in_a_folder_gone_from_the_library_makes_the_new_folder_at_the_top() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    app.update(read_folders(&app, vec![filed("p1"), filed("p5")]));
    press(&mut app, KeyCode::Char('N'));
    typed(&mut app, "Deep");
    press(&mut app, KeyCode::Tab);
    let text = drawn(&mut app);
    assert!(
        text.contains("New folder") && !text.contains("New folder in"),
        "{text}"
    );
    let made = FolderEdit::Create {
        name: "Deep".into(),
        parent: None,
        filing: None,
    };
    assert_eq!(written(key(&mut app, KeyCode::Enter)), made);
}

#[test]
fn n_in_a_folder_makes_the_new_playlist_there_and_at_the_top_outside_one() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('N'));
    typed(&mut app, "Top");
    let text = drawn(&mut app);
    assert!(
        text.contains("New playlist") && !text.contains("New playlist in"),
        "{text}"
    );
    let at_top = key(&mut app, KeyCode::Enter);
    let made = matches!(
        &at_top,
        Some(Action::Edit(playlistedit::Edit::Create { name, then_add: None })) if name == "Top"
    );
    assert!(made, "{at_top:?}");

    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('N'));
    typed(&mut app, "Deep");
    let text = drawn(&mut app);
    assert!(text.contains("New playlist in Moods"), "{text}");
    // Tab and back keeps the folder, as a new folder goes in it too.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    let text = drawn(&mut app);
    assert!(
        text.contains("New playlist in Moods") && text.contains("Deep"),
        "{text}"
    );
    let in_moods = FolderEdit::NewPlaylist {
        name: "Deep".into(),
        folder: "f1".into(),
        into: "Moods".into(),
    };
    let asked = key(&mut app, KeyCode::Enter);
    assert_eq!(written(asked.clone()), in_moods);

    // Filing it is a write to the folders: one at a time.
    app.update(asked.expect("asked"));
    press(&mut app, KeyCode::Char('N'));
    typed(&mut app, "Late");
    assert!(key(&mut app, KeyCode::Enter).is_none());
    let text = drawn(&mut app);
    assert!(
        text.contains("New playlist in Moods") && text.contains("Late"),
        "{text}"
    );
}

#[test]
fn a_folder_gone_before_enter_has_the_new_playlist_or_folder_made_at_the_top() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    let gone = |app: &mut App| app.update(read_folders(app, vec![filed("p1"), filed("p5")]));
    press(&mut app, KeyCode::Char('N'));
    typed(&mut app, "Deep");
    gone(&mut app);
    let asked = key(&mut app, KeyCode::Enter);
    let made = matches!(
        &asked,
        Some(Action::Edit(playlistedit::Edit::Create { name, then_add: None })) if name == "Deep"
    );
    assert!(made, "{asked:?}");

    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('N'));
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "Deep");
    gone(&mut app);
    let at_top = FolderEdit::Create {
        name: "Deep".into(),
        parent: None,
        filing: None,
    };
    assert_eq!(written(key(&mut app, KeyCode::Enter)), at_top);
}

#[test]
fn tab_in_a_prompt_waiting_for_a_y_keeps_the_folder_as_any_other_key_does() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('D'));
    assert!(app.prompt.is_some());
    assert!(key(&mut app, KeyCode::Tab).is_none() && app.prompt.is_none());
}

fn moved(entry: Entry, title: &str, into: Option<(&str, &str)>) -> FolderEdit {
    FolderEdit::Move {
        entry,
        title: title.into(),
        folder: into.map(|(id, _)| id.into()),
        into: into.map(|(_, path)| path.into()),
    }
}

#[test]
fn f_asks_which_folder_a_playlist_goes_in_by_path_and_moves_it_there() {
    let mut app = with_folders();
    assert_eq!(lit(&app).as_deref(), Some("Road"));
    press(&mut app, KeyCode::Char('f'));
    let text = drawn(&mut app);
    let rows = ["Move \"Road\" to a folder", "No folder ✓", "New folder"];
    for row in rows.iter().chain(&["Moods / Calm", "Search a folder"]) {
        assert!(text.contains(row), "{row}:\n{text}");
    }
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    let road = || Entry::Playlist("p1".into());
    let into_moods = moved(road(), "Road", Some(("f1", "Moods")));
    assert_eq!(written(key(&mut app, KeyCode::Enter)), into_moods);

    // Rain, in Moods, is ticked there; a search finds Calm.
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(lit(&app).as_deref(), Some("Rain"));
    press(&mut app, KeyCode::Char('f'));
    let text = drawn(&mut app);
    assert!(
        text.contains("Moods ✓") && !text.contains("No folder ✓"),
        "{text}"
    );
    press(&mut app, KeyCode::Char('/'));
    typed(&mut app, "calm");
    let text = drawn(&mut app);
    assert!(
        text.contains("Moods / Calm") && !text.contains("Moods ✓"),
        "{text}"
    );
    assert!(!text.contains("No matches"), "{text}");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    let rain = Entry::Playlist("p2".into());
    let into_calm = moved(rain, "Rain", Some(("f2", "Moods / Calm")));
    assert_eq!(written(key(&mut app, KeyCode::Enter)), into_calm);

    press(&mut app, KeyCode::Char('f'));
    press(&mut app, KeyCode::Char('/'));
    typed(&mut app, "zz");
    let text = drawn(&mut app);
    assert!(text.contains("No matches"), "{text}");
    // Out of the box, then the search; the folder it is in already
    // writes nothing.
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    assert!(key(&mut app, KeyCode::Enter).is_none() && app.prompt.is_none());
    press(&mut app, KeyCode::Char('f'));
    let out = moved(Entry::Playlist("p2".into()), "Rain", None);
    assert_eq!(written(key(&mut app, KeyCode::Enter)), out);
}

/// The list `f` opens over Rain, in Moods, searched for `text`.
fn searched_for(text: &str) -> App {
    let mut app = with_folders();
    // Ahead of Calm in the list, and holding its letters in the same
    // order: a search for it finds both.
    let mut outline = moods();
    outline.insert(0, folder("f3", "Classical Moods", Vec::new()));
    app.update(read_folders(&app, outline));
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    for code in "lf/".chars().chain(text.chars()) {
        press(&mut app, KeyCode::Char(code));
    }
    app
}

#[test]
fn enter_after_a_search_moves_the_playlist_to_the_first_folder_found() {
    // It took the playlist out of its folder: the way out of every folder
    // stayed on top of what the search found, under the cursor.
    let mut app = searched_for("calm");
    let text = drawn(&mut app);
    assert!(text.contains("Moods / Calm"), "{text}");
    for row in ["No folder", "New folder"] {
        assert!(!text.contains(row), "{row}:\n{text}");
    }
    let into_calm = moved(
        Entry::Playlist("p2".into()),
        "Rain",
        Some(("f2", "Moods / Calm")),
    );
    assert_eq!(written(key(&mut app, KeyCode::Enter)), into_calm);
}

#[test]
fn enter_on_a_folder_search_that_finds_none_moves_nothing_and_keeps_the_list() {
    use crate::shell::geometry;
    let mut app = searched_for("zz");
    assert!(key(&mut app, KeyCode::Enter).is_none());
    let buf = geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, &mut app));
    let text = geometry::text(&buf);
    assert!(text.contains("Move \"Rain\" to a folder"), "{text}");
    let none = geometry::find(&buf, "No matches").expect(&text);
    let lit = buf[(none.start, none.row)].bg == app.palette.selection;
    assert!(!lit, "no row to pick:\n{text}");
    // Rubbed out, the search gives back every row.
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    let text = drawn(&mut app);
    assert!(
        text.contains("No folder") && text.contains("New folder"),
        "{text}"
    );
}

#[test]
fn a_folder_search_wider_than_the_terminal_shows_its_end_and_the_cursor() {
    let mut app = searched_for(&format!("{}end", "moods ".repeat(10)));
    for width in [100, 76, 75, 50] {
        let text = drawn_at(&mut app, width);
        assert!(text.contains("end█ │"), "{width}: {text}");
    }
    assert!(drawn_at(&mut app, 50).contains("Search: …"));
}

#[test]
fn f_with_no_folder_to_move_to_offers_a_new_one_whatever_is_typed() {
    // No box to search them in is drawn then, so nothing would say why
    // the rows went.
    let mut app = with_folders();
    app.update(read_folders(&app, Vec::new()));
    for code in "f/m".chars() {
        press(&mut app, KeyCode::Char(code));
    }
    let text = drawn(&mut app);
    assert!(
        text.contains("New folder") && !text.contains("No matches"),
        "{text}"
    );
}

#[test]
fn f_on_a_folder_leaves_out_itself_and_those_inside_it_and_new_folder_files_it_in_one() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('f'));
    let text = drawn(&mut app);
    assert!(text.contains("Move \"Moods\" to a folder"), "{text}");
    assert!(
        text.contains("No folder ✓") && !text.contains("Calm"),
        "{text}"
    );
    // At the top already.
    assert!(key(&mut app, KeyCode::Enter).is_none() && app.prompt.is_none());

    press(&mut app, KeyCode::Char('f'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    let text = drawn(&mut app);
    assert!(text.contains("Move \"Moods\" to a new folder"), "{text}");
    // Esc goes back to the list rather than out.
    press(&mut app, KeyCode::Esc);
    assert!(drawn(&mut app).contains("No folder ✓"));
    press(&mut app, KeyCode::Enter);
    typed(&mut app, "Outer");
    let filed = FolderEdit::Create {
        name: "Outer".into(),
        parent: None,
        filing: Some(Entry::Folder("f1".into())),
    };
    assert_eq!(written(key(&mut app, KeyCode::Enter)), filed);
}

#[test]
fn f_says_why_when_what_is_in_hand_cannot_go_in_a_folder() {
    let mut app = with_folders();
    let mut playlists: Vec<_> = app.playlists.clone();
    playlists.push(playlist("mix:7", "Daily"));
    app.update(Action::PlaylistsLoaded(playlists));
    while lit(&app).as_deref() != Some("Daily") {
        press(&mut app, KeyCode::Char('l'));
    }
    press(&mut app, KeyCode::Char('f'));
    assert!(app.prompt.is_none(), "{:?}", app.prompt);
    let said = app.status.as_deref();
    assert_eq!(said, Some("this playlist cannot go in a folder"));

    app.session = Some(sample_session());
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('f'));
    assert!(app.prompt.is_none(), "{:?}", app.prompt);
    let said = app.status.as_deref();
    assert_eq!(said, Some(crate::catalogue::NO_FOLDER_EDITS));
}

#[test]
fn a_playlist_deleted_or_unfollowed_leaves_its_folder_though_a_reading_still_files_it() {
    let mut app = with_folders();
    app.state.cards = crate::state::CardLayout::List;
    // In no folder: nothing to keep for the readings, which never file it.
    app.update(Action::PlaylistEdited {
        message: "Road deleted".into(),
        uuid: "p1".into(),
        deleted: true,
        count_delta: 0,
    });
    assert!(app.unlisted.is_empty(), "{:?}", app.unlisted);
    app.update(Action::PlaylistEdited {
        message: "Rain deleted".into(),
        uuid: "p2".into(),
        deleted: true,
        count_delta: 0,
    });
    app.update(Action::FollowChanged {
        what: crate::catalogue::Favourable::Playlist("p3".into()),
        name: "Dawn".into(),
        following: false,
    });
    // Followed again, Dusk stays where it is.
    app.update(Action::FollowChanged {
        what: crate::catalogue::Favourable::Playlist("p4".into()),
        name: "Dusk".into(),
        following: true,
    });
    // A listing that trails both, as Apple Music's does.
    app.update(read_folders(&app, moods()));
    // Out of the status line, which names them.
    app.status = None;
    let text = drawn(&mut app);
    assert!(
        text.contains("1 folder") && !text.contains("1 playlist"),
        "{text}"
    );
    // Nor at the top, though the playlists read before still list them.
    assert!(!text.contains("Rain") && !text.contains("Dawn"), "{text}");
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.opened_heading(), "Moods / Calm");
    let text = drawn(&mut app);
    assert!(text.contains("Dusk") && !text.contains("Dawn"), "{text}");
}
