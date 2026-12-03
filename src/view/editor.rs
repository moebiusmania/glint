//! Key editor derivations: which rows a click changes, the push queue, how a
//! painting colours the keycaps, and the editor's error text.

use crate::model::paint::Painting;
use std::collections::BTreeSet;

/// The cell a keycap's (row, col) names, if it lies inside the `(rows, cols)`
/// matrix. Keys without a matrix cell carry `-1` and are inert.
fn cell(row: i32, col: i32, (rows, cols): (u8, u8)) -> Option<(u8, u8)> {
    let r = u8::try_from(row).ok().filter(|&r| r < rows)?;
    let c = u8::try_from(col).ok().filter(|&c| c < cols)?;
    Some((r, c))
}

/// Toggle the clicked key with the brush and return the matrix row it
/// changed, or `None` (nothing changes) for an inert key.
pub fn click(p: &mut Painting, row: i32, col: i32, brush: [u8; 3], dims: (u8, u8)) -> Option<u8> {
    let (r, c) = cell(row, col, dims)?;
    p.toggle(r, c, brush);
    Some(r)
}

/// The painted colour of a keycap, `None` when unpainted or inert.
pub fn key_colour(p: &Painting, row: i32, col: i32, dims: (u8, u8)) -> Option<[u8; 3]> {
    let (r, c) = cell(row, col, dims)?;
    p.get(r, c)
}

/// One keyboard's rows waiting to be pushed, and whether a push is running.
///
/// Only one push runs at a time, and it sends the rows' colours as they are
/// when it sends them. Overlapping pushes of saved-up frames could land out
/// of order and leave an older colour on a key the user changed since.
#[derive(Debug, Default)]
pub struct PushQueue {
    dirty: BTreeSet<u8>,
    busy: bool,
}

impl PushQueue {
    /// Mark `rows` as changed since the hardware last got them.
    pub fn mark(&mut self, rows: impl IntoIterator<Item = u8>) {
        self.dirty.extend(rows);
    }

    /// Whether the caller should start the push loop: false while one runs.
    pub fn start(&mut self) -> bool {
        !std::mem::replace(&mut self.busy, true)
    }

    /// The rows to send next, taken from the queue; `None` once there are
    /// none, which also ends the loop.
    pub fn take(&mut self) -> Option<Vec<u8>> {
        if self.dirty.is_empty() {
            self.busy = false;
            return None;
        }
        Some(std::mem::take(&mut self.dirty).into_iter().collect())
    }

    /// Sending `rows` failed: keep them for the next push and end the loop.
    pub fn failed(&mut self, rows: Vec<u8>) {
        self.dirty.extend(rows);
        self.busy = false;
    }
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
        assert_eq!(click(&mut p, 2, 14, RED, DIMS), Some(2));
        assert_eq!(p.get(2, 14), Some(RED));
        assert_eq!(click(&mut p, 2, 14, RED, DIMS), Some(2));
        assert_eq!(p.get(2, 14), None, "second click clears");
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
    fn queue_runs_one_push_and_merges_edits() {
        let mut q = PushQueue::default();
        q.mark(0..5); // Fill all
        assert!(q.start());
        assert_eq!(q.take(), Some(vec![0, 1, 2, 3, 4]));
        // Clicks while the fill is on its way: no second loop, rows merged.
        q.mark([3]);
        q.mark([1, 3]);
        assert!(!q.start());
        assert_eq!(q.take(), Some(vec![1, 3]));
        assert_eq!(q.take(), None);
        assert!(q.start(), "idle again once drained");
    }

    #[test]
    fn queue_keeps_failed_rows() {
        let mut q = PushQueue::default();
        q.mark([2]);
        assert!(q.start());
        let rows = q.take().unwrap();
        q.mark([4]);
        q.failed(rows);
        assert!(q.start(), "a failure ends the loop");
        assert_eq!(q.take(), Some(vec![2, 4]));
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
