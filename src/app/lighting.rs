//! Lighting tab wiring: per-device `LightingUi`, card callbacks, daemon calls.

use super::{App, model};
use crate::{AppWindow, FxItem, FxKind, KeyItem, KeyRow, ZoneItem};
use glint::daemon::{Daemon, DeviceInfo};
use glint::model::caps::Zone;
use glint::model::effect::{EffectKind, Variant, WaveDir};
use glint::model::layout::layout_for;
use glint::view::common_effects;
use glint::view::lighting::{self as lv, LightingUi};
use slint::{Color, SharedString};

/// What a change sends to the hardware.
#[derive(Clone, Copy)]
enum Target {
    Effect,
    Brightness,
}

impl App {
    pub(super) fn wire_lighting(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_pick_effect(move |k| app.change(Target::Effect, |ui| ui.setting.kind = effect_kind(k)));
        let app = self.clone();
        w.on_set_random(move |r| {
            app.change(Target::Effect, |ui| ui.setting.variant = if r { Variant::Random } else { Variant::Single })
        });
        let app = self.clone();
        w.on_set_speed(move |i| app.change(Target::Effect, |ui| ui.setting.speed = lv::speed_from_index(i)));
        let app = self.clone();
        w.on_set_wave_r2l(move |r2l| {
            app.change(Target::Effect, |ui| {
                ui.setting.wave = if r2l { WaveDir::RightToLeft } else { WaveDir::LeftToRight }
            })
        });
        let app = self.clone();
        w.on_pick_colour(move |c| app.change(Target::Effect, |ui| ui.setting.colour = [c.red(), c.green(), c.blue()]));
        let app = self.clone();
        w.on_pick_hex(move |text| {
            if let Some(rgb) = lv::parse_hex(&text) {
                app.change(Target::Effect, |ui| ui.setting.colour = rgb);
            }
        });
        let app = self.clone();
        w.on_brightness_released(move |v| app.change(Target::Brightness, |ui| ui.brightness = f64::from(v)));
        let app = self.clone();
        w.on_toggle_zone(move |id| app.toggle_zone(&id));
    }

    /// Seed lighting state for devices seen for the first time; forget removed ones.
    pub(super) fn sync_lighting(&self) {
        let s = self.state.borrow();
        let mut map = self.lighting.borrow_mut();
        map.retain(|serial, _| s.devices.iter().any(|d| &d.id.serial == serial));
        for d in &s.devices {
            map.entry(d.id.serial.clone()).or_insert_with(|| LightingUi::seed(d));
        }
    }

    /// Push the whole Lighting tab for `d`, key rows included.
    pub(super) fn push_lighting(&self, w: &AppWindow, d: &DeviceInfo) {
        let is_keyboard = d.id.kind == "keyboard";
        w.set_is_keyboard(is_keyboard);
        let rows = match d.caps.matrix {
            Some(dims) if is_keyboard => {
                let locale = d.id.layout.as_deref().unwrap_or("en_US");
                layout_for(d.id.vid_pid, locale, dims).rows
            }
            _ => Vec::new(),
        };
        w.set_key_rows(model(rows.into_iter().map(|r| KeyRow {
            keys: model(r.into_iter().map(|k| KeyItem {
                label: k.label.into(),
                width: k.width,
                row: k.matrix.map_or(-1, |m| i32::from(m.0)),
                col: k.matrix.map_or(-1, |m| i32::from(m.1)),
                colour: Color::from_rgb_u8(0, 0, 0),
                painted: false,
            })),
        })));
        w.set_brightness_hint(lv::brightness_hint(is_keyboard).into());
        if let Some(ui) = self.lighting.borrow().get(&d.id.serial) {
            push_cards(w, d, ui);
        }
    }

    /// Re-push the cards of the selected device.
    fn refresh_cards(&self) {
        let Some(w) = self.window.upgrade() else { return };
        let s = self.state.borrow();
        let Some(d) = s.selected() else { return };
        if let Some(ui) = self.lighting.borrow().get(&d.id.serial) {
            push_cards(&w, d, ui);
        }
    }

