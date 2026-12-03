use super::Layout;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub xy: [f32; 3],
    pub scale: [f32; 3],
    pub rotate: [f32; 3],
    pub additive: bool,
    pub combo_color: Option<[u8; 4]>,
    pub color: [u8; 4],
    pub active: bool,
    pub layer: i8,
    pub order: i32,
    pub asset: usize,
    pub parent: Option<usize>,
}
impl Default for Pose {
    fn default() -> Self {
        Self {
            xy: [0.; 3],
            scale: [1.; 3],
            rotate: [0.; 3],
            color: [255; 4],
            additive: false,
            combo_color: None,
            active: true,
            layer: 1,
            order: 0,
            asset: 0,
            parent: None,
        }
    }
}

#[derive(Hash, PartialEq, Eq, Clone)]
pub enum Asset {
    Empty,
    Image(PathBuf),
    Text(String, Layout),
}

pub struct Object {
    pub name: String,
    pub layout: Layout,
    pub pose: Pose,
    pub keys: Vec<(i32, Pose)>,
}
impl Object {
    pub fn at(&self, time: i32) -> Pose {
        self.keys[..self.keys.partition_point(|k| k.0 <= time)]
            .last()
            .map(|k| k.1)
            .unwrap_or(Pose {
                active: false,
                ..Pose::default()
            })
    }
}

pub struct Task {
    pub object: usize,
    pub start: f64,
    pub end: f64,
    pub function: String,
    pub script: usize,
}
#[derive(Default)]
pub struct World {
    pub objects: Vec<Object>,
    pub(super) names: HashMap<String, usize>,
    pub assets: Vec<Asset>,
    pub(super) indices: HashMap<Asset, usize>,
    pub tasks: Vec<Task>,
    pub animating: bool,
    pub builtin: Vec<(String, i32, f64, i32)>,
    pub random: u32,
    pub virtual_files: HashMap<String, String>,
    pub script: usize,
    pub time: i32,
    pub ticks: Vec<i32>,
    pub roots: Vec<PathBuf>,
}

