//! App-wide settings, saved in the config directory.

use super::store;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    /// The daemon's effect sync, set again on every connect because the
    /// daemon forgets it on restart. `None`: the user never chose, so the
    /// daemon's own setting stands.
    pub sync_effects: Option<bool>,
}

/// `app-settings.toml`: the `-` keeps it apart from the paintings, which are
/// named by device serials of letters, digits and `_` only.
pub fn settings_path() -> Option<PathBuf> {
    Some(store::config_dir()?.join("app-settings.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::paint::painting_path;

    #[test]
    fn settings_toml() {
        let s = Settings {
            sync_effects: Some(false),
        };
        let text = toml::to_string(&s).unwrap();
        assert_eq!(text.trim(), "sync_effects = false");
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
        assert_eq!(toml::from_str::<Settings>("").unwrap(), Settings::default());
    }

    #[test]
    fn no_serial_names_the_settings_file() {
        assert_eq!(painting_path("app-settings"), None);
    }
}
