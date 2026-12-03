//! App state and pure view derivations (no Slint, no D-Bus).

pub mod editor;
pub mod lighting;
pub mod performance;

use crate::daemon::{DeviceInfo, DeviceKind};
use crate::model::caps::{Capabilities, Zone};
use crate::model::effect::EffectKind;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DaemonStatus {
    #[default]
    Connecting,
    Running {
        version: String,
    },
    NotRunning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Lighting,
    KeyEditor,
    Performance,
    Device,
}

#[derive(Debug, Clone, Default)]
pub struct AppState {
    pub status: DaemonStatus,
    pub devices: Vec<DeviceInfo>,
    /// Serial of the selected device.
    pub selected: Option<String>,
}

impl AppState {
    /// Replace the device list, keeping the selection if its device is still
    /// present, else moving to the device now at the same index (or the last).
    pub fn set_devices(&mut self, devices: Vec<DeviceInfo>) {
        let old_index = self
            .selected
            .as_deref()
            .and_then(|s| self.devices.iter().position(|d| d.id.serial == s));
        let still_there = self
            .selected
            .as_deref()
            .is_some_and(|s| devices.iter().any(|d| d.id.serial == s));
        if !still_there {
            let idx = old_index.unwrap_or(0).min(devices.len().saturating_sub(1));
            self.selected = devices.get(idx).map(|d| d.id.serial.clone());
        }
        self.devices = devices;
    }

    pub fn daemon_lost(&mut self) {
        self.status = DaemonStatus::NotRunning;
        self.devices.clear();
        self.selected = None;
    }

    pub fn selected(&self) -> Option<&DeviceInfo> {
        let s = self.selected.as_deref()?;
        self.devices.iter().find(|d| d.id.serial == s)
    }
}

pub fn tabs(caps: &Capabilities) -> Vec<Tab> {
    let mut t = Vec::new();
    if !caps.zones.is_empty() {
        t.push(Tab::Lighting);
    }
    if caps.matrix.is_some() {
        t.push(Tab::KeyEditor);
    }
    if caps.dpi || caps.poll_rate {
        t.push(Tab::Performance);
    }
    t.push(Tab::Device);
    t
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

pub fn rail_meta(d: &DeviceInfo) -> String {
    match &d.id.kind {
        DeviceKind::Keyboard => "Keyboard, USB".into(),
        DeviceKind::Mouse => match d.state.poll_rate {
            Some(hz) => format!("Mouse, {hz} Hz"),
            None => "Mouse".into(),
        },
        DeviceKind::Other(other) => capitalise(other),
    }
}

pub fn type_line(d: &DeviceInfo) -> String {
    capitalise(d.id.kind.name())
}

/// The setting a change writes; changes of different slots don't supersede each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The whole Lighting tab (effect, colour, brightness): one rollback snapshot.
    Lighting,
    Dpi,
    Poll,
}

/// Orders the changes sent to devices, so a late result can tell whether a
/// newer change replaced it. Stamps only grow, so a value changed and then
/// changed back still counts as replaced (comparing values can't see that).
#[derive(Debug, Default)]
pub struct Stamps {
    last: u64,
    latest: HashMap<(String, Slot), u64>,
}

impl Stamps {
    /// Stamp a new change of `slot` on `serial`; it becomes the latest.
    pub fn issue(&mut self, serial: &str, slot: Slot) -> u64 {
        self.last += 1;
        self.latest.insert((serial.to_string(), slot), self.last);
        self.last
    }

    /// Whether `stamp` is still the latest change of `slot` on `serial`.
    pub fn is_latest(&self, serial: &str, slot: Slot, stamp: u64) -> bool {
        self.latest.get(&(serial.to_string(), slot)) == Some(&stamp)
    }

    /// A mark of now, for `changed_since`.
    pub fn mark(&self) -> u64 {
        self.last
    }

    /// Whether any change was made to `serial` after `mark`.
    pub fn changed_since(&self, serial: &str, mark: u64) -> bool {
        self.latest
            .iter()
            .any(|((s, _), &stamp)| s == serial && stamp > mark)
    }
}

/// Effects offered by every zone, in the first zone's declaration order.
pub fn common_effects(zones: &[&Zone]) -> Vec<EffectKind> {
    let Some((first, rest)) = zones.split_first() else {
        return Vec::new();
    };
    first
        .effects
        .iter()
        .copied()
        .filter(|e| rest.iter().all(|z| z.effects.contains(e)))
        .collect()
}

