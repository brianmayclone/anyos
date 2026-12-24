//! Built-in, read-only adapters. A fresh process serves one catalog entry.
//! Neither a path, executable, PID nor a semantic selector comes from the caller.
use super::*;
use anyos_std::fs;
use libconf_schema::bundles::{catalog, Bundle};

pub(super) fn installed(b: &Bundle) -> bool {
    let path = format!("{}/Info.conf", b.path);
    let mut stat = [0; 7];
    if fs::lstat(b.path, &mut stat) != 0
        || stat[2] & 1 != 0
        || fs::lstat(&path, &mut stat) != 0
        || stat[0] != 0
        || stat[2] & 1 != 0
        || !(1..=4096).contains(&stat[1])
    {
        return false;
    }
    let fd = fs::open(&path, 0);
    if fd == u32::MAX {
        return false;
    }
    let mut buf = [0; 4096];
    let len = fs::read(fd, &mut buf);
    fs::close(fd);
    if len != stat[1] {
        return false;
    }
    let Ok(data) = core::str::from_utf8(&buf[..len as usize]) else {
        return false;
    };
    data.lines()
        .filter_map(|s| s.strip_prefix("id="))
        .eq([b.id])
}

pub(crate) fn serve(name: &str) -> Result<()> {
    if sys::sysinfo(10, &mut []) != 1 {
        return Err("Requires the system MCP parent");
    }
    let token = active_session()?;
    let b = catalog()
        .find(|b| b.tool == name)
        .filter(installed)
        .ok_or("Unknown built-in view")?;
    let read = |args: &Value| {
        super::super::empty(args)?;
        if active_session()? != token || sys::sysinfo(10, &mut []) != 1 {
            return Err("View session ended");
        }
        snapshot(token, &b)
    };
    let tools = [Tool {
        name: b.tool,
        description: b.description,
        schema: libmcp::no_arguments,
        call: &read,
    }];
    libmcp::serve_stdio(libmcp::Server::new("anyOS application view", &tools))
}

pub(super) fn belongs(pid: u32, b: &Bundle) -> bool {
    let mut identity = [0; 72];
    identity[..4].copy_from_slice(&pid.to_le_bytes());
    sys::sysinfo(9, &mut identity) == 0
        && u16::from_le_bytes([identity[64], identity[65]]) == process::getuid()
        && identity[..64].split(|x| *x == 0).next() == Some(b.id.as_bytes())
}

