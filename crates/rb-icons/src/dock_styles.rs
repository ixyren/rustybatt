use crate::canvas::{css_px_scale, Canvas, FontSet, RectF};
use crate::icons::{draw_device_icon, draw_icon, IconKind};
use rb_core::{ColorRgba, PowerState, ThemePalette, TrayStyle, WirelessDevice};
use tiny_skia::Pixmap;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Renders the floating RustyBatt Dock Island pill matching RustyFiles's 24px rounded dock style.
#[allow(clippy::too_many_arguments)]
pub fn render_dock_island(
    devices: &[&WirelessDevice],
    style: TrayStyle,
    theme: &ThemePalette,
    dock_height: u32,
    dpi_scale: f32,
    flyout_open: bool,
    hovered: bool,
    transparent_host: bool,
) -> Canvas {
    let fonts = FontSet::system();
    let h = dock_height.clamp(30, 64);
    let thin = h < 40;
    let s = (h as f32 / 48.0).clamp(0.72, 1.15);
    let pad_x = if transparent_host { (6.0 * s).round() } else { (8.0 * s).round() };
    let gap = (6.0 * s).round();

    if devices.is_empty() {
        let w = (h as f32).max(40.0).round() as u32;
        let mut c = Canvas::new(w, h);
        let radius = (h as f32 * 0.5).min(theme.glass.dock_corner_radius * dpi_scale);
        let rect = RectF::new(1.0, 1.0, w as f32 - 2.0, h as f32 - 2.0);
        if transparent_host {
            if flyout_open {
                let hr = RectF::new(4.0, 6.0 * s, w as f32 - 8.0, h as f32 - 12.0 * s);
                c.fill_round_rect(hr, 8.0 * s, theme.selection.with_alpha(46));
                c.stroke_round_rect(hr, 8.0 * s, 1.0, theme.accent.with_alpha(180));
            } else if hovered {
                let hr = RectF::new(4.0, 6.0 * s, w as f32 - 8.0, h as f32 - 12.0 * s);
                c.fill_round_rect(hr, 8.0 * s, theme.hover);
            }
        } else {
            c.fill_round_rect(rect, radius, theme.dock_bg);
            c.stroke_round_rect(rect, radius, 1.0, if flyout_open { theme.accent } else { theme.border });
        }
        let isz = (18.0 * s).round();
        draw_icon(
            &mut c.pixmap,
            IconKind::Logo,
            ((w as f32 - isz) * 0.5).round(),
            ((h as f32 - isz) * 0.5).round(),
            isz,
            theme.accent,
        );
        return c;
    }

    let font_sz = if thin { 11.0 * s } else { 12.2 * s };
    let mut item_widths: Vec<f32> = Vec::with_capacity(devices.len());
    for d in devices {
        let is_disc = d.state == PowerState::Disconnected;
        let no_report_connected = d.battery_pct.is_none() && !is_disc;
        let w = match style {
            TrayStyle::Capsule => {
                // Symmetric padding: [8px] [17px icon] [gap] [pct / 7px dot / "—"] [8px]
                let icon_sz = 17.0 * s;
                let (inner_gap, right_w) = if no_report_connected {
                    (6.0 * s, 7.0 * s)
                } else {
                    let pct_str = match d.battery_pct {
                        Some(p) => format!("{p}%"),
                        None => "—".to_string(),
                    };
                    let tw = c_measure(fonts, &pct_str, font_sz, true);
                    let bolt = if d.state == PowerState::Charging { 10.5 * s } else { 0.0 };
                    (5.0 * s, tw + bolt)
                };
                (8.0 * s + icon_sz + inner_gap + right_w + 8.0 * s).ceil()
            }
            TrayStyle::Ring => (34.0 * s).ceil(),
            TrayStyle::Pill => {
                let icon_sz = 16.0 * s;
                let (inner_gap, right_w) = if no_report_connected {
                    (6.0 * s, 6.5 * s)
                } else {
                    let num_str = match d.battery_pct {
                        Some(p) => format!("{p}"),
                        None => "—".to_string(),
                    };
                    (5.0 * s, c_measure(fonts, &num_str, font_sz, true))
                };
                (8.0 * s + icon_sz + inner_gap + right_w + 8.0 * s).ceil()
            }
            TrayStyle::Compact => (30.0 * s).ceil(),
        };
        item_widths.push(w);
    }

    let total_items_w: f32 = item_widths.iter().sum();
    let total_gaps = (devices.len().saturating_sub(1) as f32) * gap;
    let total_w = (pad_x * 2.0 + total_items_w + total_gaps).ceil().max(h as f32) as u32;

    let mut c = Canvas::new(total_w, h);
    let radius = (h as f32 * 0.5).min(theme.glass.dock_corner_radius * dpi_scale);
    let bg_rect = RectF::new(1.0, 1.0, total_w as f32 - 2.0, h as f32 - 2.0);
    if transparent_host {
        if flyout_open {
            let hr = RectF::new(2.0, 5.0 * s, total_w as f32 - 4.0, h as f32 - 10.0 * s);
            c.fill_round_rect(hr, 8.0 * s, theme.selection.with_alpha(40));
            c.stroke_round_rect(hr, 8.0 * s, 1.0, theme.accent.with_alpha(180));
        } else if hovered {
            let hr = RectF::new(2.0, 5.0 * s, total_w as f32 - 4.0, h as f32 - 10.0 * s);
            c.fill_round_rect(hr, 8.0 * s, theme.hover);
        }
    } else {
        let bg_col = if hovered {
            ColorRgba::rgba(
                theme.dock_bg.r.saturating_add(10),
                theme.dock_bg.g.saturating_add(10),
                theme.dock_bg.b.saturating_add(10),
                theme.dock_bg.a,
            )
        } else {
            theme.dock_bg
        };
        c.fill_round_rect(bg_rect, radius, bg_col);
        let border_col = if flyout_open { theme.accent } else { theme.border };
        c.stroke_round_rect(bg_rect, radius, if flyout_open { 1.25 } else { 1.0 }, border_col);
    }

    let cy = h as f32 * 0.5;
    let mut cur_x = pad_x;
    for (idx, d) in devices.iter().enumerate() {
        let iw = item_widths[idx];
        let is_disc = d.state == PowerState::Disconnected;
        let no_report_connected = d.battery_pct.is_none() && !is_disc;
        let col = theme.battery_color(d.battery_pct, d.state);
        let pct_f = d.battery_pct.unwrap_or(0) as f32 / 100.0;
        let alpha_mul = if is_disc {
            112
        } else if d.state == PowerState::Sleeping {
            205
        } else {
            255
        };
        let fg = theme.text.with_alpha(alpha_mul);
        let col_a = col.with_alpha(alpha_mul);
        let white_a = ColorRgba::rgba(255, 255, 255, alpha_mul);

        match style {
            TrayStyle::Capsule => {
                // Clean soft chip (no double borders) + sleek 2.5px bottom battery bar
                let chip_h = (30.0 * s).min(h as f32 - 8.0);
                let chip_y = cy - chip_h * 0.5;
                let chip_r = RectF::new(cur_x, chip_y, iw, chip_h);
                let chip_rad = 8.0 * s;
                let chip_bg = if is_disc {
                    theme.hover.with_alpha(10)
                } else {
                    theme.hover
                };
                c.fill_round_rect(chip_r, chip_rad, chip_bg);

                if let Some(mask) = c.make_clip_mask(chip_r, chip_rad) {
                    let bar_h = (2.5 * s).max(2.0);
                    let bar_y = chip_y + chip_h - bar_h;
                    c.fill_round_rect_masked(
                        RectF::new(cur_x, bar_y, iw, bar_h),
                        0.0,
                        theme.divider.with_alpha(if is_disc { 12 } else { 24 }),
                        Some(&mask),
                    );
                    if no_report_connected {
                        c.fill_round_rect_masked(
                            RectF::new(cur_x, bar_y, iw, bar_h),
                            0.0,
                            white_a.with_alpha(200),
                            Some(&mask),
                        );
                    } else if !is_disc && d.battery_pct.is_some() {
                        c.fill_round_rect_masked(
                            RectF::new(cur_x, bar_y, (iw * pct_f).max(4.0), bar_h),
                            0.0,
                            col_a,
                            Some(&mask),
                        );
                    }
                }

                let icon_sz = 17.0 * s;
                let icon_x = cur_x + 8.0 * s;
                draw_device_icon(
                    &mut c.pixmap,
                    d.effective_kind(),
                    icon_x,
                    cy - icon_sz * 0.5,
                    icon_sz,
                    if no_report_connected {
                        white_a
                    } else if is_disc {
                        fg
                    } else {
                        col_a
                    },
                );

                if no_report_connected {
                    let dot_r = 3.5 * s;
                    let dot_cx = icon_x + icon_sz + 6.0 * s + dot_r;
                    c.draw_circle(dot_cx, cy, dot_r, white_a);
                } else {
                    let rx = icon_x + icon_sz + 5.0 * s;
                    let pct_str = match d.battery_pct {
                        Some(p) => format!("{p}%"),
                        None => "—".to_string(),
                    };
                    c.draw_text_vcenter(&pct_str, rx, chip_y, chip_h - 1.5 * s, font_sz, fg, &c.fonts.semibold, None);
                    if d.state == PowerState::Charging {
                        let tw = c.measure_text(&pct_str, font_sz, &c.fonts.semibold);
                        draw_icon(
                            &mut c.pixmap,
                            IconKind::Bolt,
                            rx + tw + 1.0,
                            cy - 5.0 * s,
                            10.0 * s,
                            theme.charging,
                        );
                    }
                }
            }
            TrayStyle::Ring => {
                let cx = cur_x + iw * 0.5;
                let r = (13.5 * s).min(h as f32 * 0.36);
                c.draw_circle(cx, cy, r, ColorRgba::rgba(0, 0, 0, if is_disc { 28 } else { 42 }));
                c.draw_arc(
                    cx,
                    cy,
                    r,
                    0.0,
                    360.0,
                    2.4 * s,
                    theme.border.with_alpha(if is_disc { 26 } else { 42 }),
                );
                if no_report_connected {
                    c.draw_arc(cx, cy, r, -90.0, 360.0, 2.4 * s, white_a);
                } else if !is_disc && d.battery_pct.is_some() {
                    c.draw_arc(cx, cy, r, -90.0, 360.0 * pct_f, 2.4 * s, col_a);
                }
                let isz = 15.0 * s;
                draw_device_icon(
                    &mut c.pixmap,
                    d.effective_kind(),
                    cx - isz * 0.5,
                    cy - isz * 0.5,
                    isz,
                    fg,
                );
            }
            TrayStyle::Pill => {
                let ph = (28.0 * s).min(h as f32 - 8.0);
                let py = cy - ph * 0.5;
                let pr = RectF::new(cur_x, py, iw, ph);
                let p_rad = ph * 0.5;
                c.fill_round_rect(pr, p_rad, if is_disc { theme.hover.with_alpha(10) } else { theme.hover });
                if !is_disc && d.battery_pct.is_some() {
                    let fw = ((iw - 2.0) * pct_f).max(4.0);
                    if let Some(mask) = c.make_clip_mask(pr, p_rad) {
                        c.fill_round_rect_masked(
                            RectF::new(cur_x, py, fw, ph),
                            0.0,
                            col.with_alpha(52),
                            Some(&mask),
                        );
                    }
                }
                let pill_border = if no_report_connected {
                    white_a.with_alpha(150)
                } else {
                    col_a.with_alpha(115)
                };
                c.stroke_round_rect(pr, p_rad, 1.15, pill_border);
                let isz = 16.0 * s;
                let icon_x = cur_x + 8.0 * s;
                draw_device_icon(
                    &mut c.pixmap,
                    d.effective_kind(),
                    icon_x,
                    cy - isz * 0.5,
                    isz,
                    fg,
                );
                if no_report_connected {
                    let dot_r = 3.25 * s;
                    c.draw_circle(icon_x + isz + 6.0 * s + dot_r, cy, dot_r, white_a);
                } else {
                    let num_str = match d.battery_pct {
                        Some(p) => format!("{p}"),
                        None => "—".to_string(),
                    };
                    c.draw_text_vcenter(
                        &num_str,
                        icon_x + isz + 5.0 * s,
                        py,
                        ph,
                        font_sz,
                        fg,
                        &c.fonts.semibold,
                        None,
                    );
                }
            }
            TrayStyle::Compact => {
                let isz = 17.0 * s;
                let ix = cur_x + (iw - isz) * 0.5;
                let iy = cy - 11.5 * s;
                draw_device_icon(&mut c.pixmap, d.effective_kind(), ix, iy, isz, fg);
                let bar_w = (18.0 * s).min(iw - 6.0 * s);
                let bar_h = (3.0 * s).max(2.5);
                let bar_x = cur_x + (iw - bar_w) * 0.5;
                let bar_y = cy + 8.5 * s;
                c.fill_round_rect(
                    RectF::new(bar_x, bar_y, bar_w, bar_h),
                    bar_h * 0.5,
                    theme.border.with_alpha(if is_disc { 22 } else { 40 }),
                );
                if no_report_connected {
                    c.fill_round_rect(RectF::new(bar_x, bar_y, bar_w, bar_h), bar_h * 0.5, white_a);
                } else if !is_disc && d.battery_pct.is_some() {
                    let fw = (bar_w * pct_f).max(bar_h);
                    c.fill_round_rect(RectF::new(bar_x, bar_y, fw, bar_h), bar_h * 0.5, col_a);
                }
            }
        }

        cur_x += iw + gap;
    }

    c
}

