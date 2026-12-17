//! Exercise the real child process and JSON-RPC transport. Only the CLI
//! self-test can start and tear down this private Calculator instance.
use super::*;
use libmcp::Client;

const APP: &str = "/Applications/Calculator.app";

struct Child(u32);

impl Drop for Child {
    fn drop(&mut self) {
        if process::try_waitpid(self.0) == process::STILL_RUNNING && process::kill(self.0) == 0 {
            process::waitpid(self.0);
        }
    }
}

fn call(client: &mut Client, tool: &str, args: Value) -> Result<Value> {
    let v = client.call(tool, args)?;
    if v["isError"].as_bool() != Some(false) {
        println!(
            "ai: {} failed ({})",
            tool,
            v["content"][0]["text"]
                .as_str()
                .unwrap_or("missing response")
        );
        return Err("Desktop MCP request failed");
    }
    v["content"][0]["text"]
        .as_str()
        .and_then(libmcp::parse)
        .ok_or("Malformed desktop response")
}

fn label(tree: &Value, name: &str) -> bool {
    tree["controls"].as_array().is_some_and(|nodes| {
        nodes
            .iter()
            .any(|c| c["role"].as_str() == Some("Label") && c["name"].as_str() == Some(name))
    })
}

pub fn run() -> Result<()> {
    let mut client = Client::spawn("/System/bin/ai", "mcp --desktop")?;
    let list = client.list()?;
    for name in ["ui_windows", "ui_inspect", "ui_invoke"] {
        if !list["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|t| t["name"].as_str() == Some(name)))
        {
            return Err("Missing MCP desktop tool");
        }
    }

    // Sessionhost resolves the bundle and enforces the normal permission UI.
    let existing = processes()?;
    let pid = process::launch_app(APP, "");
    if pid == 0 || pid >= 0x8000_0000 {
        return Err("Calculator failed to start");
    }
    // Never use a pre-existing window for the test or tear down an unrelated
    // process if a launch reply is stale or unexpected.
    let uid = process::getuid();
    if existing
        .chunks_exact(ROW)
        .any(|row| row[..4] == pid.to_le_bytes())
        || !processes()?.chunks_exact(ROW).any(|row| {
            row[..4] == pid.to_le_bytes()
                && eligible(row, uid)
                && row[8..].starts_with(b"Calculator\0")
        })
    {
        return Err("Could not verify a fresh Calculator process");
    }
    let _child = Child(pid);
    let start = sys::uptime_ms();
    let window = loop {
        let v = call(
            &mut client,
            "ui_windows",
            object([("pid", int(pid as i64))]),
        )?;
        if let Some(window) = v["windows"].as_array().and_then(|windows| {
            windows.iter().find(|w| {
                w["title"].as_str() == Some("Calculator") && w["pid"].as_u64() == Some(pid as u64)
            })
        }) {
            break id(window, "window", false)?;
        }
        if sys::uptime_ms().wrapping_sub(start) >= 5000 {
            return Err("Calculator window missing");
        }
        process::sleep(50);
    };
    // Global discovery must include the same live target even if other apps
    // have stopped processing their UI queues. Do not log other window titles.
    let start = sys::uptime_ms();
    let all = call(&mut client, "ui_windows", Value::new_object())?;
    let elapsed = sys::uptime_ms().wrapping_sub(start);
    let found = all["windows"].as_array().is_some_and(|windows| {
        windows.iter().any(|w| {
            w["pid"].as_u64() == Some(pid as u64)
                && w["window"].as_u64() == Some(window as u64)
                && w["title"].as_str() == Some("Calculator")
        })
    });
    println!(
        "ai: desktop MCP discovery {} ms unavailable={} found={}",
        elapsed,
        all["unavailable"]
            .as_u64()
            .ok_or("Missing unavailable count")?,
        found
    );
    if !found {
        return Err("Calculator missing from global window list");
    }
    let inspect = |client: &mut Client| {
        call(
            client,
            "ui_inspect",
            object([("pid", int(pid as i64)), ("window", int(window as i64))]),
        )
    };
    let before = inspect(&mut client)?;
    let controls = before["controls"].as_array().ok_or("Missing controls")?;
    let button = |name: &str| -> Result<Value> {
        let node = controls
            .iter()
            .find(|c| c["role"].as_str() == Some("Button") && c["name"].as_str() == Some(name))
            .ok_or("Calculator key missing")?;
        Ok(object([
            ("pid", int(pid as i64)),
            ("window", int(window as i64)),
            ("id", node["id"].clone()),
            ("role", string("Button")),
            ("name", string(name)),
            ("action", string("click")),
        ]))
    };
    let mut stale = button("7")?;
    stale.set("window", int(u32::MAX as i64));
    let mut changed = button("7")?;
    changed.set("name", string("5"));
    for (args, reason) in [
        (stale, "Unknown or stale window"),
        (changed, "Control missing or changed"),
    ] {
        let rejected = client.call("ui_invoke", args)?;
        if rejected["isError"].as_bool() != Some(true)
            || rejected["content"][0]["text"].as_str() != Some(reason)
        {
            return Err("Unexpected stale invocation");
        }
    }
    if !label(&inspect(&mut client)?, "0") {
        return Err("Stale target changed Calculator");
    }
    println!("ai: PASS desktop MCP rejected stale targets");
    for name in ["7", "+", "5", "="] {
        let ack = call(&mut client, "ui_invoke", button(name)?)?;
        if ack["applied"].as_bool() != Some(true) || ack["window_open"].as_bool() != Some(true) {
            return Err("Missing button acknowledgement");
        }
    }
    if !label(&inspect(&mut client)?, "12") {
        return Err("Incorrect Calculator result");
    }
    println!("ai: PASS desktop MCP Calculator 7 + 5 = 12");
    Ok(())
}
