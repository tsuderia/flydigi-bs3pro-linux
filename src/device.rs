//! Bluetooth LE transport via BlueZ (bluer).

use crate::i18n::Tr;
use crate::protocol::*;
use bluer::gatt::remote::Characteristic;
use bluer::{Adapter, Address, Device, Session};
use futures::{FutureExt, Stream, StreamExt};
use std::pin::Pin;
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

pub const DEVICE_NAME: &str = "FlyDigi BS3PRO";
const WRITE_UUID: &str = "0000fff2-0000-1000-8000-00805f9b34fb";
const NOTIFY_UUID: &str = "0000fff1-0000-1000-8000-00805f9b34fb";

#[derive(Debug, Clone, PartialEq)]
pub enum DevError {
    NoAdapter,
    NotFound,
    NoCharacteristics,
    Timeout,
    Disconnected,
    Bluetooth(String),
}

impl DevError {
    pub fn message(&self, tr: &Tr) -> String {
        match self {
            DevError::NoAdapter => tr.err_no_adapter.into(),
            DevError::NotFound => tr.err_not_found.into(),
            DevError::NoCharacteristics => tr.err_no_chars.into(),
            DevError::Timeout => tr.err_timeout.into(),
            DevError::Disconnected => tr.err_disconnected.into(),
            DevError::Bluetooth(e) => format!("{}: {e}", tr.err_bluetooth),
        }
    }
}

