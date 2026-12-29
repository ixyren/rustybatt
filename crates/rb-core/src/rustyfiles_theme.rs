use crate::config::{AppConfig, ThemeMode};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Parses `#RRGGBB` or `#RRGGBBAA` hex color strings (as emitted by RustyFiles `look.json`).
    pub fn from_hex(hex: &str) -> Option<Self> {
        let h = hex.trim().strip_prefix('#')?;
        match h.len() {
            6 => {
                let r = u8::from_str_radix(&h[0..2], 16).ok()?;
                let g = u8::from_str_radix(&h[2..4], 16).ok()?;
                let b = u8::from_str_radix(&h[4..6], 16).ok()?;
                Some(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&h[0..2], 16).ok()?;
                let g = u8::from_str_radix(&h[2..4], 16).ok()?;
                let b = u8::from_str_radix(&h[4..6], 16).ok()?;
                let a = u8::from_str_radix(&h[6..8], 16).ok()?;
                Some(Self::rgba(r, g, b, a))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HyperGlassParams {
    pub frost: f32,
    pub refraction: f32,
    pub saturation: f32,
    pub tint: f32,
    pub surface: f32,
    pub dock_corner_radius: f32,
}

impl Default for HyperGlassParams {
    fn default() -> Self {
        Self {
            frost: 0.71,
            refraction: 0.43,
            saturation: 1.0,
            tint: 1.0,
            surface: 1.0,
            dock_corner_radius: 24.0,
        }
    }
}

impl HyperGlassParams {
    pub fn rustyfiles_settings_path() -> Option<PathBuf> {
        let appdata = std::env::var("APPDATA").ok()?;
        Some(PathBuf::from(appdata).join("rustyfiles").join("settings.toml"))
    }

    pub fn rustyfiles_settings_mtime() -> Option<SystemTime> {
        let path = Self::rustyfiles_settings_path()?;
        fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    /// Returns `true` when RustyFiles has glass enabled (`menu_material` or `backdrop` contains
    /// `"glass"`), excluding pure-black OLED mode where RustyFiles intentionally turns glass off.
    pub fn rustyfiles_uses_glass() -> bool {
        let Some(path) = Self::rustyfiles_settings_path() else {
            return false;
        };
        let Ok(text) = fs::read_to_string(path) else {
            return false;
        };
        let mut is_oled = false;
        let mut has_glass = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                break;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_lowercase();
            match key {
                "theme" | "theme_folder" if val.contains("oled") => is_oled = true,
                "backdrop" | "menu_material" if val.contains("glass") => has_glass = true,
                _ => {}
            }
        }
        has_glass && !is_oled
    }

    /// Reads RustyFiles's live `hg_frost`, `hg_refraction`, `hg_saturation`, `hg_tint`,
    /// `hg_surface`, and `dock_corner_radius` values from `%APPDATA%\rustyfiles\settings.toml`.
    pub fn load_from_rustyfiles() -> Self {
        let mut p = Self::default();
        let Some(path) = Self::rustyfiles_settings_path() else {
            return p;
        };
        let Ok(text) = fs::read_to_string(path) else {
            return p;
        };
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                // Stop before nested TOML tables so we only read top-level settings
                break;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let Ok(num) = v.trim().parse::<f32>() else {
                continue;
            };
            match key {
                "hg_frost" => p.frost = (num / 100.0).clamp(0.0, 1.0),
                "hg_refraction" => p.refraction = (num / 100.0).clamp(0.0, 1.5),
                "hg_saturation" => p.saturation = (num / 100.0).clamp(0.2, 2.0),
                "hg_tint" => p.tint = (num / 100.0).clamp(0.0, 1.5),
                "hg_surface" => p.surface = (num / 100.0).clamp(0.0, 1.5),
                "dock_corner_radius" => p.dock_corner_radius = num.clamp(0.0, 48.0),
                _ => {}
            }
        }
        p
    }
}

#[derive(Debug, Clone)]
pub struct ThemePalette {
    pub window: ColorRgba,
    pub content: ColorRgba,
    pub card: ColorRgba,
    pub card_muted: ColorRgba,
    pub text: ColorRgba,
    pub text_secondary: ColorRgba,
    pub text_tertiary: ColorRgba,
    pub border: ColorRgba,
    pub divider: ColorRgba,
    pub hover: ColorRgba,
    pub pressed: ColorRgba,
    pub selection: ColorRgba,
    pub accent: ColorRgba,
    pub accent_text: ColorRgba,
    pub charging: ColorRgba,
    pub warning: ColorRgba,
    pub danger: ColorRgba,
    pub dock_bg: ColorRgba,
    pub text_scale: f32,
    pub font_name: String,
    pub is_glass: bool,
    pub glass: HyperGlassParams,
}

impl ThemePalette {
    pub fn sage_dark() -> Self {
        Self {
            window: ColorRgba::rgba(0x1A, 0x20, 0x1C, 248),
            content: ColorRgba::rgba(0x15, 0x1A, 0x17, 250),
            card: ColorRgba::rgba(0x23, 0x2B, 0x25, 255),
            card_muted: ColorRgba::rgba(0x1C, 0x23, 0x1E, 255),
            text: ColorRgba::rgb(0xE4, 0xED, 0xE6),
            text_secondary: ColorRgba::rgb(0xAB, 0xBB, 0xAE),
            text_tertiary: ColorRgba::rgb(0x7F, 0x91, 0x83),
            border: ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x26),
            divider: ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x18),
            hover: ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x12),
            pressed: ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x22),
            selection: ColorRgba::rgba(0x6F, 0xCF, 0x97, 0x3D),
            accent: ColorRgba::rgb(0x6F, 0xCF, 0x97),
            accent_text: ColorRgba::rgb(0x06, 0x24, 0x1A),
            charging: ColorRgba::rgb(0x56, 0xCC, 0xF2),
            warning: ColorRgba::rgb(0xF2, 0xC9, 0x4C),
            danger: ColorRgba::rgb(0xFF, 0x7A, 0x7A),
            dock_bg: ColorRgba::rgba(0x1A, 0x20, 0x1C, 240),
            text_scale: 1.0,
            font_name: "Segoe UI Variable Text".to_string(),
            is_glass: false,
            glass: HyperGlassParams::default(),
        }
    }

    pub fn hyper_glass() -> Self {
        Self::hyper_glass_with_params(HyperGlassParams::load_from_rustyfiles())
    }

    pub fn hyper_glass_with_params(glass: HyperGlassParams) -> Self {
        let look = Self::load_rustyfiles_look();
        let base_win = look
            .as_ref()
            .map(|p| p.window)
            .unwrap_or(ColorRgba::rgb(0x1A, 0x20, 0x1C));
        let accent = look
            .as_ref()
            .map(|p| p.accent)
            .unwrap_or(ColorRgba::rgb(0x6F, 0xCF, 0x97));
        let accent_text = look
            .as_ref()
            .map(|p| p.accent_text)
            .unwrap_or(ColorRgba::rgb(0x06, 0x24, 0x1A));
        let hover = look
            .as_ref()
            .map(|p| p.hover)
            .unwrap_or(ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x14));
        let pressed = look
            .as_ref()
            .map(|p| p.pressed)
            .unwrap_or(ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x24));
        let selection = look
            .as_ref()
            .map(|p| p.selection)
            .unwrap_or(accent.with_alpha(0x3D));
        let text_scale = look.as_ref().map(|p| p.text_scale).unwrap_or(1.0);
        let font_name = look
            .as_ref()
            .map(|p| p.font_name.clone())
            .unwrap_or_else(|| "Segoe UI Variable Text".to_string());
        let surf = glass.surface.clamp(0.0, 1.5);
        let card_a = (18.0 * surf).clamp(4.0, 36.0) as u8;
        let card_muted_a = (10.0 * surf).clamp(2.0, 22.0) as u8;
        let content_a = (44.0 * surf).clamp(12.0, 88.0) as u8;
        let tint_a = (82.0 * glass.tint.clamp(0.0, 1.5)).clamp(16.0, 160.0) as u8;
        Self {
            window: base_win.with_alpha(tint_a),
            content: ColorRgba::rgba(0x0E, 0x13, 0x10, content_a),
            card: ColorRgba::rgba(0xCF, 0xE8, 0xD4, card_a),
            card_muted: ColorRgba::rgba(0xCF, 0xE8, 0xD4, card_muted_a),
            text: ColorRgba::rgb(0xF0, 0xF6, 0xF2),
            text_secondary: ColorRgba::rgb(0xC6, 0xD4, 0xCA),
            text_tertiary: ColorRgba::rgb(0x92, 0xA6, 0x97),
            border: ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x2E),
            divider: ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x1C),
            hover,
            pressed,
            selection,
            accent,
            accent_text,
            charging: ColorRgba::rgb(0x56, 0xCC, 0xF2),
            warning: ColorRgba::rgb(0xF2, 0xC9, 0x4C),
            danger: ColorRgba::rgb(0xFF, 0x7A, 0x7A),
            dock_bg: base_win.with_alpha(tint_a),
            text_scale,
            font_name,
            is_glass: true,
            glass,
        }
    }

    pub fn fluent_midnight() -> Self {
        Self {
            window: ColorRgba::rgba(0x1C, 0x1F, 0x26, 248),
            content: ColorRgba::rgba(0x15, 0x18, 0x1E, 250),
            card: ColorRgba::rgba(0x25, 0x2A, 0x34, 255),
            card_muted: ColorRgba::rgba(0x1D, 0x21, 0x29, 255),
            text: ColorRgba::rgb(0xF3, 0xF4, 0xF6),
            text_secondary: ColorRgba::rgb(0x9C, 0xA3, 0xAF),
            text_tertiary: ColorRgba::rgb(0x72, 0x7B, 0x8A),
            border: ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x1E),
            divider: ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x14),
            hover: ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x10),
            pressed: ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x1E),
            selection: ColorRgba::rgba(0x60, 0xA5, 0xFA, 0x3A),
            accent: ColorRgba::rgb(0x60, 0xA5, 0xFA),
            accent_text: ColorRgba::rgb(0x0A, 0x19, 0x2F),
            charging: ColorRgba::rgb(0x56, 0xCC, 0xF2),
            warning: ColorRgba::rgb(0xF2, 0xC9, 0x4C),
            danger: ColorRgba::rgb(0xFF, 0x7A, 0x7A),
            dock_bg: ColorRgba::rgba(0x1C, 0x1F, 0x26, 240),
            text_scale: 1.0,
            font_name: "Segoe UI Variable Text".to_string(),
            is_glass: false,
            glass: HyperGlassParams::default(),
        }
    }

    pub fn catppuccin_mocha() -> Self {
        Self {
            window: ColorRgba::rgba(0x1E, 0x1E, 0x2E, 248),
            content: ColorRgba::rgba(0x18, 0x18, 0x25, 250),
            card: ColorRgba::rgba(0x2B, 0x2C, 0x3D, 255),
            card_muted: ColorRgba::rgba(0x22, 0x23, 0x32, 255),
            text: ColorRgba::rgb(0xCD, 0xD6, 0xF4),
            text_secondary: ColorRgba::rgb(0xA6, 0xAD, 0xC8),
            text_tertiary: ColorRgba::rgb(0x7F, 0x84, 0x9C),
            border: ColorRgba::rgba(0xCD, 0xD6, 0xF4, 0x22),
            divider: ColorRgba::rgba(0xCD, 0xD6, 0xF4, 0x14),
            hover: ColorRgba::rgba(0xCD, 0xD6, 0xF4, 0x12),
            pressed: ColorRgba::rgba(0xCD, 0xD6, 0xF4, 0x20),
            selection: ColorRgba::rgba(0xCB, 0xA6, 0xF7, 0x38),
            accent: ColorRgba::rgb(0xCB, 0xA6, 0xF7),
            accent_text: ColorRgba::rgb(0x1E, 0x1E, 0x2E),
            charging: ColorRgba::rgb(0x89, 0xDC, 0xEB),
            warning: ColorRgba::rgb(0xF9, 0xE2, 0xAF),
            danger: ColorRgba::rgb(0xF3, 0x8B, 0xA8),
            dock_bg: ColorRgba::rgba(0x1E, 0x1E, 0x2E, 240),
            text_scale: 1.0,
            font_name: "Segoe UI Variable Text".to_string(),
            is_glass: false,
            glass: HyperGlassParams::default(),
        }
    }

    pub fn oled_black() -> Self {
        let mut p = Self::sage_dark();
        p.window = ColorRgba::rgba(0x00, 0x00, 0x00, 252);
        p.content = ColorRgba::rgba(0x05, 0x05, 0x05, 255);
        p.card = ColorRgba::rgba(0x10, 0x10, 0x10, 255);
        p.card_muted = ColorRgba::rgba(0x0A, 0x0A, 0x0A, 255);
        p.border = ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x22);
        p.divider = ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x16);
        p.hover = ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x10);
        p.pressed = ColorRgba::rgba(0xFF, 0xFF, 0xFF, 0x1C);
        p.dock_bg = ColorRgba::rgba(0x00, 0x00, 0x00, 248);
        p.is_glass = false;
        p
    }

    pub fn light_fallback() -> Self {
        Self {
            window: ColorRgba::rgba(0xF5, 0xF7, 0xF6, 250),
            content: ColorRgba::rgba(0xEA, 0xEF, 0xEC, 252),
            card: ColorRgba::rgba(0xFF, 0xFF, 0xFF, 255),
            card_muted: ColorRgba::rgba(0xF0, 0xF3, 0xF1, 255),
            text: ColorRgba::rgb(0x16, 0x1F, 0x19),
            text_secondary: ColorRgba::rgb(0x46, 0x56, 0x4C),
            text_tertiary: ColorRgba::rgb(0x6D, 0x7E, 0x73),
            border: ColorRgba::rgba(0x16, 0x1F, 0x19, 0x1F),
            divider: ColorRgba::rgba(0x16, 0x1F, 0x19, 0x14),
            hover: ColorRgba::rgba(0x16, 0x1F, 0x19, 0x0C),
            pressed: ColorRgba::rgba(0x16, 0x1F, 0x19, 0x16),
            selection: ColorRgba::rgba(0x2E, 0x9C, 0x62, 0x26),
            accent: ColorRgba::rgb(0x2E, 0x9C, 0x62),
            accent_text: ColorRgba::rgb(0xFF, 0xFF, 0xFF),
            charging: ColorRgba::rgb(0x02, 0x84, 0xC7),
            warning: ColorRgba::rgb(0xD9, 0x77, 0x06),
            danger: ColorRgba::rgb(0xDC, 0x26, 0x26),
            dock_bg: ColorRgba::rgba(0xF5, 0xF7, 0xF6, 240),
            text_scale: 1.0,
            font_name: "Segoe UI Variable Text".to_string(),
            is_glass: false,
            glass: HyperGlassParams::default(),
        }
    }

    pub fn fallback_from_cli_hint() -> Self {
        match std::env::var("RUSTYBATT_CLI_THEME").ok().as_deref() {
            Some("light") => Self::light_fallback(),
            Some("black") => Self::oled_black(),
            _ => Self::sage_dark(),
        }
    }

    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::RustyFilesSync => {
                Self::load_rustyfiles_look().unwrap_or_else(Self::fallback_from_cli_hint)
            }
            ThemeMode::SageDark => Self::sage_dark(),
            ThemeMode::HyperGlass => Self::hyper_glass(),
            ThemeMode::FluentMidnight => Self::fluent_midnight(),
            ThemeMode::CatppuccinMocha => Self::catppuccin_mocha(),
        }
    }

    pub fn for_config(cfg: &AppConfig) -> Self {
        match cfg.theme_mode {
            ThemeMode::HyperGlass => {
                let rf_radius = HyperGlassParams::load_from_rustyfiles().dock_corner_radius;
                Self::hyper_glass_with_params(cfg.hyperglass.to_params(rf_radius))
            }
            other => Self::for_mode(other),
        }
    }

    /// Resolves RustyFiles's live `look.json` in the exact priority order specified by
    /// `docs/addons/look.md`: `RUSTYFILES_LOOK` -> `<exe>/../../look.json` -> `%LOCALAPPDATA%\rustyfiles-addons\look.json`.
    pub fn rustyfiles_look_path() -> PathBuf {
        if let Some(env_path) = std::env::var_os("RUSTYFILES_LOOK") {
            let p = PathBuf::from(env_path);
            if !p.as_os_str().is_empty() {
                return p;
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(root) = exe.ancestors().nth(3) {
                let candidate = root.join("look.json");
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("rustyfiles-addons").join("look.json")
    }

    pub fn rustyfiles_look_mtime() -> Option<SystemTime> {
        fs::metadata(Self::rustyfiles_look_path())
            .and_then(|m| m.modified())
            .ok()
    }

    pub fn load_rustyfiles_look() -> Option<Self> {
        let text = fs::read_to_string(Self::rustyfiles_look_path()).ok()?;
        let mut p = Self::parse_rustyfiles_look_json(&text)?;
        // Only consult RustyFiles's private settings.toml if look.json did not explicitly specify glass
        if !p.is_glass && !Self::is_dark_black_oled(&text) && HyperGlassParams::rustyfiles_uses_glass() {
            p.is_glass = true;
            p.glass = HyperGlassParams::load_from_rustyfiles();
            let is_light = (0.299 * p.window.r as f32
                + 0.587 * p.window.g as f32
                + 0.114 * p.window.b as f32)
                / 255.0
                > 0.55;
            Self::apply_glass_surface_overrides(&mut p, is_light);
        }
        Some(p)
    }

    fn is_dark_black_oled(json_str: &str) -> bool {
        #[derive(Deserialize)]
        struct ThemeOnly {
            theme: Option<String>,
        }
        serde_json::from_str::<ThemeOnly>(json_str)
            .ok()
            .and_then(|t| t.theme)
            .is_some_and(|t| {
                let tl = t.to_lowercase();
                tl == "black" || tl.contains("oled")
            })
    }

    fn apply_glass_surface_overrides(p: &mut Self, is_light: bool) {
        let surf = p.glass.surface.clamp(0.0, 1.5);
        if is_light {
            let win_a = (76.0 * p.glass.tint.clamp(0.0, 1.5)).clamp(16.0, 150.0) as u8;
            p.window = p.window.with_alpha(win_a);
            p.dock_bg = p.window;
            p.content = ColorRgba::rgba(0xFF, 0xFF, 0xFF, (90.0 * surf).clamp(20.0, 145.0) as u8);
            p.card = ColorRgba::rgba(0xFF, 0xFF, 0xFF, (82.0 * surf).clamp(20.0, 145.0) as u8);
            p.card_muted = ColorRgba::rgba(0xFF, 0xFF, 0xFF, (52.0 * surf).clamp(12.0, 100.0) as u8);
            p.border = ColorRgba::rgba(0x16, 0x1F, 0x19, 0x24);
            p.divider = ColorRgba::rgba(0x16, 0x1F, 0x19, 0x18);
            p.hover = ColorRgba::rgba(0x16, 0x1F, 0x19, 0x10);
            p.pressed = ColorRgba::rgba(0x16, 0x1F, 0x19, 0x1C);
            p.text = ColorRgba::rgb(0x14, 0x1A, 0x16);
            p.text_secondary = ColorRgba::rgb(0x3B, 0x4A, 0x40);
            p.text_tertiary = ColorRgba::rgb(0x5E, 0x6E, 0x63);
        } else {
            let win_a = (82.0 * p.glass.tint.clamp(0.0, 1.5)).clamp(16.0, 160.0) as u8;
            p.window = p.window.with_alpha(win_a);
            p.dock_bg = p.window;
            p.content = ColorRgba::rgba(0x0E, 0x13, 0x10, (44.0 * surf).clamp(12.0, 88.0) as u8);
            p.card = ColorRgba::rgba(0xCF, 0xE8, 0xD4, (18.0 * surf).clamp(4.0, 36.0) as u8);
            p.card_muted = ColorRgba::rgba(0xCF, 0xE8, 0xD4, (10.0 * surf).clamp(2.0, 22.0) as u8);
            p.border = ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x2E);
            p.divider = ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x1C);
            p.text = ColorRgba::rgb(0xF0, 0xF6, 0xF2);
            p.text_secondary = ColorRgba::rgb(0xC6, 0xD4, 0xCA);
            p.text_tertiary = ColorRgba::rgb(0x92, 0xA6, 0x97);
        }
    }

    pub fn parse_rustyfiles_look_json(json_str: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct LookGlass {
            frost: Option<f32>,
            tint: Option<f32>,
            refraction: Option<f32>,
            saturation: Option<f32>,
            surface: Option<f32>,
        }
        #[derive(Deserialize)]
        struct LookDoc {
            theme: Option<String>,
            accent: Option<String>,
            font: Option<String>,
            text_percent: Option<f32>,
            material: Option<String>,
            glass: Option<LookGlass>,
            colors: Option<LookColors>,
        }
        #[derive(Deserialize)]
        struct LookColors {
            window: Option<String>,
            content: Option<String>,
            card: Option<String>,
            text: Option<String>,
            text_secondary: Option<String>,
            text_tertiary: Option<String>,
            border: Option<String>,
            divider: Option<String>,
            hover: Option<String>,
            pressed: Option<String>,
            selection: Option<String>,
            accent: Option<String>,
            accent_text: Option<String>,
            danger: Option<String>,
        }

        let doc: LookDoc = serde_json::from_str(json_str).ok()?;
        let theme_lc = doc.theme.as_deref().unwrap_or("dark").to_lowercase();
        let is_oled = theme_lc == "black" || theme_lc.contains("oled");
        let is_light_declared = theme_lc == "light";
        let mut p = if is_oled {
            Self::oled_black()
        } else if is_light_declared {
            Self::light_fallback()
        } else {
            Self::sage_dark()
        };
        p.glass = HyperGlassParams::load_from_rustyfiles();
        if let Some(f) = doc.font {
            if !f.trim().is_empty() {
                p.font_name = f;
            }
        }
        if let Some(tp) = doc.text_percent {
            p.text_scale = (tp / 100.0).clamp(0.85, 1.25);
        }
        if !is_oled {
            if let Some(ref mat) = doc.material {
                let m = mat.to_lowercase();
                if m.contains("hyperglass") || m.contains("glass") {
                    p.is_glass = true;
                }
            }
            if let Some(g) = doc.glass {
                p.is_glass = true;
                if let Some(v) = g.frost {
                    p.glass.frost = (v / 100.0).clamp(0.0, 1.0);
                }
                if let Some(v) = g.tint {
                    p.glass.tint = (v / 100.0).clamp(0.0, 1.5);
                }
                if let Some(v) = g.refraction {
                    p.glass.refraction = (v / 100.0).clamp(0.0, 1.5);
                }
                if let Some(v) = g.saturation {
                    p.glass.saturation = (v / 100.0).clamp(0.2, 2.0);
                }
                if let Some(v) = g.surface {
                    p.glass.surface = (v / 100.0).clamp(0.0, 1.5);
                }
            }
        }
        if let Some(hex) = doc.accent.as_deref().and_then(ColorRgba::from_hex) {
            p.accent = hex;
        }
        if let Some(c) = doc.colors {
            if let Some(v) = c.window.as_deref().and_then(ColorRgba::from_hex) {
                p.window = v.with_alpha(248);
                p.dock_bg = v.with_alpha(240);
                p.card_muted = ColorRgba::rgba(
                    v.r.saturating_add(4),
                    v.g.saturating_add(4),
                    v.b.saturating_add(4),
                    255,
                );
            }
            if let Some(v) = c.content.as_deref().and_then(ColorRgba::from_hex) {
                p.content = v.with_alpha(250);
            }
            if let Some(v) = c.card.as_deref().and_then(ColorRgba::from_hex) {
                p.card = v;
            }
            if let Some(v) = c.text.as_deref().and_then(ColorRgba::from_hex) {
                p.text = v;
            }
            if let Some(v) = c.text_secondary.as_deref().and_then(ColorRgba::from_hex) {
                p.text_secondary = v;
            }
            if let Some(v) = c.text_tertiary.as_deref().and_then(ColorRgba::from_hex) {
                p.text_tertiary = v;
            }
            if let Some(v) = c.border.as_deref().and_then(ColorRgba::from_hex) {
                p.border = v;
            }
            if let Some(v) = c.divider.as_deref().and_then(ColorRgba::from_hex) {
                p.divider = v;
            }
            if let Some(v) = c.hover.as_deref().and_then(ColorRgba::from_hex) {
                p.hover = v;
            }
            if let Some(v) = c.pressed.as_deref().and_then(ColorRgba::from_hex) {
                p.pressed = v;
            }
            if let Some(v) = c.selection.as_deref().and_then(ColorRgba::from_hex) {
                p.selection = v;
            }
            if let Some(v) = c.accent.as_deref().and_then(ColorRgba::from_hex) {
                p.accent = v;
            }
            if let Some(v) = c.accent_text.as_deref().and_then(ColorRgba::from_hex) {
                p.accent_text = v;
            }
            if let Some(v) = c.danger.as_deref().and_then(ColorRgba::from_hex) {
                p.danger = v;
            }
        }
        if p.is_glass {
            let is_light = is_light_declared
                || (0.299 * p.window.r as f32
                    + 0.587 * p.window.g as f32
                    + 0.114 * p.window.b as f32)
                    / 255.0
                    > 0.55;
            Self::apply_glass_surface_overrides(&mut p, is_light);
        }
        Some(p)
    }

    pub fn battery_color(&self, pct: Option<u8>, state: crate::PowerState) -> ColorRgba {
        match state {
            crate::PowerState::Disconnected => ColorRgba::rgb(0x66, 0x75, 0x6A),
            crate::PowerState::Sleeping => ColorRgba::rgb(0x8E, 0x9E, 0x91),
            crate::PowerState::Charging => self.charging,
            crate::PowerState::Active => match pct {
                Some(p) if p <= 20 => self.danger,
                Some(p) if p <= 49 => self.warning,
                Some(_) => self.accent,
                None => self.accent.with_alpha(190),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_rustyfiles_look_json() {
        let sample = r##"{
            "accent": "#6FCF97",
            "font": "Segoe UI Variable Text",
            "text_percent": 100,
            "colors": {
                "window": "#1A201C",
                "content": "#151A17",
                "card": "#232B25",
                "text": "#E4EDE6",
                "border": "#CFE8D426",
                "hover": "#CFE8D412",
                "pressed": "#CFE8D422",
                "selection": "#6FCF973D",
                "accent": "#6FCF97",
                "accent_text": "#06241A",
                "danger": "#FF7A7A"
            }
        }"##;
        let pal = ThemePalette::parse_rustyfiles_look_json(sample).unwrap();
        assert_eq!(pal.accent, ColorRgba::rgb(0x6F, 0xCF, 0x97));
        assert_eq!(pal.card, ColorRgba::rgb(0x23, 0x2B, 0x25));
        assert_eq!(pal.border, ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x26));
        assert_eq!(pal.hover, ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x12));
        assert_eq!(pal.pressed, ColorRgba::rgba(0xCF, 0xE8, 0xD4, 0x22));
        assert_eq!(pal.selection, ColorRgba::rgba(0x6F, 0xCF, 0x97, 0x3D));
        assert!((pal.text_scale - 1.0).abs() < 1e-4);
        assert!(!pal.is_glass);

        let glass_sample = r##"{
            "theme": "dark",
            "material": "glass",
            "glass": { "frost": 52, "tint": 50, "refraction": 67, "saturation": 80, "surface": 50 },
            "accent": "#6FCF97",
            "colors": { "window": "#1A201C" }
        }"##;
        let gp = ThemePalette::parse_rustyfiles_look_json(glass_sample).unwrap();
        assert!(gp.is_glass);
        assert!(gp.card.a < 50);
        assert!((gp.glass.frost - 0.52).abs() < 1e-4);
        assert!((gp.glass.refraction - 0.67).abs() < 1e-4);

        let oled_sample = r##"{
            "theme": "black",
            "material": "glass",
            "glass": { "frost": 50 },
            "colors": { "window": "#000000" }
        }"##;
        let op = ThemePalette::parse_rustyfiles_look_json(oled_sample).unwrap();
        assert!(!op.is_glass);

        let light_sample = r##"{
            "theme": "light",
            "material": "glass",
            "glass": { "frost": 50, "surface": 60 },
            "colors": { "window": "#F5F7F6" }
        }"##;
        let lp = ThemePalette::parse_rustyfiles_look_json(light_sample).unwrap();
        assert!(lp.is_glass);
        assert!(lp.text.r < 60, "light glass must keep dark readable text");

        let mut cfg = AppConfig::default();
        cfg.theme_mode = ThemeMode::HyperGlass;
        cfg.hyperglass.surface = 50;
        let cp = ThemePalette::for_config(&cfg);
        assert!(cp.is_glass);
        assert_eq!(cp.card.a, 9);
    }
}
