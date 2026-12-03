//! Key editor wiring: per-device painting and brush, key clicks, pushing the
//! painting to the keyboard and saving it.
//!
//! The painting is the source of truth: a failed push shows the error but keeps
//! the painting (it is saved locally), and the next push catches the hardware up.

use super::App;
use crate::AppWindow;
use glint::model::effect::EffectKind;
use glint::model::paint::{Painting, key_row, painting_path};
use glint::model::store::{load_toml, save_toml};
use glint::view::editor::{self, PushQueue};
use glint::view::lighting as lv;
use slint::Color;
use std::io;
use std::path::PathBuf;

/// Key editor state for one device.
pub(super) struct Editor {
    pub(super) painting: Painting,
    path: Option<PathBuf>,
    brush: [u8; 3],
    /// Matrix rows × columns.
    dims: (u8, u8),
    queue: PushQueue,
    /// The last save's error, shown with the push result.
    save_error: Option<String>,
}

impl Editor {
    fn load(serial: &str, brush: [u8; 3], dims: (u8, u8)) -> Editor {
        let path = painting_path(serial);
        let painting = path.as_deref().map(load_toml).unwrap_or_default();
        Editor {
            painting,
            path,
            brush,
            dims,
            queue: PushQueue::default(),
            save_error: None,
        }
    }

    fn save(&self) -> io::Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("no config directory, or an unusable device serial"))?;
        save_toml(path, &self.painting)
    }

    fn all_rows(&self) -> std::ops::Range<u8> {
        0..self.dims.0
    }
}

impl App {
    pub(super) fn wire_editor(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_key_clicked(move |row, col| {
            app.paint(|ed| {
                let r = editor::click(&mut ed.painting, row, col, ed.brush, ed.dims)?;
                Some(vec![r])
            })
        });
        let app = self.clone();
        w.on_fill_all(move || {
            app.paint(|ed| {
                ed.painting.fill(ed.dims.0, ed.dims.1, ed.brush);
                Some(ed.all_rows().collect())
            })
        });
        let app = self.clone();
        w.on_clear_all(move || {
            app.paint(|ed| {
                ed.painting.clear();
                Some(ed.all_rows().collect())
            })
        });
        let app = self.clone();
        w.on_pick_brush(move |c| app.set_brush([c.red(), c.green(), c.blue()]));
        let app = self.clone();
        w.on_pick_brush_hex(move |text| {
            if let Some(rgb) = lv::parse_hex(&text) {
                app.set_brush(rgb);
            }
        });
    }

    /// Load the painting of keyboards seen for the first time; forget removed
    /// devices. The brush starts as the device's lighting colour.
    pub(super) fn sync_editors(&self) {
        let s = self.state.borrow();
        let lighting = self.lighting.borrow();
        let mut map = self.editors.borrow_mut();
        map.retain(|serial, _| s.devices.iter().any(|d| &d.id.serial == serial));
        for d in &s.devices {
            let Some(dims) = d.caps.matrix else { continue };
            let brush = lighting
                .get(&d.id.serial)
                .map_or(lv::ACCENT, |ui| ui.setting.colour);
            map.entry(d.id.serial.clone())
                .or_insert_with(|| Editor::load(&d.id.serial, brush, dims));
        }
    }

    /// Push the selected device's brush colour to the window.
    pub(super) fn push_brush(&self, w: &AppWindow, serial: &str) {
        if let Some(ed) = self.editors.borrow().get(serial) {
            let [r, g, b] = ed.brush;
            w.set_brush(Color::from_rgb_u8(r, g, b));
            w.set_brush_hex(lv::hex(ed.brush).into());
        }
    }

    fn set_brush(&self, rgb: [u8; 3]) {
        let Some(serial) = self.state.borrow().selected.clone() else {
            return;
        };
        if let Some(ed) = self.editors.borrow_mut().get_mut(&serial) {
            ed.brush = rgb;
        }
        if let Some(w) = self.window.upgrade() {
            self.push_brush(&w, &serial);
        }
    }

