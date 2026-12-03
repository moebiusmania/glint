//! zbus client for the OpenRazer daemon (`org.razer` on the session bus).

use crate::model::caps::{Capabilities, Zone, capabilities};
use crate::model::effect::{
    Args, Call, EffectKind, Speed, Variant, WaveDir, first_colour, parse_effect, speed_from_daemon,
    wave_from_daemon,
};
use futures_util::{Stream, StreamExt, stream};
use zbus::{Connection, Message, MessageStream, message::Type as MsgType};

const SERVICE: &str = "org.razer";
const MANAGER_PATH: &str = "/org/razer";
const MISC: &str = "razer.device.misc";
const DPI: &str = "razer.device.dpi";
const CHROMA: &str = "razer.device.lighting.chroma";

#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub serial: String,
    pub name: String,
    pub kind: String,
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

    pub async fn load(&self, serial: &str) -> zbus::Result<DeviceInfo> {
        let xml: String = self
            .get(serial, "org.freedesktop.DBus.Introspectable", "Introspect")
            .await?;
        let has_matrix = self
            .get::<bool>(serial, MISC, "hasMatrix")
            .await
            .unwrap_or(false);
        let dims = if has_matrix {
            self.get::<Vec<i32>>(serial, MISC, "getMatrixDimensions")
                .await
                .ok()
                .and_then(|d| match d[..] {
                    [r, c, ..] => Some((u8::try_from(r).ok()?, u8::try_from(c).ok()?)),
                    _ => None,
                })
        } else {
            None
        };
        let caps = capabilities(&xml, dims).map_err(|e| zbus::Error::Failure(e.to_string()))?;
        let vid_pid = match self.get::<Vec<i32>>(serial, MISC, "getVidPid").await {
            Ok(v) if v.len() >= 2 => (v[0] as u16, v[1] as u16),
            _ => (0, 0),
        };
        let id = Identity {
            serial: serial.to_string(),
            name: self
                .get(serial, MISC, "getDeviceName")
                .await
                .unwrap_or_default(),
            kind: self
                .get(serial, MISC, "getDeviceType")
                .await
                .unwrap_or_default(),
            firmware: self
                .get(serial, MISC, "getFirmware")
                .await
                .unwrap_or_default(),
            driver: self
                .get(serial, MISC, "getDriverVersion")
                .await
                .unwrap_or_default(),
            vid_pid,
            layout: self
                .get::<String>(serial, MISC, "getKeyboardLayout")
                .await
                .ok(),
        };
        let state = self.read_state(serial, &caps).await?;
        Ok(DeviceInfo { id, caps, state })
    }

    pub async fn read_state(&self, serial: &str, caps: &Capabilities) -> zbus::Result<DeviceState> {
        let mut zones = Vec::new();
        for z in &caps.zones {
            let p = &z.prefix;
            let read = |method: String| z.methods.get(&method).cloned().map(|i| (i, method));
            let effect = match read(format!("get{p}Effect")) {
                Some((i, m)) => self
                    .get::<String>(serial, &i, &m)
                    .await
                    .ok()
                    .and_then(|n| parse_effect(&n)),
                None => None,
            };
            let colour = match read(format!("get{p}EffectColors")) {
                Some((i, m)) => self
                    .get::<Vec<u8>>(serial, &i, &m)
                    .await
                    .ok()
                    .and_then(|b| first_colour(&b)),
                None => None,
            };
            let brightness = match read(brightness_method(p, "get")) {
                Some((i, m)) => self.get::<f64>(serial, &i, &m).await.ok(),
                None => None,
            };
            let speed = match read(format!("get{p}EffectSpeed")) {
                Some((i, m)) => self
                    .get::<i32>(serial, &i, &m)
                    .await
                    .ok()
                    .and_then(speed_from_daemon),
                None => None,
            };
            let wave = match read(format!("get{p}WaveDir")) {
                Some((i, m)) => self
                    .get::<i32>(serial, &i, &m)
                    .await
                    .ok()
                    .and_then(wave_from_daemon),
                None => None,
            };
            zones.push(ZoneState {
                effect,
                colour,
                brightness,
                speed,
                wave,
            });
        }
        let dpi = if caps.dpi {
            let xy = self.get::<Vec<i32>>(serial, DPI, "getDPI").await.ok();
            let max = self.get::<i32>(serial, DPI, "maxDPI").await.ok();
            match (xy, max) {
                (Some(xy), Some(max)) if xy.len() >= 2 => {
                    Some((xy[0] as u16, xy[1] as u16, max as u16))
                }
                _ => None,
            }
        } else {
            None
        };
        let poll_rate = if caps.poll_rate {
            self.get::<i32>(serial, MISC, "getPollRate")
                .await
                .ok()
                .map(|r| r as u16)
        } else {
            None
        };
        Ok(DeviceState {
            zones,
            dpi,
            poll_rate,
        })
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

    pub async fn set_dpi(&self, serial: &str, dpi: u16) -> zbus::Result<()> {
        self.call(&device_path(serial), DPI, "setDPI", &(dpi, dpi))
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
        let devices = |member: &'static str| {
            zbus::MatchRule::builder()
                .msg_type(MsgType::Signal)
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
}
