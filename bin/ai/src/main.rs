//! Native assistant CLI, offline inference benchmark and stdio MCP service.
#![no_std]
#![no_main]
use alloc::{string::String, vec};
use anyos_std::{json::Value, println, process, sys};
use libai::{Profile, Provider, Result, DEMO};
use libmcp::{int, no_arguments, object, string, Server, Tool};
anyos_std::entry!(main);

mod desktop;
mod managed;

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

fn serve(args: &str) -> Result<()> {
    if args.is_empty() {
        return managed::serve();
    }
    if let Some(name) = args.strip_prefix("--bundle ") {
        return desktop::bundles::serve(name);
    }
    if args == "--managed" {
        return managed::worker();
    }
    if matches!(args, "--desktop" | "--tasks") {
        return desktop::serve(args == "--tasks");
    }
    // Keep mapped weights, packed CPU rows and calibrated GPU resources
    // for the connection. Each call gets a fresh sequence and KV cache.
    let (option, tail) = args.split_once(' ').unwrap_or((args, ""));
    let path = match option {
        "--gpu" | "--cpu" if tail.trim().is_empty() => return Err("Specify a GGUF path"),
        "--gpu" | "--cpu" => tail.trim(),
        _ => args,
    };
    let data = libai::load_model(path)?;
    let mut engine = libinfer::Model::from_gguf(&data)?;
    let gpu = option == "--gpu";
    if gpu {
        engine.benchmark_gpu();
    } else if option == "--cpu" {
        engine.disable_gpu();
    }
    let model = core::cell::RefCell::new(engine);
    let generate = |args: &Value| {
        let (prompt, limit) = completion_args(args)?;
        let mut engine = model.borrow_mut();
        let (used, eligible) = engine.projection_counts();
        let (text, _) = engine.respond_up_to(prompt, limit)?;
        if gpu {
            let (after_used, after_eligible) = engine.projection_counts();
            if after_eligible == eligible || after_used - used != after_eligible - eligible {
                return Err(
                    "GPU request requires verified GPU execution of all eligible projections",
                );
            }
        }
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
    serve_tools(&tools)
}

fn serve_tools(tools: &[Tool]) -> Result<()> {
    libmcp::serve_stdio(Server::new("anyOS", tools))
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Infer,
    Bench,
    BenchChat,
}

fn infer(args: &str, mode: Mode) -> Result<()> {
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
    let (first, count) = if mode == Mode::Bench {
        engine.generate(prompt, n)?
    } else {
        engine.respond_up_to(prompt, n)?
    };
    let cold = sys::uptime_ms().wrapping_sub(first_start);
    println!("ai: selected={}", engine.backend());
    let (used, eligible) = engine.projection_counts();
    if mode == Mode::Infer {
        println!("ai: gpu_projections={} eligible={}", used, eligible);
        let (batch, single) = engine.gpu_calls();
        println!("ai: gpu_batches={} gpu_gemv={}", batch, single);
        println!("ai: output={}", first);
        println!("ai: generated={} cold_ms={} incl. prompt", count, cold);
    }
    if gpu && (eligible == 0 || used != eligible) {
        return Err("GPU benchmark requires a supported device and verified large projections");
    }
    if let Some((cpu, gpu)) = engine.projection_ticks() {
        println!("ai: projection TSC cpu={} gpu={}", cpu, gpu);
    }
    if mode == Mode::Infer {
        return Ok(());
    }
    if mode == Mode::BenchChat {
        return bench_chat(&mut engine, prompt, n, first, count, cold, gpu);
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

// Measure warm requests with a freshly populated KV cache on every call.
// Reuse model weights, verified uploads and the device only. Exclude logging
// and response comparisons from elapsed time.
fn bench_chat(
    engine: &mut libinfer::Model<'_>,
    prompt: &str,
    limit: usize,
    first: String,
    count: usize,
    cold: u32,
    gpu: bool,
) -> Result<()> {
    const RUNS: usize = 3;
    let (cold_gpu, cold_eligible) = engine.projection_counts();
    let (cold_batch, cold_single) = engine.gpu_calls();
    println!(
        "ai: cold_gpu_projections={} eligible={} gpu_batches={} gpu_gemv={}",
        cold_gpu, cold_eligible, cold_batch, cold_single
    );
    let mut warm = 0u64;
    for run in 1..=RUNS {
        let (used, eligible) = engine.projection_counts();
        let (batches, single) = engine.gpu_calls();
        let start = sys::uptime_ms();
        let (text, tokens) = engine.respond_up_to(prompt, limit)?;
        let elapsed = sys::uptime_ms().wrapping_sub(start);
        warm += elapsed as u64;
        if text != first || tokens != count {
            return Err("Chat completion changed across runs");
        }
        let (after_used, after_eligible) = engine.projection_counts();
        let (after_batch, after_single) = engine.gpu_calls();
        let used = after_used - used;
        let eligible = after_eligible - eligible;
        if eligible != cold_eligible || (gpu && used != eligible) {
            return Err("Chat projection count changed or GPU fallback occurred");
        }
        println!(
            "ai: warm_run={} elapsed_ms={} gpu_projections={} eligible={} gpu_batches={} gpu_gemv={}",
            run, elapsed, used, eligible, after_batch - batches, after_single - single
        );
    }
    let (used, eligible) = engine.projection_counts();
    let (batch, single) = engine.gpu_calls();
    println!("ai: gpu_projections={} eligible={}", used, eligible);
    println!("ai: gpu_batches={} gpu_gemv={}", batch, single);
    println!("ai: output={}", first);
    println!(
        "ai: generated={} cold_ms={} runs={} warm_ms={} tokens/s={} incl. prompt",
        count,
        cold,
        RUNS,
        warm,
        RUNS as u64 * count as u64 * 1000 / warm.max(1)
    );
    Ok(())
}

fn run(args: &str) -> Result<()> {
    let (action, rest) = args.trim().split_once(' ').unwrap_or((args.trim(), ""));
    let rest = rest.trim();
    match action {
        "mcp" => return serve(rest),
        "selftest" if rest=="--bundles"=>return desktop::bundles::selftest(),
        "selftest" if matches!(rest, "--registry" | "--registry-low") => {
            let mut peer = libmcp::Client::spawn("/System/bin/ai", "mcp --desktop")?;
            let catalog = peer.list()?;
            for tool in ["contacts_search", "contacts_get"] {
                if !catalog["tools"]
                    .as_array()
                    .is_some_and(|tools| tools.iter().any(|t| t["name"].as_str() == Some(tool)))
                {
                    return Err("Missing contact registration");
                }
            }
            println!("ai: PASS registry discovery");
            let reply = peer.call(
                "contacts_search",
                object([("query", string("mcp-probe-8f5a193c"))]),
            )?;
            if reply["isError"].as_bool() != Some(false) {
                return Err("Contact lookup failed");
            }
            let bad = peer.call("contacts_get", object([("uid", int(0))]))?;
            if bad["isError"].as_bool() != Some(true) {
                return Err("Unexpected Contacts result");
            }
            println!("ai: PASS registry dispatch");
            if anyos_std::fs::stat(managed::PATH, &mut [0; 7]) == 0 {
                let answer = peer.call(
                    "complete_offline",
                    object([("prompt", string("What is 1+1?")), ("max_tokens", int(4))]),
                )?;
                let low = rest == "--registry-low";
                if answer["isError"].as_bool() != Some(low) {
                    return Err("Unexpected model availability");
                }
                if low {
                    println!("ai: PASS low-memory MCP without model");
                } else {
                    println!("ai: PASS managed LibInfer request");
                }
            }
        }
        "tools" if rest == "--desktop" => println!("{}", desktop::list()),
        "tools" => println!("{}", Server::new("anyOS", TOOLS).list().to_json_string()),
        "devices" => println!("{}", devices()?),
        "draft-native" => {
            let (path, id) = rest
                .split_once(' ')
                .ok_or("Usage: ai draft-native /model.gguf VVVV:DDDD")?;
            let model = Profile::new(Provider::Native, path, 0, false)?;
            let devices = libai::unmatched()?;
            let device = devices
                .iter()
                .find(|d| d.id().eq_ignore_ascii_case(id))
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
        "bench" => return infer(rest, Mode::Bench),
        "bench-chat" => return infer(rest, Mode::BenchChat),
        "infer" => return infer(rest, Mode::Infer),
        "selftest" if rest == "--desktop" => return desktop::test(),
        "selftest" if rest == "--live-views" => return desktop::live_views(),
        "selftest" if rest.is_empty() => return selftest(),
        "selftest" => {
            let path = rest
                .strip_prefix("--gpu ")
                .ok_or("Usage: ai selftest [--gpu /model.gguf]")?;
            return test_gpu_server(path.trim());
        }
        "" | "ui" => {
            if matches!(
                process::launch_app("/Applications/Assistant.app", ""),
                0 | u32::MAX
            ) {
                return Err("Cannot start Assistant");
            }
        }
        _ => {
            println!("ai [ui|ask TEXT|tools|devices|status|selftest [--gpu PATH]]");
            println!("ai mcp [--cpu|--gpu] [PATH]");
            println!("ai mcp --desktop | ai tools --desktop | ai selftest --desktop | --bundles | --live-views");
            println!("ai infer|bench|bench-chat [--cpu|--gpu] [demo|PATH [N [PROMPT]]]");
            println!("ai draft-native /model.gguf VVVV:DDDD");
            println!("ai setup native|local[:PORT]|openai|claude MODEL");
            println!("ai check openai|claude");
        }
    }
    Ok(())
}

/// Exercise one resident model across two independent MCP requests. The
/// server checks the per-request GPU counters before returning any result.
fn test_gpu_server(path: &str) -> Result<()> {
    if !path.starts_with('/') || !path.ends_with(".gguf") {
        return Err("Use an absolute GGUF path");
    }
    let mut client = libmcp::Client::spawn("/System/bin/ai", &alloc::format!("mcp --gpu {path}"))?;
    let mut first = String::new();
    for run in 1..=2 {
        let start = sys::uptime_ms();
        let data = client.call(
            "complete_offline",
            object([
                (
                    "prompt",
                    string("what is the capital of france answer with one word"),
                ),
                ("max_tokens", int(8)),
            ]),
        )?;
        let elapsed = sys::uptime_ms().wrapping_sub(start);
        if data["isError"].as_bool() == Some(true) {
            return Err("MCP GPU request failed");
        }
        let text = data["content"][0]["text"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("No completion from MCP server")?;
        if run == 1 {
            first.push_str(text);
        } else if first != text {
            return Err("MCP completion changed after warmup");
        }
        println!(
            "ai: MCP GPU run={} elapsed_ms={} output={}",
            run, elapsed, text
        );
    }
    println!("ai: PASS resident MCP GPU");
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
    let mut client = libmcp::Client::spawn("/System/bin/ai", &alloc::format!("mcp {DEMO}"))?;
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
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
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
