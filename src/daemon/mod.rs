//! zbus client for the OpenRazer daemon (`org.razer` on the session bus).

use crate::model::caps::{Capabilities, CapsError, Zone, capabilities};
use crate::model::effect::{
    Args, Call, EffectKind, Speed, Variant, WaveDir, first_colour, parse_effect, speed_from_daemon,
    wave_from_daemon,
};
use futures_util::future::{join, join_all, join3, join5};
use futures_util::{Stream, StreamExt, stream};
use zbus::{Connection, Message, MessageStream, message::Type as MsgType};

const SERVICE: &str = "org.razer";
const MANAGER_PATH: &str = "/org/razer";
const MISC: &str = "razer.device.misc";
const DPI: &str = "razer.device.dpi";
const CHROMA: &str = "razer.device.lighting.chroma";

/// What `getDeviceType` reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
    Other(String),
}

impl DeviceKind {
    pub fn parse(s: &str) -> DeviceKind {
        match s {
            "keyboard" => DeviceKind::Keyboard,
            "mouse" => DeviceKind::Mouse,
            other => DeviceKind::Other(other.to_string()),
        }
    }

    /// The daemon's name for the kind.
    pub fn name(&self) -> &str {
        match self {
            DeviceKind::Keyboard => "keyboard",
            DeviceKind::Mouse => "mouse",
            DeviceKind::Other(s) => s,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub serial: String,
    pub name: String,
    pub kind: DeviceKind,
    pub firmware: String,
    pub driver: String,
    pub vid_pid: (u16, u16),
    pub layout: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ZoneState {
    pub effect: Option<(EffectKind, Variant)>,
    pub colour: Option<[u8; 3]>,
    /// 0..100; `None` when the zone has none or the read failed.
    pub brightness: Option<f64>,
    pub speed: Option<Speed>,
    pub wave: Option<WaveDir>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceState {
    pub zones: Vec<ZoneState>,
    /// x, y, max
    pub dpi: Option<(u16, u16, u16)>,
    pub poll_rate: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub id: Identity,
    pub caps: Capabilities,
    pub state: DeviceState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonEvent {
    DevicesChanged,
    DaemonLost,
    DaemonBack,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Bus(#[from] zbus::Error),
    #[error(transparent)]
    Caps(#[from] CapsError),
}

/// Map a `NameOwnerChanged` for `name` with `new_owner` to an event.
fn owner_event(name: &str, new_owner: &str) -> Option<DaemonEvent> {
    if name != SERVICE {
        return None;
    }
    Some(if new_owner.is_empty() {
        DaemonEvent::DaemonLost
    } else {
        DaemonEvent::DaemonBack
    })
}

fn owner_changed(msg: &Message) -> Option<DaemonEvent> {
    let (name, _old, new): (String, String, String) = msg.body().deserialize().ok()?;
    owner_event(&name, &new)
}

fn device_path(serial: &str) -> String {
    format!("/org/razer/device/{serial}")
}

fn brightness_method(prefix: &str, verb: &str) -> String {
    format!("{verb}{prefix}Brightness")
}

/// The first two values of a daemon `ai` reply as `u16`s; `None` when the
/// reply is short or a value is out of range.
fn u16_pair(v: &[i32]) -> Option<(u16, u16)> {
    match v {
        [a, b, ..] => Some((u16::try_from(*a).ok()?, u16::try_from(*b).ok()?)),
        _ => None,
    }
}

#[derive(Clone)]
pub struct Daemon {
    conn: Connection,
}

impl Daemon {
    pub async fn connect() -> zbus::Result<Daemon> {
        Ok(Daemon {
            conn: Connection::session().await?,
        })
    }

    async fn call<B>(
        &self,
        path: &str,
        iface: &str,
        method: &str,
        body: &B,
    ) -> zbus::Result<Message>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        self.conn
            .call_method(Some(SERVICE), path, Some(iface), method, body)
            .await
    }

    async fn get<T>(&self, serial: &str, iface: &str, method: &str) -> zbus::Result<T>
    where
        T: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        let msg = self.call(&device_path(serial), iface, method, &()).await?;
        msg.body().deserialize()
    }

    /// A zone getter, if the zone has it and the read succeeds.
    async fn zone_get<T>(&self, serial: &str, zone: &Zone, method: String) -> Option<T>
    where
        T: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        let iface = zone.methods.get(&method)?;
        self.get(serial, iface, &method).await.ok()
    }

    pub async fn version(&self) -> zbus::Result<String> {
        let msg = self
            .call(MANAGER_PATH, "razer.daemon", "version", &())
            .await?;
        msg.body().deserialize()
    }

    pub async fn serials(&self) -> zbus::Result<Vec<String>> {
        let msg = self
            .call(MANAGER_PATH, "razer.devices", "getDevices", &())
            .await?;
        msg.body().deserialize()
    }

    /// Whether the daemon copies effects (with their colours) and brightness
    /// from one device to the others: true when any device does.
    pub async fn sync_effects(&self) -> zbus::Result<bool> {
        let msg = self
            .call(MANAGER_PATH, "razer.devices", "getSyncEffects", &())
            .await?;
        msg.body().deserialize()
    }

    /// Turn the daemon's effect sync on or off for every device. The daemon
    /// forgets it on restart.
    pub async fn set_sync_effects(&self, on: bool) -> zbus::Result<()> {
        self.call(MANAGER_PATH, "razer.devices", "syncEffects", &(on,))
            .await?;
        Ok(())
    }

    /// Identity, capabilities and state of one device. The independent reads
    /// are sent together, so a load costs a few round trips, not dozens.
    pub async fn load(&self, serial: &str) -> Result<DeviceInfo, LoadError> {
        let text = |method: &'static str| async move {
            self.get::<String>(serial, MISC, method)
                .await
                .unwrap_or_default()
        };
        let ((xml, has_matrix, dims, vid_pid, layout), (name, kind, firmware), driver) = join3(
            join5(
                self.get::<String>(serial, "org.freedesktop.DBus.Introspectable", "Introspect"),
                self.get::<bool>(serial, MISC, "hasMatrix"),
                self.get::<Vec<i32>>(serial, MISC, "getMatrixDimensions"),
                self.get::<Vec<i32>>(serial, MISC, "getVidPid"),
                self.get::<String>(serial, MISC, "getKeyboardLayout"),
            ),
            join3(
                text("getDeviceName"),
                text("getDeviceType"),
                text("getFirmware"),
            ),
            text("getDriverVersion"),
        )
        .await;
        let dims = if has_matrix.unwrap_or(false) {
            dims.ok().and_then(|d| match d[..] {
                [r, c, ..] => Some((u8::try_from(r).ok()?, u8::try_from(c).ok()?)),
                _ => None,
            })
        } else {
            None
        };
        let caps = capabilities(&xml?, dims)?;
        let id = Identity {
            serial: serial.to_string(),
            name,
            kind: DeviceKind::parse(&kind),
            firmware,
            driver,
            vid_pid: vid_pid.ok().and_then(|v| u16_pair(&v)).unwrap_or((0, 0)),
            layout: layout.ok(),
        };
        let state = self.read_state(serial, &caps).await;
        Ok(DeviceInfo { id, caps, state })
    }

    async fn read_zone(&self, serial: &str, z: &Zone) -> ZoneState {
        let p = &z.prefix;
        let (effect, colour, brightness, speed, wave) = join5(
            self.zone_get::<String>(serial, z, format!("get{p}Effect")),
            self.zone_get::<Vec<u8>>(serial, z, format!("get{p}EffectColors")),
            self.zone_get::<f64>(serial, z, brightness_method(p, "get")),
            self.zone_get::<i32>(serial, z, format!("get{p}EffectSpeed")),
            self.zone_get::<i32>(serial, z, format!("get{p}WaveDir")),
        )
        .await;
        ZoneState {
            effect: effect.and_then(|n| parse_effect(&n)),
            colour: colour.and_then(|b| first_colour(&b)),
            brightness,
            speed: speed.and_then(speed_from_daemon),
            wave: wave.and_then(wave_from_daemon),
        }
    }

    /// Every readable setting of the device; a failed read leaves its field `None`.
    pub async fn read_state(&self, serial: &str, caps: &Capabilities) -> DeviceState {
        let zones = join_all(caps.zones.iter().map(|z| self.read_zone(serial, z)));
        let dpi = async {
            if !caps.dpi {
                return None;
            }
            let (xy, max) = join(
                self.get::<Vec<i32>>(serial, DPI, "getDPI"),
                self.get::<i32>(serial, DPI, "maxDPI"),
            )
            .await;
            let (x, y) = u16_pair(&xy.ok()?)?;
            Some((x, y, u16::try_from(max.ok()?).ok()?))
        };
        let poll_rate = async {
            if !caps.poll_rate {
                return None;
            }
            let hz = self.get::<i32>(serial, MISC, "getPollRate").await.ok()?;
            u16::try_from(hz).ok()
        };
        let (zones, (dpi, poll_rate)) = join(zones, join(dpi, poll_rate)).await;
        DeviceState {
            zones,
            dpi,
            poll_rate,
        }
    }

    pub async fn apply(&self, serial: &str, call: &Call) -> zbus::Result<()> {
        let path = device_path(serial);
        let (i, m) = (call.interface.as_str(), call.method.as_str());
        match call.args {
            Args::None => self.call(&path, i, m, &()).await?,
            Args::Rgb(r, g, b) => self.call(&path, i, m, &(r, g, b)).await?,
            Args::RgbSpeed(r, g, b, s) => self.call(&path, i, m, &(r, g, b, s)).await?,
            Args::Byte(v) => self.call(&path, i, m, &(v,)).await?,
            Args::Int(v) => self.call(&path, i, m, &(v,)).await?,
            Args::Double(v) => self.call(&path, i, m, &(v,)).await?,
            Args::RgbDouble(r, g, b, d) => self.call(&path, i, m, &(r, g, b, d)).await?,
        };
        Ok(())
    }

    pub async fn set_brightness(&self, serial: &str, zone: &Zone, value: f64) -> zbus::Result<()> {
        let method = brightness_method(&zone.prefix, "set");
        let iface = zone
            .methods
            .get(&method)
            .ok_or_else(|| zbus::Error::Failure(format!("zone {} has no {method}", zone.id)))?;
        self.call(&device_path(serial), iface, &method, &(value,))
            .await?;
        Ok(())
    }

    pub async fn set_dpi(&self, serial: &str, x: u16, y: u16) -> zbus::Result<()> {
        self.call(&device_path(serial), DPI, "setDPI", &(x, y))
            .await?;
        Ok(())
    }

    pub async fn set_poll_rate(&self, serial: &str, hz: u16) -> zbus::Result<()> {
        self.call(&device_path(serial), MISC, "setPollRate", &(hz,))
            .await?;
        Ok(())
    }

    pub async fn push_rows(&self, serial: &str, rows: &[Vec<u8>]) -> zbus::Result<()> {
        let path = device_path(serial);
        for row in rows {
            self.call(&path, CHROMA, "setKeyRow", &(row.as_slice(),))
                .await?;
        }
        self.call(&path, CHROMA, "setCustom", &()).await?;
        Ok(())
    }

    /// Device hot-plug signals merged with `org.razer` name-owner changes.
    /// Async only because the match rules must be registered with the bus.
    pub async fn events(&self) -> zbus::Result<impl Stream<Item = DaemonEvent> + use<>> {
        let owner = zbus::MatchRule::builder()
            .msg_type(MsgType::Signal)
            .sender("org.freedesktop.DBus")
            .interface("org.freedesktop.DBus")
            .member("NameOwnerChanged")
            .arg(0, SERVICE)
            .build()?;
        // Only the daemon's own signals: the bus resolves the well-known name
        // to its current owner, so other clients can't trigger reloads.
        let devices = |member: &'static str| {
            zbus::MatchRule::builder()
                .msg_type(MsgType::Signal)
                .sender(SERVICE)
                .interface("razer.devices")
                .member(member)
                .build()
        };
        let owner = MessageStream::for_match_rule(owner, &self.conn, None).await?;
        let added =
            MessageStream::for_match_rule(devices("device_added")?, &self.conn, None).await?;
        let removed =
            MessageStream::for_match_rule(devices("device_removed")?, &self.conn, None).await?;
        let owner = owner.filter_map(|m| async move { m.ok().and_then(|m| owner_changed(&m)) });
        let devs = stream::select(added, removed)
            .filter_map(|m| async move { m.ok().map(|_| DaemonEvent::DevicesChanged) });
        Ok(stream::select(owner, devs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_events() {
        assert_eq!(owner_event("org.razer", ""), Some(DaemonEvent::DaemonLost));
        assert_eq!(
            owner_event("org.razer", ":1.42"),
            Some(DaemonEvent::DaemonBack)
        );
        assert_eq!(owner_event("org.other", ""), None);
    }

    #[test]
    fn brightness_names() {
        assert_eq!(brightness_method("", "get"), "getBrightness");
        assert_eq!(brightness_method("Logo", "set"), "setLogoBrightness");
    }

    #[test]
    fn device_paths() {
        assert_eq!(device_path("PM1"), "/org/razer/device/PM1");
    }

    #[test]
    fn u16_pairs_reject_out_of_range() {
        assert_eq!(u16_pair(&[1800, 900, 7]), Some((1800, 900)));
        assert_eq!(u16_pair(&[-1, 900]), None);
        assert_eq!(u16_pair(&[70000, 900]), None);
        assert_eq!(u16_pair(&[5]), None);
    }

    #[test]
    fn device_kinds() {
        assert_eq!(DeviceKind::parse("keyboard"), DeviceKind::Keyboard);
        assert_eq!(DeviceKind::parse("mouse"), DeviceKind::Mouse);
        let k = DeviceKind::parse("headset");
        assert_eq!(k, DeviceKind::Other("headset".into()));
        assert_eq!(k.name(), "headset");
    }
}