pub fn info_rows(d: &DeviceInfo, daemon_version: &str) -> Vec<(String, String)> {
    let row = |k: &str, v: String| (k.to_string(), v);
    let mut rows = vec![
        row("Type", type_line(d)),
        row("Serial number", d.id.serial.clone()),
        row("Firmware", d.id.firmware.clone()),
        row(
            "VID:PID",
            format!("{:04x}:{:04x}", d.id.vid_pid.0, d.id.vid_pid.1),
        ),
    ];
    if let Some(l) = &d.id.layout {
        rows.push(row("Keyboard layout", l.clone()));
    }
    rows.push(row("Driver", format!("OpenRazer daemon {daemon_version}")));
    rows
}

pub fn daemon_line(status: &DaemonStatus, count: usize) -> (String, String) {
    match status {
        DaemonStatus::Running { version } => {
            let plural = if count == 1 { "" } else { "s" };
            (
                "OpenRazer daemon running".into(),
                format!("v{version} · {count} device{plural} found"),
            )
        }
        DaemonStatus::Connecting => ("Connecting to OpenRazer daemon".into(), String::new()),
        DaemonStatus::NotRunning => (
            "OpenRazer daemon not running".into(),
            "Start it with: systemctl --user start openrazer-daemon".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::{DeviceState, Identity, ZoneState};
    use crate::model::caps::capabilities;
    use DaemonStatus::*;
    use EffectKind::*;

    fn zs() -> ZoneState {
        ZoneState {
            effect: None,
            colour: None,
            brightness: Some(1.0),
            speed: None,
            wave: None,
        }
    }

    fn kb() -> DeviceInfo {
        let caps = capabilities(
            include_str!("../../tests/fixtures/huntsman_mini.xml"),
            Some((5, 15)),
        )
        .unwrap();
        DeviceInfo {
            id: Identity {
                serial: "KB1".into(),
                name: "Razer Huntsman Mini".into(),
                kind: DeviceKind::Keyboard,
                firmware: "v1.0".into(),
                driver: "3.12.4".into(),
                vid_pid: (0x1532, 0x0257),
                layout: Some("it_IT".into()),
            },
            state: DeviceState {
                zones: vec![zs(); caps.zones.len()],
                dpi: None,
                poll_rate: None,
            },
            caps,
        }
    }

    fn mouse_with_poll(poll: Option<u16>) -> DeviceInfo {
        let caps =
            capabilities(include_str!("../../tests/fixtures/deathadder_v2.xml"), None).unwrap();
        DeviceInfo {
            id: Identity {
                serial: "M1".into(),
                name: "Razer DeathAdder V2".into(),
                kind: DeviceKind::Mouse,
                firmware: "v1.2".into(),
                driver: "3.12.4".into(),
                vid_pid: (0x1532, 0x0084),
                layout: None,
            },
            state: DeviceState {
                zones: vec![zs(); caps.zones.len()],
                dpi: Some((1800, 1800, 20000)),
                poll_rate: poll,
            },
            caps,
        }
    }

    fn mouse() -> DeviceInfo {
        mouse_with_poll(Some(1000))
    }

    fn dev(serial: &str) -> DeviceInfo {
        let mut d = kb();
        d.id.serial = serial.into();
        d
    }

    fn state_with(serials: &[&str], sel: Option<&str>) -> AppState {
        AppState {
            status: Running {
                version: "3.12.4".into(),
            },
            devices: serials.iter().map(|s| dev(s)).collect(),
            selected: sel.map(String::from),
        }
    }

    #[test]
    fn tabs_keyboard() {
        assert_eq!(
            tabs(&kb().caps),
            vec![Tab::Lighting, Tab::KeyEditor, Tab::Device]
        );
    }

    #[test]
    fn tabs_mouse() {
        assert_eq!(
            tabs(&mouse().caps),
            vec![Tab::Lighting, Tab::Performance, Tab::Device]
        );
    }

    #[test]
    fn common_effects_mouse_both_zones() {
        let m = mouse();
        assert_eq!(
            common_effects(&[&m.caps.zones[0], &m.caps.zones[1]]),
            vec![Static, Breathing, Spectrum, Reactive, Off]
        );
    }

    #[test]
    fn common_effects_empty_is_empty() {
        assert!(common_effects(&[]).is_empty());
    }

    #[test]
    fn rail_meta_values() {
        assert_eq!(rail_meta(&kb()), "Keyboard, USB");
        assert_eq!(rail_meta(&mouse_with_poll(Some(1000))), "Mouse, 1000 Hz");
        assert_eq!(rail_meta(&mouse_with_poll(None)), "Mouse");
    }

    #[test]
    fn type_line_capitalises() {
        assert_eq!(type_line(&kb()), "Keyboard");
        assert_eq!(type_line(&mouse()), "Mouse");
    }

    #[test]
    fn info_rows_keyboard() {
        let r = info_rows(&kb(), "3.12.4");
        assert_eq!(r[0], ("Type".into(), "Keyboard".into()));
        assert!(r.contains(&("VID:PID".into(), "1532:0257".into())));
        assert!(r.contains(&("Keyboard layout".into(), "it_IT".into())));
        assert!(r.contains(&("Driver".into(), "OpenRazer daemon 3.12.4".into())));
        let keys: Vec<_> = r.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            [
                "Type",
                "Serial number",
                "Firmware",
                "VID:PID",
                "Keyboard layout",
                "Driver"
            ]
        );
    }

    #[test]
    fn info_rows_mouse_has_no_layout() {
        let r = info_rows(&mouse(), "3.12.4");
        assert!(r.iter().all(|(k, _)| k != "Keyboard layout"));
    }

    #[test]
    fn app_state_selected_removed_picks_next() {
        let mut s = state_with(&["a", "b", "c"], Some("b"));
        s.set_devices(vec![dev("a"), dev("c")]);
        assert_eq!(s.selected.as_deref(), Some("c"));
        s.set_devices(vec![dev("a")]);
        assert_eq!(s.selected.as_deref(), Some("a"));
        s.set_devices(vec![]);
        assert_eq!(s.selected, None);
    }

    #[test]
    fn app_state_selection_kept_when_present() {
        let mut s = state_with(&["a", "b"], Some("b"));
        s.set_devices(vec![dev("a"), dev("b")]);
        assert_eq!(s.selected.as_deref(), Some("b"));
        assert_eq!(s.selected().unwrap().id.serial, "b");
    }

    #[test]
    fn set_devices_keeps_not_running_status() {
        let mut s = AppState {
            status: NotRunning,
            ..Default::default()
        };
        s.set_devices(vec![dev("a")]);
        assert!(matches!(s.status, NotRunning));
    }

    #[test]
    fn app_state_daemon_lost_clears_devices() {
        let mut s = state_with(&["a", "b"], Some("a"));
        s.daemon_lost();
        assert!(matches!(s.status, NotRunning));
        assert!(s.devices.is_empty() && s.selected.is_none());
    }

    #[test]
    fn app_state_daemon_back_reselects() {
        let mut s = AppState::default();
        s.daemon_lost();
        s.set_devices(vec![dev("a"), dev("b")]);
        assert_eq!(s.selected.as_deref(), Some("a"));
    }

    #[test]
    fn daemon_line_running() {
        assert_eq!(
            daemon_line(
                &Running {
                    version: "3.12.4".into()
                },
                2
            )
            .1,
            "v3.12.4 · 2 devices found"
        );
    }

    #[test]
    fn daemon_line_other_states() {
        let (t, s) = daemon_line(&NotRunning, 0);
        assert_eq!(t, "OpenRazer daemon not running");
        assert_eq!(s, "Start it with: systemctl --user start openrazer-daemon");
    }

    #[test]
    fn stamps_see_a_value_changed_back() {
        // 800 -> 1600 (fails later), 1600 -> 3200, 3200 -> 1600: the value is
        // back to the first change's, but the first change is no longer latest.
        let mut s = Stamps::default();
        let first = s.issue("M", Slot::Dpi);
        s.issue("M", Slot::Dpi);
        let third = s.issue("M", Slot::Dpi);
        assert!(!s.is_latest("M", Slot::Dpi, first));
        assert!(s.is_latest("M", Slot::Dpi, third));
    }

    #[test]
    fn stamps_are_per_device_and_slot() {
        let mut s = Stamps::default();
        let poll = s.issue("M", Slot::Poll);
        s.issue("M", Slot::Dpi);
        s.issue("K", Slot::Poll);
        assert!(s.is_latest("M", Slot::Poll, poll));
    }

    #[test]
    fn stamps_changed_since() {
        let mut s = Stamps::default();
        s.issue("K", Slot::Lighting);
        let mark = s.mark();
        assert!(!s.changed_since("M", mark) && !s.changed_since("K", mark));
        s.issue("M", Slot::Dpi);
        assert!(s.changed_since("M", mark));
        assert!(!s.changed_since("K", mark));
    }
}
