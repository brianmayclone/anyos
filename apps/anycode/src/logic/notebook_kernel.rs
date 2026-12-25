//! Talks to `anycode_notebook.py`, which runs the cells of a notebook.
use alloc::{collections::VecDeque, string::String, vec::Vec};
use anyos_std::json::Value;

/// Longer lines are not from our script.
const LONGEST: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Off,
    Starting,
    Ready,
    Ended,
}

#[derive(Debug)]
pub enum Event {
    Ready,
    Started(u32),
    Output(u32, Value, Option<String>),
    Update(String, Value),
    Clear(u32, bool),
    /// The program waits for a line of text.
    Ask { cell: u32, prompt: String, secret: bool },
    Done { cell: u32, count: i64, good: bool },
    Matches { from: usize, list: Vec<String> },
}

pub struct Kernel {
    pub state: State,
    pub version: String,
    pub outgoing: Vec<u8>,
    rest: Vec<u8>,
    /// The cell that runs and the number of its order.
    running: Option<(u32, i64)>,
    waiting: VecDeque<(u32, String)>,
    number: i64,
    completing: i64,
}

impl Kernel {
    pub fn new() -> Self {
        Self {
            state: State::Off,
            version: String::new(),
            outgoing: Vec::new(),
            rest: Vec::new(),
            running: None,
            waiting: VecDeque::new(),
            number: 0,
            completing: 0,
        }
    }

    pub fn starts(&mut self, folder: &str) {
        let waiting = core::mem::take(&mut self.waiting);
        *self = Self { state: State::Starting, waiting, ..Self::new() };
        self.send(&[("folder", folder.into())]);
    }

    /// The process is gone.
    pub fn ended(&mut self) {
        self.state = State::Ended;
        self.running = None;
        self.waiting.clear();
        self.outgoing.clear();
    }

    fn send(&mut self, entries: &[(&str, Value)]) {
        let mut message = Value::new_object();
        for (key, value) in entries {
            message.set(key, value.clone());
        }
        self.outgoing.extend_from_slice(message.to_json_string().as_bytes());
        self.outgoing.push(b'\n');
    }

    /// Cells run one after the other. One that waits runs with its new code.
    pub fn run(&mut self, cell: u32, code: &str) {
        match self.waiting.iter_mut().find(|w| w.0 == cell) {
            Some(waiting) => waiting.1 = code.into(),
            None => self.waiting.push_back((cell, code.into())),
        }
        self.next();
    }

    fn next(&mut self) {
        if self.state != State::Ready || self.running.is_some() {
            return;
        }
        if let Some((cell, code)) = self.waiting.pop_front() {
            self.number += 1;
            self.running = Some((cell, self.number));
            self.send(&[("run", self.number.into()), ("code", code.as_str().into())]);
        }
    }

    pub fn running(&self) -> Option<u32> {
        self.running.map(|r| r.0)
    }

