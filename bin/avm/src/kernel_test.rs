//! Starts an anyOS kernel under development from the disk that its build made.
//! This computer keeps running its own kernel, so mistakes cannot damage it.
use crate::{display, driver_test::ROUND, Result};
use anyos_std::{format, fs::{self, Write}, println, process, sys};
use avm::{
    driver_log::DriverLog,
    vm::{Debugger, MachineOptions, VmInstance},
};

/// `avm kernel DISK.img [SOCKET | -]`. The debugger connects to the socket.
/// With `-` a program has started this, and no person reads hints. It gets a
/// file for a recording of where the time goes, or an empty name.
/// `--cpus=N` gives the machine more than one processor.
pub fn run(disk: &str, socket: Option<&str>, recording: &str, cpus: u32) -> Result<()> {
    if fs::stat(disk, &mut [0; 7]) != 0 {
        return Err("cannot find the disk of the kernel, build it first");
    }
    let mut debugger = match socket {
        None | Some("-") => None,
        Some(path) => Some(Debugger::new(path, true).ok_or("cannot wait for a debugger there")?),
    };
    let options = MachineOptions { memory_mb: 512, cpus, disk, kernel_test: true, ..Default::default() };
    let mut inst = avm::vm::start_machine(options).map_err(|e| {
        println!("{}", e.message());
        "cannot start the virtual machine"
    })?;
    if let Some(debugger) = &mut debugger {
        debugger.attach(&inst).map_err(|_| "cannot debug the virtual machine")?;
        println!("Waiting for the debugger");
    } else if socket.is_none() {
        println!("Press Enter to switch the machine off");
    }
    let mut record = None;
    if !recording.is_empty() {
        record = Some(inst.record(recording, false).ok_or("the recording cannot be written")?);
    }
    let mut log = DriverLog::kernel();
    let everything = format!("{}.log", disk.trim_end_matches(".img"));
    let mut file = fs::File::create(&everything).ok();
    let result = drive(&mut inst, debugger.as_mut(), &mut log, &everything, file.as_mut(), record.as_mut());
    if let Some(debugger) = &mut debugger {
        debugger.ended();
    }
    avm::vm::stop_vm(&mut inst).map_err(|_| "could not stop the virtual machine")?;
    result?;
    if log.failed {
        println!("error: The kernel crashed.");
        process::exit(1);
    }
    Ok(())
}

fn drive(
    inst: &mut VmInstance,
    mut debugger: Option<&mut Debugger>,
    log: &mut DriverLog,
    everything: &str,
    mut file: Option<&mut fs::File>,
    mut record: Option<&mut fs::File>,
) -> Result<()> {
    fs::set_fd_nonblock(0, true);
    let mut bytes = [0; 32];
    let mut written = sys::uptime_ms();
    loop {
        let n = fs::read_nonblock(0, &mut bytes);
        let asked = n > 0 && bytes[..n as usize].iter().any(|b| matches!(*b, display::END | b'\r' | b'\n'));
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
        // With a debugger, the crash can still be examined.
        let over = log.crashed && !debugger.as_ref().is_some_and(|d| d.connected()) || inst.powered_off();
        let ends = asked || over || event.is_some() || inst.reset_requested();
        if let Some(file) = &mut record {
            if ends || sys::uptime_ms().wrapping_sub(written) >= ROUND {
                written = sys::uptime_ms();
                let _ = file.write_all(&inst.recorded());
            }
        }
        if let Some(event) = event {
            println!("The machine stopped: {}", event.summary);
            return Err("unsupported device or CPU state");
        }
        if over && log.crashed {
            fs::write(1, inst.crash_places().as_bytes());
            crate::driver_test::save_crash(inst, everything, None);
        }
        if asked || over {
            return Ok(());
        }
        // Three faults in a row reset a processor, too.
        if inst.reset_requested() {
            return Err("the kernel restarted the machine");
        }
    }
}
