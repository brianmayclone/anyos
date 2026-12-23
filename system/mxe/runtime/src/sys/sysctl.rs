//! System information.
use super::errno;
use std::ffi::{c_char, c_int, c_long, c_void, CStr};

pub const RELEASE: &str = "23.0.0";
pub const PRODUCT: &str = "14.0";

enum Value {
    Int(i32),
    Long(i64),
    Text(String),
    Bytes(Vec<u8>),
}
use Value::*;

fn processors() -> i32 {
    unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) as i32 }
}
fn memory() -> i64 {
    unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) * libc::sysconf(libc::_SC_PAGESIZE) }
}
fn hostname() -> String {
    let mut name = [0u8; 256];
    unsafe { libc::gethostname(name.as_mut_ptr().cast(), 255) };
    String::from_utf8_lossy(name.split(|&b| b == 0).next().unwrap()).into_owned()
}
fn boot_time() -> Vec<u8> {
    let mut up = unsafe { std::mem::zeroed::<libc::timespec>() };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut up) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    [(now - up.tv_sec).to_le_bytes(), 0i64.to_le_bytes()].concat()
}
/// Vendor and brand come from the processor itself.
fn cpuid(leaves: std::ops::RangeInclusive<u32>) -> String {
    use std::arch::x86_64::__cpuid;
    let mut text = Vec::new();
    for leaf in leaves {
        let r = __cpuid(leaf);
        let words = if leaf == 0 { vec![r.ebx, r.edx, r.ecx] } else { vec![r.eax, r.ebx, r.ecx, r.edx] };
        text.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    }
    String::from_utf8_lossy(&text).trim_matches('\0').trim().to_string()
}

fn by_name(name: &str) -> Option<Value> {
    use std::arch::is_x86_feature_detected as has;
    let feature = |yes: bool| Some(Int(yes as i32));
    if crate::arm64::active() {
        // What a program for Apple processors asks before it uses something.
        match name {
            "hw.machine" => return Some(Text("arm64".into())),
            "hw.cputype" => return Some(Int(libmacho::CPU_ARM64 as i32)),
            "hw.cpusubtype" => return Some(Int(2)),
            "hw.optional.arm64" | "hw.optional.floatingpoint" | "hw.optional.neon" | "hw.optional.AdvSIMD"
            | "hw.optional.armv8_crc32" | "hw.optional.armv8_1_atomics" | "hw.optional.arm.FEAT_LSE" | "hw.optional.arm.FEAT_CRC32" => return Some(Int(1)),
            _ if name.starts_with("hw.optional.") || name.starts_with("machdep.cpu.feature") => return None,
            _ => {}
        }
    }
    Some(match name {
        "kern.ostype" => Text("Darwin".into()),
        "kern.osrelease" => Text(RELEASE.into()),
        "kern.osversion" => Text("23A344".into()),
        "kern.osproductversion" => Text(PRODUCT.into()),
        "kern.version" => Text(format!("Darwin Kernel Version {RELEASE} (MXE on anyOS)")),
        "kern.hostname" => Text(hostname()),
        "kern.argmax" => Int(1 << 20),
        "kern.maxfilesperproc" | "kern.maxfiles" => Int(10240),
        "kern.maxproc" => Int(4096),
        "kern.ngroups" => Int(16),
        "kern.boottime" => Bytes(boot_time()),
        "kern.ipc.somaxconn" => Int(128),
        "hw.machine" => Text("x86_64".into()),
        "hw.model" => Text("anyOS".into()),
        "hw.ncpu" | "hw.activecpu" | "hw.availcpu" | "hw.logicalcpu" | "hw.logicalcpu_max"
        | "hw.physicalcpu" | "hw.physicalcpu_max" | "machdep.cpu.core_count" | "machdep.cpu.thread_count" => Int(processors()),
        "hw.nperflevels" | "hw.packages" => Int(1),
        "hw.memsize" | "hw.memsize_usable" => Long(memory()),
        "hw.pagesize" => Long(4096),
        "hw.byteorder" => Int(1234),
        "hw.cputype" => Int(7),
        "hw.cpu64bit_capable" => Int(1),
        "hw.cachelinesize" => Long(64),
        "hw.l1dcachesize" | "hw.l1icachesize" => Long(32 << 10),
        "hw.l2cachesize" => Long(1 << 20),
        "hw.l3cachesize" => Long(16 << 20),
        "hw.optional.sse2" | "hw.optional.x86_64" => Int(1),
        "hw.optional.sse4_2" => return feature(has!("sse4.2")),
        "hw.optional.avx1_0" => return feature(has!("avx")),
        "hw.optional.avx2_0" => return feature(has!("avx2")),
        "hw.optional.fma" => return feature(has!("fma")),
        "machdep.cpu.vendor" => Text(cpuid(0..=0)),
        "machdep.cpu.brand_string" => Text(cpuid(0x8000_0002..=0x8000_0004)),
        // Not translated.
        "sysctl.proc_translated" => Int(0),
        _ => return None,
    })
}

