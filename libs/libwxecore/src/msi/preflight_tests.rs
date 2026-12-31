// SPDX-License-Identifier: MIT
use super::{compound, options::Options, plan, plan_with, strings, word, Streams};
use alloc::vec::Vec;

fn add_text(db: &mut Streams, text: &str) -> u16 {
    let id = u16::try_from(strings(db).unwrap().len()).unwrap();
    let pool = db.get_mut("!_StringPool").unwrap();
    pool.extend_from_slice(&u16::try_from(text.len()).unwrap().to_le_bytes());
    pool.extend_from_slice(&1u16.to_le_bytes());
    db.get_mut("!_StringData")
        .unwrap()
        .extend_from_slice(text.as_bytes());
    id
}

#[test]
fn nonempty_remove_registry_is_rejected_before_reading_payload() {
    // Reuse the two-file WiX demo and its actual component, without changing
    // the cabinet, component selection or execute sequence.
    let input = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    let mut db = compound::decode(&input).unwrap();
    let options = Options {
        registry: true,
        deferred: true,
        ..Options::default()
    };
    let component = u16::try_from(word(&db["!Component"], 0).unwrap()).unwrap();
    let row = [
        add_text(&mut db, "RemoveDemoValue"),
        0x8001, // HKCU
        add_text(&mut db, r"Software\MsiDemo"),
        add_text(&mut db, "OldValue"),
        component,
    ];
    db.insert("!RemoveRegistry".into(), Vec::new());
    assert_eq!(plan(&db, &options).unwrap().files.len(), 2);

    db.insert(
        "!RemoveRegistry".into(),
        row.into_iter().flat_map(u16::to_le_bytes).collect(),
    );
    assert!(plan_with::<Vec<u8>>(&db, &options, |_| {
        panic!("RemoveRegistry must fail before payload access")
    })
    .is_none());
}

#[test]
fn installed_program_action_is_not_a_directory_command() {
    let input = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    let mut db = compound::decode(&input).unwrap();
    let options = Options {
        registry: true,
        deferred: true,
        ..Options::default()
    };
    let name = add_text(&mut db, "RunInstalledFile");
    let file = u16::try_from(word(&db["!File"], 0).unwrap()).unwrap();
    let args = add_text(&mut db, "/example");
    let condition = add_text(&mut db, "NOT REMOVE");
    // Source is a File key (type 18), not a Directory key (type 34).
    let row = [name, 0x8000 + 3154, file, args, 0, 0];
    db.insert("!CustomAction".into(), row.into_iter().flat_map(u16::to_le_bytes).collect());
    assert_eq!(plan(&db, &options).unwrap().files.len(), 2);

    let seq = db.get_mut("!InstallExecuteSequence").unwrap();
    let rows = seq.len() / 6;
    for (column, field) in [name, condition, 0x8000 + 4001].into_iter().enumerate().rev() {
        let at = (column + 1) * 2 * rows;
        seq.splice(at..at, field.to_le_bytes());
    }
    assert!(super::sequence::with_options(&db, &options).is_some());
    assert!(super::sequence::cost(&db, &options, true).is_none());
    assert!(plan_with::<Vec<u8>>(&db, &options, |_| {
        panic!("unsupported file action must fail before reading payload")
    }).is_none());
}

