#![no_std]
#![no_main]

use anyos_std::{println, process};
use libavm::*;
anyos_std::entry!(main);

mod break_test;
mod clipboard;
mod display;
mod driver_test;
mod kernel_test;
mod kick_test;
mod slot_test;
use libavm::systems;
mod transfer;
mod usb_test;
use avm::{profile, vm::MachineOptions};
type Result<T> = core::result::Result<T, &'static str>;

struct Machine {
    vm: AvmVm,
    ram: *mut u8,
    size: usize,
}

impl Machine {
    fn new(size: usize) -> Result<Self> {
        let vm = Avm::new().create_vm().map_err(|_| "could not create VM")?;
        let ram = process::mmap_large(size);
        let machine = Machine { vm, ram, size };
        if ram.is_null() {
            return Err("not enough memory");
        }
        let region = AvmUserspaceMemoryRegion {
            memory_size: size as u64,
            userspace_addr: ram as u64,
            ..Default::default()
        };
        vm.set_user_memory_region(&region)
            .map_err(|_| "could not map guest RAM")?;
        Ok(machine)
    }

    fn memory(&mut self) -> &mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(self.ram, self.size) }
    }

    fn cpu(&self) -> Result<AvmVcpu> {
        self.vm.create_vcpu(0).map_err(|_| "could not create CPU")
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if self.vm.destroy().is_ok() && !self.ram.is_null() {
            process::munmap_large(self.ram, self.size);
        }
    }
}

fn probe(quiet: bool) -> Result<AvmBackendInfo> {
    let avm = Avm::new();
    avm.require_api_version()
        .map_err(|_| "AVM unavailable or incompatible")?;
    let info = avm.backend_info().map_err(|_| "could not query CPU")?;
    if info.exit_info_size != core::mem::size_of::<AvmExitInfo>() as u32
        || info.regs_size != core::mem::size_of::<AvmRegs>() as u32
        || info.sregs_size != core::mem::size_of::<AvmSregs>() as u32
    {
        return Err("AVM register layout mismatch");
    }
    let backend = match info.backend_kind {
        1 => "Intel VT-x",
        2 => "AMD-V",
        _ => "unavailable",
    };
    if !quiet {
        println!(
            "AVM API {}  {}  max_vcpus={} memory={}",
            info.api_version, backend, info.max_vcpus, info.memory_mib
        );
    }
    Ok(info)
}

fn self_test() -> Result<()> {
    let mut machine = Machine::new(0x20_0000)?;
    let cpu = machine.cpu()?;
    // Real-mode side effects, feature masking and a final halt.
    let bytes = [
        0xb0, 21, 0x04, 21, // MOV AL,21 and ADD AL,21
        0xa2, 0, 0x20, 0xe6, 0xe9, // MOV [2000h],AL and OUT E9h,AL
        0x66, 0xb8, 7, 0, 0, 0, // MOV EAX,7
        0x66, 0x31, 0xc9, // XOR ECX,ECX
        0x0f, 0xa2, 0xf4, // CPUID, HLT
    ];
    machine.memory()[0x1000..0x1000 + bytes.len()].copy_from_slice(&bytes);
    let mut s = cpu.sregs().map_err(|_| "cannot read CPU state")?;
    s.cs_selector = 0;
    s.cs_base = 0;
    s.rip = 0x1000;
    cpu.set_sregs(&s).map_err(|_| "cannot initialize CPU")?;
    let mut io = false;
    let mut cpuid = false;
    for _ in 0..64 {
        let mut exit = AvmExitInfo::default();
        cpu.run(&mut exit).map_err(|_| "VM entry failed")?;
        let mut s = cpu.sregs().map_err(|_| "cannot read CPU state")?;
        match exit.reason {
            1 | 52 => continue,
            30 if !io
                && exit.io_port == 0xe9
                && exit.is_read == 0
                && exit.io_data as u8 == 42
                && s.rip == 0x1007 =>
            {
                s.rip += 2;
                cpu.set_sregs(&s).map_err(|_| "cannot resume CPU")?;
                io = true;
            }
            0x104 if io && !cpuid => {
                if cpu.regs().map_err(|_| "cannot read CPUID")?.rbx & (1 << 18) != 0 {
                    return Err("guest unexpectedly advertises RDSEED");
                }
                cpuid = true;
            }
            12 | 0x105 if io && cpuid && machine.memory()[0x2000] == 42 => {
                memory_test()?;
                kick_test::run()?;
                slot_test::run()?;
                break_test::run()?;
                usb_test::run()?;
                println!("AVM TEST PASS  RAM=42 OUT=42 RDSEED=off HLT");
                return Ok(());
            }
            _ => {
                println!(
                    "VM exit reason={} hw={:#x} rip={:#x}",
                    exit.reason, exit.hw_reason, s.rip
                );
                return Err("unexpected guest state");
            }
        }
    }
    Err("self-test timed out")
}

