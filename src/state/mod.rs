//! What the app keeps between starts on its own account: how a view was
//! last left, rather than a setting chosen. Sonora draws the same line
//! between its `settings.toml` and its `state.sqlite`, and for the same
//! reason: a key pressed in a list never rewrites the file someone edits
//! by hand, keeps comments in and stores the scrobbling keys in.

use std::collections::BTreeMap;
use std::path::Path;

use crate::config::Config;
use crate::domain::sorting::{CardColumn, CardList, SortKey, Sorting};

/// How Playlists and Albums are drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardLayout {
    /// A grid of covers.
    #[default]
    Grid,
    /// A line each.
    List,
}

impl CardLayout {
    /// The other one, which `v` turns it to.
    pub fn toggled(self) -> Self {
        match self {
            CardLayout::Grid => CardLayout::List,
            CardLayout::List => CardLayout::Grid,
        }
    }
}

/// What the app keeps between starts, in `state.json` beside the config.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct State {
    /// Playlists and Albums as covers or a list: what `v` toggles.
    pub cards: CardLayout,
    /// Whether tags written with `T` give each file back the date it had,
    /// so it keeps its place among what was added last: the box under the
    /// form, as it was last left.
    pub keep_tag_dates: bool,
    /// Whether the sidebar is put away, the pane taking its width: what
    /// `B` toggles, as Sonora's sidebar shortcut does.
    pub sidebar_hidden: bool,
    /// Each list's sort as O and I left it, Sonora's way: by the list it
    /// is kept for, none for one in its own order. A deleted playlist's
    /// stays, as in Sonora: a few bytes each, against a lookup of every
    /// playlist on every service.
    #[serde(deserialize_with = "readable_sorts")]
    sorting: BTreeMap<SortKey, Sorting>,
    /// The sort Albums, Profiles and Playlists were left in, likewise.
    #[serde(deserialize_with = "readable_sorts")]
    cards_sorting: BTreeMap<CardList, Sorting<CardColumn>>,
}

impl State {
    /// The sort `key`'s list was left in.
    pub fn sort_of(&self, key: &SortKey) -> Option<&Sorting> {
        self.sorting.get(key)
    }

    /// Keep `sorting` as the sort of `key`'s list; none puts it back in its
    /// own order.
    pub fn keep_sort(&mut self, key: SortKey, sorting: Option<Sorting>) {
        match sorting {
            Some(sorting) => self.sorting.insert(key, sorting),
            None => self.sorting.remove(&key),
        };
    }

    /// The sort the section `list` was left in.
    pub fn cards_sort(&self, list: CardList) -> Option<Sorting<CardColumn>> {
        self.cards_sorting.get(&list).copied()
    }

    /// As [`Self::keep_sort`], for a section of cards.
    pub fn keep_cards_sort(&mut self, list: CardList, sorting: Option<Sorting<CardColumn>>) {
        match sorting {
            Some(sorting) => self.cards_sorting.insert(list, sorting),
            None => self.cards_sorting.remove(&list),
        };
    }

    /// The state kept at `path`, or on the first start the one an older
    /// version kept in `config.toml`, written out at once: what the config
    /// still has of it does nothing from then on.
    pub fn open(path: &Path, config: &Config) -> State {
        if let Some(state) = Self::load(path) {
            return state;
        }
        let state = Self::carried_from(config);
        if let Err(e) = state.save(path) {
            tracing::warn!("could not write the state to {}: {e}", path.display());
        }
        state
    }

    /// The state at `path`, none while there is no file. One that cannot
    /// be read is an empty one, said in the log: it costs how the views
    /// were left, not the start.
    fn load(path: &Path) -> Option<State> {
        let read = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            read => read.map_err(|e| e.to_string()),
        };
        let state = read.and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()));
        Some(state.unwrap_or_else(|e| {
            tracing::warn!("ignoring the state at {}: {e}", path.display());
            State::default()
        }))
    }

    /// What `config.toml` held before there was a state file.
    fn carried_from(config: &Config) -> State {
        State {
            cards: match config.ui.list_view {
                true => CardLayout::List,
                false => CardLayout::Grid,
            },
            keep_tag_dates: config.local.keep_tag_dates,
            sidebar_hidden: false,
            sorting: BTreeMap::new(),
            cards_sorting: BTreeMap::new(),
        }
    }

    /// Write it to `path`, beside the file and renamed over it, so a crash
    /// mid-write leaves the last one whole.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let staging = path.with_extension("json.tmp");
        std::fs::write(&staging, text)?;
        std::fs::rename(&staging, path)
    }
}

