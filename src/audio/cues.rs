use super::{AudioFilter, Mix, RATE, Stereo, encode, pcm_samples};
use crate::assets;
use anyhow::{Context, Result, ensure};
use ffmpeg_next::{ChannelLayout, frame};

pub(super) struct Cue {
    pub time: f64,
    pub gain: f32,
    pub samples: Vec<Stereo>,
    repeat: bool,
}

pub(super) fn load(mix: &Mix<'_>) -> Result<Vec<Cue>> {
    let mut cues = Vec::new();
    let gauge = mix
        .gauge
        .cue_times(mix.chart, mix.fps)
        .map(|(name, t)| (name, t - mix.start, mix.gauge_gain))
        .filter(|(_, t, _)| *t < mix.len);
    let ending = [
        ("track_pure", 0.),
        ("shutter_close", 2.95),
        ("res_full", 4.2),
        ("grade_appear", 4.2),
        ("res_loop", 4.2 + 1511. / 60.),
    ]
    .into_iter()
    .filter(|&(_, delta)| delta < mix.lead_out)
    .map(|(name, delta)| (name, mix.len + delta, mix.gain));

    for (name, time, gain) in gauge.chain(ending).filter(|&(_, _, gain)| gain > 0.) {
        let bytes = match assets::read("audio", &format!("{name}.f32le")) {
            Ok(bytes) => bytes,
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                eprintln!(
                    "Missing sound {name}. Run arc-exporter import to refresh your asset pack."
                );
                continue;
            }
            Err(e) => return Err(e),
        };
        ensure!(
            !bytes.is_empty() && bytes.len() % 8 == 0,
            "invalid {name} stereo PCM"
        );
        if time + (bytes.len() / 8) as f64 / f64::from(RATE) > 0. {
            cues.push(Cue {
                time,
                gain,
                samples: {
                    let mut samples = pcm_samples(&bytes);
                    if name == "res_full" {
                        samples.truncate(1511 * 800);
                    }
                    samples
                },
                repeat: name == "res_loop",
            });
        }
    }
    Ok(cues)
}

// Visit the contiguous spans of one effect that overlap this output block.
fn spans(
    position: i64,
    count: usize,
    start: i64,
    len: usize,
    repeat: bool,
    mut visit: impl FnMut(usize, usize, usize),
) {
    if len == 0 {
        return;
    }
    let mut at = position.max(start);
    let end = position + count as i64;
    while at < end {
        let elapsed = (at - start) as usize;
        if !repeat && elapsed >= len {
            break;
        }
        let source = elapsed % len;
        let take = (len - source).min((end - at) as usize);
        visit((at - position) as usize, source, take);
        at += take as i64;
    }
}

impl Cue {
    pub fn apply(&self, position: i64, block: &mut [Stereo]) {
        spans(
            position,
            block.len(),
            super::decode::at(self.time),
            self.samples.len(),
            self.repeat,
            |dst, src, n| {
                for ((l, r), (sl, sr)) in block[dst..dst + n]
                    .iter_mut()
                    .zip(&self.samples[src..src + n])
                {
                    *l += sl * self.gain;
                    *r += sr * self.gain;
                }
            },
        );
    }
}

// Convert the short effects once. Leave the original song in its native layout and sample clock.
pub(super) struct NativeCue {
    gain: f32,
    repeat: bool,
    start: i64,
    channels: Vec<Vec<f32>>,
}

impl NativeCue {
    pub fn new(cue: &Cue, rate: u32, layout: ChannelLayout, lead: i64) -> Result<Self> {
        let effects = format!(
            "aformat=sample_fmts=fltp:sample_rates={rate}:channel_layouts=0x{:x}",
            layout.bits()
        );
        let mut filter = AudioFilter::new(encode::STEREO_INPUT, &effects)?;
        filter.push(&encode::stereo_frame(&cue.samples, 0))?;
        filter.finish()?;

        let mut channels = vec![Vec::new(); layout.channels() as usize];
        filter.drain(|frame| {
            for (index, data) in channels.iter_mut().enumerate() {
                data.extend_from_slice(frame.plane::<f32>(index));
            }
            Ok(())
        })?;

        Ok(Self {
            gain: cue.gain,
            repeat: cue.repeat,
            start: lead + (cue.time * f64::from(rate)).round() as i64,
            channels,
        })
    }

    pub fn apply(&self, frame: &mut frame::Audio) -> Result<()> {
        let position = frame
            .pts()
            .context("missing sample timestamp on the music track")?;
        if position + frame.samples() as i64 <= self.start
            || (!self.repeat && position >= self.start + self.channels[0].len() as i64)
        {
            return Ok(());
        }
        // The filter may share its buffer with the decoded input.
        let rc = unsafe { ffmpeg_next::ffi::av_frame_make_writable(frame.as_mut_ptr()) };
        if rc < 0 {
            return Err(ffmpeg_next::Error::from(rc).into());
        }
        let scale = f64::from(self.gain) * 2147483648.;
        let samples = frame.samples();
        for (index, data) in self.channels.iter().enumerate() {
            let out = frame.plane_mut::<i32>(index);
            spans(
                position,
                samples,
                self.start,
                data.len(),
                self.repeat,
                |dst, src, n| {
                    for (o, &v) in out[dst..dst + n].iter_mut().zip(&data[src..src + n]) {
                        *o = (f64::from(*o) + f64::from(v) * scale).round() as i32;
                    }
                },
            );
        }
        Ok(())
    }
}
