//! The optimistic-update flow shared by the Lighting and Performance tabs:
//! show a change at once, send it, and on failure put the old state back
//! (unless a newer change of the same setting followed) and show the error.
//!
//! The Key editor doesn't use it: its painting is the source of truth, so a
//! failed push shows the error and keeps the painting.

use super::App;
use glint::daemon::Daemon;
use glint::view::Slot;
use glint::view::lighting as lv;
use std::future::Future;

/// A change already made to the stored state, waiting to be sent.
pub(super) struct Pending<S, F> {
    pub serial: String,
    pub slot: Slot,
    /// What the change replaced.
    pub prev: S,
    /// Builds the future that sends the change, given the change's stamp.
    pub send: F,
}

impl App {
    /// `edit` snapshots and changes the selected device's state and returns
    /// the change (`None`: nothing to do). The change is stamped as the latest
    /// of its slot, then sent. `refresh` re-pushes the cards of `serial` when
    /// it is selected; it runs at once and again when the send settles. On
    /// failure `revert(prev)` puts the old state back, only if no newer change
    /// of the slot was made since. The card error shows the outcome while
    /// `serial` is selected.
    pub(super) fn optimistic<S, F, Fut>(
        &self,
        edit: impl FnOnce(&App, Daemon) -> Option<Pending<S, F>>,
        revert: impl FnOnce(&App, &str, &S) + 'static,
        refresh: impl Fn(&App, &str) + 'static,
    ) where
        S: 'static,
        F: FnOnce(u64) -> Fut,
        Fut: Future<Output = zbus::Result<()>> + 'static,
    {
        let Some(daemon) = self.daemon.borrow().clone() else {
            return;
        };
        let Some(Pending {
            serial,
            slot,
            prev,
            send,
        }) = edit(self, daemon)
        else {
            return;
        };
        let stamp = self.stamps.borrow_mut().issue(&serial, slot);
        let send = send(stamp);
        refresh(self, &serial);
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let error = match send.await {
                Ok(()) => String::new(),
                Err(e) => {
                    if app.stamps.borrow().is_latest(&serial, slot, stamp) {
                        revert(&app, &serial, &prev);
                    }
                    lv::apply_error(&e)
                }
            };
            let selected = app.state.borrow().selected.as_deref() == Some(serial.as_str());
            if selected && let Some(w) = app.window.upgrade() {
                w.set_card_error(error.into());
                refresh(&app, &serial);
            }
        });
    }
}
