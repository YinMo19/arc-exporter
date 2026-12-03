pub(crate) mod pure_memory;
mod score;
mod selection;
mod storyboard;
mod text;
pub(crate) use selection::Selection;

use crate::assets;
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use rayon::prelude::*;
use std::{collections::HashMap, path::Path};

#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub uv: [f32; 4],
    pub aspect: f32,
}

pub struct Skin {
    pub story: crate::storyboard::Storyboard,
    pub story_sprites: Vec<storyboard::Item>,
    pub pixels: RgbaImage,
    pub track: RgbaImage,
    pub level_eleven: bool,
    pub diamond: Option<(&'static str, f32)>,
    pub combo_color: [u8; 4],
    pub side: Option<&'static str>,
    pub connection_color: [u8; 4],
    pub sprites: HashMap<String, Sprite>,
    pub score: [score::GlyphMetrics; 10],
}

pub(crate) fn label(font: &FontArc, fallback: &FontArc, text: &str, px: f32) -> RgbaImage {
    let f = font.as_scaled(PxScale::from(px));
    let mut x = 2.;
    let mut previous = None;
    let mut glyphs = Vec::new();

    for ch in text.chars().take(4096) {
        let missing = font.glyph_id(ch).0 == 0;
        let face = if missing { fallback } else { font };
        let scaled = face.as_scaled(px);
        let id = scaled.glyph_id(ch);

        if let Some((last, style)) = previous
            && style == missing
        {
            x += scaled.kern(last, id);
        }

        let mut glyph = scaled.scaled_glyph(ch);
        glyph.position = point(x, 2. + f.ascent());
        if let Some(shape) = face.outline_glyph(glyph) {
            glyphs.push(shape);
        }

        x += scaled.h_advance(id);
        previous = Some((id, missing));
    }

    let mut img = RgbaImage::from_pixel(
        x.ceil().max(1.) as u32 + 3,
        (f.height() + 6.).ceil() as u32,
        Rgba([255, 255, 255, 0]),
    );
    for g in glyphs {
        let b = g.px_bounds();
        g.draw(|x, y, a| {
            let xx = x as i32 + b.min.x as i32;
            let yy = y as i32 + b.min.y as i32;
            if xx >= 0 && yy >= 0 && xx < (img.width() as i32) && yy < (img.height() as i32) {
                img.put_pixel(
                    xx as u32,
                    yy as u32,
                    Rgba([255, 255, 255, (a * 255.).round() as u8]),
                );
            }
        });
    }
    img
}

const TEXTURES: &[&str] = &[
    "base_light",
    "TapNote",
    "HoldNote",
    "HoldNoteHighlight",
    "SkyInputLine",
    "SkyInputLabel",
    "track_critical_line",
    "track_critical_extra_dark",
    "bg_darken",
    "redline",
    "arcahv-srt",
    "arcahv-debris",
    "track_extralane_light",
    "track_lane_divider",
    "hit_pure",
    "tap_l",
    "sfx_l_note",
    "sfx_l_core",
    "note_sfx",
    "clear_pure",
    "end_back_p",
    "end_mid_p",
    "end_stripe_top_p",
    "end_stripe_bottom_p",
    "SongSelectRandom",
    "SongJacketLight",
    "Pause",
    "Info",
    "Info2",
    "auto",
    "hp_base",
    "hp_grid",
    "hp_bar_clear",
    "hp_bar",
    "hp_top",
    "hp_bar_overflow",
    "hp_bar_overflow_clear",
    "hp_glow",
    "hp_bar_hard",
    "hp_bar_chuni",
    "hp_bar_chuni_clear",
    "hp_bar_easy",
    "hp_bar_easy_clear",
    "hp_bar_grade",
    "hp_bar_tempest_up",
    "hp_bar_tempest_down",
    "hp_top_red",
    "note_light",
    "ArcTapShadow",
    "ArcBody",
    "ArcBodyHighlight",
    "ArcCap",
    "ShutterL",
    "ShutterR",
    "SongLoadShadow",
    "title_back",
    "DiffPast",
    "DiffPresent",
    "DiffFuture",
    "DiffBeyond",
    "dot_fr",
    "dot_pm",
    "ProgressGlow",
    "HeightIndicator",
    "particle_arc",
    "LaneHit",
];

pub(crate) fn load_texture(
    dir: Option<&Path>,
    selection: &Selection,
    key: &str,
) -> Result<(String, RgbaImage)> {
    let filename = selection.texture(key);
    let custom = dir
        .map(|d| d.join(format!("{filename}.png")))
        .filter(|p| p.is_file());
    if let Some(path) = custom {
        let bitmap = image::open(&path)
            .with_context(|| format!("reading skin texture {}", path.display()))?;
        return Ok((key.to_owned(), bitmap.into_rgba8()));
    }

    let bytes = assets::read("skin", &format!("{filename}.png"))?;
    let mut bitmap =
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?.into_rgba8();
    pure_memory::colorize(key, &mut bitmap);
    Ok((key.to_owned(), bitmap))
}

fn labels(
    title: &str,
    artist: &str,
    rating: &str,
    hud_scale: f32,
) -> Result<Vec<(String, RgbaImage)>> {
    let regular = assets::font("Kazesawa-Regular.ttf")?;
    let semibold = assets::font("Kazesawa-Semibold.ttf")?;
    let combo = assets::font("GeosansLight-Bold.ttf")?;
    let gauge = assets::font("Exo-SemiBold.ttf")?;
    let fallback = assets::font("NotoSansCJKsc-Regular.otf")?;

    let mut images = Vec::new();
    for (name, text, face) in [
        ("title", title, &regular),
        ("artist", artist, &semibold),
        ("rating", rating, &semibold),
        ("apostrophe", "'", &regular),
        ("music_label", "音乐", &regular),
    ] {
        let mut bitmap = label(face, &fallback, text, 92.);
        // Bake the HUD label at the output pixel grid. A single bilinear sample of
        // the full opening title can skip entire strokes when the panel compresses it.
        if let Some((height, limit)) = match name {
            "title" => Some((44., 304.)),
            "artist" => Some((36., 304.)),
            "rating" => Some((30., 57.)),
            _ => None,
        } {
            let aspect = bitmap.width() as f32 / bitmap.height() as f32;
            let width = (height * aspect).min(limit);
            // Subpixel placement on the canvas still needs coverage on either side
            // of a thin stroke. Keep two samples per output pixel within this atlas.
            let density = (2. * hud_scale).min(2044. / width.max(1.));
            let pixels = |v: f32| (v * density).round().max(1.) as u32;
            let hud = image::imageops::resize(
                &bitmap,
                pixels(width),
                pixels(height),
                image::imageops::FilterType::Lanczos3,
            );
            images.push((format!("hud_{name}"), hud));
        }
        if bitmap.width() > 2000 {
            bitmap = image::imageops::resize(
                &bitmap,
                2000,
                (bitmap.height() * 2000 / bitmap.width()).max(1),
                image::imageops::FilterType::Lanczos3,
            );
        }
        images.push((name.into(), bitmap));
    }

    for name in [
        "EX+", "[0]", "[1]", "[2]", "[3]", "[4]", "[5]", "[6]", "[7]", "[8]", "[9]", "[10]",
    ] {
        images.push((name.to_owned(), label(&gauge, &fallback, name, 100.)));
    }
    for (prefix, font) in [("combo", combo), ("hp", gauge)] {
        for digit in 0..10 {
            let text = digit.to_string();
            images.push((
                format!("{prefix}{digit}"),
                label(&font, &fallback, &text, 160.),
            ));
        }
    }
    Ok(images)
}

impl Skin {
    pub fn load(
        dir: Option<&Path>,
        selection: Selection,
        title: &str,
        artist: &str,
        (class, rating): (&str, &str),
        cover: Option<&Path>,
        hud_scale: f32,
    ) -> Result<Self> {
        let mut images = vec![(
            "white".to_owned(),
            RgbaImage::from_pixel(3, 3, Rgba([255; 4])),
        )];

        let textures = TEXTURES
            .par_iter()
            .filter(|key| selection.uses(key))
            .map(|&key| load_texture(dir, &selection, key))
            .collect::<Result<Vec<_>>>()?;
        images.extend(textures);

        if let Some((key, _)) = selection.diamond() {
            images.push(load_texture(dir, &selection, key)?);
        }
        if let Some(key) = selection.side() {
            images.push(load_texture(dir, &selection, key)?);
        }
        if let Some(path) = cover {
            images.push((
                "cover".into(),
                image::open(path)?.thumbnail(768, 768).into_rgba8(),
            ));
        }

        images.extend(labels(title, artist, rating, hud_scale)?);
        let (_, track) = load_texture(dir, &selection, "track")?;
        // ArcSkinManager stores distinct connection tints for light and conflict tracks.
        let connection_color = if selection.texture("tap_l") == "tap_d" {
            [170, 84, 160, 204]
        } else {
            [120, 200, 220, 204]
        };
        let score = score::ScoreAtlas::bake(hud_scale)?;
        images.extend(score.images);
        let sizes = storyboard::bake(&selection.story.assets, &mut images)?;
        let (pixels, sprites) = Self::pack(images)?;
        let story_sprites = sizes
            .into_iter()
            .enumerate()
            .map(|(i, size)| size.map(|s| (sprites[&format!("scene:{i}")], s)))
            .collect();
        let mut skin = Self {
            pixels,
            sprites,
            track,
            diamond: selection.diamond(),
            combo_color: selection.combo(),
            side: selection.side(),
            level_eleven: rating.contains("11"),
            connection_color,
            score: score.metrics,
            story_sprites,
            story: selection.story,
        };
        let badge = match class {
            "Past" => "DiffPast",
            "Present" => "DiffPresent",
            "Beyond" | "Eternal" => "DiffBeyond",
            _ => "DiffFuture",
        };
        skin.sprites.insert("badge".into(), skin.get(badge));
        if !skin.sprites.contains_key("cover") {
            skin.sprites
                .insert("cover".into(), skin.get("SongSelectRandom"));
        }
        Ok(skin)
    }

