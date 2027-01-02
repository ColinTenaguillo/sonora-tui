use super::picks::ctrl;
use super::*;

#[test]
fn typing_in_the_filter_box_is_text_not_commands() {
    // "q" must filter, not quit. This is the whole reason the filter has
    // a mode of its own.
    let mut app = signed_in(sidebar::Section::Tracks);
    assert!(app
        .on_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE))
        .is_none());
    assert!(app.filtering);

    for c in ['q', 'u', 'e'] {
        let action = app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        assert!(
            action.is_none(),
            "{c} must not fire a command while filtering"
        );
    }
    assert_eq!(app.filter_text(), "que");
    assert!(!app.should_quit, "typing q must not have quit");

    app.on_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(app.filter_text(), "qu");

    // Enter accepts what was typed; Esc would have cleared it.
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!app.filtering);
    assert_eq!(app.filter_text(), "qu");
}

#[test]
fn filtering_the_track_list_keeps_the_selection_in_range() {
    use std::time::Duration;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = (0..20)
        .map(|i| {
            crate::domain::Track::sample(
                &format!("Song {i}"),
                "An Artist",
                Duration::from_secs(100),
            )
        })
        .collect();
    app.tracklist.selected = 19;

    // "Song 1" matches 1 and 10..19: eleven tracks, so index 19 is gone.
    app.set_filter("Song 1".into());
    let visible = tracklist::filter(&app.tracks, &app.tracklist.filter).len();
    assert!(
        app.tracklist.selected < visible,
        "selection {} must stay inside {visible} filtered tracks",
        app.tracklist.selected
    );
}

#[test]
fn no_key_moves_the_selection_off_the_main_pane() {
    // Every key, on a page with something to move around in: none of
    // them may take the selection off the main pane. Tab in particular
    // used to, onto a nav where no key did anything — a mode with
    // nothing behind it, and one the user could not move back out of.
    // The nav is driven by J and K from wherever the user is; nothing
    // hands the selection over to it.
    let mut app = signed_in(sidebar::Section::Albums);
    app.albums = (0..9)
        .map(|i| crate::library::Album {
            id: (i).to_string(),
            title: format!("A{i}"),
            artist: "An Artist".into(),
            artists: Vec::new(),
            year: None,
            cover: None,
            track_count: 1,
            explicit: false,
            released: None,
            added: None,
        })
        .collect();
    // The movement keys and Tab. J and K are left out on purpose: they
    // change section, and the section they land on has nothing loaded
    // in a test — that is the nav working, not the selection escaping.
    for code in [
        KeyCode::Tab,
        KeyCode::Char('j'),
        KeyCode::Char('k'),
        KeyCode::Char('h'),
        KeyCode::Char('l'),
    ] {
        if let Some(action) = key(&mut app, code) {
            app.update(action);
        }
        // Whatever the pane is showing, one of its cards is selected:
        // a selection that had moved to the nav would leave none.
        assert!(
            app.selected_card().is_some(),
            "after {code:?} the selection is still on a card in the pane"
        );
    }
}

#[test]
fn j_and_k_always_drive_the_content() {
    // j and k move through the list in front of you, always. Making
    // them depend on a focused pane meant remembering an invisible mode
    // before you could move at all — there is no such mode now.
    let mut app = signed_in(sidebar::Section::Tracks);
    assert!(matches!(
        key(&mut app, KeyCode::Char('j')),
        Some(Action::TrackNext)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('k')),
        Some(Action::TrackPrevious)
    ));
}

#[test]
fn h_and_l_stay_inside_the_content() {
    // They move along a carousel row; they no longer cross into the
    // sidebar, which has keys of its own.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = (0..30)
        .map(|i| crate::library::Playlist::sample(&format!("P{i}"), i))
        .collect();
    assert!(matches!(
        key(&mut app, KeyCode::Char('l')),
        Some(Action::CarouselNext)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('h')),
        Some(Action::CarouselPrevious)
    ));
}

#[test]
fn shift_jk_still_reach_the_sidebar_from_the_main_pane() {
    // Kept alongside the focus-aware keys: it is a shortcut people learn.
    let mut app = signed_in(sidebar::Section::Tracks);
    assert!(matches!(
        key(&mut app, KeyCode::Char('J')),
        Some(Action::SidebarNext)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('K')),
        Some(Action::SidebarPrevious)
    ));
}

#[test]
fn the_help_takes_the_keys_over_the_lyrics_and_the_comments_panes() {
    // The help is drawn over either pane: j scrolls the help, and Esc
    // closes it and leaves the pane under it open.
    for lyrics in [true, false] {
        let mut app = signed_in(sidebar::Section::Music);
        app.update(match lyrics {
            true => Action::ToggleLyrics,
            false => Action::ToggleComments,
        });
        app.showing_help = true;
        key(&mut app, KeyCode::Char('j'));
        assert_eq!(app.help_scroll, 1, "the help scrolled");
        key(&mut app, KeyCode::Esc);
        assert!(!app.showing_help, "the help closed");
        assert_eq!((app.lyrics.open, app.comments.open), (lyrics, !lyrics));
    }
}

#[test]
fn closing_the_help_repaints_what_it_covered() {
    // Reported: covers kept a patch of the help modal on them after it
    // closed. The image protocols paint straight to the terminal and
    // mark their cells `Skip` so ratatui leaves them alone — but the
    // modal wrote over those cells, and on the next frame they went
    // back to `Skip`, so nothing was written to undo it.
    //
    // What has to happen is a full repaint on the frame the modal
    // leaves. This checks the flag that asks for one.
    let mut app = signed_in(sidebar::Section::Music);
    app.showing_help = true;
    assert_eq!(app.repaint, Repaint::None, "nothing to undo yet");

    key(&mut app, KeyCode::Esc);
    assert!(!app.showing_help, "the help closed");
    assert_eq!(
        app.repaint,
        Repaint::Wipe,
        "and asked for the frame under it to be drawn again"
    );

    // Taken by the draw, so it does not repaint on every frame after.
    assert_eq!(app.take_repaint(), Repaint::Wipe);
    assert_eq!(app.take_repaint(), Repaint::None, "once, not for ever");
}

#[test]
fn the_keys_and_the_pane_agree_about_what_is_on_screen() {
    // The bug this closes: a genre page set `open`, the renderer read
    // that as an opened collection and drew an empty track list, and
    // the keys went on driving a page of rows. Both now ask the same
    // question, so a state that draws rows is a state the keys treat as
    // rows.
    let mut app = signed_in(sidebar::Section::Explore);
    app.opened_page = Some(home::HomeState {
        heading: Some("Hip-Hop".into()),
        rows: vec![home::Row {
            more: None,
            heading: "Playlists".into(),
            kind: crate::browse::RowKind::Carousel,
            cards: vec![carousel::Card::new("A Playlist", "TIDAL")],
            state: carousel::CarouselState::default(),
            stations: false,
        }],
        ..Default::default()
    });

    assert_eq!(
        app.showing(),
        Showing::Rows,
        "a genre page is a page of rows"
    );
    assert!(app.on_home(), "so the keys drive it as one");
    assert!(!app.on_grid(), "and not as a grid of covers");

    // An opened collection is the other case, and it must not be
    // mistaken for a page of rows. Opening it waits first: what comes
    // back is what decides the shape.
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    assert_eq!(
        app.showing(),
        Showing::Loading,
        "nothing has arrived yet, so neither shape is drawn"
    );
    assert!(!app.on_home(), "and the keys drive neither");

    app.update(Action::CollectionLoaded {
        request: open_request(&app),
        tracks: Vec::new(),
    });
    assert_eq!(app.showing(), Showing::Tracks, "the reply makes it a list");
    assert!(!app.on_home(), "which the keys do not drive as rows");

    // And a section with nothing over it is itself.
    let app = signed_in(sidebar::Section::Albums);
    assert_eq!(app.showing(), Showing::Section(sidebar::Section::Albums));
    assert!(app.on_grid(), "Albums is a grid of covers");
}

