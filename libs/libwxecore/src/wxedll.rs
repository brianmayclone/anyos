use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

const IMAGE_DOS_SIGNATURE: u16 = 0x5A4D;
const IMAGE_NT_SIGNATURE: u32 = 0x0000_4550;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_EXECUTABLE_IMAGE: u16 = 0x0002;
const IMAGE_FILE_LARGE_ADDRESS_AWARE: u16 = 0x0020;
const IMAGE_FILE_DLL: u16 = 0x2000;
const IMAGE_NT_OPTIONAL_HDR64_MAGIC: u16 = 0x20B;
const IMAGE_SUBSYSTEM_WINDOWS_CUI: u16 = 3;
const IMAGE_SCN_CNT_CODE: u32 = 0x0000_0020;
const IMAGE_SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;

const FILE_ALIGNMENT: u32 = 0x200;
const SECTION_ALIGNMENT: u32 = 0x1000;
const PE_OFFSET: usize = 0x80;
const OPTIONAL_HEADER_SIZE: usize = 0xF0;
const HEADER_SIZE: usize = 0x200;
const TEXT_RVA: u32 = 0x1000;
const TEXT_RAW: u32 = HEADER_SIZE as u32;
const EXPORT_DIR_INDEX: usize = 0;
const DATA_DIR_COUNT: usize = 16;
const WXE_PROCESS_BLOCK_BASE: u64 = 0x0000_7FFE_E000_0000;
const WXE_PEB_BASE: u64 = 0x0000_7FFE_E000_1000;
// CRT scratch area inside the process block (must match `task::loader::windows`).
const WXE_CRT_SCRATCH_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x7000;
const WXE_ARGC_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x08;
const WXE_ARGV_PTR_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x10;
/// Pointers to the command lines, which lie outside the process block.
const WXE_CMDLINE_A_PTR_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x800;
const WXE_CMDLINE_W_PTR_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x808;
/// Pointers to the environment blocks and vectors, UTF-8 first.
const WXE_ENVIRONMENT_PTRS: u64 = WXE_CRT_SCRATCH_BASE + 0x810;
const WXE_IOB_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x80;
const WXE_CRT_DATA: u64 = WXE_CRT_SCRATCH_BASE + 0x600;

#[derive(Clone)]
struct ExportDef {
    name: String,
    kind: ExportKind,
}

#[derive(Clone)]
enum ExportKind {
    Code(Vec<u8>),
    Forward(String),
    /// Code that jumps through the import table: library and function.
    Import(String, String),
    /// The entry through which the kernel hands library calls back, see
    /// `library_call_entry`.
    LibraryEntry,
}

pub fn build_profile_dll(dll_name: &str, manifests: &[&str], ordinal_seed: u32) -> Vec<u8> {
    let mut exports = collect_exports(dll_name, manifests);
    if exports.is_empty() {
        exports.push(ExportDef {
            name: String::from("WxeDllPresent"),
            kind: ExportKind::Code(return_u32(1)),
        });
    }
    exports.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    // sort_by is stable. Preserve the first manifest's implementation.
    exports.dedup_by(|a, b| a.name == b.name);

    let image_base = dll_image_base(dll_name, ordinal_seed);
    let mut text = Vec::new();
    let mut function_rvas = Vec::new();
    for export in &exports {
        match &export.kind {
            ExportKind::Code(code) => {
                let off = text.len() as u32;
                text.extend_from_slice(code);
                function_rvas.push(TEXT_RVA + off);
            }
            ExportKind::Forward(_) => function_rvas.push(0),
            ExportKind::Import(..) => {
                function_rvas.push(TEXT_RVA + text.len() as u32);
                if is_nt_service(&export.name) {
                    text.extend_from_slice(&nt_syscall_stub(0)); // number follows with the slot
                } else {
                    text.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0, 0xcc, 0xcc]); // jmp [rip + slot]
                }
            }
            ExportKind::LibraryEntry => {
                function_rvas.push(TEXT_RVA + text.len() as u32);
                text.extend_from_slice(&library_call_entry());
            }
        }
    }
    if text.is_empty() {
        text.push(0xC3);
    }

    // Generated thunks use RVAs or process-wide ABI addresses. There
    // are no image-relative absolute pointers to adjust. Emit one empty
    // relocation block so the loader can move the DLL without treating a
    // genuinely fixed third-party image as position independent.
    let reloc_offset = align_up_u32(text.len() as u32, 4);
    text.resize(reloc_offset as usize, 0);
    text.extend_from_slice(&TEXT_RVA.to_le_bytes());
    text.extend_from_slice(&8u32.to_le_bytes());
    let text_virtual_size = text.len() as u32;
    let text_raw_size = align_up_u32(text_virtual_size, FILE_ALIGNMENT);
    let edata_rva = TEXT_RVA + align_up_u32(text_virtual_size, SECTION_ALIGNMENT);
    let edata_raw = TEXT_RAW + text_raw_size;
    let mut edata = build_export_section(dll_name, &exports, edata_rva, &mut function_rvas);
    let export_size = edata.len() as u32;
    // Keep resources in the read-only section, outside the range that
    // loaders interpret as export forwarder strings.
    let mut resources = (0, 0);
    if dll_name.eq_ignore_ascii_case("kernel32.dll") || dll_name.eq_ignore_ascii_case("kernelbase.dll") {
        let start = align_up_u32(export_size, 4);
        let rva = edata_rva + start;
        edata.resize(start as usize, 0);
        append_profile_version(&mut edata, rva);
        resources = (rva, edata.len() as u32 - start);
    }
    let start = align_up_u32(edata.len() as u32, 8);
    edata.resize(start as usize, 0);
    let imports = append_imports(&mut edata, edata_rva, &exports, &function_rvas, &mut text);
    let edata_virtual_size = edata.len() as u32;
    let edata_raw_size = align_up_u32(edata_virtual_size, FILE_ALIGNMENT);
    let size_of_image = align_up_u32(edata_rva + edata_virtual_size, SECTION_ALIGNMENT);

    let mut image = vec![0u8; (edata_raw + edata_raw_size) as usize];
    write_headers(
        &mut image,
        dll_name,
        image_base,
        text_virtual_size,
        text_raw_size,
        edata_rva,
        edata_virtual_size,
        edata_raw,
        edata_raw_size,
        size_of_image,
        export_size,
        resources,
        imports,
    );
    copy_at(&mut image, TEXT_RAW as usize, &text);
    copy_at(&mut image, edata_raw as usize, &edata);
    image
}

/// Write the import tables of all `Import` exports behind the export data and
/// point their jumps at the address slots. Returns the directory entry. The
/// loader fills the slots before it applies the section protection.
fn append_imports(
    out: &mut Vec<u8>,
    base_rva: u32,
    exports: &[ExportDef],
    function_rvas: &[u32],
    text: &mut [u8],
) -> (u32, u32) {
    let mut libraries: Vec<(&str, Vec<(&str, u32)>)> = Vec::new();
    for (export, &rva) in exports.iter().zip(function_rvas) {
        let ExportKind::Import(dll, name) = &export.kind else { continue };
        match libraries.iter_mut().find(|(known, _)| known == dll) {
            Some((_, names)) => names.push((name, rva)),
            None => libraries.push((dll, vec![(name, rva)])),
        }
    }
    if libraries.is_empty() {
        return (0, 0);
    }
    let directory = out.len();
    let size = (libraries.len() + 1) * 20;
    out.resize(directory + size, 0);
    for (index, (dll, names)) in libraries.iter().enumerate() {
        let table = align_up_u32(out.len() as u32, 8) as usize;
        let bytes = (names.len() + 1) * 8;
        out.resize(table + bytes * 2, 0); // lookup table, then address slots
        for (i, (name, thunk)) in names.iter().enumerate() {
            let hint = align_up_u32(out.len() as u32, 2) as usize;
            out.resize(hint + 2, 0);
            push_cstr(out, name);
            let slot = table + bytes + i * 8;
            put_u64(out, table + i * 8, base_rva as u64 + hint as u64);
            put_u64(out, slot, base_rva as u64 + hint as u64);
            let jump = (thunk - TEXT_RVA) as usize;
            if text[jump] == 0xff {
                put_u32(text, jump + 2, base_rva + slot as u32 - (thunk + 6));
            } else {
                assert!(*dll == RUNTIME, "services are numbered by the table of one library");
                put_u32(text, jump + 4, LIBRARY_CALLS + i as u32);
            }
        }
        let entry = exports.iter().position(|e| matches!(e.kind, ExportKind::LibraryEntry));
        if let Some(entry) = entry.filter(|_| *dll == RUNTIME) {
            let code = (function_rvas[entry] - TEXT_RVA) as usize;
            put_u32(text, code + LIBRARY_COUNT, names.len() as u32);
            let next = function_rvas[entry] + LIBRARY_TABLE as u32 + 4;
            put_u32(text, code + LIBRARY_TABLE, base_rva + (table + bytes) as u32 - next);
        }
        let name = push_cstr(out, dll);
        let entry = directory + index * 20;
        put_u32(out, entry, base_rva + table as u32);
        put_u32(out, entry + 12, base_rva + name as u32);
        put_u32(out, entry + 16, base_rva + (table + bytes) as u32);
    }
    (base_rva + directory as u32, size as u32)
}

/// llvm-rc produces a null header followed by one ordinal resource.
/// Use exactly the same VS_VERSION_INFO bytes as the PE32 runtime.
fn append_profile_version(out: &mut Vec<u8>, rva: u32) {
    const RES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/profile32.res"));
    const SIZE: usize = u32::from_le_bytes([RES[32], RES[33], RES[34], RES[35]]) as usize;
    const _: () = assert!(RES[4] == 32 && RES[36] == 32 && RES[42] == 16 && RES[46] == 1
        && SIZE >= 52 && SIZE + 64 <= RES.len());
    let lang = u16::from_le_bytes([RES[54], RES[55]]);
    // RT_VERSION -> resource 1 -> language -> IMAGE_RESOURCE_DATA_ENTRY.
    let mut tree = [0u8; 88];
    for (offset, id, child) in [(0, 16, 0x80000018), (24, 1, 0x80000030), (48, lang as u32, 72)] {
        put_u16(&mut tree, offset + 14, 1);
        put_u32(&mut tree, offset + 16, id);
        put_u32(&mut tree, offset + 20, child);
    }
    put_u32(&mut tree, 72, rva + 88);
    put_u32(&mut tree, 76, SIZE as u32);
    out.extend_from_slice(&tree);
    out.extend_from_slice(&RES[64..64 + SIZE]);
}

fn collect_exports(dll_name: &str, manifests: &[&str]) -> Vec<ExportDef> {
    let mut exports = Vec::new();
    for manifest in manifests {
        for line in manifest.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((left, route)) = split_once(line, '=') else {
                continue;
            };
            let Some((dll, name)) = split_once(left, '!') else {
                continue;
            };
            if !dll.eq_ignore_ascii_case(dll_name) {
                continue;
            }
            exports.push(ExportDef {
                name: name.to_string(),
                kind: export_kind(dll_name, name, route),
            });
        }
    }
    exports
}

