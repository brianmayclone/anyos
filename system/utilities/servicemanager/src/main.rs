#![no_std]
#![no_main]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::process;
use libami::{AmiClient, AmiValue};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use libconf::{ConfClient, ConfValue, NodeKind, RegistryScope};

mod view;

anyos_std::entry!(main);

const REFRESH_MS: u32 = 1200;

#[derive(Clone, PartialEq)]
struct ServiceEntry {
    name: String,
    exec: String,
    args: String,
    depends: String,
    wants: String,
    after: String,
    enabled: bool,
    startup_timeout_ms: u32,
    state: String,
    error: String,
}

struct RuntimeEntry {
    name: String,
    state: String,
    error: String,
}

struct App {
    conf: Option<ConfClient>,
    ami: Option<AmiClient>,
    services: Vec<ServiceEntry>,
    search_text: String,
    /// Empty while a new service is being entered.
    selected: String,
    /// The remove button asks once more before it acts.
    confirm_remove: bool,
    view: view::View,
}

anyos_std::global_app_state!(App);

fn main() {
    if !ui::init() {
        anyos_std::println!("servicemanager: failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();

    let view = view::build();
    unsafe {
        APP = Some(App {
            conf: None,
            ami: None,
            services: Vec::new(),
            search_text: String::new(),
            selected: String::new(),
            confirm_remove: false,
            view,
        });
    }
    connect_events();

    ui::set_timer(REFRESH_MS, reload_snapshot);
    reload_snapshot();
    ui::run();
}

fn connect_events() {
    let v = &app().view;
    v.search.on_text_changed(|e| {
        app().search_text = to_lower(&e.text());
        view::show_list();
    });
    v.win.on_theme_changed(|_| view::rebuild_list());
    v.new.on_click(|_| {
        select("");
        app().view.name.focus();
    });
    for field in v.fields() {
        field.on_text_changed(|_| view::show_actions());
    }
    v.autostart.on_checked_changed(|_| view::show_actions());
    v.revert.on_click(|_| {
        let a = app();
        if a.selected.is_empty() {
            let first = a.services.first().map(|s| s.name.clone());
            select(&first.unwrap_or_default());
        } else {
            view::show_service();
        }
    });
    v.save.on_click(|_| {
        let new = app().selected.is_empty();
        if save_current_service() {
            if new {
                run_svc_command("install");
            }
            set_status(t("Service configuration saved."));
            reload_snapshot();
            view::show_service();
        }
    });
    v.power.on_click(|_| {
        if selected_service().is_some_and(ServiceEntry::alive) {
            run_svc_command("stop");
            set_status(t("Stop requested."));
        } else {
            run_svc_command("start");
            set_status(t("Start requested."));
        }
    });
    v.restart.on_click(|_| {
        run_svc_command("restart");
        set_status(t("Restart requested."));
    });
    v.remove.on_click(|_| {
        let a = app();
        if !a.confirm_remove {
            a.confirm_remove = true;
            view::show_actions();
            return;
        }
        run_svc_command("remove");
        let gone = core::mem::take(&mut a.selected);
        a.services.retain(|s| s.name != gone);
        let first = a.services.first().map(|s| s.name.clone());
        select(&first.unwrap_or_default());
        set_status(t("Service removed."));
    });
}

impl ServiceEntry {
    fn alive(&self) -> bool {
        matches!(self.state.as_str(), "ready" | "running" | "starting")
    }
}

fn selected_service() -> Option<&'static ServiceEntry> {
    let a = app();
    a.services.iter().find(|s| s.name == a.selected)
}

/// Shows a service. Unsaved input of the previous one is discarded.
fn select(name: &str) {
    let a = app();
    a.selected = String::from(name);
    set_status("");
    view::show_service();
    view::show_list();
}

fn reload_snapshot() {
    let a = app();
    if a.conf.is_none() {
        match ConfClient::connect("servicemanager") {
            Ok(client) => a.conf = Some(client),
            Err(err) => {
                set_status(&tf("confd unavailable: {}", &[&format!("{:?}", err)]));
                return;
            }
        }
    }
    if a.ami.is_none() {
        a.ami = AmiClient::connect("servicemanager").ok();
    }

    match load_services() {
        Ok(services) => {
            if services == a.services {
                return;
            }
            // Never replace what somebody is typing.
            let editing = view::edited();
            let first_load = a.services.is_empty();
            a.services = services;
            if first_load && a.selected.is_empty() && !editing {
                if let Some(first) = a.services.first() {
                    a.selected = first.name.clone();
                }
            }
            if editing || a.selected.is_empty() {
                view::show_state();
            } else {
                view::show_service();
            }
            view::show_list();
        }
        Err(message) => {
            a.conf = None;
            set_status(&message);
        }
    }
}

fn load_services() -> Result<Vec<ServiceEntry>, String> {
    let a = app();
    let Some(client) = a.conf.as_mut() else {
        return Err(String::from(t("confd client missing")));
    };

    let items = client
        .list(RegistryScope::System, "services")
        .map_err(|err| tf("Failed to load services: {}", &[&format!("{:?}", err)]))?;
    let runtime = load_runtime_entries();
    let mut services = Vec::new();
    let mut names = Vec::new();

    for item in &items {
        if item.kind != NodeKind::Directory {
            continue;
        }
        let Some(name) = item.path.strip_prefix("services/") else {
            continue;
        };
        if name.is_empty() || name.contains('/') {
            continue;
        }
        if names
            .iter()
            .any(|existing: &String| existing.as_str() == name)
        {
            continue;
        }
        names.push(String::from(name));
        if let Some(service) = read_service_entry(name, &items, &runtime) {
            services.push(service);
        }
    }

    services.sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
    Ok(services)
}

fn read_service_entry(
    name: &str,
    items: &[libconf::ConfItem],
    runtime: &[RuntimeEntry],
) -> Option<ServiceEntry> {
    let removed = conf_bool(items, name, "removed").unwrap_or(false);
    if removed {
        return None;
    }

    let exec = conf_string(items, name, "exec")?;
    let args = conf_string(items, name, "args").unwrap_or_default();
    let depends = conf_string(items, name, "depends").unwrap_or_default();
    let wants = conf_string(items, name, "wants").unwrap_or_default();
    let after = conf_string(items, name, "after").unwrap_or_default();
    let enabled = conf_bool(items, name, "enabled").unwrap_or(true);
    let startup_timeout_ms = conf_u32(items, name, "startup_timeout_ms").unwrap_or(0);
    let (state, error) = read_runtime_state(runtime, name);

    Some(ServiceEntry {
        name: String::from(name),
        exec,
        args,
        depends,
        wants,
        after,
        enabled,
        startup_timeout_ms,
        state,
        error,
    })
}

fn conf_path(name: &str, field: &str) -> String {
    format!("services/{}/config/{}", name, field)
}

fn conf_item_value<'a>(
    items: &'a [libconf::ConfItem],
    name: &str,
    field: &str,
) -> Option<&'a ConfValue> {
    let path = conf_path(name, field);
    items.iter().find(|item| item.path == path)?.value.as_ref()
}

