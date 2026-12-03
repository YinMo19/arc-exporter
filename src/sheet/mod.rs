mod canvas;
mod footer;
mod grid;
mod notes;
mod song;
mod textures;

use crate::{cancel, chart::Chart, export::Destination, project::Project};
use anyhow::{Context, Result, ensure};
use canvas::{Canvas, Fonts, PAPER};
use resvg::{tiny_skia, usvg};
use std::{
    fs::File,
    io::{BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};
use textures::Textures;

#[derive(clap::Args)]
pub(crate) struct Options {
    /// Song directory or AFF file
    #[arg(default_value = ".")]
    input: PathBuf,
    /// Difficulty when opening a directory
    #[arg(short, long)]
    difficulty: Option<u8>,
    /// First song time, e.g. 68, 68000ms or 1:08
    #[arg(long, value_parser = crate::cli::parse_time)]
    start: Option<Duration>,
    /// Exclusive end on the song timeline
    #[arg(long, value_parser = crate::cli::parse_time, conflicts_with = "duration")]
    end: Option<Duration>,
    /// Length of the selected range
    #[arg(long, value_parser = crate::cli::parse_time)]
    duration: Option<Duration>,
    /// Include decorative notes from visible noinput timing groups
    #[arg(long)]
    show_noinput: bool,
    /// Number of equal-duration columns in a single row (default: automatic, up to 18)
    #[arg(long, value_parser=clap::value_parser!(u8).range(1..=18))]
    columns: Option<u8>,
    /// PNG pixels per layout unit (default: 2). SVGs can zoom to any size.
    #[arg(long, value_parser=clap::value_parser!(u8).range(1..=3))]
    scale: Option<u8>,
    /// Supplement missing credits and jacket art from a local Arcaea songlist
    #[arg(long,value_hint=clap::ValueHint::FilePath)]
    songlist: Option<PathBuf>,
    /// Override the cover image in the song directory
    #[arg(long,value_hint=clap::ValueHint::FilePath)]
    cover: Option<PathBuf>,
    /// Output file (.png or .svg, default: next numbered PNG in Rendering)
    #[arg(short, long, value_hint = clap::ValueHint::FilePath)]
    output: Option<PathBuf>,
    /// Replace an existing output file
    #[arg(long)]
    force: bool,
}

impl Options {
    pub fn run(self) -> Result<()> {
        let project = Project::open(&self.input, self.difficulty)?;
        let bounds = chart_bounds(&project.chart, self.show_noinput);
        let last = bounds.end;
        let start = self.start.map_or(bounds.start, |t| t.as_secs_f64() * 1000.);
        let end = self
            .end
            .map(|t| t.as_secs_f64() * 1000.)
            .or_else(|| self.duration.map(|d| start + d.as_secs_f64() * 1000.))
            .unwrap_or(last);
        ensure!(
            start < end && start < last,
            "empty chart range (chart ends at {})",
            timestamp(last)
        );
        let range = start..end.min(last);
        let ext = match self
            .output
            .as_deref()
            .and_then(Path::extension)
            .and_then(|s| s.to_str())
        {
            Some(s) if s.eq_ignore_ascii_case("svg") => "svg",
            _ => "png",
        };
        ensure!(
            ext == "png" || self.scale.is_none(),
            "--scale applies to PNG exports; SVG scales in the viewer"
        );
        let dest = Destination::create(&project.dir, self.output.as_deref(), ext, self.force)?;
        let info = song::Song::load(&project, self.songlist.as_deref(), self.cover)?;
        let sheet = render(
            &project,
            range.clone(),
            self.show_noinput,
            self.columns,
            &info,
        )?;
        let scale = if ext == "png" {
            u32::from(self.scale.unwrap_or(2))
        } else {
            1
        };
        let (w, h) = (sheet.width * scale, sheet.height * scale);
        let svg = sheet.finish();
        let path = dest.publish(|path| {
            if ext == "svg" {
                Ok(std::fs::write(path, &svg)?)
            } else {
                save_png(path, &svg, w, h, scale)
            }
        })?;
        eprintln!(
            "{} · {}–{} · {w}×{h}",
            path.display(),
            timestamp(range.start),
            timestamp(range.end)
        );
        Ok(())
    }
}

fn chart_bounds(chart: &Chart, show_noinput: bool) -> Range<f64> {
    let offset = f64::from(chart.offset);
    let mut bounds = 0.0_f64..1.0_f64;
    for group in chart.groups.iter().filter(|g| !g.noinput || show_noinput) {
        let notes = group.notes.iter().map(|n| (n.t, n.end));
        let flicks = group.flicks.iter().map(|f| (f.time, f.time));
        for (start, end) in notes.chain(flicks) {
            bounds.start = bounds.start.min(f64::from(start) + offset);
            // A half-open range must still include a tap on the final millisecond.
            bounds.end = bounds.end.max(f64::from(end) + offset + 1.);
        }
    }
    bounds
}

fn save_png(path: &Path, svg: &str, w: u32, h: u32, scale: u32) -> Result<()> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default())?;
    let mut pixels = tiny_skia::Pixmap::new(w, h).context("invalid PNG dimensions")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale as f32, scale as f32),
        &mut pixels.as_mut(),
    );
    let mut out = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Balanced);
    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer_with_size(128 * 1024)?;
    let mut rgb = Vec::with_capacity(w as usize * 3);
    for row in pixels.data().chunks_exact(w as usize * 4) {
        rgb.clear();
        for px in row.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[..3]);
        }
        stream.write_all(&rgb)?;
    }
    stream.finish()?;
    writer.finish()?;
    out.flush()?;
    Ok(())
}