// NASM emits independent leaf routines, each preceded by a name and a
// little-endian byte count. Only copy functions requested by this DLL.
fn crt_leaf(name: &str) -> Vec<u8> {
    let mut records: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/msvcrt.bin"));
    while !records.is_empty() {
        let n = records.iter().position(|&b| b == 0).unwrap();
        let size = u16::from_le_bytes([records[n + 1], records[n + 2]]) as usize;
        let (body, rest) = records[n + 3..].split_at(size);
        if &records[..n] == name.as_bytes() {
            return body.to_vec();
        }
        records = rest;
    }
    panic!("missing CRT leaf {}", name);
}

fn getmainargs(wide: bool) -> Vec<u8> {
    // __getmainargs / __wgetmainargs return the corresponding CRT string arrays.
    let (argv, envp) = if wide { (0x18, 4) } else { (0x10, 2) };
    // Keep the writes on the Win64 side of the process boundary.
    let mut code = vec![0x48, 0xb8];
    code.extend_from_slice(&WXE_CRT_SCRATCH_BASE.to_le_bytes());
    code.extend_from_slice(&[
        0x44, 0x8b, 0x48, 0x08, 0x44, 0x89, 0x09, // *argc = argc
        0x4c, 0x8b, 0x48, argv, 0x4c, 0x89, 0x0a, // *argv
        0x48, 0x05, 0, envp, 0, 0, 0x49, 0x89, 0x00, // *envp
        0x31, 0xc0, 0xc3,
    ]);
    code
}

