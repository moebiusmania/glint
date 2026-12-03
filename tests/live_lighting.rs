//! Hardware-changing check of the Lighting tab's apply path against the running
//! daemon: `LightingUi` -> `call_for` -> `Daemon::apply` / `set_brightness`, read
//! back with `read_state`. The daemon's effect sync (which copies effects and
//! brightness to the other devices) is off while a test runs. Afterwards the
//! device goes back to static green at its original brightness and sync to its
//! original setting, even on failure. Run with `just live`.
use glint::daemon::{Daemon, DeviceInfo};
use glint::model::effect::{EffectKind, EffectSetting, Speed, Variant, WaveDir};
use glint::model::paint::{Painting, key_row, key_rows};
use glint::view::editor;
use glint::view::lighting::LightingUi;
use std::sync::{Mutex, MutexGuard};
use zbus::block_on;

mod common;

const GREEN: [u8; 3] = [68, 214, 44];

/// Tests share the keyboard and the daemon-wide sync flag, so they run one at a time.
static LOCK: Mutex<()> = Mutex::new(());

/// Puts every zone of `serial` back to static green at its original brightness,
/// then restores the daemon's effect sync. Holds `LOCK` until restored.
struct Restore {
    daemon: Daemon,
    device: DeviceInfo,
    bus: zbus::Connection,
    sync: bool,
    _lock: MutexGuard<'static, ()>,
}

async fn set_sync(bus: &zbus::Connection, on: bool) {
    bus.call_method(
        Some("org.razer"),
        "/org/razer",
        Some("razer.devices"),
        "syncEffects",
        &(on,),
    )
    .await
    .unwrap();
}

impl Drop for Restore {
    fn drop(&mut self) {
        block_on(async {
            let mut ui = LightingUi::seed(&self.device);
            ui.setting = setting(EffectKind::Static, Variant::Single);
            for call in ui.calls(&self.device.caps) {
                self.daemon
                    .apply(&self.device.id.serial, &call)
                    .await
                    .unwrap();
            }
            for (z, st) in self.device.caps.zones.iter().zip(&self.device.state.zones) {
                if let Some(b) = st.brightness {
                    self.daemon
                        .set_brightness(&self.device.id.serial, z, b)
                        .await
                        .unwrap();
                }
            }
            set_sync(&self.bus, self.sync).await;
        });
    }
}

/// Connect, load the device and turn effect sync off. The guard must be dropped
/// outside `block_on`, so this runs before the test body enters it.
fn connect(serial: &str) -> (Daemon, DeviceInfo, Restore) {
    let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    block_on(async {
        let d = Daemon::connect().await.unwrap();
        let dev = d.load(serial).await.unwrap();
        let bus = zbus::Connection::session().await.unwrap();
        let reply = bus
            .call_method(
                Some("org.razer"),
                "/org/razer",
                Some("razer.devices"),
                "getSyncEffects",
                &(),
            )
            .await
            .unwrap();
        let sync: bool = reply.body().deserialize().unwrap();
        set_sync(&bus, false).await;
        let restore = Restore {
            daemon: d.clone(),
            device: dev.clone(),
            bus,
            sync,
            _lock: lock,
        };
        (d, dev, restore)
    })
}

fn setting(kind: EffectKind, variant: Variant) -> EffectSetting {
    EffectSetting {
        kind,
        colour: GREEN,
        variant,
        speed: Speed::Medium,
        wave: WaveDir::LeftToRight,
    }
}

async fn apply(d: &Daemon, dev: &DeviceInfo, ui: &LightingUi) {
    for call in ui.calls(&dev.caps) {
        d.apply(&dev.id.serial, &call)
            .await
            .unwrap_or_else(|e| panic!("{}: {e}", call.method));
    }
}

async fn effects(d: &Daemon, dev: &DeviceInfo) -> Vec<Option<(EffectKind, Variant)>> {
    d.read_state(&dev.id.serial, &dev.caps)
        .await
        .zones
        .iter()
        .map(|z| z.effect)
        .collect()
}

