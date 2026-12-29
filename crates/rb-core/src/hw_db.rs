use crate::device::{DeviceKind, TransportKind};
use std::collections::HashMap;
use usb_ids::FromId;

/// Hint extracted from sibling PnP nodes on the same USB VID (e.g. GameSir 3537:109C -> 100A).
#[derive(Debug, Clone)]
pub struct HardwareHint {
    pub vid: u16,
    pub pid: u16,
    pub bus_desc: String,
}

#[derive(Debug, Clone)]
struct KnownDeviceEntry {
    vid: u16,
    pid: u16,
    name: &'static str,
    kind: DeviceKind,
    transport: TransportKind,
}

const KNOWN_DEVICES: &[KnownDeviceEntry] = &[
    // GameSir (0x3537)
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x109C,
        name: "GameSir G7 Pro",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::XboxWireless,
    },
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x0575,
        name: "GameSir G7 Pro",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x100A,
        name: "GameSir G7 Pro",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x100B,
        name: "GameSir T4 Cyclone Pro",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x100E,
        name: "GameSir Nova Lite",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x100F,
        name: "GameSir Tarantula Pro",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x1010,
        name: "GameSir Cyclone 2",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x3537,
        pid: 0x1012,
        name: "GameSir Super Nova",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Wireless24G,
    },
    // Xbox Wireless / Elite (0x045E)
    KnownDeviceEntry {
        vid: 0x045E,
        pid: 0x02FD,
        name: "Xbox Wireless Controller",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Bluetooth,
    },
    KnownDeviceEntry {
        vid: 0x045E,
        pid: 0x0B12,
        name: "Xbox Wireless Controller",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::XboxWireless,
    },
    KnownDeviceEntry {
        vid: 0x045E,
        pid: 0x0B13,
        name: "Xbox Wireless Controller",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::BluetoothLE,
    },
    KnownDeviceEntry {
        vid: 0x045E,
        pid: 0x0B00,
        name: "Xbox Elite Series 2",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::XboxWireless,
    },
    KnownDeviceEntry {
        vid: 0x045E,
        pid: 0x0B05,
        name: "Xbox Elite Series 2",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Bluetooth,
    },
    KnownDeviceEntry {
        vid: 0x045E,
        pid: 0x0B22,
        name: "Xbox Elite Series 2",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::BluetoothLE,
    },
    // Sony PlayStation (0x054C)
    KnownDeviceEntry {
        vid: 0x054C,
        pid: 0x0CE6,
        name: "DualSense Wireless",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Bluetooth,
    },
    KnownDeviceEntry {
        vid: 0x054C,
        pid: 0x0DF2,
        name: "DualSense Edge",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Bluetooth,
    },
    KnownDeviceEntry {
        vid: 0x054C,
        pid: 0x05C4,
        name: "DualShock 4",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Bluetooth,
    },
    KnownDeviceEntry {
        vid: 0x054C,
        pid: 0x09CC,
        name: "DualShock 4",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Bluetooth,
    },
    // Nintendo (0x057E)
    KnownDeviceEntry {
        vid: 0x057E,
        pid: 0x2009,
        name: "Switch Pro Controller",
        kind: DeviceKind::Gamepad,
        transport: TransportKind::Bluetooth,
    },
    // Logitech official receivers (0x046D)
    KnownDeviceEntry {
        vid: 0x046D,
        pid: 0xC547,
        name: "Logitech Lightspeed",
        kind: DeviceKind::Mouse,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x046D,
        pid: 0xC54D,
        name: "Logitech Lightspeed 2",
        kind: DeviceKind::Mouse,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x046D,
        pid: 0xC539,
        name: "Logitech Lightspeed",
        kind: DeviceKind::Mouse,
        transport: TransportKind::Wireless24G,
    },
    KnownDeviceEntry {
        vid: 0x046D,
        pid: 0xC548,
        name: "Logitech Bolt",
        kind: DeviceKind::Keyboard,
        transport: TransportKind::Wireless24G,
    },
    // Keychron (0x3434)
    KnownDeviceEntry {
        vid: 0x3434,
        pid: 0xD030,
        name: "Keychron Link 2.4G",
        kind: DeviceKind::Keyboard,
        transport: TransportKind::Wireless24G,
    },
];

/// Wired-only USB devices known to expose vendor HID interfaces WITHOUT a battery.
/// Skipping them prevents polling stalls and spurious timeouts (e.g., Yeti X, Mystic Light).
pub fn is_ignored_wired_vid_pid(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x046D, 0x0AAF) // Logitech / Blue Yeti X USB mic
            | (0x046D, 0xC232) // Logitech G HUB Virtual Keyboard
            | (0x046D, 0xC231) // Logitech G HUB Virtual Mouse
            | (0x1462, 0x7C56) // MSI Mystic Light RGB controller
            | (0x0001, 0x0000) // MEC0003 motherboard HID
            | (0x8087, _) // Intel Wireless Bluetooth adapter itself
    )
}

#[derive(Debug, Default)]
pub struct HardwareDb {
    vid_sibling_names: HashMap<u16, String>,
}

