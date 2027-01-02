use super::{cabinet, file_hashes, target_name, Streams};

#[test]
#[cfg(wxe_native_lzx)]
#[ignore = "WXE_ISSCRIPT_MSI must point to the original trial ISScript11.Msi"]
fn installscript_engine_plan() {
    let input = std::fs::read(std::env::var("WXE_ISSCRIPT_MSI").unwrap()).unwrap();
    assert_eq!(super::verify_payload(&input), Some((12, 2701271, 2)));
    let db = super::compound::decode(&input).unwrap();
    let mut options = super::options::Options::default();
    options.registry = true;
    options.deferred = true;
    let package = super::plan(&db, &options).unwrap();
    assert_eq!(package.files.len(), 12);
    let file = |suffix: &str| &package.files.iter()
        .find(|(path, _)| path.ends_with(suffix)).unwrap().1;
    assert_eq!(file("/IDriver.exe"), file("/IDriver2.exe"));
    let path = crate::typelib::registered_path(
        "{6AB6BBD4-8C50-4F3D-9724-314F3D2478E9}",
        |key, name| {
            let key = alloc::format!(r"Software\Classes\{key}");
            let value = package.registry.iter().find(|v| {
                v.key.eq_ignore_ascii_case(&key) && v.name == name && v.kind == 1
            })?;
            let units: alloc::vec::Vec<_> = value.data.chunks_exact(2)
                .map(|w| u16::from_le_bytes([w[0], w[1]])).collect();
            alloc::string::String::from_utf16(units.strip_suffix(&[0])?).ok()
        },
    ).unwrap();
    let server = path.strip_prefix("C:\\").unwrap().replace('\\', "/");
    let bytes = crate::typelib::resource(file(&server)).unwrap();
    assert!(bytes.starts_with(b"SLTG"));
    let iid = [0xd4, 0xbb, 0xb6, 0x6a, 0x50, 0x8c, 0x3d, 0x4f,
               0x97, 0x24, 0x31, 0x4f, 0x3d, 0x24, 0x78, 0xe9];
    let ty = crate::sltg::lookup(bytes, &iid).unwrap();
    assert_eq!(ty.name, "IISInstallDriver");
    assert_eq!(crate::typelib::iid_text(&iid), "{6AB6BBD4-8C50-4F3D-9724-314F3D2478E9}");
    let signature = crate::automation_abi::encode(&iid, &ty).unwrap();
    assert_eq!(signature.len(), 824);
    assert_eq!(&signature[20..22], &[27, 20]);
    assert_eq!(ty.methods.len(), 20);
    for (name, slot) in [("Install", 10), ("Initialize", 11)] {
        let m = ty.methods.iter().find(|m| m.name == name).unwrap();
        assert_eq!((m.slot, m.callconv, m.result.vt), (Some(slot), 4, 25));
        let size: Option<u16> = m.arguments.iter().map(|p| p.stack_bytes.map(u16::from)).sum();
        assert_eq!(size, Some(16));
    }
    let helper = file("/ISBEW64.exe");
    let offset = super::long(helper, 0x3c).unwrap();
    assert_eq!(super::word(helper, offset + 4), Some(0x8664));
    assert!(package.registry.iter().any(|v| v.root == 18 && v.name == "Type"
        && v.key == r"SYSTEM\CurrentControlSet\Services\IDriverT"));
    assert!(package.registry.iter().any(|v| v.kind == 0 && v.name.is_empty()
        && v.key.ends_with(r"\Programmable")));
}

#[test]
fn empty_file_hash_sentinel_is_size_bound() {
    let digest = anyos_std::crypto::md5(&[]);
    assert!(super::matches_file_hash(0, digest, [0; 16]));
    assert!(super::matches_file_hash(0, digest, digest));
    assert!(!super::matches_file_hash(1, digest, [0; 16]));
    assert!(!super::matches_file_hash(0, digest, [1; 16]));
}

#[test]
fn only_equal_version_itanium_amd64_pairs_can_share_a_path() {
    let file = |machine: u16| {
        let mut data = vec![0; 128];
        data[..2].copy_from_slice(b"MZ");
        data[60] = 64;
        data[64..66].copy_from_slice(b"PE");
        data[68..70].copy_from_slice(&machine.to_le_bytes());
        data[86] = 2;
        data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        (String::from("Bin/Helper.exe"), data)
    };
    let choose = |a, b, versions: &[&str]| {
        let mut files = vec![file(a), file(b)];
        super::select_architecture(&mut files, versions)?;
        Some(files)
    };
    for (a, b) in [(0x200, 0x8664), (0x8664, 0x200)] {
        assert_eq!(choose(a, b, &["1.2", "1.2"]), Some(vec![file(0x8664)]));
        assert!(choose(a, b, &["1.2", "2.0"]).is_none());
        assert!(choose(a, b, &["", ""]).is_none());
    }
    assert!(choose(0x14c, 0x8664, &["1", "1"]).is_none());
}

