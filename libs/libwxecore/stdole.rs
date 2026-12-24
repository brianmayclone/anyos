// SPDX-License-Identifier: MIT
// Build-time writer of stdole2.tlb, the standard type library "stdole" 2.0.
// Nearly every type library refers to its IUnknown and IDispatch. The types
// are written from the public OLE Automation interface definitions. One
// file serves both widths: readers scale the layout of a Win32 library.
use T::*;

#[derive(Clone, Copy)]
enum T {
    V(u16),
    P(&'static T),
    A(&'static T, u32),
    N(&'static str),
}
const I2: T = V(2);
const I4: T = V(3);
const R4: T = V(4);
const CY: T = V(6);
const BSTR: T = V(8);
const BOOL: T = V(11);
const VARIANT: T = V(12);
const UNKNOWN: T = V(13);
const UI1: T = V(17);
const UI2: T = V(18);
const UI4: T = V(19);
const INT: T = V(22);
const UINT: T = V(23);
const VOID: T = V(24);
const HR: T = V(25);
const PVOID: T = P(&VOID);
const PGUID: T = P(&N("GUID"));

const IN: u32 = 1;
const OUT: u32 = 2;
const RET: u32 = 10;
const METHOD: u32 = 1;
const GET: u32 = 2;
const PUT: u32 = 4;

type Param = (&'static str, T, u32);
/// DISPID, name, kind of call, result, parameters.
struct F(u32, &'static str, u32, T, &'static [Param]);
struct Ty {
    name: &'static str,
    guid: &'static str,
    kind: u32,
    flags: u32,
    base: &'static str,
    alias: T,
    size: u32,
    funcs: &'static [F],
    /// Name, type, offset or value or DISPID.
    vars: &'static [(&'static str, T, u32)],
}
const NONE: Ty = Ty { name: "", guid: "", kind: 0, flags: 0, base: "", alias: VOID, size: 0, funcs: &[], vars: &[] };
const RECORD: u32 = 1;
const INTERFACE: u32 = 3;
const DISPATCH: u32 = 4;
const CLASS: u32 = 5;
const ALIAS: u32 = 6;
const RESTRICTED: u32 = 0x200;
const HIDDEN: u32 = 0x10;

const fn alias(name: &'static str, guid: &'static str, alias: T, size: u32) -> Ty {
    Ty { name, guid, kind: ALIAS, alias, size, ..NONE }
}

const TYPES: &[Ty] = &[
    Ty {
        name: "GUID", kind: RECORD, flags: HIDDEN, size: 16,
        vars: &[("Data1", UI4, 0), ("Data2", UI2, 4), ("Data3", UI2, 6), ("Data4", A(&UI1, 8), 8)], ..NONE
    },
    Ty {
        name: "DISPPARAMS", kind: RECORD, flags: HIDDEN, size: 16,
        vars: &[("rgvarg", P(&VARIANT), 0), ("rgdispidNamedArgs", P(&I4), 4), ("cArgs", UINT, 8), ("cNamedArgs", UINT, 12)],
        ..NONE
    },
    Ty {
        name: "EXCEPINFO", kind: RECORD, flags: HIDDEN, size: 32,
        vars: &[
            ("wCode", UI2, 0), ("wReserved", UI2, 2), ("bstrSource", BSTR, 4), ("bstrDescription", BSTR, 8),
            ("bstrHelpFile", BSTR, 12), ("dwHelpContext", UI4, 16), ("pvReserved", PVOID, 20),
            ("pfnDeferredFillIn", PVOID, 24), ("scode", I4, 28),
        ],
        ..NONE
    },
    Ty {
        name: "IUnknown", guid: "00000000-0000-0000-C000-000000000046", kind: INTERFACE, flags: RESTRICTED | HIDDEN,
        funcs: &[
            F(0x6000_0000, "QueryInterface", METHOD, HR, &[("riid", PGUID, IN), ("ppvObj", P(&PVOID), OUT)]),
            F(0x6000_0001, "AddRef", METHOD, UI4, &[]),
            F(0x6000_0002, "Release", METHOD, UI4, &[]),
        ],
        ..NONE
    },
    Ty {
        name: "IDispatch", guid: "00020400-0000-0000-C000-000000000046", kind: INTERFACE, flags: RESTRICTED, base: "IUnknown",
        funcs: &[
            F(0x6001_0000, "GetTypeInfoCount", METHOD, HR, &[("pctinfo", P(&UINT), OUT)]),
            F(0x6001_0001, "GetTypeInfo", METHOD, HR, &[("itinfo", UINT, IN), ("lcid", UI4, IN), ("pptinfo", P(&PVOID), OUT)]),
            F(0x6001_0002, "GetIDsOfNames", METHOD, HR, &[
                ("riid", PGUID, IN), ("rgszNames", P(&P(&UI2)), IN), ("cNames", UINT, IN), ("lcid", UI4, IN),
                ("rgdispid", P(&I4), OUT),
            ]),
            F(0x6001_0003, "Invoke", METHOD, HR, &[
                ("dispidMember", I4, IN), ("riid", PGUID, IN), ("lcid", UI4, IN), ("wFlags", UI2, IN),
                ("pdispparams", P(&N("DISPPARAMS")), IN), ("pvarResult", P(&VARIANT), OUT),
                ("pexcepinfo", P(&N("EXCEPINFO")), OUT), ("puArgErr", P(&UINT), OUT),
            ]),
        ],
        ..NONE
    },
    Ty {
        name: "IEnumVARIANT", guid: "00020404-0000-0000-C000-000000000046", kind: INTERFACE, flags: HIDDEN, base: "IUnknown",
        funcs: &[
            F(0x6001_0000, "Next", METHOD, HR, &[("celt", UI4, IN), ("rgvar", P(&VARIANT), IN), ("pceltFetched", P(&UI4), OUT)]),
            F(0x6001_0001, "Skip", METHOD, HR, &[("celt", UI4, IN)]),
            F(0x6001_0002, "Reset", METHOD, HR, &[]),
            F(0x6001_0003, "Clone", METHOD, HR, &[("ppenum", P(&P(&N("IEnumVARIANT"))), OUT)]),
        ],
        ..NONE
    },
    alias("OLE_COLOR", "66504301-BE0F-101A-8BBB-00AA00300CAB", UI4, 4),
    alias("OLE_XPOS_PIXELS", "66504302-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    alias("OLE_YPOS_PIXELS", "66504303-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    alias("OLE_XSIZE_PIXELS", "66504304-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    alias("OLE_YSIZE_PIXELS", "66504305-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    alias("OLE_XPOS_CONTAINER", "66504306-BE0F-101A-8BBB-00AA00300CAB", R4, 4),
    alias("OLE_YPOS_CONTAINER", "66504307-BE0F-101A-8BBB-00AA00300CAB", R4, 4),
    alias("OLE_XSIZE_CONTAINER", "66504308-BE0F-101A-8BBB-00AA00300CAB", R4, 4),
    alias("OLE_YSIZE_CONTAINER", "66504309-BE0F-101A-8BBB-00AA00300CAB", R4, 4),
    alias("OLE_XPOS_HIMETRIC", "6650430A-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    alias("OLE_YPOS_HIMETRIC", "6650430B-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    alias("OLE_XSIZE_HIMETRIC", "6650430C-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    alias("OLE_YSIZE_HIMETRIC", "6650430D-BE0F-101A-8BBB-00AA00300CAB", I4, 4),
    Ty {
        name: "OLE_TRISTATE", guid: "6650430E-BE0F-101A-8BBB-00AA00300CAB", size: 4,
        vars: &[("Unchecked", INT, 0), ("Checked", INT, 1), ("Gray", INT, 2)], ..NONE
    },
    alias("OLE_OPTEXCLUSIVE", "6650430F-BE0F-101A-8BBB-00AA00300CAB", BOOL, 2),
    alias("OLE_CANCELBOOL", "66504310-BE0F-101A-8BBB-00AA00300CAB", BOOL, 2),
    alias("OLE_ENABLEDEFAULTBOOL", "66504311-BE0F-101A-8BBB-00AA00300CAB", BOOL, 2),
    alias("OLE_HANDLE", "66504313-BE0F-101A-8BBB-00AA00300CAB", INT, 4),
    Ty {
        name: "Font", guid: "BEF6E003-A874-101A-8BBA-00AA00300CAB", kind: DISPATCH, flags: 0x1000, base: "IDispatch",
        vars: &[
            ("Name", BSTR, 0), ("Size", CY, 2), ("Bold", BOOL, 3), ("Italic", BOOL, 4), ("Underline", BOOL, 5),
            ("Strikethrough", BOOL, 6), ("Weight", I2, 7), ("Charset", I2, 8),
        ],
        ..NONE
    },
    alias("IFontDisp", "", N("Font"), 4),
    Ty {
        name: "IFont", guid: "BEF6E002-A874-101A-8BBA-00AA00300CAB", kind: INTERFACE, flags: HIDDEN, base: "IUnknown",
        funcs: &[
            F(0x6001_0000, "Name", GET, HR, &[("pname", P(&BSTR), RET)]),
            F(0x6001_0000, "Name", PUT, HR, &[("pname", BSTR, IN)]),
            F(0x6001_0002, "Size", GET, HR, &[("psize", P(&CY), RET)]),
            F(0x6001_0002, "Size", PUT, HR, &[("psize", CY, IN)]),
            F(0x6001_0004, "Bold", GET, HR, &[("pbold", P(&BOOL), RET)]),
            F(0x6001_0004, "Bold", PUT, HR, &[("pbold", BOOL, IN)]),
            F(0x6001_0006, "Italic", GET, HR, &[("pitalic", P(&BOOL), RET)]),
            F(0x6001_0006, "Italic", PUT, HR, &[("pitalic", BOOL, IN)]),
            F(0x6001_0008, "Underline", GET, HR, &[("punderline", P(&BOOL), RET)]),
            F(0x6001_0008, "Underline", PUT, HR, &[("punderline", BOOL, IN)]),
            F(0x6001_000a, "Strikethrough", GET, HR, &[("pstrikethrough", P(&BOOL), RET)]),
            F(0x6001_000a, "Strikethrough", PUT, HR, &[("pstrikethrough", BOOL, IN)]),
            F(0x6001_000c, "Weight", GET, HR, &[("pweight", P(&I2), RET)]),
            F(0x6001_000c, "Weight", PUT, HR, &[("pweight", I2, IN)]),
            F(0x6001_000e, "Charset", GET, HR, &[("pcharset", P(&I2), RET)]),
            F(0x6001_000e, "Charset", PUT, HR, &[("pcharset", I2, IN)]),
            F(0x6001_0010, "hFont", GET, HR, &[("phfont", P(&N("OLE_HANDLE")), RET)]),
            F(0x6001_0011, "Clone", METHOD, HR, &[("ppfont", P(&P(&N("IFont"))), OUT)]),
            F(0x6001_0012, "IsEqual", METHOD, HR, &[("pfontOther", P(&N("IFont")), IN)]),
            F(0x6001_0013, "SetRatio", METHOD, HR, &[("cyLogical", I4, IN), ("cyHimetric", I4, IN)]),
            F(0x6001_0014, "QueryTextMetrics", METHOD, HR, &[("ptm", PVOID, OUT)]),
            F(0x6001_0015, "AddRefHfont", METHOD, HR, &[("hFont", N("OLE_HANDLE"), IN)]),
            F(0x6001_0016, "ReleaseHfont", METHOD, HR, &[("hFont", N("OLE_HANDLE"), IN)]),
            F(0x6001_0017, "SetHdc", METHOD, HR, &[("hdc", N("OLE_HANDLE"), IN)]),
        ],
        ..NONE
    },
    Ty { name: "StdFont", guid: "0BE35203-8F91-11CE-9DE3-00AA004BB851", kind: CLASS, flags: 2, base: "Font", ..NONE },
    Ty {
        name: "Picture", guid: "7BF80981-BF32-101A-8BBB-00AA00300CAB", kind: DISPATCH, flags: 0x1000, base: "IDispatch",
        funcs: &[F(6, "Render", METHOD, VOID, &[
            ("hdc", INT, IN), ("x", I4, IN), ("y", I4, IN), ("cx", I4, IN), ("cy", I4, IN),
            ("xSrc", N("OLE_XPOS_HIMETRIC"), IN), ("ySrc", N("OLE_YPOS_HIMETRIC"), IN),
            ("cxSrc", N("OLE_XSIZE_HIMETRIC"), IN), ("cySrc", N("OLE_YSIZE_HIMETRIC"), IN), ("prcWBounds", PVOID, IN),
        ])],
        vars: &[
            ("Handle", N("OLE_HANDLE"), 0), ("hPal", N("OLE_HANDLE"), 2), ("Type", I2, 3),
            ("Width", N("OLE_XSIZE_HIMETRIC"), 4), ("Height", N("OLE_YSIZE_HIMETRIC"), 5),
        ],
        ..NONE
    },
    alias("IPictureDisp", "", N("Picture"), 4),
    Ty {
        name: "IPicture", guid: "7BF80980-BF32-101A-8BBB-00AA00300CAB", kind: INTERFACE, flags: HIDDEN, base: "IUnknown",
        funcs: &[
            F(0x6001_0000, "Handle", GET, HR, &[("phandle", P(&N("OLE_HANDLE")), RET)]),
            F(0x6001_0001, "hPal", GET, HR, &[("phpal", P(&N("OLE_HANDLE")), RET)]),
            F(0x6001_0002, "Type", GET, HR, &[("ptype", P(&I2), RET)]),
            F(0x6001_0003, "Width", GET, HR, &[("pwidth", P(&N("OLE_XSIZE_HIMETRIC")), RET)]),
            F(0x6001_0004, "Height", GET, HR, &[("pheight", P(&N("OLE_YSIZE_HIMETRIC")), RET)]),
            F(0x6001_0005, "Render", METHOD, HR, &[
                ("hdc", INT, IN), ("x", I4, IN), ("y", I4, IN), ("cx", I4, IN), ("cy", I4, IN),
                ("xSrc", N("OLE_XPOS_HIMETRIC"), IN), ("ySrc", N("OLE_YPOS_HIMETRIC"), IN),
                ("cxSrc", N("OLE_XSIZE_HIMETRIC"), IN), ("cySrc", N("OLE_YSIZE_HIMETRIC"), IN), ("prcWBounds", PVOID, IN),
            ]),
            F(0x6001_0001, "hPal", PUT, HR, &[("phpal", N("OLE_HANDLE"), IN)]),
            F(0x6001_0007, "CurDC", GET, HR, &[("phdcOut", P(&INT), RET)]),
            F(0x6001_0008, "SelectPicture", METHOD, HR, &[
                ("hdcIn", INT, IN), ("phdcOut", P(&INT), OUT), ("phbmpOut", P(&N("OLE_HANDLE")), OUT),
            ]),
            F(0x6001_0009, "KeepOriginalFormat", GET, HR, &[("pfkeep", P(&BOOL), RET)]),
            F(0x6001_0009, "KeepOriginalFormat", PUT, HR, &[("pfkeep", BOOL, IN)]),
            F(0x6001_000b, "PictureChanged", METHOD, HR, &[]),
            F(0x6001_000c, "SaveAsFile", METHOD, HR, &[("pstm", PVOID, IN), ("fSaveMemCopy", BOOL, IN), ("pcbSize", P(&I4), OUT)]),
            F(0x6001_000d, "Attributes", GET, HR, &[("pdwAttr", P(&I4), RET)]),
            F(0x6001_000e, "SetHdc", METHOD, HR, &[("hdc", N("OLE_HANDLE"), IN)]),
        ],
        ..NONE
    },
    Ty { name: "StdPicture", guid: "0BE35204-8F91-11CE-9DE3-00AA004BB851", kind: CLASS, flags: 2, base: "Picture", ..NONE },
];

fn put(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn halves(low: u32, high: u32) -> u32 {
    low | high << 16
}
fn number(name: &str) -> u32 {
    TYPES.iter().position(|t| t.name == name).unwrap_or_else(|| panic!("no type {name}")) as u32
}

#[derive(Default)]
struct Parts {
    guids: Vec<u8>,
    names: Vec<u8>,
    known: Vec<(&'static str, u32)>,
    strings: Vec<u8>,
    descs: Vec<u8>,
    arrays: Vec<u8>,
    refs: Vec<u8>,
}
impl Parts {
    fn guid(&mut self, text: &str, owner: u32) -> u32 {
        if text.is_empty() {
            return u32::MAX;
        }
        let at = self.guids.len() as u32;
        let hex: String = text.chars().filter(|c| *c != '-').collect();
        let b: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        // The first three fields are little-endian numbers.
        for i in [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15] {
            self.guids.push(b[i]);
        }
        put(&mut self.guids, owner);
        put(&mut self.guids, u32::MAX);
        at
    }
    fn name(&mut self, text: &'static str) -> u32 {
        if let Some((_, at)) = self.known.iter().find(|(known, _)| *known == text) {
            return *at;
        }
        let at = self.names.len() as u32;
        put(&mut self.names, u32::MAX);
        put(&mut self.names, u32::MAX);
        put(&mut self.names, text.len() as u32);
        self.names.extend_from_slice(text.as_bytes());
        while self.names.len() % 4 != 0 {
            self.names.push(b'W');
        }
        self.known.push((text, at));
        at
    }
    fn desc(&mut self, t: T) -> u32 {
        let (vt, value) = match t {
            V(vt) => return 0x8000_0000 | halves(vt.into(), vt.into()),
            P(to) => (26, self.desc(*to)),
            N(name) => (29, number(name) * 100),
            A(element, count) => {
                let element = self.desc(*element);
                let at = self.arrays.len() as u32;
                for value in [element, 1, count, 0] {
                    put(&mut self.arrays, value);
                }
                (28, at)
            }
        };
        let mut entry = Vec::new();
        put(&mut entry, halves(vt, 0x7fff));
        put(&mut entry, value);
        let known = self.descs.chunks_exact(8).position(|d| d == entry);
        known.map_or(self.descs.len(), |i| {
            entry.clear();
            i * 8
        }) as u32
            + {
                self.descs.extend_from_slice(&entry);
                0
            }
    }
}

/// Slots of the virtual table in front of the methods of a type.
fn slots(name: &str) -> u32 {
    match name {
        "" => 0,
        _ => {
            let t = &TYPES[number(name) as usize];
            slots(t.base) + t.funcs.len() as u32
        }
    }
}

pub fn library() -> Vec<u8> {
    let mut p = Parts::default();
    let id = p.guid("00020430-0000-0000-C000-000000000046", u32::MAX - 1);
    let title = p.name("stdole");
    let help = "OLE Automation";
    p.strings.extend_from_slice(&(help.len() as u16).to_le_bytes());
    p.strings.extend_from_slice(help.as_bytes());
    while p.strings.len() % 4 != 0 {
        p.strings.push(b'W');
    }
    let (mut types, mut members, mut fixes) = (Vec::new(), Vec::new(), Vec::new());
    for (index, t) in TYPES.iter().enumerate() {
        let (mut records, mut ids, mut names, mut offsets) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (i, F(id, name, invoke, result, params)) in t.funcs.iter().enumerate() {
            offsets.push(records.len() as u32);
            ids.push(*id);
            names.push(p.name(name));
            let virtual_call = t.kind == INTERFACE;
            put(&mut records, halves(24 + 12 * params.len() as u32, i as u32));
            put(&mut records, p.desc(*result));
            put(&mut records, u32::from(t.flags & RESTRICTED != 0));
            put(&mut records, if virtual_call { (slots(t.base) + i as u32) * 4 } else { 0 });
            put(&mut records, if virtual_call { 1 } else { 4 } | invoke << 3 | 4 << 8);
            put(&mut records, params.len() as u32);
            for (name, ty, flags) in *params {
                put(&mut records, p.desc(*ty));
                put(&mut records, p.name(name));
                put(&mut records, *flags);
            }
        }
        for (i, (name, ty, value)) in t.vars.iter().enumerate() {
            offsets.push(records.len() as u32);
            // Properties are found by DISPID, fields and constants in order.
            ids.push(if t.kind == DISPATCH { *value } else { 0x4000_0000 + i as u32 });
            names.push(p.name(name));
            let (kind, value) = match t.kind {
                0 => (2, 0x8000_0000 | 3 << 26 | value),
                DISPATCH => (3, 0),
                _ => (0, *value),
            };
            for field in [halves(20, i as u32), p.desc(*ty), 0, kind, value] {
                put(&mut records, field);
            }
        }
        fixes.push((types.len() + 4, members.len() as u32, offsets.is_empty()));
        if !offsets.is_empty() {
            put(&mut members, records.len() as u32);
            members.extend_from_slice(&records);
            for value in ids.into_iter().chain(names).chain(offsets) {
                put(&mut members, value);
            }
        }
        let (link, bases) = match t.kind {
            ALIAS => (p.desc(t.alias), 0),
            CLASS => {
                let at = p.refs.len() as u32;
                for value in [number(t.base) * 100, 1, u32::MAX, u32::MAX] {
                    put(&mut p.refs, value);
                }
                (at, 1)
            }
            _ if t.base.is_empty() => (u32::MAX, 0),
            _ => (number(t.base) * 100, 1),
        };
        let table = match t.kind {
            INTERFACE => slots(t.name) * 4,
            DISPATCH => 7 * 4,
            _ => 0,
        };
        let size = if matches!(t.kind, INTERFACE | DISPATCH | CLASS) { 4 } else { t.size };
        let align = if size == 2 { 2 } else { 4 };
        let guid = p.guid(t.guid, index as u32 * 100);
        let mut row = vec![u32::MAX; 25];
        row[0] = t.kind | align << 11;
        row[1..6].fill(0);
        row[6] = halves(t.funcs.len() as u32, t.vars.len() as u32);
        row[7..11].fill(0);
        row[11] = guid;
        row[12] = t.flags;
        row[13] = p.name(t.name);
        row[14] = 0;
        (row[16], row[17]) = (0, 0);
        row[19] = halves(bases, table);
        row[20] = size;
        row[21] = link;
        row[22] = u32::MAX;
        row[23] = 0;
        for value in row {
            put(&mut types, value);
        }
    }
    let count = TYPES.len() as u32;
    let start = 84 + 4 * count + 15 * 16;
    let parts = [&types, &Vec::new(), &Vec::new(), &p.refs, &Vec::new(), &p.guids, &Vec::new(), &p.names, &p.strings,
                 &p.descs, &p.arrays].map(Vec::clone);
    let total: usize = parts.iter().map(Vec::len).sum();
    let mut out = Vec::new();
    // Win32, dual LCIDs, version 2.0, restricted to nothing.
    for value in [
        0x5446_534d, 0x1_0002, id, 0x409, 0, 0x41, 2, 0, count, 0, 0, 0, p.known.len() as u32,
        p.known.iter().map(|(n, _)| n.len() as u32).sum(), title, u32::MAX, u32::MAX, 0x20, 0x80, u32::MAX, 0,
    ] {
        put(&mut out, value);
    }
    (0..count).for_each(|i| put(&mut out, i * 100));
    let mut at = start;
    for i in 0..15 {
        let size = parts.get(i).map_or(0, |part| part.len() as u32);
        for value in [if size == 0 { u32::MAX } else { at }, size, u32::MAX, 15] {
            put(&mut out, value);
        }
        at += size;
    }
    parts.iter().for_each(|part| out.extend_from_slice(part));
    for (row, offset, empty) in fixes {
        let value = if empty { u32::MAX } else { start + total as u32 + offset };
        out[start as usize + row..][..4].copy_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&members);
    out
}