#[test]
#[ignore]
fn keyboard_effects_apply() {
    let kb = common::keyboard();
    let (d, dev, _restore) = connect(&kb);
    block_on(async {
        let mut ui = LightingUi::seed(&dev);
        use EffectKind::*;
        use Variant::*;
        let cases = [
            (Breathing, Single, Speed::Medium, WaveDir::LeftToRight),
            (Breathing, Random, Speed::Medium, WaveDir::LeftToRight),
            (Spectrum, Single, Speed::Medium, WaveDir::LeftToRight),
            (Wave, Single, Speed::Medium, WaveDir::RightToLeft),
            (Reactive, Single, Speed::Long, WaveDir::LeftToRight),
            (Starlight, Single, Speed::Short, WaveDir::LeftToRight),
            (Starlight, Random, Speed::Long, WaveDir::LeftToRight),
            (Ripple, Single, Speed::Medium, WaveDir::LeftToRight),
            (Ripple, Random, Speed::Medium, WaveDir::LeftToRight),
            (Off, Single, Speed::Medium, WaveDir::LeftToRight),
            (Static, Single, Speed::Medium, WaveDir::LeftToRight),
        ];
        for (kind, variant, speed, wave) in cases {
            ui.setting = EffectSetting {
                kind,
                colour: [255, 0, 0],
                variant,
                speed,
                wave,
            };
            apply(&d, &dev, &ui).await;
            assert_eq!(
                effects(&d, &dev).await,
                [Some((kind, variant))],
                "{kind:?} {variant:?}"
            );
            // Speed and wave direction read back, so the cards seed from them.
            let z = d.read_state(&kb, &dev.caps).await.zones.remove(0);
            if kind == Wave {
                assert_eq!(z.wave, Some(wave), "wave direction");
            }
            if matches!(kind, Reactive | Starlight) {
                assert_eq!(z.speed, Some(speed), "{kind:?} {variant:?} speed");
            }
        }
        let main = &dev.caps.zones[0];
        d.set_brightness(&kb, main, 40.0).await.unwrap();
        let b = d.read_state(&kb, &dev.caps).await.zones[0]
            .brightness
            .unwrap();
        assert!((b - 40.0).abs() < 1.0, "brightness {b}");
    });
}

#[test]
#[ignore]
fn mouse_selected_zones_only() {
    let (d, dev, _restore) = connect(&common::mouse());
    block_on(async {
        let mut ui = LightingUi::seed(&dev);
        ui.setting = setting(EffectKind::Static, Variant::Single);
        apply(&d, &dev, &ui).await;

        // Logo only.
        ui.toggle_zone(1);
        ui.setting = setting(EffectKind::Breathing, Variant::Single);
        apply(&d, &dev, &ui).await;
        assert_eq!(
            effects(&d, &dev).await,
            [
                Some((EffectKind::Breathing, Variant::Single)),
                Some((EffectKind::Static, Variant::Single))
            ]
        );

        // Both zones.
        ui.toggle_zone(1);
        ui.setting = setting(EffectKind::Spectrum, Variant::Single);
        apply(&d, &dev, &ui).await;
        assert_eq!(
            effects(&d, &dev).await,
            [Some((EffectKind::Spectrum, Variant::Single)); 2]
        );
    });
}

/// The Key editor's push path: a click's single row, then fill and clear
/// (every row), each followed by `setCustom`, all accepted by the daemon.
/// The daemon doesn't remember setCustom: getEffect keeps reporting the last
/// named effect, which is why Glint keeps its own Custom selection
/// (`LightingUi::reseed`). Uses an in-memory painting only, so no file under
/// ~/.config is written.
#[test]
#[ignore]
fn keyboard_painting_pushes() {
    let kb = common::keyboard();
    let (d, dev, _restore) = connect(&kb);
    let dims = dev.caps.matrix.expect("keyboard has a matrix");
    block_on(async {
        let before = effects(&d, &dev).await;
        let mut p = Painting::default();
        // Esc, then Enter, as the editor's key clicks would send them.
        for (row, col) in [(0, 1), (2, 14)] {
            let r = editor::click(&mut p, row, col, [255, 0, 255], dims).unwrap();
            d.push_rows(&kb, &[key_row(&p, r, dims.1)]).await.unwrap();
        }
        p.fill(dims.0, dims.1, [0, 0, 255]);
        d.push_rows(&kb, &key_rows(&p, dims.0, dims.1))
            .await
            .unwrap();
        p.clear();
        d.push_rows(&kb, &key_rows(&p, dims.0, dims.1))
            .await
            .unwrap();
        assert_eq!(
            effects(&d, &dev).await,
            before,
            "daemon reports the last named effect after setCustom"
        );
    });
}

#[test]
#[ignore]
fn effect_sync_round_trips() {
    block_on(async {
        let d = Daemon::connect().await.unwrap();
        let was = d.sync_effects().await.unwrap();
        d.set_sync_effects(!was).await.unwrap();
        let flipped = d.sync_effects().await.unwrap();
        d.set_sync_effects(was).await.unwrap();
        assert_eq!(flipped, !was);
        assert_eq!(d.sync_effects().await.unwrap(), was);
    });
}
