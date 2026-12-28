//! System information.
use super::errno;
use std::ffi::{c_char, c_int, c_long, c_void, CStr};
use std::sync::Mutex;

pub const RELEASE: &str = "23.6.0";
pub const PRODUCT: &str = "14.7";
pub const BUILD: &str = "23H124";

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
/// `struct xsw_usage`: all, free and used bytes, the size of a page, encrypted.
fn swap() -> Vec<u8> {
    let mut info = unsafe { std::mem::zeroed::<libc::sysinfo>() };
    unsafe { libc::sysinfo(&mut info) };
    let (all, free) = (info.totalswap * info.mem_unit as u64, info.freeswap * info.mem_unit as u64);
    [all.to_le_bytes(), free.to_le_bytes(), (all - free).to_le_bytes(), 4096u64.to_le_bytes()].concat()
}
/// Vendor and brand come from the processor itself.
#[cfg(target_arch = "x86_64")]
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
    #[cfg(target_arch = "x86_64")]
    use std::arch::is_x86_feature_detected as has;
    #[cfg(target_arch = "aarch64")]
    match name {
        "hw.machine" => return Some(Text("arm64".into())),
        "hw.cputype" => return Some(Int(libmacho::CPU_ARM64 as i32)),
        "hw.cpusubtype" => return Some(Int(0)),
        "hw.optional.arm64" | "hw.optional.floatingpoint" | "hw.optional.neon"
        | "hw.optional.AdvSIMD" => return Some(Int(1)),
        _ if name.starts_with("hw.optional.") => return None,
        _ => {}
    }
    #[cfg(target_arch = "x86_64")]
    let feature = |yes: bool| Some(Int(yes as i32));
    if crate::arm64::active() {
        // What a program for Apple processors asks before it uses something.
        match name {
            "hw.machine" => return Some(Text("arm64".into())),
            "hw.cputype" => return Some(Int(libmacho::CPU_ARM64 as i32)),
            "hw.cpusubtype" => return Some(Int(2)),
            "hw.cpufamily" => return Some(Int(0x1b588bb3)), // the first processor of Apple for desktops
            "hw.optional.arm64" | "hw.optional.floatingpoint" | "hw.optional.neon" | "hw.optional.AdvSIMD"
            | "hw.optional.armv8_crc32" | "hw.optional.armv8_1_atomics" | "hw.optional.arm.FEAT_LSE" | "hw.optional.arm.FEAT_CRC32" => return Some(Int(1)),
            // The translator has these instructions, and does not have the others.
            "hw.optional.arm.FEAT_AES" | "hw.optional.arm.FEAT_PMULL" | "hw.optional.arm.FEAT_SHA1" | "hw.optional.arm.FEAT_SHA256"
            | "hw.optional.arm.FEAT_SHA512" | "hw.optional.arm.FEAT_SHA3" | "hw.optional.armv8_2_sha512" | "hw.optional.armv8_2_sha3"
            | "hw.optional.arm.FEAT_DotProd" | "hw.optional.arm.FEAT_FCMA" | "hw.optional.arm.FEAT_LRCPC" | "hw.optional.arm.FEAT_FlagM" => return Some(Int(1)),
            "hw.optional.arm.FEAT_I8MM" | "hw.optional.arm.FEAT_BF16" | "hw.optional.arm.FEAT_FHM" | "hw.optional.arm.FEAT_RDM"
            | "hw.optional.arm.FEAT_SME" | "hw.optional.arm.FEAT_SME2" | "hw.optional.arm.FEAT_SME_I16I64" => return Some(Int(0)),
            _ if name.starts_with("hw.optional.") || name.starts_with("machdep.cpu.feature") => return None,
            _ => {}
        }
    }
    Some(match name {
        "kern.ostype" => Text("Darwin".into()),
        "kern.osrelease" => Text(RELEASE.into()),
        "kern.osversion" => Text(BUILD.into()),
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
        "hw.model" | "hw.product" => Text("anyOS".into()),
        "hw.ncpu" | "hw.activecpu" | "hw.availcpu" | "hw.logicalcpu" | "hw.logicalcpu_max"
        | "hw.physicalcpu" | "hw.physicalcpu_max" | "machdep.cpu.core_count" | "machdep.cpu.thread_count"
        | "hw.perflevel0.logicalcpu" | "hw.perflevel0.logicalcpu_max" | "hw.perflevel0.physicalcpu"
        | "hw.perflevel0.physicalcpu_max" => Int(processors()),
        // Memory is not short: 1 is the normal state, and all of it is free.
        "kern.memorystatus_vm_pressure_level" => Int(1),
        "kern.memorystatus_level" => Int(100),
        "hw.nperflevels" | "hw.packages" => Int(1),
        "hw.memsize" | "hw.memsize_usable" => Long(memory()),
        "hw.pagesize" => Long(super::pages::size() as i64),
        "vm.swapusage" => Bytes(swap()),
        "hw.byteorder" => Int(1234),
        "hw.cputype" => Int(7),
        "hw.cpu64bit_capable" => Int(1),
        "hw.cachelinesize" => Long(64),
        "hw.l1dcachesize" | "hw.l1icachesize" => Long(32 << 10),
        "hw.l2cachesize" => Long(1 << 20),
        "hw.l3cachesize" => Long(16 << 20),
        #[cfg(target_arch = "x86_64")]
        "hw.optional.sse2" | "hw.optional.x86_64" => Int(1),
        #[cfg(target_arch = "x86_64")]
        "hw.optional.sse4_2" => return feature(has!("sse4.2")),
        #[cfg(target_arch = "x86_64")]
        "hw.optional.avx1_0" => return feature(has!("avx")),
        #[cfg(target_arch = "x86_64")]
        "hw.optional.avx2_0" => return feature(has!("avx2")),
        #[cfg(target_arch = "x86_64")]
        "hw.optional.fma" => return feature(has!("fma")),
        #[cfg(target_arch = "x86_64")]
        "machdep.cpu.vendor" => Text(cpuid(0..=0)),
        #[cfg(target_arch = "x86_64")]
        "machdep.cpu.brand_string" => Text(cpuid(0x8000_0002..=0x8000_0004)),
        // Not translated.
        "sysctl.proc_translated" => Int(0),
        // The processor tells whether anyOS itself runs in a virtual machine.
        #[cfg(target_arch = "x86_64")]
        "kern.hv_vmm_present" => Int((std::arch::x86_64::__cpuid(1).ecx >> 31) as i32),
        // Programs cannot ask an ARM64 processor.
        #[cfg(target_arch = "aarch64")]
        "kern.hv_vmm_present" => Int(0),
        _ => return None,
    })
}

