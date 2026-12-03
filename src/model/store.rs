//! Glint's files under the config directory: where they live, and loading
//! and saving them as TOML without losing data.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// `~/.config/glint` (`$XDG_CONFIG_HOME/glint` when set); `None` when the
/// home directory can't be found.
pub fn config_dir() -> Option<PathBuf> {
    Some(directories::BaseDirs::new()?.config_dir().join("glint"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

/// A missing file yields the default. A corrupt one too, after it is moved
/// aside to `<file>.bak`, so the next save doesn't destroy it.
pub fn load_toml<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(path) else {
        return T::default();
    };
    match toml::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            let bak = with_suffix(path, ".bak");
            eprintln!(
                "glint: {} is not valid ({e}); moved to {}",
                path.display(),
                bak.display()
            );
            if let Err(e) = std::fs::rename(path, &bak) {
                eprintln!("glint: cannot move {} aside: {e}", path.display());
            }
            T::default()
        }
    }
}

/// Write atomically: a temporary file, flushed to disk, renamed over the old one.
pub fn save_toml<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let tmp = with_suffix(path, ".tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::paint::Painting;

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("glint-store-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn roundtrip() {
        let path = tmp("rt").join("sub").join("x.toml");
        let mut p = Painting::default();
        p.toggle(1, 2, [3, 4, 5]);
        p.toggle(0, 14, [255, 0, 1]);
        save_toml(&path, &p).unwrap();
        assert_eq!(load_toml::<Painting>(&path), p);
        assert!(!with_suffix(&path, ".tmp").exists());
        let _ = std::fs::remove_dir_all(tmp("rt"));
    }

    #[test]
    fn corrupt_file_is_moved_aside() {
        let path = tmp("bad").join("x.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not = [toml").unwrap();
        assert_eq!(load_toml::<Painting>(&path), Painting::default());
        assert!(!path.exists(), "moved aside, so a save can't overwrite it");
        assert_eq!(
            std::fs::read_to_string(with_suffix(&path, ".bak")).unwrap(),
            "not = [toml"
        );
        assert_eq!(
            load_toml::<Painting>(Path::new("/nonexistent/x.toml")),
            Painting::default()
        );
        let _ = std::fs::remove_dir_all(tmp("bad"));
    }
}
