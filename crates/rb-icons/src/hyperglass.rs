use crate::canvas::{Canvas, RectF};
use rb_core::ThemePalette;

/// Pre-captured desktop backdrop behind a window, with a fast 2x-downsampled separable box blur.
#[derive(Debug, Clone)]
pub struct BackdropImage {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub sharp_rgba: Vec<u8>,
    pub blur_w: u32,
    pub blur_h: u32,
    pub blur_rgba: Vec<u8>,
}

impl BackdropImage {
    pub fn from_rgba(
        origin_x: i32,
        origin_y: i32,
        width: u32,
        height: u32,
        sharp_rgba: Vec<u8>,
        frost_strength: f32,
    ) -> Self {
        let bw = (width / 2).max(1);
        let bh = (height / 2).max(1);
        let mut small = vec![0u8; (bw * bh * 4) as usize];

        for y in 0..bh {
            let sy0 = (y * 2).min(height.saturating_sub(1));
            let sy1 = (y * 2 + 1).min(height.saturating_sub(1));
            for x in 0..bw {
                let sx0 = (x * 2).min(width.saturating_sub(1));
                let sx1 = (x * 2 + 1).min(width.saturating_sub(1));
                let i00 = ((sy0 * width + sx0) * 4) as usize;
                let i10 = ((sy0 * width + sx1) * 4) as usize;
                let i01 = ((sy1 * width + sx0) * 4) as usize;
                let i11 = ((sy1 * width + sx1) * 4) as usize;
                let di = ((y * bw + x) * 4) as usize;
                for c in 0..4 {
                    small[di + c] = ((sharp_rgba[i00 + c] as u16
                        + sharp_rgba[i10 + c] as u16
                        + sharp_rgba[i01 + c] as u16
                        + sharp_rgba[i11 + c] as u16
                        + 2)
                        >> 2) as u8;
                }
            }
        }

        let radius = ((frost_strength.clamp(0.0, 1.0) * 11.0).round() as usize).clamp(1, 12);
        let mut tmp = vec![0u8; small.len()];
        let mut dst = vec![0u8; small.len()];
        // Two separable box-blur passes closely approximate a smooth Gaussian blur
        box_blur_h(&small, &mut tmp, bw as usize, bh as usize, radius);
        box_blur_v(&tmp, &mut dst, bw as usize, bh as usize, radius);
        box_blur_h(&dst, &mut tmp, bw as usize, bh as usize, radius);
        box_blur_v(&tmp, &mut dst, bw as usize, bh as usize, radius);

        Self {
            origin_x,
            origin_y,
            width,
            height,
            sharp_rgba,
            blur_w: bw,
            blur_h: bh,
            blur_rgba: dst,
        }
    }

