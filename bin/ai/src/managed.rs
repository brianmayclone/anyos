//! Automatic LibInfer process, isolated so dropping weights also releases the
//! allocator arena, KV cache and GPU mappings without losing the MCP transport.
use super::{completion_args, process, sys, Result, String, Tool, Value, TOOLS};
use core::{
    cell::RefCell,
    sync::atomic::{AtomicU32, Ordering},
};
use libmcp::Client;

pub const PATH: &str = "/System/Library/Models/qwen2.5-0.5b-instruct-q8_0.gguf";
static OWNER: AtomicU32 = AtomicU32::new(0);

fn free_mib() -> u32 {
    let mut mem = [0; 8];
    if sys::sysinfo(0, &mut mem) == u32::MAX {
        return 0;
    }
    u32::from_le_bytes(mem[4..].try_into().unwrap()) / 256
}

fn enabled() -> bool {
    libconf_schema::mcp_model("ai").read_bool("enabled") == Some(true)
}

fn watch() {
    let session = process::desktop_session();
    let mut tick = 0;
    loop {
        process::sleep(500);
        tick = (tick + 1) % 6;
        // An auxiliary thread can be absent from ConfD's process snapshot.
        // Admission and each individual completion still require explicit
        // opt-in on the service thread. An unreadable preference here is
        // not an opt-out and must not interrupt a valid long completion.
        let disabled =
            tick == 0 && libconf_schema::mcp_model("ai").read_bool("enabled") == Some(false);
        if free_mib() < 384 || process::desktop_session() != session || disabled {
            process::kill(OWNER.load(Ordering::Acquire));
            return;
        }
    }
}

pub fn worker() -> Result<()> {
    if sys::sysinfo(10, &mut []) != 1 || !enabled() || free_mib() < 1536 {
        return Err("Managed model unavailable");
    }
    OWNER.store(process::getpid(), Ordering::Release);
    let monitor = process::Thread::spawn_with_stack(watch, 128 * 1024, "model-budget")
        .map_err(|_| "Memory monitor unavailable")?;
    core::mem::forget(monitor);
    super::serve(PATH)
}

pub struct Managed(RefCell<Option<Client>>);

impl Managed {
    pub fn start() -> Self {
        let mut stat = [0; 7];
        let available = free_mib() >= 1536
            && anyos_std::fs::lstat(PATH, &mut stat) == 0
            && stat[0] == 0
            && stat[1] == 675710816
            && stat[2] & 1 == 0
            && libconf_schema::mcp_model("ai").register().is_ok()
            && enabled();
        Self(RefCell::new(if available {
            Client::spawn("/System/bin/ai", "mcp --managed").ok()
        } else {
            None
        }))
    }

    pub fn generate(&self, args: &Value) -> Result<String> {
        completion_args(args)?;
        let mut slot = self.0.borrow_mut();
        if free_mib() < 384 || !enabled() {
            slot.take();
        }
        let worker = slot
            .as_mut()
            .ok_or("Automatic model disabled or insufficient resources")?;
        let reply = match worker.call("complete_offline", args.clone()) {
            Ok(reply) => reply,
            Err(e) => {
                slot.take();
                return Err(e);
            }
        };
        if reply["isError"].as_bool() != Some(false) {
            return Err("Local inference unavailable");
        }
        reply["content"][0]["text"]
            .as_str()
            .map(String::from)
            .ok_or("Invalid model result")
    }
}

pub fn serve() -> Result<()> {
    let worker = Managed::start();
    let generate = |v: &Value| worker.generate(v);
    super::serve_tools(&[
        TOOLS[0],
        TOOLS[1],
        Tool {
            call: &generate,
            ..TOOLS[2]
        },
    ])
}