impl From<bluer::Error> for DevError {
    fn from(e: bluer::Error) -> Self {
        DevError::Bluetooth(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, DevError>;

type Notify = Pin<Box<dyn Stream<Item = Vec<u8>> + Send>>;

pub struct Bs3 {
    _session: Session,
    device: Device,
    writer: Characteristic,
    notify: Notify,
    pub address: Address,
}

fn is_bs3_name(name: &str) -> bool {
    name == DEVICE_NAME || name.starts_with("FlyDigi BS3")
}

async fn device_name(dev: &Device) -> Option<String> {
    match dev.name().await.ok().flatten() {
        Some(n) => Some(n),
        None => dev.alias().await.ok(),
    }
}

async fn find_known(adapter: &Adapter, wanted: Option<Address>) -> Result<Option<Device>> {
    for addr in adapter.device_addresses().await? {
        if let Some(w) = wanted {
            if addr == w {
                return Ok(Some(adapter.device(addr)?));
            }
            continue;
        }
        let dev = adapter.device(addr)?;
        if device_name(&dev).await.is_some_and(|n| is_bs3_name(&n)) {
            return Ok(Some(dev));
        }
    }
    Ok(None)
}

/// Runs discovery for a while in case the cooler is not cached by BlueZ yet.
async fn discover(adapter: &Adapter, wanted: Option<Address>, limit: Duration) -> Result<Option<Device>> {
    let events = adapter.discover_devices().await?;
    futures::pin_mut!(events);
    let deadline = Instant::now() + limit;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match timeout(left, events.next()).await {
            Err(_) | Ok(None) => return Ok(None),
            Ok(Some(bluer::AdapterEvent::DeviceAdded(addr))) => {
                if wanted.is_some_and(|w| w != addr) {
                    continue;
                }
                let dev = adapter.device(addr)?;
                if wanted.is_some() || device_name(&dev).await.is_some_and(|n| is_bs3_name(&n)) {
                    return Ok(Some(dev));
                }
            }
            Ok(Some(_)) => {}
        }
    }
}

impl Bs3 {
    /// `address`: `None` or "auto" → search by name.
    pub async fn connect(address: Option<&str>) -> Result<Self> {
        let wanted: Option<Address> = match address.map(str::trim) {
            None | Some("") => None,
            Some(a) if a.eq_ignore_ascii_case("auto") => None,
            Some(a) => Some(a.parse().map_err(|_| DevError::Bluetooth(format!("bad address {a}")))?),
        };

        let session = Session::new().await?;
        let mut adapters = Vec::new();
        for name in session.adapter_names().await? {
            let adapter = session.adapter(&name)?;
            if adapter.is_powered().await.unwrap_or(false) {
                adapters.push(adapter);
            }
        }
        if adapters.is_empty() {
            return Err(DevError::NoAdapter);
        }

        let mut found = None;
        for adapter in &adapters {
            if let Some(d) = find_known(adapter, wanted).await? {
                found = Some(d);
                break;
            }
        }
        if found.is_none() {
            found = discover(&adapters[0], wanted, Duration::from_secs(8)).await?;
        }
        let device = found.ok_or(DevError::NotFound)?;

        if !device.is_connected().await? {
            let mut last = None;
            for _ in 0..3 {
                match timeout(Duration::from_secs(10), device.connect()).await {
                    Ok(Ok(())) => {
                        last = None;
                        break;
                    }
                    Ok(Err(e)) => last = Some(DevError::from(e)),
                    Err(_) => last = Some(DevError::Timeout),
                }
                sleep(Duration::from_millis(700)).await;
            }
            if let Some(e) = last {
                return Err(e);
            }
        }

        // Wait for GATT services to be resolved.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !device.is_services_resolved().await? {
            if Instant::now() > deadline {
                return Err(DevError::Timeout);
            }
            sleep(Duration::from_millis(200)).await;
        }

        let mut writer = None;
        let mut notifier = None;
        for service in device.services().await? {
            for ch in service.characteristics().await? {
                let uuid = ch.uuid().await?.to_string();
                if uuid == WRITE_UUID {
                    writer = Some(ch);
                } else if uuid == NOTIFY_UUID {
                    notifier = Some(ch);
                }
            }
        }
        let (Some(writer), Some(notifier)) = (writer, notifier) else {
            return Err(DevError::NoCharacteristics);
        };
        let notify: Notify = Box::pin(notifier.notify().await?);

        Ok(Self { address: device.address(), _session: session, device, writer, notify })
    }

    pub async fn is_connected(&self) -> bool {
        self.device.is_connected().await.unwrap_or(false)
    }

    pub async fn write(&self, command: u8, payload: &[u8]) -> Result<()> {
        let frame = build_frame(command, payload);
        match timeout(Duration::from_secs(5), self.writer.write(&frame)).await {
            Ok(r) => Ok(r?),
            Err(_) => Err(DevError::Timeout),
        }
    }

    pub async fn status(&mut self) -> Result<Status> {
        // Drop stale notifications.
        loop {
            match self.notify.next().now_or_never() {
                Some(Some(_)) => continue,
                Some(None) => return Err(DevError::Disconnected),
                None => break,
            }
        }
        self.write(CMD_QUERY, &[]).await?;
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match timeout(left, self.notify.next()).await {
                Err(_) => return Err(DevError::Timeout),
                Ok(None) => return Err(DevError::Disconnected),
                Ok(Some(data)) => {
                    if let Some(st) = decode_status(&data) {
                        return Ok(st);
                    }
                }
            }
        }
    }

    pub async fn set_gear(&self, gear: Gear) -> Result<()> {
        self.write(CMD_GEAR, &[gear.code()]).await
    }

    pub async fn set_rpm(&self, rpm: u16) -> Result<()> {
        let rpm = rpm.clamp(RPM_MIN, RPM_MAX);
        self.write(CMD_REALTIME, &[]).await?;
        self.write(CMD_RPM, &rpm.to_le_bytes()).await
    }

    pub async fn rgb_power(&self, on: bool) -> Result<()> {
        self.write(CMD_LIGHT_POWER, &[on as u8]).await
    }

    pub async fn set_light(&self, mode: LightMode, colors: &[Rgb], speed: LightSpeed, brightness: u8) -> Result<()> {
        for s in light_sequence(mode, colors, speed, brightness) {
            self.write(s.command, &s.payload).await?;
            if s.delay_ms > 0 {
                sleep(Duration::from_millis(s.delay_ms)).await;
            }
        }
        Ok(())
    }
}
