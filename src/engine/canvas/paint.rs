//! Painting: fill, stroke, paint and clip with the current source.
use std::rc::Rc;

use tiny_skia::{BlendMode, LinearGradient, Mask, Paint, Pattern as SkPattern, Pixmap, Point, RadialGradient, Rect, Stroke, StrokeDash, Transform};

use super::pattern::{color, gradient_stops, pattern_single_color, to_stops};
use super::{Context, PatternKind};

impl Context {
    // painting
    pub(super) fn blend_mode(&self) -> BlendMode {
        match self.gs.operator {
            0 => BlendMode::Clear,
            1 => BlendMode::Source,
            3 => BlendMode::SourceIn,
            4 => BlendMode::SourceOut,
            5 => BlendMode::SourceAtop,
            6 => BlendMode::Destination,
            7 => BlendMode::DestinationOver,
            8 => BlendMode::DestinationIn,
            9 => BlendMode::DestinationOut,
            10 => BlendMode::DestinationAtop,
            11 => BlendMode::Xor,
            12 => BlendMode::Plus,
            14 => BlendMode::Multiply,
            15 => BlendMode::Screen,
            16 => BlendMode::Overlay,
            17 => BlendMode::Darken,
            18 => BlendMode::Lighten,
            _ => BlendMode::SourceOver,
        }
    }

    /// Runs `draw` with a paint made from the current source (applying `alpha`).
    pub(super) fn with_paint(&mut self, alpha: f32, draw: impl FnOnce(&mut Pixmap, &Paint, Option<&Mask>)) {
        let pattern = self.gs.source.clone();
        let pattern = pattern.borrow();
        let ctm = self.gs.source_ctm;
        let mut paint = Paint {
            anti_alias: true,
            blend_mode: self.blend_mode(),
            ..Paint::default()
        };
        let mask = self.gs.clip.as_ref();
        let dest = self.surface.clone();
        match &pattern.kind {
            PatternKind::Solid(rgba) => {
                paint.set_color(color(*rgba, alpha));
                draw(&mut dest.borrow_mut(), &paint, mask);
            }
            PatternKind::Linear { p0, p1, stops } => {
                let stops = to_stops(gradient_stops(stops, alpha, |o| o));
                let shader = match stops.len() {
                    0 | 1 => None,
                    _ => LinearGradient::new(
                        Point::from_xy(p0.0 as f32, p0.1 as f32),
                        Point::from_xy(p1.0 as f32, p1.1 as f32),
                        stops,
                        pattern.extend,
                        ctm.to_transform(),
                    ),
                };
                match shader {
                    Some(shader) => paint.shader = shader,
                    None => {
                        let c = pattern_single_color(&pattern.kind, alpha);
                        paint.set_color(c);
                    }
                }
                draw(&mut dest.borrow_mut(), &paint, mask);
            }
            PatternKind::Radial { c0, r0, c1, r1, stops } => {
                let (r0, r1) = (r0.max(0.0), r1.max(0.0));
                let ratio = if r1 > 0.0 { (r0 / r1) as f32 } else { 0.0 };
                let remapped = gradient_stops(stops, alpha, |o| ratio + o * (1.0 - ratio));
                let mut all = Vec::new();
                if ratio > 0.0 {
                    if let Some(first) = remapped.first() {
                        all.push((0.0, first.1));
                    }
                }
                all.extend(remapped);
                let all = to_stops(all);
                let shader = if all.len() >= 2 && r1 > 0.0 {
                    RadialGradient::new(
                        Point::from_xy(c0.0 as f32, c0.1 as f32),
                        Point::from_xy(c1.0 as f32, c1.1 as f32),
                        r1 as f32,
                        all,
                        pattern.extend,
                        ctm.to_transform(),
                    )
                } else {
                    None
                };
                match shader {
                    Some(shader) => paint.shader = shader,
                    None => paint.set_color(pattern_single_color(&pattern.kind, alpha)),
                }
                draw(&mut dest.borrow_mut(), &paint, mask);
            }
            PatternKind::Image { surface, ox, oy } => {
                let mut to_device = ctm;
                to_device.translate(*ox, *oy);
                let quality = pattern.filter;
                if Rc::ptr_eq(surface, &dest) {
                    let copy = dest.borrow().clone();
                    paint.shader = SkPattern::new(copy.as_ref(), pattern.extend, quality, alpha, to_device.to_transform());
                    draw(&mut dest.borrow_mut(), &paint, mask);
                } else {
                    let src = surface.borrow();
                    paint.shader = SkPattern::new(src.as_ref(), pattern.extend, quality, alpha, to_device.to_transform());
                    draw(&mut dest.borrow_mut(), &paint, mask);
                }
            }
        }
    }

    pub fn fill(&mut self) {
        self.fill_preserve();
        self.new_path();
    }

    pub fn fill_preserve(&mut self) {
        let Some(path) = self.build_path() else { return };
        let rule = self.gs.fill_rule;
        self.with_paint(1.0, |pixmap, paint, mask| {
            pixmap.fill_path(&path, paint, rule, Transform::identity(), mask);
        });
    }

    pub fn stroke(&mut self) {
        self.stroke_preserve();
        self.new_path();
    }

    pub fn stroke_preserve(&mut self) {
        let Some(path) = self.build_path() else { return };
        let k = self.gs.ctm.scale_factor();
        let mut stroke = Stroke {
            width: (self.gs.line_width * k) as f32,
            miter_limit: self.gs.miter as f32,
            line_cap: self.gs.cap,
            line_join: self.gs.join,
            dash: None,
        };
        if !self.gs.dash.is_empty() {
            let array: Vec<f32> = self.gs.dash.iter().map(|d| (d * k) as f32).collect();
            stroke.dash = StrokeDash::new(array, (self.gs.dash_offset * k) as f32);
        }
        self.with_paint(1.0, |pixmap, paint, mask| {
            pixmap.stroke_path(&path, paint, &stroke, Transform::identity(), mask);
        });
    }

    pub fn paint(&mut self) {
        self.paint_with_alpha(1.0);
    }

    pub fn paint_with_alpha(&mut self, alpha: f64) {
        let (w, h) = {
            let s = self.surface.borrow();
            (s.width() as f32, s.height() as f32)
        };
        let Some(rect) = Rect::from_xywh(0.0, 0.0, w, h) else { return };
        self.with_paint(alpha as f32, |pixmap, paint, mask| {
            pixmap.fill_rect(rect, paint, Transform::identity(), mask);
        });
    }

    pub fn clip(&mut self) {
        self.clip_preserve();
        self.new_path();
    }

    pub fn clip_preserve(&mut self) {
        let (w, h) = {
            let s = self.surface.borrow();
            (s.width(), s.height())
        };
        let rule = self.gs.fill_rule;
        match self.build_path() {
            Some(path) => match self.gs.clip.as_mut() {
                Some(mask) => mask.intersect_path(&path, rule, true, Transform::identity()),
                None => {
                    if let Some(mut mask) = Mask::new(w, h) {
                        mask.fill_path(&path, rule, true, Transform::identity());
                        self.gs.clip = Some(mask);
                    }
                }
            },
            None => {
                // an empty path clips everything away
                self.gs.clip = Mask::new(w, h);
            }
        }
    }

    pub fn reset_clip(&mut self) {
        self.gs.clip = None;
    }
}