#[test]
fn the_keys_act_on_what_is_drawn_not_on_the_hidden_track_list() {
    // Reported: `c` and `a` did nothing, or opened the wrong thing, on
    // every page. `selected_track` read the Tracks section's favourites
    // whatever was on screen, so on the home page `A` favourited and
    // `c` opened whichever favourite that hidden list had highlighted.
    let mut app = signed_in(sidebar::Section::Music);
    app.last_main_width = 120;
    app.tracks = vec![crate::domain::Track {
        id: crate::domain::TrackId::from(1),
        ..crate::domain::Track::sample("Hidden", "Favourite", std::time::Duration::from_secs(1))
    }];
    let card = track_card("Song", "Someone", "42");
    app.home.rows = vec![home::Row {
        more: None,
        heading: "Songs".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![card],
        state: Default::default(),
        stations: false,
    }];
    app.home.row = 0;
    assert_eq!(
        app.selected_track().map(|t| t.id.clone()),
        Some(crate::domain::TrackId::from(42)),
        "the card under the cursor, not the hidden favourite"
    );

    // A card that is not a track is no track to act on -- not the
    // favourite either: `c` on an album's card opens that album.
    app.home.rows[0].cards[0].target = Some(carousel::Target::Album("9".into()));
    assert!(app.selected_track().is_none());
    assert!(
        matches!(
            key(&mut app, KeyCode::Char('c')),
            Some(Action::ActivateSelection)
        ),
        "the album under the cursor"
    );
    assert_eq!(app.what_enter_opens(), Some(Collection::Album("9".into())));
}

#[test]
fn c_and_a_on_a_new_release_on_the_home_page_open_the_album_and_its_artist() {
    // Reported with the albums of a search: a new release's card is an
    // album's too, and both keys did nothing on it either.
    let mut app = signed_in(sidebar::Section::Music);
    app.last_main_width = 120;
    let release = crate::library::Release {
        album: crate::library::Album {
            id: "9".into(),
            title: "Random Access Memories".into(),
            artist: "Daft Punk".into(),
            artists: credits(&[("ar-1", "Daft Punk")]),
            year: None,
            cover: None,
            track_count: 13,
            explicit: false,
            released: None,
            added: None,
        },
        day: jiff::civil::date(2026, 12, 4),
        kind: "Album",
    };
    app.home.rows = vec![home::Row {
        more: None,
        heading: "New releases".into(),
        kind: crate::browse::RowKind::Carousel,
        cards: vec![carousel::release_card(&release)],
        state: Default::default(),
        stations: false,
    }];
    app.home.row = 0;
    let home = app.showing();
    press(&mut app, KeyCode::Char('c'));
    assert_eq!(
        app.open.as_ref().and_then(|o| o.target.clone()),
        Some(Collection::Album("9".into()))
    );
    assert!(drawn(&mut app).contains("Random Access Memories"));

    app.update(Action::GoBack);
    assert_eq!(app.showing(), home, "back on the home page");
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(
        app.open.as_ref().and_then(|o| o.target.clone()),
        Some(Collection::Artist("ar-1".into()))
    );
    assert!(drawn(&mut app).contains("Daft Punk"));
}

#[test]
fn ctrl_d_and_ctrl_u_move_half_a_screen_at_a_time() {
    use crossterm::event::KeyModifiers;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = (0..80)
        .map(|i| crate::domain::Track::sample(&format!("T{i}"), "A", Duration::from_secs(1)))
        .collect();
    app.last_main_height = 40;
    let press = |app: &mut App, c: char| {
        let mut next = app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
        while let Some(action) = next {
            next = app.update(action);
        }
    };
    press(&mut app, 'd');
    let half = app.tracklist.selected;
    assert!(half > 1, "further than one row, got {half}");
    assert_eq!(half, app.half_page(), "half of what the list draws");
    press(&mut app, 'd');
    assert_eq!(app.tracklist.selected, 2 * half);
    press(&mut app, 'u');
    assert_eq!(app.tracklist.selected, half, "and back up by the same");

    // In the queue view, where the list keeps its own cursor.
    app.tracklist.selected = 0;
    app.queue = crate::playback::Queue::new(app.tracks.clone(), 0);
    key(&mut app, KeyCode::Char('Q'));
    assert!(app.list == Some(List::Queue));
    press(&mut app, 'd');
    assert!(
        app.queue_list.selected > 1,
        "the queue moved too: {}",
        app.queue_list.selected
    );
}

#[test]
fn a_letter_held_with_ctrl_is_not_the_letter() {
    // Ctrl-C opened the album of the track lit, Ctrl-Z shuffled, and
    // Ctrl-X took a track out of the queue.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["One", "Two"]);
    app.queue = crate::playback::Queue::new(app.tracks.clone(), 0);
    let mut asked = vec![ctrl(&mut app, 'c'), ctrl(&mut app, 'z')];
    press(&mut app, KeyCode::Char('Q'));
    asked.push(ctrl(&mut app, 'x'));
    assert!(asked.iter().all(Option::is_none), "{asked:?}");
}

#[test]
fn a_letter_held_with_ctrl_is_typed_in_neither_the_filter_nor_a_password() {
    let mut filtering = signed_in(sidebar::Section::Tracks);
    for c in "/so".chars() {
        press(&mut filtering, KeyCode::Char(c));
    }
    ctrl(&mut filtering, 'u');
    ctrl(&mut filtering, 'w');

    // Drawn as dots, where one letter too many cannot be told.
    let mut app = App {
        login: login::LoginState::Password {
            server: "music.test".into(),
            username: "me".into(),
            typed: login::Secret::default(),
            keeps: false,
        },
        ..App::default()
    };
    ctrl(&mut app, 'w');
    let Some(Action::Connect(sent)) = key(&mut app, KeyCode::Enter) else {
        panic!("Enter signs in");
    };
    assert_eq!((filtering.filter_text(), &*sent.0), ("so", ""));
}

#[test]
fn ctrl_with_alt_types_only_on_windows_where_it_is_altgr() {
    // Many keyboards have no other way to an @ or a bracket. On any other
    // system the terminal sends what AltGr typed alone: Ctrl with Alt is
    // the two held, and the key is no character.
    let typed = if cfg!(windows) { "@" } else { "" };
    let held = KeyModifiers::CONTROL | KeyModifiers::ALT;
    let at = KeyEvent::new(KeyCode::Char('@'), held);
    let mut app = signed_in(sidebar::Section::Tracks);
    press(&mut app, KeyCode::Char('/'));
    app.on_key(at);
    assert_eq!(app.filter_text(), typed);
    // A new smart playlist, whose name is typed first.
    let vocabulary = music::RuleVocabulary::NAVIDROME;
    app.smart_form = Some(smartedit::SmartForm::new(vocabulary));
    app.on_key(at);
    let screen = drawn(&mut app);
    assert!(screen.contains(&format!("Name      {typed}_")), "{screen}");
}

