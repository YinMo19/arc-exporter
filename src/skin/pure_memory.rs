use crate::assets;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub(crate) struct Curve(pub Vec<[f32; 5]>);

impl Curve {
    pub fn at(&self, seconds: f32) -> f32 {
        let end = self.0.partition_point(|key| key[0] <= seconds);
        let Some(&[start, a, b, c, value]) = self.0[..end].last() else {
            return self.0.first().map_or(0., |key| key[4]);
        };
        let dt = seconds - start;
        ((a * dt + b) * dt + c) * dt + value
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Layer {
    pub scale: Curve,
    pub alpha: Curve,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Stripe {
    pub x: Curve,
    pub y: Curve,
    pub alpha: Curve,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct PureMemory {
    pub seconds: f64,
    pub dim: Curve,
    pub band: Layer,
    pub glow: Layer,
    pub title: Layer,
    pub top: Stripe,
    pub bottom: Stripe,
}

impl PureMemory {
    pub fn load() -> Result<Self> {
        let clip: Self = serde_json::from_slice(&assets::read("skin", "pure_memory.json")?)
            .context("invalid Pure Memory animation in the imported skin")?;
        ensure!(
            clip.seconds.is_finite() && clip.seconds > 0.,
            "invalid Pure Memory duration"
        );
        Ok(clip)
    }
}

// Keep the imported cutouts and their antialiasing. The hold-frame reference
// uses deep blue stripes and a lighter blue-grey ribbon across the diamond.
pub(super) fn colorize(name: &str, bitmap: &mut image::RgbaImage) {
    let (pivot, left, right): (f32, [u8; 3], [u8; 3]) = match name {
        "end_stripe_top_p" => (0.35, [3, 64, 104], [3, 96, 154]),
        "end_stripe_bottom_p" => (0.65, [3, 64, 104], [3, 96, 154]),
        "end_back_p" => (0.5, [112, 150, 176], [152, 189, 210]),
        _ => return,
    };
    let width = bitmap.width() as f32;
    for (x, _, pixel) in bitmap.enumerate_pixels_mut() {
        let t = (0.5 + 2. * ((x as f32 + 0.5) / width - pivot)).clamp(0., 1.);
        for (channel, (l, r)) in pixel.0[..3].iter_mut().zip(left.into_iter().zip(right)) {
            *channel = (f32::from(l) + t * (f32::from(r) - f32::from(l))).round() as u8;
        }
    }
}