unsafe fn answer(value: Option<Value>, out: *mut u8, len: *mut usize) -> c_int {
    let bytes = match value {
        None => return errno::fail(libc::ENOENT),
        Some(Int(n)) => n.to_le_bytes().to_vec(),
        Some(Long(n)) => n.to_le_bytes().to_vec(),
        Some(Text(t)) => [t.as_bytes(), &[0]].concat(),
        Some(Bytes(b)) => b,
    };
    if len.is_null() {
        return 0;
    }
    if out.is_null() {
        *len = bytes.len();
        return 0;
    }
    // Callers may read a 64-bit value into 32 bits when it fits.
    let short = bytes.len() == 8 && *len == 4 && bytes[4..] == [0; 4];
    let copied = if short { 4 } else { bytes.len().min(*len) };
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, copied);
    *len = copied;
    if copied < bytes.len() && !short { errno::fail(libc::ENOMEM) } else { 0 }
}

pub unsafe extern "C" fn sysctlbyname(name: *const c_char, out: *mut u8, len: *mut usize, new: *const c_void, _: usize) -> c_int {
    if !new.is_null() {
        return errno::fail(libc::EPERM);
    }
    let name = CStr::from_ptr(name).to_string_lossy();
    let value = by_name(&name);
    if value.is_none() {
        crate::debug!("sysctl {name} is not known");
    }
    answer(value, out, len)
}

pub unsafe extern "C" fn sysctl(mib: *const c_int, count: u32, out: *mut u8, len: *mut usize, new: *const c_void, _: usize) -> c_int {
    if !new.is_null() {
        return errno::fail(libc::EPERM);
    }
    let mib = std::slice::from_raw_parts(mib, count as usize);
    let name = match *mib {
        [1, 1] => "kern.ostype",
        [1, 2] => "kern.osrelease",
        [1, 4] => "kern.version",
        [1, 6] => "kern.maxproc",
        [1, 7] => "kern.maxfiles",
        [1, 8] => "kern.argmax",
        [1, 10] => "kern.hostname",
        [1, 21] => "kern.boottime",
        [1, 29] => "kern.maxfilesperproc",
        [1, 65] => "kern.osversion",
        [6, 1] => "hw.machine",
        [6, 2] => "hw.model",
        [6, 3] => "hw.ncpu",
        [6, 4] => "hw.byteorder",
        [6, 7] => return answer(Some(Int(4096)), out, len),
        [6, 24] => "hw.memsize",
        [6, 25] => "hw.activecpu",
        _ => {
            crate::debug!("sysctl {mib:?} is not known");
            return errno::fail(libc::ENOENT);
        }
    };
    answer(by_name(name), out, len)
}

pub unsafe extern "C" fn sysconf(name: c_int) -> c_long {
    use libc::*;
    let native = match name {
        1 => _SC_ARG_MAX,
        2 => _SC_CHILD_MAX,
        3 => _SC_CLK_TCK,
        4 => _SC_NGROUPS_MAX,
        5 => _SC_OPEN_MAX,
        8 => return 200809,
        26 => _SC_STREAM_MAX,
        27 => _SC_TZNAME_MAX,
        29 => _SC_PAGESIZE,
        56 => return 1024,
        57 => _SC_NPROCESSORS_CONF,
        58 => _SC_NPROCESSORS_ONLN,
        70 | 71 => return 4096,
        72 => return 255,
        73 => return 255,
        85 => return 512,
        93 => return 16384,
        101 => return 128,
        200 => _SC_PHYS_PAGES,
        _ => return errno::fail(EINVAL) as c_long,
    };
    libc::sysconf(native)
}

/// Five fields of 256 bytes.
pub unsafe extern "C" fn uname(out: *mut u8) -> c_int {
    std::ptr::write_bytes(out, 0, 5 * 256);
    let version = format!("Darwin Kernel Version {RELEASE} (MXE on anyOS)");
    for (i, text) in ["Darwin", &hostname(), RELEASE, &version, if crate::arm64::active() { "arm64" } else { "x86_64" }].iter().enumerate() {
        std::ptr::copy_nonoverlapping(text.as_ptr(), out.add(i * 256), text.len().min(255));
    }
    0
}

pub unsafe extern "C" fn confstr(name: c_int, out: *mut c_char, len: usize) -> usize {
    let text = match name {
        1 => c"/usr/bin:/bin:/usr/sbin:/sbin",
        65536..=65538 => c"/tmp/",
        _ => {
            errno::fail(libc::EINVAL);
            return 0;
        }
    };
    if !out.is_null() && len != 0 {
        super::strlcpy(out, text.as_ptr(), len);
    }
    text.to_bytes_with_nul().len()
}
