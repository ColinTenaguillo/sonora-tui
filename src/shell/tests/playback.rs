use super::*;

#[test]
fn no_view_paints_under_the_now_playing_bar() {
    // The pane ends where the bar begins, and every view has its own
    // idea of how much room that leaves. Chasing them one at a time has
    // found three so far, so this walks the lot: whatever is on screen,
    // nothing may reach the bar's rows.
    //
    // Height 40 down to 11: tall enough for everything, short enough
    // that the arithmetic is tight.
    //
    // Home, Explore and Editors' picks say only that they are loading here:
    // the test below fills them.
    for height in [11u16, 12, 16, 20, 28, 40] {
        for section in sidebar::Section::ALL {
            let mut app = signed_in(section);
            app.tracks = (0..30)
                .map(|i| {
                    let mut t = crate::domain::Track::sample(
                        &format!("Track {i}"),
                        "An Artist",
                        std::time::Duration::from_secs(200),
                    );
                    t.id = crate::domain::TrackId::from(i as u64);
                    t
                })
                .collect();
            app.playlists = (0..20)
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
                .collect();
            app.albums = (0..20)
                .map(|i| crate::library::Album {
                    id: (i).to_string(),
                    title: format!("Album {i}"),
                    artist: "An Artist".into(),
                    artists: Vec::new(),
                    year: None,
                    cover: None,
                    track_count: 10,
                    explicit: false,
                    released: None,
                    added: None,
                })
                .collect();
            app.artists = (0..20)
                .map(|i| crate::library::Artist {
                    id: (i).to_string(),
                    name: format!("Artist {i}"),
                    picture: None,
                    added: None,
                })
                .collect();
            assert_clear_of_the_bar(&mut app, height, &format!("{section:?}"));
        }

        // And the views that are not sections: search, an opened album,
        // an artist's page.
        let mut app = signed_in(sidebar::Section::Music);
        app.update(Action::BeginSearch);
        for c in "daft".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        app.update(Action::SearchLoaded(Box::new(some_results())));
        app.search.as_mut().unwrap().typing = false;
        // Another search out, which the row above the tabs says.
        app.search.as_mut().unwrap().pending = true;
        for tab in 0..searchview::Tab::ALL.len() {
            app.search.as_mut().unwrap().tab = tab;
            assert_clear_of_the_bar(&mut app, height, &format!("search tab {tab}"));
        }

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
        let request = open_request(&app);
        app.update(Action::ArtistLoaded {
            request,
            page: Box::new(crate::library::ArtistPage {
                id: (0).to_string(),
                fans: None,
                kind: crate::library::PageKind::Artist,
                name: "Daft Punk".into(),
                picture: None,
                about: None,
                rail: None,
                top_tracks: some_tracks(&["One", "Two", "Three"]),
                more_tracks: true,
                albums: (0..4)
                    .map(|i| crate::library::Album {
                        id: (i).to_string(),
                        title: format!("Album {i}"),
                        artist: "Daft Punk".into(),
                        artists: Vec::new(),
                        year: None,
                        cover: None,
                        track_count: 10,
                        explicit: false,
                        released: None,
                        added: None,
                    })
                    .collect(),
                similar: Vec::new(),
                bio: None,
                singles: Vec::new(),
                playlists: Vec::new(),
                releases: None,
                appears_on: Vec::new(),
            }),
        });
        assert_clear_of_the_bar(&mut app, height, "artist page");
        // And its biography, which goes down the pane.
        let lines: Vec<String> = (0..60).map(|n| format!("Line {n}")).collect();
        app.artist.page.as_mut().unwrap().bio = Some(lines.join("\n").into());
        press(&mut app, KeyCode::Char('b'));
        assert_clear_of_the_bar(&mut app, height, "artist biography");
    }
}

#[test]
fn no_page_of_rows_paints_under_the_now_playing_bar_whatever_the_height() {
    // The pane's edge cuts the last row, at another line of it for each
    // height. A row drawn past the edge shows only at the heights that put
    // text of it on the bar: its heading, a link, a card's title or artist.
    let row = |i| home::Row {
        more: None,
        heading: format!("Row {i}"),
        kind: match i {
            1 => crate::browse::RowKind::Links,
            _ => crate::browse::RowKind::Carousel,
        },
        cards: (0..6)
            .map(|c| carousel::Card::new(format!("R{i} C{c}"), "An Artist"))
            .collect(),
        state: carousel::CarouselState::default(),
        stations: false,
    };
    let rows = || (0..6).map(row).collect();
    let mut music = signed_in(sidebar::Section::Music);
    music.home.rows = rows();
    let mut explore = signed_in(sidebar::Section::Explore);
    explore.explore.rows = rows();
    let mut picks = signed_in(sidebar::Section::Picks);
    picks.picks.rows = rows();
    // Opened from a card, with its name above the rows.
    let mut opened = signed_in(sidebar::Section::Explore);
    opened.opened_page = Some(home::HomeState {
        heading: Some("Rock".into()),
        rows: rows(),
        ..Default::default()
    });
    for (what, mut app) in [
        ("Home", music),
        ("Explore", explore),
        ("Editors' picks", picks),
        ("an opened page", opened),
    ] {
        let page = drawn(&mut app);
        assert!(page.contains("R0 C0"), "{what} without its rows:\n{page}");
        for height in 12..=40 {
            assert_clear_of_the_bar(&mut app, height, what);
        }
    }
}

#[test]
fn a_track_that_fails_to_start_is_taken_out_of_the_bar() {
    // The bar is filled the moment a track is chosen so the keypress has
    // a visible effect. When TIDAL then answers 500 — which it did, three
    // requests at once — the cover and title of a track that never
    // started were left sitting there looking like it was playing.
    let mut app = App::default();
    let track = crate::domain::Track::sample(
        "Never Started",
        "An Artist",
        std::time::Duration::from_secs(200),
    );
    let id = track.id.clone();
    app.now_playing.track = Some(track);
    app.now_playing.playing = true;

    app.update(Action::PlaybackFailed {
        id,
        message: "500 from /tracks/0/playbackinfopostpaywall".into(),
    });

    assert!(app.now_playing.track.is_none(), "the bar is cleared");
    assert!(
        !app.now_playing.playing,
        "and it does not claim to be playing"
    );
    assert!(
        app.status.as_deref().is_some_and(|s| s.contains("500")),
        "the failure is reported: {:?}",
        app.status
    );
}

#[test]
fn a_late_failure_does_not_clear_a_track_that_has_since_started() {
    // Choose one track, then another before the first request returns:
    // the first one's failure must not wipe the second from the bar.
    let mut app = App::default();
    let first = crate::domain::Track::sample("First", "A", std::time::Duration::ZERO);
    let stale_id = first.id;

    let mut second = crate::domain::Track::sample("Second", "B", std::time::Duration::ZERO);
    second.id = crate::domain::TrackId(format!("{}-later", stale_id.0));
    app.now_playing.track = Some(second);

    app.update(Action::PlaybackFailed {
        id: stale_id,
        message: "500".into(),
    });

    assert_eq!(
        app.now_playing.track.as_ref().map(|t| t.title.as_str()),
        Some("Second"),
        "the track now playing is untouched"
    );
}

#[test]
fn a_new_stream_starts_the_progress_bar_at_the_beginning() {
    // The previous track's position used to survive into the next one.
    // If that track was the longer of the two, the ratio saturated and
    // the bar was drawn full over a track seven seconds in.
    let mut app = App::default();
    app.now_playing.position = std::time::Duration::from_secs(400);

    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::High,
    }));

    assert_eq!(
        app.now_playing.position,
        std::time::Duration::ZERO,
        "a stream that just started is at its beginning"
    );
}

#[test]
fn the_quality_badge_shows_the_delivered_bit_depth() {
    // The decoder cannot report bit depth, so it is threaded from the
    // playback-info response through Cmd::Play. If that ever breaks, the
    // badge silently drops to "44.1kHz" and stops confirming hi-res.
    let mut app = App::default();
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: Some(24),
        sample_rate: 44_100,
        delivered: crate::domain::Quality::HiResLossless,
    }));
    assert_eq!(app.now_playing.quality.as_deref(), Some("24-bit 44.1kHz"));
}

#[test]
fn the_badge_follows_the_track_playing_into_its_new_stream_and_the_listen_goes_on() {
    use crate::playback::PlaybackEvent;
    use std::time::Duration;
    let mut app = App::default();
    app.now_playing.track = Some(crate::domain::Track::sample(
        "t",
        "a",
        Duration::from_secs(200),
    ));
    app.update(Action::Playback(PlaybackEvent::Started {
        id: None,
        bit_depth: Some(24),
        sample_rate: 96_000,
        delivered: crate::domain::Quality::HiResLossless,
    }));
    app.update(Action::Playback(PlaybackEvent::Position(
        Duration::from_secs(70),
    )));
    // When it began and how far it got: a new listen starts at another time.
    let listen = format!("{:?}", app.listen);
    assert!(app.listen.is_some());
    // The word of a stream the engine has since left is not this one's.
    let id = |app: &App| app.now_playing.track.as_ref().map(|t| t.id.clone());
    let stream = |id| {
        Action::Playback(PlaybackEvent::Stream {
            id,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::High,
        })
    };
    app.update(stream(crate::domain::TrackId::from("left")));
    assert_eq!(app.now_playing.quality.as_deref(), Some("24-bit 96.0kHz"));
    app.update(stream(id(&app).unwrap()));
    assert_eq!(app.now_playing.quality.as_deref(), Some("44.1kHz"));
    assert_eq!(
        app.now_playing.tier,
        crate::shell::nowplaying::Tier::Low,
        "lossy"
    );
    assert_eq!(
        app.now_playing.position,
        Duration::from_secs(70),
        "where it was"
    );
    assert_eq!(format!("{:?}", app.listen), listen, "the same listen");
}

#[test]
fn the_quality_badge_omits_bit_depth_when_unknown() {
    let mut app = App::default();
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::High,
    }));
    assert_eq!(app.now_playing.quality.as_deref(), Some("44.1kHz"));
}

#[test]
fn a_track_is_announced_once_when_it_starts_and_only_with_notifications_on() {
    use std::time::Duration;
    let track = |id: u64, title: &str| crate::domain::Track {
        id: crate::domain::TrackId::from(id),
        album: "Album".into(),
        cover: Some("https://covers.example/a.jpg".into()),
        ..crate::domain::Track::sample(title, "Someone", Duration::from_secs(200))
    };
    let mut app = App::default();
    app.now_playing.track = Some(track(1, "First"));
    app.now_playing.playing = true;

    assert_eq!(app.track_to_announce(), None, "off by default");

    app.config.ui.notifications = true;
    let notice = app.track_to_announce().expect("the track that plays");
    assert_eq!(
        (notice.title.as_str(), notice.artist.as_str()),
        ("First", "Someone")
    );
    assert_eq!(notice.album, "Album");
    assert_eq!(
        notice.cover.as_deref(),
        Some("https://covers.example/a.jpg")
    );
    assert_eq!(app.track_to_announce(), None, "said once");

    // Pausing and resuming is the same track still.
    app.now_playing.playing = false;
    assert_eq!(app.track_to_announce(), None);
    app.now_playing.playing = true;
    assert_eq!(app.track_to_announce(), None);

    // The next one is loaded before it plays: nothing until it does.
    app.now_playing.track = Some(track(2, "Second"));
    app.now_playing.playing = false;
    assert_eq!(app.track_to_announce(), None);
    app.now_playing.playing = true;
    assert_eq!(
        app.track_to_announce().map(|n| n.title),
        Some("Second".to_owned())
    );
}

#[test]
fn a_track_without_a_duration_takes_the_streams() {
    use std::time::Duration;
    let mut app = App::default();
    app.now_playing.track = Some(crate::domain::Track::sample("t", "a", Duration::ZERO));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Length {
        id: None,
        duration: Duration::from_secs(200),
    }));
    assert_eq!(
        app.now_playing.track.as_ref().unwrap().duration,
        Duration::from_secs(200)
    );
    // Another track's, a stream opened before this one was chosen, is
    // not this one's.
    app.now_playing.track = Some(crate::domain::Track::sample("t", "a", Duration::ZERO));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Length {
        id: Some(crate::domain::TrackId::from("another")),
        duration: Duration::from_secs(300),
    }));
    assert!(app.now_playing.track.as_ref().unwrap().duration.is_zero());
    // One that knows its own keeps it: the card's figure is the
    // catalogue's, the stream's can be a second off.
    app.now_playing.track = Some(crate::domain::Track::sample(
        "t",
        "a",
        Duration::from_secs(100),
    ));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Length {
        id: None,
        duration: Duration::from_secs(200),
    }));
    assert_eq!(
        app.now_playing.track.as_ref().unwrap().duration,
        Duration::from_secs(100)
    );
}

#[test]
fn no_sample_rate_means_no_badge() {
    // A local file reports none, and "0.0kHz" is not a quality.
    let mut app = App::default();
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 0,
        delivered: crate::domain::Quality::Lossless,
    }));
    assert_eq!(app.now_playing.quality, None);
}

#[test]
fn the_quality_badge_keeps_the_half_rates_exact() {
    // HE-AAC decodes to 22050 Hz here: one decimal rounds it to "22.1",
    // which is not a rate that exists. Whole rates keep their ".0".
    for (rate, label) in [
        (22_050, "22.05kHz"),
        (44_100, "44.1kHz"),
        (48_000, "48.0kHz"),
    ] {
        let mut app = App::default();
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: rate,
            delivered: crate::domain::Quality::Low,
        }));
        assert_eq!(app.now_playing.quality.as_deref(), Some(label));
    }
}

#[test]
fn r_in_the_queue_starts_the_radio_of_the_selected_entry() {
    // The queue is a list like any other: R over one of its rows starts
    // that track's radio, not the playing track's.
    let mut app = signed_in(sidebar::Section::Tracks);
    let mut a = crate::domain::Track::sample("Playing", "A", std::time::Duration::from_secs(1));
    a.id = crate::domain::TrackId::from(1);
    let mut b = crate::domain::Track::sample("Queued", "B", std::time::Duration::from_secs(1));
    b.id = crate::domain::TrackId::from(2);
    app.queue.start_context(vec![a.clone(), b], 0, None);
    app.now_playing.track = Some(a);
    app.last_main_height = 40;
    key(&mut app, KeyCode::Char('Q'));
    assert_eq!(app.showing(), Showing::Queue, "the queue is up");

    app.queue_list.selected = 1;
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('R')),
            Some(Action::PlayTrackRadio)
        ),
        "R offers the radio"
    );
    assert_eq!(
        app.track_radio(),
        Some(crate::domain::TrackId::from(2)),
        "the selected row's, not the playing one's"
    );
    app.update(Action::PlayTrackRadio);
    assert_eq!(
        app.open.as_ref().map(|o| o.title.as_str()),
        Some("Queued Radio")
    );
    assert!(
        matches!(
            app.open.as_ref().and_then(|o| o.target.clone()),
            Some(Collection::Radio(ref seed)) if seed.0 == "2"
        ),
        "and the loop fetches the station on that seed"
    );
}

#[test]
fn r_on_an_album_a_playlist_or_an_artist_starts_its_radio() {
    let radio_of = |app: &App| match app.open.as_ref().and_then(|o| o.target.clone()) {
        Some(Collection::CollectionRadio { seed, id }) => Some((seed, id)),
        _ => None,
    };

    // An album: its radio, under its name and cover.
    let mut app = with_albums(2);
    app.albums[0].cover = Some("https://covers.example/1.jpg".into());
    let asked = key(&mut app, KeyCode::Char('R'));
    assert!(
        matches!(asked, Some(Action::PlayCollectionRadio)),
        "{asked:?}"
    );
    app.update(Action::PlayCollectionRadio);
    let text = drawn(&mut app);
    assert!(text.contains("Album 0 Radio"), "{text}");
    let open = app.open.as_ref().expect("a radio is open");
    assert_eq!(open.cover.as_deref(), Some("https://covers.example/1.jpg"));
    assert!(!open.round_cover);
    assert_eq!(radio_of(&app), Some((music::RadioSeed::Album, "1".into())));

    // On the home page, the card under the cursor before the track that
    // is playing, as for every other key.
    let mut app = home_with_a_carousel_row();
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Playing",
        "Someone",
        std::time::Duration::from_secs(60),
    ));
    let asked = key(&mut app, KeyCode::Char('R')).expect("R offers it");
    app.update(asked);
    assert_eq!(radio_of(&app), Some((music::RadioSeed::Album, "0".into())));

    // A service with no radio: nothing to open, for a card or a track.
    let mut app = home_with_a_carousel_row();
    app.session = Some(crate::catalogue::Session::sample_without_radio());
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Playing",
        "Someone",
        std::time::Duration::from_secs(60),
    ));
    assert!(key(&mut app, KeyCode::Char('R')).is_none());
    app.home.rows.clear();
    assert!(key(&mut app, KeyCode::Char('R')).is_none());

    // A playlist.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![crate::library::Playlist::sample("Road", 3)];
    let uuid = app.playlists[0].uuid.clone();
    let asked = key(&mut app, KeyCode::Char('R')).expect("R offers it");
    app.update(asked);
    assert_eq!(radio_of(&app), Some((music::RadioSeed::Playlist, uuid)));

    // An artist, round as the artist's picture is.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: "7".into(),
        name: "Daft Punk".into(),
        picture: None,
        added: None,
    }];
    let asked = key(&mut app, KeyCode::Char('R')).expect("R offers it");
    app.update(asked);
    assert_eq!(radio_of(&app), Some((music::RadioSeed::Artist, "7".into())));
    let text = drawn(&mut app);
    assert!(text.contains("Daft Punk Radio"), "{text}");
    assert!(app.open.as_ref().is_some_and(|o| o.round_cover));
}

#[test]
fn back_and_forward_walk_the_history_both_ways() {
    // Escape only ever went back. These are the two arrows: a run of
    // sections and opened views, stepped through in both directions.
    let mut app = with_albums(3);
    let first = app.sidebar.section();

    // Two moves through the nav, then into an album.
    app.update(Action::SidebarNext);
    let second = app.sidebar.section();
    app.update(Action::SidebarPrevious);
    assert_eq!(app.sidebar.section(), first, "back where we started");

    // Back through both moves.
    app.update(Action::GoBack);
    assert_eq!(app.sidebar.section(), second, "one step back");
    app.update(Action::GoBack);
    assert_eq!(app.sidebar.section(), first, "and another");

    // Forward again, the same way.
    app.update(Action::GoForward);
    assert_eq!(app.sidebar.section(), second, "one step forward");
    app.update(Action::GoForward);
    assert_eq!(app.sidebar.section(), first, "and back to where we were");

    // Past the end of either stack is a no-op rather than a panic.
    for _ in 0..5 {
        app.update(Action::GoForward);
    }
    assert_eq!(app.sidebar.section(), first);
}

#[test]
fn the_history_does_not_grow_without_end() {
    // Every move through the nav is a step, so a session spent walking
    // the sidebar would otherwise keep every one of them.
    let mut app = with_albums(3);
    for _ in 0..(App::HISTORY * 3) {
        app.update(Action::SidebarNext);
        app.update(Action::SidebarPrevious);
    }
    assert!(
        app.back.len() <= App::HISTORY,
        "the history is capped, got {}",
        app.back.len()
    );
    // And the recent end is what was kept: back still works.
    let before = app.sidebar.section();
    app.update(Action::GoBack);
    assert_ne!(
        app.sidebar.section(),
        before,
        "the newest step is still there"
    );
}

/// The engine says the track playing has played out.
fn finished() -> Action {
    Action::Playback(crate::playback::PlaybackEvent::Finished(None))
}

#[test]
fn a_finished_track_asks_for_the_next_one() {
    // The whole point: an album used to stop after the track that was
    // started, because nothing moved the queue on.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two", "Three"]), 0);

    let next = app.update(finished());
    assert!(
        matches!(next, Some(Action::PlayQueued)),
        "the queue moves on and asks for the track"
    );
    assert_eq!(app.queue.current().unwrap().title, "Two");
}

#[test]
fn the_last_track_of_a_queue_stops_rather_than_looping() {
    let mut app = signed_in(sidebar::Section::Tracks);
    // Without autoplay: with it, the end of the queue is followed.
    app.config.playback.autoplay = false;
    app.queue = crate::playback::Queue::new(some_tracks(&["Only"]), 0);
    app.now_playing.playing = true;

    let next = app.update(finished());
    assert!(next.is_none(), "nothing follows the last track");
    assert!(!app.now_playing.playing, "and the player stops");
}

#[test]
fn n_and_p_step_through_the_queue() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two", "Three"]);
    app.queue = crate::playback::Queue::new(app.tracks.clone(), 0);

    assert!(matches!(
        key(&mut app, KeyCode::Char('n')),
        Some(Action::QueueNext)
    ));
    assert!(matches!(
        app.update(Action::QueueNext),
        Some(Action::PlayQueued)
    ));
    assert_eq!(app.queue.current().unwrap().title, "Two");

    assert!(matches!(
        key(&mut app, KeyCode::Char('p')),
        Some(Action::QueuePrevious)
    ));
    assert!(matches!(
        app.update(Action::QueuePrevious),
        Some(Action::PlayQueued)
    ));
    assert_eq!(app.queue.current().unwrap().title, "One");
}

#[test]
fn the_modes_survive_a_track_that_fails_to_start() {
    // They used to be copied into the bar, and clearing the bar after a
    // failed track dropped the copy while the queue kept the real one —
    // so shuffle went grey on the next song while still being on.
    use crate::playback::Repeat;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two"]);
    app.queue = crate::playback::Queue::new(app.tracks.clone(), 0);
    app.update(Action::ToggleShuffle);
    app.update(Action::CycleRepeat);
    assert!(app.queue.shuffled());
    assert_eq!(app.queue.repeat, Repeat::All);

    // A track is chosen, and its request fails.
    let id = app.tracks[0].id.clone();
    app.now_playing.track = Some(app.tracks[0].clone());
    app.update(Action::PlaybackFailed {
        id,
        message: "nope".into(),
    });

    assert!(app.queue.shuffled(), "shuffle is still on");
    assert_eq!(app.queue.repeat, Repeat::All, "and so is repeat");

    // The next track starts, which is where the grey showed up.
    app.now_playing.track = Some(app.tracks[1].clone());

    // What the bar draws comes from the queue, not from a copy that the
    // reset above would have cleared.
    assert_shuffle_and_repeat_lit(&mut app, "after a failed track");
}

#[test]
fn z_on_a_playlist_shuffles_it_and_leaves_every_other_song_to_come() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let titles: Vec<String> = (100..300).map(|n| format!("T{n}")).collect();
    let songs = some_tracks(&titles.iter().map(String::as_str).collect::<Vec<_>>());
    app.queue.start_context(songs, 0, None);

    let shuffle = key(&mut app, KeyCode::Char('z')).expect("z shuffles");
    app.update(shuffle);
    let mut heard = vec![app.queue.current().expect("playing").title.clone()];
    assert_eq!(heard, ["T100"], "the song playing plays on");
    while let Some(next) = app.queue.next() {
        heard.push(next.title.clone());
    }
    assert_ne!(heard, titles, "shuffled");
    heard.sort();
    assert_eq!(heard, titles, "every one of them heard, once");
}

#[test]
fn z_and_r_reach_shuffle_and_repeat() {
    use crate::playback::Repeat;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two", "Three"]), 0);

    assert!(matches!(
        key(&mut app, KeyCode::Char('z')),
        Some(Action::ToggleShuffle)
    ));
    app.update(Action::ToggleShuffle);
    assert!(app.queue.shuffled(), "shuffle is on");
    app.update(Action::ToggleShuffle);
    assert!(!app.queue.shuffled(), "and off again");

    assert!(matches!(
        key(&mut app, KeyCode::Char('r')),
        Some(Action::CycleRepeat)
    ));
    app.update(Action::CycleRepeat);
    assert_eq!(app.queue.repeat, Repeat::All);
    app.update(Action::CycleRepeat);
    assert_eq!(app.queue.repeat, Repeat::One);
    app.update(Action::CycleRepeat);
    assert_eq!(app.queue.repeat, Repeat::Off, "back round");
}

#[test]
fn changing_the_quality_moves_through_every_tier() {
    // Four tiers, wrapping: a list that stops at the ends needs two
    // keys to walk, which is more chrome than one setting is worth.
    let mut app = on_setting(settings::Setting::Quality);
    app.config
        .audio
        .set_quality(crate::domain::Quality::HiResLossless);
    // `config_path` is None in tests, so nothing is written: an
    // earlier version of this test saved through the real path and
    // left this machine's quality on LOW.
    assert!(app.config_path.is_none());

    let mut seen = vec![app.config.audio.quality()];
    for _ in 0..settings::QUALITIES.len() - 1 {
        app.update(Action::CarouselNext);
        seen.push(app.config.audio.quality());
    }
    assert_eq!(seen, settings::QUALITIES, "best first, then down the list");

    // And round, so the best tier is never more than one key away.
    app.update(Action::CarouselNext);
    assert_eq!(
        app.config.audio.quality(),
        crate::domain::Quality::HiResLossless
    );

    // The other way too.
    app.update(Action::CarouselPrevious);
    assert_eq!(app.config.audio.quality(), crate::domain::Quality::Low);
}

#[test]
fn the_volume_steps_and_stops_at_both_ends() {
    // A step rather than a wrap: turning the volume up past full and
    // round to silence is not what anyone means by the key.
    let mut app = on_setting(settings::Setting::Volume);
    app.config.audio.volume = 1.0;

    assert!(matches!(
        app.update(Action::CarouselNext),
        Some(Action::SetVolume(_))
    ));
    assert_eq!(app.config.audio.volume, 1.0, "full is as loud as it goes");

    // Down to nothing, and no further.
    for _ in 0..40 {
        app.update(Action::CarouselPrevious);
    }
    assert_eq!(app.config.audio.volume, 0.0, "and silence is the floor");

    // One press back up is audible rather than nothing.
    app.update(Action::CarouselNext);
    assert!(
        app.config.audio.volume > 0.0,
        "a press must move it, got {}",
        app.config.audio.volume
    );
}

