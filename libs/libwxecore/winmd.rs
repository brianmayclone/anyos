// SPDX-License-Identifier: MIT
//! Windows Runtime metadata (ECMA-335, "WindowsRuntime 1.4") for the classes
//! that WXE implements. The type descriptions are the published interfaces;
//! types that appear only in signatures stay references without a definition.
use std::{collections::BTreeMap, fs, path::Path};

/// One declaration per block:
///   `enum NAME i4|u4 A=0 B=1`
///   `delegate NAME GUID (ARGS)`
///   `interface NAME GUID CLASS` followed by its methods in vtable order
///   `class NAME default|static INTERFACE`
/// Methods: `NAME(ARGS) RESULT`, `get NAME TYPE`, `event NAME HANDLER`.
const NETWORKING: &str = "
enum Windows.Networking.HostNameSortOptions u4 None=0 OptimizeForLongConnections=2
enum Windows.Networking.Connectivity.NetworkConnectivityLevel i4 None=0 LocalAccess=1 ConstrainedInternetAccess=2 InternetAccess=3
enum Windows.Networking.Connectivity.NetworkCostType i4 Unknown=0 Unrestricted=1 Fixed=2 Variable=3
enum Windows.Networking.Connectivity.RoamingStates u4 None=0 NotRoaming=1 Roaming=2
delegate Windows.Networking.Connectivity.NetworkStatusChangedEventHandler 71ba143f-598e-49d0-84eb-8febaedcc195 (sender:object)
interface Windows.Networking.Connectivity.IConnectionCost bad7d829-3416-4b10-a202-bac0b075bdae Windows.Networking.Connectivity.ConnectionCost
 get NetworkCostType value:Windows.Networking.Connectivity.NetworkCostType
 get Roaming bool
 get OverDataLimit bool
 get ApproachingDataLimit bool
interface Windows.Networking.Connectivity.IConnectionProfile 71ba143c-598e-49d0-84eb-8febaedcc195 Windows.Networking.Connectivity.ConnectionProfile
 get ProfileName string
 GetNetworkConnectivityLevel() value:Windows.Networking.Connectivity.NetworkConnectivityLevel
 GetNetworkNames() Windows.Foundation.Collections.IVectorView<string>
 GetConnectionCost() Windows.Networking.Connectivity.ConnectionCost
 GetDataPlanStatus() Windows.Networking.Connectivity.DataPlanStatus
 get NetworkAdapter Windows.Networking.Connectivity.NetworkAdapter
 GetLocalUsage(StartTime:value:Windows.Foundation.DateTime,EndTime:value:Windows.Foundation.DateTime) Windows.Networking.Connectivity.DataUsage
 GetLocalUsage/GetLocalUsagePerRoamingStates(StartTime:value:Windows.Foundation.DateTime,EndTime:value:Windows.Foundation.DateTime,States:value:Windows.Networking.Connectivity.RoamingStates) Windows.Networking.Connectivity.DataUsage
 get NetworkSecuritySettings Windows.Networking.Connectivity.NetworkSecuritySettings
interface Windows.Networking.Connectivity.INetworkInformationStatics 5074f851-950d-4165-9c15-365619481eea Windows.Networking.Connectivity.NetworkInformation
 GetConnectionProfiles() Windows.Foundation.Collections.IVectorView<Windows.Networking.Connectivity.ConnectionProfile>
 GetInternetConnectionProfile() Windows.Networking.Connectivity.ConnectionProfile
 GetLanIdentifiers() Windows.Foundation.Collections.IVectorView<Windows.Networking.Connectivity.LanIdentifier>
 GetHostNames() Windows.Foundation.Collections.IVectorView<Windows.Networking.HostName>
 GetProxyConfigurationAsync(uri:Windows.Foundation.Uri) Windows.Foundation.IAsyncOperation<Windows.Networking.Connectivity.ProxyConfiguration>
 GetSortedEndpointPairs(destinationList:Windows.Foundation.Collections.IIterable<Windows.Networking.EndpointPair>,sortOptions:value:Windows.Networking.HostNameSortOptions) Windows.Foundation.Collections.IVectorView<Windows.Networking.EndpointPair>
 event NetworkStatusChanged Windows.Networking.Connectivity.NetworkStatusChangedEventHandler
