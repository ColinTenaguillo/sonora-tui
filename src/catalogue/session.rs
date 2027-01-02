//! A signed-in service, through its `MusicApi`.
//!
//! sonora's models come back as this crate's: a `GenreItem` is a card, a
//! `HomeFeed` a page of rows, an `Artist` the artist page. What a provider
//! does not have — the feed, the mixes, the rest of a cut row — comes back
//! empty rather than failing, so the view it fills is simply blank.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use logic::search::Catalog;
use logic::station::Next;
use music::features::{
    AccountFollows, AiMarks, Circles, CollectionRadio, Comments, EditorsPicks, FileDeletion,
    FolderEdits, NewReleases, Pins, PlaylistCovers, PlaylistFiles, PlaylistFolders, PlaylistOrder,
    PlaylistVisibility, Profiles, Radio, RadioStations, ServerShares, ShelfPages, SkipSegments,
    SmartPlaylists, SongPages, Stations, TagEditing, Waveforms,
};
use music::{GenreItem, GenreSection, MusicApi, ProviderSession, ReleaseType};

use super::Error;
use crate::browse::{Home, HomeRow, More, RowKind};
use crate::catalogue::ahead::{Held, Peek};
use crate::catalogue::{Extras, Favourable, Provider, Result};
use crate::domain::{Card, Target};
use crate::domain::{Credit, Track, TrackId};
use crate::library::outline::Entry;
use crate::library::{
    AccountPage, Album, AlbumRail, Artist, ArtistPage, FavouriteIds, Filed, Folder, Heard,
    PageKind, Playlist, Release, SongPage,
};
use crate::search::Results;

/// Comments as the service hands them out, a page at a time: shared, so
/// the shell holds it between pages, and read by one reader at a time.
/// Dropped, it stops the service fetching.
#[derive(Clone)]
pub struct CommentFeed(Arc<tokio::sync::Mutex<music::Pages<music::Comment>>>);

impl CommentFeed {
    fn of(pages: music::Pages<music::Comment>) -> Self {
        Self(Arc::new(tokio::sync::Mutex::new(pages)))
    }

    /// The next page: none after the last, or the error a page broke on,
    /// after which nothing more comes.
    pub async fn next(&self) -> Option<Result<Vec<music::Comment>>> {
        let page = self.0.lock().await.recv().await?;
        Some(page.map(|page| page.items).map_err(error))
    }
}

impl std::fmt::Debug for CommentFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CommentFeed")
    }
}

/// The rest of an artist's records, where their service hands the singles
/// out a page at a time, as SoundCloud does the tracks an artist uploaded
/// on their own: shared, so the artist's page holds it between pages, and
/// read by one reader at a time. It keeps the records as the service
/// dated them, which the rows of the page do not, to put each page among
/// them where Sonora does.
///
/// The service stops fetching once the last copy is dropped: until then a
/// page left with singles unread, in the history or held for its next
/// opening, keeps the service's reader waiting on the page it has ready.
#[derive(Clone)]
pub struct ReleaseFeed {
    api: Arc<dyn MusicApi>,
    reading: Arc<tokio::sync::Mutex<Reading>>,
}

struct Reading {
    artist: String,
    pages: Singles,
    /// Every record read so far: the albums, the EPs and the singles.
    held: Vec<music::Album>,
    /// How many songs the service ranked as the artist's top ones.
    ranked: usize,
    reach: logic::discography::Reach,
}

/// The pages of an artist's singles.
enum Singles {
    /// Not asked for yet: a page read ahead for a card the cursor rests
    /// on is seldom opened, and asking starts the service reading. Or to
    /// be asked for again, a page having failed: the next opening of the
    /// artist starts them over, among the records held.
    Unasked,
    Coming(music::Pages<music::Album>),
    /// Past the last page, or never there to be read.
    Over,
}

/// The album a page is of, as its service described it: what the page
/// keeps to ask the service, once it is up, for what it lists under the
/// album's songs.
#[derive(Debug, Clone)]
pub struct RailOf {
    id: String,
    album: music::Album,
}

/// An artist's records once a page of their singles is among them: the two
/// rows of their page, and whether another page may come.
#[derive(Debug, Clone)]
pub struct Discography {
    pub albums: Vec<Album>,
    pub singles: Vec<Album>,
    pub more: bool,
    /// Whether the artist has more songs than their page lists, as far as
    /// the records read so far tell.
    pub more_tracks: bool,
}

impl ReleaseFeed {
    /// Every record read so far, as the service dated them.
    async fn records(&self) -> Vec<music::Album> {
        self.reading.lock().await.held.clone()
    }

    fn of(api: Arc<dyn MusicApi>, artist: &str, held: Vec<music::Album>, ranked: usize) -> Self {
        let reading = Reading {
            artist: artist.to_owned(),
            pages: Singles::Unasked,
            held,
            ranked,
            reach: Default::default(),
        };
        Self {
            api,
            reading: Arc::new(tokio::sync::Mutex::new(reading)),
        }
    }

    /// The artist's records with the next page of their singles among
    /// them, newest first, and why that page did not come where the
    /// service failed on it. After the last page, or a failure, they are
    /// the same again, with no more to come.
    pub async fn next(&self) -> (Discography, Option<Error>) {
        let mut reading = self.reading.lock().await;
        let reading = &mut *reading;
        let failure = match reading.page(self.api.as_ref()).await {
            Ok(Some(page)) => {
                reading.reach.admit(&mut reading.held, page);
                None
            }
            Ok(None) => {
                reading.pages = Singles::Over;
                None
            }
            Err(e) => {
                tracing::warn!("the singles of the artist {}: {e:#}", reading.artist);
                reading.pages = Singles::Unasked;
                Some(cut_short("singles", e))
            }
        };
        (reading.records(), failure)
    }
}

impl Reading {
    /// The next page of the singles, none once they are over.
    async fn page(&mut self, api: &dyn MusicApi) -> anyhow::Result<Option<Vec<music::Album>>> {
        if matches!(self.pages, Singles::Unasked) {
            self.pages = match api.artist_releases(&self.artist).await? {
                Some(pages) => Singles::Coming(pages),
                None => Singles::Over,
            };
        }
        let Singles::Coming(pages) = &mut self.pages else {
            return Ok(None);
        };
        let page = pages.recv().await.transpose()?;
        Ok(page.map(|page| page.items))
    }

    fn records(&self) -> Discography {
        let more = matches!(self.pages, Singles::Coming(_));
        // While a page may come, the EPs and singles stop at the first
        // one a single of that page could go above, as Sonora's do: none
        // slides in over the card the cursor is on.
        let settled = match more {
            true => self.reach.settled(&self.held),
            false => self.held.len(),
        };
        let (albums, singles) = two_rows(&self.held, settled);
        Discography {
            albums,
            singles,
            more,
            more_tracks: more_songs(self.ranked, &self.held),
        }
    }
}

/// The accounts on one side of who follows whom around an account, read
/// a page at a time. Clones share the listing, so a view left and come
/// back to reads on from where it was.
#[derive(Clone)]
pub struct PeopleFeed {
    /// What it reads from, which tells whose refusals its own are.
    api: Arc<dyn MusicApi>,
    rest: Arc<tokio::sync::Mutex<Option<music::Pages<music::Follower>>>>,
    own_files: bool,
}

impl PeopleFeed {
    /// The next page that holds anyone, as cards that open them. No one
    /// once the listing is over, as it is after a failure.
    async fn page(&self) -> anyhow::Result<Vec<Card>> {
        let mut rest = self.rest.lock().await;
        let Some(pages) = rest.take() else {
            return Ok(Vec::new());
        };
        let (people, left) = logic::profile::next(pages).await?;
        *rest = left;
        let card = |person| person_card(person, self.own_files);
        Ok(people.into_iter().map(card).collect())
    }

    /// The page after those read, and why it did not come where the
    /// service failed on it: what is shown is then short of the rest.
    pub async fn next(&self) -> (Vec<Card>, Option<Error>) {
        match self.page().await {
            Ok(people) => (people, None),
            Err(e) => {
                tracing::warn!("a list of people: {e:#}");
                (Vec::new(), Some(cut_short("of the list", e)))
            }
        }
    }
}

/// Why a listing read a page at a time stopped before its end, said as
/// that: the service's own words name neither the list nor that what is
/// shown is not all of it. A sign-in it no longer takes stays one.
fn cut_short(what: &str, e: anyhow::Error) -> Error {
    match error(e) {
        Error::Other(why) => Error::Other(format!("no more {what}: {why}")),
        refused => refused,
    }
}

/// An account in a list of people: its picture, round as an artist's, and
/// its name. One that is an artist opens as that artist, as a service that
/// follows both in one list shows them, and names no account for `@`: what
/// it goes by in such a list is the artist's own id on Spotify.
fn person_card(person: music::Follower, own_files: bool) -> Card {
    let who = person.who;
    let (target, account) = match person.artist {
        Some(artist) => (Target::Artist(artist.to_string()), None),
        None => (Target::User(who.id.clone()), Some(who.id)),
    };
    Card {
        title: who.name,
        cover_url: who.avatar.filter(|address| drawable(address, own_files)),
        round: true,
        target: Some(target),
        account,
        ..Default::default()
    }
}

impl std::fmt::Debug for PeopleFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PeopleFeed")
    }
}

impl std::fmt::Debug for ReleaseFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReleaseFeed")
    }
}

/// How loud a song is along its length, each moment from 0 to 1, and the
/// comments its service pins along that, in the song's order.
#[derive(Debug, Clone, Default)]
pub struct Waveform {
    pub levels: Vec<f32>,
    pub pinned: Vec<music::Comment>,
}

/// How many comments a song's page shows, as Sonora's does, and how many
/// pages are read to find them: replies fill a page too, so the comments
/// to show may start on a later one.
const COMMENTS_SHOWN: usize = 3;
const COMMENT_PAGES: usize = 3;

/// One track's stretch of playback, from its start until it was left. A
/// pause or a seek in the middle stays inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Streamed {
    pub id: TrackId,
    /// What it was queued from.
    pub from: Option<Context>,
    pub started: SystemTime,
    pub ended: SystemTime,
    /// How long it actually played: pauses and the distance a seek jumped
    /// are not counted.
    pub played: Duration,
    /// The parts of it that were heard, in the order they were.
    pub parts: Vec<music::Stretch>,
    pub began: music::Cause,
    pub stopped: music::Cause,
    pub shuffle: bool,
}

pub struct Session {
    name: &'static str,
    /// Who signed in, as the service names them.
    profile: music::UserProfile,
    provider: Arc<dyn Provider>,
    api: Arc<dyn MusicApi>,
    /// What the service has beyond `api`.
    extras: Arc<dyn Extras>,
    playback: Arc<dyn music::PlaybackFactory>,
    /// Whether the library is what the user starred, or everything the
    /// service has -- a folder of files -- with the stars drawn on top.
    shape: music::Shape,
    /// What the service lets the user do beyond reading.
    features: music::Features,
    /// The lyrics the service keeps itself, made once for the session so
    /// that a source holding a client keeps it from one track to the next.
    lyrics: Option<Arc<dyn music::LyricsProvider>>,
    /// The files deleted since the session began. A folder of music is
    /// read once, as it is signed in to, and goes on listing them. Shared
    /// with the sessions the folder is read again into: see `rescanned`.
    deleted: Arc<std::sync::Mutex<std::collections::HashSet<TrackId>>>,
    /// Album and artist pages, and playlists, read while the cursor rested
    /// on a card of one, for the opening that follows.
    pages_ahead: Held<ArtistPage>,
    playlists_ahead: Held<Vec<Track>>,
    /// What the service lists under an album's songs, held as long as a
    /// page read ahead: an album opened again asks nothing.
    rails: Held<AlbumRail>,
    /// The artists similar to each artist opened of late, held as rails are.
    similar: Held<Vec<Artist>>,
    /// Every song of an artist as their service listed them, held as long
    /// too: some services answer a request for each album.
    songs: Held<Vec<music::Track>>,
    /// The records of the artists whose pages were opened last, the newest
    /// first, as those pages go on reading them: they date the favourites
    /// among an artist's songs without their page being read again.
    feeds: std::sync::Mutex<Vec<(String, ReleaseFeed)>>,
    /// What the playlists of the account's own hold.
    memberships: Memberships,
    /// The saved songs and albums as last read, which the home page's mix
    /// is made from.
    saved: Saved,
    /// How many times the home page was asked for: a mix that comes after
    /// a later reading began is not that reading's.
    home_reads: std::sync::atomic::AtomicU64,
    /// How many times the playlists filled from rules were asked for: what
    /// an older reading still finds is not told over a later one's.
    smart_reads: std::sync::atomic::AtomicU64,
}

/// The saved songs, albums and playlists as last read. Each is a walk of
/// the whole library on some services, and two walks of one list at once
/// can run into Apple Music's rate limit: a list is locked while it is
/// read, so the mix waits for a reading under way and takes what it read.
#[derive(Default)]
struct Saved {
    songs: tokio::sync::Mutex<Option<Vec<music::Track>>>,
    albums: tokio::sync::Mutex<Option<Vec<music::Album>>>,
    /// Every song and album of a library picked out of a bigger catalogue,
    /// Apple Music's, where those above are its favourites.
    all_songs: tokio::sync::Mutex<Option<Vec<music::Track>>>,
    all_albums: tokio::sync::Mutex<Option<Vec<music::Album>>>,
    playlists: tokio::sync::Mutex<Option<Vec<music::Playlist>>>,
    /// Whether a song was liked or unliked here since the songs were read.
    /// Said without waiting for a reading under way, which holds its list.
    hearted: std::sync::atomic::AtomicBool,
}

/// Those `gone` names out of `kept`, which is otherwise read again only as
/// its section is. A reading under way leaves them out by itself.
fn let_go<T>(kept: &tokio::sync::Mutex<Option<Vec<T>>>, gone: impl Fn(&T) -> bool) {
    if let Some(rows) = kept.try_lock().ok().as_mut().and_then(|kept| kept.as_mut()) {
        rows.retain(|row| !gone(row));
    }
}

/// What `read` gives, kept in `kept` for the mix and for a search.
async fn read_and_kept<T: Clone>(
    kept: &tokio::sync::Mutex<Option<Vec<T>>>,
    read: impl Future<Output = anyhow::Result<Vec<T>>>,
) -> anyhow::Result<Vec<T>> {
    let mut kept = kept.lock().await;
    let read = read.await?;
    *kept = Some(read.clone());
    Ok(read)
}

/// What `kept` holds, or else what `read` gives, kept from then on. None
/// for a list that cannot be read, which is said in the log.
async fn kept_or_read<T: Clone>(
    kept: &tokio::sync::Mutex<Option<Vec<T>>>,
    read: impl Future<Output = anyhow::Result<Vec<T>>>,
) -> Option<Vec<T>> {
    let mut kept = kept.lock().await;
    if kept.is_some() {
        return kept.clone();
    }
    match read.await {
        Ok(read) => Some(kept.insert(read).clone()),
        Err(why) => {
            let why = music::redact(&format!("{why:#}")).into_owned();
            tracing::warn!("the library cannot be read: {why}");
            None
        }
    }
}

/// The songs each playlist read for them holds, by the playlist's id.
#[derive(Default)]
struct Memberships {
    known: std::sync::Mutex<Known>,
    /// Held over a reading, so a second asked for meanwhile finds what the
    /// first read.
    reading: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Known {
    tracks: HashMap<String, HashSet<music::TrackId>>,
    /// How many changes were made to a playlist so far: what was read
    /// across one may be from before it.
    changes: u64,
}

impl Memberships {
    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        self.known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The playlist `uuid` changed: what it holds is read again.
    fn forget(&self, uuid: &str) {
        let mut known = self.known();
        known.tracks.remove(uuid);
        known.changes += 1;
    }
}

/// How many readings of the favourites have been asked for, by every
/// session the app has had: one from a service signed out of is older than
/// any of the next one's.
static READINGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The shell's state derives `Debug`; a session prints as its service.
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl Session {
    /// What `provider` signed in to.
    pub fn open(provider: Arc<dyn Provider>, session: ProviderSession) -> Self {
        Self {
            name: provider.label(),
            profile: session.profile,
            extras: super::extras_for(provider.slug(), &session.api),
            api: session.api,
            playback: session.playback,
            shape: session.shape,
            features: session.features,
            lyrics: provider.own_lyrics(),
            provider,
            deleted: Default::default(),
            pages_ahead: Default::default(),
            playlists_ahead: Default::default(),
            rails: Default::default(),
            similar: Default::default(),
            songs: Default::default(),
            feeds: Default::default(),
            memberships: Default::default(),
            saved: Default::default(),
            home_reads: Default::default(),
            smart_reads: Default::default(),
        }
    }

    /// Whether the service keeps a playlist of the user's own in an order
    /// they choose.
    pub fn can_reorder(&self) -> bool {
        self.features.has::<dyn PlaylistOrder>()
    }

    /// What the service offers as `T`, or, where it has no such thing,
    /// `lacking` as the error a request for it fails with.
    fn feature<T: music::Feature + ?Sized>(&self, lacking: &str) -> Result<Arc<T>> {
        self.features
            .get::<T>()
            .ok_or_else(|| Error::Other(lacking.to_owned()))
    }

    /// Whether the library is the whole catalogue rather than the stars.
    pub fn whole(&self) -> bool {
        self.shape.is_catalog()
    }

    /// A session on a service with nothing behind it, for tests and
    /// examples: every request fails, and nothing touches the network.
    #[doc(hidden)]
    pub fn sample() -> Arc<Self> {
        use super::sample::Sample;
        Arc::new(Self::open(Arc::new(Sample::default()), Sample::session()))
    }

    /// The same, answering from `shelf` and writing its edits down there.
    #[doc(hidden)]
    pub fn sample_with(shelf: Arc<super::Shelf>) -> Arc<Self> {
        use super::sample::Sample;
        let provider = Arc::new(Sample::over(Arc::clone(&shelf)));
        Arc::new(Self::open(provider, Sample::shelved(shelf)))
    }

    /// A service that keeps the sign-in to `shelf`, for what a launch makes
    /// of it.
    #[doc(hidden)]
    pub fn sample_kept(shelf: Arc<super::Shelf>) -> Arc<dyn Provider> {
        Arc::new(super::sample::Sample::over(shelf))
    }

    /// The same, signed in through `provider`, for what a session takes
    /// from the provider itself.
    #[doc(hidden)]
    pub fn sample_on(provider: Arc<dyn Provider>) -> Arc<Self> {
        Arc::new(Self::open(provider, super::sample::Sample::session()))
    }

    /// The same, on a service that keeps playlists in its own order.
    #[doc(hidden)]
    pub fn sample_in_fixed_order() -> Arc<Self> {
        use super::sample::Sample;
        let session = Sample::offering(false, true);
        Arc::new(Self::open(Arc::new(Sample::default()), session))
    }

    /// The same, on a service that serves what it has, with no levels
    /// to choose from.
    #[doc(hidden)]
    pub fn sample_without_levels() -> Arc<Self> {
        use super::sample::Sample;
        Arc::new(Self::open(Arc::new(Sample::default()), Sample::levelless()))
    }

    /// The same, building links to its items or not, and with or without
    /// a server that makes one on request.
    #[doc(hidden)]
    pub fn sample_sharing(links: bool, server: bool) -> Arc<Self> {
        use super::sample::Sample;
        let session = Sample::sharing(links, server);
        Arc::new(Self::open(Arc::new(Sample::default()), session))
    }

    /// The same, with links, on a public streaming service that names its
    /// own `ids` beside a song's page.
    #[doc(hidden)]
    pub fn sample_public(ids: music::features::ServiceIds) -> Arc<Self> {
        use super::sample::Sample;
        Arc::new(Self::open(
            Arc::new(Sample::streaming()),
            Sample::public(ids),
        ))
    }

    /// The same, on a public streaming service answering from `shelf`.
    #[doc(hidden)]
    pub fn sample_streaming(shelf: Arc<super::Shelf>) -> Arc<Self> {
        use super::sample::Sample;
        let provider = Arc::new(Sample::streaming());
        Arc::new(Self::open(provider, Sample::shelved(shelf)))
    }

    /// The same, on a service with no radio at all.
    #[doc(hidden)]
    pub fn sample_without_radio() -> Arc<Self> {
        use super::sample::Sample;
        let session = Sample::offering(true, false);
        Arc::new(Self::open(Arc::new(Sample::default()), session))
    }

    /// Where the service lists its songs page, or a playlist the listener
    /// fills by hand, in the order the songs were added and dates none of
    /// them, which end is the newest.
    pub fn arrival(&self, playlist: bool) -> Option<music::Arrival> {
        use music::features::{PlaylistArrival, SongArrival};
        match playlist {
            true => self.features.get::<PlaylistArrival>().map(|a| a.0),
            false => self.features.get::<SongArrival>().map(|a| a.0),
        }
    }

    /// The level the service serves for the quality setting, as Sonora
    /// picks it out of the ones it streams at, through its player or as it
    /// signed in: two settings it serves alike ask for the same, so going
    /// from one to the other fetches nothing again. A service with none
    /// serves what it has, and is asked for it the same way each time.
    pub fn serves(&self, setting: crate::domain::Quality) -> music::Quality {
        use crate::domain::Quality;
        use music::features::Qualities;
        let levels = self.playback.qualities();
        let levels = levels.or_else(|| self.features.get::<Qualities>().map(|q| q.0));
        let wanted = match setting {
            Quality::HiResLossless => music::Quality::HiRes,
            Quality::Lossless => music::Quality::Lossless,
            Quality::High => music::Quality::High,
            Quality::Low => music::Quality::Low,
        };
        match levels {
            Some(levels) if !levels.is_empty() => wanted.within(levels),
            _ => music::Quality::default(),
        }
    }

    /// Whether playlists can be read from M3U files and written to them,
    /// as a folder of music's can.
    pub fn keeps_playlist_files(&self) -> bool {
        self.features.has::<dyn PlaylistFiles>()
    }

    /// Whether the tracks are files the listener can delete, as a folder
    /// of music's are.
    pub fn deletes_files(&self) -> bool {
        self.features.has::<dyn FileDeletion>()
    }

    /// Where the file of `id` is, as the id of a track in a folder of music
    /// spells it.
    pub fn file_of(id: &TrackId) -> &str {
        id.0.trim_start_matches(music::LOCAL_TRACK_PREFIX)
    }

    /// `tracks` without the files deleted since the session began.
    fn on_disk(&self, mut tracks: Vec<Track>) -> Vec<Track> {
        let deleted = self.deleted.lock().unwrap_or_else(|e| e.into_inner());
        tracks.retain(|t| !deleted.contains(&t.id));
        tracks
    }

    /// `sections` without the files deleted since the session began. A
    /// row they alone filled is then left out as any empty one is.
    fn items_on_disk(&self, mut sections: Vec<GenreSection>) -> Vec<GenreSection> {
        let deleted = self.deleted.lock().unwrap_or_else(|e| e.into_inner());
        let gone = |t: &music::Track| {
            let id = track_id(t.id.clone().unwrap_or_default());
            deleted.contains(&id)
        };
        for section in &mut sections {
            section
                .items
                .retain(|item| !matches!(item, GenreItem::Track(t) if gone(t)));
        }
        sections
    }

    /// Whether a track, or a whole collection, can start a radio.
    pub fn has_radio(&self) -> bool {
        self.features.has::<dyn Radio>()
    }

    /// Whether smart shuffle has songs to mix in here: the service
    /// recommends some for a playlist, or has a radio to draw them from.
    pub fn recommends(&self) -> bool {
        logic::smart::offered(&self.features)
    }

    /// Songs for smart shuffle to mix into `mixed`, drawn `from` where the
    /// ones before left off, and where the next are drawn from: none once
    /// the service has no more. Drawn as Sonora draws them.
    pub async fn recommendations(
        &self,
        mixed: &logic::smart::Mixed,
        from: logic::smart::Source,
        skip_ai: bool,
    ) -> Result<(Vec<Track>, Option<logic::smart::Source>)> {
        let features = &self.features;
        let (mut tracks, next) = logic::smart::draw(self.api.as_ref(), features, mixed, from)
            .await
            .map_err(error)?;
        if let Some(marks) = self.marks(skip_ai) {
            drop_marked(marks.as_ref(), &mut tracks).await;
        }
        let playable = tracks.into_iter().filter(|t| t.playable);
        Ok((self.tracks(playable), next))
    }

    /// What the service is called, for the log and the status line.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The account's short name: the service's own for its first account,
    /// with a suffix for a further one of a service that keeps several.
    pub fn slug(&self) -> &'static str {
        self.provider.slug()
    }

    /// The service this account is one of: the same as the slug, but for a
    /// second account of a service that keeps several, whose slug carries
    /// a suffix that this does not.
    pub fn kind(&self) -> &'static str {
        self.provider.kind()
    }

    /// The service this account is one of, as the config names it.
    pub fn service(&self) -> Option<crate::config::ProviderKind> {
        crate::config::ProviderKind::of_slug(self.kind())
    }

    /// The server and the user signed in to, as the sign-in is kept, on a
    /// server of the listener's own.
    pub fn connection(&self) -> Option<music::Connection> {
        self.provider.connection()
    }

    /// Which of the listener's servers the kept sign-in is to, by its
    /// address, or on Plex by its name.
    pub fn location(&self) -> Option<String> {
        self.provider.location()
    }

    /// The service, the server and the account signed in to, as one name:
    /// what a queue kept between runs is of, as its ids name nothing, or
    /// another song, on any other.
    pub fn signed_in_as(&self) -> String {
        let server = self.location().unwrap_or_default();
        format!("{} {} {server}", self.slug(), self.profile.id)
    }

    /// The lyrics the service keeps itself, where it has any.
    pub fn lyrics(&self) -> Option<Arc<dyn music::LyricsProvider>> {
        self.lyrics.clone()
    }

    /// Who the listener is to the others in a Sonora Session: their name
    /// and picture. A picture only this account can fetch, as a server of
    /// the listener's own hands out with its credentials, is left out.
    pub fn me(&self) -> (String, Option<String>) {
        let picture = self.profile.avatar.clone().filter(|_| self.public_art());
        (self.profile.display_name.clone(), picture)
    }

    /// What a status calls listening to this service: its name, or what
    /// a folder of the listener's own files is.
    pub fn listening_to(&self) -> &'static str {
        self.provider.listening_to()
    }

    /// Whether anyone can fetch the service's covers, so they may go to
    /// the others in a Sonora Session.
    pub fn public_art(&self) -> bool {
        self.provider.public_art()
    }

    /// The songs this service listed, as the app keeps them.
    fn tracks(&self, listed: impl IntoIterator<Item = music::Track>) -> Vec<Track> {
        let mut tracks: Vec<Track> = listed.into_iter().map(track).collect();
        self.mark_art(&mut tracks);
        tracks
    }

    /// Marks each of `tracks`, read from this service, with whether its
    /// cover may go to others. As they are read, and not as they play or are
    /// told of: by then another service may be the one signed in to.
    fn mark_art<'a>(&self, tracks: impl IntoIterator<Item = &'a mut Track>) {
        let private = !self.public_art();
        for track in tracks {
            track.private_art = private;
        }
    }

    /// The rows of a page this service gave, its songs marked as those of
    /// any of its lists.
    fn rows(&self, sections: Vec<GenreSection>) -> Home {
        let mut home = rows(sections);
        let cards = home.rows.iter_mut().flat_map(|row| &mut row.cards);
        self.mark_art(cards.filter_map(|card| match &mut card.target {
            Some(Target::Track(track)) => Some(&mut **track),
            _ => None,
        }));
        home
    }

    /// Looks for the songs of a Sonora Session on this service.
    pub async fn find_for_session(
        &self,
        wanted: Vec<crate::listening::Wanted>,
    ) -> Vec<(crate::listening::Wanted, crate::listening::Found)> {
        let isrc = self.features.get::<dyn music::features::IsrcLookup>();
        let api = Arc::clone(&self.api);
        crate::listening::matches::find(wanted, self.kind(), api, isrc).await
    }

    /// The engine that plays this session's tracks.
    pub fn playback(&self) -> Arc<dyn music::PlaybackFactory> {
        self.playback.clone()
    }

    /// Whether the service has a player of its own to play through, which
    /// shows the queue to the account's other apps: Spotify's Soloist.
    pub fn shares_queue(&self) -> bool {
        self.provider.soloist()
    }

    /// The tracks a station built on `seed` plays, for the radio key and
    /// autoplay, without the songs the service marks as made by AI where
    /// `skip_ai` asks for that. A service without radio answers with an
    /// error naming it.
    pub async fn track_radio(&self, seed: &TrackId, skip_ai: bool) -> Result<Vec<Track>> {
        let radio = self.feature::<dyn Radio>(NO_RADIO)?;
        let radio = radio.as_ref();
        let stretch =
            |from: Option<String>| async move { radio.track_radio(&seed.0, from.as_deref()).await };
        let marks = self.marks(skip_ai);
        let (tracks, _) = sifted(marks.as_deref(), None, stretch)
            .await
            .map_err(error)?;
        // A station is what plays, as Sonora keeps it, each song once.
        let playable = tracks.into_iter().filter(|t| t.playable).collect();
        Ok(self.tracks(unrepeated(playable, &[])))
    }

    /// What listeners made of the song `id`: its counts, who of the
    /// people followed liked it and who played it the most. Each is its
    /// own read, and one that fails leaves its part out.
    pub async fn audience(&self, id: &TrackId) -> crate::library::Audience {
        let (notes, likers, fans) = tokio::join!(
            self.api.track_notes(&id.0),
            self.api.followed_likers(&id.0),
            self.api.fans(&id.0)
        );
        let read = |what: &str, error: anyhow::Error| {
            tracing::warn!("no {what} for {}: {error:#}", id.0);
        };
        super::song::audience(
            notes.map_err(|e| read("counts", e)).unwrap_or_default(),
            likers.map_err(|e| read("likers", e)).unwrap_or_default(),
            fans.map_err(|e| read("fans", e)).unwrap_or_default(),
            self.keeps_accounts(),
        )
    }

    /// The songs a song's page offers after it, Sonora's "More like
    /// this": the start of the station built on `seed`, without the song
    /// itself.
    pub async fn songs_like(&self, seed: &Track, skip_ai: bool) -> Result<Vec<Track>> {
        let mut tracks = self.track_radio(&seed.id, skip_ai).await?;
        let own = shared_track(seed);
        tracks.retain(|track| track.id != seed.id && !repeats(&own, &shared_track(track)));
        tracks.truncate(SONGS_LIKE);
        Ok(tracks)
    }

    /// The radio `R` opens on `seed`: its tracks and, where the service
    /// keeps the station as a playlist, that playlist. Named, it is listed
    /// as the playlist is, so what `F` saves is what is on screen; a name
    /// that fails, or names nothing left to play, leaves the plain station.
    /// Either is without the songs made by AI where `skip_ai` asks for it,
    /// though `F` still saves the service's playlist with them: played
    /// again, the queue leaves them out.
    pub async fn radio(
        &self,
        seed: &TrackId,
        skip_ai: bool,
    ) -> Result<(Vec<Track>, Option<String>)> {
        match self.named_radio(seed, skip_ai).await {
            Ok(Some((tracks, playlist))) => return Ok((tracks, Some(playlist))),
            Ok(None) => {}
            Err(error) => tracing::warn!("the radio has no playlist to save: {error:#}"),
        }
        Ok((self.track_radio(seed, skip_ai).await?, None))
    }

    /// The service's marks of songs made by AI, where `skip_ai` asks for
    /// what they mark to be left out.
    fn marks(&self, skip_ai: bool) -> Option<Arc<dyn AiMarks>> {
        skip_ai
            .then(|| self.features.get::<dyn AiMarks>())
            .flatten()
    }

    /// The radio `R` opens on a whole album, playlist or artist: the
    /// service's own where it builds one, else blended from the radios of
    /// a few of its songs, as Sonora does.
    pub async fn collection_radio(
        &self,
        seed: music::RadioSeed,
        id: &str,
        skip_ai: bool,
    ) -> Result<Vec<Track>> {
        let radio = self.feature::<dyn Radio>(NO_RADIO)?;
        let native = self.features.get::<dyn CollectionRadio>();
        let (api, radio, native) = (self.api.as_ref(), radio.as_ref(), native.as_deref());
        let stretch = |from: Option<Next>| async move {
            logic::station::collection_radio(api, radio, native, seed, id, from.as_ref()).await
        };
        self.listed_station(skip_ai, stretch).await
    }

    /// The songs a station of the service's own plays, as Apple Music
    /// keeps them, read as `R` reads a collection's radio: what follows
    /// once they are played is autoplay's.
    pub async fn station(&self, id: &str, skip_ai: bool) -> Result<Vec<Track>> {
        let stations = self.feature::<dyn Stations>(NO_OWN_STATIONS)?;
        let stations = stations.as_ref();
        let stretch = |from: Option<Next>| async move {
            let from = from.as_ref().and_then(Next::provider);
            let (tracks, next) = stations.stretch(id, from).await?;
            Ok((tracks, next.map(Next::Provider)))
        };
        self.listed_station(skip_ai, stretch).await
    }

    /// A station from its start, without the songs made by AI where
    /// `skip_ai` asks for it, and topped up with its next stretch while
    /// too short for a list.
    async fn listed_station<F, Fut>(&self, skip_ai: bool, stretch: F) -> Result<Vec<Track>>
    where
        F: Fn(Option<Next>) -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<(Vec<music::Track>, Option<Next>)>>,
    {
        let marks = self.marks(skip_ai);
        let marks = marks.as_deref();
        let (tracks, next) = sifted(marks, None, &stretch).await.map_err(error)?;
        let tracks = topped_up(tracks, next, |from| sifted(marks, Some(from), &stretch)).await;
        Ok(self.tracks(tracks))
    }
}

/// What a list played from is, as the queue keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Context {
    /// An album or a playlist, which a service's player is told the queue
    /// plays within.
    Collection(#[serde(with = "KeptCollection")] music::connect::Collection),
    /// A station of the service's own, which no player plays within.
    Station(String),
}

/// How the file of the queue holds the crate's type, which has no form of
/// its own there.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(remote = "music::connect::Collection")]
enum KeptCollection {
    Album(String),
    Playlist(String),
    Saved,
    Radio(String),
    CollectionRadio(music::RadioSeed, String),
}

impl Context {
    /// The album or playlist, for a service's player.
    pub fn collection(&self) -> Option<&music::connect::Collection> {
        match self {
            Context::Collection(collection) => Some(collection),
            Context::Station(_) => None,
        }
    }

    /// What a service files a play under: a playlist or a station.
    fn played_from(&self) -> Option<music::PlayedFrom<'_>> {
        match self {
            Context::Collection(music::connect::Collection::Playlist(id)) => {
                Some(music::PlayedFrom::Playlist(id))
            }
            Context::Station(id) => Some(music::PlayedFrom::Station(id)),
            Context::Collection(_) => None,
        }
    }
}

/// What a radio asked of a service without one fails with.
pub const NO_RADIO: &str = "the service has no radio";

/// What a station asked of a service without its own fails with.
const NO_OWN_STATIONS: &str = "the service plays no stations of its own";

/// What asking a service that marks no songs made by AI fails with.
const NO_AI_MARKS: &str = "the service marks no songs made by AI";

/// How many songs a song's page offers after its own, as Sonora's does.
const SONGS_LIKE: usize = 15;

/// How many more stretches a radio reads past one the marks of AI music
/// left empty, as Sonora's station does, before it gives up.
const MARKED_STRETCHES: usize = 3;

/// The stretch of a station that `stretch` reads from `from`, without the
/// songs `marks`, where given, says are made by AI. A stretch left empty
/// moves on to the next, `MARKED_STRETCHES` more at most.
async fn sifted<N, F, Fut>(
    marks: Option<&dyn AiMarks>,
    from: Option<N>,
    stretch: F,
) -> anyhow::Result<(Vec<music::Track>, Option<N>)>
where
    F: Fn(Option<N>) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<(Vec<music::Track>, Option<N>)>>,
{
    let (mut tracks, mut next) = stretch(from).await?;
    let Some(marks) = marks else {
        return Ok((tracks, next));
    };
    drop_marked(marks, &mut tracks).await;
    for _ in 0..MARKED_STRETCHES {
        let Some(from) = next.take_if(|_| tracks.is_empty()) else {
            break;
        };
        (tracks, next) = stretch(Some(from)).await?;
        drop_marked(marks, &mut tracks).await;
    }
    Ok((tracks, next))
}

/// Leaves out of `tracks` the ones `marks` says are made by AI. A service
/// that cannot answer leaves them all, since a failed ask is no reason to
/// stop the music.
async fn drop_marked(marks: &dyn AiMarks, tracks: &mut Vec<music::Track>) {
    match ask(marks, tracks).await {
        Ok(marked) => tracks.retain(|t| t.id.as_ref().is_none_or(|id| !marked.contains(id))),
        Err(e) => tracing::warn!("the service did not say which songs are made by AI: {e:#}"),
    }
}

/// How long the service may take to say which songs are made by AI, as
/// Sonora waits: a stalled lookup gives up and the music plays unsifted.
const ASK_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a read ahead may take before it is given up: the card rested
/// on next waits for it to end.
const PATIENCE: Duration = Duration::from_secs(20);

/// The ids of those `tracks` that `marks` says are made by AI, failing
/// when the service takes longer than `ASK_TIMEOUT` to answer.
async fn ask(marks: &dyn AiMarks, tracks: &[music::Track]) -> anyhow::Result<Vec<music::TrackId>> {
    tokio::time::timeout(ASK_TIMEOUT, marks.made_by_ai(tracks))
        .await
        .map_err(|_| anyhow::anyhow!("the service took too long to mark songs made by AI"))?
}

/// A station's first stretch, with the next one after it when it is too
/// short to open as a list: a blended radio opens with one song alone, for
/// a queue that asks for more as it plays, where `R` opens a page of it.
/// A next stretch that fails leaves the first to play. Only what plays is
/// kept, as Sonora keeps it: a service's own radio can list songs it will
/// not stream, and a station is what plays.
async fn topped_up<F, Fut>(
    mut tracks: Vec<music::Track>,
    next: Option<Next>,
    more: F,
) -> Vec<music::Track>
where
    F: FnOnce(Next) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<(Vec<music::Track>, Option<Next>)>>,
{
    tracks.retain(|track| track.playable);
    let Some(from) = next.filter(|_| tracks.len() < logic::station::LOOKAHEAD) else {
        return unrepeated(tracks, &[]);
    };
    match more(from).await {
        Ok((mut after, _)) => {
            let heard = tracks.iter().filter_map(|t| t.id.clone()).collect();
            logic::station::unheard(&mut after, &heard);
            tracks.extend(after);
        }
        Err(e) => tracing::warn!("the radio's next stretch did not come: {e:#}"),
    }
    unrepeated(tracks, &[])
}

/// What a service whose playlists are not files says when asked for one.
pub const NO_PLAYLIST_FILES: &str = "this service keeps no playlists in files";

/// What deleting a track's file asks of a service whose tracks are none.
pub const NO_FILE_DELETION: &str = "this service keeps no tracks in files";

/// What a service whose tracks are no files says to an edit of their tags.
pub const NO_TAG_EDITING: &str = "this service keeps no tags in files";
const NO_STATIONS: &str = "this service keeps no radio stations";
pub const NO_SMART_PLAYLISTS: &str = "this service fills no playlist from rules";
pub const NO_PLAYLIST_COVERS: &str = "this service keeps no playlist covers";
pub const NO_RELEASES: &str = "this service lists no new releases";
/// What opening an account's page says on a service that keeps none.
pub const NO_ACCOUNTS: &str = "this service keeps no account pages";
pub const NO_ACCOUNT_FOLLOWS: &str = "this service takes no follow of an account";
pub const NO_PEOPLE: &str = "this service lists no followers";
pub const NO_PINS: &str = "this service pins nothing";
pub const NO_FOLDER_EDITS: &str = "this service keeps no playlist folders";
const NO_PICKS: &str = "this service keeps no page of editors' picks";
const NO_SHELF_PAGES: &str = "this service shows no shelf in full";

/// How many artists one call asks about, and how many calls are under way
/// at once: as Sonora asks, which keeps a long list of followed artists
/// within what the services answer without refusing.
const ARTISTS_A_CALL: usize = 8;
const CALLS_AT_ONCE: usize = 2;

/// A pin as what it pins, when it is one this library lists.
fn pinned_as(pin: music::PinTarget) -> Option<Favourable> {
    let id = pin.id.to_string();
    match pin.kind {
        music::PinTargetKind::Playlist => Some(Favourable::Playlist(id)),
        music::PinTargetKind::Album => Some(Favourable::Album(id)),
        music::PinTargetKind::Artist => Some(Favourable::Artist(id)),
        _ => None,
    }
}

/// sonora reports with `anyhow`; the shell matches on `Error`. The one
/// case it tells apart, a session the service no longer accepts, is what
/// sonora calls a credentials failure: the cause of an error, or the
/// context Spotify's crate puts over its own.
fn error(error: anyhow::Error) -> Error {
    match refused(&error) {
        true => Error::Unauthorized,
        false => Error::Other(format!("{error:#}")),
    }
}

fn refused(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<music::SignInFailure>(),
        Some(music::SignInFailure(music::SignInProblem::Credentials))
    )
}

/// The ids a favourites listing holds, or none, with a word in the log,
/// where it failed.
fn ids<T, I>(kind: &str, listed: anyhow::Result<Vec<T>>, id: impl Fn(T) -> I) -> Option<Vec<I>> {
    listed
        .inspect_err(|e| tracing::warn!("no favourite {kind}: {e:#}"))
        .ok()
        .map(|items| items.into_iter().map(id).collect())
}

/// How long a song's credits are waited for, as Sonora waits: a service
/// can take its time over them, and the page shows without.
const CREDITS_DEADLINE: Duration = Duration::from_secs(10);

/// How long a search waits for the stations the server keeps, as the songs
/// it found are not to wait on them.
const STATIONS_DEADLINE: Duration = Duration::from_secs(3);

/// The credited artists who have a page to open: a credit with no id
/// names someone without one, and so does a video channel's, as YouTube
/// credits a fan upload.
fn credits(refs: &[music::ArtistRef]) -> Vec<Credit> {
    refs.iter()
        .filter(|a| !a.channel)
        .filter_map(|a| {
            Some(Credit {
                id: a.id.as_ref()?.to_string(),
                name: a.name.clone(),
            })
        })
        .collect()
}

/// A song as the service lists it. Its cover counts as one no one else may
/// fetch until the session it was read on says otherwise: see `mark_art`.
pub(super) fn track(t: music::Track) -> Track {
    let artists = credits(&t.artist_refs);
    Track {
        id: track_id(t.id.unwrap_or_default()),
        title: t.name,
        artist: t.artists.to_string(),
        album: t.album.to_string(),
        duration: t.duration,
        cover: t.cover.as_deref().map(str::to_owned),
        private_art: true,
        tags: t.meta.tags.clone(),
        added: t.added_at.map(iso_time),
        explicit: t.explicit,
        ai: t.meta.ai,
        unavailable: !t.playable,
        released: t.release_date,
        album_id: t.album_id.as_ref().map(ToString::to_string),
        artists,
        credited: t
            .artist_refs
            .iter()
            .map(|a| a.name.clone())
            .filter(|name| !name.is_empty())
            .collect(),
        channels: t
            .artist_refs
            .iter()
            .filter(|a| a.channel)
            .filter_map(|a| Some(a.id.as_ref()?.to_string()))
            .collect(),
        isrc: t.meta.isrc.clone(),
        track_number: (t.track_number > 0).then_some(t.track_number),
        disc_number: (t.disc_number > 0).then_some(t.disc_number),
        album_artist: t.album_artist.to_string(),
        genres: t.genres,
        added_by: (t.meta.added_by.as_ref())
            .map(|by| by.name.clone())
            .filter(|name| !name.is_empty()),
        plays: t.meta.playcount,
        service: None,
        musicbrainz: crate::domain::MusicBrainz {
            release: t.meta.musicbrainz.release.clone(),
            group: t.meta.musicbrainz.group.clone(),
        },
    }
}

/// An artist by name, with the page `id` opens where there is one.
fn credit(name: &str, id: Option<&str>) -> music::ArtistRef {
    music::ArtistRef {
        name: name.to_owned(),
        id: id.map(music::ItemId::provider),
        ..Default::default()
    }
}

/// The track as sonora's marks of AI music read it: the service's id, the
/// album, when it came out, TIDAL's own mark and every credit, artist,
/// channel or name alone, as the listing gave them.
fn asked(track: &Track) -> music::Track {
    let artists = track.artists.iter().map(|a| credit(&a.name, Some(&a.id)));
    let channels = track.channels.iter().map(|id| credit("", Some(id)));
    let names = track.credited.iter().map(|name| credit(name, None));
    let mut asked = music::Track {
        id: Some(music::TrackId::from(track.id.0.as_str())),
        album_id: track.album_id.as_deref().map(music::ItemId::provider),
        release_date: track.released,
        // The names first, in the order credited: who a song is by is read
        // off the first, and the main artist may have no page.
        artist_refs: names.chain(artists).chain(channels).collect(),
        ..Default::default()
    };
    asked.meta.edit(|meta| meta.ai = track.ai);
    asked
}

/// The artists of `track` as a service lists them: each credited once, in
/// order, with the page or the channel of those that have one. The members
/// of a Session draw this list and scrobble it. A history from before every
/// name was kept has only those with a page.
fn credited_artists(track: &Track) -> Arc<[music::ArtistRef]> {
    let pages = track.artists.iter();
    if track.credited.is_empty() {
        return pages.map(|a| credit(&a.name, Some(&a.id))).collect();
    }
    let mut pages: Vec<_> = pages.collect();
    let names = track.credited.iter().map(|name| {
        let at = pages.iter().position(|page| page.name == *name);
        let page = at.map(|at| pages.remove(at));
        credit(name, page.map(|page| &*page.id))
    });
    let mut artists: Vec<_> = names.collect();
    // A channel is kept apart from its name. Where there are as many as
    // names without a page, they are those names', in the same order.
    let pageless: Vec<_> = artists.iter_mut().filter(|a| a.id.is_none()).collect();
    if pageless.len() == track.channels.len() {
        for (artist, id) in pageless.into_iter().zip(&track.channels) {
            artist.id = Some(music::ItemId::provider(id));
            artist.channel = true;
        }
    }
    artists.into()
}

/// Those of `tracks` that are no song `held`, nor one earlier among them,
/// under another id. A service gives a song an id on each release it is on:
/// the single is the song of the album too, as Sonora tells them. Its clean
/// version is another one, as it plays where the explicit one may not.
///
/// A server may answer a radio with any number of songs: each is compared
/// with those of its own title alone, as two songs of different titles are
/// never one, and with the first `MOST_NAMESAKES` of them at most.
pub fn unrepeated(mut tracks: Vec<music::Track>, held: &[music::Track]) -> Vec<music::Track> {
    let titles = tracks.iter().map(music::song_key);
    let mut namesakes: HashMap<_, Vec<_>> = titles.map(|title| (title, Vec::new())).collect();
    for song in held {
        let known = namesakes.get_mut(&music::song_key(song));
        if let Some(known) = known.filter(|known| known.len() < MOST_NAMESAKES) {
            known.push(song.clone());
        }
    }
    tracks.retain(|track| {
        let known = namesakes.entry(music::song_key(track)).or_default();
        let fresh = !known.iter().any(|song| repeats(song, track));
        if fresh && known.len() < MOST_NAMESAKES {
            known.push(track.clone());
        }
        fresh
    });
    tracks
}

/// The most songs of one title another is compared with, as in Sonora.
const MOST_NAMESAKES: usize = 100;

fn repeats(one: &music::Track, other: &music::Track) -> bool {
    one.explicit == other.explicit && music::same_song(one, other) && one.shares_artist(other)
}

/// The track as a Sonora Session hands it to the others: what lets them
/// find it on their own service and show it, but for a cover on a server
/// of the listener's own.
pub fn shared_track(track: &Track) -> music::Track {
    let mut shared = asked(track);
    shared.artist_refs = credited_artists(track);
    shared.name = track.title.clone();
    shared.artists = track.artist.as_str().into();
    shared.album = track.album.as_str().into();
    shared.duration = track.duration;
    let cover = track.cover.as_deref().filter(|_| !track.private_art);
    shared.cover = cover.map(Into::into);
    shared.explicit = track.explicit;
    shared.playable = !track.unavailable;
    shared.meta.edit(|meta| {
        meta.isrc = track.isrc.clone();
        meta.musicbrainz = music::MusicBrainzRelease {
            release: track.musicbrainz.release.clone(),
            group: track.musicbrainz.group.clone(),
        };
    });
    shared
}

/// A track a Sonora Session handed over, as the app keeps it: with a cover
/// anyone may fetch, as any other was taken off it on its way here, and
/// with no release named, which only the tags of a file of the listener's
/// own do: another's word for it would choose the cover the status shows.
pub fn session_track(track: music::Track) -> Track {
    Track {
        private_art: false,
        musicbrainz: Default::default(),
        ..self::track(track)
    }
}

/// sonora's id as the shell keeps it: its text form, which is also what
/// every request to the service names a track by. An id a server writes
/// that reads back as a file or a station is none: the app would open the
/// path or the address the server put in it.
fn track_id(id: music::TrackId) -> TrackId {
    let local = |text: &str| music::TrackId::from(text).plays_locally();
    TrackId(match id.provider().is_some_and(local) {
        true => String::new(),
        false => id.to_string(),
    })
}

fn album(a: music::Album) -> Album {
    Album {
        id: a.id.to_string(),
        artists: credits(&a.artist_refs),
        title: a.name,
        artist: a.artists,
        year: (a.year != 0).then(|| a.year.to_string()),
        cover: a.cover,
        track_count: a.track_count,
        explicit: a.explicit,
        released: a.release_date,
        added: a.added_at.map(iso_time),
    }
}

/// What an artist's new releases are read as: the releases and whether
/// there are older ones, or why they could not be read.
pub(super) type Answer = std::result::Result<(music::ArtistCatalogue, bool), String>;

/// One answer for each of the `asked` artists of a call, in their order:
/// a call that failed fails them all, and those it left out are failed too.
/// A sign-in the service no longer takes is the session's, not an
/// artist's: told as such, it signs out.
fn answered(
    asked: usize,
    read: anyhow::Result<Vec<anyhow::Result<(music::ArtistCatalogue, bool)>>>,
) -> Result<Vec<Answer>> {
    let refusal = match &read {
        Ok(answers) => answers.iter().any(|a| a.as_ref().is_err_and(refused)),
        Err(e) => refused(e),
    };
    if refusal {
        return Err(Error::Unauthorized);
    }
    let answers = match read {
        Ok(answers) => answers
            .into_iter()
            .map(|a| a.map_err(|e| format!("{e:#}")))
            .collect(),
        Err(e) => vec![Err(format!("{e:#}")); asked],
    };
    let unanswered = asked.saturating_sub(answers.len());
    let missing = std::iter::repeat_n(
        Err("the service gave no answer for this artist".into()),
        unanswered,
    );
    Ok(answers.into_iter().take(asked).chain(missing).collect())
}

/// What an artist's answer holds: each record with a full day, credited
/// to the artist, page included, when the service names no one, as its
/// own listing of an artist leaves them out.
fn heard(artist_answer: (Artist, Answer)) -> Heard {
    let (artist, answer) = artist_answer;
    let (catalogue, older) = match answer {
        Ok(answer) => answer,
        Err(why) => {
            tracing::warn!("no new releases of {}: {why}", artist.name);
            let trouble = Some(why);
            return Heard {
                artist,
                releases: Vec::new(),
                older: false,
                trouble,
            };
        }
    };
    let credit = music::ArtistRef {
        name: artist.name.clone(),
        id: Some(music::ItemId::read(&artist.id)),
        ..Default::default()
    };
    let releases = (catalogue.albums.into_iter())
        .filter_map(|record| {
            let day = record.release_date.and_then(|d| d.full_day())?;
            let kind = record.release_type.label();
            let album = album(record.credit(&credit));
            Some(Release { album, day, kind })
        })
        .collect();
    Heard {
        artist,
        releases,
        older,
        trouble: None,
    }
}

fn artist(a: music::SavedArtist) -> Artist {
    let own_files = a.id.is_local();
    Artist {
        id: a.id.to_string(),
        name: a.name,
        picture: a.cover.filter(|address| drawable(address, own_files)),
        added: a.added_at.map(iso_time),
    }
}

/// Whether an artist's picture may be drawn from `address`, which a
/// Subsonic server writes as it likes. A `file://` one is read from this
/// disk: taken from anything but the listener's `own_files`, it could name
/// any file here or, on Windows, one on another machine, which Windows
/// signs in to as it opens it.
fn drawable(address: &str, own_files: bool) -> bool {
    own_files || !address.starts_with("file://")
}

/// A playlist or folder of the outline, by the id the service knows.
fn filed_as(entry: &Entry) -> music::Filed {
    match entry {
        Entry::Playlist(id) => music::Filed::Playlist(music::ItemId::read(id)),
        Entry::Folder(id) => music::Filed::Folder(music::ItemId::read(id)),
    }
}

/// An entry of sonora's outline, by the ids the playlist list uses.
fn filed(entry: music::OutlineEntry) -> Filed {
    match entry {
        music::OutlineEntry::Playlist(id) => Filed::Playlist(id.to_string()),
        music::OutlineEntry::Folder(folder) => Filed::Folder(Folder {
            id: folder.id.to_string(),
            name: folder.name,
            entries: folder.entries.into_iter().map(filed).collect(),
        }),
    }
}

fn playlist(p: music::Playlist) -> Playlist {
    // Sonora offers no visibility for a playlist imported from disk, and
    // its local library calls every one private.
    let public = (!p.id.is_local()).then_some(p.public);
    Playlist {
        takes_tracks: p.takes_tracks(),
        smart: p.smart,
        uuid: p.id.to_string(),
        title: p.name,
        track_count: p.track_count,
        duration: None,
        creator: p.owner,
        owner: Some(p.owner_id).filter(|id| !id.is_empty()),
        cover: p.cover,
        cover_origin: p.cover_origin,
        owned: p.owned,
        public,
        modified: p.modified_at.map(iso_time),
    }
}

/// A kind the search failed for is none, and the others still show, with
/// the first failure said: an empty kind is otherwise taken for nothing
/// found. For artists, the ones behind the tracks found stand in. The
/// search fails only when every kind did, or when any was refused
/// the session, which sends the listener back to sign in as any other
/// request would.
fn kept(found: music::Found) -> Result<(Catalog, Option<String>)> {
    let failures = [
        ("track", found.tracks.as_ref().err()),
        ("album", found.albums.as_ref().err()),
        ("playlist", found.playlists.as_ref().err()),
        ("artist", found.artists.as_ref().err()),
    ];
    let failures: Vec<(&str, &anyhow::Error)> = failures
        .into_iter()
        .filter_map(|(kind, error)| Some((kind, error?)))
        .collect();
    if failures.iter().any(|(_, error)| refused(error)) {
        return Err(Error::Unauthorized);
    }
    if let (true, Some((_, error))) = (found.is_failed(), failures.first()) {
        return Err(Error::Other(format!("{error:#}")));
    }
    let trouble = failures
        .first()
        .map(|(kind, error)| format!("the {kind} search failed: {error:#}"));
    let found = Catalog {
        tracks: found.tracks.unwrap_or_default(),
        albums: found.albums.unwrap_or_default(),
        playlists: found.playlists.unwrap_or_default(),
        artists: found.artists.unwrap_or_default(),
        // A kind that failed has no place in it, and only without it are the
        // artists behind the songs drawn in.
        mixed: found.mixed.filter(|_| trouble.is_none()),
    };
    Ok((found, trouble))
}

/// Give each artist a search shows without a picture the portrait the
/// service has for them, else a cover they were seen on in what it found,
/// or in the library.
fn give_faces(
    shown: &mut [Artist],
    portraits: &std::collections::HashMap<String, String>,
    of: [&Catalog; 2],
) {
    let covers = of.map(|catalog| seen_on(&catalog.tracks, &catalog.albums));
    for artist in shown.iter_mut().filter(|a| a.picture.is_none()) {
        let cover = || covers.iter().find_map(|seen| seen.get(artist.id.as_str()));
        let cover = || cover().copied().map(str::to_owned);
        artist.picture = portraits.get(&artist.id).cloned().or_else(cover);
    }
}

fn kind_of(hit: &logic::search::Hit) -> Option<crate::search::Kind> {
    use crate::search::Kind;
    use logic::search::Hit;
    match hit {
        Hit::Song(_) => Some(Kind::Track),
        Hit::Album(_) => Some(Kind::Album),
        Hit::Artist(_) => Some(Kind::Artist),
        Hit::Playlist(_) => Some(Kind::Playlist),
        Hit::Radio(_) => Some(Kind::Station),
        // Only a link finds these.
        Hit::Station(_) | Hit::Account(_) => None,
    }
}

/// After those `ranked`, which are the best twenty, the rest of what was
/// `found`, each once, as the service had them.
fn and_the_rest<T>(mut ranked: Vec<T>, found: Vec<T>, id: impl Fn(&T) -> String) -> Vec<T> {
    let mut listed: HashSet<String> = ranked.iter().map(&id).collect();
    ranked.extend(found.into_iter().filter(|row| listed.insert(id(row))));
    ranked
}

/// The artists a page shows with no picture of their own.
fn faceless(sections: &[GenreSection]) -> Vec<String> {
    let items = sections.iter().flat_map(|section| &section.items);
    let mut ids: Vec<String> = items
        .filter_map(|item| match item {
            GenreItem::Artist(artist) if artist.cover.is_none() => Some(artist.id.to_string()),
            _ => None,
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The page with each of those given the portrait found for it.
fn portrayed(
    mut sections: Vec<GenreSection>,
    portraits: &std::collections::HashMap<String, String>,
) -> Vec<GenreSection> {
    for item in sections.iter_mut().flat_map(|section| &mut section.items) {
        if let GenreItem::Artist(artist) = item {
            artist.cover = artist
                .cover
                .take()
                .or_else(|| portraits.get(artist.id.as_str()).cloned());
        }
    }
    sections
}

/// A cover each artist behind what a search found was seen on, by their id:
/// the first one that has any.
fn seen_on<'a>(
    tracks: &'a [music::Track],
    albums: &'a [music::Album],
) -> std::collections::HashMap<&'a str, &'a str> {
    let on_tracks = tracks
        .iter()
        .map(|t| (&t.artist_refs[..], t.cover.as_deref()));
    let on_albums = albums
        .iter()
        .map(|a| (&a.artist_refs[..], a.cover.as_deref()));
    let mut covers = std::collections::HashMap::new();
    for (artists, cover) in on_tracks.chain(on_albums) {
        let ids = artists.iter().filter_map(|artist| artist.id.as_ref());
        let Some(cover) = cover else { continue };
        for id in ids {
            covers.entry(id.as_str()).or_insert(cover);
        }
    }
    covers
}

/// The heading of the deck a home page opens with.
const QUICK_PICKS: &str = "Quick picks";

/// `shelves` with the Quick picks filled from `mix`, after what the deck
/// holds where the page is `decked`: what was played lately, the service
/// picking nothing.
fn with_mix(mut shelves: Vec<GenreSection>, decked: bool, mix: &[GenreItem]) -> Vec<GenreSection> {
    let recent = match decked && !shelves.is_empty() {
        true => shelves.remove(0).items,
        false => Vec::new(),
    };
    let deck = GenreSection {
        title: QUICK_PICKS.into(),
        items: logic::home::quick_picks(&recent, mix),
        more: None,
    };
    shelves.insert(0, deck);
    shelves
}

/// What the account played lately, as many of them as the page shows.
fn recent(feed: &music::HomeFeed) -> &[GenreItem] {
    &feed.listen_again[..feed.listen_again.len().min(logic::home::RECENT_LIMIT)]
}

/// The shelves of a service's home `feed`, Quick picks first: what the
/// account played lately, in whatever shape the service lists it, then the
/// service's picks that are not among it, as Sonora draws them in one deck.
fn feed_shelves(feed: music::HomeFeed) -> Vec<GenreSection> {
    use logic::home::{pruned, quick_picks};
    let recent = recent(&feed).to_vec();
    let picks: Vec<GenreItem> = (feed.quick_picks.into_iter().flatten())
        .map(GenreItem::Track)
        .collect();
    let deck = GenreSection {
        title: QUICK_PICKS.into(),
        items: quick_picks(&recent, &picks),
        more: None,
    };
    let deck = Some(deck).filter(|deck| !deck.items.is_empty());
    deck.into_iter().chain(pruned(&feed.sections)).collect()
}

/// A shelf's title as text. Several of sonora's providers name a shelf by
/// the translation key sonora's own screens look up; this is the English
/// Sonora gives each, and any other title is already text.
fn heading(title: String) -> String {
    match title.as_str() {
        "home-recently-added" => "Recently added".into(),
        "home-newest-releases" => "Newest releases".into(),
        "home-most-played" => "Most played".into(),
        "home-quick-picks" => "Quick picks".into(),
        "home-favorite-albums" => "Favorite albums".into(),
        "home-artists" => "Artists".into(),
        "home-collection-albums" => "Albums from your collection".into(),
        "home-recently-played" => "Recently played".into(),
        "nav-playlists" => "Playlists".into(),
        "nav-albums" => "Albums".into(),
        "nav-artists" => "Artists".into(),
        "nav-songs" => "Songs".into(),
        // Sonora's own strings have no "search-songs", only
        // "search-songs-stations": this one is the app's.
        "search-songs" => "Songs".into(),
        // The untitled part of an Apple Music shelf opened in full.
        "shelf-earlier" => "Earlier".into(),
        _ => title,
    }
}

/// A shelf item as a card: what the home page and a genre page draw.
/// What Sonora heads a shelf of an account's page with. Every kind by
/// name: one the pinned crates add stops the build here, where going by
/// Sonora's key for it would draw the key over the shelf.
fn shelf_name(kind: music::UserShelfKind) -> &'static str {
    use music::UserShelfKind::*;
    match kind {
        Uploads => "Uploads",
        TopTracks => "Top songs",
        RecentTracks => "Recently played songs",
        LikedTracks => "Liked songs",
        Reposts => "Reposts",
        Playlists => "Playlists",
        SavedPlaylists => "Saved playlists",
        TopPlaylists => "Top playlists",
        Albums => "Albums",
        TopAlbums => "Top albums",
        RecentAlbums => "Recently played albums",
        TopArtists => "Top artists",
        RecentArtists => "Recently played artists",
        Artists => "Artists",
    }
}

fn card(item: GenreItem) -> Card {
    match item {
        GenreItem::Track(t) => {
            // A track the service gave no id for is a label: nothing plays.
            let playable = t.id.is_some();
            // A shelf's date is when the service got the track, not when
            // the user saved it, which is all the ADDED column says.
            let whole = Track {
                added: None,
                ..track(t)
            };
            Card {
                title: whole.title.clone(),
                subtitle: whole.artist.clone(),
                cover_url: whole.cover.clone(),
                target: playable.then(|| Target::Track(Box::new(whole))),
                ..Card::default()
            }
        }
        GenreItem::Album(a) => Card {
            // Before the fields that move out of `a`.
            detail: released(&a),
            artists: credits(&a.artist_refs),
            title: a.name,
            subtitle: a.artists,
            cover_url: a.cover,
            target: Some(Target::Album(a.id.to_string())),
            ..Card::default()
        },
        GenreItem::Artist(a) => {
            let artist = artist(a);
            Card {
                title: artist.name,
                cover_url: artist.picture,
                round: true,
                target: Some(Target::Artist(artist.id)),
                ..Card::default()
            }
        }
        GenreItem::Playlist(p) => Card {
            title: p.name,
            subtitle: p.owner,
            detail: tracks_held(p.track_count),
            tracks: p.track_count,
            cover_url: p.cover,
            target: Some(Target::Playlist(p.id.to_string())),
            account: Some(p.owner_id).filter(|id| !id.is_empty()),
            ..Card::default()
        },
        GenreItem::Genre(g) => Card {
            title: g.name,
            cover_url: g.cover,
            target: Some(Target::Page(g.id.to_string())),
            ..Card::default()
        },
        GenreItem::Station(s) => Card {
            title: s.name,
            cover_url: s.cover,
            target: Some(Target::Station(s.id.to_string())),
            ..Card::default()
        },
    }
}

/// The line under an album card: its year, or with none, as on YouTube's
/// home, the kind of release, as sonora shows.
fn released(album: &music::Album) -> String {
    match album.year {
        0 => album.release_type.label().to_owned(),
        year => year.to_string(),
    }
}

/// The line under a playlist card. Zero is also a count the provider does
/// not report, as for a mix, so it says nothing rather than "0 tracks".
fn tracks_held(count: u32) -> String {
    match count {
        0 => String::new(),
        n => format!("{n} tracks"),
    }
}

fn rows(sections: Vec<GenreSection>) -> Home {
    Home {
        rows: sections
            .into_iter()
            .map(|section| {
                let cards: Vec<Card> = section.items.into_iter().map(card).collect();
                // A row of links is the Explore shape; anything with
                // artwork is a strip of covers.
                let kind = match cards
                    .iter()
                    .all(|c| matches!(c.target, Some(Target::Page(_))))
                {
                    true if !cards.is_empty() => RowKind::Links,
                    _ => RowKind::Carousel,
                };
                HomeRow {
                    own_played: section.title == logic::home::PLAYED_TITLE,
                    stations: false,
                    heading: heading(section.title),
                    kind,
                    cards,
                    more: section.more.map(|more| match more {
                        music::SectionLink::Releases => More::Releases,
                        music::SectionLink::Picks => More::Picks,
                        music::SectionLink::Shelf(id) => More::Shelf(id),
                    }),
                }
            })
            .filter(|row| !row.cards.is_empty())
            .collect(),
    }
}

/// How many artists' records are kept once their pages were opened: as
/// many pages back as the list of an artist's songs still finds the
/// records that date their favourites.
const FEEDS: usize = 32;

/// How many of an artist's top tracks the page shows. A service answers
/// with up to a hundred; the web clients show a handful, and a page of
/// them is a list, not a page.
const TOP_TRACKS: usize = 10;

/// An artist's records as the two rows of their page: the albums, and the
/// EPs and singles among the first `settled` of the records. An album or
/// an EP put out more than once is there once, as its plainest version,
/// whose page leads to the others, as in Sonora. Every single is, a remix
/// too: not every service names one on the page of its song. A page still
/// to come brings singles alone, which stand for no album or EP, so none
/// of these leaves the row it is in; a version whose plainest one is past
/// `settled` waits for it, as in Sonora's list of every release.
fn two_rows(records: &[music::Album], settled: usize) -> (Vec<Album>, Vec<Album>) {
    let repeats = music::editions::repeats(records);
    let short = |a: &&music::Album| matches!(a.release_type, ReleaseType::Single | ReleaseType::Ep);
    let once =
        |a: &&music::Album| a.release_type == ReleaseType::Single || !repeats.contains(&a.id);
    let row = |records: Vec<&music::Album>| records.into_iter().cloned().map(album).collect();
    let albums = records.iter().filter(|a| !short(a)).filter(once).collect();
    let singles = records.iter().take(settled).filter(short);
    (row(albums), row(singles.filter(once).collect()))
}

/// Whether an artist has more songs than the top ones their page lists,
/// of the `ranked` their service answered with, as far as their `records`
/// tell: as Sonora offers its page of every song, more are ranked than
/// listed, or the records hold more than are ranked. One that does not say
/// how many songs it has may hold any number.
fn more_songs(ranked: usize, records: &[music::Album]) -> bool {
    let released: usize = records.iter().map(|a| a.track_count as usize).sum();
    ranked > TOP_TRACKS || released > ranked || records.iter().any(|a| a.track_count == 0)
}

/// The page an artist or an album is shown on, from what the service said.
fn page(id: &str, a: music::Artist) -> ArtistPage {
    let (albums, singles) = two_rows(&a.albums, a.albums.len());
    ArtistPage {
        more_tracks: more_songs(a.top_tracks.len(), &a.albums),
        kind: PageKind::Artist,
        id: id.to_owned(),
        name: a.name,
        fans: a.followers.or(a.monthly_listeners),
        picture: a.cover_large,
        bio: a.biography.as_deref().and_then(crate::library::prose),
        top_tracks: a
            .top_tracks
            .into_iter()
            .take(TOP_TRACKS)
            .map(track)
            .collect(),
        albums,
        singles,
        ..ArtistPage::default()
    }
}

/// The time, in seconds since the Unix epoch.
pub fn unix_now() -> i64 {
    let now = SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.unwrap_or_default().as_secs() as i64
}

/// A favourite: the ids it goes by, its own first, and when it was liked,
/// as `iso_time` writes it, where the service tells.
pub type Loved = (Vec<TrackId>, Option<String>);

/// The favourites `saved` lists, with their days where they are `dated`.
/// YouTube Music lists a liked video as the song it is of: the video has
/// its heart too. An id listed for itself is that one's alone.
fn loved(saved: &[music::Track], dated: bool) -> Vec<Loved> {
    let listed: HashSet<_> = saved.iter().filter_map(|t| t.id.as_ref()).collect();
    let others = |t: &music::Track| {
        let others = t.meta.aliases.iter().filter(|id| !listed.contains(id));
        others.map(|id| track_id(id.clone())).collect::<Vec<_>>()
    };
    let each = saved.iter().map(|t| {
        let mut ids = vec![track_id(t.id.clone().unwrap_or_default())];
        ids.extend(others(t));
        (ids, t.added_at.filter(|_| dated).map(iso_time))
    });
    each.collect()
}

/// `YYYY-MM-DDTHH:MM:SS` in UTC from unix seconds. The ADDED column shows
/// the day and sorts to the second, as Sonora does, or the songs liked on
/// one day would keep the service's order whichever way the column runs.
/// Days to a civil date, after Howard Hinnant.
pub fn iso_time(epoch: i64) -> String {
    let days = epoch.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let s = epoch.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

impl Session {
    /// The edits the service allows on the account's own playlists. The
    /// id of the new one comes back, so a track can go straight into it.
    pub async fn create_playlist(&self, name: &str) -> Result<String> {
        self.api.create_playlist(name).await.map_err(error)
    }

    pub async fn rename_playlist(&self, uuid: &str, name: &str) -> Result<()> {
        self.api.rename_playlist(uuid, name).await.map_err(error)
    }

    pub async fn delete_playlist(&self, uuid: &str) -> Result<()> {
        let delete = async { self.api.delete_playlist(uuid).await.map_err(error) };
        self.changing(uuid, delete).await?;
        let_go(&self.saved.playlists, |list| list.id.as_str() == uuid);
        Ok(())
    }

    /// The page of `track` on this service, where anyone may open it: a
    /// server of the listener's own has none, as its pages mean nothing
    /// to anyone else and give its address away, and a file or a station
    /// is no song of the service's.
    pub fn track_page(&self, track: &Track) -> Option<String> {
        let id = music::TrackId::from(track.id.0.as_str());
        self.public_page(music::MediaKind::Track, id.provider()?)
    }

    /// The same for the first credited artist of `track` and its album,
    /// which a file or a station has none of on this service either.
    pub fn artist_and_album_pages(&self, track: &Track) -> (Option<String>, Option<String>) {
        use music::MediaKind;
        let song = music::TrackId::from(track.id.0.as_str());
        if song.provider().is_none() {
            return (None, None);
        }
        let artist = track.artists.first();
        let artist = artist.and_then(|a| self.public_page(MediaKind::Artist, &a.id));
        let album = track.album_id.as_deref();
        let album = album.and_then(|id| self.public_page(MediaKind::Album, id));
        (artist, album)
    }

    /// The page of the item `id` of `kind` on this service, where anyone
    /// may open it.
    fn public_page(&self, kind: music::MediaKind, id: &str) -> Option<String> {
        self.features.get::<music::features::PublicService>()?;
        (!id.is_empty())
            .then(|| self.api.share_url(kind, id))
            .flatten()
    }

    /// A public link to what `target` names: the one the service builds
    /// from its id, else one its server makes on request, as Navidrome
    /// does. A page of rows is no item of the service's, and has none.
    pub async fn share_link(&self, target: &Target) -> Result<String> {
        use music::MediaKind;
        let (kind, id) = match target {
            Target::Track(track) if !self.links_to(&track.id) => {
                return Err(Error::Other("no link to share for that".to_owned()));
            }
            Target::Track(track) => (MediaKind::Track, track.id.0.as_str()),
            Target::Album(id) => (MediaKind::Album, id.as_str()),
            Target::Artist(id) => (MediaKind::Artist, id.as_str()),
            Target::Playlist(id) => (MediaKind::Playlist, id.as_str()),
            Target::Page(_) => {
                return Err(Error::Other("a page has no link to share".to_owned()));
            }
            Target::Folder(_) => {
                return Err(Error::Other("a folder has no link to share".to_owned()));
            }
            Target::User(_) | Target::People { .. } => {
                return Err(Error::Other("no link to share for that".to_owned()));
            }
            Target::Station(id) => {
                let stations = self.feature::<dyn Stations>(NO_OWN_STATIONS)?;
                let no_link = || Error::Other("no link to share for that".to_owned());
                return stations.share_url(id).ok_or_else(no_link);
            }
        };
        if let Some(url) = self.api.share_url(kind, id) {
            return Ok(url);
        }
        self.feature::<dyn ServerShares>("no link to share for that")?
            .server_share(kind, id)
            .await
            .map_err(error)
    }

    /// Whether a link to the track `id` would lead to it. A local file in a
    /// Spotify playlist has no id, and the link would end in nothing. One
    /// played from a folder of music, still in the history once another
    /// service is signed in to, has its path for an id: the link would lead
    /// nowhere and give that path away.
    fn links_to(&self, id: &TrackId) -> bool {
        let file = music::TrackId::from(id.as_str()).is_local();
        !id.0.is_empty() && (!file || self.deletes_files())
    }

    /// A link to what `target` names that opens on any service, through
    /// sono.rs, where `title` and `artist` are what it goes by.
    pub async fn universal_link(
        &self,
        target: &Target,
        title: &str,
        artist: &str,
    ) -> Result<String> {
        let (lookup, address) = self.universal_lookup(target, title, artist)?;
        music::universal::resolve(lookup, address)
            .await
            .map_err(|e| {
                tracing::warn!("no link to {title} from sono.rs: {e:#}");
                Error::Other(format!("sono.rs gave no link to {title}"))
            })
    }

    /// What sono.rs is asked for `target`, and its address on this service
    /// where that is a public one, which finds it exactly. A library of the
    /// listener's own has none anyone else could open, and is asked for by
    /// name.
    fn universal_lookup(
        &self,
        target: &Target,
        title: &str,
        artist: &str,
    ) -> Result<(music::universal::Lookup, Option<String>)> {
        use music::universal::Lookup;
        use music::MediaKind;
        let none = || Error::Other("sono.rs only links songs, albums and artists".to_owned());
        let (kind, id, lookup) = match target {
            Target::Track(track) => {
                let song = music::SongRef::of(&shared_track(track)).ok_or_else(none)?;
                let id = music::TrackId::from(track.id.as_str());
                let id = id.provider().unwrap_or_default().to_owned();
                (MediaKind::Track, id, Lookup::Song(song))
            }
            Target::Album(id) => {
                let (title, artist) = (title.to_owned(), artist.to_owned());
                (
                    MediaKind::Album,
                    id.clone(),
                    Lookup::Album { title, artist },
                )
            }
            Target::Artist(id) => {
                let name = title.to_owned();
                (MediaKind::Artist, id.clone(), Lookup::Artist { name })
            }
            _ => return Err(none()),
        };
        let public = self.features.get::<music::features::PublicService>();
        let address = public
            .filter(|_| !id.is_empty())
            .and_then(|_| self.api.share_url(kind, &id));
        Ok((lookup, address))
    }

    /// Where `track` played, when it is a song of a public streaming
    /// service with a page of its own: what a ListenBrainz listen names as
    /// its service and links to. A file, a station or a song of a server
    /// of the listener's own has none.
    pub fn source(&self, track: &Track) -> Option<scrobbling::Source> {
        use music::features::{PublicService, ServiceIds};
        use music::MediaKind;
        use scrobbling::SourceIds;
        let id = music::TrackId::from(track.id.0.as_str());
        let id = id.provider().filter(|id| !id.is_empty())?;
        let service = self.features.get::<PublicService>()?;
        let link = |kind, id: &str| self.api.share_url(kind, id);
        let ids = match service.ids {
            ServiceIds::Page => SourceIds::None,
            ServiceIds::Spotify => SourceIds::Spotify {
                album: track
                    .album_id
                    .as_deref()
                    .filter(|album| !album.is_empty())
                    .and_then(|album| link(MediaKind::Album, album)),
                artists: track
                    .artists
                    .iter()
                    .filter_map(|artist| link(MediaKind::Artist, &artist.id))
                    .collect(),
            },
            ServiceIds::YouTube => SourceIds::YouTube(id.to_owned()),
        };
        Some(scrobbling::Source {
            domain: service.domain.to_owned(),
            name: self.name.to_owned(),
            url: link(MediaKind::Track, id)?,
            ids,
        })
    }

    pub async fn set_playlist_public(&self, uuid: &str, public: bool) -> Result<()> {
        let lacking = "the service has no public or private playlists";
        self.feature::<dyn PlaylistVisibility>(lacking)?
            .set_playlist_public(uuid, public)
            .await
            .map_err(error)
    }

    /// A new playlist of what the M3U file at `path` names, or of the music
    /// in the folder there and every folder inside it, named after it,
    /// with how many files were left out as not in the library. None of
    /// them in it makes no playlist, and fails saying so.
    pub async fn import_playlist(&self, path: &std::path::Path) -> Result<(Playlist, usize)> {
        let imported = self
            .feature::<dyn PlaylistFiles>(NO_PLAYLIST_FILES)?
            .import_playlist(path)
            .await
            .map_err(error)?;
        let (name, skipped) = (imported.name, imported.skipped);
        match imported.playlist {
            Some(made) => Ok((playlist(made), skipped)),
            None if skipped > 0 => Err(Error::Other(format!(
                "nothing made of {name}: {skipped} not in the library"
            ))),
            None => Err(Error::Other(format!(
                "nothing made of {name}: no music in it"
            ))),
        }
    }

    /// The playlist `uuid` written to `path` as M3U8.
    pub async fn export_playlist(&self, uuid: &str, path: &std::path::Path) -> Result<()> {
        self.feature::<dyn PlaylistFiles>(NO_PLAYLIST_FILES)?
            .export_playlist(uuid, path)
            .await
            .map_err(error)
    }

    /// Whether an owned playlist takes a cover of the listener's own.
    pub fn covers_playlists(&self) -> bool {
        self.features.has::<dyn PlaylistCovers>()
    }

    /// Whether a cover given to a playlist can only be replaced, the
    /// service having no call that takes one off: SoundCloud.
    pub fn fixes_covers(&self) -> bool {
        self.features.has::<music::features::FixedCovers>()
    }

    /// `image`, a picture's bytes, made the cover of the playlist `uuid`;
    /// none takes its cover off. The cover the service says it shows now,
    /// if it says.
    pub async fn set_playlist_cover(
        &self,
        uuid: &str,
        image: Option<&[u8]>,
    ) -> Result<Option<String>> {
        self.feature::<dyn PlaylistCovers>(NO_PLAYLIST_COVERS)?
            .edit_playlist_appearance(uuid, None, image)
            .await
            .map_err(error)
    }

    /// Whether the service marks sections of its tracks as no music.
    pub fn marks_skips(&self) -> bool {
        self.features.has::<dyn SkipSegments>()
    }

    /// Whether the service, or a community list it goes by, marks songs
    /// made by AI: where the AI switch has anything to leave out.
    pub fn marks_ai(&self) -> bool {
        self.features.has::<dyn AiMarks>()
    }

    /// Which of `tracks` the service, or the community list it goes by,
    /// marks as made by AI. A file or an internet station is no song of
    /// the service's and is not asked about. A service with no marks
    /// fails, and so does one slower than `ASK_TIMEOUT`.
    pub async fn made_by_ai(&self, tracks: &[Track]) -> Result<Vec<TrackId>> {
        let marks = self.feature::<dyn AiMarks>(NO_AI_MARKS)?;
        let asked: Vec<music::Track> = tracks
            .iter()
            .map(asked)
            .filter(|t| t.id.as_ref().is_some_and(|id| id.provider().is_some()))
            .collect();
        let marked = ask(&*marks, &asked).await.map_err(error)?;
        Ok(marked.into_iter().map(track_id).collect())
    }

    /// Whether the service keeps what listeners wrote about the song `id`:
    /// none about a file of the listener's own.
    pub fn offers_comments(&self, id: &TrackId) -> bool {
        let local = music::TrackId::from(id.as_str()).is_local();
        !local && self.features.has::<dyn Comments>()
    }

    /// The comments on `track`, read a page at a time from the feed.
    pub async fn comments(&self, track: &Track) -> Result<CommentFeed> {
        let comments = self.feature::<dyn Comments>("this service keeps no comments")?;
        let pages = comments.comments(&asked(track)).await.map_err(error)?;
        Ok(CommentFeed::of(pages))
    }

    /// The first comments on `track` that answer none, for its page to
    /// show ahead of the pane that lists them all: none where its service
    /// keeps none, or where they cannot be read. A page that fails leaves
    /// what the earlier ones gave.
    pub async fn first_comments(&self, track: &Track) -> Vec<music::Comment> {
        let mut shown = Vec::new();
        if !self.offers_comments(&track.id) {
            return shown;
        }
        let feed = match self.comments(track).await {
            Ok(feed) => feed,
            Err(error) => {
                tracing::info!(%error, "first comments not opened");
                return shown;
            }
        };
        for _ in 0..COMMENT_PAGES {
            match feed.next().await {
                Some(Ok(page)) => shown.extend(page.into_iter().filter(|c| c.parent.is_none())),
                Some(Err(error)) => {
                    tracing::info!(%error, "first comments not read");
                    break;
                }
                None => break,
            }
            if shown.len() >= COMMENTS_SHOWN {
                break;
            }
        }
        shown.truncate(COMMENTS_SHOWN);
        shown
    }

    /// How loud `track` is along its length and the comments pinned along
    /// that: none where its service draws no waveform, or not of this one.
    /// Comments that fail to come leave the waveform bare.
    pub async fn waveform(&self, track: &Track) -> Option<Waveform> {
        if music::TrackId::from(track.id.as_str()).is_local() {
            return None;
        }
        let waveforms = self.features.get::<dyn Waveforms>()?;
        let (comments, asked) = (self.features.get::<dyn Comments>(), asked(track));
        let pinned = async {
            match comments {
                Some(comments) => comments.timed_comments(&asked).await,
                None => Ok(None),
            }
        };
        let (levels, pinned) = tokio::join!(waveforms.waveform(&track.id.0), pinned);
        let levels = levels.unwrap_or_else(|error| {
            tracing::info!(%error, "waveform not read");
            None
        });
        let pinned = pinned.unwrap_or_else(|error| {
            tracing::info!(%error, "waveform's comments not read");
            None
        });
        let mut pinned = pinned.unwrap_or_default();
        pinned.retain(|comment| comment.at.is_some());
        pinned.sort_by_key(|comment| comment.at);
        let levels = levels.filter(|levels| !levels.is_empty())?;
        Some(Waveform { levels, pinned })
    }

    /// The replies to a comment on the song `id`, read a page at a time
    /// from the `thread` the comment carries.
    pub async fn comment_replies(&self, id: &TrackId, thread: &str) -> Result<CommentFeed> {
        let comments = self.feature::<dyn Comments>("this service keeps no comments")?;
        let pages = comments.comment_replies(&id.0, thread).await;
        Ok(CommentFeed::of(pages.map_err(error)?))
    }

    /// The sections of the track `id` its service marked as no music,
    /// sorted by start: none where nobody marked any.
    pub async fn skip_segments(&self, id: &TrackId) -> Result<Vec<music::SkipSegment>> {
        self.feature::<dyn SkipSegments>("this service marks no sections to skip")?
            .skip_segments(&id.0)
            .await
            .map_err(error)
    }

    /// Whether the service has stations of its own to play, as Apple Music
    /// does.
    pub fn plays_stations(&self) -> bool {
        self.features.has::<dyn Stations>()
    }

    /// The playlists the server fills from rules, told as cards in the
    /// order it lists its playlists; nothing is told where it fills none
    /// so. One it lets nobody change may be an ordinary playlist of someone
    /// else's, so each of those is asked for its rules, as Sonora does for
    /// its shelf of stations. One whose rules could not be read is left out
    /// and asked about again after a while, as Sonora asks, the list then
    /// told anew.
    pub async fn smart_playlists(&self, mut tell: impl FnMut(Vec<Card>)) -> Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        let Some(smart) = self.features.get::<dyn SmartPlaylists>() else {
            return Ok(());
        };
        let reading = self.smart_reads.fetch_add(1, SeqCst) + 1;
        let playlists = self.api.playlists().await.map_err(error)?;
        let mut scan = logic::home::smart_playlists(playlists, smart.as_ref()).await;
        let mut waits = logic::home::RETRIES.into_iter();
        loop {
            // Read again since: this older list would take the newer's place.
            if self.smart_reads.load(SeqCst) != reading {
                return Ok(());
            }
            let filled = scan.playlists().cloned().map(GenreItem::Playlist);
            tell(filled.map(card).collect());
            let Some(wait) = waits.next().filter(|_| scan.incomplete()) else {
                return Ok(());
            };
            tokio::time::sleep(wait).await;
            scan = scan.retry(smart.as_ref()).await;
        }
    }

    /// The fields and tests the service fills a playlist from, where it
    /// fills any from rules.
    pub fn smart_vocabulary(&self) -> Option<music::RuleVocabulary> {
        let smart = self.features.get::<dyn SmartPlaylists>()?;
        Some(smart.vocabulary())
    }

    /// The playlist `uuid` as the server reads it: the rules it is filled
    /// from, or none for an ordinary one.
    pub async fn smart_playlist(&self, uuid: &str) -> Result<music::SmartPlaylist> {
        self.feature::<dyn SmartPlaylists>(NO_SMART_PLAYLISTS)?
            .smart_playlist(uuid)
            .await
            .map_err(error)
    }

    /// A playlist called `name`, filled from `rules`; its id.
    pub async fn create_smart_playlist(
        &self,
        name: &str,
        rules: &music::SmartRules,
    ) -> Result<String> {
        self.feature::<dyn SmartPlaylists>(NO_SMART_PLAYLISTS)?
            .create_smart_playlist(name, rules)
            .await
            .map_err(error)
    }

    /// What `update` names written to the playlist `uuid`, the rest kept.
    pub async fn update_smart_playlist(
        &self,
        uuid: &str,
        update: music::SmartPlaylistUpdate,
    ) -> Result<()> {
        let update = async {
            self.feature::<dyn SmartPlaylists>(NO_SMART_PLAYLISTS)?
                .update_smart_playlist(uuid, update)
                .await
                .map(drop)
                .map_err(error)
        };
        self.changing(uuid, update).await
    }

    /// Whether the service pins playlists, albums and artists to the top
    /// of the library.
    pub fn keeps_pins(&self) -> bool {
        self.features.has::<dyn Pins>()
    }

    /// What the account pinned to the top of its library, in the service's
    /// order: its playlists, albums and artists, and nothing else a service
    /// may pin, as its liked songs, which this library lists elsewhere.
    pub async fn pins(&self) -> Result<Vec<Favourable>> {
        let pins = self.feature::<dyn Pins>(NO_PINS)?;
        let targets = pins.pin_targets().await.map_err(error)?;
        let pinned = targets.into_iter().filter(|t| t.pinned);
        Ok(pinned.filter_map(pinned_as).collect())
    }

    /// Pins `what` to the top of the library, or takes its pin off; the
    /// answer says whether the service took it.
    pub async fn set_pinned(&self, what: &Favourable, pinned: bool) -> Result<music::PinOutcome> {
        use music::PinTargetKind as Kind;
        let pins = self.feature::<dyn Pins>(NO_PINS)?;
        let (kind, id) = match what {
            Favourable::Playlist(id) => (Kind::Playlist, id),
            Favourable::Album(id) => (Kind::Album, id),
            Favourable::Artist(id) => (Kind::Artist, id),
        };
        pins.set_pinned(kind, id, pinned).await.map_err(error)
    }

    /// Whether the service lists what the artists followed brought out.
    pub fn lists_releases(&self) -> bool {
        self.features.has::<dyn NewReleases>()
    }

    /// What `of`, or every artist followed, brought out from `since` on,
    /// artist by artist in that order. One that cannot be read says why
    /// and leaves the others'.
    pub async fn new_releases(
        &self,
        since: jiff::civil::Date,
        of: Option<Vec<Artist>>,
    ) -> Result<Vec<Heard>> {
        use futures::StreamExt as _;
        let source = self.feature::<dyn NewReleases>(NO_RELEASES)?;
        let artists = match of {
            Some(artists) => artists,
            None => {
                let followed = self.api.saved_artists().await.map_err(error)?;
                followed.into_iter().map(artist).collect()
            }
        };
        // Each call owns its artists: one borrowing them from here would
        // not be sent to another thread.
        let calls: Vec<Vec<String>> = (artists.chunks(ARTISTS_A_CALL))
            .map(|call| call.iter().map(|a| a.id.clone()).collect())
            .collect();
        let answers: Vec<_> = futures::stream::iter(calls)
            .map(|batch| {
                let source = Arc::clone(&source);
                async move {
                    let read = source.releases_since(&batch, since, false).await;
                    answered(batch.len(), read)
                }
            })
            .buffered(CALLS_AT_ONCE)
            .collect()
            .await;
        let answers = answers.into_iter().collect::<Result<Vec<_>>>()?;
        let answers = answers.into_iter().flatten();
        Ok(artists.into_iter().zip(answers).map(heard).collect())
    }

    /// Whether the account's server keeps internet radio stations.
    pub fn keeps_stations(&self) -> bool {
        self.features.has::<dyn RadioStations>()
    }

    /// The internet radio stations the account's server keeps, in its
    /// order.
    pub async fn radio_stations(&self) -> Result<Vec<music::RadioStation>> {
        self.feature::<dyn RadioStations>(NO_STATIONS)?
            .radio_stations()
            .await
            .map_err(error)
    }

    /// A station kept on the server from now on.
    pub async fn add_radio_station(&self, draft: &music::StationDraft) -> Result<()> {
        self.feature::<dyn RadioStations>(NO_STATIONS)?
            .add_radio_station(draft)
            .await
            .map_err(error)
    }

    /// The station `id` named, streamed and linked as `draft` says.
    pub async fn edit_radio_station(&self, id: &str, draft: &music::StationDraft) -> Result<()> {
        self.feature::<dyn RadioStations>(NO_STATIONS)?
            .edit_radio_station(id, draft)
            .await
            .map_err(error)
    }

    /// The station `id` gone from the server.
    pub async fn remove_radio_station(&self, id: &str) -> Result<()> {
        self.feature::<dyn RadioStations>(NO_STATIONS)?
            .remove_radio_station(id)
            .await
            .map_err(error)
    }

    /// Whether `id` is an internet radio station's: it belongs to no
    /// service, has no length and names no artist.
    pub fn is_station(id: &TrackId) -> bool {
        music::TrackId::from(id.as_str()).is_station()
    }

    /// `station` as a track to play: named after it, with no artist and no
    /// length.
    pub fn station_track(station: &music::RadioStation) -> Track {
        track(station.track())
    }

    /// What the bar shows of `station` while it says it plays `title`: the
    /// song as the name, its artist where the note follows `Artist -
    /// Title`, and the station where the album goes, so it stays in sight.
    /// A note that only names the station leaves it as it is.
    pub fn on_air(station: &Track, title: &str) -> Track {
        let listed = music::Track {
            name: station.title.clone(),
            ..Default::default()
        };
        let aired = track(music::stations::on_air(&listed, title));
        Track {
            title: aired.title,
            artist: aired.artist,
            album: aired.album,
            ..station.clone()
        }
    }

    /// Whether the tracks are files whose tags can be written.
    pub fn edits_tags(&self) -> bool {
        self.features.has::<dyn TagEditing>()
    }

    /// What the file of the track `id` says of it.
    pub async fn track_tags(&self, id: &TrackId) -> Result<music::TrackTags> {
        self.feature::<dyn TagEditing>(NO_TAG_EDITING)?
            .track_tags(&id.0)
            .await
            .map_err(error)
    }

    /// `tags` written into the file of the track `id`, and a `new_year` into
    /// its album's other files too, each given back its date with
    /// `keep_dates`. The session goes on listing the track as it was read:
    /// see `rescanned`.
    pub async fn set_track_tags(
        &self,
        id: &TrackId,
        mut tags: music::TrackTags,
        new_year: bool,
        keep_dates: bool,
    ) -> Result<()> {
        let files = self.feature::<dyn TagEditing>(NO_TAG_EDITING)?;
        // The form has no line for the picture in the file.
        let cover = || music::features::CoverChange::Keep;
        if new_year {
            // sonora writes the track's own file, then goes through the
            // others only where that one said another year. It says the new
            // one once a try has failed at one of the others, so the year is
            // given a space at its end, which no file says and sonora writes
            // without.
            tags.date.push(' ');
            let said = self.track_tags(id).await?;
            if (&said.album, &said.album_artists) != (&tags.album, &tags.album_artists) {
                // The track stays on its album until they all have the year.
                // Were it on another by the next try, which reads the folders
                // again where a file is gone, the year would go into that
                // one's files instead.
                let staying = music::TrackTags {
                    album: said.album,
                    album_artists: said.album_artists,
                    ..tags.clone()
                };
                let written = files.set_track_tags(&id.0, staying, cover(), keep_dates);
                written.await.map_err(error)?;
                // They have it, and its own file alone is left to write.
                tags.date.pop();
            }
        }
        files
            .set_track_tags(&id.0, tags, cover(), keep_dates)
            .await
            .map_err(error)
    }

    /// Whether a file of the album of the track `id` is gone since the folder
    /// was read, deleted with `d` or by something else. sonora still lists
    /// it, and a new year fails there on its way into the others.
    pub async fn album_lost_a_file(&self, id: &TrackId) -> bool {
        let Ok(Some(album)) = self.track(id).await.map(|track| track.album_id) else {
            return false;
        };
        let listed = self.api.album_tracks(&album).await.unwrap_or_default();
        let mut files = listed.iter().filter_map(|t| t.id.as_ref()?.local());
        files.any(|file| !file.exists())
    }

    /// A session over `folders` read again, as a folder of music is read
    /// once when signed in to. Only what changed since is read: a file whose
    /// tags were written is, as it was dropped from the scan's index then.
    /// To be asked for one at a time, whatever the session: a scan's ticket
    /// cancels the one before it, so a second write would leave the first
    /// one's folder unread.
    ///
    /// A file deleted once the scan went past it is still in what it read,
    /// so the new session leaves out the files deleted on this one too, but
    /// for any put back since.
    pub async fn rescanned(&self, folders: Vec<std::path::PathBuf>) -> Result<Session> {
        let ticket = music::progress::reserve();
        let scanned = (self.provider)
            .scan(folders, ticket, music::ScanDepth::Quick)
            .await
            .map_err(error)?;
        let deleted = Arc::clone(&self.deleted);
        (deleted.lock().unwrap_or_else(|e| e.into_inner()))
            .retain(|id| !std::path::Path::new(Self::file_of(id)).exists());
        Ok(Session {
            deleted,
            ..Session::open(Arc::clone(&self.provider), scanned)
        })
    }

    /// The session opened again from the sign-in its provider keeps, which
    /// another copy of the app, or Sonora, may have renewed since: the one
    /// this was opened with is refused then.
    pub async fn reopened(&self) -> Result<Session> {
        let anew = self.provider.anew();
        let provider = anew.unwrap_or_else(|| Arc::clone(&self.provider));
        match provider.restore().await {
            Ok(Some(session)) => Ok(Session::open(provider, session)),
            Ok(None) => Err(Error::Unauthorized),
            Err(e) => Err(error(e)),
        }
    }

    /// Whether `other` reads the same service as this one, as a session
    /// read again does.
    pub fn same_service(&self, other: &Session) -> bool {
        Arc::ptr_eq(&self.provider, &other.provider)
    }

    /// Whether `feed` reads from this session: one that came with a page
    /// read before the sign-in was renewed reads from the session this one
    /// replaced, whose refusals are not this one's.
    pub fn reads(&self, feed: &ReleaseFeed) -> bool {
        Arc::ptr_eq(&self.api, &feed.api)
    }

    /// The id the service gives the user signed in, as Sonora tells two
    /// accounts apart. Apple Music's is no more than the account's country.
    pub fn account(&self) -> &str {
        &self.profile.id
    }

    /// Whether that is `account`. A Subsonic server's is the user name as it
    /// was typed, in capitals or not.
    pub fn is_of(&self, account: &str) -> bool {
        self.account().eq_ignore_ascii_case(account)
    }

    /// Whether `other` is signed in as the same user.
    pub fn same_account(&self, other: &Session) -> bool {
        self.is_of(other.account())
    }

    /// Whether `other` comes of the same sign-in as this one, read again
    /// since or not: see `rescanned`. One signed in again on the service
    /// does not.
    pub fn same_sign_in(&self, other: &Session) -> bool {
        Arc::ptr_eq(&self.deleted, &other.deleted)
    }

    /// Deletes the file of `id` from the disk, and with it the track from
    /// its playlists and the stars. The lists the folder was read into at
    /// the start leave it out from now on.
    pub async fn delete_track_file(&self, id: &TrackId) -> Result<()> {
        self.feature::<dyn FileDeletion>(NO_FILE_DELETION)?
            .delete_track_file(&id.0)
            .await
            .map_err(error)?;
        let mut deleted = self.deleted.lock().unwrap_or_else(|e| e.into_inner());
        deleted.insert(id.clone());
        Ok(())
    }

    /// In one call, which a service with a batch endpoint sends as one
    /// request; sonora sends the rest a track at a time.
    pub async fn add_tracks_to_playlist(&self, uuid: &str, ids: &[TrackId]) -> Result<()> {
        let ids: Vec<String> = ids.iter().map(|id| id.0.clone()).collect();
        let add = async { self.api.add_tracks_to_playlist(uuid, &ids).await };
        self.changing(uuid, async { add.await.map_err(error) })
            .await
    }

    /// Takes the tracks of `rows` out of the playlist, in one call as an
    /// add is. Every copy of a track goes with it, so one that had two
    /// rows is named once.
    pub async fn remove_tracks_from_playlist(&self, uuid: &str, rows: &[TrackId]) -> Result<()> {
        let mut seen = HashSet::new();
        let ids: Vec<String> = (rows.iter())
            .filter(|id| seen.insert(*id))
            .map(|id| id.0.clone())
            .collect();
        let remove = async { self.api.remove_tracks_from_playlist(uuid, &ids).await };
        self.changing(uuid, async { remove.await.map_err(error) })
            .await
    }

    /// Puts the playlist in the order `wanted`, from the order `seen` the
    /// service last had; it refuses when its order is no longer that.
    pub async fn reorder_playlist(
        &self,
        uuid: &str,
        seen: &[String],
        wanted: &[String],
    ) -> Result<()> {
        let reorder = async {
            self.feature::<dyn PlaylistOrder>("the service cannot reorder a playlist")?
                .reorder_playlist(uuid, seen, wanted)
                .await
                .map_err(error)
        };
        self.changing(uuid, reorder).await
    }

    pub async fn playlists(&self) -> Result<Vec<Playlist>> {
        let lists = read_and_kept(&self.saved.playlists, self.api.playlists());
        let lists = lists.await.map_err(error)?;
        Ok(lists.into_iter().map(playlist).collect())
    }

    /// The folders the account files its playlists into, with what sits
    /// beside them at the top, in the service's order; none where the
    /// service keeps no folders. A playlist the list holds and this leaves
    /// out sits at the top.
    pub async fn playlist_outline(&self) -> Result<Option<Vec<Filed>>> {
        let Some(folders) = self.features.get::<dyn PlaylistFolders>() else {
            return Ok(None);
        };
        let outline = folders.playlist_outline().await.map_err(error)?;
        Ok(Some(outline.into_iter().map(filed).collect()))
    }

    /// Whether the folders can be made, renamed, deleted and filed into.
    pub fn edits_folders(&self) -> bool {
        self.features.has::<dyn FolderEdits>()
    }

    /// Whether `entry` can go into a folder: most can, but not a TIDAL
    /// mix, which is listed beside the playlists.
    pub fn files(&self, entry: &Entry) -> bool {
        let edits = self.features.get::<dyn FolderEdits>();
        edits.is_some_and(|edits| edits.files(&filed_as(entry)))
    }

    /// Makes an empty folder `name` in `parent`, or at the top, and
    /// answers its id.
    pub async fn create_folder(&self, name: &str, parent: Option<&str>) -> Result<String> {
        let parent = parent.map(music::ItemId::read);
        let edits = self.feature::<dyn FolderEdits>(NO_FOLDER_EDITS)?;
        let made = edits.create_folder(name, parent.as_ref()).await;
        Ok(made.map_err(error)?.to_string())
    }

    pub async fn rename_folder(&self, id: &str, name: &str) -> Result<()> {
        let edits = self.feature::<dyn FolderEdits>(NO_FOLDER_EDITS)?;
        let renamed = edits.rename_folder(&music::ItemId::read(id), name).await;
        renamed.map_err(error)
    }

    /// Deletes the folder `id`. A service may delete what still sits in
    /// it along with it, so the caller moves that out first.
    pub async fn delete_folder(&self, id: &str) -> Result<()> {
        let edits = self.feature::<dyn FolderEdits>(NO_FOLDER_EDITS)?;
        let deleted = edits.delete_folder(&music::ItemId::read(id)).await;
        deleted.map_err(error)
    }

    /// Moves `entry` to the end of `folder`, or to the top.
    pub async fn move_to_folder(&self, entry: &Entry, folder: Option<&str>) -> Result<()> {
        let folder = folder.map(music::ItemId::read);
        let edits = self.feature::<dyn FolderEdits>(NO_FOLDER_EDITS)?;
        let moved = edits
            .move_to_folder(&filed_as(entry), folder.as_ref())
            .await;
        moved.map_err(error)
    }

    pub async fn albums(&self) -> Result<Vec<Album>> {
        let albums = match self.whole() {
            true if self.shape.editable() => {
                read_and_kept(&self.saved.all_albums, self.api.all_albums()).await
            }
            true => self.api.all_albums().await,
            false => read_and_kept(&self.saved.albums, self.api.saved_albums()).await,
        }
        .map_err(error)?;
        Ok(albums.into_iter().map(album).collect())
    }

    /// The Artists section: those followed, or every artist where the
    /// library is a server or a folder of files. Such a library can list
    /// only the artists its albums are by, and one followed who is but a
    /// guest on a song comes after them, as in Sonora.
    pub async fn artists(&self) -> Result<Vec<Artist>> {
        if !self.whole() {
            let followed = self.api.saved_artists().await.map_err(error)?;
            return Ok(followed.into_iter().map(artist).collect());
        }
        let mut artists = self.api.all_artists().await.map_err(error)?;
        // Apple Music lists everyone, and would be walked once more for it.
        if self.service() != Some(crate::config::ProviderKind::Apple) {
            match self.api.saved_artists().await {
                Ok(followed) => {
                    let listed: HashSet<_> = artists.iter().map(|a| a.id.clone()).collect();
                    let guests = followed.into_iter().filter(|a| !listed.contains(&a.id));
                    // Theirs is the day they were followed: the others have
                    // the day they came to the library, or none.
                    artists.extend(guests.map(|a| music::SavedArtist {
                        added_at: None,
                        ..a
                    }));
                }
                Err(e) => tracing::warn!("no followed artists: {e:#}"),
            }
        }
        Ok(artists.into_iter().map(artist).collect())
    }

    /// Whether the service tells when something became a favourite. These
    /// two say nothing of it: what they date a favourite by is the day its
    /// file reached the library.
    fn dates_likes(&self) -> bool {
        use crate::config::ProviderKind::{Jellyfin, Plex};
        !matches!(self.service(), Some(Jellyfin | Plex))
    }

    /// The Tracks section: the stars, or every track where the library is
    /// a server or a folder of files; and the favourites among them, each
    /// with when it was liked where the service tells. Every track says nothing of which ones are starred, so there
    /// the stars are read apart: taken from the list, they would mark every
    /// track, and `A` would take a star off one that has none. They are
    /// extra there, as the rail under an album is: a service that cannot
    /// answer for them leaves them unread, and the hearts as they were,
    /// rather than no list. A session it no longer takes still signs out.
    pub async fn favourite_tracks(&self) -> Result<(Vec<Track>, Option<Vec<Loved>>)> {
        let dated = self.dates_likes();
        if !self.whole() {
            let saved = read_and_kept(&self.saved.songs, self.api.saved_tracks());
            let saved = saved.await.map_err(error)?;
            let favourites = Some(loved(&saved, dated));
            return Ok((self.tracks(saved), favourites));
        }
        // The two song walks one after the other: on Apple Music each goes
        // through the whole library, and both at once can run into its rate
        // limit, which would drop the stars.
        let all = match self.shape.editable() {
            true => read_and_kept(&self.saved.all_songs, self.api.all_tracks()).await,
            false => self.api.all_tracks().await,
        };
        let all = self.tracks(all.map_err(error)?);
        let saved = match self.api.saved_tracks().await.map_err(error) {
            Ok(saved) => Some(loved(&saved, dated)),
            Err(Error::Unauthorized) => return Err(Error::Unauthorized),
            Err(e) => {
                tracing::warn!("no favourite tracks: {e}");
                None
            }
        };
        // Last, so a file deleted while the stars were read is left out too.
        Ok((self.on_disk(all), saved))
    }

    /// Those of `playlists` that hold the track `id`. Each is read the
    /// first time it is asked about, and again once it changed here; one
    /// on disk every time, as its file changes without a word. One that
    /// cannot be read is left out.
    pub async fn holding(&self, id: &TrackId, playlists: &[String]) -> Vec<String> {
        let id = music::TrackId::from(id.as_str());
        let _reading = self.memberships.reading.lock().await;
        // Each with how many of its covers are wanted: none.
        let (requests, changes): (Vec<(String, usize)>, _) = {
            let known = self.memberships.known();
            let unread = |uuid: &&String| !known.tracks.contains_key(*uuid);
            let unread = playlists.iter().filter(unread).cloned();
            (unread.map(|uuid| (uuid, 0)).collect(), known.changes)
        };
        let read = self.api.playlist_memberships(&requests).await;
        let mut fresh = HashMap::new();
        for ((uuid, _), read) in requests.into_iter().zip(read) {
            match read {
                Ok(membership) => drop(fresh.insert(uuid, membership.tracks)),
                Err(error) => tracing::info!(%error, "what the playlist {uuid} holds not read"),
            }
        }
        let mut known = self.memberships.known();
        let held = |uuid: &&String| {
            let tracks = fresh.get(*uuid).or_else(|| known.tracks.get(*uuid));
            tracks.is_some_and(|tracks| tracks.contains(&id))
        };
        let holding = playlists.iter().filter(held).cloned().collect();
        if known.changes == changes {
            fresh.retain(|uuid, _| !music::ItemId::read(uuid).is_local());
            known.tracks.extend(fresh);
        }
        holding
    }

    /// Read off the saved listings: sonora has no list of ids on its own.
    /// Every playlist listed is in the library, the saved mixes among them.
    /// Each listing stands alone: one the service cannot answer for leaves
    /// that kind unread, not the other two with it.
    pub async fn favourite_ids(&self) -> FavouriteIds {
        let asked = self.ask();
        let (albums, artists, playlists) = tokio::join!(
            self.api.saved_albums(),
            self.api.saved_artists(),
            self.api.playlists()
        );
        let day = |added: Option<i64>| added.filter(|_| self.dates_likes()).map(iso_time);
        FavouriteIds {
            albums: ids("albums", albums, |a| (a.id.to_string(), day(a.added_at))),
            artists: ids("artists", artists, |a| (a.id.to_string(), day(a.added_at))),
            playlists: ids("playlists", playlists, |p| p.id.to_string()),
            asked,
        }
    }

    /// The place among the readings of the favourites of the one about to
    /// be asked for. Two can be under way at once and land in either order,
    /// and the later asked for is the newer news.
    pub fn ask(&self) -> u64 {
        READINGS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    /// The place of the last reading of the favourites asked for: a change
    /// made now is newer than it.
    pub fn last_asked() -> u64 {
        READINGS.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// What plays, for the record a service keeps on its own server: Plex,
    /// a Subsonic server and Jellyfin hear whether the track plays, is
    /// paused or stopped, and where, and each finished listen; Apple Music
    /// each track that began. A service that keeps none makes no request.
    pub async fn report(&self, id: &TrackId, report: music::Report, at: Duration) -> Result<()> {
        self.api.report(&id.0, report, at).await.map_err(error)
    }

    /// What the service says the account played, on any device, newest
    /// first: its newest page, or the one the cursor `from` of the page
    /// before points at, with the cursor of the page after where there is
    /// one. A service that keeps no such list answers with nothing. Each is
    /// a song of this service, with no day named: the one it carries is
    /// when it was played, not when it joined a library.
    pub async fn account_plays(&self, from: Option<&str>) -> Result<(Vec<Track>, Option<String>)> {
        let page = self.api.recently_played_page(from).await.map_err(error)?;
        let mut plays = self.tracks(page.tracks);
        for play in &mut plays {
            play.service = Some(self.slug().to_owned());
            play.added = None;
        }
        Ok((plays, page.next))
    }

    /// A finished listen that began `at`.
    pub async fn played(&self, id: &TrackId, at: SystemTime) -> Result<()> {
        self.api.played(&id.0, at).await.map_err(error)
    }

    /// One track's stretch of playback, for a service that counts plays
    /// from what its players say they streamed, with the album or playlist
    /// it was queued from.
    pub async fn streamed(&self, s: &Streamed) -> Result<()> {
        let stream = music::Stream {
            track_id: s.id.0.clone(),
            context: s.from.as_ref().and_then(Context::collection).cloned(),
            started: s.started,
            ended: s.ended,
            played: s.played,
            stretches: s.parts.clone(),
            began: s.began,
            stopped: s.stopped,
            shuffle: s.shuffle,
        };
        self.api.streamed(stream).await.map_err(error)
    }

    /// A track that began, one more play where a service counts them so,
    /// and the playlist or station it was queued from: Apple Music files
    /// the play under it.
    pub async fn report_play(&self, id: &TrackId, from: Option<&Context>) -> Result<()> {
        let from = from.and_then(Context::played_from);
        self.api.report_play(&id.0, from).await.map_err(error)
    }

    pub async fn set_track_favourite(&self, id: &TrackId, on: bool) -> Result<()> {
        self.api.set_track_saved(&id.0, on).await.map_err(error)?;
        let hearted = &self.saved.hearted;
        hearted.store(true, std::sync::atomic::Ordering::SeqCst);
        if !on {
            let id = music::TrackId::from(id.as_str());
            let_go(&self.saved.songs, |song| song.id.as_ref() == Some(&id));
        }
        Ok(())
    }

    pub async fn set_favourite(&self, what: &Favourable, on: bool) -> Result<()> {
        let api = &self.api;
        match what {
            Favourable::Artist(id) => api.set_artist_saved(id, on).await,
            Favourable::Album(id) => api.set_album_saved(id, on).await,
            Favourable::Playlist(id) => match on {
                true => api.add_playlist_to_library(id).await,
                false => api.remove_playlist_from_library(id).await,
            },
        }
        .map_err(error)?;
        match what {
            Favourable::Album(id) if !on => {
                let_go(&self.saved.albums, |album| album.id.as_str() == id);
            }
            Favourable::Playlist(id) if !on => {
                let_go(&self.saved.playlists, |list| list.id.as_str() == id);
            }
            _ => {}
        }
        Ok(())
    }

    pub async fn playlist_tracks(&self, uuid: &str) -> Result<Vec<Track>> {
        let peek = Peek::Playlist(uuid.to_owned());
        let read = self.read_playlist(uuid);
        self.playlists_ahead.open(&peek, read).await
    }

    async fn read_playlist(&self, uuid: &str) -> Result<Vec<Track>> {
        // Spotify gives the songs alone with the ids of the accounts that
        // added them, and with their names as part of the playlist, where
        // more than one account did.
        let tracks = match self.service() {
            Some(crate::config::ProviderKind::Spotify) => {
                self.api.playlist(uuid).await.map(|read| read.tracks)
            }
            _ => self.api.playlist_tracks(uuid).await,
        };
        Ok(self.tracks(tracks.map_err(error)?))
    }

    /// Whether pages of `kind` are cheap enough to read while the cursor
    /// only rests on a card of one: a service whose page fans out into a
    /// request a row, or that bans a burst, turns them down. A folder of
    /// files opens its pages at once anyway, and one held would go on
    /// listing a file deleted since.
    pub fn reads_ahead(&self, kind: music::MediaKind) -> bool {
        !self.deletes_files() && self.api.reads_ahead(kind)
    }

    /// Whether `peek`'s page is read ahead, or on its way.
    pub fn holds_ahead(&self, peek: &Peek) -> bool {
        self.pages_ahead.holds(peek) || self.playlists_ahead.holds(peek)
    }

    /// Reads `peek`'s page for the opening to come.
    pub async fn read_ahead(&self, peek: &Peek) -> Result<()> {
        let read = async {
            match peek {
                Peek::Album(id) => self.pages_ahead.ahead(peek, self.read_album(id)).await,
                Peek::Artist(id) => self.pages_ahead.ahead(peek, self.read_artist(id)).await,
                Peek::Playlist(uuid) => {
                    (self.playlists_ahead)
                        .ahead(peek, self.read_playlist(uuid))
                        .await
                }
            }
        };
        let late = || Error::Other(format!("no answer in {PATIENCE:?}"));
        let read = (tokio::time::timeout(PATIENCE, read).await).unwrap_or_else(|_| Err(late()));
        // Let go, so the next rest on its card tries again.
        if read.is_err() {
            self.forget_ahead(peek);
        }
        read
    }

    fn forget_ahead(&self, peek: &Peek) {
        self.pages_ahead.forget(peek);
        self.playlists_ahead.forget(peek);
    }

    /// Makes `change` to the playlist `uuid`, then lets go of its read
    /// ahead: one made before the change landed, even while it was on its
    /// way, would show the playlist as it was.
    async fn changing<R>(&self, uuid: &str, change: impl Future<Output = Result<R>>) -> Result<R> {
        let changed = change.await;
        self.forget_ahead(&Peek::Playlist(uuid.to_owned()));
        self.memberships.forget(uuid);
        changed
    }

    /// Every song of an artist once, the newest record first and each
    /// record in its own order, as Sonora's page of an artist's songs
    /// lists them: what "See all" opens over the top tracks of their
    /// page. The service answers with all of them or fails.
    ///
    /// The listener's favourites by the artist are among them as they
    /// were favourited, a copy from another record in place of the one
    /// listed: the list narrowed to the favourites then holds every one.
    pub async fn artist_tracks(&self, id: &str) -> Result<Vec<Track>> {
        let peek = Peek::Artist(id.to_owned());
        let read = async { self.api.all_artist_tracks(id).await.map_err(error) };
        // Songs that cannot be read are said at once, the stars left there.
        let stars = async { Ok(self.stars().await) };
        let (songs, saved) = tokio::try_join!(self.songs.kept(&peek, read), stars)?;
        let theirs = |track: &&music::Track| {
            let mut credited = track.artist_refs.iter().filter_map(|by| by.id.as_ref());
            credited.any(|by| by.as_str() == id)
        };
        let records = self.records_of(id).await;
        let mut songs = music::with_favorites(songs, saved.iter().filter(theirs), &records);
        // A favourite on none of their records comes with the day it was
        // liked, which this list has no column for, as Sonora's has none.
        songs.iter_mut().for_each(|song| song.added_at = None);
        Ok(self.on_disk(self.tracks(songs)))
    }

    /// The saved songs as last read, read again once a heart was set or
    /// taken off here since: a song liked a moment ago is a favourite by
    /// its artist too.
    async fn stars(&self) -> Vec<music::Track> {
        {
            use std::sync::atomic::Ordering::SeqCst;
            let mut kept = self.saved.songs.lock().await;
            if self.saved.hearted.swap(false, SeqCst) {
                kept.take();
            }
        }
        let songs = kept_or_read(&self.saved.songs, self.api.saved_tracks()).await;
        songs.unwrap_or_default()
    }

    /// The artist's records as their page last opened reads them, the
    /// singles it read since among them: they date the favourites a
    /// service lists without the day they came out. None where that page
    /// was opened too long ago, and those favourites then go by the song
    /// they stand for, or close the list.
    async fn records_of(&self, artist: &str) -> Vec<music::Album> {
        let feed = {
            let feeds = self.feeds();
            let theirs = feeds.iter().find(|(of, _)| of == artist);
            theirs.map(|(_, feed)| feed.clone())
        };
        match feed {
            Some(feed) => feed.records().await,
            None => Vec::new(),
        }
    }

    /// The album's tracks alone, without the rail a page of it draws.
    pub async fn album_tracks(&self, id: &str) -> Result<Vec<Track>> {
        let tracks = self.api.album_tracks(id).await.map_err(error)?;
        Ok(self.on_disk(self.tracks(tracks)))
    }

    /// The album's tracks, and what to ask its service with for what it
    /// lists under them, which [`Self::album_rail`] reads: the page does
    /// not wait for it, and one read ahead for a card never asks.
    pub async fn album_page(&self, id: &str, title: &str) -> Result<ArtistPage> {
        let peek = Peek::Album(id.to_owned());
        let page = self.pages_ahead.open(&peek, self.read_album(id)).await?;
        // Named as the card was: the view waiting for this reply is headed
        // by the card's title.
        Ok(ArtistPage {
            name: title.to_owned(),
            ..page
        })
    }

    async fn read_album(&self, id: &str) -> Result<ArtistPage> {
        let detail = self.api.album(id).await.map_err(error)?;
        let rail = RailOf {
            id: id.to_owned(),
            album: detail.album.clone(),
        };
        Ok(ArtistPage {
            kind: PageKind::Album,
            id: id.to_owned(),
            about: Some(super::song::about_album(&detail.album, detail.tracks.len())),
            rail: Some(rail),
            picture: detail.album.cover_large.or(detail.album.cover),
            top_tracks: self.on_disk(self.tracks(detail.tracks)),
            ..ArtistPage::default()
        })
    }

    /// What the service lists under the songs of the album a page is
    /// `of`, held for a minute as a page read ahead is: opening the album
    /// again asks the service nothing.
    pub async fn album_rail(&self, of: &RailOf) -> Result<AlbumRail> {
        let peek = Peek::Album(of.id.clone());
        self.rails.kept(&peek, self.read_rail(of)).await
    }

    async fn read_rail(&self, of: &RailOf) -> Result<AlbumRail> {
        // Most services find it through the album's artist, and list
        // nothing when none is named: the first credited who has a page,
        // as Sonora asks.
        let mut credited = of.album.artist_refs.iter();
        let by = credited.find_map(|artist| artist.id.as_ref());
        let by = by.map(music::ItemId::as_str);
        let rail = self.api.album_catalogue(&of.id, by).await;
        let rail = rail.map_err(error)?;
        // Headed as Sonora heads them: more by the artist where every one
        // shares an artist with the album, records like it otherwise.
        let own = (rail.also_like.iter()).all(|other| other.shares_artist(&of.album));
        let albums: Vec<Album> = rail.also_like.into_iter().map(album).collect();
        let (by_artist, related) = match own {
            true => (albums, Vec::new()),
            false => (Vec::new(), albums),
        };
        Ok(AlbumRail {
            versions: rail.versions.into_iter().map(album).collect(),
            by_artist,
            related,
            artists: rail.similar.into_iter().map(artist).collect(),
        })
    }

    /// The artists the service lists as similar to the artist `id`; none
    /// where it lists no such thing. Held for the minute, as the page they
    /// go under is.
    pub async fn similar_artists(&self, id: &str) -> Result<Vec<Artist>> {
        let read = async {
            let similar = self.api.similar_artists(id).await.map_err(error)?;
            Ok(similar.into_iter().map(artist).collect())
        };
        self.similar.kept(&Peek::Artist(id.to_owned()), read).await
    }

    /// What the album `id` says of itself now, for a page already open.
    pub async fn about_album(&self, id: &str) -> Result<crate::library::AboutAlbum> {
        let detail = self.api.album(id).await.map_err(error)?;
        let listed = detail.tracks.len();
        Ok(super::song::about_album(&detail.album, listed))
    }

    /// The artist's page, with what the service fills in once its overview
    /// is up: the whole of the records, the top tracks as it ranks them,
    /// and what the artist appears on.
    pub async fn artist_page(&self, id: &str) -> Result<ArtistPage> {
        let peek = Peek::Artist(id.to_owned());
        let page = self.pages_ahead.open(&peek, self.read_artist(id)).await?;
        if let Some(feed) = &page.releases {
            let mut feeds = self.feeds();
            feeds.retain(|(artist, _)| artist != id);
            feeds.truncate(FEEDS - 1);
            feeds.insert(0, (id.to_owned(), feed.clone()));
        }
        Ok(page)
    }

    fn feeds(&self) -> std::sync::MutexGuard<'_, Vec<(String, ReleaseFeed)>> {
        let feeds = self.feeds.lock();
        feeds.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn read_artist(&self, id: &str) -> Result<ArtistPage> {
        let (artist, more) = tokio::join!(self.api.artist(id), self.api.artist_catalogue(id, &[]));
        let mut artist = artist.map_err(error)?;
        let more = more.unwrap_or_else(|e| {
            tracing::warn!("the page of the artist {id} is not filled in: {e:#}");
            Default::default()
        });
        // A list filled in replaces the overview's, which may hold the
        // start of it alone: TIDAL's has the first albums and none of the
        // EPs and singles, YouTube Music's ten of each.
        if !more.albums.is_empty() {
            artist.albums = more.albums;
        }
        if !more.top_tracks.is_empty() {
            artist.top_tracks = more.top_tracks;
        }
        let (records, ranked) = (artist.albums.clone(), artist.top_tracks.len());
        let mut page = page(id, artist);
        let feed = ReleaseFeed::of(Arc::clone(&self.api), id, records, ranked);
        page.releases = Some(feed);
        let appears_on = music::editions::distinct(more.appears_on);
        page.appears_on = appears_on.into_iter().map(album).collect();
        page.playlists = more.playlists.into_iter().map(playlist).collect();
        // The service tells whose files they are, not the id, which is text
        // here and a server's to write.
        let own_files = self.deletes_files();
        page.picture = (page.picture).filter(|address| drawable(address, own_files));
        self.mark_art(&mut page.top_tracks);
        page.top_tracks = self.on_disk(page.top_tracks);
        Ok(page)
    }

    pub async fn track(&self, id: &TrackId) -> Result<Track> {
        let mut song = track(self.api.track(&id.0).await.map_err(error)?);
        self.mark_art([&mut song]);
        Ok(song)
    }

    /// A song's own page, read as Sonora's song page reads it: the song
    /// and who is credited on it, then its album. Only the song is
    /// needed: what else fails leaves its part of the page out.
    pub async fn song(&self, id: &TrackId) -> Result<SongPage> {
        let credits = tokio::time::timeout(CREDITS_DEADLINE, self.api.credits(&id.0));
        // A service whose song pages tell more than its lists, as YouTube
        // Music's name every artist and the album, is asked for the page.
        let pages = self.features.get::<dyn SongPages>();
        let song = async {
            match &pages {
                Some(pages) => pages.song_track(&id.0).await,
                None => self.api.track(&id.0).await,
            }
        };
        let (song, credits) = tokio::join!(song, credits);
        let song = song.map_err(error)?;
        let credits = match credits {
            Ok(Ok(credits)) => credits,
            Ok(Err(e)) => {
                tracing::warn!("no credits for {}: {e:#}", id.0);
                Vec::new()
            }
            Err(_) => {
                tracing::warn!("the credits for {} took too long", id.0);
                Vec::new()
            }
        };
        let album = self.album_around(&song).await;
        let mut page = super::song::song_page(song, &credits, album.as_ref());
        let around = page.place.iter_mut().flat_map(|place| &mut place.tracks);
        self.mark_art(around.chain([&mut page.track]));
        Ok(page)
    }

    /// The album `song` is on, without the files deleted since it was read.
    async fn album_around(&self, song: &music::Track) -> Option<music::AlbumDetail> {
        let album = song.album_id.as_ref()?;
        let mut album = self.api.album(album.as_str()).await.ok()?;
        let deleted = self.deleted.lock().unwrap_or_else(|e| e.into_inner());
        let id = |t: &music::Track| track_id(t.id.clone().unwrap_or_default());
        album.tracks.retain(|t| !deleted.contains(&id(t)));
        Some(album)
    }

    /// Larger pictures of the cover `track` is listed with, best first, as
    /// Sonora's full-screen player picks them: the one the service names
    /// from that cover's address, or else the album's own, then the
    /// original where the service names that too. None for a file, whose
    /// cover is the whole picture already.
    pub async fn larger_covers(&self, track: &Track) -> Vec<String> {
        let listed = track.cover.as_deref();
        let Some(cover) = listed.filter(|url| !url.starts_with("file://")) else {
            return Vec::new();
        };
        let large = match self.api.cover_at(cover, music::CoverSize::Large) {
            Some(large) => Some(large),
            None => {
                let albums = self.album_cover(track).await;
                albums.or_else(|| self.extras.larger_cover(cover))
            }
        };
        let original =
            (large.as_deref()).and_then(|large| self.api.cover_at(large, music::CoverSize::Full));
        let found = [original, large].into_iter().flatten();
        found.filter(|url| url != cover).collect()
    }

    async fn album_cover(&self, track: &Track) -> Option<String> {
        let album = self.api.album(track.album_id.as_deref()?).await;
        album
            .inspect_err(|error| tracing::warn!("no larger cover: {error:#}"))
            .ok()?
            .album
            .cover_large
    }

    /// The picture of the artist `id`, for the Discord status: none where
    /// the service has none, and why where it could not say.
    pub async fn portrait(&self, id: String) -> std::result::Result<Option<String>, String> {
        let mut found = self.api.artist_images(vec![id.clone()]).await;
        found
            .as_mut()
            .map(|found| found.remove(&id))
            .map_err(|error| format!("{error:#}"))
    }

    /// Portraits for the artists shown without a picture: no request at all
    /// when none lacks one, and none at all when the lookup fails.
    async fn portraits(&self, wanted: Vec<String>) -> std::collections::HashMap<String, String> {
        if wanted.is_empty() {
            return Default::default();
        }
        let found = self.api.artist_images(wanted).await;
        let mut found = found
            .inspect_err(|error| tracing::warn!("no portraits: {error:#}"))
            .unwrap_or_default();
        found.retain(|_, address| drawable(address, self.deletes_files()));
        found
    }

    /// Tracks, albums, playlists and artists, the best first: what the
    /// service found and what of the library fits, ranked as on Sonora's
    /// search page. Asked in one go, which a service that can answers in
    /// one request.
    /// Each kind is handed to `show` with the ones before it as it lands,
    /// so a quick kind shows while a slow one is still on its way, as on
    /// Sonora's search page; the portraits wait for the whole answer.
    /// With the results comes what a kind that failed said, if one did.
    /// No service searches the stations its server keeps: they are listed
    /// beside the search and ranked with the whole answer, and a server that
    /// cannot list them, or not in time, leaves it without any.
    pub async fn search(
        &self,
        query: &str,
        mut show: impl FnMut(Results),
    ) -> Result<(Results, Option<String>)> {
        let mine = self.library_read();
        let (preview, mut parts) = tokio::sync::mpsc::channel(4);
        let mut landed = Catalog::default();
        let showing = async {
            while let Some(part) = parts.recv().await {
                landed.put(part);
                let mut results = self.ranked(query, &landed, &mine, &[]);
                // As on Sonora's page, nothing is the best of a part.
                results.best = None;
                give_faces(&mut results.artists, &Default::default(), [&landed, &mine]);
                show(results);
            }
        };
        let listing = async {
            if !self.keeps_stations() {
                return Vec::new();
            }
            let listed = tokio::time::timeout(STATIONS_DEADLINE, self.radio_stations()).await;
            let listed = listed.unwrap_or_else(|late| Err(Error::Other(late.to_string())));
            listed
                .inspect_err(|error| tracing::warn!("no stations to search: {error}"))
                .unwrap_or_default()
        };
        let search = self.api.search_with_preview(query, preview);
        let (found, (), stations) = tokio::join!(search, showing, listing);
        let (found, trouble) = kept(found)?;
        let mut results = self.ranked(query, &found, &mine, &stations);
        let unpictured = results.artists.iter().filter(|a| a.picture.is_none());
        let portraits = self.portraits(unpictured.map(|a| a.id.clone()).collect());
        give_faces(&mut results.artists, &portraits.await, [&found, &mine]);
        Ok((results, trouble))
    }

    /// What of the library was read so far, for a search to rank beside what
    /// the service finds: a list being read again is left out rather than
    /// waited for.
    fn library_read(&self) -> Catalog {
        fn read<T: Clone>(kept: &tokio::sync::Mutex<Option<Vec<T>>>) -> Vec<T> {
            let kept = kept.try_lock().ok();
            kept.and_then(|kept| kept.clone()).unwrap_or_default()
        }
        let saved = &self.saved;
        let (songs, albums) = match self.whole() {
            true => (&saved.all_songs, &saved.all_albums),
            false => (&saved.songs, &saved.albums),
        };
        Catalog {
            tracks: read(songs),
            albums: read(albums),
            playlists: read(&saved.playlists),
            ..Default::default()
        }
    }

    /// What a search shows of what the service `found` and of what is
    /// `mine`, as Sonora ranks them: what is the listener's own first among
    /// equals. An artist without a page of their own is none to show.
    fn ranked(
        &self,
        query: &str,
        found: &Catalog,
        mine: &Catalog,
        stations: &[music::RadioStation],
    ) -> Results {
        use logic::search::{Hit, SearchRows};
        // A server or a folder of files holds nothing but the listener's own,
        // and its own search goes through all of it.
        let mine = match self.whole() && !self.shape.editable() {
            true => found,
            false => mine,
        };
        // Under every id it goes by, as a video on YouTube and its song.
        let ids = mine.tracks.iter();
        let ids = ids.flat_map(|song| song.id.iter().chain(&song.meta.aliases));
        let held: HashSet<&music::TrackId> = ids.collect();
        let rows = SearchRows {
            tracks: &[&mine.tracks],
            albums: &[&mine.albums],
            playlists: &[&mine.playlists],
        };
        let kept = |id: &music::TrackId| held.contains(id);
        let kept_stations: Vec<_> = stations.iter().collect();
        let faces = Default::default();
        let hits = logic::search::rank_kept(rows, &kept, &kept_stations, found, &faces, query);

        let listed = |id: &music::ItemId| {
            let mut albums = mine.albums.iter().chain(&found.albums);
            albums.find(|a| a.id == *id).cloned()
        };
        let (mut tracks, mut albums) = (Vec::new(), Vec::new());
        let (mut artists, mut playlists) = (Vec::new(), Vec::new());
        let mut stations = Vec::new();
        // The first of them that is shown: a folder's index may list a file
        // deleted here a while longer.
        let shown = |hit: &&Hit| match hit {
            Hit::Song(song) => !self.on_disk(self.tracks(vec![*song.clone()])).is_empty(),
            hit => hit.opens(),
        };
        let best = hits.iter().find(shown).and_then(kind_of);
        for hit in hits {
            match hit {
                Hit::Song(track) => tracks.push(*track),
                // One that only a song names has no more than the song says.
                Hit::Album(hit) => {
                    albums.push(listed(&hit.id).unwrap_or_else(|| music::Album {
                        id: hit.id,
                        name: hit.name,
                        artists: hit.artists,
                        artist_refs: hit.artist_refs,
                        cover: hit.cover,
                        year: hit.year,
                        ..Default::default()
                    }));
                }
                Hit::Artist(hit) => artists.extend(hit.id.map(|id| {
                    artist(music::SavedArtist {
                        id,
                        name: hit.name,
                        cover: hit.cover,
                        ..Default::default()
                    })
                })),
                Hit::Playlist(hit) => {
                    let mut lists = mine.playlists.iter().chain(&found.playlists);
                    playlists.extend(lists.find(|p| p.id == hit.id).cloned());
                }
                Hit::Radio(station) => stations.push(*station),
                // Only a link finds these.
                Hit::Station(_) | Hit::Account(_) => {}
            }
        }
        let id = |t: &music::Track| t.id.as_ref().map(ToString::to_string).unwrap_or_default();
        let mut tracks = and_the_rest(tracks, found.tracks.clone(), id);
        // The library's copy says when it was added, which would give the
        // list a column for that alone.
        tracks.iter_mut().for_each(|track| track.added_at = None);
        let albums = and_the_rest(albums, found.albums.clone(), |a| a.id.to_string());
        let playlists = and_the_rest(playlists, found.playlists.clone(), |p| p.id.to_string());
        let named = found.artists.iter().cloned().map(artist).collect();
        let artists = and_the_rest(artists, named, |a| a.id.clone());
        Results {
            query: query.to_owned(),
            artists,
            tracks: self.on_disk(self.tracks(tracks)),
            albums: albums.into_iter().map(album).collect(),
            playlists: playlists.into_iter().map(playlist).collect(),
            stations,
            best,
        }
    }

    /// The home page, given to `page` as it is read: the service's feed,
    /// with what it played lately and its picks ahead of it, and then,
    /// where the service picks nothing itself, the page again with Quick
    /// picks mixed from the library, as Sonora fills them. The mix reads
    /// the library and a radio, which the page does not wait for.
    pub async fn home(&self, skip_ai: bool, mut page: impl FnMut(Home)) -> Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        let reading = self.home_reads.fetch_add(1, SeqCst) + 1;
        let feed = self.api.home().await.map_err(error)?;
        let unpicked = feed.quick_picks.as_ref().is_none_or(Vec::is_empty);
        let decked = !feed.listen_again.is_empty();
        let recent = recent(&feed).to_vec();
        let shelves = self.with_portraits(feed_shelves(feed)).await;
        let first = self.rows(self.items_on_disk(shelves.clone()));
        // An empty page is drawn from the collection: one a mix may yet
        // fill waits for it, rather than be drawn so and then replaced.
        let waits = unpicked && first.rows.is_empty();
        if !waits {
            page(first.clone());
        }
        let mix = match unpicked {
            true => self.library_mix(&recent, skip_ai).await,
            false => Vec::new(),
        };
        // Read again since: the mix would put this older page back.
        if self.home_reads.load(SeqCst) != reading {
            return Ok(());
        }
        match mix.is_empty() {
            true if waits => page(first),
            true => {}
            false => page(self.rows(self.items_on_disk(with_mix(shelves, decked, &mix)))),
        }
        Ok(())
    }

    /// Quick picks for a service that picks nothing: songs and albums of
    /// the library and songs like them from its radio, without those made
    /// by AI where `skip_ai` asks. Mixed from the saved songs and albums
    /// as the library last read them, or read for it; where no song is
    /// saved, from those of `recent`, the playlists and albums played
    /// lately.
    async fn library_mix(&self, recent: &[GenreItem], skip_ai: bool) -> Vec<GenreItem> {
        let songs = kept_or_read(&self.saved.songs, self.api.saved_tracks()).await;
        let albums = kept_or_read(&self.saved.albums, self.api.saved_albums()).await;
        // Saved songs that could not be read are not none.
        let recent = songs.as_ref().map_or(&[][..], |_| recent);
        let (songs, albums) = (songs.unwrap_or_default(), albums.unwrap_or_default());
        if songs.is_empty() && albums.is_empty() && recent.is_empty() {
            return Vec::new();
        }
        let radio = self.features.get::<dyn Radio>();
        let (api, marks) = (Some(&*self.api), self.marks(skip_ai));
        logic::home::library_mix(api, &songs, &albums, recent, radio.as_deref(), marks).await
    }

    /// The station as the playlist the service keeps it as, when it keeps
    /// one and it has tracks.
    async fn named_radio(
        &self,
        seed: &TrackId,
        skip_ai: bool,
    ) -> anyhow::Result<Option<(Vec<Track>, String)>> {
        let Some(playlist) = self.extras.radio_playlist(&seed.0).await? else {
            return Ok(None);
        };
        let mut tracks = self.api.playlist_tracks(&playlist).await?;
        if let Some(marks) = self.marks(skip_ai) {
            drop_marked(&*marks, &mut tracks).await;
        }
        let tracks = self.tracks(tracks);
        Ok((!tracks.is_empty()).then_some((tracks, playlist)))
    }

    /// The page with a portrait for each artist it shows without one,
    /// where the service has it. Asked for only when one is missing, and
    /// a page is drawn without them rather than not at all.
    async fn with_portraits(&self, sections: Vec<GenreSection>) -> Vec<GenreSection> {
        let portraits = self.portraits(faceless(&sections)).await;
        portrayed(sections, &portraits)
    }

    /// The page a card of Explore or of such a page opens: sonora's page
    /// of the genre, which on TIDAL may be one of the service's own pages.
    pub async fn page_of_rows(&self, path: &str) -> Result<Home> {
        let genre = self.api.genre(path).await.map_err(error)?;
        Ok(self.page_of(genre).await)
    }

    /// Whether the service's editors keep a page of what is new.
    pub fn offers_picks(&self) -> bool {
        self.features.has::<dyn EditorsPicks>()
    }

    /// The page of what the service's editors picked as new.
    pub async fn editors_picks(&self) -> Result<Home> {
        let picks = self.feature::<dyn EditorsPicks>(NO_PICKS)?;
        let page = picks.editors_picks().await.map_err(error)?;
        Ok(self.page_of(page).await)
    }

    /// The home row the service links by `id`, in full, and its name.
    pub async fn shelf_page(&self, id: &str) -> Result<(String, Home)> {
        let shelves = self.feature::<dyn ShelfPages>(NO_SHELF_PAGES)?;
        let page = shelves.shelf_page(id).await.map_err(error)?;
        Ok((page.name.clone(), self.page_of(page).await))
    }

    /// A page of rows as the service gave it: what its editors lead it
    /// with first, under "Featured", each card saying how they file it
    /// where the others say their year, then its shelves.
    async fn page_of(&self, page: music::GenreDetail) -> Home {
        let (badges, items): (Vec<String>, Vec<GenreItem>) = (page.featured.into_iter())
            .map(|f| (f.badge, f.item))
            .unzip();
        let featured = GenreSection {
            title: "Featured".into(),
            items,
            more: None,
        };
        let sections = std::iter::once(featured).chain(page.sections).collect();
        let sections = self.with_portraits(sections).await;
        let mut home = self.rows(self.items_on_disk(sections));
        // With none featured, there are no badges to put on the first row;
        // a pick filed under none keeps its year.
        if let Some(row) = home.rows.first_mut() {
            for (card, badge) in row.cards.iter_mut().zip(badges) {
                if !badge.is_empty() {
                    card.detail = badge;
                }
            }
        }
        home
    }

    /// Whether the service keeps a page for its accounts: without one, a
    /// name it shows, as a playlist's owner, opens nothing.
    pub fn keeps_accounts(&self) -> bool {
        self.features.has::<dyn Profiles>()
    }

    /// What the listener's own page is asked for by: none for a guest, nor
    /// where the service keeps no pages.
    pub fn own_account(&self) -> Option<&str> {
        let own = self.profile.page.as_deref();
        own.filter(|_| self.keeps_accounts())
    }

    /// The accounts around the account `id`, those it follows or those
    /// who follow it: the first page that holds anyone, and the listing
    /// the rest is read from, a page at a time. One that fails before
    /// anyone was read is refused as it is, nothing of it having been
    /// shown to be short of the rest.
    pub async fn people(&self, id: &str, following: bool) -> Result<(Vec<Card>, PeopleFeed)> {
        let circles = self.feature::<dyn Circles>(NO_PEOPLE)?;
        let circle = match following {
            true => music::Circle::Following,
            false => music::Circle::Followers,
        };
        let pages = circles.circle(id, circle).await.map_err(error)?;
        let feed = PeopleFeed {
            api: Arc::clone(&self.api),
            rest: Arc::new(tokio::sync::Mutex::new(Some(pages))),
            own_files: self.deletes_files(),
        };
        let first = feed.page().await.map_err(error)?;
        Ok((first, feed))
    }

    /// Whether `feed` reads from this session, as [`Session::reads`] tells
    /// of an artist's singles.
    pub fn lists(&self, feed: &PeopleFeed) -> bool {
        Arc::ptr_eq(&self.api, &feed.api)
    }

    /// Follows the account `id`, or stops following it.
    pub async fn set_account_followed(&self, id: &str, followed: bool) -> Result<()> {
        let follows = self.feature::<dyn AccountFollows>(NO_ACCOUNT_FOLLOWS)?;
        let done = follows.set_user_followed(id, followed).await;
        done.map_err(error)
    }

    /// The page of the account `id`: who it is and the shelves it shows,
    /// named as Sonora names them.
    pub async fn account_page(&self, id: &str) -> Result<AccountPage> {
        let profiles = self.feature::<dyn Profiles>(NO_ACCOUNTS)?;
        let user = profiles.user(id).await.map_err(error)?;
        let shelf = |shelf: music::UserShelf| GenreSection {
            title: shelf_name(shelf.kind).to_owned(),
            items: shelf.items,
            more: None,
        };
        let shelves = music::GenreDetail {
            sections: user.shelves.into_iter().map(shelf).collect(),
            ..Default::default()
        };
        let own_files = self.deletes_files();
        let about = user.about.as_deref().map(str::trim);
        Ok(AccountPage {
            id: id.to_owned(),
            name: user.who.name,
            handle: user.handle,
            picture: (user.who.avatar).filter(|address| drawable(address, own_files)),
            about: about.filter(|about| !about.is_empty()).map(str::to_owned),
            followers: user.followers,
            following: user.following,
            followed: (user.followed).filter(|_| self.features.has::<dyn AccountFollows>()),
            artist: user.artist.map(|artist| artist.to_string()),
            lists: self.features.has::<dyn Circles>(),
            own: self.profile.page.as_deref() == Some(id),
            rows: self.page_of(shelves).await.rows,
        })
    }

    /// Explore: sonora's genres, which on TIDAL carry the moods and decades
    /// of its own Explore page too.
    pub async fn explore(&self) -> Result<Home> {
        let genres = self.api.genres().await.map_err(error)?;
        Ok(rows(vec![GenreSection {
            title: "Genres".into(),
            items: genres.into_iter().map(GenreItem::Genre).collect(),
            more: None,
        }]))
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_song_is_compared_with_a_hundred_of_its_title_at_most_and_none_is_left_out_uncompared() {
        let intro = |id: String, artist: usize| music::Track {
            id: Some(id.as_str().into()),
            name: "Intro".into(),
            duration: Duration::from_secs(60),
            artist_refs: vec![music::ArtistRef {
                id: Some(music::ItemId::provider(format!("artist-{artist}"))),
                name: format!("Artist {artist}"),
                channel: false,
            }]
            .into(),
            ..Default::default()
        };
        let named = |from: usize, to: usize| -> Vec<_> {
            (from..to).map(|n| intro(format!("{n}"), n)).collect()
        };
        let again = |artist| intro(format!("again-{artist}"), artist);
        let ids = |tracks: Vec<music::Track>| -> Vec<String> {
            let ids = tracks.into_iter().filter_map(|track| track.id);
            ids.map(|id| id.to_string()).collect()
        };
        // By those held: the fifth is found, the hundred and twentieth not.
        let answer = vec![again(5), again(120)];
        assert_eq!(ids(unrepeated(answer, &named(0, 150))), ["again-120"]);
        // And by those of the answer, which all stay.
        let answer = [named(0, 600), vec![again(5), again(120)]].concat();
        let left = ids(unrepeated(answer, &[]));
        assert_eq!((left.len(), &*left[600]), (601, "again-120"));
    }

    #[test]
    fn a_picture_only_this_app_can_fetch_is_not_who_the_others_see() {
        assert_eq!(Session::sample().me(), ("Sam".to_owned(), None));
    }
    #[tokio::test]
    async fn the_new_releases_are_read_eight_artists_to_a_call_and_answered_artist_by_artist() {
        use music::ReleaseType::{Album, Ep, Single};
        let record = |id: &str, name: &str, day: &str, kind, by: &str| music::Album {
            id: music::ItemId::provider(id),
            name: name.into(),
            artists: by.into(),
            release_type: kind,
            release_date: music::ReleaseDate::parse(day),
            ..Default::default()
        };
        let out = |albums: Vec<music::Album>, older| {
            Ok((
                music::ArtistCatalogue {
                    albums,
                    ..Default::default()
                },
                older,
            ))
        };
        let followed: Vec<_> = (1..=9)
            .map(|n| music::SavedArtist {
                id: music::ItemId::provider(format!("a{n}")),
                name: format!("Artist {n}"),
                ..Default::default()
            })
            .collect();
        let mut answers = std::collections::HashMap::new();
        answers.insert(
            "a1".to_string(),
            out(
                vec![
                    record("x", "Xylo", "2026-11-20", Single, "Artist 1"),
                    // Before the day asked for: the service leaves it out
                    // and says there are older ones.
                    record("y", "Yore", "2026-05-01", Album, "Artist 1"),
                    // No day to place it by.
                    record("z", "Zero", "2026", Album, "Artist 1"),
                ],
                false,
            ),
        );
        // Credited to no one, as an artist's own listing leaves them out;
        // and the single both share.
        answers.insert(
            "a2".to_string(),
            out(
                vec![
                    record("w", "Wave", "2026-11-20", Album, ""),
                    record("x", "Xylo", "2026-11-20", Single, "Artist 1"),
                ],
                false,
            ),
        );
        answers.insert("a3".to_string(), Err("rate limited".to_string()));
        answers.insert(
            "a4".to_string(),
            out(
                vec![
                    record("v", "Vivid", "2026-10-01", Ep, "Artist 4"),
                    // The day asked for itself is in.
                    record("e", "Edge", "2026-06-08", Album, "Artist 4"),
                ],
                false,
            ),
        );
        answers.insert("a5".to_string(), out(vec![], true));
        answers.insert("a6".to_string(), out(vec![], false));
        // a7 is not answered for, nor a8 after it; a9, asked for alone,
        // brings the whole call down.
        answers.insert("a8".to_string(), out(vec![], false));
        answers.insert("a9".to_string(), Err("down".to_string()));
        let shelf = std::sync::Arc::new(super::super::Shelf {
            saved_artists: followed.into(),
            releases: Some(answers),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        assert!(session.lists_releases());
        let since = jiff::civil::date(2026, 6, 8);
        let read = session.new_releases(since, None).await.expect("read");

        let heard: Vec<_> = read
            .iter()
            .map(|h| {
                let releases: Vec<_> = (h.releases.iter())
                    .map(|r| {
                        format!(
                            "{} by {} {} {}",
                            r.album.title, r.album.artist, r.day, r.kind
                        )
                    })
                    .collect();
                let releases = releases.join("; ");
                (
                    h.artist.id.as_str(),
                    releases,
                    h.older,
                    h.trouble.as_deref(),
                )
            })
            .collect();
        let none = "the service gave no answer for this artist";
        let both = "Wave by Artist 2 2026-11-20 Album; Xylo by Artist 1 2026-11-20 Single";
        let four = "Vivid by Artist 4 2026-10-01 EP; Edge by Artist 4 2026-06-08 Album";
        let expected = [
            ("a1", "Xylo by Artist 1 2026-11-20 Single", true, None),
            ("a2", both, false, None),
            (
                "a3",
                "",
                false,
                Some("cannot read the artist's releases: rate limited"),
            ),
            ("a4", four, false, None),
            ("a5", "", true, None),
            ("a6", "", false, None),
            ("a7", "", false, Some(none)),
            ("a8", "", false, Some(none)),
            (
                "a9",
                "",
                false,
                Some("the service is down: connection reset"),
            ),
        ];
        let expected: Vec<_> = (expected.into_iter())
            .map(|(id, releases, older, trouble)| (id, releases.to_string(), older, trouble))
            .collect();
        assert_eq!(heard, expected);
        // The record credited to no one is the listed artist's, page and
        // all: `a` opens it from its card.
        let wave = &read[1].releases[0].album;
        assert_eq!(wave.title, "Wave");
        let page = music::ItemId::provider("a2").to_string();
        let credited: Vec<_> = wave.artists.iter().map(|a| (&*a.id, &*a.name)).collect();
        assert_eq!(credited, [(&*page, "Artist 2")]);
        let ids = |n: std::ops::RangeInclusive<u8>| {
            n.map(|n| format!("a{n}")).collect::<Vec<_>>().join(",")
        };
        assert_eq!(
            *shelf.listed.lock().expect("listed"),
            [
                format!("releases of {} since 2026-06-08", ids(1..=8)),
                format!("releases of {} since 2026-06-08", ids(9..=9)),
            ]
        );

        // The artists given are asked about alone, without the followed
        // ones being listed: a shelf with none would fail that.
        let mut answers = std::collections::HashMap::new();
        answers.insert("a5".to_string(), out(vec![], false));
        let shelf = std::sync::Arc::new(super::super::Shelf {
            releases: Some(answers),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        let five = crate::library::Artist {
            id: "a5".into(),
            name: "Artist 5".into(),
            picture: None,
            added: None,
        };
        let read = session.new_releases(since, Some(vec![five])).await;
        let read = read.expect("read");
        assert_eq!(read.len(), 1);
        assert_eq!((read[0].artist.id.as_str(), read[0].older), ("a5", false));
        assert_eq!(
            *shelf.listed.lock().expect("listed"),
            ["releases of a5 since 2026-06-08"]
        );
        // A sign-in refused for one artist is the session's.
        let mut answers = std::collections::HashMap::new();
        answers.insert("a5".to_string(), Err("refused".to_string()));
        let shelf = std::sync::Arc::new(super::super::Shelf {
            releases: Some(answers),
            ..Default::default()
        });
        let five = crate::library::Artist {
            id: "a5".into(),
            name: "Artist 5".into(),
            picture: None,
            added: None,
        };
        let session = super::Session::sample_with(shelf);
        let refused = session.new_releases(since, Some(vec![five])).await;
        assert!(
            matches!(refused, Err(super::Error::Unauthorized)),
            "{refused:?}"
        );
        // A service without them says so.
        let none = super::Session::sample().new_releases(since, None).await;
        assert_eq!(
            none.err().map(|e| e.to_string()).as_deref(),
            Some(super::NO_RELEASES)
        );
        assert!(!super::Session::sample().lists_releases());
    }

    #[tokio::test]
    async fn the_pins_are_the_playlists_albums_and_artists_pinned_in_the_services_order() {
        use music::{PinOutcome, PinTargetKind as Kind};
        let pin = |kind, id: &str, pinned| music::PinTarget {
            id: music::ItemId::provider(id),
            name: id.to_owned(),
            subtitle: String::new(),
            cover: None,
            kind,
            pinned,
        };
        let shelf = std::sync::Arc::new(super::super::Shelf {
            pins: Some(std::sync::Mutex::new(vec![
                pin(Kind::Album, "al1", true),
                pin(Kind::Playlist, "pl1", true),
                pin(Kind::LikedSongs, "", true),
                pin(Kind::Artist, "ar1", true),
                pin(Kind::Playlist, "pl2", false),
                pin(Kind::Show, "sh1", true),
            ])),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        assert!(session.keeps_pins());
        let (album, playlist, artist) = (
            |id: &str| Favourable::Album(id.into()),
            |id: &str| Favourable::Playlist(id.into()),
            |id: &str| Favourable::Artist(id.into()),
        );
        let pins = session.pins().await.expect("pins");
        assert_eq!(pins, [album("al1"), playlist("pl1"), artist("ar1")]);

        // Each change goes to the service as the kind and the id it names.
        let set = session.set_pinned(&album("al1"), false).await;
        assert_eq!(set.expect("unpinned"), PinOutcome::Updated);
        let set = session.set_pinned(&playlist("pl2"), true).await;
        assert_eq!(set.expect("pinned"), PinOutcome::Updated);
        let set = session.set_pinned(&artist("outside"), true).await;
        assert_eq!(set.expect("outside"), PinOutcome::Outside);
        let edits = shelf.edits.lock().expect("edits").clone();
        let sent = ["unpin Album al1", "pin Playlist pl2", "pin Artist outside"];
        assert_eq!(edits, sent);
        let pins = session.pins().await.expect("pins");
        assert_eq!(pins, [playlist("pl2"), playlist("pl1"), artist("ar1")]);

        // A sign-in the service no longer takes is the session's.
        let refused = session.set_pinned(&album("refused"), true).await;
        assert!(
            matches!(refused, Err(super::Error::Unauthorized)),
            "{refused:?}"
        );
        // A service without them says so.
        let none = super::Session::sample();
        assert!(!none.keeps_pins());
        let said = |e: super::Error| e.to_string();
        assert_eq!(
            none.pins().await.map_err(said).err().as_deref(),
            Some(super::NO_PINS)
        );
        let set = none.set_pinned(&album("al1"), true).await;
        assert_eq!(set.map_err(said).err().as_deref(), Some(super::NO_PINS));
    }

    #[tokio::test]
    async fn the_folders_come_with_what_they_hold_by_the_ids_the_playlists_are_listed_by() {
        use music::OutlineEntry::{Folder, Playlist};
        let id = |text: &str| music::ItemId::provider(text);
        let shelf = std::sync::Arc::new(super::super::Shelf {
            outline: Some(std::sync::Mutex::new(vec![
                Playlist(id("p1")),
                Folder(music::PlaylistFolder {
                    id: id("f1"),
                    name: "Moods".into(),
                    entries: vec![
                        Folder(music::PlaylistFolder {
                            id: id("f2"),
                            name: "Calm".into(),
                            entries: vec![Playlist(id("p2"))],
                        }),
                        Playlist(id("p3")),
                    ],
                }),
            ])),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        let outline = session.playlist_outline().await.expect("read");
        let calm = super::Folder {
            id: "f2".into(),
            name: "Calm".into(),
            entries: vec![super::Filed::Playlist("p2".into())],
        };
        let moods = super::Folder {
            id: "f1".into(),
            name: "Moods".into(),
            entries: vec![
                super::Filed::Folder(calm),
                super::Filed::Playlist("p3".into()),
            ],
        };
        let read = vec![
            super::Filed::Playlist("p1".into()),
            super::Filed::Folder(moods),
        ];
        assert_eq!(outline, Some(read));
        assert_eq!(*shelf.listed.lock().expect("listed"), ["the outline"]);

        // A service without folders is not asked.
        let none = super::Session::sample();
        assert_eq!(
            none.playlist_outline().await.expect("nothing to read"),
            None
        );
    }

    #[tokio::test]
    async fn folder_writes_reach_the_service_by_the_ids_the_outline_is_read_by() {
        use crate::library::outline::Entry;
        let shelf = std::sync::Arc::new(super::super::Shelf {
            outline: Some(std::sync::Mutex::new(Vec::new())),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        assert!(session.edits_folders());
        let made = session.create_folder("Moods", Some("f1")).await;
        assert_eq!(made.expect("made").as_str(), "Moods");
        session.rename_folder("f2", "Calm").await.expect("renamed");
        let playlist = Entry::Playlist("p1".into());
        session
            .move_to_folder(&playlist, Some("f2"))
            .await
            .expect("moved");
        let folder = Entry::Folder("f2".into());
        session.move_to_folder(&folder, None).await.expect("moved");
        session.delete_folder("f2").await.expect("deleted");
        let written = [
            "create folder Moods in f1",
            "rename folder f2 to Calm",
            "move p1 into f2",
            "move folder f2 to the top",
            "delete folder f2",
        ];
        assert_eq!(*shelf.edits.lock().expect("edits"), written);
        // A TIDAL mix is listed beside the playlists but never filed.
        assert!(session.files(&playlist));
        assert!(!session.files(&Entry::Playlist("mix:1".into())));

        let none = super::Session::sample();
        assert!(!none.edits_folders() && !none.files(&playlist));
        let refused = none
            .rename_folder("f2", "Calm")
            .await
            .map_err(|e| e.to_string());
        assert_eq!(refused, Err(super::NO_FOLDER_EDITS.to_owned()));
    }

    #[tokio::test]
    async fn a_playlist_file_or_folder_becomes_a_new_playlist_and_a_playlist_is_written_to_one() {
        use std::path::Path;
        let shelf = std::sync::Arc::new(super::super::Shelf {
            files: true,
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        assert!(session.keeps_playlist_files());
        let imported = |path: &'static str| {
            let session = std::sync::Arc::clone(&session);
            async move { session.import_playlist(Path::new(path)).await }
        };
        let (made, left_out) = imported("/music/Road trip.m3u").await.expect("made");
        assert_eq!((made.title.as_str(), made.track_count), ("Road trip", 2));
        assert_eq!(left_out, 1);
        // Nothing made: the file named only what the library lacks, or
        // nothing at all.
        let said = |made: super::Result<_>| made.err().map(|e| e.to_string());
        assert_eq!(
            said(imported("/music/none.m3u").await).as_deref(),
            Some("nothing made of none: 1 not in the library")
        );
        assert_eq!(
            said(imported("/music/empty").await).as_deref(),
            Some("nothing made of empty: no music in it")
        );
        let written = session.export_playlist("mine", Path::new("/music/Mine.m3u8"));
        assert!(written.await.is_ok());
        let edits = shelf.edits.lock().expect("edits").clone();
        assert_eq!(
            edits,
            [
                "import /music/Road trip.m3u",
                "import /music/none.m3u",
                "import /music/empty",
                "export mine to /music/Mine.m3u8"
            ]
        );
        // A service that keeps none on disk says so.
        let streaming = super::Session::sample();
        assert!(!streaming.keeps_playlist_files());
        let refused = streaming
            .export_playlist("mine", Path::new("/m.m3u8"))
            .await;
        let refused = refused.err().map(|e| e.to_string());
        assert_eq!(
            refused.as_deref(),
            Some("this service keeps no playlists in files")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_s_page_is_read_with_its_credits_and_its_album_or_without_them() {
        let composer = music::Credit {
            name: "Bill Evans".into(),
            role: "Composer".into(),
            ..Default::default()
        };
        let album = music::Album {
            name: "Kind of Blue".into(),
            label: "Columbia".into(),
            ..Default::default()
        };
        let shelf = Arc::new(super::super::Shelf {
            tracks: [(
                "al-1".to_owned(),
                vec![a_track("1"), a_track("2"), a_track("stalled")],
            )]
            .into(),
            credits: [("1".to_owned(), vec![composer])].into(),
            albums: [("al-1".to_owned(), album)].into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let credited = |page: &crate::library::SongPage| {
            let named = |group: &crate::library::CreditGroup| {
                let people: Vec<&str> = group.people.iter().map(|p| p.name.as_str()).collect();
                format!("{}: {}", group.roles, people.join(", "))
            };
            page.credits.iter().map(named).collect::<Vec<_>>()
        };
        let page = session.song(&TrackId("1".into())).await.expect("its page");
        assert_eq!(page.track.title, "So What");
        assert_eq!(
            credited(&page),
            ["Main artist: Miles Davis", "Composer: Bill Evans"]
        );
        assert_eq!(page.label.as_deref(), Some("Columbia"));
        // Where it stands among its album's songs.
        let place = page.place.expect("on its album");
        assert_eq!((place.at, place.tracks.len()), (0, 3));
        // Credits that do not come are waited for ten seconds, as Sonora
        // waits, and the page shows without them.
        let started = tokio::time::Instant::now();
        let page = session.song(&TrackId("stalled".into())).await;
        let page = page.expect("its page without its credits");
        assert_eq!(started.elapsed(), Duration::from_secs(10));
        assert!(page.credits.is_empty() && page.place.is_some());
        // Nor where the service fails to give them.
        let page = session.song(&TrackId("2".into())).await;
        assert!(page.expect("its page").credits.is_empty());
        // A song the service does not have has no page.
        assert!(session.song(&TrackId("gone".into())).await.is_err());
    }

    #[tokio::test]
    async fn the_first_comments_on_a_song_are_the_three_that_answer_none_within_three_pages() {
        let said = |id: &str, parent: Option<&str>| music::Comment {
            id: id.into(),
            parent: parent.map(str::to_owned),
            ..Default::default()
        };
        let read = |pages: Option<Vec<Vec<music::Comment>>>, id: &'static str| async move {
            let shelf = Arc::new(super::super::Shelf {
                comments: pages,
                ..Default::default()
            });
            let session = super::Session::sample_with(shelf.clone());
            let comments = session.first_comments(&track(a_track(id))).await;
            let ids: Vec<String> = comments.into_iter().map(|c| c.id).collect();
            let listed = shelf.listed.lock().expect("listed").clone();
            (ids, listed)
        };
        // Replies fill a page too: the comments are found past them.
        let pages = vec![
            vec![said("a", None), said("a1", Some("a"))],
            vec![said("a2", Some("a"))],
            vec![said("b", None), said("c", None), said("d", None)],
            vec![said("e", None)],
        ];
        let (ids, listed) = read(Some(pages), "1").await;
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(listed, ["comments on 1"]);
        // Three pages are read, no more.
        let reply = |id: &str| vec![said(id, Some("a"))];
        let pages = vec![
            vec![said("a", None)],
            reply("a1"),
            reply("a2"),
            vec![said("b", None)],
        ];
        assert_eq!(read(Some(pages), "1").await.0, ["a"]);
        // Fewer than three are all there is.
        let pages = vec![vec![said("a", None)], vec![said("b", None)]];
        assert_eq!(read(Some(pages), "1").await.0, ["a", "b"]);
        // A file has none, and is not asked about; nor is a service that
        // keeps none.
        let pages = vec![vec![said("a", None)]];
        let (ids, listed) = read(Some(pages.clone()), "local:/music/a.flac").await;
        assert!(ids.is_empty() && listed.is_empty(), "{ids:?} {listed:?}");
        let (ids, listed) = read(None, "1").await;
        assert!(ids.is_empty() && listed.is_empty(), "{ids:?} {listed:?}");
        // Comments that cannot be read are none.
        assert!(read(Some(pages.clone()), "unreachable").await.0.is_empty());
        assert!(read(Some(pages), "unreadable").await.0.is_empty());
    }

    #[tokio::test]
    async fn a_song_s_waveform_is_read_with_the_comments_pinned_along_it_in_the_song_s_order() {
        let said = |id: &str, at: Option<u64>| music::Comment {
            id: id.into(),
            at: at.map(Duration::from_secs),
            ..Default::default()
        };
        let shelf = |pinned: Vec<music::Comment>| {
            let levels = [
                ("1", vec![0.5, 1.]),
                ("silent", Vec::new()),
                ("local:/music/a.flac", vec![1.]),
            ];
            Arc::new(super::super::Shelf {
                waveforms: levels.map(|(id, levels)| (id.to_owned(), levels)).into(),
                comments: Some(Vec::new()),
                pinned,
                ..Default::default()
            })
        };
        let pinned = vec![said("b", Some(9)), said("none", None), said("a", Some(2))];
        let session = super::Session::sample_with(shelf(pinned));
        let wave = session.waveform(&track(a_track("1"))).await.expect("one");
        assert_eq!(wave.levels, [0.5, 1.]);
        let ids: Vec<&str> = wave.pinned.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        // None drawn, none to read, and none for a file.
        for id in ["silent", "unknown", "local:/music/a.flac"] {
            assert!(
                session.waveform(&track(a_track(id))).await.is_none(),
                "{id}"
            );
        }
        // Comments that fail to come leave it bare.
        let session = super::Session::sample_with(shelf(Vec::new()));
        let wave = session.waveform(&track(a_track("1"))).await.expect("one");
        assert!(wave.pinned.is_empty());
        // A service that draws none.
        let session = super::Session::sample_with(Arc::default());
        assert!(session.waveform(&track(a_track("1"))).await.is_none());
    }

    #[tokio::test]
    async fn what_listeners_made_of_a_song_is_read_part_by_part_and_a_part_that_fails_left_out() {
        let who = |name: &str| music::Contributor {
            id: name.to_lowercase(),
            name: name.into(),
            avatar: None,
        };
        let fan = |name: &str, plays| music::Fan {
            who: who(name),
            plays,
            verified: name == "Zed",
        };
        let notes = music::TrackNotes {
            engagement: music::Engagement {
                likes: Some(12),
                reposts: None,
                comments: Some(3),
                closed: false,
            },
            description: Some("\n Out now. \n".into()),
            label: Some("  ".into()),
        };
        let fans = music::Fans {
            top: vec![fan("Zed", 40), fan("Yan", 7)],
            first: vec![fan("Yan", 5)],
            first_days: 7,
        };
        let shelf = Arc::new(super::super::Shelf {
            notes: ["1", "hidden"]
                .map(|id| (id.to_owned(), notes.clone()))
                .into(),
            likers: [("1".to_owned(), vec![who("Ana"), who("Ben")])].into(),
            fans: [("1".to_owned(), fans)].into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let audience = session.audience(&TrackId("1".into())).await;
        assert_eq!(
            (audience.likes, audience.reposts, audience.comments),
            (Some(12), None, Some(3))
        );
        assert_eq!(audience.label, None, "a blank label is none");
        assert_eq!(audience.description.as_deref(), Some("Out now."));
        let likers: Vec<&str> = audience.likers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(likers, ["Ana", "Ben"]);
        let board = |fans: &[crate::library::Fan]| {
            let row = |fan: &crate::library::Fan| (fan.name.clone(), fan.plays, fan.verified);
            fans.iter().map(row).collect::<Vec<_>>()
        };
        assert_eq!(
            board(&audience.top_fans),
            [("Zed".into(), 40, true), ("Yan".into(), 7, false)]
        );
        assert_eq!(board(&audience.first_fans), [("Yan".into(), 5, false)]);
        assert_eq!(audience.first_days, 7);
        // Fans that fail to come leave the counts read.
        let audience = session.audience(&TrackId("hidden".into())).await;
        assert_eq!(audience.likes, Some(12));
        assert!(!audience.has_fans());
        // A song the service says nothing of has none of it.
        let audience = session.audience(&TrackId("2".into())).await;
        assert_eq!(audience, crate::library::Audience::default());
    }

    #[test]
    fn a_sign_in_is_named_by_its_server_and_its_account_as_well_as_its_service() {
        let named = |at: &str, user: &str| {
            let shelf = super::super::Shelf {
                at: Some(at.into()),
                user: user.into(),
                ..Default::default()
            };
            super::Session::sample_with(Arc::new(shelf)).signed_in_as()
        };
        let mine = named("https://a.test", "sam");
        assert_eq!(mine, named("https://a.test", "sam"));
        assert_ne!(mine, named("https://b.test", "sam"));
        assert_ne!(mine, named("https://a.test", "ana"));
    }

    #[tokio::test]
    async fn a_song_s_fans_and_who_liked_it_have_a_page_where_the_service_keeps_one_by_their_id() {
        let who = |id: &str| music::Contributor {
            id: id.into(),
            name: id.to_uppercase(),
            avatar: None,
        };
        let fan = |id: &str| music::Fan {
            who: who(id),
            plays: 4,
            verified: false,
        };
        let shelf = |pages: bool| {
            let page = ("sam".to_owned(), music::UserDetail::default());
            Arc::new(super::super::Shelf {
                likers: [("1".to_owned(), vec![who("ana"), who("")])].into(),
                fans: [(
                    "1".to_owned(),
                    music::Fans {
                        top: vec![fan(""), fan("zed")],
                        first: vec![fan("yan")],
                        first_days: 7,
                    },
                )]
                .into(),
                accounts: pages.then_some(page).into_iter().collect(),
                ..Default::default()
            })
        };
        let pages = |audience: &crate::library::Audience| {
            let likers = audience.likers.iter().map(|liker| liker.account.clone());
            let fans = audience.fans().map(|fan| fan.account.clone());
            likers.chain(fans).collect::<Vec<_>>()
        };
        let id = TrackId("1".into());
        let kept = super::Session::sample_with(shelf(true)).audience(&id).await;
        let theirs =
            ["ana", "", "", "zed", "yan"].map(|id| (!id.is_empty()).then(|| id.to_owned()));
        assert_eq!(pages(&kept), theirs);
        // Where no account has a page, a name leads nowhere.
        let none = super::Session::sample_with(shelf(false))
            .audience(&id)
            .await;
        assert_eq!(pages(&none), [None, None, None, None, None]);
    }

    #[tokio::test]
    async fn a_song_s_page_is_read_as_the_service_reads_its_song_pages_where_it_reads_them_apart() {
        let whole = music::Track {
            album: "Milestones".into(),
            ..a_track("1")
        };
        let shelf = Arc::new(super::super::Shelf {
            tracks: [("al-1".to_owned(), vec![a_track("1"), a_track("2")])].into(),
            song_pages: [("1".to_owned(), whole)].into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let page = session.song(&TrackId("1".into())).await.expect("its page");
        assert_eq!(page.album.as_deref(), Some("Milestones"));
        // A song its pages do not know has none, though its lists do.
        assert!(session.song(&TrackId("2".into())).await.is_err());
    }

    #[tokio::test]
    async fn an_album_page_says_what_its_service_says_of_the_album_and_nothing_it_does_not() {
        let bare = music::Album::default();
        let said = music::Album {
            artists: "Miles Davis".into(),
            release_type: ReleaseType::Ep,
            year: 1959,
            track_count: 3,
            label: "Columbia".into(),
            ..bare.clone()
        };
        let noticed = music::Album {
            release_date: music::ReleaseDate::from_parts(1959, 8, 17),
            copyrights: vec![
                "1959 Columbia".into(),
                "℗ 1959 Sony".into(),
                "[no label]".into(),
            ],
            ..said.clone()
        };
        let albums = [("bare", bare), ("said", said), ("noticed", noticed)];
        let shelf = Arc::new(super::super::Shelf {
            tracks: ["bare", "said", "noticed"]
                .map(|id| (id.to_owned(), vec![a_track("1")]))
                .into(),
            albums: albums.map(|(id, album)| (id.to_owned(), album)).into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let about = async |id| {
            let page = session.album_page(id, "Kind of Blue").await;
            let about = page.expect("its page").about.expect("what it says");
            let day = about.released.map(|day| day.to_string());
            let who = (about.kind, about.artist);
            (who, day, about.unlisted, about.notices)
        };
        let nothing = (("Album", String::new()), None, 0, vec![]);
        assert_eq!(about("bare").await, nothing, "no year 0");
        let (year, label) = (Some("1959".into()), vec!["℗ Columbia".into()]);
        let said = (("EP", "Miles Davis".into()), year, 2, label);
        assert_eq!(about("said").await, said, "the label stands in");
        let ((kind, artist), day, _, notices) = about("noticed").await;
        assert_eq!((kind, artist.as_str()), ("EP", "Miles Davis"));
        assert_eq!(day.as_deref(), Some("Aug 17, 1959"));
        assert_eq!(notices, ["© 1959 Columbia", "℗ 1959 Sony"]);
    }

    #[tokio::test]
    async fn an_album_s_rail_is_read_apart_from_its_page_with_the_first_artist_credited_who_has_one(
    ) {
        let credited = |name: &str, id: Option<&str>| music::ArtistRef {
            name: name.into(),
            id: id.map(music::ItemId::provider),
            ..Default::default()
        };
        let by = |name: &str, credits: Vec<music::ArtistRef>| music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            artist_refs: credits,
            ..Default::default()
        };
        let made = by(
            "Kind of Blue",
            vec![
                credited("A guest", None),
                credited("Miles Davis", Some("ar-2")),
                credited("Gil Evans", Some("ar-3")),
            ],
        );
        let theirs = by("Milestones", vec![credited("Gil Evans", Some("ar-3"))]);
        let guests = by("Guesting", vec![credited("a guest", None)]);
        let another = by("Giant Steps", vec![credited("John Coltrane", Some("ar-9"))]);
        let peer = music::SavedArtist {
            id: music::ItemId::provider("ar-9"),
            name: "John Coltrane".into(),
            ..Default::default()
        };
        let rail = |albums: &[&music::Album]| music::AlbumCatalogue {
            also_like: albums.iter().map(|&album| album.clone()).collect(),
            similar: vec![peer.clone()],
            ..Default::default()
        };
        let shelf = Arc::new(super::super::Shelf {
            tracks: ["own", "mixed", "down"]
                .map(|id| (id.to_owned(), vec![a_track("1")]))
                .into(),
            albums: ["own", "mixed", "down"]
                .map(|id| (id.to_owned(), made.clone()))
                .into(),
            rails: [
                ("own".to_owned(), rail(&[&theirs, &guests])),
                ("mixed".to_owned(), rail(&[&theirs, &another])),
            ]
            .into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(Arc::clone(&shelf));
        let asked = || std::mem::take(&mut *shelf.rails_asked.lock().expect("asked"));
        let page = async |id| {
            let page = session.album_page(id, "Kind of Blue").await;
            page.expect("its page")
        };
        let names = |albums: &[Album]| -> Vec<String> {
            albums.iter().map(|album| album.title.clone()).collect()
        };

        let own = page("own").await;
        assert_eq!(asked(), [""; 0], "the page does not wait for its rail");
        assert!(own.albums.is_empty() && own.appears_on.is_empty() && own.similar.is_empty());
        let of = own.rail.expect("what to ask with");
        // Every record shares an artist with the album, by id or, for one
        // with no page, by name: more by the artist.
        for _ in 0..2 {
            let rail = session.album_rail(&of).await.expect("its rail");
            assert_eq!(names(&rail.by_artist), ["Milestones", "Guesting"]);
            assert!(rail.related.is_empty());
            let artists: Vec<_> = rail.artists.iter().map(|a| a.name.as_str()).collect();
            assert_eq!(artists, ["John Coltrane"]);
        }
        assert_eq!(asked(), ["own by ar-2"], "held for the next opening");

        let of = page("mixed").await.rail.expect("what to ask with");
        let rail = session.album_rail(&of).await.expect("its rail");
        assert!(rail.by_artist.is_empty());
        assert_eq!(names(&rail.related), ["Milestones", "Giant Steps"]);

        // One the service failed on is asked for again.
        let of = page("down").await.rail.expect("what to ask with");
        let _ = asked();
        for _ in 0..2 {
            assert!(session.album_rail(&of).await.is_err());
        }
        assert_eq!(asked(), ["down by ar-2", "down by ar-2"]);
    }

    #[tokio::test]
    async fn an_album_s_rail_lists_the_other_versions_of_the_album_apart_from_the_albums_like_it() {
        let named = |id: &str, explicit| music::Album {
            id: music::ItemId::provider(id),
            name: "good kid".into(),
            explicit,
            ..Default::default()
        };
        let rail = music::AlbumCatalogue {
            versions: vec![named("clean", false), named("deluxe", true)],
            also_like: vec![named("another", false)],
            ..Default::default()
        };
        let shelf = Arc::new(super::super::Shelf {
            tracks: [("al-1".to_owned(), vec![a_track("1")])].into(),
            rails: [("al-1".to_owned(), rail)].into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let page = session.album_page("al-1", "good kid").await;
        let of = page.expect("its page").rail.expect("what to ask with");
        let rail = session.album_rail(&of).await.expect("its rail");
        let listed = |albums: &[Album]| -> Vec<(String, bool)> {
            (albums.iter().map(|a| (a.id.clone(), a.explicit))).collect()
        };
        let versions = [("clean".to_owned(), false), ("deluxe".to_owned(), true)];
        assert_eq!(listed(&rail.versions), versions, "under Other versions");
        let like_it = [("another".to_owned(), false)];
        assert_eq!(listed(&rail.related), like_it, "under Related albums");
    }

    #[tokio::test]
    async fn a_track_s_tags_are_read_and_written_and_the_folder_scanned_again_lists_them() {
        let path = "local:/music/a.flac";
        let shelf = Arc::new(super::super::Shelf {
            files: true,
            all_tracks: Some(vec![a_track(path)]),
            ..Default::default()
        });
        let session = super::Session::sample_with(Arc::clone(&shelf));
        assert!(session.edits_tags());
        let id = super::TrackId(path.into());
        let mut tags = session.track_tags(&id).await.expect("its tags");
        assert_eq!(
            (
                tags.title.as_str(),
                tags.artists.clone(),
                tags.album.as_str()
            ),
            ("So What", vec!["Miles Davis".to_owned()], "Kind of Blue")
        );
        tags.title = "So What (Take 2)".into();
        tags.artists = vec!["Miles Davis".into(), "John Coltrane".into()];
        let written = session.set_track_tags(&id, tags, false, false).await;
        assert!(written.is_ok(), "{written:?}");
        let edits = shelf.edits.lock().expect("edits").clone();
        assert_eq!(edits, [format!("tags {path}: So What (Take 2)")]);
        // A folder scanned again lists the track as its tags now say.
        let fresh = session.rescanned(Vec::new()).await.expect("scanned");
        let all = fresh.favourite_tracks().await.expect("every track").0;
        let seen: Vec<(&str, &str)> = all.iter().map(|t| (&*t.title, &*t.artist)).collect();
        assert_eq!(seen, [("So What (Take 2)", "Miles Davis, John Coltrane")]);
        let one = fresh.track(&id).await.expect("the track");
        assert_eq!(one.title, "So What (Take 2)");
        // A service whose tracks are no files says so.
        let streaming = super::Session::sample();
        assert!(!streaming.edits_tags());
        let refused = streaming.track_tags(&super::TrackId("t1".into())).await;
        assert_eq!(
            refused.err().map(|e| e.to_string()).as_deref(),
            Some(super::NO_TAG_EDITING)
        );
        let refused = streaming
            .set_track_tags(&"t1".into(), Default::default(), false, false)
            .await;
        assert_eq!(
            refused.err().map(|e| e.to_string()).as_deref(),
            Some(super::NO_TAG_EDITING)
        );
    }

    /// A session over a folder of `files`, which each scan of it lists,
    /// deleted since or not, as one that went past them before does.
    fn over_files(files: &[&str]) -> Arc<super::Session> {
        super::Session::sample_with(Arc::new(super::super::Shelf {
            files: true,
            all_tracks: Some(files.iter().map(|id| a_track(id)).collect()),
            ..Default::default()
        }))
    }

    /// The files `session` lists, once `gone` is deleted.
    async fn left_without(session: &super::Session, gone: &str) -> Vec<String> {
        let gone = super::TrackId(gone.into());
        session.delete_track_file(&gone).await.expect("deleted");
        listed(session).await
    }

    async fn listed(session: &super::Session) -> Vec<String> {
        let (all, _) = session.favourite_tracks().await.expect("every track");
        all.into_iter().map(|t| t.id.0).collect()
    }

    #[tokio::test]
    async fn a_file_deleted_while_the_folder_is_read_again_stays_out_of_the_new_session() {
        let (a, b, c) = ("local:/m/a.flac", "local:/m/b.flac", "local:/m/c.flac");
        let session = over_files(&[a, b, c]);
        assert_eq!(left_without(&session, a).await, [b, c]);
        let fresh = session.rescanned(Vec::new()).await.expect("read again");
        assert_eq!(listed(&fresh).await, [b, c]);
        // Two tag writes under way both read the folder again from the
        // session they began on: one deleted once the first is through is
        // left out of the second's too.
        assert_eq!(left_without(&fresh, b).await, [c]);
        let fresher = session.rescanned(Vec::new()).await.expect("read again");
        assert_eq!(listed(&fresher).await, [c]);
    }

    #[tokio::test]
    async fn a_session_read_again_is_of_the_same_sign_in_and_one_signed_in_again_is_not() {
        let provider = super::Session::sample_kept(Default::default());
        let signed_in = || super::Session::sample_on(Arc::clone(&provider));
        let (session, since) = (signed_in(), signed_in());
        let fresh = session.rescanned(Vec::new()).await.expect("read again");
        let fresher = fresh.rescanned(Vec::new()).await.expect("read again");
        assert!(fresher.same_sign_in(&session));
        assert!(since.same_service(&session) && !since.same_sign_in(&session));
    }

    #[tokio::test]
    async fn a_deleted_file_put_back_is_listed_once_the_folder_is_read_again() {
        let file = format!("put-back-{}.flac", std::process::id());
        let file = std::env::temp_dir().join(file);
        std::fs::write(&file, "").expect("a file");
        let id = format!("local:{}", file.display());
        let session = over_files(&[&id]);
        // The sample leaves the file where it is, as one put back would be.
        assert!(left_without(&session, &id).await.is_empty());
        let fresh = session.rescanned(Vec::new()).await.expect("read again");
        let again = listed(&fresh).await;
        let _ = std::fs::remove_file(&file);
        assert_eq!(again, [id]);
    }

    #[tokio::test]
    async fn a_deleted_file_leaves_the_lists_the_folder_read_at_the_start_still_gives() {
        let (gone, kept) = ("local:/music/a.flac", "local:/music/b.flac");
        let locked = "local:/music/locked.flac";
        let on_album = |id| music::Track {
            album_id: Some(music::ItemId::provider("al-1")),
            ..a_track(id)
        };
        let all = || [gone, kept, locked].map(on_album).to_vec();
        let genre = super::GenreSection {
            title: "Songs".into(),
            items: all().into_iter().map(super::GenreItem::Track).collect(),
            more: None,
        };
        let shelf = Arc::new(super::super::Shelf {
            files: true,
            all_tracks: Some(all()),
            tracks: [("al-1".to_owned(), all()), ("ar-1".to_owned(), all())].into(),
            picks: Some(music::GenreDetail {
                sections: vec![genre],
                ..Default::default()
            }),
            ..Default::default()
        });
        let session = super::Session::sample_with(Arc::clone(&shelf));
        assert!(session.deletes_files());
        let ids = |tracks: Vec<super::Track>| -> Vec<String> {
            tracks.into_iter().map(|t| t.id.0).collect()
        };
        let songs = |page: super::Home| {
            let cards = page.rows.into_iter().flat_map(|row| row.cards);
            let tracks = cards.filter_map(|card| match card.target {
                Some(super::Target::Track(track)) => Some(*track),
                _ => None,
            });
            ids(tracks.collect())
        };
        let lists = || async {
            [
                ids(session.favourite_tracks().await.expect("every track").0),
                ids(session.album_tracks("al-1").await.expect("the album")),
                ids(session
                    .album_page("al-1", "Kind of Blue")
                    .await
                    .expect("its page")
                    .top_tracks),
                ids(session.artist_tracks("ar-1").await.expect("the artist's")),
                ids(session
                    .artist_page("ar-1")
                    .await
                    .expect("theirs")
                    .top_tracks),
                ids(session
                    .search("so what", drop)
                    .await
                    .expect("found")
                    .0
                    .tracks),
                songs(home_of(&session).await.expect("the home page")),
                // Read as a genre's page in Explore is.
                songs(session.editors_picks().await.expect("a page of rows")),
                ids(session
                    .song(&super::TrackId(kept.into()))
                    .await
                    .expect("its page")
                    .place
                    .expect("its album")
                    .tracks),
            ]
        };
        let listing =
            |each: &[&str]| vec![each.iter().map(|id| id.to_string()).collect::<Vec<_>>(); 9];
        assert_eq!(lists().await.to_vec(), listing(&[gone, kept, locked]));
        let deleted = session
            .delete_track_file(&super::TrackId(gone.into()))
            .await;
        assert!(deleted.is_ok(), "{deleted:?}");
        assert_eq!(lists().await.to_vec(), listing(&[kept, locked]));
        // One the disk refused is still there, and still listed.
        let refused = session
            .delete_track_file(&super::TrackId(locked.into()))
            .await;
        assert_eq!(
            refused.err().map(|e| e.to_string()).as_deref(),
            Some("cannot delete /music/locked.flac: permission denied")
        );
        assert_eq!(lists().await.to_vec(), listing(&[kept, locked]));
        let edits = shelf.edits.lock().expect("edits").clone();
        assert_eq!(edits, [format!("delete {gone}")]);
        assert_eq!(
            super::Session::file_of(&super::TrackId(gone.into())),
            "/music/a.flac"
        );
        // A service whose tracks are no files says so.
        let streaming = super::Session::sample();
        assert!(!streaming.deletes_files());
        let refused = streaming
            .delete_track_file(&super::TrackId("t1".into()))
            .await;
        assert_eq!(
            refused.err().map(|e| e.to_string()).as_deref(),
            Some("this service keeps no tracks in files")
        );
    }

    #[tokio::test]
    async fn a_link_is_the_one_the_service_builds_else_one_its_server_makes() {
        use crate::domain::Target;
        let link = |session: std::sync::Arc<super::Session>, target: Target| async move {
            session.share_link(&target).await.ok()
        };
        let album = || Target::Album("7".into());
        let track = crate::domain::Track::sample("Song", "Artist", std::time::Duration::ZERO);
        let id = track.id.0.clone();
        // The service's own, built from the id: nothing is made on a server.
        let own = super::Session::sample_sharing(true, true);
        assert_eq!(
            link(own.clone(), album()).await.as_deref(),
            Some("https://sample.test/album/7")
        );
        let to_track = link(own, Target::Track(Box::new(track))).await;
        assert_eq!(to_track, Some(format!("https://sample.test/track/{id}")));
        // None of its own: its server makes one on request.
        let server = super::Session::sample_sharing(false, true);
        let made = link(server.clone(), Target::Artist("3".into())).await;
        assert_eq!(made.as_deref(), Some("https://server.test/share/artist/3"));
        let made = link(server, Target::Playlist("p".into())).await;
        assert_eq!(
            made.as_deref(),
            Some("https://server.test/share/playlist/p")
        );
        // A track with no id, as a local file in a Spotify playlist: no
        // link, where the service would build one ending in nothing.
        let mut file = crate::domain::Track::sample("File", "Artist", std::time::Duration::ZERO);
        file.id = crate::domain::TrackId(String::new());
        let none = link(
            super::Session::sample_sharing(true, true),
            Target::Track(Box::new(file)),
        );
        assert_eq!(none.await, None);
        // Neither, and a page of rows, which no service names: no link.
        assert_eq!(
            link(super::Session::sample_sharing(false, false), album()).await,
            None
        );
        let page = link(
            super::Session::sample_sharing(true, true),
            Target::Page("x".into()),
        );
        assert_eq!(page.await, None);
        // Nor a folder, which has no page on the service.
        let session = super::Session::sample_sharing(true, true);
        let folder = session.share_link(&Target::Folder("f1".into())).await;
        let said = folder.map_err(|e| e.to_string()).err();
        assert_eq!(said.as_deref(), Some("a folder has no link to share"));
    }

    #[tokio::test]
    async fn a_file_has_no_link_on_a_service_its_path_means_nothing_to() {
        use crate::catalogue::sample::Sample;
        let mut file = crate::domain::Track::sample("Song", "Artist", std::time::Duration::ZERO);
        file.id = super::TrackId("local:/Users/jo/Song.flac".into());
        let file = crate::domain::Target::Track(Box::new(file));
        // Neither the link the service builds nor one its server makes.
        for links in [true, false] {
            let session = super::Session::sample_sharing(links, true);
            let said = session.share_link(&file).await.map_err(|e| e.to_string());
            assert_eq!(said, Err("no link to share for that".to_owned()));
        }
        // Where the music is a folder of files, a file is one of its own.
        let mut folder = Sample::shelved(std::sync::Arc::new(crate::catalogue::Shelf {
            files: true,
            ..Default::default()
        }));
        folder.api = Sample::sharing(true, false).api;
        let folder = super::Session::open(std::sync::Arc::new(Sample::default()), folder);
        assert_eq!(
            folder.share_link(&file).await.ok().as_deref(),
            Some("https://sample.test/track/local:/Users/jo/Song.flac")
        );
    }

    #[tokio::test]
    async fn a_station_of_the_services_own_is_shared_by_the_link_it_builds() {
        use crate::domain::Target;
        let station = |id: &str| Target::Station(id.into());
        let shelf = super::super::Shelf {
            own_stations: true,
            ..Default::default()
        };
        let session = super::Session::sample_with(shelf.into());
        let link = session.share_link(&station("st-1")).await;
        assert_eq!(
            link.ok().as_deref(),
            Some("https://sample.test/station/st-1")
        );
        // One made for the listener alone, which nobody else could open.
        let said = |link: super::Result<String>| link.map_err(|e| e.to_string()).err();
        let mine = session.share_link(&station("mine")).await;
        assert_eq!(said(mine).as_deref(), Some("no link to share for that"));
        // A service with no stations of its own.
        let none = super::Session::sample().share_link(&station("st-1")).await;
        assert_eq!(
            said(none).as_deref(),
            Some("the service plays no stations of its own")
        );
    }

    #[tokio::test]
    async fn a_song_whose_isrc_is_known_has_its_universal_link_without_asking_sono_rs() {
        use crate::domain::{Target, Track};
        let mut song = Track::sample("Song", "Artist", std::time::Duration::ZERO);
        song.isrc = Some("gb-dUW-00-00059".into());
        let session = super::Session::sample_sharing(true, true);
        let link = session
            .universal_link(&Target::Track(Box::new(song)), "Song", "Artist")
            .await;
        assert_eq!(link.unwrap(), "https://sono.rs/t/GBDUW0000059");
        let playlist = session
            .universal_link(&Target::Playlist("p".into()), "Mix", "Me")
            .await;
        let said = playlist.map_err(|e| e.to_string()).err();
        assert_eq!(
            said.as_deref(),
            Some("sono.rs only links songs, albums and artists")
        );
    }

    #[test]
    fn sono_rs_is_asked_by_the_link_of_a_public_service_and_by_name_for_a_library_of_ones_own() {
        use crate::domain::{Target, Track, TrackId};
        use music::universal::Lookup;
        let ids = music::features::ServiceIds::Page;
        let public = super::Session::sample_public(ids);
        let own = super::Session::sample_sharing(true, true);
        let album = Target::Album("7".into());
        let (lookup, address) = public.universal_lookup(&album, "Album", "Band").unwrap();
        assert_eq!(address.as_deref(), Some("https://sample.test/album/7"));
        assert!(
            matches!(&lookup, Lookup::Album { title, artist } if title == "Album" && artist == "Band")
        );
        let (_, address) = own.universal_lookup(&album, "Album", "Band").unwrap();
        assert_eq!(address, None, "a server of the listener's own");

        let artist = Target::Artist("3".into());
        let (lookup, address) = public.universal_lookup(&artist, "Band", "").unwrap();
        assert_eq!(address.as_deref(), Some("https://sample.test/artist/3"));
        assert!(matches!(&lookup, Lookup::Artist { name } if name == "Band"));

        let mut song = Track::sample("Song", "Band", std::time::Duration::ZERO);
        song.id = TrackId("9".into());
        let asked = public.universal_lookup(&Target::Track(Box::new(song.clone())), "Song", "Band");
        let (lookup, address) = asked.unwrap();
        assert_eq!(address.as_deref(), Some("https://sample.test/track/9"));
        assert!(
            matches!(&lookup, Lookup::Song(song) if song.title == "Song" && song.artist() == "Band")
        );
        // A file of the listener's, in a playlist of the service's or played
        // before it: its address would end in nothing, or in its path.
        for id in ["", "local:/Users/jo/Song.flac"] {
            song.id = TrackId(id.into());
            let file = Target::Track(Box::new(song.clone()));
            let asked = public.universal_lookup(&file, "Song", "Band");
            assert_eq!(asked.unwrap().1, None, "{id:?}");
        }
    }

    #[test]
    fn a_song_is_handed_on_as_its_main_artist_s_even_where_the_guest_alone_has_a_page() {
        use crate::domain::{Credit, Track};
        let mut song = Track::sample("Song", "Main, Guest", std::time::Duration::ZERO);
        song.artists = vec![Credit {
            id: "g".into(),
            name: "Guest".into(),
        }];
        song.credited = vec!["Main".into(), "Guest".into()];
        let song = music::SongRef::of(&super::shared_track(&song)).unwrap();
        assert_eq!(song.artist(), "Main");
    }

    #[test]
    fn a_song_is_handed_on_with_each_artist_credited_once() {
        use crate::domain::{Credit, Track};
        let page = |id: &str, name: &str| Credit {
            id: id.into(),
            name: name.into(),
        };
        let handed = |song: &Track| -> Vec<String> {
            let artists = super::shared_track(song).artist_refs;
            let each = artists.iter();
            each.map(|a| match (&a.id, a.channel) {
                (Some(id), true) => format!("{} on {id}", a.name),
                (Some(id), false) => format!("{} at {id}", a.name),
                (None, _) => a.name.clone(),
            })
            .collect()
        };
        // Guest has a page, and Main is the channel the song is on.
        let mut song = Track::sample("Song", "Main, Guest", std::time::Duration::ZERO);
        song.artists = vec![page("g", "Guest")];
        song.credited = vec!["Main".into(), "Guest".into()];
        song.channels = vec!["UC-1".into()];
        assert_eq!(handed(&song), ["Main on UC-1", "Guest at g"]);
        let received = super::session_track(super::shared_track(&song));
        assert_eq!(received.credited, song.credited, "what a scrobbler lists");
        assert_eq!(received.artists, song.artists, "the pages a opens");
        assert_eq!(received.channels, song.channels, "what AI music is told by");
        // Whose channel it is cannot be told of two.
        song.credited.push("Other".into());
        assert_eq!(handed(&song), ["Main", "Guest at g", "Other"]);
        // A history from before every name was kept has the pages alone.
        song.artists.insert(0, page("m", "Main"));
        song.credited.clear();
        assert_eq!(handed(&song), ["Main at m", "Guest at g"]);
        // Two of one name are two artists.
        song.artists = vec![page("n1", "Nova"), page("n2", "Nova")];
        song.credited = vec!["Nova".into(), "Nova".into()];
        song.channels.clear();
        assert_eq!(handed(&song), ["Nova at n1", "Nova at n2"]);
    }

    #[test]
    fn a_setting_asks_for_the_best_level_the_service_serves_at_or_below_it() {
        use crate::domain::Quality;
        // High and lossless offered: hi-res falls to lossless, and low,
        // below them both, rises to the lowest.
        let session = super::Session::sample();
        let cases = [
            (Quality::HiResLossless, music::Quality::Lossless),
            (Quality::Lossless, music::Quality::Lossless),
            (Quality::High, music::Quality::High),
            (Quality::Low, music::Quality::High),
        ];
        for (setting, served) in cases {
            assert_eq!(session.serves(setting), served, "{setting:?}");
        }
        // None offered: whatever it has, asked for the same way each time.
        let session = super::Session::sample_without_levels();
        for setting in [Quality::HiResLossless, Quality::Low] {
            assert_eq!(session.serves(setting), music::Quality::default());
        }
    }

    #[tokio::test]
    async fn an_artists_tracks_are_all_the_service_gives_not_the_ten_of_their_page() {
        let given = (0..30)
            .map(|i| music::Track {
                id: Some(i.to_string().into()),
                name: format!("Track {i}"),
                playable: true,
                ..Default::default()
            })
            .collect();
        let shelf = crate::catalogue::Shelf {
            tracks: [("8847".to_owned(), given)].into(),
            ..Default::default()
        };
        let tracks = super::Session::sample_with(shelf.into())
            .artist_tracks("8847")
            .await
            .expect("the artist's tracks");
        let titles: Vec<_> = tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles.len(), 30);
        assert_eq!(titles[29], "Track 29");
    }

    #[tokio::test]
    async fn the_stars_are_asked_for_once_every_track_has_come_back() {
        // On Apple Music each of the two walks the whole library: both at
        // once can run into its rate limit, which drops the stars.
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            all_tracks: Some(Vec::new()),
            saved_tracks: Some(Vec::new()),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        assert!(session.favourite_tracks().await.is_ok());
        let listed = shelf.listed.lock().expect("listed").clone();
        assert_eq!(listed, ["every track", "the stars"]);
    }

    #[tokio::test]
    async fn a_playlist_read_ahead_is_let_go_as_it_changes() {
        use crate::catalogue::Peek;
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            tracks: [
                ("pl".to_owned(), Vec::new()),
                ("other".to_owned(), Vec::new()),
            ]
            .into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        let (pl, other) = (Peek::Playlist("pl".into()), Peek::Playlist("other".into()));
        let reads = |id: &str| {
            let read = shelf.read.lock().expect("read");
            read.iter()
                .filter(|r| **r == format!("playlist {id}"))
                .count()
        };
        session.read_ahead(&pl).await.expect("read ahead");
        session.read_ahead(&other).await.expect("read ahead");
        session.playlist_tracks("pl").await.expect("opened");
        assert_eq!(reads("pl"), 1, "opened from the read ahead");
        session.read_ahead(&pl).await.expect("read ahead");
        let id = crate::domain::TrackId::from(1);
        let update = music::SmartPlaylistUpdate::default();
        let ids = ["1".to_owned()];
        for change in 0..5 {
            let _ = match change {
                0 => (session.add_tracks_to_playlist("pl", std::slice::from_ref(&id))).await,
                1 => (session.remove_tracks_from_playlist("pl", std::slice::from_ref(&id))).await,
                2 => session.reorder_playlist("pl", &ids, &ids).await,
                3 => session.update_smart_playlist("pl", update.clone()).await,
                _ => session.delete_playlist("pl").await,
            };
            let _ = session.read_ahead(&pl).await;
            let _ = session.read_ahead(&other).await;
            assert_eq!((reads("pl"), reads("other")), (3 + change, 1), "{change}");
        }
    }

    #[tokio::test]
    async fn a_playlist_read_ahead_while_a_change_to_it_is_on_its_way_is_let_go_once_it_lands() {
        use crate::catalogue::Peek;
        let shelf = std::sync::Arc::new(crate::catalogue::Shelf {
            tracks: [("pl".to_owned(), Vec::new())].into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(std::sync::Arc::clone(&shelf));
        let pl = Peek::Playlist("pl".into());
        let slow = [crate::domain::TrackId("slow".into())];
        let add = session.add_tracks_to_playlist("pl", &slow);
        let (added, ahead) = tokio::join!(add, session.read_ahead(&pl));
        added.expect("added");
        ahead.expect("read ahead");
        session.playlist_tracks("pl").await.expect("opened");
        let read = shelf.read.lock().expect("read").clone();
        assert_eq!(read, ["playlist pl", "playlist pl"], "read afresh");
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_ahead_that_failed_or_never_answered_is_let_go_to_be_tried_again() {
        use crate::catalogue::Peek;
        let session = super::Session::sample_with(std::sync::Arc::default());
        for id in ["stalled", "gone"] {
            let peek = Peek::Album(id.into());
            let read = tokio::time::timeout(super::PATIENCE * 2, session.read_ahead(&peek)).await;
            assert!(matches!(read, Ok(Err(_))), "{id}: {read:?}");
            assert!(!session.holds_ahead(&peek), "{id}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_artists_picture_is_the_services_none_where_it_has_none_and_why_where_it_failed() {
        let shelf = super::super::Shelf {
            portraits: [(
                "ar-1".to_owned(),
                "https://i.scdn.co/image/miles".to_owned(),
            )]
            .into(),
            ..Default::default()
        };
        let session = super::Session::sample_with(Arc::new(shelf));
        let miles = session.portrait("ar-1".into()).await;
        assert_eq!(miles, Ok(Some("https://i.scdn.co/image/miles".to_owned())));
        assert_eq!(session.portrait("ar-2".into()).await, Ok(None));
        let bare = super::Session::sample();
        assert!(
            bare.portrait("ar-1".into()).await.is_err(),
            "no pictures at all"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_search_shows_each_kind_as_it_lands_and_the_portraits_once_all_have() {
        let provider = music::ItemId::provider;
        let shelf = |all_tracks| super::super::Shelf {
            all_tracks,
            all_albums: vec![music::Album {
                id: provider("al-2"),
                name: "Milestones".into(),
                ..Default::default()
            }],
            playlists: vec![music::Playlist {
                id: provider("pl-1"),
                name: "Blue Mix".into(),
                ..Default::default()
            }],
            all_artists: vec![music::SavedArtist {
                id: provider("ar-2"),
                name: "Bill Evans".into(),
                ..Default::default()
            }],
            portraits: [("ar-1".to_owned(), "miles.jpg".to_owned())].into(),
            ..Default::default()
        };
        let session = super::Session::sample_with(Arc::new(shelf(Some(vec![a_track("t1")]))));
        fn joined<T>(rows: &[T], name: impl Fn(&T) -> String) -> String {
            rows.iter().map(name).collect::<Vec<_>>().join(", ")
        }
        let kinds = |r: &crate::search::Results| {
            [
                r.query.clone(),
                joined(&r.tracks, |t| t.title.clone()),
                joined(&r.albums, |a| a.title.clone()),
                joined(&r.playlists, |p| p.title.clone()),
                joined(&r.artists, |a| {
                    format!("{} {}", a.name, a.picture.as_deref().unwrap_or("-"))
                }),
            ]
        };
        let shown = |query: &str, albums: &str, miles: &str| {
            [
                query,
                "So What",
                albums,
                "Blue Mix",
                &format!("Bill Evans -, Miles Davis {miles}"),
            ]
            .map(str::to_owned)
        };
        let cover = "https://x/c.jpg";
        // The albums never answer: the rest shows all the same, the album
        // and the artist behind the track with its cover.
        let mut seen = Vec::new();
        let search = session.search("stalled", |r| seen.push(kinds(&r)));
        let late = tokio::time::timeout(Duration::from_secs(60), search).await;
        assert!(late.is_err());
        assert_eq!(seen.last(), Some(&shown("stalled", "Kind of Blue", cover)));
        // Every kind answered, the portraits come with the whole answer.
        let albums = "Milestones, Kind of Blue";
        let mut seen = Vec::new();
        let search = session.search("so what", |r| seen.push(kinds(&r)));
        let (found, trouble) = search.await.expect("found");
        assert_eq!(trouble, None);
        assert_eq!(seen.last(), Some(&shown("so what", albums, cover)));
        assert_eq!(kinds(&found), shown("so what", albums, "miles.jpg"));
        // A kind that failed is none, and what it said comes with the rest.
        let session = super::Session::sample_with(Arc::new(shelf(None)));
        let (found, trouble) = session.search("so what", drop).await.expect("found");
        assert_eq!(found.albums.len(), 1);
        let trouble = trouble.unwrap_or_default();
        assert!(trouble.starts_with("the track search failed"), "{trouble}");
    }

    #[tokio::test]
    async fn stars_a_whole_library_cannot_list_are_unread_but_a_refusal_signs_out() {
        // Read as none, they would take the heart off every track.
        let whole = |stars_refused| crate::catalogue::Shelf {
            all_tracks: Some(Vec::new()),
            stars_refused,
            ..Default::default()
        };
        let unread = super::Session::sample_with(whole(false).into())
            .favourite_tracks()
            .await;
        assert!(matches!(unread, Ok((_, None))), "{unread:?}");
        let refused = super::Session::sample_with(whole(true).into())
            .favourite_tracks()
            .await;
        assert!(matches!(refused, Err(super::Error::Unauthorized)));
    }

    #[tokio::test]
    async fn a_favourites_listing_that_fails_leaves_its_kind_unread_and_no_other() {
        // No starred albums on the shelf: asking for them fails.
        let ids = with_a_followed_artist(None).favourite_ids().await;
        assert_eq!(ids.albums, None);
        let day = Some("2021-03-20T13:45:07".to_owned());
        assert_eq!(ids.artists, Some(vec![("nina".to_owned(), day)]));
        assert_eq!(ids.playlists, Some(Vec::new()));
        // What these date it by is the day it reached the library.
        for service in ["jellyfin", "plex"] {
            let session = with_a_followed_artist(Some(service));
            let artists = session.favourite_ids().await.artists;
            assert_eq!(artists, Some(vec![("nina".to_owned(), None)]), "{service}");
        }
    }

    #[tokio::test]
    async fn a_guest_followed_has_no_day_added_among_the_artists_of_a_whole_library() {
        // The day of the follow, the one date there, put the sort by date
        // added on offer and the guest above everyone.
        let artist = |id: &str| music::SavedArtist {
            id: music::ItemId::provider(id),
            added_at: Some(1_616_247_907),
            ..Default::default()
        };
        let added = |shelf: crate::catalogue::Shelf| async {
            let artists = super::Session::sample_with(shelf.into()).artists().await;
            let artists = artists.expect("the artists").into_iter();
            let days = artists.map(|a| (a.id, a.added.is_some()));
            days.collect::<Vec<_>>()
        };
        let whole = crate::catalogue::Shelf {
            all_tracks: Some(Vec::new()),
            all_artists: vec![artist("own")],
            saved_artists: vec![artist("own"), artist("guest")].into(),
            ..Default::default()
        };
        let listed = [("own".to_owned(), true), ("guest".to_owned(), false)];
        assert_eq!(added(whole).await, listed);
        // Where the section is those followed, it is when each was.
        let followed = crate::catalogue::Shelf {
            saved_artists: vec![artist("own")].into(),
            ..Default::default()
        };
        assert_eq!(added(followed).await, [("own".to_owned(), true)]);
    }

    fn with_a_followed_artist(service: Option<&'static str>) -> Arc<super::Session> {
        let shelf = crate::catalogue::Shelf {
            saved_artists: vec![music::SavedArtist {
                id: music::ItemId::provider("nina"),
                added_at: Some(1_616_247_907),
                ..Default::default()
            }]
            .into(),
            service,
            ..Default::default()
        };
        super::Session::sample_with(shelf.into())
    }

    /// A service that keeps a track's radio as a playlist.
    struct Radio;

    #[async_trait::async_trait]
    impl crate::catalogue::Extras for Radio {
        async fn radio_playlist(&self, _: &str) -> anyhow::Result<Option<String>> {
            Ok(Some("mix:1".into()))
        }
    }

    #[test]
    fn a_session_keeps_the_lyrics_its_service_has_of_its_own() {
        use crate::catalogue::sample::Sample;
        let on = |provider: Arc<dyn Provider>| {
            super::Session::open(provider, Sample::session())
                .lyrics()
                .map(|l| l.name())
        };
        let spotify = crate::catalogue::tests::spotify_away_from_home();
        assert_eq!(on(Arc::new(spotify)), Some("Spotify"));
        assert_eq!(on(Arc::new(Sample::default())), None);
    }

    /// Every playlist is read once, until one of them changes.
    #[test]
    fn the_playlists_holding_a_song_are_read_once_and_again_after_a_change_to_one() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            ..Default::default()
        };
        let shelf = Arc::new(crate::catalogue::Shelf {
            tracks: [
                ("one".to_owned(), vec![song("a"), song("b")]),
                ("two".to_owned(), vec![song("b")]),
                ("local:/three.m3u".to_owned(), vec![song("b")]),
            ]
            .into(),
            ..Default::default()
        });
        let client = Session::sample_with(Arc::clone(&shelf));
        let lists = ["one", "gone", "local:/three.m3u", "two"].map(str::to_owned);
        let holding = |id: &str| wait(client.holding(&TrackId::from(id), &lists));
        let read = || std::mem::take(&mut *shelf.read.lock().unwrap());
        assert_eq!(holding("a"), ["one"]);
        let every = lists.clone().map(|id| format!("playlist {id}"));
        assert_eq!(read(), every);
        // In the order of the lists, whether read now or before.
        assert_eq!(holding("b"), ["one", "local:/three.m3u", "two"]);
        assert_eq!(read(), ["playlist gone", "playlist local:/three.m3u"]);
        let _ = wait(client.add_tracks_to_playlist("two", &[TrackId::from("c")]));
        assert!(holding("c").is_empty());
        let again = ["gone", "local:/three.m3u", "two"].map(|id| format!("playlist {id}"));
        assert_eq!(read(), again);
    }

    #[test]
    fn a_playlist_changed_while_it_is_read_is_read_again_and_one_being_read_is_waited_for() {
        let shelf = Arc::new(crate::catalogue::Shelf {
            tracks: [("slow".to_owned(), Vec::new())].into(),
            ..Default::default()
        });
        let client = Session::sample_with(Arc::clone(&shelf));
        let (lists, a) = (["slow".to_owned()], TrackId::from("a"));
        let read = || std::mem::take(&mut *shelf.read.lock().unwrap()).len();
        let adding = client.add_tracks_to_playlist("slow", std::slice::from_ref(&a));
        let _ = wait(async { tokio::join!(client.holding(&a, &lists), adding) });
        assert_eq!(read(), 1);
        let twice = async { tokio::join!(client.holding(&a, &lists), client.holding(&a, &lists)) };
        wait(twice);
        assert_eq!(read(), 1, "again, and once for the two");
    }

    #[test]
    fn a_song_keeps_the_genres_its_service_files_it_under() {
        let genres = vec!["Synth-pop".to_owned(), "New wave".to_owned()];
        let song = music::Track {
            genres: genres.clone(),
            ..Default::default()
        };
        assert_eq!(track(song).genres, genres);
    }

    #[test]
    fn a_song_of_a_shared_playlist_says_who_put_it_there() {
        let by = |name: Option<&str>| {
            let mut song = music::Track::default();
            let by = name.map(|name| music::Contributor {
                name: name.into(),
                ..music::Contributor::unnamed("sam")
            });
            song.meta.edit(|meta| meta.added_by = by.map(Arc::new));
            track(song).added_by
        };
        assert_eq!(by(Some("Sam")).as_deref(), Some("Sam"));
        assert_eq!((by(Some("")), by(None)), (None, None));
    }

    #[tokio::test]
    async fn a_spotify_playlist_is_read_as_the_one_that_names_who_added_its_songs() {
        for (service, by) in [("spotify", "Sam"), ("tidal", "account-1")] {
            let mut song = a_track("1");
            let account = Arc::new(music::Contributor::unnamed("account-1"));
            song.meta.edit(|meta| meta.added_by = Some(account));
            let shelf = Arc::new(crate::catalogue::Shelf {
                service: Some(service),
                tracks: [("pl".to_owned(), vec![song])].into(),
                ..Default::default()
            });
            let session = super::Session::sample_with(shelf);
            let read = session.playlist_tracks("pl").await.expect("read");
            assert_eq!(read[0].added_by.as_deref(), Some(by), "{service}");
        }
    }

    #[test]
    fn the_day_a_song_was_liked_is_told_where_the_library_is_the_stars_as_where_it_is_everything() {
        let song = music::Track {
            id: Some("a".into()),
            added_at: Some(1_616_247_907),
            ..Default::default()
        };
        for all_tracks in [None, Some(Vec::new())] {
            let client = Session::sample_with(Arc::new(crate::catalogue::Shelf {
                saved_tracks: Some(vec![song.clone()]),
                all_tracks,
                ..Default::default()
            }));
            let (_, loved) = wait(client.favourite_tracks()).expect("the stars");
            let day = Some("2021-03-20T13:45:07".to_owned());
            assert_eq!(loved, Some(vec![(vec![TrackId::from("a")], day)]));
        }
        // What these date it by is the day its file reached the library.
        for service in ["jellyfin", "plex"] {
            let client = Session::sample_with(Arc::new(crate::catalogue::Shelf {
                saved_tracks: Some(vec![song.clone()]),
                all_tracks: Some(Vec::new()),
                service: Some(service),
                ..Default::default()
            }));
            let (_, loved) = wait(client.favourite_tracks()).expect("the stars");
            let day = None::<String>;
            let listed = Some(vec![(vec![TrackId::from("a")], day)]);
            assert_eq!(loved, listed, "{service}");
        }
    }

    #[test]
    fn a_favourite_goes_by_the_ids_it_was_liked_under_but_for_one_listed_for_itself() {
        let song = |id: &str, aliases: &[&str]| {
            let mut song = music::Track {
                id: Some(id.into()),
                ..Default::default()
            };
            let aliases = aliases.iter().map(|id| (*id).into()).collect();
            song.meta.edit(|meta| meta.aliases = aliases);
            song
        };
        let saved = vec![song("song", &["video", "other"]), song("other", &[])];
        for all_tracks in [None, Some(Vec::new())] {
            let client = Session::sample_with(Arc::new(crate::catalogue::Shelf {
                saved_tracks: Some(saved.clone()),
                all_tracks,
                ..Default::default()
            }));
            let (_, loved) = wait(client.favourite_tracks()).expect("the stars");
            let ids = loved.into_iter().flatten().map(|(ids, _)| ids);
            let named = |ids: &[&str]| ids.iter().map(|id| TrackId::from(*id)).collect();
            let expected: [Vec<TrackId>; 2] = [named(&["song", "video"]), named(&["other"])];
            assert!(ids.eq(expected));
        }
    }

    #[test]
    fn a_larger_cover_is_named_by_the_service_or_read_off_the_album_and_a_file_has_none() {
        let larger = |sizes_covers, cover: &str, albums_own: &str| {
            let album = music::Album {
                cover_large: Some(albums_own.to_owned()),
                ..Default::default()
            };
            let shelf = Arc::new(crate::catalogue::Shelf {
                sizes_covers,
                albums: [("7".to_owned(), album)].into(),
                tracks: [("7".to_owned(), Vec::new())].into(),
                ..Default::default()
            });
            let client = Session::sample_with(Arc::clone(&shelf));
            let track = Track {
                cover: Some(cover.to_owned()),
                album_id: Some("7".to_owned()),
                ..Track::sample("Song", "Someone", std::time::Duration::ZERO)
            };
            let found = wait(client.larger_covers(&track));
            let read = shelf.read.lock().unwrap().clone();
            (found, read)
        };
        let urls = |urls: &[&str]| urls.iter().map(|u| u.to_string()).collect::<Vec<_>>();

        // The original first: it is the one drawn once both are here.
        let (found, read) = larger(true, "https://x/s", "https://x/album");
        assert_eq!(
            found,
            urls(&["https://x/s?Large?Full", "https://x/s?Large"])
        );
        assert!(read.is_empty(), "no album asked for: {read:?}");

        let (found, read) = larger(false, "https://x/s", "https://x/album");
        assert_eq!(found, urls(&["https://x/album"]));
        assert_eq!(read, ["album 7"]);

        let (found, _) = larger(false, "https://x/s", "https://x/s");
        assert!(found.is_empty(), "the same picture is no larger one");

        // A file's cover is the whole picture already.
        let (found, read) = larger(true, "file:///music/cover.jpg", "https://x/album");
        assert!(found.is_empty() && read.is_empty(), "{found:?} {read:?}");
    }

    #[test]
    fn a_youtube_video_s_still_is_drawn_at_its_full_size_where_it_is_on_no_album() {
        let mut session = Session::sample();
        let youtube = super::super::extras_for("youtube", &session.api);
        Arc::get_mut(&mut session).expect("alone").extras = youtube;
        let larger = |cover: &str| {
            let track = Track {
                cover: Some(cover.to_owned()),
                ..Track::sample("Video", "Someone", std::time::Duration::ZERO)
            };
            wait(session.larger_covers(&track))
        };
        // Listed at 480 by 360, cropped.
        let still = "https://i.ytimg.com/vi/3Xf1Wt7Z-RY";
        let listed = format!("{still}/hqdefault.jpg?sqp=-oay&rs=AMzJ");
        assert_eq!(larger(&listed), [format!("{still}/hq720.jpg")]);
        // A song's cover is only ever named smaller than it is.
        let square = "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj";
        assert!(larger(square).is_empty());
    }

    fn wait<T>(what: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime")
            .block_on(what)
    }

    #[tokio::test(start_paused = true)]
    async fn the_playlists_filled_from_rules_come_as_cards_each_asked_for_its_rules() {
        let playlist = |id: &str, name: &str, read_only| music::Playlist {
            id: music::ItemId::provider(id),
            name: name.into(),
            read_only,
            ..Default::default()
        };
        let listed = || {
            vec![
                playlist("mine", "Mine", false),
                // The server is busy the first time it is asked about it.
                playlist("flaky", "Flaky", true),
                playlist("workout", "Workout", true),
                // Another account's, which nobody here may change either.
                playlist("theirs", "Theirs", true),
            ]
        };
        let rules = music::SmartRules::new(music::RuleGroup::All(Vec::new()));
        let filled = || {
            let rules = ["workout", "flaky"].map(|id| (id.to_owned(), rules.clone()));
            Arc::new(crate::catalogue::Shelf {
                playlists: listed(),
                rules: Some(std::sync::Mutex::new(rules.into())),
                ..Default::default()
            })
        };
        let shelf = filled();
        let session = super::Session::sample_with(Arc::clone(&shelf));
        let mut told: Vec<Vec<Card>> = Vec::new();
        let began = tokio::time::Instant::now();
        let read = session.smart_playlists(|cards| told.push(cards)).await;
        read.expect("its playlists");
        assert_eq!(began.elapsed(), logic::home::RETRIES[0], "asked again once");
        let titles = |cards: &[Card]| -> Vec<String> {
            cards.iter().map(|card| card.title.clone()).collect()
        };
        // Told at once without the one it could not ask about, then with
        // it, where the server lists it.
        assert_eq!(told.len(), 2);
        assert_eq!(titles(&told[0]), ["Workout"]);
        assert_eq!(titles(&told[1]), ["Flaky", "Workout"]);
        assert_eq!(told[1][1].target, Some(Target::Playlist("workout".into())));
        // Only those nobody may change were asked about, and only the one
        // left unanswered a second time.
        let asked = shelf.listed.lock().expect("listed").clone();
        let asked: Vec<&str> = (asked.iter().map(String::as_str))
            .filter(|asked| asked.starts_with("rules"))
            .collect();
        let once = ["rules of flaky", "rules of workout", "rules of theirs"];
        assert_eq!(asked, [&once[..], &["rules of flaky"]].concat());
        // Read again while it waits to ask once more, an older reading
        // tells no more: the newer one found them all.
        let session = super::Session::sample_with(filled());
        let (mut older, mut newer) = (Vec::new(), Vec::new());
        let first = session.smart_playlists(|cards| older.push(cards.len()));
        let second = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            session
                .smart_playlists(|cards| newer.push(cards.len()))
                .await
        };
        let (first, second) = tokio::join!(first, second);
        first.and(second).expect("both read");
        assert_eq!((older, newer), (vec![1], vec![2]));
        // A server that fills none from rules tells none, and is not asked.
        let plain = Arc::new(crate::catalogue::Shelf {
            playlists: listed(),
            ..Default::default()
        });
        let session = super::Session::sample_with(Arc::clone(&plain));
        let mut tells = 0;
        session.smart_playlists(|_| tells += 1).await.expect("none");
        assert_eq!(tells, 0);
        assert!(plain.listed.lock().expect("listed").is_empty());
        assert!(!session.plays_stations());
        let own = crate::catalogue::Shelf {
            own_stations: true,
            ..Default::default()
        };
        assert!(super::Session::sample_with(Arc::new(own)).plays_stations());
    }

    #[test]
    fn an_artist_shown_without_a_picture_is_given_the_portrait_found() {
        let artist = |id: &str, cover: Option<&str>| {
            super::GenreItem::Artist(music::SavedArtist {
                id: music::ItemId::provider(id),
                name: id.to_uppercase(),
                cover: cover.map(Into::into),
                added_at: None,
            })
        };
        let page = vec![super::GenreSection {
            title: "Recently played".into(),
            items: vec![
                artist("a", None),
                artist("b", Some("https://x/own.jpg")),
                artist("a", None),
                super::GenreItem::Track(music::Track::default()),
            ],
            more: None,
        }];
        assert_eq!(super::faceless(&page), ["a"], "each once, and only those");

        let found = [("a".to_owned(), "https://x/a.jpg".to_owned())].into();
        let page = super::portrayed(page, &found);
        let covers: Vec<_> = page[0]
            .items
            .iter()
            .filter_map(|item| match item {
                super::GenreItem::Artist(artist) => Some(artist.cover.as_deref()),
                _ => None,
            })
            .collect();
        assert_eq!(
            covers,
            [
                Some("https://x/a.jpg"),
                Some("https://x/own.jpg"),
                Some("https://x/a.jpg")
            ],
            "its own picture is kept"
        );
    }

    /// What each place that shows artists draws of `id`, whom the service
    /// lists with `picture`, and of one it lists without any, whose
    /// portrait is looked up and is `picture` too.
    fn faces(id: music::ItemId, files: bool, picture: &str) -> Vec<(&'static str, Option<String>)> {
        let bare = match files {
            true => music::ItemId::local("local-artist:bare"),
            false => music::ItemId::provider("bare"),
        };
        let artist = |id: &music::ItemId, cover: Option<&str>| music::SavedArtist {
            id: id.clone(),
            name: id.to_string(),
            cover: cover.map(Into::into),
            added_at: None,
        };
        let listed = vec![artist(&id, Some(picture)), artist(&bare, None)];
        let genre = GenreSection {
            title: "Artists".into(),
            items: listed.iter().cloned().map(GenreItem::Artist).collect(),
            more: None,
        };
        let portrait = |id: &music::ItemId| (id.to_string(), picture.to_owned());
        let session = super::Session::sample_with(Arc::new(crate::catalogue::Shelf {
            files,
            all_tracks: Some(Vec::new()),
            all_artists: listed,
            portraits: [&id, &bare].map(portrait).into(),
            tracks: [(id.to_string(), Vec::new())].into(),
            picks: Some(music::GenreDetail {
                sections: vec![genre],
                ..Default::default()
            }),
            ..Default::default()
        }));
        wait(async {
            let artists = session.artists().await.expect("Artists");
            let (found, _) = session.search("nina", drop).await.expect("a search");
            let page = session.artist_page(&id.to_string()).await.expect("a page");
            let genre = session.editors_picks().await.expect("a genre's page");
            let cards = &genre.rows[0].cards;
            vec![
                ("Artists", artists[0].picture.clone()),
                ("a search", found.artists[0].picture.clone()),
                ("a search, looked up", found.artists[1].picture.clone()),
                ("the artist's page", page.picture),
                ("a genre's page", cards[0].cover_url.clone()),
                ("a genre's page, looked up", cards[1].cover_url.clone()),
            ]
        })
    }

    #[test]
    fn the_account_s_plays_come_as_songs_of_this_service_a_page_at_a_time() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: id.into(),
            playable: true,
            // When it was played, which is not when it joined a library.
            added_at: Some(1_796_205_600),
            ..Default::default()
        };
        let page = |ids: &[&str], next: Option<&str>| music::Plays {
            tracks: ids.iter().copied().map(song).collect(),
            next: next.map(str::to_owned),
            dated: true,
        };
        let session = super::Session::sample_with(Arc::new(crate::catalogue::Shelf {
            account_plays: [
                (None, page(&["new", "newer"], Some("older"))),
                (Some("older".to_owned()), page(&["old"], None)),
            ]
            .into(),
            ..Default::default()
        }));
        let read = |from: Option<&'static str>| {
            let (plays, next) = wait(session.account_plays(from)).expect("a page");
            let seen = |play: &Track| {
                (
                    play.id.0.clone(),
                    play.service.clone(),
                    play.added.is_some(),
                )
            };
            (plays.iter().map(seen).collect::<Vec<_>>(), next)
        };
        let here = || Some(session.slug().to_owned());
        let (plays, next) = read(None);
        assert_eq!(
            plays,
            [
                ("new".into(), here(), false),
                ("newer".into(), here(), false)
            ]
        );
        assert_eq!(next.as_deref(), Some("older"));
        let (plays, next) = read(Some("older"));
        assert_eq!(plays, [("old".into(), here(), false)]);
        assert_eq!(next, None);
    }

    #[test]
    fn a_server_names_no_file_as_an_artists_picture_while_a_folder_of_music_does() {
        let (server, folder) = (music::ItemId::provider, music::ItemId::local);
        for (id, files, picture, shown) in [
            (server("nina"), false, "https://x/nina.jpg", true),
            // Read from this disk: any file on it, or on Windows one on a
            // machine that is signed in to as it is opened.
            (server("nina"), false, "file:///etc/x.jpg", false),
            // An id is the server's to write, and says nothing.
            (
                server("local-artist:nina"),
                false,
                "file:///etc/x.jpg",
                false,
            ),
            (
                folder("local-artist:nina"),
                true,
                "file:///music/nina.jpg",
                true,
            ),
        ] {
            let expected = shown.then(|| picture.to_owned());
            let mut wrong = faces(id.clone(), files, picture);
            wrong.retain(|(_, face)| *face != expected);
            assert!(wrong.is_empty(), "{id}, {picture}: {wrong:?}");
        }
    }

    #[test]
    fn a_collection_radio_too_short_for_a_list_is_topped_up_with_its_next_stretch() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            playable: true,
            ..Default::default()
        };
        let ids = |tracks: Vec<music::Track>| -> Vec<String> {
            tracks
                .into_iter()
                .filter_map(|t| Some(t.id?.to_string()))
                .collect()
        };
        let next = || logic::station::Next::Provider("next".into());
        let asked = std::cell::RefCell::new(Vec::new());
        let more = |answer: anyhow::Result<Vec<music::Track>>| {
            let asked = &asked;
            move |from: logic::station::Next| {
                asked.borrow_mut().push(from);
                async move { answer.map(|tracks| (tracks, None)) }
            }
        };

        // A blended radio opens with one song: the stretch after it comes
        // too, the song not twice.
        let tracks = wait(super::topped_up(
            vec![song("1")],
            Some(next()),
            more(Ok(vec![song("1"), song("2"), song("3")])),
        ));
        assert_eq!(ids(tracks), ["1", "2", "3"]);
        assert_eq!(asked.take(), [next()]);

        // Long enough already, or with nothing after it: nothing more asked.
        let long: Vec<_> = (0..logic::station::LOOKAHEAD)
            .map(|i| song(&i.to_string()))
            .collect();
        let tracks = wait(super::topped_up(
            long,
            Some(next()),
            more(Ok(vec![song("x")])),
        ));
        assert_eq!(tracks.len(), logic::station::LOOKAHEAD);
        let tracks = wait(super::topped_up(
            vec![song("1")],
            None,
            more(Ok(vec![song("x")])),
        ));
        assert_eq!(ids(tracks), ["1"]);
        assert!(asked.take().is_empty());

        // A next stretch that fails leaves the first one to play.
        let tracks = wait(super::topped_up(
            vec![song("1")],
            Some(next()),
            more(Err(anyhow::anyhow!("down"))),
        ));
        assert_eq!(ids(tracks), ["1"]);

        // A song the service lists and will not stream is left out of the
        // first stretch as of the next.
        let locked = music::Track {
            playable: false,
            ..song("locked")
        };
        let tracks = wait(super::topped_up(
            vec![locked, song("1")],
            None,
            more(Ok(Vec::new())),
        ));
        assert_eq!(ids(tracks), ["1"]);

        // Nor is a song listed again from another release, in the first
        // stretch or in the next.
        let release = |id: &str| music::Track {
            name: "Night Bus".into(),
            artists: "Someone".into(),
            duration: Duration::from_secs(200),
            ..song(id)
        };
        let tracks = wait(super::topped_up(
            vec![release("album"), release("single")],
            None,
            more(Ok(Vec::new())),
        ));
        assert_eq!(ids(tracks), ["album"]);
        let tracks = wait(super::topped_up(
            vec![release("album")],
            Some(next()),
            more(Ok(vec![release("single"), song("2")])),
        ));
        assert_eq!(ids(tracks), ["album", "2"]);
    }

    /// The home page as it is once all of it has been read.
    async fn home_of(session: &Session) -> super::Result<Home> {
        let mut pages = Vec::new();
        session.home(false, |page| pages.push(page)).await?;
        Ok(pages.pop().unwrap_or_default())
    }

    #[tokio::test]
    async fn a_service_that_picks_nothing_gets_its_page_then_quick_picks_mixed_from_the_library() {
        let liked = |id: &str| music::Track {
            id: Some(id.into()),
            name: id.into(),
            playable: true,
            ..Default::default()
        };
        let kept = music::Album {
            id: music::ItemId::provider("al"),
            name: "Kept".into(),
            ..Default::default()
        };
        let mixes = shelf("Mixes", vec![record("Mix")]);
        let unpicked = crate::catalogue::Shelf {
            feed: vec![mixes.clone()],
            saved_tracks: Some(vec![liked("a"), liked("b")]),
            saved_albums: Some(vec![kept].into()),
            ..Default::default()
        };
        let session = Session::sample_with(Arc::new(unpicked));
        let mut pages = Vec::new();
        (session.home(false, |page| pages.push(page)).await).expect("the home page");
        let titles = |page: &Home| -> Vec<(String, Vec<String>)> {
            let rows = page.rows.iter().map(|row| {
                let mut cards: Vec<String> = row.cards.iter().map(|c| c.title.clone()).collect();
                // The mix is drawn at random.
                cards.sort();
                (row.heading.clone(), cards)
            });
            rows.collect()
        };
        let own = ("Mixes".to_owned(), vec!["Mix".to_owned()]);
        let deck = ["Kept", "a", "b"].map(str::to_owned).to_vec();
        assert_eq!(pages.len(), 2, "the page, then the page with its mix");
        assert_eq!(titles(&pages[0]), std::slice::from_ref(&own));
        assert_eq!(
            titles(&pages[1]),
            [("Quick picks".to_owned(), deck), own.clone()]
        );
        // A service with picks of its own, or an empty library, has the one page.
        let picked = crate::catalogue::Shelf {
            feed: vec![mixes.clone()],
            all_tracks: Some(vec![liked("p")]),
            saved_tracks: Some(vec![liked("a")]),
            ..Default::default()
        };
        let bare = crate::catalogue::Shelf {
            feed: vec![mixes],
            saved_tracks: Some(Vec::new()),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        // So has one whose feed is empty: it waits for its mix, as an empty
        // page is drawn from the collection.
        let empty = |saved: Vec<music::Track>| crate::catalogue::Shelf {
            saved_tracks: Some(saved),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        };
        let one = [
            (picked, Some("Quick picks")),
            (bare, Some("Mixes")),
            (empty(vec![liked("a")]), Some("Quick picks")),
            (empty(Vec::new()), None),
        ];
        for (shelf, first) in one {
            let session = Session::sample_with(Arc::new(shelf));
            let mut pages = Vec::new();
            (session.home(false, |page| pages.push(page)).await).expect("the home page");
            assert_eq!(pages.len(), 1, "{first:?}");
            let heading = pages[0].rows.first().map(|row| row.heading.as_str());
            assert_eq!(heading, first);
        }
    }

    #[tokio::test]
    async fn quick_picks_are_mixed_from_the_playlists_played_lately_where_no_song_is_saved() {
        let song = |id: &str| music::Track {
            id: Some(id.into()),
            name: id.into(),
            playable: true,
            ..Default::default()
        };
        let playlist = music::Playlist {
            id: music::ItemId::provider("pl"),
            name: "On repeat".into(),
            ..Default::default()
        };
        let cards = async |saved: Option<Vec<music::Track>>| {
            let session = Session::sample_with(Arc::new(crate::catalogue::Shelf {
                listened: vec![GenreItem::Playlist(playlist.clone())],
                tracks: [("pl".to_owned(), vec![song("a"), song("b")])].into(),
                saved_tracks: saved,
                saved_albums: Some(Vec::new().into()),
                ..Default::default()
            }));
            let page = home_of(&session).await.expect("the home page");
            let deck = page.rows.first().expect("a deck");
            assert_eq!(deck.heading, "Quick picks");
            let mut cards: Vec<String> = deck.cards.iter().map(|c| c.title.clone()).collect();
            // The mix is drawn at random, after what was played lately.
            cards[1..].sort();
            cards
        };
        assert_eq!(cards(Some(Vec::new())).await, ["On repeat", "a", "b"]);
        // A saved song is what the picks are mixed from, and the playlist
        // is not read for them.
        assert_eq!(cards(Some(vec![song("s")])).await, ["On repeat", "s"]);
        // Nor is it where the saved songs could not be read: there may be some.
        assert_eq!(cards(None).await, ["On repeat"]);
    }

    #[tokio::test]
    async fn a_mix_is_made_from_the_library_as_last_read_and_not_sent_once_the_page_is_read_again()
    {
        let liked = music::Track {
            id: Some("a".into()),
            name: "a".into(),
            playable: true,
            ..Default::default()
        };
        let shelf = Arc::new(crate::catalogue::Shelf {
            feed: vec![shelf("Mixes", vec![record("Mix")])],
            saved_tracks: Some(vec![liked]),
            saved_albums: Some(Vec::new().into()),
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&shelf));
        let stars = || {
            let listed = shelf.listed.lock().expect("listed");
            listed.iter().filter(|l| *l == "the stars").count()
        };
        session.favourite_tracks().await.expect("the favourites");
        let mut pages = 0;
        (session.home(false, |_| pages += 1).await).expect("the home page");
        assert_eq!((pages, stars()), (2, 1), "mixed from the favourites read");
        // Asked for again while the first page of this reading is drawn.
        let mut pages = 0;
        let again = |_| {
            pages += 1;
            session
                .home_reads
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        session.home(false, again).await.expect("the home page");
        assert_eq!(pages, 1, "the mix of a reading overtaken");
    }

    #[test]
    fn a_mix_goes_after_what_the_deck_holds_and_repeats_none_of_it() {
        let track = |id: &str| {
            GenreItem::Track(music::Track {
                id: Some(id.into()),
                name: id.into(),
                ..Default::default()
            })
        };
        let named = |shelves: Vec<GenreSection>| -> Vec<(String, Vec<String>)> {
            let name = |item: &GenreItem| match item {
                GenreItem::Track(track) => track.name.clone(),
                _ => String::new(),
            };
            let each = shelves.iter();
            each.map(|s| (s.title.clone(), s.items.iter().map(name).collect()))
                .collect()
        };
        let mix = [track("a"), track("m")];
        let played = shelf("Quick picks", vec![track("r"), track("a")]);
        let mixes = shelf("Mixes", vec![track("x")]);
        let after = named(super::with_mix(vec![played, mixes.clone()], true, &mix));
        let own = ("Mixes".to_owned(), vec!["x".to_owned()]);
        let deck = |cards: &[&str]| {
            (
                "Quick picks".to_owned(),
                cards.iter().map(|c| (*c).to_owned()).collect(),
            )
        };
        assert_eq!(after, [deck(&["r", "a", "m"]), own.clone()]);
        // No deck yet: the mix opens the page, over a shelf of the
        // service's own whatever it is called.
        let alone = named(super::with_mix(vec![mixes], false, &mix));
        assert_eq!(alone, [deck(&["a", "m"]), own]);
        let theirs = shelf("Quick picks", vec![track("t")]);
        let both = named(super::with_mix(vec![theirs], false, &mix));
        assert_eq!(both, [deck(&["a", "m"]), deck(&["t"])]);
    }

    #[test]
    fn what_was_played_lately_leads_the_quick_picks_and_is_not_picked_twice() {
        let track = |id: &str| music::Track {
            id: Some(id.into()),
            name: id.into(),
            ..Default::default()
        };
        let album = super::GenreItem::Album(music::Album {
            id: music::ItemId::provider("x"),
            name: "X".into(),
            ..Default::default()
        });
        let again = [album, super::GenreItem::Track(track("a"))];
        let mixes = super::GenreSection {
            title: "Mixes".into(),
            items: vec![super::GenreItem::Track(track("m"))],
            more: None,
        };
        let empty = super::GenreSection {
            title: "Nothing".into(),
            items: Vec::new(),
            more: None,
        };
        let feed = music::HomeFeed {
            listen_again: again.to_vec(),
            quick_picks: Some(vec![track("a"), track("b")]),
            sections: vec![mixes, empty],
        };
        let named = |item: &super::GenreItem| match item {
            super::GenreItem::Track(track) => track.name.clone(),
            super::GenreItem::Album(album) => album.name.clone(),
            _ => String::new(),
        };
        let shelves: Vec<(String, Vec<String>)> = (super::feed_shelves(feed).iter())
            .map(|shelf| (shelf.title.clone(), shelf.items.iter().map(named).collect()))
            .collect();
        let deck = (
            "Quick picks".to_owned(),
            vec!["X".into(), "a".into(), "b".into()],
        );
        assert_eq!(shelves, [deck, ("Mixes".to_owned(), vec!["m".into()])]);
        // A service that lists neither has no such shelf.
        assert!(super::feed_shelves(music::HomeFeed::default()).is_empty());
        // Ten of what was played, and thirty cards in all, as Sonora's deck.
        let many = |kind: &'static str, n: usize| (0..n).map(move |i| track(&format!("{kind}{i}")));
        let feed = music::HomeFeed {
            listen_again: many("played", 12).map(super::GenreItem::Track).collect(),
            quick_picks: Some(many("pick", 40).collect()),
            sections: Vec::new(),
        };
        let deck: Vec<String> = (super::feed_shelves(feed)[0].items.iter())
            .map(named)
            .collect();
        let wanted: Vec<String> = ((0..10).map(|i| format!("played{i}")))
            .chain((0..20).map(|i| format!("pick{i}")))
            .collect();
        assert_eq!(deck, wanted);
    }

    /// A song of `artist`, whose id is their name, on no album.
    fn song_of(id: &str, name: &str, artist: &str, cover: Option<&str>) -> music::Track {
        let credit = |channel| {
            Arc::from([music::ArtistRef {
                name: artist.into(),
                id: Some(music::ItemId::provider(artist)),
                channel,
            }])
        };
        music::Track {
            id: Some(id.into()),
            name: name.into(),
            artists: artist.into(),
            artist_refs: credit(artist.ends_with("uploads")),
            cover: cover.map(Into::into),
            ..Default::default()
        }
    }

    fn artist_named(name: &str, cover: Option<&str>) -> music::SavedArtist {
        music::SavedArtist {
            id: music::ItemId::provider(name),
            name: name.into(),
            cover: cover.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn a_search_shows_each_artist_once_with_their_picture_a_portrait_or_a_cover() {
        // A service may name one artist twice -- YouTube's top result and
        // its artists shelf -- and a song's may be one it named.
        let found = super::Catalog {
            artists: vec![
                artist_named("Ann", Some("https://x/ann")),
                artist_named("Bob", None),
                artist_named("Ann", Some("https://x/ann")),
            ],
            tracks: vec![
                song_of("1", "One", "Bob", Some("https://cover/1")),
                song_of("2", "Two", "Cid", None),
                song_of("3", "Three", "Cid", Some("https://cover/3")),
                song_of("4", "Four", "Dee", Some("https://cover/4")),
                // A plain video channel has no page to open.
                song_of("5", "Five", "Fan uploads", None),
            ],
            ..Default::default()
        };
        let session = super::Session::sample();
        let mut shown = session
            .ranked("a", &found, &Default::default(), &[])
            .artists;
        let names = |shown: &[Artist]| -> Vec<String> {
            let names = shown.iter().map(|a| a.name.clone());
            names.collect()
        };
        assert_eq!(names(&shown), ["Ann", "Bob", "Cid", "Dee"]);
        let portraits = [("Dee".to_owned(), "https://face/dee".to_owned())].into();
        // One who is only in the library has a cover there.
        let eve = song_of("6", "Six", "Eve", Some("https://cover/6"));
        let mine = super::Catalog {
            tracks: vec![eve],
            ..Default::default()
        };
        let mut theirs = session
            .ranked("eve", &Default::default(), &mine, &[])
            .artists;
        shown.append(&mut theirs);
        super::give_faces(&mut shown, &portraits, [&found, &mine]);
        let pictures: Vec<_> = shown.iter().map(|a| a.picture.as_deref()).collect();
        let wanted = [
            "https://x/ann",
            "https://cover/1",
            "https://cover/3",
            "https://face/dee",
            "https://cover/6",
        ];
        assert_eq!(pictures, wanted.map(Some));
    }

    #[test]
    fn an_artist_the_service_found_is_shown_behind_twenty_of_the_library() {
        let of_mine = |i: usize| song_of(&format!("s{i}"), "Song", &format!("John {i}"), None);
        let mine = super::Catalog {
            tracks: (0..20).map(of_mine).collect(),
            ..Default::default()
        };
        let found = super::Catalog {
            artists: vec![artist_named("John Lennon", None)],
            ..Default::default()
        };
        let results = super::Session::sample().ranked("john", &found, &mine, &[]);
        let last = results.artists.last().map(|artist| artist.name.as_str());
        assert_eq!((results.artists.len(), last), (21, Some("John Lennon")));
    }

    #[test]
    fn a_search_puts_what_fits_best_first_the_listener_s_own_ahead_and_leaves_nothing_out() {
        let titles = |r: &crate::search::Results| -> Vec<String> {
            r.tracks.iter().map(|t| t.title.clone()).collect()
        };
        // The service's own order, but for a song it put low whose name is
        // the very one asked for.
        let mut tracks: Vec<_> = (0..30)
            .map(|i| song_of(&format!("s{i}"), &format!("Song {i}"), "Someone", None))
            .collect();
        tracks[24].name = "Blue".into();
        let found = super::Catalog {
            tracks,
            ..Default::default()
        };
        let session = super::Session::sample();
        let results = session.ranked("blue", &found, &Default::default(), &[]);
        assert_eq!(titles(&results)[..3], ["Blue", "Song 0", "Song 1"]);
        assert_eq!(results.tracks.len(), 30, "past the twenty ranked too");

        // What the library holds and the service did not find, or found
        // further down, comes before it all.
        let mut low = found.tracks[20].clone();
        low.name = "Blue in Green".into();
        low.added_at = Some(1_616_247_907);
        let album = |id: &str, name: &str, count| music::Album {
            id: music::ItemId::provider(id),
            name: name.into(),
            track_count: count,
            ..Default::default()
        };
        let list = |id: &str, name: &str| music::Playlist {
            id: music::ItemId::provider(id),
            name: name.into(),
            ..Default::default()
        };
        let mine = super::Catalog {
            tracks: vec![
                song_of("own", "Kind of Blue", "Miles", None),
                low,
                song_of("other", "Red", "Miles", None),
            ],
            albums: vec![album("al", "Blue Train", 5), album("x", "Giant Steps", 7)],
            playlists: vec![list("pl", "Blue nights"), list("y", "Work")],
            ..Default::default()
        };
        let found = super::Catalog {
            albums: vec![album("found", "Blue", 9)],
            playlists: vec![list("theirs", "Blue hits"), list("pl", "Blue nights")],
            ..found
        };
        let results = session.ranked("blue", &found, &mine, &[]);
        let first = ["Blue in Green", "Kind of Blue", "Blue", "Song 0"];
        assert_eq!(titles(&results)[..4], first);
        assert_eq!(results.tracks.len(), 31, "each once");
        // The day one was added would give the list a column for it alone.
        assert!(results.tracks.iter().all(|track| track.added.is_none()));
        let albums: Vec<_> = (results.albums.iter())
            .map(|a| (a.title.as_str(), a.track_count))
            .collect();
        assert_eq!(albums, [("Blue Train", 5), ("Blue", 9)]);
        let lists: Vec<_> = results.playlists.iter().map(|p| &p.title[..]).collect();
        assert_eq!(lists, ["Blue nights", "Blue hits"]);
    }

    #[test]
    fn a_search_keeps_the_order_of_a_service_that_ranks_every_kind_together() {
        // YouTube Music puts first what most people look for.
        let found = super::Catalog {
            tracks: vec![
                song_of("1", "Yesterday Once More", "Carpenters", None),
                song_of("2", "Yesterday", "The Beatles", None),
            ],
            mixed: Some(music::Mixed {
                tracks: vec![0, 1],
                ..Default::default()
            }),
            ..Default::default()
        };
        let session = super::Session::sample();
        let results = session.ranked("yesterday", &found, &Default::default(), &[]);
        let titles: Vec<_> = results.tracks.iter().map(|t| &t.title[..]).collect();
        assert_eq!(titles, ["Yesterday Once More", "Yesterday"]);
        assert!(
            results.artists.is_empty(),
            "nor is any drawn from its songs"
        );
    }

    #[tokio::test]
    async fn the_best_match_is_the_first_shown_of_any_kind_once_all_have_landed() {
        use crate::search::Kind;
        let found = || super::Catalog {
            tracks: vec![song_of("1", "Get Lucky", "Daft Punk", None)],
            albums: vec![music::Album {
                id: music::ItemId::provider("al"),
                name: "Random Access Memories".into(),
                ..Default::default()
            }],
            artists: vec![artist_named("Daft Punk", None)],
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("pl"),
                name: "Robots".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let session = super::Session::sample();
        let best = |query: &str, found: &super::Catalog| {
            let results = session.ranked(query, found, &Default::default(), &[]);
            results.best
        };
        for (query, kind) in [
            ("get lucky", Kind::Track),
            ("random access memories", Kind::Album),
            ("daft punk", Kind::Artist),
            ("robots", Kind::Playlist),
        ] {
            assert_eq!(best(query, &found()), Some(kind), "{query}");
        }
        assert_eq!(best("robots", &Default::default()), None);
        // An artist with no page to open is shown nowhere.
        let mut song = song_of("2", "Alone", "Nobody", None);
        song.artist_refs = Arc::from([music::ArtistRef {
            name: "Nobody".into(),
            ..Default::default()
        }]);
        let nobody = super::Catalog {
            tracks: vec![song],
            ..Default::default()
        };
        assert_eq!(best("nobody", &nobody), Some(Kind::Track));
        // Nor is a file deleted here, which the folder may list still.
        let gone = super::TrackId("1".into());
        session.deleted.lock().expect("not poisoned").insert(gone);
        assert_eq!(best("get lucky", &found()), Some(Kind::Artist));

        // Nothing is the best of the kinds that landed first.
        let found = found();
        let session = super::Session::sample_with(Arc::new(crate::catalogue::Shelf {
            all_tracks: Some(found.tracks),
            all_albums: found.albums,
            ..Default::default()
        }));
        let mut parts = Vec::new();
        let search = session.search("get lucky", |part| parts.push(part.best));
        let (whole, _) = search.await.expect("found");
        assert!(!parts.is_empty() && parts.iter().all(Option::is_none));
        assert_eq!(whole.best, Some(Kind::Track));
    }

    /// A station the listener's server keeps, streamed from `host`.
    fn station_at(name: &str, host: &str) -> music::RadioStation {
        music::RadioStation {
            id: name.into(),
            name: name.into(),
            address: format!("http://{host}/live"),
            homepage: None,
            cover: None,
            server_cover: None,
        }
    }

    #[test]
    fn a_search_finds_the_listener_s_stations_by_name_or_host_and_one_can_be_the_best_match() {
        use crate::search::Kind;
        let kept = [
            station_at("Jazz FM", "jazz.test"),
            station_at("Talk", "voices.test"),
        ];
        let session = super::Session::sample();
        for (query, names, best) in [
            ("jazz", &["Jazz FM"][..], Some(Kind::Station)),
            ("voices", &["Talk"], Some(Kind::Station)),
            ("blue", &[], None),
        ] {
            let nothing = super::Catalog::default();
            let results = session.ranked(query, &nothing, &nothing, &kept);
            let found: Vec<_> = results.stations.iter().map(|s| &s.name[..]).collect();
            assert_eq!((&found[..], results.best), (names, best), "{query}");
            assert_eq!(
                (results.total(), results.is_empty()),
                (names.len(), names.is_empty())
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_cannot_list_its_stations_still_answers_a_search() {
        for (name, found) in [("Blue FM", 1), ("down", 0), ("stalled", 0)] {
            let shelf = crate::catalogue::Shelf {
                all_tracks: Some(vec![song_of("s", "Blue in Green", "Miles", None)]),
                stations: Some(vec![station_at(name, "blue.test")].into()),
                ..Default::default()
            };
            let session = super::Session::sample_with(Arc::new(shelf));
            let search = session.search("blue", drop);
            let answer = tokio::time::timeout(Duration::from_secs(60), search).await;
            let (results, trouble) = answer.expect("in time").expect("found");
            assert_eq!((results.tracks.len(), results.stations.len()), (1, found));
            assert_eq!(trouble, None, "nor is it said");
        }
    }

    #[tokio::test]
    async fn a_search_of_a_service_without_stations_logs_no_trouble_listing_them() {
        use crate::config::log;
        let file = log::tests::Sink::default();
        let _logged = tracing::subscriber::set_default(log::to(file.clone()));
        let searched = super::Session::sample().search("blue", drop).await;
        assert!(searched.is_ok());
        assert!(!file.text().contains("stations"), "{}", file.text());
    }

    #[tokio::test]
    async fn a_search_goes_through_the_library_read_and_waits_for_none() {
        let shelf = |all_tracks| crate::catalogue::Shelf {
            all_tracks,
            playlists: vec![music::Playlist {
                name: "Mine".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let session = super::Session::sample_with(Arc::new(shelf(None)));
        assert!(session.library_read().playlists.is_empty(), "not read yet");
        session.playlists().await.expect("the playlists");
        assert_eq!(session.library_read().playlists.len(), 1);
        let reading = session.saved.playlists.lock().await;
        assert!(session.library_read().playlists.is_empty(), "read again");
        drop(reading);

        // The starred songs and albums come up, though the service fails to
        // search its own.
        let blue = || music::Album {
            id: music::ItemId::provider("al"),
            name: "Blue Train".into(),
            ..Default::default()
        };
        let starred = crate::catalogue::Shelf {
            saved_tracks: Some(vec![song_of("s", "Kind of Blue", "Miles", None)]),
            saved_albums: Some(std::sync::Mutex::new(vec![blue()])),
            ..shelf(None)
        };
        let session = super::Session::sample_with(Arc::new(starred));
        session.favourite_tracks().await.expect("the stars");
        session.albums().await.expect("the albums");
        let (results, _) = session.search("blue", drop).await.expect("found");
        let names = (&results.tracks[0].title[..], &results.albums[0].title[..]);
        assert_eq!(names, ("Kind of Blue", "Blue Train"));
    }

    #[tokio::test]
    async fn what_is_let_go_of_comes_up_in_no_search_as_the_listener_s_own() {
        use crate::catalogue::Favourable;
        let named = |id: &str| music::Playlist {
            id: music::ItemId::provider(id),
            ..Default::default()
        };
        let album = |id: &str| music::Album {
            id: music::ItemId::provider(id),
            ..Default::default()
        };
        let songs = ["s1", "s2"].map(|id| song_of(id, "Song", "Miles", None));
        let albums = ["al1", "al2"].map(album);
        let session = super::Session::sample_with(Arc::new(crate::catalogue::Shelf {
            saved_tracks: Some(songs.into()),
            saved_albums: Some(std::sync::Mutex::new(albums.into())),
            playlists: ["pl1", "pl2", "pl3"].map(named).into(),
            ..Default::default()
        }));
        session.favourite_tracks().await.expect("the stars");
        session.albums().await.expect("the albums");
        session.playlists().await.expect("the playlists");
        let kept = || {
            let read = session.library_read();
            let songs = read.tracks.iter().filter_map(|t| t.id.as_ref());
            let songs = songs.map(ToString::to_string);
            let albums = read.albums.iter().map(|a| a.id.to_string());
            let lists = read.playlists.iter().map(|p| p.id.to_string());
            songs.chain(albums).chain(lists).collect::<Vec<_>>()
        };
        // Liked again, they stay.
        for on in [true, false] {
            let song = super::TrackId("s1".into());
            let liked = session.set_track_favourite(&song, on).await;
            liked.expect("the song");
            for what in [
                Favourable::Album("al1".into()),
                Favourable::Playlist("pl1".into()),
            ] {
                session.set_favourite(&what, on).await.expect("the rest");
            }
            let left = kept();
            match on {
                true => assert_eq!(left.len(), 7, "{left:?}"),
                false => assert_eq!(left, ["s2", "al2", "pl2", "pl3"]),
            }
        }
        session.delete_playlist("pl2").await.expect("deleted");
        assert_eq!(kept(), ["s2", "al2", "pl3"]);
    }

    #[tokio::test]
    async fn a_library_picked_out_of_a_catalogue_ranks_ahead_of_it_and_a_server_is_all_of_its_own()
    {
        let songs = || {
            vec![
                song_of("1", "Yesterday", "The Beatles", None),
                song_of("2", "Something", "The Beatles", None),
                song_of("3", "Beatles Yesterday Medley", "Someone", None),
            ]
        };
        let found = super::Catalog {
            tracks: songs(),
            ..Default::default()
        };
        let first = |session: &super::Session| {
            let mine = session.library_read();
            let results = session.ranked("beatles yesterday", &found, &mine, &[]);
            results.tracks[0].title.clone()
        };
        for (picked, read, best) in [
            // Apple Music searches its whole catalogue, in an order that counts.
            (true, 0, "Yesterday"),
            (true, 1, "Beatles Yesterday Medley"),
            // A server searches the listener's own alone: the best name wins.
            (false, 0, "Beatles Yesterday Medley"),
        ] {
            let library = songs().split_off(3 - read);
            let session = super::Session::sample_with(Arc::new(crate::catalogue::Shelf {
                all_tracks: Some(library),
                all_albums: vec![music::Album::default()],
                picked,
                ..Default::default()
            }));
            session.favourite_tracks().await.expect("the tracks");
            session.albums().await.expect("the albums");
            let kept = session.library_read();
            let wanted = (read, usize::from(picked));
            assert_eq!((kept.tracks.len(), kept.albums.len()), wanted, "{picked}");
            assert_eq!(first(&session), best, "{picked} {read}");
        }
    }

    #[test]
    fn an_album_only_a_song_names_is_shown_with_what_the_song_says() {
        let mut song = song_of("1", "So What", "Miles", Some("https://cover/1"));
        song.album = "Kind of Blue".into();
        song.album_id = Some(music::ItemId::provider("al"));
        let found = super::Catalog {
            tracks: vec![song],
            ..Default::default()
        };
        let session = super::Session::sample();
        let results = session.ranked("so what", &found, &Default::default(), &[]);
        let album = &results.albums[0];
        assert_eq!((&album.id[..], &album.title[..]), ("al", "Kind of Blue"));
        assert_eq!(album.artist, "Miles");
        assert_eq!(album.cover.as_deref(), Some("https://cover/1"));
    }

    fn found(
        tracks: anyhow::Result<Vec<music::Track>>,
        artists: anyhow::Result<Vec<music::SavedArtist>>,
    ) -> music::Found {
        music::Found {
            tracks,
            albums: Err(anyhow::anyhow!("rate limited")),
            playlists: Ok(Vec::new()),
            artists,
            mixed: None,
        }
    }

    fn refused() -> anyhow::Error {
        anyhow::Error::from(music::SignInFailure(music::SignInProblem::Credentials))
    }

    #[test]
    fn a_sign_in_refused_while_new_releases_are_read_is_the_sessions_not_an_artists() {
        let whole = super::answered(2, Err(refused()));
        assert!(
            matches!(whole, Err(super::Error::Unauthorized)),
            "{whole:?}"
        );
        let one = Ok(vec![Ok((Default::default(), false)), Err(refused())]);
        let one = super::answered(2, one);
        assert!(matches!(one, Err(super::Error::Unauthorized)), "{one:?}");
        let down = super::answered(2, Err(anyhow::anyhow!("down")));
        assert_eq!(down.expect("answered").len(), 2);
    }

    #[test]
    fn a_kind_a_search_failed_for_is_none_and_the_others_still_show() {
        let one = music::Track {
            id: Some("t".into()),
            ..Default::default()
        };
        let (kept, trouble) = super::kept(found(Ok(vec![one]), Err(anyhow::anyhow!("down"))))
            .expect("the tracks still show");
        assert_eq!(kept.tracks.len(), 1);
        assert!(kept.albums.is_empty() && kept.artists.is_empty());
        assert_eq!(
            trouble.as_deref(),
            Some("the album search failed: rate limited"),
            "said, so an empty kind is not taken for nothing found"
        );
        let mut whole = found(Ok(Vec::new()), Ok(Vec::new()));
        whole.albums = Ok(Vec::new());
        assert_eq!(super::kept(whole).expect("found").1, None);
        // An order of every kind has no place for one that failed: the
        // artists behind the songs then stand in.
        for albums in [Ok(Vec::new()), Err(anyhow::anyhow!("rate limited"))] {
            let whole = albums.is_ok();
            let mut found = found(Ok(Vec::new()), Ok(Vec::new()));
            (found.albums, found.mixed) = (albums, Some(music::Mixed::default()));
            let (kept, _) = super::kept(found).expect("found");
            assert_eq!(kept.mixed.is_some(), whole);
        }
    }

    #[test]
    fn a_search_fails_when_every_kind_did_or_the_session_was_refused() {
        let all = music::Found::failed(anyhow::anyhow!("offline"));
        assert!(matches!(super::kept(all), Err(super::Error::Other(why)) if why == "offline"));
        assert!(matches!(
            super::kept(found(Ok(Vec::new()), Err(refused()))),
            Err(super::Error::Unauthorized)
        ));
        let mut down = music::Found::failed(anyhow::anyhow!("timed out"));
        down.artists = Err(refused());
        assert!(
            matches!(super::kept(down), Err(super::Error::Unauthorized)),
            "refused on any kind, whatever the tracks said"
        );
    }

    #[test]
    fn a_shelf_named_by_a_translation_key_reads_as_english() {
        assert_eq!(
            super::heading("home-recently-added".into()),
            "Recently added"
        );
        assert_eq!(super::heading("nav-songs".into()), "Songs");
        assert_eq!(super::heading("Quick picks".into()), "Quick picks");
        // Every key sonora's providers title a shelf with, as of the pinned
        // revision: a new one shows on screen as the key itself until it is
        // given its English here.
        for key in [
            "home-recently-added",
            "home-newest-releases",
            "home-most-played",
            "home-quick-picks",
            "home-recently-played",
            "home-favorite-albums",
            "home-artists",
            "home-collection-albums",
            "nav-playlists",
            "nav-albums",
            "nav-artists",
            "nav-songs",
            "search-songs",
            "shelf-earlier",
        ] {
            assert_ne!(super::heading(key.into()), key, "{key} has no English");
        }
    }

    use std::collections::HashSet;
    use std::time::Duration;

    use super::*;

    #[test]
    fn unix_seconds_become_the_moment_the_column_sorts_by() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00");
        assert_eq!(iso_time(3_600), "1970-01-01T01:00:00", "on the hour");
        assert_eq!(iso_time(1_616_247_907), "2021-03-20T13:45:07");
        assert_eq!(iso_time(951_782_400), "2000-02-29T00:00:00", "a leap day");
        assert_eq!(iso_time(-1), "1969-12-31T23:59:59", "before the epoch");
        assert!(
            iso_time(1_616_247_907) < iso_time(1_616_247_908),
            "a second apart on the same day, still in order"
        );
    }

    fn a_track(id: &str) -> music::Track {
        music::Track {
            id: Some(id.into()),
            name: "So What".into(),
            playable: true,
            artists: "Miles Davis".into(),
            artist_refs: Arc::from([music::ArtistRef {
                name: "Miles Davis".into(),
                id: Some(music::ItemId::provider("ar-1")),
                ..Default::default()
            }]),
            album: "Kind of Blue".into(),
            album_id: Some(music::ItemId::provider("al-1")),
            cover: Some("https://x/c.jpg".into()),
            duration: Duration::from_secs(562),
            added_at: Some(1_616_247_907),
            popularity: 0,
            explicit: false,
            track_number: 1,
            disc_number: 1,
            ..Default::default()
        }
    }

    #[test]
    fn a_track_keeps_what_the_rows_show_and_the_keys_open() {
        let t = track(a_track("tr-9"));
        assert_eq!(t.id, TrackId::from("tr-9"));
        assert_eq!(
            t.artists,
            [Credit {
                id: "ar-1".into(),
                name: "Miles Davis".into()
            }],
            "a opens the artist"
        );
        assert_eq!(t.album_id.as_deref(), Some("al-1"), "c opens the album");
        assert_eq!(t.added.as_deref(), Some("2021-03-20T13:45:07"));
        assert_eq!(t.isrc, None);
        assert_eq!(t.plays, None);

        let coded = track(music::Track {
            meta: music::TrackMeta {
                isrc: Some("USCO15900003".into()),
                playcount: Some(42),
                ..Default::default()
            }
            .into(),
            ..a_track("tr-9")
        });
        assert_eq!(
            coded.isrc.as_deref(),
            Some("USCO15900003"),
            "for a scrobbler"
        );
        assert_eq!(coded.plays, Some(42), "for the plays column");
    }

    #[test]
    fn a_song_whose_id_a_server_writes_as_a_file_or_a_station_is_kept_without_one() {
        let kept = |id| {
            let song = music::Track {
                id: Some(id),
                ..a_track("")
            };
            track(song).id.0
        };
        for id in ["local:/etc/passwd", "station:http://192.168.1.1/"] {
            assert_eq!(kept(music::TrackId::Provider(id.into())), "");
            // The folder of files and the app's own stations keep theirs.
            assert_eq!(kept(id.into()), id);
        }
    }

    #[test]
    fn a_track_keeps_its_place_on_its_album_where_the_service_says() {
        for (number, disc) in [(1, 2), (2, 1)] {
            let placed = track(music::Track {
                track_number: number,
                disc_number: disc,
                ..a_track("tr-9")
            });
            assert_eq!(
                (placed.track_number, placed.disc_number),
                (Some(number), Some(disc))
            );
        }
        let unplaced = track(music::Track {
            track_number: 0,
            disc_number: 0,
            ..a_track("tr-9")
        });
        assert_eq!(
            (unplaced.track_number, unplaced.disc_number),
            (None, None),
            "nought is a number the service does not know"
        );
    }

    /// The songs of each kind of list, by the list they are read from, on a
    /// service whose covers anyone can fetch or on a server of the
    /// listener's own.
    async fn songs_of_every_list(public: bool) -> Result<Vec<(&'static str, Vec<Track>)>> {
        use crate::catalogue::{sample::Sample, Shelf};
        let open = |shelf: Shelf| {
            let provider = match public {
                true => Sample::streaming(),
                false => Sample::default(),
            };
            let signed_in = Sample::shelved(Arc::new(shelf));
            let mut session = Session::open(Arc::new(provider), signed_in);
            session.extras = Arc::new(Radio);
            session
        };
        let two = || songs(&["tr-1", "tr-2"]);
        let row = GenreSection {
            title: "Songs".into(),
            items: two().into_iter().map(GenreItem::Track).collect(),
            more: None,
        };
        let held = [
            "al-1",
            "ar-1",
            "pl-1",
            "mix:1",
            "radio of tr-1",
            "station st-1",
        ];
        let whole = open(Shelf {
            all_tracks: Some(two()),
            tracks: held.map(|id| (id.to_owned(), two())).into(),
            own_stations: true,
            picks: Some(music::GenreDetail {
                sections: vec![row],
                ..Default::default()
            }),
            ..Default::default()
        });
        let starred = open(Shelf {
            saved_tracks: Some(two()),
            ..Default::default()
        });
        let on_cards = |page: Home| {
            let cards = page.rows.into_iter().flat_map(|row| row.cards);
            let songs = cards.filter_map(|card| match card.target {
                Some(Target::Track(song)) => Some(*song),
                _ => None,
            });
            songs.collect::<Vec<_>>()
        };
        let id = TrackId::from("tr-1");
        let mut so_far = Vec::new();
        let search = whole.search("so what", |found| so_far = found.tracks);
        let found = search.await?.0.tracks;
        let page = whole.song(&id).await?;
        Ok(vec![
            ("every track", whole.favourite_tracks().await?.0),
            ("the stars", starred.favourite_tracks().await?.0),
            ("a search under way", so_far),
            ("a search", found),
            ("the home page", on_cards(home_of(&whole).await?)),
            ("a page of rows", on_cards(whole.editors_picks().await?)),
            ("an album", whole.album_tracks("al-1").await?),
            (
                "an album's page",
                whole.album_page("al-1", "").await?.top_tracks,
            ),
            ("an artist's songs", whole.artist_tracks("ar-1").await?),
            (
                "an artist's page",
                whole.artist_page("ar-1").await?.top_tracks,
            ),
            ("a playlist", whole.playlist_tracks("pl-1").await?),
            ("a radio", whole.track_radio(&id, false).await?),
            (
                "a radio kept as a playlist",
                whole.radio(&id, false).await?.0,
            ),
            ("a station", whole.station("st-1", false).await?),
            ("a song", vec![whole.track(&id).await?]),
            ("a song's page", vec![page.track]),
            (
                "the album on it",
                page.place.map_or(Vec::new(), |p| p.tracks),
            ),
        ])
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_says_from_the_list_it_is_read_in_whether_others_may_fetch_its_cover() {
        // A server's cover address signs in to it, and what a song came from
        // is not known later: it may play on once another service is signed
        // in to.
        for public in [false, true] {
            let mut wrong = songs_of_every_list(public).await.expect("every list");
            wrong.retain(|(_, songs)| {
                songs.is_empty() || songs.iter().any(|song| song.private_art == public)
            });
            let wrong: Vec<_> = wrong.into_iter().map(|(list, _)| list).collect();
            assert!(wrong.is_empty(), "public: {public}, wrong in {wrong:?}");
        }
    }

    #[test]
    fn a_song_nothing_was_said_of_keeps_its_cover_from_others() {
        assert!(track(a_track("tr-1")).private_art);
    }

    #[test]
    fn a_song_another_member_of_a_session_shared_goes_on_with_its_cover() {
        let song = session_track(a_track("tr-1"));
        let shared = shared_track(&song);
        assert_eq!(shared.cover.as_deref(), Some("https://x/c.jpg"));
    }

    #[test]
    fn a_track_opens_each_credited_artist_that_has_a_page_and_names_every_one() {
        let mut found = a_track("tr-9");
        found.artist_refs = found
            .artist_refs
            .iter()
            .cloned()
            .chain([
                music::ArtistRef {
                    name: "John Coltrane".into(),
                    id: Some(music::ItemId::provider("ar-2")),
                    ..Default::default()
                },
                music::ArtistRef {
                    name: "A Session Player".into(),
                    id: None,
                    ..Default::default()
                },
                // A video channel on YouTube: an id, and no artist page.
                music::ArtistRef {
                    name: "Fan Uploads".into(),
                    id: Some(music::ItemId::provider("UC-1")),
                    channel: true,
                },
                music::ArtistRef::default(),
            ])
            .collect();
        let found = track(found);
        let names: Vec<&str> = found.artists.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Miles Davis", "John Coltrane"]);
        assert_eq!(
            found.credited,
            [
                "Miles Davis",
                "John Coltrane",
                "A Session Player",
                "Fan Uploads"
            ],
            "a scrobbler lists every one that has a name"
        );
    }

    #[test]
    fn the_marks_of_ai_music_read_a_track_as_the_service_listed_it() {
        let mut listed = a_track("tr-9");
        listed.release_date = music::ReleaseDate::parse("2024-03-01");
        listed.meta.edit(|meta| meta.ai = true);
        listed.artist_refs = Arc::from([
            music::ArtistRef {
                name: "Miles Davis".into(),
                id: Some(music::ItemId::provider("ar-1")),
                ..Default::default()
            },
            music::ArtistRef {
                name: "A Session Player".into(),
                id: None,
                ..Default::default()
            },
            music::ArtistRef {
                name: "Fan Uploads".into(),
                id: Some(music::ItemId::provider("UC-1")),
                channel: true,
            },
        ]);
        let read = asked(&track(listed.clone()));
        assert_eq!((&read.id, &read.album_id), (&listed.id, &listed.album_id));
        assert_eq!(
            read.release_date.map(music::ReleaseDate::year),
            Some(2024),
            "Apple Music's list counts songs from 2023 on"
        );
        assert!(read.meta.ai, "TIDAL's own mark");
        let ids: HashSet<String> = read
            .artist_refs
            .iter()
            .filter_map(|r| Some(r.id.as_ref()?.to_string()))
            .collect();
        let both = ["ar-1".to_owned(), "UC-1".to_owned()];
        assert_eq!(ids, HashSet::from(both), "artists and channels, by id");
        let names: HashSet<&str> = read.artist_refs.iter().map(|r| &*r.name).collect();
        for name in ["Miles Davis", "A Session Player", "Fan Uploads"] {
            assert!(names.contains(name), "AiSList names {name} by handle");
        }
        let plain = asked(&track(a_track("tr-1")));
        assert_eq!((plain.release_date, plain.meta.ai), (None, false));
    }

    #[tokio::test]
    async fn the_service_is_asked_which_of_its_songs_are_made_by_ai_and_a_file_is_not() {
        let shelf = Arc::new(super::super::Shelf {
            marked: Some(vec!["tr-2".into()]),
            ..Default::default()
        });
        let session = super::Session::sample_with(Arc::clone(&shelf));
        assert!(session.marks_ai());
        let tracks = ["tr-1", "tr-2", "local:/music/a.flac"].map(|id| track(a_track(id)));
        let marked = session.made_by_ai(&tracks).await.expect("an answer");
        assert_eq!(marked, [super::TrackId("tr-2".into())]);
        assert_eq!(*shelf.listed.lock().unwrap(), ["marks of tr-1, tr-2"]);
        let unmarked = super::Session::sample_with(Arc::new(super::super::Shelf::default()));
        assert!(!unmarked.marks_ai(), "a server of one's own marks nothing");
    }

    fn songs(ids: &[&str]) -> Vec<music::Track> {
        let song = |id: &&str| music::Track {
            name: format!("Song {id}"),
            ..a_track(id)
        };
        ids.iter().map(song).collect()
    }

    fn ids(tracks: Vec<Track>) -> Vec<String> {
        tracks.into_iter().map(|t| t.id.0).collect()
    }

    #[tokio::test]
    async fn a_radio_leaves_out_the_songs_the_service_will_not_stream() {
        let pulled = music::Track {
            playable: false,
            ..a_track("pulled")
        };
        let shelf = Arc::new(super::super::Shelf {
            tracks: [("radio of p".to_owned(), vec![pulled, a_track("a")])].into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let p = TrackId("p".into());
        let radio = session.track_radio(&p, false).await.expect("the radio");
        assert_eq!(ids(radio), ["a"]);
    }

    #[tokio::test]
    async fn smart_shuffle_s_songs_are_drawn_from_the_radio_of_the_list_s_own() {
        use logic::smart::{Mixed, Source};
        let pulled = music::Track {
            playable: false,
            ..a_track("pulled")
        };
        let found = vec![pulled, a_track("a"), a_track("m")];
        let shelf = Arc::new(super::super::Shelf {
            tracks: [("radio of p".to_owned(), found)].into(),
            marked: Some(vec!["m".into()]),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        assert!(session.recommends());
        let mixed = Mixed::Songs(vec!["p".into()]);
        let drawn = |skip_ai| session.recommendations(&mixed, Source::Provider, skip_ai);
        // Not the one that cannot play, nor with them the one made by AI.
        let (found, _) = drawn(false).await.expect("the songs");
        assert_eq!(ids(found), ["a", "m"]);
        let (found, _) = drawn(true).await.expect("the songs");
        assert_eq!(ids(found), ["a"]);
        // A playlist with no songs to seed a radio brings an error.
        let nothing = Mixed::Playlist("none".into());
        let drawn = session.recommendations(&nothing, Source::Provider, false);
        assert!(drawn.await.is_err());
    }

    #[tokio::test]
    async fn the_songs_like_one_are_the_first_fifteen_of_its_station_without_itself() {
        let names: Vec<String> = (1..=20).map(|n| format!("s{n}")).collect();
        let mut station = vec![a_track("p")];
        station.extend(songs(&names.iter().map(String::as_str).collect::<Vec<_>>()));
        station[2].playable = false;
        let release = |id: &str| music::Track {
            name: "Itself".into(),
            artists: "Someone".into(),
            duration: Duration::from_secs(200),
            ..a_track(id)
        };
        // Its single leads the station, as some services' do.
        station[0] = release("p");
        station.insert(0, release("single"));
        let shelf = Arc::new(super::super::Shelf {
            tracks: [("radio of p".to_owned(), station)].into(),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let seed = |id: &str| Track {
            id: TrackId(id.into()),
            ..Track::sample("Itself", "Someone", Duration::from_secs(200))
        };
        let like = session.songs_like(&seed("p"), false).await;
        let like = ids(like.expect("its station"));
        assert_eq!(like.len(), 15);
        assert_eq!(
            like[..3],
            ["s1", "s3", "s4"],
            "not itself, nor what will not play"
        );
        assert_eq!(like[14], "s16");
        // A song no station is built on has none.
        assert!(session.songs_like(&seed("q"), false).await.is_err());
        // The station itself has the song once.
        let radio = session.track_radio(&TrackId("p".into()), false).await;
        assert_eq!(ids(radio.expect("its station"))[..2], ["single", "s1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_radio_leaves_out_the_songs_made_by_ai_reading_on_past_stretches_of_nothing_else() {
        let stretches = [
            ("radio of s", &["m1", "m2"][..]),
            ("radio of s 2", &["m3"]),
            ("radio of s 3", &["a", "m1"]),
            ("radio of s 4", &["d"]),
            ("radio of t", &["m1"]),
            ("radio of t 2", &["m2"]),
            ("radio of t 3", &["m3"]),
            ("radio of t 4", &["m4"]),
            ("radio of t 5", &["b"]),
            ("radio of u", &["stalled", "m1"]),
        ];
        let shelf = Arc::new(super::super::Shelf {
            tracks: stretches
                .map(|(name, on)| (name.to_owned(), songs(on)))
                .into(),
            marked: Some(["m1", "m2", "m3", "m4"].map(String::from).to_vec()),
            ..Default::default()
        });
        let session = super::Session::sample_with(Arc::clone(&shelf));
        let heard = || std::mem::take(&mut *shelf.listed.lock().unwrap());
        let s = TrackId("s".into());
        let radio = session.track_radio(&s, true).await.expect("the radio");
        assert_eq!(ids(radio), ["a"]);
        let asked = [
            "marks of m1, m2",
            "radio of s 2",
            "marks of m3",
            "radio of s 3",
        ];
        assert_eq!(
            heard(),
            [&["radio of s"][..], &asked, &["marks of a, m1"]].concat()
        );
        let radio = session.track_radio(&s, false).await.expect("the radio");
        assert_eq!(
            ids(radio),
            ["m1", "m2"],
            "AI music allowed, nothing is asked"
        );
        assert_eq!(heard(), ["radio of s"]);

        let t = TrackId("t".into());
        assert!(session
            .track_radio(&t, true)
            .await
            .expect("the radio")
            .is_empty());
        assert_eq!(
            heard().len(),
            8,
            "three stretches more at most, each asked about"
        );
        let u = TrackId("u".into());
        let radio = session.track_radio(&u, true).await.expect("the radio");
        assert_eq!(
            ids(radio),
            ["stalled", "m1"],
            "a service that does not say stops nothing"
        );

        let (tracks, named) = session.radio(&s, true).await.expect("R's radio");
        assert_eq!((ids(tracks), named), (vec!["a".to_owned()], None));
    }

    #[tokio::test]
    async fn a_radio_kept_as_a_playlist_leaves_out_its_songs_made_by_ai() {
        let shelf = Arc::new(super::super::Shelf {
            tracks: [("mix:1".to_owned(), songs(&["m1", "a"]))].into(),
            marked: Some(vec!["m1".into()]),
            ..Default::default()
        });
        let mut session = super::Session::sample_with(shelf);
        Arc::get_mut(&mut session).expect("alone").extras = Arc::new(Radio);
        let s = TrackId("s".into());
        let (tracks, named) = session.radio(&s, true).await.expect("the radio");
        let named = named.as_deref();
        assert_eq!((ids(tracks), named), (vec!["a".to_owned()], Some("mix:1")));
        let (tracks, _) = session.radio(&s, false).await.expect("the radio");
        assert_eq!(ids(tracks), ["m1", "a"]);
    }

    #[tokio::test]
    async fn a_radio_whose_playlist_cannot_be_listed_is_the_plain_station() {
        let shelf = Arc::new(super::super::Shelf {
            tracks: [("radio of s".to_owned(), songs(&["a"]))].into(),
            ..Default::default()
        });
        let mut session = super::Session::sample_with(Arc::clone(&shelf));
        Arc::get_mut(&mut session).expect("alone").extras = Arc::new(Radio);
        let radio = session.radio(&TrackId("s".into()), false).await;
        let (tracks, named) = radio.expect("the station");
        assert_eq!((ids(tracks), named), (vec!["a".to_owned()], None));
        let read = shelf.read.lock().unwrap().clone();
        assert_eq!(read, ["playlist mix:1"], "the playlist was asked for");
    }

    #[tokio::test]
    async fn a_radio_whose_playlist_is_all_made_by_ai_is_the_plain_station() {
        let shelf = Arc::new(super::super::Shelf {
            tracks: [
                ("mix:1".to_owned(), songs(&["m1"])),
                ("radio of s".to_owned(), songs(&["a"])),
            ]
            .into(),
            marked: Some(vec!["m1".into()]),
            ..Default::default()
        });
        let mut session = super::Session::sample_with(shelf);
        Arc::get_mut(&mut session).expect("alone").extras = Arc::new(Radio);
        let radio = session.radio(&TrackId("s".into()), true).await;
        let (tracks, named) = radio.expect("the station");
        assert_eq!((ids(tracks), named), (vec!["a".to_owned()], None));
    }

    #[tokio::test]
    async fn a_collection_s_radio_leaves_out_its_songs_made_by_ai() {
        let shelf = Arc::new(super::super::Shelf {
            tracks: [
                ("pl".to_owned(), songs(&["m1"])),
                ("radio of m1".to_owned(), songs(&["m2", "a"])),
                ("pl 2".to_owned(), songs(&["x"])),
                ("radio of x".to_owned(), songs(&["m2", "b"])),
            ]
            .into(),
            marked: Some(vec!["m1".into(), "m2".into()]),
            ..Default::default()
        });
        let session = super::Session::sample_with(shelf);
        let radio = |id, skip_ai| session.collection_radio(music::RadioSeed::Playlist, id, skip_ai);
        // The one song it opens with is made by AI: the blend after it plays.
        assert_eq!(ids(radio("pl", true).await.expect("the radio")), ["a"]);
        assert_eq!(
            ids(radio("pl", false).await.expect("the radio")),
            ["m1", "m2", "a"]
        );
        // The stretch that tops a short one up is sifted too.
        assert_eq!(
            ids(radio("pl 2", true).await.expect("the radio")),
            ["x", "b"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_service_that_has_not_answered_in_thirty_seconds_fails_the_ask() {
        let session = super::Session::sample_with(Arc::new(super::super::Shelf {
            marked: Some(Vec::new()),
            ..Default::default()
        }));
        let started = tokio::time::Instant::now();
        let stalled = session.made_by_ai(&[track(a_track("stalled"))]).await;
        assert!(stalled.is_err(), "the music plays unsifted");
        assert_eq!(started.elapsed(), Duration::from_secs(30));
    }

    #[test]
    fn shelf_items_become_cards_that_open_something() {
        // The whole track, as a list row has it: what plays from the card
        // is named, timed and scrobbled as it is from the album.
        let mut found = a_track("tr-9");
        found.meta = music::TrackMeta {
            isrc: Some("USSM15900113".into()),
            ..Default::default()
        }
        .into();
        let t = card(GenreItem::Track(found.clone()));
        let whole = Track {
            added: None,
            ..track(found)
        };
        assert_eq!(t.target, Some(Target::Track(Box::new(whole))));
        assert_eq!((&*t.title, &*t.subtitle), ("So What", "Miles Davis"));
        let mut nameless = a_track("");
        nameless.id = None;
        assert_eq!(card(GenreItem::Track(nameless)).target, None, "a label");

        let g = card(GenreItem::Genre(music::Genre {
            id: music::ItemId::provider("rock"),
            name: "Rock".into(),
            cover: None,
        }));
        assert_eq!(g.target, Some(Target::Page("rock".into())));
    }

    #[test]
    fn a_playlist_on_disk_has_no_visibility_and_one_on_a_service_keeps_its_own() {
        let listed = |id: &str, public: bool| {
            playlist(music::Playlist {
                // Read back from text, which tells the music folder's apart.
                id: music::ItemId::read(id),
                name: "Mine".into(),
                owner: "Me".into(),
                owner_id: String::new(),
                owned: true,
                collaborative: false,
                blend: false,
                public,
                cover: None,
                cover_origin: music::CoverOrigin::Unknown,
                track_count: 1,
                modified_at: None,
                read_only: false,
                smart: false,
                revision: None,
            })
            .public
        };
        assert_eq!(listed("pl-1", false), Some(false));
        assert_eq!(listed("pl-1", true), Some(true));
        let on_disk = format!("{}mix.m3u", music::LOCAL_PLAYLIST_PREFIX);
        assert_eq!(listed(&on_disk, false), None);
    }

    #[test]
    fn a_playlist_keeps_whose_picture_its_service_says_its_cover_is() {
        use music::CoverOrigin::{Own, Provider, Unknown};
        for said in [Unknown, Provider, Own { fallback: None }] {
            let listed = playlist(music::Playlist {
                id: music::ItemId::provider("pl-1"),
                cover_origin: said.clone(),
                ..music::Playlist::default()
            });
            assert_eq!(listed.cover_origin, said);
        }
    }

    #[test]
    fn a_playlist_takes_tracks_when_it_is_yours_or_shared_and_the_service_does_not_fill_it() {
        let takes = |owned, collaborative, read_only| {
            playlist(music::Playlist {
                id: music::ItemId::provider("pl-1"),
                owned,
                collaborative,
                read_only,
                ..music::Playlist::default()
            })
            .takes_tracks
        };
        assert!(takes(true, false, false), "your own");
        assert!(takes(false, true, false), "one shared with you");
        assert!(!takes(true, false, true), "a smart playlist, yours or not");
        assert!(!takes(false, false, false), "one you follow");
        // Which the filter on Playlists goes by, one it fills or not.
        for smart in [true, false] {
            let listed = playlist(music::Playlist {
                smart,
                ..music::Playlist::default()
            });
            assert_eq!(listed.smart, smart);
        }
    }

    #[test]
    fn an_artist_card_is_round_and_a_playlist_card_counts_its_tracks() {
        let a = card(GenreItem::Artist(music::SavedArtist {
            id: music::ItemId::provider("ar-1"),
            name: "Daft Punk".into(),
            cover: None,
            added_at: None,
        }));
        assert!(a.round, "an artist is a portrait");
        assert_eq!(a.target, Some(Target::Artist("ar-1".into())));

        let playlist = |track_count| {
            card(GenreItem::Playlist(music::Playlist {
                id: music::ItemId::provider("pl-1"),
                name: "Mix".into(),
                owner: "TIDAL".into(),
                owner_id: String::new(),
                owned: false,
                collaborative: false,
                blend: false,
                public: true,
                cover: None,
                cover_origin: music::CoverOrigin::Unknown,
                track_count,
                modified_at: None,
                read_only: false,
                smart: false,
                revision: None,
            }))
        };
        let p = playlist(12);
        assert_eq!(p.detail, "12 tracks");
        assert_eq!(p.subtitle, "TIDAL");
        assert_eq!(p.target, Some(Target::Playlist("pl-1".into())));
        assert_eq!(playlist(0).detail, "", "no count is no line, as a mix has");
    }

    #[test]
    fn an_album_and_its_card_open_each_credited_artist_that_has_a_page() {
        let listed = music::Album {
            id: music::ItemId::provider("al-1"),
            name: "Kind of Blue".into(),
            artists: "Miles Davis, A Session Player, Fan Uploads".into(),
            artist_refs: vec![
                music::ArtistRef {
                    name: "Miles Davis".into(),
                    id: Some(music::ItemId::provider("ar-1")),
                    ..Default::default()
                },
                music::ArtistRef {
                    name: "A Session Player".into(),
                    id: None,
                    ..Default::default()
                },
                music::ArtistRef {
                    name: "Fan Uploads".into(),
                    id: Some(music::ItemId::provider("UC-1")),
                    channel: true,
                },
            ],
            ..Default::default()
        };
        let davis = [Credit {
            id: music::ItemId::provider("ar-1").to_string(),
            name: "Miles Davis".into(),
        }];
        assert_eq!(album(listed.clone()).artists, davis);
        assert_eq!(
            card(GenreItem::Album(listed)).artists,
            davis,
            "and so does its card on a page of rows"
        );
    }

    #[test]
    fn a_song_the_service_lists_and_will_not_stream_is_marked_unavailable() {
        let listed = |playable| music::Track {
            id: Some("1".into()),
            playable,
            ..Default::default()
        };
        assert!(track(listed(false)).unavailable);
        assert!(
            !track(listed(true)).unavailable,
            "and one it streams is not"
        );
    }

    #[test]
    fn an_album_card_without_a_year_says_what_kind_of_release_it_is() {
        // YouTube's home shelves carry "Single • Artist", never a year.
        let album = |year, release_type| {
            card(GenreItem::Album(music::Album {
                id: music::ItemId::provider("al-1"),
                name: "Le Plus Beau".into(),
                artists: "TeddyBear".into(),
                artist_refs: Vec::new(),
                cover: None,
                cover_large: None,
                release_type,
                year,
                track_count: 0,
                release_date: None,
                label: String::new(),
                copyrights: Vec::new(),
                added_at: None,
                explicit: false,
            }))
        };
        assert_eq!(album(0, ReleaseType::Single).detail, "Single");
        assert_eq!(album(0, ReleaseType::Ep).detail, "EP");
        assert_eq!(
            album(2013, ReleaseType::Single).detail,
            "2013",
            "a year wins"
        );
    }

    /// An album card's three lines on a page: title, artists and the line
    /// under them.
    fn lines(home: &Home) -> Vec<(String, Vec<[String; 3]>)> {
        let card =
            |c: &crate::domain::Card| [c.title.clone(), c.subtitle.clone(), c.detail.clone()];
        (home.rows.iter())
            .map(|row| (row.heading.clone(), row.cards.iter().map(card).collect()))
            .collect()
    }

    fn record(name: &str) -> GenreItem {
        GenreItem::Album(music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            artists: "Someone".into(),
            year: 2026,
            ..Default::default()
        })
    }

    fn shelf(title: &str, items: Vec<GenreItem>) -> GenreSection {
        GenreSection {
            title: title.into(),
            items,
            more: None,
        }
    }

    #[tokio::test]
    async fn the_editors_picks_lead_with_what_they_feature_each_saying_how_it_is_filed() {
        let picks = |featured| music::GenreDetail {
            name: String::new(),
            featured,
            sections: vec![
                shelf("New music", vec![record("Fresh")]),
                shelf("Empty", vec![]),
            ],
        };
        let lead = music::Featured {
            badge: "New album".into(),
            item: record("Lead"),
        };
        let session = |picks| {
            super::Session::sample_with(std::sync::Arc::new(super::super::Shelf {
                picks: Some(picks),
                ..Default::default()
            }))
        };
        let unfiled = music::Featured {
            badge: String::new(),
            item: record("Second"),
        };
        let led = session(picks(vec![lead, unfiled]));
        assert!(led.offers_picks());
        let line = |a: &str, b: &str, c: &str| [a.to_owned(), b.to_owned(), c.to_owned()];
        assert_eq!(
            lines(&led.editors_picks().await.unwrap()),
            [
                (
                    "Featured".into(),
                    vec![
                        line("Lead", "Someone", "New album"),
                        line("Second", "Someone", "2026")
                    ]
                ),
                ("New music".into(), vec![line("Fresh", "Someone", "2026")]),
            ]
        );
        // A page that leads with nothing starts with its shelves, which
        // keep their own lines.
        let unled = session(picks(Vec::new()));
        assert_eq!(
            lines(&unled.editors_picks().await.unwrap()),
            [("New music".into(), vec![line("Fresh", "Someone", "2026")])]
        );
        // A service without them says so.
        assert!(!super::Session::sample().offers_picks());
        let none = super::Session::sample().editors_picks().await;
        assert_eq!(
            none.err().map(|e| e.to_string()).as_deref(),
            Some(super::NO_PICKS)
        );
    }

    #[tokio::test]
    async fn a_home_shelf_opens_in_full_named_as_the_service_names_it() {
        let page = music::GenreDetail {
            name: "Made for you".into(),
            featured: Vec::new(),
            sections: vec![shelf("shelf-earlier", vec![record("Old")])],
        };
        let shelves = std::collections::HashMap::from([("s1".to_owned(), page)]);
        let session = super::Session::sample_with(std::sync::Arc::new(super::super::Shelf {
            shelves: Some(shelves),
            ..Default::default()
        }));
        let (name, page) = session.shelf_page("s1").await.unwrap();
        assert_eq!(name, "Made for you");
        let line = ["Old".to_owned(), "Someone".to_owned(), "2026".to_owned()];
        assert_eq!(lines(&page), [("Earlier".into(), vec![line])]);
        // One the service no longer knows fails as it says.
        let gone = session
            .shelf_page("gone")
            .await
            .err()
            .map(|e| e.to_string());
        assert_eq!(
            gone.as_deref(),
            Some("the service has no page for this shelf")
        );
        // A service that shows none in full says so.
        let none = super::Session::sample().shelf_page("s1").await;
        assert_eq!(
            none.err().map(|e| e.to_string()).as_deref(),
            Some(super::NO_SHELF_PAGES)
        );
    }

    #[test]
    fn a_shelf_keeps_the_page_it_opens() {
        use crate::browse::More;
        use music::SectionLink;
        let linked = |title: &str, more| GenreSection {
            more,
            ..shelf(title, vec![record("Any")])
        };
        let home = rows(vec![
            linked("Out now", Some(SectionLink::Releases)),
            linked("Picked", Some(SectionLink::Picks)),
            linked("Made for you", Some(SectionLink::Shelf("s1".into()))),
            linked("Mixes", None),
        ]);
        let read: Vec<(&str, Option<More>)> = (home.rows.iter())
            .map(|row| (row.heading.as_str(), row.more.clone()))
            .collect();
        assert_eq!(
            read,
            [
                ("Out now", Some(More::Releases)),
                ("Picked", Some(More::Picks)),
                ("Made for you", Some(More::Shelf("s1".into()))),
                ("Mixes", None),
            ]
        );
        // Sonora's key is the service's account of what was played on
        // every device; a shelf a service only calls so is not known to be.
        let played = rows(vec![
            shelf("home-recently-played", vec![record("Any")]),
            shelf("Recently played", vec![record("Any")]),
        ]);
        let own: Vec<(&str, bool)> = (played.rows.iter())
            .map(|row| (row.heading.as_str(), row.own_played))
            .collect();
        assert_eq!(own, [("Recently played", true), ("Recently played", false)]);
    }

    #[test]
    fn a_shelf_of_links_is_drawn_as_links_and_an_empty_one_is_dropped() {
        let home = rows(vec![
            GenreSection {
                title: "Genres".into(),
                items: vec![GenreItem::Genre(music::Genre {
                    id: music::ItemId::provider("rock"),
                    name: "Rock".into(),
                    cover: None,
                })],
                more: None,
            },
            GenreSection {
                title: "Nothing".into(),
                items: Vec::new(),
                more: None,
            },
        ]);
        assert_eq!(home.rows.len(), 1);
        assert_eq!(home.rows[0].kind, RowKind::Links);
    }

    #[test]
    fn an_artists_biography_is_kept_as_its_paragraphs_a_blank_line_apart() {
        let read = |written: &str| {
            let artist = music::Artist {
                biography: Some(written.into()),
                ..Default::default()
            };
            let bio = page("ar-1", artist).bio;
            bio.map(|prose| prose.text().to_owned())
        };
        // With no blank line every line is a paragraph, as in Sonora.
        assert_eq!(read("One.\r\nTwo.\n").as_deref(), Some("One.\n\nTwo."));
        // With some, they divide it and the breaks between them stay.
        let listed = read("One.\n \n\nBooking:\nme@example.com");
        assert_eq!(listed.as_deref(), Some("One.\n\nBooking:\nme@example.com"));
        assert_eq!(read(" \n"), None, "no words, no biography");
    }

    #[test]
    fn an_artists_biography_loses_its_markup_and_keeps_what_was_set_in_italics() {
        let read = |written: &str| {
            let artist = music::Artist {
                biography: Some(written.into()),
                ..Default::default()
            };
            page("ar-1", artist).bio.expect("a biography")
        };
        let slanted = |prose: &crate::library::Prose| -> Vec<String> {
            let stretches = prose.slanted().iter();
            stretches
                .map(|s| prose.text()[s.clone()].to_owned())
                .collect()
        };
        // Apple marks a title so, in either case.
        let apple = read("Their debut <i>Homework</i> came out.\n\nThen <I>Discovery</I>.");
        let plain = "Their debut Homework came out.\n\nThen Discovery.";
        assert_eq!(apple.text(), plain);
        assert_eq!(slanted(&apple), ["Homework", "Discovery"]);
        // The link Last.fm ends a summary with, as a Subsonic server hands
        // it over.
        let link = "<a href=\"https://www.last.fm/music/Daft+Punk\">Read more on Last.fm</a>";
        let lastfm = read(&format!("A duo from Paris. {link}"));
        assert_eq!(lastfm.text(), "A duo from Paris. Read more on Last.fm");
        assert_eq!(slanted(&lastfm), [""; 0]);
        // What Navidrome's demo server says of Front 242: a title, no tag.
        let title = "1991's Tyranny >For You< saw Front 242 move towards a complex sound";
        assert_eq!(read(title).text(), title);
        assert_eq!(read("I <3 this > that").text(), "I <3 this > that");
        // A line that held a tag alone is a blank one, and a mark without
        // its partner slants nothing.
        let odd = read("One <i>two.\n<br>\nThree</i> four.\nFive.");
        assert_eq!(odd.text(), "One two.\n\nThree four.\nFive.");
        assert_eq!(slanted(&odd), ["two.\n\nThree"]);
        for lone in ["A <i>lone mark.", "A lone</i> mark.", "A <i></i>lone mark."] {
            let read = read(lone);
            assert_eq!((read.text(), slanted(&read).len()), ("A lone mark.", 0));
        }
        assert_eq!(slanted(&read("One <i>two</i> three</i>.")), ["two"]);
        // What people write between angle brackets is no tag.
        for written in [
            "i miss u </3\n\nmore here -> insta: @x",
            "Booking: <me@example.com>",
            "Site: <https://example.com>",
        ] {
            assert_eq!(read(written).text(), written);
        }
        // A tag that breaks a line breaks it here too.
        for tag in ["br", "br/", "BR /", "p", "/p", "div", "/div", "li", "/li"] {
            let broken = read(&format!("Formed in 1993.<{tag}>Split in 2021."));
            assert_eq!(broken.text(), "Formed in 1993.\n\nSplit in 2021.", "{tag}");
        }
        // A line of italics around nothing is a blank one, wherever it is.
        assert_eq!(
            read("One.\n<i>\nTwo</i> three.").text(),
            "One.\n\nTwo three."
        );
        assert_eq!(read("All of it.\n<i></i>").text(), "All of it.");
        for edged in ["One.\nTwo.\n<i></i>", "<i></i>\nOne.\nTwo."] {
            assert_eq!(read(edged).text(), "One.\n\nTwo.", "{edged:?}");
        }
        let empty = music::Artist {
            biography: Some("<i> </i>".into()),
            ..Default::default()
        };
        assert_eq!(page("ar-1", empty).bio, None, "no words, no biography");
        // A tag taken out brings no other one about, and a `<` that opens
        // none hides no tag after it.
        assert_eq!(read("5 <<br>b and c > d").text(), "5 <\n\nb and c > d");
        assert_eq!(slanted(&read("<<b>i>x</i>")).len(), 0);
        assert_eq!(read("a < b > c").text(), "a < b > c");
        let after = read("x <b and <i>c</i>");
        assert_eq!(
            (after.text(), slanted(&after)),
            ("x <b and c", vec!["c".to_owned()])
        );
        // The marks italics are kept as while the text is divided are no
        // letters of it.
        let marks = read("A\u{e000}B\u{e001} c");
        assert_eq!((marks.text(), slanted(&marks).len()), ("AB c", 0));
    }

    #[test]
    fn eps_and_singles_go_under_the_albums() {
        let release = |name: &str, release_type| music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            artists: String::new(),
            artist_refs: Vec::new(),
            cover: None,
            cover_large: None,
            release_type,
            year: 1959,
            track_count: 5,
            release_date: None,
            label: String::new(),
            copyrights: Vec::new(),
            added_at: None,
            explicit: false,
        };
        let p = page(
            "ar-1",
            music::Artist {
                name: "Miles".into(),
                cover_large: None,
                banner: None,
                biography: None,
                monthly_listeners: Some(7),
                followers: Some(9),
                top_tracks: (0..30).map(|i| a_track(&format!("t{i}"))).collect(),
                albums: vec![
                    release("Kind of Blue", ReleaseType::Album),
                    release("Blue Haze", ReleaseType::Ep),
                ],
                upcoming_release: None,
            },
        );
        assert_eq!(p.id, "ar-1");
        assert_eq!(
            p.fans,
            Some(9),
            "the followers, where the service counts them"
        );
        let listened = music::Artist {
            monthly_listeners: Some(7),
            ..Default::default()
        };
        assert_eq!(page("ar-1", listened).fans, Some(7), "the listeners, else");
        assert_eq!(p.albums.len(), 1);
        assert_eq!(p.singles[0].title, "Blue Haze");
        assert_eq!(p.albums[0].year.as_deref(), Some("1959"));
        assert_eq!(
            p.top_tracks.len(),
            TOP_TRACKS,
            "a handful, as the web shows"
        );
    }

    #[tokio::test]
    async fn an_artists_page_lists_what_the_service_fills_in_after_its_overview() {
        use music::ReleaseType::{Album, Ep, Single};
        let record = |name: &str, release_type| music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            release_type,
            ..Default::default()
        };
        let filled_in = music::ArtistCatalogue {
            albums: vec![
                record("So What", Single),
                record("Kind of Blue", Album),
                record("Milestones", Album),
                record("Blue Haze", Ep),
            ],
            top_tracks: (0..=TOP_TRACKS)
                .map(|n| a_track(&format!("ranked {n}")))
                .collect(),
            appears_on: vec![record("Somethin' Else", Album)],
            playlists: vec![music::Playlist {
                id: music::ItemId::provider("pl-1"),
                name: "Tour warm-up".into(),
                ..Default::default()
            }],
        };
        let artists = ["filled", "whole", "down"];
        let session = Session::sample_with(Arc::new(crate::catalogue::Shelf {
            tracks: artists.map(|id| (id.into(), vec![a_track("first")])).into(),
            overviews: artists
                .map(|id| (id.into(), vec![record("Kind of Blue", Album)]))
                .into(),
            discographies: [("filled".into(), filled_in)].into(),
            ..Default::default()
        }));
        let titles = |records: &[crate::library::Album]| -> Vec<String> {
            records.iter().map(|record| record.title.clone()).collect()
        };
        let ids = |tracks: &[Track]| -> Vec<String> {
            tracks.iter().map(|track| track.id.0.clone()).collect()
        };
        let page = session.artist_page("filled").await.expect("a page");
        assert_eq!(titles(&page.albums), ["Kind of Blue", "Milestones"]);
        assert_eq!(titles(&page.singles), ["So What", "Blue Haze"]);
        assert_eq!(titles(&page.appears_on), ["Somethin' Else"]);
        assert_eq!(page.playlists.len(), 1);
        assert_eq!(page.playlists[0].uuid, "pl-1");
        assert_eq!(page.playlists[0].title, "Tour warm-up");
        let ranked: Vec<_> = (0..TOP_TRACKS).map(|n| format!("ranked {n}")).collect();
        assert_eq!(ids(&page.top_tracks), ranked, "a handful of them too");
        // What is read on from there starts from the records filled in.
        let (read, _) = page.releases.expect("the rest of the records").next().await;
        assert_eq!(titles(&read.albums), ["Kind of Blue", "Milestones"]);
        assert_eq!(titles(&read.singles), ["So What", "Blue Haze"]);
        // An overview that holds every record has nothing filled in, and
        // one whose rest fails to come stays up as it is.
        for id in ["whole", "down"] {
            let page = session.artist_page(id).await.expect("a page");
            assert_eq!(titles(&page.albums), ["Kind of Blue"], "{id}");
            assert_eq!(titles(&page.singles), [""; 0], "{id}");
            assert_eq!(ids(&page.top_tracks), ["first"], "{id}");
            assert!(page.playlists.is_empty(), "{id}");
        }
    }

    #[tokio::test]
    async fn an_artists_songs_are_every_one_with_the_favourites_by_them_among_them() {
        let by = |artist: &str| -> Arc<[music::ArtistRef]> {
            Arc::from([music::ArtistRef {
                name: artist.into(),
                id: Some(music::ItemId::provider(artist)),
                ..Default::default()
            }])
        };
        let song = |id: &str, name: &str, album: &str, artist: &str| music::Track {
            name: name.into(),
            album_id: Some(music::ItemId::provider(album)),
            artist_refs: by(artist),
            release_date: music::ReleaseDate::parse("1959-08-17"),
            ..a_track(id)
        };
        let dated = |name: &str, date: &str| music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            release_date: music::ReleaseDate::parse(date),
            ..Default::default()
        };
        let theirs = vec![
            song("album-copy", "Blue in Green", "al-1", "ar-1"),
            song("so-what", "So What", "al-1", "ar-1"),
        ];
        // Favourites as a service lists them, without the day they came
        // out and with the one they were liked on.
        let liked = |id: &str, name: &str, album: &str, artist: &str| music::Track {
            release_date: None,
            added_at: Some(1_616_247_907),
            ..song(id, name, album, artist)
        };
        let others = (1..FEEDS).map(|n| (format!("other-{n}"), Vec::new()));
        let mut tracks: HashMap<_, _> = others.collect();
        tracks.extend([("ar-1".to_owned(), theirs), ("ar-2".to_owned(), Vec::new())]);
        let shelf = Arc::new(crate::catalogue::Shelf {
            tracks,
            overviews: [
                (
                    "ar-1".to_owned(),
                    vec![dated("al-1", "1959-08-17"), dated("single-1", "1960-01-01")],
                ),
                // What another artist's page says of a record is not theirs.
                ("ar-2".to_owned(), vec![dated("single-1", "1970-01-01")]),
            ]
            .into(),
            saved_tracks: Some(vec![
                liked("single-copy", "Blue in Green", "single-1", "ar-1"),
                liked("elsewhere", "Footprints", "al-9", "ar-2"),
                liked("live", "Milestones", "al-live", "ar-1"),
            ]),
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&shelf));
        let ids = |tracks: &[Track]| -> Vec<String> {
            tracks.iter().map(|track| track.id.0.clone()).collect()
        };
        let count = |written: &std::sync::Mutex<Vec<String>>, line: &str| {
            let written = written.lock().expect("what was written down");
            written.iter().filter(|l| *l == line).count()
        };
        let asked = |listing: &str| count(&shelf.listed, listing);
        // The copy they favourited stands for the one listed, so the list
        // narrowed to the favourites holds it, and one on none of their
        // records closes the list. Another artist's favourite is not among
        // theirs. Their page is not read for the list, and another's that
        // was opened dates nothing of theirs.
        session.artist_page("ar-2").await.expect("another's page");
        let songs = session.artist_tracks("ar-1").await.expect("their songs");
        assert_eq!(ids(&songs), ["so-what", "single-copy", "live"]);
        assert_eq!(count(&shelf.read, "artist ar-1"), 0, "their page is left");
        // No row tells the day it was liked: the list has no column for it.
        assert!(songs.iter().all(|song| song.added.is_none()), "{songs:?}");
        assert_eq!(asked("every song of the artist"), 1);
        assert_eq!(asked("the artist's tracks"), 0, "not the popular ones");

        // Their page once opened, its records date the favourite: of a
        // newer one than the album, it goes first. Every song is the read
        // held for the minute, and the stars are as last read.
        session.artist_page("ar-1").await.expect("their page");
        let songs = session.artist_tracks("ar-1").await.expect("their songs");
        assert_eq!(ids(&songs), ["single-copy", "so-what", "live"]);
        assert_eq!(count(&shelf.read, "artist ar-1"), 1, "read as it opened");
        assert_eq!(asked("every song of the artist"), 1, "held for the minute");
        assert_eq!(asked("the stars"), 1, "as last read");

        // A heart set here since, the stars are read again.
        let hearted = TrackId("so-what".into());
        let heart = session.set_track_favourite(&hearted, true);
        heart.await.expect("a heart");
        session.artist_tracks("ar-1").await.expect("their songs");
        assert_eq!(asked("the stars"), 2, "read again after a heart");
        session.artist_tracks("ar-1").await.expect("their songs");
        assert_eq!(asked("the stars"), 2, "and kept from then on");

        // Their records are kept while fewer than `FEEDS` other pages were
        // opened since theirs, one opened again and again being one page.
        for _ in 0..FEEDS {
            session.artist_page("ar-2").await.expect("another's page");
        }
        for n in 2..FEEDS {
            let other = session.artist_page(&format!("other-{n}")).await;
            other.expect("another's page");
        }
        let songs = session.artist_tracks("ar-1").await.expect("their songs");
        assert_eq!(ids(&songs), ["single-copy", "so-what", "live"], "dated yet");
        session
            .artist_page("other-1")
            .await
            .expect("another's page");
        let songs = session.artist_tracks("ar-1").await.expect("their songs");
        assert_eq!(ids(&songs), ["so-what", "single-copy", "live"], "let go");

        // Songs the service cannot list are a failure said, not an empty
        // list.
        let songs = session.artist_tracks("ar-9").await;
        assert!(songs.is_err(), "{songs:?}");
    }

    /// An account's page as a service answers with it: two shelves, and
    /// what the account wrote with blanks around it.
    fn an_account() -> music::UserDetail {
        use music::{UserShelf, UserShelfKind};
        let list = music::Playlist {
            id: music::ItemId::provider("pl-1"),
            name: "Cellar".into(),
            owner: "Ana Lima".into(),
            owner_id: "ana".into(),
            ..Default::default()
        };
        music::UserDetail {
            who: music::Contributor {
                id: "ana".into(),
                name: "Ana Lima".into(),
                avatar: Some("https://pictures.test/ana.jpg".into()),
            },
            handle: Some("ana.l".into()),
            about: Some("  Sets from the cellar.\n".into()),
            followers: Some(1234),
            following: Some(87),
            shelves: vec![
                UserShelf {
                    kind: UserShelfKind::TopTracks,
                    items: vec![GenreItem::Track(a_track("t-1"))],
                },
                UserShelf {
                    kind: UserShelfKind::Playlists,
                    items: vec![GenreItem::Playlist(list)],
                },
            ],
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn an_accounts_page_is_who_it_is_and_the_shelves_it_shows_named_as_sonora_names_them() {
        let silent = music::UserDetail {
            who: music::Contributor {
                avatar: Some("file:///etc/passwd".into()),
                ..Default::default()
            },
            about: Some(" \n ".into()),
            ..Default::default()
        };
        let shelf = Arc::new(crate::catalogue::Shelf {
            accounts: [
                ("ana".into(), an_account()),
                ("mute".into(), silent.clone()),
                ("sam".into(), silent),
            ]
            .into(),
            own_page: Some("sam".into()),
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&shelf));
        assert!(session.keeps_accounts());
        assert_eq!(session.own_account(), Some("sam"));

        let page = session.account_page("ana").await.expect("a page");
        assert_eq!((page.id.as_str(), page.name.as_str()), ("ana", "Ana Lima"));
        assert_eq!(page.handle.as_deref(), Some("ana.l"));
        assert_eq!(
            page.picture.as_deref(),
            Some("https://pictures.test/ana.jpg")
        );
        assert_eq!(page.about.as_deref(), Some("Sets from the cellar."));
        assert_eq!((page.followers, page.following), (Some(1234), Some(87)));
        let shelves = |page: &AccountPage| -> Vec<(String, Vec<String>)> {
            let titles = |row: &HomeRow| row.cards.iter().map(|c| c.title.clone()).collect();
            let rows = page.rows.iter();
            rows.map(|row| (row.heading.clone(), titles(row))).collect()
        };
        let named = |heading: &str, card: &str| (heading.to_owned(), vec![card.to_owned()]);
        assert_eq!(
            shelves(&page),
            [named("Top songs", "So What"), named("Playlists", "Cellar")]
        );
        let read = shelf.read.lock().expect("what was read").clone();
        assert_eq!(read, ["account ana"]);
        // A playlist's card names who owns it, which is what its owner's
        // page is asked for by; a song's names no one.
        let behind = |row: &HomeRow| row.cards[0].account.clone();
        let behind: Vec<_> = page.rows.iter().map(behind).collect();
        assert_eq!(behind, [None, Some("ana".to_owned())]);
        // The listener's own is told from anyone else's.
        let own = session.account_page("sam").await.expect("their own");
        assert!(own.own && !page.own);

        // Nothing written is no text to draw, a picture said to be a file of
        // this disk is none where the service is not the listener's own
        // files, and an account the service does not know is a failure said.
        let mute = session.account_page("mute").await.expect("a page");
        assert_eq!((mute.about, mute.rows.len()), (None, 0));
        // Known by what it was asked for by, which is what a card names:
        // the service's own id for it may be another, or none.
        assert_eq!((mute.picture, mute.id.as_str()), (None, "mute"));
        let unknown = session.account_page("nobody").await;
        assert!(unknown.is_err(), "{unknown:?}");

        // A service that keeps no pages has none for the listener either,
        // whatever its sign-in names.
        let own_only = crate::catalogue::Shelf {
            own_page: Some("sam".into()),
            ..Default::default()
        };
        let session = Session::sample_with(Arc::new(own_only));
        assert!(!session.keeps_accounts());
        assert_eq!(session.own_account(), None);
        let refused = session.account_page("ana").await;
        assert!(
            matches!(&refused, Err(Error::Other(why)) if why == NO_ACCOUNTS),
            "{refused:?}"
        );
    }

    #[test]
    fn a_playlist_names_its_owner_where_the_service_says_who_it_is() {
        let of = |owner_id: &str| music::Playlist {
            owner_id: owner_id.into(),
            ..Default::default()
        };
        assert_eq!(playlist(of("ana")).owner.as_deref(), Some("ana"));
        assert_eq!(playlist(of("")).owner, None);
        let listed = |owner_id| card(GenreItem::Playlist(of(owner_id))).account;
        assert_eq!(listed("ana").as_deref(), Some("ana"));
        assert_eq!(listed(""), None);
    }

    #[tokio::test]
    async fn an_account_is_followed_where_its_service_says_whether_it_is_and_takes_the_change() {
        let band = music::UserDetail {
            followed: Some(false),
            artist: Some(music::ItemId::provider("ar-1")),
            ..an_account()
        };
        let accounts: HashMap<String, music::UserDetail> =
            [("ana".into(), band), ("sam".into(), an_account())].into();
        let takes = Arc::new(crate::catalogue::Shelf {
            accounts: accounts.clone(),
            account_follows: true,
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&takes));
        let page = session.account_page("ana").await.expect("a page");
        assert_eq!(
            (page.followed, page.artist.as_deref()),
            (Some(false), Some("ar-1"))
        );
        // One the service says nothing of following, as the listener's own.
        let own = session.account_page("sam").await.expect("a page");
        assert_eq!((own.followed, own.artist), (None, None));

        let follow = session.set_account_followed("ana", true).await;
        let let_go = session.set_account_followed("ana", false).await;
        assert!(follow.is_ok() && let_go.is_ok(), "{follow:?} {let_go:?}");
        let asked = takes.edits.lock().expect("edits").clone();
        assert_eq!(asked, ["follow account ana", "unfollow account ana"]);

        // A service that only shows its accounts: none can be followed,
        // whatever it says of them.
        let shows = Arc::new(crate::catalogue::Shelf {
            accounts,
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&shows));
        let page = session.account_page("ana").await.expect("a page");
        assert_eq!(page.followed, None);
        let refused = session.set_account_followed("ana", true).await;
        assert!(
            matches!(&refused, Err(Error::Other(why)) if why == NO_ACCOUNT_FOLLOWS),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn the_accounts_around_one_are_read_a_page_at_a_time_as_cards_that_open_them() {
        let person = |id: &str, artist: Option<&str>, picture: &str| music::Follower {
            who: music::Contributor {
                id: id.into(),
                name: id.to_uppercase(),
                avatar: Some(picture.to_owned()),
            },
            artist: artist.map(music::ItemId::provider),
        };
        let at = |id: &str| format!("https://pictures.test/{id}.jpg");
        let first = vec![
            person("bo", None, &at("bo")),
            person("cy", Some("ar-cy"), &at("cy")),
        ];
        let last = vec![person("eve", None, "file:///etc/passwd")];
        let circles: HashMap<String, Vec<Vec<music::Follower>>> = [
            ("ana followers".into(), vec![first, vec![], last]),
            ("cut following".into(), vec![vec![person("bo", None, "")]]),
            ("cut followers".into(), Vec::new()),
        ]
        .into();
        let shelf = Arc::new(crate::catalogue::Shelf {
            accounts: [("ana".into(), an_account())].into(),
            circles,
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&shelf));
        let page = session.account_page("ana").await.expect("a page");
        assert!(page.lists);

        let (read, feed) = session.people("ana", false).await.expect("a listing");
        assert!(session.lists(&feed));
        let shown = |cards: &[Card]| -> Vec<(String, Option<Target>, Option<String>)> {
            let shown = |card: &Card| {
                (
                    card.title.clone(),
                    card.target.clone(),
                    card.account.clone(),
                )
            };
            cards.iter().map(shown).collect()
        };
        // An account that is an artist opens as one, as the lists of a
        // service that follows both in one show it, and names no account:
        // what it goes by in such a list may be the artist's own id.
        let bo = Some(Target::User("bo".into()));
        let cy = Some(Target::Artist("ar-cy".into()));
        assert_eq!(
            shown(&read),
            [
                ("BO".to_owned(), bo, Some("bo".to_owned())),
                ("CY".to_owned(), cy, None),
            ]
        );
        assert!(read.iter().all(|card| card.round));
        assert_eq!(read[0].cover_url.as_deref(), Some(at("bo").as_str()));
        // A page with no one on it is passed over, through a copy of the
        // listing as well; a picture that is a file is not one to draw.
        let (read, failure) = feed.clone().next().await;
        assert!(failure.is_none(), "{failure:?}");
        assert_eq!(read.len(), 1, "{read:?}");
        assert_eq!((read[0].title.as_str(), &read[0].cover_url), ("EVE", &None));
        let (read, failure) = feed.next().await;
        assert!(read.is_empty() && failure.is_none(), "{read:?} {failure:?}");

        // A listing that breaks off says why once, and is over.
        let (read, cut) = session.people("cut", true).await.expect("a listing");
        assert_eq!(read.len(), 1);
        let (read, failure) = cut.next().await;
        let why = failure.map(|why| why.to_string());
        assert!(read.is_empty(), "{read:?}");
        assert_eq!(why.as_deref(), Some("no more of the list: cut off"));
        let (read, failure) = cut.next().await;
        assert!(read.is_empty() && failure.is_none(), "{read:?} {failure:?}");
        // One that fails before anyone was read is no listing at all, and
        // nothing of it was shown to be short of the rest.
        let refused = session.people("cut", false).await;
        assert!(
            matches!(&refused, Err(Error::Other(why)) if why == "cut off"),
            "{refused:?}"
        );
        let listed = shelf.listed.lock().expect("listed").clone();
        assert_eq!(listed, ["ana followers", "cut following", "cut followers"]);

        // A service that lists none says so, and its pages with it.
        let shows = Arc::new(crate::catalogue::Shelf {
            accounts: [("ana".into(), an_account())].into(),
            ..Default::default()
        });
        let other = Session::sample_with(shows);
        assert!(!other.account_page("ana").await.expect("a page").lists);
        let refused = other.people("ana", false).await;
        assert!(
            matches!(&refused, Err(Error::Other(why)) if why == NO_PEOPLE),
            "{refused:?}"
        );
        // A listing of another session is not this one's to answer for.
        assert!(!other.lists(&feed));
    }

    #[test]
    fn each_shelf_of_an_accounts_page_has_sonora_s_name() {
        use music::UserShelfKind::*;
        let names = [
            (Uploads, "Uploads"),
            (TopTracks, "Top songs"),
            (RecentTracks, "Recently played songs"),
            (LikedTracks, "Liked songs"),
            (Reposts, "Reposts"),
            (Playlists, "Playlists"),
            (SavedPlaylists, "Saved playlists"),
            (TopPlaylists, "Top playlists"),
            (Albums, "Albums"),
            (TopAlbums, "Top albums"),
            (RecentAlbums, "Recently played albums"),
            (TopArtists, "Top artists"),
            (RecentArtists, "Recently played artists"),
            (Artists, "Artists"),
        ];
        for (kind, name) in names {
            assert_eq!(super::shelf_name(kind), name, "{kind:?}");
        }
    }

    #[tokio::test]
    async fn an_artist_has_more_songs_once_the_singles_read_hold_more_than_are_ranked() {
        // As a service lists a musician with songs put out one by one and
        // no album: ten ranked, the singles a page at a time.
        let single = |n: usize| music::Album {
            track_count: 1,
            ..dated(&format!("Single {n}"), ReleaseType::Single, "2020-01-01")
        };
        let ranked = (0..TOP_TRACKS).map(|n| a_track(&format!("t-{n}")));
        let pages = vec![
            (0..TOP_TRACKS).map(single).collect(),
            vec![single(TOP_TRACKS)],
        ];
        let shelf = Arc::new(crate::catalogue::Shelf {
            tracks: [("loose".into(), ranked.collect())].into(),
            singles: [("loose".into(), pages)].into(),
            ..Default::default()
        });
        let session = Session::sample_with(shelf);
        let page = session.artist_page("loose").await.expect("a page");
        assert!(!page.more_tracks, "every song known of is on the page");
        let feed = page.releases.expect("the rest of the records");
        // As many singles as songs ranked may be those very songs.
        let (first, _) = feed.next().await;
        assert!(!first.more_tracks);
        let (second, _) = feed.next().await;
        assert!(second.more_tracks, "one single more than songs ranked");
    }

    #[test]
    fn an_artists_page_says_whether_they_have_more_songs_than_it_lists() {
        let sized = |tracks: u32| music::Album {
            id: music::ItemId::provider(format!("al-{tracks}")),
            track_count: tracks,
            ..Default::default()
        };
        let more = |popular: usize, records: &[u32]| {
            let artist = music::Artist {
                top_tracks: (0..popular).map(|n| a_track(&n.to_string())).collect(),
                albums: records.iter().map(|tracks| sized(*tracks)).collect(),
                ..Default::default()
            };
            page("ar-1", artist).more_tracks
        };
        assert!(more(TOP_TRACKS + 1, &[]), "more ranked than the page shows");
        assert!(!more(TOP_TRACKS, &[]), "every one ranked is shown");
        assert!(more(3, &[2, 2]), "their records hold more than are ranked");
        assert!(!more(3, &[2, 1]), "and no more");
        // A record that does not say how many songs it has may hold any
        // number.
        assert!(more(3, &[0]));
        assert!(!more(0, &[]), "nothing at all");
    }

    #[tokio::test]
    async fn an_artists_page_lists_an_album_once_as_its_plainest_version_and_every_single() {
        use music::ReleaseType::{Album, Ep, Single};
        let record = |name: &str, release_type| music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            release_type,
            ..Default::default()
        };
        let filled_in = music::ArtistCatalogue {
            albums: vec![
                record("So What (Remix)", Single),
                record("So What", Single),
                record("Kind of Blue (Deluxe Edition)", Album),
                record("Kind of Blue", Album),
                record("Blue Haze", Ep),
            ],
            appears_on: vec![
                record("Somethin' Else (Remastered)", Album),
                record("Somethin' Else", Album),
            ],
            ..Default::default()
        };
        let later = vec![vec![record("Blue Haze (Remastered)", Ep)]];
        let session = Session::sample_with(Arc::new(crate::catalogue::Shelf {
            tracks: [("miles".into(), vec![a_track("first")])].into(),
            discographies: [("miles".into(), filled_in)].into(),
            singles: [("miles".into(), later)].into(),
            ..Default::default()
        }));
        let titles = |records: &[crate::library::Album]| -> Vec<String> {
            records.iter().map(|record| record.title.clone()).collect()
        };
        let page = session.artist_page("miles").await.expect("a page");
        assert_eq!(titles(&page.albums), ["Kind of Blue"]);
        // A remix has its single alone to be found on: not every service
        // names it on the page of the song.
        let singles = ["So What (Remix)", "So What", "Blue Haze"];
        assert_eq!(titles(&page.singles), singles);
        assert_eq!(titles(&page.appears_on), ["Somethin' Else"]);
        // A version that a later page of the singles brings is left out
        // like the others.
        let feed = page.releases.expect("the rest of the records");
        feed.next().await;
        let (read, _) = feed.next().await;
        assert!(!read.more, "every page is read");
        assert_eq!(titles(&read.albums), ["Kind of Blue"]);
        assert_eq!(titles(&read.singles), singles);
    }

    /// A record of the kind `release_type`, put out on `date`.
    fn dated(name: &str, release_type: ReleaseType, date: &str) -> music::Album {
        music::Album {
            id: music::ItemId::provider(name),
            name: name.into(),
            release_type,
            release_date: music::ReleaseDate::parse(date),
            ..Default::default()
        }
    }

    fn titles(records: &[crate::library::Album]) -> Vec<&str> {
        records.iter().map(|record| record.title.as_str()).collect()
    }

    #[tokio::test]
    async fn an_artists_singles_come_a_page_at_a_time_among_their_other_records() {
        use ReleaseType::{Album, Ep, Single};
        let overview = vec![
            dated("New EP", Ep, "2024-01-10"),
            dated("Long player", Album, "2020-06-01"),
            dated("First EP", Ep, "2010-02-01"),
        ];
        let pages = vec![
            vec![
                dated("Latest", Single, "2025-05-01"),
                dated("Earlier", Single, "2023-03-01"),
            ],
            // A record the page holds already comes once.
            vec![
                dated("New EP", Ep, "2024-01-10"),
                dated("Oldest", Single, "2011-01-01"),
            ],
        ];
        let shelf = Arc::new(crate::catalogue::Shelf {
            tracks: [("paged".into(), vec![a_track("first")])].into(),
            overviews: [("paged".into(), overview)].into(),
            singles: [("paged".into(), pages)].into(),
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&shelf));
        let page = session.artist_page("paged").await.expect("a page");
        assert_eq!(titles(&page.albums), ["Long player"]);
        assert_eq!(titles(&page.singles), ["New EP", "First EP"]);
        let feed = page.releases.expect("the rest of the records");
        let asked = || shelf.listed.lock().expect("what was listed").clone();
        assert_eq!(asked(), [""; 0], "no page is asked for with the artist's");

        // The first EP waits: a page still to come may hold a single put
        // out before it, which would go above it.
        let (first, failure) = feed.next().await;
        assert!(failure.is_none(), "{failure:?}");
        assert_eq!(asked(), ["singles of paged"]);
        assert_eq!(titles(&first.albums), ["Long player"]);
        assert_eq!(titles(&first.singles), ["Latest", "New EP", "Earlier"]);
        assert!(first.more);
        let (second, _) = feed.next().await;
        assert_eq!(titles(&second.albums), ["Long player"]);
        assert_eq!(
            titles(&second.singles),
            ["Latest", "New EP", "Earlier", "Oldest"]
        );
        assert!(second.more);
        // Past the last page every record is in its place.
        let whole = ["Latest", "New EP", "Earlier", "Oldest", "First EP"];
        for _ in 0..2 {
            let (last, failure) = feed.next().await;
            assert!(failure.is_none(), "{failure:?}");
            assert_eq!(titles(&last.albums), ["Long player"]);
            assert_eq!(titles(&last.singles), whole);
            assert!(!last.more);
        }
        assert_eq!(asked(), ["singles of paged"], "opened once");
    }

    #[tokio::test]
    async fn singles_that_stop_coming_or_never_came_leave_the_records_whole() {
        use ReleaseType::{Album, Ep, Single};
        let overview = vec![
            dated("Long player", Album, "2020-06-01"),
            dated("First EP", Ep, "2010-02-01"),
        ];
        let page = vec![dated("Latest", Single, "2025-05-01")];
        let artists = ["cut", "whole"];
        let shelf = Arc::new(crate::catalogue::Shelf {
            tracks: ["cut", "whole", "al-1"]
                .map(|id| (id.into(), vec![a_track("first")]))
                .into(),
            overviews: artists.map(|id| (id.into(), overview.clone())).into(),
            singles: [("cut".into(), vec![page])].into(),
            ..Default::default()
        });
        let session = Session::sample_with(Arc::clone(&shelf));
        // The pages of "cut" fail after the first: what was read stays,
        // the EP held back for the pages to come is shown again, and why
        // is told.
        let cut = session.artist_page("cut").await.expect("a page");
        let feed = cut.releases.expect("the rest of the records");
        let (first, failure) = feed.next().await;
        assert_eq!(titles(&first.singles), ["Latest"]);
        assert!(first.more && failure.is_none());
        let (failed, failure) = feed.next().await;
        assert_eq!(titles(&failed.albums), ["Long player"]);
        assert_eq!(titles(&failed.singles), ["Latest", "First EP"]);
        assert!(!failed.more);
        let why = failure.expect("why the page did not come").to_string();
        assert_eq!(why, "no more singles: cut off");
        // The artist opened again starts their singles over, among the
        // records held.
        let opened = || shelf.listed.lock().expect("what was listed").len();
        assert_eq!(opened(), 1);
        let (again, failure) = feed.next().await;
        assert_eq!(opened(), 2, "asked for again");
        assert_eq!(titles(&again.singles), ["Latest"]);
        assert!(again.more && failure.is_none());
        // A service with no such pages answers the page as it is.
        let whole = session.artist_page("whole").await.expect("a page");
        let feed = whole.releases.expect("asked once");
        let (read, failure) = feed.next().await;
        assert_eq!(titles(&read.albums), ["Long player"]);
        assert_eq!(titles(&read.singles), ["First EP"]);
        assert!(!read.more && failure.is_none());
        // It reads from the session its page came from, and no other.
        assert!(session.reads(&feed));
        assert!(!Session::sample().reads(&feed));
        // An album's page has no records of its own to read on.
        let album = session.album_page("al-1", "An album").await;
        assert!(album.expect("a page").releases.is_none());
    }

    #[test]
    fn the_release_a_files_tags_name_is_kept_and_goes_with_the_track_shared() {
        let named = music::MusicBrainzRelease {
            release: "r-1".into(),
            group: "g-1".into(),
        };
        let mut read = a_track("local:/music/so-what.flac");
        read.meta.edit(|meta| meta.musicbrainz = named.clone());
        assert!(session_track(read.clone()).musicbrainz.is_empty());
        let kept = track(read);
        assert_eq!(kept.musicbrainz.release, "r-1");
        assert_eq!(kept.musicbrainz.group, "g-1");
        assert_eq!(shared_track(&kept).meta.musicbrainz, named);
        // One whose tags name none is shared with none.
        let untagged = track(a_track("local:/music/milestones.flac"));
        assert!(untagged.musicbrainz.is_empty());
        assert!(shared_track(&untagged).meta.musicbrainz.is_empty());
    }

    #[test]
    fn a_refused_session_is_the_one_error_the_shell_tells_apart() {
        let refused = anyhow::Error::from(music::SignInFailure(music::SignInProblem::Credentials));
        assert!(matches!(error(refused), Error::Unauthorized));
        // Under a context it is the same thing.
        let wrapped = anyhow::Error::from(music::SignInFailure(music::SignInProblem::Credentials))
            .context("loading");
        assert!(matches!(error(wrapped), Error::Unauthorized));
        assert!(matches!(error(anyhow::anyhow!("down")), Error::Other(m) if m == "down"));
    }

    #[test]
    fn a_sign_in_refused_is_told_apart_when_the_service_adds_it_over_its_own_error() {
        // As Spotify's crate does: the failure is the context, not the cause.
        let over = anyhow::anyhow!("Spotify rejected the credential")
            .context(music::SignInFailure(music::SignInProblem::Credentials));
        assert!(matches!(error(over), Error::Unauthorized));
    }
}