/// The sorts in the file, less any this version cannot read, such as one
/// by a column a later version sorts by: one is not worth all the others.
fn readable_sorts<'de, D, K, S>(file: D) -> Result<BTreeMap<K, S>, D::Error>
where
    D: serde::Deserializer<'de>,
    K: serde::de::DeserializeOwned + Ord,
    S: serde::de::DeserializeOwned,
{
    let sorts: BTreeMap<String, serde_json::Value> = serde::Deserialize::deserialize(file)?;
    let read = |(key, sorting): (String, serde_json::Value)| {
        let read = serde_json::from_value(key.as_str().into())
            .ok()
            .zip(serde_json::from_value(sorting).ok());
        if read.is_none() {
            tracing::warn!("ignoring the sort kept for {key:?}");
        }
        read
    };
    Ok(sorts.into_iter().filter_map(read).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sonora-tui-state-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("state.json")
    }

    #[test]
    fn a_first_start_carries_what_config_toml_held_and_none_is_written_with_it_again() {
        let path = scratch("carried");
        let config: Config =
            toml::from_str("[ui]\nlist_view = true\n\n[local]\nkeep_tag_dates = true\n").unwrap();
        let carried = State {
            cards: CardLayout::List,
            keep_tag_dates: true,
            ..State::default()
        };
        assert_eq!(State::open(&path, &config), carried);
        assert_eq!(State::load(&path), Some(carried), "written at once");
        let saved = toml::to_string_pretty(&config).unwrap();
        assert!(!saved.contains("list_view"), "{saved}");
        assert!(!saved.contains("keep_tag_dates"), "{saved}");

        // From then on the state file is what counts.
        let none = State::default();
        none.save(&path).unwrap();
        assert_eq!(State::open(&path, &config), none);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_state_file_that_cannot_be_read_is_left_as_it_is() {
        // Taken for none, it was written over at once with what the
        // config held.
        let path = scratch("unread");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes = b"{\"cards\": \"list\xff\"}";
        std::fs::write(&path, bytes).unwrap();
        let config: Config = toml::from_str("[ui]\nlist_view = true\n").unwrap();
        assert_eq!(State::open(&path, &config), State::default());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_state_that_cannot_be_read_is_an_empty_one() {
        let path = scratch("unreadable");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(State::load(&path), Some(State::default()));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_state_that_cannot_be_written_leaves_the_last_one() {
        let path = scratch("unwritten");
        // A folder in the place of the new file, written beside it first.
        std::fs::create_dir_all(path.with_extension("json.tmp")).unwrap();
        std::fs::write(&path, r#"{"cards": "list"}"#).unwrap();
        assert!(State::default().save(&path).is_err());
        let left = State::load(&path).unwrap();
        assert_eq!(left.cards, CardLayout::List);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn each_list_s_sort_is_kept_until_it_is_back_in_its_own_order() {
        use crate::domain::sorting::{Column, Order};
        let path = scratch("sorting");
        let mut state = State::default();
        let newest = Sorting::new(Column::Added, false);
        let playlist = SortKey::Playlist("7c1f".into());
        state.keep_sort(playlist.clone(), Some(newest));
        state.keep_sort(SortKey::Songs, Some(Sorting::new(Column::Title, false)));
        state.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(r#""playlist:7c1f": {"#) && text.contains(r#""column": "added-at""#),
            "{text}"
        );
        let back = State::load(&path).unwrap();
        assert_eq!(back, state);
        assert_eq!(
            back.sort_of(&playlist).map(|s| s.order),
            Some(Order::Descending)
        );

        state.keep_sort(playlist.clone(), None);
        assert_eq!(state.sort_of(&playlist), None);
        assert!(state.sort_of(&SortKey::Songs).is_some(), "the others stay");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_sort_this_version_cannot_read_is_dropped_alone() {
        // A later version's column, or a list it keeps a sort for, cost
        // every other sort and how the views were left.
        let path = scratch("later");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let later = r#"{"cards": "list", "sorting": {
            "songs": {"column": "tempo", "order": "ascending"},
            "mix:1": {"column": "title", "order": "ascending"},
            "album": {"column": "title", "order": "descending"}}}"#;
        std::fs::write(&path, later).unwrap();
        let state = State::load(&path).unwrap();
        assert_eq!(state.cards, CardLayout::List);
        assert_eq!(state.sort_of(&SortKey::Songs), None);
        let album = crate::domain::sorting::Column::Title;
        assert_eq!(
            state.sort_of(&SortKey::Album),
            Some(&Sorting::new(album, true))
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn v_turns_covers_to_a_list_and_back() {
        assert_eq!(CardLayout::Grid.toggled(), CardLayout::List);
        assert_eq!(CardLayout::List.toggled(), CardLayout::Grid);
    }
}
