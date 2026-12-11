mod config;
mod device;
mod gui;
mod i18n;
mod protocol;
mod thermal;
mod worker;

use clap::{Parser, Subcommand, ValueEnum};
use config::Config;
use device::Bs3;
use i18n::{Lang, Tr};
use protocol::{Gear, LightMode, LightSpeed};
use std::process::ExitCode;

/// FlyDigi BS3 Pro cooler control (Bluetooth LE). Run without a command to open the GUI.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Bluetooth address of the cooler, or "auto" (default: from config)
    #[arg(long, global = true)]
    address: Option<String>,
    /// Interface language (default: from config / system locale)
    #[arg(long, global = true, value_enum)]
    lang: Option<Lang>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Open the graphical interface (default)
    Gui,
    /// Show fan status
    Status,
    /// Select a fixed fan gear
    Gear {
        #[arg(value_enum)]
        gear: Gear,
    },
    /// Set a realtime target speed, 1000..4000 RPM
    Rpm {
        #[arg(value_parser = clap::value_parser!(u16).range(1000..=4000))]
        rpm: u16,
    },
    /// Turn RGB lighting on or off
    Rgb {
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Apply a lighting effect
    Light {
        #[arg(value_enum)]
        mode: LightMode,
        /// Color as #RRGGBB; repeat for several colors
        #[arg(short, long = "color")]
        colors: Vec<String>,
        #[arg(short, long, value_enum, default_value = "medium")]
        speed: LightSpeed,
        #[arg(short, long, default_value_t = 70, value_parser = clap::value_parser!(u8).range(0..=100))]
        brightness: u8,
    },
    /// Show detected temperature sensors
    Temps,
    /// Run the automatic fan curve from the config without a GUI
    Auto,
}

#[derive(Clone, Copy, ValueEnum)]
enum OnOff {
    On,
    Off,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut cfg = Config::load();
    if let Some(l) = cli.lang {
        cfg.language = Some(l);
    }
    if let Some(a) = &cli.address {
        cfg.address = a.clone();
    }
    let tr = cfg.lang().tr();

    match cli.cmd {
        None | Some(Cmd::Gui) => match gui::run(cfg) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("bs3pro: {e}");
                ExitCode::FAILURE
            }
        },
        Some(Cmd::Temps) => {
            let t = thermal::read_temperatures();
            for (label, r) in [(tr.cpu, &t.cpu), (tr.gpu, &t.gpu)] {
                match r {
                    Some(r) => println!("{label:<12} {:>5.1} °C  ({})", r.celsius, r.sensor),
                    None => println!("{label:<12} {}", tr.no_sensor),
                }
            }
            ExitCode::SUCCESS
        }
        Some(Cmd::Auto) => run_auto(cfg, tr),
        Some(cmd) => {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            match rt.block_on(run_device(cmd, &cfg, tr)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("bs3pro: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

fn print_status(tr: &Tr, st: &protocol::Status, address: &str) {
    println!("{:<20} {address}", format!("{}:", tr.device));
    println!("{:<20} {}", format!("{}:", tr.mode), tr.work_mode(st.mode));
    println!("{:<20} {} ({}: {})", format!("{}:", tr.gear), tr.gear(st.selected), tr.max_gear, tr.gear(st.maximum));
    println!("{:<20} {} {}", format!("{}:", tr.current_rpm), st.current_rpm, tr.rpm);
    println!("{:<20} {} {}", format!("{}:", tr.target_rpm), st.target_rpm, tr.rpm);
    println!("{:<20} {}", "raw:", protocol::hex(&st.raw));
}

async fn run_device(cmd: Cmd, cfg: &Config, tr: &'static Tr) -> Result<(), String> {
    let err = |e: device::DevError| e.message(tr);
    let mut dev = Bs3::connect(Some(&cfg.address)).await.map_err(err)?;
    let addr = dev.address.to_string();
    let mut fan_changed = false;
    match cmd {
        Cmd::Status => {}
        Cmd::Gear { gear } => {
            dev.set_gear(gear).await.map_err(err)?;
            fan_changed = true;
        }
        Cmd::Rpm { rpm } => {
            dev.set_rpm(rpm).await.map_err(err)?;
            fan_changed = true;
        }
        Cmd::Rgb { state } => {
            dev.rgb_power(matches!(state, OnOff::On)).await.map_err(err)?;
            println!("{}", tr.done);
            return Ok(());
        }
        Cmd::Light { mode, colors, speed, brightness } => {
            let mut parsed = Vec::new();
            for c in &colors {
                parsed.push(protocol::parse_hex_color(c).ok_or_else(|| format!("#RRGGBB: {c}"))?);
            }
            if parsed.is_empty() {
                parsed = cfg.light.colors.to_vec();
            }
            dev.set_light(mode, &parsed, speed, brightness).await.map_err(err)?;
            println!("{}: {}", tr.done, tr.light_mode(mode));
            return Ok(());
        }
        Cmd::Gui | Cmd::Temps | Cmd::Auto => unreachable!(),
    }
    if fan_changed {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        // A manual change turns the saved auto curve off, like the GUI does.
        if cfg.auto.enabled {
            let mut c = Config::load();
            c.auto.enabled = false;
            let _ = c.save();
        }
    }
    let st = dev.status().await.map_err(err)?;
    print_status(tr, &st, &addr);
    Ok(())
}

fn run_auto(mut cfg: Config, tr: &'static Tr) -> ExitCode {
    cfg.auto.enabled = true;
    if let Err(e) = thermal::validate_curve(&cfg.auto.curve) {
        eprintln!("bs3pro: {}", tr.curve_error(e));
        return ExitCode::FAILURE;
    }
    println!("{} — {} ({})", tr.auto_curve, tr.temp_source(cfg.auto.source), Config::path().display());
    let h = worker::spawn(cfg.address.clone(), cfg.auto.clone(), cfg.poll_interval, || {});
    let mut last_line = String::new();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let s = h.snapshot();
        let conn = match &s.conn {
            worker::Conn::Connected(a) => format!("{} {a}", tr.conn_connected),
            worker::Conn::Searching => tr.conn_searching.to_string(),
            worker::Conn::Failed(e) => e.message(tr),
        };
        let temp = s.temps.pick(s.auto.source).map(|r| format!("{:.1} °C", r.celsius)).unwrap_or("—".into());
        let line = format!(
            "{conn} | {}: {temp} | {}: {} | {}: {}",
            tr.temperature,
            tr.last_applied,
            s.last_applied_rpm.map(|r| r.to_string()).unwrap_or("—".into()),
            tr.current_rpm,
            s.status.as_ref().map(|st| st.current_rpm.to_string()).unwrap_or("—".into()),
        );
        // Print only when the connection or the applied speed changes.
        let key = format!("{conn}|{:?}", s.last_applied_rpm);
        if key != last_line {
            println!("{line}");
            last_line = key;
        }
    }
}
