//! Runs the updater step by step for the update page and for the question
//! about new devices. Drivers and releases of anyOS are items of one list.
use super::protocol::{because, Decoder, Driver, Drivers, Outcome, Plan, Reply, Splitter, system_last, together};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{authorization, ipc, process};
use libanyui_client as ui;

const UPDATER: &str = "/System/bin/sysupdate";

pub enum Kind {
    System(Plan),
    Driver(Driver),
}
#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Offered,
    Waiting,
    /// The catalog is being asked
    Looking,
    Searching,
    Installing,
    Done,
    /// A graphics driver that waits for a test
    Stored,
    Restart,
    Nothing,
    /// A graphics driver that gave up, the screen works without
    Stopped,
    Reverted,
    Failed,
}
pub struct Item {
    pub kind: Kind,
    /// Name of the device. A package may have a better one.
    pub name: Option<String>,
    pub state: State,
    /// Why it got no driver
    pub reason: Option<&'static str>,
}
impl Item {
    pub fn new(kind: Kind) -> Self {
        let name = match &kind {
            Kind::Driver(d) => d.place().and_then(libdevices::shown::name),
            Kind::System(_) => None,
        };
        Self { kind, name, state: State::Offered, reason: None }
    }
    /// The device works without it, so nothing but a click on it installs it.
    pub fn choice(&self) -> bool {
        matches!(&self.kind, Kind::Driver(d) if d.choice)
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Task {
    Release,
    Drivers,
    /// Only for devices without a driver
    NewDrivers,
    Install(usize),
}
enum Reader {
    System(Decoder, Option<String>),
    Driver(Drivers),
}
impl Reader {
    fn push(&mut self, data: &[u8]) {
        match self {
            Reader::System(d, _) => d.push(data),
            Reader::Driver(d) => d.push(data),
        }
    }
}
/// The items that one process installs after another
#[derive(Default)]
struct Several {
    next: Vec<usize>,
    lines: Splitter,
}
struct Job {
    task: Task,
    tid: u32,
    pipe: u32,
    exit: Option<u32>,
    reader: Reader,
    /// Only if it installs more than one item
    several: Option<Several>,
}
pub struct Queue {
    pub items: Vec<Item>,
    /// Code of the last problem
    pub error: Option<String>,
    pub progress: Option<u32>,
    todo: Vec<Task>,
    job: Option<Job>,
    timer: u32,
    changed: fn(),
}

fn ended(outcome: Outcome) -> State {
    match outcome {
        Outcome::Installed => State::Done,
        Outcome::Stored => State::Stored,
        Outcome::Restart => State::Restart,
        Outcome::Nothing => State::Nothing,
        Outcome::Reverted => State::Reverted,
    }
}
static mut QUEUE: Option<Queue> = None;
pub fn queue() -> Option<&'static mut Queue> {
    unsafe { (*core::ptr::addr_of_mut!(QUEUE)).as_mut() }
}
/// `changed` runs after every step.
pub fn open(changed: fn()) {
    let timer = ui::set_timer_raw(100, poll, 0);
    unsafe {
        QUEUE = Some(Queue {
            items: Vec::new(),
            error: (timer == 0).then(|| "unavailable".into()),
            progress: None,
            todo: Vec::new(),
            job: None,
            timer,
            changed,
        });
    }
}
pub fn close() {
    if let Some(q) = unsafe { (*core::ptr::addr_of_mut!(QUEUE)).take() } {
        ui::kill_timer(q.timer);
        if let Some(job) = q.job {
            ipc::pipe_close(job.pipe);
        }
    }
}
extern "C" fn poll(_: u32, _: u32, _: u64) {
    advance();
    super::animate();
}
/// One step. The timer does it while an event loop runs.
pub fn advance() {
    if let Some(q) = queue() {
        if q.step() {
            (q.changed)();
        }
    }
}

impl Queue {
    pub fn busy(&self) -> bool {
        self.job.is_some() || !self.todo.is_empty()
    }
    pub fn checking(&self) -> bool {
        let looks = |t: &Task| !matches!(t, Task::Install(_));
        self.job.as_ref().map(|j| looks(&j.task)).or(self.todo.first().map(looks)) == Some(true)
    }
    pub fn has(&self, state: State) -> bool {
        self.items.iter().any(|i| i.state == state)
    }
    /// Look for everything, or only for drivers of new devices.
    pub fn check(&mut self, everything: bool) {
        if self.busy() || self.timer == 0 {
            return;
        }
        self.items.clear();
        self.error = None;
        if everything {
            self.todo.extend([Task::Release, Task::Drivers]);
        } else {
            self.todo.push(Task::NewDrivers);
        }
        (self.changed)();
    }
    /// Install one item or all of them but those that are a `choice`. The system comes last, as it needs a
    /// restart.
    pub fn install(&mut self, only: Option<usize>) {
        if self.checking() {
            return;
        }
        for system in [false, true] {
            for (i, item) in self.items.iter_mut().enumerate() {
                let fits = only.map_or(!item.choice(), |n| n == i)
                    && matches!(item.kind, Kind::System(_)) == system;
                if fits && matches!(item.state, State::Offered | State::Failed) {
                    item.state = State::Waiting;
                    self.todo.push(Task::Install(i));
                }
            }
        }
        self.error = None;
        (self.changed)();
    }
    /// Set the item to work. Returns what the updater gets and what reads it.
    fn begin(&mut self, i: usize) -> Option<(String, Reader)> {
        let item = self.items.get_mut(i)?;
        Some(match &item.kind {
            Kind::System(plan) => {
                item.state = State::Installing;
                let version = plan.version.clone();
                (version.clone(), Reader::System(Decoder::default(), Some(version)))
            }
            Kind::Driver(d) => {
                item.state = State::Searching;
                item.reason = None;
                (d.address.clone(), Reader::Driver(Drivers::default()))
            }
        })
    }
    fn start(&mut self, mut task: Task) {
        let mut several = None;
        let (args, reader) = match task {
            Task::Release => ("sysupdate check".into(), Reader::System(Decoder::default(), None)),
            Task::Drivers => ("sysupdate windows-list".into(), Reader::Driver(Drivers::default())),
            Task::NewDrivers => {
                ("sysupdate windows-list new".into(), Reader::Driver(Drivers::default()))
            }
            Task::Install(i) => {
                // One process for all of them, so that there is one question.
                let more = self.todo.iter().filter_map(|t| match t {
                    Task::Install(n) => Some(*n),
                    _ => None,
                });
                let choice = |n: usize| self.items.get(n).is_some_and(Item::choice);
                let all: Vec<_> = core::iter::once(i).chain(more).map(|n| (n, choice(n))).collect();
                let taken = together(&all);
                let system = |n: usize| matches!(self.items.get(n), Some(Item { kind: Kind::System(_), .. }));
                let mut next = system_last(taken.iter().map(|n| (*n, system(*n))).collect());
                let i = next.remove(0);
                task = Task::Install(i);
                self.todo.retain(|t| !matches!(t, Task::Install(n) if taken.contains(n)));
                let Some((first, reader)) = self.begin(i) else { return };
                let mut args = match (&reader, next.is_empty()) {
                    (_, false) => format!("sysupdate install-all {first}"),
                    (Reader::System(..), _) => format!("sysupdate install {first}"),
                    (Reader::Driver(_), _) => format!("sysupdate windows-install {first}"),
                };
                for item in next.iter().filter_map(|n| self.items.get(*n)) {
                    args.push(' ');
                    args.push_str(match &item.kind {
                        Kind::System(plan) => &plan.version,
                        Kind::Driver(d) => &d.address,
                    });
                }
                if !next.is_empty() {
                    next.insert(0, i);
                    several = Some(Several { next, lines: Splitter::default() });
                }
                (args, reader)
            }
        };
        let pipe = ipc::pipe_create(&format!("settings-update-{}", process::getpid()));
        if pipe != 0 && pipe != u32::MAX {
            // Only an installation needs root. It asks an administrator.
            let (program, args) = match task {
                Task::Install(_) => authorization::as_admin(UPDATER, &args),
                _ => (UPDATER.into(), args),
            };
            let tid = process::spawn_piped(&program, &args, pipe);
            if tid > 0 && tid < process::STOPPED {
                if matches!(task, Task::Install(_)) {
                    // Closing the window must not break off an installation.
                    process::detach(tid);
                }
                self.job = Some(Job { task, tid, pipe, exit: None, reader, several });
                return;
            }
            ipc::pipe_close(pipe);
        }
        self.fail(task, "unavailable".into());
    }
    fn fail(&mut self, task: Task, code: String) {
        self.error = Some(code);
        if let Task::Install(i) = task {
            self.items[i].state = State::Failed;
        }
    }
    /// True if there is something new to show
    fn step(&mut self) -> bool {
        let Some(job) = self.job.as_mut() else {
            if self.todo.is_empty() {
                return false;
            }
            let task = self.todo.remove(0);
            self.progress = None;
            self.start(task);
            return true;
        };
        // Look at the end first, then read the rest of its output.
        if job.exit.is_none() {
            let status = process::try_waitpid(job.tid);
            if status != process::STILL_RUNNING && status != process::STOPPED {
                job.exit = Some(status);
            }
        }
        let pipe = job.pipe;
        let mut buffer = [0u8; 512];
        let mut drained = false;
        for _ in 0..8 {
            let n = ipc::pipe_read(pipe, &mut buffer) as usize;
            if n == 0 || n > buffer.len() {
                drained = true;
                break;
            }
            self.read(&buffer[..n]);
        }
        let Some(job) = self.job.as_mut() else { return true };
        if let (true, Some(exit)) = (drained, job.exit) {
            let mut job = self.job.take().unwrap();
            ipc::pipe_close(job.pipe);
            self.progress = None;
            if let Some(s) = &mut job.several {
                job.reader.push(&s.lines.rest());
            }
            self.finish(job.task, job.reader, exit);
            // It ended before their turn.
            for i in job.several.map(|s| s.next).unwrap_or_default() {
                if let Some(item) = self.items.get_mut(i).filter(|item| item.state == State::Waiting) {
                    item.state = State::Failed;
                }
            }
            return true;
        }
        match (&job.reader, job.task) {
            (Reader::System(d, _), _) if d.progress != self.progress => {
                self.progress = d.progress;
                true
            }
            (Reader::Driver(d), Task::Install(i))
                if d.installing.is_some() && self.items[i].state == State::Searching =>
            {
                self.items[i].state = State::Installing;
                if let Some(name) = d.installing.clone().filter(|n| !n.is_empty()) {
                    self.items[i].name = Some(name);
                }
                true
            }
            _ => false,
        }
    }
    /// Hand output to the item that it belongs to.
    fn read(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let Some(job) = self.job.as_mut() else { return };
            let Some(several) = job.several.as_mut() else { return job.reader.push(data) };
            match several.lines.line(&mut data) {
                None => {}
                Some(Some(line)) => job.reader.push(&line),
                Some(None) => {
                    let Some(i) = (!several.next.is_empty()).then(|| several.next.remove(0)) else { continue };
                    let task = Task::Install(i);
                    if job.task == task {
                        continue;
                    }
                    let Some((_, reader)) = self.begin(i) else { continue };
                    let Some(job) = self.job.as_mut() else { return };
                    let before = core::mem::replace(&mut job.task, task);
                    let reader = core::mem::replace(&mut job.reader, reader);
                    self.progress = None;
                    self.finish(before, reader, 0);
                }
            }
        }
    }
    fn finish(&mut self, task: Task, reader: Reader, exit: u32) {
        if matches!(task, Task::Install(_)) && exit == authorization::NOT_ALLOWED {
            // The next one would ask again.
            for item in self.items.iter_mut().filter(|i| i.state == State::Waiting) {
                item.state = State::Offered;
            }
            self.todo.clear();
            return self.fail(task, "admin".into());
        }
        match (reader, task) {
            (Reader::System(d, version), _) => match (d.finish(version.as_deref(), exit), task) {
                (Reply::Available(plan), _) => {
                    self.items.push(Item::new(Kind::System(plan)))
                }
                (Reply::Current(_), _) => {}
                (Reply::NoRelease, _) => {}
                (Reply::Done(_), Task::Install(i)) => self.items[i].state = State::Restart,
                (Reply::Done(_), _) => self.fail(task, "protocol".into()),
                (Reply::Error(code), _) => self.fail(task, code),
            },
            (Reader::Driver(mut d), Task::Install(i)) => {
                d.end_line();
                if let Some(name) = d.installing.take().filter(|n| !n.is_empty()) {
                    self.items[i].name = Some(name);
                }
                self.items[i].reason = d.outcome.and_then(|o| because(o, d.reason.as_deref().or(Some(""))));
                self.items[i].state = match d.outcome {
                    Some(outcome) => ended(outcome),
                    None => return self.fail(task, d.error.unwrap_or("install".into())),
                };
            }
            (Reader::Driver(mut d), _) => {
                d.end_line();
                if let Some(code) = d.error {
                    self.error = Some(code);
                } else if !d.complete {
                    self.error = Some("protocol".into());
                }
                self.items.extend(d.offers.into_iter().map(|d| Item::new(Kind::Driver(d))));
                for (driver, outcome, reason) in d.past {
                    let mut item = Item::new(Kind::Driver(driver));
                    item.reason = because(outcome, Some(&reason));
                    item.state = ended(outcome);
                    self.items.push(item);
                }
            }
        }
    }
}
