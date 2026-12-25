#![no_std]
#![no_main]

use anyos_std::{args, format, fs, println, process, sys, String, Vec};
use libvolume::exfat_check::{check, Findings, Report};
use libvolume::{guest, Device, Disk};

anyos_std::entry!(main);

const USAGE: &str = "Usage: fsck.exfat [--json] DEVICE\n\
    \n\
    Checks an exFAT volume without changing it. DEVICE is a name such as sda2,\n\
    or the number of the volume. --device DEVICE is accepted as well.\n\
    \n\
    Exit status: 0 without errors, 4 with errors, 1 if the check was not possible.";
const TRANSFER: usize = 1024 * 1024;
/// Passes over a mounted volume until one is without errors.
const PASSES: u32 = 3;

struct Volume {
    device: u32,
    sectors: u64,
}

impl Disk for Volume {
    fn sectors(&self) -> u64 {
        self.sectors
    }
    fn read(&self, mut lba: u64, data: &mut [u8]) -> libvolume::Result<()> {
        for part in data.chunks_mut(TRANSFER) {
            let count = (part.len() / libvolume::SECTOR) as u32;
            // The system call takes 32-bit sector numbers.
            if lba + count as u64 > 1 << 32 || sys::disk_read(self.device, lba, count, part) != count {
                return Err("The volume could not be read.");
            }
            lba += count as u64;
        }
        Ok(())
    }
    fn write(&mut self, _: u64, _: &[u8]) -> libvolume::Result<()> {
        Err("The check does not write.")
    }
    fn sync(&self) -> libvolume::Result<()> {
        Ok(())
    }
}

fn main() -> u32 {
    let mut buffer = [0u8; process::ARGS_MAX];
    let argv = args::tokenize(process::args(&mut buffer));
    if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", USAGE);
        return 0;
    }
    match run(&argv) {
        Ok(status) => status,
        Err(message) => {
            println!("fsck.exfat: {}", message);
            1
        }
    }
}

fn run(argv: &[String]) -> Result<u32, String> {
    let (mut name, mut sectors, mut json) = (None, None, false);
    let mut rest = argv.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        let (option, mut value) = match arg.split_once('=') {
            Some((option, value)) if option.starts_with("--") => (option, Some(value)),
            _ => (arg, None),
        };
        match option {
            "--json" => json = true,
            "--device" | "--sectors" => {
                value = value.or_else(|| rest.next());
                let value = value.ok_or_else(|| format!("{option} needs a value"))?;
                if option == "--device" {
                    name = Some(value);
                } else {
                    let count: u64 = value.parse().map_err(|_| "--sectors needs a number")?;
                    sectors = Some(count);
                }
            }
            "--repair" => return Err("repairing exFAT volumes is not supported".into()),
            _ if option.starts_with('-') => return Err(format!("unknown option {option}")),
            _ => name = Some(arg),
        }
    }
    let name = name.ok_or("name the volume to check, for example sda2")?;
    let device = find(&guest::inventory()?, name).ok_or_else(|| format!("no volume {name}"))?;
    let volume = Volume {
        device: device.id as u32,
        sectors: sectors.unwrap_or(device.sectors).min(device.sectors),
    };
    let start = sys::uptime_ms();
    let mut pass = 1;
    let report = loop {
        // The check reads the medium, so changes in memory have to be there.
        fs::sync();
        let report = check(&volume)?;
        // A file that is replaced during the check looks like damage. Real
        // damage is still there in the next pass.
        if report.clean() || device.mount.is_none() || pass == PASSES {
            break report;
        }
        pass += 1;
    };
    let time = sys::uptime_ms().wrapping_sub(start);
    if json {
        print_json(&device, &volume, &report);
    } else {
        print(&device, &report, time as u64);
    }
    Ok(if report.clean() { 0 } else { 4 })
}

fn find(list: &[Device], name: &str) -> Option<Device> {
    let name = name.strip_prefix("/dev/").unwrap_or(name);
    let id = name.parse::<u8>().ok();
    list.iter().find(|d| id == Some(d.id) || d.name() == name).cloned()
}

fn print(device: &Device, report: &Report, time: u64) {
    println!("{}: {} directories, {} files, {} MiB in use, checked in {}.{} s",
        device.name(), report.directories, report.files,
        report.clusters * report.cluster_bytes >> 20, time / 1000, time % 1000 / 100);
    let show = |kind: &str, found: &Findings| {
        for message in &found.messages {
            println!("{}: {}", kind, message);
        }
        let hidden = found.count - found.messages.len() as u64;
        if hidden != 0 {
            println!("{}: {} more", kind, hidden);
        }
    };
    show("error", &report.errors);
    show("warning", &report.warnings);
    if let Some(path) = &device.mount {
        if report.clean() {
            println!("note: the volume is mounted at {}.", path);
        } else {
            println!("note: the volume is mounted at {}. Files that change during the check can appear as errors.", path);
        }
    } else if report.dirty {
        println!("note: the volume was not unmounted cleanly.");
    }
    match report.errors.count {
        0 => println!("{}: no errors", device.name()),
        1 => println!("{}: 1 error", device.name()),
        n => println!("{}: {} errors", device.name(), n),
    }
}

fn print_json(device: &Device, volume: &Volume, report: &Report) {
    let list = |found: &Findings| {
        let quoted: Vec<String> = found.messages.iter()
            .map(|m| anyos_std::json::Value::from(m.as_str()).to_json_string())
            .collect();
        quoted.join(",")
    };
    println!(
        "{{\"device\":{},\"sectors\":{},\"clean\":{},\"mounted\":{},\"directories_checked\":{},\"files_checked\":{},\"clusters_referenced\":{},\"lost_clusters\":{},\"errors\":{},\"warnings\":{},\"error_messages\":[{}],\"warning_messages\":[{}]}}",
        device.id, volume.sectors, report.clean(), device.mount.is_some(), report.directories,
        report.files, report.clusters, report.lost, report.errors.count, report.warnings.count,
        list(&report.errors), list(&report.warnings)
    );
}
