use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Painting {
    pub cells: BTreeMap<String, [u8; 3]>,
}

fn key(row: u8, col: u8) -> String {
    format!("{row}:{col}")
}

impl Painting {
    pub fn get(&self, row: u8, col: u8) -> Option<[u8; 3]> {
        self.cells.get(&key(row, col)).copied()
    }

    /// Same colour already present clears the cell; otherwise sets it.
    pub fn toggle(&mut self, row: u8, col: u8, colour: [u8; 3]) {
        let k = key(row, col);
        if self.cells.get(&k) == Some(&colour) {
            self.cells.remove(&k);
        } else {
            self.cells.insert(k, colour);
        }
    }

    pub fn fill(&mut self, rows: u8, cols: u8, colour: [u8; 3]) {
        for r in 0..rows {
            for c in 0..cols {
                self.cells.insert(key(r, c), colour);
            }
        }
    }

    pub fn clear(&mut self) {
        self.cells.clear();
    }
}

/// `setKeyRow` payload: `[row, 0, cols-1, r,g,b × cols]`; unpainted cells are black.
pub fn key_row(p: &Painting, row: u8, cols: u8) -> Vec<u8> {
    let mut out = vec![row, 0, cols.saturating_sub(1)];
    for col in 0..cols {
        out.extend(p.get(row, col).unwrap_or([0, 0, 0]));
    }
    out
}

/// One payload per row. Cells outside the matrix or with unparseable keys never appear.
pub fn key_rows(p: &Painting, rows: u8, cols: u8) -> Vec<Vec<u8>> {
    (0..rows).map(|r| key_row(p, r, cols)).collect()
}

pub fn painting_path(serial: &str) -> Option<PathBuf> {
    let dirs = directories::BaseDirs::new()?;
    Some(
        dirs.config_dir()
            .join("glint")
            .join(format!("{serial}.toml")),
    )
}

/// Missing or corrupt file yields an empty painting.
pub fn load_painting(path: &Path) -> Painting {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_painting(path: &Path, p: &Painting) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string(p).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("glint-paint-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn toggle_sets_then_clears() {
        let mut p = Painting::default();
        p.toggle(1, 2, [9, 9, 9]);
        assert_eq!(p.get(1, 2), Some([9, 9, 9]));
        p.toggle(1, 2, [9, 9, 9]);
        assert_eq!(p.get(1, 2), None);
    }
    #[test]
    fn toggle_other_colour_replaces() {
        let mut p = Painting::default();
        p.toggle(0, 0, [1, 1, 1]);
        p.toggle(0, 0, [2, 2, 2]);
        assert_eq!(p.get(0, 0), Some([2, 2, 2]));
    }
    #[test]
    fn key_row_layout() {
        let mut p = Painting::default();
        p.toggle(2, 1, [10, 20, 30]);
        assert_eq!(
            key_row(&p, 2, 3),
            vec![2, 0, 2, 0, 0, 0, 10, 20, 30, 0, 0, 0]
        );
    }
    #[test]
    fn key_rows_count() {
        assert_eq!(key_rows(&Painting::default(), 5, 15).len(), 5);
        assert_eq!(key_rows(&Painting::default(), 5, 15)[4].len(), 3 + 45);
    }
    #[test]
    fn key_rows_ignores_out_of_range() {
        let mut p = Painting::default();
        p.toggle(9, 40, [1, 1, 1]);
        p.cells.insert("junk".into(), [5, 5, 5]);
        assert!(
            key_rows(&p, 5, 15)
                .iter()
                .all(|r| r[3..].iter().all(|&b| b == 0))
        );
    }
    #[test]
    fn fill_and_clear() {
        let mut p = Painting::default();
        p.fill(2, 3, [7, 8, 9]);
        assert_eq!(p.cells.len(), 6);
        assert_eq!(p.get(1, 2), Some([7, 8, 9]));
        p.clear();
        assert!(p.cells.is_empty());
    }
    #[test]
    fn painting_roundtrip() {
        let path = tmp("rt").join("sub").join("x.toml");
        let mut p = Painting::default();
        p.toggle(1, 2, [3, 4, 5]);
        p.toggle(0, 14, [255, 0, 1]);
        save_painting(&path, &p).unwrap();
        assert_eq!(load_painting(&path), p);
        assert!(!PathBuf::from(format!("{}.tmp", path.display())).exists());
        let _ = std::fs::remove_dir_all(tmp("rt"));
    }
    #[test]
    fn painting_load_corrupt_is_empty() {
        let path = tmp("bad").join("x.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not = [toml").unwrap();
        assert_eq!(load_painting(&path), Painting::default());
        assert_eq!(
            load_painting(Path::new("/nonexistent/x.toml")),
            Painting::default()
        );
        let _ = std::fs::remove_dir_all(tmp("bad"));
    }
}
