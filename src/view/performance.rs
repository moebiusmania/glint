//! Performance tab derivations: DPI slider scale and snapping, poll rates.

use super::Slot;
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

/// The poll rates to offer: the standard ones, plus the device's current rate
/// when it is another (e.g. 4000 Hz on a HyperPolling mouse), so it shows selected.
pub fn poll_options(current: Option<u16>) -> Vec<u16> {
    let mut rates = POLL_RATES.to_vec();
    if let Some(hz) = current
        && !rates.contains(&hz)
    {
        rates.push(hz);
        rates.sort_unstable();
    }
    rates
}

/// A change to a device's performance settings, or the value it replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfChange {
    /// X and Y.
    Dpi(u16, u16),
    Poll(u16),
}

impl PerfChange {
    pub fn slot(self) -> Slot {
        match self {
            PerfChange::Dpi(..) => Slot::Dpi,
            PerfChange::Poll(_) => Slot::Poll,
        }
    }

    /// Write the value into `state` and return the one it replaced.
    pub fn apply(self, state: &mut DeviceState) -> PerfChange {
        match self {
            PerfChange::Dpi(x, y) => {
                let old = state
                    .dpi
                    .map_or(self, |(ox, oy, _)| PerfChange::Dpi(ox, oy));
                if let Some((ox, oy, _)) = state.dpi.as_mut() {
                    (*ox, *oy) = (x, y);
                }
                old
            }
            PerfChange::Poll(v) => PerfChange::Poll(state.poll_rate.replace(v).unwrap_or(v)),
        }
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
        assert_eq!(
            PerfChange::Dpi(1600, 1600).apply(&mut s),
            PerfChange::Dpi(800, 800)
        );
        assert_eq!(s.dpi, Some((1600, 1600, 20000)));
        assert_eq!(PerfChange::Poll(1000).apply(&mut s), PerfChange::Poll(500));
        assert_eq!(s.poll_rate, Some(1000));
    }

    #[test]
    fn revert_restores_asymmetric_dpi() {
        let mut s = state(Some((800, 400, 20000)), None);
        let prev = PerfChange::Dpi(1600, 1600).apply(&mut s);
        prev.apply(&mut s);
        assert_eq!(s.dpi, Some((800, 400, 20000)));
    }

    #[test]
    fn unknown_setting_is_left_alone() {
        let mut s = state(None, None);
        PerfChange::Dpi(1600, 1600).apply(&mut s);
        assert_eq!(s.dpi, None);
    }

    #[test]
    fn slots() {
        assert_eq!(PerfChange::Dpi(1, 1).slot(), Slot::Dpi);
        assert_eq!(PerfChange::Poll(1).slot(), Slot::Poll);
    }

    #[test]
    fn poll_options_include_current() {
        assert_eq!(poll_options(Some(500)), [125, 500, 1000]);
        assert_eq!(poll_options(None), [125, 500, 1000]);
        assert_eq!(poll_options(Some(4000)), [125, 500, 1000, 4000]);
        assert_eq!(poll_options(Some(250)), [125, 250, 500, 1000]);
    }
}
