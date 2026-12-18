// SPDX-License-Identifier: MIT
//! Private anyMail adapter. Only local account metadata and cached inbox
//! previews are accessible. No network, password or keyring operations.
#![no_std]
#![no_main]

use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, json::Value, process, sys};
use libconf_schema::{ConfClient, RegistryScope::User};
use libmcp::{object, string, Server, Tool};
mod address;
#[allow(dead_code)]
#[path = "../../../apps/anymail/src/mail/rfc2822.rs"]
mod rfc2822;
#[path = "../../../apps/anymail/src/storage/schema.rs"]
mod storage;
use storage::schema;
anyos_std::entry!(main);

type Result<T> = core::result::Result<T, &'static str>;

fn session(token: u32) -> Result<()> {
    if process::desktop_session() != Some(token) {
        return Err("Desktop session changed");
    }
    Ok(())
}

fn count() -> Result<usize> {
    schema()
        .read_i64("config/accounts_count")
        .filter(|n| (0..=64).contains(n))
        .map(|n| n as usize)
        .ok_or("Account metadata unavailable")
}

fn field(i: usize, k: &str) -> Result<String> {
    schema()
        .read_string(&format!("config/accounts/{i}/{k}"))
        .ok_or("Incomplete profile")
}

fn base_dir() -> Result<String> {
    if let Some(path) = schema()
        .read_external_ref("state/mail_store_ref")
        .filter(|p| !p.is_empty())
    {
        return Ok(path);
    }
    let mut buf = [0; 256];
    let len = anyos_std::env::get("HOME", &mut buf) as usize;
    let home = buf
        .get(..len)
        .and_then(|b| core::str::from_utf8(b).ok())
        .filter(|p| p.starts_with('/'))
        .ok_or("Home unavailable")?;
    Ok(format!("{home}/.anymail"))
}

fn account(token: u32, args: &Value, create: bool) -> Result<String> {
    session(token)?;
    let email = args["email"]
        .as_str()
        .filter(|s| address::valid(s))
        .ok_or("Expected email")?;
    if args.as_object().is_none_or(|a| a.len() != 1) {
        return Err("Unexpected field");
    }
    let s = schema();
    s.register().map_err(|_| "Mail configuration unavailable")?;
    let n = count()?;
    let mut found = None;
    let hash = anyos_std::crypto::md5_hex(email.as_bytes());
    let id = core::str::from_utf8(&hash[..8]).map_err(|_| "Invalid ID")?;
    for i in 0..n {
        if field(i, "email")?.eq_ignore_ascii_case(email) {
            if field(i, "incoming_protocol")? != "local" {
                return Err("Address already used by an online account");
            }
            found = Some(i);
            break;
        }
        if field(i, "id")? == id {
            return Err("Account ID already used");
        }
    }
    if found.is_none() {
        if !create || n == 64 {
            return Err("No matching local profile or account limit reached");
        }
        let version = s
            .read_i64("config/accounts_schema_version")
            .ok_or("Unknown account format")?;
        if version == 0 {
            let legacy = format!("{}/accounts.json", base_dir()?);
            if n != 0
                || fs::stat(&legacy, &mut [0; 7]) == 0
                || s.read_string("config/accounts_json")
                    .is_some_and(|x| !x.is_empty())
            {
                return Err("Open anyMail to migrate existing accounts first");
            }
        } else if version != 1 {
            return Err("Unsupported account format");
        }
        // Append only. Never save a stale MailConfig over other profiles or
        // access their secrets. Publish the new count after the fields exist.
        session(token)?;
        let mut client = ConfClient::connect("anymail").map_err(|_| "Configuration unavailable")?;
        let prefix = format!("config/accounts/{n}");
        let directory = s.full_path(&prefix);
        if client.get(User, &directory).is_ok() {
            return Err("Account slot already in use");
        }
        client
            .mkdir(User, &directory)
            .map_err(|_| "Could not reserve account slot")?;
        for (k, v) in [
            ("incoming_protocol", "local"),
            ("id", id),
            ("display_name", email),
            ("email", email),
        ] {
            s.write_string(&format!("{prefix}/{k}"), v)
                .map_err(|_| "Could not write account")?;
        }
        session(token)?;
        if count()? != n || field(n, "email")? != email || field(n, "incoming_protocol")? != "local"
        {
            return Err("Account changed");
        }
        if version == 0 {
            s.write_i64("config/accounts_schema_version", 1)
                .map_err(|_| "Cannot publish schema")?;
        }
        s.write_i64("config/accounts_count", (n + 1) as i64)
            .map_err(|_| "Cannot publish account")?;
        if count()? != n + 1 {
            return Err("Account not saved");
        }
    }
    session(token)?;
    if !create {
        let tid = process::launch_app_quiet_args(
            "/Applications/anyMail.app",
            &format!("anyMail --show-local {}", found.ok_or("Account missing")?),
        );
        if tid == 0 || tid >= 0x80000000 {
            return Err("Cannot launch anyMail");
        }
    }
    Ok(object([
        ("email", string(email)),
        ("local", true.into()),
        (
            if create { "created" } else { "opened" },
            (!create || found.is_none()).into(),
        ),
    ])
    .to_json_string())
}

