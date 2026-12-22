//! Loads and unloads drivers under development and shows what they print.
#![no_std]
#![no_main]

use anyos_std::{format, fs, println, process, sys, String, Vec};

anyos_std::entry!(main);

const STORE: &str = "/System/Drivers/modules";
const USAGE: &str = "driverctl - Load and unload a driver under development

Usage: driverctl load FILE.mod   Load it, or replace the loaded one
       driverctl unload NAME
       driverctl status NAME

This works only in a virtual machine for driver development.";

fn main() {
    let mut buf = [0u8; 256];
    let args: Vec<&str> = process::args(&mut buf).split_ascii_whitespace().collect();
    let done = match args[..] {
        ["load", file] => load(file),
        ["unload", name] => unload(name),
        ["status", name] => {
            let [state, detail] = status(name);
            println!("{}: {}{}", name, state, after(&detail));
            true
        }
        _ => {
            println!("{}", USAGE);
            args.is_empty() || args == ["--help"]
        }
    };
    process::exit(!done as u32);
}

fn after(detail: &str) -> String {
    if detail.is_empty() { String::new() } else { format!(", {detail}") }
}
fn status(name: &str) -> [String; 2] {
    sys::driver_module_status(name).unwrap_or([String::from("not loaded"), String::new()])
}
fn fail(what: &str, code: i32) -> bool {
    let why = match code {
        -2 => "It is not loaded, or its file is missing.",
        -13 | -1 => "Administrator rights are needed.",
        -16 => "Programs still use it, or it cannot be removed. Restarting the virtual machine helps.",
        -17 => "A driver with this name is loaded.",
        -38 => "This system does not allow it. Use a virtual machine for driver development.",
        -95 => "It has no anyos_module_exit.",
        _ => "",
    };
    println!("error: {} {}", what, if why.is_empty() { format!("Error {code}.") } else { why.into() });
    false
}

fn load(file: &str) -> bool {
    let base = file.rsplit('/').next().unwrap_or(file);
    let Some(name) = base.strip_suffix(".mod") else {
        println!("error: A driver file ends with .mod.");
        return false;
    };
    let Ok(data) = fs::read_to_vec(file) else {
        println!("error: {} cannot be read. Build the driver first.", file);
        return false;
    };
    let loaded = matches!(status(name)[0].as_str(), "running" | "failed");
    if loaded && !unload(name) {
        return false;
    }
    fs::mkdir(STORE);
    if fs::write_bytes(&format!("{STORE}/{name}.mod"), &data).is_err() {
        println!("error: The driver could not be copied to {}. Administrator rights are needed.", STORE);
        return false;
    }
    let start = sys::uptime_ms();
    match sys::load_driver_module(name) {
        0 => {}
        -22 => {
            println!("error: {} was rejected{}", name, after(&status(name)[1]));
            return false;
        }
        code => return fail("The driver was not loaded.", code),
    }
    let [state, detail] = settle(name, "starting");
    // What its threads print right after the start belongs to it.
    process::sleep(300);
    output(name, start);
    println!("{}: {}{}", name, state, after(&detail));
    state == "running"
}

fn unload(name: &str) -> bool {
    let start = sys::uptime_ms();
    match sys::unload_driver_module(name) {
        0 => {}
        code => return fail("The driver was not unloaded.", code),
    }
    let [state, detail] = settle(name, "stopping");
    output(name, start);
    println!("{}: {}{}", name, state, after(&detail));
    state == "unloaded"
}

fn settle(name: &str, passing: &str) -> [String; 2] {
    for _ in 0..500 {
        let now = status(name);
        if now[0] != passing {
            return now;
        }
        process::sleep(20);
    }
    status(name)
}

/// The kernel log keeps "[milliseconds] [module NAME] text".
fn output(name: &str, start: u32) {
    let mut buf = Vec::new();
    buf.resize(32 * 1024, 0u8);
    let n = sys::dmesg(&mut buf) as usize;
    let text = String::from_utf8_lossy(&buf[..n.min(buf.len())]);
    let tag = format!("[module {name}] ");
    for line in text.lines() {
        let Some((time, rest)) = line.strip_prefix('[').and_then(|l| l.split_once("] ")) else { continue };
        let recent = time.trim().parse::<u32>().is_ok_and(|t| t >= start);
        if let Some(text) = rest.strip_prefix(tag.as_str()).filter(|_| recent) {
            println!("{}", text);
        }
    }
}
