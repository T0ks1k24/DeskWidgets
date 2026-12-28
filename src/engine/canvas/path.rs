//! Building paths: points are transformed by the current matrix when they are added, not when painted.
use std::f64::consts::PI;

use tiny_skia::{Path, PathBuilder, Rect};

use super::{Context, Seg};

impl Context {
    // path
    pub fn new_path(&mut self) {
        self.path.clear();
        self.cur = None;
        self.start = None;
    }

    pub fn new_sub_path(&mut self) {
        self.cur = None;
    }

    pub fn move_to(&mut self, x: f64, y: f64) {
        let p = self.gs.ctm.apply(x, y);
        self.move_to_device(p);
    }

    pub(super) fn move_to_device(&mut self, p: (f64, f64)) {
        // two move_to in a row: the last one wins
        if let Some(Seg::Move(..)) = self.path.last() {
            self.path.pop();
        }
        self.path.push(Seg::Move(p.0, p.1));
        self.cur = Some(p);
        self.start = Some(p);
    }

    pub fn line_to(&mut self, x: f64, y: f64) {
        let p = self.gs.ctm.apply(x, y);
        if self.cur.is_none() {
            self.move_to_device(p);
            return;
        }
        self.path.push(Seg::Line(p.0, p.1));
        self.cur = Some(p);
    }

    pub fn curve_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64) {
        let m = self.gs.ctm;
        let (a, b, c) = (m.apply(x1, y1), m.apply(x2, y2), m.apply(x3, y3));
        if self.cur.is_none() {
            self.move_to_device(a);
        }
        self.path.push(Seg::Cubic(a.0, a.1, b.0, b.1, c.0, c.1));
        self.cur = Some(c);
    }

    /// Current point in user space.
    pub fn current_point(&self) -> Option<(f64, f64)> {
        let cur = self.cur?;
        let inv = self.gs.ctm.invert()?;
        Some(inv.apply(cur.0, cur.1))
    }

    pub fn rel_move_to(&mut self, dx: f64, dy: f64) {
        if let Some((x, y)) = self.current_point() {
            self.move_to(x + dx, y + dy);
        }
    }
    pub fn rel_line_to(&mut self, dx: f64, dy: f64) {
        if let Some((x, y)) = self.current_point() {
            self.line_to(x + dx, y + dy);
        }
    }
    pub fn rel_curve_to(&mut self, dx1: f64, dy1: f64, dx2: f64, dy2: f64, dx3: f64, dy3: f64) {
        if let Some((x, y)) = self.current_point() {
            self.curve_to(x + dx1, y + dy1, x + dx2, y + dy2, x + dx3, y + dy3);
        }
    }

    pub fn close_path(&mut self) {
        if self.cur.is_none() {
            return;
        }
        self.path.push(Seg::Close);
        self.cur = self.start;
    }

    pub fn rectangle(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close_path();
        self.move_to(x, y);
    }

    pub fn arc(&mut self, xc: f64, yc: f64, r: f64, a1: f64, mut a2: f64) {
        if r <= 0.0 {
            return;
        }
        if a2 < a1 {
            a2 += 2.0 * PI * ((a1 - a2) / (2.0 * PI)).ceil();
        }
        self.arc_segments(xc, yc, r, a1, a2);
    }

    pub fn arc_negative(&mut self, xc: f64, yc: f64, r: f64, mut a1: f64, a2: f64) {
        if r <= 0.0 {
            return;
        }
        if a2 > a1 {
            a1 += 2.0 * PI * ((a2 - a1) / (2.0 * PI)).ceil();
        }
        self.arc_segments(xc, yc, r, a1, a2);
    }

    /// An arc from `a1` to `a2` (either direction), drawn as cubic Béziers of at most 45 degrees.
    pub(super) fn arc_segments(&mut self, xc: f64, yc: f64, r: f64, a1: f64, a2: f64) {
        let (sx, sy) = (xc + r * a1.cos(), yc + r * a1.sin());
        if self.cur.is_none() {
            self.move_to(sx, sy);
        } else {
            self.line_to(sx, sy);
        }
        let total = a2 - a1;
        let n = ((total.abs() / (PI / 4.0)).ceil() as usize).max(1);
        let step = total / n as f64;
        let h = 4.0 / 3.0 * (step / 4.0).tan();
        let mut a = a1;
        for _ in 0..n {
            let b = a + step;
            let (sa, ca) = a.sin_cos();
            let (sb, cb) = b.sin_cos();
            self.curve_to(
                xc + r * (ca - h * sa),
                yc + r * (sa + h * ca),
                xc + r * (cb + h * sb),
                yc + r * (sb - h * cb),
                xc + r * cb,
                yc + r * sb,
            );
            a = b;
        }
    }

    pub(super) fn build_path(&self) -> Option<Path> {
        let mut pb = PathBuilder::new();
        for seg in &self.path {
            match *seg {
                Seg::Move(x, y) => pb.move_to(x as f32, y as f32),
                Seg::Line(x, y) => pb.line_to(x as f32, y as f32),
                Seg::Cubic(a, b, c, d, e, f) => pb.cubic_to(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32),
                Seg::Close => pb.close(),
            }
        }
        pb.finish()
    }
}

pub(super) fn last_point(path: &[Seg]) -> (f64, f64) {
    for seg in path.iter().rev() {
        match *seg {
            Seg::Move(x, y) | Seg::Line(x, y) => return (x, y),
            Seg::Cubic(_, _, _, _, x, y) => return (x, y),
            Seg::Close => continue,
        }
    }
    (0.0, 0.0)
}

pub(super) fn empty_path() -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, 0.0);
    pb.line_to(0.0, 0.0);
    pb.finish()
        .unwrap_or_else(|| PathBuilder::from_rect(Rect::from_xywh(0.0, 0.0, 1.0, 1.0).unwrap()))
}
