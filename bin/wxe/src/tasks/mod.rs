//! System and per-login WXE task runner. Definitions and last-dispatch markers live in
//! separate CONFD keys so a timer can never overwrite a change or deletion.
mod schedule;
mod xml;
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, json::Value, process, sys};
use libconf::RegistryScope;
use libconf::{ConfClient, ConfError, ConfTarget, ConfValue, NodeKind};
pub use schedule::words;
use schedule::Result;

const JOBS: &str = "jobs/wxe/tasks";
const STATE: &str = "jobs/wxe/state";
const UNAVAILABLE: &str = "Task store unavailable";
const INVALID: &str = "Invalid task definition";
struct Store {
    client: ConfClient,
    user: ConfTarget,
}

impl Store {
    fn open(machine: bool) -> Result<Self> {
        if machine && !administrator() {
            return Err("Administrator required");
        }
        Ok(Self {
            client: ConfClient::connect("wxe").map_err(|_| UNAVAILABLE)?,
            user: if machine {
                ConfTarget::Scope(RegistryScope::System)
            } else {
                ConfTarget::User(process::getuid())
            },
        })
    }

    fn get(&mut self, path: &str) -> Result<Option<String>> {
        match self.client.get_target(self.user, path) {
            Ok(item) => match item.value {
                Some(ConfValue::String(text)) => Ok(Some(text)),
                _ => Err(INVALID),
            },
            Err(ConfError::Remote(msg)) if msg == "not_found" => Ok(None),
            Err(_) => Err(UNAVAILABLE),
        }
    }

    fn set(&mut self, key: &str, text: String) -> Result<()> {
        self.client
            .set_target(self.user, key, ConfValue::String(text))
            .map_err(|_| UNAVAILABLE)?;
        Ok(())
    }

    fn jobs(&mut self) -> Result<Vec<String>> {
        let items = self
            .client
            .list_target(self.user, JOBS)
            .map_err(|_| UNAVAILABLE)?;
        Ok(items
            .into_iter()
            .filter(|item| item.kind == NodeKind::Value)
            .map(|item| item.path)
            .collect())
    }

    fn read(&mut self, key: &str) -> Result<Option<Value>> {
        let Some(text) = self.get(key)? else {
            return Ok(None);
        };
        let task = Value::parse(&text).map_err(|_| INVALID)?;
        if path(schedule::name(task["name"].as_str().ok_or(INVALID)?)?) != key {
            return Err(INVALID);
        }
        Ok(Some(task))
    }
}

fn path(name: &str) -> String {
    // A flat index keeps nested Windows names out of the CONFD path grammar.
    // Always check the original name before changing an existing entry.
    let id = name
        .to_lowercase()
        .bytes()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ byte as u64).wrapping_mul(0x100000001b3)
        });
    format!("{JOBS}/{id:016x}")
}

fn now() -> Result<u64> {
    let mut time = [0; 8];
    sys::time(&mut time);
    schedule::minutes(time)
}

fn administrator() -> bool {
    process::getuid() == 0 && anyos_std::authorization::Action::WindowsRuntime.allowed()
}

fn check_machine_action(cmd: &str) -> Result<()> {
    if !administrator() {
        return Err("Administrator required");
    }
    let (exe, _) = schedule::action(cmd)?;
    if ![
        r"Windows\System32\",
        r"Program Files\Common Files\",
        r"Program Files (x86)\Common Files\",
    ]
    .iter()
    .any(|prefix| {
        exe.get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    }) {
        return Err("Expected a protected executable");
    }
    let mut path = libwxecore::config::WxeConfig::defaults().drive_c;
    for component in exe.split('\\') {
        path.push('/');
        path.push_str(component);
        let mut stat = [0; 7];
        if path.len() > 255 || anyos_std::fs::lstat(&path, &mut stat) != 0 || stat[2] & 1 != 0 {
            return Err("Missing or linked system executable");
        }
    }
    Ok(())
}

fn launch(task: &Value, machine: bool) -> Result<()> {
    let (exe, tail) = schedule::action(task["command"].as_str().ok_or(INVALID)?)?;
    let root = if machine {
        check_machine_action(task["command"].as_str().ok_or(INVALID)?)?;
        libwxecore::config::WxeConfig::defaults().drive_c
    } else {
        libwxecore::config::WxeConfig::load().drive_c
    };
    let native = format!("{root}/{}", exe.replace('\\', "/"));
    if native.len() > 255 {
        return Err("Executable path too long");
    }
    let tid = if machine { process::wxe_spawn_service(&native, tail) } else { process::wxe_spawn(&native, tail) };
    if tid == 0 || tid == u32::MAX {
        return Err("Cannot launch Windows executable");
    }
    process::detach(tid);
    Ok(())
}

