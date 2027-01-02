//! A service with nothing behind it, for tests and examples: it signs in
//! to no account, every request fails, and nothing touches the network --
//! but for the little a test puts on its [`Shelf`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{bail, Result};
use async_trait::async_trait;
use music::features::{
    AccountFollows, AiMarks, Circles, Comments, EditorsPicks, FileDeletion, FixedCovers,
    FolderEdits, NewReleases, Pins, PlaylistCovers, PlaylistFiles, PlaylistFolders, PlaylistOrder,
    PlaylistVisibility, Profiles, Qualities, Radio, RadioStations, ServerShares, ShelfPages,
    SkipSegments, SmartPlaylists, SongPages, Stations, TagEditing, Waveforms,
};
use music::{
    Album, AlbumDetail, Artist, ArtistCatalogue, ArtistProfile, Catalog, Features, InputSource,
    MediaKind, MusicApi, MusicProvider, PlaybackConfig, PlaybackEvent, PlaybackEvents,
    PlaybackFactory, Player, Playlist, PlaylistDetail, PromptSink, ProviderSession, RadioStation,
    Report, RuleVocabulary, SavedArtist, Shape, SignIn, SkipSegment, SmartPlaylist,
    SmartPlaylistUpdate, SmartRules, StationDraft, Track, TrackId, TrackTags, UserProfile,
};

#[derive(Default)]
pub(super) struct Sample {
    shelf: Option<Arc<Shelf>>,
    /// Whether it builds a link to an item from its id, as a streaming
    /// service does; a server of one's own has none of its own.
    links: bool,
}

