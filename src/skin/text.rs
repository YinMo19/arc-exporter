use super::label;
use crate::{assets, storyboard::Layout};
use ab_glyph::{Font, FontArc, ScaleFont};
use anyhow::Result;
use image::RgbaImage;
use std::collections::HashMap;

pub struct Fonts {
    fallback: FontArc,
    faces: HashMap<String, FontArc>,
}
impl Fonts {
    pub fn new() -> Result<Self> {
        Ok(Self {
            fallback: assets::font("NotoSansCJKsc-Regular.otf")?,
            faces: HashMap::new(),
        })
    }

    pub fn render(&mut self, text: &str, layout: &Layout) -> Result<RgbaImage> {
        let name = match layout.font.trim_end_matches(".ttf") {
            "Exo-Regular" | "Exo-SemiBold" | "Kazesawa-Semibold" | "GeosansLight-Bold" => {
                layout.font.trim_end_matches(".ttf")
            }
            _ => "Kazesawa-Regular",
        };
        if !self.faces.contains_key(name) {
            self.faces
                .insert(name.into(), assets::font(&format!("{name}.ttf"))?);
        }
        let face = &self.faces[name];
        let size = f32::from(layout.size);
        let width = u32::from(layout.width);
        let mut rows = Vec::new();
        let mut row = String::new();
        let mut advance = 0.;
        for c in text.chars().take(4096) {
            let f = if face.glyph_id(c).0 == 0 {
                &self.fallback
            } else {
                face
            };
            let glyph = f.as_scaled(size).h_advance(f.glyph_id(c));
            if c == '\n'
                || (!layout.overflow
                    && width > 0
                    && advance + glyph > width as f32
                    && !row.is_empty())
            {
                rows.push(std::mem::take(&mut row));
                advance = 0.;
                if c == '\n' {
                    continue;
                }
            }
            row.push(c);
            advance += glyph;
        }
        rows.push(row);
        let stride = (size * f32::from(layout.spacing) / 100.).round().max(1.) as u32;
        let natural_height = (rows.len() - 1) as u32 * stride + size as u32 + 6;
        let height = if layout.overflow {
            natural_height.max(layout.height.into())
        } else if layout.height > 0 {
            layout.height.into()
        } else {
            natural_height
        };
        let mut width = width;
        if layout.overflow || width == 0 {
            for row in &rows {
                let w = row
                    .chars()
                    .map(|c| {
                        let f = if face.glyph_id(c).0 == 0 {
                            &self.fallback
                        } else {
                            face
                        };
                        f.as_scaled(size).h_advance(f.glyph_id(c))
                    })
                    .sum::<f32>();
                width = width.max(w.ceil() as u32 + 5);
            }
        }
        anyhow::ensure!(
            width <= 8192 && height <= 8192 && u64::from(width) * u64::from(height) <= 16_000_000,
            "scene text bounds too large"
        );
        let mut image = RgbaImage::new(width.max(1), height.max(1));
        let align = |outer: u32, inner: u32, edge: u8| {
            (i64::from(outer) - i64::from(inner)) * i64::from(edge) / 2
        };
        let mut y = align(height, natural_height, layout.alignment[1]);
        for row in rows {
            if y < height as i64 && y + i64::from(layout.size) + 6 > 0 && !row.is_empty() {
                let line = label(face, &self.fallback, &row, size);
                image::imageops::overlay(
                    &mut image,
                    &line,
                    align(width, line.width(), layout.alignment[0]),
                    y,
                );
            }
            y += i64::from(stride);
        }
        Ok(image)
    }
}
