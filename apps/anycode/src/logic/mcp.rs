//! Talks to an MCP server as an assistant would: messages in JSON, one per
//! line. Everything else that the server prints is its log.
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::{Number, Value};

const VERSION: &str = "2025-06-18";
const LOG_LINES: usize = 500;
const LONGEST_LINE: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    Number,
    Integer,
    Switch,
    Choice(Vec<String>),
    /// Lists and objects are typed as JSON.
    Json,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub detail: String,
    pub kind: Kind,
    pub required: bool,
    /// As it is typed in, empty without one.
    pub preset: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub detail: String,
    pub fields: Vec<Field>,
    /// The server says that the tool deletes or overwrites something.
    pub destroys: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Starting,
    Ready,
    Ended,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    pub good: bool,
}

pub struct Session {
    pub state: State,
    pub tools: Vec<Tool>,
    /// Of the last call.
    pub answer: Option<Answer>,
    pub log: Vec<String>,
    /// What waits to be sent.
    pub outgoing: Vec<u8>,
    unread: Vec<u8>,
    last_id: i64,
    listing: Option<i64>,
    calling: Option<i64>,
}

fn object(entries: &[(&str, Value)]) -> Value {
    let mut out = Value::new_object();
    for (name, value) in entries {
        out.set(name, value.clone());
    }
    out
}

fn text(value: &Value) -> String {
    String::from(value.as_str().unwrap_or(""))
}

impl Session {
    pub fn new() -> Self {
        let mut session = Self {
            state: State::Starting,
            tools: Vec::new(),
            answer: None,
            log: Vec::new(),
            outgoing: Vec::new(),
            unread: Vec::new(),
            last_id: 0,
            listing: None,
            calling: None,
        };
        let client = object(&[("name", "anyOS Studio".into()), ("version", "1.0".into())]);
        session.request(
            "initialize",
            object(&[
                ("protocolVersion", VERSION.into()),
                ("capabilities", Value::new_object()),
                ("clientInfo", client),
            ]),
        );
        session
    }

    fn send(&mut self, mut message: Value) {
        message.set("jsonrpc", "2.0".into());
        self.outgoing.extend_from_slice(message.to_json_string().as_bytes());
        self.outgoing.push(b'\n');
    }

    fn request(&mut self, method: &str, params: Value) -> i64 {
        self.last_id += 1;
        self.send(object(&[
            ("id", Value::Number(Number::Int(self.last_id))),
            ("method", method.into()),
            ("params", params),
        ]));
        self.last_id
    }

    pub fn calls(&self) -> bool {
        self.calling.is_some()
    }

    /// Whether the server still names its tools.
    pub fn lists(&self) -> bool {
        self.listing.is_some()
    }

    pub fn call(&mut self, tool: &str, arguments: Value) {
        self.answer = None;
        self.calling = Some(self.request("tools/call", object(&[("name", tool.into()), ("arguments", arguments)])));
    }

