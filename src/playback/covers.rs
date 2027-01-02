//! What signs in to the servers the covers of the history and of the queue
//! are on, kept out of the files of both.
//!
//! The address of a cover on a Subsonic or Plex server is a request with the
//! listener's sign-in in it. The files hold it without, as Sonora's history
//! does, and the sign-ins lie beside the account's own, in the file Sonora
//! keeps them in, and go with it.

use music::cover::signed::{blank, Covers};

use crate::domain::Track;

/// The sign-ins of the covers, by server. Kept in memory alone by default,
/// so a test writes none down.
pub struct CoverKeys(Covers);

impl Default for CoverKeys {
    fn default() -> Self {
        Self(Covers::in_memory())
    }
}

/// None of what it holds goes in a log.
impl std::fmt::Debug for CoverKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CoverKeys")
    }
}

/// The service whose server the `cover` is on, by its slug, where its
/// address signs in to it. One another listener picked is no sign-in of
/// this one's, and is left as it came.
fn service(cover: &str) -> Option<&'static str> {
    if crate::listening::picked(cover) {
        return None;
    }
    let subsonic = cover.contains("/rest/getCoverArt?").then_some("subsonic");
    subsonic.or_else(|| cover.contains("X-Plex-Token=").then_some("plex"))
}

/// Whether the address of the `cover` holds what signs in to its server.
pub(super) fn signs_in(cover: &str) -> bool {
    service(cover).is_some() && blank(cover) != cover
}

impl CoverKeys {
    /// Those of this listener, each beside the sign-in of its account.
    /// `kept` says of each service, by its slug, whether there is one: a file
    /// an earlier version left teaches nothing of a server signed out of.
    pub fn kept(kept: impl IntoIterator<Item = (&'static str, bool)>) -> Self {
        Self(Covers::new()).signed_in(kept)
    }

    pub(super) fn signed_in(self, kept: impl IntoIterator<Item = (&'static str, bool)>) -> Self {
        for (slug, _) in kept.into_iter().filter(|(_, kept)| !kept) {
            self.forget(slug);
        }
        self
    }

    /// The account of the service `slug` is signed in to.
    pub fn open(&self, slug: &str) {
        self.0.open(slug);
    }

    /// It was signed out of: what signed its covers goes with it.
    pub fn forget(&self, slug: &str) {
        self.0.forget(slug);
    }

    /// The `cover` as a file holds it. What signs it is learned where its
    /// server had none, or where it is the `newest`: each sign-in makes its
    /// own, and an old one may no longer be let in.
    pub(super) fn bare(&self, cover: &str, newest: bool) -> String {
        let bare = blank(cover);
        if let Some(slug) = service(cover).filter(|_| signs_in(cover)) {
            if newest || self.0.signed(slug, &bare).is_none() {
                self.0.bare(slug, cover);
            }
        }
        bare
    }

    /// Learns what signs the covers of the server `track` was just read
    /// from.
    pub fn learn(&self, track: &Track) {
        if let Some(cover) = &track.cover {
            self.bare(cover, true);
        }
    }

    /// Takes the cover of `track` from it where the service `slug` signs it,
    /// its address kept aside without what does.
    pub fn put_aside(&self, slug: &str, track: &mut Track) {
        let signed = track.cover.take_if(|cover| service(cover) == Some(slug));
        track.unsigned_cover = signed
            .map(|cover| blank(&cover))
            .or(track.unsigned_cover.take());
    }

    /// Whether the cover of `track` is aside until what signs it in to the
    /// service `slug` is known.
    pub fn lacks(&self, slug: &str, track: &Track) -> bool {
        track.unsigned_cover.as_deref().and_then(service) == Some(slug)
    }

    /// Gives the cover of `track` back what signs it where it has none, or
    /// puts it aside while that is not known.
    pub fn sign(&self, track: &mut Track) {
        let blanked = |cover: &mut String| service(cover).is_some() && !signs_in(cover);
        let aside = track.unsigned_cover.take();
        let Some(bare) = aside.or_else(|| track.cover.take_if(blanked)) else {
            return;
        };
        track.cover = service(&bare).and_then(|slug| self.0.signed(slug, &bare));
        if track.cover.is_none() {
            track.unsigned_cover = Some(bare);
        }
    }
}