const TEST_RAM: usize = 64 << 20;

/// A guest that sends the byte at 2000h, with all or half of its memory
/// already given back by this program.
fn unmapped_guest(bytes: usize) -> Result<Machine> {
    let mut machine = Machine::new(TEST_RAM)?;
    // MOV AL,[2000h], OUT E9h,AL, HLT
    machine.memory()[0x1000..0x1006].copy_from_slice(&[0xa0, 0, 0x20, 0xe6, 0xe9, 0xf4]);
    machine.memory()[0x2000] = 42;
    if !process::munmap_large(machine.ram, bytes) {
        return Err("cannot unmap guest RAM");
    }
    machine.size -= bytes;
    machine.ram = if machine.size == 0 {
        core::ptr::null_mut()
    } else {
        unsafe { machine.ram.add(bytes) }
    };
    Ok(machine)
}

/// The guest keeps its memory when the program gives the addresses back, and
/// never sees what the next owner of that memory stores.
fn unmap_test(bytes: usize) -> Result<()> {
    let machine = unmapped_guest(bytes)?;
    let cpu = machine.cpu()?;
    let mut s = cpu.sregs().map_err(|_| "cannot read CPU state")?;
    s.cs_selector = 0;
    s.cs_base = 0;
    s.rip = 0x1000;
    cpu.set_sregs(&s).map_err(|_| "cannot initialize CPU")?;
    let other = process::mmap_large(2 * TEST_RAM);
    if other.is_null() {
        return Err("not enough memory");
    }
    unsafe { core::ptr::write_bytes(other, 0xf4, 2 * TEST_RAM) };
    let mut result = Err("the guest reached memory of somebody else");
    for _ in 0..64 {
        let mut exit = AvmExitInfo::default();
        cpu.run(&mut exit).map_err(|_| "VM entry failed")?;
        match exit.reason {
            1 | 52 => continue,
            30 if exit.io_port == 0xe9 && exit.io_data as u8 == 42 => result = Ok(()),
            _ => {}
        }
        break;
    }
    process::munmap_large(other, 2 * TEST_RAM);
    result
}

fn free_pages() -> u32 {
    let mut words = [0u8; 8];
    anyos_std::sys::sysinfo(0, &mut words);
    u32::from_le_bytes([words[4], words[5], words[6], words[7]])
}

/// Memory comes back after every way a machine can end.
fn memory_test() -> Result<()> {
    let before = free_pages();
    unmap_test(TEST_RAM)?;
    unmap_test(TEST_RAM / 2)?;
    // A program that ends without destroying its machine.
    let child = process::spawn("/System/bin/avm", "avm test abandon");
    if child == u32::MAX || process::waitpid(child) != 0 {
        return Err("the abandoned machine did not start");
    }
    all_back(before)
}

/// Wait until there are as many free pages as `before`. Other programs run
/// meanwhile, so allow for a quarter of `TEST_RAM`.
fn all_back(before: u32) -> Result<()> {
    let limit = (TEST_RAM / 4096 / 4) as u32;
    for _ in 0..50 {
        if before.saturating_sub(free_pages()) < limit {
            return Ok(());
        }
        process::sleep(20);
    }
    Err("memory of a machine was not released")
}

