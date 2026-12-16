//! Native assistant CLI, offline inference benchmark and stdio MCP service.
#![no_std]
#![no_main]
use alloc::{string::String, vec};
use anyos_std::{fs, json::Value, println, process, sys};
use libai::{Profile, Provider, Result, DEMO};
use libmcp::{int, no_arguments, object, string, Server, Tool};
anyos_std::entry!(main);

fn empty(v: &Value) -> Result<()> {
    if v.as_object().is_some_and(|o| o.is_empty()) {
        Ok(())
    } else {
        Err("No arguments expected")
    }
}
fn devices() -> Result<String> {
    Ok(Value::Array(
        libai::unmatched()?
            .iter()
            .map(|d| Value::String(d.description()))
            .collect(),
    )
    .to_json_string())
}
const TOOLS: &[Tool] = &[
    Tool {
        name: "system_info",
        description: "Read CPU count, memory, swap and uptime",
        schema: no_arguments,
        call: &|v| {
            empty(v)?;
            Ok(libai::system_info())
        },
    },
    Tool {
        name: "unmatched_pci",
        description: "List numeric types of PCI devices without a matching driver",
        schema: no_arguments,
        call: &|v| {
            empty(v)?;
            devices()
        },
    },
    Tool {
        name: "complete_offline",
        description: "Complete text with the local GGUF selected by the server operator",
        schema: || {
            object([
                ("type", string("object")),
                (
                    "properties",
                    object([
                        (
                            "prompt",
                            object([("type", string("string")), ("maxLength", int(4096))]),
                        ),
                        (
                            "max_tokens",
                            object([
                                ("type", string("integer")),
                                ("minimum", int(1)),
                                ("maximum", int(1024)),
                            ]),
                        ),
                    ]),
                ),
                ("required", Value::Array(vec![string("prompt")])),
                ("additionalProperties", Value::Bool(false)),
            ])
        },
        call: &|args| {
            let (prompt, limit) = completion_args(args)?;
            Profile::default().ask("", prompt, limit)
        },
    },
];

fn completion_args(args: &Value) -> Result<(&str, usize)> {
    let args = args.as_object().ok_or("Expected arguments")?;
    if args
        .keys()
        .any(|key| !matches!(key, "prompt" | "max_tokens"))
    {
        return Err("Unknown argument");
    }
    let prompt = args
        .get("prompt")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= 4096)
        .ok_or("Expected a prompt")?;
    let limit = match args.get("max_tokens") {
        None => 24,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=1024).contains(n))
            .ok_or("Invalid token limit")? as usize,
    };
    Ok((prompt, limit))
}

fn serve(path: &str) -> Result<()> {
    // Keep mapped weights, packed CPU rows and calibrated GPU resources
    // for the connection. Each call gets a fresh sequence and KV cache.
    let path = if path.is_empty() { DEMO } else { path };
    let data = libai::load_model(path)?;
    let model = core::cell::RefCell::new(libinfer::Model::from_gguf(&data)?);
    let generate = |args: &Value| {
        let (prompt, limit) = completion_args(args)?;
        let (text, _) = model.borrow_mut().respond_up_to(prompt, limit)?;
        Ok(text)
    };
    let tools = [
        TOOLS[0],
        TOOLS[1],
        Tool {
            call: &generate,
            ..TOOLS[2]
        },
    ];
    let mut server = Server::new("anyOS", &tools);
    let mut buf = [0u8; 4096];
    loop {
        let n = fs::read(0, &mut buf);
        if n == 0 || n == u32::MAX {
            return Ok(());
        }
        let mut failed = false;
        server.feed(buf.get(..n as usize).ok_or("stdin failed")?, |mut data| {
            while !data.is_empty() {
                let n = fs::write(1, data) as usize;
                if n == 0 || n > data.len() {
                    failed = true;
                    break;
                }
                data = &data[n..];
            }
        });
        if failed {
            return Err("stdout failed");
        }
    }
}

fn infer(args: &str, benchmark: bool) -> Result<()> {
    let (option, tail) = args.split_once(' ').unwrap_or((args, ""));
    let gpu = option == "--gpu";
    let cpu_only = option == "--cpu";
    let args = if gpu || cpu_only {
        tail.trim_start()
    } else {
        args
    };
    let mut it = args.splitn(3, ' ');
    let model = match it.next().unwrap_or("") {
        "" | "demo" => DEMO,
        p => p,
    };
    let n = it
        .next()
        .unwrap_or("24")
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=1024).contains(n))
        .ok_or("Use 1..1024 tokens")?;
    let prompt = it.next().unwrap_or("Once upon a time");
    let started = sys::uptime_ms();
    let data = libai::load_model(model)?;
    let mut engine = libinfer::Model::from_gguf(&data)?;
    if gpu {
        engine.benchmark_gpu();
    } else if cpu_only {
        engine.disable_gpu();
    }
    let start = sys::uptime_ms();
    println!(
        "ai: backend={} gpu_caps={} bytes={} load_ms={}",
        engine.backend(),
        libsyscall::gpu_compute_caps(),
        data.len(),
        start.wrapping_sub(started)
    );
    let first_start = sys::uptime_ms();
    let (first, count) = if benchmark {
        engine.generate(prompt, n)?
    } else {
        engine.respond_up_to(prompt, n)?
    };
    let cold = sys::uptime_ms().wrapping_sub(first_start);
    println!("ai: selected={}", engine.backend());
    let (used, eligible) = engine.projection_counts();
    if !benchmark {
        println!("ai: gpu_projections={} eligible={}", used, eligible);
        println!("ai: output={}", first);
        println!("ai: generated={} cold_ms={} incl. prompt", count, cold);
    }
    if gpu && (eligible == 0 || used != eligible) {
        return Err("GPU benchmark requires a supported device and verified large projections");
    }
    if let Some((cpu, gpu)) = engine.projection_ticks() {
        println!("ai: projection TSC cpu={} gpu={}", cpu, gpu);
    }
    if !benchmark {
        return Ok(());
    }
    // Same 5 warmups and 31 timed completions as tests/llama_cpu.c.
    for _ in 1..5 {
        let (text, tokens) = engine.generate(prompt, n)?;
        if text != first || tokens != count {
            return Err("Warmup mismatch");
        }
    }
    let mut runs = 0usize;
    let warm = sys::uptime_ms();
    let elapsed = loop {
        let (text, tokens) = engine.generate(prompt, n)?;
        if text != first || tokens != count {
            return Err("Greedy completion changed across runs");
        }
        runs += 1;
        let dt = sys::uptime_ms().wrapping_sub(warm);
        if runs == 31 {
            break dt;
        }
    };
    let (used, eligible) = engine.projection_counts();
    println!("ai: gpu_projections={} eligible={}", used, eligible);
    if gpu && used != eligible {
        return Err("GPU fallback during benchmark");
    }
    println!("ai: output={}", first);
    println!(
        "ai: generated={} cold_ms={} runs={} warm_ms={} tokens/s={} incl. prompt",
        count,
        cold,
        runs,
        elapsed,
        runs * count * 1000 / (elapsed as usize).max(1)
    );
    Ok(())
}

