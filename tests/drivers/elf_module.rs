//! Host tests of the relocatable module linker. Links a compiled C module
//! into executable memory and runs it. Set ELF_MODULE to check a large object.
extern crate alloc;
#[path = "../../drivers/module/image.rs"]
mod image;
use image::{Module, PAGE};
use std::process::Command;

const SOURCE: &str = r#"
extern int host_add(int, int);
extern int optional(void) __attribute__((weak));
static int counter = 40;
static int zeroed[5000];
static int twice(int v) { return 2 * v; }
static int (*const volatile table[])(int) = { twice };
static const volatile char text[] = "module";
int start(int v) {
    zeroed[4999] += v;
    counter = host_add(counter, table[0](zeroed[4999]));
    return optional ? -1 : counter + text[0];
}
"#;

fn compile(name: &str, source: &str, extra: &[&str]) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("anyos-elf-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (c, o) = (dir.join("m.c"), dir.join("m.o"));
    std::fs::write(&c, source).unwrap();
    let ok = Command::new("cc")
        .args(["-O1", "-c", "-ffreestanding", "-fno-pic", "-mcmodel=small", "-fno-common"])
        .args(["-fcf-protection=none", "-fno-asynchronous-unwind-tables", "-o"])
        .arg(&o).arg(&c).args(extra).status().unwrap().success();
    assert!(ok);
    let data = std::fs::read(&o).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    data
}

extern "C" {
    fn mmap(at: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    fn mprotect(at: *mut u8, len: usize, prot: i32) -> i32;
}
extern "C" fn host_add(a: i32, b: i32) -> i32 { a + b }

#[test]
fn runs_with_separate_permissions() {
    let file = compile("run", SOURCE, &[]);
    let m = Module::parse(&file).unwrap();
    let l = m.layout;
    assert!(l.code > 0 && l.constants > 0 && l.data >= 5);
    // A trampoline keeps the host function inside the 2 GiB call range.
    let len = l.pages() * PAGE;
    let at = unsafe { mmap(core::ptr::null_mut(), len + PAGE, 3, 0x62, -1, 0) }; // private, anonymous, 32bit
    assert!(at as isize > 0);
    let jump = at as u64 + len as u64;
    unsafe {
        let mut code = vec![0x48, 0xb8];
        code.extend((host_add as *const () as u64).to_le_bytes());
        code.extend([0xff, 0xe0]);
        core::ptr::copy_nonoverlapping(code.as_ptr(), jump as *mut u8, code.len());
    }
    let image = unsafe { core::slice::from_raw_parts_mut(at, len) };
    m.link(image, at as u64, &|n| (n == "host_add").then_some(jump)).unwrap();
    unsafe {
        assert_eq!(mprotect(at, l.code * PAGE, 5), 0);
        assert_eq!(mprotect(at.add(l.code * PAGE), l.constants * PAGE, 1), 0);
        assert_eq!(mprotect(jump as *mut u8, PAGE, 5), 0);
        let start: extern "C" fn(i32) -> i32 = core::mem::transmute(m.export("start", at as u64).unwrap());
        assert_eq!(start(1), 42 + 'm' as i32);
        assert_eq!(start(1), 46 + 'm' as i32);
    }
    assert!(m.export("host_add", 0).is_none() && m.export("twice", 0).is_none());
}

#[test]
fn reports_every_missing_symbol() {
    let file = compile("miss", "int a(void); int b(void); int f(void) { return a() + b(); }", &[]);
    let m = Module::parse(&file).unwrap();
    let mut image = vec![0; m.layout.pages() * PAGE];
    let error = m.link(&mut image, 0x10000, &|_| None).unwrap_err();
    assert!(error.ends_with(": a b"), "{error}");
}

#[test]
fn rejects_targets_out_of_range() {
    let file = compile("far", "int a(void); int f(void) { return a() + 1; }", &[]);
    let m = Module::parse(&file).unwrap();
    let mut image = vec![0; m.layout.pages() * PAGE];
    assert!(m.link(&mut image, 0x10000, &|_| Some(1 << 40)).unwrap_err().contains("range"));
}

#[test]
fn damaged_files_never_panic() {
    let file = compile("fuzz", SOURCE, &[]);
    let try_all = |data: &[u8]| {
        if let Ok(m) = Module::parse(data) {
            if m.layout.pages() < 4096 {
                let mut image = vec![0; m.layout.pages() * PAGE];
                let _ = m.link(&mut image, 0x10000, &|_| Some(0x20000));
                let _ = m.export("start", 0x10000);
            }
        }
    };
    for cut in 0..file.len() {
        try_all(&file[..cut]);
    }
    let mut seed = 1u32;
    for _ in 0..20000 {
        let mut data = file.clone();
        for _ in 0..4 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let at = (seed >> 8) as usize % data.len();
            data[at] = seed as u8;
        }
        try_all(&data);
    }
}

#[test]
fn large_object() {
    let Ok(path) = std::env::var("ELF_MODULE") else { return };
    let file = std::fs::read(path).unwrap();
    let m = Module::parse(&file).unwrap();
    let base = 0xffff_ffff_b000_0000;
    let mut image = vec![0; m.layout.pages() * PAGE];
    let asked = std::cell::RefCell::new(std::collections::BTreeSet::new());
    m.link(&mut image, base, &|n| { asked.borrow_mut().insert(n.to_string()); Some(0xffff_ffff_8010_0000) }).unwrap();
    println!("{:?}, {} imports", m.layout, asked.borrow().len());
}
