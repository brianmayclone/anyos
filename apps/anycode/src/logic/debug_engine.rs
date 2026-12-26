//! What the window needs from a debugger. GDB is one, those of extensions are
//! others. They run in the extension host, which sends their state.
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;

use super::gdb::{Breakpoint, Event, Frame, Gdb, Outcome, State, Thread, Variable};
use super::lsp::object;

/// The shown state of a program.
pub struct View {
    pub state: State,
    pub threads: Vec<Thread>,
    pub thread: u32,
    pub frames: Vec<Frame>,
    pub frame: u32,
    pub locals: Vec<Variable>,
    pub watches: Vec<Variable>,
    /// The program ended itself after a failure, as a panic does.
    pub aborted: bool,
    /// An instruction failed, perhaps in a library that was given wrong values.
    pub failed: bool,
    /// The threads are the processors of a machine. Their names are numbers.
    pub machine: bool,
    /// Variables whose change stops the program.
    pub stops: Vec<Stop>,
    /// The debugger can stop when a variable changes.
    pub can_watch: bool,
    /// The variable that has caused this stop.
    pub touched: Option<Touched>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub id: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Touched {
    pub name: String,
    /// The value before and now, if the debugger says so.
    pub values: Option<(String, String)>,
    /// Its function has returned, so nothing watches it any more.
    pub gone: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            state: State::Starting,
            threads: Vec::new(),
            thread: 0,
            frames: Vec::new(),
            frame: 0,
            locals: Vec::new(),
            watches: Vec::new(),
            aborted: false,
            failed: false,
            machine: false,
            stops: Vec::new(),
            can_watch: false,
            touched: None,
        }
    }
}

impl View {
    pub fn is_stopped(&self) -> bool {
        self.state == State::Stopped
    }

    pub fn current_frame(&self) -> Option<&Frame> {
        self.frames.iter().find(|f| f.level == self.frame)
    }

    pub fn variable(&mut self, test: impl Fn(&Variable) -> bool) -> Option<&mut Variable> {
        fn find<'a>(list: &'a mut [Variable], test: &dyn Fn(&Variable) -> bool) -> Option<&'a mut Variable> {
            for variable in list {
                if test(variable) {
                    return Some(variable);
                }
                if let Some(found) = find(&mut variable.children, test) {
                    return Some(found);
                }
            }
            None
        }
        match find(&mut self.locals, &test) {
            Some(found) => Some(found),
            None => find(&mut self.watches, &test),
        }
    }
}

/// Actions return false when they are not possible now.
pub trait Engine {
    fn view(&self) -> &View;
    /// Answers are still to come.
    fn busy(&self) -> bool;
    fn outcome(&self, breakpoint: &Breakpoint) -> Outcome;
    fn set_breakpoints(&mut self, wanted: &[Breakpoint]);
    /// Stop at every exception, not only at those that nothing handles.
    fn set_every_exception(&mut self, on: bool);
    /// Stop when the variable changes. `Event::Refused` if that is impossible.
    fn stop_on_change(&mut self, path: &str) -> bool;
    fn forget_change(&mut self, id: u32);
    fn resume(&mut self) -> bool;
    fn pause(&mut self) -> bool;
    fn step_over(&mut self) -> bool;
    fn step_into(&mut self) -> bool;
    fn step_out(&mut self) -> bool;
    fn run_to(&mut self, path: &str, line: u32) -> bool;
    /// Go on at this line later, without running what is between.
    /// `Event::CannotJump` if that is impossible.
    fn jump_to(&mut self, path: &str, line: u32) -> bool;
    fn select_thread(&mut self, id: u32);
    fn select_frame(&mut self, level: u32);
    fn watch(&mut self, expression: &str);
    fn unwatch(&mut self, expression: &str);
    fn set_open(&mut self, path: &str, open: bool);
    fn assign(&mut self, path: &str, value: &str) -> bool;
    fn peek(&mut self, expression: &str) -> bool;
    fn command(&mut self, text: &str);
    fn finish(&mut self);
    /// Reads what the debugger has written and says what is new.
    fn feed(&mut self, data: &[u8]) -> Vec<Event>;
    /// Bytes for the debugger.
    fn outgoing(&mut self) -> &mut Vec<u8>;

    /// Registers and instructions, only GDB has them.
    fn machine(&self) -> Option<&Gdb> {
        None
    }
    fn machine_mut(&mut self) -> Option<&mut Gdb> {
        None
    }
    fn remote(&mut self) -> Option<&mut Remote> {
        None
    }
}

