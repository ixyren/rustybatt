use crate::device::DeviceKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayStyle {
    Capsule,
    Ring,
    Pill,
    Compact,
}

impl TrayStyle {
    pub const ALL: [TrayStyle; 4] = [
        TrayStyle::Capsule,
        TrayStyle::Ring,
        TrayStyle::Pill,
        TrayStyle::Compact,
    ];

    pub fn label_es(self) -> &'static str {
        match self {
            TrayStyle::Capsule => "Cápsula",
            TrayStyle::Ring => "Anillos",
            TrayStyle::Pill => "Píldoras",
            TrayStyle::Compact => "Compacto",
        }
    }

    pub fn next(self) -> Self {
        match self {
            TrayStyle::Capsule => TrayStyle::Ring,
            TrayStyle::Ring => TrayStyle::Pill,
            TrayStyle::Pill => TrayStyle::Compact,
            TrayStyle::Compact => TrayStyle::Capsule,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockSlot {
    RightTray,
    LeftCenter,
    RightCenter,
}

impl DockSlot {
    pub fn label_es(self) -> &'static str {
        match self {
            DockSlot::RightTray => "Derecha",
            DockSlot::LeftCenter => "Izq. apps",
            DockSlot::RightCenter => "Der. apps",
        }
    }

    pub fn next(self) -> Self {
        match self {
            DockSlot::RightTray => DockSlot::LeftCenter,
            DockSlot::LeftCenter => DockSlot::RightCenter,
            DockSlot::RightCenter => DockSlot::RightTray,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlyoutAnim {
    Spring,
    Slide,
    Scale,
}

impl FlyoutAnim {
    pub fn label_es(self) -> &'static str {
        match self {
            FlyoutAnim::Spring => "Spring",
            FlyoutAnim::Slide => "Deslizar",
            FlyoutAnim::Scale => "Escala",
        }
    }

    pub fn next(self) -> Self {
        match self {
            FlyoutAnim::Spring => FlyoutAnim::Slide,
            FlyoutAnim::Slide => FlyoutAnim::Scale,
            FlyoutAnim::Scale => FlyoutAnim::Spring,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationCorner {
    TopRight,
    BottomRight,
    TopLeft,
    BottomLeft,
}

impl NotificationCorner {
    pub fn label_es(self) -> &'static str {
        match self {
            NotificationCorner::TopRight => "Sup. der.",
            NotificationCorner::BottomRight => "Inf. der.",
            NotificationCorner::TopLeft => "Sup. izq.",
            NotificationCorner::BottomLeft => "Inf. izq.",
        }
    }

    pub fn next(self) -> Self {
        match self {
            NotificationCorner::TopRight => NotificationCorner::BottomRight,
            NotificationCorner::BottomRight => NotificationCorner::BottomLeft,
            NotificationCorner::BottomLeft => NotificationCorner::TopLeft,
            NotificationCorner::TopLeft => NotificationCorner::TopRight,
        }
    }

    pub fn is_right(self) -> bool {
        matches!(self, NotificationCorner::TopRight | NotificationCorner::BottomRight)
    }

    pub fn is_top(self) -> bool {
        matches!(self, NotificationCorner::TopRight | NotificationCorner::TopLeft)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationAnim {
    SpringSlide,
    MagneticPop,
    GravityLift,
    MinimalFade,
}

impl NotificationAnim {
    pub fn label_es(self) -> &'static str {
        match self {
            NotificationAnim::SpringSlide => "Elástica",
            NotificationAnim::MagneticPop => "Pop",
            NotificationAnim::GravityLift => "Elevación",
            NotificationAnim::MinimalFade => "Suave",
        }
    }

    pub fn next(self) -> Self {
        match self {
            NotificationAnim::SpringSlide => NotificationAnim::MagneticPop,
            NotificationAnim::MagneticPop => NotificationAnim::GravityLift,
            NotificationAnim::GravityLift => NotificationAnim::MinimalFade,
            NotificationAnim::MinimalFade => NotificationAnim::SpringSlide,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundPack {
    SageOrganic,
    CyberNeon,
    Retro16Bit,
    Mute,
}

impl SoundPack {
    pub fn label_es(self) -> &'static str {
        match self {
            SoundPack::SageOrganic => "Sage Organic",
            SoundPack::CyberNeon => "Cyber Neon",
            SoundPack::Retro16Bit => "Retro 16-Bit",
            SoundPack::Mute => "Silencio",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SoundPack::SageOrganic => SoundPack::CyberNeon,
            SoundPack::CyberNeon => SoundPack::Retro16Bit,
            SoundPack::Retro16Bit => SoundPack::Mute,
            SoundPack::Mute => SoundPack::SageOrganic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    RustyFilesSync,
    SageDark,
    HyperGlass,
    FluentMidnight,
    CatppuccinMocha,
}

impl ThemeMode {
    pub fn label_es(self) -> &'static str {
        match self {
            ThemeMode::RustyFilesSync => "Auto",
            ThemeMode::SageDark => "Sage Dark",
            ThemeMode::HyperGlass => "HyperGlass",
            ThemeMode::FluentMidnight => "Midnight",
            ThemeMode::CatppuccinMocha => "Mocha",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeMode::RustyFilesSync => ThemeMode::SageDark,
            ThemeMode::SageDark => ThemeMode::HyperGlass,
            ThemeMode::HyperGlass => ThemeMode::FluentMidnight,
            ThemeMode::FluentMidnight => ThemeMode::CatppuccinMocha,
            ThemeMode::CatppuccinMocha => ThemeMode::RustyFilesSync,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HyperGlassConfig {
    pub frost: u8,
    pub refraction: u8,
    pub tint: u8,
    pub saturation: u8,
    pub surface: u8,
}

impl Default for HyperGlassConfig {
    fn default() -> Self {
        Self {
            frost: 71,
            refraction: 43,
            tint: 100,
            saturation: 100,
            surface: 100,
        }
    }
}

impl HyperGlassConfig {
    pub fn from_rustyfiles() -> Self {
        let p = crate::rustyfiles_theme::HyperGlassParams::load_from_rustyfiles();
        Self {
            frost: (p.frost * 100.0).round().clamp(0.0, 100.0) as u8,
            refraction: (p.refraction * 100.0).round().clamp(0.0, 100.0) as u8,
            tint: (p.tint * 100.0).round().clamp(0.0, 100.0) as u8,
            saturation: (p.saturation * 100.0).round().clamp(0.0, 150.0) as u8,
            surface: (p.surface * 100.0).round().clamp(0.0, 100.0) as u8,
        }
    }

    pub fn to_params(&self, dock_corner_radius: f32) -> crate::rustyfiles_theme::HyperGlassParams {
        crate::rustyfiles_theme::HyperGlassParams {
            frost: (self.frost.min(100) as f32) / 100.0,
            refraction: (self.refraction.min(100) as f32) / 100.0,
            tint: (self.tint.min(100) as f32) / 100.0,
            saturation: (self.saturation.min(150) as f32) / 100.0,
            surface: (self.surface.min(100) as f32) / 100.0,
            dock_corner_radius,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub tray_style: TrayStyle,
    pub dock_slot: DockSlot,
    pub flyout_anim: FlyoutAnim,
    pub toast_corner: NotificationCorner,
    pub toast_anim: NotificationAnim,
    pub sound_pack: SoundPack,
    pub sound_volume_pct: u8,
    pub theme_mode: ThemeMode,
    pub hyperglass: HyperGlassConfig,
    pub poll_interval_secs: u64,
    pub low_threshold: u8,
    pub critical_threshold: u8,
    pub notify_full: bool,
    pub quiet_in_games: bool,
    pub device_aliases: BTreeMap<String, String>,
    pub custom_icons: BTreeMap<String, DeviceKind>,
    pub hidden_from_dock: BTreeSet<String>,
    pub dismissed_disconnected: BTreeSet<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            tray_style: TrayStyle::Capsule,
            dock_slot: DockSlot::RightTray,
            flyout_anim: FlyoutAnim::Spring,
            toast_corner: NotificationCorner::TopRight,
            toast_anim: NotificationAnim::SpringSlide,
            sound_pack: SoundPack::SageOrganic,
            sound_volume_pct: 80,
            theme_mode: ThemeMode::RustyFilesSync,
            hyperglass: HyperGlassConfig::default(),
            poll_interval_secs: 10,
            low_threshold: 20,
            critical_threshold: 10,
            notify_full: true,
            quiet_in_games: true,
            device_aliases: BTreeMap::new(),
            custom_icons: BTreeMap::new(),
            hidden_from_dock: BTreeSet::new(),
            dismissed_disconnected: BTreeSet::new(),
        }
    }
}

impl AppConfig {
    pub const POLL_PRESETS: [u64; 6] = [2, 5, 10, 15, 30, 60];

    pub fn next_poll_interval(&self) -> u64 {
        let cur = self.poll_interval_secs;
        for &p in &Self::POLL_PRESETS {
            if p > cur {
                return p;
            }
        }
        Self::POLL_PRESETS[0]
    }

    pub fn poll_interval_label(&self) -> String {
        format!("{} s", self.poll_interval_secs)
    }

    pub fn config_path() -> PathBuf {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("RustyBatt").join("config.toml")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        toml::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, body)?;
        let _ = fs::rename(&tmp, &path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_toml() {
        let mut cfg = AppConfig::default();
        cfg.tray_style = TrayStyle::Ring;
        cfg.toast_corner = NotificationCorner::BottomLeft;
        cfg.sound_pack = SoundPack::CyberNeon;
        cfg.hyperglass = HyperGlassConfig {
            frost: 55,
            refraction: 80,
            tint: 40,
            saturation: 125,
            surface: 65,
        };
        cfg.device_aliases
            .insert("usb:3537:109c".into(), "Mi GameSir".into());
        cfg.hidden_from_dock.insert("bt:54845095965f".into());
        let txt = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&txt).unwrap();
        assert_eq!(parsed.tray_style, TrayStyle::Ring);
        assert_eq!(parsed.toast_corner, NotificationCorner::BottomLeft);
        assert_eq!(parsed.sound_pack, SoundPack::CyberNeon);
        assert_eq!(parsed.hyperglass, cfg.hyperglass);
        let p = HyperGlassConfig {
            frost: 200,
            refraction: 200,
            tint: 200,
            saturation: 200,
            surface: 200,
        }
        .to_params(24.0);
        assert!((p.frost - 1.0).abs() < 1e-4);
        assert!((p.saturation - 1.5).abs() < 1e-4);
        assert_eq!(
            parsed.device_aliases.get("usb:3537:109c").map(String::as_str),
            Some("Mi GameSir")
        );
        assert!(parsed.hidden_from_dock.contains("bt:54845095965f"));
    }
}
