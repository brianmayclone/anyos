#![no_std]
#![no_main]
anyos_std::entry!(main);
use libdesktop::dock_icon;
mod ahead;
mod apps;
mod camera;
mod folders;
mod installer;
mod keeper;
mod microphone;
mod library;
mod nearby;
mod own;
mod picture;
mod repo;
mod running;
mod services;
mod session;
mod signature;
mod store;
mod unpack;
mod wake;
mod worker;
use anyos_std::{println, process, String};
use core::sync::atomic::Ordering;

/// Orbit is a part of the system and has no signature.
fn orbit() {
    const APK: &str = "/opt/axe/tree/system/app/Orbit/Orbit.apk";
    finish(session::run("org.anyos.axe.orbit", "Orbit", APK, None, None).map_err(|message| {
        installer::stopped("Orbit", &message);
        message
    }))
}

fn finish(result: Result<(), String>) {
    if let Err(message) = result {
        println!("AXE_FAILED {}", message);
        process::exit(1)
    }
}

fn main() {
    anyos_std::i18n::init();
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if raw.starts_with('/') || raw.starts_with("install-local ") {
        installer::show(raw.strip_prefix("install-local ").unwrap_or(raw));
        return;
    }
    if let Some(rest) = raw.strip_prefix("open-with ") {
        let (id, file) = rest.split_once(' ').unwrap_or((rest, ""));
        return store_command("open", id, Some(file));
    }
    let args = anyos_std::args::parse(raw, b"");
    match &args.positional[..args.pos_count] {
        ["remove-local", id] => {
            if let Err(message) = store::run("remove", id, None) {
                println!("axe: {}", message);
                process::exit(1)
            }
        }
        [action @ ("catalog" | "catalog-cache" | "refresh" | "update")] => store_command(action, "", None),
        [action @ ("install" | "open" | "remove"), package] => store_command(action, package, None),
        ["launch", id] => finish(launch(id)),
        // Started by lxed
        ["unpack"] => process::exit(unpack::run()),
        ["inspect", path] => match libaxe::inspect_file(path) {
            Ok(report) => println!(
                "{}\nSignature unverified. No APK installation or launch.",
                report
            ),
            Err(e) => {
                println!("axe: {}", e);
                process::exit(1)
            }
        },
        // A package in a folder of the Linux side, for tests. It is not in the
        // runtime's own folder, which every update replaces.
        // "arm64" runs that code of an app which also has some for this processor.
        ["window", name, arm64 @ ..] if arm64.is_empty() || *arm64 == ["arm64"] => {
            session::ARM64.store(!arm64.is_empty(), Ordering::Relaxed);
            if let Err(message) = session::run(name, "Android app", &anyos_std::format!("/opt/apks/{name}.apk"), None, None) {
                println!("AXE_FAILED {}", message);
                installer::stopped(name, &message);
                process::exit(1)
            }
        }
        ["services"] => {
            finish(services::show())
        }
        // For the desktop and for launchers of apps.
        ["keep"] => keeper::run(false),
        ["keep", "login"] => keeper::run(true),
        ["wake", id] if repo::valid_id(id) => {
            finish(wake::run(id))
        }
        // In the background, after an installation and after signing in.
        ["compile"] => ahead::run(),
        // The switch in Settings.
        ["messages", answer @ ("on" | "off")] => {
            if let Err(message) = services::set_messages(*answer == "on") {
                println!("axe: {}", message);
                process::exit(1)
            }
        }
        ["play"] => orbit(),
        _ => {
            println!(
                "Usage: axe install-local /PATH.apk | remove-local ID | catalog | catalog-cache | refresh | update | install ID | open ID | open-with ID /PATH | remove ID | inspect FILE.apk | play"
            );
            process::exit(2)
        }
    }
}

/// Store helper. Only the bundle starts "axe open", with the user's decision.
fn launch(id: &str) -> Result<(), String> {
    let Some(entry) = store::shortcut(id)? else {
        println!("AXE_ENTRY_INVALID {}", id);
        process::exit(2)
    };
    let request = process::launch_app_async(&entry, "").ok_or("Could not open the app.")?;
    loop {
        match request.poll() {
            Some(0 | u32::MAX) => return Err("Could not open the app.".into()),
            Some(_) => return Ok(()),
            None => process::sleep(50),
        }
    }
}

fn store_command(action: &str, id: &str, file: Option<&str>) {
    if let Err(message) = store::run(action, id, file) {
        println!("axe: {}", message);
        // Started from the Dock or Applications there is no terminal to read.
        if action == "open" {
            installer::stopped(id, &message);
        }
        process::exit(1)
    }
}
