//! Performance tab wiring: DPI and polling rate, sent to the daemon.

use super::optimistic::Pending;
use super::{App, update_model};
use crate::AppWindow;
use glint::daemon::DeviceInfo;
use glint::view::performance::{self as pv, DPI_MIN, PerfChange};

impl App {
    pub(super) fn wire_performance(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_dpi_released(move |v| {
            let max = app
                .state
                .borrow()
                .selected()
                .and_then(|d| d.state.dpi)
                .map_or(DPI_MIN, |(_, _, m)| m);
            // The card says it: one value for both X and Y.
            let dpi = pv::snap_dpi(v as f32, max);
            app.change_perf(PerfChange::Dpi(dpi, dpi));
        });
        let app = self.clone();
        w.on_pick_poll(move |hz| {
            let current = app
                .state
                .borrow()
                .selected()
                .and_then(|d| d.state.poll_rate);
            if let Ok(hz) = u16::try_from(hz)
                && pv::poll_options(current).contains(&hz)
            {
                app.change_perf(PerfChange::Poll(hz));
            }
        });
    }

    /// Show `change` at once, send it, and put the old value back if the
    /// daemon refuses and no newer change of the setting followed.
    fn change_perf(&self, change: PerfChange) {
        self.optimistic(
            |app, daemon| {
                let (serial, prev) = {
                    let mut s = app.state.borrow_mut();
                    let serial = s.selected.clone()?;
                    let d = s.devices.iter_mut().find(|d| d.id.serial == serial)?;
                    (serial, change.apply(&mut d.state))
                };
                let send = {
                    let serial = serial.clone();
                    move |_| async move {
                        match change {
                            PerfChange::Dpi(x, y) => daemon.set_dpi(&serial, x, y).await,
                            PerfChange::Poll(hz) => daemon.set_poll_rate(&serial, hz).await,
                        }
                    }
                };
                Some(Pending {
                    serial,
                    slot: change.slot(),
                    prev,
                    send,
                })
            },
            |app, serial, prev| {
                if let Some(d) = app
                    .state
                    .borrow_mut()
                    .devices
                    .iter_mut()
                    .find(|d| d.id.serial == serial)
                {
                    prev.apply(&mut d.state);
                }
            },
            |app, serial| app.push_perf(serial),
        );
    }

    /// Re-push the Performance cards and rail meta if `serial` is still selected.
    fn push_perf(&self, serial: &str) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let s = self.state.borrow();
        if s.selected.as_deref() != Some(serial) {
            return;
        }
        update_model(
            w.get_devices(),
            s.devices
                .iter()
                .map(|d| super::device_item(d, Some(serial)))
                .collect(),
            |m| w.set_devices(m),
        );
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
    update_model(
        w.get_dpi_scale(),
        pv::dpi_scale(dpi.map_or(DPI_MIN, |(_, _, m)| m))
            .into_iter()
            .map(Into::into)
            .collect(),
        |m| w.set_dpi_scale(m),
    );
    w.set_has_poll(d.state.poll_rate.is_some());
    w.set_poll_rate(d.state.poll_rate.map_or(0, i32::from));
    update_model(
        w.get_poll_rates(),
        pv::poll_options(d.state.poll_rate)
            .into_iter()
            .map(i32::from)
            .collect(),
        |m| w.set_poll_rates(m),
    );
}
