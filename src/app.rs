//! Wiring between the Slint window, the app state and the daemon.

mod editor;
mod lighting;
mod optimistic;
mod performance;

use crate::{AppWindow, DeviceItem, InfoRow, TabId, TabItem};
use futures_util::StreamExt;
use glint::daemon::{Daemon, DaemonEvent, DeviceInfo};
use glint::view::lighting::LightingUi;
use glint::view::{self, AppState, DaemonStatus, Tab};
use performance::push_performance;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::{ResizeDirection, Window as WinitWindow};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone)]
struct App {
    window: Weak<AppWindow>,
    state: Rc<RefCell<AppState>>,
    daemon: Rc<RefCell<Option<Daemon>>>,
    /// Lighting tab state per device serial.
    lighting: Rc<RefCell<HashMap<String, LightingUi>>>,
    /// Key editor state (painting, brush) per keyboard serial.
    editors: Rc<RefCell<HashMap<String, editor::Editor>>>,
}

pub fn run(window: AppWindow) -> Result<(), slint::PlatformError> {
    let app = App {
        window: window.as_weak(),
        state: Rc::default(),
        daemon: Rc::default(),
        lighting: Rc::default(),
        editors: Rc::default(),
    };
    wire_chrome(&window);
    app.wire_actions(&window);
    app.wire_lighting(&window);
    app.wire_editor(&window);
    app.wire_performance(&window);
    app.push();
    let starter = app.clone();
    slint::spawn_local(async move { starter.start().await })
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
    window.run()
}

impl App {
    fn wire_actions(&self, w: &AppWindow) {
        let app = self.clone();
        w.on_select_device(move |serial| {
            {
                let mut s = app.state.borrow_mut();
                // Clicking the selected device again keeps its tab and cards.
                if s.selected.as_deref() == Some(serial.as_str()) {
                    return;
                }
                s.selected = Some(serial.to_string());
            }
            if let Some(w) = app.window.upgrade() {
                w.set_card_error(SharedString::new());
            }
            app.reset_tab();
            app.push();
            app.reload_selected();
        });
        let app = self.clone();
        w.on_retry_daemon(move || {
            let app = app.clone();
            // Without a bus connection, start over (connect + watch); else just reload.
            let connected = app.daemon.borrow().is_some();
            let _ = slint::spawn_local(async move {
                if connected {
                    app.refresh().await
                } else {
                    app.start().await
                }
            });
        });
    }

    /// Connect, subscribe to daemon events, load devices, then follow events forever.
    async fn start(self) {
        let daemon = match Daemon::connect().await {
            Ok(d) => d,
            Err(e) => {
                eprintln!("glint: session bus unavailable: {e}");
                self.state.borrow_mut().daemon_lost();
                self.push();
                return;
            }
        };
        *self.daemon.borrow_mut() = Some(daemon.clone());
        // Subscribe before the first load so no hot-plug between the two is missed.
        let events = daemon.events().await;
        self.refresh().await;
        let events = match events {
            Ok(events) => events,
            Err(e) => return eprintln!("glint: cannot watch daemon events: {e}"),
        };
        let mut events = std::pin::pin!(events);
        while let Some(event) = events.next().await {
            match event {
                DaemonEvent::DevicesChanged | DaemonEvent::DaemonBack => self.refresh().await,
                DaemonEvent::DaemonLost => {
                    self.state.borrow_mut().daemon_lost();
                    self.push();
                }
            }
        }
    }

    /// Reload every device from the daemon and push all models to the window.
    async fn refresh(&self) {
        let daemon = self.daemon.borrow().clone();
        let loaded = match &daemon {
            Some(d) => load_all(d).await,
            None => Err(zbus::Error::Failure("not connected".into())),
        };
        {
            let mut s = self.state.borrow_mut();
            match loaded {
                Ok((version, devices)) => {
                    s.status = DaemonStatus::Running { version };
                    s.set_devices(devices);
                }
                Err(_) => s.daemon_lost(),
            }
        }
        self.push();
    }

    fn reset_tab(&self) {
        let first = self
            .state
            .borrow()
            .selected()
            .and_then(|d| view::tabs(&d.caps).first().copied());
        if let (Some(w), Some(t)) = (self.window.upgrade(), first) {
            w.set_tab(tab_id(t));
        }
    }

