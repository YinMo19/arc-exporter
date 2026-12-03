use super::{
    Column, LANE, Textures,
    canvas::{Canvas, color},
};
use crate::chart::{Arc, ArcColor, Chart, Group, Kind, Note};
use std::fmt::Write;
use std::ops::Range;

fn visible_ranges(group: &Group, range: &Range<f64>, mut visit: impl FnMut(Range<f64>)) {
    let changes = group.visibility_changes();
    let first = changes.partition_point(|&(t, _)| f64::from(t) <= range.start);
    let mut start = range.start;
    let mut visible = group.is_visible_at(start);
    for &(time, state) in changes[first..]
        .iter()
        .take_while(|&&(t, _)| f64::from(t) < range.end)
    {
        let t = f64::from(time);
        if visible && start < t {
            visit(start..t);
        }
        start = t;
        visible = state;
    }
    if visible && start < range.end {
        visit(start..range.end);
    }
}

pub fn draw(canvas: &mut Canvas, col: &Column, chart: &Chart, decorations: bool, skin: &Textures) {
    let groups = || chart.groups.iter().filter(|g| !g.noinput || decorations);
    let mut strokes: [Vec<_>; 5] = Default::default();
    let mut sky_taps = Vec::new();
    for g in groups() {
        visible_ranges(g, &col.time, |r| {
            for n in g.visible(r.start, r.end) {
                let start = r.start.max(f64::from(n.t));
                let end = r.end.min(f64::from(n.end));
                if end < start || start >= r.end {
                    continue;
                }
                match &n.kind {
                    Kind::Tap(id) => key(canvas, "tap", col.lane(*id), col.y(start), 54., 1.),
                    Kind::Hold(id) => hold(canvas, col, *id, n, start..end),
                    Kind::Arc(a) => {
                        if a.tap_width.is_none() {
                            let plane = if a.trace {
                                4
                            } else {
                                match a.color {
                                    ArcColor::Red => 0,
                                    ArcColor::Blue => 1,
                                    ArcColor::Green => 2,
                                    ArcColor::Special => 3,
                                }
                            };
                            strokes[plane].push((n, a, start..end, g.trace_color));
                        }
                        let sprite = if a.fx.is_some() { skin.sky_fx } else { "sky" };
                        let width = (LANE as f64 * a.tap_width.unwrap_or(0.9)) as f32;
                        for &t in a.taps.iter().filter(|&&t| r.contains(&f64::from(t))) {
                            let t = f64::from(t);
                            let [x, h] = a.point(n.phase(t));
                            sky_taps.push((
                                sprite,
                                col.x(x),
                                col.y(t),
                                width.max(3.),
                                0.68 + 0.32 * h.clamp(0., 1.) as f32,
                            ));
                        }
                    }
                }
            }
        });
    }
    let first = chart
        .links
        .partition_point(|c| f64::from(c.t) < col.time.start);
    for c in chart.links[first..]
        .iter()
        .take_while(|c| f64::from(c.t) < col.time.end)
    {
        let t = f64::from(c.t);
        if chart.groups[c.sky_group].is_visible_at(t)
            && chart.groups[c.floor_group].is_visible_at(f64::from(c.floor_t))
        {
            canvas.line(
                (col.lane(c.lane), col.y(f64::from(c.floor_t))),
                (col.x(c.sky[0]), col.y(t)),
                1.,
                [134, 175, 190],
            );
        }
    }
    for (plane, parts) in strokes
        .into_iter()
        .enumerate()
        .filter(|(_, v)| !v.is_empty())
    {
        if plane == 4 {
            canvas.body.push_str(r#"<g opacity=".72">"#);
            for (n, a, r, trace) in parts {
                let rgb = trace.unwrap_or(if a.designant {
                    [135, 105, 144]
                } else {
                    [134, 130, 135]
                });
                let d = arc_path(col, n, a, &r);
                stroke(
                    &mut canvas.body,
                    &d,
                    &color(rgb),
                    if a.designant { 3.5 } else { 2.8 },
                );
            }
            canvas.end_group();
        } else {
            // Paint opacity into a luminance mask. Joins within one color stay seamless.
            let id = canvas.id();
            let w = col.width() + 2 * super::BLEED;
            let h = col.height;
            let mut mask = String::new();
            for (n, a, r, _) in parts {
                let d = arc_path(col, n, a, &r);
                let paint = arc_opacity(canvas, col, n, a, &r);
                stroke(&mut mask, &d, &paint, 10.);
            }
            let rgb = [
                [183, 113, 176],
                [71, 140, 184],
                [67, 157, 125],
                [111, 105, 124],
            ][plane];
            write!(canvas.defs,r#"<mask id="m{id}" maskUnits="userSpaceOnUse" x="0" y="0" width="{w}" height="{h}">{mask}</mask>"#).unwrap();
            write!(
                canvas.body,
                r#"<rect width="{w}" height="{h}" fill="{}" mask="url(#m{id})"/>"#,
                color(rgb)
            )
            .unwrap();
        }
    }
    for (sprite, x, y, w, alpha) in sky_taps {
        key(canvas, sprite, x, y, w, alpha);
    }
    for g in groups() {
        for flick in &g.flicks {
            let t = f64::from(flick.time);
            if col.time.contains(&t) && g.is_visible_at(t) {
                let x = col.x(flick.position[0]);
                let y = col.y(t);
                let dx = flick.direction[0] as f32;
                let dy = -flick.direction[1] as f32;
                let len = dx.hypot(dy).max(0.001);
                let (u, v) = (dx / len, dy / len);
                let tip = (x + 12. * u, y + 12. * v);
                let ink = [125, 89, 153];
                canvas.line((x, y), tip, 2.5, ink);
                for sign in [-1., 1.] {
                    canvas.line(
                        tip,
                        (
                            tip.0 - 5. * u + sign * 4. * v,
                            tip.1 - 5. * v - sign * 4. * u,
                        ),
                        2.5,
                        ink,
                    );
                }
            }
        }
    }
}

fn key(canvas: &mut Canvas, id: &str, x: f32, y: f32, w: f32, alpha: f32) {
    let h = if id == "tap" { 18. } else { 12. };
    canvas.sprite(id, [x - w / 2., y - h, w, h], alpha);
}

fn hold(canvas: &mut Canvas, col: &Column, lane: u8, n: &Note, r: Range<f64>) {
    let x = col.lane(lane) - 27.;
    let head = col.y(f64::from(n.t));
    let tail = col.y(f64::from(n.end));
    let cropped = r.start > f64::from(n.t) || r.end < f64::from(n.end);
    if cropped {
        if r.end <= r.start {
            return;
        }
        let id = canvas.id();
        let top = col.y(r.end);
        write!(canvas.defs,r#"<clipPath id="h{id}"><rect x="{x:.2}" y="{top:.2}" width="54" height="{:.3}"/></clipPath>"#,col.y(r.start)-top).unwrap();
        write!(canvas.body, r#"<g clip-path="url(#h{id})">"#).unwrap();
    }
    canvas.sprite("hold", [x, tail, 54., (head - tail).max(1.)], 1.);
    if cropped {
        canvas.end_group();
    }
}

fn endpoints(n: &Note, a: &Arc, r: &Range<f64>) -> ([f64; 2], [f64; 2]) {
    (
        a.point(n.phase(r.start)),
        if n.t == n.end {
            a.b
        } else {
            a.point(n.phase(r.end))
        },
    )
}

fn arc_path(col: &Column, n: &Note, a: &Arc, r: &Range<f64>) -> String {
    let (first, last) = endpoints(n, a, r);
    let (x0, x1) = (col.x(first[0]), col.x(last[0]));
    let (y0, y1) = (col.y(r.start), col.y(r.end));
    let mut d = format!("M{x0:.3} {y0:.3}");
    let x = |p: f32| col.x(a.point(n.phase(r.start + f64::from(p) * (r.end - r.start)))[0]);
    if n.t == n.end
        || [0.25, 0.75]
            .into_iter()
            .all(|p| (x(p) - (x0 + (x1 - x0) * p)).abs() < 0.01)
    {
        write!(d, "L{x1:.3} {y1:.3}").unwrap();
    } else {
        // Interpolate four points per cubic. AFF easing stays smooth even at high zoom.
        let y = |p: f32| y0 + (y1 - y0) * p;
        for i in 0..4 {
            let start = i as f32 / 4.;
            let end = start + 0.25;
            let u = start + 1. / 12.;
            let v = end - 1. / 12.;
            let (l, h) = (x(start), x(end));
            let s = (27. * x(u) - 8. * l - h) / 6.;
            let t = (27. * x(v) - l - 8. * h) / 6.;
            write!(
                d,
                "C{:.3} {:.3} {:.3} {:.3} {h:.3} {:.3}",
                (2. * s - t) / 3.,
                y(u),
                (2. * t - s) / 3.,
                y(v),
                y(end)
            )
            .unwrap();
        }
    }
    d
}

fn stroke(out: &mut String, path: &str, paint: &str, width: f32) {
    write!(out,r#"<path d="{path}" fill="none" stroke="{paint}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>"#).unwrap();
}

fn arc_opacity(canvas: &mut Canvas, col: &Column, n: &Note, a: &Arc, r: &Range<f64>) -> String {
    let (first, last) = endpoints(n, a, r);
    let gray = |h: f64| color([(255. * (0.36 + 0.59 * h.clamp(0., 1.))).round() as u8; 3]);
    if (first[1] - last[1]).abs() < 0.001 {
        return gray(first[1]);
    }
    let (y0, y1) = (col.y(r.start), col.y(r.end));
    let x0 = col.x(first[0]);
    let x1 = if y0 == y1 { col.x(last[0]) } else { x0 };
    if x0 == x1 && y0 == y1 {
        return gray(first[1]);
    }
    let id = canvas.id();
    write!(canvas.defs,r#"<linearGradient id="a{id}" gradientUnits="userSpaceOnUse" x1="{x0:.3}" y1="{y0:.3}" x2="{x1:.3}" y2="{y1:.3}">"#).unwrap();
    for i in 0..=4 {
        let f = f64::from(i) / 4.;
        let h = if n.t == n.end {
            first[1] + (last[1] - first[1]) * f
        } else {
            a.point(n.phase(r.start + (r.end - r.start) * f))[1]
        };
        write!(
            canvas.defs,
            r#"<stop offset="{f}" stop-color="{}"/>"#,
            gray(h)
        )
        .unwrap();
    }
    canvas.defs.push_str("</linearGradient>");
    format!("url(#a{id})")
}
