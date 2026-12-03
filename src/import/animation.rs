use crate::skin::pure_memory::{Curve, Layer, PureMemory, Stripe};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Deserialize)]
struct Binding {
    path: u32,
    attribute: u32,
    #[serde(rename = "typeID")]
    class: u32,
}

// Each streamed frame starts with a timestamp and a count, followed by
// (channel index, cubic coefficients) for the properties keyed on that frame.
fn curves(words: &[u32], count: usize) -> Result<Vec<Curve>> {
    let mut input = words;
    let mut curves: Vec<_> = (0..count).map(|_| Curve(Vec::new())).collect();

    while !input.is_empty() {
        let ([time, keys], rest) = input
            .split_first_chunk::<2>()
            .context("incomplete animation frame")?;
        let time = f32::from_bits(*time);
        let len = (*keys as usize)
            .checked_mul(5)
            .context("invalid animation frame size")?;
        let (frame, rest) = rest
            .split_at_checked(len)
            .context("incomplete animation keys")?;
        input = rest;

        for &[channel, a, b, c, value] in frame.as_chunks::<5>().0 {
            let curve = curves
                .get_mut(channel as usize)
                .context("invalid animation channel")?;
            let key = [
                time.max(0.),
                f32::from_bits(a),
                f32::from_bits(b),
                f32::from_bits(c),
                f32::from_bits(value),
            ];
            ensure!(key.iter().all(|v| v.is_finite()), "invalid animation key");
            curve.0.push(key);
        }
    }
    Ok(curves)
}

pub(super) fn pure_memory(clip: &Value) -> Result<PureMemory> {
    let data = &clip["m_MuscleClip"]["m_Clip"]["data"]["m_StreamedClip"];
    let words: Vec<u32> = Vec::deserialize(&data["data"])?;
    let count = data["curveCount"]
        .as_u64()
        .context("missing streamed curves")?;
    let count = usize::try_from(count)?;
    ensure!(count <= words.len(), "invalid streamed curve count");
    let mut curves = curves(&words, count)?;

    let bindings: Vec<Binding> =
        Vec::deserialize(&clip["m_ClipBindingConstant"]["genericBindings"])?;
    let mut offsets = HashMap::new();
    let mut index = 0usize;
    for binding in bindings {
        offsets.insert((binding.path, binding.attribute), index);
        index += match (binding.class, binding.attribute) {
            (4, 1 | 3 | 4) => 3,
            (4, 2) => 4,
            _ => 1,
        };
    }

    let mut take = |path: &str, attr, axis: usize| -> Result<Curve> {
        let index = offsets
            .get(&(crc32fast::hash(path.as_bytes()), attr))
            .with_context(|| format!("missing animation binding for {path}"))?;
        let curve: &mut Curve = curves
            .get_mut(*index + axis)
            .context("missing streamed animation channel")?;
        ensure!(!curve.0.is_empty(), "empty animation channel for {path}");
        Ok(Curve(std::mem::take(&mut curve.0)))
    };

    let alpha = crc32fast::hash(b"m_Color.a");
    let dim = take("grey", alpha, 0)?;
    let mut layer = |path: &str, axis| -> Result<_> {
        Ok(Layer {
            scale: take(path, 3, axis)?,
            alpha: take(path, alpha, 0)?,
        })
    };
    let band = layer("sizeGroup/end_1", 1)?;
    let glow = layer("mid_p", 0)?;
    let title = layer("PM", 0)?;

    let mut stripe = |path| -> Result<_> {
        Ok(Stripe {
            x: take(path, crc32fast::hash(b"m_Pivot.x"), 0)?,
            y: take(path, crc32fast::hash(b"m_Pivot.y"), 0)?,
            alpha: take(path, alpha, 0)?,
        })
    };
    let seconds = clip["m_MuscleClip"]["m_StopTime"]
        .as_f64()
        .context("missing end time")?;
    let sample_rate = clip["m_SampleRate"]
        .as_f64()
        .context("missing animation sample rate")?;
    ensure!(
        seconds.is_finite() && seconds > 0. && sample_rate.is_finite() && sample_rate > 0.,
        "invalid Pure Memory clip timing"
    );
    // Unity stores its last authored frame as f32 seconds. Recover the frame
    // boundary so its rounding error cannot add a duplicate final video frame.
    let seconds = (seconds * sample_rate).round() / sample_rate;
    Ok(PureMemory {
        seconds,
        dim,
        band,
        glow,
        title,
        top: stripe("sizeGroup/t")?,
        bottom: stripe("sizeGroup/b")?,
    })
}
