//! What /proc says about the whole computer: memory, processors, load and disks.
use super::*;

pub(super) fn linux_proc_meminfo() -> String {
    let total_kb =
        (crate::memory::physical::total_frames() as u64 * crate::memory::FRAME_SIZE as u64) / 1024;
    let free_kb = (crate::memory::physical::free_frame_count() as u64
        * crate::memory::FRAME_SIZE as u64)
        / 1024;
    let buffers_kb = crate::fs::blockcache::buffer_frames() as u64
        * crate::memory::FRAME_SIZE as u64 / 1024;
    let available_kb = (free_kb + buffers_kb).min(total_kb);
    let swap = crate::memory::swap::stats();
    let swap_total_kb = swap.total_pages * crate::memory::FRAME_SIZE as u64 / 1024;
    let swap_free_kb = swap.free_pages * crate::memory::FRAME_SIZE as u64 / 1024;

    format!(
        "MemTotal:        {:>8} kB\n\
MemFree:         {:>8} kB\n\
MemAvailable:   {:>8} kB\n\
Buffers:        {:>8} kB\n\
Cached:                0 kB\n\
SwapCached:            0 kB\n\
Active:                0 kB\n\
Inactive:              0 kB\n\
SwapTotal:      {:>8} kB\n\
SwapFree:       {:>8} kB\n",
        total_kb, free_kb, available_kb, buffers_kb, swap_total_kb, swap_free_kb
    )
}

pub(super) fn linux_proc_system_stat() -> String {
    let threads = crate::task::scheduler::list_threads();
    let ticks: u64 = threads.iter().map(|thread| thread.cpu_ticks as u64).sum();
    let running = threads
        .iter()
        .filter(|thread| thread.state == "running" || thread.state == "ready")
        .count();
    let cpu_count = crate::arch::hal::cpu_count().max(1);
    let per_cpu_ticks = ticks / cpu_count as u64;
    let mut out = format!("cpu  {} 0 0 0 0 0 0 0 0 0\n", ticks,);
    for cpu in 0..cpu_count {
        let cpu_ticks = if cpu + 1 == cpu_count {
            ticks.saturating_sub(per_cpu_ticks * (cpu_count.saturating_sub(1) as u64))
        } else {
            per_cpu_ticks
        };
        let _ = writeln!(out, "cpu{} {} 0 0 0 0 0 0 0 0 0", cpu, cpu_ticks);
    }
    let _ = writeln!(out, "intr 0");
    let _ = writeln!(out, "ctxt {}", threads.len());
    let _ = writeln!(out, "btime {}", boot_time());
    let _ = writeln!(out, "processes {}", threads.len());
    let _ = writeln!(out, "procs_running {}", running);
    let _ = writeln!(out, "procs_blocked 0");
    out
}

pub(super) fn linux_proc_uptime() -> String {
    let ms = crate::syscall::handlers::sys_uptime_ms() as u64;
    let seconds = ms / 1000;
    let centis = (ms % 1000) / 10;
    format!("{}.{:02} {}.{:02}\n", seconds, centis, seconds, centis)
}

/// Split the APIC IDs of the online processors at the SMT and package
/// boundaries reported by CPUID. The ID space can contain holes.
#[cfg(target_arch = "x86_64")]
fn cpu_topology() -> Option<(u32, u32)> {
    use crate::arch::x86::cpuid::cpuid;
    let max = cpuid(0, 0).0;
    for leaf in [0x1f, 0xb] {
        if max < leaf {
            continue;
        }
        let mut smt = 0;
        let mut package = None;
        for level in 0..8 {
            let (eax, ebx, ecx, _) = cpuid(leaf, level);
            let kind = (ecx >> 8) & 0xff;
            if kind == 0 || ebx & 0xffff == 0 {
                break;
            }
            if kind == 1 {
                smt = eax & 31;
            } else {
                package = Some(eax & 31);
            }
        }
        if let Some(width) = package.filter(|&bits| bits >= smt) {
            return Some((smt, width));
        }
    }
    None
}

pub(super) fn linux_proc_cpuinfo() -> String {
    let mut out = String::new();
    let cpu_count = crate::arch::hal::cpu_count().max(1);
    #[cfg(target_arch = "x86_64")]
    let topology = cpu_topology();
    for cpu in 0..cpu_count {
        let (mut cores, mut siblings) = (cpu_count, cpu_count);
        let _ = writeln!(out, "processor\t: {}", cpu);
        #[cfg(target_arch = "x86_64")]
        {
            use crate::arch::x86::{cpuid, pit, smp};
            if let (Some((smt, width)), Some(id)) = (topology, smp::lapic_id_for_cpu(cpu as usize))
            {
                let package = (id as u32) >> width;
                let core = ((id as u32) & ((1 << width) - 1)) >> smt;
                let mut seen = [false; 256];
                siblings = 0;
                cores = 0;
                for other in (0..cpu_count as usize).filter_map(smp::lapic_id_for_cpu) {
                    if (other as u32) >> width == package {
                        siblings += 1;
                        let key = (other as usize) >> smt;
                        if !seen[key] {
                            seen[key] = true;
                            cores += 1;
                        }
                    }
                }
                let _ = writeln!(out, "physical id\t: {}", package);
                let _ = writeln!(out, "core id\t\t: {}", core);
                let _ = writeln!(out, "apicid\t\t: {}", id);
            }
            let vendor = core::str::from_utf8(cpuid::vendor())
                .unwrap_or("")
                .trim_matches('\0');
            let brand = core::str::from_utf8(cpuid::brand())
                .unwrap_or("")
                .trim_matches('\0')
                .trim();
            let _ = writeln!(out, "vendor_id\t: {}", vendor);
            let _ = writeln!(out, "model name\t: {}", brand);
            // Without a cpufreq driver use the calibrated reference clock.
            let khz = pit::tsc_hz() / 1000;
            if khz > 0 {
                let _ = writeln!(out, "cpu MHz\t\t: {}.{:03}", khz / 1000, khz % 1000);
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let _ = writeln!(out, "vendor_id\t: anyOS");
            let _ = writeln!(out, "model name\t: anyOS virtual CPU");
        }
        let _ = writeln!(out, "cpu cores\t: {}", cores);
        let _ = writeln!(out, "siblings\t: {}", siblings);
        #[cfg(target_arch = "x86_64")]
        {
            let _ = write!(out, "flags\t\t:");
            crate::arch::x86::cpuid::linux_flags(&mut out);
            let _ = writeln!(out);
        }
        let _ = writeln!(out);
    }
    out
}

pub(super) fn linux_proc_loadavg() -> String {
    let threads = crate::task::scheduler::list_threads();
    let running = threads
        .iter()
        .filter(|thread| thread.state == "running" || thread.state == "ready")
        .count();
    let last_pid = threads.iter().map(|thread| thread.tid).max().unwrap_or(1);
    format!(
        "0.00 0.00 0.00 {}/{} {}\n",
        running.max(1),
        threads.len().max(1),
        last_pid
    )
}

pub(super) fn linux_proc_partitions() -> String {
    let mut out = String::from("major minor  #blocks  name\n\n");
    for dev in crate::drivers::storage::blockdev::list_devices() {
        let blocks_1k = dev.size_sectors / 2;
        let minor = dev.id as u32;
        let _ = writeln!(out, "   8 {:>5} {:>10} {}", minor, blocks_1k, dev.name());
    }
    out
}

pub(super) fn linux_blockdev_name(dev_id: u8) -> Option<String> {
    crate::drivers::storage::blockdev::get_device(dev_id).map(|dev| dev.name())
}