#[test]
fn components_can_bring_the_same_file_to_one_folder() {
    let choose = |rows: &[(&str, &[u8], &str)]| {
        let mut files: Vec<_> = rows.iter().map(|(name, data, _)| (String::from(*name), data.to_vec())).collect();
        let versions: Vec<_> = rows.iter().map(|row| row.2).collect();
        super::select_architecture(&mut files, &versions)?;
        Some(files.into_iter().map(|(name, _)| name).collect::<Vec<_>>())
    };
    let (a, b) = (("App/Log.dll", &b"one"[..], "7.2"), ("App/Main.exe", &b"two"[..], "1.0"));
    assert_eq!(choose(&[a, b, a, a]), Some(vec!["App/Log.dll".into(), "App/Main.exe".into()]));
    assert_eq!(choose(&[a, ("APP/log.dll", b"one", "7.2")]), Some(vec!["App/Log.dll".into()]));
    assert_eq!(choose(&[("App/a.txt", b"x", ""), ("App/a.txt", b"x", "")]), Some(vec!["App/a.txt".into()]));
    // Which of two different files wins is not decided here.
    for other in [("App/Log.dll", &b"new"[..], "7.2"), ("App/Log.dll", b"longer", "7.2"), ("App/Log.dll", b"one", "7.3")] {
        assert_eq!(choose(&[a, other]), None);
    }
}

#[test]
fn sparse_hash_rows_use_their_own_column_count() {
    let pool = ["", "A", "B"];
    let mut db = Streams::new();
    let mut table = vec![0; 40];
    table[..8].copy_from_slice(&[1, 0, 2, 0, 0, 128, 0, 128]);
    table[8..12].copy_from_slice(&0x81020304u32.to_le_bytes());
    table[36..40].copy_from_slice(&0x85060708u32.to_le_bytes());
    db.insert("!MsiFileHash".into(), table.clone());
    let hashes = file_hashes(&db, &pool, 3).unwrap();
    assert_eq!(&hashes["A"][..4], &[4, 3, 2, 1]);
    assert_eq!(&hashes["B"][12..], &[8, 7, 6, 5]);
    for (index, bad) in [(0, 0), (0, 3), (2, 1), (4, 1)] {
        let mut invalid = table.clone();
        invalid[index] = bad;
        db.insert("!MsiFileHash".into(), invalid);
        assert!(file_hashes(&db, &pool, 3).is_none());
    }
}

#[test]
fn embedded_target_names() {
    assert_eq!(
        target_name("HELLO~1.TXT|Hello World.txt", false),
        Some("Hello World.txt")
    );
    assert_eq!(
        target_name("FOLDER~1|My Folder:FOLDER~1", true),
        Some("My Folder")
    );
    assert_eq!(target_name("My Folder:.", true), Some("My Folder"));
    for invalid in [
        "|x",
        "x|",
        "x|y|z",
        "x|../y",
        "x|NUL.exe",
        "..|x",
        "x:../y",
        "a:b:c",
    ] {
        assert!(target_name(invalid, true).is_none());
    }
    assert!(target_name("a:b", false).is_none());
}

#[test]
fn two_folders_and_an_alias() {
    let mut cab = vec![0u8; 52];
    cab[..4].copy_from_slice(b"MSCF");
    cab[16] = 52;
    cab[26] = 2;
    cab[28] = 3;
    for (index, folder) in [0, 1, 0].into_iter().enumerate() {
        let mut file = [0; 18];
        file[0] = 3;
        file[8] = folder;
        file[16] = b'a' + index as u8;
        cab.extend_from_slice(&file);
    }
    for (i, data) in [b"abc", b"xyz"].into_iter().enumerate() {
        let start = 36 + i * 8;
        cab[start] = cab.len() as u8;
        cab[start + 4] = 1;
        cab.extend_from_slice(&[0, 0, 0, 0, 3, 0, 3, 0]);
        cab.extend_from_slice(data);
    }
    cab[8] = cab.len() as u8;
    let files = cabinet(&cab).unwrap();
    assert_eq!(files["a"], b"abc");
    assert_eq!(files["b"], b"xyz");
    assert_eq!(files["c"], b"abc");
    for (offset, bad) in [(88, 2), (92, 1), (96, 2), (44, 1), (106, 1)] {
        let mut corrupt = cab.clone();
        corrupt[offset] = bad;
        assert!(cabinet(&corrupt).is_none());
    }
}