class Windows.Networking.Connectivity.ConnectionCost default Windows.Networking.Connectivity.IConnectionCost
class Windows.Networking.Connectivity.ConnectionProfile default Windows.Networking.Connectivity.IConnectionProfile
class Windows.Networking.Connectivity.NetworkInformation static Windows.Networking.Connectivity.INetworkInformationStatics
";

pub fn generate(dir: &Path) {
    println!("cargo:rerun-if-changed=winmd.rs");
    fs::write(dir.join("Windows.Networking.winmd"), Writer::file("Windows.Networking", NETWORKING)).unwrap();
}

/// Rows are bytes already; every index is two bytes wide, which `file` checks.
#[derive(Default)]
struct Writer {
    rows: BTreeMap<u8, Vec<Vec<u8>>>,
    strings: Vec<u8>,
    blobs: Vec<u8>,
    names: BTreeMap<String, u16>,
    defined: BTreeMap<String, u16>,
    referred: BTreeMap<String, u16>,
    scopes: BTreeMap<String, u16>,
    own: String,
}

struct Method<'a> {
    name: &'a str,
    overload: Option<&'a str>,
    args: Vec<(&'a str, String)>,
    result: String,
    /// 0 plain, 2 getter, 8 add, 16 remove
    kind: u16,
}

const MODULE: u8 = 0;
const TYPE_REF: u8 = 1;
const TYPE_DEF: u8 = 2;
const FIELD: u8 = 4;
const METHOD: u8 = 6;
const PARAM: u8 = 8;
const IMPLEMENTS: u8 = 9;
const MEMBER_REF: u8 = 0x0a;
const CONSTANT: u8 = 0x0b;
const ATTRIBUTE: u8 = 0x0c;
const EVENT_MAP: u8 = 0x12;
const EVENT: u8 = 0x14;
const PROPERTY_MAP: u8 = 0x15;
const PROPERTY: u8 = 0x17;
const SEMANTICS: u8 = 0x18;
const OVERRIDE: u8 = 0x19;
const ASSEMBLY: u8 = 0x20;
const ASSEMBLY_REF: u8 = 0x23;

macro_rules! row {
    ($($part:expr),*) => {{ let mut row = Vec::new(); $(row.extend_from_slice(&$part.to_le_bytes());)* row }};
}

/// The generic arguments of `Name<A,B>`.
fn generic(name: &str) -> Option<(String, Vec<&str>)> {
    let (outer, rest) = name.split_once('<')?;
    let args: Vec<_> = rest.strip_suffix('>').expect("generic").split(',').collect();
    Some((format!("{outer}`{}", args.len()), args))
}

fn methods(lines: &[&str]) -> Vec<(Vec<Method<'static>>, &'static str, &'static str)> {
    // The description is a constant of this program, so leaking is harmless.
    lines.iter().map(|line| {
        let line: &'static str = Box::leak(line.trim().to_string().into_boxed_str());
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        if let Some(rest) = line.strip_prefix("get ") {
            let (name, kind) = rest.split_once(' ').unwrap();
            let get = Method { name: leak(format!("get_{name}")), overload: None, args: vec![], result: kind.into(), kind: 2 };
            return (vec![get], name, kind);
        }
        if let Some(rest) = line.strip_prefix("event ") {
            let (name, handler) = rest.split_once(' ').unwrap();
            let token = "value:Windows.Foundation.EventRegistrationToken".to_string();
            let add = Method { name: leak(format!("add_{name}")), overload: None, args: vec![("handler", handler.into())], result: token.clone(), kind: 8 };
            let remove = Method { name: leak(format!("remove_{name}")), overload: None, args: vec![("token", token)], result: "void".into(), kind: 16 };
            return (vec![add, remove], name, handler);
        }
        let (name, rest) = line.split_once('(').unwrap();
        let (args, result) = rest.split_once(") ").unwrap();
        let (name, overload) = name.split_once('/').map_or((name, None), |(n, o)| (n, Some(o)));
        let method = Method { name, overload, args: arguments(args), result: result.into(), kind: 0 };
        (vec![method], "", "")
    }).collect()
}

fn arguments(text: &str) -> Vec<(&str, String)> {
    text.split(',').filter(|a| !a.is_empty()).map(|a| {
        let (name, kind) = a.split_once(':').unwrap();
        (name, kind.to_string())
    }).collect()
}