/// `struct kinfo_proc` of one process: when it began, its number, its name, its
/// parent, group and user. Not traced, as nothing on macOS could do that here.
fn process(pid: i32) -> Option<Vec<u8>> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (name, rest) = text.split_once('(')?.1.rsplit_once(") ")?;
    let field: Vec<&str> = rest.split(' ').collect();
    let number = |n: usize| field.get(n).and_then(|f| f.parse::<i64>().ok()).unwrap_or(0);
    let user = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(format!("/proc/{pid}")).ok()?);
    let mut all = vec![0u8; 648];
    let mut put = |at: usize, bytes: &[u8]| all[at..at + bytes.len()].copy_from_slice(bytes);
    let boot = i64::from_le_bytes(boot_time()[..8].try_into().unwrap());
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1);
    put(0, &(boot + number(19) / ticks).to_le_bytes());
    put(32, &0x4004i32.to_le_bytes()); // 64 bits, in memory
    put(36, &[match field[0] { "Z" => 5, "T" | "t" => 4, "S" | "D" => 3, _ => 2 }]);
    put(40, &pid.to_le_bytes());
    put(243, &name.as_bytes()[..name.len().min(16)]);
    for at in [392, 396, 420] {
        put(at, &user.to_le_bytes());
    }
    put(560, &(number(1) as i32).to_le_bytes());
    put(564, &(number(2) as i32).to_le_bytes());
    Some(all)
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

