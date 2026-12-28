//! A Cairo-style drawing context on top of tiny-skia, so widgets keep drawing with `cairo_arc(cr, ...)`.
//!
//! Semantics follow Cairo where widgets can notice them:
//! * path points are transformed by the current matrix when they are added (not when painted);
//! * a source pattern keeps the matrix that was current when it was set;
//! * `clip()` consumes the path, `fill_preserve()` and `stroke_preserve()` keep it;
//! * `show_text()` paints glyphs at the current point and advances it.
//!
//! This is the only place that knows about the rasteriser; there is no system Cairo, so Linux and
//! Windows draw identically.
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use tiny_skia::{FillRule, LineCap, LineJoin, Mask, Pixmap};

use super::fonts::{FontMap, FontSpec};

mod matrix;
mod paint;
mod path;
mod pattern;
mod text;

pub use matrix::Matrix;
pub use pattern::{filter_quality, spread_mode, Pattern, PatternKind, PatternRef};

pub type Surface = Rc<RefCell<Pixmap>>;

pub fn new_surface(width: u32, height: u32) -> Option<Surface> {
    Pixmap::new(width.max(1), height.max(1)).map(|p| Rc::new(RefCell::new(p)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

#[derive(Clone)]
struct GState {
    ctm: Matrix,
    source: PatternRef,
    source_ctm: Matrix,
    line_width: f64,
    cap: LineCap,
    join: LineJoin,
    miter: f64,
    dash: Vec<f64>,
    dash_offset: f64,
    fill_rule: FillRule,
    operator: i32,
    clip: Option<Mask>,
    font: FontSpec,
}

pub struct Context {
    surface: Surface,
    gs: GState,
    stack: Vec<GState>,
    path: Vec<Seg>,
    cur: Option<(f64, f64)>, // current point, device space
    start: Option<(f64, f64)>,
    fonts: Arc<FontMap>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextExtents {
    pub x_bearing: f64,
    pub y_bearing: f64,
    pub width: f64,
    pub height: f64,
    pub x_advance: f64,
    pub y_advance: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontExtents {
    pub ascent: f64,
    pub descent: f64,
    pub height: f64,
    pub max_x_advance: f64,
    pub max_y_advance: f64,
}

impl Context {
    pub fn new(surface: Surface, fonts: Arc<FontMap>) -> Context {
        Context {
            surface,
            gs: GState {
                ctm: Matrix::IDENTITY,
                source: Pattern::solid(0.0, 0.0, 0.0, 1.0),
                source_ctm: Matrix::IDENTITY,
                line_width: 2.0,
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                miter: 10.0,
                dash: Vec::new(),
                dash_offset: 0.0,
                fill_rule: FillRule::Winding,
                operator: 2,
                clip: None,
                font: FontSpec::default(),
            },
            stack: Vec::new(),
            path: Vec::new(),
            cur: None,
            start: None,
            fonts,
        }
    }

    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    // state
    pub fn save(&mut self) {
        self.stack.push(self.gs.clone());
    }

    pub fn restore(&mut self) {
        if let Some(gs) = self.stack.pop() {
            self.gs = gs;
        }
    }

    pub fn translate(&mut self, tx: f64, ty: f64) {
        self.gs.ctm.translate(tx, ty);
    }
    pub fn scale(&mut self, sx: f64, sy: f64) {
        self.gs.ctm.scale(sx, sy);
    }
    pub fn rotate(&mut self, angle: f64) {
        self.gs.ctm.rotate(angle);
    }
    pub fn identity_matrix(&mut self) {
        self.gs.ctm = Matrix::IDENTITY;
    }
    pub fn matrix(&self) -> Matrix {
        self.gs.ctm
    }

    // sources
    pub fn set_source_rgba(&mut self, r: f64, g: f64, b: f64, a: f64) {
        self.set_source(Pattern::solid(r, g, b, a));
    }

    pub fn set_source(&mut self, pattern: PatternRef) {
        self.gs.source = pattern;
        self.gs.source_ctm = self.gs.ctm;
    }

    pub fn get_source(&self) -> PatternRef {
        self.gs.source.clone()
    }

    pub fn set_source_surface(&mut self, surface: Surface, x: f64, y: f64) {
        self.set_source(Pattern::new(PatternKind::Image { surface, ox: x, oy: y }));
    }

    pub fn set_line_width(&mut self, w: f64) {
        self.gs.line_width = w.max(0.0);
    }
    pub fn set_line_cap(&mut self, cap: i32) {
        self.gs.cap = match cap {
            1 => LineCap::Round,
            2 => LineCap::Square,
            _ => LineCap::Butt,
        };
    }
    pub fn set_line_join(&mut self, join: i32) {
        self.gs.join = match join {
            1 => LineJoin::Round,
            2 => LineJoin::Bevel,
            _ => LineJoin::Miter,
        };
    }
    pub fn set_miter_limit(&mut self, m: f64) {
        self.gs.miter = m.max(1.0);
    }
    pub fn set_dash(&mut self, dashes: Vec<f64>, offset: f64) {
        self.gs.dash = dashes;
        self.gs.dash_offset = offset;
    }
    pub fn set_fill_rule(&mut self, rule: i32) {
        self.gs.fill_rule = if rule == 1 { FillRule::EvenOdd } else { FillRule::Winding };
    }
    pub fn set_operator(&mut self, op: i32) {
        self.gs.operator = op;
    }
}

/// Premultiplied RGBA8 to the BGRA byte order of X11's 32-bit visuals and Windows DIBs.
pub fn rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    fn context(w: u32, h: u32) -> Context {
        Context::new(new_surface(w, h).unwrap(), Arc::new(FontMap::new("auto")))
    }

    fn pixel(cx: &Context, x: u32, y: u32) -> [u8; 4] {
        let s = cx.surface().borrow();
        let p = s.pixel(x, y).unwrap();
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    #[test]
    fn fills_a_rectangle_with_the_source() {
        let mut cx = context(20, 20);
        cx.set_source_rgba(1.0, 0.0, 0.0, 1.0);
        cx.rectangle(5.0, 5.0, 10.0, 10.0);
        cx.fill();
        assert_eq!(pixel(&cx, 10, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&cx, 2, 2), [0, 0, 0, 0]);
    }

    #[test]
    fn path_points_use_the_matrix_at_the_time_they_are_added() {
        let mut cx = context(40, 40);
        cx.set_source_rgba(0.0, 1.0, 0.0, 1.0);
        cx.save();
        cx.translate(20.0, 20.0);
        cx.rectangle(0.0, 0.0, 10.0, 10.0);
        cx.restore();
        cx.fill(); // painted after restore, but the rectangle stays where it was built
        assert_eq!(pixel(&cx, 25, 25)[1], 255);
        assert_eq!(pixel(&cx, 5, 5)[3], 0);
    }

    #[test]
    fn clip_limits_painting_and_restore_lifts_it() {
        let mut cx = context(20, 20);
        cx.set_source_rgba(0.0, 0.0, 1.0, 1.0);
        cx.save();
        cx.rectangle(0.0, 0.0, 10.0, 20.0);
        cx.clip();
        cx.paint();
        cx.restore();
        assert_eq!(pixel(&cx, 5, 10)[2], 255);
        assert_eq!(pixel(&cx, 15, 10)[3], 0);
        cx.paint();
        assert_eq!(pixel(&cx, 15, 10)[2], 255);
    }

    #[test]
    fn gradient_keeps_the_matrix_of_set_source() {
        let mut cx = context(20, 20);
        cx.scale(2.0, 2.0);
        let g = Pattern::new(PatternKind::Linear {
            p0: (0.0, 0.0),
            p1: (0.0, 10.0),
            stops: vec![],
        });
        g.borrow_mut().add_stop(0.0, [1.0, 1.0, 1.0, 1.0]);
        g.borrow_mut().add_stop(1.0, [0.0, 0.0, 0.0, 1.0]);
        cx.set_source(g);
        cx.identity_matrix();
        cx.rectangle(0.0, 0.0, 20.0, 20.0);
        cx.fill();
        let top = pixel(&cx, 5, 1)[0];
        let bottom = pixel(&cx, 5, 18)[0];
        assert!(top > 200 && bottom < 40, "{top} {bottom}");
    }

    #[test]
    fn arc_strokes_a_ring() {
        let mut cx = context(40, 40);
        cx.set_source_rgba(1.0, 1.0, 1.0, 1.0);
        cx.set_line_width(4.0);
        cx.arc(20.0, 20.0, 12.0, 0.0, 2.0 * PI);
        cx.stroke();
        assert_eq!(pixel(&cx, 32, 20)[3], 255);
        assert_eq!(pixel(&cx, 20, 20)[3], 0);
    }

    #[test]
    fn matrix_inverse_round_trips() {
        let mut m = Matrix::IDENTITY;
        m.translate(10.0, 5.0);
        m.scale(2.0, 3.0);
        m.rotate(0.7);
        let (x, y) = m.apply(3.0, 4.0);
        let (bx, by) = m.invert().unwrap().apply(x, y);
        assert!((bx - 3.0).abs() < 1e-9 && (by - 4.0).abs() < 1e-9);
    }
}
