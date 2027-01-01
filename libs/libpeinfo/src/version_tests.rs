// Replace the RT_VERSION payload in program() with nested version blocks.
fn version_block(key: &str, text: bool, value: &[u8], child: &[u8]) -> Vec<u8> {
    let units = if text { value.len() / 2 } else { value.len() };
    let mut block = vec![0, 0];
    block.extend((units as u16).to_le_bytes());
    block.extend((text as u16).to_le_bytes());
    block.extend(key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    block.resize(block.len().next_multiple_of(4), 0);
    block.extend_from_slice(value);
    if !child.is_empty() {
        block.resize(block.len().next_multiple_of(4), 0);
        block.extend_from_slice(child);
    }
    let size = block.len() as u16;
    block[..2].copy_from_slice(&size.to_le_bytes());
    block
}

fn version_image(fixed: &[u8], entry: &[u8]) -> Vec<u8> {
    let mut file = program("");
    let strings = if entry.is_empty() {
        Vec::new()
    } else {
        let table = version_block("040904B0", true, &[], entry);
        version_block("StringFileInfo", true, &[], &table)
    };
    let root = version_block("VS_VERSION_INFO", false, fixed, &strings);
    file[0x834..0x838].copy_from_slice(&(root.len() as u32).to_le_bytes());
    file[0xb00..0xb00 + root.len()].copy_from_slice(&root);
    file
}

fn fixed_product() -> Vec<u8> {
    let mut fields = [0u32; 13];
    fields[0] = 0xfeef04bd;
    fields[1] = 0x00010000;
    fields[2] = 0x00010000; // File version 1.0, a different field.
    fields[4] = 0x00030004;
    fields[5] = 0x00050006;
    fields.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn product_text(value: &str) -> Vec<u8> {
    let bytes: Vec<_> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    version_block("ProductVersion", true, &bytes, &[])
}

fn read_product(file: &[u8]) -> Option<String> {
    product_version(&mut |at, len| {
        let at = at as usize;
        file.get(at..(at + len).min(file.len())).map(Vec::from)
    })
}

#[test]
fn product_text_precedes_the_numeric_product_version() {
    let prefixed = version_image(&fixed_product(), &product_text("v2.3"));
    assert_eq!(read_product(&prefixed).as_deref(), Some("2.3"));
    for version in ["0.85", "8.9.9.1"] {
        let image = version_image(&fixed_product(), &product_text(version));
        assert_eq!(read_product(&image).as_deref(), Some(version));
    }
}

#[test]
fn fixed_product_requires_a_valid_signature_and_uses_product_fields() {
    let mut fixed = fixed_product();
    assert_eq!(read_product(&version_image(&fixed, &[])).as_deref(), Some("3.4.5.6"));
    fixed[16..20].copy_from_slice(&85u32.to_le_bytes());
    fixed[20..24].fill(0);
    assert_eq!(read_product(&version_image(&fixed, &[])).as_deref(), Some("0.85"));
    fixed[0] ^= 1;
    assert_eq!(read_product(&version_image(&fixed, &[])), None);
}

#[test]
fn malformed_or_multiline_versions_never_become_launcher_fields() {
    for value in ["", "1.2 rc", "v=2", "8.9\nexec=Other", "0.85\rwxe_link=Other.lnk"] {
        assert_eq!(read_product(&version_image(&[], &product_text(value))), None);
    }
    let unterminated = version_block("ProductVersion", true, &[b'2', 0], &[]);
    assert_eq!(read_product(&version_image(&[], &unterminated)), None);
    let mut entry = product_text("8.9.9.1");
    entry[2..4].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(read_product(&version_image(&[], &entry)), None);
    let mut file = version_image(&[], &product_text("0.85"));
    assert_eq!(read_product(&file).as_deref(), Some("0.85"));
    // Data still exists in the section but lies outside the declared root.
    file[0xb00..0xb02].copy_from_slice(&40u16.to_le_bytes());
    assert_eq!(read_product(&file), None);
}
