//! A page of titled rows of cards, as the home page, a genre's page and
//! Explore all are: what the shell draws, whichever service answered.

use crate::domain::Card;

/// How a row's items should be laid out.
///
/// A row made only of links to other pages is drawn as pills; anything
/// with artwork is a strip of covers.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// Covers in a scrolling strip: albums, playlists, mixes.
    #[default]
    Carousel,
    /// Links to other pages -- the genres, moods and decades on Explore.
    /// These carry no artwork of any kind: their `imageId` is a name like
    /// "hiphop" rather than a uuid, and there is no image behind it. Drawn
    /// as covers they were a row of empty grey squares, so they get the
    /// web client's own shape instead: a rounded pill holding the title.
    Links,
}

/// One titled row of the home page.
#[derive(Debug, Clone)]
pub struct HomeRow {
    pub heading: String,
    pub kind: RowKind,
    pub cards: Vec<Card>,
    /// The page the row is the first of, where the service links one.
    pub more: Option<More>,
    /// The service's own account of what was played lately, on every
    /// device: it says more than the app's history, and stands for it.
    pub own_played: bool,
    /// The row the app makes of stations: none of the service's is it,
    /// whatever it is headed.
    pub stations: bool,
}

/// A page a row is the first of, which the row opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum More {
    /// The new releases of the artists followed.
    Releases,
    /// The page of what the service's editors picked as new.
    Picks,
    /// The row itself in full, by the service's id of it.
    Shelf(String),
    /// The history, for the row the app makes of its last plays.
    History,
}

/// What the home page turned out to contain.
#[derive(Debug, Default, Clone)]
pub struct Home {
    pub rows: Vec<HomeRow>,
}