fn snapshot(token: u32, b: &Bundle) -> Result<String> {
    let mut result = object([("application", string(b.id)), ("view", string(b.tool))]);
    let mut resources = Vec::new();
    let mut views = Vec::new();
    let mut partial = false;
    let start = sys::uptime_ms();
    for row in processes()?.chunks_exact(ROW) {
        let pid = u32::from_le_bytes(row[..4].try_into().unwrap());
        if row[7] != 0 || !eligible(row, process::getuid()) || !belongs(pid, b) {
            continue;
        }
        if resources.len() == 8 || sys::uptime_ms().wrapping_sub(start) > 4000 {
            partial = true;
            break;
        }
        let u32at = |i: usize| int(u32::from_le_bytes(row[i..i + 4].try_into().unwrap()) as i64);
        let u64at = |i: usize| {
            int(u64::from_le_bytes(row[i..i + 8].try_into().unwrap()).min(i64::MAX as u64) as i64)
        };
        resources.push(object([
            ("pid", int(pid as i64)),
            ("memory_pages", u32at(32)),
            ("cpu_ticks", u32at(36)),
            ("read_bytes", u64at(40)),
            ("written_bytes", u64at(48)),
            ("sent_bytes", u64at(64)),
            ("received_bytes", u64at(72)),
        ]));
        let Ok(pipe) = target(pid) else {
            partial = true;
            continue;
        };
        let Ok(list) = exchange(token, pid, pipe, "windows", 800) else {
            partial = true;
            continue;
        };
        for win in list.as_array().ok_or("Invalid window response")? {
            if views.len() == 16 || sys::uptime_ms().wrapping_sub(start) > 4000 {
                partial = true;
                break;
            }
            let window = id(win, "window", false)?;
            let mut view = object([("pid", int(pid as i64)), ("window", int(window as i64))]);
            let mut controls = Vec::new();
            let mut after = 0;
            loop {
                if controls.len() >= 32 || sys::uptime_ms().wrapping_sub(start) > 4000 {
                    partial = true;
                    break;
                }
                let Ok(tree) = exchange(
                    token,
                    pid,
                    pipe,
                    &format!("inspect\t{window}\t{after}"),
                    800,
                ) else {
                    partial = true;
                    break;
                };
                if tree["window"].as_u64() != Some(window as u64) || !belongs(pid, b) {
                    return Err("Application changed");
                }
                for c in tree["controls"].as_array().ok_or("Invalid controls")? {
                    if controls.len() >= 32 {
                        partial = true;
                        break;
                    }
                    let role = c["role"].as_str().unwrap_or("");
                    if c["protected"].as_bool() == Some(true)
                        || !b.roles.split(',').any(|r| r == role)
                        || matches!(role, "TextField" | "Password" | "Terminal")
                    {
                        continue;
                    }
                    // Return only structural metadata. Never forward a window
                    // title, input buffer, text selection or authentication data.
                    let mut entry = object([
                        ("control", int(id(c, "id", false)? as i64)),
                        ("role", string(role)),
                        ("enabled", Value::Bool(c["enabled"].as_bool() == Some(true))),
                    ]);
                    if matches!(
                        role,
                        "Checkbox"
                            | "RadioButton"
                            | "Toggle"
                            | "Slider"
                            | "SegmentedControl"
                            | "ProgressBar"
                            | "TabBar"
                            | "ComboBox"
                    ) {
                        if let Some(state) = c["state"].as_i64() {
                            entry.set("state", int(state));
                        }
                    }
                    if b.tool == "calc_display" && role == "Label" {
                        let value = c["name"].as_str().unwrap_or("");
                        if value.len() <= 80
                            && value.bytes().any(|c| c.is_ascii_digit())
                            && value.bytes().all(|c| b"0123456789.,eE +-".contains(&c))
                        {
                            entry.set("number", string(value));
                        }
                    }
                    if role == "Button" && matches!(b.tool, "runner_task" | "crashdialog_report") {
                        match c["name"].as_str().unwrap_or("") {
                            "Einrichten" => {
                                view.set("awaiting_confirmation", Value::Bool(true));
                            }
                            "Abbrechen" => {
                                view.set("cancel_available", Value::Bool(true));
                            }
                            "Hide Details" => {
                                view.set("details_visible", Value::Bool(true));
                            }
                            "Show Details" => {
                                view.set("details_visible", Value::Bool(false));
                            }
                            _ => {}
                        }
                    }
                    controls.push(entry);
                }
                let Some(next) = tree["next_after"].as_u64() else {
                    break;
                };
                if next <= after || next > u32::MAX as u64 {
                    return Err("Invalid control page");
                }
                after = next;
            }
            view.set("controls", Value::Array(controls));
            views.push(view);
        }
    }
    result.set("running", Value::Bool(!resources.is_empty()));
    result.set("processes", Value::Array(resources));
    result.set("windows", Value::Array(views));
    result.set("partial", Value::Bool(partial));
    match b.tool {
        "clock_time" | "calendar_date" => {
            let mut t = [0; 8];
            if anyos_std::timezone::local_time(&mut t) != u32::MAX {
                result.set(
                    "date",
                    string(&format!(
                        "{:04}-{:02}-{:02}",
                        u16::from_le_bytes([t[0], t[1]]),
                        t[2],
                        t[3]
                    )),
                );
                if b.tool == "clock_time" {
                    result.set(
                        "time",
                        string(&format!("{:02}:{:02}:{:02}", t[4], t[5], t[6])),
                    );
                }
            }
        }
        "anybout_system" | "taskmanager_activity" | "diagnostics_checks" => {
            let mut mem = [0; 8];
            if sys::sysinfo(0, &mut mem) != u32::MAX {
                result.set(
                    "free_pages",
                    int(u32::from_le_bytes(mem[4..].try_into().unwrap()) as i64),
                );
            }
            result.set("uptime_ms", int(sys::uptime_ms() as i64));
            result.set("cpus", int(sys::sysinfo(2, &mut []) as i64));
        }
        "diskutil_volumes" | "diskusage_usage" => {
            let mut disks = [0; 8192];
            let count = sys::disk_list(&mut disks);
            if count != u32::MAX {
                result.set("devices", int(count as i64));
            }
        }
        _ => {}
    }
    if active_session()? != token {
        return Err("Desktop session changed");
    }
    let raw = result.to_json_string();
    if raw.len() > 24000 {
        return Err("Too many visible controls");
    }
    Ok(raw)
}

/// Test every installed view without launching applications or logging control data.
pub(crate) fn selftest() -> Result<()> {
    let mut client = libmcp::Client::spawn("/System/bin/ai", "mcp --desktop")?;
    let list = client.list()?;
    let tools = list["tools"].as_array().ok_or("Missing MCP list")?;
    let mut count = 0;
    let mut active = 0;
    for b in catalog().filter(installed) {
        if tools
            .iter()
            .filter(|t| t["name"].as_str() == Some(b.tool))
            .count()
            != 1
        {
            println!("ai: missing view {}", b.tool);
            return Err("Missing application registration");
        }
        let response = client.call(b.tool, Value::new_object())?;
        let text = response["content"][0]["text"].as_str().unwrap_or("");
        let Some(view) = libmcp::parse(text) else {
            println!("ai: view failed {}", b.tool);
            return Err("Malformed application view");
        };
        if view["application"].as_str() != Some(b.id)
            || view["view"].as_str() != Some(b.tool)
            || !view["windows"].is_array()
        {
            return Err("Wrong application view");
        }
        count += 1;
        if view["running"].as_bool() == Some(true) {
            active += 1;
        }
    }
    if count == 0 {
        return Err("No installed views");
    }
    if client.call("calc_display", object([("pid", int(1))]))?["isError"].as_bool() != Some(true) {
        return Err("Unexpected PID override");
    }
    println!("ai: PASS bundled MCP views={} active={}", count, active);
    Ok(())
}
