//! Automatic recovery is restricted to the stock system logger. No command
//! read from AMI or supplied by a client can be executed by the supervisor.
use super::{
    read_config_with_client, spawn_detached, AmiClient, AmiValue, ConfClient, ServiceConfig,
};
use alloc::{format, string::String};
use anyos_std::{fs, ipc, println, process, sys};

#[path = "retry.rs"]
mod retry;

const SVC: &str = "/System/bin/svc";
const OWNER: &str = "svc.logd.supervisor_tid";
const STATUS: &str = "svc.logd.recovery";

fn eligible(config: &ServiceConfig) -> bool {
    config.enabled
        && config.exec == "/System/bin/logd"
        && config.args.is_empty()
        && config.depends.is_empty()
        && config.wants.is_empty()
        && config.after.is_empty()
}

// Hold this advisory lock only while changing owner or launching a daemon.
// A manual stop can therefore cancel a retry while it is sleeping.
struct Transition(u32);

impl Transition {
    fn acquire() -> Option<Self> {
        for _ in 0..80 {
            let fd = fs::open(SVC, fs::O_EXLOCK);
            if fd != u32::MAX {
                return Some(Self(fd));
            }
            process::sleep(25);
        }
        println!("svc: logd transition lock unavailable");
        None
    }
}

impl Drop for Transition {
    fn drop(&mut self) {
        fs::close(self.0);
    }
}

fn status(ami: &mut AmiClient, message: &str) {
    println!("logd: recovery {}", message);
    let _ = ami.set(STATUS, AmiValue::String(String::from(message)));
}

fn owned(ami: &mut AmiClient) -> bool {
    matches!(ami.get(OWNER), Ok(item) if item.value == AmiValue::Int(process::getpid() as i64))
}

fn clear_ready(ami: &mut AmiClient, state: &str) -> Option<()> {
    ami.set("svc.logd.ready", AmiValue::Bool(false)).ok()?;
    ami.set("svc.logd.state", AmiValue::String(String::from(state)))
        .ok()?;
    Some(())
}

fn inspect() -> Option<u32> {
    let mut buf = [0; super::THREAD_ENTRY_SIZE * super::MAX_THREADS];
    let count = sys::sysinfo(1, &mut buf) as usize;
    retry::logger_tid(&buf, count)
}

pub(super) fn start(config: &ServiceConfig, extra: &str) -> Option<u32> {
    let _lock = Transition::acquire()?;
    if eligible(config) {
        let existing = inspect()?;
        if existing != 0 {
            return Some(existing);
        }
    }
    let mut ami = AmiClient::connect("svc").ok();
    if let Some(client) = ami.as_mut() {
        let _ = client.set(OWNER, AmiValue::Int(0));
        let _ = clear_ready(client, "starting");
    }
    let tid = spawn_detached("logd", config, extra)?;
    let Some(mut ami) = ami else {
        println!("logd: recovery unavailable (AMI offline)");
        return Some(tid);
    };
    let _ = ami.set("svc.logd.tid", AmiValue::Int(tid as i64));
    if eligible(config) && extra.is_empty() && process::getuid() == 0 {
        let guard = process::spawn(SVC, &format!("{} supervise-logd {}", SVC, tid));
        if guard != 0
            && guard != u32::MAX
            && process::detach(guard)
            && ami.set(OWNER, AmiValue::Int(guard as i64)).is_ok()
        {
            status(&mut ami, "starting attempts=0");
            return Some(tid);
        }
    }
    status(&mut ami, "inactive");
    Some(tid)
}

pub(super) fn stop() {
    let Some(_lock) = Transition::acquire() else {
        return;
    };
    let Ok(mut ami) = AmiClient::connect("svc") else {
        println!("svc: cannot cancel logd recovery (AMI offline)");
        return;
    };
    // A cached AMI tid may belong to another process after reboot. Cross
    // check the kernel's process identity before stopping the managed logger.
    let managed = matches!(ami.get(OWNER), Ok(i) if matches!(i.value, AmiValue::Int(id) if id > 0));
    let live_tid = inspect();
    if managed
        && (live_tid.is_none() || live_tid.is_some_and(|tid| {
            tid != 0
                && !matches!(ami.get("svc.logd.tid"), Ok(i) if i.value == AmiValue::Int(tid as i64))
        }))
    {
        println!("svc: cannot verify logd identity");
        return;
    }
    if ami.set(OWNER, AmiValue::Int(0)).is_err() {
        println!("svc: cannot cancel logd recovery");
        return;
    }
    status(&mut ami, "manual-stop");
    drop(ami);
    if managed {
        if let Some(tid) = live_tid.filter(|id| *id != 0) {
            if process::kill(tid) != 0 {
                println!("svc: cannot stop logd (TID {})", tid);
                return;
            }
            println!("logd: stopped (TID {})", tid);
        }
    } else {
        super::stop_process("logd");
    }
    if inspect() == Some(0) {
        if let Ok(mut ami) = AmiClient::connect("svc") {
            let _ = clear_ready(&mut ami, "stopped");
        }
    }
}

