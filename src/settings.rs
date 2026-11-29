use anyhow::{Context, Result};
use directories::ProjectDirs;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub device_name: String,
    pub scale_mode: ScaleModeSetting,
    pub volume: f32,
    pub always_on_top: bool,
    #[serde(with = "seed_hex")]
    pub seed: [u8; 32],
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ScaleModeSetting {
    #[default]
    Fit,
    Fill,
    Stretch,
}

impl Default for Settings {
    fn default() -> Self {
        let mut seed = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut seed);
        Self {
            device_name: "Lumina".into(),
            scale_mode: ScaleModeSetting::Fit,
            volume: 1.0,
            always_on_top: false,
            seed,
        }
    }
}

impl Settings {
    pub fn load() -> Result<(Self, PathBuf)> {
        let path = settings_path()?;
        if path.exists() {
            let raw = fs::read_to_string(&path)
                .with_context(|| format!("read settings {}", path.display()))?;
            let settings: Settings = serde_json::from_str(&raw)
                .with_context(|| format!("parse settings {}", path.display()))?;
            Ok((settings, path))
        } else {
            let settings = Settings::default();
            settings.save(&path)?;
            Ok((settings, path))
        }
    }

    pub fn save(&self, path: &PathBuf) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string_pretty(self)?;
        fs::write(path, raw)?;
        Ok(())
    }
}

fn settings_path() -> Result<PathBuf> {
    let dirs = ProjectDirs::from("app", "Lumina", "Lumina")
        .context("resolve app data directory")?;
    Ok(dirs.config_dir().join("settings.json"))
}

mod seed_hex {
    use super::hex;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(seed: &[u8; 32], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&hex::encode(seed))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 32], D::Error> {
        let s = String::deserialize(deserializer)?;
        let bytes = hex::decode(&s).map_err(serde::de::Error::custom)?;
        if bytes.len() != 32 {
            return Err(serde::de::Error::custom("seed must be 32 bytes"));
        }
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        Ok(out)
    }
}

// Tiny hex helpers so we don't pull a crate just for this.
mod hex {
    pub fn encode(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0xf) as usize] as char);
        }
        out
    }

    pub fn decode(s: &str) -> Result<Vec<u8>, String> {
        if !s.len().is_multiple_of(2) {
            return Err("odd hex length".into());
        }
        let mut out = Vec::with_capacity(s.len() / 2);
        let bytes = s.as_bytes();
        for chunk in bytes.chunks(2) {
            let hi = from_hex(chunk[0])?;
            let lo = from_hex(chunk[1])?;
            out.push((hi << 4) | lo);
        }
        Ok(out)
    }

    fn from_hex(c: u8) -> Result<u8, String> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err(format!("invalid hex digit {}", c as char)),
        }
    }
}
