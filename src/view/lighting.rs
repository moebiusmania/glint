//! Lighting tab derivations: per-device UI state and which controls show.

use crate::daemon::DeviceInfo;
use crate::model::caps::{Capabilities, Zone};
use crate::model::effect::{Call, EffectKind, EffectSetting, Speed, Variant, WaveDir, uses_colour};

pub const ACCENT: [u8; 3] = [0x44, 0xd6, 0x2c];

/// What the Lighting tab shows and applies for one device.
#[derive(Debug, Clone, PartialEq)]
pub struct LightingUi {
    pub setting: EffectSetting,
    /// Indices into `Capabilities::zones`, ascending, never empty when the device has zones.
    pub selected_zones: Vec<usize>,
    /// 0..100, as the daemon reports it.
    pub brightness: f64,
}

impl LightingUi {
    /// Seed from the hardware: effect, variant, colour, speed, wave direction
    /// and brightness of the first zone (Static, the accent, Medium, left to
    /// right and 100% when unknown), every zone selected.
    pub fn seed(d: &DeviceInfo) -> LightingUi {
        let first = d.state.zones.first();
        let (kind, variant) = first
            .and_then(|z| z.effect)
            .unwrap_or((EffectKind::Static, Variant::Single));
        // A black "colour" is what the daemon reports for no colour (e.g. after Off).
        let colour = first
            .and_then(|z| z.colour)
            .filter(|c| *c != [0, 0, 0])
            .unwrap_or(ACCENT);
        LightingUi {
            setting: EffectSetting {
                kind,
                colour,
                variant,
                speed: first.and_then(|z| z.speed).unwrap_or(Speed::Medium),
                wave: first.and_then(|z| z.wave).unwrap_or(WaveDir::LeftToRight),
            },
            selected_zones: (0..d.caps.zones.len()).collect(),
            brightness: first.and_then(|z| z.brightness).unwrap_or(100.0),
        }
    }

    /// Seed again from fresh hardware state, keeping a Custom selection: the
    /// daemon never reports `custom` (setCustom isn't remembered, so getEffect
    /// keeps the last named effect), so Glint's own record is all there is.
    pub fn reseed(d: &DeviceInfo, prev: Option<&LightingUi>) -> LightingUi {
        let mut ui = LightingUi::seed(d);
        if prev.is_some_and(|p| p.setting.kind == EffectKind::Custom) {
            ui.setting.kind = EffectKind::Custom;
        }
        ui
    }

    pub fn zones<'a>(&self, caps: &'a Capabilities) -> Vec<&'a Zone> {
        self.selected_zones
            .iter()
            .filter_map(|&i| caps.zones.get(i))
            .collect()
    }

    /// The daemon calls that apply the setting to every selected zone.
    /// Custom gives none: painting is pushed separately.
    pub fn calls(&self, caps: &Capabilities) -> Vec<Call> {
        self.zones(caps)
            .iter()
            .filter_map(|z| z.call_for(&self.setting))
            .collect()
    }

    /// After a failed change from `prev` to `next`: put `prev` back, unless a
    /// newer change has replaced `next` since (that change owns the state).
    /// Returns whether it reverted.
    pub fn revert_if_current(&mut self, prev: &LightingUi, next: &LightingUi) -> bool {
        if self != next {
            return false;
        }
        *self = prev.clone();
        true
    }

    /// Toggle a zone's selection; deselecting the last selected zone is ignored.
    pub fn toggle_zone(&mut self, index: usize) {
        if let Some(pos) = self.selected_zones.iter().position(|&i| i == index) {
            if self.selected_zones.len() > 1 {
                self.selected_zones.remove(pos);
            }
        } else {
            self.selected_zones.push(index);
            self.selected_zones.sort_unstable();
        }
    }
}

/// After a multi-zone change to `next` failed part-way: whether to put the
/// zones that took it back to the previous setting. Only while `next` is still
/// the device's state (`current`); otherwise a newer change owns the hardware.
pub fn rolls_back(current: Option<&LightingUi>, next: &LightingUi) -> bool {
    current == Some(next)
}