#[test]
fn an_account_prompt_is_walked_with_j_and_k_and_picked_with_enter() {
    // YouTube cookies that carry several accounts: the service asks
    // which, and the answer is the id of the one chosen.
    let choice = |id: &str, name: &str| music::AccountChoice {
        id: id.into(),
        name: name.into(),
        detail: None,
    };
    let mut app = App::default();
    app.config.provider.kind = crate::config::ProviderKind::Youtube;
    prompted(
        &mut app,
        music::SignInPrompt::Accounts(music::AccountChoices {
            kind: music::AccountKind::Session,
            accounts: vec![choice("1", "Me"), choice("2", "Label")],
        }),
    );
    assert!(key(&mut app, KeyCode::Char('j')).is_none());
    assert!(
        key(&mut app, KeyCode::Char('j')).is_none(),
        "stops at the last"
    );
    assert!(key(&mut app, KeyCode::Char('k')).is_none());
    assert!(key(&mut app, KeyCode::Char('j')).is_none());
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Answer(id)) => assert_eq!(id, "2"),
        other => panic!("Enter picks the account, got {other:?}"),
    }
}

#[test]
fn o_sorts_the_track_list_by_a_column_and_i_reverses_it_over_the_filter() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = ["Beta", "Alpha", "Gamma", "Other"]
        .iter()
        .map(|t| crate::domain::Track::sample(t, "Zed", std::time::Duration::from_secs(1)))
        .collect();
    let first = |app: &App| app.selected_track().expect("a track").title;
    assert_eq!(first(&app), "Beta", "until O, the list is in its own order");

    // The key walks the columns the list is drawn with.
    drawn(&mut app);
    key(&mut app, KeyCode::Char('O'));
    assert_eq!(first(&app), "Alpha", "O sorts by title");
    key(&mut app, KeyCode::Char('I'));
    assert_eq!(first(&app), "Other", "I reverses it");

    // The filter narrows the list; the sort orders what is left.
    app.set_filter("a".into());
    assert_eq!(app.list_len(), 3, "Other has no a");
    assert_eq!(first(&app), "Gamma");

    // Every key that moves through the list moves through the sorted one.
    app.tracklist.selected = 2;
    assert_eq!(first(&app), "Alpha");
}

#[test]
fn o_orders_by_the_day_added_newest_first_and_i_turns_it_oldest_first() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Old", "New", "Undated", "Mid"]);
    for (track, day) in app
        .tracks
        .iter_mut()
        .zip(["2019-01-01", "2024-06-01", "", "2021-03-03"])
    {
        track.added = (!day.is_empty()).then(|| day.into());
    }
    let first = |app: &App| app.selected_track().expect("a track").title;
    // Wide enough for the ADDED column, which O walks only where drawn.
    drawn_at(&mut app, 140);
    for _ in tracklist::Column::ALL {
        if app.tracklist.sort != Some(tracklist::Column::Added) {
            key(&mut app, KeyCode::Char('O'));
        }
    }
    assert_eq!(app.tracklist.sort, Some(tracklist::Column::Added));
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("ADDED ▼"), "{screen}");
    assert_eq!(first(&app), "New", "the last added first, as in Sonora");
    app.tracklist.selected = 3;
    assert_eq!(first(&app), "Undated", "a track with no day comes last");

    key(&mut app, KeyCode::Char('I'));
    let screen = drawn_at(&mut app, 140);
    assert!(screen.contains("ADDED ▲"), "{screen}");
    app.tracklist.selected = 0;
    assert_eq!(first(&app), "Undated");
    app.tracklist.selected = 1;
    assert_eq!(first(&app), "Old", "then the first added");
}

#[test]
fn o_walks_a_column_exactly_where_the_list_draws_it() {
    // A column dropped for room, or for the rows the filter keeps, and
    // then sorted by would look like a key that scrambles the list.
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = counted_tracks();
    let mut widths = std::collections::HashSet::new();
    for width in 80..=130 {
        for filter in ["", "plain"] {
            app.set_filter(filter.into());
            let [added, plays] = drawn_and_walked(&mut app, width, |a| a.tracklist.sort);
            assert_eq!(added.0, added.1, "ADDED at {width} filtered by {filter:?}");
            assert_eq!(plays.0, plays.1, "PLAYS at {width} filtered by {filter:?}");
            widths.insert(plays.0);
        }
    }
    assert_eq!(widths.len(), 2, "drawn at some widths and not at others");
}

#[test]
fn o_sorts_an_opened_album_too() {
    let mut app = with_albums(3);
    app.update(Action::ActivateSelection);
    let request = app.open.as_ref().expect("an album is opening").request;
    app.update(Action::CollectionLoaded {
        request,
        tracks: some_tracks(&["Beta", "Alpha", "Gamma"]),
    });
    assert_eq!(app.showing(), Showing::Tracks);
    let first = |app: &App| app.selected_track().expect("a track").title;
    assert_eq!(
        first(&app),
        "Beta",
        "an album keeps its track order until O"
    );
    drawn(&mut app);
    key(&mut app, KeyCode::Char('O'));
    assert_eq!(first(&app), "Alpha", "O sorts the album by title");
}

/// Search open over the home page, its query sent and the box closed.
fn on_search_results() -> App {
    let mut app = signed_in(sidebar::Section::Music);
    app.update(Action::BeginSearch);
    for c in "daft punk".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let run = key(&mut app, KeyCode::Enter).expect("enter sends the query");
    app.update(run);
    app
}

#[test]
fn a_sent_search_waits_until_its_results_arrive() {
    let mut app = on_search_results();
    assert!(app.search.as_ref().expect("search is open").pending);
    app.update(Action::SearchLoaded(Box::new(some_results())));
    assert!(!app.search.as_ref().expect("search is open").pending);
}

#[test]
fn slash_under_the_lyrics_leaves_the_search_box_shut() {
    // It opened the box under them, and L went into the query instead of
    // closing the lyrics.
    let mut app = on_search_results();
    app.update(Action::SearchLoaded(Box::new(some_results())));
    press(&mut app, KeyCode::Char('L'));
    assert!(drawn(&mut app).contains("Nothing is playing."));
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Char('L'));
    assert!(!drawn(&mut app).contains("Nothing is playing."));
}

#[test]
fn the_lyrics_and_the_comments_keep_the_keys_that_work_the_view_they_cover() {
    // Enter played the row lit under them, over the whole queue, and l
    // changed the setting lit under them.
    let tracks = || {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.tracks = some_tracks(&["One", "Two"]);
        app
    };
    let queue = || {
        let mut app = tracks();
        app.queue = crate::playback::Queue::new(some_tracks(&["One", "Two"]), 0);
        press(&mut app, KeyCode::Char('Q'));
        app
    };
    let sideways = ['h', 'l'].map(KeyCode::Char);
    for pane in [Action::ToggleLyrics, Action::ToggleComments] {
        let views: [(App, &[KeyCode]); 5] = [
            (tracks(), &[KeyCode::Enter, KeyCode::Char('o')]),
            (queue(), &[KeyCode::Enter]),
            (signed_in(sidebar::Section::Settings), &sideways),
            (with_albums(3), &[KeyCode::Left, KeyCode::Right]),
            (on_search_results(), &[KeyCode::Char('t'), KeyCode::Tab]),
        ];
        for (mut app, keys) in views {
            for code in keys {
                assert!(key(&mut app, *code).is_some(), "{code:?} works the view");
            }
            app.update(pane.clone());
            for code in keys {
                let asked = key(&mut app, *code);
                assert!(asked.is_none(), "{code:?} under {pane:?}: {asked:?}");
            }
            // The music is still paused and skipped from there.
            let pause = key(&mut app, KeyCode::Char(' '));
            assert!(matches!(pause, Some(Action::TogglePause)), "{pause:?}");
            let next = key(&mut app, KeyCode::Char('n'));
            assert!(matches!(next, Some(Action::QueueNext)), "{next:?}");
        }
    }
}

