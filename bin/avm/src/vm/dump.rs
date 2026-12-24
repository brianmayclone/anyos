//! The state of a crashed test machine in a file, to look at it later with GDB.
//!
//! The file starts with `HEAD`, then the size of a text and the text itself,
//! one fact per line. The rest is memory: the number of each page with 32 bits
//! and its 4096 bytes. Pages that are left out are empty.
use super::driver::Library;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

const HEAD: &[u8] = b"anyOSdump 1\n\0\0\0\0";
const PAGE: usize = 4096;

/// What is known apart from memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Facts {
    /// See `driver::Event::Fault`.
    pub regs: [u64; 18],
    /// Page tables.
    pub space: u64,
    /// Bytes of memory.
    pub size: u64,
    /// The kernel gave up by itself.
    pub panic: bool,
    pub libraries: Vec<Library>,
}

impl Facts {
    pub fn head(&self) -> Vec<u8> {
        let list = |numbers: &[u64]| numbers.iter().map(|n| format!(" {n:x}")).collect::<String>();
        let mut text = format!("registers{}\ntables {:x}\nmemory {:x}\n", list(&self.regs), self.space, self.size);
        if self.panic {
            text.push_str("panic\n");
        }
        for library in &self.libraries {
            text.push_str(&format!("library{} {}\n", list(&library.sections), library.name));
        }
        [HEAD, &(text.len() as u32).to_le_bytes(), text.as_bytes()].concat()
    }

    fn parse(text: &str) -> Option<Self> {
        let mut out = Self::default();
        for line in text.lines() {
            let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
            let number = |text: &str| u64::from_str_radix(text, 16).ok();
            match what {
                "registers" => {
                    let list: Vec<u64> = rest.split(' ').map_while(number).collect();
                    out.regs = list.try_into().ok()?;
                }
                "tables" => out.space = number(rest)?,
                "memory" => out.size = number(rest)?,
                "panic" => out.panic = true,
                "library" => {
                    let (sections, name) = rest.rsplit_once(' ').unwrap_or(("", rest));
                    let sections = sections.split(' ').map_while(number).collect();
                    out.libraries.push(Library { name: String::from(name), sections });
                }
                _ => {}
            }
        }
        (out.size > 0).then_some(out)
    }
}

pub struct Dump {
    pub(super) facts: Facts,
    data: Vec<u8>,
    /// Where the pages are in `data`.
    pages: BTreeMap<usize, usize>,
}

impl Dump {
    /// The end may be missing, if the disk was full.
    pub fn parse(data: Vec<u8>) -> Option<Self> {
        let rest = data.strip_prefix(HEAD)?;
        let size = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let facts = Facts::parse(core::str::from_utf8(rest.get(4..4 + size)?).ok()?)?;
        let mut pages = BTreeMap::new();
        let mut at = HEAD.len() + 4 + size;
        while let Some(number) = data.get(at..at + 4).filter(|_| at + 4 + PAGE <= data.len()) {
            pages.insert(u32::from_le_bytes(number.try_into().ok()?) as usize, at + 4);
            at += 4 + PAGE;
        }
        Some(Self { facts, data, pages })
    }

    fn page(&self, place: usize) -> &[u8] {
        const EMPTY: [u8; PAGE] = [0; PAGE];
        self.pages.get(&(place / PAGE)).map_or(&EMPTY, |&at| &self.data[at..at + PAGE])
    }

    /// Returns how much of the range is there.
    pub(super) fn read(&self, addr: u64, out: &mut [u8]) -> usize {
        let entry = |place: usize| {
            let at = place % PAGE & !7;
            u64::from_le_bytes(self.page(place)[at..at + 8].try_into().unwrap())
        };
        let mut done = 0;
        while done < out.len() {
            let at = addr.wrapping_add(done as u64);
            let Some(place) = walk(self.facts.space, at, self.facts.size as usize, entry) else { break };
            let part = &self.page(place)[place % PAGE..];
            let n = part.len().min(out.len() - done);
            out[done..done + n].copy_from_slice(&part[..n]);
            done += n;
        }
        done
    }
}

