//! A matrix in Cairo's layout: x' = xx*x + xy*y + x0 ; y' = yx*x + yy*y + y0
use tiny_skia::Transform;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub xx: f64,
    pub yx: f64,
    pub xy: f64,
    pub yy: f64,
    pub x0: f64,
    pub y0: f64,
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix {
        xx: 1.0,
        yx: 0.0,
        xy: 0.0,
        yy: 1.0,
        x0: 0.0,
        y0: 0.0,
    };

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (self.xx * x + self.xy * y + self.x0, self.yx * x + self.yy * y + self.y0)
    }

    /// `self` after `other`: the result maps p to self(other(p)).
    pub fn then_after(&self, other: &Matrix) -> Matrix {
        Matrix {
            xx: self.xx * other.xx + self.xy * other.yx,
            yx: self.yx * other.xx + self.yy * other.yx,
            xy: self.xx * other.xy + self.xy * other.yy,
            yy: self.yx * other.xy + self.yy * other.yy,
            x0: self.xx * other.x0 + self.xy * other.y0 + self.x0,
            y0: self.yx * other.x0 + self.yy * other.y0 + self.y0,
        }
    }

    pub fn translate(&mut self, tx: f64, ty: f64) {
        self.x0 += self.xx * tx + self.xy * ty;
        self.y0 += self.yx * tx + self.yy * ty;
    }

    pub fn scale(&mut self, sx: f64, sy: f64) {
        self.xx *= sx;
        self.yx *= sx;
        self.xy *= sy;
        self.yy *= sy;
    }

    pub fn rotate(&mut self, angle: f64) {
        let (s, c) = angle.sin_cos();
        let (xx, yx, xy, yy) = (self.xx, self.yx, self.xy, self.yy);
        self.xx = xx * c + xy * s;
        self.yx = yx * c + yy * s;
        self.xy = -xx * s + xy * c;
        self.yy = -yx * s + yy * c;
    }

    pub fn det(&self) -> f64 {
        self.xx * self.yy - self.xy * self.yx
    }

    pub fn invert(&self) -> Option<Matrix> {
        let det = self.det();
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let (xx, yx, xy, yy) = (self.yy / det, -self.yx / det, -self.xy / det, self.xx / det);
        Some(Matrix {
            xx,
            yx,
            xy,
            yy,
            x0: -(xx * self.x0 + xy * self.y0),
            y0: -(yx * self.x0 + yy * self.y0),
        })
    }

    /// The factor lengths grow by (exact for the uniform scales widgets use).
    pub fn scale_factor(&self) -> f64 {
        self.det().abs().sqrt()
    }

    pub fn to_transform(&self) -> Transform {
        Transform::from_row(
            self.xx as f32,
            self.yx as f32,
            self.xy as f32,
            self.yy as f32,
            self.x0 as f32,
            self.y0 as f32,
        )
    }
}