/// What a sample session holds once a test puts it there: the account's
/// playlists, starred tracks and albums and followed artists, tracks
/// under an album's or a playlist's id, and every edit it was asked for,
/// in order, written down as "create
/// {name}", "add {track} to {playlist}" -- each track a call sends, apart
/// by spaces -- "reorder {playlist} from {tracks} to {tracks}", "rename
/// {playlist} to {name}", "delete {playlist}",
/// "{playlist} public: {bool}", "{track} saved: {bool}", "album {album}
/// saved: {bool}", "playlist {playlist} saved: {bool}" or
/// "{artist} followed: {bool}"; and what its server
/// heard of the tracks played, in order, as "{track} {Playing, Paused or
/// Stopped} at {seconds}s", "{track} played", "{track} began" or "{track}
/// streamed {seconds}s, {cause} to {cause}", the last two followed by
/// " from {id}" where they name what the track was queued from. A star or
/// a follow is kept as well, as a service keeps it, so a reading after it
/// shows it; a playlist saved or unsaved is not. The rest fails as it does
/// without one.
#[doc(hidden)]
#[derive(Default)]
pub struct Shelf {
    /// Which server of the listener's own it is on, by its address, or by
    /// its name as on Plex; none for a service that runs its own.
    pub at: Option<String>,
    /// Whether the service has a player of its own, as Spotify does.
    pub soloist: bool,
    pub playlists: Vec<Playlist>,
    /// The tracks starred; none, and asking for them fails.
    pub saved_tracks: Option<Vec<Track>>,
    /// Asked for the stars, the service says it no longer takes the
    /// session, as one that has signed it out does.
    pub stars_refused: bool,
    /// Once set, the service no longer takes the session, as one that has
    /// signed it out: whatever it writes down is refused, and so are its
    /// pages of rows, its starred albums, a search and a track asked for by
    /// its id.
    pub expired: std::sync::atomic::AtomicBool,
    /// Who signs in to it, where a test has more than one account there.
    pub user: String,
    /// The pages of the accounts the service keeps one for, by what each
    /// is asked for by: a shelf with any makes the service one that keeps
    /// account pages, each read written down in `read` as "account {id}".
    pub accounts: HashMap<String, music::UserDetail>,
    /// What the listener's own page is asked for by, where they have one.
    pub own_page: Option<String>,
    /// The accounts around each account, page by page, by "{id} followers"
    /// or "{id} following": a shelf with any makes the service one that
    /// lists them, each opening written down in `listed` as that. The
    /// listing of the account "cut" breaks off after its pages.
    pub circles: HashMap<String, Vec<Vec<music::Follower>>>,
    /// The service lets the listener follow an account, each change
    /// written down in `edits` as "follow account {id}" or "unfollow
    /// account {id}". It turns down the account "shut", and one that is
    /// an artist too is followed as that artist, as on the services where
    /// the two are one.
    pub account_follows: bool,
    /// Every track the service holds, where its library is all of it, as
    /// on a server or a folder of files: a shelf with these makes the
    /// session one of those.
    pub all_tracks: Option<Vec<Track>>,
    /// Those are a library picked out of a bigger catalogue, as on Apple
    /// Music, rather than all there is.
    pub picked: bool,
    /// The albums starred, as stars given and taken leave them; none, and
    /// asking for them fails.
    pub saved_albums: Option<std::sync::Mutex<Vec<Album>>>,
    /// An album starred or unstarred is written down but left off the
    /// listing, as Apple Music's library shows it only a while after.
    pub lags: bool,
    /// Every album the service holds, read where its library is all of it.
    pub all_albums: Vec<Album>,
    /// The artists followed, as follows given and taken leave them.
    pub saved_artists: std::sync::Mutex<Vec<SavedArtist>>,
    /// Every artist the service holds, read where its library is all of
    /// it.
    pub all_artists: Vec<SavedArtist>,
    /// The service it passes for, as one the config names, where what is
    /// read goes by which it is.
    pub service: Option<&'static str>,
    /// The portrait of each artist that has one, by id; none at all, and
    /// asking for them fails.
    pub portraits: HashMap<String, String>,
    /// What the service wrote about each artist it wrote about, by id.
    pub biographies: HashMap<String, String>,
    /// What the account played on any device, a page for each cursor asked
    /// with, the newest for none. The cursor "down" fails, and so does
    /// every page of a shelf that holds one for it.
    pub account_plays: HashMap<Option<String>, music::Plays>,
    /// The tracks under an album, a playlist or an artist, by its id; a
    /// track among them is also what asking for it by its own id answers.
    pub tracks: HashMap<String, Vec<Track>>,
    pub edits: Mutex<Vec<String>>,
    /// "every track" as that listing answers, "the stars" as that one is
    /// asked for: in that order unless the two are asked for at once.
    /// "the artist's tracks" each time those are asked for.
    pub listed: Mutex<Vec<String>>,
    /// Every page read, as "album {id}", "artist {id}" or "playlist {id}".
    /// The album "stalled" never answers, as a service that hangs.
    pub read: Mutex<Vec<String>>,
    /// The kinds of page too dear to read ahead, as YouTube's every kind
    /// but albums.
    pub dear: Vec<MediaKind>,
    /// A listen to the track "stalled" is never taken, as by a server that
    /// hangs.
    pub heard: Mutex<Vec<String>>,
    /// The tracks are files and the playlists are read from files and
    /// written to them, as a folder of music's are. A deletion is written
    /// down as "delete {id}", but of a file named "locked", which the disk
    /// refuses. Playlists are written down as "import {path}" and "export
    /// {playlist} to {path}". A file named "none" names one track the
    /// library lacks, one named "empty" none at all, one named "all" two it
    /// holds, and any other two it holds and one it lacks; what it holds is
    /// made into a playlist named and known by the file's name. Tags
    /// written are written down as "tags {id}: {title}" and kept in `tags`,
    /// but those of a file named "locked", which the disk refuses too.
    pub files: bool,
    /// The tags last written into a file, by its track's id: what reading
    /// them answers, and what the track is listed as.
    pub tags: Mutex<HashMap<String, TrackTags>>,
    /// The cover each playlist was given, or none for one taken off, by
    /// its id.
    pub covers: Mutex<HashMap<String, Option<String>>>,
    /// A cover given is taken without the service saying which it shows
    /// now, as one whose write answers nothing may.
    pub covers_unsaid: bool,
    /// A cover given can be replaced but not taken off again, as
    /// SoundCloud's.
    pub covers_fixed: bool,
    /// Who is credited on each track, by its id; none, and asking for
    /// them fails. The credits of the track "stalled" never come, as a
    /// service that hangs.
    pub credits: HashMap<String, Vec<music::Credit>>,
    /// What each album says of itself, by its id: its name, label,
    /// copyright and day. One not here says nothing of itself.
    pub albums: HashMap<String, Album>,
    /// What the service lists under each album's songs, by the album's
    /// id: its other versions, and the albums and artists like it. Those
    /// of the album "down" fail to come.
    pub rails: HashMap<String, music::AlbumCatalogue>,
    /// Each time what is listed under an album was asked for, as "{album}
    /// by {artist}", or "{album}" alone where no artist was named.
    pub rails_asked: Mutex<Vec<String>>,
    /// What listeners made of each track, by its id: its counts and
    /// label, who of the people followed liked it, and its fans. One not
    /// here has none of them; the fans of the track "hidden" fail to come.
    pub notes: HashMap<String, music::TrackNotes>,
    pub likers: HashMap<String, Vec<music::Contributor>>,
    pub fans: HashMap<String, music::Fans>,
    /// The service names a cover at another size from its address alone, as
    /// "{address}?{size}", the way Spotify does; without, only an album's
    /// page has a larger one, as on TIDAL.
    pub sizes_covers: bool,
    /// Each track as its own page reads it, by its id, where that tells
    /// more than the lists do: a shelf with any makes the service one
    /// whose song pages are read apart, as YouTube Music's are.
    pub song_pages: HashMap<String, Track>,
    /// How loud each track is along its length, by its id: a shelf with
    /// any makes the service one that draws waveforms, as SoundCloud is.
    /// The levels of one not here fail to come.
    pub waveforms: HashMap<String, Vec<f32>>,
    /// The comments pinned along every waveform, which fail to come where
    /// there are none.
    pub pinned: Vec<music::Comment>,
    /// The sections marked as no music in each track, by its id: a shelf
    /// with any makes the service one that marks them, as YouTube Music's
    /// does. Each lookup is written down in `listed` as "sections of
    /// {track}".
    pub segments: HashMap<String, Vec<SkipSegment>>,
    /// The tracks the service marks as made by AI, by id: a shelf with
    /// some, even none, makes the service one that marks them, as TIDAL's
    /// does. Each ask is written down in `listed` as "marks of {ids}", the
    /// ids asked about joined by ", ". An ask about the track "stalled"
    /// never answers, as a service that hangs.
    pub marked: Option<Vec<String>>,
    /// The internet radio stations the server keeps, in its order: a shelf
    /// with some, even none, makes the service one that keeps them, as a
    /// Subsonic server does. Each listing is written down in `listed` as
    /// "the stations"; it fails with one named "down" among them, with one
    /// named "refused" as a sign-in the service no longer takes, and never
    /// ends with one named "stalled".
    pub stations: Option<Mutex<Vec<RadioStation>>>,
    /// The rules each playlist is filled from, by its id: a shelf with
    /// some, even none, makes the service one that fills playlists from
    /// rules, as Navidrome does. Each reading is written down in `listed`
    /// as "rules of {playlist}", a playlist made as "create smart {name}:
    /// {rules}" and a change as "update {playlist}: {what changed}", both
    /// as the server is sent them. It refuses to make one named "locked",
    /// or to change the playlist "locked", and is busy the first time it
    /// is asked for the rules of the playlist "flaky".
    pub rules: Option<Mutex<HashMap<String, SmartRules>>>,
    /// An ordinary playlist takes rules, which turn it into a smart one,
    /// as on Navidrome; without, only one filled from rules has them, as
    /// on Plex.
    pub converts: bool,
    /// What each artist followed brought out, by the artist's id: a shelf
    /// with some, even none, makes the service one that lists new
    /// releases, as Spotify does. As Spotify, an answer holds the records
    /// from the day asked for on and says there are older ones when it
    /// left some out. The answers stop at the first artist left out, and
    /// one whose answer is "down" fails every artist asked for with it. A
    /// failing answer comes with its reason as the cause of "cannot read
    /// the artist's releases", as a service's own errors do; "refused" is a
    /// sign-in the service no longer takes.
    /// Each call is written down in `listed` as "releases of {ids} since
    /// {day}", and " with appearances" after where those are asked for.
    pub releases: Option<HashMap<String, super::session::Answer>>,
    /// Where its songs page and its playlists come in the order their
    /// songs were added and date none, which end is the newest.
    pub arrival: Option<music::Arrival>,
    /// What the service can pin, each saying whether it is: a shelf with
    /// some, even none, makes the service one that pins, as Spotify does,
    /// and as Spotify a pin made goes first. Each listing is written down
    /// in `listed` as "the pins", each change in `edits` as "pin {kind}
    /// {id}" or "unpin {kind} {id}". The id "outside" is one the service
    /// cannot pin, "full" one it turns away for holding too many,
    /// "accepted" one it takes but leaves off its listing, "late" one it
    /// says it took but lists only later, and "refused" a sign-in it no
    /// longer takes.
    pub pins: Option<Mutex<Vec<music::PinTarget>>>,
    /// The folders the playlists are filed in, with what sits beside them
    /// at the top: a shelf with some, even none, makes the service one
    /// that keeps folders, as Spotify does. Each reading is written down in
    /// `listed` as "the outline". Its folders take writes too, written
    /// down in `edits` ("create folder {name} in {parent}" or "at the top",
    /// "rename folder {id} to {name}", "delete folder {id}", "move {id}"
    /// or "move folder {id}", then "into {folder}" or "to the top"), but
    /// the outline read stays as the shelf holds it, as a listing that
    /// trails the change. A playlist "stuck" refuses to move, one named
    /// "expired" is refused as a session the service no longer takes
    /// would be, and one whose id starts "mix:" is never filed, as a
    /// TIDAL mix.
    pub outline: Option<Mutex<Vec<music::OutlineEntry>>>,
    /// The page of the editors' picks: a shelf with one makes the service
    /// one whose editors keep it, as Apple Music's do. Each reading is
    /// written down in `listed` as "the editors' picks"; a page named
    /// "down" fails.
    pub picks: Option<music::GenreDetail>,
    /// The home rows in full, by the id the home page links each by: a
    /// shelf with some, even none, makes the service one that shows them,
    /// as Apple Music does. Each reading is written down in `listed` as
    /// "shelf {id}"; an id it lacks fails, as one the service no longer
    /// knows.
    pub shelves: Option<HashMap<String, music::GenreDetail>>,
    /// The rows of the home page, after the tracks played lately; one
    /// titled "down" fails it.
    pub feed: Vec<music::GenreSection>,
    /// What the account played lately, as the home page is told of it.
    pub listened: Vec<music::GenreItem>,
    /// The genres the Explore page lists; one named "down" fails it.
    pub genres: Vec<music::Genre>,
    /// The service plays stations of its own, as Apple Music does: each is
    /// the shelf's tracks under "station {id}", then "station {id} {n}",
    /// as a radio's stretches are.
    pub own_stations: bool,
    /// The comments on every track, page by page: a shelf with some, even
    /// none, makes the service one that keeps comments, as YouTube Music
    /// does. Each listing is written down in `listed` as "comments on
    /// {track}"; the track "unreachable" fails, and "unreadable" fails at
    /// its first page.
    pub comments: Option<Vec<Vec<music::Comment>>>,
    /// The replies to a comment, page by page, by the thread it carries,
    /// each listing written down in `listed` as "replies to {thread} on
    /// {track}": the thread "unreachable" fails, and "cut" fails after its
    /// pages.
    pub replies: HashMap<String, Vec<Vec<music::Comment>>>,
    /// The records each artist's own page lists, by the artist's id, as
    /// TIDAL's, which holds the first albums and leaves the EPs and the
    /// singles out.
    pub overviews: HashMap<String, Vec<Album>>,
    /// The artists listed as similar to each, by the artist's id, each
    /// asking written down in `listed`; for the artist "down" it fails.
    pub similar: HashMap<String, Vec<SavedArtist>>,
    /// What each artist's page is filled in with once it is up, by the
    /// artist's id; what fills in the page of the artist "down" fails to
    /// come.
    pub discographies: HashMap<String, ArtistCatalogue>,
    /// The singles each artist put out on their own, page by page, by the
    /// artist's id, each opening written down in `listed` as "singles of
    /// {artist}": those of the artist "cut" fail after their pages, and an
    /// artist with none here is one whose service hands out no such pages.
    pub singles: HashMap<String, Vec<Vec<Album>>>,
}

/// What `held` holds now.
fn now<T: Clone>(held: &Mutex<Vec<T>>) -> Vec<T> {
    held.lock().map(|items| items.clone()).unwrap_or_default()
}

/// What every request answers with.
macro_rules! nothing {
    () => {
        bail!("a sample session has no service behind it")
    };
}

