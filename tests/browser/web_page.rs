//! The service for web pages in other programs, seen from such a program.
use libwebpage::{Canvas, Connection};
use libwebwire::*;
use std::{cell::RefCell, rc::Rc};

// The real fonts
extern crate libfont;

const WIDTH: u32 = 200;
const HEIGHT: u32 = 100;

struct Shared(Rc<RefCell<Vec<u32>>>);

impl Canvas for Shared {
    fn write(&mut self, at: usize, pixels: &[u32]) {
        self.0.borrow_mut()[at..at + pixels.len()].copy_from_slice(pixels);
    }
}

/// The other side: a program with one view.
struct Program {
    connection: Connection,
    pixels: Rc<RefCell<Vec<u32>>>,
    memory: Memory,
}

impl Program {
    fn new() -> Self {
        let memory = Memory { memory: 0, width: 0, height: 0, stride: 0, count: 0 };
        let mut program = Self { connection: Connection::default(), pixels: Default::default(), memory };
        assert_eq!(program.ask(Hello { version: VERSION }), Ok(vec![Welcome { version: VERSION }.into()]));
        program.ask(Open { width: WIDTH, height: HEIGHT, scale: 1000, background: 0xffff_ffff }).unwrap();
        program
    }

    fn send(&mut self, frame: &Frame) -> Result<Vec<Frame>, Broken> {
        let mut out = Vec::new();
        self.connection.receive(frame, &mut out)?;
        Ok(out)
    }

    fn ask(&mut self, request: impl Into<Request>) -> Result<Vec<Report>, Broken> {
        let out = self.send(&request.into().frame(1, 9, 0))?;
        assert!(out.iter().all(|frame| (frame.view, frame.task, frame.flags) == (1, 9, ANSWER)));
        Ok(reports(&out))
    }

    fn step(&mut self) -> Vec<Report> {
        let mut out = Vec::new();
        self.connection.step(16, &mut out);
        let new = reports(&out);
        for report in &new {
            if let Report::Memory(memory) = report {
                self.pixels = Rc::new(RefCell::new(vec![0; libwebpage::bytes(memory) / 4]));
                self.memory = memory.clone();
                self.connection.share(1, memory.memory, Box::new(Shared(self.pixels.clone())));
            }
        }
        new
    }

    /// Until nothing happens any more. Gives every picture back.
    fn settle(&mut self) -> Vec<Report> {
        let mut all = Vec::new();
        for _ in 0..20 {
            let new = self.step();
            for report in &new {
                if let Report::Picture(picture) = report {
                    self.ask(PictureRead { memory: picture.memory, number: picture.number }).unwrap();
                }
            }
            all.extend(new);
        }
        all
    }

    fn load(&mut self, text: &str) -> Vec<Report> {
        self.ask(LoadText { text: text.into(), base: "https://example.test/a/".into(), mime: "text/html".into() }).unwrap();
        self.settle()
    }

    fn script(&mut self, source: &str) -> ScriptResult {
        match self.ask(RunScript { source: source.into() }).unwrap().remove(0) {
            Report::ScriptResult(result) => result,
            other => panic!("{other:?}"),
        }
    }

    fn pixel(&self, number: u32, x: u32, y: u32) -> u32 {
        self.pixels.borrow()[((number * self.memory.height + y) * self.memory.stride / 4 + x) as usize]
    }
}

fn reports(out: &[Frame]) -> Vec<Report> {
    out.iter().map(|frame| Report::read(frame).unwrap().unwrap()).collect()
}

#[track_caller]
fn last_picture(reports: &[Report]) -> Picture {
    let picture = reports.iter().rev().find_map(|report| match report {
        Report::Picture(picture) => Some(picture.clone()),
        _ => None,
    });
    picture.unwrap_or_else(|| panic!("no picture in {reports:?}"))
}

#[track_caller]
fn last_state(reports: &[Report]) -> State {
    let state = reports.iter().rev().find_map(|report| match report {
        Report::State(state) => Some(state.clone()),
        _ => None,
    });
    state.expect("no state")
}

