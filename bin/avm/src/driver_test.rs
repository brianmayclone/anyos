//! Runs a driver under development in a small anyOS with the same kernel.
//! This computer never loads it, so mistakes cannot damage anything here.
use crate::{display, Result};
use anyos_std::{debug, format, fs::{self, Write}, println, process, String};
use avm::{
    driver_log::DriverLog,
    vm::{Debugger, MachineOptions},
};

/// The build makes it from the kernel of this system.
const SYSTEM: &str = "/System/share/avm/driver-test.img.gz";
/// Names of its kernel's functions.
const SYMBOLS: &str = "/System/share/avm/kernel.sym.gz";
const TEMPORARY: &str = "avm-driver-";

/// The disk of the test system. Every test starts with a fresh one.
struct Disk {
    folder: String,
    file: String,
}

impl Disk {
    fn new() -> Result<Self> {
        remove_old();
        // Nobody else has made this folder if this succeeds.
        let folder = format!("/tmp/{TEMPORARY}{}", process::getpid());
        if fs::mkdir(&folder) != 0 {
            return Err("cannot create a temporary folder");
        }
        let disk = Self { file: format!("{folder}/disk.img"), folder };
        if fs::stat(SYSTEM, &mut [0; 7]) != 0 {
            return Err("this anyOS has no test system for drivers");
        }
        if !libzip_client::init() || !libzip_client::gzip_decompress_file(SYSTEM, &disk.file) {
            return Err("the test system cannot be unpacked, is the disk full?");
        }
        Ok(disk)
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        fs::unlink(&self.file);
        fs::unlink(&self.folder);
    }
}

/// Tests that were killed could not remove their files.
fn remove_old() {
    let Ok(entries) = fs::read_dir("/tmp") else { return };
    for entry in entries {
        let Some(id) = entry.name.strip_prefix(TEMPORARY).and_then(|id| id.parse::<u32>().ok()) else { continue };
        let mut info = debug::ThreadInfoEx::default();
        const TERMINATED: u32 = 3;
        let runs = debug::thread_info_ex(id, &mut info) && info.state != TERMINATED;
        if id == process::getpid() || !runs {
            let folder = format!("/tmp/{}", entry.name);
            fs::unlink(&format!("{folder}/disk.img"));
            fs::unlink(&folder);
        }
    }
}

/// `avm driver FILE.mod [SOCKET | -]`. The debugger connects to the socket.
/// With `-` a program has started this, and no person reads hints.
pub fn run(file: &str, socket: Option<&str>) -> Result<()> {
    let name = file.rsplit('/').next().and_then(|n| n.strip_suffix(".mod")).ok_or("a driver file ends with .mod")?;
    let disk = Disk::new()?;
    let mut debugger = match socket {
        None | Some("-") => None,
        Some(path) => Some(Debugger::new(path, true).ok_or("cannot wait for a debugger there")?),
    };
    let options = MachineOptions { memory_mb: 256, cpus: 1, disk: &disk.file, driver: file, ..Default::default() };
    let mut inst = avm::vm::start_machine(options).map_err(|e| {
        println!("{}", e.message());
        "cannot start the test system"
    })?;
    if let Some(debugger) = &mut debugger {
        debugger.attach(&inst).map_err(|_| "cannot debug the test system")?;
        // The debugger finds them next to the driver. It works without, too.
        if let Some((folder, _)) = file.rsplit_once('/') {
            libzip_client::gzip_decompress_file(SYMBOLS, &format!("{folder}/kernel.sym"));
        }
        println!("Waiting for the debugger");
    }
    let everything = format!("{}.log", file.trim_end_matches(".mod"));
    let mut log = DriverLog::new(name);
    let result = drive(&mut inst, debugger.as_mut(), &mut log, &everything, socket.is_none());
    if let Some(debugger) = &mut debugger {
        debugger.ended();
    }
    avm::vm::stop_vm(&inst).map_err(|_| "could not stop the test system")?;
    result?;
    if log.failed {
        println!("The complete kernel log is in {}", everything);
        process::exit(1);
    }
    Ok(())
}

fn drive(
    inst: &mut avm::vm::VmInstance,
    mut debugger: Option<&mut Debugger>,
    log: &mut DriverLog,
    everything: &str,
    hints: bool,
) -> Result<()> {
    let mut file = fs::File::create(everything).ok();
    fs::set_fd_nonblock(0, true);
    if hints {
        println!("Press Enter to unload the driver");
    }
    let mut finishing = false;
    let mut bytes = [0; 32];
    loop {
        let n = fs::read_nonblock(0, &mut bytes);
        if n > 0 && bytes[..n as usize].iter().any(|b| matches!(*b, display::END | b'\r' | b'\n')) {
            // The first time the driver may clean up.
            if finishing {
                return Ok(());
            }
            finishing = true;
            inst.finish_driver();
        }
        let event = avm::vm::poll_runtime(inst, debugger.as_deref_mut()).map_err(|e| {
            println!("{}", e.message());
            "machine error"
        })?;
        let output = inst.console_bytes();
        if !output.is_empty() {
            if let Some(file) = &mut file {
                let _ = file.write(output);
            }
            let text = log.feed(output);
            fs::write(1, text.as_bytes());
            output.clear();
        }
        for note in inst.training_notes() {
            println!("Test device: {}", note);
        }
        if let Some(event) = event {
            println!("The test system stopped: {}", event.summary);
            return Err("unsupported device or CPU state");
        }
        // With a debugger, the crash can still be examined.
        let over = log.crashed && !debugger.as_ref().is_some_and(|d| d.connected());
        if over || inst.powered_off() || inst.reset_requested() {
            return Ok(());
        }
    }
}