impl Sample {
    /// What the shelf holds of a kind, or none without a shelf.
    fn on_shelf<T: Clone>(&self, kind: impl Fn(&Shelf) -> &Vec<T>) -> Vec<T> {
        self.shelf.as_deref().map(kind).cloned().unwrap_or_default()
    }

    pub(super) fn session() -> ProviderSession {
        Self::on(None, true, true, true)
    }

    /// A provider over `shelf`, which signs in to it again with folders.
    pub(super) fn over(shelf: Arc<Shelf>) -> Self {
        Self {
            shelf: Some(shelf),
            links: false,
        }
    }

    pub(super) fn shelved(shelf: Arc<Shelf>) -> ProviderSession {
        Self::on(Some(shelf), true, true, true)
    }

    /// The same as `session`, with no stream levels to choose from.
    pub(super) fn levelless() -> ProviderSession {
        Self::on(None, true, true, false)
    }

    /// The same as `session`, building links to its items or not, and with
    /// or without a server that makes one on request.
    pub(super) fn sharing(links: bool, server: bool) -> ProviderSession {
        let mut session = Self::session();
        let api = Arc::new(Sample { shelf: None, links });
        session.features = std::mem::take(&mut session.features)
            .with_if::<dyn ServerShares>(server, || api.clone());
        session.api = api;
        session
    }

    /// A provider whose covers anyone can fetch, as a streaming service's.
    pub(super) fn streaming() -> Self {
        Sample {
            shelf: None,
            links: true,
        }
    }

    /// The same as `sharing` with links, on a public streaming service
    /// that names its own `ids` beside a song's page.
    pub(super) fn public(ids: music::features::ServiceIds) -> ProviderSession {
        let mut session = Self::sharing(true, false);
        session.features =
            std::mem::take(&mut session.features).fact(music::features::PublicService {
                domain: "sample.test",
                ids,
            });
        session
    }

    /// The same as `session`, with or without the order of a playlist and
    /// the radio, for what the shell does on a service that lacks either.
    pub(super) fn offering(order: bool, radio: bool) -> ProviderSession {
        Self::on(None, order, radio, true)
    }

    fn on(shelf: Option<Arc<Shelf>>, order: bool, radio: bool, levels: bool) -> ProviderSession {
        let whole = shelf.as_ref().is_some_and(|s| s.all_tracks.is_some());
        let files = shelf.as_ref().is_some_and(|s| s.files);
        let marks = shelf.as_ref().is_some_and(|s| !s.segments.is_empty());
        let stations = shelf.as_ref().is_some_and(|s| s.stations.is_some());
        let ai = shelf.as_ref().is_some_and(|s| s.marked.is_some());
        let smart = shelf.as_ref().is_some_and(|s| s.rules.is_some());
        let releases = shelf.as_ref().is_some_and(|s| s.releases.is_some());
        let pins = shelf.as_ref().is_some_and(|s| s.pins.is_some());
        let folders = shelf.as_ref().is_some_and(|s| s.outline.is_some());
        let picks = shelf.as_ref().is_some_and(|s| s.picks.is_some());
        let shelves = shelf.as_ref().is_some_and(|s| s.shelves.is_some());
        let comments = shelf.as_ref().is_some_and(|s| s.comments.is_some());
        let fixed = shelf.as_ref().is_some_and(|s| s.covers_fixed);
        let pages = shelf.as_ref().is_some_and(|s| !s.song_pages.is_empty());
        let waves = shelf.as_ref().is_some_and(|s| !s.waveforms.is_empty());
        let arrival = shelf.as_ref().and_then(|s| s.arrival);
        let own_stations = shelf.as_ref().is_some_and(|s| s.own_stations);
        let picked = shelf.as_ref().is_some_and(|s| s.picked);
        let user = shelf.as_ref().map(|s| s.user.clone());
        let accounts = shelf.as_ref().is_some_and(|s| !s.accounts.is_empty());
        let own_page = shelf.as_ref().and_then(|s| s.own_page.clone());
        let follows = shelf.as_ref().is_some_and(|s| s.account_follows);
        let circles = shelf.as_ref().is_some_and(|s| !s.circles.is_empty());
        let api = Arc::new(Sample {
            shelf,
            links: false,
        });
        // Everything the shell reads offered, nothing done.
        let features = Features::default()
            .with_if::<dyn PlaylistOrder>(order, || api.clone())
            .with_if::<dyn Radio>(radio, || api.clone())
            .with_if::<dyn PlaylistFiles>(files, || api.clone())
            .with_if::<dyn FileDeletion>(files, || api.clone())
            .with_if::<dyn TagEditing>(files, || api.clone())
            .with_if::<dyn PlaylistCovers>(files, || api.clone())
            .with_if::<FixedCovers>(fixed, || Arc::new(FixedCovers))
            .with_if::<dyn SkipSegments>(marks, || api.clone())
            .with_if::<dyn RadioStations>(stations, || api.clone())
            .with_if::<dyn AiMarks>(ai, || api.clone())
            .with_if::<dyn SmartPlaylists>(smart, || api.clone())
            .with_if::<dyn NewReleases>(releases, || api.clone())
            .with_if::<dyn Pins>(pins, || api.clone())
            .with_if::<dyn PlaylistFolders>(folders, || api.clone())
            .with_if::<dyn FolderEdits>(folders, || api.clone())
            .with_if::<dyn EditorsPicks>(picks, || api.clone())
            .with_if::<dyn ShelfPages>(shelves, || api.clone())
            .with_if::<dyn Comments>(comments, || api.clone())
            .with_if::<dyn Waveforms>(waves, || api.clone())
            .with_if::<dyn SongPages>(pages, || api.clone())
            .with_if::<dyn Stations>(own_stations, || api.clone())
            .with_if::<dyn Profiles>(accounts, || api.clone())
            .with_if::<dyn AccountFollows>(follows, || api.clone())
            .with_if::<dyn Circles>(circles, || api.clone())
            .with_if::<Qualities>(levels, || Arc::new(Qualities(LEVELS)))
            .with::<dyn PlaylistVisibility>(api.clone());
        let features = match arrival {
            Some(arrival) => features
                .fact(music::features::SongArrival(arrival))
                .fact(music::features::PlaylistArrival(arrival)),
            None => features,
        };
        ProviderSession {
            profile: UserProfile {
                id: user.unwrap_or_default(),
                page: own_page,
                display_name: "Sam".into(),
                avatar: Some("https://pictures.test/sam.jpg".into()),
            },
            api,
            playback: Arc::new(Sample::default()),
            shape: match whole {
                true if picked => Shape::Catalog(Catalog::Editable),
                true => Shape::Catalog(Catalog::Fixed),
                false => Shape::Saved,
            },
            authenticated: true,
            features,
        }
    }
}

/// A lossy level and a lossless one, as a streaming service offers.
const LEVELS: &[music::Offer] = &[
    music::Offer {
        quality: music::Quality::High,
        encoding: music::Encoding::Aac { kbps: 320 },
        up_to: false,
    },
    music::Offer {
        quality: music::Quality::Lossless,
        encoding: music::Encoding::Flac {
            depth: 16,
            rate: 44_100,
        },
        up_to: false,
    },
];

impl Sample {
    /// What the shelf keeps where `kept` looks, and nothing where it keeps
    /// none, as a service with no such thing answers.
    fn kept<T: Clone>(&self, kept: impl Fn(&Shelf) -> Option<&T>) -> Result<T> {
        match self.shelf.as_deref().and_then(kept) {
            Some(found) => Ok(found.clone()),
            None => nothing!(),
        }
    }

    fn tracks_under(&self, id: &str) -> Result<Vec<Track>> {
        self.kept(|shelf| shelf.tracks.get(id))
    }

    fn listed(&self, listing: &str) {
        if let Some(Ok(mut listed)) = self.shelf.as_ref().map(|s| s.listed.lock()) {
            listed.push(listing.into());
        }
    }

    /// `track` as the tags last written into its file name it.
    fn tagged(&self, mut track: Track) -> Track {
        let written = self.shelf.as_ref().and_then(|shelf| {
            let id = track.id.as_ref()?.to_string();
            let kept = shelf.tags.lock().unwrap_or_else(|e| e.into_inner());
            kept.get(&id).cloned()
        });
        if let Some(tags) = written {
            track.name = tags.title;
            track.artists = tags.artists.join(", ").into();
        }
        track
    }

    /// The stations kept, changed by `change`.
    fn keep_stations(&self, change: impl FnOnce(&mut Vec<RadioStation>)) {
        let kept = self.shelf.as_ref().and_then(|s| s.stations.as_ref());
        if let Some(Ok(mut kept)) = kept.map(|k| k.lock()) {
            change(&mut kept);
        }
    }