    /// Show the whole painting on the selected keyboard: picking the Lighting
    /// tab's Custom chip. An empty painting pushes an all-off frame.
    pub(super) fn push_painting(&self) {
        let Some(serial) = self.state.borrow().selected.clone() else {
            return;
        };
        match self.editors.borrow_mut().get_mut(&serial) {
            Some(ed) => {
                let rows = ed.all_rows();
                ed.queue.mark(rows);
            }
            None => return,
        }
        self.flush(serial);
    }

    /// Change the selected keyboard's painting with `edit`, which returns the
    /// matrix rows it changed (`None`: nothing changed). Then save it and
    /// queue the rows, or every row when the keyboard isn't showing the
    /// painting yet: opening the Key editor leaves the running effect alone
    /// until the first edit.
    fn paint(&self, edit: impl FnOnce(&mut Editor) -> Option<Vec<u8>>) {
        let serial = {
            let Some(serial) = self.state.borrow().selected.clone() else {
                return;
            };
            let mut map = self.editors.borrow_mut();
            let Some(ed) = map.get_mut(&serial) else {
                return;
            };
            let Some(rows) = edit(ed) else {
                return;
            };
            let showing = self
                .lighting
                .borrow()
                .get(&serial)
                .is_some_and(|ui| ui.setting.kind == EffectKind::Custom);
            if showing {
                ed.queue.mark(rows);
            } else {
                let rows = ed.all_rows();
                ed.queue.mark(rows);
            }
            ed.save_error = ed.save().err().map(|e| editor::save_error(&e));
            if let Some(e) = &ed.save_error
                && let Some(w) = self.window.upgrade()
            {
                w.set_card_error(e.into());
            }
            serial
        };
        self.refresh_keys();
        self.flush(serial);
    }

    /// Start `serial`'s push loop unless it runs already (it then picks up
    /// the newly queued rows). The loop sends the queued rows as the painting
    /// has them now, then `setCustom`, until the queue is empty; on success
    /// the device's effect becomes Custom. A failure keeps the rows queued for
    /// the next push. The card error shows the push and save failures, if any.
    fn flush(&self, serial: String) {
        let Some(daemon) = self.daemon.borrow().clone() else {
            return;
        };
        let start = self
            .editors
            .borrow_mut()
            .get_mut(&serial)
            .is_some_and(|ed| ed.queue.start());
        if !start {
            return;
        }
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let mut push_error = None;
            loop {
                let job = {
                    let mut map = app.editors.borrow_mut();
                    let Some(ed) = map.get_mut(&serial) else {
                        break;
                    };
                    let Some(rows) = ed.queue.take() else {
                        break;
                    };
                    let payloads: Vec<Vec<u8>> = rows
                        .iter()
                        .map(|&r| key_row(&ed.painting, r, ed.dims.1))
                        .collect();
                    (rows, payloads)
                };
                match daemon.push_rows(&serial, &job.1).await {
                    Ok(()) => {
                        push_error = None;
                        if let Some(ui) = app.lighting.borrow_mut().get_mut(&serial) {
                            ui.setting.kind = EffectKind::Custom;
                        }
                    }
                    Err(e) => {
                        push_error = Some(lv::apply_error(&e));
                        if let Some(ed) = app.editors.borrow_mut().get_mut(&serial) {
                            ed.queue.failed(job.0);
                        }
                        break;
                    }
                }
            }
            let save = app
                .editors
                .borrow()
                .get(&serial)
                .and_then(|ed| ed.save_error.clone());
            let error = editor::paint_error(push_error, save);
            let selected = app.state.borrow().selected.as_deref() == Some(serial.as_str());
            if selected && let Some(w) = app.window.upgrade() {
                w.set_card_error(error.into());
                app.refresh_cards();
            }
        });
    }
}
