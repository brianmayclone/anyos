use crate::model::{self, Machine};
use anyos_std::{format, fs, ipc, process, sys, String, Vec};
use libconf_schema::{default_string, manifest, RegistryScope, ServiceSchema};

const AVM: &str = "/System/bin/avm";

fn schema() -> ServiceSchema<'static> {
    const SCHEMA: libconf_schema::RegistryManifest<'static> = manifest(
        "apps/avm",
        RegistryScope::User,
        1,
        &[],
        &[default_string("library", "avm1")],
        &[],
    );
    ServiceSchema::new("avmmanager", &SCHEMA)
}

pub fn load() -> Option<Vec<Machine>> {
    let conf = schema();
    conf.register().ok()?;
    model::decode(&conf.read_string("library")?)
}

/// Attempts on a busy computer, where an answer of confd can come too late
const ATTEMPTS: u32 = 5;

/// Only what is stored in the end counts. An answer that came too late says
/// nothing, and a list that somebody else has changed is not overwritten.
pub fn save(old: &[Machine], new: &[Machine]) -> bool {
    let conf = schema();
    let (old, data) = (model::encode(old), model::encode(new));
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            process::sleep(200);
        }
        match conf.read_string("library") {
            Some(stored) if stored == data => return true,
            Some(stored) if stored == old => {
                if conf.write_string("library", &data).is_err() {
                    anyos_std::println!("avmmanager: attempt {} to save the library failed", attempt + 1);
                }
            }
            Some(_) => return false,
            None => {}
        }
    }
    conf.read_string("library") == Some(data)
}

pub fn home() -> String {
    let uid = process::getuid();
    let mut bytes = [0; 256];
    let len = process::gethomedir(uid, &mut bytes) as usize;
    if let Some(path) = bytes
        .get(..len)
        .and_then(|s| core::str::from_utf8(s).ok())
        .filter(|s| s.starts_with('/'))
    {
        return String::from(path);
    }
    if uid == 0 {
        return String::from("/");
    }
    let len = anyos_std::env::get("HOME", &mut bytes) as usize;
    String::from(
        bytes
            .get(..len)
            .and_then(|s| core::str::from_utf8(s).ok())
            .unwrap_or(""),
    )
}

/// Where new disks go unless the user chooses another folder.
pub fn machine_folder() -> String {
    format!("{}/Virtual Machines", home().trim_end_matches('/'))
}

/// Capacity of a disk image and the space its file needs.
pub fn disk_size(path: &str) -> Option<(u64, u64)> {
    if path.is_empty() {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    // Stat has a 32-bit length. Seek also covers images above 4 GiB.
    let used = fs::lseek64(file.fd(), 0, fs::SEEK_END)?;
    let mut head = [0; 16];
    if fs::lseek64(file.fd(), 0, fs::SEEK_SET) == Some(0)
        && fs::read(file.fd(), &mut head) == 16
        && &head[..8] == b"AVMDISK1"
    {
        return Some((u64::from_le_bytes(head[8..].try_into().ok()?), used));
    }
    Some((used, used))
}

/// A new disk image that no guest has written to yet.
pub fn disk_is_empty(path: &str) -> bool {
    disk_size(path).is_some_and(|(capacity, used)| used <= 512 && capacity > used)
}

fn make_private(dir: &str, name: &str) -> Result<String, &'static str> {
    let path = format!("{}/{}", dir.trim_end_matches('/'), name);
    if !dir.starts_with('/') || path.len() > 230 || fs::mkdir(&path) != 0 {
        return Err("Choose a different folder or name.");
    }
    Ok(path)
}

pub fn create_disk(parent: &str, name: &str, gib: u32) -> Result<String, &'static str> {
    if name.is_empty()
        || name.len() > 64
        || name.starts_with('.')
        || name.contains(['/', '\\', ':'])
        || name.chars().any(|c| c.is_control())
    {
        return Err("Choose a valid disk name.");
    }
    let bytes = model::disk_header(gib).ok_or("Choose a capacity from 1 to 128 GiB.")?;
    // A brand new folder reserves the name without truncating any existing file.
    let folder = make_private(parent, &format!("{}.avm", name))?;
    let path = format!("{}/Disk.avmdisk", folder);
    if fs::lstat(&path, &mut [0; 7]) == 0 {
        return Err("Choose a different folder or name.");
    }
    let fd = fs::open(&path, fs::O_CREATE | fs::O_WRITE | fs::O_SYNC);
    if fd != u32::MAX {
        let written = fs::write(fd, &bytes) == 512 && fs::fsync(fd as i32);
        let closed = fs::close(fd) == 0;
        if written && closed && fs::read_to_vec(&path).is_ok_and(|v| v == bytes) {
            return Ok(path);
        }
    }
    Err("Could not save the disk image.")
}