fn export_kind(dll_name: &str, name: &str, route: &str) -> ExportKind {
    // Windows implements ntdll itself. Programs that walk its export table
    // on their own reject forwarders there.
    if dll_name.eq_ignore_ascii_case("ntdll.dll") {
        if let Some((dll, export)) = route.strip_prefix("forward:").and_then(|t| split_once(t, '!')) {
            return ExportKind::Import(dll.to_string(), export.to_string());
        }
    }
    if let Some(target) = forwarder_target(route) {
        return ExportKind::Forward(target);
    }
    if route == "nt:library" {
        return ExportKind::LibraryEntry;
    }
    if let Some(id) = nt_service_id(route) {
        return ExportKind::Code(nt_syscall_stub(id));
    }

    // Keep CRT aliases, COM and both Win32 heap entry points interoperable.
    // cmd routes also reach this function without a rootfs manifest.
    let pool = match route {
        "win32:heap:alloc" | "rtl:heap:alloc" => Some("PoolHeapAlloc"),
        "win32:heap:free" | "rtl:heap:free" => Some("PoolHeapFree"),
        "win32:heap:realloc" | "rtl:heap:realloc" => Some("PoolHeapRealloc"),
        "win32:heap:block-size" => Some("PoolSize"),
        "win32:local-free" => Some("PoolLocalFree"),
        "ucrt:malloc" => Some("PoolAlloc"),
        "ucrt:realloc" => Some("PoolRealloc"),
        "ucrt:free" => Some("PoolFree"),
        "ucrt:calloc" => Some("PoolCalloc"),
        _ => None,
    };
    if let Some(function) = pool {
        return ExportKind::Forward(format!("wxegdi.{}", function));
    }

    let code = match route {
        "win32:unsupported" => return_u32(0x80004001),
        "win32:file:move-ex" => priv_syscall_stub(0x02a8),
        "win32:process:exit" => exit_process_stub(),
        "win32:pseudo:process" => return_i64(-1),
        "win32:pseudo:thread" => return_i64(-2),
        "win32:snapshot:create" => raw_syscall_stub(0x02de),
        "win32:snapshot:process-first" => snapshot_step(1),
        "win32:snapshot:process-next" => snapshot_step(0),
        "win32:snapshot:thread-first" => snapshot_step(3),
        "win32:snapshot:thread-next" => snapshot_step(2),
        "win32:snapshot:module-first" => snapshot_step(5),
        "win32:snapshot:module-next" => snapshot_step(4),
        "win32:snapshot:heap" => snapshot_step(9),
        "win32:process:open" => priv_syscall_stub(0x02dc),
        "win32:process:self-query" => {
            let mut code = vec![0xba, 1, 0, 0, 0]; // mov edx, 1 (current identity only)
            code.extend(priv_syscall_stub(0x02dd));
            code
        }
        "win32:process:principal" | "win32:process:exit-code" => {
            // mov r8, rdx (output); mov edx, mode
            let mode = if route.ends_with("principal") { 3 } else { 2 };
            let mut code = vec![0x49, 0x89, 0xd0, 0xba, mode, 0, 0, 0];
            code.extend(priv_syscall_stub(0x02dd));
            code
        }
        "win32:process:id" => {
            // GetProcessId has one argument. Select PID mode regardless of
            // the caller's volatile RDX value.
            let mut code = vec![0x31, 0xd2]; // xor edx, edx
            code.extend(priv_syscall_stub(0x02dd));
            code
        }
        "win32:id:process" => read_teb_dword(0x40),
        "win32:id:thread" => read_teb_dword(0x48),
        "win32:last-error:get" => read_teb_dword(0x68),
        // mov dword ptr gs:[0x68], ecx; ret
        "win32:last-error:set" => vec![0x65, 0x89, 0x0C, 0x25, 0x68, 0, 0, 0, 0xC3],
        "win32:process:cmdline-a" => return_u64_at(WXE_CMDLINE_A_PTR_ADDR),
        "win32:process:cmdline-w" => return_u64_at(WXE_CMDLINE_W_PTR_ADDR),
        "win32:env:block-a" => return_u64_at(WXE_ENVIRONMENT_PTRS),
        "win32:env:block-w" => return_u64_at(WXE_ENVIRONMENT_PTRS + 8),
        "win32:env:free" => return_u32(1),
        "win32:module:handle-a" => raw_syscall_stub(0x0100),
        "win32:module:handle-w" => raw_syscall_stub(0x0101),
        "win32:module:proc" => raw_syscall_stub(0x0102),
        "win32:module:load-a" => load_library_stub(0x0103),
        "win32:module:load-w" | "win32:module:load-ex-w" => load_library_stub(0x0104),
        "win32:console:std-handle" => sign_extend_ecx_stub(),
        "win32:console:set-std-handle" => return_u32(1),
        "win32:file:create-a" => raw_syscall_stub(0x0105),
        "win32:file:create-w" => raw_syscall_stub(0x0106),
        "win32:console:read-a" | "win32:console:read-w" => nt_io_file_stub(4),
        "win32:console:write-a" | "win32:console:write-w" => nt_io_file_stub(5),
        "win32:child:spawn" => priv_syscall_stub(0x029f),
        "win32:child:idle" => priv_syscall_stub(0x02db),
        "win32:child:terminate" => priv_syscall_stub(0x030c),
        "win32:child:poll" => priv_syscall_stub(0x02a0),
        "win32:debug:output-a" => priv_syscall_stub(0x02b2),
        "win32:debug:output-w" => priv_syscall_stub(0x02b3),
        "win32:license:start" => priv_syscall_stub(0x0302),
        "win32:msi:start" => priv_syscall_stub(0x0303),
        "win32:page:open" => priv_syscall_stub(0x0320),
        "win32:http:start" => priv_syscall_stub(0x02ad),
        "win32:pipe:create" => priv_syscall_stub(0x02a3),
        "win32:object:info" => priv_syscall_stub(0x0311),
        "win32:pipe:named" => priv_syscall_stub(0x030d),
        "win32:pipe:descriptor" => priv_syscall_stub(0x02a4),
        "win32:pipe:peek" => priv_syscall_stub(0x02a6),
        "win32:file:read" => priv_syscall_stub(0x02b9),
        "win32:file:write" => priv_syscall_stub(0x02ba),
        "win32:file:lockfile" => priv_syscall_stub(0x02c6),
        "win32:file:unlockfile" => priv_syscall_stub(0x02c7),
        "win32:file:lockfileex" => priv_syscall_stub(0x02c8),
        "win32:file:unlockfileex" => priv_syscall_stub(0x02c9),
        "win32:file:flush" => priv_syscall_stub(0x02ca),
        "win32:file:result" => priv_syscall_stub(0x02bb),
        "win32:file:attributes-a" => raw_syscall_stub(0x0107),
        "win32:file:attributes-w" => raw_syscall_stub(0x0108),
        "win32:file:set-attributes-a" => priv_syscall_stub(0x02d5),
        "win32:file:set-attributes-w" => priv_syscall_stub(0x02d6),
        "win32:file:size" => raw_syscall_stub(0x0260),
        "win32:file:section" => raw_syscall_stub(0x026d),
        "win32:file:section-a" => raw_syscall_stub(0x02f7),
        "win32:file:open-section" => raw_syscall_stub(0x02f8),
        "win32:file:open-section-a" => raw_syscall_stub(0x02f9),
        "win32:file:map" => raw_syscall_stub(0x026e),
        "win32:file:map-at" => raw_syscall_stub(0x0315),
        "win32:file:flush-view" => raw_syscall_stub(0x02f5),
        "win32:file:unmap" => raw_syscall_stub(0x026f),
        "crt:open-handle" => raw_syscall_stub(0x0241),
        "crt:close" => raw_syscall_stub(0x0242),
        "win32:file:end" => raw_syscall_stub(0x0261),
        "win32:file:find-first-w" => raw_syscall_stub(0x0262),
        "win32:file:find-next-w" => raw_syscall_stub(0x0295),
        "win32:file:find-close" => raw_syscall_stub(0x0263),
        "win32:text:to-wide" => raw_syscall_stub(0x0264),
        "win32:text:from-wide" => raw_syscall_stub(0x0265),
        "win32:text:is-unicode" => raw_syscall_stub(0x0266),
        "wxe-ui:accel:load-w" => raw_syscall_stub(libwxeui::LOAD_ACCEL_W),
        "wxe-ui:accel:resource-w" => crt_leaf("TranslateAcceleratorW"),
        "win32:file:pointer" => raw_syscall_stub(0x0267),
        "win32:file:size-ex" => raw_syscall_stub(0x0109),
        "win32:file:pointer-ex" => raw_syscall_stub(0x010a),
        "win32:file:final-path-w" => priv_syscall_stub(0x030a),
        "win32:file:logical-drives" => priv_syscall_stub(0x030b),
        "win32:file:type" => priv_syscall_stub(0x0290),
        "win32:file:symbolic-link-w" => priv_syscall_stub(0x02da),
        "win32:file:hard-link-w" => priv_syscall_stub(0x02d3),
        "win32:file:handle-info-ex" => priv_syscall_stub(0x02d2),
        "win32:file:set-handle-info" => priv_syscall_stub(0x0313),
        "win32:file:handle-info" => priv_syscall_stub(0x0291),
        "win32:file:attr-ex-w" => priv_syscall_stub(0x0292),
        "win32:file:drive-a" | "win32:file:drive-w" => {
            // The common volume query needs an explicit second argument
            // indicating UTF-16. The Win32 prototypes have only the path.
            let mut out = vec![0xba, route.ends_with("-w") as u8, 0, 0, 0]; // mov edx,wide
            out.extend_from_slice(&priv_syscall_stub(0x02b1));
            out
        }
        "win32:file:disk-clusters-a" => priv_syscall_stub(0x02d0),
        "win32:file:disk-clusters-w" => priv_syscall_stub(0x02d1),
        "win32:file:set-time" => priv_syscall_stub(0x02d7),
        "win32:file:volume-w" => priv_syscall_stub(0x02d4),
        "win32:file:device-control" => priv_syscall_stub(0x02e2),
        "win32:file:disk-space-w" => priv_syscall_stub(0x02a9),
        "win32:file:full-path-w" => priv_syscall_stub(0x0293),
        "win32:file:long-path-w" => priv_syscall_stub(0x0294),
        "win32:handle:close" => nt_status_bool_stub(3),
        "win32:time:sleep" => sleep_stub(),
        "win32:time:qpc" => qpc_stub(),
        "win32:time:qpf" => qpf_stub(),
        "win32:time:process" => priv_syscall_stub(0x0304),
        "win32:time:thread" => priv_syscall_stub(0x0305),
        "win32:time:filetime" => system_time_stub(),
        "win32:memory:alloc" => virtual_alloc_stub(),
        "win32:memory:free" => virtual_free_stub(),
        "win32:mutex:create-w" => priv_syscall_stub(0x029c),
        "win32:mutex:create" => priv_syscall_stub(0x0289),
        "win32:mutex:create-ex" => priv_syscall_stub(0x02b5),
        "win32:mutex:create-ex-w" => priv_syscall_stub(0x02b6),
        "win32:mutex:open" => priv_syscall_stub(0x02b7),
        "win32:mutex:open-w" => priv_syscall_stub(0x02b8),
        "win32:mutex:release" => priv_syscall_stub(0x028a),
        "win32:semaphore:create" => priv_syscall_stub(0x028b),
        "win32:semaphore:create-w" => priv_syscall_stub(0x02cb),
        "win32:semaphore:create-ex" => priv_syscall_stub(0x02cc),
        "win32:semaphore:create-ex-w" => priv_syscall_stub(0x02cd),
        "win32:semaphore:open" => priv_syscall_stub(0x02ce),
        "win32:semaphore:open-w" => priv_syscall_stub(0x02cf),
        "win32:semaphore:release" => priv_syscall_stub(0x028c),
        "win32:event:create" => priv_syscall_stub(0x0270),
        "win32:event:create-w" => priv_syscall_stub(0x02bc),
        "win32:event:create-ex" => priv_syscall_stub(0x02bd),
        "win32:event:create-ex-w" => priv_syscall_stub(0x02be),
        "win32:event:open" => priv_syscall_stub(0x02bf),
        "win32:event:open-w" => priv_syscall_stub(0x02c0),
        "win32:event:set" => priv_syscall_stub(0x0271),
        "win32:event:reset" => priv_syscall_stub(0x0272),
        "win32:handle:duplicate" => priv_syscall_stub(0x0273),
        "win32:handle:wait" => priv_syscall_stub(0x0274),
        "win32:handle:wait-all" => priv_syscall_stub(0x02e3),
        "win32:handle:wait-any" => priv_syscall_stub(0x0330),
        "win32:word:wait" => priv_syscall_stub(0x0331),
        "win32:word:wake" => priv_syscall_stub(0x0332),
        "win32:handle:wait-news" => priv_syscall_stub(0x0333),
        "win32:thread:tell" => priv_syscall_stub(0x0334),
        "win32:registry:watch" => priv_syscall_stub(0x0335),
        "win32:registry:store" => priv_syscall_stub(0x0336),
        "win32:fls:alloc" => priv_syscall_stub(0x0284),
        "win32:fls:get" => priv_syscall_stub(0x0285),
        "win32:fls:set" => priv_syscall_stub(0x0286),
        "win32:tls:alloc" => priv_syscall_stub(0x0275),
        "win32:tls:free" => crt_leaf(name),
        "win32:tls:get" => crt_leaf(name),
        "win32:tls:set" => crt_leaf(name),
        "win32:thread:disable-calls" => priv_syscall_stub(0x028d),
        "win32:thread:create" => crt_leaf("CreateThread"),
        "win32:module:free" => raw_syscall_stub(0x02fe),
        "win32:module:free-exit" => crt_leaf("FreeLibraryAndExitThread"),
        "win32:thread:exit" => crt_leaf("ExitThread"),
        "win32:thread:open" => priv_syscall_stub(0x02c5),
        "win32:thread:resume" => priv_syscall_stub(0x027b),
        "win32:thread:get-information" => priv_syscall_stub(0x0307),
        "win32:thread:set-information" => priv_syscall_stub(0x0308),
        "win32:thread:yield" => priv_syscall_stub(0x0309),
        "win32:thread:get-priority" => priv_syscall_stub(0x027d),
        "win32:thread:set-priority" => priv_syscall_stub(0x027e),
        "win32:cv:init" => crt_leaf("InitializeSRWLock"),
        "win32:cv:wake" => priv_syscall_stub(0x0282),
        "win32:cv:broadcast" => priv_syscall_stub(0x0283),
        "win32:cs:init-ex" => crt_leaf("InitializeCriticalSectionAndSpinCount"),
        "win32:cs:delete" => crt_leaf("InitializeCriticalSection"),
        "win32:thread:status" => priv_syscall_stub(0x027c),
        "win32:argv-w" => priv_syscall_stub(0x0233),
        "win32:file:mkdir" => raw_syscall_stub(0x0297),
        "win32:file:temp-path" => raw_syscall_stub(0x0298),
        "win32:file:temp-file" => raw_syscall_stub(0x0299),
        "win32:file:rmdir" => raw_syscall_stub(0x02b4),
        "win32:file:delete-w" => raw_syscall_stub(0x029a),
        "win32:file:replace-w" => raw_syscall_stub(0x029b),
        "crt:find-first" => crt_search_stub(0x0268),
        "crt:find-first-w" => crt_search_stub(0x0269),
        "crt:find-next" => crt_search_stub(0x026a),
        "crt:find-next-w" => crt_search_stub(0x026b),
        "crt:find-close" => crt_search_stub(0x026c),
        "crt:fwrite" => priv_syscall_stub(0x0231),
        "crt:fputc" => priv_syscall_stub(0x0232),
        "win32:system:info" => priv_syscall_stub(0x0229),
        "win32:memory:bad-read" => priv_syscall_stub(0x02fc),
        "win32:memory:bad-write" => priv_syscall_stub(0x02fd),
        "win32:memory:query" => priv_syscall_stub(0x0228),
        "win32:memory:protect" => virtual_protect_stub(),
        "win32:heap:create" | "win32:heap:process" => return_u32(1),
        "win32:heap:destroy" => return_u32(1),
        // The small-block arena lives in wxegdi. Its overflow and large
        // allocations call these non-forwarded kernel heap services.
        "raw:alloc" => priv_syscall_stub(0x0200),
        "raw:free" => priv_syscall_stub(0x0201),
        "raw:realloc" => priv_syscall_stub(0x0202),
        "raw:size" => priv_syscall_stub(0x0203),
        "raw:next" => priv_syscall_stub(0x0327),
        "win32:rpc" => priv_syscall_stub(0x02c1),
        "win32:service" => priv_syscall_stub(0x02c2),
        "win32:power" => priv_syscall_stub(0x0321),
        "win32:global-atom" => priv_syscall_stub(0x02c3),
        "win32:restart-list" => priv_syscall_stub(0x02c4),
        "crt:leaf" | "rtl:version" => crt_leaf(name),
        "crt:wgetmainargs" => getmainargs(true),
        "crt:getmainargs" => getmainargs(false),
        "crt:vfprintf" => priv_syscall_stub(0x0234),
        "crt:ftime64" => priv_syscall_stub(0x0296),
        "win32:guid:create" => priv_syscall_stub(0x029d),
        "win32:net:inet" => priv_syscall_stub(0x0306),
        "win32:net:lookup" => priv_syscall_stub(0x02a1),
        "win32:net:info" => priv_syscall_stub(0x02ae),
        "win32:resource:find" => priv_syscall_stub(0x02a2),
        "win32:resource:find-language" => priv_syscall_stub(0x030e),
        "win32:keyboard:layout" => priv_syscall_stub(0x02a5),
        "win32:security:file-owner" => priv_syscall_stub(0x0310),
        "win32:security:file-rights" => priv_syscall_stub(0x02d8),
        "win32:security:object" => priv_syscall_stub(0x0326),
        "win32:system:smbios" => priv_syscall_stub(0x0314),
        "win32:system:language" => priv_syscall_stub(0x0322),
        "win32:process:query" => priv_syscall_stub(0x02dd),
        "win32:thread:suspend" => priv_syscall_stub(0x0318),
        "win32:process:memory" => priv_syscall_stub(0x031c),
        "win32:process:debug" => priv_syscall_stub(0x0325),
        "win32:process:priority" => priv_syscall_stub(0x031f),
        "win32:process:restrict" => priv_syscall_stub(0x031d),
        "win32:thread:stack-guard" => priv_syscall_stub(0x0319),
        "win32:file:list-directory" => priv_syscall_stub(0x031a),
        "win32:time:system" => priv_syscall_stub(0x031b),
        "win32:window:peers" => priv_syscall_stub(0x0317),
        "win32:system:user-key" => priv_syscall_stub(0x0316),
        "win32:com:activation" => priv_syscall_stub(0x0312),
        "win32:security:principal" => priv_syscall_stub(0x02aa),
        "win32:loader:bound" => priv_syscall_stub(0x031e),
        "win32:security:random" => priv_syscall_stub(0x02af),
        "win32:system:affinity" => priv_syscall_stub(0x02ef),
        "win32:system:memory" => priv_syscall_stub(0x02b0),
        "win32:audio:playback" => priv_syscall_stub(0x02e4),
        "win32:security:local-user" => priv_syscall_stub(0x02ab),
        "win32:security:local-host" => priv_syscall_stub(0x02ac),
        "crt:localeconv" => return_u64(WXE_CRT_SCRATCH_BASE + 0x680),
        "ucrt:memcpy" => crt_leaf("memcpy"),
        "ucrt:memmove" => crt_leaf("memmove"),
        "ucrt:memset" => crt_leaf("memset"),
        "ucrt:memcmp" => crt_leaf("memcmp"),
        "ucrt:initterm" => initterm_stub(false),
        "ucrt:initterm-e" => initterm_stub(true),
        "ucrt:errno-ptr" => crt_leaf("_errno"),
        "ucrt:argc-ptr" => return_u64(WXE_ARGC_ADDR),
        "ucrt:argv-ptr" => return_u64(WXE_ARGV_PTR_ADDR),
        "ucrt:wargv-ptr" => return_u64(WXE_CRT_SCRATCH_BASE + 0x18),
        "ucrt:narrow-env-get" => return_u64_at(WXE_ENVIRONMENT_PTRS + 16),
        "ucrt:wide-env-get" => return_u64_at(WXE_ENVIRONMENT_PTRS + 24),
        "ucrt:iob" => return_u64(WXE_IOB_ADDR),
        "ucrt:commode" => return_u64(WXE_CRT_DATA + 20),
        "ucrt:fmode" => return_u64(WXE_CRT_DATA + 16),
        "ucrt:vswprintf" => priv_syscall_stub(0x0230),
        "ucrt:exit" => exit_process_stub(),
        "win32:env:get-w" => priv_syscall_stub(0x0221),
        "win32:env:set-w" => priv_syscall_stub(0x0222),
        "win32:env:expand-w" => priv_syscall_stub(0x0224),
        "win32:env:profile-w" => priv_syscall_stub(0x02d9),
        "win32:module:handle-ex-a" => priv_syscall_stub(0x028e),
        "win32:module:handle-ex-w" => priv_syscall_stub(0x028f),
        "win32:module:filename-a" => priv_syscall_stub(0x0227),
        "win32:module:filename-w" => priv_syscall_stub(0x0223),
        "win32:console:write-con-w" => priv_syscall_stub(0x0210),
        "win32:console:read-con-w" => priv_syscall_stub(0x0211),
        "win32:console:write-con-a" => priv_syscall_stub(0x0212),
        "win32:console:screen-info" => priv_syscall_stub(0x0213),
        "win32:console:get-mode" => priv_syscall_stub(0x0214),
        "win32:console:set-mode" => priv_syscall_stub(0x0215),
        "win32:console:open" => priv_syscall_stub(0x0217),
        "win32:console:close" => priv_syscall_stub(0x0218),
        "win32:console:keys" => priv_syscall_stub(0x0219),
        "win32:console:processes" => priv_syscall_stub(0x0328),
        "win32:console:events" => priv_syscall_stub(0x032f),
        "win32:console:input-events" => priv_syscall_stub(0x0216),
        "win32:console:output-cp" => return_u32(65001),
        "win32:console:window" => return_u32(0),
        "win32:startup-info-w" => priv_syscall_stub(0x0220),
        "win32:dir:get-w" => priv_syscall_stub(0x0225),
        "win32:dir:set-w" => priv_syscall_stub(0x0226),
        "win32:osf-handle" => priv_syscall_stub(0x0240),
        "win32:acp" => return_u32(1252),
        "stub:one" => return_u32(1),
        "stub:zero" => return_u32(0),
        "wxe-ui:class:register-a" => raw_syscall_stub(libwxeui::REGISTER),
        "wxe-ui:class:register-w" => raw_syscall_stub(libwxeui::REGISTER_W),
        "wxe-ui:class:lookup-w" => raw_syscall_stub(libwxeui::LOOKUP_CLASS_W),
        "wxe-ui:class:atom" => raw_syscall_stub(libwxeui::WINDOW_CLASS_ATOM),
        "wxe-ui:tray:notify" => raw_syscall_stub(libwxeui::NOTIFY_ICON),
        "wxe-ui:control:pixels" => raw_syscall_stub(libwxeui::CONTROL_PIXELS),
        "wxe-ui:control:reparent" => raw_syscall_stub(libwxeui::REPARENT_CHILD),
        "wxe-ui:control:font" => raw_syscall_stub(libwxeui::FONT_SIZE),
        "wxe-ui:window:icon" => raw_syscall_stub(libwxeui::WINDOW_ICON),
        "wxe-ui:window:layer" => raw_syscall_stub(libwxeui::LAYER_PIXELS),
        "wxe-ui:window:menu" => raw_syscall_stub(libwxeui::WINDOW_MENU),
        "wxe-ui:window:style" => raw_syscall_stub(libwxeui::WINDOW_STYLE),
        "wxe-ui:window:relation" => raw_syscall_stub(libwxeui::WINDOW_RELATION),
        "wxe-ui:window:progress" => raw_syscall_stub(libwxeui::WINDOW_PROGRESS),
        "wxe-ui:class:unregister-a" => raw_syscall_stub(libwxeui::UNREGISTER_A),
        "wxe-ui:class:unregister-w" => raw_syscall_stub(libwxeui::UNREGISTER_W),
        "wxe-ui:clipboard:listen" => raw_syscall_stub(libwxeui::CLIPBOARD_LISTEN),
        "wxe-ui:clipboard:unlisten" => raw_syscall_stub(libwxeui::CLIPBOARD_UNLISTEN),
        "wxe-ui:clipboard:text" => raw_syscall_stub(libwxeui::CLIPBOARD_TEXT),
        "wxe-ui:clipboard:sequence" => raw_syscall_stub(libwxeui::CLIPBOARD_SEQUENCE),
        "wxe-ui:clipboard:register-w" => raw_syscall_stub(libwxeui::REGISTER_CLIPBOARD_FORMAT_W),
        "wxe-ui:clipboard:name-w" => raw_syscall_stub(libwxeui::CLIPBOARD_FORMAT_NAME_W),
        "anyui:window:create-a" => create_window_stub(libwxeui::CREATE_A),
        "anyui:window:create-w" => create_window_stub(libwxeui::CREATE_W),
        "anyui:window:client-rect" => raw_syscall_stub(libwxeui::GET_RECT),
        "anyui:window:rect" => raw_syscall_stub(libwxeui::GET_WINDOW_RECT),
        "wxe-ui:string:load-w" => raw_syscall_stub(libwxeui::LOAD_STRING_W),
        "anyui:dialog:message-box-indirect-w" => raw_syscall_stub(libwxeui::MESSAGE_BOX_INDIRECT_W),
        "anyui:dialog:open-file-w" => raw_syscall_stub(libwxeui::OPEN_FILE_W),
        "anyui:dialog:save-file-w" => raw_syscall_stub(libwxeui::SAVE_FILE_W),
        "anyui:dialog:error" => raw_syscall_stub(libwxeui::DIALOG_ERROR),
        "anyui:window:text-set-w" => raw_syscall_stub(libwxeui::SET_TEXT_W),
        "anyui:window:text-set-a" => raw_syscall_stub(libwxeui::SET_TEXT_A),
        "anyui:window:text-get-w" => raw_syscall_stub(libwxeui::GET_TEXT_W),
        "anyui:window:text-get-a" => raw_syscall_stub(libwxeui::GET_TEXT_A),
        "anyui:window:text-len-w" => raw_syscall_stub(libwxeui::TEXT_LENGTH_W),
        "anyui:window:text-len-a" => raw_syscall_stub(libwxeui::TEXT_LENGTH_A),
        "anyui:window:visible" => raw_syscall_stub(libwxeui::IS_VISIBLE),
        "anyui:window:focus" => raw_syscall_stub(libwxeui::SET_FOCUS),
        "anyui:window:get-focus" => raw_syscall_stub(libwxeui::GET_FOCUS),
        "anyui:device:change" => raw_syscall_stub(libwxeui::DEVICE_CHANGE),
        "anyui:pointer:devices" => raw_syscall_stub(libwxeui::POINTER_DEVICES),
        "anyui:pointer:register" => raw_syscall_stub(libwxeui::POINTER_REGISTER),
        "anyui:gpu:fill" => raw_syscall_stub(libwxeui::GPU_FILL),
        "anyui:gpu:venus-caps" => raw_syscall_stub(libwxeui::VENUS_CAPS),
        "anyui:gpu:venus-instance" => raw_syscall_stub(libwxeui::VENUS_INSTANCE),
        "anyui:gpu:venus-open" => raw_syscall_stub(libwxeui::VENUS_OPEN),
        "anyui:gpu:venus-version" => raw_syscall_stub(libwxeui::VENUS_VERSION),
        "anyui:gpu:venus-devices" => raw_syscall_stub(libwxeui::VENUS_DEVICES),
        "anyui:gpu:venus-test-queue" => raw_syscall_stub(libwxeui::VENUS_TEST_QUEUE),
        "anyui:gpu:venus-map" => raw_syscall_stub(libwxeui::VENUS_MAP),
        "anyui:gpu:venus-memory" => raw_syscall_stub(libwxeui::VENUS_MEMORY),
        "anyui:gpu:venus-export" => raw_syscall_stub(libwxeui::VENUS_EXPORT),
        "anyui:gpu:venus-import" => raw_syscall_stub(libwxeui::VENUS_IMPORT),
        "anyui:gpu:venus-semaphore" => raw_syscall_stub(libwxeui::VENUS_SEMAPHORE),
        "anyui:gpu:venus-control" => raw_syscall_stub(libwxeui::VENUS_CONTROL),
        "anyui:gpu:virgl" => raw_syscall_stub(libwxeui::VIRGL_OPEN),
        "anyui:session:register" => raw_syscall_stub(libwxeui::SESSION_REGISTER),
        "anyui:session:unregister" => raw_syscall_stub(libwxeui::SESSION_UNREGISTER),
        "anyui:session:register-ex" => raw_syscall_stub(libwxeui::SESSION_REGISTER_EX),
        "anyui:session:unregister-ex" => raw_syscall_stub(libwxeui::SESSION_UNREGISTER_EX),
        "anyui:window:allow-foreground" => raw_syscall_stub(libwxeui::ALLOW_FOREGROUND),
        "anyui:window:related" => raw_syscall_stub(libwxeui::RELATED_WINDOW),
        "anyui:window:foreground" => raw_syscall_stub(libwxeui::GET_FOREGROUND),
        "win32:power:query" => priv_syscall_stub(0x030f),
        "win32:power:role" => priv_syscall_stub(0x02e0),
        "win32:power:role-ex" => priv_syscall_stub(0x02e1),
        "anyui:window:find-ex-w" => raw_syscall_stub(libwxeui::FIND_WINDOW_EX_W),
        "anyui:window:find-ex-a" => raw_syscall_stub(libwxeui::FIND_WINDOW_EX_A),
        "anyui:window:find-w" => raw_syscall_stub(libwxeui::FIND_WINDOW_W),
        "anyui:window:find-a" => raw_syscall_stub(libwxeui::FIND_WINDOW_A),
        "anyui:window:top" => raw_syscall_stub(libwxeui::TOP_WINDOW),
        "anyui:window:raise" => raw_syscall_stub(libwxeui::BRING_TO_TOP),
        "anyui:window:next-tab" => raw_syscall_stub(libwxeui::NEXT_DLG_TAB),
        "anyui:window:enable" => raw_syscall_stub(libwxeui::ENABLE_WINDOW),
        "anyui:window:enabled" => raw_syscall_stub(libwxeui::IS_ENABLED),
        "anyui:window:child" => raw_syscall_stub(libwxeui::GET_DLG_ITEM),
        "anyui:window:position" => raw_syscall_stub(libwxeui::SET_POS),
        "anyui:window:move" => raw_syscall_stub(libwxeui::MOVE_WINDOW),
        "wxe-ui:edit:stream-in" => raw_syscall_stub(libwxeui::STREAM_IN),
        "wxe-ui:edit:load-failed" => raw_syscall_stub(libwxeui::EDIT_LOAD_FAILED),
        "wxe-ui:message:send-w" => send_message_stub(libwxeui::SEND_W),
        "wxe-ui:message:send-a" => send_message_stub(libwxeui::SEND_A),
        "anyui:window:parent" => raw_syscall_stub(libwxeui::GET_PARENT),
        "wxe-ui:display:insets" => raw_syscall_stub(libwxeui::PRIMARY_INSETS),
        "wxe-ui:window:client-frame" => raw_syscall_stub(libwxeui::CLIENT_FRAME),
        "wxe-ui:display:color" => raw_syscall_stub(libwxeui::SYSTEM_COLOR),
        // Match the effective DOUBLE_CLICK_MS in libanyui's event loop.
        "anyui:profile:double-click-time" => return_u32(400),
        // WXE paints a steady caret on every GDI present. INFINITE means no blink.
        "anyui:profile:caret-blink-time" => return_u32(u32::MAX),
        "anyui:profile:system-metrics" => raw_syscall_stub(libwxeui::METRICS),
        "anyui:profile:dpi-metrics" => raw_syscall_stub(libwxeui::DPI_METRICS),
        "anyui:profile:system-dpi" => raw_syscall_stub(libwxeui::SYSTEM_DPI),
        "anyui:profile:window-dpi" => raw_syscall_stub(libwxeui::WINDOW_DPI),
        "anyui:profile:set-dpi-aware" => raw_syscall_stub(libwxeui::SET_DPI_AWARE),
        "anyui:profile:set-dpi-context" => raw_syscall_stub(libwxeui::SET_DPI_CONTEXT),
        "anyui:profile:thread-context" => raw_syscall_stub(libwxeui::THREAD_DPI_CONTEXT),
        "anyui:profile:set-thread-context" => raw_syscall_stub(libwxeui::SET_THREAD_DPI_CONTEXT),
        "anyui:profile:window-context" => raw_syscall_stub(libwxeui::WINDOW_DPI_CONTEXT),
        "anyui:profile:is-dpi-aware" => raw_syscall_stub(libwxeui::IS_DPI_AWARE),
        "anyui:window:text-mask" => raw_syscall_stub(libwxeui::DRAW_TEXT),
        "anyui:profile:display-caps" => raw_syscall_stub(libwxeui::DISPLAY_CAPS),
        "anyui:window:show" => raw_syscall_stub(libwxeui::SHOW),
        "anyui:window:destroy" => destroy_window_stub(),
        "anyui:window:invalidate" => raw_syscall_stub(libwxeui::INVALIDATE),
        "anyui:window:update-region" => raw_syscall_stub(libwxeui::UPDATE_REGION),
        "anyui:window:validate" => raw_syscall_stub(libwxeui::VALIDATE_RECT),
        "anyui:window:async-key-state" => raw_syscall_stub(libwxeui::ASYNC_KEY_STATE),
        "anyui:window:key-state" => raw_syscall_stub(libwxeui::KEY_STATE),
        "anyui:window:cursor-pos" => raw_syscall_stub(libwxeui::CURSOR_POS),
        "wxe-ui:window:cursor-visible" => raw_syscall_stub(libwxeui::WINDOW_CURSOR),
        "anyui:window:child-layer" => raw_syscall_stub(libwxeui::CHILD_LAYER),
        "anyui:window:child-sprites" => raw_syscall_stub(libwxeui::CHILD_SPRITES),
        "anyui:window:svg-render" => raw_syscall_stub(libwxeui::SVG_RENDER),
        "anyui:window:region" => raw_syscall_stub(libwxeui::WINDOW_REGION),
        "anyui:window:client-to-screen" => raw_syscall_stub(libwxeui::CLIENT_TO_SCREEN),
        "anyui:window:screen-to-client" => raw_syscall_stub(libwxeui::SCREEN_TO_CLIENT),
        "anyui:dc:get" => raw_syscall_stub(libwxeui::GET_DC),
        "wxe-ui:message:try" => raw_syscall_stub(libwxeui::TRY_MESSAGE),
        "wxe-ui:window:owner" => raw_syscall_stub(libwxeui::WINDOW_OWNER),
        "anyui:message:dispatch-a" | "anyui:message:dispatch-w" => dispatch_message_stub(),
        "wxe-ui:message:translate" => raw_syscall_stub(libwxeui::TRANSLATE),
        "wxe-ui:message:post-quit" => raw_syscall_stub(libwxeui::QUIT),
        "anyui:gdi:dib:set" => raw_syscall_stub(libwxeui::BLIT),
        "anyui:dialog:message-box-a" => raw_syscall_stub(0x010b),
        "anyui:dialog:message-box-w" => raw_syscall_stub(0x010c),
        "wxe-ui:pseudo:desktop-window" => return_u32(1),
        _ if dll_name.eq_ignore_ascii_case("ntdll.dll") && name == "RtlGetCurrentPeb" => {
            return_u64(WXE_PEB_BASE)
        }
        _ if dll_name.eq_ignore_ascii_case("ntdll.dll") && name.starts_with("Rtl") => return_u32(0),
        _ => return_u32(0),
    };
    ExportKind::Code(code)
}

