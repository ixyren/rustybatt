use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use rb_core::ColorRgba;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::sync::OnceLock;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask as ClipMask, Paint, PathBuilder, Pixmap, Stroke,
    Transform,
};

struct CachedGlyph {
    min_x: i32,
    min_y: i32,
    w: usize,
    h: usize,
    alpha: Vec<u8>,
}

thread_local! {
    static GLYPH_CACHE: RefCell<HashMap<(usize, char, u32), CachedGlyph>> =
        RefCell::new(HashMap::with_capacity(256));
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn intersect(&self, other: RectF) -> RectF {
        let x1 = self.x.max(other.x);
        let y1 = self.y.max(other.y);
        let x2 = (self.x + self.w).min(other.x + other.w);
        let y2 = (self.y + self.h).min(other.y + other.h);
        RectF::new(x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0))
    }
}

pub struct FontSet {
    pub regular: FontArc,
    pub semibold: FontArc,
    pub bold: FontArc,
}

impl FontSet {
    pub fn system() -> &'static FontSet {
        static FONTS: OnceLock<FontSet> = OnceLock::new();
        FONTS.get_or_init(|| {
            let load_first = |paths: &[&str]| -> FontArc {
                for p in paths {
                    if let Ok(bytes) = fs::read(p) {
                        if let Ok(f) = FontArc::try_from_vec(bytes) {
                            return f;
                        }
                    }
                }
                panic!("No system Segoe UI font found under C:\\Windows\\Fonts");
            };
            let regular = load_first(&[
                r"C:\Windows\Fonts\SegUIVar.ttf",
                r"C:\Windows\Fonts\segoeui.ttf",
                r"C:\Windows\Fonts\calibri.ttf",
                r"C:\Windows\Fonts\tahoma.ttf",
                r"C:\Windows\Fonts\arial.ttf",
            ]);
            let semibold = load_first(&[
                r"C:\Windows\Fonts\seguisb.ttf",
                r"C:\Windows\Fonts\segoeuib.ttf",
                r"C:\Windows\Fonts\segoeui.ttf",
            ]);
            let bold = load_first(&[
                r"C:\Windows\Fonts\segoeuib.ttf",
                r"C:\Windows\Fonts\seguisb.ttf",
                r"C:\Windows\Fonts\arialbd.ttf",
            ]);
            FontSet {
                regular,
                semibold,
                bold,
            }
        })
    }
}

/// Converts a CSS pixel font size (matching browser/DirectWrite em height) into `ab_glyph::PxScale`.
/// For Segoe UI (`height_unscaled / units_per_em ≈ 1.33`), `PxScale::from(px)` renders ~25-33% too small.
pub fn css_px_scale(font: &FontArc, css_px: f32) -> PxScale {
    let upm = font.units_per_em().unwrap_or(2048.0).max(1.0);
    let ratio = (font.height_unscaled() / upm).clamp(1.0, 1.8);
    PxScale::from(css_px * ratio)
}

