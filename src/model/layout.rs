//! Keyboard layout data: per-device key geometry and locale legends.

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

/// One key in the drawn layout. `matrix` is `None` for keys that have no LED.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutKey {
    pub label: String,
    /// Width in key units.
    pub width: f32,
    pub matrix: Option<(u8, u8)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyboardLayout {
    pub rows: Vec<Vec<LayoutKey>>,
}

#[derive(Deserialize)]
struct LayoutFile {
    vid_pid: [u16; 2],
    row: Vec<RowDef>,
    labels: HashMap<String, HashMap<String, String>>,
}

#[derive(Deserialize)]
struct RowDef {
    keys: Vec<KeyDef>,
}

#[derive(Deserialize)]
struct KeyDef {
    id: String,
    w: f32,
    m: Option<[u8; 2]>,
}

const EMBEDDED: &[&str] = &[include_str!("../../layouts/huntsman_mini.toml")];

const FALLBACK_LOCALE: &str = "en_US";

/// The embedded layout files, parsed once (they're consulted on every refresh).
static LAYOUTS: LazyLock<Vec<LayoutFile>> = LazyLock::new(|| {
    EMBEDDED
        .iter()
        .filter_map(|src| {
            toml::from_str(src)
                .inspect_err(|e| eprintln!("glint: bad embedded layout: {e}"))
                .ok()
        })
        .collect()
});

/// Layout for a device: the embedded file matching `vid_pid`, with legends
/// for `locale` (falling back to en_US, then the key id), or a plain grid.
pub fn layout_for(vid_pid: (u16, u16), locale: &str, dims: (u8, u8)) -> KeyboardLayout {
    for file in LAYOUTS.iter() {
        if (file.vid_pid[0], file.vid_pid[1]) != vid_pid {
            continue;
        }
        let pick = |key: &str| file.labels.get(key);
        let (primary, fallback) = (pick(locale), pick(FALLBACK_LOCALE));
        let rows = file
            .row
            .iter()
            .map(|r| {
                r.keys
                    .iter()
                    .map(|k| LayoutKey {
                        label: primary
                            .and_then(|m| m.get(&k.id))
                            .or_else(|| fallback.and_then(|m| m.get(&k.id)))
                            .cloned()
                            .unwrap_or_else(|| k.id.clone()),
                        width: k.w,
                        matrix: k.m.map(|[r, c]| (r, c)),
                    })
                    .collect()
            })
            .collect();
        return KeyboardLayout { rows };
    }
    grid(dims)
}

fn grid((rows, cols): (u8, u8)) -> KeyboardLayout {
    KeyboardLayout {
        rows: (0..rows)
            .map(|r| {
                (0..cols)
                    .map(|c| LayoutKey {
                        label: format!("{r},{c}"),
                        width: 1.0,
                        matrix: Some((r, c)),
                    })
                    .collect()
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huntsman_it() {
        let l = layout_for((0x1532, 0x0257), "it_IT", (5, 15));
        assert_eq!(l.rows.len(), 5);
        assert_eq!(l.rows[1][12].label, "+");
        assert!(
            l.rows
                .iter()
                .flatten()
                .all(|k| k.matrix.is_none_or(|(r, c)| r < 5 && c < 15))
        );
    }

    #[test]
    fn huntsman_unknown_locale_falls_back() {
        assert_eq!(
            layout_for((0x1532, 0x0257), "xx_XX", (5, 15)).rows[1][12].label,
            "]"
        );
    }

    #[test]
    fn unknown_device_grid() {
        let l = layout_for((1, 2), "it_IT", (2, 3));
        assert_eq!(l.rows.len(), 2);
        assert_eq!(l.rows[1][2].label, "1,2");
        assert_eq!(l.rows[1][2].matrix, Some((1, 2)));
    }

    #[test]
    fn every_label_defined() {
        for src in EMBEDDED {
            let f: LayoutFile = toml::from_str(src).unwrap();
            let en = &f.labels["en_US"];
            for k in f.row.iter().flat_map(|r| &r.keys) {
                assert!(en.contains_key(&k.id), "missing en_US label for {}", k.id);
            }
        }
    }
}
