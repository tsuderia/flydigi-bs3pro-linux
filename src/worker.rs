//! Background controller: owns the Bluetooth connection, polls status,
//! reads temperatures and runs the automatic fan curve. The GUI talks to it
//! through a command channel and reads a shared snapshot.

use crate::config::{AutoSettings, LightSettings};
use crate::device::{Bs3, DevError};
use crate::protocol::{Gear, Status};
use crate::thermal::{self, interpolate_curve, smooth, Temperatures, DEADBAND_RPM, PANIC_TEMP};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

pub const HISTORY_SECS: f64 = 300.0;

#[derive(Debug, Clone)]
pub enum Command {
    SetGear(Gear),
    SetRpm(u16),
    RgbPower(bool),
    SetLight(LightSettings),
    SetAuto(AutoSettings),
    SetAddress(String),
    SetPollInterval(u64),
    Reconnect,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Conn {
    Searching,
    Connected(String),
    Failed(DevError),
}

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    /// Seconds since worker start.
    pub t: f64,
    pub rpm: Option<f32>,
    pub temp: Option<f32>,
}

#[derive(Debug, Clone)]
pub enum Outcome {
    Ok,
    Err(DevError),
}

#[derive(Debug, Clone)]
pub struct Shared {
    pub conn: Conn,
    pub status: Option<Status>,
    pub temps: Temperatures,
    pub smoothed: Option<f32>,
    pub auto: AutoSettings,
    pub calculated_rpm: Option<i32>,
    pub last_applied_rpm: Option<i32>,
    pub auto_error: Option<DevError>,
    pub history: VecDeque<Sample>,
    pub busy: bool,
    /// Result of the last user command, with a sequence number so the GUI can
    /// show each result once.
    pub last_outcome: Option<(u64, Outcome)>,
    pub now: f64,
}

