//! Instead of the sign-in: the session in which Remote Driver Assistance tries
//! drivers. It has one program, which the kernel starts with an account of its
//! own, and nothing else of a desktop.
use anyos_std::{driver_visit, println, process};

/// After that many crashes of the program the sign-in appears.
const FAILURES: u32 = 2;

pub(super) struct Visit {
    program: u32,
    failures: u32,
}

impl Visit {
    /// None if no visit is open. Then the sign-in follows.
    pub fn begin() -> Option<Self> {
        driver_visit::restarts()?;
        println!("compositor: a visit for drivers instead of the sign-in");
        let program = driver_visit::start_program();
        if program.is_none() {
            driver_visit::end();
        }
        program.map(|program| Self { program, failures: 0 })
    }

    /// False as soon as the sign-in may appear.
    pub fn goes_on(&mut self) -> bool {
        let code = process::try_waitpid(self.program);
        if code == process::STILL_RUNNING {
            return true;
        }
        println!("compositor: the program of the visit ended ({})", code);
        self.failures += 1;
        if self.failures < FAILURES && driver_visit::restarts().is_some() {
            if let Some(program) = driver_visit::start_program() {
                self.program = program;
                return true;
            }
        }
        driver_visit::end();
        false
    }
}
