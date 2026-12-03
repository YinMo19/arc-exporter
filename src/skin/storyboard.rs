use super::{Sprite, text::Fonts};
use crate::storyboard::Asset;
use anyhow::{Context, Result, ensure};
use image::{GenericImageView, RgbaImage};
type Images = Vec<(String, RgbaImage)>;
pub type Item = Option<(Sprite, [f32; 2])>;

pub fn bake(assets: &[Asset], images: &mut Images) -> Result<Vec<Option<[f32; 2]>>> {
    let mut sizes = Vec::with_capacity(assets.len());
    let mut fonts = None;
    let mut area = 0u64;
    for (i, asset) in assets.iter().enumerate() {
        let (bitmap, size) = match asset {
            Asset::Empty => {
                sizes.push(None);
                continue;
            }
            Asset::Image(path) => {
                let reader = image::ImageReader::open(path)?.with_guessed_format()?;
                let (w, h) = reader.into_dimensions()?;
                ensure!(
                    u64::from(w) * u64::from(h) <= 32_000_000,
                    "scene image too large"
                );
                let im = image::open(path)
                    .with_context(|| format!("loading scene image {}", path.display()))?;
                let (w, h) = im.dimensions();
                let bitmap = if w > 2044 || h > 2044 {
                    im.thumbnail(2044, 2044)
                } else {
                    im
                };
                (bitmap.into_rgba8(), [w as f32 / 0.625, h as f32 / 0.625])
            }
            Asset::Text(text, layout) => {
                if fonts.is_none() {
                    fonts = Some(Fonts::new()?);
                }
                let bitmap = fonts.as_mut().unwrap().render(text, layout)?;
                let dims = [bitmap.width() as f32, bitmap.height() as f32];
                let bitmap = if bitmap.width() > 2044 || bitmap.height() > 2044 {
                    image::imageops::thumbnail(&bitmap, 2044, 2044)
                } else {
                    bitmap
                };
                (bitmap, dims)
            }
        };
        area += u64::from(bitmap.width()) * u64::from(bitmap.height());
        ensure!(area <= 24_000_000, "scene assets exceed texture budget");
        images.push((format!("scene:{i}"), bitmap));
        sizes.push(Some(size));
    }
    Ok(sizes)
}