    /// Refused once the shelf says its session has expired.
    fn taken(&self) -> Result<()> {
        let expired = |s: &Arc<Shelf>| s.expired.load(std::sync::atomic::Ordering::Relaxed);
        if self.shelf.as_ref().is_some_and(expired) {
            return Err(music::SignInFailure(music::SignInProblem::Credentials).into());
        }
        Ok(())
    }

    /// The artist `id` among those followed from now on, or no longer.
    fn keep_artist(&self, id: &str, saved: bool) {
        if let Some(Ok(mut held)) = self.shelf.as_ref().map(|s| s.saved_artists.lock()) {
            held.retain(|artist| artist.id.as_str() != id);
            if saved {
                held.push(SavedArtist {
                    id: music::ItemId::provider(id),
                    ..Default::default()
                });
            }
        }
    }

    fn note(&self, edit: String) -> Result<()> {
        self.write_down(|shelf| &shelf.edits, edit)
    }

    fn hear(&self, said: String) -> Result<()> {
        self.write_down(|shelf| &shelf.heard, said)
    }

    /// What the shelf holds now in `held`, none where it holds no such
    /// thing; the listing written down in `listed` as `said`.
    fn held<T: Clone>(
        &self,
        said: &str,
        held: impl Fn(&Shelf) -> Option<&Mutex<Vec<T>>>,
    ) -> Result<Vec<T>> {
        self.write_down(|shelf| &shelf.listed, said.into())?;
        let kept = self.shelf.as_deref().and_then(held);
        Ok(kept.map(now).unwrap_or_default())
    }

    fn write_down(&self, log: impl Fn(&Shelf) -> &Mutex<Vec<String>>, line: String) -> Result<()> {
        self.taken()?;
        let Some(shelf) = &self.shelf else { nothing!() };
        if let Ok(mut lines) = log(shelf).lock() {
            lines.push(line);
        }
        Ok(())
    }
}

/// A station as an edit of it is written down: "{name} at {address}",
/// and ", {website}" where it names one.
fn described(draft: &StationDraft) -> String {
    let site = draft.homepage.as_deref().map(|h| format!(", {h}"));
    format!(
        "{} at {}{}",
        draft.name,
        draft.address,
        site.unwrap_or_default()
    )
}

/// `draft` kept as the station `id`.
fn station(id: String, draft: &StationDraft) -> RadioStation {
    RadioStation {
        id,
        name: draft.name.clone(),
        address: draft.address.clone(),
        homepage: draft.homepage.clone(),
        cover: draft.cover.clone(),
        server_cover: None,
    }
}

impl super::Provider for Sample {}

#[async_trait]
impl MusicProvider for Sample {
    fn name(&self) -> &'static str {
        "Sample"
    }
    fn slug(&self) -> &'static str {
        let service = self.shelf.as_ref().and_then(|shelf| shelf.service);
        service.unwrap_or("sample")
    }
    fn soloist(&self) -> bool {
        self.shelf.as_ref().is_some_and(|shelf| shelf.soloist)
    }
    fn sign_in_options(&self) -> Vec<SignIn> {
        vec![SignIn::Default]
    }
    fn stored(&self) -> bool {
        self.shelf.is_some()
    }
    fn location(&self) -> Option<String> {
        self.shelf.as_ref().and_then(|shelf| shelf.at.clone())
    }
    async fn restore(&self) -> Result<Option<ProviderSession>> {
        Ok(self.shelf.clone().map(Self::shelved))
    }
    /// Folders read again, as a scan does: the same shelf, as its tags
    /// are now. A password is refused, saying which it was.
    async fn sign_in(&self, way: SignIn, _: PromptSink, _: InputSource) -> Result<ProviderSession> {
        match (&self.shelf, way) {
            (Some(shelf), SignIn::Path(_)) => Ok(Self::shelved(Arc::clone(shelf))),
            (_, SignIn::Credentials { password, .. }) => bail!("asked with {password}"),
            _ => nothing!(),
        }
    }
    fn sign_out(&self) {}
    fn public_art(&self) -> bool {
        self.links
    }
}