    #[inline]
    fn sample_bilinear(buf: &[u8], w: u32, h: u32, u: f32, v: f32) -> (f32, f32, f32) {
        let fx = u.clamp(0.0, (w.saturating_sub(1)) as f32);
        let fy = v.clamp(0.0, (h.saturating_sub(1)) as f32);
        let x0 = fx.floor() as u32;
        let y0 = fy.floor() as u32;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let i00 = ((y0 * w + x0) * 4) as usize;
        let i10 = ((y0 * w + x1) * 4) as usize;
        let i01 = ((y1 * w + x0) * 4) as usize;
        let i11 = ((y1 * w + x1) * 4) as usize;

        let lerp = |a: u8, b: u8, t: f32| a as f32 + (b as f32 - a as f32) * t;
        let top_r = lerp(buf[i00], buf[i10], tx);
        let bot_r = lerp(buf[i01], buf[i11], tx);
        let top_g = lerp(buf[i00 + 1], buf[i10 + 1], tx);
        let bot_g = lerp(buf[i01 + 1], buf[i11 + 1], tx);
        let top_b = lerp(buf[i00 + 2], buf[i10 + 2], tx);
        let bot_b = lerp(buf[i01 + 2], buf[i11 + 2], tx);

        (
            top_r + (bot_r - top_r) * ty,
            top_g + (bot_g - top_g) * ty,
            top_b + (bot_b - top_b) * ty,
        )
    }
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 {
        return;
    }
    let diam = (r * 2 + 1) as f32;
    let inv = 1.0 / diam;
    for y in 0..h {
        let row = y * w;
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        for k in 0..=r * 2 {
            let sx = k.saturating_sub(r).min(w - 1);
            let idx = (row + sx) * 4;
            sr += src[idx] as u32;
            sg += src[idx + 1] as u32;
            sb += src[idx + 2] as u32;
        }
        for x in 0..w {
            let out_idx = (row + x) * 4;
            dst[out_idx] = (sr as f32 * inv) as u8;
            dst[out_idx + 1] = (sg as f32 * inv) as u8;
            dst[out_idx + 2] = (sb as f32 * inv) as u8;
            dst[out_idx + 3] = 255;

            let rem_x = x.saturating_sub(r);
            let add_x = (x + r + 1).min(w - 1);
            let rem_i = (row + rem_x) * 4;
            let add_i = (row + add_x) * 4;
            sr = sr + src[add_i] as u32 - src[rem_i] as u32;
            sg = sg + src[add_i + 1] as u32 - src[rem_i + 1] as u32;
            sb = sb + src[add_i + 2] as u32 - src[rem_i + 2] as u32;
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 {
        return;
    }
    let diam = (r * 2 + 1) as f32;
    let inv = 1.0 / diam;
    for x in 0..w {
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        for k in 0..=r * 2 {
            let sy = k.saturating_sub(r).min(h - 1);
            let idx = (sy * w + x) * 4;
            sr += src[idx] as u32;
            sg += src[idx + 1] as u32;
            sb += src[idx + 2] as u32;
        }
        for y in 0..h {
            let out_idx = (y * w + x) * 4;
            dst[out_idx] = (sr as f32 * inv) as u8;
            dst[out_idx + 1] = (sg as f32 * inv) as u8;
            dst[out_idx + 2] = (sb as f32 * inv) as u8;
            dst[out_idx + 3] = 255;

            let rem_y = y.saturating_sub(r);
            let add_y = (y + r + 1).min(h - 1);
            let rem_i = (rem_y * w + x) * 4;
            let add_i = (add_y * w + x) * 4;
            sr = sr + src[add_i] as u32 - src[rem_i] as u32;
            sg = sg + src[add_i + 1] as u32 - src[rem_i + 1] as u32;
            sb = sb + src[add_i + 2] as u32 - src[rem_i + 2] as u32;
        }
    }
}

/// Evaluates exact rounded-rectangle SDF and outward unit normal `(sd, nx, ny)`.
#[inline]
fn round_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> (f32, f32, f32) {
    let dx = px - cx;
    let dy = py - cy;
    let qx = dx.abs() - (hx - r);
    let qy = dy.abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    let outside = (ox * ox + oy * oy).sqrt();
    let inside = qx.max(qy).min(0.0);
    let sd = outside + inside - r;

    let (nx, ny) = if outside > 0.0001 {
        let inv = 1.0 / outside;
        (ox * inv * dx.signum(), oy * inv * dy.signum())
    } else if qx > qy {
        (dx.signum(), 0.0)
    } else {
        (0.0, dy.signum())
    };
    (sd, nx, ny)
}

impl Canvas {
    /// Renders an optical HyperGlass / liquid-glass surface inside rounded rect `r`:
    /// - Exact rounded-rect SDF bezel refraction displacing backdrop along inward normal
    /// - RGB chromatic dispersion across the curved glass edge
    /// - Smooth transition from sharp refracted rim into frosted blurred interior
    /// - Vibrancy/saturation, theme tint, top sheen, and directional Fresnel specular highlights
    #[allow(clippy::too_many_arguments)]
    pub fn draw_hyperglass_surface(
        &mut self,
        r: RectF,
        radius: f32,
        backdrop: &BackdropImage,
        win_screen_x: i32,
        win_screen_y: i32,
        theme: &ThemePalette,
        scale: f32,
    ) {
        if r.w <= 1.0 || r.h <= 1.0 || backdrop.width == 0 || backdrop.height == 0 {
            return;
        }
        let rad = radius.clamp(0.0, r.w.min(r.h) * 0.5);
        let hx = r.w * 0.5;
        let hy = r.h * 0.5;
        let cx = r.x + hx;
        let cy = r.y + hy;

        let bezel = (rad * 1.1).clamp(10.0 * scale, 28.0 * scale);
        let refr_strength = theme.glass.refraction.clamp(0.0, 1.5) * 18.0 * scale;
        let sat = theme.glass.saturation.clamp(0.2, 2.0);
        let tint_alpha = ((theme.window.a as f32 / 255.0) * theme.glass.tint.clamp(0.0, 1.5)).clamp(0.0, 0.92);
        let tint_r = theme.window.r as f32;
        let tint_g = theme.window.g as f32;
        let tint_b = theme.window.b as f32;
        let surf_mul = theme.glass.surface.clamp(0.0, 1.5);

        let pw = self.width() as i32;
        let ph = self.height() as i32;
        let x0 = (r.x.floor() as i32).max(0);
        let y0 = (r.y.floor() as i32).max(0);
        let x1 = ((r.x + r.w).ceil() as i32).min(pw);
        let y1 = ((r.y + r.h).ceil() as i32).min(ph);
        let off_x = (win_screen_x - backdrop.origin_x) as f32;
        let off_y = (win_screen_y - backdrop.origin_y) as f32;
        let data = self.pixmap.data_mut();

        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let row_off = (py * pw) as usize;
            let v_rel = ((fy - r.y) / r.h).clamp(0.0, 1.0);
            let sheen = (1.0 - v_rel * 1.9).max(0.0) * 18.0 * surf_mul;

            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let (sd, nx, ny) = round_rect_sdf(fx, fy, cx, cy, hx, hy, rad);
                let cov = (0.5 - sd).clamp(0.0, 1.0);
                if cov <= 0.002 {
                    continue;
                }

                let depth = (-sd).max(0.0);
                let rim_t = (1.0 - depth / bezel).clamp(0.0, 1.0);
                let disp = rim_t * rim_t * refr_strength;

                let sx = fx + off_x;
                let sy = fy + off_y;

                // Blend sharp refracted edge with frosted blurred interior
                let sharp_mix = (rim_t * 1.15 - 0.12).clamp(0.0, 0.85);
                let blur_mix = 1.0 - sharp_mix;

                // Chromatic dispersion: R refracts slightly more than G, B slightly less
                let sample_ch = |scale_disp: f32, ch: usize| -> f32 {
                    let dx = -nx * disp * scale_disp;
                    let dy = -ny * disp * scale_disp;
                    let (sr, sg, sb) = BackdropImage::sample_bilinear(
                        &backdrop.sharp_rgba,
                        backdrop.width,
                        backdrop.height,
                        sx + dx,
                        sy + dy,
                    );
                    let (br, bg, bb) = BackdropImage::sample_bilinear(
                        &backdrop.blur_rgba,
                        backdrop.blur_w,
                        backdrop.blur_h,
                        (sx + dx) * 0.5,
                        (sy + dy) * 0.5,
                    );
                    match ch {
                        0 => sr * sharp_mix + br * blur_mix,
                        1 => sg * sharp_mix + bg * blur_mix,
                        _ => sb * sharp_mix + bb * blur_mix,
                    }
                };

                let mut rr = if disp > 0.2 { sample_ch(1.22, 0) } else {
                    BackdropImage::sample_bilinear(&backdrop.blur_rgba, backdrop.blur_w, backdrop.blur_h, sx * 0.5, sy * 0.5).0
                };
                let mut gg = if disp > 0.2 { sample_ch(1.00, 1) } else {
                    BackdropImage::sample_bilinear(&backdrop.blur_rgba, backdrop.blur_w, backdrop.blur_h, sx * 0.5, sy * 0.5).1
                };
                let mut bb = if disp > 0.2 { sample_ch(0.78, 2) } else {
                    BackdropImage::sample_bilinear(&backdrop.blur_rgba, backdrop.blur_w, backdrop.blur_h, sx * 0.5, sy * 0.5).2
                };

                // Saturation / vibrancy boost (matches Apple Liquid Glass / RustyFiles HyperGlass)
                if (sat - 1.0).abs() > 0.01 {
                    let lum = 0.299 * rr + 0.587 * gg + 0.114 * bb;
                    rr = (lum + (rr - lum) * sat).clamp(0.0, 255.0);
                    gg = (lum + (gg - lum) * sat).clamp(0.0, 255.0);
                    bb = (lum + (bb - lum) * sat).clamp(0.0, 255.0);
                }

                // Translucent theme tint
                let inv_tint = 1.0 - tint_alpha;
                rr = rr * inv_tint + tint_r * tint_alpha;
                gg = gg * inv_tint + tint_g * tint_alpha;
                bb = bb * inv_tint + tint_b * tint_alpha;

                // Subtle top sheen + Fresnel directional bevel specular highlight
                let rim_band = (1.0 - depth / (2.2 * scale).max(1.5)).clamp(0.0, 1.0);
                let top_left = (-nx * 0.55 - ny * 0.83).max(0.0);
                let bot_right = (nx * 0.55 + ny * 0.83).max(0.0);
                let spec = rim_band * (top_left * 112.0 + bot_right * 44.0 + 18.0) * surf_mul;
                let inner_glow = rim_t * rim_t * 22.0 * surf_mul;

                let out_r = (rr + sheen + spec + inner_glow).clamp(0.0, 255.0);
                let out_g = (gg + sheen + spec + inner_glow).clamp(0.0, 255.0);
                let out_b = (bb + sheen + spec + inner_glow).clamp(0.0, 255.0);

                // Alpha-over into premultiplied RGBA pixmap (preserves drop shadow outside cov < 1!)
                let idx = (row_off + px as usize) * 4;
                let inv = 1.0 - cov;
                let src_a = cov;
                data[idx] = ((out_r * src_a + data[idx] as f32 * inv).clamp(0.0, 255.0)) as u8;
                data[idx + 1] = ((out_g * src_a + data[idx + 1] as f32 * inv).clamp(0.0, 255.0)) as u8;
                data[idx + 2] = ((out_b * src_a + data[idx + 2] as f32 * inv).clamp(0.0, 255.0)) as u8;
                data[idx + 3] = (((src_a * 255.0) + data[idx + 3] as f32 * inv).clamp(0.0, 255.0)) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyperglass_renders_inside_round_rect_only() {
        let w = 64u32;
        let h = 48u32;
        let mut sharp = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                sharp[i] = ((x * 4) % 255) as u8;
                sharp[i + 1] = ((y * 5) % 255) as u8;
                sharp[i + 2] = 180;
                sharp[i + 3] = 255;
            }
        }
        let bg = BackdropImage::from_rgba(0, 0, w, h, sharp, 0.7);
        let mut c = Canvas::new(w, h);
        let theme = ThemePalette::hyper_glass();
        c.draw_hyperglass_surface(RectF::new(8.0, 8.0, 48.0, 32.0), 14.0, &bg, 0, 0, &theme, 1.0);
        let px = c.pixmap.data();
        // Corner (0,0) outside rounded rect must stay transparent
        assert_eq!(px[3], 0);
        // Center (32,24) inside rounded rect must be opaque with refracted glass color
        let center_i = ((24 * w + 32) * 4) as usize;
        assert!(px[center_i + 3] > 240);
    }
}