    /// Push every model derived from the state to the window.
    fn push(&self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        self.sync_lighting();
        self.sync_editors();
        let s = self.state.borrow();
        let (title, detail) = view::daemon_line(&s.status, s.devices.len());
        w.set_daemon_title(title.into());
        w.set_daemon_detail(detail.into());
        w.set_daemon_running(matches!(s.status, DaemonStatus::Running { .. }));
        let selected = s.selected.as_deref();
        w.set_devices(model(s.devices.iter().map(|d| device_item(d, selected))));
        let version = match &s.status {
            DaemonStatus::Running { version } => version.as_str(),
            _ => "",
        };
        match s.selected() {
            Some(d) => {
                let tabs = view::tabs(&d.caps);
                if !tabs.iter().any(|t| tab_id(*t) == w.get_tab())
                    && let Some(first) = tabs.first()
                {
                    w.set_tab(tab_id(*first));
                }
                w.set_device_name(d.id.name.clone().into());
                w.set_device_type(view::type_line(d).into());
                w.set_tabs(model(tabs.into_iter().map(tab_item)));
                w.set_info(model(view::info_rows(d, version).into_iter().map(
                    |(key, value)| InfoRow {
                        key: key.into(),
                        value: value.into(),
                    },
                )));
                self.push_lighting(&w, d);
                push_performance(&w, d);
            }
            None => {
                w.set_device_name(SharedString::new());
                w.set_device_type(SharedString::new());
                w.set_tabs(model(std::iter::empty()));
                w.set_info(model(std::iter::empty()));
            }
        }
    }
}

async fn load_all(d: &Daemon) -> zbus::Result<(String, Vec<DeviceInfo>)> {
    let version = d.version().await?;
    let mut devices = Vec::new();
    for serial in d.serials().await? {
        match d.load(&serial).await {
            Ok(info) => devices.push(info),
            Err(e) => eprintln!("glint: skipping device {serial}: {e}"),
        }
    }
    Ok((version, devices))
}

fn model<T: Clone + 'static>(items: impl Iterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items.collect::<Vec<T>>()))
}

fn device_item(d: &DeviceInfo, selected: Option<&str>) -> DeviceItem {
    DeviceItem {
        serial: d.id.serial.clone().into(),
        name: d.id.name.clone().into(),
        meta: view::rail_meta(d).into(),
        is_keyboard: d.id.kind == "keyboard",
        selected: selected == Some(d.id.serial.as_str()),
    }
}

fn tab_id(t: Tab) -> TabId {
    match t {
        Tab::Lighting => TabId::Lighting,
        Tab::KeyEditor => TabId::KeyEditor,
        Tab::Performance => TabId::Performance,
        Tab::Device => TabId::Device,
    }
}

fn tab_item(t: Tab) -> TabItem {
    let label = match t {
        Tab::Lighting => "Lighting",
        Tab::KeyEditor => "Key editor",
        Tab::Performance => "Performance",
        Tab::Device => "Device",
    };
    TabItem {
        id: tab_id(t),
        label: label.into(),
    }
}

/// Slint's resize direction index (0..7 = N NE E SE S SW W NW) to winit's.
fn resize_direction(dir: i32) -> Option<ResizeDirection> {
    use ResizeDirection::*;
    [
        North, NorthEast, East, SouthEast, South, SouthWest, West, NorthWest,
    ]
    .get(usize::try_from(dir).ok()?)
    .copied()
}

fn with_winit(window: &Weak<AppWindow>, f: impl FnOnce(&WinitWindow)) {
    if let Some(w) = window.upgrade() {
        w.window().with_winit_window(f);
    }
}

fn wire_chrome(w: &AppWindow) {
    let weak = w.as_weak();
    w.on_start_drag(move || with_winit(&weak, |win| drop(win.drag_window())));
    let weak = w.as_weak();
    w.on_start_resize(move |dir| {
        if let Some(d) = resize_direction(dir) {
            with_winit(&weak, |win| drop(win.drag_resize_window(d)));
        }
    });
    let weak = w.as_weak();
    w.on_minimize(move || with_winit(&weak, |win| win.set_minimized(true)));
    let weak = w.as_weak();
    w.on_toggle_maximize(move || with_winit(&weak, |win| win.set_maximized(!win.is_maximized())));
    w.on_close_window(|| drop(slint::quit_event_loop()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_directions_follow_slint_order() {
        assert_eq!(resize_direction(0), Some(ResizeDirection::North));
        assert_eq!(resize_direction(3), Some(ResizeDirection::SouthEast));
        assert_eq!(resize_direction(7), Some(ResizeDirection::NorthWest));
        assert_eq!(resize_direction(8), None);
        assert_eq!(resize_direction(-1), None);
    }

    #[test]
    fn tab_items_have_canvas_labels() {
        let labels: Vec<_> = [Tab::Lighting, Tab::KeyEditor, Tab::Performance, Tab::Device]
            .into_iter()
            .map(|t| tab_item(t).label.to_string())
            .collect();
        assert_eq!(labels, ["Lighting", "Key editor", "Performance", "Device"]);
        assert_eq!(tab_item(Tab::KeyEditor).id, TabId::KeyEditor);
    }
}
