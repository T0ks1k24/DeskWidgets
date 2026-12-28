//! Sources: a colour, a gradient or a picture, and the helpers that turn them into tiny-skia's terms.
use std::cell::RefCell;
use std::rc::Rc;

use tiny_skia::{Color, FilterQuality, GradientStop, SpreadMode};

use super::Surface;

#[derive(Clone, Debug)]
pub enum PatternKind {
    Solid([f32; 4]),
    Linear {
        p0: (f64, f64),
        p1: (f64, f64),
        stops: Vec<(f32, [f32; 4])>,
    },
    Radial {
        c0: (f64, f64),
        r0: f64,
        c1: (f64, f64),
        r1: f64,
        stops: Vec<(f32, [f32; 4])>,
    },
    Image {
        surface: Surface,
        ox: f64,
        oy: f64,
    },
}

pub struct Pattern {
    pub kind: PatternKind,
    pub filter: FilterQuality,
    pub extend: SpreadMode,
}

pub type PatternRef = Rc<RefCell<Pattern>>;

impl Pattern {
    pub fn new(kind: PatternKind) -> PatternRef {
        Rc::new(RefCell::new(Pattern {
            kind,
            filter: FilterQuality::Bilinear,
            extend: SpreadMode::Pad,
        }))
    }

    pub fn solid(r: f64, g: f64, b: f64, a: f64) -> PatternRef {
        Pattern::new(PatternKind::Solid([r as f32, g as f32, b as f32, a as f32]))
    }

    pub fn add_stop(&mut self, offset: f64, rgba: [f32; 4]) {
        match &mut self.kind {
            PatternKind::Linear { stops, .. } | PatternKind::Radial { stops, .. } => stops.push((offset as f32, rgba)),
            _ => {}
        }
    }
}

pub(super) fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

pub(super) fn color(rgba: [f32; 4], alpha: f32) -> Color {
    Color::from_rgba(clamp01(rgba[0]), clamp01(rgba[1]), clamp01(rgba[2]), clamp01(rgba[3] * alpha)).unwrap_or(Color::TRANSPARENT)
}

pub(super) fn gradient_stops(stops: &[(f32, [f32; 4])], alpha: f32, remap: impl Fn(f32) -> f32) -> Vec<(f32, Color)> {
    let mut sorted: Vec<(f32, [f32; 4])> = stops.to_vec();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    sorted.into_iter().map(|(o, c)| (clamp01(remap(clamp01(o))), color(c, alpha))).collect()
}

pub(super) fn to_stops(stops: Vec<(f32, Color)>) -> Vec<GradientStop> {
    stops.into_iter().map(|(o, c)| GradientStop::new(o, c)).collect()
}

pub(super) fn pattern_single_color(kind: &PatternKind, alpha: f32) -> Color {
    match kind {
        PatternKind::Linear { stops, .. } | PatternKind::Radial { stops, .. } => {
            stops.last().map(|(_, c)| color(*c, alpha)).unwrap_or(Color::TRANSPARENT)
        }
        PatternKind::Solid(c) => color(*c, alpha),
        PatternKind::Image { .. } => Color::TRANSPARENT,
    }
}

/// Maps Cairo's filter constants to tiny-skia's.
pub fn filter_quality(filter: i32) -> FilterQuality {
    match filter {
        3 => FilterQuality::Nearest,
        0 => FilterQuality::Bilinear,
        1 | 4 => FilterQuality::Bilinear,
        _ => FilterQuality::Bicubic,
    }
}

pub fn spread_mode(extend: i32) -> SpreadMode {
    match extend {
        1 => SpreadMode::Repeat,
        2 => SpreadMode::Reflect,
        _ => SpreadMode::Pad,
    }
}
