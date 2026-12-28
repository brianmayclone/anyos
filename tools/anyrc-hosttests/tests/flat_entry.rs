use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
use anyrc::linker::anyos::{parse_elf64_header, program_headers, to_flat_binary};

fn build(src: &str, os: &str) -> Vec<u8> {
    let opts = CompileOptions {
        input: "probe.rs".into(),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Bin,
        emit: EmitKind::Exe,
        cfg_flags: vec![format!("target_os=\"{os}\"")],
        ..Default::default()
    };
    compile(src, &opts.input, &opts).unwrap()
}

fn entry(elf: &[u8]) -> &[u8] {
    let hdr = parse_elf64_header(elf).unwrap();
    let ph = program_headers(elf, &hdr)
        .unwrap()
        .into_iter()
        .find(|ph| ph.ty == 1 && (ph.vaddr..ph.vaddr + ph.filesz).contains(&hdr.entry))
        .unwrap();
    &elf[(ph.offset + hdr.entry - ph.vaddr) as usize..]
}

fn call_target(code: &[u8], at: usize) -> usize {
    assert_eq!(code[at], 0xe8);
    let next = at + 5;
    let offset = i32::from_le_bytes(code[at + 1..next].try_into().unwrap());
    next.checked_add_signed(offset as isize).unwrap()
}

#[test]
fn anyos_elf_and_flat_align_before_calling_main() {
    let elf = build("fn main() {}", "anyos");
    let bin = to_flat_binary(&elf).unwrap();
    // Same x86-64 entry ABI as anyos_std::entry!.
    assert_eq!(&bin[..2], &[0x50, 0xe8]);
    assert_eq!(&bin[6..8], &[0x0f, 0x0b]);
    let start = call_target(&bin, 1);
    assert_eq!(
        0x0800_0000 + start as u64,
        parse_elf64_header(&elf).unwrap().entry
    );
    for code in [entry(&elf), &bin[start..]] {
        // and rsp, -16; call main. The return address leaves main at rsp % 16 == 8.
        assert_eq!(&code[..4], &[0x48, 0x83, 0xe4, 0xf0]);
        let main = call_target(code, 4);
        assert!(main >= 24);
        assert_eq!(&code[main..main + 4], &[0x55, 0x48, 0x89, 0xe5]);
    }
}

#[test]
fn linux_and_custom_entry_points_keep_their_abi() {
    let linux = build("fn main() {}", "linux");
    assert_eq!(entry(&linux)[0], 0xe8);
    let custom = build("#![no_main]\n#[no_mangle] pub fn _start() {}", "anyos");
    let bin = to_flat_binary(&custom).unwrap();
    let start = call_target(&bin, 1);
    for code in [entry(&custom), &bin[start..]] {
        assert_eq!(&code[..4], &[0x55, 0x48, 0x89, 0xe5]);
    }
}
