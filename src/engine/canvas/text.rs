//! Text: fonts, measurements and glyph outlines.
use tiny_skia::{FillRule, Path, PathBuilder, Transform};

use super::path::{empty_path, last_point};
use super::{Context, FontExtents, Seg, TextExtents};

impl Context {
    // text
    pub fn select_font_face(&mut self, name: &str, slant: i32, weight: i32) {
        self.gs.font.family = name.to_string();
        self.gs.font.bold = weight == 1;
        self.gs.font.italic = slant != 0;
    }

    pub fn set_font_size(&mut self, size: f64) {
        self.gs.font.size = size;
    }

    pub fn text_extents(&self, text: &str) -> TextExtents {
        self.fonts.text_extents(&self.gs.font, text)
    }

    pub fn font_extents(&self) -> FontExtents {
        self.fonts.font_extents(&self.gs.font)
    }

    /// The glyph outlines of `text` placed at the current point, in device space, and its advance.
    fn text_outline(&self, text: &str) -> Option<(Path, f64)> {
        let size = self.gs.font.size;
        if size <= 0.0 || text.is_empty() {
            return None;
        }
        let (ux, uy) = self.current_point().unwrap_or((0.0, 0.0));
        let laid = self.fonts.layout(&self.gs.font, text);
        let mut builder = PathBuilder::new();
        let mut any = false;
        for glyph in &laid.glyphs {
            let Some(outline) = &glyph.path else { continue };
            let mut m = self.gs.ctm;
            m.translate(ux + glyph.x * size, uy);
            m.scale(size, -size);
            if let Some(moved) = outline.as_ref().clone().transform(m.to_transform()) {
                builder.push_path(&moved);
                any = true;
            }
        }
        let advance = laid.advance * size;
        if !any {
            return Some((empty_path(), advance));
        }
        builder.finish().map(|p| (p, advance))
    }

    pub fn show_text(&mut self, text: &str) {
        let Some((outline, advance)) = self.text_outline(text) else { return };
        if outline.len() > 1 {
            self.with_paint(1.0, |pixmap, paint, mask| {
                pixmap.fill_path(&outline, paint, FillRule::Winding, Transform::identity(), mask);
            });
        }
        let (ux, uy) = self.current_point().unwrap_or((0.0, 0.0));
        self.move_to(ux + advance, uy);
    }

    pub fn text_path(&mut self, text: &str) {
        let Some((outline, advance)) = self.text_outline(text) else { return };
        let (ux, uy) = self.current_point().unwrap_or((0.0, 0.0));
        for seg in outline.segments() {
            use tiny_skia::PathSegment as S;
            match seg {
                S::MoveTo(p) => self.path.push(Seg::Move(p.x as f64, p.y as f64)),
                S::LineTo(p) => self.path.push(Seg::Line(p.x as f64, p.y as f64)),
                S::QuadTo(c, p) => {
                    // elevate to a cubic from the previous point
                    let (x0, y0) = last_point(&self.path);
                    let (cx, cy, px, py) = (c.x as f64, c.y as f64, p.x as f64, p.y as f64);
                    self.path.push(Seg::Cubic(
                        x0 + 2.0 / 3.0 * (cx - x0),
                        y0 + 2.0 / 3.0 * (cy - y0),
                        px + 2.0 / 3.0 * (cx - px),
                        py + 2.0 / 3.0 * (cy - py),
                        px,
                        py,
                    ));
                }
                S::CubicTo(a, b, c) => self
                    .path
                    .push(Seg::Cubic(a.x as f64, a.y as f64, b.x as f64, b.y as f64, c.x as f64, c.y as f64)),
                S::Close => self.path.push(Seg::Close),
            }
        }
        self.move_to(ux + advance, uy);
    }
}
