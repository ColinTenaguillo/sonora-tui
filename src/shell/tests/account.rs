//! The page of an account: what `@` opens, and what is drawn of it.

use super::navigation::rows_of;
use super::*;
use crate::library::AccountPage;

/// Signed in where accounts have a page, the listener's own asked for by
/// `own`.
fn where_accounts_have_pages(section: sidebar::Section, own: Option<&str>) -> App {
    let shelf = crate::catalogue::Shelf {
        accounts: [("ana".to_owned(), music::UserDetail::default())].into(),
        own_page: own.map(str::to_owned),
        ..Default::default()
    };
    let mut app = signed_in(section);
    app.session = Some(crate::catalogue::Session::sample_with(shelf.into()));
    app
}

/// Open the playlist under the cursor, its tracks read.
fn open_it(app: &mut App) {
    press(app, KeyCode::Enter);
    let request = open_request(app);
    let tracks = some_tracks(&["One"]);
    app.update(Action::CollectionLoaded { request, tracks });
}

/// A playlist of the library that Ana made.
fn by_ana() -> crate::library::Playlist {
    let mut list = owned_playlist("road", "Road", false);
    list.owner = Some("ana".into());
    list
}

/// Ana's page as the catalogue hands it over: one shelf, of a record.
fn ana() -> AccountPage {
    AccountPage {
        id: "ana".into(),
        name: "Ana Lima".into(),
        handle: Some("ana.l".into()),
        about: Some("Sets from the cellar.".into()),
        followers: Some(1234),
        following: Some(87),
        rows: rows_of(&["Mixtapes"]).rows,
        ..Default::default()
    }
}

/// What the view that was opened waits for.
fn asked_for(app: &App) -> Option<Collection> {
    app.open.as_ref()?.target.clone()
}

/// The page the open view waits for comes.
fn arrive(app: &mut App, page: AccountPage) {
    let request = open_request(app);
    let page = Box::new(page);
    app.update(Action::AccountLoaded { request, page });
}

/// On Ana's page, opened from her playlist in the library.
fn on_ana_s_page() -> App {
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Char('@'));
    arrive(&mut app, ana());
    app
}

#[test]
fn at_on_a_playlist_opens_its_owner_s_page_who_they_are_over_what_they_show() {
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked_for(&app), Some(Collection::User("ana".into())));
    // Headed as Sonora heads such a page until it says whose it is; the
    // nav entry of the artists followed is "Profiles".
    let screen = drawn(&mut app);
    assert!(screen.contains("Profile "), "{screen}");
    arrive(&mut app, ana());
    let screen = drawn(&mut app);
    let facts = "1.2K followers · 87 following · @ana.l";
    for said in ["Ana Lima", facts, "Sets from the cellar.", "Mixtapes album"] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    // One with something to show does not say it has nothing.
    for unsaid in ["Nothing public yet", "This account shares"] {
        assert!(!screen.contains(unsaid), "{unsaid}:\n{screen}");
    }
    // Left as any page is: the playlist is under it.
    press(&mut app, KeyCode::Esc);
    let screen = drawn(&mut app);
    assert!(
        screen.contains("Road") && !screen.contains("Ana Lima"),
        "{screen}"
    );
}

#[test]
fn at_with_a_playlist_open_opens_its_owner_s_page() {
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    open_it(&mut app);
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked_for(&app), Some(Collection::User("ana".into())));
}

#[test]
fn at_on_a_playlist_that_does_not_say_whose_it_is_opens_the_listener_s_page_only_for_their_own() {
    // An editor's playlist, or one a server lists without its owner, is
    // not the listener's for that: their page there would say it is.
    for open in [false, true] {
        let on = |owned: bool| {
            let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
            app.playlists = vec![owned_playlist("road", "Road", owned)];
            if open {
                open_it(&mut app);
            }
            app
        };
        let mut app = on(false);
        let levels = app.back.len();
        press(&mut app, KeyCode::Char('@'));
        assert_eq!(app.back.len(), levels, "open {open}");
        let screen = drawn(&mut app);
        let said = "this playlist does not say whose it is";
        assert!(screen.contains(said), "open {open}:\n{screen}");
        // One the library says they made is theirs.
        let mut app = on(true);
        press(&mut app, KeyCode::Char('@'));
        let asked = asked_for(&app);
        assert_eq!(asked, Some(Collection::User("sam".into())), "open {open}");
    }
}

