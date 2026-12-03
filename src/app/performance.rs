//! Performance tab wiring: DPI and polling rate, sent to the daemon.

use super::optimistic::Pending;
use super::{App, model};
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
            app.change_perf(PerfChange::Dpi(pv::snap_dpi(v as f32, max)));
        });
        let app = self.clone();
        w.on_pick_poll(move |hz| {
            if pv::is_poll_rate(hz) {
                app.change_perf(PerfChange::Poll(hz as u16));
            }
        });
    }

    /// Show `change` at once, send it, and put the old value back if the
    /// daemon refuses and no newer change replaced it.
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
                    async move {
                        match change {
                            PerfChange::Dpi(v) => daemon.set_dpi(&serial, v).await,
                            PerfChange::Poll(hz) => daemon.set_poll_rate(&serial, hz).await,
                        }
                    }
                };
                Some(Pending {
                    serial,
                    prev,
                    next: change,
                    send,
                })
            },
            |app, serial, prev, next| {
                if let Some(d) = app
                    .state
                    .borrow_mut()
                    .devices
                    .iter_mut()
                    .find(|d| d.id.serial == serial)
                {
                    next.revert_if_current(*prev, &mut d.state);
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
        w.set_devices(model(
            s.devices
                .iter()
                .map(|d| super::device_item(d, Some(serial))),
        ));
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
    w.set_dpi_scale(model(
        pv::dpi_scale(dpi.map_or(DPI_MIN, |(_, _, m)| m))
            .into_iter()
            .map(Into::into),
    ));
    w.set_has_poll(d.state.poll_rate.is_some());
    w.set_poll_rate(d.state.poll_rate.map_or(0, i32::from));
}
