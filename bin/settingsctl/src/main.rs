//! Changes one setting of the computer. Settings runs it as root, after an
//! administrator read the command and agreed. So the command says in plain
//! words what changes, and a wrong word changes nothing.
#![no_std]
#![no_main]

mod services;

use alloc::vec::Vec;
use anyos_std::{args, fs::versions, ipc, net, printing, process, println, sys};
use libconf_schema::{computer, kernel};

anyos_std::entry!(main);

const USAGE: &str = "settingsctl - Change one setting of the computer\n\n\
Usage: settingsctl printer ADDRESS|none\n       \
settingsctl computer-name NAME\n       \
settingsctl file-versions on|off\n       \
settingsctl remote-desktop on|off PORT standard|h264 [USER...]\n       \
settingsctl network ADAPTER dhcp\n       \
settingsctl network ADAPTER static ADDRESS NETMASK GATEWAY DNS\n       \
settingsctl service NAME [exec|args|depends|wants|after|timeout=VALUE...] [startup=on|off]\n       \
settingsctl website NAME [name|folder|index|port|rewrite=VALUE...] [active=on|off]\n       \
settingsctl website NAME remove\n       \
settingsctl web-server on|off";

fn main() -> u32 {
    let mut buf = [0u8; process::ARGS_MAX];
    let words = args::tokenize(process::args(&mut buf).trim());
    let words: Vec<&str> = words.iter().map(|w| w.as_str()).collect();
    let result = match words[..] {
        ["printer", address] => printing::configure(if address == "none" { "" } else { address }),
        ["computer-name", name] => computer_name(name),
        ["file-versions", state] => file_versions(state),
        ["remote-desktop", state, port, codec, ref users @ ..] => remote_desktop(state, port, codec, users),
        ["service", name, ref values @ ..] if !values.is_empty() => services::service(name, values),
        ["website", name, ref values @ ..] if !values.is_empty() => services::website(name, values),
        // Only for `website`: it needs a program that can lose its rights.
        ["can-publish", folder] => return u32::from(!services::can_publish(folder)),
        ["web-server", state] => services::web_server(state),
        ["network", adapter, ref how @ ..] => network(adapter, how),
        _ => {
            println!("{USAGE}");
            return 2;
        }
    };
    match result {
        Ok(()) => 0,
        // Settings shows the line in the language of the user.
        Err(text) => {
            println!("ERROR {text}");
            1
        }
    }
}

fn computer_name(name: &str) -> Result<(), &'static str> {
    const FAILED: &str = "The change could not be saved.";
    if !computer::valid(name) {
        return Err(FAILED);
    }
    let saved = computer::schema("settingsctl");
    let _ = saved.register();
    saved.write_string(computer::NAME, name).map_err(|_| FAILED)?;
    (sys::set_hostname(name) == 0).then_some(()).ok_or(FAILED)
}

/// Without new ones, the earlier versions that exist stay until they are old or
/// somebody needs the space.
fn file_versions(state: &str) -> Result<(), &'static str> {
    const FAILED: &str = "The change could not be saved.";
    let enabled = match state {
        "on" => true,
        "off" => false,
        _ => return Err(FAILED),
    };
    let saved = kernel::schema("settingsctl");
    let _ = saved.register();
    let before = saved.read_bool(kernel::VERSIONS).ok_or(FAILED)?;
    saved.write_bool(kernel::VERSIONS, enabled).map_err(|_| FAILED)?;
    let (merge_seconds, largest_file) = kernel::version_limits(&saved);
    versions::configure(&versions::Settings { enabled, merge_seconds, largest_file }).map_err(|_| {
        let _ = saved.write_bool(kernel::VERSIONS, before);
        "This disk cannot keep earlier versions of files."
    })
}

fn remote_desktop(state: &str, port: &str, codec: &str, users: &[&str]) -> Result<(), &'static str> {
    let enabled = choice(state, "on", "off")?;
    let software_avc = choice(codec, "h264", "standard")?;
    let port = librdp_config::parse_port(port).ok_or("Enter a port from 1 to 65535.")?;
    let known = librdp_config::local_users();
    let users = users.iter().map(|name| known.iter().find(|(_, n)| n == name).cloned()).collect::<Option<Vec<_>>>();
    let users = users.ok_or("Could not save remote access settings.")?;
    if !librdp_config::save(&librdp_config::Policy { enabled, port, software_avc, users }) {
        return Err("Could not save remote access settings.");
    }
    const REQUEST: &[u8] = b"reload\n";
    // Named pipes belong to the daemon. Closing one here would destroy it.
    let pipe = ipc::pipe_open("rdpd");
    let told = pipe != 0 && pipe != u32::MAX && ipc::pipe_write(pipe, REQUEST) == REQUEST.len() as u32;
    told.then_some(()).ok_or("Saved. The RDP service could not be notified.")
}

fn choice(word: &str, yes: &str, no: &str) -> Result<bool, &'static str> {
    if word == yes {
        Ok(true)
    } else if word == no {
        Ok(false)
    } else {
        Err("Could not save remote access settings.")
    }
}

const FAILED: &str = "The network settings could not be saved.";

fn network(adapter: &str, how: &[&str]) -> Result<(), &'static str> {
    const ENTRY: usize = net::INTERFACE_ENTRY;
    if adapter.is_empty() || adapter.len() > 16 {
        return Err(FAILED);
    }
    let mut entry = [0u8; ENTRY];
    entry[1] = adapter.len() as u8;
    entry[2..2 + adapter.len()].copy_from_slice(adapter.as_bytes());
    match how {
        ["dhcp"] => {}
        ["static", rest @ ..] if rest.len() == 4 => {
            entry[0] = 1;
            for (place, text) in rest.iter().enumerate() {
                let address = text.parse::<core::net::Ipv4Addr>().map_err(|_| "Enter complete IP addresses.")?.octets();
                // A network may be without a gateway or DNS server.
                if place < 2 && address == [0; 4] {
                    return Err("Enter complete IP addresses.");
                }
                entry[18 + place * 4..][..4].copy_from_slice(&address);
            }
        }
        _ => return Err(FAILED),
    }
    // Replace only the entry of this adapter.
    let mut table = [0u8; 1024];
    let count = (net::get_interfaces(&mut table) as usize).min(8);
    let place = net::interface_place(&table, count, adapter).unwrap_or(count);
    if place >= table.len() / ENTRY {
        return Err(FAILED);
    }
    table[place * ENTRY..][..ENTRY].copy_from_slice(&entry);
    let count = count.max(place + 1);
    let mut request = [0u8; 4 + 1024];
    request[..4].copy_from_slice(&(count as u32).to_le_bytes());
    request[4..].copy_from_slice(&table);
    (net::set_interfaces(&request) == 0).then_some(()).ok_or(FAILED)
}
