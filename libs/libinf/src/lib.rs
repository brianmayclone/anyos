// SPDX-License-Identifier: MIT
//! Setup information files (INF) of Windows drivers: which devices a package
//! is for, which files belong to it and which settings the driver expects.
//! The kernel and Device Manager use the same code and so agree on a match.
#![no_std]
extern crate alloc;
pub mod signature;
use alloc::{format, string::String, vec::Vec};

/// Windows version whose drivers are preferred: major, minor, build. It is
/// the one that anyOS reports to them.
pub const WINDOWS: (u32, u32, u32) = (10, 0, 19041);
/// Largest file that is read. Graphics packages have files of 15 megabytes.
pub const LIMIT: usize = 32 << 20;

/// Class of graphics cards
const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

/// A device on the PCI bus or on USB
#[derive(Clone, Copy, Debug)]
pub struct Hardware {
    pub usb: bool,
    pub vendor: u16,
    pub device: u16,
    /// Vendor and device of the board
    pub subsystem: Option<[u16; 2]>,
    pub revision: u16,
}
impl Hardware {
    /// Identifiers from the most exact to the most general one
    fn ids(&self) -> Vec<String> {
        if self.usb {
            let own = format!("USB\\VID_{:04X}&PID_{:04X}", self.vendor, self.device);
            let exact = format!("{}&REV_{:04X}", own, self.revision);
            // The radio is the first function of devices with several.
            return [format!("{}&MI_00", exact), exact, format!("{}&MI_00", own), own].into();
        }
        let own = format!("PCI\\VEN_{:04X}&DEV_{:04X}", self.vendor, self.device);
        let mut all = Vec::new();
        if let Some([vendor, device]) = self.subsystem {
            let board = format!("{}&SUBSYS_{:04X}{:04X}", own, device, vendor);
            all.push(format!("{}&REV_{:02X}", board, self.revision));
            all.push(board);
        }
        all.push(format!("{}&REV_{:02X}", own, self.revision));
        all.push(own);
        all
    }
}

/// How well a package fits. Smaller is better.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Match {
    /// Made only for a later Windows than the preferred one
    pub newer: bool,
    /// Position among the identifiers of the device
    pub rank: u8,
    /// Install section
    section: String,
    /// Name of the device in the package
    pub name: String,
}
/// What an installation of a match consists of
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    pub service: String,
    /// File name of the driver
    pub image: String,
    /// All files that the package copies for this device
    pub files: Vec<String>,
    /// Settings under the key of the device. Numbers are decimal, bytes start
    /// with `hex:`.
    pub values: Vec<(String, String)>,
    /// A graphics driver. Its other half are libraries for programs.
    pub display: bool,
    /// Libraries of a graphics driver by the name of the setting that lists
    /// them, such as `UserModeDriverName`. Paths are as in the INF.
    pub user: Vec<(String, Vec<String>)>,
}
impl Setup {
    /// Files that anyOS uses. Parts for the Windows user interface have no use
    /// here, but the libraries of a graphics driver do.
    pub fn needed(&self) -> impl Iterator<Item = &String> {
        self.files.iter().filter(|name| {
            if self.display {
                return true;
            }
            let lower = name.to_ascii_lowercase();
            !lower.ends_with(".dll") && !lower.ends_with(".exe")
        })
    }
}

pub struct Inf {
    text: String,
    /// Name in lower case, and its lines as ranges of the text
    sections: Vec<(String, Vec<(usize, usize)>)>,
    strings: Vec<(String, String)>,
}

