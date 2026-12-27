// Reviewed Intel Store releases. See tests/axe/{slot,slot3,game_slots}.py.
static APK: Spec = Spec {
    path: "/system/app/AXEStore2/AXEStore2.apk",
    name: "AXEStore2.apk",
    size: 61_500_372,
    pins: include_str!("slot2.sha256"),
    code: &[(31375360, 0x1ec0), (37306368, 0x1280), (37388288, 0x216b20)],
};
static GAME: Spec = Spec {
    path: "/system/app/AXEStore3/AXEStore3.apk",
    name: "b7953d1f3142947e17df7e608439225e9682124775d1cd1173824de1e7bb32ad.apk",
    size: 27_662_625,
    pins: include_str!("slot3.sha256"),
    code: &[],
};
static LIBRARY: Spec = Spec {
    path: "/system/lib64/libgdx.so",
    name: "AXEStore3.so",
    size: 193_008,
    pins: "6b8527a3c338cbf9515462ca5fd3ba1a14ef1f92ad94161e1442eb94270653ca",
    code: &[(0, 0x2e6d0)],
};

static GAME4: Spec = Spec {
    path: "/system/app/AXEStore4/AXEStore4.apk",
    name: "0b3c7c5352cbee5d5952a3d411ce1357546dba14709162b499e4a441356b28df.apk",
    size: 9_855_266,
    pins: include_str!("slot4.sha256"),
    code: &[],
};
static GDX4: Spec = Spec {
    path: "/system/lib64/libgdx.so",
    name: "AXEStore4.so",
    size: 193_008,
    pins: "5a4c83c5c2dae70aadbd6ed81e023fe7562b9b29927e10ae6fa399f7c12238fd",
    code: &[(0, 0x2e6d0)],
};
static FREETYPE4: Spec = Spec {
    path: "/system/lib64/libgdx-freetype.so",
    name: "AXEStore4-freetype.so",
    size: 888_928,
    pins: "2d5c92f093aace92c13ae0ee1369c7f3cda325454582178dd8c1936784e34654",
    code: &[(0, 0xd2410)],
};
static GAME5: Spec = Spec {
    path: "/system/app/AXEStore5/AXEStore5.apk",
    name: "462cd3365cbb18c029805d140db31261043626a842c14d6fe156f8e843addaf4.apk",
    size: 30_517_605,
    pins: include_str!("slot5.sha256"),
    code: &[],
};
static GDX5: Spec = Spec {
    path: "/system/lib64/libgdx.so",
    name: "AXEStore5.so",
    size: 193_008,
    pins: "6b8527a3c338cbf9515462ca5fd3ba1a14ef1f92ad94161e1442eb94270653ca",
    code: &[(0, 0x2e6d0)],
};
static FREETYPE5: Spec = Spec {
    path: "/system/lib64/libgdx-freetype.so",
    name: "AXEStore5-freetype.so",
    size: 910_952,
    pins: "7194bab4ed6b2a9d4e4cb1d3d539b48bf3130b60679f6076166bad380ca9f597",
    code: &[(0, 0xd7460)],
};

// Identical sonames in different APKs never share an executable snapshot.
// The immutable APK selected by this namespace determines the digest and
// executable segment ranges for each library.
static LIBRARIES: &[(&Spec, &[&Spec])] = &[
    (&GAME, &[&LIBRARY]),
    (&GAME4, &[&GDX4, &FREETYPE4]),
    (&GAME5, &[&GDX5, &FREETYPE5]),
];
