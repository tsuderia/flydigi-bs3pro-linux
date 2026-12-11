//! Wire protocol of the FlyDigi BS3 Pro (pure functions, no I/O).
//!
//! Frame layout: `5A A5 <command> <2 + payload len> <payload…> <8-bit sum>`
//! where the checksum is the sum of command, length and payload bytes.

use serde::{Deserialize, Serialize};

pub const CMD_GEAR: u8 = 0x08;
pub const CMD_RPM: u8 = 0x21;
pub const CMD_REALTIME: u8 = 0x23;
pub const CMD_QUERY: u8 = 0x25;
pub const CMD_LIGHT_POWER: u8 = 0x46;
pub const STATUS_REPLY: u8 = 0xEF;

pub const RPM_MIN: u16 = 1000;
pub const RPM_MAX: u16 = 4000;

pub fn build_frame(command: u8, payload: &[u8]) -> Vec<u8> {
    let length = (2 + payload.len()) as u8;
    let checksum = payload
        .iter()
        .fold(command.wrapping_add(length), |acc, b| acc.wrapping_add(*b));
    let mut out = Vec::with_capacity(5 + payload.len());
    out.extend_from_slice(&[0x5A, 0xA5, command, length]);
    out.extend_from_slice(payload);
    out.push(checksum);
    out
}