fn show(task: &Value) {
    anyos_std::println!(
        "\\{}  {}  {}",
        task["name"].as_str().unwrap_or(""),
        if task["enabled"].as_bool() == Some(true) {
            "Ready"
        } else {
            "Disabled"
        },
        task["command"].as_str().unwrap_or("")
    );
}

fn execute(args: Result<Vec<String>>) -> Result<()> {
    let args = args?;
    let op = args
        .first()
        .ok_or("Expected /Create, /Query, /Change, /Run or /Delete")?
        .to_ascii_lowercase();
    let mut name = None;
    let mut command = None;
    let mut xml_path = None;
    let mut sc = None;
    let mut mo = None;
    let mut st = None;
    let mut enable = None;
    let mut force = false;
    let mut iter = args.iter().skip(1);
    while let Some(flag) = iter.next() {
        let key = flag.to_ascii_lowercase();
        let slot = match (op.as_str(), key.as_str()) {
            (_, "/tn") => &mut name,
            ("/create" | "/change", "/tr") => &mut command,
            ("/create", "/xml") => &mut xml_path,
            ("/create", "/sc") => &mut sc,
            ("/create", "/mo") => &mut mo,
            ("/create", "/st") => &mut st,
            ("/change", "/enable" | "/disable") if enable.is_none() => {
                enable = Some(key == "/enable");
                continue;
            }
            ("/create" | "/delete", "/f") if !force => {
                force = true;
                continue;
            }
            _ => return Err("Unsupported task option"),
        };
        if slot
            .replace(iter.next().ok_or("Missing option value")?.as_str())
            .is_some()
        {
            return Err("Duplicate option");
        }
    }
    let mut machine = xml_path.is_some();
    let mut store = Store::open(machine)?;
    if op == "/query" && name.is_none() {
        for system in [false, true] {
            if system && !administrator() {
                break;
            }
            if system {
                store = Store::open(true)?;
            }
            for key in store.jobs()? {
                if let Some(task) = store.read(&key)? {
                    show(&task);
                }
            }
        }
        return Ok(());
    }
    let name = schedule::name(name.ok_or("Missing /TN")?)?;
    let key = path(name);
    let state = key.replacen(JOBS, STATE, 1);
    if op == "/create" {
        for dir in ["jobs", "jobs/wxe", JOBS, STATE] {
            let _ = store.client.mkdir_target(store.user, dir);
        }
    }
    let mut existing = store.read(&key)?;
    if op != "/create" && existing.is_none() && administrator() {
        machine = true;
        store = Store::open(true)?;
        existing = store.read(&key)?;
    }
    if let Some(task) = &existing {
        if task["name"].as_str().ok_or(INVALID)?.to_lowercase() != name.to_lowercase() {
            return Err(INVALID);
        }
    }
    if let Some(cmd) = command {
        schedule::action(cmd)?;
        if machine {
            check_machine_action(cmd)?;
        }
    }
    if op == "/create" {
        if existing.is_some() && !force {
            return Err("Task already exists");
        }
        let task = if let Some(file) = xml_path {
            if sc.is_some() || st.is_some() || mo.is_some() || command.is_some() {
                return Err(INVALID);
            }
            xml::load(file, name)?
        } else {
            let (start, period) = schedule::trigger(sc.ok_or("Missing /SC")?, mo, st, now()?)?;
            let mut task = Value::new_object();
            task.set("name", name.into());
            task.set("command", command.ok_or("Missing /TR")?.into());
            task.set("enabled", true.into());
            task.set("start", (start as i64).into());
            task.set("period", (period as i64).into());
            task
        };
        store.set(&key, task.to_json_string())?;
        if machine {
            anyos_std::println!("schtasks: registered system task");
        }
        let _ = store.client.del_target(store.user, &state);
    } else {
        let mut task = existing.ok_or("Task not found")?;
        match op.as_str() {
            "/query" => show(&task),
            "/run" => {
                if task["enabled"].as_bool() != Some(true) {
                    return Err("Task disabled");
                }
                if task["demand"].as_bool() == Some(false) {
                    return Err("Demand start disabled");
                }
                launch(&task, machine)?;
            }
            "/delete" if force => {
                store
                    .client
                    .del_target(store.user, &key)
                    .map_err(|_| UNAVAILABLE)?;
                let _ = store.client.del_target(store.user, &state);
            }
            "/delete" => return Err("Use /F to confirm deletion"),
            "/change" if command.is_some() || enable.is_some() => {
                if let Some(flag) = enable {
                    task.set("enabled", flag.into());
                }
                if let Some(cmd) = command {
                    task.set("command", cmd.into());
                }
                store.set(&key, task.to_json_string())?;
            }
            _ => return Err("Invalid task operation"),
        }
    }
    Ok(())
}

