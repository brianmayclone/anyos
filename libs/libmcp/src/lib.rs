//! MCP stdio tool server. One Server per peer, one JSON-RPC message per line.
//! Tools are explicit capabilities of the embedding app. No global command runner.
#![no_std]
extern crate alloc;
use alloc::{string::String, vec, vec::Vec};
use anyos_std::json::{Number, Value};

pub fn string(s: &str) -> Value {
    Value::String(s.into())
}
pub fn int(n: i64) -> Value {
    Value::Number(Number::Int(n))
}
pub fn object<const N: usize>(entries: [(&str, Value); N]) -> Value {
    let mut obj = Value::new_object();
    for (name, value) in entries {
        obj.set(name, value);
    }
    obj
}

/// Bound recursion before passing untrusted input to the stdlib JSON parser.
pub fn parse(input: &str) -> Option<Value> {
    let (mut depth, mut quoted, mut escape) = (0u32, false, false);
    for c in input.bytes() {
        if escape {
            escape = false;
            continue;
        }
        match c {
            b'\\' if quoted => escape = true,
            b'"' => quoted = !quoted,
            b'[' | b'{' if !quoted => {
                depth += 1;
                if depth > 32 {
                    return None;
                }
            }
            b']' | b'}' if !quoted => depth = depth.checked_sub(1)?,
            _ => (),
        }
    }
    if depth != 0 || quoted {
        return None;
    }
    Value::parse(input).ok()
}

/// Tool callbacks may borrow a model, cache, or other application state.
#[derive(Clone, Copy)]
pub struct Tool<'a> {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    /// Handler validates arguments against its own schema.
    pub call: &'a dyn Fn(&Value) -> Result<String, &'static str>,
}

pub fn no_arguments() -> Value {
    object([
        ("type", string("object")),
        ("properties", Value::new_object()),
        ("additionalProperties", Value::Bool(false)),
    ])
}

pub const VERSION: &str = "2025-11-25";
pub const MAX_LINE: usize = 64 * 1024;
#[derive(PartialEq)]
enum State {
    New,
    Negotiating,
    Ready,
}
/// Optional, connection-scoped handlers. Metadata discovery must not start providers.
pub trait Registry {
    fn list(&self) -> Vec<Value>;
    fn call(&self, name: &str, args: &Value) -> Option<Result<String, &'static str>>;
}

pub struct Server<'a> {
    registry: Option<&'a dyn Registry>,
    name: &'a str,
    tools: &'a [Tool<'a>],
    state: State,
    line: Vec<u8>,
    oversized: bool,
}

