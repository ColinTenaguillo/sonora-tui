//! What the app keeps between starts on its own account: how a view was
//! last left, rather than a setting chosen. Sonora draws the same line
//! between its `settings.toml` and its `state.sqlite`, and for the same
//! reason: a key pressed in a list never rewrites the file someone edits
//! by hand, keeps comments in and stores the scrobbling keys in.

use std::path::Path;

use crate::config::Config;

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
}

impl State {
    /// The state kept at `path`, or on the first start the one an older
    /// version kept in `config.toml`, written out at once: the config
    /// drops it the next time it is saved.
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
    fn a_first_start_carries_what_config_toml_held_and_the_config_drops_it() {
        let path = scratch("carried");
        let config: Config =
            toml::from_str("[ui]\nlist_view = true\n\n[local]\nkeep_tag_dates = true\n").unwrap();
        let carried = State {
            cards: CardLayout::List,
            keep_tag_dates: true,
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
    fn v_turns_covers_to_a_list_and_back() {
        assert_eq!(CardLayout::Grid.toggled(), CardLayout::List);
        assert_eq!(CardLayout::List.toggled(), CardLayout::Grid);
    }
}