impl Writer {
    fn add(&mut self, table: u8, row: Vec<u8>) -> u16 {
        let rows = self.rows.entry(table).or_default();
        rows.push(row);
        u16::try_from(rows.len()).unwrap()
    }
    fn next(&self, table: u8) -> u16 {
        self.rows.get(&table).map_or(1, |r| r.len() as u16 + 1)
    }
    fn string(&mut self, text: &str) -> u16 {
        if text.is_empty() {
            return 0;
        }
        if let Some(&at) = self.names.get(text) {
            return at;
        }
        let at = u16::try_from(self.strings.len()).unwrap();
        self.strings.extend_from_slice(text.as_bytes());
        self.strings.push(0);
        self.names.insert(text.into(), at);
        at
    }
    fn blob(&mut self, data: &[u8]) -> u16 {
        let at = u16::try_from(self.blobs.len()).unwrap();
        assert!(data.len() < 0x80);
        self.blobs.push(data.len() as u8);
        self.blobs.extend_from_slice(data);
        at
    }
    fn assembly(&mut self, name: &str) -> u16 {
        if let Some(&row) = self.scopes.get(name) {
            return row;
        }
        let library = name == "mscorlib";
        let key = if library { self.blob(&[0xb7, 0x7a, 0x5c, 0x56, 0x19, 0x34, 0xe0, 0x89]) } else { 0 };
        let label = self.string(name);
        let flags = if library { 0u32 } else { 0x200 }; // content type Windows Runtime
        let row = self.add(ASSEMBLY_REF, row!(255u16, 255u16, 255u16, 255u16, flags, key, label, 0u16, 0u16));
        self.scopes.insert(name.into(), row);
        row
    }
    /// TypeDefOrRef: the definition in this file or a reference.
    fn kind(&mut self, name: &str) -> u16 {
        if let Some(&row) = self.defined.get(name) {
            return row << 2;
        }
        self.reference(name) << 2 | 1
    }
    fn reference(&mut self, name: &str) -> u16 {
        if let Some(&row) = self.referred.get(name) {
            return row;
        }
        let (space, label) = name.rsplit_once('.').unwrap();
        let mut parts = name.splitn(3, '.');
        let scope = match parts.next() {
            Some("System") => "mscorlib".to_string(),
            first => format!("{}.{}", first.unwrap(), parts.next().unwrap()),
        };
        // ResolutionScope: 0 this module, 2 an assembly
        let scope = if scope == self.own { 1 << 2 } else { self.assembly(&scope) << 2 | 2 };
        let (label, space) = (self.string(label), self.string(space));
        let row = self.add(TYPE_REF, row!(scope, label, space));
        self.referred.insert(name.into(), row);
        row
    }
    fn signature(&mut self, name: &str, out: &mut Vec<u8>) {
        let simple = match name {
            "void" => 1,
            "bool" => 2,
            "i4" => 8,
            "u4" => 9,
            "string" => 0x0e,
            "native" => 0x18,
            "object" => 0x1c,
            _ => 0,
        };
        if simple != 0 {
            return out.push(simple);
        }
        if let Some((outer, args)) = generic(name) {
            out.extend([0x15, 0x12]);
            let token = self.kind(&outer);
            compress(token, out);
            out.push(args.len() as u8);
            for arg in args {
                self.signature(arg, out);
            }
            return;
        }
        let (tag, name) = name.strip_prefix("value:").map_or((0x12, name), |n| (0x11, n));
        out.push(tag);
        let token = self.kind(name);
        compress(token, out);
    }
    fn method(&mut self, m: &Method, flags: u16, code: u16) -> u16 {
        let mut sig = vec![if flags & 0x10 != 0 { 0 } else { 0x20 }, m.args.len() as u8];
        self.signature(&m.result, &mut sig);
        for (_, kind) in &m.args {
            self.signature(kind, &mut sig);
        }
        let (sig, name, first) = (self.blob(&sig), self.string(m.name), self.next(PARAM));
        for (i, (name, _)) in m.args.iter().enumerate() {
            let name = self.string(name);
            self.add(PARAM, row!(1u16, i as u16 + 1, name));
        }
        let special = if m.kind != 0 { 0x800 } else { 0 };
        let row = self.add(METHOD, row!(0u32, code, flags | special, name, sig, first));
        if let Some(overload) = m.overload {
            let value = text(overload);
            self.attribute(row << 5, "OverloadAttribute", &["string"], &value);
        }
        row
    }
    /// `parent` is a HasCustomAttribute index.
    fn attribute(&mut self, parent: u16, name: &str, args: &[&str], value: &[u8]) {
        let class = self.reference(&format!("Windows.Foundation.Metadata.{name}"));
        let mut sig = vec![0x20, args.len() as u8, 1];
        for arg in args {
            match *arg {
                "u2" => sig.push(7),
                "u1" => sig.push(5),
                other => self.signature(other, &mut sig),
            }
        }
        let key = format!("{name}{sig:?}");
        let member = if let Some(&row) = self.scopes.get(&key) {
            row
        } else {
            let (label, sig) = (self.string(".ctor"), self.blob(&sig));
            let row = self.add(MEMBER_REF, row!(class << 3 | 1, label, sig));
            self.scopes.insert(key, row);
            row
        };
        let value = self.blob(&[&[1, 0], value, &[0, 0]].concat());
        self.add(ATTRIBUTE, row!(parent, member << 3 | 3, value));
    }
    fn guid(&mut self, class: u16, text: &str) {
        let hex: String = text.chars().filter(|c| *c != '-').collect();
        let b: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        let value = [&[b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6]], &b[8..]].concat();
        let args = ["u4", "u2", "u2", "u1", "u1", "u1", "u1", "u1", "u1", "u1", "u1"];
        self.attribute(class << 5 | 3, "GuidAttribute", &args, &value);
    }
    /// Properties and events of one type, whose methods are already written.
    fn members(&mut self, class: u16, list: &[(Vec<Method>, &str, &str)], first: u16, fixed: bool) {
        for (table, map) in [(EVENT, EVENT_MAP), (PROPERTY, PROPERTY_MAP)] {
            let (mut row, mut mapped) = (first, false);
            for (parts, name, kind) in list {
                let start = row;
                row += parts.len() as u16;
                if parts[0].kind == 0 || (parts[0].kind == 2) != (table == PROPERTY) {
                    continue;
                }
                if !mapped {
                    mapped = true;
                    let next = self.next(table);
                    self.add(map, row!(class, next));
                }
                let label = self.string(name);
                let value = if table == EVENT {
                    self.kind(kind)
                } else {
                    let mut sig = vec![if fixed { 8 } else { 0x28 }, 0];
                    self.signature(kind, &mut sig);
                    self.blob(&sig)
                };
                let item = self.add(table, row!(0u16, label, value));
                for (i, part) in parts.iter().enumerate() {
                    let owner = item << 1 | u16::from(table == PROPERTY);
                    self.add(SEMANTICS, row!(part.kind, start + i as u16, owner));
                }
            }
        }
    }
    fn class(&mut self, flags: u32, name: &str, base: Option<&str>) -> u16 {
        let base = base.map_or(0, |b| self.kind(b));
        let (space, label) = name.rsplit_once('.').unwrap();
        let (label, space) = (self.string(label), self.string(space));
        let (field, method) = (self.next(FIELD), self.next(METHOD));
        let row = self.add(TYPE_DEF, row!(flags, label, space, base, field, method));
        assert_eq!(self.defined[name], row);
        row
    }

    fn file(own: &str, text_: &str) -> Vec<u8> {
        let mut w = Writer { strings: vec![0], blobs: vec![0], own: own.into(), ..Default::default() };
        let mut blocks: Vec<Vec<&str>> = Vec::new();
        for line in text_.lines().filter(|l| !l.is_empty()) {
            if line.starts_with(' ') { blocks.last_mut().unwrap().push(line) } else { blocks.push(vec![line]) }
        }
        // Row 1 is <Module>.
        for (i, block) in blocks.iter().enumerate() {
            w.defined.insert(block[0].split(' ').nth(1).unwrap().into(), i as u16 + 2);
        }
        let (module, file) = (w.string("<Module>"), w.string(&format!("{own}.winmd")));
        w.add(MODULE, row!(0u16, file, 1u16, 0u16, 0u16));
        w.add(TYPE_DEF, row!(0u32, module, 0u16, 0u16, 1u16, 1u16));
        let label = w.string(own);
        w.add(ASSEMBLY, row!(0x8004u32, 255u16, 255u16, 255u16, 255u16, 0x200u32, 0u16, label, 0u16));
        w.assembly("mscorlib");
        // Methods of an interface by name: their lines and the first row.
        let mut faces: BTreeMap<&str, (Vec<&str>, u16)> = BTreeMap::new();
        for block in &blocks {
            let words: Vec<_> = block[0].split(' ').collect();
            let name = words[1];
            match words[0] {
                "enum" => {
                    let class = w.class(0x4101, name, Some("System.Enum"));
                    if words[2] == "u4" {
                        let flags = w.reference("System.FlagsAttribute");
                        let (ctor, sig) = (w.string(".ctor"), w.blob(&[0x20, 0, 1]));
                        let member = w.add(MEMBER_REF, row!(flags << 3 | 1, ctor, sig));
                        let value = w.blob(&[1, 0, 0, 0]);
                        w.add(ATTRIBUTE, row!(class << 5 | 3, member << 3 | 3, value));
                    }
                    let mut sig = vec![6];
                    w.signature(words[2], &mut sig);
                    let (label, tag) = (w.string("value__"), sig[1]);
                    let sig = w.blob(&sig);
                    w.add(FIELD, row!(0x601u16, label, sig));
                    let mut own = vec![6];
                    w.signature(&format!("value:{name}"), &mut own);
                    let own = w.blob(&own);
                    for value in &words[3..] {
                        let (label, number) = value.split_once('=').unwrap();
                        let label = w.string(label);
                        let field = w.add(FIELD, row!(0x8056u16, label, own));
                        let number = w.blob(&number.parse::<u32>().unwrap().to_le_bytes());
                        w.add(CONSTANT, row!(u16::from(tag), field << 2, number));
                    }
                }
                "delegate" => {
                    let class = w.class(0x4101, name, Some("System.MulticastDelegate"));
                    let make = Method { name: ".ctor", overload: None, args: vec![("object", "object".into()), ("method", "native".into())], result: "void".into(), kind: 1 };
                    w.method(&make, 0x1081, 3);
                    let args = arguments(words[3].trim_matches(['(', ')']));
                    let invoke = Method { name: "Invoke", overload: None, args, result: "void".into(), kind: 1 };
                    w.method(&invoke, 0x1c6, 3);
                    w.guid(class, words[2]);
                }
                "interface" => {
                    let class = w.class(0x40a0, name, None);
                    let first = w.next(METHOD);
                    let list = methods(&block[1..]);
                    for m in list.iter().flat_map(|l| &l.0) {
                        w.method(m, 0x5c6, 0);
                    }
                    w.members(class, &list, first, false);
                    w.guid(class, words[2]);
                    let value = text(words[3]);
                    w.attribute(class << 5 | 3, "ExclusiveToAttribute", &["System.Type"], &value);
                    faces.insert(name, (block[1..].to_vec(), first));
                }
                "class" => {
                    let fixed = words[2] == "static";
                    let class = w.class(if fixed { 0x4181 } else { 0x4101 }, name, Some("System.Object"));
                    let (lines, slots) = faces[words[3]].clone();
                    let (first, list) = (w.next(METHOD), methods(&lines));
                    for (i, m) in list.iter().flat_map(|l| &l.0).enumerate() {
                        let row = w.method(m, if fixed { 0x96 } else { 0x1e6 }, 3);
                        if !fixed {
                            w.add(OVERRIDE, row!(class, row << 1, (slots + i as u16) << 1));
                        }
                    }
                    w.members(class, &list, first, fixed);
                    if fixed {
                        let value = [text(words[3]), 0x0a00_0000u32.to_le_bytes().to_vec()].concat();
                        w.attribute(class << 5 | 3, "StaticAttribute", &["System.Type", "u4"], &value);
                    } else {
                        let face = w.kind(words[3]);
                        let row = w.add(IMPLEMENTS, row!(class, face));
                        w.attribute(row << 5 | 5, "DefaultAttribute", &[], &[]);
                    }
                    // MarshalingType.Agile: the objects have no thread of their own.
                    w.attribute(class << 5 | 3, "MarshalingBehaviorAttribute", &["value:Windows.Foundation.Metadata.MarshalingType"], &2u32.to_le_bytes());
                }
                other => panic!("winmd: {other}"),
            }
        }
        w.image()
    }

    fn image(mut self) -> Vec<u8> {
        // Tables that the format wants sorted by their owner.
        let key = |row: &Vec<u8>, at: usize| u16::from_le_bytes([row[at], row[at + 1]]);
        for (table, at) in [(IMPLEMENTS, 0), (CONSTANT, 2), (ATTRIBUTE, 0), (SEMANTICS, 4), (OVERRIDE, 0)] {
            self.rows.get_mut(&table).unwrap().sort_by_key(|row| key(row, at));
        }
        let mut valid = 0u64;
        let mut counts = Vec::new();
        let mut data = Vec::new();
        for (&table, rows) in &self.rows {
            // The narrowest coded index has five tag bits.
            assert!(rows.len() < 1 << 11);
            valid |= 1 << table;
            counts.extend((rows.len() as u32).to_le_bytes());
            data.extend(rows.concat());
        }
        let sorted = 0x1600_3301_fa00u64;
        let mut tables = row!(0u32, 2u8, 0u8, 0u8, 1u8, valid, sorted);
        tables.extend(counts);
        tables.extend(data);
        let guid = [0x61, 0x6e, 0x79, 0x4f, 0x53, 0x57, 0x58, 0x45, 0x80, 0x01, 0x4e, 0x65, 0x74, 0x77, 0x6b, 0x01];
        let mut streams = [("#~", tables), ("#Strings", self.strings), ("#US", vec![0]), ("#GUID", guid.to_vec()), ("#Blob", self.blobs)];
        let version = b"WindowsRuntime 1.4\0\0";
        let mut root = row!(0x424a_5342u32, 1u16, 1u16, 0u32, version.len() as u32);
        root.extend(version);
        root.extend(row!(0u16, streams.len() as u16));
        let mut at = root.len() + streams.iter().map(|s| 8 + (s.0.len() + 4) / 4 * 4).sum::<usize>();
        for (name, data) in &mut streams {
            data.resize(data.len().next_multiple_of(4), 0);
            root.extend(row!(at as u32, data.len() as u32));
            root.extend(name.as_bytes());
            root.resize(root.len() + 4 - name.len() % 4, 0);
            at += data.len();
        }
        for (_, data) in streams {
            root.extend(data);
        }
        let mut section = row!(72u32, 2u16, 5u16, 0x2048u32, root.len() as u32, 1u32, 0u32);
        section.resize(72, 0);
        section.extend(root);
        let size = section.len() as u32;
        section.resize(section.len().next_multiple_of(512), 0);
        let raw = section.len() as u32;
        let mut out = vec![0; 128];
        out[..2].copy_from_slice(b"MZ");
        out[0x3c] = 128;
        out.extend(b"PE\0\0");
        out.extend(row!(0x14cu16, 1u16, 0u32, 0u32, 0u32, 224u16, 0x2102u16));
        out.extend(row!(0x10bu16, 11u16, raw, 0u32, 0u32, 0u32, 0x2000u32, 0u32));
        out.extend(row!(0x40_0000u32, 0x2000u32, 512u32, 6u16, 2u16, 0u16, 0u16, 6u16, 2u16, 0u32));
        out.extend(row!(0x2000 + size.next_multiple_of(0x2000), 512u32, 0u32, 3u16, 0x540u16));
        out.extend(row!(0x10_0000u32, 0x1000u32, 0x10_0000u32, 0x1000u32, 0u32, 16u32));
        for i in 0..16 {
            out.extend(if i == 14 { row!(0x2000u32, 72u32) } else { row!(0u32, 0u32) });
        }
        out.extend(b".text\0\0\0");
        out.extend(row!(size, 0x2000u32, raw, 512u32, 0u32, 0u32, 0u32, 0x6000_0020u32));
        out.resize(512, 0);
        out.extend(section);
        out
    }
}

/// A string inside an attribute.
fn text(value: &str) -> Vec<u8> {
    assert!(value.len() < 0x80);
    let mut out = vec![value.len() as u8];
    out.extend(value.as_bytes());
    out
}

fn compress(value: u16, out: &mut Vec<u8>) {
    assert!(value < 0x4000);
    if value < 0x80 {
        out.push(value as u8);
    } else {
        out.extend([0x80 | (value >> 8) as u8, value as u8]);
    }
}