pub fn to_skia_color(c: ColorRgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.clamp(0.0, (w.min(h)) * 0.5);
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub struct Canvas {
    pub pixmap: Pixmap,
    pub fonts: &'static FontSet,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            pixmap: Pixmap::new(w, h).expect("pixmap allocation"),
            fonts: FontSet::system(),
        }
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    pub fn fill_round_rect(&mut self, r: RectF, radius: f32, color: ColorRgba) {
        self.fill_round_rect_masked(r, radius, color, None);
    }

    pub fn fill_round_rect_masked(
        &mut self,
        r: RectF,
        radius: f32,
        color: ColorRgba,
        mask: Option<&ClipMask>,
    ) {
        if color.a == 0 {
            return;
        }
        let Some(path) = rounded_rect_path(r.x, r.y, r.w, r.h, radius) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), mask);
    }

    pub fn stroke_round_rect(&mut self, r: RectF, radius: f32, stroke_w: f32, color: ColorRgba) {
        self.stroke_round_rect_masked(r, radius, stroke_w, color, None);
    }

    pub fn stroke_round_rect_masked(
        &mut self,
        r: RectF,
        radius: f32,
        stroke_w: f32,
        color: ColorRgba,
        mask: Option<&ClipMask>,
    ) {
        if color.a == 0 || stroke_w <= 0.0 {
            return;
        }
        let Some(path) = rounded_rect_path(r.x, r.y, r.w, r.h, radius) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
    }

    pub fn draw_drop_shadow(&mut self, r: RectF, radius: f32, spread: f32, alpha_max: u8) {
        let steps = 3;
        for i in (1..=steps).rev() {
            let t = i as f32 / steps as f32;
            let expand = spread * t;
            let a = ((alpha_max as f32) * (1.0 - t * 0.72) / (steps as f32 * 0.55))
                .clamp(0.0, 255.0) as u8;
            let sr = RectF::new(
                r.x - expand,
                r.y - expand + 2.0 * t,
                r.w + expand * 2.0,
                r.h + expand * 2.0,
            );
            self.fill_round_rect(sr, radius + expand * 0.65, ColorRgba::rgba(0, 0, 0, a));
        }
    }

    pub fn make_clip_mask(&self, r: RectF, radius: f32) -> Option<ClipMask> {
        let mut mask = ClipMask::new(self.width(), self.height())?;
        let path = rounded_rect_path(r.x, r.y, r.w, r.h, radius)?;
        mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
        Some(mask)
    }

    pub fn draw_circle(&mut self, cx: f32, cy: f32, radius: f32, color: ColorRgba) {
        self.draw_circle_masked(cx, cy, radius, color, None);
    }

    pub fn draw_circle_masked(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: ColorRgba,
        mask: Option<&ClipMask>,
    ) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, radius);
        let Some(path) = pb.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), mask);
    }

    pub fn draw_arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        stroke_w: f32,
        color: ColorRgba,
    ) {
        if sweep_deg.abs() < 0.5 || color.a == 0 {
            return;
        }
        let segs = ((sweep_deg.abs() / 6.0).ceil() as usize).clamp(4, 96);
        let mut pb = PathBuilder::new();
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let rad = (start_deg + sweep_deg * t).to_radians();
            let px = cx + rad.cos() * radius;
            let py = cy + rad.sin() * radius;
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        let Some(path) = pb.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn draw_sparkline(
        &mut self,
        r: RectF,
        values: &[u8],
        color: ColorRgba,
        stroke_w: f32,
        progress: f32,
        mask: Option<&ClipMask>,
    ) {
        if values.len() < 2 || progress <= 0.01 {
            return;
        }
        let pts: Vec<(f32, f32)> = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let u = i as f32 / (values.len() - 1) as f32;
                let x = r.x + u * r.w;
                let norm = (*v as f32 / 100.0).clamp(0.0, 1.0);
                let y = r.y + r.h - norm * (r.h - stroke_w * 2.0) - stroke_w;
                (x, y)
            })
            .collect();

        let mut total_len = 0.0f32;
        for w in pts.windows(2) {
            total_len += ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        }
        let target_len = total_len * progress.clamp(0.0, 1.0);

        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        let mut acc = 0.0f32;
        let mut end_pt = pts[0];
        for w in pts.windows(2) {
            let seg = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
            if acc + seg <= target_len {
                pb.line_to(w[1].0, w[1].1);
                acc += seg;
                end_pt = w[1];
            } else {
                let remain = (target_len - acc).max(0.0);
                let t = if seg > 0.001 { remain / seg } else { 0.0 };
                let ex = w[0].0 + (w[1].0 - w[0].0) * t;
                let ey = w[0].1 + (w[1].1 - w[0].1) * t;
                pb.line_to(ex, ey);
                end_pt = (ex, ey);
                break;
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(to_skia_color(color));
            paint.anti_alias = true;
            let stroke = Stroke {
                width: stroke_w,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            self.pixmap
                .stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
        }
        if progress > 0.92 {
            self.draw_circle_masked(end_pt.0, end_pt.1, stroke_w * 1.35, color, mask);
        }
    }

    pub fn measure_text(&self, text: &str, px_size: f32, font: &FontArc) -> f32 {
        let scaled = font.as_scaled(css_px_scale(font, px_size));
        let mut w = 0.0f32;
        let mut prev = None;
        for ch in text.chars() {
            let gid = scaled.glyph_id(ch);
            if let Some(p) = prev {
                w += scaled.kern(p, gid);
            }
            w += scaled.h_advance(gid);
            prev = Some(gid);
        }
        w
    }

    pub fn truncate_text(&self, text: &str, px_size: f32, max_w: f32, font: &FontArc) -> String {
        if self.measure_text(text, px_size, font) <= max_w {
            return text.to_string();
        }
        let ell = "…";
        let ell_w = self.measure_text(ell, px_size, font);
        let mut out = String::new();
        for ch in text.chars() {
            let candidate = format!("{out}{ch}");
            if self.measure_text(&candidate, px_size, font) + ell_w > max_w {
                break;
            }
            out.push(ch);
        }
        out.push_str(ell);
        out
    }

    /// Draws UTF-8 text where `baseline_y` is the vertical baseline coordinate.
    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        baseline_y: f32,
        px_size: f32,
        color: ColorRgba,
        font: &FontArc,
    ) {
        self.draw_text_clipped(text, x, baseline_y, px_size, color, font, None);
    }

    /// Draws UTF-8 text optically centered inside `[y_top, y_top + height]` using cap height
    /// so digits (`90%`, `100%`) and uppercase labels align dead-center next to icons.
    pub fn draw_text_vcenter(
        &mut self,
        text: &str,
        x: f32,
        y_top: f32,
        height: f32,
        px_size: f32,
        color: ColorRgba,
        font: &FontArc,
        clip: Option<RectF>,
    ) {
        let cap_h = px_size * 0.715;
        let baseline_y = y_top + (height + cap_h) * 0.5;
        self.draw_text_clipped(text, x, baseline_y, px_size, color, font, clip);
    }

    pub fn draw_text_clipped(
        &mut self,
        text: &str,
        x: f32,
        baseline_y: f32,
        px_size: f32,
        color: ColorRgba,
        font: &FontArc,
        clip: Option<RectF>,
    ) {
        if text.is_empty() || color.a == 0 {
            return;
        }
        let pw = self.width() as i32;
        let ph = self.height() as i32;
        let data = self.pixmap.data_mut();
        let px_scale = css_px_scale(font, px_size);
        let scaled = font.as_scaled(px_scale);
        let font_key = font as *const FontArc as usize;
        let size_key = (px_size * 4.0).round() as u32;
        let base_by = baseline_y.round() as i32;

        let cr_val = color.r as u32;
        let cg_val = color.g as u32;
        let cb_val = color.b as u32;
        let ca_val = color.a as u32;

        let clip_bounds = clip.map(|c| {
            (
                c.x.floor() as i32,
                c.y.floor() as i32,
                (c.x + c.w).ceil() as i32,
                (c.y + c.h).ceil() as i32,
            )
        });

        let mut cursor_x = x;
        let mut prev = None;
        GLYPH_CACHE.with(|cache_cell| {
            let mut cache = cache_cell.borrow_mut();
            if cache.len() > 1024 {
                cache.clear();
            }
            for ch in text.chars() {
                let gid = scaled.glyph_id(ch);
                if let Some(p) = prev {
                    cursor_x += scaled.kern(p, gid);
                }
                let cx_int = cursor_x.round() as i32;
                let entry = cache.entry((font_key, ch, size_key)).or_insert_with(|| {
                    let glyph = gid.with_scale_and_position(px_scale, ab_glyph::point(0.0, 0.0));
                    if let Some(outlined) = font.outline_glyph(glyph) {
                        let b = outlined.px_bounds();
                        let gw = (b.width().ceil() as usize).max(1);
                        let gh = (b.height().ceil() as usize).max(1);
                        let mut alpha = vec![0u8; gw * gh];
                        outlined.draw(|gx, gy, cov| {
                            let idx = gy as usize * gw + gx as usize;
                            if idx < alpha.len() {
                                alpha[idx] = (cov.clamp(0.0, 1.0) * 255.0) as u8;
                            }
                        });
                        CachedGlyph {
                            min_x: b.min.x as i32,
                            min_y: b.min.y as i32,
                            w: gw,
                            h: gh,
                            alpha,
                        }
                    } else {
                        CachedGlyph {
                            min_x: 0,
                            min_y: 0,
                            w: 0,
                            h: 0,
                            alpha: Vec::new(),
                        }
                    }
                });

                let ox = cx_int + entry.min_x;
                let oy = base_by + entry.min_y;
                let (cl_x0, cl_y0, cl_x1, cl_y1) = clip_bounds.unwrap_or((0, 0, pw, ph));
                let min_x = ox.max(0).max(cl_x0);
                let min_y = oy.max(0).max(cl_y0);
                let max_x = (ox + entry.w as i32).min(pw).min(cl_x1);
                let max_y = (oy + entry.h as i32).min(ph).min(cl_y1);

                for py in min_y..max_y {
                    let gy = (py - oy) as usize;
                    let row_off = gy * entry.w;
                    let dst_row = (py * pw) as usize;
                    for px in min_x..max_x {
                        let gx = (px - ox) as usize;
                        let cov = entry.alpha[row_off + gx] as u32;
                        if cov == 0 {
                            continue;
                        }
                        let src_a = (ca_val * cov + 127) / 255;
                        if src_a == 0 {
                            continue;
                        }
                        let idx = (dst_row + px as usize) * 4;
                        let inv = 255 - src_a;
                        data[idx] = ((cr_val * src_a + data[idx] as u32 * inv + 127) / 255) as u8;
                        data[idx + 1] =
                            ((cg_val * src_a + data[idx + 1] as u32 * inv + 127) / 255) as u8;
                        data[idx + 2] =
                            ((cb_val * src_a + data[idx + 2] as u32 * inv + 127) / 255) as u8;
                        data[idx + 3] =
                            (src_a + (data[idx + 3] as u32 * inv + 127) / 255).min(255) as u8;
                    }
                }

                cursor_x += scaled.h_advance(gid);
                prev = Some(gid);
            }
        });
    }

    /// Converts premultiplied RGBA pixmap bytes into Win32 premultiplied BGRA bytes,
    /// multiplying by an optional global window opacity `global_alpha` (`0.0..=1.0`).
    pub fn to_premultiplied_bgra(&self, global_alpha: f32) -> Vec<u8> {
        let src = self.pixmap.data();
        let mut out = vec![0u8; src.len()];
        let ga = global_alpha.clamp(0.0, 1.0);
        if (ga - 1.0).abs() < 0.002 {
            for (d, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
        } else {
            for (d, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                d[0] = (s[2] as f32 * ga) as u8;
                d[1] = (s[1] as f32 * ga) as u8;
                d[2] = (s[0] as f32 * ga) as u8;
                d[3] = (s[3] as f32 * ga) as u8;
            }
        }
        out
    }
}