    pub fn waits(&self, cell: u32) -> bool {
        self.waiting.iter().any(|w| w.0 == cell)
    }

    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.waiting.is_empty()
    }

    pub fn interrupt(&mut self) {
        self.waiting.clear();
        if self.running.is_some() {
            self.send(&[("interrupt", true.into())]);
        }
    }

    pub fn forget(&mut self, cell: u32) {
        self.waiting.retain(|w| w.0 != cell);
    }

    pub fn answer(&mut self, text: &str) {
        self.send(&[("input", text.into())]);
    }

    /// `at` counts characters.
    pub fn complete(&mut self, code: &str, at: usize) {
        if self.state == State::Ready && self.running.is_none() {
            self.number += 1;
            self.completing = self.number;
            self.send(&[("complete", self.number.into()), ("code", code.into()), ("at", (at as i64).into())]);
        }
    }

    pub fn receive(&mut self, data: &[u8]) -> Vec<Event> {
        self.rest.extend_from_slice(data);
        let mut events = Vec::new();
        let mut from = 0;
        while let Some(length) = self.rest[from..].iter().position(|b| *b == b'\n') {
            let message = core::str::from_utf8(&self.rest[from..from + length]).ok().and_then(|line| Value::parse(line).ok());
            from += length + 1;
            if let Some(message) = message {
                self.take(&message, &mut events);
            }
        }
        self.rest.drain(..from);
        if self.rest.len() > LONGEST {
            self.rest.clear();
        }
        events
    }

    fn take(&mut self, message: &Value, events: &mut Vec<Event>) {
        if let Some(version) = message["ready"].as_str() {
            self.version = version.into();
            self.state = State::Ready;
            events.push(Event::Ready);
            return self.next();
        }
        let Some(id) = message["id"].as_i64() else { return };
        if let Some(list) = message["matches"].as_array() {
            // Only the newest question counts.
            if id == self.completing {
                let list = list.iter().filter_map(Value::as_str).map(String::from).collect();
                events.push(Event::Matches { from: message["from"].as_i64().unwrap_or(0).max(0) as usize, list });
            }
            return;
        }
        let Some((cell, _)) = self.running.filter(|r| r.1 == id) else { return };
        if message["started"].as_bool() == Some(true) {
            events.push(Event::Started(cell));
        } else if let Some(wait) = message["clear"].as_bool() {
            events.push(Event::Clear(cell, wait));
        } else if let Some(prompt) = message["ask"].as_str() {
            events.push(Event::Ask { cell, prompt: prompt.into(), secret: message["secret"].as_bool() == Some(true) });
        } else if let Some(name) = message["update"].as_str() {
            events.push(Event::Update(name.into(), message["output"].clone()));
        } else if message["output"].is_object() {
            events.push(Event::Output(cell, message["output"].clone(), message["name"].as_str().map(String::from)));
        } else if let Some(count) = message["done"].as_i64() {
            let good = message["good"].as_bool() == Some(true);
            self.running = None;
            if !good {
                // What follows usually needs what has failed.
                self.waiting.clear();
            }
            events.push(Event::Done { cell, count, good });
            self.next();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(kernel: &mut Kernel) -> String {
        String::from_utf8(core::mem::take(&mut kernel.outgoing)).unwrap()
    }

    fn ready() -> Kernel {
        let mut kernel = Kernel::new();
        kernel.starts("/home/a b");
        assert_eq!(sent(&mut kernel), "{\"folder\":\"/home/a b\"}\n");
        kernel
    }

    #[test]
    fn cells_run_one_after_the_other() {
        let mut kernel = ready();
        kernel.run(5, "old");
        kernel.run(6, "b");
        kernel.run(5, "a");
        assert!(sent(&mut kernel).is_empty() && kernel.waits(5));
        // Lines arrive in pieces.
        assert!(kernel.receive(b"{\"ready\": \"3.1").is_empty());
        assert!(matches!(kernel.receive(b"1.2\"}\n")[..], [Event::Ready]));
        assert_eq!((sent(&mut kernel).as_str(), kernel.running(), kernel.version.as_str()), ("{\"run\":1,\"code\":\"a\"}\n", Some(5), "3.11.2"));
        let events = kernel.receive(b"{\"id\":1,\"started\":true}\nnoise\n{\"id\":1,\"output\":{\"text\":\"x\"}}\n{\"id\":1,\"done\":4,\"good\":true}\n");
        assert!(matches!(events[..], [Event::Started(5), Event::Output(5, _, None), Event::Done { cell: 5, count: 4, good: true }]));
        assert_eq!((sent(&mut kernel).as_str(), kernel.running()), ("{\"run\":2,\"code\":\"b\"}\n", Some(6)));
        // Late messages of the first cell are of no interest.
        assert!(kernel.receive(b"{\"id\":1,\"output\":{}}\n").is_empty());
    }

    #[test]
    fn a_failure_ends_the_rest() {
        let mut kernel = ready();
        kernel.receive(b"{\"ready\":\"3\"}\n");
        kernel.run(1, "a");
        kernel.run(2, "b");
        sent(&mut kernel);
        kernel.receive(b"{\"id\":1,\"done\":1,\"good\":false}\n");
        assert!(!kernel.busy() && sent(&mut kernel).is_empty());
        kernel.interrupt();
        assert!(sent(&mut kernel).is_empty());
        kernel.run(1, "a");
        kernel.run(2, "b");
        sent(&mut kernel);
        kernel.interrupt();
        assert_eq!(sent(&mut kernel), "{\"interrupt\":true}\n");
        assert!(kernel.busy() && !kernel.waits(2));
        kernel.ended();
        assert!(!kernel.busy() && kernel.state == State::Ended);
    }

    #[test]
    fn questions_and_suggestions() {
        let mut kernel = ready();
        kernel.receive(b"{\"ready\":\"3\"}\n");
        kernel.complete("a.b", 3);
        kernel.complete("a.bc", 4);
        assert!(kernel.receive(b"{\"id\":1,\"matches\":[\"x\"],\"from\":0}\n").is_empty());
        assert!(matches!(&kernel.receive(b"{\"id\":2,\"matches\":[\"a.bcd\"],\"from\":0}\n")[..], [Event::Matches { from: 0, list }] if list[0] == "a.bcd"));
        kernel.run(3, "input()");
        sent(&mut kernel);
        kernel.complete("a", 1);
        assert!(sent(&mut kernel).is_empty());
        let events = kernel.receive(b"{\"id\":3,\"ask\":\"Name\",\"secret\":true}\n{\"id\":3,\"clear\":true}\n{\"id\":3,\"update\":\"n\",\"output\":{}}\n");
        assert!(matches!(&events[..], [Event::Ask { cell: 3, secret: true, .. }, Event::Clear(3, true), Event::Update(..)]));
        kernel.answer("ü\n");
        assert_eq!(sent(&mut kernel), "{\"input\":\"ü\\n\"}\n");
    }
}
