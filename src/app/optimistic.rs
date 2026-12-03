//! The optimistic-update flow shared by the Lighting and Performance tabs:
//! show a change at once, send it, and on failure put the old state back
//! (unless a newer change replaced it) and show the error.
//!
//! The Key editor doesn't use it: its painting is the source of truth, so a
//! failed push shows the error and keeps the painting.

use super::App;
use glint::daemon::Daemon;
use glint::view::lighting as lv;
use std::future::Future;

/// A change already made to the stored state, waiting to be sent.
pub(super) struct Pending<S, F> {
    pub serial: String,
    pub prev: S,
    pub next: S,
    pub send: F,
}

impl App {
    /// `edit` snapshots and changes the selected device's state and returns
    /// the change with the future that sends it (`None`: nothing to do).
    /// `refresh` re-pushes the cards of `serial` when it is selected; it runs
    /// at once and again when the send settles. On failure `revert(prev,
    /// next)` puts the old state back, only if `next` is still current. The
    /// card error shows the outcome while `serial` is selected.
    pub(super) fn optimistic<S, F>(
        &self,
        edit: impl FnOnce(&App, Daemon) -> Option<Pending<S, F>>,
        revert: impl FnOnce(&App, &str, &S, &S) + 'static,
        refresh: impl Fn(&App, &str) + 'static,
    ) where
        S: 'static,
        F: Future<Output = zbus::Result<()>> + 'static,
    {
        let Some(daemon) = self.daemon.borrow().clone() else {
            return;
        };
        let Some(Pending {
            serial,
            prev,
            next,
            send,
        }) = edit(self, daemon)
        else {
            return;
        };
        refresh(self, &serial);
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let error = match send.await {
                Ok(()) => String::new(),
                Err(e) => {
                    revert(&app, &serial, &prev, &next);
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