fn linux(input: &str) -> Result<()> {
    let mut kernel = "";
    let mut initrd = "";
    let mut memory = 256;
    let mut disk = "";
    let mut cmd = anyos_std::String::new();
    let tokens = anyos_std::args::tokenize(input);
    let mut args = tokens.iter().skip(1).map(|v| v.as_str());
    while let Some(opt) = args.next() {
        let value = args.next().ok_or("missing value")?;
        match opt {
            "--kernel" => kernel = value,
            "--initrd" => initrd = value,
            "--disk" => disk = value,
            "--memory" => memory = value.parse::<u32>().map_err(|_| "invalid memory size")?,
            "--append" => {
                cmd.push(' ');
                cmd.push_str(value);
                for word in args {
                    cmd.push(' ');
                    cmd.push_str(word);
                }
                break;
            }
            _ => return Err("unknown option"),
        }
    }
    if kernel.is_empty() || !(128..=systems::DIRECT_MIB).contains(&memory) {
        return Err("specify --kernel and 128 to 3072 MiB RAM");
    }
    start(
        MachineOptions {
            memory_mb: memory,
            cpus: 1,
            kernel,
            initrd,
            disk,
            cmdline: &cmd,
            read_only: true,
            ..Default::default()
        },
        0,
        None,
    )
    .map(|_| ())
}

fn boot(input: &str) -> Result<()> {
    let tokens = anyos_std::args::tokenize(input);
    if tokens.len() != 3 || tokens[1] != "--config" {
        return Err("usage: avm boot --config PATH");
    }
    let raw =
        anyos_std::fs::read_to_string(&tokens[2]).map_err(|_| "cannot read machine profile")?;
    let profile = profile::Profile::parse(&raw)?;
    let opts = MachineOptions {
        memory_mb: profile.memory,
        cpus: profile.cpus,
        kernel: profile.kernel,
        initrd: profile.initrd,
        cmdline: profile.append,
        disk: profile.disk,
        disk2: profile.disk2,
        disk3: profile.disk3,
        nics: profile.nics,
        local_clock: profile.local_clock,
        clock_shift: 0,
        iso: profile.iso,
        boot_iso: profile.boot_iso,
        uefi: profile.uefi,
        secure: profile.secure,
        tpm: profile.tpm,
        virtio_graphics: profile.virtio_graphics,
        acceleration: profile.acceleration,
        window: (1024, 768),
        virtio_disks: profile.virtio_disks,
        virtio_network: profile.virtio_network,
        clipboard: profile.clipboard,
        microphone: profile.microphone,
        read_only: false,
        driver: profile.driver,
        program: "",
        arguments: "",
        kernel_test: false,
    };
    avm::vm::sound::set_volume(profile.volume);
    let debugger = if profile.debug.is_empty() {
        None
    } else {
        if !profile.debug.starts_with('/') {
            println!("The debugger can connect at 127.0.0.1:{}", profile.debug);
            println!("Other computers cannot connect. For GDB in the Linux environment");
            println!("use debug=/PATH.");
        }
        Some(avm::vm::Debugger::new(profile.debug, profile.debug_wait).ok_or("cannot wait for a debugger there")?)
    };
    if start(opts, profile.display_shm, debugger)? {
        process::exit(libavm::EXIT_DISK_NEXT);
    }
    Ok(())
}

