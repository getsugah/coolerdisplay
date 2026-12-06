//! Low-level access to the Thermalright "Digital" LED display (USB HID 0416:8001).
//!
//! Protocol (see trcc-linux doc/PROTOCOL_USBLED.md):
//! - 64-byte HID reports, no report ID.
//! - Handshake: `DA DB DC DD` + 8×00 + `01` (cmd init). Reply byte 4 = SUB, byte 5 = PM
//!   (product model). The firmware answers only ONCE per power cycle.
//! - Frame: 20-byte header (`DA DB DC DD`, 8×00, cmd `02`, 3×00, payload len u16 LE, 2×00)
//!   followed by N×RGB, chunked into 64-byte reports.

pub mod config;
pub mod model;
pub mod render;
pub mod seg;
pub mod sensors;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

pub const VID: u16 = 0x0416;
pub const PID: u16 = 0x8001;
pub const REPORT: usize = 64;
const MAGIC: [u8; 4] = [0xDA, 0xDB, 0xDC, 0xDD];
const O_NONBLOCK: i32 = 0o4000;

/// Locate the hidraw node of the display by scanning sysfs.
pub fn find_hidraw() -> Option<PathBuf> {
    let want = format!("HID_ID=0003:{:08X}:{:08X}", VID, PID);
    let mut found: Vec<PathBuf> = fs::read_dir("/sys/class/hidraw")
        .ok()?
        .flatten()
        .filter(|e| {
            fs::read_to_string(e.path().join("device/uevent"))
                .map(|u| u.lines().any(|l| l.eq_ignore_ascii_case(&want)))
                .unwrap_or(false)
        })
        .map(|e| PathBuf::from("/dev").join(e.file_name()))
        .collect();
    found.sort();
    found.into_iter().next()
}

pub struct Device {
    file: File,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Handshake {
    pub raw: Vec<u8>,
}

impl Handshake {
    pub fn sub(&self) -> Option<u8> {
        self.raw.get(4).copied()
    }
    pub fn pm(&self) -> Option<u8> {
        self.raw.get(5).copied()
    }
    pub fn hex(&self) -> String {
        self.raw.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
    }
}

/// Build the full LED-data packet (header + RGB payload), before 64-byte chunking.
pub fn build_frame(rgb: &[[u8; 3]], scale: f32) -> Vec<u8> {
    let payload: Vec<u8> = rgb
        .iter()
        .flat_map(|c| c.map(|v| (v as f32 * scale).round().clamp(0.0, 255.0) as u8))
        .collect();
    let len = payload.len() as u16;
    let mut pkt = Vec::with_capacity(20 + payload.len());
    pkt.extend_from_slice(&MAGIC);
    pkt.extend_from_slice(&[0; 8]);
    pkt.push(0x02);
    pkt.extend_from_slice(&[0; 3]);
    pkt.extend_from_slice(&len.to_le_bytes());
    pkt.extend_from_slice(&[0; 2]);
    pkt.extend_from_slice(&payload);
    pkt
}

impl Device {
    pub fn open() -> io::Result<Self> {
        let path = find_hidraw().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "afficheur 0416:8001 introuvable (branché ?)")
        })?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(O_NONBLOCK)
            .open(&path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        Ok(Self { file, path })
    }

    /// Write one 64-byte report. hidraw expects a leading report-ID byte (0 = none),
    /// which the kernel strips before sending.
    fn write_report(&mut self, chunk: &[u8]) -> io::Result<()> {
        let mut buf = [0u8; REPORT + 1];
        buf[1..1 + chunk.len()].copy_from_slice(chunk);
        self.file.write_all(&buf)
    }

    /// Drain any pending input reports.
    fn drain(&mut self) {
        let mut buf = [0u8; REPORT];
        while matches!(self.file.read(&mut buf), Ok(n) if n > 0) {}
    }

    /// Send the init packet and wait for the reply (only answered once per power cycle).
    pub fn handshake(&mut self, timeout: Duration) -> io::Result<Option<Handshake>> {
        self.drain();
        let mut pkt = [0u8; REPORT];
        pkt[..4].copy_from_slice(&MAGIC);
        pkt[12] = 0x01;
        sleep(Duration::from_millis(50));
        self.write_report(&pkt)?;
        sleep(Duration::from_millis(200));
        let start = Instant::now();
        let mut buf = [0u8; REPORT];
        while start.elapsed() < timeout {
            match self.file.read(&mut buf) {
                Ok(n) if n > 0 => return Ok(Some(Handshake { raw: buf[..n].to_vec() })),
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            sleep(Duration::from_millis(10));
        }
        Ok(None)
    }

    /// Send a full frame: one RGB triplet per LED, already in wire order.
    /// `scale` mimics the Windows app (0.4 = PWM normalisation, ×brightness).
    pub fn send_frame(&mut self, rgb: &[[u8; 3]], scale: f32) -> io::Result<()> {
        for chunk in build_frame(rgb, scale).chunks(REPORT) {
            self.write_report(chunk)?;
        }
        Ok(())
    }
}

/// Where cdctl keeps its state (handshake capture, LED map…).
pub fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("coolerdisplay")
}

/// Handshake result, cached because the firmware answers only once per power cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Identity {
    pub pm: u8,
    pub sub: u8,
}

impl Identity {
    pub fn from_handshake(h: &Handshake) -> Option<Self> {
        Some(Self { pm: h.pm()?, sub: h.sub()? })
    }

    pub fn model(&self) -> Option<model::Model> {
        model::Model::from_pm(self.pm)
    }

    pub fn load(path: &std::path::Path) -> Option<Self> {
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    pub fn save(&self, path: &std::path::Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)
    }
}

/// Service state directory (systemd StateDirectory).
pub const SYSTEM_STATE_DIR: &str = "/var/lib/coolerdisplay";

pub fn parse_color(s: &str) -> Option<[u8; 3]> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_parsing() {
        assert_eq!(parse_color("#ff8000"), Some([255, 128, 0]));
        assert_eq!(parse_color("zz"), None);
    }

    #[test]
    fn frame_header_and_length() {
        let f = build_frame(&vec![[255, 255, 255]; 93], 0.4);
        assert_eq!(f.len(), 20 + 93 * 3);
        assert_eq!(&f[..4], &MAGIC);
        assert_eq!(f[12], 0x02);
        assert_eq!(u16::from_le_bytes([f[16], f[17]]), 279);
        assert_eq!(f[20], 102); // 255 × 0.4
        assert_eq!(f.chunks(REPORT).count(), 5);
    }
}
