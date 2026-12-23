//! Shows where in the source a driver or kernel has crashed the test system.
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;

use super::crash::{self, Crash};
use super::diagnostics::{Diagnostic, Severity};
use super::names::{self, Finder, Search};
use super::profile::{short_name, Places};
use super::project::BuildConfiguration;
use super::{commands, driver_project, kernel_project};
use crate::app;
use crate::util::path;

const TICK: u32 = 50;
/// The output shows all of them. The names in a kernel are too long.
const CALLERS: usize = 2;

pub struct CrashReport {
    crash: Crash,
    root: String,
    finder: Finder,
    timer: u32,
}

impl Drop for CrashReport {
    fn drop(&mut self) {
        ui::kill_timer(self.timer);
    }
}

/// A program has ended with this output.
pub fn ended(output: &str) {
    let s = app();
    s.crash_report = None;
    let Some(project) = &s.current_project else { return };
    if project.driver.is_none() && !project.kernel {
        return;
    }
    let Some(crash) = crash::parse(output, project.driver.as_deref()) else { return };
    let mut searches: Vec<Search> = Vec::new();
    let file = if let Some(name) = &project.driver {
        let module = driver_project::module(&project.root, name);
        for (section, start, size) in names::parts(&module, core::slice::from_ref(&crash.sections)) {
            let inside = |at: u64| at.checked_sub(start).filter(|i| *i < size).map(|i| (i, at));
            let addresses: Vec<_> = crash.places().filter_map(inside).collect();
            if !addresses.is_empty() {
                searches.push(Search { file: module.clone(), section: Some(section), addresses });
            }
        }
        module
    } else {
        let release = project.active_configuration == BuildConfiguration::Release;
        let program = kernel_project::program(&project.root, release);
        let addresses = crash.places().map(|at| (at, at)).collect();
        searches.push(Search { file: program.clone(), section: None, addresses });
        program
    };
    if file.contains(' ') {
        return;
    }
    if searches.is_empty() {
        return;
    }
    s.crash_report = Some(CrashReport {
        crash,
        root: project.root.clone(),
        finder: Finder::new("crash", searches, Places::new(), false),
        timer: ui::set_timer(TICK, poll),
    });
}

fn poll() {
    let s = app();
    if !s.crash_report.as_mut().is_some_and(|r| r.finder.poll()) {
        return;
    }
    let Some(report) = s.crash_report.take() else { return };
    // From the inside to the outside, only the driver or kernel itself.
    let crash = &report.crash;
    let found = crash::own(crash.places().filter_map(|at| report.finder.places.get(&at)).flatten().cloned().collect());
    let Some(first) = found.first() else { return };
    let kernel = crash.sections.is_empty();
    let callers: Vec<String> = found.iter().skip(1).take(if kernel { 0 } else { CALLERS }).map(|p| short_name(&p.function)).collect();
    let at = short_name(&first.function);
    let at = if callers.is_empty() { at } else { tf("{} (called by {})", &[&at, &callers.join(", ")]) };
    let inside = crash.places().next().is_some_and(|at| report.finder.places.contains_key(&at));
    let message = if crash.null_pointer {
        tf("A null pointer was used in {}", &[&at])
    } else if let Some(why) = crash.panic.as_ref().filter(|_| kernel) {
        tf("{} (in {})", &[why, &short_name(&first.function)])
    } else if kernel {
        tf("The kernel crashed in {}", &[&at])
    } else if inside {
        tf("The driver crashed in {}", &[&at])
    } else {
        tf("The system crashed after a call from {}", &[&at])
    };
    s.output.append("\n");
    s.output.append_line(t(if kernel { "Where the kernel was:" } else { "Where the driver was:" }));
    for place in &found {
        s.output.append_line(&alloc::format!("  {}  {}:{}", short_name(&place.function), path::basename(&place.file), place.line));
    }
    s.diagnostics.diagnostics.retain(|d| d.message != crash::MESSAGE && d.message != crash::KERNEL_MESSAGE);
    s.diagnostics.diagnostics.push(Diagnostic {
        severity: Severity::Error,
        file_path: first.file.clone(),
        line: first.line,
        column: 1,
        end_line: first.line,
        end_column: 1,
        message,
        code: None,
        source: String::from(super::diagnostics::RUN),
    });
    s.diagnostics.resolve_paths(&report.root, path::exists);
    s.problems_panel.update(&s.diagnostics);
    commands::refresh_editor_diagnostics();
    commands::update_status();
}
