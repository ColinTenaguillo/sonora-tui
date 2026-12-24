use super::*;

/// What `y` asked for, and the request its answer is to name.
fn asked(app: &mut App) -> (crate::domain::Target, String, RequestId) {
    match key(app, KeyCode::Char('y')) {
        Some(Action::Share {
            target,
            title,
            anywhere: None,
            request,
        }) => (target, title, request),
        other => panic!("y asked for {other:?}"),
    }
}

/// What `Y` asked for, and the artist it named.
fn asked_anywhere(app: &mut App) -> (crate::domain::Target, String, String) {
    match key(app, KeyCode::Char('Y')) {
        Some(Action::Share {
            target,
            title,
            anywhere: Some(artist),
            ..
        }) => (target, title, artist),
        other => panic!("Y asked for {other:?}"),
    }
}

#[test]
fn shift_y_asks_for_a_link_on_any_service_naming_who_the_track_or_the_album_is_by() {
    use crate::domain::{Target, Track};
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = Track::sample("Song", "Someone", std::time::Duration::from_secs(1));
    app.tracks = vec![track.clone()];
    let wanted = (
        Target::Track(Box::new(track)),
        "Song".into(),
        "Someone".into(),
    );
    assert_eq!(asked_anywhere(&mut app), wanted);
    // The lookup can take longer than any other message is up.
    super::playback::word_gone(&mut app);
    let screen = drawn(&mut app);
    assert!(
        screen.contains("asking sono.rs for a link to Song"),
        "{screen}"
    );

    let mut app = with_albums(3);
    app.albums[0].artist = "One & Two".into();
    let (target, title, artist) = asked_anywhere(&mut app);
    assert_eq!(target, Target::Album("1".into()));
    assert_eq!(
        (title.as_str(), artist.as_str()),
        ("Album 0", "One & Two"),
        "the line on the card, where no artist has a page"
    );
    app.albums[0].artists = credits(&[("1", "One"), ("2", "Two")]);
    let (.., artist) = asked_anywhere(&mut app);
    assert_eq!(artist, "One", "the first one credited");
}

#[test]
fn a_song_of_the_history_is_asked_for_by_name_as_it_may_be_another_service_s() {
    use crate::domain::{Target, Track};
    // A song of a history saved before the service was kept, and one whose
    // service is known to be another.
    for service in [None, Some("tidal".to_owned())] {
        let mut app = signed_in(sidebar::Section::Tracks);
        let song = Track {
            service,
            ..Track::sample("Song", "Someone", std::time::Duration::from_secs(1))
        };
        assert!(!song.id.0.is_empty());
        app.queue.restore_history(vec![song]);
        press(&mut app, KeyCode::Char('H'));
        let (target, ..) = asked_anywhere(&mut app);
        let Target::Track(asked) = target else {
            panic!("{target:?}");
        };
        assert_eq!((asked.id.0.as_str(), asked.title.as_str()), ("", "Song"));
    }
}

#[test]
fn a_station_has_no_link_on_any_service_either() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let station = music::RadioStation::default();
    app.tracks = vec![crate::catalogue::Session::station_track(&station)];
    assert!(key(&mut app, KeyCode::Char('Y')).is_none());
    assert!(drawn(&mut app).contains("a radio station has no link"));
}

#[test]
fn y_asks_for_a_link_to_the_track_or_the_card_selected() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = crate::domain::Track::sample("Song", "Someone", std::time::Duration::from_secs(1));
    app.tracks = vec![track.clone()];
    let (target, title, _) = asked(&mut app);
    assert_eq!(target, crate::domain::Target::Track(Box::new(track)));
    assert_eq!(title, "Song");
    let mut app = with_albums(3);
    let (target, title, _) = asked(&mut app);
    assert_eq!(target, crate::domain::Target::Album("1".into()));
    assert_eq!(title, "Album 0");
}

#[test]
fn a_link_had_goes_on_the_clipboard_and_is_shown_and_one_refused_says_why() {
    let mut app = with_albums(3);
    let (_, title, request) = asked(&mut app);
    let link = "https://music.test/album/1";
    app.update(Action::Shared {
        request,
        link: Ok((title, link.into())),
    });
    assert_eq!(app.clipboard.as_deref(), Some(link));
    let screen = drawn(&mut app);
    assert!(
        screen.contains("link to Album 0 sent to the clipboard"),
        "{screen}"
    );
    assert!(screen.contains(link), "{screen}");

    let mut app = with_albums(3);
    let (_, _, request) = asked(&mut app);
    app.update(Action::Shared {
        request,
        link: Err("no link to share for that".into()),
    });
    assert_eq!(app.clipboard, None);
    let screen = drawn(&mut app);
    assert!(screen.contains("no link to share for that"), "{screen}");
}

#[test]
fn a_link_too_long_for_the_corner_is_drawn_whole() {
    // At 80 columns the words before it left the link a dozen letters, and
    // a terminal that does not pass the clipboard on has only the screen.
    let shown = |link: &str| {
        let mut app = with_albums(3);
        let (_, title, request) = asked(&mut app);
        let link = Ok((title, link.to_owned()));
        app.update(Action::Shared { request, link });
        drawn_at(&mut app, 80)
    };
    let link = "https://tidal.com/browse/album/123456789";
    let screen = shown(link);
    assert!(screen.contains(link), "on a row of its own:\n{screen}");

    // Wider than the pane beside the sidebar: over as many rows as it takes,
    // with nothing left of the filter box under it.
    let link = "https://open.spotify.com/album/0123456789abcdefghijkl";
    let screen = shown(link);
    let pane = |row: &str| row.chars().skip(28).collect::<String>().trim().to_owned();
    let rows: String = screen.lines().skip(1).take(2).map(pane).collect();
    assert_eq!(rows, link, "{screen}");
}

#[test]
fn a_link_answering_an_earlier_y_than_the_last_is_dropped() {
    // A server makes a share on request, and a quick answer for the
    // second item could be overwritten by a slow one for the first.
    let mut app = with_albums(3);
    let (_, first, earlier) = asked(&mut app);
    press(&mut app, KeyCode::Char('l'));
    let (_, second, later) = asked(&mut app);
    assert_ne!(first, second, "two items asked for");
    let link = |title: String, at: &str| Ok((title, format!("https://music.test/{at}")));
    app.update(Action::Shared {
        request: later,
        link: link(second, "second"),
    });
    app.update(Action::Shared {
        request: earlier,
        link: link(first, "first"),
    });
    assert_eq!(app.clipboard.as_deref(), Some("https://music.test/second"));
    assert!(drawn(&mut app).contains("link to Album 1"));
}
