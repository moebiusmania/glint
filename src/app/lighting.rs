//! Lighting tab wiring: per-device `LightingUi`, card callbacks, daemon calls.

use super::optimistic::Pending;
use super::{App, model, update_model};
use crate::{AppWindow, FxItem, FxKind, KeyItem, KeyRow, ZoneItem};
use glint::daemon::{Daemon, DeviceInfo, DeviceKind};
use glint::model::caps::Zone;
use glint::model::effect::{EffectKind, Variant, WaveDir};
use glint::model::layout::layout_for;
use glint::view::editor;
use glint::view::lighting::{self as lv, LightingUi};
use glint::view::{Slot, common_effects};
use slint::{Color, Model, SharedString};

/// What a change sends to the hardware.
#[derive(Clone, Copy)]
enum Target {
    Effect,
    Brightness,
}

impl App {
    pub(super) fn wire_lighting(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_pick_effect(move |k| match effect_kind(k) {
            // Custom has no effect call: showing it means pushing the painting.
            EffectKind::Custom => app.push_painting(),
            kind => app.change(Target::Effect, |ui| ui.setting.kind = kind),
        });
        let app = self.clone();
        w.on_set_random(move |r| {
            app.change(Target::Effect, |ui| {
                ui.setting.variant = if r { Variant::Random } else { Variant::Single }
            })
        });
        let app = self.clone();
        w.on_set_speed(move |i| {
            app.change(Target::Effect, |ui| {
                ui.setting.speed = lv::speed_from_index(i)
            })
        });
        let app = self.clone();
        w.on_set_wave_r2l(move |r2l| {
            app.change(Target::Effect, |ui| {
                ui.setting.wave = if r2l {
                    WaveDir::RightToLeft
                } else {
                    WaveDir::LeftToRight
                }
            })
        });
        let app = self.clone();
        w.on_pick_colour(move |c| {
            app.change(Target::Effect, |ui| {
                ui.setting.colour = [c.red(), c.green(), c.blue()]
            })
        });
        let app = self.clone();
        w.on_pick_hex(move |text| {
            if let Some(rgb) = lv::parse_hex(&text) {
                app.change(Target::Effect, |ui| ui.setting.colour = rgb);
            }
        });
        let app = self.clone();
        w.on_brightness_released(move |v| {
            app.change(Target::Brightness, |ui| ui.brightness = f64::from(v))
        });
        let app = self.clone();
        w.on_toggle_zone(move |id| app.toggle_zone(&id));
    }

    /// Seed lighting state for devices seen for the first time; forget removed ones.
    pub(super) fn sync_lighting(&self) {
        let s = self.state.borrow();
        let mut map = self.lighting.borrow_mut();
        map.retain(|serial, _| s.devices.iter().any(|d| &d.id.serial == serial));
        for d in &s.devices {
            map.entry(d.id.serial.clone())
                .or_insert_with(|| LightingUi::seed(d));
        }
    }

    /// Push the whole Lighting tab for `d`, key rows and brush included.
    pub(super) fn push_lighting(&self, w: &AppWindow, d: &DeviceInfo) {
        let is_keyboard = d.id.kind == DeviceKind::Keyboard;
        w.set_is_keyboard(is_keyboard);
        self.push_keys(w, d);
        self.push_brush(w, &d.id.serial);
        w.set_brightness_hint(lv::brightness_hint(is_keyboard).into());
        if let Some(ui) = self.lighting.borrow().get(&d.id.serial) {
            push_cards(w, d, ui);
        }
    }

    /// Push `d`'s keycaps, coloured by its painting. Keycaps already built
    /// for `d` are only recoloured, so they (and keyboard focus) stay.
    fn push_keys(&self, w: &AppWindow, d: &DeviceInfo) {
        if self.keys_for.borrow().as_deref() == Some(d.id.serial.as_str()) {
            return self.refresh_keys();
        }
        *self.keys_for.borrow_mut() = Some(d.id.serial.clone());
        let rows = match d.caps.matrix {
            Some(dims) if d.id.kind == DeviceKind::Keyboard => {
                let locale = d.id.layout.as_deref().unwrap_or("en_US");
                layout_for(d.id.vid_pid, locale, dims).rows
            }
            _ => Vec::new(),
        };
        let editors = self.editors.borrow();
        let painting = editors.get(&d.id.serial).map(|e| &e.painting);
        let dims = d.caps.matrix.unwrap_or((0, 0));
        w.set_key_rows(model(rows.into_iter().map(|r| KeyRow {
            keys: model(r.into_iter().map(|k| {
                let row = k.matrix.map_or(-1, |m| i32::from(m.0));
                let col = k.matrix.map_or(-1, |m| i32::from(m.1));
                let mut item = KeyItem {
                    label: k.label.into(),
                    width: k.width,
                    row,
                    col,
                    ..Default::default()
                };
                set_paint(
                    &mut item,
                    painting.and_then(|p| editor::key_colour(p, row, col, dims)),
                );
                item
            })),
        })));
    }

    /// Recolour the selected device's keycaps after its painting changed. The
    /// models are updated in place, so the keycaps (and keyboard focus) stay.
    pub(super) fn refresh_keys(&self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let s = self.state.borrow();
        let Some(d) = s.selected() else { return };
        let editors = self.editors.borrow();
        let Some(painting) = editors.get(&d.id.serial).map(|e| &e.painting) else {
            return;
        };
        let dims = d.caps.matrix.unwrap_or((0, 0));
        for r in w.get_key_rows().iter() {
            for (i, mut item) in r.keys.iter().enumerate() {
                let paint = editor::key_colour(painting, item.row, item.col, dims);
                if item.painted != paint.is_some() || paint.is_some_and(|c| item.colour != rgb(c)) {
                    set_paint(&mut item, paint);
                    r.keys.set_row_data(i, item);
                }
            }
        }
    }