pub fn command(args: Result<Vec<String>>) -> u32 {
    match execute(args) {
        Ok(()) => 0,
        Err(msg) => {
            anyos_std::println!("schtasks: {}", msg);
            1
        }
    }
}

struct Tick {
    machine: bool,
    login: Option<u64>,
    became_idle: bool,
}
fn dispatch(store: &mut Store, key: &str, minute: u64, tick: &Tick) -> Result<()> {
    let Some(task) = store.read(key)? else {
        return Ok(());
    };
    if task["enabled"].as_bool() != Some(true) {
        return Ok(());
    }
    let state = key.replacen(JOBS, STATE, 1);
    let last = store
        .get(&state)?
        .map(|s| s.parse::<u64>().map_err(|_| INVALID))
        .transpose()?;
    let due = if tick.machine {
        let calendar = task["calendar"].as_array().ok_or(INVALID)?;
        let logon = task["logon"]
            .as_u64()
            .zip(tick.login)
            .is_some_and(|(delay, start)| minute == start.saturating_add(delay));
        last != Some(minute)
            && (logon
                || (tick.became_idle && task["idle"].as_bool() == Some(true))
                || calendar.iter().any(|cal| xml::due(cal, minute)))
    } else {
        schedule::due(
            task["start"].as_u64().ok_or(INVALID)?,
            task["period"].as_u64().ok_or(INVALID)?,
            minute,
            last,
        )
    };
    if due {
        store.set(&state, format!("{}", minute))?;
        launch(&task, tick.machine)?;
    }
    Ok(())
}

/// Has native images of .NET Framework made that installations have ordered,
/// one run at a time and not on battery, like the task of Windows.
#[derive(Default)]
struct NativeImages {
    wait: libwxecore::native_images::Patience,
    running: u32,
}

impl NativeImages {
    fn check(&mut self) {
        if self.running != 0 {
            let code = process::try_waitpid(self.running);
            if code == process::STILL_RUNNING {
                return;
            }
            anyos_std::log_info!("wxe: native images finished with {}", code);
            self.running = 0;
            if code != 0 {
                self.wait.failed();
            }
        }
        let config = libwxecore::config::WxeConfig::defaults();
        let on_battery = sys::power_sources().is_some_and(|power| power.plugged_in == Some(false));
        if on_battery || !self.wait.due(libwxecore::native_images::ordered(&config)) {
            return;
        }
        let tid = process::wxe_spawn(&libwxecore::native_images::program(&config), "");
        if tid == 0 || tid == u32::MAX {
            anyos_std::log_warn!("wxe: cannot start the native images");
        } else {
            anyos_std::log_info!("wxe: native images are made in the background");
            self.running = tid;
        }
    }
}

pub fn session(machine: bool) {
    if machine && !administrator() {
        return;
    }
    // A second preparation request must not create another system timer.
    let _runner_guard = if machine {
        let path = format!(
            "{}/tasks.lock",
            libwxecore::config::WxeConfig::defaults().db
        );
        if fs::lstat(&path, &mut [0; 7]) != 0 {
            let Ok(file) = fs::File::open_with(&path, fs::O_WRITE | fs::O_CREATE) else {
                process::wxe_finish_preparing();
                return;
            };
            drop(file);
        }
        let Ok(file) = fs::File::open_with(&path, fs::O_WRITE | fs::O_EXLOCK) else {
            process::wxe_finish_preparing();
            return;
        };
        Some(file)
    } else {
        None
    };
    // The lock above makes this the only system runner since boot.
    if machine {
        let config = libwxecore::config::WxeConfig::defaults();
        libwxecore::pending_moves::carry_out(&config);
        if let Some(path) = libwxecore::rootfs::automatic_services(&config) {
            let tid = process::wxe_spawn_service(&path, "");
            if tid == 0 || tid == u32::MAX {
                anyos_std::log_warn!("wxe: cannot start the automatic Windows services");
            } else {
                process::detach(tid);
            }
        }
        process::wxe_finish_preparing();
    }
    let mut desktop = None;
    let mut idle = false;
    let mut images = NativeImages::default();
    let mut tick = Tick {
        machine,
        login: None,
        became_idle: false,
    };
    loop {
        if let (Ok(mut store), Ok(minute)) = (Store::open(machine), now()) {
            if machine {
                let current = process::desktop_session();
                if current != desktop {
                    desktop = current;
                    tick.login = current.map(|_| minute);
                    idle = false;
                }
                let inactive = current.is_some() && process::desktop_idle_ms() >= 600_000;
                tick.became_idle = inactive && !idle;
                idle = inactive;
            }
            if let Ok(keys) = store.jobs() {
                for key in keys {
                    if let Err(message) = dispatch(&mut store, &key, minute, &tick) {
                        anyos_std::log_warn!("wxe task: {}", message);
                    }
                }
            }
        }
        if machine {
            images.check();
        }
        process::sleep(15000);
    }
}
