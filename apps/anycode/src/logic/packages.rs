//! The packages a project uses: crates in Cargo.toml, npm packages in
//! package.json. Questions to the registries run next to the interface.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::{fs, json::Value, process::Thread};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use super::manifest::{self, Source};
use super::project::{Project, ProjectType};
use super::registry::{Found, Registry};
use crate::util::path;

const NODE_SECTIONS: [&str; 3] = ["dependencies", "devDependencies", "optionalDependencies"];

#[derive(Clone)]
pub struct Package {
    pub name: String,
    /// Name in the registry.
    pub package: String,
    pub version: String,
    pub source: Source,
    pub section: usize,
    /// The project file it is in.
    pub file: String,
}

pub fn registry(project: &Project) -> Registry {
    if project.project_type == ProjectType::NodeJS { Registry::Npm } else { Registry::Crates }
}

/// What the sections are for.
pub fn uses(registry: Registry) -> [&'static str; 3] {
    ["Program", "Development", if registry == Registry::Npm { "Optional" } else { "Build Script" }]
}

/// Project files with packages, the one of the project first.
pub fn files(project: &Project) -> Vec<String> {
    if registry(project) == Registry::Npm {
        let file = format!("{}/package.json", project.root);
        return if path::exists(&file) { [file].into() } else { Vec::new() };
    }
    let mut out: Vec<String> = Vec::new();
    let members = project.cargo_projects.iter().map(|p| p.root.as_str());
    for root in core::iter::once(project.root.as_str()).chain(members) {
        let file = format!("{root}/Cargo.toml");
        if !out.contains(&file) && path::exists(&file) {
            out.push(file);
        }
    }
    // A file that only lists the members of a workspace has no packages.
    let own = |file: &String| fs::read_to_string(file).is_ok_and(|t| t.lines().any(|l| l.trim() == "[package]"));
    if out.iter().any(own) {
        out.retain(own);
    }
    out
}

pub fn list(project: &Project) -> Vec<Package> {
    let registry = registry(project);
    let mut out = Vec::new();
    for file in files(project) {
        let content = fs::read_to_string(&file).unwrap_or_default();
        if registry == Registry::Crates {
            out.extend(manifest::entries(&content).into_iter().map(|e| Package {
                name: e.name,
                package: e.package,
                version: e.version,
                source: e.source,
                section: e.section,
                file: file.clone(),
            }));
            continue;
        }
        let root = Value::parse(&content).unwrap_or(Value::Null);
        for (section, key) in NODE_SECTIONS.iter().enumerate() {
            for (name, version) in root[*key].as_object().into_iter().flat_map(|o| o.iter()) {
                let version = version.as_str().unwrap_or("");
                let source = match version {
                    // These come with anyOS.
                    _ if name.starts_with("@anyos/") => Source::Workspace,
                    v if v.starts_with("file:") || v.starts_with("link:") => Source::Folder,
                    v if v.starts_with("workspace:") => Source::Workspace,
                    v if v.contains('/') || v.contains(':') => Source::Git,
                    _ => Source::Registry,
                };
                out.push(Package {
                    name: String::from(name),
                    package: String::from(name),
                    version: String::from(version),
                    source,
                    section,
                    file: file.clone(),
                });
            }
        }
    }
    out
}

fn change(file: &str, edit: impl FnOnce(&str) -> Option<String>) -> Result<(), &'static str> {
    let unsaved = |f: &super::file_manager::OpenFileData| f.path == file && f.modified;
    if crate::app().file_mgr.files.iter().any(unsaved) {
        return Err("Save the project file first.");
    }
    let old = fs::read_to_string(file).map_err(|_| "The project file cannot be read.")?;
    let new = edit(&old).ok_or("The project file cannot be changed.")?;
    if !super::file_manager::write_file(file, new.as_bytes()) {
        return Err("The project file cannot be saved.");
    }
    super::source_control::reload_changed_files();
    super::commands::refresh_project_metadata();
    Ok(())
}

fn change_node(content: &str, section: usize, edit: impl FnOnce(&mut anyos_std::json::Object)) -> Option<String> {
    let mut root = Value::parse(content).ok()?;
    let key = NODE_SECTIONS[section];
    if !root[key].is_object() {
        root.set(key, Value::new_object());
    }
    edit(root.as_object_mut()?.get_mut(key)?.as_object_mut()?);
    Some(root.to_json_string_pretty() + "\n")
}

