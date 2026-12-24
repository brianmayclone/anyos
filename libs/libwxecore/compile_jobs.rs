// SPDX-License-Identifier: MIT
//! Runs the compilers of the C sources side by side instead of one by one.
use std::{collections::VecDeque, env, process::{Child, Command}};

pub struct Jobs {
    running: VecDeque<(String, Child)>,
    limit: usize,
}

impl Jobs {
    pub fn new() -> Self {
        // Cargo says how many jobs the caller asked for.
        let limit = env::var("NUM_JOBS").ok().and_then(|n| n.parse().ok()).unwrap_or(1).max(1);
        Jobs { running: VecDeque::new(), limit }
    }

    /// Starts `command` as soon as there is room for it.
    pub fn start(&mut self, what: String, command: &mut Command) {
        if self.running.len() >= self.limit {
            self.wait_first();
        }
        let child = command.spawn().unwrap_or_else(|e| panic!("{what}: {e}"));
        self.running.push_back((what, child));
    }

    fn wait_first(&mut self) {
        if let Some((what, mut child)) = self.running.pop_front() {
            assert!(child.wait().is_ok_and(|status| status.success()), "compiling {what}");
        }
    }

    /// Waits for everything that was started.
    pub fn finish(&mut self) {
        while !self.running.is_empty() {
            self.wait_first();
        }
    }
}
