//! Private stdio provider for a single authorized desktop connection.
#![no_std]
#![no_main]
use alloc::{string::String, vec::Vec};
use anyos_std::{json::Value, process, sys};
use libcontacts::{Contact, Contacts};
use libmcp::{object, string, Server, Tool};
anyos_std::entry!(main);

fn summary(c: &Contact) -> Value {
    object([
        ("id", string(&c.id)),
        ("name", string(&c.display())),
        ("email", string(c.primary_email().unwrap_or(""))),
        ("phone", string(c.primary_phone().unwrap_or(""))),
    ])
}

fn query(session: u32, args: &Value, key: &str) -> Result<String, &'static str> {
    let a = args.as_object().ok_or("Expected object")?;
    let search = key == "query";
    if a.keys().any(|k| k != key && !(search && k == "limit")) {
        return Err("Unexpected field");
    }
    let input = args[key].as_str().ok_or("Missing string")?;
    if input.trim().is_empty() || input.chars().count() > 128 || input.chars().any(char::is_control)
    {
        return Err("Invalid value");
    }
    let limit = match a.get("limit") {
        None => 10,
        Some(x) => x
            .as_i64()
            .filter(|n| (1..=20).contains(n))
            .ok_or("Invalid limit")? as u32,
    };
    if process::desktop_session() != Some(session) {
        return Err("Session changed");
    }
    let mut client = Contacts::connect().map_err(|_| "Address book unavailable")?;
    let result = if search {
        let rows = client
            .search(input, limit)
            .map_err(|_| "Contact lookup failed")?;
        Value::Array(
            rows.iter()
                .take(limit as usize)
                .map(summary)
                .collect::<Vec<_>>(),
        )
    } else {
        summary(&client.get(input).map_err(|_| "Contact unavailable")?)
    };
    let text = result.to_json_string();
    if text.len() > 30000 || process::desktop_session() != Some(session) {
        return Err("Result unavailable");
    }
    Ok(text)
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
            name: "contacts_search",
            description: "Search the address book",
            schema: || descriptor(0),
            call: &|a| query(token, a, "query"),
        },
        Tool {
            name: "contacts_get",
            description: "Read a contact",
            schema: || descriptor(1),
            call: &|a| query(token, a, "id"),
        },
    ];
    libmcp::serve_stdio(Server::new("Contacts", &tools)).is_err() as u32
}

fn descriptor(index: usize) -> Value {
    libmcp::parse(include_str!("../../../apps/contacts/mcp.json")).unwrap()["tools"][index]
        ["inputSchema"]
        .clone()
}