pub fn add(registry: Registry, file: &str, section: usize, name: &str, version: &str) -> Result<(), &'static str> {
    change(file, |old| match registry {
        Registry::Crates => manifest::add(old, section, name, version),
        Registry::Npm => change_node(old, section, |list| {
            list.insert(name.into(), Value::String(format!("^{version}")));
        }),
    })
}

pub fn set_version(registry: Registry, package: &Package, version: &str) -> Result<(), &'static str> {
    change(&package.file, |old| match registry {
        Registry::Crates => manifest::set_version(old, package.section, &package.name, version),
        Registry::Npm => change_node(old, package.section, |list| {
            list.insert(package.name.clone(), Value::String(version.into()));
        }),
    })
}

pub fn remove(registry: Registry, package: &Package) -> Result<(), &'static str> {
    change(&package.file, |old| match registry {
        Registry::Crates => manifest::remove(old, package.section, &package.name),
        Registry::Npm => change_node(old, package.section, |list| {
            list.remove(&package.name);
        }),
    })
}

// ── Questions to the registries ────────────────────────────────

pub enum Question {
    Search(Registry, String),
    Newest(Registry, Vec<String>),
}

pub enum Answer {
    /// None if the registry could not be reached.
    Found(String, Option<Vec<Found>>),
    Newest(Vec<(String, String)>),
}

/// One question at a time. Searching does not wait for the other kind.
struct Lane {
    busy: AtomicBool,
    question: AtomicPtr<Question>,
    answer: AtomicPtr<Answer>,
}

const fn lane() -> Lane {
    Lane { busy: AtomicBool::new(false), question: AtomicPtr::new(ptr::null_mut()), answer: AtomicPtr::new(ptr::null_mut()) }
}

static LANES: [Lane; 2] = [lane(), lane()];
static mut WORKERS: [Option<Thread>; 2] = [None, None];

/// The pointer always comes from a box, and whoever swaps it out owns it.
fn take<T>(place: &AtomicPtr<T>) -> Option<T> {
    let value = place.swap(ptr::null_mut(), Ordering::AcqRel);
    (!value.is_null()).then(|| *unsafe { Box::from_raw(value) })
}

/// Gives the question back while an earlier one of its kind is not done.
pub fn ask(question: Question) -> Result<(), Question> {
    let index = matches!(question, Question::Newest(..)) as usize;
    let lane = &LANES[index];
    if lane.busy.swap(true, Ordering::AcqRel) {
        return Err(question);
    }
    drop(take(&lane.answer));
    lane.question.store(Box::into_raw(Box::new(question)), Ordering::Release);
    let entry = if index == 0 { work::<0> } else { work::<1> };
    let thread = Thread::spawn_with_stack(entry, 256 * 1024, "anycode-packages").ok();
    if thread.is_none() {
        let lost = match take(&lane.question) {
            Some(Question::Search(_, words)) => Answer::Found(words, None),
            _ => Answer::Newest(Vec::new()),
        };
        lane.answer.store(Box::into_raw(Box::new(lost)), Ordering::Release);
        lane.busy.store(false, Ordering::Release);
    }
    // Only the interface touches this, and the last worker is done.
    unsafe { (*ptr::addr_of_mut!(WORKERS))[index] = thread };
    Ok(())
}

pub fn answer() -> Option<Answer> {
    LANES.iter().find_map(|lane| take(&lane.answer))
}

fn work<const INDEX: usize>() {
    let lane = &LANES[INDEX];
    let ready = libhttp_client::init();
    let read = |address: &str| {
        let data = if ready { libhttp_client::get(address) } else { None };
        String::from_utf8(data?).ok()
    };
    let answer = match take(&lane.question) {
        Some(Question::Search(registry, words)) => {
            let found = read(&registry.search(&words)).and_then(|text| registry.found(&text));
            Some(Answer::Found(words, found))
        }
        Some(Question::Newest(registry, names)) => {
            let mut all = Vec::new();
            for (address, names) in registry.newest(&names) {
                match read(&address) {
                    Some(text) => all.extend(registry.versions(&names, &text)),
                    // Without a network the others take as long to fail.
                    None => break,
                }
            }
            Some(Answer::Newest(all))
        }
        None => None,
    };
    if let Some(answer) = answer {
        drop(take(&lane.answer));
        lane.answer.store(Box::into_raw(Box::new(answer)), Ordering::Release);
    }
    lane.busy.store(false, Ordering::Release);
}
