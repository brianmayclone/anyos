//! Questions about loaded programs, and small calls of CoreFoundation.
use std::ffi::{c_char, c_int, CStr};

const X86_64: u32 = 0x0100_0007;

/// `NXArchInfo`
#[repr(C)]
pub struct Arch {
    name: *const c_char,
    cpu: u32,
    sub: u32,
    order: c_int,
    description: *const c_char,
}
unsafe impl Sync for Arch {}

pub extern "C" fn local_arch() -> *const Arch {
    static ARCH: Arch = Arch { name: c"x86_64".as_ptr(), cpu: X86_64, sub: 3, order: 1, description: c"Intel x86-64".as_ptr() };
    static ARM64: Arch = Arch { name: c"arm64".as_ptr(), cpu: libmacho::CPU_ARM64, sub: 0, order: 1, description: c"ARM64".as_ptr() };
    if cfg!(target_arch = "aarch64") || crate::arm64::active() { &ARM64 } else { &ARCH }
}
/// Picks from `struct fat_arch` entries in the byte order of the machine.
pub unsafe extern "C" fn best_fat_arch(cpu: u32, _sub: u32, list: *const [u32; 5], count: u32) -> *const [u32; 5] {
    (0..count as usize).map(|i| list.add(i)).find(|&a| (*a)[0] == cpu).unwrap_or(std::ptr::null())
}
pub extern "C" fn main_header() -> usize {
    crate::dyld::api::image_header(0)
}

unsafe fn word(at: usize) -> u32 {
    (at as *const u32).read_unaligned()
}
unsafe fn long(at: usize) -> usize {
    (at as *const usize).read_unaligned()
}
/// Compares a name of at most 16 bytes that ends with a zero if it is shorter.
unsafe fn same(at: usize, name: *const c_char) -> bool {
    libc::strncmp(at as *const c_char, name, 16) == 0
}
unsafe fn segments(header: usize) -> impl Iterator<Item = usize> {
    let mut at = header + 32;
    let count = if header == 0 { 0 } else { word(header + 16) };
    (0..count).filter_map(move |_| {
        let this = at;
        at += word(this + 4) as usize;
        (word(this) == 0x19).then_some(this)
    })
}
pub unsafe extern "C" fn section_of(header: usize, segment: *const c_char, section: *const c_char) -> usize {
    for s in segments(header) {
        // Object files keep all sections in one segment without a name.
        for i in 0..word(s + 64) as usize {
            let at = s + 72 + i * 80;
            if same(at, section) && same(at + 16, segment) {
                return at;
            }
        }
    }
    0
}
pub unsafe extern "C" fn section_data(header: usize, segment: *const c_char, section: *const c_char, size: *mut usize) -> usize {
    let at = section_of(header, segment, section);
    *size = if at == 0 { 0 } else { long(at + 40) };
    if at == 0 { 0 } else { long(at + 32).wrapping_add(slide(header)) }
}
unsafe fn slide(header: usize) -> usize {
    let text = segments(header).find(|&s| same(s + 8, c"__TEXT".as_ptr()));
    text.map_or(0, |s| header.wrapping_sub(long(s + 24)))
}
pub unsafe extern "C" fn segment_data(header: usize, segment: *const c_char, size: *mut usize) -> usize {
    let found = segments(header).find(|&s| same(s + 8, segment));
    *size = found.map_or(0, |s| long(s + 32));
    found.map_or(0, |s| long(s + 24).wrapping_add(slide(header)))
}
pub unsafe extern "C" fn segment_by_name(segment: *const c_char) -> usize {
    segments(main_header()).find(|&s| same(s + 8, segment)).unwrap_or(0)
}
pub unsafe extern "C" fn section_by_name(segment: *const c_char, section: *const c_char) -> usize {
    section_of(main_header(), segment, section)
}

pub extern "C" fn fls(v: c_int) -> c_int {
    32 - v.leading_zeros() as c_int
}
pub extern "C" fn flsl(v: i64) -> c_int {
    64 - v.leading_zeros() as c_int
}