/// A debugger of an extension.
pub struct Remote {
    view: View,
    /// Messages of other starts are not for this one.
    pub run: u32,
    mount: String,
    placed: Vec<(String, u32, Option<u32>)>,
    /// Functions where the program stops, and whether the debugger can do that.
    functions: Vec<(String, bool)>,
    knows_functions: bool,
    stop: u32,
    events: Vec<Event>,
    /// The host does not know about it yet.
    pub held: bool,
    /// Messages for the host, name and content.
    pub messages: Vec<(&'static str, Value)>,
    unused: Vec<u8>,
}

fn text(value: &Value) -> String {
    String::from(value.as_str().unwrap_or(""))
}

fn number(value: &Value) -> u32 {
    value.as_i64().unwrap_or(0).max(0) as u32
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[][..], |a| &a[..])
}

fn variable(v: &Value) -> Variable {
    let yes = |key: &str| v[key].as_bool() == Some(true);
    Variable {
        name: text(&v["name"]),
        type_name: text(&v["type"]),
        value: text(&v["value"]),
        missing: yes("missing"),
        parts: yes("parts"),
        open: yes("open"),
        changed: yes("changed"),
        children: list(&v["children"]).iter().map(variable).collect(),
        object: String::new(),
        path: text(&v["path"]),
        expression: text(&v["expression"]),
    }
}

/// The reason as the window names it.
fn reason(kind: &str, detail: &str) -> String {
    String::from(match kind {
        "breakpoint" | "function breakpoint" => "Breakpoint",
        "data breakpoint" => "A variable changed",
        "step" | "goto" => "Step",
        "exception" if !detail.is_empty() => detail,
        "exception" => "An exception was thrown",
        _ => "Paused",
    })
}

impl Remote {
    pub fn new(run: u32, mount: &str) -> Self {
        Self {
            view: View::default(),
            run,
            mount: String::from(mount),
            placed: Vec::new(),
            functions: Vec::new(),
            knows_functions: true,
            stop: 0,
            events: Vec::new(),
            held: false,
            messages: Vec::new(),
            unused: Vec::new(),
        }
    }

    /// Breakpoints as the host wants them. It sees only the Linux files.
    pub fn breakpoints(mount: &str, wanted: &[Breakpoint]) -> Value {
        let own = wanted.iter().filter(|b| b.function.is_empty()).filter_map(|b| {
            Some(object(&[
                ("path", b.file_path.strip_prefix(mount)?.into()),
                ("line", b.line.into()),
                ("enabled", Value::Bool(b.enabled)),
                ("condition", b.condition.as_str().into()),
                ("hits", b.hits.into()),
                ("message", b.message.as_str().into()),
            ]))
        });
        Value::Array(own.collect())
    }

    /// Breakpoints at functions, which the host gets apart from the others.
    pub fn functions(wanted: &[Breakpoint]) -> Value {
        let own = wanted.iter().filter(|b| !b.function.is_empty() && b.enabled);
        Value::Array(own.map(|b| object(&[
            ("name", b.function.as_str().into()),
            ("condition", b.condition.as_str().into()),
            ("hits", b.hits.into()),
        ])).collect())
    }

    fn act(&mut self, action: &str, more: &[(&str, Value)]) {
        let mut message = object(&[("run", self.run.into()), ("action", action.into())]);
        for (key, value) in more {
            message.set(key, value.clone());
        }
        self.messages.push(("anycode/debugDo", message));
    }

    fn go(&mut self, action: &str) -> bool {
        self.view.is_stopped() && {
            self.act(action, &[]);
            true
        }
    }

    /// A message of the host about this session.
    pub fn told(&mut self, method: &str, params: &Value) {
        match method {
            "anycode/debug" => self.update(params),
            "anycode/debugOutput" => self.events.push(Event::Console(text(&params["text"]))),
            "anycode/debugValue" => {
                let value = params["value"].as_str().map(String::from);
                self.events.push(Event::Value(text(&params["name"]), value));
            }
            "anycode/debugRefused" => self.events.push(Event::Refused),
            "anycode/debugCannotJump" => self.events.push(Event::CannotJump),
            "anycode/debugEnded" => {
                self.view.state = State::Ended;
                self.events.push(match params["error"].as_str() {
                    Some(error) => Event::Failed(String::from(error)),
                    None => Event::Ended(params["code"].as_i64().map(|c| c as u32)),
                });
            }
            _ => {}
        }
    }

