use crate::canvas::{rounded_rect_path, to_skia_color};
use rb_core::{ColorRgba, DeviceKind};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Logo,
    Mouse,
    Keyboard,
    Earbuds,
    Headset,
    Gamepad,
    Microphone,
    Stylus,
    Bolt,
    Moon,
    EditPencil,
    Check,
    Reset,
    BackArrow,
    Gear,
    Refresh,
    Eye,
    EyeOff,
    Trash,
    CloseX,
    Play,
    ChevronDown,
}

impl From<DeviceKind> for IconKind {
    fn from(k: DeviceKind) -> Self {
        match k {
            DeviceKind::Mouse => IconKind::Mouse,
            DeviceKind::Keyboard => IconKind::Keyboard,
            DeviceKind::Earbuds => IconKind::Earbuds,
            DeviceKind::Headset => IconKind::Headset,
            DeviceKind::Gamepad => IconKind::Gamepad,
            DeviceKind::Microphone => IconKind::Microphone,
            DeviceKind::Stylus => IconKind::Stylus,
            DeviceKind::Generic => IconKind::Logo,
        }
    }
}

pub fn draw_device_icon(
    pixmap: &mut Pixmap,
    kind: DeviceKind,
    x: f32,
    y: f32,
    size: f32,
    color: ColorRgba,
) {
    draw_device_icon_masked(pixmap, kind, x, y, size, color, None);
}

pub fn draw_device_icon_masked(
    pixmap: &mut Pixmap,
    kind: DeviceKind,
    x: f32,
    y: f32,
    size: f32,
    color: ColorRgba,
    mask: Option<&tiny_skia::Mask>,
) {
    draw_icon_masked(pixmap, IconKind::from(kind), x, y, size, color, mask);
}

/// Draws a crisp Lucide/Fluent-style 2px-stroke vector icon mapped from a 24×24 viewBox.
pub fn draw_icon(
    pixmap: &mut Pixmap,
    kind: IconKind,
    x: f32,
    y: f32,
    size: f32,
    color: ColorRgba,
) {
    draw_icon_masked(pixmap, kind, x, y, size, color, None);
}

