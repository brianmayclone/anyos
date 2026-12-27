//! When a guest whose connection broke calls again. Only the rules; time
//! comes from outside.

use alloc::string::String;

/// Seconds without a word of the server before it counts as gone. It tells
/// several times a second where everybody is.
pub const SILENCE: f32 = 12.0;
/// Seconds to wait before each attempt. After the last one it is over.
const WAITS: [f32; 9] = [0.5, 1.0, 2.0, 4.0, 8.0, 12.0, 15.0, 15.0, 15.0];
/// This long together, and the next break starts from the beginning.
const STEADY: f32 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// Nothing to do now.
    Wait,
    Call,
    /// It makes no sense any more.
    Over,
}

pub struct Retry {
    pub address: String,
    pub password: String,
    /// Attempts since the connection last held.
    tries: usize,
    /// Seconds until the next attempt, while the connection is broken.
    wait: Option<f32>,
    silent: f32,
    steady: f32,
}

impl Retry {
    pub fn new(address: &str, password: &str) -> Self {
        Self { address: String::from(address), password: String::from(password), tries: 0, wait: None, silent: 0.0, steady: 0.0 }
    }

    pub fn broken(&self) -> bool {
        self.wait.is_some()
    }

    /// The connection works; `heard` tells whether something came in. True if
    /// the server has been silent for too long.
    pub fn holds(&mut self, heard: bool, dt: f32) -> bool {
        self.steady += dt;
        if self.steady > STEADY {
            self.tries = 0;
        }
        self.silent = if heard { 0.0 } else { self.silent + dt };
        self.silent > SILENCE
    }

    /// The connection broke. False if there was nothing left to try.
    pub fn lost(&mut self) -> bool {
        self.wait = WAITS.get(self.tries).copied();
        self.tries += 1;
        self.silent = 0.0;
        self.steady = 0.0;
        self.wait.is_some()
    }

    /// Whether this is the first break since the connection last held, and
    /// not another attempt that failed.
    pub fn first(&self) -> bool {
        self.tries == 1
    }

    pub fn step(&mut self, dt: f32) -> Next {
        match &mut self.wait {
            None => Next::Wait,
            Some(left) if *left > dt => {
                *left -= dt;
                Next::Wait
            }
            Some(_) => {
                self.wait = None;
                Next::Call
            }
        }
    }
}
