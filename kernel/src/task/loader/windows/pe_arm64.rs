// What the loader does differently on ARM64, a part of windows.rs.

const IMAGE_FILE_MACHINE_NATIVE: u16 = 0xaa64;

const IMPORT_STUB_SIZE: usize = 20;

static IMPORT_STUBS: [u8; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT] = {
    let mut page = [0; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT];
    let mut slot = 0;
    while slot < IMPORT_STUB_COUNT {
        let code: [u32; IMPORT_STUB_SIZE / 4] = [
            0xaa1e_03e0,                      // mov x0, x30 (return address)
            0x5280_0001 | (slot as u32) << 5, // mov w1, #slot
            0x5280_5fe8,                      // mov w8, #WXE_PRIV_UNRESOLVED_STUB
            0xd400_0001,                      // svc #0 returns zero
            0xd65f_03c0,                      // ret
        ];
        let mut i = 0;
        while i < IMPORT_STUB_SIZE {
            page[slot * IMPORT_STUB_SIZE + i] = code[i / 4].to_le_bytes()[i % 4];
            i += 1;
        }
        slot += 1;
    }
    page
};

/// The same for x64: mov r10, [rsp]; mov edx, slot; mov eax,
/// WXE_PRIV_UNRESOLVED_STUB; syscall; ret and three fillers.
static IMPORT_STUBS_AMD64: [u8; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT] = {
    let code: [u8; IMPORT_STUB_SIZE] =
        [0x4C, 0x8B, 0x14, 0x24, 0xBA, 0, 0, 0, 0, 0xB8, 0xFF, 0x02, 0, 0, 0x0F, 0x05, 0xC3, 0xCC, 0xCC, 0xCC];
    let mut page = [0; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT];
    let mut i = 0;
    while i < page.len() {
        page[i] = if i % IMPORT_STUB_SIZE == 5 { (i / IMPORT_STUB_SIZE) as u8 } else { code[i % IMPORT_STUB_SIZE] };
        i += 1;
    }
    page
};

fn import_stubs(info: &PeImageInfo) -> &'static [u8] {
    if info.amd64 { &IMPORT_STUBS_AMD64 } else { &IMPORT_STUBS }
}

/// The system libraries of a process. A program for x64 sees its own set as
/// System32, where the files of the drive are those for ARM64.
#[derive(Clone, Copy)]
pub(crate) struct Libraries {
    amd64: bool,
}

/// Read-only, from scripts/arm64/build-wxe-amd64.py
const AMD64_LIBRARIES: &str = "/System/Library/WXE/amd64/";

impl Libraries {
    fn of(info: &PeImageInfo) -> Self {
        Self { amd64: info.amd64 }
    }

    /// Those of the current process
    pub(crate) fn of_process() -> Self {
        Self { amd64: crate::syscall::windows::host::present() }
    }

    pub(crate) fn path(self, name: &str) -> String {
        if self.amd64 { alloc::format!("{AMD64_LIBRARIES}{name}") } else { wxe_system32_path(name) }
    }

    /// One process never has libraries of both processors.
    fn fits(self, info: &PeImageInfo) -> Result<(), &'static str> {
        if info.amd64 == self.amd64 { Ok(()) } else { Err(super::FOREIGN_PROGRAM) }
    }

    /// Where a file is that the program names with its whole path. What a setup
    /// put into System32 itself stays there.
    pub(crate) fn named(self, path: String) -> String {
        const SYSTEM32: &str = "/system/var/wxe/drive_c/windows/system32/";
        let lower = path.to_ascii_lowercase();
        match lower.strip_prefix(SYSTEM32).filter(|name| self.amd64 && !name.contains('/')) {
            Some(name) if crate::fs::vfs::stat(&self.path(name)).is_ok() => self.path(name),
            _ => path,
        }
    }

    fn windows_path(path: &str) -> Option<String> {
        path.strip_prefix(AMD64_LIBRARIES).map(|name| alloc::format!("C:\\Windows\\System32\\{name}"))
    }
}

/// First instruction and stack pointer of the program. The runtime calls the
/// libraries and then the program, as `list` tells it.
fn first_thread(
    pd: PhysAddr,
    top: u64,
    list: u64,
    imports: &mut WxeLoadContext,
) -> Result<(u64, u64), &'static str> {
    let stack = (top & !0xF) - 32;
    let module = ensure_wxe_module_loaded(imports, pd, "ntdll.dll")?;
    let exit = resolve_export_by_name(imports, pd, module, "WxeProcessExit", 0)?;
    let start = resolve_export_by_name(imports, pd, module, "WxeProcessStart", 0)?;
    for (slot, value) in (stack..).step_by(8).zip([WXE_PEB_BASE, exit, list]) {
        copy_to_user_pd(pd, slot, &value.to_le_bytes());
    }
    Ok((start, stack))
}

fn copy_to_user_pd(pd_phys: PhysAddr, dst: u64, src: &[u8]) {
    if src.is_empty() {
        return;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    let old = virtual_mem::current_cr3();
    crate::arch::hal::switch_page_table(pd_phys.as_u64());
    // SAFETY: the loader mapped the range writable, and nothing else runs
    // on this processor until its own page table is back.
    unsafe {
        core::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut u8, src.len());
        crate::arch::arm64::mmu::sync_code(dst as *mut u8, src.len());
    }
    crate::arch::hal::switch_page_table(old);
    crate::arch::hal::restore_interrupt_state(saved);
}

const PROCESSOR_ARCHITECTURE: &str = "PROCESSOR_ARCHITECTURE=ARM64";

/// The name of the processor in the environment is that of the program, also
/// if a program for the other one started it. A block without the name was
/// built by the caller and keeps its contents.
fn name_own_processor(entries: &mut [String], info: &PeImageInfo) {
    let own = if info.amd64 { "PROCESSOR_ARCHITECTURE=AMD64" } else { PROCESSOR_ARCHITECTURE };
    let name = |entry: &String| entry.split_once('=').is_some_and(|(name, _)| name.eq_ignore_ascii_case("PROCESSOR_ARCHITECTURE"));
    if let Some(entry) = entries.iter_mut().find(|entry| name(entry)) {
        *entry = String::from(own);
    }
}

fn processor_entries(entries: &mut Vec<String>) {
    let id: u64;
    // SAFETY: reading the identification register changes nothing.
    unsafe { core::arch::asm!("mrs {}, midr_el1", out(reg) id, options(nomem, nostack, preserves_flags)) };
    let (part, variant, revision) = (id >> 4 & 0xfff, id >> 20 & 15, id & 15);
    entries.push(alloc::format!(
        "PROCESSOR_IDENTIFIER=ARMv8 (64-bit) Family 8 Model {part:X} Revision {variant}{revision:02X}"
    ));
    entries.push(String::from("PROCESSOR_LEVEL=8"));
    entries.push(alloc::format!("PROCESSOR_REVISION={part:03x}"));
    let count = crate::arch::hal::cpu_count().clamp(1, 64);
    entries.push(alloc::format!("NUMBER_OF_PROCESSORS={count}"));
}

/// A start value for addresses, different at each start.
fn seed() -> u64 {
    crate::arch::hal::cycles::now()
}
