use crate::cli::Args;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::process::Command;

pub struct Levels {
    pub music: f32,
    pub effect: f32,
    pub gauge: f32,
    pub hit: f32,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Saved {
    chart: f32,
    effect: f32,
    hp_bar: f32,
}

#[cfg(target_os = "macos")]
fn preference() -> Result<Vec<u8>> {
    let result = Command::new("/usr/bin/defaults")
        .args(["read", "org.yyyr.adeone", "AdeSoundDialog"])
        .output()?;
    ensure!(result.status.success(), "One has no saved sound settings");
    Ok(result.stdout)
}

#[cfg(windows)]
fn preference() -> Result<Vec<u8>> {
    let result = Command::new("reg.exe")
        .args([
            "query",
            r"HKCU\Software\yyyr\Arcade-One",
            "/f",
            "AdeSoundDialog*",
        ])
        .output()?;
    let output = String::from_utf8_lossy(&result.stdout);
    for line in output
        .lines()
        .filter(|s| s.trim_start().starts_with("AdeSoundDialog"))
    {
        if let Some((_, data)) = line.split_once("REG_SZ") {
            return Ok(data.trim().as_bytes().to_vec());
        }
        if let Some((_, hex)) = line.split_once("REG_BINARY") {
            let hex = hex.trim().as_bytes();
            ensure!(hex.len() % 2 == 0, "invalid sound preference");
            let mut bytes = hex
                .chunks_exact(2)
                .map(|p| Ok(u8::from_str_radix(std::str::from_utf8(p)?, 16)?))
                .collect::<Result<Vec<_>>>()?;
            while bytes.last() == Some(&0) {
                bytes.pop();
            }
            return Ok(bytes);
        }
    }
    anyhow::bail!("One has no saved sound settings")
}
impl Levels {
    pub fn read(args: &Args) -> Result<Self> {
        if !args.one_mix {
            return Ok(Self {
                music: args.music_volume,
                effect: args.sfx_volume,
                gauge: args.gauge_volume.unwrap_or(args.sfx_volume),
                hit: args.hit_volume.unwrap_or(args.sfx_volume),
            });
        }
        let saved: Saved =
            serde_json::from_slice(&preference()?).context("reading Arcade-One sound settings")?;
        ensure!(
            [saved.chart, saved.effect, saved.hp_bar]
                .iter()
                .all(|v| (0.0..=5.).contains(v)),
            "invalid saved volume"
        );
        Ok(Self {
            music: saved.chart,
            effect: saved.effect,
            hit: saved.effect,
            gauge: saved.hp_bar,
        })
    }
}