#[test]
fn changing_the_volume_reaches_the_player() {
    // A level you cannot hear yourself setting is one you set by
    // guessing, so the change is sent on rather than waiting for the
    // next track. So is the quality, for the track playing.
    let mut app = on_setting(settings::Setting::Volume);
    let sent = app.update(Action::CarouselPrevious);
    assert!(
        matches!(sent, Some(Action::SetVolume(v)) if v == app.config.audio.volume),
        "the new level is handed on, got {sent:?}"
    );
    app.muted = true;
    let sent = app.update(Action::CarouselPrevious);
    assert!(
        matches!(sent, Some(Action::SetVolume(v)) if v == app.config.audio.volume),
        "and heard again once muted, got {sent:?}"
    );

    app.settings.previous(); // back to Quality
    assert!(matches!(
        app.update(Action::CarouselNext),
        Some(Action::Retune(settings::Setting::Quality))
    ));
}

#[test]
fn toggling_pause_flips_what_the_bar_shows_until_the_engine_says_otherwise() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.now_playing.playing = true;
    assert!(app.update(Action::TogglePause).is_none());
    assert!(!app.now_playing.playing);
    app.update(Action::TogglePause);
    assert!(app.now_playing.playing);
}

#[test]
fn holding_dot_is_not_pulled_back_by_reports_from_before_the_seek() {
    // Held, `.` repeats faster than a stream can seek: the engine still
    // reports where it was, or where an earlier seek of the burst landed,
    // and the bar jumped back to it -- with the next press counted from
    // there, so holding the key stuttered rather than moving on.
    use crate::playback::PlaybackEvent::Position;
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.now_playing.track = Some(crate::domain::Track::sample("Song", "Band", secs(300)));
    app.now_playing.position = secs(30);

    app.update(Action::SeekForward);
    app.update(Action::SeekForward);
    app.update(Action::Playback(Position(secs(31))));
    app.update(Action::Playback(Position(secs(40))));
    assert_eq!(
        app.now_playing.position,
        secs(50),
        "stale reports are not shown"
    );
    app.update(Action::SeekForward);
    assert_eq!(
        app.now_playing.position,
        secs(60),
        "and the next press counts from the bar"
    );

    // Once the engine reports from where the seek landed, it has the bar
    // again.
    app.update(Action::Playback(Position(
        secs(60) + std::time::Duration::from_millis(300),
    )));
    app.update(Action::Playback(Position(secs(61))));
    assert_eq!(app.now_playing.position, secs(61));
}

#[test]
fn a_seek_the_engine_never_reaches_lets_go_of_the_bar() {
    // Landed elsewhere, or not at all: the bar follows the engine again
    // rather than freezing at a target nothing is playing.
    use crate::playback::PlaybackEvent::Position;
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.now_playing.track = Some(crate::domain::Track::sample("Song", "Band", secs(300)));
    app.now_playing.position = secs(30);
    app.update(Action::SeekForward);
    app.now_playing.age_seek(secs(10));
    app.update(Action::Playback(Position(secs(33))));
    assert_eq!(app.now_playing.position, secs(33));
}

#[test]
fn dot_and_comma_seek_ten_seconds_within_the_track() {
    let mut app = signed_in(sidebar::Section::Tracks);
    assert!(
        key(&mut app, KeyCode::Char('.')).is_none(),
        "nothing playing: nowhere to seek to"
    );
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Song",
        "Band",
        std::time::Duration::from_secs(100),
    ));
    app.now_playing.position = std::time::Duration::from_secs(30);

    let forward = key(&mut app, KeyCode::Char('.')).expect("bound with a track up");
    assert!(matches!(forward, Action::SeekForward));
    app.update(forward);
    assert_eq!(app.now_playing.position, std::time::Duration::from_secs(40));

    for _ in 0..10 {
        app.update(Action::SeekForward);
    }
    assert_eq!(
        app.now_playing.position,
        std::time::Duration::from_secs(99),
        "stops short of the end rather than finishing the track"
    );
    let back = key(&mut app, KeyCode::Char(',')).expect("bound with a track up");
    assert!(matches!(back, Action::SeekBack));
    for _ in 0..20 {
        app.update(Action::SeekBack);
    }
    assert_eq!(
        app.now_playing.position,
        std::time::Duration::ZERO,
        "and at the start"
    );
    // A track of unknown length has no end to stop short of.
    let unknown = std::time::Duration::ZERO;
    app.now_playing.track = Some(crate::domain::Track::sample("Live", "Band", unknown));
    app.update(Action::SeekForward);
    assert_eq!(app.now_playing.position, std::time::Duration::from_secs(10));
}

#[test]
fn enter_plays_a_track_and_opens_an_album_from_the_page() {
    let mut app = with_artist_open();

    // In the track section, enter reaches the page's own tracks.
    let track = app.selected_track().expect("a track");
    assert_eq!(track.title, "One More Time", "the page's own track");

    // In a card section, it reaches that section's cards.
    app.artist.section = artistview::Section::Albums.index();
    assert!(app.on_grid(), "a card section moves like a grid");
    assert!(matches!(
        app.selected_collection(),
        Some(Collection::Album(id)) if id == "0"
    ));
}

#[test]
fn the_queue_is_a_list_the_keys_work_in() {
    // Reported: no way to like the track that is playing. The queue
    // was a modal that closed on any key it did not know, so `A` over
    // the playing row shut it instead of acting on it -- and nothing
    // else could be reached from there either.
    let mut app = signed_in(sidebar::Section::Music);
    let queued = crate::domain::Track {
        id: crate::domain::TrackId::from(7),
        ..crate::domain::Track::sample("Queued", "Someone", std::time::Duration::from_secs(1))
    };
    app.queue.play_next(queued);
    key(&mut app, KeyCode::Char('Q'));
    assert!(app.list == Some(List::Queue), "Q opens the queue");
    app.queue_list.selected = 0;

    assert_eq!(
        app.selected_track().map(|t| t.id.clone()),
        Some(crate::domain::TrackId::from(7)),
        "the row under the cursor is what the keys act on"
    );
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('A')),
            Some(Action::ToggleFavourite)
        ),
        "A likes it"
    );
    assert!(
        app.list == Some(List::Queue),
        "and the queue stays open to show it"
    );

    // A key the queue does not know does what it always does, and does
    // not close the list.
    assert!(matches!(
        key(&mut app, KeyCode::Char('z')),
        Some(Action::ToggleShuffle)
    ));
    assert!(app.list == Some(List::Queue), "shuffle is not a way out");

    // Enter is the queue's, even with nothing to jump to: falling
    // through would open whatever the hidden page had selected.
    app.queue = Default::default();
    assert!(key(&mut app, KeyCode::Enter).is_none());
    assert!(app.list == Some(List::Queue));

    // The key that opened it closes it: a step back.
    let back = key(&mut app, KeyCode::Char('Q')).expect("Q again steps back");
    app.update(back);
    assert!(app.list != Some(List::Queue), "Q again closes it");
}

#[test]
fn the_lyrics_and_the_help_open_over_the_queue_take_the_keys_that_move_them() {
    let mut app = signed_in(sidebar::Section::Tracks);
    (app.queue).start_context(some_tracks(&["A", "B", "C"]), 0, None);
    key(&mut app, KeyCode::Char('Q'));
    app.update(Action::ToggleLyrics);
    key(&mut app, KeyCode::Char('j'));
    assert_eq!((app.lyrics.scroll, app.queue_list.selected), (1, 0));
    app.update(Action::ToggleLyrics);

    key(&mut app, KeyCode::Char('?'));
    key(&mut app, KeyCode::Char('j'));
    assert_eq!((app.help_scroll, app.queue_list.selected), (1, 0));
    assert!(key(&mut app, KeyCode::Enter).is_none(), "plays nothing");

    // With nothing over it, the queue has them again.
    app.showing_help = false;
    key(&mut app, KeyCode::Char('j'));
    assert_eq!(app.queue_list.selected, 1);
}

#[test]
fn the_queue_is_a_view_that_back_returns_to() {
    // Asked for: the lists are views of their own, on the stack with
    // the rest. Going somewhere from the queue leaves it, and back
    // returns to it -- as it does for an opened album.
    let mut app = signed_in(sidebar::Section::Music);
    key(&mut app, KeyCode::Char('Q'));
    assert!(app.list == Some(List::Queue));

    // Driven the way a keystroke is: the key names the move and
    // `update` makes it, which is where the level is taken.
    let action = key(&mut app, KeyCode::Char('J')).expect("J moves the nav");
    app.update(action);
    assert!(app.list != Some(List::Queue), "moving the nav leaves it");
    app.update(Action::GoBack);
    assert!(app.list == Some(List::Queue), "and back returns to it");
    app.update(Action::GoForward);
    assert!(app.list != Some(List::Queue), "forward steps out again");
    app.update(Action::GoBack);

    // The search box is not a level: it opens over the queue and
    // closes back onto it.
    app.update(Action::BeginSearch);
    assert!(app.search.is_some(), "the box is open");
    assert!(
        matches!(app.showing(), Showing::Search(_)),
        "and is what the keys drive"
    );
    app.update(Action::CloseSearch);
    assert!(
        app.list == Some(List::Queue) && app.search.is_none(),
        "the queue is back"
    );

    // The history over the queue is a level of its own, and back from
    // it is the queue.
    key(&mut app, KeyCode::Char('H'));
    assert!(
        app.list == Some(List::History) && app.list != Some(List::Queue),
        "one list at a time"
    );
    app.update(Action::GoBack);
    assert!(app.list == Some(List::Queue) && app.list != Some(List::History));
}

#[test]
fn opening_from_the_queue_draws_the_wait_over_it() {
    // Reported: no loading page after `a` or `c`. From the queue, the
    // key asks for the track first, and until the track came back
    // nothing on screen changed. The wait is drawn from the key on,
    // headed by the name the row knows.
    let mut app = signed_in(sidebar::Section::Music);
    app.queue.play_next(crate::domain::Track {
        id: crate::domain::TrackId::from(3),
        ..crate::domain::Track::sample(
            "A Good Day",
            "Anderson .Paak, Cordae",
            std::time::Duration::from_secs(1),
        )
    });
    key(&mut app, KeyCode::Char('Q'));
    app.queue_list.selected = 0;
    let fetch = key(&mut app, KeyCode::Char('a')).expect("a from the queue");
    assert!(
        matches!(fetch, Action::FetchTrackArtist(_)),
        "no id in hand: fetched"
    );
    app.update(fetch);
    assert!(
        app.list != Some(List::Queue),
        "the wait took the pane from the queue"
    );

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| draw(f, &mut app)).unwrap();
    let text = geometry::text(terminal.backend().buffer());
    assert!(
        text.contains("Anderson .Paak"),
        "headed by the artist:\n{text}"
    );
    assert!(
        text.contains("Loading"),
        "and says it is on its way:\n{text}"
    );
    assert!(
        !text.contains("A Good Day"),
        "the queue's rows are gone:\n{text}"
    );

    // And back from the wait is the queue.
    app.update(Action::GoBack);
    assert!(app.list == Some(List::Queue));
}

#[test]
fn playing_from_a_row_of_track_cards_queues_the_row() {
    // Reported: a track played from "New Tracks" on the home page, and
    // the queue showed nothing. The list a track is played from is what
    // the queue is filled with, and a row of cards was not one of the
    // lists this knew -- so the track played alone.
    let mut app = signed_in(sidebar::Section::Music);
    app.last_main_width = 120;
    let mut cards: Vec<carousel::Card> = (1..=3)
        .map(|i| track_card(&format!("Song {i}"), "Someone", &i.to_string()))
        .collect();
    // A card that is not a track in the middle of them: it is skipped,
    // and the place of the one after it is counted among the tracks.
    let mut album = carousel::Card::new("A record", "Someone");
    album.target = Some(carousel::Target::Album("9".into()));
    cards.insert(2, album);
    app.home.rows = vec![home::Row {
        stations: false,
        more: None,
        heading: "New Tracks".into(),
        kind: crate::browse::RowKind::Carousel,
        cards,
        state: carousel::CarouselState {
            selected: 3,
            ..Default::default()
        },
    }];
    app.home.row = 0;

    let (list, at) = app.selected_list();
    assert_eq!(
        list.iter().map(|t| t.id.0.clone()).collect::<Vec<_>>(),
        vec!["1", "2", "3"],
        "the row's tracks, and only its tracks"
    );
    assert_eq!(at, 2, "the third track, not the fourth card");

    // On the card that is not a track there is nothing to play.
    app.home.rows[0].state.selected = 2;
    assert!(app.selected_list().0.is_empty());
}

#[test]
fn a_track_played_from_a_card_is_the_whole_track_the_page_gave() {
    // A home or genre card kept a title, a line of artists and a cover:
    // played from it, the bar named no album, `c` had no album to open,
    // and the scrobblers had no ISRC to look the recording up by.
    let mut app = signed_in(sidebar::Section::Music);
    let track = crate::domain::Track {
        id: crate::domain::TrackId::from("7"),
        album: "Kind of Blue".into(),
        album_id: Some("al-1".into()),
        isrc: Some("USSM15900113".into()),
        plays: None,
        ..crate::domain::Track::sample("So What", "Miles Davis", Duration::from_secs(562))
    };
    let card = carousel::Card {
        target: Some(carousel::Target::Track(Box::new(track.clone()))),
        ..carousel::Card::new("So What", "Miles Davis")
    };
    app.home.rows = vec![home::Row {
        more: None,
        heading: "Songs".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![card],
        state: Default::default(),
        stations: false,
    }];
    app.home.row = 0;
    let (list, at) = app.selected_list();
    assert_eq!(list.get(at), Some(&track), "what plays");
    // Its album opens at once: there is no track to look up first.
    let open = key(&mut app, KeyCode::Char('c')).expect("c on the card");
    app.update(open);
    assert!(drawn(&mut app).contains("Kind of Blue"));
}

#[test]
fn an_album_opened_from_the_queue_is_a_step_forward_from_it() {
    let mut app = signed_in(sidebar::Section::Music);
    app.queue.play_next(crate::domain::Track {
        id: crate::domain::TrackId::from(7),
        album: "Q".into(),
        album_id: Some("9".into()),
        ..crate::domain::Track::sample("Queued", "S", std::time::Duration::from_secs(1))
    });
    key(&mut app, KeyCode::Char('Q'));
    app.queue_list.selected = 0;
    let open = key(&mut app, KeyCode::Char('c')).expect("c from the queue");
    app.update(open);
    assert!(app.list != Some(List::Queue), "the album took the pane");
    assert_eq!(app.open.as_ref().map(|o| o.title.as_str()), Some("Q"));
    app.update(Action::GoBack);
    assert!(app.list == Some(List::Queue), "and back is the queue");
}

#[test]
fn the_history_is_a_list_the_keys_work_in() {
    // The same rewrite as the queue's: it closed on any key, so nothing
    // could be done with a played track from where it was listed.
    let mut app = signed_in(sidebar::Section::Music);
    key(&mut app, KeyCode::Char('H'));
    assert!(app.list == Some(List::History), "H opens the history");
    assert!(matches!(
        key(&mut app, KeyCode::Char('z')),
        Some(Action::ToggleShuffle)
    ));
    assert!(app.list == Some(List::History), "shuffle is not a way out");
    assert!(
        key(&mut app, KeyCode::Enter).is_none(),
        "nothing played, nothing to queue"
    );
    assert!(app.list == Some(List::History));
    // j and k walk what was played, newest first, and stop at its ends.
    for (id, title) in [(1, "Older"), (2, "Newer")] {
        let mut played = crate::domain::Track::sample(title, "An Artist", Duration::from_secs(100));
        played.id = crate::domain::TrackId::from(id);
        app.queue.remember(&played);
    }
    for (code, title) in [
        ('j', "Older"),
        ('j', "Older"),
        ('k', "Newer"),
        ('k', "Newer"),
    ] {
        assert!(key(&mut app, KeyCode::Char(code)).is_none());
        let row = highlighted(&mut app);
        assert!(row.contains(title), "after {code}: {row}");
    }
    let _ = app.take_repaint();
    let back = key(&mut app, KeyCode::Esc).expect("escape steps back");
    app.update(back);
    assert!(app.list != Some(List::History), "escape leaves it");
    assert!(
        app.take_repaint() == Repaint::Wipe,
        "and asks for the covers under it back"
    );

    // One list at a time: opening one is a step forward from the other.
    key(&mut app, KeyCode::Char('H'));
    key(&mut app, KeyCode::Char('Q'));
    assert!(app.list == Some(List::Queue) && app.list != Some(List::History));
}

/// Songs titled as named and numbered from `from`, as the service signed
/// in to lists them among the account's plays.
fn account_plays(app: &App, from: u64, titles: &[&str]) -> Vec<crate::domain::Track> {
    let here = app.session.as_ref().map(|s| s.slug().to_owned());
    let numbered = some_tracks(titles).into_iter().zip(from..);
    let stamped = numbered.map(|(track, id)| crate::domain::Track {
        id: id.into(),
        service: here.clone(),
        ..track
    });
    stamped.collect()
}

#[test]
fn the_history_lists_what_the_service_says_the_account_played_after_what_was_played_here() {
    let mut app = signed_in(sidebar::Section::Music);
    let here = account_plays(&app, 1, &["Played here", "Played on both"]);
    app.queue.restore_history(here);
    let loaded = |app: &mut App, older, plays, next: Option<&str>| {
        let next = next.map(str::to_owned);
        app.update(Action::PlaysLoaded { older, plays, next });
    };
    let failed = |app: &mut App, older| {
        let why = "the service is down".to_owned();
        app.update(Action::PlaysFailed { older, why });
    };
    let step = |app: &mut App| key(app, KeyCode::Char('j'));
    let asks_older = |asked: &Option<Action>| matches!(asked, Some(Action::LoadPlays(Some(from))) if from == "older");
    // Another device may have played since the sign-in: opening it asks
    // again, and for nothing more until that is answered.
    let opened = key(&mut app, KeyCode::Char('H'));
    assert!(
        matches!(opened, Some(Action::LoadPlays(None))),
        "{opened:?}"
    );
    press(&mut app, KeyCode::Char('H'));
    let again = key(&mut app, KeyCode::Char('H'));
    assert!(again.is_none(), "one read at a time: {again:?}");
    assert!(app.list == Some(List::History), "open all the same");
    // That one failing is told to no one, and asked at the next opening.
    failed(&mut app, false);
    let shown = drawn(&mut app);
    assert!(!shown.contains("could not read"), "{shown}");
    press(&mut app, KeyCode::Char('H'));
    let again = key(&mut app, KeyCode::Char('H'));
    assert!(matches!(again, Some(Action::LoadPlays(None))), "{again:?}");
    // The service lists the song played here too.
    let plays = account_plays(&app, 2, &["Played on both", "On the phone", "In the car"]);
    loaded(&mut app, false, plays, Some("older"));
    let shown = drawn(&mut app);
    let at = |title: &str| {
        shown
            .find(title)
            .unwrap_or_else(|| panic!("{title}: {shown}"))
    };
    assert!(at("Played here") < at("Played on both"), "{shown}");
    assert!(at("Played on both") < at("On the phone"), "{shown}");
    assert!(at("On the phone") < at("In the car"), "{shown}");
    assert_eq!(shown.matches("Played on both").count(), 1, "{shown}");
    // The page before these is asked for from the last row, once.
    for _ in 0..2 {
        assert!(step(&mut app).is_none(), "not yet");
    }
    let asked = step(&mut app);
    assert!(asks_older(&asked), "{asked:?}");
    assert!(step(&mut app).is_none(), "asked once");
    // One that could not be read is said, and asked for again.
    failed(&mut app, true);
    let shown = drawn(&mut app);
    let said = "could not read older plays: the service is down";
    assert!(shown.contains(said), "{shown}");
    assert!(shown.contains("In the car"), "what is held stays: {shown}");
    let asked = step(&mut app);
    assert!(asks_older(&asked), "{asked:?}");
    // It goes after what is held, and names no page before it.
    let mut plays = account_plays(&app, 5, &["Last week"]);
    plays.extend(account_plays(&app, 3, &["On the phone"]));
    loaded(&mut app, true, plays, None);
    let shown = drawn(&mut app);
    let at = |title: &str| {
        shown
            .find(title)
            .unwrap_or_else(|| panic!("{title}: {shown}"))
    };
    assert!(at("In the car") < at("Last week"), "{shown}");
    assert_eq!(shown.matches("On the phone").count(), 1, "{shown}");
    assert!(step(&mut app).is_none(), "no page left");
    assert!(highlighted(&mut app).contains("Last week"));
    // A newer answer stands for the whole of the last one, and the cursor
    // stays on a row there is.
    let plays = account_plays(&app, 3, &["On the phone"]);
    loaded(&mut app, false, plays, Some("older"));
    let shown = drawn(&mut app);
    assert!(!shown.contains("In the car"), "{shown}");
    assert!(!shown.contains("Last week"), "{shown}");
    assert!(highlighted(&mut app).contains("On the phone"));
    // The newest page failing leaves what is held, and its cursor: the
    // next opening asks again, and the last row waits for its answer.
    press(&mut app, KeyCode::Char('H'));
    assert!(key(&mut app, KeyCode::Char('H')).is_some());
    for _ in 0..2 {
        assert!(step(&mut app).is_none(), "not while the newest is read");
    }
    failed(&mut app, false);
    assert!(drawn(&mut app).contains("On the phone"));
    let asked = step(&mut app);
    assert!(asks_older(&asked), "{asked:?}");
    // Another account played none of it.
    app.update(Action::SessionOpened(sample_session()));
    let shown = drawn(&mut app);
    assert!(shown.contains("Played here"), "{shown}");
    assert!(!shown.contains("On the phone"), "{shown}");
    assert!(highlighted(&mut app).contains("Played on both"));
    press(&mut app, KeyCode::Char('H'));
    let opened = key(&mut app, KeyCode::Char('H'));
    assert!(opened.is_some(), "and its own are asked for");
}

#[test]
fn only_what_was_played_here_is_kept_for_the_next_run() {
    let mut app = signed_in(sidebar::Section::Music);
    let file = std::env::temp_dir().join(format!("kept-plays-{}.json", std::process::id()));
    app.history_file = Some(file.clone());
    let here = account_plays(&app, 1, &["Played here"]);
    app.queue.restore_history(here);
    let plays = account_plays(&app, 2, &["On the phone"]);
    let (older, next) = (false, None);
    app.update(Action::PlaysLoaded { older, plays, next });
    app.keep_history();
    let kept = crate::playback::load_history(&file, &Default::default());
    let _ = std::fs::remove_file(&file);
    let kept: Vec<&str> = kept.iter().map(|t| &*t.title).collect();
    assert_eq!(kept, ["Played here"]);
}

/// The history open on Song 1, Song 2 and so on, one played on each of
/// `services`, by its slug, or before the service was kept.
pub(super) fn on_history_of(services: &[Option<&str>]) -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    let songs = services.iter().zip(1u64..).map(|(service, n)| {
        let title = format!("Song {n}");
        crate::domain::Track {
            id: n.into(),
            service: service.map(str::to_owned),
            ..crate::domain::Track::sample(&title, "Someone", Duration::from_secs(200))
        }
    });
    app.queue.restore_history(songs);
    key(&mut app, KeyCode::Char('H'));
    app
}

#[test]
fn every_key_that_uses_the_id_of_a_song_played_on_another_service_says_where_it_was_played() {
    // TIDAL and Deezer both number their songs: taken by its id, a song of
    // the one is another on the other.
    let by_id = "eEAPycawRdT".chars().map(KeyCode::Char);
    for code in by_id.chain([KeyCode::Enter]) {
        let mut app = on_history_of(&[Some("tidal")]);
        let asked = key(&mut app, code);
        assert!(asked.is_none(), "{code} asked for {asked:?}");
        assert!(app.prompt.is_none(), "{code} asked to go on");
        let screen = drawn(&mut app);
        let said = "played on TIDAL: switch to it in Settings to play Song 1 again";
        assert!(screen.contains(said), "{code}: {screen}");
    }
}

#[test]
fn a_song_of_the_history_played_here_or_before_the_service_was_kept_is_queued_and_shared_by_its_id()
{
    for service in [Some("sample"), None] {
        let mut app = on_history_of(&[service]);
        let asked = key(&mut app, KeyCode::Enter);
        assert!(matches!(asked, Some(Action::QueueTrackNext)), "{asked:?}");
        let Some(Action::Share { target, .. }) = key(&mut app, KeyCode::Char('y')) else {
            panic!("no link asked for on {service:?}");
        };
        let crate::domain::Target::Track(song) = target else {
            panic!("{target:?}");
        };
        assert_eq!(song.id.0, "1");
    }
}

#[test]
fn songs_picked_in_the_history_are_queued_unless_one_was_played_on_another_service() {
    let mut app = on_history_of(&[Some("tidal"), Some("sample"), None]);
    // The two played here, and the cursor back on the one that was not.
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('v'));
    key(&mut app, KeyCode::Char('v'));
    key(&mut app, KeyCode::Char('k'));
    key(&mut app, KeyCode::Char('k'));
    let asked = key(&mut app, KeyCode::Char('e'));
    assert!(matches!(asked, Some(Action::QueueTrackNext)), "{asked:?}");
    // That one picked too: none of them goes, and all stay picked.
    key(&mut app, KeyCode::Char('v'));
    for code in [
        KeyCode::Enter,
        KeyCode::Char('e'),
        KeyCode::Char('E'),
        KeyCode::Char('P'),
    ] {
        let asked = key(&mut app, code);
        assert!(asked.is_none(), "{code} asked for {asked:?}");
        assert!(app.prompt.is_none(), "{code} asked to go on");
        let screen = drawn(&mut app);
        let said = "played on TIDAL: switch to it in Settings to play Song 1 again";
        assert!(screen.contains(said), "{code}: {screen}");
        assert_eq!(app.picked().0, [0, 1, 2], "still picked after {code}");
    }
    // The other keys act on the row under the cursor, played here.
    let asked = key(&mut app, KeyCode::Char('A'));
    assert!(matches!(asked, Some(Action::ToggleFavourite)), "{asked:?}");
}