const PAGE: &str = "<!doctype html><title>First</title><style>body{margin:0;height:500px;background:#0000ff}
    div{width:100px;height:50px;background:#ff0000}</style><div onclick='this.style.background=\"#00ff00\"'></div>";

#[test]
fn a_page_is_drawn_clicked_and_scrolled() {
    let mut program = Program::new();
    let shown = program.load(PAGE);
    let state = last_state(&shown);
    assert_eq!((&*state.title, &*state.address), ("First", "https://example.test/a/"));
    assert_eq!((state.content_width, state.content_height, state.progress), (WIDTH, 500, 1000));
    let number = last_picture(&shown).number;
    assert_eq!([(50, 25), (150, 25), (50, 75)].map(|(x, y)| program.pixel(number, x, y)), [0xffff0000, 0xff0000ff, 0xff0000ff]);

    for action in [0, 1, 2] {
        program.ask(Pointer { action, button: 0, x: 50_000, y: 25_000, time: 5 }).unwrap();
    }
    let picture = last_picture(&program.settle());
    assert_eq!(program.pixel(picture.number, 50, 25), 0xff00ff00);
    assert_eq!(picture.changed, [Rect { x: 0, y: 0, width: WIDTH, height: 50 }], "only what changed");

    program.ask(Scroll { x: 0, y: 30, relative: true }).unwrap();
    let shown = program.settle();
    assert_eq!(last_state(&shown).scroll_y, 30);
    let number = last_picture(&shown).number;
    assert_eq!([10, 30].map(|y| program.pixel(number, 50, y)), [0xff00ff00, 0xff0000ff]);
    program.ask(Scroll { x: 0, y: i32::MAX, relative: true }).unwrap();
    assert_eq!(last_state(&program.settle()).scroll_y, 400);
}

#[test]
fn a_quiet_page_sends_nothing() {
    let mut program = Program::new();
    program.load(PAGE);
    assert_eq!(program.settle(), []);
    assert!(!program.connection.is_busy());
}

#[test]
fn scripts_answer_and_change_the_page() {
    let mut program = Program::new();
    program.load(PAGE);
    assert_eq!(program.script("location.href").json, "\"https://example.test/a/\"");
    assert_eq!(program.script("document.title = 'Second'").json, "\"Second\"");
    assert_eq!(last_state(&program.settle()).title, "Second");
    let failed = program.script("missing()");
    assert!(failed.json.is_empty() && failed.error.contains("missing"), "{failed:?}");
    program.script("setTimeout(() => document.title = 'Later', 50)");
    assert!(program.connection.is_busy());
    assert_eq!(last_state(&program.settle()).title, "Later");
}

#[test]
fn scripts_of_the_page_run() {
    let mut program = Program::new();
    let shown = program.load(
        "<!doctype html><title>Old</title><body style='margin:0'><script>document.title = 'New';
        document.body.style.background = '#00ff00';
        addEventListener('load', () => window.loaded = document.readyState)</script>",
    );
    assert_eq!(last_state(&shown).title, "New");
    assert_eq!(program.pixel(last_picture(&shown).number, 5, 5), 0xff00ff00);
    assert_eq!(program.script("loaded").json, "\"complete\"");
}

#[test]
fn pictures_that_are_being_read_stay_as_they_are() {
    let mut program = Program::new();
    program.load(PAGE);
    let mut numbers = Vec::new();
    for color in ["#111111", "#222222", "#333333"] {
        program.script(&format!("document.body.style.background = '{color}'"));
        let shown = (0..4).flat_map(|_| program.step()).collect::<Vec<_>>();
        numbers.extend(shown.iter().filter_map(|report| match report {
            Report::Picture(picture) => Some(picture.number),
            _ => None,
        }));
    }
    assert_eq!(numbers.len(), 2, "two pictures, none was given back");
    assert_eq!([0, 1].map(|at| program.pixel(numbers[at], 150, 75)), [0xff111111, 0xff222222]);
    program.ask(PictureRead { memory: program.memory.memory, number: numbers[0] }).unwrap();
    let shown = program.step();
    assert_eq!(last_picture(&shown).number, numbers[0]);
    assert_eq!(program.pixel(numbers[0], 150, 75), 0xff333333, "the newest one");
}

#[test]
fn another_size_gets_other_memory() {
    let mut program = Program::new();
    program.load(PAGE);
    let old = (program.memory.memory, program.pixels.clone());
    let before = old.1.borrow().clone();
    program.ask(Resize { width: 100, height: 60, scale: 1000 }).unwrap();
    program.step();
    assert_eq!((program.memory.memory, program.memory.width, program.memory.height), (old.0 + 1, 100, 60));
    let shown = last_picture(&program.step());
    assert_eq!((shown.memory, shown.changed), (old.0 + 1, vec![Rect { x: 0, y: 0, width: 100, height: 60 }]));
    assert_eq!(*old.1.borrow(), before, "the old memory stays as it was");
    // The first picture is still being read. One of the old memory with the
    // same number does not change that.
    program.ask(PictureRead { memory: old.0, number: shown.number }).unwrap();
    program.script("document.body.style.background = '#111111'");
    assert_ne!(last_picture(&program.step()).number, shown.number);
}

#[test]
fn wrong_messages_end_the_connection_and_unknown_ones_do_not() {
    let mut fresh = Connection::default();
    let early = Request::from(Close {}).frame(1, 0, 0);
    assert_eq!(fresh.receive(&early, &mut Vec::new()), Err(Broken), "before the greeting");
    let other = Request::from(Hello { version: VERSION + 1 }).frame(0, 0, 0);
    assert_eq!(fresh.receive(&other, &mut Vec::new()), Err(Broken));

    let mut program = Program::new();
    assert_eq!(program.ask(Hello { version: VERSION }), Err(Broken), "twice");
    assert_eq!(program.ask(Open { width: 1, height: 1, scale: 1000, background: 0 }), Err(Broken), "the same view");
    let mut open = |view, width, scale| {
        let request = Request::from(Open { width, height: 10, scale, background: 0 });
        program.send(&request.frame(view, 0, 0)).map(|out| reports(&out))
    };
    assert_eq!(open(2, 0, 1000), Err(Broken));
    assert_eq!(open(2, u32::MAX, 1000), Err(Broken));
    assert_eq!(open(2, 10, 2000), Ok(vec![Unsupported {}.into()]));
    let mut large = |view, width, height| {
        let request = Request::from(Open { width, height, scale: 1000, background: 0 });
        program.connection.receive(&request.frame(view, 0, 0), &mut Vec::new())
    };
    assert_eq!((large(3, 3840, 2160), large(4, 5120, 2160)), (Ok(()), Err(Broken)));
    let unknown = Frame { kind: 999, flags: 0, view: 1, task: 3, content: Vec::new() };
    assert_eq!(program.send(&unknown).map(|out| reports(&out)), Ok(vec![Unsupported {}.into()]));
    program.ask(Close {}).unwrap();
    assert_eq!(program.ask(Close {}), Ok(vec![Unsupported {}.into()]));
}