/// Single / Random sub-choice.
pub fn show_variant(kind: EffectKind) -> bool {
    matches!(
        kind,
        EffectKind::Breathing | EffectKind::Starlight | EffectKind::Ripple
    )
}

/// Short / Medium / Long sub-choice.
pub fn show_speed(kind: EffectKind) -> bool {
    matches!(kind, EffectKind::Reactive | EffectKind::Starlight)
}

/// Whether the preview should use rotating hues: only for effects that have a
/// Random variant, so a leftover `Random` doesn't leak into Static or Reactive.
pub fn shows_random(s: &EffectSetting) -> bool {
    show_variant(s.kind) && s.variant == Variant::Random
}

/// Whether the Lighting tab offers a colour. Custom's colours are per key and
/// set in the Key editor (it keeps its own brush card), so none here.
pub fn show_colour(s: &EffectSetting) -> bool {
    s.kind != EffectKind::Custom && uses_colour(s.kind, s.variant)
}

/// Shown in place of the swatches when the effect has no colour.
pub fn no_colour_msg(kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::Off => "Lighting is off for this device.",
        EffectKind::Custom => "Per-key colours are set in the Key editor.",
        _ => "This effect cycles through colours, so it has no single colour.",
    }
}

pub fn brightness_hint(is_keyboard: bool) -> &'static str {
    if is_keyboard {
        "Applies to every lighting zone on this device."
    } else {
        "Applies to the selected zones."
    }
}

pub fn apply_error(e: &impl std::fmt::Display) -> String {
    format!("Couldn't apply: {e}")
}

pub fn speed_index(s: Speed) -> i32 {
    match s {
        Speed::Short => 0,
        Speed::Medium => 1,
        Speed::Long => 2,
    }
}

/// Out-of-range indices clamp to the nearest speed.
pub fn speed_from_index(i: i32) -> Speed {
    match i {
        ..=0 => Speed::Short,
        1 => Speed::Medium,
        _ => Speed::Long,
    }
}

