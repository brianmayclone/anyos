//! Services and the sites of the web server. Each value is a word of its own,
//! `key=value`, so that the question of the desktop can be read.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{args::quoted, fs, ipc, process};
use libconf::{ConfClient, ConfError, ConfValue, NodeKind, RegistryScope::System};

type Done = Result<(), &'static str>;
const SERVICE: &str = "Failed to save service configuration.";
const SITE: &str = "The website could not be saved.";
const PRIVATE: &str = "The web server cannot read this folder. Choose one that everybody may read, for example in /Users/Shared.";
const SERVER: &str = "The web server could not be changed.";

/// Only a plain name can be a place in the registry.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Nothing is written unless all values are understood.
fn write(folders: &[String], base: &str, values: Vec<(&str, ConfValue)>, failed: &'static str) -> Done {
    let mut client = ConfClient::connect("settingsctl").map_err(|_| failed)?;
    for folder in folders {
        if client.mkdir(System, folder).is_err()
            && !client.get(System, folder).is_ok_and(|item| item.kind == NodeKind::Directory) {
            return Err(failed);
        }
    }
    // Without this value something new counts as switched on. It stays off until
    // all others are written, and the wanted state comes last.
    let switch = format!("{base}/enabled");
    match client.get(System, &switch) {
        Ok(_) => {}
        Err(ConfError::Remote(why)) if why == "not_found" => {
            client.set(System, &switch, ConfValue::Bool(false)).map_err(|_| failed)?;
        }
        Err(_) => return Err(failed),
    }
    let (last, first): (Vec<_>, Vec<_>) = values.into_iter().partition(|(key, _)| *key == "enabled");
    for (key, value) in first.into_iter().chain(last) {
        client.set(System, &format!("{base}/{key}"), value).map_err(|_| failed)?;
    }
    Ok(())
}

/// Of two values for the same setting only one could be checked.
fn repeated(values: &[(&str, ConfValue)]) -> bool {
    values.iter().enumerate().any(|(i, (key, _))| values[..i].iter().any(|(other, _)| other == key))
}

fn text(value: &str) -> ConfValue {
    ConfValue::String(value.into())
}

fn switch(value: &str, failed: &'static str) -> Result<ConfValue, &'static str> {
    match value {
        "on" => Ok(ConfValue::Bool(true)),
        "off" => Ok(ConfValue::Bool(false)),
        _ => Err(failed),
    }
}

pub fn service(name: &str, words: &[&str]) -> Done {
    if !plain(name) {
        return Err(SERVICE);
    }
    let mut values = Vec::new();
    for word in words {
        values.push(match word.split_once('=').ok_or(SERVICE)? {
            ("exec", "") => return Err("Executable path is required."),
            (key @ ("exec" | "args" | "depends" | "wants" | "after"), value) => (key, text(value)),
            ("timeout", value) => ("startup_timeout_ms", ConfValue::Int(value.parse::<u32>().map_err(|_| SERVICE)? as i64)),
            ("startup", value) => ("enabled", switch(value, SERVICE)?),
            _ => return Err(SERVICE),
        });
    }
    if repeated(&values) {
        return Err(SERVICE);
    }
    values.push(("removed", ConfValue::Bool(false)));
    let base = format!("services/{name}");
    // The fields of a service are in its folder `config`, as `svc` reads them.
    let config = format!("{base}/config");
    write(&[base, config.clone()], &config, values, SERVICE)
}

const SITES: &str = "services/httpd/sites";

/// The kernel decides, as it does for the server.
fn server_reads(folder: &str) -> bool {
    let tid = process::spawn("/System/bin/settingsctl", &format!("settingsctl can-publish {}", quoted(folder)));
    tid != 0 && tid < process::STOPPED && process::waitpid(tid) == 0
}

/// Whether the folder opens with the rights that the server keeps. The list of
/// its files would not tell: it is empty for a folder without access.
pub fn can_publish(folder: &str) -> bool {
    process::give_up_administrator() && fs::chdir(folder) == 0
}

pub fn website(name: &str, words: &[&str]) -> Done {
    if !plain(name) {
        return Err(SITE);
    }
    let base = format!("{SITES}/{name}");
    if words == ["remove"] {
        let mut client = ConfClient::connect("settingsctl").map_err(|_| SITE)?;
        client.del(System, &base).map_err(|_| "The website could not be removed.")?;
        return reload();
    }
    let port = |value: &str| match value.parse::<u16>() {
        Ok(port @ 1..) => Ok(ConfValue::Int(port as i64)),
        _ => Err("Enter a port from 1 to 65535."),
    };
    let mut values = Vec::new();
    let mut rewrites = String::new();
    let mut folder = None;
    for word in words {
        values.push(match word.split_once('=').ok_or(SITE)? {
            ("name", value) if !value.is_empty() => ("name", text(value)),
            ("folder", value) if value.starts_with('/') => {
                folder = Some(value);
                ("root", text(value))
            }
            ("folder", _) => return Err("Enter the full path of the folder."),
            ("index", value) => ("index_csv", text(value)),
            ("port", value) => ("port", port(value)?),
            ("active", value) => ("enabled", switch(value, SITE)?),
            ("rewrite", value) if !value.contains(['\n', '\r']) => {
                rewrites.push_str(&format!("rewrite={value}\n"));
                continue;
            }
            _ => return Err(SITE),
        });
    }
    if repeated(&values) {
        return Err(SITE);
    }
    // Nobody has looked at the stored folder since the site was switched off.
    if words.contains(&"active=on") && folder.is_none() {
        return Err("Enter the full path of the folder.");
    }
    if !words.contains(&"active=off") && folder.is_some_and(|folder| !server_reads(folder)) {
        return Err(PRIVATE);
    }
    values.push(("rewrites_blob", text(&rewrites)));
    write(&["services/httpd".into(), SITES.into(), base.clone()], &base, values, SITE)?;
    reload()
}

/// The server reads its sites again, if it runs. The pipe belongs to it.
fn reload() -> Done {
    let pipe = ipc::pipe_open("httpd");
    if pipe != 0 && pipe != u32::MAX {
        ipc::pipe_write(pipe, b"reload");
    }
    Ok(())
}

/// Now and after each start of the computer
pub fn web_server(state: &str) -> Done {
    let steps = match state {
        "on" => ["enable", "restart"],
        "off" => ["disable", "stop"],
        _ => return Err(SERVER),
    };
    for step in steps {
        let tid = process::spawn("/System/bin/svc", &format!("svc {step} httpd"));
        if tid == 0 || tid >= process::STOPPED || process::waitpid(tid) != 0 {
            return Err(SERVER);
        }
    }
    Ok(())
}