#[async_trait]
impl MusicApi for Sample {
    fn reads_ahead(&self, kind: MediaKind) -> bool {
        (self.shelf.as_ref()).is_none_or(|shelf| !shelf.dear.contains(&kind))
    }
    fn cover_at(&self, cover: &str, size: music::CoverSize) -> Option<String> {
        let sizes = self.shelf.as_ref().is_some_and(|s| s.sizes_covers);
        sizes.then(|| format!("{cover}?{size:?}"))
    }
    fn share_url(&self, kind: MediaKind, id: &str) -> Option<String> {
        let kind = format!("{kind:?}").to_lowercase();
        self.links
            .then(|| format!("https://sample.test/{kind}/{id}"))
    }
    async fn credits(&self, id: &str) -> Result<Vec<music::Credit>> {
        if id == "stalled" {
            std::future::pending::<()>().await;
        }
        self.kept(|shelf| shelf.credits.get(id))
    }
    async fn track_notes(&self, id: &str) -> Result<music::TrackNotes> {
        Ok(self.kept(|shelf| shelf.notes.get(id)).unwrap_or_default())
    }
    async fn followed_likers(&self, id: &str) -> Result<Vec<music::Contributor>> {
        Ok(self.kept(|shelf| shelf.likers.get(id)).unwrap_or_default())
    }
    async fn fans(&self, id: &str) -> Result<Option<music::Fans>> {
        if id == "hidden" {
            bail!("the fans of {id} are not shown");
        }
        Ok(self.kept(|shelf| shelf.fans.get(id)).ok())
    }
    async fn profile(&self) -> Result<UserProfile> {
        nothing!()
    }
    /// The tracks under `id`, as its top ones, its portrait, and the
    /// records its overview lists.
    async fn artist(&self, id: &str) -> Result<Artist> {
        self.write_down(|shelf| &shelf.read, format!("artist {id}"))?;
        Ok(Artist {
            cover_large: self.kept(|shelf| shelf.portraits.get(id)).ok(),
            biography: self.kept(|shelf| shelf.biographies.get(id)).ok(),
            top_tracks: self.tracks_under(id)?,
            albums: (self.kept(|shelf| shelf.overviews.get(id))).unwrap_or_default(),
            ..Default::default()
        })
    }
    async fn artist_catalogue(&self, id: &str, _known: &[Track]) -> Result<ArtistCatalogue> {
        if id == "down" {
            bail!("what fills in the page of {id} is down");
        }
        Ok((self.kept(|shelf| shelf.discographies.get(id))).unwrap_or_default())
    }
    async fn similar_artists(&self, id: &str) -> Result<Vec<SavedArtist>> {
        self.write_down(|shelf| &shelf.listed, format!("similar to {id}"))?;
        if id == "down" {
            bail!("the artists similar to {id} are down");
        }
        Ok((self.kept(|shelf| shelf.similar.get(id))).unwrap_or_default())
    }
    async fn artist_releases(&self, id: &str) -> Result<Option<music::Pages<Album>>> {
        let Some(pages) = self.kept(|shelf| shelf.singles.get(id)).ok() else {
            return Ok(None);
        };
        self.write_down(|shelf| &shelf.listed, format!("singles of {id}"))?;
        Ok(Some(paged(pages, id == "cut")))
    }
    async fn artist_tracks(&self, id: &str) -> Result<Vec<Track>> {
        self.listed("the artist's tracks");
        self.tracks_under(id)
    }
    async fn all_artist_tracks(&self, id: &str) -> Result<Vec<Track>> {
        self.listed("every song of the artist");
        self.tracks_under(id)
    }
    async fn artist_profile(&self, _id: &str) -> Result<ArtistProfile> {
        nothing!()
    }
    async fn artist_images(&self, wanted: Vec<String>) -> Result<HashMap<String, String>> {
        let Some(known) = self
            .shelf
            .as_ref()
            .map(|s| &s.portraits)
            .filter(|p| !p.is_empty())
        else {
            nothing!()
        };
        let portrait = |id: String| known.get(&id).cloned().map(|p| (id, p));
        Ok(wanted.into_iter().filter_map(portrait).collect())
    }
    async fn saved_tracks(&self) -> Result<Vec<Track>> {
        self.listed("the stars");
        if self.shelf.as_ref().is_some_and(|s| s.stars_refused) {
            return Err(music::SignInFailure(music::SignInProblem::Credentials).into());
        }
        match self.shelf.as_ref().and_then(|s| s.saved_tracks.clone()) {
            Some(tracks) => Ok(tracks),
            None => nothing!(),
        }
    }
    async fn all_tracks(&self) -> Result<Vec<Track>> {
        // A service answers after a wait: this turn lets a listing asked
        // for at the same time start before this one is done.
        tokio::task::yield_now().await;
        self.listed("every track");
        match self.shelf.as_ref().and_then(|s| s.all_tracks.clone()) {
            Some(tracks) => Ok(tracks.into_iter().map(|t| self.tagged(t)).collect()),
            None => nothing!(),
        }
    }
    async fn set_track_saved(&self, id: &str, saved: bool) -> Result<()> {
        self.note(format!("{id} saved: {saved}"))
    }
    async fn track(&self, id: &str) -> Result<Track> {
        self.taken()?;
        // Read in the order of the ids they are held under, so a track
        // held twice answers the same way on every run.
        let held = self.shelf.as_ref().and_then(|shelf| {
            let mut lists: Vec<_> = shelf.tracks.iter().collect();
            lists.sort_by_key(|(under, _)| *under);
            let every = lists.into_iter().flat_map(|(_, tracks)| tracks);
            let mut every = every.chain(shelf.all_tracks.iter().flatten());
            every.find(|track| track.has_id(id)).cloned()
        });
        match held {
            Some(track) => Ok(self.tagged(track)),
            None => nothing!(),
        }
    }
    async fn report(&self, id: &str, report: Report, at: Duration) -> Result<()> {
        self.hear(format!("{id} {report:?} at {}s", at.as_secs()))
    }
    async fn recently_played_page(&self, from: Option<&str>) -> Result<music::Plays> {
        self.taken()?;
        let shelf = self.shelf.as_deref();
        let down = Some("down".to_owned());
        if from == Some("down") || shelf.is_some_and(|s| s.account_plays.contains_key(&down)) {
            bail!("the service is down");
        }
        let page = shelf.and_then(|s| s.account_plays.get(&from.map(str::to_owned)));
        Ok(page.cloned().unwrap_or_default())
    }
    async fn played(&self, id: &str, _: SystemTime) -> Result<()> {
        if id == "stalled" {
            std::future::pending::<()>().await;
        }
        self.hear(format!("{id} played"))
    }
    async fn report_play(&self, id: &str, from: Option<music::PlayedFrom<'_>>) -> Result<()> {
        let from = match from {
            Some(music::PlayedFrom::Playlist(p)) => format!(" from {p}"),
            Some(music::PlayedFrom::Station(s)) => format!(" from station {s}"),
            None => String::new(),
        };
        self.hear(format!("{id} began{from}"))
    }
    async fn streamed(&self, s: music::Stream) -> Result<()> {
        use music::connect::Collection::{Album, Playlist};
        let (id, played) = (s.track_id, s.played.as_secs());
        let from = match s.context {
            Some(Album(id) | Playlist(id)) => format!(" from {id}"),
            _ => String::new(),
        };
        self.hear(format!(
            "{id} streamed {played}s, {:?} to {:?}{from}",
            s.began, s.stopped
        ))
    }
    /// With the covers given since, as a service keeps them.
    async fn playlists(&self) -> Result<Vec<Playlist>> {
        let Some(shelf) = &self.shelf else { nothing!() };
        let covers = shelf.covers.lock().map(|c| c.clone()).unwrap_or_default();
        let covered = |mut p: Playlist| {
            if let Some(cover) = covers.get(&p.id.to_string()) {
                p.cover.clone_from(cover);
            }
            p
        };
        Ok(shelf.playlists.iter().cloned().map(covered).collect())
    }
    async fn create_playlist(&self, name: &str) -> Result<String> {
        self.note(format!("create {name}"))
            .map(|()| name.to_owned())
    }
    async fn rename_playlist(&self, id: &str, name: &str) -> Result<()> {
        self.note(format!("rename {id} to {name}"))
    }
    async fn delete_playlist(&self, id: &str) -> Result<()> {
        self.note(format!("delete {id}"))
    }
    async fn remove_playlist_from_library(&self, id: &str) -> Result<()> {
        self.note(format!("playlist {id} saved: false"))
    }
    async fn add_playlist_to_library(&self, id: &str) -> Result<()> {
        self.note(format!("playlist {id} saved: true"))
    }
    async fn add_track_to_playlist(&self, playlist: &str, track: &str) -> Result<()> {
        self.note(format!("add {track} to {playlist}"))
    }
    /// The track "slow" takes a moment to add, as a service far away, and
    /// "stuck" is refused.
    async fn add_tracks_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        if tracks.iter().any(|track| track == "slow") {
            tokio::task::yield_now().await;
        }
        if tracks.iter().any(|track| track == "stuck") {
            bail!("the service refused stuck");
        }
        self.note(format!("add {} to {playlist}", tracks.join(" ")))
    }
    async fn remove_track_from_playlist(&self, _: &str, _: &str) -> Result<()> {
        nothing!()
    }
    async fn remove_tracks_from_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        self.note(format!("remove {} from {playlist}", tracks.join(" ")))
    }
    async fn saved_albums(&self) -> Result<Vec<Album>> {
        self.taken()?;
        match self.shelf.as_ref().and_then(|s| s.saved_albums.as_ref()) {
            Some(held) => Ok(now(held)),
            None => nothing!(),
        }
    }
    async fn all_albums(&self) -> Result<Vec<Album>> {
        match &self.shelf {
            Some(shelf) => Ok(shelf.all_albums.clone()),
            None => nothing!(),
        }
    }
    async fn set_album_saved(&self, id: &str, saved: bool) -> Result<()> {
        let starred = self
            .shelf
            .as_ref()
            .filter(|s| !s.lags)
            .and_then(|s| s.saved_albums.as_ref());
        if let Some(Ok(mut held)) = starred.map(|held| held.lock()) {
            held.retain(|album| album.id.as_str() != id);
            if saved {
                held.push(Album {
                    id: music::ItemId::provider(id),
                    ..Default::default()
                });
            }
        }
        self.note(format!("album {id} saved: {saved}"))
    }
    async fn saved_artists(&self) -> Result<Vec<SavedArtist>> {
        match &self.shelf {
            Some(shelf) => Ok(now(&shelf.saved_artists)),
            None => nothing!(),
        }
    }
    async fn all_artists(&self) -> Result<Vec<SavedArtist>> {
        match &self.shelf {
            Some(shelf) => Ok(shelf.all_artists.clone()),
            None => nothing!(),
        }
    }
    async fn set_artist_saved(&self, id: &str, saved: bool) -> Result<()> {
        self.keep_artist(id, saved);
        self.note(format!("{id} followed: {saved}"))
    }
    async fn album(&self, id: &str) -> Result<AlbumDetail> {
        self.write_down(|shelf| &shelf.read, format!("album {id}"))?;
        if id == "stalled" {
            std::future::pending::<()>().await;
        }
        let tracks = self.tracks_under(id)?;
        let album = self.shelf.as_ref().and_then(|s| s.albums.get(id).cloned());
        Ok(AlbumDetail {
            album: album.unwrap_or_default(),
            tracks,
            ..Default::default()
        })
    }
    async fn album_tracks(&self, id: &str) -> Result<Vec<Track>> {
        self.tracks_under(id)
    }
    async fn album_catalogue(&self, id: &str, by: Option<&str>) -> Result<music::AlbumCatalogue> {
        let asked = by.map_or_else(|| id.to_owned(), |artist| format!("{id} by {artist}"));
        self.write_down(|shelf| &shelf.rails_asked, asked)?;
        if id == "down" {
            bail!("the service is down");
        }
        let rail = self.shelf.as_ref().and_then(|s| s.rails.get(id).cloned());
        Ok(rail.unwrap_or_default())
    }
    /// The tracks of `playlist_tracks`, each account that added one named
    /// Sam.
    async fn playlist(&self, id: &str) -> Result<PlaylistDetail> {
        let mut tracks = self.playlist_tracks(id).await?;
        for track in &mut tracks {
            let named = track.meta.added_by.as_deref().cloned().map(|by| {
                let name = "Sam".into();
                Arc::new(music::Contributor { name, ..by })
            });
            track.meta.edit(|meta| meta.added_by = named);
        }
        Ok(PlaylistDetail {
            tracks,
            ..Default::default()
        })
    }
    /// The playlist "slow" takes a moment to read, as a service far away,
    /// and "stalled" never answers.
    async fn playlist_tracks(&self, id: &str) -> Result<Vec<Track>> {
        self.write_down(|shelf| &shelf.read, format!("playlist {id}"))?;
        match id {
            "slow" => tokio::task::yield_now().await,
            "stalled" => std::future::pending::<()>().await,
            _ => {}
        }
        self.tracks_under(id)
    }
    async fn playlist_covers(&self, _: &str, _: usize) -> Result<Vec<String>> {
        nothing!()
    }
    /// Every track, whatever was asked, where the library is all of them;
    /// asked for "refused", the service no longer takes the session.
    async fn search(&self, query: &str) -> Result<Vec<Track>> {
        self.taken()?;
        if query == "refused" {
            return Err(music::SignInFailure(music::SignInProblem::Credentials).into());
        }
        let Some(all) = self.shelf.as_ref().and_then(|s| s.all_tracks.clone()) else {
            nothing!()
        };
        Ok(all)
    }
    /// Every playlist, whatever was asked.
    async fn search_playlists(&self, _: &str) -> Result<Vec<Playlist>> {
        Ok(self.on_shelf(|s| &s.playlists))
    }
    /// Every artist the service holds, whatever was asked.
    async fn search_artists(&self, _: &str) -> Result<Vec<SavedArtist>> {
        Ok(self.on_shelf(|s| &s.all_artists))
    }
    /// Every album, whatever was asked, but never for "stalled", as a
    /// service that hangs.
    async fn search_albums(&self, query: &str) -> Result<Vec<Album>> {
        if query == "stalled" {
            std::future::pending::<()>().await;
        }
        Ok(self.on_shelf(|s| &s.all_albums))
    }
    /// Each kind as it lands, as any service answers, but for "down", which
    /// fails for all of them.
    async fn search_with_preview(
        &self,
        query: &str,
        preview: tokio::sync::mpsc::Sender<music::SearchPart>,
    ) -> music::Found {
        if query == "down" {
            return music::Found::failed(anyhow::anyhow!("the search is down"));
        }
        music::Found::streamed(
            self.search(query),
            self.search_albums(query),
            self.search_playlists(query),
            self.search_artists(query),
            &preview,
        )
        .await
    }
    /// Every track as quick picks, where the library is all of them, as a
    /// folder of music draws them.
    async fn home(&self) -> Result<music::HomeFeed> {
        self.taken()?;
        let all = self.shelf.as_ref().and_then(|s| s.all_tracks.clone());
        let sections = self.on_shelf(|s| &s.feed);
        if sections.iter().any(|section| section.title == "down") {
            bail!("the home page is down");
        }
        Ok(music::HomeFeed {
            quick_picks: all,
            listen_again: self.on_shelf(|s| &s.listened),
            sections,
        })
    }
    async fn genres(&self) -> Result<Vec<music::Genre>> {
        self.taken()?;
        let genres = self.on_shelf(|s| &s.genres);
        if genres.iter().any(|genre| genre.name == "down") {
            bail!("the genres are down");
        }
        Ok(genres)
    }
}