/// UTF-16 with a mark, or bytes
fn decode(bytes: &[u8]) -> String {
    let units = |f: fn([u8; 2]) -> u16| {
        let units = bytes[2..].chunks_exact(2).map(|c| f([c[0], c[1]]));
        char::decode_utf16(units).map(|c| c.unwrap_or('?')).collect()
    };
    match bytes {
        [0xff, 0xfe, ..] => units(u16::from_le_bytes),
        [0xfe, 0xff, ..] => units(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        // Without a mark the file is in some code page. Identifiers are ASCII.
        _ => bytes.iter().map(|b| *b as char).collect(),
    }
}
/// Quick test in one pass, so that most files need no parsing
pub fn mentions(bytes: &[u8], devices: &[Hardware]) -> bool {
    let step = if bytes.starts_with(&[0xff, 0xfe]) { 2 } else { 1 };
    [(b"VEN_????&DEV_????", false), (b"VID_????&PID_????", true)].iter().any(|(pattern, usb)| {
        devices.iter().any(|d| d.usb == *usb) && names(bytes, step, *pattern, *usb, devices)
    })
}
fn names(bytes: &[u8], step: usize, pattern: &[u8; 17], usb: bool, devices: &[Hardware]) -> bool {
    let Some(last) = bytes.len().checked_sub(pattern.len() * step) else { return false };
    let hex = |at: usize| {
        (0..4).try_fold(0u16, |n, i| {
            let digit = (bytes[at + i * step] as char).to_digit(16)?;
            Some(n << 4 | digit as u16)
        })
    };
    (0..=last).any(|i| {
        bytes[i] | 32 == b'v'
            && pattern
                .iter()
                .enumerate()
                .all(|(k, c)| *c == b'?' || bytes[i + k * step].eq_ignore_ascii_case(c))
            && matches!((hex(i + 4 * step), hex(i + 13 * step)), (Some(v), Some(d))
                if devices.iter().any(|h| (h.usb, h.vendor, h.device) == (usb, v, d)))
    })
}
/// The part of a line in front of a comment
fn uncommented(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => return &line[..i],
            _ => {}
        }
    }
    line
}
/// Name and value of a line. A quoted name may contain the sign.
fn pair(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let at = line.char_indices().find(|(_, c)| {
        quoted ^= *c == '"';
        *c == '=' && !quoted
    })?;
    Some((line[..at.0].trim(), line[at.0 + 1..].trim()))
}
/// Last part of a path
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or("").trim()
}
/// Major, minor and build from a section suffix such as `NTamd64.10.0...17763`.
/// `None` for other processors and for servers
fn target(suffix: &str) -> Option<(u32, u32, u32)> {
    let mut parts = suffix.split('.');
    if !parts.next()?.eq_ignore_ascii_case("ntamd64") {
        return None;
    }
    let mut number = || match parts.next().map(str::trim) {
        None | Some("") => Some(0),
        Some(n) => match n.strip_prefix("0x").or(n.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => n.parse().ok(),
        },
    };
    let (major, minor, product, _suite) = (number()?, number()?, number()?, number()?);
    let build = number()?;
    matches!(product, 0 | 1).then_some((major, minor, build))
}