pub fn draw_icon_masked(
    pixmap: &mut Pixmap,
    kind: IconKind,
    x: f32,
    y: f32,
    size: f32,
    color: ColorRgba,
    mask: Option<&tiny_skia::Mask>,
) {
    let s = size / 24.0;
    let stroke_w = (1.68 * s).max(1.15);
    let tf = Transform::from_translate(x, y);
    let mut paint = Paint::default();
    paint.set_color(to_skia_color(color));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: stroke_w,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };

    let sp = |pm: &mut Pixmap, path: tiny_skia::Path| {
        pm.stroke_path(&path, &paint, &stroke, tf, mask);
    };
    let fp = |pm: &mut Pixmap, path: tiny_skia::Path| {
        pm.fill_path(&path, &paint, FillRule::Winding, tf, mask);
    };

    match kind {
        IconKind::Logo => {
            if let Some(p) = rounded_rect_path(2.0 * s, 6.0 * s, 17.0 * s, 12.0 * s, 3.0 * s) {
                sp(pixmap, p);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(22.0 * s, 10.0 * s);
            pb.line_to(22.0 * s, 14.0 * s);
            pb.move_to(11.0 * s, 8.5 * s);
            pb.line_to(8.8 * s, 12.0 * s);
            pb.line_to(13.2 * s, 12.0 * s);
            pb.line_to(11.0 * s, 15.5 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Mouse => {
            // Centered at (12.0, 12.0): x=6.5..17.5, y=3.5..20.5
            if let Some(p) = rounded_rect_path(6.5 * s, 3.5 * s, 11.0 * s, 17.0 * s, 5.5 * s) {
                sp(pixmap, p);
            }
            // Clean minimal scroll wheel pill (no harsh crossbar)
            let mut pb = PathBuilder::new();
            pb.move_to(12.0 * s, 7.0 * s);
            pb.line_to(12.0 * s, 10.2 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Keyboard => {
            // Centered at (12.0, 12.0): x=2.5..21.5, y=5.5..18.5
            if let Some(p) = rounded_rect_path(2.5 * s, 5.5 * s, 19.0 * s, 13.0 * s, 2.5 * s) {
                sp(pixmap, p);
            }
            // Minimal crisp layout: 3 clean top keys + wide spacebar (zero muddy dots at 16-18px!)
            let mut pb = PathBuilder::new();
            pb.move_to(6.2 * s, 9.8 * s);
            pb.line_to(7.8 * s, 9.8 * s);
            pb.move_to(11.2 * s, 9.8 * s);
            pb.line_to(12.8 * s, 9.8 * s);
            pb.move_to(16.2 * s, 9.8 * s);
            pb.line_to(17.8 * s, 9.8 * s);
            pb.move_to(7.5 * s, 14.3 * s);
            pb.line_to(16.5 * s, 14.3 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Earbuds => {
            // Centered at (12.0, 12.0): y=4.5..19.5
            if let Some(p) = rounded_rect_path(3.2 * s, 4.5 * s, 6.0 * s, 8.6 * s, 3.0 * s) {
                sp(pixmap, p);
            }
            if let Some(p) = rounded_rect_path(14.8 * s, 4.5 * s, 6.0 * s, 8.6 * s, 3.0 * s) {
                sp(pixmap, p);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(8.0 * s, 12.8 * s);
            pb.line_to(8.0 * s, 19.5 * s);
            pb.move_to(16.0 * s, 12.8 * s);
            pb.line_to(16.0 * s, 19.5 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Headset => {
            // Centered at (12.0, 12.0): y=4.2..19.8
            let mut pb = PathBuilder::new();
            pb.move_to(4.2 * s, 13.0 * s);
            pb.line_to(4.2 * s, 11.2 * s);
            pb.cubic_to(4.2 * s, 4.8 * s, 19.8 * s, 4.8 * s, 19.8 * s, 11.2 * s);
            pb.line_to(19.8 * s, 13.0 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
            if let Some(p) = rounded_rect_path(2.6 * s, 12.6 * s, 3.8 * s, 6.8 * s, 1.8 * s) {
                sp(pixmap, p);
            }
            if let Some(p) = rounded_rect_path(17.6 * s, 12.6 * s, 3.8 * s, 6.8 * s, 1.8 * s) {
                sp(pixmap, p);
            }
        }
        IconKind::Gamepad => {
            // Exact optical vertical center 12.0: y=5.4..18.6
            let mut body = PathBuilder::new();
            body.move_to(7.4 * s, 5.8 * s);
            body.line_to(16.6 * s, 5.8 * s);
            body.cubic_to(20.2 * s, 5.8 * s, 21.8 * s, 9.0 * s, 21.8 * s, 14.2 * s);
            body.cubic_to(21.8 * s, 18.0 * s, 19.0 * s, 19.2 * s, 17.0 * s, 17.0 * s);
            body.line_to(15.2 * s, 14.8 * s);
            body.line_to(8.8 * s, 14.8 * s);
            body.line_to(7.0 * s, 17.0 * s);
            body.cubic_to(5.0 * s, 19.2 * s, 2.2 * s, 18.0 * s, 2.2 * s, 14.2 * s);
            body.cubic_to(2.2 * s, 9.0 * s, 3.8 * s, 5.8 * s, 7.4 * s, 5.8 * s);
            body.close();
            if let Some(p) = body.finish() {
                sp(pixmap, p);
            }
            // Crisp D-pad cross on left
            let mut dpad = PathBuilder::new();
            dpad.move_to(6.0 * s, 10.6 * s);
            dpad.line_to(9.6 * s, 10.6 * s);
            dpad.move_to(7.8 * s, 8.8 * s);
            dpad.line_to(7.8 * s, 12.4 * s);
            if let Some(p) = dpad.finish() {
                sp(pixmap, p);
            }
            // Two crisp offset face buttons on right
            for (cx, cy) in [(15.2, 11.8), (17.6, 9.5)] {
                let mut cp = PathBuilder::new();
                cp.push_circle(cx * s, cy * s, 1.15 * s);
                if let Some(p) = cp.finish() {
                    fp(pixmap, p);
                }
            }
        }
        IconKind::Microphone => {
            if let Some(p) = rounded_rect_path(8.8 * s, 2.2 * s, 6.4 * s, 11.2 * s, 3.2 * s) {
                sp(pixmap, p);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(5.0 * s, 10.4 * s);
            pb.cubic_to(5.0 * s, 17.4 * s, 19.0 * s, 17.4 * s, 19.0 * s, 10.4 * s);
            pb.move_to(12.0 * s, 16.0 * s);
            pb.line_to(12.0 * s, 21.5 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Stylus => {
            let mut pb = PathBuilder::new();
            pb.move_to(17.5 * s, 3.0 * s);
            pb.line_to(21.0 * s, 6.5 * s);
            pb.line_to(7.8 * s, 19.8 * s);
            pb.line_to(3.0 * s, 21.0 * s);
            pb.line_to(4.2 * s, 16.2 * s);
            pb.close();
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Bolt => {
            let mut pb = PathBuilder::new();
            pb.move_to(13.2 * s, 2.2 * s);
            pb.line_to(4.2 * s, 13.6 * s);
            pb.line_to(11.6 * s, 13.6 * s);
            pb.line_to(10.8 * s, 21.8 * s);
            pb.line_to(19.8 * s, 10.4 * s);
            pb.line_to(12.4 * s, 10.4 * s);
            pb.close();
            if let Some(p) = pb.finish() {
                fp(pixmap, p);
            }
        }
        IconKind::Moon => {
            let mut pb = PathBuilder::new();
            pb.move_to(19.5 * s, 14.5 * s);
            pb.cubic_to(13.5 * s, 16.5 * s, 8.2 * s, 11.2 * s, 10.2 * s, 4.5 * s);
            pb.cubic_to(4.0 * s, 6.0 * s, 3.2 * s, 15.2 * s, 9.8 * s, 19.0 * s);
            pb.cubic_to(13.6 * s, 21.2 * s, 18.2 * s, 18.8 * s, 19.5 * s, 14.5 * s);
            pb.close();
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::EditPencil => {
            let mut pb = PathBuilder::new();
            pb.move_to(12.0 * s, 20.0 * s);
            pb.line_to(20.5 * s, 20.0 * s);
            pb.move_to(16.2 * s, 3.8 * s);
            pb.line_to(20.0 * s, 7.6 * s);
            pb.line_to(8.0 * s, 19.6 * s);
            pb.line_to(3.8 * s, 20.2 * s);
            pb.line_to(4.4 * s, 16.0 * s);
            pb.close();
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Check => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.5 * s, 12.5 * s);
            pb.line_to(9.5 * s, 17.5 * s);
            pb.line_to(19.5 * s, 6.8 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Reset => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.0 * s, 12.0 * s);
            pb.cubic_to(4.0 * s, 6.5 * s, 9.0 * s, 3.2 * s, 14.2 * s, 4.8 * s);
            pb.cubic_to(19.5 * s, 6.4 * s, 21.2 * s, 12.5 * s, 18.0 * s, 17.0 * s);
            pb.cubic_to(15.2 * s, 20.8 * s, 9.5 * s, 21.2 * s, 6.0 * s, 18.0 * s);
            pb.move_to(4.0 * s, 6.0 * s);
            pb.line_to(4.0 * s, 12.0 * s);
            pb.line_to(9.5 * s, 12.0 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::BackArrow => {
            let mut pb = PathBuilder::new();
            pb.move_to(19.0 * s, 12.0 * s);
            pb.line_to(5.0 * s, 12.0 * s);
            pb.move_to(11.5 * s, 18.5 * s);
            pb.line_to(5.0 * s, 12.0 * s);
            pb.line_to(11.5 * s, 5.5 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Gear => {
            let mut pb = PathBuilder::new();
            pb.push_circle(12.0 * s, 12.0 * s, 3.2 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
            let mut outer = PathBuilder::new();
            outer.push_circle(12.0 * s, 12.0 * s, 7.2 * s);
            if let Some(p) = outer.finish() {
                sp(pixmap, p);
            }
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let mut tooth = PathBuilder::new();
                tooth.move_to((12.0 + ang.cos() * 7.2) * s, (12.0 + ang.sin() * 7.2) * s);
                tooth.line_to((12.0 + ang.cos() * 10.0) * s, (12.0 + ang.sin() * 10.0) * s);
                if let Some(p) = tooth.finish() {
                    sp(pixmap, p);
                }
            }
        }
        IconKind::Refresh => {
            let mut pb = PathBuilder::new();
            let segs = 28;
            for i in 0..=segs {
                let a = (-30.0f32 + (i as f32 / segs as f32) * 300.0).to_radians();
                let px = (12.0 + a.cos() * 7.8) * s;
                let py = (12.0 + a.sin() * 7.8) * s;
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            pb.move_to(19.0 * s, 3.5 * s);
            pb.line_to(19.0 * s, 8.8 * s);
            pb.line_to(13.8 * s, 8.8 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Eye => {
            let mut pb = PathBuilder::new();
            pb.move_to(2.2 * s, 12.0 * s);
            pb.cubic_to(6.0 * s, 5.2 * s, 18.0 * s, 5.2 * s, 21.8 * s, 12.0 * s);
            pb.cubic_to(18.0 * s, 18.8 * s, 6.0 * s, 18.8 * s, 2.2 * s, 12.0 * s);
            pb.close();
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
            let mut cp = PathBuilder::new();
            cp.push_circle(12.0 * s, 12.0 * s, 2.8 * s);
            if let Some(p) = cp.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::EyeOff => {
            let mut pb = PathBuilder::new();
            pb.move_to(2.2 * s, 12.0 * s);
            pb.cubic_to(6.0 * s, 5.5 * s, 18.0 * s, 5.5 * s, 21.8 * s, 12.0 * s);
            pb.move_to(3.5 * s, 3.5 * s);
            pb.line_to(20.5 * s, 20.5 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Trash => {
            let mut pb = PathBuilder::new();
            pb.move_to(3.5 * s, 6.2 * s);
            pb.line_to(20.5 * s, 6.2 * s);
            pb.move_to(9.0 * s, 6.2 * s);
            pb.line_to(9.0 * s, 3.8 * s);
            pb.line_to(15.0 * s, 3.8 * s);
            pb.line_to(15.0 * s, 6.2 * s);
            pb.move_to(6.0 * s, 6.2 * s);
            pb.line_to(7.0 * s, 19.6 * s);
            pb.line_to(17.0 * s, 19.6 * s);
            pb.line_to(18.0 * s, 6.2 * s);
            pb.move_to(10.2 * s, 10.6 * s);
            pb.line_to(10.2 * s, 15.8 * s);
            pb.move_to(13.8 * s, 10.6 * s);
            pb.line_to(13.8 * s, 15.8 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::CloseX => {
            let mut pb = PathBuilder::new();
            pb.move_to(6.0 * s, 6.0 * s);
            pb.line_to(18.0 * s, 18.0 * s);
            pb.move_to(18.0 * s, 6.0 * s);
            pb.line_to(6.0 * s, 18.0 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
        IconKind::Play => {
            let mut pb = PathBuilder::new();
            pb.move_to(7.5 * s, 5.2 * s);
            pb.line_to(18.5 * s, 12.0 * s);
            pb.line_to(7.5 * s, 18.8 * s);
            pb.close();
            if let Some(p) = pb.finish() {
                fp(pixmap, p);
            }
        }
        IconKind::ChevronDown => {
            let mut pb = PathBuilder::new();
            pb.move_to(6.0 * s, 9.2 * s);
            pb.line_to(12.0 * s, 15.2 * s);
            pb.line_to(18.0 * s, 9.2 * s);
            if let Some(p) = pb.finish() {
                sp(pixmap, p);
            }
        }
    }
}