#[async_trait]
impl EditorsPicks for Sample {
    async fn editors_picks(&self) -> Result<music::GenreDetail> {
        self.taken()?;
        self.listed("the editors' picks");
        match self.shelf.as_ref().and_then(|s| s.picks.clone()) {
            Some(page) if page.name != "down" => Ok(page),
            _ => bail!("the editors' picks are down"),
        }
    }
}

#[async_trait]
impl ShelfPages for Sample {
    async fn shelf_page(&self, shelf: &str) -> Result<music::GenreDetail> {
        self.listed(&format!("shelf {shelf}"));
        let shelves = self.shelf.as_ref().and_then(|s| s.shelves.as_ref());
        match shelves.and_then(|pages| pages.get(shelf)) {
            Some(page) => Ok(page.clone()),
            None => bail!("the service has no page for this shelf"),
        }
    }
}

#[async_trait]
impl Radio for Sample {
    /// The stretches under "radio of {track}".
    async fn track_radio(
        &self,
        id: &str,
        from: Option<&str>,
    ) -> Result<(Vec<Track>, Option<String>)> {
        self.stretch_of(&format!("radio of {id}"), from)
    }
}

#[async_trait]
impl Stations for Sample {
    async fn station(&self, id: &str) -> Result<music::Station> {
        anyhow::bail!("no station {id} kept apart from its songs")
    }
    /// None for the station "mine", made for the listener alone.
    fn share_url(&self, id: &str) -> Option<String> {
        (id != "mine").then(|| format!("https://sample.test/station/{id}"))
    }
    async fn stretch(&self, id: &str, from: Option<&str>) -> Result<(Vec<Track>, Option<String>)> {
        self.stretch_of(&format!("station {id}"), from)
    }
}

impl Sample {
    /// The stretch of the station `name` that `from` points at: the
    /// shelf's tracks under `name`, then "{name} {n}" from the second
    /// stretch on, each answering with the next where the shelf has one.
    /// Each is written down in `listed` under its name; a stretch not on
    /// the shelf is refused.
    fn stretch_of(&self, name: &str, from: Option<&str>) -> Result<(Vec<Track>, Option<String>)> {
        let stretch = |n: usize| match n {
            1 => name.to_owned(),
            n => format!("{name} {n}"),
        };
        let n = from.and_then(|from| from.parse().ok()).unwrap_or(1);
        self.write_down(|shelf| &shelf.listed, stretch(n))?;
        let tracks = self.tracks_under(&stretch(n))?;
        let shelf = self.shelf.as_ref();
        let more = shelf.is_some_and(|s| s.tracks.contains_key(&stretch(n + 1)));
        Ok((tracks, more.then(|| (n + 1).to_string())))
    }
}

#[async_trait]
impl Profiles for Sample {
    async fn user(&self, id: &str) -> Result<music::UserDetail> {
        self.write_down(|shelf| &shelf.read, format!("account {id}"))?;
        self.kept(|shelf| shelf.accounts.get(id))
    }
}

#[async_trait]
impl Circles for Sample {
    async fn circle(
        &self,
        user_id: &str,
        circle: music::Circle,
    ) -> Result<music::Pages<music::Follower>> {
        let side = match circle {
            music::Circle::Followers => "followers",
            music::Circle::Following => "following",
        };
        let listing = format!("{user_id} {side}");
        self.write_down(|shelf| &shelf.listed, listing.clone())?;
        let pages = self.kept(|shelf| shelf.circles.get(&listing))?;
        Ok(paged(pages, user_id == "cut"))
    }
}

#[async_trait]
impl AccountFollows for Sample {
    async fn set_user_followed(&self, user_id: &str, followed: bool) -> Result<()> {
        let change = if followed { "follow" } else { "unfollow" };
        self.note(format!("{change} account {user_id}"))?;
        if user_id == "shut" {
            bail!("the service refused shut");
        }
        let account = self.shelf.as_ref().and_then(|s| s.accounts.get(user_id));
        if let Some(artist) = account.and_then(|account| account.artist.as_ref()) {
            self.keep_artist(artist.as_str(), followed);
        }
        Ok(())
    }
}

#[async_trait]
impl SongPages for Sample {
    async fn song_track(&self, id: &str) -> Result<Track> {
        self.kept(|shelf| shelf.song_pages.get(id))
    }
}

#[async_trait]
impl Waveforms for Sample {
    async fn waveform(&self, id: &str) -> Result<Option<Vec<f32>>> {
        self.kept(|shelf| shelf.waveforms.get(id)).map(Some)
    }
}

#[async_trait]
impl FileDeletion for Sample {
    async fn delete_track_file(&self, id: &str) -> Result<()> {
        let path = id.trim_start_matches(music::LOCAL_TRACK_PREFIX);
        if path.ends_with("locked.flac") {
            bail!("cannot delete {path}: permission denied");
        }
        self.note(format!("delete {id}"))
    }
}

#[async_trait]
impl PlaylistCovers for Sample {
    /// Notes "cover {playlist}: {cover}", the cover named after the
    /// playlist and the picture's size, or "off" for none.
    async fn edit_playlist_appearance(
        &self,
        id: &str,
        _: Option<&str>,
        image: Option<&[u8]>,
    ) -> Result<Option<String>> {
        let cover = image.map(|bytes| format!("file:///covers/{id}-{}.jpg", bytes.len()));
        self.note(format!("cover {id}: {}", cover.as_deref().unwrap_or("off")))?;
        if let Some(mut covers) = self.shelf.as_ref().and_then(|s| s.covers.lock().ok()) {
            covers.insert(id.to_owned(), cover.clone());
        }
        let unsaid = self.shelf.as_ref().is_some_and(|s| s.covers_unsaid);
        Ok(cover.filter(|_| !unsaid))
    }
}

