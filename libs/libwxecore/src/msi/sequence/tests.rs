use super::*;
fn set<const N: usize>(items: [(&'static str, &'static str); N]) -> Props<'static> {
    items.into_iter().map(|(k, v)| (k, Cow::Borrowed(v))).collect()
}

#[test]
fn deferred_stages_and_unknown_conditions() {
    let mut d = Deferred::default();
    let properties = set([("VersionNT", "603"), ("$Local", "3")]);
    for (kind, expr) in [
        (3073, "VersionNT<600 AND $Unknown=2"),
        (3137, "$Local > 2"),
        (11521, "$Local > 2"),
        (3649, "1"),
        (3393, "$Unknown=2"),
        (1024, "1"),
    ] {
        d.record(kind, condition(expr, &properties));
    }
    assert_eq!(
        (d.execute, d.rollback, d.commit, d.inactive, d.unresolved),
        (1, 1, 1, 1, 2)
    );
}

#[test]
fn favor_advertise_only_applies_to_default_selection() {
    let table = [1u16, 0, 0, 0, 0, 0x8001, 0, 0x8004]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let pool = ["", "Feature"];
    let db = Streams::from([("!Feature".into(), table)]);
    for (props, local, advertised) in [
        (Props::new(), false, true),
        (set([("ADDLOCAL", "ALL")]), true, false),
        (set([("REMOVE", "ALL")]), false, false),
        (set([("ADVERTISE", "Feature")]), false, true),
    ] {
        let mut selected = selected(&db, &pool, &props).unwrap();
        let names = advertise(&db, &pool, &props, &mut selected).unwrap();
        assert_eq!(names.contains(&"Feature"), advertised);
        assert_eq!(selected[0].1, Some(local));
    }
}

#[test]
fn transaction_properties_leave_non_property_state_unresolved() {
    let mut p = set([("PUBLIC", "1")]);
    let expr = "OTHER OR (PUBLIC AND NOT EXTRA)";
    public_inputs(expr, &mut p);
    assert_eq!(condition(expr, &p), Some(true));
    public_inputs("$Component OR %ENV OR Private", &mut p);
    assert_eq!(condition("$Component OR %ENV OR Private", &p), None);
}

#[test]
fn negated_groups_and_state_of_a_new_product() {
    let text = "NOT( (ADDEPLOY = 1 OR NOVSUI = 1 OR ADVERTISED =1 OR ProductState >= 1) )";
    for (value, result) in [("1", false), ("", true)] {
        let mut props = set([("NOVSUI", value)]);
        absent_inputs(text, &mut props);
        assert_eq!(condition(text, &props), Some(result));
    }
    let mut props = set([("VersionNT", "603")]);
    absent_inputs("VersionNT >= 501", &mut props);
    assert_eq!(condition("VersionNT >= 501", &props), Some(true));
}

#[test]
fn version_and_constant_properties() {
    let p = set([
        ("VersionNT", "603"),
        ("VersionNT64", "603"),
        ("OPTION", "TRUE"),
    ]);
    assert_eq!(condition("VersionNT>=602", &p), Some(true));
    assert_eq!(condition("OPTION=1", &p), Some(false));
    assert_eq!(condition("OPTION<>1", &p), Some(true));
    assert_eq!(condition("UNRESOLVED<>1", &p), None);
    assert_eq!(condition("VersionNT64 AND NOT OPTION", &p), Some(false));
    assert_eq!(condition("VersionNT < 600", &p), Some(false));
    assert_eq!(condition("UNKNOWN", &p), None);
    assert_eq!(condition("VersionNT>=602 OR X", &p), Some(true));
    assert_eq!(condition("VersionNT64 AND X", &p), None);
    assert_eq!(
        condition("X OR (OPTION~=\"true\" AND NOT UNKNOWN)", &p),
        None
    );
    assert_eq!(
        condition("X OR (OPTION~=\"true\" AND NOT 0)", &p),
        Some(true)
    );
    assert_eq!(condition("NOT (OPTION AND 1)", &p), Some(false));
    assert_eq!(condition("(X OR OPTION", &p), None);
}