#[test]
fn at_on_the_page_of_the_account_it_names_opens_nothing_again() {
    // Each press would be a level and a request: as many steps back out.
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Char('@'));
    let levels = app.back.len();
    // Still on its way.
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(app.back.len(), levels);
    // Here, the cursor on a record, which names no one: the account in
    // sight is still her, not the listener.
    arrive(&mut app, ana());
    press(&mut app, KeyCode::Char('@'));
    assert_eq!((app.back.len(), asked_for(&app)), (levels, None));
    // On a playlist of hers.
    let page = app.opened_page.as_mut().expect("her page");
    page.rows[0].cards[0].account = Some("ana".into());
    press(&mut app, KeyCode::Char('@'));
    assert_eq!((app.back.len(), asked_for(&app)), (levels, None));
    // Someone else's, there, is another page.
    let page = app.opened_page.as_mut().expect("her page");
    page.rows[0].cards[0].account = Some("ben".into());
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked_for(&app), Some(Collection::User("ben".into())));
    assert_eq!(app.back.len(), levels + 1);
}

#[test]
fn at_where_nothing_names_an_account_opens_the_listener_s_own() {
    let mut app = where_accounts_have_pages(sidebar::Section::Tracks, Some("sam"));
    app.tracks = some_tracks(&["One"]);
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked_for(&app), Some(Collection::User("sam".into())));
    // With nothing on it yet, it says what it is waiting for.
    let own = AccountPage {
        id: "sam".into(),
        name: "Sam".into(),
        own: true,
        ..Default::default()
    };
    arrive(&mut app, own);
    let screen = drawn(&mut app);
    let waits = "What your service puts on your profile shows here.";
    for said in ["Sam", "Nothing public yet", waits] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    // On it, the key has nothing more to open.
    let levels = app.back.len();
    press(&mut app, KeyCode::Char('@'));
    assert_eq!((app.back.len(), asked_for(&app)), (levels, None));
}

#[test]
fn someone_else_s_page_with_no_shelf_says_they_share_nothing() {
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Char('@'));
    let mut page = ana();
    page.rows.clear();
    arrive(&mut app, page);
    let screen = drawn(&mut app);
    let shares = "This account shares no songs or playlists.";
    for said in ["Ana Lima", "Nothing public yet", shares] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    assert!(!screen.contains("your service"), "{screen}");
}

#[test]
fn at_says_why_it_opens_nothing_where_no_account_has_a_page_or_none_is_named() {
    // The sample service keeps no pages: the owner it names opens nothing.
    let mut app = signed_in(sidebar::Section::Playlists);
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Char('@'));
    assert!(app.open.is_none() && app.back.is_empty());
    let screen = drawn(&mut app);
    assert!(screen.contains(crate::catalogue::NO_ACCOUNTS), "{screen}");
    // Pages kept, and a listener who has none: a list of songs names no one.
    let mut app = where_accounts_have_pages(sidebar::Section::Tracks, None);
    app.tracks = some_tracks(&["One"]);
    press(&mut app, KeyCode::Char('@'));
    assert!(app.open.is_none() && app.back.is_empty());
    let screen = drawn(&mut app);
    assert!(screen.contains("nothing here names an account"), "{screen}");
}

#[test]
fn at_over_a_search_is_for_what_was_found_not_for_the_view_under_it() {
    // Her playlist open, then her page: neither is in sight under a list
    // of songs found, which names no one.
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Enter);
    for page in [None, Some(ana())] {
        if let Some(page) = page {
            press(&mut app, KeyCode::Esc);
            press(&mut app, KeyCode::Esc);
            press(&mut app, KeyCode::Char('@'));
            arrive(&mut app, page);
        }
        search_over(&mut app, some_results(), searchview::Tab::Tracks);
        press(&mut app, KeyCode::Char('@'));
        assert_eq!(asked_for(&app), Some(Collection::User("sam".into())));
    }
}

#[test]
fn at_on_a_playlist_found_opens_its_owner_s_page_even_with_that_page_under_the_search() {
    // The page under a search is not the one on screen: hers opens over
    // what was found, as any other would.
    let mut app = on_ana_s_page();
    let mut found = some_results();
    found.playlists[0].owner = Some("ana".into());
    search_over(&mut app, found, searchview::Tab::Playlists);
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked_for(&app), Some(Collection::User("ana".into())));
}

