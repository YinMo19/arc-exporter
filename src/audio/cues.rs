use super::{AudioFilter, Mix, RATE, Stereo, encode, pcm_samples};
use crate::assets;
use anyhow::{Context, Result, ensure};
use ffmpeg_next::{ChannelLayout, frame};

pub(super) struct Cue {
    pub time: f64,
    pub gain: f32,
    pub samples: Vec<Stereo>,
}

pub(super) fn load(mix: &Mix<'_>) -> Result<Vec<Cue>> {
    let mut cues = Vec::new();
    let gauge = mix
        .gauge
        .cue_times(mix.chart, mix.fps)
        .map(|(name, t)| (name, t - mix.start, mix.gauge_gain))
        .filter(|(_, t, _)| *t < mix.len);
    let ending = mix.shutter_at.into_iter().flat_map(|shutter| {
        [
            ("track_pure", mix.len, mix.gain),
            ("shutter_close", shutter, mix.gain),
        ]
    });

    for (name, time, gain) in gauge.chain(ending).filter(|&(_, _, gain)| gain > 0.) {
        let bytes = match assets::read("audio", &format!("{name}.f32le")) {
            Ok(bytes) => bytes,
            Err(e)
                if !matches!(name, "track_pure" | "shutter_close")
                    && e.downcast_ref::<std::io::Error>()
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
            let mut samples = pcm_samples(&bytes);
            if matches!(name, "track_pure" | "shutter_close") {
                // Both cues can ring through the closing motion. Fade only at the final cut.
                let limit = super::decode::at(mix.len + mix.lead_out - time).max(0) as usize;
                if limit < samples.len() {
                    samples.truncate(limit);
                    for (i, (l, r)) in samples.iter_mut().rev().take(480).enumerate() {
                        let gain = i as f32 / 480.;
                        *l *= gain;
                        *r *= gain;
                    }
                }
            }
            cues.push(Cue {
                time,
                gain,
                samples,
            });
        }
    }
    Ok(cues)
}

impl Cue {
    pub fn apply(&self, position: i64, block: &mut [Stereo]) {
        super::add_block(
            block,
            position,
            super::decode::at(self.time),
            &self.samples,
            self.gain,
        );
    }
}

// Convert the short effects once. Leave the original song in its native layout and sample clock.
pub(super) struct NativeCue {
    gain: f32,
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
            start: lead + (cue.time * f64::from(rate)).round() as i64,
            channels,
        })
    }

    pub fn apply(&self, frame: &mut frame::Audio) -> Result<()> {
        let position = frame
            .pts()
            .context("missing sample timestamp on the music track")?;
        let begin = position.max(self.start);
        let end =
            (position + frame.samples() as i64).min(self.start + self.channels[0].len() as i64);
        if begin >= end {
            return Ok(());
        }
        let count = (end - begin) as usize;
        let dst = (begin - position) as usize;
        let src = (begin - self.start) as usize;
        // The filter may share its buffer with the decoded input.
        let rc = unsafe { ffmpeg_next::ffi::av_frame_make_writable(frame.as_mut_ptr()) };
        if rc < 0 {
            return Err(ffmpeg_next::Error::from(rc).into());
        }
        let scale = f64::from(self.gain) * 2147483648.;
        for (index, data) in self.channels.iter().enumerate() {
            let out = &mut frame.plane_mut::<i32>(index)[dst..dst + count];
            for (sample, &cue) in out.iter_mut().zip(&data[src..src + count]) {
                *sample = (f64::from(*sample) + f64::from(cue) * scale).round() as i32;
            }
        }
        Ok(())
    }
}