#[test]
fn conditions_of_a_first_installation() {
    let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
    let pool = ["", "NEWER", "OWN", "text"];
    let mut db = Streams::new();
    assert_eq!(fresh_condition(&db, &pool, "VersionNT64 AND Msix64 AND MsiAMD64 > 5"), Some(true));
    assert_eq!(fresh_condition(&db, &pool, "NOT NEWER"), None);
    assert_eq!(first_condition(&db, &pool, "NOT NEWER"), None);
    // Without a related product the properties of the Upgrade table are empty.
    let mut row = [0u16; 8];
    row[7] = 1;
    db.insert("!Upgrade".into(), words(&row));
    assert_eq!(fresh_condition(&db, &pool, "NOT NEWER"), None);
    assert_eq!(first_condition(&db, &pool, "NOT NEWER"), Some(true));
    assert_eq!(first_condition(&db, &pool, "NEWER OR OWN"), None);
    // A default of the package takes part in its own way.
    db.insert("!Property".into(), words(&[1, 3]));
    assert_eq!(first_condition(&db, &pool, "NOT NEWER"), None);
}

#[test]
fn copy_property_without_expanding_twice() {
    let p = set([("Source", "[Nested]"), ("Nested", "text")]);
    assert_eq!(formatted("[Source]", &p).as_deref(), Some("[Nested]"));
    assert_eq!(formatted("[Nested]", &p).as_deref(), Some("text"));
    assert_eq!(formatted("/a=[Nested] [Source]", &p).as_deref(), Some("/a=text [Nested]"));
    for invalid in [
        "[Unknown]",
        "[#File]",
        "[%TEMP]",
        "[~]",
        "[]",
    ] {
        assert_eq!(formatted(invalid, &p), None);
    }
}