#[test]
fn at_is_not_for_a_playlist_the_lyrics_or_the_comments_hide() {
    for hide in [(|app| app.lyrics.open = true) as fn(&mut App), |app| {
        app.comments.open = true
    }] {
        let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
        app.playlists = vec![by_ana()];
        hide(&mut app);
        press(&mut app, KeyCode::Char('@'));
        assert!(app.open.is_none() && app.back.is_empty());
    }
    // An open biography covers the cards of an artist's page as well, and
    // the listener's own page is not what the key is for there.
    let mut app = with_a_bio_to_open();
    let pages = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.session = pages.session;
    press(&mut app, KeyCode::Char('b'));
    assert!(app.artist.bio_open);
    let levels = app.back.len();
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(app.back.len(), levels);
    // Shut, the key is the page's again.
    press(&mut app, KeyCode::Char('b'));
    press(&mut app, KeyCode::Char('@'));
    assert_eq!(asked_for(&app), Some(Collection::User("sam".into())));
}

#[test]
fn an_account_s_page_that_comes_once_the_wait_for_it_was_left_is_dropped() {
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Char('@'));
    let request = open_request(&app);
    press(&mut app, KeyCode::Esc);
    let page = Box::new(ana());
    app.update(Action::AccountLoaded { request, page });
    let screen = drawn(&mut app);
    assert!(
        app.opened_page.is_none() && !screen.contains("Ana Lima"),
        "{screen}"
    );
}

#[test]
fn an_account_s_picture_stands_beside_who_they_are_only_over_a_whole_row_of_cards() {
    // Where `said` is drawn: its line and its column.
    let place = |screen: &str, said: &str| {
        let found = |(y, line): (usize, &str)| {
            let at = line.find(said)?;
            Some((y, line[..at].chars().count()))
        };
        let place = screen.lines().enumerate().find_map(found);
        place.unwrap_or_else(|| panic!("{said}:\n{screen}"))
    };
    let mut app = on_ana_s_page();
    let short = drawn_sized(&mut app, 120, 24);
    let tall = drawn_sized(&mut app, 120, 50);
    let (name, shelf) = (place(&short, "Ana Lima"), place(&short, "Mixtapes"));
    // Her name, the line of facts, the one of what she wrote, a blank.
    assert_eq!(shelf.0 - name.0, 4, "{short}");
    // In a tall pane the text moves past the picture, and the shelves
    // start under it.
    let portrait = carousel::COVER_HEIGHT;
    let beside = usize::from(carousel::square_width(portrait)) + 2;
    let (moved, shelf) = (place(&tall, "Ana Lima"), place(&tall, "Mixtapes"));
    assert_eq!(moved.1, name.1 + beside, "{tall}");
    assert_eq!(shelf.0 - moved.0, usize::from(portrait) + 1, "{tall}");
    for said in ["1.2K followers", "Sets from the cellar."] {
        assert_eq!(place(&tall, said).1, moved.1, "{said}:\n{tall}");
    }
}

/// Ana's page where the listener may follow her and does not yet, a song
/// first on it: nothing `F` is for anywhere else.
fn ana_to_follow() -> AccountPage {
    let mut page = AccountPage {
        followers: Some(12),
        followed: Some(false),
        ..ana()
    };
    let song = Box::new(some_tracks(&["One"]).remove(0));
    page.rows[0].cards[0].target = Some(carousel::Target::Track(song));
    page
}

/// On `page`, Ana's, opened from her playlist in the library.
fn on_her_page(page: AccountPage) -> App {
    let mut app = where_accounts_have_pages(sidebar::Section::Playlists, Some("sam"));
    app.playlists = vec![by_ana()];
    press(&mut app, KeyCode::Char('@'));
    arrive(&mut app, page);
    app
}

/// The word that Ana's service took a follow of her, or the end of one,
/// and of the artist she also is.
fn ana_followed(followed: bool, artist: Option<&str>) -> Action {
    Action::AccountFollowed {
        id: "ana".into(),
        name: "Ana Lima".into(),
        artist: artist.map(str::to_owned),
        followed,
        refused: None,
    }
}