fn forwarder_target(route: &str) -> Option<String> {
    let target = route.strip_prefix("forward:")?;
    let (dll, export) = split_once(target, '!')?;
    let dll = dll.strip_suffix(".dll").unwrap_or(dll);
    Some(format!("{}.{}", dll, export))
}

fn nt_service_id(route: &str) -> Option<u32> {
    let hex = route.strip_prefix("nt:0x")?;
    u32::from_str_radix(hex, 16).ok()
}

fn nt_syscall_stub(id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]); // mov r10, rcx
    out.push(0xB8); // mov eax, imm32
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05, 0xC3]); // syscall; ret
    // Programs that intercept a service replace up to 16 bytes of it.
    out.resize(32, 0xCC);
    out
}

/// Services that the runtime implements have numbers from here on, in the
/// order of the import table. Must match kernel/src/syscall/windows/library.rs.
const LIBRARY_CALLS: u32 = 0x1000;
const RUNTIME: &str = "wxegdi.dll";
const LIBRARY_COUNT: usize = 6;
const LIBRARY_TABLE: usize = 18;

/// Every service of ntdll is a system call, also one that runs in user mode.
/// Sandboxes copy the call and redirect the original, so it must not depend
/// on its own address.
fn is_nt_service(name: &str) -> bool {
    (name.starts_with("Nt") || name.starts_with("Zw")) && name.as_bytes().get(2).is_some_and(u8::is_ascii_uppercase)
}

