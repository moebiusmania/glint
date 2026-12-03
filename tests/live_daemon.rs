//! Read-only tests against the running OpenRazer daemon. Run with `just live`.
use glint::daemon::{Daemon, DeviceInfo};
use zbus::block_on;

mod common;

fn load(serial: &str) -> DeviceInfo {
    block_on(async {
        let d = Daemon::connect().await.unwrap();
        d.load(serial).await.unwrap()
    })
}

#[test]
#[ignore]
fn lists_devices() {
    let s = block_on(async { Daemon::connect().await?.serials().await }).unwrap();
    assert!(s.contains(&common::keyboard()) && s.contains(&common::mouse()));
}

#[test]
#[ignore]
fn loads_keyboard() {
    let d = load(&common::keyboard());
    assert_eq!(d.id.name, "Razer Huntsman Mini");
    assert_eq!(d.id.layout.as_deref(), Some("it_IT"));
    assert_eq!(d.caps.matrix, Some((5, 15)));
    assert!(d.state.zones[0].brightness.is_some_and(|b| b >= 0.0));
}

#[test]
#[ignore]
fn loads_mouse() {
    let d = load(&common::mouse());
    assert_eq!(d.caps.zones.len(), 2);
    let (x, y, max) = d.state.dpi.unwrap();
    assert!(x >= 100 && y >= 100 && max == 20000);
    assert!(matches!(d.state.poll_rate, Some(125 | 500 | 1000)));
}

#[test]
#[ignore]
fn events_registers() {
    block_on(async { Daemon::connect().await?.events().await.map(|_| ()) }).unwrap();
}