pub(super) fn show() {
    if let Ok(mut ami) = AmiClient::connect("svc") {
        if let Ok(item) = ami.get(STATUS) {
            if let AmiValue::String(message) = item.value {
                println!("logd: recovery {}", message);
            }
        }
    }
}

fn monitor(tid: u32, attempts: u32, old_pipe: u32) -> Option<bool> {
    let start = sys::uptime_ms();
    loop {
        {
            let _lock = Transition::acquire()?;
            let mut ami = AmiClient::connect("svc").ok()?;
            if !owned(&mut ami) {
                return None;
            }
            let pipe = ipc::pipe_open("log");
            if pipe != 0
                && pipe != u32::MAX
                && pipe != old_pipe
                && matches!(ami.get("svc.logd.tid"), Ok(i) if i.value == AmiValue::Int(tid as i64))
                && matches!(ami.get("svc.logd.ready"), Ok(i) if i.value == AmiValue::Bool(true))
                && inspect() == Some(tid)
            {
                status(
                    &mut ami,
                    &format!("monitoring attempts={} tid={}", attempts, tid),
                );
                return Some(true);
            }
            if sys::uptime_ms().wrapping_sub(start) >= 3000 {
                // A slow live process must never cause a duplicate launch.
                status(
                    &mut ami,
                    &format!("unready attempts={} tid={}", attempts, tid),
                );
                return Some(false);
            }
        }
        process::sleep(100);
    }
}

pub(super) fn supervise(mut tid: u32) -> Option<()> {
    if process::getuid() != 0 || tid == 0 || tid == u32::MAX || tid == process::getpid() {
        return None;
    }
    let mut attempts = 0;
    let mut old_pipe = 0;
    loop {
        let ready = monitor(tid, attempts, old_pipe)?;
        let started = sys::uptime_ms();
        old_pipe = ipc::pipe_open("log");
        // waitpid on this exact TID avoids continuous process-list polling.
        let code = process::waitpid(tid);
        attempts = retry::consecutive(attempts, ready, started, sys::uptime_ms());
        loop {
            let delay = retry::delay(attempts);
            {
                let _lock = Transition::acquire()?;
                let mut ami = AmiClient::connect("svc").ok()?;
                if !owned(&mut ami) || inspect() != Some(0) {
                    return None;
                }
                clear_ready(&mut ami, "failed")?;
                let _ = ami.set("svc.logd.last_exit", AmiValue::Int(code as i64));
                let Some(ms) = delay else {
                    status(
                        &mut ami,
                        &format!("exhausted attempts={} exit={}", attempts, code),
                    );
                    let _ = ami.set(OWNER, AmiValue::Int(0));
                    return None;
                };
                status(
                    &mut ami,
                    &format!(
                        "backoff attempts={} delay_ms={} exit={}",
                        attempts, ms, code
                    ),
                );
            }
            process::sleep(delay?);
            let _lock = Transition::acquire()?;
            let mut ami = AmiClient::connect("svc").ok()?;
            if !owned(&mut ami) {
                return None;
            }
            let config = ConfClient::connect("svc")
                .ok()
                .and_then(|mut client| read_config_with_client(&mut client, "logd"));
            let Some(config) = config.filter(eligible) else {
                status(&mut ami, "inactive configuration");
                let _ = ami.set(OWNER, AmiValue::Int(0));
                return None;
            };
            if inspect() != Some(0) {
                return None;
            }
            clear_ready(&mut ami, "starting")?;
            attempts += 1;
            if let Some(next) = spawn_detached("logd", &config, "") {
                tid = next;
                let _ = ami.set("svc.logd.tid", AmiValue::Int(tid as i64));
                break;
            }
        }
    }
}