fn conf_string(items: &[libconf::ConfItem], name: &str, field: &str) -> Option<String> {
    match conf_item_value(items, name, field)? {
        ConfValue::String(value) => Some(value.clone()),
        ConfValue::ExternalRef(value) => Some(value.clone()),
        _ => None,
    }
}

fn conf_bool(items: &[libconf::ConfItem], name: &str, field: &str) -> Option<bool> {
    match conf_item_value(items, name, field)? {
        ConfValue::Bool(value) => Some(*value),
        ConfValue::Int(value) => Some(*value != 0),
        _ => None,
    }
}

fn conf_u32(items: &[libconf::ConfItem], name: &str, field: &str) -> Option<u32> {
    match conf_item_value(items, name, field)? {
        ConfValue::Int(value) if *value >= 0 => Some(*value as u32),
        _ => None,
    }
}

fn load_runtime_entries() -> Vec<RuntimeEntry> {
    let a = app();
    let Some(ami) = a.ami.as_mut() else {
        return Vec::new();
    };
    let Ok(items) = ami.list("svc.") else {
        return Vec::new();
    };

    let mut runtime = Vec::new();
    for item in items {
        let Some(rest) = item.key.strip_prefix("svc.") else {
            continue;
        };
        let Some(dot) = rest.find('.') else {
            continue;
        };
        let name = &rest[..dot];
        let field = &rest[dot + 1..];
        if name.is_empty() {
            continue;
        }

        let idx = if let Some(idx) = runtime
            .iter()
            .position(|entry: &RuntimeEntry| entry.name == name)
        {
            idx
        } else {
            runtime.push(RuntimeEntry {
                name: String::from(name),
                // Empty = the service never published a state to AMI.
                state: String::new(),
                error: String::new(),
            });
            runtime.len() - 1
        };

        match field {
            "state" => {
                if let AmiValue::String(value) = item.value {
                    runtime[idx].state = value;
                }
            }
            "error" => {
                if let AmiValue::String(value) = item.value {
                    runtime[idx].error = value;
                }
            }
            _ => {}
        }
    }

    runtime
}

