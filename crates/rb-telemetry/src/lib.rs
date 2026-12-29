pub mod asus_rog;
pub mod bluetooth;
pub mod compx_3554;
pub mod gamepad;
pub mod headsets;
pub mod hid_enum;
pub mod hid_power;
pub mod logitech;
pub mod razer;
pub mod sony;
pub mod sonix_0c45;
pub mod wake_monitor;

use rb_core::{
    config::AppConfig,
    device::{now_unix_secs, DeviceKind, PowerState, TransportKind, WirelessDevice},
    history::{DeviceHistoryRecord, HistoryStore},
    hw_db::HardwareDb,
};
use std::collections::{BTreeMap, HashMap};

pub struct TelemetryReading {
    pub id: String,
    pub detected_name: String,
    pub kind: DeviceKind,
    pub transport: TransportKind,
    pub battery_pct: Option<u8>,
    pub state: PowerState,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
}

pub struct TelemetryEngine;

impl Default for TelemetryEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetryEngine {
    pub fn new() -> Self {
        Self
    }

    /// Runs fast, non-blocking hardware I/O across all wireless backends.
    /// Safe to execute on a background worker thread (no UI or file I/O).
    pub fn collect_readings(&self, cached_pct: &HashMap<String, u8>) -> Vec<TelemetryReading> {
        let now_ms = wake_monitor::monotonic_ms();
        let mut hw_db = HardwareDb::new();

        // Pre-pass: gather PnP sibling hardware hints (e.g. GameSir 3537:109C -> 100A)
        let hid_devs = hid_enum::enumerate_hid_devices();
        let pnp_hints = gamepad::collect_pnp_gamepad_hints();
        for h in &pnp_hints {
            hw_db.add_sibling_hint(h);
        }

        let mut readings: Vec<TelemetryReading> = Vec::new();
        readings.extend(compx_3554::poll(&hid_devs, &hw_db, cached_pct, now_ms));
        readings.extend(sonix_0c45::poll(&hid_devs, &hw_db, cached_pct, now_ms));
        readings.extend(gamepad::poll(&hid_devs, &hw_db, cached_pct));
        readings.extend(sony::poll(&hid_devs, &hw_db, cached_pct));
        readings.extend(razer::poll(&hid_devs, &hw_db, cached_pct));
        readings.extend(asus_rog::poll(&hid_devs, &hw_db, cached_pct));
        readings.extend(headsets::poll(&hid_devs, &hw_db, cached_pct));
        readings.extend(bluetooth::poll(&hw_db, cached_pct));
        readings.extend(logitech::poll(&hid_devs, &hw_db, cached_pct));
        readings.extend(hid_power::poll(&hid_devs, &hw_db, cached_pct));
        readings
    }