fn run(args: &str) -> Result<()> {
    let (action, rest) = args.trim().split_once(' ').unwrap_or((args.trim(), ""));
    let rest = rest.trim();
    match action {
        "mcp" => return serve(rest),
        "tools" => println!("{}", Server::new("anyOS", TOOLS).list().to_json_string()),
        "devices" => println!("{}", devices()?),
        "draft-native" => {
            let (path, id) = rest.split_once(' ').ok_or("Usage: ai draft-native /model.gguf VVVV:DDDD")?;
            let model = Profile::new(Provider::Native, path, 0, false)?;
            let devices = libai::unmatched()?;
            let device = devices.iter().find(|d| d.id().eq_ignore_ascii_case(id))
                .ok_or("No such unmatched device")?;
            let saved = model.draft("", *device)?;
            println!("ai: unverified text draft saved to {}", saved);
        }
        "check" => {
            let p = Provider::parse(rest)?;
            let status = libai::check(p)?;
            println!(
                "ai: {} authenticated TLS, HTTP {} without key",
                p.name(),
                status
            );
        }
        "status" => {
            println!("{}", libai::system_info());
            println!("{}", Profile::load().unwrap_or_default().encode());
            println!("gpu_compute_caps={}", libsyscall::gpu_compute_caps());
        }
        "setup" => {
            let (kind, model) = rest
                .split_once(' ')
                .ok_or("Usage: ai setup <provider> <model>")?;
            let (kind, port) = kind.split_once(':').unwrap_or((kind, "11434"));
            let provider = Provider::parse(kind)?;
            let profile = Profile::new(
                provider,
                model,
                port.parse().map_err(|_| "Invalid port")?,
                true,
            )?;
            profile.save()?;
            println!("ai: saved {}", profile.encode());
            if profile.suggestions && libai::unmatched()?.iter().any(|d| !d.has_draft()) {
                process::launch_app("/Applications/Assistant.app", "Assistant --devices");
            }
        }
        "ask" => {
            let p = Profile::load().unwrap_or_default();
            let reply = p.ask(&p.provider.session_key(), rest, 1024)?;
            println!("{}", reply);
        }
        "bench" => return infer(rest, true),
        "infer" => return infer(rest, false),
        "selftest" => return selftest(),
        "" | "ui" => {
            if matches!(
                process::launch_app("/Applications/Assistant.app", ""),
                0 | u32::MAX
            ) {
                return Err("Cannot start Assistant");
            }
        }
        _ => {
            println!("ai [ui|ask TEXT|mcp [PATH]|tools|devices|status|selftest]");
            println!("ai infer|bench [--cpu|--gpu] [demo|PATH [N [PROMPT]]]");
            println!("ai draft-native /model.gguf VVVV:DDDD");
            println!("ai setup native|local[:PORT]|openai|claude MODEL");
            println!("ai check openai|claude");
        }
    }
    Ok(())
}

fn selftest() -> Result<()> {
    let args = || object([("prompt", string("Once upon a time"))]);
    let result = (TOOLS[2].call)(&args())?;
    if result != ", there was a little girl named Lily. She loved to play outside in the p" {
        return Err("Offline reference mismatch");
    }
    if Profile::decode(&Profile::default().encode())?.model != DEMO {
        return Err("Profile roundtrip failed");
    }
    println!("ai: {} devices={}", libai::system_info(), devices()?);
    let mut client = libmcp::Client::spawn("/System/bin/ai", "mcp")?;
    let list = client.list()?;
    if list["tools"].as_array().map(|t| t.len()) != Some(TOOLS.len()) {
        return Err("MCP tools/list failed");
    }
    for _ in 0..2 {
        let data = client.call("complete_offline", args())?;
        if data["content"][0]["text"].as_str() != Some(result.as_str()) {
            return Err("MCP inference mismatch");
        }
    }
    println!("ai: PASS native GGUF 24-token reference, profile, MCP stdio");
    Ok(())
}

fn main() -> u32 {
    let mut buf = [0; 2048];
    let args = process::args(&mut buf);
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            if !args.starts_with("mcp") {
                println!("ai: {}", e)
            }
            1
        }
    }
}