/// The kernel returns here from a library call with the registers of the
/// caller, whose first argument is in r10, and the number in eax.
fn library_call_entry() -> Vec<u8> {
    vec![
        0x2D, 0x00, 0x10, 0x00, 0x00, // sub eax, LIBRARY_CALLS
        0x3D, 0, 0, 0, 0, // cmp eax, LIBRARY_COUNT
        0x73, 0x0E, // jae unknown
        0x49, 0x8B, 0xCA, // mov rcx, r10
        0x4C, 0x8D, 0x1D, 0, 0, 0, 0, // lea r11, [rip + LIBRARY_TABLE]
        0x41, 0xFF, 0x24, 0xC3, // jmp [r11 + rax * 8]
        0xB8, 0x1C, 0x00, 0x00, 0xC0, // unknown: mov eax, STATUS_INVALID_SYSTEM_SERVICE
        0xC3, // ret
    ]
}

/// Reserve shadow space and a CREATESTRUCT on the Win64 user stack. The
/// kernel never executes guest callbacks or retains pointers to this frame.
fn create_window_stub(id: u32) -> Vec<u8> {
    let mut code = Vec::new();
    append_syscall(&mut code, id);
    code.extend_from_slice(&[
        0x48, 0x85, 0xc0, 0x75, 0x01, 0xc3, // null HWND -> fail
        0x53, 0x48, 0x83, 0xec, 0x70, // push rbx; sub rsp,112
        0x48, 0x89, 0xc3, // mov rbx,rax (saved HWND)
        0x48, 0x89, 0xc1, // mov rcx,rax
        0x48, 0x8d, 0x54, 0x24, 0x20, // lea rdx,[rsp+32]
    ]);
    append_syscall(&mut code, libwxeui::CREATE_PROC);
    code.extend_from_slice(&[0x48, 0x85, 0xc0, 0x74, 0]); // built-in control
    let builtin = code.len() - 1;
    code.extend_from_slice(&[
        0x48, 0x89, 0xd9, // mov rcx,rbx
        0xba, 1, 0, 0, 0, // WM_CREATE
        0x45, 0x31, 0xc0, // xor r8d,r8d
        0x4c, 0x8d, 0x4c, 0x24, 0x20, // lea r9,[rsp+32]
        0xff, 0xd0, // call rax
        0x83, 0xf8, 0xff, 0x75, 0, // -1 cancels creation
    ]);
    let created = code.len() - 1;
    code.extend_from_slice(&[0x48, 0x89, 0xd9]); // mov rcx,rbx
    append_syscall(&mut code, libwxeui::DESTROY);
    code.extend_from_slice(&[0x31, 0xdb]); // return NULL
    for j in [builtin, created] {
        code[j] = (code.len() - j - 1) as u8;
    }
    code.extend_from_slice(&[
        0x48, 0x89, 0xd8, // mov rax,rbx
        0x48, 0x83, 0xc4, 0x70, 0x5b, 0xc3,
    ]);
    code
}

fn destroy_window_stub() -> Vec<u8> {
    let mut code = vec![0x48, 0x89, 0x4c, 0x24, 0x08]; // save HWND
    append_syscall(&mut code, libwxeui::DESTROY);
    code.extend_from_slice(&[
        0x48, 0x83, 0xf8, 1, 0x77, 1, 0xc3, // 0=failed, 1=built-in
        0x48, 0x8b, 0x4c, 0x24, 0x08, // mov rcx,[rsp+8]
        0xba, 2, 0, 0, 0, // WM_DESTROY
        0x45, 0x31, 0xc0, 0x45, 0x31, 0xc9,
        0x48, 0x83, 0xec, 0x28, 0xff, 0xd0, 0x48, 0x83, 0xc4, 0x28,
        0xb8, 1, 0, 0, 0, 0xc3,
    ]);
    code
}

/// SendMessage is synchronous. Tail-call the user procedure for the
/// registered HWND and let the native host handle built-in controls.
fn send_message_stub(id: u32) -> Vec<u8> {
    let mut code = vec![0x48, 0x89, 0x4c, 0x24, 0x08];
    append_syscall(&mut code, libwxeui::GET_WINDOW);
    code.extend_from_slice(&[
        0x48, 0x8b, 0x4c, 0x24, 0x08, // restore rcx
        0x48, 0x85, 0xc0, 0x74, 0x02, 0xff, 0xe0, // jmp rax if nonzero
    ]);
    // EDITSTREAM.pfnCallback must run in user mode. Only intercept
    // stream messages after ruling out a registered window procedure.
    code.extend_from_slice(&[0x81, 0xfa, 0x49, 0x04, 0, 0]); // EM_STREAMIN
    let input = code.len();
    code.extend_from_slice(&[0x74, 0, 0x81, 0xfa, 0x4a, 0x04, 0, 0]); // EM_STREAMOUT
    let output = code.len();
    code.extend_from_slice(&[0x74, 0]);
    append_syscall(&mut code, id);
    code.push(0xc3);
    let stream = code.len();
    patch_rel8(&mut code, input, stream);
    patch_rel8(&mut code, output, stream);
    code.extend_from_slice(&crt_leaf("edit_stream"));
    code
}