#[test]
fn f_favourites_the_album_playlist_or_mix_under_the_cursor_or_whose_view_is_up() {
    // An album card in the Albums section.
    let mut app = signed_in(sidebar::Section::Albums);
    app.albums = vec![crate::library::Album {
        id: (9).to_string(),
        title: "Discovery".into(),
        artist: "Daft Punk".into(),
        artists: Vec::new(),
        year: None,
        cover: None,
        track_count: 14,
        explicit: false,
        released: None,
        added: None,
    }];
    assert_eq!(
        app.selected_favourable(),
        Some((Favourable::Album("9".into()), "Discovery".to_string()))
    );
    assert!(!app.is_favourite(&Favourable::Album("9".into())));
    app.update(Action::FollowChanged {
        what: Favourable::Album("9".into()),
        name: "Discovery".into(),
        following: true,
    });
    assert!(app.is_favourite(&Favourable::Album("9".into())));
    assert_eq!(app.status.as_deref(), Some("Added Discovery to favourites"));

    // The album's own view, opened from its card: the target travels
    // with the view, so F there means the album.
    let identity = app.selected_identity();
    app.open_view(identity, Vec::new());
    app.albums.clear();
    app.tracks = some_tracks(&["One More Time"]);
    assert_eq!(
        app.selected_favourable(),
        Some((Favourable::Album("9".into()), "Discovery".to_string()))
    );

    // The startup ids fill the sets, and the mixes reply the saved mixes.
    app.update(Action::FavouriteIdsLoaded(crate::library::FavouriteIds {
        albums: Some(vec![("1".into(), None), ("2".into(), None)]),
        playlists: Some(vec!["u-1".into()]),
        artists: Some(vec![("7".into(), None)]),
        ..Default::default()
    }));
    let all_marked = |app: &App| {
        app.is_favourite(&Favourable::Album("2".into()))
            && app.is_favourite(&Favourable::Playlist("u-1".into()))
            && app.is_favourite(&Favourable::Artist("7".into()))
    };
    assert!(all_marked(&app));
    // A reading in which none of the three could be listed takes nothing off.
    let unread = crate::library::FavouriteIds::default();
    app.update(Action::FavouriteIdsLoaded(unread));
    assert!(all_marked(&app), "kept where the service could not say");
}

#[test]
fn the_reply_marks_the_track_it_was_for() {
    // The mark follows the account, not what was guessed when the key
    // was pressed.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two"]);
    let id = app.tracks[0].id.clone();

    app.update(hearted(id.clone(), true));
    assert!(app.favourites.tracks.contains(&id), "added");

    app.update(hearted(id.clone(), false));
    assert!(!app.favourites.tracks.contains(&id), "and taken out again");
}

#[test]
fn a_late_reply_marks_its_own_track_not_the_selected_one() {
    // Pressing A and moving on before the reply lands must not mark
    // whatever is selected by the time it arrives.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = (0..3)
        .map(|i| {
            let mut t = crate::domain::Track::sample(
                &format!("Track {i}"),
                "An Artist",
                std::time::Duration::from_secs(200),
            );
            t.id = crate::domain::TrackId::from(i as u64);
            t
        })
        .collect();

    // The reply is for the first track; the user has since moved to the
    // third.
    app.update(Action::TrackNext);
    app.update(Action::TrackNext);
    app.update(hearted(crate::domain::TrackId::from(0), true));

    assert!(
        app.favourites
            .tracks
            .contains(&crate::domain::TrackId::from(0)),
        "the track the reply was for"
    );
    assert!(
        !app.favourites
            .tracks
            .contains(&crate::domain::TrackId::from(2)),
        "and not the one now selected"
    );
}

/// A playlist of the account's own, open, with tracks Alpha, Bravo and
/// Charlie, each with its title for an id.
fn with_own_playlist_open() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = titled(&["Alpha", "Bravo", "Charlie"]);
    app.playlists = vec![
        owned_playlist("mine", "Mine", true),
        owned_playlist("theirs", "Theirs", false),
    ];
    with_open_playlist(&mut app, "mine");
    app
}

#[test]
fn o_sorts_a_playlist_by_when_its_songs_joined_it_where_its_service_dates_none() {
    // Navidrome's dates are when each song reached the library, not the
    // playlist: Alpha reached it last, and joined the playlist first.
    let mut app = with_own_playlist_open();
    let shelf = crate::catalogue::Shelf {
        arrival: Some(music::Arrival::OldestFirst),
        ..Default::default()
    };
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    for (t, day) in app
        .tracks
        .iter_mut()
        .zip(["2024-01-01", "2020-01-01", "2021-01-01"])
    {
        t.added = Some(format!("{day}T00:00:00.000+0000"));
    }
    let rows = |app: &mut App| {
        // Wide enough for a column of dates.
        let screen = drawn_at(app, 160);
        let mut at: Vec<_> = ["Alpha", "Bravo", "Charlie"]
            .into_iter()
            .map(|t| (screen.find(t).expect(t), &t[..1]))
            .collect();
        at.sort();
        let order: String = at.into_iter().map(|(_, t)| t).collect();
        (screen, order)
    };
    let (screen, _) = rows(&mut app);
    assert!(!screen.contains("ADDED"), "no dates:\n{screen}");
    for _ in 0..crate::shell::tracklist::Column::ALL.len() {
        if rows(&mut app).0.contains("TITLE · ADDED") {
            break;
        }
        press(&mut app, KeyCode::Char('O'));
    }
    let (screen, order) = rows(&mut app);
    assert!(
        screen.contains("TITLE · ADDED ▼"),
        "O reached it:\n{screen}"
    );
    assert_eq!(order, "CBA", "the last to join on top:\n{screen}");
    press(&mut app, KeyCode::Char('I'));
    assert_eq!(rows(&mut app).1, "ABC", "the first to join on top");

    // Someone else's playlist is in its curator's order, its dates shown.
    with_open_playlist(&mut app, "theirs");
    let (screen, _) = rows(&mut app);
    assert!(screen.contains("2024-01-01"), "{screen}");
}

#[test]
fn x_and_the_angle_brackets_say_why_a_playlist_of_someone_else_stays_as_it_is() {
    // One kept in the library, and one only opened, from a search.
    for (code, uuid) in "x<>".chars().flat_map(|c| [(c, "theirs"), (c, "found")]) {
        let mut app = with_own_playlist_open();
        with_open_playlist(&mut app, uuid);
        assert!(key(&mut app, KeyCode::Char(code)).is_none());
        assert_eq!(order(&app), "ABC", "{code} {uuid}");
        assert_eq!(said(&app), "not one of your playlists", "{code} {uuid}");
        // The library not read yet, whose it is is not known.
        app.status = None;
        app.playlists.clear();
        assert!(key(&mut app, KeyCode::Char(code)).is_none());
        assert_eq!(said(&app), "", "{code} {uuid}");
    }
}

/// Tracks each with its title for an id, so that one can be told from
/// another as a playlist is read again.
pub(super) fn titled(titles: &[&str]) -> Vec<crate::domain::Track> {
    some_tracks(titles)
        .into_iter()
        .map(|mut t| {
            t.id = crate::domain::TrackId(t.title.clone());
            t
        })
        .collect()
}

/// The track list's highlighted row as drawn: its number and title.
pub(super) fn highlighted(app: &mut App) -> String {
    let text = drawn(app);
    text.lines()
        .filter_map(|l| l.split_once('▐'))
        .map(|(_, row)| {
            let cells: Vec<&str> = row
                .split("  ")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(2)
                .collect();
            cells.join(" ")
        })
        .find(|row| row.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or_else(|| panic!("no row highlighted\n{text}"))
}

/// The tracks' order, by their initials.
fn order(app: &App) -> String {
    app.tracks
        .iter()
        .filter_map(|t| t.title.chars().next())
        .collect()
}

/// The ids of the tracks whose initials are `of`, in that order.
fn ids(of: &str) -> Vec<String> {
    of.chars()
        .map(|c| match c {
            'A' => "Alpha",
            'B' => "Bravo",
            _ => "Charlie",
        })
        .map(String::from)
        .collect()
}

#[test]
fn angle_brackets_move_a_track_in_a_playlist_of_yours_and_the_service_hears_one_order_at_a_time() {
    let mut app = with_own_playlist_open();
    with_open_playlist(&mut app, "theirs");
    assert!(key(&mut app, KeyCode::Char('>')).is_none());
    assert_eq!(order(&app), "ABC", "someone else's playlist stays as it is");

    with_open_playlist(&mut app, "mine");
    assert!(matches!(
        key(&mut app, KeyCode::Char('>')),
        Some(Action::ReorderPlaylist { uuid, seen, wanted })
            if uuid == "mine" && seen == ids("ABC") && wanted == ids("BAC")
    ));
    assert_eq!(order(&app), "BAC");
    assert_eq!(
        app.tracklist.selected, 1,
        "the selection goes with the track"
    );
    let page = drawn(&mut app);
    assert!(
        page.find("Bravo") < page.find("Alpha"),
        "drawn in the new order:\n{page}"
    );

    // Moved again before the service answered: held, then sent from the
    // order it confirmed.
    assert!(key(&mut app, KeyCode::Char('>')).is_none());
    assert_eq!(order(&app), "BCA");
    assert!(matches!(
        app.update(Action::PlaylistReordered {
            uuid: "mine".into(),
            wanted: ids("BAC"),
            refused: None,
        }),
        Some(Action::ReorderPlaylist { seen, wanted, .. })
            if seen == ids("BAC") && wanted == ids("BCA")
    ));

    // Refused: the playlist is read again, for the order the service keeps.
    let asked = open_request(&app);
    app.update(Action::PlaylistReordered {
        uuid: "mine".into(),
        wanted: ids("BCA"),
        refused: Some("the playlist changed elsewhere".into()),
    });
    assert_ne!(open_request(&app), asked, "the playlist is fetched again");
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("changed elsewhere"), "{said}");
    // What it reads is what the next move starts from, with the track
    // that was moving still the one highlighted.
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: titled(&["Charlie", "Alpha", "Bravo"]),
    });
    assert_eq!(order(&app), "CAB");
    assert_eq!(highlighted(&mut app), "2 Alpha");
    assert!(matches!(
        key(&mut app, KeyCode::Char('>')),
        Some(Action::ReorderPlaylist { seen, wanted, .. })
            if seen == ids("CAB") && wanted == ids("CBA")
    ));

    // At the top there is nowhere further up to go.
    app.tracklist.selected = 0;
    assert!(key(&mut app, KeyCode::Char('<')).is_none());
}

#[test]
fn a_move_held_for_the_last_answer_is_sent_after_the_playlist_is_left() {
    let mut app = with_own_playlist_open();
    key(&mut app, KeyCode::Char('>'));
    key(&mut app, KeyCode::Char('>'));
    with_open_playlist(&mut app, "theirs");
    assert!(matches!(
        app.update(Action::PlaylistReordered {
            uuid: "mine".into(),
            wanted: ids("BAC"),
            refused: None,
        }),
        Some(Action::ReorderPlaylist { uuid, seen, wanted })
            if uuid == "mine" && seen == ids("BAC") && wanted == ids("BCA")
    ));
}

#[test]
fn the_keys_leave_a_playlist_alone_under_a_search() {
    let mut app = with_own_playlist_open();
    app.search = Some(SearchState::default());
    assert!(key(&mut app, KeyCode::Char('>')).is_none());
    assert_eq!(order(&app), "ABC");

    // Nor is a result taken out of it: the highlighted track is one the
    // search found, not one the playlist holds.
    app.search = None;
    app.update(Action::BeginSearch);
    let results = some_results();
    for c in results.query.chars() {
        key(&mut app, KeyCode::Char(c));
    }
    app.update(Action::SearchLoaded(Box::new(results)));
    app.search.as_mut().unwrap().typing = false;
    app.last_main_width = 100;
    app.last_main_height = 24;
    app.update(Action::NextSearchTab);
    assert!(app.selected_track().is_some(), "a result is highlighted");
    let x = key(&mut app, KeyCode::Char('x'));
    assert!(x.is_none(), "got {x:?}");
}

#[test]
fn the_playlist_keys_act_on_the_playlist_found_not_on_the_one_under_the_search() {
    // The one open stays open under the search, out of sight: V made it
    // private and D asked to delete it, with another lit in the results.
    let mut app = with_own_playlist_open();
    app.playlists[1].owned = true;
    let mut results = some_results();
    results.playlists[0] = app.playlists[1].clone();
    search_over(&mut app, results, searchview::Tab::Playlists);
    let made = key(&mut app, KeyCode::Char('V'));
    let Some(Action::Edit(playlistedit::Edit::Visibility { uuid, .. })) = &made else {
        panic!("{made:?}");
    };
    assert_eq!(uuid, "theirs");
    press(&mut app, KeyCode::Char('D'));
    let screen = drawn(&mut app);
    assert!(screen.contains("Delete \"Theirs\"?"), "{screen}");
}

#[test]
fn on_a_track_found_the_keys_of_the_playlist_under_the_search_do_nothing() {
    let mut app = with_own_playlist_open();
    search_over(&mut app, some_results(), searchview::Tab::Tracks);
    let acts = |c: &char| {
        let asked = key(&mut app, KeyCode::Char(*c));
        asked.is_some() || app.prompt.take().is_some()
    };
    let acted: Vec<char> = "FVmD".chars().filter(acts).collect();
    assert!(acted.is_empty(), "on Mine, out of sight: {acted:?}");
}

#[test]
fn a_sorted_or_filtered_playlist_is_not_reordered() {
    let mut app = with_own_playlist_open();
    app.tracklist.sort = Some(crate::shell::tracklist::Column::Title);
    assert!(key(&mut app, KeyCode::Char('>')).is_none());
    assert_eq!(order(&app), "ABC");
    assert!(said(&app).contains("own order"), "{}", said(&app));

    // The second row that shows is Charlie, and the playlist's second is
    // Bravo, out of sight: it is the one either key would have moved.
    let mut app = with_own_playlist_open();
    let (slash, letter) = (KeyCode::Char('/'), KeyCode::Char('l'));
    for code in [slash, letter, KeyCode::Enter, KeyCode::Down] {
        press(&mut app, code);
    }
    assert_eq!(highlighted(&mut app), "2 Charlie");
    for direction in ['<', '>'] {
        app.status = None;
        let asked = key(&mut app, KeyCode::Char(direction));
        assert!(asked.is_none(), "{direction}: {asked:?}");
        assert_eq!(order(&app), "ABC", "{direction}");
        assert!(said(&app).contains("own order"), "{direction}");
    }
}

#[test]
fn a_playlist_kept_to_its_favourites_is_not_reordered() {
    // Its rows are not the playlist's: the second that shows moved down
    // would have moved the playlist's second, one that does not show.
    let mut app = with_own_playlist_open();
    let id = crate::domain::TrackId("Charlie".into());
    app.update(hearted(id, true));
    press(&mut app, KeyCode::Char('*'));
    assert!(key(&mut app, KeyCode::Char('<')).is_none());
    assert!(key(&mut app, KeyCode::Char('>')).is_none());
    assert_eq!(order(&app), "ABC");
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("every track"), "{said}");
}

#[test]
fn a_service_that_keeps_its_own_order_says_so() {
    let mut app = with_own_playlist_open();
    app.session = Some(crate::catalogue::Session::sample_in_fixed_order());
    assert!(key(&mut app, KeyCode::Char('<')).is_none());
    app.tracklist.selected = 1;
    assert!(key(&mut app, KeyCode::Char('<')).is_none());
    assert_eq!(order(&app), "ABC");
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("its own order"), "{said}");
}

#[test]
fn a_smart_playlist_keeps_its_tracks_and_a_shared_one_takes_them() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = vec![crate::domain::Track::sample(
        "A Song",
        "Someone",
        std::time::Duration::ZERO,
    )];
    let mut smart = owned_playlist("smart", "Smart", true);
    smart.takes_tracks = false;
    let mut shared = owned_playlist("shared", "Shared", false);
    shared.takes_tracks = true;
    app.playlists = vec![smart, shared, owned_playlist("mine", "Mine", true)];

    // The pick list skips the smart one: its first playlist is the
    // shared one, under the row that creates a new one.
    key(&mut app, KeyCode::Char('P'));
    key(&mut app, KeyCode::Down);
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Edit(playlistedit::Edit::AddTo { uuid, .. })) => assert_eq!(uuid, "shared"),
        other => panic!("expected an add to the shared playlist, got {other:?}"),
    }

    with_open_playlist(&mut app, "smart");
    assert!(key(&mut app, KeyCode::Char('x')).is_none());
    let text = super::drawn(&mut app);
    assert!(text.contains("chooses this playlist's tracks"), "{text}");

    with_open_playlist(&mut app, "shared");
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed A Song from Road · u to undo");
    key(&mut app, KeyCode::Char('m'));
    assert!(app.prompt.is_none(), "renaming is the owner's alone");

    // In the grid nothing is open, so x has nothing to take out, and
    // nothing to say of the smart playlist under the cursor.
    let mut app = signed_in(sidebar::Section::Playlists);
    let mut smart = owned_playlist("smart", "Smart", true);
    smart.takes_tracks = false;
    app.playlists = vec![smart];
    assert!(key(&mut app, KeyCode::Char('x')).is_none());
    assert_eq!(app.status, None);
}

#[test]
fn a_moved_key_is_the_one_the_key_list_and_the_hints_name() {
    let mut app = with_mine_holding(&["One", "Two"]);
    let binds = [("remove", "$"), ("undo", "0"), ("quit", "x"), ("help", "q")];
    let binds = binds.map(|(action, key)| (action.to_string(), key.to_string()));
    app.keymap = crate::shell::keymap::Keymap::from_config(&binds.into()).0;

    press(&mut app, KeyCode::Char('$'));
    assert_eq!(said(&app), "Removed One from Road · 0 to undo");
    press(&mut app, KeyCode::Char('0'));
    assert_eq!(app.status, None, "put back");

    press(&mut app, KeyCode::Char('q'));
    let list = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(130, 100)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        crate::shell::geometry::text(terminal.backend().buffer())
    };
    let text = list(&mut app);
    for line in [
        "  $  remove the track",
        "  x  quit",
        "  q  help",
        "n p  skip",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    // Taken by quit, with nowhere else to go: the list gives it none.
    app.keymap = crate::shell::keymap::Keymap::from_config(&[("quit".into(), "x".into())].into()).0;
    let text = list(&mut app);
    for line in ["  –  remove the track", "  x  quit"] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

/// "Mine" open, holding `titles`.
pub(super) fn with_mine_holding(titles: &[&str]) -> App {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    with_open_playlist(&mut app, "mine");
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: titled(titles),
    });
    app
}

/// The service has answered an edit to "mine", `count_delta` tracks
/// longer, and the playlist is read again as `titles`.
fn read_again(app: &mut App, count_delta: i32, titles: &[&str]) {
    app.update(edited(count_delta));
    app.update(Action::CollectionLoaded {
        request: open_request(app),
        tracks: titled(titles),
    });
}

/// What the status line says.
pub(super) fn said(app: &App) -> &str {
    app.status.as_deref().unwrap_or_default()
}

/// The word on the status line has been up its time, and the clock ticks:
/// what the loop is asked for.
pub(super) fn word_gone(app: &mut App) -> Option<Action> {
    app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
    app.update(Action::Tick)
}

/// `x` on the highlighted track, held back while its word is up, and the
/// service told of it once the word has gone.
fn x_sent(app: &mut App) {
    assert!(key(app, KeyCode::Char('x')).is_none(), "held back");
    let sent = word_gone(app).expect("the service is told");
    assert!(
        matches!(sent, Action::RemoveFromPlaylist { .. }),
        "{sent:?}"
    );
    assert!(app.update(sent).is_none());
}

/// `x` on the highlighted track, the service told, and the playlist read
/// again as `left`.
fn take_out(app: &mut App, left: &[&str]) {
    x_sent(app);
    read_again(app, -1, left);
}

#[test]
fn taking_a_track_out_of_a_playlist_leaves_the_selection_where_it_was() {
    let mut app = with_mine_holding(&["One", "Two", "Three", "Four", "Five", "Six"]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(highlighted(&mut app), "3 Three");

    take_out(&mut app, &["One", "Two", "Four", "Five", "Six"]);
    assert_eq!(
        highlighted(&mut app),
        "3 Four",
        "the next one takes its row"
    );

    // Moved on before the service answered: the selection stays on the
    // track moved to, on the row it came up to as the other left.
    x_sent(&mut app);
    press(&mut app, KeyCode::Down);
    assert_eq!(highlighted(&mut app), "4 Six");
    read_again(&mut app, -1, &["One", "Two", "Five", "Six"]);
    assert_eq!(highlighted(&mut app), "4 Six");

    press(&mut app, KeyCode::Down);
    take_out(&mut app, &["One", "Two", "Five"]);
    assert_eq!(
        highlighted(&mut app),
        "3 Five",
        "the last gone, the one before"
    );
}

#[test]
fn a_playlist_read_again_stays_on_the_copy_highlighted_and_in_sight() {
    let mut app = with_mine_holding(&["Echo", "Bravo", "Charlie", "Echo"]);
    for _ in 0..3 {
        press(&mut app, KeyCode::Down);
    }
    assert_eq!(highlighted(&mut app), "4 Echo");

    // Renamed: read again as it was, on the second copy still.
    read_again(&mut app, 0, &["Echo", "Bravo", "Charlie", "Echo"]);
    assert_eq!(highlighted(&mut app), "4 Echo");

    // A track added above it: down a row with its copy.
    read_again(&mut app, 1, &["Alpha", "Echo", "Bravo", "Charlie", "Echo"]);
    assert_eq!(highlighted(&mut app), "5 Echo");

    // A copy taken out, whichever the service takes: the selection keeps
    // its row rather than going to the copy left.
    take_out(&mut app, &["Alpha", "Echo", "Bravo", "Charlie"]);
    assert_eq!(highlighted(&mut app), "4 Charlie");

    // Scrolled to the end of a long list: the last taken out, the window
    // comes up a row rather than leave one blank under the end.
    let songs: Vec<String> = (1..=12).map(|i| format!("Song {i}")).collect();
    let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
    read_again(&mut app, 8, &songs);
    for _ in 0..12 {
        press(&mut app, KeyCode::Down);
    }
    assert_eq!(highlighted(&mut app), "12 Song 12");
    take_out(&mut app, &songs[..11]);
    assert_eq!(highlighted(&mut app), "11 Song 11");
    let top = 12 - app.list_visible();
    let page = drawn(&mut app);
    assert!(page.contains(&format!("Song {top} ")), "{page}");

    // Then back short, changed elsewhere: the highlighted row is drawn.
    take_out(&mut app, &songs[..2]);
    assert_eq!(highlighted(&mut app), "2 Song 2");
}

/// The service has taken a track out of "mine", which `x` has said already,
/// or put one in.
fn edited(count_delta: i32) -> Action {
    let message = if count_delta < 0 { "" } else { "done" };
    Action::PlaylistEdited {
        message: message.into(),
        uuid: "mine".into(),
        deleted: false,
        count_delta,
    }
}

/// Back to "mine" after going to another section: it is asked for again,
/// and read as `titles`.
fn come_back_to_mine(app: &mut App, left: RequestId, titles: &[&str]) {
    press(app, KeyCode::Esc);
    let asked = open_request(app);
    assert_ne!(asked, left, "the playlist is asked for again");
    app.update(Action::CollectionLoaded {
        request: asked,
        tracks: titled(titles),
    });
}

#[test]
fn a_playlist_changed_while_it_was_left_is_read_again_on_coming_back() {
    // Renamed, and left before it was read again.
    let mut app = with_mine_holding(&["One", "Two", "Three", "Four"]);
    app.update(edited(0));
    let left = open_request(&app);
    press(&mut app, KeyCode::Char('J'));
    come_back_to_mine(&mut app, left, &["One", "Two", "Three", "Four"]);

    // Read again on screen, and nothing changed since: not asked for again.
    read_again(&mut app, 0, &["One", "Two", "Three", "Four"]);
    let read = open_request(&app);
    press(&mut app, KeyCode::Char('J'));
    press(&mut app, KeyCode::Esc);
    assert_eq!(open_request(&app), read);

    // Left once the service had taken the track out, before the playlist
    // was read again: that reply lands on another section and is dropped.
    press(&mut app, KeyCode::Down);
    x_sent(&mut app);
    app.update(edited(-1));
    let left = open_request(&app);
    press(&mut app, KeyCode::Char('J'));
    app.update(Action::CollectionLoaded {
        request: left,
        tracks: titled(&["One", "Three", "Four"]),
    });
    come_back_to_mine(&mut app, left, &["One", "Three", "Four"]);
    assert_eq!(highlighted(&mut app), "2 Three");

    // Left before the service answered.
    x_sent(&mut app);
    let left = open_request(&app);
    press(&mut app, KeyCode::Char('J'));
    app.update(edited(-1));
    come_back_to_mine(&mut app, left, &["One", "Four"]);
    assert_eq!(highlighted(&mut app), "2 Four");

    // A track put in from another view while it was left.
    let left = open_request(&app);
    press(&mut app, KeyCode::Char('J'));
    app.update(edited(1));
    come_back_to_mine(&mut app, left, &["One", "Four", "Five"]);
    assert_eq!(highlighted(&mut app), "2 Four");
    assert!(drawn(&mut app).contains("Five"));
}

/// The service lists "mine" as `titles`, read as it is asked for now.
pub(super) fn listed(app: &mut App, titles: &[&str]) {
    app.update(Action::CollectionLoaded {
        request: open_request(app),
        tracks: titled(titles),
    });
}

#[test]
fn x_takes_a_track_out_of_the_playlist_drawn_at_once_and_the_service_hears_once_its_word_has_gone()
{
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Down);
    assert!(key(&mut app, KeyCode::Char('x')).is_none(), "held back");
    assert_eq!(said(&app), "Removed Two from Road · u to undo");
    assert_eq!(highlighted(&mut app), "2 Three", "the next takes its row");
    let page = drawn(&mut app);
    assert!(page.contains("2 tracks"), "the heading counts them: {page}");

    // Its word up, the clock ticks and nothing goes.
    assert!(app.update(Action::Tick).is_none());
    let sent = word_gone(&mut app);
    match &sent {
        Some(Action::RemoveFromPlaylist { uuid, rows }) => {
            assert_eq!(uuid, "mine");
            assert_eq!(rows, &[crate::domain::TrackId("Two".into())]);
        }
        other => panic!("expected the removal, got {other:?}"),
    }
    // Once.
    assert!(sent.and_then(|sent| app.update(sent)).is_none());
    assert!(app.update(Action::Tick).is_none());
}

