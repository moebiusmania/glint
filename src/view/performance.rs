//! Performance tab derivations: DPI slider scale and snapping.

use crate::daemon::DeviceState;

pub const DPI_MIN: u16 = 100;
pub const DPI_STEP: u16 = 50;
pub const POLL_RATES: [u16; 3] = [125, 500, 1000];

/// Five evenly spaced scale labels from the minimum to `max`, like "5.1K".
pub fn dpi_scale(max: u16) -> Vec<String> {
    let max = max.max(DPI_MIN);
    (0..5u32)
        .map(|i| {
            let span = u32::from(max - DPI_MIN);
            let v = u32::from(DPI_MIN) + (span * i + 2) / 4;
            dpi_label(v)
        })
        .collect()
}

/// Below 1000 as is; from 1000 in thousands with at most one decimal ("7.5K", "10K").
/// Tenths round half to even, so 10 050 reads "10K" and 5 075 reads "5.1K".
fn dpi_label(v: u32) -> String {
    if v < 1000 {
        return v.to_string();
    }
    let tenths = (f64::from(v) / 100.0).round_ties_even() as u32;
    if tenths.is_multiple_of(10) {
        format!("{}K", tenths / 10)
    } else {
        format!("{}.{}K", tenths / 10, tenths % 10)
    }
}

/// A slider value as a DPI the device accepts: a multiple of the step inside [100, max].
pub fn snap_dpi(value: f32, max: u16) -> u16 {
    let max = max.max(DPI_MIN);
    let steps = ((value - f32::from(DPI_MIN)) / f32::from(DPI_STEP)).round();
    let v = f32::from(DPI_MIN) + steps * f32::from(DPI_STEP);
    // `as` saturates and maps NaN to 0, then the clamp does the rest.
    (v as u16).clamp(DPI_MIN, max)
}

/// The poll rate to offer: only the supported ones.
pub fn is_poll_rate(hz: i32) -> bool {
    POLL_RATES.iter().any(|&r| i32::from(r) == hz)
}

/// A change to a device's performance settings, or the value it replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfChange {
    Dpi(u16),
    Poll(u16),
}

impl PerfChange {
    /// Write the value into `state` and return the one it replaced.
    pub fn apply(self, state: &mut DeviceState) -> PerfChange {
        match self {
            PerfChange::Dpi(v) => {
                let old = state.dpi.map_or(v, |(x, _, _)| x);
                if let Some((x, y, _)) = state.dpi.as_mut() {
                    (*x, *y) = (v, v);
                }
                PerfChange::Dpi(old)
            }
            PerfChange::Poll(v) => PerfChange::Poll(state.poll_rate.replace(v).unwrap_or(v)),
        }
    }

    /// The setting `self` changes, as `state` holds it now.
    fn current(self, state: &DeviceState) -> Option<PerfChange> {
        match self {
            PerfChange::Dpi(_) => state.dpi.map(|(x, _, _)| PerfChange::Dpi(x)),
            PerfChange::Poll(_) => state.poll_rate.map(PerfChange::Poll),
        }
    }

    /// After `self`, which replaced `prev`, failed: put `prev` back, unless a
    /// newer change of the same setting has replaced `self` since (that
    /// change owns the state). Returns whether it reverted.
    pub fn revert_if_current(self, prev: PerfChange, state: &mut DeviceState) -> bool {
        if self.current(state) != Some(self) {
            return false;
        }
        prev.apply(state);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_for_20k() {
        assert_eq!(dpi_scale(20000), ["100", "5.1K", "10K", "15K", "20K"]);
    }

    #[test]
    fn scale_for_small_max() {
        assert_eq!(dpi_scale(1700), ["100", "500", "900", "1.3K", "1.7K"]);
    }

    #[test]
    fn scale_for_degenerate_max() {
        assert_eq!(dpi_scale(0), ["100"; 5]);
    }

    #[test]
    fn snap_to_step_and_range() {
        assert_eq!(snap_dpi(812.0, 20000), 800);
        assert_eq!(snap_dpi(826.0, 20000), 850);
        assert_eq!(snap_dpi(0.0, 20000), 100);
        assert_eq!(snap_dpi(-5.0, 20000), 100);
        assert_eq!(snap_dpi(99999.0, 20000), 20000);
        assert_eq!(snap_dpi(f32::NAN, 20000), 100);
    }

    #[test]
    fn snap_respects_max_off_step() {
        assert_eq!(snap_dpi(20000.0, 19990), 19990);
    }

    fn state(dpi: Option<(u16, u16, u16)>, poll_rate: Option<u16>) -> DeviceState {
        DeviceState {
            zones: Vec::new(),
            dpi,
            poll_rate,
        }
    }

    #[test]
    fn apply_returns_replaced_value() {
        let mut s = state(Some((800, 800, 20000)), Some(500));
        assert_eq!(PerfChange::Dpi(1600).apply(&mut s), PerfChange::Dpi(800));
        assert_eq!(s.dpi, Some((1600, 1600, 20000)));
        assert_eq!(PerfChange::Poll(1000).apply(&mut s), PerfChange::Poll(500));
        assert_eq!(s.poll_rate, Some(1000));
    }

    #[test]
    fn revert_when_still_current() {
        let mut s = state(Some((800, 800, 20000)), Some(500));
        let next = PerfChange::Dpi(1600);
        let prev = next.apply(&mut s);
        assert!(next.revert_if_current(prev, &mut s));
        assert_eq!(s.dpi, Some((800, 800, 20000)));
    }

    #[test]
    fn revert_skipped_after_newer_change() {
        // 800 -> 1600 (fails later), then 1600 -> 3200 lands first: the
        // failure must not put back the stale 800.
        let mut s = state(Some((800, 800, 20000)), Some(500));
        let first = PerfChange::Dpi(1600);
        let prev = first.apply(&mut s);
        PerfChange::Dpi(3200).apply(&mut s);
        assert!(!first.revert_if_current(prev, &mut s));
        assert_eq!(s.dpi, Some((3200, 3200, 20000)));
        // A change of the other setting doesn't make a DPI change stale.
        let poll = PerfChange::Poll(1000);
        let prev = poll.apply(&mut s);
        PerfChange::Dpi(400).apply(&mut s);
        assert!(poll.revert_if_current(prev, &mut s));
        assert_eq!((s.poll_rate, s.dpi), (Some(500), Some((400, 400, 20000))));
    }

    #[test]
    fn unknown_setting_is_left_alone() {
        let mut s = state(None, None);
        let next = PerfChange::Dpi(1600);
        let prev = next.apply(&mut s);
        assert_eq!(s.dpi, None);
        assert!(!next.revert_if_current(prev, &mut s));
    }

    #[test]
    fn poll_rates() {
        assert!(is_poll_rate(500));
        assert!(!is_poll_rate(250));
    }
}