/// True if a machine that started from its medium should use its disk next.
fn start(opts: MachineOptions<'_>, display: u32, mut debugger: Option<avm::vm::Debugger>) -> Result<bool> {
    let mut screen = display::Display::open(display)?;
    let uniprocessor = if opts.cpus > 1 { "" } else { "nolapic nosmp" };
    let mut frequency = 0;
    if !opts.kernel.is_empty() {
        let start = anyos_std::sys::uptime_ms();
        let ticks = unsafe { core::arch::x86_64::_rdtsc() };
        process::sleep(40);
        let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(start);
        frequency =
            unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(ticks) / elapsed.max(1) as u64;
    }
    let cmd=anyos_std::format!("console=ttyS0,115200 earlycon=uart,io,0x3f8,115200n8 panic=-1 rdinit=/init nokaslr noapic {uniprocessor} acpi=off pci=off noxsave clocksource=tsc tsc=reliable tsc_early_khz={frequency} {}",opts.cmdline);
    println!(
        "AVM START  cpus={} memory={} MiB boot={}",
        opts.cpus,
        opts.memory_mb,
        if !opts.kernel.is_empty() {
            "linux"
        } else if opts.boot_iso {
            "iso"
        } else {
            "disk"
        }
    );
    let mut machine = MachineOptions {
        cmdline: &cmd,
        ..opts
    };
    let mut usb = avm::vm::UsbWorker::default();
    loop {
        let mut inst = avm::vm::start_machine(machine).map_err(|e| {
            println!("AVM CAUSE {}", e.message());
            "cannot initialize VM"
        })?;
        if let Some(debugger) = &mut debugger {
            debugger.attach(&inst).map_err(|_| "cannot debug this machine")?;
        }
        let network = if machine.kernel.is_empty() && machine.nics.contains(&1) {
            avm::vm::NetworkWorker::start()
        } else {
            None
        };
        let graphics = avm::vm::GraphicsWorker::start(&inst).map_err(|e| {
            println!("AVM CAUSE {}", e.message());
            "cannot initialize VM"
        })?;
        if machine.acceleration {
            println!("AVM 3D {}", if graphics.is_some() { "on" } else { "unavailable" });
        }
        let crew = avm::vm::Crew::new(inst, debugger.is_some());
        let result = drive(&crew, &mut screen, &mut usb, debugger.as_mut());
        let mut inst = crew.finish();
        if let Some(network) = network {
            network.stop()
        }
        if let Some(graphics) = graphics {
            graphics.stop()
        }
        let reboot = inst.reset_requested();
        machine.clock_shift = inst.clock_shift();
        machine.window = inst.window().unwrap_or(machine.window);
        avm::vm::stop_vm(&mut inst).map_err(|_| "could not stop VM")?;
        result?;
        if !reboot {
            let disk_next = !machine.boot_iso || inst.dvd_ejected();
            return Ok(opts.boot_iso && !opts.disk.is_empty() && disk_next);
        }
        // Keep installation media attached for the second stage, but prefer
        // the newly installed disk on a guest-driven reset.
        if !machine.disk.is_empty() {
            machine.boot_iso = false;
        }
        println!("AVM RESTART");
    }
}