fn c_measure(fonts: &FontSet, text: &str, size: f32, bold: bool) -> f32 {
    use ab_glyph::{Font, ScaleFont};
    let font = if bold { &fonts.bold } else { &fonts.regular };
    let scaled = font.as_scaled(css_px_scale(font, size));
    text.chars().map(|ch| scaled.h_advance(scaled.glyph_id(ch))).sum()
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use rb_core::{DeviceKind, TransportKind};

    #[test]
    fn renders_all_four_dock_styles_preview_png() {
        let mk = |id: &str, name: &str, kind: DeviceKind, pct: Option<u8>, state: PowerState| WirelessDevice {
            id: id.into(),
            detected_name: name.into(),
            alias: None,
            kind,
            custom_kind: None,
            transport: TransportKind::Wireless24G,
            battery_pct: pct,
            state,
            last_seen_unix: 1000,
            show_in_dock: true,
            samples: Vec::new(),
            discharge_rate_pct_per_hr: None,
            vid: None,
            pid: None,
        };
        let mouse = mk("m1", "VXE NordicMouse 1K", DeviceKind::Mouse, Some(90), PowerState::Sleeping);
        let kb = mk("k1", "Microdia Teclado", DeviceKind::Keyboard, None, PowerState::Active);
        let pad = mk("g1", "GameSir G7 Pro", DeviceKind::Gamepad, Some(100), PowerState::Disconnected);
        let chg = mk("h1", "HyperX Cloud", DeviceKind::Headset, Some(42), PowerState::Charging);
        let refs: Vec<&WirelessDevice> = vec![&kb, &mouse, &pad, &chg];

        let theme = ThemePalette::hyper_glass();
        let styles = [
            ("Capsula", TrayStyle::Capsule),
            ("Anillos", TrayStyle::Ring),
            ("Pildoras", TrayStyle::Pill),
            ("Compacto", TrayStyle::Compact),
        ];

        let out_w = 520u32;
        let row_h = 60u32;
        let out_h = row_h * styles.len() as u32 + 12;
        let mut sheet = Canvas::new(out_w, out_h);
        sheet.fill_round_rect(RectF::new(0.0, 0.0, out_w as f32, out_h as f32), 0.0, ColorRgba::rgb(10, 18, 16));

        for (i, (label, st)) in styles.iter().enumerate() {
            let y_top = 6 + i as u32 * row_h;
            sheet.fill_round_rect(
                RectF::new(12.0, (y_top + 6) as f32, (out_w - 24) as f32, 48.0),
                10.0,
                ColorRgba::rgba(18, 28, 25, 235),
            );
            sheet.stroke_round_rect(
                RectF::new(12.0, (y_top + 6) as f32, (out_w - 24) as f32, 48.0),
                10.0,
                1.0,
                ColorRgba::rgba(255, 255, 255, 18),
            );
            sheet.draw_text_vcenter(
                label,
                26.0,
                (y_top + 6) as f32,
                48.0,
                13.0,
                theme.text_secondary,
                &sheet.fonts.semibold,
                None,
            );
            let island = render_dock_island(&refs, *st, &theme, 48, 1.0, false, false, true);
            let iw = island.width();
            let ih = island.height();
            let ix = out_w - 28 - iw;
            let iy = y_top + 6 + (48 - ih) / 2;
            let src = island.pixmap.data();
            let dst = sheet.pixmap.data_mut();
            for ry in 0..ih {
                for rx in 0..iw {
                    let si = ((ry * iw + rx) * 4) as usize;
                    let di = (((iy + ry) * out_w + (ix + rx)) * 4) as usize;
                    let sa = src[si + 3] as f32 / 255.0;
                    let inv = 1.0 - sa;
                    dst[di] = (src[si] as f32 + dst[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                    dst[di + 1] = (src[si + 1] as f32 + dst[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                    dst[di + 2] = (src[si + 2] as f32 + dst[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                    dst[di + 3] = 255;
                }
            }
        }

        let path = std::env::temp_dir().join("rustybatt_preview_dock_styles.png");
        let f = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), out_w, out_h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(sheet.pixmap.data()).unwrap();
    }
}

/// Renders a crisp 32×32 Win32 HICON for fallback system tray icon usage.
pub fn render_tray_hicon(lowest_pct: Option<u8>, theme: &ThemePalette) -> Option<HICON> {
    let mut c = Canvas::new(32, 32);
    let col = match lowest_pct {
        Some(p) if p <= 20 => theme.danger,
        Some(p) if p <= 49 => theme.warning,
        _ => theme.accent,
    };
    c.fill_round_rect(RectF::new(2.0, 2.0, 28.0, 28.0), 8.0, theme.window);
    c.stroke_round_rect(RectF::new(2.0, 2.0, 28.0, 28.0), 8.0, 1.5, col.with_alpha(150));
    draw_icon(&mut c.pixmap, IconKind::Logo, 6.0, 6.0, 20.0, col);
    create_hicon_from_pixmap(&c.pixmap)
}

pub fn create_hicon_from_pixmap(pixmap: &Pixmap) -> Option<HICON> {
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm_color: HBITMAP = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(hbm_color);
            return None;
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        let src = pixmap.data();
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
        let mask_stride = ((w + 15) / 16) * 2;
        let mask_bytes = vec![0u8; (mask_stride * h) as usize];
        let hbm_mask = CreateBitmap(w, h, 1, 1, Some(mask_bytes.as_ptr() as *const _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        hicon
    }
}
