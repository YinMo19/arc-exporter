mod engine;
mod layout;
pub use layout::Layout;
mod state;
mod util;

use crate::chart::Chart;
use anyhow::{Context, Result, ensure};
use engine::{Engines, Program};
pub use state::{Asset, Object, Pose};
use state::{Task, World, local_file};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
};

#[derive(Clone)]
pub struct Command {
    pub time: i32,
    pub group: usize,
    pub name: String,
    pub args: Vec<f64>,
}
#[derive(Default)]
pub struct Storyboard {
    pub objects: Vec<Object>,
    pub assets: Vec<Asset>,
}

struct Script {
    program: Program,
    command: Command,
}
impl Script {
    fn run(&self, engines: &Engines, function: &str, time: f64, optional: bool) -> Result<()> {
        engines.reset_budget();
        let args = std::iter::once(time)
            .chain(self.command.args.iter().copied())
            .collect::<Vec<_>>();
        self.program
            .call(function, &args, optional)
            .with_context(|| format!("{} at {} ms", self.command.name, self.command.time))
    }
}

struct Sources {
    commands: Vec<(Command, PathBuf)>,
    updates: Vec<usize>,
}

fn discover(roots: &[PathBuf], chart: &Chart) -> Result<Sources> {
    let mut sources = Vec::new();
    let mut updates = Vec::new();
    for ext in ["lua", "js"] {
        if let Some(path) = local_file(roots, &format!("init.{ext}"))? {
            updates.push(sources.len());
            sources.push((
                Command {
                    time: 0,
                    group: 0,
                    name: "init".into(),
                    args: vec![],
                },
                path,
            ));
        }
    }
    let mut missing = HashSet::new();
    for cmd in &chart.controls.scripts {
        let mut found = None;
        for ext in ["lua", "js"] {
            if let Some(path) = local_file(roots, &format!("{}.{ext}", cmd.name))? {
                found = Some(path);
                break;
            }
        }
        if let Some(path) = found {
            sources.push((cmd.clone(), path));
        } else if missing.insert(&cmd.name) {
            eprintln!(
                "Missing Scenecontrol script {} at {} ms",
                cmd.name, cmd.time
            );
        }
    }

    ensure!(sources.len() <= 100_000, "scene event limit exceeded");
    Ok(Sources {
        commands: sources,
        updates,
    })
}

fn load_programs(
    sources: Vec<(Command, PathBuf)>,
    updates: &[usize],
    world: &RefCell<World>,
    engines: &mut Engines,
    judgments: usize,
) -> Result<Vec<Script>> {
    let mut scripts = Vec::new();
    let mut ids = HashMap::<String, usize>::new();
    let mut cache = HashMap::<PathBuf, String>::new();
    for (i, (command, path)) in sources.into_iter().enumerate() {
        crate::cancel::check()?;
        ensure!(path.metadata()?.len() <= 1 << 20, "scene script too large");
        let source = match cache.entry(path.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(std::fs::read_to_string(&path)?)
            }
        };
        {
            let mut world = world.borrow_mut();
            world.script = i;
            world.time = command.time;
        }
        let id = ids.entry(command.name.clone()).or_default();
        let program = engines
            .load(
                path.extension().and_then(|e| e.to_str()).unwrap_or(""),
                source,
                &command,
                *id,
                judgments,
            )
            .with_context(|| format!("loading {}", path.display()))?;
        *id += 1;
        let script = Script { program, command };
        if !updates.contains(&i) {
            script.run(engines, "onAffCommand", script.command.time.into(), false)?;
        }
        scripts.push(script);
    }

    Ok(scripts)
}

fn sample(
    world: &RefCell<World>,
    engines: &Engines,
    scripts: &[Script],
    updates: &[usize],
    offset: i32,
    seconds: f64,
    fps: i32,
) -> Result<()> {
    world.borrow_mut().animating = true;
    let tasks = std::mem::take(&mut world.borrow_mut().tasks);
    let mut tracks = (0..world.borrow().objects.len())
        .map(|_| Vec::new())
        .collect::<Vec<_>>();
    for t in tasks {
        tracks[t.object].push(t);
    }
    tracks.retain(|t| !t.is_empty());
    for t in &mut tracks {
        t.sort_by(|a, b| a.start.total_cmp(&b.start));
    }
    let mut previous = vec![None; tracks.len()];
    let first = -8 * fps;
    let end = (seconds * f64::from(fps)).ceil() as i32;
    let mut key_count = 0usize;
    for frame in first..=end {
        crate::cancel::check()?;
        let millis = (i64::from(frame) * 1000).div_euclid(i64::from(fps)) - i64::from(offset);
        let time = millis.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        world.borrow_mut().time = time;
        for (track, previous) in tracks.iter().zip(&mut previous) {
            let current = track
                .partition_point(|t| t.start <= f64::from(time))
                .saturating_sub(1);
            let dispatch = |t: &Task, v: f64| scripts[t.script].run(engines, &t.function, v, false);
            if let Some((last, last_time)) = *previous {
                for (n, t) in track[last..current].iter().enumerate() {
                    let at = f64::from(time).clamp(t.start, t.end);
                    if n != 0 || at != last_time {
                        dispatch(t, at)?;
                    }
                }
            }
            let t = &track[current];
            let clamped = f64::from(time).clamp(t.start, t.end);
            if *previous != Some((current, clamped)) {
                dispatch(t, clamped)?;
                *previous = Some((current, clamped));
            }
        }
        for &i in updates {
            scripts[i].run(engines, "update", time.into(), true)?;
        }
        let mut w = world.borrow_mut();
        key_count += w.record();
        ensure!(
            key_count <= 4_000_000,
            "scene animation exceeds the keyframe budget"
        );
    }

    Ok(())
}

impl Storyboard {
    pub fn bake(chart: &mut Chart, dir: &Path, seconds: f64, fps: i32) -> Result<Self> {
        let mut roots = vec![dir.join("Scenecontrol")];
        if let Some(root) = crate::project::one_data() {
            roots.push(root.join("Scenecontrol"));
        }
        let roots: Vec<_> = roots
            .into_iter()
            .filter_map(|p| p.canonicalize().ok())
            .collect();
        let Sources { commands, updates } = discover(&roots, chart)?;
        if commands.is_empty() {
            return Ok(Self::default());
        }
        let world = Rc::new(RefCell::new(World {
            roots,
            ticks: chart.ticks.clone(),
            ..World::default()
        }));
        let mut engines = Engines::new(world.clone());
        let scripts = load_programs(commands, &updates, &world, &mut engines, chart.ticks.len())?;
        sample(
            &world,
            &engines,
            &scripts,
            &updates,
            chart.offset,
            seconds,
            fps,
        )?;
        drop(scripts);
        drop(engines);
        let w = Rc::try_unwrap(world)
            .map_err(|_| anyhow::anyhow!("scene engine still in use"))?
            .into_inner();
        for (name, t, param, v) in w.builtin {
            match name.as_str() {
                "hidegroup" => chart
                    .groups
                    .get_mut(param as usize)
                    .context("unknown scene timing group")?
                    .hide_at(t, v != 0),
                "enwidencamera" => chart.controls.camera.push(t, param, v != 0)?,
                "enwidenlanes" => chart.controls.lanes.push(t, param, v != 0)?,
                _ => unreachable!(),
            }
        }
        for g in &mut chart.groups {
            g.sort_visibility();
        }
        chart.controls.sort();
        Ok(Self {
            objects: w.objects,
            assets: w.assets,
        })
    }
}