    fn update(&mut self, params: &Value) {
        let before = self.view.state;
        let file = |v: &Value| match v.as_str() {
            Some(path) if !path.is_empty() => format!("{}{path}", self.mount),
            _ => String::new(),
        };
        let frames: Vec<Frame> = list(&params["frames"])
            .iter()
            .map(|f| Frame {
                level: number(&f["level"]),
                function: text(&f["name"]),
                file_path: file(&f["path"]),
                line: number(&f["line"]),
                address: String::new(),
            })
            .collect();
        self.placed = list(&params["placed"])
            .iter()
            .map(|p| (file(&p["path"]), number(&p["line"]), p["at"].as_i64().map(|l| l.max(0) as u32)))
            .collect();
        self.functions = list(&params["functions"]).iter().map(|f| (text(&f["name"]), f["good"].as_bool() == Some(true))).collect();
        self.knows_functions = params["knowsFunctions"].as_bool() != Some(false);
        let thread = number(&params["thread"]);
        self.view = View {
            state: match params["state"].as_str() {
                Some("running") => State::Running,
                Some("stopped") => State::Stopped,
                _ => State::Starting,
            },
            threads: list(&params["threads"])
                .iter()
                .map(|t| Thread { id: number(&t["id"]), name: text(&t["name"]), frame: Frame::default() })
                .collect(),
            thread,
            frames,
            frame: number(&params["frame"]),
            locals: list(&params["locals"]).iter().map(variable).collect(),
            watches: list(&params["watches"]).iter().map(variable).collect(),
            stops: list(&params["changes"])
                .iter()
                .map(|c| Stop { id: number(&c["id"]), name: text(&c["name"]) })
                .collect(),
            can_watch: params["canWatch"].as_bool() == Some(true),
            touched: params["touched"].as_str().map(|name| Touched { name: name.into(), values: None, gone: false }),
            ..View::default()
        };
        let stop = number(&params["stop"]);
        self.events.push(match self.view.state {
            State::Stopped if before != State::Stopped || stop != self.stop => {
                Event::Stopped(reason(params["reason"].as_str().unwrap_or(""), params["text"].as_str().unwrap_or("")))
            }
            State::Running if before != State::Running => Event::Running,
            _ => Event::Changed,
        });
        self.stop = stop;
    }
}

impl Engine for Remote {
    fn view(&self) -> &View {
        &self.view
    }
    fn busy(&self) -> bool {
        false
    }
    fn outcome(&self, breakpoint: &Breakpoint) -> Outcome {
        if !breakpoint.function.is_empty() {
            let good = self.functions.iter().any(|f| f.0 == breakpoint.function && f.1);
            return match (self.knows_functions, good) {
                (false, _) => Outcome::Failed(String::new()),
                (_, true) => Outcome::Set(breakpoint.line),
                _ => Outcome::Waiting,
            };
        }
        let known = self.placed.iter().find(|p| p.0 == breakpoint.file_path && p.1 == breakpoint.line);
        known.and_then(|p| p.2).map_or(Outcome::Waiting, Outcome::Set)
    }
    fn set_breakpoints(&mut self, wanted: &[Breakpoint]) {
        let breakpoints = Self::breakpoints(&self.mount, wanted);
        let functions = Self::functions(wanted);
        self.messages.push(("anycode/debugBreakpoints", object(&[("breakpoints", breakpoints), ("functions", functions)])));
    }
    fn set_every_exception(&mut self, on: bool) {
        self.act("exceptions", &[("open", Value::Bool(on))]);
    }
    fn stop_on_change(&mut self, path: &str) -> bool {
        self.view.is_stopped() && {
            self.act("change", &[("path", path.into())]);
            true
        }
    }
    fn forget_change(&mut self, id: u32) {
        self.view.stops.retain(|s| s.id != id);
        self.act("unchange", &[("id", id.into())]);
    }
    fn resume(&mut self) -> bool {
        self.go("continue")
    }
    fn pause(&mut self) -> bool {
        self.view.state == State::Running && {
            self.act("pause", &[]);
            true
        }
    }
    fn step_over(&mut self) -> bool {
        self.go("next")
    }
    fn step_into(&mut self) -> bool {
        self.go("in")
    }
    fn step_out(&mut self) -> bool {
        self.view.frames.len() > 1 && self.go("out")
    }
    fn run_to(&mut self, path: &str, line: u32) -> bool {
        let Some(path) = path.strip_prefix(self.mount.as_str()).filter(|_| self.view.is_stopped()) else {
            return false;
        };
        let path = path.into();
        self.act("to", &[("path", path), ("line", line.into())]);
        true
    }
    fn jump_to(&mut self, path: &str, line: u32) -> bool {
        let Some(path) = path.strip_prefix(self.mount.as_str()).filter(|_| self.view.is_stopped()) else {
            return false;
        };
        let path = path.into();
        self.act("jump", &[("path", path), ("line", line.into())]);
        true
    }
    fn select_thread(&mut self, id: u32) {
        self.act("thread", &[("id", id.into())]);
    }
    fn select_frame(&mut self, level: u32) {
        if self.view.is_stopped() && self.view.frames.iter().any(|f| f.level == level) {
            self.view.frame = level;
            self.act("frame", &[("id", level.into())]);
        }
    }
    fn watch(&mut self, expression: &str) {
        self.act("watch", &[("text", expression.into())]);
    }
    fn unwatch(&mut self, expression: &str) {
        self.view.watches.retain(|w| w.name != expression);
        self.act("unwatch", &[("text", expression.into())]);
    }
    fn set_open(&mut self, path: &str, open: bool) {
        if let Some(v) = self.view.variable(|v| v.path == path) {
            v.open = open;
        }
        self.act("open", &[("path", path.into()), ("open", Value::Bool(open))]);
    }
    fn assign(&mut self, path: &str, value: &str) -> bool {
        self.view.is_stopped() && {
            self.act("assign", &[("path", path.into()), ("text", value.into())]);
            true
        }
    }
    fn peek(&mut self, expression: &str) -> bool {
        self.view.is_stopped() && {
            self.act("peek", &[("text", expression.into())]);
            true
        }
    }
    fn command(&mut self, text: &str) {
        self.act("command", &[("text", text.into())]);
    }
    fn finish(&mut self) {
        if self.held {
            self.view.state = State::Ended;
            self.events.push(Event::Ended(None));
            return;
        }
        self.act("stop", &[]);
    }
    fn feed(&mut self, _: &[u8]) -> Vec<Event> {
        core::mem::take(&mut self.events)
    }
    fn outgoing(&mut self) -> &mut Vec<u8> {
        &mut self.unused
    }
    fn remote(&mut self) -> Option<&mut Remote> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Value {
        Value::parse(text).unwrap()
    }

