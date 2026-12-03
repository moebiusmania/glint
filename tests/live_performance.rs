//! Hardware-changing check of the Performance tab's calls against the running
//! daemon: DPI and poll rate are set, read back with `read_state`, then put back
//! to what they were, even on failure. Run with `just live`.
use glint::daemon::Daemon;
use glint::view::performance::snap_dpi;
use zbus::block_on;

const MOUSE: &str = "PM2003H14433498";

#[test]
#[ignore = "changes the mouse's DPI and poll rate"]
fn dpi_and_poll_rate_roundtrip() {
    block_on(async {
        let d = Daemon::connect().await.unwrap();
        let dev = d.load(MOUSE).await.unwrap();
        let (x, y, max) = dev.state.dpi.unwrap();
        let poll = dev.state.poll_rate.unwrap();
        let result = async {
            d.set_dpi(MOUSE, snap_dpi(812.0, max)).await?;
            d.set_poll_rate(MOUSE, 500).await?;
            Ok::<_, zbus::Error>(d.read_state(MOUSE, &dev.caps).await)
        }
        .await;
        // Restore before asserting.
        let back_dpi = d.set_dpi(MOUSE, x).await;
        let back_poll = d.set_poll_rate(MOUSE, poll).await;
        let now = result.unwrap().unwrap();
        assert_eq!(
            (now.dpi.map(|t| (t.0, t.1)), now.poll_rate),
            (Some((800, 800)), Some(500))
        );
        back_dpi.unwrap();
        back_poll.unwrap();
        let after = d.read_state(MOUSE, &dev.caps).await.unwrap();
        assert_eq!(
            (after.dpi.map(|t| (t.0, t.1)), after.poll_rate),
            (Some((x, y)), Some(poll))
        );
    });
}
