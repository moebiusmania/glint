use super::effect::{Args, Call, EffectKind, EffectSetting, Variant};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Zone {
    pub id: String,
    pub label: String,
    pub prefix: String,
    pub effects: Vec<EffectKind>,
    pub methods: HashMap<String, String>,
    pub has_brightness: bool,
}

#[derive(Debug, Clone)]
pub struct Capabilities {
    pub zones: Vec<Zone>,
    pub matrix: Option<(u8, u8)>,
    pub dpi: bool,
    pub poll_rate: bool,
}

impl Zone {
    /// The daemon call that applies `s` to this zone; `None` for Custom
    /// (handled by painting) or when the zone lacks the method.
    pub fn call_for(&self, s: &EffectSetting) -> Option<Call> {
        let p = &self.prefix;
        let [r, g, b] = s.colour;
        let random = s.variant == Variant::Random;
        let (method, args) = match s.kind {
            EffectKind::Static => (format!("set{p}Static"), Args::Rgb(r, g, b)),
            EffectKind::Breathing if random => (format!("set{p}BreathRandom"), Args::None),
            EffectKind::Breathing => (format!("set{p}BreathSingle"), Args::Rgb(r, g, b)),
            EffectKind::Spectrum => (format!("set{p}Spectrum"), Args::None),
            EffectKind::Wave => (format!("set{p}Wave"), Args::Int(s.wave.byte().into())),
            EffectKind::Reactive => (
                format!("set{p}Reactive"),
                Args::RgbSpeed(r, g, b, s.speed.byte()),
            ),
            EffectKind::Starlight if random => {
                (format!("set{p}StarlightRandom"), Args::Byte(s.speed.byte()))
            }
            EffectKind::Starlight => (
                format!("set{p}StarlightSingle"),
                Args::RgbSpeed(r, g, b, s.speed.byte()),
            ),
            EffectKind::Ripple if random => {
                ("setRippleRandomColour".into(), Args::Double(RIPPLE_REFRESH))
            }
            EffectKind::Ripple => ("setRipple".into(), Args::RgbDouble(r, g, b, RIPPLE_REFRESH)),
            EffectKind::Off => (format!("set{p}None"), Args::None),
            EffectKind::Custom => return None,
        };
        let interface = self.methods.get(&method)?.clone();
        Some(Call {
            interface,
            method,
            args,
        })
    }
}

const RIPPLE_REFRESH: f64 = 0.05;

#[derive(Debug, thiserror::Error)]
pub enum CapsError {
    #[error("invalid introspection XML: {0}")]
    Xml(String),
}

const PREFIXES: [&str; 6] = ["", "Logo", "Scroll", "Backlight", "Left", "Right"];

fn label(prefix: &str) -> String {
    match prefix {
        "" => "Keyboard".into(),
        "Scroll" => "Scroll wheel".into(),
        p => p.into(),
    }
}

pub fn capabilities(xml: &str, matrix_dims: Option<(u8, u8)>) -> Result<Capabilities, CapsError> {
    let node =
        zbus_xml::Node::from_reader(xml.as_bytes()).map_err(|e| CapsError::Xml(e.to_string()))?;
    let mut all: HashMap<String, String> = HashMap::new();
    for iface in node.interfaces() {
        let name = iface.name().to_string();
        for m in iface.methods() {
            all.insert(m.name().to_string(), name.clone());
        }
    }
    let lighting: HashMap<String, String> = all
        .iter()
        .filter(|(_, i)| i.starts_with("razer.device.lighting."))
        .map(|(m, i)| (m.clone(), i.clone()))
        .collect();
    let matrix = matrix_dims.filter(|&(r, c)| u32::from(r) * u32::from(c) > 1);

    let mut zones = Vec::new();
    for p in PREFIXES {
        let has = |suffix: &str| lighting.contains_key(&format!("set{p}{suffix}"));
        if !(has("Static") || has("Spectrum")) {
            continue;
        }
        let candidates = [
            (EffectKind::Static, has("Static")),
            (EffectKind::Breathing, has("BreathSingle")),
            (EffectKind::Spectrum, has("Spectrum")),
            (EffectKind::Wave, has("Wave")),
            (EffectKind::Reactive, has("Reactive")),
            (EffectKind::Starlight, has("StarlightSingle")),
            (EffectKind::Ripple, p.is_empty() && has("Ripple")),
            (EffectKind::Off, has("None")),
            (EffectKind::Custom, p.is_empty() && matrix.is_some()),
        ];
        let effects = candidates
            .into_iter()
            .filter(|c| c.1)
            .map(|c| c.0)
            .collect();
        let methods = if p.is_empty() {
            lighting.clone()
        } else {
            lighting
                .iter()
                .filter(|(m, _)| {
                    m.starts_with(&format!("set{p}")) || m.starts_with(&format!("get{p}"))
                })
                .map(|(m, i)| (m.clone(), i.clone()))
                .collect()
        };
        zones.push(Zone {
            id: if p.is_empty() {
                "main".into()
            } else {
                p.to_lowercase()
            },
            label: label(p),
            prefix: p.into(),
            effects,
            methods,
            has_brightness: has("Brightness"),
        });
    }
    Ok(Capabilities {
        zones,
        matrix,
        dpi: ["setDPI", "getDPI", "maxDPI"]
            .iter()
            .all(|m| all.contains_key(*m)),
        poll_rate: all.contains_key("setPollRate"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use EffectKind::*;

    const HUNTSMAN: &str = include_str!("../../tests/fixtures/huntsman_mini.xml");
    const DEATHADDER: &str = include_str!("../../tests/fixtures/deathadder_v2.xml");

    #[test]
    fn huntsman_caps() {
        let c = capabilities(HUNTSMAN, Some((5, 15))).unwrap();
        assert_eq!(c.zones.len(), 1);
        let z = &c.zones[0];
        assert_eq!(z.id, "main");
        assert_eq!(
            z.effects,
            vec![
                Static, Breathing, Spectrum, Wave, Reactive, Starlight, Ripple, Off, Custom
            ]
        );
        assert_eq!(z.methods["setRipple"], "razer.device.lighting.custom");
        assert_eq!(
            z.methods["setBrightness"],
            "razer.device.lighting.brightness"
        );
        assert!(z.has_brightness);
        assert_eq!(c.matrix, Some((5, 15)));
        assert!(!c.dpi && !c.poll_rate);
    }

    #[test]
    fn deathadder_caps() {
        let c = capabilities(DEATHADDER, None).unwrap();
        let ids: Vec<_> = c.zones.iter().map(|z| z.id.as_str()).collect();
        assert_eq!(ids, ["logo", "scroll"]);
        for z in &c.zones {
            assert_eq!(z.effects, vec![Static, Breathing, Spectrum, Reactive, Off]);
            assert!(z.has_brightness);
        }
        assert_eq!(c.matrix, None);
        assert!(c.dpi && c.poll_rate);
    }

    #[test]
    fn matrix_1x1_is_none() {
        assert_eq!(capabilities(HUNTSMAN, Some((1, 1))).unwrap().matrix, None);
    }

    #[test]
    fn bad_xml_errors() {
        assert!(capabilities("<nope", None).is_err());
    }
}
