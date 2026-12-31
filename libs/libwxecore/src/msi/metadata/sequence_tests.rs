//! The product may renumber a merged action, but must schedule it unambiguously.
use super::{module_sequence, Streams};
use alloc::vec::Vec;

const MODULE: &str = "ModuleInstallExecuteSequence";
const PRODUCT: &str = "InstallExecuteSequence";
const POOL: &[&str] = &[
    "",
    MODULE,
    PRODUCT,
    "Action",
    "Sequence",
    "BaseAction",
    "After",
    "Condition",
    "AppSearch",
    "RemoveFiles",
    "InstallFiles",
    "Installed",
    "UnknownAction",
    "CustomAction",
    "Type",
    "Source",
    "Target",
];

// MSI stores rows by column. Zero encodes NULL, including for nullable integers.
fn table<const N: usize>(rows: &[[u16; N]]) -> Vec<u8> {
    (0..N)
        .flat_map(|i| rows.iter().flat_map(move |row| row[i].to_le_bytes()))
        .collect()
}

const MODULE_ROWS: [[u16; 5]; 3] = [
    [8, 0x8000 + 50, 0, 0, 0],
    [10, 0x8000 + 4000, 0, 0, 0],
    [9, 0x8000 + 3500, 0, 0, 0],
];
const PRODUCT_ROWS: [[u16; 3]; 3] = [
    [8, 0, 0x8000 + 51],
    [9, 0, 0x8000 + 3501],
    [10, 0, 0x8000 + 4001],
];

fn package() -> Streams {
    let columns = [
        [1, 0x8001, 3, 0x8000 + 11584],
        [1, 0x8002, 4, 0x8000 + 5378],
        [1, 0x8003, 5, 0x8000 + 7488],
        [1, 0x8004, 6, 0x8000 + 5378],
        [1, 0x8005, 7, 0x8000 + 7679],
        [2, 0x8001, 3, 0x8000 + 11592],
        [2, 0x8002, 7, 0x8000 + 7679],
        [2, 0x8003, 4, 0x8000 + 5378],
        [13, 0x8001, 3, 0xad48],
        [13, 0x8002, 14, 0x8502],
        [13, 0x8003, 15, 0x9d48],
        [13, 0x8004, 16, 0x9dff],
    ];
    Streams::from([
        ("!_Columns".into(), table(&columns)),
        ("!ModuleInstallExecuteSequence".into(), table(&MODULE_ROWS)),
        ("!InstallExecuteSequence".into(), table(&PRODUCT_ROWS)),
    ])
}

fn accepted(db: &Streams) -> bool {
    module_sequence(db, POOL, MODULE, PRODUCT).is_some()
}

#[test]
fn merged_actions_allow_distinct_product_positions() {
    let mut db = package();
    assert!(accepted(&db));
    db.remove("!InstallExecuteSequence");
    assert!(!accepted(&db));
    db.insert("!InstallExecuteSequence".into(), table(&PRODUCT_ROWS[..2]));
    assert!(!accepted(&db));
}

#[test]
fn merged_actions_require_unique_names_and_positions() {
    let mut module = MODULE_ROWS;
    module[1][0] = module[0][0];
    let mut db = package();
    db.insert("!ModuleInstallExecuteSequence".into(), table(&module));
    assert!(!accepted(&db));

    // Keep every module action present when testing a duplicate product name.
    let mut product = PRODUCT_ROWS.to_vec();
    product.push([8, 0, 0x8000 + 60]);
    let mut db = package();
    db.insert("!InstallExecuteSequence".into(), table(&product));
    assert!(!accepted(&db));

    // Equal positions and reversal of the relative order are both ambiguous.
    for offset in [0, 1] {
        let mut module = MODULE_ROWS;
        module[0][1] = module[2][1] + offset;
        let mut db = package();
        db.insert("!ModuleInstallExecuteSequence".into(), table(&module));
        assert!(!accepted(&db), "module offset {offset}");

        let mut product = PRODUCT_ROWS;
        product[0][2] = product[1][2] + offset;
        let mut db = package();
        db.insert("!InstallExecuteSequence".into(), table(&product));
        assert!(!accepted(&db), "product offset {offset}");
    }
}

#[test]
fn merged_actions_reject_conditions_relative_rows_and_bad_positions() {
    for (column, value) in [(2, 9), (3, 0x8000), (3, 0x8001), (4, 11)] {
        let mut rows = MODULE_ROWS;
        rows[0][column] = value;
        let mut db = package();
        db.insert("!ModuleInstallExecuteSequence".into(), table(&rows));
        assert!(!accepted(&db), "module column {column} value {value}");
    }
    let mut rows = PRODUCT_ROWS;
    rows[0][1] = 11;
    let mut db = package();
    db.insert("!InstallExecuteSequence".into(), table(&rows));
    assert!(!accepted(&db));

    for value in [0, 0x8000, 0x7fff] {
        let mut module = MODULE_ROWS;
        module[0][1] = value;
        let mut db = package();
        db.insert("!ModuleInstallExecuteSequence".into(), table(&module));
        assert!(!accepted(&db), "module position {value}");

        let mut product = PRODUCT_ROWS;
        product[0][2] = value;
        let mut db = package();
        db.insert("!InstallExecuteSequence".into(), table(&product));
        assert!(!accepted(&db), "product position {value}");
    }
}

#[test]
fn merged_actions_reject_bad_names_and_malformed_tables() {
    for id in [0, 12, u16::MAX] {
        let mut db = package();
        let mut module = MODULE_ROWS;
        let mut product = PRODUCT_ROWS;
        module[0][0] = id;
        product[0][0] = id;
        db.insert("!ModuleInstallExecuteSequence".into(), table(&module));
        db.insert("!InstallExecuteSequence".into(), table(&product));
        assert!(!accepted(&db), "action id {id}");
    }
    for name in [
        "!ModuleInstallExecuteSequence",
        "!InstallExecuteSequence",
        "!_Columns",
    ] {
        let mut db = package();
        db.get_mut(name).unwrap().pop();
        assert!(!accepted(&db), "{name}");
    }
    for row in [1, 7] {
        let mut db = package();
        // Retype the Sequence column without changing the table size.
        db.get_mut("!_Columns").unwrap()[6 * 12 + row * 2] = 4;
        assert!(!accepted(&db), "schema row {row}");
    }
}

#[test]
fn merged_actions_require_signature_and_unshadowed_standard_names() {
    let mut db = package();
    assert!(accepted(&db));
    assert!(super::validate(&db, POOL).is_none());
    db.insert("!CustomAction".into(), table(&[[12, 0x8033, 11, 11]]));
    assert!(accepted(&db));
    db.insert("!CustomAction".into(), table(&[[8, 0x8033, 11, 11]]));
    assert!(!accepted(&db));
}

#[test]
fn retained_ui_actions_only_allow_search() {
    let mut pool = POOL.to_vec();
    pool[1] = "ModuleInstallUISequence";
    pool[2] = "InstallUISequence";
    let mut db = package();
    let product = db.remove("!InstallExecuteSequence").unwrap();
    db.remove("!ModuleInstallExecuteSequence");
    db.insert("!InstallUISequence".into(), product);
    for row in MODULE_ROWS {
        db.insert("!ModuleInstallUISequence".into(), table(&[row]));
        assert_eq!(module_sequence(&db, &pool, pool[1], pool[2]).is_some(), row[0] == 8);
    }
}
