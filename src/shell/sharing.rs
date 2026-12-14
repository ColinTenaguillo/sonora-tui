//! The queue as the service's own player was told of it, for the account's
//! other apps to show: Spotify's, where Soloist plays for this one.

use music::connect::{Collection, QueueWindow};

use crate::domain::Track;
use crate::playback::Shared;
use crate::shell::RequestId;

#[derive(Debug, Default)]
pub struct Sharing {
    told: Shared,
    /// What another app asked for last, while it is being read, and the
    /// queue it was asked of.
    asked: Option<(RequestId, Shared)>,
}

/// What another app started, as read from the service.
#[derive(Debug, Clone)]
pub struct Started {
    pub tracks: Vec<Track>,
    /// Where the one started is among them.
    pub at: usize,
    /// The collection `tracks` is the whole of, in its order.
    pub origin: Option<Collection>,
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

    /// The queue as the other apps know it.
    pub fn told(&self) -> &QueueWindow {
        &self.told.queue
    }

    /// `request` reads what another app asked of the queue as it is told
    /// of now, in place of what was asked before.
    pub fn ask(&mut self, request: RequestId) {
        self.asked = Some((request, self.told.clone()));
    }

    /// Whether the order `request` read may still be given: nothing was
    /// asked for since, and the queue is the one it was asked of. An edit
    /// made of an older one would undo what changed here meanwhile.
    pub fn edits(&mut self, request: RequestId) -> bool {
        self.answered(request)
            .is_some_and(|of| of.queue == self.told.queue)
    }

    /// Whether the start `request` read may still be made: nothing was
    /// asked for since, and no other track was started here, which the
    /// player went to instead.
    pub fn starts(&mut self, request: RequestId) -> bool {
        let of = self.answered(request);
        of.is_some_and(|of| of.queue.current_uid == self.told.queue.current_uid)
    }

    fn answered(&mut self, request: RequestId) -> Option<Shared> {
        let asked = self.asked.take_if(|(latest, _)| *latest == request);
        asked.map(|(_, of)| of)
    }
}