#[test]
fn feature_levels_respect_preselection_and_reject_ambiguous_matches() {
    let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
    let mut db = Streams::new();
    let pool = ["", "Extra", r#"REMOVE~<>"ALL""#, "1", "UNKNOWN"];
    db.insert(
        "!Feature".into(),
        words(&[1, 0, 0, 0, 0, 0x8014, 0, 0x8018]),
    );
    db.insert("!Condition".into(), words(&[1, 0x8001, 2]));
    let mut props = set([("REMOVE", "")]);
    assert_eq!(
        selected(&db, &pool, &props).unwrap(),
        [("Extra", Some(true))]
    );
    props.insert("ADDLOCAL", Cow::Borrowed("Main"));
    assert_eq!(
        selected(&db, &pool, &props).unwrap(),
        [("Extra", Some(false))]
    );
    props.remove("ADDLOCAL");
    db.insert("!Condition".into(), words(&[1, 0x8001, 4]));
    assert_eq!(selected(&db, &pool, &props).unwrap(), [("Extra", None)]);
    db.insert("!Condition".into(), words(&[1, 1, 0x8001, 0x8000, 2, 3]));
    assert!(selected(&db, &pool, &props).is_none());
}

#[test]
fn immediate_property_precedes_costing() {
    let mut db = Streams::new();
    let mut pool = vec![0u8; 4];
    let mut data = Vec::new();
    for s in [
        "CostFinalize",
        "SelectMode",
        "VersionNT>=602",
        "MODERN",
        "TRUE",
        "Test",
        "NOT MODERN",
        "CustomAction",
        "Action",
        "Type",
        "Source",
        "Target",
    ] {
        pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
        pool.extend_from_slice(&[1, 0]);
        data.extend_from_slice(s.as_bytes());
    }
    let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
    db.insert("!_StringPool".into(), pool);
    db.insert("!_StringData".into(), data);
    db.insert(
        "!InstallExecuteSequence".into(),
        words(&[1, 2, 0, 3, 0x8000 + 1000, 0x8000 + 797]),
    );
    db.insert("!CustomAction".into(), words(&[2, 0x8000 + 51, 4, 5, 0, 0]));
    db.insert("!Component".into(), words(&[6, 0, 0, 0x8000, 7, 0]));
    assert_eq!(preview(&db).unwrap().components, [("Test", Some(false))]);
    db.insert(
        "!InstallExecuteSequence".into(),
        words(&[1, 2, 0, 3, 0x8000 + 1000, 0x8000 + 1001]),
    );
    assert_eq!(preview(&db).unwrap().components, [("Test", None)]);

    // A pre-ExtendedType schema has four fields, all two bytes wide.
    db.insert(
        "!_Columns".into(),
        words(&[
            8, 8, 8, 8, 0x8001, 0x8002, 0x8003, 0x8004, 9, 10, 11, 12, 0xad48, 0x8502, 0x9d40,
            0x9dff,
        ]),
    );
    db.get_mut("!CustomAction").unwrap().truncate(8);
    assert_eq!(super::super::table_rows(&db, "CustomAction"), Some(1));
    assert_eq!(preview(&db).unwrap().components, [("Test", None)]);
    assert!(super::super::schedule::early(&db).unwrap().is_empty());
    db.get_mut("!_Columns").unwrap()[10] = 1;
    assert!(preview(&db).is_none());
    assert!(super::super::schedule::early(&db).is_none());
}

#[test]
fn set_target_path_uses_guest_identity_and_known_directories() {
    let mut db = Streams::new();
    let mut pool = vec![0; 4];
    let mut data = Vec::new();
    for s in [
        "CostFinalize",
        "SetDir",
        "INSTALLDIR",
        "[AppDataFolder]",
        "TARGETDIR",
        "NOT Privileged AND NOT AdminUser AND NOT Version9X",
        "Test",
        "ALLUSERS",
        "2",
        "VersionNT AND Privileged AND ALLUSERS",
        "InstallFiles",
        "ExternalState",
        "C:\\Temp",
        "Version9X",
        "Privileged",
        "AdminUser",
    ] {
        pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
        pool.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(s.as_bytes());
    }
    let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
    db.insert("!_StringPool".into(), pool);
    db.insert("!_StringData".into(), data);
    db.insert("!Directory".into(), words(&[3, 5, 0]));
    db.insert("!Property".into(), words(&[8, 14, 15, 16, 9, 9, 9, 9]));
    db.insert("!CustomAction".into(), words(&[2, 0x8023, 3, 4, 0, 0]));
    db.insert("!Component".into(), words(&[7, 0, 3, 0x8000, 10, 0]));
    let order = |cond, at| words(&[1, 2, 11, 0, cond, 0, 0x8001, at, 0x8003]);
    db.insert("!InstallExecuteSequence".into(), order(6, 0x8002));
    let options = Default::default();
    for admin in [false, true] {
        let p = cost_for_user(&db, &options, true, admin).unwrap();
        assert_eq!(p.components, [("Test", Some(admin))]);
        assert_eq!(
            p.aliases.get("INSTALLDIR").copied(),
            (!admin).then_some("AppDataFolder")
        );
        assert_eq!(p.handled_actions, ["SetDir"]);
    }
    for (cond, at) in [(12, 0x8002), (6, 0x8004)] {
        db.insert("!InstallExecuteSequence".into(), order(cond, at));
        assert!(cost_for_user(&db, &options, true, false).is_none());
    }
    db.insert("!InstallExecuteSequence".into(), order(6, 0x8002));
    for (key, value) in [(3, 13), (5, 4), (7, 4)] {
        db.insert(
            "!CustomAction".into(),
            words(&[2, 0x8023, key, value, 0, 0]),
        );
        assert!(cost_for_user(&db, &options, true, false).is_none());
    }
}

#[test]
#[ignore = "WXE_TEST_ISSCRIPT points at a private ISScript11 installer"]
fn installscript_user_and_machine_schedules() {
    let bytes = std::fs::read(std::env::var("WXE_TEST_ISSCRIPT").unwrap()).unwrap();
    let db = super::super::compound::decode(&bytes).unwrap();
    assert!(super::super::schedule::early(&db).unwrap().is_empty());
    let opts = super::super::options::Options {
        registry: true,
        deferred: true,
        ..Default::default()
    };
    for admin in [false, true] {
        let preview = cost_for_user(&db, &opts, false, admin).unwrap();
        assert!(cost_for_user(&db, &opts, true, admin).is_some());
        let owners =
            local_components(&db, &super::super::strings(&db).unwrap(), &preview).unwrap();
        for component in ["ISBEW64.exe", "ISBEW64A.exe"] {
            assert_eq!(owners[component], Some(true));
        }
        for (id, expected) in [
            ("IDriverT.exe", admin),
            ("PerUser", !admin),
            ("PerMachine", admin),
        ] {
            assert!(preview.components.contains(&(id, Some(expected))));
        }
        assert_eq!(
            preview.aliases.get("INSTALLDIR").copied(),
            (!admin).then_some("AppDataFolder")
        );
        assert!(preview.handled_actions.contains(&"SetBaseToUserFolder"));
    }
}
