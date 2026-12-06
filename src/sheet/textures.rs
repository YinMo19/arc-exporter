use super::canvas::Canvas;
use crate::{assets, project::Project, skin};
use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    ExtendedColorType, ImageEncoder, ImageFormat, RgbaImage,
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
};
use std::fmt::Write;

pub struct Textures {
    pub dark_track: bool,
    background: Option<(u32, u32)>,
    pub sky_fx: &'static str,
}

fn embed(
    sheet: &mut Canvas,
    id: &'static str,
    image: &RgbaImage,
    format: ImageFormat,
) -> Result<()> {
    let mut bytes = Vec::new();
    let (w, h) = image.dimensions();
    let mime = if format == ImageFormat::Jpeg {
        JpegEncoder::new_with_quality(&mut bytes, 86).encode_image(image)?;
        "image/jpeg"
    } else {
        let (compression, filter) = if sheet.raster.is_some() {
            (CompressionType::Uncompressed, FilterType::NoFilter)
        } else {
            (CompressionType::Default, FilterType::Adaptive)
        };
        PngEncoder::new_with_quality(&mut bytes, compression, filter).write_image(
            image,
            w,
            h,
            ExtendedColorType::Rgba8,
        )?;
        "image/png"
    };
    let aspect = if id == "jacket" {
        "xMidYMid meet"
    } else {
        "none"
    };
    write!(
        sheet.defs,
        r#"<image id="{id}" width="1" height="1" preserveAspectRatio="{aspect}" xlink:href=""#
    )
    .unwrap();
    if let Some(raster) = &mut sheet.raster {
        // usvg expands each <use>. A short key lets the expanded nodes share one image.
        let kind = if format == ImageFormat::Jpeg {
            resvg::usvg::ImageKind::JPEG(bytes.into())
        } else {
            resvg::usvg::ImageKind::PNG(bytes.into())
        };
        raster.images.insert(id, kind);
        sheet.defs.push_str(id);
    } else {
        write!(sheet.defs, "data:{mime};base64,").unwrap();
        STANDARD.encode_string(bytes, &mut sheet.defs);
    }
    sheet.defs.push_str("\"/>");
    Ok(())
}

impl Textures {
    pub fn load(
        project: &Project,
        cover: Option<&std::path::Path>,
        sheet: &mut Canvas,
    ) -> Result<Self> {
        let style = project.skin_selection(Default::default(), 0, false)?;
        let imported = assets::directory()?.join("skin").is_dir();
        let load = |name| skin::load_texture(None, &style, name).map(|(_, img)| img);
        let mut dark_track = false;
        if !imported {
            eprintln!(
                "Using plain chart symbols. Run arc-exporter import for Arcade-One textures."
            );
        }
        let mut art = vec![
            ("track", "rail", "#f8f9fa"),
            ("TapNote", "tap", "#4cb7d0"),
            ("HoldNote", "hold", "#84b9dc"),
            ("tap_l", "sky", "#a692c1"),
        ];
        if style.custom_hits {
            art.push(("sfx_l_note", "effect", "#b68a59"));
        }
        for (name, id, plain) in art {
            if imported {
                let mut img = load(name)?;
                if id == "rail" {
                    let (w, h) = img.dimensions();
                    let px = img.get_pixel(w / 2, h / 2).0;
                    dark_track = px[..3].iter().map(|&v| u16::from(v)).sum::<u16>() < 360;
                    let edge = w * super::EDGE / (4 * super::LANE + 2 * super::EDGE);
                    img = image::imageops::crop_imm(&img, edge, 0, w - 2 * edge, h).to_image();
                }
                embed(sheet, id, &img, ImageFormat::Png)?;
            } else {
                write!(
                    sheet.defs,
                    r#"<rect id="{id}" width="1" height="1" fill="{plain}"/>"#
                )
                .unwrap();
            }
        }
        if let Some(path) = cover {
            let img = image::open(path)
                .with_context(|| format!("reading jacket {}", path.display()))?
                .thumbnail(768, 768)
                .into_rgba8();
            let format = if img.pixels().any(|p| p[3] != 255) {
                ImageFormat::Png
            } else {
                ImageFormat::Jpeg
            };
            embed(sheet, "jacket", &img, format)?;
        }
        let background = if imported && let Ok(mut image) = load("base_light") {
            for p in image.pixels_mut() {
                let alpha = 0.19 * f32::from(p[3]) / 255.;
                for (c, base) in p.0[..3].iter_mut().zip(super::PAPER) {
                    *c =
                        (f32::from(base) + (f32::from(*c) - f32::from(base)) * alpha).round() as u8;
                }
                p[3] = 255;
            }
            embed(sheet, "bg", &image, ImageFormat::Jpeg)?;
            Some(image.dimensions())
        } else {
            None
        };
        Ok(Self {
            dark_track,
            background,
            sky_fx: if style.custom_hits { "effect" } else { "sky" },
        })
    }
    pub fn backdrop(&self, sheet: &mut Canvas) {
        if let Some((w, h)) = self.background {
            let (sw, sh) = (sheet.width as f32, sheet.height as f32);
            let k = (sw / w as f32).max(sh / h as f32);
            let (w, h) = (w as f32 * k, h as f32 * k);
            sheet.sprite("bg", [(sw - w) / 2., (sh - h) / 2., w, h], 1.);
        }
    }
}
