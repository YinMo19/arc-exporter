use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn bounce(t: f64) -> f64 {
    let (x, bias) = if t < 1. / 2.75 {
        (t, 0.)
    } else if t < 2. / 2.75 {
        (t - 1.5 / 2.75, 0.75)
    } else if t < 2.5 / 2.75 {
        (t - 2.25 / 2.75, 0.9375)
    } else {
        (t - 2.625 / 2.75, 0.984375)
    };
    7.5625 * x * x + bias
}
fn easing(name: &str, t: f64) -> Result<f64> {
    if name == "linear" {
        return Ok(t);
    }
    let (direction, family) = ["inout", "out", "in"]
        .into_iter()
        .find_map(|d| name.strip_prefix(d).map(|f| (d, f)))
        .context("unknown easing direction")?;
    let ease = |x: f64| -> Result<f64> {
        Ok(match family {
            "sine" => 1. - (x * PI / 2.).cos(),
            "quad" => x * x,
            "cubic" => x.powi(3),
            "quart" => x.powi(4),
            "quint" => x.powi(5),
            "expo" if x == 0. => 0.,
            "expo" => (10. * x - 10.).exp2(),
            "circ" => 1. - (1. - x * x).sqrt(),
            "back" => {
                let c = if direction == "inout" {
                    1.70158 * 1.525
                } else {
                    1.70158
                };
                (c + 1.) * x.powi(3) - c * x * x
            }
            "elastic" if x == 0. || x == 1. => x,
            "elastic" => -(10. * x - 10.).exp2() * ((10. * x - 10.75) * 2. * PI / 3.).sin(),
            "bounce" => 1. - bounce(1. - x),
            _ => bail!("unknown easing family {family}"),
        })
    };
    Ok(match direction {
        "in" => ease(t)?,
        "out" => 1. - ease(1. - t)?,
        _ if t < 0.5 => ease(2. * t)? / 2.,
        _ => 1. - ease(2. - 2. * t)? / 2.,
    })
}

pub fn call(name: &str, args: &[Value]) -> Result<Value> {
    let num = |i: usize| {
        args.get(i)
            .and_then(Value::as_f64)
            .context("expected number")
    };
    let text = |i: usize| {
        args.get(i)
            .and_then(Value::as_str)
            .context("expected string")
    };
    if let Some(method) = name.strip_prefix("ease.") {
        let (method, offset) = if method == "easing" {
            (text(0)?.to_ascii_lowercase(), 1)
        } else {
            (method.into(), 0)
        };
        let start = num(offset)?;
        let end = num(offset + 1)?;
        return Ok(json!(
            start + (end - start) * easing(&method, num(offset + 2)?)?
        ));
    }
    if name == "color.hextorgba" || name == "color.hextohsva" {
        let text = text(0)?.trim_start_matches('#');
        ensure!(text.len() == 6 || text.len() == 8, "invalid hex color");
        let n = u32::from_str_radix(text, 16)?;
        let [r, g, b, a] = (if text.len() == 6 { n << 8 | 255 } else { n }).to_be_bytes();
        if name.ends_with("hsva") {
            return Ok(hsv(r.into(), g.into(), b.into(), a.into()));
        }
        return Ok(json!({"r":r,"g":g,"b":b,"a":a}));
    }
    let hsv_input = name.starts_with("color.hsva");
    let keys = if hsv_input {
        ["h", "s", "v", "a"]
    } else {
        ["r", "g", "b", "a"]
    };
    let [x, y, z, a] = std::array::from_fn(|i| {
        args.first()
            .and_then(|v| v.get(keys[i]))
            .or_else(|| args.get(i))
            .and_then(Value::as_f64)
            .unwrap_or(if i == 3 { 255. } else { 0. })
    });
    if name == "color.rgbatohsva" {
        return Ok(hsv(x, y, z, a));
    }
    let [r, g, b] = if hsv_input {
        let h = x.rem_euclid(360.) / 60.;
        let s = y / 100.;
        let v = z / 100.;
        [5., 3., 1.].map(|n| {
            let k = (n + h) % 6.;
            (255. * (v - v * s * k.min(4. - k).clamp(0., 1.))).round() as u8
        })
    } else {
        [x, y, z].map(|v| v.round() as u8)
    };
    match name {
        "color.hsvatorgba" => Ok(json!({"r":r,"g":g,"b":b,"a":a})),
        "color.rgbatohex" | "color.hsvatohex" => {
            Ok(json!(format!("#{r:02X}{g:02X}{b:02X}{:02X}", a as u8)))
        }
        _ => bail!("unsupported utility {name}"),
    }
}
fn hsv(r: f64, g: f64, b: f64, a: f64) -> Value {
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d == 0. {
        0.
    } else if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    json!({"h":h*60.,"s":if max==0.{0.}else{100.*d/max},"v":max*100./255.,"a":a})
}