/// Follows the page tables at `space` to a place in guest RAM of this size.
pub(super) fn walk(space: u64, addr: u64, size: usize, entry: impl Fn(usize) -> u64) -> Option<usize> {
    const PLACE: u64 = 0x000f_ffff_ffff_f000;
    const PRESENT: u64 = 1;
    const LARGE: u64 = 1 << 7;
    let mut table = space & PLACE;
    for shift in [39, 30, 21, 12] {
        let at = (table + (addr >> shift & 511) * 8) as usize;
        let e = entry(Some(at).filter(|at| at + 8 <= size)?);
        if e & PRESENT == 0 {
            return None;
        }
        table = e & PLACE;
        if shift == 12 || e & LARGE != 0 && shift < 39 {
            let inside = (1 << shift) - 1;
            let place = (table & !inside | addr & inside) as usize;
            return (place < size).then_some(place);
        }
    }
    None
}

/// Writes the machine as it was when its kernel failed. False if there was no
/// such failure or the file cannot be written.
#[cfg(not(target_os = "linux"))]
pub(super) fn save(vm: &super::VmInstance, file: &str) -> bool {
    use anyos_std::fs::{self, Write};
    const BLOCK: usize = 1 << 20;
    let Some(facts) = &vm.driver_test.state else { return false };
    let facts = Facts { size: vm.guest_memory_size as u64, libraries: vm.driver_test.libraries.clone(), ..facts.clone() };
    let Ok(mut out) = fs::File::create(file) else { return false };
    let mut block = facts.head();
    block.reserve(BLOCK + PAGE);
    // SAFETY: this is all of the guest's memory, and no processor runs.
    let memory = unsafe { core::slice::from_raw_parts(vm.guest_memory_addr as *const u8, vm.guest_memory_size) };
    for (number, page) in memory.chunks_exact(PAGE).enumerate() {
        if page.iter().any(|b| *b != 0) {
            block.extend((number as u32).to_le_bytes());
            block.extend(page);
        }
        if block.len() >= BLOCK {
            if out.write_all(&block).is_err() {
                drop(out);
                fs::unlink(file);
                return false;
            }
            block.clear();
        }
    }
    out.write_all(&block).is_ok()
}

