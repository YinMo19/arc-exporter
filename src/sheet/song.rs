use crate::project::Project;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Song {
    pub title: String,
    pub artist: String,
    pub designer: String,
    pub illustrator: String,
    pub level: String,
    pub constant: String,
    pub bpm: String,
    pub cover: Option<PathBuf>,
}

fn value(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn cover_in(dir: &Path, stem: &str) -> Result<Option<PathBuf>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let mut images = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
            ["jpg", "jpeg", "png", "webp"]
                .iter()
                .any(|e| s.eq_ignore_ascii_case(e))
        }) && path.is_file()
        {
            images.push(path);
        }
    }
    images.sort();
    let hd = format!("1080_{stem}");
    let dirname = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
    for name in [
        &hd,
        stem,
        "1080_base",
        "base",
        "jacket",
        "cover",
        "folder",
        dirname,
        "base_256",
        "1080_base_256",
    ] {
        if let Some(p) = images.iter().find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        }) {
            return Ok(Some(p.clone()));
        }
    }
    // A uniquely named illustration is unambiguous; a different difficulty jacket is not.
    if images.len() == 1
        && let Some(stem) = images[0].file_stem().and_then(|s| s.to_str())
        && !stem
            .trim_start_matches("1080_")
            .chars()
            .all(|c| c.is_ascii_digit())
    {
        return Ok(images.pop());
    }
    Ok(None)
}

impl Song {
    pub fn load(
        p: &Project,
        explicit_list: Option<&Path>,
        explicit_cover: Option<PathBuf>,
    ) -> Result<Self> {
        let dirname = p.dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let id = dirname.strip_prefix("dl_").unwrap_or(dirname);
        let stem = p.aff.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let parent = p.dir.parent().unwrap_or(&p.dir);
        let list = explicit_list.map(Path::to_owned).or_else(|| {
            ["songlist", "songlist.json"]
                .into_iter()
                .map(|n| parent.join(n))
                .find(|p| p.is_file())
        });
        let mut record = Value::Null;
        if let Some(list) = &list {
            let input =
                fs::read_to_string(list).with_context(|| format!("reading {}", list.display()))?;
            let catalog: Value = serde_json::from_str(input.trim_start_matches('\u{feff}'))
                .with_context(|| format!("reading {}", list.display()))?;
            record = catalog["songs"]
                .as_array()
                .and_then(|v| v.iter().find(|s| s["id"].as_str() == Some(id)))
                .cloned()
                .unwrap_or(Value::Null);
            ensure!(
                explicit_list.is_none() || !record.is_null(),
                "song ID {id:?} not found in {}",
                list.display()
            );
        }
        let class_id = stem.parse::<u64>().ok();
        let diff = record["difficulties"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|d| class_id.is_some() && d["ratingClass"].as_u64() == class_id)
            })
            .unwrap_or(&Value::Null);
        let mut cover = if let Some(path) = explicit_cover {
            ensure!(path.is_file(), "cover not found: {}", path.display());
            Some(path)
        } else {
            cover_in(&p.dir, stem)?
        };
        if cover.is_none()
            && !record.is_null()
            && let Some(root) = list.as_deref().and_then(Path::parent)
        {
            for dir in [root.join(id), root.join(format!("dl_{id}"))] {
                cover = cover_in(&dir, stem)?;
                if cover.is_some() {
                    break;
                }
            }
        }
        let credit = |key: &str, fallback: &Value| {
            p.credit(key)
                .map(str::to_owned)
                .or_else(|| value(fallback))
                .unwrap_or_default()
        };
        let (class, local_rating) = p.difficulty_label();
        let rating = if local_rating.is_empty() {
            value(&diff["rating"])
                .map(|r| {
                    if diff["ratingPlus"].as_bool() == Some(true) {
                        format!("{r}+")
                    } else {
                        r
                    }
                })
                .unwrap_or_default()
        } else {
            local_rating.to_owned()
        };
        let title = p
            .credit("Title")
            .map(str::to_owned)
            .or_else(|| value(&diff["title_localized"]["en"]))
            .or_else(|| value(&record["title_localized"]["en"]))
            .unwrap_or_else(|| dirname.to_owned());
        Ok(Self {
            title,
            cover,
            artist: credit("Artist", &record["artist"]),
            designer: credit("ChartDesign", &diff["chartDesigner"]),
            illustrator: credit("Illustration", &diff["jacketDesigner"]),
            level: if rating.is_empty() {
                class.to_owned()
            } else {
                format!("{class} [{rating}]")
            },
            constant: p
                .chart_constant()
                .or_else(|| value(&diff["constant"]))
                .unwrap_or_else(|| "—".to_owned()),
            bpm: value(&record["bpm"]).unwrap_or_else(|| super::grid::number(p.chart.base)),
        })
    }
}
