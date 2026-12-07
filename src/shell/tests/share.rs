use super::*;

/// What `y` asked for, and the request its answer is to name.
fn asked(app: &mut App) -> (crate::domain::Target, String, RequestId) {
    match key(app, KeyCode::Char('y')) {
        Some(Action::Share {
            target,
            title,
            request,
        }) => (target, title, request),
        other => panic!("y asked for {other:?}"),
    }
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