#[test]
fn u_puts_back_what_x_took_out_of_a_playlist_while_its_word_is_up_and_the_service_hears_nothing() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('x'));
    // Another taken out while that is up joins it.
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed 2 tracks from Road · u to undo");
    assert_eq!(highlighted(&mut app), "1 One");

    // The service still has them where they were: they are back at
    // once, before a read that may never land, and it is read again.
    let read = open_request(&app);
    assert!(key(&mut app, KeyCode::Char('u')).is_none());
    assert_eq!(app.status, None);
    let page = drawn(&mut app);
    assert!(page.contains("Two") && page.contains("Three"), "{page}");
    assert!(page.contains("3 tracks"), "{page}");
    assert_eq!(highlighted(&mut app), "1 One");
    assert_ne!(open_request(&app), read, "the playlist is asked for again");
    listed(&mut app, &["One", "Two", "Three"]);
    let page = drawn(&mut app);
    assert!(page.contains("Two") && page.contains("Three"), "{page}");
    assert!(page.contains("3 tracks"), "{page}");
    assert!(word_gone(&mut app).is_none(), "nothing was taken out");
}

#[test]
fn u_puts_nothing_back_once_something_else_is_said() {
    let mut app = with_mine_holding(&["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    app.say("something else");
    let read = open_request(&app);
    press(&mut app, KeyCode::Char('u'));
    assert_eq!(open_request(&app), read, "not read again");
    assert_eq!(said(&app), "something else");
    // And the service is told at the next tick, the word up or not.
    assert!(matches!(
        app.update(Action::Tick),
        Some(Action::RemoveFromPlaylist { .. })
    ));
}

#[test]
fn every_copy_of_a_track_leaves_with_it_and_the_word_counts_the_rows() {
    let mut app = with_mine_holding(&["Echo", "Bravo", "Echo"]);
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed 2 tracks from Road · u to undo");
    assert_eq!(highlighted(&mut app), "1 Bravo");
    assert!(matches!(
        word_gone(&mut app),
        Some(Action::RemoveFromPlaylist { rows, .. }) if rows.len() == 2
    ));
}

#[test]
fn a_playlist_read_while_its_track_is_held_back_or_on_its_way_leaves_it_out() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Char('x'));
    // Renamed meanwhile, and read as the service still lists it.
    read_again(&mut app, 0, &["One", "Two", "Three"]);
    assert_eq!(highlighted(&mut app), "1 Two");
    let page = drawn(&mut app);
    assert!(page.contains("2 tracks"), "{page}");
    // The rename's word took its place: the removal goes.
    let sent = app.update(Action::Tick).expect("the service is told");
    app.update(sent);
    read_again(&mut app, 0, &["One", "Two", "Three"]);
    assert_eq!(highlighted(&mut app), "1 Two");
    // Answered, the service's list is the one drawn again.
    read_again(&mut app, -1, &["Two", "Three"]);
    read_again(&mut app, 0, &["One", "Two", "Three"]);
    assert_eq!(highlighted(&mut app), "2 Two", "one put in again since");
}

#[test]
fn a_track_taken_out_of_another_playlist_lets_the_first_go() {
    let mut app = with_mine_holding(&["One", "Two"]);
    app.playlists.push(owned_playlist("other", "Other", true));
    press(&mut app, KeyCode::Char('x'));
    with_open_playlist(&mut app, "other");
    listed(&mut app, &["Four", "Five"]);
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed Four from Road · u to undo");
    let sent = app.update(Action::Tick);
    assert!(
        matches!(&sent, Some(Action::RemoveFromPlaylist { uuid, .. }) if uuid == "mine"),
        "{sent:?}"
    );
    assert!(sent.and_then(|sent| app.update(sent)).is_none());
    assert!(app.update(Action::Tick).is_none(), "the other's word is up");
    // `u` puts back the one whose word is up, in the playlist drawn.
    let read = open_request(&app);
    press(&mut app, KeyCode::Char('u'));
    assert_ne!(open_request(&app), read);
    assert!(word_gone(&mut app).is_none());
}

#[test]
fn a_held_track_added_to_its_playlist_again_is_put_back_and_the_service_hears_of_neither() {
    let mut app = with_mine_holding(&["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    // Found on another page, and added to the playlist it just left.
    let left = open_request(&app);
    press(&mut app, KeyCode::Char('J'));
    let add_to_mine = |app: &mut App| {
        app.prompt = Some(playlistedit::Prompt::AddTo {
            what: playlistedit::Addable::Track(crate::domain::TrackId("One".into())),
            title: "One".into(),
            selected: 0,
            naming: None,
            filter: String::new(),
            typing: false,
        });
        key(app, KeyCode::Down);
        key(app, KeyCode::Enter)
    };
    assert!(add_to_mine(&mut app).is_none(), "no add goes out");
    assert_eq!(said(&app), "put back in Mine");
    assert!(word_gone(&mut app).is_none(), "nor the removal");
    // Its playlist shows it again, read as the service has it.
    come_back_to_mine(&mut app, left, &["One", "Two"]);
    press(&mut app, KeyCode::Up);
    assert_eq!(highlighted(&mut app), "1 One");
    // Added again now that nothing is held back, it goes to the service.
    assert!(matches!(
        add_to_mine(&mut app),
        Some(Action::Edit(playlistedit::Edit::AddTo { uuid, .. })) if uuid == "mine"
    ));
    // One whose removal is on its way is not put back: the add waits for
    // the service to have taken it out, and puts it in again then.
    press(&mut app, KeyCode::Up);
    x_sent(&mut app);
    assert!(add_to_mine(&mut app).is_none());
    assert_eq!(said(&app), "still taking the last track out…");
}

#[test]
fn only_the_removals_the_service_has_not_heard_of_are_left_to_write_as_the_app_closes() {
    let mut app = with_mine_holding(&["One", "Two"]);
    app.playlists.push(owned_playlist("other", "Other", true));
    x_sent(&mut app);
    with_open_playlist(&mut app, "other");
    listed(&mut app, &["Four", "Five"]);
    press(&mut app, KeyCode::Char('x'));
    let four = vec![crate::domain::TrackId("Four".into())];
    assert_eq!(app.held_back(), [("other".to_string(), four)]);
}

#[test]
fn u_puts_back_from_another_view_while_the_word_is_up() {
    let mut app = with_mine_holding(&["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    let left = open_request(&app);
    press(&mut app, KeyCode::Char('J'));
    press(&mut app, KeyCode::Char('u'));
    assert_eq!(app.status, None);
    assert!(word_gone(&mut app).is_none(), "nothing was taken out");
    come_back_to_mine(&mut app, left, &["One", "Two"]);
}

#[test]
fn u_read_over_another_list_leaves_that_list_its_own_rows() {
    let mut app = with_mine_holding(&["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    // Two sections down, Tracks, whose rows are the account's own.
    press(&mut app, KeyCode::Char('J'));
    press(&mut app, KeyCode::Char('J'));
    app.update(Action::TracksLoaded {
        tracks: titled(&["Fav 1", "Fav 2"]),
        favourites: Some(Vec::new()),
        asked: 0,
    });
    assert_eq!(highlighted(&mut app), "1 Fav 1");
    press(&mut app, KeyCode::Char('u'));
    assert_eq!(app.status, None, "the word was up, and u took it back");
    assert_eq!(highlighted(&mut app), "1 Fav 1", "not the playlist's rows");
}

#[test]
fn x_and_a_move_wait_on_a_removal_the_service_has_not_answered() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    x_sent(&mut app);
    for (code, why) in [
        ('x', "the first is on its way"),
        ('>', "a move of a list about to change"),
    ] {
        assert!(key(&mut app, KeyCode::Char(code)).is_none(), "{why}");
        assert_eq!(said(&app), "still taking the last track out…");
    }
    assert!(app.update(Action::Tick).is_none(), "sent once");

    // Neither a rename answered meanwhile, with the read that shows it,
    // nor another error ends it.
    read_again(&mut app, 0, &["One", "Two", "Three"]);
    app.update(Action::Error("the radio could not be found".into()));
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "still taking the last track out…");
    // Answered, the read that shows it is still to come.
    app.update(edited(-1));
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "still taking the last track out…");
    listed(&mut app, &["Two", "Three"]);
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed Two from Mine · u to undo");

    // Refused: the playlist is read again, the track is back and x can
    // try again.
    let sent = word_gone(&mut app).expect("the service is told");
    app.update(sent);
    let read = open_request(&app);
    app.update(Action::RemovalRefused {
        uuid: "mine".into(),
        why: "not yours".into(),
    });
    assert_eq!(said(&app), "the track was not taken out: not yours");
    // Back at once: the read after a write that failed may fail too.
    assert!(drawn(&mut app).contains("Two"), "the row is back");
    assert_ne!(open_request(&app), read, "the playlist is asked for again");
    listed(&mut app, &["Two", "Three"]);
    press(&mut app, KeyCode::Up);
    assert_eq!(highlighted(&mut app), "1 Two");

    // Taken out, and the read after it failed: x does not wait on a read
    // that will not come.
    x_sent(&mut app);
    app.update(edited(-1));
    app.update(Action::OpenFailed {
        request: open_request(&app),
        message: "timed out".into(),
    });
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed Three from Mine · u to undo");
}

#[test]
fn the_word_of_a_key_refused_while_a_track_goes_out_goes_once_it_is_out() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    x_sent(&mut app);
    let refused = |app: &mut App| {
        key(app, KeyCode::Char('x'));
        assert_eq!(said(app), "still taking the last track out…");
    };
    refused(&mut app);
    app.update(edited(-1));
    assert_eq!(said(&app), "");
    // Pressed again before the read that shows it.
    refused(&mut app);
    listed(&mut app, &["Two", "Three"]);
    assert_eq!(said(&app), "");

    // Nor does the answer for one playlist end the wait on another.
    x_sent(&mut app);
    app.playlists.push(owned_playlist("rest", "Rest", true));
    with_open_playlist(&mut app, "rest");
    listed(&mut app, &["Four", "Five"]);
    x_sent(&mut app);
    refused(&mut app);
    app.update(edited(-1));
    assert_eq!(said(&app), "still taking the last track out…");
}

#[test]
fn a_move_lets_a_held_track_go_first() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Char('x'));
    assert!(key(&mut app, KeyCode::Char('>')).is_none());
    assert_eq!(said(&app), "still taking the last track out…");
    assert_eq!(highlighted(&mut app), "1 Two", "not moved");
    assert!(matches!(
        app.update(Action::Tick),
        Some(Action::RemoveFromPlaylist { .. })
    ));
}

#[test]
fn x_waits_on_nothing_the_loop_never_sent() {
    // Without a session the loop sends no removal, so none is waited on.
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    let session = app.session.take();
    app.update(Action::RemoveFromPlaylist {
        uuid: "mine".into(),
        rows: vec![crate::domain::TrackId("One".into())],
    });
    app.session = session;
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed One from Road · u to undo");

    // Nor one sent on a session that has since ended, once signed in again.
    x_sent(&mut app);
    app.update(Action::SessionExpired);
    app.session = Some(sample_session());
    listed(&mut app, &["One", "Two", "Three"]);
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed One from Road · u to undo");

    // One held back when the session ended is never sent: the next
    // account must not hear of it.
    app.update(Action::SessionExpired);
    app.session = Some(sample_session());
    assert!(word_gone(&mut app).is_none());

    // Nor one held back as another account signs in.
    listed(&mut app, &["One", "Two", "Three"]);
    key(&mut app, KeyCode::Char('x'));
    app.update(Action::SessionOpened(sample_session()));
    assert!(word_gone(&mut app).is_none());
}

#[test]
fn the_playlist_keys_open_their_prompts_and_x_takes_a_track_out() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = vec![crate::domain::Track::sample(
        "A Song",
        "Someone",
        std::time::Duration::ZERO,
    )];
    app.playlists = vec![
        owned_playlist("mine", "Mine", true),
        owned_playlist("theirs", "Theirs", false),
    ];

    assert!(key(&mut app, KeyCode::Char('P')).is_none());
    assert!(
        matches!(&app.prompt, Some(playlistedit::Prompt::AddTo { title, .. }) if title == "A Song")
    );
    // The prompt has the keyboard: q is a letter in a name, Esc closes.
    assert!(key(&mut app, KeyCode::Enter).is_none());
    assert!(key(&mut app, KeyCode::Char('q')).is_none());
    assert!(
        matches!(&app.prompt, Some(playlistedit::Prompt::AddTo { naming: Some(n), .. }) if n == "q")
    );
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Edit(playlistedit::Edit::Create { name, then_add })) => {
            assert_eq!(name, "q");
            assert!(then_add.is_some());
        }
        other => panic!("expected a create, got {other:?}"),
    }
    assert!(app.prompt.is_none(), "the prompt closes on its answer");

    key(&mut app, KeyCode::Char('N'));
    assert!(matches!(
        app.prompt,
        Some(playlistedit::Prompt::NewPlaylist { .. })
    ));
    key(&mut app, KeyCode::Esc);
    assert!(app.prompt.is_none());

    // m and D act on the open playlist, and only on the account's own.
    with_open_playlist(&mut app, "theirs");
    assert!(key(&mut app, KeyCode::Char('m')).is_none());
    assert!(app.prompt.is_none(), "not yours: no prompt");
    assert!(key(&mut app, KeyCode::Char('x')).is_none(), "nor a removal");
    with_open_playlist(&mut app, "mine");
    key(&mut app, KeyCode::Char('m'));
    assert!(
        matches!(&app.prompt, Some(playlistedit::Prompt::Rename { uuid, name }) if uuid == "mine" && name == "Mine")
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('D'));
    assert!(
        matches!(&app.prompt, Some(playlistedit::Prompt::Delete { uuid, .. }) if uuid == "mine")
    );
    key(&mut app, KeyCode::Char('n'));
    assert!(app.prompt.is_none(), "anything but y keeps it");
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(said(&app), "Removed A Song from Road · u to undo");

    // A deleted playlist that was open closes; a renamed one shows
    // its new name in the heading, from the reloaded list.
    app.update(Action::PlaylistsLoaded(vec![owned_playlist(
        "mine", "Mine 2", true,
    )]));
    let next = app.update(Action::PlaylistEdited {
        message: "renamed".into(),
        uuid: "mine".into(),
        deleted: false,
        count_delta: 0,
    });
    assert!(next.is_none());
    assert_eq!(app.open.as_ref().map(|o| o.title.as_str()), Some("Mine 2"));
    // A track in moves the count in place, no reload needed.
    app.update(Action::PlaylistEdited {
        message: "added".into(),
        uuid: "mine".into(),
        deleted: false,
        count_delta: 1,
    });
    assert_eq!(app.playlists[0].track_count, 4);
    let next = app.update(Action::PlaylistEdited {
        message: "playlist deleted".into(),
        uuid: "mine".into(),
        deleted: true,
        count_delta: 0,
    });
    assert!(matches!(next, Some(Action::CloseCollection)));
}

#[test]
fn neither_back_nor_forward_comes_to_a_playlist_deleted_since_it_was_open() {
    // `]` opened it again, with its tracks, once its page had closed; and
    // `[` where it had been left for Settings, then deleted from the list.
    let mut found = Vec::new();
    for (left_by, looked_for_by) in [("", "]"), ("[", "]"), ("73", "[[")] {
        let mut app = signed_in(sidebar::Section::Playlists);
        app.playlists = vec![owned_playlist("mine", "Mine", true)];
        press(&mut app, KeyCode::Enter);
        app.update(Action::CollectionLoaded {
            request: open_request(&app),
            tracks: some_tracks(&["A Song"]),
        });
        assert!(drawn(&mut app).contains("A Song"));
        for c in left_by.chars() {
            press(&mut app, KeyCode::Char(c));
        }
        if let Some(close) = app.update(playlist_deleted("mine")) {
            app.update(close);
        }
        for c in looked_for_by.chars() {
            press(&mut app, KeyCode::Char(c));
            if drawn(&mut app).contains("A Song") {
                found.push((left_by, looked_for_by));
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_playlist_lit_in_p_s_list_stays_lit_as_the_playlists_are_read_again() {
    // The playlist made for the last song lands while the next one's is
    // being chosen, at the top, as TIDAL lists the newest first.
    let mine = |titles: &[&str]| -> Vec<_> {
        let own = |title: &&str| owned_playlist(title, title, true);
        titles.iter().map(own).collect()
    };
    let added_to = |keys: &[KeyCode], read: &[&str]| {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.tracks = some_tracks(&["A Song"]);
        app.playlists = mine(&["Rain", "Road", "Moon"]);
        keys.iter().for_each(|code| press(&mut app, *code));
        app.update(Action::PlaylistsLoaded(mine(read)));
        match key(&mut app, KeyCode::Enter) {
            Some(Action::Edit(playlistedit::Edit::AddTo { uuid, .. })) => uuid,
            None => drawn(&mut app),
            other => panic!("neither an add nor a question: {other:?}"),
        }
    };
    let (p, down) = (KeyCode::Char('P'), KeyCode::Down);
    let read = ["New", "Rain", "Road", "Moon"];
    assert_eq!(added_to(&[p, down, down], &read), "Road");
    // Among those a search found, where another one lands before it.
    let ro = ['/', 'r', 'o'].map(KeyCode::Char);
    let searched = [&[p], &ro[..], &[down]].concat();
    assert_eq!(added_to(&searched, &["Roma", "Moon", "Road"]), "Road");
    // Gone from the library, the cursor is on the first row, which only
    // asks for a name.
    let asked = added_to(&[p, down], &["Road", "Moon"]);
    assert!(asked.contains("A new playlist for \"A Song\""), "{asked}");
    // Under a search too, though the first it finds by then is another.
    let asked = added_to(&searched, &["Roma", "Moon"]);
    assert!(asked.contains("A new playlist for \"A Song\""), "{asked}");
}

#[test]
fn the_queue_moves_past_a_blocked_track_when_the_one_before_ends() {
    // Explicit content turned off, and such a track in the middle of
    // the queue: the queue used to stop dead on it, since the refused
    // start never finished and so never moved the queue on.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.config.playback.explicit = false;
    let secs = |n| std::time::Duration::from_secs(n);
    let mut a = crate::domain::Track::sample("Before", "A", secs(1));
    a.id = crate::domain::TrackId::from(1);
    let mut b = crate::domain::Track::sample("Explicit", "B", secs(1));
    b.id = crate::domain::TrackId::from(2);
    b.explicit = true;
    let mut c = crate::domain::Track::sample("After", "C", secs(1));
    c.id = crate::domain::TrackId::from(3);
    app.queue
        .start_context(vec![a.clone(), b.clone(), c], 0, None);
    app.now_playing.track = Some(a);

    let next = app.update(finished());
    assert!(matches!(next, Some(Action::PlayQueued)), "got {next:?}");
    assert_eq!(
        app.queue.current().map(|t| t.title.as_str()),
        Some("After"),
        "the blocked track is passed over"
    );
    assert!(
        app.status.as_ref().is_some_and(|n| n.contains("explicit")),
        "and the user is told why: {:?}",
        app.status
    );

    // Nothing allowed is left: the queue ends, as it would without them.
    // Without autoplay, which would otherwise follow the end of it.
    app.config.playback.autoplay = false;
    let mut d = crate::domain::Track::sample("Also explicit", "D", secs(1));
    d.id = crate::domain::TrackId::from(4);
    d.explicit = true;
    app.queue.start_context(vec![b, d], 0, None);
    let next = app.update(finished());
    assert!(next.is_none(), "got {next:?}");
    assert!(!app.now_playing.playing);
}

#[test]
fn f_on_an_open_radio_saves_the_playlist_it_is() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let mut seed = crate::domain::Track::sample("Seed", "A", std::time::Duration::from_secs(1));
    seed.id = crate::domain::TrackId::from(1);
    app.now_playing.track = Some(seed);
    app.update(Action::PlayTrackRadio);
    assert_eq!(
        app.selected_favourable(),
        None,
        "not named yet: F has nothing to save"
    );

    app.update(Action::RadioNamed {
        seed: crate::domain::TrackId::from(1),
        playlist: "mix:0017".into(),
    });
    assert_eq!(
        app.selected_favourable(),
        Some((
            Favourable::Playlist("mix:0017".into()),
            "Seed Radio".to_string()
        ))
    );
    assert!(matches!(
        key(&mut app, KeyCode::Char('F')),
        Some(Action::ToggleFollow)
    ));
}

#[test]
fn f_takes_out_a_playlist_the_library_lists_under_another_id() {
    // Apple Music gives a curator's playlist an id of the library's own once
    // it is saved, so its page is a favourite no list here has.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![owned_playlist("p.mine", "Mine", true)];
    with_open_playlist(&mut app, "pl.curated");
    app.favourites.playlists.mark("pl.curated".into(), true);
    assert!(matches!(
        key(&mut app, KeyCode::Char('F')),
        Some(Action::ToggleFollow)
    ));
}

#[test]
fn r_does_nothing_inside_the_radio_it_would_open() {
    // In a radio, the rows carry their radios, and the seed's is the
    // one on screen: R over it opened the same radio over itself,
    // reloading the list and losing the place in it.
    let mut app = signed_in(sidebar::Section::Tracks);
    let secs = |n| std::time::Duration::from_secs(n);
    let mut seed = crate::domain::Track::sample("Seed", "A", secs(1));
    seed.id = crate::domain::TrackId::from(1);
    app.queue.start_context(vec![seed.clone()], 0, None);
    app.now_playing.track = Some(seed.clone());
    app.update(Action::PlayTrackRadio);
    assert!(
        app.radio_is_open(&crate::domain::TrackId::from(1)),
        "the radio is up"
    );

    let mut other = crate::domain::Track::sample("Other", "B", secs(1));
    other.id = crate::domain::TrackId::from(2);
    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: vec![seed, other],
    });
    assert_eq!(app.track_radio(), Some(crate::domain::TrackId::from(1)));
    assert!(
        key(&mut app, KeyCode::Char('R')).is_none(),
        "R over the seed of the open radio does nothing"
    );
    app.tracklist.selected = 1;
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('R')),
            Some(Action::PlayTrackRadio)
        ),
        "another row's radio still opens"
    );
}

#[test]
fn the_playing_tracks_words_are_asked_of_its_service_too() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let server = super::HeldSignIn {
        at: "https://music.example.org",
    };
    app.session = Some(crate::catalogue::Session::sample_on(std::sync::Arc::new(
        server,
    )));
    let track = crate::domain::Track::sample("Song", "Someone", std::time::Duration::from_secs(90));
    app.now_playing.track = Some(track.clone());

    let (query, own) = app
        .lyrics_ask(&track.id)
        .expect("the playing track is asked");
    assert_eq!(own.map(|source| source.name()), Some("Server"));
    assert_eq!(
        query.id_for("jellyfin"),
        Some(track.id.0.as_str()),
        "the service looks its own track up by id"
    );
    let other = crate::domain::TrackId::from(7);
    assert!(
        app.lyrics_ask(&other).is_none(),
        "a track that is no longer playing is not asked"
    );
}

#[tokio::test(start_paused = true)]
async fn another_kind_of_lyrics_put_first_has_the_words_looked_up_again() {
    let mut app = signed_in(sidebar::Section::Settings);
    let track = crate::domain::Track::sample("Song", "Someone", std::time::Duration::from_secs(90));
    app.now_playing.track = Some(track.clone());
    let sheet = lyricsview::Found::Sheet {
        lyrics: lyrics::plain("Words"),
        credit: Vec::new(),
    };
    app.lyrics.found.insert(track.id.clone(), sheet);
    let search = tokio::spawn(std::future::pending::<()>());
    app.lyrics_task = Some((track.id.clone(), search.abort_handle()));

    go_to_setting(&mut app, settings::Setting::LyricsFirst);
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(app.config.lyrics.prefer, crate::config::LyricsFirst::Duets);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(1), search).await;
    let given_up = matches!(ended, Ok(Err(e)) if e.is_cancelled());
    assert!(given_up, "the search by the last one goes on");
    // What it had already sent, taken after the key.
    app.update(Action::LyricsLoaded {
        id: track.id.clone(),
        found: lyricsview::Found::Nothing,
    });
    let asked = key(&mut app, KeyCode::Char('L')).and_then(|open| app.update(open));
    assert!(
        matches!(asked, Some(Action::LoadLyrics(ref id)) if *id == track.id),
        "{asked:?}"
    );
}

