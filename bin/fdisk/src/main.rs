#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::partition::{partition_type_name, KNOWN_PARTITION_TYPES};
use anyos_std::{print, println};

/// Read a line from stdin (fd 0) into buf, echoing characters.
/// Returns number of bytes read (excluding newline).
fn read_line(buf: &mut [u8]) -> usize {
    let mut pos = 0usize;
    loop {
        let mut byte = [0u8; 1];
        let n = anyos_std::fs::read(0, &mut byte);
        if n == 0 {
            anyos_std::process::sleep(10);
            continue;
        }
        if n == u32::MAX {
            break;
        }
        match byte[0] {
            b'\n' | b'\r' => {
                print!("\n");
                break;
            }
            8 | 127 => {
                if pos > 0 {
                    pos -= 1;
                    print!("\x08 \x08");
                }
            }
            c if c >= b' ' => {
                if pos < buf.len() {
                    buf[pos] = c;
                    pos += 1;
                    print!("{}", c as char);
                }
            }
            _ => {}
        }
    }
    pos
}
use anyos_std::{format, fs, process, String, Vec};
use libvolume::{
    guest::*,
    prepare, size,
    table::{Edit, Table},
    Device, Result,
};

fn help() {
    println!(
        "fdisk -l [DISK]      List disks and unallocated extents
fdisk DISK           Interactive editor
fdisk create DISK START SIZE [HEX]
fdisk initialize DISK gpt|mbr    Setup only, erases every partition
fdisk resize PART SIZE
fdisk format PART exfat|corefs
fdisk type PART HEX | boot PART | delete PART
fdisk mount PART | unmount PART

Use /dev/sdb or sdb for disks, sdb1 for partitions.
Sizes and offsets are sectors or binary K, M, G (e.g. 128M).
Changes are previews unless --apply is last. Back up first.
Only offline volumes can be edited. Formatting erases data."
    );
}
fn find(name: &str) -> Result<Device> {
    let name = name.strip_prefix("/dev/").unwrap_or(name);
    inventory()?
        .into_iter()
        .find(|d| {
            d.name() == name
                || d.index.is_none()
                    && name.strip_prefix("hd").unwrap_or(name).parse::<u8>().ok() == Some(d.disk)
        })
        .ok_or("Unknown disk or partition. Run fdisk -l.")
}
fn list(which: Option<u8>) -> Result<()> {
    let list = inventory()?;
    for d in list
        .iter()
        .filter(|d| d.index.is_none() && which.is_none_or(|x| x == d.disk))
    {
        let table = Raw::from_disk(d).and_then(|disk| Table::load(&disk)).ok();
        let scheme = match &table {
            Some(t) if t.is_gpt() => "GPT",
            Some(_) => "MBR",
            None => "Read only",
        };
        println!(
            "{}  {} MiB  {}  {}  {}  #{}  {}",
            d.name(),
            d.sectors / 2048,
            scheme,
            if d.removable { "USB/SD" } else { "Disk" },
            d.label,
            d.id,
            d.mount.as_deref().unwrap_or("")
        );
        println!("  Volume       Start       Sectors   Type   Format   Mount");
        for v in list
            .iter()
            .filter(|v| v.disk == d.disk && v.index.is_some())
        {
            let p = table.as_ref().and_then(|t| t.part(v.index.unwrap()).ok());
            let code = p
                .map(|p| format!("{:02X}{}", p.kind, if p.active { "*" } else { " " }))
                .unwrap_or_else(|| String::from(" - "));
            println!(
                "  {:8} {:10} {:13}   {}   {:8} {} #{}",
                v.name(),
                v.start,
                v.sectors,
                code,
                probe(v),
                v.mount.as_deref().unwrap_or(""),
                v.id
            );
        }
        if let Some(t) = table {
            for (start, len) in t.gaps() {
                println!("  Free     {:10} {:13}   {} MiB", start, len, len / 2048);
            }
        }
    }
    Ok(())
}

