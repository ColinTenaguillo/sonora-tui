//! A card: what a row of a provider's home page, feed or search holds, and
//! what the shell draws as a cover with lines of text under it.

/// What activating a card does. A card without one is a label — a mix or a
/// module the API gave us no identifier for — and enter does nothing on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Playlist(String),
    Album(String),
    /// The whole track, as a list row has it: playing from the card names,
    /// times and scrobbles it as playing it from its album does.
    Track(Box<super::Track>),
    /// An artist's own page. A profile card opened nothing before; it is
    /// the one kind of card the app drew with nowhere to go.
    Artist(String),
    /// Another page of rows, which is what an Explore link opens: a genre,
    /// a mood, a decade. They carry a path rather than an id.
    Page(String),
    /// A folder of the account's playlists, by its id.
    Folder(String),
    /// A station of the service's own, by its id, as Apple Music keeps
    /// them: its songs, read as a radio is.
    Station(String),
    /// An account's page, by what its service asks for it by.
    User(String),
    /// The accounts around one: those it follows, or those who follow it.
    /// What a link on its page opens.
    People {
        account: String,
        following: bool,
    },
}

/// One card: a cover plus its lines of text.
#[derive(Debug, Clone, Default)]
pub struct Card {
    pub title: String,
    pub subtitle: String,
    /// A third line under the subtitle, as the playlist grid's track count.
    /// Empty means the card has only two lines.
    pub detail: String,
    /// How many tracks a playlist's card says the playlist holds, `0` where
    /// the service does not say.
    pub tracks: u32,
    pub cover_url: Option<String>,
    /// Artist avatars are round and centred, with no subtitle. Everything
    /// else is a square cover with left-aligned text.
    pub round: bool,
    /// What enter opens or plays. `None` on a card the API gave no id for.
    pub target: Option<Target>,
    /// Those of an album's artists who have a page: what `a` opens from its
    /// card. A track's card has them in its track.
    pub artists: Vec<super::Credit>,
    /// What the page of the account behind it is asked for by, where the
    /// service says who that is: a playlist's owner. What `@` opens.
    pub account: Option<String>,
    /// Pinned to the top of the library, and drawn with a pin.
    pub pinned: bool,
    /// An album whose lyrics are explicit, on a card that says so: among
    /// the versions of one album, where a clean one often has the same
    /// name.
    pub explicit: bool,
    /// The names of the playlists a folder holds, however deep: the filter
    /// keeps the folder when one of them passes, as they are not listed
    /// beside it.
    pub inside: Vec<String>,
}

impl Card {
    pub fn new(title: impl Into<String>, subtitle: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            subtitle: subtitle.into(),
            ..Default::default()
        }
    }
}
