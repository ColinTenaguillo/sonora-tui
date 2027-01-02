pub mod ahead;
pub mod aimarks;
pub mod artistpick;
pub mod artistview;
pub mod artwork;
pub mod carousel;
pub mod channelpick;
pub mod commentsview;
pub mod compacthead;
pub mod cursor;
mod draw;
pub mod drmview;
pub mod folderedit;
pub mod folderpick;
pub mod fuzzy;
#[cfg(test)]
pub mod geometry;
pub mod grid;
pub mod help;
pub mod home;
pub mod icons;
pub mod inputbox;
pub mod keymap;
pub mod layout;
pub mod librarypick;
pub mod listbox;
pub mod loadingview;
pub mod lyricsview;
pub mod mediakeys;
#[cfg(target_os = "linux")]
mod mediakeys_linux;
#[cfg(target_os = "macos")]
pub mod mediakeys_macos;
pub mod mouse;
pub mod queueview;
pub mod releaseview;
mod run;
pub mod screen;
pub mod zenview;

/// Register with the desktop's media keys, where the platform has them.
///
/// Public so the integration test can drive it the way a desktop does:
/// registering on the bus is the whole feature, and calling the handlers
/// directly would prove nothing about that.
pub fn spawn_media_keys(
    actions: tokio::sync::mpsc::UnboundedSender<Action>,
    state: mediakeys::StateReceiver,
) {
    #[cfg(target_os = "linux")]
    mediakeys_linux::spawn(actions, state);
    #[cfg(target_os = "macos")]
    mediakeys_macos::spawn(actions, state);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (actions, state);
    }
}
pub mod form;
pub mod login;
pub mod nowplaying;
pub mod playlistedit;
pub mod scrollbar;
pub mod searchview;
pub mod sessionview;
pub mod settings;
pub mod sharing;
pub mod sidebar;
pub mod signin_window;
pub mod skips;
pub mod smartedit;
pub mod songview;
pub mod songwave;
pub mod songwords;
pub mod theme;
pub mod tracklist;
pub mod waiting;

use std::time::Duration;

use crossterm::event::{Event, EventStream, KeyCode, KeyEvent};
use futures::StreamExt as _;
use ratatui::widgets::Paragraph;

use crate::domain::sorting::{CardColumn, CardList, Order, SortKey, Sorting};

pub use draw::draw;
pub use run::{close_runtime, let_output_go, run, Exit, LAST_WAIT};

/// Everything that can change the app's state. Components emit these; only the
/// loop applies them.
#[derive(Debug, Clone)]
pub enum Action {
    Quit,
    Tick,
    /// Read the page of the card the cursor rested on, for its opening.
    ReadAhead(crate::catalogue::Peek),
    /// A read ahead ended, so the page that waited is read next.
    ReadAheadDone,
    Key(KeyEvent),
    /// The left button pressed on this cell.
    Click(ratatui::layout::Position),
    Error(String),
    /// A terminal attached to the tmux session the app runs in. It holds
    /// none of the covers sent before it came, so they are sent again.
    TerminalAttached,
    /// The terminal has another size, which the next frame is laid out for.
    Resized,
    /// What the service wants on the way in: a code to confirm in the
    /// browser, a link to authorise at, cookies pasted, an account picked.
    /// Stamped with the sign-in that asks, as one left can still have a
    /// prompt on its way.
    LoginPrompt {
        sign_in: RequestId,
        prompt: music::SignInPrompt,
    },
    /// Why the sign-in `sign_in` did not go through. Not an `Error`: one
    /// from anywhere else leaves the sign-in under way alone.
    SignInFailed {
        sign_in: RequestId,
        message: String,
    },
    /// What the user typed or picked for the prompt up: the cookies, or
    /// the id of the account.
    Answer(String),
    /// Open the service's own sign-in page in a window, which answers the
    /// cookie prompt itself: what the prompt does first, and Enter on an
    /// empty paste box after.
    OpenSignInWindow,
    /// Open a sign-in page in the browser, for a service that leaves it to
    /// the app rather than opening it itself.
    OpenInBrowser(String),
    /// Show a file in the system's file manager.
    ShowInFolder(std::path::PathBuf),
    /// The window closed without cookies, or could not open, for the reason
    /// it then names: the box to paste a `Cookie` header copied out of the
    /// devtools instead.
    PasteCookies(Option<String>),
    /// Use the service without an account, where it allows that.
    BeginGuest,
    /// A session is in hand, fresh or resumed: start its engine and
    /// fetch what every signed-in screen needs.
    SessionReady,
    /// The password typed for the Subsonic or Jellyfin server the config
    /// names.
    Connect(login::Secret),
    /// The sign-in kept gave no session: a server's password is asked for
    /// instead, and any other service waits for Enter to sign in anew.
    AskPassword,
    /// Tab on the sign-in screen: the next service in the list, as the
    /// Settings row would pick it, without going through Settings -- which
    /// a screen stuck on "retry or quit" could not reach.
    NextService,
    /// Esc on the sign-in screen: the sign-in under way is dropped and
    /// the screen goes back to its start. Esc is a step back everywhere
    /// else in the app; quitting from it was the one place it was not.
    CancelLogin,
    /// A setting typed on the sign-in screen, to check and write to the
    /// config: the local folder, or a server and its user.
    Typed(login::Field, String),
    /// A playlist edit the user confirmed in its prompt: the loop sends
    /// it to the service.
    Edit(playlistedit::Edit),
    /// A write to the folders playlists are filed in.
    EditFolders(folderedit::FolderEdit),
    /// What the service took of a write to the folders: the changes, in
    /// the order made, and what to say, none when it failed part way.
    FoldersEdited {
        from: std::sync::Arc<crate::catalogue::Session>,
        changes: Vec<crate::library::outline::Change>,
        said: Option<String>,
    },
    /// The rows `x` took out of the playlist `uuid`, a track there twice
    /// named twice, for the service to hear of: their word has left the
    /// status line, and `u` no longer puts them back.
    RemoveFromPlaylist {
        uuid: String,
        rows: Vec<crate::domain::TrackId>,
    },
    /// The service kept the track `x` asked to take out of `uuid`, and
    /// said why. Named apart from any other error so that playlist alone
    /// takes `x` again.
    RemovalRefused {
        uuid: String,
        why: String,
    },
    /// What was typed into a text setting's box, on Enter.
    SettingTyped(settings::Setting, String),
    /// Ask whether a Sessions server answers at the address typed for one.
    CheckSessionServer(String),
    /// Whether one does, at that address as it was typed.
    SessionServerChecked(String, bool),
    /// A setting changed, by key or by box, for whatever reads it live:
    /// the scrobblers link again, the Discord presence restarts, a folder
    /// of files is read again, the colours change.
    SettingChanged(settings::Setting),
    /// Ask the system for its outputs, off the loop: opening the settings
    /// page does, so a device plugged in since is there.
    ListOutputs,
    /// The outputs the system offers, for the Output row.
    OutputsListed(Vec<settings::Output>),
    /// Put the playlist in the order `wanted`, from the order `seen` the
    /// service last confirmed: the loop sends it.
    ReorderPlaylist {
        uuid: String,
        seen: Vec<String>,
        wanted: Vec<String>,
    },
    /// The service took the order `wanted`, or refused it and said why.
    PlaylistReordered {
        uuid: String,
        wanted: Vec<String>,
        refused: Option<String>,
    },
    /// The libraries the server of the service `slug` offers, whether it
    /// reads several together, and those its account reads, for the
    /// Library row.
    LibrariesListed {
        slug: &'static str,
        offered: Vec<music::Library>,
        several: bool,
        in_use: Vec<music::Library>,
    },
    /// Keep the libraries the Library list picked, none for the whole
    /// server: the loop has the provider that stores them.
    UseLibrary(Vec<music::Library>),
    /// The channels the sign-in of the service opened can act as, for the
    /// YouTube channel row: none on any other service.
    ChannelsListed(Vec<music::Identity>),
    /// Act as the channel of this id from now on: the loop has the provider
    /// that stores it.
    UseChannel(String),
    /// The account now reads another library, or acts as another channel:
    /// the session is opened again from the sign-in kept, so everything is
    /// read afresh.
    ReloadSession,
    /// Play on the output the Output row names: opened off the loop first,
    /// since a device can take seconds to answer.
    UseOutput,
    /// The output that opened, or why it did not.
    OutputOpened(Result<settings::Output, String>),
    /// Ask the service for a link to `target`, which `title` names; or,
    /// with the artist it is by in `anywhere`, sono.rs for one that opens
    /// on any service.
    Share {
        target: crate::domain::Target,
        title: String,
        anywhere: Option<String>,
        request: RequestId,
    },
    /// The link, under the title it was asked for by, or why there is none.
    /// Named by its request: a server may take a while to make one, and an
    /// answer for an earlier `y` than the last is dropped.
    Shared {
        request: RequestId,
        link: Result<(String, String), String>,
    },
    /// Write the playlist `uuid`, which `title` names, to `path`.
    ExportPlaylist {
        uuid: String,
        title: String,
        path: std::path::PathBuf,
    },
    /// The playlist `title` is in the file at `path`.
    PlaylistExported {
        title: String,
        path: std::path::PathBuf,
    },
    /// The file of the track `id` deleted from the disk, after a yes.
    DeleteFile {
        id: crate::domain::TrackId,
        title: String,
    },
    /// The disk took the deletion: the track leaves every list held.
    FileDeleted {
        id: crate::domain::TrackId,
        title: String,
    },
    /// What the file of the track `id` says, read for `T`.
    ReadTags {
        request: RequestId,
        id: crate::domain::TrackId,
        title: String,
    },
    /// The rules the playlist `uuid` is filled from, read for `g`.
    ReadRules {
        request: RequestId,
        uuid: String,
        title: String,
    },
    /// The playlist as the session `from` reads it, for the rules' editor
    /// to open on.
    RulesRead {
        request: RequestId,
        from: std::sync::Arc<crate::catalogue::Session>,
        playlist: Box<music::SmartPlaylist>,
    },
    /// The answer to the save `request` of the rules' editor or of the tag
    /// form, which stays up for it: taken, or why it was `refused`. None
    /// too from a session the service no longer takes, as the sign-in
    /// screen needs the keys.
    SaveAnswered {
        request: RequestId,
        refused: Option<String>,
    },
    /// The file's tags, for the form to open on.
    TagsRead {
        request: RequestId,
        id: crate::domain::TrackId,
        title: String,
        tags: Box<music::TrackTags>,
    },
    /// `tags` written into the file of the track `id`, after Enter on the
    /// form. A `new_year`, not the one it opened on, goes into the album's
    /// other files too.
    WriteTags {
        request: RequestId,
        id: crate::domain::TrackId,
        title: String,
        tags: Box<music::TrackTags>,
        new_year: bool,
    },
    /// The file took them and the folder was read again: `session` lists
    /// it as it is now, and `track` is the track as its file now reads.
    /// `albums` are the open albums that list it, by their id, with what
    /// each now says of itself.
    TagsWritten {
        session: std::sync::Arc<crate::catalogue::Session>,
        track: Box<crate::domain::Track>,
        albums: Vec<(String, crate::library::AboutAlbum)>,
    },
    /// The service took an edit. The playlists are reloaded alongside;
    /// an open playlist that was edited is reloaded, a deleted one closed.
    PlaylistEdited {
        message: String,
        uuid: String,
        deleted: bool,
        /// What the edit did to the playlist's track count: a track in or
        /// out is applied here rather than by fetching every playlist
        /// again, which was the slow part.
        count_delta: i32,
    },
    /// The cover the playlist `uuid` shows now, after one was `given` to
    /// it or taken off.
    PlaylistCovered {
        uuid: String,
        cover: Option<String>,
        given: bool,
    },
    /// Giving the playlist of this id a picture failed, perhaps after the
    /// picture reached the service.
    CoverReplaceFailed(String),
    /// Signed in, or a stored session resumed.
    SessionOpened(std::sync::Arc<crate::catalogue::Session>),
    BeginLogin,
    /// The service no longer takes the session in hand. A request says so
    /// inside `FromSession`, as the session it was sent on may be over.
    SessionExpired,
    /// The same, told by what a key asked for and nothing asks for again
    /// once a session is open: a like, an edit, a link to copy.
    AskRefused,
    /// Open the session in hand again from the sign-in its provider keeps,
    /// once `pause` has gone by. A failure that says nothing of that sign-in
    /// is waited out for `patience`.
    ReopenSession {
        pause: std::time::Duration,
        patience: std::time::Duration,
    },
    /// The session opened again, or why the sign-in kept gives none.
    SessionReopened(crate::catalogue::Result<std::sync::Arc<crate::catalogue::Session>>),
    /// `answer`, which counts only while `from` is the session in hand: a
    /// request ends when its service answers, and by then the listener may
    /// be signed in elsewhere. What it changed counts too once its folders
    /// were read again into another, for tags: see `App::takes`.
    FromSession {
        from: std::sync::Arc<crate::catalogue::Session>,
        answer: Box<Action>,
    },
    /// `answer`, which counts only while `sign_in` is the one under way: one
    /// cancelled, or left with Tab for another service, can have had its
    /// session, its ask for a password or its window's cookies on the way.
    FromSignIn {
        sign_in: RequestId,
        answer: Box<Action>,
    },
    SidebarNext,
    SidebarPrevious,
    TrackNext,
    TrackPrevious,
    ActivateSelection,
    /// The opened view closed for good: what it shows was deleted.
    CloseCollection,
    /// One step back through the views and sections the user has been in,
    /// and one step forward again.
    GoBack,
    GoForward,
    /// Straight to one nav entry, by its number.
    GoToSection(sidebar::Section),
    /// Put the selected track next, ahead of the rest of the queue.
    QueueTrackNext,
    /// Put it at the end of what the user has asked for.
    QueueTrackLast,
    /// `e` or `E` on an album or a playlist: the loop fetches its tracks
    /// to queue them, `next` or after the rest.
    QueueCollection {
        request: RequestId,
        target: Queueable,
        title: String,
        next: bool,
    },
    /// The tracks `request` fetched to queue, or why there are none.
    CollectionQueued {
        request: RequestId,
        tracks: Result<Vec<crate::domain::Track>, String>,
    },
    /// `z` in the folder `name`: the loop reads each of `playlists`, every
    /// one inside it however deep, to play their tracks shuffled.
    ShuffleFolder {
        request: RequestId,
        name: String,
        playlists: Vec<String>,
    },
    /// The tracks of the playlists `request` read, those that could be, or
    /// why none could.
    FolderGathered {
        request: RequestId,
        name: String,
        tracks: Result<Vec<crate::domain::Track>, String>,
    },
    /// Take the queued tracks at these rows out of the queue.
    RemoveQueued(Vec<usize>),
    /// The highlighted row of the queue, or those picked, a step later
    /// or earlier among what is still to come.
    MoveQueued {
        later: bool,
    },
    /// Put back what was taken out of the queue while the word of it is up.
    PutBackQueued,
    /// Play the queued track at this position, skipping what is between.
    JumpInQueue(usize),
    /// Another app of the service put what is to come in this order: read
    /// the tracks it added.
    TakeQueue {
        request: RequestId,
        upcoming: Vec<music::connect::QueuedTrack>,
    },
    /// They are read: what is to come, as that app wants it.
    QueueTaken {
        request: RequestId,
        upcoming: Vec<crate::playback::Wanted>,
    },
    /// Another app of the service started a track of its own choice, which
    /// plays already: read it, and the album or playlist it is played from.
    TakeOver {
        request: RequestId,
        state: std::sync::Arc<music::connect::Snapshot>,
    },
    /// They are read, or could not be.
    TakenOver {
        request: RequestId,
        started: Option<sharing::Started>,
        state: std::sync::Arc<music::connect::Snapshot>,
    },
    /// Open the album of the selected track.
    OpenTrackAlbum,
    /// Open the selected track's own page.
    OpenSong,
    /// Open the page of the credit under the cursor on a song's page.
    OpenCredit,
    /// Open the playlist under the cursor on a song's page.
    OpenHolding,
    /// Open the artist of the selected track or album card, or ask which.
    OpenArtist,
    /// The radio built around the track that is playing.
    PlayTrackRadio,
    /// The radio of the album, playlist or artist under the selection.
    PlayCollectionRadio,
    /// The selected track's album or artist, when the row in hand names
    /// both and carries the id of neither -- a card from the home page.
    /// Fetch the track, which does carry them, then open what it names.
    FetchTrackAlbum(crate::domain::TrackId),
    FetchTrackArtist(crate::domain::TrackId),
    /// What the view waiting on `request` asked for could not be had: the
    /// fetch failed, or the track it looked up names nothing to open.
    /// Said, and that wait ends; an error with no request ended whichever
    /// wait was up when it landed.
    OpenFailed {
        request: RequestId,
        message: String,
    },
    /// The artists the track a wait looked up is credited to, when there
    /// are several: which one to open is asked, not guessed.
    ArtistsCredited {
        request: RequestId,
        artists: Vec<crate::domain::Credit>,
    },
    /// Open a collection the loop has already resolved: what the fetch
    /// above found. `title` is what the view is headed with, and the rest
    /// is its banner until the reply fills it in.
    OpenTarget {
        request: RequestId,
        target: Collection,
        title: String,
        subtitle: String,
        cover: Option<String>,
    },
    /// The queue is nearly out and autoplay is on: fetch the radio that
    /// follows `seed`, the last track queued.
    Autoplay {
        seed: crate::domain::TrackId,
    },
    /// The radio of `seed` came back: append it, and start it if the queue
    /// ran dry while waiting.
    QueueRadio {
        seed: crate::domain::TrackId,
        tracks: Vec<crate::domain::Track>,
    },
    /// Nothing came back for this seed, so it is not asked about again until
    /// another song starts or the queue runs out.
    AutoplayFailed(crate::domain::TrackId),
    /// Smart shuffle's songs reach too short a way ahead: ask the service
    /// for more to mix in.
    Recommend(crate::playback::Draw),
    /// They came back, with where the next are drawn from, or did not:
    /// `round` is the ask's.
    Recommended {
        round: u64,
        found: Option<(Vec<crate::domain::Track>, Option<logic::smart::Source>)>,
    },
    /// Ask the service which of these songs, coming up in the queue, are
    /// made by AI.
    AskAiMarks(Vec<crate::domain::Track>),
    /// What the account `from` said of the songs asked about: the ones it
    /// marks as made by AI, or why it could not say.
    AiMarked {
        from: std::sync::Arc<crate::catalogue::Session>,
        read: Result<Vec<crate::domain::TrackId>, String>,
    },
    /// Turn autoplay on or off and save it, from the queue view.
    ToggleAutoplay,
    /// Put the queue back as the album or the playlist it was started from
    /// has it.
    ResetQueue,
    /// Half a screen down or up, as vim's ctrl-d and ctrl-u: the same
    /// step `j` or `k` takes, repeated for half of what is drawn.
    HalfPage {
        down: bool,
    },
    /// Favourite what is under the cursor, or take it out again: the
    /// artist whose page is open, the album, playlist, mix or artist card
    /// selected, or the collection whose view is up.
    ToggleFollow,
    /// The account says so now: mark it, and say it.
    FollowChanged {
        what: Favourable,
        name: String,
        following: bool,
    },
    /// `!`: pin what is under the cursor to the top of the library, or
    /// take its pin off.
    SetPinned(Pinning),
    /// What the account pinned, read off the session `from`.
    PinsLoaded {
        from: std::sync::Arc<crate::catalogue::Session>,
        read: PinsRead,
    },
    /// `!` before the pins came in: read them, as the one reading at
    /// sign-in may have failed.
    LoadPins,
    /// How the service took a change of pin, and the pins it lists after
    /// where it said it made it; none where they were not read again.
    Pinned {
        from: std::sync::Arc<crate::catalogue::Session>,
        pinning: Pinning,
        answer: Result<music::PinOutcome, String>,
        read: Option<PinsRead>,
    },
    /// The playlist a station is, learnt as it opens: what `F` saves there.
    RadioNamed {
        seed: crate::domain::TrackId,
        playlist: String,
    },
    /// The ids of everything favourited, from the startup fetch.
    FavouriteIdsLoaded(crate::library::FavouriteIds),
    /// The Tracks section, from the startup fetch, and which tracks are
    /// favourites: apart, as the section is not always the favourites.
    /// None when the service could not say which.
    TracksLoaded {
        tracks: Vec<crate::domain::Track>,
        favourites: Option<Vec<crate::catalogue::Loved>>,
        /// The reading's place among the readings: see `Session::ask`.
        asked: u64,
    },
    /// The contents of a playlist or album the user opened. Kept apart from
    /// the favourites so a slow startup fetch landing afterwards cannot
    /// overwrite what the user is looking at — they are two different lists
    /// that happened to share an action.
    CollectionLoaded {
        /// The request this answers. A reply for a view the user has since
        /// left is dropped rather than shown under the wrong heading.
        request: RequestId,
        tracks: Vec<crate::domain::Track>,
    },
    PlaylistsLoaded(Vec<crate::library::Playlist>),
    /// The folders the playlists are filed in, as the service lists them.
    OutlineLoaded {
        from: std::sync::Arc<crate::catalogue::Session>,
        outline: Vec<crate::library::Filed>,
    },
    AlbumsLoaded(Vec<crate::library::Album>),
    ArtistsLoaded(Vec<crate::library::Artist>),
    /// Boxed for the same reason a home page is: it is rows of cards.
    ExploreLoaded(Box<crate::browse::Home>),
    /// The page of the editors' picks the session `from` read, or why it
    /// could not.
    PicksLoaded {
        from: std::sync::Arc<crate::catalogue::Session>,
        read: Result<Box<crate::browse::Home>, String>,
    },
    /// Fetch the internet radio stations the server keeps.
    LoadStations,
    /// The stations the session `from` keeps.
    StationsLoaded {
        from: std::sync::Arc<crate::catalogue::Session>,
        stations: Vec<music::RadioStation>,
    },
    EditStation(StationEdit),
    /// The stations as the session `from` keeps them after an edit, and
    /// what the edit did.
    StationEdited {
        from: std::sync::Arc<crate::catalogue::Session>,
        said: String,
        stations: Vec<music::RadioStation>,
    },
    /// Read what `of`, or every artist followed, brought out in the last
    /// `months`, as the reading numbered `asked`.
    LoadReleases {
        months: i64,
        of: Option<Vec<crate::library::Artist>>,
        asked: u64,
    },
    /// What the session `from` heard of the artists' releases `months`
    /// back from `today`, for the reading numbered `asked`, or why it
    /// could not.
    ReleasesLoaded {
        from: std::sync::Arc<crate::catalogue::Session>,
        asked: u64,
        months: i64,
        today: jiff::civil::Date,
        read: Result<Vec<crate::library::Heard>, String>,
    },
    /// A genre, mood or decade page, opened from Explore.
    PageLoaded {
        request: RequestId,
        title: String,
        home: Box<crate::browse::Home>,
    },
    /// An account's page, as `@` asked for it.
    AccountLoaded {
        request: RequestId,
        page: Box<crate::library::AccountPage>,
    },
    /// The service's answer to the follow of the account `id`, or to the
    /// end of it: why it took neither, where it did not. `artist` is the
    /// artist that account also is.
    AccountFollowed {
        id: String,
        name: String,
        artist: Option<String>,
        followed: bool,
        refused: Option<String>,
    },
    /// An artist's page. Boxed: three sections of items.
    ArtistLoaded {
        request: RequestId,
        page: Box<crate::library::ArtistPage>,
    },
    /// Read the next page of the singles of the artist whose page
    /// `request` opened.
    ReadSingles {
        request: RequestId,
        feed: crate::catalogue::ReleaseFeed,
    },
    /// Read the next page of the accounts around one, for the list of
    /// them `request` opened.
    ReadPeople {
        request: RequestId,
        feed: crate::catalogue::PeopleFeed,
    },
    /// A page of those accounts, and the listing where more may follow:
    /// none after the last, or after a page that failed.
    PeopleRead {
        request: RequestId,
        cards: Vec<carousel::Card>,
        more: Option<crate::catalogue::PeopleFeed>,
    },
    /// The albums, EPs and singles of that artist with the page read
    /// among them.
    SinglesRead {
        request: RequestId,
        records: crate::catalogue::Discography,
    },
    /// What the service lists under the songs of the album whose page
    /// `request` opened.
    AlbumRailRead {
        request: RequestId,
        rail: crate::library::AlbumRail,
    },
    /// The artists similar to the one whose page `request` opened.
    SimilarArtistsRead {
        request: RequestId,
        artists: Vec<crate::library::Artist>,
    },
    /// A song's own page.
    SongLoaded {
        request: RequestId,
        page: Box<crate::library::SongPage>,
    },
    /// Read what stays out of the page of `seed`, which is on screen
    /// already: the songs it offers after it, and what listeners made of
    /// it.
    ReadListening {
        request: RequestId,
        seed: crate::domain::TrackId,
    },
    /// Those songs, for the page that asked.
    SongsLike {
        request: RequestId,
        tracks: Vec<crate::domain::Track>,
    },
    /// What listeners made of the song, for the page that asked.
    SongAudience {
        request: RequestId,
        audience: Box<crate::library::Audience>,
    },
    /// How loud the song is along its length, for the page that asked.
    SongWaveform {
        request: RequestId,
        wave: Box<crate::catalogue::Waveform>,
    },
    /// The first comments on the song, for the page that asked.
    SongComments {
        request: RequestId,
        comments: Vec<music::Comment>,
    },
    /// Which of the account's own playlists hold the song, for the page
    /// that asked.
    SongHeld {
        request: RequestId,
        holding: Vec<String>,
    },
    ArtistLeft,
    ArtistRight,
    /// Fetch the Explore page. Its own request, since nothing else needs it.
    LoadExplore,
    /// Fetch the page of the editors' picks.
    LoadPicks,
    /// Fetch again all that signing in fetches: the library's lists, the
    /// hearts, the pins and the home page.
    LoadFavourites,
    /// Fetch the one list of the library that this section shows.
    LoadList(sidebar::Section),
    /// Fetch again the list this section shows, with the hearts and the
    /// pins its cards are marked with, which may have changed as well.
    Refresh(sidebar::Section),
    /// What this section shows could not be read, and why.
    LoadFailed {
        section: sidebar::Section,
        why: String,
    },
    /// The home page's rows. Boxed: it is by far the largest payload an
    /// Action carries, and every other variant would otherwise grow to
    /// match it.
    HomeLoaded(Box<crate::browse::Home>),
    /// A page of what the service says the account played, on any device:
    /// its newest, or an `older` one that goes after those held, with the
    /// cursor of the page after it where there is one.
    PlaysLoaded {
        older: bool,
        plays: Vec<crate::domain::Track>,
        next: Option<String>,
    },
    /// A page of what the account played could not be read: an `older`
    /// one, which a key asked for, or the newest.
    PlaysFailed {
        older: bool,
        why: String,
    },
    /// Read a page of what the account played: the newest, or the one a
    /// cursor points at.
    LoadPlays(Option<String>),
    /// A song read again for what signs in to its server in its cover, which
    /// the covers put aside lack.
    CoverSigned(Box<crate::domain::Track>),
    /// The playlists the service fills from rules, as cards, for the home
    /// page's row of stations.
    SmartLoaded(Vec<crate::domain::Card>),
    CarouselNext,
    CarouselPrevious,
    RowNext,
    RowPrevious,
    LoadHome,
    /// Open the search box.
    BeginSearch,
    /// Run the query that has been typed.
    RunSearch(String),
    /// What a query returned. Carries the query, so a reply for one the user
    /// has since retyped is dropped rather than shown under the new text.
    SearchLoaded(Box<crate::search::Results>),
    /// What a query has found so far, the kinds that landed ahead of the
    /// rest: shown while the search is still out.
    SearchPreview(Box<crate::search::Results>),
    /// The search for `query` failed: it is no longer waited for.
    SearchFailed {
        query: String,
        message: String,
    },
    /// One of those three, from the service of `from`: dropped where another
    /// is signed in to by now, as the same words may have been typed there.
    SearchAnswered {
        from: std::sync::Arc<crate::catalogue::Session>,
        answer: Box<Action>,
    },
    /// Leave search and go back to what was showing.
    CloseSearch,
    /// Move to the next tab of the search results.
    NextSearchTab,
    SearchLeft,
    SearchRight,
    /// Add the selected track to the favourites, or take it out if it is
    /// already one.
    ToggleFavourite,
    /// Open the whole of the home row the selection is in.
    SeeAll,
    /// Skip forward or back in the queue.
    QueueNext,
    QueuePrevious,
    /// Play whatever the queue says comes next, or nothing if it is done.
    PlayQueued,
    /// Let go of the radio station playing, which stays in the bar for play
    /// to tune in to it again.
    HoldQueued,
    /// The output level changed in Settings. Applied in the loop, which is
    /// what holds the channel to the player.
    SetVolume(f32),
    /// Fetch the track that plays next, ahead of time.
    Preload(crate::domain::TrackId),
    /// Take back the track lined up behind the one playing: what follows
    /// it changed.
    Unline,
    /// The audio output went away, or another was opened: start the
    /// engine again, on the same track and position.
    RestartEngine,
    /// A setting the engine takes as it plays changed: hand it over.
    Retune(settings::Setting),
    /// The engine asked for the track playing again, where it was.
    ReloadTrack,
    /// The sleep timer's next step: 15, 30, 45, 60 minutes, the end of the
    /// track, off.
    CycleSleep,
    /// Leave the service for the one the Settings row names, and sign in
    /// to it.
    SwitchProvider,
    /// The lyrics pane, over the main pane and off again.
    ToggleLyrics,
    /// The Sonora Sessions box, up and down again.
    ToggleSession,
    /// What the session server said, on the link counted `link`.
    SessionHeard {
        link: u64,
        heard: crate::listening::Heard,
    },
    /// What looking for the session's songs on `provider` came back with.
    SessionFound {
        provider: String,
        found: Vec<(crate::listening::Wanted, crate::listening::Found)>,
    },
    /// The comments pane, over the main pane and off again.
    ToggleComments,
    /// Read a page of the comments on the song playing, or of the replies
    /// to one.
    ReadComments(commentsview::Ask),
    /// What the read brought back, for the round of the pane it was asked
    /// in: of the replies to the comment `replies` names, where it does.
    CommentsRead {
        round: u64,
        replies: Option<String>,
        read: commentsview::Read,
    },
    /// What a search for the cover of the Discord status came back with.
    CoverFound(crate::presence::Found),
    /// The larger pictures of the cover `of`, best first, for Zen to draw.
    LargerCovers {
        of: String,
        urls: Vec<String>,
    },
    /// The picture of an artist, by the service's slug and the artist's id
    /// there, for the Discord status's badge.
    PortraitFound((&'static str, String), Result<Option<String>, String>),
    /// Ask the lyrics providers about the track playing, named by the key
    /// its words are kept under: `lyricsview::key`.
    LoadLyrics(crate::domain::TrackId),
    /// What they said, under that key.
    LyricsLoaded {
        id: crate::domain::TrackId,
        found: lyricsview::Found,
    },
    /// Ask the service which sections of this track it marked as no music.
    LoadSkips(crate::domain::TrackId),
    /// What it said.
    SkipsLoaded {
        id: crate::domain::TrackId,
        segments: Vec<music::SkipSegment>,
    },
    /// Jump to here in the track playing, past what was marked.
    SkipTo(std::time::Duration),
    /// Play the song playing from here: the moment a comment was left at,
    /// or where the progress bar was clicked.
    PlayFrom(std::time::Duration),
    /// The same from the song's own page, which also starts it again where
    /// it is paused, as Sonora's does and its comments panel does not.
    ResumeFrom(std::time::Duration),
    /// Play what is selected, as enter does, from this moment of it: one
    /// the description of a song that is not playing names.
    StartFrom(std::time::Duration),
    /// The scrobbling service of this id answered: its account, or none
    /// where the config no longer names it, or why it was refused, in words.
    ScrobblerLinked(
        &'static str,
        Result<Option<crate::scrobble::Linked>, String>,
    ),
    /// What a scrobbling service made of the listens sent for the account.
    ScrobblerAnswered(crate::scrobble::Linked, crate::scrobble::Answer),
    /// The tag of a release newer than this build, heard at start-up.
    ReleaseOut(String),
    /// The Widevine module: search the machine, what was found, download
    /// Google's with its terms, what the user said to each question, and
    /// how it ended.
    LookForCdm,
    CdmFound(Option<music::drm::Origin>),
    DownloadCdm,
    CdmOffered {
        version: String,
        license: String,
    },
    AnswerCdm(bool),
    CdmReady(music::drm::Origin),
    CdmFailed(String),
    ToggleShuffle,
    CycleRepeat,
    /// The reply: what the track's state is now, so the mark matches the
    /// account rather than what was guessed when the key was pressed. The
    /// whole track, for the scrobblers that keep favourites.
    FavouriteChanged {
        track: Box<crate::domain::Track>,
        favourite: bool,
    },
    Playback(crate::playback::PlaybackEvent),
    TogglePause,
    /// Ten seconds along the track, or back. The bar moves at once and the
    /// player follows; the next position event settles any difference.
    SeekForward,
    SeekBack,
    /// What the desktop's own player asks with a value of its own.
    Asked(mediakeys::Asked),
    /// The engine could not play `id`. The service is asked whether that is
    /// the session's doing, before the track is given up on.
    AskWhyFailed {
        id: crate::domain::TrackId,
        message: String,
    },
    /// A track already showing in the bar failed to start. Distinct from
    /// `Error`: the bar has to be undone as well as the message shown, and
    /// a generic error carries no way to tell which track it was about.
    PlaybackFailed {
        id: crate::domain::TrackId,
        message: String,
    },
}

/// The search box, and whatever the last query returned.
#[derive(Debug, Default)]
pub struct SearchState {
    /// What has been typed.
    pub query: String,
    /// True while the box has the keyboard.
    pub typing: bool,
    /// A query has been sent and its reply has not come back: the view
    /// says it is searching rather than nothing, or "Nothing found".
    pub pending: bool,
    /// Some of the search out has landed: what lands after it keeps the
    /// place the keys reached in the rows already shown.
    pub landed: bool,
    /// The results of the last query that came back. Held separately from
    /// `query` so the previous results stay on screen while the next query
    /// is being typed, rather than blanking on every keystroke.
    pub results: crate::search::Results,
    /// Which tab is showing.
    pub tab: usize,
    /// The Tracks tab is the app's own track list, so it carries that
    /// view's state rather than a second kind of selection.
    pub tracks: tracklist::TrackListState,
    /// Albums, artists and playlists are the app's own card grid, one
    /// state each so moving through one does not disturb the others.
    pub albums: grid::GridState,
    pub artists: grid::GridState,
    pub playlists: grid::GridState,
    /// Which of Top results' stacked sections the selection is in. The tab
    /// shows several at once, so moving down has to walk out of one
    /// section and into the next rather than stopping at the first.
    pub top: searchview::TopSection,
    /// Top results' own card rows. Carousels rather than the tabs' grids:
    /// a grid scrolls by whole rows, so a section of one row could never
    /// scroll, and it drew a scrollbar beside itself to say so.
    pub top_artists: carousel::CarouselState,
    pub top_albums: carousel::CarouselState,
    /// The first Top results section drawn, so the selected one is on
    /// screen. Scrolled by section, as the artist page is.
    pub top_scroll: usize,
}

impl SearchState {
    /// The place in each tab at its first row, for the first rows of a
    /// search. The tab stays: a run of artist searches stays on Artists.
    fn start_place(&mut self) {
        self.tracks = tracklist::TrackListState::default();
        self.albums = grid::GridState::default();
        self.artists = grid::GridState::default();
        self.playlists = grid::GridState::default();
        self.top_artists = carousel::CarouselState::default();
        self.top_albums = carousel::CarouselState::default();
        // On the first section drawn, which the page opens scrolled to. It
        // was the tracks, the last of them, often below the fold: the keys
        // moved a selection no one could see, and Enter played it.
        let present = searchview::TopSection::present(&self.results);
        self.top = present.first().copied().unwrap_or_default();
        self.top_scroll = 0;
    }

    /// More of the same search landed over the rows `shown`: what fits the
    /// words better may land among them, so the cursor stays on its row
    /// wherever that is now. A place the keys never moved from the first
    /// section drawn follows that section as new ones land above it.
    fn carry_place(&mut self, shown: &crate::search::Results) {
        use searchview::TopSection;
        let lit = self.lit_in_top(shown).and_then(|card| card.target);
        // Asked before the places are carried: a row moves up to the first
        // as the ones above it go, and the keys were on it all the same.
        let first = TopSection::present(shown).first().copied();
        let first = first.is_none_or(|first| self.top == first && self.top_at_start());
        let now = &self.results;
        let drawn = |tracks| tracklist::visible(tracks, &self.tracks, &Default::default());
        let (before, after) = (drawn(&shown.tracks), drawn(&now.tracks));
        let id = |t: &&crate::domain::Track| t.id.clone();
        self.tracks.selected = found_again(self.tracks.selected, &before, &after, id);
        let at = &mut self.albums.selected;
        *at = found_again(*at, &shown.albums, &now.albums, |a| a.id.clone());
        let at = &mut self.artists.selected;
        *at = found_again(*at, &shown.artists, &now.artists, |a| a.id.clone());
        let at = &mut self.playlists.selected;
        *at = found_again(*at, &shown.playlists, &now.playlists, |p| p.uuid.clone());
        for (section, row) in [
            (TopSection::Artists, &mut self.top_artists),
            (TopSection::Albums, &mut self.top_albums),
        ] {
            let [before, after] = [shown, now].map(|results| searchview::cards(results, section));
            row.selected = found_again(row.selected, &before, &after, |item| item.card().target);
        }
        let best = searchview::best(now).and_then(|card| card.target);
        if first {
            self.top = TopSection::present(now)
                .first()
                .copied()
                .unwrap_or_default();
        } else if lit.is_some() && lit == best {
            self.top = TopSection::Best;
        }
        self.stay_on_a_section();
    }

    /// The card the place in Top results is on, of those `results` show:
    /// none in the tracks, which are rows.
    fn lit_in_top(&self, results: &crate::search::Results) -> Option<carousel::Card> {
        use searchview::TopSection;
        let row = match self.top {
            TopSection::Best => return searchview::best(results),
            TopSection::Artists => &self.top_artists,
            TopSection::Albums => &self.top_albums,
            TopSection::Tracks => return None,
        };
        let cards = searchview::cards(results, self.top);
        cards.get(row.selected).map(grid::Item::card)
    }

    /// The place in Top results in the first section drawn, where the one it
    /// was in has emptied.
    fn stay_on_a_section(&mut self) {
        let present = searchview::TopSection::present(&self.results);
        if !present.contains(&self.top) {
            self.top = present.first().copied().unwrap_or_default();
        }
    }

    /// The best match is none once its file, that of `id`, is deleted:
    /// nothing says which of the rest fits best.
    fn best_deleted(&mut self, id: &crate::domain::TrackId) {
        let results = &mut self.results;
        let first = results.tracks.first().is_some_and(|track| track.id == *id);
        if first && results.best == Some(crate::search::Kind::Track) {
            results.best = None;
        }
    }

    /// Whether the place in Top results is on the first row of its section.
    fn top_at_start(&self) -> bool {
        match self.top {
            searchview::TopSection::Best => true,
            searchview::TopSection::Artists => self.top_artists.selected == 0,
            searchview::TopSection::Albums => self.top_albums.selected == 0,
            searchview::TopSection::Tracks => self.tracks.selected == 0,
        }
    }

    /// Whether the selection is in a track list: the Tracks tab, or the
    /// tracks section of Top results.
    fn in_tracks(&self, tab: searchview::Tab) -> bool {
        tab.is_tracks()
            || (matches!(tab, searchview::Tab::Top) && self.top == searchview::TopSection::Tracks)
    }
}

/// Which way a movement key goes.
///
/// The search tabs are three different views with three different rules, so
/// the key handler says only the direction and the view decides what a step
/// in it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// How far `.` and `,` move along the track.
const SEEK_STEP: std::time::Duration = std::time::Duration::from_secs(10);

/// How many tracks in a row may fail to load before the music stops, as in
/// Sonora: with the connection down, all of the queue would.
const FAILURE_LIMIT: u8 = 3;

/// What the sign-in screen says once the service takes the session no more.
const EXPIRED: &str = "your session expired — press Enter to sign in again";

/// How many sessions in a row may be refused as soon as they are opened, the
/// next one after a longer pause each time: two copies of the app reading at
/// the same moment would otherwise go on ending each other's.
const TRIES: u32 = 3;

/// How long a change to the folders the service took is played over its
/// readings before they are believed: Apple Music lists one within about
/// five minutes, Sonora found, and keeps it for fifteen.
const SETTLING: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// A page of stacked sections as the keys see it, for [`App::move_in_stack`].
struct Stacked<'a> {
    /// How many sections are present.
    count: usize,
    /// Which of them holds the selection.
    at: usize,
    /// The track list among them: its index, state, length, and the rows
    /// the selection may land in.
    tracks: Option<(usize, &'a mut tracklist::TrackListState, usize, usize)>,
    /// The selected section's row of cards, when it is one: state, length,
    /// and the cards the selection may land on.
    row: Option<(&'a mut carousel::CarouselState, usize, usize)>,
    /// Sections scrolled past the top of the page, and how many from there
    /// are drawn whole: a move into one past those scrolls the page to it.
    scroll: &'a mut usize,
    visible: usize,
}

impl Dir {
    /// `Some(down)` for a vertical move, `None` for a horizontal one.
    fn vertical(self) -> Option<bool> {
        match self {
            Dir::Down => Some(true),
            Dir::Up => Some(false),
            _ => None,
        }
    }

    /// Down or right: the way a selection index grows.
    fn forward(self) -> bool {
        matches!(self, Dir::Down | Dir::Right)
    }
}

impl App {
    /// The track a key acts on: the one lit, or the one the lyrics or the
    /// comments are of while they hide it, as the one that plays in Zen.
    fn selected_track(&self) -> Option<crate::domain::Track> {
        match self.lyrics.open || self.comments.open {
            true => self.song_in_pane().cloned(),
            false => self.lit_track(),
        }
    }

    /// The track the highlighted row stands for, wherever the user is.
    ///
    /// The selection indexes whatever list is on screen. In the library that
    /// is the filtered tracks — reading `self.tracks` directly would play a
    /// different track than the highlighted row whenever a filter was in
    /// effect. In search it is the results, and reading the library there
    /// played whatever track sat at the same index in a list nothing was
    /// showing.
    fn lit_track(&self) -> Option<crate::domain::Track> {
        // Read from what is drawn, as `on_grid` is: the keys act on what
        // the user can see. This read the Tracks section's list whatever
        // was on screen, so on the home page `A` favourited and `c` opened
        // whichever favourite that hidden list had highlighted -- which is
        // what "the key does nothing" looked like from the outside.
        match self.showing() {
            // Nothing is listed there but the track that plays.
            Showing::Zen => self.now_playing.track.clone(),
            // The song of its album the cursor is on, else the one the
            // page is about.
            Showing::Song => self.song.track(),
            Showing::Queue => self
                .queue
                .entries()
                .get(self.queue_list.selected)
                .map(|(track, _)| (*track).clone()),
            Showing::History => self
                .queue
                .history()
                .nth(self.history_list.selected)
                .cloned(),
            Showing::Artist => {
                let page = self.artist.page.as_ref()?;
                if self.artist.lit() == Some(artistview::Section::Tracks) {
                    tracklist::visible(
                        &page.top_tracks,
                        &self.artist.tracks,
                        &self.favourites.tracks,
                    )
                    .get(self.artist.tracks.selected)
                    .map(|t| (*t).clone())
                } else {
                    self.selected_card_track()
                }
            }
            Showing::Search(tab) => {
                let state = self.search.as_ref()?;
                // Top stacks card rows over a track list, and `top` says
                // which of them holds the selection.
                let in_tracks = state.in_tracks(tab);
                if in_tracks {
                    let rows = searchview::track_rows(&state.results, tab);
                    tracklist::visible(rows, &state.tracks, &self.favourites.tracks)
                        .get(state.tracks.selected)
                        .map(|t| (*t).clone())
                } else {
                    self.selected_card_track()
                }
            }
            Showing::Tracks | Showing::Section(sidebar::Section::Tracks) => {
                tracklist::visible(&self.tracks, &self.tracklist, &self.favourites.tracks)
                    .get(self.tracklist.selected)
                    .map(|t| (*t).clone())
            }
            // Everything else is cards, and a card is a track when it
            // points at one.
            Showing::Rows | Showing::Cards | Showing::Loading | Showing::Section(_) => {
                self.selected_card_track()
            }
        }
    }

    /// The lyrics or the comments shut, as the search box or the page of
    /// whoever wrote a comment opens in the view under them: what was typed
    /// or asked for there was out of sight, the keys that shut them letters
    /// of what is typed.
    fn shut_panes(&mut self) {
        if self.lyrics.open {
            self.lyrics.toggle();
        } else if self.comments.open {
            self.comments.toggle();
        } else {
            return;
        }
        // The cells they were on, which the image protocols skip.
        self.repaint = self.repaint.max(Repaint::Redraw);
    }

    /// The song the lyrics or the comments over the view are of. A radio
    /// station is none.
    fn song_in_pane(&self) -> Option<&crate::domain::Track> {
        let playing = self.now_playing.track.as_ref();
        let song = match self.comments.open {
            true => self.comments.song(playing),
            false => playing.filter(|_| self.lyrics.open),
        };
        song.filter(|song| !crate::catalogue::Session::is_station(&song.id))
    }

    /// The track the selected card stands for, when it is a track at all.
    fn selected_card_track(&self) -> Option<crate::domain::Track> {
        self.selected_card().and_then(|card| track_from_card(&card))
    }

    /// The list the selection sits in, and where in it.
    ///
    /// Playing a track queues the list it came from, which is what makes an
    /// album play on. Same source as `selected_track`, so the two cannot
    /// disagree about which list is on screen.
    fn selected_list(&self) -> (Vec<crate::domain::Track>, usize) {
        // Read from what is drawn, as `selected_track` is, and for the same
        // reason: this knew three lists and nothing else, so a track played
        // from a row of cards on the home page went with no context at all
        // -- it played alone, the queue stayed empty, and the skip keys had
        // nowhere to go.
        match self.showing() {
            // Enter is the list's own key there, and never reaches this.
            Showing::Queue | Showing::History | Showing::Zen => (Vec::new(), 0),
            Showing::Song => self.song.queued(),
            Showing::Artist => {
                let Some(page) = self.artist.page.as_ref() else {
                    return (Vec::new(), 0);
                };
                if self.artist.lit() == Some(artistview::Section::Tracks) {
                    (
                        tracklist::visible(
                            &page.top_tracks,
                            &self.artist.tracks,
                            &self.favourites.tracks,
                        )
                        .into_iter()
                        .cloned()
                        .collect(),
                        self.artist.tracks.selected,
                    )
                } else {
                    self.selected_card_list()
                }
            }
            Showing::Search(tab) => {
                let Some(state) = self.search.as_ref() else {
                    return (Vec::new(), 0);
                };
                let in_tracks = state.in_tracks(tab);
                // The best match is among the tracks listed, and they play
                // on after it as from there.
                let best = tab == searchview::Tab::Top && state.top == searchview::TopSection::Best;
                let best = best && state.results.best == Some(crate::search::Kind::Track);
                if in_tracks || best {
                    // In the order drawn: the results as they came put the
                    // selection on another track than the one a sort lit.
                    let rows = searchview::track_rows(&state.results, tab);
                    let listed = tracklist::visible(rows, &state.tracks, &self.favourites.tracks);
                    let first = |track: &&crate::domain::Track| track.id == rows[0].id;
                    let at = match best {
                        true => listed.iter().position(first).unwrap_or(0),
                        false => state.tracks.selected,
                    };
                    (listed.into_iter().cloned().collect(), at)
                } else {
                    self.selected_card_list()
                }
            }
            Showing::Tracks | Showing::Section(sidebar::Section::Tracks) => (
                tracklist::visible(&self.tracks, &self.tracklist, &self.favourites.tracks)
                    .into_iter()
                    .cloned()
                    .collect(),
                self.tracklist.selected,
            ),
            Showing::Rows | Showing::Cards | Showing::Loading | Showing::Section(_) => {
                self.selected_card_list()
            }
        }
    }

    /// The opened album or playlist whose tracks the list under the
    /// selection is, for the service to file or show what plays from it
    /// under it.
    fn selected_origin(&self, list: &[crate::domain::Track]) -> Option<crate::playback::Origin> {
        use crate::catalogue::Context;
        use music::connect::Collection as Listed;
        let (all, from) = match self.showing() {
            // The songs saved at the service, which no one opens.
            Showing::Section(sidebar::Section::Tracks) => {
                (&self.tracks, Context::Collection(Listed::Saved))
            }
            Showing::Tracks => (&self.tracks, self.opened_context()?),
            // An album is drawn as an artist's page is.
            Showing::Artist => {
                let on_tracks = self.artist.lit() == Some(artistview::Section::Tracks);
                let page = self.artist.page.as_ref().filter(|_| on_tracks)?;
                (&page.top_tracks, self.opened_context()?)
            }
            _ => return None,
        };
        // Neither filtered nor sorted another way.
        let whole = list.iter().map(|t| &t.id).eq(all.iter().map(|t| &t.id));
        Some(crate::playback::Origin { from, whole })
    }

    /// What the album, playlist or station opened is to the queue.
    fn opened_context(&self) -> Option<crate::catalogue::Context> {
        use crate::catalogue::Context;
        use music::connect::Collection as Listed;
        Some(match self.open.as_ref()?.target.clone()? {
            Collection::Playlist(id) => Context::Collection(Listed::Playlist(id)),
            Collection::Album(id) => Context::Collection(Listed::Album(id)),
            Collection::Station(id) => Context::Station(id),
            _ => return None,
        })
    }

    /// The tracks of the row the selected card sits in, and where the card
    /// is among them: a row of new tracks plays on like an album does. A
    /// track card that is not in such a row is a list of itself; a card
    /// that is not a track is no list at all.
    fn selected_card_list(&self) -> (Vec<crate::domain::Track>, usize) {
        let Some(track) = self.selected_card_track() else {
            return (Vec::new(), 0);
        };
        if self.on_home() {
            if let Some(row) = self.rows_on_screen().current_row() {
                let is_track =
                    |c: &carousel::Card| matches!(c.target, Some(carousel::Target::Track(_)));
                let tracks: Vec<_> = row.cards.iter().filter_map(track_from_card).collect();
                // Its place among the tracks, not among the cards: a row
                // may mix in cards that are not tracks.
                let at = row
                    .cards
                    .iter()
                    .take(row.state.selected)
                    .filter(|c| is_track(c))
                    .count();
                if at < tracks.len() {
                    return (tracks, at);
                }
            }
        }
        (vec![track], 0)
    }

    /// Move the selection in whichever view the active search tab is.
    ///
    /// Each tab is one of the app's own views, so the movement rules are
    /// theirs too — a track list moves by lines, a grid by rows of cards.
    /// Keeping a separate selection here would have been a fifth set of the
    /// same arithmetic.
    fn search_move(&mut self, dir: Dir) {
        // The body the view actually draws into, not the whole pane: the
        // search header sits above it. Scrolling against the pane height let
        // the selection run six rows below the last drawn one, which is
        // under the now-playing bar.
        let height = self.search_body_height();
        let width = self.last_main_width;
        let (cols, grid_rows) = self.search_grid_geometry();
        let Some(state) = self.search.as_mut() else {
            return;
        };
        let tab = searchview::Tab::from_index(state.tab);

        match tab {
            searchview::Tab::Top => {
                Self::move_in_top(state, dir, width, height);
            }
            searchview::Tab::Tracks => {
                // A track list is one column, so left and right have nothing
                // to move along.
                let Some(down) = dir.vertical() else { return };
                let len = searchview::track_rows(&state.results, tab).len();
                let visible = tracklist::visible_rows_of(height, None, tracklist::Chrome::Bare);
                state.tracks.step(down, len, visible);
            }
            searchview::Tab::Albums | searchview::Tab::Artists | searchview::Tab::Playlists => {
                let found = &state.results;
                let (grid, len) = match tab {
                    searchview::Tab::Albums => (&mut state.albums, found.albums.len()),
                    searchview::Tab::Artists => (&mut state.artists, found.artists.len()),
                    _ => (&mut state.playlists, found.playlists.len()),
                };
                // A grid moves a whole row on j/k and one card on h/l, the
                // same as the collection grids it is borrowed from.
                grid.step(
                    dir.forward(),
                    dir.vertical().is_some(),
                    len,
                    cols,
                    grid_rows,
                );
            }
        }
    }

    /// Move within Top results, which stacks sections.
    fn move_in_top(state: &mut SearchState, dir: Dir, width: u16, height: u16) {
        use searchview::TopSection;

        let present = TopSection::present(&state.results);
        if present.is_empty() {
            return;
        }
        let at = present.iter().position(|s| *s == state.top).unwrap_or(0);
        // Against the rows the list actually has under the covers, not the
        // whole body: measured against the body, the selection ran under
        // the now-playing bar.
        let tracks_visible = tracklist::visible_rows_of(
            searchview::tracks_height(&state.results, state.top_scroll, height),
            None,
            tracklist::Chrome::Bare,
        );
        let tracks_len = searchview::track_rows(&state.results, searchview::Tab::Top).len();
        let len = searchview::cards(&state.results, present[at]).len();
        let row = match present[at] {
            TopSection::Artists => Some((&mut state.top_artists, len)),
            TopSection::Albums => Some((&mut state.top_albums, len)),
            TopSection::Best | TopSection::Tracks => None,
        };
        let moved = Self::move_in_stack(
            Stacked {
                count: present.len(),
                at,
                tracks: present
                    .iter()
                    .position(|s| *s == TopSection::Tracks)
                    .map(|i| (i, &mut state.tracks, tracks_len, tracks_visible)),
                row: row.map(|(r, len)| (r, len, carousel::cards_to_land_in(width))),
                scroll: &mut state.top_scroll,
                // Worked out below, against what fits.
                visible: usize::MAX,
            },
            dir,
        );
        state.top = present[moved];
        state.top_scroll = searchview::scroll_for(&state.results, moved, height);
    }

    /// Move through a page of stacked sections: Top results, or an artist's
    /// page. Returns the index among the present sections that holds the
    /// selection afterwards.
    ///
    /// Each card section is a single row, so a vertical move leaves it for
    /// the next. Within the track list j and k move by rows as usual, and
    /// only running off either end steps out of it — without the step down
    /// off the last track, the sections under an album's list could not be
    /// reached at all.
    fn move_in_stack(stack: Stacked<'_>, dir: Dir) -> usize {
        let Stacked {
            count,
            at,
            tracks,
            row,
            scroll,
            visible,
        } = stack;
        let Some(down) = dir.vertical() else {
            // Along a card row. The track list has no second column.
            if let Some((row, len, visible)) = row {
                if len > 0 {
                    row.step(dir.forward(), len, visible);
                }
            }
            return at;
        };
        if let Some((tracks_at, tracks, len, visible)) = tracks {
            if tracks_at == at {
                let off_the_end = if down {
                    tracks.selected + 1 >= len
                } else {
                    tracks.selected == 0
                };
                if !off_the_end {
                    tracks.step(down, len, visible);
                    return at;
                }
            }
        }
        let next = if down {
            (at + 1).min(count.saturating_sub(1))
        } else {
            at.saturating_sub(1)
        };
        cursor::scroll_into_view(scroll, next, visible);
        next
    }

    /// Columns and rows of the grid a search tab draws into: the renderer's
    /// own count, at the lines of text this tab's cards carry. A fixed two
    /// lines put the keys a row out on the artists and playlists tabs.
    fn search_grid_geometry(&self) -> (usize, usize) {
        let tab = searchview::Tab::from_index(self.search.as_ref().map_or(0, |s| s.tab));
        grid::geometry_with(
            self.last_main_width,
            self.search_body_height(),
            grid::Shape::Cards(searchview::card_lines(tab)),
            grid::Chrome::Bare,
        )
    }

    /// The rows the search view has left for results, under its own heading,
    /// box and tabs.
    fn search_body_height(&self) -> u16 {
        self.last_main_height
            .saturating_sub(searchview::HEADER_ROWS)
    }
}

pub use crate::catalogue::Favourable;

/// Everything the account has favourited, as ids by kind.
///
/// Kept apart from the lists on screen because opening an album replaces
/// `tracks`: the list cannot say what is a favourite once the user has gone
/// anywhere else. What `F` and the heart badge read.
#[derive(Debug, Default)]
pub struct Favourites {
    pub tracks: Hearts<crate::domain::TrackId>,
    /// The artists the user follows: written by the favourites' id
    /// readings and the follows made here, never by the Artists section's
    /// reply: where the library is all the service holds, that lists
    /// every artist, followed or not.
    pub artists: Hearts<String>,
    pub albums: Hearts<String>,
    pub playlists: Hearts<String>,
    /// The playlist each station opened is, by seed, on a service that
    /// keeps stations as playlists. A radio's view is keyed by its seed,
    /// and the service only names the playlist once asked.
    pub radios: std::collections::HashMap<crate::domain::TrackId, String>,
}

impl Favourites {
    /// The hearts of a session that has ended, and the changes made on it,
    /// are its listings' to say, not the next one's: they go, and so does
    /// every reading asked for until now, when it lands. Apple Music's
    /// walks can still be under way when another service opens.
    fn forget(&mut self) {
        let next = crate::catalogue::Session::last_asked() + 1;
        *self = Self::default();
        let kinds = [
            &mut self.tracks.seen,
            &mut self.artists.seen,
            &mut self.albums.seen,
            &mut self.playlists.seen,
        ];
        for seen in kinds {
            *seen = next;
        }
    }

    /// The marks as the service listed them, kind by kind; a kind it could
    /// not list keeps the ones it had.
    fn read(&mut self, ids: crate::library::FavouriteIds) {
        // Each goes by one id alone.
        let alone = |(id, day)| (vec![id], day);
        if let Some(artists) = ids.artists {
            let artists = artists.into_iter().map(alone).collect();
            self.artists.read_dated(artists, ids.asked);
        }
        if let Some(albums) = ids.albums {
            let albums = albums.into_iter().map(alone).collect();
            self.albums.read_dated(albums, ids.asked);
        }
        if let Some(playlists) = ids.playlists {
            self.playlists.read(playlists, ids.asked);
        }
    }
}

/// One kind of favourite: the newest listing of it, with the changes made
/// here laid over it until a listing shows them.
///
/// A listing asked for before a change can land after it, and a service
/// can list a change only a while after taking it, as Apple Music does:
/// taken as it came, the listing would undo the change on screen, and the
/// next key would send it again.
#[derive(Debug, Clone)]
pub struct Hearts<T> {
    marked: std::collections::HashSet<T>,
    /// When each was given, as a track's `added`, where a listing told it
    /// or it was given here. One taken back elsewhere keeps its own, which
    /// `since` leaves out.
    since: std::collections::HashMap<T, String>,
    /// The ids of a favourite listed under several, by each of them: taken
    /// back under one, its heart leaves them all.
    same: std::collections::HashMap<T, Vec<T>>,
    /// Whether any listing was read.
    read: bool,
    /// Each change made here that no listing has shown yet.
    pending: std::collections::HashMap<T, Change>,
    /// The place of the listing read last among the readings.
    /// One asked for before it, landing after, is older news: a change it
    /// already showed would be undone with no change left to lay over it.
    seen: u64,
}

/// A change made here, laid over every listing until one asked for after
/// it shows it. A library can list a change a while after taking it, as
/// Apple Music does, and every key that changes one reads them again, so
/// several can come and go meanwhile. One that still leaves it out once
/// `PATIENCE` has passed has the last word: the change has been undone
/// elsewhere, or is listed under another id.
#[derive(Debug, Clone)]
struct Change {
    on: bool,
    /// The last reading asked for when it was made: one asked for before
    /// can say nothing of it.
    since: u64,
    made: std::time::Instant,
}

impl Change {
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

    /// Whether it still stands over a listing asked for at `asked` that
    /// shows it or not.
    fn stands(&self, shown: bool, asked: u64) -> bool {
        if asked <= self.since {
            return true;
        }
        !shown && self.made.elapsed() < Self::PATIENCE
    }
}

impl<T> Default for Hearts<T> {
    fn default() -> Self {
        Self {
            marked: Default::default(),
            since: Default::default(),
            same: Default::default(),
            read: false,
            pending: Default::default(),
            seen: 0,
        }
    }
}

/// Hearts no service listed, each given on no day: those of rows that are
/// not tracks, drawn as if they were.
impl<T: Eq + std::hash::Hash> FromIterator<T> for Hearts<T> {
    fn from_iter<I: IntoIterator<Item = T>>(ids: I) -> Self {
        Self {
            marked: ids.into_iter().collect(),
            ..Self::default()
        }
    }
}

/// What is hearted, which is all a reader needs.
impl<T> std::ops::Deref for Hearts<T> {
    type Target = std::collections::HashSet<T>;

    fn deref(&self) -> &Self::Target {
        &self.marked
    }
}

impl<T: Eq + std::hash::Hash + Clone> Hearts<T> {
    /// A follow, star or playlist made or deleted here: it stands until a
    /// listing shows it.
    fn mark(&mut self, id: T, on: bool) {
        // One given is under that id alone until a listing says what others
        // it goes by.
        let same = self.same.get(&id).filter(|_| !on).cloned();
        for id in same.unwrap_or_else(|| vec![id]) {
            self.mark_one(id, on);
        }
    }

    fn mark_one(&mut self, id: T, on: bool) {
        let since = crate::catalogue::Session::last_asked();
        let change = Change {
            on,
            since,
            made: std::time::Instant::now(),
        };
        self.pending.insert(id.clone(), change);
        // Taken back, it loses its day: given again elsewhere it has
        // another, which not every service tells.
        self.since.remove(&id);
        if on {
            let now = crate::catalogue::iso_time(crate::catalogue::unix_now());
            self.since.insert(id.clone(), now);
        }
        Self::lay(&mut self.marked, id, on);
    }

    /// Whether it is known of any when it was given its heart.
    fn dated(&self) -> bool {
        self.marked.iter().any(|id| self.since.contains_key(id))
    }

    /// When `id` was given its heart, where that is known.
    pub fn since(&self, id: &T) -> Option<&str> {
        self.since.get(self.marked.get(id)?).map(String::as_str)
    }

    /// A listing that tells the ids each goes by and, where its service
    /// does, when it was given. The days known stay: one given here may not
    /// be listed yet, or be listed as it was before by a reading asked for
    /// earlier.
    fn read_dated(&mut self, listed: Vec<(Vec<T>, Option<String>)>, asked: u64) {
        if !self.older(asked) {
            let several = listed.iter().filter(|(ids, _)| ids.len() > 1);
            let each = several.flat_map(|(ids, _)| ids.iter().map(|id| (id.clone(), ids.clone())));
            self.same = each.collect();
        }
        let pending = &self.pending;
        let newer = |id: &T| pending.get(id).is_none_or(|change| asked > change.since);
        for (ids, day) in &listed {
            let Some(day) = day else { continue };
            let ids = ids.iter().filter(|id| newer(id));
            self.since.extend(ids.map(|id| (id.clone(), day.clone())));
        }
        self.read(listed.into_iter().flat_map(|(ids, _)| ids), asked);
    }

    /// A listing of the whole kind: the hearts, with each change made here
    /// that still stands laid over it.
    fn read(&mut self, listed: impl IntoIterator<Item = T>, asked: u64) {
        if self.older(asked) {
            return;
        }
        self.seen = asked;
        self.read = true;
        self.marked = listed.into_iter().collect();
        let marked = &mut self.marked;
        self.pending
            .retain(|id, change| change.stands(marked.contains(id) == change.on, asked));
        // What was taken back first, off every id it turns out to go by: one
        // given since under one of them stays.
        let (given, taken): (Vec<_>, Vec<_>) = self.pending.iter().partition(|(_, c)| c.on);
        for (id, _) in taken {
            let same = self.same.get(id).into_iter().flatten();
            same.chain([id]).for_each(|id| {
                marked.remove(id);
            });
        }
        marked.extend(given.into_iter().map(|(id, _)| id.clone()));
    }

    /// Whether a reading asked for at `asked` is older than the listing
    /// read last.
    fn older(&self, asked: u64) -> bool {
        asked < self.seen
    }

    fn lay(marked: &mut std::collections::HashSet<T>, id: T, on: bool) {
        if on {
            marked.insert(id);
        } else {
            marked.remove(&id);
        }
    }
}

impl Favourable {
    /// The favourable behind a collection, when it is one: a page of rows
    /// or a home row has no list to be added to.
    pub fn of(collection: Collection) -> Option<Self> {
        match collection {
            Collection::Artist(id) => Some(Favourable::Artist(id)),
            Collection::Album(id) => Some(Favourable::Album(id)),
            Collection::Playlist(uuid) => Some(Favourable::Playlist(uuid)),
            Collection::Radio(_)
            | Collection::CollectionRadio { .. }
            | Collection::Page { .. }
            | Collection::Shelf(_)
            | Collection::ArtistTracks(_)
            | Collection::TrackAlbum(_)
            | Collection::TrackArtist(_)
            | Collection::Song(_)
            | Collection::Folder(_)
            | Collection::Station(_)
            | Collection::User(_)
            | Collection::People { .. } => None,
        }
    }
}

/// When the music stops on its own, if the user asked it to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sleep {
    /// At this moment; `minutes` is the step it was set with, so the key
    /// knows which comes next.
    At {
        when: std::time::Instant,
        minutes: u64,
    },
    EndOfTrack,
}

/// The sleep timer's steps, in minutes. After the last comes the end of
/// the track, then off.
const SLEEP_STEPS: [u64; 4] = [15, 30, 45, 60];

/// What `e` and `E` queue whole, and `P` adds whole: a card that has
/// tracks of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Queueable {
    Album(String),
    Playlist(String),
}

/// The service `track` came from, as the status names it: a file is the
/// listener's own whatever the service signed in to, named as sonora's
/// own provider of files names itself, and a station is no service's.
fn source(
    session: Option<&crate::catalogue::Session>,
    track: &crate::domain::Track,
) -> Option<crate::presence::Source> {
    let id = music::TrackId::from(track.id.as_str());
    match (id.is_local(), id.is_station()) {
        (true, _) => Some(crate::presence::Source {
            kind: "local",
            name: "Local Files",
            listening_to: "Local Music",
        }),
        (_, true) => None,
        _ => session.map(|s| crate::presence::Source {
            kind: s.kind(),
            name: s.name(),
            listening_to: s.listening_to(),
        }),
    }
}

/// Whether anyone may fetch the pictures the service gives for `track`, as
/// Sonora's status asks before sending one: a server's picture addresses
/// carry what signs in to it, a file's mean nothing on another machine,
/// and a station's logo is not the song's. The track is asked as well as
/// the service: the history brings a server's songs back on another one.
fn own_art_public(
    session: Option<&crate::catalogue::Session>,
    track: &crate::domain::Track,
) -> bool {
    let id = music::TrackId::from(track.id.as_str());
    let public = session.is_some_and(|s| s.public_art()) && !track.private_art;
    public && !id.is_local() && !id.is_station()
}

/// The cover the Discord status shows for `track`, and the search to make
/// for it. The service's own goes only where anyone may fetch it, which
/// `public` says, and Discord fetches https alone, within its length
/// limit. Otherwise the cover is one looked up, by the release a file's
/// tags name and then by name, but for a file whose tags the config keeps
/// home.
fn status_cover(
    covers: &mut crate::presence::Covers,
    track: &crate::domain::Track,
    public: bool,
    options: &crate::config::DiscordConfig,
) -> (Option<String>, Option<crate::presence::Search>) {
    let local_artwork = options.local_artwork;
    let local = music::TrackId::from(track.id.as_str()).is_local();
    let shown = track
        .cover
        .as_deref()
        .filter(|url| crate::presence::shareable(url));
    match shown.filter(|_| public) {
        Some(cover) => (Some(cover.to_owned()), None),
        None if local && !local_artwork => (None, None),
        None => covers.of_track(&crate::catalogue::shared_track(track)),
    }
}

/// Whether `action` puts the tracks picked with `v` into a playlist, one
/// there or one it makes.
fn adds_picked(action: &Action) -> bool {
    use playlistedit::{Addable, Edit};
    let what = match action {
        Action::Edit(Edit::AddTo { what, .. }) => Some(what),
        Action::Edit(Edit::Create { then_add, .. }) => then_add.as_ref(),
        _ => None,
    };
    matches!(what, Some(Addable::Picked(_)))
}

/// The playlists `action` writes to or reads the tracks of.
fn playlists_of(action: &Action) -> Vec<&str> {
    use playlistedit::{Addable, Edit};
    fn from(what: &Addable) -> Option<&str> {
        match what {
            Addable::Tracks(Queueable::Playlist(uuid)) => Some(uuid),
            _ => None,
        }
    }
    match action {
        Action::Edit(Edit::AddTo { uuid, what, .. }) => {
            std::iter::once(uuid.as_str()).chain(from(what)).collect()
        }
        Action::Edit(Edit::Create { then_add, .. }) => {
            then_add.as_ref().and_then(from).into_iter().collect()
        }
        Action::Edit(
            Edit::Rename { uuid, .. }
            | Edit::Delete { uuid }
            | Edit::Visibility { uuid, .. }
            | Edit::Cover { uuid, .. }
            | Edit::Rules { uuid, .. },
        )
        | Action::ExportPlaylist { uuid, .. }
        | Action::QueueCollection {
            target: Queueable::Playlist(uuid),
            ..
        } => vec![uuid],
        Action::ShuffleFolder { playlists, .. } => playlists.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    }
}

/// What `e` or `E` asked to queue, waiting for its turn.
#[derive(Debug)]
pub struct Asked {
    /// The album or playlist it is, and the fetch of its tracks; none for
    /// a track already in hand.
    whole: Option<(RequestId, Queueable)>,
    title: String,
    next: bool,
    /// What goes in once it is known: the tracks, or why there are none.
    tracks: Option<Result<Vec<crate::domain::Track>, String>>,
}

/// What opening a card in a grid loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Collection {
    Playlist(String),
    Album(String),
    /// An artist's own page: their top tracks, albums and similar artists.
    Artist(String),
    /// Every song of an artist, the newest record first: what "See all"
    /// opens over the ten top tracks their page shows.
    ArtistTracks(String),
    /// A station built on a track: what `R` opens, and what autoplay
    /// appends when the queue runs out.
    Radio(crate::domain::TrackId),
    /// A station built on a whole album, playlist or artist: what `R` opens
    /// on its card.
    CollectionRadio {
        seed: music::RadioSeed,
        id: String,
    },
    /// Another page of rows: a genre, a mood, a decade. What an Explore
    /// link opens.
    Page {
        title: String,
        path: String,
    },
    /// A home row in full, by the service's id of it.
    Shelf(String),
    /// The album a track is on, or the artist who made it, when the row
    /// carries the track's id but not theirs: the track is fetched first,
    /// and what it names comes back as `OpenTarget` and takes the view.
    TrackAlbum(crate::domain::TrackId),
    TrackArtist(crate::domain::TrackId),
    /// A song's own page.
    Song(crate::domain::TrackId),
    /// A folder of the account's playlists, by its id: drawn from the
    /// folders in hand, so it waits on no request.
    Folder(String),
    /// A station of the service's own, by its id: its songs, read as a
    /// radio is.
    Station(String),
    /// An account's page, by what its service asks for it by: a page of
    /// rows under who they are. What `@` opens.
    User(String),
    /// The accounts around one, those it follows or those who follow it:
    /// a grid of them, read a page at a time.
    People {
        account: String,
        following: bool,
    },
}

/// How near the last of an artist's singles held the cursor comes before
/// the next page is asked for: two rows of a grid in a pane of common
/// width, as Sonora's grid asks two rows early.
const READ_ON: usize = 12;

/// Which request an opened view is waiting on.
///
/// A reply names the request it answers, and is dropped unless that is the
/// one the view on screen is waiting for. Replies used to name the title
/// they were for, which two records can share: a late reply for one album
/// filled the other, and a view opened from inside itself could not be
/// told from the one it was opened from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestId(u64);

/// A playlist of the user's own being put in a new order, by its track
/// ids: the order the service last confirmed, the one last made on screen,
/// and whether an order is on its way to the service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reorder {
    pub confirmed: Vec<String>,
    pub latest: Vec<String>,
    pub sending: bool,
}

/// A pin to make or to take off, and the name what it pins is said by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinning {
    pub what: Favourable,
    pub name: String,
    pub pinned: bool,
}

/// The pins as a reading found them, and the place of that reading: one
/// asked for before another cannot tell what the other did not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinsRead {
    pub pins: Vec<Favourable>,
    pub asked: u64,
}

/// What the account pinned to the top of its library: what Playlists,
/// Albums and Profiles list first.
#[derive(Debug, Default)]
pub struct Pins {
    /// In the service's order; `None` until a reading comes in, when
    /// whether `!` would pin or unpin cannot be told.
    pub kept: Option<Vec<Favourable>>,
    /// The place of the reading taken last.
    seen: u64,
    /// What a change of pin is on its way for: `!` again would send the
    /// same change twice.
    pending: Vec<Favourable>,
}

impl Pins {
    /// The pins, none until read.
    pub fn listed(&self) -> &[Favourable] {
        self.kept.as_deref().unwrap_or_default()
    }

    /// A reading taken in, unless one asked for after it came in first.
    fn take(&mut self, read: PinsRead) {
        if read.asked >= self.seen {
            self.seen = read.asked;
            self.kept = Some(read.pins);
        }
    }

    /// The pins after a change the service took: as read again, or, where
    /// they were not, with `what` pinned first or its pin taken off, as
    /// the service said.
    fn changed(&mut self, read: Option<PinsRead>, what: &Favourable, pinned: bool) {
        if let Some(read) = read {
            return self.take(read);
        }
        let kept = self.kept.get_or_insert_default();
        kept.retain(|p| p != what);
        if pinned {
            kept.insert(0, what.clone());
        }
    }
}

/// How far the reading of what a section shows has got. A section with
/// none is yet to be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// On its way: no other is asked for meanwhile.
    Asked,
    /// In: what is empty then has nothing to show.
    Read,
    /// It could not be, and why: asked for again as the section is gone to.
    Failed(String),
}

/// The sections signing in reads, each on its own.
pub const READ_AT_SIGN_IN: [sidebar::Section; 5] = [
    sidebar::Section::Tracks,
    sidebar::Section::Playlists,
    sidebar::Section::Albums,
    sidebar::Section::Profiles,
    sidebar::Section::Music,
];

/// What reading `section` is said to read.
fn page_name(section: sidebar::Section) -> &'static str {
    match section {
        sidebar::Section::Music => "the home page",
        sidebar::Section::Picks => "the editors' picks",
        _ => section.label(),
    }
}

/// Where the row `at` of those `shown` is among `rows`, told apart by `id`.
/// On the first, where the keys start, it is on the first: what lands above
/// fits better. So it is where the row is gone.
fn found_again<T, I: PartialEq>(at: usize, shown: &[T], rows: &[T], id: impl Fn(&T) -> I) -> usize {
    let lit = shown.get(at).filter(|_| at > 0).map(&id);
    let again = rows.iter().position(|row| Some(id(row)) == lit);
    again.unwrap_or(0)
}

/// The words a search box asks for, without the spaces typed around them:
/// what Enter sends, and what an answer's query is matched against, so a
/// search is never left waiting for an answer it already has.
fn words(query: &str) -> &str {
    query.trim()
}

/// What queueing `title` says: a track by its name, an album or a
/// playlist with its count.
fn queued_said(title: &str, next: bool, whole: bool, count: usize) -> String {
    let when = if next { "next" } else { "queued" };
    match (whole, count) {
        (false, _) => format!("{title} — {when}"),
        (true, 1) => format!("{title} — 1 track {when}"),
        (true, _) => format!("{title} — {count} tracks {when}"),
    }
}

/// The gap `rows`, top down, go to for a step `later` or earlier in
/// their list: after the row below the last, or before the row above the
/// first.
fn a_step(rows: &[usize], later: bool) -> Option<usize> {
    match later {
        true => Some(rows.last()? + 2),
        false => Some(rows.first()?.saturating_sub(1)),
    }
}

fn track_ids(tracks: &[crate::domain::Track]) -> Vec<String> {
    tracks.iter().map(|t| t.id.0.clone()).collect()
}

/// A playlist or album the user opened, shown in place of the section the
/// sidebar points at.
///
/// Its title and byline are carried here rather than looked up again: the
/// card the user pressed enter on already had them, and a second lookup
/// could disagree with what they just saw.
#[derive(Debug, Clone)]
pub struct OpenCollection {
    pub title: String,
    pub subtitle: String,
    pub detail: String,
    pub cover: Option<String>,
    /// Whether that cover is an avatar rather than a record sleeve. Carried
    /// from the card the user opened: an artist opens into a moment of the
    /// collection view before their page arrives, and drawing their photo
    /// square there made it flash from round to square and back.
    pub round_cover: bool,
    /// The section to go back to when this is closed.
    pub came_from: sidebar::Section,
    /// What was opened, when the view knows: an album, a playlist, a mix
    /// or an artist. What `F` favourites while the view is up.
    pub target: Option<Collection>,
    /// What the page of the account behind it is asked for by, where the
    /// card it was opened from named one: a playlist's owner.
    pub owner: Option<String>,
    /// The request this view waits on. Stamped as the view opens; the
    /// loop fetches the target of any open it has not fetched yet, and
    /// the reply carries it back.
    pub request: RequestId,
    /// What a list of people reads on from, until its last page is in.
    pub people: Option<People>,
}

impl OpenCollection {
    fn is_playlist(&self, uuid: &str) -> bool {
        matches!(&self.target, Some(Collection::Playlist(id)) if id == uuid)
    }
}

/// A view found by the request that opened it: what it is, the cards it
/// holds and whether it still waits for them.
type OpenedCards<'a> = (
    &'a mut OpenCollection,
    &'a mut Vec<carousel::Card>,
    &'a mut bool,
);

/// The listing a list of people is read from while more of it may
/// follow, and whether its next page is on its way: one at a time.
#[derive(Debug, Clone)]
pub struct People {
    feed: crate::catalogue::PeopleFeed,
    reading: bool,
}

/// What a level's track list was.
#[derive(Debug)]
enum LevelTracks {
    /// An opened collection's, which go with it.
    Collection(Vec<crate::domain::Track>),
    /// The section's own, which stay in the pane and may be read again
    /// while it is away: the track that was lit, to be found again in them.
    Section(Option<Lit>),
}

/// The track under the cursor, and how many copies of it the list showed:
/// one with fewer copies may have lost the very one that was lit.
#[derive(Debug)]
pub struct Lit {
    id: crate::domain::TrackId,
    copies: usize,
}

fn copies(list: &[&crate::domain::Track], id: &crate::domain::TrackId) -> usize {
    list.iter().filter(|t| t.id == *id).count()
}

/// The favourite tracks, as a list of tracks reads them.
type Kept = Hearts<crate::domain::TrackId>;

/// What a card is ordered by: one kind to a column, so two are compared by
/// what they say.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum CardKey {
    /// Folded, as the filter reads it.
    Text(String),
    Day(Option<String>),
    /// The year, then the day within it where the service tells more.
    Year(Option<String>, Option<(u32, Option<u8>, Option<u8>)>),
    Number(u64),
}

/// The section whose sort is kept for `section`, where it has one.
fn card_list(section: sidebar::Section) -> Option<CardList> {
    match section {
        sidebar::Section::Albums => Some(CardList::Albums),
        sidebar::Section::Profiles => Some(CardList::Artists),
        sidebar::Section::Playlists => Some(CardList::Playlists),
        _ => None,
    }
}

/// The track under the cursor of `list` over `tracks`, as they are shown.
fn lit_in(
    tracks: &[crate::domain::Track],
    list: &tracklist::TrackListState,
    hearts: &Kept,
) -> Option<Lit> {
    let shown = tracklist::visible(tracks, list, hearts);
    let id = shown.get(list.selected)?.id.clone();
    let copies = copies(&shown, &id);
    Some(Lit { id, copies })
}

/// The cursor of `list` on one of the `len` rows it shows, and its window,
/// `rows` tall, over rows it has: a list may have moved under the window
/// drawn, a track put back near the top, or be shorter now than where it
/// was scrolled to, which would leave rows blank under its end. With none
/// to show it may be waiting to be read again, and is left as it was.
fn settle(list: &mut tracklist::TrackListState, len: usize, rows: usize) {
    if len == 0 {
        return;
    }
    list.clamp(len);
    list.scroll_into_view(rows);
    list.offset = list.offset.min(len.saturating_sub(rows));
}

/// The cursor of `list` on the copy of `lit` nearest its row in `tracks`,
/// or on its row, kept within them, where it is gone.
fn follow(
    tracks: &[crate::domain::Track],
    list: &mut tracklist::TrackListState,
    lit: Option<Lit>,
    hearts: &Kept,
) {
    let at = list.selected;
    let shown = tracklist::visible(tracks, list, hearts);
    let len = shown.len();
    let found = lit
        .filter(|l| copies(&shown, &l.id) >= l.copies)
        .and_then(|l| {
            let copies = shown.iter().enumerate().filter(|(_, t)| t.id == l.id);
            copies
                .min_by_key(|(row, _)| row.abs_diff(at))
                .map(|(row, _)| row)
        });
    match found {
        Some(row) => list.selected = row,
        None => list.clamp(len),
    }
}

/// The cursor of `list`, kept to the favourites among `tracks` or in the
/// order they were liked, on its row as they go from `before` to `hearts`,
/// or on the next one left where that one goes. The very row: a playlist may
/// hold a song twice. Where none showed or none is left, as on a new session
/// until they are read, on its number.
fn stay(
    tracks: &[crate::domain::Track],
    list: &mut tracklist::TrackListState,
    before: &Kept,
    hearts: &Kept,
) {
    // Any other has the same rows whatever they are.
    if !list.follows_hearts() {
        return;
    }
    let was = tracklist::visible(tracks, list, before);
    let now = tracklist::visible(tracks, list, hearts);
    let mut from_it = was.iter().skip(list.selected);
    match from_it.find_map(|row| now.iter().position(|t| std::ptr::eq(*t, *row))) {
        Some(at) => list.selected = at,
        None if now.is_empty() => {}
        None => list.clamp(now.len()),
    }
}

/// A view escape goes back to.
///
/// Opening a collection replaces what the main pane holds, and an artist
/// page can be opened from inside one — a profile, then an artist, then one
/// of their albums. Escape used to drop straight back to the sidebar's
/// section from any depth, because a single `came_from` is all one level
/// remembers. This is the level itself, pushed on the way in.
#[derive(Debug)]
pub struct Level {
    /// Which nav entry the main pane was showing. A change of section is a
    /// step in the history like any other — going back from Albums to
    /// Playlists is what the arrows are for.
    section: sidebar::Section,
    /// The search this view was opened from, if it was. Put back on the way
    /// out, so escape returns to the results rather than to the section
    /// behind them.
    search: Option<SearchState>,
    open: Option<OpenCollection>,
    artist: artistview::Open,
    song: songview::Open,
    tracks: LevelTracks,
    tracklist: tracklist::TrackListState,
    open_cards: Vec<carousel::Card>,
    open_grid: grid::GridState,
    /// The page of rows the pane showed, a genre opened from a card. It is
    /// the pane's contents rather than something drawn over it, so leaving
    /// one has to carry it or there is nothing for back or forward to come
    /// back to.
    opened_page: Option<home::HomeState>,
    /// Which list was up, when one was. The queue and the history are
    /// views of their own: back returns to them, and opening something
    /// from one is a step forward from it.
    list: Option<List>,
    /// Whether the view was still waiting on its reply when it was left,
    /// the one that fills it or a read after an edit, or has been edited
    /// since. That reply is dropped as a late one, and a playlist left
    /// still holds the tracks it had, so coming back asks again.
    awaiting: bool,
}

/// How much of the next frame the loop must write regardless of the diff.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Repaint {
    /// The diff alone.
    #[default]
    None,
    /// Every cell written again over what is up. Enough to undo a pane
    /// drawn over a cover: the image is sent again where it stands, and
    /// the screen never goes blank while the terminal takes it.
    Redraw,
    /// The screen cleared first, then every cell written.
    Wipe,
}

/// The views that open over the pane as levels of their own. One at a
/// time: two flags could both be set, and nothing but care kept them from
/// being.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// What is queued.
    Queue,
    /// What has been played.
    History,
    /// The playing track's cover over the whole screen, and the bar.
    Zen,
}

/// What the main pane is drawing, asked once and read by everything that
/// needs to know: the movement keys, the card they act on, and the
/// renderer. See [`App::showing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showing {
    /// An artist's page, which stacks card sections over a track list.
    Artist,
    /// A song's own page: what is known about it and who is credited.
    Song,
    /// The search results, on whichever tab.
    Search(searchview::Tab),
    /// A page of card rows: the home page, Explore, or a genre opened from
    /// it. Told apart from an opened collection by carrying its own heading.
    Rows,
    /// An opened collection that is a list of tracks.
    Tracks,
    /// An opened collection that carries covers, drawn as a grid.
    Cards,
    /// A view opened but not yet filled: the request is still in flight,
    /// and what comes back decides which view this becomes.
    Loading,
    /// What is queued, over whatever view it was opened from.
    Queue,
    /// What has been played, the same way.
    History,
    /// The playing track alone: its cover, its name, the bar.
    Zen,
    /// No view over it: whatever the sidebar points at.
    Section(sidebar::Section),
}

/// An internet radio station added, changed or removed on the server.
#[derive(Debug, Clone)]
pub enum StationEdit {
    Add(music::StationDraft),
    Change {
        id: String,
        draft: music::StationDraft,
    },
    Remove {
        id: String,
        name: String,
    },
}

impl StationEdit {
    /// `draft` written over the station `about`, or added where it is none.
    fn of(about: Option<String>, draft: music::StationDraft) -> StationEdit {
        match about {
            Some(id) => StationEdit::Change { id, draft },
            None => StationEdit::Add(draft),
        }
    }

    /// What the status says of it, under way or done.
    pub fn said(&self, done: bool) -> String {
        let (name, doing, did) = match self {
            StationEdit::Add(draft) => (&draft.name, "adding", "added"),
            StationEdit::Change { draft, .. } => (&draft.name, "changing", "changed"),
            StationEdit::Remove { name, .. } => (name, "removing", "removed"),
        };
        match done {
            true => format!("{name} {did}"),
            false => format!("{doing} {name}…"),
        }
    }
}

/// The one writer of the equaliser the engine reads, off and flat until
/// `apply_equalizer` puts the config's preset in. `EqualizerWriter` is
/// neither `Default` nor `Debug`, which `App` derives.
pub struct Equaliser(pub music::equalizer::EqualizerWriter);

impl Default for Equaliser {
    fn default() -> Self {
        Self(music::equalizer::EqualizerWriter::new(
            false,
            false,
            music::equalizer::Preset::Flat.curve(),
        ))
    }
}

impl std::fmt::Debug for Equaliser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Equaliser")
            .field("enabled", &self.0.enabled())
            .finish_non_exhaustive()
    }
}

/// Tracks taken out of the queue one by one, and the status line saying so.
#[derive(Debug)]
pub struct TakenOut {
    taken: Vec<crate::playback::Taken>,
    said: String,
    /// The queue as the last of them left it, in play order: one changed
    /// since, by autoplay, another album or shuffle, holds none of the
    /// places they were taken from.
    left: Vec<crate::domain::TrackId>,
}

/// What `x` took out of a playlist, and how far the service is from
/// having taken it out too.
#[derive(Debug)]
pub struct Removal {
    /// A row each: a track the playlist held twice is named twice.
    rows: Vec<crate::domain::TrackId>,
    stage: Stage,
    /// The list as it was drawn before the first of them left, which
    /// shows them again at once: the read that follows may not reach the
    /// service, and they would stay off a list that holds them.
    before: Vec<crate::domain::Track>,
}

impl Removal {
    fn held(&self) -> bool {
        matches!(self.stage, Stage::Held(_))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Stage {
    /// Kept from the service while the status line says this: `u` has
    /// only to show the rows again, where the service still has them.
    Held(String),
    /// On its way to the service.
    Sent,
    /// Taken by the service, whose next read of the playlist shows it.
    Answered,
}

/// What playback here did, counted for a Sonora Session: a count that
/// moved since it last looked is something the listener did.
#[derive(Debug, Default, Clone)]
pub struct Tally {
    pub seeks: u64,
    pub ends: u64,
    pub fails: u64,
    pub starts: u64,
    /// The track that failed last.
    pub failed: Option<crate::domain::TrackId>,
    /// A session's song the listener keeps from playing, counted as a
    /// failure once what the session asked is carried out.
    pub refused: Option<crate::domain::TrackId>,
}

#[derive(Debug, Default)]
pub struct App {
    pub should_quit: bool,
    /// A newer release offered to install, and the user's answer.
    pub release: releaseview::Release,
    /// Since when the screen has asked about it. See `take_repaint`.
    pub release_since: Option<std::time::Instant>,
    /// Text for the terminal's clipboard, which the loop writes out after
    /// the frame: a share link.
    pub clipboard: Option<String>,
    /// The share link last asked for, the one answer taken.
    pub share_asked: RequestId,
    /// The rules or the tags last asked for, the one answer a form opens
    /// on: that of an earlier `g` or `T`, come late, would replace what is
    /// being typed.
    pub form_asked: RequestId,
    pub status: Option<String>,
    /// When the status was put up, so it can be taken down again.
    ///
    /// A notice that never leaves becomes part of the furniture: it stood
    /// in the corner for the rest of the session, saying something that
    /// stopped being true minutes ago.
    pub status_since: Option<std::time::Instant>,
    /// What `x` took out of the queue, and the word of it, which `u` puts
    /// back while that word is up, as the Undo on Sonora's toast does.
    pub taken_out: Option<TakenOut>,
    /// Notices about the app rather than a session (a config problem, a
    /// scrobbler's link) told while the sign-in screen covers the status
    /// line, oldest first. Not on `status`: opening a session wipes what
    /// failed on the one before. Each is said alone once a session is up
    /// and the line is free, and stays here until it has been up its whole
    /// time: the session's first words, or its end, would otherwise put it
    /// out before anyone read it.
    pub held: std::collections::VecDeque<String>,
    pub login: login::LoginState,
    /// The path typed as the music folder that turned out to be none, for
    /// the box to open on again.
    pub folder_refused: Option<String>,
    /// Where an answer to the login prompt goes while a sign-in is running:
    /// the provider waits on the other end for the cookies or the account.
    pub login_input: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    /// The sign-in task under way, to stop when the service is left: a
    /// session it opened afterwards would be the wrong service's.
    pub login_task: Option<tokio::task::AbortHandle>,
    /// The sign-in whose prompts, session and failure are taken: none once
    /// it is cancelled or has failed, and a new one when another starts.
    pub signing_in: Option<RequestId>,
    /// The server and the user of the last sign-in that failed: the password
    /// kept is not offered for them again.
    pub refused_account: Option<crate::config::ServerConfig>,
    /// The equaliser the engine reads: a preset's curve, or flat and off.
    /// Shared with the engine, so a change reaches the output at once.
    pub equalizer: Equaliser,
    /// The sleep timer, when one is set.
    pub sleep: Option<Sleep>,
    /// Whether `0` silenced the music. The config keeps the level it comes
    /// back to, which the next start plays at.
    pub muted: bool,
    /// Nothing is loaded behind the bar, as the end of the queue leaves the
    /// last track, the end-of-track sleep timer the next, a pause a radio
    /// station, or a load that failed the one asked for: play loads it, and
    /// there is nothing to pause or seek in.
    pub unloaded: bool,
    /// What the service's player was told of the queue, where it has a use
    /// for it.
    pub sharing: sharing::Sharing,
    /// The Sonora Session the listener is in, or is starting or joining.
    pub listening: crate::listening::Listening,
    /// The `U` box, while it is up.
    pub session_box: Option<sessionview::SessionBox>,
    /// How many links to a session server were opened: what one let go of
    /// still says, as its connection drops, is not the session in hand's.
    pub session_link: u64,
    /// What playback here did, counted for the session.
    pub tally: Tally,
    /// The sections marked in the track playing, once it was asked about.
    pub skips: Option<skips::Skips>,
    /// What the service said of the songs to come, where AI music is not
    /// allowed.
    pub ai_marks: aimarks::AiFilter,
    /// Where along it the track in the bar starts, chosen and not yet said
    /// to have started: the position is still the one of the track before.
    pub starting: Option<std::time::Duration>,
    /// The track lit in the Tracks section when a view over it was left
    /// with the pane empty, to be lit again once the section is read.
    pub awaited: Option<Lit>,
    /// A setting reached the engine since the track playing was last
    /// loaded. The engine asks for it again when the change needs a load;
    /// one loaded or chosen since has the setting already, and the ask is
    /// let go.
    pub retuned: bool,
    /// The track playing once all of it is fetched, the moment to fetch
    /// the next without the two sharing the line.
    pub fetched: Option<crate::domain::TrackId>,
    /// The track lined up behind the one playing, as (playing, next). One
    /// lined up behind a track since left went with it. Kept once asked: a
    /// preload the engine refuses, or drops as it waits to restart at
    /// another quality, is not asked again until what follows changes.
    pub lined_up: Option<(crate::domain::TrackId, crate::domain::TrackId)>,
    /// When to read ahead the page of the card the cursor rests on.
    pub ahead: ahead::Ahead,
    /// How the last listen ended, which is how the next one begins. None
    /// once the music stopped there: the next is the listener's to start.
    pub left: Option<music::Cause>,
    /// The service the config names, signed in or not. `None` in a test,
    /// where nothing may sign in or out for real.
    pub provider: Option<std::sync::Arc<dyn crate::catalogue::Provider>>,
    /// The signed-in service, behind sonora's `MusicApi`.
    pub session: Option<std::sync::Arc<crate::catalogue::Session>>,
    /// The server the last session was opened on, by its address, or on Plex
    /// by its name; none on a service that has no servers of the listener's.
    /// Kept once it has expired: what plays, is queued or is open goes by the
    /// ids that server gave.
    pub signed_in_at: Option<String>,
    /// The account it was opened on, by the id the service gives it, and the
    /// name its queue is kept under. Kept as long, for the same reason.
    pub signed_in_as: Option<(String, String)>,
    /// Whether the queue that account was left with has yet to be taken up,
    /// as it has while a Sonora Session says what plays.
    pub queue_waits: bool,
    /// When that session was opened.
    pub opened_at: Option<tokio::time::Instant>,
    /// What the wall clock said then, kept on Spotify alone: sonora counts
    /// the hour its token lasts on a clock that stops while the computer
    /// sleeps.
    pub wall_clock: Option<std::time::SystemTime>,
    /// How many sessions in a row the service refused as soon as they were
    /// opened from the sign-in kept. Another sign-in starts the count over.
    pub in_vain: u32,
    /// Something a key asked for was refused with the session in hand, which
    /// is said once another is open.
    pub ask_refused: bool,
    pub sidebar: sidebar::SidebarState,
    pub tracklist: tracklist::TrackListState,
    /// What the pane lists: an opened view's tracks, or the Tracks
    /// section's own with none opened.
    pub tracks: Vec<crate::domain::Track>,
    /// The Tracks section's own, put aside while an opened view has the
    /// pane.
    pub section_tracks: Option<Vec<crate::domain::Track>>,
    /// What plays after this track. Playing from a list queues the whole
    /// list, so an album goes on rather than stopping after one track.
    pub queue: crate::playback::Queue,
    /// Whether a radio for the end of the queue is on its way. Asked once:
    /// every position tick sees the same short queue until it lands.
    pub autoplay_fetching: bool,
    /// The queue ran out before autoplay landed: what it brings has to be
    /// started, since nothing is playing that would move on to it.
    pub ran_dry: bool,
    /// What the last track to fail to load gave way to, and how many in a
    /// row had failed by then: at `FAILURE_LIMIT` the music stops.
    pub gave_way: Option<(crate::domain::TrackId, u8)>,
    /// The cards of an opened row that holds albums or playlists rather than
    /// tracks. A row of covers cannot be shown as a track list, so it gets
    /// the card grid instead — the same one the collection views use.
    pub open_cards: Vec<carousel::Card>,
    pub open_grid: grid::GridState,
    /// Whether the opened view is still waiting on the request that fills
    /// it. What is drawn while it waits is a line saying so, rather than
    /// the empty shape of the view that is coming.
    pub awaiting: bool,
    /// The views escape backs out through, outermost first. Empty when the
    /// main pane is showing a sidebar section rather than something opened
    /// from inside one.
    pub back: Vec<Level>,
    /// What going back stepped out of, so it can be stepped into again —
    /// the other half of a browser's two arrows. Cleared when the user
    /// opens something new, since that is a different branch.
    pub forward: Vec<Level>,
    /// The settings, as loaded from the config file and as the Settings
    /// view edits them.
    pub config: crate::config::Config,
    pub settings: settings::SettingsState,
    /// The outputs the system offered when the settings page last opened.
    pub outputs: Vec<settings::Output>,
    /// The server's libraries and those read, when the service has any.
    pub libraries: Option<settings::Libraries>,
    /// Which libraries the account reads, while the list Enter opened on
    /// the Library row is up. It takes the keys.
    pub library_pick: Option<librarypick::Pick>,
    /// The channels the sign-in can act as, the one in use marked.
    pub channels: Vec<music::Identity>,
    /// Which channel to go on as, while the list Enter opened on the
    /// YouTube channel row is up. It takes the keys.
    pub channel_pick: Option<channelpick::Pick>,
    /// The playlists being put in a new order, by uuid, a move at a time.
    pub reorders: std::collections::HashMap<String, Reorder>,
    /// The playlists tracks are being taken out of, by uuid. Their rows
    /// left the list drawn when `x` was pressed; the service hears once
    /// the word of it has left the status line, as Sonora writes a removal
    /// when its toast goes, and until it has answered a read of the
    /// playlist still lists them. Every read taken is the open view's
    /// latest request, which the answer stamps afresh.
    pub removing: std::collections::HashMap<String, Removal>,
    /// Whether the open view is being read again after an edit. It has
    /// what it shows, so it is not loading as `awaiting` draws it, but it
    /// is left waiting all the same.
    pub reading_again: bool,
    /// Where the settings are written. `None` in tests, which must not
    /// touch the real file — one that did left this machine on LOW.
    pub config_path: Option<std::path::PathBuf>,
    /// The settings as that file last had them, read or written: what
    /// `config` has different is what a save writes there.
    pub config_saved: crate::config::Config,
    /// How the views were last left, kept between starts apart from the
    /// settings.
    pub state: crate::state::State,
    /// Where the state is written. `None` in tests, as `config_path` is.
    pub state_path: Option<std::path::PathBuf>,
    /// What the account has favourited, by kind.
    pub favourites: Favourites,
    pub now_playing: nowplaying::NowPlaying,
    pub home: home::HomeState,
    /// The home page's rows as the service gave them, before the app adds
    /// its own among them.
    pub home_feed: Vec<crate::browse::HomeRow>,
    /// The playlists the service fills from rules, which the home page's
    /// row of stations ends with.
    pub home_smart: Vec<carousel::Card>,
    /// Explore's own rows. The same shape as the home page's, drawn by the
    /// same renderer — it is a page of card rows like any other.
    pub explore: home::HomeState,
    /// A page of rows opened from a card, a genre on Explore or on the home
    /// page, drawn in place of the section's own rows. Kept apart from
    /// them: when a genre shared Explore's place, every step back or
    /// forward had to guess which it was carrying, going forward to a genre
    /// lost the list, and one opened from the home page was never drawn.
    pub opened_page: Option<home::HomeState>,
    /// The service answered its home page with nothing -- Deezer does --
    /// so the Music page is built from the collection as it loads.
    pub home_from_collection: bool,
    /// The page of the editors' picks, where the service keeps one.
    pub picks: home::HomeState,
    /// The artist page that is open, if one is, and where the user is on it.
    pub artist: artistview::Open,
    /// The song's page that is open, if one is, and where the user is on it.
    pub song: songview::Open,
    /// Where the history is kept between runs. Set by `run` alone, so a
    /// test that plays a track writes nothing to the user's cache.
    pub history_file: Option<std::path::PathBuf>,
    /// What signs in to the servers the covers of both are on, which their
    /// files do not say.
    pub cover_keys: crate::playback::CoverKeys,
    /// The same for the queue, and where the music was in it.
    pub queue_file: Option<std::path::PathBuf>,
    /// The entry of the queue the last run left the music on, by its uid,
    /// and how far along: play goes on from there.
    pub left_at: Option<(String, std::time::Duration)>,
    /// Whether the track being loaded goes on from there: the last run
    /// counted that play.
    pub goes_on: bool,
    /// The cursor of the page after what is held of the account's plays,
    /// until that page lands.
    pub plays_next: Option<String>,
    /// Whether a page of the account's plays is being read: no other is
    /// asked for meanwhile, as their answers could land in either order.
    pub plays_reading: bool,
    /// The address of the Subsonic server sonora keeps a sign-in to, which
    /// the config may leave out, as after a sign-in made in the Sonora app,
    /// or name without its scheme. Set by `run` alone, so that no test reads
    /// the user's own sign-ins.
    pub subsonic_kept_at: Option<String>,
    /// How often each song was played, over every run.
    pub plays: crate::playback::Plays,
    pub playlists: Vec<crate::library::Playlist>,
    /// The folders the playlists are filed in, with what sits beside them
    /// at the top, as the service last listed them; none where it keeps
    /// no folders. Kept apart from `playlists`, which every view that
    /// picks a playlist reads whole.
    pub outline: Vec<crate::library::Filed>,
    /// The request reading a folder's playlists for `z`, until they are
    /// played or the listener starts a list of their own or a track of the
    /// queue, which wins.
    pub gathering: Option<RequestId>,
    /// Held by a tag write while it reads the music folders again, which
    /// would cut short the reading of another.
    pub rescans: std::sync::Arc<tokio::sync::Mutex<()>>,
    /// Each change to the folders the service took, with when it is let
    /// go, played over every reading until the reading shows it.
    pub unlisted: Vec<(std::time::Instant, crate::library::outline::Change)>,
    /// A write to the folders is with the service: one at a time, as in
    /// Sonora, since each is made against the folders as they stand.
    pub folders_writing: bool,
    /// The accounts a follow, or the end of one, is with the service for:
    /// one at a time for each, as in Sonora, so that a second press cannot
    /// overtake the first and leave the service on the other answer.
    pub follows_asked: Vec<String>,
    pub albums: Vec<crate::library::Album>,
    pub artists: Vec<crate::library::Artist>,
    /// How far the reading of what each section shows has got.
    pub readings: std::collections::HashMap<sidebar::Section, Reading>,
    /// One grid state per grid view, so moving around Albums does not disturb
    /// where the user was in Playlists.
    pub playlist_grid: grid::GridState,
    pub album_grid: grid::GridState,
    pub artist_grid: grid::GridState,
    /// The internet radio stations the server keeps, which Radio lists.
    pub stations: Vec<music::RadioStation>,
    pub station_grid: grid::GridState,
    /// What the artists followed brought out, which New releases lists.
    pub releases: crate::library::Releases,
    pub release_grid: grid::GridState,
    /// The number of the last reading asked for, and whether its answer
    /// is still awaited: the one answer taken, and until it comes no other
    /// reading is asked for.
    pub releases_asked: u64,
    pub releases_waiting: bool,
    /// New releases read for the home page's row and not told of yet: they
    /// are when their entry is gone to.
    pub releases_untold: bool,
    pub pins: Pins,
    pub palette: theme::Palette,
    /// `None` in tests and until the terminal has been probed.
    pub artwork: Option<artwork::Artwork>,
    /// Size of the main pane at the last draw. Scrolling needs to know how
    /// many cards or rows fit, which only the renderer can measure.
    pub last_main_width: u16,
    pub last_main_height: u16,
    /// What a click does where the last frame drew it.
    pub spots: mouse::Spots,
    /// While typing in a view's filter box, keys are text rather than
    /// commands — otherwise "q" quits instead of filtering.
    pub filtering: bool,
    /// The key list, on "?".
    pub showing_help: bool,
    /// How far the key list is scrolled, on a terminal too short for it.
    pub help_scroll: u16,
    /// What `/` has typed into the key list, to narrow it.
    pub help_search: help::Search,
    /// A playlist edit's question, while it is up. It takes the keys.
    pub prompt: Option<playlistedit::Prompt>,
    /// Which of a track's artists `a` opens, while the list is up. It
    /// takes the keys.
    pub artist_pick: Option<artistpick::Pick>,
    /// The tags of a track's file, while the form `T` opens is up. It
    /// takes the keys.
    pub tag_form: Option<form::TagForm>,
    /// A station being added or changed, over Radio.
    pub station_form: Option<form::StationForm>,
    /// The rules of a smart playlist, being made or changed.
    pub smart_form: Option<smartedit::SmartForm>,
    /// A text setting being typed into, while its box is up.
    pub setting_edit: Option<settings::Edit>,
    /// The lyrics, on "L".
    pub lyrics: lyricsview::Pane,
    /// The last search for them and the `lyricsview::key` it is for, to
    /// give up as the next starts, or once the track no longer has the tags
    /// it goes by. A track left without an answer is asked about again as
    /// it comes back.
    pub lyrics_task: Option<(crate::domain::TrackId, tokio::task::AbortHandle)>,
    /// The service being asked why a track failed, to give up as one is
    /// loaded: the same one started again would be taken down by the answer.
    pub why_failed: Option<tokio::task::AbortHandle>,
    /// What listeners wrote about the song playing, on "W".
    pub comments: commentsview::Pane,
    /// Where listens are reported, once the config's services are linked.
    pub scrobblers: Vec<crate::scrobble::Linked>,
    /// Where their accounts are kept between runs. Set by `run` alone, so a
    /// test that switches one off writes nothing over the user's own.
    pub scrobble_file: Option<std::path::PathBuf>,
    /// The linking under way, to stop before another starts: Last.fm and
    /// Libre.fm wait up to five minutes on the browser, holding the
    /// callback port, so a second Enter on the row found it taken and
    /// was refused until the first gave up.
    pub link_task: Option<tokio::task::AbortHandle>,
    /// The services it links that have yet to answer.
    pub linking: Vec<&'static str>,
    /// Why others were refused, until it is said.
    pub link_refusals: Vec<String>,
    /// The output being opened, by its id, to give up once another is
    /// chosen: a device may take ten seconds, and the music would move to
    /// it once it opened, over the one chosen since.
    pub output_task: Option<(Option<String>, tokio::task::AbortHandle)>,
    /// The listen in progress: the track playing, as a service files it,
    /// and as the service it came from heard it start.
    pub listen: Option<crate::scrobble::Listen>,
    /// How long the stream of a track is, as the engine said once it
    /// opened it: what a listen of it is weighed against.
    pub stream_length: Option<(crate::domain::TrackId, std::time::Duration)>,
    /// What the loop sends on: the track that started, the listens that
    /// earned a submission, what the service the track came from hears.
    pub scrobble_outbox: crate::scrobble::Outbox,
    /// The engine's spectrum, once it has started.
    pub spectrum: Option<crate::playback::Bands>,
    /// The Discord presence thread, when the config names an application,
    /// and what it was last told: the track and whether it plays.
    pub presence: Option<std::sync::mpsc::Sender<crate::presence::Presence>>,
    pub presence_shown: Option<(crate::domain::TrackId, bool)>,
    /// The covers found by name for the Discord status, where the
    /// service's own may not go.
    pub discord_covers: crate::presence::Covers,
    /// The artists' pictures the services gave for the Discord badge.
    pub discord_portraits: crate::presence::Portraits,
    /// The song last told to Discord and the session it played under,
    /// which signing in to another service leaves playing: the status
    /// goes on naming and linking it as that service's.
    pub presence_session: Option<(
        crate::domain::TrackId,
        std::sync::Arc<crate::catalogue::Session>,
    )>,
    /// When something began to play, which a Discord status without
    /// details counts from; none while nothing does.
    pub listening_since: Option<std::time::SystemTime>,
    /// What the sound server was last asked to call the stream, which
    /// volume mixers list.
    pub stream_named: Option<String>,
    /// The track the desktop was last told has started, so that a pause
    /// and a resume do not say it again.
    pub announced: Option<crate::domain::TrackId>,
    /// The Widevine module, for a service whose streams are encrypted.
    pub cdm: drmview::Cdm,
    /// The download waiting on the user's word about Google's terms.
    pub cdm_answer: Option<tokio::sync::oneshot::Sender<bool>>,
    /// The search for the module, or its download and install, to stop when
    /// the service is left: what it says would be taken for the next one's.
    pub cdm_task: Option<tokio::task::AbortHandle>,
    /// The sections `*` keeps to some of their cards: Playlists to those the
    /// service fills from rules, Albums and Profiles to the favourites.
    pub sieved: std::collections::HashSet<sidebar::Section>,
    /// What a card's place in a random order is made with, as a track list's
    /// `seed` is. Another is made when `I` asks for it.
    pub dealt: std::hash::RandomState,
    /// Which list is open over the pane, if one is.
    pub list: Option<List>,
    /// Where in the queue the user is. The selection is set to what is
    /// playing each time the view opens, since that is where the eye goes.
    pub queue_list: tracklist::TrackListState,
    /// What `e` and `E` asked to queue, oldest first, while an album or a
    /// playlist among it is still being fetched. Each goes in once all
    /// asked before it has, so the queue keeps the order things were
    /// asked for in, whichever fetch answers first.
    pub asked: std::collections::VecDeque<Asked>,
    /// Where in the history the user is, as for the queue.
    pub history_list: tracklist::TrackListState,
    /// Set when something drew over the artwork and the next frame has to
    /// be painted in full rather than diffed. See `take_repaint`.
    pub repaint: Repaint,
    /// The search box and its results, on "s".
    ///
    /// Kept apart from `filtering`, which narrows what is already on screen.
    /// Search fetches new content and replaces the pane, so sharing the one
    /// mode would mean a keystroke that sometimes filters and sometimes
    /// fires a request.
    pub search: Option<SearchState>,
    /// The playlist or album being viewed, if the user opened one. While this
    /// is set the main pane shows it rather than the sidebar's section.
    pub open: Option<OpenCollection>,
    /// How many requests have been stamped; the next is one more.
    pub requests: u64,
    /// The user's rebound keys, applied before anything else reads a
    /// keystroke. Empty unless the config names some.
    pub keymap: keymap::Keymap,
}

impl App {
    /// What the grid of `section` lists, or what is open over it. Built on
    /// demand rather than cached: a cache would be one more thing to keep in
    /// step with the data behind it. Of the records themselves, as every
    /// tick, key and frame asks, and a library holds thousands.
    fn grid_items(&self, section: sidebar::Section) -> Vec<grid::Item<'_>> {
        if let Some(id) = self.open_folder() {
            return self.in_folder(id);
        }
        if self.opened_grid() {
            return self.open_cards.iter().map(grid::Item::Card).collect();
        }
        self.section_items(section)
    }

    /// Those of them the filter box keeps: what is drawn, in the order the
    /// selection counts.
    fn kept_items(&self, section: sidebar::Section) -> Vec<grid::Item<'_>> {
        let sorted = self.in_a_sort(section);
        let filter = &self.grid_state(section).filter;
        grid::kept(self.grid_items(section), filter, sorted)
    }

    /// Whether the cards on screen are in a sort of the listener's.
    fn in_a_sort(&self, section: sidebar::Section) -> bool {
        !self.opened_grid() && self.section_sort(section).is_some()
    }

    /// Whether what is open over the section is drawn as a grid: a row of
    /// covers opened whole, or a folder or a list of people, which are one
    /// even while empty, the list once its first page is in.
    fn opened_grid(&self) -> bool {
        let listed = self.open_people().is_some() && !self.awaiting;
        let empty_one = self.open_folder().is_some() || listed;
        self.open.is_some() && (!self.open_cards.is_empty() || empty_one)
    }

    /// Which side of an account the list of people open in the pane is:
    /// those it follows, or those who follow it.
    pub fn open_people(&self) -> Option<bool> {
        match self.open.as_ref()?.target.as_ref()? {
            Collection::People { following, .. } => Some(*following),
            _ => None,
        }
    }

    /// The folder open in the pane, by its id.
    pub fn open_folder(&self) -> Option<&str> {
        match self.open.as_ref()?.target.as_ref()? {
            Collection::Folder(id) => Some(id),
            _ => None,
        }
    }

    /// The folders around the folder `id` and the folder itself, outermost
    /// first, as the service last listed them; none once it is gone.
    pub fn folder_path(&self, id: &str) -> Option<Vec<&crate::library::Folder>> {
        crate::library::outline::path(&self.outline, id)
    }

    /// What heads the view open over the section: its title, but for a
    /// folder, the folders around it and its own name, as "Moods / Calm",
    /// and for a list of people, whose it is first.
    /// A folder gone from the library keeps the name it was opened under.
    fn opened_heading(&self) -> String {
        let (title, whose) = match self.open.as_ref() {
            Some(open) => (open.title.clone(), open.subtitle.as_str()),
            None => Default::default(),
        };
        match self.open_folder() {
            Some(id) if self.folder_path(id).is_some() => self.folder_label(id),
            None if self.open_people().is_some() => format!("{whose} — {title}"),
            _ => title,
        }
    }

    /// The folder `id` by the names of the folders around it and its own,
    /// as "Moods / Calm"; nothing for one gone from the library.
    fn folder_label(&self, id: &str) -> String {
        let path = self.folder_path(id).unwrap_or_default();
        let names: Vec<&str> = path.iter().map(|folder| folder.name.as_str()).collect();
        names.join(" / ")
    }

    /// What the folder `id` holds, as its page shows it: its folders, then
    /// its playlists, each in the service's order.
    fn in_folder(&self, id: &str) -> Vec<grid::Item<'_>> {
        let Some(folder) = self.folder_path(id).and_then(|path| path.last().copied()) else {
            return Vec::new();
        };
        let mut items = self.folder_items(&folder.entries);
        let playlist = |entry: &crate::library::Filed| match entry {
            crate::library::Filed::Playlist(id) => self.playlists.iter().find(|p| p.uuid == *id),
            crate::library::Filed::Folder(_) => None,
        };
        let playlists = folder.entries.iter().filter_map(playlist);
        items.extend(playlists.map(|p| grid::Item::Playlist(p, false)));
        items
    }

    /// The cards of the folder open in the pane, where one is.
    fn opened_folder_cards(&self) -> Option<Vec<carousel::Card>> {
        let items = self.in_folder(self.open_folder()?);
        Some(items.iter().map(grid::Item::card).collect())
    }

    /// What the grid of `section` lists, whatever is open over it, in the
    /// sort it was left in.
    fn section_items(&self, section: sidebar::Section) -> Vec<grid::Item<'_>> {
        let mut items = self.section_cards(section);
        if let Some(sorting) = self.section_sort(section) {
            self.sort_cards(&mut items, sorting);
        }
        items
    }

    /// The same as the service lists them, those pinned first.
    fn section_cards(&self, section: sidebar::Section) -> Vec<grid::Item<'_>> {
        use grid::Item;
        match section {
            sidebar::Section::Playlists => {
                if self.sieved.contains(&section) {
                    // Wherever they are filed: a folder says nothing of it.
                    let smart = self.playlists_kept(|p| p.smart).into_iter();
                    return smart.map(|(p, pin)| Item::Playlist(p, pin)).collect();
                }
                let mut items = self.folder_items(&self.outline);
                let playlists = self.listed_playlists().into_iter();
                items.extend(playlists.map(|(p, pinned)| Item::Playlist(p, pinned)));
                items
            }
            sidebar::Section::Albums => {
                let hearts = &self.favourites.albums;
                let albums =
                    self.kept_by_star(section, self.listed_albums(), |a| hearts.contains(&a.id));
                albums.map(|(a, pinned)| Item::Album(a, pinned)).collect()
            }
            sidebar::Section::Profiles => {
                let hearts = &self.favourites.artists;
                let artists =
                    self.kept_by_star(section, self.listed_artists(), |a| hearts.contains(&a.id));
                artists.map(|(a, pinned)| Item::Artist(a, pinned)).collect()
            }
            sidebar::Section::Radio => self.stations.iter().map(Item::Station).collect(),
            sidebar::Section::Releases => self.releases.listed.iter().map(Item::Release).collect(),
            _ => Vec::new(),
        }
    }

    /// The playlists as Playlists lists them, after the folders, each with
    /// whether it is pinned: those pinned first, and none filed in a folder.
    pub fn listed_playlists(&self) -> Vec<(&crate::library::Playlist, bool)> {
        let filed = crate::library::outline::filed(&self.outline);
        self.playlists_kept(|p| !filed.contains(p.uuid.as_str()))
    }

    /// The playlists of the library that `keep` does, those pinned first.
    fn playlists_kept(
        &self,
        keep: impl Fn(&crate::library::Playlist) -> bool,
    ) -> Vec<(&crate::library::Playlist, bool)> {
        let listed = self.pinned_first(
            &self.playlists,
            |p, pin| matches!(pin, Favourable::Playlist(id) if *id == p.uuid),
        );
        // One that left the library left its folder at once, and keeps out
        // of the top level too while the service still lists it.
        let gone: std::collections::HashSet<&str> = (self.unlisted.iter())
            .filter_map(|(_, change)| match change {
                crate::library::outline::Change::Forget(id) => Some(id.as_str()),
                _ => None,
            })
            .collect();
        let kept =
            |(p, _): &(&crate::library::Playlist, bool)| keep(p) && !gone.contains(p.uuid.as_str());
        listed.into_iter().filter(kept).collect()
    }

    /// The folders among `entries`, in the service's order.
    fn folder_items<'a>(&'a self, entries: &'a [crate::library::Filed]) -> Vec<grid::Item<'a>> {
        // Looked up by id once a call rather than searched once a playlist:
        // every frame and key asks for these.
        let by_id: std::collections::HashMap<&str, &crate::library::Playlist> =
            (self.playlists.iter())
                .map(|p| (p.uuid.as_str(), p))
                .collect();
        let item = |folder: &'a crate::library::Folder| {
            let inside = (folder.playlists().into_iter())
                .filter_map(|id| by_id.get(id).copied())
                .collect();
            grid::Item::Folder(folder, inside)
        };
        crate::library::outline::folders(entries)
            .map(item)
            .collect()
    }

    /// The albums as Albums lists them, likewise.
    pub fn listed_albums(&self) -> Vec<(&crate::library::Album, bool)> {
        self.pinned_first(
            &self.albums,
            |a, pin| matches!(pin, Favourable::Album(id) if *id == a.id),
        )
    }

    fn listed_artists(&self) -> Vec<(&crate::library::Artist, bool)> {
        self.pinned_first(
            &self.artists,
            |a, pin| matches!(pin, Favourable::Artist(id) if *id == a.id),
        )
    }

    /// What the cards of `section` can be ordered by: as in Sonora, less what
    /// the service says of none of them. At random, or by who owns it, only
    /// where Sonora has it.
    fn card_columns(&self, section: sidebar::Section) -> Vec<CardColumn> {
        use CardColumn::{Added, Artists, Liked, Modified, Name, Owner, Random, Tracks, Year};
        // On any other service what is listed is what was liked, and the day
        // it was added says when.
        let whole = self.session.as_ref().is_some_and(|s| s.whole());
        let (albums, artists, playlists) = (&self.albums, &self.artists, &self.playlists);
        let columns = match section {
            sidebar::Section::Albums if !albums.is_empty() => vec![
                (Name, true),
                (Artists, true),
                (Year, albums.iter().any(|a| a.year.is_some())),
                (Added, albums.iter().any(|a| a.added.is_some())),
                (Liked, whole && self.favourites.albums.dated()),
                (Tracks, albums.iter().any(|a| a.track_count > 0)),
                (Random, true),
            ],
            sidebar::Section::Profiles if !artists.is_empty() => vec![
                (Name, true),
                (Added, artists.iter().any(|a| a.added.is_some())),
                (Liked, whole && self.favourites.artists.dated()),
                (Random, true),
            ],
            sidebar::Section::Playlists if !playlists.is_empty() => vec![
                (Name, true),
                (Owner, playlists.iter().any(|p| !p.creator.is_empty())),
                (Modified, playlists.iter().any(|p| p.modified.is_some())),
                (Tracks, playlists.iter().any(|p| p.track_count > 0)),
            ],
            _ => Vec::new(),
        };
        let offered = columns.into_iter().filter(|(_, offered)| *offered);
        offered.map(|(column, _)| column).collect()
    }

    /// The sort `section` is in: the one it was left in, where its cards can
    /// be ordered so on this service.
    pub fn section_sort(&self, section: sidebar::Section) -> Option<Sorting<CardColumn>> {
        let kept = self.state.cards_sort(card_list(section)?)?;
        let offered = self.card_columns(section);
        offered.contains(&kept.column).then_some(kept)
    }

    /// Put `items` in the order `sorting` asks for, under the folders and what
    /// is pinned. Only its name orders a folder, which has nothing else the
    /// columns say, as in Sonora; the pins stay in the order they were given.
    fn sort_cards(&self, items: &mut [grid::Item<'_>], sorting: Sorting<CardColumn>) {
        use grid::Item;
        let folder = |item: &Item| matches!(item, Item::Folder(..));
        let pinned = |item: &Item| match item {
            Item::Playlist(_, pinned) | Item::Album(_, pinned) | Item::Artist(_, pinned) => *pinned,
            _ => false,
        };
        let folders = items.partition_point(folder);
        let pins = items[folders..].partition_point(pinned);
        let (folders, rest) = items.split_at_mut(folders);
        let rows = match sorting.column {
            CardColumn::Name => vec![folders, &mut rest[pins..]],
            _ => vec![&mut rest[pins..]],
        };
        for rows in rows {
            match sorting.order {
                Order::Ascending => rows.sort_by_cached_key(|i| self.card_key(i, sorting.column)),
                Order::Descending => {
                    rows.sort_by_cached_key(|i| std::cmp::Reverse(self.card_key(i, sorting.column)))
                }
            }
        }
    }

    /// What `item` is ordered by in `column`.
    fn card_key(&self, item: &grid::Item<'_>, column: CardColumn) -> CardKey {
        use grid::Item::{Album, Artist, Folder, Playlist};
        let text = |text: &str| CardKey::Text(fuzzy::fold(text));
        let day = |day: Option<&str>| CardKey::Day(day.map(str::to_owned));
        let dealt = |id: &str| {
            use std::hash::BuildHasher;
            CardKey::Number(self.dealt.hash_one(id))
        };
        match (item, column) {
            (Folder(f, _), _) => text(&f.name),
            (Playlist(p, _), CardColumn::Name) => text(&p.title),
            (Playlist(p, _), CardColumn::Owner) => text(&p.creator),
            (Playlist(p, _), CardColumn::Modified) => day(p.modified.as_deref()),
            (Playlist(p, _), CardColumn::Tracks) => CardKey::Number(p.track_count.into()),
            (Album(a, _), CardColumn::Name) => text(&a.title),
            (Album(a, _), CardColumn::Artists) => text(&a.artist),
            (Album(a, _), CardColumn::Year) => {
                CardKey::Year(a.year.clone(), a.released.map(music::ReleaseDate::parts))
            }
            (Album(a, _), CardColumn::Added) => day(a.added.as_deref()),
            (Album(a, _), CardColumn::Liked) => day(self.favourites.albums.since(&a.id)),
            (Album(a, _), CardColumn::Tracks) => CardKey::Number(a.track_count.into()),
            (Album(a, _), CardColumn::Random) => dealt(&a.id),
            (Artist(a, _), CardColumn::Name) => text(&a.name),
            (Artist(a, _), CardColumn::Added) => day(a.added.as_deref()),
            (Artist(a, _), CardColumn::Liked) => day(self.favourites.artists.since(&a.id)),
            (Artist(a, _), CardColumn::Random) => dealt(&a.id),
            _ => CardKey::Number(0),
        }
    }

    /// What of `listed` the section shows: all of it, or what `hearted` keeps
    /// where `*` is on there.
    fn kept_by_star<'a, T>(
        &self,
        section: sidebar::Section,
        listed: Vec<(&'a T, bool)>,
        hearted: impl Fn(&T) -> bool,
    ) -> impl Iterator<Item = (&'a T, bool)> {
        let all = !self.sieved.contains(&section);
        (listed.into_iter()).filter(move |(item, _)| all || hearted(item))
    }

    /// `items` with those pinned first, in the order of the pins, and the
    /// rest as the service listed them; each with whether it is pinned.
    /// `pins` says whether a pin is an item's: comparing in place copies
    /// nothing, on every draw of a library of thousands.
    fn pinned_first<'a, T>(
        &self,
        items: &'a [T],
        pins: impl Fn(&T, &Favourable) -> bool,
    ) -> Vec<(&'a T, bool)> {
        let listed = self.pins.listed();
        let place = |item: &T| listed.iter().position(|pin| pins(item, pin));
        let mut placed: Vec<_> = items.iter().map(|item| (place(item), item)).collect();
        placed.sort_by_key(|(at, _)| at.unwrap_or(usize::MAX));
        placed
            .into_iter()
            .map(|(at, item)| (item, at.is_some()))
            .collect()
    }

    /// The filter text of whichever view is showing.
    pub fn filter_text(&self) -> &str {
        if self.on_artist() {
            &self.artist.tracks.filter
        } else if self.on_grid() {
            &self.grid_state(self.sidebar.section()).filter
        } else {
            &self.tracklist.filter
        }
    }

    /// Set it, and pull the selection back into what is left — a filter that
    /// shrinks the list under a stale index selects nothing at all.
    pub fn set_filter(&mut self, text: String) {
        if self.on_artist() {
            // A page's list is `top_tracks`, read through the page's own
            // state: the Tracks section's filter was written here before,
            // and the page never read it. Nor is it a grid's: with a card
            // of the page lit, that would be the section's behind it.
            self.artist.tracks.filter = text;
            let len = self.artist.page.as_ref().map_or(0, |p| {
                tracklist::visible(&p.top_tracks, &self.artist.tracks, &self.favourites.tracks)
                    .len()
            });
            self.artist.tracks.clamp(len);
        } else if self.on_grid() {
            let section = self.sidebar.section();
            self.grid_state_mut(section).filter = text;
            let len = self.grid_len();
            self.grid_state_mut(section).clamp(len);
        } else {
            self.tracklist.filter = text;
            let len = self.list_len();
            self.tracklist.clamp(len);
        }
    }

    pub fn grid_state(&self, section: sidebar::Section) -> &grid::GridState {
        // An opened row has its own selection: routing by section would move
        // the cursor in the collection view behind it instead.
        if self.opened_grid() {
            return &self.open_grid;
        }
        match section {
            sidebar::Section::Albums => &self.album_grid,
            sidebar::Section::Profiles => &self.artist_grid,
            sidebar::Section::Radio => &self.station_grid,
            sidebar::Section::Releases => &self.release_grid,
            _ => &self.playlist_grid,
        }
    }

    pub fn grid_state_mut(&mut self, section: sidebar::Section) -> &mut grid::GridState {
        if self.opened_grid() {
            return &mut self.open_grid;
        }
        self.section_grid(section)
    }

    /// The grid of `section`, whatever is open over it.
    fn section_grid(&mut self, section: sidebar::Section) -> &mut grid::GridState {
        match section {
            sidebar::Section::Albums => &mut self.album_grid,
            sidebar::Section::Profiles => &mut self.artist_grid,
            sidebar::Section::Radio => &mut self.station_grid,
            sidebar::Section::Releases => &mut self.release_grid,
            _ => &mut self.playlist_grid,
        }
    }

    /// What the selected card opens, if it opens anything: a track plays
    /// instead, and a card pointing at nothing opens nothing.
    pub fn selected_collection(&self) -> Option<Collection> {
        match self.selected_card()?.target? {
            carousel::Target::Playlist(uuid) => Some(Collection::Playlist(uuid)),
            carousel::Target::Album(id) => Some(Collection::Album(id)),
            carousel::Target::Artist(id) => Some(Collection::Artist(id)),
            carousel::Target::Page(path) => Some(Collection::Page {
                title: self.selected_card()?.title,
                path,
            }),
            carousel::Target::Track(_) => None,
            carousel::Target::Folder(id) => Some(Collection::Folder(id)),
            carousel::Target::Station(id) => Some(Collection::Station(id)),
            carousel::Target::User(id) => Some(Collection::User(id)),
            carousel::Target::People { account, following } => {
                Some(Collection::People { account, following })
            }
        }
    }

    /// The track under the selection: a list's row, or a card that plays a
    /// track rather than opening a collection.
    ///
    /// The row first. Read from the cards alone, the keys that fetch what a
    /// track does not carry -- its radio, its album, its artist -- were dead
    /// on every list: the queue, an album's tracks, a search's.
    pub fn selected_track_id(&self) -> Option<crate::domain::TrackId> {
        if let Some(track) = self.selected_track() {
            return Some(track.id);
        }
        match self.selected_card()?.target? {
            carousel::Target::Track(track) => Some(track.id),
            _ => None,
        }
    }

    /// The card the selection is on, in whichever card view is showing.
    ///
    /// The home page's carousels and the grids are both rows of cards, so
    /// enter means the same thing in both: open what the card points at.
    pub fn selected_card(&self) -> Option<carousel::Card> {
        // Whatever is drawn is what enter acts on: reading the cards under
        // the queue opened whatever the hidden page had highlighted. The
        // queue, the history and zen fall to `on_home` and `on_grid`
        // below, which read `showing` too and say no.
        match self.showing() {
            Showing::Artist => {
                let page = self.artist.page.as_ref()?;
                let lit = self.artist.lit();
                let section = lit.filter(|s| *s != artistview::Section::Tracks)?;
                let cards = artistview::cards(page, section);
                let row = &self.artist.rows[section.index()];
                return cards.get(row.selected).cloned();
            }
            // A search tab that draws cards has one too. It reuses the app's
            // own grid to draw them, so enter has to reach the same card the
            // grid has highlighted — without this it read the collection view
            // behind search and opened nothing.
            Showing::Search(tab) => {
                let state = self.search.as_ref()?;
                // Top stacks the best match, rows of cards and a track list, and
                // `top` says which of them holds the selection. Refusing the
                // whole tab left the artists and albums drawn there impossible
                // to open — enter did nothing at all.
                // None in the tracks: `selected_track` reads those.
                if tab == searchview::Tab::Top {
                    return state.lit_in_top(&state.results);
                }
                if tab.is_tracks() {
                    return None;
                }
                let items = searchview::items(&state.results, tab);
                let grid = match tab {
                    searchview::Tab::Albums => &state.albums,
                    searchview::Tab::Artists => &state.artists,
                    _ => &state.playlists,
                };
                return items.get(grid.selected).map(grid::Item::card);
            }
            _ => {}
        }
        if self.on_home() {
            let row = self.rows_on_screen().current_row()?;
            return row.cards.get(row.state.selected).cloned();
        }
        if self.on_grid() {
            let section = self.sidebar.section();
            let at = self.grid_state(section).selected;
            return self.kept_items(section).get(at).map(grid::Item::card);
        }
        None
    }

    /// What the selected card is called, for the header of the view it opens.
    ///
    /// Taken from the card the user is looking at rather than fetched again:
    /// they pressed enter on a title, and the view they land on should be
    /// headed by that same title, immediately, without waiting on a request.
    pub fn selected_identity(&self) -> Option<OpenCollection> {
        let target = self.selected_collection();
        let card = self.selected_card()?;
        Some(OpenCollection {
            title: name_of(&card),
            subtitle: card.subtitle,
            detail: card.detail,
            cover: card.cover_url,
            round_cover: card.round,
            came_from: self.sidebar.section(),
            request: RequestId::default(),
            target,
            owner: card.account,
            people: None,
        })
    }

    /// Whether the main pane is the Settings view.
    ///
    /// Read from what is drawn, not from the sidebar alone: an opened
    /// collection or a search covers the section, and the keys belong to
    /// whatever is actually on screen.
    pub fn on_settings(&self) -> bool {
        matches!(self.showing(), Showing::Section(sidebar::Section::Settings))
    }

    /// Whether the search results are what the pane is drawing. Every key
    /// and renderer asks this rather than whether a search exists: one
    /// opened over a page is on top of it, and a page opened from a result
    /// has the search under it on the stack.
    fn on_search(&self) -> bool {
        matches!(self.showing(), Showing::Search(_))
    }

    /// `view`, what is open over the section, unless a search covers it:
    /// it stays open underneath, out of sight, and the keys are for what
    /// was found.
    fn in_sight<T>(&self, view: Option<T>) -> Option<T> {
        view.filter(|_| !self.on_search())
    }

    /// Whether an artist's or album's page is what the pane is drawing.
    fn on_artist(&self) -> bool {
        self.showing() == Showing::Artist
    }

    /// How far along it the track in the bar is: where it is to start, until
    /// it has, as the position is the one of the track before it till then.
    pub fn along(&self) -> std::time::Duration {
        self.starting.unwrap_or(self.now_playing.position)
    }

    /// Whether the track in the bar is an internet radio station.
    fn plays_station(&self) -> bool {
        let playing = self.now_playing.track.as_ref();
        playing.is_some_and(|t| crate::catalogue::Session::is_station(&t.id))
    }

    /// Where a seek lands: a step along the track, short of its end, or
    /// nowhere when nothing is playing. Asked by the bar, which moves at
    /// once, and for the command to the player, so the two cannot disagree.
    pub fn seek_target(&self, forward: bool) -> Option<std::time::Duration> {
        let at = self.along();
        self.reachable(match forward {
            true => at + SEEK_STEP,
            false => at.saturating_sub(SEEK_STEP),
        })
    }

    /// `to` along the track playing, short of its end: nowhere while it is
    /// not loaded, nor in a live stream.
    pub fn reachable(&self, to: std::time::Duration) -> Option<std::time::Duration> {
        let track = self.now_playing.track.as_ref().filter(|_| !self.unloaded)?;
        // A live stream has nowhere to seek to.
        if crate::catalogue::Session::is_station(&track.id) {
            return None;
        }
        Some(short_of_end(track, to))
    }

    /// The Music page from the collection, for a service whose home page
    /// is empty. Rebuilt as each list arrives; a row keeps its place when
    /// it was already there.
    fn refresh_collection_home(&mut self) {
        if !self.home_from_collection {
            return;
        }
        let rows = [
            (
                "Playlists",
                self.playlists
                    .iter()
                    .map(carousel::playlist_card)
                    .collect::<Vec<_>>(),
            ),
            (
                "Favourite albums",
                self.albums.iter().map(carousel::album_card).collect(),
            ),
            (
                "Artists",
                self.artists.iter().map(carousel::artist_card).collect(),
            ),
        ];
        let rows = rows
            .into_iter()
            .filter(|(_, cards)| !cards.is_empty())
            .map(|(heading, cards)| home::Row {
                more: None,
                heading: heading.into(),
                kind: crate::browse::RowKind::Carousel,
                cards,
                state: carousel::CarouselState::default(),
                stations: false,
            })
            .collect();
        self.home.replace_rows(rows);
    }

    /// The playlist the edit keys act on: the one open on screen, else the
    /// one under the selection in a grid of them.
    fn playlist_in_hand(&self) -> Option<&crate::library::Playlist> {
        let open = self.in_sight(self.open.as_ref());
        let uuid = match open.and_then(|o| o.target.clone()) {
            Some(Collection::Playlist(uuid)) => uuid,
            // A folder is no playlist: what is in hand there is the card.
            Some(Collection::Folder(_)) | None => match self.selected_collection()? {
                Collection::Playlist(uuid) => uuid,
                _ => return None,
            },
            Some(_) => return None,
        };
        self.playlists.iter().find(|p| p.uuid == uuid)
    }

    /// The order the main list came in, where its service dates none of
    /// its rows: the songs page, and a playlist filled by hand. Anyone
    /// else's playlist is in its curator's order, an album never by when
    /// its songs were added.
    // shortcut: whose a playlist is comes from the library's list, as for
    // the keys that edit it, so one opened before that list is read shows
    // its dates until it is; reading ownership off the playlist itself
    // would end that.
    pub(super) fn arrival(&self) -> Option<music::Arrival> {
        let session = self.session.as_ref()?;
        match self.showing() {
            Showing::Section(sidebar::Section::Tracks) => session.arrival(false),
            Showing::Tracks => self
                .open_playlist_taking_tracks()
                .and_then(|_| session.arrival(true)),
            _ => None,
        }
    }

    /// The open playlist's id, when its tracks can be changed by hand.
    fn open_playlist_taking_tracks(&self) -> Option<String> {
        match self.open.as_ref()?.target.as_ref()? {
            Collection::Playlist(uuid)
                if self
                    .playlists
                    .iter()
                    .any(|p| &p.uuid == uuid && p.takes_tracks) =>
            {
                Some(uuid.clone())
            }
            _ => None,
        }
    }

    /// The same, for a key that changes them while they are drawn: saying
    /// why not of any other, where the key would look as if it did nothing.
    fn open_playlist_to_change(&mut self) -> Option<String> {
        // What is drawn: a search over the playlist leaves it open
        // underneath, out of sight, and its highlighted track is a result.
        if self.showing() != Showing::Tracks {
            return None;
        }
        let uuid = self.open_playlist_taking_tracks();
        let open = self.open.as_ref().and_then(|open| open.target.as_ref());
        let playlist = matches!(open, Some(Collection::Playlist(_)));
        // Whose it is is not known until the library's are read.
        if uuid.is_none() && playlist && !self.playlists.is_empty() {
            self.say(match self.playlist_in_hand().is_some_and(|p| p.owned) {
                true => "the service chooses this playlist's tracks",
                false => "not one of your playlists",
            });
        }
        uuid
    }

    /// The playlists what `P` adds can go into, as it lists them: never a
    /// playlist into itself, which would hold all its tracks twice.
    fn playlists_taking_tracks(&self) -> Vec<crate::library::Playlist> {
        let source = match &self.prompt {
            Some(playlistedit::Prompt::AddTo {
                what: playlistedit::Addable::Tracks(Queueable::Playlist(uuid)),
                ..
            }) => Some(uuid),
            _ => None,
        };
        self.playlists
            .iter()
            .filter(|p| p.takes_tracks && source != Some(&p.uuid))
            .cloned()
            .collect()
    }

    /// Write what changed in the config where it was read from, and whether
    /// that could be done. Nowhere in a test, which has no file.
    fn save_config(&mut self) -> bool {
        if let Some(path) = self.config_path.as_ref() {
            if let Err(e) = self.config.save_over(&self.config_saved, path) {
                tracing::warn!("the settings could not be saved: {e}");
                let why = format!("could not save settings: {e}");
                // Held too: the sign-in screen may be over it, or what was
                // changed have a word of its own to say in its place.
                if !self.held.contains(&why) {
                    self.held.push_back(why.clone());
                }
                self.say(why);
                return false;
            }
            self.config_saved = self.config.clone();
        }
        true
    }

    /// Write the state where it was read from, the same way.
    fn save_state(&mut self) {
        if let Some(path) = self.state_path.as_ref() {
            if let Err(e) = self.state.save(path) {
                tracing::warn!("the state could not be saved: {e}");
                self.say(format!("could not save how the views were left: {e}"));
            }
        }
    }

    /// Step `which` in the config, or what is picked on a row that waits
    /// for Enter: nothing is, back on the one in use. The output steps
    /// through the list the system gave, which the config does not hold.
    fn step_setting(&mut self, which: settings::Setting, forward: bool) {
        match which {
            settings::Setting::Service => {
                let in_use = self.config.provider.kind;
                let from = self.settings.service.unwrap_or(in_use);
                let next = settings::step_service(from, forward);
                self.settings.service = Some(next).filter(|kind| *kind != in_use);
            }
            settings::Setting::Output => {
                let in_use = &self.config.audio.output;
                let from = self.settings.output.as_ref().unwrap_or(in_use);
                let next = settings::step_output(&self.outputs, from, forward);
                self.settings.output = Some(next).filter(|id| id != in_use);
            }
            settings::Setting::ScrobbleService => {
                let service = self.session.as_ref().and_then(|s| s.service());
                settings::switch_scrobbled(&mut self.config, service);
            }
            _ => settings::cycle(&mut self.config, which, forward),
        }
    }

    /// Step the highlighted setting and write the file.
    ///
    /// Saved on the keystroke rather than on leaving the view: there is no
    /// "apply", so a setting that only lived in memory would be silently
    /// lost on quit. A write that fails says so in the status line instead
    /// of leaving the user to find out next launch.
    fn change_setting(&mut self, forward: bool) -> Option<Action> {
        let which = self.settings.current();
        self.step_setting(which, forward);
        // The libraries and the channel are the provider's to keep, picked
        // from the list Enter opens, and a service or an output is kept once
        // Enter switches to it: h and l change nothing the config holds.
        if !matches!(
            which,
            settings::Setting::Library
                | settings::Setting::Channel
                | settings::Setting::Service
                | settings::Setting::Output
        ) {
            self.save_config();
        }
        // The volume is heard now rather than on the next track: a level
        // you cannot hear yourself setting is one you set by guessing.
        match which {
            settings::Setting::Service => {
                self.say_picked_service();
                None
            }
            settings::Setting::Volume => {
                self.muted = false;
                Some(Action::SetVolume(self.volume()))
            }
            // Heard now: the engine keeps reading the shared equaliser.
            settings::Setting::Equalizer | settings::Setting::Limiter => {
                self.apply_equalizer();
                None
            }
            // Heard now, on the track playing.
            settings::Setting::Normalisation
            | settings::Setting::Gapless
            | settings::Setting::Quality => Some(Action::Retune(which)),
            // The output module reads it; the loop tells it.
            settings::Setting::MatchRate => Some(Action::SettingChanged(which)),
            // Seen now, in the queue.
            settings::Setting::Autoplay => {
                self.autoplay_changed();
                None
            }
            // The icons are already swapped -- `cycle` does that, so the row
            // shows the new set as it is chosen -- and the rest of the
            // screen picks them up on the next frame. An output is picked
            // here and opened on Enter: stepping through the list must not
            // open, and take, every device on the way.
            settings::Setting::Output
            // Its libraries and channels are picked from the list Enter opens.
            | settings::Setting::Library
            | settings::Setting::Channel
            | settings::Setting::Explicit
            // Read by the loop, which shares or gives up what waits.
            | settings::Setting::ShareFavourites(_)
            // Read at each position the engine reports.
            | settings::Setting::SponsorBlock
            // Read by the loop after each action: turned on while a track
            // plays, that track is announced at once, which shows it works.
            | settings::Setting::Notifications
            | settings::Setting::NerdFont
            // Read each time the lyrics are drawn.
            | settings::Setting::Romanized
            | settings::Setting::RomanizedFirst
            | settings::Setting::Romanize(_) => None,
            // The words in hand were picked by the last one: looked up
            // again, those of the track playing as soon as its pane shows.
            settings::Setting::LyricsFirst => {
                self.lyrics.found.clear();
                if let Some((_, search)) = self.lyrics_task.take() {
                    search.abort();
                }
                None
            }
            // What Discord shows follows now.
            settings::Setting::LocalArtwork
            | settings::Setting::DiscordName
            | settings::Setting::DiscordDisplay
            | settings::Setting::ShowPaused
            | settings::Setting::HideDetails
            | settings::Setting::ShowAlbum
            | settings::Setting::DiscordBadge
            | settings::Setting::ServiceButton
            | settings::Setting::AppButton => {
                self.presence_shown = None;
                None
            }
            // Read as a listen ends; what the scrobblers show follows now.
            settings::Setting::ScrobbleService => {
                self.show_now_playing();
                None
            }
            settings::Setting::Theme | settings::Setting::Librefm => {
                Some(Action::SettingChanged(which))
            }
            // A seed whose radio was all AI music may lead somewhere now.
            settings::Setting::Ai => {
                self.queue.forget_dead_ends();
                None
            }
            // Typed into or acted on with Enter: h and l did nothing.
            settings::Setting::LastfmKey
            | settings::Setting::LastfmSecret
            | settings::Setting::LastfmLink
            | settings::Setting::ListenbrainzToken
            | settings::Setting::ListenbrainzServer
            | settings::Setting::MalojaUrl
            | settings::Setting::MalojaKey
            | settings::Setting::TealfmHandle
            | settings::Setting::TealfmPassword
            | settings::Setting::Discord
            | settings::Setting::Proxy
            | settings::Setting::SessionServer
            | settings::Setting::ServerAddress(_)
            | settings::Setting::ServerUser(_)
            | settings::Setting::LocalFolders => None,
        }
    }

    /// Say what Enter does on the Service row: switch to the one picked, or
    /// on the one in use sign a guest in to an account, and nothing else.
    fn say_picked_service(&mut self) {
        let said = match self.settings.service {
            Some(picked) => {
                let switch = self.keymap.fill("{Enter} to switch to");
                format!("{switch} {}", picked.label())
            }
            None if self.is_guest() => self.keymap.fill("{Enter} to sign in to an account"),
            None => format!("already on {}", self.config.provider.kind.label()),
        };
        self.say(said);
    }

    /// Drop everything that belonged to the service -- the session, the
    /// lists, the queue, the view -- and stand ready to sign in to the one
    /// the config now names. What is the app's rather than the service's
    /// stays: the config, the keys, the palette, the artwork cache, the
    /// window size, shuffle and repeat, the history, the equaliser, the
    /// outputs, Discord and the scrobblers.
    fn leave_service(&mut self) {
        self.keep_queue();
        for task in self.login_task.iter().chain(&self.cdm_task) {
            task.abort();
        }
        // The music stops here: a listen it earned is filed, and the outbox
        // is carried over for the loop to send on, as it would have.
        self.settle_listen(self.now_playing.position, music::Cause::Listener);
        self.show_now_playing();
        let kept = std::mem::take(self);
        *self = App {
            config: kept.config,
            config_path: kept.config_path,
            config_saved: kept.config_saved,
            state: kept.state,
            state_path: kept.state_path,
            keymap: kept.keymap,
            palette: kept.palette,
            artwork: kept.artwork,
            release: kept.release,
            release_since: kept.release_since,
            last_main_width: kept.last_main_width,
            last_main_height: kept.last_main_height,
            queue: kept.queue.emptied(),
            history_file: kept.history_file,
            cover_keys: kept.cover_keys,
            queue_file: kept.queue_file,
            subsonic_kept_at: kept.subsonic_kept_at,
            plays: kept.plays,
            equalizer: kept.equalizer,
            presence: kept.presence,
            // What it shows, for the loop to take off: nothing plays now.
            presence_shown: kept.presence_shown,
            scrobblers: kept.scrobblers,
            scrobble_file: kept.scrobble_file,
            scrobble_outbox: kept.scrobble_outbox,
            link_task: kept.link_task,
            linking: kept.linking,
            link_refusals: kept.link_refusals,
            output_task: kept.output_task,
            held: kept.held,
            settings: kept.settings,
            outputs: kept.outputs,
            sidebar: kept.sidebar,
            // The loop remembers the last request it sent and fetches an
            // open stamped after it. A counter back at zero would stamp
            // every open on the new service below that mark, and none of
            // them would ever be fetched.
            requests: kept.requests,
            // A session goes on from one service to the next, where its
            // members each play their own.
            listening: kept.listening,
            session_link: kept.session_link,
            tally: kept.tally,
            // A write begun on the service left may still be under way.
            rescans: kept.rescans,
            repaint: Repaint::Wipe,
            ..App::default()
        };
        self.settings.forget_picks();
        match crate::catalogue::provider_for(&self.config) {
            Ok(provider) => self.provider = Some(provider),
            Err(error) => {
                tracing::error!("could not set up the provider: {error:#}");
                self.say(format!("could not set up the provider: {error:#}"));
            }
        }
        self.login = self.login_prompt();
    }

    /// What the engine is started with, from the settings.
    fn playback_options(&self) -> crate::playback::Options {
        crate::playback::Options {
            normalisation: self.config.audio.normalisation,
            gapless: self.config.audio.gapless,
            quality: self
                .session
                .as_ref()
                .map(|s| s.serves(self.config.audio.quality()))
                .unwrap_or_default(),
            equalizer: self.equalizer.0.reader(),
        }
    }

    /// Put the config's preset and limiter into the equaliser the engine
    /// reads. `off` turns it off and leaves the gains flat, so turning it
    /// back on is not a surprise.
    pub fn apply_equalizer(&mut self) {
        use music::equalizer::{Edit, Preset};
        let eq = &mut self.equalizer.0;
        eq.set_limiter(self.config.audio.limiter);
        match settings::equalizer_preset(&self.config) {
            Some(preset) => {
                eq.set_curve(preset.curve(), Edit::Replace);
                eq.set_enabled(true);
            }
            None => {
                eq.set_enabled(false);
                eq.set_curve(Preset::Flat.curve(), Edit::Replace);
            }
        }
    }

    /// The sleep timer's next step, said out loud.
    fn cycle_sleep(&mut self) {
        let now = std::time::Instant::now();
        self.sleep = match self.sleep {
            None => Some(Sleep::At {
                when: now + std::time::Duration::from_secs(SLEEP_STEPS[0] * 60),
                minutes: SLEEP_STEPS[0],
            }),
            Some(Sleep::At { minutes, .. }) => match SLEEP_STEPS.iter().find(|m| **m > minutes) {
                Some(next) => Some(Sleep::At {
                    when: now + std::time::Duration::from_secs(next * 60),
                    minutes: *next,
                }),
                None => Some(Sleep::EndOfTrack),
            },
            Some(Sleep::EndOfTrack) => None,
        };
        let said = match self.sleep {
            Some(Sleep::At { minutes, .. }) => format!("sleep in {minutes} minutes"),
            Some(Sleep::EndOfTrack) => "sleep at the end of the track".to_string(),
            None => "sleep timer off".to_string(),
        };
        self.say(said);
    }

    /// What the bar says about the sleep timer.
    fn sleep_mark(&self) -> Option<nowplaying::SleepMark> {
        match self.sleep? {
            Sleep::At { when, .. } => {
                let left = when.saturating_duration_since(std::time::Instant::now());
                Some(nowplaying::SleepMark::Minutes(left.as_secs().div_ceil(60)))
            }
            Sleep::EndOfTrack => Some(nowplaying::SleepMark::EndOfTrack),
        }
    }

    /// What the words kept under `id` are asked with, while they are those
    /// of the track playing: the query, and the service's own lyrics where
    /// it keeps any.
    pub fn lyrics_ask(
        &self,
        id: &crate::domain::TrackId,
    ) -> Option<(
        music::LyricsQuery,
        Option<std::sync::Arc<dyn music::LyricsProvider>>,
    )> {
        let session = self.session.as_ref()?;
        let playing = self.now_playing.track.as_ref();
        let track = playing.filter(|t| lyricsview::key(t) == *id)?;
        let query = lyricsview::query(track, session.slug(), session.kind());
        Some((query, session.lyrics()))
    }

    /// The search the lyrics pane is waiting on, if it is open on a track
    /// nothing has been found for yet. Marked as searching here, so the
    /// same track is not asked about on every event.
    fn lyrics_wanted(&mut self) -> Option<Action> {
        if !self.lyrics.open {
            return None;
        }
        let track = self.now_playing.track.as_ref()?;
        if lyricsview::unnamed(track) {
            return None;
        }
        let key = lyricsview::key(track);
        if !self.lyrics.wants(&key) {
            return None;
        }
        // A station names its song before it is heard, and both ask for
        // the words: the search still out for that song is left to answer.
        // Any other track's is started over, as its length may have come
        // since, which the sheets are matched by.
        let station = crate::catalogue::Session::is_station(&track.id);
        let out =
            |(of, search): &(_, tokio::task::AbortHandle)| *of == key && !search.is_finished();
        if station && self.lyrics_task.as_ref().is_some_and(out) {
            return None;
        }
        self.lyrics
            .found
            .insert(key.clone(), lyricsview::Found::Searching);
        Some(Action::LoadLyrics(key))
    }

    /// The read the comments pane waits on, open on the song playing or
    /// on the one chosen from its page. None signed out, where the pane
    /// would take the song's service for one that keeps no comments.
    fn comments_wanted(&mut self) -> Option<Action> {
        let session = self.session.as_ref()?;
        let of = self.comments.song(self.now_playing.track.as_ref());
        let of = of.map(|song| song.id.clone());
        let offering = of.as_ref().is_some_and(|id| session.offers_comments(id));
        let ask = self.comments.wanted(of.as_ref(), offering)?;
        Some(Action::ReadComments(ask))
    }

    /// Ask the sound server to call the stream after the song playing, so
    /// a volume mixer shows it, as Sonora names its own. Only PulseAudio
    /// and PipeWire, on Linux, have a name to change; elsewhere sonora
    /// does nothing with it. The last name stays while nothing plays.
    pub fn name_stream(&mut self) {
        let Some(track) = &self.now_playing.track else {
            return;
        };
        let name = match track.artist.is_empty() {
            true => format!("sonora-tui · {}", track.title),
            false => format!("sonora-tui · {} - {}", track.title, track.artist),
        };
        if self.stream_named.as_ref() == Some(&name) {
            return;
        }
        music::output::name_stream(name.clone());
        self.stream_named = Some(name);
    }

    /// Tell Discord what changed, if anything did: the track, or whether
    /// it plays. Positions are not watched -- the clock runs on its own
    /// over there -- except that a load starts it again from where the
    /// track starts, and a seek from where it landed, which
    /// `presence_shown` is cleared for. Gives the search to make for a
    /// cover the status went without.
    pub fn tell_presence(&mut self) -> crate::presence::Wanted {
        let mut wanted = crate::presence::Wanted::default();
        if self.presence.is_none() {
            // A status turned off ends the listening, as Sonora's does.
            self.listening_since = None;
            return wanted;
        }
        let key = self
            .now_playing
            .track
            .as_ref()
            .map(|t| (t.id.clone(), self.now_playing.playing));
        if key == self.presence_shown {
            return wanted;
        }
        self.presence_shown = key;
        let owner = match (&self.presence_session, &self.now_playing.track) {
            (Some((id, owner)), Some(t)) if *id == t.id => Some(owner.clone()),
            (_, t) => self.session.clone().filter(|_| t.is_some()),
        };
        self.presence_session = owner
            .clone()
            .zip(self.now_playing.track.as_ref())
            .map(|(s, t)| (t.id.clone(), s));
        let session = owner.as_deref();
        let now = std::time::SystemTime::now();
        let shown = match &self.now_playing.track {
            None => {
                self.listening_since = None;
                crate::presence::Presence::Off
            }
            Some(t) => {
                let (playing, options) = (self.now_playing.playing, &self.config.discord);
                let shown = (playing || options.show_paused) && !options.hide_details;
                let public = own_art_public(session, t);
                let (cover, search) = match shown {
                    true => status_cover(&mut self.discord_covers, t, public, options),
                    false => (None, None),
                };
                wanted.cover = search;
                let artist = t.artists.first().filter(|_| shown && public);
                let asks = options.badge == crate::config::DiscordBadge::Artist;
                let portrait = match (artist.filter(|_| asks), session) {
                    (Some(artist), Some(session)) => {
                        let key = (session.slug(), artist.id.clone());
                        let (picture, ask) = self.discord_portraits.of(&key);
                        wanted.portrait = ask.then_some(key);
                        picture
                    }
                    _ => None,
                };
                let page = session.and_then(|s| s.track_page(t));
                let pages = session.map(|s| s.artist_and_album_pages(t));
                let (artist_page, album_page) = pages.unwrap_or_default();
                let seen = crate::presence::Seen {
                    track: t,
                    playing,
                    position: self.along(),
                    cover: cover.as_deref(),
                    portrait: portrait.as_deref(),
                    page: page.as_deref(),
                    artist_page: artist_page.as_deref(),
                    album_page: album_page.as_deref(),
                    source: source(session, t),
                    since: *self.listening_since.get_or_insert(now),
                };
                crate::presence::status(seen, options, now)
            }
        };
        if let Some(sender) = &self.presence {
            let _ = sender.send(shown);
        }
        wanted
    }

    /// The track that has just started playing, to notify the desktop of
    /// when `[ui] notifications` is on; `None` once it has been said.
    pub fn track_to_announce(&mut self) -> Option<crate::notify::Notice> {
        if !self.config.ui.notifications || !self.now_playing.playing {
            return None;
        }
        let track = self.now_playing.track.as_ref()?;
        if self.announced.as_ref() == Some(&track.id) {
            return None;
        }
        self.announced = Some(track.id.clone());
        Some(crate::notify::Notice {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            cover: track.cover.clone(),
        })
    }

    /// The listen that just ended, with the bar at `played`, goes to the
    /// outbox if the time heard, seeks left out, reaches the config's
    /// share of the track. A service with a stricter rule of its own
    /// narrows it when the outbox is sent.
    ///
    /// The service the track came from hears it stop where it got to and,
    /// under the same rule and at the same moment, the listen.
    fn settle_listen(&mut self, played: Duration, left: music::Cause) {
        self.settle(played, left, false);
    }

    /// `settle_listen`, for a track the engine ran out when `ran_out`:
    /// `left` is then what moved on should it fall short of its end.
    fn settle(&mut self, played: Duration, left: music::Cause, ran_out: bool) {
        use crate::scrobble::Heard;
        // Left this close to its end, a track played out, whatever moved on.
        const NEAR_END: Duration = Duration::from_secs(3);
        let Some(mut listen) = self.listen.take() else {
            return;
        };
        let length = listen.play.duration;
        // One whose length neither the service nor its stream said played
        // out by running out. Nothing tells that from a stream that broke,
        // the rarer of the two: the engine's end names no reason, and its
        // word that the download is over comes on a break too.
        let played_out = match length.is_zero() {
            true => ran_out,
            false => played + NEAR_END >= length,
        };
        // Run out near its end, it got there, a moment after the last
        // report of where the audio was. One left near its end did not,
        // and one of no length got where the last report put it.
        let played = if ran_out && played_out && !length.is_zero() {
            length
        } else {
            played
        };
        let left = if played_out {
            music::Cause::Finished
        } else {
            left
        };
        self.left = Some(left);
        let heard = listen.heard_at(played);
        listen.follow(false, played);
        let streamed = crate::catalogue::Streamed {
            id: listen.id.clone(),
            from: listen.from.clone(),
            started: listen.play.at,
            ended: std::time::SystemTime::now(),
            played: heard,
            parts: listen.parts.finish(),
            began: listen.began,
            stopped: left,
            shuffle: listen.shuffle,
        };
        let outbox = &mut self.scrobble_outbox;
        let stopped = music::Report::Stopped;
        outbox.tell(&listen, Heard::Report(listen.id.clone(), stopped, played));
        let rule = crate::scrobble::threshold(&self.config.scrobble);
        if listen.play.earned(heard, rule) {
            outbox.tell(&listen, Heard::Played(listen.id.clone(), listen.play.at));
            if let Some(play) = listen.scrobbled(&self.config.scrobble) {
                let play = play.clone();
                outbox.finished.push(crate::scrobble::Listened {
                    play,
                    played: heard,
                    rule,
                });
            }
        }
        // After the stop, which takes the place of a move still waiting
        // only when it comes right behind it.
        outbox.tell(&listen, Heard::Streamed(streamed));
    }

    /// The track that just started is the listen in progress, and what
    /// the services show as playing now.
    fn begin_listen(&mut self) {
        use crate::scrobble::Heard;
        // A station belongs to no service, so none hears of it, and it
        // names no artist a scrobbler could file it under.
        let listened = |t: &&crate::domain::Track| !crate::catalogue::Session::is_station(&t.id);
        let Some(track) = self.now_playing.track.as_ref().filter(listened) else {
            return;
        };
        let (id, at) = (track.id.clone(), self.now_playing.position);
        let now = std::time::SystemTime::now();
        let mut listen = crate::scrobble::Listen::of(track, self.session.clone(), now);
        // What a stream said is of that load alone.
        if let Some((_, length)) = self.stream_length.take().filter(|(id, _)| *id == track.id) {
            listen.play.duration = length;
        }
        listen.told = at;
        listen.last = at;
        listen.follow(self.now_playing.playing, at);
        listen.began = self.left.unwrap_or(music::Cause::Listener);
        listen.shuffle = self.queue.shuffled();
        listen.from = self.queue.context_of(&id).cloned();
        let outbox = &mut self.scrobble_outbox;
        outbox.tell(
            &listen,
            Heard::Report(id.clone(), music::Report::Playing, at),
        );
        outbox.tell(&listen, Heard::Began(id, listen.from.clone()));
        self.listen = Some(listen);
        self.show_now_playing();
    }

    /// What the scrobblers show: the listen in progress, from where the
    /// bar is, while it plays, and nothing once the music stops.
    fn show_now_playing(&mut self) {
        let heard_start = self.listening_to_now_playing();
        let playing = self.now_playing.playing && heard_start;
        let listen = self.listen.as_ref().filter(|_| playing);
        let play = listen
            .and_then(|l| l.scrobbled(&self.config.scrobble))
            .cloned();
        let at = self.now_playing.position;
        self.scrobble_outbox.show(play.map(|play| (play, at)));
    }

    /// A pause, a resume or a seek, told to the service and shown by the
    /// scrobblers.
    fn tell_moved(&mut self) {
        let report = match self.now_playing.playing {
            true => music::Report::Playing,
            false => music::Report::Paused,
        };
        let (playing, at) = (self.now_playing.playing, self.now_playing.position);
        if let Some(listen) = &mut self.listen {
            listen.follow(playing, at);
        }
        self.tell_where(report);
        self.show_now_playing();
    }

    /// A track playing on, told to the service every ten seconds: Plex
    /// moves its playhead only when told. The others skip it. A jump back
    /// as far, which nothing else told, goes at once.
    fn tell_progress(&mut self) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(10);
        let at = self.now_playing.position;
        if self
            .listen
            .as_ref()
            .is_some_and(|l| at.abs_diff(l.told) >= EVERY)
        {
            self.tell_where(music::Report::Progress);
        }
    }

    /// `report`, told to the service at where the bar is now. Only for the
    /// track it heard start: one chosen and not started yet it has not
    /// heard of.
    fn tell_where(&mut self, report: music::Report) {
        let heard_start = self.listening_to_now_playing();
        let Some(listen) = self.listen.as_mut().filter(|_| heard_start) else {
            return;
        };
        let at = self.now_playing.position;
        listen.told = at;
        let told = crate::scrobble::Heard::Report(listen.id.clone(), report, at);
        self.scrobble_outbox.tell(listen, told);
    }

    /// The bar moved on: as far as it played, unless it jumped.
    fn hear_played(&mut self) {
        let (playing, at) = (self.now_playing.playing, self.now_playing.position);
        let heard_start = self.listening_to_now_playing();
        let Some(listen) = self.listen.as_mut().filter(|_| heard_start) else {
            return;
        };
        listen.played = listen.heard_at(at);
        listen.last = at;
        listen.follow(playing, at);
    }

    /// Whether the listen in progress is of the track playing now.
    fn listening_to_now_playing(&self) -> bool {
        let playing = self.now_playing.track.as_ref().map(|t| &t.id);
        self.listen.as_ref().is_some_and(|l| Some(&l.id) == playing)
    }

    /// A track the engine says started is a new listen, the one playing
    /// chosen again from its top included. Picked up where it was, that one
    /// goes on: a new engine -- another output, or one that takes new
    /// settings only as it starts -- says so, and so does the service's
    /// player when another of its apps resumes it here.
    fn listen_from_start(&mut self) {
        // Where the one chosen starts: the engine has yet to say it is there.
        let from = self.starting.take();
        let over = from.is_some_and(|from| from.is_zero());
        if !over && self.listening_to_now_playing() {
            if let Some(from) = from {
                self.now_playing.place(from);
            }
            return self.tell_moved();
        }
        self.now_playing.playing = true;
        // The track before this one is over, however far it
        // got: the position is still its own here.
        self.settle_listen(self.now_playing.position, music::Cause::Skipped);
        // A new stream starts at the beginning, or at the moment chosen in
        // it. Without this the previous track's position survived into the
        // new one, and if that track was the longer of the two the ratio
        // saturated and drew a full bar over a track that had barely
        // started.
        self.now_playing.place(from.unwrap_or_default());
        self.begin_listen();
    }

    /// The sleep timer going off: pause, once, and forget it.
    fn sleep_due(&mut self) -> Option<Action> {
        match self.sleep {
            Some(Sleep::At { when, .. }) if std::time::Instant::now() >= when => {
                self.sleep = None;
                self.now_playing.playing.then_some(Action::TogglePause)
            }
            _ => None,
        }
    }

    /// Put a message in the corner, and start its clock.
    ///
    /// Set through here rather than by assignment so nothing can put up a
    /// notice that has no way of coming down.
    pub fn say(&mut self, message: impl Into<String>) {
        self.status = Some(message.into());
        self.status_since = Some(std::time::Instant::now());
    }

    /// Take down the word of a wait that is over with nothing to say: the
    /// message that starts with `word`, and no other request's.
    fn end_wait(&mut self, word: &str) {
        let waits = |said: &str| said.starts_with(word);
        if self.status.as_deref().is_some_and(waits) {
            self.status = None;
            self.status_since = None;
        }
    }

    /// The page of the card the cursor rests on, read once it rested
    /// there a moment, as Sonora reads the page of the link its pointer
    /// rests on: Enter then opens it at once.
    fn look_ahead(&mut self, now: tokio::time::Instant) -> Option<Action> {
        let peek = self.resting_on();
        let session = self.session.as_deref();
        let read = self
            .ahead
            .rest(peek, now, |peek| ahead::worth(session, peek));
        read.map(Action::ReadAhead)
    }

    /// A read ahead ended, so the page that waited its turn is read.
    fn read_ahead_done(&mut self) -> Option<Action> {
        let session = self.session.as_deref();
        let now = tokio::time::Instant::now();
        let read = self.ahead.done(now, |peek| ahead::worth(session, peek));
        read.map(Action::ReadAhead)
    }

    /// The page the card under the cursor opens, where it opens one: a
    /// playlist's where the card says it holds no more than
    /// [`ahead::ROWS`] tracks, as the whole of it is read.
    fn resting_on(&self) -> Option<crate::catalogue::Peek> {
        use crate::catalogue::Peek;
        let card = self.selected_card()?;
        match card.target? {
            carousel::Target::Album(id) => Some(Peek::Album(id)),
            carousel::Target::Artist(id) => Some(Peek::Artist(id)),
            carousel::Target::Playlist(uuid) => {
                (card.tracks <= ahead::ROWS).then_some(Peek::Playlist(uuid))
            }
            _ => None,
        }
    }

    /// Whether the status line says `message` still.
    fn says(&self, message: &str) -> bool {
        self.status.as_deref() == Some(message)
    }

    /// The tracks at `rows` in play order taken out of the queue, and
    /// said, with what was taken out before them while the word of that is
    /// still up and the queue as it left it, as Sonora counts them on one
    /// toast. Where the one playing was among them, whether a track
    /// followed it, which takes its place.
    pub fn take_out(&mut self, rows: &[usize]) -> Option<bool> {
        let before = self.queue.ids();
        let mut rows = rows.to_vec();
        rows.sort_unstable();
        rows.dedup();
        let (mut taken, mut followed) = (Vec::new(), None);
        // From the last down, so each is still where its row says.
        for at in rows.into_iter().rev() {
            let Some(one) = self.queue.take(at) else {
                continue;
            };
            if one.was_playing() {
                followed = Some(at < self.queue.len());
            }
            taken.push(one);
        }
        if taken.is_empty() {
            return None;
        }
        let earlier =
            (self.taken_out.take()).filter(|out| self.says(&out.said) && out.left == before);
        let mut taken_out = earlier.map(|out| out.taken).unwrap_or_default();
        taken_out.extend(taken);
        let said = match taken_out.as_slice() {
            [only] => format!("Removed {} from the queue", only.track().title),
            all => format!("Removed {} tracks from the queue", all.len()),
        };
        let said = said + &self.keymap.fill(" · {u} to undo");
        self.say(said.clone());
        let left = self.queue.ids();
        self.taken_out = Some(TakenOut {
            taken: taken_out,
            said,
            left,
        });
        followed
    }

    /// The word of what `take_out` took, on the status line again: a
    /// track passed over on the way to the next one took the line, and `u`
    /// puts back only what the line still says.
    pub fn say_taken_out(&mut self) {
        if let Some(said) = self.taken_out.as_ref().map(|out| out.said.clone()) {
            self.say(said);
        }
    }

    /// What `take_out` took, back in the queue, while it is said.
    fn put_back_taken_out(&mut self) {
        let Some(out) = self.taken_out.take().filter(|out| self.says(&out.said)) else {
            return;
        };
        if out.left != self.queue.ids() {
            self.say("The queue changed since, so nothing was put back");
            return;
        }
        let lit = self.queue.uid_at(self.queue_list.selected);
        self.queue.put_back(out.taken);
        self.follow_queue_cursor(lit, self.queue_list.selected);
        self.status = None;
    }

    /// Say a notice about the app now, or once a session opens if the
    /// sign-in screen covers the status line.
    fn tell(&mut self, notice: String) {
        match self.session {
            Some(_) => self.say(notice),
            None => self.held.push_back(notice),
        }
    }

    /// What one account was told or keeps is not the next one's.
    fn forget_account(&mut self) {
        self.readings.clear();
        self.sieved.clear();
        // Each account's picks are its country's.
        self.picks = Default::default();
        self.releases = Default::default();
        self.release_grid = Default::default();
        self.keep_lit(|app| app.stations.clear());
        // Nor is what `x` took out of the last one's playlists, which the
        // service had yet to hear of, this one's to take out.
        self.removing.clear();
        // Nor are its stations this one's: its feed is not composed again,
        // and the row drawn of them is not one to keep the cards of.
        self.home_feed.clear();
        for row in &mut self.home.rows {
            row.stations = false;
        }
        self.home_smart.clear();
        // Nor did this one play what the last one's service lists.
        self.on_plays_loaded(false, Vec::new(), None);
    }

    /// A session is in, from a sign-in, resumed from the last run or opened
    /// again.
    fn session_opened(&mut self, session: std::sync::Arc<crate::catalogue::Session>) {
        self.settle_sign_in(&session);
        self.ahead.stop();
        let offered = [
            (sidebar::Section::Radio, session.keeps_stations()),
            (sidebar::Section::Releases, session.lists_releases()),
            (sidebar::Section::Picks, session.offers_picks()),
        ];
        let offered: Vec<_> = offered
            .into_iter()
            .filter_map(|(s, on)| on.then_some(s))
            .collect();
        self.sidebar.set_offered(&offered);
        // An ask the last session left waiting is never answered.
        self.readings.retain(|_, reading| *reading == Reading::Read);
        self.releases_waiting = false;
        self.ai_marks = Default::default();
        // So is a radio autoplay was refused as the last session expired.
        self.queue.forget_dead_ends();
        // The pins, the folders, and the playlists being read for a
        // folder's shuffle, are the account's being left.
        self.keep_lit(|app| {
            app.pins = Pins::default();
            app.outline.clear();
            app.unlisted.clear();
        });
        self.gathering = None;
        self.folders_writing = false;
        self.follows_asked.clear();
        if let Some(listen) = &mut self.listen {
            listen.go_on_in(&session);
        }
        let spotify = session.service() == Some(crate::config::ProviderKind::Spotify);
        self.wall_clock = spotify.then(std::time::SystemTime::now);
        self.opened_at = Some(tokio::time::Instant::now());
        self.cover_keys.open(session.slug());
        self.session = Some(session);
        // The answer the last session owed of the account's plays is never
        // taken.
        self.plays_reading = false;
        self.forget_moved_covers();
        self.read_open_again();
        self.favourites.forget();
        self.login_input = None;
        self.login_task = None;
        self.status = None;
        self.status_since = None;
        self.say_held();
        self.take_up_queue();
    }

    /// Signed in to the server `at` that address, or of that name. After an
    /// expiry it may not be the last one: a Plex account can have several,
    /// and another address can be typed over Jellyfin's. What the last one
    /// gave then goes as it does when a service is left, since the same ids
    /// are other songs here, or none. So does what another account left, as
    /// in Sonora: each comes back to its own queue.
    fn settle_sign_in(&mut self, session: &crate::catalogue::Session) {
        let at = session.location();
        let servers = self.signed_in_at.as_deref().zip(at.as_deref());
        let moved = servers.is_some_and(|(left, at)| !crate::config::same_server(left, at));
        let left = self.signed_in_as.as_ref();
        if moved || left.is_some_and(|(account, _)| !session.is_of(account)) {
            self.leave_service();
        }
        self.queue_waits |= self.signed_in_as.is_none();
        self.signed_in_at = at;
        self.signed_in_as = Some((session.account().to_owned(), session.signed_in_as()));
    }

    /// The server account `session` signed in to is the one the config names
    /// from here on. Jellyfin keeps a sign-in under its own name for the
    /// user, whatever was typed, an e-mail address for one: the config takes
    /// that name, or the next start would find another user's sign-in kept.
    fn settle_account(&mut self, session: &crate::catalogue::Session) {
        let server = session.service().and_then(|kind| kind.server());
        let (Some(server), Some(held)) = (server, session.connection()) else {
            return;
        };
        let named = self.config.server_mut(server);
        (named.server_emptied, named.username_emptied) = (false, false);
        if !named.is_account(&held.server, &held.username) {
            named.username = held.username;
            self.save_config();
        }
    }

    /// The view open is asked for again on the session just opened: its
    /// tracks went with the one that expired, or its fetch was what that one
    /// was refused. A page, cards or a folder already drawn stay as they are,
    /// but for a list of people with pages still to come: they were the
    /// session before's to read, so it is listed again, each account once.
    fn read_open_again(&mut self) {
        let partial = self.open.as_ref().is_some_and(|o| o.people.is_some());
        let drawn = self.artist.page.is_some() || self.song.page.is_some() || self.opened_grid();
        let drawn = drawn && !partial;
        let request = self.next_request();
        if let Some(open) = self.open.as_mut().filter(|o| !drawn && o.target.is_some()) {
            open.request = request;
            self.awaiting = true;
        }
    }

    /// Lets go of the covers a Subsonic server gave at an address it has
    /// left since, http before https for one. Such a cover's address is a
    /// request with what signs in to the account until its password is
    /// changed, and drawing the history would send it there again, in clear
    /// where it is http. The songs stay, each with no picture until it is
    /// played again from the library. Jellyfin's addresses sign in to
    /// nothing, and Plex's are all https.
    fn forget_moved_covers(&mut self) {
        use crate::config::same_address;
        let named = self.config.subsonic.server.trim();
        let kept = self.subsonic_kept_at.as_deref();
        let kept = kept.filter(|at| named.is_empty() || same_address(named, at));
        let server = kept.unwrap_or(named);
        let left = |cover: &str| match cover.split_once("/rest/getCoverArt?") {
            Some((at, _)) => !same_address(server, at),
            None => false,
        };
        let mut any = false;
        let playing = self.now_playing.track.as_mut();
        for track in self.queue.copies().chain(playing) {
            for cover in [&mut track.cover, &mut track.unsigned_cover] {
                any |= cover.take_if(|cover| left(cover)).is_some();
            }
        }
        if any {
            self.keep_history();
        }
    }

    /// The oldest held notice, when there is a session to say it on and
    /// nothing else is up.
    fn say_held(&mut self) {
        if self.status.is_some() || self.session.is_none() {
            return;
        }
        if let Some(notice) = self.held.front().cloned() {
            self.say(notice);
        }
    }

    /// Take the message down once it has been up long enough.
    ///
    /// Long enough to read twice at a glance, and short enough that it is
    /// gone before it is furniture: what it reports has already happened,
    /// and the log keeps it. One that ends in `…` reports what is still
    /// under way, and stays for its answer to take down. Not for good: an
    /// answer may never come, and a finished message ends in `…` as well
    /// where the title it ends with does.
    fn expire_status(&mut self) {
        const SHOWN_FOR: std::time::Duration = std::time::Duration::from_secs(6);
        const WAITED_FOR: std::time::Duration = std::time::Duration::from_secs(60);
        // Dark behind the question about a release, where it goes unread:
        // its time starts once that is answered.
        if self.release_asked_about().is_some() {
            self.status_since = self.status_since.map(|_| std::time::Instant::now());
        }
        let waits = (self.status.as_deref()).is_some_and(|said| said.ends_with('…'));
        let limit = if waits { WAITED_FOR } else { SHOWN_FOR };
        if self.status_since.is_some_and(|at| at.elapsed() >= limit) {
            // Read in full with a session up, a held notice is done; one
            // that ran out under the sign-in screen is said again.
            if self.session.is_some() && self.status.as_ref() == self.held.front() {
                self.held.pop_front();
            }
            self.status = None;
            self.status_since = None;
        }
        self.say_held();
    }

    /// The radio to fetch now, so the queue is never caught empty.
    ///
    /// Only with autoplay on, only when the queue is nearly out, only once
    /// per fetch, and never when the queue repeats -- it has no end to
    /// follow on from -- nor signed out, where no answer would ever end the
    /// wait for that fetch, nor of a service that has no radio. Seeded from
    /// the last track queued rather than the one playing: what follows the
    /// end of the queue is what the end of the queue sounds like. TIDAL's
    /// own "continue with similar content" does the same.
    fn autoplay_seed(&mut self) -> Option<Action> {
        /// How few tracks left is nearly out. Two: the fetch is one or two
        /// requests and a track is minutes long, and a one-track radio
        /// reply still leaves time to ask for the next.
        const LOOK_AHEAD: usize = 2;

        if !self.config.playback.autoplay
            || self.autoplay_fetching
            || self.session.is_none()
            || self.nothing_follows().is_some()
            || self
                .queue
                .coming()
                .filter(|t| self.why_blocked(t).is_none())
                .count()
                > LOOK_AHEAD
        {
            return None;
        }
        let seed = self.queue_end()?.id.clone();
        if self.queue.leads_nowhere(&seed) {
            return None;
        }
        self.autoplay_fetching = true;
        Some(Action::Autoplay { seed })
    }

    /// Shuffle turned `on` or off, mixing recommended songs in where
    /// `smart`, the queue's list staying on the row it was on.
    fn shuffle_as(&mut self, on: bool, smart: bool) -> Option<Action> {
        let lit = self.queue.uid_at(self.queue_list.selected);
        self.queue
            .set_shuffled(on, &mut crate::playback::clock_rng());
        self.queue.set_smart(smart);
        self.follow_queue_cursor(lit, self.queue_list.selected);
        self.recommendations_wanted()
    }

    /// The queue as the album or the playlist it was started from has it,
    /// its list staying on the song it was on.
    fn reset_queue(&mut self) -> Option<Action> {
        let lit = self.queue.uid_at(self.queue_list.selected);
        if !self.queue.reset(&mut crate::playback::clock_rng()) {
            self.say("nothing to put back in the queue");
            return None;
        }
        self.let_picks_go();
        // Rows may be gone from under the last of it.
        self.repaint = self.repaint.max(Repaint::Redraw);
        self.follow_queue_cursor(lit, self.queue.position());
        self.say("the queue is back as it was started");
        self.recommendations_wanted()
    }

    /// Whether the service signed in to has songs for smart shuffle, and
    /// the queue a list to mix them into.
    fn can_recommend(&self) -> bool {
        self.queue.mixable() && self.session.as_ref().is_some_and(|s| s.recommends())
    }

    /// Whether shuffle mixes recommended songs in now. Smart shuffle left
    /// on over a list it cannot mix into is a plain shuffle, and shown as
    /// one.
    pub fn shuffles_smartly(&self) -> bool {
        self.queue.mixes() && self.can_recommend()
    }

    /// Whether the song on the bar is one smart shuffle mixed in: the one
    /// the queue is on, where that is the one playing. A song started
    /// from no list plays with the queue on another.
    pub fn plays_recommended(&self) -> bool {
        let queued = self.queue.current().map(|track| &track.id);
        let playing = self.now_playing.track.as_ref().map(|track| &track.id);
        queued == playing && self.queue.recommended_at(self.queue.position())
    }

    /// The songs to ask the service for, for smart shuffle to mix in.
    fn recommendations_wanted(&mut self) -> Option<Action> {
        let draw = self.can_recommend().then(|| self.queue.draw());
        draw.flatten().map(Action::Recommend)
    }

    /// Lets autoplay ask again about the songs no radio came back for. Not
    /// with an ask still out: it is about the end the queue has with those
    /// passed over, and its answer is dropped for any other.
    fn ask_unanswered_again(&mut self) {
        if !self.autoplay_fetching {
            self.queue.forget_unanswered();
        }
    }

    /// The radio to fetch after one that brought nothing, with the queue out
    /// and no song started since: no position comes to ask for it.
    fn next_autoplay_seed(&mut self) -> Option<Action> {
        let idle = self.ran_dry && self.unloaded;
        idle.then(|| self.autoplay_seed()).flatten()
    }

    /// The last track queued that may play: what autoplay follows on from,
    /// and what a radio it asked for has to still end the queue on to be
    /// taken. Those after it that may not play are passed over, so they
    /// end nothing, and a radio that brings nothing else leaves it the end.
    /// Where autoplay found it and it led nowhere, it is the last track
    /// asked for, heard or not: `E` queues ahead of what autoplay found.
    fn queue_end(&self) -> Option<&crate::domain::Track> {
        let allowed = |t: &&crate::domain::Track| self.why_blocked(t).is_none();
        let last = self.queue.coming().filter(allowed).last();
        let end = last.or_else(|| self.queue.current())?;
        if !self.queue.leads_nowhere(&end.id) {
            return Some(end);
        }
        let mut queued = self.queue.entries().into_iter();
        let asked_for = queued.rfind(|(track, source)| {
            *source != crate::playback::Source::Autoplay && allowed(track)
        });
        asked_for.map(|(track, _)| track).or(Some(end))
    }

    /// Why this track will not play, or `None` when it will.
    ///
    /// Read rather than acted on, so a test can ask the question the player
    /// asks without a session or a network.
    pub fn why_blocked(&self, track: &crate::domain::Track) -> Option<&'static str> {
        if track.unavailable {
            return Some("not available to stream");
        }
        let allowed = track.allowed(self.config.playback.explicit);
        (!allowed).then_some("explicit content is turned off in Settings")
    }

    /// Says why `track` will not play, when it will not: what a key that
    /// would start it answers instead. Whether it said so.
    fn refused(&mut self, track: &crate::domain::Track) -> bool {
        let Some(why) = self.why_blocked(track) else {
            return false;
        };
        tracing::info!("not playing {:?}: {why}", track.title);
        self.say(format!("{} — {why}", track.title));
        true
    }

    /// The queue moved by `step`, then on past what may not play in the
    /// direction it went, as `skip_blocked` walks. True when it rests on a
    /// track that may play; otherwise it is put back where it was, on the
    /// track the bar still shows, rather than left on one that never
    /// started.
    fn move_to_playable(
        &mut self,
        forward: bool,
        step: impl FnOnce(&mut crate::playback::Queue) -> bool,
    ) -> bool {
        let from = self.queue.position();
        let rests = step(&mut self.queue) && self.skip_blocked(forward);
        if !rests {
            self.queue.jump_to(from);
        }
        rests
    }

    /// Move the queue on past tracks the user does not allow, saying why
    /// each was passed over. True when it rests on a track that may play.
    ///
    /// A refused start never finishes, so nothing moved the queue on from
    /// it: one blocked track in a radio stopped the whole evening.
    /// Every path that lands the cursor somewhere steps through here. The
    /// walk is bounded by the queue's length, since with repeat on and
    /// nothing allowed `next` never runs out.
    fn skip_blocked(&mut self, forward: bool) -> bool {
        for _ in 0..=self.queue.len() {
            let Some(track) = self.queue.current() else {
                return false;
            };
            let track = track.clone();
            if !self.refused(&track) {
                return true;
            }
            let moved = if forward {
                self.queue.next()
            } else {
                self.queue.previous()
            };
            if moved.is_none() {
                return false;
            }
        }
        false
    }

    /// Whether the next frame must be drawn in full, clearing the flag.
    ///
    /// The image protocols paint straight to the terminal and mark their
    /// cells `Skip` so ratatui leaves them alone. Anything drawn over them
    /// — the help modal — is therefore not undone by the next frame, which
    /// marks the same cells `Skip` again and writes nothing. A full repaint
    /// is the only thing that puts the artwork back.
    ///
    /// The question about a release hides every cover while it is up, so
    /// the screen is wiped as it comes and as it goes.
    pub fn take_repaint(&mut self) -> Repaint {
        let asking = self.release_asked_about().is_some();
        if self.release_since.is_some() != asking {
            self.release_since = asking.then(std::time::Instant::now);
            self.repaint = Repaint::Wipe;
        }
        std::mem::take(&mut self.repaint)
    }

    /// How many rows the queue or the history shows, for the keys to
    /// scroll by. The same count the renderer lays out.
    fn over_list_visible(&self) -> usize {
        queueview::visible_rows(self.last_main_height)
    }

    /// How many `j` presses make half a screen in whatever is showing.
    ///
    /// Each view counts its own rows: a grid moves a line of cards per
    /// press, the home page a whole row of covers, a list a row, and links
    /// a line of them. Never less than one, so the key always does
    /// something.
    fn half_page(&self) -> usize {
        let rows = if matches!(self.showing(), Showing::Queue | Showing::History) {
            self.over_list_visible()
        } else if let Some(above) = self.above_links() {
            carousel::pill_lines(self.last_main_height.saturating_sub(above))
        } else if self.on_home() {
            self.home_rows_to_land_in()
        } else if self.on_grid() {
            self.grid_geometry().1
        } else {
            self.list_visible()
        };
        (rows / 2).max(1)
    }

    /// The rows above the links the selection is among, in a page's block of
    /// them, such as Explore's genres, or in the view `o` opens on one.
    fn above_links(&self) -> Option<u16> {
        let links = || grid::links(&self.kept_items(self.sidebar.section())).is_some();
        match self.showing() {
            Showing::Cards if links() => Some(grid::header_rows_with(grid::Chrome::Full)),
            _ if self.on_home() => home::above_links(
                self.last_main_height,
                scrollbar::content_width(self.last_main_width),
                self.rows_on_screen(),
            ),
            _ => None,
        }
    }

    /// The track `R` builds a station on: the selected one, or else what
    /// is playing.
    ///
    /// The fall-back is what keeps the obvious case working: in Settings,
    /// or on a page with nothing under the cursor, nothing is selected, and
    /// continuing from what is in your ears is then the only thing the key
    /// could mean. An album, a playlist or an artist under the cursor goes
    /// first, as it does for every other key: see `radio_key`.
    pub fn track_radio(&self) -> Option<crate::domain::TrackId> {
        self.selected_track_id()
            .or_else(|| self.now_playing.track.as_ref().map(|t| t.id.clone()))
            .filter(|id| !crate::catalogue::Session::is_station(id))
    }

    /// The station built on the card under the selection, when it is an
    /// album, a playlist or an artist, and in sight.
    fn selected_collection_radio(&self) -> Option<Collection> {
        if self.list_is_covered() {
            return None;
        }
        let (seed, id) = match self.selected_collection()? {
            Collection::Album(id) => (music::RadioSeed::Album, id),
            Collection::Playlist(id) => (music::RadioSeed::Playlist, id),
            Collection::Artist(id) => (music::RadioSeed::Artist, id),
            _ => return None,
        };
        Some(Collection::CollectionRadio { seed, id })
    }

    /// Whether the main pane is already the station on this seed.
    ///
    /// A radio lists its seed first, so with the playing track selected R
    /// over it opened the same radio over itself, reloading the list and
    /// losing the place in it.
    fn radio_is_open(&self, seed: &crate::domain::TrackId) -> bool {
        let open = self.in_sight(self.open.as_ref());
        matches!(
            open.and_then(|o| o.target.as_ref()),
            Some(Collection::Radio(open)) if open == seed
        )
    }

    /// What the radio key would be named after, for the heading.
    fn track_radio_title(&self) -> String {
        self.selected_track()
            .or_else(|| self.now_playing.track.clone())
            .map(|t| t.title)
            .unwrap_or_default()
    }

    /// The artist `F` acts on: the page on screen, whatever section is
    /// selected in it, or else the artist card under the selection. The
    /// page wins because the selection inside it is a track or a record,
    /// never the artist themself.
    pub fn selected_favourable(&self) -> Option<(Favourable, String)> {
        if let Some(page) = self.in_sight(self.artist.page.as_ref()) {
            let what = match page.kind {
                crate::library::PageKind::Artist => Favourable::Artist(page.id.clone()),
                crate::library::PageKind::Album => Favourable::Album(page.id.clone()),
            };
            return Some((what, page.name.clone()));
        }
        if let Some(card) = self.selected_card() {
            if let Some(what) = self.selected_collection().and_then(Favourable::of) {
                return Some((what, name_of(&card)));
            }
        }
        // The view itself: an album opened from a card, its tracks on
        // screen, is what someone pressing F there means.
        let open = self.in_sight(self.open.as_ref())?;
        Some((self.open_favourable()?, open.title.clone()))
    }

    /// What the open view is as a favourite, when it is one. A radio is
    /// the playlist its station is, once the service has named it.
    fn open_favourable(&self) -> Option<Favourable> {
        match self.open.as_ref()?.target.clone()? {
            Collection::Radio(seed) => Some(Favourable::Playlist(
                self.favourites.radios.get(&seed)?.clone(),
            )),
            target => Favourable::of(target),
        }
    }

    /// Whether the account has this already, as far as the app knows.
    pub fn is_favourite(&self, what: &Favourable) -> bool {
        match what {
            Favourable::Artist(id) => self.favourites.artists.contains(id),
            Favourable::Album(id) => self.favourites.albums.contains(id),
            Favourable::Playlist(uuid) => self.favourites.playlists.contains(uuid),
        }
    }

    /// What pressing enter would go and fetch, and under what heading.
    ///
    /// The loop asked this in pieces — a guard, then the selected card,
    /// then the collection — and a test that filled the reply in by hand
    /// could pass while the fetch never started. It is one question now, so
    /// a test can ask exactly what the loop asks.
    pub fn what_enter_opens(&self) -> Option<Collection> {
        if !(self.on_grid() || self.on_home()) {
            return None;
        }
        self.selected_collection()
    }

    /// How many home rows the selection may land in without scrolling.
    ///
    /// The count the renderer draws, less the last one when it is cut off
    /// by the pane's edge: landing there leaves the selection half drawn
    /// and the page looking stuck, since the row it moved to is the row
    /// already at the bottom. Scrolling it up into the whole part is what
    /// the web client does, and what the card grids already did.
    fn home_rows_to_land_in(&self) -> usize {
        // The rows themselves, so the count matches what the renderer
        // draws: a track grid is taller than a carousel.
        home::rows_to_land_in(
            self.last_main_height,
            scrollbar::content_width(self.last_main_width),
            self.rows_on_screen(),
        )
    }

    /// The rows the track list's selection may land in, under whatever
    /// heads it. With a banner the header is nine rows taller, so the
    /// no-banner count let the selection run three rows below the last
    /// drawn one — off the bottom, cursor gone.
    fn list_visible(&self) -> usize {
        match self.tracklist.compact {
            true => tracklist::rows_under_compact(self.last_main_height),
            false => self.list_visible_whole(),
        }
    }

    /// The same under the whole header.
    fn list_visible_whole(&self) -> usize {
        tracklist::visible_rows_of(
            self.last_main_height,
            self.open
                .as_ref()
                .map(|o| o.cover.is_some() || o.round_cover),
            tracklist::Chrome::Full,
        )
    }

    /// The rows for its track list under its whole header and under its
    /// compact one, for [`tracklist::TrackListState::settle_under`].
    fn list_rooms(&self) -> (usize, Option<usize>) {
        let fits = self.open.is_some() && compacthead::fits(self.last_main_width);
        let compact = fits.then(|| tracklist::rows_under_compact(self.last_main_height));
        (self.list_visible_whole(), compact)
    }

    /// The track list the sort keys act on: the list on screen, or none
    /// when what is on screen is cards. The search's tracks tab has a list
    /// of its own, with its own order; so has a page -- an album is one,
    /// with its tracks in `top_tracks` rather than in `tracks`.
    fn sort_target(&mut self) -> Option<&mut tracklist::TrackListState> {
        match self.showing() {
            Showing::Tracks | Showing::Section(sidebar::Section::Tracks) => {
                Some(&mut self.tracklist)
            }
            Showing::Artist => self.on_page_tracks().then_some(&mut self.artist.tracks),
            Showing::Search(tab) => {
                let state = self.search.as_mut()?;
                state.in_tracks(tab).then_some(&mut state.tracks)
            }
            _ => None,
        }
    }

    /// The track list on screen, whose rows `v` picks: the queue and the
    /// history too, which the sort keys leave in their own order.
    fn pick_target(&mut self) -> Option<&mut tracklist::TrackListState> {
        // Under the help, a pane or a biography the list is out of sight,
        // and nothing in it is picked from there.
        if self.list_is_covered() {
            return None;
        }
        match self.showing() {
            Showing::Queue => Some(&mut self.queue_list),
            Showing::History => Some(&mut self.history_list),
            _ => self.sort_target(),
        }
    }

    /// Whether something is drawn over the main pane's list.
    fn list_is_covered(&self) -> bool {
        let panes = self.showing_help || self.lyrics.open || self.comments.open;
        let asking = self.cdm.asking() || self.release_asked_about().is_some();
        panes || asking || (self.on_artist() && self.artist.bio_open)
    }

    /// The tracks that list shows, row by row.
    fn listed_tracks(&self) -> Vec<crate::domain::Track> {
        let listed = |track: &crate::domain::Track| track.clone();
        match self.showing() {
            Showing::Queue => (self.queue.entries().iter())
                .map(|(track, _)| listed(track))
                .collect(),
            Showing::History => self.queue.history().map(listed).collect(),
            _ => self.selected_list().0,
        }
    }

    /// The rows picked in the list on screen, top down, and its tracks;
    /// no row where what is on screen is not a list of tracks.
    fn picked(&mut self) -> (Vec<usize>, Vec<crate::domain::Track>) {
        let listed = self.listed_tracks();
        let picked = self.pick_target().map(|list| list.picked_of(&listed));
        (picked.unwrap_or_default(), listed)
    }

    /// The tracks picked in the list on screen, in its order, picked no
    /// more: what a key that acts on them takes.
    fn take_picked(&mut self) -> Vec<crate::domain::Track> {
        let (picked, listed) = self.picked();
        self.let_picks_go();
        let track = |row: &usize| listed.get(*row).cloned();
        picked.iter().filter_map(track).collect()
    }

    /// The tracks a key acts on: those picked in the list on screen,
    /// picked no more, or with none picked the highlighted one.
    fn picked_or_selected(&mut self) -> Vec<crate::domain::Track> {
        let mut tracks = self.take_picked();
        if tracks.is_empty() {
            tracks.extend(self.selected_track());
        }
        tracks
    }

    /// Nothing of the list on screen picked, drawn or not, and whether
    /// anything was.
    fn let_picks_go(&mut self) -> bool {
        let Some(list) = self.pick_target().filter(|list| list.has_picks()) else {
            return false;
        };
        list.pick(&[], None);
        true
    }

    /// `v`: the highlighted row picked, or let go, and the cursor on the
    /// next, as `j` puts it there in whichever list this is. On the last
    /// it stays: on a page `j` would leave the list for the cards under
    /// it, where the keys act on a card and not on what was picked.
    fn pick_key(&mut self) -> Option<Action> {
        let listed = self.listed_tracks();
        let list = self.pick_target()?;
        list.toggle_pick(&listed);
        if list.selected + 1 >= listed.len() {
            return None;
        }
        match self.on_list_key(KeyCode::Down) {
            Some(stepped) => stepped,
            None => self.on_signed_in_key(KeyCode::Down),
        }
    }

    /// Whether a page's track list has the selection: the filter and the
    /// sort keys act on that list then, not on the Tracks section's.
    fn on_page_tracks(&self) -> bool {
        matches!(self.showing(), Showing::Artist)
            && self.artist.lit() == Some(artistview::Section::Tracks)
    }

    /// The tracks the list shows once the filter box has had its say. The
    /// keys moved through the unfiltered list, so with a filter typed the
    /// selection could walk onto tracks that were not on screen.
    fn list_len(&self) -> usize {
        tracklist::visible(&self.tracks, &self.tracklist, &self.favourites.tracks).len()
    }

    /// The cards a home row's selection may land on: the renderer draws the
    /// rows beside the scrollbar's column, so the keys count there too.
    fn home_cards_to_land_in(&self) -> usize {
        carousel::cards_to_land_in(scrollbar::content_width(self.last_main_width))
    }

    /// As [`list_len`], for the grid of the section showing.
    fn grid_len(&self) -> usize {
        self.kept_items(self.sidebar.section()).len()
    }

    /// Move the selection of the grid showing: a whole row on j/k, one card
    /// on h/l. Links wrap by their titles rather than by columns of covers:
    /// j/k go to the one below or above, as on a page of rows.
    fn grid_move(&mut self, dir: Dir) {
        let section = self.sidebar.section();
        let (cols, rows) = self.grid_geometry();
        let width = scrollbar::content_width(self.last_main_width);
        let shown = self.kept_items(section);
        let (len, at) = (shown.len(), self.grid_state(section).selected);
        let across = dir.vertical().and_then(|down| {
            let titles = grid::links(&shown)?.into_iter().map(|c| c.title.as_str());
            Some(carousel::pill_across(titles, at, down, width).unwrap_or(at))
        });
        let state = self.grid_state_mut(section);
        match across {
            Some(at) => state.selected = at,
            None => state.step(dir.forward(), dir.vertical().is_some(), len, cols, rows),
        }
    }

    /// Move the selection of the track list showing.
    fn list_move(&mut self, down: bool) {
        let (len, visible) = (self.list_len(), self.list_visible());
        self.tracklist.step(down, len, visible);
    }

    /// `j` and `k`: whichever view is drawn gets the move, asked of
    /// [`Self::showing`] so a view under another never takes the keys.
    fn move_vertical(&mut self, dir: Dir) {
        let down = dir == Dir::Down;
        match self.showing() {
            Showing::Section(sidebar::Section::Settings) => {
                if down {
                    self.settings.next();
                } else {
                    self.settings.previous();
                }
            }
            Showing::Search(_) => self.search_move(dir),
            Showing::Artist => self.artist_move(dir),
            Showing::Song => self.song.step(down),
            _ if self.on_grid() => self.grid_move(dir),
            _ => self.list_move(down),
        }
    }

    /// `h` and `l`, the same way: a setting's value, a grid's card, or a
    /// home row's card. Nothing lies sideways in any other view, and the
    /// rows of the page under one are out of sight.
    fn move_horizontal(&mut self, dir: Dir) -> Option<Action> {
        let right = dir == Dir::Right;
        if self.on_settings() {
            return self.change_setting(right);
        }
        if self.on_grid() {
            self.grid_move(dir);
            return None;
        }
        if !self.on_home() {
            return None;
        }
        let visible = self.home_cards_to_land_in();
        if let Some(row) = self.rows_on_screen_mut().current_row_mut() {
            let len = row.cards.len();
            row.state.step(right, len, visible);
        }
        None
    }

    /// How far back the arrows go.
    ///
    /// Every move through the nav is a step, so a session spent walking the
    /// sidebar would otherwise grow this without end. Fifty is further back
    /// than anyone retraces by hand, and the oldest is what is dropped.
    const HISTORY: usize = 50;

    /// Put a level on the back stack, dropping the oldest past `HISTORY`.
    fn remember(&mut self, level: Level) {
        self.back.push(level);
        if self.back.len() > Self::HISTORY {
            self.back.remove(0);
        }
    }

    /// What the main pane holds right now, taken out of it.
    fn take_level(&mut self) -> Level {
        // The rows that arrived at the end of the home page while it was
        // looked at go to its top as it is left.
        if self.home_in_view() {
            self.compose_home_seen(false);
        }
        // A list that was up goes onto the level, so back brings it back.
        // Its rows drew covers into cells the image protocols mark `Skip`,
        // which the next frame writes nothing over: a full paint.
        if self.list.is_some() {
            self.repaint = Repaint::Wipe;
        }
        self.settings.forget_picks();
        // An opened view's tracks go with it, but the Tracks section's own
        // do not: they are the section's contents, read again in place, and
        // taking them left it empty until they were -- the same reason
        // Explore's own rows stay behind.
        let tracks = match self.uncover_section() {
            Some(tracks) => LevelTracks::Collection(tracks),
            None => LevelTracks::Section(self.lit().or_else(|| self.awaited.take())),
        };
        // A folder's cards stay the library's: the one lit goes with the
        // level, to be found among them again.
        if let Some(held) = self.opened_folder_cards() {
            self.open_grid.follow(&held, &[]);
        }
        Level {
            section: self.sidebar.section(),
            list: self.list.take(),
            // Both taken: what was waiting is the view's, not the next one's.
            awaiting: std::mem::take(&mut self.awaiting) | std::mem::take(&mut self.reading_again),
            // Taken, not cloned: a search left open would draw over the
            // view being opened, which is what made the Albums and Profils
            // tabs look as though enter did nothing at all.
            search: self.search.take(),
            open: self.open.take(),
            artist: std::mem::take(&mut self.artist),
            song: std::mem::take(&mut self.song),
            tracks,
            tracklist: std::mem::take(&mut self.tracklist),
            open_cards: std::mem::take(&mut self.open_cards),
            open_grid: std::mem::take(&mut self.open_grid),
            // Explore's own list is not taken: it is the section's
            // contents, and emptying it here made arriving back on Explore
            // fetch the page it already had.
            opened_page: self.opened_page.take(),
        }
    }

    /// Put a level back into the main pane.
    fn restore_level(&mut self, level: Level) {
        self.sidebar.select(level.section);
        self.search = level.search;
        self.open = level.open;
        self.artist = level.artist;
        self.song = level.song;
        self.tracklist = level.tracklist;
        self.open_cards = level.open_cards;
        self.open_grid = level.open_grid;
        // An artist's singles opened whole may have been read on while
        // the grid was away.
        self.follow_singles();
        // What a folder holds may have changed since it was left: the
        // playlist opened from it may be deleted.
        if let Some(held) = self.opened_folder_cards() {
            self.open_grid.follow(&[], &held);
        }
        self.list = level.list;
        self.awaiting = level.awaiting;
        // Left before its reply landed: that reply was dropped as a late
        // one, so the view is stamped afresh and the loop asks again.
        if level.awaiting {
            let request = self.next_request();
            if let Some(open) = self.open.as_mut().filter(|o| o.target.is_some()) {
                open.request = request;
            }
        }
        // Back onto a list: its rows go over covers the view being left
        // drew, in cells the diff never writes.
        if self.list.is_some() {
            self.repaint = Repaint::Wipe;
        }
        self.opened_page = level.opened_page;
        match level.tracks {
            // Another view of the playlist may have had rows taken out of
            // it since, which this one's list still holds.
            LevelTracks::Collection(tracks) => {
                let tracks = match self.open.as_ref() {
                    Some(open) => self.not_taken_out(open, tracks),
                    None => tracks,
                };
                self.cover_section(tracks);
            }
            // Gone with an expired session, they are read again: the track
            // that was lit is lit again once they are.
            LevelTracks::Section(lit) if self.tracks.is_empty() => self.awaited = lit,
            LevelTracks::Section(lit) => self.find_again(lit),
        }
    }

    /// The pane given to an opened view, which lists `tracks`: the Tracks
    /// section's own are put aside until it is left.
    fn cover_section(&mut self, tracks: Vec<crate::domain::Track>) {
        self.section_tracks = Some(std::mem::replace(&mut self.tracks, tracks));
    }

    /// The Tracks section's own back in the pane in place of an opened
    /// view's, which are handed back; none where no view has it. They are
    /// read again as the section is gone to, for a track starred in that
    /// view, unless they are being read.
    fn uncover_section(&mut self) -> Option<Vec<crate::domain::Track>> {
        let own = self.section_tracks.take()?;
        if self.readings.get(&sidebar::Section::Tracks) == Some(&Reading::Read) {
            self.readings.remove(&sidebar::Section::Tracks);
        }
        Some(std::mem::replace(&mut self.tracks, own))
    }

    /// Step back one view, returning whether there was one to step to.
    ///
    /// What escape does, and the back arrow: the view stepped out of goes
    /// on the forward stack so it can be stepped into again.
    fn go_back(&mut self) -> bool {
        let Some(level) = self.back.pop() else {
            return false;
        };
        let leaving = self.take_level();
        self.forward.push(leaving);
        self.restore_level(level);
        true
    }

    /// Step into the view that going back stepped out of.
    fn go_forward(&mut self) -> bool {
        let Some(level) = self.forward.pop() else {
            return false;
        };
        let leaving = self.take_level();
        self.remember(leaving);
        self.restore_level(level);
        true
    }

    /// Move to the next or previous nav entry, closing whatever is open
    /// over it.
    ///
    /// Without the closing, J and K moved the nav and the opened view
    /// stayed on top — the keys looked like they did nothing at all. The
    /// view goes on the history, so back returns to it.
    fn go_to_section(&mut self, down: bool) {
        let shown = self.sidebar.shown();
        let end = if down { shown.last() } else { shown.first() };
        if end.is_some_and(|end| self.showing() == Showing::Section(*end)) {
            return; // Nowhere further and nothing to close: no step to record.
        }
        self.leave_for_a_new_place();
        if down {
            self.sidebar.next();
        } else {
            self.sidebar.previous();
        }
    }

    /// Record where the user is and clear the pane, ready for somewhere
    /// else.
    ///
    /// The clearing is what taking the level does: an opened album left on
    /// top of a change of section made J and K look like they did nothing.
    /// Going somewhere new is a branch, so what was ahead is dropped.
    fn leave_for_a_new_place(&mut self) {
        let level = self.take_level();
        self.remember(level);
        self.forward.clear();
    }

    /// Take the pane for a view opened from inside another, and remember
    /// what it replaced.
    ///
    /// Every "open something" did this by hand, and the four copies had
    /// drifted: one forgot to push a level at all, so back and escape had
    /// nothing to pop and the view it opened could not be left; one cleared
    /// the artist page it covered and two did not; one reset the track list
    /// by its selection alone, leaving the filter and the offset behind.
    /// One place now, so a view opened from anywhere leaves the same state
    /// behind it.
    ///
    /// `cards` is the covers an opened row carries, empty for a list of
    /// tracks -- which is also what says whether the pane draws a grid.
    fn open_view(&mut self, identity: Option<OpenCollection>, cards: Vec<carousel::Card>) {
        // Read before the level is put away: `push_level` takes the cards
        // with it, and an identity read off the card underneath is gone by
        // then. Callers hand it in for the same reason.
        self.push_level();
        self.open = identity.map(|mut open| {
            open.request = self.next_request();
            open
        });
        // Nothing has arrived yet. Without this the pane drew whatever the
        // opened view would eventually be -- an empty track list, columns
        // and filter box and all -- for as long as the request took, which
        // read as a broken view rather than as one still loading. Cards
        // handed in here are already the content, so those are not waiting.
        self.awaiting = cards.is_empty();
        self.open_cards = cards;
        self.open_grid = grid::GridState::default();

        // A page from the last artist would show under the new one's name
        // until its own reply arrived.
        self.artist.page = Default::default();

        // The opened view is what the user is now looking at, so it gets
        // the keys. Leaving focus on the view behind it made the new one
        // impossible to move around in.
        self.cover_section(Vec::new());
        self.tracklist = tracklist::TrackListState::default();
    }

    /// The heading-only identity most opens carry: a title and nothing else.
    /// Take the pane for a collection a key asked for, under its name.
    ///
    /// An artist opens into a moment of the collection view before their
    /// page arrives, so their cover -- when there is one -- is round there.
    /// Take the pane for `target`, headed by what the row knows of it.
    ///
    /// The target is what the loop fetches once the view is open. `None`
    /// when the row carries no id: the track is fetched first, and what it
    /// names arrives as `OpenTarget` and fills the target in.
    fn open_for(
        &mut self,
        target: Option<Collection>,
        round: bool,
        title: String,
        subtitle: String,
        cover: Option<String>,
    ) {
        let mut identity = self.heading_only(title);
        if let Some(open) = identity.as_mut() {
            open.subtitle = subtitle;
            open.cover = cover;
            open.round_cover = round;
            open.target = target;
        }
        self.open_view(identity, Vec::new());
    }

    /// A request id no reply has carried yet.
    fn next_request(&mut self) -> RequestId {
        self.requests += 1;
        RequestId(self.requests)
    }

    /// Whether what `target` opens, headed `title`, is already on screen
    /// or on its way.
    ///
    /// `c` on a track inside its own album opened the album again, and
    /// each press stacked a level: seven presses on a single were eight
    /// steps back out. A key that would open what is showing does nothing.
    /// A view still loading counts: `a` held down on an artist's row
    /// opened their page once per repeat, each a level and a request.
    fn already_showing(&self, target: &Collection, title: &str) -> bool {
        // A view is told by its target alone, never by its heading: an
        // album is often named as its artist, a playlist or a row as an
        // album, a title track as both.
        let open = self.in_sight(self.open.as_ref());
        let page = self.in_sight(self.artist.page.as_ref());
        let whose = self.in_sight(self.opened_page.as_ref());
        let whose = whose.and_then(|page| Some(&page.account.as_ref()?.id));
        open.and_then(|open| open.target.as_ref()) == Some(target)
            || matches!(target, Collection::User(id) if whose == Some(id))
            || page.is_some_and(|page| page_shows(page, target, title))
    }

    fn heading_only(&self, title: String) -> Option<OpenCollection> {
        Some(OpenCollection {
            title,
            subtitle: String::new(),
            detail: String::new(),
            cover: None,
            round_cover: false,
            came_from: self.sidebar.section(),
            request: RequestId::default(),
            target: None,
            owner: None,
            people: None,
        })
    }

    /// As [`heading_only`], with the artwork of whatever it was opened from.
    ///
    /// A radio is a mix, and a mix has a cover -- checked against a real
    /// response. Opened by a key rather than by enter, it had nowhere to
    /// take one from and the page came up with a blank square where every
    /// other opened view has a picture.
    ///
    /// The station goes in as the target, which is what the loop fetches.
    fn heading_with_cover(
        &self,
        station: Collection,
        title: String,
        cover: Option<String>,
        round: bool,
    ) -> Option<OpenCollection> {
        Some(OpenCollection {
            title,
            subtitle: String::new(),
            detail: String::new(),
            cover,
            round_cover: round,
            came_from: self.sidebar.section(),
            request: RequestId::default(),
            target: Some(station),
            owner: None,
            people: None,
        })
    }

    /// Remember what the main pane holds, so escape can put it back.
    ///
    /// The opened collection stays behind as well as going onto the stack:
    /// what is being opened is read off the card of the view above it, and
    /// that view's own identity is what heads it until its reply lands.
    fn push_level(&mut self) {
        let open = self.open.clone();
        let level = self.take_level();
        self.remember(level);
        self.open = open;
        // A new branch: what was ahead is no longer reachable, the same as
        // following a link after going back in a browser.
        self.forward.clear();
    }

    /// Back to the sidebar's section: nothing opened over it.
    fn clear_open(&mut self) {
        if let Some(open) = self.open.take() {
            self.sidebar.select(open.came_from);
        }
        self.uncover_section();
        self.tracklist = tracklist::TrackListState::default();
        // An opened row's cards go with it, or the next view drawn would
        // show the last row's contents.
        self.open_cards.clear();
        self.open_grid = grid::GridState::default();
        self.artist.page = None;
        self.song = songview::Open::default();
    }

    /// Columns and visible rows of the current grid, measured from the pane
    /// the renderer last drew into.
    ///
    /// The same count, and the same rows of chrome above the cards, that the
    /// renderer draws with. Keeping a second copy of this arithmetic let the
    /// two disagree, and the keys reached cards that were never drawn.
    fn grid_geometry(&self) -> (usize, usize) {
        grid::geometry_with(
            self.last_main_width,
            self.last_main_height,
            self.grid_shape(self.sidebar.section()),
            grid::Chrome::Full,
        )
    }

    /// How a section's grid is drawn: Playlists and Albums as a list when
    /// `v` asked for one, cards otherwise. One place, so the renderer and
    /// the keys cannot disagree.
    fn grid_shape(&self, section: sidebar::Section) -> grid::Shape {
        let listable = matches!(
            section,
            sidebar::Section::Playlists | sidebar::Section::Albums
        );
        let opened = self.opened_grid();
        match self.state.cards == crate::state::CardLayout::List && listable && !opened {
            true => grid::Shape::List,
            false => grid::Shape::Cards(self.grid_lines(section)),
        }
    }

    /// Lines of text under a section's covers, which decides how tall a
    /// card is. One place, so the renderer and the keys cannot disagree.
    fn grid_lines(&self, section: sidebar::Section) -> u16 {
        // The rail under an opened album is records too.
        if self.opened_grid() {
            return 3;
        }
        match section {
            // Three: the artist or the creator, then the year or the count,
            // or the day a release came out.
            sidebar::Section::Playlists | sidebar::Section::Albums | sidebar::Section::Releases => {
                3
            }
            // The station, and the host of its website or its stream.
            sidebar::Section::Radio => 2,
            _ => 1,
        }
    }

    /// What the main pane is actually drawing.
    ///
    /// Three places used to work this out for themselves -- the movement
    /// keys, the card the keys act on, and the renderer -- each with its own
    /// chain of `if`s in the same order. They agreed until they did not: a
    /// genre page set `open`, which the renderer read as an opened
    /// collection and drew as an empty track list, while the keys still
    /// thought they were on a page of rows. Asked once here, the three
    /// cannot drift apart again.
    ///
    /// The order is what is drawn over what: an artist page and a search
    /// cover whatever is behind them, an opened collection covers the
    /// section, and the section is what is left.
    pub(super) fn showing(&self) -> Showing {
        // The box opened over a page is on top of it: `s` on an album put
        // the box under the album, which stayed drawn and kept the keys.
        // A page opened from a result is the other way round, and the
        // stack keeps them apart then: the search goes onto the level.
        if let Some(state) = self.search.as_ref() {
            return Showing::Search(searchview::Tab::from_index(state.tab));
        }
        if self.artist.page.is_some() {
            return Showing::Artist;
        }
        if self.song.page.is_some() {
            return Showing::Song;
        }
        // A list is a level of its own: opening anything from it puts it on
        // the stack and takes it off the screen, so while it shows it is
        // the top -- only the search box, which is not a level, opens over
        // it, and closes back onto it.
        match self.list {
            Some(List::Queue) => return Showing::Queue,
            Some(List::History) => return Showing::History,
            Some(List::Zen) => return Showing::Zen,
            None => {}
        }
        // A page of rows opened from a card, on Explore or the home page:
        // drawn by the rows renderer under its own heading, and driven by
        // the keys as the page of rows it is. It carries no `open` --
        // setting one handed the pane to the collection view, which drew an
        // empty track list.
        if self.opened_page.is_some() {
            return Showing::Rows;
        }
        if self.open.is_some() {
            // Still waiting on the request that fills it. What arrives
            // decides which view this becomes -- a genre is a page of rows,
            // an album a list of tracks -- so until it does, neither shape
            // is drawn. The empty one used to be, columns and filter box
            // and all, which read as a broken view rather than a loading
            // one.
            // Cards already in hand are the content, whatever the flag
            // says: a view that has something to draw is not waiting.
            if self.awaiting && !self.opened_grid() && self.tracks.is_empty() {
                return Showing::Loading;
            }
            // An opened collection is a list of tracks, or a grid when it
            // carries covers.
            return if self.opened_grid() {
                Showing::Cards
            } else {
                Showing::Tracks
            };
        }
        Showing::Section(self.sidebar.section())
    }

    /// Whether the main pane is currently a card grid, which decides what the
    /// movement keys mean: a grid moves by rows, a table by lines.
    pub fn on_grid(&self) -> bool {
        // Whatever the sidebar still points at, what is drawn wins. Reading
        // the section alone left j and k driving the view behind the one on
        // screen — a selection nobody could see. Twice: once for an opened
        // album, once for search.
        match self.showing() {
            // An artist page's card sections are grids; its track list is not.
            Showing::Artist => self
                .artist
                .lit()
                .is_some_and(|s| s != artistview::Section::Tracks),
            // Top is a grid while the selection is on one of its card rows
            // and a list while it is in the tracks — the keys follow what is
            // highlighted, not what the tab is called.
            Showing::Search(searchview::Tab::Top) => self
                .search
                .as_ref()
                .is_some_and(|s| s.top != searchview::TopSection::Tracks),
            Showing::Search(tab) => !tab.is_tracks(),
            Showing::Cards => true,
            // Nothing to move around in until the reply lands. The queue
            // is a list, and drives its own cursor.
            Showing::Tracks
            | Showing::Song
            | Showing::Rows
            | Showing::Loading
            | Showing::Queue
            | Showing::History
            | Showing::Zen => false,
            Showing::Section(section) => matches!(
                section,
                sidebar::Section::Playlists
                    | sidebar::Section::Albums
                    | sidebar::Section::Profiles
                    | sidebar::Section::Radio
                    | sidebar::Section::Releases
            ),
        }
    }

    /// Apply one action. Returns a follow-up action when one is implied;
    /// once the chain settles, the engine is told of any change to what
    /// follows the track playing.
    pub fn update(&mut self, action: Action) -> Option<Action> {
        let next = self
            .route(action)
            .or_else(|| self.sift_queue())
            .or_else(|| self.reline());
        self.recall_sort();
        // A view that came while the filter was typed may draw no box for
        // it, as a genre's or a song's page: the keys are commands again.
        self.filtering = self.filtering && self.reach_filter_box();
        next
    }

    /// Only routes: each action goes to the handler for its concern, below,
    /// and the match is exhaustive so a new action cannot be left unrouted.
    /// The guards that pick between arms sharing a pattern -- `SeeAll`,
    /// `ActivateSelection` -- live in their handler, in their old order.
    fn route(&mut self, action: Action) -> Option<Action> {
        match action {
            a @ (Action::Quit
            | Action::Key(..)
            | Action::Click(..)
            | Action::Error(..)
            | Action::Tick
            | Action::LargerCovers { .. }
            | Action::TerminalAttached) => self.on_app_action(a),
            Action::Resized => None,
            Action::ReadAheadDone => self.read_ahead_done(),
            Action::CoverFound(found) => {
                // Told again only for a cover to show: Discord takes a few
                // updates a minute, and drops the rest.
                if self.discord_covers.found(found.query, found.cover) {
                    self.presence_shown = None;
                }
                None
            }
            Action::PortraitFound(key, picture) => {
                if self.discord_portraits.found(key, picture) {
                    self.presence_shown = None;
                }
                None
            }
            a @ (Action::ToggleSession
            | Action::SessionHeard { .. }
            | Action::SessionFound { .. }) => self.on_listening_action(a),
            a @ (Action::BeginLogin
            | Action::BeginGuest
            | Action::Answer(..)
            | Action::OpenSignInWindow
            | Action::Connect(_)
            | Action::CancelLogin
            | Action::Typed(..)
            | Action::AskPassword
            | Action::SignInFailed { .. }
            | Action::FromSignIn { .. }
            | Action::PasteCookies(_)) => self.on_sign_in_action(a),
            a @ (Action::SessionOpened(..)
            | Action::SessionExpired
            | Action::AskRefused
            | Action::ReopenSession { .. }
            | Action::SessionReopened(..)
            | Action::SessionReady
            | Action::SwitchProvider
            | Action::NextService
            | Action::LoginPrompt { .. }
            | Action::ReloadSession
            | Action::ScrobblerLinked(..)
            | Action::ScrobblerAnswered(..)
            | Action::ReleaseOut(..)) => self.on_session_action(a),
            Action::FromSession { from, answer } => self.takes(&from, &answer).then_some(*answer),
            a @ (Action::CdmFound(..)
            | Action::AnswerCdm(..)
            | Action::CdmOffered { .. }
            | Action::CdmReady(..)
            | Action::CdmFailed(..)) => self.on_cdm_action(a),
            a @ (Action::SongLoaded { .. }
            | Action::SongsLike { .. }
            | Action::SongAudience { .. }
            | Action::SongWaveform { .. }
            | Action::SongComments { .. }
            | Action::SongHeld { .. }) => self.on_song_reply(a),
            a @ (Action::TracksLoaded { .. }
            | Action::CollectionLoaded { .. }
            | Action::ArtistLoaded { .. }
            | Action::SinglesRead { .. }
            | Action::PeopleRead { .. }
            | Action::AlbumRailRead { .. }
            | Action::SimilarArtistsRead { .. }
            | Action::PageLoaded { .. }
            | Action::AccountLoaded { .. }
            | Action::OpenTarget { .. }
            | Action::ArtistsCredited { .. }
            | Action::OpenFailed { .. }
            | Action::CloseCollection
            | Action::LyricsLoaded { .. }
            | Action::CommentsRead { .. }) => self.on_reply_action(a),
            a @ (Action::ExploreLoaded(..)
            | Action::PicksLoaded { .. }
            | Action::AiMarked { .. }
            | Action::StationsLoaded { .. }
            | Action::StationEdited { .. }
            | Action::ReleasesLoaded { .. }
            | Action::PlaylistsLoaded(..)
            | Action::OutlineLoaded { .. }
            | Action::AlbumsLoaded(..)
            | Action::ArtistsLoaded(..)
            | Action::HomeLoaded(..)
            | Action::PlaysLoaded { .. }
            | Action::PlaysFailed { .. }
            | Action::CoverSigned(..)
            | Action::SmartLoaded(..)
            | Action::LoadFailed { .. }
            | Action::FavouriteIdsLoaded(..)) => self.on_collection_action(a),
            a @ (Action::TrackNext
            | Action::TrackPrevious
            | Action::SidebarNext
            | Action::SidebarPrevious
            | Action::HalfPage { .. }
            | Action::RowNext
            | Action::RowPrevious) => self.on_vertical_action(a),
            a @ (Action::CarouselNext
            | Action::CarouselPrevious
            | Action::ArtistRight
            | Action::ArtistLeft
            | Action::SearchRight
            | Action::SearchLeft) => self.on_sideways_action(a),
            a @ Action::SeeAll => self.on_see_all_action(a),
            a @ (Action::ActivateSelection
            | Action::OpenTrackAlbum
            | Action::OpenSong
            | Action::OpenCredit
            | Action::OpenHolding
            | Action::OpenArtist) => self.on_open_action(a),
            a @ (Action::FetchTrackAlbum(..)
            | Action::FetchTrackArtist(..)
            | Action::GoToSection(..)
            | Action::GoBack
            | Action::GoForward
            | Action::PlayTrackRadio
            | Action::PlayCollectionRadio) => self.on_navigation_action(a),
            a @ (Action::BeginSearch
            | Action::RunSearch(..)
            | Action::SearchLoaded(..)
            | Action::SearchPreview(..)
            | Action::SearchFailed { .. }
            | Action::SearchAnswered { .. }
            | Action::CloseSearch
            | Action::NextSearchTab) => self.on_search_action(a),
            a @ (Action::QueueNext
            | Action::QueuePrevious
            | Action::TogglePause
            | Action::SeekForward
            | Action::SeekBack
            | Action::Asked(_)
            | Action::Playback(..)
            | Action::PlaybackFailed { .. }) => self.on_transport_action(a),
            a @ (Action::SkipsLoaded { .. }
            | Action::SkipTo(_)
            | Action::PlayFrom(_)
            | Action::ResumeFrom(_)) => self.on_skip_action(a),
            Action::MoveQueued { later } => self.move_queued(later),
            a @ (Action::ToggleShuffle
            | Action::CycleRepeat
            | Action::AutoplayFailed(..)
            | Action::Recommended { .. }
            | Action::ToggleAutoplay
            | Action::ResetQueue
            | Action::PutBackQueued
            | Action::QueueRadio { .. }
            | Action::QueueTrackNext
            | Action::QueueTrackLast
            | Action::QueueCollection { .. }
            | Action::CollectionQueued { .. }) => self.on_queue_action(a),
            Action::QueueTaken { request, upcoming } => {
                self.on_queue_taken(request, upcoming);
                None
            }
            a @ (Action::ShuffleFolder { .. } | Action::FolderGathered { .. }) => {
                self.on_folder_shuffle(a)
            }
            a @ (Action::EditFolders(..) | Action::FoldersEdited { .. }) => self.on_folder_write(a),
            a @ (Action::FollowChanged { .. }
            | Action::AccountFollowed { .. }
            | Action::RadioNamed { .. }
            | Action::Edit(..)
            | Action::RemoveFromPlaylist { .. }
            | Action::RemovalRefused { .. }
            | Action::PlaylistEdited { .. }
            | Action::PlaylistCovered { .. }
            | Action::CoverReplaceFailed(..)
            | Action::PlaylistReordered { .. }
            | Action::FavouriteChanged { .. }) => self.on_library_action(a),
            a @ (Action::SettingTyped(..)
            | Action::CheckSessionServer(..)
            | Action::SessionServerChecked(..)
            | Action::SettingChanged(..)
            | Action::CycleSleep
            | Action::ToggleLyrics
            | Action::ToggleComments) => self.on_settings_action(a),
            a @ (Action::OutputsListed(..)
            | Action::LibrariesListed { .. }
            | Action::ChannelsListed(..)
            | Action::OutputOpened(..)) => self.on_choices_action(a),
            Action::Shared { request, link } => {
                if request == self.share_asked {
                    self.on_shared(link);
                }
                None
            }
            Action::PlaylistExported { title, path } => {
                self.say(format!("{title} written to {}", path.display()));
                None
            }
            Action::DeleteFile { title, .. } => {
                self.say(format!("deleting {title}…"));
                None
            }
            Action::FileDeleted { id, title } => self.on_file_deleted(&id, &title),
            Action::EditStation(edit) => {
                self.say(edit.said(false));
                None
            }
            Action::ReadTags { request, title, .. } => {
                self.form_asked = request;
                self.say(format!("reading the tags of {title}…"));
                None
            }
            Action::ReadRules { request, title, .. } => {
                self.form_asked = request;
                self.say(format!("reading the rules of {title}…"));
                None
            }
            a @ (Action::RulesRead { .. }
            | Action::TagsRead { .. }
            | Action::WriteTags { .. }
            | Action::SaveAnswered { .. }) => self.on_form_action(a),
            Action::TagsWritten {
                session,
                track,
                albums,
            } => self.on_tags_written(session, &track, &albums),
            Action::SetPinned(pinning) => {
                let change = if pinning.pinned {
                    "pinning"
                } else {
                    "unpinning"
                };
                self.say(format!("{change} {}…", pinning.name));
                self.pins.pending.push(pinning.what.clone());
                None
            }
            Action::PinsLoaded { from, read } => {
                if self.ours(&from) {
                    self.repin(|pins| pins.take(read));
                }
                None
            }
            Action::Pinned {
                from,
                pinning,
                answer,
                read,
            } => self.on_pinned(&from, pinning, answer, read),
            Action::LoadFavourites => {
                self.library_asked();
                self.load_if_needed()
            }
            // The loop does these: it has the client, the engine and the
            // devices, and owns the channel to the audio thread. Nothing here
            // changes until it answers.
            Action::UseLibrary(_)
            | Action::UseChannel(_)
            | Action::Share { .. }
            | Action::ExportPlaylist { .. }
            | Action::ReorderPlaylist { .. }
            | Action::LookForCdm
            | Action::DownloadCdm
            | Action::LoadHome
            | Action::LoadPlays(_)
            | Action::LoadExplore
            | Action::LoadPicks
            | Action::AskAiMarks(_)
            | Action::LoadStations
            | Action::LoadPins
            | Action::LoadReleases { .. }
            | Action::LoadList(_)
            | Action::Refresh(_)
            | Action::SetVolume(_)
            | Action::AskWhyFailed { .. }
            | Action::Preload(_)
            | Action::Unline
            | Action::RestartEngine
            | Action::Retune(_)
            | Action::ReloadTrack
            | Action::LoadLyrics(_)
            | Action::ReadComments(_)
            | Action::ReadSingles { .. }
            | Action::ReadPeople { .. }
            | Action::ReadListening { .. }
            | Action::StartFrom(_)
            | Action::LoadSkips(_)
            | Action::PlayQueued
            | Action::HoldQueued
            | Action::Autoplay { .. }
            | Action::Recommend(..)
            | Action::ToggleFavourite
            | Action::ToggleFollow
            | Action::ListOutputs
            | Action::UseOutput
            | Action::RemoveQueued(_)
            | Action::JumpInQueue(_)
            | Action::TakeQueue { .. }
            | Action::TakeOver { .. }
            | Action::TakenOver { .. }
            | Action::ReadAhead(_)
            | Action::OpenInBrowser(_)
            | Action::ShowInFolder(_) => None,
        }
    }

    /// The app itself: quitting, keys, errors and the clock.
    fn on_app_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::Quit => {
                self.should_quit = true;
                self.listening.leave();
                None
            }
            Action::Key(key) => self.on_key(key),
            Action::Click(at) => self.on_click(at),
            Action::Error(message) => self.on_error(message),
            Action::Tick => {
                let now = tokio::time::Instant::now();
                self.tick_session();
                self.expire_status();
                self.comments.expire(now);
                self.woken(now)
                    .or_else(|| self.let_go())
                    .or_else(|| self.sleep_due())
                    .or_else(|| self.read_on())
                    .or_else(|| self.more_people())
                    .or_else(|| self.look_ahead(now))
            }
            Action::LargerCovers { of, urls } => {
                if let Some(art) = self.artwork.as_mut() {
                    art.larger_found(&of, urls);
                }
                None
            }
            Action::TerminalAttached => {
                if let Some(art) = self.artwork.as_mut() {
                    art.resend();
                }
                // A cover the image protocols draw is a cell the diff
                // skips, so a picture re-encoded the same is not written
                // again unless every cell is.
                self.repaint = self.repaint.max(Repaint::Redraw);
                None
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// The sign-in prompts, what is typed into them, and what came of it
    /// when it failed.
    fn on_sign_in_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::BeginLogin => self.begin_login(),
            // The prompt is taken down while the service or the loop works.
            a @ (Action::BeginGuest
            | Action::Answer(_)
            | Action::OpenSignInWindow
            | Action::Connect(_)) => {
                self.in_vain = 0;
                self.login = login::LoginState::Busy(Self::waiting_on(&a).into());
                None
            }
            Action::CancelLogin => self.cancel_login(),
            Action::Typed(field, typed) => self.on_typed(field, typed),
            Action::AskPassword => {
                self.ask_password();
                None
            }
            Action::SignInFailed { sign_in, message } => self.on_sign_in_failed(sign_in, &message),
            Action::FromSignIn { sign_in, answer } => {
                (self.signing_in == Some(sign_in)).then_some(*answer)
            }
            Action::PasteCookies(no_window) => {
                self.login = login::LoginState::Secret {
                    typed: login::Secret::default(),
                    no_window,
                };
                None
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// What the sign-in screen says while `action` is under way. An answer
    /// is sent on by the loop and checked by the service; the window is the
    /// loop's to open, and it answers the prompt or sends it again when it
    /// is closed.
    fn waiting_on(action: &Action) -> &'static str {
        match action {
            Action::BeginGuest => "Continuing as a guest…",
            Action::OpenSignInWindow => "Sign in in the window that opened…",
            _ => "Signing in…",
        }
    }

    fn ask_password(&mut self) {
        self.login = match self.config.provider.kind.server() {
            Some(server) => self.server_prompt(server),
            None => login::LoginState::Idle,
        };
    }

    /// A session opening, ending or changing service.
    fn on_session_action(&mut self, action: Action) -> Option<Action> {
        match action {
            // Not `SwitchProvider`: that signs in at once, and a sign-in
            // for every service passed on the way to the wanted one would
            // open seven browser tabs. The new service waits for Enter --
            // except a folder of files, which has nothing to ask.
            Action::NextService => self.next_service(),
            Action::SessionOpened(session) => {
                self.settle_account(&session);
                self.forget_account();
                self.session_opened(session);
                Some(Action::SessionReady)
            }
            a @ (Action::SessionExpired
            | Action::AskRefused
            | Action::ReopenSession { .. }
            | Action::SessionReopened(..)) => self.on_session_over(a),
            Action::LoginPrompt { sign_in, prompt } => self.on_login_prompt(sign_in, prompt),
            // A service whose streams are encrypted needs the module, and
            // the machine is searched once an account is in -- never for
            // a service that does not need it.
            Action::SessionReady => self.on_session_ready(),
            Action::ScrobblerLinked(id, answer) => self.on_scrobbler_linked(id, answer),
            Action::ScrobblerAnswered(linked, answer) => self.on_scrobbler_answered(linked, answer),
            Action::ReleaseOut(tag) => {
                // Windows will not overwrite the .exe of a running app, so
                // the updater cannot run under it there: it is only named.
                if cfg!(windows) {
                    self.tell(format!("sonora-tui {tag} is out: run sonora-tui-update"));
                } else {
                    self.release = releaseview::Release::Offered(tag);
                }
                None
            }
            Action::SwitchProvider | Action::ReloadSession => Some(self.switch_service()),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// Leaves the service and signs in to the one the config names. A guest
    /// there comes back from another as one still; signing in again to the
    /// one in use, they want an account.
    fn switch_service(&mut self) -> Action {
        let was_guest = self.is_guest();
        self.leave_service();
        match self.is_guest() && !was_guest {
            true => Action::BeginGuest,
            false => Action::BeginLogin,
        }
    }

    /// On to the next service on the sign-in screen. Only a folder of files
    /// already chosen signs in at once, and not in a Sonora Session, which
    /// that leaves; any other waits for Enter.
    fn next_service(&mut self) -> Option<Action> {
        self.config.provider.kind = settings::step_service(self.config.provider.kind, true);
        self.save_config();
        self.leave_service();
        let local = self.config.provider.kind == crate::config::ProviderKind::Local;
        let chosen = local && !self.config.local.folders().is_empty();
        if chosen && self.listening.active() {
            self.login = login::LoginState::Idle;
            return None;
        }
        chosen.then_some(Action::BeginLogin)
    }

    /// The Widevine module: finding it, offering it, and the answer.
    fn on_cdm_action(&mut self, action: Action) -> Option<Action> {
        // Word of it was on its way as the service it is for was left.
        if self.cdm == drmview::Cdm::Unneeded {
            return None;
        }
        match action {
            Action::CdmFound(found) => self.on_cdm_found(found),
            Action::AnswerCdm(yes) => self.answer_cdm(yes),
            Action::CdmOffered { version, license } => {
                self.cdm = drmview::Cdm::Offered {
                    version,
                    license,
                    scroll: 0,
                };
                self.repaint = Repaint::Wipe;
                None
            }
            Action::CdmReady(origin) => {
                self.cdm = drmview::Cdm::Ready(origin);
                self.repaint = Repaint::Wipe;
                self.say(drmview::describe(origin));
                None
            }
            Action::CdmFailed(message) => {
                self.cdm = drmview::Cdm::Missing;
                self.repaint = Repaint::Wipe;
                self.say(message);
                None
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// A reply for the view that is open, and closing it.
    fn on_reply_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::TracksLoaded {
                tracks,
                favourites,
                asked,
            } => self.on_tracks_loaded(tracks, favourites, asked),
            Action::CollectionLoaded { request, tracks } => {
                self.on_collection_loaded(request, tracks)
            }
            Action::ArtistLoaded { request, page } => self.on_artist_loaded(request, *page),
            Action::SinglesRead { request, records } => self.on_singles_read(request, records),
            Action::PeopleRead {
                request,
                cards,
                more,
            } => self.on_people_read(request, cards, more),
            Action::AlbumRailRead { request, rail } => self.on_album_rail(request, rail),
            Action::SimilarArtistsRead { request, artists } => {
                self.page_opened_by(request)?.similar = artists;
                None
            }
            Action::PageLoaded {
                request,
                title,
                home,
            } => {
                let page = home::HomeState {
                    heading: Some(title),
                    rows: home_rows(home.rows),
                    ..Default::default()
                };
                self.on_page_loaded(request, page)
            }
            Action::AccountLoaded { request, page } => {
                self.on_page_loaded(request, account_page(*page))
            }
            Action::LyricsLoaded { id, found } => {
                let playing = self.now_playing.track.as_ref();
                let on_screen = playing.is_some_and(|t| lyricsview::key(t) == id);
                // Let go of meanwhile, for other tags or another kind of
                // lyrics put first: the answer is to what is asked no more.
                if self.lyrics.found.contains_key(&id) {
                    self.lyrics.arrived(id, found, on_screen);
                }
                None
            }
            Action::CommentsRead {
                round,
                replies,
                read,
            } => {
                self.comments.arrived(round, replies, read);
                // A page short of the cursor's reach: the next one at once.
                self.comments_wanted()
            }
            // What the fetch found. The pane is already waiting under the
            // name the row knew; the reply is named by the API, and that
            // is the name the tracks or the page will arrive under, so the
            // wait is renamed rather than opened again -- a second open
            // was a second level to step back out of.
            Action::OpenTarget {
                request,
                target,
                title,
                subtitle,
                cover,
            } => self.on_open_target(request, target, title, subtitle, cover),
            Action::ArtistsCredited { request, artists } => {
                self.on_artists_credited(request, artists)
            }
            Action::OpenFailed { request, message } => self.on_open_failed(request, message),
            Action::CloseCollection => self.close_for_good(),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// `section` was read, or could not be, as `reading` says: the word `u`
    /// put up comes down, whatever is on screen by then.
    fn reading_over(&mut self, section: sidebar::Section, reading: Reading) {
        self.end_wait(&format!("refreshing {}", page_name(section)));
        self.readings.insert(section, reading);
    }

    fn on_explore_loaded(&mut self, home: crate::browse::Home) -> Option<Action> {
        self.explore.replace_rows(home_rows(home.rows));
        self.reading_over(sidebar::Section::Explore, Reading::Read);
        None
    }

    /// The editors' picks read: what was read before stays up when they
    /// could not be, the reason said on their page. Those of an account
    /// since left are another country's. The home page's row of them
    /// follows, and then its new releases are read.
    fn on_picks(
        &mut self,
        from: &std::sync::Arc<crate::catalogue::Session>,
        read: Result<Box<crate::browse::Home>, String>,
    ) -> Option<Action> {
        if !self.ours(from) {
            return None;
        }
        match read {
            Ok(page) => {
                self.picks.replace_rows(home_rows(page.rows));
                self.reading_over(sidebar::Section::Picks, Reading::Read);
            }
            Err(why) => self.on_load_failed(sidebar::Section::Picks, &why),
        }
        self.compose_home();
        self.home_releases()
    }

    fn on_home_loaded(&mut self, home: crate::browse::Home) -> Option<Action> {
        self.reading_over(sidebar::Section::Music, Reading::Read);
        let seen = self.home_in_view();
        let first = |app: &Self| app.home.rows.first().map(|row| row.heading.clone());
        // Where the page opened and nothing was moved.
        let unmoved = self.home.row == 0
            && (self.home.rows.first()).is_none_or(|row| row.state.selected == 0);
        let was = first(self);
        self.home_from_collection = home.rows.is_empty();
        self.home_feed = home.rows;
        self.compose_home_seen(seen);
        // Quick picks mixed from the library arrive above the row lit,
        // which the page stays on, out of their sight: a cursor that was
        // never moved goes to them, as if the page had opened whole.
        if unmoved && was != first(self) {
            (self.home.row, self.home.scroll) = (0, 0);
        }
        self.refresh_collection_home();
        self.fill_home()
    }

    /// The home page's rows: the service's, with the new releases and the
    /// editors' picks among them. A page the service left empty is drawn
    /// from the collection, and the rows the app adds wait for the
    /// service's: replaced by nothing first, its selection went back to the
    /// top.
    fn compose_home(&mut self) {
        self.compose_home_seen(self.home_in_view());
    }

    /// Whether the home page is what the pane shows, with rows on it.
    fn home_in_view(&self) -> bool {
        let shown = self.showing() == Showing::Section(sidebar::Section::Music);
        // Rows drawn from the collection are not the page a feed composes.
        shown && !self.home.rows.is_empty() && !self.home_from_collection
    }

    /// The home page composed, `seen` while it is looked at: the rows the
    /// app adds then keep their place, or go to the end as they arrive.
    fn compose_home_seen(&mut self, seen: bool) {
        use crate::browse::More;
        if self.home_feed.is_empty() {
            return;
        }
        let releases = (self.releases.listed.iter().take(ADDED_LIMIT))
            .map(carousel::release_card)
            .collect();
        let picks = self.picks.rows.first().map(|row| row.cards.clone());
        // Only what was played on this service: another's ids name nothing
        // here, or another record. Two servers of one kind share a slug,
        // and the history does not tell them apart.
        let here = self.session.as_ref().map(|s| s.slug());
        let plays = self.queue.history();
        let played = home::played(plays.filter(|song| song.service.as_deref() == here));
        let (history, releases_page, picks_page) = (More::History, More::Releases, More::Picks);
        let added = [
            added_row("Recently played", played, Some(history)),
            added_row("New releases", releases, Some(releases_page)),
            added_row(home::STATIONS, self.home_stations(), None).map(|row| {
                let stations = true;
                crate::browse::HomeRow { stations, ..row }
            }),
            added_row(
                "Editors' picks",
                picks.unwrap_or_default(),
                Some(picks_page),
            ),
        ];
        let drawn = seen.then_some(self.home.rows.as_slice());
        let rows = home::compose(self.home_feed.clone(), added, drawn);
        self.home.replace_rows(home_rows(rows));
    }

    /// The cards of the home page's row of stations, as Sonora's shelf
    /// holds them: the stations the service's rows show, each once and
    /// those of the quick picks last, where it has stations of its own to
    /// play, then the playlists it fills from rules.
    fn home_stations(&self) -> Vec<carousel::Card> {
        let plays = self.session.as_ref().is_some_and(|s| s.plays_stations());
        let mut seen = std::collections::HashSet::new();
        let picked = |row: &&crate::browse::HomeRow| row.heading == home::QUICK_PICKS;
        let (picks, rows): (Vec<_>, Vec<_>) = self.home_feed.iter().partition(picked);
        let shown = rows.into_iter().chain(picks).flat_map(|row| &row.cards);
        let stations = shown.filter(|card| match &card.target {
            Some(carousel::Target::Station(id)) => plays && seen.insert(id),
            _ => false,
        });
        stations.chain(&self.home_smart).cloned().collect()
    }

    /// What the home page's added rows wait on next: the editors' picks,
    /// then the new releases.
    fn fill_home(&mut self) -> Option<Action> {
        let offered = self.session.as_ref().is_some_and(|s| s.offers_picks());
        let unread = self.unread(sidebar::Section::Picks);
        if offered && unread && self.home_lacks(crate::browse::More::Picks) {
            return Some(self.ask(sidebar::Section::Picks));
        }
        self.home_releases()
    }

    /// The new releases read for the home page's row, where the service
    /// lists them and they were neither read today nor are being read.
    fn home_releases(&mut self) -> Option<Action> {
        let listed = self.session.as_ref().is_some_and(|s| s.lists_releases());
        let wanted = listed && self.home_lacks(crate::browse::More::Releases);
        match wanted && self.unread(sidebar::Section::Releases) {
            true => self.read_all_releases(),
            false => None,
        }
    }

    /// Whether the service's home rows are in, and none of them opens the
    /// page `more` does: the app adds a row for it then.
    fn home_lacks(&self, more: crate::browse::More) -> bool {
        !self.home_feed.is_empty() && home::lacks(&self.home_feed, &more)
    }

    /// What `section` shows could not be read: said there, and kept for its
    /// page to say, which goes on showing the rows it had.
    fn on_load_failed(&mut self, section: sidebar::Section, why: &str) {
        // An error often quotes the address it failed on, token included.
        let why = music::redact(why).into_owned();
        // Not a list read again after an edit, which has its own word up.
        let awaited = self.readings.get(&section) == Some(&Reading::Asked);
        if awaited && self.showing() == Showing::Section(section) {
            self.say(format!("could not load {}: {why}", page_name(section)));
        }
        self.reading_over(section, Reading::Failed(why));
    }

    /// The account's lists and pages arriving.
    fn on_collection_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::ExploreLoaded(home) => self.on_explore_loaded(*home),
            Action::PicksLoaded { from, read } => self.on_picks(&from, read),
            Action::AiMarked { from, read } => self.on_ai_marked(&from, read),
            Action::PlaylistsLoaded(playlists) => self.on_playlists_loaded(playlists),
            Action::OutlineLoaded { from, outline } => {
                if self.ours(&from) {
                    self.outline_read(outline);
                }
                None
            }
            Action::StationsLoaded { from, stations } => self.on_stations(&from, None, stations),
            Action::StationEdited {
                from,
                said,
                stations,
            } => self.on_stations(&from, Some(said), stations),
            Action::ReleasesLoaded {
                from,
                asked,
                months,
                today,
                read,
            } => {
                let further = self.on_releases(&from, asked, (months, today), read);
                self.compose_home();
                further
            }
            Action::AlbumsLoaded(albums) => {
                self.reading_over(sidebar::Section::Albums, Reading::Read);
                self.keep_lit(|app| app.albums = albums);
                self.refresh_collection_home();
                None
            }
            Action::ArtistsLoaded(artists) => {
                self.reading_over(sidebar::Section::Profiles, Reading::Read);
                self.keep_lit(|app| app.artists = artists);
                self.refresh_collection_home();
                None
            }
            Action::HomeLoaded(home) => self.on_home_loaded(*home),
            Action::PlaysLoaded { older, plays, next } => {
                self.on_plays_loaded(older, plays, next);
                None
            }
            Action::PlaysFailed { older, why } => {
                self.plays_reading = false;
                // The page a key asked for, which the next one asks again.
                if older {
                    // An error often quotes the address it failed on.
                    let why = music::redact(&why);
                    self.say(format!("could not read older plays: {why}"));
                }
                None
            }
            Action::CoverSigned(song) => {
                self.cover_keys.learn(&song);
                self.sign_covers();
                self.compose_home();
                None
            }
            Action::SmartLoaded(cards) => {
                self.home_smart = cards;
                self.compose_home();
                None
            }
            Action::LoadFailed { section, why } => {
                self.on_load_failed(section, &why);
                None
            }
            Action::FavouriteIdsLoaded(ids) => self.on_favourite_ids(ids),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// Moving down and up: rows, the sidebar, half a page.
    fn on_vertical_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::TrackNext => {
                // Asked before the move: down from New releases' last row
                // reads further back, the row reached on the way does not.
                let further = self.at_releases_end();
                self.move_vertical(Dir::Down);
                further.then(|| self.further_releases()).flatten()
            }
            Action::TrackPrevious => {
                self.move_vertical(Dir::Up);
                None
            }
            Action::SidebarNext => {
                self.go_to_section(true);
                self.load_if_needed()
            }
            Action::SidebarPrevious => {
                self.go_to_section(false);
                self.load_if_needed()
            }
            Action::RowNext => {
                // A block of links has lines to go down before leaving for
                // the next row.
                let visible = self.home_rows_to_land_in();
                let width = scrollbar::content_width(self.last_main_width);
                self.rows_on_screen_mut().down(visible, width);
                None
            }
            Action::RowPrevious => {
                let visible = self.home_rows_to_land_in();
                let width = scrollbar::content_width(self.last_main_width);
                self.rows_on_screen_mut().up(visible, width);
                None
            }
            Action::HalfPage { down } => self.on_half_page(down),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// Moving along a row: carousels, an artist's sections, search results.
    fn on_sideways_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::CarouselNext => self.move_horizontal(Dir::Right),
            Action::CarouselPrevious => self.move_horizontal(Dir::Left),
            Action::ArtistRight => {
                self.artist_move(Dir::Right);
                None
            }
            Action::ArtistLeft => {
                self.artist_move(Dir::Left);
                None
            }
            Action::SearchRight => {
                self.search_move(Dir::Right);
                None
            }
            Action::SearchLeft => {
                self.search_move(Dir::Left);
                None
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// "See all" of whatever row is on screen.
    fn on_see_all_action(&mut self, action: Action) -> Option<Action> {
        match action {
            // Applied here rather than in the loop, for the same reason
            // opening is: the loop's copy could only be exercised by running
            // the whole app.
            Action::SeeAll if self.on_artist() => self.see_all_on_artist(),
            // A Top results row offers "See all" when its cards run past the
            // edge; the whole of what was found is on the kind's own tab.
            Action::SeeAll if self.on_search() => self.see_all_on_search(),
            // A home row, or one of a page opened from Explore: whole in
            // hand, so it opens from what is held.
            Action::SeeAll if self.on_home() => self.see_all_of_row(),
            Action::SeeAll => None,
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// Enter on a selection, and opening the album or artist of a track.
    fn on_open_action(&mut self, action: Action) -> Option<Action> {
        match action {
            // Opening is applied here rather than in the loop so it can be
            // tested: the loop's copy could only be exercised by running the
            // whole app, and a test that called the helpers directly passed
            // just as well with the bug in place.
            // Enter on the Service row is the switch itself; on a text or
            // folder row it opens the box; on the link row it links; on a
            // toggle it flips, as l would.
            Action::ActivateSelection if self.on_settings() => self.activate_setting(),
            Action::ActivateSelection if self.on_grid() || self.on_home() => self.activate_card(),
            Action::ActivateSelection => None, // playback is a side effect in run()
            // The pane is taken here, so the reply has a view to land in:
            // a reply is only accepted for the title that is open, and
            // nothing opened one -- every album and artist a key asked for
            // came back and was dropped as "no longer open". The loop reads
            // the target before this runs, so it sees the same selection.
            Action::OpenTrackAlbum => self.open_track_album(),
            Action::OpenSong => self.open_song(),
            Action::OpenCredit => self.open_credit(),
            Action::OpenHolding => self.open_holding(),
            Action::OpenArtist => self.open_selected_artist(),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// Going somewhere: a section, back, forward, a track's album, artist or radio.
    fn on_navigation_action(&mut self, action: Action) -> Option<Action> {
        match action {
            // The pane is taken now, under the name the row knows, rather
            // than when the track comes back: the fetch is a round trip
            // before the one that brings the album, and for that first
            // trip nothing changed on screen -- the key looked dead.
            Action::FetchTrackAlbum(id) => self.fetch_track_album(id),
            Action::FetchTrackArtist(id) => self.fetch_track_artist(id),
            Action::PlayTrackRadio => self.play_track_radio(),
            Action::PlayCollectionRadio => self.play_collection_radio(),
            Action::GoToSection(section) => self.go_to(section),
            Action::GoBack => {
                self.go_back();
                self.load_if_needed()
            }
            Action::GoForward => {
                self.go_forward();
                self.load_if_needed()
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// The search box and its results.
    fn on_search_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::BeginSearch => {
                self.shut_panes();
                // Opening the box does not clear what a previous search
                // found: reopening it to refine a query should not blank
                // the results being refined.
                let state = self.search.get_or_insert_with(SearchState::default);
                state.typing = true;
                None
            }
            // The request is a side effect in run(); the view only notes
            // that it is out.
            Action::RunSearch(_) => self.search_sent(),
            Action::SearchLoaded(results) => self.on_search_landed(*results, false),
            Action::SearchPreview(results) => self.on_search_landed(*results, true),
            Action::SearchFailed { query, message } => {
                self.searches_for(&query).for_each(|s| s.pending = false);
                self.on_error(message)
            }
            // Signed out, the search waits behind the sign-in screen.
            Action::SearchAnswered { from, answer } => (self.session.as_ref())
                .is_none_or(|session| session.same_service(&from))
                .then_some(*answer),
            Action::CloseSearch => {
                self.search = None;
                // An artist followed from the results takes the new
                // releases under them away.
                self.load_if_needed()
            }
            Action::NextSearchTab => self.next_search_tab(), // the fetch is a side effect in run()
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// The transport: next, previous, pause, seek, and the engine's events.
    fn on_transport_action(&mut self, action: Action) -> Option<Action> {
        match action {
            // Moving through the queue is decided here; the loop turns the
            // resulting track into a stream. Split that way so the rules can
            // be tested without a sound card.
            Action::QueueNext => self.queue_next(),
            Action::QueuePrevious => self.queue_previous(),
            Action::PlaybackFailed { id, message } => self.on_playback_failed(id, message),
            Action::TogglePause => self.toggle_pause(),
            Action::SeekForward => self.seek(true),
            Action::SeekBack => self.seek(false),
            Action::Asked(asked) => self.on_asked(asked),
            Action::Playback(event) => self.on_playback(event),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// The queue's modes and what is added to it.
    fn on_queue_action(&mut self, action: Action) -> Option<Action> {
        match action {
            // Off, shuffle, smart shuffle where the list takes it, and off
            // again, as Sonora's button goes. No message: the transport
            // row lights the button, which says it better than a notice
            // that covers the view.
            Action::ToggleShuffle => match (self.queue.shuffled(), self.shuffles_smartly()) {
                (false, _) => self.shuffle_as(true, false),
                (true, false) if self.can_recommend() => self.shuffle_as(true, true),
                (true, _) => self.shuffle_as(false, false),
            },
            Action::Recommended { round, found } => {
                let lit = self.queue.uid_at(self.queue_list.selected);
                match found {
                    Some((tracks, next)) => self.queue.recommend(round, tracks, next),
                    None => self.queue.draw_failed(round),
                }
                self.follow_queue_cursor(lit, self.queue_list.selected);
                // One answer may not reach far enough ahead.
                self.recommendations_wanted()
            }
            Action::CycleRepeat => {
                self.set_repeat(self.queue.repeat.cycle());
                None
            }
            Action::AutoplayFailed(seed) => {
                self.autoplay_fetching = false;
                self.queue.mark_unanswered(seed);
                self.next_autoplay_seed()
            }
            Action::ToggleAutoplay => self.toggle_autoplay(),
            Action::ResetQueue => self.reset_queue(),
            Action::PutBackQueued => {
                self.put_back_taken_out();
                None
            }
            Action::QueueRadio { seed, tracks } => self.on_queue_radio(seed, tracks),
            by_hand @ (Action::QueueTrackNext
            | Action::QueueTrackLast
            | Action::QueueCollection { .. }
            | Action::CollectionQueued { .. }) => self.queue_by_hand(by_hand),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// What `e` and `E` queue. These only add to the queue, so nothing has
    /// to reach the audio thread: what is playing carries on.
    fn queue_by_hand(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::QueueTrackNext => self.queue_track(true),
            Action::QueueTrackLast => self.queue_track(false),
            // Said now: the tracks are fetched first, which takes a moment.
            Action::QueueCollection {
                request,
                target,
                title,
                next,
            } => {
                self.say(format!("queueing {title}…"));
                self.asked.push_back(Asked {
                    whole: Some((request, target)),
                    title,
                    next,
                    tracks: None,
                });
            }
            Action::CollectionQueued { request, tracks } => {
                let waiting = self
                    .asked
                    .iter_mut()
                    .find(|a| a.whole.as_ref().is_some_and(|(r, _)| *r == request));
                if let Some(asked) = waiting {
                    asked.tracks = Some(tracks);
                }
                self.queue_what_was_asked();
            }
            other => unreachable!("{other:?} is routed elsewhere by on_queue_action"),
        }
        None
    }

    /// What was asked to queue whose turn has come: in order, up to the
    /// first album or playlist whose tracks are still on their way. Said
    /// on one line, so one that could not go in is not hidden by the next.
    fn queue_what_was_asked(&mut self) {
        let mut said = Vec::new();
        while let Some(Asked {
            whole,
            title,
            next,
            tracks: Some(tracks),
        }) = self.asked.pop_front_if(|a| a.tracks.is_some())
        {
            said.push(self.queue_asked(&title, next, whole.is_some(), tracks));
        }
        if !said.is_empty() {
            self.say(said.join(" · "));
        }
    }

    /// Tracks into the queue, `next` or after the rest, and what to say of
    /// it: as a track, or as the `whole` album or playlist `title`.
    fn queue_asked(
        &mut self,
        title: &str,
        next: bool,
        whole: bool,
        tracks: Result<Vec<crate::domain::Track>, String>,
    ) -> String {
        let tracks = match tracks {
            Ok(tracks) if !tracks.is_empty() => tracks,
            Ok(_) => return format!("{title} has no tracks to queue"),
            Err(why) => return format!("{title} could not be queued: {}", music::redact(&why)),
        };
        let count = tracks.len();
        let lit = self.queue.uid_at(self.queue_list.selected);
        if next {
            self.queue.play_next_all(tracks);
        } else {
            self.queue.play_last_all(tracks);
        }
        self.follow_queue_cursor(lit, self.queue_list.selected);
        queued_said(title, next, whole, count)
    }

    /// The queue's cursor back on the track `lit` names, its row having
    /// moved, and in sight: `x` and enter act on the row. On the row `gone`
    /// where that track has left the queue.
    fn follow_queue_cursor(&mut self, lit: Option<String>, gone: usize) {
        let row = lit.and_then(|uid| self.queue.row_of(&uid));
        let last = self.queue.len().saturating_sub(1);
        self.queue_list.selected = row.unwrap_or(gone).min(last);
        let visible = self.over_list_visible();
        self.queue_list.scroll_into_view(visible);
    }

    /// Writes to the account: favourites, follows, playlist edits.
    fn on_library_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::FollowChanged {
                what,
                name,
                following,
            } => self.on_follow_changed(what, name, following),
            Action::AccountFollowed {
                id,
                name,
                artist,
                followed,
                refused,
            } => self.on_account_followed((id, name), artist, followed, refused),
            Action::RadioNamed { seed, playlist } => {
                self.favourites.radios.insert(seed, playlist);
                None
            }
            // The edits are requests the loop makes; the answer comes
            // back as `PlaylistEdited` or `Error`. Said now, so the wait
            // for the service -- several round trips on TIDAL -- is not
            // silence.
            Action::Edit(edit) => self.on_edit(edit),
            removal @ (Action::RemoveFromPlaylist { .. } | Action::RemovalRefused { .. }) => {
                self.on_removal(removal)
            }
            Action::PlaylistEdited {
                message,
                uuid,
                deleted,
                count_delta,
            } => self.on_playlist_edited(message, uuid, deleted, count_delta),
            Action::PlaylistCovered { uuid, cover, given } => {
                self.on_playlist_covered(&uuid, cover, given)
            }
            Action::CoverReplaceFailed(uuid) => self.on_cover_replace_failed(&uuid),
            Action::FavouriteChanged { track, favourite } => {
                self.on_favourite_changed(*track, favourite)
            }
            Action::PlaylistReordered {
                uuid,
                wanted,
                refused,
            } => self.on_playlist_reordered(&uuid, wanted, refused),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// What the rules' editor and the tag form open on, the tags on their
    /// way to the file, and the answer to a save of either.
    fn on_form_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::RulesRead {
                request,
                from,
                playlist,
            } => self.on_rules_read(request, &from, *playlist),
            Action::TagsRead {
                request,
                id,
                title,
                tags,
            } => self.on_tags_read(request, id, title, *tags),
            Action::WriteTags { request, title, .. } => {
                if let Some(form) = self.tag_form.as_mut() {
                    form.saving = Some(request);
                }
                self.say(format!("writing the tags of {title}…"));
                None
            }
            Action::SaveAnswered { request, refused } => self.on_save_answered(request, refused),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// Settings, the sleep timer and the lyrics pane.
    fn on_settings_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::CycleSleep => {
                self.cycle_sleep();
                None
            }
            Action::ToggleComments => {
                self.comments.toggle();
                // Shut on a song chosen from its page, it is back on the
                // one playing; opened on one, it holds nothing of it yet.
                let playing = self.now_playing.track.as_ref().map(|t| &t.id);
                self.comments.follow(playing);
                // One pane at a time, as Sonora's sidebar shows one tab.
                self.lyrics.open &= !self.comments.open;
                self.repaint = self.repaint.max(Repaint::Redraw);
                self.comments_wanted()
            }
            Action::ToggleLyrics => {
                self.lyrics.toggle();
                if self.lyrics.open && self.comments.open {
                    self.comments.toggle();
                }
                // The pane goes over cells the image protocols skip, so
                // every cell is written again -- but over what is up,
                // without a clear: a wipe blanked the cover until the
                // terminal had taken it again, which a large one shows.
                self.repaint = self.repaint.max(Repaint::Redraw);
                self.lyrics_wanted()
            }
            Action::SettingTyped(setting, text) => {
                let server = setting == settings::Setting::SessionServer;
                if server {
                    // What is typed now is the one to keep, whatever the
                    // last one answers.
                    self.settings.server = None;
                }
                // Refused here rather than at the next start, which an
                // address that is not one would stop.
                if let Err(refusal) = settings::check_text(setting, &text) {
                    self.say(refusal);
                    // The box again, on what was typed: one wrong letter
                    // should not cost the whole address.
                    self.setting_edit = Some(settings::Edit {
                        setting,
                        typed: text,
                    });
                    return None;
                }
                // Checked before it is kept: a wrong one would only fail as
                // the next Session starts. Empty is Sonora's own.
                let typed = text.trim();
                let kept = typed.is_empty() || typed == self.config.sessions.server.trim();
                if server && !kept {
                    self.settings.server = Some(text.clone());
                    self.say("Looking for a Sessions server there…");
                    return Some(Action::CheckSessionServer(text));
                }
                self.keep_text(setting, &text)
            }
            // The loop asks.
            Action::CheckSessionServer(_) => None,
            Action::SessionServerChecked(typed, up) => {
                // Another was typed since, or none.
                self.settings.server.take_if(|last| *last == typed)?;
                match up {
                    true => self.say("Sessions server saved"),
                    false => {
                        let none = "No Sonora Sessions server answers at this address";
                        self.say(format!("{none}, so it was not saved"));
                        self.settings.refused = Some(typed);
                        return None;
                    }
                }
                self.keep_text(settings::Setting::SessionServer, &typed)
            }
            // What the shell itself reads live; the loop does the rest.
            Action::SettingChanged(setting) => self.on_setting_changed(setting),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// Keep `text`, typed for `setting`, and have what reads it live told.
    fn keep_text(&mut self, setting: settings::Setting, text: &str) -> Option<Action> {
        settings::set_text(&mut self.config, setting, text);
        self.save_config();
        Some(Action::SettingChanged(setting))
    }

    /// What the Output and Library rows choose from, and the output chosen.
    fn on_choices_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::OutputsListed(outputs) => {
                self.outputs = outputs;
                None
            }
            // An answer for a service left since is dropped.
            Action::LibrariesListed {
                slug,
                offered,
                several,
                in_use,
            } => {
                if self.provider.as_ref().is_some_and(|p| p.slug() == slug) {
                    self.libraries = Some(settings::Libraries {
                        offered,
                        several,
                        in_use,
                    });
                }
                None
            }
            Action::ChannelsListed(channels) => {
                self.channels = channels;
                None
            }
            // Kept now that it plays, not from Enter: where one does not
            // open, the last one plays on, and is the next start's too.
            Action::OutputOpened(Ok(output)) => {
                self.say(format!("Playing on {}", output.label));
                self.settings.output.take_if(|picked| *picked == output.id);
                self.config.audio.output = output.id;
                self.save_config();
                Some(Action::RestartEngine)
            }
            Action::OutputOpened(Err(why)) => {
                self.say(why);
                None
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    // What `update` hands each arm that decides something. In the order the
    // arms appear there.

    /// A failure said, which ends no wait: a view's ends on `OpenFailed` and
    /// a search's on `SearchFailed`, which name it. This one names nothing,
    /// and would end whichever wait was up when it landed.
    fn on_error(&mut self, message: String) -> Option<Action> {
        // An error often quotes the address it failed on, token included,
        // and what is on screen ends up in screenshots.
        let message = music::redact(&message).into_owned();
        // The login modal paints over `status`, so while it is
        // showing (no session yet) an error must go where it is
        // actually visible. Not over a sign-in under way, whose own failure
        // is `SignInFailed`: this one is from elsewhere, mostly a request of
        // the session before it, and would take down the password being
        // typed or the code to confirm.
        if self.session.is_some() {
            self.say(message);
        } else if self.login.under_way() {
            tracing::warn!("not shown over the sign-in under way: {message}");
        } else {
            self.login = login::LoginState::Failed(message);
        }
        None
    }

    fn begin_login(&mut self) -> Option<Action> {
        // A Subsonic or Jellyfin server asks for its password first; any other
        // service is contacted now, and says what it wants next.
        self.login = match self.login_prompt() {
            login::LoginState::Idle => {
                login::LoginState::Busy(format!("Contacting {}…", self.service_name()))
            }
            other => other,
        };
        None
    }

    fn cancel_login(&mut self) -> Option<Action> {
        if let Some(task) = self.login_task.take() {
            task.abort();
        }
        if let Some(provider) = &self.provider {
            provider.abandon();
        }
        self.signing_in = None;
        self.login_input = None;
        self.login = login::LoginState::Idle;
        None
    }

    fn on_typed(&mut self, field: login::Field, typed: String) -> Option<Action> {
        match field {
            login::Field::Folder => {
                if let Err(why) = crate::config::check_folder(&typed) {
                    self.login = login::LoginState::Failed(why);
                    self.folder_refused = Some(typed);
                    return None;
                }
                self.config.local.folders.push(typed);
            }
            login::Field::Username(server) if typed.is_empty() => {
                return self.quick_connect(server);
            }
            // Kept under the server it was asked for.
            login::Field::Server(server) => self.config.server_mut(server).server = typed,
            login::Field::Username(server) => self.config.server_mut(server).username = typed,
        }
        self.save_config();
        // On to what the service wants next: the user after the
        // server, the password after that; a folder is read now.
        Some(Action::BeginLogin)
    }

    /// Signs in to `server` with no user: the password-less Credentials that
    /// follow are what asks sonora for Quick Connect. One the config names is
    /// taken out of it, as from its row of Settings, or it is the one signed
    /// in as.
    fn quick_connect(&mut self, server: crate::config::Server) -> Option<Action> {
        if !self.config.server(server).username.is_empty() {
            let user = settings::Setting::ServerUser(server);
            settings::set_text(&mut self.config, user, "");
            self.save_config();
        }
        Some(Action::Connect(login::Secret::default()))
    }

    /// A session the service no longer takes: opened again from the sign-in
    /// kept, or ended where that gives none.
    fn on_session_over(&mut self, action: Action) -> Option<Action> {
        use crate::catalogue::Error;
        match action {
            Action::SessionExpired => self.on_session_expired(),
            Action::AskRefused => {
                self.ask_refused = true;
                self.on_session_expired()
            }
            Action::ReopenSession { .. } => {
                self.say(format!("signing in to {} again…", self.service_name()));
                None
            }
            Action::SessionReopened(Ok(session)) => self.on_session_reopened(session),
            Action::SessionReopened(Err(Error::Unauthorized)) => self.sign_out(),
            // The sign-in may be as good as ever: Enter tries it again.
            Action::SessionReopened(Err(Error::Other(why))) => self.end_session(&why),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// The service no longer takes the session in hand, though it may take
    /// the sign-in kept: another copy of the app, or Sonora, renews the one
    /// they share, and what this one holds is refused from then on. So the
    /// session is opened again from it. Forgotten at once, that sign-in would
    /// be lost to the other copy as well.
    fn on_session_expired(&mut self) -> Option<Action> {
        const PAUSE: std::time::Duration = std::time::Duration::from_secs(5);

        // The engine is left running once signed out, and can be refused a
        // track it was loading with no session left to end: the sign-in
        // forgotten would then be the next one's.
        if self.session.is_none() || self.reopening() {
            return None;
        }
        self.in_vain = if self.just_opened() {
            self.in_vain + 1
        } else {
            0
        };
        // What a guest is refused takes an account.
        match self.in_vain {
            _ if self.is_guest() || !self.keeps_sign_in() => self.sign_out(),
            tries if tries < TRIES => {
                tracing::warn!("session rejected — opening it again from the sign-in kept");
                Some(Action::ReopenSession {
                    pause: PAUSE * tries,
                    patience: std::time::Duration::from_secs(60),
                })
            }
            _ => self.end_session(EXPIRED),
        }
    }

    /// Whether the session was opened so little ago that one refused now was
    /// opened in vain.
    fn just_opened(&self) -> bool {
        const AT_ONCE: std::time::Duration = std::time::Duration::from_secs(30);
        self.opened_at.is_some_and(|at| at.elapsed() < AT_ONCE)
    }

    /// Whether Enter on the sign-in screen opens a session from the sign-in
    /// kept. Refused as soon as it did, that one leads nowhere, and Enter asks
    /// for another.
    fn resumes(&self) -> bool {
        self.in_vain <= TRIES
    }

    /// A Spotify session is opened again once the computer has slept: sonora
    /// would go on with its token past the hour Spotify gives it, by as long
    /// as the sleep was, and every page and song would fail meanwhile.
    fn woken(&self, now: tokio::time::Instant) -> Option<Action> {
        const NAP: std::time::Duration = std::time::Duration::from_secs(5 * 60);
        let opened = self.wall_clock.zip(self.opened_at)?;
        let slept = suspended_for(opened, (std::time::SystemTime::now(), now));
        if slept < NAP || self.session.is_none() || self.reopening() {
            return None;
        }
        tracing::info!("the computer slept: opening the session again");
        // Nothing refused the one in hand, which may be good for a while yet.
        Some(Action::ReopenSession {
            pause: std::time::Duration::ZERO,
            patience: std::time::Duration::from_secs(10 * 60),
        })
    }

    /// Whether the session in hand is being opened again.
    fn reopening(&self) -> bool {
        self.session.is_some() && self.login_task.is_some()
    }

    /// The session opened again takes the place of the one refused: what
    /// plays, what is queued, what is on screen and what is being typed
    /// there stay, unless it is another account's.
    fn on_session_reopened(
        &mut self,
        session: std::sync::Arc<crate::catalogue::Session>,
    ) -> Option<Action> {
        // Another account can have signed in meanwhile.
        let left = self.session.as_ref();
        if !left.is_some_and(|left| left.same_account(&session)) {
            self.forget_account();
        }
        // What `x` took out and the service has yet to take goes to it on
        // this session: with no word to wait for, at the next tick.
        let mut removing = std::mem::take(&mut self.removing);
        removing.retain(|_, out| out.stage != Stage::Answered);
        for out in removing.values_mut() {
            out.stage = Stage::Held(String::new());
        }
        self.forget_unanswered();
        self.removing = removing;
        self.session_opened(session);
        let lost = match std::mem::take(&mut self.ask_refused) {
            true => ": what you asked was refused, ask again",
            false => "",
        };
        self.say(format!("signed in to {} again{lost}", self.service_name()));
        Some(Action::SessionReady)
    }

    /// The service signed out of, and its sign-in forgotten: Enter asks for
    /// another.
    fn sign_out(&mut self) -> Option<Action> {
        // Log the sign-out, not just a failure. Silence here made a
        // spurious one impossible to trace: the token was gone with
        // nothing in the log to say who removed it.
        tracing::warn!("session rejected — signing out");
        if let Some(provider) = &self.provider {
            provider.sign_out();
            // The queue and the history stay, with covers the next sign-in
            // signs its own way.
            let slug = provider.slug();
            self.cover_keys.forget(slug);
            let playing = self.now_playing.track.as_mut();
            for track in self.queue.copies().chain(playing) {
                self.cover_keys.put_aside(slug, track);
            }
        }
        self.end_session(EXPIRED)
    }

    /// The sign-in screen, which says `why`, in place of the session.
    fn end_session(&mut self, why: &str) -> Option<Action> {
        // The listen is left to end where the track does: a refused fetch
        // leaves it playing, and the listen keeps the session it plays on.
        self.session = None;
        // Asked by Enter, the provider in hand would give back the session it
        // holds, which was refused.
        if let Some(anew) = self.provider.as_ref().and_then(|p| p.anew()) {
            self.provider = Some(anew);
        }
        self.login = login::LoginState::Failed(music::redact(why).into_owned());
        self.end_wait("signing in to");
        self.ask_refused = false;
        self.tracks.clear();
        // Emptied, not dropped: the view they are put aside for stays open.
        self.section_tracks.iter_mut().for_each(Vec::clear);
        self.favourites.forget();
        self.forget_unanswered();
        // Nor is a search still out, on screen or left, sure of its answer: it
        // would say "Searching…" for good.
        let left = self.back.iter_mut().chain(&mut self.forward);
        let left = left.filter_map(|level| level.search.as_mut());
        left.chain(&mut self.search).for_each(|s| s.pending = false);
        // The sign-in screen is drawn over the box typed in, if there is one,
        // and has the keyboard from here.
        self.filtering = false;
        if let Some(search) = self.search.as_mut() {
            search.typing = false;
        }
        // So it does over the rules' editor whose save was refused with it.
        let over = crate::catalogue::Error::Unauthorized.to_string();
        let refused = |form: &mut smartedit::SmartForm| form.refused.as_ref() == Some(&over);
        if self.smart_form.take_if(refused).is_some() {
            self.repaint = Repaint::Wipe;
        }
        None
    }

    /// A removal or a move on its way went out on the session that ended, and
    /// its answer may never come: `x`, `<` and `>` would wait on that playlist
    /// for good. The views of it left show what the service may not have
    /// taken: they read it again once come back to.
    fn forget_unanswered(&mut self) {
        let changed = std::mem::take(&mut self.removing).into_keys();
        let changed = changed.chain(std::mem::take(&mut self.reorders).into_keys());
        for uuid in changed {
            self.left_views_of(&uuid).for_each(drop);
        }
    }

    /// A prompt of the sign-in under way. One cancelled, or left for
    /// another service, can have had one on its way already: taken, it put
    /// its screen up over the next one's, and Plex's opened the browser on
    /// a sign-in nobody waits on.
    fn on_login_prompt(
        &mut self,
        sign_in: RequestId,
        prompt: music::SignInPrompt,
    ) -> Option<Action> {
        if self.signing_in != Some(sign_in) {
            return None;
        }
        self.in_vain = 0;
        self.prompted(prompt)
    }

    /// The failure of the sign-in under way, or of one left since, which is
    /// dropped as its prompts are.
    fn on_sign_in_failed(&mut self, sign_in: RequestId, message: &str) -> Option<Action> {
        if self.signing_in.take_if(|now| *now == sign_in).is_some() {
            let server = self.config.provider.kind.server();
            self.refused_account = server.map(|server| self.config.server(server).clone());
            self.login = login::LoginState::Failed(music::redact(message).into_owned());
        }
        None
    }

    /// A sign-in under way, from now: the prompts it sends, and its failure,
    /// carry this.
    fn start_signing_in(&mut self) -> RequestId {
        let sign_in = self.next_request();
        self.signing_in = Some(sign_in);
        sign_in
    }

    /// Whether `[network]` names a proxy, which the browser and the sign-in
    /// window do not go through: opened unasked, either would leave
    /// directly.
    fn behind_proxy(&self) -> bool {
        !self.config.network.proxy.trim().is_empty()
    }

    fn prompted(&mut self, prompt: music::SignInPrompt) -> Option<Action> {
        self.login = match prompt {
            music::SignInPrompt::Code { code, url } => login::LoginState::Waiting { code, url },
            // Plex's page, where the sign-in is approved: sonora leaves it to
            // the app to open. The browser rather than the sign-in window,
            // whose throwaway store holds no plex.tv sign-in, where the
            // browser may well. Behind a proxy it is only shown, and the
            // screen says to open it.
            music::SignInPrompt::Window(url) => {
                let opened = !self.behind_proxy();
                self.login = login::LoginState::Url {
                    url: url.clone(),
                    opened,
                };
                return opened.then_some(Action::OpenInBrowser(url));
            }
            // A page the service opened in the browser itself, shown as an
            // address in case it did not.
            music::SignInPrompt::Url(url) => login::LoginState::Url { url, opened: true },
            // Behind a proxy the paste box comes first: the window is the
            // system's web view.
            music::SignInPrompt::Secret if self.behind_proxy() => login::LoginState::Secret {
                typed: login::Secret::default(),
                no_window: None,
            },
            // The service's own page answers it, with no key to press; the
            // paste box only comes up if that window is closed.
            music::SignInPrompt::Secret => return Some(Action::OpenSignInWindow),
            music::SignInPrompt::Accounts(choices) => login::LoginState::Accounts {
                choices,
                selected: 0,
            },
        };
        None
    }

    fn on_session_ready(&mut self) -> Option<Action> {
        self.library_asked();
        if self.on_local_files() {
            self.leave_session();
        } else if self.listening.room().is_some() {
            let here = self.session_here();
            self.listening.signed_in(&here);
        }
        let protected = self.provider.as_ref().is_some_and(|p| p.protected());
        if protected && self.cdm == drmview::Cdm::Unneeded {
            self.cdm = drmview::Cdm::Looking;
            return Some(Action::LookForCdm);
        }
        // The section it opened over, which nobody goes to.
        self.load_if_needed()
    }

    fn on_cdm_found(&mut self, found: Option<music::drm::Origin>) -> Option<Action> {
        self.cdm = match found {
            Some(origin) => {
                self.say(drmview::describe(origin));
                drmview::Cdm::Ready(origin)
            }
            None => drmview::Cdm::Wanted,
        };
        self.repaint = Repaint::Wipe;
        self.load_if_needed()
    }

    fn answer_cdm(&mut self, yes: bool) -> Option<Action> {
        self.repaint = Repaint::Wipe;
        match (&self.cdm, yes) {
            (drmview::Cdm::Wanted, true) => {
                self.cdm = drmview::Cdm::Offering;
                return Some(Action::DownloadCdm);
            }
            (drmview::Cdm::Offered { .. }, true) => {
                if let Some(answer) = self.cdm_answer.take() {
                    let _ = answer.send(true);
                }
                self.cdm = drmview::Cdm::Installing;
            }
            _ => {
                if let Some(answer) = self.cdm_answer.take() {
                    let _ = answer.send(false);
                }
                self.cdm = drmview::Cdm::Declined;
                self.say("without the Widevine module, encrypted tracks will not play");
            }
        }
        None
    }

    fn on_tracks_loaded(
        &mut self,
        tracks: Vec<crate::domain::Track>,
        favourites: Option<Vec<crate::catalogue::Loved>>,
        asked: u64,
    ) -> Option<Action> {
        // One asked for before the last read has nothing newer to say, of
        // the stars or of the list.
        if self.favourites.tracks.older(asked) {
            return None;
        }
        // The favourites are remembered whether or not they are on screen:
        // nothing else says which tracks are one.
        if let Some(favourites) = favourites {
            self.change_hearts(|hearts| hearts.read_dated(favourites, asked));
        }
        self.reading_over(sidebar::Section::Tracks, Reading::Read);
        // The section's tracks only fill the Tracks view. Writing them in
        // while an album is open would replace its contents with
        // something else entirely.
        if let Some(own) = &mut self.section_tracks {
            *own = tracks;
        } else {
            let awaited = self.awaited.take();
            self.take_tracks_read_again(tracks, awaited);
        }
        None
    }

    fn on_collection_loaded(
        &mut self,
        request: RequestId,
        tracks: Vec<crate::domain::Track>,
    ) -> Option<Action> {
        match self.open.as_ref() {
            Some(open) if open.request == request => {
                // The reply that was waited for: the pane stops
                // waiting. A stray one for a view already left
                // must not end the wait of the view on screen.
                self.awaiting = false;
                self.reading_again = false;
                // The banner's own line, from the tracks that just
                // arrived: they carry their durations, so it needs
                // no second request and works for a playlist as
                // well as an album.
                let tracks = self.not_taken_out(open, tracks);
                let total = crate::domain::running(&tracks);
                let detail = carousel::collection_detail(tracks.len() as u32, Some(total));
                self.take_tracks_read_again(tracks, None);
                if let Some(open) = self.open.as_mut() {
                    open.detail = detail;
                }
                let opened = self.open.as_ref().and_then(|o| o.target.clone());
                if let Some(Collection::Playlist(uuid)) = opened {
                    // The service's order now, which a move starts from;
                    // one on its way still has its answer to come.
                    if !self.reorders.get(&uuid).is_some_and(|r| r.sending) {
                        self.reorders.remove(&uuid);
                    }
                    // What `x` took out is gone from the service's own
                    // list, so the next can go.
                    self.forget_answered(&uuid);
                    self.note_playlist_length(&uuid, self.tracks.len(), total);
                }
            }
            // Closed, or already moved on to another album: this
            // reply is for a view that is no longer on screen.
            _ => tracing::info!("dropping tracks for {request:?}, no longer open"),
        }
        None
    }

    /// Take `tracks` as the open view's list, keeping the selection where
    /// the user left it.
    ///
    /// Opening put it at the top already, so this matters for a reload
    /// after an edit. The selection follows its track wherever the service
    /// now has it -- in its own order after it refused a move, under a
    /// track added above it -- to the copy nearest where it was when the
    /// playlist holds it twice. When the track has lost a copy, that one
    /// was taken out, and the selection keeps its row, which the next track
    /// has moved up into -- the one before it when that was the last.
    /// Into an empty pane, the one to follow is `awaited`: the track lit in
    /// the Tracks section before its list went with an expired session,
    /// which only the section's own reading lights again. The list they
    /// take the place of is handed back.
    fn take_tracks_read_again(
        &mut self,
        tracks: Vec<crate::domain::Track>,
        awaited: Option<Lit>,
    ) -> Vec<crate::domain::Track> {
        let lit = self.lit().or(awaited);
        let before = std::mem::replace(&mut self.tracks, tracks);
        self.find_again(lit);
        before
    }

    /// The track under the cursor of the list in the pane.
    fn lit(&self) -> Option<Lit> {
        lit_in(&self.tracks, &self.tracklist, &self.favourites.tracks)
    }

    /// The cursor back on `lit` in the tracks as they are now, the copy
    /// nearest the row it was on; on the same row, kept within the list,
    /// where it is gone or has lost a copy.
    fn find_again(&mut self, lit: Option<Lit>) {
        follow(
            &self.tracks,
            &mut self.tracklist,
            lit,
            &self.favourites.tracks,
        );
        let (len, rows) = (self.list_len(), self.list_visible());
        settle(&mut self.tracklist, len, rows);
    }

    /// The rows of its track list the page on screen draws at this size,
    /// which the keys scroll it against.
    fn page_list_rows(&self) -> usize {
        let head = (self.artist).head(self.last_main_width, self.last_main_height);
        self.page_list_rows_under(head)
    }

    /// The same with the page's header drawn as `head`.
    fn page_list_rows_under(&self, head: artistview::Head) -> usize {
        let Some(page) = self.artist.page.as_ref() else {
            return 0;
        };
        let shown = self.page_list_len(page);
        let (scroll, width, height) = (
            self.artist.scroll,
            self.last_main_width,
            self.last_main_height,
        );
        let height = artistview::tracks_height(page, shown, scroll, head, width, height);
        tracklist::visible_rows_of(height, None, tracklist::Chrome::Bare)
    }

    /// The window of the page's track list about to be drawn over its
    /// cursor, and the page scrolled to the section the selection is in.
    fn settle_page_window(&mut self) {
        let Some(page) = self.artist.page.as_ref() else {
            return;
        };
        let len = self.page_list_len(page);
        let whole = self.page_list_rows_under(artistview::Head::Whole);
        let compact = compacthead::fits(self.last_main_width)
            .then(|| self.page_list_rows_under(artistview::Head::Compact));
        (self.artist.tracks).settle_under(len, (whole, compact), self.filtering);

        // Under an open bio no section is drawn: they wait where they were.
        if self.artist.bio_open {
            return;
        }
        let selected = self.artist.lit().unwrap_or_default();
        let present = artistview::Section::present(page);
        let at = present.iter().position(|s| *s == selected).unwrap_or(0);
        // Never back up, where the sections above would fit again: they bring
        // the whole header back in place of the compact one, and what fitted
        // under that may not under it. The page would jump with each frame.
        while at >= self.artist.scroll + self.page_sections_in_view(page, len).max(1) {
            self.artist.scroll += 1;
        }
    }

    /// The sections of `page` drawn whole from its scroll, under a list of
    /// `shown` tracks.
    fn page_sections_in_view(&self, page: &crate::library::ArtistPage, shown: usize) -> usize {
        let (width, height) = (self.last_main_width, self.last_main_height);
        let head = self.artist.head(width, height);
        artistview::sections_in_view(page, shown, self.artist.scroll, head, width, height)
    }

    /// How many of its tracks `page`'s list shows.
    fn page_list_len(&self, page: &crate::library::ArtistPage) -> usize {
        let (list, hearts) = (&self.artist.tracks, &self.favourites.tracks);
        tracklist::visible(&page.top_tracks, list, hearts).len()
    }

    /// The cursor and the window of the page's track list within the rows
    /// it shows.
    fn settle_page_list(&mut self) {
        let rows = self.page_list_rows();
        let len = self.artist.page.as_ref().map(|p| self.page_list_len(p));
        if let Some(len) = len {
            settle(&mut self.artist.tracks, len, rows);
        }
    }

    /// The length of a playlist whose `held` tracks have arrived, kept on its
    /// entry in the list: no service lists one the same way, so the TIME
    /// column fills in as playlists are opened. Only when they are all of
    /// it -- some services send a long playlist's first page -- and only
    /// when they say how long they are.
    fn note_playlist_length(&mut self, uuid: &str, held: usize, total: std::time::Duration) {
        let Some(playlist) = self.playlists.iter_mut().find(|p| p.uuid == uuid) else {
            return;
        };
        let whole = playlist.track_count == 0 || held >= playlist.track_count as usize;
        if !whole || total.is_zero() {
            return;
        }
        playlist.duration = Some(total);
        // The collection home's playlist cards carry the length too.
        self.refresh_collection_home();
    }

    /// The list of playlists again, keeping the lengths added up so far for
    /// the ones that come back without one and still hold as many tracks.
    fn on_playlists_loaded(
        &mut self,
        mut playlists: Vec<crate::library::Playlist>,
    ) -> Option<Action> {
        self.reading_over(sidebar::Section::Playlists, Reading::Read);
        let known: std::collections::HashMap<&str, (u32, std::time::Duration)> = self
            .playlists
            .iter()
            .filter_map(|p| Some((p.uuid.as_str(), (p.track_count, p.duration?))))
            .collect();
        for playlist in playlists.iter_mut().filter(|p| p.duration.is_none()) {
            playlist.duration = known
                .get(playlist.uuid.as_str())
                .filter(|(count, _)| *count == playlist.track_count)
                .map(|(_, length)| *length);
        }
        // A listing may go on naming the service's cover after a picture
        // was given here, so that word does not undo a cover held as one
        // that can come off: a removal that changes nothing costs less
        // than one refused.
        for playlist in playlists.iter_mut().filter(|p| !p.cover_origin.removable()) {
            let held = self.playlists.iter().find(|h| h.uuid == playlist.uuid);
            if let Some(held) = held.filter(|h| h.cover_origin.removable()) {
                playlist.cover_origin = held.cover_origin.clone();
            }
        }
        let before = self.playlists_taking_tracks();
        self.keep_lit(|app| app.playlists = playlists);
        let now = self.playlists_taking_tracks();
        if let Some(prompt) = &mut self.prompt {
            playlistedit::keep_lit(prompt, &before, &now);
        }
        self.refresh_collection_home();
        None
    }

    fn on_artist_loaded(
        &mut self,
        request: RequestId,
        page: crate::library::ArtistPage,
    ) -> Option<Action> {
        // Same rule as any other reply: one for a view the user has
        // since left would arrive under the wrong heading, and must
        // not end the wait of the one on screen.
        match self.open.as_ref() {
            Some(open) if open.request == request => {
                self.awaiting = false;
                self.artist.page = Some(page);
                // What was typed over the wait is for the page's own box.
                self.artist.tracks.filter = std::mem::take(&mut self.tracklist.filter);
                // The first page of the singles is read as the artist's
                // lands, as Sonora reads it. A read the page before this
                // one asked for may have been dropped as late: it holds
                // this one back from nothing.
                self.artist.reading = false;
                self.more_singles(request)
            }
            _ => {
                tracing::info!("dropping the page for {:?}", page.name);
                None
            }
        }
    }

    /// Every artist's or album's page held with the request it was read
    /// for: the one on screen, and those in the views back and forward.
    fn artists(&mut self) -> impl Iterator<Item = (RequestId, &mut artistview::Open)> {
        let held = self.back.iter_mut().chain(&mut self.forward);
        let held = held.map(|level| (level.open.as_ref(), &mut level.artist));
        std::iter::once((self.open.as_ref(), &mut self.artist))
            .chain(held)
            .filter_map(|(open, artist)| Some((open?.request, artist)))
    }

    /// The next page of the singles of the artist whose page `request`
    /// opened, asked for unless one is on its way or none is left.
    fn more_singles(&mut self, request: RequestId) -> Option<Action> {
        let (_, artist) = self.artists().find(|(asked, _)| *asked == request)?;
        let feed = artist.page.as_ref()?.releases.clone()?;
        if std::mem::replace(&mut artist.reading, true) {
            return None;
        }
        Some(Action::ReadSingles { request, feed })
    }

    /// A page of an artist's singles let into their page, where it is
    /// still held, and into the grid of them on screen.
    fn on_singles_read(
        &mut self,
        request: RequestId,
        records: crate::catalogue::Discography,
    ) -> Option<Action> {
        if let Some((_, artist)) = self.artists().find(|(asked, _)| *asked == request) {
            artist.list(records);
        }
        self.follow_singles();
        // A page that leaves the cursor near the last card: the next one
        // at once.
        self.read_on()
    }

    /// The view `request` opened, the cards it holds and whether it still
    /// waits for them: the one on screen, or one kept the way back or
    /// forward.
    fn opened_cards(&mut self, request: RequestId) -> Option<OpenedCards<'_>> {
        let held = self.back.iter_mut().chain(&mut self.forward);
        let held = held.map(|l| (l.open.as_mut(), &mut l.open_cards, &mut l.awaiting));
        let up = (self.open.as_mut(), &mut self.open_cards, &mut self.awaiting);
        let mut views = std::iter::once(up).chain(held);
        views.find_map(|(open, cards, awaiting)| {
            let open = open.filter(|open| open.request == request)?;
            Some((open, cards, awaiting))
        })
    }

    /// A page of the accounts around one let into the list `request`
    /// opened, wherever it is kept, each account once: a listing that
    /// shifts between two pages repeats someone.
    fn on_people_read(
        &mut self,
        request: RequestId,
        cards: Vec<carousel::Card>,
        more: Option<crate::catalogue::PeopleFeed>,
    ) -> Option<Action> {
        let (open, held, awaiting) = self.opened_cards(request)?;
        // Kept the way back or forward, it has its page too: coming back
        // to it asks for nothing again.
        *awaiting = false;
        let reading = false;
        open.people = more.map(|feed| People { feed, reading });
        for card in cards {
            // By what it opens: an artist among them names no account.
            if !held.iter().any(|kept| kept.target == card.target) {
                held.push(card);
            }
        }
        // A page that leaves the cursor near the last card: the next one
        // at once.
        self.more_people()
    }

    /// The next page of the list of people on screen, asked for as the
    /// cursor comes within [`READ_ON`] cards of the last one shown, unless
    /// one is on its way or none is left: Sonora's list reads on as its
    /// last rows come into sight. Under a filter those shown are the ones
    /// it keeps, as for an artist's singles, so that it is over the whole
    /// list and not the pages read so far.
    fn more_people(&mut self) -> Option<Action> {
        // Asked at every turn of the loop, over any view.
        self.open_people()?;
        let held = self.kept_items(self.sidebar.section()).len();
        let at = self.open_grid.selected;
        let open = self.open.as_mut()?;
        let request = open.request;
        let people = open.people.as_mut().filter(|people| !people.reading)?;
        if at + READ_ON < held {
            return None;
        }
        people.reading = true;
        let feed = people.feed.clone();
        Some(Action::ReadPeople { request, feed })
    }

    /// The page `request` opened, on screen or held in the views back and
    /// forward; none once its view is closed.
    fn page_opened_by(&mut self, request: RequestId) -> Option<&mut crate::library::ArtistPage> {
        let (_, held) = self.artists().find(|(asked, _)| *asked == request)?;
        held.page.as_mut()
    }

    /// What the service lists under an album's songs let into the page
    /// `request` opened.
    fn on_album_rail(
        &mut self,
        request: RequestId,
        rail: crate::library::AlbumRail,
    ) -> Option<Action> {
        let page = self.page_opened_by(request)?;
        page.singles = rail.versions;
        page.albums = rail.by_artist;
        page.appears_on = rail.related;
        page.similar = rail.artists;
        None
    }

    /// The view the one on screen was opened from, where that one is the
    /// EPs and singles of an artist's page opened whole, or the other
    /// versions an album's page keeps in their place: a section opened
    /// whole is the one grid of cards a page opens, and the page left
    /// says which.
    fn singles_whole(&self) -> Option<&Level> {
        let below = self.back.last().filter(|_| !self.open_cards.is_empty())?;
        let page = below.artist.page.as_ref()?;
        let singles = artistview::Section::Singles;
        (below.artist.section == singles.index() && !page.singles.is_empty()).then_some(below)
    }

    /// The EPs and singles opened whole listed again from the page they
    /// were opened from, which may have read on since, on the card lit.
    fn follow_singles(&mut self) {
        let below = self.singles_whole();
        let Some(page) = below.and_then(|below| below.artist.page.as_ref()) else {
            return;
        };
        let now = artistview::cards(page, artistview::Section::Singles);
        self.open_grid.follow(&self.open_cards, &now);
        self.open_cards = now;
    }

    /// The next page of an artist's singles, asked for as the cursor
    /// comes within [`READ_ON`] cards of the last one held, in their row
    /// or in that row opened whole: Sonora's grid reads on as its last
    /// rows come into sight.
    fn read_on(&mut self) -> Option<Action> {
        let whole = self.singles_whole();
        let (open, artist) = match whole {
            Some(below) => (below.open.as_ref(), &below.artist),
            None => (self.open.as_ref(), &self.artist),
        };
        let (request, page) = (open?.request, artist.page.as_ref()?);
        // Asked at every turn of the clock: nothing is counted for a
        // page with no more to read, or with a read on its way.
        if artist.reading || page.releases.is_none() {
            return None;
        }
        let (at, held) = match whole {
            Some(_) => {
                let shown = self.kept_items(self.sidebar.section()).len();
                (self.open_grid.selected, shown)
            }
            None => {
                let row = &artist.rows[artistview::Section::Singles.index()];
                (row.selected, page.singles.len())
            }
        };
        (at + READ_ON >= held).then(|| self.more_singles(request))?
    }

    /// A song's page, and what is read for it once it shows.
    fn on_song_reply(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::SongLoaded { request, page } => self.on_song_loaded(request, *page),
            Action::SongsLike { request, tracks } => {
                self.let_into_song(request, |song| song.like = tracks)
            }
            Action::SongAudience { request, audience } => {
                self.let_into_song(request, |song| song.audience = *audience)
            }
            Action::SongWaveform { request, wave } => {
                self.let_into_song(request, |song| song.wave = Some(*wave))
            }
            Action::SongComments { request, comments } => {
                self.let_into_song(request, |song| song.comments = comments)
            }
            Action::SongHeld { request, holding } => {
                self.let_into_song(request, |song| song.holding = holding)
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    fn on_song_loaded(
        &mut self,
        request: RequestId,
        page: crate::library::SongPage,
    ) -> Option<Action> {
        // Same rule as any other reply.
        match self.open.as_ref() {
            Some(open) if open.request == request => {
                self.awaiting = false;
                let seed = page.track.id.clone();
                self.song = songview::Open::of(page);
                // What plays after it and what listeners made of it are
                // read once the page shows, as Sonora reads them: a
                // station is slower than a song, and the counts change
                // with every play.
                Some(Action::ReadListening { request, seed })
            }
            _ => {
                tracing::info!("dropping the page of {:?}", page.track.title);
                None
            }
        }
    }

    /// What was read for the song's page `request` opened let into it,
    /// where it is still the one open.
    fn let_into_song(
        &mut self,
        request: RequestId,
        change: impl FnOnce(&mut songview::Open),
    ) -> Option<Action> {
        let asked = self.songs().find(|(asked, _)| *asked == request);
        if let Some((_, song)) = asked {
            song.let_in(change);
        }
        None
    }

    /// The song of each page held, by the request the page was read for.
    fn song_pages(&mut self) -> Vec<(RequestId, crate::domain::TrackId)> {
        let song = |(request, song): (RequestId, &mut songview::Open)| {
            let page = song.page.as_ref()?;
            Some((request, page.track.id.clone()))
        };
        self.songs().filter_map(song).collect()
    }

    /// Every song's page held with the request it was read for: the one on
    /// screen, and those in the views back and forward.
    fn songs(&mut self) -> impl Iterator<Item = (RequestId, &mut songview::Open)> {
        let held = self.back.iter_mut().chain(&mut self.forward);
        let held = held.map(|level| (level.open.as_ref(), &mut level.song));
        std::iter::once((self.open.as_ref(), &mut self.song))
            .chain(held)
            .filter_map(|(open, song)| {
                song.page.as_ref()?;
                Some((open?.request, song))
            })
    }

    fn on_page_loaded(&mut self, request: RequestId, page: home::HomeState) -> Option<Action> {
        // Same rule as any other reply.
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.request != request)
        {
            let whose = page.account.as_ref().map(|account| &account.name);
            let name = whose.or(page.heading.as_ref());
            tracing::info!("dropping the page {name:?}, no longer open");
            return None;
        }
        // The reply that was waited for: the pane stops waiting.
        self.awaiting = false;
        // A genre is a page of rows, so it is drawn by the rows
        // renderer under its own heading -- not by `open`, which
        // hands the pane to the collection view. It used to set
        // `open` as well, and that view draws `open_cards`, which
        // a page of rows never fills: the pane went empty and
        // opening a genre looked like it did nothing at all.
        self.open = None;
        self.opened_page = Some(page);
        None
    }

    fn search_sent(&mut self) -> Option<Action> {
        if let Some(state) = self.search.as_mut() {
            state.pending = true;
            state.landed = false;
        }
        None
    }

    /// The searches an answer about `query` goes to: the one on screen, and
    /// those left before they were answered, back and forward. One left with
    /// its whole answer keeps it: the same words searched for again would
    /// put the first kinds they find in its place.
    fn searches_for<'a>(&'a mut self, query: &'a str) -> impl Iterator<Item = &'a mut SearchState> {
        let held = self.back.iter_mut().chain(&mut self.forward);
        let held = held.filter_map(|level| level.search.as_mut());
        let shown = self.search.as_mut().into_iter();
        shown
            .chain(held.filter(|state| state.pending))
            .filter(move |state| words(&state.query) == query)
    }

    /// Results for the search out: what it has found so far while
    /// `more` is on its way, or its whole answer.
    fn on_search_landed(&mut self, results: crate::search::Results, more: bool) -> Option<Action> {
        // A reply for a query the user has since retyped would show
        // results under text that no longer produced them.
        let mut out = self.searches_for(&results.query).peekable();
        if out.peek().is_none() {
            tracing::info!(
                "dropping results for {:?}, no longer waited for",
                results.query
            );
        }
        for state in out {
            state.pending = more;
            let shown = std::mem::replace(&mut state.results, results.clone());
            match std::mem::replace(&mut state.landed, true) {
                true => state.carry_place(&shown),
                false => state.start_place(),
            }
        }
        None
    }

    fn queue_next(&mut self) -> Option<Action> {
        if self.move_to_playable(true, |queue| queue.next().is_some()) {
            return Some(Action::PlayQueued);
        }
        // An empty queue has nothing playing, whatever the bar said; one
        // that stayed where it was goes on playing what it holds.
        if self.queue.current().is_none() {
            self.now_playing.playing = false;
        }
        None
    }

    fn queue_previous(&mut self) -> Option<Action> {
        if self.move_to_playable(false, |queue| queue.previous().is_some()) {
            return Some(Action::PlayQueued);
        }
        None
    }

    /// The service `id` answered. The others stay as they are now: one may
    /// have been switched off while this one waited to be approved.
    fn on_scrobbler_linked(
        &mut self,
        id: &'static str,
        answer: Result<Option<crate::scrobble::Linked>, String>,
    ) -> Option<Action> {
        self.linking.retain(|service| *service != id);
        if self.linking.is_empty() {
            self.end_wait("linking the scrobblers");
        }
        let known = self.scrobblers.iter().any(|l| l.service.id() == id);
        if !known && matches!(answer, Ok(None)) {
            // Half of a pair typed: nothing is linked by it, nor taken out.
            return None;
        }
        let linked = answer.unwrap_or_else(|why| {
            self.link_refusals.push(why);
            None
        });
        let others = self.scrobblers.iter().filter(|l| l.service.id() != id);
        self.scrobble_to(others.cloned().chain(linked).collect());
        // What the last run could not send goes to the account now linked.
        self.scrobble_outbox.send_waiting(id);
        None
    }

    /// Listens go to `linked` from here on, which is kept for the next run.
    /// It is said with what was refused, on one line: once every service
    /// that answers at once has, without the minutes a browser may take.
    fn scrobble_to(&mut self, linked: Vec<crate::scrobble::Linked>) {
        let was_on = self.scrobblers.iter().any(|l| l.enabled);
        crate::scrobble::store(self.scrobble_file.as_deref(), &linked);
        self.scrobblers = linked;
        let soon = |id: &&'static str| !crate::scrobble::approved_in_browser(id);
        if self.linking.iter().any(soon) {
            return;
        }
        let mut words = Vec::new();
        let on: Vec<String> = (self.scrobblers.iter().filter(|l| l.enabled))
            .map(|l| l.label())
            .collect();
        if !on.is_empty() {
            words.push(format!("scrobbling to {}", on.join(", ")));
        } else if was_on {
            // Only worth a word when something was scrobbled to before:
            // at start, no scrobbler is the ordinary case.
            words.push("scrobbling off".to_string());
        }
        // A refusal is said whatever else happened: a token typed
        // wrong in Settings read "set" and nothing else. An address it
        // quotes loses its query: Maloja's holds the API key.
        let refused = self.link_refusals.drain(..);
        words.extend(refused.map(|why| music::redact(&why).into_owned()));
        if !words.is_empty() {
            self.tell(words.join("; "));
        }
    }

    /// A service that refuses every listen is said, as the music plays on
    /// and nothing else shows that none is filed.
    fn on_scrobbler_answered(
        &mut self,
        to: crate::scrobble::Linked,
        answer: crate::scrobble::Answer,
    ) -> Option<Action> {
        let id = to.service.id();
        // Sent before the account was switched off or linked with another
        // token, it says nothing of the one linked now.
        let current = self
            .scrobblers
            .iter()
            .any(|l| l.enabled && l.service.id() == id && l.account == to.account);
        if current && self.scrobble_outbox.answered(id, answer) {
            // After what is up, which may be the word `u` takes back, or
            // another service's refusal: neither is said twice.
            let refuses = format!("{} refuses your listens, see Settings", to.label());
            self.held.push_back(refuses);
            self.say_held();
        }
        None
    }

    fn on_half_page(&mut self, down: bool) -> Option<Action> {
        // An arrow pressed as many times as half the screen holds: every
        // view's own idea of down applies, and so does the scrolling. Not
        // `j` or `k`, which the config may have given another action.
        let arrow = if down { KeyCode::Down } else { KeyCode::Up };
        let key = KeyEvent::new(arrow, crossterm::event::KeyModifiers::NONE);
        // Counted in lines of links, it ends as it leaves their block: a row
        // of covers is as tall as many.
        let (links, row) = (self.above_links().is_some(), self.rows_on_screen().row);
        let mut asked = None;
        for _ in 0..self.half_page() {
            if links && self.rows_on_screen().row != row {
                break;
            }
            let next = match self.on_key(key) {
                Some(
                    step @ (Action::TrackNext
                    | Action::TrackPrevious
                    | Action::RowNext
                    | Action::RowPrevious),
                ) => self.on_vertical_action(step),
                other => other,
            };
            // What a press at the end of a list reads, more comments or
            // older releases, is for the loop to send. One at most: the list
            // waits for it before it asks again.
            asked = asked.or(next);
        }
        asked
    }

    /// Why no similar song can follow the queue, whatever the switch says;
    /// none where one can. Sonora's switch cannot be pressed there.
    pub fn nothing_follows(&self) -> Option<&'static str> {
        let finds = self.session.as_ref().is_none_or(|s| s.has_radio());
        // A station never runs out, and no service makes a radio of one.
        let end = self.queue_end().or(self.now_playing.track.as_ref());
        let station = end.is_some_and(|end| crate::catalogue::Session::is_station(&end.id));
        match self.queue.repeat {
            _ if !finds => Some("this service finds no similar songs to follow the queue"),
            _ if station => Some("a radio station has no end for songs to follow"),
            crate::playback::Repeat::All => Some("the queue repeats: it has no end to follow"),
            _ => None,
        }
    }

    fn toggle_autoplay(&mut self) -> Option<Action> {
        if let Some(why) = self.nothing_follows() {
            self.say(why);
            return None;
        }
        self.config.playback.autoplay = !self.config.playback.autoplay;
        self.autoplay_changed();
        if !self.save_config() {
            return None;
        }
        self.say(if self.config.playback.autoplay {
            "autoplay on"
        } else {
            "autoplay off"
        });
        None
    }

    /// Turned off, autoplay takes the songs it found and that are still to
    /// come out of the queue, as Sonora's does: the music then stops at the
    /// end of what was asked for. The song playing plays on, and turning it
    /// on again brings nothing back before the queue nears its end.
    fn autoplay_changed(&mut self) {
        // A radio that named only songs queued then has some to bring once
        // they left.
        self.queue.forget_dead_ends();
        if !self.config.playback.autoplay {
            self.leave_autoplay_out();
        }
    }

    /// Repeated whole, the queue has no end for songs to follow: those
    /// autoplay found leave it, as in Sonora, or they would come round with
    /// what was asked for.
    fn set_repeat(&mut self, repeat: crate::playback::Repeat) {
        self.queue.repeat = repeat;
        if repeat == crate::playback::Repeat::All {
            self.queue.forget_dead_ends();
            self.leave_autoplay_out();
        }
    }

    fn leave_autoplay_out(&mut self) {
        let (row, before) = (self.queue_list.selected, self.queue.len());
        self.queue_list.selected = self.queue.leave_autoplay_out(row);
        // As for a row taken out by hand: the covers of those that left
        // stay up otherwise.
        if self.queue.len() < before {
            self.repaint = Repaint::Wipe;
        }
    }

    fn fetch_track_album(&mut self, id: crate::domain::TrackId) -> Option<Action> {
        let track = self.selected_track()?;
        let title = album_heading(&track);
        let target = Some(Collection::TrackAlbum(id));
        self.open_for(
            target,
            false,
            title,
            track.artist.clone(),
            track.cover.clone(),
        );
        None
    }

    fn fetch_track_artist(&mut self, id: crate::domain::TrackId) -> Option<Action> {
        let track = self.selected_track()?;
        let target = Some(Collection::TrackArtist(id));
        self.open_for(
            target,
            true,
            first_artist(&track.artist),
            String::new(),
            None,
        );
        None
    }

    fn on_open_target(
        &mut self,
        request: RequestId,
        target: Collection,
        title: String,
        subtitle: String,
        cover: Option<String>,
    ) -> Option<Action> {
        let round = matches!(target, Collection::Artist(_));
        let next = self.next_request();
        match self.open.as_mut() {
            // The view that asked, by its request: a wait for
            // another track, opened since, must not take this.
            Some(open) if open.request == request => {
                open.title = title;
                open.subtitle = subtitle;
                open.cover = cover;
                open.round_cover = round;
                // Now known, and not yet fetched: the loop does.
                open.target = Some(target);
                open.request = next;
            }
            // The wait was left before the track came back: the
            // same rule as any other late reply.
            _ => tracing::info!("dropping {title:?}, no longer waited for"),
        }
        None
    }

    fn on_queue_radio(
        &mut self,
        seed: crate::domain::TrackId,
        tracks: Vec<crate::domain::Track>,
    ) -> Option<Action> {
        self.autoplay_fetching = false;
        self.queue.mark_answered(&seed);
        // An answer for an end the queue no longer has (a track added,
        // another album started) belongs behind nothing now; the new end
        // is asked about in its turn. One asked for before autoplay was
        // turned off, or the queue repeated, is wanted no more than the
        // songs that left with it.
        let wanted = self.config.playback.autoplay && self.nothing_follows().is_none();
        if !wanted || self.queue_end().is_none_or(|end| end.id != seed) {
            return self.next_autoplay_seed();
        }
        // Marked as autoplay, which is what it is: what TIDAL
        // suggested following the end of the queue. That marking
        // is what lets the next album the user starts throw it away
        // rather than play a radio chosen for a track from twenty
        // minutes ago.
        //
        // Appended, never started: whatever is playing moves on to
        // it by itself. The one exception is a queue that ran out
        // before this landed -- then nothing is playing, and the
        // first of these has to be started by hand.
        let lit = self.queue.uid_at(self.queue_list.selected);
        self.queue.append_autoplay(tracks);
        // What autoplay found and was heard has left: from there the cursor
        // goes to the track playing.
        self.follow_queue_cursor(lit, self.queue.position());
        if self.queue_end().is_some_and(|end| end.id == seed) {
            // A station of what was already heard leaves the end of the
            // queue where it was: asked again, it answers the same.
            self.queue.mark_dead_end(seed);
        }
        if self.ran_dry && self.move_to_playable(true, |queue| queue.next().is_some()) {
            self.ran_dry = false;
            return Some(Action::PlayQueued);
        }
        self.next_autoplay_seed()
    }

    fn on_favourite_ids(&mut self, ids: crate::library::FavouriteIds) -> Option<Action> {
        // A section sorted or kept by its hearts has none to go by until they
        // are read: what its cursor is on meanwhile is not what was lit.
        match self.favourites.albums.read {
            true => self.keep_lit(|app| app.favourites.read(ids)),
            false => self.favourites.read(ids),
        }
        None
    }

    /// `F` favourites what is under the cursor and `!` pins it.
    fn on_favourable_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Char('!') => self.pin_selected(),
            _ => self.favour_selected(),
        }
    }

    /// What `F` does: put the playlist, album or artist under the cursor
    /// among the favourites, or take it out.
    ///
    /// Not one of the listener's own playlists: taken out of the library, it
    /// is deleted on Apple Music and Spotify, which `D` asks about first.
    /// Whose a playlist is, only the library's list says, so none comes out
    /// before that list is in.
    fn favour_selected(&mut self) -> Option<Action> {
        // The page of an account that can be followed is what the key is
        // for there, as an artist's is, whatever the cursor is on.
        if let Some(who) = self.account_to_follow() {
            let (id, name) = (who.id.clone(), who.name.clone());
            if self.follows_asked.contains(&id) {
                self.say(format!("{name}: its change of follow is still on its way"));
                return None;
            }
            self.follows_asked.push(id);
            return Some(Action::ToggleFollow);
        }
        let (what, name) = self.selected_favourable()?;
        let Favourable::Playlist(uuid) = &what else {
            return Some(Action::ToggleFollow);
        };
        if self.playlists.iter().any(|p| p.owned && p.uuid == *uuid) {
            let deletes = self.keymap.fill("{D} deletes it");
            self.say(format!("{name} is yours: {deletes}"));
            return None;
        }
        if self.playlists.is_empty() && self.is_favourite(&what) {
            let unread = "your playlists are not read yet: {F} again once they are";
            self.say(self.keymap.fill(unread));
            return None;
        }
        Some(Action::ToggleFollow)
    }

    /// The account whose page is in sight, where the listener may follow
    /// it: what `F` is for there, whatever the cursor is on, as on an
    /// artist's page.
    pub fn account_to_follow(&self) -> Option<&crate::library::AccountPage> {
        let who = self.in_sight(self.opened_page.as_ref())?.account.as_ref()?;
        who.followed.map(|_| who)
    }

    /// A follow taken, or let go, on every copy held of the pages of the
    /// accounts `theirs` picks: the one up, and those the way back and
    /// forward keep. Each counts it once, and has its links built again
    /// from what it then says.
    fn mark_followed(
        &mut self,
        theirs: impl Fn(&crate::library::AccountPage) -> bool,
        followed: bool,
    ) {
        let kept = self.back.iter_mut().chain(&mut self.forward);
        let kept = kept.filter_map(|level| level.opened_page.as_mut());
        for page in kept.chain(self.opened_page.as_mut()) {
            if let Some(who) = page.account.as_mut().filter(|who| theirs(who)) {
                who.follow(followed);
                relink(page);
            }
        }
    }

    /// The service's answer to the follow of an account, or to the end of
    /// one. Taken, each copy of its page says so and the artist it also is
    /// is followed with it; turned down, why is said and nothing changes.
    fn on_account_followed(
        &mut self,
        (id, name): (String, String),
        artist: Option<String>,
        followed: bool,
        refused: Option<String>,
    ) -> Option<Action> {
        self.follows_asked.retain(|asked| *asked != id);
        if let Some(why) = refused {
            return self.on_error(why);
        }
        // A page of theirs still on its way set out before the service
        // took this and may say what was: it is asked for again.
        let waited = Some(Collection::User(id.clone()));
        if self.open.as_ref().is_some_and(|open| open.target == waited) {
            let again = self.next_request();
            self.open.iter_mut().for_each(|open| open.request = again);
        }
        self.mark_followed(|who| who.id == id, followed);
        let Some(artist) = artist else {
            self.say(match followed {
                true => format!("Following {name}"),
                false => format!("Unfollowed {name}"),
            });
            return None;
        };
        self.on_follow_changed(Favourable::Artist(artist), name, followed)
    }

    /// What the page of the account behind what the pane shows is asked for
    /// by: whoever liked a song or is a fan of it under the cursor down its
    /// page, the owner of the playlist under the cursor, else of the one
    /// open, else whose page it is, here or on its way.
    fn account_in_sight(&self) -> Option<String> {
        let on_song = self.showing() == Showing::Song;
        let listener = self.song.account().filter(|_| on_song);
        let listener = listener.map(str::to_owned);
        let card = self.selected_card().and_then(|card| card.account);
        let open = self.in_sight(self.open.as_ref());
        let open = open.and_then(|open| match open.target.as_ref() {
            Some(Collection::User(id)) => Some(id.clone()),
            _ => open.owner.clone(),
        });
        let page = self.in_sight(self.opened_page.as_ref());
        let whose = || Some(page?.account.as_ref()?.id.clone());
        listener.or(card).or(open).or_else(whose)
    }

    /// The comment `@` is for: the one picked in the comments pane, or the
    /// one the cursor is on down a song's page, while that page is what
    /// the pane shows and not under a search.
    fn comment_in_hand(&self) -> Option<&music::Comment> {
        if self.comments.open {
            return self.comments.picked();
        }
        let on_page = self.showing() == Showing::Song;
        self.song.comment().filter(|_| on_page)
    }

    /// Take the pane for the page of the account `id`, unless it is up
    /// already.
    fn open_page_of(&mut self, id: String) {
        let target = Collection::User(id);
        if !self.already_showing(&target, "") {
            // Headed as Sonora heads the page, until it says who it is.
            self.open_for(Some(target), false, "Profile".into(), String::new(), None);
        }
    }

    /// What `@` does: open the page of the account behind what is under the
    /// cursor or open, a playlist's owner or whoever wrote a comment, and
    /// the listener's own where nothing names another.
    fn open_account(&mut self) -> Option<Action> {
        let session = self.session.clone()?;
        if !session.keeps_accounts() {
            self.say(crate::catalogue::NO_ACCOUNTS);
            return None;
        }
        // A comment opens the page of whoever wrote it, as Sonora links
        // their name to it; one whose author has no id opens none, and
        // never the listener's own.
        if let Some(author) = self.comment_in_hand().map(|c| c.author.id.clone()) {
            if author.is_empty() {
                self.say("this comment does not say whose it is");
                return None;
            }
            self.open_page_of(author);
            self.shut_panes();
            return None;
        }
        // A playlist that does not say whose it is is not the listener's
        // for that: only one the library says they made opens their page.
        let open = self.in_sight(self.open.as_ref());
        let open = open.and_then(|open| open.target.clone());
        let in_sight = self.selected_collection().or(open);
        let playlist = matches!(in_sight, Some(Collection::Playlist(_)));
        let theirs = !playlist || self.playlist_in_hand().is_some_and(|p| p.owned);
        let own = || session.own_account().filter(|_| theirs).map(str::to_owned);
        let Some(id) = self.account_in_sight().or_else(own) else {
            self.say(match playlist {
                true => "this playlist does not say whose it is",
                false => "nothing here names an account",
            });
            return None;
        };
        self.open_page_of(id);
        None
    }

    /// What `!` does: pin the playlist, album or artist under the cursor,
    /// as `F` finds it, to the top of the library, or take its pin off.
    fn pin_selected(&mut self) -> Option<Action> {
        let (what, name) = self.selected_favourable()?;
        if !self.session.as_ref().is_some_and(|s| s.keeps_pins()) {
            self.say(crate::catalogue::NO_PINS);
            return None;
        }
        let pinned = self.pins.kept.as_ref().map(|kept| !kept.contains(&what));
        let Some(pinned) = pinned else {
            let reading = "the pins are being read: {!} again once they are";
            self.say(self.keymap.fill(reading));
            return Some(Action::LoadPins);
        };
        if self.pins.pending.contains(&what) {
            self.say(format!("{name}: its change of pin is still on its way"));
            return None;
        }
        Some(Action::SetPinned(Pinning { what, name, pinned }))
    }

    /// Whether an answer comes from the session signed in now: one from a
    /// session since left is about another account.
    fn ours(&self, from: &std::sync::Arc<crate::catalogue::Session>) -> bool {
        let current = self.session.as_ref();
        current.is_some_and(|s| std::sync::Arc::ptr_eq(s, from))
    }

    /// Whether `answer` is taken from the session `from`: any is while that
    /// is the one signed in. Once its folders were read again into another,
    /// for tags just written, what it changed still counts: a playlist waits
    /// for the word of its last move to send the next, and the hearts and
    /// the playlists show no change they are not told of. What it read is as
    /// the tags were, and is asked again.
    fn takes(&self, from: &std::sync::Arc<crate::catalogue::Session>, answer: &Action) -> bool {
        let tells_a_change = matches!(
            answer,
            Action::PlaylistReordered { .. }
                | Action::PlaylistsLoaded(..)
                | Action::FavouriteChanged { .. }
                | Action::FollowChanged { .. }
        );
        let current = self.session.as_ref();
        self.ours(from) || (tells_a_change && current.is_some_and(|s| s.same_sign_in(from)))
    }

    /// The pins as `change` leaves them, each grid they order kept on the
    /// card it was on, which they may have moved: what the listener had
    /// lit, behind a page or a search too, is still what Enter, `x` or
    /// `!` act on, and on a card just pinned `!` again takes the pin off.
    fn repin(&mut self, change: impl FnOnce(&mut Pins)) {
        self.keep_lit(|app| change(&mut app.pins));
    }

    /// Make `change`, the selection of each library grid, and of the folder
    /// open, kept on the card it was on wherever the change moved it: see
    /// [`grid::GridState::follow`].
    fn keep_lit<T>(&mut self, change: impl FnOnce(&mut Self) -> T) {
        use sidebar::Section::{Albums, Playlists, Profiles, Radio, Releases};
        let sections = [Playlists, Albums, Profiles, Radio, Releases];
        let listed = sections.map(|section| self.cards_by_id(section));
        let filed = self.opened_folder_cards();
        change(self);
        for (section, (before, was_sorted)) in sections.into_iter().zip(&listed) {
            let (now, sorted) = self.cards_by_id(section);
            let lists = [(before.as_slice(), *was_sorted), (now.as_slice(), sorted)];
            self.section_grid(section).follow_in(lists);
        }
        if let (Some(before), Some(now)) = (filed, self.opened_folder_cards()) {
            self.open_grid.follow(&before, &now);
        }
    }

    /// The cards the grid of `section` lists, a radio station's pointing at
    /// the station by its id: the track it plays changes with the name, the
    /// address and the logo `m` gives it, and two may have one address. With
    /// whether the listener has them sorted.
    fn cards_by_id(&self, section: sidebar::Section) -> (Vec<carousel::Card>, bool) {
        let items = self.section_items(section);
        let mut cards: Vec<_> = items.iter().map(grid::Item::card).collect();
        if section == sidebar::Section::Radio {
            for (card, station) in cards.iter_mut().zip(&self.stations) {
                card.target = Some(carousel::Target::Station(station.id.clone()));
            }
        }
        (cards, self.section_sort(section).is_some())
    }

    /// The service's answer to a change of pin, said, and the pins as it
    /// lists them after, or, where they were not read again, as it said.
    fn on_pinned(
        &mut self,
        from: &std::sync::Arc<crate::catalogue::Session>,
        Pinning { what, name, pinned }: Pinning,
        answer: Result<music::PinOutcome, String>,
        read: Option<PinsRead>,
    ) -> Option<Action> {
        if !self.ours(from) {
            return None;
        }
        self.pins.pending.retain(|p| *p != what);
        let said = match answer {
            Err(e) => return self.on_error(format!("the pin of {name} is as it was: {e}")),
            Ok(music::PinOutcome::Outside) => {
                format!("{name} is not pinned: the service pins only what is in the library")
            }
            Ok(music::PinOutcome::LimitReached) => {
                format!("{name} is not pinned: the service holds no more, unpin one first")
            }
            Ok(_) => {
                self.repin(|pins| pins.changed(read, &what, pinned));
                match (self.pins.listed().contains(&what) == pinned, pinned) {
                    (false, _) => {
                        format!("{name}: the service took it, but its pins do not show it yet")
                    }
                    (true, true) => format!("{name} pinned to the top of the library"),
                    (true, false) => format!("{name} unpinned"),
                }
            }
        };
        self.say(said);
        None
    }

    fn on_follow_changed(
        &mut self,
        what: Favourable,
        name: String,
        following: bool,
    ) -> Option<Action> {
        let said = match (&what, following) {
            (Favourable::Artist(_), true) => format!("Following {name}"),
            (Favourable::Artist(_), false) => format!("Unfollowed {name}"),
            (_, true) => format!("Added {name} to favourites"),
            (_, false) => format!("Removed {name} from favourites"),
        };
        match &what {
            Favourable::Artist(id) => self.keep_lit(|app| app.artist_followed(id, following)),
            Favourable::Album(id) => {
                self.keep_lit(|app| app.favourites.albums.mark(id.clone(), following));
            }
            Favourable::Playlist(uuid) => {
                self.favourites.playlists.mark(uuid.clone(), following);
                if !following {
                    self.left_library(uuid);
                }
            }
        }
        // New releases, read again as they are gone to, are up already.
        let theirs = matches!(what, Favourable::Artist(_)) && self.on_releases_entry();
        let again = theirs.then(|| self.load_if_needed());
        self.say(said);
        again.flatten()
    }

    fn artist_followed(&mut self, id: &str, following: bool) {
        self.favourites.artists.mark(id.to_owned(), following);
        // Another artist followed or not: New releases reads them all
        // again as it is gone to, and a reading under way is not taken.
        self.releases = Default::default();
        self.releases_waiting = false;
        self.readings.remove(&sidebar::Section::Releases);
        // The account that artist also is says so too, where a page of it
        // is held: one follow for both.
        self.mark_followed(|who| who.artist.as_deref() == Some(id), following);
        // The count on the page on screen moves with it, rather than
        // waiting for the page to be opened again.
        if let Some(page) = self.artist.page.as_mut().filter(|p| p.id == *id) {
            page.fans = page.fans.map(|n| {
                if following {
                    n + 1
                } else {
                    n.saturating_sub(1)
                }
            });
        }
    }

    fn see_all_on_artist(&mut self) -> Option<Action> {
        // An artist's sections are already in hand — the page came
        // back with forty-odd albums and fifty singles — so this
        // opens what is held rather than asking for it again. Top
        // Tracks alone is cut, and the rest of it is asked for.
        let page = self.artist.page.as_ref()?;
        let section = self.artist.lit()?;
        let heading = format!("{} — {}", page.name, section.heading(page.kind));
        if section == artistview::Section::Tracks {
            if !page.more_tracks {
                return None;
            }
            // Headed for what comes back: every song of theirs.
            let heading = format!("{} — Tracks", page.name);
            let target = Some(Collection::ArtistTracks(page.id.clone()));
            let identity = self
                .heading_only(heading)
                .map(|open| OpenCollection { target, ..open });
            self.open_view(identity, Vec::new());
            return None;
        }
        let cards = artistview::cards(page, section);
        if cards.is_empty() {
            return None;
        }
        // The page left says which of its rows was opened whole, even one
        // lit for want of the row the selection started on.
        self.artist.section = section.index();
        let identity = self.heading_only(heading);
        self.open_view(identity, cards);
        None
    }

    /// What the service says the account played: the history lists it
    /// after what was played here, and the home page's row of what was
    /// played lately follows.
    fn on_plays_loaded(
        &mut self,
        older: bool,
        plays: Vec<crate::domain::Track>,
        next: Option<String>,
    ) {
        match older {
            true => self.queue.heard_before(plays),
            false => self.queue.heard_elsewhere(plays),
        }
        self.plays_reading = false;
        self.plays_next = next;
        // A newer answer may list less than the last one did.
        let last = self.queue.history().count().saturating_sub(1);
        self.history_list.selected = self.history_list.selected.min(last);
        self.compose_home();
    }

    /// A page of what the account played to ask for: the newest, or the
    /// one at the cursor `from`. None while another is being read.
    pub(super) fn ask_plays(&mut self, from: Option<String>) -> Option<Action> {
        let reading = std::mem::replace(&mut self.plays_reading, true);
        (!reading).then_some(Action::LoadPlays(from))
    }

    /// Writes what this app played to its file, where it keeps one: the
    /// service's own list of the account's plays is read again at each
    /// sign-in, and is not this app's to keep. The song just played can tell
    /// what signs the covers of the others, unknown since a sign-out.
    pub(super) fn keep_history(&mut self) {
        let Some(path) = &self.history_file else {
            return;
        };
        crate::playback::save_history(path, self.queue.played_here(), &self.cover_keys);
        self.sign_covers();
    }

    /// The covers put aside signed, those whose server is known how to sign
    /// in to.
    fn sign_covers(&mut self) {
        let playing = self.now_playing.track.as_mut();
        let copies = self.queue.copies().chain(playing);
        for track in copies.filter(|track| track.unsigned_cover.is_some()) {
            self.cover_keys.sign(track);
        }
    }

    /// A song of the service signed in to whose cover is aside until what
    /// signs it is known.
    pub(super) fn unsigned_song(&self) -> Option<crate::domain::TrackId> {
        let slug = self.session.as_ref()?.slug();
        let queued = self.queue.entries().into_iter().map(|(track, _)| track);
        let mut songs = self.queue.history().chain(queued);
        // A station's logo is signed as well, but it is no song to ask for.
        let lost = songs.find(|track| {
            let station = crate::catalogue::Session::is_station(&track.id);
            !station && self.cover_keys.lacks(slug, track)
        })?;
        Some(lost.id.clone())
    }

    /// Writes the queue and where the music is in it to the file of the
    /// account it was made on, signed in still or not. Before any sign-in
    /// there is none to take up or to write.
    pub(super) fn keep_queue(&mut self) {
        // Nor is one that waits written over by what a Session plays.
        if self.queue_waits && (self.listening.active() || self.queue.is_empty()) {
            return;
        }
        self.queue_waits = false;
        let (Some(path), Some((_, of))) = (&self.queue_file, &self.signed_in_as) else {
            return;
        };
        // A station has no place to come back to: it is tuned in to afresh.
        let at = match self.plays_station() {
            true => std::time::Duration::ZERO,
            false => self.along(),
        };
        self.queue.save(path, of, at, &self.cover_keys);
    }

    /// The queue this account was left with, its track in the bar
    /// where the music was, paused with nothing loaded, as Sonora comes
    /// back. Not over what is queued here already, nor in a Sonora Session,
    /// which says what plays.
    fn take_up_queue(&mut self) {
        if !self.queue_waits || self.listening.active() {
            return;
        }
        self.queue_waits = false;
        if !self.queue.is_empty() || self.now_playing.track.is_some() {
            return;
        }
        let (Some(path), Some(session)) = (&self.queue_file, &self.session) else {
            return;
        };
        let Some(at) = self
            .queue
            .restore(path, &session.signed_in_as(), &self.cover_keys)
        else {
            return;
        };
        self.forget_moved_covers();
        let row = self.queue.position();
        self.queue_list.selected = row;
        self.left_at = self.queue.uid_at(row).map(|uid| (uid, at));
        self.now_playing.track = self.queue.current().cloned();
        self.now_playing.place(at);
        self.unloaded = true;
    }

    /// Where along the queue's track play starts: where the last run left
    /// it, until something is loaded, and else its top.
    pub(super) fn starts_at(&self) -> std::time::Duration {
        let on = self.queue.uid_at(self.queue.position());
        let left = self.left_at.as_ref();
        let left = left.filter(|(uid, _)| Some(uid) == on.as_ref());
        left.map_or(std::time::Duration::ZERO, |(_, at)| *at)
    }

    /// The history, over whatever is shown, and what the service lists of
    /// the account's plays read again: another device may have played
    /// since.
    fn open_history(&mut self) -> Option<Action> {
        // As the queue: a level of its own.
        self.push_level();
        self.open = None;
        self.list = Some(List::History);
        // From the top, which is the newest: what was just played is what
        // the eye is after.
        self.history_list = Default::default();
        self.ask_plays(None)
    }

    /// A row of the home page, or of a page opened from Explore, opened
    /// whole from what is held. The app's row of what was played lately
    /// opens the history, as its heading does in Sonora: every play is
    /// there, of any service. A service's own row of that name opens what
    /// the service has of it: albums and mixes too, where the history lists
    /// songs.
    fn see_all_of_row(&mut self) -> Option<Action> {
        let row = self.rows_on_screen().current_row()?;
        if row.more == Some(crate::browse::More::History) {
            return self.open_history();
        }
        let (heading, cards) = (row.heading.clone(), row.cards.clone());
        // A row the service shows in full holds only its first cards:
        // the rest are asked for.
        let entry = match &row.more {
            Some(crate::browse::More::Releases) => Some(sidebar::Section::Releases),
            Some(crate::browse::More::Picks) => Some(sidebar::Section::Picks),
            _ => None,
        };
        // A row of new releases or editors' picks opens their entry, where
        // the service lists it.
        if let Some(entry) = entry.filter(|entry| self.sidebar.shown().contains(entry)) {
            return Some(Action::GoToSection(entry));
        }
        let (target, cards) = match &row.more {
            Some(crate::browse::More::Shelf(id)) => {
                (Some(Collection::Shelf(id.clone())), Vec::new())
            }
            _ => (None, cards),
        };
        let identity = self.heading_only(heading);
        self.open_view(
            identity.map(|open| OpenCollection { target, ..open }),
            cards,
        );
        None
    }

    fn see_all_on_search(&mut self) -> Option<Action> {
        let state = self.search.as_mut()?;
        if searchview::Tab::from_index(state.tab) != searchview::Tab::Top {
            return None;
        }
        let (tab, _) = state.top.listed_in()?;
        state.tab = searchview::Tab::ALL.iter().position(|t| *t == tab)?;
        None
    }

    fn on_edit(&mut self, edit: playlistedit::Edit) -> Option<Action> {
        use playlistedit::Edit;
        self.wait_on_rules(&edit);
        self.say(match edit {
            Edit::AddTo { title, .. } => format!("adding to {title}…"),
            Edit::Create { name, .. } => format!("creating {name}…"),
            Edit::Rename { name, .. } => format!("renaming to {name}…"),
            Edit::Delete { .. } => "deleting the playlist…".to_string(),
            Edit::Visibility { public, .. } => {
                format!("making the playlist {}…", carousel::visibility(public))
            }
            Edit::Import { path } => format!("reading {}…", path.display()),
            Edit::Cover {
                image: Some(path), ..
            } => format!("setting the cover to {}…", path.display()),
            Edit::Cover { image: None, .. } => "taking the cover off…".to_string(),
            Edit::MakeSmart { name, .. } => format!("making {name}…"),
            Edit::Rules { name, .. } => format!("saving {name}…"),
        });
        None
    }

    /// The rows `x` took out of `uuid` on their way to the service, or the
    /// service's refusal of them, which says why and shows them again.
    fn on_removal(&mut self, removal: Action) -> Option<Action> {
        match removal {
            // Marked as sent where it was made: the loop writes it.
            Action::RemoveFromPlaylist { .. } => {}
            Action::RemovalRefused { uuid, why } => {
                // An answer to rows of a session since left is no answer
                // to the ones held now.
                let sent = |out: &Removal| out.stage == Stage::Sent;
                if !self.removing.get(&uuid).is_some_and(sent) {
                    return None;
                }
                let out = self.removing.remove(&uuid)?;
                let why = music::redact(&why).into_owned();
                // The service stops at the first track it refuses, with
                // those before it taken out.
                self.say(match out.rows.len() {
                    1 => format!("the track was not taken out: {why}"),
                    _ => format!("the tracks were not all taken out: {why}"),
                });
                self.show_again(&uuid, out);
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
        None
    }

    /// `tracks` out of the playlist `uuid` as it is drawn, every copy of
    /// each, and kept from the service while the status line says so, with
    /// what was taken out of that playlist before them and is kept still.
    fn hold_back(&mut self, uuid: String, tracks: &[crate::domain::Track]) {
        let going: std::collections::HashSet<_> = tracks.iter().map(|t| &t.id).collect();
        let (out, left): (Vec<_>, Vec<_>) =
            (self.tracks.iter().cloned()).partition(|track| going.contains(&track.id));
        retally(&left, self.open.as_mut());
        let before = self.take_tracks_read_again(left, None);
        // A view of it left in the history counts the rows still: it
        // reads the playlist again once come back to.
        self.left_views_of(&uuid).for_each(drop);
        let earlier = self.removing.remove(&uuid);
        let (mut rows, before) = match earlier {
            Some(held) => (held.rows, held.before),
            None => (Vec::new(), before),
        };
        rows.extend(out.iter().map(|track| track.id.clone()));
        let from = self.open.as_ref().map(|open| open.title.as_str());
        let from = from.unwrap_or("the playlist");
        let said = match (rows.len(), out.first()) {
            (1, Some(only)) => format!("Removed {} from {from}", only.title),
            (n, _) => format!("Removed {n} tracks from {from}"),
        };
        let said = said + &self.keymap.fill(" · {u} to undo");
        self.say(said.clone());
        let stage = Stage::Held(said);
        let held = Removal {
            rows,
            stage,
            before,
        };
        self.removing.insert(uuid, held);
    }

    /// The playlist whose rows are held back with their word on the
    /// status line still, or `up` no longer.
    fn held_with_word(&self, up: bool) -> Option<String> {
        let fits =
            |held: &Removal| matches!(&held.stage, Stage::Held(said) if self.says(said) == up);
        let mut removing = self.removing.iter();
        Some(removing.find(|(_, held)| fits(held))?.0.clone())
    }

    /// The removal whose word has left the status line, for the service:
    /// not while its session is opened again, which it would be refused on.
    fn let_go(&mut self) -> Option<Action> {
        if self.reopening() {
            return None;
        }
        let uuid = self.held_with_word(false)?;
        let out = self.removing.get_mut(&uuid)?;
        out.stage = Stage::Sent;
        let rows = out.rows.clone();
        Some(Action::RemoveFromPlaylist { uuid, rows })
    }

    /// Every removal the service has yet to hear of, as the app closes, and
    /// those it refused with a session being opened again.
    pub fn held_back(&mut self) -> Vec<(String, Vec<crate::domain::TrackId>)> {
        let again = self.reopening();
        let left = |out: &Removal| out.held() || again && out.stage == Stage::Sent;
        let held = self.removing.drain().filter(|(_, removal)| left(removal));
        held.map(|(uuid, removal)| (uuid, removal.rows)).collect()
    }

    /// `u` puts back what `x` took out of the queue or of a playlist while
    /// the status line says it does, on whatever view that is read, and
    /// otherwise reads the section on screen again.
    fn undo_key(&mut self) -> Option<Action> {
        let out = self.taken_out.as_ref();
        if out.is_some_and(|out| self.says(&out.said)) {
            return Some(Action::PutBackQueued);
        }
        let Some(uuid) = self.held_with_word(true) else {
            return self.refresh_key();
        };
        // The service never heard of it: its list has the rows where they
        // were.
        let held = self.removing.remove(&uuid)?;
        self.status = None;
        self.show_again(&uuid, held);
        None
    }

    /// The rows of `out` back in the playlist `uuid`: at once where it is
    /// the list drawn, as it was before they left, then as the service
    /// has it in every view of it.
    fn show_again(&mut self, uuid: &str, out: Removal) {
        let drawn = self.open.as_ref().is_some_and(|o| o.is_playlist(uuid));
        if drawn {
            retally(&out.before, self.open.as_mut());
            self.take_tracks_read_again(out.before, None);
        }
        self.read_playlist_again(uuid);
    }

    /// `asked`, unless it writes to a playlist, or reads the tracks of
    /// one, that the service has yet to take rows out of: its list holds
    /// them still, and a write that crossed theirs could be refused, or
    /// take out a copy just added. Saying so takes their word off the
    /// status line, so they go at the next tick and the key works then.
    fn after_its_removal(&mut self, asked: Action) -> Option<Action> {
        // Answered, the rows are out of its list, read here again or not.
        let unanswered = |out: &Removal| out.stage != Stage::Answered;
        let busy = |uuid: &&str| self.removing.get(*uuid).is_some_and(unanswered);
        match playlists_of(&asked).iter().any(busy) {
            true => {
                // The rules' editor can cover the status line, and says it
                // until the next key.
                if let Some(form) = self.smart_form.as_mut() {
                    let why = "still taking the last track out: press s again in a moment";
                    form.refused = Some(why.to_owned());
                }
                self.say("still taking the last track out…");
                None
            }
            false => Some(asked),
        }
    }

    /// `edit`, unless it adds to a playlist a track `x` took out of it
    /// that the service has yet to hear of: the track is only shown
    /// again, as Sonora takes such a removal back rather than add a
    /// second copy.
    fn unless_put_back(&mut self, edit: playlistedit::Edit) -> Option<playlistedit::Edit> {
        use playlistedit::{Addable, Edit};
        let Edit::AddTo {
            uuid,
            title,
            what: Addable::Track(id),
        } = &edit
        else {
            return Some(edit);
        };
        let held = self.removing.get_mut(uuid);
        let Some(held) = held.filter(|held| held.held() && held.rows.contains(id)) else {
            return Some(edit);
        };
        held.rows.retain(|row| row != id);
        if held.rows.is_empty() {
            self.removing.remove(uuid);
        }
        self.say(format!("put back in {title}"));
        self.read_playlist_again(uuid);
        None
    }

    /// `tracks` as `open` is to list them: without the rows `x` took out
    /// of that playlist, which the service lists until it has answered.
    /// What it lists after that is the playlist: one that took out a
    /// single copy of a track still holds the other.
    fn not_taken_out(
        &self,
        open: &OpenCollection,
        mut tracks: Vec<crate::domain::Track>,
    ) -> Vec<crate::domain::Track> {
        let taken_out = match &open.target {
            Some(Collection::Playlist(uuid)) => self.removing.get(uuid),
            _ => None,
        };
        if let Some(out) = taken_out.filter(|out| out.stage != Stage::Answered) {
            let gone: std::collections::HashSet<_> = out.rows.iter().collect();
            tracks.retain(|track| !gone.contains(&track.id));
        }
        tracks
    }

    /// The removal from `uuid` the service has answered is over: the
    /// playlist has been read since, or will not be.
    fn forget_answered(&mut self, uuid: &str) {
        let answered = |out: &Removal| out.stage == Stage::Answered;
        if self.removing.get(uuid).is_some_and(answered) {
            self.removing.remove(uuid);
            self.end_removal_wait();
        }
    }

    /// The word that refused a key while rows `x` took out were on their
    /// way comes down once the service has answered for them all.
    fn end_removal_wait(&mut self) {
        let answered = |out: &Removal| out.stage == Stage::Answered;
        if self.removing.values().all(answered) {
            self.end_wait("still taking the last track out");
        }
    }

    /// `cover` on the playlist `uuid`'s card and on every heading of it,
    /// open or gone back from. Only a cover edit changes a heading's
    /// cover: the one a playlist was opened with may come from elsewhere
    /// than the listing, a search or the home page.
    fn on_playlist_covered(
        &mut self,
        uuid: &str,
        cover: Option<String>,
        given: bool,
    ) -> Option<Action> {
        if let Some(p) = self.playlists.iter_mut().find(|p| p.uuid == uuid) {
            // Told here, as the listing may name the old cover for a while.
            let origin = std::mem::take(&mut p.cover_origin);
            // What the cover falls back to is sonora's to preview: unread here.
            p.cover_origin = match given {
                true => origin.replaced(None),
                false => origin.removed(),
            };
            p.cover.clone_from(&cover);
        }
        let levels = self.back.iter_mut().chain(&mut self.forward);
        let gone_back_from = levels.filter_map(|level| level.open.as_mut());
        for open in gone_back_from.chain(self.open.as_mut()) {
            if open.is_playlist(uuid) {
                open.cover.clone_from(&cover);
            }
        }
        self.refresh_collection_home();
        None
    }

    /// The cover of the playlist `uuid` is no longer known to be the
    /// service's own, so taking it off may be tried: Sonora's rule.
    fn on_cover_replace_failed(&mut self, uuid: &str) -> Option<Action> {
        let failed = self.playlists.iter_mut().find(|p| p.uuid == uuid);
        if let Some(p) = failed.filter(|p| !p.cover_origin.removable()) {
            p.cover_origin = music::CoverOrigin::Unknown;
        }
        None
    }

    fn on_playlist_edited(
        &mut self,
        message: String,
        uuid: String,
        deleted: bool,
        count_delta: i32,
    ) -> Option<Action> {
        // A removal's answer has no word: `x` said it as the rows left.
        if !message.is_empty() {
            self.say(message);
        }
        // Every playlist the library lists is among the favourites: one made
        // here is from now on, one deleted is not. Marked while the hearts
        // do not show it yet; any other edit, a track in or out among them,
        // is to one they show already.
        if self.favourites.playlists.contains(&uuid) == deleted {
            self.favourites.playlists.mark(uuid.clone(), !deleted);
        }
        // Playlists may be sorted by it.
        self.keep_lit(|app| {
            if let Some(p) = app.playlists.iter_mut().find(|p| p.uuid == uuid) {
                p.track_count = p.track_count.saturating_add_signed(count_delta);
                // The length added up before the edit is no longer this
                // playlist's; reopening adds it up again.
                if count_delta != 0 {
                    p.duration = None;
                }
            }
        });
        if deleted {
            // Nor is it a station of the home page's from here on.
            let gone = |card: &carousel::Card| match &card.target {
                Some(carousel::Target::Playlist(id)) => *id == uuid,
                _ => false,
            };
            self.home_smart.retain(|card| !gone(card));
            self.compose_home();
            self.left_library(&uuid);
            return self.close_deleted(&Collection::Playlist(uuid));
        }
        // The answer to the track `x` sent out, which the list drawn shows
        // once the read asked for below lands.
        if count_delta < 0 {
            // Rows held since are not the ones it answers.
            let sent = |out: &&mut Removal| out.stage == Stage::Sent;
            if let Some(out) = self.removing.get_mut(&uuid).filter(sent) {
                out.stage = Stage::Answered;
            }
            self.end_removal_wait();
        }
        self.read_playlist_again(&uuid);
        None
    }

    /// Every view of the playlist `uuid` reads it again, as the service
    /// has changed it.
    ///
    /// The one on screen at once; one left in the history once it is come
    /// back to, as a view left before its reply is. Back showed the tracks
    /// it had when it was left: a track since taken out with `x`, or put
    /// in from elsewhere.
    fn read_playlist_again(&mut self, uuid: &str) {
        let card = self
            .playlists
            .iter()
            .find(|p| p.uuid == uuid)
            .map(carousel::playlist_card);
        // The heading takes what the playlists say: after a rename or a
        // change of visibility the loop has just read them again, so that
        // shows without reopening.
        let retitle = |open: &mut OpenCollection| {
            if let Some(card) = &card {
                open.title.clone_from(&card.title);
                open.subtitle.clone_from(&card.subtitle);
            }
        };
        self.left_views_of(uuid).for_each(retitle);
        let request = self.next_request();
        if let Some(open) = self.open.as_mut().filter(|o| o.is_playlist(uuid)) {
            retitle(open);
            open.request = request;
            self.reading_again = true;
        }
    }

    /// The views of the playlist `uuid` left in the history, each to read
    /// it again once it is come back to.
    fn left_views_of<'a>(
        &'a mut self,
        uuid: &'a str,
    ) -> impl Iterator<Item = &'a mut OpenCollection> {
        let levels = self.back.iter_mut().chain(&mut self.forward);
        levels.filter_map(move |level| {
            let open = level.open.as_mut().filter(|o| o.is_playlist(uuid))?;
            level.awaiting = true;
            Some(open)
        })
    }

    fn on_favourite_changed(
        &mut self,
        track: crate::domain::Track,
        favourite: bool,
    ) -> Option<Action> {
        let session = self.session.clone();
        self.scrobble_outbox.love(&track, session, favourite);
        self.change_hearts(|hearts| hearts.mark(track.id, favourite));
        None
    }

    fn next_search_tab(&mut self) -> Option<Action> {
        if let Some(state) = self.search.as_mut() {
            // Each tab keeps its own position now that each is one
            // of the app's own views, so coming back to a tab finds
            // it where it was left.
            state.tab = (state.tab + 1) % searchview::Tab::ALL.len();
        }
        None
    }

    fn on_playback_failed(
        &mut self,
        id: crate::domain::TrackId,
        message: String,
    ) -> Option<Action> {
        // The session opened again loads the track in the bar once more. After
        // a sleep, the service does not say that it refuses the old one.
        if self.reopening() {
            return None;
        }
        self.tally.fails += 1;
        self.tally.failed = Some(id.clone());
        // A track that failed before it started is no listen; the one heard
        // before it was left for it, however far it got. One the engine gave
        // up on as it played stopped there. Known only now: one loaded again
        // with its session goes on with its listen.
        let given_up = self.listen.as_ref().is_some_and(|l| l.id == id);
        let left = match given_up {
            true => music::Cause::Listener,
            false => music::Cause::Skipped,
        };
        self.settle_listen(self.now_playing.position, left);
        self.show_now_playing();
        // The bar is filled the moment a track is chosen, so the
        // keypress has a visible effect before the request
        // returns. When that request fails the guess has to be
        // taken back: otherwise the cover and title of a track
        // that never started sit there looking exactly like one
        // that is playing. Only if it is still the same track —
        // a later choice has already replaced it.
        let Some(failed) = self.now_playing.track.take_if(|t| t.id == id) else {
            self.say(message);
            return None;
        };
        let playing = std::mem::take(&mut self.now_playing).playing;
        self.unloaded = true;
        let run = self.gave_way.take().filter(|(to, _)| *to == id);
        let failures = run.map_or(1, |(_, failures)| failures + 1);
        // One paused as it loaded was to stay quiet, the sleep timer set to
        // the end of the track lets none follow it, and a Session waits on
        // its song for the others to move on.
        let goes_on = playing
            && self.sleep != Some(Sleep::EndOfTrack)
            && !self.listening.active()
            && failures < FAILURE_LIMIT;
        // `next`, as `advance` stays on the same one with repeat-one on.
        let next = goes_on && self.move_to_playable(true, |queue| queue.next().is_some());
        // Said last, and with its title: the bar shows another by now, and a
        // track passed over on the way there said why.
        self.say(format!("{} — {message}", failed.title));
        if !next {
            return None;
        }
        self.gave_way = self.queue.current().map(|t| (t.id.clone(), failures));
        Some(Action::PlayQueued)
    }

    /// Play or pause. With nothing loaded there is nothing to pause or
    /// resume: play loads the track the queue is on. A radio station is let
    /// go of rather than paused: held, its broadcast would go on coming in,
    /// and play pick it up that far behind.
    fn toggle_pause(&mut self) -> Option<Action> {
        if self.unloaded {
            return Some(Action::PlayQueued);
        }
        if self.plays_station() {
            return Some(Action::HoldQueued);
        }
        self.now_playing.playing = !self.now_playing.playing;
        self.tell_moved();
        None
    }

    fn seek(&mut self, forward: bool) -> Option<Action> {
        if let Some(to) = self.seek_target(forward) {
            self.move_to(to);
        }
        None
    }

    /// The level the music is heard at.
    pub fn volume(&self) -> f32 {
        match self.muted {
            true => 0.0,
            false => self.config.audio.volume,
        }
    }

    /// The volume a step up or down, as on its row of Settings, or nothing
    /// heard until the next key for it.
    fn volume_key(&mut self, code: KeyCode) -> Option<Action> {
        let kept = match code {
            KeyCode::Char('0') => {
                self.muted = !self.muted;
                true
            }
            _ => {
                self.muted = false;
                self.step_setting(settings::Setting::Volume, code == KeyCode::Char('+'));
                self.save_config()
            }
        };
        if kept {
            self.say(match self.muted {
                true => "muted".to_owned(),
                false => format!("volume {:.0}%", self.volume() * 100.0),
            });
        }
        Some(Action::SetVolume(self.volume()))
    }

    /// What the desktop's player asks, done as the key or the setting for it
    /// would.
    fn on_asked(&mut self, asked: mediakeys::Asked) -> Option<Action> {
        use mediakeys::Asked;
        let to = match asked {
            Asked::Ahead(by) => self.along().saturating_add(by),
            Asked::Back(by) => self.along().saturating_sub(by),
            Asked::To(at) => at,
            // A desktop may send any number, and one that is none is no level.
            Asked::Volume(level) if level.is_nan() => return None,
            Asked::Volume(level) => {
                // To the hundredth, which is what a slider shows of it.
                let level = ((level.clamp(0.0, 1.0) * 100.0).round() / 100.0) as f32;
                // A slider says it many times over on its way to the next.
                if level == self.volume() {
                    return None;
                }
                self.muted = false;
                self.config.audio.volume = level;
                self.save_config();
                return Some(Action::SetVolume(level));
            }
            // Smart shuffle is one too, and is left as it is.
            Asked::Shuffle(on) if on == self.queue.shuffled() => return None,
            Asked::Shuffle(on) => return self.shuffle_as(on, false),
            Asked::Repeat(repeat) => {
                self.set_repeat(repeat);
                return None;
            }
        };
        self.reachable(to).map(Action::PlayFrom)
    }

    /// The track playing at `to`, as far as the bar and the services
    /// told of it go; the loop tells the engine.
    fn move_to(&mut self, to: std::time::Duration) {
        // One yet to start opens there, and the bar is still where the
        // track before it was left.
        if let Some(from) = &mut self.starting {
            *from = to;
            self.settle_listen(self.now_playing.position, music::Cause::Skipped);
        }
        self.now_playing.seek_to(to);
        self.tell_moved();
    }

    fn on_playback(&mut self, event: crate::playback::PlaybackEvent) -> Option<Action> {
        use crate::playback::PlaybackEvent;
        match event {
            PlaybackEvent::Position(p) => self.on_position(p),
            PlaybackEvent::Length { id, duration } => self.on_length(id, duration),
            PlaybackEvent::Started {
                bit_depth,
                sample_rate,
                delivered,
                ..
            } => self.on_started(bit_depth, sample_rate, delivered),
            PlaybackEvent::Stream {
                id,
                bit_depth,
                sample_rate,
                delivered,
            } => {
                if self.now_playing.track.as_ref().is_some_and(|t| t.id == id) {
                    self.show_stream(bit_depth, sample_rate, delivered);
                }
                None
            }
            // The whole track is here: fetch the next one, so it
            // starts at once and a gapless engine joins the two.
            // Not with the sleep timer set to the end of the
            // track: the next is not to be lined up.
            PlaybackEvent::Downloaded(id) => self.on_downloaded(id),
            PlaybackEvent::Titled { id, title } => self.on_titled(id, title),
            PlaybackEvent::Finished(_) => self.tune_in_again().or_else(|| self.on_finished()),
            PlaybackEvent::Spectrum(bands) => {
                self.spectrum = Some(bands);
                None
            }
            PlaybackEvent::Reload => self.retuned.then_some(Action::ReloadTrack),
            PlaybackEvent::Commanded(command) => self.on_commanded(command),
            trouble => self.on_engine_trouble(trouble),
        }
    }

    /// What another app of the service asked of the player that shows it
    /// the queue, done here as the same key would: the player went there
    /// already, and plays on once the queue is on that track.
    fn on_commanded(&mut self, command: music::connect::Command) -> Option<Action> {
        use music::connect::Command;
        match command {
            Command::Next => Some(Action::QueueNext),
            Command::SelectQueue(uid) => self.queue.row_of(&uid).map(Action::JumpInQueue),
            Command::Shuffle(how) => {
                self.shuffle_as(how.shuffles(), how == music::connect::Shuffle::Smart)
            }
            Command::Repeat(mode) => {
                self.set_repeat(mode.into());
                None
            }
            Command::SetQueue { upcoming } => {
                let request = self.next_request();
                self.sharing.ask(request);
                Some(Action::TakeQueue { request, upcoming })
            }
            Command::Start(start) => {
                let state = start.state;
                // Told that nothing follows, the player says a skip is a
                // start: it is one, where the queue has that track to come.
                let started = state.track.as_ref();
                let asleep = self.sleep == Some(Sleep::EndOfTrack);
                let ahead = started.filter(|_| asleep);
                if let Some(row) = ahead.and_then(|track| self.queue.row_ahead(&track.id)) {
                    return Some(Action::JumpInQueue(row));
                }
                let request = self.next_request();
                self.sharing.ask(request);
                Some(Action::TakeOver { request, state })
            }
            // Asked of a device other apps see by itself, which this is not.
            other => {
                tracing::debug!("not followed: {other:?}");
                None
            }
        }
    }

    fn on_queue_taken(&mut self, request: RequestId, upcoming: Vec<crate::playback::Wanted>) {
        if self.sharing.edits(request) {
            let lit = self.queue.uid_at(self.queue_list.selected);
            self.queue.rearrange(self.sharing.told(), upcoming);
            self.follow_queue_cursor(lit, self.queue_list.selected);
        }
    }

    /// What went wrong under the track: an engine error, a track it could
    /// not play, a session the service refused, an output that went away.
    fn on_engine_trouble(&mut self, event: crate::playback::PlaybackEvent) -> Option<Action> {
        use crate::playback::PlaybackEvent;
        match event {
            PlaybackEvent::Error(e) => {
                self.say(e);
                // To a Session, a track that will not play here rather than
                // a pause for everyone in it.
                self.tally.fails += 1;
                self.tally.failed = self.now_playing.track.as_ref().map(|t| t.id.clone());
                // A refusal the engine stops on: what played before it is
                // over, however far it got, and play loads the track from
                // its top.
                self.settle_listen(self.now_playing.position, music::Cause::Listener);
                self.now_playing.place(std::time::Duration::ZERO);
                self.now_playing.playing = false;
                self.unloaded = true;
                self.show_now_playing();
                None
            }
            // The engine's verdicts on a track it could not play,
            // handled where the shell already handles them.
            PlaybackEvent::Failed { id, message } => Some(self.on_unplayable(id, message)),
            // The next track would be turned down as well: the music stops, as
            // at the last of a run of failures.
            PlaybackEvent::Throttled { id, message } => {
                self.gave_way = Some((id.clone(), FAILURE_LIMIT));
                Some(Action::PlaybackFailed { id, message })
            }
            PlaybackEvent::SessionExpired => match self.withheld() {
                Some(why) => self.on_engine_trouble(PlaybackEvent::Error(why.into())),
                None => Some(Action::SessionExpired),
            },
            PlaybackEvent::OutputChanged { heard } => {
                // What the output had played beats the clock, which kept
                // running while the device switched: the restart picks up
                // there, for the track still playing.
                let playing = self.now_playing.track.as_ref().map(|t| &t.id);
                if let Some((_, at)) = heard.filter(|(id, _)| Some(id) == playing) {
                    self.now_playing.place(at);
                }
                Some(Action::RestartEngine)
            }
            other => unreachable!("{other:?} is routed elsewhere by on_playback"),
        }
    }

    /// What is said of a song YouTube Music wants a sign-in for where the
    /// session is as good as before for the others: a guest's, or an
    /// account's just opened. An older one may be on cookies gone bad, which
    /// nothing but such a refusal tells.
    fn withheld(&self) -> Option<&'static str> {
        if self.reopening() || !self.signed_in_to(crate::config::ProviderKind::Youtube) {
            return None;
        }
        match self.is_guest() {
            true => Some("YouTube Music streams this song only to a signed-in listener"),
            false => self
                .just_opened()
                .then_some("YouTube Music does not stream this song to this account"),
        }
    }

    /// A track the engine could not play. Several engines, Spotify's for one,
    /// say no more than that where the service refused the session, and every
    /// track after it would be passed over as well: so the service is asked,
    /// but for a station, which is none of its own, or a track left since.
    fn on_unplayable(&self, id: crate::domain::TrackId, message: String) -> Action {
        let shown = self.now_playing.track.as_ref().is_some_and(|t| t.id == id);
        let streamed = shown && !crate::catalogue::Session::is_station(&id);
        match streamed && self.session.is_some() {
            true => Action::AskWhyFailed { id, message },
            false => Action::PlaybackFailed { id, message },
        }
    }

    fn on_position(&mut self, p: std::time::Duration) -> Option<Action> {
        self.now_playing.report(p);
        let (at, now) = (self.now_playing.position, tokio::time::Instant::now());
        self.comments.passed(at, now);
        self.tell_progress();
        self.hear_played();
        self.skips_wanted()
            .or_else(|| self.skip_due(p))
            // Filled while the track is still playing rather than at the
            // silence after the last one: the web client's "up next" is
            // never empty, and fetching at the end means the user waits
            // for the request with nothing in their ears. The reply
            // appends, so this does not interrupt anything. A lookup or a
            // jump going out first puts it off to the next position.
            .or_else(|| self.recommendations_wanted())
            .or_else(|| self.autoplay_seed())
    }

    /// The sections marked in the track playing, asked for once as it
    /// plays, with skipping on and a service that marks them: nothing
    /// leaves the app otherwise.
    fn skips_wanted(&mut self) -> Option<Action> {
        let marks = self.session.as_ref().is_some_and(|s| s.marks_skips());
        if !(marks && self.config.playback.sponsorblock) {
            // Turned on again, the track is asked about afresh, as one
            // whose lookup failed may be.
            self.skips = None;
            return None;
        }
        let id = &self.now_playing.track.as_ref()?.id;
        if self.skips.as_ref().is_some_and(|s| s.of(id)) {
            return None;
        }
        self.skips = Some(skips::Skips::asking(id.clone()));
        Some(Action::LoadSkips(id.clone()))
    }

    /// A jump past the section marked at `at` in the track playing, while
    /// it plays with skipping on. None while it starts: the positions are
    /// still those of the track before it.
    fn skip_due(&mut self, at: std::time::Duration) -> Option<Action> {
        let on = self.config.playback.sponsorblock && self.now_playing.playing;
        if !on || self.starting.is_some() {
            return None;
        }
        let track = self.now_playing.track.as_ref()?;
        let skips = self.skips.as_mut().filter(|s| s.of(&track.id))?;
        skips.due(at, track.duration).map(Action::SkipTo)
    }

    /// The sections marked in the track playing, and the jumps past them
    /// or to the moment a comment was left at.
    fn on_skip_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::SkipsLoaded { id, segments } => self.on_skips_loaded(id, segments),
            Action::SkipTo(to) => self.skip_to(to),
            Action::PlayFrom(to) => {
                self.move_to(to);
                None
            }
            Action::ResumeFrom(to) => {
                self.now_playing.playing = true;
                self.move_to(to);
                None
            }
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// What the station playing says it plays now, laid over it in the
    /// bar: the song, its artist, and the station where the album goes;
    /// the station alone once it names nothing. Each song is laid over the
    /// station as listed, kept aside the first time one is.
    fn on_titled(&mut self, id: crate::domain::TrackId, title: Option<String>) -> Option<Action> {
        // The station as it was queued, bare of the songs it named since.
        let station = self.queue.current().filter(|t| t.id == id)?;
        let playing = self.now_playing.track.as_mut().filter(|t| t.id == id)?;
        let shown = match &title {
            Some(title) => crate::catalogue::Session::on_air(station, title),
            None => station.clone(),
        };
        // Tuned in to, a station names nothing at first: no news.
        if *playing == shown {
            return None;
        }
        *playing = shown;
        // Discord and the desktop hear of each song as of a new track.
        self.presence_shown = None;
        self.announced = None;
        // And the pane shows this song's words, from their top.
        self.lyrics.restart();
        self.lyrics_wanted()
    }

    /// The sections marked in `id`, kept while it is the track playing,
    /// and jumped over at once if one is under way.
    fn on_skips_loaded(
        &mut self,
        id: crate::domain::TrackId,
        segments: Vec<music::SkipSegment>,
    ) -> Option<Action> {
        self.skips.as_mut().filter(|s| s.of(&id))?.found(segments);
        self.skip_due(self.now_playing.position)
    }

    /// The bar moves at once, as for a seek; the loop tells the engine.
    fn skip_to(&mut self, to: std::time::Duration) -> Option<Action> {
        self.move_to(to);
        let to = nowplaying::format_time(to);
        self.say(format!(
            "skipped to {to}, past a section marked on SponsorBlock"
        ));
        None
    }

    fn on_length(
        &mut self,
        id: Option<crate::domain::TrackId>,
        length: std::time::Duration,
    ) -> Option<Action> {
        // One that names no track is of the one playing. One of no length
        // says nothing.
        if length.is_zero() {
            return None;
        }
        let playing = self.now_playing.track.as_mut();
        let track = playing.filter(|t| id.as_ref().is_none_or(|id| *id == t.id))?;
        // A track that came without a duration -- YouTube
        // Music's quick picks -- drew a clock over an
        // empty bar. The stream knows how long it is.
        if track.duration.is_zero() {
            track.duration = length;
        }
        // A listen is weighed against the audio there is, which the
        // service's figure, rounded or estimated, can run past. It begins
        // as the stream starts, after this, or has begun already.
        match self.listen.as_mut().filter(|l| l.id == track.id) {
            Some(listen) => {
                listen.play.duration = length;
                // teal.fm keeps its status for the rest of the track.
                self.show_now_playing();
            }
            None => self.stream_length = Some((track.id.clone(), length)),
        }
        None
    }

    fn on_started(
        &mut self,
        bit_depth: Option<u8>,
        sample_rate: u32,
        delivered: crate::domain::Quality,
    ) -> Option<Action> {
        self.show_stream(bit_depth, sample_rate, delivered);
        self.ran_dry = false;
        self.ask_unanswered_again();
        self.gave_way = None;
        self.listen_from_start();
        // A new track: the lyrics pane follows it from the
        // top, and asks for its words if it is open; the comments are
        // of the last one, unless it is the same.
        self.lyrics.restart();
        let playing = self.now_playing.track.as_ref().map(|t| &t.id);
        self.comments.follow(playing);
        self.lyrics_wanted().or_else(|| self.comments_wanted())
    }

    /// The badge: what the stream playing DELIVERED.
    fn show_stream(
        &mut self,
        bit_depth: Option<u8>,
        sample_rate: u32,
        delivered: crate::domain::Quality,
    ) {
        let bits = bit_depth.map(|b| format!("{b}-bit ")).unwrap_or_default();
        // Two decimals, then one trailing zero dropped:
        // 44.1, 48.0, 22.05. A fixed ".1" rounded HE-AAC's
        // 22050 Hz to "22.1".
        let khz = format!("{:.2}", sample_rate as f64 / 1000.0);
        let khz = khz.strip_suffix('0').unwrap_or(&khz);
        // A stream nobody described reports no rate: no
        // badge, rather than "0.0kHz".
        self.now_playing.quality = (sample_rate > 0).then(|| format!("{bits}{khz}kHz"));
        self.now_playing.tier = nowplaying::Tier::of_quality(delivered, bit_depth, sample_rate);
    }

    fn on_downloaded(&mut self, id: crate::domain::TrackId) -> Option<Action> {
        self.fetched = Some(id);
        None
    }

    /// A play, or a fresh engine, settles what the engine had lined up,
    /// joined or dropped, and the track it starts says again once all of
    /// it is here: a track started over is fetched over. Why the last load
    /// failed is not asked any longer.
    fn forget_line_up(&mut self) {
        (self.fetched, self.lined_up) = (None, None);
        if let Some(asked) = self.why_failed.take() {
            asked.abort();
        }
    }

    /// What to line up behind the track playing: the next in the queue,
    /// once the one playing is all here, so it starts at once and a
    /// gapless engine joins the two. None with the sleep timer set to the
    /// end of the track, or signed out, as the music stops there. Nor a
    /// radio station, whose broadcast would come in for as long as it
    /// waited, and be heard that far behind.
    fn wanted_next(&self) -> Option<crate::domain::TrackId> {
        let playing = self.now_playing.track.as_ref()?;
        let stops = self.sleep == Some(Sleep::EndOfTrack) || self.session.is_none();
        if self.fetched.as_ref() != Some(&playing.id) || stops {
            return None;
        }
        let next = self.queue.upcoming()?;
        let live = crate::catalogue::Session::is_station(&next.id);
        (!live && self.why_blocked(next).is_none()).then(|| next.id.clone())
    }

    /// What to tell the service's player of the queue, where it shows it to
    /// the account's other apps and it changed. Nothing is said to follow
    /// the track playing with the sleep timer set to its end, or the player
    /// would go on to it by itself.
    pub fn queue_to_share(&mut self) -> Option<crate::playback::Shared> {
        self.session.as_ref().filter(|s| s.shares_queue())?;
        let mut now = self.queue.shared(|t| self.why_blocked(t).is_none());
        if self.sleep == Some(Sleep::EndOfTrack) {
            now.queue.upcoming.clear();
        }
        self.sharing.tell(now)
    }

    /// Takes the songs the service marks as made by AI out of what is still
    /// to come while AI music is not allowed, and asks it about the next
    /// ones it has not answered for. Allowing them again brings nothing
    /// back, as in Sonora. The song playing stays: one started by hand
    /// plays.
    fn sift_queue(&mut self) -> Option<Action> {
        let marks = self.session.as_ref().is_some_and(|s| s.marks_ai());
        if self.config.playback.ai || !marks {
            return None;
        }
        let (known, ask) = self.ai_marks.sift(self.queue.coming());
        if !known.is_empty() {
            tracing::info!("taking {} songs made by AI out of the queue", known.len());
            let row = self.queue_list.selected;
            self.queue_list.selected = self.queue.leave_out(&known, row);
        }
        ask.map(Action::AskAiMarks)
    }

    /// The service's answer about the songs to come, where it is this
    /// account's: one signed out of answers for nothing.
    fn on_ai_marked(
        &mut self,
        from: &std::sync::Arc<crate::catalogue::Session>,
        read: Result<Vec<crate::domain::TrackId>, String>,
    ) -> Option<Action> {
        if self.ours(from) {
            self.ai_marks.answered(read);
        }
        None
    }

    /// Brings what the engine has lined up in step with what follows,
    /// whatever changed it: the track all fetched, the queue edited,
    /// repeat, the sleep timer. A track lined up and no longer wanted is
    /// taken back first, as the engine would join it all the same.
    fn reline(&mut self) -> Option<Action> {
        let playing = self.now_playing.track.as_ref().map(|t| t.id.clone());
        let was = self
            .lined_up
            .take()
            .filter(|(behind, _)| Some(behind) == playing.as_ref());
        match (was, self.wanted_next()) {
            (Some((_, was)), wanted) if wanted.as_ref() != Some(&was) => Some(Action::Unline),
            (None, Some(next)) => {
                self.lined_up = playing.map(|playing| (playing, next.clone()));
                Some(Action::Preload(next))
            }
            (was, _) => {
                self.lined_up = was;
                None
            }
        }
    }

    /// The station that stopped sending, asked for again. One never ends on
    /// its own, so one heard for a while lost its connection: that is no end
    /// for the queue, the sleep timer or a Session to follow. One that ends
    /// at once would only end again, and gives way as any track does.
    fn tune_in_again(&mut self) -> Option<Action> {
        const A_WHILE: Duration = Duration::from_secs(10);
        if !self.plays_station() || self.along() < A_WHILE {
            return None;
        }
        tracing::info!("the station stopped sending, tuning in again");
        self.now_playing.place(Duration::ZERO);
        Some(Action::PlayQueued)
    }

    fn on_finished(&mut self) -> Option<Action> {
        // The sleep timer set to the end of the track: this
        // is it. Nothing is lined up behind it while the
        // timer is set, so the engine stops here.
        let asleep = self.sleep.take_if(|s| *s == Sleep::EndOfTrack).is_some();
        // An end that is counted moves a Sonora Session on to its next
        // song, playing. The timer's is a pause there.
        match asleep {
            true => self.listening.doze(),
            false => self.tally.ends += 1,
        }
        // A track ending on its own moves the queue on, which
        // is what makes an album play through. `advance`
        // rather than `next`: repeat-one applies to a track
        // that ends, not to the skip button.
        let next = self.move_to_playable(true, |queue| queue.advance().is_some());
        let goes_on = next && !asleep;
        // Where the audio stopped is where it got to, not how much there
        // was: a stream that broke ends as one that played out does. Near
        // enough to its end, it played out; short of it, it was left as
        // Sonora leaves it, for the next track as a skip is, or for
        // nothing as a stop is.
        let short = match goes_on {
            true => music::Cause::Skipped,
            false => music::Cause::Listener,
        };
        self.settle(self.now_playing.position, short, true);
        self.now_playing.place(std::time::Duration::ZERO);
        if goes_on {
            return Some(Action::PlayQueued);
        }
        // Nothing is loaded now: the track in the bar waits,
        // paused, and play loads it.
        self.now_playing.playing = false;
        self.left = None;
        self.unloaded = true;
        self.forget_line_up();
        self.show_now_playing();
        if next {
            // The next one, as sonora holds it after the timer.
            self.now_playing.track = self.queue.current().cloned();
            self.now_playing.quality = None;
            self.now_playing.tier = nowplaying::Tier::default();
            return None;
        }
        // Nothing playable follows: the queue is back on the
        // track that ended, which the bar still shows.
        if asleep {
            return None;
        }
        // The queue is out. The radio was asked for while
        // the last track played; if it has not landed, came
        // to nothing or was never asked for, this is the
        // last resort. One still out may be lost, so it is
        // asked for again: the first to land plays.
        self.ran_dry = true;
        self.ask_unanswered_again();
        self.autoplay_fetching = false;
        let fetch = self.autoplay_seed()?;
        tracing::info!("queue empty, following the last track's radio");
        Some(fetch)
    }

    /// Enter on the Library row lists the server's libraries to pick from.
    fn activate_library(&mut self) -> Option<Action> {
        match &self.libraries {
            None => self.say("this service has no libraries to pick from"),
            Some(l) => self.library_pick = Some(librarypick::Pick::new(l)),
        }
        None
    }

    /// Enter on the YouTube channel row lists the channels to pick from.
    fn activate_channel(&mut self) -> Option<Action> {
        match self.channels.len() {
            0 | 1 => self.say("this sign-in has no other channel to pick"),
            _ => self.channel_pick = Some(channelpick::new(self.channels.clone())),
        }
        None
    }

    /// Enter on the Service row switches to the one picked there. The one in
    /// use is left alone, its music and its queue with it, unless its server
    /// or its user was changed in Settings, or it is used as a guest: it is
    /// signed in to again then.
    fn activate_service(&mut self) -> Option<Action> {
        if let Some(picked) = self.settings.service.take() {
            self.config.provider.kind = picked;
            self.save_config();
            return Some(Action::SwitchProvider);
        }
        let changed = self.config.provider.kind.server().is_some() && !self.resumes_kept_sign_in();
        if changed || self.is_guest() {
            return Some(Action::SwitchProvider);
        }
        // The Widevine module turned down, or that would not download, is
        // offered again: what it decrypts does not play without it.
        if matches!(self.cdm, drmview::Cdm::Declined | drmview::Cdm::Missing) {
            self.cdm = drmview::Cdm::Looking;
            return Some(Action::LookForCdm);
        }
        self.say_picked_service();
        None
    }

    fn activate_setting(&mut self) -> Option<Action> {
        let which = self.settings.current();
        match (which, which.kind()) {
            (settings::Setting::Service, _) => self.activate_service(),
            (settings::Setting::Output, _) => Some(Action::UseOutput),
            (settings::Setting::Library, _) => self.activate_library(),
            (settings::Setting::Channel, _) => self.activate_channel(),
            (_, settings::Kind::Text { .. } | settings::Kind::Folders) => {
                // A Sessions server that did not answer is there again, for
                // the letter to correct.
                let server = which == settings::Setting::SessionServer;
                let refused = server.then(|| self.settings.refused.take()).flatten();
                self.setting_edit = Some(settings::Edit {
                    setting: which,
                    typed: refused.unwrap_or_else(|| settings::text_of(&self.config, which)),
                });
                None
            }
            // Linked already, Enter switches the account off and
            // on, keeping its session, where `x` forgets it.
            // Otherwise it links.
            (_, settings::Kind::Link) => self.toggle_scrobbler(which),
            (_, settings::Kind::Toggle) => self.change_setting(true),
            (_, settings::Kind::Cycle) => None,
        }
    }

    fn toggle_scrobbler(&mut self, which: settings::Setting) -> Option<Action> {
        let Some(linked) = which
            .scrobbler()
            .and_then(|id| self.scrobblers.iter_mut().find(|l| l.service.id() == id))
        else {
            // Last.fm's is the only row to link from here, and it needs
            // no key: Enter names it, and the browser approves it as it
            // does Libre.fm.
            if self.config.scrobble.lastfm.is_none() {
                self.config.scrobble.lastfm = Some(Default::default());
                // Not approved for a run alone: unsaved, the next start
                // would not name Last.fm and would drop the account.
                if !self.save_config() {
                    self.config.scrobble.lastfm = None;
                    return None;
                }
            }
            return Some(Action::SettingChanged(which));
        };
        linked.enabled = !linked.enabled;
        if linked.enabled {
            // What it was owed while off goes now, not with the next listen.
            self.scrobble_outbox.send_waiting(linked.service.id());
        }
        let said = match linked.enabled {
            true => format!("scrobbling to {} again", linked.label()),
            false => format!("{} off", linked.label()),
        };
        crate::scrobble::store(self.scrobble_file.as_deref(), &self.scrobblers);
        self.say(said);
        None
    }

    fn on_setting_changed(&mut self, setting: settings::Setting) -> Option<Action> {
        match setting {
            settings::Setting::Theme => {
                self.palette = theme::Palette::from_config(&self.config.ui).0;
                self.repaint = Repaint::Wipe;
                None
            }
            // The folders are the library: it is read again, the way
            // a service switch reads it, when that is the service on.
            settings::Setting::LocalFolders
                if self.config.provider.kind == crate::config::ProviderKind::Local =>
            {
                Some(Action::SwitchProvider)
            }
            _ => None,
        }
    }

    fn activate_card(&mut self) -> Option<Action> {
        if self.selected_collection().is_some() {
            // Read before the level is put away: `push_level` takes
            // the cards with it, and the identity is read off the
            // card the user pressed enter on.
            let identity = self.selected_identity();
            // The sidebar stays where it is. Moving it to Tracks made
            // an opened album look like the favourites view and
            // highlighted the wrong nav entry.
            self.open_view(identity, Vec::new());
        }
        None
    }

    fn open_track_album(&mut self) -> Option<Action> {
        let track = self.selected_track()?;
        let (target, title) = album_of(&track)?;
        self.open_for(
            Some(target),
            false,
            title,
            track.artist.clone(),
            track.cover.clone(),
        );
        None
    }

    /// The selected track's own page, headed by what the row knows of it
    /// until the page lands.
    fn open_song(&mut self) -> Option<Action> {
        let track = self.selected_track()?;
        let target = Collection::Song(track.id);
        self.open_for(Some(target), false, track.title, track.artist, track.cover);
        None
    }

    /// The artist page of the credit under the cursor on a song's page.
    fn open_credit(&mut self) -> Option<Action> {
        let row = self.song.credit()?;
        let artist = crate::domain::Credit {
            id: row.artist.clone()?,
            name: row.name.clone(),
        };
        self.open_artist(artist);
        None
    }

    /// The playlist under the cursor on a song's page, one that holds it.
    fn open_holding(&mut self) -> Option<Action> {
        let uuid = self.song.held_by()?;
        let list = self.playlists.iter().find(|p| p.uuid == uuid)?.clone();
        let target = Some(Collection::Playlist(list.uuid));
        self.open_for(target, false, list.title, list.creator, list.cover);
        if let Some(open) = self.open.as_mut() {
            open.owner = list.owner;
        }
        None
    }

    fn open_selected_artist(&mut self) -> Option<Action> {
        let mut artists = match self.selected_track() {
            Some(track) => track.artists,
            None => self.selected_card()?.artists,
        };
        if artists.len() > 1 {
            self.artist_pick = Some(artistpick::Pick::new(artists));
        } else if let Some(artist) = artists.pop() {
            self.open_artist(artist);
        }
        None
    }

    /// What the wait waiting on `request` asked for could not be had: it
    /// is said, and that wait ends. Stepped out of when it is what the
    /// user sees, as nothing will come to fill it: kept, it drew an empty
    /// list under the name it was opened with. Under a search or the help
    /// it stops waiting and draws what it has.
    fn on_open_failed(&mut self, request: RequestId, message: String) -> Option<Action> {
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.request != request)
        {
            tracing::info!("dropping {message:?}, no longer waited for");
            return None;
        }
        // The read of the open playlist after a removal's answer, the one
        // request left that `x` waits on there: failed, it would hold `x`
        // until the playlist was left. One still waiting on the service's
        // answer keeps waiting.
        if let Some(uuid) = self.open_playlist_taking_tracks() {
            self.forget_answered(&uuid);
        }
        // An error often quotes the address it failed on, token included.
        self.say(music::redact(&message).into_owned());
        if self.wait_in_sight() {
            return self.close_for_good();
        }
        self.awaiting = false;
        None
    }

    /// Close the opened view for the one under it, for good: forward does
    /// not return to a wait nothing will fill, nor to what was deleted. What
    /// back would read again is asked for. With nothing under it, past the
    /// history's length, or with a search over it, which stays up, it is
    /// closed where it stands and the history is kept.
    fn close_for_good(&mut self) -> Option<Action> {
        if self.search.is_none() && self.go_back() {
            self.forward.pop();
        } else {
            self.clear_open();
        }
        self.load_if_needed()
    }

    /// `gone` was deleted: the opened view closes if it is of it, and those
    /// left in the history go, which back and forward would come to.
    fn close_deleted(&mut self, gone: &Collection) -> Option<Action> {
        let kept = |level: &mut Level| {
            if !is_view_of(gone, level.open.as_ref(), &level.song) {
                return true;
            }
            // A search left over it stays, over the section.
            level.open = None;
            level.song = songview::Open::default();
            level.tracks = LevelTracks::Section(None);
            level.tracklist = tracklist::TrackListState::default();
            level.search.is_some()
        };
        self.back.retain_mut(kept);
        self.forward.retain_mut(kept);
        is_view_of(gone, self.open.as_ref(), &self.song).then_some(Action::CloseCollection)
    }

    /// Whether the pane's wait is what the user sees: under no search, help
    /// or prompt, with nothing typed in the filter. A box such as the
    /// Session one leaves it in sight, though it takes the keys.
    fn wait_in_sight(&self) -> bool {
        self.showing() == Showing::Loading
            && !self.showing_help
            && self.prompt.is_none()
            && !self.filtering
    }

    /// Take the pane for `artist`'s page, unless it is up already: picked
    /// from a track on that page, it would be a second level of the same.
    fn open_artist(&mut self, artist: crate::domain::Credit) {
        let target = Collection::Artist(artist.id);
        if !self.already_showing(&target, &artist.name) {
            self.open_for(Some(target), true, artist.name, String::new(), None);
        }
    }

    /// The artists a wait for a track's artist found, several of them:
    /// the wait gives way to the list that asks which. Stepped out of for
    /// good, as nothing will ever arrive for it to show.
    fn on_artists_credited(
        &mut self,
        request: RequestId,
        artists: Vec<crate::domain::Credit>,
    ) -> Option<Action> {
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.request != request)
        {
            tracing::info!("dropping the artists of a track no longer waited for");
            return None;
        }
        // Something opened over the wait since, a search, the help or the
        // Session box, is what the user is busy with: stepping out from
        // under it lost a search, and a list under the help took its keys.
        // The wait goes on to the first artist's page, as before there was
        // a list.
        if !self.wait_in_sight() || self.keys_are_spoken_for() {
            let first = artists.into_iter().next()?;
            let target = Collection::Artist(first.id);
            return self.on_open_target(request, target, first.name, String::new(), None);
        }
        self.artist_pick = Some(artistpick::Pick::new(artists));
        self.close_for_good()
    }

    /// The highlighted track, in its turn: after an album asked for before
    /// it, even one whose tracks are still on their way.
    fn queue_track(&mut self, next: bool) {
        // The picked tracks, when any are, wherever the cursor is.
        let tracks = self.picked_or_selected();
        let title = match tracks.as_slice() {
            [] => return,
            [track] => track.title.clone(),
            several => format!("{} tracks", several.len()),
        };
        self.asked.push_back(Asked {
            whole: None,
            title: title.clone(),
            next,
            tracks: Some(Ok(tracks)),
        });
        self.queue_what_was_asked();
        // Still behind it, or the key would look as if it did nothing.
        if let Some(first) = self.asked.front() {
            self.say(format!("{title} — waiting for {}…", first.title));
        }
    }

    fn play_track_radio(&mut self) -> Option<Action> {
        // A song the service will not stream seeds no radio, as in Sonora.
        if let Some(track) = self.selected_track().filter(|t| t.unavailable) {
            self.refused(&track);
            return None;
        }
        // The same step opening anything else takes: what is on
        // screen goes on the history, and the radio takes the pane.
        let seed = self.track_radio()?;
        let title = self.track_radio_title();
        // The track's own artwork: a radio built from it is about
        // that record, and the mix's own cover is not in hand until
        // its items arrive.
        let cover = self
            .selected_track()
            .or_else(|| self.now_playing.track.clone())
            .and_then(|t| t.cover);
        let identity = self.heading_with_cover(
            Collection::Radio(seed),
            format!("{title} Radio"),
            cover,
            false,
        );
        self.open_view(identity, Vec::new());
        None
    }

    /// The radio of the album, playlist or artist card under the selection,
    /// headed by its name and its artwork, round where the card is.
    fn play_collection_radio(&mut self) -> Option<Action> {
        let station = self.selected_collection_radio()?;
        let card = self.selected_card()?;
        let title = format!("{} Radio", name_of(&card));
        let identity = self.heading_with_cover(station, title, card.cover_url, card.round);
        self.open_view(identity, Vec::new());
        None
    }

    fn go_to(&mut self, section: sidebar::Section) -> Option<Action> {
        if self.showing() == Showing::Section(section) {
            // Already there and nothing over it: pressing the number
            // again should not fill the history with the same place.
            return None;
        }
        self.leave_for_a_new_place();
        self.sidebar.select(section);
        self.load_if_needed()
    }

    /// The login screen for the service the config names: TIDAL waits for
    /// Enter to show its code, a server of the listener's own asks for its
    /// password.
    fn login_prompt(&self) -> login::LoginState {
        if let Some(server) = self.config.provider.kind.server() {
            if !self.resumes_kept_sign_in() {
                return self.server_prompt(server);
            }
        }
        match self.config.provider.kind {
            // Nothing to sign in to: the folders are read as soon as the
            // loop starts, and this is what the screen says meanwhile. With
            // none named yet, the first is asked for here.
            crate::config::ProviderKind::Local if self.config.local.folders().is_empty() => {
                let refused = self.folder_refused.clone();
                login::LoginState::Text {
                    field: login::Field::Folder,
                    typed: refused.unwrap_or_else(|| "~/Music".into()),
                }
            }
            crate::config::ProviderKind::Local => {
                login::LoginState::Busy("Reading your music folders…".into())
            }
            _ => login::LoginState::Idle,
        }
    }

    /// What the login screen calls the service.
    fn service_name(&self) -> &'static str {
        // With no provider -- one that failed to start -- a server is
        // still named, so its prompt does not ask for a TIDAL server.
        self.provider
            .as_ref()
            .map(|p| p.label())
            .or_else(|| self.config.provider.kind.server().map(|s| s.name()))
            .unwrap_or("TIDAL")
    }

    /// The login screen's key for going in without an account. Named
    /// rather than written where it is matched: the help modal lists the
    /// signed-in keys, and its test reads this file for every `Char('x')`.
    const GUEST_KEY: char = 'g';

    /// Whether the service can be used without an account -- YouTube
    /// Music can -- so the login screen offers it.
    fn guest_allowed(&self) -> bool {
        self.provider
            .as_ref()
            .is_some_and(|p| p.sign_in_options().contains(&music::SignIn::Anonymous))
    }

    /// Whether the sign-in kept is a guest's, to no account.
    fn is_guest(&self) -> bool {
        self.provider.as_ref().is_some_and(|p| p.stored_guest())
    }

    /// Whether the service is a server whose sign-in the provider keeps,
    /// for the account the config names: Enter resumes it, with no
    /// password. One kept for another server or another user is not, or
    /// what was changed in Settings would go on opening the old account.
    pub fn resumes_kept_sign_in(&self) -> bool {
        let (Some(server), Some(held)) = (self.config.provider.kind.server(), self.held_account())
        else {
            return false;
        };
        let named = self.config.server(server);
        named.is_account(&held.server, &held.username)
    }

    /// Whether the provider keeps a sign-in to open a session from: on a
    /// server, that of the account the config names.
    pub fn keeps_sign_in(&self) -> bool {
        match self.config.provider.kind.server() {
            Some(_) => self.resumes_kept_sign_in(),
            None => self.provider.as_ref().is_some_and(|p| p.stored()),
        }
    }

    /// The account whose sign-in the provider keeps.
    fn held_account(&self) -> Option<music::Connection> {
        self.provider.as_ref().and_then(|p| p.connection())
    }

    /// The login screen for the server the config names: the server and
    /// the user are asked for first when it names none, and the password
    /// every time.
    fn server_prompt(&self, server: crate::config::Server) -> login::LoginState {
        let kept = self.config.server(server);
        if kept.server.trim().is_empty() {
            return login::LoginState::Text {
                field: login::Field::Server(server),
                typed: String::new(),
            };
        }
        if kept.username.trim().is_empty() {
            return login::LoginState::Text {
                field: login::Field::Username(server),
                typed: String::new(),
            };
        }
        // Sonora fills an empty password with the one it keeps, which is
        // how a server that has moved is signed in to again. Offered to
        // the same user only, and not once a sign-in failed there: where
        // the server has not moved, or after a try at the new address, the
        // kept one is what was refused.
        let keeps = self.refused_account.as_ref() != Some(kept)
            && self.held_account().is_some_and(|held| {
                held.username.eq_ignore_ascii_case(kept.username.trim())
                    && !kept.is_at(&held.server)
            });
        login::LoginState::Password {
            server: kept.server.trim().to_owned(),
            username: kept.username.trim().to_owned(),
            typed: login::Secret::default(),
            keeps,
        }
    }

    /// True when the main pane is showing the home page rather than a list.
    fn on_home(&self) -> bool {
        // Explore and the genre pages it opens are drawn by the same
        // renderer as the home page, so they move the same way.
        match self.showing() {
            Showing::Rows => true,
            Showing::Section(section) => {
                matches!(
                    section,
                    sidebar::Section::Music | sidebar::Section::Explore | sidebar::Section::Picks
                )
            }
            _ => false,
        }
    }

    /// Move within an artist's page, which stacks its sections the way Top
    /// results does.
    fn artist_move(&mut self, dir: Dir) {
        let (width, height) = (self.last_main_width, self.last_main_height);
        let Some(page) = self.artist.page.as_ref() else {
            return;
        };
        // With the bio open, the bio is the page: up and down scroll it,
        // and the sections under it wait until it closes. Without this the
        // first screen of a long blurb was all of it that could be read.
        if self.artist.bio_open {
            let most = artistview::bio_overflow(page, width, height);
            self.artist.bio_scroll = match dir {
                Dir::Down => (self.artist.bio_scroll + 1).min(most),
                Dir::Up => self.artist.bio_scroll.saturating_sub(1),
                Dir::Left | Dir::Right => self.artist.bio_scroll,
            };
            return;
        }
        let Some(current) = self.artist.lit() else {
            return;
        };
        let present = artistview::Section::present(page);
        let at = present.iter().position(|s| *s == current).unwrap_or(0);
        // The rows the renderer gives the list at this size, so the keys
        // scroll it where it is drawn.
        let shown = self.page_list_len(page);
        let tracks_visible = self.page_list_rows();
        // Asked of the same function the renderer draws from, so a section
        // added to one is not missed by the other.
        let cards = artistview::cards(page, current).len();
        let in_view = self.page_sections_in_view(page, shown);
        let moved = Self::move_in_stack(
            Stacked {
                count: present.len(),
                at,
                tracks: present
                    .iter()
                    .position(|s| *s == artistview::Section::Tracks)
                    .map(|i| (i, &mut self.artist.tracks, shown, tracks_visible)),
                row: (current != artistview::Section::Tracks).then(|| {
                    (
                        &mut self.artist.rows[current.index()],
                        cards,
                        carousel::cards_to_land_in(scrollbar::content_width(width)),
                    )
                }),
                scroll: &mut self.artist.scroll,
                visible: in_view,
            },
            dir,
        );
        self.artist.section = present[moved].index();
    }

    /// What the section just moved to still needs fetching: what it has
    /// nothing to show of, or could not read the last time, unless that is
    /// on its way or was read as empty.
    fn load_if_needed(&mut self) -> Option<Action> {
        let section = self.sidebar.section();
        match section {
            // Under a view opened over them they wait: they are read again
            // once it is left.
            sidebar::Section::Tracks if self.open.is_some() => None,
            sidebar::Section::Releases => self.releases_opened(),
            // Every time: an output plugged in since the last visit is there.
            sidebar::Section::Settings => Some(Action::ListOutputs),
            _ => (self.missing(section) && self.unread(section)).then(|| self.ask(section)),
        }
    }

    /// Whether what `section` shows is not in hand, or is left from before a
    /// reading that failed.
    fn missing(&self, section: sidebar::Section) -> bool {
        match section {
            _ if matches!(self.readings.get(&section), Some(Reading::Failed(_))) => true,
            sidebar::Section::Music => self.home.rows.is_empty(),
            sidebar::Section::Explore => self.explore.rows.is_empty(),
            sidebar::Section::Picks => self.picks.rows.is_empty(),
            // Read again once a view was opened over them.
            sidebar::Section::Tracks => true,
            _ => self.lists_none(section),
        }
    }

    /// Whether `section` is a list with nothing in it.
    fn lists_none(&self, section: sidebar::Section) -> bool {
        match section {
            sidebar::Section::Playlists => self.playlists.is_empty(),
            sidebar::Section::Albums => self.albums.is_empty(),
            sidebar::Section::Tracks => self.tracks.is_empty(),
            sidebar::Section::Profiles => self.artists.is_empty(),
            sidebar::Section::Radio => self.stations.is_empty(),
            sidebar::Section::Releases => self.releases.listed.is_empty(),
            _ => false,
        }
    }

    /// Whether what `section` shows is to be read: until it is, and again
    /// after it could not be, unless it is being read; New releases every
    /// day, for what came out since.
    fn unread(&self, section: sidebar::Section) -> bool {
        match self.readings.get(&section) {
            Some(Reading::Asked) => false,
            Some(Reading::Read) if section == sidebar::Section::Releases => {
                self.releases.outdated()
            }
            // Read as empty before the service listed what is hearted
            // there, which it can do a while after.
            Some(Reading::Read) => self.lists_none(section) && self.hearted(section),
            Some(Reading::Failed(_)) | None => true,
        }
    }

    /// Whether anything of the kind `section` lists has a heart.
    fn hearted(&self, section: sidebar::Section) -> bool {
        let hearts = &self.favourites;
        match section {
            sidebar::Section::Tracks => !hearts.tracks.is_empty(),
            sidebar::Section::Playlists => !hearts.playlists.is_empty(),
            sidebar::Section::Albums => !hearts.albums.is_empty(),
            sidebar::Section::Profiles => !hearts.artists.is_empty(),
            _ => false,
        }
    }

    /// What `section` shows asked for, and waited on.
    fn ask(&mut self, section: sidebar::Section) -> Action {
        self.readings.insert(section, Reading::Asked);
        match section {
            sidebar::Section::Music => Action::LoadHome,
            sidebar::Section::Explore => Action::LoadExplore,
            sidebar::Section::Picks => Action::LoadPicks,
            sidebar::Section::Radio => Action::LoadStations,
            _ => Action::LoadList(section),
        }
    }

    /// All that signing in reads is on its way, asked for by the loop.
    fn library_asked(&mut self) {
        let asked = READ_AT_SIGN_IN.map(|section| (section, Reading::Asked));
        self.readings.extend(asked);
    }

    /// New releases gone to: read unless they were today or are being
    /// read, and told of where the home page's row read them.
    fn releases_opened(&mut self) -> Option<Action> {
        if std::mem::take(&mut self.releases_untold) {
            self.say(releases_said(&self.releases, &self.keymap));
        }
        match self.unread(sidebar::Section::Releases) {
            true => self.read_all_releases(),
            false => None,
        }
    }

    /// The page of rows on screen, whichever it is: one opened from a card,
    /// else the section's own.
    fn rows_on_screen(&self) -> &home::HomeState {
        self.opened_page
            .as_ref()
            .unwrap_or(match self.sidebar.section() {
                sidebar::Section::Explore => &self.explore,
                sidebar::Section::Picks => &self.picks,
                _ => &self.home,
            })
    }

    fn rows_on_screen_mut(&mut self) -> &mut home::HomeState {
        let section = match self.sidebar.section() {
            sidebar::Section::Explore => &mut self.explore,
            sidebar::Section::Picks => &mut self.picks,
            _ => &mut self.home,
        };
        self.opened_page.as_mut().unwrap_or(section)
    }

    /// Public so a test can drive the app the way a person does: keys in,
    /// buffer out. Reaching past this and calling the handlers directly is
    /// how a hint has twice been drawn for a key that did nothing.
    ///
    /// What it asks of a playlist waits on the rows `x` took out of it.
    pub fn on_key(&mut self, key: KeyEvent) -> Option<Action> {
        let asked = self.asked_by(key)?;
        let asked = self.after_its_removal(asked)?;
        // Added, the picked tracks are picked no more; held back by a
        // removal, they wait for the key to be pressed again.
        if adds_picked(&asked) {
            self.let_picks_go();
        }
        Some(asked)
    }

    /// A click on the cell `at`, on what the last frame drew there: what
    /// the key drawn there does, or the point of the track the progress
    /// bar is clicked at.
    fn on_click(&mut self, at: ratatui::layout::Position) -> Option<Action> {
        let (area, spot) = self.spots.at(at)?;
        let spot = spot.clone();
        // A click on what the list shows lets go of the filter box, as
        // Enter there does, the text kept.
        if !matches!(
            spot,
            mouse::Spot::Covered | mouse::Spot::Does(_) | mouse::Spot::Along
        ) {
            self.filtering = false;
        }
        match spot {
            mouse::Spot::Covered => None,
            mouse::Spot::Does(action) => Some(action),
            mouse::Spot::Along => {
                // Of a length not known yet, every point would be the start.
                let track = self.now_playing.track.as_ref();
                let length = track.map(|t| t.duration).filter(|d| !d.is_zero())?;
                let to = length.mul_f64(mouse::along(area, at.x));
                self.reachable(to).map(Action::PlayFrom)
            }
            mouse::Spot::Row(row) => self.click_row(row),
            mouse::Spot::Card { row, card } => {
                self.pick_card(row, card)?;
                self.press(KeyCode::Enter)
            }
            // The artist and search pages stack rows that do not say which
            // they are, and the key would act on the one lit.
            mouse::Spot::Step { row, right } => {
                self.pick_row(row?)?;
                self.move_horizontal(if right { Dir::Right } else { Dir::Left })
            }
            mouse::Spot::SeeAll { row } => {
                self.pick_row(row?)?;
                Some(Action::SeeAll)
            }
        }
    }

    /// The key that does `code`'s default in this config, pressed: what a
    /// click does is what that key does where it is.
    fn press(&mut self, code: KeyCode) -> Option<Action> {
        let key = self.keymap.pressed_for(code)?;
        self.on_key(KeyEvent::from(key))
    }

    /// The `row`th row of the list showing selected, or, where it already
    /// was, opened or played by the key that does it.
    fn click_row(&mut self, row: usize) -> Option<Action> {
        let section = self.sidebar.section();
        let selected = match self.showing() {
            Showing::Queue => &mut self.queue_list.selected,
            Showing::History => &mut self.history_list.selected,
            Showing::Tracks | Showing::Section(sidebar::Section::Tracks) => {
                &mut self.tracklist.selected
            }
            // Their lists are among their other sections.
            Showing::Search(_) | Showing::Artist | Showing::Song => return None,
            // A grid drawn as a list of records.
            _ if self.on_grid() => &mut self.grid_state_mut(section).selected,
            _ => return None,
        };
        if std::mem::replace(selected, row) != row {
            return None;
        }
        self.press(KeyCode::Enter)
    }

    /// The `row`th row of the page of rows showing selected.
    fn pick_row(&mut self, row: usize) -> Option<()> {
        if !self.on_home() {
            return None;
        }
        let page = self.rows_on_screen_mut();
        (row < page.rows.len()).then(|| page.row = row)
    }

    /// The `card`th card of the `row`th row, or of the grid, selected.
    fn pick_card(&mut self, row: Option<usize>, card: usize) -> Option<()> {
        if let Some(row) = row {
            self.pick_row(row)?;
            let row = self.rows_on_screen_mut().current_row_mut()?;
            row.state.selected = card;
            return Some(());
        }
        match self.showing() {
            Showing::Search(_) | Showing::Artist => None,
            _ if self.on_grid() => {
                let section = self.sidebar.section();
                self.grid_state_mut(section).selected = card;
                Some(())
            }
            _ => None,
        }
    }

    /// Whatever has the keyboard is asked first, in this order; each takes
    /// the key or lets it through to the next, and the commands come last.
    fn asked_by(&mut self, key: KeyEvent) -> Option<Action> {
        if let Some(taken) = self.on_modal_key(unheld(key)) {
            return taken;
        }
        if let Some(taken) = self.on_ctrl_key(key) {
            return taken;
        }
        if let Some(taken) = self.on_text_key(key.code) {
            return taken;
        }
        if self.release_asked_about().is_some() {
            return self.on_release_key(key.code);
        }
        // What the user asked this key to mean, before anything reads it.
        // Rebinding is a translation rather than a table of its own: every
        // key below is guarded by what is on screen, and a table would have
        // to carry all of that or lose it.
        //
        // Not applied to the text boxes above: while one has the keyboard
        // `q` is a letter, and a config that could change that would be a
        // config that breaks typing.
        let code = self.keymap.resolve(key.code);

        // A question about the Widevine module takes every key: y or n
        // answer it, j and k scroll the terms, nothing else gets through.
        // The letters it shows, whatever the keymap moved.
        if self.cdm.asking() {
            return self.on_cdm_key(key.code);
        }
        if let Some(taken) = self.on_pane_key(code) {
            return taken;
        }
        // Then as they are drawn over one another: the sign-in screen under
        // the question and the panes, the list under it.
        if self.session.is_none() {
            if let Some(taken) = self.on_login_key(key.code, code) {
                return taken;
            }
        }
        if let Some(taken) = self.on_list_key(code) {
            return taken;
        }
        self.on_command_key(code)
    }

    // What `on_key` hands each part of the screen that can take a key. One
    // returning `Option<Option<Action>>` takes the key when it is `Some`,
    // and lets it through to the next when it is `None`.

    /// The boxes over everything, each owning the keyboard while it is
    /// up. What is typed into a playlist prompt or a setting is text, `q`
    /// included, and the keymap does not apply to it. A letter held with
    /// Ctrl is theirs too, as no key at all: let through, ctrl-d would
    /// scroll the page behind the box.
    fn on_modal_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        // The rules' editor is drawn over every box, as its rules can arrive
        // while another is up; it takes the keys until it is left.
        if self.smart_form.is_some() {
            return Some(self.on_smart_form_key(code));
        }
        // Next, as it is drawn over the rest: it can come up over one when
        // its tags arrive.
        if self.tag_form.is_some() {
            return Some(self.on_tag_form_key(code));
        }
        if self.station_form.is_some() {
            return Some(self.on_station_form_key(code));
        }
        if self.prompt.is_some() {
            return Some(self.on_prompt_key(code));
        }
        if self.artist_pick.is_some() {
            return Some(self.on_artist_pick_key(code));
        }
        if self.library_pick.is_some() {
            return Some(self.on_library_pick_key(code));
        }
        if self.channel_pick.is_some() {
            return Some(self.on_channel_pick_key(code));
        }
        if self.setting_edit.is_some() {
            return Some(self.on_setting_edit_key(code));
        }
        if self.session_box.is_some() {
            return Some(self.on_session_box_key(code));
        }
        None
    }

    fn on_session_box_key(&mut self, pressed: KeyCode) -> Option<Action> {
        let open = self.session_box.as_mut()?;
        // A code is typed in digits, whatever they are bound to.
        let code = match pressed {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace => pressed,
            _ if open.code.is_some() => pressed,
            other => self.keymap.resolve(other),
        };
        let outcome = sessionview::on_key(open, &self.listening, code);
        // A cover under the box is a cell the diff skips.
        self.repaint = self.repaint.max(Repaint::Redraw);
        self.act_on_session(outcome);
        None
    }

    fn act_on_session(&mut self, outcome: sessionview::Outcome) {
        match outcome {
            sessionview::Outcome::Kept => {}
            sessionview::Outcome::Closed => self.session_box = None,
            sessionview::Outcome::Start => self.start_session(None),
            sessionview::Outcome::Join(code) => self.start_session(Some(&code)),
            sessionview::Outcome::Kick(id) => self.listening.kick(&id),
            sessionview::Outcome::Copy(code) => {
                self.clipboard = Some(code);
                self.say("Session code copied");
            }
            sessionview::Outcome::Leave => self.leave_session(),
        }
    }

    /// Whether the service is a folder of files, which has nothing for the
    /// others in a Sonora Session to play.
    fn on_local_files(&self) -> bool {
        self.signed_in_to(crate::config::ProviderKind::Local)
    }

    fn signed_in_to(&self, kind: crate::config::ProviderKind) -> bool {
        let service = self.session.as_ref().and_then(|s| s.service());
        service == Some(kind)
    }

    /// Starts a session, or joins the one `code` names, as the account
    /// signed in.
    fn start_session(&mut self, code: Option<&str>) {
        let streaming = self.session.as_ref().filter(|_| !self.on_local_files());
        let Some(me) = streaming.map(|session| session.me()) else {
            return self.say("Sign in to a streaming service to start or join a Session.");
        };
        let server = crate::listening::server::address(&self.config.sessions.server);
        let here = self.session_here();
        match code {
            Some(code) => self.listening.join(code, server, me, &here),
            None => self.listening.start(server, me, &here),
        }
    }

    /// Leaves the session, or gives up on the one on its way: the answer to
    /// that may be here already, and is not heard.
    fn leave_session(&mut self) {
        self.listening.leave();
        self.session_link += 1;
    }

    fn on_listening_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::ToggleSession => {
                self.session_box = match self.session_box.take() {
                    Some(_) => None,
                    None => Some(sessionview::SessionBox::new(&self.listening)),
                };
                self.repaint = self.repaint.max(Repaint::Redraw);
            }
            Action::SessionHeard { link, heard } if link == self.session_link => {
                let here = self.session_here();
                self.listening.heard(heard, &here);
            }
            Action::SessionFound { provider, found } => {
                let here = self.session_here();
                self.listening.found(found, &provider, &here);
            }
            _ => {}
        }
        None
    }

    fn tick_session(&mut self) {
        if self.listening.active() {
            let here = self.session_here();
            self.listening.tick(&here);
        }
    }

    /// What plays here, as the session reads it. What autoplay found is left
    /// out of what is to come: as with Sonora, everyone's app finds its own.
    pub fn session_here(&self) -> crate::listening::Here {
        use crate::playback::Source;
        let session = self.session.as_deref();
        let shared = crate::catalogue::shared_track;
        let entries = self.queue.entries();
        let coming = entries.into_iter().skip(self.queue.position() + 1);
        let coming = coming.filter(|(_, source)| *source != Source::Autoplay);
        let coming = coming.map(|(track, source)| (shared(track), source == Source::User));
        let failed = self.tally.failed.as_ref();
        crate::listening::Here {
            provider: session.map_or("", |session| session.kind()),
            public_art: session.is_some_and(|session| session.public_art()),
            track: self.now_playing.track.as_ref().map(shared),
            upcoming: crate::listening::shared_upcoming(coming),
            playing: self.now_playing.playing,
            loading: self.starting.is_some(),
            position: self.now_playing.live(),
            seeks: self.tally.seeks,
            ends: self.tally.ends,
            fails: self.tally.fails,
            starts: self.tally.starts,
            failed: failed.map(|id| music::TrackId::from(id.as_str())),
        }
    }

    /// Why `action` waits, while a Sonora Session holds playback here for
    /// a song this service lacks: play, pause and seeks wait for the
    /// session to move on, and so does moving on, for all but its host.
    pub fn session_holds(&self, action: &Action) -> Option<String> {
        let held = self.listening.held()?;
        let moving_on = self.listening.held_from_moving_on();
        match action {
            Action::TogglePause
            | Action::SeekForward
            | Action::SeekBack
            | Action::SkipTo(_)
            | Action::PlayFrom(_)
            | Action::ResumeFrom(_) => Some(held),
            Action::QueueNext | Action::QueuePrevious if moving_on => Some(held),
            _ => None,
        }
    }

    /// Whether `action` is the start or the end of another track than the
    /// one in the bar: the listener moved on while word of it was on its
    /// way, and it would count a play of the track in the bar, or skip it.
    /// The same track started twice in a row cannot be told apart, as in
    /// Sonora. Whatever a radio station let go of still says is late too,
    /// though the bar shows it.
    pub fn of_another_track(&self, action: &Action) -> bool {
        use crate::playback::PlaybackEvent;
        let Action::Playback(event) = action else {
            return false;
        };
        let let_go = self.unloaded && self.plays_station();
        let playing = self.now_playing.track.as_ref().map(|t| &t.id);
        match event {
            PlaybackEvent::Started { id, .. } | PlaybackEvent::Finished(id) => {
                let_go || (id.is_some() && id.as_ref() != playing)
            }
            PlaybackEvent::Position(_)
            | PlaybackEvent::Titled { .. }
            | PlaybackEvent::Failed { .. }
            | PlaybackEvent::Throttled { .. } => let_go,
            _ => false,
        }
    }

    fn on_prompt_key(&mut self, code: KeyCode) -> Option<Action> {
        if code == KeyCode::Tab && self.prompt.as_mut().is_some_and(playlistedit::swap_kind) {
            return None;
        }
        let takers = self.playlists_taking_tracks();
        let outcome = playlistedit::on_key(self.prompt.as_mut()?, code, &takers);
        if let playlistedit::Outcome::Refused(why) = outcome {
            self.say(why);
            return None;
        }
        // A write to the folders refused while another runs keeps the
        // prompt, with what was typed in it.
        let refused =
            matches!(outcome, playlistedit::Outcome::Folders(_)) && !self.folders_editable();
        if matches!(outcome, playlistedit::Outcome::Kept) || refused {
            return None;
        }
        self.prompt = None;
        self.repaint = Repaint::Wipe;
        self.prompt_answered(outcome)
    }

    /// What a prompt that closed asks for.
    fn prompt_answered(&mut self, outcome: playlistedit::Outcome) -> Option<Action> {
        match outcome {
            playlistedit::Outcome::Kept
            | playlistedit::Outcome::Refused(_)
            | playlistedit::Outcome::Closed => None,
            playlistedit::Outcome::Done(edit) => self.unless_put_back(edit).map(Action::Edit),
            playlistedit::Outcome::Folders(edit) => self.ask_folders(edit),
            playlistedit::Outcome::Export { uuid, title, path } => {
                Some(Action::ExportPlaylist { uuid, title, path })
            }
            playlistedit::Outcome::DeleteFile { id, title } => {
                Some(Action::DeleteFile { id, title })
            }
            playlistedit::Outcome::RemoveStation { id, name } => {
                Some(Action::EditStation(StationEdit::Remove { id, name }))
            }
        }
    }

    /// The folder on screen, by its id and the path drawn, where `N` makes
    /// a playlist or a folder: none at the top, or once the folder open is
    /// gone from the library.
    fn new_within(&self) -> Option<(String, String)> {
        self.in_sight(self.open_folder())
            .filter(|id| self.folder_path(id).is_some())
            .map(|id| (id.to_owned(), self.folder_label(id)))
    }

    fn on_library_pick_key(&mut self, pressed: KeyCode) -> Option<Action> {
        // Space ticks, as Esc and Enter answer, whatever action they were
        // bound to; the moves follow the keymap, and the key the user gave
        // Space's action is not Space here.
        let code = match pressed {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ') => pressed,
            other => match self.keymap.resolve(other) {
                KeyCode::Char(' ') => KeyCode::Null,
                moved => moved,
            },
        };
        let outcome = librarypick::on_key(self.library_pick.as_mut()?, code);
        if outcome == librarypick::Outcome::Kept {
            return None;
        }
        self.library_pick = None;
        self.repaint = self.repaint.max(Repaint::Redraw);
        match outcome {
            librarypick::Outcome::Read(libraries) => Some(Action::UseLibrary(libraries)),
            _ => None,
        }
    }

    /// A key into the tag form. A write leaves it up, as what was typed is
    /// nowhere else until the file has taken it.
    fn on_tag_form_key(&mut self, code: KeyCode) -> Option<Action> {
        let form = self.tag_form.as_mut()?;
        // The key takes the last refusal down, and its lines with it: a
        // cover the form leaves is a cell the diff skips.
        if form.refused.is_some() {
            self.repaint = self.repaint.max(Repaint::Redraw);
        }
        match form.on_key(code) {
            form::Outcome::Kept => None,
            // Remembered at once, as Sonora does, whether or not the tags
            // are written: it is how the next file is written too.
            form::Outcome::Checked(keep) => {
                self.state.keep_tag_dates = keep;
                self.save_state();
                None
            }
            form::Outcome::Closed => {
                self.tag_form = None;
                self.repaint = Repaint::Wipe;
                None
            }
            form::Outcome::Write(tags) => {
                let (id, title) = (form.about.id.clone(), form.about.title.clone());
                let new_year = tags.date != form.read.date;
                Some(Action::WriteTags {
                    request: self.next_request(),
                    id,
                    title,
                    tags,
                    new_year,
                })
            }
        }
    }

    /// A key into a station's form. One that is no station a server could
    /// keep is said, and the form stays up to put it right.
    fn on_station_form_key(&mut self, code: KeyCode) -> Option<Action> {
        let draft = match self.station_form.as_mut()?.on_key(code) {
            form::Outcome::Kept | form::Outcome::Checked(_) => return None,
            form::Outcome::Closed => None,
            form::Outcome::Write(draft) if !form::streamable(&draft) => {
                self.say("a station needs a name and an http or https address");
                return None;
            }
            form::Outcome::Write(draft) => Some(*draft),
        };
        let about = self.station_form.take()?.about;
        self.repaint = Repaint::Wipe;
        draft.map(|draft| Action::EditStation(StationEdit::of(about, draft)))
    }

    /// A key into the rules' editor. What it cannot take is said, and the
    /// editor stays up to put it right. A save leaves it up as well, as what
    /// was typed is nowhere else until the server has taken it.
    fn on_smart_form_key(&mut self, code: KeyCode) -> Option<Action> {
        let form = self.smart_form.as_mut()?;
        let before = form.shape();
        let outcome = form.on_key(code);
        // Lower than it was, the box may leave a cover: a cell the diff
        // skips, with the old border on it.
        if form.shape() != before {
            self.repaint = self.repaint.max(Repaint::Redraw);
        }
        let edit = match outcome {
            smartedit::Outcome::Kept => return None,
            smartedit::Outcome::Refused(why) => {
                self.say(why);
                return None;
            }
            smartedit::Outcome::Closed => {
                self.smart_form = None;
                self.repaint = Repaint::Wipe;
                return None;
            }
            smartedit::Outcome::Create { name, rules } => playlistedit::Edit::MakeSmart {
                request: self.next_request(),
                name,
                rules: Box::new(rules),
            },
            smartedit::Outcome::Update { id, name, update } => playlistedit::Edit::Rules {
                request: self.next_request(),
                uuid: id,
                name,
                update: Box::new(update),
            },
        };
        Some(Action::Edit(edit))
    }

    fn on_artist_pick_key(&mut self, pressed: KeyCode) -> Option<Action> {
        if let Some(artist) = self.list_key(|app| &mut app.artist_pick, pressed) {
            self.open_artist(artist);
        }
        None
    }

    fn on_channel_pick_key(&mut self, pressed: KeyCode) -> Option<Action> {
        let channel = self.list_key(|app| &mut app.channel_pick, pressed)?;
        // Opening the session again stops the music and empties the queue:
        // not for the channel already in use.
        (!channel.active).then_some(Action::UseChannel(channel.account.id))
    }

    /// The row `pressed` chose in `list`, which any answer closes.
    fn list_key<T: Clone>(
        &mut self,
        list: fn(&mut Self) -> &mut Option<listbox::Pick<T>>,
        pressed: KeyCode,
    ) -> Option<T> {
        // Esc and Enter answer the list whatever action they were bound
        // to, as they do a playlist prompt; the moves follow the keymap.
        let code = match pressed {
            KeyCode::Esc | KeyCode::Enter => pressed,
            other => self.keymap.resolve(other),
        };
        let chosen = match list(self).as_mut()?.on_key(code) {
            listbox::Picked::Kept => return None,
            listbox::Picked::Closed => None,
            listbox::Picked::Chosen(row) => Some(row),
        };
        *list(self) = None;
        // A cover under the list is a cell the diff skips: the names
        // would stay drawn over it.
        self.repaint = self.repaint.max(Repaint::Redraw);
        chosen
    }

    fn on_setting_edit_key(&mut self, code: KeyCode) -> Option<Action> {
        let edit = self.setting_edit.as_mut()?;
        match code {
            KeyCode::Char(c) => edit.typed.push(c),
            KeyCode::Backspace => {
                edit.typed.pop();
            }
            KeyCode::Enter => {
                let edit = self.setting_edit.take().expect("checked");
                self.repaint = Repaint::Wipe;
                // Left empty, the box adds no folder: the library read again
                // for it would stop the music and empty the queue.
                let folder = edit.setting == settings::Setting::LocalFolders;
                if folder && edit.typed.trim().is_empty() {
                    return None;
                }
                return Some(Action::SettingTyped(edit.setting, edit.typed));
            }
            KeyCode::Esc => {
                self.setting_edit = None;
                self.repaint = Repaint::Wipe;
            }
            _ => {}
        }
        None
    }

    /// The keys held with Ctrl: half a screen either way, and every row
    /// picked.
    fn on_ctrl_key(&mut self, key: KeyEvent) -> Option<Option<Action>> {
        // Read before the keymap: the map knows keys, not modifiers, and
        // would translate the `d` of ctrl-d as a bare `d`. Not while a box
        // has the keyboard, where nothing is a command.
        let command = key
            .modifiers
            .contains(crossterm::event::KeyModifiers::CONTROL)
            && !self.filtering
            && !self.search.as_ref().is_some_and(|s| s.typing);
        match key.code {
            KeyCode::Char('d') if command => Some(Some(Action::HalfPage { down: true })),
            KeyCode::Char('u') if command => Some(Some(Action::HalfPage { down: false })),
            // Every row of a track list picked, as Sonora's own Ctrl+A.
            KeyCode::Char('a') if command && self.pick_target().is_some() => {
                let listed = self.listed_tracks();
                self.pick_target()?.pick_all(&listed);
                Some(None)
            }
            // Any other letter held with Ctrl does nothing: it is not that
            // letter.
            _ => (unheld(key) != key.code).then_some(None),
        }
    }

    fn on_search_box_key(&mut self, code: KeyCode) -> Option<Action> {
        let mut query = self
            .search
            .as_ref()
            .map(|s| s.query.clone())
            .unwrap_or_default();
        match code {
            KeyCode::Esc => {
                // Escape backs out of search entirely rather than only
                // leaving the box: a box with no way back to the app
                // would be a trap.
                return Some(Action::CloseSearch);
            }
            KeyCode::Enter => {
                if let Some(state) = self.search.as_mut() {
                    state.typing = false;
                }
                return Some(Action::RunSearch(words(&query).to_owned()));
            }
            KeyCode::Backspace => {
                query.pop();
            }
            KeyCode::Char(c) => query.push(c),
            _ => return None,
        }
        if let Some(state) = self.search.as_mut() {
            // A search still out for other words is waited for no more: what
            // it finds is dropped.
            state.pending &= words(&state.query) == words(&query);
            state.query = query;
        }
        None
    }

    fn on_filter_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Esc | KeyCode::Enter => {
                self.filtering = false;
                if code == KeyCode::Esc {
                    self.set_filter(String::new());
                }
            }
            KeyCode::Backspace => {
                let mut f = self.filter_text().to_string();
                f.pop();
                self.set_filter(f);
            }
            KeyCode::Char(c) => {
                let mut f = self.filter_text().to_string();
                f.push(c);
                self.set_filter(f);
            }
            _ => {}
        }
        None
    }

    // Any key closes the help, including the one that opened it. A modal
    // that takes a specific key to dismiss is one more thing to know.
    // The queue is a view rather than a notice: it moves and it edits,
    // so only the keys it does not use close it. Nothing is passed on
    // to the app behind -- pressing `q` to shut it must not also quit.
    fn on_list_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        match self.showing() {
            Showing::Queue => self.on_queue_key(code),
            Showing::History => self.on_history_key(code),
            Showing::Zen => Self::on_zen_key(code),
            _ => None,
        }
    }

    /// The queue's own keys. Only these: it used to take every key and
    /// close on any it did not know, which made each command a way out
    /// and none of them a command -- `A` over the track that was playing
    /// shut the queue instead of liking it. The rest fall through to what
    /// they always do, and act on the row under the cursor, which
    /// `selected_track` reads from the queue while it is showing.
    fn on_queue_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        let len = self.queue.len();
        if (self.queue_list).on_step_key(code, len, self.over_list_visible()) {
            return Some(None);
        }
        match code {
            KeyCode::Char('x') | KeyCode::Delete | KeyCode::Backspace => {
                Some(self.queue_remove_key())
            }
            // Jump to it, which is what enter means in every list here.
            // Taken even when there is nothing to jump to: falling
            // through would open whatever the hidden page had selected.
            KeyCode::Enter => {
                Some((len > 0).then_some(Action::JumpInQueue(self.queue_list.selected)))
            }
            // Whether the queue has an end. Apple Music puts the same
            // switch at the top of its Playing Next list: the place
            // you look when wondering what comes after the last row.
            KeyCode::Char('i') => Some(Some(Action::ToggleAutoplay)),
            // Sonora's Reset, by the key that puts any other list in order.
            KeyCode::Char('O') => Some(Some(Action::ResetQueue)),
            KeyCode::Char('u') => Some(self.undo_key()),
            // The key that opened it closes it, which is a step back:
            // the queue is a view of its own. Escape and `[` reach the
            // same step below, as they do from any view.
            KeyCode::Char('Q') => Some(Some(Action::GoBack)),
            _ => None,
        }
    }

    /// The row out of the queue. Removing what is playing has to stop or
    /// move the player, which the loop does -- `update` cannot reach the
    /// audio thread.
    fn queue_remove_key(&mut self) -> Option<Action> {
        if self.queue.is_empty() {
            return None;
        }
        // Taking a track out shortens the list and uncovers a row of
        // whatever was drawn there before.
        self.repaint = Repaint::Wipe;
        // Those picked, the cursor where the first of them was; else the
        // row it is on.
        let (rows, _) = self.rows_to_move();
        self.let_picks_go();
        self.queue_list.selected = *rows.first()?;
        Some(Action::RemoveQueued(rows))
    }

    /// The history's keys, as the queue's: only its own, the rest fall
    /// through and act on the row under the cursor.
    fn on_history_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        let len = self.queue.history().count();
        if (self.history_list).on_step_key(code, len, self.over_list_visible()) {
            // On the last row, the page after it is asked for, once the
            // read under way is over.
            let last = self.history_list.selected + 1 >= len;
            let older = self.plays_next.clone().filter(|_| last);
            return Some(older.and_then(|from| self.ask_plays(Some(from))));
        }
        if self.on_history() && self.played_elsewhere(code) {
            return Some(None);
        }
        match code {
            // Bringing a played track back means queuing it next; `n`
            // then reaches it: `e` under another name, so those picked go
            // when some are. Taken even with nothing to queue, or it
            // would open whatever the hidden page had selected.
            KeyCode::Enter => Some((len > 0).then_some(Action::QueueTrackNext)),
            KeyCode::Char('H') => Some(Some(Action::GoBack)),
            _ => None,
        }
    }

    /// Whether the keys act on the songs of the history: it is showing, with
    /// nothing over it.
    fn on_history(&self) -> bool {
        self.showing() == Showing::History && !self.list_is_covered()
    }

    /// Whether `code` would take by its id a song of the history played on
    /// another service, whose ids name nothing here, or another song: where
    /// it was played is said instead. One among those picked holds them all
    /// back, still picked. `Y` asks by name, and goes through.
    fn played_elsewhere(&mut self, code: KeyCode) -> bool {
        let mut rows = match code {
            KeyCode::Enter | KeyCode::Char('e' | 'E' | 'P') => self.picked().0,
            KeyCode::Char('A' | 'y' | 'c' | 'a' | 'w' | 'R' | 'd' | 'T') => Vec::new(),
            _ => return false,
        };
        if rows.is_empty() {
            rows.push(self.history_list.selected);
        }
        let Some(here) = self.session.as_ref().map(|s| s.slug()) else {
            return false;
        };
        let elsewhere = rows.iter().find_map(|row| {
            let song = self.queue.history().nth(*row)?;
            let service = song.service.as_deref().filter(|at| *at != here)?;
            let (title, name) = (&song.title, crate::listening::service_name(service));
            Some(format!(
                "played on {name}: switch to it in Settings to play {title} again"
            ))
        });
        let Some(why) = elsewhere else {
            return false;
        };
        self.say(why);
        true
    }

    /// Zen has nothing to move through: the keys that would move a
    /// cursor or open a row reach nothing, rather than the view hidden
    /// under it, and neither does `B`, whose sidebar Zen leaves out either
    /// way. The transport and the playing track's keys fall through.
    fn on_zen_key(code: KeyCode) -> Option<Option<Action>> {
        match code {
            KeyCode::Char('Z') => Some(Some(Action::GoBack)),
            KeyCode::Up | KeyCode::Down | KeyCode::Char('j' | 'k' | 'J' | 'K' | 'B') => Some(None),
            _ => Self::works_the_view(code).then_some(None),
        }
    }

    /// Whether `code` moves across the view showing, opens what is lit in
    /// it or changes it. With that view out of sight, it would play a song,
    /// change a setting or take a track out of a playlist unseen.
    fn works_the_view(code: KeyCode) -> bool {
        matches!(
            code,
            KeyCode::Enter
                | KeyCode::Left
                | KeyCode::Right
                | KeyCode::Tab
                | KeyCode::Delete
                | KeyCode::Backspace
                | KeyCode::Char('h' | 'l' | '/' | 'o' | 't')
                | KeyCode::Char('x' | '<' | '>' | 'O' | 'I' | '*' | 'v' | 'i')
                | KeyCode::Char('m' | 'D' | 'f' | 'V' | 'X' | 'C' | 'g')
        )
    }

    /// The release to ask about now. One heard of while the keyboard is
    /// another box's waits for it to close: the y of a password would have
    /// quit the app to update it.
    fn release_asked_about(&self) -> Option<&str> {
        match &self.release {
            releaseview::Release::Offered(tag) if !self.keys_are_spoken_for() => Some(tag),
            _ => None,
        }
    }

    /// Whether something else on screen is being typed in or answered:
    /// what `asked_by` hands a key to before the question about a release,
    /// the question about Widevine, and a sign-in under way.
    fn keys_are_spoken_for(&self) -> bool {
        let boxes = [
            self.typing(),
            self.smart_form.is_some(),
            self.tag_form.is_some(),
            self.prompt.is_some(),
            self.artist_pick.is_some(),
            self.library_pick.is_some(),
            self.channel_pick.is_some(),
            self.session_box.is_some(),
            self.cdm.asking(),
            self.session.is_none() && self.login.under_way(),
        ];
        boxes.contains(&true)
    }

    /// Whether text is being typed, into a search, a filter or a box over
    /// the page, rather than a list picked from or a question answered.
    fn typing(&self) -> bool {
        let fields = [
            self.station_form.is_some(),
            (self.prompt.as_ref()).is_some_and(|prompt| prompt.typing()),
            self.setting_edit.is_some(),
            (self.session_box.as_ref()).is_some_and(|open| open.code.is_some()),
            self.showing_help && self.help_search.typing,
            self.search.as_ref().is_some_and(|s| s.typing),
            self.filtering,
        ];
        fields.contains(&true)
    }

    /// The question about a newer release takes every key, as the
    /// Widevine one does, and is matched on the letter for the same reason.
    ///
    /// It comes up by itself, maybe between two keys of a quick typist: one
    /// pressed before it could be read was meant for the page, where y
    /// shares and n skips, and answers nothing.
    fn on_release_key(&mut self, code: KeyCode) -> Option<Action> {
        const READ_IN: std::time::Duration = std::time::Duration::from_millis(700);
        if !(self.release_since).is_some_and(|since| since.elapsed() >= READ_IN) {
            return None;
        }
        let typed = match code {
            KeyCode::Char(c) => Some(c),
            _ => None,
        };
        match (typed, code) {
            (Some('y'), _) => {
                self.release = releaseview::Release::Accepted;
                Some(Action::Quit)
            }
            (Some('n'), _) | (_, KeyCode::Esc) => {
                self.release = releaseview::Release::Current;
                None
            }
            _ => None,
        }
    }

    fn on_cdm_key(&mut self, code: KeyCode) -> Option<Action> {
        // Matched on the letter rather than the key, so the help's
        // own scan does not count these among the app's bindings: they
        // are the modal's, and it says them itself.
        let typed = match code {
            KeyCode::Char(c) => Some(c),
            _ => None,
        };
        match (typed, code) {
            (Some('y'), _) => Some(Action::AnswerCdm(true)),
            (Some('n'), _) | (_, KeyCode::Esc) => Some(Action::AnswerCdm(false)),
            (Some('j'), _) | (_, KeyCode::Down) => {
                self.cdm.scroll_by(true);
                None
            }
            (Some('k'), _) | (_, KeyCode::Up) => {
                self.cdm.scroll_by(false);
                None
            }
            _ => None,
        }
    }

    /// The text boxes, each taking the keyboard while text is typed in it.
    fn on_text_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        // The key list's search is text too, and the list is on top.
        if self.showing_help && self.help_search.typing {
            self.on_help_search_key(code);
            return Some(None);
        }
        // The search box takes the keyboard before anything else. Same
        // reason as the filter box below: while text is being typed, "q" is
        // a letter, not a command.
        if self.search.as_ref().is_some_and(|s| s.typing) {
            return Some(self.on_search_box_key(code));
        }
        // While the filter box has the keyboard, printable keys are text.
        // Without this "q" would quit rather than filter.
        if self.filtering {
            return Some(self.on_filter_key(code));
        }
        None
    }

    /// What is drawn over the main pane: the help over the lyrics and the
    /// comments, which takes the keys before them. A key for what a pane or
    /// an open biography hides reaches nothing.
    fn on_pane_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        if self.showing_help {
            return Some(self.on_help_key(code));
        }
        self.on_lyrics_key(code)
            .or_else(|| self.on_comments_key(code))
            .or_else(|| self.is_for_what_is_hidden(code).then_some(None))
    }

    /// Whether `code` would act on what a pane or an open biography hides.
    /// Signed out, the keys are left to the sign-in screen.
    fn is_for_what_is_hidden(&self, code: KeyCode) -> bool {
        if self.session.is_none() || !self.list_is_covered() {
            return false;
        }
        match code {
            // Those of a page are for its artist, whose biography it is.
            KeyCode::Char('F' | '!' | 'b') => self.lyrics.open || self.comments.open,
            // The card it would read is out of sight.
            KeyCode::Char('@') => true,
            KeyCode::Char(
                'A' | 'a' | 'c' | 'w' | 'e' | 'E' | 'R' | 'P' | 'y' | 'Y' | 'd' | 'T',
            ) => self.song_in_pane().is_none(),
            _ => Self::works_the_view(code),
        }
    }

    /// Zen draws a track's words itself, within the view, instead of a
    /// pane over it.
    fn words_within_zen(&self) -> bool {
        self.showing() == Showing::Zen && self.now_playing.track.is_some()
    }

    /// The lyrics pane takes the keys that move it and lets the rest
    /// through: pausing and skipping are still wanted while reading. The
    /// words within Zen take none signed out: the sign-in screen is drawn
    /// over them, and those keys are letters of a password.
    fn on_lyrics_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        let under_sign_in = self.session.is_none() && self.words_within_zen();
        if !self.lyrics.open || under_sign_in {
            return None;
        }
        match code {
            KeyCode::Esc | KeyCode::Char('L') => Some(Some(Action::ToggleLyrics)),
            KeyCode::Char('j') | KeyCode::Down => {
                self.lyrics.scroll_by(true);
                Some(None)
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.lyrics.scroll_by(false);
                Some(None)
            }
            _ => None,
        }
    }

    /// The comments pane takes the keys that move through it and lets
    /// the rest through, as the lyrics pane does.
    fn on_comments_key(&mut self, code: KeyCode) -> Option<Option<Action>> {
        if !self.comments.open {
            return None;
        }
        let down = match code {
            KeyCode::Esc | KeyCode::Char('W') => return Some(Some(Action::ToggleComments)),
            KeyCode::Enter => return Some(self.play_from_comment()),
            KeyCode::Char('l') | KeyCode::Right => {
                return Some(self.comments.unfold().map(Action::ReadComments));
            }
            KeyCode::Char('h') | KeyCode::Left => {
                self.comments.fold();
                return Some(None);
            }
            KeyCode::Char('m') => {
                self.comments.read_more();
                return Some(None);
            }
            // With none picked the key stays what it is under any pane:
            // for nothing, what it would read being out of sight. Signed
            // out it is a letter typed into the sign-in screen.
            KeyCode::Char('@') if self.session.is_some() && self.comments.picked().is_some() => {
                return Some(self.open_account());
            }
            KeyCode::Char('j') | KeyCode::Down => true,
            KeyCode::Char('k') | KeyCode::Up => false,
            _ => return None,
        };
        self.comments.step(down);
        Some(self.comments_wanted())
    }

    /// The song played from the moment the comment or reply picked was
    /// left at, within the bounds the seek keys keep, and its run popped
    /// up.
    fn play_from_comment(&mut self) -> Option<Action> {
        let playing = self.now_playing.track.as_ref().map(|t| &t.id);
        let to = self
            .comments
            .moment(playing)
            .and_then(|at| self.reachable(at))?;
        self.comments.played_from(to, tokio::time::Instant::now());
        Some(Action::PlayFrom(to))
    }

    fn on_help_key(&mut self, code: KeyCode) -> Option<Action> {
        // Too short a terminal cut the end of the list off, with no
        // way to reach it: j and k scroll, `/` searches, anything else
        // closes.
        match code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.help_scroll = self.help_scroll.saturating_add(1);
                return None;
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.help_scroll = self.help_scroll.saturating_sub(1);
                return None;
            }
            KeyCode::Char('/') => {
                self.help_search.typing = true;
                return None;
            }
            _ => {}
        }
        self.showing_help = false;
        self.help_scroll = 0;
        self.help_search = help::Search::default();
        // The modal wrote over cells the image protocols had marked
        // `Skip`, and on the next frame they go back to `Skip` — so
        // nothing is written to undo it and a patch of the help stays
        // on the artwork. Only a full repaint clears that.
        self.repaint = Repaint::Wipe;
        None
    }

    /// While the key list's search has the keyboard, every letter is text:
    /// enter keeps what it found, esc puts the whole list back.
    fn on_help_search_key(&mut self, code: KeyCode) {
        let search = &mut self.help_search;
        match code {
            KeyCode::Char(c) => search.query.push(c),
            KeyCode::Backspace => {
                search.query.pop();
            }
            KeyCode::Enter => search.typing = false,
            KeyCode::Esc => *search = help::Search::default(),
            KeyCode::Down => self.help_scroll = self.help_scroll.saturating_add(1),
            KeyCode::Up => self.help_scroll = self.help_scroll.saturating_sub(1),
            _ => return,
        }
        // A shorter list starts at its top, not where the longer one was.
        if !matches!(code, KeyCode::Down | KeyCode::Up) {
            self.help_scroll = 0;
        }
    }

    /// The login screen's own prompts take every key: what is typed
    /// into them is a password or a cookie, `q` included. Enter, Tab,
    /// Shift-Tab and Esc are the screen's own everywhere, as it names them,
    /// whatever the keymap moved: one that took Enter would leave no way to
    /// sign in.
    fn on_login_key(&mut self, pressed: KeyCode, code: KeyCode) -> Option<Option<Action>> {
        if self.back_tab_key(pressed) {
            return Some(None);
        }
        let taken = match &mut self.login {
            login::LoginState::Password { typed, .. } => Self::password_key(typed, pressed),
            login::LoginState::Text { field, typed } => Self::text_key(*field, typed, pressed),
            login::LoginState::Secret { typed, .. } => Self::secret_key(typed, pressed),
            login::LoginState::Accounts { choices, selected } => {
                let code = match pressed {
                    KeyCode::Enter | KeyCode::Tab | KeyCode::Esc => pressed,
                    _ => code,
                };
                Self::accounts_key(&choices.accounts, selected, code)
            }
            // Nothing to answer while the service works, or waits on
            // the browser: Enter must not start a second sign-in.
            login::LoginState::Busy(_)
            | login::LoginState::Url { .. }
            | login::LoginState::Waiting { .. } => Self::waiting_key(pressed),
            login::LoginState::Idle | login::LoginState::Failed(_) => {
                return self.idle_login_key(pressed)
            }
        };
        Some(taken)
    }

    /// Shift-Tab goes back to the box asked before the one up, on what the
    /// config holds for it: from the password to the user, from the user to
    /// the server. Each is kept as it is typed, so a wrong letter, or a
    /// server that has moved, is not asked about again. Nor is the user once
    /// the server is corrected, so one changed and left without Enter is
    /// kept here. Says whether there was a box to go back to.
    fn back_tab_key(&mut self, pressed: KeyCode) -> bool {
        use login::{Field, LoginState};
        let server = self.config.provider.kind.server();
        let (KeyCode::BackTab, Some(server)) = (pressed, server) else {
            return false;
        };
        let (field, typed) = match &self.login {
            LoginState::Password { username, .. } => (Field::Username(server), username.clone()),
            LoginState::Text {
                field: Field::Username(_),
                typed,
            } => {
                let user = settings::Setting::ServerUser(server);
                settings::set_text(&mut self.config, user, typed);
                let address = self.config.server(server).server.clone();
                (Field::Server(server), address)
            }
            _ => return false,
        };
        self.login = LoginState::Text { field, typed };
        true
    }

    fn waiting_key(code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Esc => Some(Action::CancelLogin),
            // The sign-in under way is abandoned: a service waiting on a
            // browser that will never confirm was a screen with no way
            // out but quitting.
            KeyCode::Tab => Some(Action::NextService),
            _ => None,
        }
    }

    fn password_key(typed: &mut login::Secret, code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Char(c) => typed.0.push(c),
            KeyCode::Backspace => {
                typed.0.pop();
            }
            // Empty too: a Jellyfin account may have no password.
            KeyCode::Enter => return Some(Action::Connect(std::mem::take(typed))),
            KeyCode::Tab => return Some(Action::NextService),
            KeyCode::Esc => return Some(Action::CancelLogin),
            _ => {}
        }
        None
    }

    fn text_key(field: login::Field, typed: &mut String, code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Char(c) => typed.push(c),
            KeyCode::Backspace => {
                typed.pop();
            }
            KeyCode::Enter if !typed.trim().is_empty() || field.quick_connect() => {
                return Some(Action::Typed(field, typed.trim().to_owned()));
            }
            KeyCode::Tab => return Some(Action::NextService),
            KeyCode::Esc => return Some(Action::CancelLogin),
            _ => {}
        }
        None
    }

    fn secret_key(typed: &mut login::Secret, code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Char(c) => typed.0.push(c),
            KeyCode::Backspace => {
                typed.0.pop();
            }
            KeyCode::Enter if !typed.0.trim().is_empty() => {
                return Some(Action::Answer(std::mem::take(typed).0));
            }
            // Nothing pasted: the service's own page, in a window.
            KeyCode::Enter => return Some(Action::OpenSignInWindow),
            // A paste comes in as keys, and a tab inside it as this one: the
            // rest of the cookies would be typed on the next service's screen.
            KeyCode::Tab if typed.0.is_empty() => return Some(Action::NextService),
            KeyCode::Esc => return Some(Action::CancelLogin),
            _ => {}
        }
        None
    }

    fn accounts_key(
        choices: &[music::AccountChoice],
        selected: &mut usize,
        code: KeyCode,
    ) -> Option<Action> {
        match code {
            KeyCode::Char('j') | KeyCode::Down => {
                *selected = (*selected + 1).min(choices.len().saturating_sub(1));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                *selected = selected.saturating_sub(1);
            }
            KeyCode::Enter => {
                return choices.get(*selected).map(|c| Action::Answer(c.id.clone()));
            }
            KeyCode::Tab => return Some(Action::NextService),
            KeyCode::Esc => return Some(Action::CancelLogin),
            _ => {}
        }
        None
    }

    /// Nothing to type into: the keys the screen names are its own, and
    /// every other goes on to the commands.
    fn idle_login_key(&self, pressed: KeyCode) -> Option<Option<Action>> {
        match pressed {
            KeyCode::Char(Self::GUEST_KEY) if self.guest_allowed() => {
                Some(Some(Action::BeginGuest))
            }
            KeyCode::Enter => Some(Some(Action::BeginLogin)),
            KeyCode::Tab => Some(Some(Action::NextService)),
            KeyCode::Char('q') => Some(Some(Action::Quit)),
            _ => None,
        }
    }

    /// The commands, once nothing on screen has taken the key. Grouped by
    /// key rather than by guard: only arms on the same key ever competed,
    /// and each group keeps those in the order they were always tried.
    fn on_command_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Esc | KeyCode::Char('[' | '/') => self.on_back_key(code),
            KeyCode::Char('e' | 'E' | 'c' | 'a' | 'R' | 'w') => self.on_track_key(code),
            KeyCode::Char('h' | 'l') | KeyCode::Left | KeyCode::Right => self.on_sideways_key(code),
            KeyCode::Char(
                'b' | 'O' | 'I' | '*' | 'x' | 'u' | 'F' | '!' | '@' | 't' | '.' | ',',
            )
            | KeyCode::Tab => self.on_view_key(code),
            KeyCode::Char('<') | KeyCode::Char('>') => self.move_track(code == KeyCode::Char('>')),
            KeyCode::Char('q') => Some(Action::Quit),
            _ if self.session.is_some() => self.on_signed_in_key(code),
            _ => None,
        }
    }

    /// Escape, `[` and `/`, each of which means something different by
    /// what is on screen.
    fn on_back_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            // What is picked is let go first, as in Sonora: the way out
            // of a selection is not the way out of its list.
            KeyCode::Esc if self.let_picks_go() => None,
            // Only when the results are what is on screen: an album opened
            // from a result stands on top of them, and escape there closed
            // the search out from under it -- taking away both views at
            // once when the user meant to leave the one they were in.
            KeyCode::Esc if self.on_search() => Some(Action::CloseSearch),
            KeyCode::Char('/') => self.slash_key(),
            // The bio is drawn over the artist's page rather than pushed as
            // a view, so back closes it first. Otherwise it popped the page
            // from under the reader, who landed on whatever the artist had
            // been opened from -- two views away from where they were.
            KeyCode::Esc | KeyCode::Char('[') if self.on_artist() && self.artist.bio_open => {
                self.artist.bio_open = false;
                None
            }
            // Escape steps back one view, the same as `[`: it is the key
            // people reach for to leave where they are, and leaving should
            // mean the same thing whichever of the two is pressed. It never
            // quits — `q` alone does that, since a key that usually means
            // "leave this view" should not sometimes close the app instead.
            //
            // The two arrows, as a browser has them: back through a run of
            // sections as well as of opened views, and forward again, which
            // escape alone cannot do.
            KeyCode::Esc | KeyCode::Char('[') if self.session.is_some() => Some(Action::GoBack),
            _ => None,
        }
    }

    /// `/`: the keyboard back in the search's box, or in the filter box
    /// of the view. Only where that box can be seen: typed into one out of
    /// sight (under the lyrics, over the queue, on a page's cards) the keys
    /// would show nothing, and the list behind would come back filtered by
    /// them. Signed out, the sign-in screen has the keyboard.
    fn slash_key(&mut self) -> Option<Action> {
        if self.list_is_covered() || self.session.is_none() {
            return None;
        }
        if self.on_search() {
            return Some(Action::BeginSearch);
        }
        self.filtering = self.reach_filter_box();
        None
    }

    /// Whether the view showing draws a filter box, the selection taken to
    /// it on a page.
    fn reach_filter_box(&mut self) -> bool {
        match self.showing() {
            Showing::Artist => self.reach_page_tracks(),
            // A view still loading may draw one once it comes, with what was
            // typed meanwhile.
            Showing::Tracks | Showing::Cards | Showing::Loading => true,
            Showing::Section(sidebar::Section::Settings) => false,
            Showing::Section(_) => !self.on_home(),
            // The queue, the history, Zen, a song's page and a page of rows
            // draw none.
            _ => false,
        }
    }

    /// The selection on the page's tracks, the page scrolled back up to them
    /// if it was on the cards under them, where the page's only filter box
    /// is. False on a page with no tracks, which has no box at all.
    fn reach_page_tracks(&mut self) -> bool {
        let tracks = artistview::Section::Tracks;
        let page = self.artist.page.as_ref();
        if !page.is_some_and(|page| artistview::Section::present(page).contains(&tracks)) {
            return false;
        }
        if !self.on_page_tracks() {
            (self.artist.section, self.artist.scroll) = (tracks.index(), 0);
        }
        true
    }

    /// The keys that act on the highlighted track.
    fn on_track_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            // Queue the highlighted track by hand: `e` next, `E` last.
            // Both survive a change of album, which is the whole point of
            // asking for a track by name rather than playing its list.
            KeyCode::Char('e') if self.selected_track().is_some() => Some(Action::QueueTrackNext),
            KeyCode::Char('E') if self.selected_track().is_some() => Some(Action::QueueTrackLast),
            KeyCode::Char('e' | 'E') => self.queue_collection_key(code == KeyCode::Char('e')),
            KeyCode::Char('c') => self.album_key(),
            KeyCode::Char('a') => self.artist_key(),
            KeyCode::Char('w') => self.song_key(),
            KeyCode::Char('R') => self.radio_key(),
            _ => None,
        }
    }

    /// The album and the artist of the highlighted track. A list of
    /// tracks names both and could open neither, so the only way to
    /// an album from your favourites was to search for it.
    ///
    /// `c` for the cover: `a` is the artist and every letter that
    /// says "album" was already spoken for, so this names the thing
    /// on screen rather than a word nobody would guess.
    fn album_key(&self) -> Option<Action> {
        // On an album's card, the album itself: what enter opens there.
        let Some(track) = self.selected_track() else {
            let album = matches!(self.what_enter_opens(), Some(Collection::Album(_)));
            return album.then_some(Action::ActivateSelection);
        };
        if let Some((target, title)) = album_of(&track) {
            return (!self.already_showing(&target, &title)).then_some(Action::OpenTrackAlbum);
        }
        // The row names an album and an artist but carries the id of
        // neither -- a card from the home page, a favourite from before
        // the ids were kept. `R` has the same gap and fills it the same
        // way: fetch the track, which does carry them, then open.
        // Without this the key did nothing, in silence, on the one page
        // most people start from.
        // The same guard as above: the wait is headed by what the row
        // knows, and names the track it looks up.
        let target = Collection::TrackAlbum(track.id.clone());
        (!self.already_showing(&target, &album_heading(&track)))
            .then_some(Action::FetchTrackAlbum(track.id))
    }

    fn artist_key(&self) -> Option<Action> {
        let Some(track) = self.selected_track() else {
            return self.card_artist_key();
        };
        // Which of several is asked once the key is carried out; until
        // then none of them is the one to look for on screen.
        if track.artists.len() > 1 {
            return Some(Action::OpenArtist);
        }
        if let Some((target, name)) = artist_of(&track) {
            return (!self.already_showing(&target, &name)).then_some(Action::OpenArtist);
        }
        let target = Collection::TrackArtist(track.id.clone());
        (!self.already_showing(&target, &first_artist(&track.artist)))
            .then_some(Action::FetchTrackArtist(track.id))
    }

    /// `w` on a track: its own page. Not the page already on screen, which
    /// is told by the song and not by its title, as a title track is named
    /// as the album it is on; and not a radio station's, which has none
    /// and says so, as Sonora says why a control of its own is off.
    fn song_key(&mut self) -> Option<Action> {
        let track = self.selected_track()?;
        if crate::catalogue::Session::is_station(&track.id) {
            self.say("a radio station has no page of its own");
            return None;
        }
        let target = Collection::Song(track.id.clone());
        let open = self.in_sight(self.open.as_ref());
        let shown = open.and_then(|open| open.target.as_ref()) == Some(&target);
        (!shown).then_some(Action::OpenSong)
    }

    /// Enter on a song's page: the song plays, or its album from the
    /// song of it the cursor is on; what its description or a comment
    /// names opens or plays; a credit opens its artist's page where it has
    /// one, someone who liked the song or is its fan the page of their
    /// account, as `@` does, and a playlist that holds it opens; "Show all"
    /// opens the comments, or unfolds what it stands under, and "Show full
    /// album" opens the album.
    fn song_enter_key(&mut self) -> Option<Action> {
        match self.song.on() {
            songview::Item::Song | songview::Item::OnAlbum(_) | songview::Item::Like(_) => {
                Some(Action::ActivateSelection)
            }
            songview::Item::Credit(_) => {
                let linked = self.song.credit()?.artist.is_some();
                linked.then_some(Action::OpenCredit)
            }
            songview::Item::Playlist(_) => Some(Action::OpenHolding),
            songview::Item::Folder => self.song.file().map(Action::ShowInFolder),
            songview::Item::Album => self.album_key(),
            songview::Item::Fold => {
                self.song.fold();
                None
            }
            songview::Item::ReadOn => {
                self.song.read_on();
                None
            }
            songview::Item::Said(_) | songview::Item::Moment(_) => self.said_key(),
            songview::Item::Wave => self.wave_key(),
            songview::Item::Liker(_) | songview::Item::Fan(_) => self.open_account(),
            songview::Item::Comments => {
                // The pane is shut, or it would have taken the key: it
                // opens on this song's comments.
                let song = self.song.page.as_ref()?.track.clone();
                self.comments.choose(song);
                Some(Action::ToggleComments)
            }
        }
    }

    /// Enter on what the description of the page's song names, or on the
    /// moment a comment was left at: the web address opens in the browser,
    /// the moment plays the song from there.
    fn said_key(&self) -> Option<Action> {
        match self.song.pressed()? {
            songwords::Pressed::Link(address) => Some(Action::OpenInBrowser(address)),
            songwords::Pressed::Moment(at) => self.play_song_from(at),
        }
    }

    /// The page's song from `at`, a moment its description or a comment
    /// on it names: on from there where it is the one playing, started there
    /// where not or where it has ended, as Sonora's page plays it.
    fn play_song_from(&self, at: std::time::Duration) -> Option<Action> {
        match self.song_played().filter(|_| !self.unloaded) {
            Some(_) => self.reachable(at).map(Action::ResumeFrom),
            None => {
                let song = &self.song.page.as_ref()?.track;
                Some(Action::StartFrom(short_of_end(song, at)))
            }
        }
    }

    /// What the listener has to do with the page's song, as it stands: a
    /// play or a like made with the page open shows there at once.
    fn song_yours(&self) -> crate::library::Yours {
        let song = self.song.page.as_ref().map(|page| &page.track.id);
        let Some((id, session)) = song.zip(self.session.as_ref()) else {
            return Default::default();
        };
        let held = |p: &&crate::library::Playlist| self.song.holding.contains(&p.uuid);
        let held = self.playlists.iter().filter(held);
        crate::library::Yours {
            plays: self.plays.of(session.slug(), id),
            liked: (self.favourites.tracks.since(id)).and_then(crate::library::Day::of),
            playlists: held.map(|p| (p.uuid.clone(), p.title.clone())).collect(),
        }
    }

    /// How far the page's song has played, where it is the one playing.
    fn song_played(&self) -> Option<std::time::Duration> {
        let song = &self.song.page.as_ref()?.track.id;
        let playing = &self.now_playing.track.as_ref()?.id;
        (playing == song).then(|| self.along())
    }

    /// Enter on the page's waveform: the song from the moment picked.
    fn wave_key(&mut self) -> Option<Action> {
        let at = self.song.picked(self.song_played())?;
        self.song.let_go();
        self.play_song_from(at)
    }

    /// `a` on an album's card: the artist it is credited to, or which of
    /// several, as on a track's row. An album whose artists have no page,
    /// and any other card, has none to open.
    fn card_artist_key(&self) -> Option<Action> {
        let open = match self.selected_card()?.artists.as_slice() {
            [] => false,
            [one] => !self.already_showing(&Collection::Artist(one.id.clone()), &one.name),
            _several => true,
        };
        open.then_some(Action::OpenArtist)
    }

    /// `e` and `E` on an album or a playlist card: all its tracks, which a
    /// card does not carry, so the loop fetches them first. An artist or a
    /// page has no tracks of its own to queue.
    fn queue_collection_key(&mut self, next: bool) -> Option<Action> {
        // Nothing is fetched signed out, and "queueing" would stay up with
        // nothing behind it.
        self.session.as_ref()?;
        let target = self.selected_queueable()?;
        // Held down, the key repeats: one fetch of it on its way is enough.
        let fetching =
            |a: &Asked| a.tracks.is_none() && a.whole.as_ref().is_some_and(|(_, t)| *t == target);
        if self.asked.iter().any(fetching) {
            return None;
        }
        let title = self.selected_card()?.title;
        Some(Action::QueueCollection {
            request: self.next_request(),
            target,
            title,
            next,
        })
    }

    /// `z` in a folder: every playlist inside it, however deep, that the
    /// library lists, to be read and played shuffled, as Sonora's Shuffle
    /// on a folder's page; nothing while the last are still being read.
    fn shuffle_folder_key(&mut self) -> Option<Action> {
        if self.gathering.is_some() {
            return None;
        }
        let folder = *self.folder_path(self.open_folder()?)?.last()?;
        let listed = |id: &&str| self.playlists.iter().any(|p| p.uuid == *id);
        let inside = folder.playlists().into_iter().filter(listed);
        let playlists: Vec<String> = inside.map(str::to_owned).collect();
        let name = folder.name.clone();
        if playlists.is_empty() {
            self.say(format!("nothing in {name} to play"));
            return None;
        }
        let request = self.next_request();
        Some(Action::ShuffleFolder {
            request,
            name,
            playlists,
        })
    }

    /// A write to the folders asked for, and what the service took of it.
    fn on_folder_write(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::EditFolders(edit) => {
                self.folders_writing = true;
                self.say(edit.asking());
            }
            Action::FoldersEdited {
                from,
                changes,
                said,
            } if self.ours(&from) => return self.folders_edited(changes, said),
            // The account left: its write frees none of the next one's.
            Action::FoldersEdited { .. } => {}
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
        None
    }

    /// What the service took of a write to the folders: shown, and the
    /// folder open closed once deleted, as a playlist deleted open is.
    fn folders_edited(
        &mut self,
        changes: Vec<crate::library::outline::Change>,
        said: Option<String>,
    ) -> Option<Action> {
        self.folders_writing = false;
        let gone = changes.iter().find_map(|change| match change {
            crate::library::outline::Change::Dissolve(id) => Some(Collection::Folder(id.clone())),
            _ => None,
        });
        self.mark_filed(&changes);
        changes.into_iter().for_each(|change| self.confirm(change));
        if let Some(said) = said {
            self.say(said);
        }
        self.close_deleted(&gone?)
    }

    /// A playlist filed is one the library lists, and every one it lists
    /// is among the favourites: one made in a folder is marked so at once,
    /// as one made at the top is, over hearts that do not show it yet.
    fn mark_filed(&mut self, changes: &[crate::library::outline::Change]) {
        use crate::library::outline::{Change, Entry};
        for change in changes {
            if let Change::Place {
                entry: Entry::Playlist(uuid),
                ..
            } = change
            {
                self.favourites.playlists.mark(uuid.clone(), true);
            }
        }
    }

    /// The changes to the folders taken and not listed yet, oldest first.
    pub(super) fn unlisted_changes(&self) -> Vec<crate::library::outline::Change> {
        self.unlisted
            .iter()
            .map(|(_, change)| change.clone())
            .collect()
    }

    /// A playlist gone from the library leaves its folder at once, over
    /// the readings that still file it there.
    fn left_library(&mut self, uuid: &str) {
        use crate::library::outline::{parent, Change, Entry};
        if parent(&self.outline, &Entry::Playlist(uuid.to_owned())).is_some() {
            self.confirm(Change::Forget(uuid.to_owned()));
        }
    }

    /// A change the service took, shown at once and kept for the readings
    /// that come before the service lists it.
    fn confirm(&mut self, change: crate::library::outline::Change) {
        let until = std::time::Instant::now() + SETTLING;
        self.keep_lit(|app| {
            crate::library::outline::apply(&mut app.outline, &change);
            app.unlisted.push((until, change));
        });
    }

    /// A reading of the folders, with the changes taken that it does not
    /// show yet played over it. Those it shows are let go, and so is one
    /// still unlisted after a while: the service has its own say by then.
    fn outline_read(&mut self, mut outline: Vec<crate::library::Filed>) {
        let now = std::time::Instant::now();
        self.keep_lit(|app| {
            app.unlisted.retain(|(until, _)| *until > now);
            let shown = crate::library::outline::settle(&mut outline, &app.unlisted_changes());
            app.unlisted.drain(..shown);
            app.outline = outline;
        });
    }

    /// The folder the folder keys act on: the folder card lit, or the
    /// folder on screen where it shows none.
    fn folder_in_hand(&self) -> Option<&crate::library::Folder> {
        let id = match self.selected_collection() {
            Some(Collection::Folder(id)) => id,
            Some(_) => return None,
            None => self.in_sight(self.open_folder())?.to_owned(),
        };
        self.folder_path(&id)?.last().copied()
    }

    /// `f`: which folder the folder or the playlist in hand goes in.
    fn move_key(&mut self) -> Option<Action> {
        use crate::library::outline::{self, Entry};
        let (entry, title) = match (self.folder_in_hand(), self.playlist_in_hand()) {
            (Some(folder), _) => (Entry::Folder(folder.id.clone()), folder.name.clone()),
            (None, Some(p)) => (Entry::Playlist(p.uuid.clone()), p.title.clone()),
            (None, None) => return None,
        };
        if !self.folders_editable() {
            return None;
        }
        if !self.session.as_ref().is_some_and(|s| s.files(&entry)) {
            self.say("this playlist cannot go in a folder");
            return None;
        }
        let folders = outline::destinations(&self.outline, &entry);
        let current = outline::parent(&self.outline, &entry).map(String::from);
        let pick = folderpick::Pick::new(entry, title, folders, current);
        self.prompt = Some(playlistedit::Prompt::Folder(folderedit::Ask::Move(pick)));
        None
    }

    /// Whether the folders can take a write now, saying why not.
    fn folders_editable(&mut self) -> bool {
        let edits = self.session.as_ref().is_some_and(|s| s.edits_folders());
        match (edits, self.folders_writing) {
            (false, _) => self.say(crate::catalogue::NO_FOLDER_EDITS),
            (true, true) => self.say("another change to the folders is still running"),
            (true, false) => return true,
        }
        false
    }

    /// The write a prompt decided, unless it changes nothing. What goes in
    /// the folder open goes at the top once that folder is gone from the
    /// library, as the prompt may have outlived it.
    fn ask_folders(&self, edit: folderedit::FolderEdit) -> Option<Action> {
        use folderedit::FolderEdit;
        let gone = |id: &String| self.folder_path(id).is_none();
        let edit = match edit {
            FolderEdit::NewPlaylist { name, folder, .. } if gone(&folder) => {
                let then_add = None;
                return Some(Action::Edit(playlistedit::Edit::Create { name, then_add }));
            }
            FolderEdit::Create {
                name,
                parent: Some(parent),
                filing,
            } if gone(&parent) => FolderEdit::Create {
                name,
                parent: None,
                filing,
            },
            edit => edit,
        };
        let unchanged = match &edit {
            folderedit::FolderEdit::Rename { id, name } => {
                let folder = self.folder_path(id).and_then(|path| path.last().copied());
                folder.is_some_and(|folder| folder.name == *name)
            }
            _ => false,
        };
        (!unchanged).then_some(Action::EditFolders(edit))
    }

    /// `z` in a folder, and the tracks its playlists gave.
    fn on_folder_shuffle(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::ShuffleFolder { request, name, .. } => {
                self.gathering = Some(request);
                self.say(format!("reading the playlists in {name}…"));
                None
            }
            Action::FolderGathered {
                request,
                name,
                tracks,
            } => self.on_folder_gathered(request, name, tracks),
            other => unreachable!("{other:?} is routed elsewhere by update"),
        }
    }

    /// The listener's own start wins over a folder still being read, which
    /// is waited for no longer.
    fn give_up_folder(&mut self) {
        self.gathering = None;
        self.end_wait("reading the playlists in");
    }

    /// The tracks of the folder `z` asked for, played in an order of their
    /// own as a new list, unless the listener started something since.
    /// Shuffled here rather than by the queue's shuffle, which keeps the
    /// track playing first: nothing of the folder plays yet.
    fn on_folder_gathered(
        &mut self,
        request: RequestId,
        name: String,
        tracks: Result<Vec<crate::domain::Track>, String>,
    ) -> Option<Action> {
        if self.gathering != Some(request) {
            return None;
        }
        self.gathering = None;
        let tracks = match tracks {
            Ok(tracks) => tracks,
            Err(why) => {
                let why = music::redact(&why);
                self.say(format!("{name} could not be read: {why}"));
                return None;
            }
        };
        if tracks.is_empty() {
            self.say(format!("nothing in {name} to play"));
            return None;
        }
        // What the service will not stream is left out, as a station's is:
        // a shuffle landing on one would play nothing.
        let tracks: Vec<_> = tracks.into_iter().filter(|t| !t.unavailable).collect();
        if tracks.is_empty() {
            self.say(format!(
                "none of the songs in {name} are available to stream"
            ));
            return None;
        }
        self.say(format!("{name}, shuffled"));
        let rng = &mut crate::playback::clock_rng();
        let lit = self.queue.uid_at(self.queue_list.selected);
        self.queue.start_shuffled(tracks, rng);
        // Whatever the shuffle put first, the list opens on what may play.
        let plays = self.move_to_playable(true, |_| true);
        self.follow_queue_cursor(lit, self.queue.position());
        plays.then_some(Action::PlayQueued)
    }

    /// The album or playlist card selected, which has tracks of its own; an
    /// artist or a page has none.
    fn selected_queueable(&self) -> Option<Queueable> {
        match self.selected_collection()? {
            Collection::Album(id) => Some(Queueable::Album(id)),
            Collection::Playlist(uuid) => Some(Queueable::Playlist(uuid)),
            _ => None,
        }
    }

    /// What `P` adds to a playlist, under the title its pick list names:
    /// the tracks picked, else the selected track, else all the tracks of
    /// the card selected, as `e` takes them.
    fn what_p_adds(&mut self) -> Option<(playlistedit::Addable, String)> {
        if let Some(picked) = self.picked_to_add() {
            return Some(picked);
        }
        if let Some(track) = self.selected_track() {
            return Some((playlistedit::Addable::Track(track.id), track.title));
        }
        let target = self.selected_queueable()?;
        Some((
            playlistedit::Addable::Tracks(target),
            self.selected_card()?.title,
        ))
    }

    /// The tracks picked in the list on screen, as `P` adds them: each
    /// once, as Sonora leaves out the repeats of a selection, and none
    /// that the service gives no id -- a local file in a Spotify
    /// playlist -- which would fail the call it went in with.
    fn picked_to_add(&mut self) -> Option<(playlistedit::Addable, String)> {
        let (picked, listed) = self.picked();
        let mut seen = std::collections::HashSet::new();
        let ids: Vec<crate::domain::TrackId> = (picked.iter())
            .filter_map(|row| Some(&listed.get(*row)?.id))
            .filter(|id| !id.0.is_empty() && seen.insert(*id))
            .cloned()
            .collect();
        let title = match ids.len() {
            0 => return None,
            1 => "1 track".to_owned(),
            several => format!("{several} tracks"),
        };
        Some((playlistedit::Addable::Picked(ids), title))
    }

    /// The link `y` asks for, or `Y` for one that opens on any service:
    /// the selected track's, else the card's.
    fn share_key(&mut self, anywhere: bool) -> Option<Action> {
        use crate::domain::Target;
        let (mut target, title, artist) = match self.selected_track() {
            Some(track) => {
                let (title, artist) = (track.title.clone(), track.artist.clone());
                (Target::Track(Box::new(track)), title, artist)
            }
            None => {
                let card = self.selected_card()?;
                let first = card.artists.into_iter().next();
                let artist = first.map_or(card.subtitle, |artist| artist.name);
                (card.target?, card.title, artist)
            }
        };
        let station = |t: &crate::domain::Track| crate::catalogue::Session::is_station(&t.id);
        if matches!(&target, Target::Track(t) if station(t)) {
            self.say("a radio station has no link to share");
            return None;
        }
        if anywhere {
            // The history outlives a switch of service, and its songs' ids
            // name nothing, or another song, on the one signed in to now.
            if let (true, Target::Track(track)) = (self.on_history(), &mut target) {
                track.id.0.clear();
            }
            self.say(format!("asking sono.rs for a link to {title}…"));
        }
        let request = self.next_request();
        self.share_asked = request;
        Some(Action::Share {
            target,
            title,
            anywhere: anywhere.then_some(artist),
            request,
        })
    }

    /// The link put on the clipboard and shown, for a terminal that does
    /// not pass the clipboard on, which nothing here can tell; or why
    /// there is none.
    fn on_shared(&mut self, link: Result<(String, String), String>) {
        match link {
            Ok((title, link)) => {
                self.say(format!("link to {title} sent to the clipboard: {link}"));
                self.clipboard = Some(link);
            }
            Err(why) => self.say(why),
        }
    }

    /// The radio of what is under the selection: an album, a playlist or
    /// an artist's card, as `e` and `F` take it, else the selected track,
    /// or whatever is playing. `R` reaches this from anywhere, which is
    /// where the user is when the thought occurs. A service with no
    /// radio says so on the status line: all the key could open there is
    /// a page saying it.
    fn radio_key(&mut self) -> Option<Action> {
        // Signed out, there is no service to say it of.
        if !self.session.as_ref()?.has_radio() {
            self.say(crate::catalogue::NO_RADIO);
            return None;
        }
        if self.selected_collection_radio().is_some() {
            return Some(Action::PlayCollectionRadio);
        }
        let seed = self.track_radio()?;
        // Already in that radio: nothing to open.
        (!self.radio_is_open(&seed)).then_some(Action::PlayTrackRadio)
    }

    fn on_sideways_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            // Within an artist's page, which is drawn over everything else.
            KeyCode::Char('l') | KeyCode::Right if self.on_artist() => Some(Action::ArtistRight),
            KeyCode::Char('h') | KeyCode::Left if self.on_artist() => Some(Action::ArtistLeft),
            // Along the song, on its page's waveform.
            _ if self.showing() == Showing::Song => {
                let on = matches!(code, KeyCode::Char('l') | KeyCode::Right);
                self.song.pick(on, self.song_played());
                None
            }
            // h and l move within the search results. They used to fall
            // straight through to the carousel, which in a search grid moved
            // a row of the home page nothing was drawing.
            KeyCode::Char('l') | KeyCode::Right if self.on_search() => Some(Action::SearchRight),
            KeyCode::Char('h') | KeyCode::Left if self.on_search() => Some(Action::SearchLeft),
            KeyCode::Char('l') | KeyCode::Right if self.session.is_some() => {
                Some(Action::CarouselNext)
            }
            // Left, everywhere. It used to back out of an opened album --
            // the one place `h` meant something other than a direction --
            // which put the user back on the page they came from whenever
            // they reached for the left-hand end of a row. Escape and `[`
            // are what close a view; in a track list, where there is
            // nothing to the left, this simply does nothing.
            KeyCode::Char('h') | KeyCode::Left if self.session.is_some() => {
                Some(Action::CarouselPrevious)
            }
            _ => None,
        }
    }

    /// `u` on a section of the sidebar: what it shows is read again, as a
    /// browser reloads a page, for what the service recommends by now, what
    /// came out since, or what was saved on another device. An app left
    /// open all day would show what was read at sign-in otherwise. What was
    /// read before stays up until the answer is in.
    fn refresh_key(&mut self) -> Option<Action> {
        use sidebar::Section::{
            Albums, Explore, Music, Picks, Playlists, Profiles, Releases, Settings,
        };
        // Signed out, the loop has nothing to read it with; and what the
        // lyrics or the comments hide is not read again unseen.
        if self.session.is_none() || self.list_is_covered() {
            return None;
        }
        let Showing::Section(section) = self.showing() else {
            return None;
        };
        let reload = match (section, self.readings.get(&section)) {
            // A home the service leaves empty is drawn from the collection,
            // so the collection is read again, and the service's page with
            // it, in case it has rows now.
            (Music, _) if self.home_from_collection => Action::LoadFavourites,
            (Music | Explore | Picks, _) => self.ask(section),
            (Releases, _) => self.read_all_releases()?,
            // A list on its way is not asked for twice.
            (Settings, _) | (_, Some(Reading::Asked)) => return None,
            // Their hearts and their pins are listed apart from them. The
            // songs come with their hearts.
            (Playlists | Albums | Profiles, _) => {
                self.readings.insert(section, Reading::Asked);
                Action::Refresh(section)
            }
            _ => self.ask(section),
        };
        self.say(format!("refreshing {}…", page_name(section)));
        Some(reload)
    }

    /// The keys only some views have a use for.
    fn on_view_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            // Only on an artist's page, where there is a blurb to open.
            KeyCode::Char('b') if self.on_artist() => self.bio_key(),
            // Order a track list by the next column, or the other way round.
            // On top of the filter: it orders what the filter kept.
            KeyCode::Char('O') | KeyCode::Char('I') => self.sort_key(code == KeyCode::Char('I')),
            KeyCode::Char('*') => self.favourites_only_key(),
            KeyCode::Char('x') => self.remove_key(),
            KeyCode::Char('u') => self.undo_key(),
            // The collections' own `A`: the artist, album, playlist or mix
            // under the cursor. Not `A` itself: on an artist's page that
            // key still means the top track selected.
            KeyCode::Char('F') | KeyCode::Char('!') => self.on_favourable_key(code),
            KeyCode::Char('@') => self.open_account(),
            // Tab keeps working in search too, since it is what the web
            // client's own tab strip responds to.
            KeyCode::Char('t') | KeyCode::Tab if self.on_search() => Some(Action::NextSearchTab),
            // Along the track, in steps the ear can place. Only with a track
            // up: a seek with nothing playing has nowhere to go.
            KeyCode::Char('.') | KeyCode::Char(',') if self.now_playing.track.is_some() => {
                Some(seek_by(code == KeyCode::Char('.')))
            }
            _ => None,
        }
    }

    /// Keep the list on screen to its favourites, or show all of it
    /// again. The cursor stays on its track, or within the rows left
    /// where that one goes. Where every track of the list is a favourite
    /// already, whatever `/` shows of them, the key turns nothing on and
    /// says so, as Sonora leaves the filter out of its menu: on, it would
    /// say the list is kept to them and drop none.
    fn favourites_only_key(&mut self) -> Option<Action> {
        use sidebar::Section::{Albums, Playlists, Profiles};
        if let Showing::Section(section @ (Playlists | Albums | Profiles)) = self.showing() {
            self.sieve(section);
            return None;
        }
        if !self.sieves_favourites() {
            return None;
        }
        let hearts = &self.favourites.tracks;
        let (tracks, on) = match self.artist.page.as_ref() {
            Some(page) => (&page.top_tracks, self.artist.tracks.favourites_only),
            None => (&self.tracks, self.tracklist.favourites_only),
        };
        if !on && tracks.iter().all(|t| hearts.contains(&t.id)) {
            // Of a list still to be read there is nothing to say.
            if !tracks.is_empty() {
                self.say("every track here is a favourite already");
            }
            return None;
        }
        match self.artist.page.as_ref() {
            Some(page) => {
                let (list, hearts) = (&mut self.artist.tracks, &self.favourites.tracks);
                let lit = lit_in(&page.top_tracks, list, hearts);
                list.favourites_only = !list.favourites_only;
                follow(&page.top_tracks, list, lit, hearts);
                self.settle_page_list();
            }
            None => {
                let lit = self.lit();
                self.tracklist.favourites_only = !self.tracklist.favourites_only;
                self.find_again(lit);
            }
        }
        None
    }

    /// Playlists kept to those the service fills from rules, Albums and
    /// Profiles to the favourites where the library lists more than those,
    /// or all of them again. With no playlist to keep, or no album or artist
    /// to drop, the key turns nothing on, as Sonora leaves the filter out of
    /// its menu.
    fn sieve(&mut self, section: sidebar::Section) {
        let Some(session) = &self.session else {
            return;
        };
        let (albums, artists) = (&self.favourites.albums, &self.favourites.artists);
        let (empty, offered, otherwise) = match section {
            sidebar::Section::Playlists => (
                self.playlists.is_empty(),
                self.playlists.iter().any(|p| p.smart),
                "no playlist here is filled from rules",
            ),
            _ if !session.whole() => return,
            sidebar::Section::Albums => (
                self.albums.is_empty(),
                self.albums.iter().any(|a| !albums.contains(&a.id)),
                "every album here is a favourite already",
            ),
            _ => (
                self.artists.is_empty(),
                self.artists.iter().any(|a| !artists.contains(&a.id)),
                "every artist here is a favourite already",
            ),
        };
        if self.sieved.contains(&section) {
            self.keep_lit(|app| app.sieved.remove(&section));
        } else if offered {
            self.keep_lit(|app| app.sieved.insert(section));
        } else if !empty {
            self.say(otherwise);
        }
    }

    /// Whether the list on screen is one Sonora offers "Favorites only"
    /// on: an album's, a playlist's, every song of an artist, or Tracks
    /// where they are every song of the library. Where they are its
    /// favourites, the filter would drop none.
    fn sieves_favourites(&self) -> bool {
        match self.showing() {
            Showing::Artist => {
                let page = self.artist.page.as_ref();
                let album = page.is_some_and(|p| p.kind == crate::library::PageKind::Album);
                album && self.on_page_tracks()
            }
            Showing::Tracks => {
                let target = self.open.as_ref().and_then(|o| o.target.as_ref());
                use Collection::{ArtistTracks, Playlist};
                matches!(target, Some(Playlist(_) | ArtistTracks(_)))
            }
            Showing::Section(sidebar::Section::Tracks) => {
                self.session.as_ref().is_some_and(|s| s.whole())
            }
            _ => false,
        }
    }

    /// Make `change` to the favourite tracks. A list kept to them gains or
    /// loses a row for each, above its cursor as well as under it: the
    /// cursor of every list stays on its track, or on the next one left
    /// where that one goes, and the window of those on screen over it.
    fn change_hearts(&mut self, change: impl FnOnce(&mut Hearts<crate::domain::TrackId>)) {
        let before = self.favourites.tracks.clone();
        change(&mut self.favourites.tracks);
        let hearts = &self.favourites.tracks;
        stay(&self.tracks, &mut self.tracklist, &before, hearts);
        let (len, rows) = (self.list_len(), self.list_visible());
        settle(&mut self.tracklist, len, rows);
        let lists = &mut |held: HeldList<'_>| {
            stay(held.tracks, held.cursor, &before, held.hearts);
            // Off screen, its size is not known: the cursor's row at least.
            held.cursor.offset = held.cursor.offset.min(held.cursor.selected);
        };
        self.each_held(lists, &mut |_| {});
        // The Tracks section's own is found again by its track as the view
        // over it is left, or by its number where that one is gone.
        let own = self.section_tracks.as_ref().unwrap_or(&self.tracks);
        for level in self.back.iter_mut().chain(&mut self.forward) {
            if matches!(level.tracks, LevelTracks::Section(_)) {
                stay(own, &mut level.tracklist, &before, &self.favourites.tracks);
            }
        }
        // Any other has lost no row and moved none, and its window is the
        // page's to move: scrolled off the page, it has no row.
        if self.artist.tracks.follows_hearts() {
            self.settle_page_list();
        }
    }

    /// `b` opens what the service wrote about the artist or the album,
    /// and closes it. Where it wrote nothing the key says so: an opened
    /// nothing took the next Esc for itself.
    fn bio_key(&mut self) -> Option<Action> {
        let written = |page: &crate::library::ArtistPage| page.bio.is_some();
        if !self.artist.page.as_ref().is_some_and(written) {
            self.say("the service wrote nothing about this one");
            return None;
        }
        self.artist.bio_open = !self.artist.bio_open;
        // From the top each time it opens, as a page would.
        self.artist.bio_scroll = 0;
        None
    }

    fn sort_key(&mut self, reverse: bool) -> Option<Action> {
        if let Showing::Section(section) = self.showing() {
            if let Some(list) = card_list(section) {
                self.sort_section(section, list, reverse);
                return None;
            }
        }
        // Read before the search can hide what it is over: a sort of the
        // results is theirs alone, as in Sonora.
        let kept_as = match self.showing() {
            Showing::Artist => self.page_kept_as(),
            Showing::Search(_) => None,
            _ => self.list_kept_as(),
        };
        let list = self.sort_target()?;
        let columns = list.sortable();
        match reverse {
            // Turned round, a random order is another as random.
            true if list.sort == Some(tracklist::Column::Random) => list.deal_again(),
            true => list.reverse_sort(),
            // None is drawn, as under a filter that finds nothing: there is
            // no next one, and the sort it is in is not to be forgotten.
            false if columns.is_empty() => return None,
            false => list.next_sort(&columns),
        }
        let sorting = list.sorting();
        if let Some(key) = kept_as {
            self.state.keep_sort(key, sorting);
            self.save_state();
        }
        None
    }

    /// O and I on Albums, Profiles and Playlists: as on a track list, the
    /// next column, back to the service's order after the last, or the other
    /// way round; from that order I goes by the name, Z to A.
    fn sort_section(&mut self, section: sidebar::Section, list: CardList, reverse: bool) {
        let columns = self.card_columns(section);
        // The cards of a session that ended stay, under the sign-in screen.
        if columns.is_empty() || self.session.is_none() {
            return;
        }
        let sorting = self.section_sort(section);
        let next = match (reverse, sorting) {
            (true, Some(s)) if s.column == CardColumn::Random => {
                self.dealt = Default::default();
                sorting
            }
            (true, Some(s)) => Some(Sorting::new(s.column, !s.reversed())),
            (true, None) => Some(Sorting::new(CardColumn::Name, true)),
            (false, _) => {
                let at = sorting.and_then(|s| columns.iter().position(|c| *c == s.column));
                let next = columns.get(at.map_or(0, |at| at + 1));
                next.map(|column| Sorting::new(*column, sorting.is_some_and(|s| s.reversed())))
            }
        };
        self.state.keep_cards_sort(list, next);
        self.save_state();
    }

    /// The list the main track list's sort is kept for, Sonora's: each
    /// playlist its own, Tracks its own, and one for every artist's list
    /// of all their songs. None for one Sonora keeps none for, a station.
    /// An album is a page.
    fn list_kept_as(&self) -> Option<SortKey> {
        let Some(open) = self.open.as_ref() else {
            return (self.sidebar.section() == sidebar::Section::Tracks).then_some(SortKey::Songs);
        };
        match open.target.as_ref()? {
            Collection::Playlist(id) => Some(SortKey::Playlist(id.clone())),
            Collection::ArtistTracks(_) => Some(SortKey::ArtistSongs),
            _ => None,
        }
    }

    /// The list the sort of the page up is kept for, Sonora's: one for
    /// every album, another for every artist.
    fn page_kept_as(&self) -> Option<SortKey> {
        Some(match self.artist.page.as_ref()?.kind {
            crate::library::PageKind::Album => SortKey::Album,
            crate::library::PageKind::Artist => SortKey::Artist,
        })
    }

    /// Put the lists in the sort kept for them. After every action, so a
    /// list is in the sort it was left in however it was reached: opened,
    /// gone back to, its section entered, its page landed after the view
    /// was up, the pane grown wide enough for its column. O and I keep
    /// each sort as they make it, so a list already showing is left as it
    /// is.
    fn recall_sort(&mut self) {
        // Taken up late, once the hearts are read, it leaves a cursor that
        // was moved meanwhile on its track.
        let moved = |list: &tracklist::TrackListState| !list.recalled && list.selected > 0;
        if let Some(key) = self.list_kept_as() {
            let lit = moved(&self.tracklist).then(|| self.lit()).flatten();
            self.tracklist.recall(self.state.sort_of(&key));
            if lit.is_some() {
                self.find_again(lit);
            }
        }
        if let (Some(key), Some(page)) = (self.page_kept_as(), self.artist.page.as_ref()) {
            let (list, hearts) = (&mut self.artist.tracks, &self.favourites.tracks);
            let lit = match moved(list) {
                true => lit_in(&page.top_tracks, list, hearts),
                false => None,
            };
            list.recall(self.state.sort_of(&key));
            if lit.is_some() {
                follow(&page.top_tracks, list, lit, hearts);
                self.settle_page_list();
            }
        }
    }

    /// `<` and `>` move the highlighted track, or those picked, up or
    /// down a playlist that takes tracks, on a service that keeps the
    /// order, and in the queue. The list moves at once; the service is
    /// told the new order when it has answered the last, so moves in a row
    /// are not refused for crossing each other.
    fn move_track(&mut self, later: bool) -> Option<Action> {
        // As an action: what plays next may be another track now, and
        // it is lined up once `update` has run.
        if self.showing() == Showing::Queue {
            return Some(Action::MoveQueued { later });
        }
        let uuid = self.open_playlist_to_change()?;
        if let Some(why) = self.cannot_reorder() {
            self.say(why);
            return None;
        }
        if self.still_taking_out(&uuid) {
            return None;
        }
        let (rows, picked) = self.rows_to_move();
        let confirmed = track_ids(&self.tracks);
        let landed = music::order::move_items(&mut self.tracks, &rows, a_step(&rows, later)?)?;
        let reorder = self.reorders.entry(uuid.clone()).or_insert(Reorder {
            confirmed,
            ..Reorder::default()
        });
        reorder.latest = track_ids(&self.tracks);
        let landed = landed..landed + rows.len();
        self.follow_the_move(landed.clone(), later, picked.then(|| landed.collect()));
        self.send_order(&uuid)
    }

    /// `<` and `>` in the queue, among what is still to come: what plays
    /// and what was played stay where they are, picked or not.
    fn move_queued(&mut self, later: bool) -> Option<Action> {
        let (rows, picked) = self.rows_to_move();
        let playing = self.queue.position();
        let (stay, rows): (Vec<usize>, Vec<usize>) = rows.iter().partition(|row| **row <= playing);
        if rows.is_empty() {
            self.say("only what is still to come moves");
            return None;
        }
        let landed = self.queue.move_rows(&rows, a_step(&rows, later)?)?;
        let landed = landed..landed + rows.len();
        let picks = picked.then(|| stay.into_iter().chain(landed.clone()).collect());
        self.follow_the_move(landed, later, picks);
        None
    }

    /// The rows `<` and `>` move in the list on screen, and whether they
    /// are those picked rather than the highlighted one.
    fn rows_to_move(&mut self) -> (Vec<usize>, bool) {
        let (picked, _) = self.picked();
        let cursor = self.pick_target().map(|list| list.selected);
        match picked.is_empty() {
            true => (cursor.into_iter().collect(), false),
            false => (picked, true),
        }
    }

    /// The cursor on the rows that moved to `landed`, on the one ahead
    /// the way they went, and `picks` picked where the move was of picked
    /// rows: a copy of a song that passed another is not the copy it was.
    fn follow_the_move(
        &mut self,
        landed: std::ops::Range<usize>,
        later: bool,
        picks: Option<Vec<usize>>,
    ) {
        let listed = self.listed_tracks();
        let visible = match self.showing() {
            Showing::Queue => self.over_list_visible(),
            _ => self.list_visible(),
        };
        let Some(list) = self.pick_target() else {
            return;
        };
        list.selected = match later {
            true => landed.end.saturating_sub(1),
            false => landed.start,
        };
        if let Some(picks) = picks {
            list.pick(&listed, picks);
        }
        list.scroll_into_view(visible);
    }

    /// Whether what `x` took out of `uuid` is not out of the service's
    /// own list yet, saying so. A move is made from the order the service
    /// has, which holds those rows until then. Saying so takes the word of
    /// rows held back off the status line, so they go at the next tick.
    fn still_taking_out(&mut self, uuid: &str) -> bool {
        let busy = self.removing.contains_key(uuid);
        if busy {
            self.say("still taking the last track out…");
        }
        busy
    }

    /// Why the open playlist cannot be put in a new order now.
    fn cannot_reorder(&self) -> Option<String> {
        if !self.session.as_ref().is_some_and(|s| s.can_reorder()) {
            return Some("this service keeps playlists in its own order".into());
        }
        let list = &self.tracklist;
        if list.favourites_only {
            let every = "a track moves with every track showing: {*} shows them all again";
            return Some(self.keymap.fill(every));
        }
        let sorted = list.sort.is_some() || !list.filter.is_empty();
        let own = "a track moves in the playlist's own order: clear the sort and the filter";
        sorted.then(|| own.into())
    }

    /// The order last made on `uuid`, when the service has not got it and
    /// nothing is on its way to it. Once the service has the order, the
    /// playlist is forgotten here, so the next move starts from the tracks
    /// shown then.
    fn send_order(&mut self, uuid: &str) -> Option<Action> {
        let reorder = self.reorders.get_mut(uuid)?;
        if reorder.sending {
            return None;
        }
        if reorder.latest == reorder.confirmed {
            self.reorders.remove(uuid);
            return None;
        }
        reorder.sending = true;
        Some(Action::ReorderPlaylist {
            uuid: uuid.to_owned(),
            seen: reorder.confirmed.clone(),
            wanted: reorder.latest.clone(),
        })
    }

    /// The service's answer. Taken, a move made meanwhile goes next, the
    /// playlist open or not. Refused, the playlist is read again: the
    /// service's own order is the one to move from.
    fn on_playlist_reordered(
        &mut self,
        uuid: &str,
        wanted: Vec<String>,
        refused: Option<String>,
    ) -> Option<Action> {
        let Some(why) = refused else {
            let reorder = self.reorders.get_mut(uuid)?;
            reorder.sending = false;
            reorder.confirmed = wanted;
            return self.send_order(uuid);
        };
        self.reorders.remove(uuid);
        self.say(format!("the playlist was not reordered: {why}"));
        self.read_playlist_again(uuid);
        None
    }

    /// `x` takes the last folder off the list in Settings, forgets Last.fm
    /// on its account row, which nothing else un-names when it was linked
    /// with no key, its share of the favourites with it, as the next
    /// account may be someone else's, and takes the highlighted track out of a playlist that
    /// takes tracks.
    fn remove_key(&mut self) -> Option<Action> {
        if self.on_settings() && self.settings.current() == settings::Setting::LastfmLink {
            self.config.scrobble.lastfm.take()?;
            self.config.scrobble.keep_favourites_from("lastfm");
            self.save_config();
            return Some(Action::SettingChanged(settings::Setting::LastfmLink));
        }
        if self.on_settings() && self.settings.current() == settings::Setting::LocalFolders {
            settings::remove_last_folder(&mut self.config)?;
            self.save_config();
            return Some(Action::SettingChanged(settings::Setting::LocalFolders));
        }
        let uuid = self.open_playlist_to_change()?;
        // One the service is taking out is read again once it has: the
        // rows taken out meanwhile would come back with that list.
        if !self.removing.get(&uuid).is_none_or(Removal::held) {
            self.still_taking_out(&uuid);
            return None;
        }
        let mut tracks = self.picked_or_selected();
        // A local file in a Spotify playlist: every such row has the same
        // empty id, which names none of them to the service.
        let nameless = tracks.len();
        tracks.retain(|track| !track.id.0.is_empty());
        match tracks.is_empty() {
            true if nameless > 0 => {
                self.say("the service gives this track no id to take it out by");
            }
            true => {}
            false => self.hold_back(uuid, &tracks),
        }
        None
    }

    /// The keys that mean the same wherever the user is, once signed in.
    fn on_signed_in_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            // "s" puts the keyboard back in the box, whether search is open
            // or not: with the box already up it did nothing at all, so
            // there was no way back to the query except closing search and
            // starting over.
            KeyCode::Char('s') => Some(Action::BeginSearch),
            // Shift-/ on most layouts, so this is the one key to remember.
            KeyCode::Char('?') => {
                self.showing_help = true;
                None
            }
            KeyCode::Char('L') => Some(Action::ToggleLyrics),
            KeyCode::Char('W') => Some(Action::ToggleComments),
            KeyCode::Char('v') if self.pick_target().is_some() => self.pick_key(),
            // Covers or a line each, kept for next time.
            KeyCode::Char('v')
                if matches!(
                    self.showing(),
                    Showing::Section(sidebar::Section::Playlists | sidebar::Section::Albums)
                ) =>
            {
                self.state.cards = self.state.cards.toggled();
                self.save_state();
                // The covers the grid drew are images, which the list's
                // text does not write over.
                self.repaint = Repaint::Wipe;
                None
            }
            // What is playing next, and where each of it came from. Capital,
            // because `q` quits and the two would be a bad pair to confuse.
            KeyCode::Char('Q') => self.open_queue(),
            // The sidebar put away or brought back, kept for next time.
            KeyCode::Char('B') => {
                self.state.sidebar_hidden = !self.state.sidebar_hidden;
                self.save_state();
                // Its columns hold what was drawn there, and the image
                // protocols will not overwrite them.
                self.repaint = Repaint::Wipe;
                None
            }
            // The playing track alone, the rest of the app out of sight.
            KeyCode::Char('Z') => {
                self.push_level();
                self.open = None;
                self.list = Some(List::Zen);
                // The sidebar's columns hold whatever was drawn there, and
                // the image protocols will not overwrite them.
                self.repaint = Repaint::Wipe;
                None
            }
            // What has been played. Beside `Q` on the keyboard, and the
            // other half of the same question.
            KeyCode::Char('H') => self.open_history(),
            // The nav by number, as drawn beside each entry: Music first
            // and Settings last, seven to nine of them as Radio and New
            // releases are listed, and reaching the far end with J took six
            // presses.
            KeyCode::Char(c @ '1'..='9') => {
                let at = c as usize - '1' as usize;
                let shown = self.sidebar.shown();
                shown.get(at).copied().map(Action::GoToSection)
            }
            KeyCode::Char(']') => Some(Action::GoForward),
            // j and k always drive the content. The sidebar has J and K to
            // itself, so moving through a list never depends on remembering
            // which pane last took focus.
            KeyCode::Char('j') | KeyCode::Down => Some(if self.on_home() {
                Action::RowNext
            } else {
                Action::TrackNext
            }),
            KeyCode::Char('k') | KeyCode::Up => Some(if self.on_home() {
                Action::RowPrevious
            } else {
                Action::TrackPrevious
            }),
            // Favouriting the highlighted track, both ways: pressing it on
            // one that is already a favourite takes it out again.
            // Playlist edits. Each opens its question; `x` asks none.
            KeyCode::Char('P') => {
                if let Some((what, title)) = self.what_p_adds() {
                    self.prompt = Some(playlistedit::Prompt::add_to(what, title));
                }
                None
            }
            KeyCode::Char('y') => self.share_key(false),
            KeyCode::Char('Y') => self.share_key(true),
            // On Radio, the playlist keys add, change and remove stations.
            KeyCode::Char('N' | 'm' | 'D')
                if self.showing() == Showing::Section(sidebar::Section::Radio) =>
            {
                self.station_key(code)
            }
            KeyCode::Char('N') => {
                let folders = self.session.as_ref().is_some_and(|s| s.edits_folders());
                self.prompt = Some(playlistedit::Prompt::NewPlaylist {
                    name: String::new(),
                    folders,
                    within: self.new_within().filter(|_| folders),
                });
                None
            }
            KeyCode::Char('m') | KeyCode::Char('D') => self.playlist_prompt(code),
            KeyCode::Char('f') => self.move_key(),
            KeyCode::Char('V') => self.toggle_visibility(),
            KeyCode::Char('M') => self.import_key(),
            KeyCode::Char('X') => self.export_key(),
            KeyCode::Char('C') => self.cover_key(),
            KeyCode::Char('G') => self.new_smart_key(),
            KeyCode::Char('g') => self.rules_key(),
            KeyCode::Char('d') => self.delete_file_key(),
            KeyCode::Char('T') => self.tags_key(),
            KeyCode::Char('A') => Some(Action::ToggleFavourite),
            // The web client's "See all": the page hands back six items per
            // row, and this opens the rest of them.
            KeyCode::Char('o') => Some(Action::SeeAll),
            // The transport, which the player bar has always drawn but
            // nothing was behind.
            KeyCode::Char('n') => Some(Action::QueueNext),
            KeyCode::Char('p') => Some(Action::QueuePrevious),
            KeyCode::Char('z')
                if self.in_sight(self.open_folder()).is_some() && !self.list_is_covered() =>
            {
                self.shuffle_folder_key()
            }
            KeyCode::Char('z') => Some(Action::ToggleShuffle),
            KeyCode::Char('r') => Some(Action::CycleRepeat),
            KeyCode::Char('S') => Some(Action::CycleSleep),
            KeyCode::Char('+') | KeyCode::Char('-') | KeyCode::Char('0') => self.volume_key(code),
            KeyCode::Char('U') => Some(Action::ToggleSession),
            // Shift-J/K reach the sidebar without moving focus first. Kept
            // alongside the focus-aware j/k rather than replaced by them:
            // it is a shortcut people learn and then rely on.
            KeyCode::Char('J') => Some(Action::SidebarNext),
            KeyCode::Char('K') => Some(Action::SidebarPrevious),
            KeyCode::Enter if self.showing() == Showing::Song => self.song_enter_key(),
            KeyCode::Enter => Some(Action::ActivateSelection),
            KeyCode::Char(' ') => Some(Action::TogglePause),
            _ => None,
        }
    }

    fn open_queue(&mut self) -> Option<Action> {
        // A view of its own: what was showing goes onto the stack
        // and back returns to it -- the history included, so the
        // two lists are never up at once.
        self.push_level();
        self.open = None;
        self.list = Some(List::Queue);
        self.queue_list.selected = self.queue.position();
        let visible = self.over_list_visible();
        self.queue_list.scroll_into_view(visible);
        tracing::debug!(
            queued = self.queue.len(),
            entries = self.queue.entries().len(),
            at = self.queue.position(),
            selected = self.queue_list.selected,
            offset = self.queue_list.offset,
            visible,
            "queue opened"
        );
        None
    }

    /// `m` renames the playlist in hand and `D` deletes it, each behind
    /// its question.
    fn playlist_prompt(&mut self, code: KeyCode) -> Option<Action> {
        if let Some(folder) = self.folder_in_hand() {
            let (id, name) = (folder.id.clone(), folder.name.clone());
            if self.folders_editable() {
                self.prompt = Some(playlistedit::Prompt::Folder(match code {
                    KeyCode::Char('m') => folderedit::Ask::Rename { id, name },
                    _ => folderedit::Ask::Delete { id, name },
                }));
            }
            return None;
        }
        if let Some(p) = self.own_playlist_in_hand() {
            let (uuid, title) = (p.uuid, p.title);
            self.prompt = Some(match code {
                KeyCode::Char('m') => playlistedit::Prompt::Rename { uuid, name: title },
                _ => playlistedit::Prompt::Delete { uuid, title },
            });
        }
        None
    }

    /// `N` opens the form of a new station, `m` that of the station
    /// selected, and `D` asks whether the server forgets it.
    fn station_key(&mut self, code: KeyCode) -> Option<Action> {
        if code == KeyCode::Char('N') {
            let new = music::StationDraft::default();
            let heading = "A new station".to_owned();
            self.station_form = Some(form::Form::new(None, heading, &form::STATION, new));
            return None;
        }
        let station = self.station_in_hand()?.clone();
        let music::RadioStation { id, name, .. } = station.clone();
        if code == KeyCode::Char('D') {
            self.prompt = Some(playlistedit::Prompt::RemoveStation { id, name });
            return None;
        }
        let draft = music::StationDraft {
            name: station.name,
            address: station.address,
            homepage: station.homepage,
            cover: station.cover,
        };
        self.station_form = Some(form::Form::new(Some(id), name, &form::STATION, draft));
        None
    }

    /// The station the selection is on in Radio.
    fn station_in_hand(&self) -> Option<&music::RadioStation> {
        let shown = self.kept_items(sidebar::Section::Radio);
        match shown.get(self.station_grid.selected)? {
            grid::Item::Station(station) => Some(station),
            _ => None,
        }
    }

    /// The stations as the session `from` keeps them, the selection kept on
    /// the one it was on, and what an edit did. A session since left is another
    /// account's: its stations are not listed, nor what was done to them.
    fn on_stations(
        &mut self,
        from: &std::sync::Arc<crate::catalogue::Session>,
        said: Option<String>,
        stations: Vec<music::RadioStation>,
    ) -> Option<Action> {
        let current = self.session.as_ref();
        if !current.is_some_and(|s| std::sync::Arc::ptr_eq(s, from)) {
            return None;
        }
        if let Some(said) = said {
            self.say(said);
        }
        self.reading_over(sidebar::Section::Radio, Reading::Read);
        self.keep_lit(|app| app.stations = stations);
        None
    }

    /// Whether New releases is on screen: the readings it asks for are
    /// told of there, and those the home page's row asks for are not.
    fn on_releases_entry(&self) -> bool {
        self.showing() == Showing::Section(sidebar::Section::Releases)
    }

    /// The releases of every artist followed, as far back as they are
    /// listed, unless some are being read.
    fn read_all_releases(&mut self) -> Option<Action> {
        if self.releases_waiting {
            return None;
        }
        let listed = self.releases.window.map(|(months, _)| months);
        self.read_releases(listed.unwrap_or(SIX_MONTHS), None)
    }

    /// The releases of `of`, or of every artist followed, `months` back;
    /// those listed stay up until the answer is in. A reading of them all
    /// that fails leaves them unread, which going to New releases again
    /// reads, and a further one to be asked again from the last row.
    fn read_releases(
        &mut self,
        months: i64,
        of: Option<Vec<crate::library::Artist>>,
    ) -> Option<Action> {
        if of.is_none() {
            self.readings
                .insert(sidebar::Section::Releases, Reading::Asked);
        }
        self.releases_asked += 1;
        self.releases_waiting = true;
        if self.on_releases_entry() {
            self.say("reading what the artists you follow brought out…");
        }
        let asked = self.releases_asked;
        Some(Action::LoadReleases { months, of, asked })
    }

    /// Six months further back: asked of the service for the artists it
    /// has older ones of or could not read, out of what was read for the
    /// others, unless that was on another day.
    fn further_releases(&mut self) -> Option<Action> {
        let months = self.releases.window?.0 + SIX_MONTHS;
        if self.releases.outdated() {
            return self.read_releases(months, None);
        }
        let ask = self.releases.to_ask();
        if !ask.is_empty() {
            return self.read_releases(months, Some(ask));
        }
        let today = self.releases.window?.1;
        self.keep_lit(|app| app.releases.reach(months, today));
        self.say(releases_said(&self.releases, &self.keymap));
        None
    }

    /// Whether New releases is on its last row with older ones to be had,
    /// which down reads six months further back.
    fn at_releases_end(&self) -> bool {
        let listing = self.showing() == Showing::Section(sidebar::Section::Releases);
        let (cols, _) = self.grid_geometry();
        let last = self.release_grid.on_last_row(self.grid_len(), cols);
        listing && last && !self.releases_waiting && self.releases.older()
    }

    fn on_releases(
        &mut self,
        from: &std::sync::Arc<crate::catalogue::Session>,
        asked: u64,
        (months, today): (i64, jiff::civil::Date),
        read: Result<Vec<crate::library::Heard>, String>,
    ) -> Option<Action> {
        let current = self.session.as_ref();
        let ours = current.is_some_and(|s| std::sync::Arc::ptr_eq(s, from));
        if !ours || !self.releases_waiting || asked != self.releases_asked {
            return None;
        }
        self.releases_waiting = false;
        self.end_wait("reading what the artists you follow brought out");
        // An answer about every artist followed, not only about those with
        // older ones.
        let of_all = self.readings.get(&sidebar::Section::Releases) == Some(&Reading::Asked);
        let failed = match read {
            Ok(heard) => {
                self.keep_lit(|app| {
                    if of_all {
                        app.releases.keep_followed(&heard);
                    }
                    app.releases.take(heard, months, today);
                });
                self.tell_releases();
                // It did not fail with some of the artists read.
                let trouble = self.releases.failed().1.map(str::to_owned);
                trouble.filter(|_| !self.releases.read())
            }
            Err(message) => {
                // Read for the home page's row: their entry reads them again,
                // and says there why they could not be.
                if self.on_releases_entry() {
                    self.on_error(message.clone());
                }
                Some(message)
            }
        };
        // How a further reading went says nothing of the other artists.
        if of_all {
            let reading = failed.map_or(Reading::Read, |why| {
                Reading::Failed(music::redact(&why).into_owned())
            });
            self.reading_over(sidebar::Section::Releases, reading);
        }
        None
    }

    /// What was read of the new releases, said on their entry: read for the
    /// home page's row, they are told of once it is gone to.
    fn tell_releases(&mut self) {
        match self.on_releases_entry() {
            true => self.say(releases_said(&self.releases, &self.keymap)),
            false => self.releases_untold = true,
        }
    }

    /// `M` asks for the M3U file or the folder of music a new playlist is
    /// made of, starting from the music folder.
    fn import_key(&mut self) -> Option<Action> {
        if !self.lacks_playlist_files() {
            let path = self.in_music_folder("");
            self.prompt = Some(playlistedit::Prompt::Import { path });
        }
        None
    }

    /// `X` asks where the playlist in hand is written, starting from a file
    /// of its name in the music folder.
    fn export_key(&mut self) -> Option<Action> {
        let p = self.playlist_in_hand()?.clone();
        if !self.lacks_playlist_files() {
            let file = playlistedit::file_name(&p.title);
            let path = self.in_music_folder(&format!("{file}.m3u8"));
            self.prompt = Some(playlistedit::Prompt::export(p.uuid, p.title, path));
        }
        None
    }

    /// `C` asks for the picture the playlist in hand takes as its cover,
    /// starting from the music folder, as a cover often lies with the
    /// music, and a path typed from nothing would start wherever the app
    /// was started.
    fn cover_key(&mut self) -> Option<Action> {
        let covers = self.session.as_ref().is_some_and(|s| s.covers_playlists());
        if !covers {
            self.say(crate::catalogue::NO_PLAYLIST_COVERS);
            return None;
        }
        let fixed = self.session.as_ref().is_some_and(|s| s.fixes_covers());
        let p = self.own_playlist_in_hand()?;
        // Sonora's rule for offering the removal.
        let kept = match (fixed, p.cover_origin.removable()) {
            (true, _) => Some("This service replaces a cover and takes none off."),
            (false, false) => Some("This playlist has no cover of yours to take off."),
            (false, true) => None,
        };
        self.prompt = Some(playlistedit::Prompt::Cover {
            uuid: p.uuid,
            title: p.title,
            path: self.in_music_folder(""),
            before: p.cover,
            kept,
        });
        None
    }

    /// `G` opens the editor on a new smart playlist, named first. The rules
    /// an earlier `g` asked for open no other over it.
    fn new_smart_key(&mut self) -> Option<Action> {
        let vocabulary = self.smart_vocabulary()?;
        self.form_asked = self.next_request();
        self.end_wait("reading the rules");
        self.smart_form = Some(smartedit::SmartForm::new(vocabulary));
        None
    }

    /// `g` reads the rules of the playlist in hand, for the editor to open
    /// on: one of the account's own, and an ordinary one only where the
    /// service turns it into a smart one.
    fn rules_key(&mut self) -> Option<Action> {
        let vocabulary = self.smart_vocabulary()?;
        let p = self.own_playlist_in_hand()?;
        if p.takes_tracks && !vocabulary.converts {
            self.say("this server turns no ordinary playlist into a smart one");
            return None;
        }
        Some(Action::ReadRules {
            request: self.next_request(),
            uuid: p.uuid,
            title: p.title,
        })
    }

    /// What the service's smart playlists are made from, or why it has
    /// none.
    fn smart_vocabulary(&mut self) -> Option<music::RuleVocabulary> {
        let vocabulary = self.session.as_ref()?.smart_vocabulary();
        if vocabulary.is_none() {
            self.say(crate::catalogue::NO_SMART_PLAYLISTS);
        }
        vocabulary
    }

    /// The editor up on the rules the session `from` read. A session since
    /// left is another account's, whose playlist this one may not have.
    fn on_rules_read(
        &mut self,
        request: RequestId,
        from: &std::sync::Arc<crate::catalogue::Session>,
        playlist: music::SmartPlaylist,
    ) -> Option<Action> {
        let current = self.session.as_ref()?;
        if request != self.form_asked || !std::sync::Arc::ptr_eq(from, current) {
            return None;
        }
        let vocabulary = current.smart_vocabulary()?;
        self.end_wait("reading the rules");
        if !self.stays_shut("{g} again opens the rules of", &playlist.name) {
            self.smart_form = Some(smartedit::SmartForm::of(playlist, vocabulary));
        }
        None
    }

    /// Whether the form just read stays shut, as text is being typed
    /// elsewhere: the rest of it would go into the form, and its Enter would
    /// write that to the file or the server. `again`, before the `title` it
    /// is of, then says which key opens it.
    fn stays_shut(&mut self, again: &str, title: &str) -> bool {
        let typing = self.typing();
        if typing {
            self.say(format!("{} {title}", self.keymap.fill(again)));
        }
        typing
    }

    /// The rules' editor waits from here for the answer to `edit`, its save:
    /// one held back before this leaves the editor in use.
    fn wait_on_rules(&mut self, edit: &playlistedit::Edit) {
        if let (Some(form), Some(request)) = (self.smart_form.as_mut(), edit.request()) {
            form.saving = Some(request);
            // "saving…" takes one line, and the note before it may take more.
            self.repaint = self.repaint.max(Repaint::Redraw);
        }
    }

    /// The answer to the save `request`, for the rules' editor or the tag
    /// form still up on it: taken, it goes; refused, it stays as it is and
    /// says why.
    fn on_save_answered(&mut self, request: RequestId, refused: Option<String>) -> Option<Action> {
        // An error often quotes the address it failed on, token included.
        let why = refused.map(|why| music::redact(&why).into_owned());
        let done = |saving: &mut Option<RequestId>, refused: &mut Option<String>| {
            let ours = saving.take_if(|asked| *asked == request).is_some();
            if ours {
                refused.clone_from(&why);
            }
            ours && why.is_none()
        };
        let rules = (self.smart_form).take_if(|form| done(&mut form.saving, &mut form.refused));
        let tags = (self.tag_form).take_if(|form| done(&mut form.saving, &mut form.refused));
        if rules.is_some() || tags.is_some() {
            self.repaint = Repaint::Wipe;
        }
        None
    }

    /// `d` asks whether the file of the track under the cursor goes from
    /// the disk, naming where it is.
    fn delete_file_key(&mut self) -> Option<Action> {
        let deletes = self.session.as_ref().is_some_and(|s| s.deletes_files());
        if !deletes {
            self.say(crate::catalogue::NO_FILE_DELETION);
            return None;
        }
        let track = self.selected_track()?;
        let file = crate::catalogue::Session::file_of(&track.id).to_owned();
        self.prompt = Some(playlistedit::Prompt::DeleteFile {
            id: track.id,
            title: track.title,
            file,
        });
        None
    }

    /// `T` reads the tags of the file of the track under the cursor, for a
    /// form to open on.
    fn tags_key(&mut self) -> Option<Action> {
        let edits = self.session.as_ref().is_some_and(|s| s.edits_tags());
        if !edits {
            self.say(crate::catalogue::NO_TAG_EDITING);
            return None;
        }
        let track = self.selected_track()?;
        Some(Action::ReadTags {
            request: self.next_request(),
            id: track.id,
            title: track.title,
        })
    }

    /// The form up on the tags read, for the last `T` alone.
    fn on_tags_read(
        &mut self,
        request: RequestId,
        id: crate::domain::TrackId,
        title: String,
        tags: music::TrackTags,
    ) -> Option<Action> {
        if request != self.form_asked {
            return None;
        }
        self.end_wait("reading the tags");
        if !self.stays_shut("{T} again opens the tags of", &title) {
            let file = crate::catalogue::Session::file_of(&id).to_owned();
            let keep = self.state.keep_tag_dates;
            self.tag_form = Some(form::TagForm::tags(id, title, file, tags, keep));
        }
        None
    }

    /// `fresh`, a track as its file reads after its tags were written, as
    /// the copy playing takes it: with the length that one has. Where the
    /// file states none it is the one the stream gave, and a scan only
    /// guesses at it; Sonora keeps it so.
    pub fn as_playing(&self, fresh: &crate::domain::Track) -> crate::domain::Track {
        let playing = self.now_playing.track.as_ref();
        let playing = playing.filter(|track| track.id == fresh.id);
        crate::domain::Track {
            duration: playing.map_or(fresh.duration, |track| track.duration),
            ..fresh.clone()
        }
    }

    /// Tags written into a file: the track reads as it now does wherever it
    /// is held, and the session that read the folder again replaces this
    /// one, without the engine, so the music goes on. The sections are read
    /// again from it.
    fn on_tags_written(
        &mut self,
        session: std::sync::Arc<crate::catalogue::Session>,
        fresh: &crate::domain::Track,
        albums: &[(String, crate::library::AboutAlbum)],
    ) -> Option<Action> {
        if !self.on_the_service_of(&session) {
            return None;
        }
        self.session = Some(session);
        // What the one replaced was reading is read again from this one: see
        // `takes`.
        self.readings.clear();
        self.say(format!("tags of {} written", fresh.title));
        let retag = |tracks: &mut [crate::domain::Track]| {
            let held = tracks.iter_mut().filter(|t| t.id == fresh.id);
            held.for_each(|t| t.retag(fresh));
        };
        // A list in the order of a title, an artist or an album may move
        // the track: the cursor goes with it.
        let lit = self.lit();
        retag(&mut self.tracks);
        self.find_again(lit);
        let playing = self.as_playing(fresh);
        let held = self.now_playing.track.iter_mut();
        held.filter(|t| t.id == playing.id)
            .for_each(|t| t.retag(&playing));
        for (_, song) in self.songs() {
            song.each_list(&mut |tracks| retag(tracks));
        }
        let lists = &mut |held: HeldList<'_>| {
            let lit = lit_in(held.tracks, held.cursor, held.hearts);
            retag(held.tracks);
            follow(held.tracks, held.cursor, lit, held.hearts);
        };
        self.each_held(lists, &mut |page| {
            let rows = page.rows.iter_mut();
            rows.for_each(|row| recard(fresh, &mut row.cards));
        });
        // The home page is composed again from its feed as songs start.
        for row in &mut self.home_feed {
            recard(fresh, &mut row.cards);
        }
        for (cards, grid) in self.opened_rows() {
            // Under its new name the filter may no longer keep the card.
            let before = cards.clone();
            recard(fresh, cards);
            grid.follow(&before, cards);
        }
        let levels = self.back.iter_mut().chain(&mut self.forward);
        let pages = levels.map(|level| &mut level.artist);
        for page in pages.chain([&mut self.artist]).flat_map(|a| &mut a.page) {
            let about = albums.iter().find(|(id, _)| page.is_album(id));
            if let Some((_, about)) = about {
                page.about = Some(about.clone());
            }
        }
        Some(Action::LoadFavourites)
    }

    /// The albums with a page open, or gone back or forward from, that
    /// list the track `id`.
    fn albums_listing(&self, id: &crate::domain::TrackId) -> Vec<String> {
        let levels = self.back.iter().chain(&self.forward);
        let pages = levels.map(|level| &level.artist).chain([&self.artist]);
        let mut albums: Vec<String> = pages
            .filter_map(|open| open.page.as_ref())
            .filter(|page| page.kind == crate::library::PageKind::Album)
            .filter(|page| page.top_tracks.iter().any(|t| t.id == *id))
            .map(|page| page.id.clone())
            .collect();
        albums.sort();
        albums.dedup();
        albums
    }

    /// Whether `session` reads the service this one does. A write that
    /// ends after the service was left, or signed out of, is old news.
    fn on_the_service_of(&self, session: &crate::catalogue::Session) -> bool {
        let current = self.session.as_ref();
        current.is_some_and(|s| s.same_service(session))
    }

    /// The file of `id` is gone from the disk: its rows go from the list,
    /// the search results and the artist page on screen, and from the views
    /// back and forward, which would show it again. The session leaves it
    /// out of what it reads from now on.
    fn on_file_deleted(&mut self, id: &crate::domain::TrackId, title: &str) -> Option<Action> {
        self.say(format!("{title} deleted from the disk"));
        let hearts = &self.favourites.tracks;
        if without(id, &mut self.tracks, &mut self.tracklist, hearts) {
            retally(&self.tracks, self.open.as_mut());
        }
        for search in self.searches() {
            search.best_deleted(id);
        }
        self.each_held(
            &mut |held| {
                if without(id, held.tracks, held.cursor, held.hearts) {
                    retally(held.tracks, held.banner);
                }
            },
            &mut |page| without_card(id, page),
        );
        for search in self.searches() {
            search.stay_on_a_section();
        }
        // The home page is composed again from its feed as songs start.
        self.home_feed.retain_mut(|row| {
            row.cards.retain(|card| !stands_for(card, id));
            !row.cards.is_empty()
        });
        for (_, song) in self.songs() {
            song.without(id);
        }
        for (cards, grid) in self.opened_rows() {
            cards_without(id, cards, &grid.filter, &mut grid.selected);
        }
        // The page of the song deleted closes, as a playlist deleted while
        // open does: enter there played a file that is gone.
        self.close_deleted(&Collection::Song(id.clone()))
    }

    /// Every search held: the one on screen, and those in the views back
    /// and forward.
    fn searches(&mut self) -> impl Iterator<Item = &mut SearchState> {
        let held = self.back.iter_mut().chain(&mut self.forward);
        let held = held.filter_map(|level| level.search.as_mut());
        self.search.as_mut().into_iter().chain(held)
    }

    /// The rows of cards opened whole, each with its cursor: the one on
    /// screen, and those in the views back and forward.
    fn opened_rows(
        &mut self,
    ) -> impl Iterator<Item = (&mut Vec<carousel::Card>, &mut grid::GridState)> {
        let held = self.back.iter_mut().chain(&mut self.forward);
        let held = held.map(|level| (&mut level.open_cards, &mut level.open_grid));
        std::iter::once((&mut self.open_cards, &mut self.open_grid)).chain(held)
    }

    /// Every list of tracks held beside the pane's own, and every page of
    /// cards, on screen and in the views back and forward.
    fn each_held(
        &mut self,
        lists: &mut dyn FnMut(HeldList<'_>),
        pages: &mut dyn FnMut(&mut home::HomeState),
    ) {
        let hearts: &Kept = &self.favourites.tracks;
        found(&mut self.search, &mut self.artist, hearts, lists);
        if let Some(tracks) = &mut self.section_tracks {
            // Its cursor is found again by its track as the view is left.
            lists(HeldList {
                tracks,
                cursor: &mut tracklist::TrackListState::default(),
                hearts,
                banner: None,
            });
        }
        let held = [&mut self.home, &mut self.explore].into_iter();
        held.chain(&mut self.opened_page).for_each(&mut *pages);
        for level in self.back.iter_mut().chain(&mut self.forward) {
            if let LevelTracks::Collection(tracks) = &mut level.tracks {
                lists(HeldList {
                    tracks,
                    cursor: &mut level.tracklist,
                    hearts,
                    banner: level.open.as_mut(),
                });
            }
            found(&mut level.search, &mut level.artist, hearts, lists);
            if let Some(page) = &mut level.opened_page {
                pages(page);
            }
        }
    }

    /// Whether the service keeps no playlists in files, said when so.
    fn lacks_playlist_files(&mut self) -> bool {
        let lacks = !self
            .session
            .as_ref()
            .is_some_and(|s| s.keeps_playlist_files());
        if lacks {
            self.say(crate::catalogue::NO_PLAYLIST_FILES);
        }
        lacks
    }

    /// `file` in the first music folder, spelt as the config spells it, so
    /// `~` shows as `~`; in the home folder when there is none. A folder
    /// written with its separator keeps it, as a root needs it.
    fn in_music_folder(&self, file: &str) -> String {
        let folder = (self.config.local.folders.iter())
            .map(|f| f.trim())
            .find(|f| !f.is_empty())
            .unwrap_or("~");
        let between = if folder.ends_with(['/', '\\']) {
            ""
        } else {
            "/"
        };
        format!("{folder}{between}{file}")
    }

    /// `V` makes the playlist in hand private, or public again.
    fn toggle_visibility(&mut self) -> Option<Action> {
        let p = self.own_playlist_in_hand()?;
        match p.public {
            Some(public) => Some(Action::Edit(playlistedit::Edit::Visibility {
                uuid: p.uuid,
                public: !public,
            })),
            None => {
                self.say("a playlist on disk is neither public nor private");
                None
            }
        }
    }

    /// The playlist in hand when it is the user's own, the only kind they
    /// can edit; saying so of any other.
    fn own_playlist_in_hand(&mut self) -> Option<crate::library::Playlist> {
        match self.playlist_in_hand() {
            Some(p) if p.owned => Some(p.clone()),
            Some(_) => {
                self.say("not one of your playlists");
                None
            }
            None => None,
        }
    }
}

/// Fetch whatever a collection holds and send it back as tracks.
///
/// Shared by opening a card and by "See all", so an album reached either way
/// arrives through the same path — and a reply for a view the user has since
/// left is dropped by its request id rather than shown under the wrong heading.
/// The album a track names, as something a key can open.
/// Whether the artist's or album's `page` is `target`: a page of its kind,
/// with its id or its name, `title`. The name counts, as a track can carry
/// no id, or another: SoundCloud's album has one id from a track and one
/// from the album. A page reached through a track is under a view headed by
/// the track it looked up, so the page itself tells what is on screen.
fn page_shows(page: &crate::library::ArtistPage, target: &Collection, title: &str) -> bool {
    use crate::library::PageKind;
    let (kind, id) = match target {
        Collection::Artist(id) => (PageKind::Artist, Some(id)),
        Collection::Album(id) => (PageKind::Album, Some(id)),
        Collection::TrackArtist(_) => (PageKind::Artist, None),
        Collection::TrackAlbum(_) => (PageKind::Album, None),
        _ => return false,
    };
    page.kind == kind && (page.name == title || id == Some(&page.id))
}

/// Whether the view `open`, with the song's page `song` where it is one, is
/// of `what`. A file moved since its row was read is asked for by the id it
/// had then, and its page has the one it has now.
fn is_view_of(what: &Collection, open: Option<&OpenCollection>, song: &songview::Open) -> bool {
    let asked = open.and_then(|open| open.target.as_ref());
    let page = song.page.as_ref();
    let page = page.map(|page| Collection::Song(page.track.id.clone()));
    [asked, page.as_ref()].contains(&Some(what))
}

fn album_of(track: &crate::domain::Track) -> Option<(Collection, String)> {
    Some((
        Collection::Album(track.album_id.clone()?),
        track.album.clone(),
    ))
}

/// The key pressed, or none where it is a letter held with Ctrl, which is
/// not that letter. Windows alone says AltGr as Ctrl with Alt, and that
/// types an `@` or a bracket.
fn unheld(key: KeyEvent) -> KeyCode {
    use crossterm::event::KeyModifiers;
    let altgr = cfg!(windows) && key.modifiers.contains(KeyModifiers::ALT);
    let held = key.modifiers.contains(KeyModifiers::CONTROL) && !altgr;
    match key.code {
        KeyCode::Char(_) if held => KeyCode::Null,
        code => code,
    }
}

/// `.` and `,`: along the track, or back.
fn seek_by(forward: bool) -> Action {
    if forward {
        Action::SeekForward
    } else {
        Action::SeekBack
    }
}

/// How many cards a row the app adds to the home page holds at most.
const ADDED_LIMIT: usize = 20;

/// A row the app adds to the home page, opening `more` where it is the
/// first of a page, when it has cards.
fn added_row(
    heading: &str,
    cards: Vec<carousel::Card>,
    more: Option<crate::browse::More>,
) -> Option<crate::browse::HomeRow> {
    (!cards.is_empty()).then(|| crate::browse::HomeRow {
        heading: heading.into(),
        kind: crate::browse::RowKind::Carousel,
        cards: cards.into_iter().take(ADDED_LIMIT).collect(),
        more,
        own_played: false,
        stations: false,
    })
}

/// A page's rows as the rows view holds them, each scrolled to its start.
fn home_rows(rows: Vec<crate::browse::HomeRow>) -> Vec<home::Row> {
    rows.into_iter()
        .map(|row| home::Row {
            heading: row.heading,
            kind: row.kind,
            cards: row.cards,
            state: carousel::CarouselState::default(),
            stations: row.stations,
            more: row.more,
        })
        .collect()
}

/// An account's page as the rows view draws it, under who the account is:
/// its links, where it has any, then its shelves.
fn account_page(mut page: crate::library::AccountPage) -> home::HomeState {
    let links = links_row(&page);
    let shelves = std::mem::take(&mut page.rows);
    home::HomeState {
        rows: home_rows(links.into_iter().chain(shelves).collect()),
        account: Some(page),
        ..Default::default()
    }
}

/// The row of links an account's page starts with, where it has any.
fn links_row(who: &crate::library::AccountPage) -> Option<crate::browse::HomeRow> {
    let links = crate::browse::HomeRow {
        heading: "Profile".into(),
        kind: crate::browse::RowKind::Links,
        cards: account_links(who),
        more: None,
        own_played: false,
        stations: false,
    };
    Some(links).filter(|links| !links.cards.is_empty())
}

/// The links of an account's page built again from what it says now, as
/// Sonora's follow its counts: a first follower makes the list of them
/// worth a link, and the last one gone leaves none. The cursor stays on
/// the row it was on.
fn relink(page: &mut home::HomeState) {
    let Some(who) = page.account.as_ref() else {
        return;
    };
    let links = home_rows(links_row(who).into_iter().collect()).pop();
    let linked = |row: &home::Row| row.kind == crate::browse::RowKind::Links;
    let had = page.rows.first().is_some_and(linked);
    let old = had.then(|| page.rows.remove(0));
    match (old, links) {
        (Some(old), Some(mut links)) => {
            links.state = old.state;
            let last = links.cards.len().saturating_sub(1);
            links.state.selected = links.state.selected.min(last);
            page.rows.insert(0, links);
        }
        (Some(_), None) => {
            page.row = page.row.saturating_sub(1);
            page.scroll = page.scroll.saturating_sub(1);
        }
        (None, Some(links)) => {
            // On a page with no shelf, the links are where the cursor is.
            page.row += usize::from(!page.rows.is_empty());
            page.scroll += usize::from(page.scroll > 0);
            page.rows.insert(0, links);
        }
        (None, None) => {}
    }
}

/// What a card is called by the keys that act on what it opens: its
/// title, but for a link that says where it leads, as "Go to artist"
/// does, the name of the artist it leads to, the one it credits. An
/// album's card credits its artists too, and is still called by its title.
fn name_of(card: &carousel::Card) -> String {
    let leads = matches!(card.target, Some(carousel::Target::Artist(_)));
    let led_to = card.artists.first().filter(|_| leads);
    led_to.map_or_else(|| card.title.clone(), |artist| artist.name.clone())
}

/// What an account's page links to, as Sonora's does: those who follow it
/// and those it follows, each where its service lists them and counts
/// some, a list of no one being no page worth opening, and the artist it
/// also is.
fn account_links(who: &crate::library::AccountPage) -> Vec<carousel::Card> {
    let link = |title: &str, target| carousel::Card {
        title: title.into(),
        // Whose it is: what heads the list it opens.
        subtitle: who.name.clone(),
        target: Some(target),
        account: Some(who.id.clone()),
        ..Default::default()
    };
    let around = |following| carousel::Target::People {
        account: who.id.clone(),
        following,
    };
    let listed = |count: Option<u64>| who.lists && count.is_some_and(|count| count > 0);
    // Named to the keys that act on a card by who the artist is, the
    // link's own words being where it leads.
    let artist = who.artist.clone().map(|id| carousel::Card {
        artists: vec![crate::domain::Credit {
            id: id.clone(),
            name: who.name.clone(),
        }],
        ..link("Go to artist", carousel::Target::Artist(id))
    });
    let links = [
        listed(who.followers).then(|| link("Followers", around(false))),
        listed(who.following).then(|| link("Following", around(true))),
        artist,
    ];
    links.into_iter().flatten().collect()
}

/// What a wait for a track's album is headed by: the album, or the track
/// itself when the row names none.
fn album_heading(track: &crate::domain::Track) -> String {
    if track.album.is_empty() {
        track.title.clone()
    } else {
        track.album.clone()
    }
}

/// The artist a track names, the same way: the first credited one, whom
/// the row shows first and the web opens.
fn artist_of(track: &crate::domain::Track) -> Option<(Collection, String)> {
    let first = track.artists.first()?;
    Some((Collection::Artist(first.id.clone()), first.name.clone()))
}

/// The first of a track's credited artists: TIDAL lists several on a
/// collaboration, and the first is the one the row shows and the web opens.
fn first_artist(credited: &str) -> String {
    credited
        .split(',')
        .next()
        .unwrap_or(credited)
        .trim()
        .to_string()
}

/// The track a card stands for, when it stands for one.
fn track_from_card(card: &carousel::Card) -> Option<crate::domain::Track> {
    match card.target.as_ref()? {
        carousel::Target::Track(track) => Some(*track.clone()),
        _ => None,
    }
}

/// `tracks` without `id`, the cursor of `list` still on its track, or on
/// the one after it where that is the one gone; whether it held any.
fn without(
    id: &crate::domain::TrackId,
    tracks: &mut Vec<crate::domain::Track>,
    list: &mut tracklist::TrackListState,
    hearts: &Kept,
) -> bool {
    let held = tracks.len();
    let shown = tracklist::visible(tracks, list, hearts);
    let above = shown.into_iter().take(list.selected);
    list.selected -= above.filter(|t| t.id == *id).count();
    tracks.retain(|t| t.id != *id);
    list.clamp(tracklist::visible(tracks, list, hearts).len());
    tracks.len() < held
}

/// `to` along `track`, a second short of its end at most: one of unknown
/// length has none.
fn short_of_end(track: &crate::domain::Track, to: std::time::Duration) -> std::time::Duration {
    let end = track
        .duration
        .saturating_sub(std::time::Duration::from_secs(1));
    match track.duration.is_zero() {
        true => to,
        false => to.min(end),
    }
}

/// How long the computer slept between `since` and `now`: each is what the
/// wall clock said, and the clock that stops meanwhile. None of it where the
/// wall clock was set back since.
fn suspended_for(
    since: (std::time::SystemTime, tokio::time::Instant),
    now: (std::time::SystemTime, tokio::time::Instant),
) -> std::time::Duration {
    let by_the_wall = now.0.duration_since(since.0).unwrap_or_default();
    by_the_wall.saturating_sub(now.1.duration_since(since.1))
}

/// What an album's or a playlist's banner says of `tracks`: how many,
/// and how long they last together.
fn tally(tracks: &[crate::domain::Track]) -> String {
    let total = crate::domain::running(tracks);
    carousel::collection_detail(tracks.len() as u32, Some(total))
}

/// The banner of `open`, where one heads the list, counting `tracks`.
fn retally(tracks: &[crate::domain::Track], open: Option<&mut OpenCollection>) {
    if let Some(open) = open {
        open.detail = tally(tracks);
    }
}

/// Whether `card` stands for the track `id`.
fn stands_for(card: &carousel::Card, id: &crate::domain::TrackId) -> bool {
    matches!(&card.target, Some(carousel::Target::Track(t)) if t.id == *id)
}

/// `cards` without those of `id`. The cursor, `at` among the cards that
/// `filter` keeps, stays on its card, or goes to the one after it where
/// that is the one gone.
fn cards_without(
    id: &crate::domain::TrackId,
    cards: &mut Vec<carousel::Card>,
    filter: &str,
    at: &mut usize,
) {
    let before = grid::filter(cards, filter, false).into_iter().take(*at);
    let gone = before.filter(|card| stands_for(card, id)).count();
    cards.retain(|card| !stands_for(card, id));
    let last = grid::filter(cards, filter, false).len().saturating_sub(1);
    *at = (*at - gone).min(last);
}

/// `page` without the cards of `id`, nor a row they alone filled: the
/// service sends none empty. The cursor stays on its row.
fn without_card(id: &crate::domain::TrackId, page: &mut home::HomeState) {
    let above = page.rows.iter().take(page.row);
    let emptied = above.filter(|row| row.cards.iter().all(|card| stands_for(card, id)));
    page.row -= emptied.count();
    page.rows.retain_mut(|row| {
        cards_without(id, &mut row.cards, "", &mut row.state.selected);
        row.state.offset = row.state.offset.min(row.state.selected);
        !row.cards.is_empty()
    });
    page.row = page.row.min(page.rows.len().saturating_sub(1));
    page.scroll = page.scroll.min(page.row);
}

/// The cards of `fresh` among `cards` as its file now reads.
fn recard(fresh: &crate::domain::Track, cards: &mut [carousel::Card]) {
    for card in cards {
        if let Some(carousel::Target::Track(track)) = &mut card.target {
            if track.id == fresh.id {
                track.retag(fresh);
                card.title = track.title.clone();
                card.subtitle = track.artist.clone();
                card.cover_url = track.cover.clone();
            }
        }
    }
}

/// A list of tracks held somewhere, with the cursor over it and the
/// banner counting it where it is a collection's.
struct HeldList<'a> {
    tracks: &'a mut Vec<crate::domain::Track>,
    cursor: &'a mut tracklist::TrackListState,
    /// The favourite tracks, which a list kept to them shows alone.
    hearts: &'a Kept,
    banner: Option<&'a mut OpenCollection>,
}

/// The tracks a search found and an artist page lists, to `lists`.
fn found(
    search: &mut Option<SearchState>,
    artist: &mut artistview::Open,
    hearts: &Kept,
    lists: &mut dyn FnMut(HeldList<'_>),
) {
    if let Some(search) = search {
        lists(HeldList {
            tracks: &mut search.results.tracks,
            cursor: &mut search.tracks,
            hearts,
            banner: None,
        });
    }
    if let Some(page) = &mut artist.page {
        lists(HeldList {
            tracks: &mut page.top_tracks,
            cursor: &mut artist.tracks,
            hearts,
            banner: None,
        });
    }
}

/// How far back New releases reads at first, and how much further each
/// time it is taken past its last row, as Sonora does.
const SIX_MONTHS: i64 = 6;

/// What the status line says of the new releases read.
fn releases_said(read: &crate::library::Releases, keymap: &keymap::Keymap) -> String {
    let (failed, trouble) = read.failed();
    // An error often quotes the address it failed on, token included.
    let trouble = music::redact(trouble.unwrap_or("no answer"));
    let artists = read.heard.len();
    if artists == 0 {
        return "follow artists to see their new releases here".into();
    }
    if failed == artists {
        return format!("the new releases could not be read: {trouble}");
    }
    let Some(since) = read.since() else {
        return String::new();
    };
    let day = since.strftime("%-d %b %Y");
    let mut said = match read.listed.len() {
        0 => format!("nothing from the artists you follow since {day}"),
        1 => format!("1 release since {day}"),
        n => format!("{n} releases since {day}"),
    };
    if read.older() {
        said += &keymap.fill(": {j} past the last reads further back");
    }
    if failed > 0 {
        said.push_str(&format!(
            "; {failed} of {artists} artists could not be read: {trouble}"
        ));
    }
    said
}

#[cfg(test)]
mod tests;
