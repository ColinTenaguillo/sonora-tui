//! The queue as the service's own player was told of it, for the account's
//! other apps to show: Spotify's, where Soloist plays for this one.

use crate::playback::Shared;

#[derive(Debug, Default)]
pub struct Sharing {
    told: Shared,
}

impl Sharing {
    /// What to tell the player, where `now` is not what it was told last.
    pub fn tell(&mut self, now: Shared) -> Option<Shared> {
        if self.told == now {
            return None;
        }
        self.told = now.clone();
        Some(now)
    }
}