fn recent(token: u32, args: &Value) -> Result<String> {
    session(token)?;
    if args.as_object().is_none_or(|a| a.len() != 1) {
        return Err("Unexpected field");
    }
    let limit = args["limit"]
        .as_i64()
        .filter(|n| (1..=20).contains(n))
        .ok_or("Invalid limit")? as usize;
    let base = base_dir()?;
    let mut messages = Vec::new();
    if !libdb_client::init() {
        return Err("Cache unavailable");
    }
    for i in 0..count()? {
        session(token)?;
        let id = field(i, "id")?;
        if id.len() != 8 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let path = format!("{base}/accounts/{id}/mailindex.db");
        let mut stat = [0; 7];
        if fs::lstat(&path, &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 {
            continue;
        }
        let db = libdb_client::Database::open(&path).ok_or("Cannot read cache")?;
        let rows=db.query(&format!("SELECT uid, subject, from_addr, date FROM msg_head WHERE folder = 'INBOX' ORDER BY uid DESC LIMIT {limit}")).map_err(|_|"Cannot read inbox")?;
        for row in 0..rows.row_count() {
            let Some(uid) = rows.get_int(row, 0) else {
                continue;
            };
            let text = |col| {
                rows.get_text(row, col)
                    .unwrap_or_default()
                    .chars()
                    .take(128)
                    .collect::<String>()
            };
            let date = text(3);
            let meta = db
                .query(&format!(
                    "SELECT preview FROM msg_meta WHERE folder = 'INBOX' AND uid = {uid} LIMIT 1"
                ))
                .map_err(|_| "Cannot read preview")?;
            let body = meta
                .get_text(0, 0)
                .unwrap_or_default()
                .chars()
                .take(512)
                .collect::<String>();
            messages.push((
                rfc2822::sort_key(&date),
                object([
                    ("subject", string(&text(1))),
                    ("from", string(&text(2))),
                    ("date", string(&date)),
                    ("body", string(&body)),
                ]),
            ));
        }
        messages.sort_by(|a, b| b.0.cmp(&a.0));
        messages.truncate(limit);
    }
    session(token)?;
    let reply = Value::Array(messages.into_iter().map(|(_, m)| m).collect()).to_json_string();
    if reply.len() > 30000 {
        return Err("Use a smaller limit");
    }
    Ok(reply)
}

fn descriptor(i: usize) -> Value {
    libmcp::parse(include_str!("../../../apps/anymail/mcp.json")).unwrap()["tools"][i]
        ["inputSchema"]
        .clone()
}

fn main() -> u32 {
    if sys::sysinfo(10, &mut []) != 1 {
        return 1;
    }
    let Some(token) = process::desktop_session().filter(|t| *t as u16 == process::getuid()) else {
        return 1;
    };
    let tools = [
        Tool {
            name: "mail_create_local",
            description: "Add a storage-only account",
            schema: || descriptor(0),
            call: &|a| account(token, a, true),
        },
        Tool {
            name: "mail_show_account",
            description: "Open a stored local profile",
            schema: || descriptor(1),
            call: &|a| account(token, a, false),
        },
        Tool {
            name: "mail_recent",
            description: "Read untrusted cached inbox previews",
            schema: || descriptor(2),
            call: &|a| recent(token, a),
        },
    ];
    libmcp::serve_stdio(Server::new("Mail", &tools)).is_err() as u32
}
