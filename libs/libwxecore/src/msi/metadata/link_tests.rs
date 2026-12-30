use super::component_key;
use alloc::format;

const GUID: &str = "ABCDEF01_2345_6789_ABCD_EF0123456789";
const MODULE: &str = "Sample.ABCDEF01_2345_6789_ABCD_EF0123456789";

#[test]
fn short_component_keys_keep_the_usual_identifier_rules() {
    for name in ["A", "_Part.2", "Part.OtherModule"] {
        assert!(component_key(name, MODULE), "{name}");
    }
    assert!(component_key(&"A".repeat(72), MODULE));
    assert!(!component_key(&"A".repeat(73), MODULE));
    for name in ["", "2Part", ".Part", "Bad-Key", "A B", "Ä"] {
        assert!(!component_key(name, MODULE), "{name}");
    }
}

#[test]
fn long_component_keys_require_a_valid_prefix_and_the_linked_module_suffix() {
    // The dot and GUID add 37 bytes to the original component key.
    for length in [36, 72] {
        let prefix = format!("Part.{}", "x".repeat(length - 5));
        assert!(component_key(&format!("{prefix}.{GUID}"), MODULE));
    }
    let prefix = "A".repeat(72);
    for name in [
        format!("{prefix}A.{GUID}"),
        format!("9{prefix:.71}.{GUID}"),
        format!(".{prefix:.71}.{GUID}"),
        format!("Bad-Key.{}.{GUID}", "A".repeat(40)),
        format!("{prefix}_{GUID}"),
        format!("{prefix}.ABCDEF01_2345_6789_ABCD_EF0123456780"),
        format!("{prefix}.{}", GUID.to_ascii_lowercase()),
        format!("{prefix}.{GUID}A"),
    ] {
        assert!(!component_key(&name, MODULE), "{name}");
    }
}

#[test]
fn qualified_link_still_needs_the_exact_component_and_signature_language() {
    fn words(values: &[u16]) -> alloc::vec::Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }
    let name = format!("{}.{GUID}", "A".repeat(37));
    let pool = [
        "",
        "ModuleSignature",
        "ModuleComponents",
        "ModuleID",
        "Language",
        "Version",
        "Component",
        MODULE,
        "1.0",
        &name,
        "Other",
    ];
    // Column-major schemas for ModuleSignature and ModuleComponents.
    let mut db = super::Streams::from([
        (
            "!_Columns".into(),
            words(&[
                1, 1, 1, 2, 2, 2, 0x8001, 0x8002, 0x8003, 0x8001, 0x8002, 0x8003, 3, 4, 5, 6, 3, 4,
                0xad48, 0xa502, 0x8d48, 0xad48, 0xad48, 0xa502,
            ]),
        ),
        ("!Component".into(), words(&[9, 0, 0, 0, 0, 0])),
    ]);
    let signature = words(&[7, 0x8000, 8]);
    let link = words(&[9, 7, 0x8000]);
    assert!(super::modules(&db, &pool, &signature, &link).is_some());
    assert!(super::modules(&db, &pool, &signature, &words(&[9, 7, 0x8001])).is_none());
    db.insert("!Component".into(), words(&[10, 0, 0, 0, 0, 0]));
    assert!(super::modules(&db, &pool, &signature, &link).is_none());
}