#[test]
fn l_opens_the_lyrics_and_asks_for_the_playing_tracks_words_once() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = crate::domain::Track::sample("Song", "Someone", std::time::Duration::from_secs(90));
    app.now_playing.track = Some(track.clone());

    let action = key(&mut app, KeyCode::Char('L')).expect("L is bound");
    assert!(matches!(action, Action::ToggleLyrics));
    let asked = app.update(action);
    assert!(
        matches!(asked, Some(Action::LoadLyrics(ref id)) if *id == track.id),
        "opening asks for the words, got {asked:?}"
    );
    assert!(app.lyrics.open);

    // Keys over the pane: j and k scroll it, space still pauses.
    assert!(key(&mut app, KeyCode::Char('j')).is_none());
    assert_eq!(app.lyrics.scroll, 1);
    assert!(matches!(
        key(&mut app, KeyCode::Char(' ')),
        Some(Action::TogglePause)
    ));

    app.update(Action::LyricsLoaded {
        id: track.id.clone(),
        found: lyricsview::Found::Nothing,
    });
    // The same track starting again is not searched again.
    let again = app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    assert!(again.is_none(), "got {again:?}");
    assert!(
        app.lyrics.following,
        "a track starting follows from the top"
    );

    assert!(matches!(
        key(&mut app, KeyCode::Esc),
        Some(Action::ToggleLyrics)
    ));
    app.update(Action::ToggleLyrics);
    assert!(!app.lyrics.open);
}

#[test]
fn a_sheet_found_later_for_the_playing_track_takes_the_early_ones_place_from_the_top() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let length = std::time::Duration::from_secs(90);
    let track = crate::domain::Track::sample("Song", "Someone", length);
    app.now_playing.track = Some(track.clone());
    app.update(Action::ToggleLyrics);
    let sheet = |words: &str| lyricsview::Found::Sheet {
        lyrics: lyrics::plain(words),
        credit: Vec::new(),
    };
    let early = sheet("Early\nwords\nhere");
    app.update(Action::LyricsLoaded {
        id: track.id.clone(),
        found: early,
    });
    key(&mut app, KeyCode::Char('j'));
    // Another track's answer leaves this one where it was scrolled to.
    app.update(Action::LyricsLoaded {
        id: crate::domain::TrackId::from(1),
        found: sheet("Elsewhere"),
    });
    assert_eq!((app.lyrics.scroll, app.lyrics.following), (1, false));
    app.update(Action::LyricsLoaded {
        id: track.id.clone(),
        found: sheet("Better\nwords"),
    });
    assert_eq!((app.lyrics.scroll, app.lyrics.following), (0, true));
    let text = super::drawn(&mut app);
    assert!(text.contains("Better"), "{text}");
}

#[test]
fn words_a_source_could_not_be_asked_for_are_asked_again_when_the_pane_opens_again() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = crate::domain::Track::sample("Song", "Someone", std::time::Duration::from_secs(90));
    app.now_playing.track = Some(track.clone());
    assert!(matches!(
        app.update(Action::ToggleLyrics),
        Some(Action::LoadLyrics(_))
    ));
    app.update(Action::LyricsLoaded {
        id: track.id.clone(),
        found: lyricsview::Found::Unanswered,
    });
    let text = super::drawn(&mut app);
    assert!(text.contains("did not answer"), "{text}");

    // Not on every event: a source that is down would be asked in a loop.
    let again = app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    assert!(again.is_none(), "got {again:?}");

    // Closed and opened again, it is asked again.
    app.update(Action::ToggleLyrics);
    let asked = app.update(Action::ToggleLyrics);
    assert!(
        matches!(asked, Some(Action::LoadLyrics(ref id)) if *id == track.id),
        "got {asked:?}"
    );
}

/// What the scrobblers were last told to show, taken from the outbox: the
/// title playing and how far into it, or nothing.
fn shown(app: &mut App) -> Option<String> {
    use crate::scrobble::Now;
    let now = app.scrobble_outbox.now_playing.take();
    now.map(|now| match now {
        Now::Playing { play, at, .. } => format!("{} at {}s", play.title, at.as_secs()),
        Now::Stopped => "nothing".to_owned(),
    })
}

#[test]
fn the_scrobblers_show_the_track_from_where_it_plays_and_nothing_once_it_stops() {
    // teal.fm keeps a status until the moment it works out the track ends,
    // from where it was told the track is: each move tells it again, and
    // a stop takes it back.
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = |title: &str| {
        let mut track = crate::domain::Track::sample(title, "Someone", secs(200));
        track.id = crate::domain::TrackId::from(title);
        track
    };
    let start = |app: &mut App, title: &str| {
        // Loaded, as choosing it does.
        app.now_playing.track = Some(track(title));
        app.unloaded = false;
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
    };
    start(&mut app, "Song");
    assert_eq!(shown(&mut app).as_deref(), Some("Song at 0s"));
    hear(&mut app, 0, 30);
    assert_eq!(shown(&mut app), None, "playing on is no news");
    app.update(Action::TogglePause);
    assert_eq!(shown(&mut app).as_deref(), Some("nothing"), "paused");
    app.update(Action::SeekForward);
    assert_eq!(shown(&mut app), None, "moved while showing nothing");
    app.update(Action::TogglePause);
    assert_eq!(shown(&mut app).as_deref(), Some("Song at 40s"), "resumed");
    app.update(Action::SeekForward);
    assert_eq!(shown(&mut app).as_deref(), Some("Song at 50s"), "moved");
    hear(&mut app, 50, 200);
    app.update(finished());
    let over = shown(&mut app);
    assert_eq!(over.as_deref(), Some("nothing"), "over, nothing after it");

    // Another chosen and not started yet stopped it at once: a move now
    // is not of the one shown.
    start(&mut app, "Loaded over");
    assert_eq!(shown(&mut app).as_deref(), Some("Loaded over at 0s"));
    app.now_playing.track = Some(track("Chosen"));
    app.update(Action::SeekForward);
    let chosen = shown(&mut app);
    assert_eq!(chosen.as_deref(), Some("nothing"), "another chosen");

    start(&mut app, "Given up");
    let message = "cannot seek".to_owned();
    let id = crate::domain::TrackId::from("Given up");
    app.update(Action::PlaybackFailed { id, message });
    let given_up = shown(&mut app);
    assert_eq!(
        given_up.as_deref(),
        Some("nothing"),
        "given up on as it played"
    );

    start(&mut app, "Refused");
    let refused = crate::playback::PlaybackEvent::Error("gone".into());
    app.update(Action::Playback(refused));
    let stopped = shown(&mut app);
    assert_eq!(stopped.as_deref(), Some("nothing"), "the engine stopped");

    start(&mut app, "Left");
    app.update(Action::SwitchProvider);
    let left = shown(&mut app);
    assert_eq!(left.as_deref(), Some("nothing"), "the service left");
}

#[test]
fn a_track_whose_stream_broke_is_left_for_the_next_as_a_skip_is() {
    // Finished is for a track that got to its end, as Sonora reports it.
    use crate::scrobble::Heard;
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = |title: &str| {
        let mut track = crate::domain::Track::sample(title, "Someone", secs(200));
        track.id = crate::domain::TrackId::from(title);
        track
    };
    app.queue
        .start_context(vec![track("Broke"), track("Next")], 0, None);
    app.now_playing.track = Some(track("Broke"));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    hear(&mut app, 0, 60);
    app.update(finished());
    let left = heard(&app).into_iter().find_map(|heard| match heard {
        Heard::Streamed(s) => Some(s.stopped),
        _ => None,
    });
    assert_eq!(left, Some(music::Cause::Skipped));
}

#[test]
fn a_track_that_played_long_enough_becomes_a_listen_in_the_outbox() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let started = |app: &mut App, title: &str| {
        let duration = std::time::Duration::from_secs(200);
        let mut track = crate::domain::Track::sample(title, "Someone", duration);
        track.id = crate::domain::TrackId::from(title);
        app.now_playing.track = Some(track);
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
    };
    started(&mut app, "First");
    assert_eq!(
        shown(&mut app).as_deref(),
        Some("First at 0s"),
        "the services hear what started"
    );
    assert!(app.listen.is_some());

    // Skipped after twenty seconds: not a listen.
    hear(&mut app, 0, 20);
    started(&mut app, "Second");
    assert!(
        app.scrobble_outbox.finished.is_empty(),
        "twenty seconds of two hundred"
    );
    assert_eq!(shown(&mut app).as_deref(), Some("Second at 0s"));

    // Played to the end: a listen.
    hear(&mut app, 0, 199);
    app.update(finished());
    assert_eq!(app.scrobble_outbox.finished.len(), 1);
    assert_eq!(app.scrobble_outbox.finished[0].play.title, "Second");
    assert!(app.listen.is_none(), "and nothing is in progress");

    // A track that failed to play is no listen either.
    started(&mut app, "Third");
    app.update(Action::PlaybackFailed {
        id: crate::domain::TrackId::from(1),
        message: "no".into(),
    });
    assert!(app.listen.is_none());
}

#[test]
fn a_listen_counts_by_the_share_of_the_track_the_config_asks_for() {
    // Some scrobble only what they nearly heard through, and not a long
    // mix left after four minutes. What counts is what was heard: a jump
    // near the end is not a listen.
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.config.scrobble.percent = Some(80);
    app.config.scrobble.four_minutes = Some(false);
    // Listed at `length`, and, when the stream says its own once it
    // opens, `audio` long.
    let opened = |app: &mut App, title: &str, length: u64, audio: Option<u64>| {
        let mut track = crate::domain::Track::sample(title, "Someone", secs(length));
        track.id = crate::domain::TrackId::from(title);
        app.now_playing.track = Some(track);
        if let Some(audio) = audio {
            app.update(Action::Playback(crate::playback::PlaybackEvent::Length {
                id: Some(crate::domain::TrackId::from(title)),
                duration: secs(audio),
            }));
        }
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
    };
    let start = |app: &mut App, title: &str, length: u64| opened(app, title, length, None);
    start(&mut app, "Three quarters", 200);
    hear(&mut app, 0, 150);
    start(&mut app, "Most of it", 200);
    hear(&mut app, 0, 170);
    start(&mut app, "Four minutes of a mix", 600);
    hear(&mut app, 0, 250);
    start(&mut app, "Jumped near the end", 200);
    hear(&mut app, 0, 10);
    hear(&mut app, 180, 190);
    // Listed longer than its audio, which the stream says is 160 s:
    // played out, it was heard through.
    opened(&mut app, "Listed long", 210, Some(160));
    hear(&mut app, 0, 160);
    app.update(finished());
    // What a stream said is of that load: played again with no word, the
    // listed length stands.
    start(&mut app, "Listed long", 210);
    hear(&mut app, 0, 160);
    app.update(finished());
    // Said once it had started, it is that listen's alone.
    start(&mut app, "Said late", 210);
    app.update(Action::Playback(crate::playback::PlaybackEvent::Length {
        id: Some(crate::domain::TrackId::from("Said late")),
        duration: secs(160),
    }));
    hear(&mut app, 0, 160);
    app.update(finished());
    start(&mut app, "Said late", 210);
    hear(&mut app, 0, 160);
    app.update(finished());
    // A stream that says it is of no length says nothing.
    opened(&mut app, "Said naught", 200, Some(0));
    hear(&mut app, 0, 200);
    app.update(finished());
    // A stream that broke at two minutes ends as one played out does,
    // and was not heard through. Where the audio stopped is no measure
    // of what there was to hear.
    opened(&mut app, "Cut short", 200, Some(200));
    hear(&mut app, 0, 120);
    app.update(finished());
    // Nor is it when the stream says nothing: the listed length stands,
    // as it does in Sonora.
    start(&mut app, "Listed long, said nothing", 210);
    hear(&mut app, 0, 160);
    app.update(finished());
    // Jumped to its end: it ends, and was not heard.
    start(&mut app, "Jumped to the end", 200);
    hear(&mut app, 0, 10);
    hear(&mut app, 199, 199);
    app.update(finished());
    start(&mut app, "Last", 200);
    let filed: Vec<_> = app
        .scrobble_outbox
        .finished
        .iter()
        .map(|f| f.play.title.as_str())
        .collect();
    assert_eq!(
        filed,
        ["Most of it", "Listed long", "Said late", "Said naught"]
    );
}

#[test]
fn a_listen_earned_before_the_engine_refuses_the_next_track_is_still_filed() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Heard",
        "Someone",
        std::time::Duration::from_secs(200),
    ));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    hear(&mut app, 0, 180);
    // Spotify's keys refused, a network YouTube Music turns away: the load
    // stopped what played before it, and nothing plays after.
    app.update(Action::Playback(crate::playback::PlaybackEvent::Error(
        "refused".into(),
    )));
    let filed: Vec<&str> = app
        .scrobble_outbox
        .finished
        .iter()
        .map(|l| l.play.title.as_str())
        .collect();
    assert_eq!(filed, ["Heard"]);
    assert!(app.listen.is_none());
}

#[test]
fn a_listen_earned_before_the_next_track_fails_or_the_service_is_left_is_still_filed() {
    let mut app = signed_in(sidebar::Section::Tracks);
    let three_minutes_of = |app: &mut App, title: &str| {
        app.now_playing.track = Some(crate::domain::Track::sample(
            title,
            "Someone",
            std::time::Duration::from_secs(200),
        ));
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
        hear(app, 0, 180);
    };
    let filed = |app: &App| -> Vec<String> {
        let finished = &app.scrobble_outbox.finished;
        finished.iter().map(|l| l.play.title.clone()).collect()
    };

    // The next one chosen would not load: the one heard is over all the same.
    three_minutes_of(&mut app, "First");
    app.update(Action::PlaybackFailed {
        id: crate::domain::TrackId::from(1),
        message: "no".into(),
    });
    assert_eq!(filed(&app), ["First"]);

    // Kept over the switch, to go out with the next send.
    three_minutes_of(&mut app, "Second");
    let left = app.session.clone().expect("signed in");
    app.update(Action::SwitchProvider);
    assert_eq!(filed(&app), ["First", "Second"]);
    assert!(app.listen.is_none());
    // The stop goes to the service the track came from, left or not.
    let stop = crate::scrobble::Heard::Report(
        crate::domain::TrackId::from(0),
        music::Report::Stopped,
        std::time::Duration::from_secs(180),
    );
    assert!(app.session.is_none());
    assert!(matches!(
        app.scrobble_outbox.heard.as_slice(),
        [
            ..,
            (to, stopped),
            (_, crate::scrobble::Heard::Played(..)),
            (_, crate::scrobble::Heard::Streamed(_)),
        ] if std::sync::Arc::ptr_eq(to, &left) && *stopped == stop
    ));
}

/// What the service the track came from was told, in order.
fn heard(app: &App) -> Vec<crate::scrobble::Heard> {
    let heard = app.scrobble_outbox.heard.iter();
    heard.map(|(_, heard)| heard.clone()).collect()
}

#[test]
fn a_file_with_no_tags_played_to_the_end_counts_on_its_server_and_nowhere_else() {
    use crate::scrobble::Heard;
    let mut app = signed_in(sidebar::Section::Tracks);
    let untagged = crate::domain::Track::sample("", "", std::time::Duration::from_secs(200));
    let id = untagged.id.clone();
    app.now_playing.track = Some(untagged);
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    assert_eq!(shown(&mut app), None, "no scrobbler");
    hear(&mut app, 0, 199);
    app.update(finished());
    assert!(matches!(
        heard(&app).as_slice(),
        [
            ..,
            Heard::Report(_, music::Report::Stopped, _),
            Heard::Played(played, _),
            Heard::Streamed(_),
        ] if *played == id
    ));
    assert!(app.scrobble_outbox.finished.is_empty(), "no scrobbler");

    // Under half of it is no listen there either.
    app.scrobble_outbox.heard.clear();
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    hear(&mut app, 0, 99);
    app.update(Action::PlaybackFailed {
        id: id.clone(),
        message: "gone".into(),
    });
    assert!(!heard(&app).iter().any(|h| matches!(h, Heard::Played(..))));
}

#[test]
fn a_service_switched_off_in_settings_still_hears_its_plays_and_the_scrobblers_none() {
    use crate::scrobble::Heard;
    let mut app = on_setting(settings::Setting::ScrobbleService);
    let tidal = std::sync::Arc::new(tidal::TidalProvider::new());
    app.session = Some(crate::catalogue::Session::sample_on(tidal));
    // What counts is the service signed in to, not the one configured.
    app.config.provider.kind = crate::config::ProviderKind::Spotify;
    assert!(drawn(&mut app).contains("On for TIDAL"));
    press(&mut app, KeyCode::Char('l'));
    assert!(drawn(&mut app).contains("Off for TIDAL"));
    let play_through = |app: &mut App| {
        app.scrobble_outbox.heard.clear();
        app.now_playing.track = Some(crate::domain::Track::sample(
            "Song",
            "Someone",
            std::time::Duration::from_secs(200),
        ));
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
        let shown = shown(app);
        hear(app, 0, 199);
        app.update(finished());
        shown
    };
    assert_eq!(play_through(&mut app), None, "nothing shown");
    assert!(
        heard(&app).iter().any(|h| matches!(h, Heard::Played(..))),
        "TIDAL counts it"
    );
    assert!(
        app.scrobble_outbox.finished.is_empty(),
        "the scrobblers do not"
    );

    press(&mut app, KeyCode::Char('l'));
    assert_eq!(play_through(&mut app).as_deref(), Some("Song at 0s"));
    assert_eq!(app.scrobble_outbox.finished.len(), 1, "switched back on");

    // Switched off while a track plays, the scrobblers stop showing it.
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    assert_eq!(shown(&mut app).as_deref(), Some("Song at 0s"));
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(shown(&mut app).as_deref(), Some("nothing"));
}

#[test]
fn a_track_that_ends_before_the_next_sign_in_ends_on_the_session_that_expired() {
    use crate::scrobble::Heard;
    // A fetch the service refused signs the app out, and the track plays
    // on: it ends where it really ends, through the session it played on.
    let mut app = signed_in(sidebar::Section::Tracks);
    let first = app.session.clone().expect("signed in");
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Song",
        "Someone",
        std::time::Duration::from_secs(200),
    ));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    hear(&mut app, 0, 150);
    app.update(Action::SessionExpired);
    assert!(app.listen.is_some(), "still playing");
    hear(&mut app, 151, 200);
    app.update(finished());
    assert!(matches!(
        app.scrobble_outbox.heard.as_slice(),
        [
            ..,
            (to, Heard::Report(_, music::Report::Stopped, at)),
            (_, Heard::Played(..)),
            (_, Heard::Streamed(_)),
        ] if at.as_secs() == 200 && std::sync::Arc::ptr_eq(to, &first)
    ));
    assert_eq!(app.scrobble_outbox.finished.len(), 1, "and scrobbled");
}

#[test]
fn a_track_whose_length_comes_after_its_start_counts_when_played_through() {
    use crate::scrobble::Heard;
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    // A YouTube Music quick pick comes with no duration; the stream has one.
    app.now_playing.track = Some(crate::domain::Track::sample("Pick", "Someone", secs(0)));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Length {
        id: None,
        duration: secs(200),
    }));
    assert!(
        matches!(
            &app.scrobble_outbox.now_playing,
            Some(crate::scrobble::Now::Playing { play, .. }) if play.duration == secs(200)
        ),
        "the services are shown how long it is, which teal.fm keeps its status for"
    );
    hear(&mut app, 0, 199);
    app.update(finished());
    assert!(
        matches!(
            heard(&app).as_slice(),
            [
                ..,
                Heard::Report(_, music::Report::Stopped, end),
                Heard::Played(..),
                Heard::Streamed(streamed),
            ] if *end == secs(200) && streamed.played == secs(200)
        ),
        "run out, it was heard to its end, a second after the last report"
    );
    assert_eq!(app.scrobble_outbox.finished.len(), 1);

    // The length of the next one chosen, told before it starts, is its
    // own: the listen in progress keeps the one it had.
    let started = || {
        Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        })
    };
    let mut heard_one = crate::domain::Track::sample("Heard", "Someone", secs(200));
    heard_one.id = crate::domain::TrackId::from("heard");
    app.now_playing.track = Some(heard_one);
    app.update(started());
    hear(&mut app, 0, 180);
    app.now_playing.track = Some(crate::domain::Track::sample("Next", "Someone", secs(0)));
    app.update(Action::Playback(crate::playback::PlaybackEvent::Length {
        id: None,
        duration: secs(20),
    }));
    app.update(started());
    assert_eq!(app.scrobble_outbox.finished.len(), 2, "180 seconds of 200");
}

#[test]
fn a_track_of_no_known_length_that_runs_out_played_out_where_it_got() {
    use crate::scrobble::Heard;
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    // Neither the service nor its stream said how long it was: running
    // out is the only word that it got to its end, with something after
    // it in the queue or nothing.
    let track = |title: &str| {
        let mut track = crate::domain::Track::sample(title, "Someone", secs(0));
        track.id = crate::domain::TrackId::from(title);
        track
    };
    let started = || {
        Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        })
    };
    // How it was left, and where the service was told it stopped.
    let left = |app: &App| {
        let heard = heard(app);
        let cause = heard.iter().find_map(|heard| match heard {
            Heard::Streamed(s) => Some(s.stopped),
            _ => None,
        });
        let stop = heard.iter().find_map(|heard| match heard {
            Heard::Report(_, music::Report::Stopped, at) => Some(*at),
            _ => None,
        });
        (cause, stop)
    };
    for queued in [vec![track("Pick"), track("Next")], vec![track("Pick")]] {
        app.queue.start_context(queued, 0, None);
        app.now_playing.track = Some(track("Pick"));
        app.update(started());
        hear(&mut app, 0, 150);
        app.scrobble_outbox.heard.clear();
        app.update(finished());
        let ran_out = (Some(music::Cause::Finished), Some(secs(150)));
        assert_eq!(left(&app), ran_out);
    }
    // Left for another before it ran out, it was skipped.
    app.now_playing.track = Some(track("Pick"));
    app.update(started());
    hear(&mut app, 0, 150);
    app.scrobble_outbox.heard.clear();
    app.now_playing.track = Some(track("Other"));
    app.update(started());
    assert_eq!(left(&app), (Some(music::Cause::Skipped), Some(secs(150))));
}

#[test]
fn an_engine_started_again_under_a_track_keeps_its_listen_and_a_replay_counts_again() {
    use crate::scrobble::Heard;
    use music::Report::{Paused, Playing, Stopped};
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = crate::domain::Track::sample("Song", "Someone", secs(200));
    let id = track.id.clone();
    app.now_playing.track = Some(track);
    let started = |app: &mut App| {
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
    };
    started(&mut app);
    hear(&mut app, 0, 180);
    app.scrobble_outbox.heard.clear();

    // The output changed, or an engine that reads its settings only as it
    // starts took new ones: a new engine picks the track up where it was,
    // and says it started.
    started(&mut app);
    assert_eq!(heard(&app), [Heard::Report(id.clone(), Playing, secs(180))]);
    assert_eq!(app.now_playing.position, secs(180), "picked up there");
    assert!(app.scrobble_outbox.finished.is_empty(), "no listen yet");

    // Paused when the engine is replaced: the restart pauses the new one,
    // which may still say it started first. The track stays paused.
    app.now_playing.playing = false;
    app.scrobble_outbox.heard.clear();
    started(&mut app);
    assert_eq!(heard(&app), [Heard::Report(id.clone(), Paused, secs(180))]);
    assert!(!app.now_playing.playing, "still paused");

    // Played to the end, then again as repeat-one plays it: two listens.
    hear(&mut app, 181, 200);
    app.update(finished());
    started(&mut app);
    assert!(matches!(
        heard(&app).as_slice(),
        [
            ..,
            Heard::Report(_, Stopped, end),
            Heard::Played(..),
            Heard::Streamed(streamed),
            Heard::Report(_, Playing, start),
            Heard::Began(again, None),
        ] if streamed.stopped == music::Cause::Finished
            && *end == secs(200)
            && start.is_zero()
            && *again == id
    ));
    assert_eq!(app.scrobble_outbox.finished.len(), 1);
}

#[test]
fn a_track_playing_on_tells_its_server_where_it_has_got_to_every_ten_seconds() {
    // Plex moves its playhead only when told: between a start and a pause
    // its dashboard would stand still.
    use crate::scrobble::Heard;
    use music::Report::{Paused, Playing, Progress};
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    let track = crate::domain::Track::sample("Song", "Someone", secs(200));
    let id = track.id.clone();
    app.now_playing.track = Some(track);
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    app.scrobble_outbox.heard.clear();
    let reach = |app: &mut App, from, to| {
        for at in from..=to {
            let at = crate::playback::PlaybackEvent::Position(secs(at));
            app.update(Action::Playback(at));
        }
        std::mem::take(&mut app.scrobble_outbox.heard)
            .into_iter()
            .map(|(_, heard)| heard)
            .collect::<Vec<_>>()
    };
    let report = |report, at| Heard::Report(id.clone(), report, secs(at));
    assert_eq!(
        reach(&mut app, 1, 25),
        [report(Progress, 10), report(Progress, 20)]
    );

    // Counted from where it last heard: a pause and a resume at 25.
    app.update(Action::TogglePause);
    app.update(Action::TogglePause);
    assert_eq!(
        reach(&mut app, 26, 36),
        [
            report(Paused, 25),
            report(Playing, 25),
            report(Progress, 35)
        ]
    );

    // Back near the start, as the same track picked again plays without
    // saying it started: told at once, then on from there.
    assert_eq!(
        reach(&mut app, 2, 12),
        [report(Progress, 2), report(Progress, 12)]
    );
}

