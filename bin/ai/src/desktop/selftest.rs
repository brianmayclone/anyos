//! Exercise real windows through the central MCP transport in a private desktop.
use super::*;
use libconf_schema::bundles::{catalog, Bundle};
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
    let pid = process::launch_app_quiet(APP);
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
    let calc = catalog()
        .find(|b| b.tool == "calc_display")
        .ok_or("Missing Calculator view")?;
    verify_view(&mut client, &calc, pid, "Label", Some(window))?;
    println!("ai: PASS desktop MCP Calculator 7 + 5 = 12");
    Ok(())
}

// Compare app-specific projections with a separate paged accessibility query.
// Neither titles, values nor contents of arbitrary controls are logged.
fn verify_view(
    client: &mut Client,
    b: &Bundle,
    pid: u32,
    role: &str,
    expected: Option<u32>,
) -> Result<()> {
    let start = sys::uptime_ms();
    loop {
        if !bundles::belongs(pid, b) {
            return Err("Application identity changed");
        }
        let view = call(client, b.tool, Value::new_object())?;
        if view["application"].as_str() != Some(b.id) || view["view"].as_str() != Some(b.tool) {
            return Err("Incorrect app identity");
        }
        for win in view["windows"].as_array().ok_or("No window list")? {
            if id(win, "pid", false)? != pid {
                continue;
            }
            keys(win, &["pid", "window", "controls"])?;
            let window = id(win, "window", false)?;
            if expected.is_some_and(|w| w != window) {
                continue;
            }
            let controls = win["controls"].as_array().ok_or("No controls")?;
            if !controls.iter().any(|c| c["role"].as_str() == Some(role)) {
                continue;
            }
            if view["running"].as_bool() != Some(true)
                || !view["processes"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|r| r["pid"].as_u64() == Some(pid as u64)))
            {
                return Err("Missing app process");
            }
            if b.tool == "calc_display"
                && !controls.iter().any(|c| {
                    c["role"].as_str() == Some("Label") && c["number"].as_str() == Some("12")
                })
            {
                return Err("Calculator view did not reflect the computation");
            }
            compare_controls(client, b, pid, window, controls)?;
            println!(
                "ai: PASS live view {} {} controls={}",
                b.tool,
                role,
                controls.len()
            );
            process::sleep(400); // Let the host snapshot the verified window.
            return Ok(());
        }
        if sys::uptime_ms().wrapping_sub(start) >= 5000 {
            return Err("Expected visible role missing");
        }
        process::sleep(100);
    }
}

fn compare_controls(
    client: &mut Client,
    b: &Bundle,
    pid: u32,
    window: u32,
    controls: &[Value],
) -> Result<()> {
    let mut pending = Vec::new();
    for c in controls {
        keys(c, &["control", "role", "enabled", "state", "number"])?;
        let key = id(c, "control", false)?;
        let role = c["role"].as_str().ok_or("Missing role")?;
        if pending.contains(&key)
            || !b.roles.split(',').any(|r| r == role)
            || c["enabled"].as_bool().is_none()
            || (!c["number"].is_null() && (b.tool != "calc_display" || role != "Label"))
            || (!c["state"].is_null() && c["state"].as_i64().is_none())
        {
            return Err("Invalid projected control");
        }
        pending.push(key);
    }
    let mut after = 0;
    for _ in 0..32 {
        let mut args = object([("pid", int(pid as i64)), ("window", int(window as i64))]);
        if after != 0 {
            args.set("after", int(after as i64));
        }
        let tree = call(client, "ui_inspect", args)?;
        if id(&tree, "window", false)? != window {
            return Err("Wrong semantic window");
        }
        for node in tree["controls"]
            .as_array()
            .ok_or("Missing semantic controls")?
        {
            let key = id(node, "id", false)?;
            let Some(i) = pending.iter().position(|k| *k == key) else {
                continue;
            };
            let c = &controls[i];
            if node["protected"].as_bool() == Some(true)
                || c["role"].as_str() != node["role"].as_str()
                || c["enabled"].as_bool() != node["enabled"].as_bool()
                || (!c["state"].is_null() && c["state"].as_i64() != node["state"].as_i64())
                || (!c["number"].is_null() && c["number"].as_str() != node["name"].as_str())
            {
                return Err("Control differs from semantic tree");
            }
            pending[i] = 0;
        }
        if pending.iter().all(|key| *key == 0) {
            return Ok(());
        }
        let next = id(&tree, "next_after", true)?;
        if next <= after {
            break;
        }
        after = next;
    }
    Err("Projected control not visible in semantic tree")
}

/// Explicit CLI regression only. Never accept caller-selected apps or targets.
pub fn live_views() -> Result<()> {
    run()?;
    let mut client = Client::spawn("/System/bin/ai", "mcp --desktop")?;
    for (tool, role) in [
        ("notepad_documents", "TextEditor"),
        ("paint_tools", "Canvas"),
        ("clock_time", "Canvas"),
        ("calendar_date", "Button"),
        ("mousetest_devices", "Canvas"),
        ("minesweeper_board", "Button"),
    ] {
        println!("ai: testing {}", tool);
        let b = catalog()
            .find(|b| b.tool == tool)
            .filter(bundles::installed)
            .ok_or("Missing application")?;
        let existing = processes()?;
        if existing
            .chunks_exact(ROW)
            .any(|r| bundles::belongs(u32::from_le_bytes(r[..4].try_into().unwrap()), &b))
        {
            return Err("Use a fresh session without existing app instances");
        }
        let pid = process::launch_app_quiet(b.path);
        if pid == 0
            || pid >= 0x8000_0000
            || existing
                .chunks_exact(ROW)
                .any(|r| r[..4] == pid.to_le_bytes())
            || !bundles::belongs(pid, &b)
        {
            return Err("Fresh application launch not verified");
        }
        let _child = Child(pid);
        verify_view(&mut client, &b, pid, role, None)?;
    }
    println!("ai: PASS live application views");
    Ok(())
}
