use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Earbuds,
    Headset,
    Gamepad,
    Microphone,
    Stylus,
    Generic,
}

impl DeviceKind {
    pub fn category_es(self) -> &'static str {
        match self {
            DeviceKind::Mouse => "Ratón",
            DeviceKind::Keyboard => "Teclado",
            DeviceKind::Earbuds => "Audífonos",
            DeviceKind::Headset => "Diadema",
            DeviceKind::Gamepad => "Mando",
            DeviceKind::Microphone => "Micrófono",
            DeviceKind::Stylus => "Stylus",
            DeviceKind::Generic => "Dispositivo",
        }
    }

    /// Fallback typical active battery life in hours when history delta isn't available yet.
    pub fn fallback_full_life_hours(self) -> f32 {
        match self {
            DeviceKind::Mouse => 50.0,
            DeviceKind::Keyboard => 48.0,
            DeviceKind::Earbuds => 6.5,
            DeviceKind::Headset => 35.0,
            DeviceKind::Gamepad => 18.0,
            DeviceKind::Microphone => 16.0,
            DeviceKind::Stylus => 40.0,
            DeviceKind::Generic => 24.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportKind {
    Wireless24G,
    WiredUsb,
    Bluetooth,
    BluetoothLE,
    XboxWireless,
}

impl TransportKind {
    pub fn label_es(self) -> &'static str {
        match self {
            TransportKind::Wireless24G => "2.4 GHz",
            TransportKind::WiredUsb => "USB",
            TransportKind::Bluetooth => "Bluetooth",
            TransportKind::BluetoothLE => "Bluetooth LE",
            TransportKind::XboxWireless => "Inalámbrico",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerState {
    Active,
    Charging,
    Sleeping,
    Disconnected,
}

impl PowerState {
    pub fn label_es(self) -> &'static str {
        match self {
            PowerState::Active => "Activo",
            PowerState::Charging => "Cargando",
            PowerState::Sleeping => "En reposo",
            PowerState::Disconnected => "Desconectado",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WirelessDevice {
    /// Stable hardware fingerprint: e.g. "usb:3554:f58a:..." or "bt:54845095965f"
    pub id: String,
    pub detected_name: String,
    pub alias: Option<String>,
    pub kind: DeviceKind,
    pub custom_kind: Option<DeviceKind>,
    pub transport: TransportKind,
    pub battery_pct: Option<u8>,
    pub state: PowerState,
    pub last_seen_unix: u64,
    pub show_in_dock: bool,
    /// Historical samples (unix_secs, battery_pct) for sparkline and EMA rate estimation
    pub samples: Vec<(u64, u8)>,
    pub discharge_rate_pct_per_hr: Option<f32>,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
}

impl WirelessDevice {
    pub fn display_name(&self) -> &str {
        self.alias
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.detected_name)
    }

    pub fn effective_kind(&self) -> DeviceKind {
        self.custom_kind.unwrap_or(self.kind)
    }

    /// Clean minimalist subtitle per v5.1 spec (e.g. "Ratón · 2.4 GHz", "Mando · Inalámbrico").
    pub fn subtitle_es(&self) -> String {
        format!(
            "{} · {}",
            self.effective_kind().category_es(),
            self.transport.label_es()
        )
    }

    pub fn state_label_es(&self) -> &'static str {
        if self.battery_pct.is_none() && self.state != PowerState::Disconnected {
            "Sin reporte"
        } else {
            self.state.label_es()
        }
    }

    pub fn is_connected_or_sleeping(&self) -> bool {
        self.state != PowerState::Disconnected
    }

    /// Records a valid battery sample and updates the EMA discharge rate.
    pub fn record_sample(&mut self, ts_unix: u64, pct: u8) {
        let clamped = pct.min(100);
        if let Some((last_ts, last_pct)) = self.samples.last().copied() {
            if last_pct == clamped && ts_unix.saturating_sub(last_ts) < 600 {
                return;
            }
            if ts_unix > last_ts && self.state == PowerState::Active && clamped < last_pct {
                let dt_hr = (ts_unix - last_ts) as f32 / 3600.0;
                if dt_hr >= (5.0 / 60.0) && dt_hr <= 24.0 {
                    let instant_rate = (last_pct - clamped) as f32 / dt_hr;
                    if (0.1..=60.0).contains(&instant_rate) {
                        self.discharge_rate_pct_per_hr = Some(match self.discharge_rate_pct_per_hr {
                            Some(prev) => prev * 0.65 + instant_rate * 0.35,
                            None => instant_rate,
                        });
                    }
                }
            }
        }
        self.samples.push((ts_unix, clamped));
        if self.samples.len() > 24 {
            let drain = self.samples.len() - 24;
            self.samples.drain(0..drain);
        }
    }

    /// Concise Spanish time-remaining estimate shown in the expanded accordion drawer.
    pub fn estimated_time_es(&self, now_unix: u64) -> String {
        match self.state {
            PowerState::Disconnected => {
                if self.last_seen_unix == 0 || now_unix <= self.last_seen_unix {
                    return "Sin conexión".to_string();
                }
                let elapsed = now_unix - self.last_seen_unix;
                if elapsed < 120 {
                    "Desconectado recién".to_string()
                } else if elapsed < 3600 {
                    format!("Última vez hace {}m", elapsed / 60)
                } else if elapsed < 86_400 {
                    format!("Última vez hace {}h", elapsed / 3600)
                } else {
                    format!("Última vez hace {}d", elapsed / 86_400)
                }
            }
            PowerState::Charging => match self.battery_pct {
                Some(100) => "Carga completa".to_string(),
                Some(pct) => {
                    let mins = ((100 - pct) as f32 / 1.2).ceil().max(1.0) as u32;
                    if mins >= 60 {
                        format!("Carga en ~{}h {}m", mins / 60, mins % 60)
                    } else {
                        format!("Carga en ~{}m", mins)
                    }
                }
                None => "Cargando".to_string(),
            },
            PowerState::Active | PowerState::Sleeping => match self.battery_pct {
                None => "No reporta batería al sistema".to_string(),
                Some(0) => "Batería agotada".to_string(),
                Some(pct) => {
                    let rate_per_hr = self
                        .discharge_rate_pct_per_hr
                        .filter(|r| *r >= 0.25 && *r <= 50.0)
                        .unwrap_or_else(|| 100.0 / self.effective_kind().fallback_full_life_hours());
                    let hours = pct as f32 / rate_per_hr;
                    let total_mins = (hours * 60.0).round().max(1.0) as u32;
                    let h = total_mins / 60;
                    let m = total_mins % 60;
                    if h >= 10 {
                        format!("~{}h restantes", h)
                    } else if h >= 1 {
                        if m >= 5 {
                            format!("~{}h {}m restantes", h, m)
                        } else {
                            format!("~{}h restantes", h)
                        }
                    } else {
                        format!("~{}m restantes", total_mins)
                    }
                }
            },
        }
    }

    /// Returns sparkline points normalized to `0..=100`. Falls back to flat current pct line.
    pub fn sparkline_values(&self) -> Vec<u8> {
        if self.samples.len() >= 2 {
            let start = self.samples.len().saturating_sub(12);
            self.samples[start..].iter().map(|(_, p)| *p).collect()
        } else if let Some(pct) = self.battery_pct {
            vec![pct, pct]
        } else {
            vec![0, 0]
        }
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_matches_v5_minimal_spec() {
        let dev = WirelessDevice {
            id: "usb:3554:f58a".into(),
            detected_name: "VXE NordicMouse 1K".into(),
            alias: None,
            kind: DeviceKind::Mouse,
            custom_kind: None,
            transport: TransportKind::Wireless24G,
            battery_pct: Some(88),
            state: PowerState::Active,
            last_seen_unix: 100,
            show_in_dock: true,
            samples: vec![],
            discharge_rate_pct_per_hr: None,
            vid: Some(0x3554),
            pid: Some(0xF58A),
        };
        assert_eq!(dev.subtitle_es(), "Ratón · 2.4 GHz");
        assert_eq!(dev.state_label_es(), "Activo");
    }

    #[test]
    fn ema_discharge_rate_and_estimate() {
        let mut dev = WirelessDevice {
            id: "usb:3537:109c".into(),
            detected_name: "GameSir G7 Pro".into(),
            alias: None,
            kind: DeviceKind::Gamepad,
            custom_kind: None,
            transport: TransportKind::XboxWireless,
            battery_pct: Some(50),
            state: PowerState::Active,
            last_seen_unix: 0,
            show_in_dock: true,
            samples: vec![],
            discharge_rate_pct_per_hr: None,
            vid: Some(0x3537),
            pid: Some(0x109C),
        };
        dev.record_sample(10_000, 60);
        dev.record_sample(13_600, 50); // 10%/hr
        dev.battery_pct = Some(50);
        assert!(dev.discharge_rate_pct_per_hr.is_some());
        assert_eq!(dev.estimated_time_es(13_600), "~5h restantes");
    }

    #[test]
    fn charging_and_disconnected_estimates() {
        let mut dev = WirelessDevice {
            id: "bt:54845095965f".into(),
            detected_name: "Redmi Buds 6 Play".into(),
            alias: None,
            kind: DeviceKind::Earbuds,
            custom_kind: None,
            transport: TransportKind::Bluetooth,
            battery_pct: Some(75),
            state: PowerState::Charging,
            last_seen_unix: 1000,
            show_in_dock: true,
            samples: vec![],
            discharge_rate_pct_per_hr: None,
            vid: None,
            pid: None,
        };
        assert!(dev.estimated_time_es(1000).starts_with("Carga en ~"));
        dev.state = PowerState::Disconnected;
        assert_eq!(dev.estimated_time_es(1000 + 7200), "Última vez hace 2h");
    }

    #[test]
    fn no_battery_report_labels_when_connected() {
        let dev = WirelessDevice {
            id: "usb:0c45:fdfd".into(),
            detected_name: "Teclado inalámbrico".into(),
            alias: None,
            kind: DeviceKind::Keyboard,
            custom_kind: None,
            transport: TransportKind::Wireless24G,
            battery_pct: None,
            state: PowerState::Active,
            last_seen_unix: 100,
            show_in_dock: true,
            samples: vec![],
            discharge_rate_pct_per_hr: None,
            vid: Some(0x0C45),
            pid: Some(0xFDFD),
        };
        assert_eq!(dev.state_label_es(), "Sin reporte");
        assert_eq!(dev.estimated_time_es(100), "No reporta batería al sistema");
    }
}