fn kind(s: &str) -> Result<u8> {
    u8::from_str_radix(s.strip_prefix("0x").unwrap_or(s), 16)
        .map_err(|_| "Expected a hexadecimal MBR type.")
}
fn mount(dev: &Device, action: &str, apply: bool) -> Result<String> {
    if dev.index.is_none() {
        return Err("Select a partition.");
    }
    if action == "unmount" {
        let path = dev.mount.as_deref().ok_or("Already unmounted.")?;
        if matches!(path, "/" | "/boot") {
            return Err("Cannot unmount a system volume.");
        }
        if apply {
            fs::sync();
            if fs::umount(path) != 0 {
                return Err("Could not unmount. Close files and try again.");
            }
        }
        Ok(format!("Unmount {} from {}", dev.name(), path))
    } else {
        if dev.mount.is_some() {
            return Err("Already mounted.");
        }
        let path = format!("/Volumes/{}", dev.name());
        let code = match probe(dev) {
            "CoreFS" => 6,
            "FAT" | "exFAT" => 0,
            "NTFS" => 4,
            _ => return Err("Unknown volume format."),
        };
        if apply {
            fs::mkdir("/Volumes");
            fs::mkdir(&path);
            if fs::mount(&path, &format!("{}", dev.id), code) != 0 {
                return Err("The volume could not be mounted.");
            }
        }
        Ok(format!("Mount {} at {}", dev.name(), path))
    }
}
fn amount(n: u64) -> String {
    if n % 2048 == 0 {
        format!("{} MiB", n / 2048)
    } else {
        format!("{} sectors", n)
    }
}
fn edit(args: &[&str], apply: bool) -> Result<String> {
    let (args, expected) = match args {
        [first @ .., "--expect", id] => (first, Some(*id)),
        _ => (args, None),
    };
    let [action, name, rest @ ..] = args else {
        return Err("Run fdisk --help for syntax.");
    };
    let dev = find(name)?;
    if expected.is_some_and(|s| s != dev.identity()) {
        return Err("Selected volume changed. Refresh first.");
    }
    if matches!(*action, "mount" | "unmount") && rest.is_empty() {
        return mount(&dev, action, apply);
    }
    if let ("initialize", [scheme @ ("gpt" | "mbr")]) = (*action, rest) {
        let disk = setup_disk(&dev)?;
        let guid = if *scheme == "gpt" {
            let mut id = [0; 16];
            if anyos_std::sys::random(&mut id) != 16 { return Err("Missing disk ID."); }
            id[7] = (id[7] & 15) | 0x40;
            id[8] = (id[8] & 63) | 128;
            Some(id)
        } else { None };
        let plan = libvolume::table::installer::initialize(&disk, guid)?;
        if apply { apply_setup(&dev, plan)?; }
        return Ok(format!("Erase ALL partitions on {} ({}) and create an empty {}.",
            dev.name(), amount(dev.sectors), if guid.is_some() { "GPT" } else { "MBR" }));
    }
    let disk = offline(&dev)?;
    let table = Table::load(&disk)?;
    let partition = || dev.index.ok_or("Select a partition such as sdb1.");
    let (op, caption) = match (*action, rest) {
        ("create", [start, n]) | ("create", [start, n, _]) if dev.index.is_none() => {
            let start = size(start)?;
            let n = size(n)?;
            let ty = kind(rest.get(2).unwrap_or(&"07"))?;
            let op = if table.is_gpt() {
                if ty != 7 {
                    return Err("GPT creation supports basic data partitions only.");
                }
                let mut guid = [0; 16];
                if anyos_std::sys::random(&mut guid) != 16 {
                    return Err("No partition identifier available.");
                }
                guid[7] = (guid[7] & 0x0f) | 0x40;
                guid[8] = (guid[8] & 0x3f) | 0x80;
                Edit::CreateGpt(start, n, guid)
            } else {
                Edit::Create(start, n, ty)
            };
            (
                op,
                format!("{}  Create {} at sector {}", dev.name(), amount(n), start),
            )
        }
        ("resize", [n]) => {
            let n = size(n)?;
            (
                Edit::Resize(partition()?, n),
                format!(
                    "Resize {} from {} to {}",
                    dev.name(),
                    amount(dev.sectors),
                    amount(n)
                ),
            )
        }
        ("delete", []) => (
            Edit::Delete(partition()?),
            format!("Delete {} and lose access to all its data", dev.name()),
        ),
        ("boot", []) => (
            Edit::Boot(partition()?),
            format!("Toggle boot flag for {}", dev.name()),
        ),
        ("type", [code]) => (
            Edit::Kind(partition()?, kind(code)?),
            format!(
                "{}  Change type to {} ({})",
                dev.name(),
                code,
                partition_type_name(kind(code)?)
            ),
        ),
        ("format", [fs @ ("exfat" | "corefs")]) => {
            if table.part(partition()?)?.active {
                return Err("Active boot volume is protected.");
            }
            let current = format_target(dev.id as u32, if *fs == "corefs" { 0xcf } else { 7 })?;
            if dev != current {
                return Err("Selected volume changed.");
            }
            if dev.sectors < if *fs == "corefs" { 32768 } else { 257 } {
                return Err("Volume too small for this format.");
            }
            let path = format!("/System/sbin/mkfs.{}", fs);
            if apply {
                let tid =
                    process::spawn(&path, &format!("{} --device {} --label Data", path, dev.id));
                if tid == u32::MAX || tid == 0 || process::waitpid(tid) != 0 {
                    return Err("Format failed. Check the disk before using it.");
                }
            }
            return Ok(format!(
                "Erase all data on {} and format as {}",
                dev.name(),
                fs
            ));
        }
        _ => return Err("Invalid operation or arguments. See fdisk --help."),
    };
    let plan = match op {
        Edit::Delete(index) if setup_target(&dev) => {
            libvolume::table::installer::remove_partition(&disk, index)?
        }
        Edit::Resize(index, sectors) if probe(&dev) == "NTFS" => {
            libvolume::ntfs::prepare_shrink(&disk, index, sectors)?
        }
        _ => prepare(&disk, op)?,
    };
    let detail = if plan.moved_bytes > 0 {
        format!("  Move {} KiB", plan.moved_bytes / 1024)
    } else {
        String::new()
    };
    if apply {
        commit(&dev, plan)?;
    }
    Ok(format!("{}{}", caption, detail))
}

