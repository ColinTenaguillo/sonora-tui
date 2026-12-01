//! A service with nothing behind it, for tests and examples: it signs in
//! to no account, every request fails, and nothing touches the network --
//! but for the little a test puts on its [`Shelf`].

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Result};
use async_trait::async_trait;
use music::{
    Album, AlbumDetail, Artist, ArtistProfile, Capabilities, InputSource, MediaKind, MusicApi,
    MusicProvider, PlaybackConfig, PlaybackEvent, PlaybackEvents, PlaybackFactory, Player,
    Playlist, PlaylistDetail, PromptSink, ProviderSession, SavedArtist, Shape, SignIn, Track,
    UserProfile,
};

#[derive(Default)]
pub(super) struct Sample {
    shelf: Option<Arc<Shelf>>,
}

/// What a sample session holds once a test puts it there: the account's
/// playlists, tracks under an album's or a playlist's id, and every
/// playlist edit it was asked for, in order, written down as "create
/// {name}", "add {track} to {playlist}" -- each track a call sends, apart
/// by spaces -- "rename {playlist} to {name}", "delete {playlist}" or
/// "{playlist} public: {bool}". The rest fails as it does without one.
#[doc(hidden)]
#[derive(Default)]
pub struct Shelf {
    pub playlists: Vec<Playlist>,
    pub tracks: HashMap<String, Vec<Track>>,
    pub edits: std::sync::Mutex<Vec<String>>,
}

/// What every request answers with.
macro_rules! nothing {
    () => {
        bail!("a sample session has no service behind it")
    };
}

impl Sample {
    pub(super) fn session() -> ProviderSession {
        Self::on(None)
    }

    pub(super) fn shelved(shelf: Arc<Shelf>) -> ProviderSession {
        Self::on(Some(shelf))
    }

    fn on(shelf: Option<Arc<Shelf>>) -> ProviderSession {
        ProviderSession {
            profile: UserProfile::default(),
            api: Arc::new(Sample { shelf }),
            playback: Arc::new(Sample::default()),
            shape: Shape::Saved,
            authenticated: true,
            // Everything offered, nothing done; the order of a playlist
            // too, which `ALL` leaves to each provider to turn on.
            capabilities: Capabilities {
                playlist_order: true,
                ..Capabilities::ALL
            },
        }
    }
}

impl Sample {
    fn tracks_under(&self, id: &str) -> Result<Vec<Track>> {
        match self.shelf.as_ref().and_then(|shelf| shelf.tracks.get(id)) {
            Some(tracks) => Ok(tracks.clone()),
            None => nothing!(),
        }
    }

    fn note(&self, edit: String) -> Result<()> {
        let Some(shelf) = &self.shelf else { nothing!() };
        if let Ok(mut edits) = shelf.edits.lock() {
            edits.push(edit);
        }
        Ok(())
    }
}

impl super::Provider for Sample {}

#[async_trait]
impl MusicProvider for Sample {
    fn name(&self) -> &'static str {
        "Sample"
    }
    fn slug(&self) -> &'static str {
        "sample"
    }
    fn sign_in_options(&self) -> Vec<SignIn> {
        vec![SignIn::Default]
    }
    fn stored(&self) -> bool {
        false
    }
    async fn restore(&self) -> Result<Option<ProviderSession>> {
        Ok(None)
    }
    async fn sign_in(&self, _: SignIn, _: PromptSink, _: InputSource) -> Result<ProviderSession> {
        nothing!()
    }
    fn sign_out(&self) {}
}

#[async_trait]
impl MusicApi for Sample {
    fn share_url(&self, _: MediaKind, _: &str) -> Option<String> {
        None
    }
    async fn profile(&self) -> Result<UserProfile> {
        nothing!()
    }
    async fn artist(&self, _: &str) -> Result<Artist> {
        nothing!()
    }
    async fn artist_profile(&self, _: &str) -> Result<ArtistProfile> {
        nothing!()
    }
    async fn artist_images(&self, _: Vec<String>) -> Result<HashMap<String, String>> {
        nothing!()
    }
    async fn saved_tracks(&self) -> Result<Vec<Track>> {
        nothing!()
    }
    async fn set_track_saved(&self, _: &str, _: bool) -> Result<()> {
        nothing!()
    }
    async fn track(&self, _: &str) -> Result<Track> {
        nothing!()
    }
    async fn playlists(&self) -> Result<Vec<Playlist>> {
        match &self.shelf {
            Some(shelf) => Ok(shelf.playlists.clone()),
            None => nothing!(),
        }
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
    async fn remove_playlist_from_library(&self, _: &str) -> Result<()> {
        nothing!()
    }
    async fn add_playlist_to_library(&self, _: &str) -> Result<()> {
        nothing!()
    }
    async fn set_playlist_public(&self, id: &str, public: bool) -> Result<()> {
        self.note(format!("{id} public: {public}"))
    }
    async fn add_track_to_playlist(&self, playlist: &str, track: &str) -> Result<()> {
        self.note(format!("add {track} to {playlist}"))
    }
    async fn add_tracks_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        self.note(format!("add {} to {playlist}", tracks.join(" ")))
    }
    async fn remove_track_from_playlist(&self, _: &str, _: &str) -> Result<()> {
        nothing!()
    }
    async fn saved_albums(&self) -> Result<Vec<Album>> {
        nothing!()
    }
    async fn set_album_saved(&self, _: &str, _: bool) -> Result<()> {
        nothing!()
    }
    async fn saved_artists(&self) -> Result<Vec<SavedArtist>> {
        nothing!()
    }
    async fn set_artist_saved(&self, _: &str, _: bool) -> Result<()> {
        nothing!()
    }
    async fn album(&self, _: &str) -> Result<AlbumDetail> {
        nothing!()
    }
    async fn album_tracks(&self, id: &str) -> Result<Vec<Track>> {
        self.tracks_under(id)
    }
    async fn playlist(&self, _: &str) -> Result<PlaylistDetail> {
        nothing!()
    }
    async fn playlist_tracks(&self, id: &str) -> Result<Vec<Track>> {
        self.tracks_under(id)
    }
    async fn playlist_covers(&self, _: &str, _: usize) -> Result<Vec<String>> {
        nothing!()
    }
    async fn track_radio(&self, _: &str, _: Option<&str>) -> Result<(Vec<Track>, Option<String>)> {
        nothing!()
    }
    async fn search(&self, _: &str) -> Result<Vec<Track>> {
        nothing!()
    }
}

/// An engine that plays nothing and says nothing.
impl PlaybackFactory for Sample {
    fn start(&self, _: PlaybackConfig) -> (Box<dyn Player>, Box<dyn PlaybackEvents>) {
        (Box::new(Sample::default()), Box::new(Sample::default()))
    }
}

impl Player for Sample {
    fn load(&self, _: &str, _: Duration, _: bool) -> Result<()> {
        nothing!()
    }
    fn load_paused_at(&self, _: &str, _: Duration) -> Result<()> {
        nothing!()
    }
    fn preload(&self, _: &str, _: bool) -> Result<()> {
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
