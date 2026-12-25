//! Compiles `extension-host/memory.c`, which counts what a Linux program does
//! with its memory. The compiler of the Linux environment does it once.
use alloc::{format, string::String};
use anyos_std::{fs, i18n::t};
use libanyui_client as ui;

use super::linux_tool::LinuxTool;
use super::{extensions, file_manager, workspace};
use crate::app;
use crate::util::path;

const SOURCE: &str = "memory.c";
const TICK: u32 = 50;

struct Work {
    tool: LinuxTool,
    timer: u32,
    library: String,
    program: String,
    arguments: String,
}

static mut WORK: Option<Work> = None;

fn work() -> &'static mut Option<Work> {
    unsafe { &mut *core::ptr::addr_of_mut!(WORK) }
}

fn native(file: &str) -> String {
    format!("{}{file}", workspace::LINUX)
}

/// Each version of the source has its own library.
fn library() -> Option<String> {
    let source = extensions::script(SOURCE)?;
    let text = file_manager::read_file(&native(&source))?;
    let hash = text.iter().fold(2166136261u32, |h, b| (h ^ *b as u32).wrapping_mul(16777619));
    Some(format!("{}/memory-{hash:08x}.so", path::parent(&source)))
}

/// The library as Linux sees it. Without one it is compiled first, then the
/// recording starts by itself.
pub fn ready(program: &str, arguments: &str) -> Option<String> {
    if work().is_some() {
        return None;
    }
    let library = library();
    if let Some(library) = library.as_ref().filter(|l| path::exists(&native(l))) {
        return Some(library.clone());
    }
    let tool = library.as_ref().and_then(|library| {
        let source = format!("{}/{SOURCE}", path::parent(library));
        LinuxTool::start("memory", &format!("run --user /usr/bin/gcc -O2 -fPIC -shared -o {library}.new {source}"))
    });
    let Some((tool, library)) = tool.zip(library) else {
        failed();
        return None;
    };
    app().status.set_analysis_status(t("Preparing the recording"));
    *work() = Some(Work { tool, timer: ui::set_timer(TICK, poll), library, program: program.into(), arguments: arguments.into() });
    None
}

fn failed() {
    app().status.set_analysis_status(t("The memory cannot be recorded. The C compiler does not work."));
}

fn poll() {
    if work().as_ref().is_none_or(|w| !w.tool.ended()) {
        return;
    }
    let Some(done) = work().take() else { return };
    ui::kill_timer(done.timer);
    let library = native(&done.library);
    fs::rename(&format!("{library}.new"), &library);
    if !path::exists(&library) {
        return failed();
    }
    super::profiling::run(&done.program, &done.arguments, true);
}

/// What the program has left behind.
pub fn result(library: &str) -> Option<alloc::vec::Vec<u8>> {
    let file = native(&format!("{library}.data"));
    let data = file_manager::read_file(&file);
    fs::unlink(&file);
    super::memory_use::compact(&data?)
}

/// The project closes, or something else starts.
pub fn cancel() {
    if let Some(open) = work().take() {
        ui::kill_timer(open.timer);
        open.tool.kill();
    }
}