impl HardwareDb {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_sibling_hint(&mut self, hint: &HardwareHint) {
        let cleaned = normalize_hw_name(&hint.bus_desc);
        if !is_generic_name(&cleaned) {
            self.vid_sibling_names.entry(hint.vid).or_insert(cleaned);
        }
    }

    /// 4-layer device resolution pipeline:
    /// 1) Caller's user alias (handled at WirelessDevice::display_name)
    /// 2) Real hardware BusReportedDeviceDesc / ProductString
    /// 3) Same-VID sibling correlation on this PC
    /// 4) Curated embedded VID:PID database
    pub fn resolve(
        &self,
        vid: u16,
        pid: u16,
        raw_desc: Option<&str>,
        fallback_kind: DeviceKind,
        fallback_transport: TransportKind,
    ) -> (String, DeviceKind, TransportKind) {
        let db_entry = KNOWN_DEVICES.iter().find(|e| e.vid == vid && e.pid == pid);
        let kind = db_entry.map(|e| e.kind).unwrap_or(fallback_kind);
        let transport = db_entry.map(|e| e.transport).unwrap_or(fallback_transport);

        if let Some(raw) = raw_desc {
            let norm = normalize_hw_name(raw);
            if !norm.is_empty() && !is_generic_name(&norm) {
                return (norm, kind, transport);
            }
        }

        if let Some(sibling) = self.vid_sibling_names.get(&vid) {
            return (sibling.clone(), kind, transport);
        }

        if let Some(entry) = db_entry {
            return (entry.name.to_string(), entry.kind, entry.transport);
        }

        // Universal offline lookup via canonical Linux usb.ids database (thousands of devices)
        if let Some(usb_dev) = usb_ids::Device::from_vid_pid(vid, pid) {
            let norm = normalize_hw_name(usb_dev.name());
            if !norm.is_empty() && !is_generic_name(&norm) {
                let inferred = infer_kind_from_name(&norm);
                let final_kind = if kind == DeviceKind::Generic && inferred != DeviceKind::Generic {
                    inferred
                } else {
                    kind
                };
                return (norm, final_kind, transport);
            }
        }

        if let Some(vendor) = usb_ids::Vendor::from_id(vid) {
            let v_name = vendor
                .name()
                .split([',', '('])
                .next()
                .unwrap_or("")
                .trim();
            if !v_name.is_empty() && kind != DeviceKind::Generic {
                return (format!("{v_name} {}", kind.category_es()), kind, transport);
            }
        }

        let generic_fallback = match kind {
            DeviceKind::Mouse => "Ratón inalámbrico".to_string(),
            DeviceKind::Keyboard => "Teclado inalámbrico".to_string(),
            DeviceKind::Gamepad => "Mando inalámbrico".to_string(),
            DeviceKind::Headset => "Diadema inalámbrica".to_string(),
            DeviceKind::Earbuds => "Audífonos inalámbricos".to_string(),
            DeviceKind::Microphone => "Micrófono inalámbrico".to_string(),
            DeviceKind::Stylus => "Stylus inalámbrico".to_string(),
            DeviceKind::Generic => format!("{} ({:04X}:{:04X})", kind.category_es(), vid, pid),
        };
        (generic_fallback, kind, transport)
    }
}

/// Cleans raw USB/HID descriptors into sleek user-facing names.
/// Examples:
/// - "GameSir-G7 Pro" -> "GameSir G7 Pro"
/// - "VXE NordicMouse 1K Dongle" -> "VXE NordicMouse 1K"
pub fn normalize_hw_name(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for noisy in [
        " Wireless Receiver",
        " USB Receiver",
        " 2.4G Receiver",
        " 2.4GHz Receiver",
        " 2.4G Dongle",
        " Receiver",
        " Dongle",
        " (2.4 GHz)",
        " Transporte AVRCP",
        " Avrcp Transport",
        " Hands-Free AG Audio",
        " Hands-Free",
        " Stereo",
    ] {
        if s.len() > noisy.len() && s.to_lowercase().ends_with(&noisy.to_lowercase()) {
            let new_len = s.len() - noisy.len();
            s.truncate(new_len);
            s = s.trim().to_string();
        }
    }
    if s.contains("GameSir-") {
        s = s.replace("GameSir-", "GameSir ");
    }
    s.trim().to_string()
}

pub fn is_generic_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    lower.is_empty()
        || lower == "2.4g"
        || lower == "2.4g dongle"
        || lower == "wireless receiver"
        || lower == "usb receiver"
        || lower == "controller"
        || lower == "xbox 360 controller for windows"
        || lower == "xbox gaming device"
        || lower == "dispositivo de juego xbox"
        || lower == "controlador de xbox 360 para windows"
        || lower == "controller (xbox 360 controller for windows)"
        || lower == "dispositivo de entrada usb"
        || lower == "dispositivo compuesto usb"
        || lower.starts_with("hid-compliant")
        || lower.starts_with("dispositivo compatible")
        || lower.starts_with("dispositivo definido")
        || lower.starts_with("mouse compatible")
        || lower.starts_with("dispositivo de teclado")
}