fn read_runtime_state(runtime: &[RuntimeEntry], name: &str) -> (String, String) {
    let published = runtime.iter().find(|entry| entry.name == name);
    let alive = service_thread_alive(name);
    let (state, error) = match published {
        Some(entry) => (entry.state.as_str(), entry.error.clone()),
        None => ("", String::new()),
    };
    // Services that never call notify_ready (or published before amid was
    // restarted) have no state in AMI: fall back to the live thread list, the
    // same source `svc status` uses.
    if state.is_empty() {
        let s = if alive { "running" } else { "stopped" };
        return (String::from(s), error);
    }
    // A published "ready"/"starting" is stale when the process is gone.
    if !alive && matches!(state, "ready" | "running" | "starting") {
        return (String::from("stopped"), error);
    }
    (String::from(state), error)
}

/// True if a live thread (state ready/running/blocked) carries the service name.
fn service_thread_alive(name: &str) -> bool {
    const ENTRY: usize = 80;
    const MAX: usize = 256;
    let mut buf = alloc::vec![0u8; ENTRY * MAX];
    let count = anyos_std::sys::sysinfo(1, &mut buf);
    if count == u32::MAX {
        return false;
    }
    let want = name.as_bytes();
    for row in buf.chunks_exact(ENTRY).take((count as usize).min(MAX)) {
        let len = row[8..8 + 23].iter().position(|b| *b == 0).unwrap_or(23);
        if &row[8..8 + len] == want && row[5] <= 2 {
            return true;
        }
    }
    false
}

fn matches_search(service: &ServiceEntry) -> bool {
    let query = app().search_text.as_str();
    if query.is_empty() {
        return true;
    }

    contains_lower(&service.name, query)
        || contains_lower(&service.exec, query)
        || contains_lower(&service.args, query)
        || contains_lower(&service.state, query)
}

fn save_current_service() -> bool {
    let mut name = app().selected.clone();
    if name.is_empty() {
        name = read_field(&app().view.name);
    }
    if name.is_empty() {
        set_status(t("Service name is required."));
        return false;
    }

    let exec = read_field(&app().view.exec);
    if exec.is_empty() {
        set_status(t("Executable path is required."));
        return false;
    }

    let args = read_field(&app().view.args);
    let depends = read_field(&app().view.depends);
    let wants = read_field(&app().view.wants);
    let after = read_field(&app().view.after);
    let timeout_text = read_field(&app().view.timeout);
    let timeout = parse_u32_or(&timeout_text, 5000);
    let enabled = app().view.autostart.get_state() != 0;

    let a = app();
    let Some(client) = a.conf.as_mut() else {
        set_status(t("confd is not connected."));
        return false;
    };

    for path in [
        format!("services/{}", name),
        format!("services/{}/config", name),
    ] {
        if client.mkdir(RegistryScope::System, &path).is_err()
            && client
                .get(RegistryScope::System, &path)
                .map(|item| item.kind == NodeKind::Directory)
                .unwrap_or(false)
                == false
        {
            set_status(t("Failed to create service directory."));
            return false;
        }
    }

    let mut ok = true;
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "exec"),
            ConfValue::String(exec),
        )
        .is_ok();
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "args"),
            ConfValue::String(args),
        )
        .is_ok();
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "depends"),
            ConfValue::String(depends),
        )
        .is_ok();
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "wants"),
            ConfValue::String(wants),
        )
        .is_ok();
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "after"),
            ConfValue::String(after),
        )
        .is_ok();
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "startup_timeout_ms"),
            ConfValue::Int(timeout as i64),
        )
        .is_ok();
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "enabled"),
            ConfValue::Bool(enabled),
        )
        .is_ok();
    ok &= client
        .set(
            RegistryScope::System,
            &conf_path(&name, "removed"),
            ConfValue::Bool(false),
        )
        .is_ok();

    if ok {
        app().selected = name;
    } else {
        set_status(t("Failed to save service configuration."));
    }
    ok
}

fn run_svc_command(command: &str) {
    let name = app().selected.as_str();
    if name.is_empty() {
        return;
    }
    let args = format!("svc {} {}", command, name);
    let tid = process::spawn("/System/bin/svc", &args);
    if tid != 0 && tid != u32::MAX {
        let _ = process::detach(tid);
    } else {
        set_status(t("Failed to launch /System/bin/svc."));
    }
}

fn read_field(field: &ui::TextField) -> String {
    let mut buf = [0u8; 256];
    let len = field.get_text(&mut buf) as usize;
    core::str::from_utf8(&buf[..len.min(buf.len())])
        .unwrap_or("")
        .trim()
        .into()
}

fn parse_u32_or(text: &str, default: u32) -> u32 {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return default;
    }

    let mut value = 0u32;
    for b in bytes {
        if !b.is_ascii_digit() {
            return default;
        }
        value = value.saturating_mul(10).saturating_add((b - b'0') as u32);
    }
    value
}

fn contains_lower(haystack: &str, needle: &str) -> bool {
    to_lower(haystack).contains(needle)
}

fn to_lower(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.as_bytes() {
        out.push(b.to_ascii_lowercase() as char);
    }
    out
}

fn set_status(text: &str) {
    app().view.status.set_text(text);
}