/// Lets GDB look at a dump through a socket until it leaves. It sees a machine
/// that fails as soon as it continues.
#[cfg(not(target_os = "linux"))]
pub fn serve(dump: Dump, socket: &str) -> Option<()> {
    use libgdbremote::{
        link::{Input, Listener},
        registers::Registers,
        session::{Action, Session},
    };
    const SIGINT: u32 = 2;
    const SIGTRAP: u32 = 5;
    const SIGABRT: u32 = 6;
    const SIGSEGV: u32 = 11;
    let listener = Listener::socket(socket, true)?;
    anyos_std::println!("Waiting for the debugger");
    let link = listener.accept(|| true)?;
    let mut session = Session::new(link, Registers::machine(), 1);
    session.libraries = Some(super::debug::libraries(&dump.facts.libraries));
    session.stopped(SIGINT, "", 1);
    let signal = if dump.facts.panic { SIGABRT } else { SIGSEGV };
    let mut dump = dump;
    // GDB asks for the loaded drivers only when it hears of new ones.
    let mut news = !dump.facts.libraries.is_empty();
    loop {
        match session.link.next() {
            Input::Packet(packet) => match session.packet(&packet, &mut dump) {
                Action::Nothing => {}
                Action::Resume(_) => {
                    match core::mem::take(&mut news) {
                        true => session.stopped(SIGTRAP, "library:;", 1),
                        false => session.stopped(signal, "", 1),
                    }
                    session.report();
                }
                Action::Detach => {
                    session.answer(true);
                    return Some(());
                }
                Action::Kill => return Some(()),
            },
            Input::Closed => return Some(()),
            Input::Interrupt | Input::Nothing => {}
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl libgdbremote::session::Target for Dump {
    fn threads(&self) -> Vec<u32> {
        [1].into()
    }

    fn describe(&self, _: u32) -> String {
        String::from("CPU 0")
    }

    fn registers(&self, _: u32) -> Option<(anyos_std::debug::DebugRegs, libgdbremote::session::FpuState)> {
        let r = &self.facts.regs;
        let regs = anyos_std::debug::DebugRegs {
            rax: r[0], rbx: r[1], rcx: r[2], rdx: r[3], rsi: r[4], rdi: r[5], rbp: r[6], rsp: r[7],
            r8: r[8], r9: r[9], r10: r[10], r11: r[11], r12: r[12], r13: r[13], r14: r[14], r15: r[15],
            // The kernel's own segments.
            rip: r[16], rflags: r[17], cs: 0x08, ss: 0x10, fs_base: 0, gs_base: 0,
        };
        Some((regs, [0; 512]))
    }

    fn read(&self, _: u32, addr: u64, data: &mut [u8]) -> usize {
        self.read(addr, data)
    }

    // What has happened stays as it was.
    fn set_registers(&mut self, _: u32, _: &anyos_std::debug::DebugRegs) -> bool {
        false
    }

    fn set_fpu(&mut self, _: u32, _: &libgdbremote::session::FpuState) -> bool {
        false
    }

    fn write(&mut self, _: u32, _: u64, _: &[u8]) -> bool {
        false
    }

    /// Nothing ever comes there, but GDB may ask.
    fn set_breakpoint(&mut self, _: u32, _: u64, _: bool) -> bool {
        true
    }

    fn attached(&self) -> bool {
        true
    }
}

#[test]
fn addresses_of_a_process_lead_to_memory() {
    let mut ram = [0u64; 5 * 512];
    // 0x401234 with small pages, 0x600000 with a large one
    (ram[512], ram[2 * 512], ram[3 * 512 + 2], ram[3 * 512 + 3]) = (0x2003, 0x3003, 0x4003, 0x20_0083);
    ram[4 * 512 + 1] = 0x8000_0000_0000_1003;
    let find = |addr, size| walk(0x1000, addr, size, |place| ram[place / 8]);
    assert_eq!(find(0x401234, 0x40_0000), Some(0x1234));
    assert_eq!(find(0x612345, 0x40_0000), Some(0x21_2345));
    assert_eq!(find(0x612345, 0x20_0000), None);
    assert_eq!(find(0x402000, 0x40_0000), None);
    assert_eq!(find(0x401234, 0x4000), None);
}

#[test]
fn a_dump_gives_back_the_memory() {
    let mut regs = [0; 18];
    (regs[7], regs[16]) = (0xffff_8000_0000_1000, 0xffff_ffff_8010_0000);
    let libraries = [Library { name: "demo.mod".into(), sections: [0xffff_a000, 0xffff_b000].into() }].into();
    let facts = Facts { regs, space: 0x1000, size: 0x40_0000, panic: true, libraries };
    let mut data = facts.head();
    let mut add = |number: u32, words: &[(usize, u64)]| {
        let mut page = [0; PAGE];
        words.iter().for_each(|(at, word)| page[at * 8..at * 8 + 8].copy_from_slice(&word.to_le_bytes()));
        data.extend(number.to_le_bytes());
        data.extend(page);
    };
    add(1, &[(0, 0x2003)]);
    add(2, &[(0, 0x3003)]);
    add(3, &[(2, 0x4003)]);
    // Two pages next to each other for the program, not in memory. The second
    // one is empty and left out.
    add(4, &[(1, 0x9003), (2, 0x7003)]);
    add(9, &[(511, 0x1122_3344_5566_7788)]);
    let dump = Dump::parse(data.clone()).unwrap();
    assert_eq!(dump.facts, facts);
    let mut out = [1; 16];
    assert_eq!(dump.read(0x401ffc, &mut out), 16);
    assert_eq!(out, [0x44, 0x33, 0x22, 0x11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(dump.read(0x402ffc, &mut out), 4);
    assert_eq!(dump.read(0x800000, &mut out), 0);
    for end in 0..data.len() {
        Dump::parse(data[..end].to_vec());
    }
}
