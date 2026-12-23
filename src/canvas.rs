//! A small software renderer: rounded rectangles and text into a pixel buffer. Avoiding a GPU
//! toolkit keeps the app tiny and leaves the graphics card entirely to the game.

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont};
use std::collections::HashMap;

/// 0xRRGGBB.
pub type Color = u32;

/// In logical pixels; the canvas applies the display scale.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(self, by: f32) -> Rect {
        rect(self.x + by, self.y + by, self.w - 2.0 * by, self.h - 2.0 * by)
    }
    fn middle(self) -> f32 {
        self.y + self.h / 2.0
    }
}

struct Glyph {
    left: i32,
    top: i32,
    width: usize,
    coverage: Vec<u8>,
}

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Rows top to bottom, 0x00RRGGBB, which is BGRX in memory on both platforms.
    pub pixels: Vec<u32>,
    scale: f32,
    font: FontRef<'static>,
    glyphs: HashMap<(GlyphId, u32), Glyph>,
}

impl Canvas {
    /// `size` is in logical pixels.
    pub fn new(size: (f32, f32), scale: f32) -> Canvas {
        let font = FontRef::try_from_slice(include_bytes!("../assets/Inter-Medium-subset.ttf"))
            .expect("bundled font is valid");
        let (width, height) = physical(size, scale);
        let pixels = vec![0; width * height];
        Canvas { width, height, pixels, scale, font, glyphs: HashMap::new() }
    }

    pub fn clear(&mut self, color: Color) {
        self.pixels.fill(color);
    }

    pub fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.shape(r, radius, None, color);
    }

    pub fn outline(&mut self, r: Rect, radius: f32, thickness: f32, color: Color) {
        self.shape(r, radius, Some(thickness), color);
    }

    fn shape(&mut self, r: Rect, radius: f32, thickness: Option<f32>, color: Color) {
        let s = self.scale;
        // Snap edges to whole pixels so straight sides stay crisp at fractional scales.
        let (x0, y0) = ((r.x * s).round(), (r.y * s).round());
        let (x1, y1) = (((r.x + r.w) * s).round(), ((r.y + r.h) * s).round());
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let radius = (radius * s).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
        let (hx, hy) = ((x1 - x0) / 2.0 - radius, (y1 - y0) / 2.0 - radius);
        let thickness = thickness.map(|t| (t * s).round().max(1.0));
        for py in y0.max(0.0) as usize..(y1.max(0.0) as usize).min(self.height) {
            for px in x0.max(0.0) as usize..(x1.max(0.0) as usize).min(self.width) {
                // Signed distance to the rounded rectangle, negative inside.
                let qx = (px as f32 + 0.5 - cx).abs() - hx;
                let qy = (py as f32 + 0.5 - cy).abs() - hy;
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                let mut cover = (0.5 - d).clamp(0.0, 1.0);
                if let Some(t) = thickness {
                    cover = cover.min((d + t + 0.5).clamp(0.0, 1.0));
                }
                self.blend(px, py, color, (cover * 255.0) as u32);
            }
        }
    }

    fn blend(&mut self, x: usize, y: usize, color: Color, alpha: u32) {
        let pixel = &mut self.pixels[y * self.width + x];
        let mix = |shift: u32| {
            let (from, to) = (*pixel >> shift & 0xFF, color >> shift & 0xFF);
            ((from * (255 - alpha) + to * alpha + 127) / 255) << shift
        };
        *pixel = mix(16) | mix(8) | mix(0);
    }

    fn glyph_id(&self, c: char) -> GlyphId {
        match self.font.glyph_id(c) {
            // Scripts the bundled font lacks show as boxes rather than vanishing.
            GlyphId(0) => self.font.glyph_id('\u{25A1}'),
            id => id,
        }
    }

    pub fn measure(&self, text: &str, size: f32) -> f32 {
        let font = self.font.as_scaled(PxScale::from(self.px(size)));
        text.chars().map(|c| font.h_advance(self.glyph_id(c))).sum::<f32>() / self.scale
    }

    fn px(&self, size: f32) -> f32 {
        // ab_glyph scales by line height; convert so `size` is the usual em size.
        let em = self.font.height_unscaled() / self.font.units_per_em().unwrap_or(1000.0);
        size * self.scale * em
    }

    /// Draw text vertically centred on `r`, starting at its left edge and cut to its width.
    pub fn text(&mut self, r: Rect, text: &str, size: f32, color: Color) {
        let text = self.fit(text, size, r.w);
        let px = self.px(size);
        let cap = self.font.as_scaled(PxScale::from(px)).ascent() * 0.75;
        let baseline = (r.middle() * self.scale + cap / 2.0).round();
        let mut x = r.x * self.scale;
        for c in text.chars() {
            let id = self.glyph_id(c);
            self.glyph(id, px, x.round() as i32, baseline as i32, color);
            x += self.font.as_scaled(PxScale::from(px)).h_advance(id);
        }
    }

    pub fn text_centered(&mut self, r: Rect, text: &str, size: f32, color: Color) {
        let x = r.x + ((r.w - self.measure(text, size)) / 2.0).max(0.0);
        self.text(rect(x, r.y, r.w, r.h), text, size, color);
    }

    fn fit(&self, text: &str, size: f32, width: f32) -> String {
        if self.measure(text, size) <= width + 0.5 {
            return text.to_owned();
        }
        let mut cut: String = text.to_owned();
        while cut.pop().is_some() {
            let candidate = format!("{}…", cut.trim_end());
            if self.measure(&candidate, size) <= width {
                return candidate;
            }
        }
        String::new()
    }

    fn glyph(&mut self, id: GlyphId, px: f32, x: i32, y: i32, color: Color) {
        let key = (id, px.to_bits());
        if !self.glyphs.contains_key(&key) {
            let glyph = match self.font.outline_glyph(id.with_scale(PxScale::from(px))) {
                None => Glyph { left: 0, top: 0, width: 0, coverage: Vec::new() },
                Some(outline) => {
                    let b = outline.px_bounds();
                    let width = b.width() as usize;
                    let mut coverage = vec![0; width * b.height() as usize];
                    outline.draw(|gx, gy, c| {
                        coverage[gy as usize * width + gx as usize] = (c * 255.0).min(255.0) as u8;
                    });
                    Glyph { left: b.min.x as i32, top: b.min.y as i32, width, coverage }
                }
            };
            self.glyphs.insert(key, glyph);
        }
        let glyphs = std::mem::take(&mut self.glyphs);
        let g = &glyphs[&key];
        for (i, &c) in g.coverage.iter().enumerate().filter(|(_, c)| **c > 0) {
            let gx = x + g.left + (i % g.width) as i32;
            let gy = y + g.top + (i / g.width) as i32;
            if gx >= 0 && gy >= 0 && (gx as usize) < self.width && (gy as usize) < self.height {
                self.blend(gx as usize, gy as usize, color, c as u32);
            }
        }
        self.glyphs = glyphs;
    }
}

pub fn physical((w, h): (f32, f32), scale: f32) -> (usize, usize) {
    ((w * scale).round() as usize, (h * scale).round() as usize)
}
