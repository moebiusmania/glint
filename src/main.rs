mod app;

use slint::winit_030::winit::platform::wayland::WindowAttributesExtWayland;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    // Wayland app id and X11 WM_CLASS (one shared winit field), so launchers
    // match the window to glint.desktop.
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attrs| attrs.with_name("glint", "glint"))
        .select()?;
    app::run(AppWindow::new()?)
}
