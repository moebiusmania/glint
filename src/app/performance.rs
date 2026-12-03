//! Performance tab wiring: DPI and polling rate, sent to the daemon.

use super::{App, model};
use crate::AppWindow;
use glint::daemon::DeviceInfo;
use glint::view::lighting as lv;
use glint::view::performance::{self as pv, DPI_MIN};

/// A change to the selected device's performance settings.
#[derive(Clone, Copy)]
enum Change {
    Dpi(u16),
    Poll(u16),
}

impl Change {
    /// Write the new value into `d`'s stored state and return the old one.
    fn apply(self, d: &mut DeviceInfo) -> Self {
        match self {
            Change::Dpi(v) => {
                let old = d.state.dpi.map_or(v, |(x, _, _)| x);
                if let Some((x, y, _)) = d.state.dpi.as_mut() {
                    (*x, *y) = (v, v);
                }
                Change::Dpi(old)
            }
            Change::Poll(v) => Change::Poll(d.state.poll_rate.replace(v).unwrap_or(v)),
        }
    }
}

impl App {
    pub(super) fn wire_performance(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_dpi_released(move |v| {
            let max = app.state.borrow().selected().and_then(|d| d.state.dpi).map_or(DPI_MIN, |(_, _, m)| m);
            app.change_perf(Change::Dpi(pv::snap_dpi(v as f32, max)));
        });
        let app = self.clone();
        w.on_pick_poll(move |hz| {
            if pv::is_poll_rate(hz) {
                app.change_perf(Change::Poll(hz as u16));
            }
        });
    }

    /// Show `change` at once, send it, and put the old value back if the daemon refuses.
    fn change_perf(&self, change: Change) {
        let (serial, prev) = {
            let mut s = self.state.borrow_mut();
            let Some(serial) = s.selected.clone() else { return };
            let Some(d) = s.devices.iter_mut().find(|d| d.id.serial == serial) else { return };
            (serial, change.apply(d))
        };
        self.push_perf(&serial, "");
        let Some(daemon) = self.daemon.borrow().clone() else { return };
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let result = match change {
                Change::Dpi(v) => daemon.set_dpi(&serial, v).await,
                Change::Poll(hz) => daemon.set_poll_rate(&serial, hz).await,
            };
            match result {
                Ok(()) => app.push_perf(&serial, ""),
                Err(e) => {
                    if let Some(d) = app.state.borrow_mut().devices.iter_mut().find(|d| d.id.serial == serial) {
                        prev.apply(d);
                    }
                    app.push_perf(&serial, &lv::apply_error(&e));
                }
            }
        });
    }

    /// Re-push the Performance cards and rail meta if `serial` is still selected.
    fn push_perf(&self, serial: &str, error: &str) {
        let Some(w) = self.window.upgrade() else { return };
        let s = self.state.borrow();
        if s.selected.as_deref() != Some(serial) {
            return;
        }
        w.set_card_error(error.into());
        w.set_devices(model(s.devices.iter().map(|d| super::device_item(d, Some(serial)))));
        if let Some(d) = s.selected() {
            push_performance(&w, d);
        }
    }
}

pub(super) fn push_performance(w: &AppWindow, d: &DeviceInfo) {
    let dpi = d.state.dpi;
    w.set_has_dpi(dpi.is_some());
    w.set_dpi(dpi.map_or(0, |(x, _, _)| i32::from(x)));
    w.set_dpi_max(dpi.map_or(0, |(_, _, m)| i32::from(m)));
    w.set_dpi_scale(model(pv::dpi_scale(dpi.map_or(DPI_MIN, |(_, _, m)| m)).into_iter().map(Into::into)));
    w.set_has_poll(d.state.poll_rate.is_some());
    w.set_poll_rate(d.state.poll_rate.map_or(0, i32::from));
}
