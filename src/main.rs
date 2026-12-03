mod app;

#[cfg(target_os = "linux")]
use slint::winit_030::winit::platform::wayland::WindowAttributesExtWayland;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let backend = slint::BackendSelector::new().backend_name("winit".into());
    // Wayland app id and X11 WM_CLASS (one shared winit field), so launchers
    // match the window to glint.desktop.
    #[cfg(target_os = "linux")]
    let backend =
        backend.with_winit_window_attributes_hook(|attrs| attrs.with_name("glint", "glint"));
    backend.select()?;
    app::run(AppWindow::new()?)
}
