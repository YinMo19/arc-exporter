use super::{Command, state::World};
use anyhow::{Context, Result, anyhow};
use mlua::{Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, VmState};
use rquickjs::{CatchResultExt, Context as Js, Runtime};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

type Shared = Rc<RefCell<World>>;
fn err(e: impl std::fmt::Display) -> anyhow::Error {
    anyhow!("{e}")
}
pub struct Engines {
    lua: Option<Lua>,
    js: Option<Runtime>,
    deadline: Rc<Cell<Instant>>,
    world: Shared,
}
pub enum Program {
    Lua(Table),
    Js(Js),
}
impl Engines {
    pub fn new(world: Shared) -> Self {
        Self {
            world,
            lua: None,
            js: None,
            deadline: Rc::new(Cell::new(Instant::now())),
        }
    }
    pub fn reset_budget(&self) {
        self.deadline
            .set(Instant::now() + Duration::from_millis(250));
    }
    fn lua(&mut self) -> Result<&Lua> {
        if self.lua.is_none() {
            let lua = Lua::new_with(
                StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::BIT,
                LuaOptions::default(),
            )
            .map_err(err)?;
            lua.set_memory_limit(64 << 20).map_err(err)?;
            for name in ["load", "loadfile", "dofile", "collectgarbage"] {
                lua.globals().set(name, mlua::Nil).map_err(err)?;
            }
            let deadline = self.deadline.clone();
            lua.set_hook(
                HookTriggers::new().every_nth_instruction(10000),
                move |_, _| {
                    if Instant::now() > deadline.get() {
                        Err(mlua::Error::runtime(
                            "scene script exceeded its time budget",
                        ))
                    } else {
                        Ok(VmState::Continue)
                    }
                },
            )
            .map_err(err)?;
            let world = self.world.clone();
            let host = lua
                .create_function(move |lua, (id, name, args): (i32, String, Table)| {
                    let args = args
                        .sequence_values::<mlua::Value>()
                        .map(|v| lua.from_value(v?))
                        .collect::<mlua::Result<Vec<Value>>>()?;
                    let v = world
                        .borrow_mut()
                        .call(id, &name, &args)
                        .map_err(|e| mlua::Error::runtime(e.to_string()))?;
                    if v.is_null() {
                        Ok(mlua::Value::Nil)
                    } else {
                        lua.to_value(&v)
                    }
                })
                .map_err(err)?;
            lua.globals().set("__host", host).map_err(err)?;
            self.lua = Some(lua);
        }
        Ok(self.lua.as_ref().unwrap())
    }
    pub fn load(
        &mut self,
        ext: &str,
        source: &str,
        cmd: &Command,
        index: usize,
        max: usize,
    ) -> Result<Program> {
        self.reset_budget();
        if ext == "lua" {
            let lua = self.lua()?;
            let t = lua.create_table().map_err(err)?;
            let meta = lua.create_table().map_err(err)?;
            meta.set("__index", lua.globals()).map_err(err)?;
            t.set_metatable(Some(meta)).map_err(err)?;
            t.set("_G", t.clone()).map_err(err)?;
            for (k, v) in [
                ("EventID", index as i64),
                ("BaseTiming", i64::from(cmd.time)),
                ("TimingGroup", cmd.group as i64),
                ("MaxCombo", max as i64),
            ] {
                t.set(k, v).map_err(err)?;
            }
            for code in [include_str!("api.lua"), source] {
                lua.load(code)
                    .set_mode(mlua::chunk::ChunkMode::Text)
                    .set_environment(t.clone())
                    .set_name(&cmd.name)
                    .exec()
                    .map_err(err)?;
            }
            return Ok(Program::Lua(t));
        }
        if self.js.is_none() {
            let rt = Runtime::new().map_err(err)?;
            rt.set_memory_limit(64 << 20);
            rt.set_max_stack_size(512 << 10);
            let deadline = self.deadline.clone();
            rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline.get())));
            self.js = Some(rt);
        }
        let ctx = Js::full(self.js.as_ref().unwrap()).map_err(err)?;
        let world = self.world.clone();
        ctx.with(|cx| -> Result<()> {
            let host = rquickjs::Function::new(
                cx.clone(),
                move |id: i32, name: String, encoded: String| -> String {
                    let result = serde_json::from_str::<Vec<Value>>(&encoded)
                        .map_err(anyhow::Error::from)
                        .and_then(|a| world.borrow_mut().call(id, &name, &a));
                    match result {
                        Ok(v) => json!({"value":v}),
                        Err(e) => json!({"error":e.to_string()}),
                    }
                    .to_string()
                },
            )
            .map_err(err)?;
            let globals = cx.globals();
            globals.set("__host", host).map_err(err)?;
            for (k, v) in [
                ("EventID", index as i64),
                ("BaseTiming", i64::from(cmd.time)),
                ("TimingGroup", cmd.group as i64),
                ("MaxCombo", max as i64),
            ] {
                globals.set(k, v).map_err(err)?;
            }
            let code = format!(
                "{}\n{}\n;globalThis.__callback=(name)=>eval(name);",
                include_str!("api.js"),
                source
            );
            cx.eval::<(), _>(code).catch(&cx).map_err(err)
        })?;
        Ok(Program::Js(ctx))
    }
}

impl Program {
    pub fn call(&self, name: &str, args: &[f64], optional: bool) -> Result<()> {
        match self {
            Self::Lua(t) => {
                let Some(f) = t.get::<Option<Function>>(name).map_err(err)? else {
                    return if optional {
                        Ok(())
                    } else {
                        Err(anyhow!("missing Lua callback {name}"))
                    };
                };
                f.call::<()>(mlua::MultiValue::from_vec(
                    args.iter().map(|&x| mlua::Value::Number(x)).collect(),
                ))
                .map_err(err)
            }
            Self::Js(ctx) => ctx.with(|cx| -> Result<()> {
                anyhow::ensure!(
                    !name.is_empty()
                        && name
                            .bytes()
                            .all(|v| v.is_ascii_alphanumeric() || v == b'_' || v == b'$'),
                    "invalid callback name {name}"
                );
                let lookup = cx
                    .globals()
                    .get::<_, rquickjs::Function>("__callback")
                    .map_err(err)?;
                let f = lookup.call::<_, rquickjs::Function>((name,)).catch(&cx);
                let f = match f {
                    Ok(f) => f,
                    Err(_) if optional => return Ok(()),
                    Err(e) => return Err(err(e).context(format!("looking up {name}"))),
                };
                let mut a = rquickjs::function::Args::new(cx.clone(), args.len());
                a.push_args(args.iter().copied()).map_err(err)?;
                f.call_arg::<()>(a).catch(&cx).map_err(err)
            }),
        }
        .with_context(|| format!("scene callback {name}"))
    }
}