fn drive(
    crew: &avm::vm::Crew,
    screen: &mut Option<display::Display>,
    usb: &mut avm::vm::UsbWorker,
    mut debugger: Option<&mut avm::vm::Debugger>,
) -> Result<()> {
    let mut parser = display::Input::default();
    anyos_std::fs::set_fd_nonblock(0, true);
    let mut bytes = [0; 128];
    loop {
        let n = anyos_std::fs::read_nonblock(0, &mut bytes);
        let mut access = crew.access();
        let inst = &mut *access;
        if n > 0 && !parser.consume(inst, &bytes[..n as usize]) {
            return Ok(());
        }
        for (number, lend) in inst.take_lend_wishes() {
            usb.lend(number, lend);
        }
        if let Some(display) = screen {
            display.receive(inst);
            display.update(inst);
        }
        if let Some(event) = access.poll(debugger.as_deref_mut()).map_err(|e| {
            println!("AVM CAUSE {}", e.message());
            "machine error"
        })? {
            println!("AVM CAUSE stopped {}", event.summary);
            return Err("unsupported device or CPU state");
        }
        let inst = &mut *access;
        let output = inst.console_bytes();
        if !output.is_empty() {
            anyos_std::fs::write(1, output);
            output.clear();
        }
        if inst.powered_off() || inst.reset_requested() {
            return Ok(());
        }
    }
}
fn run() -> Result<()> {
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let input = process::args(&mut args);
    let cmd = input.split_whitespace().next().unwrap_or("");
    let info = probe(matches!(cmd, "driver" | "kernel"))?;
    if cmd == "info" {
        return Ok(());
    }
    if info.backend_kind == 0 {
        return Err("enable hardware virtualization");
    }
    match cmd {
        // Part of the test: end with a machine that nobody destroys.
        "test" if input.split_whitespace().nth(1) == Some("abandon") => {
            unmapped_guest(TEST_RAM / 2).map(core::mem::forget)
        }
        "test" if input.split_whitespace().nth(1) == Some("stranger") => {
            slot_test::stranger(input.split_whitespace().nth(2).and_then(|n| n.parse().ok()).unwrap_or(0))
        }
        "test" if input.split_whitespace().nth(1) == Some("hoard") => slot_test::hoard(),
        "test" if input.split_whitespace().nth(1) == Some("watched") => break_test::watched(),
        "test" if input.split_whitespace().nth(1) == Some("usb") => usb_test::run(),
        "test"=>self_test(),
        "linux"=>linux(input),
        "boot"=>boot(input),
        "driver"=>{
            let mut tokens = anyos_std::args::tokenize(input);
            // "--test" for all tests, "--test=a,b" for some
            let chosen = |t: &str| t.strip_prefix("--test").filter(|t| t.is_empty() || t.starts_with('=')).map(|t| t.trim_start_matches('=').replace(',', " "));
            let test = tokens.iter().find_map(|t| chosen(t));
            tokens.retain(|t| chosen(t).is_none());
            let test = test.as_deref();
            match &tokens[1..] {
                [file] => driver_test::run(file, None, "", test),
                [file, socket] => driver_test::run(file, Some(socket), "", test),
                [file, none, recording] if none == "-" => driver_test::run(file, Some("-"), recording, test),
                _ => Err("usage: avm driver FILE.mod [SOCKET | - [RECORDING]] [--test[=NAME,...]]"),
            }
        }
        "crash"=>{
            let tokens = anyos_std::args::tokenize(input);
            match &tokens[1..] {
                [file, socket] => driver_test::view_crash(file, socket),
                _ => Err("usage: avm crash FILE.crash SOCKET"),
            }
        }
        "kernel"=>{
            let mut tokens = anyos_std::args::tokenize(input);
            let count = tokens.iter().find_map(|t| t.strip_prefix("--cpus=")).map(|n| n.parse().ok().filter(|n| (1..=16).contains(n)));
            let cpus = count.unwrap_or(Some(1)).ok_or("--cpus needs a number from 1 to 16")?;
            tokens.retain(|t| !t.starts_with("--cpus="));
            match &tokens[1..] {
                [disk] => kernel_test::run(disk, None, "", cpus),
                [disk, socket] => kernel_test::run(disk, Some(socket), "", cpus),
                [disk, none, recording] if none == "-" => kernel_test::run(disk, Some("-"), recording, cpus),
                _ => Err("usage: avm kernel DISK.img [SOCKET | - [RECORDING]] [--cpus=N]"),
            }
        }
        _=>Err("usage: avm info | test | boot --config PATH | driver FILE.mod | kernel DISK.img | crash FILE.crash SOCKET | linux --kernel FILE [--memory MiB] [--initrd FILE] [--disk FILE] [--append OPTIONS]"),
    }
}

fn main() {
    if let Err(message) = run() {
        // These speak to developers, the others also to test scripts.
        let mut args = [0; 1024];
        let args = process::args(&mut args);
        let developer = ["driver", "kernel", "crash"].iter().any(|word| args.starts_with(word));
        println!("{} {}", if developer { "error:" } else { "AVM ERROR" }, message);
        process::exit(1);
    }
}