/// `#rrggbb` or `rrggbb`, any case, surrounding whitespace ignored.
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::{DeviceState, Identity, ZoneState};
    use crate::model::caps::capabilities;
    use crate::model::effect::Args;
    use EffectKind::*;

    fn device(xml: &str, dims: Option<(u8, u8)>, zone: ZoneState) -> DeviceInfo {
        let caps = capabilities(xml, dims).unwrap();
        DeviceInfo {
            id: Identity {
                serial: "S".into(),
                name: "n".into(),
                kind: "k".into(),
                firmware: String::new(),
                driver: String::new(),
                vid_pid: (0, 0),
                layout: None,
            },
            state: DeviceState {
                zones: vec![zone; caps.zones.len()],
                dpi: None,
                poll_rate: None,
            },
            caps,
        }
    }
    fn kb(zone: ZoneState) -> DeviceInfo {
        device(
            include_str!("../../tests/fixtures/huntsman_mini.xml"),
            Some((5, 15)),
            zone,
        )
    }
    fn mouse(zone: ZoneState) -> DeviceInfo {
        device(
            include_str!("../../tests/fixtures/deathadder_v2.xml"),
            None,
            zone,
        )
    }
    fn zs(effect: Option<(EffectKind, Variant)>, colour: Option<[u8; 3]>) -> ZoneState {
        ZoneState {
            effect,
            colour,
            brightness: Some(62.0),
            speed: None,
            wave: None,
        }
    }

    #[test]
    fn seed_from_hardware() {
        let ui = LightingUi::seed(&kb(zs(
            Some((Breathing, Variant::Single)),
            Some([255, 0, 0]),
        )));
        assert_eq!(ui.setting.kind, Breathing);
        assert_eq!(ui.setting.variant, Variant::Single);
        assert_eq!(ui.setting.colour, [255, 0, 0]);
        assert_eq!(ui.selected_zones, vec![0]);
        assert_eq!(ui.brightness, 62.0);
    }

    #[test]
    fn seed_defaults_to_static_accent() {
        let ui = LightingUi::seed(&mouse(zs(None, None)));
        assert_eq!(
            (ui.setting.kind, ui.setting.variant, ui.setting.colour),
            (Static, Variant::Single, ACCENT)
        );
        assert_eq!(ui.selected_zones, vec![0, 1]);
    }

    #[test]
    fn seed_speed_and_wave_from_hardware() {
        let z = ZoneState {
            speed: Some(Speed::Long),
            wave: Some(WaveDir::RightToLeft),
            ..zs(None, None)
        };
        let ui = LightingUi::seed(&kb(z));
        assert_eq!(
            (ui.setting.speed, ui.setting.wave),
            (Speed::Long, WaveDir::RightToLeft)
        );
        let ui = LightingUi::seed(&kb(zs(None, None)));
        assert_eq!(
            (ui.setting.speed, ui.setting.wave),
            (Speed::Medium, WaveDir::LeftToRight)
        );
    }

    #[test]
    fn seed_unknown_brightness_is_full() {
        // A failed read must not show 0%.
        let ui = LightingUi::seed(&kb(ZoneState {
            brightness: None,
            ..zs(None, None)
        }));
        assert_eq!(ui.brightness, 100.0);
    }

    #[test]
    fn seed_black_colour_is_accent() {
        let ui = LightingUi::seed(&kb(zs(Some((Off, Variant::Single)), Some([0, 0, 0]))));
        assert_eq!((ui.setting.kind, ui.setting.colour), (Off, ACCENT));
    }

    #[test]
    fn seed_random_variant_kept() {
        let ui = LightingUi::seed(&kb(zs(Some((Starlight, Variant::Random)), None)));
        assert_eq!(
            (ui.setting.kind, ui.setting.variant),
            (Starlight, Variant::Random)
        );
    }

    #[test]
    fn reseed_keeps_custom() {
        // After setCustom the daemon still reports the last named effect.
        let k = kb(zs(Some((Static, Variant::Single)), Some([255, 0, 0])));
        let mut prev = LightingUi::seed(&k);
        assert_eq!(LightingUi::reseed(&k, Some(&prev)).setting.kind, Static);
        prev.setting.kind = Custom;
        let ui = LightingUi::reseed(&k, Some(&prev));
        assert_eq!((ui.setting.kind, ui.setting.colour), (Custom, [255, 0, 0]));
        assert_eq!(LightingUi::reseed(&k, None).setting.kind, Static);
    }

    #[test]
    fn toggle_zone_keeps_last() {
        let mut ui = LightingUi::seed(&mouse(zs(None, None)));
        ui.toggle_zone(0);
        assert_eq!(ui.selected_zones, vec![1]);
        ui.toggle_zone(1);
        assert_eq!(ui.selected_zones, vec![1], "last zone stays selected");
        ui.toggle_zone(0);
        assert_eq!(ui.selected_zones, vec![0, 1]);
    }

    #[test]
    fn revert_when_still_current() {
        let prev = LightingUi::seed(&kb(zs(None, None)));
        let mut next = prev.clone();
        next.setting.kind = Spectrum;
        let mut ui = next.clone();
        assert!(ui.revert_if_current(&prev, &next));
        assert_eq!(ui, prev);
    }

    #[test]
    fn revert_skipped_after_newer_change() {
        let prev = LightingUi::seed(&kb(zs(None, None)));
        let mut next = prev.clone();
        next.setting.kind = Spectrum;
        let mut ui = next.clone();
        ui.setting.kind = Off; // a newer change landed before the failure came back
        let newer = ui.clone();
        assert!(!ui.revert_if_current(&prev, &next));
        assert_eq!(ui, newer);
    }

    #[test]
    fn hardware_rollback_only_while_current() {
        let prev = LightingUi::seed(&kb(zs(None, None)));
        let mut next = prev.clone();
        next.setting.kind = Spectrum;
        assert!(rolls_back(Some(&next), &next));
        let mut newer = next.clone();
        newer.setting.kind = Off; // a newer change owns the hardware now
        assert!(!rolls_back(Some(&newer), &next));
        assert!(!rolls_back(None, &next), "device gone");
    }

    #[test]
    fn random_only_for_variant_effects() {
        let mut s = LightingUi::seed(&kb(zs(None, None))).setting;
        s.variant = Variant::Random;
        for (kind, random) in [
            (Breathing, true),
            (Starlight, true),
            (Ripple, true),
            (Static, false),
            (Reactive, false),
            (Spectrum, false),
        ] {
            s.kind = kind;
            assert_eq!(shows_random(&s), random, "{kind:?}");
        }
        s.kind = Breathing;
        s.variant = Variant::Single;
        assert!(!shows_random(&s));
    }

    #[test]
    fn calls_only_for_selected_zones() {
        let m = mouse(zs(None, Some([1, 2, 3])));
        let mut ui = LightingUi::seed(&m);
        let methods = |ui: &LightingUi| {
            ui.calls(&m.caps)
                .into_iter()
                .map(|c| c.method)
                .collect::<Vec<_>>()
        };
        assert_eq!(methods(&ui), ["setLogoStatic", "setScrollStatic"]);
        ui.toggle_zone(1);
        assert_eq!(methods(&ui), ["setLogoStatic"]);
        assert_eq!(ui.calls(&m.caps)[0].args, Args::Rgb(1, 2, 3));
    }

    #[test]
    fn calls_custom_is_empty() {
        let k = kb(zs(None, None));
        let mut ui = LightingUi::seed(&k);
        ui.setting.kind = Custom;
        assert!(ui.calls(&k.caps).is_empty());
    }

    #[test]
    fn sub_controls() {
        let shown = |f: fn(EffectKind) -> bool| {
            [
                Static, Breathing, Spectrum, Wave, Reactive, Starlight, Ripple, Off, Custom,
            ]
            .into_iter()
            .filter(|k| f(*k))
            .collect::<Vec<_>>()
        };
        assert_eq!(shown(show_variant), [Breathing, Starlight, Ripple]);
        assert_eq!(shown(show_speed), [Reactive, Starlight]);
    }

    #[test]
    fn colour_card_and_message() {
        let mut s = LightingUi::seed(&kb(zs(None, None))).setting;
        assert!(show_colour(&s));
        s.kind = Breathing;
        s.variant = Variant::Random;
        assert!(!show_colour(&s));
        assert_eq!(no_colour_msg(Off), "Lighting is off for this device.");
        assert_eq!(
            no_colour_msg(Spectrum),
            "This effect cycles through colours, so it has no single colour."
        );
        assert_eq!(
            no_colour_msg(Breathing),
            "This effect cycles through colours, so it has no single colour."
        );
    }

    #[test]
    fn custom_hides_colour_card() {
        // The Lighting tab sends nothing for Custom, so it must not offer a colour.
        let mut s = LightingUi::seed(&kb(zs(None, None))).setting;
        s.kind = Custom;
        assert!(!show_colour(&s));
        assert_eq!(
            no_colour_msg(Custom),
            "Per-key colours are set in the Key editor."
        );
    }

    #[test]
    fn hints_and_error() {
        assert_eq!(
            brightness_hint(true),
            "Applies to every lighting zone on this device."
        );
        assert_eq!(brightness_hint(false), "Applies to the selected zones.");
        assert_eq!(apply_error(&"boom"), "Couldn't apply: boom");
    }

    #[test]
    fn speed_index_roundtrip() {
        for s in [Speed::Short, Speed::Medium, Speed::Long] {
            assert_eq!(speed_from_index(speed_index(s)), s);
        }
        assert_eq!(speed_from_index(-4), Speed::Short);
        assert_eq!(speed_from_index(9), Speed::Long);
    }

    #[test]
    fn hex_parse_and_format() {
        assert_eq!(parse_hex("#44d62c"), Some([0x44, 0xd6, 0x2c]));
        assert_eq!(parse_hex(" FF2D55 "), Some([0xff, 0x2d, 0x55]));
        assert_eq!(parse_hex("#44d62"), None);
        assert_eq!(parse_hex("#44d62g"), None);
        assert_eq!(parse_hex("#ééé"), None);
        assert_eq!(parse_hex(""), None);
        assert_eq!(hex([0x44, 0xd6, 0x2c]), "#44d62c");
    }
}