fn timestamp(ms: f64) -> String {
    let sign = if ms.round() < 0. { "-" } else { "" };
    let ms = ms.round().abs() as u64;
    format!(
        "{sign}{}:{:02}.{:03}",
        ms / 60_000,
        ms / 1000 % 60,
        ms % 1000
    )
}

const LANE: u32 = 60;
const EDGE: u32 = 7;
const MARGIN: u32 = 12;
const LEFT_LABEL: u32 = 62;
// Off-track arcs can use the shared annotation gutter without widening four-lane columns.
const BLEED: u32 = 54;
const RIGHT_LABEL: u32 = 48;

struct Column {
    // Column boundaries are on the AFF clock. Labels use the song clock.
    time: Range<f64>,
    scale: f64,
    height: u32,
    wide: bool,
}

impl Column {
    fn y(&self, t: f64) -> f32 {
        (f64::from(self.height) - 1. - (t - self.time.start) * self.scale) as f32
    }

    fn x(&self, arc_x: f64) -> f32 {
        (f64::from(BLEED + EDGE) + f64::from(LANE) * (1. + f64::from(self.wide) + 2. * arc_x))
            as f32
    }

    fn lane(&self, lane: u8) -> f32 {
        self.x((f64::from(lane) - 1.5) / 2.)
    }

    fn width(&self) -> u32 {
        (4 + 2 * u32::from(self.wide)) * LANE + 2 * EDGE
    }

    fn edges(&self, expansion: f64) -> (u32, u32) {
        let inset = if self.wide {
            ((1. - expansion) * f64::from(LANE)).round() as u32
        } else {
            0
        };
        (BLEED + inset, BLEED + self.width() - inset)
    }
}

fn render(
    project: &Project,
    song: Range<f64>,
    show_noinput: bool,
    columns: Option<u8>,
    info: &song::Song,
) -> Result<Canvas> {
    let chart = &project.chart;
    let offset = f64::from(chart.offset);
    let length = song.end - song.start;
    let bar = 240_000. / project.base_bpm();
    let nominal = (bar * (9000. / bar).round().max(1.)).clamp(5000., 14000.);
    let count = columns.unwrap_or_else(|| (length / nominal).round().clamp(1., 18.) as u8);
    let span = length / f64::from(count);
    let scale = (3000. / span).min(0.25);
    let height = (span * scale).ceil() as u32 + 20;
    let mut columns = Vec::with_capacity(usize::from(count));
    let mut start = song.start - offset;
    for i in 1..=count {
        let end = if i == count {
            song.end - offset
        } else {
            song.start + f64::from(i) * span - offset
        };
        let wide = chart.controls.lanes.active_between(start, end);
        columns.push(Column {
            time: start..end,
            wide,
            scale,
            height,
        });
        start = end;
    }
    let width = 2 * MARGIN
        + columns
            .iter()
            .map(|c| LEFT_LABEL + c.width() + RIGHT_LABEL)
            .sum::<u32>();
    let mut sheet = Canvas::new(width, 3 * MARGIN + height + footer::height(width));
    let fonts = Fonts::load()?;
    let skin = Textures::load(project, info.cover.as_deref(), &mut sheet)?;
    sheet.rect(0., 0., width as f32, sheet.height as f32, PAPER);
    skin.backdrop(&mut sheet);
    let onsets = grid::onsets(chart);
    let mut left = MARGIN + LEFT_LABEL - BLEED;
    for (index, col) in columns.iter().enumerate() {
        cancel::check()?;
        sheet.column(left, MARGIN, col.width() + 2 * BLEED, col.height);
        grid::field(&mut sheet, col, chart, &skin, index);
        notes::draw(&mut sheet, col, chart, show_noinput, &skin);
        sheet.end_group();
        left += col.width() + RIGHT_LABEL + LEFT_LABEL;
    }
    left = MARGIN + LEFT_LABEL - BLEED;
    for col in &columns {
        grid::labels(
            &mut sheet,
            &fonts,
            (left, MARGIN),
            col,
            chart,
            &onsets,
            skin.dark_track,
        );
        left += col.width() + RIGHT_LABEL + LEFT_LABEL;
    }
    footer::draw(&mut sheet, project, info, &fonts, song);
    Ok(sheet)
}

#[derive(Default)]
struct Statistics {
    tap: usize,
    hold: usize,
    arc: usize,
    sky: usize,
}

impl Statistics {
    fn new(chart: &Chart, range: Range<f64>) -> Self {
        let mut s = Self::default();
        let hits = &chart.hits[chart.hits.partition_point(|h| f64::from(h.t) < range.start)..];
        for h in hits.iter().take_while(|h| f64::from(h.t) < range.end) {
            match (h.sky, h.sustained) {
                (false, false) => s.tap += 1,
                (true, false) => s.sky += 1,
                (false, true) => s.hold += 1,
                (true, true) => s.arc += 1,
            }
        }
        s
    }
}
