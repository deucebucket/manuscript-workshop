//! Sandboxed instances: wasmtime engine, limits and the `ws.call` import.
use crate::hostapi::{Ctx, HostApi};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use wasmtime::{Caller, Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc};
use ws_addon_sdk::{Event, HostReply, HostRequest, Reply};

/// How often the epoch ticker fires.
const TICK: Duration = Duration::from_millis(50);

/// Per-instance resource limits.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub memory_bytes: usize,
    /// Fuel (roughly instructions) per dispatch.
    pub fuel: u64,
    /// Wall-clock budget per dispatch.
    pub deadline: Duration,
    /// Largest JSON message either way (request, event, reply). Never above `memory_bytes`.
    pub max_message_bytes: usize,
}

const MAX_TABLE_ELEMENTS: usize = 10_000;

impl Default for Limits {
    fn default() -> Self {
        Limits { memory_bytes: 64 << 20, fuel: 50_000_000, deadline: Duration::from_secs(2), max_message_bytes: 4 << 20 }
    }
}

/// The engine plus its epoch ticker thread (stopped on drop).
pub(crate) struct Runtime {
    pub engine: Engine,
    stop: Arc<AtomicBool>,
}

impl Runtime {
    pub fn new() -> Result<Runtime, String> {
        let mut cfg = Config::new();
        cfg.consume_fuel(true).epoch_interruption(true);
        // Keep what rustc's wasm32 output needs (MVP, bulk memory, sign-ext,
        // mutable globals, reference types, multi-value); refuse the rest.
        cfg.wasm_multi_memory(false).wasm_memory64(false).wasm_simd(false).wasm_relaxed_simd(false);
        cfg.wasm_tail_call(false).wasm_gc(false);
        let engine = Engine::new(&cfg).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let (e2, s2) = (engine.clone(), stop.clone());
        std::thread::spawn(move || {
            while !s2.load(Ordering::Relaxed) {
                std::thread::sleep(TICK);
                e2.increment_epoch();
            }
        });
        Ok(Runtime { engine, stop })
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Data {
    api: HostApi,
    limits: StoreLimits,
    max_message: usize,
    /// The wall-clock budget of one dispatch, in epoch ticks.
    deadline_ticks: u64,
}

/// `data[ptr..ptr+len]` if it is in bounds and `len` is within `cap`.
fn window(data: &[u8], ptr: u32, len: u32, cap: usize) -> Result<&[u8], String> {
    if len as usize > cap {
        return Err(format!("message of {len} bytes exceeds the {cap} byte limit"));
    }
    let end = (ptr as usize).checked_add(len as usize).filter(|e| *e <= data.len());
    end.map(|e| &data[ptr as usize..e]).ok_or_else(|| format!("pointer {ptr}+{len} is outside guest memory"))
}

pub(crate) struct WasmInstance {
    store: Store<Data>,
    memory: Memory,
    alloc: TypedFunc<u32, u32>,
    free: TypedFunc<(u32, u32), ()>,
    handle: TypedFunc<(u32, u32), u64>,
    limits: Limits,
}

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

impl WasmInstance {
    /// Instantiate `module`; refuses a module whose `ws_abi` is not the API version.
    pub fn new(engine: &Engine, module: &Module, api: HostApi, limits: Limits) -> Result<WasmInstance, String> {
        let mut linker: Linker<Data> = Linker::new(engine);
        linker.func_wrap("ws", "call", host_call).map_err(err)?;
        let max_message = limits.max_message_bytes.min(limits.memory_bytes);
        let data = Data {
            api,
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory_bytes)
                .memories(1)
                .tables(1)
                .table_elements(MAX_TABLE_ELEMENTS)
                .instances(1)
                .build(),
            max_message,
            deadline_ticks: ticks(&limits),
        };
        let mut store = Store::new(engine, data);
        store.limiter(|d| &mut d.limits);
        arm(&mut store, &limits)?;
        let inst: Instance = linker.instantiate(&mut store, module).map_err(err)?;
        let abi = inst.get_typed_func::<(), u32>(&mut store, "ws_abi").map_err(err)?;
        let v = abi.call(&mut store, ()).map_err(err)?;
        if v != ws_addon_sdk::API_VERSION {
            return Err(format!("add-on speaks ABI {v}, host speaks {}", ws_addon_sdk::API_VERSION));
        }
        Ok(WasmInstance {
            memory: inst.get_memory(&mut store, "memory").ok_or("no exported memory")?,
            alloc: inst.get_typed_func(&mut store, "ws_alloc").map_err(err)?,
            free: inst.get_typed_func(&mut store, "ws_free").map_err(err)?,
            handle: inst.get_typed_func(&mut store, "ws_handle").map_err(err)?,
            store,
            limits,
        })
    }

    pub fn api_mut(&mut self) -> &mut HostApi {
        &mut self.store.data_mut().api
    }

    pub fn dispatch(&mut self, event: &Event, ctx: Ctx) -> Result<Reply, String> {
        self.store.data_mut().api.set_ctx(ctx);
        arm(&mut self.store, &self.limits)?;
        let input = serde_json::to_vec(event).map_err(err)?;
        let len = u32::try_from(input.len()).map_err(err)?;
        if input.len() > self.store.data().max_message {
            return Err("event exceeds the message limit".into());
        }
        let ptr = self.alloc.call(&mut self.store, len).map_err(err)?;
        window(self.memory.data(&self.store), ptr, len, usize::MAX)?;
        self.memory.write(&mut self.store, ptr as usize, &input).map_err(err)?;
        let packed = self.handle.call(&mut self.store, (ptr, len)).map_err(err)?;
        self.free.call(&mut self.store, (ptr, len)).map_err(err)?;
        let (rp, rl) = ((packed >> 32) as u32, packed as u32);
        let buf = window(self.memory.data(&self.store), rp, rl, self.store.data().max_message)?.to_vec();
        self.free.call(&mut self.store, (rp, rl)).map_err(err)?;
        let mut reply: Reply = serde_json::from_slice(&buf).map_err(|e| format!("bad reply: {e}"))?;
        reply.log.extend(self.store.data_mut().api.take_log());
        Ok(reply)
    }
}

fn arm(store: &mut Store<Data>, limits: &Limits) -> Result<(), String> {
    store.set_fuel(limits.fuel).map_err(err)?;
    store.set_epoch_deadline(ticks(limits));
    Ok(())
}

fn ticks(limits: &Limits) -> u64 {
    (limits.deadline.as_millis() / TICK.as_millis()).max(1) as u64
}

/// The `ws.call` import: read the request, run it, write the reply with the guest's allocator.
fn host_call(mut caller: Caller<'_, Data>, ptr: u32, len: u32) -> wasmtime::Result<u64> {
    let mem = caller.get_export("memory").and_then(|e| e.into_memory()).ok_or_else(|| wasmtime::format_err!("no memory"))?;
    let cap = caller.data().max_message;
    // A bad (ptr, len) traps the guest: it is misbehaving, not merely wrong.
    let req = window(mem.data(&caller), ptr, len, cap).map_err(|e| wasmtime::format_err!("{e}"))?.to_vec();
    let reply: HostReply = match serde_json::from_slice::<HostRequest>(&req) {
        Ok(r) => {
            let slow = r.func.starts_with("import.") || r.func.starts_with("discover.");
            let reply = caller.data_mut().api.call(&r.func, r.args).into();
            if slow {
                // The wait for the network is the host's time, not the add-on's.
                let ticks = caller.data().deadline_ticks;
                wasmtime::AsContextMut::as_context_mut(&mut caller).set_epoch_deadline(ticks);
            }
            reply
        }
        Err(e) => HostReply::Err(format!("bad request: {e}")),
    };
    let mut out = serde_json::to_vec(&reply)?;
    if out.len() > cap {
        out = serde_json::to_vec(&HostReply::Err("reply too large".into()))?;
    }
    let alloc = caller
        .get_export("ws_alloc")
        .and_then(|e| e.into_func())
        .ok_or_else(|| wasmtime::format_err!("no ws_alloc"))?
        .typed::<u32, u32>(&caller)?;
    let n = out.len() as u32;
    let p = alloc.call(&mut caller, n)?;
    window(mem.data(&caller), p, n, usize::MAX).map_err(|e| wasmtime::format_err!("ws_alloc: {e}"))?;
    mem.write(&mut caller, p as usize, &out)?;
    Ok(((p as u64) << 32) | n as u64)
}
