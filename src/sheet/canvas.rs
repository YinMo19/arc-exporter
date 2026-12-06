use super::raster::Raster;
use crate::assets;
use ab_glyph::{Font, FontArc, GlyphId, OutlineCurve};
use anyhow::{Context, Result};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    fs,
    path::PathBuf,
};

pub type Ink = [u8; 3];
pub const INK: Ink = [24, 30, 36];
pub const MUTED: Ink = [57, 69, 77];
pub const PAPER: Ink = [187, 200, 207];

pub fn color([r, g, b]: Ink) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub struct Fonts {
    main: FontArc,
    fallback: FontArc,
}
impl Fonts {
    pub fn load() -> Result<Self> {
        #[cfg(target_os = "macos")]
        let system = PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf");
        #[cfg(windows)]
        let system =
            PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
                .join("Fonts/segoeui.ttf");
        let main = assets::font("GeosansLight-Bold.ttf")
            .or_else(|_| FontArc::try_from_vec(fs::read(system)?).context("loading chart font"))?;
        let fallback = assets::font("NotoSansCJKsc-Regular.otf").unwrap_or_else(|_| main.clone());
        Ok(Self { main, fallback })
    }
}

fn xml(text: &str) -> String {
    text.chars()
        .filter(|&c| c >= ' ' || matches!(c, '\n' | '\t' | '\r'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub raster: Option<Raster>,
    pub defs: String,
    pub body: String,
    labels: HashMap<String, (usize, f32)>,
    glyphs: HashSet<(bool, GlyphId)>,
    next_id: usize,
}

impl Canvas {
    pub fn new(width: u32, height: u32, raster: Option<Raster>) -> Self {
        Self {
            width,
            height,
            raster,
            defs: String::new(),
            body: String::new(),
            labels: HashMap::new(),
            glyphs: HashSet::new(),
            next_id: 0,
        }
    }
    pub fn id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    pub fn finish(self) -> (String, Option<Raster>) {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{}" height="{}" viewBox="0 0 {} {}"><defs>{}</defs>{}</svg>"##,
            self.width, self.height, self.width, self.height, self.defs, self.body
        );
        (svg, self.raster)
    }
    pub fn column(&mut self, x: u32, y: u32, w: u32, h: u32) {
        if let Some(raster) = &mut self.raster {
            raster.column_starts.push(x);
        }
        let id = self.id();
        write!(
            self.defs,
            r#"<clipPath id="c{id}"><rect width="{w}" height="{h}"/></clipPath>"#
        )
        .unwrap();
        write!(
            self.body,
            r#"<g transform="translate({x} {y})" clip-path="url(#c{id})">"#
        )
        .unwrap();
    }
    pub fn end_group(&mut self) {
        self.body.push_str("</g>");
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Ink) {
        if w > 0. && h > 0. {
            write!(
                self.body,
                r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" fill="{}"/>"#,
                color(ink)
            )
            .unwrap();
        }
    }
    pub fn line(&mut self, (x, y): (f32, f32), (u, v): (f32, f32), w: f32, ink: Ink) {
        write!(self.body,r#"<path d="M{x:.2} {y:.2}L{u:.2} {v:.2}" fill="none" stroke="{}" stroke-width="{w}" stroke-linecap="round"/>"#,color(ink)).unwrap();
    }
    // Textures are defined once in a unit square and referenced by every occurrence.
    pub fn sprite(&mut self, id: &str, [x, y, w, h]: [f32; 4], opacity: f32) {
        if w > 0. && h > 0. {
            write!(self.body,r##"<use xlink:href="#{id}" transform="translate({x:.3} {y:.3}) scale({w:.3} {h:.3})" opacity="{opacity:.3}"/>"##).unwrap();
        }
    }

    fn glyph(&mut self, font: &FontArc, fallback: bool, id: GlyphId) {
        if !self.glyphs.insert((fallback, id)) {
            return;
        }
        let mut path = String::new();
        let mut end = None;
        if let Some(outline) = font.outline(id) {
            for curve in outline.curves {
                let start = match curve {
                    OutlineCurve::Line(p, _)
                    | OutlineCurve::Quad(p, _, _)
                    | OutlineCurve::Cubic(p, _, _, _) => p,
                };
                if end != Some(start) {
                    if end.is_some() {
                        path.push('Z');
                    }
                    write!(path, "M{} {}", start.x, start.y).unwrap();
                }
                let last = match curve {
                    OutlineCurve::Line(_, p) => {
                        write!(path, "L{} {}", p.x, p.y).unwrap();
                        p
                    }
                    OutlineCurve::Quad(_, q, p) => {
                        write!(path, "Q{} {} {} {}", q.x, q.y, p.x, p.y).unwrap();
                        p
                    }
                    OutlineCurve::Cubic(_, q, r, p) => {
                        write!(path, "C{} {} {} {} {} {}", q.x, q.y, r.x, r.y, p.x, p.y).unwrap();
                        p
                    }
                };
                end = Some(last);
            }
            if end.is_some() {
                path.push('Z');
            }
        }
        let scale = 1000. / font.height_unscaled();
        write!(
            self.defs,
            r#"<path id="g{}_{}" transform="scale({scale:.7} -{scale:.7})" d="{path}"/>"#,
            u8::from(fallback),
            id.0
        )
        .unwrap();
    }

    // Cache outlines and complete labels; common rhythms need only a single <use>.
    fn label(&mut self, fonts: &Fonts, text: &str) -> (usize, f32) {
        if let Some(&entry) = self.labels.get(text) {
            return entry;
        }
        let mut glyphs = String::new();
        let mut x = 0.;
        let mut previous = None;
        for c in text.chars().take(4096) {
            let fallback = fonts.main.glyph_id(c).0 == 0;
            let font = if fallback {
                &fonts.fallback
            } else {
                &fonts.main
            };
            let id = font.glyph_id(c);
            let scale = 1000. / font.height_unscaled();
            if let Some((last, face)) = previous
                && face == fallback
            {
                x += font.kern_unscaled(last, id) * scale;
            }
            if !c.is_whitespace() {
                self.glyph(font, fallback, id);
                write!(
                    glyphs,
                    r##"<use xlink:href="#g{}_{}" x="{x:.2}"/>"##,
                    u8::from(fallback),
                    id.0
                )
                .unwrap();
            }
            x += font.h_advance_unscaled(id) * scale;
            previous = Some((id, fallback));
        }
        let id = self.labels.len();
        write!(
            self.defs,
            r#"<g id="t{id}"><title>{}</title>{glyphs}</g>"#,
            xml(text)
        )
        .unwrap();
        self.labels.insert(text.to_owned(), (id, x));
        (id, x)
    }
    pub fn text(
        &mut self,
        fonts: &Fonts,
        (x, y): (u32, u32),
        text: &str,
        size: f32,
        ink: Ink,
        max_width: u32,
    ) {
        let (id, advance) = self.label(fonts, text);
        let scale = (size / 1000.).min(max_width.saturating_sub(3) as f32 / advance.max(1.));
        self.place_label(fonts, id, (x as f32 + 1., y), scale, ink);
    }
    pub fn right_text(
        &mut self,
        fonts: &Fonts,
        (right, y): (u32, u32),
        text: &str,
        size: f32,
        ink: Ink,
    ) {
        let (id, advance) = self.label(fonts, text);
        let scale = size / 1000.;
        self.place_label(
            fonts,
            id,
            (right as f32 - advance * scale - 1., y),
            scale,
            ink,
        );
    }
    fn place_label(&mut self, fonts: &Fonts, id: usize, (x, y): (f32, u32), scale: f32, ink: Ink) {
        let baseline = y as f32
            + 1.
            + 1000. * scale * fonts.main.ascent_unscaled() / fonts.main.height_unscaled();
        write!(self.body,r##"<use xlink:href="#t{id}" transform="translate({x:.2} {baseline:.2}) scale({scale:.7})" fill="{}"/>"##,color(ink)).unwrap();
    }
}
