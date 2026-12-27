use crate::content::{self, Content};
use crate::layer::{self, Layer};
use crate::registry;
use alloc::{format, string::String};
use anyos_std::{fs, process};

/// What became of a file. Reasons are English texts, which are keys for
/// `i18n::t`.
pub enum Opened {
    Started,
    /// Show this folder: the file was one, or a disc image that is a drive now.
    Folder(String),
    /// A program for anyOS that does not belong to it or to an installed
    /// application. Ask the user, then call `start_program`.
    Ask,
    /// No application is set for this type. Let the user choose one.
    Choose,
    Failed(&'static str),
}

const STOPPED: &str = "The program could not be started.";

/// Opens a file, a folder or an application by its full path.
pub fn open(path: &str) -> Opened {
    open_as(path, "")
}

/// The same with a MIME type, such as the one a server sent with the file.
/// The ending of the name comes first.
pub fn open_as(path: &str, mime: &str) -> Opened {
    let mut stat = [0u32; 7];
    if fs::stat(path, &mut stat) != 0 {
        return Opened::Failed("The file could not be opened.");
    }
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    if stat[0] == 1 {
        if !name.ends_with(".app") {
            // Some programs save a document as a folder.
            let (ending, _) = registry::kind(path, "");
            let (programs, clear) = registry::programs_for_folder(&ending);
            return match programs.first() {
                Some(program) if clear => open_with(&program.app, path),
                Some(_) => Opened::Choose,
                None => Opened::Folder(path.into()),
            };
        }
        let exists = |file: &str| fs::stat(&format!("{path}/{file}"), &mut [0; 7]) == 0;
        return if !exists("Info.conf") && exists("Contents/Info.plist") {
            open_with(Layer::MacOs.program(), path)
        } else {
            started(process::launch_app(path, ""))
        };
    }
    let (ending, mime) = registry::kind(path, mime);
    if let Some(app) = registry::default_for(&ending, &mime) {
        return open_with(&app, path);
    }
    if crate::disc_image::is_image(name) {
        return match crate::disc_image::open(path) {
            Ok(folder) => Opened::Folder(folder),
            Err(reason) => Opened::Failed(reason),
        };
    }
    if let Some(reason) = layer::unsupported(name) {
        return Opened::Failed(reason);
    }
    match read(path) {
        Content::Program if installed(path) => start_program(path),
        Content::Program => Opened::Ask,
        Content::LinuxProgram => open_with(Layer::Linux.program(), path),
        Content::MacProgram => Opened::Failed(
            "This is a macOS program without a window of its own. Open the disk image or the package it came with.",
        ),
        Content::Other => Opened::Choose,
    }
}

/// Opens a file with this application.
pub fn open_with(app: &str, path: &str) -> Opened {
    if let Some(layer) = Layer::of(app) {
        if layer.parts().iter().any(|part| fs::stat(part, &mut [0; 7]) != 0) {
            return Opened::Failed(layer.missing());
        }
        if !layer.opens_files() {
            return Opened::Failed(layer::NO_LINUX_FILES);
        }
    }
    // The path stands there as it is, spaces included.
    let args = format!("\"{app}\" {path}");
    // Never open a different file through a truncated path.
    if args.len() >= process::ARGS_MAX {
        return Opened::Failed("The file path is too long. Move the file to a shorter path.");
    }
    started(process::launch_app(app, &args))
}

/// Starts a program file for anyOS. The session host asks for permissions.
pub fn start_program(path: &str) -> Opened {
    started(process::launch_app(path, &format!("\"{path}\"")))
}

fn started(tid: u32) -> Opened {
    if matches!(tid, 0 | u32::MAX) { Opened::Failed(STOPPED) } else { Opened::Started }
}

fn read(path: &str) -> Content {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Content::Other;
    }
    let mut head = [0u8; content::HEAD];
    let read = fs::read(fd, &mut head);
    fs::close(fd);
    // read() reports an error as u32::MAX
    content::of(head.get(..read as usize).unwrap_or(&[]))
}

/// Only an administrator can write to these folders.
fn installed(path: &str) -> bool {
    ["/System/", "/Applications/"].iter().any(|folder| path.starts_with(folder))
        && !path.split('/').any(|part| part == "..")
}