    /// Re-push the cards of the selected device.
    pub(super) fn refresh_cards(&self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let s = self.state.borrow();
        let Some(d) = s.selected() else { return };
        if let Some(ui) = self.lighting.borrow().get(&d.id.serial) {
            push_cards(&w, d, ui);
        }
    }

    /// Re-read the selected device's state and reseed its cards, so they show
    /// the hardware even when the daemon's effect sync changed it meanwhile.
    pub(super) fn reload_selected(&self) {
        let Some((serial, caps)) = self
            .state
            .borrow()
            .selected()
            .map(|d| (d.id.serial.clone(), d.caps.clone()))
        else {
            return;
        };
        let Some(daemon) = self.daemon.borrow().clone() else {
            return;
        };
        let mark = self.stamps.borrow().mark();
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let fresh = daemon.read_state(&serial, &caps).await;
            {
                let mut s = app.state.borrow_mut();
                // Ignore a stale result: the selection moved on while we read,
                // or a change made since would be overwritten by older values.
                if s.selected.as_deref() != Some(serial.as_str())
                    || app.stamps.borrow().changed_since(&serial, mark)
                {
                    return;
                }
                let Some(d) = s.devices.iter_mut().find(|d| d.id.serial == serial) else {
                    return;
                };
                d.state = fresh;
                let mut map = app.lighting.borrow_mut();
                let ui = LightingUi::reseed(d, map.get(&serial));
                map.insert(serial, ui);
            }
            app.refresh_cards();
        });
    }

    fn toggle_zone(&self, id: &str) {
        {
            let s = self.state.borrow();
            let Some(d) = s.selected() else { return };
            let Some(index) = d.caps.zones.iter().position(|z| z.id == id) else {
                return;
            };
            let mut map = self.lighting.borrow_mut();
            let Some(ui) = map.get_mut(&d.id.serial) else {
                return;
            };
            ui.toggle_zone(index);
        }
        self.refresh_cards();
    }

    /// Update the UI at once, then send the change to every selected zone.
    /// On failure the previous state comes back and the card shows the error.
    fn change(&self, target: Target, edit: impl FnOnce(&mut LightingUi)) {
        self.optimistic(
            |app, daemon| {
                let (serial, zones, prev, next) = {
                    let s = app.state.borrow();
                    let d = s.selected()?;
                    let mut map = app.lighting.borrow_mut();
                    let ui = map.get_mut(&d.id.serial)?;
                    let prev = ui.clone();
                    edit(ui);
                    let zones: Vec<Zone> = ui.zones(&d.caps).into_iter().cloned().collect();
                    (d.id.serial.clone(), zones, prev, ui.clone())
                };
                let send = {
                    let (app, serial, prev) = (app.clone(), serial.clone(), prev.clone());
                    move |stamp| async move {
                        let mut sent = Vec::new();
                        let result =
                            send_to(&daemon, &serial, &zones, &next, target, &mut sent).await;
                        let latest = app
                            .stamps
                            .borrow()
                            .is_latest(&serial, Slot::Lighting, stamp);
                        if result.is_err() && latest {
                            // Best effort: put back the zones that took the new setting, so
                            // the hardware matches the reverted cards. Skipped when a newer
                            // change followed: rolling back would overwrite it.
                            let undo: Vec<Zone> =
                                sent.into_iter().map(|i| zones[i].clone()).collect();
                            let _ =
                                send_to(&daemon, &serial, &undo, &prev, target, &mut Vec::new())
                                    .await;
                        }
                        result
                    }
                };
                Some(Pending {
                    serial,
                    slot: Slot::Lighting,
                    prev,
                    send,
                })
            },
            |app, serial, prev| {
                if let Some(ui) = app.lighting.borrow_mut().get_mut(serial) {
                    ui.restore(prev);
                }
            },
            |app, _| app.refresh_cards(),
        );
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
                let Some(call) = z.call_for(&ui.setting) else {
                    continue;
                };
                daemon.apply(serial, &call).await?;
            }
            Target::Brightness if z.has_brightness => {
                daemon.set_brightness(serial, z, ui.brightness).await?
            }
            Target::Brightness => continue,
        }
        sent.push(i);
    }
    Ok(())
}

fn push_cards(w: &AppWindow, d: &DeviceInfo, ui: &LightingUi) {
    let s = &ui.setting;
    let zones = ui.zones(&d.caps);
    update_model(
        w.get_effects(),
        common_effects(&zones)
            .into_iter()
            .map(|k| FxItem {
                kind: fx_kind(k),
                label: effect_label(k).into(),
            })
            .collect(),
        |m| w.set_effects(m),
    );
    update_model(
        w.get_zones(),
        d.caps
            .zones
            .iter()
            .enumerate()
            .map(|(i, z)| ZoneItem {
                id: z.id.clone().into(),
                label: z.label.clone().into(),
                selected: ui.selected_zones.contains(&i),
            })
            .collect(),
        |m| w.set_zones(m),
    );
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

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb_u8(r, g, b)
}

/// A keycap's painted colour; unpainted keys are black.
fn set_paint(item: &mut KeyItem, paint: Option<[u8; 3]>) {
    item.colour = rgb(paint.unwrap_or([0, 0, 0]));
    item.painted = paint.is_some();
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
        assert_eq!(
            labels,
            [
                "Static",
                "Breathing",
                "Spectrum",
                "Wave",
                "Reactive",
                "Starlight",
                "Ripple",
                "Off",
                "Custom"
            ]
        );
    }
}