fn finite(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|v| v.is_finite())
        .context("expected a finite number")
}
fn vec3(a: &[Value], keys: [&str; 3], default: f32) -> Result<[f32; 3]> {
    let mut out = [default; 3];
    for (i, key) in keys.iter().enumerate() {
        if let Some(v) = a
            .first()
            .filter(|v| v.is_object())
            .and_then(|v| v.get(key))
            .or_else(|| a.get(i).filter(|v| v.is_number()))
        {
            out[i] = finite(v)? as f32;
        }
    }
    Ok(out)
}
pub fn local_file(roots: &[PathBuf], path: &str) -> Result<Option<PathBuf>> {
    let relative = Path::new(path);
    ensure!(
        !path.is_empty()
            && relative.components().all(|c| matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )),
        "invalid scene asset path {path}"
    );
    for root in roots {
        if let Ok(file) = root.join(relative).canonicalize()
            && file.starts_with(root)
            && file.is_file()
        {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

impl World {
    fn intern(&mut self, asset: Asset) -> Result<usize> {
        if let Some(&i) = self.indices.get(&asset) {
            return Ok(i);
        }
        ensure!(
            self.assets.len() < 4096,
            "too many distinct scene images or text labels"
        );
        let i = self.assets.len();
        self.indices.insert(asset.clone(), i);
        self.assets.push(asset);
        Ok(i)
    }

    fn object(&mut self, name: &str, layout: Layout, asset: Asset) -> Result<usize> {
        if let Some(i) = self.names.get(name) {
            return Ok(*i);
        }
        ensure!(self.objects.len() < 4096, "too many scene objects");
        let pose = Pose {
            asset: self.intern(asset)?,
            ..Pose::default()
        };
        let id = self.objects.len();
        self.objects.push(Object {
            name: name.into(),
            layout,
            pose,
            keys: Vec::new(),
        });
        self.names.insert(name.into(), id);
        Ok(id)
    }

    pub fn call(&mut self, id: i32, method: &str, a: &[Value]) -> Result<Value> {
        let op = method.to_ascii_lowercase();
        if id < 0 {
            return self.scene(&op, a);
        }
        let index = id as usize;
        let object = self
            .objects
            .get(index)
            .context("unknown scene controller")?;
        if op.starts_with("get") {
            return self.get(object, &op, a);
        }
        self.set(index, &op, a)
    }

    fn scene(&mut self, op: &str, a: &[Value]) -> Result<Value> {
        let num = |i: usize| a.get(i).context("missing argument").and_then(finite);
        let string = |i: usize| a.get(i).and_then(Value::as_str).context("expected string");
        if op.starts_with("ease.") || op.starts_with("color.") {
            return super::util::call(op, a);
        }
        Ok(match op {
            "flat.log" => Value::Null,
            "flat.tofloat" => json!(string(0)?.parse::<f64>()?),
            "flat.getrandomseed" => json!(self.random),
            "flat.rand" => {
                self.random = self.random.wrapping_mul(1664525).wrapping_add(1013904223);
                json!(num(0)? + (num(1)? - num(0)?) * f64::from(self.random) / 4294967296.)
            }
            "flat.readfile" => {
                let path = string(0)?;
                if let Some(s) = self.virtual_files.get(path) {
                    json!(s)
                } else {
                    let p = local_file(&self.roots, path)?.context("missing scene text file")?;
                    ensure!(p.metadata()?.len() <= (1 << 20), "scene file too large");
                    json!(std::fs::read_to_string(p)?)
                }
            }
            "flat.writefile" => {
                let path = string(0)?;
                let contents = string(1)?;
                ensure!(
                    contents.len() <= (1 << 20) && self.virtual_files.len() < 64,
                    "scene file limit exceeded"
                );
                self.virtual_files.insert(path.into(), contents.into());
                Value::Null
            }
            "createsprite" => {
                let path = string(1)?;
                let blend = a.get(2).and_then(Value::as_str).unwrap_or("Default");
                let additive = matches!(blend.to_ascii_lowercase().as_str(), "add" | "additive");
                ensure!(
                    additive
                        || matches!(
                            blend.to_ascii_lowercase().as_str(),
                            "default" | "normal" | "alpha"
                        ),
                    "unsupported scene blend mode {blend}"
                );
                let image = local_file(&self.roots, path)?
                    .with_context(|| format!("missing scene sprite {path}"))?;
                let id = self.object(string(0)?, Layout::default(), Asset::Image(image))?;
                self.objects[id].pose.additive = additive;
                json!(id)
            }
            "createtext" => json!(self.object(string(0)?, Layout::from_args(a), Asset::Empty)?),
            "getsprite" | "gettext" => self
                .names
                .get(string(0)?)
                .map_or(Value::Null, |id| json!(id)),
            "getbackground" | "getuipause" | "getuiinfo" | "getuihpbar" => {
                json!(self.object(op, Layout::default(), Asset::Empty)?)
            }
            "getcombo" => json!(self.ticks.partition_point(|&v| {
                v <= a
                    .first()
                    .and_then(Value::as_f64)
                    .unwrap_or(f64::from(self.time)) as i32
            })),
            "register" => {
                ensure!(
                    !self.animating,
                    "register must be called during scene setup"
                );
                let object = num(0)? as usize;
                let start = num(1)?;
                let duration = num(2)?;
                ensure!(
                    object < self.objects.len() && duration >= 0. && self.tasks.len() < 100000,
                    "invalid scene registration"
                );
                self.tasks.push(Task {
                    object,
                    start,
                    end: start + duration,
                    function: string(3)?.into(),
                    script: self.script,
                });
                Value::Null
            }
            "enwidencamera" | "enwidenlanes" | "hidegroup" => {
                ensure!(
                    self.builtin.len() < 100_000,
                    "too many scene control events"
                );
                self.builtin.push((
                    op.to_owned(),
                    num(0)? as i32,
                    num(1)?,
                    a.get(2)
                        .and_then(Value::as_bool)
                        .map(i32::from)
                        .unwrap_or_else(|| a.get(2).and_then(Value::as_f64).unwrap_or(0.) as i32),
                ));
                Value::Null
            }
            _ => bail!("unsupported Scene method {op}"),
        })
    }

    fn get(&self, object: &Object, op: &str, a: &[Value]) -> Result<Value> {
        let mut p = object.pose;
        if let Some(time) = a.first().and_then(Value::as_f64)
            && time < f64::from(self.time)
        {
            p = object.at(time as i32);
        }
        Ok(match op {
            "gettranslationat" => json!({"x":p.xy[0],"y":p.xy[1],"z":p.xy[2]}),
            "getrotationat" => json!({"x":p.rotate[0],"y":p.rotate[1],"z":p.rotate[2]}),
            "getscaleat" => json!({"x":p.scale[0],"y":p.scale[1],"z":p.scale[2]}),
            "getcolorat" => {
                json!({"r":p.color[0],"g":p.color[1],"b":p.color[2],"a":p.color[3]})
            }
            "getalphaat" => json!(p.color[3]),
            "getactiveat" => json!(p.active),
            "getlayerorderat" => json!(p.order),
            "getlayernameat" => {
                json!(["Background", "Foreground", "Topmost"][p.layer as usize])
            }
            "gettextat" => match &self.assets[p.asset] {
                Asset::Text(s, _) => json!(s),
                _ => json!(""),
            },
            _ => bail!("unsupported controller method {op}"),
        })
    }

    fn set(&mut self, index: usize, op: &str, a: &[Value]) -> Result<Value> {
        let num = |i: usize| a.get(i).context("missing argument").and_then(finite);
        let string = |i: usize| a.get(i).and_then(Value::as_str).context("expected string");
        let object = &self.objects[index];
        let mut p = object.pose;
        match op {
            "settranslation" => p.xy = vec3(a, ["x", "y", "z"], 0.)?,
            "setrotation" => p.rotate = vec3(a, ["x", "y", "z"], 0.)?,
            "setscale" => p.scale = vec3(a, ["x", "y", "z"], 1.)?,
            "setcolor" | "setcombocolor" => {
                let rgb = vec3(a, ["r", "g", "b"], 255.)?;
                let color = [
                    rgb[0] as u8,
                    rgb[1] as u8,
                    rgb[2] as u8,
                    a.first()
                        .and_then(|v| v.get("a"))
                        .or_else(|| a.get(3))
                        .and_then(Value::as_f64)
                        .unwrap_or(255.) as u8,
                ];
                if op == "setcombocolor" {
                    p.combo_color = Some(color)
                } else {
                    p.color = color;
                }
            }
            "setalpha" => p.color[3] = num(0)?.round() as u8,
            "setactive" => {
                p.active = a
                    .first()
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| a.first().and_then(Value::as_f64) != Some(0.))
            }
            "settext" => {
                p.asset = self.intern(Asset::Text(string(0)?.into(), object.layout.clone()))?;
            }
            "setlayername" => {
                p.layer = match string(0)?.to_ascii_lowercase().as_str() {
                    "background" => 0,
                    "foreground" | "default" => 1,
                    "topmost" => 2,
                    s => bail!("unsupported scene layer {s}"),
                }
            }
            "setlayerorder" => p.order = num(0)? as i32,
            "setparent" => {
                let parent = a.first().and_then(Value::as_u64).map(|v| v as usize);
                let mut next = parent;
                while let Some(i) = next {
                    ensure!(i != index, "cycle in scene parents");
                    next = self.objects.get(i).context("unknown parent")?.pose.parent;
                }
                p.parent = parent;
            }
            "reset" => {
                p = Pose {
                    asset: p.asset,
                    additive: p.additive,
                    ..Pose::default()
                }
            }
            "destroytarget" => p.active = false,
            _ => bail!("unsupported controller method {op}"),
        }
        self.objects[index].pose = p;
        Ok(Value::Null)
    }

    pub fn record(&mut self) -> usize {
        let mut count = 0;
        for object in &mut self.objects {
            if object.keys.last().is_none_or(|v| v.1 != object.pose) {
                object.keys.push((self.time, object.pose));
                count += 1;
            }
        }
        count
    }
}