#[test]
fn each_track_left_hands_its_service_how_long_it_played_and_why_it_began_and_ended() {
    // Spotify counts a play, and lists it among the recently played, from
    // what its players say they streamed.
    use crate::scrobble::Heard;
    use music::Cause::{Finished, Listener, Skipped};
    let secs = std::time::Duration::from_secs;
    let mut app = signed_in(sidebar::Section::Tracks);
    let start = |app: &mut App, title: &str| {
        let mut track = crate::domain::Track::sample(title, "Someone", secs(200));
        track.id = crate::domain::TrackId::from(title);
        app.now_playing.track = Some(track);
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
    };
    let reach = |app: &mut App, from, to| {
        for at in from..=to {
            let at = crate::playback::PlaybackEvent::Position(secs(at));
            app.update(Action::Playback(at));
        }
    };

    start(&mut app, "One");
    reach(&mut app, 1, 30);
    // Ten seconds jumped, not played.
    app.update(Action::SeekForward);
    reach(&mut app, 40, 50);
    // Two seconds at once is still play: an engine late to say so.
    reach(&mut app, 52, 52);
    // Left three seconds from its end: played out, whatever moved on.
    start(&mut app, "Two");
    reach(&mut app, 1, 197);
    app.update(Action::ToggleShuffle);
    start(&mut app, "Three");
    reach(&mut app, 1, 5);
    let stopped = crate::playback::PlaybackEvent::Error("gone".into());
    app.update(Action::Playback(stopped));
    // Ended by the engine far from its end, its stream broken, with
    // nothing after it or with the sleep timer set to its end: left as a
    // stop is, and the next, started later, is the listener's own.
    start(&mut app, "Four");
    reach(&mut app, 1, 3);
    app.update(finished());
    start(&mut app, "Five");
    reach(&mut app, 1, 4);
    app.sleep = Some(Sleep::EndOfTrack);
    app.update(finished());
    start(&mut app, "Six");
    reach(&mut app, 1, 2);
    // Given up on as it played: stopped, not skipped.
    let id = crate::domain::TrackId::from("Six");
    let message = "cannot seek".to_owned();
    app.update(Action::PlaybackFailed { id, message });

    // Each is told where it stopped: one left near its end, not run out,
    // did not get to it.
    let stops: Vec<_> = app
        .scrobble_outbox
        .heard
        .iter()
        .filter_map(|(_, heard)| match heard {
            Heard::Report(id, music::Report::Stopped, at) => Some((id.to_string(), at.as_secs())),
            _ => None,
        })
        .collect();
    let at = |id: &str, secs| (id.to_owned(), secs);
    let stopped_at = [at("One", 52), at("Two", 197), at("Three", 5)];
    let then = [at("Four", 3), at("Five", 4), at("Six", 2)];
    assert_eq!(stops, [stopped_at, then].concat());
    let streamed: Vec<_> = app
        .scrobble_outbox
        .heard
        .iter()
        .filter_map(|(_, heard)| match heard {
            Heard::Streamed(s) => Some((s.id.to_string(), s.played, s.began, s.stopped, s.shuffle)),
            _ => None,
        })
        .collect();
    assert_eq!(
        streamed,
        [
            ("One".to_owned(), secs(42), Listener, Skipped, false),
            ("Two".to_owned(), secs(197), Skipped, Finished, false),
            ("Three".to_owned(), secs(5), Finished, Listener, true),
            ("Four".to_owned(), secs(3), Listener, Listener, true),
            ("Five".to_owned(), secs(4), Listener, Listener, true),
            ("Six".to_owned(), secs(2), Listener, Listener, true),
        ]
    );
    // And the parts of it that were heard: TIDAL counts a play from them.
    let parts = app
        .scrobble_outbox
        .heard
        .iter()
        .find_map(|(_, heard)| match heard {
            Heard::Streamed(s) => Some(s.parts.iter().map(|part| (part.from, part.to)).collect()),
            _ => None,
        });
    let parts: Vec<_> = parts.unwrap_or_default();
    assert_eq!(parts, [(secs(0), secs(30)), (secs(40), secs(52))]);
}

#[test]
fn a_track_left_is_handed_over_with_the_album_it_was_queued_from() {
    use crate::catalogue::Context;
    use crate::scrobble::Heard;
    let mut app = signed_in(sidebar::Section::Tracks);
    let album = Context::Collection(music::connect::Collection::Album("al-1".into()));
    let origin = crate::playback::Origin {
        from: album.clone(),
        whole: true,
    };
    let mut tracks = some_tracks(&["One", "Two"]);
    tracks[1].id = crate::domain::TrackId::from("two");
    app.queue.start_context(tracks, 0, Some(origin));
    app.now_playing.track = app.queue.current().cloned();
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    hear(&mut app, 0, 5);
    // The queue is on the next one before the listen ends.
    app.queue.next();
    app.update(finished());
    let streamed = heard(&app).into_iter().find_map(|heard| match heard {
        Heard::Streamed(streamed) => Some(streamed.from),
        _ => None,
    });
    assert_eq!(streamed, Some(Some(album)));
}

#[test]
fn s_steps_the_sleep_timer_through_its_stops_and_round_to_off() {
    let mut app = signed_in(sidebar::Section::Tracks);
    assert!(matches!(
        key(&mut app, KeyCode::Char('S')),
        Some(Action::CycleSleep)
    ));
    let mut seen = Vec::new();
    for _ in 0..6 {
        app.update(Action::CycleSleep);
        seen.push(match app.sleep {
            Some(Sleep::At { minutes, .. }) => minutes.to_string(),
            Some(Sleep::EndOfTrack) => "end".to_string(),
            None => "off".to_string(),
        });
    }
    assert_eq!(seen, ["15", "30", "45", "60", "end", "off"]);
    assert_eq!(
        app.status.as_deref(),
        Some("sleep timer off"),
        "each step says what it set"
    );
}

#[test]
fn the_sleep_timer_pauses_once_when_it_is_due() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.now_playing.playing = true;
    app.sleep = Some(Sleep::At {
        when: std::time::Instant::now() - std::time::Duration::from_secs(1),
        minutes: 15,
    });
    assert!(matches!(
        app.update(Action::Tick),
        Some(Action::TogglePause)
    ));
    assert!(app.sleep.is_none(), "and is forgotten");
    assert!(app.update(Action::Tick).is_none(), "once");

    // Already paused when it goes off: nothing to do.
    app.now_playing.playing = false;
    app.sleep = Some(Sleep::At {
        when: std::time::Instant::now(),
        minutes: 15,
    });
    assert!(app.update(Action::Tick).is_none());
}

#[test]
fn sleep_at_the_end_of_the_track_pauses_there_and_preloads_nothing() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two"]), 0);
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    let id = app.now_playing.track.as_ref().unwrap().id.clone();

    // Without the timer, the download done is the moment to fetch the next.
    let next = app.update(Action::Playback(
        crate::playback::PlaybackEvent::Downloaded(id.clone()),
    ));
    assert!(
        matches!(next, Some(Action::Preload(ref n)) if *n == app.queue.upcoming().unwrap().id),
        "got {next:?}"
    );

    app.sleep = Some(Sleep::EndOfTrack);
    assert!(
        app.update(Action::Playback(
            crate::playback::PlaybackEvent::Downloaded(id)
        ))
        .is_some_and(|a| matches!(a, Action::Unline)),
        "what was lined up behind a track the music stops after is taken back"
    );
    let next = app.update(finished());
    assert!(next.is_none(), "the engine stopped there: got {next:?}");
    assert!(app.sleep.is_none());
    assert!(!app.now_playing.playing);
    let shown = app.now_playing.track.as_ref().map(|t| t.title.as_str());
    assert_eq!(shown, Some("Two"), "the next waits in the bar, not loaded");
    assert_eq!(app.queue.current().unwrap().title, "Two");

    // The one waiting is one the user allows: an explicit track is passed
    // over, as the queue passes it over when it plays on.
    app.config.playback.explicit = false;
    let mut tracks = some_tracks(&["One", "Explicit", "Three"]);
    tracks[1].explicit = true;
    app.queue = crate::playback::Queue::new(tracks, 0);
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    app.sleep = Some(Sleep::EndOfTrack);
    app.update(finished());
    let shown = app.now_playing.track.as_ref().map(|t| t.title.as_str());
    assert_eq!(shown, Some("Three"));
}

#[test]
fn at_the_end_of_the_queue_the_last_track_waits_and_play_starts_it_again() {
    // What is left is an explicit track the user does not allow, so the
    // queue is out: the bar keeps the track that ended, and the queue goes
    // back to it rather than sit on one never shown.
    let _plain = icons::Fixed::at(false);
    let mut tracks = some_tracks(&["One", "Explicit"]);
    tracks[1].explicit = true;
    for asleep in [false, true] {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.config.playback.explicit = false;
        app.queue = crate::playback::Queue::new(tracks.clone(), 0);
        app.now_playing.track = app.queue.current().cloned();
        app.now_playing.playing = true;
        app.sleep = asleep.then_some(Sleep::EndOfTrack);
        app.update(finished());
        let screen = drawn(&mut app);
        assert!(screen.contains(icons::pause()), "paused: {screen}");
        assert_eq!(app.queue.current().map(|t| &*t.title), Some("One"));

        // A radio landing later goes on by itself, unless the timer
        // stopped the music.
        // Asked for by the last track in the queue that plays.
        let seed = tracks[0].id.clone();
        let mut radio = some_tracks(&["Radio"]);
        radio[0].id = crate::domain::TrackId::from(9);
        let next = app.update(Action::QueueRadio {
            seed,
            tracks: radio,
        });
        assert_eq!(next.is_some(), !asleep, "asleep {asleep}: got {next:?}");
        if asleep {
            let next = app.update(Action::TogglePause);
            assert!(matches!(next, Some(Action::PlayQueued)), "got {next:?}");
        }
    }
}

#[test]
fn a_radio_landing_once_the_music_started_again_waits_behind_the_track_playing() {
    // The queue ran out, then a track started again before the radio for
    // its end landed: the radio goes behind it, not over it.
    let mut tracks = some_tracks(&["One", "Explicit"]);
    tracks[1].explicit = true;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.config.playback.explicit = false;
    app.queue = crate::playback::Queue::new(tracks.clone(), 0);
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    app.update(finished());
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    let mut radio = some_tracks(&["Radio"]);
    radio[0].id = crate::domain::TrackId::from(9);
    let next = app.update(Action::QueueRadio {
        seed: tracks[0].id.clone(),
        tracks: radio,
    });
    assert!(next.is_none(), "{next:?}");
    let queued = app.queue.ids();
    assert!(
        queued.contains(&crate::domain::TrackId::from(9)),
        "{queued:?}"
    );
}

#[test]
fn the_open_queue_keeps_its_cursor_on_its_song_as_autoplay_takes_out_the_ones_heard() {
    // The third song of a radio plays as the next radio lands: the two
    // heard go, from above it.
    let cases = [
        (Some(KeyCode::Down), "6 R4", "4 R4"),
        (None, "5 R3", "3 R3"),
        // On one of those that go: then it is on the song playing.
        (Some(KeyCode::Up), "4 R2", "3 R3"),
    ];
    for (moved, before, after) in cases {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.queue = crate::playback::Queue::new(titled(&["One", "Two"]), 1);
        let radio = titled(&["R1", "R2", "R3", "R4", "R5"]);
        app.queue.append_autoplay(radio);
        app.queue.jump_to(4);
        press(&mut app, KeyCode::Char('Q'));
        moved.into_iter().for_each(|step| press(&mut app, step));
        assert_eq!(highlighted(&mut app), before);
        app.update(Action::QueueRadio {
            seed: crate::domain::TrackId("R5".into()),
            tracks: titled(&["N1", "N2"]),
        });
        assert_eq!(highlighted(&mut app), after);
        // Which is the one `x` takes out.
        let row: usize = after[..1].parse().expect("its number");
        let out = key(&mut app, KeyCode::Char('x'));
        assert!(
            matches!(&out, Some(Action::RemoveQueued(rows)) if *rows == [row - 1]),
            "{out:?}"
        );
    }
}

#[test]
fn autoplay_turned_off_takes_the_songs_it_found_and_that_are_still_to_come_out_of_the_queue() {
    // By `i` in the queue and by the row of Settings alike. R1 was heard
    // and R2 plays: both stay, as in Sonora.
    for by_key in [true, false] {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.queue = crate::playback::Queue::new(titled(&["One", "Two"]), 1);
        app.queue.append_autoplay(titled(&["R1", "R2", "R3", "R4"]));
        app.queue.jump_to(3);
        if by_key {
            press(&mut app, KeyCode::Char('Q'));
            press(&mut app, KeyCode::Down);
            press(&mut app, KeyCode::Down);
            assert_eq!(highlighted(&mut app), "6 R4");
            let _ = app.take_repaint();
            press(&mut app, KeyCode::Char('i'));
            // The rows that left drew their covers.
            assert!(app.take_repaint() == Repaint::Wipe);
        } else {
            app.sidebar.select(sidebar::Section::Settings);
            go_to_setting(&mut app, settings::Setting::Autoplay);
            press(&mut app, KeyCode::Char('l'));
            app.sidebar.select(sidebar::Section::Tracks);
            press(&mut app, KeyCode::Char('Q'));
        }
        let screen = drawn(&mut app);
        assert!(screen.contains("autoplay off"), "{screen}");
        assert!(screen.contains("R1") && screen.contains("R2"), "{screen}");
        let gone = !screen.contains("R3") && !screen.contains("R4");
        assert!(gone, "by the key: {by_key}\n{screen}");
        // The cursor that was on one of them is on the last song left.
        assert_eq!(highlighted(&mut app), "4 R2");

        // Turned on again, nothing comes back by itself.
        if by_key {
            press(&mut app, KeyCode::Char('i'));
            let screen = drawn(&mut app);
            assert!(!screen.contains("autoplay off"), "{screen}");
            assert!(!screen.contains("R3"), "{screen}");
        }
    }
}

#[test]
fn a_radio_asked_for_before_autoplay_was_turned_off_adds_nothing_and_starts_nothing() {
    // The queue ran out with the radio of its last song still on its way.
    let tracks = titled(&["One"]);
    let radio = || Action::QueueRadio {
        seed: tracks[0].id.clone(),
        tracks: titled(&["Radio"]),
    };
    let mut app = signed_in(sidebar::Section::Tracks);
    app.queue = crate::playback::Queue::new(tracks.clone(), 0);
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    app.update(finished());
    let _ = app.take_repaint();
    app.update(Action::ToggleAutoplay);
    assert!(app.take_repaint() == Repaint::None, "no row left the queue");
    let next = app.update(radio());
    assert!(next.is_none(), "{next:?}");
    press(&mut app, KeyCode::Char('Q'));
    let screen = drawn(&mut app);
    assert!(
        screen.contains("One") && !screen.contains("Radio"),
        "{screen}"
    );

    // Turned on again, the same answer is taken: nothing of the first is
    // held against the song.
    app.update(Action::ToggleAutoplay);
    let next = app.update(radio());
    assert!(matches!(next, Some(Action::PlayQueued)), "{next:?}");
    assert!(drawn(&mut app).contains("Radio"));
}

/// The station at `address`, as the queue holds one.
fn on_air() -> crate::domain::Track {
    let mut station = titled(&["On air"]).remove(0);
    station.id = crate::domain::TrackId("station:http://jazz.test/live".into());
    station
}

/// `tracks` queued from the first, which plays, with the queue on screen.
fn queue_up(tracks: Vec<crate::domain::Track>) -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.now_playing.track = tracks.first().cloned();
    app.now_playing.playing = true;
    app.queue = crate::playback::Queue::new(tracks, 0);
    press(&mut app, KeyCode::Char('Q'));
    app
}

#[test]
fn i_says_why_and_changes_nothing_where_no_similar_song_can_follow_the_queue() {
    let one = || titled(&["One"]).remove(0);
    let without_radio: fn(&mut App) =
        |app| app.session = Some(crate::catalogue::Session::sample_without_radio());
    let repeating: fn(&mut App) = |app| press_through(app, KeyCode::Char('r'));
    for (tracks, set_up, why) in [
        (
            vec![one()],
            without_radio,
            "this service finds no similar songs",
        ),
        (vec![on_air()], |_| {}, "a radio station has no end"),
        // It is what the queue ends on that counts, not what plays.
        (vec![one(), on_air()], |_| {}, "a radio station has no end"),
        (vec![one()], repeating, "the queue repeats"),
    ] {
        for on in [true, false] {
            let mut app = queue_up(tracks.clone());
            app.config.playback.autoplay = on;
            set_up(&mut app);
            press(&mut app, KeyCode::Char('i'));
            let screen = drawn(&mut app);
            assert!(screen.contains(why), "{screen}");
            assert!(!screen.contains("autoplay o"), "{screen}");
            assert_eq!(app.config.playback.autoplay, on);
        }
    }
    // A song queued behind a station does lead somewhere.
    let mut app = queue_up(vec![on_air(), one()]);
    press(&mut app, KeyCode::Char('i'));
    assert!(drawn(&mut app).contains("Queue · autoplay off"));
}

#[test]
fn a_queue_repeated_whole_lets_go_of_the_songs_autoplay_found_and_takes_no_more() {
    // `i` has nothing to take out then, and they came round with the rest.
    let mut app = queue_up(titled(&["One", "Two"]));
    let radio = |title: &str| Action::QueueRadio {
        seed: titled(&["One", "Two"])[1].id.clone(),
        tracks: some_tracks(&[title]),
    };
    app.update(radio("Radio"));
    for _ in 0..2 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert!(highlighted(&mut app).contains("Radio"));
    let _ = app.take_repaint();
    press_through(&mut app, KeyCode::Char('r'));
    assert_eq!(app.queue.repeat, crate::playback::Repeat::All);
    let screen = drawn(&mut app);
    assert!(!screen.contains("Radio"), "{screen}");
    assert!(highlighted(&mut app).contains("Two"));
    assert!(app.take_repaint() == Repaint::Wipe, "its cover goes too");
    // One asked for before that lands after it.
    app.update(radio("Late"));
    assert!(!drawn(&mut app).contains("Late"));

    // On one song it can run out, and another radio follows.
    press_through(&mut app, KeyCode::Char('r'));
    assert_eq!(app.queue.repeat, crate::playback::Repeat::One);
    app.update(radio("Again"));
    assert!(drawn(&mut app).contains("Again"));
}

#[test]
fn autoplay_turned_on_again_asks_about_an_end_that_led_nowhere_while_its_songs_were_queued() {
    // One's radio names Radio alone and Radio's names One alone: with both
    // queued, neither leads anywhere.
    let radio = |seed: &str, title: &str| Action::QueueRadio {
        seed: crate::domain::TrackId(seed.into()),
        tracks: titled(&[title]),
    };
    let mut app = signed_in(sidebar::Section::Tracks);
    app.config.playback.autoplay = true;
    app.queue = crate::playback::Queue::new(titled(&["One"]), 0);
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    assert_eq!(followed(&mut app, at(1)).as_deref(), Some("One"));
    app.update(radio("One", "Radio"));
    assert_eq!(followed(&mut app, at(2)).as_deref(), Some("Radio"));
    app.update(radio("Radio", "One"));
    assert_eq!(followed(&mut app, at(3)).as_deref(), Some("One"));
    app.update(radio("One", "Radio"));
    assert_eq!(followed(&mut app, at(4)), None);

    // Radio left with autoplay, so One's radio has something to bring.
    app.update(Action::ToggleAutoplay);
    assert_eq!(followed(&mut app, at(5)), None, "turned off");
    app.update(Action::ToggleAutoplay);
    assert_eq!(followed(&mut app, at(6)).as_deref(), Some("One"));
}