pub fn verify_frame(data: &[u8]) -> bool {
    if data.len() < 5 || data[0] != 0x5A || data[1] != 0xA5 || data[3] < 2 {
        return false;
    }
    let frame_len = 2 + data[3] as usize + 1;
    if data.len() < frame_len {
        return false;
    }
    let sum = data[2..frame_len - 1]
        .iter()
        .fold(0u8, |acc, b| acc.wrapping_add(*b));
    sum == data[frame_len - 1]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Gear {
    Quiet,
    Standard,
    Performance,
    Extreme,
}

impl Gear {
    pub const ALL: [Gear; 4] = [Gear::Quiet, Gear::Standard, Gear::Performance, Gear::Extreme];

    pub fn code(self) -> u8 {
        match self {
            Gear::Quiet => 0x01,
            Gear::Standard => 0x02,
            Gear::Performance => 0x03,
            Gear::Extreme => 0x04,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkMode {
    /// Realtime RPM target (set by 0x21).
    Realtime,
    /// One of the fixed gears.
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub current_rpm: u16,
    pub target_rpm: u16,
    /// Maximum gear allowed by the hardware switch; `None` if unknown code.
    pub maximum: Option<Gear>,
    pub selected: Option<Gear>,
    pub mode: WorkMode,
    pub raw: Vec<u8>,
}

pub fn decode_status(data: &[u8]) -> Option<Status> {
    if !verify_frame(data) || data[2] != STATUS_REPLY || data.len() < 11 {
        return None;
    }
    let gear = data[4];
    let maximum = match gear >> 4 {
        0x2 => Some(Gear::Standard),
        0x4 => Some(Gear::Performance),
        0x6 => Some(Gear::Extreme),
        _ => None,
    };
    let selected = match gear & 0x0F {
        0x8 => Some(Gear::Quiet),
        0xA => Some(Gear::Standard),
        0xC => Some(Gear::Performance),
        0xE => Some(Gear::Extreme),
        _ => None,
    };
    let mode = if data[5] & 1 != 0 { WorkMode::Realtime } else { WorkMode::Fixed };
    let frame_len = 2 + data[3] as usize + 1;
    Some(Status {
        current_rpm: u16::from_le_bytes([data[7], data[8]]),
        target_rpm: u16::from_le_bytes([data[9], data[10]]),
        maximum,
        selected,
        mode,
        raw: data[..frame_len].to_vec(),
    })
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

// ───────────────────────────── lighting ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum LightMode {
    Off,
    SmartTemp,
    StaticSingle,
    StaticMulti,
    Rotation,
    Flowing,
    Breathing,
}

impl LightMode {
    pub const ALL: [LightMode; 7] = [
        LightMode::StaticSingle,
        LightMode::StaticMulti,
        LightMode::Rotation,
        LightMode::Flowing,
        LightMode::Breathing,
        LightMode::SmartTemp,
        LightMode::Off,
    ];

    /// How many of the user colors the mode uses.
    pub fn colors_used(self) -> usize {
        match self {
            LightMode::StaticSingle => 1,
            LightMode::StaticMulti => 3,
            LightMode::Rotation => 6,
            LightMode::Breathing => 5,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum LightSpeed {
    Fast,
    Medium,
    Slow,
}

impl LightSpeed {
    pub fn code(self) -> u8 {
        match self {
            LightSpeed::Fast => 0x05,
            LightSpeed::Medium => 0x0A,
            LightSpeed::Slow => 0x0F,
        }
    }
}

pub type Rgb = [u8; 3];

/// One step of a light upload: a command, its payload and the pause after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightStep {
    pub command: u8,
    pub payload: Vec<u8>,
    pub delay_ms: u64,
}

fn step(command: u8, payload: &[u8], delay_ms: u64) -> LightStep {
    LightStep { command, payload: payload.to_vec(), delay_ms }
}

fn header(mode: u8, speed: u8, brightness: u8, color: Rgb) -> [u8; 10] {
    [0x00, 0x02, 0x00, mode, speed, brightness, color[0], color[1], color[2], 0x00]
}

fn scale(color: Rgb, factor: f32) -> Rgb {
    color.map(|c| (c as f32 * factor) as u8)
}

/// Builds the full command sequence that applies a light effect.
pub fn light_sequence(
    mode: LightMode,
    colors: &[Rgb],
    speed: LightSpeed,
    brightness: u8,
) -> Vec<LightStep> {
    let brightness = brightness.min(100);
    let default_colors = [[104, 211, 145]];
    let colors: &[Rgb] = if colors.is_empty() { &default_colors } else { colors };
    let factor = brightness as f32 / 100.0;
    let speed_byte = speed.code();

    match mode {
        LightMode::Off => return vec![step(0x46, &[0x00], 0)],
        LightMode::SmartTemp => {
            return vec![
                step(0x46, &[0x01], 5),
                step(0x46, &[0x01], 5),
                step(0x45, &[], 5),
                step(0x45, &[0x01], 5),
                step(0x44, &[0x01], 5),
                step(0x43, &[0x01], 0),
            ];
        }
        _ => {}
    }

    let mut frames = [[0u8; 10]; 30];
    let mut f0;

    match mode {
        LightMode::StaticSingle => {
            let color = colors[0];
            f0 = header(0x00, 0x0A, brightness, color);
            let scaled = scale(color, factor);
            for index in [2, 5, 8, 11, 14] {
                frames[index][6..9].copy_from_slice(&scaled);
            }
        }
        LightMode::StaticMulti => {
            let fallback: [Rgb; 3] = [[255, 0, 0], [0, 255, 0], [0, 128, 255]];
            let palette: Vec<Rgb> = colors.iter().chain(fallback.iter()).copied().take(3).collect();
            f0 = header(0x00, 0x0A, brightness, palette[0]);
            for (offset, index) in [2, 5, 8, 11, 14].into_iter().enumerate() {
                let color = palette[(offset + 1) % 3];
                frames[index][6..9].copy_from_slice(&scale(color, factor));
            }
        }
        LightMode::Rotation => {
            let palette = &colors[..colors.len().min(6)];
            f0 = header(0x05, speed_byte, brightness, [0, 0, 0]);
            let mut stream = [0u8; 304];
            for chunk in 0..6 {
                for position in 0..6 {
                    let color_index = (position + chunk) % 6;
                    if let Some(color) = palette.get(color_index) {
                        let start = chunk * 30 + position * 3;
                        stream[start..start + 3].copy_from_slice(&scale(*color, factor));
                    }
                }
            }
            fill_from_stream(&mut f0, &mut frames, &stream);
        }
        LightMode::Flowing => {
            f0 = header(0x05, speed_byte, brightness, [0, 255, 0]);
            const BASE: [[u8; 10]; 9] = [
                [0x7f, 0x7f, 0x00, 0xff, 0x00, 0x7f, 0x7f, 0x00, 0xff, 0x00],
                [0x00, 0x7f, 0x00, 0x7f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7f, 0x7f, 0x00],
                [0x00, 0x00, 0x00, 0xff, 0x00, 0x7f, 0x7f, 0x00, 0xff, 0x00],
                [0x7f, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0x7f],
                [0x7f, 0x00, 0xff, 0x00, 0x00, 0x7f, 0x00, 0x7f, 0x00, 0x00],
                [0xff, 0x00, 0x7f, 0x7f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00],
            ];
            for (index, frame) in frames.iter_mut().enumerate() {
                let source = BASE[index % BASE.len()];
                for i in 0..9 {
                    frame[i] = (source[i] as f32 * factor) as u8;
                }
                frame[9] = source[9];
            }
        }
        LightMode::Breathing => {
            let palette = &colors[..colors.len().min(5)];
            f0 = header((palette.len() * 2 - 1) as u8, speed_byte, brightness, [0, 0, 0]);
            let mut pattern = [0u8; 30];
            for (index, color) in palette.iter().enumerate() {
                let start = index * 6;
                pattern[start..start + 3].copy_from_slice(&scale(*color, factor));
            }
            let mut stream = [0u8; 304];
            for (index, value) in stream.iter_mut().enumerate() {
                *value = pattern[index % 30];
            }
            fill_from_stream(&mut f0, &mut frames, &stream);
        }
        LightMode::Off | LightMode::SmartTemp => unreachable!(),
    }

    let mut steps = vec![step(0x46, &[0x00], 100)];
    for (command, payload) in [
        (0x46, &[0x01][..]),
        (0x46, &[0x01][..]),
        (0x45, &[][..]),
        (0x45, &[0x01][..]),
        (0x41, &[][..]),
        (0x41, &[0x01][..]),
    ] {
        steps.push(step(command, payload, 5));
    }
    let mut first = vec![0x00];
    first.extend_from_slice(&f0);
    steps.push(step(0x47, &first, 0));
    for (index, frame) in frames.iter().enumerate() {
        let mut payload = vec![(index + 1) as u8];
        payload.extend_from_slice(frame);
        steps.push(step(0x47, &payload, 1));
    }
    steps.push(step(0x43, &[0x01], 0));
    steps
}

fn fill_from_stream(f0: &mut [u8; 10], frames: &mut [[u8; 10]; 30], stream: &[u8; 304]) {
    f0[6..10].copy_from_slice(&stream[..4]);
    for (index, value) in stream[4..].iter().enumerate() {
        frames[index / 10][index % 10] = *value;
    }
}

pub fn parse_hex_color(s: &str) -> Option<Rgb> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}

#[cfg(test)]
pub fn to_hex_color(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    #[test]
    fn builds_query_frame() {
        assert_eq!(build_frame(0x25, &[]), unhex("5a a5 25 02 27"));
    }

    #[test]
    fn decodes_status() {
        let raw = unhex("5a a5 ef 0d 6a 06 05 60 09 60 09 01 00 29 4c b9");
        assert!(verify_frame(&raw));
        let st = decode_status(&raw).unwrap();
        assert_eq!(st.current_rpm, 2400);
        assert_eq!(st.target_rpm, 2400);
        assert_eq!(st.selected, Some(Gear::Standard));
        assert_eq!(st.maximum, Some(Gear::Extreme));
        assert_eq!(st.mode, WorkMode::Fixed);
    }

    #[test]
    fn rejects_bad_checksum() {
        let raw = unhex("5a a5 ef 0d 6a 06 05 60 09 60 09 01 00 29 4c b8");
        assert!(decode_status(&raw).is_none());
    }

    #[test]
    fn light_sequences_have_expected_shape() {
        for mode in [
            LightMode::StaticSingle,
            LightMode::StaticMulti,
            LightMode::Rotation,
            LightMode::Flowing,
            LightMode::Breathing,
        ] {
            let steps = light_sequence(mode, &[[255, 0, 0], [0, 255, 0]], LightSpeed::Medium, 70);
            // 1 off + 6 handshakes + f0 + 30 frames + commit
            assert_eq!(steps.len(), 39, "{mode:?}");
            assert!(steps[7..38].iter().all(|s| s.command == 0x47 && s.payload.len() == 11));
            assert_eq!(steps[38].command, 0x43);
        }
        assert_eq!(light_sequence(LightMode::Off, &[], LightSpeed::Fast, 0).len(), 1);
    }

    #[test]
    fn static_single_scales_colors() {
        let steps = light_sequence(LightMode::StaticSingle, &[[200, 100, 50]], LightSpeed::Medium, 50);
        assert_eq!(&steps[7].payload[1..], &[0, 2, 0, 0, 0x0A, 50, 200, 100, 50, 0]);
        // frame index 2 → payload of step 7 + 1 + 2
        assert_eq!(&steps[10].payload[7..10], &[100, 50, 25]);
    }

    #[test]
    fn hex_colors_roundtrip() {
        assert_eq!(parse_hex_color("#68d391"), Some([0x68, 0xd3, 0x91]));
        assert_eq!(to_hex_color([0x68, 0xd3, 0x91]), "#68d391");
        assert_eq!(parse_hex_color("#zzzzzz"), None);
    }
}