#[async_trait]
impl NewReleases for Sample {
    async fn releases_since(
        &self,
        artist_ids: &[String],
        since: jiff::civil::Date,
        appearances: bool,
    ) -> Result<Vec<Result<(ArtistCatalogue, bool)>>> {
        let ids = artist_ids.join(",");
        let with = if appearances { " with appearances" } else { "" };
        self.write_down(
            |s| &s.listed,
            format!("releases of {ids} since {since}{with}"),
        )?;
        let kept = self.shelf.as_ref().and_then(|s| s.releases.as_ref());
        let answers: Vec<_> = artist_ids
            .iter()
            .map_while(|id| kept.and_then(|k| k.get(id)))
            .collect();
        if answers
            .iter()
            .any(|a| a.as_ref().is_err_and(|e| e == "down"))
        {
            // With a cause under it, as a service's own errors come.
            let reset = anyhow::anyhow!("connection reset");
            return Err(reset.context("the service is down"));
        }
        let before = |album: &music::Album| {
            let day = album.release_date.and_then(|d| d.full_day());
            day.is_some_and(|day| day < since)
        };
        let from_since = |(mut catalogue, older): (ArtistCatalogue, bool)| {
            let left_out = catalogue.albums.iter().any(before);
            catalogue.albums.retain(|a| !before(a));
            (catalogue, older || left_out)
        };
        Ok(answers
            .into_iter()
            .map(|a| {
                let why = |e: String| match e.as_str() {
                    "refused" => music::SignInFailure(music::SignInProblem::Credentials).into(),
                    _ => anyhow::Error::msg(e).context("cannot read the artist's releases"),
                };
                a.clone().map(from_since).map_err(why)
            })
            .collect())
    }
}

#[async_trait]
impl Pins for Sample {
    async fn set_pinned(
        &self,
        kind: music::PinTargetKind,
        id: &str,
        pinned: bool,
    ) -> Result<music::PinOutcome> {
        let change = if pinned { "pin" } else { "unpin" };
        self.note(format!("{change} {kind:?} {id}"))?;
        if let Some(answer) = pin_set_apart(id) {
            return answer;
        }
        let Some(Ok(mut kept)) = self
            .shelf
            .as_ref()
            .and_then(|s| s.pins.as_ref())
            .map(|p| p.lock())
        else {
            nothing!()
        };
        kept.retain(|pin| (pin.kind, pin.id.to_string()) != (kind, id.to_owned()));
        if pinned {
            let pin = music::PinTarget {
                id: music::ItemId::provider(id),
                name: id.to_owned(),
                subtitle: String::new(),
                cover: None,
                kind,
                pinned,
            };
            kept.insert(0, pin);
        }
        Ok(music::PinOutcome::Updated)
    }

    async fn pin_targets(&self) -> Result<Vec<music::PinTarget>> {
        self.held("the pins", |shelf| shelf.pins.as_ref())
    }

    // Never asked here: `set_pinned` answers for what it cannot pin.
    fn pins(&self, _: music::PinTargetKind, _: &str) -> bool {
        true
    }
}

/// The answer to a pin of an id the shelf's pins set apart, when `id` is
/// one of them.
fn pin_set_apart(id: &str) -> Option<Result<music::PinOutcome>> {
    let answer = match id {
        "outside" => music::PinOutcome::Outside,
        "full" => music::PinOutcome::LimitReached,
        "accepted" => music::PinOutcome::Accepted,
        "late" => music::PinOutcome::Updated,
        "refused" => {
            let refused = music::SignInFailure(music::SignInProblem::Credentials);
            return Some(Err(refused.into()));
        }
        _ => return None,
    };
    Some(Ok(answer))
}

#[async_trait]
impl FolderEdits for Sample {
    async fn create_folder(
        &self,
        name: &str,
        parent: Option<&music::ItemId>,
    ) -> Result<music::ItemId> {
        let at = parent.map_or("at the top".to_owned(), |p| format!("in {p}"));
        self.note(format!("create folder {name} {at}"))?;
        Ok(music::ItemId::provider(name))
    }

    async fn rename_folder(&self, folder: &music::ItemId, name: &str) -> Result<()> {
        self.note(format!("rename folder {folder} to {name}"))
    }

    async fn delete_folder(&self, folder: &music::ItemId) -> Result<()> {
        self.note(format!("delete folder {folder}"))
    }

    async fn move_to_folder(
        &self,
        entry: &music::Filed,
        folder: Option<&music::ItemId>,
    ) -> Result<()> {
        let moved = match entry {
            music::Filed::Playlist(id) if id.as_str() == "stuck" => {
                bail!("the service refused to move stuck")
            }
            music::Filed::Playlist(id) if id.as_str() == "expired" => {
                return Err(music::SignInFailure(music::SignInProblem::Credentials).into());
            }
            music::Filed::Playlist(id) => id.to_string(),
            music::Filed::Folder(id) => format!("folder {id}"),
        };
        let to = folder.map_or("to the top".to_owned(), |f| format!("into {f}"));
        self.note(format!("move {moved} {to}"))
    }

    fn files(&self, entry: &music::Filed) -> bool {
        !entry.id().as_str().starts_with("mix:")
    }
}

#[async_trait]
impl PlaylistFolders for Sample {
    async fn playlist_outline(&self) -> Result<Vec<music::OutlineEntry>> {
        self.held("the outline", |shelf| shelf.outline.as_ref())
    }
}

#[async_trait]
impl RadioStations for Sample {
    async fn radio_stations(&self) -> Result<Vec<RadioStation>> {
        let stations = self.held("the stations", |shelf| shelf.stations.as_ref())?;
        let named = |name: &str| stations.iter().any(|station| station.name == name);
        if named("down") {
            bail!("cannot load the radio stations");
        }
        if named("refused") {
            return Err(music::SignInFailure(music::SignInProblem::Credentials).into());
        }
        if named("stalled") {
            std::future::pending::<()>().await;
        }
        Ok(stations)
    }

    async fn add_radio_station(&self, draft: &StationDraft) -> Result<()> {
        self.note(format!("add station {}", described(draft)))?;
        self.keep_stations(|kept| {
            let id = (kept.len() + 1).to_string();
            kept.push(station(id, draft));
        });
        Ok(())
    }

    async fn edit_radio_station(&self, id: &str, draft: &StationDraft) -> Result<()> {
        self.note(format!("change station {id} to {}", described(draft)))?;
        self.keep_stations(|kept| {
            let changed = kept.iter_mut().filter(|s| s.id == id);
            changed.for_each(|s| *s = station(id.to_owned(), draft));
        });
        Ok(())
    }

    async fn remove_radio_station(&self, id: &str) -> Result<()> {
        self.note(format!("remove station {id}"))?;
        self.keep_stations(|kept| kept.retain(|s| s.id != id));
        Ok(())
    }
}

impl Sample {
    /// The playlist `id` as the server reads it, filled from the rules
    /// kept for it, if any.
    fn smart_of(&self, id: &str) -> Result<SmartPlaylist> {
        let Some(shelf) = &self.shelf else { nothing!() };
        let listed = shelf.playlists.iter().find(|p| p.id.to_string() == id);
        let kept = shelf.rules.as_ref().and_then(|r| r.lock().ok());
        Ok(SmartPlaylist {
            id: id.to_owned(),
            name: listed.map(|p| p.name.clone()).unwrap_or_default(),
            owned: listed.is_some_and(|p| p.owned),
            rules: kept.and_then(|kept| kept.get(id).cloned()),
            ..SmartPlaylist::default()
        })
    }

    fn keep_rules(&self, id: &str, rules: &SmartRules) {
        let kept = self.shelf.as_ref().and_then(|s| s.rules.as_ref());
        if let Some(Ok(mut kept)) = kept.map(|k| k.lock()) {
            kept.insert(id.to_owned(), rules.clone());
        }
    }
}

#[async_trait]
impl SmartPlaylists for Sample {
    async fn smart_playlist(&self, id: &str) -> Result<SmartPlaylist> {
        let asked = format!("rules of {id}");
        self.write_down(|shelf| &shelf.listed, asked.clone())?;
        let listed = self.shelf.as_ref().and_then(|s| s.listed.lock().ok());
        let times = listed.map_or(0, |all| all.iter().filter(|line| **line == asked).count());
        if id == "flaky" && times == 1 {
            bail!("the server is busy");
        }
        self.smart_of(id)
    }