fn with_location(target: &str, condition: &str, order: u16) -> Streams {
    let input = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    let mut db = compound::decode(&input).unwrap();
    let [assign, check, key, value, lib, entry, cond] = [
        "SetLocation",
        "Check",
        "ARPINSTALLLOCATION",
        target,
        "Probe",
        "CheckLocation",
        condition,
    ]
    .map(|s| {
        if s.is_empty() {
            0
        } else {
            add_text(&mut db, s)
        }
    });
    let words = |v: &[u16]| {
        v.iter()
            .copied()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    db.insert("!Binary".into(), words(&[lib, 0]));
    db.insert(
        "!CustomAction".into(),
        words(&[
            assign, check, 0x8033, 0x8001, key, lib, value, entry, 0, 0, 0, 0,
        ]),
    );
    let seq = db.get_mut("!InstallExecuteSequence").unwrap();
    let rows = seq.len() / 6;
    for (column, pair) in [[assign, check], [cond, 0], [0x8000 + order, 0x8000 + 3999]]
        .into_iter()
        .enumerate()
        .rev()
    {
        let at = (column + 1) * 2 * rows;
        seq.splice(at..at, words(&pair));
    }
    db
}

#[test]
fn live_directory_after_cost_without_early_actions() {
    let db = with_location("[INSTALLDIR]", "", 1001);
    let mut options = Options {
        registry: true,
        deferred: true,
        ..Options::default()
    };
    let (early, _) = super::schedule::early_plan(&db, &options, |_| Some(true)).unwrap();
    assert!(early.is_empty());
    let (late, names) = super::schedule::before_files(&db, &options, &[], |_| Some(true)).unwrap();
    assert_eq!(names, ["Check"]);
    assert!(late.windows(3).any(|s| s[0].name == "CostFinalize"
        && s[1].name == "SetLocation"
        && s[2].name == "Check"));
    options.immediate = true;
    options.script_actions.push("Check".into());
    let key = "ARPINSTALLLOCATION";
    let valid = r"C:\Program Files (x86)\MsiDemo\";
    options.values.insert(key.into(), valid.into());
    assert!(super::sequence::cost(&db, &options, false).is_some());
    let accepts =
        |db: &Streams, options: &Options| super::sequence::cost(db, options, true).is_some();
    assert!(!accepts(&db, &options));
    options.record_late_cost(&late, false);
    assert!(!accepts(&db, &options));
    options.late_location.as_mut().unwrap().observed = Some("wrong".into());
    assert!(!accepts(&db, &options));
    options.late_location.as_mut().unwrap().observed = Some(valid.into());
    assert!(accepts(&db, &options));
    assert_eq!(plan(&db, &options).unwrap().files.len(), 2);
    for variant in [
        with_location("literal", "", 1001),
        with_location("[MISSING]", "", 1001),
        with_location("[INSTALLDIR]", "1", 1001),
        with_location("[INSTALLDIR]", "", 1000),
    ] {
        assert!(!accepts(&variant, &options));
    }
    options.values.insert(key.into(), r"C:\Elsewhere".into());
    assert!(!accepts(&db, &options));
    options.values.remove(key);
    assert!(!accepts(&db, &options));
    options.record_late_cost(&late, true);
    options.values.insert(key.into(), "wrong".into());
    assert!(!accepts(&db, &options));
    options.values.remove(key);
    assert!(accepts(&db, &options));
    assert_eq!(plan(&db, &options).unwrap().files.len(), 2);
    options.record_late_cost(&late, false);
    options.replay = true;
    assert!(accepts(&db, &options));
    assert_eq!(plan(&db, &options).unwrap().files.len(), 2);
    assert!(!accepts(&with_location("[MISSING]", "", 1001), &options));
}

#[test]
fn extension_and_verb_need_registration_before_payload_access() {
    let input = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    let mut db = compound::decode(&input).unwrap();
    let options = Options {
        registry: true,
        deferred: true,
        ..Options::default()
    };
    let component = word(&db["!Component"], 0).unwrap() as u16;
    let feature = word(&db["!Feature"], 0).unwrap() as u16;
    let ext = add_text(&mut db, "demo");
    let prog = add_text(&mut db, "Example.demo");
    let verb = add_text(&mut db, "open");
    let args = add_text(&mut db, r#""%1""#);
    for (name, row) in [
        ("!Extension", [ext, component, prog, 0, feature]),
        ("!Verb", [ext, verb, 0, 0, args]),
    ] {
        db.insert(name.into(), Vec::new());
        assert_eq!(plan(&db, &options).unwrap().files.len(), 2);
        db.insert(name.into(), row.into_iter().flat_map(u16::to_le_bytes).collect());
        assert!(plan_with::<Vec<u8>>(&db, &options, |_| {
            panic!("unsupported association must fail before payload access")
        }).is_none());
        db.remove(name);
    }
}
