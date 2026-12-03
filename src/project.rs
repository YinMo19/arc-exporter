use crate::{
    chart::{self, Chart},
    cli::Args,
    skin::Skin,
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Project {
    pub dir: PathBuf,
    pub music: PathBuf,
    pub aff: PathBuf,
    pub chart: Chart,
    meta: Value,
    stem: String,
}

fn json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn asset(dir: &Path, stem: &str, extension: &str) -> PathBuf {
    let file = dir.join(format!("{stem}.{extension}"));
    if file.is_file() {
        file
    } else {
        dir.join(format!("base.{extension}"))
    }
}

fn select_chart(input: &Path, dir: &Path, difficulty: Option<u8>, meta: &Value) -> Result<PathBuf> {
    if input.is_dir() {
        let difficulty = difficulty
            .map(u64::from)
            .or_else(|| meta["LastWorkingDifficulty"].as_u64())
            .unwrap_or(2);
        return Ok(dir.join(format!("{difficulty}.aff")));
    }
    ensure!(
        difficulty.is_none(),
        "pass either an AFF or a directory with --difficulty"
    );
    ensure!(
        input
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("aff")),
        "expected an AFF or a song directory"
    );
    Ok(input.to_owned())
}

impl Project {
    pub fn open(input: &Path, difficulty: Option<u8>) -> Result<Self> {
        let input = input
            .canonicalize()
            .with_context(|| format!("opening {}", input.display()))?;
        #[cfg(windows)]
        let input = input
            .to_str()
            .and_then(|s| s.strip_prefix(r"\\?\"))
            .filter(|s| !s.starts_with(r"UNC\"))
            .map_or_else(|| input.clone(), PathBuf::from);

        let dir = if input.is_dir() {
            input.as_path()
        } else {
            input.parent().context("AFF has no directory")?
        }
        .to_owned();

        let file = dir.join("Arcade/Project.arcade");
        let meta = if file.exists() {
            json(&file).with_context(|| format!("reading {}", file.display()))?
        } else {
            Value::Null
        };

        let aff = select_chart(&input, &dir, difficulty, &meta)?;
        let stem = aff
            .file_stem()
            .and_then(|s| s.to_str())
            .context("invalid AFF filename")?
            .to_owned();
        let music = asset(&dir, &stem, "ogg");

        let chart = chart::parse(
            &fs::read_to_string(&aff).with_context(|| format!("reading {}", aff.display()))?,
        )?;

        for (line, message) in &chart.warnings {
            eprintln!("{}:{line}: {message}", aff.display());
        }

        Ok(Self {
            dir,
            aff,
            music,
            chart,
            stem,
            meta,
        })
    }

    fn difficulty(&self) -> Option<&Value> {
        self.meta["Difficulties2"]
            .get(&self.stem)
            .or_else(|| self.meta["Difficulties"].get(self.stem.parse::<usize>().ok()?))
    }

    pub fn difficulty_label(&self) -> (&str, &str) {
        let name = self
            .stem
            .parse::<usize>()
            .ok()
            .and_then(|i| ["Past", "Present", "Future", "Beyond", "Eternal"].get(i))
            .copied()
            .unwrap_or(&self.stem);
        let rating = self
            .difficulty()
            .and_then(|r| r["Rating"].as_str())
            .unwrap_or("");
        (name, rating)
    }

    pub fn title(&self) -> &str {
        self.difficulty()
            .and_then(|r| r["Title"].as_str())
            .or(self.meta["Title"].as_str())
            .or_else(|| self.dir.file_name()?.to_str())
            .unwrap_or("Untitled")
    }

    pub fn credit(&self, key: &str) -> Option<&str> {
        self.difficulty()
            .and_then(|d| d[key].as_str())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.meta[key].as_str().filter(|s| !s.trim().is_empty()))
            .or_else(|| {
                self.chart
                    .metadata
                    .iter()
                    .find(|(k, v)| k.eq_ignore_ascii_case(key) && !v.is_empty())
                    .map(|(_, v)| v.as_str())
            })
    }

    pub fn chart_constant(&self) -> Option<String> {
        self.difficulty()
            .and_then(|d| d["Constant"].as_number())
            .map(ToString::to_string)
            .or_else(|| self.credit("Constant").map(str::to_owned))
    }

    pub fn artist(&self) -> &str {
        self.meta["Artist"].as_str().unwrap_or("")
    }

    pub fn skin(
        &self,
        dir: Option<&Path>,
        hud_scale: f32,
        story: crate::storyboard::Storyboard,
        gauge: i64,
        ending: bool,
    ) -> Result<Skin> {
        let selection = self.skin_selection(story, gauge, ending)?;
        let cover = self.cover();
        Skin::load(
            dir,
            selection,
            self.title(),
            self.artist(),
            self.difficulty_label(),
            cover.is_file().then_some(cover.as_path()),
            hud_scale,
        )
    }

    pub fn cover(&self) -> PathBuf {
        asset(&self.dir, &self.stem, "jpg")
    }

    pub fn skin_selection(
        &self,
        story: crate::storyboard::Storyboard,
        gauge: i64,
        ending: bool,
    ) -> Result<crate::skin::Selection<'_>> {
        let background = self.meta["SkinBackground"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or("base_light");
        ensure!(
            Path::new(background)
                .file_name()
                .is_some_and(|s| s == background),
            "invalid skin background"
        );

        let custom_hits = self.chart.groups.iter().flat_map(|g| &g.notes).any(
            |n| matches!(&n.kind, chart::Kind::Arc(a) if a.fx.is_some() && !a.taps.is_empty()),
        );
        Ok(crate::skin::Selection {
            story,
            gauge,
            ending,
            custom_hits,
            project: &self.meta,
            background,
        })
    }

    pub fn base_bpm(&self) -> f64 {
        self.meta["BaseBpm"]
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.)
            .unwrap_or(self.chart.base)
    }
}

pub fn one_data() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let root = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support/org.yyyr.adeone"));
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").and_then(|p| {
        PathBuf::from(p)
            .parent()
            .map(|p| p.join(r"LocalLow\yyyr\Arcade-One"))
    });
    root
}
pub fn preferences() -> &'static Value {
    static PREFS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    PREFS.get_or_init(|| {
        one_data()
            .and_then(|r| json(&r.join("Arcade_Data/Preferences.json")).ok())
            .unwrap_or(Value::Null)
    })
}

pub fn video_default(key: &str, fallback: i32) -> i32 {
    let v = preferences()["VideoRenderSettings"][key]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok());
    v.filter(|v| match key {
        "Width" | "Height" => (64..=8192).contains(v) && v % 2 == 0,
        "Framerate" => (1..=240).contains(v),
        "Encoder" => (100..=500_000).contains(v),
        _ => false,
    })
    .unwrap_or(fallback)
}

pub fn note_speed(args: &Args) -> Result<f64> {
    let local = preferences()["DropRate"]
        .as_f64()
        .filter(|v| (0.0..=900.).contains(v) && *v > 0.);
    let speed = args
        .speed
        .or_else(|| local.map(|rate| rate / 30.))
        .unwrap_or(5.4);

    ensure!(
        speed.is_finite() && speed > 0. && speed <= 30.,
        "note speed must be in (0,30]"
    );
    Ok(speed)
}