const NUMBERS: [(c_int, c_int, &str); 23] = [
    (1, 1, "kern.ostype"), (1, 2, "kern.osrelease"), (1, 4, "kern.version"), (1, 6, "kern.maxproc"),
    (1, 7, "kern.maxfiles"), (1, 8, "kern.argmax"), (1, 10, "kern.hostname"), (1, 21, "kern.boottime"),
    (1, 29, "kern.maxfilesperproc"), (1, 65, "kern.osversion"), (6, 1, "hw.machine"), (6, 2, "hw.model"), (6, 27, "hw.product"),
    (6, 3, "hw.ncpu"), (6, 4, "hw.byteorder"), (6, 7, "hw.pagesize"), (6, 24, "hw.memsize"), (6, 25, "hw.activecpu"),
    (6, 16, "hw.cachelinesize"), (6, 17, "hw.l1icachesize"), (6, 18, "hw.l1dcachesize"), (6, 20, "hw.l2cachesize"), (2, 5, "vm.swapusage"),
];
/// Other names get a number of ours when somebody asks for it.
const OURS: c_int = 0x4d58;
static NAMED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn number_of(name: &str) -> Option<[c_int; 2]> {
    if let Some(n) = NUMBERS.iter().find(|n| n.2 == name) {
        return Some([n.0, n.1]);
    }
    if by_name(name).is_none() {
        crate::debug!("sysctl {name} is not known");
        return None;
    }
    let mut named = NAMED.lock().unwrap();
    let at = named.iter().position(|n| n == name).unwrap_or_else(|| {
        named.push(name.to_owned());
        named.len() - 1
    });
    Some([OURS, at as c_int])
}
fn name_of(numbers: [c_int; 2]) -> Option<String> {
    if numbers[0] == OURS {
        return NAMED.lock().unwrap().get(numbers[1] as usize).cloned();
    }
    NUMBERS.iter().find(|n| [n.0, n.1] == numbers).map(|n| n.2.to_owned())
}

/// The numbers for `sysctl` that stand for a name.
pub unsafe extern "C" fn sysctlnametomib(name: *const c_char, out: *mut c_int, len: *mut usize) -> c_int {
    let name = CStr::from_ptr(name).to_string_lossy();
    let Some(found) = number_of(&name) else { return errno::fail(libc::ENOENT) };
    if *len < 2 {
        return errno::fail(libc::ENOMEM);
    }
    (*out, *out.add(1), *len) = (found[0], found[1], 2);
    0
}

pub unsafe extern "C" fn sysctl(mib: *const c_int, count: u32, out: *mut u8, len: *mut usize, new: *const c_void, new_len: usize) -> c_int {
    let mib = std::slice::from_raw_parts(mib, count as usize);
    if !new.is_null() {
        // Go asks for the numbers of a name this way.
        if *mib != [0, 3] {
            return errno::fail(libc::EPERM);
        }
        let name = std::slice::from_raw_parts(new.cast::<u8>(), new_len);
        let name = String::from_utf8_lossy(name.split(|&b| b == 0).next().unwrap());
        let found = number_of(&name).map(|n| Bytes(n.iter().flat_map(|n| n.to_le_bytes()).collect()));
        return answer(found, out, len);
    }
    match *mib {
        // The folders of the standard programs.
        [8, 1] => answer(Some(Text("/usr/bin:/bin:/usr/sbin:/sbin".into())), out, len),
        [6, 7] => answer(Some(Int(4096)), out, len),
        // Without such a process the answer is empty.
        [1, 14, 1, pid] => answer(Some(Bytes(process(pid).unwrap_or_default())), out, len),
        [one, two] if name_of([one, two]).is_some() => answer(by_name(&name_of([one, two]).unwrap()), out, len),
        _ => {
            crate::debug!("sysctl {mib:?} is not known");
            errno::fail(libc::ENOENT)
        }
    }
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
        29 => return super::pages::size() as c_long,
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
    for (i, text) in ["Darwin", &hostname(), RELEASE, &version, if cfg!(target_arch = "aarch64") || crate::arm64::active() { "arm64" } else { "x86_64" }].iter().enumerate() {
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

/// Major, minor and patch number.
pub unsafe extern "C" fn os_system_version(out: *mut [u32; 3]) -> std::ffi::c_int {
    let mut parts = PRODUCT.split('.').map(|p| p.parse().unwrap_or(0));
    *out = std::array::from_fn(|_| parts.next().unwrap_or(0));
    0
}