    /// Re-read the selected device's state and reseed its cards, so they show
    /// the hardware even when the daemon's effect sync changed it meanwhile.
    pub(super) fn reload_selected(&self) {
        let Some((serial, caps)) = self.state.borrow().selected().map(|d| (d.id.serial.clone(), d.caps.clone())) else {
            return;
        };
        let Some(daemon) = self.daemon.borrow().clone() else { return };
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let Ok(fresh) = daemon.read_state(&serial, &caps).await else { return };
            {
                let mut s = app.state.borrow_mut();
                // Ignore a stale result: the selection moved on while we read.
                if s.selected.as_deref() != Some(serial.as_str()) {
                    return;
                }
                let Some(d) = s.devices.iter_mut().find(|d| d.id.serial == serial) else { return };
                d.state = fresh;
                app.lighting.borrow_mut().insert(serial, LightingUi::seed(d));
            }
            app.refresh_cards();
        });
    }

    fn toggle_zone(&self, id: &str) {
        {
            let s = self.state.borrow();
            let Some(d) = s.selected() else { return };
            let Some(index) = d.caps.zones.iter().position(|z| z.id == id) else { return };
            let mut map = self.lighting.borrow_mut();
            let Some(ui) = map.get_mut(&d.id.serial) else { return };
            ui.toggle_zone(index);
        }
        self.refresh_cards();
    }

    /// Update the UI at once, then send the change to every selected zone.
    /// On failure the previous state comes back and the card shows the error.
    fn change(&self, target: Target, edit: impl FnOnce(&mut LightingUi)) {
        let (serial, zones, prev, next) = {
            let s = self.state.borrow();
            let Some(d) = s.selected() else { return };
            let mut map = self.lighting.borrow_mut();
            let Some(ui) = map.get_mut(&d.id.serial) else { return };
            let prev = ui.clone();
            edit(ui);
            let zones: Vec<Zone> = ui.zones(&d.caps).into_iter().cloned().collect();
            (d.id.serial.clone(), zones, prev, ui.clone())
        };
        self.refresh_cards();
        let Some(daemon) = self.daemon.borrow().clone() else { return };
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let mut sent = Vec::new();
            let result = send_to(&daemon, &serial, &zones, &next, target, &mut sent).await;
            if result.is_err() {
                // Best effort: put back the zones that took the new setting, so
                // the hardware matches the reverted cards.
                let undo: Vec<Zone> = sent.into_iter().map(|i| zones[i].clone()).collect();
                let _ = send_to(&daemon, &serial, &undo, &prev, target, &mut Vec::new()).await;
            }
            app.settle(&serial, &prev, &next, result);
        });
    }

    fn settle(&self, serial: &str, prev: &LightingUi, next: &LightingUi, result: zbus::Result<()>) {
        let error = match result {
            Ok(()) => String::new(),
            Err(e) => {
                if let Some(ui) = self.lighting.borrow_mut().get_mut(serial) {
                    ui.revert_if_current(prev, next);
                }
                lv::apply_error(&e)
            }
        };
        let selected = self.state.borrow().selected.as_deref() == Some(serial);
        if selected && let Some(w) = self.window.upgrade() {
            w.set_card_error(error.into());
            self.refresh_cards();
        }
    }
}

/// Send `ui` to `zones` in order, stopping at the first error. `sent` gets the
/// index of every zone that accepted a call, for rolling back on failure.
async fn send_to(
    daemon: &Daemon,
    serial: &str,
    zones: &[Zone],
    ui: &LightingUi,
    target: Target,
    sent: &mut Vec<usize>,
) -> zbus::Result<()> {
    for (i, z) in zones.iter().enumerate() {
        match target {
            Target::Effect => {
                let Some(call) = z.call_for(&ui.setting) else { continue };
                daemon.apply(serial, &call).await?;
            }
            Target::Brightness if z.has_brightness => daemon.set_brightness(serial, z, ui.brightness).await?,
            Target::Brightness => continue,
        }
        sent.push(i);
    }
    Ok(())
}