/// Which of `keys` ask for something in `view`, leave it other than it was
/// or have the screen cleared, when each is pressed on its own while `cover`
/// hides it.
fn felt_under(cover: impl Fn(&mut App), view: &dyn Fn() -> App, keys: &[KeyCode]) -> Vec<KeyCode> {
    let felt = |code: &&KeyCode| {
        let mut app = view();
        let before = drawn(&mut app);
        cover(&mut app);
        app.take_repaint();
        let asked = key(&mut app, **code);
        let cleared = app.take_repaint() == Repaint::Wipe;
        cover(&mut app);
        asked.is_some() || cleared || drawn(&mut app) != before
    };
    keys.iter().filter(felt).copied().collect()
}

/// The keys that act on the track lit, or on the one that plays in Zen.
fn song_keys() -> Vec<KeyCode> {
    "AacweERPyYdT".chars().map(KeyCode::Char).collect()
}

#[test]
fn no_key_changes_the_view_the_lyrics_or_the_comments_cover() {
    // x took the row lit under them out of a playlist, and the last music
    // folder off Settings.
    let queue = || {
        let mut app = signed_in(sidebar::Section::Tracks);
        let titles = ["One", "Two", "Three", "Four"];
        app.queue = crate::playback::Queue::new(some_tracks(&titles), 0);
        for c in ['Q', 'j', 'j'] {
            press(&mut app, KeyCode::Char(c));
        }
        app
    };
    let playlist = || {
        let mut app = super::playback::with_mine_holding(&["Beta", "Alpha", "Gamma"]);
        drawn(&mut app);
        press(&mut app, KeyCode::Char('j'));
        app
    };
    let playlists = || {
        let mut app = signed_in(sidebar::Section::Playlists);
        app.playlists = vec![owned_playlist("mine", "Mine", true)];
        app
    };
    let folders = || {
        let mut app = signed_in(sidebar::Section::Settings);
        app.config.local.folders = vec!["/music".into()];
        go_to_setting(&mut app, settings::Setting::LocalFolders);
        app
    };
    let views: [(&str, &dyn Fn() -> App); 5] = [
        ("the queue", &queue),
        ("a playlist", &playlist),
        ("Playlists", &playlists),
        ("Settings", &folders),
        ("an artist", &with_a_bio_to_open),
    ];
    let letters = "x<>OI*vmDfVXCgF!bi".chars().map(KeyCode::Char);
    // As x does, these two take the row lit out of the queue.
    let keys: Vec<_> = letters
        .chain([KeyCode::Delete, KeyCode::Backspace])
        .collect();
    for pane in [Action::ToggleLyrics, Action::ToggleComments] {
        let cover = |app: &mut App| drop(app.update(pane.clone()));
        let felt = views.map(|(name, view)| (name, felt_under(cover, view, &keys)));
        assert!(felt.iter().all(|(_, keys)| keys.is_empty()), "{felt:?}");
        // Nor is the page under them read again.
        let mut app = signed_in(sidebar::Section::Music);
        assert!(key(&mut app, KeyCode::Char('u')).is_some());
        app.update(pane);
        let asked = key(&mut app, KeyCode::Char('u'));
        assert!(asked.is_none(), "{asked:?}");
    }
}

#[test]
fn a_key_for_a_song_goes_to_the_one_the_lyrics_or_the_comments_are_of() {
    // It went to the row lit in the list under them.
    let song = |title: &str| crate::domain::Track {
        id: title.into(),
        ..some_tracks(&[title]).remove(0)
    };
    let listening = || {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.tracks = some_tracks(&["Lit"]);
        app.now_playing.track = Some(song("Playing"));
        app
    };
    let mut chosen = listening();
    chosen.comments.choose(song("Chosen"));
    for (mut app, pane, about) in [
        (listening(), Action::ToggleLyrics, "Playing"),
        (listening(), Action::ToggleComments, "Playing"),
        (chosen, Action::ToggleComments, "Chosen"),
    ] {
        app.update(pane);
        press(&mut app, KeyCode::Char('E'));
        let text = drawn(&mut app);
        assert!(text.contains(&format!("{about} — queued")), "{text}");
        press(&mut app, KeyCode::Char('P'));
        let text = drawn(&mut app);
        assert!(text.contains(&format!("Add \"{about}\" to")), "{text}");
    }
    // Whatever the history lists under them, the row lit there played on
    // another service and its songs shared by their names.
    let mut app = super::playback::on_history_of(&[Some("tidal")]);
    app.now_playing.track = Some(song("Playing"));
    app.update(Action::ToggleLyrics);
    let asked = key(&mut app, KeyCode::Char('Y'));
    let Some(Action::Share { target, .. }) = asked else {
        panic!("{asked:?}");
    };
    let playing = crate::domain::Target::Track(Box::new(song("Playing")));
    assert_eq!(target, playing);
    press(&mut app, KeyCode::Char('E'));
    let text = drawn(&mut app);
    assert!(text.contains("Playing — queued"), "{text}");
    // The radio of the song too, and not of the card under it.
    let mut app = with_albums(2);
    app.now_playing.track = Some(song("Playing"));
    app.update(Action::ToggleLyrics);
    press(&mut app, KeyCode::Char('R'));
    app.update(Action::ToggleLyrics);
    let text = drawn(&mut app);
    assert!(text.contains("Playing Radio"), "{text}");
}

#[test]
fn with_no_song_to_read_about_the_keys_for_one_reach_nothing() {
    let tracks = || {
        let mut app = signed_in(sidebar::Section::Tracks);
        app.tracks = some_tracks(&["Lit"]);
        app
    };
    // A radio station is none.
    let station = || {
        let mut app = tracks();
        let on_air = music::RadioStation::default();
        app.now_playing.track = Some(crate::catalogue::Session::station_track(&on_air));
        app
    };
    for view in [&tracks as &dyn Fn() -> App, &|| with_albums(2), &station] {
        for pane in [Action::ToggleLyrics, Action::ToggleComments] {
            let cover = |app: &mut App| drop(app.update(pane.clone()));
            assert_eq!(felt_under(cover, view, &song_keys()), []);
        }
    }
}

#[test]
fn under_a_biography_only_the_keys_for_its_artist_are_felt() {
    let cover = |app: &mut App| press(app, KeyCode::Char('b'));
    let row_keys = "x<>OI*v".chars().map(KeyCode::Char).collect();
    let keys = [row_keys, song_keys()].concat();
    assert_eq!(felt_under(cover, &with_a_bio_to_open, &keys), []);
    let mut app = with_a_bio_to_open();
    cover(&mut app);
    let follow = key(&mut app, KeyCode::Char('F'));
    assert!(matches!(follow, Some(Action::ToggleFollow)), "{follow:?}");
}