pub fn check_media(vm: &Machine) -> Result<(), &'static str> {
    for path in vm.paths() {
        let mut stat = [0; 7];
        if !path.is_empty() && (fs::stat(path, &mut stat) != 0 || stat[0] != 0) {
            return Err("A file is missing. Check the media in Settings.");
        }
    }
    Ok(())
}

fn start_file(vm: &Machine, display_id: u32) -> Result<String, &'static str> {
    let cfg = format!("{}display_shm={}\n", vm.boot_config()?, display_id);
    check_media(vm)?;
    // /tmp is cleared at boot. Do not mix transient process arguments into
    // persistent VM settings, nor force long user paths through spawn's 256 B ABI.
    let folder = make_private(
        "/tmp",
        &format!("avm-{}-{}", process::getpid(), sys::uptime_ms()),
    )?;
    let path = format!("{}/start.conf", folder);
    fs::write_bytes(&path, cfg.as_bytes()).map_err(|_| "Could not prepare the boot settings.")?;
    Ok(path)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Task {
    Probe,
    Test,
    Guest,
    Fetch,
}

pub struct Session {
    pub task: Task,
    pub display: Option<crate::display::Display>,
    tid: u32,
    input: u32,
    output: u32,
    path: Option<String>,
    pub log: String,
    plain: crate::plain::Plain,
    pub stopping: bool,
    pub close_after: bool,
}

fn close_pipe(pipe: u32) {
    if !matches!(pipe, 0 | u32::MAX) {
        ipc::pipe_close(pipe);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        close_pipe(self.input);
        close_pipe(self.output);
        if let Some(path) = &self.path {
            fs::unlink(path);
            if let Some((folder, _)) = path.rsplit_once('/') {
                fs::unlink(folder);
            }
        }
    }
}

impl Session {
    fn new(task: Task) -> Session {
        Self {
            task,
            display: None,
            tid: 0,
            input: 0,
            output: 0,
            path: None,
            log: String::new(),
            plain: Default::default(),
            stopping: false,
            close_after: false,
        }
    }
    pub fn fetch(args: &str) -> Result<Session, &'static str> {
        Self::new(Task::Fetch).run("/System/bin/avmfetch", args)
    }
    pub fn spawn(task: Task, vm: Option<&Machine>) -> Result<Session, &'static str> {
        let mut session = Self::new(task);
        let args = match task {
            Task::Probe => String::from("avm info"),
            Task::Fetch => return Err("Use the download assistant."),
            Task::Test => String::from("avm test"),
            Task::Guest => {
                let display = crate::display::Display::new()?;
                let path = start_file(vm.ok_or("Choose a machine.")?, display.id)?;
                session.display = Some(display);
                let cmd = format!("avm boot --config {}", path);
                session.path = Some(path);
                cmd
            }
        };
        session.run(AVM, &args)
    }
    fn run(mut self, program: &str, args: &str) -> Result<Session, &'static str> {
        if args.len() > 255 {
            return Err("This path is too long.");
        }
        let id = process::getpid();
        self.input = ipc::pipe_create(&format!("avm-in-{}", id));
        self.output = ipc::pipe_create(&format!("avm-out-{}", id));
        if matches!(self.input, 0 | u32::MAX) || matches!(self.output, 0 | u32::MAX) {
            return Err("Could not open the serial console.");
        }
        self.tid = process::spawn_streams(program, args, self.output, self.input);
        if self.tid == 0 || self.tid >= u32::MAX - 2 {
            return Err("AVM is unavailable.");
        }
        Ok(self)
    }

    pub fn send(&self, s: &[u8]) -> bool {
        !self.stopping
            && self.task == Task::Guest
            && ipc::pipe_write(self.input, s) == s.len() as u32
    }

    pub fn stop(&mut self) -> bool {
        if self.stopping || self.send(&[3]) {
            self.stopping = true;
            true
        } else {
            false
        }
    }

    // Poll in bounded chunks. A continuously printing guest cannot monopolize
    // the UI, and a child exit never discards data already in the pipe.
    fn drain(&mut self) -> bool {
        let mut buf = [0; 4096];
        let mut changed = false;
        for _ in 0..64 {
            let n = ipc::pipe_read(self.output, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            changed = true;
            let count = n as usize;
            self.plain.push(&String::from_utf8_lossy(&buf[..count]), &mut self.log);
            if self.log.len() > 24576 {
                let mut start = self.log.len() - 16384;
                while !self.log.is_char_boundary(start) {
                    start += 1;
                }
                self.log.drain(..start);
            }
        }
        changed
    }

    pub fn poll(&mut self) -> (bool, Option<u32>) {
        let changed = self.drain();
        let code = process::try_waitpid(self.tid);
        if code == process::STILL_RUNNING || code == process::STOPPED {
            return (changed, None);
        }
        self.drain();
        (true, Some(code))
    }
}