#[test]
fn f_on_the_page_of_an_account_follows_it_and_the_page_says_so_once_its_service_took_it() {
    let mut app = on_her_page(ana_to_follow());
    let screen = drawn(&mut app);
    assert!(screen.contains("12 followers"), "{screen}");
    assert!(!screen.contains("Ana Lima   following"), "{screen}");
    // The page is what the key is for, as on an artist's, whatever the
    // cursor is on.
    let asked = key(&mut app, KeyCode::Char('F'));
    assert!(matches!(asked, Some(Action::ToggleFollow)), "{asked:?}");
    let whom = app.account_to_follow().map(|who| who.id.as_str());
    assert_eq!(whom, Some("ana"));

    app.update(ana_followed(true, None));
    let screen = drawn(&mut app);
    for said in ["Ana Lima   following", "13 followers", "Following Ana Lima"] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    // Said twice, as for two presses before the first answer: counted once.
    app.update(ana_followed(true, None));
    let screen = drawn(&mut app);
    assert!(screen.contains("13 followers"), "{screen}");

    app.update(ana_followed(false, None));
    let screen = drawn(&mut app);
    for said in ["12 followers", "Unfollowed Ana Lima"] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    assert!(!screen.contains("Ana Lima   following"), "{screen}");
}

#[test]
fn f_on_a_page_that_cannot_be_followed_is_for_the_card_under_the_cursor() {
    // The listener's own, or anyone's where the service takes no follow
    // of an account: the record under the cursor, as on any page of rows.
    let mut app = on_ana_s_page();
    assert!(app.account_to_follow().is_none());
    let asked = key(&mut app, KeyCode::Char('F'));
    assert!(matches!(asked, Some(Action::ToggleFollow)), "{asked:?}");
    let lit = app.selected_favourable().map(|(what, _)| what);
    assert_eq!(lit, Some(Favourable::Album("Mixtapes".into())));
    // And a page under a search is not what the key is for.
    let mut app = on_her_page(ana_to_follow());
    search_over(&mut app, some_results(), searchview::Tab::Tracks);
    assert!(app.account_to_follow().is_none());
}

#[test]
fn an_account_that_is_also_an_artist_is_followed_as_that_artist_too() {
    let mut app = on_her_page(ana_to_follow());
    let band = Favourable::Artist("ar-1".into());
    app.update(ana_followed(true, Some("ar-1")));
    assert!(app.is_favourite(&band));
    app.update(ana_followed(false, Some("ar-1")));
    assert!(!app.is_favourite(&band));
}

#[test]
fn a_follow_of_one_account_changes_no_other_s_page() {
    let mut app = on_her_page(ana_to_follow());
    app.update(Action::AccountFollowed {
        id: "bo".into(),
        name: "Bo".into(),
        artist: None,
        followed: true,
        refused: None,
    });
    let screen = drawn(&mut app);
    assert!(screen.contains("12 followers"), "{screen}");
    assert!(!screen.contains("Ana Lima   following"), "{screen}");
}

#[test]
fn a_second_f_asks_nothing_until_the_service_answered_the_first() {
    let mut app = on_her_page(ana_to_follow());
    let asks = |app: &mut App| matches!(key(app, KeyCode::Char('F')), Some(Action::ToggleFollow));
    assert!(asks(&mut app));
    // A second would say the same again, or overtake the first.
    assert!(!asks(&mut app));
    let screen = drawn(&mut app);
    let waiting = "Ana Lima: its change of follow is still on its way";
    assert!(screen.contains(waiting), "{screen}");
    // Her answer ends the wait for her, and for no one else.
    app.follows_asked.push("bo".into());
    app.update(ana_followed(true, None));
    assert_eq!(app.follows_asked, ["bo"]);
    assert!(asks(&mut app));

    // Turned down, it is said, the page is as it was and the key asks again.
    app.update(Action::AccountFollowed {
        id: "ana".into(),
        name: "Ana Lima".into(),
        artist: Some("ar-1".into()),
        followed: false,
        refused: Some("the service refused ana".into()),
    });
    let screen = drawn(&mut app);
    for said in ["Ana Lima   following", "13 followers", "refused ana"] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    assert!(!app.is_favourite(&Favourable::Artist("ar-1".into())));
    assert!(asks(&mut app));

    // What the last session was asked is not what the next one waits for.
    let again = crate::catalogue::Session::sample_with(Default::default());
    app.update(Action::SessionOpened(again));
    assert!(app.follows_asked.is_empty());
}

