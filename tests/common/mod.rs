//! Shared by the live tests: which devices to test with.

/// The serial of the device to test with, from `var`. Kept out of the
/// repository: serials identify one person's hardware.
pub fn serial(var: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| {
        panic!("set {var} to the device's serial (`busctl --user call org.razer /org/razer razer.devices getDevices`)")
    })
}

#[allow(dead_code)] // not every live test uses both devices
pub fn keyboard() -> String {
    serial("GLINT_LIVE_KEYBOARD")
}

#[allow(dead_code)]
pub fn mouse() -> String {
    serial("GLINT_LIVE_MOUSE")
}
