use crate::canvas::{rounded_rect_path, to_skia_color};
use rb_core::ColorRgba;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Renders the RustyBatt app icon (Sage Dark rounded squircle + Mint Bolt-Battery) as a square RGBA pixmap.
pub fn render_app_logo_pixmap(size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("logo pixmap");
    let s = size as f32 / 256.0;

    let mut paint = Paint::default();
    paint.anti_alias = true;

    // Background squircle (#1A201C)
    if let Some(bg) = rounded_rect_path(12.0 * s, 12.0 * s, 232.0 * s, 232.0 * s, 56.0 * s) {
        paint.set_color(to_skia_color(ColorRgba::rgb(0x1A, 0x20, 0x1C)));
        pm.fill_path(&bg, &paint, FillRule::Winding, Transform::identity(), None);
        paint.set_color(to_skia_color(ColorRgba::rgba(0x6F, 0xCF, 0x97, 0x80)));
        let st = Stroke {
            width: (8.0 * s).max(1.0),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(&bg, &paint, &st, Transform::identity(), None);
    }

    // Inner glow pill
    if let Some(glow) = rounded_rect_path(40.0 * s, 74.0 * s, 158.0 * s, 108.0 * s, 28.0 * s) {
        paint.set_color(to_skia_color(ColorRgba::rgba(0x6F, 0xCF, 0x97, 0x28)));
        pm.fill_path(&glow, &paint, FillRule::Winding, Transform::identity(), None);
        paint.set_color(to_skia_color(ColorRgba::rgb(0x6F, 0xCF, 0x97)));
        let st = Stroke {
            width: (15.0 * s).max(1.5),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(&glow, &paint, &st, Transform::identity(), None);
    }

    // Battery cap
    if let Some(cap) = rounded_rect_path(206.0 * s, 106.0 * s, 18.0 * s, 44.0 * s, 9.0 * s) {
        paint.set_color(to_skia_color(ColorRgba::rgb(0x6F, 0xCF, 0x97)));
        pm.fill_path(&cap, &paint, FillRule::Winding, Transform::identity(), None);
    }

    // Center lightning bolt
    let mut pb = PathBuilder::new();
    pb.move_to(128.0 * s, 94.0 * s);
    pb.line_to(98.0 * s, 134.0 * s);
    pb.line_to(122.0 * s, 134.0 * s);
    pb.line_to(110.0 * s, 166.0 * s);
    pb.line_to(146.0 * s, 124.0 * s);
    pb.line_to(122.0 * s, 124.0 * s);
    pb.close();
    if let Some(bolt) = pb.finish() {
        paint.set_color(to_skia_color(ColorRgba::rgb(0x6F, 0xCF, 0x97)));
        pm.fill_path(&bolt, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pm
}

/// Generates a multi-resolution Windows `.ico` file (16, 32, 48, 256 PNG frames).
pub fn generate_ico_bytes() -> Vec<u8> {
    let sizes = [16u32, 32, 48, 256];
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for sz in sizes {
        let pm = render_app_logo_pixmap(sz);
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, sz, sz);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("png header");
            // Un-premultiply RGBA for crisp PNG icon rendering
            let mut rgba = pm.data().to_vec();
            for px in rgba.chunks_exact_mut(4) {
                let a = px[3];
                if a > 0 && a < 255 {
                    px[0] = ((px[0] as u16 * 255) / a as u16).min(255) as u8;
                    px[1] = ((px[1] as u16 * 255) / a as u16).min(255) as u8;
                    px[2] = ((px[2] as u16 * 255) / a as u16).min(255) as u8;
                }
            }
            writer.write_image_data(&rgba).expect("png data");
        }
        frames.push((sz, png_bytes));
    }

    let count = frames.len() as u16;
    let mut out = Vec::new();
    // ICONDIR
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (frames.len() as u32) * 16u32;
    for (sz, png_data) in &frames {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(png_data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png_data.len() as u32;
    }
    for (_, png_data) in frames {
        out.extend_from_slice(&png_data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_ico_header() {
        let ico = generate_ico_bytes();
        assert!(ico.len() > 2000);
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]); // ICONDIR
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 4); // 4 frames
    }

    #[test]
    #[ignore]
    fn write_asset_ico() {
        let ico = generate_ico_bytes();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/rustybatt.ico");
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        std::fs::write(&out, ico).unwrap();
    }
}