#[test]
fn keys_that_share_a_letter_do_what_the_screen_on_top_says() {
    // The search results: escape leaves search, `/` goes back to the
    // box, and h, l and t move within the results.
    let mut app = on_search_results();
    app.update(Action::SearchLoaded(Box::new(some_results())));
    assert!(matches!(
        key(&mut app, KeyCode::Esc),
        Some(Action::CloseSearch)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('/')),
        Some(Action::BeginSearch)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('l')),
        Some(Action::SearchRight)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Left),
        Some(Action::SearchLeft)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('t')),
        Some(Action::NextSearchTab)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Tab),
        Some(Action::NextSearchTab)
    ));

    // An artist's page: h and l move on the page, and back closes the
    // bio before it leaves the page.
    let mut app = with_a_bio_to_open();
    assert!(matches!(
        key(&mut app, KeyCode::Right),
        Some(Action::ArtistRight)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('h')),
        Some(Action::ArtistLeft)
    ));
    assert!(key(&mut app, KeyCode::Char('b')).is_none());
    assert!(app.artist.bio_open);
    assert!(key(&mut app, KeyCode::Char('[')).is_none());
    assert!(!app.artist.bio_open, "[ closes the bio");
    key(&mut app, KeyCode::Char('b'));
    assert!(key(&mut app, KeyCode::Esc).is_none());
    assert!(!app.artist.bio_open, "escape closes the bio");
    assert!(matches!(key(&mut app, KeyCode::Esc), Some(Action::GoBack)));
    assert!(matches!(
        key(&mut app, KeyCode::Char('[')),
        Some(Action::GoBack)
    ));

    // A grid: h and l move the cards, and `/` opens the filter.
    let mut app = with_albums(3);
    assert!(matches!(
        key(&mut app, KeyCode::Char('l')),
        Some(Action::CarouselNext)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Left),
        Some(Action::CarouselPrevious)
    ));
    assert!(key(&mut app, KeyCode::Char('/')).is_none());
    assert!(app.filtering);

    // The home page has no filter box.
    let mut app = signed_in(sidebar::Section::Music);
    assert!(key(&mut app, KeyCode::Char('/')).is_none());
    assert!(!app.filtering);

    // Signed out, only enter and q mean anything.
    let mut app = App::default();
    assert!(key(&mut app, KeyCode::Esc).is_none());
    assert!(key(&mut app, KeyCode::Char('[')).is_none());
    assert!(key(&mut app, KeyCode::Char('l')).is_none());
    assert!(key(&mut app, KeyCode::Char('n')).is_none());
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::BeginLogin)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('q')),
        Some(Action::Quit)
    ));
}

#[test]
fn shift_e_queues_the_highlighted_track_last_and_says_so() {
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = some_tracks(&["Alpha", "Beta"]);
    let queued = key(&mut app, KeyCode::Char('E'));
    assert!(matches!(queued, Some(Action::QueueTrackLast)));
    app.update(queued.unwrap());
    assert_eq!(app.queue.len(), 1);
    assert_eq!(app.status.as_deref(), Some("Alpha — queued"));
}

#[test]
fn shift_e_queues_a_track_ahead_of_the_radio_autoplay_found() {
    use super::playback::titled;
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = titled(&["Hand"]);
    app.queue = crate::playback::Queue::new(titled(&["Playing", "Last"]), 0);
    app.queue.append_autoplay(titled(&["Radio 1", "Radio 2"]));
    press(&mut app, KeyCode::Char('E'));
    press(&mut app, KeyCode::Char('Q'));
    let text = drawn(&mut app);
    let titles = ["Playing", "Last", "Hand", "Radio 1", "Radio 2"];
    assert!(lists(&text, &titles), "{text}");
}

/// The title on the queue's highlighted row, as drawn.
fn cursor_title(app: &mut App) -> String {
    let text = drawn(app);
    text.lines()
        .filter_map(|l| l.split_once('▐'))
        .filter(|(_, row)| row.starts_with(|c: char| c.is_ascii_digit()))
        .find_map(|(_, row)| {
            row.split("  ")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .nth(1)
        })
        .map(str::to_owned)
        .unwrap_or_else(|| panic!("no row highlighted\n{text}"))
}

