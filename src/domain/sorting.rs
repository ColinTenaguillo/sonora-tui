//! How a track list is ordered, in Sonora's terms: by which column, which
//! way round, and for which list the sort is kept. The sections of cards
//! have columns of their own.

/// A column the rows can be ordered by, in the order the sort key walks
/// them, under the name Sonora keeps a sort by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Column {
    Title,
    #[serde(rename = "artists")]
    Artist,
    Album,
    /// The genres the track is filed under, which no column shows.
    Genre,
    Year,
    #[serde(rename = "added-at")]
    Added,
    /// Who put the track in a shared playlist, named under the day they did.
    #[serde(rename = "added-by")]
    AddedBy,
    /// When the track was liked, which no column shows.
    #[serde(rename = "liked-at")]
    Liked,
    Plays,
    Duration,
    /// No order at all, the same one until the list is opened again.
    Random,
}

/// What a list or a section can be ordered by.
pub trait SortBy: Copy {
    /// Whether O orders by it highest first, as Sonora's first click on a
    /// column does.
    fn descends(self) -> bool;
}

impl SortBy for Column {
    /// The day added reads best newest first, and so does the day liked.
    fn descends(self) -> bool {
        matches!(self, Column::Added | Column::Liked)
    }
}

/// What Albums, Profiles and Playlists can be ordered by, in the order the
/// sort key walks them, under the name Sonora keeps a sort by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardColumn {
    Name,
    Artists,
    Owner,
    Year,
    #[serde(rename = "added-at")]
    Added,
    #[serde(rename = "liked-at")]
    Liked,
    /// When a playlist was last changed.
    Modified,
    /// How many tracks it holds.
    Tracks,
    Random,
}

/// A section of cards a sort is kept for, under Sonora's name for it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum CardList {
    Albums,
    Artists,
    Playlists,
}

impl SortBy for CardColumn {
    fn descends(self) -> bool {
        matches!(self, CardColumn::Added | CardColumn::Liked)
    }
}

impl Column {
    /// Every column, in the order the sort key walks them.
    pub const ALL: [Column; 11] = [
        Column::Title,
        Column::Artist,
        Column::Album,
        Column::Genre,
        Column::Year,
        Column::Added,
        Column::AddedBy,
        Column::Liked,
        Column::Plays,
        Column::Duration,
        Column::Random,
    ];
}

/// Which way round a sort goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    Ascending,
    Descending,
}

/// A list's sort as it is kept: by which column, which way round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sorting<C = Column> {
    pub column: C,
    pub order: Order,
}

impl<C: SortBy> Sorting<C> {
    /// The sort by `column` the way O first orders it, or the other way
    /// round once I has `reversed` it.
    pub fn new(column: C, reversed: bool) -> Self {
        let order = match column.descends() != reversed {
            true => Order::Descending,
            false => Order::Ascending,
        };
        Sorting { column, order }
    }

    /// Whether it goes the other way round from O's first sort by its
    /// column, which is how I left it.
    pub fn reversed(&self) -> bool {
        (self.order == Order::Descending) != self.column.descends()
    }
}

/// The list a sort is kept for, under the names Sonora keeps them by: each
/// playlist its own, one for every album, one for every artist's page, one
/// for every artist's list of all their songs and one for the library's
/// songs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum SortKey {
    /// By the playlist's id on its service.
    Playlist(String),
    Album,
    Artist,
    ArtistSongs,
    Songs,
}

impl From<SortKey> for String {
    fn from(key: SortKey) -> String {
        match key {
            SortKey::Playlist(id) => format!("playlist:{id}"),
            SortKey::Album => "album".into(),
            SortKey::Artist => "artist".into(),
            SortKey::ArtistSongs => "artist-songs".into(),
            SortKey::Songs => "songs".into(),
        }
    }
}

impl TryFrom<String> for SortKey {
    type Error = String;

    fn try_from(name: String) -> Result<SortKey, String> {
        match name.as_str() {
            "album" => Ok(SortKey::Album),
            "artist" => Ok(SortKey::Artist),
            "artist-songs" => Ok(SortKey::ArtistSongs),
            "songs" => Ok(SortKey::Songs),
            _ => name
                .strip_prefix("playlist:")
                .filter(|id| !id.is_empty())
                .map(|id| SortKey::Playlist(id.to_owned()))
                .ok_or_else(|| format!("no list is kept a sort under {name:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sort_goes_the_way_o_first_orders_its_column_until_i_reverses_it() {
        let sorting = |column, order| Sorting { column, order };
        assert_eq!(
            Sorting::new(Column::Title, false),
            sorting(Column::Title, Order::Ascending)
        );
        assert_eq!(
            Sorting::new(Column::Title, true),
            sorting(Column::Title, Order::Descending)
        );
        // The day added, newest first.
        assert_eq!(
            Sorting::new(Column::Added, false),
            sorting(Column::Added, Order::Descending)
        );
        assert_eq!(
            Sorting::new(Column::Added, true),
            sorting(Column::Added, Order::Ascending)
        );
        for column in Column::ALL {
            for reversed in [false, true] {
                assert_eq!(Sorting::new(column, reversed).reversed(), reversed);
            }
        }
    }

    #[test]
    fn a_sort_is_kept_under_sonora_s_names_and_read_back_from_them() {
        let names = Column::ALL.map(|column| serde_json::to_string(&column).unwrap());
        assert_eq!(
            names,
            [
                "title", "artists", "album", "genre", "year", "added-at", "added-by", "liked-at",
                "plays", "duration", "random"
            ]
            .map(|name| format!("\"{name}\""))
        );
        let keys = [
            SortKey::Playlist("7c1f".into()),
            SortKey::Album,
            SortKey::Artist,
            SortKey::ArtistSongs,
            SortKey::Songs,
        ];
        let names = keys.clone().map(String::from);
        let kept_as = ["playlist:7c1f", "album", "artist", "artist-songs", "songs"];
        assert_eq!(names, kept_as);
        assert_eq!(
            names.map(|name| SortKey::try_from(name).ok()),
            keys.map(Some)
        );
        for unknown in ["playlist:", "genre", ""] {
            assert!(SortKey::try_from(unknown.to_owned()).is_err(), "{unknown}");
        }
    }
}