    /// True if there is something new to show.
    pub fn receive(&mut self, bytes: &[u8]) -> bool {
        self.unread.extend_from_slice(bytes);
        let mut new = false;
        while let Some(end) = self.unread.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.unread.drain(..=end).collect();
            new |= self.line(String::from_utf8_lossy(&line).trim_end());
        }
        if self.unread.len() > LONGEST_LINE {
            self.unread.clear();
        }
        new
    }

    pub fn ended(&mut self) {
        let rest = core::mem::take(&mut self.unread);
        self.line(String::from_utf8_lossy(&rest).trim_end());
        self.state = State::Ended;
        self.calling = None;
        self.listing = None;
    }

    fn line(&mut self, line: &str) -> bool {
        if line.is_empty() {
            return false;
        }
        let message = line.starts_with('{').then(|| Value::parse(line).ok()).flatten();
        match message.filter(|m| m["jsonrpc"].as_str() == Some("2.0")) {
            Some(message) => self.message(message),
            None => self.note(line),
        }
        true
    }

    fn note(&mut self, line: &str) {
        // The window says itself that the server has ended.
        if line.starts_with("[ERROR]") && line.contains("lxe run: ") && line.contains(" exited with status ") {
            return;
        }
        if self.log.len() >= LOG_LINES {
            self.log.remove(0);
        }
        self.log.push(line.into());
    }

    fn message(&mut self, message: Value) {
        let id = message["id"].as_i64();
        match message["method"].as_str() {
            Some("notifications/tools/list_changed") => return self.list(None),
            Some("notifications/message") => {
                let data = &message["params"]["data"];
                let line = data.as_str().map(String::from).unwrap_or_else(|| data.to_json_string());
                return self.note(&line);
            }
            Some("ping") => return self.send(object(&[("id", message["id"].clone()), ("result", Value::new_object())])),
            Some(_) if !message["id"].is_null() => {
                let error = object(&[("code", Value::Number(Number::Int(-32601))), ("message", "Not supported".into())]);
                return self.send(object(&[("id", message["id"].clone()), ("error", error)]));
            }
            Some(_) => return,
            None => {}
        }
        let (error, result) = (&message["error"], &message["result"]);
        if self.state == State::Starting && id == Some(1) {
            if !error.is_null() {
                self.state = State::Ended;
                return self.note(&text(&error["message"]));
            }
            self.state = State::Ready;
            self.send(object(&[("method", "notifications/initialized".into())]));
            self.list(None);
        } else if id.is_some() && id == self.listing {
            self.listing = None;
            if !error.is_null() {
                return self.note(&text(&error["message"]));
            }
            for tool in result["tools"].as_array().into_iter().flatten() {
                self.tools.push(read_tool(tool));
            }
            if let Some(next) = result["nextCursor"].as_str() {
                self.list(Some(next));
            }
        } else if id.is_some() && id == self.calling {
            self.calling = None;
            self.answer = Some(if error.is_null() {
                read_answer(result)
            } else {
                Answer { text: text(&error["message"]), good: false }
            });
        }
    }

    fn list(&mut self, next: Option<&str>) {
        let params = match next {
            Some(next) => object(&[("cursor", next.into())]),
            None => {
                self.tools.clear();
                Value::new_object()
            }
        };
        self.listing = Some(self.request("tools/list", params));
    }
}

fn read_answer(result: &Value) -> Answer {
    let mut parts: Vec<String> = Vec::new();
    for part in result["content"].as_array().into_iter().flatten() {
        parts.push(match part["type"].as_str() {
            Some("text") => text(&part["text"]),
            Some("image" | "audio") => format!("[{}]", text(&part["mimeType"])),
            _ => part.to_json_string_pretty(),
        });
    }
    if parts.is_empty() && !result["structuredContent"].is_null() {
        parts.push(result["structuredContent"].to_json_string_pretty());
    }
    Answer { text: parts.join("\n"), good: result["isError"].as_bool() != Some(true) }
}

fn read_tool(tool: &Value) -> Tool {
    let schema = &tool["inputSchema"];
    let needed: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
    let mut fields: Vec<Field> = Vec::new();
    if let Some(all) = schema["properties"].as_object() {
        for (name, rule) in all.iter() {
            fields.push(Field {
                name: String::from(name),
                detail: text(&rule["description"]),
                kind: read_kind(rule),
                required: needed.contains(&name),
                preset: match &rule["default"] {
                    Value::Null => String::new(),
                    Value::String(preset) => preset.clone(),
                    other => other.to_json_string(),
                },
            });
        }
    }
    // The order of an object is not kept, that of the needed ones is.
    fields.sort_by_key(|f| needed.iter().position(|n| *n == f.name).unwrap_or(usize::MAX));
    Tool {
        name: text(&tool["name"]),
        detail: text(&tool["description"]),
        fields,
        destroys: tool["annotations"]["destructiveHint"].as_bool() == Some(true),
    }
}

fn read_kind(rule: &Value) -> Kind {
    if let Some(choices) = rule["enum"].as_array() {
        if choices.iter().all(|c| c.as_str().is_some()) {
            return Kind::Choice(choices.iter().map(text).collect());
        }
    }
    // What may also be null has several types.
    if let Some(some) = rule["anyOf"].as_array() {
        if let [one] = some.iter().filter(|r| r["type"].as_str() != Some("null")).collect::<Vec<_>>()[..] {
            return read_kind(one);
        }
    }
    match rule["type"].as_str() {
        Some("string") => Kind::Text,
        Some("number") => Kind::Number,
        Some("integer") => Kind::Integer,
        Some("boolean") => Kind::Switch,
        _ => Kind::Json,
    }
}