#[test]
fn the_open_queue_keeps_its_cursor_on_its_track_as_an_album_goes_in() {
    // Shuffled, and long enough that what goes in takes the cursor's track
    // past the rows drawn.
    let mut app = with_albums(1);
    let songs: Vec<String> = (1..=8).map(|i| format!("Song {i}")).collect();
    let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
    app.queue.start_context(some_tracks(&songs), 0, None);
    app.queue.set_shuffled(true, &mut |n| n / 2);
    let request = ask_to_queue(&mut app, KeyCode::Char('e'));
    press(&mut app, KeyCode::Char('Q'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    let before = cursor_title(&mut app);
    let album: Vec<String> = (1..=30).map(|i| format!("New {i}")).collect();
    let album: Vec<&str> = album.iter().map(String::as_str).collect();
    app.update(Action::CollectionQueued {
        request,
        tracks: Ok(some_tracks(&album)),
    });
    assert_eq!(cursor_title(&mut app), before);

    // An empty queue: the cursor on the first of what went in.
    let mut app = with_albums(1);
    let request = ask_to_queue(&mut app, KeyCode::Char('e'));
    press(&mut app, KeyCode::Char('Q'));
    app.update(Action::CollectionQueued {
        request,
        tracks: Ok(some_tracks(&["One", "Two"])),
    });
    assert_eq!(cursor_title(&mut app), "One");
}

#[test]
fn e_on_a_track_under_shuffle_keeps_the_shuffle_and_every_song_to_come() {
    use super::playback::titled;
    // `SHUFFLE` is the plain glyph spelled out.
    let _plain = icons::Fixed::at(false);
    let mut app = signed_in(sidebar::Section::Tracks);
    app.tracks = titled(&["Single"]);
    let songs: Vec<String> = (1..=8).map(|i| format!("Song {i}")).collect();
    let songs = titled(&songs.iter().map(String::as_str).collect::<Vec<_>>());
    app.queue.start_context(songs, 0, None);
    app.queue.set_shuffled(true, &mut |n| n / 2);
    press(&mut app, KeyCode::Char('n'));
    let playing = app.queue.current().cloned().expect("a song");
    let coming: Vec<String> = app.queue.coming().map(|t| t.title.clone()).collect();
    assert_eq!(coming.len(), 6);
    app.now_playing.track = Some(playing.clone());
    press(&mut app, KeyCode::Char('e'));
    press(&mut app, KeyCode::Char('Q'));

    // Tall enough for every row.
    let buf = geometry::draw(100, 60, |f, _, _| draw(f, &mut app));
    let text = geometry::text(&buf);
    let mut titles = vec![playing.title.as_str(), "Single"];
    titles.extend(coming.iter().map(String::as_str));
    assert!(lists(&text, &titles), "not {titles:?}:\n{text}");
    let shuffle = geometry::find(&buf, nowplaying::SHUFFLE).expect("the shuffle button");
    let lit = buf[(shuffle.start, shuffle.row)].fg;
    assert_eq!(lit, app.palette.accent, "shuffle is on still:\n{text}");
}

/// Whether the list drawn in `text` shows `titles` in that order: below its
/// column headings, as the status line names a title too.
fn lists(text: &str, titles: &[&str]) -> bool {
    let rows = text.split_once("TITLE").map_or("", |(_, rows)| rows);
    let places: Vec<Option<usize>> = titles.iter().map(|title| rows.find(title)).collect();
    places.is_sorted() && !places.contains(&None)
}

/// `code` on the album or playlist highlighted, carried out: the request
/// its tracks are fetched under.
fn ask_to_queue(app: &mut App, code: KeyCode) -> RequestId {
    let asked = key(app, code).expect("the key queues what is highlighted");
    let Action::QueueCollection { request, .. } = asked else {
        panic!("{asked:?}");
    };
    app.update(asked);
    request
}

#[test]
fn e_on_an_album_or_a_playlist_queues_all_its_tracks_and_shift_e_after_the_rest() {
    // An album playing, with a track of its own still to come, and a track
    // asked for by name.
    let mut app = with_albums(2);
    app.tracks = some_tracks(&["Single"]);
    app.queue
        .start_context(some_tracks(&["Playing", "Later"]), 0, None);
    app.queue.play_next(crate::domain::Track::sample(
        "Asked for",
        "Someone",
        std::time::Duration::from_secs(100),
    ));
    let first = ask_to_queue(&mut app, KeyCode::Char('e'));
    assert_eq!(app.status.as_deref(), Some("queueing Album 0…"));
    assert!(
        key(&mut app, KeyCode::Char('e')).is_none(),
        "held down, it is fetched once"
    );
    press(&mut app, KeyCode::Char('l'));
    let second = ask_to_queue(&mut app, KeyCode::Char('e'));

    // The second answers first, and waits for the first; so does a track
    // asked for meanwhile.
    app.update(Action::CollectionQueued {
        request: second,
        tracks: Ok(some_tracks(&["Three"])),
    });
    assert_eq!(app.status.as_deref(), Some("queueing Album 1…"));
    press(&mut app, KeyCode::Char('5'));
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.queue.len(), 3, "nothing goes in out of turn");
    assert_eq!(app.status.as_deref(), Some("Single — waiting for Album 0…"));

    // The queue open on "Later" when the first answers: all go in, in the
    // order asked for, and the cursor stays on its track.
    press(&mut app, KeyCode::Char('Q'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    app.update(Action::CollectionQueued {
        request: first,
        tracks: Ok(some_tracks(&["One", "Two"])),
    });
    assert_eq!(
        app.status.as_deref(),
        Some("Album 0 — 2 tracks next · Album 1 — 1 track next · Single — next")
    );
    let text = drawn(&mut app);
    // Below the column headings, as the status line names a title too.
    let rows = text.split_once("TITLE").map_or("", |(_, rows)| rows);
    let at = |title: &str| {
        rows.find(title)
            .unwrap_or_else(|| panic!("{title}:\n{text}"))
    };
    for (earlier, later) in [
        ("Asked for", "One"),
        ("One", "Two"),
        ("Two", "Three"),
        ("Three", "Single"),
        ("Single", "Later"),
    ] {
        assert!(at(earlier) < at(later), "{earlier} before {later}:\n{text}");
    }
    let cursor = text.lines().filter(|l| l.contains('▐'));
    assert!(cursor.clone().any(|l| l.contains("Later")), "{text}");

    // A playlist the same way, last with E; one with nothing in it, or that
    // could not be read, says so.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![crate::library::Playlist::sample("Road", 3)];
    app.queue
        .start_context(some_tracks(&["Playing", "Later"]), 0, None);
    let uuid = app.playlists[0].uuid.clone();
    let asked = key(&mut app, KeyCode::Char('E'));
    assert!(matches!(
        &asked,
        Some(Action::QueueCollection { target: Queueable::Playlist(id), next: false, .. }) if *id == uuid
    ));
    for (tracks, said) in [
        (Ok(some_tracks(&["On the road"])), "Road — 1 track queued"),
        (Ok(some_tracks(&["Up", "Down"])), "Road — 2 tracks queued"),
        (Ok(Vec::new()), "Road has no tracks to queue"),
        (Err("gone".to_string()), "Road could not be queued: gone"),
    ] {
        let request = ask_to_queue(&mut app, KeyCode::Char('E'));
        app.update(Action::CollectionQueued { request, tracks });
        assert_eq!(app.status.as_deref(), Some(said));
    }
    let titles: Vec<String> = app
        .queue
        .entries()
        .iter()
        .map(|(t, _)| t.title.clone())
        .collect();
    assert_eq!(
        titles,
        ["Playing", "Later", "On the road", "Up", "Down"],
        "after the rest"
    );

    // Signed out on the way: the fetch still answers, and what was asked
    // after it goes in then, the failure said beside it.
    let request = ask_to_queue(&mut app, KeyCode::Char('E'));
    app.update(Action::SessionExpired);
    app.session = Some(sample_session());
    app.tracks = some_tracks(&["After"]);
    press(&mut app, KeyCode::Char('5'));
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.status.as_deref(), Some("After — waiting for Road…"));
    app.update(Action::CollectionQueued {
        request,
        tracks: Err("the session expired".into()),
    });
    assert_eq!(
        app.status.as_deref(),
        Some("Road could not be queued: the session expired · After — next")
    );

    // Nor is anything fetched signed out.
    press(&mut app, KeyCode::Char('3'));
    app.session = None;
    assert!(key(&mut app, KeyCode::Char('e')).is_none());

    // An artist has no tracks of its own to queue.
    let mut app = signed_in(sidebar::Section::Profiles);
    app.artists = vec![crate::library::Artist {
        id: "7".into(),
        name: "Daft Punk".into(),
        picture: None,
        added: None,
    }];
    assert!(key(&mut app, KeyCode::Char('e')).is_none());
}

#[test]
fn a_playlist_edit_says_what_it_is_doing_while_it_waits() {
    let mut app = signed_in(sidebar::Section::Playlists);
    app.update(Action::Edit(playlistedit::Edit::Create {
        name: "Road".into(),
        then_add: None,
    }));
    assert_eq!(app.status.as_deref(), Some("creating Road…"));
    app.update(Action::Edit(playlistedit::Edit::Rename {
        uuid: "u1".into(),
        name: "Trip".into(),
    }));
    assert_eq!(app.status.as_deref(), Some("renaming to Trip…"));
    app.update(Action::Edit(playlistedit::Edit::Delete {
        uuid: "u1".into(),
    }));
    assert_eq!(app.status.as_deref(), Some("deleting the playlist…"));
}

#[test]
fn a_player_error_is_said_and_stops_the_bar() {
    let mut app = signed_in(sidebar::Section::Music);
    app.now_playing.playing = true;
    let next = app.update(Action::Playback(crate::playback::PlaybackEvent::Error(
        "the stream broke".into(),
    )));
    assert!(next.is_none());
    assert_eq!(app.status.as_deref(), Some("the stream broke"));
    assert!(!app.now_playing.playing);
    let next = app.update(Action::Playback(
        crate::playback::PlaybackEvent::SessionExpired,
    ));
    assert!(matches!(next, Some(Action::SessionExpired)));
}

#[test]
fn a_lost_audio_output_starts_the_engine_again_where_the_track_was_heard() {
    // The clock kept running while the device switched; what the output
    // had played is where the restart picks up, for the track playing.
    let lost = |heard: Option<(&str, u64)>| crate::playback::PlaybackEvent::OutputChanged {
        heard: heard.map(|(id, s)| (crate::domain::TrackId::from(id), Duration::from_secs(s))),
    };
    let mut app = signed_in(sidebar::Section::Music);
    app.now_playing.track = Some(crate::domain::Track {
        id: crate::domain::TrackId::from("t"),
        ..crate::domain::Track::sample("t", "a", Duration::from_secs(200))
    });
    app.now_playing.position = Duration::from_secs(40);

    let next = app.update(Action::Playback(lost(Some(("t", 31)))));
    assert!(matches!(next, Some(Action::RestartEngine)));
    assert_eq!(app.now_playing.position, Duration::from_secs(31));

    let next = app.update(Action::Playback(lost(Some(("other", 5)))));
    assert!(matches!(next, Some(Action::RestartEngine)));
    assert_eq!(
        app.now_playing.position,
        Duration::from_secs(31),
        "another track's position is not this one's"
    );

    let next = app.update(Action::Playback(lost(None)));
    assert!(matches!(next, Some(Action::RestartEngine)));
    assert_eq!(app.now_playing.position, Duration::from_secs(31));
}

#[test]
fn skipping_past_the_end_of_an_empty_queue_stops_the_bar() {
    let mut app = signed_in(sidebar::Section::Music);
    app.now_playing.playing = true;
    assert!(app.update(Action::QueueNext).is_none());
    assert!(!app.now_playing.playing);
}

#[test]
fn a_new_theme_repaints_the_whole_screen() {
    let mut app = signed_in(sidebar::Section::Settings);
    app.repaint = Repaint::default();
    assert!(app
        .update(Action::SettingChanged(settings::Setting::Theme))
        .is_none());
    assert!(app.repaint == Repaint::Wipe);
}

#[test]
fn enter_signs_in_only_when_signed_out_and_h_steps_back_only_when_signed_in() {
    let mut out = App::default();
    assert!(matches!(
        key(&mut out, KeyCode::Enter),
        Some(Action::BeginLogin)
    ));
    assert!(
        key(&mut out, KeyCode::Char('h')).is_none(),
        "nothing to step back on"
    );

    let mut app = signed_in(sidebar::Section::Music);
    assert!(!matches!(
        key(&mut app, KeyCode::Enter),
        Some(Action::BeginLogin)
    ));
    assert!(matches!(
        key(&mut app, KeyCode::Char('h')),
        Some(Action::CarouselPrevious)
    ));
}

#[test]
fn p_on_an_album_or_a_playlist_adds_all_its_tracks_to_the_playlist_picked() {
    use playlistedit::{Addable, Edit};
    let mut app = with_albums(1);
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    press(&mut app, KeyCode::Char('P'));
    let text = drawn(&mut app);
    assert!(text.contains("Add \"Album 0\" to a playlist"), "{text}");
    press(&mut app, KeyCode::Down);
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Edit(Edit::AddTo {
            uuid,
            what: Addable::Tracks(Queueable::Album(id)),
            ..
        })) => assert_eq!((uuid.as_str(), id.as_str()), ("mine", "1")),
        other => panic!("expected the album into Mine, got {other:?}"),
    }

    // A playlist's card the same way, never into itself, which would hold
    // all its tracks twice: the list skips it.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![
        owned_playlist("road", "Road", true),
        owned_playlist("mine", "Mine", true),
    ];
    press(&mut app, KeyCode::Char('P'));
    press(&mut app, KeyCode::Down);
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Edit(Edit::AddTo {
            uuid,
            what: Addable::Tracks(Queueable::Playlist(road)),
            ..
        })) => assert_eq!((uuid.as_str(), road.as_str()), ("mine", "road")),
        other => panic!("expected Road into Mine, got {other:?}"),
    }

    // Into a new playlist, named in place.
    press(&mut app, KeyCode::Char('P'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('x'));
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Edit(Edit::Create {
            name,
            then_add: Some(Addable::Tracks(Queueable::Playlist(uuid))),
        })) => assert_eq!((name.as_str(), uuid.as_str()), ("x", "road")),
        other => panic!("expected Road into a new playlist, got {other:?}"),
    }
}

