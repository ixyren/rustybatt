use crate::device::{DeviceKind, TransportKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceHistoryRecord {
    pub id: String,
    pub detected_name: String,
    pub kind: DeviceKind,
    pub transport: TransportKind,
    pub last_battery_pct: Option<u8>,
    pub last_seen_unix: u64,
    pub samples: Vec<(u64, u8)>,
    pub discharge_rate_pct_per_hr: Option<f32>,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
}

pub const HISTORY_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryStore {
    #[serde(default)]
    pub schema_version: u32,
    pub devices: BTreeMap<String, DeviceHistoryRecord>,
}

impl Default for HistoryStore {
    fn default() -> Self {
        Self {
            schema_version: HISTORY_SCHEMA_VERSION,
            devices: BTreeMap::new(),
        }
    }
}

impl HistoryStore {
    pub fn history_path() -> PathBuf {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("RustyBatt").join("history.json")
    }

    pub fn load() -> Self {
        let path = Self::history_path();
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let loaded: Self = serde_json::from_str(&text).unwrap_or_default();
        if loaded.schema_version < HISTORY_SCHEMA_VERSION {
            // Wipe stale v1 caches (which could hold old bogus 17% / fake XInput 100% entries)
            return Self::default();
        }
        loaded
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::history_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, body)?;
        let _ = fs::rename(&tmp, &path);
        Ok(())
    }

    pub fn remove(&mut self, id: &str) {
        self.devices.remove(id);
    }
}
