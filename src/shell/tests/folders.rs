//! Playlists filed in folders, as Spotify, Apple Music and TIDAL keep them.

use super::*;
use crate::library::{Filed, Folder};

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
fn with_folders() -> App {
    let mut app = signed_in(sidebar::Section::Playlists);
    let titles = [("p1", "Road"), ("p2", "Rain"), ("p3", "Dawn")];
    let more = [("p4", "Dusk"), ("p5", "Noon")];
    let playlists = titles.iter().chain(&more).map(|(u, t)| playlist(u, t));
    app.update(Action::PlaylistsLoaded(playlists.collect()));
    let calm = folder("f2", "Calm", vec![filed("p3"), filed("p4")]);
    let moods = folder("f1", "Moods", vec![calm, filed("p2")]);
    app.update(read_folders(&app, vec![filed("p1"), moods, filed("p5")]));
    app
}

#[test]
fn playlists_lists_its_folders_first_and_leaves_the_playlists_filed_in_them_to_their_folders() {
    let mut app = with_folders();
    for list_view in [false, true] {
        app.config.ui.list_view = list_view;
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
fn a_playlist_in_a_folder_is_the_one_the_playlist_keys_act_on_and_a_folder_none() {
    let mut app = with_folders();
    press(&mut app, KeyCode::Char('h'));
    // A folder has no link, nothing to rename and nothing to delete.
    press(&mut app, KeyCode::Char('D'));
    assert!(app.prompt.is_none(), "{:?}", app.prompt);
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