/// The list `P` opens over an album, searched for `text`.
fn playlists_searched_for(text: &str) -> App {
    let mut app = with_albums(1);
    // The second holds the letters of "min" in the same order: a search
    // for it finds both.
    app.playlists = vec![
        owned_playlist("road", "Road", true),
        owned_playlist("moving", "Moving On", true),
        owned_playlist("mine", "Mine", true),
    ];
    for code in "P/".chars().chain(text.chars()) {
        press(&mut app, KeyCode::Char(code));
    }
    app
}

#[test]
fn enter_after_a_search_in_p_s_list_adds_to_the_first_playlist_found() {
    // It asked for the name of a new one: the row that makes one stayed on
    // top of what the search found, under the cursor.
    let mut app = playlists_searched_for("min");
    let text = drawn(&mut app);
    assert!(text.contains("Mine"), "{text}");
    assert!(!text.contains("Create a playlist"), "{text}");
    match key(&mut app, KeyCode::Enter) {
        Some(Action::Edit(playlistedit::Edit::AddTo { uuid, .. })) => assert_eq!(uuid, "mine"),
        other => panic!("expected the album into Mine, got {other:?}"),
    }
}

#[test]
fn enter_on_a_search_in_p_s_list_that_finds_none_adds_nothing_and_keeps_the_list() {
    let mut app = playlists_searched_for("zz");
    assert!(key(&mut app, KeyCode::Enter).is_none());
    let text = drawn(&mut app);
    assert!(
        text.contains("Add \"Album 0\" to a playlist") && text.contains("No matches"),
        "{text}"
    );
    // Rubbed out, the search gives back the row that makes one, lit first.
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Enter);
    let text = drawn(&mut app);
    assert!(text.contains("A new playlist for \"Album 0\""), "{text}");
}

#[test]
fn rebound_keys_are_letters_in_the_search_filter_and_sign_in_boxes() {
    // Rebinding translated every key before the boxes read it: with quit
    // on x, a typed x came out as q, and q, moved off, could not be typed
    // at all.
    let binds = [("quit".to_string(), "x".to_string())]
        .into_iter()
        .collect();
    let keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
    let typed = |app: &mut App| {
        for c in "xq".chars() {
            key(app, KeyCode::Char(c));
        }
    };

    let mut app = signed_in(sidebar::Section::Music);
    app.keymap = keymap.clone();
    app.update(Action::BeginSearch);
    typed(&mut app);
    assert_eq!(app.search.as_ref().map(|s| s.query.as_str()), Some("xq"));

    let mut app = signed_in(sidebar::Section::Tracks);
    app.keymap = keymap.clone();
    key(&mut app, KeyCode::Char('/'));
    typed(&mut app);
    assert_eq!(app.filter_text(), "xq");

    let mut app = App {
        keymap,
        ..App::default()
    };
    app.config.provider.kind = crate::config::ProviderKind::Local;
    app.update(Action::BeginLogin);
    for _ in 0.."~/Music".len() {
        key(&mut app, KeyCode::Backspace);
    }
    typed(&mut app);
    assert!(
        matches!(&app.login, login::LoginState::Text { typed, .. } if typed == "xq"),
        "{:?}",
        app.login
    );
    // And what is typed and hidden: a password, a pasted secret.
    let blank = || login::Secret(String::new());
    app.login = login::LoginState::Password {
        server: "https://music.test".into(),
        username: "me".into(),
        typed: blank(),
        keeps: false,
    };
    typed(&mut app);
    assert!(matches!(&app.login, login::LoginState::Password { typed, .. } if typed.0 == "xq"));
    app.login = login::LoginState::Secret {
        typed: blank(),
        no_window: None,
    };
    typed(&mut app);
    assert!(matches!(&app.login, login::LoginState::Secret { typed, .. } if typed.0 == "xq"));
}

/// `app` with its keys moved to ones no action has.
fn with_keys_moved(app: App) -> App {
    let binds = [
        ("quit", "$"),
        ("search", "0"),
        ("lyrics", "="),
        ("comments", "|"),
        ("biography", "&"),
        ("favourites_only", "%"),
        ("down", ";"),
        ("up", "'"),
        ("left", "("),
        ("right", ")"),
        ("session", "~"),
        ("remove", "+"),
    ];
    bound(app, &binds)
}