#[test]
fn a_page_that_can_be_followed_says_so_where_it_is_not_and_one_that_cannot_says_nothing() {
    let mut app = on_her_page(ana_to_follow());
    let screen = drawn(&mut app);
    assert!(screen.contains("Ana Lima   not following"), "{screen}");
    // Her own, or on a service that takes no follow: `F` is for the card.
    let mut app = on_ana_s_page();
    let screen = drawn(&mut app);
    let named = screen.lines().find(|line| line.contains("Ana Lima"));
    let named = named.unwrap_or_else(|| panic!("{screen}"));
    assert!(named.trim_end().ends_with("Ana Lima"), "{screen}");
}

#[test]
fn the_word_that_an_account_is_followed_stays_beside_a_name_too_long_for_its_line() {
    let page = AccountPage {
        name: "Ana ".repeat(40),
        followed: Some(true),
        ..ana()
    };
    let mut app = on_her_page(page);
    let screen = drawn_sized(&mut app, 80, 30);
    let named = screen.lines().find(|line| line.contains("Ana Ana"));
    let named = named.unwrap_or_else(|| panic!("{screen}"));
    assert!(named.trim_end().ends_with("…   following"), "{screen}");
}

#[test]
fn following_the_artist_an_account_also_is_says_so_on_the_account_s_page() {
    // As from that artist's own page, opened from the account's: one
    // follow for both on the services that say an account is an artist.
    let page = AccountPage {
        artist: Some("ar-1".into()),
        ..ana_to_follow()
    };
    let mut app = on_her_page(page);
    let artist = |following| Action::FollowChanged {
        what: Favourable::Artist("ar-1".into()),
        name: "Ana Lima".into(),
        following,
    };
    app.update(artist(true));
    let screen = drawn(&mut app);
    for said in ["Ana Lima   following", "13 followers"] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    app.update(artist(false));
    let screen = drawn(&mut app);
    for said in ["Ana Lima   not following", "12 followers"] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    // Another artist is not her.
    app.update(Action::FollowChanged {
        what: Favourable::Artist("ar-2".into()),
        name: "Bo".into(),
        following: true,
    });
    let screen = drawn(&mut app);
    assert!(screen.contains("12 followers"), "{screen}");
}

#[test]
fn a_page_asked_for_before_the_follow_was_taken_is_asked_for_again() {
    // It set out before the service took the follow and may say what was.
    let mut app = on_her_page(ana_to_follow());
    press(&mut app, KeyCode::Char('F'));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('@'));
    let early = open_request(&app);
    app.update(ana_followed(true, None));
    assert_ne!(open_request(&app), early);
    // The one that set out first is late, and what it says is not drawn.
    let page = Box::new(ana_to_follow());
    app.update(Action::AccountLoaded {
        request: early,
        page,
    });
    let screen = drawn(&mut app);
    assert!(!screen.contains("not following"), "{screen}");
    // A view waiting for anyone else is left to wait.
    press(&mut app, KeyCode::Esc);
    open_it(&mut app);
    press(&mut app, KeyCode::Char('@'));
    let hers = open_request(&app);
    app.update(Action::AccountFollowed {
        id: "bo".into(),
        name: "Bo".into(),
        artist: None,
        followed: true,
        refused: None,
    });
    assert_eq!(open_request(&app), hers);
}

#[test]
fn a_follow_taken_once_the_page_was_left_shows_on_the_way_back_to_it() {
    // A record of hers first, to go into.
    let page = AccountPage {
        followers: Some(12),
        followed: Some(false),
        ..ana()
    };
    let mut app = on_her_page(page);
    press(&mut app, KeyCode::Enter);
    app.update(ana_followed(true, None));
    press(&mut app, KeyCode::Esc);
    let screen = drawn(&mut app);
    for said in ["Ana Lima   following", "13 followers"] {
        assert!(screen.contains(said), "{said}:\n{screen}");
    }
    // Left the other way, it is ahead: let go, and said so once forward.
    press(&mut app, KeyCode::Esc);
    app.update(ana_followed(false, None));
    press(&mut app, KeyCode::Char(']'));
    let screen = drawn(&mut app);
    assert!(screen.contains("12 followers"), "{screen}");
    assert!(!screen.contains("Ana Lima   following"), "{screen}");
}