impl Inf {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > LIMIT {
            return None;
        }
        let text = decode(bytes);
        let mut inf = Self { text: String::new(), sections: Vec::new(), strings: Vec::new() };
        let base = text.as_ptr() as usize;
        let mut current: Option<usize> = None;
        for line in text.split(['\n', '\r']) {
            let line = uncommented(line).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let name = name.trim().trim_matches('"').to_lowercase();
                // Parts of a section may stand in several places.
                current = Some(match inf.sections.iter().position(|(n, _)| *n == name) {
                    Some(i) => i,
                    None => {
                        inf.sections.push((name, Vec::new()));
                        inf.sections.len() - 1
                    }
                });
            } else if let Some(i) = current {
                let start = line.as_ptr() as usize - base;
                inf.sections[i].1.push((start, start + line.len()));
            }
        }
        inf.text = text;
        let strings = inf.lines("strings").filter_map(pair);
        inf.strings = strings
            .map(|(k, v)| (k.trim_matches('"').to_lowercase(), unquote(v)))
            .collect();
        // Every INF names the system it is for.
        let signature = inf.value("version", "signature")?;
        matches!(signature.to_lowercase().as_str(), "$windows nt$" | "$chicago$").then_some(inf)
    }
    fn lines<'a>(&'a self, section: &str) -> impl Iterator<Item = &'a str> + 'a {
        let name = section.to_lowercase();
        let found = self.sections.iter().find(|(n, _)| *n == name);
        found.into_iter().flat_map(|(_, l)| l).map(|(a, b)| &self.text[*a..*b])
    }
    fn has(&self, section: &str) -> bool {
        let name = section.to_lowercase();
        self.sections.iter().any(|(n, _)| *n == name)
    }
    /// Replace `%name%` by its text. Numbers name folders and stay.
    fn expand(&self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(i) = rest.find('%') {
            out.push_str(&rest[..i]);
            let Some(n) = rest[i + 1..].find('%') else {
                out.push_str(&rest[i..]);
                return out;
            };
            let name = &rest[i + 1..i + 1 + n];
            let key = name.to_lowercase();
            match self.strings.iter().find(|(k, _)| *k == key) {
                Some((_, v)) => out.push_str(v),
                None if name.is_empty() => out.push('%'),
                None => {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
            }
            rest = &rest[i + n + 2..];
        }
        out.push_str(rest);
        out
    }
    /// Fields between commas, without quotes, with names replaced
    fn fields(&self, line: &str) -> Vec<String> {
        let mut quoted = false;
        line.split(|c| {
            quoted ^= c == '"';
            c == ',' && !quoted
        })
        .map(|f| self.expand(&unquote(f)))
        .collect()
    }
    fn value(&self, section: &str, key: &str) -> Option<String> {
        let mut pairs = self.lines(section).filter_map(pair);
        pairs.find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| self.expand(&unquote(v)))
    }
    pub fn provider(&self) -> String {
        self.value("version", "provider").unwrap_or_default()
    }
    /// File name of the signature list
    pub fn catalog(&self) -> String {
        ["catalogfile.ntamd64", "catalogfile.nt", "catalogfile"]
            .iter()
            .find_map(|key| self.value("version", key))
            .unwrap_or_default()
    }
    /// The package is for a graphics card.
    pub fn display(&self) -> bool {
        match self.value("version", "classguid") {
            Some(guid) => guid.eq_ignore_ascii_case(DISPLAY),
            None => self.value("version", "class").is_some_and(|c| c.eq_ignore_ascii_case("display")),
        }
    }
    /// Date and number of the version
    pub fn version(&self) -> (String, String) {
        let text = self.value("version", "driverver").unwrap_or_default();
        let (date, number) = text.split_once(',').unwrap_or((&text, ""));
        (date.trim().into(), number.trim().into())
    }
    /// The best entry for a device
    pub fn find(&self, hw: &Hardware) -> Option<Match> {
        let ids = hw.ids();
        let mut best: Option<Match> = None;
        for (_, models) in self.lines("manufacturer").filter_map(pair) {
            let parts = self.fields(models);
            let Some((name, suffixes)) = parts.split_first() else { continue };
            let mut targets: Vec<_> = suffixes
                .iter()
                .filter_map(|s| Some((target(s)?, format!("{}.{}", name, s))))
                .filter(|(_, section)| self.has(section))
                .collect();
            // Latest first up to the preferred version, then the earliest of
            // the later ones
            targets.sort_by_key(|(t, _)| {
                let key = |v: u32| v as i64;
                let (a, b, c) = *t;
                let sign = if *t <= WINDOWS { -1 } else { 1 };
                (*t > WINDOWS, key(a) * sign, key(b) * sign, key(c) * sign)
            });
            for (t, section) in targets {
                let newer = t > WINDOWS;
                for (description, value) in self.lines(&section).filter_map(pair) {
                    let entry = self.fields(value);
                    let Some((install, wanted)) = entry.split_first() else { continue };
                    let rank = ids.iter().position(|id| {
                        wanted.iter().any(|w| w.eq_ignore_ascii_case(id))
                    });
                    let Some(rank) = rank else { continue };
                    let better = best
                        .as_ref()
                        .is_none_or(|b| (newer, rank as u8) < (b.newer, b.rank));
                    if better {
                        best = Some(Match {
                            newer,
                            rank: rank as u8,
                            section: install.clone(),
                            name: self.expand(&unquote(description)),
                        });
                    }
                }
            }
        }
        best
    }
    /// The section with its most exact suffix
    fn install_section(&self, name: &str) -> Option<String> {
        ["ntamd64", "nt"]
            .iter()
            .map(|s| format!("{}.{}", name, s))
            .chain([String::from(name)])
            .find(|s| self.has(s))
    }
    pub fn setup(&self, found: &Match) -> Option<Setup> {
        let main = self.install_section(&found.section)?;
        let mut setup = Setup { display: self.display(), ..Setup::default() };
        // Sections of this file that the main one includes come first, so that
        // its own settings win.
        let mut order = Vec::new();
        for (key, value) in self.lines(&main).filter_map(pair) {
            if key.eq_ignore_ascii_case("needs") {
                order.extend(self.fields(value).into_iter().filter(|s| self.has(s)));
            }
        }
        order.push(main.clone());
        let mut defaults = Vec::new();
        let mut direct = Vec::new();
        for section in &order {
            for (key, value) in self.lines(section).filter_map(pair) {
                if key.eq_ignore_ascii_case("addreg") {
                    for list in self.fields(value) {
                        self.registry(&list, &mut defaults, &mut direct);
                        if setup.display {
                            self.libraries(&list, &mut setup.user);
                        }
                    }
                } else if key.eq_ignore_ascii_case("copyfiles") {
                    for list in self.fields(value) {
                        self.copied(&list, &mut setup.files);
                    }
                }
            }
        }
        // Settings of the device itself. The list of filters is none of them.
        let hardware = format!("{}.hw", main);
        for (key, value) in self.lines(&hardware).filter_map(pair) {
            if key.eq_ignore_ascii_case("addreg") {
                for list in self.fields(value) {
                    self.registry(&list, &mut defaults, &mut direct);
                }
            }
        }
        for (key, value) in defaults.into_iter().chain(direct) {
            if !matches!(key.to_lowercase().as_str(), "lowerfilters" | "upperfilters") {
                store(&mut setup.values, key, value);
            }
        }
        // The service that belongs to the device, a filter, or the only one
        let filters = self.filters(&hardware);
        let services = format!("{}.services", main);
        let mut chosen: Option<(bool, String, String)> = None;
        for (key, value) in self.lines(&services).filter_map(pair) {
            if !key.eq_ignore_ascii_case("addservice") {
                continue;
            }
            let entry = self.fields(value);
            let [name, flags, section, ..] = entry.as_slice() else { continue };
            let filter = filters.iter().any(|f| f.eq_ignore_ascii_case(name));
            let own = number(flags).unwrap_or(0) & 2 != 0 || filter;
            if chosen.as_ref().is_none_or(|(c, _, _)| own && !c) {
                chosen = Some((own, name.clone(), section.clone()));
            }
        }
        let (_, service, section) = chosen?;
        setup.service = service;
        for (key, value) in self.lines(&section).filter_map(pair) {
            if key.eq_ignore_ascii_case("addreg") {
                for list in self.fields(value) {
                    self.parameters(&list, &mut setup.values);
                }
            }
        }
        setup.image = file_name(&self.value(&section, "servicebinary")?).into();
        if setup.image.is_empty() {
            return None;
        }
        if !setup.files.iter().any(|f| f.eq_ignore_ascii_case(&setup.image)) {
            setup.files.insert(0, setup.image.clone());
        }
        Some(setup)
    }
    /// Drivers below the one of the device, from the hardware section
    fn filters(&self, section: &str) -> Vec<String> {
        let mut found = Vec::new();
        for (key, value) in self.lines(section).filter_map(pair) {
            if !key.eq_ignore_ascii_case("addreg") {
                continue;
            }
            for list in self.fields(value) {
                for line in self.lines(&list) {
                    let entry = self.fields(line);
                    if entry.get(2).is_some_and(|n| n.eq_ignore_ascii_case("lowerfilters")) {
                        found.extend(entry.into_iter().skip(4));
                    }
                }
            }
        }
        found
    }
    /// Settings of the service itself
    fn parameters(&self, section: &str, values: &mut Vec<(String, String)>) {
        for line in self.lines(section) {
            let entry = self.fields(line);
            let [root, key, name, flags, value, ..] = entry.as_slice() else { continue };
            if root.eq_ignore_ascii_case("hkr") && key.eq_ignore_ascii_case("parameters") {
                let numeric = number(flags).unwrap_or(0) & 0x1_0001 == 0x1_0001;
                match number(value).filter(|_| numeric) {
                    Some(n) => store(values, name.clone(), format!("{}", n)),
                    None if !numeric => store(values, name.clone(), value.clone()),
                    None => {}
                }
            }
        }
    }
    fn copied(&self, list: &str, files: &mut Vec<String>) {
        let mut add = |name: &str| {
            let name = file_name(name);
            if !name.is_empty() && !files.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                files.push(name.into());
            }
        };
        if let Some(name) = list.strip_prefix('@') {
            return add(name);
        }
        for line in self.lines(list) {
            // Name at the destination, and in the package if it differs
            let entry = self.fields(line);
            let source = entry.get(1).filter(|s| !s.is_empty()).or(entry.first());
            if let Some(source) = source {
                add(source);
            }
        }
    }
    /// Settings of the device that name libraries for programs
    fn libraries(&self, section: &str, found: &mut Vec<(String, Vec<String>)>) {
        for line in self.lines(section) {
            let entry = self.fields(line);
            let [root, key, name, flags, paths @ ..] = entry.as_slice() else { continue };
            let flags = number(flags).unwrap_or(0);
            if !root.eq_ignore_ascii_case("hkr") || !key.is_empty() || flags & 1 != 0 {
                continue;
            }
            // A list of texts, or one text
            let paths = if flags & 0x1_0000 != 0 { paths } else { &paths[..paths.len().min(1)] };
            let library = |p: &String| {
                let lower = p.to_ascii_lowercase();
                lower.ends_with(".dll") || lower.ends_with(".json")
            };
            if paths.is_empty() || !paths.iter().all(library) {
                continue;
            }
            let known = found.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name));
            match known {
                Some((_, list)) if flags & 8 != 0 => list.extend_from_slice(paths),
                Some((_, list)) => *list = paths.to_vec(),
                None => found.push((name.clone(), paths.to_vec())),
            }
        }
    }
    fn registry(
        &self,
        section: &str,
        defaults: &mut Vec<(String, String)>,
        direct: &mut Vec<(String, String)>,
    ) {
        for line in self.lines(section) {
            let entry = self.fields(line);
            let field = |i: usize| entry.get(i).map_or("", String::as_str);
            if !field(0).eq_ignore_ascii_case("hkr") {
                continue;
            }
            let (key, name) = (field(1), field(2));
            let flags = number(field(3)).unwrap_or(0);
            let value = match flags & 0x1_0001 {
                0x1_0001 => match number(field(4)) {
                    Some(n) => format!("{}", n),
                    None => continue,
                },
                1 => {
                    let mut text = String::from("hex:");
                    for byte in entry.iter().skip(4).filter_map(|b| u8::from_str_radix(b.trim(), 16).ok()) {
                        text.push_str(&format!("{:02x}", byte));
                    }
                    text
                }
                _ => field(4).into(),
            };
            if key.is_empty() {
                if !name.is_empty() {
                    store(direct, name.into(), value);
                }
            } else if name.eq_ignore_ascii_case("default") {
                // Ndi\Params\<name>, Default
                let lower = key.to_lowercase();
                if let Some(rest) = lower.strip_prefix("ndi\\params\\") {
                    if !rest.contains('\\') {
                        store(defaults, key[key.len() - rest.len()..].into(), value);
                    }
                }
            }
        }
    }
}
/// Devices from `install.conf`, for which the user chose the package. A line
/// is `device=VVVV:DDDD`.
pub fn chosen(text: &[u8]) -> Vec<(u16, u16)> {
    listed(text, "device=")
}
/// Devices that the package must leave alone, because the user removed the
/// driver there. The package may still serve others. A line is
/// `skip=VVVV:DDDD`.
pub fn skipped(text: &[u8]) -> Vec<(u16, u16)> {
    listed(text, "skip=")
}
fn listed(text: &[u8], key: &str) -> Vec<(u16, u16)> {
    let text = core::str::from_utf8(text).unwrap_or("");
    let hex = |s: &str| u16::from_str_radix(s.trim(), 16).ok();
    text.lines()
        .filter_map(|l| l.trim().strip_prefix(key)?.split_once(':'))
        .filter_map(|(v, d)| Some((hex(v)?, hex(d)?)))
        .collect()
}
fn store(all: &mut Vec<(String, String)>, key: String, value: String) {
    match all.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&key)) {
        Some((_, v)) => *v = value,
        None => all.push((key, value)),
    }
}
fn unquote(text: &str) -> String {
    let text = text.trim();
    match text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(inner) => inner.replace("\"\"", "\""),
        None => text.replace('"', ""),
    }
}
fn number(text: &str) -> Option<u32> {
    let text = text.trim();
    match text.strip_prefix("0x").or(text.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok().or_else(|| text.parse::<i32>().ok().map(|n| n as u32)),
    }
}

#[cfg(test)]
extern crate std;
#[cfg(test)]
mod tests;
