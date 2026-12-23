//! Shows where in its source a driver has crashed the test system.
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;

use super::crash::{self, Crash};
use super::diagnostics::{Diagnostic, Severity};
use super::names::{self, Finder, Search};
use super::profile::Places;
use super::{commands, driver_project};
use crate::app;
use crate::util::path;

const TICK: u32 = 50;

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
    let Some(name) = &project.driver else { return };
    let Some(crash) = crash::parse(output, name) else { return };
    let module = driver_project::module(&project.root, name);
    if module.contains(' ') {
        return;
    }
    let mut searches: Vec<Search> = Vec::new();
    for (section, start, size) in names::parts(&module, core::slice::from_ref(&crash.sections)) {
        let inside = |at: u64| at.checked_sub(start).filter(|i| *i < size).map(|i| (i, at));
        let addresses: Vec<_> = crash.places().filter_map(inside).collect();
        if !addresses.is_empty() {
            searches.push(Search { file: module.clone(), section: Some(section), addresses });
        }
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
    // From the inside to the outside, only the driver itself.
    let found: Vec<_> = report.crash.places().filter_map(|at| report.finder.places.get(&at)).flatten().collect();
    let Some(first) = found.iter().find(|p| p.line > 0) else { return };
    let callers: Vec<&str> = found.iter().skip(1).map(|p| p.function.as_str()).collect();
    let at = found[0].function.as_str();
    let at = if callers.is_empty() { String::from(at) } else { tf("{} (called by {})", &[&at, &callers.join(", ")]) };
    let inside = report.crash.places().next().is_some_and(|at| report.finder.places.contains_key(&at));
    let message = if report.crash.null_pointer {
        tf("A null pointer was used in {}", &[&at])
    } else if inside {
        tf("The driver crashed in {}", &[&at])
    } else {
        tf("The system crashed after a call from {}", &[&at])
    };
    s.output.append("\n");
    s.output.append_line(t("Where the driver was:"));
    for place in &found {
        s.output.append_line(&alloc::format!("  {}  {}:{}", place.function, path::basename(&place.file), place.line));
    }
    s.diagnostics.diagnostics.retain(|d| d.message != crash::MESSAGE);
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
