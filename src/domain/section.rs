//! The entries of the navigation column, as data: the shell draws them.

/// Every navigable entry, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Music,
    Explore,
    /// The page of what the service's editors picked as new, listed only
    /// on a service that keeps one.
    Picks,
    Playlists,
    Albums,
    Tracks,
    Profiles,
    /// The internet radio stations the account's server keeps, listed only
    /// on a service that keeps them.
    Radio,
    /// What the artists followed brought out lately, listed only on a
    /// service that lists them.
    Releases,
    Settings,
}

impl Section {
    pub const ALL: [Section; 10] = [
        Section::Music,
        Section::Explore,
        Section::Picks,
        Section::Playlists,
        Section::Albums,
        Section::Tracks,
        Section::Profiles,
        Section::Radio,
        Section::Releases,
        Section::Settings,
    ];
}
