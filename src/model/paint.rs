use super::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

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

/// Where the painting of keyboard `serial` is saved. `None` without a config
/// directory, or when the serial isn't a plain name (letters, digits, `_`):
/// it comes from the daemon and must not steer the path elsewhere.
pub fn painting_path(serial: &str) -> Option<PathBuf> {
    let plain = !serial.is_empty()
        && serial
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !plain {
        return None;
    }
    Some(store::config_dir()?.join(format!("{serial}.toml")))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn painting_path_refuses_odd_serials() {
        for bad in ["", "../x", "a/b", "/etc/x", "x.y", "PM 1"] {
            assert_eq!(painting_path(bad), None, "{bad:?}");
        }
        if let Some(p) = painting_path("PM2502F_1") {
            assert!(p.ends_with("glint/PM2502F_1.toml"));
        }
    }
}