/// What was typed as the arguments of a call, or the field that is wrong.
/// Empty fields that are not needed are left out.
pub fn arguments(tool: &Tool, typed: &[String]) -> Result<Value, usize> {
    let mut out = Value::new_object();
    for (i, field) in tool.fields.iter().enumerate() {
        let typed = typed.get(i).map_or("", |t| t.as_str());
        if typed.is_empty() && !(field.required && field.kind == Kind::Text) {
            if field.required {
                return Err(i);
            }
            continue;
        }
        let value = match field.kind {
            Kind::Text | Kind::Choice(_) => typed.into(),
            Kind::Switch => Value::Bool(typed == "true"),
            Kind::Integer => Value::Number(Number::Int(typed.trim().parse().map_err(|_| i)?)),
            Kind::Number => {
                typed.trim().parse::<f64>().ok().filter(|n| n.is_finite()).ok_or(i)?;
                Value::parse(typed.trim()).map_err(|_| i)?
            }
            Kind::Json => Value::parse(typed).map_err(|_| i)?,
        };
        out.set(&field.name, value);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Session {
        let mut s = Session::new();
        s.receive(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{}}}\n");
        s
    }

    const TOOLS: &[u8] = br#"{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"add","description":"Adds","inputSchema":{"type":"object","properties":{"b":{"type":"integer","default":2},"a":{"type":"integer"},"c":{"enum":["x","y"]},"d":{"anyOf":[{"type":"number"},{"type":"null"}],"default":null}},"required":["a"]}}]}}
"#;

    #[test]
    fn a_server_starts_and_lists_its_tools() {
        let mut s = ready();
        assert_eq!(s.state, State::Ready);
        let sent = String::from_utf8(s.outgoing.clone()).unwrap();
        assert_eq!(sent.lines().count(), 3);
        assert!(sent.contains("notifications/initialized") && sent.contains("tools/list"));
        // In two parts, with a line of the log before it.
        s.receive(b"starting up\n");
        s.receive(&TOOLS[..50]);
        assert!(s.tools.is_empty());
        s.receive(&TOOLS[50..]);
        assert_eq!(s.log, ["starting up"]);
        let fields = &s.tools[0].fields;
        assert_eq!((fields[0].name.as_str(), fields[0].required), ("a", true));
        let find = |name: &str| fields.iter().find(|f| f.name == name).unwrap();
        assert_eq!(find("b").preset, "2");
        assert_eq!(find("c").kind, Kind::Choice(["x".into(), "y".into()].into()));
        assert_eq!((&find("d").kind, find("d").preset.as_str()), (&Kind::Number, ""));
    }

    #[test]
    fn typed_values_become_arguments() {
        let mut s = ready();
        s.receive(TOOLS);
        let tool = &s.tools[0];
        let typed = |a: &str, d: &str| -> Vec<String> {
            tool.fields.iter().map(|f| String::from(match f.name.as_str() { "a" => a, "d" => d, _ => "" })).collect()
        };
        let good = arguments(tool, &typed("4", "1.5")).unwrap();
        assert_eq!(good["a"].as_i64(), Some(4));
        assert!(good["b"].is_null());
        assert_eq!(arguments(tool, &typed("", "")).err(), Some(0));
        assert_eq!(arguments(tool, &typed("four", "")).err(), Some(0));
        assert!(arguments(tool, &typed("4", "much")).is_err());
    }

    #[test]
    fn answers_and_failures() {
        let mut s = ready();
        s.receive(TOOLS);
        s.call("add", Value::new_object());
        assert!(s.calls());
        s.receive(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"6\"}],\"isError\":false}}\n");
        assert_eq!(s.answer, Some(Answer { text: "6".into(), good: true }));
        s.call("add", Value::new_object());
        s.receive(b"{\"jsonrpc\":\"2.0\",\"id\":4,\"error\":{\"code\":-1,\"message\":\"no\"}}\n");
        assert_eq!(s.answer, Some(Answer { text: "no".into(), good: false }));
        s.call("add", Value::new_object());
        s.ended();
        assert!(!s.calls() && s.state == State::Ended);
    }

    #[test]
    fn questions_of_the_server_are_answered() {
        let mut s = ready();
        s.outgoing.clear();
        s.receive(b"{\"jsonrpc\":\"2.0\",\"id\":\"p\",\"method\":\"ping\"}\n{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"roots/list\"}\n");
        let sent = String::from_utf8(s.outgoing.clone()).unwrap();
        assert!(sent.contains("\"p\"") && sent.contains("-32601"));
    }
}