fn error(id: Value, code: i64, msg: &str) -> Value {
    object([
        ("jsonrpc", string("2.0")),
        ("id", id),
        (
            "error",
            object([("code", int(code)), ("message", string(msg))]),
        ),
    ])
}
impl<'a> Server<'a> {
    pub fn new(name: &'a str, tools: &'a [Tool<'a>]) -> Self {
        Self {
            registry: None,
            name,
            tools,
            state: State::New,
            line: Vec::new(),
            oversized: false,
        }
    }
    pub fn with_registry(mut self, registry: &'a dyn Registry) -> Self {
        self.registry = Some(registry);
        self
    }
    pub fn list(&self) -> Value {
        Value::Array(
            self.tools
                .iter()
                .map(|t| {
                    object([
                        ("name", string(t.name)),
                        ("description", string(t.description)),
                        ("inputSchema", (t.schema)()),
                    ])
                })
                .chain(
                    self.registry
                        .into_iter()
                        .flat_map(|r| r.list())
                        .filter(|item| {
                            !self
                                .tools
                                .iter()
                                .any(|t| Some(t.name) == item["name"].as_str())
                        }),
                )
                .collect(),
        )
    }
    pub fn dispatch(&mut self, req: Value) -> Option<Value> {
        let id = req["id"].clone();
        let method = req["method"].as_str().unwrap_or("");
        if req["jsonrpc"].as_str() != Some("2.0") || method.is_empty() {
            return Some(error(Value::Null, -32600, "Invalid request"));
        }
        if !req.as_object()?.contains_key("id") {
            if method == "notifications/initialized" && self.state == State::Negotiating {
                self.state = State::Ready;
            }
            return None;
        }
        if !(id.is_string() || matches!(id, Value::Number(Number::Int(_)))) {
            return Some(error(Value::Null, -32600, "Invalid request id"));
        }
        let params = &req["params"];
        if req.as_object()?.contains_key("params") && !params.is_object() {
            return Some(error(id, -32602, "Invalid params"));
        }
        let result = match method {
            "ping" => Value::new_object(),
            "initialize" if self.state == State::New => {
                if !params["protocolVersion"].is_string()
                    || !params["capabilities"].is_object()
                    || !params["clientInfo"]["name"].is_string()
                    || !params["clientInfo"]["version"].is_string()
                {
                    return Some(error(id, -32602, "Invalid initialization"));
                }
                self.state = State::Negotiating;
                object([
                    ("protocolVersion", string(VERSION)),
                    (
                        "serverInfo",
                        object([
                            ("name", string(self.name)),
                            ("version", string(env!("CARGO_PKG_VERSION"))),
                        ]),
                    ),
                    (
                        "capabilities",
                        object([("tools", object([("listChanged", Value::Bool(false))]))]),
                    ),
                ])
            }
            "initialize" => return Some(error(id, -32600, "Already initialized")),
            _ if self.state != State::Ready => return Some(error(id, -32002, "Not initialized")),
            "tools/list" => object([("tools", self.list())]),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let empty = Value::new_object();
                let args = params.as_object()?.get("arguments").unwrap_or(&empty);
                if !args.is_object() {
                    return Some(error(id, -32602, "Invalid arguments"));
                }
                let result = if let Some(t) = self.tools.iter().find(|t| t.name == name) {
                    (t.call)(args)
                } else if let Some(result) = self.registry.and_then(|r| r.call(name, args)) {
                    result
                } else {
                    return Some(error(id, -32602, "Unknown tool"));
                };
                let failed = result.is_err();
                let text = result.unwrap_or_else(String::from);
                object([
                    (
                        "content",
                        Value::Array(vec![object([
                            ("type", string("text")),
                            ("text", Value::String(text)),
                        ])]),
                    ),
                    ("isError", Value::Bool(failed)),
                ])
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(object([
            ("jsonrpc", string("2.0")),
            ("id", id),
            ("result", result),
        ]))
    }
    /// Accept partial reads and multiple frames. Oversized messages are discarded
    /// through LF so no suffix can be mistaken for a second request.
    pub fn feed(&mut self, bytes: &[u8], mut reply: impl FnMut(&[u8])) {
        for &c in bytes {
            if c != b'\n' {
                if self.line.len() >= MAX_LINE {
                    self.oversized = true;
                } else {
                    self.line.push(c)
                }
                continue;
            }
            let request = if self.oversized {
                None
            } else {
                core::str::from_utf8(&self.line).ok().and_then(parse)
            };
            self.line.clear();
            self.oversized = false;
            let response = match request {
                Some(req) => self.dispatch(req),
                None => Some(error(Value::Null, -32700, "Parse error")),
            };
            if let Some(value) = response {
                let mut out = value.to_json_string();
                out.push('\n');
                reply(out.as_bytes());
            }
        }
    }
}

#[cfg(not(feature = "host"))]
pub fn serve_stdio(mut server: Server<'_>) -> Result<(), &'static str> {
    use anyos_std::fs;

    let mut buf = [0u8; 4096];
    loop {
        let n = fs::read(0, &mut buf);
        if n == 0 || n == u32::MAX {
            return Ok(());
        }
        let mut failed = false;
        server.feed(buf.get(..n as usize).ok_or("stdin failed")?, |mut data| {
            while !data.is_empty() {
                let n = fs::write(1, data) as usize;
                if n == 0 || n > data.len() {
                    failed = true;
                    break;
                }
                data = &data[n..];
            }
        });
        if failed {
            return Err("stdout failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn application_routes_are_lazy_and_cannot_replace_builtins() {
        struct Apps(core::cell::Cell<u32>);
        impl Registry for Apps {
            fn list(&self) -> Vec<Value> {
                vec![
                    object([("name", string("clock"))]),
                    object([("name", string("contacts_search"))]),
                ]
            }
            fn call(&self, name: &str, _: &Value) -> Option<Result<String, &'static str>> {
                if name != "contacts_search" {
                    return None;
                }
                self.0.set(self.0.get() + 1);
                Some(Ok("[]".into()))
            }
        }
        let apps = Apps(core::cell::Cell::new(0));
        let tools = [Tool {
            name: "clock",
            description: "Time",
            schema: no_arguments,
            call: &|_| Ok("clock".into()),
        }];
        let mut server = Server::new("test", &tools).with_registry(&apps);
        assert_eq!(server.list().as_array().unwrap().len(), 2);
        let request = |name| {
            object([
                ("jsonrpc", string("2.0")),
                ("id", int(1)),
                ("method", string("tools/call")),
                ("params", object([("name", string(name))])),
            ])
        };
        assert_eq!(
            server.dispatch(request("contacts_search")).unwrap()["error"]["code"].as_i64(),
            Some(-32002)
        );
        server.state = State::Ready;
        assert_eq!(
            server.dispatch(request("clock")).unwrap()["result"]["content"][0]["text"].as_str(),
            Some("clock")
        );
        assert_eq!(apps.0.get(), 0);
        assert_eq!(
            server.dispatch(request("contacts_search")).unwrap()["result"]["content"][0]["text"]
                .as_str(),
            Some("[]")
        );
        assert_eq!(apps.0.get(), 1);
    }
    #[test]
    fn fragmented_and_batched() {
        let tools = [Tool {
            name: "clock",
            description: "Time",
            schema: no_arguments,
            call: &|_| Ok("12\n34".into()),
        }];
        let mut s = Server::new("test", &tools);
        let mut replies = Vec::new();
        let mut send = |data: &[u8]| {
            s.feed(data, |buf| {
                replies.push(parse(core::str::from_utf8(buf).unwrap()).unwrap())
            })
        };
        let init=br#"{"jsonrpc":"2.0","id":0,"method":"tools/list"}
{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"unknown","capabilities":{},"clientInfo":{"name":"x","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":1,"method":"tools/list"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"clock"}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"shell"}}
"#;
        for chunk in init.chunks(37) {
            send(chunk);
        }
        send(&vec![b'a'; MAX_LINE + 1]);
        send(b"\n{bad}\n{\"id\":42,\"jsonrpc\":\"2.0\",\"method\":\"ping\"}\n");
        assert_eq!(replies.len(), 8);
        assert_eq!(replies[0]["error"]["code"].as_i64(), Some(-32002));
        assert_eq!(
            replies[1]["result"]["protocolVersion"].as_str(),
            Some(VERSION)
        );
        assert_eq!(
            replies[2]["result"]["tools"][0]["name"].as_str(),
            Some("clock")
        );
        assert_eq!(
            replies[3]["result"]["content"][0]["text"].as_str(),
            Some("12\n34")
        );
        assert_eq!(replies[4]["error"]["code"].as_i64(), Some(-32602));
        for r in &replies[5..7] {
            assert_eq!(r["error"]["code"].as_i64(), Some(-32700))
        }
        assert_eq!(replies[7]["id"].as_i64(), Some(42));
    }
}

#[cfg(not(feature = "host"))]
mod client;
#[cfg(not(feature = "host"))]
pub use client::Client;