/// Infers the most accurate icon category from a Bluetooth/USB product name.
pub fn infer_kind_from_name(name: &str) -> DeviceKind {
    let l = name.to_lowercase();
    if l.contains("buds")
        || l.contains("airpods")
        || l.contains("earbud")
        || l.contains("earphone")
        || l.contains("wf-")
        || l.contains("tws")
        || l.contains("freebuds")
        || l.contains("galaxy buds")
        || l.contains("soundcore")
    {
        DeviceKind::Earbuds
    } else if l.contains("headset")
        || l.contains("headphone")
        || l.contains("wh-")
        || l.contains("auricular")
        || l.contains("diadema")
        || l.contains("arctis")
        || l.contains("cloud ")
        || l.contains("kraken")
        || l.contains("blackshark")
        || l.contains("barracuda")
        || l.contains("pro x")
    {
        DeviceKind::Headset
    } else if l.contains("gamesir")
        || l.contains("dualsense")
        || l.contains("dualshock")
        || l.contains("xbox")
        || l.contains("gamepad")
        || l.contains("controller")
        || l.contains("mando")
        || l.contains("switch pro")
        || l.contains("8bitdo")
        || l.contains("flydigi")
    {
        DeviceKind::Gamepad
    } else if l.contains("keyboard")
        || l.contains("teclado")
        || l.contains("ajazz")
        || l.contains("ak820")
        || l.contains("keychron")
        || l.contains("wooting")
        || l.contains("aula")
        || l.contains("royal kludge")
        || l.contains("monsgeek")
    {
        DeviceKind::Keyboard
    } else if l.contains("mouse")
        || l.contains("ratón")
        || l.contains("raton")
        || l.contains("vxe")
        || l.contains("atk")
        || l.contains("pulsar")
        || l.contains("lamzu")
        || l.contains("superlight")
        || l.contains("viper")
        || l.contains("deathadder")
        || l.contains("g pro")
    {
        DeviceKind::Mouse
    } else if l.contains("mic") || l.contains("yeti") || l.contains("quadcast") {
        DeviceKind::Microphone
    } else if l.contains("pen") || l.contains("stylus") || l.contains("pencil") {
        DeviceKind::Stylus
    } else {
        DeviceKind::Generic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_gamesir_g7_pro_all_modes() {
        let mut db = HardwareDb::new();
        // Active XboxComposite node 3537:109C
        let (name1, kind1, tr1) = db.resolve(
            0x3537,
            0x109C,
            Some("GameSir-G7 Pro"),
            DeviceKind::Generic,
            TransportKind::Wireless24G,
        );
        assert_eq!(name1, "GameSir G7 Pro");
        assert_eq!(kind1, DeviceKind::Gamepad);
        assert_eq!(tr1, TransportKind::XboxWireless);

        db.add_sibling_hint(&HardwareHint {
            vid: 0x3537,
            pid: 0x109C,
            bus_desc: "GameSir-G7 Pro".into(),
        });

        // Generic XInput 360 mode 3537:100A must still identify as GameSir G7 Pro
        let (name2, kind2, _) = db.resolve(
            0x3537,
            0x100A,
            Some("Xbox 360 Controller for Windows"),
            DeviceKind::Gamepad,
            TransportKind::Wireless24G,
        );
        assert_eq!(name2, "GameSir G7 Pro");
        assert_eq!(kind2, DeviceKind::Gamepad);

        // Receiver/dock mode 3537:0575
        let (name3, _, _) = db.resolve(
            0x3537,
            0x0575,
            None,
            DeviceKind::Gamepad,
            TransportKind::Wireless24G,
        );
        assert_eq!(name3, "GameSir G7 Pro");
    }

    #[test]
    fn normalizes_vxe_and_ignores_wired() {
        assert_eq!(
            normalize_hw_name("VXE NordicMouse 1K Dongle"),
            "VXE NordicMouse 1K"
        );
        assert!(is_ignored_wired_vid_pid(0x046D, 0x0AAF));
        assert!(is_ignored_wired_vid_pid(0x1462, 0x7C56));
        assert!(!is_ignored_wired_vid_pid(0x3554, 0xF58A));
    }

    #[test]
    fn infers_redmi_buds_kind() {
        assert_eq!(infer_kind_from_name("Redmi Buds 6 Play"), DeviceKind::Earbuds);
        assert_eq!(infer_kind_from_name("AJAZZ AK820 PRO"), DeviceKind::Keyboard);
        assert_eq!(infer_kind_from_name("GameSir-G7 Pro"), DeviceKind::Gamepad);
    }

    #[test]
    fn resolves_unknown_vid_pid_via_usb_ids() {
        let db = HardwareDb::new();
        // Logitech Unifying Receiver (046D:C52B) is NOT in KNOWN_DEVICES — resolved via usb-ids!
        let (name, _kind, _tr) = db.resolve(
            0x046D,
            0xC52B,
            None,
            DeviceKind::Generic,
            TransportKind::Wireless24G,
        );
        assert!(
            name.to_lowercase().contains("unifying") || name.to_lowercase().contains("logitech"),
            "unexpected usb-ids name: {name}"
        );
    }
}
