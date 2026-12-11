//! Persistent settings in `~/.config/bs3pro/config.json`.

use crate::i18n::Lang;
use crate::protocol::{LightMode, LightSpeed, Rgb};
use crate::thermal::{default_curve, validate_curve, CurvePoint, TempSource};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightSettings {
    pub mode: LightMode,
    pub speed: LightSpeed,
    pub brightness: u8,
    pub colors: [Rgb; 6],
}

impl Default for LightSettings {
    fn default() -> Self {
        Self {
            mode: LightMode::StaticSingle,
            speed: LightSpeed::Medium,
            brightness: 70,
            colors: [
                [0x68, 0xd3, 0x91],
                [0x4f, 0x8c, 0xff],
                [0xff, 0x6f, 0x91],
                [0xff, 0xd1, 0x66],
                [0x9b, 0x5d, 0xe5],
                [0x00, 0xc2, 0xff],
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSettings {
    pub enabled: bool,
    pub curve: Vec<CurvePoint>,
    pub source: TempSource,
}

impl Default for AutoSettings {
    fn default() -> Self {
        Self { enabled: false, curve: default_curve(), source: TempSource::Cpu }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// `None` → autodetect from the system locale.
    pub language: Option<Lang>,
    /// Bluetooth address, or "auto" to find a device named "FlyDigi BS3PRO".
    pub address: String,
    pub auto: AutoSettings,
    pub light: LightSettings,
    /// Seconds between status polls.
    pub poll_interval: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: None,
            address: "auto".into(),
            auto: AutoSettings::default(),
            light: LightSettings::default(),
            poll_interval: 2,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        if let Ok(p) = std::env::var("BS3PRO_CONFIG") {
            return PathBuf::from(p);
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("bs3pro")
            .join("config.json")
    }

    pub fn load() -> Self {
        let mut cfg: Config = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if validate_curve(&cfg.auto.curve).is_err() {
            cfg.auto.curve = default_curve();
        }
        cfg.poll_interval = cfg.poll_interval.clamp(1, 30);
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)? + "\n")?;
        std::fs::rename(tmp, path)
    }

    pub fn lang(&self) -> Lang {
        self.language.unwrap_or_else(Lang::from_env)
    }
}