#[test]
fn every_hint_names_the_key_its_action_was_moved_to() {
    let shows = |app: App, hint: &str| {
        // Tall enough for an artist's page to show what is written there.
        let backend = ratatui::backend::TestBackend::new(130, 60);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| draw(f, &mut with_keys_moved(app)))
            .unwrap();
        let text = geometry::text(terminal.backend().buffer());
        assert!(text.contains(hint), "{hint}: {text}");
    };

    let signing_in = |login| App {
        login,
        ..App::default()
    };
    let failed = login::LoginState::Failed("refused".into());
    shows(signing_in(failed), "q to quit");
    let choices = music::AccountChoices {
        kind: music::AccountKind::Session,
        accounts: Vec::new(),
    };
    let selected = 0;
    let accounts = login::LoginState::Accounts { choices, selected };
    shows(signing_in(accounts), "↑/↓ to choose, Enter to pick");

    let mut app = signed_in(sidebar::Section::Explore);
    app.update(Action::ExploreLoaded(Box::default()));
    shows(app, "Search (0)");

    // In its pane, and beside the cover in Zen.
    for zen in [false, true] {
        let mut app = signed_in(sidebar::Section::Music);
        let track = some_tracks(&["One"]).remove(0);
        let unanswered = lyricsview::Found::Unanswered;
        app.lyrics.found.insert(track.id.clone(), unanswered);
        app.lyrics.open = true;
        app.now_playing.track = Some(track);
        app.list = zen.then_some(List::Zen);
        shows(app, "= twice");
    }

    let mut app = signed_in(sidebar::Section::Music);
    let track = some_tracks(&["One"]).remove(0);
    app.comments.open = true;
    let ask = app.comments.wanted(Some(&track.id), true).expect("a read");
    let failed = commentsview::Read::Failed;
    app.comments.arrived(ask.round, None, failed);
    app.now_playing.track = Some(track);
    shows(app, "| twice");

    // One too long for its lines, shut and then open.
    for (open, hint) in [(false, "& for more"), (true, ";/' to scroll, & to close")] {
        let mut app = with_a_bio_to_open();
        if let Some(page) = app.artist.page.as_mut() {
            page.picture = Some("portrait".into());
            page.bio = Some("Two words. ".repeat(800).into());
        }
        app.artist.bio_open = open;
        shows(app, hint);
    }

    let app = signed_in(sidebar::Section::Settings);
    shows(app, "( or ) to pick one");
    // Its footer is under the last row.
    let mut app = signed_in(sidebar::Section::Settings);
    app.settings.selected = settings::Setting::ALL.len() - 1;
    shows(app, "( )  change   Enter  type or do   +  drop a folder");

    let mut app = with_keys_moved(signed_in(sidebar::Section::Tracks));
    app.tracks = some_tracks(&["One", "Two"]);
    app.playlists = vec![owned_playlist("mine", "Mine", true)];
    with_open_playlist(&mut app, "mine");
    app.tracklist.favourites_only = true;
    press(&mut app, KeyCode::Char('>'));
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("% shows them all again"), "{said}");

    // The key list's own lines name keys besides the one each is for.
    let mut app = with_keys_moved(signed_in(sidebar::Section::Music));
    app.showing_help = true;
    for (query, hint) in [("lyrics", "; ' to scroll"), ("comments", "replies on ) (")] {
        app.help_search.query = query.into();
        let text = drawn_at(&mut app, 130);
        assert!(text.contains(hint), "{hint}: {text}");
    }
    app.help_search.query.clear();
    let text = drawn_at(&mut app, 130);
    assert!(text.contains(" ; ' to scroll, / to search"), "{text}");
}

#[test]
fn half_a_screen_moves_the_list_whatever_took_j_and_k() {
    // ^d pressed `j` once a row: given to another action, it was that one
    // done twenty times over, and quitting when it was `quit`.
    for taker in ["quit", "queue_next", "new_playlist"] {
        for (key, c) in [("j", 'd'), ("k", 'u')] {
            let mut app = bound(signed_in(sidebar::Section::Tracks), &[(taker, key)]);
            let names: Vec<String> = (0..80).map(|i| format!("T{i}")).collect();
            app.tracks = some_tracks(&names.iter().map(String::as_str).collect::<Vec<_>>());
            app.tracklist.selected = 40;
            let pressed = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
            let action = app.on_key(pressed).expect("half a screen");
            app.update(action);
            let half = app.half_page();
            let to = if c == 'd' { 40 + half } else { 40 - half };
            assert_eq!(app.tracklist.selected, to, "{taker} on {key}");
            assert!(!app.should_quit && app.prompt.is_none(), "{taker} on {key}");
        }
    }
}

#[test]
fn a_key_another_action_took_is_named_nowhere_for_what_it_did() {
    // A digit: beside its entry, and in the key list.
    let mut app = bound(signed_in(sidebar::Section::Music), &[("search", "1")]);
    let text = drawn_at(&mut app, 130);
    let music = text.lines().find(|l| l.contains("Music")).unwrap();
    assert!(music.contains("– ") && !music.contains('1'), "{music}");
    app.showing_help = true;
    app.help_search.query = "sidebar entry".into();
    let text = drawn_at(&mut app, 130);
    assert!(text.contains("–23456789  straight to"), "{text}");
    assert!(!text.contains("1 is Music"), "{text}");

    // Esc, where the lyrics and Zen are closed by their own key too.
    let mut app = bound(signed_in(sidebar::Section::Music), &[("play_pause", "esc")]);
    app.showing_help = true;
    for (query, close) in [("lyrics", "L again to close"), ("zen", "Z again to leave")] {
        app.help_search.query = query.into();
        let text = drawn_at(&mut app, 130);
        assert!(text.contains(close), "{text}");
    }

    // Enter, in Settings.
    let mut app = bound(
        signed_in(sidebar::Section::Settings),
        &[("play_pause", "enter")],
    );
    let text = drawn_at(&mut app, 130);
    assert!(text.contains("to pick one, no key to switch"), "{text}");
    press(&mut app, KeyCode::Char('l'));
    let said = app.status.clone().unwrap_or_default();
    assert!(said.starts_with("no key to switch to"), "{said}");
}

#[test]
fn the_sign_in_reads_the_keys_it_names_whatever_they_were_bound_to() {
    // No other action has a use there, and one that took Enter left no way
    // to sign in: nor out, when it was quitting that moved.
    let taken = [
        [("play_pause", "enter"), ("down", "tab"), ("search", "esc")],
        [("search", "enter"), ("quit", "tab"), ("down", "esc")],
        [("quit", "enter"), ("search", "tab"), ("up", "esc")],
        [("search", "q"), ("down", "enter"), ("quit", "esc")],
    ];
    for binds in taken {
        let mut app = bound(App::default(), &binds);
        let mut asked = |login, code| {
            app.login = login;
            key(&mut app, code)
        };
        let choices = || music::AccountChoices {
            kind: music::AccountKind::Session,
            accounts: ["one", "two"]
                .map(|id| music::AccountChoice {
                    id: id.into(),
                    name: id.into(),
                    detail: None,
                })
                .into(),
        };
        let accounts = || login::LoginState::Accounts {
            choices: choices(),
            selected: 0,
        };
        let idle = || login::LoginState::Idle;
        let failed = || login::LoginState::Failed("refused".into());
        let busy = || login::LoginState::Busy("Signing in".into());
        let cookies = login::LoginState::Secret {
            typed: login::Secret::default(),
            no_window: None,
        };

        for start in [idle(), failed()] {
            let enter = asked(start, KeyCode::Enter);
            assert!(matches!(enter, Some(Action::BeginLogin)), "{binds:?}");
        }
        for waiting in [idle(), failed(), busy(), accounts(), cookies] {
            let tab = asked(waiting, KeyCode::Tab);
            assert!(matches!(tab, Some(Action::NextService)), "{binds:?}");
        }
        for start in [idle(), failed()] {
            let q = asked(start, KeyCode::Char('q'));
            assert!(matches!(q, Some(Action::Quit)), "{binds:?}");
        }
        for asking in [busy(), accounts()] {
            let esc = asked(asking, KeyCode::Esc);
            assert!(matches!(esc, Some(Action::CancelLogin)), "{binds:?}");
        }
        let enter = asked(accounts(), KeyCode::Enter);
        assert!(
            matches!(&enter, Some(Action::Answer(id)) if id == "one"),
            "{binds:?}"
        );
    }

    // A key it does not name still goes by the config.
    let mut app = bound(App::default(), &[("quit", "$"), ("down", "tab")]);
    let moved = key(&mut app, KeyCode::Char('$'));
    assert!(matches!(moved, Some(Action::Quit)), "{moved:?}");
}
