//! The entries of the navigation column, as data: a provider's deep link
//! names one, and the shell draws it.

/// Every navigable entry, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Music,
    Explore,
    Playlists,
    Albums,
    Tracks,
    Profiles,
    /// The internet radio stations the account's server keeps, listed only
    /// on a service that keeps them.
    Radio,
    Settings,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Music,
        Section::Explore,
        Section::Playlists,
        Section::Albums,
        Section::Tracks,
        Section::Profiles,
        Section::Radio,
        Section::Settings,
    ];
}
