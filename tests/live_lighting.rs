//! Hardware-changing check of the Lighting tab's apply path against the running
//! daemon: `LightingUi` -> `call_for` -> `Daemon::apply` / `set_brightness`, read
//! back with `read_state`. The daemon's effect sync (which copies effects and
//! brightness to the other devices) is off while a test runs. Afterwards the
//! device goes back to static green at its original brightness and sync to its
//! original setting, even on failure. Run with `just live`.
use glint::daemon::{Daemon, DeviceInfo};
use glint::model::effect::{EffectKind, EffectSetting, Speed, Variant, WaveDir};
use glint::view::lighting::LightingUi;
use zbus::block_on;

const KEYBOARD: &str = "PM2502F89300202";
const MOUSE: &str = "PM2003H14433498";
const GREEN: [u8; 3] = [68, 214, 44];

/// Puts every zone of `serial` back to static green at its original brightness,
/// then restores the daemon's effect sync.
struct Restore {
    daemon: Daemon,
    device: DeviceInfo,
    bus: zbus::Connection,
    sync: bool,
}

async fn set_sync(bus: &zbus::Connection, on: bool) {
    bus.call_method(Some("org.razer"), "/org/razer", Some("razer.devices"), "syncEffects", &(on,)).await.unwrap();
}

impl Drop for Restore {
    fn drop(&mut self) {
        block_on(async {
            let mut ui = LightingUi::seed(&self.device);
            ui.setting = setting(EffectKind::Static, Variant::Single);
            for call in ui.calls(&self.device.caps) {
                self.daemon.apply(&self.device.id.serial, &call).await.unwrap();
            }
            for (z, st) in self.device.caps.zones.iter().zip(&self.device.state.zones) {
                self.daemon.set_brightness(&self.device.id.serial, z, st.brightness).await.unwrap();
            }
            set_sync(&self.bus, self.sync).await;
        });
    }
}

/// Connect, load the device and turn effect sync off. The guard must be dropped
/// outside `block_on`, so this runs before the test body enters it.
fn connect(serial: &str) -> (Daemon, DeviceInfo, Restore) {
    block_on(async {
        let d = Daemon::connect().await.unwrap();
        let dev = d.load(serial).await.unwrap();
        let bus = zbus::Connection::session().await.unwrap();
        let reply = bus.call_method(Some("org.razer"), "/org/razer", Some("razer.devices"), "getSyncEffects", &()).await.unwrap();
        let sync: bool = reply.body().deserialize().unwrap();
        set_sync(&bus, false).await;
        let restore = Restore { daemon: d.clone(), device: dev.clone(), bus, sync };
        (d, dev, restore)
    })
}

fn setting(kind: EffectKind, variant: Variant) -> EffectSetting {
    EffectSetting { kind, colour: GREEN, variant, speed: Speed::Medium, wave: WaveDir::LeftToRight }
}

async fn apply(d: &Daemon, dev: &DeviceInfo, ui: &LightingUi) {
    for call in ui.calls(&dev.caps) {
        d.apply(&dev.id.serial, &call).await.unwrap_or_else(|e| panic!("{}: {e}", call.method));
    }
}

async fn effects(d: &Daemon, dev: &DeviceInfo) -> Vec<Option<(EffectKind, Variant)>> {
    d.read_state(&dev.id.serial, &dev.caps).await.unwrap().zones.iter().map(|z| z.effect).collect()
}

#[test]
#[ignore]
fn keyboard_effects_apply() {
    let (d, dev, _restore) = connect(KEYBOARD);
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
            ui.setting = EffectSetting { kind, colour: [255, 0, 0], variant, speed, wave };
            apply(&d, &dev, &ui).await;
            assert_eq!(effects(&d, &dev).await, [Some((kind, variant))], "{kind:?} {variant:?}");
        }
        let main = &dev.caps.zones[0];
        d.set_brightness(KEYBOARD, main, 40.0).await.unwrap();
        let b = d.read_state(KEYBOARD, &dev.caps).await.unwrap().zones[0].brightness;
        assert!((b - 40.0).abs() < 1.0, "brightness {b}");
    });
}

#[test]
#[ignore]
fn mouse_selected_zones_only() {
    let (d, dev, _restore) = connect(MOUSE);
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
            [Some((EffectKind::Breathing, Variant::Single)), Some((EffectKind::Static, Variant::Single))]
        );

        // Both zones.
        ui.toggle_zone(1);
        ui.setting = setting(EffectKind::Spectrum, Variant::Single);
        apply(&d, &dev, &ui).await;
        assert_eq!(effects(&d, &dev).await, [Some((EffectKind::Spectrum, Variant::Single)); 2]);
    });
}