#[test]
fn the_open_queue_keeps_its_cursor_on_its_song_as_shuffle_moves_the_rows() {
    use music::connect::Command;
    let mut app = signed_in(sidebar::Section::Tracks);
    // Enough of them that the third hardly ever stays third.
    let more: Vec<String> = (4..99).map(|i| i.to_string()).collect();
    let titles = ["One", "Two", "Three"].into_iter();
    let titles: Vec<&str> = titles.chain(more.iter().map(String::as_str)).collect();
    app.queue = crate::playback::Queue::new(titled(&titles), 0);
    press(&mut app, KeyCode::Char('Q'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(highlighted(&mut app), "3 Three");
    press(&mut app, KeyCode::Char('z'));
    let shuffled = highlighted(&mut app);
    assert!(shuffled.ends_with(" Three"), "{shuffled}");
    // Out of it as another app of the service asks.
    let asked =
        crate::playback::PlaybackEvent::Commanded(Command::Shuffle(music::connect::Shuffle::Off));
    app.update(Action::Playback(asked));
    assert_eq!(highlighted(&mut app), "3 Three");
}

/// A queue of `titles` resting on `at`, the ones named in `pulled` songs
/// the service will not stream, the one at `at` playing.
fn queue_with_pulled(titles: &[&str], pulled: &[&str], at: usize) -> App {
    let mut tracks = some_tracks(titles);
    for (i, track) in tracks.iter_mut().enumerate() {
        track.id = crate::domain::TrackId::from(i as u64 + 1);
        track.unavailable = pulled.contains(&track.title.as_str());
    }
    let mut app = signed_in(sidebar::Section::Tracks);
    app.queue = crate::playback::Queue::new(tracks, at);
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    app
}

#[test]
fn next_and_previous_stay_on_the_song_playing_when_only_songs_the_service_will_not_stream_lie_that_way(
) {
    let mut app = queue_with_pulled(&["Pulled", "Two", "Gone"], &["Pulled", "Gone"], 1);
    assert!(app.update(Action::QueuePrevious).is_none());
    assert_eq!(app.queue.current().map(|t| &*t.title), Some("Two"));
    assert_eq!(
        app.status.as_deref(),
        Some("Pulled — not available to stream")
    );
    assert!(app.update(Action::QueueNext).is_none());
    assert_eq!(app.queue.current().map(|t| &*t.title), Some("Two"));
    assert_eq!(
        app.status.as_deref(),
        Some("Gone — not available to stream")
    );
    assert!(
        app.now_playing.playing,
        "Two still plays, and the bar says so"
    );
}

#[test]
fn autoplay_asks_for_more_once_few_songs_that_can_play_are_left() {
    let titles = ["One", "Two", "Three", "Four", "Five", "Six"];
    let asked = |pulled: &[&str]| {
        let mut app = queue_with_pulled(&titles, pulled, 0);
        app.config.playback.autoplay = true;
        let at = std::time::Duration::from_secs(1);
        match app.update(Action::Playback(crate::playback::PlaybackEvent::Position(
            at,
        ))) {
            Some(Action::Autoplay { seed }) => Some(seed),
            _ => None,
        }
    };
    assert_eq!(asked(&[]), None, "five to play after the one playing");
    assert_eq!(asked(&["Five", "Six"]), None, "three");
    // Two left to play, however many pulled songs follow them, and the
    // radio follows the last of the two.
    let three = crate::domain::TrackId::from(3);
    assert_eq!(asked(&["Four", "Five", "Six"]), Some(three));
}

#[test]
fn autoplay_asks_nothing_of_a_service_that_has_no_radio() {
    let mut app = queue_with_pulled(&["One", "Two"], &[], 0);
    app.config.playback.autoplay = true;
    app.session = Some(crate::catalogue::Session::sample_without_radio());
    let asked = app.update(at(1));
    assert!(asked.is_none(), "{asked:?}");
}

#[test]
fn autoplay_asks_once_signed_in_again_where_the_queue_ran_low_as_the_session_expired() {
    // Signed out, nobody answered its ask, and the wait for that answer kept
    // it from asking ever again. Refused just before, the last song was
    // taken for one that leads nowhere.
    let two = crate::domain::TrackId::from(2);
    for refused in [false, true] {
        let mut app = queue_with_pulled(&["One", "Two"], &[], 0);
        app.config.playback.autoplay = true;
        if refused {
            assert!(matches!(app.update(at(1)), Some(Action::Autoplay { .. })));
            app.update(Action::AutoplayFailed(two.clone()));
        }
        app.update(Action::SessionExpired);
        let asked = app.update(at(2));
        assert!(asked.is_none(), "signed out: {asked:?}");
        app.update(Action::SessionOpened(sample_session()));
        let asked = app.update(at(3));
        assert!(
            matches!(&asked, Some(Action::Autoplay { seed }) if *seed == two),
            "refused before: {refused}: {asked:?}"
        );
    }
}

#[test]
fn autoplay_follows_what_shift_e_queued_where_its_own_last_song_led_nowhere() {
    let seed = |app: &mut App| match app.update(at(1)) {
        Some(Action::Autoplay { seed }) => Some(seed.0),
        _ => None,
    };
    // What the radio of the song queued brings, new or known, and what is
    // asked about then.
    for (found, then) in [("New", Some("New")), ("One", None)] {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.config.playback.autoplay = true;
        app.tracks = titled(&["Hand"]);
        app.queue = crate::playback::Queue::new(titled(&["One"]), 0);
        let radio = titled(&["Radio 1", "Radio 2", "Radio 3"]);
        app.queue.append_autoplay(radio);
        app.queue.jump_to(1);
        app.now_playing.track = app.queue.current().cloned();
        app.now_playing.playing = true;
        press(&mut app, KeyCode::Char('E'));
        assert_eq!(seed(&mut app), None, "three are still to come");

        // Hand heard, on Radio 2 with only Radio 3 to come.
        app.queue.jump_to(3);
        let last = seed(&mut app).expect("the queue is nearly out");
        assert_eq!(last, "Radio 3");
        app.update(Action::AutoplayFailed(crate::domain::TrackId(last)));
        assert_eq!(seed(&mut app).as_deref(), Some("Hand"));
        app.update(Action::QueueRadio {
            seed: crate::domain::TrackId("Hand".into()),
            tracks: titled(&[found]),
        });
        assert_eq!(seed(&mut app).as_deref(), then);
    }
}

/// Radio playing, the one song autoplay found, last of a queue started on
/// One.
fn on_autoplays_own_song() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.config.playback.autoplay = true;
    app.queue = crate::playback::Queue::new(titled(&["One"]), 0);
    app.queue.append_autoplay(titled(&["Radio"]));
    app.queue.jump_to(1);
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    app
}

/// The song whose radio autoplay asks for at `event`.
fn followed(app: &mut App, event: Action) -> Option<String> {
    match app.update(event) {
        Some(Action::Autoplay { seed }) => Some(seed.0),
        _ => None,
    }
}

#[test]
fn a_radio_still_out_as_the_queue_runs_out_is_asked_for_again_and_the_first_to_land_plays() {
    // The first may be lost. A radio is taken for the end of the queue alone,
    // which moves as autoplay's own last song is passed over or not.
    let id = |title: &str| crate::domain::TrackId(title.into());
    let radio = |seed: &str, title: &str| Action::QueueRadio {
        seed: id(seed),
        tracks: titled(&[title]),
    };
    for (seed, lost) in [
        ("One", false),
        ("One", true),
        ("Radio", false),
        ("Radio", true),
    ] {
        let mut app = on_autoplays_own_song();
        assert_eq!(followed(&mut app, at(1)).as_deref(), Some("Radio"));
        if seed == "One" {
            app.update(Action::AutoplayFailed(id("Radio")));
            assert_eq!(followed(&mut app, at(2)).as_deref(), Some("One"));
        }
        let again = followed(&mut app, finished());
        assert_eq!(again.as_deref(), Some(seed), "asked for again");
        if lost {
            app.update(Action::AutoplayFailed(id(seed)));
        }
        let landed = app.update(radio(seed, "New"));
        let plays = matches!(landed, Some(Action::PlayQueued));
        assert!(plays, "{seed}, lost: {lost}: {landed:?}");
        app.update(radio(seed, "Late"));
        assert_eq!(app.queue.len(), 3, "a second radio adds nothing");
    }
}

#[test]
fn once_the_queue_is_out_autoplay_goes_on_from_its_own_last_song_to_the_last_one_asked_for() {
    // With nothing playing, no position comes to ask about that one. A song
    // started since asks as it plays, and a radio that landed before it did
    // would start over it.
    let own = || crate::domain::TrackId("Radio".into());
    for (loading, then) in [(false, Some("One")), (true, None)] {
        let known = Action::QueueRadio {
            seed: own(),
            tracks: titled(&["One"]),
        };
        for nothing_new in [Action::AutoplayFailed(own()), known] {
            let mut app = on_autoplays_own_song();
            assert_eq!(followed(&mut app, finished()).as_deref(), Some("Radio"));
            app.unloaded = !loading;
            assert_eq!(followed(&mut app, nothing_new).as_deref(), then);
        }
    }
}

#[test]
fn a_song_shift_e_queues_once_the_queue_is_out_plays_though_a_radio_was_on_its_way_for_another() {
    // That radio is dropped, and no position comes to ask for the one of the
    // song queued.
    let radio = |seed: &str| Action::QueueRadio {
        seed: crate::domain::TrackId(seed.into()),
        tracks: titled(&["New"]),
    };
    let mut app = on_autoplays_own_song();
    app.tracks = titled(&["Hand"]);
    assert_eq!(followed(&mut app, finished()).as_deref(), Some("Radio"));
    press(&mut app, KeyCode::Char('E'));
    assert_eq!(followed(&mut app, radio("Radio")).as_deref(), Some("Hand"));
    let landed = app.update(radio("Hand"));
    assert!(matches!(landed, Some(Action::PlayQueued)), "{landed:?}");
    assert_eq!(app.queue.current().map(|t| &*t.title), Some("Hand"));
}

#[test]
fn a_radio_of_songs_the_service_will_not_stream_landing_on_a_queue_run_out_leaves_it_on_the_last_track(
) {
    let mut app = queue_with_pulled(&["One"], &[], 0);
    app.config.playback.autoplay = true;
    app.update(finished());
    let mut radio = some_tracks(&["Pulled"]);
    radio[0].id = crate::domain::TrackId::from(9);
    radio[0].unavailable = true;
    let seed = crate::domain::TrackId::from(1);
    let next = app.update(Action::QueueRadio {
        seed,
        tracks: radio,
    });
    assert!(next.is_none(), "{next:?}");
    assert_eq!(app.queue.current().map(|t| &*t.title), Some("One"));
    // Nothing it brought can play: it is not asked for again.
    app.update(Action::TogglePause);
    let at = std::time::Duration::from_secs(1);
    let asked = app.update(Action::Playback(crate::playback::PlaybackEvent::Position(
        at,
    )));
    assert!(!matches!(asked, Some(Action::Autoplay { .. })), "{asked:?}");
}

#[test]
fn a_song_the_service_will_not_stream_seeds_no_radio() {
    let mut app = queue_with_pulled(&["Playing", "Pulled"], &["Pulled"], 0);
    app.last_main_height = 40;
    key(&mut app, KeyCode::Char('Q'));
    app.queue_list.selected = 1;
    app.update(Action::PlayTrackRadio);
    assert!(app.open.is_none(), "no radio opens");
    assert_eq!(
        app.status.as_deref(),
        Some("Pulled — not available to stream")
    );
}

/// The settings page with `row` selected.
fn on_setting(row: settings::Setting) -> App {
    let mut app = signed_in(sidebar::Section::Settings);
    while app.settings.current() != row {
        app.settings.next();
    }
    app
}

fn outputs() -> Vec<settings::Output> {
    vec![
        settings::Output {
            id: "coreaudio:dac".into(),
            label: "USB DAC".into(),
        },
        settings::Output {
            id: "direct:coreaudio:dac".into(),
            label: "USB DAC · direct".into(),
        },
    ]
}

#[test]
fn the_settings_page_lists_the_outputs_each_time_it_is_opened() {
    // A DAC plugged in after the start is there the next time the page
    // is opened, without a restart.
    let mut app = signed_in(sidebar::Section::Music);
    assert!(matches!(
        app.update(Action::GoToSection(sidebar::Section::Settings)),
        Some(Action::ListOutputs)
    ));
    app.update(Action::OutputsListed(outputs()));
    assert_eq!(app.outputs, outputs());
}

#[test]
fn the_output_row_picks_with_h_and_l_and_switches_on_enter() {
    // Opening a device can stall for seconds and a direct one is taken
    // from every other app, so stepping through the list opens nothing:
    // Enter does, as it switches the service.
    let mut app = on_setting(settings::Setting::Output);
    app.outputs = outputs();
    assert_eq!(app.config.audio.output, "", "the system's default to start");

    for (step, picked, waits) in [
        (Action::CarouselNext, "USB DAC", true),
        (Action::CarouselNext, "USB DAC · direct", true),
        // Round to the default, the one in use.
        (Action::CarouselNext, "System default", false),
        (Action::CarouselPrevious, "USB DAC · direct", true),
    ] {
        assert!(app.update(step).is_none(), "nothing opens yet");
        let row = setting_drawn(&mut app, "Output");
        assert!(row.contains(picked), "{picked}: {row}");
        assert_eq!(row.contains("(Enter to switch)"), waits, "{row}");
        assert_eq!(app.config.audio.output, "", "nor is it kept yet");
    }

    assert!(matches!(
        app.update(Action::ActivateSelection),
        Some(Action::UseOutput)
    ));
    // Kept once it has opened: until then the last one plays on.
    app.update(Action::OutputOpened(Err("the device is busy".into())));
    let row = setting_drawn(&mut app, "Output");
    assert!(row.contains("direct  (Enter to switch)"), "{row}");
    assert_eq!(app.config.audio.output, "");
    app.update(Action::OutputOpened(Ok(outputs()[1].clone())));
    let row = setting_drawn(&mut app, "Output");
    assert!(!row.contains("(Enter to switch)"), "{row}");
    assert_eq!(app.config.audio.output, "direct:coreaudio:dac");

    // One picked while another opened is still there for Enter.
    app.update(Action::CarouselNext);
    app.update(Action::OutputOpened(Ok(outputs()[0].clone())));
    let row = setting_drawn(&mut app, "Output");
    assert!(row.contains("System default  (Enter to switch)"), "{row}");
}

#[test]
fn the_output_row_still_names_the_one_chosen_and_steps_on_from_it_after_a_change_of_service() {
    let mut app = on_setting(settings::Setting::Output);
    app.update(Action::OutputsListed(outputs()));
    app.config.audio.output = "coreaudio:dac".into();
    // The settings stay on screen all along: nothing lists the outputs again.
    app.update(Action::SwitchProvider);
    app.update(Action::SessionOpened(sample_session()));
    let row = |app: &mut App| {
        let screen = drawn(app);
        let row = screen.lines().find(|l| l.contains("Output"));
        row.unwrap_or_default().to_owned()
    };
    assert!(row(&mut app).contains("USB DAC"), "{}", row(&mut app));
    press(&mut app, KeyCode::Char('l'));
    let stepped = row(&mut app);
    assert!(stepped.contains("USB DAC · direct"), "{stepped}");
}

fn libraries() -> Vec<music::Library> {
    vec![
        music::Library {
            id: 1,
            name: Some("Jazz".into()),
        },
        music::Library { id: 2, name: None },
        music::Library {
            id: 3,
            name: Some("Blues".into()),
        },
    ]
}

/// The ids of the libraries a `UseLibrary` asks for.
fn asked(action: Option<Action>) -> Option<Vec<i64>> {
    match action? {
        Action::UseLibrary(libraries) => Some(libraries.iter().map(|l| l.id).collect()),
        _ => None,
    }
}

#[test]
fn the_library_row_names_every_library_read_and_enter_lists_them_to_tick() {
    let mut app = on_setting(settings::Setting::Library);
    // Enter as the loop carries it out.
    let enter = |app: &mut App| key(app, KeyCode::Enter).and_then(|a| app.update(a));
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at: "https://nd" }));
    assert!(drawn(&mut app).contains("not on this service"));
    assert!(enter(&mut app).is_none());
    assert!(
        app.status
            .as_deref()
            .unwrap_or_default()
            .contains("no libraries"),
        "Enter says why it does nothing: {:?}",
        app.status
    );

    // A list answered for a service since left is not this one's.
    app.update(Action::LibrariesListed {
        slug: "tidal",
        offered: libraries(),
        several: true,
        in_use: Vec::new(),
    });
    assert!(app.libraries.is_none());

    // An account kept on two of the three, as Sonora can keep it: the row
    // named the first alone, and Enter on it cut the account down to it.
    app.update(Action::LibrariesListed {
        slug: "jellyfin",
        offered: libraries(),
        several: true,
        in_use: libraries()[..2].to_vec(),
    });
    assert!(
        drawn(&mut app).contains("Jazz, Library 2"),
        "{}",
        drawn(&mut app)
    );
    assert!(enter(&mut app).is_none(), "the list opens");
    let screen = drawn(&mut app);
    for row in [
        "[ ] All libraries",
        "[x] Jazz",
        "[x] Library 2",
        "[ ] Blues",
    ] {
        assert!(screen.contains(row), "{row}:\n{screen}");
    }
    assert!(
        enter(&mut app).is_none(),
        "the libraries already read are not opened again"
    );
    assert!(!drawn(&mut app).contains("Read which libraries?"), "closed");

    // The list starts on the first library read: down to Library 2,
    // untick it, down to Blues, tick it. The key play/pause moved to is
    // not Space in the list.
    let binds = [("play_pause".to_string(), "tab".to_string())].into();
    app.keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
    enter(&mut app);
    press(&mut app, KeyCode::Tab);
    assert!(drawn(&mut app).contains("[x] Jazz"), "Tab ticks nothing");
    for code in [KeyCode::Char('j'), KeyCode::Char(' ')] {
        press(&mut app, code);
    }
    for code in [KeyCode::Char('j'), KeyCode::Char(' ')] {
        press(&mut app, code);
    }
    assert!(drawn(&mut app).contains("[x] Blues"));
    assert_eq!(asked(key(&mut app, KeyCode::Enter)), Some(vec![1, 3]));
    // Kept, the choice is read by a session opened again.
    assert!(matches!(
        app.update(Action::ReloadSession),
        Some(Action::BeginLogin)
    ));
    assert!(app.session.is_none());
}

#[test]
fn a_library_picked_is_read_on_its_own_service_whatever_the_service_row_was_left_on() {
    let mut app = on_setting(settings::Setting::Service);
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at: "https://nd" }));
    app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
    app.config.jellyfin.server = "https://nd".into();
    app.config.jellyfin.username = "colin".into();
    press(&mut app, KeyCode::Char('l'));
    let row = setting_drawn(&mut app, "Service");
    assert!(row.contains("Plex"), "{row}");

    go_to_setting(&mut app, settings::Setting::Library);
    app.update(Action::LibrariesListed {
        slug: "jellyfin",
        offered: libraries(),
        several: false,
        in_use: Vec::new(),
    });
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(asked(key(&mut app, KeyCode::Enter)), Some(vec![1]));
    // Kept, the choice is read by the session opened again.
    app.update(Action::ReloadSession);
    let screen = drawn(&mut app);
    assert!(screen.contains("Connect to https://nd"), "{screen}");
    assert!(screen.contains("as colin"), "{screen}");
}

#[test]
fn a_library_read_that_the_server_no_longer_lists_can_still_be_unticked() {
    let mut app = on_setting(settings::Setting::Library);
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at: "https://nd" }));
    let old = music::Library {
        id: 7,
        name: Some("Old".into()),
    };
    app.update(Action::LibrariesListed {
        slug: "jellyfin",
        offered: libraries(),
        several: true,
        in_use: vec![old],
    });
    press(&mut app, KeyCode::Enter);
    let screen = drawn(&mut app);
    assert!(
        screen.contains("[x] Old") && screen.contains("[ ] Blues"),
        "{screen}"
    );
    // It is the last row, the one the list opened on: down stays there.
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char(' '));
    let enter = key(&mut app, KeyCode::Enter);
    assert_eq!(asked(enter), Some(vec![]), "the whole server");
}

#[test]
fn a_server_that_reads_one_library_at_a_time_is_named_by_the_first_kept_and_kept_on_it() {
    // Kept on two while the server read them together: it reads the
    // first alone now, and Enter on it opens nothing again.
    let mut app = on_setting(settings::Setting::Library);
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at: "https://nd" }));
    app.update(Action::LibrariesListed {
        slug: "jellyfin",
        offered: libraries(),
        several: false,
        in_use: libraries()[..2].to_vec(),
    });
    assert!(!drawn(&mut app).contains("Jazz, Library 2"));
    press(&mut app, KeyCode::Enter);
    let screen = drawn(&mut app);
    assert!(
        screen.contains("(*) Jazz") && screen.contains("( ) Library 2"),
        "{screen}"
    );
    assert!(key(&mut app, KeyCode::Enter).is_none());
}

#[test]
fn on_a_server_that_reads_one_library_at_a_time_enter_reads_the_one_highlighted() {
    let mut app = on_setting(settings::Setting::Library);
    let enter = |app: &mut App| key(app, KeyCode::Enter).and_then(|a| app.update(a));
    app.provider = Some(std::sync::Arc::new(HeldSignIn { at: "https://nd" }));
    app.update(Action::LibrariesListed {
        slug: "jellyfin",
        offered: libraries(),
        several: false,
        in_use: Vec::new(),
    });
    assert!(drawn(&mut app).contains("All libraries"));
    enter(&mut app);
    // Nothing to tick: Space on Jazz leaves the whole server read.
    for code in [KeyCode::Char('j'), KeyCode::Char('j'), KeyCode::Char('k')] {
        press(&mut app, code);
    }
    press(&mut app, KeyCode::Char(' '));
    let screen = drawn(&mut app);
    assert!(screen.contains("Read which library?"), "{screen}");
    assert!(screen.contains("(*) All libraries") && screen.contains("( ) Jazz"));
    assert_eq!(asked(key(&mut app, KeyCode::Enter)), Some(vec![1]));

    // Esc leaves the account as it was.
    enter(&mut app);
    assert!(key(&mut app, KeyCode::Esc).is_none());
    assert!(!drawn(&mut app).contains("Read which library?"));
}

#[test]
fn the_channel_row_names_the_one_in_use_and_enter_lists_them_to_switch_to_another() {
    let mut app = on_setting(settings::Setting::Channel);
    let enter = |app: &mut App| key(app, KeyCode::Enter).and_then(|a| app.update(a));
    app.update(Action::ChannelsListed(channels()));
    assert!(drawn(&mut app).contains("Jo's Band"));
    assert!(enter(&mut app).is_none(), "the list opens");
    let screen = drawn(&mut app);
    for row in [
        "( ) Jo — jo@mail.test",
        "(*) Jo's Band",
        "( ) Jo — jo@work.test",
    ] {
        assert!(screen.contains(row), "{row}:\n{screen}");
    }
    // It starts on the one in use, which Enter does not open again: that
    // would stop the music for nothing.
    assert!(key(&mut app, KeyCode::Enter).is_none());
    assert!(!drawn(&mut app).contains("(*) Jo's Band"), "closed");

    enter(&mut app);
    press(&mut app, KeyCode::Char('j'));
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::UseChannel(id)) if id == "1"
    ));
    assert!(!drawn(&mut app).contains("(*) Jo's Band"), "closed");

    enter(&mut app);
    press(&mut app, KeyCode::Char('k'));
    assert!(key(&mut app, KeyCode::Esc).is_none(), "Esc leaves it");

    // Two accounts of one name are told apart on the row too.
    let mut moved = channels();
    moved[1].active = false;
    moved[2].active = true;
    app.update(Action::ChannelsListed(moved));
    assert!(drawn(&mut app).contains("Jo — jo@work.test"));
}

#[test]
fn a_sign_in_that_reaches_one_channel_or_none_says_so_rather_than_list_it() {
    for (held, shown) in [(0, "none to pick from"), (1, "Jo's Band")] {
        let mut app = on_setting(settings::Setting::Channel);
        let only = channels().into_iter().filter(|c| c.active).take(held);
        app.update(Action::ChannelsListed(only.collect()));
        assert!(drawn(&mut app).contains(shown), "{held}");
        assert!(key(&mut app, KeyCode::Enter)
            .and_then(|a| app.update(a))
            .is_none());
        let said = app.status.clone().unwrap_or_default();
        assert!(said.contains("no other channel"), "{held}: {said}");
        assert!(app.channel_pick.is_none());
    }
}

#[test]
fn an_output_that_opened_restarts_the_engine_on_it_and_one_that_did_not_says_why() {
    let mut app = on_setting(settings::Setting::Output);
    assert!(matches!(
        app.update(Action::OutputOpened(Ok(outputs()[1].clone()))),
        Some(Action::RestartEngine)
    ));
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("USB DAC · direct"), "{said}");

    assert!(app
        .update(Action::OutputOpened(Err("the device is busy".into())))
        .is_none());
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("the device is busy"), "{said}");
}

#[test]
fn matching_the_sample_rate_is_a_toggle_heard_at_once() {
    let mut app = on_setting(settings::Setting::MatchRate);
    assert!(!app.config.audio.match_rate);
    assert!(matches!(
        app.update(Action::ActivateSelection),
        Some(Action::SettingChanged(settings::Setting::MatchRate))
    ));
    assert!(app.config.audio.match_rate);
}

#[test]
fn the_limiter_is_a_toggle_the_shared_equaliser_hears_at_once() {
    let mut app = on_setting(settings::Setting::Limiter);
    app.config_path = None;
    let row = |app: &mut App| {
        let screen = drawn(app);
        let row = screen.lines().find(|l| l.contains("Limiter"));
        row.unwrap_or_default().to_owned()
    };
    assert!(row(&mut app).contains("Off"), "{}", row(&mut app));
    assert!(app.update(Action::ActivateSelection).is_none());
    assert!(app.config.audio.limiter);
    assert!(app.equalizer.0.limiter(), "heard at once");
    assert!(row(&mut app).contains("On"), "{}", row(&mut app));
}

#[test]
fn the_output_row_names_the_device_and_the_default() {
    assert_eq!(settings::output_label("", &outputs()), "System default");
    assert_eq!(
        settings::output_label("direct:coreaudio:dac", &outputs()),
        "USB DAC · direct"
    );
    assert_eq!(
        settings::output_label("coreaudio:gone", &outputs()),
        "coreaudio:gone (not connected)"
    );
}

#[test]
fn stepping_a_row_hands_on_what_has_to_follow_it() {
    // Heard at once, handed to the engine as it plays, something off the
    // loop told, or nothing at all: what each row's change sets going.
    let step = |row: settings::Setting| {
        let mut app = on_setting(row);
        app.update(Action::CarouselNext)
    };
    assert!(
        step(settings::Setting::Equalizer).is_none(),
        "heard at once"
    );
    for row in [
        settings::Setting::Normalisation,
        settings::Setting::Gapless,
        settings::Setting::Quality,
    ] {
        assert!(matches!(step(row), Some(Action::Retune(r)) if r == row));
    }
    assert!(matches!(
        step(settings::Setting::Theme),
        Some(Action::SettingChanged(settings::Setting::Theme))
    ));
    assert!(
        step(settings::Setting::LastfmKey).is_none(),
        "typed into, not stepped"
    );
}

#[test]
fn a_direct_output_is_listed_as_such() {
    let device = |id: &str, direct: bool| music::output::DeviceOption {
        id: id.into(),
        name: "USB DAC".into(),
        card: None,
        label: "USB DAC".into(),
        detail: None,
        system: false,
        direct,
        sink: None,
    };
    assert_eq!(
        settings::listed(vec![device("dac", false), device("direct:dac", true)]),
        outputs_for("dac", "direct:dac"),
    );
}

fn outputs_for(shared: &str, direct: &str) -> Vec<settings::Output> {
    vec![
        settings::Output {
            id: shared.into(),
            label: "USB DAC".into(),
        },
        settings::Output {
            id: direct.into(),
            label: "USB DAC · direct".into(),
        },
    ]
}

/// A 200 s track playing with skipping on, on a service that marks
/// sections in its tracks or not.
fn skipping(marks: bool) -> App {
    let segments = match marks {
        true => [("1".to_owned(), Vec::new())].into(),
        false => Default::default(),
    };
    let shelf = crate::catalogue::Shelf {
        segments,
        ..Default::default()
    };
    let session = crate::catalogue::Session::sample_with(std::sync::Arc::new(shelf));
    let mut app = App {
        session: Some(session),
        ..App::default()
    };
    app.config.playback.sponsorblock = true;
    play(&mut app, 1);
    app
}

fn play(app: &mut App, id: u64) {
    let length = std::time::Duration::from_secs(200);
    let mut track = crate::domain::Track::sample("Song", "Someone", length);
    track.id = crate::domain::TrackId::from(id);
    app.now_playing.track = Some(track);
    app.now_playing.playing = true;
}

fn at(secs: u64) -> Action {
    let at = std::time::Duration::from_secs(secs);
    Action::Playback(crate::playback::PlaybackEvent::Position(at))
}

/// The opening ten seconds, marked, of track `id`.
fn opening(id: u64) -> Action {
    marked(id, 0, 10)
}

/// A section from `start` to `end`, marked in track `id`.
fn marked(id: u64, start: u64, end: u64) -> Action {
    let s = std::time::Duration::from_secs;
    Action::SkipsLoaded {
        id: crate::domain::TrackId::from(id),
        segments: vec![music::SkipSegment {
            start: s(start),
            end: s(end),
            recording: s(200),
        }],
    }
}

#[test]
fn sections_answered_for_a_track_no_longer_playing_or_while_paused_jump_nowhere() {
    let mut app = skipping(true);
    let asked = |action: Option<Action>, id: u64| {
        let of = crate::domain::TrackId::from(id);
        matches!(action, Some(Action::LoadSkips(asked)) if asked == of)
    };
    assert!(asked(app.update(at(1)), 1));
    play(&mut app, 2);
    assert!(app.update(opening(1)).is_none(), "the first track's");
    assert!(
        asked(app.update(at(1)), 2),
        "the next one's, asked once it plays"
    );
    assert!(app.update(opening(1)).is_none(), "the first track's, later");
    assert!(
        app.update(at(2)).is_none(),
        "nothing marked in the next yet"
    );
    app.now_playing.playing = false;
    assert!(app.update(opening(2)).is_none(), "paused");
    app.now_playing.playing = true;
    let jump = app.update(at(3));
    assert!(
        matches!(jump, Some(Action::SkipTo(to)) if to.as_secs() == 10),
        "{jump:?}"
    );
}

#[test]
fn a_service_that_marks_no_sections_is_never_asked_for_them() {
    let mut app = skipping(false);
    assert!(app.update(at(1)).is_none());
    assert!(app.skips.is_none());
}

#[test]
fn a_track_still_starting_jumps_nowhere_from_the_position_of_the_one_before() {
    let mut app = skipping(true);
    app.update(at(65));
    play(&mut app, 2);
    app.starting = Some(Duration::ZERO);
    let asked = app.update(at(65));
    assert!(matches!(asked, Some(Action::LoadSkips(_))), "{asked:?}");
    assert!(
        app.update(marked(2, 60, 80)).is_none(),
        "answered as it starts"
    );
    assert!(
        app.update(at(66)).is_none(),
        "the last one's position still"
    );
    app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
        id: None,
        bit_depth: None,
        sample_rate: 44_100,
        delivered: crate::domain::Quality::Lossless,
    }));
    assert!(app.update(at(0)).is_none());
    let jump = app.update(at(61));
    assert!(
        matches!(jump, Some(Action::SkipTo(to)) if to.as_secs() == 80),
        "{jump:?}"
    );
}