fn prompt(text: &str) -> String {
    print!("{}", text);
    let mut b = [0; 160];
    let len = read_line(&mut b);
    String::from(core::str::from_utf8(&b[..len]).unwrap_or("").trim())
}
fn interactive(disk: Device) -> Result<()> {
    if disk.index.is_some() {
        return Err("Select a physical disk.");
    }
    let mut pending = String::new();
    list(Some(disk.disk))?;
    loop {
        let cmd = prompt("fdisk (h for help)> ");
        let mut dev = disk.clone();
        let command = match cmd.as_str() {
            "p" => {
                list(Some(disk.disk))?;
                continue;
            }
            "q" | "" => return Ok(()),
            "l" => {
                for p in KNOWN_PARTITION_TYPES {
                    println!("{:02X}  {}", p.code, p.name);
                }
                continue;
            }
            "n" => format!(
                "create {} {} {}",
                disk.name(),
                prompt("Start (sectors)> "),
                prompt("Size (e.g. 128M)> ")
            ),
            "d" | "t" | "a" | "r" | "f" => {
                let n = prompt("Partition number> ");
                let Ok(p) = find(&format!("{}{}", disk.name(), n)) else {
                    println!("Invalid partition");
                    continue;
                };
                if p.disk != disk.disk || p.index.is_none() {
                    continue;
                }
                dev = p;
                let name = dev.name();
                match cmd.as_str() {
                    "d" => format!("delete {name}"),
                    "t" => format!("type {name} {}", prompt("Type (hex)> ")),
                    "r" => format!("resize {name} {}", prompt("New size> ")),
                    "f" => format!("format {name} {}", prompt("exfat or corefs> ")),
                    _ => format!("boot {name}"),
                }
            }
            "w" if !pending.is_empty() => {
                let args: Vec<_> = pending.split_ascii_whitespace().collect();
                match edit(&args, true) {
                    Ok(msg) => println!("Saved. {}", msg),
                    Err(e) => println!("Error. {}", e),
                }
                pending.clear();
                continue;
            }
            _ => {
                println!(
                    "p list   n create   d delete   t type   l type list   a boot
r resize   f format   w apply one preview   q discard and quit"
                );
                continue;
            }
        };
        pending = format!("{} --expect {}", command, dev.identity());
        let args: Vec<_> = pending.split_ascii_whitespace().collect();
        match edit(&args, false) {
            Ok(msg) => println!("{}\nBack up first. Enter w to apply or q to discard.", msg),
            Err(e) => {
                println!("Error. {}", e);
                pending.clear();
            }
        }
    }
}

fn run() -> Result<()> {
    let mut b = [0; 1024];
    let raw = process::args(&mut b);
    let mut args: Vec<_> = raw.split_ascii_whitespace().collect();
    match args.as_slice() {
        [] | ["-l"] => list(None),
        ["-l", name] => list(Some(find(name)?.disk)),
        ["-h" | "--help"] => {
            help();
            Ok(())
        }
        [name] => interactive(find(name)?),
        _ => {
            let apply = args.last() == Some(&"--apply");
            if apply {
                args.pop();
            }
            let msg = edit(&args, apply)?;
            println!("VOLUME {} {}", if apply { "OK" } else { "PLAN" }, msg);
            if !apply {
                println!("Preview only. Back up first and append --apply to write.");
            }
            Ok(())
        }
    }
}
fn main() -> u32 {
    if let Err(e) = run() {
        println!("VOLUME ERROR {}", e);
        1
    } else {
        0
    }
}
