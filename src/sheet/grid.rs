use super::{
    Column, EDGE, Textures,
    canvas::{Canvas, Fonts, INK},
};
use crate::chart::{Chart, Kind, Timing};

pub fn number(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub fn onsets(chart: &Chart) -> Vec<i32> {
    let mut times = Vec::new();
    for group in chart.groups.iter().filter(|g| !g.noinput) {
        for note in &group.notes {
            match &note.kind {
                Kind::Arc(a) => {
                    if a.designant {
                        continue;
                    }
                    if a.head && !a.trace && group.is_visible_at(f64::from(note.t)) {
                        times.push(note.t);
                    }
                    times.extend(
                        a.taps
                            .iter()
                            .copied()
                            .filter(|&t| group.is_visible_at(f64::from(t))),
                    );
                }
                _ if group.is_visible_at(f64::from(note.t)) => times.push(note.t),
                _ => {}
            }
        }
    }
    times.sort_unstable();
    times.dedup();
    times
}

// The lane edges are piecewise linear in chart time. Draw both sides of an
// instantaneous change, and extend the field above the last onset by one key.
pub fn field(sheet: &mut Canvas, col: &Column, chart: &Chart, skin: &Textures, index: usize) {
    use std::fmt::Write;
    let lanes = &chart.controls.lanes;
    let top = (col.y(col.time.end) - 18.).max(0.);
    let bottom = col.height as f32;
    let left_at = |t| {
        super::BLEED as f32
            + if col.wide {
                (1. - lanes.at(t) as f32) * super::LANE as f32
            } else {
                0.
            }
    };
    let mut edges = vec![(bottom, left_at(col.time.start))];
    if col.wide {
        for t in lanes.breakpoints(col.time.start, col.time.end) {
            edges.push((col.y(t), left_at(t.next_down())));
            edges.push((col.y(t), left_at(t)));
        }
    }
    let last = left_at(col.time.end.next_down());
    edges.push((col.y(col.time.end), last));
    edges.push((top, last));
    let canvas_width = (2 * super::BLEED + col.width()) as f32;
    let outline = |inset: f32| {
        let mut d = String::new();
        for (i, &(y, x)) in edges.iter().enumerate() {
            write!(
                d,
                "{}{:.2} {y:.2}",
                if i == 0 { 'M' } else { 'L' },
                x + inset
            )
            .unwrap();
        }
        for &(y, x) in edges.iter().rev() {
            write!(d, "L{:.2} {y:.2}", canvas_width - x - inset).unwrap();
        }
        d.push('Z');
        d
    };
    let frame = if skin.dark_track {
        "#45414d"
    } else {
        "#e5e5e7"
    };
    let field = outline(EDGE as f32);
    let phase = (f64::from(bottom) - 1. + col.time.start * col.scale).rem_euclid(64.);
    let x = col.x(-0.5);
    write!(sheet.defs,r##"<pattern id="p{index}" x="{x:.2}" y="{phase:.2}" width="240" height="64" patternUnits="userSpaceOnUse" viewBox="0 0 240 64"><use xlink:href="#rail" transform="scale(240 64)"/></pattern><clipPath id="f{index}"><path d="{field}"/></clipPath>"##).unwrap();
    write!(sheet.body,r##"<path d="{}" fill="{frame}"/><path d="{field}" fill="url(#p{index})"/><g clip-path="url(#f{index})">"##,outline(0.)).unwrap();
    let group = &chart.groups[0];
    let timings = &group.timings;
    let first = timings
        .partition_point(|p| f64::from(p.t) <= col.time.start)
        .saturating_sub(1);
    for (i, p) in timings
        .iter()
        .enumerate()
        .skip(first)
        .take_while(|(_, p)| f64::from(p.t) < col.time.end)
    {
        if p.bpm < chart.base * 0.25 || p.bpm > chart.base * 4. {
            let y1 = if i == first {
                bottom
            } else {
                col.y(f64::from(p.t))
            };
            let y2 = timings
                .get(i + 1)
                .filter(|p| f64::from(p.t) < col.time.end)
                .map_or(top, |n| col.y(f64::from(n.t)));
            if y1 > y2 {
                write!(sheet.body,r##"<rect y="{y2:.2}" width="{canvas_width}" height="{:.2}" fill="#ffe869" opacity=".17"/>"##,y1-y2).unwrap();
            }
        }
    }
    let (bar, beat) = if skin.dark_track {
        ([105, 103, 110], [76, 74, 81])
    } else {
        ([201, 201, 204], [224, 224, 226])
    };
    for bars in [false, true] {
        grid_times(col, timings, bars, |t| {
            sheet.rect(
                0.,
                col.y(t),
                canvas_width,
                if bars { 1.25 } else { 0.75 },
                if bars { bar } else { beat },
            )
        });
    }
    let ink = if skin.dark_track {
        [188, 183, 195]
    } else {
        [95, 91, 103]
    };
    for i in 0..3 {
        sheet.rect(col.x(i as f64 * 0.5) - 0.7, top, 1.4, bottom - top, ink);
    }
    if col.wide {
        let narrow_left = (super::BLEED + super::LANE) as f32;
        for pair in edges.windows(2) {
            let [(y1, l1), (y2, l2)] = [pair[0], pair[1]];
            if l1.min(l2) < narrow_left {
                for x in [col.x(-0.5), col.x(1.5)] {
                    sheet.rect(x - 0.7, y2, 1.4, y1 - y2, ink);
                }
            }
        }
    }
    sheet.end_group();
}

fn grid_times(col: &Column, timings: &[Timing], bars: bool, mut visit: impl FnMut(f64)) {
    let first = timings
        .partition_point(|p| f64::from(p.t) <= col.time.start)
        .saturating_sub(1);
    for (i, timing) in timings
        .iter()
        .enumerate()
        .skip(first)
        .take_while(|(_, p)| f64::from(p.t) < col.time.end)
    {
        let start = col.time.start.max(f64::from(timing.t));
        let end = timings
            .get(i + 1)
            .map_or(col.time.end, |p| col.time.end.min(f64::from(p.t)));
        if start < end {
            ticks(col, timing, start, end, bars, &mut visit);
        }
    }
}

fn short_time(ms: f64) -> String {
    let sign = if ms < 0. { "-" } else { "" };
    let ds = (ms.abs() / 100.).floor() as u64;
    format!("{sign}{}:{:02}.{}", ds / 600, ds / 10 % 60, ds % 10)
}

pub fn labels(
    sheet: &mut Canvas,
    fonts: &Fonts,
    (x, y): (u32, u32),
    col: &Column,
    chart: &Chart,
    onsets: &[i32],
    dark: bool,
) {
    let group = &chart.groups[0];
    let mut last_y = f32::INFINITY;
    let mut mark = |t: f64| {
        let py = col.y(t);
        if last_y - py < 38. {
            return;
        }
        let right = x + col.edges(chart.controls.lanes.at(t)).0 - 1;
        let at = (y as f32 + py).round() as u32;
        let combo = chart
            .ticks
            .partition_point(|&tick| f64::from(tick) < t.floor());
        sheet.right_text(
            fonts,
            (right, at.saturating_sub(37)),
            &combo.to_string(),
            20.,
            INK,
        );
        sheet.right_text(
            fonts,
            (right, at.saturating_sub(19)),
            &short_time(t + f64::from(chart.offset)),
            20.,
            INK,
        );
        last_y = py;
    };
    mark(col.time.start);
    grid_times(col, &group.timings, true, mark);

    let begin = onsets.partition_point(|&t| f64::from(t) < col.time.start);
    let mut last_y = f32::INFINITY;
    for pair in onsets[begin..]
        .windows(2)
        .take_while(|p| f64::from(p[0]) < col.time.end)
    {
        let t = f64::from(pair[0]);
        let py = col.y(t);
        if last_y - py < 16. {
            continue;
        }
        let local = group.timing(t).bpm;
        let bpm = if (chart.base * 0.25..=chart.base * 4.).contains(&local) {
            local
        } else {
            chart.base
        };
        if let Some(value) = division(f64::from(pair[1]) - t, bpm) {
            let right = x + col.edges(chart.controls.lanes.at(t)).1;
            sheet.text(
                fonts,
                (right, (y as f32 + py - 18.) as u32),
                &value,
                20.,
                INK,
                super::RIGHT_LABEL,
            );
            last_y = py;
        }
    }
    let timings = &group.timings;
    let first = timings.partition_point(|p| f64::from(p.t) < col.time.start);
    let mut changes = timings[first..]
        .iter()
        .take_while(|p| f64::from(p.t) < col.time.end)
        .peekable();
    let tempo = if dark { [120, 202, 255] } else { [14, 95, 167] };
    while let Some(p) = changes.next() {
        let t = f64::from(p.t);
        let mut low = p.bpm;
        let mut high = p.bpm;
        while let Some(p) = changes.next_if(|p| (f64::from(p.t) - t) * col.scale < 36.) {
            low = low.min(p.bpm);
            high = high.max(p.bpm);
        }
        let left = x + col.edges(chart.controls.lanes.at(t)).0 + 2;
        let at = (y as f32 + col.y(t)) as u32;
        sheet.text(
            fonts,
            (left, at.saturating_sub(19)),
            &number(low),
            20.,
            tempo,
            76,
        );
        if low != high {
            sheet.text(
                fonts,
                (left, at.saturating_sub(36)),
                &number(high),
                20.,
                tempo,
                76,
            );
        }
    }
}

fn division(gap: f64, bpm: f64) -> Option<String> {
    let whole = 240_000. / bpm;
    let mut best = None;
    let mut error = f64::INFINITY;
    for unit in [
        1, 2, 3, 4, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40, 48, 56, 64, 72, 80, 96,
    ] {
        for beats in [1, 3, 5, 7] {
            if beats > unit || (beats > 1 && unit % beats == 0) {
                continue;
            }
            let delta = (gap - whole * f64::from(beats) / f64::from(unit)).abs();
            if delta < error {
                best = Some((unit, beats));
                error = delta;
            }
        }
    }
    if error > (gap * 0.02).clamp(1.5, 4.) {
        return None;
    }
    best.map(|(unit, beats)| match beats {
        1 => unit.to_string(),
        3 if unit % 2 == 0 => format!("{}.", unit / 2),
        _ => format!("{unit}/{beats}"),
    })
}

fn ticks(
    col: &Column,
    timing: &Timing,
    start: f64,
    end: f64,
    bars: bool,
    mut draw: impl FnMut(f64),
) {
    let step = 60_000. / timing.bpm * if bars { timing.beats_per_bar } else { 1. };
    if !step.is_finite() || step <= 0. || step * col.scale < 4. {
        return;
    }
    let epoch = f64::from(timing.t);
    let first = ((start - epoch) / step - 1e-10).ceil().max(0.);
    let count = ((end - start) / step).ceil() as u32 + 1;
    for i in 0..count {
        let t = epoch + (first + f64::from(i)) * step;
        if t >= end {
            break;
        }
        draw(t);
    }
}