#[test]
fn turning_the_ai_setting_lets_autoplay_try_again_after_a_radio_that_left_nothing() {
    let mut app = signed_in(sidebar::Section::Settings);
    for _ in 0..60 {
        if app.settings.current() == settings::Setting::Ai {
            break;
        }
        app.settings.next();
    }
    assert_eq!(app.settings.current(), settings::Setting::Ai);
    app.config.playback.ai = false;
    let seed = crate::domain::TrackId::from(1);
    app.queue.mark_dead_end(seed.clone());
    app.update(Action::CarouselNext);
    assert!(app.config.playback.ai);
    assert!(
        !app.queue.leads_nowhere(&seed),
        "its radio may hold more now"
    );
}

#[test]
fn a_refusal_of_several_tracks_says_not_all_were_taken_out() {
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    press(&mut app, KeyCode::Char('x'));
    press(&mut app, KeyCode::Char('x'));
    let sent = word_gone(&mut app).expect("the service is told");
    app.update(sent);
    app.update(Action::RemovalRefused {
        uuid: "mine".into(),
        why: "not yours".into(),
    });
    assert_eq!(said(&app), "the tracks were not all taken out: not yours");
    let page = drawn(&mut app);
    assert!(page.contains("One") && page.contains("Two"), "{page}");
}

#[test]
fn what_is_asked_of_a_playlist_waits_on_the_rows_x_took_out_of_it() {
    let mut app = with_mine_holding(&["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    // Deleting it would cross the removal: the key waits and says so,
    // which sends the rows at the next tick.
    press(&mut app, KeyCode::Char('D'));
    assert!(
        key(&mut app, KeyCode::Char('y')).is_none(),
        "not deleted yet"
    );
    assert_eq!(said(&app), "still taking the last track out…");
    let sent = app.update(Action::Tick).expect("the service is told");
    app.update(sent);
    // Nor are its tracks read to queue while the service lists the row.
    app.update(Action::CloseCollection);
    let asked = key(&mut app, KeyCode::Char('e'));
    let page = drawn(&mut app);
    assert!(asked.is_none(), "not queued yet: {asked:?}\n{page}");
    assert_eq!(said(&app), "still taking the last track out…");

    // Answered, the list is the service's again, read here or not.
    app.update(edited(-1));
    assert!(matches!(
        key(&mut app, KeyCode::Char('e')),
        Some(Action::QueueCollection { .. })
    ));
    press(&mut app, KeyCode::Char('D'));
    assert!(matches!(
        key(&mut app, KeyCode::Char('y')),
        Some(Action::Edit(
            crate::shell::playlistedit::Edit::Delete { .. }
        ))
    ));
}

#[test]
fn rules_saved_while_a_track_goes_out_of_the_playlist_stay_in_the_editor_which_says_so() {
    let mut app = with_mine_holding(&["One", "Two"]);
    x_sent(&mut app);
    let mine = music::SmartPlaylist {
        id: "mine".into(),
        name: "Mine".into(),
        ..Default::default()
    };
    let editor = smartedit::SmartForm::of(mine, music::RuleVocabulary::NAVIDROME);
    app.smart_form = Some(editor);
    let renamed = [KeyCode::Enter, KeyCode::Char('s'), KeyCode::Enter];
    for code in renamed.into_iter().chain([KeyCode::Char('s')]) {
        let asked = key(&mut app, code);
        assert!(asked.is_none(), "not saved yet: {asked:?}");
    }
    // In the editor too, which can cover the status line.
    app.status = None;
    let page = drawn(&mut app);
    for shown in ["Name      Mines", "last track out: press s again"] {
        assert!(page.contains(shown), "{shown}:\n{page}");
    }
    app.update(edited(-1));
    let save = key(&mut app, KeyCode::Char('s'));
    assert!(
        matches!(&save, Some(Action::Edit(playlistedit::Edit::Rules { .. }))),
        "{save:?}"
    );
    // On screen, a refusal hides the token of an address it quotes, as the
    // status line does.
    app.update(save.expect("a save"));
    let request = app.smart_form.as_ref().and_then(|form| form.saving);
    app.update(Action::SaveAnswered {
        request: request.expect("on its way"),
        refused: Some("refused at https://nd.test/api/playlist?jwt=abc".into()),
    });
    let page = drawn(&mut app);
    let shown = "refused at https://nd.test/api/playlist?<redacted>";
    assert!(page.contains(shown), "{page}");
}

#[test]
fn u_in_the_queue_puts_back_what_x_took_out_of_a_playlist_while_its_word_is_up() {
    let mut app = with_mine_holding(&["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    let read = open_request(&app);
    press(&mut app, KeyCode::Char('Q'));
    assert!(key(&mut app, KeyCode::Char('u')).is_none());
    assert_eq!(app.status, None);
    assert!(word_gone(&mut app).is_none(), "nothing is taken out");
    // Back on the playlist, it is read again.
    press(&mut app, KeyCode::Char('Q'));
    assert_ne!(open_request(&app), read);
    listed(&mut app, &["One", "Two"]);
    assert!(drawn(&mut app).contains("One"), "the row is back");
}

#[test]
fn x_in_a_queue_with_nothing_in_it_asks_nothing() {
    let mut app = signed_in(sidebar::Section::Tracks);
    press(&mut app, KeyCode::Char('Q'));
    assert_eq!(app.showing(), Showing::Queue);
    assert!(key(&mut app, KeyCode::Char('x')).is_none());
}

#[test]
fn x_says_why_on_a_track_the_service_gives_no_id() {
    // A local file in a Spotify playlist: every such row has the same
    // empty id, and taking one out by it would take them all off the
    // screen for a call the service refuses.
    let mut app = with_mine_holding(&["One", "Two", "Three"]);
    app.tracks[0].id = crate::domain::TrackId(String::new());
    app.tracks[1].id = crate::domain::TrackId(String::new());
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(
        said(&app),
        "the service gives this track no id to take it out by"
    );
    let page = drawn(&mut app);
    assert!(page.contains("One") && page.contains("Two"), "{page}");
    assert!(word_gone(&mut app).is_none(), "nothing is taken out");
}

#[test]
fn an_older_view_of_the_playlist_comes_back_without_the_rows_x_took_out_since() {
    let mut app = with_mine_holding(&["One", "Two"]);
    // The same playlist opened again over itself, from a link to it.
    let under = app.take_level();
    app.back.push(under);
    with_open_playlist(&mut app, "mine");
    listed(&mut app, &["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    let read = open_request(&app);
    press(&mut app, KeyCode::Esc);
    assert_eq!(
        highlighted(&mut app),
        "1 Two",
        "not the list it kept, which holds the row"
    );
    assert_ne!(open_request(&app), read, "and the playlist is read again");
}

#[test]
fn an_answer_to_rows_of_a_session_since_left_leaves_the_rows_held_now() {
    let mut app = with_mine_holding(&["One", "Two"]);
    press(&mut app, KeyCode::Char('x'));
    app.update(Action::RemovalRefused {
        uuid: "mine".into(),
        why: "not yours".into(),
    });
    assert_eq!(said(&app), "Removed One from Road · u to undo");
    // Nor does a late "taken out" make the service's of rows it has not
    // heard of: they are sent once their word has gone.
    app.update(edited(-1));
    assert!(matches!(
        word_gone(&mut app),
        Some(Action::RemoveFromPlaylist { .. })
    ));
}

#[test]
fn every_write_to_a_playlist_and_every_read_of_its_tracks_names_it() {
    use crate::shell::playlistedit::{Addable, Edit};
    use crate::shell::Queueable;
    let named = |action: Action| -> Vec<String> {
        let playlists = crate::shell::playlists_of(&action);
        playlists.into_iter().map(str::to_owned).collect()
    };
    let (uuid, title, name) = ("mine".to_owned(), String::new(), String::new());
    let from = || Addable::Tracks(Queueable::Playlist("other".into()));
    let track = || Addable::Track(crate::domain::TrackId("t".into()));
    let album = || Addable::Tracks(Queueable::Album("a".into()));
    let edits = [
        (
            Edit::AddTo {
                uuid: uuid.clone(),
                title: title.clone(),
                what: track(),
            },
            vec!["mine"],
        ),
        (
            Edit::AddTo {
                uuid: uuid.clone(),
                title: title.clone(),
                what: from(),
            },
            vec!["mine", "other"],
        ),
        (
            Edit::AddTo {
                uuid: uuid.clone(),
                title,
                what: album(),
            },
            vec!["mine"],
        ),
        (
            Edit::Create {
                name: name.clone(),
                then_add: Some(from()),
            },
            vec!["other"],
        ),
        (
            Edit::Create {
                name: name.clone(),
                then_add: Some(track()),
            },
            vec![],
        ),
        (
            Edit::Create {
                name: name.clone(),
                then_add: None,
            },
            vec![],
        ),
        (
            Edit::Rename {
                uuid: uuid.clone(),
                name: name.clone(),
            },
            vec!["mine"],
        ),
        (Edit::Delete { uuid: uuid.clone() }, vec!["mine"]),
        (
            Edit::Visibility {
                uuid: uuid.clone(),
                public: true,
            },
            vec!["mine"],
        ),
        (
            Edit::Cover {
                uuid: uuid.clone(),
                image: None,
                before: None,
            },
            vec!["mine"],
        ),
        (
            Edit::Rules {
                request: RequestId::default(),
                uuid: uuid.clone(),
                name: name.clone(),
                update: Box::default(),
            },
            vec!["mine"],
        ),
        (
            Edit::Import {
                path: "a.m3u".into(),
            },
            vec![],
        ),
    ];
    for (edit, playlists) in edits {
        let said = format!("{edit:?}");
        assert_eq!(named(Action::Edit(edit)), playlists, "{said}");
    }
    let request = RequestId::default();
    let queue = |target| Action::QueueCollection {
        request,
        target,
        title: String::new(),
        next: true,
    };
    assert_eq!(named(queue(Queueable::Playlist(uuid.clone()))), ["mine"]);
    assert!(named(queue(Queueable::Album("a".into()))).is_empty());
    let export = Action::ExportPlaylist {
        uuid: uuid.clone(),
        title: String::new(),
        path: "a.m3u8".into(),
    };
    assert_eq!(named(export), ["mine"]);
    let shuffle = Action::ShuffleFolder {
        request,
        name,
        playlists: vec![uuid, "other".into()],
    };
    assert_eq!(named(shuffle), ["mine", "other"]);
    assert!(named(Action::Tick).is_empty());
}

/// A playlist of `n` songs, or an album, playing from its first.
fn list_playing(n: usize, from: music::connect::Collection) -> App {
    let titles: Vec<String> = (0..n).map(|i| format!("Song {i}")).collect();
    let mut songs = some_tracks(&titles.iter().map(String::as_str).collect::<Vec<_>>());
    for (i, song) in songs.iter_mut().enumerate() {
        song.id = crate::domain::TrackId::from(i as u64 + 1);
    }
    let mut app = signed_in(sidebar::Section::Tracks);
    let from = crate::catalogue::Context::Collection(from);
    let origin = crate::playback::Origin { from, whole: true };
    app.queue.start_context(songs, 0, Some(origin));
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.playing = true;
    app
}

#[test]
fn o_in_the_queue_puts_the_album_back_in_its_order_and_the_cursor_stays_on_its_song() {
    let mut app = list_playing(4, music::connect::Collection::Album("a".into()));
    app.queue.play_next(some_tracks(&["By hand"]).remove(0));
    let press_o = |app: &mut App| {
        let key = key(app, KeyCode::Char('O'));
        key.and_then(|action| app.update(action))
    };
    let titles = |app: &App| -> Vec<String> {
        let entries = app.queue.entries().into_iter();
        entries.map(|(track, _)| track.title.clone()).collect()
    };
    key(&mut app, KeyCode::Char('Q')).and_then(|action| app.update(action));
    let listed = ["Song 0", "Song 1", "Song 2", "Song 3"];
    assert_eq!(app.showing(), Showing::Queue);
    press_o(&mut app);
    assert_eq!(titles(&app), listed);
    app.status = None;
    press_o(&mut app);
    let said = app.status.take().unwrap_or_default();
    assert!(said.contains("nothing to put back"), "{said:?}");

    // The third song moved up, picked, and the cursor on it.
    app.queue_list.selected = 2;
    for press in ['<', 'v'] {
        key(&mut app, KeyCode::Char(press)).and_then(|action| app.update(action));
    }
    app.queue_list.selected = 1;
    assert_eq!(titles(&app)[1], "Song 2");
    assert!(press_o(&mut app).is_none());
    assert_eq!(titles(&app), listed);
    assert_eq!(app.queue_list.selected, 2, "on the song it was on");
    assert!(!app.queue_list.has_picks());
    let said = app.status.take().unwrap_or_default();
    assert!(said.contains("as it was started"), "{said:?}");

    // On one that leaves, it is on the song playing.
    let found = some_tracks(&["Found"]);
    app.queue.append_autoplay(found);
    app.queue.jump_to(1);
    app.queue_list.selected = app.queue.len() - 1;
    press_o(&mut app);
    assert_eq!(app.queue_list.selected, 1);
}

fn press_z(app: &mut App) -> Option<Action> {
    let z = key(app, KeyCode::Char('z')).expect("z is shuffle");
    app.update(z)
}

/// A song the service recommends, as the loop says it came.
fn recommended(round: u64, title: &str) -> Action {
    let mut found = some_tracks(&[title]);
    found[0].id = crate::domain::TrackId::from(100);
    let found = Some((found, Some(logic::smart::Source::Radio(None))));
    Action::Recommended { round, found }
}

#[test]
fn z_goes_on_to_smart_shuffle_over_a_playlist_and_stars_the_songs_it_mixes_in() {
    use music::connect::Collection;
    let star = icons::recommended();
    let mut app = list_playing(8, Collection::Playlist("p".into()));
    assert!(press_z(&mut app).is_none(), "shuffle asks for nothing");
    assert!(!drawn(&mut app).contains(star));

    let Some(Action::Recommend(draw)) = press_z(&mut app) else {
        panic!("smart shuffle asks the service for songs");
    };
    assert_eq!(draw.mixed, logic::smart::Mixed::Playlist("p".into()));
    assert!(app.queue.shuffled(), "shuffle is still on");
    let screen = drawn(&mut app);
    let button = format!("{star}{}", icons::shuffle());
    assert!(screen.contains(&button), "the button says so:\n{screen}");

    // The queue's cursor, on the sixth song, stays on it.
    app.queue_list.selected = 5;
    let more = app.update(recommended(draw.round, "Found"));
    assert_eq!(app.queue_list.selected, 6);
    let from = match more {
        Some(Action::Recommend(more)) => more.from,
        other => panic!("one song does not reach far enough ahead: {other:?}"),
    };
    assert_eq!(
        from,
        logic::smart::Source::Radio(None),
        "from where it left"
    );
    // In the queue, after three of the playlist's songs, under its star.
    key(&mut app, KeyCode::Char('Q'));
    let screen = drawn(&mut app);
    assert!(screen.contains(&format!("{star} Found")), "{screen}");
    assert_eq!(app.queue.entries()[4].0.title, "Found");
    // And on the bar as it plays.
    app.queue.jump_to(4);
    app.now_playing.track = app.queue.current().cloned();
    press(&mut app, KeyCode::Esc);
    assert_ne!(app.showing(), Showing::Queue, "the queue is put away");
    let screen = drawn(&mut app);
    assert!(screen.contains(&format!("{star} Found")), "{screen}");

    // Not over a song the queue is not on.
    app.now_playing.track = some_tracks(&["Another"]).pop();
    assert!(!drawn(&mut app).contains(&format!("{star} ")));

    // Once more, and shuffle is off: no star is left but the song's.
    app.queue.jump_to(0);
    app.now_playing.track = app.queue.current().cloned();
    assert!(press_z(&mut app).is_none());
    assert!(!app.queue.shuffled());
    assert_eq!(app.queue.len(), 8, "the song found left with it");
    assert!(!drawn(&mut app).contains(star));
}

#[test]
fn z_over_an_album_has_no_smart_shuffle_to_go_to() {
    use music::connect::Collection;
    let mut app = list_playing(8, Collection::Album("a".into()));
    assert!(press_z(&mut app).is_none());
    assert!(app.queue.shuffled());
    assert!(press_z(&mut app).is_none());
    assert!(!app.queue.shuffled(), "off at the second press");

    // Left on from a playlist, it is drawn as the plain shuffle it is.
    app.queue.set_shuffled(true, &mut |bound| bound - 1);
    app.queue.set_smart(true);
    assert!(!drawn(&mut app).contains(icons::recommended()));
    assert!(press_z(&mut app).is_none());
    assert!(!app.queue.shuffled(), "and z turns it off");

    // So is it over a playlist with no service to recommend anything.
    let mut app = list_playing(8, Collection::Playlist("p".into()));
    app.session = None;
    assert!(app.update(Action::ToggleShuffle).is_none());
    assert!(app.update(Action::ToggleShuffle).is_none());
    assert!(!app.queue.shuffled(), "off at the second word of it");
    app.queue.set_shuffled(true, &mut |bound| bound - 1);
    app.queue.set_smart(true);
    assert!(!drawn(&mut app).contains(icons::recommended()));
}

#[test]
fn smart_shuffle_asks_again_as_the_songs_play_and_not_of_a_service_that_failed() {
    use crate::playback::PlaybackEvent::Position;
    use music::connect::Collection;
    let at = |secs| Action::Playback(Position(std::time::Duration::from_secs(secs)));
    let mut app = list_playing(8, Collection::Playlist("p".into()));
    app.queue.set_shuffled(true, &mut |bound| bound - 1);
    app.queue.set_smart(true);
    // A list started with smart shuffle on: nothing was pressed.
    let Some(Action::Recommend(draw)) = app.update(at(1)) else {
        panic!("the song playing asks");
    };
    assert!(app.update(at(2)).is_none(), "once");
    let failed = Action::Recommended {
        round: draw.round,
        found: None,
    };
    assert!(app.update(failed).is_none());
    assert!(app.update(at(3)).is_none(), "not while the same song plays");
    app.queue.next();
    assert!(matches!(app.update(at(1)), Some(Action::Recommend(_))));
}

#[test]
fn the_songs_saved_are_a_list_smart_shuffle_mixes_into() {
    use music::connect::Collection;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two", "Three", "Four", "Five"]);
    let (list, _) = app.selected_list();
    let origin = app.selected_origin(&list).expect("the saved songs");
    assert_eq!(
        origin.from,
        crate::catalogue::Context::Collection(Collection::Saved)
    );
    assert!(origin.whole);
    app.queue.start_context(list, 0, Some(origin));
    press_z(&mut app);
    assert!(matches!(press_z(&mut app), Some(Action::Recommend(_))));
}

#[test]
fn another_app_s_word_of_smart_shuffle_turns_it_on_here() {
    use music::connect::{Collection, Command, Shuffle};
    let asked = |how| {
        Action::Playback(crate::playback::PlaybackEvent::Commanded(Command::Shuffle(
            how,
        )))
    };
    let mut app = list_playing(8, Collection::Playlist("p".into()));
    assert!(matches!(
        app.update(asked(Shuffle::Smart)),
        Some(Action::Recommend(_))
    ));
    assert!(app.shuffles_smartly());
    app.update(asked(Shuffle::On));
    assert!(app.queue.shuffled() && !app.shuffles_smartly());
    app.update(asked(Shuffle::Off));
    assert!(!app.queue.shuffled());
}

/// What `app` is led to by what the desktop's player asks.
fn desktop_asks(app: &mut App, asked: mediakeys::Asked) -> Option<Action> {
    app.update(Action::Asked(asked))
}

/// A track of a hundred seconds playing, thirty in, of a queue of six.
fn thirty_seconds_in() -> App {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two", "Three", "Four", "Five", "Six"]);
    app.queue = crate::playback::Queue::new(app.tracks.clone(), 0);
    app.now_playing.track = Some(app.tracks[0].clone());
    app.now_playing.position = std::time::Duration::from_secs(30);
    app
}

#[test]
fn the_desktop_s_player_moves_the_song_within_its_length_and_a_station_nowhere() {
    use mediakeys::Asked::{Ahead, Back, To};
    let secs = std::time::Duration::from_secs;
    let to = |app: &mut App, place| match desktop_asks(app, place) {
        Some(Action::PlayFrom(at)) => Some(at.as_secs()),
        _ => None,
    };
    let mut app = thirty_seconds_in();
    assert_eq!(to(&mut app, Ahead(secs(12))), Some(42));
    assert_eq!(to(&mut app, Back(secs(12))), Some(18));
    assert_eq!(to(&mut app, Back(secs(31))), Some(0), "not before it");
    assert_eq!(to(&mut app, To(secs(70))), Some(70));
    let past = [Ahead(std::time::Duration::MAX), To(secs(500))];
    for place in past {
        assert_eq!(to(&mut app, place), Some(99), "not past its end");
    }

    let playing = app.now_playing.track.as_mut().expect("a track");
    playing.id = crate::domain::TrackId::from("station:https://radio.test/live");
    assert_eq!(to(&mut app, To(secs(70))), None, "a live stream");
}

#[test]
fn plus_and_minus_step_the_volume_and_zero_mutes_until_the_next_change_of_it() {
    let name = format!("sonora-tui-mute-{}.toml", std::process::id());
    let path = std::env::temp_dir().join(name);
    let mut app = signed_in(sidebar::Section::Tracks);
    app.config_path = Some(path.clone());
    let bar = |app: &mut App| {
        let drawn = drawn_at(app, 120);
        drawn.lines().any(|line| line.contains("  muted"))
    };
    app.now_playing.track = Some(crate::domain::Track::sample(
        "Song",
        "Someone",
        std::time::Duration::from_secs(200),
    ));
    let pressed = |app: &mut App, c| {
        let sent = key(app, KeyCode::Char(c));
        let Some(Action::SetVolume(heard)) = sent else {
            panic!("{c}: {sent:?}");
        };
        let said = app.status.take().unwrap_or_default();
        (heard, said, app.muted, bar(app))
    };
    let heard = |level: f32, said: &str| (level, said.to_owned(), false, false);
    let muted = || (0.0, "muted".to_owned(), true, true);
    assert_eq!(pressed(&mut app, '+'), heard(1.0, "volume 100%"));
    assert_eq!(pressed(&mut app, '-'), heard(0.95, "volume 95%"));
    assert_eq!(pressed(&mut app, '0'), muted());
    // The level it comes back to is the one kept.
    let kept = std::fs::read_to_string(&path).expect("the settings");
    assert!(kept.contains("volume = 0.95"), "{kept}");
    assert_eq!(pressed(&mut app, '0'), heard(0.95, "volume 95%"));
    // Any change of it is heard, here or from the desktop.
    pressed(&mut app, '0');
    let (level, said, ..) = pressed(&mut app, '-');
    assert!((level - 0.9).abs() < 1e-6 && said == "volume 90%", "{said}");
    pressed(&mut app, '0');
    let none = desktop_asks(&mut app, mediakeys::Asked::Volume(0.0));
    assert!(none.is_none(), "silent already: {none:?}");
    let asked = desktop_asks(&mut app, mediakeys::Asked::Volume(0.9));
    assert!(matches!(asked, Some(Action::SetVolume(level)) if level == 0.9));
    assert!(!app.muted);
    std::fs::remove_file(&path).expect("removed");
}

#[test]
fn the_desktop_s_player_sets_the_volume_heard_and_kept() {
    let name = format!("sonora-tui-volume-{}.toml", std::process::id());
    let path = std::env::temp_dir().join(name);
    let mut app = signed_in(sidebar::Section::Tracks);
    app.config_path = Some(path.clone());
    for (level, heard) in [(0.4, 0.4), (0.333_333, 0.33), (1.5, 1.0), (-1.0, 0.0)] {
        match desktop_asks(&mut app, mediakeys::Asked::Volume(level)) {
            Some(Action::SetVolume(set)) => assert_eq!(set, heard, "{level}"),
            other => panic!("{level}: {other:?}"),
        }
        let kept = std::fs::read_to_string(&path).expect("the settings");
        assert!(kept.contains(&format!("volume = {heard:?}")), "{kept}");
    }
    // The same again, near enough, is neither sent nor written.
    std::fs::remove_file(&path).expect("removed");
    for level in [0.0, 0.004, f64::NAN] {
        let none = desktop_asks(&mut app, mediakeys::Asked::Volume(level));
        assert!(none.is_none(), "{level}: {none:?}");
        assert_eq!(app.config.audio.volume, 0.0, "{level}");
        assert!(!path.exists(), "{level}");
    }
}

#[test]
fn the_desktop_s_player_sets_shuffle_and_repeat_to_what_it_asks() {
    use crate::playback::Repeat;
    let mut app = list_playing(8, music::connect::Collection::Playlist("p".into()));
    for repeat in [Repeat::One, Repeat::All, Repeat::Off, Repeat::All] {
        desktop_asks(&mut app, mediakeys::Asked::Repeat(repeat));
        assert_eq!(app.queue.repeat, repeat);
    }
    let coming = |app: &App| -> Vec<String> {
        let tracks = app.queue.coming();
        tracks.map(|t| t.title.clone()).collect()
    };
    let listed = coming(&app);
    desktop_asks(&mut app, mediakeys::Asked::Shuffle(true));
    assert_shuffle_and_repeat_lit(&mut app, "asked by the desktop");
    // Asked again, it is not dealt again: smart shuffle is one too, and
    // stays.
    app.queue.set_smart(true);
    let dealt = coming(&app);
    desktop_asks(&mut app, mediakeys::Asked::Shuffle(true));
    assert_eq!(coming(&app), dealt);
    assert!(app.queue.mixes(), "smart still");
    desktop_asks(&mut app, mediakeys::Asked::Shuffle(false));
    assert!(!app.queue.shuffled());
    assert_eq!(coming(&app), listed, "the list's own order back");
}
