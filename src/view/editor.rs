//! Key editor derivations: which payload rows a click or fill sends, how a
//! painting colours the keycaps, and the editor's error text.

use crate::model::paint::{Painting, key_row, key_rows};

/// The cell a keycap's (row, col) names, if it lies inside the `(rows, cols)`
/// matrix. Keys without a matrix cell carry `-1` and are inert.
fn cell(row: i32, col: i32, (rows, cols): (u8, u8)) -> Option<(u8, u8)> {
    let r = u8::try_from(row).ok().filter(|&r| r < rows)?;
    let c = u8::try_from(col).ok().filter(|&c| c < cols)?;
    Some((r, c))
}

/// Toggle the clicked key with the brush and return the one `setKeyRow`
/// payload to send, or `None` (nothing changes) for an inert key.
pub fn click(
    p: &mut Painting,
    row: i32,
    col: i32,
    brush: [u8; 3],
    dims: (u8, u8),
) -> Option<Vec<u8>> {
    let (r, c) = cell(row, col, dims)?;
    p.toggle(r, c, brush);
    Some(key_row(p, r, dims.1))
}

/// Paint every matrix cell with the brush; returns every row's payload.
pub fn fill(p: &mut Painting, brush: [u8; 3], (rows, cols): (u8, u8)) -> Vec<Vec<u8>> {
    p.fill(rows, cols, brush);
    key_rows(p, rows, cols)
}

/// Clear the painting; returns every row's payload (all off).
pub fn clear(p: &mut Painting, (rows, cols): (u8, u8)) -> Vec<Vec<u8>> {
    p.clear();
    key_rows(p, rows, cols)
}

/// The painted colour of a keycap, `None` when unpainted or inert.
pub fn key_colour(p: &Painting, row: i32, col: i32, dims: (u8, u8)) -> Option<[u8; 3]> {
    let (r, c) = cell(row, col, dims)?;
    p.get(r, c)
}

pub fn save_error(e: &impl std::fmt::Display) -> String {
    format!("Couldn't save painting: {e}")
}

/// The card error after a paint action: the push error, then the save error,
/// each on its own line; empty when both succeeded.
pub fn paint_error(push: Option<String>, save: Option<String>) -> String {
    [push, save]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIMS: (u8, u8) = (5, 15);
    const RED: [u8; 3] = [255, 0, 0];

    #[test]
    fn click_toggles_and_returns_its_row() {
        let mut p = Painting::default();
        let row = click(&mut p, 2, 14, RED, DIMS).unwrap();
        assert_eq!(&row[..3], &[2, 0, 14]);
        assert_eq!(row.len(), 3 + 15 * 3);
        assert_eq!(&row[3 + 14 * 3..], &RED);
        assert!(row[3..3 + 14 * 3].iter().all(|&b| b == 0));
        assert_eq!(p.get(2, 14), Some(RED));

        let row = click(&mut p, 2, 14, RED, DIMS).unwrap();
        assert!(row[3..].iter().all(|&b| b == 0), "second click clears");
        assert_eq!(p.get(2, 14), None);
    }

    #[test]
    fn click_row_keeps_other_painted_keys() {
        let mut p = Painting::default();
        click(&mut p, 0, 1, RED, DIMS);
        let row = click(&mut p, 0, 3, [0, 0, 255], DIMS).unwrap();
        assert_eq!(&row[3 + 3..3 + 6], &RED);
        assert_eq!(&row[3 + 9..3 + 12], &[0, 0, 255]);
    }

    #[test]
    fn click_inert_or_outside_does_nothing() {
        let mut p = Painting::default();
        assert_eq!(click(&mut p, 3, -1, RED, DIMS), None);
        assert_eq!(click(&mut p, -1, 2, RED, DIMS), None);
        assert_eq!(click(&mut p, 5, 0, RED, DIMS), None);
        assert_eq!(click(&mut p, 0, 15, RED, DIMS), None);
        assert!(p.cells.is_empty());
    }

    #[test]
    fn fill_and_clear_push_every_row() {
        let mut p = Painting::default();
        let rows = fill(&mut p, RED, DIMS);
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|r| r[3..].chunks(3).all(|c| c == RED)));
        let rows = clear(&mut p, DIMS);
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|r| r[3..].iter().all(|&b| b == 0)));
        assert!(p.cells.is_empty());
    }

    #[test]
    fn key_colours_from_painting() {
        let mut p = Painting::default();
        p.toggle(4, 7, RED);
        assert_eq!(key_colour(&p, 4, 7, DIMS), Some(RED));
        assert_eq!(key_colour(&p, 4, 8, DIMS), None);
        assert_eq!(key_colour(&p, 4, -1, DIMS), None);
        p.toggle(9, 40, RED); // out of the matrix: never shown
        assert_eq!(key_colour(&p, 9, 40, DIMS), None);
    }

    #[test]
    fn error_texts() {
        assert_eq!(
            save_error(&"disk full"),
            "Couldn't save painting: disk full"
        );
        assert_eq!(paint_error(None, None), "");
        assert_eq!(paint_error(Some("a".into()), None), "a");
        assert_eq!(paint_error(None, Some("b".into())), "b");
        assert_eq!(paint_error(Some("a".into()), Some("b".into())), "a\nb");
    }
}
