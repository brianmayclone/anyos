//! Binary Android XML fixtures. Index zero is android:name in the resource map.
use libaxe::manifest_info;

const NONE: u32 = u32::MAX;
const NAME: u32 = 0x01010003;
const POOL: &[&str] = &[
    "name",
    "maxSdkVersion",
    "http://schemas.android.com/apk/res/android",
    "manifest",
    "package",
    "org.anyos.example",
    "uses-permission",
    "android.permission.INTERNET",
    "application",
    "uses-permission-sdk-23",
    "required-feature",
    "android.permission.CAMERA",
    "android",
];

// Namespace, name, raw string, Res_value (size + type), typed data.
const INTERNET: [u32; 5] = [2, 0, NONE, 0x03000008, 7];

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn chunk(kind: u32, header: &[u32], data: &[u8]) -> Vec<u8> {
    let size = 8 + 4 * header.len() as u32;
    [
        words(&[kind | (size << 16), size + data.len() as u32]),
        words(header),
        data.to_vec(),
    ]
    .concat()
}

fn element(tag: u32, attrs: &[[u32; 5]], children: &[u8]) -> Vec<u8> {
    let mut start = words(&[NONE, tag, 20 | (20 << 16), attrs.len() as u32, 0]);
    for attr in attrs {
        start.extend(words(attr));
    }
    [
        chunk(0x102, &[1, NONE], &start),
        children.to_vec(),
        chunk(0x103, &[1, NONE], &words(&[NONE, tag])),
    ]
    .concat()
}

fn declared(map: &[u8], children: &[u8]) -> bool {
    let mut offsets = Vec::new();
    let mut strings = Vec::new();
    for s in POOL {
        offsets.push(strings.len() as u32);
        strings.extend([s.len() as u8; 2]);
        strings.extend(s.as_bytes());
        strings.push(0);
    }
    while strings.len() % 4 != 0 {
        strings.push(0);
    }
    let count = offsets.len() as u32;
    let pool = chunk(
        1,
        &[count, 0, 256, 28 + count * 4, 0],
        &[words(&offsets), strings].concat(),
    );
    let ns = words(&[12, 2]);
    let root = element(3, &[[NONE, 4, NONE, 0x03000008, 5]], children);
    let doc = [
        pool,
        map.to_vec(),
        chunk(0x100, &[1, NONE], &ns),
        root,
        chunk(0x101, &[1, NONE], &ns),
    ]
    .concat();
    let info = manifest_info(&chunk(3, &[], &doc)).unwrap();
    assert_eq!(info.package, "org.anyos.example");
    info.internet
}

fn requests(children: &[u8]) -> bool {
    declared(&chunk(0x180, &[], &words(&[NAME, 0x01010271])), children)
}

#[test]
fn one_unconditional_declaration() {
    let permission = element(6, &[INTERNET], &[]);
    let mut other = INTERNET;
    other[4] = 11;
    let camera = element(6, &[other], &[]);
    assert!(!requests(&[]));
    assert!(!requests(&camera));
    assert!(requests(&[camera, permission.clone()].concat()));
    let mut raw = INTERNET;
    raw[2] = 7;
    assert!(requests(&element(6, &[raw], &[])));
    assert!(!requests(&element(8, &[], &permission)));
    assert!(!requests(&permission.repeat(2)));
    assert!(!requests(&element(6, &[INTERNET, INTERNET], &[])));
}

#[test]
fn conditional_or_ambiguous_permissions_do_not_enable_network() {
    let permission = element(6, &[INTERNET], &[]);
    let max_sdk = [2, 1, NONE, 0x10000008, 30];
    for conditional in [
        element(6, &[INTERNET, max_sdk], &[]),
        element(9, &[INTERNET], &[]),
        element(6, &[INTERNET], &element(10, &[], &[])),
    ] {
        assert!(!requests(&conditional));
        assert!(!requests(&[permission.clone(), conditional].concat()));
    }
}

#[test]
fn compiled_attribute_and_literal_must_agree() {
    let permission = element(6, &[INTERNET], &[]);
    let map = chunk(0x180, &[], &words(&[NAME]));
    let mut wrong_end = permission.clone();
    let end_name = wrong_end.len() - 4;
    wrong_end[end_name] = 8;
    assert!(!declared(&map, &wrong_end));
    assert!(!declared(&[], &permission));
    assert!(!declared(
        &chunk(0x180, &[], &words(&[NAME + 1])),
        &permission
    ));
    assert!(!declared(&map.repeat(2), &permission));
    for (field, value) in [(0, NONE), (1, 1), (2, 11), (3, 0x01000008), (4, NONE)] {
        let mut attr = INTERNET;
        attr[field] = value;
        assert!(!requests(&element(6, &[attr], &[])));
    }
}