pub struct Handle {
    pub shared: Arc<Mutex<Shared>>,
    tx: mpsc::UnboundedSender<Command>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Handle {
    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    pub fn snapshot(&self) -> Shared {
        self.shared.lock().unwrap().clone()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// `on_change` is called after every state change (e.g. to request a repaint).
pub fn spawn(
    address: String,
    auto: AutoSettings,
    poll_interval: u64,
    on_change: impl Fn() + Send + 'static,
) -> Handle {
    let shared = Arc::new(Mutex::new(Shared {
        conn: Conn::Searching,
        status: None,
        temps: Temperatures::default(),
        smoothed: None,
        auto,
        calculated_rpm: None,
        last_applied_rpm: None,
        auto_error: None,
        history: VecDeque::new(),
        busy: false,
        last_outcome: None,
        now: 0.0,
    }));
    let (tx, rx) = mpsc::unbounded_channel();
    let s2 = shared.clone();
    let thread = std::thread::Builder::new()
        .name("bs3-worker".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(Worker::new(s2, address, poll_interval, Box::new(on_change)).run(rx));
        })
        .expect("spawn worker thread");
    Handle { shared, tx, thread: Some(thread) }
}

struct Worker {
    shared: Arc<Mutex<Shared>>,
    address: String,
    poll: Duration,
    dev: Option<Bs3>,
    next_connect: Instant,
    start: Instant,
    seq: u64,
    on_change: Box<dyn Fn() + Send>,
}

impl Worker {
    fn new(shared: Arc<Mutex<Shared>>, address: String, poll: u64, on_change: Box<dyn Fn() + Send>) -> Self {
        Self {
            shared,
            address,
            poll: Duration::from_secs(poll.clamp(1, 30)),
            dev: None,
            next_connect: Instant::now(),
            start: Instant::now(),
            seq: 0,
            on_change,
        }
    }

    fn update(&self, f: impl FnOnce(&mut Shared)) {
        {
            let mut s = self.shared.lock().unwrap();
            f(&mut s);
            s.now = self.start.elapsed().as_secs_f64();
        }
        (self.on_change)();
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Command>) {
        let mut poll_tick = tokio::time::interval(self.poll);
        poll_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut auto_tick = tokio::time::interval(Duration::from_secs(4));
        auto_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                cmd = rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    match cmd {
                        Command::Shutdown => break,
                        Command::SetPollInterval(s) => {
                            self.poll = Duration::from_secs(s.clamp(1, 30));
                            poll_tick = tokio::time::interval(self.poll);
                            poll_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        }
                        other => self.handle(other).await,
                    }
                }
                _ = poll_tick.tick() => self.poll_once().await,
                _ = auto_tick.tick() => self.auto_once().await,
            }
        }
    }

    async fn ensure_connected(&mut self) -> bool {
        if self.dev.is_some() {
            return true;
        }
        if Instant::now() < self.next_connect {
            return false;
        }
        self.update(|s| s.conn = Conn::Searching);
        match Bs3::connect(Some(&self.address)).await {
            Ok(dev) => {
                let addr = dev.address.to_string();
                self.dev = Some(dev);
                self.update(|s| s.conn = Conn::Connected(addr));
                true
            }
            Err(e) => {
                self.next_connect = Instant::now() + Duration::from_secs(5);
                self.update(|s| {
                    s.conn = Conn::Failed(e);
                    s.status = None;
                });
                false
            }
        }
    }

    fn drop_connection(&mut self, err: DevError) {
        self.dev = None;
        self.next_connect = Instant::now() + Duration::from_secs(2);
        self.update(|s| {
            s.conn = Conn::Failed(err);
            s.status = None;
        });
    }

    async fn poll_once(&mut self) {
        let temps = tokio::task::spawn_blocking(thermal::read_temperatures).await.unwrap_or_default();
        let mut status = None;
        if self.ensure_connected().await {
            let dev = self.dev.as_mut().unwrap();
            match dev.status().await {
                Ok(st) => status = Some(st),
                Err(DevError::Timeout) if dev.is_connected().await => {}
                Err(e) => self.drop_connection(e),
            }
        }
        let t = self.start.elapsed().as_secs_f64();
        self.update(|s| {
            let src = s.auto.source;
            let temp = temps.pick(src).map(|r| r.celsius);
            if let Some(st) = &status {
                s.status = Some(st.clone());
            }
            s.temps = temps;
            s.history.push_back(Sample { t, rpm: status.as_ref().map(|st| st.current_rpm as f32), temp });
            while s.history.front().is_some_and(|x| t - x.t > HISTORY_SECS) {
                s.history.pop_front();
            }
        });
    }

    async fn auto_once(&mut self) {
        let (auto, temps, last) = {
            let s = self.shared.lock().unwrap();
            (s.auto.clone(), s.temps.clone(), s.last_applied_rpm)
        };
        let reading = temps.pick(auto.source).map(|r| r.celsius);
        let mut smoothed = None;
        self.update(|s| {
            if let Some(t) = reading {
                s.smoothed = Some(smooth(s.smoothed, t));
            }
            smoothed = s.smoothed;
        });
        if !auto.enabled {
            return;
        }
        let (Some(current), Some(smoothed)) = (reading, smoothed) else { return };
        let target = if current >= PANIC_TEMP { 4000 } else { interpolate_curve(&auto.curve, smoothed) };
        self.update(|s| s.calculated_rpm = Some(target));
        if last.is_some_and(|l| (target - l).abs() < DEADBAND_RPM) {
            return;
        }
        if !self.ensure_connected().await {
            return;
        }
        let res = self.dev.as_ref().unwrap().set_rpm(target as u16).await;
        match res {
            Ok(()) => self.update(|s| {
                s.last_applied_rpm = Some(target);
                s.auto_error = None;
            }),
            Err(e) => {
                self.update(|s| s.auto_error = Some(e.clone()));
                self.drop_connection(e);
            }
        }
    }

    async fn handle(&mut self, cmd: Command) {
        match &cmd {
            Command::SetAuto(a) => {
                let a = a.clone();
                self.update(|s| {
                    s.auto = a;
                    s.smoothed = None;
                    s.calculated_rpm = None;
                    s.last_applied_rpm = None;
                    s.auto_error = None;
                });
                self.auto_once().await;
                return;
            }
            Command::SetAddress(a) => {
                self.address = a.clone();
                self.dev = None;
                self.next_connect = Instant::now();
                self.poll_once().await;
                return;
            }
            Command::Reconnect => {
                self.dev = None;
                self.next_connect = Instant::now();
                self.poll_once().await;
                return;
            }
            _ => {}
        }

        // Manual fan commands turn automation off.
        if matches!(cmd, Command::SetGear(_) | Command::SetRpm(_)) {
            self.update(|s| {
                s.auto.enabled = false;
                s.calculated_rpm = None;
                s.last_applied_rpm = None;
            });
        }

        self.update(|s| s.busy = true);
        let result = if self.ensure_connected().await {
            let dev = self.dev.as_ref().unwrap();
            match cmd {
                Command::SetGear(g) => dev.set_gear(g).await,
                Command::SetRpm(r) => dev.set_rpm(r).await,
                Command::RgbPower(on) => dev.rgb_power(on).await,
                Command::SetLight(l) => {
                    let n = l.mode.colors_used().max(1);
                    dev.set_light(l.mode, &l.colors[..n], l.speed, l.brightness).await
                }
                _ => Ok(()),
            }
        } else {
            let s = self.shared.lock().unwrap();
            Err(match &s.conn {
                Conn::Failed(e) => e.clone(),
                _ => DevError::NotFound,
            })
        };
        self.seq += 1;
        let seq = self.seq;
        let failed = result.as_ref().err().cloned();
        self.update(|s| {
            s.busy = false;
            s.last_outcome = Some((seq, match result {
                Ok(()) => Outcome::Ok,
                Err(e) => Outcome::Err(e),
            }));
        });
        match failed {
            Some(e @ (DevError::Disconnected | DevError::Bluetooth(_))) => self.drop_connection(e),
            _ => {
                tokio::time::sleep(Duration::from_millis(450)).await;
                self.poll_once().await;
            }
        }
    }
}
