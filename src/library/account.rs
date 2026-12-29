//! The page of an account on its service: the listener's own, a playlist's
//! owner's, anyone's who has one there.

use crate::browse::HomeRow;

/// An account's page: who it is, and what it shows to the listener.
#[derive(Debug, Clone, Default)]
pub struct AccountPage {
    /// What its page is asked for by: a playlist names its owner by it.
    pub id: String,
    pub name: String,
    /// The unique name others find the account by, without its `@`. None
    /// where the service has none, or where it says what the name does.
    pub handle: Option<String>,
    pub picture: Option<String>,
    /// What the account wrote about itself.
    pub about: Option<String>,
    /// How many accounts follow it and how many it follows, each where the
    /// service says.
    pub followers: Option<u64>,
    pub following: Option<u64>,
    /// Whether the listener follows it, which `F` on its page changes.
    /// None where they cannot: on their own, and where the service takes
    /// no follow of an account.
    pub followed: Option<bool>,
    /// The artist the account also is, where it puts out music: following
    /// the one is following the other.
    pub artist: Option<String>,
    /// Its service lists who follows it and whom it follows.
    pub lists: bool,
    /// The listener's own, which says what an empty one is waiting for.
    pub own: bool,
    /// Its shelves, in its service's order.
    pub rows: Vec<HomeRow>,
}

impl AccountPage {
    /// Marked as followed or not, one follower more or fewer, as Sonora
    /// counts it: nothing twice when it is so already, and a page that
    /// cannot be followed stays one.
    pub fn follow(&mut self, followed: bool) {
        if self.followed != Some(!followed) {
            return;
        }
        self.followed = Some(followed);
        self.followers = self.followers.map(|count| match followed {
            true => count.saturating_add(1),
            false => count.saturating_sub(1),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_follow_is_counted_once_and_only_where_the_account_can_be_followed() {
        let mut page = AccountPage {
            followers: Some(0),
            followed: Some(true),
            ..Default::default()
        };
        // Let go where no one is counted, as a service that counts late
        // may have it: no fewer than none.
        page.follow(false);
        assert_eq!((page.followed, page.followers), (Some(false), Some(0)));
        page.follow(true);
        page.follow(true);
        assert_eq!((page.followed, page.followers), (Some(true), Some(1)));
        page.follow(false);
        page.follow(false);
        assert_eq!((page.followed, page.followers), (Some(false), Some(0)));

        // The listener's own: it says nothing of being followed, and keeps
        // its count.
        let mut own = AccountPage {
            followers: Some(7),
            ..Default::default()
        };
        own.follow(true);
        assert_eq!((own.followed, own.followers), (None, Some(7)));

        // A service that counts no followers still says who is followed.
        let mut uncounted = AccountPage {
            followed: Some(false),
            ..Default::default()
        };
        uncounted.follow(true);
        assert_eq!(
            (uncounted.followed, uncounted.followers),
            (Some(true), None)
        );
    }
}
