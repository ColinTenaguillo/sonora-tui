//! The event loop: keys, ticks and replies become actions, actions become
//! state through [`App::update`], and whatever that state asks of the
//! network or the audio thread is spawned from here and reports back as
//! an action of its own.

use super::*;

/// What a playlist edit did: what the status says, the playlist it was
/// to, whether that is gone, and how many tracks it lost, counted in
/// place; none after an add, whose sizes are read back. A cover given or
/// taken off carries the one the playlist shows now.
#[derive(Debug, PartialEq)]
struct Edited {
    said: String,
    uuid: String,
    deleted: bool,
    count_delta: i32,
    cover: Option<Covered>,
}

/// The cover a playlist shows once one was `given` to it or taken off.
#[derive(Debug, PartialEq)]
struct Covered {
    shows: Option<String>,
    given: bool,
}

impl Edited {
    /// `said` of an edit to `uuid` that moved no count.
    fn of(said: impl Into<String>, uuid: impl Into<String>) -> Self {
        Self {
            said: said.into(),
            uuid: uuid.into(),
            deleted: false,
            count_delta: 0,
            cover: None,
        }
    }
}

/// The tail of every playlist edit: the playlists again when the list
/// itself changed -- made, renamed, deleted, or a batch added, which the
/// service may have left tracks out of -- then the word for the status
/// line. Tracks taken out only move a count, applied in place: the fetch
/// of every playlist was most of the wait. The folders, and the hearts,
/// which list every album and artist saved, say nothing of the edit and
/// come after the word. A refusal reads them all again too: part of a
/// long add, or the playlist made for it, may be in before the service
/// refused the rest. A session the service no longer takes signs out
/// instead, as a load does.
async fn finish_edit(
    client: &std::sync::Arc<crate::catalogue::Session>,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
    done: crate::catalogue::Result<Edited>,
) {
    match done {
        Ok(edited) => {
            let read = edited.count_delta == 0;
            if read {
                list_playlists(client, tx).await;
            }
            // After the reading: a service may list the old cover for a
            // while after it took the new one.
            if let Some(Covered { shows, given }) = edited.cover {
                let _ = tx.send(Action::PlaylistCovered {
                    uuid: edited.uuid.clone(),
                    cover: shows,
                    given,
                });
            }
            let _ = tx.send(Action::PlaylistEdited {
                message: edited.said,
                uuid: edited.uuid,
                deleted: edited.deleted,
                count_delta: edited.count_delta,
            });
            if read {
                read_outline(client, tx).await;
                load_favourite_ids(std::sync::Arc::clone(client), tx.clone()).await;
            }
        }
        Err(e) => {
            let expired = matches!(e, crate::catalogue::Error::Unauthorized);
            let _ = tx.send(Action::Error(e.to_string()));
            if expired {
                let _ = tx.send(from_session(client, Action::AskRefused));
            } else {
                read_playlists_again(client, tx).await;
            }
        }
    }
}

async fn read_playlists_again(
    client: &std::sync::Arc<crate::catalogue::Session>,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    read_playlists(client, tx).await;
    // The hearts too: a new playlist of the account's own is among its
    // favourites on TIDAL, and the grid draws it from this list, which was
    // still the one from sign-in.
    load_favourite_ids(std::sync::Arc::clone(client), tx.clone()).await;
}

/// `answer` as one of `client`'s, for `App::takes` to drop where that is no
/// longer the session signed in when it lands.
fn from_session(client: &std::sync::Arc<crate::catalogue::Session>, answer: Action) -> Action {
    Action::FromSession {
        from: std::sync::Arc::clone(client),
        answer: Box::new(answer),
    }
}

/// `answer` as one of the sign-in `sign_in`'s, dropped where that one is no
/// longer under way when it lands.
fn from_sign_in(sign_in: RequestId, answer: Action) -> Action {
    Action::FromSignIn {
        sign_in,
        answer: Box::new(answer),
    }
}

fn open_collection(
    app: &App,
    target: Collection,
    title: String,
    request: RequestId,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    // This used to fall out of here without a word, and a session that
    // expired while the app was running made every open do exactly
    // nothing: no request, no error, no line in the log.
    let Some(session) = &app.session else {
        tracing::warn!("cannot open a collection: there is no session");
        let _ = action_tx.send(Action::OpenFailed {
            request,
            message: "sign in again to open this".into(),
        });
        return;
    };
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    let skip_ai = !app.config.playback.ai;
    tokio::spawn(async move {
        let page = async {
            let replies = opened(&client, &target, &title, request, skip_ai).await;
            let album = replies.iter().find_map(|reply| match reply {
                Action::ArtistLoaded { page, .. } => Some(page.rail.clone()),
                _ => None,
            });
            for action in replies {
                let _ = tx.send(action);
            }
            // After the page, which is drawn without waiting for it.
            if let Some(Some(of)) = &album {
                if let Some(rail) = album_rail(&client, of, request).await {
                    let _ = tx.send(rail);
                }
            }
            album.is_some()
        };
        // Asked for beside the artist's page, so neither waits for the
        // other, and told after it.
        let similar = async {
            match &target {
                Collection::Artist(id) => similar_artists(&client, id, request).await,
                _ => None,
            }
        };
        let (up, similar) = tokio::join!(page, similar);
        if let Some(similar) = similar.filter(|_| up) {
            let _ = tx.send(similar);
        }
    });
}

/// What the loop is told of what the service lists under the songs of the
/// album whose page `request` opened.
async fn album_rail(
    client: &std::sync::Arc<crate::catalogue::Session>,
    of: &crate::catalogue::RailOf,
    request: RequestId,
) -> Option<Action> {
    let read = client.album_rail(of).await;
    let read = read.map(|rail| Action::AlbumRailRead { request, rail });
    after_page(client, read, "what is listed under an album")
}

/// What the loop is told of the artists similar to the artist `id`, whose
/// page `request` opened.
async fn similar_artists(
    client: &std::sync::Arc<crate::catalogue::Session>,
    id: &str,
    request: RequestId,
) -> Option<Action> {
    let read = client.similar_artists(id).await;
    let read = read.map(|artists| Action::SimilarArtistsRead { request, artists });
    after_page(client, read, "the similar artists")
}

/// What the loop is told of a part of a page read once the page is up. A
/// session the service no longer takes signs out; any other failure leaves
/// the page as it is, with a line in the log.
fn after_page(
    client: &std::sync::Arc<crate::catalogue::Session>,
    read: crate::catalogue::Result<Action>,
    part: &str,
) -> Option<Action> {
    match read {
        Ok(told) => Some(told),
        Err(crate::catalogue::Error::Unauthorized) => {
            Some(from_session(client, Action::SessionExpired))
        }
        Err(error) => {
            tracing::warn!("{part} did not come: {error}");
            None
        }
    }
}

/// What the loop is told once `target` is fetched for the view waiting on
/// `request`: its tracks, or the page it is, or the error it failed with.
/// A radio leaves out the songs made by AI where `skip_ai` asks for it.
async fn opened(
    client: &std::sync::Arc<crate::catalogue::Session>,
    target: &Collection,
    title: &str,
    request: RequestId,
    skip_ai: bool,
) -> Vec<Action> {
    let tracks = |tracks| vec![Action::CollectionLoaded { request, tracks }];
    let page = |page| {
        let page = Box::new(page);
        vec![Action::ArtistLoaded { request, page }]
    };
    let replies = match target {
        Collection::Playlist(uuid) => client.playlist_tracks(uuid).await.map(tracks),
        Collection::ArtistTracks(id) => client.artist_tracks(id).await.map(tracks),
        Collection::CollectionRadio { seed, id } => client
            .collection_radio(*seed, id, skip_ai)
            .await
            .map(tracks),
        Collection::Station(id) => client.station(id, skip_ai).await.map(tracks),
        // An album is a page of its own, the artist's shape: its tracks
        // and, under them, the rows the web draws -- more by the
        // artist, other versions, related records.
        Collection::Album(id) => client.album_page(id, title).await.map(page),
        Collection::Song(id) => client.song(id).await.map(|page| {
            let page = Box::new(page);
            vec![Action::SongLoaded { request, page }]
        }),
        // An artist is a page of its own — three sections rather than
        // one list — so it comes back as its own reply.
        Collection::Artist(id) => client.artist_page(id).await.map(page),
        Collection::Radio(seed) => client
            .radio(seed, skip_ai)
            .await
            .map(|radio| tuned(seed, request, radio)),
        // A genre, a mood or a decade is a page of rows, not a list of
        // tracks — the same shape Explore itself is, so it comes back
        // as its own reply and takes the pane.
        Collection::Page { title, path } => client.page_of_rows(path).await.map(|home| {
            vec![Action::PageLoaded {
                request,
                title: title.clone(),
                home: Box::new(home),
            }]
        }),
        // An account's page is one as well, under who they are.
        Collection::User(id) => client.account_page(id).await.map(|page| {
            let page = Box::new(page);
            vec![Action::AccountLoaded { request, page }]
        }),
        // A home row in full is a page of rows too, under the name the
        // service gives it.
        Collection::Shelf(id) => client.shelf_page(id).await.map(|(title, home)| {
            let home = Box::new(home);
            vec![Action::PageLoaded {
                request,
                title,
                home,
            }]
        }),
        // The row knew the track and not its album or artist: the track
        // names them, and what it names takes the view as `OpenTarget`,
        // which is fetched in its turn.
        Collection::TrackAlbum(id) | Collection::TrackArtist(id) => {
            let album = matches!(target, Collection::TrackAlbum(_));
            client.track(id).await.map(|t| named_by(&t, album, request))
        }
        // Drawn from the folders already read: there is nothing to ask.
        Collection::Folder(_) => Ok(Vec::new()),
        Collection::People { account, following } => {
            people_of(client, (account, *following), request).await
        }
    };
    replies.unwrap_or_else(|error| vec![failed(client, request, error)])
}

/// The first page of the accounts around `account`, those it follows or
/// those who follow it, for the list `request` opened.
async fn people_of(
    client: &std::sync::Arc<crate::catalogue::Session>,
    (account, following): (&str, bool),
    request: RequestId,
) -> crate::catalogue::Result<Vec<Action>> {
    let (cards, feed) = client.people(account, following).await?;
    Ok(vec![people_read(request, cards, feed)])
}

/// A page of a list of people as the loop is told of it: the listing
/// goes with it while more may follow, which a page of no one ends.
fn people_read(
    request: RequestId,
    cards: Vec<crate::domain::Card>,
    feed: crate::catalogue::PeopleFeed,
) -> Action {
    let more = (!cards.is_empty()).then_some(feed);
    Action::PeopleRead {
        request,
        cards,
        more,
    }
}

/// The next page of the list of people `request` opened. Why it did not
/// come is said where the listing is this session's, as for an artist's
/// singles, and the list then ends where it is.
fn read_people(
    app: &App,
    request: RequestId,
    feed: &crate::catalogue::PeopleFeed,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let client = app.session.clone().filter(|session| session.lists(feed));
    let (feed, tx) = (feed.clone(), action_tx.clone());
    tokio::spawn(async move {
        let (cards, failure) = feed.next().await;
        let _ = tx.send(people_read(request, cards, feed));
        if let (Some(client), Some(error)) = (client, failure) {
            let _ = tx.send(refusal(&client, error));
        }
    });
}

/// What the loop is told of the radio built on `seed`: its tracks, and
/// first its name where the service keeps it as a playlist, which is what
/// `F` then saves; a radio with no name still plays.
fn tuned(
    seed: &crate::domain::TrackId,
    request: RequestId,
    (tracks, playlist): (Vec<crate::domain::Track>, Option<String>),
) -> Vec<Action> {
    let named = playlist.map(|playlist| Action::RadioNamed {
        seed: seed.clone(),
        playlist,
    });
    named
        .into_iter()
        .chain([Action::CollectionLoaded { request, tracks }])
        .collect()
}

/// What the loop is told of a fetch for the view waiting on `request`
/// that failed: a session the service no longer takes signs out, and
/// anything else is said, and ends that wait.
fn failed(
    client: &std::sync::Arc<crate::catalogue::Session>,
    request: RequestId,
    error: crate::catalogue::Error,
) -> Action {
    match error {
        crate::catalogue::Error::Unauthorized => from_session(client, Action::SessionExpired),
        error => Action::OpenFailed {
            request,
            message: error.to_string(),
        },
    }
}

/// The album or the artist `track` names, as the view waiting on `request`
/// is to take it; said when the track names none, which ends that wait.
/// Several artists are asked about, and the wait gives way.
fn named_by(track: &crate::domain::Track, album: bool, request: RequestId) -> Vec<Action> {
    if !album && track.artists.len() > 1 {
        let artists = track.artists.clone();
        return vec![Action::ArtistsCredited { request, artists }];
    }
    let found = if album {
        album_of(track)
    } else {
        artist_of(track)
    };
    let Some((target, title)) = found else {
        let wanted = if album { "album" } else { "artist" };
        let message = format!("{} names no {wanted}", track.title);
        return vec![Action::OpenFailed { request, message }];
    };
    // The track's own artist and sleeve head an album; an artist's page
    // brings its own picture.
    let (subtitle, cover) = if album {
        (track.artist.clone(), track.cover.clone())
    } else {
        (String::new(), None)
    };
    vec![Action::OpenTarget {
        request,
        target,
        title,
        subtitle,
        cover,
    }]
}

/// The tracks of the album or playlist `e` or `E` queues, which its card
/// does not carry.
///
/// Always answered: what was asked to queue after it waits on the answer.
fn queue_collection(
    app: &App,
    request: RequestId,
    target: &crate::shell::Queueable,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = &app.session else {
        let tracks = Err("not signed in".to_string());
        let _ = action_tx.send(Action::CollectionQueued { request, tracks });
        return;
    };
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    let target = target.clone();
    tokio::spawn(async move {
        let fetch = tracks_of(&client, &target);
        let tracks = tokio::time::timeout(QUEUE_FETCH_LIMIT, fetch)
            .await
            .unwrap_or_else(|_| Err(crate::catalogue::Error::Other("no answer in time".into())));
        for action in queued(&client, request, tracks) {
            let _ = tx.send(action);
        }
    });
}

/// The tracks of every playlist of a folder, read at once, for `z` to
/// play: one that fails or does not answer in time is left out rather
/// than failing the lot, and their order does not matter, as they are
/// shuffled. With no track from the others, its failure is the answer: the
/// folder is not known to be empty. A session the service no longer takes
/// is the answer whatever was read before, as nothing of it would play, and
/// signs out, as a load does.
fn gather_folder(
    app: &App,
    request: RequestId,
    name: &str,
    playlists: &[String],
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let (name, playlists) = (name.to_owned(), playlists.to_vec());
    // Answered all the same, or `z` would wait on it for good.
    let Some(session) = &app.session else {
        let tracks = Err("not signed in".to_string());
        let _ = action_tx.send(Action::FolderGathered {
            request,
            name,
            tracks,
        });
        return;
    };
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    tokio::spawn(async move {
        let client = &client;
        let reads = playlists.iter().map(|uuid| async move {
            let read = tokio::time::timeout(QUEUE_FETCH_LIMIT, client.playlist_tracks(uuid))
                .await
                .unwrap_or_else(|_| {
                    Err(crate::catalogue::Error::Other("no answer in time".into()))
                });
            (uuid, read)
        });
        let (mut tracks, mut failed, mut expired) = (Vec::new(), None, false);
        for (uuid, read) in futures::future::join_all(reads).await {
            match read {
                Ok(read) => tracks.extend(read),
                Err(e) => {
                    tracing::warn!("cannot read {uuid} in {name}: {e}");
                    expired |= matches!(e, crate::catalogue::Error::Unauthorized);
                    failed = Some(e.to_string());
                }
            }
        }
        let tracks = match failed {
            Some(why) if expired || tracks.is_empty() => Err(why),
            _ => Ok(tracks),
        };
        let _ = tx.send(Action::FolderGathered {
            request,
            name,
            tracks,
        });
        if expired {
            let _ = tx.send(from_session(client, Action::AskRefused));
        }
    });
}

/// How long the tracks of an album or a playlist to queue are waited for.
/// Long enough for a playlist of thousands read a page at a time; a fetch
/// that never answers would hold everything asked to queue after it.
const QUEUE_FETCH_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

async fn tracks_of(
    client: &crate::catalogue::Session,
    target: &crate::shell::Queueable,
) -> crate::catalogue::Result<Vec<crate::domain::Track>> {
    match target {
        crate::shell::Queueable::Album(id) => client.album_tracks(id).await,
        crate::shell::Queueable::Playlist(uuid) => client.playlist_tracks(uuid).await,
    }
}

/// What the loop is told of tracks fetched to queue, always with an answer
/// to `request`; a session the service no longer takes signs out too, as
/// a load does.
fn queued(
    client: &std::sync::Arc<crate::catalogue::Session>,
    request: RequestId,
    tracks: crate::catalogue::Result<Vec<crate::domain::Track>>,
) -> Vec<Action> {
    let expired = matches!(tracks, Err(crate::catalogue::Error::Unauthorized));
    let tracks = tracks.map_err(|e| e.to_string());
    let answer = Action::CollectionQueued { request, tracks };
    if expired {
        vec![answer, from_session(client, Action::AskRefused)]
    } else {
        vec![answer]
    }
}

/// Fetch a track's stream and hand it to the player.
///
/// Shared by starting a track by hand and by the queue moving on, so the two
/// cannot drift: the bar is filled in from what is known now, and the
/// response says what was actually delivered.
fn start_track(
    app: &mut App,
    track: Option<crate::domain::Track>,
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    let from = app.starts_at();
    start_track_from(app, track, from, cmd_tx);
}

/// `start_track`, from `from` along the track rather than from its top.
fn start_track_from(
    app: &mut App,
    track: Option<crate::domain::Track>,
    from: Duration,
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    load_track(app, track, (from, true), cmd_tx);
}

/// `track` in the bar and on the engine, `from` along it, playing or held
/// there until play is pressed.
fn load_track(
    app: &mut App,
    track: Option<crate::domain::Track>,
    (from, playing): (Duration, bool),
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    // Nothing plays signed out: there is no engine to ask.
    let Some(mut track) = track.filter(|_| app.session.is_some()) else {
        return;
    };
    // What the user allows. Both paths into playback come through here, so a
    // blocked track cannot be reached by starting one by hand and then
    // letting the queue run on past it.
    if app.refused(&track) {
        return;
    }
    let service = app.session.as_ref().map(|s| s.slug().to_owned());
    let station = crate::catalogue::Session::is_station(&track.id);
    track.service = service.filter(|_| !station);
    // A station is heard where it is on air now, however long a Session has
    // had it on.
    let from = if station { Duration::ZERO } else { from };
    // Remembered as it starts rather than as it ends: a track skipped half
    // way through is still one the user heard and may want to name later.
    if let Some(moved) = app.queue.remember(&track) {
        // The cursor of the history stays on its song, wherever that went.
        // On the newest it stays there: one left open goes on showing what
        // plays.
        let last = app.queue.history().count().saturating_sub(1);
        let lit = &mut app.history_list.selected;
        if *lit > 0 {
            *lit = moved.row(*lit).min(last);
        }
    }
    app.tally.starts += 1;
    app.keep_history();
    // The home page's row of what was played lately follows the history.
    app.compose_home();
    // One queued since may have told what signs its cover.
    app.cover_keys.sign(&mut track);
    // The engine fetches the stream itself and reports back as events: a
    // rejected session as `SessionExpired`, anything else as `Failed`.
    share_queue(app, cmd_tx);
    let load = match (playing, from.is_zero()) {
        (true, true) => crate::playback::Cmd::Play(track.id.clone()),
        (true, false) => crate::playback::Cmd::PlayAt(track.id.clone(), from),
        (false, _) => crate::playback::Cmd::PausedAt(track.id.clone(), from),
    };
    let _ = cmd_tx.send(load);
    if !playing {
        // No start will say that the track before it was left, nor where
        // this one is.
        app.settle_listen(app.now_playing.position, music::Cause::Skipped);
        app.now_playing.place(from);
    }
    // What the stream of an earlier load said is not this one's.
    app.stream_length = None;
    app.forget_line_up();
    app.now_playing.track = Some(track);
    app.now_playing.playing = playing;
    app.unloaded = false;
    app.starting = Some(from);
    // Discord's clock starts again with it, even for a track played again.
    app.presence_shown = None;
    app.retuned = false;
    // Kept as each track starts as well as on the way out, which a crash or
    // a power cut has none of.
    app.goes_on = app.left_at.take().is_some_and(|(_, at)| at == from) && !from.is_zero();
    app.keep_queue();
}

/// The track chosen started, which one the service refuses never does: one
/// play more of it. A station is tuned in to, not a song played.
fn count_play(app: &mut App) {
    let service = app.session.as_ref().map(|session| session.slug());
    let track = app.now_playing.track.as_ref().map(|track| &track.id);
    let song = track.filter(|id| !crate::catalogue::Session::is_station(id));
    if app.goes_on {
        return;
    }
    if let Some((service, song)) = service.zip(song) {
        let now = crate::catalogue::unix_now();
        app.plays.count(service, song, now);
    }
}

/// The app a config opens on, before anything is spawned: the keys, the
/// colours, and each thing either of them could not read, held for the
/// status line until a session is up.
fn app_for(config: &crate::config::Config) -> App {
    // What the user rebound, and what could not be read. A typo names an
    // action that does nothing, which is worth saying rather than leaving
    // the user to wonder why their key is dead.
    let (keys, mut problems) = keymap::Keymap::from_config(&config.keys);
    for problem in &problems {
        tracing::warn!("keys: {problem}");
    }

    // The colours, the same way: a theme that cannot be read costs the
    // colours it names and is said out loud, rather than stopping the app.
    let (palette, colour_problems) = theme::Palette::from_config(&config.ui);
    for problem in &colour_problems {
        tracing::warn!("theme: {problem}");
    }
    problems.extend(colour_problems);

    let mut app = App {
        config: config.clone(),
        config_path: crate::config::paths::config_file(),
        config_saved: config.clone(),
        keymap: keys,
        palette,
        ..App::default()
    };
    // Said once a session is in, as the sign-in screen covers the line.
    for problem in problems {
        app.tell(format!("config: {problem}"));
    }
    app
}

/// Resume an existing session rather than making the user log in again.
///
/// Every branch below logs what it decided. Without that, a spurious
/// sign-out is indistinguishable from a missing file, an unreadable one,
/// or a token judged expired — which cost several rounds of guessing.
fn resume_session(
    app: &mut App,
    config: &crate::config::Config,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    match crate::catalogue::provider_for(config) {
        Ok(provider) => resume_kept(app, provider, action_tx),
        Err(e) => {
            tracing::error!("could not set up the provider: {e:#}");
            app.login = login::LoginState::Failed(format!("{e:#}"));
        }
    }
}

/// The sign-in `provider` keeps, resumed in its own task with the login
/// screen up meanwhile: a server that is down may never answer, and Esc or
/// Tab gives up on it. With none kept, that screen asks for one, as it does
/// where the config now names another server or another user: the account
/// changed in the file would go on being opened, and its old address sent
/// its token.
fn resume_kept(
    app: &mut App,
    provider: std::sync::Arc<dyn crate::catalogue::Provider>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let name = provider.label();
    app.provider = Some(std::sync::Arc::clone(&provider));
    if !app.keeps_sign_in() {
        let whose = match provider.stored() {
            true => "another account's",
            false => "no",
        };
        tracing::info!("{whose} stored {name} session; showing the login screen");
        app.login = app.login_prompt();
        return;
    }
    app.login = login::LoginState::Busy(format!("Contacting {name}…"));
    let (asking, tx) = (app.start_signing_in(), action_tx.clone());
    let task = tokio::spawn(async move {
        let _ = tx.send(resumed(provider, asking).await);
    });
    app.login_task = Some(task.abort_handle());
}

/// What the loop is told of the sign-in `provider` keeps. Never another
/// sign-in in its place, as Enter starts: that opens the browser, which
/// starting the app must not.
async fn resumed(
    provider: std::sync::Arc<dyn crate::catalogue::Provider>,
    asking: RequestId,
) -> Action {
    let name = provider.label();
    match provider.restore().await {
        Ok(Some(session)) => {
            tracing::info!("resuming the stored {name} session");
            let session = crate::catalogue::Session::open(provider, session);
            from_sign_in(asking, Action::SessionOpened(std::sync::Arc::new(session)))
        }
        Ok(None) => {
            tracing::info!(
                "the stored {name} session is no longer taken; showing the login screen"
            );
            from_sign_in(asking, Action::AskPassword)
        }
        // Not forgotten: a launch on a bad network lands here with a
        // perfectly good token on disk, and Enter tries it again.
        Err(e) => {
            tracing::warn!("the stored {name} session could not be resumed: {e:#}");
            Action::SignInFailed {
                sign_in: asking,
                message: format!("{e:#}"),
            }
        }
    }
}

/// What the last run played, so the history is not blank on every
/// start: a track heard yesterday is one the user may want to name.
fn restore_history(app: &mut App) {
    app.history_file = crate::config::paths::history_file();
    let kept = crate::catalogue::cover_sign_ins();
    app.cover_keys = crate::playback::CoverKeys::kept(kept);
    // Tells which of its covers are at an address their server has left.
    app.subsonic_kept_at = crate::catalogue::kept_subsonic_server();
    crate::catalogue::trust_kept_servers();
    if let Some(path) = &app.history_file {
        app.queue
            .restore_history(crate::playback::load_history(path, &app.cover_keys));
    }
}

/// How often each song was played, for its page to say.
fn restore_plays(app: &mut App) {
    if let Some(file) = crate::config::paths::plays_file() {
        app.plays = crate::playback::Plays::open(file);
    }
}

/// `file` picked out in the file manager, or its folder opened where
/// there is no one way to ask for that. Off the loop, until the file
/// manager has taken it.
fn show_in_folder(file: std::path::PathBuf) {
    tokio::task::spawn_blocking(move || {
        // What it prints is kept, or it would be written over the screen.
        #[cfg(target_os = "macos")]
        let shown = in_finder(&file)
            .output()
            .and_then(|done| match done.status.success() {
                true => Ok(()),
                false => Err(std::io::Error::other(
                    String::from_utf8_lossy(&done.stderr).into_owned(),
                )),
            });
        // Explorer reads its own command line, the path quoted after the
        // comma, which quoting the argument whole would hide from it. It
        // ends on an error even where it opened.
        #[cfg(windows)]
        let shown = {
            use std::os::windows::process::CommandExt;
            let select = format!("/select,\"{}\"", file.display());
            std::process::Command::new("explorer")
                .raw_arg(select)
                .output()
        };
        #[cfg(not(any(target_os = "macos", windows)))]
        let shown = open::that_detached(file.parent().unwrap_or(&file));
        if let Err(e) = shown {
            tracing::warn!("could not show {} in its folder: {e}", file.display());
        }
    });
}

/// What picks `file` out in the Finder. After `--`, or `open` takes a path
/// that starts with a dash for one of its options.
#[cfg(target_os = "macos")]
fn in_finder(file: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command.args(["-R", "--"]).arg(file);
    command
}

/// How the views were left, from beside the config. Here and not in
/// `app_for`, which tests call: opening it writes it on a first start, and
/// on Windows the tests run in the user's own home.
fn restore_state(app: &mut App, config: &crate::config::Config) {
    app.state_path = crate::config::paths::state_file();
    if let Some(path) = &app.state_path {
        app.state = crate::state::State::open(path, config);
    }
}

/// The scrobbling services the config names, as the app starts: the
/// accounts kept from the last run take listens at once, and the services
/// left are linked.
fn link_scrobblers(app: &mut App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let config = &app.config.scrobble;
    if crate::scrobble::configured(config) {
        let kept = crate::scrobble::kept(config, app.scrobble_file.as_deref());
        let left = crate::scrobble::unlinked(config, &kept);
        link_each(app, left, action_tx);
        // What the last run could not send goes at once too.
        for l in &kept {
            app.scrobble_outbox.send_waiting(l.service.id());
        }
        app.scrobble_to(kept);
    }
}

/// The services of these ids, linked off the main thread, each told as soon
/// as it answers. One after the other, and never beside a linking still under
/// way: Last.fm and Libre.fm wait for the browser on the same port.
fn link_each(
    app: &mut App,
    services: Vec<&'static str>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(task) = app.link_task.take() {
        task.abort();
    }
    app.link_refusals.clear();
    let (scrobble, tx) = (app.config.scrobble.clone(), action_tx.clone());
    // An account that was being replaced goes with the linking stopped here:
    // listens would go on to it, which the config names no more, for the
    // rest of the run.
    let stopped = std::mem::replace(&mut app.linking, services.clone());
    let linked = app.scrobblers.len();
    app.scrobblers.retain(|l| {
        let id = l.service.id();
        let replaced = stopped.contains(&id) && !crate::scrobble::stands(&scrobble, l);
        services.contains(&id) || !replaced
    });
    if app.scrobblers.len() < linked {
        // The next answer may write nothing, as half of a pair links nothing,
        // and the old token would stay in the file.
        crate::scrobble::store(app.scrobble_file.as_deref(), &app.scrobblers);
    }
    let task = tokio::spawn(async move {
        for id in services {
            let answer = crate::scrobble::link(&scrobble, id).await;
            let _ = tx.send(Action::ScrobblerLinked(id, answer));
        }
    });
    app.link_task = Some(task.abort_handle());
}

/// Cover art. Detection ran before the terminal was put into raw mode —
/// it queries stdout and reads stdin, so it cannot happen from in here.
fn attach_artwork(
    app: &mut App,
    picker: ratatui_image::picker::Picker,
) -> tokio::sync::mpsc::UnboundedReceiver<artwork::Loaded> {
    let (art_tx, art_rx) = tokio::sync::mpsc::unbounded_channel();
    // Cards are sized from the terminal's own cell, which the picker
    // measured while probing for an image protocol. Without this they
    // assume a cell exactly twice as tall as it is wide and a cover fills
    // only part of its card on everything else.
    let cell = picker.font_size();
    carousel::set_cell_size(cell.width, cell.height);
    tracing::info!(
        "terminal cell is {}x{}px, cards are {} columns",
        cell.width,
        cell.height,
        carousel::card_width()
    );
    app.artwork = Some(artwork::Artwork::with_picker(picker, art_tx));
    art_rx
}

/// Under tmux, tell the loop when a terminal first shows the app.
///
/// Kitty keeps a picture it was sent, so each cover is sent once, and a
/// terminal that attaches later shows blank cards until they are sent
/// again. tmux tells the pane nothing of an attach (there is no resize
/// when the size is the same), so the session's clients are read every
/// two seconds. One that attached on another window counts when it
/// switches to the app's: tmux passes a picture only to the terminals
/// showing the pane. Half blocks are plain cells, which tmux draws for
/// the new terminal itself.
fn watch_attaches(pictures: bool, tx: tokio::sync::mpsc::UnboundedSender<Action>) {
    let Some(pane) = std::env::var_os("TMUX_PANE").filter(|_| pictures) else {
        return;
    };
    std::thread::spawn(move || watch(Duration::from_secs(2), || tmux_clients(&pane), &tx));
}

/// Read the clients every `period`, as process ids and whether each shows
/// the app, and tell the loop each time one shows it that had not since
/// it attached, until the loop is gone. Those of the first reading are
/// the terminals the covers are drawn on.
fn watch(
    period: Duration,
    mut clients: impl FnMut() -> Option<Vec<(String, bool)>>,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    // Those still attached that have shown the app since they attached.
    let mut viewers: Option<Vec<String>> = None;
    while !tx.is_closed() {
        if let Some(now) = clients() {
            let had = viewers.unwrap_or_else(|| shows(&now, &[]));
            let have = shows(&now, &had);
            if have.iter().any(|pid| !had.contains(pid)) {
                let _ = tx.send(Action::TerminalAttached);
            }
            viewers = Some(have);
        }
        std::thread::sleep(period);
    }
}

/// Quit as `q` does once the system ends the app, its terminal closed or
/// the machine shut down: what is kept on the way out is kept then too.
async fn quit_when_told(tx: tokio::sync::mpsc::UnboundedSender<Action>) {
    #[cfg(unix)]
    let told = async {
        use tokio::signal::unix::{signal, SignalKind};
        let mut closed = signal(SignalKind::hangup())?;
        let mut ended = signal(SignalKind::terminate())?;
        tokio::select! {
            _ = closed.recv() => {}
            _ = ended.recv() => {}
        }
        std::io::Result::Ok(())
    };
    #[cfg(windows)]
    let told = async {
        use tokio::signal::windows::{ctrl_close, ctrl_shutdown};
        let (mut closed, mut ended) = (ctrl_close()?, ctrl_shutdown()?);
        tokio::select! {
            _ = closed.recv() => {}
            _ = ended.recv() => {}
        }
        std::io::Result::Ok(())
    };
    match told.await {
        Ok(()) => {
            let _ = tx.send(Action::Quit);
        }
        Err(e) => tracing::warn!("not told when the terminal closes: {e}"),
    }
}

/// The clients in `now` that show the app or are among `had`.
fn shows(now: &[(String, bool)], had: &[String]) -> Vec<String> {
    now.iter()
        .filter(|(pid, at)| *at || had.contains(pid))
        .map(|(pid, _)| pid.clone())
        .collect()
}

/// The clients of the session `pane` is in, as `showing` reads them.
fn tmux_clients(pane: &std::ffi::OsStr) -> Option<Vec<(String, bool)>> {
    let out = std::process::Command::new("tmux")
        .args(["display", "-p", "-t"])
        .arg(pane)
        .args([
            "#{window_id}",
            ";",
            "list-clients",
            "-F",
            "#{client_pid} #{window_id}",
            "-t",
        ])
        .arg(pane)
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(showing(&String::from_utf8_lossy(&out.stdout)))
}

/// tmux's answer: the app's window, then a line per client with its
/// process id and the window it shows. Read as the process id, which is
/// new when a terminal detaches and attaches again, and whether that
/// window is the app's.
fn showing(answer: &str) -> Vec<(String, bool)> {
    let mut lines = answer.lines();
    let app = lines.next().unwrap_or_default();
    lines
        .filter_map(|line| line.split_once(' '))
        .map(|(pid, window)| (pid.to_owned(), window == app))
        .collect()
}

/// From one frame to the next, at about thirty a second.
const FRAME: Duration = Duration::from_millis(33);

/// The clock the loop redraws by. A missed tick is skipped, as nothing
/// counts them: tokio makes up for each one otherwise, and after a night
/// asleep on Windows, where its clock runs on, that is near a million
/// frames drawn back to back.
fn ticker() -> tokio::time::Interval {
    let mut ticker = tokio::time::interval(FRAME);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticker
}

/// The next tick of `ticker`. The one after it is put off while nothing
/// plays: the spectrum is still then, and the app at rest has nothing to
/// draw thirty times a second.
async fn tick(ticker: &mut tokio::time::Interval, app: &App) {
    // Less than the 125 ms each frame of a waiting message's spinner is up,
    // or some would never be drawn. Two of these outlast the 180 ms the
    // cursor rests on a card before its page is read ahead.
    const IDLE: Duration = Duration::from_millis(100);
    ticker.tick().await;
    if !app.now_playing.playing {
        ticker.reset_after(IDLE);
    }
}

/// Everything the loop waits on for its next action.
struct Inputs {
    events: EventStream,
    ticker: tokio::time::Interval,
    action_rx: tokio::sync::mpsc::UnboundedReceiver<Action>,
    playback_rx: tokio::sync::mpsc::UnboundedReceiver<crate::playback::PlaybackEvent>,
    art_rx: tokio::sync::mpsc::UnboundedReceiver<artwork::Loaded>,
}

impl Inputs {
    /// Whichever comes first, as an action, or nothing when what came
    /// changes no state.
    async fn next(&mut self, app: &mut App) -> Option<Action> {
        tokio::select! {
            _ = tick(&mut self.ticker, app) => Some(Action::Tick),
            Some(action) = self.action_rx.recv() => Some(action),
            Some(event) = self.playback_rx.recv() => Some(Action::Playback(event)),
            Some(loaded) = self.art_rx.recv() => cover_loaded(app, loaded),
            action = next_terminal_action(&mut self.events) => Some(action),
        }
    }
}

/// The next event of the terminal that is an action; its end is `Quit`.
/// Those that are none, a move of the pointer or a key let go, are passed
/// over here: each woke the loop for a frame it changed nothing in.
async fn next_terminal_action(events: &mut EventStream) -> Action {
    loop {
        if let Some(action) = terminal_action(events.next().await) {
            return action;
        }
    }
}

/// Wait for the `next` input, or take the one `held` over from the turn
/// before, and `apply` it, with those already waiting behind it that can
/// share its frame: the wheel sends a key for each line, a cookie pasted
/// one for each letter. Not for longer than a `FRAME`, however fast they
/// come. The first that cannot is given back, for the turn after.
async fn take_waiting(
    app: &mut App,
    held: Option<Action>,
    mut next: impl AsyncFnMut(&mut App) -> Option<Action>,
    mut apply: impl FnMut(&mut App, Option<Action>),
) -> Option<Action> {
    let mut input = match held {
        Some(held) => Some(held),
        None => next(app).await,
    };
    if !shares_a_frame(app, &input) {
        apply(app, input);
        return None;
    }
    let until = tokio::time::Instant::now() + FRAME;
    loop {
        apply(app, input);
        if tokio::time::Instant::now() >= until {
            return None;
        }
        input = tokio::select! {
            biased;
            input = next(app) => input,
            () = std::future::ready(()) => return None,
        };
        if !shares_a_frame(app, &input) {
            return input;
        }
    }
}

/// Whether `input` can share a frame with others like it: a step along a
/// list, a letter typed into a box, or what is neither a key nor an answer,
/// as a cover. Any other has one drawn before it and after, as many keys go
/// by what the last one settled: `O` by the columns a list had room for,
/// `j` by the cards across a grid that `B` has just widened.
fn shares_a_frame(app: &App, input: &Option<Action>) -> bool {
    use KeyCode::{Backspace, Char, Down, Up};
    let key = match input {
        None | Some(Action::Tick | Action::Playback(_)) => return true,
        // The question about Widevine is no box to type in: a letter answers
        // it or scrolls Google's terms.
        Some(Action::Key(key)) if !app.cdm.asking() => key.code,
        Some(_) => return false,
    };
    if app.keys_are_spoken_for() && matches!(key, Char(_) | Backspace) {
        return true;
    }
    // A text scrolls on from the row it was drawn at.
    let text = app.list_is_covered() || app.showing() == super::Showing::Song;
    !text && matches!(app.keymap.resolve(key), Char('j' | 'k') | Down | Up)
}

/// Not an Action: nothing about app state changes, the cache just gains a
/// decoded cover for the next frame.
fn cover_loaded(app: &mut App, loaded: artwork::Loaded) -> Option<Action> {
    if let Some(art) = app.artwork.as_mut() {
        art.insert(loaded);
    }
    None
}

fn terminal_action(maybe_event: Option<std::io::Result<Event>>) -> Option<Action> {
    match maybe_event {
        // Windows emits both press and release; without this filter
        // every keystroke counts twice.
        Some(Ok(Event::Key(key))) if key.is_press() => Some(Action::Key(key)),
        Some(Ok(Event::Resize(..))) => Some(Action::Resized),
        Some(Ok(Event::Mouse(mouse))) => mouse_action(mouse),
        Some(Ok(_)) => None,
        Some(Err(e)) => Some(Action::Error(e.to_string())),
        None => Some(Action::Quit),
    }
}

/// The mouse asked of the terminal once the app is signed in, and given
/// back when it is not, `captured` saying which the terminal was last
/// told: on the sign-in screen a drag copies the address to authorise at,
/// which can be the only way to the page.
fn follow_mouse(out: &mut impl std::io::Write, app: &App, captured: &mut bool) {
    let wanted = app.session.is_some();
    if *captured == wanted {
        return;
    }
    *captured = wanted;
    if let Err(error) = screen::capture_mouse(out, wanted) {
        tracing::warn!("could not ask the terminal for the mouse: {error}");
    }
}

/// A click of the left button, or the wheel as the arrow keys, which
/// terminals send for it while they keep the mouse.
fn mouse_action(mouse: crossterm::event::MouseEvent) -> Option<Action> {
    use crossterm::event::{MouseButton, MouseEventKind};
    let arrow = |code: KeyCode| Some(Action::Key(code.into()));
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => Some(Action::Click(
            ratatui::layout::Position::new(mouse.column, mouse.row),
        )),
        MouseEventKind::ScrollDown => arrow(KeyCode::Down),
        MouseEventKind::ScrollUp => arrow(KeyCode::Up),
        _ => None,
    }
}

/// Where the side effects of an action go: back to the loop as actions of
/// their own, or to the audio thread as commands.
struct Outlets {
    action_tx: tokio::sync::mpsc::UnboundedSender<Action>,
    cmd_tx: std::sync::mpsc::Sender<crate::playback::Cmd>,
}

/// How the app ended, for `main` to act on once the terminal is back.
#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    Quit,
    /// The user said yes to a newer release: run the updater, start again.
    Update,
}

pub async fn run(
    terminal: &mut screen::Terminal,
    picker: ratatui_image::picker::Picker,
) -> anyhow::Result<Exit> {
    let config = crate::config::Config::load()?;
    // Before the first frame: the icons are read as the screen is drawn, so
    // setting this afterwards would open the app on the wrong set.
    icons::set_nerd_font(config.ui.nerd_font);

    let mut app = app_for(&config);
    // The engine reads the shared equaliser from its first frame, and opens
    // on the output the config names.
    app.apply_equalizer();
    choose_output(&config.audio);
    restore_history(&mut app);
    app.queue_file = crate::config::paths::queue_file();
    if let Some(file) = &app.queue_file {
        crate::playback::give_back(file);
        crate::playback::bare_files(file);
    }
    restore_plays(&mut app);
    restore_state(&mut app, &config);
    // Kept whether or not an account is linked yet: one linked later from
    // Settings takes what an earlier run left.
    app.scrobble_outbox.backlog = crate::scrobble::Backlog::kept();
    app.scrobble_file = crate::config::paths::scrobble_file();
    let (action_tx, action_rx) = tokio::sync::mpsc::unbounded_channel::<Action>();
    // Before the kept sign-in is resumed: a check the service asks for on
    // the way fails at once while none is served. Never behind a proxy,
    // which the window would not go through.
    if !app.behind_proxy() {
        super::signin_window::serve_checks();
    }
    resume_session(&mut app, &config, &action_tx);

    // Discord, when the config names an application to show the track as.
    let application_id = config.discord.application_id.trim();
    if !application_id.is_empty() {
        app.presence = Some(crate::presence::spawn(application_id.to_owned()));
    }
    // A folder of files has nothing stored to resume and nothing to ask:
    // it is read now, without waiting for Enter.
    if config.provider.kind == crate::config::ProviderKind::Local {
        let _ = action_tx.send(Action::BeginLogin);
    }
    link_scrobblers(&mut app, &action_tx);
    if crate::release::can_update() {
        let tx = action_tx.clone();
        tokio::spawn(async move {
            if let Some(tag) = crate::release::newer().await {
                let _ = tx.send(Action::ReleaseOut(tag));
            }
        });
    }
    let (cmd_tx, playback_rx) = crate::playback::spawn();

    // The OS media keys. They reach the desktop, never the terminal, so the
    // app registers itself as a media player and the commands come back as
    // actions.
    let (media_tx, media_rx) = mediakeys::channel();
    spawn_media_keys(action_tx.clone(), media_rx);

    let pictures = picker.protocol_type() != ratatui_image::picker::ProtocolType::Halfblocks;
    watch_attaches(pictures, action_tx.clone());
    tokio::spawn(quit_when_told(action_tx.clone()));
    let art_rx = attach_artwork(&mut app, picker);

    // The level from the config file, so a session starts where the last
    // one left off rather than at full whatever the setting says.
    let _ = cmd_tx.send(crate::playback::Cmd::Volume(app.config.audio.volume));

    let mut inputs = Inputs {
        events: EventStream::new(),
        ticker: ticker(),
        action_rx,
        playback_rx,
        art_rx,
    };
    let out = Outlets { action_tx, cmd_tx };
    let ended = run_loop(terminal, &mut app, &mut inputs, &out, &media_tx).await;
    // After a loop that failed too: the listen in progress and the rows
    // `x` held back are written all the same.
    shut_down(&mut app, let_output_go).await;
    ended?;
    Ok(match app.release {
        super::releaseview::Release::Accepted => Exit::Update,
        _ => Exit::Quit,
    })
}

/// Draw, wait for the next action, apply it and what it cascades into, with
/// those behind it that can share its frame, until the app is told to quit.
async fn run_loop(
    terminal: &mut screen::Terminal,
    app: &mut App,
    inputs: &mut Inputs,
    out: &Outlets,
    media_tx: &mediakeys::StateSender,
) -> anyhow::Result<()> {
    // The last request the loop sent; an open stamped after it is fetched.
    let mut fetched = RequestId::default();
    // Always there, and idle unless `[ui] notifications` is on: the row in
    // Settings then takes effect at the next track, with nothing to start.
    let notices = crate::notify::spawn();
    // The search for the cover of the Discord status under way, if any.
    let mut cover_search: Option<tokio::task::JoinHandle<()>> = None;
    let mut portrait_lookup: Option<tokio::task::JoinHandle<()>> = None;
    let mut held = None;
    let mut mouse = false;
    while !app.should_quit {
        // A modal that covered the artwork leaves its text there: the image
        // cells are marked `Skip`, so the next frame writes nothing over
        // them. Clearing first forces the whole screen to be sent again,
        // which is what puts the covers back.
        // Tell the desktop what is playing. Sent every frame, filtered at
        // the other end: only a real change is announced, since the position
        // moves on every tick and a metadata signal that often makes the
        // desktop redraw its player for nothing.
        let _ = media_tx.send(media_state(app));

        repaint(terminal, app.take_repaint())?;
        screen::draw(terminal, |frame| draw(frame, app))?;
        follow_mouse(terminal.backend_mut(), app, &mut mouse);

        let next = async |app: &mut App| inputs.next(app).await;
        held = take_waiting(app, held, next, |app, action| {
            settle(app, action, out, &mut fetched);
            write_clipboard(terminal.backend_mut(), app);
            send_scrobbles(app, &out.action_tx);
            let wanted = app.tell_presence();
            if let Some(search) = wanted.cover {
                let tx = out.action_tx.clone();
                let started = tokio::spawn(async move {
                    let _ = tx.send(Action::CoverFound(search.run().await));
                });
                // The track it was for has gone: so has its search, rather
                // than a catalogue being asked about every album skipped
                // through.
                if let Some(earlier) = cover_search.replace(started) {
                    earlier.abort();
                }
            }
            if let (Some(key), Some(session)) = (wanted.portrait, app.session.clone()) {
                let tx = out.action_tx.clone();
                let started = tokio::spawn(async move {
                    let picture = session.portrait(key.1.clone()).await;
                    let _ = tx.send(Action::PortraitFound(key, picture));
                });
                if let Some(earlier) = portrait_lookup.replace(started) {
                    earlier.abort();
                }
            }
            app.name_stream();
            if let Some(notice) = app.track_to_announce() {
                let _ = notices.send(notice);
            }
        })
        .await;
    }
    app.listening.closed().await;
    Ok(())
}

/// What the last actions put in the outbox goes out now, off the loop: a
/// service that is slow must not hold the keys. Its answer comes back as an
/// action.
fn send_scrobbles(app: &mut App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let (outbox, scrobble) = (&mut app.scrobble_outbox, &app.config.scrobble);
    outbox.share_favourites(&app.scrobblers, scrobble);
    for sending in crate::scrobble::drain(&app.scrobblers, outbox) {
        let tx = action_tx.clone();
        tokio::spawn(async move {
            if let Some((linked, answer)) = sending.await {
                let _ = tx.send(Action::ScrobblerAnswered(linked, answer));
            }
        });
    }
}

/// What the app holds for the clipboard, sent to the terminal, which passes
/// it on to the system's (OSC 52). Written as the escape itself, which the
/// Windows console takes too, where its own API has no call for it.
fn write_clipboard(out: &mut impl std::io::Write, app: &mut App) {
    let Some(text) = app.clipboard.take() else {
        return;
    };
    let copy = crossterm::clipboard::CopyToClipboard::to_clipboard_from(text);
    let mut escape = String::new();
    let _ = crossterm::Command::write_ansi(&copy, &mut escape);
    if let Err(error) = out.write_all(escape.as_bytes()).and_then(|()| out.flush()) {
        tracing::warn!("could not write to the clipboard: {error}");
    }
}

fn media_state(app: &App) -> mediakeys::State {
    mediakeys::State {
        track: app.now_playing.track.clone(),
        playing: app.now_playing.playing,
        position: app.along(),
        can_next: app.queue.has_next(),
        can_previous: app.queue.has_previous(),
        // Nor in a song a Session holds here.
        can_seek: app.reachable(Duration::ZERO).is_some() && app.listening.held().is_none(),
        volume: app.volume(),
        shuffled: app.queue.shuffled(),
        repeat: app.queue.repeat,
        seeks: app.tally.seeks,
    }
}

/// Actions may cascade; apply until the chain settles.
fn settle(app: &mut App, action: Option<Action>, out: &Outlets, fetched: &mut RequestId) {
    let mut next = action;
    while let Some(action) = next {
        log_action(app, &action);
        if let Some(held) = app.session_holds(&action) {
            app.say(held);
            break;
        }
        if app.of_another_track(&action) {
            use crate::playback::PlaybackEvent;
            // All it says is that the track before is over, played out if it
            // is an end. The position is still that one's here.
            let ran_out = matches!(action, Action::Playback(PlaybackEvent::Finished(_)));
            app.settle(app.now_playing.position, music::Cause::Skipped, ran_out);
            break;
        }
        side_effects(app, &action, out);
        next = app.update(action);
        fetch_opened(app, &out.action_tx, fetched);
        fetch_larger_covers(app, &out.action_tx);
        share_queue(app, &out.cmd_tx);
        // Followed once what the action led to is done: a track that
        // played out is followed with the next one loading, as the engine
        // has it, and not as the queue left it in between.
        if next.is_none() {
            follow_session(app, out);
        }
    }
}

/// What a Sonora Session asked for carried out, then playback here told
/// to it, so what the listener changed goes to the others.
fn follow_session(app: &mut App, out: &Outlets) {
    carry_out_session(app, out);
    if app.listening.active() {
        let here = app.session_here();
        app.listening.playback(&here);
        carry_out_session(app, out);
    }
}

fn carry_out_session(app: &mut App, out: &Outlets) {
    let orders = app.listening.orders();
    let moved = orders.iter().any(crate::listening::Order::moves_playback);
    for order in orders {
        carry_out(app, order, out);
    }
    if moved {
        let here = app.session_here();
        app.listening.carried_out(&here);
    }
    if let Some(refused) = app.tally.refused.take() {
        app.tally.fails += 1;
        app.tally.failed = Some(refused);
    }
}

fn carry_out(app: &mut App, order: crate::listening::Order, out: &Outlets) {
    use crate::listening::Order;
    match order {
        Order::Hear(heard) => hear_session(app, heard, &out.action_tx),
        Order::Play {
            track,
            at,
            playing,
            ahead,
            upcoming,
        } => {
            let track = crate::catalogue::session_track(*track);
            let upcoming = ours(upcoming);
            play_for_session(app, (track, ahead), upcoming, (at, playing), out);
        }
        Order::Upcoming(upcoming) => {
            let lit = app.queue.uid_at(app.queue_list.selected);
            app.queue.follow(None, ours(upcoming));
            app.follow_queue_cursor(lit, app.queue_list.selected);
        }
        Order::Pause => pause_for_session(app, &out.cmd_tx),
        Order::Resume => resume_for_session(app, &out.cmd_tx),
        Order::Seek(at) => {
            // A live stream has nowhere to seek to.
            if !app.plays_station() {
                app.move_to(at);
                seek_to(app, at, &out.cmd_tx);
            }
        }
        Order::Find(wanted) => find_for_session(app, wanted, &out.action_tx),
        Order::Say(said) => app.say(said),
    }
}

/// Plays the session's `track`, found `ahead` in the queue or not, from
/// `from`, with `upcoming` behind it.
fn play_for_session(
    app: &mut App,
    (track, ahead): (crate::domain::Track, Option<usize>),
    upcoming: Vec<(crate::domain::Track, bool)>,
    from: (Duration, bool),
    out: &Outlets,
) {
    // A song the listener keeps from playing is, to the session, one that
    // will not play here: it holds there until it moves on.
    if app.refused(&track) {
        app.tally.refused = Some(track.id);
        return;
    }
    let lit = app.queue.uid_at(app.queue_list.selected);
    app.queue.follow(Some((track.clone(), ahead)), upcoming);
    app.follow_queue_cursor(lit, app.queue.position());
    // A radio station the session has paused waits as one paused here does.
    let (_, playing) = from;
    if !playing && crate::catalogue::Session::is_station(&track.id) {
        return hold_next(app, &out.cmd_tx);
    }
    load_track(app, Some(track), from, &out.cmd_tx);
}

/// A session's upcoming songs as this app's tracks.
fn ours(upcoming: Vec<(music::Track, bool)>) -> Vec<(crate::domain::Track, bool)> {
    let each = upcoming.into_iter();
    each.map(|(track, queued)| (crate::catalogue::session_track(track), queued))
        .collect()
}

fn pause_for_session(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    if app.now_playing.playing && !app.unloaded {
        if app.plays_station() {
            return hold_next(app, cmd_tx);
        }
        let _ = cmd_tx.send(crate::playback::Cmd::Pause);
        app.now_playing.playing = false;
        app.tell_moved();
    }
}

/// Play again where it was, loading the track first where nothing is.
fn resume_for_session(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    if app.now_playing.playing {
        return;
    }
    if app.unloaded {
        let track = app.now_playing.track.clone();
        return load_track(app, track, (app.now_playing.position, true), cmd_tx);
    }
    let _ = cmd_tx.send(crate::playback::Cmd::Resume);
    app.now_playing.playing = true;
    app.tell_moved();
}

/// What the session server says, as actions stamped with the link they
/// came on.
fn hear_session(
    app: &mut App,
    mut heard: tokio::sync::mpsc::UnboundedReceiver<crate::listening::Heard>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    app.session_link += 1;
    let (link, tx) = (app.session_link, action_tx.clone());
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            if tx.send(Action::SessionHeard { link, heard }).is_err() {
                return;
            }
        }
    });
}

/// The session's songs looked for on the service signed in.
fn find_for_session(
    app: &App,
    wanted: Vec<crate::listening::Wanted>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let tx = action_tx.clone();
    let Some(session) = app.session.clone() else {
        let provider = String::new();
        let _ = tx.send(Action::SessionFound {
            provider,
            found: Vec::new(),
        });
        return;
    };
    tokio::spawn(async move {
        let provider = session.kind().to_owned();
        let found = session.find_for_session(wanted).await;
        let found = Action::SessionFound { provider, found };
        let _ = tx.send(from_session(&session, found));
    });
}

/// The service's player told of the queue as it is now, where it has a use
/// for it and does not know it yet.
fn share_queue(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    if let Some(shared) = app.queue_to_share() {
        let _ = cmd_tx.send(crate::playback::Cmd::Share(shared));
    }
}

/// What happened, for a run that has to be replayed by reading its log:
/// the key, what it became, and what was under it. Debug only --
/// `RUST_LOG=sonora_tui=debug` -- so the default log stays as it is, and
/// the tick is left out or it would be thirty lines a second.
fn log_action(app: &App, action: &Action) {
    if tracing::enabled!(tracing::Level::DEBUG) && !matches!(action, Action::Tick) {
        tracing::debug!(
            action = %told(app, action),
            showing = ?app.showing(),
            section = ?app.sidebar.section(),
            selected = ?app.selected_track().map(|t| t.title),
            queued = app.queue.len(),
            "action"
        );
    }
}

/// `action` as the log has it, cut short. The log is attached to bug
/// reports, and what writes it hides a secret in an address, not one in
/// plain words: what is typed where a password, a key or a Session's code
/// may go stays out of it, as do the cookies a sign-in window hands back,
/// and the names of the user and of who is in a Session with them.
fn told(app: &App, action: &Action) -> String {
    // Any box of Settings and a station's too: an address can have a
    // password in it.
    let secret = app.setting_edit.is_some()
        || app.station_form.is_some()
        || (app.session.is_none() && app.login.under_way());
    // Whoever has the code of a Session can join it.
    let joining = app
        .session_box
        .as_ref()
        .is_some_and(|open| open.code.is_some());
    let secret = secret || joining;
    let whole = format!("{action:?}");
    let told = match action {
        Action::Key(key) if secret && matches!(key.code, KeyCode::Char(_)) => "Key(\u{2022})",
        // Up to the first text in quotes: what follows is what was typed,
        // or who the user's channels, a Session's members, the makers of
        // the playlists and an account that was not linked are. A request's
        // answer can be the playlists, and is told again by itself once it
        // is taken.
        Action::Answer(_)
        | Action::SettingTyped(..)
        | Action::CheckSessionServer(_)
        | Action::SessionServerChecked(..)
        | Action::Typed(..)
        | Action::ChannelsListed(_)
        | Action::SessionHeard { .. }
        | Action::FromSession { .. }
        | Action::FromSignIn { .. }
        | Action::ScrobblerLinked(..)
        | Action::PlaylistsLoaded(_) => whole.split('"').next().unwrap_or_default(),
        _ => &whole,
    };
    // Hidden before it is cut, as what writes the log finds the password in
    // an address by the `@` after it, and the home folder by the whole of
    // it: either may be cut off.
    let hidden = crate::config::log::redact(told);
    hidden.chars().take(120).collect()
}

/// Whatever that opened is fetched now, off the view it left on
/// screen: one site, reading the state rather than guessing it from the
/// action before `update` had run. A view opened from cards already in
/// hand carries no target and asks for nothing.
fn fetch_opened(
    app: &App,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
    fetched: &mut RequestId,
) {
    if let Some(open) = app.open.as_ref().filter(|o| o.request > *fetched) {
        *fetched = open.request;
        if let Some(target) = open.target.clone() {
            open_collection(app, target, open.title.clone(), open.request, action_tx);
        }
    }
}

/// What Zen draws of the song playing is looked up as it comes on screen,
/// whether Zen was opened on the song or the song began under it: the
/// cover its row carries is too small to fill half the screen.
fn fetch_larger_covers(app: &mut App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    if app.showing() != super::Showing::Zen {
        return;
    }
    let (Some(session), Some(track)) = (&app.session, &app.now_playing.track) else {
        return;
    };
    let (Some(art), Some(of)) = (&mut app.artwork, track.cover.clone()) else {
        return;
    };
    if !art.start_larger(&of) {
        return;
    }
    let (session, track, tx) = (session.clone(), track.clone(), action_tx.clone());
    tokio::spawn(async move {
        let urls = session.larger_covers(&track).await;
        let _ = tx.send(Action::LargerCovers { of, urls });
    });
}

/// Side effects that must not block the render loop are spawned here and
/// report back through action_tx.
fn side_effects(app: &mut App, action: &Action, out: &Outlets) {
    let (action_tx, cmd_tx) = (&out.action_tx, &out.cmd_tx);
    match action {
        // The service may have been switched since the start, so
        // the config read here is the app's, not the one loaded.
        Action::Connect(secret) if app.session.is_none() => connect(app, secret, action_tx),
        // The old engine falls silent, which an expired session leaves
        // playing under the sign-in screen; the new one attaches at
        // `SessionReady`. What `x` took out of a playlist goes to the
        // service being left while the app still has its session: no tick
        // sends it once the service is forgotten.
        Action::SwitchProvider | Action::ReloadSession | Action::NextService => {
            let _ = cmd_tx.send(crate::playback::Cmd::Stop);
            tokio::spawn(write_held_back(app));
        }
        // The way in the service offers, apart from going without an
        // account: a code for TIDAL, a link for Spotify, cookies for
        // the rest. A server of the listener's own went through `Connect`
        // above.
        Action::BeginLogin
            if app.session.is_none()
                && (app.config.provider.kind.server().is_none() || app.resumes_kept_sign_in()) =>
        {
            begin_login(app, action_tx);
        }
        Action::BeginGuest if app.session.is_none() => {
            start_sign_in(app, music::SignIn::Anonymous, action_tx);
        }
        Action::Answer(text) => answer(app, text),
        Action::OpenSignInWindow => open_sign_in_window(app, action_tx),
        // Not waited on; a machine with no browser to open, over SSH say,
        // leaves the address on screen and a word in the log.
        Action::OpenInBrowser(url) => {
            if let Err(e) = open::that_detached(url) {
                tracing::warn!("could not open the browser: {e}");
            }
        }
        Action::ShowInFolder(file) => show_in_folder(file.clone()),
        Action::ReopenSession { pause, patience } => {
            reopen_session(app, *pause, *patience, action_tx);
        }
        Action::SessionReady => session_ready(app, out),
        // A card that opens something: a playlist, an album, an
        // artist, a mix, a genre page. Anything else falls through
        // to the arm below, which plays a track. The fetch follows
        // `update`, off what it leaves open.
        Action::ActivateSelection if app.what_enter_opens().is_some() => {}
        Action::RemoveQueued(rows) => remove_queued(app, rows, cmd_tx),
        Action::ReadAhead(peek) => read_ahead(app, peek, action_tx),
        Action::TakeQueue { request, upcoming } => take_queue(app, *request, upcoming, action_tx),
        Action::TakeOver { request, state } => take_over(app, *request, state, action_tx),
        Action::TakenOver {
            request,
            started,
            state,
        } => {
            if app.sharing.starts(*request) {
                taken_over(app, started.as_ref(), state, cmd_tx);
            }
        }
        // Jump straight to a queued track, skipping what is between.
        Action::JumpInQueue(at) => jump_in_queue(app, *at, cmd_tx),
        Action::ToggleFollow => toggle_follow(app, action_tx),
        Action::SetPinned(pinning) => set_pinned(app, pinning.clone(), action_tx),
        // The settings that something off the loop reads: the row's
        // scrobbler is linked again from the config as it is now --
        // Last.fm and Libre.fm through the browser -- and the Discord
        // presence starts over on the new application, or stops on
        // none.
        Action::SettingChanged(setting) if setting.is_scrobbling() => {
            relink_scrobblers(app, setting, action_tx);
        }
        Action::SettingChanged(settings::Setting::Discord) => restart_presence(app),
        Action::SettingChanged(settings::Setting::MatchRate) => {
            music::output::choose_match_rate(app.config.audio.match_rate);
            restart_engine(app, cmd_tx);
        }
        Action::ListOutputs => list_outputs(action_tx),
        Action::UseLibrary(library) => use_library(app, library.clone(), action_tx),
        Action::UseChannel(id) => use_channel(app, id, action_tx),
        Action::ReorderPlaylist { uuid, seen, wanted } => {
            reorder_playlist(app, uuid, seen, wanted, action_tx);
        }
        Action::UseOutput => use_output(app, action_tx),
        Action::Edit(edit) => edit_playlist(app, edit, action_tx),
        Action::EditFolders(edit) => edit_folders(app, edit.clone(), action_tx),
        Action::RemoveFromPlaylist { uuid, rows } => {
            remove_from_playlist(app, uuid, rows, action_tx);
        }
        Action::QueueCollection {
            request, target, ..
        } => queue_collection(app, *request, target, action_tx),
        Action::ShuffleFolder {
            request,
            name,
            playlists,
        } => gather_folder(app, *request, name, playlists, action_tx),
        Action::ToggleFavourite => toggle_favourite(app, action_tx),
        Action::ActivateSelection => activate_selection(app, Duration::ZERO, cmd_tx),
        Action::StartFrom(at) => activate_selection(app, *at, cmd_tx),
        Action::PlayQueued => play_queued(app, cmd_tx),
        Action::HoldQueued => hold_next(app, cmd_tx),
        Action::Autoplay { seed } => autoplay(app, seed, action_tx),
        Action::Recommend(draw) => recommend(app, draw, action_tx),
        Action::RunSearch(query) => run_search(app, query, action_tx),
        Action::LoadHome => load_list(app, sidebar::Section::Music, action_tx),
        Action::LoadPlays(from) => read_plays(app, from.clone(), action_tx),
        Action::LoadFavourites => {
            if let Some(session) = &app.session {
                let skip_ai = !app.config.playback.ai;
                load_collection(std::sync::Arc::clone(session), skip_ai, action_tx.clone());
            }
        }
        Action::LoadList(section) => load_list(app, *section, action_tx),
        Action::Refresh(section) => refresh(app, *section, action_tx),
        Action::LoadExplore => load_explore(app, action_tx),
        Action::LoadPicks => load_picks(app, action_tx),
        Action::AskAiMarks(tracks) => ask_ai_marks(app, tracks, action_tx),
        Action::LoadStations => load_stations(app, action_tx),
        Action::LoadPins => {
            if let Some(session) = &app.session {
                tokio::spawn(load_pins(std::sync::Arc::clone(session), action_tx.clone()));
            }
        }
        Action::LoadReleases { months, of, asked } => {
            load_releases(app, (*months, of.clone(), *asked), action_tx);
        }
        Action::EditStation(edit) => edit_station(app, edit.clone(), action_tx),
        Action::TogglePause => toggle_pause(app, cmd_tx),
        Action::SetVolume(v) => {
            let _ = cmd_tx.send(crate::playback::Cmd::Volume(*v));
        }
        Action::LookForCdm => {
            // Reads browser folders: off the loop's thread.
            let finding = tokio::task::spawn_blocking(music::drm::find);
            look_for_cdm(app, finding, action_tx);
        }
        Action::Share {
            target,
            title,
            anywhere,
            request,
        } => share(app, target, title, anywhere, *request, action_tx),
        Action::CheckSessionServer(typed) => check_session_server(typed.clone(), action_tx),
        Action::ExportPlaylist { uuid, title, path } => export(app, uuid, title, path, action_tx),
        Action::DeleteFile { id, title } => delete_file(app, id, title, action_tx),
        Action::FileDeleted { id, .. } => forget_track(app, id, cmd_tx),
        Action::ReadTags { request, id, title } => read_tags(app, *request, id, title, action_tx),
        Action::ReadRules { request, uuid, .. } => read_rules(app, *request, uuid, action_tx),
        Action::WriteTags {
            request,
            id,
            title,
            tags,
            new_year,
        } => write_tags(app, *request, id, title, tags, *new_year, action_tx),
        Action::TagsWritten { session, track, .. } => {
            retag_queue(app, session, track, action_tx);
        }
        Action::DownloadCdm => download_cdm(app, music::drm::offer(), action_tx),
        Action::AskWhyFailed { id, message } => ask_why_failed(app, id, message, action_tx),
        Action::Preload(id) => {
            let _ = cmd_tx.send(crate::playback::Cmd::Preload(id.clone()));
        }
        Action::Unline => {
            let _ = cmd_tx.send(crate::playback::Cmd::Unline);
        }
        Action::LoadLyrics(id) => load_lyrics(app, id, action_tx),
        Action::ReadComments(ask) => read_comments(app, ask, action_tx),
        Action::ReadSingles { request, feed } => read_singles(app, *request, feed, action_tx),
        Action::ReadPeople { request, feed } => read_people(app, *request, feed, action_tx),
        Action::ReadListening { request, seed } => {
            read_listening(app, *request, seed, action_tx);
        }
        // Only a track just chosen: a fresh engine starts the same one over.
        Action::Playback(crate::playback::PlaybackEvent::Started { .. })
            if app.starting.is_some() =>
        {
            count_play(app);
        }
        // The playlists came after the page did, or one of them changed.
        Action::PlaylistsLoaded(playlists) => {
            let pages = app.song_pages();
            read_holding(app, pages, playlists, action_tx);
        }
        Action::PlaylistEdited { .. } => {
            let pages = app.song_pages();
            read_holding(app, pages, &app.playlists, action_tx);
        }
        Action::LoadSkips(id) => load_skips(app, id, action_tx),
        Action::SkipTo(to) | Action::PlayFrom(to) => seek_to(app, *to, cmd_tx),
        Action::ResumeFrom(to) => {
            seek_to(app, *to, cmd_tx);
            if !app.now_playing.playing {
                let _ = cmd_tx.send(crate::playback::Cmd::Resume);
            }
        }
        Action::RestartEngine => restart_engine(app, cmd_tx),
        Action::Retune(which) => retune(app, *which, cmd_tx),
        Action::ReloadTrack => reload_track(app, cmd_tx),
        Action::SeekForward => seek(app, true, cmd_tx),
        Action::SeekBack => seek(app, false, cmd_tx),
        _ => {}
    }
}

fn connect(
    app: &mut App,
    secret: &login::Secret,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(server) = app.config.provider.kind.server() else {
        return;
    };
    let kept = app.config.server(server);
    let method = music::SignIn::Credentials {
        server: kept.server.trim().to_owned(),
        username: kept.username.trim().to_owned(),
        password: secret.0.clone(),
        name: None,
    };
    start_sign_in(app, method, action_tx);
}

fn begin_login(app: &mut App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let method = match app.config.provider.kind {
        // Nothing to read without a folder named; the
        // screen says what to set.
        crate::config::ProviderKind::Local => {
            let folders = app.config.local.folders();
            (!folders.is_empty()).then_some(music::SignIn::Path(folders))
        }
        // What the server's provider keeps, which `sign_in` resumes.
        _ if app.config.provider.kind.server().is_some() => Some(music::SignIn::Default),
        _ => Some(
            app.provider
                .as_ref()
                .map(|p| p.sign_in_options())
                .unwrap_or_default()
                .into_iter()
                .find(|m| *m != music::SignIn::Anonymous)
                .unwrap_or(music::SignIn::Default),
        ),
    };
    if let Some(method) = method {
        start_sign_in(app, method, action_tx);
    }
}

/// The service's sign-in page in a window, whose cookies answer the prompt.
/// With no window to open here, the paste box comes back.
fn open_sign_in_window(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    // The page is a prompt's of the sign-in under way.
    let Some(asking) = app.signing_in else {
        tracing::warn!("no sign-in window opened: no sign-in is under way");
        return;
    };
    match sign_in_window(app) {
        Some((outcome, input)) => {
            tokio::spawn(await_window(outcome, input, asking, action_tx.clone()));
        }
        None => {
            let why = "none can be opened here".to_owned();
            let failed = after_window(super::signin_window::Outcome::Failed(why));
            let _ = action_tx.send(from_sign_in(asking, failed));
        }
    }
}

/// A window asked for on the sign-in under way, and where its answer goes.
/// `None` without a provider that signs in on a page, a sign-in waiting on
/// an answer, or a main thread to open the window on.
fn sign_in_window(
    app: &App,
) -> Option<(
    tokio::sync::oneshot::Receiver<super::signin_window::Outcome>,
    tokio::sync::mpsc::UnboundedSender<String>,
)> {
    let provider = app.provider.as_ref()?;
    let input = app.login_input.clone()?;
    let outcome = super::signin_window::open(&provider.web_sign_in()?, provider.label())?;
    Some((outcome, input))
}

/// Waits on the window, unless the sign-in `asking` is cancelled first: then
/// `outcome` is dropped, which is what tells the window to close.
async fn await_window(
    outcome: tokio::sync::oneshot::Receiver<super::signin_window::Outcome>,
    input: tokio::sync::mpsc::UnboundedSender<String>,
    asking: RequestId,
    tx: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let outcome = tokio::select! {
        outcome = outcome => outcome.unwrap_or(super::signin_window::Outcome::Closed),
        () = input.closed() => return,
    };
    let _ = tx.send(from_sign_in(asking, after_window(outcome)));
}

/// What a window's end does: its cookies answer the prompt; closed, or
/// never opened, it leaves the paste box up.
fn after_window(outcome: super::signin_window::Outcome) -> Action {
    match outcome {
        super::signin_window::Outcome::Cookies(header) => Action::Answer(header),
        super::signin_window::Outcome::Closed => Action::PasteCookies(None),
        super::signin_window::Outcome::Failed(why) => {
            tracing::warn!("the sign-in window did not open: {why}");
            Action::PasteCookies(Some(why))
        }
    }
}

fn answer(app: &App, text: &str) {
    if let Some(input) = &app.login_input {
        let _ = input.send(text.to_owned());
    }
}

/// How long the service is given to answer as a session is opened again, and
/// the longest wait before it is asked once more.
const REOPEN_LIMIT: Duration = Duration::from_secs(60);

/// The session in hand opened again after `pause`, in its own task, which
/// goes with the service if that is left meanwhile.
fn reopen_session(
    app: &mut App,
    pause: Duration,
    patience: Duration,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let task = tokio::spawn(async move {
            tokio::time::sleep(pause).await;
            let opened = reopened(&client, patience, &tx).await;
            let opened = opened.map(std::sync::Arc::new);
            let _ = tx.send(from_session(&client, Action::SessionReopened(opened)));
        });
        app.login_task = Some(task.abort_handle());
    }
}

/// `client` opened again. The sign-in kept is refused twice before that is
/// believed: this copy of the app can have asked with what another was
/// replacing at that very moment. Any other failure says nothing of it, and
/// is waited out for `patience`, or for as long as the service is out of
/// reach or too busy.
async fn reopened(
    client: &std::sync::Arc<crate::catalogue::Session>,
    patience: Duration,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) -> crate::catalogue::Result<crate::catalogue::Session> {
    use crate::catalogue::Error;
    use music::trouble::{busy, offline};
    let until = tokio::time::Instant::now() + patience;
    let (mut refused, mut wait) = (false, Duration::from_secs(2));
    loop {
        let opened = tokio::time::timeout(REOPEN_LIMIT, client.reopened()).await;
        let opened = opened.unwrap_or_else(|_| Err(Error::Other("it timed out".into())));
        let patient = tokio::time::Instant::now() < until;
        match opened {
            Err(Error::Other(why)) if patient || offline(&why) || busy(&why) => {
                tracing::warn!("the session could not be opened again yet: {why}");
                let why = format!("not signed in to {} again yet: {why}", client.name());
                let _ = tx.send(from_session(client, Action::Error(why)));
            }
            Err(Error::Unauthorized) if !refused => refused = true,
            opened => return opened,
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(REOPEN_LIMIT);
    }
}

/// The engine on the session's own factory, with the track an expired one
/// left in the bar loaded again, then the fetches every signed-in screen
/// needs. Both after a fresh login and when a stored session is resumed:
/// the second case is easy to forget, and forgetting it means the app
/// opens already signed in and shows nothing at all.
fn session_ready(app: &mut App, out: &Outlets) {
    restart_engine(app, &out.cmd_tx);
    if let Some(session) = &app.session {
        let skip_ai = !app.config.playback.ai;
        load_collection(
            std::sync::Arc::clone(session),
            skip_ai,
            out.action_tx.clone(),
        );
        if session.shares_queue() {
            update_soloist(out.action_tx.clone());
        }
    }
    // What the account played, for the history and the home page's row of
    // it.
    if let Some(Action::LoadPlays(from)) = app.ask_plays(None) {
        read_plays(app, from, &out.action_tx);
    }
    sign_covers(app, &out.action_tx);
    // The searches that went out on a session opened again since, on screen or
    // left, have no answer yet. One is waited for no more once other words are
    // typed over its own.
    let left = app.back.iter().chain(&app.forward);
    let searches = left.map(|level| &level.search).chain([&app.search]);
    for search in searches.flatten().filter(|search| search.pending) {
        run_search(app, super::words(&search.query), &out.action_tx);
    }
    list_libraries(app, &out.action_tx);
    list_channels(app, &out.action_tx);
}

/// Soloist, where Sonora set it up and it is switched on, brought to the
/// build Spotify publishes now, as Sonora does.
fn update_soloist(action_tx: tokio::sync::mpsc::UnboundedSender<Action>) {
    static CHECKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    tokio::spawn(async move {
        if soloist::set_up() && soloist::enabled() {
            let update = async { soloist::update().await.map(|newer| newer.is_some()) };
            update_once(&CHECKED, update, &action_tx).await;
        }
    });
}

/// `update` run once a run, and again at the next sign-in after a failure.
/// The engine starts over on a newer build.
async fn update_once(
    checked: &std::sync::atomic::AtomicBool,
    update: impl std::future::Future<Output = anyhow::Result<bool>>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    use std::sync::atomic::Ordering;
    if checked.swap(true, Ordering::Relaxed) {
        return;
    }
    match update.await {
        Ok(true) => {
            let _ = action_tx.send(Action::RestartEngine);
        }
        Ok(false) => {}
        Err(e) => {
            tracing::warn!("could not update Soloist: {e:#}");
            checked.store(false, Ordering::Relaxed);
        }
    }
}

/// The server's libraries, for the Library row, when the account can be
/// limited to one.
fn list_libraries(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let Some(provider) = app.provider.clone().filter(|p| p.has_libraries()) else {
        return;
    };
    let tx = action_tx.clone();
    tokio::spawn(async move {
        let answer = provider.libraries().await;
        let _ = tx.send(listed(provider.slug(), provider.chosen_libraries(), answer));
    });
}

/// The Library row's libraries. Those read are taken from what is kept,
/// so the row names them even when the server does not answer; an account
/// kept on several was kept on a server that reads them together.
fn listed(
    slug: &'static str,
    in_use: Vec<music::Library>,
    answer: anyhow::Result<music::Libraries>,
) -> Action {
    let (offered, several) = match answer {
        Ok(libraries) => (libraries.all, libraries.several),
        Err(e) => {
            tracing::warn!("the server's libraries could not be read: {e:#}");
            (Vec::new(), in_use.len() > 1)
        }
    };
    Action::LibrariesListed {
        slug,
        offered,
        several,
        in_use,
    }
}

/// The channels the sign-in can act as, for the YouTube channel row. The
/// provider has them in what it stored, brought up to date as the session
/// opened, so this asks the service nothing.
fn list_channels(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let channels = app.provider.as_ref().map(|p| p.identities());
    let _ = action_tx.send(Action::ChannelsListed(channels.unwrap_or_default()));
}

/// Keeps the libraries picked; the session then opens again around them.
fn use_library(
    app: &mut App,
    libraries: Vec<music::Library>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(provider) = &app.provider else {
        return;
    };
    let kept = provider.choose_libraries(libraries);
    open_again(app, "the libraries", kept, action_tx);
}

/// Keeps the channel picked; the session then opens again as it.
fn use_channel(app: &mut App, id: &str, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let Some(provider) = &app.provider else {
        return;
    };
    let kept = provider.choose_identity(id);
    open_again(app, "the channel", kept, action_tx);
}

/// The session opened again once the provider `kept` the choice of `what`,
/// or why it did not.
fn open_again(
    app: &mut App,
    what: &str,
    kept: anyhow::Result<()>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    match kept {
        Ok(()) => {
            let _ = action_tx.send(Action::ReloadSession);
        }
        Err(e) => app.say(format!("{what} could not be kept: {e:#}")),
    }
}

/// Taking tracks out of the queue. Only the loop can do it: dropping
/// what is playing has to stop the audio thread, and `update` has no
/// channel to it.
fn remove_queued(
    app: &mut App,
    rows: &[usize],
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    // All of them first: a track started between two of them would be
    // started for one of them to stop.
    let followed = app.take_out(rows);
    // The cursor follows: the row that was highlighted is
    // gone, so the one that took its place is highlighted
    // instead, and the last row steps back.
    app.queue_list.selected = app
        .queue_list
        .selected
        .min(app.queue.len().saturating_sub(1));
    // What played gives way to what followed it, as the next key would
    // reach it: the last gone, the cursor stepped back onto one already
    // played, and only repeat goes on, from the first.
    let Some(followed) = followed else {
        return;
    };
    match app.move_to_playable(true, |q| followed || q.next().is_some()) {
        true => play_queued(app, cmd_tx),
        false => stop_playing(app, cmd_tx),
    }
    app.say_taken_out();
}

/// Asks the service about the track `id`, which the engine could not play:
/// refused that as well, it is the session that is over. Any other answer, or
/// none in a moment, as the music waits, leaves the track to have failed by
/// itself, for the reason in `message`.
fn ask_why_failed(
    app: &mut App,
    id: &crate::domain::TrackId,
    message: &str,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (id, message) = (id.clone(), message.to_owned());
        let task = tokio::spawn(async move {
            let asked = tokio::time::timeout(Duration::from_secs(3), client.track(&id)).await;
            let told = match asked {
                Ok(Err(crate::catalogue::Error::Unauthorized)) => Action::SessionExpired,
                _ => Action::PlaybackFailed { id, message },
            };
            let _ = tx.send(from_session(&client, told));
        });
        if let Some(asked) = app.why_failed.replace(task.abort_handle()) {
            asked.abort();
        }
    }
}

/// The queue decided which track; this fetches it. Same path as starting
/// one by hand, so a queued track and a chosen one cannot drift apart.
/// Signed out there is nothing to fetch it with: it waits in the bar, and
/// the one an expired session left playing stops.
fn play_queued(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    match app.session {
        Some(_) => start_track(app, app.queue.current().cloned(), cmd_tx),
        None => hold_next(app, cmd_tx),
    }
}

/// The queue's current track waiting in the bar with nothing loaded, as
/// the end-of-track sleep timer leaves the next: after a paused one whose
/// file went, or signed out, or a radio station let go of. Play loads it.
fn hold_next(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    stop_playing(app, cmd_tx);
    app.left = None;
    app.now_playing.track = app.queue.current().cloned();
    app.now_playing.place(std::time::Duration::ZERO);
    app.now_playing.quality = None;
    app.now_playing.tier = Default::default();
}

/// The music stops now, not at whatever plays next: the service the track
/// came from hears so at once.
fn stop_playing(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    let _ = cmd_tx.send(crate::playback::Cmd::Stop);
    app.settle_listen(app.now_playing.position, music::Cause::Listener);
    app.now_playing.playing = false;
    app.now_playing.track = None;
    // Nothing is loaded now, nor on its way: play loads what the queue holds,
    // as at its end, instead of resuming nothing.
    app.unloaded = true;
    app.starting = None;
    app.show_now_playing();
}

/// Every place `id` has in the queue and the history taken out. The one
/// playing gives way to the first track after it that is not `id`, as the
/// next key would reach it, and the music stops where there is none.
fn forget_track(
    app: &mut App,
    id: &crate::domain::TrackId,
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    let playing = app.queue.current().is_some_and(|t| t.id == *id);
    // Stepped past before anything is taken out, so no copy of it starts.
    let follows = playing && step_past(&mut app.queue, id);
    let places: Vec<usize> = (app.queue.entries().into_iter().enumerate())
        .filter(|(_, (t, _))| t.id == *id)
        .map(|(at, _)| at)
        .collect();
    // From the end, so each place found is still where it was.
    for at in places.iter().rev() {
        app.queue.remove(*at);
    }
    // The cursor stays on its song, or goes to the one after those gone.
    let row = app.queue_list.selected;
    let above = places.iter().filter(|at| **at < row).count();
    app.follow_queue_cursor(None, row - above);
    // The history's likewise, counted from its end: the song that follows
    // the one playing takes a row over the others as it starts. On the
    // newest it stays there.
    let row = app.history_list.selected;
    let older = app.queue.history().skip(row);
    let left = older.filter(|t| t.id != *id).count();
    app.queue.forget(id);
    app.keep_history();
    let follows = follows && app.move_to_playable(true, |_| true);
    match (playing, follows) {
        (true, true) if app.now_playing.playing => play_queued(app, cmd_tx),
        (true, true) => hold_next(app, cmd_tx),
        (true, false) => stop_playing(app, cmd_tx),
        (false, _) => {}
    }
    if row > 0 {
        let played = app.queue.history().count();
        app.history_list.selected = played.saturating_sub(left.max(1));
    }
}

/// The queue moved on from `id` to the first track that is not it, as the
/// next key moves it; whether there was one.
fn step_past(queue: &mut crate::playback::Queue, id: &crate::domain::TrackId) -> bool {
    for _ in 0..queue.len() {
        match queue.next() {
            Some(track) if track.id != *id => return true,
            Some(_) => {}
            None => return false,
        }
    }
    false
}

fn jump_in_queue(app: &mut App, at: usize, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    let from = app.queue.position();
    let Some(track) = app.queue.jump_to(at).cloned() else {
        return;
    };
    // A row that cannot play takes no press, here as in a list.
    if app.refused(&track) {
        app.queue.jump_to(from);
        return;
    }
    app.give_up_folder();
    app.queue_list.selected = at;
    play_queued(app, cmd_tx);
}

fn toggle_follow(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    if let (Some(session), Some(who)) = (&app.session, app.account_to_follow()) {
        return follow_account(session, who, action_tx);
    }
    if let (Some(session), Some((what, name))) = (&app.session, app.selected_favourable()) {
        let client = std::sync::Arc::clone(session);
        let tx = action_tx.clone();
        let wanted = !app.is_favourite(&what);
        tokio::spawn(async move {
            if let Err(e) = client.set_favourite(&what, wanted).await {
                let _ = tx.send(refusal(&client, e));
                return;
            }
            let changed = Action::FollowChanged {
                what: what.clone(),
                name,
                following: wanted,
            };
            let _ = tx.send(from_session(&client, changed));
            reload_followed(&client, &tx, what).await;
        });
    }
}

/// The account whose page is up followed, or let go where it is followed.
/// The artists followed are read again once the service took it: the one
/// the account also is was followed or let go by the same word, and a
/// service may file any account's page among them.
fn follow_account(
    session: &std::sync::Arc<crate::catalogue::Session>,
    who: &crate::library::AccountPage,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    let (id, name, artist) = (who.id.clone(), who.name.clone(), who.artist.clone());
    let followed = who.followed != Some(true);
    tokio::spawn(async move {
        let refused = match client.set_account_followed(&id, followed).await {
            Err(crate::catalogue::Error::Unauthorized) => {
                let _ = tx.send(from_session(&client, Action::AskRefused));
                return;
            }
            answer => answer.err().map(|e| e.to_string()),
        };
        let taken = refused.is_none();
        let changed = Action::AccountFollowed {
            id,
            name,
            artist,
            followed,
            refused,
        };
        let _ = tx.send(from_session(&client, changed));
        if taken {
            load_artists(std::sync::Arc::clone(&client), tx.clone()).await;
            load_favourite_ids(client, tx).await;
        }
    });
}

/// The section that lists these is read again, so it shows the change
/// rather than the last launch; and the hearts with it, which a change
/// made elsewhere since sign-in may have moved too.
async fn reload_followed(
    client: &std::sync::Arc<crate::catalogue::Session>,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
    what: Favourable,
) {
    let (session, t) = (std::sync::Arc::clone(client), tx.clone());
    match what {
        Favourable::Artist(_) => load_artists(session, t).await,
        Favourable::Album(_) => load_albums(session, t).await,
        Favourable::Playlist(_) => read_playlists(client, tx).await,
    }
    load_favourite_ids(std::sync::Arc::clone(client), tx.clone()).await;
}

/// The one scrobbler whose row changed, linked again. Those still waiting are
/// left for the next start: Enter on the Last.fm row would otherwise send an
/// unapproved Libre.fm back to the browser.
fn relink_scrobblers(
    app: &mut App,
    setting: &settings::Setting,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(id) = setting.scrobbler() else {
        return;
    };
    if crate::scrobble::secret_for(&app.config.scrobble, id).is_some() {
        app.say("linking the scrobblers…");
    }
    link_each(app, vec![id], action_tx);
}

fn restart_presence(app: &mut App) {
    if let Some(presence) = app.presence.take() {
        let _ = presence.send(crate::presence::Presence::Off);
    }
    // The next connection has been told nothing yet.
    app.presence_shown = None;
    let id = app.config.discord.application_id.trim();
    if !id.is_empty() {
        app.presence = Some(crate::presence::spawn(id.to_owned()));
    }
}

fn edit_playlist(
    app: &App,
    edit: &playlistedit::Edit,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let edit = edit.clone();
        let save = edit.request();
        let replaced = match &edit {
            playlistedit::Edit::Cover {
                uuid,
                image: Some(_),
                ..
            } => Some(uuid.clone()),
            _ => None,
        };
        tokio::spawn(async move {
            let done = apply_edit(&client, edit).await;
            // Before the playlists are read again, which can take a while.
            if let Some(request) = save {
                let _ = tx.send(save_answered(request, &done));
            }
            let failed = done.is_err();
            finish_edit(&client, &tx, done).await;
            // After the playlists are read again: the picture may have
            // reached the service before the edit failed.
            if let Some(uuid) = replaced.filter(|_| failed) {
                let _ = tx.send(Action::CoverReplaceFailed(uuid));
            }
        });
    } else if let Some(request) = edit.request() {
        // Answered all the same, or the editor would wait for good.
        let refused = Some("not signed in".to_owned());
        let _ = action_tx.send(Action::SaveAnswered { request, refused });
    }
}

/// What the form up on the save `request` is told once it is `done`.
fn save_answered<T>(request: RequestId, done: &crate::catalogue::Result<T>) -> Action {
    let refused = done.as_ref().err().map(ToString::to_string);
    Action::SaveAnswered { request, refused }
}

/// The tracks `P` adds: the one selected, or those of the album or the
/// playlist, read as `e` reads them to queue. One with no id -- a local
/// file in a Spotify playlist -- is left out: it would fail the call it
/// went in with.
async fn ids_of(
    client: &crate::catalogue::Session,
    what: &playlistedit::Addable,
) -> crate::catalogue::Result<Vec<crate::domain::TrackId>> {
    let target = match what {
        playlistedit::Addable::Track(id) => return Ok(vec![id.clone()]),
        playlistedit::Addable::Picked(ids) => return Ok(ids.clone()),
        playlistedit::Addable::Tracks(target) => target,
    };
    let ids: Vec<_> = tracks_of(client, target)
        .await?
        .into_iter()
        .map(|track| track.id)
        .filter(|id| !id.0.is_empty())
        .collect();
    if ids.is_empty() {
        return Err(crate::catalogue::Error::Other("no tracks to add".into()));
    }
    Ok(ids)
}

/// How many tracks go to the service in one call. Jellyfin names every
/// track of a call in its address, which a long album or playlist would
/// make longer than a server takes.
const ADD_CHUNK: usize = 100;

async fn add_all(
    client: &crate::catalogue::Session,
    uuid: &str,
    ids: &[crate::domain::TrackId],
) -> crate::catalogue::Result<()> {
    for chunk in ids.chunks(ADD_CHUNK) {
        client.add_tracks_to_playlist(uuid, chunk).await?;
    }
    Ok(())
}

/// `what` into the playlist `uuid`, whose size is read back after rather
/// than counted: the service may have left out what it could not add, and
/// a playlist of files, or on YouTube Music, holds a track once and leaves
/// out one it holds already. Some of several may be in when the service
/// refuses the rest, which is said; a track alone is in or it is not.
async fn add_to(
    client: &crate::catalogue::Session,
    uuid: String,
    title: &str,
    what: &playlistedit::Addable,
) -> crate::catalogue::Result<Edited> {
    let ids = ids_of(client, what).await?;
    let added = add_all(client, &uuid, &ids).await;
    added.map_err(|error| match ids.len() {
        1 => error,
        _ => partly(format!("not every track was added to {title}"), error),
    })?;
    Ok(Edited::of(format!("added to {title}"), uuid))
}

/// A new playlist named `name`, with `then_add` in it. What goes in is
/// read first: a playlist made for an album that could not be read, or
/// that holds nothing, would be left there empty.
async fn create(
    client: &crate::catalogue::Session,
    name: &str,
    then_add: Option<&playlistedit::Addable>,
) -> crate::catalogue::Result<Edited> {
    let ids = match then_add {
        Some(what) => Some(ids_of(client, what).await?),
        None => None,
    };
    let uuid = client.create_playlist(name).await?;
    let Some(ids) = ids else {
        return Ok(Edited::of(format!("created {name}"), uuid));
    };
    let added = add_all(client, &uuid, &ids).await;
    added.map_err(|error| partly(format!("{name} made, but not every track was added"), error))?;
    Ok(Edited::of(format!("added to {name}"), uuid))
}

/// `error`, met once `done` was, which it says first: the refusal alone
/// would read as if nothing had been made or added, and trying again would
/// do it twice. A session the service no longer takes stays as it is, to
/// sign out.
fn partly(done: String, error: crate::catalogue::Error) -> crate::catalogue::Error {
    match error {
        crate::catalogue::Error::Other(why) => {
            crate::catalogue::Error::Other(format!("{done}: {why}"))
        }
        expired => expired,
    }
}

/// A new playlist of the file or folder at `path`, saying how many
/// tracks it holds and how many the library lacked.
async fn import(
    client: &crate::catalogue::Session,
    path: &std::path::Path,
) -> crate::catalogue::Result<Edited> {
    let (made, left_out) = client.import_playlist(path).await?;
    let held = super::carousel::collection_detail(made.track_count, None);
    let mut said = format!("{} made: {held}", made.title);
    if left_out > 0 {
        said.push_str(&format!(", {left_out} not in the library left out"));
    }
    Ok(Edited::of(said, made.uuid))
}

/// The picture at `image` made the cover of the playlist `uuid`, or its
/// cover taken off for none. Only a file is opened, and one that is no
/// picture is refused before it is read: a path typed wrong may name a
/// pipe, which would hold the open, or a film. A service may answer with
/// no cover, or with the one it showed `before`, for a while after it
/// took the new one, as Jellyfin keeps one address for every cover of a
/// playlist: the picture itself shows then, as Sonora's own app does.
async fn cover(
    client: &crate::catalogue::Session,
    uuid: String,
    image: Option<&std::path::Path>,
    before: Option<String>,
) -> crate::catalogue::Result<Edited> {
    let picture = match image {
        Some(path) => Some(picture(path).await?),
        None => None,
    };
    let told = client.set_playlist_cover(&uuid, picture.as_deref()).await?;
    let shown = match image {
        Some(path) if told.is_none() || told == before => {
            Some(format!("file://{}", path.display()))
        }
        _ => told,
    };
    let said = match image {
        Some(_) => "cover set",
        None => "cover taken off",
    };
    Ok(Edited {
        cover: Some(Covered {
            shows: shown,
            given: image.is_some(),
        }),
        ..Edited::of(said, uuid)
    })
}

/// The bytes of the picture at `path`, or why it cannot be a cover.
async fn picture(path: &std::path::Path) -> crate::catalogue::Result<Vec<u8>> {
    use music::cover::Unusable;
    let refused =
        |why: String| crate::catalogue::Error::Other(format!("{}: {why}", path.display()));
    let file = tokio::fs::metadata(path).await.is_ok_and(|m| m.is_file());
    if !file {
        return Err(refused(Unusable::Unopenable.to_string()));
    }
    music::cover::check_file(path, false).map_err(|e| refused(e.to_string()))?;
    tokio::fs::read(path)
        .await
        .map_err(|e| refused(e.to_string()))
}

async fn apply_edit(
    client: &crate::catalogue::Session,
    edit: playlistedit::Edit,
) -> crate::catalogue::Result<Edited> {
    use playlistedit::Edit;
    match edit {
        Edit::AddTo { uuid, title, what } => add_to(client, uuid, &title, &what).await,
        Edit::Create { name, then_add } => create(client, &name, then_add.as_ref()).await,
        Edit::Import { path } => import(client, &path).await,
        Edit::Cover {
            uuid,
            image,
            before,
        } => cover(client, uuid, image.as_deref(), before).await,
        Edit::MakeSmart { name, rules, .. } => client
            .create_smart_playlist(&name, &rules)
            .await
            .map(|uuid| Edited::of(format!("{name} made"), uuid)),
        Edit::Rules {
            uuid, name, update, ..
        } => client
            .update_smart_playlist(&uuid, *update)
            .await
            .map(|()| Edited::of(format!("{name} saved"), uuid)),
        Edit::Rename { uuid, name } => client
            .rename_playlist(&uuid, &name)
            .await
            .map(|()| Edited::of(format!("renamed to {name}"), uuid)),
        Edit::Delete { uuid } => client.delete_playlist(&uuid).await.map(|()| Edited {
            deleted: true,
            ..Edited::of("playlist deleted", uuid)
        }),
        Edit::Visibility { uuid, public } => {
            let now = super::carousel::visibility(public);
            client
                .set_playlist_public(&uuid, public)
                .await
                .map(|()| Edited::of(format!("the playlist is {now} now"), uuid))
        }
    }
}

/// Whether a Sonora Sessions server answers at the address `typed`, asked
/// off the loop.
fn check_session_server(typed: String, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let tx = action_tx.clone();
    tokio::spawn(async move {
        let up = match crate::listening::server::socket(&typed) {
            Some(socket) => rooms::server::check(crate::config::http(), socket).await,
            None => Err(anyhow::anyhow!("not an address")),
        };
        if let Err(e) = &up {
            tracing::info!("no Sessions server where one was typed: {e:#}");
        }
        let _ = tx.send(Action::SessionServerChecked(typed, up.is_ok()));
    });
}

/// A link to `target`, asked of the service off the loop: its server may
/// make one, which takes a request, as sono.rs does for one that opens
/// `anywhere`. sono.rs is then asked for that page, as Sonora asks it: it
/// looks the song up on every service, and has it ready for whoever opens
/// the link.
fn share(
    app: &App,
    target: &crate::domain::Target,
    title: &str,
    anywhere: &Option<String>,
    request: RequestId,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (target, title, anywhere) = (target.clone(), title.to_owned(), anywhere.clone());
        tokio::spawn(async move {
            let link = match &anywhere {
                Some(artist) => client.universal_link(&target, &title, artist).await,
                None => client.share_link(&target).await,
            };
            let page = anywhere.and_then(|_| link.as_ref().ok().cloned());
            let _ = tx.send(shared(&client, request, title, link));
            if let Some(page) = page {
                music::universal::warm(page).await;
            }
        });
    }
}

/// The playlist `uuid` written to `path`, off the loop, as the disk may be
/// slow.
fn export(
    app: &App,
    uuid: &str,
    title: &str,
    path: &std::path::Path,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (uuid, title, path) = (uuid.to_owned(), title.to_owned(), path.to_owned());
        spawn_write(async move {
            let done = client.export_playlist(&uuid, &path).await;
            let written = Action::PlaylistExported { title, path };
            let _ = tx.send(answered(&client, done, written));
        });
    }
}

/// The file of `id` deleted off the loop. The playlists are read again
/// once it is, as it leaves those that held it.
fn delete_file(
    app: &App,
    id: &crate::domain::TrackId,
    title: &str,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (id, title) = (id.clone(), title.to_owned());
        spawn_write(async move {
            let done = client.delete_track_file(&id).await;
            let deleted = done.is_ok();
            let _ = tx.send(answered(&client, done, Action::FileDeleted { id, title }));
            if deleted {
                read_playlists_again(&client, &tx).await;
            }
        });
    }
}

/// The playlist `uuid` as the server reads it, for the editor `g` opens.
fn read_rules(
    app: &App,
    request: RequestId,
    uuid: &str,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let uuid = uuid.to_owned();
        tokio::spawn(async move {
            let _ = tx.send(match client.smart_playlist(&uuid).await {
                Ok(playlist) => Action::RulesRead {
                    request,
                    from: client,
                    playlist: Box::new(playlist),
                },
                Err(e) => refusal(&client, e),
            });
        });
    }
}

/// What the file of `id` says, read off the loop, for the form `T` opens.
fn read_tags(
    app: &App,
    request: RequestId,
    id: &crate::domain::TrackId,
    title: &str,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (id, title) = (id.clone(), title.to_owned());
        tokio::spawn(async move {
            let _ = tx.send(match client.track_tags(&id).await {
                Ok(tags) => Action::TagsRead {
                    request,
                    id,
                    title,
                    tags: Box::new(tags),
                },
                Err(e) => Action::Error(e.to_string()),
            });
        });
    }
}

/// `tags` written into the file of `id` off the loop, and a `new_year` into
/// its album's, then the folders read again, as the session lists a folder
/// as it was first read.
fn write_tags(
    app: &App,
    request: RequestId,
    id: &crate::domain::TrackId,
    title: &str,
    tags: &music::TrackTags,
    new_year: bool,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = &app.session else {
        // Answered all the same, or the form would wait for good.
        let refused = Some("not signed in".to_owned());
        let _ = action_tx.send(Action::SaveAnswered { request, refused });
        return;
    };
    let folders = app.config.local.folders();
    let keep_dates = app.state.keep_tag_dates;
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    let (held, rescans) = (app.albums_listing(id), std::sync::Arc::clone(&app.rescans));
    let (id, title, tags) = (id.clone(), title.to_owned(), tags.clone());
    spawn_write(async move {
        let read_again = async || {
            let _alone = rescans.lock().await;
            client.rescanned(folders.clone()).await
        };
        let done =
            write_to_files_left(&client, read_again(), &id, tags, new_year, keep_dates).await;
        // Before the folders are read again, which can take a while.
        let _ = tx.send(save_answered(request, &done));
        if let Err(e) = done {
            let _ = tx.send(Action::Error(e.to_string()));
            return;
        }
        let fresh = async {
            let session = read_again().await?;
            let track = session.track(&id).await?;
            let mut albums = Vec::new();
            for album in held {
                // One that cannot be read keeps saying what it did.
                if let Ok(about) = session.about_album(&album).await {
                    albums.push((album, about));
                }
            }
            Ok::<_, crate::catalogue::Error>((session, track, albums))
        };
        let _ = tx.send(match fresh.await {
            Ok((session, track, albums)) => Action::TagsWritten {
                session: std::sync::Arc::new(session),
                track: Box::new(track),
                albums,
            },
            Err(e) => Action::Error(format!(
                "the tags of {title} are written, but the folder was not read again: {e}"
            )),
        });
    });
}

/// `tags` written into the file of `id`, and a `new_year` into the files left
/// of its album: where one is gone, the folders are `read_again` first, as
/// `client` still lists it and would stop there.
async fn write_to_files_left(
    client: &crate::catalogue::Session,
    read_again: impl std::future::Future<Output = crate::catalogue::Result<crate::catalogue::Session>>,
    id: &crate::domain::TrackId,
    tags: music::TrackTags,
    new_year: bool,
    keep_dates: bool,
) -> crate::catalogue::Result<()> {
    let fresh = match new_year && client.album_lost_a_file(id).await {
        true => Some(read_again.await?),
        false => None,
    };
    let session = fresh.as_ref().unwrap_or(client);
    session.set_track_tags(id, tags, new_year, keep_dates).await
}

/// The track as its file now reads in the queue and the history, which is
/// saved again, and its lyrics looked up by its new tags.
fn retag_queue(
    app: &mut App,
    session: &crate::catalogue::Session,
    fresh: &crate::domain::Track,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if !app.on_the_service_of(session) {
        return;
    }
    app.queue.retag(fresh);
    app.keep_history();
    look_up_again(app, session, fresh, action_tx);
}

/// Lets go of the lyrics found by the tags `fresh` had, and looks them up
/// again where the pane is open on it. Those of the track playing stay
/// where its new tags ask the same, as after a change of the year: Sonora
/// keeps them so. An ISRC taken off the file asks anew all the same, where
/// a listing that leaves one out would not: the words kept may be those of
/// the recording a wrong one named.
fn look_up_again(
    app: &mut App,
    session: &crate::catalogue::Session,
    fresh: &crate::domain::Track,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let query = lyricsview::query(&app.as_playing(fresh), session.slug(), session.kind());
    let asked = app.lyrics_ask(&fresh.id);
    if asked.is_some_and(|(asked, _)| asked.asks_same(&query) && asked.isrc == query.isrc) {
        return;
    }
    app.lyrics.found.remove(&fresh.id);
    // One still out by the old tags could answer after the new one.
    let out = app.lyrics_task.take_if(|(id, _)| *id == fresh.id);
    if let Some((_, search)) = out {
        search.abort();
    }
    if app.lyrics.open {
        // Taken up once `update` has given the track playing its new tags,
        // and for that one alone.
        let _ = action_tx.send(Action::LoadLyrics(fresh.id.clone()));
    }
}

/// `then`, once `done` went through; an expired sign-in is told as one,
/// as any request's is.
fn answered(
    client: &std::sync::Arc<crate::catalogue::Session>,
    done: crate::catalogue::Result<()>,
    then: Action,
) -> Action {
    match done {
        Ok(()) => then,
        Err(e) => refusal(client, e),
    }
}

/// What the loop is told of a request a key made and that failed: a session
/// the service no longer takes signs out, and anything else is said.
fn refusal(
    client: &std::sync::Arc<crate::catalogue::Session>,
    error: crate::catalogue::Error,
) -> Action {
    match error {
        crate::catalogue::Error::Unauthorized => from_session(client, Action::AskRefused),
        error => Action::Error(error.to_string()),
    }
}

/// The answer to `request`, for the link to `title`; an expired sign-in
/// is told as one, as any request's is.
fn shared(
    client: &std::sync::Arc<crate::catalogue::Session>,
    request: RequestId,
    title: String,
    link: crate::catalogue::Result<String>,
) -> Action {
    match link {
        Err(crate::catalogue::Error::Unauthorized) => from_session(client, Action::AskRefused),
        link => Action::Shared {
            request,
            link: link.map(|link| (title, link)).map_err(|e| e.to_string()),
        },
    }
}

fn remove_from_playlist(
    app: &App,
    uuid: &str,
    rows: &[crate::domain::TrackId],
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (uuid, rows) = (uuid.to_owned(), rows.to_vec());
        tokio::spawn(async move {
            let done = client.remove_tracks_from_playlist(&uuid, &rows).await;
            tell_removal(&client, &tx, uuid, rows.len(), done).await;
        });
    }
}

/// The service's answer to `rows` taken out of `uuid`, which has no word
/// of its own: `x` said it as they left the list. A refusal names the
/// playlist, rather than going out as any other error: `x` waits on that
/// playlist until its removal has an answer. A session the service no
/// longer takes signs out, as a load does.
async fn tell_removal(
    client: &std::sync::Arc<crate::catalogue::Session>,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
    uuid: String,
    rows: usize,
    done: crate::catalogue::Result<()>,
) {
    match done {
        Ok(()) => {
            let done = Edited {
                count_delta: -(rows as i32),
                ..Edited::of("", uuid)
            };
            finish_edit(client, tx, Ok(done)).await;
        }
        Err(crate::catalogue::Error::Unauthorized) => {
            let _ = tx.send(from_session(client, Action::SessionExpired));
        }
        Err(e) => {
            // The service stops at the first track it refuses, with those
            // before it taken out: the count on the card is read again.
            list_playlists(client, tx).await;
            let why = e.to_string();
            let _ = tx.send(Action::RemovalRefused { uuid, why });
        }
    }
}

fn reorder_playlist(
    app: &App,
    uuid: &str,
    seen: &[String],
    wanted: &[String],
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (uuid, seen, wanted) = (uuid.to_owned(), seen.to_vec(), wanted.to_vec());
        tokio::spawn(async move {
            let answer = match client.reorder_playlist(&uuid, &seen, &wanted).await {
                Err(crate::catalogue::Error::Unauthorized) => Action::AskRefused,
                moved => Action::PlaylistReordered {
                    uuid,
                    wanted,
                    refused: moved.err().map(|e| e.to_string()),
                },
            };
            let _ = tx.send(from_session(&client, answer));
        });
    }
}

fn toggle_favourite(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let selected = app.selected_track();
    if let (Some(session), Some(track)) = (&app.session, selected) {
        let client = std::sync::Arc::clone(session);
        let (id, tx) = (track.id.clone(), action_tx.clone());
        // What it should become, decided here so the request
        // matches what the user saw when they pressed it.
        let wanted = !app.favourites.tracks.contains(&id);
        tokio::spawn(async move {
            match client.set_track_favourite(&id, wanted).await {
                // The reply carries the track, so a slow one
                // cannot mark whatever is selected by the
                // time it lands.
                Ok(()) => {
                    let changed = Action::FavouriteChanged {
                        track: Box::new(track),
                        favourite: wanted,
                    };
                    let _ = tx.send(from_session(&client, changed));
                }
                Err(e) => {
                    let _ = tx.send(refusal(&client, e));
                }
            }
        });
    }
}

/// Enter on a track: it plays, from `from` along it, and the list it
/// stands in is what follows.
fn activate_selection(
    app: &mut App,
    from: Duration,
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    // A row that cannot play takes no press, as in Sonora: the queue stays
    // as it was, and the status line says why.
    if app
        .selected_track()
        .is_some_and(|track| app.refused(&track))
    {
        return;
    }
    // Playing from a list queues the whole list, so what
    // follows this track is already decided.
    let (list, at) = app.selected_list();
    let origin = app.selected_origin(&list);
    tracing::debug!(
        list = list.len(),
        at,
        showing = ?app.showing(),
        "activate: the list under the selection"
    );
    if !list.is_empty() {
        queue_list(app, list, at, origin);
    }
    let selected = app.selected_track();
    start_track_from(app, selected, from, cmd_tx);
}

/// `list` in the queue from its track `at` on, shuffled if the queue was.
fn queue_list(
    app: &mut App,
    list: Vec<crate::domain::Track>,
    at: usize,
    origin: Option<crate::playback::Origin>,
) {
    app.give_up_folder();
    let lit = app.queue.uid_at(app.queue_list.selected);
    let (queue, rng) = (&mut app.queue, &mut crate::playback::clock_rng());
    // A new context rather than a new queue: what the
    // user put next by hand outlives the album it was
    // queued over, and the radio trailing the old one
    // goes. Repeat is the player's mode, not the
    // queue's contents, so it is left alone.
    match queue.shuffled() {
        true => queue.start_context_shuffled(list, at, origin, rng),
        false => queue.start_context(list, at, origin),
    }
    app.follow_queue_cursor(lit, app.queue.position());
}

/// Reads the tracks another app of the service added to what is to come:
/// those it was told of have a name to go by. One that cannot be read is
/// left out.
fn take_queue(
    app: &App,
    request: RequestId,
    upcoming: &[music::connect::QueuedTrack],
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    use crate::playback::Wanted;
    let Some(session) = app.session.clone() else {
        return;
    };
    let (upcoming, tx) = (upcoming.to_vec(), action_tx.clone());
    tokio::spawn(async move {
        let each = upcoming.into_iter().map(|track| async {
            if !track.uid.is_empty() {
                return Some(Wanted::Here(track.uid));
            }
            let read = session.track(&crate::domain::TrackId(track.id)).await;
            read.map(|track| Wanted::Added(track.into()))
                .inspect_err(|e| tracing::warn!("a track queued elsewhere is left out: {e}"))
                .ok()
        });
        let upcoming = futures::future::join_all(each).await;
        let upcoming = upcoming.into_iter().flatten().collect();
        let _ = tx.send(Action::QueueTaken { request, upcoming });
    });
}

/// Reads the track another app of the service started, with the album or
/// playlist around it where it plays from one that lists it.
fn take_over(
    app: &App,
    request: RequestId,
    state: &std::sync::Arc<music::connect::Snapshot>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    use crate::shell::sharing::Started;
    use music::connect::Collection;
    let (Some(session), Some(started)) = (app.session.clone(), &state.track) else {
        return;
    };
    let (id, state) = (crate::domain::TrackId(started.id.clone()), state.clone());
    let tx = action_tx.clone();
    tokio::spawn(async move {
        let around = match &state.context {
            Some(Collection::Album(id)) => session.album_tracks(id).await,
            Some(Collection::Playlist(id)) => session.playlist_tracks(id).await,
            Some(Collection::Saved) => session.favourite_tracks().await.map(|(tracks, _)| tracks),
            _ => Ok(Vec::new()),
        };
        let around = around
            .inspect_err(|e| tracing::warn!("what was started elsewhere plays alone: {e}"))
            .unwrap_or_default();
        let mut copies = (around.iter().enumerate()).filter(|(_, track)| track.id == id);
        // Nothing says which of two copies was started, nor so what follows.
        let only = copies.next().filter(|_| copies.next().is_none());
        let started = match only.map(|(at, _)| at) {
            Some(at) => Some(Started {
                tracks: around,
                at,
                origin: state.context.clone(),
            }),
            None => (session.track(&id).await)
                .inspect_err(|e| tracing::warn!("could not read what was started elsewhere: {e}"))
                .ok()
                .map(|track| Started {
                    tracks: vec![track],
                    at: 0,
                    origin: None,
                }),
        };
        let _ = tx.send(Action::TakenOver {
            request,
            started,
            state,
        });
    });
}

/// The queue follows the track another app started, from where it got to:
/// the player has it on already and goes on with it. One that could not be
/// read, or may not play here, gives way to the track there was: the player
/// let go of that one, and would stop under a bar that says it plays.
fn taken_over(
    app: &mut App,
    started: Option<&crate::shell::sharing::Started>,
    state: &music::connect::Snapshot,
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    let found = started.and_then(|started| Some((started, started.tracks.get(started.at)?)));
    let Some((started, track)) = found else {
        app.say("could not read what was started elsewhere");
        return back_to_ours(app, cmd_tx);
    };
    if app.refused(track) {
        return back_to_ours(app, cmd_tx);
    }
    let origin = started.origin.clone().map(|from| crate::playback::Origin {
        from: crate::catalogue::Context::Collection(from),
        whole: true,
    });
    queue_list(app, started.tracks.clone(), started.at, origin);
    let at = (state.live_position(), state.playing);
    load_track(app, Some(track.clone()), at, cmd_tx);
}

/// The track in the bar loaded again, or the player stopped where it held
/// none.
fn back_to_ours(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    if app.unloaded || app.now_playing.track.is_none() {
        let _ = cmd_tx.send(crate::playback::Cmd::Stop);
    }
    reload_track(app, cmd_tx);
}

/// Autoplay: the queue is nearly out. The station built on its last
/// track is fetched and appended -- so what follows is a queue like any
/// other and the skip keys work on it.
fn autoplay(
    app: &App,
    seed: &crate::domain::TrackId,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let (seed, skip_ai) = (seed.clone(), !app.config.playback.ai);
        tokio::spawn(async move {
            match client.track_radio(&seed, skip_ai).await {
                Ok(tracks) if !tracks.is_empty() => {
                    tracing::info!("autoplay: {} tracks", tracks.len());
                    let _ = tx.send(Action::QueueRadio { seed, tracks });
                }
                Ok(_) => {
                    tracing::info!("autoplay: nothing follows {seed:?}");
                    let _ = tx.send(Action::AutoplayFailed(seed.clone()));
                }
                Err(e) => {
                    tracing::warn!("autoplay failed: {e}");
                    let _ = tx.send(Action::AutoplayFailed(seed.clone()));
                }
            }
        });
    }
}

/// Smart shuffle: the service is asked for the songs to mix into the list
/// playing, and the queue told what came, or that nothing did.
fn recommend(
    app: &App,
    draw: &crate::playback::Draw,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = &app.session else {
        return;
    };
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    let (draw, skip_ai) = (draw.clone(), !app.config.playback.ai);
    tokio::spawn(async move {
        let found = client.recommendations(&draw.mixed, draw.from, skip_ai);
        let found = found
            .await
            .map_err(|e| tracing::warn!("smart shuffle: {e}"));
        let round = draw.round;
        let found = found.ok();
        // Another service's songs cannot play here, and the queue counts
        // its rounds from nought again for each.
        let answer = Action::Recommended { round, found };
        let _ = tx.send(from_session(&client, answer));
    });
}

fn run_search(app: &App, query: &str, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    if let Some(session) = &app.session {
        let client = std::sync::Arc::clone(session);
        tokio::spawn(search_for(client, query.to_owned(), action_tx.clone()));
    }
}

/// Searches for `query`, telling the shell what it has found as each kind
/// lands, then the whole answer.
async fn search_for(
    client: std::sync::Arc<crate::catalogue::Session>,
    query: String,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let send = |found| {
        let (from, answer) = (std::sync::Arc::clone(&client), Box::new(found));
        let _ = t.send(Action::SearchAnswered { from, answer });
    };
    let show = |found| send(Action::SearchPreview(Box::new(found)));
    match client.search(&query, show).await {
        Ok((results, trouble)) => {
            tracing::info!("search {query:?}: {} results", results.total());
            send(Action::SearchLoaded(Box::new(results)));
            if let Some(trouble) = trouble {
                tracing::warn!("search {query:?}: {trouble}");
                let _ = t.send(Action::Error(trouble));
            }
        }
        Err(crate::catalogue::Error::Unauthorized) => {
            let _ = t.send(from_session(&client, Action::SessionExpired));
        }
        Err(e) => {
            tracing::warn!("search {query:?} failed: {e}");
            let message = e.to_string();
            send(Action::SearchFailed { query, message });
        }
    }
}

fn load_list(
    app: &App,
    section: sidebar::Section,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        load_section(session, section, !app.config.playback.ai, action_tx);
    }
}

/// The list `section` shows and what its cards are marked with, read again.
fn refresh(
    app: &App,
    section: sidebar::Section,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        load_section(session, section, !app.config.playback.ai, action_tx);
        load_marks(session, action_tx);
    }
}

/// The service asked which of `tracks`, coming up in the queue, are made
/// by AI; the answer names the account it came from.
fn ask_ai_marks(
    app: &App,
    tracks: &[crate::domain::Track],
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
        let tracks = tracks.to_vec();
        tokio::spawn(async move {
            let read = client.made_by_ai(&tracks).await.map_err(|e| e.to_string());
            let _ = tx.send(Action::AiMarked { from: client, read });
        });
    }
}

fn load_picks(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    if let Some(session) = &app.session {
        let (client, t) = (std::sync::Arc::clone(session), action_tx.clone());
        tokio::spawn(async move {
            let read = client.editors_picks().await.map(Box::new);
            if let Err(e) = &read {
                tracing::warn!("could not load the editors' picks: {e}");
            }
            let _ = t.send(match read {
                Err(crate::catalogue::Error::Unauthorized) => {
                    from_session(&client, Action::SessionExpired)
                }
                read => Action::PicksLoaded {
                    from: client,
                    read: read.map_err(|e| e.to_string()),
                },
            });
        });
    }
}

fn load_explore(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    if let Some(session) = &app.session {
        let (client, t) = (std::sync::Arc::clone(session), action_tx.clone());
        tokio::spawn(async move {
            match client.explore().await {
                Ok(home) => {
                    tracing::info!("loaded explore: {} rows", home.rows.len());
                    let home = Action::ExploreLoaded(Box::new(home));
                    let _ = t.send(from_session(&client, home));
                }
                Err(e) => load_failed(&client, sidebar::Section::Explore, &e, &t),
            }
        });
    }
}

fn load_stations(app: &App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    if let Some(session) = &app.session {
        let (client, t) = (std::sync::Arc::clone(session), action_tx.clone());
        tokio::spawn(async move {
            match client.radio_stations().await {
                Ok(stations) => {
                    let from = client;
                    let _ = t.send(Action::StationsLoaded { from, stations });
                }
                Err(e) => load_failed(&client, sidebar::Section::Radio, &e, &t),
            }
        });
    }
}

/// A reading of the new releases: how many months back, of which
/// artists (every one followed when none), and its number.
type ReleasesAsked = (i64, Option<Vec<crate::library::Artist>>, u64);

/// What the artists followed brought out in the last `months`, counted
/// back from today where the listener is.
fn load_releases(
    app: &App,
    (months, of, asked): ReleasesAsked,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(session) = &app.session {
        let (client, t) = (std::sync::Arc::clone(session), action_tx.clone());
        let today = crate::library::today();
        let since = crate::library::months_before(today, months);
        tokio::spawn(async move {
            let read = client.new_releases(since, of.clone()).await;
            let _ = t.send(releases_read(&client, (months, of, asked), today, read));
        });
    }
}

/// The answer to a reading of the new releases. A failure answers too, as
/// the reading under way is over; a sign-in refused signs out, as any
/// request's does.
fn releases_read(
    client: &std::sync::Arc<crate::catalogue::Session>,
    (months, _, asked): ReleasesAsked,
    today: jiff::civil::Date,
    read: crate::catalogue::Result<Vec<crate::library::Heard>>,
) -> Action {
    match read {
        Err(crate::catalogue::Error::Unauthorized) => from_session(client, Action::SessionExpired),
        read => Action::ReleasesLoaded {
            from: std::sync::Arc::clone(client),
            asked,
            months,
            today,
            read: read.map_err(|e| e.to_string()),
        },
    }
}

/// The edit made on the server, then the stations as it keeps them now.
fn edit_station(
    app: &App,
    edit: crate::shell::StationEdit,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    use crate::shell::StationEdit;
    if let Some(session) = &app.session {
        let (client, t) = (std::sync::Arc::clone(session), action_tx.clone());
        tokio::spawn(async move {
            let made = match &edit {
                StationEdit::Add(draft) => client.add_radio_station(draft).await,
                StationEdit::Change { id, draft } => client.edit_radio_station(id, draft).await,
                StationEdit::Remove { id, .. } => client.remove_radio_station(id).await,
            };
            if let Err(e) = made {
                let _ = t.send(refusal(&client, e));
                return;
            }
            let said = edit.said(true);
            match client.radio_stations().await {
                Ok(stations) => {
                    let from = client;
                    let _ = t.send(Action::StationEdited {
                        from,
                        said,
                        stations,
                    });
                }
                Err(e) => {
                    let made = format!("{said}, but the stations could not be read again: {e}");
                    // First, as a refused sign-in signs out next.
                    let _ = t.send(from_session(&client, Action::Error(made)));
                    load_failed(&client, sidebar::Section::Radio, &e, &t);
                }
            }
        });
    }
}

fn toggle_pause(app: &App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    // Nothing loaded to pause or resume: play loads the track held. A radio
    // station is let go of instead.
    if app.unloaded || app.plays_station() {
        return;
    }
    let cmd = if app.now_playing.playing {
        crate::playback::Cmd::Pause
    } else {
        crate::playback::Cmd::Resume
    };
    let _ = cmd_tx.send(cmd);
}

fn look_for_cdm(
    app: &mut App,
    finding: tokio::task::JoinHandle<Option<music::drm::Found>>,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let tx = action_tx.clone();
    let task = tokio::spawn(async move {
        let found = finding.await.ok().flatten();
        let _ = tx.send(Action::CdmFound(found.map(|f| f.origin)));
    });
    app.cdm_task = Some(task.abort_handle());
}

/// Download, show the terms, wait for the word, install. The archive
/// stays in this task: the screen only sees the terms.
fn download_cdm(
    app: &mut App,
    offering: impl std::future::Future<Output = anyhow::Result<music::drm::Offer>> + Send + 'static,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let (answer, asked) = tokio::sync::oneshot::channel();
    app.cdm_answer = Some(answer);
    let tx = action_tx.clone();
    let task = tokio::spawn(async move {
        let offer = match offering.await {
            Ok(offer) => offer,
            Err(e) => {
                tracing::warn!("widevine: cannot download the module: {e:#}");
                let _ = tx.send(Action::CdmFailed(format!(
                    "could not download the Widevine module: {e:#}"
                )));
                return;
            }
        };
        let _ = tx.send(Action::CdmOffered {
            version: offer.version().to_owned(),
            license: offer.license().to_owned(),
        });
        if asked.await != Ok(true) {
            return;
        }
        install_cdm(offer, &tx).await;
    });
    app.cdm_task = Some(task.abort_handle());
}

async fn install_cdm(offer: music::drm::Offer, tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    match tokio::task::spawn_blocking(move || offer.install()).await {
        Ok(Ok(found)) => {
            tracing::info!("widevine: installed into the store");
            let _ = tx.send(Action::CdmReady(found.origin));
        }
        Ok(Err(e)) => {
            tracing::warn!("widevine: cannot install the module: {e:#}");
            let _ = tx.send(Action::CdmFailed(format!(
                "could not install the Widevine module: {e:#}"
            )));
        }
        Err(_) => {
            let _ = tx.send(Action::CdmFailed(
                "the Widevine install task went away".into(),
            ));
        }
    }
}

/// Reads `peek`'s page for the opening to come, and says when it is done,
/// so the page that waited is read next.
fn read_ahead(
    app: &App,
    peek: &crate::catalogue::Peek,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    // Asked for only on a session: `ahead::worth` turns down the rest.
    let Some(client) = app.session.clone() else {
        return;
    };
    let (peek, tx) = (peek.clone(), action_tx.clone());
    tokio::spawn(async move {
        let began = std::time::Instant::now();
        match client.read_ahead(&peek).await {
            Ok(()) => tracing::debug!("ahead: read {peek:?} in {:?}", began.elapsed()),
            Err(e) => tracing::debug!("ahead: cannot read {peek:?}: {e}"),
        }
        let _ = tx.send(Action::ReadAheadDone);
    });
}

fn load_lyrics(
    app: &mut App,
    id: &crate::domain::TrackId,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some((query, own)) = app.lyrics_ask(id) {
        let held = app.lyrics.found.entry(id.clone());
        held.or_insert(lyricsview::Found::Searching);
        let (of, tx) = (id.clone(), action_tx.clone());
        let preferred = app.config.lyrics.prefer.preference();
        let search = tokio::spawn(async move {
            let show = |found| {
                let id = of.clone();
                let _ = tx.send(Action::LyricsLoaded { id, found });
            };
            let found = lyricsview::search(query, own, preferred, show).await;
            let _ = tx.send(Action::LyricsLoaded { id: of, found });
        });
        let search = (id.clone(), search.abort_handle());
        // The one before is given up, unless it is for a station's song:
        // its answer is kept under that song's own key, and a station that
        // names two notes in turn faster than the slowest source answers
        // would have the words of neither.
        if let Some((of, before)) = app.lyrics_task.replace(search) {
            if !crate::catalogue::Session::is_station(&of) {
                before.abort();
            }
        }
    }
}

/// The next page of an artist's singles, sent back among their records
/// for the page `request` opened. A page the service fails on is said as
/// any failed request is, and one it refuses asks for the sign-in again,
/// unless the feed reads from a session since replaced.
fn read_singles(
    app: &App,
    request: RequestId,
    feed: &crate::catalogue::ReleaseFeed,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let client = app.session.clone().filter(|session| session.reads(feed));
    let (feed, tx) = (feed.clone(), action_tx.clone());
    tokio::spawn(async move {
        let (records, failure) = feed.next().await;
        let _ = tx.send(Action::SinglesRead { request, records });
        if let (Some(client), Some(error)) = (client, failure) {
            let _ = tx.send(refusal(&client, error));
        }
    });
}

/// A page of the comments on the song playing, sent back for the round
/// it was asked in: the first one is read once the feed is opened.
fn read_comments(
    app: &App,
    ask: &commentsview::Ask,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = app.session.clone() else {
        return;
    };
    let of = app.comments.song(app.now_playing.track.as_ref());
    let track = of.filter(|t| t.id == ask.id).cloned();
    let (round, feed, tx) = (ask.round, ask.feed.clone(), action_tx.clone());
    let (id, replies) = (ask.id.clone(), ask.replies.clone());
    tokio::spawn(async move {
        let feed = match (feed, &replies, track) {
            (Some(feed), _, _) => Ok(feed),
            (None, Some(asked), _) => session.comment_replies(&id, &asked.thread).await,
            (None, None, Some(track)) => session.comments(&track).await,
            (None, None, None) => return,
        };
        let read = match feed {
            Ok(feed) => commentsview::read(feed).await,
            Err(error) => {
                tracing::info!(%error, "comments not opened");
                commentsview::Read::Failed
            }
        };
        let replies = replies.map(|asked| asked.comment);
        let _ = tx.send(Action::CommentsRead {
            round,
            replies,
            read,
        });
    });
}

/// What a song's page shows beyond the page itself, each read on its
/// own so the slower holds the others back from nothing: what listeners
/// made of it, how loud it is along its length, the first comments on it,
/// which playlists hold it, and the songs it offers after it, which a
/// service that builds no station leaves out.
fn read_listening(
    app: &App,
    request: RequestId,
    seed: &crate::domain::TrackId,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = app.session.clone() else {
        return;
    };
    let (client, id, tx) = (session.clone(), seed.clone(), action_tx.clone());
    tokio::spawn(async move {
        let audience = Box::new(client.audience(&id).await);
        let _ = tx.send(Action::SongAudience { request, audience });
    });
    if let Some(song) = app.song.page.as_ref().map(|page| page.track.clone()) {
        let (client, tx) = (session.clone(), action_tx.clone());
        let asked = song.clone();
        tokio::spawn(async move {
            let comments = client.first_comments(&asked).await;
            let _ = tx.send(Action::SongComments { request, comments });
        });
        let (client, tx) = (session.clone(), action_tx.clone());
        tokio::spawn(async move {
            if let Some(wave) = client.waveform(&song).await.map(Box::new) {
                let _ = tx.send(Action::SongWaveform { request, wave });
            }
        });
    }
    read_holding(
        app,
        vec![(request, seed.clone())],
        &app.playlists,
        action_tx,
    );
    let Some(song) = app.song.page.as_ref().map(|page| page.track.clone()) else {
        return;
    };
    let tx = action_tx.clone();
    let skip_ai = !app.config.playback.ai;
    tokio::spawn(async move {
        match session.songs_like(&song, skip_ai).await {
            Ok(tracks) => {
                let _ = tx.send(Action::SongsLike { request, tracks });
            }
            Err(error) => tracing::info!(%error, "no songs like {:?}", song.id),
        }
    });
}

/// Which of the account's own `playlists` hold the song of each of the
/// `pages`, named by the request they were read for.
fn read_holding(
    app: &App,
    pages: Vec<(RequestId, crate::domain::TrackId)>,
    playlists: &[crate::library::Playlist],
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = app.session.clone() else {
        return;
    };
    let own = playlists.iter().filter(|p| p.owned || p.takes_tracks);
    let own: Vec<String> = own.map(|p| p.uuid.clone()).collect();
    let tx = action_tx.clone();
    tokio::spawn(async move {
        for (request, song) in pages {
            let holding = session.holding(&song, &own).await;
            let _ = tx.send(Action::SongHeld { request, holding });
        }
    });
}

fn load_skips(
    app: &App,
    id: &crate::domain::TrackId,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = app.session.clone() else {
        return;
    };
    let (id, tx) = (id.clone(), action_tx.clone());
    tokio::spawn(async move {
        match session.skip_segments(&id).await {
            Ok(segments) => {
                let _ = tx.send(Action::SkipsLoaded { id, segments });
            }
            // Played through, as a video nobody marked is, until it is
            // played again after another or skipping is turned off and on.
            Err(e) => tracing::warn!("sponsorblock: {e}"),
        }
    });
}

/// The outputs the system offers, read off the loop: listing opens
/// devices on some systems.
fn list_outputs(action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let tx = action_tx.clone();
    tokio::spawn(async move {
        if let Ok(devices) = tokio::task::spawn_blocking(music::output::devices).await {
            let _ = tx.send(Action::OutputsListed(settings::listed(devices)));
        }
    });
}

/// The output and sample-rate following the config names, before anything
/// plays. One that is not connected gives way to the system's default.
pub(crate) fn choose_output(audio: &crate::config::AudioConfig) {
    music::output::choose_device(Some(audio.output.clone()).filter(|id| !id.is_empty()));
    music::output::choose_match_rate(audio.match_rate);
}

/// Gives a direct output back to the other apps, as the app ends: macOS
/// would leave it at the rate of the last track, where elsewhere the rate
/// goes with the stream. No track's rate is followed from here, as an output
/// or a song still loading may take it once more.
pub fn let_output_go() {
    if cfg!(target_os = "macos") {
        within(LAST_WAIT, || {
            music::output::choose_match_rate(false);
            music::output::release_hold();
        });
    }
}

/// `work` done on a thread of its own, left behind once `limit` is up:
/// CoreAudio can take ten seconds to give up on a device, and the locks it
/// is asked under may be held by the very thread whose panic ends the app.
fn within(limit: Duration, work: impl FnOnce() + Send + 'static) {
    // Dropped by the thread as it ends, or with it where none can start.
    let (working, done) = std::sync::mpsc::channel::<()>();
    let _ = std::thread::Builder::new().spawn(move || {
        work();
        drop(working);
    });
    let _ = done.recv_timeout(limit);
}

/// Opens the output picked on its row of Settings, or the one in use again,
/// off the loop since CoreAudio can take ten seconds to give up on a
/// device, and plays on it once it has opened.
fn use_output(app: &mut App, action_tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let in_use = &app.config.audio.output;
    let output = app.settings.output.as_ref().unwrap_or(in_use);
    let id = Some(output.clone()).filter(|id| !id.is_empty());
    let label = settings::output_label(output, &app.outputs);
    let wanted = id.clone();
    let opening = async move {
        tokio::task::spawn_blocking(move || music::output::open(wanted.as_deref()))
            .await
            .map_err(anyhow::Error::from)
            .and_then(|opened| opened)
    };
    open_output(app, (id, label), opening, action_tx);
}

/// Plays on the output `opening` opens, in place of another chosen before
/// it and still opening.
fn open_output<T: Send + 'static>(
    app: &mut App,
    (id, label): (Option<String>, String),
    opening: impl std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    match &app.output_task {
        // Opened a second time, it would only answer later.
        Some((earlier, task)) if *earlier == id && !task.is_finished() => return,
        Some((_, task)) => task.abort(),
        None => {}
    }
    let (chosen, tx) = (id.clone(), action_tx.clone());
    let task = tokio::spawn(async move {
        match opening.await {
            Ok(held) => {
                music::output::choose_device(chosen.clone());
                let id = chosen.unwrap_or_default();
                let _ = tx.send(Action::OutputOpened(Ok(settings::Output { id, label })));
                // Held a moment, for the engine starting again to join it
                // rather than open the device a second time.
                tokio::spawn(async {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    drop(held);
                });
            }
            Err(error) => {
                let _ = tx.send(Action::OutputOpened(Err(format!(
                    "could not open {label}: {error:#}"
                ))));
            }
        }
    });
    app.output_task = Some((id, task.abort_handle()));
}

/// A fresh engine on the same session, picking the track back up where
/// it was, paused if it was paused.
fn restart_engine(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    if let Some(session) = &app.session {
        let _ = cmd_tx.send(crate::playback::Cmd::Attach {
            factory: session.playback(),
            options: app.playback_options(),
        });
        reload_track(app, cmd_tx);
    }
}

/// The track playing loaded again where it was, paused if it was.
fn reload_track(app: &mut App, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    use crate::playback::Cmd;
    app.forget_line_up();
    app.retuned = false;
    let at = app.along();
    // A track waiting with nothing loaded stays so: loading it would
    // start a listen, and the bar, for a track nobody played.
    if let Some(track) = app.now_playing.track.as_ref().filter(|_| !app.unloaded) {
        let id = track.id.clone();
        let load = match app.now_playing.playing {
            true => Cmd::Reload(id, at),
            false => Cmd::ReloadPaused(id, at),
        };
        let _ = cmd_tx.send(load);
    }
}

/// The audio settings, handed to the engine as it plays. A track lined up
/// behind the one playing was joined, or not, by the old gapless setting:
/// it is taken back, and the next pass lines it up again.
fn retune(
    app: &mut App,
    which: crate::shell::settings::Setting,
    cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>,
) {
    let _ = cmd_tx.send(crate::playback::Cmd::Retune(app.playback_options()));
    app.retuned = true;
    let gapless = which == crate::shell::settings::Setting::Gapless;
    if gapless && app.lined_up.take().is_some() {
        let _ = cmd_tx.send(crate::playback::Cmd::Unline);
    }
}

fn seek(app: &mut App, forward: bool, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    if let Some(to) = app.seek_target(forward) {
        seek_to(app, to, cmd_tx);
    }
}

fn seek_to(app: &mut App, to: Duration, cmd_tx: &std::sync::mpsc::Sender<crate::playback::Cmd>) {
    let _ = cmd_tx.send(crate::playback::Cmd::Seek(to));
    app.tally.seeks += 1;
    // Discord's clock starts again from where this lands.
    app.presence_shown = None;
}

/// How long quitting waits at most for what is still under way: for what
/// goes out as the app shuts down, for the output to be let go, then for
/// what its threads are doing once the terminal is back.
pub const LAST_WAIT: Duration = Duration::from_secs(3);

/// Shared with each write to the user's own files while it goes on.
static WRITING: std::sync::LazyLock<std::sync::Arc<()>> =
    std::sync::LazyLock::new(std::sync::Arc::default);

/// `write` carried out off the loop, on the user's own files: once it has
/// begun, quitting waits for it, however long it takes.
fn spawn_write(write: impl std::future::Future<Output = ()> + Send + 'static) {
    let writing = std::sync::Arc::clone(&WRITING);
    tokio::spawn(async move {
        write.await;
        drop(writing);
    });
}

async fn shut_down(app: &mut App, let_go: impl FnOnce()) {
    app.keep_queue();
    if let Some(presence) = &app.presence {
        let _ = presence.send(crate::presence::Presence::Off);
    }
    // On the way out: the listen in progress, if it earned it, the track's
    // stop for the service it came from, and whatever is waiting. Awaited,
    // briefly, since nothing runs after this: a listen still going out
    // stays in the backlog file for the next run.
    app.settle_listen(app.now_playing.position, music::Cause::Listener);
    app.show_now_playing();
    let (outbox, scrobble) = (&mut app.scrobble_outbox, &app.config.scrobble);
    outbox.share_favourites(&app.scrobblers, scrobble);
    let favourites = outbox.close_favourites();
    let sending = crate::scrobble::drain(&app.scrobblers, outbox);
    let heard = outbox.close();
    let heard = async move {
        if let Some(heard) = heard {
            let _ = heard.await;
        }
    };
    let listens = futures::future::join(futures::future::join_all(sending), heard);
    let listens = tokio::time::timeout(LAST_WAIT, listens);
    // Cut short apart: a listen has its backlog file, a favourite not
    // shared and a row taken out have only the log to say so.
    let favourites = tokio::time::timeout(LAST_WAIT, favourites);
    let held = tokio::time::timeout(LAST_WAIT, write_held_back(app));
    let (_, favourites, held) = futures::future::join3(listens, favourites, held).await;
    if favourites.is_err() {
        tracing::warn!("closed before every favourite was shared with the scrobblers");
    }
    if held.is_err() {
        tracing::warn!("closed before the service took out every track x removed");
    }
    // Of the output, last, as the music plays on until here.
    let_go();
}

/// End the app's runtime, whose threads get `limit` to finish what they are
/// in the middle of: a folder scanned, a name looked up, an output opened.
/// Dropped, it would wait for all of it, and the shell's prompt with it.
pub fn close_runtime(runtime: tokio::runtime::Runtime, limit: Duration) {
    runtime.shutdown_timeout(limit);
    // What is on its way into the user's files is let through all the same:
    // the process ending there would leave a song half copied, or half
    // written where its folder takes no copy.
    while std::sync::Arc::strong_count(&WRITING) > 1 {
        std::thread::sleep(FRAME);
    }
}

/// The rows `x` took out of a playlist while their word is still up, sent
/// to the service: they left the screen, and no tick comes to send them.
fn write_held_back(app: &mut App) -> impl std::future::Future<Output = ()> {
    let held = app.held_back();
    let (session, at) = (app.session.clone(), app.signed_in_at.clone());
    async move {
        let Some(mut session) = session else { return };
        for (uuid, rows) in held {
            let mut done = session.remove_tracks_from_playlist(&uuid, &rows).await;
            // Nor does anything come to open the session again.
            if matches!(done, Err(crate::catalogue::Error::Unauthorized)) {
                let again = session.reopened().await.ok();
                let again = again.filter(|again| again.location() == at);
                if let Some(again) = again.filter(|again| again.same_account(&session)) {
                    session = again.into();
                    done = session.remove_tracks_from_playlist(&uuid, &rows).await;
                }
            }
            if let Err(e) = done {
                tracing::warn!("could not take the tracks out of {uuid}: {e}");
            }
        }
    }
}

/// Fetch everything a signed-in session needs.
///
/// Called both after a fresh login and when a stored session is resumed at
/// startup — the second case is easy to forget, and forgetting it means the
/// app opens already signed in and shows nothing at all.
///
/// Each fetch is its own task so a slow one does not hold up the others; the
/// home page is by far the largest response.
fn load_collection(
    catalogue: std::sync::Arc<crate::catalogue::Session>,
    skip_ai: bool,
    tx: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    for section in READ_AT_SIGN_IN {
        load_section(&catalogue, section, skip_ai, &tx);
    }
    load_marks(&catalogue, &tx);
}

/// Fetch what the cards of the library are marked with: the pins, and in
/// one reply every favourited id, for the key that toggles them. Their own
/// lists are pages of covers, this is the list of ids.
fn load_marks(
    client: &std::sync::Arc<crate::catalogue::Session>,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    use std::sync::Arc;
    tokio::spawn(load_favourite_ids(Arc::clone(client), tx.clone()));
    tokio::spawn(load_pins(Arc::clone(client), tx.clone()));
}

/// Fetch what `section` shows, and that alone. `skip_ai` keeps the songs
/// made by AI out of what the home page mixes from the library.
fn load_section(
    client: &std::sync::Arc<crate::catalogue::Session>,
    section: sidebar::Section,
    skip_ai: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let (client, t) = (std::sync::Arc::clone(client), tx.clone());
    tokio::spawn(async move {
        match section {
            sidebar::Section::Tracks => load_tracks(client, t).await,
            sidebar::Section::Playlists => read_playlists(&client, &t).await,
            sidebar::Section::Albums => load_albums(client, t).await,
            sidebar::Section::Profiles => load_artists(client, t).await,
            sidebar::Section::Music => load_home_rows(client, skip_ai, t).await,
            // Read by requests of their own.
            _ => {}
        }
    });
}

/// Log why what `section` shows could not be read, and tell its page, or
/// sign out where the service no longer takes the session.
fn load_failed(
    client: &std::sync::Arc<crate::catalogue::Session>,
    section: sidebar::Section,
    e: &crate::catalogue::Error,
    t: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    tracing::warn!("could not load {}: {e}", page_name(section));
    let why = e.to_string();
    let told = match e {
        crate::catalogue::Error::Unauthorized => Action::SessionExpired,
        _ => Action::LoadFailed { section, why },
    };
    let _ = t.send(from_session(client, told));
}

async fn load_tracks(
    client: std::sync::Arc<crate::catalogue::Session>,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let asked = client.ask();
    match client.favourite_tracks().await {
        Ok((tracks, favourites)) => {
            tracing::info!(
                "loaded {} tracks, {:?} of them favourites",
                tracks.len(),
                favourites.as_ref().map(Vec::len)
            );
            let read = Action::TracksLoaded {
                tracks,
                favourites,
                asked,
            };
            let _ = t.send(from_session(&client, read));
        }
        Err(e) => load_failed(&client, sidebar::Section::Tracks, &e, &t),
    }
}

/// The playlists, then the folders they are filed in where the service
/// keeps any.
async fn read_playlists(
    client: &std::sync::Arc<crate::catalogue::Session>,
    t: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    list_playlists(client, t).await;
    read_outline(client, t).await;
}

/// The playlists alone. A failure costs that list, not the session: its
/// page says so rather than throwing the user back to the login screen, as
/// only a refused sign-in does, and what was read before stays.
async fn list_playlists(
    client: &std::sync::Arc<crate::catalogue::Session>,
    t: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    match client.playlists().await {
        Ok(playlists) => {
            tracing::info!("loaded {} playlists", playlists.len());
            let _ = t.send(from_session(client, Action::PlaylistsLoaded(playlists)));
        }
        Err(e) => load_failed(client, sidebar::Section::Playlists, &e, t),
    }
}

/// The folders the playlists are filed in, where the service keeps any.
/// A failure is logged and leaves the folders as they were read before.
async fn read_outline(
    client: &std::sync::Arc<crate::catalogue::Session>,
    t: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    match client.playlist_outline().await {
        Ok(Some(outline)) => {
            let from = std::sync::Arc::clone(client);
            let _ = t.send(Action::OutlineLoaded { from, outline });
        }
        Ok(None) => {}
        Err(e) => tracing::warn!("could not read the playlist folders: {e}"),
    }
}

/// One write to the folders. What the service took is sent back as it
/// went, even when a later step failed: a folder deleted after half its
/// playlists moved out has those where they went. A failure then reads
/// the folders again, to show where things ended up, and a playlist made
/// is read again with them, filed or not.
fn edit_folders(
    app: &App,
    edit: crate::shell::folderedit::FolderEdit,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = &app.session else {
        return;
    };
    use crate::shell::folderedit::FolderEdit;
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    let shown = match &edit {
        FolderEdit::Delete { id, .. } => Shown::of(app, id),
        _ => Shown::default(),
    };
    let made = matches!(edit, FolderEdit::NewPlaylist { .. });
    tokio::spawn(async move {
        let mut changes = Vec::new();
        let done = write_folders(&client, &edit, shown, &mut changes).await;
        let said = done.is_ok().then(|| edit.done());
        let from = std::sync::Arc::clone(&client);
        let _ = tx.send(Action::FoldersEdited {
            from,
            changes,
            said,
        });
        if let Err(e) = &done {
            let _ = tx.send(Action::Error(e.to_string()));
            if matches!(e, crate::catalogue::Error::Unauthorized) {
                let _ = tx.send(from_session(&client, Action::AskRefused));
                return;
            }
        }
        match (made, done.is_ok()) {
            (true, _) => read_playlists_again(&client, &tx).await,
            (false, false) => read_outline(&client, &tx).await,
            (false, true) => {}
        }
    });
}

/// A folder to delete as the screen shows it: the folder around it, what
/// it holds, and the changes taken that the service's own listing, which
/// may not have caught up with either, does not show yet.
#[derive(Default)]
struct Shown {
    parent: Option<String>,
    inside: Vec<crate::library::outline::Entry>,
    unlisted: Vec<crate::library::outline::Change>,
}

impl Shown {
    fn of(app: &App, id: &str) -> Self {
        use crate::library::outline;
        let entry = outline::Entry::Folder(id.to_owned());
        Self {
            parent: outline::parent(&app.outline, &entry).map(String::from),
            inside: outline::inside(&app.outline, id),
            unlisted: app.unlisted_changes(),
        }
    }
}

/// The calls one write makes, each change the service took put in
/// `changes` as it is taken.
async fn write_folders(
    client: &crate::catalogue::Session,
    edit: &crate::shell::folderedit::FolderEdit,
    shown: Shown,
    changes: &mut Vec<crate::library::outline::Change>,
) -> crate::catalogue::Result<()> {
    use crate::library::outline::{Change, Entry};
    use crate::shell::folderedit::FolderEdit;
    match edit {
        FolderEdit::Create {
            name,
            parent,
            filing,
        } => create_folder(client, name, parent, filing.as_ref(), changes).await,
        FolderEdit::Rename { id, name } => {
            client.rename_folder(id, name).await?;
            let (id, name) = (id.clone(), name.clone());
            changes.push(Change::Rename { id, name });
            Ok(())
        }
        FolderEdit::Move { entry, folder, .. } => {
            move_entry(client, entry, folder.clone(), changes).await
        }
        FolderEdit::Delete { id, .. } => delete_folder(client, id, shown, changes).await,
        FolderEdit::NewPlaylist { name, folder, into } => {
            let made = Entry::Playlist(client.create_playlist(name).await?);
            let filed = move_entry(client, &made, Some(folder.clone()), changes).await;
            filed.map_err(|error| partly(format!("{name} made, left out of {into}"), error))
        }
    }
}

/// A new folder `name` in `parent`, or at the top, and `filing` moved
/// into it once it is made.
async fn create_folder(
    client: &crate::catalogue::Session,
    name: &str,
    parent: &Option<String>,
    filing: Option<&crate::library::outline::Entry>,
    changes: &mut Vec<crate::library::outline::Change>,
) -> crate::catalogue::Result<()> {
    let id = client.create_folder(name, parent.as_deref()).await?;
    changes.push(crate::library::outline::Change::Add {
        id: id.clone(),
        name: name.to_owned(),
        parent: parent.clone(),
    });
    let Some(entry) = filing else {
        return Ok(());
    };
    let filed = move_entry(client, entry, Some(id), changes).await;
    filed.map_err(|error| partly(format!("{name} made, but nothing was moved into it"), error))
}

async fn move_entry(
    client: &crate::catalogue::Session,
    entry: &crate::library::outline::Entry,
    folder: Option<String>,
    changes: &mut Vec<crate::library::outline::Change>,
) -> crate::catalogue::Result<()> {
    client.move_to_folder(entry, folder.as_deref()).await?;
    let entry = entry.clone();
    changes.push(crate::library::outline::Change::Place { entry, folder });
    Ok(())
}

/// The folder `id` deleted, what it holds moved to the folder around it
/// first, as the service may delete that with it: what is shown in it,
/// and what the service lists there, with the changes it does not list
/// yet played over that.
async fn delete_folder(
    client: &crate::catalogue::Session,
    id: &str,
    shown: Shown,
    changes: &mut Vec<crate::library::outline::Change>,
) -> crate::catalogue::Result<()> {
    use crate::library::outline;
    let Shown {
        parent,
        mut inside,
        unlisted,
    } = shown;
    if let Some(mut listed) = client.playlist_outline().await? {
        outline::settle(&mut listed, &unlisted);
        let more = outline::inside(&listed, id);
        inside.extend(
            more.into_iter()
                .filter(|e| !inside.contains(e))
                .collect::<Vec<_>>(),
        );
    }
    for entry in inside {
        move_entry(client, &entry, parent.clone(), changes).await?;
    }
    client.delete_folder(id).await?;
    changes.push(outline::Change::Dissolve(id.to_owned()));
    Ok(())
}

async fn load_albums(
    client: std::sync::Arc<crate::catalogue::Session>,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    match client.albums().await {
        Ok(albums) => {
            tracing::info!("loaded {} albums", albums.len());
            let _ = t.send(from_session(&client, Action::AlbumsLoaded(albums)));
        }
        Err(e) => load_failed(&client, sidebar::Section::Albums, &e, &t),
    }
}

async fn load_artists(
    client: std::sync::Arc<crate::catalogue::Session>,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    match client.artists().await {
        Ok(artists) => {
            tracing::info!("loaded {} artists", artists.len());
            let _ = t.send(from_session(&client, Action::ArtistsLoaded(artists)));
        }
        Err(e) => load_failed(&client, sidebar::Section::Profiles, &e, &t),
    }
}

/// What the account pinned, where the service pins anything.
async fn load_pins(
    client: std::sync::Arc<crate::catalogue::Session>,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if !client.keeps_pins() {
        return;
    }
    match read_pins(&client).await {
        Ok(read) => {
            tracing::info!("loaded {} pins", read.pins.len());
            let _ = t.send(Action::PinsLoaded { from: client, read });
        }
        Err(e) => tracing::warn!("could not load pins: {e}"),
    }
}

/// The pins, and the place of the reading among those asked for.
async fn read_pins(
    client: &crate::catalogue::Session,
) -> crate::catalogue::Result<crate::shell::PinsRead> {
    let asked = client.ask();
    let pins = client.pins().await?;
    Ok(crate::shell::PinsRead { pins, asked })
}

/// A pin made or taken off, and the pins read again once the service says
/// it did: a pin made elsewhere since may have moved them too.
fn set_pinned(
    app: &App,
    pinning: crate::shell::Pinning,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let Some(session) = &app.session else {
        return;
    };
    let (client, tx) = (std::sync::Arc::clone(session), action_tx.clone());
    tokio::spawn(async move {
        let answer = client.set_pinned(&pinning.what, pinning.pinned).await;
        let read = match answer {
            Ok(music::PinOutcome::Updated) => Some(read_pins(&client).await),
            _ => None,
        };
        let _ = tx.send(pin_answered(&client, pinning, answer, read.transpose()));
    });
}

/// The answer to a change of pin, and to the reading after. A sign-in
/// refused to either signs out, as any request's does; a reading that
/// fails otherwise leaves the pins as the service said it made them.
fn pin_answered(
    client: &std::sync::Arc<crate::catalogue::Session>,
    pinning: crate::shell::Pinning,
    answer: crate::catalogue::Result<music::PinOutcome>,
    read: crate::catalogue::Result<Option<crate::shell::PinsRead>>,
) -> Action {
    use crate::catalogue::Error::Unauthorized;
    match (answer, read) {
        (Err(Unauthorized), _) => from_session(client, Action::AskRefused),
        (_, Err(Unauthorized)) => from_session(client, Action::SessionExpired),
        (answer, read) => Action::Pinned {
            from: std::sync::Arc::clone(client),
            pinning,
            answer: answer.map_err(|e| e.to_string()),
            read: read.unwrap_or_else(|e| {
                tracing::warn!("could not read the pins again: {e}");
                None
            }),
        },
    }
}

async fn load_favourite_ids(
    client: std::sync::Arc<crate::catalogue::Session>,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let ids = client.favourite_ids().await;
    tracing::info!(
        "loaded favourite ids: {:?} albums, {:?} playlists, {:?} artists",
        ids.albums.as_ref().map(Vec::len),
        ids.playlists.as_ref().map(Vec::len),
        ids.artists.as_ref().map(Vec::len)
    );
    let _ = t.send(from_session(&client, Action::FavouriteIdsLoaded(ids)));
}

/// One of the songs whose cover was put aside as the server was signed out
/// of read again, as Sonora does: the cover in its answer signs all of them.
fn sign_covers(app: &App, tx: &tokio::sync::mpsc::UnboundedSender<Action>) {
    let (Some(session), Some(id)) = (&app.session, app.unsigned_song()) else {
        return;
    };
    let (client, tx) = (std::sync::Arc::clone(session), tx.clone());
    tokio::spawn(async move {
        match client.track(&id).await {
            Ok(song) => {
                let _ = tx.send(from_session(&client, Action::CoverSigned(Box::new(song))));
            }
            Err(e) => tracing::warn!("no song read to sign the covers kept with: {e}"),
        }
    });
}

/// A page of what the account played read on the session signed in.
fn read_plays(app: &App, from: Option<String>, t: &tokio::sync::mpsc::UnboundedSender<Action>) {
    if let Some(session) = &app.session {
        tokio::spawn(load_plays(std::sync::Arc::clone(session), from, t.clone()));
    }
}

/// A page of what the service says the account played, the newest for no
/// cursor. With none read, the history lists what was played here alone. A
/// session the service no longer takes signs out, as for any other read.
async fn load_plays(
    client: std::sync::Arc<crate::catalogue::Session>,
    from: Option<String>,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let told = match client.account_plays(from.as_deref()).await {
        Ok((plays, next)) => {
            tracing::info!("loaded {} plays of the account", plays.len());
            let older = from.is_some();
            Action::PlaysLoaded { older, plays, next }
        }
        Err(crate::catalogue::Error::Unauthorized) => Action::SessionExpired,
        Err(e) => {
            tracing::warn!("could not read what the account played: {e}");
            let (older, why) = (from.is_some(), e.to_string());
            Action::PlaysFailed { older, why }
        }
    };
    let _ = t.send(from_session(&client, told));
}

/// The home page, sent as it is read: once as the service gives it, and
/// again with Quick picks mixed from the library where it picks nothing.
async fn load_home_rows(
    client: std::sync::Arc<crate::catalogue::Session>,
    skip_ai: bool,
    t: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let page = |home: crate::browse::Home| {
        tracing::info!("loaded home: {} rows", home.rows.len());
        let _ = t.send(from_session(&client, Action::HomeLoaded(Box::new(home))));
    };
    let home = async {
        if let Err(e) = client.home(skip_ai, page).await {
            load_failed(&client, sidebar::Section::Music, &e, &t);
        }
    };
    // Read apart from the page, which does not wait for them: its row of
    // stations ends with them once they are in. None is an answer too, as
    // the last of them may have been deleted.
    let smart = async {
        let tell = |cards| {
            let _ = t.send(from_session(&client, Action::SmartLoaded(cards)));
        };
        if let Err(e) = client.smart_playlists(tell).await {
            tracing::warn!("could not read the playlists filled from rules: {e}");
        }
    };
    tokio::join!(home, smart);
}

/// Signs in to `provider`, in its own task so the UI stays responsive. A
/// stored session is tried first: a launch on a bad network lands here with
/// a perfectly good token on disk. Not a guest's, which `g` opens: with it in
/// the way, no account could ever be signed in to. What the service shows on the way -- the
/// code to confirm in the browser -- reaches the login screen as actions;
/// so does the outcome.
fn start_sign_in(
    app: &mut App,
    method: music::SignIn,
    action_tx: &tokio::sync::mpsc::UnboundedSender<Action>,
) {
    if let Some(provider) = app.provider.clone() {
        let (typed, input) = tokio::sync::mpsc::unbounded_channel();
        app.login_input = Some(typed);
        let resumes = app.resumes() && provider.stored() && !provider.stored_guest();
        let asking = app.start_signing_in();
        let signed = sign_in(provider, method, resumes, input, asking, action_tx.clone());
        let task = tokio::spawn(signed);
        app.login_task = Some(task.abort_handle());
    }
}

/// The sign-in itself, in its own task so the UI stays responsive: from the
/// one kept first, where it `resumes`. The provider's questions arrive on
/// `input`, answered through `Answer`.
async fn sign_in(
    provider: std::sync::Arc<dyn crate::catalogue::Provider>,
    method: music::SignIn,
    resumes: bool,
    input: music::InputSource,
    asking: RequestId,
    tx: tokio::sync::mpsc::UnboundedSender<Action>,
) {
    let name = provider.label();
    // A password typed is a sign-in of its own: resuming what is kept
    // instead would let any password in.
    let typed = matches!(method, music::SignIn::Credentials { .. });
    let mut unreached = None;
    if resumes && !typed {
        match provider.restore().await {
            Ok(Some(session)) => {
                tracing::info!("resumed the stored {name} session");
                let session =
                    crate::catalogue::Session::open(std::sync::Arc::clone(&provider), session);
                let opened = Action::SessionOpened(std::sync::Arc::new(session));
                let _ = tx.send(from_sign_in(asking, opened));
                return;
            }
            Ok(None) => {}
            Err(e) => {
                let why = format!("{e:#}");
                tracing::warn!("the stored {name} session could not be resumed: {why}");
                unreached = music::trouble::offline(&why).then_some(why);
            }
        }
    }
    // A server's kept sign-in that did not resume: its password, rather
    // than the provider's own way in, which for Jellyfin opens a browser.
    let server = provider
        .sign_in_options()
        .iter()
        .any(|m| matches!(m, music::SignIn::Credentials { .. }));
    if server && !typed {
        let _ = tx.send(from_sign_in(asking, Action::AskPassword));
        return;
    }
    // The sign-in kept may still be good, which asking for another would
    // not tell: Enter tries it again.
    if let Some(message) = unreached {
        let _ = tx.send(Action::SignInFailed {
            sign_in: asking,
            message,
        });
        return;
    }
    let prompt: music::PromptSink = {
        let tx = tx.clone();
        std::sync::Arc::new(move |prompt| {
            // Opened from the app, if at all: most providers open their
            // own link in the browser, and Plex leaves its page to the
            // app, which opens it on `OpenInBrowser`.
            let _ = tx.send(Action::LoginPrompt {
                sign_in: asking,
                prompt,
            });
        })
    };
    match provider.sign_in(method, prompt, input).await {
        Ok(session) => {
            tracing::info!("signed in to {name}");
            let session =
                crate::catalogue::Session::open(std::sync::Arc::clone(&provider), session);
            let opened = Action::SessionOpened(std::sync::Arc::new(session));
            let _ = tx.send(from_sign_in(asking, opened));
        }
        Err(e) => {
            tracing::warn!("could not sign in to {name}: {e:#}");
            let _ = tx.send(Action::SignInFailed {
                sign_in: asking,
                message: format!("{e:#}"),
            });
        }
    }
}

/// Make every cell of a wiped buffer differ from a blank one, so the draw
/// that diffs against it writes its blank cells too.
///
/// A cover is one escape sequence in its top-left cell that paints the
/// whole rectangle, and the diff goes row by row, so whatever sits over
/// the cover is written after it -- but only if it is written at all. A
/// modal's empty cells equal the wiped buffer's and are left out, and the
/// cover comes back in full underneath the modal that is meant to hide it.
/// Make the next draw write every cell, after clearing the screen when
/// `how` asks for a wipe.
///
/// Not `Terminal::clear`: since ratatui 0.30 it reads the cursor position
/// back from the terminal first, and with the event stream holding stdin
/// that read times out after two seconds and the error ends the run. The
/// buffer the next draw diffs against is emptied, which is the rest of what
/// `clear` does.
fn repaint<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    how: Repaint,
) -> Result<(), B::Error> {
    if how == Repaint::None {
        return Ok(());
    }
    if how == Repaint::Wipe {
        terminal
            .backend_mut()
            .clear_region(ratatui::backend::ClearType::All)?;
    }
    terminal.swap_buffers();
    terminal.current_buffer_mut().reset();
    unsettle(terminal.current_buffer_mut());
    terminal.swap_buffers();
    Ok(())
}

fn unsettle(buf: &mut ratatui::buffer::Buffer) {
    use ratatui::buffer::CellDiffOption;
    for cell in &mut buf.content {
        cell.set_diff_option(CellDiffOption::Skip);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        after_window, media_state, open_sign_in_window, repaint, shared, showing, unsettle, watch,
        write_clipboard,
    };
    use crate::shell::sidebar::Section;
    use crate::shell::signin_window::Outcome;
    use crate::shell::{Action, App};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    /// What `told` says, which counts only while `client` is the session
    /// signed in.
    #[track_caller]
    fn said_by(client: &std::sync::Arc<crate::catalogue::Session>, told: Action) -> Action {
        match told {
            Action::FromSession { from, answer } if std::sync::Arc::ptr_eq(&from, client) => {
                *answer
            }
            other => panic!("counts on any session: {other:?}"),
        }
    }

    #[test]
    fn a_share_link_refused_for_an_expired_sign_in_ends_the_session() {
        use crate::catalogue::Error;
        let client = crate::catalogue::Session::sample();
        let request = crate::shell::RequestId::default();
        let shared = |link| shared(&client, request, "Album".into(), link);
        let expired = said_by(&client, shared(Err(Error::Unauthorized)));
        assert!(matches!(expired, Action::AskRefused), "{expired:?}");
        let had = shared(Ok("https://music.test/a".into()));
        let wanted = Ok(("Album".to_string(), "https://music.test/a".to_string()));
        assert!(
            matches!(&had, Action::Shared { link, .. } if *link == wanted),
            "{had:?}"
        );
        let refused = shared(Err(Error::Other("no link".into())));
        assert!(
            matches!(&refused, Action::Shared { link: Err(why), .. } if why.contains("no link"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_path_that_opens_with_a_dash_is_not_an_option_of_open() {
        let command = super::in_finder(std::path::Path::new("-a/b.flac"));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["-R", "--", "-a/b.flac"]);
    }

    #[test]
    fn the_desktop_is_offered_next_and_previous_where_the_queue_would_move() {
        use crate::domain::{Track, TrackId};
        let track = |n: u64| Track {
            id: TrackId::from(n),
            ..Track::sample(&format!("T{n}"), "A", Duration::from_secs(1))
        };
        let mut app = App {
            queue: crate::playback::Queue::new(vec![track(1), track(2), track(3)], 2),
            ..App::default()
        };
        let state = media_state(&app);
        assert!(!state.can_next, "the last track, repeat off");
        assert!(state.can_previous);
        app.queue.repeat = crate::playback::Repeat::All;
        assert!(media_state(&app).can_next, "the whole queue repeating");
    }

    #[test]
    fn the_desktop_is_told_the_volume_shuffle_repeat_and_whether_it_can_seek() {
        use crate::playback::Repeat;
        let song = crate::domain::Track::sample("Song", "Someone", Duration::from_secs(240));
        let mut app = App {
            queue: crate::playback::Queue::new(vec![song.clone()], 0),
            ..App::default()
        };
        app.config.audio.volume = 0.25;
        let told = |app: &App| {
            let state = media_state(app);
            let (repeat, seeks) = (state.repeat, state.seeks);
            (state.can_seek, state.volume, state.shuffled, repeat, seeks)
        };
        assert_eq!(told(&app), (false, 0.25, false, Repeat::Off, 0));
        app.now_playing.track = Some(song);
        app.queue.repeat = Repeat::One;
        app.queue.set_shuffled(true, &mut |_| 0);
        app.tally.seeks = 2;
        assert_eq!(told(&app), (true, 0.25, true, Repeat::One, 2));
    }

    #[test]
    fn the_desktop_is_told_a_track_still_loading_is_where_it_starts() {
        use crate::playback::PlaybackEvent;
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        let (cmd_tx, _commands) = std::sync::mpsc::channel();
        let secs = Duration::from_secs;
        let song = |title: &str| Some(crate::domain::Track::sample(title, "Someone", secs(240)));
        super::start_track(&mut app, song("First"), &cmd_tx);
        app.update(Action::Playback(PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
        app.update(Action::Playback(PlaybackEvent::Position(secs(200))));
        assert_eq!(media_state(&app).position, secs(200));

        super::start_track(&mut app, song("Second"), &cmd_tx);
        let state = media_state(&app);
        assert_eq!(state.track.map(|t| t.title).as_deref(), Some("Second"));
        assert_eq!(state.position, secs(0), "not where the first one was left");
    }

    #[test]
    fn a_link_for_the_clipboard_is_sent_to_the_terminal_once() {
        // The terminal passes on to the system's clipboard what comes in
        // an OSC 52 escape, its text in base64.
        let mut app = App {
            clipboard: Some("https://music.test/album/1".into()),
            ..App::default()
        };
        let mut out = Vec::new();
        write_clipboard(&mut out, &mut app);
        let sent = String::from_utf8(out).unwrap();
        assert_eq!(sent, "\x1b]52;c;aHR0cHM6Ly9tdXNpYy50ZXN0L2FsYnVtLzE=\x1b\\");
        let mut out = Vec::new();
        write_clipboard(&mut out, &mut app);
        assert!(out.is_empty(), "sent again: {out:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_clock_ticks_thirty_times_a_second_while_something_plays_and_ten_when_nothing_does()
    {
        async fn thirty_ticks(playing: bool) -> Duration {
            let mut app = App::default();
            app.now_playing.playing = playing;
            let mut ticker = super::ticker();
            // The first comes at once.
            super::tick(&mut ticker, &app).await;
            let start = tokio::time::Instant::now();
            for _ in 0..30 {
                super::tick(&mut ticker, &app).await;
            }
            start.elapsed()
        }
        let second = Duration::from_secs(1);
        let playing = thirty_ticks(true).await;
        assert!(playing <= second, "{playing:?}");
        // A paused app was redrawn as often as one that plays.
        let idle = thirty_ticks(false).await;
        assert!(idle >= second * 3, "{idle:?}");
        let spinner = Duration::from_millis(125);
        assert!(idle < spinner * 30, "a frame of it goes undrawn: {idle:?}");
    }

    #[test]
    fn the_watch_tells_the_loop_of_each_terminal_that_first_shows_the_app() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (done, read_all) = std::sync::mpsc::channel();
        // Each client's process id, and whether it shows the app's window.
        let clients = |all: &[(&str, bool)]| {
            Some(all.iter().map(|(pid, at)| (pid.to_string(), *at)).collect())
        };
        // tmux failing at the start, then: the terminal there from the
        // start, read again; a second one attaching on another window,
        // then switching to the app; the first going to another window
        // and back; the first leaving, and a third attaching on the app.
        let mut readings = vec![
            None,
            clients(&[("10", true)]),
            clients(&[("10", true)]),
            clients(&[("10", true), ("11", false)]),
            clients(&[("10", true), ("11", true)]),
            clients(&[("10", false), ("11", true)]),
            clients(&[("10", true), ("11", true)]),
            clients(&[("11", true)]),
            clients(&[("11", true), ("12", true)]),
        ]
        .into_iter();
        let read = move || {
            readings.next().unwrap_or_else(|| {
                let _ = done.send(());
                None
            })
        };
        let watching = std::thread::spawn(move || watch(Duration::ZERO, read, &tx));

        read_all.recv().unwrap();
        let told = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
        assert_eq!(told.len(), 2, "the second terminal and the third: {told:?}");
        assert!(told.iter().all(|a| matches!(a, Action::TerminalAttached)));
        drop(rx);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !watching.is_finished() {
            assert!(
                std::time::Instant::now() < deadline,
                "the watch ends with the loop"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_clock_ticks_once_after_a_long_gap_and_not_for_every_tick_missed() {
        // A terminal that stopped reading for an hour, or a laptop asleep,
        // had a hundred thousand frames drawn at once to make up for it.
        let mut ticker = super::ticker();
        ticker.tick().await;
        tokio::time::advance(Duration::from_secs(3600)).await;
        let back = tokio::time::Instant::now();
        // The one that is due, then two at their usual pace.
        for _ in 0..3 {
            ticker.tick().await;
        }
        let took = back.elapsed();
        assert!(took >= Duration::from_millis(33), "{took:?}");
    }

    /// The keys of `text`, as the terminal hands them over.
    fn pressed(text: &str) -> Vec<Action> {
        let key = |c| Action::Key(KeyCode::Char(c).into());
        text.chars().map(key).collect()
    }

    /// Signed in on `section` to a service whose Tracks are `names`.
    async fn library_of(names: impl IntoIterator<Item = String>, section: Section) -> Looped {
        let song = |(n, name): (usize, String)| music::Track {
            id: Some(n.to_string().into()),
            name,
            playable: true,
            ..Default::default()
        };
        let album = |n: usize| music::Album {
            id: music::ItemId::provider(n.to_string()),
            name: format!("Album {n}"),
            ..Default::default()
        };
        let songs: Vec<_> = names.into_iter().enumerate().map(song).collect();
        let shelf = crate::catalogue::Shelf {
            tracks: [("all".to_owned(), songs.clone())].into(),
            saved_tracks: Some(songs),
            saved_albums: Some((0..12).map(album).collect::<Vec<_>>().into()),
            ..Default::default()
        };
        Looped::signed_in(shelf, section).await
    }

    /// Two songs in the order the service gives, not that of their titles.
    fn unsorted() -> [String; 2] {
        ["Zebra", "Apple"].map(String::from)
    }

    #[tokio::test(start_paused = true)]
    async fn the_lines_of_a_flick_of_the_wheel_show_in_one_frame_as_the_music_plays() {
        // Each cost a frame, seconds of them on a large terminal.
        let names = (0..100).map(|n| format!("Track {n}"));
        let mut looped = library_of(names, Section::Tracks).await;
        let lines = |code: KeyCode, times| vec![Action::Key(code.into()); times];
        let at = crate::playback::PlaybackEvent::Position(Duration::from_secs(1));
        let playing = vec![Action::Tick, Action::Playback(at)];
        let down = [
            lines(KeyCode::Char('j'), 25),
            playing,
            lines(KeyCode::Down, 25),
        ];
        assert_eq!(looped.turns(down.concat()).await, 1);
        let lit = looped.lit();
        assert!(lit.contains("Track 50"), "{lit}");
        let up = [lines(KeyCode::Char('k'), 10), lines(KeyCode::Up, 10)];
        assert_eq!(looped.turns(up.concat()).await, 1);
        let lit = looped.lit();
        assert!(lit.contains("Track 30"), "{lit}");
        // Over the playlists a track can go to as well.
        looped.turns(pressed("P")).await;
        assert!(looped.app.prompt.is_some());
        assert_eq!(looped.turns(lines(KeyCode::Down, 10)).await, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn the_letters_of_a_cookie_pasted_at_the_sign_in_show_in_one_frame() {
        let mut looped = library_of(unsorted(), Section::Tracks).await;
        looped.app.session = None;
        looped.app.login = crate::shell::login::LoginState::Secret {
            typed: Default::default(),
            no_window: None,
        };
        let mut pasted = pressed(&"c".repeat(501));
        pasted.push(Action::Key(KeyCode::Backspace.into()));
        assert_eq!(looped.turns(pasted).await, 1);
        let drawn = looped.screen();
        assert!(drawn.contains("500 characters"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_key_that_is_no_step_has_a_frame_before_it_and_one_after() {
        let mut looped = library_of(unsorted(), Section::Tracks).await;
        assert_eq!(looped.turns(pressed("jjBjj")).await, 3);
        // Nor is Enter a letter: it closes the box, and `O` goes by the
        // columns of the rows it left.
        let enter = Action::Key(KeyCode::Enter.into());
        let filter = [pressed("/zz"), vec![enter], pressed("O")].concat();
        assert_eq!(looped.turns(filter).await, 4);
    }

    #[tokio::test(start_paused = true)]
    async fn covers_that_keep_landing_still_leave_room_for_thirty_frames_a_second() {
        use futures::FutureExt as _;
        let taken = std::cell::Cell::new(0);
        // Each takes a millisecond to apply; a thousand of them are enough
        // to say that no frame is coming.
        let apply = |_: &mut App, _| {
            taken.set(taken.get() + 1);
            tokio::time::advance(Duration::from_millis(1)).now_or_never();
        };
        let next = async |_: &mut App| (taken.get() == 1000).then_some(Action::Quit);
        super::take_waiting(&mut App::default(), None, next, apply).await;
        assert_eq!(taken.get(), 33, "for one frame");
    }

    #[tokio::test(start_paused = true)]
    async fn a_sort_typed_behind_the_key_that_opens_a_list_waits_for_its_columns() {
        // `O` orders by the columns it was drawn with, by none before that.
        let mut looped = library_of(unsorted(), Section::Albums).await;
        looped.turns(pressed("JO")).await;
        let drawn = looped.screen();
        assert!(drawn.contains("TITLE ▲"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_text_scrolled_past_its_end_comes_back_up_with_the_first_key() {
        // It is held to its length as it is drawn.
        let mut looped = library_of(unsorted(), Section::Tracks).await;
        looped.turns(pressed("?")).await;
        back_up_from_its_end(&mut looped).await;
        // What is typed in its search box scrolls nothing.
        looped.turns(pressed("/")).await;
        assert_eq!(looped.turns(pressed("zen")).await, 1);
        looped.key(KeyCode::Esc).await;
        looped.key(KeyCode::Esc).await;
        // A song's page is one too.
        looped.key(KeyCode::Char('w')).await;
        assert_eq!(looped.turns(pressed("jj")).await, 2);
        // So are the terms of the Widevine module, for all that a question
        // has the keys as a box does.
        looped.app.cdm = crate::shell::drmview::Cdm::Offered {
            version: "4.10".into(),
            license: thirty_lines("Term"),
            scroll: 0,
        };
        back_up_from_its_end(&mut looped).await;
    }

    /// The text on screen scrolled to its end, then further by keys that
    /// wait there with one back up.
    async fn back_up_from_its_end(looped: &mut Looped) {
        looped.turns(pressed(&"j".repeat(100))).await;
        let end = looped.screen();
        looped.turns(pressed("jjj")).await;
        assert!(looped.screen() == end, "that was its end:\n{end}");
        looped.turns(pressed("jjjk")).await;
        assert!(looped.screen() != end, "k went up nothing:\n{end}");
    }

    #[tokio::test(start_paused = true)]
    async fn j_typed_behind_b_goes_down_by_the_cards_across_the_wider_pane() {
        let mut looped = library_of(unsorted(), Section::Albums).await;
        looped.turns(pressed("Bj")).await;
        let lit = looped.lit();
        assert!(lit.contains("Album 5"), "{lit}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_key_typed_behind_a_resize_waits_for_the_new_layout() {
        use crossterm::event::Event;
        let mut looped = library_of(unsorted(), Section::Albums).await;
        let resized = super::terminal_action(Some(Ok(Event::Resize(80, 24))));
        let waiting = resized.into_iter().chain(pressed("j"));
        assert_eq!(looped.turns(waiting).await, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn j_typed_behind_a_seek_scrolls_the_words_from_the_line_it_lands_on() {
        let mut looped = library_of(unsorted(), Section::Tracks).await;
        play_on(&mut looped, "song");
        looped.app.now_playing.position = Duration::from_secs(5);
        let line = |n| music::LyricsLine {
            start: Duration::from_secs(n),
            text: format!("Line {n}"),
            ..Default::default()
        };
        let sheet = crate::shell::lyricsview::Found::Sheet {
            lyrics: music::Lyrics::Synced {
                lines: (0..60).map(line).collect(),
            },
            credit: Vec::new(),
        };
        looped.app.lyrics.found.insert("song".into(), sheet);
        looped.turns(pressed("L")).await;
        let landed = crate::playback::PlaybackEvent::Position(Duration::from_secs(50));
        let landed = std::iter::once(Action::Playback(landed));
        looped.turns(landed.chain(pressed("j"))).await;
        let drawn = looped.screen();
        assert!(drawn.contains("Line 50"), "{drawn}");
    }

    #[test]
    fn a_key_let_go_is_not_a_second_press() {
        // Windows reports both. Counted twice, space would pause the music
        // and resume it at once.
        use crossterm::event::{Event, KeyEventKind};
        let space = |kind| {
            let key = KeyEvent::new_with_kind(KeyCode::Char(' '), KeyModifiers::NONE, kind);
            super::terminal_action(Some(Ok(Event::Key(key))))
        };
        assert!(matches!(space(KeyEventKind::Press), Some(Action::Key(_))));
        assert!(space(KeyEventKind::Release).is_none());
    }

    // On Windows the console is told through its API, not in the output.
    #[cfg(not(windows))]
    #[test]
    fn the_mouse_is_asked_for_once_signed_in_and_given_back_at_sign_out() {
        let mut app = App::default();
        let (mut out, mut captured) = (Vec::new(), false);
        let mut told = |app: &App| {
            out.clear();
            super::follow_mouse(&mut out, app, &mut captured);
            String::from_utf8_lossy(&out).into_owned()
        };
        assert_eq!(told(&app), "", "the sign-in screen's");
        app.session = Some(crate::catalogue::Session::sample());
        assert!(told(&app).contains("[?1000h"));
        assert_eq!(told(&app), "", "told once");
        app.session = None;
        assert!(told(&app).contains("[?1000l"));
    }

    #[test]
    fn the_left_button_clicks_the_wheel_is_the_arrows_and_the_rest_is_nothing() {
        use crossterm::event::{Event, MouseButton, MouseEvent, MouseEventKind};
        let mouse = |kind| {
            let (column, row, modifiers) = (7, 3, KeyModifiers::NONE);
            let event = MouseEvent {
                kind,
                column,
                row,
                modifiers,
            };
            super::terminal_action(Some(Ok(Event::Mouse(event))))
        };
        let clicked = mouse(MouseEventKind::Down(MouseButton::Left));
        let at = ratatui::layout::Position::new(7, 3);
        assert!(matches!(clicked, Some(Action::Click(p)) if p == at));
        let arrow = |action| match action {
            Some(Action::Key(key)) => Some(key.code),
            _ => None,
        };
        assert_eq!(
            arrow(mouse(MouseEventKind::ScrollDown)),
            Some(KeyCode::Down)
        );
        assert_eq!(arrow(mouse(MouseEventKind::ScrollUp)), Some(KeyCode::Up));
        assert!(mouse(MouseEventKind::Up(MouseButton::Left)).is_none());
        assert!(mouse(MouseEventKind::Down(MouseButton::Right)).is_none());
        assert!(mouse(MouseEventKind::Moved).is_none());
    }

    #[test]
    fn tmuxs_answer_reads_as_each_client_and_whether_it_shows_the_app() {
        assert_eq!(
            showing("@1\n100 @1\n200 @2\n"),
            [("100".to_string(), true), ("200".to_string(), false)]
        );
        assert!(showing("").is_empty());
    }

    #[test]
    fn libraries_the_server_did_not_list_still_name_those_read() {
        let jazz = music::Library { id: 1, name: None };
        let answer = Ok(music::Libraries {
            all: vec![jazz.clone()],
            several: true,
        });
        assert!(matches!(
            super::listed("subsonic", vec![], answer),
            Action::LibrariesListed { slug: "subsonic", offered, several: true, in_use }
                if offered == [jazz.clone()] && in_use.is_empty()
        ));
        let unanswered =
            super::listed("subsonic", vec![jazz.clone()], Err(anyhow::anyhow!("down")));
        assert!(matches!(
            unanswered,
            Action::LibrariesListed { offered, several: false, in_use, .. }
                if offered.is_empty() && in_use == [jazz.clone()]
        ));
        let blues = music::Library { id: 3, name: None };
        let two = super::listed("subsonic", vec![jazz, blues], Err(anyhow::anyhow!("down")));
        assert!(
            matches!(two, Action::LibrariesListed { several: true, .. }),
            "Enter on the list must not cut them down to one"
        );
    }

    #[test]
    fn a_library_kept_opens_the_session_again_and_one_refused_says_why() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            provider: Some(std::sync::Arc::new(crate::shell::tests::HeldSignIn {
                at: "x",
            })),
            ..App::default()
        };
        let jazz = music::Library { id: 1, name: None };
        super::use_library(&mut app, vec![jazz], &tx);
        assert!(matches!(rx.try_recv(), Ok(Action::ReloadSession)));

        let refused = music::Library { id: -1, name: None };
        super::use_library(&mut app, vec![refused], &tx);
        assert!(rx.try_recv().is_err(), "nothing is opened again");
        let said = app.status.clone().unwrap_or_default();
        assert!(said.contains("no such library"), "{said}");
    }

    #[test]
    fn the_channels_kept_are_listed_and_one_picked_opens_the_session_again_or_says_why() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            provider: Some(std::sync::Arc::new(crate::shell::tests::HeldSignIn {
                at: "x",
            })),
            ..App::default()
        };
        super::list_channels(&app, &tx);
        let listed = rx.try_recv();
        assert!(matches!(listed, Ok(Action::ChannelsListed(c)) if c.len() == 3));

        super::use_channel(&mut app, "1", &tx);
        assert!(matches!(rx.try_recv(), Ok(Action::ReloadSession)));
        super::use_channel(&mut app, "9", &tx);
        assert!(rx.try_recv().is_err(), "nothing is opened again");
        let said = app.status.clone().unwrap_or_default();
        assert!(said.contains("the channel could not be kept: no such channel"));

        // A service left takes its channels along.
        app.provider = None;
        super::list_channels(&app, &tx);
        let listed = rx.try_recv();
        assert!(matches!(listed, Ok(Action::ChannelsListed(c)) if c.is_empty()));
    }

    #[test]
    fn tracks_fetched_to_queue_are_queued_and_an_expired_session_signs_out() {
        use crate::shell::RequestId;
        let one = crate::domain::Track::sample("One", "A", std::time::Duration::ZERO);
        let asked = RequestId(7);
        let client = crate::catalogue::Session::sample();
        let queued = |tracks| super::queued(&client, asked, tracks);
        assert!(matches!(
            queued(Ok(vec![one])).as_slice(),
            [Action::CollectionQueued { request, tracks: Ok(tracks) }] if *request == asked && tracks.len() == 1
        ));
        // Answered all the same, whichever session is in hand by then, and
        // then signed out.
        let mut told = queued(Err(crate::catalogue::Error::Unauthorized));
        let expired = said_by(&client, told.remove(1));
        assert!(matches!(expired, Action::AskRefused), "{expired:?}");
        assert!(matches!(
            told.as_slice(),
            [Action::CollectionQueued { request, tracks: Err(_) }] if *request == asked
        ));
        let gone = Err(crate::catalogue::Error::Other("no such album".into()));
        assert!(matches!(
            queued(gone).as_slice(),
            [Action::CollectionQueued { tracks: Err(said), .. }] if said == "no such album"
        ));

        // Signed out, still answered: what was asked after it waits on it.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let album = crate::shell::Queueable::Album("1".into());
        super::queue_collection(&App::default(), asked, &album, &tx);
        assert!(matches!(
            rx.try_recv(),
            Ok(Action::CollectionQueued { request, tracks: Err(_) }) if request == asked
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn an_opened_list_answers_its_request_with_its_tracks_and_a_failure_is_said() {
        use crate::shell::{Collection, RequestId};
        let track = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Track {id}"),
            playable: true,
            ..Default::default()
        };
        // One that names its album and its artist, for the targets a row
        // knowing only the track opens.
        let named = music::Track {
            album: "Discovery".into(),
            album_id: Some(music::ItemId::provider("9")),
            artist_refs: std::sync::Arc::from([music::ArtistRef {
                name: "Daft Punk".into(),
                id: Some(music::ItemId::provider("8847")),
                ..Default::default()
            }]),
            ..track("1")
        };
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            tracks: [
                ("mix".to_string(), vec![named, track("2")]),
                ("8847".to_string(), vec![track("3")]),
            ]
            .into(),
            ..Default::default()
        });
        let client = crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
        let asked = RequestId(7);
        let titles = |target| {
            let client = &client;
            async move {
                match super::opened(client, &target, "", asked, false)
                    .await
                    .as_slice()
                {
                    [Action::CollectionLoaded { request, tracks }] if *request == asked => {
                        tracks.iter().map(|t| t.title.clone()).collect::<Vec<_>>()
                    }
                    other => panic!("not the tracks: {other:?}"),
                }
            }
        };
        assert_eq!(
            titles(Collection::Playlist("mix".into())).await,
            ["Track 1", "Track 2"]
        );
        assert_eq!(
            titles(Collection::ArtistTracks("8847".into())).await,
            ["Track 3"]
        );
        // Asked of the service as every song of the artist, not as a
        // playlist's, which the sample keeps under the same ids; and the
        // stars, for the favourites by the artist to be among them.
        let listed = shelf.listed.lock().expect("listed").clone();
        assert_eq!(listed, ["every song of the artist", "the stars"]);

        // A track opens the album or the artist it names, once fetched.
        let opens = |target| {
            let client = &client;
            async move {
                match super::opened(client, &target, "", asked, false)
                    .await
                    .as_slice()
                {
                    [Action::OpenTarget {
                        request, target, ..
                    }] if *request == asked => target.clone(),
                    other => panic!("not opened: {other:?}"),
                }
            }
        };
        let one = crate::domain::TrackId::from(1);
        assert_eq!(
            opens(Collection::TrackAlbum(one.clone())).await,
            Collection::Album("9".into())
        );
        assert_eq!(
            opens(Collection::TrackArtist(one)).await,
            Collection::Artist("8847".into())
        );

        // A page of rows comes back as one, under the link's title.
        let genre = Collection::Page {
            title: "Hip-Hop".into(),
            path: "pages/hip-hop".into(),
        };
        assert!(matches!(
            super::opened(&client, &genre, "", asked, false).await.as_slice(),
            [Action::PageLoaded { request, title, .. }] if *request == asked && title == "Hip-Hop"
        ));
        // An album is a page too, named as the card that opened it was.
        let album = Collection::Album("mix".into());
        assert!(matches!(
            super::opened(&client, &album, "Discovery", asked, false).await.as_slice(),
            [Action::ArtistLoaded { request, page }]
                if *request == asked && page.name == "Discovery" && page.top_tracks.len() == 2
        ));
        // A song's own page, the song as the service reads it.
        let song = Collection::Song(crate::domain::TrackId("1".into()));
        assert!(matches!(
            super::opened(&client, &song, "", asked, false).await.as_slice(),
            [Action::SongLoaded { request, page }]
                if *request == asked && page.track.title == "Track 1"
        ));
        // An artist is one, its top tracks the ones the sample keeps under it.
        let artist = Collection::Artist("8847".into());
        assert!(matches!(
            super::opened(&client, &artist, "", asked, false).await.as_slice(),
            [Action::ArtistLoaded { request, page }]
                if *request == asked && page.top_tracks.len() == 1
        ));

        // An account's page is one where the service keeps them, under who
        // they are.
        let ana = music::UserDetail {
            who: music::Contributor {
                name: "Ana Lima".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            accounts: [("ana".to_owned(), ana)].into(),
            ..Default::default()
        };
        let pages = crate::catalogue::Session::sample_with(shelf.into());
        let account = Collection::User("ana".into());
        assert!(matches!(
            super::opened(&pages, &account, "", asked, false).await.as_slice(),
            [Action::AccountLoaded { request, page }]
                if *request == asked && page.name == "Ana Lima"
        ));

        // The sample answers none of these, and each failure is said, to
        // the view that asked.
        let unanswered = [
            account,
            Collection::Radio(crate::domain::TrackId::from(1)),
            Collection::CollectionRadio {
                seed: music::RadioSeed::Album,
                id: "9".into(),
            },
            Collection::TrackAlbum(crate::domain::TrackId::from(404)),
        ];
        for target in unanswered {
            let said = super::opened(&client, &target, "", asked, false).await;
            assert!(
                matches!(said.as_slice(), [Action::OpenFailed { request, .. }] if *request == asked),
                "{target:?}: {said:?}"
            );
        }
    }

    #[test]
    fn a_radio_is_named_before_its_tracks_answer_and_one_with_no_name_still_plays() {
        use crate::shell::RequestId;
        let seed = crate::domain::TrackId::from(1);
        let asked = RequestId(7);
        let one = crate::domain::Track::sample("One", "A", std::time::Duration::ZERO);
        let named = (vec![one.clone()], Some("radio-1".to_string()));
        assert!(matches!(
            super::tuned(&seed, asked, named).as_slice(),
            [
                Action::RadioNamed { seed: on, playlist },
                Action::CollectionLoaded { request, tracks },
            ] if *on == seed && playlist == "radio-1" && *request == asked && tracks.len() == 1
        ));
        assert!(matches!(
            super::tuned(&seed, asked, (vec![one], None)).as_slice(),
            [Action::CollectionLoaded { request, tracks }] if *request == asked && tracks.len() == 1
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn an_album_s_page_is_sent_at_once_and_what_is_listed_under_it_after_asked_with_its_artist(
    ) {
        use crate::shell::{Collection, RequestId};
        let held = music::Track {
            id: Some("1".into()),
            playable: true,
            ..Default::default()
        };
        let made = music::Album {
            artist_refs: vec![music::ArtistRef {
                name: "Miles Davis".into(),
                id: Some(music::ItemId::provider("ar-2")),
                ..Default::default()
            }],
            ..Default::default()
        };
        let peer = music::SavedArtist {
            id: music::ItemId::provider("ar-9"),
            name: "John Coltrane".into(),
            cover: None,
            added_at: None,
        };
        let rail = music::AlbumCatalogue {
            also_like: vec![music::Album::default()],
            ..Default::default()
        };
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            tracks: ["al-1", "down", "ar-2", "alone"]
                .map(|id| (id.to_owned(), vec![held.clone()]))
                .into(),
            similar: ["ar-2", "gone"]
                .map(|id| (id.to_owned(), vec![peer.clone()]))
                .into(),
            albums: [("al-1".to_owned(), made)].into(),
            rails: [("al-1".to_owned(), rail)].into(),
            ..Default::default()
        });
        let session = crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
        let app = App {
            session: Some(session),
            ..App::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let asked = RequestId(7);
        // Bounded: this test keeps a sender of its own, so a reply never
        // sent would leave the wait open for good.
        let mut next = async || {
            let wait = std::time::Duration::from_secs(5);
            tokio::time::timeout(wait, rx.recv()).await.ok().flatten()
        };
        let album = |id: &str| Collection::Album(id.into());
        super::open_collection(&app, album("al-1"), "Kind of Blue".into(), asked, &tx);
        assert!(matches!(
            next().await,
            Some(Action::ArtistLoaded { request, page })
                if request == asked && page.appears_on.is_empty() && page.top_tracks.len() == 1
        ));
        assert!(matches!(
            next().await,
            Some(Action::AlbumRailRead { request, rail }) if request == asked && rail.related.len() == 1
        ));
        let rails = || shelf.rails_asked.lock().expect("asked").clone();
        assert_eq!(rails(), ["al-1 by ar-2"]);

        // One the service fails on leaves the page as it is, with a line
        // in the log.
        super::open_collection(&app, album("down"), String::new(), asked, &tx);
        let down = match next().await {
            Some(Action::ArtistLoaded { page, .. }) => page.rail.expect("what to ask with"),
            other => panic!("{other:?}"),
        };
        assert!(next().await.is_none(), "nothing of a rail that failed");
        assert_eq!(rails(), ["al-1 by ar-2", "down"]);
        let artist = Collection::Artist("down".into());
        super::open_collection(&app, artist, String::new(), asked, &tx);
        assert!(matches!(next().await, Some(Action::ArtistLoaded { .. })));
        assert!(
            next().await.is_none(),
            "nothing of similar artists that failed"
        );
        assert_eq!(rails().len(), 2, "an artist has no rail to ask for");

        // An artist's page is followed by those the service lists as
        // similar, if any.
        for (id, similar) in [("ar-2", &["John Coltrane"][..]), ("alone", &[])] {
            super::open_collection(
                &app,
                Collection::Artist(id.into()),
                String::new(),
                asked,
                &tx,
            );
            assert!(matches!(
                next().await,
                Some(Action::ArtistLoaded { page, .. }) if page.similar.is_empty()
            ));
            let listed = match next().await {
                Some(Action::SimilarArtistsRead { request, artists }) if request == asked => {
                    artists
                }
                other => panic!("{other:?}"),
            };
            let names: Vec<&str> = listed.iter().map(|artist| artist.name.as_str()).collect();
            assert_eq!(names, similar);
        }
        // Opened again within the minute, the page and they are held.
        let asked_for = || shelf.listed.lock().expect("listed").clone();
        let once = asked_for();
        assert!(once.contains(&"similar to ar-2".to_owned()), "{once:?}");
        super::open_collection(
            &app,
            Collection::Artist("ar-2".into()),
            String::new(),
            asked,
            &tx,
        );
        assert!(matches!(next().await, Some(Action::ArtistLoaded { .. })));
        assert!(matches!(
            next().await,
            Some(Action::SimilarArtistsRead { .. })
        ));
        assert_eq!(asked_for(), once);

        // Those of a page that did not open are not told.
        super::open_collection(
            &app,
            Collection::Artist("gone".into()),
            String::new(),
            asked,
            &tx,
        );
        assert!(matches!(next().await, Some(Action::OpenFailed { .. })));
        assert!(next().await.is_none(), "no page to put them on");

        // A sign-in the service no longer takes is told as any other
        // request tells it.
        let client = app.session.clone().expect("a session");
        shelf
            .expired
            .store(true, std::sync::atomic::Ordering::Relaxed);
        for told in [
            super::album_rail(&client, &down, asked).await,
            super::similar_artists(&client, "ar-3", asked).await,
        ] {
            let told = said_by(&client, told.expect("said"));
            assert!(matches!(told, Action::SessionExpired), "{told:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_a_view_opened_is_fetched_off_the_loop_and_its_reply_reaches_it() {
        use crate::shell::{Collection, RequestId};
        let held = music::Track {
            id: Some("1".into()),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            tracks: [("mix".to_string(), vec![held])].into(),
            ..Default::default()
        };
        let app = App {
            session: Some(crate::catalogue::Session::sample_with(shelf.into())),
            ..App::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mix = Collection::Playlist("mix".into());
        super::open_collection(&app, mix, String::new(), RequestId(7), &tx);
        // Bounded: this test keeps a sender of its own, so a reply never
        // sent would leave the wait open for good.
        let reply = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv()).await;
        assert!(matches!(
            reply,
            Ok(Some(Action::CollectionLoaded { request, tracks })) if request == RequestId(7) && tracks.len() == 1
        ));
    }

    #[test]
    fn a_failed_fetch_signs_out_when_the_session_is_refused_and_says_anything_else() {
        use crate::shell::RequestId;
        let client = crate::catalogue::Session::sample();
        let failed = |error| super::failed(&client, RequestId(3), error);
        let expired = said_by(&client, failed(crate::catalogue::Error::Unauthorized));
        assert!(matches!(expired, Action::SessionExpired), "{expired:?}");
        let gone = crate::catalogue::Error::Other("no such album".into());
        assert!(matches!(
            failed(gone),
            Action::OpenFailed { request: RequestId(3), message } if message == "no such album"
        ));
    }

    #[test]
    fn a_track_opens_the_album_or_the_artist_it_names_and_says_so_when_it_names_none() {
        use crate::shell::{Collection, RequestId};
        let asked = RequestId(7);
        let mut track = crate::domain::Track::sample(
            "One More Time",
            "Daft Punk, Romanthony",
            std::time::Duration::ZERO,
        );
        track.album = "Discovery".into();
        track.cover = Some("http://cover".into());
        // Said, which also ends the wait of the view opened for it: with
        // no answer at all it said "Loading" until it was left.
        assert!(matches!(
            super::named_by(&track, true, asked).as_slice(),
            [Action::OpenFailed { request, message }]
                if *request == asked && message == "One More Time names no album"
        ));
        assert!(matches!(
            super::named_by(&track, false, asked).as_slice(),
            [Action::OpenFailed { request, message }]
                if *request == asked && message == "One More Time names no artist"
        ));

        track.album_id = Some("9".into());
        track.artists = vec![crate::domain::Credit {
            id: "8847".into(),
            name: "Daft Punk".into(),
        }];
        assert!(matches!(
            super::named_by(&track, true, asked).as_slice(),
            [Action::OpenTarget { request, target: Collection::Album(id), title, subtitle, cover }]
                if *request == asked && id == "9" && title == "Discovery"
                    && subtitle == "Daft Punk, Romanthony" && cover.as_deref() == Some("http://cover")
        ));
        // An artist's page brings its own picture, and has no subtitle.
        assert!(matches!(
            super::named_by(&track, false, asked).as_slice(),
            [Action::OpenTarget { request, target: Collection::Artist(id), title, subtitle, cover }]
                if *request == asked && id == "8847" && title == "Daft Punk"
                    && subtitle.is_empty() && cover.is_none()
        ));
        // Credited to several, it asks which; its album is still one.
        track.artists.push(crate::domain::Credit {
            id: "1234".into(),
            name: "Romanthony".into(),
        });
        assert!(matches!(
            super::named_by(&track, false, asked).as_slice(),
            [Action::ArtistsCredited { request, artists }]
                if *request == asked && artists.len() == 2 && artists[1].name == "Romanthony"
        ));
        assert!(matches!(
            super::named_by(&track, true, asked).as_slice(),
            [Action::OpenTarget {
                target: Collection::Album(_),
                ..
            }]
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_made_from_a_file_says_how_many_tracks_it_holds_and_how_many_were_left_out()
    {
        use crate::shell::playlistedit::Edit;
        let shelf = crate::catalogue::Shelf {
            files: true,
            ..Default::default()
        };
        let client = crate::catalogue::Session::sample_with(std::sync::Arc::new(shelf));
        let made = |path: &str| {
            let edit = Edit::Import { path: path.into() };
            let client = std::sync::Arc::clone(&client);
            async move { super::apply_edit(&client, edit).await }
        };
        let said = |message: &str, uuid: &str| Some(super::Edited::of(message, uuid));
        assert_eq!(
            made("/music/Road trip.m3u").await.ok(),
            said(
                "Road trip made: 2 tracks, 1 not in the library left out",
                "Road trip"
            )
        );
        assert_eq!(
            made("/music/all").await.ok(),
            said("all made: 2 tracks", "all")
        );
        let none = made("/music/none.m3u").await.err().map(|e| e.to_string());
        assert_eq!(
            none.as_deref(),
            Some("nothing made of none: 1 not in the library")
        );
    }

    #[test]
    fn a_playlist_written_says_where_and_a_refusal_for_an_expired_sign_in_ends_the_session() {
        use crate::catalogue::Error;
        let path = std::path::PathBuf::from("/music/Mine.m3u8");
        let client = crate::catalogue::Session::sample();
        let exported = |done| {
            let (title, path) = ("Mine".into(), path.clone());
            super::answered(&client, done, Action::PlaylistExported { title, path })
        };
        let written = exported(Ok(()));
        assert!(
            matches!(&written, Action::PlaylistExported { title, path: to } if title == "Mine" && *to == path),
            "{written:?}"
        );
        let expired = said_by(&client, exported(Err(Error::Unauthorized)));
        assert!(matches!(expired, Action::AskRefused), "{expired:?}");
        let refused = exported(Err(Error::Other("cannot write".into())));
        assert!(matches!(&refused, Action::Error(why) if why == "cannot write"));
    }

    #[tokio::test(start_paused = true)]
    async fn p_adds_an_album_a_hundred_tracks_at_a_time_and_reads_it_before_making_a_playlist() {
        use crate::shell::playlistedit::{Addable, Edit};
        use crate::shell::Queueable;
        let track = |id: Option<&str>| music::Track {
            id: id.map(Into::into),
            ..Default::default()
        };
        let long = (0..150).map(|i| track(Some(&i.to_string()))).collect();
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            tracks: [
                (
                    "album",
                    vec![track(Some("1")), track(None), track(Some("2"))],
                ),
                ("long", long),
                ("empty", Vec::new()),
                ("road", vec![track(Some("3"))]),
            ]
            .map(|(id, tracks)| (id.to_string(), tracks))
            .into(),
            ..Default::default()
        });
        let client = crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
        let edits = || shelf.edits.lock().expect("edits").clone();
        let into_mine = |what| Edit::AddTo {
            uuid: "mine".into(),
            title: "Mine".into(),
            what,
        };

        let album = |id: &str| Addable::Tracks(Queueable::Album(id.into()));

        // Each track with an id -- one without would fail the call it went
        // in with -- and nothing counted: the sizes are read back, as a
        // service may leave out what it cannot add.
        let done = super::apply_edit(&client, into_mine(album("album"))).await;
        let added = super::Edited::of("added to Mine", "mine");
        assert_eq!(done.ok().as_ref(), Some(&added));
        assert_eq!(edits(), ["add 1 2 to mine"]);

        // A long one a hundred at a time, never in one request too big.
        assert!(super::apply_edit(&client, into_mine(album("long")))
            .await
            .is_ok());
        let sizes: Vec<usize> = edits()[1..]
            .iter()
            .map(|e| e.split(' ').count() - 3)
            .collect();
        assert_eq!(sizes, [100, 50]);

        // One that cannot be read, or that holds nothing, leaves no empty
        // playlist behind.
        let new = |then_add| Edit::Create {
            name: "New".into(),
            then_add: Some(then_add),
        };
        assert!(super::apply_edit(&client, new(album("gone")))
            .await
            .is_err());
        let empty = super::apply_edit(&client, new(album("empty"))).await;
        let said = empty.err().map(|e| e.to_string()).unwrap_or_default();
        assert_eq!(said, "no tracks to add");
        assert_eq!(edits().len(), 3, "{:?}", edits());

        // A playlist's tracks into a new one, and a track alone, read back
        // too: a playlist of files, or on YouTube Music, holds a track once
        // and leaves out one it holds already.
        let road = Addable::Tracks(Queueable::Playlist("road".into()));
        assert!(super::apply_edit(&client, new(road)).await.is_ok());
        let one = Addable::Track(crate::domain::TrackId("9".into()));
        let done = super::apply_edit(&client, into_mine(one)).await;
        assert_eq!(done.ok(), Some(added));
        assert_eq!(
            edits()[3..],
            ["create New", "add 3 to New", "add 9 to mine"]
        );
        // Those picked with v, in one write.
        let ids = ["7", "8"].map(|id| crate::domain::TrackId(id.into()));
        let picked = Addable::Picked(ids.to_vec());
        assert!(super::apply_edit(&client, into_mine(picked)).await.is_ok());
        assert_eq!(edits()[6..], ["add 7 8 to mine"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_restarted_engine_has_the_next_lined_up_again_once_the_track_is_fetched_again() {
        use crate::playback::{Cmd, PlaybackEvent};
        let mut tracks = vec![
            crate::domain::Track::sample("One", "Someone", std::time::Duration::from_secs(100)),
            crate::domain::Track::sample("Two", "Someone", std::time::Duration::from_secs(100)),
        ];
        tracks[1].id = crate::domain::TrackId::from(2);
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            queue: crate::playback::Queue::new(tracks, 0),
            ..App::default()
        };
        app.now_playing.track = app.queue.current().cloned();
        let (action_tx, _actions) = tokio::sync::mpsc::unbounded_channel();
        let (cmd_tx, commands) = std::sync::mpsc::channel();
        let out = super::Outlets { action_tx, cmd_tx };
        let mut fetched = crate::shell::RequestId::default();
        let mut step = |app: &mut App, action: Action| {
            super::settle(app, Some(action), &out, &mut fetched);
            let sent = commands.try_iter();
            sent.filter(|c| matches!(c, Cmd::Preload(_))).count()
        };
        let one = app.queue.current().map(|t| t.id.clone()).unwrap();
        let downloaded = || Action::Playback(PlaybackEvent::Downloaded(one.clone()));
        assert_eq!(step(&mut app, downloaded()), 1);
        assert_eq!(step(&mut app, Action::RestartEngine), 0, "not yet");
        assert_eq!(step(&mut app, downloaded()), 1, "on the fresh engine");
    }

    /// Song 1 of `songs`, started with Enter in Tracks and all of it
    /// fetched, so Song 2 is lined up behind it.
    async fn playing(songs: &[&str]) -> Looped {
        let song = |id: &&str| music::Track {
            id: Some((*id).into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(songs.iter().map(song).collect()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        let playing = looped.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!(playing, Some("Song 1"));
        assert!(looped.line_up().is_empty(), "not before it is all here");
        looped.all_fetched().await;
        assert_eq!(looped.line_up(), ["preload 2"]);
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_the_service_will_not_stream_takes_no_press_and_the_queue_passes_over_it() {
        let song = |id: &str, playable| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![
                song("1", false),
                song("2", true),
                song("3", false),
                song("4", true),
            ]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let playing = |looped: &Looped| looped.app.now_playing.track.clone().map(|t| t.title);
        let said = |looped: &Looped| looped.app.status.clone();

        // Chosen, it plays nothing and leaves the queue as it was.
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(playing(&looped), None);
        assert!(looped.app.queue.is_empty(), "the queue is left as it was");
        assert_eq!(
            said(&looped).as_deref(),
            Some("Song 1 — not available to stream")
        );

        // The next one down plays, nothing lines up the third behind it,
        // and skipping on passes over it, saying why.
        looped.press('j').await;
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(playing(&looped).as_deref(), Some("Song 2"));
        looped.all_fetched().await;
        assert!(looped.line_up().is_empty(), "the third is not lined up");
        looped.press('n').await;
        assert_eq!(playing(&looped).as_deref(), Some("Song 4"));
        assert_eq!(
            said(&looped).as_deref(),
            Some("Song 3 — not available to stream")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_that_fails_to_load_gives_way_to_the_next_until_three_in_a_row_fail() {
        let mut looped = playing(&["1", "2", "3", "4", "5"]).await;
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        assert_eq!(told(&looped), ["play 2"]);
        gives_up(&mut looped, "2").await;
        assert_eq!(told(&looped), ["play 3"]);
        assert!(looped.bar().contains("Song 3"), "{}", looped.bar());
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("Song 2 — no answer"));
        gives_up(&mut looped, "3").await;
        assert_eq!(told(&looped), ["play 4"]);

        gives_up(&mut looped, "4").await;
        assert!(told(&looped).is_empty(), "three in a row: no fourth");
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Nothing playing"), "{drawn}");
        // Play tries the last one again, and what follows it.
        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 4"]);
        gives_up(&mut looped, "4").await;
        assert_eq!(told(&looped), ["play 5"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_that_starts_or_is_chosen_ends_the_run_of_failures() {
        let mut looped = playing(&["1", "2", "3", "4", "5"]).await;
        looped.press('n').await;
        gives_up(&mut looped, "2").await;
        looped.started().await;
        // Song 3 started, so it is the first of a new run to fail.
        gives_up(&mut looped, "3").await;
        let _ = told(&looped);
        gives_up(&mut looped, "4").await;
        assert_eq!(told(&looped), ["play 5"]);
        // So is Song 1, chosen while Song 5 was loading.
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(told(&looped), ["play 1"]);
        gives_up(&mut looped, "1").await;
        assert_eq!(told(&looped), ["play 2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_on_repeat_that_fails_to_load_gives_way_to_the_next() {
        let mut looped = playing(&["1", "2"]).await;
        while looped.app.queue.repeat != crate::playback::Repeat::One {
            looped.press('r').await;
        }
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        assert_eq!(told(&looped).last().map(String::as_str), Some("play 1"));
        gives_up(&mut looped, "1").await;
        assert_eq!(told(&looped), ["play 2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_paused_as_it_loads_or_turned_down_for_now_does_not_give_way_to_the_next() {
        let mut looped = playing(&["1", "2", "3"]).await;
        looped.press('n').await;
        looped.press(' ').await;
        let _ = told(&looped);
        gives_up(&mut looped, "2").await;
        assert!(told(&looped).is_empty(), "paused, it stays quiet");
        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 2"]);

        // Asked too much of, the service would turn down the next one too, and
        // is not asked why on top: that would sign out here.
        looped.shelf.expired.store(true, Ordering::Relaxed);
        let throttled = crate::playback::PlaybackEvent::Throttled {
            id: "2".into(),
            message: "try again shortly".into(),
        };
        looped.carry_out(Action::Playback(throttled)).await;
        assert!(told(&looped).is_empty());
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("Song 2 — try again shortly"));
        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_that_fails_under_the_end_of_track_timer_is_the_last_one() {
        let mut looped = playing(&["1", "2"]).await;
        while looped.app.sleep != Some(crate::shell::Sleep::EndOfTrack) {
            looped.press('S').await;
        }
        let _ = told(&looped);
        gives_up(&mut looped, "1").await;
        assert!(told(&looped).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_of_the_history_played_on_another_service_is_not_played_nor_starred_by_its_id() {
        let elsewhere = crate::domain::Track {
            id: "655911".into(),
            service: Some("tidal".into()),
            ..crate::domain::Track::sample("Elsewhere", "Someone", Duration::from_secs(200))
        };
        let mut looped = playing(&["1", "2"]).await;
        looped.app.queue.restore_history([elsewhere]);
        let _ = told(&looped);
        // The row under the one playing.
        let row = [KeyCode::Char('H'), KeyCode::Down, KeyCode::Enter];
        keys(&mut looped, &row).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("played on TIDAL"), "{drawn}");
        key(&mut looped, KeyCode::Char('A')).await;
        assert!(looped.edits().is_empty(), "{:?}", looped.edits());
        key(&mut looped, KeyCode::Char('n')).await;
        assert_eq!(told(&looped), ["play 2"], "what followed before");
    }

    #[tokio::test(start_paused = true)]
    async fn the_account_s_plays_are_read_at_sign_in_and_a_page_further_back_from_the_history() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let page = |ids: &[&str], next: Option<&str>| music::Plays {
            tracks: ids.iter().copied().map(song).collect(),
            next: next.map(str::to_owned),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song("1")]),
            account_plays: [
                (None, page(&["8", "9"], Some("older"))),
                (Some("older".to_owned()), page(&["7"], None)),
            ]
            .into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.carry_out(Action::SessionReady).await;
        let file = std::env::temp_dir().join(format!("plays-{}.json", std::process::id()));
        looped.app.history_file = Some(file.clone());
        let listed = |looped: &Looped| -> Vec<String> {
            let played = looped.app.queue.history();
            played.map(|t| t.title.clone()).collect()
        };
        // The row the cursor of the history is on.
        let lit = |looped: &Looped| listed(looped)[looped.app.history_list.selected].clone();
        let walk = |looped: &mut Looped, keys: &str| {
            for key in keys.chars() {
                let pressed = KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE);
                assert!(looped.app.on_key(pressed).is_none(), "{key} asked");
            }
        };
        // Read as the session opens, before anything is played here.
        assert_eq!(listed(&looped), ["Song 8", "Song 9"]);
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(listed(&looped), ["Song 1", "Song 8", "Song 9"]);
        // Read again as the history opens, and the page before from its
        // last row.
        looped.press('H').await;
        walk(&mut looped, "j");
        looped.press('j').await;
        assert_eq!(listed(&looped), ["Song 1", "Song 8", "Song 9", "Song 7"]);
        walk(&mut looped, "j");
        // Played here in turn, a song leaves its row of the service's list
        // for the top, and the cursor on it goes with it.
        assert_eq!(lit(&looped), "Song 7");
        looped.press_code(KeyCode::Enter).await;
        looped.press('n').await;
        assert_eq!(listed(&looped), ["Song 7", "Song 1", "Song 8", "Song 9"]);
        assert_eq!(lit(&looped), "Song 7");
        // A cursor under the row left stays where it is: its song did not
        // move.
        walk(&mut looped, "jj");
        looped.press_code(KeyCode::Enter).await;
        walk(&mut looped, "j");
        looped.press('n').await;
        assert_eq!(listed(&looped), ["Song 8", "Song 7", "Song 1", "Song 9"]);
        assert_eq!(lit(&looped), "Song 9");
        // One over it goes a row down, as its song did.
        looped.press_code(KeyCode::Enter).await;
        walk(&mut looped, "kk");
        assert_eq!(lit(&looped), "Song 7");
        looped.press('n').await;
        assert_eq!(listed(&looped), ["Song 9", "Song 8", "Song 7", "Song 1"]);
        assert_eq!(lit(&looped), "Song 7");
        // Only what was played here is kept for the next run.
        let kept = crate::playback::load_history(&file, &Default::default());
        let _ = std::fs::remove_file(&file);
        let kept: Vec<&str> = kept.iter().map(|t| &*t.title).collect();
        assert_eq!(kept, ["Song 9", "Song 8", "Song 7", "Song 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_of_the_account_s_plays_that_fails_is_told_and_a_session_refused_signs_out() {
        use std::sync::Arc;
        let shelf = Arc::new(crate::catalogue::Shelf {
            account_plays: [(Some("down".to_owned()), Default::default())].into(),
            ..Default::default()
        });
        let session = crate::catalogue::Session::sample_with(Arc::clone(&shelf));
        let read = async |from: Option<&str>| {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            super::load_plays(Arc::clone(&session), from.map(str::to_owned), tx).await;
            said_by(&session, rx.recv().await.expect("an answer"))
        };
        // A page a key asked for, then the newest.
        for (from, asked) in [(Some("older"), true), (None, false)] {
            let failed = read(from).await;
            assert!(
                matches!(&failed, Action::PlaysFailed { older, why }
                    if *older == asked && why.contains("the service is down")),
                "{failed:?}"
            );
        }
        shelf.expired.store(true, Ordering::Relaxed);
        let refused = read(None).await;
        assert!(matches!(refused, Action::SessionExpired), "{refused:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_cursor_on_the_oldest_row_of_a_full_history_stays_on_the_list_as_that_row_goes() {
        let mut looped = playing(&["1", "2"]).await;
        let old = (0..60).map(|n| crate::domain::Track {
            id: crate::domain::TrackId(format!("old {n}")),
            ..crate::domain::Track::sample(&format!("Old {n}"), "Band", Duration::from_secs(1))
        });
        // No more are kept than the history holds: Song 1, then the old.
        looped.app.queue.restore_history(old);
        let last = looped.app.queue.history().count() - 1;
        looped.app.history_list.selected = last;
        looped.press('n').await;
        let listed = looped.app.queue.history().count();
        assert_eq!(listed - 1, last, "one in, one out");
        assert_eq!(looped.app.history_list.selected, last);
    }

    /// Three songs playing from Tracks, the queue kept in the file `name`.
    async fn keeping_its_queue(name: &str) -> (Looped, std::path::PathBuf) {
        let mut looped = playing(&["1", "2", "3"]).await;
        let file = queues(name);
        looped.app.queue_file = Some(file.clone());
        (looped, file)
    }

    /// What the queues of one test are named after, in a folder of its own.
    fn queues(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("queue-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir.join("queue.json")
    }

    fn gone(file: &std::path::Path) {
        let _ = std::fs::remove_dir_all(file.parent().expect("its folder"));
    }

    /// The app started again on the queue kept in `file`, signed in to the
    /// same service.
    async fn started_again(file: &std::path::Path) -> Looped {
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let session = looped.app.session.take().expect("a session");
        looped.app.signed_in_as = None;
        looped.app.queue_file = Some(file.to_owned());
        looped.carry_out(Action::SessionOpened(session)).await;
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn the_app_comes_back_on_the_song_it_was_closed_on_and_space_goes_on_from_there() {
        let (mut looped, file) = keeping_its_queue("back").await;
        looped.press('n').await;
        looped.app.starting = None;
        looped.app.now_playing.place(Duration::from_secs(42));
        super::shut_down(&mut looped.app, || ()).await;

        let mut again = started_again(&file).await;
        let drawn = screen(&mut again);
        assert!(
            drawn.contains("Song 2") && drawn.contains("0:42"),
            "{drawn}"
        );
        assert!(!again.app.now_playing.playing, "nothing plays by itself");
        assert_eq!(again.app.queue_list.selected, 1);
        assert_eq!(again.played(), [""; 0]);
        again.press(' ').await;
        assert_eq!(again.played(), ["play 2 at 42s"]);
        again.press('n').await;
        assert_eq!(again.played(), ["play 3"]);
        again.press('p').await;
        assert_eq!(again.played(), ["play 2"], "once, and from its top after");
        // Another song chosen first starts at its top.
        looped.app.keep_queue();
        let mut again = started_again(&file).await;
        again.press('n').await;
        assert_eq!(again.played(), ["play 3"]);
        // Closed with no way out, it comes back on the song that started.
        let mut again = started_again(&file).await;
        assert!(screen(&mut again).contains("Song 3"));
        gone(&file);
    }

    #[tokio::test(start_paused = true)]
    async fn the_queue_kept_comes_back_over_nothing_playing_and_to_its_own_service_alone() {
        let (mut looped, file) = keeping_its_queue("own").await;
        looped.press('n').await;
        // An app closed before it signed in leaves it as it was.
        let mut out = App {
            queue_file: Some(file.clone()),
            ..App::default()
        };
        super::shut_down(&mut out, || ()).await;
        let mut again = started_again(&file).await;
        assert!(screen(&mut again).contains("Song 2"));
        // Signed in again while it plays, the song goes on.
        again.press('n').await;
        let session = again.app.session.clone().expect("a session");
        again.carry_out(Action::SessionOpened(session)).await;
        let on = again.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!((on, again.app.unloaded), (Some("Song 3"), false));
        // Left for another service, it is there on the way back.
        again.app.starting = None;
        again.app.now_playing.place(Duration::from_secs(30));
        again.app.leave_service();
        assert!(again.app.queue.is_empty());
        assert_eq!(again.app.queue_file.as_deref(), Some(&*file));
        let mut again = started_again(&file).await;
        let drawn = screen(&mut again);
        assert!(
            drawn.contains("Song 3") && drawn.contains("0:30"),
            "{drawn}"
        );
        // Emptied, it does not come back.
        again.app.queue = Default::default();
        super::shut_down(&mut again.app, || ()).await;
        let again = started_again(&file).await;
        assert!(again.app.queue.is_empty());
        // One of another service is neither taken up nor removed, nor is one
        // of another server, or of another account on this one.
        let theirs = crate::playback::Queue::new(again_tracks(), 0);
        let here = again
            .app
            .session
            .as_ref()
            .expect("a session")
            .signed_in_as();
        let elsewhere = here.replace("sample", "elsewhere");
        for other in ["other".into(), elsewhere, format!("{here}2")] {
            theirs.save(&file, &other, Duration::ZERO, &Default::default());
            let mut again = started_again(&file).await;
            assert!(again.app.queue.is_empty(), "{other}");
            super::shut_down(&mut again.app, || ()).await;
            let kept =
                crate::playback::Queue::default().restore(&file, &other, &Default::default());
            assert!(kept.is_some(), "{other}");
        }
        gone(&file);
    }

    #[tokio::test(start_paused = true)]
    async fn each_account_comes_back_to_its_own_queue_where_it_left_it() {
        let shelf = |user: &str| crate::catalogue::Shelf {
            user: user.into(),
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        };
        let (mut looped, file) = keeping_its_queue("accounts").await;
        looped.press('n').await;
        looped.app.starting = None;
        looped.app.now_playing.place(Duration::from_secs(42));
        // Another account signs in once this one's session has expired: the
        // song of the first stops, and nothing of its queue is there.
        signed_in_to(&mut looped, shelf("ana")).await;
        assert!(screen(&mut looped).contains("Nothing playing"));
        assert!(looped.app.queue.is_empty());
        looped.app.queue = crate::playback::Queue::new(again_tracks(), 0);
        looped.app.now_playing.track = again_tracks().pop();
        // And back: each finds its own.
        signed_in_to(&mut looped, shelf("")).await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("Song 2") && drawn.contains("0:42"),
            "{drawn}"
        );
        signed_in_to(&mut looped, shelf("ana")).await;
        assert!(screen(&mut looped).contains("Theirs"));
        // One account, however its name is typed: nothing of it stops.
        looped.app.unloaded = false;
        signed_in_to(&mut looped, shelf("Ana")).await;
        assert!(screen(&mut looped).contains("Theirs"));
        assert!(!looped.app.unloaded, "still in the player");
        gone(&file);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_opened_again_on_another_account_brings_the_queue_that_one_left() {
        let mut looped = playing(&["1", "2"]).await;
        let file = queues("another");
        looped.app.queue_file = Some(file.clone());
        let theirs = crate::playback::Queue::new(again_tracks(), 0);
        theirs.save(
            &file,
            "spotify another ",
            Duration::ZERO,
            &Default::default(),
        );
        keeping(&mut looped, Kept::meeting(&[Meets::Another])).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out_refused(Action::LoadHome).await;
        seconds(&mut looped, 6).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Theirs"), "{drawn}");
        gone(&file);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_gone_on_with_after_a_restart_is_no_new_play_and_starts_over_next_time() {
        let (mut looped, file) = keeping_its_queue("over").await;
        looped.app.starting = None;
        looped.app.now_playing.place(Duration::from_secs(42));
        looped.app.keep_queue();
        let mut again = started_again(&file).await;
        let plays = |looped: &Looped| {
            let played = looped.app.plays.of("sample", &"1".into());
            played.map(|(count, _)| count)
        };
        let started = || {
            Action::Playback(crate::playback::PlaybackEvent::Started {
                id: Some("1".into()),
                bit_depth: None,
                sample_rate: 44_100,
                delivered: crate::domain::Quality::High,
            })
        };
        // Gone on with as a Sonora Session does, without the play key.
        super::resume_for_session(&mut again.app, &again.out.cmd_tx);
        assert_eq!(again.played(), ["play 1 at 42s"]);
        again.carry_out(started()).await;
        assert_eq!(plays(&again), None);
        again.press('n').await;
        again.press('p').await;
        assert_eq!(again.played(), ["play 2", "play 1"]);
        again.carry_out(started()).await;
        assert_eq!(plays(&again), Some(1));
        // One that waited at its top is heard for the first time.
        looped.app.now_playing.place(Duration::ZERO);
        looped.app.keep_queue();
        let mut again = started_again(&file).await;
        again.press(' ').await;
        again.carry_out(started()).await;
        assert_eq!(plays(&again), Some(1));
        gone(&file);
    }

    /// What a queue made on the tests' own service is kept as.
    fn here() -> String {
        crate::catalogue::Session::sample().signed_in_as()
    }

    fn again_tracks() -> Vec<crate::domain::Track> {
        vec![crate::domain::Track::sample(
            "Theirs",
            "Band",
            Duration::from_secs(60),
        )]
    }

    #[tokio::test(start_paused = true)]
    async fn a_radio_station_comes_back_to_be_tuned_in_to_afresh() {
        let (mut looped, file) = keeping_its_queue("station").await;
        let mut station = again_tracks().remove(0);
        station.id = crate::domain::TrackId("station:http://radio.example.org/live".into());
        assert!(crate::catalogue::Session::is_station(&station.id));
        looped.app.queue = crate::playback::Queue::new(vec![station.clone()], 0);
        looped.app.now_playing.track = Some(station);
        looped.app.starting = None;
        looped.app.now_playing.place(Duration::from_secs(600));
        super::shut_down(&mut looped.app, || ()).await;
        let again = started_again(&file).await;
        assert_eq!(again.app.queue.len(), 1);
        assert_eq!(again.app.now_playing.position, Duration::ZERO);
        gone(&file);
    }

    #[tokio::test(start_paused = true)]
    async fn a_queue_comes_back_without_the_covers_of_a_server_address_left_since() {
        let (mut looped, file) = keeping_its_queue("covers").await;
        let cover = "https://old.example.org/rest/getCoverArt?u=me&id=1";
        for track in looped.app.queue.copies() {
            track.cover = Some(cover.into());
        }
        looped.app.keep_queue();
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        };
        let mut again = Looped::signed_in(shelf, Section::Tracks).await;
        let session = again.app.session.take().expect("a session");
        again.app.signed_in_as = None;
        again.app.config.subsonic.server = "https://new.example.org".into();
        again.app.queue_file = Some(file.clone());
        again.carry_out(Action::SessionOpened(session)).await;
        let bar = again.app.now_playing.track.clone().expect("in the bar");
        assert_eq!(bar.cover, None);
        gone(&file);
    }

    #[tokio::test]
    async fn a_sonora_session_says_what_plays_and_not_the_queue_kept() {
        let file = queues("room");
        crate::playback::Queue::new(again_tracks(), 0).save(
            &file,
            &here(),
            Duration::ZERO,
            &Default::default(),
        );
        let mut server = SessionServer::start().await;
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Enter).await;
        looped.hears(&server, session_joined(true, None)).await;
        let _ = server.asked(2).await;
        assert!(looped.app.queue.is_empty() && looped.app.now_playing.track.is_none());
        looped.app.queue_file = Some(file.clone());
        looped.app.signed_in_as = None;
        let session = looped.app.session.clone().expect("a session");
        looped.app.update(Action::SessionOpened(session));
        assert!(looped.app.queue.is_empty());
        // Nor is it lost to what the session plays, or to its end with
        // nothing played.
        let kept =
            || crate::playback::Queue::default().restore(&file, &here(), &Default::default());
        looped.app.keep_queue();
        assert!(kept().is_some());
        looped.app.queue = crate::playback::Queue::new(again_tracks(), 0);
        looped.app.queue.play_last(again_tracks().remove(0));
        looped.app.keep_queue();
        let mut left = crate::playback::Queue::default();
        left.restore(&file, &here(), &Default::default());
        assert_eq!(left.len(), 1);
        looped.app.listening = Default::default();
        looped.app.queue = Default::default();
        looped.app.keep_queue();
        assert!(kept().is_some());
        // Played over once it is, and gone once emptied.
        looped.app.queue = crate::playback::Queue::new(again_tracks(), 0);
        looped.app.keep_queue();
        looped.app.queue = Default::default();
        looped.app.keep_queue();
        assert!(kept().is_none());
        gone(&file);
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn the_app_quits_as_on_q_once_its_terminal_closes() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let watch = tokio::spawn(super::quit_when_told(tx));
        // In before the signal, which would end the tests without it.
        let _own = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup());
        tokio::task::yield_now().await;
        let pid = std::process::id().to_string();
        let sent = std::process::Command::new("kill")
            .args(["-HUP", &pid])
            .status();
        assert!(sent.expect("kill").success());
        let told = rx.recv().await;
        assert!(matches!(told, Some(Action::Quit)), "{told:?}");
        watch.await.expect("over");
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_is_remembered_with_the_service_it_was_played_on() {
        let mut looped = playing(&["1", "2"]).await;
        let file = std::env::temp_dir().join(format!("services-{}.json", std::process::id()));
        looped.app.history_file = Some(file.clone());
        looped.press('n').await;
        let kept = crate::playback::load_history(&file, &Default::default());
        let _ = std::fs::remove_file(&file);
        let played = kept.iter().map(|t| (&*t.title, t.service.as_deref()));
        let played: Vec<_> = played.collect();
        let here = Some("sample");
        assert_eq!(played, [("Song 2", here), ("Song 1", here)]);
    }

    /// A cover on a server at an http address, with what signs in to it.
    const OVER_HTTP: &str = "http://m.example.org/rest/getCoverArt?u=me&t=s3cret&s=salt&id=1";

    /// Signed in to that server and playing the first of two of its songs.
    async fn playing_over_http() -> Looped {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            cover: Some(OVER_HTTP.into()),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "2"].map(song).to_vec()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        looped
    }

    impl Looped {
        /// `address` typed for the Subsonic server in Settings, the session
        /// then ended by `left`, and the server signed in to there.
        fn moved_to(&mut self, address: &str, left: Action) {
            use crate::shell::settings::Setting;
            let setting = Setting::ServerAddress(crate::config::Server::Subsonic);
            (self.app).update(Action::SettingTyped(setting, address.into()));
            self.app.update(left);
            let shelf = std::sync::Arc::clone(&self.shelf);
            let session = crate::catalogue::Session::sample_with(shelf);
            self.app.update(Action::SessionOpened(session));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn h_draws_no_cover_from_the_address_a_server_had_once_it_is_signed_in_to_at_another() {
        let mut looped = playing_over_http().await;
        let mut picker = ratatui_image::picker::Picker::halfblocks();
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
        let picture = image::DynamicImage::new_rgb8(8, 8);
        let art = crate::shell::artwork::Artwork::holding(picker, OVER_HTTP, picture);
        looped.app.artwork = Some(art);

        let mut pictured = Vec::new();
        for address in ["http://m.example.org", "https://m.example.org"] {
            looped.moved_to(address, Action::SwitchProvider);
            looped.key(KeyCode::Char('H')).await;
            let app = &mut looped.app;
            app.artwork.as_mut().expect("artwork").resend();
            let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
            let drawn = crate::shell::geometry::text(&buf);
            assert!(drawn.contains("Song 1"), "{drawn}");
            let sent = |cell: &ratatui::buffer::Cell| cell.symbol().contains("\x1b_G");
            pictured.push(buf.content().iter().any(sent));
        }
        assert_eq!(pictured, [true, false], "with its picture");
    }

    #[tokio::test(start_paused = true)]
    async fn a_queue_that_outlives_its_session_saves_no_cover_of_the_address_its_server_left() {
        let mut looped = playing_over_http().await;
        let file = std::env::temp_dir().join(format!("outlived-{}.json", std::process::id()));
        looped.app.history_file = Some(file.clone());
        looped.moved_to("https://m.example.org", Action::SessionExpired);
        let bar = looped.app.now_playing.track.clone().expect("it plays on");
        assert_eq!((&*bar.title, bar.cover), ("Song 1", None));
        looped.press('n').await;
        let saved = std::fs::read_to_string(&file).expect("the history");
        let _ = std::fs::remove_file(&file);
        assert!(saved.contains("Song 2"), "{saved}");
        assert!(!saved.contains("s3cret"), "{saved}");
    }

    /// The server of that address, or of that name, with one playlist of two
    /// songs, numbered as any other server may number its own.
    fn server_at(at: &str, playlist: &str, song: &str) -> crate::catalogue::Shelf {
        let songs = ["1", "2"].map(|id| music::Track {
            id: Some(id.into()),
            name: format!("{song} {id}"),
            playable: true,
            ..Default::default()
        });
        crate::catalogue::Shelf {
            at: Some(at.to_owned()),
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("9"),
                name: playlist.to_owned(),
                ..Default::default()
            }],
            tracks: [("9".to_owned(), songs.to_vec())].into(),
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        }
    }

    /// The playlist "Road" open on the server `at`, and its first song
    /// playing.
    async fn on_the_road(at: &str) -> Looped {
        let shelf = server_at(at, "Road", "Song");
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        // Its session opened as the loop opens one.
        looped.sign_in_again().await;
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Enter]).await;
        assert!(looped.bar().contains("Song 1"), "{}", looped.bar());
        looped
    }

    /// The sign-in is refused from here on, and the listener signs in to
    /// `next`, handed back for what it hears. What the engine was told until
    /// then is let go of.
    async fn signed_in_to(
        looped: &mut Looped,
        next: crate::catalogue::Shelf,
    ) -> std::sync::Arc<crate::catalogue::Shelf> {
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out(Action::SessionExpired).await;
        let _ = told(looped);
        let next = std::sync::Arc::new(next);
        let session = crate::catalogue::Session::sample_with(std::sync::Arc::clone(&next));
        looped.carry_out(Action::SessionOpened(session)).await;
        next
    }

    #[tokio::test(start_paused = true)]
    async fn what_a_key_opens_from_the_queue_signed_out_says_to_sign_in_again() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            artists: "Someone".into(),
            album_id: Some(music::ItemId::provider("7")),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song("1"), song("2")]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('Q')]).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out(Action::SessionExpired).await;
        // Its album, its artist and its own page.
        for code in ['c', 'a', 'w'] {
            looped.app.status = None;
            let asked = looped.app.on_key(KeyCode::Char(code).into());
            looped.carry_out_refused(asked.expect("an ask")).await;
            // In accord with the sign-in box, drawn with it.
            let drawn = screen(&mut looped);
            let said = "sign in again to open this";
            for shown in ["press Enter to sign in again", said] {
                assert!(drawn.contains(shown), "{code}, {shown}: {drawn}");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn another_server_signed_in_to_after_an_expiry_is_asked_for_nothing_of_the_one_left() {
        // An id is its server's own: on the next one it is another song, which
        // played by itself under the title of the first. Plex tells its servers
        // apart by name, Jellyfin by address.
        for (left, next, back) in [
            ("Living room", "A friend's", false),
            ("https://a.example.org", "https://b.example.org", true),
            ("http://nas:8096", "http://nas:8097", false),
        ] {
            let mut looped = on_the_road(left).await;
            if back {
                key(&mut looped, KeyCode::Esc).await;
            }
            signed_in_to(&mut looped, server_at(next, "Theirs", "Other")).await;
            assert_eq!(told(&looped), ["attach"], "{next}");
            // Nor for the view open then, or the one `]` leads to again.
            key(&mut looped, KeyCode::Char(']')).await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains("Theirs"), "{next}: {drawn}");
            assert!(!drawn.contains("Road"), "{next}: {drawn}");
            assert!(drawn.contains("Nothing playing"), "{next}: {drawn}");
            let queued = queue_drawn(&mut looped, &["Song 1", "Song 2"]).await;
            assert!(queued.is_empty(), "{next}: {queued:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_signed_in_to_again_over_https_goes_on_with_its_queue_and_its_view() {
        // Its ids are the same ones, however its address is spelt.
        for moved in ["https://m.example.org", "http://M.example.org/"] {
            let mut looped = on_the_road("http://m.example.org").await;
            signed_in_to(&mut looped, server_at(moved, "Road", "Song")).await;
            assert_eq!(told(&looped), ["attach", "load 1"], "{moved}");
            assert!(looped.bar().contains("Song 1"), "{moved}");
            // Listed by the playlist alone.
            let drawn = screen(&mut looped);
            assert!(drawn.contains("Song 2"), "{moved}: {drawn}");
            let queued = queue_drawn(&mut looped, &["Song 1", "Song 2"]).await;
            assert_eq!(queued, ["Song 1", "Song 2"], "{moved}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_played_from_an_opened_playlist_is_told_to_its_service_as_played_from_it() {
        use crate::playback::PlaybackEvent;
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("pl-9"),
                name: "Road".into(),
                ..Default::default()
            }],
            tracks: [("pl-9".to_string(), vec![song("2"), song("3")])].into(),
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song("1"), song("2"), song("3")]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let started = || {
            Action::Playback(PlaybackEvent::Started {
                id: None,
                bit_depth: None,
                sample_rate: 44_100,
                delivered: crate::domain::Quality::Lossless,
            })
        };
        // From the Tracks section: no playlist.
        looped.press_code(KeyCode::Enter).await;
        looped.carry_out(started()).await;
        // Opened from the Playlists section: its first track, then the
        // one after it.
        looped.press('3').await;
        looped.press_code(KeyCode::Enter).await;
        looped.press_code(KeyCode::Enter).await;
        looped.carry_out(started()).await;
        looped.carry_out(Action::QueueNext).await;
        looped.carry_out(started()).await;

        let app = &mut looped.app;
        for sending in crate::scrobble::drain(&app.scrobblers, &mut app.scrobble_outbox) {
            tokio::spawn(sending);
        }
        tokio::task::yield_now().await;
        let heard = looped.shelf.heard.lock().expect("heard").clone();
        let began: Vec<&str> = heard
            .iter()
            .map(String::as_str)
            .filter(|h| h.contains("began"))
            .collect();
        assert_eq!(began, ["1 began", "2 began from pl-9", "3 began from pl-9"]);
        // And named again as each is left, for a service that counts those.
        let left = heard.iter().filter(|h| h.contains("streamed"));
        let left: Vec<_> = left.map(|h| (&h[..1], h.contains(" from pl-9"))).collect();
        assert_eq!(left, [("1", false), ("2", true)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_station_of_the_services_own_opens_its_songs_and_their_plays_are_filed_under_it() {
        use crate::playback::PlaybackEvent;
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let station = music::GenreItem::Station(music::Station {
            id: music::ItemId::provider("st-1"),
            name: "Chill Station".into(),
            cover: None,
        });
        // Too short for a list on its own: the next stretch tops it up.
        let shelf = crate::catalogue::Shelf {
            feed: vec![music::GenreSection {
                title: "Stations".into(),
                items: vec![station],
                more: None,
            }],
            own_stations: true,
            tracks: [
                ("station st-1".to_string(), vec![song("1")]),
                ("station st-1 2".to_string(), vec![song("2")]),
            ]
            .into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.carry_out(Action::LoadHome).await;
        looped.press_code(KeyCode::Enter).await;
        let text = screen(&mut looped);
        assert!(
            ["Chill Station", "Song 1", "Song 2"]
                .iter()
                .all(|t| text.contains(t)),
            "{text}"
        );
        looped.press_code(KeyCode::Enter).await;
        looped
            .carry_out(Action::Playback(PlaybackEvent::Started {
                id: None,
                bit_depth: None,
                sample_rate: 44_100,
                delivered: crate::domain::Quality::Lossless,
            }))
            .await;

        let app = &mut looped.app;
        for sending in crate::scrobble::drain(&app.scrobblers, &mut app.scrobble_outbox) {
            tokio::spawn(sending);
        }
        tokio::task::yield_now().await;
        let heard = looped.shelf.heard.lock().expect("heard").clone();
        let began: Vec<&str> = heard
            .iter()
            .map(String::as_str)
            .filter(|h| h.contains("began"))
            .collect();
        assert_eq!(began, ["1 began from station st-1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn taking_the_next_out_of_the_queue_lines_up_the_one_after_it_instead() {
        let mut looped = playing(&["1", "2", "3"]).await;
        // Opening the queue and moving in it are the view's own.
        let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert!(looped.app.on_key(key('Q')).is_none());
        while looped
            .app
            .selected_track()
            .is_some_and(|t| t.title != "Song 2")
        {
            assert!(looped.app.on_key(key('j')).is_none());
        }
        looped.press('x').await;
        assert_eq!(
            looped.app.queue.upcoming().map(|t| &*t.title),
            Some("Song 3")
        );
        assert_eq!(looped.line_up(), ["unline", "preload 3"]);
    }

    #[tokio::test(start_paused = true)]
    async fn taking_the_last_tracks_out_of_a_long_queue_leaves_the_rest_drawn() {
        // The window stayed where the longer queue had it, past the end of
        // what was left: a heading over nothing.
        let ids: Vec<String> = (1..=30).map(|id| id.to_string()).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut looped = playing(&ids).await;
        // Drawn, for the keys to know how many rows there are.
        screen(&mut looped);
        key(&mut looped, KeyCode::Char('Q')).await;
        keys(&mut looped, &[KeyCode::Char('j'); 29]).await;
        keys(&mut looped, &[KeyCode::Char('x'); 10]).await;
        let drawn = screen(&mut looped);
        let lit = drawn
            .lines()
            .find(|l| l.contains('\u{2590}') && l.contains("Song "));
        assert!(lit.is_some_and(|l| l.contains("Song 20 ")), "{drawn}");
        assert!(drawn.contains("Song 15 "), "and those above it:\n{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn taking_out_the_last_track_while_it_plays_moves_on_as_next_does_rather_than_back() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let j = KeyCode::Char('j');
        keys(&mut looped, &[KeyCode::Char('Q'), j, j, j, KeyCode::Enter]).await;
        assert!(looped.bar().contains("Song 4"));
        key(&mut looped, KeyCode::Char('x')).await;
        let bar = looped.bar();
        assert!(
            !bar.contains("Song"),
            "nothing follows it, so the music stops:\n{bar}"
        );
        // With the queue on repeat, its first track follows the last.
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('r')]).await;
        assert!(looped.bar().contains("Song 3"));
        key(&mut looped, KeyCode::Char('x')).await;
        let bar = looped.bar();
        assert!(bar.contains("Song 1"), "{bar}");
        // Put back, it is last again, where it played.
        keys(&mut looped, &[KeyCode::Char('u'), KeyCode::Esc]).await;
        let songs = ["Song 1", "Song 2", "Song 3"];
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);
    }

    #[tokio::test(start_paused = true)]
    async fn a_row_moved_up_the_queue_to_play_next_is_lined_up_in_place_of_the_one_that_was() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let (j, up) = (KeyCode::Char('j'), KeyCode::Char('<'));
        // Song 4, a row up: Song 2 is next still.
        keys(&mut looped, &[KeyCode::Char('Q'), j, j, j, up]).await;
        assert!(looped.line_up().is_empty());
        // To the top of what is to come, it is what plays next.
        key(&mut looped, up).await;
        assert_eq!(looped.line_up(), ["unline", "preload 4"]);
        key(&mut looped, KeyCode::Esc).await;
        let songs = ["Song 1", "Song 4", "Song 2", "Song 3"];
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);
    }

    #[tokio::test(start_paused = true)]
    async fn x_takes_the_picked_rows_of_the_queue_out_together_and_u_brings_them_back() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let said = |looped: &mut Looped, text: &str| screen(looped).contains(text);
        let (j, v) = (KeyCode::Char('j'), KeyCode::Char('v'));
        // Song 2 and Song 4, the second and the last row, out together.
        keys(&mut looped, &[KeyCode::Char('Q'), j, v, j, v]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        assert!(said(
            &mut looped,
            "Removed 2 tracks from the queue · u to undo"
        ));
        // Song 2 was next: Song 3 is.
        assert_eq!(looped.line_up(), ["unline", "preload 3"]);
        key(&mut looped, KeyCode::Esc).await;
        let songs = ["Song 1", "Song 2", "Song 3", "Song 4"];
        let left = ["Song 1", "Song 3"];
        assert_eq!(queue_drawn(&mut looped, &songs).await, left);
        // And back together, where they were.
        keys(&mut looped, &[KeyCode::Char('Q'), KeyCode::Char('u')]).await;
        key(&mut looped, KeyCode::Esc).await;
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);
    }

    #[tokio::test(start_paused = true)]
    async fn x_on_what_plays_and_what_played_takes_both_out_before_the_next_starts_and_u_brings_both_back(
    ) {
        let song = |id: &str, playable| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![
                song("1", true),
                song("2", true),
                song("3", false),
                song("4", true),
            ]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let v = KeyCode::Char('v');
        // Song 2 playing, Song 1 played: both picked, and out.
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('n')]).await;
        keys(&mut looped, &[KeyCode::Char('Q'), KeyCode::Char('k'), v, v]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        // Song 3 is passed over on the way to Song 4, and says so: the
        // word of the two is back over it, for u.
        let bar = looped.bar();
        assert!(bar.contains("Song 4"), "{bar}");
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("Removed 2 tracks from the queue · u to undo"),
            "{drawn}"
        );
        // Read from the queue itself: its list is scrolled to the track
        // playing, the last, and draws no row above it at this height.
        let queued = |looped: &Looped| -> Vec<String> {
            let rows = looped.app.queue.entries();
            rows.iter().map(|(track, _)| track.title.clone()).collect()
        };
        assert_eq!(queued(&looped), ["Song 3", "Song 4"]);
        key(&mut looped, KeyCode::Char('u')).await;
        assert_eq!(queued(&looped), ["Song 1", "Song 2", "Song 3", "Song 4"]);
    }

    #[tokio::test(start_paused = true)]
    async fn play_after_x_stopped_the_music_starts_the_queue_again_rather_than_silence() {
        let mut looped = playing(&["1", "2"]).await;
        let j = KeyCode::Char('j');
        keys(&mut looped, &[KeyCode::Char('Q'), j, KeyCode::Enter]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        assert!(!looped.bar().contains("Song"));
        // As Sonora's Play starts the last song over once the queue ran out.
        key(&mut looped, KeyCode::Char(' ')).await;
        let bar = looped.bar();
        assert!(bar.contains("Song 1"), "{bar}");
    }

    #[tokio::test(start_paused = true)]
    async fn u_puts_back_in_the_queue_what_x_took_out_while_the_word_of_it_is_up() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let songs = ["Song 1", "Song 2", "Song 3", "Song 4"];
        let said = |looped: &mut Looped, text: &str| screen(looped).contains(text);
        keys(&mut looped, &[KeyCode::Char('Q'), KeyCode::Char('j')]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        assert!(said(
            &mut looped,
            "Removed Song 2 from the queue · u to undo"
        ));
        // Another taken out while that is up joins it.
        key(&mut looped, KeyCode::Char('x')).await;
        assert!(said(
            &mut looped,
            "Removed 2 tracks from the queue · u to undo"
        ));
        assert_eq!(
            looped.line_up(),
            ["unline", "preload 3", "unline", "preload 4"]
        );
        key(&mut looped, KeyCode::Char('u')).await;
        assert!(!said(&mut looped, "Removed"));
        assert_eq!(looped.line_up(), ["unline", "preload 2"]);
        key(&mut looped, KeyCode::Esc).await;
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);
        // The one playing goes back where it played, and the next plays on.
        keys(&mut looped, &[KeyCode::Char('Q'), KeyCode::Char('k')]).await;
        keys(&mut looped, &[KeyCode::Char('x'), KeyCode::Char('u')]).await;
        key(&mut looped, KeyCode::Esc).await;
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);
        let playing = looped.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!(playing, Some("Song 2"));
        // Once something else is said, the next taken out is counted alone
        // and put back alone.
        let third = [KeyCode::Char('k'), KeyCode::Char('j'), KeyCode::Char('j')];
        key(&mut looped, KeyCode::Char('Q')).await;
        keys(&mut looped, &third).await;
        key(&mut looped, KeyCode::Char('x')).await;
        key(&mut looped, KeyCode::Char('i')).await;
        assert!(said(&mut looped, "autoplay"));
        key(&mut looped, KeyCode::Char('x')).await;
        assert!(said(
            &mut looped,
            "Removed Song 4 from the queue · u to undo"
        ));
        key(&mut looped, KeyCode::Char('u')).await;
        // And nothing is put back once it is not said. Taking out the last
        // row stepped the cursor back off it.
        keys(&mut looped, &[KeyCode::Char('j'), KeyCode::Char('x')]).await;
        key(&mut looped, KeyCode::Char('i')).await;
        key(&mut looped, KeyCode::Char('u')).await;
        key(&mut looped, KeyCode::Esc).await;
        assert_eq!(queue_drawn(&mut looped, &songs).await, ["Song 1", "Song 2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn z_twice_over_the_saved_songs_mixes_in_a_song_of_their_radio_under_a_star() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let saved = ["1", "2", "3", "4", "5"];
        let radio = |id: &&str| (format!("radio of {id}"), vec![song(&format!("r{id}"))]);
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(saved.map(song).to_vec()),
            tracks: saved.iter().map(radio).collect(),
            marked: Some(saved.iter().map(|id| format!("r{id}")).collect()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        // The radio's songs are all made by AI: none while those are left
        // out.
        looped.app.config.playback.ai = false;
        looped.press('z').await;
        looped.press('z').await;
        assert_eq!(looped.app.queue.len(), 5);
        looped.press('z').await;
        looped.app.config.playback.ai = true;
        looped.press('z').await;
        assert_eq!(looped.app.queue.len(), 5, "shuffle alone adds nothing");
        looped.press('z').await;
        // One, after three of the four songs to come.
        assert_eq!(looped.app.queue.len(), 6);
        assert!(looped.app.queue.recommended_at(4));
        key(&mut looped, KeyCode::Char('Q')).await;
        let drawn = screen(&mut looped);
        let star = crate::shell::icons::recommended();
        assert!(drawn.contains(&format!("{star} Song r")), "{drawn}");
        // Off, it leaves with the shuffle.
        key(&mut looped, KeyCode::Char('z')).await;
        assert_eq!(looped.app.queue.len(), 5);
    }

    #[tokio::test(start_paused = true)]
    async fn the_songs_a_service_since_left_recommends_are_not_mixed_in() {
        let mut looped = playing(&["1", "2", "3", "4", "5"]).await;
        let queue = &mut looped.app.queue;
        queue.set_shuffled(true, &mut |bound| bound - 1);
        queue.set_smart(true);
        let draw = queue.draw().expect("smart shuffle asks");
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            playable: true,
            ..Default::default()
        };
        let radio = |id: &str| (format!("radio of {id}"), vec![song(&format!("r{id}"))]);
        let left = crate::catalogue::Shelf {
            tracks: ["1", "2", "3", "4", "5"].map(radio).into(),
            ..Default::default()
        };
        looped.answered_late(left, Action::Recommend(draw)).await;
        assert_eq!(looped.app.queue.len(), 5);
    }

    #[tokio::test(start_paused = true)]
    async fn u_puts_back_what_x_took_out_of_the_queue_on_the_list_under_it_too() {
        // The status line still offers it there, where `u` was for the
        // list alone.
        let mut looped = playing(&["1", "2", "3"]).await;
        let songs = ["Song 1", "Song 2", "Song 3"];
        let (queue, down, out) = (KeyCode::Char('Q'), KeyCode::Char('j'), KeyCode::Char('x'));
        keys(&mut looped, &[queue, down, out, KeyCode::Esc]).await;
        assert!(screen(&mut looped).contains("u to undo"));
        key(&mut looped, KeyCode::Char('u')).await;
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);
    }

    #[tokio::test(start_paused = true)]
    async fn u_puts_nothing_back_into_a_queue_that_changed_since_x() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let said = |looped: &mut Looped, text: &str| screen(looped).contains(text);
        // What autoplay adds, which lands with no word of it.
        async fn radio(looped: &mut Looped, id: u64) {
            let length = std::time::Duration::from_secs(100);
            let mut track = crate::domain::Track::sample(&format!("Radio {id}"), "Some", length);
            track.id = crate::domain::TrackId::from(id);
            let seed = looped.app.queue.ids().last().cloned().expect("an end");
            let tracks = vec![track];
            looped.carry_out(Action::QueueRadio { seed, tracks }).await;
        }
        keys(&mut looped, &[KeyCode::Char('Q'), KeyCode::Char('j')]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        radio(&mut looped, 9).await;
        // Taken out of the queue as it is now, a track is counted alone,
        key(&mut looped, KeyCode::Char('x')).await;
        assert!(said(
            &mut looped,
            "Removed Song 3 from the queue · u to undo"
        ));
        // and put back alone.
        key(&mut looped, KeyCode::Char('u')).await;
        key(&mut looped, KeyCode::Char('x')).await;
        radio(&mut looped, 10).await;
        key(&mut looped, KeyCode::Char('u')).await;
        assert!(said(
            &mut looped,
            "The queue changed since, so nothing was put back"
        ));
        key(&mut looped, KeyCode::Esc).await;
        let all = [
            "Song 1", "Song 2", "Song 3", "Song 4", "Radio 9", "Radio 10",
        ];
        // Song 3 went back above Song 4, which the last x then took out.
        let left = ["Song 1", "Song 3", "Radio 9", "Radio 10"];
        assert_eq!(queue_drawn(&mut looped, &all).await, left);
    }

    #[tokio::test(start_paused = true)]
    async fn the_sleep_timer_set_to_the_end_of_the_track_takes_the_next_back_and_off_lines_it_up_again(
    ) {
        let mut looped = playing(&["1", "2"]).await;
        while looped.app.sleep != Some(crate::shell::Sleep::EndOfTrack) {
            looped.press('S').await;
        }
        assert_eq!(looped.line_up(), ["unline"]);
        looped.press('S').await;
        assert_eq!(looped.app.sleep, None);
        assert_eq!(looped.line_up(), ["preload 2"]);
    }

    /// What the engine was told, besides the stream's quality, since last
    /// asked.
    fn told(looped: &Looped) -> Vec<String> {
        use crate::playback::Cmd;
        let told = looped.commands.try_iter();
        told.filter_map(|cmd| match cmd {
            Cmd::Attach { .. } => Some("attach".to_owned()),
            Cmd::Stop => Some("stop".to_owned()),
            Cmd::Play(id) => Some(format!("play {id}")),
            Cmd::PlayAt(id, _) | Cmd::Reload(id, _) => Some(format!("load {id}")),
            Cmd::PausedAt(id, _) | Cmd::ReloadPaused(id, _) => Some(format!("load {id} paused")),
            Cmd::Preload(id) => Some(format!("preload {id}")),
            Cmd::Pause => Some("pause".to_owned()),
            Cmd::Resume => Some("resume".to_owned()),
            Cmd::Seek(_) => Some("seek".to_owned()),
            Cmd::Volume(level) => Some(format!("volume {level}")),
            _ => None,
        })
        .collect()
    }

    /// The sleep timer set to the end of the track, and the track ended.
    async fn slept(looped: &mut Looped) {
        while looped.app.sleep != Some(crate::shell::Sleep::EndOfTrack) {
            looped.press('S').await;
        }
        let _ = told(looped);
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn after_the_end_of_track_timer_the_next_track_waits_paused_and_only_play_starts_it() {
        use crate::playback::PlaybackEvent;
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = playing(&["1", "2"]).await;
        let started = PlaybackEvent::Started {
            id: None,
            bit_depth: Some(24),
            sample_rate: 96_000,
            delivered: crate::domain::Quality::HiResLossless,
        };
        looped.carry_out(Action::Playback(started)).await;
        slept(&mut looped).await;
        assert!(told(&looped).is_empty(), "the engine has nothing to stop");
        let bar = looped.bar();
        assert!(bar.contains("Song 2"), "the next waits in the bar: {bar}");
        assert!(bar.contains(crate::shell::icons::pause()), "paused: {bar}");
        assert!(
            !bar.contains("96.0kHz"),
            "the last one's quality went with it: {bar}"
        );
        assert_eq!(looped.app.sleep, None, "the timer is spent");

        // Nothing is loaded to seek in, and an engine started again, for
        // another output, is not handed it to play.
        looped.press('.').await;
        looped.carry_out(Action::RestartEngine).await;
        assert_eq!(told(&looped), ["attach"]);
        assert!(looped.bar().contains("0:00"), "{}", looped.bar());

        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 2"]);
        assert!(
            looped.bar().contains(crate::shell::icons::play()),
            "playing"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_ending_once_the_session_expired_leaves_the_next_one_waiting_for_play() {
        // The engine went on to Song 2 by itself, under Song 1's name in the
        // bar and in a second listen of it.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = playing(&["1", "2"]).await;
        looped.started().await;
        looped.carry_out(Action::SessionExpired).await;
        assert_eq!(looped.line_up(), ["unline"]);
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        looped.sign_in_again().await;
        assert_eq!(told(&looped), ["stop", "attach"], "nothing plays unasked");
        let bar = looped.bar();
        assert!(bar.contains("Song 2"), "{bar}");
        assert!(bar.contains(crate::shell::icons::pause()), "paused: {bar}");
        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 2"]);
        // Begun by the listener, not by the end of Song 1.
        looped.started().await;
        let began = looped.app.listen.as_ref().map(|listen| listen.began);
        assert_eq!(began, Some(music::Cause::Listener));
    }

    #[tokio::test(start_paused = true)]
    async fn the_song_gone_to_once_the_session_expired_waits_for_play_and_the_last_one_stops() {
        // By the desktop's next key, by another app of the service and by
        // `x` in the queue: it moved on under a song that played on.
        let ways = [
            Action::QueueNext,
            Action::JumpInQueue(1),
            Action::RemoveQueued(vec![0]),
        ];
        for gone_on in ways {
            let how = format!("{gone_on:?}");
            let mut looped = playing(&["1", "2", "3"]).await;
            looped.started().await;
            looped.carry_out(Action::SessionExpired).await;
            looped.carry_out(gone_on).await;
            let stop = |cmd| matches!(cmd, crate::playback::Cmd::Stop);
            assert!(looped.commands.try_iter().any(stop), "{how}");
            looped.sign_in_again().await;
            let bar = looped.bar();
            assert!(bar.contains("Song 2"), "{how}: {bar}");
            assert_eq!(told(&looped), ["attach"], "{how}: nothing plays unasked");
            looped.press(' ').await;
            assert_eq!(told(&looped), ["play 2"], "{how}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_engine_started_again_loads_the_track_and_keeps_it_paused_only_if_it_was() {
        let mut looped = playing(&["1", "2"]).await;
        let _ = told(&looped);
        looped.carry_out(Action::RestartEngine).await;
        assert_eq!(told(&looped), ["attach", "load 1"]);
        looped.press(' ').await;
        let _ = told(&looped);
        looped.carry_out(Action::RestartEngine).await;
        assert_eq!(told(&looped), ["attach", "load 1 paused"]);
    }

    #[tokio::test(start_paused = true)]
    async fn h_on_the_volume_row_lowers_the_song_playing_at_once() {
        use crate::shell::settings::Setting;
        let mut looped = playing(&["1", "2"]).await;
        looped.app.sidebar.select(Section::Settings);
        let at = Setting::ALL.iter().position(|s| *s == Setting::Volume);
        looped.app.settings.selected = at.expect("the row");
        looped.press('h').await;
        assert_eq!(told(&looped), ["volume 0.95"]);
    }

    #[tokio::test(start_paused = true)]
    async fn minus_and_zero_are_heard_on_the_song_playing_from_any_view() {
        let mut looped = playing(&["1", "2"]).await;
        for (key, heard) in [('-', 0.95), ('0', 0.0), ('0', 0.95), ('+', 1.0)] {
            looped.press(key).await;
            assert_eq!(told(&looped), [format!("volume {heard}")], "{key}");
            let shown = super::media_state(&looped.app).volume;
            assert_eq!(shown, heard, "{key}: what the desktop shows");
        }
        // The queue and the lyrics have keys of their own.
        for view in ['Q', 'L'] {
            // The queue opens with nothing left to carry out.
            if let Some(action) = looped.app.on_key(KeyCode::Char(view).into()) {
                looped.carry_out(action).await;
            }
            let _ = told(&looped);
            looped.press('0').await;
            assert_eq!(told(&looped).len(), 1, "{view}");
        }
    }

    /// The engine gives up on the song `id`.
    async fn gives_up(looped: &mut Looped, id: &str) {
        let failed = crate::playback::PlaybackEvent::Failed {
            id: id.into(),
            message: "no answer".into(),
        };
        looped.carry_out(Action::Playback(failed)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn play_loads_again_a_song_that_failed_to_load() {
        let mut looped = playing(&["1", "2"]).await;
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        assert_eq!(told(&looped), ["play 2"]);
        gives_up(&mut looped, "2").await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Nothing playing"), "{drawn}");

        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 2"]);
        assert!(looped.bar().contains("Song 2"), "{}", looped.bar());
    }

    #[tokio::test(start_paused = true)]
    async fn play_loads_again_from_the_top_a_song_the_engine_refused() {
        use crate::playback::PlaybackEvent;
        let mut looped = playing(&["1", "2"]).await;
        let at = PlaybackEvent::Position(Duration::from_secs(83));
        looped.carry_out(Action::Playback(at)).await;
        assert!(looped.bar().contains("1:23"), "{}", looped.bar());
        let _ = told(&looped);
        let refused = PlaybackEvent::Error("no keys".into());
        looped.carry_out(Action::Playback(refused)).await;
        let bar = looped.bar();
        assert!(bar.contains("Song 1") && !bar.contains("1:23"), "{bar}");
        // An engine started again, for another output, is not handed it.
        looped.carry_out(Action::RestartEngine).await;
        assert_eq!(told(&looped), ["attach"]);

        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_refused_with_its_session_is_loaded_again_rather_than_passed_over() {
        // Spotify's engine says only that it did not play: three songs went
        // by like that, and the music stopped.
        let mut looped = playing(&["1", "2", "3"]).await;
        let kept = keeping(&mut looped, Kept::default()).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.press('n').await;
        gives_up(&mut looped, "2").await;
        assert_eq!(told(&looped), ["play 2", "attach", "load 2"]);
        assert!(looped.bar().contains("Song 2"), "{}", looped.bar());
        assert_eq!(kept.read(), 1);
        // One that fails with the session taken gives way to the next.
        gives_up(&mut looped, "2").await;
        assert_eq!(told(&looped), ["play 3"]);
        assert_eq!(kept.read(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_started_again_is_not_taken_down_by_what_is_said_of_its_failure() {
        // Enter on it, or another output chosen, while the service was asked
        // why it had failed: the answer passed it over for the next.
        for by_hand in [true, false] {
            let mut looped = playing(&["1", "2", "3"]).await;
            looped.press('n').await;
            let _ = told(&looped);
            // Told twice, as where two places gone to along it both fail.
            for _ in 0..2 {
                let failed = crate::playback::PlaybackEvent::Failed {
                    id: "2".into(),
                    message: "no answer".into(),
                };
                looped.send(Some(Action::Playback(failed)));
            }
            let again = match by_hand {
                true => {
                    let down = looped.app.on_key(KeyCode::Char('j').into());
                    looped.send(down);
                    looped.app.on_key(KeyCode::Enter.into())
                }
                false => Some(Action::ReloadTrack),
            };
            looped.send(again);
            looped.carry_out(Action::Tick).await;
            assert_eq!(told(&looped).len(), 1, "loaded once");
            assert!(looped.bar().contains("Song 2"), "{}", looped.bar());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_left_as_it_failed_does_not_end_the_listen_of_the_one_after_it() {
        // The service was asked why, and by the time it answered the next one
        // had begun: that one was filed as skipped, and never scrobbled.
        let mut looped = playing(&["1", "2", "3"]).await;
        for _ in 0..2 {
            looped.press('n').await;
        }
        let failed = crate::playback::PlaybackEvent::Failed {
            id: "2".into(),
            message: "no answer".into(),
        };
        looped.send(Some(Action::Playback(failed)));
        looped.started().await;
        plays_for(&mut looped, 90).await;
        assert_eq!(listens(&looped), ["3 began"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_that_starts_joins_the_home_page_s_row_of_what_was_played() {
        let mut looped = playing(&["1", "2"]).await;
        looped.app.home_feed = vec![crate::browse::HomeRow {
            heading: "Mixes".into(),
            kind: crate::browse::RowKind::Carousel,
            cards: vec![crate::shell::carousel::Card::new("Mix", "")],
            more: None,
            own_played: false,
            stations: false,
        }];
        let played = |looped: &Looped| -> Vec<(String, usize)> {
            let rows = looped.app.home.rows.iter();
            rows.map(|row| (row.heading.clone(), row.cards.len()))
                .collect()
        };
        looped.press('n').await;
        looped.started().await;
        assert_eq!(
            played(&looped),
            [("Recently played".to_owned(), 2), ("Mixes".to_owned(), 1)]
        );
        looped.press('1').await;
        let text = screen(&mut looped);
        let (row, mixes) = (text.find("Recently played"), text.find("Mixes"));
        assert!(row.is_some() && row < mixes, "{text}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_cut_short_with_its_session_goes_on_with_its_listen_on_the_one_opened_again() {
        // It was filed as two, each of a part of the song.
        let mut looped = playing(&["1", "2"]).await;
        keeping(&mut looped, Kept::default()).await;
        looped.started().await;
        plays_for(&mut looped, 90).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        gives_up(&mut looped, "1").await;
        looped.started().await;
        assert_eq!(listens(&looped), ["1 began"]);
        assert!(looped.bar().contains("1:30"), "{}", looped.bar());
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_gone_to_while_the_session_is_opened_again_is_loaded_once_it_is() {
        let mut looped = playing(&["1", "2", "3"]).await;
        keeping(&mut looped, Kept::meeting(&[Meets::NoAnswer])).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out_refused(Action::LoadHome).await;
        looped.press('n').await;
        gives_up(&mut looped, "2").await;
        assert_eq!(told(&looped), ["play 2"]);
        seconds(&mut looped, 5).await;
        assert_eq!(told(&looped), ["attach", "load 2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn signing_in_again_after_an_expiry_loads_the_song_in_the_bar_where_it_was() {
        // The new session comes with an engine of its own, which held
        // nothing while the bar said that Song 1 played on.
        use crate::playback::{Cmd, PlaybackEvent};
        let mut looped = playing(&["1", "2"]).await;
        looped.started().await;
        let half_a_minute = Duration::from_secs(30);
        let reached = PlaybackEvent::Position(half_a_minute);
        looped.carry_out(Action::Playback(reached)).await;
        looped.carry_out(Action::SessionExpired).await;
        let _ = told(&looped);
        looped.sign_in_again().await;
        let mut sent = looped.commands.try_iter();
        assert!(sent.any(|cmd| matches!(cmd, Cmd::Attach { .. })));
        let loaded = sent.find_map(|cmd| match cmd {
            Cmd::Reload(id, at) => Some((id.to_string(), at)),
            _ => None,
        });
        assert_eq!(loaded, Some(("1".to_owned(), half_a_minute)));
        assert!(looped.bar().contains("Song 1"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_paused_as_the_session_expired_is_loaded_paused_and_play_resumes_it() {
        let mut looped = playing(&["1", "2"]).await;
        looped.press(' ').await;
        looped.carry_out(Action::SessionExpired).await;
        let _ = told(&looped);
        looped.sign_in_again().await;
        assert_eq!(told(&looped), ["attach", "load 1 paused"]);
        looped.press(' ').await;
        assert_eq!(told(&looped), ["resume"]);
    }

    /// The first of two songs of 200 s, heard for its first `secs`.
    async fn heard_for(secs: u64) -> Looped {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            duration: Duration::from_secs(200),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "2"].map(song).to_vec()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        looped.started().await;
        plays_for(&mut looped, secs).await;
        looped
    }

    /// What the service of `shelf` was told of the songs played, sent as the
    /// loop sends it, by a task of its own.
    async fn heard_by(looped: &mut Looped, shelf: &crate::catalogue::Shelf) -> Vec<String> {
        let app = &mut looped.app;
        let _ = crate::scrobble::drain(&app.scrobblers, &mut app.scrobble_outbox);
        tokio::time::sleep(Duration::from_millis(100)).await;
        shelf.heard.lock().expect("heard").clone()
    }

    /// The same, once `n` has left Song 1 for Song 2.
    async fn heard_once_skipped(
        looped: &mut Looped,
        shelf: &crate::catalogue::Shelf,
    ) -> Vec<String> {
        looped.press('n').await;
        looped.started().await;
        heard_by(looped, shelf).await
    }

    #[tokio::test(start_paused = true)]
    async fn the_rest_of_a_song_is_told_to_the_next_sign_in_whose_server_shows_it_and_counts_it() {
        // The one it began on is refused whatever it says.
        let mut looped = heard_for(90).await;
        let next = signed_in_to(&mut looped, starred(Default::default())).await;
        looped.started().await;
        for secs in 91..=105 {
            at(&mut looped, secs).await;
        }
        assert_eq!(
            heard_once_skipped(&mut looped, &next).await,
            [
                "1 Playing at 90s",
                "1 Stopped at 105s",
                "1 played",
                "1 streamed 105s, Listener to Skipped",
                "2 Playing at 0s",
                "2 began",
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_paused_as_the_session_expired_and_skipped_since_counts_on_the_next_sign_in() {
        // Nothing starts it again there.
        let mut looped = heard_for(105).await;
        looped.press(' ').await;
        let next = signed_in_to(&mut looped, starred(Default::default())).await;
        assert_eq!(
            heard_once_skipped(&mut looped, &next).await,
            [
                "1 Stopped at 105s",
                "1 played",
                "1 streamed 105s, Listener to Skipped",
                "2 Playing at 0s",
                "2 began",
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn another_account_signed_in_to_counts_no_play_of_what_the_last_one_heard() {
        let mut looped = heard_for(105).await;
        let theirs = crate::catalogue::Shelf {
            user: "someone else".into(),
            ..starred(Default::default())
        };
        let next = signed_in_to(&mut looped, theirs).await;
        looped.started().await;
        // Nor is what was queued after it there to go on to.
        let heard = heard_once_skipped(&mut looped, &next).await;
        assert!(heard.is_empty(), "{heard:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn another_server_signed_in_to_hears_nothing_of_the_song_the_last_one_gave() {
        // It would count the play for the song it knows by that id.
        let mut looped = on_the_road("https://a.example.org").await;
        looped.started().await;
        let other = server_at("https://b.example.org", "Theirs", "Other");
        let next = signed_in_to(&mut looped, other).await;
        let heard = heard_by(&mut looped, &next).await;
        assert!(heard.is_empty(), "{heard:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_track_repeated_waits_after_the_end_of_track_timer_with_nothing_lined_up() {
        let mut looped = playing(&["1", "2"]).await;
        while looped.app.queue.repeat != crate::playback::Repeat::One {
            looped.press('r').await;
        }
        slept(&mut looped).await;
        assert!(looped.bar().contains("Song 1"));
        // A change to the queue lines up again what follows the track
        // loaded: there is none.
        looped.press('r').await;
        assert!(told(&looped).is_empty());
        looped.press(' ').await;
        assert_eq!(told(&looped), ["play 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn tab_to_another_service_stops_the_song_an_expired_session_left_playing() {
        // The bar went with the service, and nothing on screen could stop
        // what still sounded.
        let mut looped = playing(&["1", "2"]).await;
        looped.carry_out(Action::SessionExpired).await;
        let _ = told(&looped);
        looped.press_code(KeyCode::Tab).await;
        let stop = |cmd| matches!(cmd, crate::playback::Cmd::Stop);
        assert!(looped.commands.try_iter().any(stop));
        assert!(!looped.bar().contains("Song 1"));
    }

    /// `looped` signed in through a provider on the sign-in `kept`, and the
    /// computer asleep since for `minutes`: the wall clock alone went on.
    async fn asleep(looped: &mut Looped, kept: Kept, minutes: u64) -> std::sync::Arc<Kept> {
        let kept = keeping(looped, kept).await;
        let session = looped.app.session.clone().expect("signed in");
        looped.carry_out(Action::SessionOpened(session)).await;
        let _ = told(looped);
        if let Some(opened) = &mut looped.app.wall_clock {
            *opened -= Duration::from_secs(60 * minutes);
        }
        looped.carry_out_refused(Action::Tick).await;
        kept
    }

    #[tokio::test(start_paused = true)]
    async fn a_spotify_session_is_opened_again_once_the_computer_has_slept() {
        // The hour its token lasts was counted without the sleep: Spotify
        // refused every page and song until that hour was up.
        let mut looped = playing(&["1", "2"]).await;
        let kept = asleep(&mut looped, Kept::default(), 10).await;
        assert_eq!(told(&looped), ["attach", "load 1"]);
        let drawn = screen(&mut looped);
        assert!(drawn.contains("signed in to Spotify again"), "{drawn}");
        seconds(&mut looped, 60).await;
        assert_eq!(kept.read(), 1, "once a sleep");
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_that_fails_after_a_sleep_is_loaded_again_with_the_session() {
        // Its stream did not outlast the sleep.
        let mut looped = playing(&["1", "2"]).await;
        asleep(&mut looped, Kept::meeting(&[Meets::NoAnswer]), 10).await;
        gives_up(&mut looped, "1").await;
        assert!(told(&looped).is_empty(), "not passed over for the next");
        seconds(&mut looped, 5).await;
        assert_eq!(told(&looped), ["attach", "load 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_only_slept_stays_until_spotify_can_open_it_again() {
        // The sign-in was down as the computer woke: a minute of that ended a
        // session that Spotify still took.
        let mut looped = playing(&["1", "2"]).await;
        let kept = asleep(&mut looped, Kept::meeting(&[Meets::Trouble; 9]), 10).await;
        seconds(&mut looped, 250).await;
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("Sign-in failed"), "{drawn}");
        let why = "not signed in to Spotify again yet: 403 Forbidden";
        assert!(drawn.contains(why), "{drawn}");
        assert!(told(&looped).is_empty(), "nothing touched meanwhile");
        seconds(&mut looped, 60).await;
        assert_eq!(told(&looped), ["attach", "load 1"]);
        assert_eq!((kept.read(), kept.forgotten()), (10, false));

        // Not for good: its hour may be over, and every song and page would
        // fail with the status line alone to say why.
        let mut looped = playing(&["1", "2"]).await;
        let kept = asleep(&mut looped, Kept::meeting(&[Meets::Trouble; 50]), 10).await;
        seconds(&mut looped, 660).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Sign-in failed"), "{drawn}");
        assert!(!kept.forgotten());
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_is_left_alone_with_no_sleep_and_on_a_service_that_counts_it() {
        let guest = Kept {
            guest: true,
            ..Default::default()
        };
        for (kept, minutes) in [(Kept::default(), 0), (Kept::default(), 1), (guest, 600)] {
            let mut looped = playing(&["1", "2"]).await;
            let kept = asleep(&mut looped, kept, minutes).await;
            assert_eq!(kept.read(), 0, "{minutes} minutes");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn leaving_a_service_stops_its_music() {
        // For another one, or for another library or channel of the same: the
        // engine plays on until it is told, whatever the app forgets.
        for leave in [Action::SwitchProvider, Action::ReloadSession] {
            let left = format!("{leave:?}");
            let mut looped = playing(&["1", "2"]).await;
            let _ = told(&looped);
            // One that asks for its server's address before it contacts any.
            looped.app.config.provider.kind = crate::config::ProviderKind::Subsonic;
            looped.carry_out(leave).await;
            assert_eq!(told(&looped), ["stop"], "{left}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn skipping_to_the_next_takes_nothing_back_and_lines_up_the_one_after_once_it_is_here() {
        let mut looped = playing(&["1", "2", "3"]).await;
        looped.press('n').await;
        assert!(looped.line_up().is_empty(), "not before it is all here");
        looped.all_fetched().await;
        assert_eq!(looped.line_up(), ["preload 3"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_station_queued_behind_another_is_not_fetched_before_its_turn() {
        // Its broadcast would come in for as long as it waited, and be heard
        // from there.
        let mut looped = tuned_in().await;
        looped.all_fetched().await;
        assert!(looped.line_up().is_empty());
        looped.press('n').await;
        assert_eq!(told(&looped), [format!("play {TALK}")]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_end_of_a_song_already_skipped_does_not_skip_the_next_one_too() {
        // Next pressed as a song ends: the key can be read before the end is.
        let ended =
            |id: &str| Action::Playback(crate::playback::PlaybackEvent::Finished(Some(id.into())));
        let mut looped = playing(&["1", "2", "3"]).await;
        looped.started().await;
        looped.press('n').await;
        assert_eq!(told(&looped), ["play 2"]);
        looped.carry_out(ended("1")).await;
        assert!(told(&looped).is_empty());
        assert!(looped.bar().contains("Song 2"), "{}", looped.bar());
        assert_eq!(looped.app.left, Some(music::Cause::Finished));
        looped.carry_out(ended("2")).await;
        assert_eq!(told(&looped), ["play 3"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_start_of_a_song_already_skipped_is_not_taken_for_the_next_one_s() {
        let started = |id: &str| {
            Action::Playback(crate::playback::PlaybackEvent::Started {
                id: Some(id.into()),
                bit_depth: Some(24),
                sample_rate: 96_000,
                delivered: crate::domain::Quality::HiResLossless,
            })
        };
        // The quality in the bar, and how often Song 2 was played.
        let shown = |looped: &mut Looped| {
            let service = looped.app.session.as_ref().expect("signed in").slug();
            let plays = looped.app.plays.of(service, &"2".into());
            let quality = looped.bar().contains("24-bit 96.0kHz");
            (quality, plays.map(|(count, _)| count))
        };
        let mut looped = playing(&["1", "2", "3"]).await;
        looped.press('n').await;
        looped.carry_out(started("1")).await;
        assert_eq!(shown(&mut looped), (false, None));
        looped.carry_out(started("2")).await;
        assert_eq!(shown(&mut looped), (true, Some(1)));
    }

    #[tokio::test(start_paused = true)]
    async fn the_song_left_stops_where_it_was_whatever_comes_late_of_one_skipped_since() {
        use crate::playback::PlaybackEvent;
        let at = |s| Action::Playback(PlaybackEvent::Position(Duration::from_secs(s)));
        let mut looped = playing(&["1", "2", "3"]).await;
        looped.started().await;
        looped.carry_out(at(100)).await;
        looped.press('n').await;
        // The second one starts as next is pressed again.
        looped.press('n').await;
        let late = PlaybackEvent::Started {
            id: Some("2".into()),
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::High,
        };
        looped.carry_out(Action::Playback(late)).await;
        looped.carry_out(at(0)).await;
        looped.started().await;
        let heard = looped.app.scrobble_outbox.heard.iter();
        let stops = heard.filter_map(|(_, told)| match told {
            crate::scrobble::Heard::Report(id, music::Report::Stopped, at) => {
                Some((id.to_string(), at.as_secs()))
            }
            _ => None,
        });
        assert_eq!(stops.collect::<Vec<_>>(), [("1".to_owned(), 100)]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_track_playing_started_again_has_the_next_lined_up_again_once_it_is_here() {
        // A fresh load drops what the engine had lined up behind it.
        let mut looped = playing(&["1", "2"]).await;
        looped.press_code(KeyCode::Enter).await;
        assert!(looped.line_up().is_empty(), "not before it is all here");
        looped.all_fetched().await;
        assert_eq!(looped.line_up(), ["preload 2"]);
    }

    /// What plays once `n` is pressed, each of `times`.
    async fn skipped_to(looped: &mut Looped, times: usize) -> Vec<String> {
        let mut played = Vec::new();
        for _ in 0..times {
            looped.press('n').await;
            let track = looped.app.now_playing.track.as_ref();
            played.push(track.map(|t| t.title.clone()).unwrap_or_default());
        }
        played
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_queued_with_e_plays_next_once_another_track_is_started() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let (e, j, k) = (KeyCode::Char('e'), KeyCode::Char('j'), KeyCode::Char('k'));
        // Song 4 asked for next, then Song 2 started.
        keys(&mut looped, &[j, j, j, e, k, k, KeyCode::Enter]).await;
        assert!(looped.bar().contains("Song 2"));
        assert_eq!(skipped_to(&mut looped, 2).await, ["Song 4", "Song 3"]);
    }

    #[tokio::test(start_paused = true)]
    async fn songs_queued_with_e_play_next_in_their_order_once_another_is_started_under_shuffle() {
        let songs = [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
        ];
        let mut looped = playing(&songs).await;
        let (e, j, k) = (KeyCode::Char('e'), KeyCode::Char('j'), KeyCode::Char('k'));
        // Song 5, Song 3 and Song 4 asked for next, then Song 8 started.
        keys(&mut looped, &[KeyCode::Char('z'), j, j, j, j, e, k, k, e]).await;
        keys(&mut looped, &[j, e, j, j, j, j, KeyCode::Enter]).await;
        assert!(looped.bar().contains("Song 8"));
        assert!(looped.app.queue.shuffled());
        let asked_for = ["Song 5", "Song 3", "Song 4"];
        assert_eq!(skipped_to(&mut looped, 3).await, asked_for);
    }

    #[tokio::test(start_paused = true)]
    async fn songs_queued_with_e_before_anything_plays_come_after_the_track_started() {
        let mut looped = beside_soloist(false).await;
        let (e, j) = (KeyCode::Char('e'), KeyCode::Char('j'));
        keys(&mut looped, &[e, j, e, j, j, KeyCode::Enter]).await;
        assert!(looped.bar().contains("Song d"));
        assert_eq!(skipped_to(&mut looped, 2).await, ["Song a", "Song b"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_song_of_the_run_before_queued_again_comes_after_the_track_started() {
        let mut looped = beside_soloist(false).await;
        let last = crate::domain::Track {
            id: "d".into(),
            ..crate::domain::Track::sample("Song d", "", Duration::ZERO)
        };
        looped.app.queue.restore_history([last]);
        let (history, enter) = (KeyCode::Char('H'), KeyCode::Enter);
        keys(&mut looped, &[history, enter, KeyCode::Esc, enter]).await;
        assert!(looped.bar().contains("Song a"));
        assert_eq!(skipped_to(&mut looped, 2).await, ["Song d", "Song b"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_queued_song_already_heard_is_not_played_again_once_x_took_the_last_one_out() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let (down, up, enter) = (KeyCode::Char('j'), KeyCode::Char('k'), KeyCode::Enter);
        // Song 3 then Song 2 queued behind Song 4, the last of its list.
        let last = KeyCode::Char('E');
        keys(&mut looped, &[down, down, down, enter, up, last, up, last]).await;
        assert_eq!(skipped_to(&mut looped, 2).await, ["Song 3", "Song 2"]);
        // Taken out as it plays with nothing behind it, the music stops.
        keys(&mut looped, &[KeyCode::Char('Q'), KeyCode::Char('x')]).await;
        assert!(!looped.bar().contains("Song"));
        keys(&mut looped, &[KeyCode::Esc, up, enter]).await;
        assert!(looped.bar().contains("Song 1"));
        assert_eq!(skipped_to(&mut looped, 2).await, ["Song 2", "Song 3"]);
    }

    #[test]
    fn the_queue_never_rests_on_a_song_the_service_will_not_stream() {
        use crate::domain::{Track, TrackId};
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        let (cmd_tx, commands) = std::sync::mpsc::channel();
        let song = |id: u64, unavailable| Track {
            id: TrackId::from(id),
            unavailable,
            ..Track::sample(&format!("Song {id}"), "Someone", Duration::from_secs(200))
        };
        let songs = [(1, false), (2, true), (3, false), (4, true), (5, false)];
        let songs = songs.map(|(id, unavailable)| song(id, unavailable));
        app.queue.start_context(songs.to_vec(), 0, None);
        let first = app.queue.current().cloned();
        super::start_track(&mut app, first, &cmd_tx);
        let played = |app: &App| app.now_playing.track.as_ref().map(|t| t.title.clone());
        let told = || {
            let sent = commands.try_iter().filter_map(|c| match c {
                crate::playback::Cmd::Play(id) => Some(id.0),
                _ => None,
            });
            sent.collect::<Vec<_>>()
        };
        assert_eq!(told(), ["1"]);

        // Enter on it in the queue: nothing moves, and the bar says why.
        super::jump_in_queue(&mut app, 1, &cmd_tx);
        assert_eq!(
            app.queue.position(),
            0,
            "the queue stays on the one playing"
        );
        assert!(told().is_empty());
        let said = app.status.clone();
        assert_eq!(said.as_deref(), Some("Song 2 — not available to stream"));

        // The file of the one playing deleted: the next that plays starts.
        super::forget_track(&mut app, &TrackId::from(1), &cmd_tx);
        assert_eq!(told(), ["3"]);
        assert_eq!(played(&app).as_deref(), Some("Song 3"));

        // Taken out of the queue as it plays: the same.
        let at = app.queue.position();
        super::remove_queued(&mut app, &[at], &cmd_tx);
        assert_eq!(told(), ["5"]);
        assert_eq!(played(&app).as_deref(), Some("Song 5"));

        // The list put back in its order has that one, not the deleted one.
        assert!(app.queue.reset(&mut |_| 0));
        let listed = app.queue.entries().into_iter();
        let listed: Vec<String> = listed.map(|(track, _)| track.id.to_string()).collect();
        assert_eq!(listed, ["2", "3", "4", "5"]);
    }

    #[test]
    fn a_stream_length_said_for_a_load_is_not_kept_for_the_next() {
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        let (cmd_tx, _commands) = std::sync::mpsc::channel();
        let secs = std::time::Duration::from_secs;
        let mut track = crate::domain::Track::sample("Song", "Someone", secs(200));
        track.id = crate::domain::TrackId::from("song");
        super::start_track(&mut app, Some(track.clone()), &cmd_tx);
        let length = crate::playback::PlaybackEvent::Length {
            id: Some(track.id.clone()),
            duration: secs(160),
        };
        app.update(Action::Playback(length));
        // That load never started; chosen again, its stream says nothing.
        super::start_track(&mut app, Some(track), &cmd_tx);
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        }));
        let weighed = app.listen.as_ref().map(|l| l.play.duration);
        assert_eq!(weighed, Some(secs(200)));
    }

    /// A scrobbler that keeps what it was told to show as playing.
    #[derive(Default)]
    struct Shown(std::sync::Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl scrobbling::Service for Shown {
        fn id(&self) -> &'static str {
            "shown"
        }

        fn link(&self) -> scrobbling::Link {
            scrobbling::Link::Token
        }

        async fn connect(&self, _: scrobbling::Secret) -> anyhow::Result<scrobbling::Account> {
            Ok(scrobbling::Account::default())
        }

        async fn now_playing(
            &self,
            _: &scrobbling::Account,
            play: &scrobbling::Play,
            at: std::time::Duration,
        ) -> anyhow::Result<()> {
            let shown = format!("{} at {}s", play.title, at.as_secs());
            self.0.lock().expect("shown").push(shown);
            Ok(())
        }

        async fn stopped(&self, _: &scrobbling::Account) -> anyhow::Result<()> {
            self.0.lock().expect("shown").push("nothing".to_owned());
            Ok(())
        }

        async fn scrobble(
            &self,
            _: &scrobbling::Account,
            _: &[scrobbling::Play],
        ) -> anyhow::Result<()> {
            Ok(())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_service_hears_each_start_pause_seek_and_stop_and_each_listen_earned() {
        use crate::playback::PlaybackEvent;
        use crate::scrobble::Answer;
        use std::time::Duration;
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf::default());
        let shown = std::sync::Arc::new(Shown::default());
        let mut app = App {
            session: Some(crate::catalogue::Session::sample_with(
                std::sync::Arc::clone(&shelf),
            )),
            scrobblers: vec![crate::scrobble::Linked {
                service: shown.clone(),
                account: scrobbling::Account::default(),
                enabled: true,
            }],
            ..App::default()
        };
        let (action_tx, mut actions) = tokio::sync::mpsc::unbounded_channel();
        let (cmd_tx, _commands) = std::sync::mpsc::channel();
        let out = super::Outlets { action_tx, cmd_tx };
        let mut fetched = crate::shell::RequestId::default();
        // A pass of the loop, as `run_loop` makes it, and the wait for the
        // next event, in which what was told goes out.
        let mut step = async |app: &mut App, action: Action| {
            super::settle(app, Some(action), &out, &mut fetched);
            super::send_scrobbles(app, &out.action_tx);
            tokio::task::yield_now().await;
        };
        let play = |app: &mut App, id: u64| {
            let mut track =
                crate::domain::Track::sample("Song", "Someone", Duration::from_secs(200));
            track.id = crate::domain::TrackId::from(id);
            super::start_track(app, Some(track), &out.cmd_tx);
        };
        let started = || {
            Action::Playback(PlaybackEvent::Started {
                id: None,
                bit_depth: None,
                sample_rate: 44_100,
                delivered: crate::domain::Quality::Lossless,
            })
        };
        let at = |s| Action::Playback(PlaybackEvent::Position(Duration::from_secs(s)));

        play(&mut app, 1);
        step(&mut app, started()).await;
        step(&mut app, at(30)).await;
        step(&mut app, Action::TogglePause).await;
        step(&mut app, Action::SeekForward).await;
        step(&mut app, Action::TogglePause).await;
        // Chosen and not started yet: the service has not heard of it, so a
        // pause now tells it nothing.
        play(&mut app, 2);
        step(&mut app, Action::TogglePause).await;
        step(&mut app, started()).await;
        for s in 1..=150 {
            step(&mut app, at(s)).await;
        }
        step(&mut app, Action::Playback(PlaybackEvent::Finished(None))).await;
        let answered = std::iter::from_fn(|| actions.try_recv().ok())
            .any(|a| matches!(a, Action::ScrobblerAnswered(_, Answer::Took)));
        assert!(answered, "the loop hears what became of the listen");
        // Taken out of the queue while it plays, with nothing after it.
        let mut three = crate::domain::Track::sample("Song", "Someone", Duration::from_secs(200));
        three.id = crate::domain::TrackId::from(3);
        app.queue.start_context(vec![three], 0, None);
        play(&mut app, 3);
        step(&mut app, started()).await;
        step(&mut app, at(20)).await;
        step(&mut app, Action::RemoveQueued(vec![0])).await;
        // Told as the music stops, not once the next track starts.
        assert!(shelf.heard.lock().expect("heard").ends_with(&[
            "3 Stopped at 20s".to_owned(),
            "3 streamed 0s, Listener to Listener".to_owned(),
        ]));
        // Playing as the app quits.
        play(&mut app, 1);
        step(&mut app, started()).await;
        step(&mut app, at(10)).await;
        super::shut_down(&mut app, || ()).await;

        let heard = shelf.heard.lock().expect("heard").clone();
        // Told where it is every ten seconds as it plays through.
        let progress = (1..=15).map(|n| format!("2 Progress at {}s", n * 10));
        let (before, after) = heard.split_at(heard.len().min(10));
        let (through, after) = after.split_at(after.len().min(15));
        assert!(through.iter().cloned().eq(progress), "{through:?}");
        assert_eq!(
            [before, after].concat(),
            [
                "1 Playing at 0s",
                "1 began",
                // Ten seconds or more on from where it last heard.
                "1 Progress at 30s",
                "1 Paused at 30s",
                "1 Paused at 40s",
                "1 Playing at 40s",
                // Forty seconds of two hundred: stopped, and no listen.
                "1 Stopped at 40s",
                // Left for another: how it began and ended, and how long it
                // played, none of it here, as the bar only jumped. After
                // the stop, which takes the place of a move still waiting.
                "1 streamed 0s, Listener to Skipped",
                "2 Playing at 0s",
                "2 began",
                // Its audio ran out at 150 s of the 200 listed: told where
                // it stopped, and a listen of the time heard, past half.
                // Nothing came after it: left as a stop is.
                "2 Stopped at 150s",
                "2 played",
                "2 streamed 150s, Skipped to Listener",
                "3 Playing at 0s",
                "3 began",
                "3 Progress at 20s",
                "3 Stopped at 20s",
                // Started by hand once the queue had run out.
                "3 streamed 0s, Listener to Listener",
                "1 Playing at 0s",
                "1 began",
                "1 Progress at 10s",
                "1 Stopped at 10s",
                "1 streamed 0s, Listener to Listener",
            ]
        );
        // The scrobblers show it from where it plays, and nothing once the
        // music stops: paused, or the next chosen and paused before it
        // started, run out, taken out of the queue, or the app quit.
        let (playing, nothing) = ("Song at 0s", "nothing");
        assert_eq!(
            *shown.0.lock().expect("shown"),
            [playing, nothing, "Song at 40s", nothing, playing, nothing]
                .into_iter()
                .chain([playing, nothing, playing, nothing])
                .collect::<Vec<_>>()
        );
    }

    /// An app open on Settings whose config names Last.fm, its account kept
    /// in `file` by the last run, and the Maloja server at `url`, which is
    /// not linked yet.
    fn linking(file: &std::path::Path, url: String) -> App {
        let mut lastfm = crate::shell::tests::linked_with("lastfm", "x");
        (lastfm.account.key, lastfm.account.secret) = ("k".into(), "s".into());
        crate::scrobble::store(Some(file), &[lastfm]);
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            scrobble_file: Some(file.to_owned()),
            ..App::default()
        };
        app.sidebar.select(Section::Settings);
        app.config.scrobble.lastfm = Some(crate::config::ApiKeys {
            key: "k".into(),
            secret: "s".into(),
        });
        app.config.scrobble.maloja = Some(crate::config::MalojaConfig {
            url,
            key: "m".into(),
        });
        app
    }

    /// The same, with a ListenBrainz server that is not linked yet either,
    /// and is asked before Maloja's: the two of them, and what the app hears.
    async fn linking_two(
        file: &std::path::Path,
    ) -> (
        App,
        [tokio::net::TcpListener; 2],
        tokio::sync::mpsc::UnboundedReceiver<Action>,
    ) {
        crate::config::install_tls_provider();
        let (listenbrainz, address) = server().await;
        let (maloja, url) = server().await;
        let mut app = linking(file, url);
        app.config.scrobble.listenbrainz = Some("t".into());
        app.config.scrobble.listenbrainz_server = Some(address);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        super::link_scrobblers(&mut app, &tx);
        (app, [listenbrainz, maloja], rx)
    }

    /// The row of the Last.fm account, selected, as Settings draws it.
    fn lastfm_row(app: &mut App) -> String {
        use crate::shell::settings::Setting;
        let at = Setting::ALL.iter().position(|s| *s == Setting::LastfmLink);
        app.settings.selected = at.expect("the row");
        let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
        let drawn = crate::shell::geometry::text(&buf);
        let row = drawn.lines().find(|l| l.contains("Last.fm account"));
        row.expect("the row is drawn").to_owned()
    }

    /// A server on this machine, and its address. The clock, paused, would
    /// jump past a request's time limit while the answer is on its way: a
    /// task that is never done keeps it still.
    async fn server() -> (tokio::net::TcpListener, String) {
        tokio::spawn(async {
            loop {
                tokio::task::yield_now().await;
            }
        });
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await;
        let server = server.expect("a port");
        let url = format!("http://{}", server.local_addr().expect("an address"));
        (server, url)
    }

    /// The next request `server` gets, still to be answered.
    async fn asked(server: &tokio::net::TcpListener) -> tokio::net::TcpStream {
        use tokio::io::AsyncReadExt as _;
        let (mut client, _) = server.accept().await.expect("a request");
        let _ = client.read(&mut [0; 1024]).await;
        client
    }

    /// `page`, sent to the `client` that asked for it.
    async fn answer(mut client: tokio::net::TcpStream, page: &str) {
        use tokio::io::AsyncWriteExt as _;
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}", page.len());
        let sent = format!("{head}\r\nConnection: close\r\n\r\n{page}");
        let sent = client.write_all(sent.as_bytes()).await;
        sent.expect("answered");
    }

    #[tokio::test]
    async fn a_sessions_server_typed_is_one_where_its_health_page_says_so() {
        let (tx, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await;
        let server = server.expect("a port");
        let typed = format!("ws://{}", server.local_addr().expect("an address"));
        for (page, is_one) in [("ok", true), ("<html>another server</html>", false)] {
            super::check_session_server(typed.clone(), &tx);
            answer(asked(&server).await, page).await;
            let said = heard.recv().await;
            assert!(
                matches!(&said, Some(Action::SessionServerChecked(at, up)) if *at == typed && *up == is_one),
                "{said:?}"
            );
        }
        // Nobody there.
        drop(server);
        super::check_session_server(typed, &tx);
        let said = heard.recv().await;
        assert!(
            matches!(said, Some(Action::SessionServerChecked(_, false))),
            "{said:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_kept_from_the_last_run_takes_listens_while_another_waits_to_be_linked() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-kept-{}", std::process::id()));
        let mut app = linking(&dir.join("scrobble.json"), "http://127.0.0.1:9".into());
        // How many services are sent something, with `listens` more heard.
        let sent = |app: &mut App, to: &[crate::scrobble::Linked], listens: usize| {
            let track = crate::domain::Track::sample("Song", "Someone", Duration::from_secs(200));
            let now = std::time::SystemTime::now();
            let listened = crate::scrobble::Listened {
                play: crate::scrobble::Listen::of(&track, None, now).play,
                played: track.duration,
                rule: Default::default(),
            };
            let heard = std::iter::repeat_n(listened, listens);
            app.scrobble_outbox.finished.extend(heard);
            crate::scrobble::drain(to, &mut app.scrobble_outbox).len()
        };
        // One the last run did not see through.
        let lastfm = crate::scrobble::kept(&app.config.scrobble, app.scrobble_file.as_deref());
        assert_eq!(sent(&mut app, &lastfm, 1), 1);

        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        super::link_scrobblers(&mut app, &tx);
        // Maloja is yet to be asked, and never is.
        app.link_task.take().expect("Maloja to link").abort();
        let _ = std::fs::remove_dir_all(&dir);
        let row = lastfm_row(&mut app);
        assert!(row.contains("linked as Last.fm"), "{row}");
        let linked = app.scrobblers.clone();
        assert_eq!(sent(&mut app, &linked, 0), 1, "what the last run left");
        assert_eq!(sent(&mut app, &linked, 1), 1, "and a listen of this one");
    }

    #[tokio::test(start_paused = true)]
    async fn each_scrobbler_is_linked_and_its_account_kept_as_soon_as_it_answers() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-each-{}", std::process::id()));
        let file = dir.join("scrobble.json");
        let (mut app, [listenbrainz, maloja], mut rx) = linking_two(&file).await;
        let valid = r#"{"valid":true,"user_name":"me"}"#;
        answer(asked(&listenbrainz).await, valid).await;
        let _waiting = asked(&maloja).await;
        let answered = rx.try_recv();
        app.update(answered.expect("ListenBrainz's answer, before Maloja's"));

        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            kept.contains("listenbrainz") && kept.contains("lastfm"),
            "{kept}"
        );
        let linked: Vec<_> = app.scrobblers.iter().map(|l| l.service.id()).collect();
        assert_eq!(linked, ["lastfm", "listenbrainz"]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_the_scrobblers_answer_at_start_is_said_on_one_line_with_the_refusals() {
        let dir = std::env::temp_dir().join(format!("sonora-tui-line-{}", std::process::id()));
        let file = dir.join("scrobble.json");
        let (mut app, [listenbrainz, maloja], mut rx) = linking_two(&file).await;
        let invalid = r#"{"valid":false,"message":"Token invalid."}"#;
        answer(asked(&listenbrainz).await, invalid).await;
        answer(asked(&maloja).await, "{}").await;
        answer(asked(&maloja).await, r#"{"name":"Mine"}"#).await;
        app.update(rx.recv().await.expect("ListenBrainz's answer"));
        assert_eq!(app.status, None, "one line for the two of them");
        app.update(rx.recv().await.expect("Maloja's answer"));
        let _ = std::fs::remove_dir_all(&dir);
        let refused = "listenbrainz refused the token: Token invalid.";
        let said = format!("scrobbling to Last.fm, Mine; {refused}");
        assert_eq!(app.status, Some(said));
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_being_replaced_goes_when_its_linking_stops_for_that_of_another() {
        use crate::shell::settings::Setting::{ListenbrainzToken, MalojaKey};
        use crate::shell::tests::linked_with;
        let both = ["listenbrainz", "maloja"];
        let dir = std::env::temp_dir().join(format!("sonora-tui-replaced-{}", std::process::id()));
        let file = dir.join("scrobble.json");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        // The row changed while ListenBrainz's token is still being tried,
        // the one its account has or another.
        for (row, token, left) in [
            (MalojaKey, "old", both.as_slice()),
            (MalojaKey, "new", &["maloja"]),
            (ListenbrainzToken, "new", &both),
        ] {
            let waiting = tokio::spawn(std::future::pending::<()>());
            let mut app = App {
                scrobblers: both.map(|id| linked_with(id, "old")).into(),
                scrobble_file: Some(file.clone()),
                link_task: Some(waiting.abort_handle()),
                linking: vec!["listenbrainz"],
                link_refusals: vec!["teal.fm is down".into()],
                ..App::default()
            };
            crate::scrobble::store(Some(&file), &app.scrobblers);
            app.config.scrobble.listenbrainz = Some(token.into());
            super::relink_scrobblers(&mut app, &row, &tx);
            let kept = std::fs::read_to_string(&file).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&dir);
            // Stopped before it is first run: nothing is asked of a server.
            app.link_task.take().expect("the next linking").abort();
            tokio::task::yield_now().await;
            assert!(waiting.is_finished(), "never two at once");
            let linked: Vec<_> = app.scrobblers.iter().map(|l| l.service.id()).collect();
            assert_eq!(linked, left, "{row:?}, {token}");
            let in_file = both.iter().filter(|id| kept.contains(**id));
            assert!(in_file.eq(left), "{row:?}, {token}: {kept}");
            assert!(
                app.link_refusals.is_empty(),
                "not said with the next answer"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_linking_stopped_by_a_row_that_links_nothing_takes_its_word_down() {
        use crate::shell::settings::Setting::{ListenbrainzToken, MalojaUrl};
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        app.config.scrobble.listenbrainz = Some("t".into());
        super::relink_scrobblers(&mut app, &ListenbrainzToken, &tx);
        assert_eq!(app.status.as_deref(), Some("linking the scrobblers…"));
        // Stopped before it is first run: nothing is asked of a server. The
        // key that goes with the address of a Maloja server is still to come.
        super::relink_scrobblers(&mut app, &MalojaUrl, &tx);
        app.update(rx.recv().await.expect("Maloja's answer"));
        assert_eq!(app.status, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_scrobbler_switched_off_while_another_is_being_linked_stays_off() {
        crate::config::install_tls_provider();
        let dir = std::env::temp_dir().join(format!("sonora-tui-off-{}", std::process::id()));
        let file = dir.join("scrobble.json");
        let (maloja, url) = server().await;
        let mut app = linking(&file, url);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        super::link_scrobblers(&mut app, &tx);
        let asking = asked(&maloja).await;
        assert!(lastfm_row(&mut app).contains("linked as Last.fm"));
        let enter = app.on_key(KeyCode::Enter.into()).expect("the row takes it");
        app.update(enter);
        assert!(lastfm_row(&mut app).contains("linked as Last.fm, off"));

        // Whether its key is right, then its name.
        answer(asking, "{}").await;
        answer(asked(&maloja).await, r#"{"name":"Mine"}"#).await;
        app.update(rx.recv().await.expect("Maloja's answer"));
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        let row = lastfm_row(&mut app);
        assert!(row.contains("linked as Last.fm, off"), "{row}");
        assert_eq!(app.status.as_deref(), Some("scrobbling to Mine"));
        assert!(kept.contains("\"enabled\": false"), "{kept}");
    }

    #[tokio::test(start_paused = true)]
    async fn an_edit_the_service_no_longer_takes_the_session_for_signs_out() {
        let client = crate::catalogue::Session::sample();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let expired = crate::catalogue::Error::Unauthorized;
        super::finish_edit(&client, &tx, Err(expired)).await;
        assert!(matches!(rx.try_recv(), Ok(Action::Error(_))));
        let expired = said_by(&client, rx.try_recv().expect("signed out"));
        assert!(matches!(expired, Action::AskRefused), "{expired:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn whatever_an_expired_session_is_refused_signs_out() {
        // Each of these only said the refusal, and the app stayed signed in
        // to a session the service takes no more.
        let shelf = || {
            starred(crate::catalogue::Shelf {
                picks: Some(Default::default()),
                ..stations(true)
            })
        };
        let gone = crate::shell::StationEdit::Remove {
            id: "1".into(),
            name: "Jazz FM".into(),
        };
        let rules = Action::ReadRules {
            request: crate::shell::RequestId::default(),
            uuid: "workout".into(),
            title: "Workout".into(),
        };
        let asked = [
            (shelf(), Section::Tracks, Action::ToggleFavourite),
            (shelf(), Section::Albums, Action::ToggleFollow),
            (shelf(), Section::Music, Action::LoadHome),
            (shelf(), Section::Explore, Action::LoadExplore),
            (shelf(), Section::Picks, Action::LoadPicks),
            (shelf(), Section::Radio, Action::LoadStations),
            (shelf(), Section::Radio, Action::EditStation(gone)),
            (shelf(), Section::Albums, Action::LoadList(Section::Albums)),
            (smart(true), Section::Playlists, rules),
        ];
        let mut still_signed_in = Vec::new();
        for (shelf, section, asked) in asked {
            let mut looped = Looped::signed_in(shelf, section).await;
            looped.shelf.expired.store(true, Ordering::Relaxed);
            let what = format!("{asked:?}");
            // By hand, as `carry_out` panics on an error said.
            super::settle(
                &mut looped.app,
                Some(asked),
                &looped.out,
                &mut looped.fetched,
            );
            let answer = tokio::time::timeout(Duration::from_secs(10), looped.rx.recv());
            let answer = answer.await.expect("an answer");
            super::settle(&mut looped.app, answer, &looped.out, &mut looped.fetched);
            if !screen(&mut looped).contains("your session expired") {
                still_signed_in.push(what);
            }
        }
        assert!(still_signed_in.is_empty(), "after {still_signed_in:#?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_of_people_is_read_on_as_the_cursor_nears_its_end_and_says_why_it_stops() {
        let person = |id: usize| music::Follower {
            who: music::Contributor {
                id: format!("p{id}"),
                name: format!("Person {id}"),
                avatar: None,
            },
            artist: None,
        };
        let people = |ids: std::ops::Range<usize>| ids.map(person).collect::<Vec<_>>();
        let named = |name: &str| music::UserDetail {
            who: music::Contributor {
                name: name.into(),
                ..Default::default()
            },
            followers: Some(17),
            following: Some(1),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            accounts: [
                ("ana".to_owned(), named("Ana Lima")),
                ("cut".to_owned(), named("Cut Short")),
                ("lone".to_owned(), named("Lone Wolf")),
            ]
            .into(),
            // Ana's second page starts on the last one of the first, as a
            // listing that moved between the two does; the pages of "cut"
            // fail, after the first or at once; no one follows "lone", and
            // the service has no list of whom they follow.
            circles: [
                (
                    "ana followers".to_owned(),
                    vec![people(0..14), people(13..17)],
                ),
                ("cut followers".to_owned(), vec![people(0..1)]),
                ("cut following".to_owned(), Vec::new()),
                ("lone followers".to_owned(), Vec::new()),
            ]
            .into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let by = |owner: &str| crate::library::Playlist {
            uuid: owner.into(),
            owned: false,
            owner: Some(owner.into()),
            ..crate::library::Playlist::sample(owner, 1)
        };
        looped.app.playlists = vec![by("ana"), by("cut"), by("lone")];
        let typed = |key| Action::Key(KeyEvent::new(key, KeyModifiers::NONE));
        let held = |looped: &Looped| looped.app.open_cards.len();
        let more = |looped: &Looped| looped.app.open.as_ref().is_some_and(|o| o.people.is_some());
        let asked = |looped: &Looped| -> Vec<String> {
            let listed = looped.shelf.listed.lock().expect("listed").clone();
            let lists = listed.into_iter().filter(|line| line.contains(" follow"));
            lists.collect()
        };

        looped.carry_out(typed(KeyCode::Char('@'))).await;
        looped.carry_out(typed(KeyCode::Enter)).await;
        let drawn = screen(&mut looped);
        for said in ["Ana Lima — Followers", "Person 0"] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        // One page, until the cursor is within twelve cards of its end.
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.carry_out(Action::Tick).await;
        assert_eq!(held(&looped), 14);
        // Then the next, asked for once however long it takes to come.
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.send(Some(Action::Tick));
        looped.carry_out(Action::Tick).await;
        assert_eq!(held(&looped), 17, "the one listed twice is held once");
        assert!(more(&looped));
        // Read to its end, the listing is over: nothing is asked again.
        for _ in 0..3 {
            looped.carry_out(typed(KeyCode::Char('l'))).await;
        }
        looped.carry_out(Action::Tick).await;
        assert!(!more(&looped) && held(&looped) == 17);
        looped.carry_out(Action::Tick).await;
        assert_eq!(asked(&looped), ["ana followers"]);

        // A listing that breaks off before anyone was read opens no list:
        // why is said over the page it was asked from.
        looped.carry_out(typed(KeyCode::Esc)).await;
        looped.carry_out(typed(KeyCode::Esc)).await;
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.carry_out_refused(typed(KeyCode::Enter)).await;
        let drawn = screen(&mut looped);
        for said in ["Cut Short", "17 followers", "cut off"] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        // Nothing of it was shown to be short of the rest.
        for unsaid in ["— Following", "Not following anyone yet", "no more of"] {
            assert!(!drawn.contains(unsaid), "{unsaid}:\n{drawn}");
        }

        // No one around an account: said in Sonora's words.
        looped.carry_out(typed(KeyCode::Esc)).await;
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        looped.carry_out(typed(KeyCode::Enter)).await;
        let drawn = screen(&mut looped);
        for said in ["Lone Wolf — Followers", "No followers yet"] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        // And a list the service would not open leaves the page as well.
        looped.carry_out(typed(KeyCode::Esc)).await;
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.carry_out_refused(typed(KeyCode::Enter)).await;
        let drawn = screen(&mut looped);
        for said in ["Lone Wolf", "17 followers", "no service behind it"] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        assert!(!drawn.contains("— Following"), "{drawn}");

        // One that breaks off further on keeps who it read and says why.
        looped.carry_out(typed(KeyCode::Esc)).await;
        looped.carry_out(typed(KeyCode::Char('h'))).await;
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        looped.carry_out_refused(typed(KeyCode::Enter)).await;
        let drawn = screen(&mut looped);
        for said in [
            "Cut Short — Followers",
            "Person 0",
            "no more of the list: cut off",
        ] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        assert!(!more(&looped));
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_of_people_is_listed_again_by_a_new_session_and_read_on_under_a_filter() {
        let person = |id: usize| music::Follower {
            who: music::Contributor {
                id: format!("p{id}"),
                name: format!("Person {id}"),
                avatar: None,
            },
            artist: None,
        };
        let people = |ids: std::ops::Range<usize>| ids.map(person).collect::<Vec<_>>();
        let ana = music::UserDetail {
            followers: Some(17),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            accounts: [("ana".to_owned(), ana)].into(),
            circles: [(
                "ana followers".to_owned(),
                vec![people(0..14), people(14..17)],
            )]
            .into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        looped.app.playlists = vec![crate::library::Playlist {
            uuid: "ana".into(),
            owned: false,
            owner: Some("ana".into()),
            ..crate::library::Playlist::sample("ana", 1)
        }];
        let typed = |key| Action::Key(KeyEvent::new(key, KeyModifiers::NONE));
        let held = |looped: &Looped| looped.app.open_cards.len();
        let listings = |looped: &Looped| {
            let listed = looped.shelf.listed.lock().expect("listed");
            listed
                .iter()
                .filter(|line| *line == "ana followers")
                .count()
        };
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        looped.carry_out(typed(KeyCode::Enter)).await;
        assert_eq!((held(&looped), listings(&looped)), (14, 1));

        // Its pages to come were the old session's to read: the list is
        // asked of the new one, and holds each account once still.
        looped.carry_out(Action::SessionExpired).await;
        looped.sign_in_again().await;
        assert_eq!((held(&looped), listings(&looped)), (14, 2));

        // A filter is over the whole list, the pages not read yet too.
        for key in ['/', '1', '6'] {
            looped.carry_out(typed(KeyCode::Char(key))).await;
        }
        looped.carry_out(Action::Tick).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Person 16"), "{drawn}");
        assert_eq!(held(&looped), 17);

        // Read to its end, it is whole: another session lists it no more
        // than it reads a grid of covers again.
        looped.carry_out(Action::SessionExpired).await;
        looped.sign_in_again().await;
        assert_eq!((held(&looped), listings(&looped)), (17, 2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_of_people_the_service_fails_on_is_said_by_the_session_that_listed_them() {
        let one = vec![music::Follower::default()];
        let pages = vec![one.clone(), one];
        let shelf = crate::catalogue::Shelf {
            circles: [("cut followers".to_owned(), pages)].into(),
            ..Default::default()
        };
        let looped = Looped::signed_in(shelf, Section::Profiles).await;
        let session = looped.app.session.clone().expect("a session");
        // A session that replaced the one the list was opened in: the
        // failure is not that session's to tell.
        let other = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let asked = crate::shell::RequestId(7);
        for (app, told) in [(&looped.app, true), (&other, false)] {
            let (first, feed) = session.people("cut", false).await.expect("a listing");
            assert_eq!(first.len(), 1);
            let mut read = async || {
                super::read_people(app, asked, &feed, &tx);
                let page = match rx.recv().await {
                    Some(Action::PeopleRead {
                        request,
                        cards,
                        more,
                    }) if request == asked => (cards.len(), more.is_some()),
                    other => panic!("{other:?}"),
                };
                (page, rx.try_recv().ok())
            };
            let (page, said) = read().await;
            assert!(page == (1, true) && said.is_none(), "{page:?} {said:?}");
            let (page, said) = read().await;
            assert_eq!(page, (0, false));
            let why = "no more of the list: cut off";
            let said = matches!(&said, Some(Action::Error(said)) if said == why);
            assert_eq!(said, told);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn f_on_an_account_s_page_asks_its_service_and_a_refusal_leaves_the_page_as_it_was() {
        let named = |name: &str, artist: Option<&str>| music::UserDetail {
            who: music::Contributor {
                name: name.into(),
                ..Default::default()
            },
            followers: Some(12),
            followed: Some(false),
            artist: artist.map(music::ItemId::provider),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            accounts: [
                ("ana".to_owned(), named("Ana Lima", Some("ar-1"))),
                ("bo".to_owned(), named("Bo Diaz", None)),
                ("shut".to_owned(), named("Shut Door", None)),
            ]
            .into(),
            account_follows: true,
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let by = |owner: &str| crate::library::Playlist {
            uuid: owner.into(),
            owned: false,
            owner: Some(owner.into()),
            ..crate::library::Playlist::sample(owner, 1)
        };
        looped.app.playlists = vec![by("ana"), by("bo"), by("shut")];
        let typed = |key| Action::Key(KeyEvent::new(key, KeyModifiers::NONE));
        let edits = |looped: &Looped| looped.shelf.edits.lock().expect("edits").clone();
        let band = crate::catalogue::Favourable::Artist("ar-1".into());

        looped.carry_out(typed(KeyCode::Char('@'))).await;
        // Twice before the service answers, as a key held: asked once.
        looped.send(Some(typed(KeyCode::Char('F'))));
        looped.carry_out(typed(KeyCode::Char('F'))).await;
        assert_eq!(edits(&looped), ["follow account ana"]);
        let drawn = screen(&mut looped);
        for said in ["Ana Lima   following", "13 followers", "Following Ana Lima"] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        // The artist she also is, among those followed as the service
        // lists them now.
        assert!(looped.app.is_favourite(&band));
        let listed = |looped: &Looped| looped.app.artists.iter().any(|a| a.id == "ar-1");
        assert!(listed(&looped), "{:?}", looped.app.artists);

        looped.carry_out(typed(KeyCode::Char('F'))).await;
        assert_eq!(edits(&looped).len(), 2, "{:?}", edits(&looped));
        assert_eq!(edits(&looped)[1], "unfollow account ana");
        let drawn = screen(&mut looped);
        assert!(drawn.contains("12 followers"), "{drawn}");
        assert!(!drawn.contains("Ana Lima   following"), "{drawn}");
        assert!(!looped.app.is_favourite(&band) && !listed(&looped));

        // One that is no artist as far as its page says: the service may
        // still file it among the artists followed, so they are read again.
        let late = music::SavedArtist {
            id: music::ItemId::provider("late"),
            ..Default::default()
        };
        looped
            .shelf
            .saved_artists
            .lock()
            .expect("artists")
            .push(late);
        looped.carry_out(typed(KeyCode::Esc)).await;
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        looped.carry_out(typed(KeyCode::Char('F'))).await;
        assert_eq!(edits(&looped)[2], "follow account bo");
        let read_again = looped.app.artists.iter().any(|a| a.id == "late");
        assert!(read_again, "{:?}", looped.app.artists);
        let late = crate::catalogue::Favourable::Artist("late".into());
        assert!(looped.app.is_favourite(&late), "its heart is read too");

        // One the service turns down: said, the page as it was, and the
        // key asks again. Nothing changed, so nothing is read again, whose
        // own failure would be said over why.
        let unseen = music::SavedArtist {
            id: music::ItemId::provider("unseen"),
            ..Default::default()
        };
        looped
            .shelf
            .saved_artists
            .lock()
            .expect("artists")
            .push(unseen);
        looped.carry_out(typed(KeyCode::Esc)).await;
        looped.carry_out(typed(KeyCode::Char('l'))).await;
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        looped.carry_out_refused(typed(KeyCode::Char('F'))).await;
        assert_eq!(edits(&looped)[3], "follow account shut");
        let drawn = screen(&mut looped);
        for said in ["Shut Door   not following", "12 followers", "refused shut"] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        looped.carry_out_refused(typed(KeyCode::Char('F'))).await;
        assert_eq!(edits(&looped).len(), 5, "{:?}", edits(&looped));
        let read_again = looped.app.artists.iter().any(|a| a.id == "unseen");
        assert!(!read_again, "{:?}", looped.app.artists);

        // A session the service no longer takes is told as one.
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out_refused(typed(KeyCode::Char('F'))).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("your session expired"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_refused_for_an_expired_session_signs_out_and_the_next_one_is_sent() {
        let mut looped = mine_holding(&["1", "2"]).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        // The playlist left before the answer: open, it was read again, and
        // that read was refused as well.
        let down = KeyEvent::new(KeyCode::Char('>'), KeyModifiers::NONE);
        let moved = looped.app.on_key(down);
        super::settle(&mut looped.app, moved, &looped.out, &mut looped.fetched);
        key(&mut looped, KeyCode::Esc).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("your session expired"), "{drawn}");
        looped.sign_in_again().await;
        key(&mut looped, KeyCode::Enter).await;
        let moved = looped.app.on_key(down);
        assert!(
            matches!(moved, Some(Action::ReorderPlaylist { .. })),
            "{moved:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_answered_once_the_session_has_expired_is_no_answer_to_the_next_one() {
        // Taken for one, it sent the order again with the next move still out.
        let mut looped = mine_holding(&["1", "2", "3"]).await;
        let down = KeyEvent::new(KeyCode::Char('>'), KeyModifiers::NONE);
        let moved = looped.app.on_key(down);
        super::settle(&mut looped.app, moved, &looped.out, &mut looped.fetched);
        let late = looped.rx.recv().await.expect("an answer");
        looped.carry_out(Action::SessionExpired).await;
        looped.sign_in_again().await;
        assert!(looped.app.on_key(down).is_some(), "the next move");
        let then = looped.app.update(late);
        assert!(then.is_none(), "{then:?}");
    }

    /// The tags of some file are written, and the folders were read again
    /// into the session in hand from now on.
    async fn tags_written(looped: &mut Looped) {
        let session = looped.app.session.clone().expect("signed in");
        let again = session.rescanned(Vec::new()).await.expect("read again");
        let track = crate::domain::Track::sample("Tagged", "Someone", Duration::ZERO);
        looped.send(Some(Action::TagsWritten {
            session: again.into(),
            track: Box::new(track),
            albums: Vec::new(),
        }));
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_answered_once_the_folders_were_read_again_for_tags_lets_the_next_one_be_sent() {
        // It was no answer of the session since, and nothing else ever let
        // go of the playlist: its rows went on moving on screen alone.
        let mut looped = mine_holding(&["1", "2", "3"]).await;
        let moved = looped.app.on_key(KeyCode::Char('>').into());
        looped.send(moved);
        let late = looped.rx.recv().await;
        tags_written(&mut looped).await;
        looped.send(late);
        key(&mut looped, KeyCode::Char('>')).await;
        let sent = [
            "reorder mine from 1 2 3 to 2 1 3",
            "reorder mine from 2 1 3 to 2 3 1",
        ];
        assert_eq!(looped.edits(), sent);
    }

    #[tokio::test(start_paused = true)]
    async fn a_star_taken_as_the_folders_are_read_again_for_tags_has_its_heart() {
        // Written down after they were read, it is on no listing yet.
        let _plain = crate::shell::icons::Fixed::at(false);
        let song = music::Track {
            id: Some("local:/music/1.flac".into()),
            name: "Song 1".into(),
            playable: true,
            ..Default::default()
        };
        let songs = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song]),
            ..Default::default()
        };
        for (shelf, section, star, name) in [
            (songs, Section::Tracks, 'A', "Song 1"),
            (albums_that_lag(), Section::Albums, 'F', "Ascension"),
        ] {
            let mut looped = Looped::signed_in(shelf, section).await;
            let starred = looped.app.on_key(KeyCode::Char(star).into());
            looped.send(starred);
            let late = looped.rx.recv().await;
            tags_written(&mut looped).await;
            looped.send(late);
            looped.carry_out(Action::Tick).await;
            assert_eq!(looped.hearts(&[name]), [hearted(name, true)]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_changed_then_left_as_the_session_expires_is_read_again_on_the_way_back() {
        // The service may never have heard of the change, which the view left
        // went on showing, and the next move started from.
        for change in ['>', 'x'] {
            let mut looped = mine_holding(&["1", "2"]).await;
            let pressed = KeyEvent::new(KeyCode::Char(change), KeyModifiers::NONE);
            // Not carried out, so nothing ever answers it.
            let _ = looped.app.on_key(pressed);
            key(&mut looped, KeyCode::Char('w')).await;
            looped.carry_out(Action::SessionExpired).await;
            looped.sign_in_again().await;
            key(&mut looped, KeyCode::Esc).await;
            let drawn = screen(&mut looped);
            let songs = drawn.find("Song 1").zip(drawn.find("Song 2"));
            assert!(songs.is_some_and(|(a, b)| a < b), "{change}: {drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_edit_says_why_and_reads_the_playlists_again() {
        // Part of a long add may be in before the service refused the rest,
        // or the playlist made for it.
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("mine"),
                name: "Mine".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let client = crate::catalogue::Session::sample_with(shelf);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let refused = crate::catalogue::Error::Other("refused".into());
        super::finish_edit(&client, &tx, Err(refused)).await;
        assert!(matches!(rx.try_recv(), Ok(Action::Error(said)) if said == "refused"));
        let mut read = || said_by(&client, rx.try_recv().expect("read again"));
        assert!(matches!(read(), Action::PlaylistsLoaded(lists) if lists.len() == 1));
        // And the hearts, the playlists' among them.
        assert!(matches!(
            read(),
            Action::FavouriteIdsLoaded(ids) if ids.playlists == Some(vec!["mine".into()])
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn an_edit_is_answered_once_the_playlists_are_read_before_the_folders_and_the_hearts() {
        // Its size, title and cover come with the playlists. The rest says
        // nothing of it, and "added to Road" waited for all of it.
        let client = crate::catalogue::Session::sample_with(moods().into());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let added = super::Edited::of("added to Road", "p1");
        super::finish_edit(&client, &tx, Ok(added)).await;
        let told = ["playlists", "added to Road", "folders", "hearts"];
        assert_eq!(all_told(&mut rx), told);
    }

    #[tokio::test(start_paused = true)]
    async fn the_other_playlist_edits_reach_the_service_and_say_what_they_did() {
        use crate::shell::playlistedit::Edit;
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf::default());
        let client = crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
        let p = || "p".to_string();
        for (edit, said, deleted) in [
            (
                Edit::Rename {
                    uuid: p(),
                    name: "Road".into(),
                },
                "renamed to Road",
                false,
            ),
            (Edit::Delete { uuid: p() }, "playlist deleted", true),
            (
                Edit::Visibility {
                    uuid: p(),
                    public: true,
                },
                "the playlist is public now",
                false,
            ),
            (
                Edit::Create {
                    name: "p".into(),
                    then_add: None,
                },
                "created p",
                false,
            ),
        ] {
            let done = super::apply_edit(&client, edit).await;
            let edited = super::Edited {
                deleted,
                ..super::Edited::of(said, p())
            };
            assert_eq!(done.ok(), Some(edited));
        }
        let edits = shelf.edits.lock().expect("edits").clone();
        assert_eq!(
            edits,
            ["rename p to Road", "delete p", "p public: true", "create p"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_made_whose_track_the_service_refuses_is_said_to_be_made() {
        // The refusal alone was said, as if nothing had been made, and
        // trying again made a second one.
        let stuck = music::Track {
            id: Some("stuck".into()),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(vec![stuck]),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        // The first row of P's list makes a playlist, named in place.
        typed(&mut looped, "P");
        key(&mut looped, KeyCode::Enter).await;
        typed(&mut looped, "Road");
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let named = looped.app.on_key(enter).expect("named");
        looped.carry_out_refused(named).await;
        assert_eq!(looped.edits(), ["create Road"]);
        let said = "Road made, but not every track was added: the service refused stuck";
        let drawn = screen(&mut looped);
        assert!(drawn.contains(said), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn an_album_refused_once_part_of_it_is_in_the_playlist_is_said_to_be_there_in_part() {
        // The refusal alone was said, as if nothing had gone in, and adding
        // the album again put its first hundred songs there twice. Of an
        // album of one song, it says it all.
        let refused = "the service refused stuck";
        let in_part = format!("not every track was added to Mine: {refused}");
        for (before, sent) in [(super::ADD_CHUNK, 1), (0, 0)] {
            let ids = (1..=before).map(|n| n.to_string());
            let songs = ids.chain(["stuck".into()]).map(|id| music::Track {
                id: Some(id.as_str().into()),
                playable: true,
                ..Default::default()
            });
            let shelf = crate::catalogue::Shelf {
                playlists: vec![music::Playlist {
                    id: music::ItemId::provider("mine"),
                    name: "Mine".into(),
                    owned: true,
                    ..Default::default()
                }],
                tracks: [("album".to_owned(), songs.collect())].into(),
                ..starred(Default::default())
            };
            let mut looped = Looped::signed_in(shelf, Section::Albums).await;
            // Mine is under the row of P's list that makes a playlist.
            typed(&mut looped, "Pj");
            let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
            let picked = looped.app.on_key(enter).expect("picked");
            looped.carry_out_refused(picked).await;
            assert_eq!(looped.edits().len(), sent);
            let drawn = screen(&mut looped);
            assert!(drawn.contains(refused), "{drawn}");
            assert_eq!(drawn.contains(&in_part), sent > 0, "{drawn}");
        }
    }

    /// An app signed in to a sample shelf, driven as the event loop drives
    /// it: an action carried out through `settle`, then whatever the tasks
    /// it spawned send back, in turn.
    struct Looped {
        app: App,
        out: super::Outlets,
        rx: tokio::sync::mpsc::UnboundedReceiver<Action>,
        fetched: crate::shell::RequestId,
        shelf: std::sync::Arc<crate::catalogue::Shelf>,
        commands: std::sync::mpsc::Receiver<crate::playback::Cmd>,
    }

    impl Looped {
        /// On `section`, once the fetch sign-in makes has been answered.
        async fn signed_in(shelf: crate::catalogue::Shelf, section: Section) -> Self {
            let shelf = std::sync::Arc::new(shelf);
            let session = crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
            let mut app = App {
                signed_in_as: Some((session.account().to_owned(), session.signed_in_as())),
                session: Some(session),
                ..App::default()
            };
            // Radio is listed where the service keeps stations: here, where a
            // test asks for it.
            app.sidebar.set_offered(&[section]);
            app.sidebar.select(section);
            let (action_tx, rx) = tokio::sync::mpsc::unbounded_channel();
            let (cmd_tx, commands) = std::sync::mpsc::channel();
            let mut looped = Self {
                app,
                out: super::Outlets { action_tx, cmd_tx },
                rx,
                fetched: crate::shell::RequestId::default(),
                shelf,
                commands,
            };
            looped.carry_out(Action::LoadFavourites).await;
            looped
        }

        /// `action`, and everything sent back until nothing more comes. A
        /// test's runtime has one thread and the sample answers at once, so
        /// by then every task spawned has run.
        async fn carry_out(&mut self, action: Action) {
            self.carry_out_until(action, |_| true).await;
        }

        /// `action` and what follows it, waiting as long as a loaded machine
        /// may take for one that is `awaited`, and from there until nothing
        /// more comes.
        ///
        /// The tests start with tokio's clock paused, so the quiet wait ends as
        /// soon as nothing is left to run instead of after 100 ms of real time
        /// per action, which made the suite five times longer. A test that
        /// talks to a session server over a real socket keeps the real clock:
        /// a paused one moves past the wait while the reply is in flight.
        async fn carry_out_until(&mut self, action: Action, awaited: impl Fn(&Action) -> bool) {
            let quiet = std::time::Duration::from_millis(100);
            let patient = std::time::Duration::from_secs(10);
            let (mut next, mut seen) = (Some(action), false);
            while let Some(action) = next {
                let answer = match &action {
                    Action::SearchAnswered { answer, .. } => answer.as_ref(),
                    sent => sent,
                };
                if let Action::Error(said)
                | Action::OpenFailed { message: said, .. }
                | Action::SearchFailed { message: said, .. } = answer
                {
                    panic!("{said}");
                }
                seen |= awaited(&action);
                super::settle(&mut self.app, Some(action), &self.out, &mut self.fetched);
                let wait = if seen { quiet } else { patient };
                next = tokio::time::timeout(wait, self.rx.recv())
                    .await
                    .ok()
                    .flatten();
            }
            assert!(seen, "what was awaited never came");
        }

        /// `action` and what follows it, up to its refusal, which is said as
        /// any error is and `carry_out` fails on, and what is read after.
        async fn carry_out_refused(&mut self, action: Action) {
            let mut next = Some(action);
            while let Some(action) = next {
                super::settle(&mut self.app, Some(action), &self.out, &mut self.fetched);
                let quiet = Duration::from_millis(100);
                let sent = tokio::time::timeout(quiet, self.rx.recv()).await;
                next = sent.ok().flatten();
            }
        }

        /// `action` sent, and its answers left to come.
        fn send(&mut self, action: Option<Action>) {
            super::settle(&mut self.app, action, &self.out, &mut self.fetched);
        }

        async fn press(&mut self, key: char) {
            self.press_code(KeyCode::Char(key)).await;
        }

        async fn press_code(&mut self, key: KeyCode) {
            let pressed = KeyEvent::new(key, KeyModifiers::NONE);
            let action = self.app.on_key(pressed).expect("the key is bound");
            self.carry_out(action).await;
        }

        /// `waiting` taken as the loop takes what is there already: a frame,
        /// then a turn, until none is left. How many frames that took.
        async fn turns(&mut self, waiting: impl IntoIterator<Item = Action>) -> usize {
            let mut waiting: std::collections::VecDeque<_> = waiting.into_iter().collect();
            let (mut frames, mut held) = (0, None);
            while held.is_some() || !waiting.is_empty() {
                self.screen();
                frames += 1;
                let next = async |_: &mut App| match waiting.pop_front() {
                    None => std::future::pending().await,
                    taken => taken,
                };
                held = super::take_waiting(&mut self.app, held, next, |app, action| {
                    super::settle(app, action, &self.out, &mut self.fetched);
                })
                .await;
            }
            frames
        }

        /// `asked` on a session of `shelf` since left, and its answers, which
        /// come once the one in hand is open.
        async fn answered_late(&mut self, shelf: crate::catalogue::Shelf, asked: Action) {
            let left = crate::catalogue::Session::sample_with(shelf.into());
            let in_hand = self.app.session.replace(left);
            super::side_effects(&mut self.app, &asked, &self.out);
            self.app.session = in_hand;
            self.carry_out(Action::Tick).await;
        }

        /// Signed in again to the same shelf once the session has expired:
        /// the service takes the new one.
        async fn sign_in_again(&mut self) {
            self.shelf.expired.store(false, Ordering::Relaxed);
            let shelf = std::sync::Arc::clone(&self.shelf);
            let again = crate::catalogue::Session::sample_with(shelf);
            self.carry_out(Action::SessionOpened(again)).await;
        }

        /// What the engine was told to line up or take back since last asked.
        fn line_up(&self) -> Vec<String> {
            use crate::playback::Cmd;
            let told = self.commands.try_iter();
            told.filter_map(|cmd| match cmd {
                Cmd::Preload(id) => Some(format!("preload {id}")),
                Cmd::Unline => Some("unline".to_owned()),
                _ => None,
            })
            .collect()
        }

        /// The engine says all of the track playing is here.
        async fn all_fetched(&mut self) {
            let playing = self.app.now_playing.track.as_ref().expect("playing");
            let id = playing.id.clone();
            let done = crate::playback::PlaybackEvent::Downloaded(id);
            self.carry_out(Action::Playback(done)).await;
        }

        fn edits(&self) -> Vec<String> {
            self.shelf.edits.lock().expect("edits").clone()
        }

        /// The player bar, as drawn: the screen's last lines.
        fn bar(&mut self) -> String {
            let app = &mut self.app;
            let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
            let text = crate::shell::geometry::text(&buf);
            let lines: Vec<&str> = text.lines().collect();
            lines[lines.len().saturating_sub(4)..].join("\n")
        }

        /// Each of `names` drawn, and whether a heart is drawn after it.
        fn hearts(&mut self, names: &[&str]) -> Vec<(String, bool)> {
            let app = &mut self.app;
            let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
            let text = crate::shell::geometry::text(&buf);
            let heart = crate::shell::icons::favourite();
            names
                .iter()
                .filter(|name| text.contains(*name))
                .map(|name| (name.to_string(), text.contains(&format!("{name} {heart}"))))
                .collect()
        }
    }

    /// Whether the cover on screen is the white picture, not the black one:
    /// all the bytes kitty is sent of it are ones, which base64 writes as
    /// slashes.
    fn draws_white(looped: &mut Looped) -> bool {
        // As after a terminal attached: a picture is sent once otherwise.
        looped.app.artwork.as_mut().expect("artwork").resend();
        let app = &mut looped.app;
        let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
        let sent = |cell: &ratatui::buffer::Cell| cell.symbol().contains("\x1b_G");
        let cover = buf.content().iter().find(|c| sent(c)).expect("a cover");
        cover.symbol().contains("////////")
    }

    #[tokio::test(start_paused = true)]
    async fn zen_draws_the_albums_large_cover_which_no_other_view_asks_for() {
        // TIDAL's rows carry a 320 pixel cover, which Zen stretched over
        // half the screen.
        let songs = ["1", "2"].map(|id| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            album_id: Some(music::ItemId::provider("7")),
            cover: Some("https://x/small".into()),
            playable: true,
            ..Default::default()
        });
        let album = music::Album {
            cover_large: Some("https://x/large".to_owned()),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(songs.to_vec()),
            albums: [("7".to_owned(), album)].into(),
            tracks: [("7".to_owned(), Vec::new())].into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let mut picker = ratatui_image::picker::Picker::halfblocks();
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
        let filled = |shade| {
            let pixels = image::RgbImage::from_pixel(8, 8, image::Rgb([shade; 3]));
            image::DynamicImage::ImageRgb8(pixels)
        };
        let mut art = crate::shell::artwork::Artwork::holding(picker, "https://x/small", filled(0));
        art.hold("https://x/large", filled(255));
        looped.app.artwork = Some(art);
        let albums_read = |looped: &Looped| looped.shelf.read.lock().expect("read").len();

        looped.press_code(KeyCode::Enter).await;
        assert!(
            !draws_white(&mut looped),
            "the bar is served by the small one"
        );
        assert_eq!(albums_read(&looped), 0, "and nothing is asked for it");

        assert!(looped.app.on_key(KeyCode::Char('Z').into()).is_none());
        assert!(!draws_white(&mut looped), "the small one until the answer");
        looped.carry_out(Action::Tick).await;
        assert!(draws_white(&mut looped), "the album's own");

        // The next song of the album is under the same cover.
        looped.carry_out(Action::QueueNext).await;
        let playing = looped.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!(playing, Some("Song 2"));
        assert!(draws_white(&mut looped));
        assert_eq!(albums_read(&looped), 1, "asked for once");
    }

    fn hearted(name: &str, heart: bool) -> (String, bool) {
        (name.to_owned(), heart)
    }

    /// A server keeping two internet radio stations, or none at all.
    fn stations(kept: bool) -> crate::catalogue::Shelf {
        let station =
            |id: &str, name: &str, address: &str, homepage: Option<&str>| music::RadioStation {
                id: id.into(),
                name: name.into(),
                address: address.into(),
                homepage: homepage.map(Into::into),
                cover: None,
                server_cover: None,
            };
        crate::catalogue::Shelf {
            stations: kept.then(|| {
                let jazz = station(
                    "1",
                    "Jazz FM",
                    "http://jazz.test/live",
                    Some("https://www.jazz.test/"),
                );
                vec![
                    jazz,
                    station("2", "Talk", "http://talk.test:8000/live", None),
                ]
                .into()
            }),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        }
    }

    /// What the engine was told to play since last asked.
    fn played(looped: &Looped) -> Vec<String> {
        let told = looped.commands.try_iter();
        let play = |cmd| match cmd {
            crate::playback::Cmd::Play(id) => Some(id.to_string()),
            _ => None,
        };
        told.filter_map(play).collect()
    }

    /// The sidebar as drawn: its entries and the numbers beside them.
    fn nav(looped: &mut Looped) -> String {
        let app = &mut looped.app;
        let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
        let text = crate::shell::geometry::text(&buf);
        let entry = |l: &str| {
            let sidebar: String = l.chars().take(26).collect();
            sidebar.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let entries = text
            .lines()
            .map(entry)
            .filter(|l| l.ends_with(|c: char| c.is_ascii_digit()));
        entries.collect::<Vec<_>>().join(" · ")
    }

    /// A service that lists what the artists followed brought out: Nina's
    /// single ten days ago and album forty days ago, and a record from ten
    /// months back.
    fn releases(followed: bool) -> crate::catalogue::Shelf {
        let today = jiff::ZonedDateTime::now().date();
        let record = |id: &str, name: &str, days: i64, kind| music::Album {
            id: music::ItemId::provider(id),
            name: name.into(),
            artists: "Nina".into(),
            release_type: kind,
            release_date: music::ReleaseDate::parse(
                &today
                    .checked_sub(jiff::Span::new().days(days))
                    .expect("a day")
                    .to_string(),
            ),
            ..Default::default()
        };
        let albums = vec![
            record("fresh", "Fresh single", 10, music::ReleaseType::Single),
            record("spring", "Spring", 40, music::ReleaseType::Album),
            record("old", "Old one", 300, music::ReleaseType::Album),
        ];
        let catalogue = music::ArtistCatalogue {
            albums,
            ..Default::default()
        };
        let nina = music::SavedArtist {
            id: music::ItemId::provider("nina"),
            name: "Nina".into(),
            ..Default::default()
        };
        crate::catalogue::Shelf {
            saved_artists: followed
                .then_some(nina)
                .into_iter()
                .collect::<Vec<_>>()
                .into(),
            releases: Some([("nina".to_string(), Ok((catalogue, false)))].into()),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        }
    }

    /// The day `months` back from today, as the cards and the status line
    /// write it.
    fn months_back(months: i64) -> String {
        let today = jiff::ZonedDateTime::now().date();
        let day = today
            .checked_sub(jiff::Span::new().months(months))
            .expect("a day");
        day.strftime("%-d %b %Y").to_string()
    }

    #[tokio::test(start_paused = true)]
    async fn new_releases_lists_what_the_artists_followed_brought_out_and_j_at_the_end_reads_back()
    {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(releases(true), Section::Music).await;
        let session = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::SessionOpened(session));
        let nav = nav(&mut looped);
        assert!(
            nav.ends_with("☺ Profiles 6 · ✦ New releases 7 · ⚙ Settings 8"),
            "{nav}"
        );

        looped.press('7').await;
        assert_eq!(looped.app.sidebar.section(), Section::Releases);
        let since = |months| {
            let today = jiff::ZonedDateTime::now().date();
            today
                .checked_sub(jiff::Span::new().months(months))
                .expect("a day")
        };
        let read = |looped: &Looped| {
            let listed = looped.shelf.listed.lock().expect("listed").clone();
            let releases = listed.into_iter().filter(|l| l.starts_with("releases"));
            releases.collect::<Vec<_>>()
        };
        assert_eq!(
            read(&looped),
            [format!("releases of nina since {}", since(6))]
        );
        let drawn = self::screen(&mut looped);
        let day = |days: i64| {
            let today = jiff::ZonedDateTime::now().date();
            let day = today
                .checked_sub(jiff::Span::new().days(days))
                .expect("a day");
            day.strftime("%-d %b %Y").to_string()
        };
        for shown in [
            "New releases".to_string(),
            "Fresh single".into(),
            "Nina · Single".into(),
            day(10),
            "Spring".into(),
            day(40),
        ] {
            assert!(drawn.contains(&shown), "{shown}:\n{drawn}");
        }
        assert!(!drawn.contains("Old one"), "{drawn}");
        // An album says nothing of its sort.
        assert!(!drawn.contains("· Album"), "{drawn}");
        // Newest first.
        assert!(drawn.find("Fresh single") < drawn.find("Spring"), "{drawn}");
        let said = format!(
            "2 releases since {}: j past the last reads further back",
            months_back(6)
        );
        assert_eq!(looped.app.status.as_deref(), Some(said.as_str()));
        // The entry and the heading, which the status line covered.
        looped.app.status = None;
        let drawn = self::screen(&mut looped);
        assert!(drawn.matches("New releases").count() >= 2, "{drawn}");

        // A card to a row: down to the last row reads nothing yet.
        let app = &mut looped.app;
        crate::shell::geometry::draw(50, 30, |f, _, _| crate::shell::draw(f, app));
        assert_eq!(looped.app.grid_geometry().0, 1);
        let down = || KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        let moved = looped.app.on_key(down()).and_then(|a| looped.app.update(a));
        assert!(moved.is_none(), "{moved:?}");
        assert_eq!(looped.app.release_grid.selected, 1);
        // Down past the last row, six months further back; again before
        // the answer, nothing more.
        let asked = looped.app.on_key(down()).and_then(|a| looped.app.update(a));
        // Asked of Nina alone, the one the service has older ones of.
        assert!(
            matches!(&asked, Some(Action::LoadReleases { months: 12, of: Some(of), .. })
                if of.len() == 1 && of[0].id == "nina"),
            "{asked:?}"
        );
        let twice = looped.app.on_key(down()).and_then(|a| looped.app.update(a));
        assert!(twice.is_none(), "{twice:?}");
        looped.carry_out(asked.expect("asked")).await;
        let back = format!("releases of nina since {}", since(12));
        assert_eq!(read(&looped).last(), Some(&back));
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Old one"), "{drawn}");
        let said = format!("3 releases since {}", months_back(12));
        assert_eq!(looped.app.status.as_deref(), Some(said.as_str()));
        // Nothing older now: down again reads nothing.
        for _ in 0..3 {
            looped.press('j').await;
        }
        assert_eq!(read(&looped).len(), 2);

        // Enter opens the album lit.
        looped.press('l').await;
        looped.press('l').await;
        let lit = looped.app.selected_collection();
        assert!(
            matches!(&lit, Some(crate::shell::Collection::Album(id)) if id == "old"),
            "{lit:?}"
        );

        // Read once, not at each visit.
        looped.press('6').await;
        looped.press('7').await;
        assert_eq!(read(&looped).len(), 2);
        // An artist followed or let go: read again as New releases is
        // gone to.
        looped.press('6').await;
        looped.app.update(Action::FollowChanged {
            what: crate::catalogue::Favourable::Artist("ada".into()),
            name: "Ada".into(),
            following: true,
        });
        looped.press('7').await;
        assert_eq!(read(&looped).len(), 3);
        // An answer for a session since left is another account's.
        let left = looped.app.session.clone().expect("signed in");
        let shelf = std::sync::Arc::clone(&looped.shelf);
        let again = crate::catalogue::Session::sample_with(shelf);
        assert!(looped.app.releases.read());
        looped.app.release_grid.selected = 2;
        looped.app.release_grid.filter = "nina".into();
        looped.app.update(Action::SessionOpened(again));
        let grid = &looped.app.release_grid;
        assert_eq!((grid.selected, grid.filter.as_str()), (0, ""));
        assert!(
            !looped.app.releases.read(),
            "another account's to read first"
        );
        assert!(looped.app.releases.listed.is_empty());
        // Opened over New releases, the session reads them.
        let ready = looped.app.update(Action::SessionReady);
        assert!(
            matches!(
                ready,
                Some(Action::LoadReleases {
                    months: 6,
                    of: None,
                    ..
                })
            ),
            "{ready:?}"
        );
        looped.app.update(Action::ReleasesLoaded {
            from: left,
            asked: looped.app.releases_asked,
            months: 6,
            today: jiff::ZonedDateTime::now().date(),
            read: Ok(Vec::new()),
        });
        assert!(!looped.app.releases.read());
    }

    #[tokio::test(start_paused = true)]
    async fn ctrl_d_on_the_last_new_releases_reads_further_back() {
        // The read was marked as on its way and never sent, which kept `j`
        // from asking for it too.
        let mut looped = Looped::signed_in(releases(true), Section::Releases).await;
        looped.carry_out(Action::SessionReady).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Spring"), "{drawn}");
        assert!(!drawn.contains("Old one"), "{drawn}");
        half_page_down(&mut looped).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Old one"), "{drawn}");
    }

    #[test]
    fn the_status_line_says_how_many_releases_since_when_and_what_could_not_be_read() {
        let today = jiff::civil::date(2026, 12, 8);
        let release = |n: usize| crate::library::Release {
            album: crate::library::Album {
                id: format!("r{n}"),
                title: "A".into(),
                artist: "Nina".into(),
                artists: Vec::new(),
                year: None,
                cover: None,
                track_count: 1,
                explicit: false,
                released: None,
                added: None,
            },
            day: today,
            kind: "Album",
        };
        // The first artist brought out `listed` and has older ones or not;
        // the last `failed` could not be read.
        let mut keymap = crate::shell::keymap::Keymap::default();
        let said = |keymap: &_, listed: usize, artists: usize, failed: usize, older: bool| {
            let heard = (0..artists).map(|n| crate::library::Heard {
                artist: crate::library::Artist {
                    id: format!("a{n}"),
                    name: format!("Artist {n}"),
                    picture: None,
                    added: None,
                },
                releases: (0..if n == 0 { listed } else { 0 }).map(release).collect(),
                older: older && n == 0,
                trouble: (n >= artists - failed).then(|| "rate limited".into()),
            });
            let mut read = crate::library::Releases::default();
            read.take(heard.collect(), 6, today);
            crate::shell::releases_said(&read, keymap)
        };
        assert_eq!(
            said(&keymap, 0, 2, 0, false),
            "nothing from the artists you follow since 8 Jun 2026"
        );
        assert_eq!(said(&keymap, 1, 2, 0, false), "1 release since 8 Jun 2026");
        assert_eq!(
            said(&keymap, 2, 3, 1, true),
            "2 releases since 8 Jun 2026: j past the last reads further back; \
             1 of 3 artists could not be read: rate limited"
        );
        assert_eq!(
            said(&keymap, 0, 2, 2, false),
            "the new releases could not be read: rate limited"
        );
        assert_eq!(
            said(&keymap, 0, 0, 0, false),
            "follow artists to see their new releases here"
        );
        let binds = [("down".to_string(), ";".to_string())].into();
        keymap = crate::shell::keymap::Keymap::from_config(&binds).0;
        assert!(said(&keymap, 2, 2, 0, true).ends_with(": ; past the last reads further back"));
    }

    #[tokio::test(start_paused = true)]
    async fn new_releases_say_when_no_artist_is_followed_and_are_not_listed_where_the_service_has_none(
    ) {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(releases(false), Section::Releases).await;
        let asked = looped.app.read_releases(6, None).expect("asked");
        looped.carry_out(asked).await;
        assert_eq!(
            looped.app.status.as_deref(),
            Some("follow artists to see their new releases here")
        );

        let mut looped = Looped::signed_in(releases(true), Section::Music).await;
        let session = looped.app.session.clone().expect("in");
        looped
            .app
            .update(Action::SessionOpened(std::sync::Arc::clone(&session)));
        let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        let go = |looped: &mut Looped, c| {
            let action = looped.app.on_key(key(c));
            action.and_then(|a| looped.app.update(a))
        };
        let today = jiff::ZonedDateTime::now().date();
        let answer = |asked, read| Action::ReleasesLoaded {
            from: std::sync::Arc::clone(&session),
            asked,
            months: 6,
            today,
            read,
        };
        // Gone to twice before the answer: read once.
        let asked = go(&mut looped, '7');
        assert!(
            matches!(
                asked,
                Some(Action::LoadReleases {
                    months: 6,
                    of: None,
                    asked: 1
                })
            ),
            "{asked:?}"
        );
        go(&mut looped, '6');
        assert!(go(&mut looped, '7').is_none());
        // A reading that fails is read again as New releases is gone to.
        looped.app.update(answer(1, Err("offline".into())));
        assert_eq!(looped.app.status.as_deref(), Some("offline"));
        go(&mut looped, '6');
        let again = go(&mut looped, '7');
        assert!(
            matches!(again, Some(Action::LoadReleases { asked: 2, .. })),
            "{again:?}"
        );
        // An artist followed while it is under way: New releases reads
        // again at once, and its answer, without them, is not taken.
        let again = looped.app.update(Action::FollowChanged {
            what: crate::catalogue::Favourable::Artist("ada".into()),
            name: "Ada".into(),
            following: true,
        });
        looped.app.update(answer(2, Ok(Vec::new())));
        assert!(!looped.app.releases.read());
        assert!(
            matches!(again, Some(Action::LoadReleases { asked: 3, .. })),
            "{again:?}"
        );
        // Late again, it is not the one awaited now either.
        looped.app.update(answer(2, Ok(Vec::new())));
        assert!(!looped.app.releases.read());
        assert!(looped.app.releases_waiting);

        // A service that answers with records older than it was asked
        // for, and one announced for next month: down past the last row
        // lists the older ones from what was read, asking nothing; the one
        // to come is not listed.
        let day = |days: i64| today.saturating_add(jiff::Span::new().days(days));
        let record = |id: &str, on| crate::library::Release {
            album: crate::library::Album {
                id: id.into(),
                title: id.into(),
                artist: "Nina".into(),
                artists: Vec::new(),
                year: None,
                cover: None,
                track_count: 1,
                explicit: false,
                released: None,
                added: None,
            },
            day: on,
            kind: "Album",
        };
        let nina = crate::library::Heard {
            artist: crate::library::Artist {
                id: "nina".into(),
                name: "Nina".into(),
                picture: None,
                added: None,
            },
            releases: vec![record("Soon", day(30)), record("Older", day(-400))],
            older: false,
            trouble: None,
        };
        looped.app.update(answer(3, Ok(vec![nina])));
        let said = format!(
            "nothing from the artists you follow since {}: j past the last reads further back",
            months_back(6)
        );
        assert_eq!(looped.app.status.as_deref(), Some(said.as_str()));
        assert!(go(&mut looped, 'j').is_none());
        assert!(go(&mut looped, 'j').is_none());
        let said = format!("1 release since {}", months_back(18));
        assert_eq!(looped.app.status.as_deref(), Some(said.as_str()));
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Older"), "{drawn}");
        assert!(!drawn.contains("Soon"), "{drawn}");
        assert_eq!(looped.app.releases_asked, 3, "nothing asked");

        // A reading further back that fails is asked again from the last
        // row.
        let mut looped = Looped::signed_in(releases(true), Section::Releases).await;
        let asked = looped.app.read_releases(6, None).expect("asked");
        looped.carry_out(asked).await;
        // Drawn, so both cards are on the one row.
        self::screen(&mut looped);
        let further = go(&mut looped, 'j');
        let Some(Action::LoadReleases { asked, .. }) = further else {
            panic!("{further:?}");
        };
        let session = looped.app.session.clone().expect("in");
        looped.app.update(Action::ReleasesLoaded {
            from: session,
            asked,
            months: 12,
            today,
            read: Err("offline".into()),
        });
        let again = go(&mut looped, 'j');
        assert!(
            matches!(again, Some(Action::LoadReleases { months: 12, .. })),
            "{again:?}"
        );

        // A reading in which every artist failed is read again whole as
        // the entry is gone to, and the artists failing are then that
        // reading's alone.
        let mut looped = Looped::signed_in(releases(true), Section::Music).await;
        let session = looped.app.session.clone().expect("in");
        looped
            .app
            .update(Action::SessionOpened(std::sync::Arc::clone(&session)));
        let answer = |asked, read| Action::ReleasesLoaded {
            from: std::sync::Arc::clone(&session),
            asked,
            months: 6,
            today,
            read,
        };
        let heard = |id: &str, releases, trouble: Option<&str>| crate::library::Heard {
            artist: crate::library::Artist {
                id: id.into(),
                name: id.into(),
                picture: None,
                added: None,
            },
            releases,
            older: false,
            trouble: trouble.map(Into::into),
        };
        assert!(go(&mut looped, '7').is_some());
        let failing = vec![
            heard("tom", vec![], Some("down")),
            heard("lea", vec![], Some("down")),
        ];
        looped.app.update(answer(1, Ok(failing)));
        assert_eq!(
            looped.app.status.as_deref(),
            Some("the new releases could not be read: down")
        );
        go(&mut looped, '6');
        let again = go(&mut looped, '7');
        assert!(
            matches!(
                again,
                Some(Action::LoadReleases {
                    asked: 2,
                    of: None,
                    ..
                })
            ),
            "{again:?}"
        );
        let fresh = vec![heard("nina", vec![record("Fresh", day(-10))], None)];
        looped.app.update(answer(2, Ok(fresh)));
        let said = format!("1 release since {}", months_back(6));
        assert_eq!(looped.app.status.as_deref(), Some(said.as_str()));

        // Another account signed in to while a reading is under way: its
        // own are read as the entry is gone to.
        go(&mut looped, '6');
        let shelf = std::sync::Arc::clone(&looped.shelf);
        let other = || crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
        looped.app.update(Action::SessionOpened(other()));
        assert!(go(&mut looped, '7').is_some());
        go(&mut looped, '6');
        looped.app.update(Action::SessionOpened(other()));
        let again = go(&mut looped, '7');
        assert!(
            matches!(again, Some(Action::LoadReleases { of: None, .. })),
            "{again:?}"
        );

        let none = crate::catalogue::Shelf {
            releases: None,
            ..releases(true)
        };
        let mut looped = Looped::signed_in(none, Section::Music).await;
        let session = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::SessionOpened(session));
        assert!(!nav(&mut looped).contains("New releases"));
    }

    #[tokio::test(start_paused = true)]
    async fn new_releases_read_once_their_entry_is_left_take_their_word_down() {
        let mut looped = Looped::signed_in(releases(true), Section::Releases).await;
        let asked = looped.app.read_releases(6, None);
        looped.send(asked);
        assert_eq!(
            looped.app.status.as_deref(),
            Some("reading what the artists you follow brought out…")
        );
        // What was read is told of on the entry alone.
        looped.press('1').await;
        assert!(looped.app.releases.read());
        assert_eq!(looped.app.status, None);
    }

    /// An account of three playlists, two albums and two artists, on a
    /// service that pins, with `pins` pinned in that order.
    fn pinned(pins: &[(music::PinTargetKind, &str)]) -> crate::catalogue::Shelf {
        let id = |id: &str| music::ItemId::provider(id);
        let playlist = |pid: &str, name: &str| music::Playlist {
            id: id(pid),
            name: name.into(),
            ..Default::default()
        };
        let album = |aid: &str, name: &str| music::Album {
            id: id(aid),
            name: name.into(),
            ..Default::default()
        };
        let artist = |aid: &str, name: &str| music::SavedArtist {
            id: id(aid),
            name: name.into(),
            ..Default::default()
        };
        let pin = |&(kind, pid): &(music::PinTargetKind, &str)| music::PinTarget {
            id: id(pid),
            name: pid.into(),
            subtitle: String::new(),
            cover: None,
            kind,
            pinned: true,
        };
        crate::catalogue::Shelf {
            playlists: vec![
                playlist("pa", "Mix A"),
                playlist("pb", "Mix B"),
                playlist("pc", "Mix C"),
            ],
            saved_albums: Some(vec![album("al1", "Alpha"), album("al2", "Beta")].into()),
            saved_artists: vec![artist("ar1", "Nina"), artist("ar2", "Omar")].into(),
            saved_tracks: Some(Vec::new()),
            pins: Some(pins.iter().map(pin).collect::<Vec<_>>().into()),
            ..Default::default()
        }
    }

    /// How often the pins were read.
    fn pins_read(looped: &Looped) -> usize {
        let listed = looped.shelf.listed.lock().expect("listed");
        listed.iter().filter(|l| *l == "the pins").count()
    }

    #[tokio::test(start_paused = true)]
    async fn what_is_pinned_comes_first_in_its_list_marked_and_bang_pins_or_unpins_the_one_lit() {
        use music::PinTargetKind as Kind;
        let _plain = crate::shell::icons::Fixed::at(false);
        let pins = [
            (Kind::Playlist, "pc"),
            (Kind::Album, "al2"),
            (Kind::Artist, "ar2"),
        ];
        let mut looped = Looped::signed_in(pinned(&pins), Section::Playlists).await;
        assert_eq!(pins_read(&looped), 1);
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("↥ Mix C"), "{drawn}");
        assert!(drawn.find("Mix C") < drawn.find("Mix A"), "{drawn}");
        assert_eq!(drawn.matches('↥').count(), 1, "{drawn}");
        // The pins came after the playlists: the selection stayed on the
        // card it was on, which they moved.
        let lit = |looped: &Looped| looped.app.selected_card().map(|c| c.title);
        assert_eq!(lit(&looped).as_deref(), Some("Mix A"));

        // On the card pinned, ! takes its pin off, and the pins are read
        // again.
        looped.press('h').await;
        looped.press('!').await;
        let edits = |looped: &Looped| looped.shelf.edits.lock().expect("edits").clone();
        assert_eq!(edits(&looped), ["unpin Playlist pc"]);
        assert_eq!(looped.app.status.as_deref(), Some("Mix C unpinned"));
        assert_eq!(pins_read(&looped), 2);
        // The status line names the card, and is above the grid.
        looped.app.status = None;
        let drawn = self::screen(&mut looped);
        assert!(!drawn.contains('↥'), "{drawn}");
        assert!(drawn.find("Mix A") < drawn.find("Mix C"), "{drawn}");
        assert_eq!(lit(&looped).as_deref(), Some("Mix C"));

        // Mix B pinned goes first, and the selection with it.
        looped.press('h').await;
        assert_eq!(lit(&looped).as_deref(), Some("Mix B"));
        looped.press('!').await;
        assert_eq!(edits(&looped), ["unpin Playlist pc", "pin Playlist pb"]);
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("Mix B pinned to the top of the library"));
        looped.app.status = None;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("↥ Mix B"), "{drawn}");
        assert!(drawn.find("Mix B") < drawn.find("Mix A"), "{drawn}");
        assert_eq!(lit(&looped).as_deref(), Some("Mix B"));

        // The albums, as covers and as a list, and the artists.
        looped.press('4').await;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("↥ Beta"), "{drawn}");
        assert!(drawn.find("Beta") < drawn.find("Alpha"), "{drawn}");
        looped.app.state.cards = crate::state::CardLayout::List;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("TITLE"), "{drawn}");
        assert!(drawn.contains("↥ Beta"), "{drawn}");
        assert!(drawn.find("Beta") < drawn.find("Alpha"), "{drawn}");
        // Its grid too stayed on the card it was on.
        assert_eq!(lit(&looped).as_deref(), Some("Alpha"));
        looped.press('6').await;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("↥ Omar"), "{drawn}");
        assert!(drawn.find("Omar") < drawn.find("Nina"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn u_on_a_list_shows_what_was_saved_followed_and_pinned_elsewhere_since_the_sign_in() {
        use music::PinTargetKind as Kind;
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(pinned(&[]), Section::Albums).await;
        // On another device, an album saved, an artist followed, and both
        // pinned.
        let id = |id: &str| music::ItemId::provider(id);
        let pin = |kind, pid| music::PinTarget {
            id: id(pid),
            name: pid.into(),
            subtitle: String::new(),
            cover: None,
            kind,
            pinned: true,
        };
        let album = music::Album {
            id: id("al3"),
            name: "Gamma".into(),
            ..Default::default()
        };
        let artist = music::SavedArtist {
            id: id("ar3"),
            name: "Pia".into(),
            ..Default::default()
        };
        let shelf = std::sync::Arc::clone(&looped.shelf);
        let albums = shelf.saved_albums.as_ref().expect("albums");
        albums.lock().expect("albums").push(album);
        shelf.saved_artists.lock().expect("artists").push(artist);
        let pins = shelf.pins.as_ref().expect("pins");
        let both = [pin(Kind::Album, "al3"), pin(Kind::Artist, "ar3")];
        pins.lock().expect("pins").extend(both);

        for (section, names) in [
            (Section::Albums, ["Alpha", "Beta", "Gamma"]),
            (Section::Profiles, ["Nina", "Omar", "Pia"]),
        ] {
            looped.carry_out(Action::GoToSection(section)).await;
            key(&mut looped, KeyCode::Char('u')).await;
            assert_eq!(looped.hearts(&names), names.map(|n| hearted(n, true)));
            let drawn = screen(&mut looped);
            let first = format!("↥ {}", names[2]);
            assert!(drawn.contains(&first), "{drawn}");
            assert!(drawn.find(names[2]) < drawn.find(names[0]), "{drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_pin_turned_away_or_not_yet_listed_is_said_and_a_refused_sign_in_signs_out() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut shelf = pinned(&[]);
        let playlist = |id: &str, name: &str| music::Playlist {
            id: music::ItemId::provider(id),
            name: name.into(),
            ..Default::default()
        };
        shelf.playlists = vec![
            playlist("outside", "Elsewhere"),
            playlist("full", "Crowded"),
            playlist("late", "Slow"),
            playlist("accepted", "Quiet"),
            playlist("refused", "Locked"),
        ];
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let said = |looped: &Looped| looped.app.status.clone().unwrap_or_default();

        // Turned away: not pinned, and nothing read again.
        looped.press('!').await;
        let outside = "Elsewhere is not pinned: the service pins only what is in the library";
        assert_eq!(said(&looped), outside);
        looped.app.playlist_grid.selected = 1;
        looped.press('!').await;
        let full = "Crowded is not pinned: the service holds no more, unpin one first";
        assert_eq!(said(&looped), full);
        assert_eq!(pins_read(&looped), 1);
        assert!(looped.app.pins.listed().is_empty(), "{:?}", looped.app.pins);

        // Taken, but not in the pins read again after.
        looped.app.playlist_grid.selected = 2;
        looped.press('!').await;
        let late = "Slow: the service took it, but its pins do not show it yet";
        assert_eq!(said(&looped), late);
        assert_eq!(pins_read(&looped), 2);
        assert!(looped.app.pins.listed().is_empty(), "{:?}", looped.app.pins);

        // Taken with its listing left alone: pinned here as the service
        // said, and first.
        looped.app.playlist_grid.selected = 3;
        looped.press('!').await;
        assert_eq!(said(&looped), "Quiet pinned to the top of the library");
        assert_eq!(pins_read(&looped), 2);
        let quiet = crate::catalogue::Favourable::Playlist("accepted".into());
        assert_eq!(looped.app.pins.listed(), [quiet]);
        looped.app.status = None;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("↥ Quiet"), "{drawn}");
        assert!(drawn.find("Quiet") < drawn.find("Elsewhere"), "{drawn}");

        // A sign-in refused signs out.
        looped.app.playlist_grid.selected = 4;
        let lit = looped.app.selected_card().map(|c| c.title);
        assert_eq!(lit.as_deref(), Some("Locked"));
        looped.press('!').await;
        assert!(looped.app.session.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn pins_of_another_session_are_dropped_and_a_service_without_any_says_so() {
        use crate::catalogue::Favourable;
        use crate::shell::PinsRead;
        let mut looped = Looped::signed_in(pinned(&[]), Section::Playlists).await;
        let current = looped.app.session.clone().expect("signed in");
        let other = crate::catalogue::Session::sample_with(pinned(&[]).into());
        let pin = || crate::shell::Pinning {
            what: Favourable::Playlist("pa".into()),
            name: "Mix A".into(),
            pinned: true,
        };
        let mix_a = vec![Favourable::Playlist("pa".into())];
        let read = |asked| PinsRead {
            pins: mix_a.clone(),
            asked,
        };
        let from = std::sync::Arc::clone(&other);
        let loaded = Action::PinsLoaded {
            from,
            read: read(other.ask()),
        };
        assert!(looped.app.update(loaded).is_none());
        let late = Action::Pinned {
            from: std::sync::Arc::clone(&other),
            pinning: pin(),
            answer: Ok(music::PinOutcome::Updated),
            read: Some(read(other.ask())),
        };
        assert!(looped.app.update(late).is_none());
        assert!(looped.app.pins.listed().is_empty(), "{:?}", looped.app.pins);
        assert_eq!(looped.app.status, None);

        // The session's own; one asked for before the last read says
        // nothing; another account's starts with none.
        let from = std::sync::Arc::clone(&current);
        looped.app.update(Action::PinsLoaded {
            from,
            read: read(current.ask()),
        });
        assert_eq!(looped.app.pins.listed(), mix_a);
        let from = std::sync::Arc::clone(&current);
        let older = PinsRead {
            pins: Vec::new(),
            asked: 0,
        };
        looped.app.update(Action::PinsLoaded { from, read: older });
        assert_eq!(looped.app.pins.listed(), mix_a);
        looped.app.update(Action::SessionOpened(other));
        assert!(looped.app.pins.listed().is_empty(), "{:?}", looped.app.pins);

        // A failure is said.
        let from = looped.app.session.clone().expect("signed in");
        let answer = Err("the service is down".to_string());
        let pinning = pin();
        let failed = Action::Pinned {
            from,
            pinning,
            answer,
            read: None,
        };
        looped.app.update(failed);
        let said = looped.app.status.clone().unwrap_or_default();
        assert!(said.contains("the service is down"), "{said}");
        assert!(looped.app.pins.listed().is_empty(), "{:?}", looped.app.pins);

        // Taken without the service listing it: a pin goes first among
        // the others, and one taken off leaves the rest in their order.
        let (a, b, c) = (
            Favourable::Playlist("pa".into()),
            Favourable::Playlist("pb".into()),
            Favourable::Playlist("pc".into()),
        );
        looped.app.pins.kept = Some(vec![a.clone(), b.clone()]);
        let accepted = |looped: &mut Looped, what: &Favourable, pinned| {
            let from = looped.app.session.clone().expect("signed in");
            let (what, name) = (what.clone(), "Mix".to_string());
            let pinning = crate::shell::Pinning { what, name, pinned };
            let answer = Ok(music::PinOutcome::Accepted);
            looped.app.update(Action::Pinned {
                from,
                pinning,
                answer,
                read: None,
            });
        };
        accepted(&mut looped, &c, true);
        assert_eq!(looped.app.pins.listed(), [c.clone(), a.clone(), b.clone()]);
        accepted(&mut looped, &a, false);
        assert_eq!(looped.app.pins.listed(), [c, b]);

        // A service that pins nothing says so, and sends nothing.
        let shelf = crate::catalogue::Shelf {
            pins: None,
            ..pinned(&[])
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let bang = KeyEvent::new(KeyCode::Char('!'), KeyModifiers::NONE);
        assert!(looped.app.on_key(bang).is_none());
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some(crate::catalogue::NO_PINS));
        assert!(looped.shelf.edits.lock().expect("edits").is_empty());
    }

    /// An account that keeps one of everything, each named after `who`.
    fn account(who: &str) -> crate::catalogue::Shelf {
        let id = || music::ItemId::provider(who);
        let name = |what: &str| format!("{who}'s {what}");
        let album = music::Album {
            id: id(),
            name: name("album"),
            ..Default::default()
        };
        let artist = music::SavedArtist {
            id: id(),
            name: name("artist"),
            ..Default::default()
        };
        crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: id(),
                name: name("mix"),
                ..Default::default()
            }],
            saved_tracks: Some(vec![music::Track {
                id: Some(who.into()),
                name: name("song"),
                ..Default::default()
            }]),
            saved_albums: Some(vec![album.clone()].into()),
            saved_artists: vec![artist].into(),
            feed: vec![music::GenreSection {
                title: name("picks"),
                items: vec![music::GenreItem::Album(album)],
                more: None,
            }],
            genres: vec![music::Genre {
                id: id(),
                name: name("genre"),
                cover: None,
            }],
            ..Default::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn lists_read_late_for_an_account_since_left_do_not_replace_the_ones_of_the_next() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(account("Lena"), Section::Music).await;
        looped
            .answered_late(account("Milo"), Action::LoadFavourites)
            .await;
        let sections = [
            (Section::Music, "picks"),
            (Section::Tracks, "song"),
            (Section::Playlists, "mix"),
            (Section::Albums, "album"),
            (Section::Profiles, "artist"),
        ];
        let shown = sections.map(|(section, what)| {
            looped.app.sidebar.select(section);
            let drawn = screen(&mut looped);
            let shows = |who: &str| drawn.contains(&format!("{who}'s {what}"));
            (what, shows("Lena"), shows("Milo"))
        });
        assert_eq!(shown, sections.map(|(_, what)| (what, true, false)));
        let artist = "Lena's artist";
        assert_eq!(looped.hearts(&[artist]), [hearted(artist, true)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_missing_is_read_alone_as_its_section_is_gone_to() {
        let mut looped = Looped::signed_in(account("Lena"), Section::Music).await;
        let session = looped.app.session.take();
        looped.app = App {
            session,
            ..App::default()
        };
        let sections = [
            (Section::Tracks, "song"),
            (Section::Playlists, "mix"),
            (Section::Albums, "album"),
            (Section::Profiles, "artist"),
        ];
        for (gone_to, (section, what)) in (1..).zip(sections) {
            looped.carry_out(Action::GoToSection(section)).await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains(&format!("Lena's {what}")), "{drawn}");
            let app = &looped.app;
            let lists = [
                app.tracks.len(),
                app.playlists.len(),
                app.albums.len(),
                app.artists.len(),
            ];
            assert_eq!(lists.into_iter().sum::<usize>(), gone_to, "{what}");
        }
        assert!(looped.app.home.rows.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn going_to_albums_that_are_none_or_were_refused_reads_no_song_again() {
        let songs = || {
            Some(vec![music::Track {
                name: "One".into(),
                ..Default::default()
            }])
        };
        let none = crate::catalogue::Shelf {
            saved_tracks: songs(),
            all_tracks: songs(),
            ..Default::default()
        };
        let refused = crate::catalogue::Shelf {
            saved_tracks: songs(),
            saved_albums: None,
            ..Default::default()
        };
        for shelf in [none, refused] {
            let mut looped = Looped::signed_in(shelf, Section::Music).await;
            let listed = |looped: &Looped| looped.shelf.listed.lock().expect("listed").clone();
            let at_sign_in = listed(&looped);
            for section in [Section::Albums, Section::Music, Section::Albums] {
                looped.carry_out(Action::GoToSection(section)).await;
            }
            assert_eq!(listed(&looped), at_sign_in);
        }
    }

    /// Lena's song under the cursor, with a Last.fm that keeps favourites
    /// linked, and the config naming it for them or not.
    async fn sharing_favourites(named: bool) -> (Looped, std::sync::Arc<Loved>) {
        let mut looped = Looped::signed_in(account("Lena"), Section::Tracks).await;
        looped.app.tracks[0].artist = "Lena".into();
        let loved = std::sync::Arc::new(Loved::default());
        looped.app.scrobblers = vec![crate::scrobble::Linked {
            service: loved.clone(),
            account: scrobbling::Account::default(),
            enabled: true,
        }];
        if named {
            let shared = &mut looped.app.config.scrobble.favourites;
            shared.insert(crate::config::LovedTracks::Lastfm);
        }
        (looped, loved)
    }

    /// A Last.fm that keeps the favourites it is told of.
    #[derive(Default)]
    struct Loved(std::sync::Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl scrobbling::Service for Loved {
        fn id(&self) -> &'static str {
            "lastfm"
        }

        fn link(&self) -> scrobbling::Link {
            scrobbling::Link::Token
        }

        async fn connect(&self, _: scrobbling::Secret) -> anyhow::Result<scrobbling::Account> {
            Ok(scrobbling::Account::default())
        }

        async fn now_playing(
            &self,
            _: &scrobbling::Account,
            _: &scrobbling::Play,
            _: std::time::Duration,
        ) -> anyhow::Result<()> {
            Ok(())
        }

        async fn scrobble(
            &self,
            _: &scrobbling::Account,
            _: &[scrobbling::Play],
        ) -> anyhow::Result<()> {
            Ok(())
        }

        fn favorites(&self) -> bool {
            true
        }

        async fn favorite(
            &self,
            _: &scrobbling::Account,
            play: &scrobbling::Play,
            saved: bool,
        ) -> anyhow::Result<()> {
            let told = format!("{} by {}: {saved}", play.title, play.artist);
            self.0.lock().expect("loved").push(told);
            Ok(())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_on_a_track_shares_it_with_the_scrobblers_the_config_names_for_favourites() {
        for named in [true, false] {
            let (mut looped, loved) = sharing_favourites(named).await;
            let was = looped.app.favourites.tracks.len();
            let mut wanted = Vec::new();
            for favourite in [was == 0, was != 0] {
                looped.press('A').await;
                super::send_scrobbles(&mut looped.app, &looped.out.action_tx);
                looped.carry_out(Action::Tick).await;
                if named {
                    wanted.push(format!("Lena's song by Lena: {favourite}"));
                }
                assert_eq!(*loved.0.lock().expect("loved"), wanted, "named: {named}");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_favourite_changed_as_the_app_quits_is_shared_on_the_way_out() {
        let (mut looped, loved) = sharing_favourites(true).await;
        looped.press('A').await;
        super::shut_down(&mut looped.app, || ()).await;
        assert_eq!(loved.0.lock().expect("loved").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_favourite_with_no_artist_or_changed_on_an_account_since_left_is_not_shared() {
        let (mut looped, loved) = sharing_favourites(true).await;
        looped
            .answered_late(account("Milo"), Action::ToggleFavourite)
            .await;
        looped.app.tracks[0].artist = " ".into();
        looped.press('A').await;
        super::shut_down(&mut looped.app, || ()).await;
        assert!(loved.0.lock().expect("loved").is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_favourite_changed_on_an_account_since_left_leaves_the_hearts_of_the_next_one() {
        // Two accounts of one service know an album by the same id.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(account("Lena"), Section::Albums).await;
        let (album, song) = ("Lena's album", "Lena's song");
        let mut after = Vec::new();
        for (section, change, name) in [
            (Section::Albums, Action::ToggleFollow, album),
            (Section::Tracks, Action::ToggleFavourite, song),
        ] {
            looped.app.sidebar.select(section);
            looped.answered_late(account("Milo"), change).await;
            after.push((looped.hearts(&[name]), looped.app.status.take()));
        }
        let untouched = |name| (vec![hearted(name, true)], None);
        assert_eq!(after, [untouched(album), untouched(song)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_or_explore_page_of_a_service_since_left_is_not_drawn_on_the_next() {
        let mut looped = Looped::signed_in(account("Lena"), Section::Music).await;
        looped
            .answered_late(account("Milo"), Action::LoadHome)
            .await;
        let home = screen(&mut looped);
        assert!(home.contains("Lena's picks"), "{home}");
        assert!(!home.contains("Milo's picks"), "{home}");
        // Explore is only read while it holds nothing: filled with another
        // service's page, it is never asked of this one.
        looped
            .answered_late(account("Milo"), Action::LoadExplore)
            .await;
        looped.press('2').await;
        let explore = screen(&mut looped);
        assert!(explore.contains("Lena's genre"), "{explore}");
        assert!(!explore.contains("Milo's genre"), "{explore}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_or_explore_page_that_fails_says_why_and_is_read_again_on_the_way_back() {
        let shelf = crate::catalogue::Shelf {
            feed: vec![shelf_of("down", &[], None)],
            genres: vec![music::Genre {
                id: music::ItemId::provider("down"),
                name: "down".into(),
                cover: None,
            }],
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        let says = |looped: &mut Looped, wanted: [&str; 3]| {
            let drawn = screen(looped);
            assert!(wanted.iter().all(|said| drawn.contains(said)), "{drawn}");
            assert!(!drawn.contains("Loading"), "{drawn}");
        };
        let home = [
            "Could not load the home page:",
            "the home page is down",
            "u tries again.",
        ];
        says(&mut looped, home);
        looped.press('2').await;
        let explore = [
            "Could not load Explore:",
            "the genres are down",
            "u tries again.",
        ];
        says(&mut looped, explore);
        let back = Action::GoToSection(Section::Music);
        let asked = looped.app.update(back).expect("read again");
        assert!(screen(&mut looped).contains("Loading"));
        looped.carry_out(asked).await;
        says(&mut looped, home);
    }

    #[tokio::test(start_paused = true)]
    async fn an_album_pinned_from_its_page_stays_lit_in_the_grid_behind() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut shelf = pinned(&[]);
        let track = music::Track {
            name: "Opening".into(),
            ..Default::default()
        };
        shelf.tracks.insert("al2".into(), vec![track]);
        let mut looped = Looped::signed_in(shelf, Section::Albums).await;
        let lit = |looped: &Looped| looped.app.selected_card().map(|c| c.title);
        looped.press('l').await;
        assert_eq!(lit(&looped).as_deref(), Some("Beta"));
        looped.press_code(KeyCode::Enter).await;
        assert!(self::screen(&mut looped).contains("Opening"));

        looped.press('!').await;
        assert_eq!(looped.edits(), ["pin Album al2"]);
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("Beta pinned to the top of the library"));
        looped.press_code(KeyCode::Esc).await;
        looped.app.status = None;
        let drawn = self::screen(&mut looped);
        assert!(drawn.find("Beta") < drawn.find("Alpha"), "{drawn}");
        assert_eq!(lit(&looped).as_deref(), Some("Beta"));
    }

    #[tokio::test(start_paused = true)]
    async fn the_page_of_the_card_the_cursor_rests_on_is_read_ahead_and_opens_from_that_read() {
        let mut shelf = pinned(&[]);
        let track = |name: &str| music::Track {
            name: name.into(),
            ..Default::default()
        };
        shelf.tracks.insert("al1".into(), vec![track("Prelude")]);
        shelf.tracks.insert("al2".into(), vec![track("Opening")]);
        shelf.tracks.insert("ar1".into(), vec![track("Hit")]);
        let mut looped = Looped::signed_in(shelf, Section::Albums).await;
        let read = |looped: &Looped| looped.shelf.read.lock().expect("read").clone();
        // Passed over on the way to the next card: not read.
        looped.carry_out(Action::Tick).await;
        looped.press('l').await;
        // Rested on: read, and once, however long or often.
        rested(&mut looped).await;
        assert_eq!(read(&looped), ["album al2"]);
        rested(&mut looped).await;
        looped.press('h').await;
        looped.carry_out(Action::Tick).await;
        looped.press('l').await;
        rested(&mut looped).await;
        assert_eq!(read(&looped), ["album al2"]);
        looped.press_code(KeyCode::Enter).await;
        let drawn = self::screen(&mut looped);
        assert!(
            drawn.contains("Beta") && drawn.contains("Opening"),
            "{drawn}"
        );
        assert_eq!(read(&looped), ["album al2"], "opened from what was read");
        // Back on its card, and opened again, it is not read again.
        looped.press_code(KeyCode::Esc).await;
        rested(&mut looped).await;
        looped.press_code(KeyCode::Enter).await;
        assert!(self::screen(&mut looped).contains("Opening"));
        assert_eq!(read(&looped), ["album al2"]);
        // An artist's page too.
        looped.press('6').await;
        rested(&mut looped).await;
        looped.press_code(KeyCode::Enter).await;
        assert!(self::screen(&mut looped).contains("Hit"));
        assert_eq!(read(&looped)[1..], ["artist ar1"]);
    }

    /// A rest on the card under the cursor, as long as reading it ahead
    /// takes.
    async fn rested(looped: &mut Looped) {
        looped.carry_out(Action::Tick).await;
        tokio::time::sleep(std::time::Duration::from_millis(180)).await;
        looped.carry_out(Action::Tick).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_card_is_not_read_ahead_where_its_page_is_dear_or_long_or_in_a_folder_of_files() {
        let mut shelf = pinned(&[]);
        shelf.dear = vec![music::MediaKind::Artist];
        shelf.playlists[1].track_count = 501;
        shelf.playlists[2].track_count = 500;
        let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
        let read = |looped: &Looped| looped.shelf.read.lock().expect("read").clone();
        let lit = |looped: &Looped| looped.app.selected_card().map(|c| c.title);
        assert_eq!(lit(&looped).as_deref(), Some("Nina"));
        rested(&mut looped).await;
        looped.press('3').await;
        looped.press('l').await;
        assert_eq!(lit(&looped).as_deref(), Some("Mix B"));
        rested(&mut looped).await;
        assert!(read(&looped).is_empty(), "{:?}", read(&looped));
        looped.press('l').await;
        rested(&mut looped).await;
        assert_eq!(read(&looped), ["playlist pc"]);

        // What counts is the service signed in to, not the one configured.
        let files = crate::catalogue::Shelf {
            files: true,
            ..pinned(&[])
        };
        let mut each = Vec::new();
        for (shelf, picked) in [
            (files, crate::config::ProviderKind::Spotify),
            (pinned(&[]), crate::config::ProviderKind::Local),
        ] {
            let mut looped = Looped::signed_in(shelf, Section::Albums).await;
            looped.app.config.provider.kind = picked;
            rested(&mut looped).await;
            each.push(read(&looped));
        }
        assert_eq!(each, [vec![], vec!["album al1".to_owned()]]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_card_rested_on_while_another_page_is_read_ahead_is_read_once_that_read_ends() {
        let mut looped = Looped::signed_in(pinned(&[]), Section::Albums).await;
        let read = |looped: &Looped| looped.shelf.read.lock().expect("read").clone();
        let (t, dwell) = (
            tokio::time::Instant::now(),
            std::time::Duration::from_millis(180),
        );
        assert!(looped.app.look_ahead(t).is_none());
        let alpha = looped.app.look_ahead(t + dwell);
        assert!(matches!(alpha, Some(Action::ReadAhead(_))), "{alpha:?}");
        looped.press('l').await;
        assert!(looped.app.look_ahead(t + dwell).is_none());
        assert!(
            looped.app.look_ahead(t + dwell * 2).is_none(),
            "Alpha is read"
        );
        looped.carry_out(Action::ReadAheadDone).await;
        assert_eq!(read(&looped), ["album al2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_artists_page_opened_is_followed_by_the_singles_their_service_pages() {
        use music::ReleaseType::{Ep, Single};
        let record = |name: &str, release_type, date: &str| music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            release_type,
            release_date: music::ReleaseDate::parse(date),
            ..Default::default()
        };
        let mut shelf = pinned(&[]);
        shelf.tracks.insert("ar1".into(), Vec::new());
        let overview = vec![record("Old EP", Ep, "1990-01-01")];
        shelf.overviews.insert("ar1".into(), overview);
        let page = vec![record("Solo", Single, "2025-01-01")];
        shelf.singles.insert("ar1".into(), vec![page]);
        let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
        looped.press_code(KeyCode::Enter).await;
        // One single leaves the cursor near the last: the read that finds
        // no page after it follows, and the EP it held back is listed.
        let page = looped.app.artist.page.as_ref().expect("the artist's page");
        let singles: Vec<_> = page.singles.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(singles, ["Solo", "Old EP"]);
        assert!(page.releases.is_none(), "read to the last page");
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        let opened = listed.iter().filter(|l| *l == "singles of ar1").count();
        assert_eq!(opened, 1, "{listed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn an_artists_biography_runs_on_in_the_header_and_b_opens_its_paragraphs_apart() {
        let mut shelf = pinned(&[]);
        shelf.tracks.insert("ar1".into(), Vec::new());
        let written = "Formed in Paris.\r\nTwo albums later, a tour.\n";
        shelf.biographies.insert("ar1".into(), written.into());
        let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
        looped.press_code(KeyCode::Enter).await;
        let drawn = screen(&mut looped);
        let running = "Formed in Paris. Two albums later, a tour.";
        assert!(drawn.contains(running), "{drawn}");

        key(&mut looped, KeyCode::Char('b')).await;
        let drawn = screen(&mut looped);
        let rows: Vec<&str> = drawn.lines().collect();
        let first = rows.iter().position(|row| row.contains("Formed in Paris."));
        let first = first.unwrap_or_else(|| panic!("no first paragraph\n{drawn}"));
        let second = rows
            .iter()
            .position(|row| row.contains("Two albums later, a tour."));
        assert_eq!(second, Some(first + 2), "a blank row between them\n{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn an_artists_page_draws_an_album_once_and_every_single() {
        use music::ReleaseType::{Album, Single};
        let record = |name: &str, release_type| music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            release_type,
            ..Default::default()
        };
        let albums = vec![
            record("Nocturne (Deluxe)", Album),
            record("Nocturne", Album),
            record("Dawn (Remix)", Single),
            record("Dawn", Single),
        ];
        let filled_in = music::ArtistCatalogue {
            albums,
            ..Default::default()
        };
        let mut shelf = pinned(&[]);
        shelf.tracks.insert("ar1".into(), Vec::new());
        shelf.discographies.insert("ar1".into(), filled_in);
        let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
        looped.press_code(KeyCode::Enter).await;
        let drawn = screen(&mut looped);
        assert_eq!(drawn.matches("Nocturne").count(), 1, "{drawn}");
        assert!(!drawn.contains("Nocturne ("), "{drawn}");
        // Down to the row of the singles, whose names are under the fold.
        key(&mut looped, KeyCode::Char('j')).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Dawn (Remix)"), "{drawn}");
        assert_eq!(drawn.matches("Dawn").count(), 2, "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_of_singles_the_service_fails_on_is_said_after_the_records_read() {
        let solo = music::Album {
            id: music::ItemId::provider("Solo"),
            name: "Solo".into(),
            release_type: music::ReleaseType::Single,
            release_date: music::ReleaseDate::parse("2025-01-01"),
            ..Default::default()
        };
        // The pages of the artist "cut" fail after the first.
        let mut shelf = pinned(&[]);
        shelf.tracks.insert("cut".into(), Vec::new());
        shelf.singles.insert("cut".into(), vec![vec![solo]]);
        let looped = Looped::signed_in(shelf, Section::Profiles).await;
        let session = looped.app.session.clone().expect("a session");
        let page = session.artist_page("cut").await.expect("a page");
        let feed = page.releases.expect("the rest of the records");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let asked = crate::shell::RequestId(7);
        let mut read = async |app: &App| {
            super::read_singles(app, asked, &feed, &tx);
            let records = match rx.recv().await {
                Some(Action::SinglesRead { request, records }) if request == asked => records,
                other => panic!("{other:?}"),
            };
            (records.more, rx.try_recv().ok())
        };
        let (more, said) = read(&looped.app).await;
        assert!(more && said.is_none(), "{said:?}");
        let (more, said) = read(&looped.app).await;
        assert!(!more);
        assert!(
            matches!(&said, Some(Action::Error(why)) if why == "no more singles: cut off"),
            "{said:?}"
        );
        // Read from a session that replaced the feed's, the failure is
        // not that session's to tell.
        let other = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        let (more, said) = read(&other).await;
        assert!(more && said.is_none(), "the singles started over: {said:?}");
        let (more, said) = read(&other).await;
        assert!(!more && said.is_none(), "{said:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_card_whose_page_is_held_read_ahead_already_is_not_asked_for_again() {
        let mut shelf = pinned(&[]);
        for page in ["al1", "al2", "pa"] {
            shelf.tracks.insert(page.into(), Vec::new());
        }
        let mut looped = Looped::signed_in(shelf, Section::Albums).await;
        let read = |looped: &Looped| looped.shelf.read.lock().expect("read").clone();
        rested(&mut looped).await;
        looped.press('l').await;
        rested(&mut looped).await;
        assert_eq!(read(&looped), ["album al1", "album al2"]);
        // Back on Alpha: asking for it again would spend the budget on a
        // read that asks the service nothing.
        looped.press('h').await;
        let (t, dwell) = (
            tokio::time::Instant::now(),
            std::time::Duration::from_millis(180),
        );
        assert!(looped.app.look_ahead(t).is_none());
        let again = looped.app.look_ahead(t + dwell);
        assert!(again.is_none(), "{again:?}");
        // A playlist's the same.
        looped.press('3').await;
        rested(&mut looped).await;
        assert_eq!(read(&looped)[2..], ["playlist pa"]);
        let t = tokio::time::Instant::now();
        looped.press('l').await;
        assert!(looped.app.look_ahead(t).is_none());
        looped.press('h').await;
        assert!(looped.app.look_ahead(t + dwell).is_none());
        let again = looped.app.look_ahead(t + dwell * 2);
        assert!(again.is_none(), "{again:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_card_saying_it_holds_over_500_tracks_is_not_read_ahead_wherever_it_shows() {
        let playlist = |id: &str, track_count| {
            music::GenreItem::Playlist(music::Playlist {
                id: music::ItemId::provider(id),
                name: id.into(),
                track_count,
                ..Default::default()
            })
        };
        let picks = music::GenreSection {
            title: "Picks".into(),
            items: vec![playlist("long", 501), playlist("short", 500)],
            more: None,
        };
        let shelf = crate::catalogue::Shelf {
            feed: vec![picks],
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.carry_out(Action::LoadHome).await;
        let read = |looped: &Looped| looped.shelf.read.lock().expect("read").clone();
        let lit = |looped: &Looped| looped.app.selected_card().map(|c| c.title);
        assert_eq!(lit(&looped).as_deref(), Some("long"));
        rested(&mut looped).await;
        looped.press('l').await;
        rested(&mut looped).await;
        assert_eq!(read(&looped), ["playlist short"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_is_read_ahead_on_the_session_of_its_card_and_on_none_once_signed_out() {
        let mut looped = Looped::signed_in(pinned(&[]), Section::Albums).await;
        let read = |looped: &Looped| looped.shelf.read.lock().expect("read").clone();
        let (t, dwell) = (
            tokio::time::Instant::now(),
            std::time::Duration::from_millis(180),
        );
        assert!(looped.app.look_ahead(t).is_none());
        assert!(looped.app.look_ahead(t + dwell).is_some(), "Alpha is read");
        looped.press('l').await;
        assert!(looped.app.look_ahead(t + dwell).is_none());
        assert!(looped.app.look_ahead(t + dwell * 2).is_none(), "Beta waits");
        let again = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::SessionOpened(again));
        looped.carry_out(Action::ReadAheadDone).await;
        assert!(read(&looped).is_empty(), "{:?}", read(&looped));
        // A card rested on as the session is refused asks for nothing.
        looped.press('h').await;
        assert!(looped.app.look_ahead(t + dwell * 3).is_none());
        looped.app.update(Action::SessionExpired);
        let signed_out = looped.app.look_ahead(t + dwell * 4);
        assert!(signed_out.is_none(), "{signed_out:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn bang_before_the_pins_are_read_reads_them_and_a_change_on_its_way_is_not_sent_again() {
        use crate::catalogue::Favourable;
        let pins = [(music::PinTargetKind::Playlist, "pc")];
        let mut looped = Looped::signed_in(pinned(&pins), Section::Playlists).await;
        let mix_c = Favourable::Playlist("pc".into());
        looped.app.pins = Default::default();
        looped.app.playlist_grid.selected = 0;

        // Whether ! pins or unpins cannot be told yet: the pins are read.
        looped.press('!').await;
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("the pins are being read: ! again once they are"));
        assert!(looped.edits().is_empty(), "{:?}", looped.edits());
        assert_eq!(pins_read(&looped), 2);
        assert_eq!(looped.app.pins.listed(), [mix_c]);

        // A change on its way is not sent twice; its answer lets ! again.
        let lit = looped.app.selected_card().map(|c| c.title);
        assert_eq!(lit.as_deref(), Some("Mix A"));
        let pinning = crate::shell::Pinning {
            what: Favourable::Playlist("pa".into()),
            name: "Mix A".into(),
            pinned: true,
        };
        looped.app.update(Action::SetPinned(pinning.clone()));
        let bang = KeyEvent::new(KeyCode::Char('!'), KeyModifiers::NONE);
        assert!(looped.app.on_key(bang).is_none());
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("Mix A: its change of pin is still on its way"));
        assert!(looped.edits().is_empty(), "{:?}", looped.edits());
        let from = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::Pinned {
            from,
            pinning,
            answer: Ok(music::PinOutcome::Accepted),
            read: None,
        });
        assert_eq!(
            looped.app.selected_card().map(|c| c.title).as_deref(),
            Some("Mix A")
        );
        looped.press('!').await;
        assert_eq!(looped.edits(), ["unpin Playlist pa"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_reading_after_a_pin_refused_signs_out_and_one_that_fails_leaves_the_pin_as_said() {
        use crate::catalogue::Error;
        let client = crate::catalogue::Session::sample_with(pinned(&[]).into());
        let pinning = || crate::shell::Pinning {
            what: crate::catalogue::Favourable::Playlist("pa".into()),
            name: "Mix A".into(),
            pinned: true,
        };
        let updated = || Ok(music::PinOutcome::Updated);
        let refused = super::pin_answered(&client, pinning(), updated(), Err(Error::Unauthorized));
        let refused = said_by(&client, refused);
        assert!(matches!(refused, Action::SessionExpired), "{refused:?}");
        // The pin itself refused, it is to be asked for again.
        let refused = super::pin_answered(&client, pinning(), Err(Error::Unauthorized), Ok(None));
        let refused = said_by(&client, refused);
        assert!(matches!(refused, Action::AskRefused), "{refused:?}");
        let down = Err(Error::Other("the service is down".into()));
        let failed = super::pin_answered(&client, pinning(), updated(), down);
        let kept = matches!(
            failed,
            Action::Pinned {
                answer: Ok(_),
                read: None,
                ..
            }
        );
        assert!(kept, "{failed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn with_both_radio_and_new_releases_listed_9_goes_to_settings() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let shelf = crate::catalogue::Shelf {
            releases: releases(true).releases,
            ..stations(true)
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        let session = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::SessionOpened(session));
        let nav = nav(&mut looped);
        assert!(
            nav.ends_with("≈ Radio 7 · ✦ New releases 8 · ⚙ Settings 9"),
            "{nav}"
        );
        looped.press('9').await;
        assert_eq!(looped.app.sidebar.section(), Section::Settings);
    }

    #[tokio::test(start_paused = true)]
    async fn radio_lists_the_stations_the_server_keeps_and_enter_plays_the_one_selected() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(stations(true), Section::Music).await;
        let session = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::SessionOpened(session));
        assert!(
            nav(&mut looped).ends_with("☺ Profiles 6 · ≈ Radio 7 · ⚙ Settings 8"),
            "{}",
            nav(&mut looped)
        );

        looped.press('7').await;
        assert_eq!(looped.app.sidebar.section(), Section::Radio);
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        assert!(listed.contains(&"the stations".to_owned()), "{listed:?}");
        let app = &mut looped.app;
        let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
        let screen = crate::shell::geometry::text(&buf);
        for shown in ["Radio", "Jazz FM", "jazz.test", "Talk", "talk.test"] {
            assert!(screen.contains(shown), "{shown}:\n{screen}");
        }

        looped.press('l').await;
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(played(&looped), ["station:http://talk.test:8000/live"]);
        // Tuned in to, it is no song played once more.
        let service = looped.app.session.as_ref().expect("signed in").slug();
        let talk = "station:http://talk.test:8000/live".into();
        assert_eq!(looped.app.plays.of(service, &talk), None);
        let kept = looped.app.queue.history().next().expect("remembered");
        assert_eq!(kept.service, None, "a station plays on any service");
        assert!(looped.bar().contains("Talk"), "{}", looped.bar());

        // Another account's stations are its own: signed in again, Radio
        // reads them afresh, as it is gone to or, open, as the session is
        // ready.
        let readings = |looped: &Looped| {
            let listed = looped.shelf.listed.lock().expect("listed").clone();
            listed.iter().filter(|l| *l == "the stations").count()
        };
        let shelf = std::sync::Arc::clone(&looped.shelf);
        let again = || crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
        looped.press('6').await;
        looped.app.update(Action::SessionOpened(again()));
        assert!(
            looped.app.update(Action::SessionReady).is_none(),
            "off Radio"
        );
        looped.press('7').await;
        assert_eq!(readings(&looped), 2);
        looped.app.update(Action::SessionOpened(again()));
        let ready = looped.app.update(Action::SessionReady);
        assert!(matches!(ready, Some(Action::LoadStations)), "{ready:?}");
        looped.carry_out(Action::LoadStations).await;
        assert_eq!(readings(&looped), 3);
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("talk.test"), "{drawn}");

        // An answer for a session since left is another account's, and
        // m or D on it would reach this one.
        let left = looped.app.session.clone().expect("signed in");
        let stations = looped.app.stations.clone();
        looped.app.update(Action::SessionOpened(again()));
        looped.app.update(Action::StationsLoaded {
            from: std::sync::Arc::clone(&left),
            stations: stations.clone(),
        });
        looped.app.update(Action::StationEdited {
            from: left,
            said: "Talk changed".into(),
            stations,
        });
        assert_eq!(looped.app.status, None);
        let drawn = self::screen(&mut looped);
        assert!(!drawn.contains("talk.test"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_that_could_not_be_read_says_why_on_its_page_and_u_reads_it_again() {
        let says = |looped: &mut Looped, section: Section, why: &str| {
            let drawn = screen(looped);
            let could_not = format!("Could not load {}:", section.label());
            for said in [&*could_not, why, "u tries again."] {
                assert!(drawn.contains(said), "{said}:\n{drawn}");
            }
        };
        let no_service = "a sample session has no service behind it";
        let refused = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            saved_albums: None,
            ..Default::default()
        };
        let mut looped = Looped::signed_in(refused, Section::Albums).await;
        says(&mut looped, Section::Albums, no_service);

        // Each on a service that answers for none.
        looped.app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        looped.app.sidebar.set_offered(&[Section::Radio]);
        for (section, why) in [
            (Section::Playlists, no_service),
            (Section::Albums, no_service),
            (Section::Profiles, no_service),
            (Section::Tracks, no_service),
            (Section::Radio, "this service keeps no radio stations"),
        ] {
            looped.carry_out(Action::GoToSection(section)).await;
            says(&mut looped, section, why);
            let pressed = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE);
            let asked = looped.app.on_key(pressed).expect("read again");
            let drawn = screen(&mut looped);
            assert!(
                drawn.contains("Loading") && !drawn.contains("Could not load"),
                "{drawn}"
            );
            looped.carry_out(asked).await;
            says(&mut looped, section, why);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_an_account_since_left_could_not_read_is_not_told_on_the_next() {
        let empty = || crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(empty(), Section::Music).await;
        let refused = crate::catalogue::Shelf {
            feed: vec![shelf_of("down", &[], None)],
            saved_tracks: None,
            saved_albums: None,
            ..empty()
        };
        looped.answered_late(refused, Action::LoadFavourites).await;
        for section in [Section::Music, Section::Albums, Section::Tracks] {
            looped.app.sidebar.select(section);
            let drawn = screen(&mut looped);
            assert!(drawn.contains("has nothing to show here yet."), "{drawn}");
        }
    }

    /// The station `id` says it plays `title`, or nothing.
    fn titled(id: &str, title: Option<&str>) -> Action {
        Action::Playback(crate::playback::PlaybackEvent::Titled {
            id: crate::domain::TrackId::from(id),
            title: title.map(Into::into),
        })
    }

    #[tokio::test(start_paused = true)]
    async fn the_words_of_the_song_a_station_names_are_asked_for_and_follow_it_from_song_to_song() {
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.carry_out(Action::LoadStations).await;
        looped.press_code(KeyCode::Enter).await;
        let jazz = "station:http://jazz.test/live";
        // By hand from here: a search carried out asks the lyrics sites.
        // The key a song's words are asked under, if they are.
        let asked = |asked: Option<Action>| match asked {
            Some(Action::LoadLyrics(key)) => Some(key),
            _ => None,
        };
        // A sheet longer than the pane, to scroll.
        let words = |key: &crate::domain::TrackId, of: &str| {
            let lines = (1..=80).map(|i| format!("{of} line {i}."));
            let lyrics = lyrics::plain(lines.collect::<Vec<_>>().join("\n"));
            let credit = Vec::new();
            let found = crate::shell::lyricsview::Found::Sheet { lyrics, credit };
            let id = key.clone();
            Action::LyricsLoaded { id, found }
        };
        // The station alone names no song to look up.
        assert!(looped.app.update(Action::ToggleLyrics).is_none());
        assert!(screen(&mut looped).contains("No lyrics found"));

        let so_what = || titled(jazz, Some("Miles Davis - So What"));
        let first = asked(looped.app.update(so_what())).expect("asked");
        assert!(screen(&mut looped).contains("Looking for the words…"));
        // By its name and its artist alone: the album is the station's
        // name, and neither the id nor a length is the song's.
        let (query, _) = looped.app.lyrics_ask(&first).expect("asked");
        let by = music::LyricsQuery {
            title: "So What".into(),
            artist: "Miles Davis".into(),
            ..Default::default()
        };
        assert_eq!(query, by);
        looped.app.update(words(&first, "So what"));
        assert!(screen(&mut looped).contains("So what line 1."));

        // The next song's words are asked for, and the last one's go...
        let naima = || titled(jazz, Some("John Coltrane - Naima"));
        let second = asked(looped.app.update(naima())).expect("asked");
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Looking for the words…"), "{drawn}");
        assert!(!drawn.contains("So what"), "{drawn}");
        // ...an answer about it still on its way included.
        looped.app.update(words(&first, "So what"));
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("So what"), "{drawn}");
        // Its own start from their top, whatever was pressed meanwhile.
        let scroll = |looped: &mut Looped| {
            for _ in 0..5 {
                let down = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
                if let Some(scroll) = looped.app.on_key(down) {
                    looped.app.update(scroll);
                }
            }
        };
        scroll(&mut looped);
        looped.app.update(words(&second, "Naima"));
        assert!(screen(&mut looped).contains("Naima line 1."));

        // A note with no artist names no song: nothing is looked up.
        let unnamed = titled(jazz, Some("Blue in Green"));
        assert!(looped.app.update(unnamed).is_none());
        let drawn = screen(&mut looped);
        assert!(drawn.contains("No lyrics found"), "{drawn}");
        assert!(!drawn.contains("Naima"), "{drawn}");

        // A song played again has its words in hand, and shows them from
        // their top however far the last one's were scrolled.
        assert!(looped.app.update(naima()).is_none());
        scroll(&mut looped);
        assert!(!screen(&mut looped).contains("Naima line 1."));
        assert!(looped.app.update(so_what()).is_none());
        assert!(screen(&mut looped).contains("So what line 1."));

        // With the pane shut nothing is asked, until it opens on the song
        // then on air.
        looped.app.update(Action::ToggleLyrics);
        let unseen = titled(jazz, Some("Bill Evans - Peace Piece"));
        assert!(looped.app.update(unseen).is_none());
        let third = asked(looped.app.update(Action::ToggleLyrics)).expect("asked");
        let (query, _) = looped.app.lyrics_ask(&third).expect("asked");
        assert_eq!(query.title, "Peace Piece");

        // The search out for a song is left to answer rather than started
        // over: a station names its song before it is heard, and both ask.
        let search = tokio::spawn(std::future::pending::<()>());
        looped.app.lyrics_task = Some((third.clone(), search.abort_handle()));
        looped.app.update(Action::ToggleLyrics);
        assert!(looped.app.update(Action::ToggleLyrics).is_none());
        // One that ended with no answer is no reason to wait.
        search.abort();
        assert!(given_up(search).await);
        looped.app.update(Action::ToggleLyrics);
        let again = asked(looped.app.update(Action::ToggleLyrics));
        assert_eq!(again.as_ref(), Some(&third));
        // Nor is the search out for another song.
        let search = tokio::spawn(std::future::pending::<()>());
        looped.app.lyrics_task = Some((third, search.abort_handle()));
        let waltz = titled(jazz, Some("Bill Evans - Waltz for Debby"));
        assert!(asked(looped.app.update(waltz)).is_some());
        search.abort();

        // Nor is it given up as the next song is looked up: its answer is
        // kept under its own name, and a station that names two notes in
        // turn faster than the slowest source answers would show neither.
        let before = tokio::spawn(std::future::pending::<()>());
        looped.app.lyrics_task = Some((first.clone(), before.abort_handle()));
        let almost_blue = titled(jazz, Some("Chet Baker - Almost Blue"));
        let fourth = asked(looped.app.update(almost_blue)).expect("asked");
        looped.send(Some(Action::LoadLyrics(fourth)));
        // Given up before it runs: it would ask the lyrics sites.
        let (_, started) = looped.app.lyrics_task.take().expect("a search");
        started.abort();
        assert!(!given_up(before).await);

        // Let go of, the station names no song, and the words of the last
        // one are not left under it.
        looped.app.update(so_what());
        assert!(screen(&mut looped).contains("So what line 1."));
        looped.press_code(KeyCode::Char(' ')).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("No lyrics found"), "{drawn}");
        assert!(!drawn.contains("So what"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_song_a_station_names_shows_in_the_bar_over_it_until_it_names_none() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.app.config.ui.notifications = true;
        let (told, presence) = std::sync::mpsc::channel();
        looped.app.presence = Some(told);
        looped.carry_out(Action::LoadStations).await;
        looped.press_code(KeyCode::Enter).await;
        // Discord and the desktop hear of each song as of a new track.
        let heard = |looped: &mut Looped| {
            looped.app.tell_presence();
            let notice = looped.app.track_to_announce().map(|n| n.title);
            let shown = presence.try_iter().map(|p| match p {
                crate::presence::Presence::On(status) => status.details,
                other => format!("{other:?}"),
            });
            (shown.collect::<Vec<_>>(), notice)
        };
        let said = |title: &str| (vec![title.to_owned()], Some(title.to_owned()));
        assert_eq!(heard(&mut looped), said("Jazz FM"));
        assert_eq!(heard(&mut looped), (vec![], None), "once");
        let jazz = "station:http://jazz.test/live";
        assert_eq!(played(&looped), [jazz]);
        // Each time it is tuned in to, it first says that it names nothing.
        looped.carry_out(titled(jazz, None)).await;
        assert_eq!(heard(&mut looped), (vec![], None), "nothing new");
        let shown = |looped: &mut Looped| {
            let bar = looped.bar();
            let words = ["Jazz FM", "So What", "Miles Davis", "Blue in Green"];
            words
                .into_iter()
                .filter(|w| bar.contains(w))
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&mut looped), ["Jazz FM"]);
        looped
            .carry_out(titled(jazz, Some("Miles Davis - So What")))
            .await;
        assert_eq!(shown(&mut looped), ["Jazz FM", "So What", "Miles Davis"]);
        assert_eq!(heard(&mut looped), said("So What"));
        // The next song is laid over the station, not over the last song.
        looped.carry_out(titled(jazz, Some("Blue in Green"))).await;
        assert_eq!(shown(&mut looped), ["Jazz FM", "Blue in Green"]);
        // Another stream's word is not this one's.
        looped
            .carry_out(titled(
                "station:http://talk.test:8000/live",
                Some("Miles Davis - So What"),
            ))
            .await;
        assert_eq!(shown(&mut looped), ["Jazz FM", "Blue in Green"]);
        looped.carry_out(titled(jazz, None)).await;
        assert_eq!(shown(&mut looped), ["Jazz FM"]);
        assert_eq!(heard(&mut looped), said("Jazz FM"));
        let playing = looped.app.now_playing.track.as_ref().expect("playing");
        assert_eq!(playing.id.to_string(), jazz, "the station still plays");
        // It names no song now, and none is looked up.
        assert!(looped.app.update(Action::ToggleLyrics).is_none());
        assert!(screen(&mut looped).contains("No lyrics found"));
        looped.app.update(Action::ToggleLyrics);

        // Renamed and played again, it keeps its new name under its songs.
        assert!(looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE))
            .is_none());
        for _ in 0.."FM".len() {
            looped
                .app
                .on_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        }
        typed(&mut looped, "24");
        looped.press_code(KeyCode::Enter).await;
        looped.press_code(KeyCode::Enter).await;
        let renamed = |looped: &mut Looped| {
            let bar = looped.bar();
            (bar.contains("Jazz 24"), bar.contains("Jazz FM"))
        };
        assert_eq!(renamed(&mut looped), (true, false));
        looped.carry_out(titled(jazz, Some("Blue in Green"))).await;
        assert_eq!(renamed(&mut looped), (true, false));
        looped.carry_out(titled(jazz, None)).await;
        assert_eq!(renamed(&mut looped), (true, false), "{}", looped.bar());
    }

    #[tokio::test(start_paused = true)]
    async fn space_lets_go_of_a_station_and_tunes_in_to_it_again_where_it_is_on_air() {
        use crate::playback::PlaybackEvent;
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = tuned_in().await;
        three_minutes_in(&mut looped).await;
        looped
            .carry_out(titled(JAZZ, Some("Miles Davis - So What")))
            .await;
        looped.press(' ').await;
        assert_eq!(told(&looped), ["stop"], "held, it would go on coming in");
        // Word of it already on its way by then comes too late.
        looped.started().await;
        looped.carry_out(titled(JAZZ, Some("Blue in Green"))).await;
        for said in [
            PlaybackEvent::Position(Duration::from_secs(181)),
            PlaybackEvent::Finished(Some(JAZZ.into())),
        ] {
            looped.carry_out(Action::Playback(said)).await;
        }
        gives_up(&mut looped, JAZZ).await;
        assert!(told(&looped).is_empty(), "paused, it stays quiet");
        let bar = looped.bar();
        assert!(bar.contains("Jazz FM"), "{bar}");
        assert!(bar.contains(crate::shell::icons::pause()), "paused: {bar}");
        for gone in ["So What", "Blue in Green", "3:00", "3:01"] {
            assert!(!bar.contains(gone), "{gone}: {bar}");
        }
        looped.press(' ').await;
        assert_eq!(told(&looped), [format!("play {JAZZ}")]);
        let bar = looped.bar();
        assert!(bar.contains(crate::shell::icons::play()), "playing: {bar}");
    }

    /// Discord, for the app to tell from here on.
    fn on_discord(looped: &mut Looped) -> std::sync::mpsc::Receiver<crate::presence::Presence> {
        let (told, discord) = std::sync::mpsc::channel();
        looped.app.presence = Some(told);
        discord
    }

    /// The loop tells Discord what changed: that `title` plays, its clock
    /// `at` seconds in, or a few more where the machine is slow.
    #[track_caller]
    fn discord_shows(
        looped: &mut Looped,
        discord: &std::sync::mpsc::Receiver<crate::presence::Presence>,
        (title, at): (&str, i64),
    ) {
        looped.app.tell_presence();
        let Some(crate::presence::Presence::On(status)) = discord.try_iter().last() else {
            panic!("Discord is not told of {title}");
        };
        assert_eq!(status.details, title);
        let clock = crate::catalogue::unix_now() - status.started.expect("a clock");
        assert!((at..at + 5).contains(&clock), "{title}: {clock}, not {at}");
    }

    /// The song in the bar starts, and gets three minutes in.
    async fn three_minutes_in(looped: &mut Looped) {
        looped.started().await;
        let at = crate::playback::PlaybackEvent::Position(Duration::from_secs(180));
        looped.carry_out(Action::Playback(at)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_discord_clock_of_a_song_skipped_to_counts_from_its_own_start() {
        let mut looped = playing(&["1", "2"]).await;
        let discord = on_discord(&mut looped);
        three_minutes_in(&mut looped).await;
        discord_shows(&mut looped, &discord, ("Song 1", 180));
        looped.press('n').await;
        discord_shows(&mut looped, &discord, ("Song 2", 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_repeated_or_chosen_again_starts_the_discord_clock_over() {
        let mut looped = playing(&["1", "2"]).await;
        while looped.app.queue.repeat != crate::playback::Repeat::One {
            looped.press('r').await;
        }
        let discord = on_discord(&mut looped);
        three_minutes_in(&mut looped).await;
        discord_shows(&mut looped, &discord, ("Song 1", 180));
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        discord_shows(&mut looped, &discord, ("Song 1", 0));
        three_minutes_in(&mut looped).await;
        looped.press_code(KeyCode::Enter).await;
        discord_shows(&mut looped, &discord, ("Song 1", 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_started_from_a_moment_counts_from_there_on_discord() {
        let mut looped = on_a_moment().await;
        let discord = on_discord(&mut looped);
        looped.press_code(KeyCode::Enter).await;
        looped.app.tell_presence();
        // The engine has yet to say where it is.
        looped.started().await;
        discord_shows(&mut looped, &discord, ("Song a", 83));
    }

    #[tokio::test(start_paused = true)]
    async fn a_station_is_told_to_no_service_seeks_nowhere_and_leads_no_autoplay() {
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.app.config.playback.autoplay = true;
        looped.carry_out(Action::LoadStations).await;
        looped.press_code(KeyCode::Enter).await;
        looped
            .carry_out(Action::Playback(crate::playback::PlaybackEvent::Started {
                id: None,
                bit_depth: None,
                sample_rate: 44_100,
                delivered: crate::domain::Quality::High,
            }))
            .await;
        for at in 1..=3 {
            let at = Duration::from_secs(at);
            looped
                .carry_out(Action::Playback(crate::playback::PlaybackEvent::Position(
                    at,
                )))
                .await;
        }
        looped.press('.').await;
        let seeks = looped
            .commands
            .try_iter()
            .filter(|c| matches!(c, crate::playback::Cmd::Seek(_)));
        assert_eq!(seeks.count(), 0, "a live stream has nowhere to seek to");
        assert_eq!(looped.app.now_playing.position, Duration::from_secs(3));
        // No track radio and no link: the server knows no such track.
        let key = |looped: &mut Looped, c| {
            looped
                .app
                .on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
        };
        assert!(key(&mut looped, 'R').is_none());
        assert!(key(&mut looped, 'y').is_none());
        assert_eq!(
            looped.app.status.as_deref(),
            Some("a radio station has no link to share")
        );

        looped.press_code(KeyCode::Enter).await;
        let app = &mut looped.app;
        for sending in crate::scrobble::drain(&app.scrobblers, &mut app.scrobble_outbox) {
            tokio::spawn(sending);
        }
        tokio::task::yield_now().await;
        let heard = looped.shelf.heard.lock().expect("heard").clone();
        assert!(heard.is_empty(), "the server heard {heard:?}");
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        assert!(
            !listed.iter().any(|l| l.starts_with("radio of")),
            "{listed:?}"
        );
    }

    const JAZZ: &str = "station:http://jazz.test/live";
    const TALK: &str = "station:http://talk.test:8000/live";

    /// Jazz FM tuned in to with Enter on Radio, and Talk queued behind it.
    async fn tuned_in() -> Looped {
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.carry_out(Action::LoadStations).await;
        looped.press_code(KeyCode::Enter).await;
        looped.press('l').await;
        looped.press('e').await;
        assert_eq!(told(&looped), [format!("play {JAZZ}")]);
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn a_station_heard_for_ten_seconds_is_tuned_in_to_again_once_its_connection_drops() {
        use crate::playback::PlaybackEvent;
        let _plain = crate::shell::icons::Fixed::at(false);
        // One that ends at once would only end again: the next one plays.
        for (heard, then, named) in [(10, JAZZ, "Jazz FM"), (9, TALK, "Talk")] {
            let mut looped = tuned_in().await;
            looped.started().await;
            looped
                .carry_out(titled(JAZZ, Some("Miles Davis - So What")))
                .await;
            for said in [
                PlaybackEvent::Position(Duration::from_secs(heard)),
                PlaybackEvent::Finished(Some(JAZZ.into())),
            ] {
                looped.carry_out(Action::Playback(said)).await;
            }
            assert_eq!(told(&looped), [format!("play {then}")], "after {heard} s");
            // An end moves a Session on for everyone in it.
            let ends = looped.app.session_here().ends;
            assert_eq!(ends, u64::from(then != JAZZ), "after {heard} s");
            let bar = looped.bar();
            assert!(bar.contains(named) && !bar.contains("So What"), "{bar}");
            assert!(!bar.contains(&format!("0:{heard:02}")), "{bar}");
            assert!(bar.contains(crate::shell::icons::play()), "playing: {bar}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_station_s_dropped_connection_is_not_the_end_the_sleep_timer_waits_for() {
        let mut looped = tuned_in().await;
        three_minutes_in(&mut looped).await;
        slept(&mut looped).await;
        assert_eq!(told(&looped), [format!("play {JAZZ}")]);
        let timer = looped.app.sleep;
        assert_eq!(timer, Some(crate::shell::Sleep::EndOfTrack), "still set");
    }

    #[tokio::test(start_paused = true)]
    async fn a_seek_starts_discords_clock_again_from_where_it_lands() {
        let mut looped = playing(&["1", "2"]).await;
        let discord = on_discord(&mut looped);
        three_minutes_in(&mut looped).await;
        discord_shows(&mut looped, &discord, ("Song 1", 180));
        looped.press('.').await;
        discord_shows(&mut looped, &discord, ("Song 1", 190));
    }

    /// A shelf of albums, each named and known by its name.
    fn shelf_of(
        title: &str,
        names: &[&str],
        more: Option<music::SectionLink>,
    ) -> music::GenreSection {
        let album = |name: &&str| {
            music::GenreItem::Album(music::Album {
                id: music::ItemId::provider(*name),
                name: (*name).into(),
                ..Default::default()
            })
        };
        music::GenreSection {
            title: title.into(),
            items: names.iter().map(album).collect(),
            more,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_row_sonora_names_by_a_translation_key_is_headed_in_english() {
        // As Navidrome's newest releases and Jellyfin's most played come.
        let shelf = crate::catalogue::Shelf {
            feed: vec![
                shelf_of("home-newest-releases", &["One"], None),
                shelf_of("home-most-played", &["Two"], None),
            ],
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.carry_out(Action::LoadHome).await;
        let text = screen(&mut looped);
        assert!(text.contains("Newest releases"), "{text}");
        assert!(text.contains("Most played"), "{text}");
        assert!(!text.contains("home-"), "{text}");
    }

    #[tokio::test(start_paused = true)]
    async fn o_on_a_home_row_the_service_shows_in_full_reads_it_whole_from_the_service() {
        let link = Some(music::SectionLink::Shelf("s1".into()));
        let whole = music::GenreDetail {
            name: "Made for You".into(),
            featured: Vec::new(),
            sections: vec![shelf_of("shelf-earlier", &["One", "Two", "Three"], None)],
        };
        let shelf = crate::catalogue::Shelf {
            feed: vec![
                shelf_of("Made for you", &["One"], link),
                shelf_of("Mixes", &["Mix"], None),
            ],
            shelves: Some(std::collections::HashMap::from([("s1".to_owned(), whole)])),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.carry_out(Action::LoadHome).await;
        // Offered, though the one card it shows fits.
        let text = screen(&mut looped);
        assert!(text.contains("See all"), "{text}");
        looped.press('o').await;
        let text = screen(&mut looped);
        assert!(
            ["Made for You", "Earlier", "Two", "Three"]
                .iter()
                .all(|t| text.contains(t)),
            "{text}"
        );
        // Any other row opens the cards it holds, asking for nothing.
        looped.press_code(KeyCode::Esc).await;
        looped.press('j').await;
        looped.press('o').await;
        let held: Vec<&str> = looped
            .app
            .open_cards
            .iter()
            .map(|c| c.title.as_str())
            .collect();
        assert_eq!(held, ["Mix"]);
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        assert_eq!(
            listed.iter().filter(|l| l.starts_with("shelf")).count(),
            1,
            "{listed:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn editors_picks_is_listed_where_the_service_keeps_them_and_leads_with_what_they_feature()
    {
        let _plain = crate::shell::icons::Fixed::at(false);
        let lead = music::Featured {
            badge: "New album".into(),
            item: shelf_of("", &["Lead"], None).items.remove(0),
        };
        let shelf = crate::catalogue::Shelf {
            picks: Some(music::GenreDetail {
                name: String::new(),
                featured: vec![lead],
                sections: vec![shelf_of("New music", &["Fresh"], None)],
            }),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        let session = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::SessionOpened(session));
        let nav = nav(&mut looped);
        assert!(
            nav.starts_with("♫ Music 1 · ⊕ Explore 2 · ✧ Editors' picks 3 · ≣ Playlists 4"),
            "{nav}"
        );
        looped.press('3').await;
        let text = screen(&mut looped);
        // Among the service's pages, above the account's collection.
        let at = |name| text.find(name).unwrap_or(usize::MAX);
        assert!(at("Editors' picks") < at("Collection"), "{text}");
        let drawn = ["Featured", "Lead", "New album", "New music"];
        assert!(drawn.iter().all(|t| text.contains(t)), "{text}");
        // The shelf under them, its cards in view once it is reached.
        looped.press('j').await;
        let text = screen(&mut looped);
        assert!(text.contains("Fresh"), "{text}");
        looped.press('o').await;
        let held: Vec<&str> = looped
            .app
            .open_cards
            .iter()
            .map(|c| c.title.as_str())
            .collect();
        assert_eq!(held, ["Fresh"]);
        looped.press_code(KeyCode::Esc).await;
        // `u` reads them again.
        let again = looped.app.on_key(KeyCode::Char('u').into());
        let said = looped.app.status.clone().unwrap_or_default();
        assert_eq!(said, "refreshing the editors' picks…");
        looped.carry_out(again.expect("a reading")).await;
        assert_eq!(looped.app.status, None, "read");
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        let read = listed.iter().filter(|l| *l == "the editors' picks").count();
        assert_eq!(read, 2, "{listed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn home_adds_the_editors_picks_and_the_new_releases_below_while_seen_then_at_its_head_and_o_opens_their_entries(
    ) {
        let mut shelf = releases(true);
        let lead = music::Featured {
            badge: "New album".into(),
            item: shelf_of("", &["Lead"], None).items.remove(0),
        };
        shelf.picks = Some(music::GenreDetail {
            featured: vec![lead],
            ..Default::default()
        });
        shelf.feed = vec![
            shelf_of("Mixes", &["Mix"], None),
            shelf_of("Radio", &["Station"], None),
        ];
        // Signing in reads the home page, and what its added rows wait on.
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        (looped.app.sidebar).set_offered(&[Section::Picks, Section::Releases]);
        let headings = |looped: &Looped| -> Vec<String> {
            let rows = looped.app.home.rows.iter();
            rows.map(|row| row.heading.clone()).collect()
        };
        // Arrived with the page in view, each went below what was drawn.
        assert_eq!(
            headings(&looped),
            ["Mixes", "Radio", "Editors' picks", "New releases"]
        );
        let cards = |at: usize| -> Vec<String> {
            let row = &looped.app.home.rows[at];
            row.cards.iter().map(|card| card.title.clone()).collect()
        };
        assert_eq!(cards(3), ["Fresh single", "Spring"]);
        assert_eq!(cards(2), ["Lead"]);
        // Read for the row, the new releases are told of on their entry.
        assert_eq!(looped.app.status, None);
        // Each opens its entry.
        for _ in 0..3 {
            looped.press('j').await;
        }
        let text = screen(&mut looped);
        assert!(
            text.contains("New releases") && text.contains("Fresh single"),
            "{text}"
        );
        looped.press('o').await;
        assert_eq!(looped.app.sidebar.section(), Section::Releases);
        let said = looped.app.status.clone().unwrap_or_default();
        assert!(said.starts_with("2 releases since"), "{said}");
        // Left, the page opens with them, the row lit still lit.
        looped.press('1').await;
        assert_eq!(
            headings(&looped),
            ["New releases", "Editors' picks", "Mixes", "Radio"]
        );
        looped.press('j').await;
        looped.press('o').await;
        assert_eq!(looped.app.sidebar.section(), Section::Picks);
        // Nor read again when the home page is.
        looped.press('1').await;
        looped.press('u').await;
        // Told of once.
        looped.press('8').await;
        assert_eq!(looped.app.sidebar.section(), Section::Releases);
        let said = looped.app.status.clone().unwrap_or_default();
        assert!(!said.contains("releases since"), "{said}");
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        let picks = listed.iter().filter(|l| *l == "the editors' picks").count();
        let releases = listed
            .iter()
            .filter(|l| l.starts_with("releases of"))
            .count();
        assert_eq!((picks, releases), (1, 1), "{listed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_service_that_picks_nothing_has_quick_picks_from_the_library_on_its_home_page() {
        let liked = music::Track {
            id: Some("liked".into()),
            name: "Liked song".into(),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            feed: vec![shelf_of("Mixes", &["Mix"], None)],
            saved_tracks: Some(vec![liked]),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        // The mix arrived above the row lit: the cursor, not moved since
        // the page opened, went up to it.
        let text = screen(&mut looped);
        let (picks, mixes) = (text.find("Quick picks"), text.find("Mixes"));
        assert!(picks.is_some() && picks < mixes, "{text}");
        assert!(text.contains("Liked song"), "{text}");
        assert_eq!(looped.app.home.row, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn o_on_a_service_row_of_new_releases_it_does_not_list_opens_the_row_held() {
        let shelf = crate::catalogue::Shelf {
            feed: vec![shelf_of(
                "Out now",
                &["Fresh"],
                Some(music::SectionLink::Releases),
            )],
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.press('o').await;
        assert_eq!(looped.app.sidebar.section(), Section::Music);
        let held: Vec<&str> = (looped.app.open_cards.iter())
            .map(|c| c.title.as_str())
            .collect();
        assert_eq!(held, ["Fresh"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_page_the_service_leaves_empty_gets_no_added_rows_and_hears_of_no_refusal() {
        let mut shelf = releases(true);
        shelf.picks = Some(music::GenreDetail {
            name: "down".into(),
            ..Default::default()
        });
        shelf.feed = vec![shelf_of("Mixes", &["Mix"], None)];
        let looped = Looped::signed_in(shelf, Section::Music).await;
        // Refused for the home page's row, the picks are not told of.
        assert_eq!(looped.app.status, None);
        let headings: Vec<&str> = (looped.app.home.rows.iter())
            .map(|row| row.heading.as_str())
            .collect();
        assert_eq!(headings, ["Mixes", "New releases"]);
        // Read on a service without new releases, the picks have their row
        // all the same.
        let picks = crate::catalogue::Shelf {
            feed: vec![shelf_of("Mixes", &["Mix"], None)],
            picks: Some(music::GenreDetail {
                sections: vec![shelf_of("New music", &["Fresh"], None)],
                ..Default::default()
            }),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let looped = Looped::signed_in(picks, Section::Music).await;
        let headings: Vec<&str> = (looped.app.home.rows.iter())
            .map(|row| row.heading.as_str())
            .collect();
        assert_eq!(headings, ["Mixes", "Editors' picks"]);
        // A page the service leaves empty is drawn from the collection,
        // and nothing is read for rows it would not show.
        let looped = Looped::signed_in(releases(true), Section::Music).await;
        assert!(looped.app.home_from_collection);
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        assert!(
            !listed.iter().any(|l| l.starts_with("releases of")),
            "{listed:?}"
        );
    }

    /// The screen as drawn.
    fn screen(looped: &mut Looped) -> String {
        screen_of(looped, 30)
    }

    /// The screen as drawn on `rows` rows.
    fn screen_of(looped: &mut Looped, rows: u16) -> String {
        let app = &mut looped.app;
        let buf = crate::shell::geometry::draw(100, rows, |f, _, _| crate::shell::draw(f, app));
        crate::shell::geometry::text(&buf)
    }

    #[tokio::test(start_paused = true)]
    async fn a_maloja_server_typed_with_its_key_to_come_is_not_tried_nor_said_to_be() {
        use crate::shell::settings::Setting;
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Settings).await;
        looped.app.scrobblers = vec![crate::shell::tests::linked_with("lastfm", "x")];
        let at = Setting::ALL.iter().position(|s| *s == Setting::MalojaUrl);
        looped.app.settings.selected = at.expect("the row");
        looped.press_code(KeyCode::Enter).await;
        typed(&mut looped, "http://127.0.0.1:9");
        looped.press_code(KeyCode::Enter).await;
        let kept = looped.app.config.scrobble.maloja.as_ref();
        assert_eq!(kept.map(|m| &*m.url), Some("http://127.0.0.1:9"));
        assert_eq!(looped.app.status, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_to_one_scrobbling_row_does_not_try_another_service_not_linked_yet() {
        use crate::shell::settings::Setting;
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Settings).await;
        // An identity refused without asking the network anything, so that
        // the refusal on the screen says it was tried. Libre.fm, tried at
        // each change to another row, would open its page in the browser.
        looped.app.config.scrobble.tealfm = Some(crate::config::TealfmConfig {
            handle: "did:key:z".into(),
            password: "p".into(),
        });
        let refusal = "teal.fm cannot use the identity";
        for (row, tried) in [(Setting::MalojaKey, false), (Setting::TealfmPassword, true)] {
            let at = Setting::ALL.iter().position(|s| *s == row);
            looped.app.settings.selected = at.expect("the row");
            looped.press_code(KeyCode::Enter).await;
            typed(&mut looped, "k");
            looped.press_code(KeyCode::Enter).await;
            let drawn = screen(&mut looped);
            assert_eq!(drawn.contains(refusal), tried, "{row:?}: {drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn erasing_a_scrobbler_s_token_in_settings_takes_it_out_of_the_account_file() {
        use crate::shell::settings::Setting;
        let dir = std::env::temp_dir().join(format!("sonora-tui-erased-{}", std::process::id()));
        let file = dir.join("scrobble.json");
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Settings).await;
        let app = &mut looped.app;
        app.config.scrobble.listenbrainz = Some("s3cret".into());
        app.scrobble_file = Some(file.clone());
        app.scrobble_to(vec![crate::shell::tests::linked_with(
            "listenbrainz",
            "s3cret",
        )]);
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(kept.contains("s3cret"), "{kept}");

        let at = Setting::ALL
            .iter()
            .position(|s| *s == Setting::ListenbrainzToken);
        app.settings.selected = at.expect("the row");
        looped.press_code(KeyCode::Enter).await;
        for _ in "s3cret".chars() {
            assert!(looped.app.on_key(KeyCode::Backspace.into()).is_none());
        }
        looped.press_code(KeyCode::Enter).await;
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept, "{}");
        assert_eq!(looped.app.status.as_deref(), Some("scrobbling off"));
    }

    /// `id` typed in Settings for the Discord application's, in place of the
    /// one there.
    async fn application_id(looped: &mut Looped, id: &str) {
        looped.press_code(KeyCode::Enter).await;
        for _ in looped.app.config.discord.application_id.clone().chars() {
            assert!(looped.app.on_key(KeyCode::Backspace.into()).is_none());
        }
        typed(looped, id);
        looped.press_code(KeyCode::Enter).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_discord_application_id_typed_while_a_song_plays_shows_it_at_once() {
        use crate::{presence::Presence, shell::settings::Setting};
        let mut looped = playing(&["1", "2"]).await;
        let discord = on_discord(&mut looped);
        discord_shows(&mut looped, &discord, ("Song 1", 0));
        looped.app.sidebar.set_offered(&[Section::Settings]);
        looped.app.sidebar.select(Section::Settings);
        let at = Setting::ALL.iter().position(|s| *s == Setting::Discord);
        looped.app.settings.selected = at.expect("the row");

        application_id(&mut looped, "12").await;
        assert_eq!(discord.try_iter().last(), Some(Presence::Off));
        // In place of the thread on that id, which would look for a Discord
        // on this machine as soon as it is told of a song.
        let discord = on_discord(&mut looped);
        discord_shows(&mut looped, &discord, ("Song 1", 0));

        // Erased, then typed again.
        application_id(&mut looped, "").await;
        assert_eq!(discord.try_iter().last(), Some(Presence::Off));
        assert!(looped.app.presence.is_none(), "turned off");
        looped.app.tell_presence();
        application_id(&mut looped, "12").await;
        let discord = on_discord(&mut looped);
        discord_shows(&mut looped, &discord, ("Song 1", 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_shows_its_tracks_while_its_albums_are_on_their_way_and_stops_waiting_once_all_answer(
    ) {
        let prelude = music::Track {
            name: "Prelude".into(),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            all_tracks: Some(vec![prelude]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.press('s').await;
        // The sample service never answers this search for albums.
        typed(&mut looped, "stalled");
        looped.press_code(KeyCode::Enter).await;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Prelude"), "{drawn}");
        assert!(drawn.contains("Searching"), "{drawn}");
        // Once every kind answers, the whole answer ends the wait.
        looped.press('s').await;
        for _ in "stalled".chars() {
            let erased = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
            looped.app.on_key(erased);
        }
        typed(&mut looped, "prelude");
        looped.press_code(KeyCode::Enter).await;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Prelude"), "{drawn}");
        assert!(!drawn.contains("Searching"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_typed_with_spaces_around_it_shows_what_it_found() {
        let prelude = music::Track {
            name: "Prelude".into(),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            all_tracks: Some(vec![prelude]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.press('s').await;
        typed(&mut looped, " prelude ");
        looped.press_code(KeyCode::Enter).await;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Prelude"), "{drawn}");
        assert!(!drawn.contains("Searching"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_the_service_fails_says_why_and_no_longer_says_it_is_searching() {
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.press('s').await;
        typed(&mut looped, " down ");
        let sent = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let sent = looped.app.on_key(sent);
        super::settle(&mut looped.app, sent, &looped.out, &mut looped.fetched);
        assert!(screen(&mut looped).contains("Searching"));
        // By hand from here: `carry_out` panics on what fails.
        let failed = looped.rx.recv().await;
        super::settle(&mut looped.app, failed, &looped.out, &mut looped.fetched);
        let drawn = screen(&mut looped);
        assert!(drawn.contains("the search is down"), "{drawn}");
        assert!(!drawn.contains("Searching"), "{drawn}");
    }

    /// A service with one song, which any search finds.
    fn holding(name: &str) -> crate::catalogue::Shelf {
        let song = music::Track {
            name: name.into(),
            ..Default::default()
        };
        crate::catalogue::Shelf {
            all_tracks: Some(vec![song]),
            ..Default::default()
        }
    }

    /// "blue" sent to the service with "Blue in Green", which has yet to
    /// answer.
    async fn searching_blue() -> Looped {
        let mut looped = Looped::signed_in(holding("Blue in Green"), Section::Music).await;
        looped.press('s').await;
        typed(&mut looped, "blue");
        let search = looped.app.on_key(KeyCode::Enter.into());
        super::settle(&mut looped.app, search, &looped.out, &mut looped.fetched);
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_the_service_left_answers_late_is_not_shown_for_the_same_words_on_the_next() {
        let mut looped = searching_blue().await;
        looped.app.update(Action::SwitchProvider);
        let next = crate::catalogue::Session::sample_with(holding("Blue Monday").into());
        looped.app.update(Action::SessionOpened(next));
        looped.app.update(Action::BeginSearch);
        typed(&mut looped, "blue");
        looped.carry_out(Action::Tick).await;
        let drawn = self::screen(&mut looped);
        assert!(!drawn.contains("Blue in Green"), "{drawn}");
        looped.press_code(KeyCode::Enter).await;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Blue Monday"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_answered_under_another_session_on_its_service_is_shown_all_the_same() {
        // The folders read again after tags are written, or a sign-in that
        // ran out, the answer landing before the next.
        for expired in [false, true] {
            let mut looped = searching_blue().await;
            let session = looped.app.session.clone().expect("signed in");
            if expired {
                looped.app.update(Action::SessionExpired);
                looped.carry_out(Action::Tick).await;
            }
            let again = session.rescanned(Vec::new()).await.expect("read again");
            looped.app.session = Some(again.into());
            looped.carry_out(Action::Tick).await;
            let drawn = self::screen(&mut looped);
            assert!(drawn.contains("Blue in Green"), "{expired}: {drawn}");
            assert!(!drawn.contains("Searching"), "{expired}: {drawn}");
        }
    }

    fn typed(looped: &mut Looped, text: &str) {
        for c in text.chars() {
            let pressed = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
            assert!(looped.app.on_key(pressed).is_none(), "{c} is typed");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn n_adds_a_station_with_a_name_and_a_web_address_and_radio_lists_it() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.carry_out(Action::LoadStations).await;
        assert!(looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('N'), KeyModifiers::NONE))
            .is_none());
        let drawn = screen(&mut looped);
        for line in [
            "╭ Station ",
            "A new station",
            "› Name           _",
            "  Address",
            "  Website",
            "Enter to keep the station, Esc to leave it as it was.",
        ] {
            assert!(drawn.contains(line), "{line}:\n{drawn}");
        }
        // q and the playlist keys are text here.
        typed(&mut looped, "News qND");
        assert!(looped
            .app
            .on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
            .is_none());
        typed(&mut looped, "ftp://news.test");
        // Not a web address: the form stays up and says what it lacks.
        assert!(looped
            .app
            .on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .is_none());
        assert_eq!(
            looped.app.status.as_deref(),
            Some("a station needs a name and an http or https address")
        );
        assert!(screen(&mut looped).contains("╭ Station "));
        for _ in 0.."ftp://news.test".len() {
            looped
                .app
                .on_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        }
        typed(&mut looped, "  http://news.test/live ");
        let add = looped
            .app
            .on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .expect("an edit");
        // Said while the server is at it.
        assert!(looped.app.update(add.clone()).is_none());
        assert_eq!(looped.app.status.as_deref(), Some("adding News qND…"));
        looped.carry_out(add).await;
        assert_eq!(
            looped.edits(),
            ["add station News qND at http://news.test/live"]
        );
        assert_eq!(looped.app.status.as_deref(), Some("News qND added"));
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("╭ Station "), "{drawn}");
        for card in ["Jazz FM", "Talk", "News qND", "news.test"] {
            assert!(drawn.contains(card), "{card}:\n{drawn}");
        }
        assert!(!looped.app.should_quit);
    }

    /// Radio over `shelf`, after `N` added the station `name`.
    async fn with_a_station_added(shelf: crate::catalogue::Shelf, name: &str) -> Looped {
        let mut looped = Looped::signed_in(shelf, Section::Radio).await;
        looped.carry_out(Action::LoadStations).await;
        assert!(looped.app.on_key(KeyCode::Char('N').into()).is_none());
        typed(&mut looped, name);
        assert!(looped.app.on_key(KeyCode::Tab.into()).is_none());
        typed(&mut looped, "http://news.test/live");
        let add = looped.app.on_key(KeyCode::Enter.into()).expect("an edit");
        looped.carry_out_refused(add).await;
        let sent = format!("add station {name} at http://news.test/live");
        assert_eq!(looped.edits(), [sent]);
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn a_station_the_server_took_is_said_added_even_when_the_stations_cannot_be_read_again() {
        let none_yet = crate::catalogue::Shelf {
            stations: Some(Vec::new().into()),
            ..stations(true)
        };
        // Radio goes on listing what it had, or says why it lists nothing.
        for (shelf, page) in [
            (stations(true), "Jazz FM"),
            (none_yet, "Could not load Radio:"),
        ] {
            let mut looped = with_a_station_added(shelf, "down").await;
            let said = "down added, but the stations could not be read again: \
                        cannot load the radio stations";
            assert_eq!(looped.app.status.as_deref(), Some(said));
            let drawn = screen(&mut looped);
            for shown in ["down added, but", page] {
                assert!(drawn.contains(shown), "{shown}:\n{drawn}");
            }
            let again = looped.app.on_key(KeyCode::Char('u').into());
            assert!(matches!(again, Some(Action::LoadStations)), "{again:?}");
        }
        // Where the session has expired, over the sign-in it then asks for.
        let mut looped = with_a_station_added(stations(true), "refused").await;
        let drawn = screen(&mut looped);
        for shown in ["refused added, but", "your session expired"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
        // And on no other account, where that one was left meanwhile.
        let draft = music::StationDraft {
            name: "down".into(),
            ..Default::default()
        };
        let adding = Action::EditStation(crate::shell::StationEdit::Add(draft));
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.answered_late(stations(true), adding).await;
        assert_eq!(looped.app.status, None);
    }

    #[tokio::test(start_paused = true)]
    async fn m_changes_the_station_selected_and_esc_or_nothing_changed_sends_nothing() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.carry_out(Action::LoadStations).await;
        let key =
            |looped: &mut Looped, code| looped.app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        assert!(key(&mut looped, KeyCode::Char('m')).is_none());
        let drawn = screen(&mut looped);
        for line in [
            "› Name           Jazz FM_",
            "  Address        http://jazz.test/live",
            "  Website        https://www.jazz.test/",
        ] {
            assert!(drawn.contains(line), "{line}:\n{drawn}");
        }
        assert!(
            key(&mut looped, KeyCode::Enter).is_none(),
            "nothing changed"
        );
        assert!(key(&mut looped, KeyCode::Char('m')).is_none());
        typed(&mut looped, " 2");
        assert!(key(&mut looped, KeyCode::Esc).is_none());
        assert_eq!(
            looped.app.take_repaint(),
            crate::shell::Repaint::Wipe,
            "the form wiped off"
        );
        assert!(!screen(&mut looped).contains("╭ Station "));
        looped.press('l').await;
        assert!(key(&mut looped, KeyCode::Char('m')).is_none());
        typed(&mut looped, " Radio");
        key(&mut looped, KeyCode::Down);
        key(&mut looped, KeyCode::Down);
        typed(&mut looped, "https://talk.test");
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(
            looped.edits(),
            ["change station 2 to Talk Radio at http://talk.test:8000/live, https://talk.test"]
        );
        assert_eq!(looped.app.status.as_deref(), Some("Talk Radio changed"));
        assert!(screen(&mut looped).contains("Talk Radio"));
    }

    #[tokio::test(start_paused = true)]
    async fn d_removes_the_station_selected_only_after_a_y() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        looped.carry_out(Action::LoadStations).await;
        // Drawn first, as the keys move over the grid the screen holds.
        screen(&mut looped);
        looped.press('l').await;
        let key =
            |looped: &mut Looped, code| looped.app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        assert!(key(&mut looped, KeyCode::Char('D')).is_none());
        let drawn = screen(&mut looped);
        for line in [
            "╭ Station ",
            "Remove \"Talk\"?",
            "y to remove it, anything else to keep it.",
        ] {
            assert!(drawn.contains(line), "{line}:\n{drawn}");
        }
        assert!(key(&mut looped, KeyCode::Char('n')).is_none());
        assert!(looped.app.prompt.is_none());
        assert!(key(&mut looped, KeyCode::Char('D')).is_none());
        looped.press('y').await;
        assert_eq!(looped.edits(), ["remove station 2"]);
        assert_eq!(looped.app.status.as_deref(), Some("Talk removed"));
        let drawn = screen(&mut looped);
        // Its card, under the status that names it.
        assert!(
            drawn.contains("jazz.test") && !drawn.contains("talk.test"),
            "{drawn}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_station_keys_are_the_playlists_away_from_radio() {
        let mut looped = Looped::signed_in(stations(true), Section::Playlists).await;
        let key =
            |looped: &mut Looped, code| looped.app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        key(&mut looped, KeyCode::Char('N'));
        assert!(matches!(
            looped.app.prompt,
            Some(crate::shell::playlistedit::Prompt::NewPlaylist { .. })
        ));
        assert!(looped.app.station_form.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_service_that_keeps_no_stations_lists_no_radio() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(stations(false), Section::Music).await;
        let session = looped.app.session.clone().expect("signed in");
        looped.app.update(Action::SessionOpened(session));
        assert!(
            nav(&mut looped).ends_with("☺ Profiles 6 · ⚙ Settings 7"),
            "{}",
            nav(&mut looped)
        );
        looped.press('7').await;
        assert_eq!(looped.app.sidebar.section(), Section::Settings);
        assert!(looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('8'), KeyModifiers::NONE))
            .is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn the_tracks_hearted_are_the_stars_even_where_the_section_lists_every_track() {
        // A server or a folder of files lists every track it holds in the
        // Tracks section, and only the ones starred there are favourites:
        // taken for the stars, the list would draw a heart on every track,
        // and `A` on one never starred would take a star away.
        let _plain = crate::shell::icons::Fixed::at(false);
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            ..Default::default()
        };
        let songs = ["Song 1", "Song 2", "Song 3"];
        let every = || Some(vec![song("1"), song("2"), song("3")]);
        let second = || Some(vec![song("2")]);
        let (one, two, three) = ("Song 1", "Song 2", "Song 3");
        for (saved_tracks, all_tracks, before, asked, after) in [
            // A server's: every track, the second one starred.
            (
                second(),
                every(),
                vec![
                    hearted(one, false),
                    hearted(two, true),
                    hearted(three, false),
                ],
                "1 saved: true",
                vec![
                    hearted(one, true),
                    hearted(two, true),
                    hearted(three, false),
                ],
            ),
            // A service's whose library is the stars: the list is them.
            (
                second(),
                None,
                vec![hearted(two, true)],
                "2 saved: false",
                vec![hearted(two, false)],
            ),
            // A server that cannot say which are starred: every track all
            // the same, and none marked.
            (
                None,
                every(),
                vec![
                    hearted(one, false),
                    hearted(two, false),
                    hearted(three, false),
                ],
                "1 saved: true",
                vec![
                    hearted(one, true),
                    hearted(two, false),
                    hearted(three, false),
                ],
            ),
        ] {
            let shelf = crate::catalogue::Shelf {
                saved_tracks,
                all_tracks,
                ..Default::default()
            };
            let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
            assert_eq!(looped.hearts(&songs), before);
            looped.press('A').await;
            assert_eq!(looped.edits(), [asked]);
            assert_eq!(looped.hearts(&songs), after);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn stars_that_could_not_be_read_leave_the_hearts_as_they_were() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(vec![song("2")]),
            all_tracks: Some(vec![song("1"), song("2")]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let tracks = looped.app.tracks.clone();
        let unread = Action::TracksLoaded {
            tracks,
            favourites: None,
            asked: looped.app.session.as_ref().expect("signed in").ask(),
        };
        looped.carry_out(unread).await;
        assert_eq!(
            looped.hearts(&["Song 1", "Song 2"]),
            [hearted("Song 1", false), hearted("Song 2", true)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_artists_hearted_are_the_followed_even_where_the_section_lists_every_artist() {
        // A server or a folder of files lists every artist it holds in the
        // Artists section, and only the ones followed there are hearted:
        // taken for the followed, the list would draw a heart on every
        // card, and `F` on one never followed would unfollow it.
        let _plain = crate::shell::icons::Fixed::at(false);
        let artist = |name: &str| music::SavedArtist {
            id: music::ItemId::provider(name.to_lowercase()),
            name: name.into(),
            ..Default::default()
        };
        let names = ["Ella", "Nina", "Otis"];
        let starred = || Some(Vec::new().into());
        for (all_tracks, all_artists, saved_albums, before, asked, after) in [
            // A server's: every artist, the second one followed.
            (
                Some(Vec::new()),
                names.map(artist).to_vec(),
                starred(),
                vec![
                    hearted("Ella", false),
                    hearted("Nina", true),
                    hearted("Otis", false),
                ],
                "ella followed: true",
                vec![
                    hearted("Ella", true),
                    hearted("Nina", true),
                    hearted("Otis", false),
                ],
            ),
            // A service's whose library is the followed: the list is them.
            (
                None,
                Vec::new(),
                starred(),
                vec![hearted("Nina", true)],
                "nina followed: false",
                vec![hearted("Nina", false)],
            ),
            // The same, where the starred albums cannot be read: the
            // followed artists are read all the same.
            (
                None,
                Vec::new(),
                None,
                vec![hearted("Nina", true)],
                "nina followed: false",
                vec![hearted("Nina", false)],
            ),
        ] {
            let shelf = crate::catalogue::Shelf {
                all_tracks,
                all_artists,
                saved_albums,
                saved_tracks: Some(Vec::new()),
                saved_artists: vec![artist("Nina")].into(),
                ..Default::default()
            };
            let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
            assert_eq!(looped.hearts(&names), before);
            looped.press('F').await;
            assert_eq!(looped.edits(), [asked]);
            assert_eq!(looped.hearts(&names), after);
        }
    }

    const ARTISTS: [&str; 3] = ["Ella", "Nina", "Otis"];

    /// A server's library of `ARTISTS`, the `followed` among them.
    fn artists_on_a_server(followed: &[&str]) -> crate::catalogue::Shelf {
        let artist = |name: &str| music::SavedArtist {
            id: music::ItemId::provider(name.to_lowercase()),
            name: name.into(),
            ..Default::default()
        };
        let followed: Vec<_> = followed.iter().map(|name| artist(name)).collect();
        crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            all_artists: ARTISTS.map(artist).to_vec(),
            saved_artists: followed.into(),
            ..Default::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_followed_artist_a_library_leaves_out_is_listed_last_while_followed() {
        // A folder of files lists the artists its albums are by: one who is
        // only a guest on a song could be neither opened nor unfollowed.
        let _plain = crate::shell::icons::Fixed::at(false);
        let shelf = artists_on_a_server(&["Nina", "Aaliyah"]);
        let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
        let listed = |looped: &Looped| -> Vec<String> {
            looped.app.artists.iter().map(|a| a.name.clone()).collect()
        };
        assert_eq!(listed(&looped), ["Ella", "Nina", "Otis", "Aaliyah"]);
        assert!(looped.app.favourites.artists.contains("aaliyah"));
        for _ in 0..3 {
            looped.press('l').await;
        }
        looped.press('F').await;
        assert_eq!(looped.edits(), ["aaliyah followed: false"]);
        assert_eq!(listed(&looped), ["Ella", "Nina", "Otis"]);

        // Apple Music's has everyone in it, and is not read twice over.
        let apple = crate::catalogue::Shelf {
            service: Some("apple"),
            ..artists_on_a_server(&["Aaliyah"])
        };
        let session = crate::catalogue::Session::sample_with(apple.into());
        let everyone = session.artists().await.expect("the artists");
        assert!(everyone.iter().all(|a| a.name != "Aaliyah"), "{everyone:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn f_reads_the_followed_again_so_one_unfollowed_elsewhere_loses_its_heart() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let shelf = artists_on_a_server(&["Nina", "Otis"]);
        let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
        let before = [("Ella", false), ("Nina", true), ("Otis", true)];
        assert_eq!(looped.hearts(&ARTISTS), before.map(|(n, h)| hearted(n, h)));

        // Otis unfollowed on another device, then F on Ella here.
        let followed = &looped.shelf.saved_artists;
        followed
            .lock()
            .expect("held")
            .retain(|a| a.id.as_str() != "otis");
        looped.press('F').await;
        assert_eq!(looped.edits(), ["ella followed: true"]);
        let after = [("Ella", true), ("Nina", true), ("Otis", false)];
        assert_eq!(looped.hearts(&ARTISTS), after.map(|(n, h)| hearted(n, h)));
    }

    #[tokio::test(start_paused = true)]
    async fn f_in_a_search_follows_the_artist_found_not_the_one_whose_page_is_under_it() {
        let shelf = crate::catalogue::Shelf {
            tracks: [("nina".to_owned(), Vec::new())].into(),
            ..artists_on_a_server(&[])
        };
        let mut looped = Looped::signed_in(shelf, Section::Profiles).await;
        looped.press('l').await;
        looped.press_code(KeyCode::Enter).await;
        let up = looped.app.artist.page.as_ref().map(|page| page.id.clone());
        assert_eq!(up.as_deref(), Some("nina"));
        // The sample service answers any search with every artist it has.
        looped.press('s').await;
        typed(&mut looped, "ella");
        looped.press_code(KeyCode::Enter).await;
        looped.press('F').await;
        assert_eq!(looped.edits(), ["ella followed: true"]);
    }

    #[tokio::test(start_paused = true)]
    async fn f_takes_the_open_playlist_out_of_the_library_and_f_again_puts_it_back() {
        // Two calls to the service, one each way, where an album or an artist
        // has one told which. Its page stays up for the second F, where its
        // row in the library may be gone.
        let _plain = crate::shell::icons::Fixed::at(false);
        let shelf = crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("p1"),
                name: "Road".into(),
                ..Default::default()
            }],
            tracks: [("p1".to_owned(), Vec::new())].into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(looped.hearts(&["Road"]), [hearted("Road", true)]);
        looped.press('F').await;
        assert_eq!(looped.edits(), ["playlist p1 saved: false"]);
        assert_eq!(looped.hearts(&["Road"]), [hearted("Road", false)]);
        looped.press('F').await;
        assert_eq!(looped.edits()[1..], ["playlist p1 saved: true"]);
        assert_eq!(looped.hearts(&["Road"]), [hearted("Road", true)]);
    }

    #[tokio::test(start_paused = true)]
    async fn f_leaves_a_playlist_of_ones_own_in_the_library_and_says_what_deletes_it() {
        // Taken out of the library, it is deleted on Apple Music and Spotify,
        // which D asks about first.
        let shelf = crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("p1"),
                name: "Road".into(),
                owned: true,
                ..Default::default()
            }],
            tracks: [("p1".to_owned(), Vec::new())].into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let said = async |looped: &mut Looped, words: &str| {
            key(looped, KeyCode::Char('F')).await;
            let drawn = screen(looped);
            assert!(drawn.contains(words), "{words}:\n{drawn}");
        };
        let yours = "Road is yours: D deletes it";
        said(&mut looped, yours).await;
        looped.press_code(KeyCode::Enter).await;
        said(&mut looped, yours).await;
        // Hearted by a reading of its own, before the list says whose it is.
        let listed = std::mem::take(&mut looped.app.playlists);
        let unread = "your playlists are not read yet: F again once they are";
        said(&mut looped, unread).await;
        looped.app.playlists = listed;
        said(&mut looped, yours).await;
        assert!(looped.edits().is_empty(), "{:?}", looped.edits());
    }

    #[tokio::test(start_paused = true)]
    async fn a_reading_of_the_followed_asked_for_before_f_does_not_undo_it() {
        // A reading the sign-in or a playlist edit asked for can land after
        // F: taken as it came, it would take the new follow off, and the
        // next F would follow again.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(artists_on_a_server(&["Nina"]), Section::Profiles).await;
        let session = looped.app.session.clone().expect("signed in");
        let older = session.favourite_ids().await;
        looped.press('F').await;
        looped.carry_out(Action::FavouriteIdsLoaded(older)).await;

        let after = [("Ella", true), ("Nina", true), ("Otis", false)];
        assert_eq!(looped.hearts(&ARTISTS), after.map(|(n, h)| hearted(n, h)));
        looped.press('F').await;
        assert_eq!(
            looped.edits(),
            ["ella followed: true", "ella followed: false"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_reading_from_the_service_signed_out_of_does_not_mark_the_next_ones() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let left = crate::catalogue::Session::sample_with(artists_on_a_server(&["Ella"]).into());
        // A session some way in, which has read the favourites a few times.
        for _ in 0..4 {
            left.ask();
        }
        let older = left.favourite_ids().await;
        let mut looped = Looped::signed_in(artists_on_a_server(&["Nina"]), Section::Profiles).await;
        looped.carry_out(Action::FavouriteIdsLoaded(older)).await;
        let hearts = [("Ella", false), ("Nina", true), ("Otis", false)];
        assert_eq!(looped.hearts(&ARTISTS), hearts.map(|(n, h)| hearted(n, h)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_reading_of_the_stars_asked_for_before_a_does_not_undo_it() {
        // On a server the reading is two walks of the library long, and `A`
        // can be pressed while it is under way.
        let _plain = crate::shell::icons::Fixed::at(false);
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song("1"), song("2")]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let session = looped.app.session.clone().expect("signed in");
        let asked = session.ask();
        let (tracks, favourites) = session.favourite_tracks().await.expect("every track");
        let older = Action::TracksLoaded {
            tracks,
            favourites,
            asked,
        };
        looped.press('A').await;
        looped.carry_out(older.clone()).await;

        let songs = ["Song 1", "Song 2"];
        let after = [hearted("Song 1", true), hearted("Song 2", false)];
        assert_eq!(looped.hearts(&songs), after);
        looped.press('A').await;
        assert_eq!(looped.edits(), ["1 saved: true", "1 saved: false"]);

        // A reading asked for since has the last word, a star given
        // elsewhere included.
        let asked = session.ask();
        let starred = Some(vec![(vec![crate::domain::TrackId::from("2")], None)]);
        let mut tracks = looped.app.tracks.clone();
        let mut third = tracks[0].clone();
        (third.id, third.title) = (crate::domain::TrackId::from("3"), "Song 3".into());
        tracks.push(third);
        looped
            .carry_out(Action::TracksLoaded {
                tracks,
                favourites: starred,
                asked,
            })
            .await;
        let songs = ["Song 1", "Song 2", "Song 3"];
        let after = [
            hearted("Song 1", false),
            hearted("Song 2", true),
            hearted("Song 3", false),
        ];
        assert_eq!(looped.hearts(&songs), after);
        looped.carry_out(older).await;
        assert_eq!(
            looped.hearts(&songs),
            after,
            "the older one dropped, list and all"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_star_the_listing_does_not_show_yet_keeps_its_heart_until_it_does() {
        // Apple Music's library lists an album starred a while after, so
        // the reading F asks for at once does not have it yet.
        let _plain = crate::shell::icons::Fixed::at(false);
        let album = |name: &str| music::Album {
            id: music::ItemId::provider(name.to_lowercase()),
            name: name.into(),
            ..Default::default()
        };
        let names = ALBUMS;
        let mut looped = Looped::signed_in(albums_that_lag(), Section::Albums).await;
        looped.press('F').await;
        assert_eq!(looped.edits(), ["album ascension saved: true"]);
        let session = looped.app.session.clone().expect("signed in");
        let listed = session.favourite_ids().await.albums;
        assert_eq!(listed, Some(Vec::new()), "not listed yet");
        let starred = [hearted("Ascension", true), hearted("Blue Train", false)];
        assert_eq!(looped.hearts(&names), starred);

        // Listed at last, then unstarred on another device: from the
        // listing that shows the star on, the listing has the last word.
        let shelf = std::sync::Arc::clone(&looped.shelf);
        let held = shelf.saved_albums.as_ref().expect("starred albums");
        held.lock().expect("held").push(album("Ascension"));
        let listed = session.favourite_ids().await;
        looped.carry_out(Action::FavouriteIdsLoaded(listed)).await;
        assert_eq!(looped.hearts(&names), starred);
        held.lock().expect("held").clear();
        let listed = session.favourite_ids().await;
        looped.carry_out(Action::FavouriteIdsLoaded(listed)).await;
        let none = [hearted("Ascension", false), hearted("Blue Train", false)];
        assert_eq!(looped.hearts(&names), none);
    }

    const ALBUMS: [&str; 2] = ["Ascension", "Blue Train"];

    /// A server's `ALBUMS`, none starred, whose listing shows a star given or
    /// taken only a while after, as Apple Music's library does.
    fn albums_that_lag() -> crate::catalogue::Shelf {
        let album = |name: &str| music::Album {
            id: music::ItemId::provider(name.to_lowercase()),
            name: name.into(),
            ..Default::default()
        };
        crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(Vec::new()),
            all_albums: ALBUMS.map(album).to_vec(),
            saved_albums: Some(Vec::new().into()),
            lags: true,
            ..Default::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_star_taken_back_before_the_listing_shows_it_stays_taken_back() {
        // F twice: the listing read after the second shows the first at
        // last, which is not the user's last word.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(albums_that_lag(), Section::Albums).await;
        looped.press('F').await;
        looped.press('F').await;
        let shelf = std::sync::Arc::clone(&looped.shelf);
        let held = shelf.saved_albums.as_ref().expect("starred albums");
        held.lock().expect("held").push(music::Album {
            id: music::ItemId::provider("ascension"),
            ..Default::default()
        });
        let session = looped.app.session.clone().expect("signed in");
        let listed = session.favourite_ids().await;
        looped.carry_out(Action::FavouriteIdsLoaded(listed)).await;

        let none = [hearted("Ascension", false), hearted("Blue Train", false)];
        assert_eq!(looped.hearts(&ALBUMS), none);
        looped.press('F').await;
        let sent = looped.edits();
        assert_eq!(sent[2], "album ascension saved: true", "{sent:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_star_no_listing_shows_gives_way_to_the_listing_a_minute_on() {
        // However many listings are read meanwhile: every F reads one, and
        // a second F while the library still lags took the first one's
        // heart off. Taken back on another device, say, a star no listing
        // shows has a minute, then the listing has the last word.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(albums_that_lag(), Section::Albums).await;
        looped.press('F').await;
        let session = looped.app.session.clone().expect("signed in");
        let starred = [hearted("Ascension", true), hearted("Blue Train", false)];
        for _ in 0..3 {
            let listed = session.favourite_ids().await;
            looped.carry_out(Action::FavouriteIdsLoaded(listed)).await;
            assert_eq!(looped.hearts(&ALBUMS), starred);
        }

        let changes = looped.app.favourites.albums.pending.values_mut();
        for change in changes {
            change.made -= std::time::Duration::from_secs(61);
        }
        let listed = session.favourite_ids().await;
        looped.carry_out(Action::FavouriteIdsLoaded(listed)).await;
        let none = [hearted("Ascension", false), hearted("Blue Train", false)];
        assert_eq!(looped.hearts(&ALBUMS), none);
        looped.press('F').await;
        let sent = looped.edits();
        assert_eq!(sent[1], "album ascension saved: true", "{sent:?}");
    }

    /// A folder of its own under the system's temporary one, emptied.
    /// A server that fills playlists from rules, as Navidrome does:
    /// Workout is filled from its genre, Mine is ordinary and Theirs is
    /// another account's. Unless it `converts`, an ordinary playlist takes
    /// no rules, as on Plex.
    fn smart(converts: bool) -> crate::catalogue::Shelf {
        let playlist = |id: &str, name: &str, owned, read_only| music::Playlist {
            id: music::ItemId::provider(id),
            name: name.into(),
            owned,
            read_only,
            ..Default::default()
        };
        let rock = music::SmartRules::new(music::RuleGroup::All(vec![music::Rule::Condition(
            music::Condition {
                operator: music::Operator::Contains,
                field: "genre".into(),
                value: music::Operand::Text("rock".into()),
            },
        )]));
        crate::catalogue::Shelf {
            playlists: vec![
                playlist("workout", "Workout", true, true),
                playlist("mine", "Mine", true, false),
                playlist("theirs", "Theirs", false, false),
            ],
            tracks: ["workout", "mine", "theirs"]
                .map(|id| (id.to_owned(), Vec::new()))
                .into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            rules: Some(std::sync::Mutex::new([("workout".to_owned(), rock)].into())),
            converts,
            ..Default::default()
        }
    }

    /// `code` pressed, and what it asks for carried out.
    async fn key(looped: &mut Looped, code: KeyCode) {
        if let Some(asked) = looped.app.on_key(KeyEvent::new(code, KeyModifiers::NONE)) {
            looped.carry_out(asked).await;
        }
    }

    async fn keys(looped: &mut Looped, codes: &[KeyCode]) {
        for code in codes {
            key(looped, *code).await;
        }
    }

    /// Ctrl-D pressed, and what it asks for carried out.
    async fn half_page_down(looped: &mut Looped) {
        let pressed = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL);
        let asked = looped.app.on_key(pressed).expect("half a page");
        looped.carry_out(asked).await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_home_page_s_stations_end_with_the_playlists_the_server_fills_from_rules() {
        let station = music::GenreItem::Station(music::Station {
            id: music::ItemId::provider("st-1"),
            name: "Chill FM".into(),
            cover: None,
        });
        let shelf = crate::catalogue::Shelf {
            feed: vec![music::GenreSection {
                title: "Radio for you".into(),
                items: vec![station],
                more: None,
            }],
            own_stations: true,
            ..smart(false)
        };
        let mut looped = Looped::signed_in(shelf, Section::Music).await;
        looped.carry_out(Action::LoadHome).await;
        let text = screen(&mut looped);
        let at = |what: &str| text.find(what).unwrap_or_else(|| panic!("{what}: {text}"));
        assert!(!text.contains("Radio for you"), "{text}");
        assert!(at("Stations") < at("Chill FM"), "{text}");
        // Workout is filled from rules; Mine and Theirs are not.
        assert!(at("Chill FM") < at("Workout"), "{text}");
        assert!(!text.contains("Mine") && !text.contains("Theirs"), "{text}");
    }

    #[tokio::test(start_paused = true)]
    async fn g_opens_the_rules_of_the_playlist_selected_and_s_writes_what_was_changed() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        let read = looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE))
            .expect("a reading");
        assert!(looped.app.update(read.clone()).is_none());
        assert_eq!(
            looped.app.status.as_deref(),
            Some("reading the rules of Workout…")
        );
        looped.carry_out(read).await;
        assert_eq!(looped.app.status, None, "read");
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        assert!(
            listed.contains(&"rules of workout".to_owned()),
            "{listed:?}"
        );
        let drawn = screen(&mut looped);
        for shown in ["Smart playlist", "Name      Workout", "Match all of:"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
        assert!(drawn.contains("genre        contains             \"rock\""));
        // q and the app's keys are the editor's here.
        let down = KeyCode::Down;
        keys(&mut looped, &[down, down]).await;
        // A ctrl key pressed out of habit, to scroll, changes no rule.
        for c in ['d', 'x', 'a', 'g'] {
            let held = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
            assert!(looped.app.on_key(held).is_none());
        }
        let drawn = screen(&mut looped);
        assert!(drawn.contains("genre        contains             \"rock\""));
        assert!(!drawn.contains("title"), "{drawn}");
        key(&mut looped, KeyCode::Enter).await;
        keys(&mut looped, &[KeyCode::Backspace; 4]).await;
        typed(&mut looped, "jazz q");
        keys(&mut looped, &[KeyCode::Backspace, KeyCode::Backspace]).await;
        key(&mut looped, KeyCode::Enter).await;
        let save = looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE))
            .expect("a save");
        assert!(looped.app.update(save.clone()).is_none());
        assert_eq!(looped.app.status.as_deref(), Some("saving Workout…"));
        looped.carry_out(save).await;
        assert_eq!(
            looped.edits(),
            [r#"update workout: {"rules":{"all":[{"contains":{"genre":"jazz"}}]}}"#]
        );
        assert_eq!(looped.app.status.as_deref(), Some("Workout saved"));
        assert!(!screen(&mut looped).contains("Smart playlist"));
        assert!(!looped.app.should_quit);

        // Unchanged, or left with Esc, nothing is written.
        looped.press('g').await;
        key(&mut looped, KeyCode::Char('s')).await;
        looped.press('g').await;
        key(&mut looped, KeyCode::Char('d')).await;
        // What the box covered is written again, covers included, which
        // the image protocols do not redraw by themselves.
        looped.app.repaint = crate::shell::Repaint::default();
        key(&mut looped, KeyCode::Esc).await;
        assert!(looped.app.repaint == crate::shell::Repaint::Wipe);
        assert_eq!(looped.edits().len(), 1);
        assert!(!screen(&mut looped).contains("Smart playlist"));

        // Rules that arrive over a question come up on top of it, and take
        // the keys until they are left.
        let read = looped.app.on_key(KeyCode::Char('g').into());
        looped.send(read);
        key(&mut looped, KeyCode::Char('D')).await;
        looped.carry_out(Action::Tick).await;
        key(&mut looped, KeyCode::Esc).await;
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("Smart playlist"), "{drawn}");
        assert!(drawn.contains("Delete \"Workout\"?"), "{drawn}");
        looped.app.prompt = None;

        // An answer for a session since left is another account's.
        let left = looped.app.session.clone().expect("signed in");
        let shelf = std::sync::Arc::clone(&looped.shelf);
        let again = crate::catalogue::Session::sample_with(shelf);
        looped.app.update(Action::SessionOpened(again));
        looped.app.update(Action::RulesRead {
            request: looped.app.form_asked,
            from: left,
            playlist: Box::default(),
        });
        assert!(!screen(&mut looped).contains("Smart playlist"));
    }

    #[tokio::test(start_paused = true)]
    async fn rules_asked_for_before_the_last_g_open_no_editor() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        // g on Workout, then on Mine, before either is read.
        for c in ['g', 'l', 'g'] {
            let asked = looped.app.on_key(KeyCode::Char(c).into());
            looped.send(asked);
        }
        // Up on Workout, it would turn into Mine's under what is typed.
        let first = looped.rx.recv().await;
        looped.send(first);
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("Smart playlist"), "{drawn}");
        looped.carry_out(Action::Tick).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Name      Mine"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn rules_that_arrive_after_shift_g_leave_what_is_typed_and_said_there_as_it_is() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        let read = looped.app.on_key(KeyCode::Char('g').into());
        looped.send(read);
        // G before the rules are read, which are waited for no longer.
        key(&mut looped, KeyCode::Char('G')).await;
        assert_eq!(looped.app.status, None);
        let enter = KeyCode::Enter;
        keys(&mut looped, &[enter, KeyCode::Char('s'), enter]).await;
        typed(&mut looped, "Fresh");
        looped.carry_out(Action::Tick).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Name      Fresh_"), "{drawn}");
        assert!(!drawn.contains("rock"), "{drawn}");
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("a smart playlist needs a name"));
    }

    #[tokio::test(start_paused = true)]
    async fn rules_that_arrive_while_a_search_is_typed_leave_it_whole_and_the_playlist_as_it_is() {
        // The rest of the name turned "all" into "any", and its s saved that.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        for c in ['g', 's'] {
            let asked = looped.app.on_key(KeyCode::Char(c).into());
            looped.send(asked);
        }
        typed(&mut looped, "jack ");
        let rules = looped.rx.recv().await;
        looped.send(rules);
        for c in "johnson".chars() {
            key(&mut looped, KeyCode::Char(c)).await;
        }
        let written = looped.edits();
        assert!(written.is_empty(), "{written:?}");
        let drawn = screen(&mut looped);
        assert!(drawn.contains("jack johnson"), "{drawn}");
        let said = looped.app.status.as_deref();
        assert_eq!(said, Some("g again opens the rules of Workout"));
    }

    #[tokio::test(start_paused = true)]
    async fn shift_g_makes_a_smart_playlist_and_g_gives_rules_to_your_own_alone() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        key(&mut looped, KeyCode::Char('G')).await;
        assert!(screen(&mut looped).contains("Smart playlist"));
        // Unnamed, it stays up and says why.
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('s')]).await;
        assert_eq!(
            looped.app.status.as_deref(),
            Some("a smart playlist needs a name")
        );
        assert!(screen(&mut looped).contains("Smart playlist"));
        key(&mut looped, KeyCode::Enter).await;
        typed(&mut looped, "Fresh");
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Down, KeyCode::Down]).await;
        key(&mut looped, KeyCode::Enter).await;
        typed(&mut looped, "Hey");
        key(&mut looped, KeyCode::Enter).await;
        let make = looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE))
            .expect("a save");
        assert!(looped.app.update(make.clone()).is_none());
        assert_eq!(looped.app.status.as_deref(), Some("making Fresh…"));
        looped.carry_out(make).await;
        let hey = r#"{"all":[{"is":{"title":"Hey"}}]}"#;
        assert_eq!(looped.edits(), [format!("create smart Fresh: {hey}")]);
        assert_eq!(looped.app.status.as_deref(), Some("Fresh made"));

        // Mine is ordinary: its blank condition, typed into, fills it.
        looped.press('l').await;
        looped.press('g').await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("title        is                   \"\""),
            "{drawn}"
        );
        keys(&mut looped, &[KeyCode::Down, KeyCode::Down, KeyCode::Enter]).await;
        typed(&mut looped, "Hey");
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('s')]).await;
        assert_eq!(
            looped.edits()[1],
            r#"update mine: {"rules":{"all":[{"is":{"title":"Hey"}}]}}"#
        );
        assert_eq!(looped.app.status.as_deref(), Some("Mine saved"));

        // Theirs is not one to change.
        looped.press('l').await;
        assert!(looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE))
            .is_none());
        assert_eq!(
            looped.app.status.as_deref(),
            Some("not one of your playlists")
        );
        assert!(!screen(&mut looped).contains("Smart playlist"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_of_the_rules_editor_is_said_in_its_box_which_covers_the_status_line() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        // Eleven conditions, which take every row of a short terminal.
        keys(&mut looped, &[KeyCode::Char('G'), KeyCode::Enter]).await;
        keys(&mut looped, &[KeyCode::Char('a'); 10]).await;
        key(&mut looped, KeyCode::Char('s')).await;
        let drawn = screen_of(&mut looped, 24);
        assert!(drawn.contains("a smart playlist needs a name"), "{drawn}");
        // Named, they lack a value: a refusal longer than the box is wide,
        // whose second line takes its room from the rows, not the help.
        keys(&mut looped, &[KeyCode::Up; 12]).await;
        key(&mut looped, KeyCode::Enter).await;
        typed(&mut looped, "Fresh");
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('s')]).await;
        let drawn = screen_of(&mut looped, 24);
        for shown in ["nothing to test yet", "│ d ", "s save  Esc leave"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
        // The next key takes it down, and what the box no longer covers is
        // written again: a cover there is a cell the diff skips.
        looped.app.repaint = crate::shell::Repaint::default();
        key(&mut looped, KeyCode::Enter).await;
        let drawn = screen_of(&mut looped, 24);
        assert!(!drawn.contains("nothing to test yet"), "{drawn}");
        assert!(looped.app.repaint == crate::shell::Repaint::Redraw);
        // So it is for a condition taken out, and not for a letter typed,
        // which would send every cover under the box again.
        looped.app.repaint = crate::shell::Repaint::default();
        typed(&mut looped, "n");
        assert!(looped.app.repaint == crate::shell::Repaint::None);
        keys(&mut looped, &[KeyCode::Esc, KeyCode::Char('d')]).await;
        assert!(looped.app.repaint == crate::shell::Repaint::Redraw);
    }

    #[tokio::test(start_paused = true)]
    async fn g_and_shift_g_say_why_where_the_service_fills_no_such_playlist() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let status = |looped: &mut Looped, code| {
            let asked = looped.app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
            assert!(asked.is_none(), "{asked:?}");
            assert!(!screen(looped).contains("Smart playlist"));
            looped.app.status.take()
        };
        // Plex fills its own smart playlists from rules, but turns no
        // ordinary one into one.
        let mut looped = Looped::signed_in(smart(false), Section::Playlists).await;
        looped.press('l').await;
        assert_eq!(
            status(&mut looped, KeyCode::Char('g')).as_deref(),
            Some("this server turns no ordinary playlist into a smart one")
        );
        looped.press('h').await;
        looped.press('g').await;
        assert!(screen(&mut looped).contains("Smart playlist"));

        let ordinary = crate::catalogue::Shelf {
            rules: None,
            ..smart(true)
        };
        let mut looped = Looped::signed_in(ordinary, Section::Playlists).await;
        for code in [KeyCode::Char('G'), KeyCode::Char('g')] {
            assert_eq!(
                status(&mut looped, code).as_deref(),
                Some(crate::catalogue::NO_SMART_PLAYLISTS)
            );
        }
    }

    /// The editor up on a new playlist called `name`, of the tracks titled
    /// Hey, and what `s` asks for there.
    async fn new_rules(looped: &mut Looped, name: &str) -> Option<Action> {
        key(looped, KeyCode::Char('G')).await;
        typed(looped, name);
        keys(looped, &[KeyCode::Enter, KeyCode::Down, KeyCode::Down]).await;
        key(looped, KeyCode::Enter).await;
        typed(looped, "Hey");
        key(looped, KeyCode::Enter).await;
        looped.app.on_key(KeyCode::Char('s').into())
    }

    const HEY: &str = "title        is                   \"Hey\"";

    #[tokio::test(start_paused = true)]
    async fn rules_the_server_refuses_stay_in_the_editor_with_the_reason() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        let save = new_rules(&mut looped, "locked").await;
        looped.carry_out_refused(save.expect("a save")).await;
        // Said in the editor too, which stays once the status line is empty.
        looped.app.status = None;
        let drawn = screen(&mut looped);
        for shown in ["Name      locked", HEY, "the server refused locked"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
        // Given another name, it is made, and the editor goes.
        keys(&mut looped, &[KeyCode::Up, KeyCode::Up, KeyCode::Enter]).await;
        keys(&mut looped, &[KeyCode::Backspace; 6]).await;
        typed(&mut looped, "Fresh");
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('s')]).await;
        let hey = r#"{"all":[{"is":{"title":"Hey"}}]}"#;
        assert_eq!(looped.edits(), [format!("create smart Fresh: {hey}")]);
        assert!(!screen(&mut looped).contains("Smart playlist"));

        // So it goes for a playlist changed.
        let mut shelf = smart(true);
        shelf.playlists[1].id = music::ItemId::provider("locked");
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        looped.press('l').await;
        looped.press('g').await;
        keys(&mut looped, &[KeyCode::Down, KeyCode::Down, KeyCode::Enter]).await;
        typed(&mut looped, "Hey");
        key(&mut looped, KeyCode::Enter).await;
        let save = looped.app.on_key(KeyCode::Char('s').into());
        looped.carry_out_refused(save.expect("a save")).await;
        looped.app.status = None;
        let drawn = screen(&mut looped);
        for shown in ["Name      Mine", HEY, "the server refused locked"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_of_the_rules_under_way_takes_no_key_but_esc_and_its_answer_is_no_other_save_s()
    {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        let save = new_rules(&mut looped, "locked").await;
        looped.send(save);
        // "saving…" takes one line, and what it stands in for may take more.
        assert!(looped.app.repaint == crate::shell::Repaint::Redraw);
        key(&mut looped, KeyCode::Char('d')).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains(HEY), "{drawn}");
        assert!(drawn.contains("saving "), "{drawn}");
        key(&mut looped, KeyCode::Esc).await;
        assert!(!screen(&mut looped).contains("Smart playlist"));

        // Refused once the editor is up on another save, which it says
        // nothing of.
        let save = new_rules(&mut looped, "Fresh").await;
        looped.send(save);
        let refused = looped.rx.recv().await;
        looped.send(refused);
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Name      Fresh"), "{drawn}");
        assert!(drawn.contains("saving "), "{drawn}");
        looped.app.repaint = crate::shell::Repaint::default();
        looped.carry_out_refused(Action::Tick).await;
        assert!(!screen(&mut looped).contains("Smart playlist"));
        assert!(looped.app.repaint == crate::shell::Repaint::Wipe);
        assert_eq!(looped.app.status.as_deref(), Some("Fresh made"));
    }

    #[tokio::test(start_paused = true)]
    async fn rules_saved_once_signed_out_stay_in_the_editor_and_a_save_that_signs_out_closes_it() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        let save = new_rules(&mut looped, "Fresh").await;
        let session = looped.app.session.take();
        looped.carry_out_refused(save.expect("a save")).await;
        let drawn = screen(&mut looped);
        for shown in ["Name      Fresh", HEY, "not signed in"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
        // The sign-in screen has the keyboard then, not the editor.
        looped.app.session = session;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        let save = looped.app.on_key(KeyCode::Char('s').into());
        looped.carry_out_refused(save.expect("a save")).await;
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("Smart playlist"), "{drawn}");
        assert!(drawn.contains("your session expired"), "{drawn}");

        // One up on what it says of a rule, with nothing sent, stays.
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        key(&mut looped, KeyCode::Char('G')).await;
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('s')]).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out_refused(Action::LoadFavourites).await;
        assert!(looped.app.session.is_none());
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Smart playlist"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn rules_refused_with_a_session_opened_again_stay_in_the_editor_to_be_saved_on_it() {
        // The editor went as if they were saved, and all that was typed.
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(smart(true), Section::Playlists).await;
        keeping(&mut looped, Kept::default()).await;
        let save = new_rules(&mut looped, "Fresh").await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out_refused(save.expect("a save")).await;
        let drawn = screen(&mut looped);
        for shown in ["Name      Fresh", HEY, "not authorized"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
        key(&mut looped, KeyCode::Char('s')).await;
        let hey = r#"{"all":[{"is":{"title":"Hey"}}]}"#;
        assert_eq!(looped.edits(), [format!("create smart Fresh: {hey}")]);
        assert!(!screen(&mut looped).contains("Smart playlist"));
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sonora-tui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        dir
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_given_to_a_playlist_shows_on_its_card_and_its_heading_and_none_takes_it_off() {
        use crate::shell::playlistedit::Edit;
        let shelf = crate::catalogue::Shelf {
            files: true,
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("mine"),
                name: "Mine".into(),
                owned: true,
                ..Default::default()
            }],
            tracks: [("mine".to_owned(), Vec::new())].into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        // Opened with a cover the listing does not have, as from a search.
        looped.app.open = Some(crate::shell::OpenCollection {
            title: "Mine".into(),
            subtitle: String::new(),
            detail: String::new(),
            cover: Some("https://covers.test/found.jpg".into()),
            round_cover: false,
            came_from: Section::Playlists,
            request: crate::shell::RequestId::default(),
            target: Some(crate::shell::Collection::Playlist("mine".into())),
            owner: None,
            people: None,
        });
        let heading = |looped: &Looped| looped.app.open.as_ref().and_then(|o| o.cover.clone());
        let card = |looped: &Looped| {
            let mine = looped.app.playlists.iter().find(|p| p.uuid == "mine");
            mine.and_then(|p| p.cover.clone())
        };
        // An edit of anything else leaves the heading's cover alone.
        let renamed = Edit::Rename {
            uuid: "mine".into(),
            name: "Mine".into(),
        };
        looped.carry_out(Action::Edit(renamed)).await;
        let found = Some("https://covers.test/found.jpg".to_string());
        assert_eq!(heading(&looped), found, "a rename keeps it");
        let dir = scratch("cover");
        let sleeve = dir.join("sleeve.png");
        let picture = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0; 24]].concat();
        std::fs::write(&sleeve, &picture).expect("a picture");
        let given = |before: Option<String>| Edit::Cover {
            uuid: "mine".into(),
            image: Some(sleeve.clone()),
            before,
        };
        looped.carry_out(Action::Edit(given(found))).await;
        let told = "file:///covers/mine-32.jpg".to_string();
        assert_eq!(looped.edits()[1], format!("cover mine: {told}"));
        assert_eq!(looped.app.status.as_deref(), Some("cover set"));
        assert_eq!(card(&looped), Some(told.clone()));
        assert_eq!(heading(&looped), Some(told.clone()), "the heading shows it");
        // Told the cover it showed before, the picture itself shows,
        // whatever the service lists.
        looped.carry_out(Action::Edit(given(Some(told)))).await;
        let itself = Some(format!("file://{}", sleeve.display()));
        assert_eq!(card(&looped), itself);
        assert_eq!(heading(&looped), itself);
        let taken = Edit::Cover {
            uuid: "mine".into(),
            image: None,
            before: itself,
        };
        looped.carry_out(Action::Edit(taken)).await;
        assert_eq!(looped.edits()[3], "cover mine: off");
        assert_eq!(looped.app.status.as_deref(), Some("cover taken off"));
        assert_eq!(card(&looped), None);
        assert_eq!(heading(&looped), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_given_where_the_service_s_own_showed_is_the_listener_s_until_it_is_taken_off()
    {
        use crate::shell::playlistedit::Edit;
        use music::CoverOrigin::{Own, Provider};
        // The listing goes on saying the cover is the service's own.
        let shelf = crate::catalogue::Shelf {
            files: true,
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("mine"),
                name: "Mine".into(),
                owned: true,
                cover_origin: Provider,
                ..Default::default()
            }],
            tracks: [("mine".to_owned(), Vec::new())].into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let origin = |looped: &Looped| {
            let mine = looped.app.playlists.iter().find(|p| p.uuid == "mine");
            mine.map(|p| p.cover_origin.clone())
        };
        assert_eq!(origin(&looped), Some(Provider));
        let dir = scratch("own-cover");
        let sleeve = dir.join("sleeve.png");
        let picture = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0; 24]].concat();
        std::fs::write(&sleeve, &picture).expect("a picture");
        let cover = |image| Edit::Cover {
            uuid: "mine".into(),
            image,
            before: None,
        };
        looped.carry_out(Action::Edit(cover(Some(sleeve)))).await;
        assert_eq!(origin(&looped), Some(Own { fallback: None }));
        looped.carry_out(Action::Edit(cover(None))).await;
        assert_eq!(origin(&looped), Some(Provider));
        // A replace that fails may have reached the service all the same.
        let missing = cover(Some(dir.join("missing.png")));
        looped.carry_out_refused(Action::Edit(missing)).await;
        assert!(looped.app.status.is_some(), "the refusal is said");
        assert_eq!(origin(&looped), Some(music::CoverOrigin::Unknown));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_the_service_does_not_name_shows_as_the_picture_itself() {
        use crate::shell::playlistedit::Edit;
        let shelf = crate::catalogue::Shelf {
            files: true,
            covers_unsaid: true,
            ..Default::default()
        };
        let session = crate::catalogue::Session::sample_with(std::sync::Arc::new(shelf));
        let dir = scratch("unsaid-cover");
        let sleeve = dir.join("sleeve.png");
        let picture = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0; 24]].concat();
        std::fs::write(&sleeve, &picture).expect("a picture");
        let given = Edit::Cover {
            uuid: "mine".into(),
            image: Some(sleeve.clone()),
            before: Some("https://covers.test/old.jpg".into()),
        };
        let done = super::apply_edit(&session, given).await.expect("taken");
        let itself = format!("file://{}", sleeve.display());
        let shown = super::Covered {
            shows: Some(itself),
            given: true,
        };
        assert_eq!(done.cover, Some(shown));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cover_that_is_no_picture_or_no_file_is_refused_before_the_service_hears_of_it() {
        use crate::shell::playlistedit::Edit;
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            files: true,
            ..Default::default()
        });
        let session = crate::catalogue::Session::sample_with(std::sync::Arc::clone(&shelf));
        let dir = scratch("not-a-cover");
        let words = dir.join("notes.png");
        std::fs::write(&words, "not a picture").expect("a text");
        // A pipe would hold the open until something wrote to it. Made here,
        // not by the mkfifo program: a process starting holds a copy of every
        // file open in this one, and with it the lock another test let go of.
        #[cfg(unix)]
        let pipe = Some({
            use std::os::unix::ffi::OsStrExt;
            let pipe = dir.join("pipe.png");
            let path = std::ffi::CString::new(pipe.as_os_str().as_bytes()).expect("a path");
            // SAFETY: `path` ends in a nul and outlives the call.
            let made = unsafe { libc::mkfifo(path.as_ptr(), 0o600) };
            assert_eq!(made, 0, "a pipe");
            (pipe, "the file cannot be read")
        });
        #[cfg(not(unix))]
        let pipe = None;
        let refusals = [
            (words, "the file is not a picture Sonora can read"),
            (dir.join("missing.png"), "the file cannot be read"),
            (dir.clone(), "the file cannot be read"),
        ]
        .into_iter()
        .chain(pipe);
        for (path, why) in refusals {
            let cover = Edit::Cover {
                uuid: "mine".into(),
                image: Some(path.clone()),
                before: None,
            };
            let asked = super::apply_edit(&session, cover);
            let wait = std::time::Duration::from_secs(5);
            let answered = tokio::time::timeout(wait, asked).await.expect("answered");
            let refused = answered.expect_err("refused");
            assert_eq!(refused.to_string(), format!("{}: {why}", path.display()));
        }
        assert!(
            shelf.edits.lock().expect("edits").is_empty(),
            "nothing sent"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_added_to_a_playlist_leaves_its_heart_to_the_listing() {
        // The playlist is listed already: a track in or out says nothing of
        // whether it stays in the library.
        use crate::shell::playlistedit::{Addable, Edit};
        let _plain = crate::shell::icons::Fixed::at(false);
        let shelf = crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("mine"),
                name: "Mine".into(),
                ..Default::default()
            }],
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let add = Edit::AddTo {
            uuid: "mine".into(),
            title: "Mine".into(),
            what: Addable::Track(crate::domain::TrackId::from("9")),
        };
        looped.carry_out(Action::Edit(add)).await;
        assert_eq!(looped.edits(), ["add 9 to mine"]);

        // Then taken out of the library on another device.
        let session = looped.app.session.clone().expect("signed in");
        let listed = crate::library::FavouriteIds {
            playlists: Some(Vec::new()),
            asked: session.ask(),
            ..Default::default()
        };
        looped.carry_out(Action::FavouriteIdsLoaded(listed)).await;
        assert_eq!(looped.hearts(&["Mine"]), [hearted("Mine", false)]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_folders_are_read_with_the_playlists_at_sign_in_and_again_after_an_edit() {
        use music::OutlineEntry::{Folder, Playlist};
        let _plain = crate::shell::icons::Fixed::at(false);
        let id = |text: &str| music::ItemId::provider(text);
        let playlist = |text: &str, name: &str| music::Playlist {
            id: id(text),
            name: name.into(),
            ..Default::default()
        };
        let moods = music::PlaylistFolder {
            id: id("f1"),
            name: "Moods".into(),
            entries: vec![Playlist(id("p2"))],
        };
        let shelf = crate::catalogue::Shelf {
            playlists: vec![playlist("p1", "Road"), playlist("p2", "Rain")],
            outline: Some(vec![Playlist(id("p1")), Folder(moods)].into()),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        let read = |looped: &Looped| {
            let listed = looped.shelf.listed.lock().expect("listed");
            listed.iter().filter(|l| *l == "the outline").count()
        };
        assert_eq!(read(&looped), 1);
        let drawn = self::screen(&mut looped);
        assert!(drawn.find("Moods") < drawn.find("Road"), "{drawn}");
        assert!(!drawn.contains("Rain"), "{drawn}");

        let delete = crate::shell::playlistedit::Edit::Delete { uuid: "p1".into() };
        looped.carry_out(Action::Edit(delete)).await;
        assert_eq!(read(&looped), 2);
    }

    /// Road at the top and Moods, holding Rain, whose tracks the service
    /// gives, and Dusk, which it fails to read.
    fn moods() -> crate::catalogue::Shelf {
        use music::OutlineEntry::{Folder, Playlist};
        let id = |text: &str| music::ItemId::provider(text);
        let playlist = |text: &str, name: &str| music::Playlist {
            id: id(text),
            name: name.into(),
            ..Default::default()
        };
        let moods = music::PlaylistFolder {
            id: id("f1"),
            name: "Moods".into(),
            entries: vec![Playlist(id("p2")), Playlist(id("p4"))],
        };
        let track = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Track {id}"),
            playable: true,
            ..Default::default()
        };
        crate::catalogue::Shelf {
            playlists: vec![
                playlist("p1", "Road"),
                playlist("p2", "Rain"),
                playlist("p4", "Dusk"),
            ],
            outline: Some(vec![Playlist(id("p1")), Folder(moods)].into()),
            tracks: [
                ("p1".to_string(), vec![track("1")]),
                ("p2".to_string(), vec![track("2"), track("3")]),
            ]
            .into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        }
    }

    /// The shelf's folder Moods with `entry` filed in it last, as the
    /// service lists it.
    fn file_in_moods(looped: &Looped, entry: &str) {
        let folders = looped.shelf.outline.as_ref().expect("folders");
        let mut outline = folders.lock().expect("outline");
        if let Some(music::OutlineEntry::Folder(moods)) = outline.get_mut(1) {
            let id = music::ItemId::provider(entry);
            moods.entries.push(music::OutlineEntry::Playlist(id));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_deleted_has_what_it_holds_moved_up_first_even_what_only_the_service_lists() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        // Filed since the folders were read, elsewhere.
        file_in_moods(&looped, "p5");
        let delete = crate::shell::folderedit::FolderEdit::Delete {
            id: "f1".into(),
            name: "Moods".into(),
        };
        looped.carry_out(Action::EditFolders(delete)).await;
        let written = [
            "move p2 to the top",
            "move p4 to the top",
            "move p5 to the top",
            "delete folder f1",
        ];
        assert_eq!(looped.edits(), written);
        assert_eq!(looped.app.status.as_deref(), Some("folder deleted"));
        // Shown at once, though the service's listing has not caught up.
        let drawn = self::screen(&mut looped);
        assert!(!drawn.contains("Moods"), "{drawn}");
        assert!(drawn.contains("Rain") && drawn.contains("Dusk"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_deleted_inside_another_leaves_what_it_held_in_the_folder_around_it() {
        let playlist = |id: &str| music::OutlineEntry::Playlist(music::ItemId::provider(id));
        let folder = |id: &str, name: &str, entries| {
            let (id, name) = (music::ItemId::provider(id), name.into());
            music::OutlineEntry::Folder(music::PlaylistFolder { id, name, entries })
        };
        let calm = folder("f2", "Calm", vec![playlist("p4")]);
        let around = folder("f1", "Moods", vec![calm, playlist("p2")]);
        let shelf = crate::catalogue::Shelf {
            outline: Some(vec![playlist("p1"), around].into()),
            ..moods()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        // Into Moods, where Calm comes first.
        looped.press('h').await;
        looped.press_code(KeyCode::Enter).await;
        keys(&mut looped, &['D', 'y'].map(KeyCode::Char)).await;
        assert_eq!(looped.edits(), ["move p4 into f1", "delete folder f2"]);
        let drawn = self::screen(&mut looped);
        assert!(!drawn.contains("Calm"), "{drawn}");
        assert!(drawn.contains("Rain") && drawn.contains("Dusk"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_deleted_leaves_alone_a_playlist_just_moved_out_of_it() {
        use crate::shell::folderedit::FolderEdit;
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        let moved = FolderEdit::Create {
            name: "Calm".into(),
            parent: None,
            filing: Some(crate::library::outline::Entry::Playlist("p2".into())),
        };
        looped.carry_out(Action::EditFolders(moved)).await;
        // The service goes on listing Rain in Moods, as Apple Music's does
        // for minutes.
        let delete = FolderEdit::Delete {
            id: "f1".into(),
            name: "Moods".into(),
        };
        looped.carry_out(Action::EditFolders(delete)).await;
        let written = [
            "create folder Calm at the top",
            "move p2 into Calm",
            "move p4 to the top",
            "delete folder f1",
        ];
        assert_eq!(looped.edits(), written);
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_made_shows_at_once_though_the_service_does_not_list_it_yet() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        let create = crate::shell::folderedit::FolderEdit::Create {
            name: "Spare".into(),
            parent: None,
            filing: None,
        };
        looped.carry_out(Action::EditFolders(create)).await;
        assert_eq!(looped.edits(), ["create folder Spare at the top"]);
        assert_eq!(looped.app.status.as_deref(), Some("folder created"));
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Spare"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_moved_or_a_folder_filed_in_a_new_one_shows_there_at_once() {
        use crate::library::outline::Entry;
        use crate::shell::folderedit::FolderEdit;
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        let moved = FolderEdit::Move {
            entry: Entry::Playlist("p1".into()),
            title: "Road".into(),
            folder: Some("f1".into()),
            into: Some("Moods".into()),
        };
        looped.carry_out(Action::EditFolders(moved)).await;
        assert_eq!(looped.edits(), ["move p1 into f1"]);
        assert_eq!(looped.app.status.as_deref(), Some("moved to Moods"));
        let drawn = self::screen(&mut looped);
        assert!(!drawn.contains("Road"), "{drawn}");

        let filed = FolderEdit::Create {
            name: "Spare".into(),
            parent: None,
            filing: Some(Entry::Folder("f1".into())),
        };
        looped.carry_out(Action::EditFolders(filed)).await;
        let written = [
            "create folder Spare at the top",
            "move folder f1 into Spare",
        ];
        assert_eq!(looped.edits()[1..], written);
        assert_eq!(looped.app.status.as_deref(), Some("moved to Spare"));
        let drawn = self::screen(&mut looped);
        assert!(
            drawn.contains("Spare") && !drawn.contains("Moods"),
            "{drawn}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn n_in_a_folder_makes_the_playlist_there_though_the_service_lists_it_at_the_top() {
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        let session = looped.app.session.clone().expect("signed in");
        let older = session.favourite_ids().await;
        looped.press('h').await;
        looped.press_code(KeyCode::Enter).await;
        // N opens the prompt, which takes the name.
        typed(&mut looped, "NSpare");
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(looped.edits(), ["create Spare", "move Spare into f1"]);
        assert_eq!(looped.app.status.as_deref(), Some("created Spare in Moods"));
        // The playlists and the hearts as a service slow to show the new
        // one draws them: listed at the top, and no favourite yet.
        let mut spare = looped.app.playlists[0].clone();
        (spare.uuid, spare.title) = ("Spare".into(), "Spare".into());
        let mut listed = looped.app.playlists.clone();
        listed.push(spare);
        looped.carry_out(Action::PlaylistsLoaded(listed)).await;
        looped.carry_out(Action::FavouriteIdsLoaded(older)).await;
        looped.app.status = None;
        let drawn = self::screen(&mut looped);
        assert!(drawn.contains("Rain"), "{drawn}");
        assert_eq!(looped.hearts(&["Spare"]), [hearted("Spare", true)]);
    }

    /// What the loop is told of an edit, in a word or two.
    fn in_words(told: Action) -> String {
        match told {
            Action::FoldersEdited { changes, said, .. } => {
                format!("{} taken, {}", changes.len(), said.unwrap_or_default())
            }
            Action::PlaylistEdited { message, .. } => message,
            Action::RemovalRefused { uuid, why } => format!("{uuid} refused: {why}"),
            Action::Error(e) => format!("error: {e}"),
            Action::FromSession { answer, .. } => match *answer {
                Action::SessionExpired => "expired".into(),
                Action::PlaylistsLoaded(_) => "playlists".into(),
                Action::FavouriteIdsLoaded(_) => "hearts".into(),
                other => format!("{other:?}"),
            },
            Action::OutlineLoaded { .. } => "folders".into(),
            other => format!("{other:?}"),
        }
    }

    /// Everything the loop was told by now, in words.
    fn all_told(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Action>) -> Vec<String> {
        let told = std::iter::from_fn(|| rx.try_recv().ok());
        told.map(in_words).collect()
    }

    /// What a write to the folders sends back, one word each, once it is
    /// done.
    async fn folder_write_sent(
        looped: &Looped,
        edit: crate::shell::folderedit::FolderEdit,
    ) -> Vec<String> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        super::edit_folders(&looped.app, edit, &tx);
        drop(tx);
        let mut sent = Vec::new();
        let all = async {
            while let Some(action) = rx.recv().await {
                sent.push(in_words(action));
            }
        };
        let done = tokio::time::timeout(std::time::Duration::from_secs(5), all).await;
        done.expect("in time");
        sent
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_made_in_a_folder_is_read_again_with_the_folders_even_when_it_stayed_out() {
        let looped = Looped::signed_in(moods(), Section::Playlists).await;
        let made = |name: &str| crate::shell::folderedit::FolderEdit::NewPlaylist {
            name: name.into(),
            folder: "f1".into(),
            into: "Moods".into(),
        };
        let sent = folder_write_sent(&looped, made("Spare")).await;
        let taken = "1 taken, created Spare in Moods";
        assert_eq!(sent, [taken, "playlists", "folders", "hearts"]);
        let sent = folder_write_sent(&looped, made("stuck")).await;
        let refused = "error: stuck made, left out of Moods: the service refused to move stuck";
        assert_eq!(
            sent,
            ["0 taken, ", refused, "playlists", "folders", "hearts"]
        );
        // A session the service no longer takes reads nothing more.
        let sent = folder_write_sent(&looped, made("expired")).await;
        assert_eq!(sent.len(), 3, "{sent:?}");
        assert!(
            sent[1].contains("not authorized") && sent[2] == "AskRefused",
            "{sent:?}"
        );
        let written = [
            "create Spare",
            "move Spare into f1",
            "create stuck",
            "create expired",
        ];
        assert_eq!(looped.edits(), written);
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_made_that_cannot_take_what_was_to_go_in_it_is_said_to_be_made() {
        let looped = Looped::signed_in(moods(), Section::Playlists).await;
        let stuck = crate::library::outline::Entry::Playlist("stuck".into());
        let filed = crate::shell::folderedit::FolderEdit::Create {
            name: "Spare".into(),
            parent: None,
            filing: Some(stuck),
        };
        let sent = folder_write_sent(&looped, filed).await;
        let refused = "error: Spare made, but nothing was moved into it: \
                       the service refused to move stuck";
        assert_eq!(sent, ["1 taken, ", refused, "folders"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_write_refused_part_way_keeps_what_was_taken_and_reads_the_folders_again() {
        let looped = Looped::signed_in(moods(), Section::Playlists).await;
        file_in_moods(&looped, "stuck");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let delete = crate::shell::folderedit::FolderEdit::Delete {
            id: "f1".into(),
            name: "Moods".into(),
        };
        super::edit_folders(&looped.app, delete, &tx);
        let mut sent = Vec::new();
        while sent.len() < 3 {
            let next = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv());
            sent.push(next.await.expect("in time").expect("sent"));
        }
        let place = |id: &str| crate::library::outline::Change::Place {
            entry: crate::library::outline::Entry::Playlist(id.into()),
            folder: None,
        };
        let taken = matches!(
            &sent[0],
            Action::FoldersEdited { changes, said: None, .. } if *changes == [place("p2"), place("p4")]
        );
        assert!(taken, "{:?}", sent[0]);
        let refused = matches!(&sent[1], Action::Error(e) if e.contains("refused to move stuck"));
        assert!(refused, "{:?}", sent[1]);
        assert!(
            matches!(sent[2], Action::OutlineLoaded { .. }),
            "{:?}",
            sent[2]
        );
        assert_eq!(looped.edits(), ["move p2 to the top", "move p4 to the top"]);
    }

    #[tokio::test(start_paused = true)]
    async fn z_in_a_folder_plays_the_tracks_of_every_playlist_inside_leaving_out_one_that_fails() {
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        looped.press('h').await;
        looped.press_code(KeyCode::Enter).await;
        looped.press('z').await;
        let mut queued: Vec<_> = looped
            .app
            .queue
            .entries()
            .iter()
            .map(|(t, _)| t.title.clone())
            .collect();
        queued.sort();
        assert_eq!(queued, ["Track 2", "Track 3"]);
        let playing = looped
            .app
            .now_playing
            .track
            .as_ref()
            .map(|t| t.title.clone());
        assert!(
            playing.as_ref().is_some_and(|t| queued.contains(t)),
            "{playing:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn z_in_a_folder_whose_playlists_cannot_be_read_says_why_and_not_that_it_is_empty() {
        let id = music::ItemId::provider;
        let failed = "a sample session has no service behind it";
        for (inside, why) in [("p2", failed), ("stalled", "no answer in time")] {
            let folder = music::PlaylistFolder {
                id: id("f1"),
                name: "Moods".into(),
                entries: vec![music::OutlineEntry::Playlist(id(inside))],
            };
            let rain = music::Playlist {
                id: id(inside),
                name: "Rain".into(),
                ..Default::default()
            };
            let shelf = crate::catalogue::Shelf {
                playlists: vec![rain],
                outline: Some(vec![music::OutlineEntry::Folder(folder)].into()),
                tracks: Default::default(),
                ..moods()
            };
            let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
            looped.press_code(KeyCode::Enter).await;
            looped.press('z').await;
            // As long as one that never answers is waited for.
            tokio::time::sleep(super::QUEUE_FETCH_LIMIT).await;
            looped.carry_out(Action::Tick).await;
            let drawn = screen(&mut looped);
            let said = format!("Moods could not be read: {why}");
            assert!(drawn.contains(&said), "{said}\n{drawn}");
            assert!(looped.app.queue.is_empty());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn z_in_a_folder_refused_for_an_expired_session_signs_out_and_plays_nothing_of_it() {
        // The refusal alone was said, and z met it again. Of Rain, read
        // ahead as the cursor rests on its card, the songs would only stop
        // what plays: the service refuses them as well.
        for read_ahead in [false, true] {
            let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
            looped.press('h').await;
            looped.press_code(KeyCode::Enter).await;
            if read_ahead {
                rested(&mut looped).await;
            }
            looped.shelf.expired.store(true, Ordering::Relaxed);
            looped.press('z').await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains("your session expired"), "{drawn}");
            assert_eq!(played(&looped), [""; 0], "Rain read ahead: {read_ahead}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_asked_for_with_no_session_is_answered_and_not_said_to_be_empty() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let asked = crate::shell::RequestId(3);
        let mut app = App {
            gathering: Some(asked),
            ..App::default()
        };
        super::gather_folder(&app, asked, "Moods", &["p1".into()], &tx);
        app.update(rx.try_recv().expect("answered"));
        let said = "Moods could not be read: not signed in";
        assert_eq!(app.status.as_deref(), Some(said));
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_the_listener_starts_while_a_folder_is_read_wins_over_it() {
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        looped.press('h').await;
        looped.press_code(KeyCode::Enter).await;
        // Nothing awaited from here to the start: the folder's playlists
        // are read only once the test yields, after the listener's start.
        let (app, out, fetched) = (&mut looped.app, &looped.out, &mut looped.fetched);
        let z = app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
        super::settle(app, z, out, fetched);
        let own = crate::domain::Track::sample("Own", "A", Duration::from_secs(60));
        app.open = Some(crate::shell::OpenCollection {
            target: Some(crate::shell::Collection::Playlist("p1".into())),
            ..app.open.clone().expect("open")
        });
        app.tracks = vec![own];
        super::settle(app, Some(Action::ActivateSelection), out, fetched);
        assert_eq!(app.status, None, "the folder is not waited for");
        looped.carry_out(Action::Tick).await;
        let queued: Vec<_> = looped
            .app
            .queue
            .entries()
            .iter()
            .map(|(t, _)| t.title.clone())
            .collect();
        assert_eq!(queued, ["Own"]);
        let playing = looped
            .app
            .now_playing
            .track
            .as_ref()
            .map(|t| t.title.clone());
        assert_eq!(playing.as_deref(), Some("Own"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_picked_in_the_queue_while_a_folder_is_read_wins_over_it() {
        let mut looped = Looped::signed_in(moods(), Section::Playlists).await;
        looped.press('h').await;
        looped.press_code(KeyCode::Enter).await;
        let songs = ["One", "Two"].map(|title| crate::domain::Track {
            id: crate::domain::TrackId(title.into()),
            ..crate::domain::Track::sample(title, "A", Duration::from_secs(60))
        });
        looped.app.queue = crate::playback::Queue::new(songs.to_vec(), 0);
        // Read once the test yields, as above, after the jump.
        let (app, out, fetched) = (&mut looped.app, &looped.out, &mut looped.fetched);
        let jump = [KeyCode::Char('Q'), KeyCode::Char('j'), KeyCode::Enter];
        for code in [KeyCode::Char('z')].into_iter().chain(jump) {
            let asked = app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
            super::settle(app, asked, out, fetched);
        }
        assert_eq!(app.status, None, "the folder is not waited for");
        looped.carry_out(Action::Tick).await;
        let read = looped.shelf.read.lock().expect("read").clone();
        assert_eq!(read, ["playlist p2", "playlist p4"], "the folder was read");
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("One") && !drawn.contains("Track 2"),
            "{drawn}"
        );
        assert!(looped.bar().contains("Two"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_made_or_deleted_here_is_hearted_so_whatever_an_older_reading_says() {
        // Each edit reads the hearts again, and a reading asked for before
        // it can land after.
        use crate::shell::playlistedit::Edit;
        let _plain = crate::shell::icons::Fixed::at(false);
        let shelf = crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("mine"),
                name: "Mine".into(),
                ..Default::default()
            }],
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        assert_eq!(looped.hearts(&["Mine"]), [hearted("Mine", true)]);
        let session = looped.app.session.clone().expect("signed in");
        let older = session.favourite_ids().await;
        let delete = Edit::Delete {
            uuid: "mine".into(),
        };
        looped.carry_out(Action::Edit(delete)).await;
        let create = Edit::Create {
            name: "Road".into(),
            then_add: None,
        };
        looped.carry_out(Action::Edit(create)).await;
        assert_eq!(looped.edits(), ["delete mine", "create Road"]);

        // The playlists drawn as a service slow to list the changes draws
        // them, the new one in: only the hearts tell the two apart.
        let mut road = looped.app.playlists[0].clone();
        (road.uuid, road.title) = ("Road".into(), "Road".into());
        let mut listed = looped.app.playlists.clone();
        listed.push(road);
        looped.carry_out(Action::PlaylistsLoaded(listed)).await;
        looped.carry_out(Action::FavouriteIdsLoaded(older)).await;
        let after = [hearted("Mine", false), hearted("Road", true)];
        assert_eq!(looped.hearts(&["Mine", "Road"]), after);
    }

    #[tokio::test(start_paused = true)]
    async fn the_albums_hearted_are_the_starred_even_where_the_section_lists_every_album() {
        // As the artists: the Albums section of a server or a folder of
        // files holds every album, and only the ones starred are hearted.
        let _plain = crate::shell::icons::Fixed::at(false);
        let album = |name: &str| music::Album {
            id: music::ItemId::provider(name.to_lowercase()),
            name: name.into(),
            ..Default::default()
        };
        let names = ["Ascension", "Blue Train", "Head Hunters"];
        let [first, second, third] = names;
        for (all_tracks, all_albums, before, asked, after) in [
            // A server's: every album, the second one starred.
            (
                Some(Vec::new()),
                names.map(album).to_vec(),
                vec![
                    hearted(first, false),
                    hearted(second, true),
                    hearted(third, false),
                ],
                "album ascension saved: true",
                vec![
                    hearted(first, true),
                    hearted(second, true),
                    hearted(third, false),
                ],
            ),
            // A service's whose library is the starred: the list is them.
            (
                None,
                Vec::new(),
                vec![hearted(second, true)],
                "album blue train saved: false",
                vec![hearted(second, false)],
            ),
        ] {
            let shelf = crate::catalogue::Shelf {
                saved_tracks: Some(Vec::new()),
                all_tracks,
                all_albums,
                saved_albums: Some(vec![album(second)].into()),
                ..Default::default()
            };
            let mut looped = Looped::signed_in(shelf, Section::Albums).await;
            assert_eq!(looped.hearts(&names), before);
            looped.press('F').await;
            assert_eq!(looped.edits(), [asked]);
            assert_eq!(looped.hearts(&names), after);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_stars_read_say_they_are_newer_than_a_reading_asked_for_before() {
        // So that one asked for before, landing after them, is dropped.
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        };
        let session = crate::catalogue::Session::sample_with(shelf.into());
        let before = session.ask();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        super::load_tracks(session.clone(), tx).await;
        let read = said_by(&session, rx.try_recv().expect("read"));
        assert!(
            matches!(read, Action::TracksLoaded { asked, .. } if asked > before),
            "{read:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn tracks_that_could_not_be_read_are_asked_for_again_as_they_are_gone_to() {
        let session = crate::catalogue::Session::sample();
        let mut app = App {
            session: Some(session.clone()),
            ..App::default()
        };
        let go = |app: &mut App, section| app.update(Action::GoToSection(section));
        assert!(go(&mut app, Section::Tracks).is_some());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        super::load_tracks(session, tx).await;
        while let Some(answer) = rx.recv().await {
            let mut next = Some(answer);
            while let Some(action) = next {
                next = app.update(action);
            }
        }
        go(&mut app, Section::Music);
        let asked = go(&mut app, Section::Tracks);
        assert!(
            matches!(asked, Some(Action::LoadList(Section::Tracks))),
            "{asked:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_starts_by_reading_every_list_it_draws() {
        // Each fetch is a task of its own, and a signed-in app missing one
        // would just show that section empty.
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let session = crate::catalogue::Session::sample_with(shelf.into());
        super::load_collection(session.clone(), false, tx);
        // The tasks hold the only senders: the channel closes once all
        // of them are done.
        let mut read = Vec::new();
        while let Some(action) = rx.recv().await {
            let named = format!("{:?}", said_by(&session, action));
            read.push(named[..named.find([' ', '(']).unwrap_or(named.len())].to_owned());
        }
        read.sort();
        assert_eq!(
            read,
            [
                "AlbumsLoaded",
                "ArtistsLoaded",
                "FavouriteIdsLoaded",
                "HomeLoaded",
                "PlaylistsLoaded",
                "TracksLoaded"
            ]
        );
    }

    /// Where the engine was told to seek since last asked.
    fn seeks(looped: &Looped) -> Vec<Duration> {
        let told = looped.commands.try_iter();
        told.filter_map(|cmd| match cmd {
            crate::playback::Cmd::Seek(to) => Some(to),
            _ => None,
        })
        .collect()
    }

    /// A service that marks m1 and m2 as made by AI, with the song "a"
    /// saved, the radio of "a", and the songs of the playlist "pl" and of
    /// the radio of its one song, m1.
    async fn marking(ai: bool) -> Looped {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song("a")]),
            tracks: [
                (
                    "radio of a".to_owned(),
                    vec![song("m1"), song("b"), song("m2")],
                ),
                ("pl".to_owned(), vec![song("m1")]),
                ("radio of m1".to_owned(), vec![song("c")]),
            ]
            .into(),
            marked: Some(vec!["m1".into(), "m2".into()]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.app.config.playback.ai = ai;
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn the_radios_opened_leave_out_the_songs_made_by_ai_where_they_are_not_allowed() {
        let looped = marking(true).await;
        let listed = |said: Vec<Action>| match said.as_slice() {
            [Action::CollectionLoaded { tracks, .. }] => {
                tracks.iter().map(|t| t.id.0.clone()).collect::<Vec<_>>()
            }
            other => panic!("not the tracks: {other:?}"),
        };
        let client = looped.app.session.clone().expect("signed in");
        let radio = crate::shell::Collection::Radio(crate::domain::TrackId("a".into()));
        let blend = crate::shell::Collection::CollectionRadio {
            seed: music::RadioSeed::Playlist,
            id: "pl".into(),
        };
        for (skip_ai, of_a, of_pl) in [
            (true, &["b"][..], &["c"][..]),
            (false, &["m1", "b", "m2"], &["m1", "c"]),
        ] {
            let said =
                super::opened(&client, &radio, "", crate::shell::RequestId(7), skip_ai).await;
            assert_eq!(listed(said), of_a, "skipping AI: {skip_ai}");
            let said =
                super::opened(&client, &blend, "", crate::shell::RequestId(7), skip_ai).await;
            assert_eq!(listed(said), of_pl, "skipping AI: {skip_ai}");
        }
    }

    /// A Sonora Sessions server on this machine, for one app: what the app
    /// asks comes out of `asked`, its pings answered, and what is put in
    /// `says` is sent to it.
    struct SessionServer {
        url: String,
        asked: tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
        says: tokio::sync::mpsc::UnboundedSender<serde_json::Value>,
    }

    impl SessionServer {
        async fn start() -> Self {
            use futures::{SinkExt as _, StreamExt as _};
            use tokio_tungstenite::tungstenite::Message;
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("a port");
            let url = format!("ws://{}/ws", listener.local_addr().expect("an address"));
            let (heard, asked) = tokio::sync::mpsc::unbounded_channel();
            let (says, mut said) = tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
            tokio::spawn(async move {
                let (stream, _) = listener.accept().await.expect("a client");
                let mut socket = tokio_tungstenite::accept_async(stream)
                    .await
                    .expect("a socket");
                loop {
                    let answer = tokio::select! {
                        got = socket.next() => {
                            let Some(Ok(Message::Text(text))) = got else { return };
                            let asked: serde_json::Value = serde_json::from_str(&text).expect("json");
                            // A state is stamped and echoed to the member who
                            // sent it, as the server does.
                            let echo = (asked["type"] == "state").then(|| {
                                let (state, seq) = (asked["state"].clone(), asked["seq"].clone());
                                serde_json::json!({"type": "state", "by": "me", "seq": seq, "state": state})
                            });
                            if asked["type"] != "ping" {
                                let _ = heard.send(asked);
                                match echo {
                                    Some(echo) => echo,
                                    None => continue,
                                }
                            } else {
                                let now = crate::listening::link::now();
                                serde_json::json!({"type": "pong", "t": asked["t"], "now": now})
                            }
                        }
                        Some(say) = said.recv() => say,
                    };
                    let sent = socket.send(Message::Text(answer.to_string().into())).await;
                    sent.expect("sent");
                }
            });
            Self { url, asked, says }
        }

        /// What the app asked since last looked, each as its type and what
        /// matters of it, once `count` things have come: on a loaded machine
        /// they come well after the key that sent them.
        async fn asked(&mut self, count: usize) -> Vec<String> {
            let patient = std::time::Duration::from_secs(10);
            let mut came = Vec::new();
            while came.len() < count {
                match tokio::time::timeout(patient, self.asked.recv()).await {
                    Ok(Some(asked)) => came.push(asked),
                    _ => break,
                }
            }
            came.extend(std::iter::from_fn(|| self.asked.try_recv().ok()));
            let each = came.into_iter();
            each.map(|asked| match asked["type"].as_str() {
                Some("state") => {
                    let state = &asked["state"];
                    let name =
                        |track: &serde_json::Value| track["name"].as_str().map(str::to_owned);
                    let track = name(&state["track"]).unwrap_or_else(|| "nothing".into());
                    let upcoming = state["upcoming"].as_array().into_iter().flatten();
                    let ahead: Vec<String> = upcoming.filter_map(name).collect();
                    format!("{track} {} then {}", state["playing"], ahead.join(", "))
                }
                Some("create") => format!("create as {} on {}", asked["name"], asked["provider"]),
                Some("join") => format!("join {} as {}", asked["code"], asked["name"]),
                other => format!("{other:?}"),
            })
            .collect()
        }

        fn say(&self, said: serde_json::Value) {
            self.says.send(said).expect("the server is up");
        }
    }

    /// The session `123456`, with this app in it as `me` and a friend on
    /// Spotify, one of them its host, and what it plays.
    fn session_joined(hosting: bool, state: Option<serde_json::Value>) -> serde_json::Value {
        serde_json::json!({
            "type": "joined", "code": "123456", "provider": "sample",
            "needs": ["cross-provider"], "you": "me", "state": state,
            "members": [
                {"id": "me", "name": "Sam", "host": hosting, "provider": "sample"},
                {"id": "them", "name": "Kim", "host": !hosting, "provider": "spotify"},
            ],
        })
    }

    /// A song as a member on `provider` shares it.
    fn carried(id: &str, name: &str, provider: &str) -> serde_json::Value {
        serde_json::json!({"id": id, "name": name, "playable": true, "provider": provider,
            "duration": {"secs": 0, "nanos": 0}})
    }

    /// In the session `123456`, joined by its code as typed in the box,
    /// while it plays `state`.
    async fn joined_by_code(server: &mut SessionServer, state: serde_json::Value) -> Looped {
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Char('j')).await;
        looped.key(KeyCode::Enter).await;
        for digit in "123456".chars() {
            looped.app.on_key(KeyCode::Char(digit).into());
        }
        looped.key(KeyCode::Enter).await;
        assert_eq!(server.asked(1).await, [r#"join "123456" as "Sam""#]);
        let joined = session_joined(false, Some(state));
        looped.hears(server, joined).await;
        looped
    }

    impl Looped {
        /// A key, as the loop hands it to the app.
        async fn key(&mut self, code: KeyCode) {
            let pressed = KeyEvent::new(code, KeyModifiers::NONE);
            self.carry_out(Action::Key(pressed)).await;
        }

        /// `said` by the server, and carried out once the app has it.
        async fn hears(&mut self, server: &SessionServer, said: serde_json::Value) {
            use crate::listening::{wire::Reply, Heard};
            let reply = serde_json::from_value::<Reply>(said.clone()).expect("a reply");
            let awaited = format!("{:?}", crate::listening::wire::held(reply));
            server.say(said);
            let came = |action: &Action| {
                matches!(action, Action::SessionHeard { heard: Heard::Reply(reply), .. }
                    if format!("{reply:?}") == awaited)
            };
            self.carry_out_until(Action::Tick, came).await;
        }

        /// The whole screen, as drawn.
        fn screen(&mut self) -> String {
            let app = &mut self.app;
            let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
            crate::shell::geometry::text(&buf)
        }

        /// What is highlighted on the screen, as drawn.
        fn lit(&mut self) -> String {
            let app = &mut self.app;
            let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
            crate::shell::geometry::text_on(&buf, app.palette.selection)
        }

        /// What the engine was told to play since last asked.
        fn played(&self) -> Vec<String> {
            use crate::playback::Cmd;
            let told = self.commands.try_iter().filter_map(|cmd| match cmd {
                Cmd::Play(id) => Some(format!("play {id}")),
                Cmd::PlayAt(id, at) => Some(format!("play {id} at {}s", at.as_secs())),
                Cmd::PausedAt(id, at) => Some(format!("{id} held at {}s", at.as_secs())),
                Cmd::Pause => Some("pause".to_owned()),
                Cmd::Resume => Some("resume".to_owned()),
                _ => None,
            });
            told.collect()
        }

        /// The engine says the track it was given plays.
        async fn started(&mut self) {
            let playing = self.app.now_playing.track.as_ref();
            let started = crate::playback::PlaybackEvent::Started {
                id: playing.map(|track| track.id.clone()),
                bit_depth: None,
                sample_rate: 44_100,
                delivered: crate::domain::Quality::High,
            };
            self.carry_out(Action::Playback(started)).await;
        }
    }

    #[tokio::test]
    async fn a_session_started_here_shows_its_code_and_who_is_in_it_and_plays_in_step() {
        let mut server = SessionServer::start().await;
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        assert!(
            looped.screen().contains("Start a Session"),
            "{}",
            looped.screen()
        );
        looped.key(KeyCode::Enter).await;
        assert!(looped.screen().contains("Connecting…"));
        // The sample service's picture is its own to fetch: it is not sent.
        assert_eq!(server.asked(1).await, [r#"create as "Sam" on "sample""#]);
        looped.hears(&server, session_joined(true, None)).await;
        // Nothing plays here, and the session is told so.
        assert_eq!(server.asked(1).await, ["nothing false then "]);
        let shown = looped.screen();
        assert!(shown.contains("Session 123-456"), "{shown}");
        assert!(shown.contains("Sam  Host · You · sample"), "{shown}");
        assert!(shown.contains("Kim  Spotify"), "{shown}");
        assert!(shown.contains("End Session"), "{shown}");
        // Kim is taken out from their row, and the code copied from its own.
        for key in [
            KeyCode::Char('j'),
            KeyCode::Char('x'),
            KeyCode::Char('j'),
            KeyCode::Enter,
        ] {
            looped.key(key).await;
        }
        assert_eq!(server.asked(1).await, [r#"Some("kick")"#]);
        assert_eq!(looped.app.clipboard.as_deref(), Some("123456"));
        assert_eq!(looped.app.status.as_deref(), Some("Session code copied"));
        looped.key(KeyCode::Esc).await;

        // A song started here goes to the others once it plays.
        looped.press_code(KeyCode::Enter).await;
        looped.carry_out(Action::Tick).await;
        assert_eq!(looped.played(), ["play a"]);
        assert_eq!(
            server.asked(1).await,
            ["Song a false then Song b, Song c, Song d"]
        );
        looped.started().await;
        assert_eq!(
            server.asked(1).await,
            ["Song a true then Song b, Song c, Song d"]
        );
        // A seek here goes to them too.
        looped.press('.').await;
        assert_eq!(
            server.asked(1).await,
            ["Song a true then Song b, Song c, Song d"]
        );
        // Played out here, the host moves everyone on, playing.
        let finished = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(finished)).await;
        let asked = server.asked(1).await;
        let first = asked.first().map(String::as_str);
        assert_eq!(first, Some("Song b true then Song c, Song d"), "{asked:?}");
        assert_eq!(looped.played(), ["play b"], "loaded once");
        looped.started().await;
        server.asked(0).await;
        // A song that will not load here is this app's trouble alone.
        let failed = crate::playback::PlaybackEvent::Failed {
            id: "b".into(),
            message: "gone".into(),
        };
        looped.carry_out(Action::Playback(failed)).await;
        assert!(server.asked(0).await.is_empty());
        assert!(looped.played().is_empty(), "the Session moves on, not it");

        // Another member's song plays here from where they are, and is not
        // sent back.
        let mut state = serde_json::json!({
            "track": carried("d", "Song d", "sample"), "upcoming": [],
            "playing": true, "position": 30_000, "at": crate::listening::link::now(),
        });
        let theirs =
            |state| serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state});
        looped.hears(&server, theirs(state.clone())).await;
        assert_eq!(looped.played(), ["play d at 30s"]);
        looped.started().await;
        assert!(server.asked(0).await.is_empty());
        // Their pause pauses here.
        state["playing"] = false.into();
        looped.hears(&server, theirs(state.clone())).await;
        assert_eq!(looped.played(), ["pause"]);
        assert!(!looped.app.now_playing.playing);
        assert!(server.asked(0).await.is_empty());
        // Their resume, once the end of the queue unloaded the track here,
        // loads it again where it was.
        looped.app.unloaded = true;
        state["playing"] = true.into();
        state["at"] = crate::listening::link::now().into();
        looped.hears(&server, theirs(state)).await;
        assert_eq!(looped.played(), ["play d at 30s"]);
        assert!(server.asked(0).await.is_empty());
        // Ended from its last row, for everyone.
        looped.key(KeyCode::Char('U')).await;
        for _ in 0..4 {
            looped.key(KeyCode::Char('j')).await;
        }
        looped.key(KeyCode::Enter).await;
        assert_eq!(server.asked(1).await, [r#"Some("leave")"#]);
        assert_eq!(looped.app.status.as_deref(), Some("Session ended"));
        assert!(looped.screen().contains("Start a Session"));
    }

    #[tokio::test]
    async fn the_sleep_timer_at_the_end_of_the_track_stops_the_music_for_the_session_too() {
        let mut server = SessionServer::start().await;
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Enter).await;
        looped.hears(&server, session_joined(true, None)).await;
        looped.key(KeyCode::Esc).await;
        looped.press_code(KeyCode::Enter).await;
        looped.started().await;
        assert_eq!(looped.played(), ["play a"]);
        // The start, nothing playing, then a as it loads and as it plays.
        let told = server.asked(4).await;
        assert_eq!(told[3], "Song a true then Song b, Song c, Song d");
        looped.app.sleep = Some(crate::shell::Sleep::EndOfTrack);
        let finished = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(finished)).await;
        let told = server.asked(1).await;
        assert_eq!(told, ["Song b false then Song c, Song d"]);
        looped.carry_out(Action::Tick).await;
        assert!(looped.played().is_empty() && server.asked(0).await.is_empty());
        assert!(!looped.app.now_playing.playing);
    }

    #[tokio::test]
    async fn a_song_the_service_here_lacks_holds_playback_until_the_session_moves_on() {
        let mut server = SessionServer::start().await;
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Char('j')).await;
        looped.key(KeyCode::Enter).await;
        assert!(
            looped.screen().contains("Code: ___-___"),
            "{}",
            looped.screen()
        );
        for digit in "123456".chars() {
            looped.key(KeyCode::Char(digit)).await;
        }
        assert!(looped.screen().contains("Code: 123-456"));
        looped.key(KeyCode::Enter).await;
        assert_eq!(server.asked(1).await, [r#"join "123456" as "Sam""#]);
        // The cursor is on Cancel, the one row while it connects, and stays
        // there through a key. It does not go on to Leave Session from it.
        let lit = looped.lit();
        assert!(lit.contains("Cancel"), "{lit:?}");
        looped.key(KeyCode::Char('j')).await;

        let state = serde_json::json!({
            "track": carried("sp-z", "Gone", "spotify"),
            "upcoming": [carried("d", "Song d", "sample")],
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        });
        looped
            .hears(&server, session_joined(false, Some(state)))
            .await;
        let lit = looped.lit();
        assert!(lit.contains("Sam  You · sample"), "{lit:?}");
        let said = "Gone is not on this service. Playback pauses here until the Session moves on.";
        assert_eq!(looped.app.status.as_deref(), Some(said));
        let shown = looped.screen();
        assert!(
            shown.contains("Waiting until the Session moves on from Gone"),
            "{shown}"
        );
        assert!(looped.played().is_empty(), "nothing plays");
        // Play, seeks and moving on wait for it.
        looped.key(KeyCode::Esc).await;
        for key in [' ', '.', 'n'] {
            looped.key(KeyCode::Char(key)).await;
            let held = "Waiting until the Session moves on from Gone";
            assert_eq!(looped.app.status.as_deref(), Some(held), "{key}");
        }
        // Nor does the desktop offer a place in what played before.
        let app = &mut looped.app;
        let before = (app.now_playing.track.clone(), app.unloaded);
        let song = crate::domain::Track::sample("Before", "Someone", Duration::from_secs(240));
        (app.now_playing.track, app.unloaded) = (Some(song), false);
        assert!(!media_state(app).can_seek);
        (app.now_playing.track, app.unloaded) = before;
        assert!(looped.played().is_empty() && server.asked(0).await.is_empty());

        // The session moves on to a song this service has.
        // Taken by the server a second ago.
        let next = serde_json::json!({
            "track": carried("d", "Song d", "sample"), "upcoming": [],
            "playing": true, "position": 0, "at": crate::listening::link::now() - 1_000,
        });
        looped
            .hears(
                &server,
                serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": next}),
            )
            .await;
        // From where the session got to since.
        assert_eq!(looped.played(), ["play d at 1s"]);
        looped.started().await;
        looped.press(' ').await;
        assert_eq!(looped.played(), ["pause"]);
        assert_eq!(server.asked(1).await, ["Song d false then "]);
    }

    #[tokio::test]
    async fn n_and_p_in_a_session_keep_the_songs_this_service_lacks_in_its_queue() {
        let mut server = SessionServer::start().await;
        let state = serde_json::json!({
            "track": carried("a", "Song a", "sample"),
            "upcoming": [
                carried("b", "Song b", "sample"),
                carried("sp-z", "Gone", "spotify"),
                carried("d", "Song d", "sample"),
            ],
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        });
        let mut looped = joined_by_code(&mut server, state).await;
        looped.started().await;
        looped.key(KeyCode::Esc).await;
        looped.press('n').await;
        assert_eq!(server.asked(1).await, ["Song b false then Gone, Song d"]);
        looped.started().await;
        assert_eq!(server.asked(1).await, ["Song b true then Gone, Song d"]);
        looped.press('p').await;
        let back = ["Song a false then Song b, Gone, Song d"];
        assert_eq!(server.asked(1).await, back);
    }

    #[tokio::test]
    async fn a_session_joined_while_it_is_paused_keeps_all_its_songs_once_played_here() {
        // More than one lookup asks for, on a service that has them all.
        let song = |n: usize| music::Track {
            id: Some(n.to_string().as_str().into()),
            name: format!("Song {n}"),
            artists: "The Band".into(),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some((0..7).map(song).collect()),
            ..Default::default()
        };
        let theirs = |n: usize| {
            let mut song = carried(&format!("sp-{n}"), &format!("Song {n}"), "spotify");
            song["artists"] = "The Band".into();
            song
        };
        let state = serde_json::json!({
            "track": theirs(0), "upcoming": (1..7).map(theirs).collect::<Vec<_>>(),
            "playing": false, "position": 0, "at": crate::listening::link::now(),
        });
        let mut server = SessionServer::start().await;
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Enter).await;
        let joined = session_joined(false, Some(state));
        looped.hears(&server, joined).await;
        assert_eq!(server.asked(1).await, [r#"create as "Sam" on "sample""#]);
        looped.key(KeyCode::Esc).await;
        let coming = ["Song 1", "Song 2", "Song 3", "Song 4", "Song 5", "Song 6"];
        assert_eq!(queue_drawn(&mut looped, &coming).await, coming);
        looped.press(' ').await;
        let told = format!("Song 0 false then {}", coming.join(", "));
        assert_eq!(server.asked(1).await, [told]);
    }

    #[tokio::test]
    async fn quitting_in_a_session_leaves_it_so_the_others_are_not_left_waiting() {
        let mut server = SessionServer::start().await;
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Enter).await;
        looped.hears(&server, session_joined(true, None)).await;
        let started = [r#"create as "Sam" on "sample""#, "nothing false then "];
        assert_eq!(server.asked(2).await, started);
        looped.carry_out(Action::Quit).await;
        looped.app.listening.closed().await;
        assert_eq!(server.asked(1).await, [r#"Some("leave")"#]);
    }

    #[tokio::test]
    async fn changing_to_local_files_leaves_the_session_or_the_one_on_its_way() {
        for joined in [true, false] {
            let mut server = SessionServer::start().await;
            let mut looped = beside_soloist(false).await;
            looped.app.config.sessions.server = server.url.clone();
            looped.key(KeyCode::Char('U')).await;
            looped.key(KeyCode::Enter).await;
            let link = looped.app.session_link;
            let answer = session_joined(false, None);
            if joined {
                looped.hears(&server, answer.clone()).await;
                server.asked(2).await;
            }
            looped.app.config.provider.kind = crate::config::ProviderKind::Local;
            let folders = crate::catalogue::provider_for(&looped.app.config).expect("the folders");
            looped.app.session = Some(crate::catalogue::Session::sample_on(folders));
            looped.app.update(Action::SessionReady);
            // An answer that was already here changes nothing.
            let answer = serde_json::from_value(answer).expect("a reply");
            let heard = crate::listening::Heard::said(answer);
            looped.app.update(Action::SessionHeard { link, heard });
            looped.carry_out(Action::Tick).await;
            let shown = looped.screen();
            assert!(shown.contains("Start a Session"), "{joined}: {shown}");
            if joined {
                assert_eq!(server.asked(1).await, [r#"Some("leave")"#]);
                assert_eq!(looped.app.status.as_deref(), Some("You left the Session"));
            }
        }
    }

    #[tokio::test]
    async fn a_member_whose_song_plays_out_waits_for_the_host_to_say_what_comes_next() {
        let mut server = SessionServer::start().await;
        let state = serde_json::json!({
            "track": carried("a", "Song a", "sample"),
            "upcoming": [carried("b", "Song b", "sample")],
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        });
        let mut looped = joined_by_code(&mut server, state).await;
        // From where the session got to meanwhile, a few milliseconds in.
        let played = looped.played();
        assert!(
            matches!(played.as_slice(), [a] if a.starts_with("play a")),
            "{played:?}"
        );
        looped.started().await;
        let finished = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(finished)).await;
        assert_eq!(looped.played(), ["play b"]);
        looped.started().await;
        assert_eq!(
            server.asked(0).await,
            Vec::<String>::new(),
            "the host says it"
        );
    }

    #[tokio::test]
    async fn a_member_asleep_at_the_end_of_the_track_is_not_started_again_by_the_host_moving_on() {
        let mut server = SessionServer::start().await;
        let on = |id: &str, next: &[&str]| {
            let song = |id: &str| carried(id, &format!("Song {id}"), "sample");
            serde_json::json!({
                "track": song(id), "upcoming": next.iter().map(|id| song(id)).collect::<Vec<_>>(),
                "playing": true, "position": 0, "at": crate::listening::link::now(),
            })
        };
        let mut looped = joined_by_code(&mut server, on("a", &["b"])).await;
        looped.started().await;
        looped.played();
        looped.app.sleep = Some(crate::shell::Sleep::EndOfTrack);
        let finished = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(finished)).await;
        assert_eq!(server.asked(1).await, ["Song b false then "]);
        // The host's end of the track, a moment after the one here.
        let next = on("b", &[]);
        let theirs = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": next});
        looped.hears(&server, theirs).await;
        assert_eq!(server.asked(1).await, ["Song b false then "]);
        assert!(looped.played().is_empty());
    }

    #[tokio::test]
    async fn a_session_song_the_listener_keeps_from_playing_holds_playback_here() {
        let mut server = SessionServer::start().await;
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.app.config.playback.explicit = false;
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Enter).await;
        let state = serde_json::json!({
            "track": carried("a", "Song a", "sample"), "upcoming": [],
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        });
        looped
            .hears(&server, session_joined(false, Some(state)))
            .await;
        looped.started().await;
        looped.played();
        assert_eq!(server.asked(1).await, [r#"create as "Sam" on "sample""#]);
        let mut song = carried("d", "Song d", "sample");
        song["explicit"] = true.into();
        let state = serde_json::json!({
            "track": song, "upcoming": [],
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        });
        looped
            .hears(
                &server,
                serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state}),
            )
            .await;
        assert_eq!(looped.played(), ["pause"], "a stops");
        let said = "Song d will not play here. Playback pauses here until the Session moves on.";
        assert_eq!(looped.app.status.as_deref(), Some(said));
        assert!(server.asked(0).await.is_empty());
    }

    #[tokio::test]
    async fn a_song_the_service_refuses_here_goes_on_for_the_others_in_the_session() {
        let mut server = SessionServer::start().await;
        let mut looped = beside_soloist(false).await;
        looped.app.config.sessions.server = server.url.clone();
        looped.key(KeyCode::Char('U')).await;
        looped.key(KeyCode::Enter).await;
        let state = serde_json::json!({
            "track": carried("a", "Song a", "sample"), "upcoming": [],
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        });
        let joined = session_joined(false, Some(state.clone()));
        looped.hears(&server, joined).await;
        assert_eq!(looped.played().len(), 1, "a is asked for");
        assert_eq!(server.asked(1).await, [r#"create as "Sam" on "sample""#]);
        let refused = crate::playback::PlaybackEvent::Error("no keys".into());
        looped.carry_out(Action::Playback(refused)).await;
        assert!(server.asked(0).await.is_empty(), "not paused for them");
        let said = "Song a will not play here. Playback pauses here until the Session moves on.";
        assert_eq!(looped.app.status.as_deref(), Some(said));
        // Nor asked for again, and refused again, each time one of them
        // pauses and plays.
        let theirs = serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state});
        looped.hears(&server, theirs).await;
        assert!(looped.played().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_s_song_found_on_a_server_since_left_is_not_played_by_its_id_there() {
        let holding = |id: &str| {
            let song = music::Track {
                id: Some(id.into()),
                name: "Song x".into(),
                artists: "The Band".into(),
                playable: true,
                ..Default::default()
            };
            crate::catalogue::Shelf {
                saved_tracks: Some(Vec::new()),
                all_tracks: Some(vec![song]),
                ..Default::default()
            }
        };
        let mut looped = Looped::signed_in(holding("left"), Section::Tracks).await;
        let mut song = carried("sp-x", "Song x", "spotify");
        song["artists"] = "The Band".into();
        let state = serde_json::json!({
            "track": song, "upcoming": [],
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        });
        let joined = serde_json::from_value(session_joined(false, Some(state)));
        let heard = Action::SessionHeard {
            link: looped.app.session_link,
            heard: crate::listening::Heard::said(joined.expect("a reply")),
        };
        // Looked for on the one, still out as the other is signed in to.
        super::settle(
            &mut looped.app,
            Some(heard),
            &looped.out,
            &mut looped.fetched,
        );
        let here = crate::catalogue::Session::sample_with(holding("here").into());
        looped.app.session = Some(here);
        looped.carry_out(Action::SessionReady).await;
        let played = looped.played();
        assert!(
            matches!(played.as_slice(), [one] if one.starts_with("play here")),
            "{played:?}"
        );
    }

    /// What a Session asks for the station `id`, an hour into it there.
    fn shared_station(id: &str, name: &str, playing: bool) -> crate::listening::Order {
        crate::listening::Order::Play {
            track: Box::new(music::Track {
                id: Some(id.into()),
                name: name.into(),
                playable: true,
                ..Default::default()
            }),
            at: Duration::from_secs(3600),
            playing,
            ahead: None,
            upcoming: Vec::new(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_s_station_counts_from_when_it_is_tuned_in_to_here() {
        use crate::{listening::Order, playback::PlaybackEvent};
        let mut looped = Looped::signed_in(stations(true), Section::Radio).await;
        super::carry_out(
            &mut looped.app,
            shared_station(JAZZ, "Jazz FM", true),
            &looped.out,
        );
        assert_eq!(told(&looped), [format!("play {JAZZ}")]);
        looped.started().await;
        let hour = Duration::from_secs(3600);
        super::carry_out(&mut looped.app, Order::Seek(hour), &looped.out);
        assert!(told(&looped).is_empty(), "it has nowhere to seek to");
        let bar = looped.bar();
        assert!(bar.contains("Jazz FM") && !bar.contains("60:00"), "{bar}");
        // Heard for two seconds, it would only end again: the hour the
        // Session counts is no connection that held.
        for said in [
            PlaybackEvent::Position(Duration::from_secs(2)),
            PlaybackEvent::Finished(Some(JAZZ.into())),
        ] {
            looped.carry_out(Action::Playback(said)).await;
        }
        assert!(told(&looped).is_empty(), "not tuned in to over and over");
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_s_seek_and_resume_move_the_song_here_and_its_bar() {
        use crate::listening::Order;
        let mut looped = playing(&["1", "2"]).await;
        looped.press(' ').await;
        assert_eq!(looped.played(), ["pause"]);
        let minute = Duration::from_secs(60);
        super::carry_out(&mut looped.app, Order::Seek(minute), &looped.out);
        assert_eq!(seeks(&looped), [minute]);
        let bar = looped.bar();
        assert!(bar.contains("1:00"), "{bar}");
        super::carry_out(&mut looped.app, Order::Resume, &looped.out);
        assert_eq!(looped.played(), ["resume"]);
        let bar = looped.bar();
        assert!(bar.contains(crate::shell::icons::play()), "playing: {bar}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_s_pause_lets_go_of_a_station_and_its_resume_tunes_in_to_it_again() {
        use crate::listening::Order;
        let _plain = crate::shell::icons::Fixed::at(false);
        let mut looped = tuned_in().await;
        assert!(looped.app.session_here().loading, "not heard yet");
        super::carry_out(&mut looped.app, Order::Pause, &looped.out);
        assert_eq!(told(&looped), ["stop"]);
        assert!(!looped.app.session_here().loading, "nor on its way now");
        super::carry_out(&mut looped.app, Order::Resume, &looped.out);
        assert_eq!(told(&looped), [format!("play {JAZZ}")]);
        // One paused there as it is joined waits here for its resume.
        super::carry_out(
            &mut looped.app,
            shared_station(TALK, "Talk", false),
            &looped.out,
        );
        assert_eq!(told(&looped), ["stop"]);
        let bar = looped.bar();
        assert!(bar.contains("Talk"), "{bar}");
        assert!(bar.contains(crate::shell::icons::pause()), "paused: {bar}");
        super::carry_out(&mut looped.app, Order::Resume, &looped.out);
        assert_eq!(told(&looped), [format!("play {TALK}")]);
    }

    /// Signed in to a public service or to a server of the listener's own,
    /// on its list of one song.
    async fn listing(public: bool, name: &str, cover: Option<&str>) -> Looped {
        let song = music::Track {
            id: Some(name.into()),
            name: name.into(),
            cover: cover.map(Into::into),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        // Read again there: a song is marked by the service that lists it.
        if public {
            let shelf = std::sync::Arc::clone(&looped.shelf);
            looped.app.session = Some(crate::catalogue::Session::sample_streaming(shelf));
            looped.carry_out(Action::LoadFavourites).await;
        }
        looped
    }

    /// The covers a Session is told of for a song with `cover` that played
    /// on a public service or on a server: in a later run, on a public
    /// service, H and Enter queue it again behind the song playing there,
    /// and then it plays.
    async fn shared_from_the_history(public: bool, cover: &str) -> [Option<String>; 2] {
        let file = format!("played-{public}-{}", std::process::id());
        let file = std::env::temp_dir().join(file).with_extension("json");
        let mut looped = listing(public, "Song a", Some(cover)).await;
        looped.app.history_file = Some(file.clone());
        looped.key(KeyCode::Enter).await;
        let history = crate::playback::load_history(&file, &looped.app.cover_keys);
        let _ = std::fs::remove_file(&file);
        assert_eq!(history[0].cover.as_deref(), Some(cover), "drawn here");

        let mut looped = listing(true, "Song b", None).await;
        looped.app.queue.restore_history(history);
        // Song b plays, over Song a in the history.
        for key in [
            KeyCode::Enter,
            KeyCode::Char('H'),
            KeyCode::Down,
            KeyCode::Enter,
        ] {
            looped.key(key).await;
        }
        let queued = looped.app.session_here().upcoming.remove(0).0;
        looped.key(KeyCode::Char('n')).await;
        let playing = looped.app.session_here().track.expect("it plays");
        [queued, playing].map(|song| {
            assert_eq!(&*song.name, "Song a");
            song.cover.as_deref().map(str::to_owned)
        })
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_of_a_servers_history_goes_to_a_session_on_a_public_service_without_its_cover() {
        // The address signs in to the server.
        let signed = "https://nd.test/rest/getCoverArt?u=me&t=token&s=salt";
        let shared = shared_from_the_history(false, signed).await;
        assert_eq!(shared, [None, None], "neither to come nor playing");
    }

    #[tokio::test(start_paused = true)]
    async fn a_public_services_cover_brought_back_from_the_history_is_still_shared() {
        let open = "https://i.scdn.co/image/ab67616d0000b273";
        let shared = shared_from_the_history(true, open).await;
        assert_eq!(shared, [Some(open.to_owned()), Some(open.to_owned())]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_of_a_server_only_queued_there_gives_its_cover_to_no_one_on_a_public_service() {
        use crate::presence::Presence;
        // The address signs in to the server.
        let signed = "https://nd.test/rest/getCoverArt?u=me&t=token&s=salt";
        let song = |name: &str| music::Track {
            id: Some(name.into()),
            name: name.into(),
            cover: Some(signed.into()),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["Song a", "Song b"].map(song).to_vec()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        // The first plays; the second is queued and has yet to.
        for key in [KeyCode::Enter, KeyCode::Down, KeyCode::Char('e')] {
            looped.key(key).await;
        }
        let public = crate::catalogue::Session::sample_public(music::features::ServiceIds::Page);
        looped.app.session = Some(public);
        let (told, discord) = std::sync::mpsc::channel();
        looped.app.presence = Some(told);

        let queued = looped.app.session_here().upcoming.remove(0).0;
        looped.key(KeyCode::Char('n')).await;
        let playing = looped.app.session_here().track.expect("it plays");
        assert_eq!([&*queued.name, &*playing.name], ["Song b"; 2]);
        looped.app.tell_presence();
        let Some(Presence::On(status)) = discord.try_iter().last() else {
            panic!("Discord is told of the song");
        };
        let given = [queued.cover, playing.cover, status.image.map(Into::into)];
        assert_eq!(given, [None, None, None], "to come, playing, on Discord");
    }

    /// Tracks "Song a" to "Song d" on a service with a player of its own,
    /// or on one without.
    async fn beside_soloist(soloist: bool) -> Looped {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: id != "c",
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            soloist,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["a", "b", "c", "d"].map(song).to_vec()),
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("pl-1"),
                name: "Road".into(),
                ..Default::default()
            }],
            tracks: [
                ("pl-1".to_owned(), ["e", "f"].map(song).to_vec()),
                ("pl-2".to_owned(), ["e", "f", "e"].map(song).to_vec()),
            ]
            .into(),
            ..Default::default()
        };
        Looped::signed_in(shelf, Section::Tracks).await
    }

    #[tokio::test(start_paused = true)]
    async fn spotify_s_player_is_told_of_the_queue_before_each_track_and_as_it_changes() {
        use crate::playback::Cmd;
        let told = |looped: &Looped| -> Vec<String> {
            let each = looped.commands.try_iter().filter_map(|cmd| match cmd {
                Cmd::Share(shared) => {
                    let ahead = shared.queue.upcoming.into_iter().map(|track| track.id);
                    Some(format!("then {}", ahead.collect::<Vec<_>>().join(" ")))
                }
                Cmd::Play(id) => Some(format!("play {id}")),
                _ => None,
            });
            each.collect()
        };
        let mut looped = beside_soloist(true).await;
        looped.press_code(KeyCode::Enter).await;
        // Without the one it may not play.
        assert_eq!(told(&looped), ["then b d", "play a"]);
        looped.carry_out(Action::Tick).await;
        assert!(told(&looped).is_empty(), "nothing changed");
        looped.press('n').await;
        assert_eq!(told(&looped), ["then d", "play b"]);
        // It would go on by itself to what it knows to follow.
        looped.app.sleep = Some(crate::shell::Sleep::EndOfTrack);
        looped.carry_out(Action::Tick).await;
        assert_eq!(told(&looped), ["then "]);

        let mut looped = beside_soloist(false).await;
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(told(&looped), ["play a"]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_spotify_s_other_apps_ask_of_its_player_the_queue_follows() {
        use crate::playback::{Cmd, PlaybackEvent, Repeat};
        use music::connect::{Collection, Command, QueuedTrack, Snapshot, Start};
        let asked = |command| Action::Playback(PlaybackEvent::Commanded(command));
        let played = |looped: &Looped| -> Vec<String> {
            let each = looped.commands.try_iter().filter_map(|cmd| match cmd {
                Cmd::Play(id) => Some(id.to_string()),
                Cmd::PlayAt(id, at) => Some(format!("{id} at {}s", at.as_secs())),
                Cmd::PausedAt(id, at) => Some(format!("{id} held at {}s", at.as_secs())),
                Cmd::Reload(id, _) => Some(format!("{id} again")),
                _ => None,
            });
            each.collect()
        };
        let titles = |looped: &Looped| -> Vec<String> {
            let entries = looped.app.queue.entries().into_iter();
            entries.map(|(track, _)| track.title.clone()).collect()
        };
        let mut looped = beside_soloist(true).await;
        looped.press_code(KeyCode::Enter).await;
        let first = looped.app.sharing.told().clone();
        looped.carry_out(asked(Command::Next)).await;
        assert_eq!(played(&looped), ["a", "b"]);
        // Picked in the queue it shows, ahead or behind.
        let pick = |uid: &Option<String>| asked(Command::SelectQueue(uid.clone().expect("named")));
        let last = Some(first.upcoming[1].uid.clone());
        looped.carry_out(pick(&last)).await;
        looped.carry_out(pick(&first.current_uid)).await;
        looped.carry_out(pick(&Some("of another run".into()))).await;
        assert_eq!(played(&looped), ["d", "a"]);
        looped
            .carry_out(asked(Command::Repeat(music::connect::Repeat::One)))
            .await;
        assert_eq!(looped.app.queue.repeat, Repeat::One);

        // The order it gives what is to come, with one it adds.
        let mut upcoming = looped.app.sharing.told().upcoming.clone();
        upcoming.swap(0, 1);
        upcoming.insert(1, QueuedTrack::new("e".into(), true));
        upcoming.push(QueuedTrack::new("unknown".into(), true));
        looped
            .carry_out(asked(Command::SetQueue { upcoming }))
            .await;
        let now = ["Song a", "Song d", "Song e", "Song b", "Song c"];
        assert_eq!(titles(&looped), now);
        assert!(played(&looped).is_empty(), "the one playing plays on");

        // What it starts, with the playlist it starts it from.
        let start = |id: &str, context| {
            let state = Snapshot {
                track: Some(QueuedTrack::new(id.into(), false)),
                context,
                position: Duration::from_secs(7),
                playing: true,
                ..Snapshot::default()
            };
            asked(Command::Start(Start {
                state: state.into(),
                ..Start::default()
            }))
        };
        let road = || Some(Collection::Playlist("pl-1".into()));
        // The queue is open on a song that goes, past the end of the new one.
        let j = KeyCode::Char('j');
        keys(&mut looped, &[KeyCode::Char('Q'), j, j, j, j]).await;
        assert_eq!(highlighted(&mut looped), "5 Song c");
        looped.carry_out(start("f", road())).await;
        assert_eq!(played(&looped), ["f at 7s"]);
        assert_eq!(highlighted(&mut looped), "▸ Song f", "the one playing");
        // Then the one it added, as one queued by hand.
        assert_eq!(titles(&looped), ["Song e", "Song f", "Song e"]);
        let told = looped.app.queue.shared(|_| true);
        assert_eq!(told.within, road());
        // One that playlist no longer lists plays alone, but for that.
        looped.carry_out(start("a", road())).await;
        assert_eq!(played(&looped), ["a at 7s"]);
        assert_eq!(titles(&looped), ["Song a", "Song e"]);
        // Not read, or not allowed: the player let go of ours for it.
        for other in ["unknown", "c"] {
            looped.carry_out(start(other, None)).await;
            assert_eq!(played(&looped), ["a again"], "for {other}");
            assert_eq!(titles(&looped), ["Song a", "Song e"]);
        }
        assert!(screen(&mut looped).contains("Song c — "));

        // Shuffle is turned on, and not off by a second word of it: smart
        // shuffle is one.
        use music::connect::Shuffle;
        looped.carry_out(asked(Command::Shuffle(Shuffle::On))).await;
        looped
            .carry_out(asked(Command::Shuffle(Shuffle::Smart)))
            .await;
        assert!(looped.app.queue.shuffled());
        // Nothing of this is a device of its own.
        looped.carry_out(asked(Command::Released)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_newer_soloist_starts_the_engine_over_and_is_looked_for_again_only_after_a_failure() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let checked = std::sync::atomic::AtomicBool::new(false);
        let mut restarts = Vec::new();
        for answer in [Err(anyhow::anyhow!("offline")), Ok(true), Ok(true)] {
            super::update_once(&checked, async { answer }, &tx).await;
            restarts.push(matches!(rx.try_recv(), Ok(Action::RestartEngine)));
        }
        assert_eq!(restarts, [false, true, false]);
        let unchecked = std::sync::atomic::AtomicBool::new(false);
        super::update_once(&unchecked, async { Ok(false) }, &tx).await;
        assert!(rx.try_recv().is_err(), "the build there is");
    }

    #[tokio::test(start_paused = true)]
    async fn enter_on_the_output_row_opens_the_one_picked_there_or_the_one_in_use() {
        let mut app = App::default();
        app.config.audio.output = "speakers".into();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        for (picked, opens) in [(Some("dac"), "dac"), (None, "speakers")] {
            app.settings.output = picked.map(Into::into);
            super::use_output(&mut app, &tx);
            // Stopped before it began: no device is opened from here.
            let (id, opening) = app.output_task.take().expect("one opening");
            opening.abort();
            assert_eq!(id.as_deref(), Some(opens));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_output_chosen_while_another_still_opens_is_the_only_one_played_on() {
        for switched in [false, true] {
            let mut app = App::default();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let slowly = async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Ok(())
            };
            let airplay = (Some("airplay".into()), "AirPlay".into());
            super::open_output(&mut app, airplay, slowly, &tx);
            tokio::task::yield_now().await;
            // An output is not the service's: it goes on opening past it.
            if switched {
                app.update(Action::SwitchProvider);
            }
            let default = (None, "System default".into());
            super::open_output(&mut app, default, async { Ok(()) }, &tx);
            tokio::time::sleep(Duration::from_secs(10)).await;
            let mut said = Vec::new();
            while let Ok(action) = rx.try_recv() {
                app.update(action);
                said.extend(app.status.take());
            }
            assert_eq!(said, ["Playing on System default"], "switched: {switched}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_output_chosen_again_is_left_to_open_and_is_opened_anew_once_it_answered() {
        for opens in [false, true] {
            let mut app = App::default();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let mut answered = Vec::new();
            // Enter every five and a half seconds, three times, on an output
            // that takes ten to open or to refuse.
            for press in 0..4 {
                let opening = async move {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    opens.then_some(()).ok_or(anyhow::anyhow!("busy"))
                };
                if press < 3 {
                    super::open_output(&mut app, (None, "Speakers".into()), opening, &tx);
                }
                tokio::time::sleep(Duration::from_millis(5500)).await;
                answered.push(rx.try_recv().is_ok());
            }
            assert_eq!(answered, [false, true, false, true], "opens: {opens}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_another_app_starts_plays_on_from_where_it_was_started() {
        use crate::playback::{Cmd, PlaybackEvent};
        use music::connect::{Collection, Command, QueuedTrack, Snapshot, Start};
        let start_at = |id: &str, context, playing, position| {
            let state = Snapshot {
                track: Some(QueuedTrack::new(id.into(), false)),
                context,
                playing,
                position,
                ..Snapshot::default()
            };
            Action::Playback(PlaybackEvent::Commanded(Command::Start(Start {
                state: state.into(),
                ..Start::default()
            })))
        };
        let start = |id: &str, context| start_at(id, context, true, Duration::ZERO);
        let titles = |looped: &Looped| -> Vec<String> {
            let entries = looped.app.queue.entries().into_iter();
            entries.map(|(track, _)| track.title.clone()).collect()
        };
        let mut looped = beside_soloist(true).await;
        looped.carry_out(start("b", Some(Collection::Saved))).await;
        assert_eq!(titles(&looped), ["Song a", "Song b", "Song c", "Song d"]);
        assert_eq!(looped.app.queue.position(), 1);
        let told = looped.app.queue.shared(|_| true);
        assert_eq!(told.within, Some(Collection::Saved));

        // Told that nothing follows, the player says a skip is a start.
        looped.app.sleep = Some(crate::shell::Sleep::EndOfTrack);
        looped.carry_out(start("d", None)).await;
        assert_eq!(titles(&looped).len(), 4, "the queue is as it was");
        assert_eq!(looped.app.queue.position(), 3);
        // One that played already is a start of its own.
        looped.carry_out(start("a", None)).await;
        assert_eq!(titles(&looped), ["Song a"]);
        looped.app.sleep = None;

        // Paused there, it waits here where it was, and the track before
        // it is over.
        let began = Action::Playback(PlaybackEvent::Started {
            id: Some("a".into()),
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        });
        looped.carry_out(began).await;
        assert!(looped.app.listen.is_some());
        let at = Duration::from_secs(7);
        looped.carry_out(start_at("b", None, false, at)).await;
        assert!(looped.app.listen.is_none());
        assert_eq!(looped.app.now_playing.position, at);
        assert!(!looped.app.now_playing.playing);

        // Twice in its playlist, nothing says which one it was.
        let twice = Some(Collection::Playlist("pl-2".into()));
        looped.carry_out(start("e", twice)).await;
        assert_eq!(titles(&looped), ["Song e"]);

        // Nothing of ours to go back to: the player is stopped.
        looped.app.unloaded = true;
        looped.commands.try_iter().for_each(drop);
        looped.carry_out(start("c", None)).await;
        let sent: Vec<Cmd> = looped.commands.try_iter().collect();
        assert!(matches!(sent[..], [Cmd::Stop]), "{} sent", sent.len());
    }

    #[tokio::test(start_paused = true)]
    async fn what_another_app_asked_of_a_queue_changed_since_is_dropped() {
        use crate::playback::{Cmd, Wanted};
        let mut looped = beside_soloist(true).await;
        looped.press_code(KeyCode::Enter).await;
        let empty = |request| Action::QueueTaken {
            request,
            upcoming: Vec::<Wanted>::new(),
        };
        let (one, two) = (looped.app.next_request(), looped.app.next_request());
        // Asked again before the first was read: only the last counts.
        looped.app.sharing.ask(one);
        looped.app.sharing.ask(two);
        looped.carry_out(empty(one)).await;
        assert_eq!(looped.app.queue.len(), 4);
        // On to the next track meanwhile.
        looped.press('n').await;
        looped.carry_out(empty(two)).await;
        assert_eq!(looped.app.queue.len(), 4);
        // A start too, once another track was started here, and not for a
        // radio found meanwhile.
        let late = |request| Action::TakenOver {
            request,
            started: Some(crate::shell::sharing::Started {
                tracks: vec![crate::domain::Track::sample("Late", "", Duration::ZERO)],
                at: 0,
                origin: None,
            }),
            state: Default::default(),
        };
        let held = |looped: &Looped| {
            let held = |c: &Cmd| matches!(c, Cmd::PausedAt(..));
            looped.commands.try_iter().filter(held).count()
        };
        looped.app.sharing.ask(one);
        looped.press('n').await;
        looped.carry_out(late(one)).await;
        assert_eq!((held(&looped), looped.app.queue.len()), (0, 4));
        looped.press('p').await;
        // Of the queue as it is: done, and the one not allowed stays.
        looped.app.sharing.ask(one);
        looped.app.queue_list.selected = 3;
        looped.carry_out(empty(one)).await;
        assert_eq!(looped.app.queue.len(), 3);
        assert_eq!(looped.app.queue_list.selected, 2);
        looped.app.sharing.ask(two);
        let radio = crate::domain::Track::sample("Radio", "", Duration::ZERO);
        looped.app.queue.append_autoplay(vec![radio]);
        looped.carry_out(Action::Tick).await;
        looped.carry_out(late(two)).await;
        assert_eq!((held(&looped), looped.app.queue.len()), (1, 1));
        assert!(!looped.app.now_playing.playing);
    }

    /// The open queue's highlighted row: its number, or the mark of the one
    /// playing, and its title.
    fn highlighted(looped: &mut Looped) -> String {
        let drawn = screen(looped);
        let mut rows = drawn.lines().filter_map(|line| line.split_once('▐'));
        let row = rows.find(|(_, row)| row.contains("Song"));
        let (_, row) = row.unwrap_or_else(|| panic!("no row highlighted\n{drawn}"));
        row.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
    }

    #[tokio::test(start_paused = true)]
    async fn the_open_queue_keeps_its_cursor_on_its_song_as_another_app_reorders_what_is_to_come() {
        use music::connect::{Command, QueuedTrack};
        let mut looped = beside_soloist(true).await;
        let j = KeyCode::Char('j');
        keys(&mut looped, &[KeyCode::Enter, KeyCode::Char('Q'), j, j, j]).await;
        assert_eq!(highlighted(&mut looped), "4 Song d");
        // Song d goes ahead of Song b, behind one the other app adds.
        let mut upcoming = looped.app.sharing.told().upcoming.clone();
        upcoming.reverse();
        upcoming.insert(0, QueuedTrack::new("e".into(), true));
        let asked = crate::playback::PlaybackEvent::Commanded(Command::SetQueue { upcoming });
        looped.carry_out(Action::Playback(asked)).await;
        assert_eq!(highlighted(&mut looped), "3 Song d");
        key(&mut looped, KeyCode::Char('x')).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Removed Song d from the queue"), "{drawn}");
    }

    /// What a session plays: the first of `songs`, with the others to come,
    /// those at `by_hand` queued with e.
    fn session_plays(songs: &str, by_hand: &[usize]) -> serde_json::Value {
        let song = |id: char| carried(&id.to_string(), &format!("Song {id}"), "sample");
        let mut songs: Vec<_> = songs.chars().map(song).collect();
        serde_json::json!({
            "track": songs.remove(0), "upcoming": songs, "queued": by_hand,
            "playing": true, "position": 0, "at": crate::listening::link::now(),
        })
    }

    /// `said` by the server of the session, as the app hears it.
    fn session_says(said: serde_json::Value) -> Action {
        let reply = serde_json::from_value(said).expect("a reply");
        Action::SessionHeard {
            link: 0,
            heard: crate::listening::Heard::said(reply),
        }
    }

    /// A friend has the session play that.
    fn friend_plays(songs: &str, by_hand: &[usize]) -> Action {
        let state = session_plays(songs, by_hand);
        session_says(serde_json::json!({"type": "state", "by": "them", "seq": 1, "state": state}))
    }

    #[tokio::test(start_paused = true)]
    async fn the_songs_autoplay_finds_in_a_session_stay_here_behind_the_queue_everyone_has() {
        let told = |looped: &Looped| -> Vec<String> {
            let upcoming = looped.app.session_here().upcoming.into_iter();
            upcoming.map(|(song, _)| song.name).collect()
        };
        let mut looped = running_low(&["3", "4"]).await;
        let joined = session_says(session_joined(true, None));
        looped.carry_out(joined).await;
        at(&mut looped, 1).await;
        let all = ["Song 1", "Song 2", "Song 3", "Song 4", "Song 5"];
        assert_eq!(queue_drawn(&mut looped, &all).await, all[..4]);
        assert_eq!(told(&looped), ["Song 2"], "what the others are told of");
        // A friend queues Song 5.
        looped.carry_out(friend_plays("125", &[1])).await;
        let rows = ["Song 1", "Song 2", "Song 5", "Song 3", "Song 4"];
        assert_eq!(queue_drawn(&mut looped, &all).await, rows);
        assert_eq!(told(&looped), ["Song 2", "Song 5"]);
        // A friend plays Song 3, found there as well: it is here once.
        looped.carry_out(friend_plays("325", &[1])).await;
        let rows = ["Song 1", "Song 3", "Song 2", "Song 5", "Song 4"];
        assert_eq!(queue_drawn(&mut looped, &all).await, rows);
        assert_eq!(looped.app.queue.len(), 5);
        assert!(looped.bar().contains("Song 3"), "{}", looped.bar());
    }

    #[tokio::test(start_paused = true)]
    async fn the_open_queue_keeps_its_cursor_on_its_song_as_a_friend_changes_a_session_s_queue() {
        // What the friend leaves of a, b, c, d and e, and the row then lit
        // here, where d was.
        let cases: [(&str, &[usize], &str); 8] = [
            // b taken out, x queued next, d moved to the top.
            ("acde", &[], "3 Song d"),
            ("axbcde", &[0], "5 Song d"),
            ("adbce", &[0], "2 Song d"),
            // d queued next as well: the cursor is still on the list's.
            ("adbcde", &[0], "5 Song d"),
            // d taken out: the song in its place, or the last.
            ("abce", &[], "4 Song e"),
            ("ax", &[], "2 Song x"),
            // On to b, then to another list.
            ("bcde", &[], "4 Song d"),
            ("xyz", &[], "▸ Song x"),
        ];
        for (songs, by_hand, lit) in cases {
            let mut looped = beside_soloist(false).await;
            let joined = session_joined(false, Some(session_plays("abcde", &[])));
            looped.carry_out(session_says(joined)).await;
            let j = KeyCode::Char('j');
            keys(&mut looped, &[KeyCode::Char('Q'), j, j, j]).await;
            assert_eq!(highlighted(&mut looped), "4 Song d");
            looped.carry_out(friend_plays(songs, by_hand)).await;
            assert_eq!(highlighted(&mut looped), lit, "{songs}");
            key(&mut looped, KeyCode::Char('x')).await;
            let drawn = screen(&mut looped);
            let (_, song) = lit.split_once(' ').expect("a number and a title");
            let said = format!("Removed {song} from the queue");
            assert!(drawn.contains(&said), "{songs}: {drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_open_queue_keeps_its_cursor_on_its_song_as_u_puts_one_back_above_it() {
        let (j, x) = (KeyCode::Char('j'), KeyCode::Char('x'));
        // Moved on since the song was taken out, and right after it.
        let cases = [
            (&[x, j][..], "4 Song 5", "5 Song 5"),
            (&[x], "3 Song 4", "4 Song 4"),
        ];
        for (taking_out, before, after) in cases {
            let mut looped = playing(&["1", "2", "3", "4", "5"]).await;
            keys(&mut looped, &[KeyCode::Char('Q'), j, j]).await;
            keys(&mut looped, taking_out).await;
            assert_eq!(highlighted(&mut looped), before);
            key(&mut looped, KeyCode::Char('u')).await;
            assert_eq!(highlighted(&mut looped), after);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_queue_and_the_history_keep_their_cursor_on_its_song_as_a_file_above_it_is_deleted()
    {
        let (j, k, enter) = (KeyCode::Char('j'), KeyCode::Char('k'), KeyCode::Enter);
        // Song 2 is queued twice, and was played twice: after Song 4, then
        // after Song 3 and before Song 1. With one of those lit, the cursor
        // goes to the song after them. Song 1 is the first played too: with
        // that one lit, it goes to the last left. Song 4 follows Song 3 as
        // that one goes, and is the newest in its place.
        let queue = [j, KeyCode::Char('e'), KeyCode::Char('Q')];
        let played = [j, j, j, enter, k, k, enter, j, enter, k, enter, k, enter];
        let history = [&played[..], &[KeyCode::Char('H')]].concat();
        let skipping = [j, j, enter, KeyCode::Char('H')];
        let cases = [
            (&queue[..], 4, "5 Song 4", "2", "3 Song 4"),
            (&queue[..], 2, "3 Song 2", "2", "2 Song 3"),
            (&history[..], 4, "5 Song 4", "2", "3 Song 4"),
            (&history[..], 3, "4 Song 2", "2", "3 Song 4"),
            (&history[..], 5, "▸ Song 1", "1", "4 Song 4"),
            (&skipping[..], 1, "2 Song 1", "3", "2 Song 1"),
            (&skipping[..], 0, "▸ Song 3", "3", "▸ Song 4"),
        ];
        for (open, down, before, gone, after) in cases {
            let mut looped = playing(&["1", "2", "3", "4"]).await;
            keys(&mut looped, open).await;
            keys(&mut looped, &vec![j; down]).await;
            assert_eq!(highlighted(&mut looped), before);
            let (id, title) = (gone.into(), format!("Song {gone}"));
            looped.carry_out(Action::FileDeleted { id, title }).await;
            assert_eq!(highlighted(&mut looped), after);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_history_keeps_its_cursor_on_the_newest_or_on_its_song_as_another_starts() {
        let mut looped = playing(&["1", "2", "3", "4"]).await;
        let (j, n) = (KeyCode::Char('j'), KeyCode::Char('n'));
        keys(&mut looped, &[n, KeyCode::Char('H'), n]).await;
        assert_eq!(highlighted(&mut looped), "▸ Song 3");
        key(&mut looped, j).await;
        assert_eq!(highlighted(&mut looped), "2 Song 2");
        key(&mut looped, n).await;
        assert_eq!(highlighted(&mut looped), "3 Song 2");
        // The one playing, on repeat, takes no row of its own.
        looped.app.queue.repeat = crate::playback::Repeat::One;
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        assert!(looped.bar().contains("Song 4"));
        assert_eq!(highlighted(&mut looped), "3 Song 2");
    }

    #[tokio::test(start_paused = true)]
    async fn spotify_s_player_is_told_which_album_or_playlist_a_track_plays_in() {
        use music::connect::Collection as Within;
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let shelf = || crate::catalogue::Shelf {
            soloist: true,
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(std::sync::Mutex::new(vec![music::Album {
                id: music::ItemId::provider("al-1"),
                name: "Waves".into(),
                ..Default::default()
            }])),
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("pl-1"),
                name: "Road".into(),
                ..Default::default()
            }],
            tracks: [
                ("al-1".to_owned(), vec![song("a"), song("b")]),
                ("pl-1".to_owned(), vec![song("a"), song("b")]),
            ]
            .into(),
            ..Default::default()
        };
        let each = [
            (Section::Albums, Within::Album("al-1".into())),
            (Section::Playlists, Within::Playlist("pl-1".into())),
        ];
        for (section, within) in each {
            let mut looped = Looped::signed_in(shelf(), section).await;
            looped.press_code(KeyCode::Enter).await;
            looped.press_code(KeyCode::Enter).await;
            let told = |looped: &Looped| {
                looped.commands.try_iter().find_map(|cmd| match cmd {
                    crate::playback::Cmd::Share(shared) => Some(shared.within),
                    _ => None,
                })
            };
            assert_eq!(told(&looped), Some(Some(within)), "{}", screen(&mut looped));
            // Not where a filter leaves some of it out: the player would
            // go on to those.
            looped.app.tracklist.filter = "Song b".into();
            looped.app.artist.tracks.filter = "Song b".into();
            looped.app.tracklist.selected = 0;
            looped.app.artist.tracks.selected = 0;
            looped.press_code(KeyCode::Enter).await;
            assert_eq!(told(&looped), Some(None), "{}", screen(&mut looped));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn r_opens_a_radio_without_the_songs_made_by_ai_once_they_are_not_allowed() {
        for (ai, shown, left) in [(false, "Song b", "Song m1"), (true, "Song m1", "nothing")] {
            let mut looped = marking(ai).await;
            looped.press('R').await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains(shown) && !drawn.contains(left), "{drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn w_says_how_listeners_took_to_the_song_opened_once_that_is_read() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let notes = music::TrackNotes {
            engagement: music::Engagement {
                likes: Some(2_700),
                ..Default::default()
            },
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["a", "b"].map(song).to_vec()),
            notes: [("a".to_owned(), notes)].into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("SONG") && drawn.contains("2.7K likes"),
            "{drawn}"
        );
    }

    /// The page of "Song a", on the moment its description names: 1:23.
    async fn on_a_moment() -> Looped {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            artists: "Someone".into(),
            playable: true,
            duration: Duration::from_secs(240),
            ..Default::default()
        };
        let notes = music::TrackNotes {
            description: Some("The drop is at 1:23".into()),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["a", "b"].map(song).to_vec()),
            notes: [("a".to_owned(), notes)].into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("The drop is at 1:23"), "{drawn}");
        looped.press('j').await;
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn enter_on_a_moment_a_song_s_description_names_starts_the_song_from_there() {
        let mut looped = on_a_moment().await;
        looped.press_code(KeyCode::Enter).await;
        let told: Vec<_> = looped.commands.try_iter().collect();
        assert!(
            matches!(
                told.as_slice(),
                [.., crate::playback::Cmd::PlayAt(id, at)]
                    if id.as_str() == "a" && at.as_secs() == 83
            ),
            "{} told",
            told.len()
        );
        assert_eq!(looped.app.starting, Some(Duration::from_secs(83)));
        let playing = looped.app.now_playing.track.as_ref();
        assert_eq!(playing.map(|t| t.title.as_str()), Some("Song a"));
        // Playing now, the moment is one to go to in it.
        looped.press_code(KeyCode::Enter).await;
        let told: Vec<_> = looped.commands.try_iter().collect();
        assert!(
            matches!(
                told.as_slice(),
                [crate::playback::Cmd::Seek(at)] if at.as_secs() == 83
            ),
            "{} told",
            told.len()
        );
        // Paused, it starts again from there.
        looped.press(' ').await;
        assert_eq!(self::told(&looped), ["pause"]);
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(self::told(&looped), ["seek", "resume"]);
        assert_eq!(looped.app.now_playing.position.as_secs(), 83);
        assert!(looped.app.now_playing.playing);
    }

    /// Where the service was told that a song plays, each time, in seconds.
    fn told_playing(looped: &Looped) -> Vec<u64> {
        use crate::scrobble::Heard::Report;
        let heard = looped.app.scrobble_outbox.heard.iter();
        let plays = heard.filter_map(|(_, told)| match told {
            Report(_, music::Report::Playing, at) => Some(at.as_secs()),
            _ => None,
        });
        plays.collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_started_from_a_moment_is_there_as_soon_as_it_begins() {
        let mut looped = on_a_moment().await;
        let discord = on_discord(&mut looped);
        looped.press_code(KeyCode::Enter).await;
        let search = looped.app.tell_presence().cover.expect("looked up");
        looped.started().await;
        // The engine has yet to say where it is.
        assert!(looped.bar().contains("1:23"), "{}", looped.bar());
        assert_eq!(told_playing(&looped), [83], "to the service");
        let shared = looped.app.session_here().position;
        assert_eq!(shared.as_secs(), 83, "to a Sonora Session");
        // Its cover found meanwhile, Discord is told again.
        let found = crate::presence::Found {
            query: search.query,
            cover: Ok(Some("https://i.test/cover.jpg".into())),
        };
        looped.carry_out(Action::CoverFound(found)).await;
        discord_shows(&mut looped, &discord, ("Song a", 83));
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_chosen_again_while_it_plays_is_at_its_top_as_soon_as_it_begins() {
        let mut looped = playing(&["1", "2"]).await;
        three_minutes_in(&mut looped).await;
        assert!(looped.bar().contains("3:00"), "{}", looped.bar());
        looped.press_code(KeyCode::Enter).await;
        looped.started().await;
        assert!(!looped.bar().contains("3:00"), "{}", looped.bar());
        assert_eq!(told_playing(&looped), [0, 0], "to the service");
    }

    #[tokio::test(start_paused = true)]
    async fn a_seek_before_a_song_skipped_to_has_started_counts_from_its_own_top() {
        use crate::scrobble::Heard::Report;
        for (key, lands, bar) in [('.', 10, "0:10"), (',', 0, "0:00")] {
            let mut looped = playing(&["1", "2"]).await;
            three_minutes_in(&mut looped).await;
            looped.press('n').await;
            looped.press(key).await;
            let told: Vec<_> = looped.commands.try_iter().collect();
            assert!(
                matches!(
                    told.as_slice(),
                    [.., crate::playback::Cmd::Play(id), crate::playback::Cmd::Seek(at)]
                        if id.as_str() == "2" && at.as_secs() == lands
                ),
                "{key}: {} told",
                told.len()
            );
            looped.started().await;
            assert!(looped.bar().contains(bar), "{key}: {}", looped.bar());
            // The song before it was left where it was, not where that lands.
            let mut heard = looped.app.scrobble_outbox.heard.iter();
            let left = heard.find_map(|(_, told)| match told {
                Report(id, music::Report::Stopped, at) if id.as_str() == "1" => Some(at.as_secs()),
                _ => None,
            });
            assert_eq!(left, Some(180), "{key}");
        }
    }

    /// The engine says where it is, each second up to `secs`.
    async fn plays_for(looped: &mut Looped, secs: u64) {
        for at in 1..=secs {
            let at = crate::playback::PlaybackEvent::Position(Duration::from_secs(at));
            looped.carry_out(Action::Playback(at)).await;
        }
    }

    /// The listens the service was told of: each as it begins, then as it
    /// ends, with how much of it was heard.
    fn listens(looped: &Looped) -> Vec<String> {
        use crate::scrobble::Heard;
        let heard = looped.app.scrobble_outbox.heard.iter();
        let told = heard.filter_map(|(_, told)| match told {
            Heard::Began(id, _) => Some(format!("{id} began")),
            Heard::Streamed(it) => Some(format!("{} heard {}s", it.id, it.played.as_secs())),
            _ => None,
        });
        told.collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_chosen_again_while_it_plays_is_a_listen_of_its_own() {
        let mut looped = playing(&["1", "2"]).await;
        looped.started().await;
        plays_for(&mut looped, 90).await;
        looped.press_code(KeyCode::Enter).await;
        looped.started().await;
        let two = ["1 began", "1 heard 90s", "1 began"];
        assert_eq!(listens(&looped), two);
        // Fetched again for another quality or output, it plays on.
        looped.carry_out(Action::ReloadTrack).await;
        looped.started().await;
        assert_eq!(listens(&looped), two);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_the_service_s_app_resumes_here_goes_on_with_its_listen() {
        use music::connect::{Command, QueuedTrack, Snapshot, Start};
        let mut looped = beside_soloist(true).await;
        looped.press_code(KeyCode::Enter).await;
        looped.started().await;
        plays_for(&mut looped, 90).await;
        let state = Snapshot {
            track: Some(QueuedTrack::new("a".into(), false)),
            position: Duration::from_secs(90),
            playing: true,
            ..Snapshot::default()
        };
        let start = Command::Start(Start {
            state: state.into(),
            ..Start::default()
        });
        let asked = crate::playback::PlaybackEvent::Commanded(start);
        looped.carry_out(Action::Playback(asked)).await;
        looped.started().await;
        assert_eq!(listens(&looped), ["a began"]);
        assert!(looped.bar().contains("1:30"), "{}", looped.bar());
    }

    #[tokio::test(start_paused = true)]
    async fn w_lists_the_songs_like_the_one_opened_under_its_page_once_they_are_read() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["a", "b"].map(song).to_vec()),
            tracks: [("radio of a".to_owned(), ["a", "x", "y"].map(song).to_vec())].into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("SONG") && drawn.contains("MORE LIKE THIS"),
            "{drawn}"
        );
        assert!(
            drawn.contains("Song x") && drawn.contains("Song y"),
            "{drawn}"
        );
        // A song no station is built on has its page without them.
        looped.press_code(KeyCode::Esc).await;
        looped.press('j').await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("SONG") && !drawn.contains("MORE LIKE THIS"),
            "{drawn}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_s_page_offers_no_song_made_by_ai_after_it_once_they_are_not_allowed() {
        for (ai, shown) in [(false, false), (true, true)] {
            let mut looped = marking(ai).await;
            looped.press('w').await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains("MORE LIKE THIS") && drawn.contains("Song b"));
            assert_eq!(drawn.contains("Song m1"), shown, "{drawn}");
        }
    }

    /// Which of `songs` the queue shows, in the order it draws them.
    async fn queue_drawn(looped: &mut Looped, songs: &[&'static str]) -> Vec<&'static str> {
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        if let Some(shown) = looped.app.on_key(key(KeyCode::Char('Q'))) {
            looped.carry_out(shown).await;
        }
        let drawn = screen(looped);
        assert!(drawn.contains("Queue"), "the queue is drawn:\n{drawn}");
        if let Some(closed) = looped.app.on_key(key(KeyCode::Esc)) {
            looped.carry_out(closed).await;
        }
        let mut shown: Vec<(usize, &str)> = songs
            .iter()
            .filter_map(|song| Some((drawn.find(song)?, *song)))
            .collect();
        shown.sort();
        shown.into_iter().map(|(_, song)| song).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn songs_made_by_ai_leave_what_is_to_come_once_not_allowed_and_one_started_by_hand_plays()
    {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["a", "m1", "b", "m2"].map(song).to_vec()),
            marked: Some(vec!["m1".into(), "m2".into()]),
            ..Default::default()
        };
        let songs = ["Song a", "Song m1", "Song b", "Song m2"];
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        looped.all_fetched().await;
        assert_eq!(looped.line_up(), ["preload m1"], "AI music allowed");
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);

        // Turned off: what is to come is asked about, and the song lined up
        // behind is taken back.
        looped.app.config.playback.ai = false;
        looped.carry_out(Action::Tick).await;
        assert_eq!(looped.line_up(), ["unline", "preload b"]);
        assert_eq!(queue_drawn(&mut looped, &songs).await, ["Song a", "Song b"]);
        let listed = looped.shelf.listed.lock().expect("listed").clone();
        let asked: Vec<&String> = listed.iter().filter(|l| l.starts_with("marks")).collect();
        assert_eq!(asked, ["marks of m1, b, m2"], "once");

        // Turned on again, nothing comes back.
        looped.app.config.playback.ai = true;
        looped.carry_out(Action::Tick).await;
        assert_eq!(queue_drawn(&mut looped, &songs).await, ["Song a", "Song b"]);

        // Started by hand, a song made by AI plays, and the one after it
        // that is too is left out.
        looped.app.config.playback.ai = false;
        let down = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        if let Some(moved) = looped.app.on_key(down) {
            looped.carry_out(moved).await;
        }
        looped.press_code(KeyCode::Enter).await;
        let playing = looped.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!(playing, Some("Song m1"));
        assert_eq!(
            queue_drawn(&mut looped, &songs).await,
            ["Song a", "Song m1", "Song b"]
        );
    }

    #[test]
    fn songs_made_by_ai_are_asked_about_once_at_a_time_and_an_account_left_answers_for_nothing() {
        let marking = || {
            crate::catalogue::Session::sample_with(std::sync::Arc::new(crate::catalogue::Shelf {
                marked: Some(Vec::new()),
                ..Default::default()
            }))
        };
        let song = |n: u64| crate::domain::Track {
            id: crate::domain::TrackId::from(n),
            ..crate::domain::Track::sample(&format!("Song {n}"), "Someone", Duration::from_secs(9))
        };
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        app.config.playback.ai = false;
        app.queue = crate::playback::Queue::new((1..=3).map(song).collect(), 0);
        assert!(
            app.update(Action::Tick).is_none(),
            "a service that marks none"
        );
        app.session = Some(marking());
        let asked = app.update(Action::Tick);
        assert!(
            matches!(&asked, Some(Action::AskAiMarks(t)) if t.len() == 2),
            "{asked:?}"
        );
        assert!(app.update(Action::Tick).is_none(), "one ask at a time");

        let left = marking();
        let marked = vec![crate::domain::TrackId::from(2)];
        let late = Action::AiMarked {
            from: left,
            read: Ok(marked.clone()),
        };
        app.update(late);
        assert_eq!(app.queue.len(), 3, "an account left says nothing of these");

        // A new account asks again, the answer the last one waited on
        // never coming.
        app.update(Action::SessionOpened(marking()));
        app.queue = crate::playback::Queue::new((1..=3).map(song).collect(), 0);
        let asked = app.update(Action::Tick);
        assert!(matches!(asked, Some(Action::AskAiMarks(_))), "{asked:?}");
        let ours = app.session.clone().expect("signed in");
        app.queue_list.selected = 2;
        app.update(Action::AiMarked {
            from: ours,
            read: Ok(marked),
        });
        let titles: Vec<String> = app.queue.coming().map(|t| t.title.clone()).collect();
        assert_eq!(titles, ["Song 3"]);
        assert_eq!(app.queue_list.selected, 1, "the highlight stays on Song 3");
    }

    #[tokio::test(start_paused = true)]
    async fn autoplay_queues_no_song_made_by_ai_once_they_are_not_allowed() {
        for (ai, queued) in [
            (false, vec!["Song a", "Song b"]),
            (true, vec!["Song a", "Song m1", "Song b", "Song m2"]),
        ] {
            let mut looped = marking(ai).await;
            looped.press_code(KeyCode::Enter).await;
            let at = crate::playback::PlaybackEvent::Position(Duration::from_secs(1));
            looped.carry_out(Action::Playback(at)).await;
            let songs = ["Song a", "Song m1", "Song b", "Song m2"];
            let shown = queue_drawn(&mut looped, &songs).await;
            assert_eq!(shown, queued, "AI allowed: {ai}");
        }
    }

    /// Song 1 of two playing with autoplay on, the songs of `radio` in the
    /// radio of Song 2.
    async fn running_low(radio: &[&str]) -> Looped {
        let song = |id: &&str| music::Track {
            id: Some((*id).into()),
            name: format!("Song {id}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "2"].iter().map(song).collect()),
            tracks: [("radio of 2".to_owned(), radio.iter().map(song).collect())].into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.app.config.playback.autoplay = true;
        looped.press_code(KeyCode::Enter).await;
        looped.started().await;
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn a_radio_the_network_lost_is_queued_once_the_next_song_has_started() {
        let mut looped = running_low(&["3"]).await;
        let songs = ["Song 1", "Song 2", "Song 3"];
        looped.shelf.expired.store(true, Ordering::Relaxed);
        at(&mut looped, 1).await;
        looped.shelf.expired.store(false, Ordering::Relaxed);
        looped.press('n').await;
        looped.started().await;
        at(&mut looped, 1).await;
        assert_eq!(queue_drawn(&mut looped, &songs).await, songs);
    }

    #[tokio::test(start_paused = true)]
    async fn a_radio_the_network_lost_plays_once_the_queue_has_run_out() {
        let mut looped = running_low(&["3"]).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.press('n').await;
        looped.started().await;
        at(&mut looped, 1).await;
        looped.shelf.expired.store(false, Ordering::Relaxed);
        let _ = told(&looped);
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        assert_eq!(told(&looped), ["play 3"]);
        assert!(looped.bar().contains("Song 3"), "{}", looped.bar());
    }

    #[tokio::test(start_paused = true)]
    async fn a_radio_that_came_back_empty_is_asked_for_once_a_song_and_once_more_at_the_end() {
        // TIDAL's client and Deezer's answer so when the network is out.
        let mut looped = running_low(&[]).await;
        let ended = || Action::Playback(crate::playback::PlaybackEvent::Finished(None));
        let asked = |looped: &Looped| {
            let listed = looped.shelf.listed.lock().expect("listed");
            listed.iter().filter(|l| *l == "radio of 2").count()
        };
        for secs in 1..=3 {
            at(&mut looped, secs).await;
        }
        assert_eq!(asked(&looped), 1, "not at each position");
        looped.carry_out(ended()).await;
        looped.started().await;
        for secs in 1..=3 {
            at(&mut looped, secs).await;
        }
        assert_eq!(asked(&looped), 2, "as Song 2 plays");
        looped.carry_out(ended()).await;
        assert_eq!(asked(&looped), 3, "as the queue runs out");
    }

    #[tokio::test(start_paused = true)]
    async fn autoplay_turned_off_takes_the_song_it_found_back_from_the_engine_and_the_music_ends() {
        let mut looped = running_low(&["3"]).await;
        at(&mut looped, 1).await;
        looped.press('n').await;
        looped.started().await;
        looped.all_fetched().await;
        let lined_up = looped.line_up();
        assert_eq!(lined_up.last().map(String::as_str), Some("preload 3"));
        keys(&mut looped, &[KeyCode::Char('Q'), KeyCode::Char('i')]).await;
        assert_eq!(looped.line_up(), ["unline"]);
        key(&mut looped, KeyCode::Esc).await;
        // Song 2 is the last one now: nothing follows it.
        let ended = crate::playback::PlaybackEvent::Finished(None);
        looped.carry_out(Action::Playback(ended)).await;
        let told = told(&looped);
        let started = |told: &String| told.starts_with("play") || told.starts_with("load");
        assert!(!told.iter().any(started), "{told:?}");
        assert!(looped.bar().contains("Song 2"), "{}", looped.bar());
        let songs = ["Song 1", "Song 2", "Song 3"];
        assert_eq!(queue_drawn(&mut looped, &songs).await, ["Song 1", "Song 2"]);
    }

    /// A video of 200 s on a service that marks sections in it, playing.
    async fn marked_video(sponsorblock: bool) -> Looped {
        let section = |start, end, recording| music::SkipSegment {
            start: Duration::from_secs(start),
            end: Duration::from_secs(end),
            recording: Duration::from_secs(recording),
        };
        let video = music::Track {
            id: Some("v1".into()),
            name: "Video".into(),
            duration: Duration::from_secs(200),
            playable: true,
            ..Default::default()
        };
        let marked = [
            section(0, 10, 200),
            section(70, 80, 200),
            section(60, 70, 200),
            section(120, 130, 150),
        ];
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![video]),
            segments: [("v1".to_owned(), marked.into())].into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.app.config.playback.sponsorblock = sponsorblock;
        looped.press_code(KeyCode::Enter).await;
        let started = crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        };
        looped.carry_out(Action::Playback(started)).await;
        let _ = seeks(&looped);
        looped
    }

    async fn at(looped: &mut Looped, secs: u64) {
        let at = crate::playback::PlaybackEvent::Position(Duration::from_secs(secs));
        looped.carry_out(Action::Playback(at)).await;
    }

    fn lookups(looped: &Looped) -> usize {
        let listed = looped.shelf.listed.lock().expect("listed");
        listed.iter().filter(|l| *l == "sections of v1").count()
    }

    #[tokio::test(start_paused = true)]
    async fn a_section_marked_in_the_video_playing_is_jumped_over_once_and_again_when_sought_back_into(
    ) {
        let mut looped = marked_video(true).await;
        at(&mut looped, 0).await;
        assert_eq!(lookups(&looped), 1, "asked as it plays");
        assert_eq!(
            seeks(&looped),
            [Duration::from_secs(10)],
            "past the opening"
        );
        assert_eq!(looped.app.now_playing.position, Duration::from_secs(10));
        // Sent as the loop sends it, once the actions have settled, by a
        // task of its own.
        let app = &mut looped.app;
        let _ = crate::scrobble::drain(&app.scrobblers, &mut app.scrobble_outbox);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let heard = looped.shelf.heard.lock().expect("heard").clone();
        assert!(heard.contains(&"v1 Playing at 10s".to_owned()), "{heard:?}");
        assert_eq!(
            looped.app.status.as_deref(),
            Some("skipped to 0:10, past a section marked on SponsorBlock")
        );
        at(&mut looped, 1).await;
        assert!(seeks(&looped).is_empty(), "the seek is still landing");
        at(&mut looped, 10).await;
        at(&mut looped, 61).await;
        assert_eq!(seeks(&looped), [Duration::from_secs(80)], "both, at once");
        at(&mut looped, 80).await;
        at(&mut looped, 125).await;
        assert!(seeks(&looped).is_empty(), "marked on another cut");
        at(&mut looped, 75).await;
        assert_eq!(
            seeks(&looped),
            [Duration::from_secs(80)],
            "sought back into"
        );
        at(&mut looped, 80).await;
        assert_eq!(lookups(&looped), 1, "asked once");
        looped.app.config.playback.sponsorblock = false;
        at(&mut looped, 75).await;
        assert!(seeks(&looped).is_empty(), "turned off");
        // Turned on again, the video is asked about afresh.
        looped.app.config.playback.sponsorblock = true;
        at(&mut looped, 76).await;
        assert_eq!(lookups(&looped), 2);
        assert_eq!(seeks(&looped), [Duration::from_secs(80)]);
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_looked_up_until_skipping_is_turned_on_and_then_the_video_playing_is() {
        let mut looped = marked_video(false).await;
        at(&mut looped, 0).await;
        at(&mut looped, 61).await;
        assert_eq!(lookups(&looped), 0, "nothing left the app");
        assert!(seeks(&looped).is_empty());
        looped.app.config.playback.sponsorblock = true;
        at(&mut looped, 62).await;
        assert_eq!(lookups(&looped), 1);
        assert_eq!(seeks(&looped), [Duration::from_secs(80)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_file_deleted_as_it_plays_leaves_the_queue_and_the_list_and_the_next_track_starts() {
        let song = |n: &str| music::Track {
            id: Some(format!("local:/music/{n}.flac").as_str().into()),
            name: format!("Song {n}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "1", "2", "1", "3"].map(song).into()),
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("pl-9"),
                name: "Road".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        // Read again once the file is gone, as it leaves those holding it.
        looped.app.playlists.clear();
        let pressed = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE);
        assert!(looped.app.on_key(pressed).is_none(), "it asks first");
        looped.press('y').await;
        assert_eq!(looped.edits(), ["delete local:/music/1.flac"]);
        let titles = |tracks: Vec<&crate::domain::Track>| -> Vec<String> {
            tracks.into_iter().map(|t| t.title.clone()).collect()
        };
        let playing = looped.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!(playing, Some("Song 2"), "what followed it starts");
        let queued = looped.app.queue.entries();
        assert_eq!(
            titles(queued.into_iter().map(|(t, _)| t).collect()),
            ["Song 2", "Song 3"]
        );
        assert_eq!(
            titles(looped.app.tracks.iter().collect()),
            ["Song 2", "Song 3"]
        );
        assert_eq!(
            looped.app.status.as_deref(),
            Some("Song 1 deleted from the disk")
        );
        assert_eq!(looped.app.playlists.len(), 1, "the playlists read again");
        // Read again, the folder no longer has it.
        looped.carry_out(Action::LoadFavourites).await;
        assert_eq!(
            titles(looped.app.tracks.iter().collect()),
            ["Song 2", "Song 3"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_s_page_closed_by_the_deletion_of_its_file_comes_back_to_the_other_tracks() {
        // Opening the page cleared them, and nothing read them again.
        let song = |n: &str| music::Track {
            id: Some(format!("local:/music/{n}.flac").as_str().into()),
            name: format!("Song {n}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "2"].map(song).into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('w').await;
        assert!(looped.app.song.page.is_some(), "Song 1's page");
        key(&mut looped, KeyCode::Char('d')).await;
        looped.press('y').await;
        // The word that it was deleted names it.
        looped.app.status = None;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 2"), "{drawn}");
        assert!(!drawn.contains("Song 1"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_file_deleted_as_it_is_paused_leaves_the_next_track_waiting_paused() {
        use crate::playback::Cmd;
        let song = |n: &str| music::Track {
            id: Some(format!("local:/music/{n}.flac").as_str().into()),
            name: format!("Song {n}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "2"].map(song).into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        looped.all_fetched().await;
        looped.press(' ').await;
        assert!(!looped.app.now_playing.playing, "paused");
        assert!(looped.app.lined_up.is_some(), "Song 2 lined up behind it");
        // Paused five seconds in, the stream's quality told.
        looped
            .app
            .now_playing
            .place(std::time::Duration::from_secs(5));
        looped.app.now_playing.quality = Some("24-bit 96kHz".into());
        looped.app.now_playing.tier = crate::shell::nowplaying::Tier::Max;
        let bar = looped.bar();
        assert!(
            bar.contains("0:05") && bar.contains("24-bit 96kHz"),
            "{bar}"
        );
        let _ = looped.commands.try_iter().count();
        let pressed = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE);
        assert!(looped.app.on_key(pressed).is_none(), "it asks first");
        looped.press('y').await;
        let told: Vec<Cmd> = looped.commands.try_iter().collect();
        let started = |c: &Cmd| {
            matches!(
                c,
                Cmd::Play(_) | Cmd::PlayAt(..) | Cmd::Reload(..) | Cmd::Resume
            )
        };
        assert!(!told.iter().any(started), "nothing starts");
        assert!(
            told.iter().any(|c| matches!(c, Cmd::Stop)),
            "its file stops"
        );
        let waiting = looped.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!(waiting, Some("Song 2"), "the next one waits");
        assert!(!looped.app.now_playing.playing);
        assert!(looped.app.unloaded, "with nothing loaded");
        let bar = &looped.app.now_playing;
        assert_eq!(bar.position, std::time::Duration::ZERO, "from its top");
        assert_eq!(
            (bar.quality.as_deref(), bar.tier),
            (None, Default::default())
        );
        assert!(looped.app.lined_up.is_none(), "nothing behind it");
        let bar = looped.bar();
        assert!(bar.contains("Song 2") && !bar.contains("Song 1"), "{bar}");
        assert!(!bar.contains("0:05") && !bar.contains("24-bit"), "{bar}");
        // Play loads it.
        looped.press(' ').await;
        let told: Vec<Cmd> = looped.commands.try_iter().collect();
        let two = crate::domain::TrackId("local:/music/2.flac".into());
        let played = |c: &Cmd| matches!(c, Cmd::Play(id) if *id == two);
        assert!(told.iter().any(played), "Song 2 starts");
        assert!(looped.app.now_playing.playing);
    }

    #[tokio::test(start_paused = true)]
    async fn a_file_deleted_while_another_plays_leaves_the_music_on_and_lines_up_what_follows_it() {
        use crate::playback::Cmd;
        let song = |n: &str| music::Track {
            id: Some(format!("local:/music/{n}.flac").as_str().into()),
            name: format!("Song {n}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "2", "3"].map(song).into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        looped.all_fetched().await;
        assert_eq!(looped.line_up(), ["preload local:/music/2.flac"]);
        keys(&mut looped, &['j', 'd', 'y'].map(KeyCode::Char)).await;
        assert_eq!(looped.edits(), ["delete local:/music/2.flac"]);
        // The engine hears of the song it had lined up, and of nothing else.
        let told: Vec<Cmd> = looped.commands.try_iter().collect();
        let lined_up = matches!(
            told.as_slice(),
            [Cmd::Unline, Cmd::Preload(id)] if id.as_str() == "local:/music/3.flac"
        );
        assert!(lined_up, "{} told", told.len());
        let bar = looped.bar();
        assert!(bar.contains("Song 1"), "{bar}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_deleted_file_playing_last_stops_the_music_and_leaves_the_history() {
        use crate::playback::Cmd;
        let song = |n: &str| music::Track {
            id: Some(format!("local:/music/{n}.flac").as_str().into()),
            name: format!("Song {n}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["2", "1", "1"].map(song).into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let history = std::env::temp_dir().join(format!("deleted-{}.json", std::process::id()));
        looped.app.history_file = Some(history.clone());
        // Song 2 played, then the first copy of Song 1, the other one after it.
        looped.press_code(KeyCode::Enter).await;
        looped.press('j').await;
        looped.press_code(KeyCode::Enter).await;
        let gone = crate::domain::TrackId("local:/music/1.flac".into());
        let played = |looped: &Looped| looped.app.queue.history().any(|t| t.id == gone);
        assert!(played(&looped));
        // The queue and the history open on their last rows.
        looped.app.queue_list.selected = 2;
        looped.app.history_list.selected = 1;
        let _ = looped.commands.try_iter().count();
        let pressed = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE);
        assert!(looped.app.on_key(pressed).is_none(), "it asks first");
        looped.press('y').await;
        let told: Vec<Cmd> = looped.commands.try_iter().collect();
        assert!(told.iter().any(|c| matches!(c, Cmd::Stop)), "it stops");
        let started = told.iter().any(|c| matches!(c, Cmd::Play(_)));
        assert!(
            !started,
            "and nothing starts, the copy before it least of all"
        );
        assert!(looped.app.now_playing.track.is_none());
        assert!(!looped.app.now_playing.playing, "as the media keys hear it");
        let queued = looped.app.queue.entries();
        let queued: Vec<&str> = queued.iter().map(|(t, _)| &*t.title).collect();
        assert_eq!(queued, ["Song 2"]);
        assert!(!played(&looped), "nor is it in the history");
        let kept = crate::playback::load_history(&history, &Default::default());
        let _ = std::fs::remove_file(&history);
        let kept: Vec<&str> = kept.iter().map(|t| &*t.title).collect();
        assert_eq!(kept, ["Song 2"], "as saved");
        let cursors = (
            looped.app.queue_list.selected,
            looped.app.history_list.selected,
        );
        assert_eq!(cursors, (0, 0), "on what is left");
    }

    #[tokio::test(start_paused = true)]
    async fn the_file_s_date_ticked_in_the_tags_form_is_kept_by_the_write_and_remembered() {
        let song = music::Track {
            id: Some("local:/music/1.flac".into()),
            name: "Song 1".into(),
            artists: "Band".into(),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let kept = std::env::temp_dir().join(format!("dates-{}.json", std::process::id()));
        looped.app.state_path = Some(kept.clone());
        let key = |looped: &mut Looped, code: KeyCode| {
            looped.app.on_key(KeyEvent::new(code, KeyModifiers::NONE))
        };
        looped.press('T').await;
        assert!(screen(&mut looped).contains("  [ ] Keep file date"));
        // The last line, ticked.
        assert!(key(&mut looped, KeyCode::Up).is_none());
        assert!(key(&mut looped, KeyCode::Char(' ')).is_none());
        let saved = std::fs::read_to_string(&kept).unwrap_or_default();
        let _ = std::fs::remove_file(&kept);
        assert!(screen(&mut looped).contains("› [x] Keep file date"));
        let saved: crate::state::State = serde_json::from_str(&saved).expect("the state written");
        assert!(saved.keep_tag_dates, "remembered as soon as ticked");
        assert!(key(&mut looped, KeyCode::Down).is_none());
        for c in " (live)".chars() {
            assert!(
                key(&mut looped, KeyCode::Char(c)).is_none(),
                "into the form"
            );
        }
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(
            looped.edits(),
            ["tags local:/music/1.flac: Song 1 (live), dates kept"]
        );
        // The form opens ticked from then on.
        looped.press('T').await;
        assert!(screen(&mut looped).contains("  [x] Keep file date"));
    }

    #[tokio::test(start_paused = true)]
    async fn tags_written_to_the_track_playing_rename_it_everywhere_and_the_music_goes_on() {
        use crate::playback::Cmd;
        let song = |n: &str| music::Track {
            id: Some(format!("local:/music/{n}.flac").as_str().into()),
            name: format!("Song {n}"),
            artists: "Band".into(),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["1", "2"].map(song).into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let history = std::env::temp_dir().join(format!("tagged-{}.json", std::process::id()));
        looped.app.history_file = Some(history.clone());
        looped.press_code(KeyCode::Enter).await;
        let before = looped.app.session.clone().expect("a session");
        let listed = |looped: &Looped| looped.shelf.listed.lock().expect("listed").len();
        let read = listed(&looped);
        let _ = looped.commands.try_iter().count();
        looped.press('T').await;
        for c in " (live)".chars() {
            let typed = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
            assert!(looped.app.on_key(typed).is_none(), "into the form");
        }
        looped.press_code(KeyCode::Enter).await;
        assert_eq!(looped.edits(), ["tags local:/music/1.flac: Song 1 (live)"]);
        let after = looped.app.session.as_ref().expect("a session");
        assert!(
            !std::sync::Arc::ptr_eq(&before, after),
            "the folder read again"
        );
        let told: Vec<Cmd> = looped.commands.try_iter().collect();
        let stopped = |c: &Cmd| matches!(c, Cmd::Attach { .. } | Cmd::Stop | Cmd::Play(_));
        assert!(!told.iter().any(stopped), "the music goes on");
        let titles = |tracks: Vec<&crate::domain::Track>| -> Vec<String> {
            tracks.into_iter().map(|t| t.title.clone()).collect()
        };
        let playing = looped.app.now_playing.track.as_ref().map(|t| &*t.title);
        assert_eq!(playing, Some("Song 1 (live)"));
        let queued = looped.app.queue.entries();
        let queued = titles(queued.into_iter().map(|(t, _)| t).collect());
        assert_eq!(queued, ["Song 1 (live)", "Song 2"]);
        let played = titles(looped.app.queue.history().collect());
        assert_eq!(played, ["Song 1 (live)"]);
        let kept = crate::playback::load_history(&history, &Default::default());
        let _ = std::fs::remove_file(&history);
        assert_eq!(titles(kept.iter().collect()), ["Song 1 (live)"], "as saved");
        let service = kept[0].service.as_deref();
        assert_eq!(service, Some("sample"), "still where it was played");
        assert_eq!(
            titles(looped.app.tracks.iter().collect()),
            ["Song 1 (live)", "Song 2"]
        );
        assert!(listed(&looped) > read, "the Tracks section read again");
        assert_eq!(
            looped.app.status.as_deref(),
            Some("tags of Song 1 (live) written")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn tags_the_disk_refuses_stay_in_the_form_with_the_reason() {
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![music::Track {
                id: Some("local:/music/locked.flac".into()),
                name: "Song 1".into(),
                playable: true,
                ..Default::default()
            }]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('T').await;
        typed(&mut looped, " (live)");
        let write = looped.app.on_key(KeyCode::Enter.into());
        looped.send(write);
        // On its way: what is typed now would not be in the file.
        typed(&mut looped, "x");
        let drawn = screen(&mut looped);
        assert!(drawn.contains("› Title          Song 1 (live)_"), "{drawn}");
        assert!(drawn.contains("saving "), "{drawn}");

        looped.carry_out_refused(Action::Tick).await;
        // Said in the form too, which stays once the status line is empty,
        // and still fits a terminal it fills.
        looped.app.status = None;
        let drawn = screen_of(&mut looped, 22);
        for shown in [
            "╭ Tags ",
            "› Title          Song 1 (live)_",
            "cannot write /music/locked.flac: permission denied",
            "Up and down to move, Enter to write, Esc to leave.",
        ] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
        // The next key takes it down, and what the form no longer covers is
        // written again: a cover there is a cell the diff skips.
        looped.app.repaint = crate::shell::Repaint::default();
        typed(&mut looped, "!");
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("› Title          Song 1 (live)!_"),
            "{drawn}"
        );
        assert!(!drawn.contains("permission denied"), "{drawn}");
        assert!(looped.app.repaint == crate::shell::Repaint::Redraw);

        // Put back as it was, the title is written all the same: the write
        // that failed may be half done. With no session left to write it,
        // the form does not wait.
        keys(&mut looped, &[KeyCode::Backspace; 8]).await;
        looped.app.session = None;
        let write = looped.app.on_key(KeyCode::Enter.into());
        looped.carry_out_refused(write.expect("a write")).await;
        let drawn = screen(&mut looped);
        for shown in ["› Title          Song 1_", "not signed in"] {
            assert!(drawn.contains(shown), "{shown}:\n{drawn}");
        }
    }

    /// A process has one scan of folders at a time, the last asked for
    /// stopping the others, so one test at a time reads an album's.
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// The Tracks section over an album of three songs in `dir`, the cursor
    /// on the first. sonora itself reads and writes them, as it alone says
    /// which files of an album a new year goes into, and in what order.
    async fn on_an_album(dir: &std::path::Path) -> (Looped, [std::path::PathBuf; 3]) {
        use music::MusicProvider as _;
        let album = dir.join("Kind of Blue");
        std::fs::create_dir_all(&album).expect("a folder");
        let songs = ["1", "2", "3"].map(|n| album.join(n).with_extension("wav"));
        for song in &songs {
            std::fs::write(song, silence()).expect("a song");
        }
        let provider = std::sync::Arc::new(local::LocalProvider::new(
            dir.to_owned(),
            storage::Database::at(dir.join("state.sqlite")),
            storage::Cache::at(dir.join("cache.sqlite")),
        ));
        let read = loop {
            let ticket = music::progress::reserve();
            let folders = vec![album.clone()];
            match provider.scan(folders, ticket, Default::default()).await {
                Ok(read) => break read,
                Err(why) => assert!(cut_short(&why.to_string()), "{why}"),
            }
        };
        let empty = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(empty, Section::Tracks).await;
        looped.app.config.local.folders = vec![album.display().to_string()];
        let session = crate::catalogue::Session::open(provider, read);
        looped.app.session = Some(session.into());
        looped.carry_out(Action::LoadFavourites).await;
        let listed: Vec<&str> = looped.app.tracks.iter().map(|t| &*t.title).collect();
        assert_eq!(listed, ["1", "2", "3"]);
        (looped, songs)
    }

    /// Whether a scan failed `why` another began meanwhile: a test that has
    /// the folders of a sample read again asks for one too, without `TURN`.
    fn cut_short(why: &str) -> bool {
        why.contains("local scan was cancelled")
    }

    /// A second of silence in a WAV file, which says nothing of itself.
    fn silence() -> Vec<u8> {
        let second = 8000_u32.to_le_bytes();
        let mut wav = [
            *b"RIFF",
            8036_u32.to_le_bytes(),
            *b"WAVE",
            *b"fmt ",
            [16, 0, 0, 0],
            [1, 0, 1, 0],
            second,
            second,
            [1, 0, 8, 0],
            *b"data",
            second,
        ]
        .concat();
        wav.resize(wav.len() + 8000, 128);
        wav
    }

    /// `T` on the song under the cursor, and `year` typed over its year.
    async fn year_typed(looped: &mut Looped, year: &str) {
        looped.press('T').await;
        keys(looped, &[KeyCode::Down; 8]).await;
        keys(looped, &[KeyCode::Backspace; 4]).await;
        typed(looped, year);
    }

    /// Enter in the form of tags, and why it was refused where it was. Again
    /// where the folders were to be read first and that was cut short.
    async fn entered(looped: &mut Looped) -> Option<String> {
        loop {
            let write = looped.app.on_key(KeyCode::Enter.into()).expect("a write");
            looped.carry_out_refused(write).await;
            let form = looped.app.tag_form.as_ref();
            let refused = form.map(|form| form.refused.clone().expect("an answer"));
            if !refused.as_deref().is_some_and(cut_short) {
                return refused;
            }
        }
    }

    /// What the file `song` says of it.
    async fn said(looped: &Looped, song: &std::path::Path) -> music::TrackTags {
        let session = looped.app.session.clone().expect("signed in");
        let id = crate::domain::TrackId(format!("local:{}", song.display()));
        session.track_tags(&id).await.expect("its tags")
    }

    /// The year each of `songs` says.
    async fn years(looped: &Looped, songs: &[std::path::PathBuf]) -> Vec<String> {
        let mut years = Vec::new();
        for song in songs {
            years.push(said(looped, song).await.date);
        }
        years
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_year_one_song_of_the_album_refused_is_in_all_of_them_once_it_is_written() {
        let _turn = TURN.lock().await;
        let dir = scratch("refused");
        let (mut looped, songs) = on_an_album(&dir).await;
        std::fs::write(&songs[1], "cut short").expect("cut short");
        year_typed(&mut looped, "2010").await;
        for _ in 0..2 {
            let refused = entered(&mut looped)
                .await
                .expect("refused while it is cut short");
            assert!(refused.contains("2.wav"), "{refused}");
        }
        std::fs::write(&songs[1], silence()).expect("whole again");
        assert_eq!(entered(&mut looped).await, None);
        assert_eq!(years(&looped, &songs).await, ["2010"; 3]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_title_leaves_each_song_of_the_album_the_year_it_says() {
        let _turn = TURN.lock().await;
        let dir = scratch("titled");
        let (mut looped, songs) = on_an_album(&dir).await;
        year_typed(&mut looped, "2010").await;
        assert_eq!(entered(&mut looped).await, None);
        std::fs::write(&songs[2], silence()).expect("a song of no year");
        looped.press('T').await;
        typed(&mut looped, "So What");
        assert_eq!(entered(&mut looped).await, None);
        assert_eq!(years(&looped, &songs).await, ["2010", "2010", ""]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn tags_written_on_an_album_s_page_have_what_it_says_read_again_there_and_behind_it() {
        use crate::library::{AboutAlbum, ArtistPage, PageKind};
        let song = music::Track {
            id: Some("local:/music/1.flac".into()),
            name: "Song 1".into(),
            playable: true,
            ..Default::default()
        };
        let album = |artists: &str| music::Album {
            artists: artists.into(),
            ..Default::default()
        };
        let ids = ["al-1", "al-2", "al-3"];
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song.clone()]),
            tracks: ids.map(|id| (id.to_owned(), vec![song.clone()])).into(),
            albums: ids.map(|id| (id.to_owned(), album("Miles Davis"))).into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let tracks = looped.app.tracks.clone();
        let page = |kind, id: &str, top_tracks| {
            let about = Some(AboutAlbum {
                artist: "Mile Davis".into(),
                ..Default::default()
            });
            Some(ArtistPage {
                kind,
                id: id.into(),
                about,
                top_tracks,
                ..Default::default()
            })
        };
        // One behind lists the track, one does not, and two are artists',
        // one of them under the id of an album.
        let behind = [
            page(PageKind::Album, "al-1", tracks.clone()),
            page(PageKind::Album, "al-2", Vec::new()),
            page(PageKind::Artist, "al-3", tracks.clone()),
            page(PageKind::Artist, "al-1", tracks.clone()),
        ];
        for page in behind {
            looped.app.artist.page = page;
            looped.app.push_level();
        }
        looped.app.artist.page = page(PageKind::Album, "al-1", tracks.clone());
        let written = Action::WriteTags {
            request: crate::shell::RequestId::default(),
            id: tracks[0].id.clone(),
            title: "Song 1".into(),
            tags: Default::default(),
            new_year: false,
        };
        looped.carry_out(written).await;
        let said = |open: &crate::shell::artistview::Open| {
            let about = open.page.as_ref().and_then(|page| page.about.as_ref());
            about.expect("what it says").artist.clone()
        };
        assert_eq!(said(&looped.app.artist), "Miles Davis");
        let back = looped.app.back.iter().map(|level| said(&level.artist));
        let back: Vec<String> = back.collect();
        let left = "Mile Davis";
        assert_eq!(back, ["Miles Davis", left, left, left]);
        let read = looped.shelf.read.lock().expect("what was read").clone();
        assert_eq!(read, ["album al-1"], "once, and no other");
    }

    #[tokio::test(start_paused = true)]
    async fn tags_written_after_the_service_was_left_leave_the_queue_and_the_history_alone() {
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![music::Track {
                id: Some("local:/music/1.flac".into()),
                name: "Song 1".into(),
                playable: true,
                ..Default::default()
            }]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        let renamed = crate::domain::Track {
            title: "Song 1 (live)".into(),
            ..looped.app.queue.current().cloned().expect("playing")
        };
        // Another service's session: another folder signed in to since.
        let other = crate::catalogue::Session::sample_with(Default::default());
        looped
            .carry_out(Action::TagsWritten {
                session: other,
                track: Box::new(renamed),
                albums: Vec::new(),
            })
            .await;
        let queued = looped.app.queue.entries();
        let queued: Vec<&str> = queued.iter().map(|(t, _)| &*t.title).collect();
        assert_eq!(queued, ["Song 1"]);
        let played: Vec<&str> = looped.app.queue.history().map(|t| &*t.title).collect();
        assert_eq!(played, ["Song 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn tags_written_wait_for_the_folder_being_read_again_after_others_even_on_a_service_left()
    {
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![music::Track {
                id: Some("local:/music/1.flac".into()),
                name: "Song 1".into(),
                playable: true,
                ..Default::default()
            }]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        let rescans = std::sync::Arc::clone(&looped.app.rescans);
        let reading = rescans.lock().await;
        let tags = music::TrackTags {
            title: "Song 1 (live)".into(),
            ..Default::default()
        };
        let written = Action::WriteTags {
            request: crate::shell::RequestId::default(),
            id: looped.app.tracks[0].id.clone(),
            title: "Song 1".into(),
            tags: Box::new(tags),
            new_year: false,
        };
        looped.carry_out(written).await;
        assert_eq!(looped.app.tracks[0].title, "Song 1");
        drop(reading);
        looped.carry_out(Action::Tick).await;
        assert_eq!(looped.app.tracks[0].title, "Song 1 (live)");
        looped.app.leave_service();
        assert!(std::sync::Arc::ptr_eq(&rescans, &looped.app.rescans));
    }

    type Search = tokio::task::JoinHandle<()>;

    /// Two files, the first playing, and a lyrics search out for the one
    /// numbered `of`, which never ends by itself.
    async fn looking_up(of: usize) -> (Looped, Vec<crate::domain::Track>, Search) {
        let song = |n: u8| music::Track {
            id: Some(format!("local:/music/{n}.flac").into()),
            name: format!("Song {n}"),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song(1), song(2)]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press_code(KeyCode::Enter).await;
        let files = looped.app.tracks.clone();
        let search = tokio::spawn(std::future::pending::<()>());
        looped.app.lyrics_task = Some((files[of].id.clone(), search.abort_handle()));
        (looped, files, search)
    }

    async fn given_up(search: Search) -> bool {
        let ended = tokio::time::timeout(Duration::from_secs(1), search).await;
        matches!(ended, Ok(Err(e)) if e.is_cancelled())
    }

    #[tokio::test(start_paused = true)]
    async fn the_next_lyrics_search_gives_up_the_one_before() {
        let (mut looped, files, before) = looking_up(1).await;
        looped.send(Some(Action::LoadLyrics(files[0].id.clone())));
        // Given up in turn before it runs: it would ask the lyrics sites.
        let (of, search) = looped.app.lyrics_task.take().expect("a search");
        search.abort();
        assert_eq!(of, files[0].id);
        // Marked as asked for, without which its answer is dropped.
        let held = looped.app.lyrics.found.get(&of);
        assert_eq!(held, Some(&crate::shell::lyricsview::Found::Searching));
        assert!(given_up(before).await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_out_for_a_track_is_started_over_as_the_pane_asks_again() {
        // Its length may have come since, which the sheets are matched by.
        let (mut looped, files, search) = looking_up(0).await;
        let opened = looped.app.update(Action::ToggleLyrics);
        assert!(
            matches!(opened, Some(Action::LoadLyrics(ref id)) if *id == files[0].id),
            "{opened:?}"
        );
        search.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn tags_written_have_the_lyrics_of_the_track_playing_looked_up_by_the_new_ones() {
        let (mut looped, files, search) = looking_up(0).await;
        let nothing = || Action::LyricsLoaded {
            id: files[0].id.clone(),
            found: crate::shell::lyricsview::Found::Nothing,
        };
        // By hand from here: a search carried out asks the lyrics sites.
        looped.app.update(Action::ToggleLyrics);
        looped.app.update(nothing());
        let live = |track: &crate::domain::Track| crate::domain::Track {
            title: format!("{} (live)", track.title),
            ..track.clone()
        };
        // What the loop asks the lyrics by next, if it does.
        let looked_up = |looped: &mut Looped, written: crate::domain::Track| {
            looped.send(Some(Action::TagsWritten {
                session: looped.app.session.clone().expect("signed in"),
                track: Box::new(written),
                albums: Vec::new(),
            }));
            match looped.rx.try_recv() {
                Ok(Action::LoadLyrics(id)) => looped.app.lyrics_ask(&id).map(|(q, _)| q),
                _ => None,
            }
        };
        // Another file's tags, and a change of the year, leave them be.
        for written in [live(&files[1]), files[0].clone()] {
            assert_eq!(looked_up(&mut looped, written), None);
            assert!(looped.app.lyrics_task.is_some(), "its search goes on");
            let drawn = screen(&mut looped);
            let said = "No lyrics found for this track.";
            assert!(drawn.contains(said), "{drawn}");
        }
        let by = looked_up(&mut looped, live(&files[0]));
        assert_eq!(by.map(|q| q.title).as_deref(), Some("Song 1 (live)"));
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Looking for the words…"), "{drawn}");

        // A code written is a new question: a source may list the
        // recording by it under another name.
        let coded = crate::domain::Track {
            isrc: Some("USRC12100001".into()),
            ..live(&files[0])
        };
        let by = looked_up(&mut looped, coded.clone());
        assert_eq!(by.and_then(|q| q.isrc), music::Isrc::read("USRC12100001"));
        assert_eq!(looked_up(&mut looped, coded), None);
        // And so is one taken off: the words may be those it found.
        let by = looked_up(&mut looped, live(&files[0]));
        assert_eq!(by.map(|q| q.isrc), Some(None));

        // With the pane shut, they are as it opens again.
        looped.app.update(nothing());
        looped.app.update(Action::ToggleLyrics);
        assert_eq!(looked_up(&mut looped, files[0].clone()), None);
        let opened = looped.app.update(Action::ToggleLyrics);
        assert!(matches!(opened, Some(Action::LoadLyrics(_))), "{opened:?}");

        // The search by the old title cannot answer last.
        assert!(given_up(search).await);
    }

    #[tokio::test(start_paused = true)]
    async fn tags_written_leave_the_track_playing_the_length_its_stream_gave() {
        // Its file states none, and a scan of it guesses: 2:50 this time.
        let (mut looped, files, search) = looking_up(0).await;
        let length = Duration::from_secs(200);
        let guessed = crate::domain::Track {
            duration: Duration::from_secs(170),
            ..files[0].clone()
        };
        let stream = crate::playback::PlaybackEvent::Length {
            id: None,
            duration: length,
        };
        looped.app.update(Action::Playback(stream));
        looped.app.update(Action::ToggleLyrics);
        looped.app.update(Action::LyricsLoaded {
            id: files[0].id.clone(),
            found: crate::shell::lyricsview::Found::Nothing,
        });
        looped.send(Some(Action::TagsWritten {
            session: looped.app.session.clone().expect("signed in"),
            track: Box::new(guessed),
            albums: Vec::new(),
        }));
        let playing = looped.app.now_playing.track.as_ref();
        assert_eq!(playing.map(|track| track.duration), Some(length));
        let drawn = screen(&mut looped);
        assert!(drawn.contains("3:20"), "{drawn}");

        // Its lyrics were asked by that length: a guess is no new question.
        let asked = looped.rx.try_recv();
        assert!(!matches!(asked, Ok(Action::LoadLyrics(_))), "{asked:?}");
        assert!(drawn.contains("No lyrics found for this track."), "{drawn}");
        // Another file's length is its own.
        let other = looped.app.as_playing(&files[1]);
        assert_eq!(other.duration, files[1].duration);
        search.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_deleted_file_all_the_repeating_queue_held_stops_the_music() {
        use crate::playback::Cmd;
        let shelf = crate::catalogue::Shelf {
            files: true,
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![music::Track {
                id: Some("local:/music/1.flac".into()),
                name: "Song 1".into(),
                playable: true,
                ..Default::default()
            }]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('r').await;
        assert_eq!(looped.app.queue.repeat, crate::playback::Repeat::All);
        looped.press_code(KeyCode::Enter).await;
        let _ = looped.commands.try_iter().count();
        let pressed = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE);
        assert!(looped.app.on_key(pressed).is_none(), "it asks first");
        looped.press('y').await;
        let told: Vec<Cmd> = looped.commands.try_iter().collect();
        assert!(told.iter().any(|c| matches!(c, Cmd::Stop)), "it stops");
        assert!(looped.app.now_playing.track.is_none());
        assert!(looped.app.queue.entries().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_year_goes_into_every_song_left_on_an_album_that_lost_one() {
        let _turn = TURN.lock().await;
        // Deleted with `d`, or by something else while the app runs.
        for (here, named) in [(true, "deleted"), (false, "lost")] {
            let dir = scratch(named);
            let (mut looped, songs) = on_an_album(&dir).await;
            if here {
                looped.app.tracklist.selected = 1;
                let asked = looped.app.on_key(KeyCode::Char('d').into());
                assert!(asked.is_none(), "it asks first");
                looped.press('y').await;
                looped.app.tracklist.selected = 0;
            } else {
                std::fs::remove_file(&songs[1]).expect("deleted");
            }
            assert!(!songs[1].exists(), "{named}");
            year_typed(&mut looped, "2010").await;
            assert_eq!(entered(&mut looped).await, None, "{named}");
            let left = [songs[0].clone(), songs[2].clone()];
            assert_eq!(years(&looped, &left).await, ["2010"; 2], "{named}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_year_goes_into_the_album_of_a_song_that_leaves_it_once_the_one_refused_is_gone()
    {
        let _turn = TURN.lock().await;
        let dir = scratch("leaves");
        let (mut looped, songs) = on_an_album(&dir).await;
        std::fs::write(&songs[1], "cut short").expect("cut short");
        year_typed(&mut looped, "2010").await;
        // The album's title is two lines above the year.
        keys(&mut looped, &[KeyCode::Up; 2]).await;
        typed(&mut looped, "Milestones");
        let refused = entered(&mut looped).await.expect("a refusal");
        assert!(refused.contains("2.wav"), "{refused}");
        std::fs::remove_file(&songs[1]).expect("deleted");
        assert_eq!(entered(&mut looped).await, None);
        let left = [songs[0].clone(), songs[2].clone()];
        assert_eq!(years(&looped, &left).await, ["2010"; 2]);
        assert_eq!(said(&looped, &songs[0]).await.album, "Milestones");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reading_of_new_releases_answers_with_what_it_heard_or_why_not_and_a_refusal_signs_out() {
        let client = std::sync::Arc::new(crate::catalogue::Session::sample());
        let today = jiff::civil::date(2026, 12, 8);
        let answer = |read| super::releases_read(&client, (6, None, 4), today, read);
        assert!(matches!(
            answer(Ok(Vec::new())),
            Action::ReleasesLoaded {
                asked: 4,
                months: 6,
                read: Ok(_),
                ..
            }
        ));
        let down = Err(crate::catalogue::Error::Other("down".into()));
        assert!(matches!(
            answer(down),
            Action::ReleasesLoaded { read: Err(why), .. } if why == "down"
        ));
        let expired = answer(Err(crate::catalogue::Error::Unauthorized));
        let expired = said_by(&client, expired);
        assert!(matches!(expired, Action::SessionExpired), "{expired:?}");
    }

    /// "Mine" open from the grid, holding the songs of `ids`.
    async fn mine_holding(ids: &[&str]) -> Looped {
        mine_with_cover(ids, None).await
    }

    /// As [`mine_holding`], the songs all under one `cover`.
    async fn mine_with_cover(ids: &[&str], cover: Option<&str>) -> Looped {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            cover: cover.map(Into::into),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("mine"),
                name: "Mine".into(),
                owned: true,
                ..Default::default()
            }],
            tracks: [("mine".to_owned(), ids.iter().copied().map(song).collect())].into(),
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Playlists).await;
        key(&mut looped, KeyCode::Enter).await;
        looped
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_open_as_the_session_expires_is_read_again_once_signed_in() {
        // Its tracks went with the session, and nothing asked for them: its
        // name stood over an empty list.
        let mut looped = mine_holding(&["1", "2"]).await;
        assert!(screen(&mut looped).contains("Song 1"));
        looped.carry_out(Action::SessionExpired).await;
        let again = crate::catalogue::Session::sample_with(looped.shelf.clone());
        let opened = Some(Action::SessionOpened(again));
        super::settle(&mut looped.app, opened, &looped.out, &mut looped.fetched);
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Loading"), "until it is here: {drawn}");
        looped.carry_out(Action::Tick).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 1"), "{drawn}");
        assert!(drawn.contains("Song 2"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_playlist_refused_for_an_expired_session_is_read_once_signed_in_again() {
        // Its opening was what the service refused, and its "Loading…" waited
        // on for good.
        let mut looped = mine_holding(&["1", "2"]).await;
        key(&mut looped, KeyCode::Esc).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        key(&mut looped, KeyCode::Enter).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("your session expired"), "{drawn}");
        looped.sign_in_again().await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 1"), "{drawn}");
        assert!(!drawn.contains("Loading"), "{drawn}");
    }

    /// `shelf` with a song and an album starred.
    fn starred(shelf: crate::catalogue::Shelf) -> crate::catalogue::Shelf {
        let song = music::Track {
            id: Some("1".into()),
            name: "Song 1".into(),
            playable: true,
            ..Default::default()
        };
        let album = music::Album {
            id: music::ItemId::provider("album"),
            name: "Album".into(),
            ..Default::default()
        };
        crate::catalogue::Shelf {
            tracks: [("album".to_owned(), vec![song.clone()])].into(),
            saved_tracks: Some(vec![song]),
            saved_albums: Some(vec![album].into()),
            ..shelf
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_or_a_folder_open_as_the_session_expires_is_still_there_once_signed_in() {
        // Nothing of theirs went with the session: read again, a page would
        // start over, and nothing would ever answer for a folder.
        use crate::shell::Showing;
        let (enter, h) = (KeyCode::Enter, KeyCode::Char('h'));
        let opened = [
            (Section::Albums, vec![enter], Showing::Artist),
            (Section::Tracks, vec![KeyCode::Char('w')], Showing::Song),
            (Section::Playlists, vec![h, enter], Showing::Cards),
        ];
        for (section, opens, shown) in opened {
            let mut looped = Looped::signed_in(starred(moods()), section).await;
            keys(&mut looped, &opens).await;
            assert_eq!(looped.app.showing(), shown);
            let (asked, before) = (looped.fetched, screen(&mut looped));
            looped.carry_out(Action::SessionExpired).await;
            looped.sign_in_again().await;
            assert_eq!(looped.fetched, asked, "{shown:?} was read again");
            assert_eq!(screen(&mut looped), before);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_moved_in_a_playlist_is_sent_as_the_order_the_service_has_then_the_one_wanted()
    {
        // Swapped, every move would be refused: the service checks the order
        // it is said to have against its own.
        let mut looped = mine_holding(&["1", "2", "3"]).await;
        looped.press('>').await;
        looped.press('<').await;
        let sent = [
            "reorder mine from 1 2 3 to 2 1 3",
            "reorder mine from 2 1 3 to 1 2 3",
        ];
        assert_eq!(looped.edits(), sent);
    }

    #[tokio::test(start_paused = true)]
    async fn the_tracks_x_took_out_of_a_playlist_reach_the_service_in_one_write_once_their_word_has_gone(
    ) {
        let mut looped = mine_holding(&["1", "2", "3"]).await;
        keys(&mut looped, &[KeyCode::Char('x'), KeyCode::Char('x')]).await;
        let drawn = screen(&mut looped);
        let word = "Removed 2 tracks from Mine · u to undo";
        assert!(drawn.contains(word), "{drawn}");
        assert!(!drawn.contains("Song 2"), "{drawn}");
        looped.carry_out(Action::Tick).await;
        assert!(
            looped.edits().is_empty(),
            "kept from it while the word is up"
        );
        looped.app.status_since =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
        looped.carry_out(Action::Tick).await;
        assert_eq!(looped.edits(), ["remove 1 2 from mine"]);
        // Answered without a word of its own.
        assert_eq!(looped.app.status, None);
    }

    #[tokio::test(start_paused = true)]
    async fn u_puts_the_tracks_x_took_out_of_a_playlist_back_on_screen_and_nothing_is_written() {
        let mut looped = mine_holding(&["1", "2", "3"]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        assert!(screen(&mut looped).contains("2 tracks"));
        // As the loop takes a key: what the key asks to be read is.
        let u = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE);
        looped.carry_out(Action::Key(u)).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 1"), "{drawn}");
        assert!(drawn.contains("3 tracks"), "{drawn}");
        looped.app.status_since =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
        looped.carry_out(Action::Tick).await;
        assert!(looped.edits().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_a_playlist_holds_twice_is_named_to_the_service_once() {
        let mut looped = mine_holding(&["1", "2", "1"]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        looped.app.say("something else");
        looped.carry_out(Action::Tick).await;
        assert_eq!(looped.edits(), ["remove 1 from mine"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_x_took_out_of_a_playlist_is_written_as_the_app_closes() {
        let removed = &["remove 1 from mine"][..];
        for (refused, meets, at, written) in [
            (false, &[][..], None, removed),
            // Nothing else is left to open the session again. Not on another
            // account, which may be the one signed in by now, nor on another
            // server, whose playlist of the same id is another one.
            (true, &[], None, removed),
            (true, &[Meets::Another], None, &[]),
            (true, &[], Some("Living room"), &[]),
        ] {
            let mut looped = mine_holding(&["1", "2", "3"]).await;
            keeping(&mut looped, Kept::meeting(meets)).await;
            looped.app.signed_in_at = at.map(String::from);
            key(&mut looped, KeyCode::Char('x')).await;
            looped.shelf.expired.store(refused, Ordering::Relaxed);
            super::shut_down(&mut looped.app, || ()).await;
            assert_eq!(looped.edits(), written, "refused: {refused}");
        }

        // One sent and refused, as the session is being opened again.
        let mut looped = mine_holding(&["1", "2", "3"]).await;
        keeping(&mut looped, Kept::meeting(&[Meets::NoAnswer])).await;
        key(&mut looped, KeyCode::Char('x')).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.app.status = None;
        looped.carry_out_refused(Action::Tick).await;
        assert!(looped.edits().is_empty());
        super::shut_down(&mut looped.app, || ()).await;
        assert_eq!(looped.edits(), removed);
    }

    #[tokio::test(start_paused = true)]
    async fn the_output_is_let_go_as_the_app_quits() {
        // Asked to be, that is: only a direct one shows, by its rate, what
        // `let_output_go` does then.
        let mut let_go = false;
        super::shut_down(&mut App::default(), || let_go = true).await;
        assert!(let_go, "a direct one stays at the last song's rate");
    }

    #[test]
    fn an_output_is_waited_for_until_it_is_let_go_unless_its_time_is_up() {
        let (done, ends) = std::sync::mpsc::channel();
        let let_go = done.clone();
        super::within(Duration::MAX, move || let_go.send(()).unwrap());
        assert!(ends.try_recv().is_ok(), "the app ended ahead of it");

        // A device that does not answer.
        let (over, test_over) = std::sync::mpsc::channel::<()>();
        super::within(Duration::ZERO, move || {
            // Not for good, or a wait for its end would hang here rather
            // than fail.
            let _ = test_over.recv_timeout(Duration::from_secs(10));
            let _ = done.send(());
        });
        assert!(ends.try_recv().is_err(), "the app waited for its end");
        drop(over);
    }

    #[test]
    fn closing_the_runtime_does_not_wait_for_blocking_work_that_goes_on() {
        // A folder being scanned, or a name looked up on a dead network.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (begun, begins) = std::sync::mpsc::channel();
        let (done, ends) = std::sync::mpsc::channel();
        let (over, test_over) = std::sync::mpsc::channel::<()>();
        runtime.spawn_blocking(move || {
            let _ = begun.send(());
            // Not for good, or a close that waits for it would hang here
            // rather than fail.
            let _ = test_over.recv_timeout(Duration::from_secs(10));
            let _ = done.send(());
        });
        begins.recv().unwrap();
        super::close_runtime(runtime, Duration::ZERO);
        assert!(ends.try_recv().is_err(), "it waited for the work to end");
        drop(over);
    }

    #[test]
    fn closing_the_runtime_waits_for_what_is_being_written_to_the_user_s_files() {
        type Write = fn(&App, &tokio::sync::mpsc::UnboundedSender<Action>);
        let writes: [(&str, Write); 3] = [
            ("tags song", |app, tx| {
                let (request, tags) = Default::default();
                super::write_tags(app, request, &"song".into(), "Song", &tags, false, tx)
            }),
            ("export mine", |app, tx| {
                super::export(app, "mine", "Mine", "mine.m3u8".as_ref(), tx)
            }),
            ("delete song", |app, tx| {
                super::delete_file(app, &"song".into(), "Song", tx)
            }),
        ];
        for (what, write) in writes {
            let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
                files: true,
                ..Default::default()
            });
            let app = App {
                session: Some(crate::catalogue::Session::sample_with(shelf.clone())),
                ..App::default()
            };
            // A disk that takes its time.
            let (begun, begins) = std::sync::mpsc::channel();
            let disk = shelf.clone();
            std::thread::spawn(move || {
                let busy = disk.edits.lock().unwrap();
                let _ = begun.send(());
                std::thread::sleep(Duration::from_millis(50));
                drop(busy);
            });
            begins.recv().unwrap();
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            runtime.block_on(async { write(&app, &tx) });
            // Taken up by the one thread there is.
            while runtime.metrics().global_queue_depth() > 0 {
                std::thread::yield_now();
            }
            super::close_runtime(runtime, Duration::ZERO);
            let Ok(written) = shelf.edits.try_lock() else {
                panic!("{what}: cut short");
            };
            assert!(written[0].starts_with(what), "{written:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_x_took_out_of_a_playlist_is_written_as_its_service_is_left() {
        let mut looped = mine_holding(&["1", "2", "3"]).await;
        key(&mut looped, KeyCode::Char('x')).await;
        // What the loop does of it before the app forgets the service: the
        // rest of it signs in to the next one.
        super::side_effects(&mut looped.app, &Action::ReloadSession, &looped.out);
        looped.carry_out(Action::Tick).await;
        assert_eq!(looped.edits(), ["remove 1 from mine"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_removal_answers_with_the_edit_or_with_the_playlist_that_kept_its_track() {
        let client = crate::catalogue::Session::sample_with(moods().into());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        super::tell_removal(&client, &tx, "mine".into(), 2, Ok(())).await;
        assert!(matches!(
            rx.try_recv(),
            Ok(Action::PlaylistEdited { uuid, message, deleted: false, count_delta: -2 })
                if uuid == "mine" && message.is_empty()
        ));
        let refused = Err(crate::catalogue::Error::Other("not yours".into()));
        super::tell_removal(&client, &tx, "mine".into(), 1, refused).await;
        // The playlists are read first: the service may have taken out
        // the tracks named before the one it refused. Nothing else is, as
        // `x` waits on this answer.
        assert_eq!(all_told(&mut rx), ["playlists", "mine refused: not yours"]);
        let expired = Err(crate::catalogue::Error::Unauthorized);
        super::tell_removal(&client, &tx, "mine".into(), 1, expired).await;
        let expired = said_by(&client, rx.try_recv().expect("signed out"));
        assert!(matches!(expired, Action::SessionExpired), "{expired:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn jellyfin_with_no_user_is_asked_for_with_no_user_and_no_password() {
        // Both empty is what makes sonora sign in by Quick Connect.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            provider: Some(std::sync::Arc::new(crate::shell::tests::HeldSignIn {
                at: "https://jf.example.org",
            })),
            ..App::default()
        };
        app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
        app.config.jellyfin.server = "https://jf.example.org".into();
        super::connect(&mut app, &crate::shell::login::Secret::default(), &tx);
        match rx.recv().await {
            Some(Action::SignInFailed { sign_in, message }) => {
                assert_eq!(message, r#"asked as "" with 0 password"#);
                assert_eq!(app.signing_in, Some(sign_in));
            }
            other => panic!("the sign-in is attempted, got {other:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_jellyfin_user_gone_back_to_and_emptied_signs_in_by_quick_connect() {
        let (action_tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (cmd_tx, _commands) = std::sync::mpsc::channel();
        let out = super::Outlets { action_tx, cmd_tx };
        let at = "https://jf.example.org";
        let mut app = App {
            provider: Some(std::sync::Arc::new(crate::shell::tests::HeldSignIn { at })),
            ..App::default()
        };
        app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
        app.config.jellyfin.server = at.into();
        app.config.jellyfin.username = "colin".into();
        let mut fetched = Default::default();
        let mut press = |app: &mut App, code| {
            let action = app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
            super::settle(app, action, &out, &mut fetched);
        };

        // Colin's sign-in, kept, is no longer taken.
        app.update(Action::AskPassword);
        press(&mut app, KeyCode::BackTab);
        for _ in "colin".chars() {
            press(&mut app, KeyCode::Backspace);
        }
        press(&mut app, KeyCode::Enter);
        // Under his name, an empty password would be the one kept for him.
        let refused = next(&mut rx).await.expect("an answer");
        let Action::SignInFailed { message, .. } = &refused else {
            panic!("the sign-in is attempted, got {refused:?}");
        };
        assert_eq!(message, r#"asked as "" with 0 password"#);

        // Nor is he who Enter signs in as again.
        app.update(refused);
        press(&mut app, KeyCode::Enter);
        let screen = drawn(&mut app);
        let offered = "Leave it empty to sign in by Quick Connect.";
        assert!(screen.contains(offered), "{screen}");
    }

    /// A service whose kept sign-in does not resume, for the reason given;
    /// "stalled", the service never answers. Signed out of, it keeps none.
    struct Unresumed {
        why: &'static str,
        forgotten: std::sync::atomic::AtomicBool,
    }

    fn unresumed(why: &'static str) -> std::sync::Arc<Unresumed> {
        let forgotten = false.into();
        std::sync::Arc::new(Unresumed { why, forgotten })
    }

    impl crate::catalogue::Provider for Unresumed {}

    #[async_trait::async_trait]
    impl music::MusicProvider for Unresumed {
        fn name(&self) -> &'static str {
            "YouTube Music"
        }
        fn slug(&self) -> &'static str {
            "youtube"
        }
        fn sign_in_options(&self) -> Vec<music::SignIn> {
            vec![music::SignIn::Secret]
        }
        fn stored(&self) -> bool {
            !self.forgotten.load(std::sync::atomic::Ordering::Relaxed)
        }
        async fn restore(&self) -> anyhow::Result<Option<music::ProviderSession>> {
            if self.why == "stalled" {
                std::future::pending::<()>().await;
            }
            anyhow::bail!(self.why)
        }
        async fn sign_in(
            &self,
            _: music::SignIn,
            _: music::PromptSink,
            _: music::InputSource,
        ) -> anyhow::Result<music::ProviderSession> {
            anyhow::bail!("asked for another")
        }
        fn sign_out(&self) {
            let forgotten = &self.forgotten;
            forgotten.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_kept_sign_in_the_network_kept_from_resuming_is_not_asked_for_again() {
        let cases = [
            ("connection refused", "connection refused"),
            ("the cookies are no longer taken", "asked for another"),
        ];
        for (why, told) in cases {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let mut app = App {
                provider: Some(unresumed(why)),
                ..App::default()
            };
            super::start_sign_in(&mut app, music::SignIn::Secret, &tx);
            match rx.recv().await {
                Some(Action::SignInFailed { sign_in, message }) => {
                    assert_eq!(message, told);
                    assert_eq!(app.signing_in, Some(sign_in));
                }
                other => panic!("{why}: {other:?}"),
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn enter_asks_a_guest_for_an_account_and_g_goes_on_as_the_guest() {
        // Once `g` was pressed, Enter opened the guest's session each time.
        let in_as = [(KeyCode::Enter, false), (KeyCode::Char('g'), true)];
        for (pressed, as_guest) in in_as {
            let mut looped = playing(&["1", "2"]).await;
            let guest = Kept {
                guest: true,
                ..Default::default()
            };
            keeping(&mut looped, guest).await;
            looped.app.session = None;
            let offered = screen(&mut looped);
            let ways = "Press Enter to begin, or g to continue as a guest.";
            assert!(offered.contains(ways), "{offered}");
            looped.press_code(pressed).await;
            let drawn = screen(&mut looped);
            let asked = drawn.contains("asked for another");
            assert_eq!(asked, !as_guest, "{pressed:?}: {drawn}");
            assert_eq!(looped.app.session.is_some(), as_guest, "{pressed:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_password_typed_is_the_one_tried_where_a_sign_in_is_kept() {
        // Resumed in its place, the sign-in kept would let any password in.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            provider: Some(crate::catalogue::Session::sample_kept(Default::default())),
            ..App::default()
        };
        app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
        app.config.jellyfin.server = "https://jf.example.org".into();
        super::connect(&mut app, &crate::shell::login::Secret("typed".into()), &tx);
        match next(&mut rx).await {
            Some(Action::SignInFailed { message, .. }) => assert_eq!(message, "asked with typed"),
            other => panic!("{other:?}"),
        }
    }

    /// `app` as a launch leaves it on `provider`, and what comes back to its
    /// loop: nothing more once the resume is over or given up.
    fn launched(
        app: &mut App,
        provider: std::sync::Arc<dyn crate::catalogue::Provider>,
    ) -> tokio::sync::mpsc::UnboundedReceiver<Action> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        super::resume_kept(app, provider, &tx);
        rx
    }

    /// The next thing the loop is told, or `None` when nothing will tell it
    /// anything; a wait that does not end fails the test.
    async fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Action>) -> Option<Action> {
        let next = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await;
        next.expect("still under way")
    }

    fn drawn(app: &mut App) -> String {
        let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
        crate::shell::geometry::text(&buf)
    }

    #[tokio::test(start_paused = true)]
    async fn the_kept_sign_in_is_resumed_off_the_loop_and_escape_cancels_it() {
        let mut app = App::default();
        let mut rx = launched(&mut app, unresumed("stalled"));
        let screen = drawn(&mut app);
        assert!(screen.contains("Contacting YouTube Music…"), "{screen}");
        assert!(screen.contains("Esc to cancel"), "{screen}");
        let press = |app: &mut App, code| app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        let cancel = press(&mut app, KeyCode::Esc).expect("a way out");
        app.update(cancel);
        assert!(next(&mut rx).await.is_none(), "given up");
        let screen = drawn(&mut app);
        assert!(screen.contains("Press Enter to begin"), "{screen}");
        let quit = press(&mut app, KeyCode::Char('q'));
        assert!(matches!(quit, Some(Action::Quit)), "{quit:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_kept_sign_in_resumed_at_launch_opens_its_session() {
        let mut app = App::default();
        let kept = crate::catalogue::Session::sample_kept(Default::default());
        let mut rx = launched(&mut app, kept);
        let opened = next(&mut rx).await.expect("the session");
        let opened = app.update(opened).expect("its own is taken");
        assert!(matches!(opened, Action::SessionOpened(_)), "{opened:?}");
        let ready = app.update(opened);
        assert!(matches!(ready, Some(Action::SessionReady)), "{ready:?}");
        assert!(app.session.is_some());
        assert!(next(&mut rx).await.is_none(), "opened once");
    }

    /// The screen of the sign-in begun once `code` left the one `app` was
    /// at, before and after `late`, which was on its way as the key was
    /// pressed: giving a sign-in up calls nothing back.
    fn left_by(app: &mut App, code: KeyCode, late: Action) -> [String; 2] {
        let left = app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        app.update(left.expect("a way out"));
        app.start_signing_in();
        app.update(Action::BeginLogin);
        let before = drawn(app);
        let mut told = Some(late);
        while let Some(action) = told {
            told = app.update(action);
        }
        [before, drawn(app)]
    }

    #[tokio::test(start_paused = true)]
    async fn a_sign_in_that_lands_as_tab_or_escape_leaves_it_is_not_taken_for_the_next_one() {
        use crate::catalogue::Provider;
        use std::sync::Arc;
        let kept = || crate::catalogue::Session::sample_kept(Default::default());
        let at = "https://jf.example.org";
        let refused = || Arc::new(crate::shell::tests::HeldSignIn { at }) as Arc<dyn Provider>;
        for code in [KeyCode::Tab, KeyCode::Esc] {
            // At launch and with Enter, from the sign-in kept or, once that
            // one has led nowhere, from another. A server's is refused, and
            // its password asked.
            let ways = [
                ("launch", kept(), 0),
                ("launch", refused(), 0),
                ("Enter", kept(), 0),
                ("Enter", refused(), 0),
                ("Enter", kept(), crate::shell::TRIES + 1),
            ];
            for (began, provider, in_vain) in ways {
                let mut app = App {
                    in_vain,
                    ..App::default()
                };
                let mut rx = if began == "launch" {
                    launched(&mut app, provider)
                } else {
                    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
                    app.provider = Some(provider);
                    app.update(Action::BeginLogin);
                    super::start_sign_in(&mut app, music::SignIn::Path(Vec::new()), &tx);
                    rx
                };
                let late = next(&mut rx).await.expect("an answer");
                let what = format!("{began}, {code:?}: {late:?}");
                let [left, after] = left_by(&mut app, code, late);
                assert!(left.contains("Contacting"), "{what}: {left}");
                assert_eq!(after, left, "{what}");
                assert!(app.session.is_none(), "{what}");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_kept_sign_in_that_does_not_resume_leaves_the_screen_that_fits_it() {
        use crate::catalogue::Provider;
        use crate::config::ProviderKind;
        use std::sync::Arc;
        let at = "https://jf.example.org";
        let refused = || Arc::new(crate::shell::tests::HeldSignIn { at }) as Arc<dyn Provider>;
        let unreached = unresumed("connection refused");
        let cases = [
            // Why, where the service did not answer.
            (
                unreached as Arc<dyn Provider>,
                ProviderKind::Youtube,
                "connection refused",
            ),
            // The password, where the listener's server no longer takes
            // what is kept; elsewhere the way in every sign-in starts by.
            (refused(), ProviderKind::Jellyfin, "password:"),
            (refused(), ProviderKind::Tidal, "Press Enter to begin"),
        ];
        for (provider, kind, asked) in cases {
            let mut app = App::default();
            app.config.provider.kind = kind;
            app.config.jellyfin.server = at.into();
            app.config.jellyfin.username = "colin".into();
            let mut rx = launched(&mut app, provider);
            let mut told = next(&mut rx).await;
            while let Some(answer) = told {
                told = app.update(answer);
            }
            let screen = drawn(&mut app);
            assert!(screen.contains(asked), "{asked}: {screen}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_launch_with_no_sign_in_kept_asks_for_one_without_waiting() {
        // A folder of music, which is asked for and never signed in to.
        let mut app = App::default();
        app.config.provider.kind = crate::config::ProviderKind::Local;
        let folders = crate::catalogue::provider_for(&app.config).expect("a provider");
        let mut rx = launched(&mut app, folders);
        assert!(next(&mut rx).await.is_none(), "nothing under way");
        let screen = drawn(&mut app);
        assert!(screen.contains("~/Music"), "{screen}");
    }

    /// The screen a launch opens on, with colin's sign-in to
    /// `http://jf.example.org` kept and the config naming `user` at `server`.
    fn opens_on(server: &str, user: &str) -> String {
        let mut app = App::default();
        app.config.provider.kind = crate::config::ProviderKind::Jellyfin;
        app.config.jellyfin.server = server.into();
        app.config.jellyfin.username = user.into();
        let at = "http://jf.example.org";
        let held = crate::shell::tests::HeldSignIn { at };
        launched(&mut app, std::sync::Arc::new(held));
        drawn(&mut app)
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_changed_in_the_file_is_not_answered_by_the_session_kept_for_the_old_one() {
        for server in ["https://jf.example.org", "https://new.example.org"] {
            let screen = opens_on(server, "colin");
            let asked = screen.contains("Leave it empty to keep the password");
            assert!(asked, "{server}: {screen}");
        }
        // The same server, with no scheme; and none named, for a sign-in
        // made in the Sonora app.
        for server in ["jf.example.org", ""] {
            let screen = opens_on(server, "colin");
            assert!(screen.contains("Contacting Jellyfin"), "{server}: {screen}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_user_changed_in_the_file_is_not_answered_by_the_session_kept_for_the_old_one() {
        let screen = opens_on("jf.example.org", "sam");
        assert!(screen.contains("as sam"), "{screen}");
        assert!(screen.contains("password:"), "{screen}");
        // None named, for one signed in by Quick Connect.
        let screen = opens_on("jf.example.org", "");
        assert!(screen.contains("Contacting Jellyfin"), "{screen}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_of_a_session_since_left_leaves_the_next_one_signed_in_and_its_sign_in_kept()
    {
        use music::MusicProvider;
        let refusing = || crate::catalogue::Shelf {
            all_tracks: Some(Vec::new()),
            stars_refused: true,
            ..Default::default()
        };
        let mut looped = Looped::signed_in(pinned(&[]), Section::Albums).await;
        let service = unresumed("offline");
        looped.app.provider = Some(service.clone());
        for asked in [Action::LoadFavourites, Action::RunSearch("refused".into())] {
            looped.answered_late(refusing(), asked).await;
            let screen = drawn(&mut looped.app);
            assert!(!screen.contains("your session expired"), "{screen}");
            assert!(service.stored(), "the next service's is not forgotten");
        }

        // Its own refusal ends it, once those of the sessions opened again in
        // its place have come as well.
        looped.app.session = Some(crate::catalogue::Session::sample_with(refusing().into()));
        looped.carry_out(Action::LoadFavourites).await;
        seconds(&mut looped, 20).await;
        let screen = drawn(&mut looped.app);
        assert!(screen.contains("your session expired"), "{screen}");
    }

    #[test]
    fn a_refusal_from_the_engine_of_a_session_over_leaves_the_next_sign_in_under_way() {
        // Tab leaves an expired session's engine running, and the track it
        // was loading can be refused after that.
        use music::MusicProvider;
        let service = unresumed("offline");
        let mut app = App {
            provider: Some(service.clone()),
            ..App::default()
        };
        app.update(Action::BeginLogin);
        let refused = crate::playback::PlaybackEvent::SessionExpired;
        if let Some(follows) = app.update(Action::Playback(refused)) {
            app.update(follows);
        }
        let screen = drawn(&mut app);
        assert!(screen.contains("Contacting YouTube Music…"), "{screen}");
        assert!(service.stored(), "the sign-in it resumes is not forgotten");
    }

    /// What opening a session again from a [`Kept`] sign-in runs into.
    #[derive(Clone, Copy)]
    enum Meets {
        /// The service, which no longer takes what is kept.
        Refusal,
        /// No network.
        NoAnswer,
        /// A server that takes the request and says nothing.
        Silence,
        /// The service, too much asked of it to say.
        Busy,
        /// The service, which says neither that it takes what is kept nor
        /// that it does not.
        Trouble,
        /// Nothing, but the session it gives is refused like the last.
        NoUse,
        /// Nothing, but another account has signed in since.
        Another,
    }

    /// A sign-in to Spotify kept on the disk, or one to YouTube Music or to
    /// a server, which another copy of the app has renewed: past what it
    /// `meets`, a session opened from it is taken.
    #[derive(Default)]
    struct Kept {
        meets: std::sync::Mutex<std::collections::VecDeque<Meets>>,
        /// How many times it was read.
        read: std::sync::atomic::AtomicUsize,
        forgotten: std::sync::atomic::AtomicBool,
        /// To YouTube Music, as a guest or to an account.
        guest: bool,
        cookies: bool,
        /// To a Subsonic server.
        server: bool,
    }

    impl Kept {
        fn meeting(what: &[Meets]) -> Self {
            let meets = std::sync::Mutex::new(what.iter().copied().collect());
            let kept = Self::default();
            Self { meets, ..kept }
        }

        fn read(&self) -> usize {
            self.read.load(Ordering::Relaxed)
        }

        fn forgotten(&self) -> bool {
            self.forgotten.load(Ordering::Relaxed)
        }

        fn to_youtube(&self) -> bool {
            self.guest || self.cookies
        }
    }

    /// A provider on a [`Kept`] sign-in to `shelf`. The one a session was
    /// opened with holds on to it, as sonora's for Spotify does, and only
    /// one built `anew` reads the disk.
    struct OnKept {
        kept: std::sync::Arc<Kept>,
        shelf: std::sync::Arc<crate::catalogue::Shelf>,
        anew: bool,
    }

    impl crate::catalogue::Provider for OnKept {
        fn anew(&self) -> Option<std::sync::Arc<dyn crate::catalogue::Provider>> {
            let (kept, shelf) = (self.kept.clone(), self.shelf.clone());
            let anew = true;
            Some(std::sync::Arc::new(Self { kept, shelf, anew }))
        }
    }

    #[async_trait::async_trait]
    impl music::MusicProvider for OnKept {
        fn name(&self) -> &'static str {
            match self.kept.to_youtube() {
                true => "YouTube Music",
                false if self.kept.server => "Subsonic",
                false => "Spotify",
            }
        }
        fn slug(&self) -> &'static str {
            match self.kept.to_youtube() {
                true => "youtube",
                false if self.kept.server => "subsonic",
                false => "spotify",
            }
        }
        fn sign_in_options(&self) -> Vec<music::SignIn> {
            match self.kept.guest {
                true => vec![music::SignIn::Anonymous, music::SignIn::Secret],
                false => vec![music::SignIn::Default],
            }
        }
        fn stored(&self) -> bool {
            !self.kept.forgotten()
        }
        fn stored_guest(&self) -> bool {
            self.kept.guest
        }
        fn location(&self) -> Option<String> {
            self.shelf.at.clone()
        }
        async fn restore(&self) -> anyhow::Result<Option<music::ProviderSession>> {
            let sample = crate::catalogue::Session::sample_kept(self.shelf.clone());
            if !self.anew {
                return sample.restore().await;
            }
            self.kept.read.fetch_add(1, Ordering::Relaxed);
            let meets = self.kept.meets.lock().expect("meets").pop_front();
            match meets {
                Some(Meets::Refusal) => {
                    let refused = anyhow::anyhow!("Spotify rejected the credential");
                    let problem = music::SignInProblem::Credentials;
                    Err(refused.context(music::SignInFailure(problem)))
                }
                Some(Meets::NoAnswer) => anyhow::bail!("connection refused"),
                Some(Meets::Silence) => std::future::pending().await,
                Some(Meets::Busy) => anyhow::bail!("429 Too Many Requests"),
                Some(Meets::Trouble) => {
                    anyhow::bail!("403 Forbidden for https://x.test/me?token=abc123")
                }
                Some(Meets::NoUse) => sample.restore().await,
                taken => {
                    self.shelf.expired.store(false, Ordering::Relaxed);
                    let mut session = sample.restore().await?.expect("a session");
                    if taken.is_some() {
                        session.profile.id = "another".into();
                    }
                    Ok(Some(session))
                }
            }
        }
        async fn sign_in(
            &self,
            method: music::SignIn,
            prompt: music::PromptSink,
            _: music::InputSource,
        ) -> anyhow::Result<music::ProviderSession> {
            if method == music::SignIn::Anonymous {
                return Ok(self.restore().await?.expect("a session"));
            }
            prompt(music::SignInPrompt::Code {
                code: "AB12".into(),
                url: "https://spotify.test/pair".into(),
            });
            anyhow::bail!("asked for another")
        }
        fn sign_out(&self) {
            self.kept.forgotten.store(true, Ordering::Relaxed);
        }
    }

    /// `looped` signed in through a provider on the sign-in `kept`.
    async fn keeping(looped: &mut Looped, kept: Kept) -> std::sync::Arc<Kept> {
        let (kept, shelf) = (std::sync::Arc::new(kept), looped.shelf.clone());
        let provider: std::sync::Arc<dyn crate::catalogue::Provider> =
            std::sync::Arc::new(OnKept {
                kept: kept.clone(),
                shelf,
                anew: false,
            });
        let opened = provider.restore().await.expect("read").expect("a session");
        let session = crate::catalogue::Session::open(provider.clone(), opened);
        looped.app.session = Some(session.into());
        looped.app.provider = Some(provider);
        kept
    }

    /// The playlist Mine left and opened again, which the service refuses
    /// as it no longer takes the session.
    async fn refused_mine(looped: &mut Looped) {
        looped.shelf.expired.store(true, Ordering::Relaxed);
        key(looped, KeyCode::Esc).await;
        let enter = Action::Key(KeyCode::Enter.into());
        looped.carry_out_refused(enter).await;
    }

    /// `secs` go by, and what comes back meanwhile is taken as it comes.
    async fn seconds(looped: &mut Looped, secs: u64) {
        for _ in 0..secs {
            tokio::time::sleep(Duration::from_secs(1)).await;
            looped.carry_out_refused(Action::Tick).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_refused_is_opened_again_from_the_sign_in_kept_with_the_song_and_the_queue() {
        // Another copy of the app had renewed the sign-in the two share: to
        // sign out deleted it, and ended that copy's session as well.
        use crate::playback::{Cmd, PlaybackEvent};
        let mut looped = mine_holding(&["1", "2"]).await;
        let kept = keeping(&mut looped, Kept::default()).await;
        key(&mut looped, KeyCode::Enter).await;
        looped.started().await;
        let half_a_minute = Duration::from_secs(30);
        let reached = PlaybackEvent::Position(half_a_minute);
        looped.carry_out(Action::Playback(reached)).await;
        let _ = told(&looped);

        refused_mine(&mut looped).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 2"), "the page asked for: {drawn}");
        assert!(drawn.contains("signed in to Spotify again"), "{drawn}");
        assert!(!drawn.contains("ask again"), "{drawn}");
        let mut sent = looped.commands.try_iter();
        assert!(sent.any(|cmd| matches!(cmd, Cmd::Attach { .. })));
        let loaded = sent.find_map(|cmd| match cmd {
            Cmd::Reload(id, at) => Some((id.to_string(), at)),
            _ => None,
        });
        assert_eq!(loaded, Some(("1".to_owned(), half_a_minute)));
        assert_eq!(looped.app.queue.len(), 2);
        assert_eq!((kept.read(), kept.forgotten()), (1, false));
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_is_signed_out_once_the_sign_in_kept_is_refused_too() {
        let mut looped = mine_holding(&["1"]).await;
        let refused = Kept::meeting(&[Meets::Refusal, Meets::Refusal]);
        let kept = keeping(&mut looped, refused).await;
        refused_mine(&mut looped).await;
        seconds(&mut looped, 5).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("your session expired"), "{drawn}");
        assert!(!drawn.contains("signing in to"), "{drawn}");
        assert_eq!((kept.read(), kept.forgotten()), (2, true));
    }

    #[tokio::test(start_paused = true)]
    async fn a_sign_in_another_copy_renews_at_the_same_moment_is_read_once_more() {
        // Of two that renew it at once, the second is refused what the first
        // has just replaced on the disk.
        let mut looped = mine_holding(&["1"]).await;
        let kept = keeping(&mut looped, Kept::meeting(&[Meets::Refusal])).await;
        refused_mine(&mut looped).await;
        seconds(&mut looped, 5).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 1"), "{drawn}");
        assert_eq!((kept.read(), kept.forgotten()), (2, false));
    }

    /// The address of a cover on a server, as the sign-in `token` names it.
    fn signed_by(token: &str) -> String {
        format!("https://nd.test/rest/getCoverArt?u=me&t={token}&s=salt&id=1")
    }

    #[tokio::test(start_paused = true)]
    async fn the_covers_of_a_server_signed_out_of_are_signed_by_the_next_sign_in() {
        let (old, new) = (signed_by("old"), signed_by("new"));
        let mut looped = mine_with_cover(&["1"], Some(&new)).await;
        looped.app.config.subsonic.server = "https://nd.test".into();
        let kept = Kept {
            server: true,
            ..Kept::meeting(&[Meets::Refusal, Meets::Refusal])
        };
        keeping(&mut looped, kept).await;
        let file = std::env::temp_dir().join(format!("signed-{}.json", std::process::id()));
        looped.app.history_file = Some(file.clone());
        let heard = crate::domain::Track {
            id: crate::domain::TrackId::from("1"),
            cover: Some(old.clone()),
            ..crate::domain::Track::sample("Heard", "Band", Duration::from_secs(200))
        };
        looped.app.queue = crate::playback::Queue::new(vec![heard.clone()], 0);
        looped.app.queue.restore_history([heard.clone()]);
        looped.app.now_playing.track = Some(heard);
        let covers = |app: &App| -> Vec<Option<String>> {
            let queued = app.queue.entries().into_iter().map(|(track, _)| track);
            let every = app
                .queue
                .history()
                .chain(queued)
                .chain(&app.now_playing.track);
            every.map(|track| track.cover.clone()).collect()
        };
        looped.app.keep_history();
        assert_eq!(covers(&looped.app), vec![Some(old); 3]);

        refused_mine(&mut looped).await;
        seconds(&mut looped, 20).await;
        assert!(looped.app.session.is_none());
        assert_eq!(
            covers(&looped.app),
            vec![None; 3],
            "the old one went with it"
        );
        // What is kept meanwhile does not bring it back.
        looped.app.keep_history();
        let kept = std::fs::read_to_string(&file).expect("the history");
        assert!(!kept.contains("old"), "{kept}");

        looped.shelf.expired.store(false, Ordering::Relaxed);
        let kept = Kept {
            server: true,
            ..Kept::default()
        };
        keeping(&mut looped, kept).await;
        let again = looped.app.session.take().expect("a session");
        looped.carry_out(Action::SessionOpened(again)).await;
        let _ = std::fs::remove_file(&file);
        assert_eq!(covers(&looped.app), vec![Some(new); 3]);
    }

    #[tokio::test(start_paused = true)]
    async fn neither_a_station_nor_a_song_of_another_service_is_asked_for_to_sign_the_covers() {
        let new = signed_by("new");
        let mut looped = mine_with_cover(&["1"], Some(&new)).await;
        looped.app.config.subsonic.server = "https://nd.test".into();
        let kept = Kept {
            server: true,
            ..Kept::default()
        };
        keeping(&mut looped, kept).await;
        let bare = signed_by("").replace("u=me", "u=").replace("s=salt", "s=");
        let plex = "https://plex.test/photo/:/transcode?url=%2Fa&X-Plex-Token=".to_owned();
        let aside = |id: &str, cover: &str| crate::domain::Track {
            id: crate::domain::TrackId::from(id),
            unsigned_cover: Some(cover.to_owned()),
            ..crate::domain::Track::sample(id, "Band", Duration::from_secs(200))
        };
        let heard = [
            aside("station:http://radio.test/live", &bare),
            aside("9", &plex),
            aside("1", &bare),
        ];
        looped.app.queue.restore_history(heard);
        let session = looped.app.session.take().expect("a session");
        looped.carry_out(Action::SessionOpened(session)).await;
        let covers = looped.app.queue.history().map(|track| track.cover.clone());
        assert!(covers.eq([Some(new.clone()), None, Some(new)]));
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_that_tells_what_signs_the_covers_brings_back_those_in_the_bar_and_on_the_home_page(
    ) {
        let cover = signed_by("token");
        let mut looped = mine_with_cover(&["1", "2"], Some(&cover)).await;
        let file = std::env::temp_dir().join(format!("told-{}.json", std::process::id()));
        looped.app.history_file = Some(file.clone());
        looped.app.home_feed = vec![crate::browse::HomeRow {
            heading: "Mixes".into(),
            kind: crate::browse::RowKind::Carousel,
            cards: vec![crate::shell::carousel::Card::new("Mix", "")],
            more: None,
            own_played: false,
            stations: false,
        }];
        // Heard before on the same service, its cover put aside.
        let slug = looped.app.session.as_ref().expect("a session").slug();
        let bare = signed_by("").replace("u=me", "u=").replace("s=salt", "s=");
        let mut earlier = crate::domain::Track::sample("Earlier", "Band", Duration::from_secs(9));
        earlier.service = Some(slug.to_owned());
        earlier.unsigned_cover = Some(bare.clone());
        looped.app.queue.restore_history([earlier]);
        key(&mut looped, KeyCode::Enter).await;
        let rows = looped.app.home.rows.iter();
        let mut played = rows.filter(|row| row.heading == "Recently played");
        let cards = &played.next().expect("the row").cards;
        let covers: Vec<_> = cards.iter().map(|card| card.cover_url.as_deref()).collect();
        assert_eq!(covers, [Some(&*cover); 2]);

        // One in the queue still without it as it starts.
        let next = looped
            .app
            .queue
            .copies()
            .find(|track| &*track.title == "Song 2");
        let next = next.expect("the next song");
        (next.cover, next.unsigned_cover) = (None, Some(bare));
        looped.press('n').await;
        let _ = std::fs::remove_file(&file);
        let playing = looped.app.now_playing.track.as_ref().expect("a song");
        assert_eq!(
            (&*playing.title, playing.cover.as_deref()),
            ("Song 2", Some(&*cover))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_refused_waits_for_a_service_out_of_reach_rather_than_sign_out() {
        use Meets::{Busy, NoAnswer, Silence, Trouble};
        let mut looped = mine_holding(&["1"]).await;
        let met = [NoAnswer, Trouble, Trouble, Trouble, Trouble, Silence, Busy];
        let kept = keeping(&mut looped, Kept::meeting(&met)).await;
        refused_mine(&mut looped).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Loading"), "{drawn}");
        let why = "not signed in to Spotify again yet: connection refused";
        assert!(drawn.contains(why), "{drawn}");
        seconds(&mut looped, 250).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 1"), "{drawn}");
        assert_eq!((kept.read(), kept.forgotten()), (8, false));
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_not_opened_again_yet_says_nothing_once_its_service_is_left() {
        // It took the place of the next one's sign-in, as if that had failed.
        let mut looped = mine_holding(&["1"]).await;
        keeping(&mut looped, Kept::meeting(&[Meets::NoAnswer])).await;
        looped.send(Some(Action::SessionExpired));
        tokio::time::sleep(Duration::from_secs(1)).await;
        looped.app.leave_service();
        looped.carry_out_refused(Action::Tick).await;
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("not signed in to Spotify"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_will_not_open_again_brings_the_sign_in_which_says_why_and_tries_it_again(
    ) {
        // Neither the network nor what is kept is at fault: waited out, the
        // page would have stayed on "Loading" for good.
        let mut looped = mine_holding(&["1"]).await;
        let kept = keeping(&mut looped, Kept::meeting(&[Meets::Trouble; 6])).await;
        refused_mine(&mut looped).await;
        seconds(&mut looped, 70).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Sign-in failed"), "{drawn}");
        assert!(drawn.contains("403 Forbidden"), "{drawn}");
        assert!(!drawn.contains("abc123"), "{drawn}");
        assert_eq!((kept.read(), kept.forgotten()), (6, false));

        looped.press_code(KeyCode::Enter).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 1"), "{drawn}");
        assert_eq!(kept.read(), 7);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_is_opened_again_whenever_it_is_refused_but_not_for_ever_when_that_is_at_once(
    ) {
        let mut looped = mine_holding(&["1"]).await;
        let kept = keeping(&mut looped, Kept::default()).await;
        // Two copies of the app renew the sign-in in turn, every hour.
        for _ in 0..5 {
            refused_mine(&mut looped).await;
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song 1"), "{drawn}");
        assert_eq!((kept.read(), kept.forgotten()), (5, false));

        let in_vain = Kept::meeting(&[Meets::NoUse; 50]);
        let kept = keeping(&mut looped, in_vain).await;
        refused_mine(&mut looped).await;
        seconds(&mut looped, 120).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("your session expired"), "{drawn}");
        // The service took the sign-in each time, and another copy of the
        // app may be on it.
        assert_eq!((kept.read(), kept.forgotten()), (3, false));

        // Enter opens it once more, for as little: the next one asks for
        // another sign-in, and that one is left where it is.
        for asked in ["your session expired", "asked for another"] {
            let enter = Action::Key(KeyCode::Enter.into());
            looped.carry_out_refused(enter).await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains(asked), "{drawn}");
            assert_eq!((kept.read(), kept.forgotten()), (4, false));
        }

        // Signed in to again by hand, the count starts over.
        looped.sign_in_again().await;
        refused_mine(&mut looped).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("signing in to Spotify again"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_sign_in_made_anew_after_sessions_opened_in_vain_is_opened_again_as_any_other() {
        // Refused at once as well, by another copy of the app that reads it
        // in turn, it brought the sign-in screen back as soon as it was made.
        for typed in [false, true] {
            let mut looped = mine_holding(&["1"]).await;
            let met = [Meets::NoUse, Meets::NoUse, Meets::NoUse, Meets::Refusal];
            keeping(&mut looped, Kept::meeting(&met)).await;
            refused_mine(&mut looped).await;
            seconds(&mut looped, 60).await;
            assert!(looped.app.session.is_none());
            // A server's password, or what Enter brings elsewhere.
            if typed {
                let password = crate::shell::login::Secret::default();
                looped.app.update(Action::Connect(password));
            } else {
                let enter = Action::Key(KeyCode::Enter.into());
                looped.carry_out_refused(enter).await;
            }
            looped.sign_in_again().await;
            refused_mine(&mut looped).await;
            let drawn = screen(&mut looped);
            let again = drawn.contains("signing in to Spotify again");
            assert!(again, "a password: {typed}\n{drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_refused_to_a_guest_brings_the_sign_in_at_once() {
        // There is no account to open again: the page would be refused as
        // often as it was asked for.
        let mut looped = mine_holding(&["1"]).await;
        let guest = Kept {
            guest: true,
            ..Default::default()
        };
        let kept = keeping(&mut looped, guest).await;
        refused_mine(&mut looped).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("your session expired"), "{drawn}");
        assert_eq!(kept.read(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_youtube_music_refuses_an_account_ends_its_session_only_with_cookies_gone_bad() {
        // The song is refused in the same words either way, so the cookies
        // are tried. Good ones were as well, three times in a row, and the
        // sign-in screen came up all the same.
        let refused = || Action::Playback(crate::playback::PlaybackEvent::SessionExpired);
        let mut looped = playing(&["1", "2"]).await;
        let account = Kept {
            cookies: true,
            ..Default::default()
        };
        let kept = keeping(&mut looped, account).await;
        let _ = told(&looped);
        looped.carry_out(refused()).await;
        assert_eq!(told(&looped), ["attach", "load 1"]);
        looped.carry_out(refused()).await;
        let drawn = screen(&mut looped);
        let why = "YouTube Music does not stream this song to this account";
        assert!(drawn.contains(why), "{drawn}");
        assert_eq!((kept.read(), kept.forgotten()), (1, false));
        looped.press('n').await;
        assert_eq!(told(&looped), ["play 2"]);

        let mut looped = playing(&["1", "2"]).await;
        let bad = Kept {
            cookies: true,
            ..Kept::meeting(&[Meets::Refusal, Meets::Refusal])
        };
        let kept = keeping(&mut looped, bad).await;
        looped.carry_out(refused()).await;
        seconds(&mut looped, 5).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("your session expired"), "{drawn}");
        assert!(kept.forgotten());

        // Nor is the song at fault while the session is being opened again.
        let mut looped = playing(&["1", "2"]).await;
        let account = Kept {
            cookies: true,
            ..Default::default()
        };
        keeping(&mut looped, account).await;
        looped.app.opened_at = Some(tokio::time::Instant::now());
        looped.send(Some(Action::SessionExpired));
        let _ = told(&looped);
        looped.carry_out(refused()).await;
        seconds(&mut looped, 6).await;
        assert_eq!(told(&looped), ["attach", "load 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_youtube_music_keeps_for_accounts_stops_the_music_and_leaves_the_sign_in() {
        // It was taken for a session over: the sign-in kept was deleted, and
        // each one made after it loaded the same song, refused again.
        let mut looped = playing(&["1", "2"]).await;
        let guest = Kept {
            guest: true,
            ..Default::default()
        };
        let kept = keeping(&mut looped, guest).await;
        let _ = told(&looped);
        let refused = crate::playback::PlaybackEvent::SessionExpired;
        looped.carry_out(Action::Playback(refused)).await;
        let drawn = screen(&mut looped);
        let why = "YouTube Music streams this song only to a signed-in listener";
        assert!(drawn.contains(why), "{drawn}");
        assert!(!drawn.contains("your session expired"), "{drawn}");
        assert_eq!((kept.read(), kept.forgotten()), (0, false));
        // Space tries it again, and `n` goes past it.
        looped.press(' ').await;
        looped.press('n').await;
        assert_eq!(told(&looped), ["play 1", "play 2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_refused_with_its_session_is_made_again_on_the_one_opened_in_its_place() {
        // On screen, or left for another section and come back to with `[`.
        for left in [false, true] {
            let mut looped = Looped::signed_in(holding("Blue in Green"), Section::Music).await;
            keeping(&mut looped, Kept::default()).await;
            looped.press('s').await;
            typed(&mut looped, "blue");
            looped.shelf.expired.store(true, Ordering::Relaxed);
            let search = looped.app.on_key(KeyCode::Enter.into());
            looped.send(search);
            if left {
                let albums = looped.app.on_key(KeyCode::Char('4').into());
                looped.send(albums);
            }
            looped.carry_out_refused(Action::Tick).await;
            if left {
                key(&mut looped, KeyCode::Char('[')).await;
            }
            let drawn = screen(&mut looped);
            assert!(drawn.contains("Blue in Green"), "{drawn}");
            assert!(!drawn.contains("Searching"), "{drawn}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_opened_again_leaves_the_keyboard_to_the_box_being_typed_in() {
        // The sign-in screen takes it, which never came up: the q of a name
        // would have quit.
        let mut looped = Looped::signed_in(holding("Blue in Green"), Section::Music).await;
        keeping(&mut looped, Kept::default()).await;
        looped.press('s').await;
        typed(&mut looped, "jac");
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out(Action::LoadHome).await;
        typed(&mut looped, "ques");
        let drawn = screen(&mut looped);
        assert!(drawn.contains("jacques"), "{drawn}");
        assert!(!drawn.contains("your session expired"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_x_took_out_reaches_the_service_on_the_session_opened_again() {
        // Its word gone from the status line, it was due while the service
        // took no session: the track came back to the playlist.
        let mut looped = mine_holding(&["1", "2"]).await;
        keeping(&mut looped, Kept::meeting(&[Meets::NoAnswer])).await;
        key(&mut looped, KeyCode::Char('x')).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out_refused(Action::LoadHome).await;
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("Song 1"), "{drawn}");
        seconds(&mut looped, 5).await;
        assert_eq!(looped.edits(), ["remove 1 from mine"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_track_x_took_out_refused_with_the_session_goes_to_the_service_once_more() {
        // It came back to the playlist. Not on the session of another
        // account, which may be the one signed in by now.
        let again = &["remove 1 from mine"][..];
        for (meets, sent) in [(&[][..], again), (&[Meets::Another], &[])] {
            let mut looped = mine_holding(&["1", "2"]).await;
            keeping(&mut looped, Kept::meeting(meets)).await;
            looped.shelf.expired.store(true, Ordering::Relaxed);
            key(&mut looped, KeyCode::Char('x')).await;
            // Its word gone from the status line, it goes.
            looped.app.status = None;
            seconds(&mut looped, 3).await;
            let drawn = screen(&mut looped);
            // Another account's comes from the provider the config names,
            // left by the test at TIDAL.
            let service = if meets.is_empty() { "Spotify" } else { "TIDAL" };
            assert!(
                drawn.contains(&format!("signed in to {service} again")),
                "{drawn}"
            );
            assert_eq!(looped.edits(), sent);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_refused_with_its_session_is_waited_for_no_more_on_the_one_opened_again() {
        let mut looped = mine_holding(&["1", "2"]).await;
        keeping(&mut looped, Kept::default()).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        for _ in 0..2 {
            key(&mut looped, KeyCode::Char('>')).await;
        }
        assert_eq!(looped.edits(), ["reorder mine from 1 2 to 2 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_a_key_asked_of_a_session_refused_is_said_to_be_asked_again() {
        // Nothing asks for it again, as the page, the song and the search
        // are: "signed in to Spotify again" read as if it had been done.
        use KeyCode::{Char, Enter, Esc};
        let said = "signed in to Spotify again: what you asked was refused, ask again";
        let asks: [&[KeyCode]; 5] = [
            &[Char('A')],
            &[Char('>')],
            &[Char('P'), Enter, Char('x'), Enter],
            &[Esc, Char('e')],
            &[Char('h'), Enter, Char('z')],
        ];
        for pressed in asks {
            let (last, first) = pressed.split_last().expect("a key");
            let mut looped = match last {
                Char('z') => Looped::signed_in(moods(), Section::Playlists).await,
                _ => mine_holding(&["1", "2"]).await,
            };
            keeping(&mut looped, Kept::default()).await;
            keys(&mut looped, first).await;
            looped.shelf.expired.store(true, Ordering::Relaxed);
            looped.carry_out_refused(Action::Key((*last).into())).await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains(said), "{pressed:?}: {drawn}");
        }

        // Nor for what was asked while the session was being opened again.
        let mut looped = mine_holding(&["1", "2"]).await;
        keeping(&mut looped, Kept::meeting(&[Meets::NoAnswer])).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        for asked in [Action::LoadHome, Action::Key(Char('A').into())] {
            looped.carry_out_refused(asked).await;
        }
        seconds(&mut looped, 3).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains(said), "{drawn}");

        // Once the sign-in is refused as well, that is what is said, and it
        // is no word of the next session opened again.
        let mut looped = mine_holding(&["1", "2"]).await;
        keeping(&mut looped, Kept::meeting(&[Meets::Refusal; 2])).await;
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped
            .carry_out_refused(Action::Key(Char('A').into()))
            .await;
        seconds(&mut looped, 3).await;
        assert!(looped.app.session.is_none());
        looped.sign_in_again().await;
        keeping(&mut looped, Kept::default()).await;
        refused_mine(&mut looped).await;
        seconds(&mut looped, 6).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("signed in to Spotify again"), "{drawn}");
        assert!(!drawn.contains(said), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_lists_of_an_account_stay_on_a_session_opened_again_and_go_with_another_account() {
        // Read again with each session, New releases took one request for
        // each artist followed, and the place in it was lost.
        let page = |looped: &Looped| {
            let listed = looped.shelf.listed.lock().expect("listed").clone();
            let lists = ["releases", "the stations", "the editors' picks"];
            let read = listed
                .iter()
                .filter(|l| lists.iter().any(|list| l.starts_with(list)));
            let lit = looped.app.selected_card().map(|card| card.title);
            (read.count(), lit.unwrap_or_default())
        };
        for (meets, stay) in [(&[][..], true), (&[Meets::Another], false)] {
            for (section, second) in [
                (Section::Releases, "Spring"),
                (Section::Radio, "Talk"),
                (Section::Picks, "Newer"),
            ] {
                let shelf = crate::catalogue::Shelf {
                    stations: stations(true).stations,
                    picks: Some(music::GenreDetail {
                        sections: vec![shelf_of("New music", &["Fresh", "Newer"], None)],
                        ..Default::default()
                    }),
                    ..releases(true)
                };
                let mut looped = Looped::signed_in(shelf, section).await;
                keeping(&mut looped, Kept::meeting(meets)).await;
                looped.carry_out(Action::SessionReady).await;
                key(&mut looped, KeyCode::Char('l')).await;
                let before = page(&looped);
                assert_eq!(before, (1, second.to_owned()));
                looped.shelf.expired.store(true, Ordering::Relaxed);
                looped.carry_out_refused(Action::LoadHome).await;
                assert_eq!(page(&looped) == before, stay, "{before:?}");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_opened_again_on_another_server_leaves_the_queue_of_the_last_one() {
        // Signed in to since by another copy of the app, as a Plex account
        // can have several: the same ids are other songs there.
        let mut looped = on_the_road("A friend's").await;
        keeping(&mut looped, Kept::default()).await;
        looped.app.signed_in_at = Some("Living room".into());
        let _ = told(&looped);
        looped.shelf.expired.store(true, Ordering::Relaxed);
        looped.carry_out_refused(Action::LoadHome).await;
        seconds(&mut looped, 6).await;
        assert_eq!(told(&looped), ["attach"]);
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Nothing playing"), "{drawn}");
        assert!(looped.app.queue.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_widevine_search_or_download_ends_once_the_service_it_is_for_is_left() {
        // Else its terms come up over the next service, or its failure
        // answers what that one asks about the module.
        for (searching, left) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut app = App::default();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let slowly = tokio::time::sleep(Duration::from_secs(5));
            if searching {
                let nowhere = tokio::spawn(async {
                    slowly.await;
                    None
                });
                super::look_for_cdm(&mut app, nowhere, &tx);
            } else {
                let failing = async {
                    slowly.await;
                    Err(anyhow::anyhow!("no answer"))
                };
                super::download_cdm(&mut app, failing, &tx);
            }
            tokio::task::yield_now().await;
            if left {
                app.update(Action::SwitchProvider);
            }
            tokio::time::sleep(Duration::from_secs(10)).await;
            let said = rx.try_recv().ok();
            assert_eq!(said.is_none(), left, "searching: {searching}, {said:?}");
        }
    }

    #[test]
    fn a_sign_in_window_answers_with_its_cookies_and_anything_else_brings_the_box_back() {
        assert!(matches!(
            after_window(Outcome::Cookies("arl=q".into())),
            Action::Answer(header) if header == "arl=q"
        ));
        for outcome in [Outcome::Closed, Outcome::Failed("no webkit".into())] {
            assert!(matches!(after_window(outcome), Action::PasteCookies(_)));
        }
    }

    #[test]
    fn a_sign_in_window_that_could_not_open_says_why_over_the_paste_box() {
        let mut app = App::default();
        app.config.provider.kind = crate::config::ProviderKind::Deezer;
        let mut left_by = |outcome| {
            app.update(after_window(outcome));
            drawn(&mut app)
        };
        let promised = "Enter with nothing pasted opens the sign-in window.";
        let screen = left_by(Outcome::Failed("webkit2gtk is not installed".into()));
        assert!(screen.contains("Paste the cookies"), "{screen}");
        let why = "No sign-in window: webkit2gtk is not installed.";
        assert!(screen.contains(why), "{screen}");
        assert!(!screen.contains(promised), "{screen}");
        // One that opened and was closed opens again.
        let screen = left_by(Outcome::Closed);
        assert!(screen.contains(promised), "{screen}");
        assert!(!screen.contains("No sign-in window"), "{screen}");
    }

    /// What the log has at debug level of `app` taking `actions`, each
    /// acted on as the loop does, less what reaches outside the app.
    fn logged(app: &mut App, actions: impl IntoIterator<Item = Action>) -> String {
        use crate::config::log::tests::{at_debug, Sink};
        let log = Sink::default();
        tracing::subscriber::with_default(at_debug(log.clone()), || {
            for action in actions {
                let mut next = Some(action);
                while let Some(action) = next {
                    super::log_action(app, &action);
                    next = app.update(action);
                }
            }
        });
        log.text()
    }

    /// The keys that type `text`, then Enter.
    fn typing(text: &str) -> impl Iterator<Item = Action> + '_ {
        let keys = text.chars().map(KeyCode::Char).chain([KeyCode::Enter]);
        keys.map(|code| Action::Key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    #[test]
    fn what_is_typed_into_a_secret_box_is_not_in_the_debug_log() {
        use crate::shell::form::{Form, STATION};
        use crate::shell::login::{Field, LoginState, Secret};
        use crate::shell::sessionview::SessionBox;
        use crate::shell::settings::{Edit, Setting};
        let signing_in = |login| App {
            login,
            ..App::default()
        };
        let signed_in = || App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        let editing = |setting| App {
            setting_edit: Some(Edit {
                setting,
                typed: String::new(),
            }),
            ..signed_in()
        };
        let password = LoginState::Password {
            server: "https://jf.example.org".into(),
            username: "colin".into(),
            typed: Secret::default(),
            keeps: false,
        };
        let cookies = LoginState::Secret {
            typed: Secret::default(),
            no_window: None,
        };
        let user = LoginState::Text {
            field: Field::Username(crate::config::Server::Jellyfin),
            typed: String::new(),
        };
        let draft = music::StationDraft::default();
        let station = App {
            station_form: Some(Form::new(None, "A new station".into(), &STATION, draft)),
            ..signed_in()
        };
        let mut joining = SessionBox::new(&Default::default());
        joining.code = Some(String::new());
        let session = App {
            session_box: Some(joining),
            ..signed_in()
        };
        let boxes = [
            // Whoever has a Session's code can join it.
            ("session", session),
            ("password", signing_in(password)),
            ("cookies", signing_in(cookies)),
            ("user", signing_in(user)),
            ("key", editing(Setting::MalojaKey)),
            // An address can have a password in it.
            ("proxy", editing(Setting::Proxy)),
            ("station", station),
        ];
        for (name, mut app) in boxes {
            let log = logged(&mut app, typing("s3cret"));
            assert!(log.contains("code: Enter"), "{name}: {log}");
            for typed in ["s3cret", "Char('s')", "Char('3')"] {
                assert!(!log.contains(typed), "{name}: {log}");
            }
        }
        // The rows of the Session box take no code: a run is replayed from
        // the keys pressed on them.
        let mut rows = App {
            session_box: Some(SessionBox::new(&Default::default())),
            ..signed_in()
        };
        let down = Action::Key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
        let log = logged(&mut rows, [down]);
        assert!(log.contains("Char('j')"), "{log}");
    }

    #[test]
    fn the_cookies_a_sign_in_window_hands_back_are_not_in_the_debug_log() {
        let mut app = App::default();
        let answer = after_window(Outcome::Cookies("arl=s3cret".into()));
        let answer = super::from_sign_in(app.start_signing_in(), answer);
        let log = logged(&mut app, [answer]);
        assert!(log.contains("Answer"), "{log}");
        assert!(!log.contains("s3cret"), "{log}");
        // A key that goes into no box is told whole: a run is replayed
        // from it.
        let log = logged(&mut App::default(), typing("j"));
        assert!(log.contains("Char('j')"), "{log}");
    }

    #[test]
    fn the_people_an_action_lists_are_not_in_the_debug_log() {
        let channels = crate::shell::tests::channels();
        let members = r#"{"type":"members","members":[{"id":"a","name":"Jo","host":true}]}"#;
        let members = serde_json::from_str(members).expect("what the server says");
        let heard = crate::listening::Heard::said(members);
        // Spotify names a Blend after the two who share it.
        let mut blend = crate::library::Playlist::sample("Jo + Kim", 12);
        blend.creator = "Jo".into();
        let client = crate::catalogue::Session::sample();
        let playlists = super::from_session(&client, Action::PlaylistsLoaded(vec![blend]));
        let refused = Err("cannot resolve the handle jo@example.org".into());
        let lists = [
            ("ChannelsListed", Action::ChannelsListed(channels)),
            ("Members", Action::SessionHeard { link: 0, heard }),
            ("PlaylistsLoaded", playlists),
            (
                "ScrobblerLinked",
                Action::ScrobblerLinked("tealfm", refused),
            ),
        ];
        for (what, action) in lists {
            let mut app = App {
                session: Some(client.clone()),
                ..App::default()
            };
            let log = logged(&mut app, [action]);
            assert!(log.contains(what), "{log}");
            assert!(!log.contains("Jo") && !log.contains("jo@"), "{log}");
        }
    }

    #[test]
    fn a_password_in_an_address_is_not_in_the_debug_log_where_the_action_is_cut_short() {
        let draft = music::StationDraft {
            name: "Jazz".into(),
            address: format!("https://jo:{}@jazz.example.org", "s3cret".repeat(20)),
            ..Default::default()
        };
        let adding = Action::EditStation(crate::shell::StationEdit::Add(draft));
        let log = logged(&mut App::default(), [adding]);
        assert!(log.contains("https://"), "{log}");
        assert!(!log.contains("s3cret"), "{log}");
    }

    #[test]
    fn the_home_folder_is_not_in_the_debug_log_where_the_action_is_cut_short_inside_it() {
        let home = std::env::home_dir().expect("a home");
        let home = home.to_string_lossy();
        // What is kept of the action ends two letters before the folder
        // does, or a little earlier where its backslashes are doubled.
        let before = "Error(\"".len() + home.len() - 2;
        let padding = "x".repeat(120usize.saturating_sub(before));
        let failed = Action::Error(format!("{padding}{home}"));
        let log = logged(&mut App::default(), [failed]);
        assert!(log.contains(&format!("{padding}~")), "{log}");
    }

    #[test]
    fn a_setting_is_handed_to_the_engine_playing_and_a_reload_picks_the_track_up_where_it_was() {
        use crate::domain::{Quality, Track, TrackId};
        use crate::playback::Cmd;
        use crate::shell::settings::Setting;
        use std::time::Duration;
        let (tx, rx) = std::sync::mpsc::channel();
        let told = || rx.try_iter().collect::<Vec<_>>();
        super::start_track(
            &mut App::default(),
            Some(Track::sample("t", "a", Duration::ZERO)),
            &tx,
        );
        assert!(told().is_empty(), "signed out: no engine to ask");

        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        let track = Track::sample("t", "a", Duration::from_secs(200));
        super::start_track(&mut app, Some(track.clone()), &tx);
        assert!(matches!(told().as_slice(), [Cmd::Play(_)]), "as set");
        app.update(Action::Playback(crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: Quality::High,
        }));
        app.now_playing.place(Duration::from_secs(40));
        app.lined_up = Some((track.id.clone(), TrackId::from("next")));

        app.config.audio.set_quality(Quality::High);
        super::retune(&mut app, Setting::Quality, &tx);
        assert!(matches!(
            told().as_slice(),
            [Cmd::Retune(o)] if o.quality == music::Quality::High
        ));
        assert!(app.lined_up.is_some(), "lined up for the same join");
        // Joined or not by the old setting: taken back, to line up again.
        app.config.audio.gapless = false;
        super::retune(&mut app, Setting::Gapless, &tx);
        assert!(matches!(
            told().as_slice(),
            [Cmd::Retune(o), Cmd::Unline] if !o.gapless
        ));
        assert_eq!(app.lined_up, None);

        super::reload_track(&mut app, &tx);
        assert!(matches!(
            told().as_slice(),
            [Cmd::Reload(id, at)] if *id == track.id && at.as_secs() == 40
        ));
        // Chosen from a moment of it and not yet started: from there.
        app.starting = Some(Duration::from_secs(15));
        super::reload_track(&mut app, &tx);
        assert!(matches!(
            told().as_slice(),
            [Cmd::Reload(_, at)] if at.as_secs() == 15
        ));
        app.starting = None;
        // Paused, and its listen settled: still where it was, and loaded
        // paused, so nothing is heard.
        app.settle_listen(app.now_playing.position, music::Cause::Listener);
        app.now_playing.playing = false;
        super::reload_track(&mut app, &tx);
        assert!(matches!(
            told().as_slice(),
            [Cmd::ReloadPaused(id, at)] if *id == track.id && at.as_secs() == 40
        ));
        app.now_playing.playing = true;

        // The engine asks for the track again after a setting; one loaded
        // or chosen since has the setting already, and the ask is let go.
        let reload =
            |app: &mut App| app.update(Action::Playback(crate::playback::PlaybackEvent::Reload));
        super::retune(&mut app, Setting::Normalisation, &tx);
        assert!(matches!(reload(&mut app), Some(Action::ReloadTrack)));
        super::reload_track(&mut app, &tx);
        assert!(reload(&mut app).is_none(), "loaded since");
        told();

        // Two settings the service serves the same way ask for the same
        // level, so the engine has nothing to fetch again.
        for setting in [Quality::HiResLossless, Quality::Lossless] {
            app.config.audio.set_quality(setting);
            super::retune(&mut app, Setting::Quality, &tx);
            assert!(matches!(
                told().as_slice(),
                [Cmd::Retune(o)] if o.quality == music::Quality::Lossless
            ));
        }

        // A track chosen and not yet started is loaded again from its top,
        // not where the one before it was.
        let next = Track {
            id: TrackId::from(1),
            ..Track::sample("u", "a", Duration::from_secs(200))
        };
        super::retune(&mut app, Setting::Normalisation, &tx);
        super::start_track(&mut app, Some(next.clone()), &tx);
        told();
        assert!(reload(&mut app).is_none(), "chosen since");
        super::reload_track(&mut app, &tx);
        assert!(matches!(
            told().as_slice(),
            [Cmd::Reload(id, at)] if *id == next.id && at.is_zero()
        ));
    }

    #[test]
    fn with_no_window_to_open_the_paste_box_comes_back() {
        // No provider, no main-thread host: the screen must not be left
        // waiting on a window that never comes, nor the box say that Enter
        // opens one.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::default();
        app.start_signing_in();
        open_sign_in_window(&app, &tx);
        let told = app.update(rx.try_recv().expect("an answer"));
        assert!(matches!(told, Some(Action::PasteCookies(Some(_)))));
    }

    #[tokio::test(start_paused = true)]
    async fn a_sign_in_window_that_ends_as_its_sign_in_is_left_does_not_touch_the_next_one() {
        for code in [KeyCode::Tab, KeyCode::Esc] {
            for ended in [
                Outcome::Cookies("arl=q".into()),
                Outcome::Closed,
                Outcome::Failed("no webkit".into()),
            ] {
                let mut app = App::default();
                let asking = app.start_signing_in();
                app.update(Action::OpenSignInWindow);
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                let (end, window) = tokio::sync::oneshot::channel();
                let (input, _asked) = tokio::sync::mpsc::unbounded_channel();
                assert!(end.send(ended).is_ok());
                super::await_window(window, input, asking, tx).await;
                let late = rx.try_recv().expect("an answer");
                let what = format!("{code:?}: {late:?}");
                let [left, after] = left_by(&mut app, code, late);
                assert!(left.contains("Contacting"), "{what}: {left}");
                assert_eq!(after, left, "{what}");
            }
        }
        // Nor does it cover why its own sign-in failed.
        let mut app = App::default();
        let sign_in = app.start_signing_in();
        let message = "the cookies are no longer taken".into();
        app.update(Action::SignInFailed { sign_in, message });
        let late = after_window(Outcome::Closed);
        assert!(app.update(super::from_sign_in(sign_in, late)).is_none());
    }

    use crate::shell::Repaint;
    use ratatui::backend::{Backend as _, TestBackend};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::Paragraph;
    use ratatui::Terminal;

    /// A terminal showing "lyrics" in its first cells, as the last frame left it.
    fn shown() -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(6, 1)).unwrap();
        terminal
            .draw(|f| f.render_widget(Paragraph::new("lyrics"), f.area()))
            .unwrap();
        terminal
    }

    #[test]
    fn a_redraw_leaves_the_screen_up_and_writes_every_cell_again() {
        // A wipe blanks the terminal until the next frame lands, and a large
        // cover takes the terminal a moment to put back: a blank flash.
        let mut terminal = shown();
        repaint(&mut terminal, Repaint::Redraw).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(0, 0)].symbol(),
            "l",
            "nothing wiped"
        );
        // The screen no longer matches the last frame -- as when a modal
        // went over cells an image protocol marks `Skip`. The same frame
        // again writes nothing by diff; after a redraw it writes it all.
        let mut terminal = shown();
        terminal
            .backend_mut()
            .clear_region(ratatui::backend::ClearType::All)
            .unwrap();
        repaint(&mut terminal, Repaint::Redraw).unwrap();
        terminal
            .draw(|f| f.render_widget(Paragraph::new("lyrics"), f.area()))
            .unwrap();
        assert_eq!(
            super::super::geometry::row(terminal.backend().buffer(), 0),
            "lyrics",
            "every cell written again"
        );
    }

    #[test]
    fn a_wipe_clears_the_screen_and_none_leaves_it() {
        let mut terminal = shown();
        repaint(&mut terminal, Repaint::None).unwrap();
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), "l");
        repaint(&mut terminal, Repaint::Wipe).unwrap();
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), " ");
    }

    #[test]
    fn a_config_that_cannot_be_read_is_named_in_the_status_and_one_that_can_says_nothing() {
        // Said once signed in: the sign-in screen covers the status line,
        // and opening the session used to wipe a notice said under it.
        let signed_in = |app: &mut super::App| {
            app.update(Action::SessionOpened(crate::catalogue::Session::sample()));
            app.status_since
                .is_some()
                .then(|| app.status.clone().unwrap_or_default())
        };
        let good = crate::config::Config::default();
        assert_eq!(
            signed_in(&mut super::app_for(&good)),
            None,
            "a clean config says nothing"
        );

        let mut keys = good.clone();
        keys.keys.insert("down".into(), "not a key".into());
        let mut app = super::app_for(&keys);
        assert_eq!(app.status, None, "nothing said under the sign-in screen");
        // A scrobbler refused at start is said after it, not over it: each
        // alone, as one line holding both lost the end past the pane's edge.
        let refused = Err("teal.fm refused".to_owned());
        app.update(Action::ScrobblerLinked("tealfm", refused));
        let status = signed_in(&mut app).unwrap_or_default();
        assert!(status.starts_with("config: "), "{status}");
        assert!(status.contains("not a key"), "the key is named: {status}");
        app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
        app.update(Action::Tick);
        assert_eq!(app.status.as_deref(), Some("teal.fm refused"));

        // Each thing that could not be read in turn, in the same order at
        // every start, and the colours after the keys.
        let mut several = good.clone();
        several.keys.insert("quit".into(), "x".into());
        several.keys.insert("queue_previous".into(), "P".into());
        several.ui.colors.insert("accent".into(), "blue-ish".into());
        let mut app = super::app_for(&several);
        let mut status = signed_in(&mut app).unwrap_or_default();
        for named in ["add_to_playlist", "remove", "blue-ish"] {
            assert!(status.contains(named), "{named}: {status}");
            app.status_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(30));
            app.update(Action::Tick);
            status = app.status.clone().unwrap_or_default();
        }
        assert_eq!(status, "");

        let mut colours = good.clone();
        colours.ui.colors.insert("accent".into(), "blue-ish".into());
        let status = signed_in(&mut super::app_for(&colours)).unwrap_or_default();
        assert!(status.contains("blue-ish"), "the colour is named: {status}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_maloja_server_out_of_reach_is_said_without_the_key_its_address_carries() {
        crate::config::install_tls_provider();
        let (maloja, url) = server().await;
        let mut app = App {
            session: Some(crate::catalogue::Session::sample()),
            ..App::default()
        };
        app.config.scrobble.maloja = Some(crate::config::MalojaConfig {
            url,
            key: "s3cret".into(),
        });
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let row = crate::shell::settings::Setting::MalojaKey;
        super::relink_scrobblers(&mut app, &row, &tx);
        // It hangs up on the question.
        drop(asked(&maloja).await);
        app.update(rx.recv().await.expect("why it is not linked"));
        // Wide enough for the whole line, which ends on the address.
        let app = &mut app;
        let buf = crate::shell::geometry::draw(300, 30, |f, _, _| crate::shell::draw(f, app));
        let drawn = crate::shell::geometry::text(&buf);
        for said in ["cannot reach the maloja server", "/test?<redacted>"] {
            assert!(drawn.contains(said), "{said}: {drawn}");
        }
        assert!(!drawn.contains("s3cret"), "{drawn}");
    }

    #[test]
    fn the_app_starts_on_the_keys_and_colours_the_config_names() {
        use crossterm::event::KeyCode;
        let mut config = crate::config::Config::default();
        config.keys.insert("down".into(), "J".into());
        config.ui.colors.insert("accent".into(), "#ff0000".into());
        let app = super::app_for(&config);
        assert_eq!(app.config.keys, config.keys, "the config is kept to edit");
        assert_eq!(app.config_saved.keys, config.keys, "and what the file has");
        // Opened by `run` alone: tests call this, and on Windows they run
        // in the user's own home.
        assert_eq!(app.state_path, None);
        assert_eq!(app.keymap.resolve(KeyCode::Char('J')), KeyCode::Char('j'));
        assert_eq!(app.palette.accent, ratatui::style::Color::Rgb(255, 0, 0));
    }

    #[test]
    fn a_blank_cell_over_a_wiped_screen_is_still_written() {
        let area = Rect::new(0, 0, 3, 1);
        let next = Buffer::empty(area);
        let mut wiped = Buffer::empty(area);
        assert!(wiped.diff(&next).is_empty(), "a plain wipe writes nothing");
        unsettle(&mut wiped);
        assert_eq!(wiped.diff(&next).len(), 3, "every blank cell is written");
    }

    /// A comment by `name` saying `body`, as a service lists one.
    fn comment(name: &str, body: &str) -> music::Comment {
        music::Comment {
            id: format!("{name}: {body}"),
            author: music::Contributor {
                name: name.to_owned(),
                ..Default::default()
            },
            body: body.to_owned(),
            ..Default::default()
        }
    }

    /// Signed in to a service whose songs carry `pages` of comments, or
    /// none at all, while the song "song" plays.
    async fn commented(pages: Option<Vec<Vec<music::Comment>>>) -> Looped {
        let shelf = crate::catalogue::Shelf {
            comments: pages,
            ..Default::default()
        };
        playing_song(shelf).await
    }

    /// Signed in to `shelf`'s service while the song "song" plays.
    async fn playing_song(mut shelf: crate::catalogue::Shelf) -> Looped {
        shelf.saved_tracks.get_or_insert_with(Vec::new);
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        play_on(&mut looped, "song");
        looped
    }

    /// A comment by `name` saying `body`, which `count` replies answer,
    /// read from `thread`.
    fn answered(name: &str, body: &str, count: usize, thread: &str) -> music::Comment {
        let mut answered = comment(name, body);
        answered.reply_count = count;
        answered.thread = Some(thread.to_owned());
        answered
    }

    fn play_on(looped: &mut Looped, id: &str) {
        let length = Duration::from_secs(200);
        let mut track = crate::domain::Track::sample("Song", "Singer", length);
        track.id = crate::domain::TrackId::from(id);
        looped.app.now_playing.track = Some(track);
    }

    /// The rows inside the comments pane, as drawn, none where it is shut.
    fn comments_pane(looped: &mut Looped) -> Vec<String> {
        pane_on(&screen(looped))
    }

    /// The comments pane's rows on a `screen`.
    fn pane_on(screen: &str) -> Vec<String> {
        let rows: Vec<Vec<char>> = screen.lines().map(|l| l.chars().collect()).collect();
        let at = |row: &[char], c: char| row.iter().position(|x| *x == c);
        let title = rows.iter().position(|row| {
            let text: String = row.iter().collect();
            text.contains("╭ Comments ")
        });
        let Some(title) = title else {
            return Vec::new();
        };
        let (left, right) = (at(&rows[title], '╭'), at(&rows[title], '╮'));
        let (Some(left), Some(right)) = (left, right) else {
            return Vec::new();
        };
        let inside = rows[title + 1..].iter().take_while(|row| row[left] == '│');
        let inside = inside.map(|row| row[left + 1..right].iter().collect::<String>());
        inside.map(|row| row.trim_end().to_owned()).collect()
    }

    /// The rows of the comments pane drawn as the cursor's, a reply's
    /// from where its indent ends.
    fn picked(looped: &mut Looped) -> Vec<String> {
        let selection = looped.app.palette.selection;
        let app = &mut looped.app;
        let buf = crate::shell::geometry::draw(100, 30, |f, _, _| crate::shell::draw(f, app));
        let text = crate::shell::geometry::text(&buf);
        let rows: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
        let title = rows.iter().position(|row| {
            let text: String = row.iter().collect();
            text.contains("╭ Comments ")
        });
        let (Some(title), mut picked) = (title, Vec::new()) else {
            return Vec::new();
        };
        let at = |c: char| rows[title].iter().position(|x| *x == c).unwrap_or_default();
        let (left, right) = (at('╭'), at('╮'));
        for (y, row) in rows.iter().enumerate().skip(title + 1) {
            let mut cells = (left + 1..right).map(|x| &buf[(x as u16, y as u16)]);
            if cells.any(|cell| cell.bg == selection) {
                let text: String = row[left + 1..right].iter().collect();
                picked.push(text.trim_end().to_owned());
            }
        }
        picked
    }

    /// The comments and the replies the service was asked for, in order.
    fn comments_read(looped: &Looped) -> Vec<String> {
        let listed = looped.shelf.listed.lock().expect("listed");
        let asked = |line: &&String| line.starts_with("comments") || line.starts_with("replies");
        let comments = listed.iter().filter(asked);
        comments.cloned().collect()
    }

    /// "Listener {n}" for each `n`, saying hello on two lines: four rows
    /// a comment, five fill the pane's twenty to its last row.
    fn listeners(each: std::ops::Range<usize>) -> Vec<music::Comment> {
        let named = |n: usize| comment(&format!("Listener {n}"), "Hello\nagain");
        each.map(named).collect()
    }

    fn now() -> i64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        now.map_or(0, |now| now.as_secs() as i64)
    }

    #[tokio::test(start_paused = true)]
    async fn w_shows_who_commented_on_the_song_playing_what_they_said_when_and_how_liked() {
        let mut thanks = comment("Singer", "Thanks for listening\nSee you on tour");
        thanks.by_artist = true;
        thanks.posted = Some(now() - 3 * 3600 - 30);
        thanks.likes = Some(12_345);
        thanks.reply_count = 4;
        let mut bridge = comment("Fan", "That bridge");
        bridge.at = Some(Duration::from_secs(83));
        bridge.posted = Some(now() - 9 * 86_400);
        bridge.likes = Some(1);
        bridge.reply_count = 1;
        let singer = music::Contributor {
            name: "Singer".to_owned(),
            ..Default::default()
        };
        bridge.artist_liked = Some(singer);
        let mut quiet = comment("Lurker", "Just words");
        quiet.likes = Some(0);
        let mut looped = commented(Some(vec![vec![thanks, quiet, bridge]])).await;
        looped.press('W').await;

        let drawn = comments_pane(&mut looped);
        let said = [
            "Singer · Artist",
            "Thanks for listening",
            "See you on tour",
            "3 hours ago · 12K likes",
            "    4 replies",
            "",
            "Lurker",
            "Just words",
            "",
            "Fan at 1:23",
            "That bridge",
            "A week ago · 1 like · Liked by Singer",
            "    1 reply",
            "",
        ];
        assert_eq!(drawn[..said.len()], said);
        assert!(
            drawn[said.len()..].iter().all(String::is_empty),
            "{drawn:#?}"
        );
        assert_eq!(comments_read(&looped), ["comments on song"]);
        assert_eq!(picked(&mut looped), ["Singer · Artist"]);
        key(&mut looped, KeyCode::Down).await;
        assert_eq!(picked(&mut looped), ["Lurker"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_are_read_a_page_at_a_time_as_the_cursor_nears_the_end() {
        let pages = vec![listeners(0..20), listeners(20..40), listeners(40..45)];
        let mut looped = commented(Some(pages)).await;
        looped.press('W').await;
        let bottom = format!("╰{}╯", "─".repeat(70));
        assert!(
            screen(&mut looped).contains(&bottom),
            "the pane full, its foot whole"
        );
        // Twenty in hand are within the cursor's reach: the second page
        // was read at once, and the third waits for the cursor.
        let j = || KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        for _ in 0..19 {
            let read = looped.app.on_key(j());
            assert!(read.is_none(), "{read:?}");
        }
        let read = looped.app.on_key(j());
        assert!(matches!(read, Some(Action::ReadComments(_))), "{read:?}");
        // At the last in hand while the page is on its way.
        for _ in 0..19 {
            let read = looped.app.on_key(j());
            assert!(read.is_none(), "one read at a time: {read:?}");
        }
        let pane = comments_pane(&mut looped);
        let drawn = pane.iter().rev().filter(|row| !row.is_empty());
        let drawn: Vec<&String> = drawn.take(2).collect();
        assert_eq!(drawn, ["Loading more comments…", "again"]);
        assert!(pane.contains(&"Listener 39".to_owned()), "{pane:#?}");
        looped.carry_out(read.expect("a read")).await;
        let down = || KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
        for _ in 0..10 {
            if let Some(read) = looped.app.on_key(down()) {
                looped.carry_out(read).await;
            }
        }
        let pane = comments_pane(&mut looped);
        let drawn = pane.iter().rev().filter(|row| !row.is_empty());
        let drawn: Vec<&String> = drawn.take(2).collect();
        assert_eq!(drawn, ["again", "Hello"]);
        assert_eq!(pane[0], "Listener 40", "the last five fill the pane");
        assert_eq!(picked(&mut looped), ["Listener 44"]);
        // Back up, the view follows the cursor to the top.
        for _ in 0..43 {
            key(&mut looped, KeyCode::Char('k')).await;
        }
        assert_eq!(comments_pane(&mut looped)[0], "Listener 1");
        key(&mut looped, KeyCode::Up).await;
        assert_eq!(comments_pane(&mut looped)[0], "Listener 0");
        assert_eq!(picked(&mut looped), ["Listener 0"]);
    }

    #[tokio::test(start_paused = true)]
    async fn ctrl_d_reads_the_next_comments_as_j_does() {
        // The page it asked for was never sent for: "Loading more
        // comments…" stayed up, and `j` went no further either.
        let pages = vec![listeners(0..20), listeners(20..40), listeners(40..45)];
        let mut looped = commented(Some(pages)).await;
        looped.press('W').await;
        // Half a page is one comment at least: as many as there are is
        // enough to reach the last.
        for _ in 0..45 {
            half_page_down(&mut looped).await;
        }
        assert_eq!(picked(&mut looped), ["Listener 44"]);
    }

    #[tokio::test(start_paused = true)]
    async fn l_shows_the_replies_to_the_comment_picked_under_it_a_page_at_a_time_and_h_hides_them()
    {
        let mut answer = comment("Singer", "Our drummer");
        answer.by_artist = true;
        let first = vec![answer, comment("Lurker", "Thanks")];
        let pages = vec![first, vec![comment("Fan", "Wow")]];
        let asked = answered("Fan", "Who plays the bridge?", 3, "bridge");
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![asked, comment("Other", "Hi")]]),
            replies: std::collections::HashMap::from([("bridge".to_owned(), pages)]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        let closed = ["Fan", "Who plays the bridge?", "    3 replies", "", "Other"];
        assert_eq!(comments_pane(&mut looped)[..5], closed);

        let l = || KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE);
        let read = looped.app.on_key(l()).expect("the replies asked for");
        let reading = "    Hide replies · Loading replies…";
        assert_eq!(comments_pane(&mut looped)[2], reading);
        looped.carry_out(read).await;
        let thread = [
            "Fan",
            "Who plays the bridge?",
            "    Singer · Artist",
            "    Our drummer",
            "    Lurker",
            "    Thanks",
            "    Hide replies · More replies",
            "",
            "Other",
        ];
        assert_eq!(comments_pane(&mut looped)[..thread.len()], thread);
        // Hidden from a reply, the cursor back on the comment they answer.
        key(&mut looped, KeyCode::Char('j')).await;
        assert_eq!(picked(&mut looped), ["    Singer · Artist"]);
        key(&mut looped, KeyCode::Left).await;
        assert_eq!(comments_pane(&mut looped)[..5], closed);
        assert_eq!(picked(&mut looped), ["Fan"]);
        // Shown again as they were, the third not read yet.
        let read = looped.app.on_key(l());
        assert!(read.is_none(), "{read:?}");
        assert_eq!(comments_pane(&mut looped)[..thread.len()], thread);
        // The cursor goes through the replies, and l on one reads more.
        key(&mut looped, KeyCode::Char('j')).await;
        key(&mut looped, KeyCode::Right).await;
        let pane = comments_pane(&mut looped);
        assert_eq!(pane[6..10], ["    Fan", "    Wow", "    Hide replies", ""]);
        let read = looped.app.on_key(l());
        assert!(read.is_none(), "all three in hand: {read:?}");
        key(&mut looped, KeyCode::Char('j')).await;
        key(&mut looped, KeyCode::Char('h')).await;
        assert_eq!(comments_pane(&mut looped)[..5], closed);
        assert_eq!(picked(&mut looped), ["Fan"]);
        key(&mut looped, KeyCode::Char('l')).await;
        assert_eq!(comments_pane(&mut looped)[8], "    Hide replies");
        let asked = ["comments on song", "replies to bridge on song"];
        assert_eq!(comments_read(&looped), asked, "the thread opened once");
        // From the last reply down to the next comment, and back.
        keys(&mut looped, &[KeyCode::Char('j'); 4]).await;
        assert_eq!(picked(&mut looped), ["Other"]);
        key(&mut looped, KeyCode::Up).await;
        assert_eq!(picked(&mut looped), ["    Fan"]);
    }

    #[tokio::test(start_paused = true)]
    async fn enter_plays_the_song_from_the_moment_a_comment_or_a_reply_was_left_at() {
        let mut bridge = answered("Fan", "That bridge", 1, "bridge");
        bridge.at = Some(Duration::from_secs(83));
        let mut intro = comment("Singer", "The intro too");
        intro.at = Some(Duration::from_secs(5));
        let listed = music::Track {
            id: Some("listed".into()),
            name: "Listed".to_owned(),
            ..Default::default()
        };
        let mut encore = comment("Late", "Encore");
        encore.at = Some(Duration::from_secs(250));
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![comment("Lurker", "Hi"), bridge, encore]]),
            replies: std::collections::HashMap::from([("bridge".to_owned(), vec![vec![intro]])]),
            // A song in the list under the pane, which Enter plays there.
            saved_tracks: Some(vec![listed]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        let played = looped
            .app
            .on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(played.is_none(), "no moment to play from: {played:?}");
        keys(&mut looped, &[KeyCode::Down, KeyCode::Enter]).await;
        assert_eq!(seeks(&looped), [Duration::from_secs(83)]);
        assert_eq!(looped.app.now_playing.position, Duration::from_secs(83));
        let reply = [KeyCode::Char('l'), KeyCode::Down, KeyCode::Enter];
        keys(&mut looped, &reply).await;
        assert_eq!(seeks(&looped), [Duration::from_secs(5)]);
        // Past the end of the song, short of it, as . stops.
        keys(&mut looped, &[KeyCode::Down, KeyCode::Enter]).await;
        assert_eq!(seeks(&looped), [Duration::from_secs(199)]);
        // Nowhere while the song is not loaded, nor once another one is in
        // the bar, as the sleep timer leaves it.
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        looped.app.unloaded = true;
        let played = looped.app.on_key(enter);
        assert!(played.is_none(), "not loaded: {played:?}");
        looped.app.unloaded = false;
        play_on(&mut looped, "next");
        let played = looped.app.on_key(enter);
        assert!(played.is_none(), "another song: {played:?}");
    }

    /// A comment by `name` saying `body`, left `at` seconds into the song.
    fn left_at(name: &str, body: &str, at: f64) -> music::Comment {
        let mut left = comment(name, body);
        left.at = Some(Duration::from_secs_f64(at));
        left
    }

    /// The song playing reported `at` seconds in.
    async fn played_to(looped: &mut Looped, at: f64) {
        let at = Duration::from_secs_f64(at);
        let reported = crate::playback::PlaybackEvent::Position(at);
        looped.carry_out(Action::Playback(reported)).await;
    }

    /// The cards popped up at the foot of the comments pane, as drawn on
    /// a screen tall enough for three of a line each to stand in the
    /// lowest third of the pane.
    fn popped(looped: &mut Looped) -> Vec<String> {
        popped_on(looped, 48)
    }

    /// The cards popped up at the foot of the comments pane, as drawn on a
    /// screen of `rows` rows.
    fn popped_on(looped: &mut Looped, rows: u16) -> Vec<String> {
        let pane = pane_on(&screen_of(looped, rows));
        let first = pane.iter().position(|row| row.starts_with('╭'));
        first.map_or(Vec::new(), |first| pane[first..].to_vec())
    }

    /// A card that pops up, of a comment `head` saying `body` in a line.
    fn card(head: &str, body: &str) -> Vec<String> {
        let rule = "─".repeat(68);
        let (top, bottom) = (format!("╭{rule}╮"), format!("╰{rule}╯"));
        vec![
            top,
            format!("│{head:<68}│"),
            format!("│{body:<68}│"),
            bottom,
        ]
    }

    fn cards(each: &[(&str, &str)]) -> Vec<String> {
        each.iter()
            .flat_map(|(head, body)| card(head, body))
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_playback_passes_pop_up_at_the_foot_of_the_pane_a_run_at_a_time() {
        let comments = vec![
            left_at("Solo", "Here it comes", 30.0),
            comment("Untimed", "Hi"),
            left_at("Early", "Already", 1.0),
            left_at("Intro", "Love this", 10.0),
            left_at("Two", "Same", 11.0),
            left_at("Three", "Me too", 11.5),
            left_at("Four", "Late to it", 11.8),
            left_at("Five", "Next", 13.0),
        ];
        let mut looped = commented(Some(vec![comments])).await;
        looped.press('W').await;
        played_to(&mut looped, 0.5).await;
        played_to(&mut looped, 1.2).await;
        assert_eq!(popped(&mut looped), card("Early at 0:01", "Already"));
        played_to(&mut looped, 9.0).await;
        played_to(&mut looped, 9.9).await;
        assert_eq!(popped(&mut looped), Vec::<String>::new());
        // A run takes in what is within two seconds of its first, and its
        // first three come up as playback comes to it.
        played_to(&mut looped, 10.2).await;
        let run = [
            ("Intro at 0:10", "Love this"),
            ("Two at 0:11", "Same"),
            ("Three at 0:11", "Me too"),
        ];
        assert_eq!(popped(&mut looped), cards(&run));
        played_to(&mut looped, 11.6).await;
        played_to(&mut looped, 12.0).await;
        assert_eq!(popped(&mut looped), cards(&run), "Four is of the same run");
        // They keep to the lowest third of the pane, the comments above
        // left to read: two where it takes no more, and the newest alone
        // where it takes none, whatever the pane.
        assert_eq!(popped_on(&mut looped, 36), cards(&[run[1], run[2]]));
        assert_eq!(popped_on(&mut looped, 30), cards(&[run[2]]));
        assert_eq!(popped_on(&mut looped, 14), cards(&[run[2]]));
        // Three at most: the next run sends the oldest away.
        played_to(&mut looped, 13.2).await;
        let crowded = [run[1], run[2], ("Five at 0:13", "Next")];
        assert_eq!(popped(&mut looped), cards(&crowded));
        // A jump takes them all down, and passes none.
        played_to(&mut looped, 29.5).await;
        assert_eq!(popped(&mut looped), Vec::<String>::new());
        played_to(&mut looped, 30.2).await;
        let solo = cards(&[("Solo at 0:30", "Here it comes")]);
        assert_eq!(popped(&mut looped), solo);
        // A step back as the position settles leaves them up, and passed
        // again, one is up for as long again rather than twice.
        played_to(&mut looped, 29.9).await;
        assert_eq!(popped(&mut looped), solo);
        let up = tokio::time::Instant::now();
        played_to(&mut looped, 30.1).await;
        assert_eq!(popped(&mut looped), solo);
        // Five seconds up, then gone. Each step waits a tenth of a second
        // for replies on the paused clock, after it is taken.
        let short = Duration::from_secs(5) - up.elapsed() - Duration::from_millis(1);
        tokio::time::advance(short).await;
        looped.carry_out(Action::Tick).await;
        assert_eq!(popped(&mut looped), solo);
        looped.carry_out(Action::Tick).await;
        assert_eq!(popped(&mut looped), Vec::<String>::new());
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_pop_up_only_while_the_pane_is_open_on_them() {
        let comments = vec![left_at("Intro", "Love this", 1.0)];
        let mut looped = commented(Some(vec![comments])).await;
        played_to(&mut looped, 0.5).await;
        played_to(&mut looped, 1.2).await;
        looped.press('W').await;
        // Passed before the pane saw playback.
        played_to(&mut looped, 1.4).await;
        assert_eq!(popped(&mut looped), Vec::<String>::new());
        played_to(&mut looped, 0.5).await;
        // Shut and open again, playback is seen afresh.
        looped.press('W').await;
        looped.press('W').await;
        played_to(&mut looped, 1.2).await;
        assert_eq!(popped(&mut looped), Vec::<String>::new());
        played_to(&mut looped, 0.5).await;
        played_to(&mut looped, 1.2).await;
        assert_eq!(popped(&mut looped), card("Intro at 0:01", "Love this"));
        looped.press('W').await;
        looped.press('W').await;
        assert_eq!(popped(&mut looped), Vec::<String>::new(), "taken down");
    }

    #[tokio::test(start_paused = true)]
    async fn enter_on_a_comment_pops_up_its_run_as_if_playback_had_just_passed_it() {
        let reply = left_at("Fan", "That bridge", 61.0);
        let mut asked = left_at("Two", "Same", 11.0);
        asked.reply_count = 1;
        asked.thread = Some("t".to_owned());
        let comments = vec![
            asked,
            left_at("Intro", "Love this", 10.0),
            left_at("Three", "Me too", 11.5),
            left_at("Four", "Late to it", 11.8),
            left_at("Late", "One\nTwo\nThree\nFour", 40.0),
        ];
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![comments]),
            replies: std::collections::HashMap::from([("t".to_owned(), vec![vec![reply]])]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        played_to(&mut looped, 1.0).await;
        key(&mut looped, KeyCode::Enter).await;
        let run = [
            ("Intro at 0:10", "Love this"),
            ("Two at 0:11", "Same"),
            ("Three at 0:11", "Me too"),
        ];
        assert_eq!(popped(&mut looped), cards(&run));
        // Playback reports from where it was until the seek lands.
        played_to(&mut looped, 1.25).await;
        played_to(&mut looped, 11.1).await;
        played_to(&mut looped, 11.3).await;
        assert_eq!(popped(&mut looped), cards(&run));
        // A reply pops up alone, in place of what was up.
        keys(
            &mut looped,
            &[KeyCode::Char('l'), KeyCode::Down, KeyCode::Enter],
        )
        .await;
        assert_eq!(popped(&mut looped), card("Fan at 1:01", "That bridge"));
        // Fourth of its run, it takes the last place of three.
        keys(&mut looped, &[KeyCode::Char('j'); 3]).await;
        key(&mut looped, KeyCode::Enter).await;
        let fourth = [run[0], run[1], ("Four at 0:11", "Late to it")];
        assert_eq!(popped(&mut looped), cards(&fourth));
        keys(&mut looped, &[KeyCode::Char('j'), KeyCode::Enter]).await;
        // What it says, to its second line.
        let mut late = card("Late at 0:40", "One");
        late.insert(3, format!("│{:<68}│", "Two"));
        assert_eq!(popped(&mut looped), late);
    }

    #[tokio::test(start_paused = true)]
    async fn a_reply_too_long_for_a_line_wraps_under_its_indent() {
        let long = ["word"; 14].join(" ");
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![
                answered("Fan", "Hm", 1, "long"),
                comment("Other", "Hi"),
            ]]),
            replies: std::collections::HashMap::from([(
                "long".to_owned(),
                vec![vec![comment("Poet", &long)]],
            )]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        key(&mut looped, KeyCode::Char('l')).await;
        // Sixty-nine columns: one line across the pane, two under the indent.
        let first = format!("    {}", ["word"; 13].join(" "));
        let wrapped = [
            "    Poet",
            &first,
            "    word",
            "    Hide replies",
            "",
            "Other",
        ];
        assert_eq!(comments_pane(&mut looped)[2..8], wrapped);
    }

    #[tokio::test(start_paused = true)]
    async fn the_replies_counted_are_those_read_where_more_came_than_the_comment_said() {
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![answered("Fan", "Hm", 1, "busy")]]),
            replies: std::collections::HashMap::from([(
                "busy".to_owned(),
                vec![vec![comment("One", "a"), comment("Two", "b")]],
            )]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        assert_eq!(comments_pane(&mut looped)[2], "    1 reply");
        keys(&mut looped, &[KeyCode::Char('l'), KeyCode::Char('h')]).await;
        assert_eq!(comments_pane(&mut looped)[2], "    2 replies");
    }

    #[tokio::test(start_paused = true)]
    async fn replies_listed_among_the_comments_sit_under_the_comment_they_answer() {
        // SoundCloud's way: no count and no thread, the reply naming its
        // comment and listed after it, the second on the next page.
        let asked = "Fan: Who plays the bridge?";
        let mut answer = comment("Singer", "Our drummer");
        answer.by_artist = true;
        answer.parent = Some(asked.to_owned());
        let mut thanks = comment("Lurker", "Thanks");
        thanks.parent = Some(asked.to_owned());
        let first = vec![comment("Fan", "Who plays the bridge?"), answer];
        let mut looped = commented(Some(vec![first, vec![thanks, comment("Other", "Hi")]])).await;
        looped.press('W').await;
        let closed = ["Fan", "Who plays the bridge?", "    2 replies", "", "Other"];
        assert_eq!(comments_pane(&mut looped)[..5], closed);

        key(&mut looped, KeyCode::Char('l')).await;
        let thread = [
            "Fan",
            "Who plays the bridge?",
            "    Singer · Artist",
            "    Our drummer",
            "    Lurker",
            "    Thanks",
            "    Hide replies",
            "",
            "Other",
        ];
        assert_eq!(comments_pane(&mut looped)[..thread.len()], thread);
        assert_eq!(comments_read(&looped), ["comments on song"]);
    }

    #[tokio::test(start_paused = true)]
    async fn replies_that_could_not_be_read_are_asked_for_again_the_next_time_they_are_shown() {
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![answered("Fan", "Anyone?", 2, "unreachable")]]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        key(&mut looped, KeyCode::Char('l')).await;
        let failed = "    Hide replies · Could not load the replies";
        assert_eq!(comments_pane(&mut looped)[2..4], [failed, ""]);
        key(&mut looped, KeyCode::Char('h')).await;
        assert_eq!(comments_pane(&mut looped)[2], "    2 replies");
        key(&mut looped, KeyCode::Char('l')).await;
        let asked = "replies to unreachable on song";
        assert_eq!(comments_read(&looped)[1..], [asked, asked]);

        // Counted, but with no thread to read them from.
        let mut untold = comment("Quiet", "Hmm");
        untold.reply_count = 2;
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![untold]]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        let read = looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        assert!(read.is_none(), "{read:?}");
        assert_eq!(comments_pane(&mut looped)[2], "    Hide replies");
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_page_or_a_failed_one_ends_the_replies_and_keeps_those_read() {
        let short = vec![
            vec![comment("Fan", "Agreed")],
            Vec::new(),
            vec![comment("Lost", "Unread")],
        ];
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![
                answered("Critic", "Too long", 5, "short"),
                answered("Troll", "First", 4, "cut"),
                answered("Ghost", "Boo", 2, "gone"),
            ]]),
            replies: std::collections::HashMap::from([
                ("short".to_owned(), short),
                ("cut".to_owned(), vec![vec![comment("Mod", "Be nice")]]),
            ]),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        key(&mut looped, KeyCode::Char('l')).await;
        let more = ["    Fan", "    Agreed", "    Hide replies · More replies"];
        assert_eq!(comments_pane(&mut looped)[2..5], more);
        key(&mut looped, KeyCode::Char('l')).await;
        assert_eq!(
            comments_pane(&mut looped)[2..6],
            ["    Fan", "    Agreed", "    Hide replies", ""]
        );
        let read = looped
            .app
            .on_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        assert!(read.is_none(), "the replies ended: {read:?}");

        // "cut" breaks off after its first page.
        keys(&mut looped, &[KeyCode::Char('j'), KeyCode::Char('j')]).await;
        keys(&mut looped, &[KeyCode::Char('l'), KeyCode::Char('l')]).await;
        let kept = [
            "Troll",
            "First",
            "    Mod",
            "    Be nice",
            "    Hide replies",
        ];
        assert_eq!(comments_pane(&mut looped)[6..11], kept);
        keys(&mut looped, &[KeyCode::Char('h'), KeyCode::Char('l')]).await;
        assert_eq!(comments_pane(&mut looped)[6..11], kept);
        // A thread the service hands no page of at all ends there too, and
        // is not asked again.
        keys(&mut looped, &[KeyCode::Char('j'), KeyCode::Char('j')]).await;
        let again = [KeyCode::Char('l'), KeyCode::Char('h'), KeyCode::Char('l')];
        keys(&mut looped, &again).await;
        assert_eq!(
            comments_pane(&mut looped)[12..15],
            ["Ghost", "Boo", "    Hide replies"]
        );
        let asked = [
            "replies to short on song",
            "replies to cut on song",
            "replies to gone on song",
        ];
        assert_eq!(comments_read(&looped)[1..], asked);
    }

    #[tokio::test(start_paused = true)]
    async fn at_on_a_comment_opens_the_page_of_whoever_wrote_it_and_shuts_the_pane() {
        let by = |id: &str, name: &str| {
            let mut said = comment(name, "Hi");
            said.author.id = id.to_owned();
            said
        };
        let ana = music::UserDetail {
            who: music::Contributor {
                name: "Ana Lima".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![by("", "Ghost"), by("ana", "Ana")]]),
            accounts: [("ana".to_owned(), ana)].into(),
            own_page: Some("sam".into()),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        let typed = |key| Action::Key(KeyEvent::new(key, KeyModifiers::NONE));
        let read = |looped: &Looped| looped.shelf.read.lock().expect("read").clone();
        looped.press('W').await;
        // One who goes by no id has no page, and the key is not for the
        // listener's own there: the pane stays as it was.
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("this comment does not say whose it is"),
            "{drawn}"
        );
        assert!(!comments_pane(&mut looped).is_empty() && looped.app.open.is_none());
        assert!(read(&looped)
            .iter()
            .all(|line| !line.starts_with("account")));

        looped.carry_out(typed(KeyCode::Char('j'))).await;
        looped.carry_out(typed(KeyCode::Char('@'))).await;
        let asked = read(&looped);
        assert_eq!(asked.last().map(String::as_str), Some("account ana"));
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Ana Lima"), "{drawn}");
        assert!(comments_pane(&mut looped).is_empty(), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn enter_on_who_liked_a_song_or_on_a_fan_of_it_opens_the_page_their_service_keeps() {
        use crate::shell::songview::Item;
        let who = |id: &str, name: &str| music::Contributor {
            id: id.into(),
            name: name.into(),
            avatar: None,
        };
        let song = music::Track {
            id: Some("a".into()),
            name: "Song a".into(),
            playable: true,
            ..Default::default()
        };
        let page = |name: &str| music::UserDetail {
            who: who("", name),
            ..Default::default()
        };
        let zed = music::Fan {
            who: who("zed", "Zed"),
            plays: 4,
            verified: false,
        };
        let shelf = |pages: bool| crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song.clone()]),
            likers: [("a".to_owned(), vec![who("ana", "Ana")])].into(),
            fans: [(
                "a".to_owned(),
                music::Fans {
                    top: vec![zed.clone()],
                    ..Default::default()
                },
            )]
            .into(),
            accounts: match pages {
                true => ["ana", "zed"]
                    .map(|id| (id.to_owned(), page(&format!("The page of {id}"))))
                    .into(),
                false => Default::default(),
            },
            ..Default::default()
        };
        let typed = |key| Action::Key(KeyEvent::new(key, KeyModifiers::NONE));
        let mut looped = Looped::signed_in(shelf(true), Section::Tracks).await;
        looped.press('w').await;
        for (on, said) in [
            (Item::Liker(0), "The page of ana"),
            (Item::Fan(0), "The page of zed"),
        ] {
            looped.carry_out(typed(KeyCode::Char('j'))).await;
            assert_eq!(looped.app.song.on(), on);
            looped.carry_out(typed(KeyCode::Enter)).await;
            let drawn = screen(&mut looped);
            assert!(drawn.contains(said), "{drawn}");
            looped.press_code(KeyCode::Esc).await;
        }
        // Where the service keeps no page for anyone, both are named and
        // neither is a stop of the cursor.
        let mut looped = Looped::signed_in(shelf(false), Section::Tracks).await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("Liked by Ana") && drawn.contains("Zed"),
            "{drawn}"
        );
        looped.carry_out(typed(KeyCode::Char('j'))).await;
        assert_eq!(looped.app.song.on(), Item::Song);
    }

    #[tokio::test(start_paused = true)]
    async fn at_typed_to_sign_in_again_under_the_comments_is_a_letter_of_what_is_typed() {
        let mut said = comment("Ana", "Hi");
        said.author.id = "ana".into();
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![said]]),
            accounts: [("ana".to_owned(), music::UserDetail::default())].into(),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        let key = |key| KeyEvent::new(key, KeyModifiers::NONE);
        looped.press('W').await;
        assert!(looped.app.comments.picked().is_some());
        looped.app.update(Action::SessionExpired);
        looped.app.update(Action::PasteCookies(None));
        assert!(looped.app.comments.picked().is_some());
        looped.app.on_key(key(KeyCode::Char('@')));
        // The pane has Enter while it is open.
        looped.carry_out(Action::Key(key(KeyCode::Esc))).await;
        let sent = looped.app.on_key(key(KeyCode::Enter));
        assert!(
            matches!(&sent, Some(Action::Answer(typed)) if typed == "@"),
            "{sent:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_pane_says_why_it_shows_none() {
        let said = |looped: &mut Looped| {
            let pane = comments_pane(looped);
            pane.first().map(|row| row.trim().to_owned())
        };
        let mut nowhere = commented(None).await;
        let read = nowhere.app.update(Action::ToggleComments);
        assert!(read.is_none(), "nothing to read from: {read:?}");
        let unsupported = "This song's service keeps no comments";
        assert_eq!(said(&mut nowhere).as_deref(), Some(unsupported));
        // A file of the listener's own, though the service keeps comments.
        let mut local = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        play_on(&mut local, "local:/music/song.flac");
        let read = local.app.update(Action::ToggleComments);
        assert!(read.is_none(), "nothing to read from: {read:?}");
        assert_eq!(said(&mut local).as_deref(), Some(unsupported));

        let mut quiet = commented(Some(Vec::new())).await;
        quiet.press('W').await;
        let empty = "Nobody has commented on this song yet";
        assert_eq!(said(&mut quiet).as_deref(), Some(empty));

        let mut down = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        play_on(&mut down, "unreachable");
        down.press('W').await;
        let failed = "Could not load the comments. W twice asks again.";
        assert_eq!(said(&mut down).as_deref(), Some(failed));
        let mut cut = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        play_on(&mut cut, "unreadable");
        cut.press('W').await;
        assert_eq!(said(&mut cut).as_deref(), Some(failed));
        // Shut, the pane lets go of a song chosen from its page: W twice
        // is on the song playing.
        let mut chosen = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        let mut song = crate::domain::Track::sample("Down", "Singer", Duration::ZERO);
        song.id = crate::domain::TrackId::from("unreachable");
        chosen.app.comments.choose(song);
        chosen.press('W').await;
        let failed = "Could not load the comments";
        assert_eq!(said(&mut chosen).as_deref(), Some(failed));

        let mut asked = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        let read = asked.app.update(Action::ToggleComments);
        assert!(matches!(read, Some(Action::ReadComments(_))), "{read:?}");
        let loading = "Loading comments…";
        assert_eq!(said(&mut asked).as_deref(), Some(loading));

        let mut idle = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        idle.app.now_playing.track = None;
        idle.press('W').await;
        let nothing = "Play something to read what listeners say about it";
        assert_eq!(said(&mut idle).as_deref(), Some(nothing));

        // A station's songs change under one id.
        let mut radio = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        play_on(&mut radio, "station:http://radio.test/live");
        radio.press('W').await;
        assert_eq!(said(&mut radio).as_deref(), Some(nothing));
        assert!(comments_read(&radio).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn comments_that_could_not_be_read_are_asked_for_again_when_the_pane_opens_again() {
        let mut down = commented(Some(vec![vec![comment("Fan", "Hi")]])).await;
        play_on(&mut down, "unreachable");
        down.press('W').await;
        assert_eq!(comments_read(&down), ["comments on unreachable"]);
        // Not while it stays open: a service that is down would be asked in
        // a loop.
        down.started().await;
        key(&mut down, KeyCode::Char('j')).await;
        assert_eq!(comments_read(&down), ["comments on unreachable"]);
        down.press('W').await;
        down.press('W').await;
        assert_eq!(comments_read(&down), ["comments on unreachable"; 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn w_says_how_often_the_song_was_played_the_day_it_was_liked_and_which_playlists_hold_it()
    {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            duration: Duration::from_secs(240),
            ..Default::default()
        };
        let list = |id: &str, name: &str, owned: bool| music::Playlist {
            id: music::ItemId::provider(id),
            name: name.into(),
            owned,
            ..Default::default()
        };
        let mut liked = song("a");
        // Mar 20, 2021.
        liked.added_at = Some(1_616_247_907);
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(vec![liked]),
            all_tracks: Some(["a", "b", "c"].map(song).to_vec()),
            playlists: vec![
                list("road", "Road", true),
                list("rest", "Rest", true),
                list("gone", "Gone", true),
                list("other", "Someone's", false),
            ],
            tracks: [
                ("road".to_owned(), vec![song("b"), song("a")]),
                ("rest".to_owned(), vec![song("b")]),
                ("other".to_owned(), vec![song("a")]),
            ]
            .into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("YOURS"), "{drawn}");
        assert!(drawn.contains("Liked on Mar 20, 2021"), "{drawn}");
        assert!(drawn.contains("Road"), "{drawn}");
        assert!(drawn.contains("In your playlist "), "{drawn}");
        for not in ["Rest", "Gone", "Someone's", "Played"] {
            assert!(!drawn.contains(not), "{not} in {drawn}");
        }

        // Played twice over with the page open, and liked no more.
        let started = || {
            Action::Playback(crate::playback::PlaybackEvent::Started {
                id: None,
                bit_depth: None,
                sample_rate: 44_100,
                delivered: crate::domain::Quality::Lossless,
            })
        };
        looped.press_code(KeyCode::Enter).await;
        let drawn = screen(&mut looped);
        assert!(!drawn.contains("Played"), "not before it plays: {drawn}");
        looped.carry_out(started()).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Played once"), "{drawn}");
        assert!(drawn.contains("Just now"), "{drawn}");
        // A fresh engine starting it over, and then a second play of it.
        looped.carry_out(started()).await;
        looped.press_code(KeyCode::Enter).await;
        looped.carry_out(started()).await;
        looped.press('A').await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Played 2 times"), "{drawn}");
        assert!(!drawn.contains("Liked on"), "{drawn}");
        looped.press('A').await;
        let drawn = screen(&mut looped);
        let today = looped.app.favourites.tracks.since(&"a".into());
        let today = today.and_then(crate::library::Day::of).expect("just liked");
        assert!(
            today.year > 2021 && drawn.contains(&format!("Liked on {today}")),
            "{drawn}"
        );

        // Their list read again, as after an edit of one or where it came
        // after the page, has them asked anew.
        looped.app.song.holding.clear();
        assert!(!screen(&mut looped).contains("Road"));
        let listed = looped.app.playlists.clone();
        looped.carry_out(Action::PlaylistsLoaded(listed)).await;
        assert!(screen(&mut looped).contains("Road"));

        // Enter on the playlist opens it.
        key(&mut looped, KeyCode::Char('j')).await;
        looped.press_code(KeyCode::Enter).await;
        let opened = looped.app.open.as_ref().expect("a playlist");
        assert_eq!(opened.title, "Road");
        assert_eq!(looped.app.tracks.len(), 2);
        // A track taken out of it there: the page gone back to knows.
        for (_, song) in looped.app.songs() {
            song.holding = vec!["rest".to_owned()];
        }
        let edited = Action::PlaylistEdited {
            message: String::new(),
            uuid: "rest".into(),
            deleted: false,
            count_delta: -1,
        };
        looped.carry_out(edited).await;
        let held: Vec<_> = looped.app.songs().map(|(_, s)| s.holding.clone()).collect();
        assert_eq!(held, [["road"]]);
        looped.press_code(KeyCode::Esc).await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Road") && !drawn.contains("Rest"), "{drawn}");

        // One in no playlist has none of it until it is liked or played.
        looped.press_code(KeyCode::Esc).await;
        looped.press('j').await;
        looped.press('j').await;
        looped.press('w').await;
        assert!(!screen(&mut looped).contains("YOURS"));
        looped.press('A').await;
        assert!(screen(&mut looped).contains("YOURS"));
        looped.press('A').await;
        assert!(!screen(&mut looped).contains("YOURS"));
        looped.press_code(KeyCode::Enter).await;
        looped.carry_out(started()).await;
        let drawn = screen(&mut looped);
        assert!(
            drawn.contains("Song c") && drawn.contains("YOURS"),
            "{drawn}"
        );

        // Another service signed in to counts on, the plays here kept.
        let service = looped.app.session.as_ref().expect("signed in").slug();
        looped.app.update(Action::SwitchProvider);
        let plays = looped.app.plays.of(service, &"a".into());
        assert_eq!(plays.map(|(count, _)| count), Some(2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_liked_here_keeps_its_day_through_a_reading_that_does_not_list_it_yet() {
        let song = music::Track {
            id: Some("a".into()),
            name: "Song a".into(),
            playable: true,
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(vec![song]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('A').await;
        looped.carry_out(Action::LoadFavourites).await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Liked on"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn w_draws_how_loud_the_song_opened_is_along_its_length_once_that_is_read() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            duration: Duration::from_secs(240),
            ..Default::default()
        };
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["a", "b"].map(song).to_vec()),
            waveforms: [("a".to_owned(), vec![0.1, 1.])].into(),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("▃▃██"), "{drawn}");
        looped.press_code(KeyCode::Esc).await;
        looped.press('j').await;
        looped.press('w').await;
        let drawn = screen(&mut looped);
        assert!(drawn.contains("Song b") && !drawn.contains("██"), "{drawn}");
    }

    #[tokio::test(start_paused = true)]
    async fn w_shows_the_first_comments_on_the_song_opened_and_show_all_lists_them_in_the_pane() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: format!("Song {id}"),
            playable: true,
            duration: Duration::from_secs(240),
            ..Default::default()
        };
        let mut bridge = comment("Fan", "That bridge");
        bridge.at = Some(Duration::from_secs(83));
        let mut reply = comment("Other", "Agreed");
        reply.parent = Some(bridge.id.clone());
        let page = vec![
            comment("Singer", "Thanks"),
            bridge,
            reply,
            comment("Lurker", "Words"),
            comment("Fourth", "More"),
        ];
        let shelf = crate::catalogue::Shelf {
            saved_tracks: Some(Vec::new()),
            all_tracks: Some(["a", "b"].map(song).to_vec()),
            comments: Some(vec![page]),
            ..Default::default()
        };
        let mut looped = Looped::signed_in(shelf, Section::Tracks).await;
        // Another song plays.
        play_on(&mut looped, "song");
        looped.press('w').await;
        let drawn = screen(&mut looped);
        for said in ["COMMENTS", "Singer", "Fan at 1:23", "That bridge", "Lurker"] {
            assert!(drawn.contains(said), "{said}: {drawn}");
        }
        assert!(
            !drawn.contains("Fourth") && !drawn.contains("Agreed"),
            "{drawn}"
        );
        assert_eq!(comments_read(&looped), ["comments on a"]);
        // Past the moment, what opens them all: in the pane, on this
        // song, with the fourth.
        looped.press('j').await;
        looped.press('j').await;
        looped.press_code(KeyCode::Enter).await;
        let pane = comments_pane(&mut looped);
        assert!(pane.iter().any(|row| row == "Fourth"), "{pane:#?}");
        assert_eq!(comments_read(&looped), ["comments on a", "comments on a"]);
        // What plays going on changes nothing of it.
        let started = crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        };
        looped.carry_out(Action::Playback(started)).await;
        assert_eq!(comments_read(&looped).len(), 2);
        assert!(comments_pane(&mut looped).iter().any(|row| row == "Fourth"));
        // Shut and opened again, the pane is on the song playing, from
        // its first comment.
        key(&mut looped, KeyCode::Char('j')).await;
        assert_eq!(picked(&mut looped), ["Fan at 1:23"]);
        looped.press_code(KeyCode::Esc).await;
        looped.press('W').await;
        assert_eq!(comments_read(&looped)[2..], ["comments on song"]);
        assert_eq!(picked(&mut looped), ["Singer"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_are_read_once_a_song_and_again_for_the_next() {
        let page = vec![comment("Fan", "Hi"), comment("Other", "Yo")];
        let mut looped = commented(Some(vec![page])).await;
        looped.press('W').await;
        looped.press('W').await;
        looped.press('W').await;
        assert_eq!(comments_read(&looped), ["comments on song"]);
        // The same song started again, as the engine does on another
        // output, keeps what was read and where the cursor was.
        key(&mut looped, KeyCode::Char('j')).await;
        let started = crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        };
        looped.carry_out(Action::Playback(started.clone())).await;
        assert_eq!(comments_read(&looped), ["comments on song"]);
        assert_eq!(picked(&mut looped), ["Other"]);
        play_on(&mut looped, "next");
        looped.carry_out(Action::Playback(started.clone())).await;
        let read = comments_read(&looped);
        assert_eq!(read, ["comments on song", "comments on next"]);
        // Shut, the pane reads nothing until it opens again.
        looped.press_code(KeyCode::Esc).await;
        play_on(&mut looped, "last");
        looped.carry_out(Action::Playback(started)).await;
        assert_eq!(comments_read(&looped).len(), 2);
        looped.press('W').await;
        assert_eq!(comments_read(&looped)[2], "comments on last");
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_asked_for_the_last_song_is_not_taken_for_the_next() {
        let pages = vec![listeners(0..20), listeners(20..40), listeners(40..45)];
        let mut looped = commented(Some(pages)).await;
        // The first read of "song", asked again later; and its pages read
        // to the cursor's reach, the third one asked.
        let first = looped.app.update(Action::ToggleComments);
        let first = first.expect("a first read");
        looped.carry_out(first.clone()).await;
        let j = || KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        let more = (0..20).find_map(|_| looped.app.on_key(j()));
        let more = more.expect("the third page asked");
        // "next" starts and its two first pages come.
        play_on(&mut looped, "next");
        let started = crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        };
        looped.carry_out(Action::Playback(started)).await;
        looped.carry_out(more).await;
        looped.carry_out(first).await;
        assert_eq!(
            comments_read(&looped),
            ["comments on song", "comments on next"]
        );
        for _ in 0..44 {
            looped.app.on_key(j());
        }
        let pane = comments_pane(&mut looped);
        assert!(pane.contains(&"Listener 39".to_owned()), "{pane:#?}");
        assert!(!pane.contains(&"Listener 40".to_owned()), "{pane:#?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_of_a_song_moved_to_before_it_starts_open_at_the_first() {
        let mut looped = commented(Some(vec![listeners(0..5)])).await;
        looped.press('W').await;
        keys(&mut looped, &[KeyCode::Char('j'); 3]).await;
        assert_eq!(picked(&mut looped), ["Listener 3"]);
        // In the bar at once, and started once its stream opens: the key
        // asks for its comments in between.
        play_on(&mut looped, "next");
        key(&mut looped, KeyCode::Char('j')).await;
        looped.started().await;
        assert_eq!(picked(&mut looped), ["Listener 0"]);
        let read = comments_read(&looped);
        assert_eq!(read, ["comments on song", "comments on next"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_of_the_song_waiting_for_a_sign_in_are_read_once_signed_in_again() {
        let mut looped = commented(Some(vec![listeners(0..5)])).await;
        looped.press('W').await;
        looped.carry_out(Action::SessionExpired).await;
        // The next song waits in the bar, and the pane, over the sign-in
        // screen, has the keys. There is no service to say of it that it
        // keeps no comments, which the pane then held to for that song.
        play_on(&mut looped, "next");
        keys(&mut looped, &[KeyCode::Char('j'), KeyCode::Esc]).await;
        looped.sign_in_again().await;
        looped.started().await;
        looped.press('W').await;
        assert_eq!(comments_pane(&mut looped)[0], "Listener 0");
        let read = comments_read(&looped);
        assert_eq!(read, ["comments on song", "comments on next"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_on_its_way_for_the_last_song_is_dropped_when_a_key_asks_for_the_next_before_it_starts(
    ) {
        let pages = vec![listeners(0..20), listeners(20..40), listeners(40..45)];
        let mut looped = commented(Some(pages)).await;
        looped.press('W').await;
        let j = || KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        let more = (0..20).find_map(|_| looped.app.on_key(j()));
        let more = more.expect("the third page asked");
        play_on(&mut looped, "next");
        let first = looped.app.on_key(j()).expect("a first read");
        looped.carry_out(more).await;
        looped.carry_out(first).await;
        assert_eq!(comments_pane(&mut looped)[0], "Listener 0");
        assert_eq!(picked(&mut looped), ["Listener 0"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_comment_taller_than_the_pane_is_shown_from_its_first_line() {
        let long: Vec<String> = (1..=30).map(|n| format!("Line {n}")).collect();
        let page = vec![comment("Fan", "Hi"), comment("Talker", &long.join("\n"))];
        let mut looped = commented(Some(vec![page])).await;
        looped.press('W').await;
        key(&mut looped, KeyCode::Char('j')).await;
        key(&mut looped, KeyCode::Char('m')).await;
        assert_eq!(picked(&mut looped), ["Talker"]);
        let pane = comments_pane(&mut looped);
        assert_eq!(pane[..2], ["Talker", "Line 1"]);
        assert!(pane.contains(&"Line 19".to_owned()), "read in full");
        // What stands under a comment cut by the pane's foot stays unseen.
        let foot = format!("╰{}╯", "─".repeat(70));
        assert!(screen(&mut looped).contains(&foot), "{pane:#?}");
    }

    /// Thirty lines, "{word} 1" to "{word} 30". Read in full by itself in the
    /// pane, a comment saying them takes thirty-three rows with who wrote it,
    /// "Show less" and the blank under it: thirteen more than the pane has.
    fn thirty_lines(word: &str) -> String {
        let lines: Vec<String> = (1..=30).map(|n| format!("{word} {n}")).collect();
        lines.join("\n")
    }

    #[tokio::test(start_paused = true)]
    async fn j_reads_on_down_a_comment_taller_than_the_pane_before_it_goes_to_the_next() {
        let talker = comment("Talker", &thirty_lines("Line"));
        let page = vec![talker, comment("Poet", &thirty_lines("Verse"))];
        let mut looped = commented(Some(vec![page])).await;
        looped.press('W').await;
        // Both read in full, and the cursor back on the first.
        keys(&mut looped, &['j', 'm', 'k', 'm'].map(KeyCode::Char)).await;
        assert_eq!(comments_pane(&mut looped)[..2], ["Talker", "Line 1"]);
        for n in 1..=13 {
            key(&mut looped, KeyCode::Char('j')).await;
            assert_eq!(comments_pane(&mut looped)[0], format!("Line {n}"));
        }
        let end = ["Line 30", "Show less", ""];
        assert_eq!(comments_pane(&mut looped)[17..], end);
        key(&mut looped, KeyCode::Char('k')).await;
        assert_eq!(comments_pane(&mut looped)[0], "Line 12", "back up a row");
        key(&mut looped, KeyCode::Char('j')).await;
        assert_eq!(comments_pane(&mut looped)[17..], end);
        // Its end in sight, the next one, and back up to this one: each from
        // its first row.
        key(&mut looped, KeyCode::Char('j')).await;
        assert_eq!(comments_pane(&mut looped)[..2], ["Poet", "Verse 1"]);
        assert_eq!(picked(&mut looped), ["Poet"]);
        key(&mut looped, KeyCode::Char('k')).await;
        assert_eq!(comments_pane(&mut looped)[..2], ["Talker", "Line 1"]);
        assert_eq!(picked(&mut looped), ["Talker"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_comment_is_read_down_and_not_passed_over_by_keys_already_waiting() {
        let talker = comment("Talker", &thirty_lines("Line"));
        let page = vec![comment("Fan", "Hi"), talker, comment("Poet", "Verse")];
        let mut looped = commented(Some(vec![page])).await;
        looped.press('W').await;
        // The long one read in full, and the cursor back above it.
        keys(&mut looped, &['j', 'm', 'k'].map(KeyCode::Char)).await;
        looped.turns(pressed("jjj")).await;
        assert_eq!(comments_pane(&mut looped)[0], "Line 2");
    }

    #[tokio::test(start_paused = true)]
    async fn a_comment_read_down_is_cut_again_from_its_first_row() {
        let page = vec![comment("Talker", &thirty_lines("Line"))];
        let mut looped = commented(Some(vec![page])).await;
        looped.press('W').await;
        key(&mut looped, KeyCode::Char('m')).await;
        for _ in 0..5 {
            comments_pane(&mut looped);
            key(&mut looped, KeyCode::Char('j')).await;
        }
        assert_eq!(comments_pane(&mut looped)[0], "Line 5");
        key(&mut looped, KeyCode::Char('m')).await;
        let pane = comments_pane(&mut looped);
        assert_eq!(pane[..2], ["Talker", "Line 1"]);
        assert_eq!(pane[5..7], ["… Read more", ""]);
    }

    #[tokio::test(start_paused = true)]
    async fn h_on_a_reply_read_down_goes_to_the_first_row_of_the_comment_it_answers() {
        let asked = answered("Talker", &thirty_lines("Line"), 1, "thread");
        let reply = comment("Fan", &thirty_lines("Verse"));
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![asked]]),
            replies: [("thread".to_owned(), vec![vec![reply]])].into(),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        // The reply shown, and both read in full.
        keys(&mut looped, &['l', 'm', 'j', 'm'].map(KeyCode::Char)).await;
        for _ in 0..5 {
            comments_pane(&mut looped);
            key(&mut looped, KeyCode::Char('j')).await;
        }
        assert_eq!(comments_pane(&mut looped)[0], "    Verse 5");
        key(&mut looped, KeyCode::Char('h')).await;
        assert_eq!(comments_pane(&mut looped)[..2], ["Talker", "Line 1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_comment_longer_than_four_rows_is_cut_there_until_m_reads_the_rest() {
        let long = comment("Poet", "one\ntwo\nthree\nfour\nfive\nsix");
        let fits = comment("Fan", "one\ntwo\nthree\nfour");
        let mut looped = commented(Some(vec![vec![long, fits]])).await;
        looped.press('W').await;
        let fan = ["Fan", "one", "two", "three", "four", ""];
        let cut = ["Poet", "one", "two", "three", "four", "… Read more", ""];
        let folded = [cut.as_slice(), &fan].concat();
        assert_eq!(comments_pane(&mut looped)[..folded.len()], folded);

        key(&mut looped, KeyCode::Char('m')).await;
        let all = [
            "Poet",
            "one",
            "two",
            "three",
            "four",
            "five",
            "six",
            "Show less",
            "",
        ];
        let whole = [all.as_slice(), &fan].concat();
        assert_eq!(comments_pane(&mut looped)[..whole.len()], whole);
        key(&mut looped, KeyCode::Char('m')).await;
        assert_eq!(comments_pane(&mut looped)[..folded.len()], folded);

        // One that fits has nothing more to read.
        key(&mut looped, KeyCode::Char('j')).await;
        assert_eq!(picked(&mut looped), ["Fan"]);
        key(&mut looped, KeyCode::Char('m')).await;
        assert_eq!(comments_pane(&mut looped)[..folded.len()], folded);
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_that_wraps_past_four_rows_is_cut_as_one_written_on_as_many() {
        let said = "word ".repeat(80);
        let page = vec![comment("Rambler", said.trim_end()), comment("Fan", "Hi")];
        let mut looped = commented(Some(vec![page])).await;
        looped.press('W').await;
        let pane = comments_pane(&mut looped);
        assert!(pane[1..5].iter().all(|row| row.starts_with("word word")));
        assert_eq!(pane[5..8], ["… Read more", "", "Fan"], "{pane:#?}");
        key(&mut looped, KeyCode::Char('m')).await;
        let pane = comments_pane(&mut looped);
        assert!(pane[5].starts_with("word word"), "{pane:#?}");
        assert!(pane.contains(&"Show less".to_owned()), "{pane:#?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_reply_is_cut_as_a_comment_is_and_a_new_song_folds_everything_again() {
        let reply = comment("Fan", "one\ntwo\nthree\nfour\nfive");
        let shelf = crate::catalogue::Shelf {
            comments: Some(vec![vec![answered("Singer", "Hello", 1, "under-singer")]]),
            replies: [("under-singer".to_owned(), vec![vec![reply]])].into(),
            ..Default::default()
        };
        let mut looped = playing_song(shelf).await;
        looped.press('W').await;
        looped.press('l').await;
        key(&mut looped, KeyCode::Char('j')).await;
        assert_eq!(picked(&mut looped), ["    Fan"]);
        let pane = comments_pane(&mut looped);
        assert_eq!(pane[6..8], ["    four", "    … Read more"], "{pane:#?}");
        key(&mut looped, KeyCode::Char('m')).await;
        let pane = comments_pane(&mut looped);
        assert_eq!(pane[6..9], ["    four", "    five", "    Show less"]);

        // Another song, then this one again: read afresh, and folded.
        let started = crate::playback::PlaybackEvent::Started {
            id: None,
            bit_depth: None,
            sample_rate: 44_100,
            delivered: crate::domain::Quality::Lossless,
        };
        for song in ["other", "song"] {
            play_on(&mut looped, song);
            looped.carry_out(Action::Playback(started.clone())).await;
        }
        looped.press('l').await;
        let pane = comments_pane(&mut looped);
        assert_eq!(pane[6..8], ["    four", "    … Read more"], "{pane:#?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_comments_and_the_lyrics_take_turns_over_the_main_pane() {
        let page = vec![comment("Fan", "Hi"), comment("Other", "Yo")];
        let mut looped = commented(Some(vec![page])).await;
        // Their search is left undone: the lyrics sources are on the network.
        looped.app.update(Action::ToggleLyrics);
        looped.press('W').await;
        assert_eq!(comments_pane(&mut looped)[0], "Fan");
        // The lyrics shut, j moves through the comments, not the words.
        key(&mut looped, KeyCode::Char('j')).await;
        assert_eq!(picked(&mut looped), ["Other"]);
        looped.press('W').await;
        assert!(
            !screen(&mut looped).contains("Song — Singer"),
            "the lyrics closed"
        );
        looped.press('W').await;
        looped.app.update(Action::ToggleLyrics);
        let screen_now = screen(&mut looped);
        assert!(screen_now.contains("Song — Singer"), "{screen_now}");
        assert!(comments_pane(&mut looped).is_empty(), "{screen_now}");
    }
}