/// Keep the Win64 callback in ring 3. Save MSG in the caller's home
/// space across SYSCALL, then tail-call WNDPROC(hwnd, msg, wParam, lParam).
fn dispatch_message_stub() -> Vec<u8> {
    // A TIMERPROC receives the tick count instead of lParam, including
    // for thread timers with no HWND. Dispatch on the caller's own thread.
    let mut code = vec![
        0x48, 0x85, 0xc9, 0x74, 0, // test rcx,rcx; jz regular
        0x81, 0x79, 0x08, 0x13, 0x01, 0, 0, 0x75, 0, // cmp msg,WM_TIMER; jne regular
        0x48, 0x8b, 0x41, 0x18, // mov rax,[rcx+24]
        0x48, 0x85, 0xc0, 0x74, 0, // test rax,rax; jz regular
        0x44, 0x8b, 0x49, 0x20, // mov r9d,[rcx+32]
        0x4c, 0x8b, 0x41, 0x10, // mov r8,[rcx+16]
        0x8b, 0x51, 0x08, // mov edx,[rcx+8]
        0x48, 0x8b, 0x09, // mov rcx,[rcx]
        0xff, 0xe0, // jmp rax
    ];
    let regular = code.len();
    for index in [4, 13, 22] {
        code[index] = (regular - index - 1) as u8;
    }
    code.extend_from_slice(&[0x48, 0x89, 0x4c, 0x24, 0x08]); // mov [rsp+8],rcx
    append_syscall(&mut code, libwxeui::PROCEDURE);
    code.extend_from_slice(&[
        0x48, 0x85, 0xc0, 0x75, 0x01, 0xc3, // return if no handler
        0x48, 0x8b, 0x4c, 0x24, 0x08, // mov rcx,[rsp+8]
        0x4c, 0x8b, 0x49, 0x18, // mov r9,[rcx+24]
        0x4c, 0x8b, 0x41, 0x10, // mov r8,[rcx+16]
        0x8b, 0x51, 0x08, // mov edx,[rcx+8]
        0x48, 0x8b, 0x09, // mov rcx,[rcx]
        0xff, 0xe0, // jmp rax
    ]);
    code
}

// A newly mapped DLL may need TLS callbacks and DllMain. WXE writes the
// user-mode initialization entry into a local slot outside the shadow space.
fn load_library_stub(id: u32) -> Vec<u8> {
    let mut code = vec![
        0x48, 0x83, 0xec, 0x38, // sub rsp, 56
        0x48, 0x89, 0x4c, 0x24, 0x28, // preserve name across dependency callbacks
    ];
    // A dependency initializer may clobber volatile R8 (LoadLibraryExW flags).
    code.extend_from_slice(&[0x4c, 0x89, 0x44, 0x24, 0x30]); // mov [rsp+48], r8
    let retry = code.len();
    code.extend_from_slice(&[
        0x4c, 0x8b, 0x44, 0x24, 0x30, // mov r8, [rsp + 48]
        0x48, 0x8b, 0x4c, 0x24, 0x28, // mov rcx, [rsp + 40]
        0x4c, 0x8d, 0x4c, 0x24, 0x20, // lea r9, [rsp + 32]
        0x49, 0xc7, 0x01, 0, 0, 0, 0, // mov qword [r9], 0
    ]);
    append_syscall(&mut code, id);
    code.extend_from_slice(&[
        0x48, 0x83, 0xf8, 1, // cmp rax, 1 (dependency pending)
        0x75, 11, // jne root
        0xff, 0x54, 0x24, 0x20, // call dependency initialization
        0x48, 0x85, 0xc0, // test rax, rax
        0x75, 0, // jnz retry
    ]);
    let next = code.len();
    code[next - 1] = (retry as isize - next as isize) as i8 as u8;
    code.extend_from_slice(&[
        0xeb, 12, // failed dependency: return NULL
        0x48, 0x83, 0x7c, 0x24, 0x20, 0, // root: cmp qword [rsp + 32], 0
        0x74, 0x04, // je done
        0xff, 0x54, 0x24, 0x20, // call [rsp + 32]
        0x48, 0x83, 0xc4, 0x38, 0xc3,
    ]);
    code
}

fn snapshot_step(mode: u8) -> Vec<u8> {
    let mut out = vec![0x41, 0xb8, mode, 0, 0, 0]; // mov r8d, mode
    out.extend_from_slice(&raw_syscall_stub(0x02df));
    out
}

fn crt_search_stub(id: u32) -> Vec<u8> {
    let mut code = Vec::new();
    append_syscall(&mut code, id);
    code.extend_from_slice(&crt_leaf("crt_search_result"));
    code
}

fn raw_syscall_stub(id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    append_syscall(&mut out, id);
    out.push(0xC3);
    out
}

/// `mov r10, rcx; mov eax, id; syscall; ret` — maps the 1st Win64 arg (rcx) to
/// service arg a1. The 2nd/3rd/4th Win64 args (rdx/r8/r9) already line up with
/// a2/a3/a4, and stack args are read by the kernel via `stack_arg`.
fn priv_syscall_stub(id: u32) -> Vec<u8> {
    raw_syscall_stub(id)
}

/// _initterm(first=rcx, last=rdx) / _initterm_e: call each non-null function
/// pointer in `[first, last)`. The `_e` form stops and returns the first
/// non-zero result. Hand-assembled; preserves rbx/rsi and keeps 16-byte stack
/// alignment across each `call`.
fn initterm_stub(check_e: bool) -> Vec<u8> {
    if check_e {
        // See kernel-side notes; offsets verified by hand (48 bytes).
        Vec::from([
            0x53, 0x56, 0x57, // push rbx; push rsi; push rdi
            0x48, 0x89, 0xCB, // mov rbx, rcx  (cursor = first)
            0x48, 0x89, 0xD6, // mov rsi, rdx  (end = last)
            0x48, 0x39, 0xF3, // .loop: cmp rbx, rsi
            0x73, 0x1C, // jae .done0
            0x48, 0x8B, 0x03, // mov rax, [rbx]
            0x48, 0x85, 0xC0, // test rax, rax
            0x74, 0x0E, // jz .skip
            0x48, 0x83, 0xEC, 0x20, // sub rsp, 0x20
            0xFF, 0xD0, // call rax
            0x48, 0x83, 0xC4, 0x20, // add rsp, 0x20
            0x85, 0xC0, // test eax, eax
            0x75, 0x08, // jnz .ret
            0x48, 0x83, 0xC3, 0x08, // .skip: add rbx, 8
            0xEB, 0xDF, // jmp .loop
            0x31, 0xC0, // .done0: xor eax, eax
            0x5F, 0x5E, 0x5B, 0xC3, // .ret: pop rdi; pop rsi; pop rbx; ret
        ])
    } else {
        // 42 bytes.
        Vec::from([
            0x53, 0x56, 0x57, // push rbx; push rsi; push rdi
            0x48, 0x89, 0xCB, // mov rbx, rcx
            0x48, 0x89, 0xD6, // mov rsi, rdx
            0x48, 0x39, 0xF3, // .loop: cmp rbx, rsi
            0x73, 0x18, // jae .done
            0x48, 0x8B, 0x03, // mov rax, [rbx]
            0x48, 0x85, 0xC0, // test rax, rax
            0x74, 0x0A, // jz .skip
            0x48, 0x83, 0xEC, 0x20, // sub rsp, 0x20
            0xFF, 0xD0, // call rax
            0x48, 0x83, 0xC4, 0x20, // add rsp, 0x20
            0x48, 0x83, 0xC3, 0x08, // .skip: add rbx, 8
            0xEB, 0xE3, // jmp .loop
            0x5F, 0x5E, 0x5B, 0xC3, // .done: pop rdi; pop rsi; pop rbx; ret
        ])
    }
}

fn exit_process_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0x89, 0xCA]); // mov rdx, rcx
    out.extend_from_slice(&[0x48, 0xC7, 0xC1, 0xFF, 0xFF, 0xFF, 0xFF]); // mov rcx, -1
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]); // mov r10, rcx
    out.push(0xB8);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05, 0xC3]);
    out
}

fn qpc_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]); // mov r10, rcx
    out.extend_from_slice(&[0x31, 0xD2]); // xor edx, edx
    out.push(0xB8);
    out.extend_from_slice(&8u32.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05]); // syscall
    out.extend_from_slice(&[0x85, 0xC0]); // test eax, eax
    out.extend_from_slice(&[0x0F, 0x94, 0xC0]); // sete al
    out.extend_from_slice(&[0x0F, 0xB6, 0xC0, 0xC3]); // movzx eax, al; ret
    out
}

fn qpf_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0xB8]);
    out.extend_from_slice(&10_000_000u64.to_le_bytes());
    out.extend_from_slice(&[0x48, 0x89, 0x01]); // mov [rcx], rax
    out.extend_from_slice(&[0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3]);
    out
}

fn system_time_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]);
    out.push(0xB8);
    out.extend_from_slice(&7u32.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05, 0xC3]);
    out
}

fn sign_extend_ecx_stub() -> Vec<u8> {
    Vec::from([0x48, 0x63, 0xC1, 0xC3])
}

fn nt_status_bool_stub(id: u32) -> Vec<u8> {
    let mut out = nt_syscall_stub_without_ret(id);
    append_status_bool_return(&mut out, 0);
    out
}