/// The machine's identity, which stays the same between starts.
pub unsafe extern "C" fn host_uuid(out: *mut u8, _timeout: *const libc::timespec) -> c_int {
    let text = ["/etc/machine-id", "/proc/sys/kernel/random/boot_id"].iter().find_map(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let digits: Vec<u8> = text.chars().filter_map(|c| c.to_digit(16)).map(|d| d as u8).chain(std::iter::repeat(0)).take(32).collect();
    for i in 0..16 {
        *out.add(i) = digits[i * 2] << 4 | digits[i * 2 + 1];
    }
    0
}

/// Folders that Apple documents for `NSSearchPathDirectory`: below the home
/// folder, for all users, and of the system.
fn search_path(directory: u32, domain: u32) -> &'static [&'static str] {
    match (directory, domain) {
        (1, 1) => &["~/Applications"], (1, 2) => &["/Applications"], (1, 4) => &["/Network/Applications"], (1, _) => &["/System/Applications"],
        (4, 1) => &["~/Applications/Utilities"], (4, 2) => &["/Applications/Utilities"], (4, 8) => &["/System/Applications/Utilities"],
        (5, 1) => &["~/Library"], (5, 2) => &["/Library"], (5, 4) => &["/Network/Library"], (5, _) => &["/System/Library"],
        (6, 1) => &["~/Developer"], (6, 2) => &["/Developer"],
        (7, 2) => &["/Users"], (7, 4) => &["/Network/Users"],
        (8, 1) => &["~/Library/Documentation"], (8, 2) => &["/Library/Documentation"], (8, 8) => &["/System/Library/Documentation"],
        (9, 1) => &["~/Documents"], (10, 8) => &["/System/Library/CoreServices"], (11, 1) => &["~/Library/Autosave Information"],
        (12, 1) => &["~/Desktop"],
        (13, 1) => &["~/Library/Caches"], (13, 2) => &["/Library/Caches"], (13, 8) => &["/System/Library/Caches"],
        (14, 1) => &["~/Library/Application Support"], (14, 2) => &["/Library/Application Support"],
        (15, 1) => &["~/Downloads"], (16, 1) => &["~/Library/Input Methods"], (16, 2) => &["/Library/Input Methods"], (16, 8) => &["/System/Library/Input Methods"],
        (17, 1) => &["~/Movies"], (18, 1) => &["~/Music"], (19, 1) => &["~/Pictures"],
        (20, 8) => &["/System/Library/Printers/PPDs"], (21, 1) => &["~/Public"],
        (22, 1) => &["~/Library/PreferencePanes"], (22, 2) => &["/Library/PreferencePanes"], (22, 8) => &["/System/Library/PreferencePanes"],
        (100, 1) => &["~/Applications"], (100, 2) => &["/Applications", "/Applications/Utilities"],
        (100, 4) => &["/Network/Applications"], (100, 8) => &["/System/Applications", "/System/Applications/Utilities"],
        (101, 1) => &["~/Library"], (101, 2) => &["/Library"], (101, 4) => &["/Network/Library"], (101, 8) => &["/System/Library"],
        _ => &[],
    }
}
/// The state holds the directory, the domains and the number of the next path.
pub extern "C" fn start_search_path(directory: u32, domains: u32) -> u32 {
    directory & 0xff | (domains & 0xf) << 8 | 1 << 16
}
pub unsafe extern "C" fn next_search_path(state: u32, out: *mut c_char) -> u32 {
    let paths = [1, 2, 4, 8].iter().filter(|&d| state >> 8 & d != 0).flat_map(|&d| search_path(state & 0xff, d));
    match paths.skip((state >> 16) as usize - state.min(1) as usize).next() {
        Some(p) if state != 0 => {
            std::ptr::copy_nonoverlapping(p.as_ptr(), out.cast(), p.len());
            *out.add(p.len()) = 0;
            state + (1 << 16)
        }
        _ => 0,
    }
}

pub extern "C" fn one() -> c_int {
    1
}
/// Text for times and numbers in the C locale, by the numbers of macOS.
pub extern "C" fn langinfo(item: c_int) -> *const c_char {
    const TEXT: [&CStr; 58] = [
        c"UTF-8", c"%a %b %e %H:%M:%S %Y", c"%m/%d/%y", c"%H:%M:%S", c"%I:%M:%S %p", c"AM", c"PM",
        c"Sunday", c"Monday", c"Tuesday", c"Wednesday", c"Thursday", c"Friday", c"Saturday",
        c"Sun", c"Mon", c"Tue", c"Wed", c"Thu", c"Fri", c"Sat",
        c"January", c"February", c"March", c"April", c"May", c"June", c"July", c"August", c"September", c"October", c"November", c"December",
        c"Jan", c"Feb", c"Mar", c"Apr", c"May", c"Jun", c"Jul", c"Aug", c"Sep", c"Oct", c"Nov", c"Dec",
        c"", c"", c"", c"", c"", c".", c"", c"^[yY]", c"^[nN]", c"yes", c"no", c"", c"md",
    ];
    TEXT.get(item as usize).unwrap_or(&c"").as_ptr()
}
/// `QOS_CLASS_DEFAULT`
pub extern "C" fn default_qos() -> u32 {
    0x15
}
pub unsafe extern "C" fn strncasecmp_l(a: *const c_char, b: *const c_char, n: usize, _locale: usize) -> c_int {
    libc::strncasecmp(a, b, n)
}
pub unsafe extern "C" fn strcasecmp_l(a: *const c_char, b: *const c_char, _locale: usize) -> c_int {
    libc::strcasecmp(a, b)
}
pub unsafe extern "C" fn dlopen_preflight(path: *const c_char) -> bool {
    !path.is_null() && crate::dyld::can_load(&CStr::from_ptr(path).to_string_lossy())
}
