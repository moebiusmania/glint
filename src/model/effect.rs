#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Static,
    Breathing,
    Spectrum,
    Wave,
    Reactive,
    Starlight,
    Ripple,
    Off,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Single,
    Random,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Short,
    Medium,
    Long,
}

impl Speed {
    pub fn byte(self) -> u8 {
        match self {
            Speed::Short => 1,
            Speed::Medium => 2,
            Speed::Long => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveDir {
    LeftToRight,
    RightToLeft,
}

impl WaveDir {
    pub fn byte(self) -> u8 {
        match self {
            WaveDir::LeftToRight => 1,
            WaveDir::RightToLeft => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectSetting {
    pub kind: EffectKind,
    pub colour: [u8; 3],
    pub variant: Variant,
    pub speed: Speed,
    pub wave: WaveDir,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Args {
    None,
    Rgb(u8, u8, u8),
    RgbSpeed(u8, u8, u8, u8),
    Byte(u8),
    Int(i32),
    Double(f64),
    RgbDouble(u8, u8, u8, f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub interface: String,
    pub method: String,
    pub args: Args,
}

/// Map a daemon effect name to its family chip. Unknown names give `None`.
pub fn parse_effect(name: &str) -> Option<(EffectKind, Variant)> {
    use EffectKind::*;
    use Variant::*;
    Some(match name {
        "static" => (Static, Single),
        "breathSingle" | "breathDual" | "breathTriple" => (Breathing, Single),
        "breathRandom" => (Breathing, Random),
        "spectrum" => (Spectrum, Single),
        "wave" => (Wave, Single),
        "reactive" => (Reactive, Single),
        "starlightSingle" | "starlightDual" => (Starlight, Single),
        "starlightRandom" => (Starlight, Random),
        "ripple" => (Ripple, Single),
        "rippleRandomColour" => (Ripple, Random),
        "none" => (Off, Single),
        "custom" => (Custom, Single),
        _ => return None,
    })
}

/// First RGB triple of a `getEffectColors` reply; `None` if too short.
pub fn first_colour(bytes: &[u8]) -> Option<[u8; 3]> {
    bytes.get(..3).map(|c| [c[0], c[1], c[2]])
}

/// A `getEffectSpeed` reply as a speed chip: 1 short, 2 medium, 3 and 4 long.
pub fn speed_from_daemon(v: i32) -> Option<Speed> {
    match v {
        1 => Some(Speed::Short),
        2 => Some(Speed::Medium),
        3 | 4 => Some(Speed::Long),
        _ => None,
    }
}

/// A `getWaveDir` reply as a direction: 1 left to right, 2 right to left.
pub fn wave_from_daemon(v: i32) -> Option<WaveDir> {
    match v {
        1 => Some(WaveDir::LeftToRight),
        2 => Some(WaveDir::RightToLeft),
        _ => None,
    }
}

/// Whether the effect takes a user-chosen colour.
pub fn uses_colour(kind: EffectKind, variant: Variant) -> bool {
    use EffectKind::*;
    match kind {
        Static | Reactive | Custom => true,
        Breathing | Starlight | Ripple => variant == Variant::Single,
        Spectrum | Wave | Off => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::caps::{Zone, capabilities};
    use super::*;
    use EffectKind::*;
    use Variant::*;

    fn zone(xml: &str, dims: Option<(u8, u8)>, id: &str) -> Zone {
        capabilities(xml, dims)
            .unwrap()
            .zones
            .into_iter()
            .find(|z| z.id == id)
            .unwrap()
    }
    fn main_zone() -> Zone {
        zone(
            include_str!("../../tests/fixtures/huntsman_mini.xml"),
            Some((5, 15)),
            "main",
        )
    }
    fn logo_zone() -> Zone {
        zone(
            include_str!("../../tests/fixtures/deathadder_v2.xml"),
            None,
            "logo",
        )
    }
    fn s(kind: EffectKind, colour: [u8; 3]) -> EffectSetting {
        EffectSetting {
            kind,
            colour,
            variant: Single,
            speed: Speed::Medium,
            wave: WaveDir::LeftToRight,
        }
    }
    fn random(mut e: EffectSetting) -> EffectSetting {
        e.variant = Random;
        e
    }

    #[test]
    fn static_call() {
        assert_eq!(
            main_zone().call_for(&s(Static, [1, 2, 3])),
            Some(Call {
                interface: "razer.device.lighting.chroma".into(),
                method: "setStatic".into(),
                args: Args::Rgb(1, 2, 3)
            })
        );
    }
    #[test]
    fn logo_breath_random() {
        let c = logo_zone().call_for(&random(s(Breathing, [0; 3]))).unwrap();
        assert_eq!(
            (c.method.as_str(), c.args),
            ("setLogoBreathRandom", Args::None)
        );
    }
    #[test]
    fn wave_dir_r2l() {
        let mut e = s(Wave, [0; 3]);
        e.wave = WaveDir::RightToLeft;
        assert_eq!(main_zone().call_for(&e).unwrap().args, Args::Int(2));
    }
    #[test]
    fn reactive_long() {
        let mut e = s(Reactive, [9, 9, 9]);
        e.speed = Speed::Long;
        assert_eq!(
            main_zone().call_for(&e).unwrap().args,
            Args::RgbSpeed(9, 9, 9, 3)
        );
    }
    #[test]
    fn starlight_random_speed() {
        let mut e = random(s(Starlight, [0; 3]));
        e.speed = Speed::Short;
        let c = main_zone().call_for(&e).unwrap();
        assert_eq!(
            (c.method.as_str(), c.args),
            ("setStarlightRandom", Args::Byte(1))
        );
    }
    #[test]
    fn ripple_call() {
        let c = main_zone().call_for(&s(Ripple, [4, 5, 6])).unwrap();
        assert_eq!(
            (c.interface.as_str(), c.args),
            (
                "razer.device.lighting.custom",
                Args::RgbDouble(4, 5, 6, 0.05)
            )
        );
    }
    #[test]
    fn ripple_random() {
        let c = main_zone().call_for(&random(s(Ripple, [0; 3]))).unwrap();
        assert_eq!(
            (c.method.as_str(), c.args),
            ("setRippleRandomColour", Args::Double(0.05))
        );
    }
    #[test]
    fn off_and_custom() {
        assert_eq!(
            logo_zone().call_for(&s(Off, [0; 3])).unwrap().method,
            "setLogoNone"
        );
        assert_eq!(main_zone().call_for(&s(Custom, [0; 3])), None);
    }
    #[test]
    fn unsupported_is_none() {
        assert_eq!(logo_zone().call_for(&s(Wave, [0; 3])), None);
    }
    #[test]
    fn parse_effect_families() {
        assert_eq!(parse_effect("static"), Some((Static, Single)));
        assert_eq!(parse_effect("breathSingle"), Some((Breathing, Single)));
        assert_eq!(parse_effect("breathRandom"), Some((Breathing, Random)));
        assert_eq!(parse_effect("breathDual"), Some((Breathing, Single)));
        assert_eq!(parse_effect("breathTriple"), Some((Breathing, Single)));
        assert_eq!(parse_effect("starlightDual"), Some((Starlight, Single)));
        assert_eq!(parse_effect("rippleRandomColour"), Some((Ripple, Random)));
        assert_eq!(parse_effect("none"), Some((Off, Single)));
        assert_eq!(parse_effect("custom"), Some((Custom, Single)));
    }
    #[test]
    fn parse_effect_unknown_is_none() {
        assert_eq!(parse_effect("fire"), None);
        assert_eq!(parse_effect(""), None);
    }
    #[test]
    fn first_colour_handles_short() {
        assert_eq!(first_colour(&[]), None);
        assert_eq!(first_colour(&[1, 2]), None);
        assert_eq!(first_colour(&[1, 2, 3, 4, 5, 6]), Some([1, 2, 3]));
    }
    #[test]
    fn daemon_speed_mapping() {
        assert_eq!(speed_from_daemon(1), Some(Speed::Short));
        assert_eq!(speed_from_daemon(2), Some(Speed::Medium));
        assert_eq!(speed_from_daemon(3), Some(Speed::Long));
        assert_eq!(speed_from_daemon(4), Some(Speed::Long));
        assert_eq!(speed_from_daemon(0), None);
        assert_eq!(speed_from_daemon(5), None);
        assert_eq!(speed_from_daemon(-1), None);
    }
    #[test]
    fn daemon_wave_mapping() {
        assert_eq!(wave_from_daemon(1), Some(WaveDir::LeftToRight));
        assert_eq!(wave_from_daemon(2), Some(WaveDir::RightToLeft));
        assert_eq!(wave_from_daemon(0), None);
        assert_eq!(wave_from_daemon(3), None);
    }
    #[test]
    fn colour_rules() {
        assert!(uses_colour(Static, Single));
        assert!(!uses_colour(Breathing, Random));
        assert!(!uses_colour(Spectrum, Single));
        assert!(!uses_colour(Wave, Single));
        assert!(!uses_colour(Off, Single));
        assert!(uses_colour(Custom, Single));
    }
}
