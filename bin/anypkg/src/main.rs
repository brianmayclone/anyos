//! Installs signed packages with one application, see `docs/packages.md`.
//! The Finder opens a `.anypkg` file with this program.
#![no_std]
#![no_main]

use anyos_std::{authorization::Action, format, println, process, String};
use libanypkg::{install, publishers::Computer, Package};

mod window;

anyos_std::entry!(main);

const USAGE: &str = "Usage: anypkg COMMAND
  install FILE        install the application of a package
  info FILE           show what a package contains
  remove APPLICATION  remove an application that came from a package";

pub const HERE: Computer = Computer { system: env!("ANYOS_VERSION"), arch: "x86_64" };

/// Checks a package, before anybody is asked.
pub fn check(path: &str, progress: install::Progress) -> libanypkg::Result<install::Ready> {
    install::check(path, install::APPLICATIONS, &install::trusted()?, &HERE, progress)
}
/// Asks for the approval and installs. May wait for the user.
pub fn put(ready: &install::Ready, progress: install::Progress) -> libanypkg::Result<String> {
    let _approval = Action::Applications.request()?;
    ready.install(progress)
}
pub fn megabytes(bytes: u64) -> String {
    let tenths = bytes.div_ceil(100_000);
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

fn describe(package: &Package) {
    let m = &package.manifest;
    println!("{} {}", m.name, m.version);
    println!("  Identifier: {}", m.id);
    println!("  Publisher:  {}", m.publisher);
    println!("  Rights:     {}", m.rights.join(", "));
    println!("  Size:       {}", megabytes(m.bytes()));
}
fn run(command: &str, subject: &str) -> libanypkg::Result<()> {
    match command {
        "info" => describe(&check(subject, &mut |_| true)?.package),
        "install" => {
            let ready = check(subject, &mut |_| true)?;
            describe(&ready.package);
            println!("Installed {}", put(&ready, &mut |_| true)?);
        }
        "remove" => {
            let name = subject.trim_end_matches('/').trim_end_matches(".app");
            let name = name.strip_prefix(install::APPLICATIONS).map_or(name, |n| n.trim_start_matches('/'));
            if name.is_empty() || name.contains('/') || name.starts_with('.') {
                return Err("Name an application in /Applications.");
            }
            let app = format!("{}/{}.app", install::APPLICATIONS, name);
            install::package_of(&app).ok_or("The application was not installed from a package.")?;
            let _approval = Action::Applications.request()?;
            install::remove(&app)?;
            println!("Removed {}", app);
        }
        _ => println!("{}", USAGE),
    }
    Ok(())
}

fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    // The Finder passes one whole path, spaces included.
    let raw = process::args(&mut buf).trim();
    if raw.starts_with('/') {
        return window::show(raw);
    }
    let (command, subject) = raw.split_once(' ').unwrap_or((raw, ""));
    let subject = subject.trim().trim_matches('"');
    if let Err(reason) = run(if subject.is_empty() { "" } else { command }, subject) {
        println!("anypkg: {}", reason);
        process::exit(1);
    }
}