fn nt_io_file_stub(id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0x83, 0xEC, 0x68]); // sub rsp, 0x68
    out.extend_from_slice(&[0x4C, 0x89, 0x4C, 0x24, 0x60]); // save lpNumberOfBytes*
    out.extend_from_slice(&[0x48, 0x89, 0x54, 0x24, 0x30]); // arg6 buffer
    out.extend_from_slice(&[0x4C, 0x89, 0x44, 0x24, 0x38]); // arg7 length
    out.extend_from_slice(&[0x48, 0xC7, 0x44, 0x24, 0x40, 0, 0, 0, 0]); // arg8 byte offset
    out.extend_from_slice(&[0x48, 0xC7, 0x44, 0x24, 0x48, 0, 0, 0, 0]); // arg9 key
    out.extend_from_slice(&[0x48, 0x8D, 0x44, 0x24, 0x50]); // lea rax, io_status
    out.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x28]); // arg5 io_status
    out.extend_from_slice(&[0x31, 0xC0]); // xor eax, eax
    out.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x50]);
    out.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x58]);
    out.extend_from_slice(&[0x31, 0xD2]); // xor edx, edx
    out.extend_from_slice(&[0x45, 0x31, 0xC0]); // xor r8d, r8d
    out.extend_from_slice(&[0x45, 0x31, 0xC9]); // xor r9d, r9d
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]); // mov r10, rcx
    out.push(0xB8);
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05]); // syscall
    out.extend_from_slice(&[0x85, 0xC0]); // test eax, eax
    let fail_jne = out.len();
    out.extend_from_slice(&[0x75, 0]); // jne fail
    out.extend_from_slice(&[0x48, 0x8B, 0x4C, 0x24, 0x60]); // load lpNumberOfBytes*
    out.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx, rcx
    let success_je = out.len();
    out.extend_from_slice(&[0x74, 0]); // je success
    out.extend_from_slice(&[0x48, 0x8B, 0x44, 0x24, 0x58]); // load IO_STATUS.Information
    out.extend_from_slice(&[0x89, 0x01]); // mov [rcx], eax
    let success_pos = out.len();
    out.extend_from_slice(&[0xB8, 1, 0, 0, 0]); // mov eax, 1
    out.extend_from_slice(&[0x48, 0x83, 0xC4, 0x68, 0xC3]); // add rsp, 0x68; ret
    let fail_pos = out.len();
    out.extend_from_slice(&[0x31, 0xC0]); // xor eax, eax
    out.extend_from_slice(&[0x48, 0x83, 0xC4, 0x68, 0xC3]);
    patch_rel8(&mut out, fail_jne, fail_pos);
    patch_rel8(&mut out, success_je, success_pos);
    out
}

fn sleep_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0x83, 0xEC, 0x18]); // sub rsp, 0x18
    out.extend_from_slice(&[0x48, 0x89, 0xC8]); // mov rax, rcx
    out.extend_from_slice(&[0x48, 0x69, 0xC0, 0x10, 0x27, 0, 0]); // imul rax, rax, 10000
    out.extend_from_slice(&[0x48, 0xF7, 0xD8]); // neg rax
    out.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x08]); // store interval
    out.extend_from_slice(&[0x31, 0xC9]); // xor ecx, ecx
    out.extend_from_slice(&[0x48, 0x8D, 0x54, 0x24, 0x08]); // lea rdx, interval
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]); // mov r10, rcx
    out.push(0xB8);
    out.extend_from_slice(&6u32.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05]); // syscall
    out.extend_from_slice(&[0x48, 0x83, 0xC4, 0x18, 0xC3]);
    out
}

fn virtual_alloc_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0x83, 0xEC, 0x58]); // sub rsp, 0x58
    out.extend_from_slice(&[0x48, 0x89, 0x4C, 0x24, 0x40]); // local base
    out.extend_from_slice(&[0x48, 0x89, 0x54, 0x24, 0x48]); // local size
    out.extend_from_slice(&[0x4C, 0x89, 0x44, 0x24, 0x28]); // arg5 allocation type
    out.extend_from_slice(&[0x4C, 0x89, 0x4C, 0x24, 0x30]); // arg6 protect
    out.extend_from_slice(&[0x48, 0xC7, 0xC1, 0xFF, 0xFF, 0xFF, 0xFF]); // process -1
    out.extend_from_slice(&[0x48, 0x8D, 0x54, 0x24, 0x40]); // base ptr
    out.extend_from_slice(&[0x45, 0x31, 0xC0]); // zero bits
    out.extend_from_slice(&[0x4C, 0x8D, 0x4C, 0x24, 0x48]); // size ptr
    append_syscall(&mut out, 9);
    out.extend_from_slice(&[0x85, 0xC0]);
    let fail_jne = out.len();
    out.extend_from_slice(&[0x75, 0]);
    out.extend_from_slice(&[0x48, 0x8B, 0x44, 0x24, 0x40]); // return base
    out.extend_from_slice(&[0x48, 0x83, 0xC4, 0x58, 0xC3]);
    let fail_pos = out.len();
    // ERROR_NOT_ENOUGH_MEMORY for STATUS_NO_MEMORY, ERROR_INVALID_ADDRESS for
    // STATUS_CONFLICTING_ADDRESSES, else ERROR_INVALID_PARAMETER.
    out.extend_from_slice(&[0xB9, 87, 0, 0, 0]); // mov ecx, 87
    out.extend_from_slice(&[0xBA, 8, 0, 0, 0]); // mov edx, 8
    out.extend_from_slice(&[0x3D, 0x17, 0, 0, 0xC0]); // cmp eax, 0xc0000017
    out.extend_from_slice(&[0x0F, 0x44, 0xCA]); // cmove ecx, edx
    out.extend_from_slice(&CODE_BLOCKED);
    out.extend_from_slice(&[0x0F, 0x44, 0xCA]); // cmove ecx, edx
    out.extend_from_slice(&[0xBA, 0xE7, 1, 0, 0]); // mov edx, 487
    out.extend_from_slice(&[0x3D, 0x18, 0, 0, 0xC0]); // cmp eax, 0xc0000018
    out.extend_from_slice(&[0x0F, 0x44, 0xCA]); // cmove ecx, edx
    out.extend_from_slice(&[0x65, 0x89, 0x0C, 0x25, 0x68, 0, 0, 0]); // LastErrorValue
    out.extend_from_slice(&[0x31, 0xC0]);
    out.extend_from_slice(&[0x48, 0x83, 0xC4, 0x58, 0xC3]);
    patch_rel8(&mut out, fail_jne, fail_pos);
    out
}

fn virtual_free_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0x83, 0xEC, 0x58]);
    out.extend_from_slice(&[0x48, 0x89, 0x4C, 0x24, 0x40]); // base local
    out.extend_from_slice(&[0x48, 0x89, 0x54, 0x24, 0x48]); // size local
    out.extend_from_slice(&[0x4D, 0x89, 0xC1]); // mov r9, r8
    out.extend_from_slice(&[0x48, 0xC7, 0xC1, 0xFF, 0xFF, 0xFF, 0xFF]);
    out.extend_from_slice(&[0x48, 0x8D, 0x54, 0x24, 0x40]);
    out.extend_from_slice(&[0x4C, 0x8D, 0x44, 0x24, 0x48]);
    append_syscall(&mut out, 10);
    append_status_bool_return(&mut out, 0x58);
    out
}

fn virtual_protect_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0x83, 0xEC, 0x58]);
    out.extend_from_slice(&[0x48, 0x89, 0x4C, 0x24, 0x40]); // base local
    out.extend_from_slice(&[0x48, 0x89, 0x54, 0x24, 0x48]); // size local
    out.extend_from_slice(&[0x4C, 0x89, 0x4C, 0x24, 0x28]); // old protect stack arg
    out.extend_from_slice(&[0x4D, 0x89, 0xC1]); // new protect to r9
    out.extend_from_slice(&[0x48, 0xC7, 0xC1, 0xFF, 0xFF, 0xFF, 0xFF]);
    out.extend_from_slice(&[0x48, 0x8D, 0x54, 0x24, 0x40]);
    out.extend_from_slice(&[0x4C, 0x8D, 0x44, 0x24, 0x48]);
    append_syscall(&mut out, 11);
    // The other failures leave the last error as it is.
    out.extend_from_slice(&CODE_BLOCKED);
    out.extend_from_slice(&[0x75, 8]); // jne over the store
    out.extend_from_slice(&[0x65, 0x89, 0x14, 0x25, 0x68, 0, 0, 0]); // LastErrorValue
    append_status_bool_return(&mut out, 0x58);
    out
}

/// mov edx, ERROR_DYNAMIC_CODE_BLOCKED; cmp eax, STATUS_DYNAMIC_CODE_BLOCKED
const CODE_BLOCKED: [u8; 10] = [0xBA, 0x77, 0x06, 0, 0, 0x3D, 0x04, 0x06, 0, 0xC0];

fn nt_syscall_stub_without_ret(id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    append_syscall(&mut out, id);
    out
}

fn append_syscall(out: &mut Vec<u8>, id: u32) {
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]); // mov r10, rcx
    out.push(0xB8);
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05]); // syscall
}

fn append_status_bool_return(out: &mut Vec<u8>, stack_size: u8) {
    out.extend_from_slice(&[0x85, 0xC0]); // test eax, eax
    let fail_jne = out.len();
    out.extend_from_slice(&[0x75, 0]); // jne fail
    out.extend_from_slice(&[0xB8, 1, 0, 0, 0]); // mov eax, 1
    if stack_size != 0 {
        out.extend_from_slice(&[0x48, 0x83, 0xC4, stack_size]);
    }
    out.push(0xC3);
    let fail_pos = out.len();
    out.extend_from_slice(&[0x31, 0xC0]); // xor eax, eax
    if stack_size != 0 {
        out.extend_from_slice(&[0x48, 0x83, 0xC4, stack_size]);
    }
    out.push(0xC3);
    patch_rel8(out, fail_jne, fail_pos);
}

fn patch_rel8(out: &mut [u8], branch_pos: usize, target_pos: usize) {
    let rel = target_pos as isize - (branch_pos + 2) as isize;
    out[branch_pos + 1] = rel as i8 as u8;
}

fn read_teb_dword(offset: u8) -> Vec<u8> {
    // mov eax, dword ptr gs:[offset]; ret
    vec![0x65, 0x8B, 0x04, 0x25, offset, 0, 0, 0, 0xC3]
}

fn return_u32(value: u32) -> Vec<u8> {
    if value == 0 {
        Vec::from([0x31, 0xC0, 0xC3])
    } else {
        let mut out = Vec::new();
        out.push(0xB8);
        out.extend_from_slice(&value.to_le_bytes());
        out.push(0xC3);
        out
    }
}

fn return_i64(value: i64) -> Vec<u8> {
    return_u64(value as u64)
}

/// The value stored at a fixed address of the process.
fn return_u64_at(address: u64) -> Vec<u8> {
    let mut code = vec![0x48, 0xb8]; // mov rax, address
    code.extend_from_slice(&address.to_le_bytes());
    code.extend_from_slice(&[0x48, 0x8b, 0x00, 0xc3]); // mov rax, [rax]; ret
    code
}

fn return_u64(value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0xB8]);
    out.extend_from_slice(&value.to_le_bytes());
    out.push(0xC3);
    out
}

