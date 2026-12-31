//! What YouTube Music has that sonora's client has no word for yet: the
//! full size of a video's still.
//!
//! sonora names it from the address alone, for whoever asks its provider,
//! but not through `MusicApi::cover_at` as for the other services. The day
//! it does, this file goes, with its line in `extras_for`.

use super::Extras;

pub(super) struct YouTubeExtras;

impl Extras for YouTubeExtras {
    /// No edge is too long for it: a still is then named at its largest,
    /// and a picture on Google's own server, only ever named smaller, not
    /// at all.
    fn larger_cover(&self, cover: &str) -> Option<String> {
        youtube::YouTubeProvider::thumbnail_at(cover, u32::MAX)
    }
}
