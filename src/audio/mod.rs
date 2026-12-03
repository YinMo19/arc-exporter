mod decode;
mod encode;
mod filter;
mod levels;
pub(crate) use levels::Levels;
mod cues;
mod original;

use crate::assets;
use crate::chart::{Chart, Sound, gauge::Gauge};
use anyhow::{Result, ensure};
pub(crate) use decode::{duration, read};
pub(crate) use encode::Track;
pub(crate) use filter::AudioFilter;
use rayon::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

const RATE: i32 = 48_000;
type Stereo = (f32, f32);

fn pcm_samples(bytes: &[u8]) -> Vec<Stereo> {
    let (channels, _) = bytes.as_chunks::<4>();
    let (stereo, _) = channels.as_chunks::<2>();
    stereo
        .iter()
        .map(|&[left, right]| (f32::from_le_bytes(left), f32::from_le_bytes(right)))
        .collect()
}

fn custom_sound(dir: &Path, name: &str) -> Result<PathBuf> {
    let stem = name.strip_suffix("_wav").unwrap_or(name);
    let mut components = Path::new(stem).components();
    ensure!(
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none(),
        "invalid effect name {name}"
    );

    Ok(dir.join(format!("{stem}.wav")))
}

fn load_sound(key: &Sound, dir: &Path, app: Option<&Path>) -> Result<Vec<Stereo>> {
    let path = match (key, app) {
        (Sound::Tap, None) => return Ok(pcm_samples(&assets::read("audio", "tap.f32le")?)),
        (Sound::Arc, None) => return Ok(pcm_samples(&assets::read("audio", "arc.f32le")?)),
        (Sound::Tap, Some(app)) => {
            crate::import::data_directory(app).join("StreamingAssets/tap.wav")
        }
        (Sound::Arc, Some(app)) => {
            crate::import::data_directory(app).join("StreamingAssets/arc.wav")
        }
        (Sound::Custom(name), _) => custom_sound(dir, name)?,
    };

    let mut samples = Vec::new();
    decode::read(&path, 0..i64::MAX, |block| {
        samples.extend_from_slice(block);
        Ok(())
    })?;
    Ok(samples)
}

fn add_block(dst: &mut [Stereo], position: i64, onset: i64, src: &[Stereo], gain: f32) {
    let begin = position.max(onset);
    let end = (position + dst.len() as i64).min(onset + src.len() as i64);
    if begin >= end {
        return;
    }

    let target = (begin - position) as usize;
    let source = (begin - onset) as usize;
    let count = (end - begin) as usize;

    for ((left, right), (l, r)) in dst[target..target + count]
        .iter_mut()
        .zip(&src[source..source + count])
    {
        *left += l * gain;
        *right += r * gain;
    }
}

struct Impacts<'a> {
    sounds: HashMap<&'a Sound, Vec<Stereo>>,
    events: Vec<(i64, &'a Sound)>,
    longest: i64,
    gain: f32,
}

impl<'a> Impacts<'a> {
    fn prepare(mix: &Mix<'a>) -> Result<Self> {
        let start = decode::at(mix.start);
        let end = decode::at(mix.len);
        let events: Vec<_> = mix
            .chart
            .sounds
            .iter()
            .map(|(t, s)| {
                (
                    (i64::from(*t) + i64::from(mix.chart.offset)) * 48 - start,
                    s,
                )
            })
            .take_while(|(t, _)| *t < end)
            .collect();

        let keys: HashSet<_> = events.iter().map(|&(_, s)| s).collect();
        let sounds: HashMap<_, _> = keys
            .into_par_iter()
            .map(|s| Ok((s, load_sound(s, mix.dir, mix.app)?)))
            .collect::<Result<_>>()?;

        let longest = sounds.values().map(Vec::len).max().unwrap_or(0) as i64;

        Ok(Self {
            events,
            sounds,
            longest,
            gain: mix.hit_gain,
        })
    }

    fn apply(&self, position: i64, block: &mut [Stereo]) {
        let start = self
            .events
            .partition_point(|(t, _)| *t + self.longest <= position);
        let end = position + block.len() as i64;
        for &(t, key) in self.events[start..].iter().take_while(|(t, _)| *t < end) {
            add_block(block, position, t, &self.sounds[key], self.gain);
        }
    }
}