fn build_export_section(
    dll_name: &str,
    exports: &[ExportDef],
    edata_rva: u32,
    function_rvas: &mut [u32],
) -> Vec<u8> {
    let n = exports.len();
    let eat_off = 40usize;
    // Keep names sorted while reserving the documented import ordinals.
    // The PE ordinal base is one, so the EAT slot is ordinal minus one.
    // SHELL32 callers also import private helpers by ordinal. Never let a
    // missing helper resolve to a sorted name with a different signature.
    let shell = dll_name.eq_ignore_ascii_case("shell32.dll");
    let mut slots: Vec<usize> = (0..n).collect();
    if shell {
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "SHChangeNotifyRegister" => 2,
                "SHChangeNotifyDeregister" => 4,
                "ILFindLastID" => 16,
                "ILRemoveLastID" => 17,
                "ILClone" => 18,
                "ILCloneFirst" => 19,
                "ILIsEqual" => 21,
                "ILIsParent" => 23,
                "ILFindChild" => 24,
                "ILCombine" => 25,
                "SHRestricted" => 100,
                "ILGetSize" => 152,
                "ILGetNext" => 153,
                "ILFree" => 155,
                "ILCreateFromPathW" => 190,
                "SHCreateDirectory" => 165,
                "SHChangeNotification_Lock" => 644,
                "SHChangeNotification_Unlock" => 645,
                "IsUserAnAdmin" => 680,
                "SHGetImageList" => 727,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("shlwapi.dll") {
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "SHCreateMemStream" => 12,
                "SHGetAcceptLanguagesW" => 14,
                "ConnectToConnectionPoint" => 168,
                "IUnknown_GetWindow" => 172,
                "IUnknown_QueryService" => 176,
                "IStream_Read" => 184,
                "IStream_Write" => 212,
                "QISearch" => 219,
                "IsOS" => 437,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("comctl32.dll") {
        // Applications can import common controls by ordinal, including the
        // subclass helpers. Keep those stable when the named exports change.
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "InitCommonControls" => 17,
                "TaskDialog" => 344,
                "TaskDialogIndirect" => 345,
                "LoadIconWithScaleDown" => 381,
                "SetWindowSubclass" => 410,
                "GetWindowSubclass" => 411,
                "RemoveWindowSubclass" => 412,
                "DefSubclassProc" => 413,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("hlink.dll") {
        // Office imports all of these by ordinal.
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "HlinkCreateFromMoniker" => 3,
                "HlinkCreateFromString" => 4,
                "HlinkCreateFromData" => 5,
                "HlinkCreateBrowseContext" => 6,
                "HlinkClone" => 7,
                "HlinkNavigateToStringReference" => 8,
                "HlinkOnNavigate" => 9,
                "HlinkNavigate" => 10,
                "HlinkUpdateStackItem" => 11,
                "HlinkOnRenameDocument" => 12,
                "HlinkResolveMonikerForData" => 14,
                "HlinkResolveStringForData" => 15,
                "HlinkParseDisplayName" => 18,
                "HlinkQueryCreateFromData" => 20,
                "HlinkSetSpecialReference" => 21,
                "HlinkGetSpecialReference" => 22,
                "HlinkCreateShortcut" => 23,
                "HlinkResolveShortcut" => 24,
                "HlinkIsShortcut" => 25,
                "HlinkResolveShortcutToString" => 26,
                "HlinkCreateShortcutFromString" => 27,
                "HlinkGetValueFromParams" => 28,
                "HlinkCreateShortcutFromMoniker" => 29,
                "HlinkResolveShortcutToMoniker" => 30,
                "HlinkTranslateURL" => 31,
                "HlinkCreateExtensionServices" => 32,
                "HlinkPreprocessMoniker" => 33,
                _ => 4096 + idx,
            } - 1;
        }
    } else if dll_name.eq_ignore_ascii_case("winspool.drv") {
        // The default printer functions have no names in the import library
        // of Windows.
        for (idx, export) in exports.iter().enumerate() {
            slots[idx] = match export.name.as_str() {
                "GetDefaultPrinterA" => 201,
                "SetDefaultPrinterA" => 202,
                "GetDefaultPrinterW" => 203,
                "SetDefaultPrinterW" => 204,
                _ => 4096 + idx,
            } - 1;
        }
    }
    let functions = slots.iter().max().map_or(0, |slot| *slot + 1);
    let name_ptrs_off = eat_off + functions * 4;
    let ordinals_off = name_ptrs_off + n * 4;
    let mut edata = vec![0u8; ordinals_off + n * 2];

    let dll_name_off = push_cstr(&mut edata, dll_name);
    let mut name_offsets = Vec::new();
    for export in exports {
        name_offsets.push(push_cstr(&mut edata, &export.name));
    }
    for (idx, export) in exports.iter().enumerate() {
        if let ExportKind::Forward(target) = &export.kind {
            let off = push_cstr(&mut edata, target);
            function_rvas[idx] = edata_rva + off as u32;
        }
    }

    put_u32(&mut edata, 12, edata_rva + dll_name_off as u32);
    put_u32(&mut edata, 16, 1);
    put_u32(&mut edata, 20, functions as u32);
    put_u32(&mut edata, 24, n as u32);
    put_u32(&mut edata, 28, edata_rva + eat_off as u32);
    put_u32(&mut edata, 32, edata_rva + name_ptrs_off as u32);
    put_u32(&mut edata, 36, edata_rva + ordinals_off as u32);

    for (idx, rva) in function_rvas.iter().enumerate() {
        let slot = slots[idx];
        put_u32(&mut edata, eat_off + slot * 4, *rva);
        put_u32(
            &mut edata,
            name_ptrs_off + idx * 4,
            edata_rva + name_offsets[idx] as u32,
        );
        put_u16(&mut edata, ordinals_off + idx * 2, slot as u16);
    }

    edata
}

fn write_headers(
    out: &mut [u8],
    dll_name: &str,
    image_base: u64,
    text_virtual_size: u32,
    text_raw_size: u32,
    edata_rva: u32,
    edata_virtual_size: u32,
    edata_raw: u32,
    edata_raw_size: u32,
    size_of_image: u32,
    export_size: u32,
    resources: (u32, u32),
    imports: (u32, u32),
) {
    put_u16(out, 0, IMAGE_DOS_SIGNATURE);
    put_u32(out, 0x3C, PE_OFFSET as u32);

    let pe = PE_OFFSET;
    put_u32(out, pe, IMAGE_NT_SIGNATURE);
    let coff = pe + 4;
    put_u16(out, coff, IMAGE_FILE_MACHINE_AMD64);
    put_u16(out, coff + 2, 2);
    put_u16(out, coff + 16, OPTIONAL_HEADER_SIZE as u16);
    put_u16(
        out,
        coff + 18,
        IMAGE_FILE_EXECUTABLE_IMAGE | IMAGE_FILE_LARGE_ADDRESS_AWARE | IMAGE_FILE_DLL,
    );

    let opt = coff + 20;
    put_u16(out, opt, IMAGE_NT_OPTIONAL_HDR64_MAGIC);
    out[opt + 2] = 1;
    put_u32(out, opt + 4, text_raw_size);
    put_u32(out, opt + 8, edata_raw_size);
    put_u32(out, opt + 20, TEXT_RVA);
    put_u64(out, opt + 24, image_base);
    put_u32(out, opt + 32, SECTION_ALIGNMENT);
    put_u32(out, opt + 36, FILE_ALIGNMENT);
    put_u16(out, opt + 40, 10);
    put_u16(out, opt + 48, 10);
    put_u32(out, opt + 56, size_of_image);
    put_u32(out, opt + 60, HEADER_SIZE as u32);
    put_u16(out, opt + 68, IMAGE_SUBSYSTEM_WINDOWS_CUI);
    put_u16(out, opt + 70, 0x0140); // NX compatible, dynamic base
    put_u64(out, opt + 72, 0x100000);
    put_u64(out, opt + 80, 0x1000);
    put_u64(out, opt + 88, 0x100000);
    put_u64(out, opt + 96, 0x1000);
    put_u32(out, opt + 108, DATA_DIR_COUNT as u32);
    let reloc_dir = opt + 112 + 5 * 8; // IMAGE_DIRECTORY_ENTRY_BASERELOC
    put_u32(out, reloc_dir, TEXT_RVA + text_virtual_size - 8);
    put_u32(out, reloc_dir + 4, 8);
    let export_dir = opt + 112 + EXPORT_DIR_INDEX * 8;
    put_u32(out, export_dir, edata_rva);
    put_u32(out, export_dir + 4, export_size);
    let resource_dir = opt + 112 + 2 * 8;
    put_u32(out, resource_dir, resources.0);
    put_u32(out, resource_dir + 4, resources.1);
    let import_dir = opt + 112 + 8;
    put_u32(out, import_dir, imports.0);
    put_u32(out, import_dir + 4, imports.1);

    let section = opt + OPTIONAL_HEADER_SIZE;
    write_section_name(out, section, ".text");
    put_u32(out, section + 8, text_virtual_size);
    put_u32(out, section + 12, TEXT_RVA);
    put_u32(out, section + 16, text_raw_size);
    put_u32(out, section + 20, TEXT_RAW);
    put_u32(
        out,
        section + 36,
        IMAGE_SCN_CNT_CODE | IMAGE_SCN_MEM_EXECUTE | IMAGE_SCN_MEM_READ,
    );

    let section = section + 40;
    write_section_name(out, section, ".edata");
    put_u32(out, section + 8, edata_virtual_size);
    put_u32(out, section + 12, edata_rva);
    put_u32(out, section + 16, edata_raw_size);
    put_u32(out, section + 20, edata_raw);
    put_u32(
        out,
        section + 36,
        IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ,
    );

    let banner = format!("WXE generated {}\r\n", dll_name);
    let start = 0x40usize;
    let end = core::cmp::min(start + banner.len(), PE_OFFSET - 1);
    copy_at(out, start, &banner.as_bytes()[..end - start]);
}

fn dll_image_base(name: &str, seed: u32) -> u64 {
    let mut hash = seed.wrapping_add(0x5745_5845);
    for byte in name.bytes() {
        hash = hash.rotate_left(5) ^ (byte.to_ascii_lowercase() as u32);
    }
    let slot = if seed == 0 {
        (hash as u64 & 0x0FFF).max(1)
    } else {
        (seed as u64 & 0x0FFF).max(1)
    };
    0x0000_0001_8000_0000u64 + slot * 0x0100_0000
}

fn push_cstr(buf: &mut Vec<u8>, value: &str) -> usize {
    let off = buf.len();
    buf.extend_from_slice(value.as_bytes());
    buf.push(0);
    off
}

fn write_section_name(out: &mut [u8], off: usize, name: &str) {
    let bytes = name.as_bytes();
    let len = core::cmp::min(bytes.len(), 8);
    copy_at(out, off, &bytes[..len]);
}

fn split_once(value: &str, needle: char) -> Option<(&str, &str)> {
    let idx = value.find(needle)?;
    Some((&value[..idx], &value[idx + needle.len_utf8()..]))
}

fn copy_at(out: &mut [u8], off: usize, data: &[u8]) {
    let end = off + data.len();
    out[off..end].copy_from_slice(data);
}

fn align_up_u32(value: u32, align: u32) -> u32 {
    (value + align - 1) & !(align - 1)
}

fn put_u16(out: &mut [u8], off: usize, value: u16) {
    copy_at(out, off, &value.to_le_bytes());
}

fn put_u32(out: &mut [u8], off: usize, value: u32) {
    copy_at(out, off, &value.to_le_bytes());
}

fn put_u64(out: &mut [u8], off: usize, value: u64) {
    copy_at(out, off, &value.to_le_bytes());
}
