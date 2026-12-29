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
    /// The listener's own, which says what an empty one is waiting for.
    pub own: bool,
    /// Its shelves, in its service's order.
    pub rows: Vec<HomeRow>,
}
