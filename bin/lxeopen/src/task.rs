//! The work behind the window. It runs `lxe`, which asks for the approval.
use anyos_std::{format, fs, ipc, process, String, Vec};
use liblxecore::{config::LxeConfig, daemon, local_file::{self, Kind}, readiness};

pub type Result<T> = core::result::Result<T, String>;

/// What a file is and what can be done with it.
pub enum Offer {
    Package { name: String, version: String, installed: Option<String>, bytes: u64, setup: bool },
    Program { image: bool },
}

pub fn check(path: &str) -> Result<Offer> {
    let mut head = [0u8; local_file::HEAD];
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err("The file could not be opened.".into());
    }
    let read = fs::read(fd, &mut head) as usize;
    fs::close(fd);
    let config = LxeConfig::load();
    match local_file::kind(head.get(..read).unwrap_or(&[])) {
        Kind::Debian => {
            let info = local_file::package(&config, path).map_err(|reason| match reason {
                "the package is for another kind of processor" => FOREIGN,
                _ => "The package is damaged. Download it again.",
            })?;
            Ok(Offer::Package {
                installed: local_file::installed_version(&config, &info.package),
                bytes: info.installed_bytes.unwrap_or(info.size) as u64,
                name: info.package,
                version: info.version,
                setup: !ready(&config),
            })
        }
        Kind::Rpm => Err("This package is for Fedora, openSUSE and similar systems. Look for the program as a .deb package or as an AppImage.".into()),
        Kind::Foreign => Err(FOREIGN.into()),
        Kind::Other => Err("This is no Linux package or program that anyOS knows, or the file is damaged.".into()),
        Kind::AppImage | Kind::Program if !ready(&config) => {
            Err("The Linux environment is not set up yet. Install any Linux program from the App Store first.".into())
        }
        Kind::AppImage => Ok(Offer::Program { image: true }),
        Kind::Program => Ok(Offer::Program { image: false }),
    }
}

const FOREIGN: &str = "This program is for computers with another kind of processor. Look for a version for x86-64, which is also called amd64.";

fn ready(config: &LxeConfig) -> bool {
    readiness::shell_availability(config).is_ready()
}

/// Installs the package and returns its application, if it has one.
pub fn install(path: &str, name: &str, setup: bool, progress: &dyn Fn(u32)) -> Result<Option<String>> {
    let share = if setup { 50 } else { 100 };
    if setup {
        run("lxe --progress setup", &|percent| progress(percent / 2))?;
    }
    run(&format!("lxe --progress pkg install \"{path}\""), &|percent| progress(100 - share + percent * share / 100))?;
    Ok(local_file::application(&LxeConfig::load(), name))
}

/// Runs a command and passes its progress on in percent.
fn run(command: &str, progress: &dyn Fn(u32)) -> Result<()> {
    const FAILED: &str = "The package could not be installed.";
    if command.len() >= process::ARGS_MAX {
        return Err("The file path is too long. Move the file to a shorter path.".into());
    }
    let pipe = ipc::pipe_create(&format!("lxeopen-{}", process::getpid()));
    if matches!(pipe, 0 | u32::MAX) {
        return Err(FAILED.into());
    }
    let child = process::spawn_piped("/System/bin/lxe", command, pipe);
    if matches!(child, 0 | u32::MAX) {
        ipc::pipe_close(pipe);
        return Err(FAILED.into());
    }
    let (mut line, mut reason) = (Vec::new(), String::new());
    let mut data = [0; 2048];
    let status = loop {
        let read = ipc::pipe_read(pipe, &mut data);
        if read > 0 && read != u32::MAX {
            for &byte in &data[..read as usize] {
                if byte != b'\n' {
                    if line.len() < 512 {
                        line.push(byte);
                    }
                    continue;
                }
                let text = String::from_utf8_lossy(&line);
                if let Some(percent) = percent(&text) {
                    progress(percent);
                } else if let Some(error) = text.strip_prefix("[ERROR]\tlxe pkg: ") {
                    reason = error.into();
                }
                anyos_std::println!("{}", text);
                line.clear();
            }
            continue;
        }
        let status = process::try_waitpid(child);
        if status != process::STILL_RUNNING {
            break status;
        }
        process::sleep(25);
    };
    ipc::pipe_close(pipe);
    match status {
        0 => Ok(()),
        daemon::APPROVAL_FAILED => Err("An administrator has to allow the installation.".into()),
        _ if reason.starts_with("something that the program needs") => {
            Err("Something that the program needs is missing and could not be loaded. Check the network and try again.".into())
        }
        _ => Err(FAILED.into()),
    }
}

/// The share of an installation that a line of `lxe --progress` stands for.
fn percent(line: &str) -> Option<u32> {
    let mut fields = line.trim_end().strip_prefix("LXE-PROGRESS ")?.split(' ');
    let phase = fields.next()?;
    let done: u64 = fields.next()?.parse().ok()?;
    let total: u64 = fields.next()?.parse().ok()?;
    let part = |weight: u64| if total == 0 { 0 } else { done.min(total) * weight / total };
    match phase {
        "fetch" => Some(part(50) as u32),
        "unpack" => Some(50 + part(47) as u32),
        "finish" => Some(98),
        _ => None,
    }
}

/// Starts a program or an AppImage. Returns the process.
pub fn start(path: &str, image: bool) -> Result<u32> {
    const FAILED: &str = "The program could not be started.";
    let config = LxeConfig::load();
    let inside = local_file::take_in(&config, path)?;
    let windows = image || fs::read_to_vec(path).is_ok_and(|data| local_file::has_windows(&data));
    let tid = if windows {
        // Images unpack themselves, because there is no FUSE for programs.
        let env = if image { "/usr/bin/env APPIMAGE_EXTRACT_AND_RUN=1 " } else { "" };
        process::spawn("/System/bin/lxegui", &format!("lxegui /usr/local/bin/lxe-user {env}\"{inside}\""))
    } else {
        process::launch_app("/Applications/Terminal.app", &format!("Terminal --run lxe run --user \"{inside}\""))
    };
    if matches!(tid, 0 | u32::MAX) { Err(FAILED.into()) } else { Ok(if windows { tid } else { 0 }) }
}