    /// Merges raw telemetry readings with config and history (pure in-memory, < 0.5 ms).
    pub fn merge_readings(
        &self,
        readings: Vec<TelemetryReading>,
        config: &mut AppConfig,
        history: &mut HistoryStore,
    ) -> Vec<WirelessDevice> {
        let now = now_unix_secs();

        // Deduplicate by id (preferring richer Active/Charging reading or Some(battery_pct))
        let mut merged: BTreeMap<String, TelemetryReading> = BTreeMap::new();
        for r in readings {
            if let Some(existing) = merged.get_mut(&r.id) {
                if existing.battery_pct.is_none() && r.battery_pct.is_some() {
                    existing.battery_pct = r.battery_pct;
                }
                if existing.state == PowerState::Sleeping && r.state != PowerState::Sleeping {
                    existing.state = r.state;
                }
                if existing.state == PowerState::Disconnected && r.state != PowerState::Disconnected {
                    existing.state = r.state;
                }
                continue;
            }
            merged.insert(r.id.clone(), r);
        }

        let mut devices: Vec<WirelessDevice> = Vec::new();
        let mut seen_ids = Vec::new();

        for (id, r) in merged {
            seen_ids.push(id.clone());

            // Un-dismiss automatically if a previously removed disconnected device reconnects!
            if r.state != PowerState::Disconnected && config.dismissed_disconnected.contains(&id) {
                config.dismissed_disconnected.remove(&id);
            }

            if r.state == PowerState::Disconnected && config.dismissed_disconnected.contains(&id) {
                continue;
            }

            let prev = history.devices.get(&id);
            let final_pct = r.battery_pct.or_else(|| prev.and_then(|p| p.last_battery_pct));
            let last_seen = if r.state != PowerState::Disconnected {
                now
            } else {
                prev.map(|p| p.last_seen_unix).unwrap_or(0)
            };

            let mut dev = WirelessDevice {
                id: id.clone(),
                detected_name: r.detected_name,
                alias: config.device_aliases.get(&id).cloned(),
                kind: r.kind,
                custom_kind: config.custom_icons.get(&id).copied(),
                transport: r.transport,
                battery_pct: final_pct,
                state: r.state,
                last_seen_unix: last_seen,
                show_in_dock: !config.hidden_from_dock.contains(&id),
                samples: prev.map(|p| p.samples.clone()).unwrap_or_default(),
                discharge_rate_pct_per_hr: prev.and_then(|p| p.discharge_rate_pct_per_hr),
                vid: r.vid,
                pid: r.pid,
            };

            if r.state != PowerState::Disconnected {
                if let Some(p) = r.battery_pct {
                    dev.record_sample(now, p);
                }
            }

            history.devices.insert(
                id.clone(),
                DeviceHistoryRecord {
                    id: dev.id.clone(),
                    detected_name: dev.detected_name.clone(),
                    kind: dev.kind,
                    transport: dev.transport,
                    last_battery_pct: dev.battery_pct,
                    last_seen_unix: dev.last_seen_unix,
                    samples: dev.samples.clone(),
                    discharge_rate_pct_per_hr: dev.discharge_rate_pct_per_hr,
                    vid: dev.vid,
                    pid: dev.pid,
                },
            );

            devices.push(dev);
        }

        // Include previously seen devices that aren't currently present (unless dismissed)
        for (id, rec) in &history.devices {
            if seen_ids.contains(id) || config.dismissed_disconnected.contains(id) {
                continue;
            }
            devices.push(WirelessDevice {
                id: id.clone(),
                detected_name: rec.detected_name.clone(),
                alias: config.device_aliases.get(id).cloned(),
                kind: rec.kind,
                custom_kind: config.custom_icons.get(id).copied(),
                transport: rec.transport,
                battery_pct: rec.last_battery_pct,
                state: PowerState::Disconnected,
                last_seen_unix: rec.last_seen_unix,
                show_in_dock: !config.hidden_from_dock.contains(id),
                samples: rec.samples.clone(),
                discharge_rate_pct_per_hr: rec.discharge_rate_pct_per_hr,
                vid: rec.vid,
                pid: rec.pid,
            });
        }

        // Sort: Active/Charging first, then Sleeping, then Disconnected; then by name.
        devices.sort_by_key(|d| {
            let rank = match d.state {
                PowerState::Charging => 0,
                PowerState::Active => 1,
                PowerState::Sleeping => 2,
                PowerState::Disconnected => 3,
            };
            (rank, d.display_name().to_lowercase())
        });

        devices
    }

    /// Convenience synchronous poll for `--diag` and tests.
    pub fn poll(
        &self,
        config: &mut AppConfig,
        history: &mut HistoryStore,
    ) -> Vec<WirelessDevice> {
        let cached_pct: HashMap<String, u8> = history
            .devices
            .iter()
            .filter_map(|(id, rec)| rec.last_battery_pct.map(|p| (id.clone(), p)))
            .collect();
        let readings = self.collect_readings(&cached_pct);
        self.merge_readings(readings, config, history)
    }
}