pub(crate) struct Mix<'a> {
    pub chart: &'a Chart,
    pub gauge: &'a Gauge,
    pub fps: i32,
    pub dir: &'a Path,
    pub app: Option<&'a Path>,
    pub music: &'a Path,
    pub start: f64,
    pub len: f64,
    pub gain: f32,
    pub music_gain: f32,
    pub hit_gain: f32,
    pub gauge_gain: f32,
    pub hitsounds: bool,
    pub lead_in: f64,
    pub lead_out: f64,
    pub shutter_at: Option<f64>,
}

/// Emit exactly the requested lead-in on the mix clock, including any silence after the cue.
fn opening_audio(
    seconds: f64,
    gain: f32,
    mut emit: impl FnMut(&[Stereo]) -> Result<()>,
) -> Result<()> {
    let frames = decode::at(seconds).max(0) as usize;
    let cue = if gain > 0. {
        assets::read("audio", "opening.i16le")?
    } else {
        Vec::new()
    };
    let mut source = cue.as_chunks::<4>().0.iter();
    let mut block = [(0., 0.); 1024];
    let scale = gain / 32768.;

    for start in (0..frames).step_by(block.len()) {
        let count = (frames - start).min(block.len());
        let block = &mut block[..count];
        block.fill((0., 0.));
        for (dst, bytes) in block.iter_mut().zip(&mut source) {
            let sample = |lo, hi| f32::from(i16::from_le_bytes([lo, hi])) * scale;
            *dst = (sample(bytes[0], bytes[1]), sample(bytes[2], bytes[3]));
        }
        emit(block)?;
    }
    Ok(())
}

impl Mix<'_> {
    pub fn portable_track(&self, bitrate: usize) -> Result<Track> {
        let cues = cues::load(self)?;
        self.encode_aac(&cues, self.hitsounds, bitrate)
    }

    pub fn encode(&self) -> Result<Vec<Track>> {
        let cues = cues::load(self)?;
        if self.hit_gain == 0. {
            return Ok(vec![original::encode(self, &cues)?]);
        }

        let (music, mixed) = rayon::join(
            || crate::cancel::worker(|| original::encode(self, &cues)),
            || crate::cancel::worker(|| self.encode_aac(&cues, true, 256_000)),
        );
        let (music, mixed) = crate::cancel::results(music, mixed)?;
        if self.hitsounds {
            Ok(vec![mixed, music])
        } else {
            Ok(vec![music, mixed])
        }
    }

    fn encode_aac(&self, cues: &[cues::Cue], include_hits: bool, bitrate: usize) -> Result<Track> {
        let hits = if include_hits && self.hit_gain > 0. {
            Some(Impacts::prepare(self)?)
        } else {
            None
        };
        let limit = hits.as_ref().is_some_and(|h| !h.events.is_empty()) || !cues.is_empty();
        let mut aac = encode::Aac::new(bitrate, limit)?;

        let mix_effects = |cursor, buffer: &mut [Stereo]| {
            if let Some(hits) = &hits {
                hits.apply(cursor, buffer);
            }
            for cue in cues {
                cue.apply(cursor, buffer);
            }
        };

        let start = decode::at(self.start);
        let frames = decode::at(self.len);
        let mut cursor = 0;
        let mut buffer = Vec::new();

        if self.lead_in > 0. {
            opening_audio(self.lead_in, self.gain, |block| aac.push(block))?;
        }
        let plain_music = hits.is_none() && cues.is_empty() && self.music_gain == 1.;
        decode::read(self.music, start..start + frames, |music| {
            let block = if plain_music {
                music
            } else {
                buffer.clear();
                buffer.extend(
                    music
                        .iter()
                        .map(|&(l, r)| (l * self.music_gain, r * self.music_gain)),
                );
                mix_effects(cursor, &mut buffer);
                &buffer
            };
            aac.push(block)?;
            cursor += music.len() as i64;
            Ok(())
        })?;

        // Containers can round up duration by a fraction of a codec frame.
        ensure!(
            frames - cursor < 2048,
            "audio ended {} samples before the requested clip",
            frames - cursor
        );
        let end = frames + decode::at(self.lead_out);
        while cursor < end {
            buffer.clear();
            buffer.resize((end - cursor).min(1024) as usize, (0., 0.));
            mix_effects(cursor, &mut buffer);
            aac.push(&buffer)?;
            cursor += buffer.len() as i64;
        }

        aac.finish(if hits.is_some() {
            "Music + hit sounds"
        } else {
            "Music"
        })
    }
}