    #[test]
    fn the_state_of_the_host_is_shown() {
        let mut remote = Remote::new(3, "/linux");
        remote.told("anycode/debug", &parse(r#"{"state":"running","stop":0}"#));
        assert_eq!(remote.feed(&[]), [Event::Running]);
        assert!(!remote.step_over());
        remote.told("anycode/debug", &parse(
            r#"{"state":"stopped","stop":1,"reason":"breakpoint","thread":1,"threads":[{"id":1,"name":"Main"}],
            "placed":[{"path":"/p/a.py","line":4,"at":5},{"path":"/p/a.py","line":9}],
            "frames":[{"level":0,"name":"run","path":"/p/a.py","line":5},{"level":1,"name":"lib","path":""}],"frame":0,
            "locals":[{"name":"p","path":"p","value":"P","parts":true,"open":true,"expression":"p",
            "children":[{"name":"0","path":"p/0","value":"7","changed":true,"expression":"p[0]"}]}],"watches":[]}"#,
        ));
        assert_eq!(remote.feed(&[]), [Event::Stopped("Breakpoint".into())]);
        assert_eq!(remote.view().frames[0].file_path, "/linux/p/a.py");
        assert_eq!(remote.view().frames[1].file_path, "");
        let child = remote.view.variable(|v| v.path == "p/0").unwrap();
        assert!(child.changed && child.expression == "p[0]");
        let at = |line| Breakpoint { file_path: "/linux/p/a.py".into(), line, enabled: true, ..Default::default() };
        assert_eq!(remote.outcome(&at(4)), Outcome::Set(5));
        assert_eq!(remote.outcome(&at(9)), Outcome::Waiting);
        assert!(remote.step_out() && !remote.run_to("/other/a.py", 1));
        assert_eq!(remote.messages[0].1["action"].as_str(), Some("out"));
        assert_eq!(remote.messages[0].1["run"].as_i64(), Some(3));
        // The same stop with more data, then the next one.
        remote.told("anycode/debug", &parse(r#"{"state":"stopped","stop":1,"reason":"breakpoint"}"#));
        remote.told("anycode/debug", &parse(r#"{"state":"stopped","stop":3,"reason":"exception","text":"ValueError"}"#));
        assert_eq!(remote.feed(&[]), [Event::Changed, Event::Stopped("ValueError".into())]);
        remote.told("anycode/debugEnded", &parse(r#"{"code":3}"#));
        assert_eq!(remote.feed(&[]), [Event::Ended(Some(3))]);
        assert_eq!(remote.view().state, State::Ended);
    }

    #[test]
    fn only_linux_files_have_breakpoints_there() {
        let at = |file: &str| Breakpoint { file_path: file.into(), line: 2, enabled: true, condition: "x > 1".into(), ..Default::default() };
        let sent = Remote::breakpoints("/linux", &[at("/linux/p/a.js"), at("/Users/a.js")]);
        assert_eq!(sent.as_array().unwrap().len(), 1);
        assert_eq!(sent[0]["path"].as_str(), Some("/p/a.js"));
        assert_eq!(sent[0]["condition"].as_str(), Some("x > 1"));
    }
}