    fn pack(images: Vec<(String, RgbaImage)>) -> Result<(RgbaImage, HashMap<String, Sprite>)> {
        let (mut x, mut y, mut row) = (2, 2, 0);
        let mut placements = vec![];
        const W: u32 = 2048;

        for (_, im) in &images {
            ensure!(im.width() + 4 <= W, "skin texture too wide");
            if x + im.width() + 2 > W {
                x = 2;
                y += row + 4;
                row = 0
            }
            placements.push((x, y));
            x += im.width() + 4;
            row = row.max(im.height());
        }

        let height = y + row + 2;
        ensure!(height <= 16384, "skin atlas too large");

        let mut pixels = RgbaImage::new(W, height);
        let mut sprites = HashMap::new();
        for ((name, im), (x, y)) in images.into_iter().zip(placements) {
            image::imageops::replace(&mut pixels, &im, x.into(), y.into());
            let (w, h) = im.dimensions();
            // UVs cover the texel edges. Extrude the border so linear sampling also
            // works at fractional positions and on one-pixel-wide sprites.
            for row in 0..h {
                pixels.put_pixel(x - 1, y + row, *im.get_pixel(0, row));
                pixels.put_pixel(x + w, y + row, *im.get_pixel(w - 1, row));
            }
            for col in x - 1..=x + w {
                pixels.put_pixel(col, y - 1, *pixels.get_pixel(col, y));
                pixels.put_pixel(col, y + h, *pixels.get_pixel(col, y + h - 1));
            }
            let u = |x: f32| x / W as f32;
            let v = |x: f32| x / height as f32;
            sprites.insert(
                name,
                Sprite {
                    uv: [
                        u(x as f32),
                        v(y as f32),
                        u((x + w) as f32),
                        v((y + h) as f32),
                    ],
                    aspect: w as f32 / h as f32,
                },
            );
        }

        Ok((pixels, sprites))
    }

    pub fn get(&self, k: &str) -> Sprite {
        self.sprites[k]
    }
}
