//! Starts the Python that runs the cells of a notebook.
use alloc::{format, string::String};

use super::{commands, extensions, linux_tool::{self, LinuxTool}, python, workloads, workspace};
use crate::{app, util::path};

pub enum Start {
    /// The program and the folder its cells begin in, as Linux names it.
    Runs(LinuxTool, String),
    /// Something has to be installed first.
    Later,
    Failed,
}

pub fn is_notebook(file: &str) -> bool {
    file.to_ascii_lowercase().ends_with(".ipynb")
}

/// `go_on` is called after the packages of the project were installed.
pub fn start(id: u32, file: &str, go_on: impl Fn() + 'static) -> Start {
    if !workloads::ALL[workloads::DATA].installed() {
        crate::ui::workloads_dialog::offer(workloads::DATA);
        return Start::Later;
    }
    let root = app().current_project.as_ref().map(|project| project.root.clone()).filter(|root| {
        file.strip_prefix(root.as_str()).is_some_and(|rest| rest.starts_with('/'))
    });
    if root.is_some() && commands::packages_first(go_on) {
        return Start::Later;
    }
    if !linux_tool::home_ready() {
        return Start::Failed;
    }
    let Some(script) = extensions::script("anycode_notebook.py") else { return Start::Failed };
    // Files outside of the Linux environment have no folder there.
    let folder = workspace::relative(path::parent(file), workspace::LINUX).map_or_else(linux_tool::user_home, String::from);
    let own = root.as_deref().filter(|root| python::has_environment(root) && !root.contains(' '));
    let program = match own.and_then(|root| workspace::relative(root, workspace::LINUX)) {
        Some(root) => format!("{root}/.venv/bin/python"),
        None => String::from(python::SYSTEM),
    };
    let command = format!("run --user {program} -u {script}");
    LinuxTool::start(&format!("notebook{id}"), &command).map_or(Start::Failed, |tool| Start::Runs(tool, folder))
}