    async fn create_smart_playlist(&self, name: &str, rules: &SmartRules) -> Result<String> {
        if name == "locked" {
            bail!("the server refused {name}");
        }
        self.note(format!("create smart {name}: {}", rules.to_wire()))?;
        let id = name.to_lowercase();
        self.keep_rules(&id, rules);
        Ok(id)
    }

    async fn update_smart_playlist(
        &self,
        id: &str,
        update: SmartPlaylistUpdate,
    ) -> Result<SmartPlaylist> {
        if id == "locked" {
            bail!("the server refused {id}");
        }
        self.note(format!("update {id}: {}", update.to_wire()))?;
        if let Some(rules) = &update.rules {
            self.keep_rules(id, rules);
        }
        self.smart_of(id)
    }

    fn vocabulary(&self) -> RuleVocabulary {
        let converts = self.shelf.as_ref().is_some_and(|s| s.converts);
        RuleVocabulary {
            converts,
            ..RuleVocabulary::NAVIDROME
        }
    }
}

#[async_trait]
impl SkipSegments for Sample {
    async fn skip_segments(&self, id: &str) -> Result<Vec<SkipSegment>> {
        self.write_down(|shelf| &shelf.listed, format!("sections of {id}"))?;
        let marked = self.shelf.as_ref().and_then(|s| s.segments.get(id));
        Ok(marked.cloned().unwrap_or_default())
    }
}

#[async_trait]
impl Comments for Sample {
    async fn comments(&self, track: &Track) -> Result<music::Pages<music::Comment>> {
        let id = track.provider_id().unwrap_or_default();
        self.write_down(|shelf| &shelf.listed, format!("comments on {id}"))?;
        if id == "unreachable" {
            bail!("no answer");
        }
        if id == "unreadable" {
            return Ok(paged(Vec::new(), true));
        }
        let pages = self.shelf.as_ref().and_then(|s| s.comments.clone());
        Ok(paged(pages.unwrap_or_default(), false))
    }

    async fn timed_comments(&self, _track: &Track) -> Result<Option<Vec<music::Comment>>> {
        let pinned = self.shelf.as_ref().map(|shelf| shelf.pinned.clone());
        match pinned.filter(|pinned| !pinned.is_empty()) {
            Some(pinned) => Ok(Some(pinned)),
            None => bail!("no answer"),
        }
    }

    async fn comment_replies(
        &self,
        track_id: &str,
        thread: &str,
    ) -> Result<music::Pages<music::Comment>> {
        let asked = format!("replies to {thread} on {track_id}");
        self.write_down(|shelf| &shelf.listed, asked)?;
        if thread == "unreachable" {
            bail!("no answer");
        }
        let pages = self.shelf.as_ref().and_then(|s| s.replies.get(thread));
        Ok(paged(pages.cloned().unwrap_or_default(), thread == "cut"))
    }
}

/// `pages` as a provider hands them out: one after the other, then closed,
/// or `cut` off by a failure.
fn paged<T: Send + 'static>(pages: Vec<Vec<T>>, cut: bool) -> music::Pages<T> {
    let (tx, rx) = tokio::sync::mpsc::channel(pages.len() + 1);
    for items in pages {
        let _ = tx.try_send(Ok(music::Page { total: None, items }));
    }
    if cut {
        let _ = tx.try_send(Err(anyhow::anyhow!("cut off")));
    }
    rx
}

#[async_trait]
impl AiMarks for Sample {
    async fn made_by_ai(&self, tracks: &[Track]) -> Result<Vec<TrackId>> {
        let ids: Vec<&TrackId> = tracks.iter().filter_map(|t| t.id.as_ref()).collect();
        let asked: Vec<String> = ids.iter().map(ToString::to_string).collect();
        let line = format!("marks of {}", asked.join(", "));
        self.write_down(|shelf| &shelf.listed, line)?;
        if asked.iter().any(|id| id == "stalled") {
            std::future::pending::<()>().await;
        }
        let marked = self.shelf.as_ref().and_then(|s| s.marked.as_ref());
        let marked = |id: &TrackId| marked.is_some_and(|m| m.iter().any(|m| *id == *m.as_str()));
        Ok(ids.into_iter().filter(|id| marked(id)).cloned().collect())
    }
}

#[async_trait]
impl TagEditing for Sample {
    /// What the track is listed with.
    async fn track_tags(&self, id: &str) -> Result<TrackTags> {
        let Some(shelf) = &self.shelf else { nothing!() };
        let Some(track) = shelf.all_tracks.iter().flatten().find(|t| t.has_id(id)) else {
            nothing!()
        };
        Ok(TrackTags {
            title: track.name.clone(),
            artists: track.artists.split(", ").map(str::to_owned).collect(),
            album: track.album.to_string(),
            ..Default::default()
        })
    }

    async fn set_track_tags(
        &self,
        id: &str,
        tags: TrackTags,
        cover: music::features::CoverChange,
        keep_dates: bool,
    ) -> Result<()> {
        let path = id.trim_start_matches(music::LOCAL_TRACK_PREFIX);
        if path.ends_with("locked.flac") {
            bail!("cannot write {path}: permission denied");
        }
        let dates = if keep_dates { ", dates kept" } else { "" };
        let cover = match cover {
            music::features::CoverChange::Keep => "",
            _ => ", another cover",
        };
        self.note(format!("tags {id}: {}{dates}{cover}", tags.title))?;
        if let Some(shelf) = &self.shelf {
            let mut kept = shelf.tags.lock().unwrap_or_else(|e| e.into_inner());
            kept.insert(id.to_owned(), tags);
        }
        Ok(())
    }

    async fn embedded_track_cover(&self, _id: &str) -> Result<Option<String>> {
        Ok(None)
    }
}

#[async_trait]
impl PlaylistFiles for Sample {
    async fn import_playlist(&self, path: &std::path::Path) -> Result<music::ImportedPlaylist> {
        self.note(format!("import {}", path.display()))?;
        let stem = path.file_stem().unwrap_or_default();
        let name = stem.to_string_lossy().into_owned();
        let (found, skipped) = match name.as_str() {
            "none" => (0, 1),
            "empty" => (0, 0),
            "all" => (2, 0),
            _ => (2, 1),
        };
        let playlist = (found > 0).then(|| Playlist {
            id: music::ItemId::read(&name),
            name: name.clone(),
            owned: true,
            track_count: found,
            ..Default::default()
        });
        Ok(music::ImportedPlaylist {
            playlist,
            name,
            skipped,
        })
    }
    async fn export_playlist(&self, id: &str, path: &std::path::Path) -> Result<()> {
        self.note(format!("export {id} to {}", path.display()))
    }
}

#[async_trait]
impl PlaylistOrder for Sample {
    async fn reorder_playlist(&self, id: &str, seen: &[String], wanted: &[String]) -> Result<()> {
        let (seen, wanted) = (seen.join(" "), wanted.join(" "));
        self.note(format!("reorder {id} from {seen} to {wanted}"))
    }
}

#[async_trait]
impl ServerShares for Sample {
    async fn server_share(&self, kind: MediaKind, id: &str) -> Result<String> {
        let kind = format!("{kind:?}").to_lowercase();
        Ok(format!("https://server.test/share/{kind}/{id}"))
    }
}

#[async_trait]
impl PlaylistVisibility for Sample {
    async fn set_playlist_public(&self, id: &str, public: bool) -> Result<()> {
        self.note(format!("{id} public: {public}"))
    }
}

/// An engine that plays nothing and says nothing.
impl PlaybackFactory for Sample {
    fn start(&self, _: PlaybackConfig) -> (Box<dyn Player>, Box<dyn PlaybackEvents>) {
        (Box::new(Sample::default()), Box::new(Sample::default()))
    }
}

impl Player for Sample {
    fn load(&self, _: &TrackId, _: Duration, _: bool) -> Result<()> {
        nothing!()
    }
    fn load_paused_at(&self, _: &TrackId, _: Duration) -> Result<()> {
        nothing!()
    }
    fn preload(&self, _: &TrackId, _: bool) -> Result<()> {
        nothing!()
    }
    fn play(&self) {}
    fn pause(&self) {}
    fn seek(&self, _: Duration) {}
    fn set_gain(&self, _: f32) {}
}

#[async_trait]
impl PlaybackEvents for Sample {
    async fn next(&mut self) -> Option<PlaybackEvent> {
        None
    }
}