fn push_cards(w: &AppWindow, d: &DeviceInfo, ui: &LightingUi) {
    let s = &ui.setting;
    let zones = ui.zones(&d.caps);
    w.set_effects(model(common_effects(&zones).into_iter().map(|k| FxItem {
        kind: fx_kind(k),
        label: effect_label(k).into(),
    })));
    w.set_zones(model(d.caps.zones.iter().enumerate().map(|(i, z)| ZoneItem {
        id: z.id.clone().into(),
        label: z.label.clone().into(),
        selected: ui.selected_zones.contains(&i),
    })));
    w.set_effect(fx_kind(s.kind));
    w.set_random(lv::shows_random(s));
    w.set_speed(lv::speed_index(s.speed));
    w.set_wave_r2l(s.wave == WaveDir::RightToLeft);
    w.set_show_variant(lv::show_variant(s.kind));
    w.set_show_speed(lv::show_speed(s.kind));
    w.set_show_colour(lv::show_colour(s));
    w.set_no_colour_msg(SharedString::from(lv::no_colour_msg(s.kind)));
    let [r, g, b] = s.colour;
    w.set_colour(Color::from_rgb_u8(r, g, b));
    w.set_colour_hex(lv::hex(s.colour).into());
    w.set_show_brightness(zones.iter().any(|z| z.has_brightness));
    w.set_brightness(ui.brightness as f32);
}

fn effect_label(k: EffectKind) -> &'static str {
    match k {
        EffectKind::Static => "Static",
        EffectKind::Breathing => "Breathing",
        EffectKind::Spectrum => "Spectrum",
        EffectKind::Wave => "Wave",
        EffectKind::Reactive => "Reactive",
        EffectKind::Starlight => "Starlight",
        EffectKind::Ripple => "Ripple",
        EffectKind::Off => "Off",
        EffectKind::Custom => "Custom",
    }
}

fn fx_kind(k: EffectKind) -> FxKind {
    match k {
        EffectKind::Static => FxKind::Static,
        EffectKind::Breathing => FxKind::Breathing,
        EffectKind::Spectrum => FxKind::Spectrum,
        EffectKind::Wave => FxKind::Wave,
        EffectKind::Reactive => FxKind::Reactive,
        EffectKind::Starlight => FxKind::Starlight,
        EffectKind::Ripple => FxKind::Ripple,
        EffectKind::Off => FxKind::Off,
        EffectKind::Custom => FxKind::Custom,
    }
}

fn effect_kind(k: FxKind) -> EffectKind {
    match k {
        FxKind::Static => EffectKind::Static,
        FxKind::Breathing => EffectKind::Breathing,
        FxKind::Spectrum => EffectKind::Spectrum,
        FxKind::Wave => EffectKind::Wave,
        FxKind::Reactive => EffectKind::Reactive,
        FxKind::Starlight => EffectKind::Starlight,
        FxKind::Ripple => EffectKind::Ripple,
        FxKind::Off => EffectKind::Off,
        FxKind::Custom => EffectKind::Custom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [EffectKind; 9] = [
        EffectKind::Static,
        EffectKind::Breathing,
        EffectKind::Spectrum,
        EffectKind::Wave,
        EffectKind::Reactive,
        EffectKind::Starlight,
        EffectKind::Ripple,
        EffectKind::Off,
        EffectKind::Custom,
    ];

    #[test]
    fn fx_kind_roundtrip() {
        for k in ALL {
            assert_eq!(effect_kind(fx_kind(k)), k);
        }
    }

    #[test]
    fn effect_labels() {
        let labels: Vec<_> = ALL.into_iter().map(effect_label).collect();
        assert_eq!(labels, ["Static", "Breathing", "Spectrum", "Wave", "Reactive", "Starlight", "Ripple", "Off", "Custom"]);
    }
}
