//! App-wide settings wiring: the daemon's effect sync.

use super::App;
use crate::AppWindow;
use glint::daemon::Daemon;
use glint::model::settings::settings_path;
use glint::model::store::save_toml;
use std::io;

impl App {
    pub(super) fn wire_settings(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_set_sync_effects(move |on| app.set_sync_effects(on));
    }

    /// Bring the daemon's effect sync in line with the saved choice (the
    /// daemon forgets it on restart, and a newly plugged device starts with
    /// the daemon's default), then show what the daemon reports.
    pub(super) async fn apply_sync(&self, daemon: &Daemon) {
        let saved = self.settings.borrow().sync_effects;
        if let Some(on) = saved
            && let Err(e) = daemon.set_sync_effects(on).await
        {
            eprintln!("glint: cannot set the daemon's effect sync: {e}");
        }
        self.show_sync(daemon).await;
    }

    /// Show the daemon's effect sync as it reports it; unchanged when it
    /// can't be read.
    async fn show_sync(&self, daemon: &Daemon) {
        match daemon.sync_effects().await {
            Ok(on) => {
                if let Some(w) = self.window.upgrade() {
                    w.set_sync_effects(on);
                }
            }
            Err(e) => eprintln!("glint: cannot read the daemon's effect sync: {e}"),
        }
    }

    /// The toggle: save the choice, show it at once and send it. If the
    /// daemon refuses, show the error and what the daemon has.
    fn set_sync_effects(&self, on: bool) {
        self.settings.borrow_mut().sync_effects = Some(on);
        let saved = {
            let settings = *self.settings.borrow();
            settings_path()
                .ok_or_else(|| io::Error::other("no config directory"))
                .and_then(|path| save_toml(&path, &settings))
        };
        if let Some(w) = self.window.upgrade() {
            w.set_sync_effects(on);
            if let Err(e) = &saved {
                w.set_card_error(format!("Couldn't save settings: {e}").into());
            }
        }
        let Some(daemon) = self.daemon.borrow().clone() else {
            return;
        };
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            if let Err(e) = daemon.set_sync_effects(on).await {
                if let Some(w) = app.window.upgrade() {
                    w.set_card_error(format!("Couldn't change effect sync: {e}").into());
                }
                app.show_sync(&daemon).await;
            }
        });
    }
}
