use super::{fsb::VorbisBank, unity::Clip};
use crate::audio::{self, AudioFilter};
use anyhow::{Context, Result, ensure};
use ffmpeg_next::{
    ChannelLayout,
    format::{Sample, sample::Type},
    frame,
};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

fn read_cue(data: &Path, player: &[u8], clip: &Clip) -> Result<Vec<(i16, i16)>> {
    let resource = &clip.resource;
    let name = Path::new(&resource.source)
        .file_name()
        .context("missing sound bank name")?;
    let mut source = fs::File::open(data.join(name))?;
    source.seek(SeekFrom::Start(resource.offset))?;
    let mut bytes = Vec::new();
    source.take(resource.size).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == resource.size, "incomplete sound bank");
    VorbisBank::parse(&bytes)?.decode(player, clip.rate.try_into()?, clip.channels.try_into()?)
}

fn resample(pcm: &[(i16, i16)], rate: u32) -> Result<Vec<(f32, f32)>> {
    let mut input = frame::Audio::new(Sample::I16(Type::Packed), pcm.len(), ChannelLayout::STEREO);
    input.set_rate(rate);
    input.set_pts(Some(0));
    input.plane_mut::<(i16, i16)>(0).copy_from_slice(pcm);

    let source =
        format!("time_base=1/{rate}:sample_rate={rate}:sample_fmt=s16:channel_layout=stereo");
    let mut filter = AudioFilter::new(
        &source,
        "aformat=sample_fmts=flt:sample_rates=48000:channel_layouts=stereo",
    )?;
    filter.push(&input)?;
    filter.finish()?;

    let mut samples = Vec::new();
    filter.drain(|frame| {
        samples.extend_from_slice(frame.plane::<(f32, f32)>(0));
        Ok(())
    })?;
    Ok(samples)
}

pub(super) fn import(
    data: &Path,
    player: &Path,
    cues: HashMap<String, Clip>,
    dest: &Path,
) -> Result<()> {
    for name in ["tap", "arc"] {
        let mut bytes = Vec::new();
        let wav = data.join("StreamingAssets").join(format!("{name}.wav"));
        audio::read(&wav, 0..i64::MAX, |block| {
            for (left, right) in block {
                bytes.extend_from_slice(&left.to_le_bytes());
                bytes.extend_from_slice(&right.to_le_bytes());
            }
            Ok(())
        })?;
        fs::write(dest.join(format!("{name}.f32le")), bytes)?;
    }

    let player = fs::read(player).with_context(|| format!("reading {}", player.display()))?;
    let cue = |name: &str| -> Result<_> {
        let clip = cues
            .get(name)
            .with_context(|| format!("missing sound {name}"))?;
        let pcm = read_cue(data, &player, clip).with_context(|| format!("decoding {name}"))?;
        resample(&pcm, clip.rate.try_into()?)
    };

    for name in [
        "hp_clear",
        "char_activate",
        "track_pure",
        "shutter_close",
        "grade_appear",
        "res_full",
        "res_loop",
    ] {
        let bytes: Vec<_> = cue(name)?
            .into_iter()
            .flat_map(|(l, r)| [l, r])
            .flat_map(f32::to_le_bytes)
            .collect();
        fs::write(dest.join(format!("{name}.f32le")), bytes)?;
    }

    // One opens its shutter four seconds into the 5.8-second confirmation sequence.
    let mut mix = vec![(0.0f32, 0.0f32); 278_400];
    for (name, start) in [("song_confirm", 0), ("shutter_open", 4 * 48_000)] {
        for (dst, (l, r)) in mix[start..].iter_mut().zip(cue(name)?) {
            dst.0 += l;
            dst.1 += r;
        }
    }

    let bytes: Vec<_> = mix
        .into_iter()
        .flat_map(|(l, r)| [l, r])
        .flat_map(|s| ((s * 32768.).round() as i16).to_le_bytes())
        .collect();
    fs::write(dest.join("opening.i16le"), bytes)?;
    Ok(())
}
