//! Key editor wiring: per-device painting and brush, key clicks, pushing the
//! painting to the keyboard and saving it.
//!
//! The painting is the source of truth: a failed push shows the error but keeps
//! the painting (it is saved locally), and the next push catches the hardware up.

use super::App;
use crate::AppWindow;
use glint::model::effect::EffectKind;
use glint::model::paint::{Painting, key_rows, load_painting, painting_path, save_painting};
use glint::view::editor;
use glint::view::lighting as lv;
use slint::Color;
use std::io;
use std::path::PathBuf;

/// Key editor state for one device.
pub(super) struct Editor {
    pub(super) painting: Painting,
    path: Option<PathBuf>,
    brush: [u8; 3],
}

impl Editor {
    fn load(serial: &str, brush: [u8; 3]) -> Editor {
        let path = painting_path(serial);
        let painting = path.as_deref().map(load_painting).unwrap_or_default();
        Editor {
            painting,
            path,
            brush,
        }
    }

    fn save(&self) -> io::Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("no config directory"))?;
        save_painting(path, &self.painting)
    }
}

impl App {
    pub(super) fn wire_editor(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_editor_opened(move || app.push_painting());
        let app = self.clone();
        w.on_key_clicked(move |row, col| {
            app.paint(|p, brush, dims| editor::click(p, row, col, brush, dims).map(|r| vec![r]))
        });
        let app = self.clone();
        w.on_fill_all(move || app.paint(|p, brush, dims| Some(editor::fill(p, brush, dims))));
        let app = self.clone();
        w.on_clear_all(move || app.paint(|p, _, dims| Some(editor::clear(p, dims))));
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
        for d in s.devices.iter().filter(|d| d.caps.matrix.is_some()) {
            let brush = lighting
                .get(&d.id.serial)
                .map_or(lv::ACCENT, |ui| ui.setting.colour);
            map.entry(d.id.serial.clone())
                .or_insert_with(|| Editor::load(&d.id.serial, brush));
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

    /// Show the whole painting on the selected keyboard: entering the Key
    /// editor, or picking the Lighting tab's Custom chip. An empty painting
    /// pushes an all-off frame.
    pub(super) fn push_painting(&self) {
        let job = {
            let s = self.state.borrow();
            let Some(d) = s.selected() else { return };
            let Some((rows, cols)) = d.caps.matrix else {
                return;
            };
            let map = self.editors.borrow();
            let Some(ed) = map.get(&d.id.serial) else {
                return;
            };
            (d.id.serial.clone(), key_rows(&ed.painting, rows, cols))
        };
        self.send_rows(job.0, job.1, None);
    }

    /// Change the selected keyboard's painting with `edit`, which returns the
    /// rows to push (`None`: nothing changed). Then save it and push the rows.
    fn paint(&self, edit: impl FnOnce(&mut Painting, [u8; 3], (u8, u8)) -> Option<Vec<Vec<u8>>>) {
        let (serial, rows, save) = {
            let s = self.state.borrow();
            let Some(d) = s.selected() else { return };
            let Some(dims) = d.caps.matrix else { return };
            let mut map = self.editors.borrow_mut();
            let Some(ed) = map.get_mut(&d.id.serial) else {
                return;
            };
            let Some(rows) = edit(&mut ed.painting, ed.brush, dims) else {
                return;
            };
            let save = ed.save().err().map(|e| editor::save_error(&e));
            (d.id.serial.clone(), rows, save)
        };
        self.refresh_keys();
        self.send_rows(serial, rows, save);
    }

    /// Push `rows` then `setCustom`; on success the device's effect becomes
    /// Custom. The card error shows the push and save failures, if any.
    fn send_rows(&self, serial: String, rows: Vec<Vec<u8>>, save: Option<String>) {
        if let Some(e) = &save
            && let Some(w) = self.window.upgrade()
        {
            w.set_card_error(e.into());
        }
        let Some(daemon) = self.daemon.borrow().clone() else {
            return;
        };
        let app = self.clone();
        let _ = slint::spawn_local(async move {
            let push = daemon.push_rows(&serial, &rows).await;
            if push.is_ok()
                && let Some(ui) = app.lighting.borrow_mut().get_mut(&serial)
            {
                ui.setting.kind = EffectKind::Custom;
            }
            let error = editor::paint_error(push.err().map(|e| lv::apply_error(&e)), save);
            let selected = app.state.borrow().selected.as_deref() == Some(serial.as_str());
            if selected && let Some(w) = app.window.upgrade() {
                w.set_card_error(error.into());
                app.refresh_cards();
            }
        });
    }
}
