//! Performance tab derivations: DPI slider scale and snapping.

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
    if tenths.is_multiple_of(10) { format!("{}K", tenths / 10) } else { format!("{}.{}K", tenths / 10, tenths % 10) }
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

    #[test]
    fn poll_rates() {
        assert!(is_poll_rate(500));
        assert!(!is_poll_rate(250));
    }
}
