//! Public MSI command-line properties. No shell expansion, filesystem
//! interpretation or environment interpolation is performed here.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

#[derive(Clone)]
pub(super) struct LateLocation {
    pub action: String,
    pub dll: String,
    pub existing: bool,
    pub observed: Option<String>,
}

#[derive(Default)]
pub(super) struct Options {
    pub values: BTreeMap<String, String>,
    /// The directory that the product is or was installed from.
    pub source: Option<String>,
    pub search: Option<super::appsearch::Search>,
    pub registry: bool,
    /// The folders of programs that a new product cannot have for itself.
    pub taken: Taken,
    pub immediate: bool,
    /// The live session passed LaunchConditions before the first DLL.
    pub launch_checked: bool,
    /// Type 19 conditions already false at their position in the live session.
    pub checked_stops: Vec<String>,
    /// Live negative answers for deferred actions guarded by their own name.
    /// These are neither property assignments nor receipt replay inputs.
    pub inactive_pairs: Vec<String>,
    pub cost_action: Option<String>,
    /// The live session made all decisions, see `session`.
    pub session: bool,
    /// Values from it that a removal cannot work out again.
    pub kept: BTreeMap<String, String>,
    /// Actions that belong to the script, with their data.
    pub running: Vec<(String, String)>,
    /// A step immediately following CostFinalize in the late live session.
    /// This does not imply execution of early discovery or lifecycle hooks.
    pub late_location: Option<LateLocation>,
    /// DLL actions between CostFinalize and the start of the script that the
    /// live session has already run or passed over.
    pub script_actions: Vec<String>,
    /// What these actions have added to the script themselves.
    pub scheduled: Vec<super::deferred::Scheduled>,
    pub deferred: bool,
    pub replay: bool,
    pub empty_native_schedule: bool,
    /// Rows that these actions added to the Registry table.
    pub rows: Vec<super::registry::Row>,
    /// Products that the Upgrade table names are known, `values` has them.
    pub unrelated: bool,
}

/// A product with one folder of its own keeps its records there. All others,
/// also those that come into a folder of another program, have a place apart.
#[derive(Default)]
pub(super) enum Taken {
    #[default]
    Nothing,
    Folders(Vec<String>),
    Every,
}

impl Taken {
    pub fn holds(&self, folder: &str) -> bool {
        match self {
            Self::Nothing => false,
            Self::Folders(names) => names.iter().any(|name| name.eq_ignore_ascii_case(folder)),
            Self::Every => true,
        }
    }
}

impl Options {
    pub(super) fn record_late_cost(&mut self, late: &[super::schedule::Live], existing: bool) {
        self.late_location = late.windows(3).find_map(|steps| {
            (steps[0].name == "CostFinalize" && steps.iter().all(|s| s.condition.is_none())
                && self.script_actions.iter().any(|name| name == steps[2].name))
                .then(|| LateLocation {
                    action: String::from(steps[1].name),
                    dll: String::from(steps[2].name),
                    existing,
                    observed: None,
                })
        });
    }

    pub(super) fn session_input(&self) -> Vec<u8> {
        let mut initial = Vec::new();
        for (name, value) in &self.values {
            for field in [name, value] {
                for unit in field.encode_utf16().chain(core::iter::once(0)) {
                    initial.extend_from_slice(&unit.to_le_bytes());
                }
            }
        }
        initial
    }

    pub fn parse(line: &str) -> Result<Self, u32> {
        Self::parse_detailed(line).map_err(|_| 1639)
    }

    pub(super) fn parse_detailed(line: &str) -> Result<Self, &'static str> {
        let mut result = Self::default();
        if line.len() > 32768 || line.chars().any(|c| c.is_control() && c != '\t') {
            return Err("control-or-length");
        }
        let mut chars = line.chars().peekable();
        while chars.peek().is_some() {
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            if chars.peek().is_none() {
                break;
            }
            let mut key = String::new();
            while let Some(&c) = chars.peek() {
                if c == '=' || c == ' ' || c == '\t' {
                    break;
                }
                if key.len() == 128
                    || !(c.is_ascii_alphabetic()
                        || c == '_'
                        || (!key.is_empty() && (c.is_ascii_digit() || c == '.')))
                {
                    return Err("invalid-key");
                }
                // Windows Installer reads all names on the line as uppercase:
                // MyProperty sets MYPROPERTY. The value keeps its case.
                key.push(c.to_ascii_uppercase());
                chars.next();
            }
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            if key.is_empty() || chars.next() != Some('=') {
                return Err("assignment");
            }
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            let mut value = String::new();
            let mut quoted = false;
            while let Some(c) = chars.next() {
                match c {
                    ' ' | '\t' if !quoted => break,
                    '"' if quoted && chars.peek() == Some(&'"') => {
                        chars.next();
                        value.push('"');
                    }
                    '"' => quoted = !quoted,
                    _ => value.push(c),
                }
            }
            if quoted || result.values.len() >= 512 {
                return Err(if quoted { "quote" } else { "count" });
            }
            result.values.insert(key, value);
        }
        Ok(result)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(|s| s.as_str())
    }

    /// Keep execution narrower than inspection. The current file engine
    /// cannot repair an existing installation.
    pub fn validate_install(&self, remove: bool) -> Result<(), u32> {
        match self.invalid_key(remove) {
            Some("REINSTALL") => Err(50),
            Some(_) => Err(1639),
            None => Ok(()),
        }
    }

    pub(super) fn invalid_key(&self, remove: bool) -> Option<&str> {
        self.rejections(remove).next()
    }

    pub(super) fn rejections(&self, remove: bool) -> impl Iterator<Item = &str> {
        self.values.iter().filter_map(move |(key, value)| {
            let valid = match key.as_str() {
                // InstallShield passes the bootstrapper directory as a public
                // property, including just the drive for a root-level setup.
                // Keep it as guest metadata, never a native extraction target.
                "SETUPEXEDIR" if !remove => {
                    value.is_empty()
                        || value
                            .strip_prefix("C:")
                            .or_else(|| value.strip_prefix("c:"))
                            .is_some_and(|tail| {
                                tail.is_empty()
                                    || tail == "\\"
                                    || (tail.starts_with('\\')
                                        && value.len() < 260
                                        && tail[1..]
                                            .strip_suffix('\\')
                                            .unwrap_or(&tail[1..])
                                            .split('\\')
                                            .all(|part| {
                                                !part.is_empty()
                                                    && !part.ends_with(['.', ' '])
                                                    && !part.contains([
                                                        '/', ':', '*', '?', '"', '<', '>', '|',
                                                        '\t',
                                                    ])
                                            }))
                            })
                }
                "REBOOT" => matches!(value.as_bytes().first(), Some(b'R' | b'r' | b'S' | b's')),
                "MSIFASTINSTALL" => value.parse::<u32>().is_ok_and(|v| v <= 7),
                "REINSTALLMODE" => {
                    !value.is_empty()
                        && value
                            .bytes()
                            .all(|v| b"poedcaumsv".contains(&v.to_ascii_lowercase()))
                }
                "ADVERTISE" if !remove => {
                    value.is_empty() || value.split(',').all(super::sequence::identifier)
                }
                "ADDLOCAL" if !remove => {
                    !value.is_empty() && value.split(',').all(super::sequence::identifier)
                }
                "INSTALLLEVEL" if !remove => {
                    value.parse::<u16>().is_ok_and(|n| (1..=32767).contains(&n))
                }
                "REMOVE" if remove => value.eq_ignore_ascii_case("ALL"),
                "REINSTALL" => false,
                // A selection of features contradicts a complete removal.
                "ADDLOCAL" | "INSTALLLEVEL" if remove => false,
                // The planner validates all other Directory identifiers once
                // the package is available.
                "TARGETDIR" | "INSTALLDIR" if !remove => {
                    super::folders::guest_path(value).is_some()
                }
                // Empty selects the current user, 2 lets the installer decide.
                "ALLUSERS" if !remove => matches!(value.as_str(), "" | "1" | "2"),
                "ROOTDRIVE" if !remove => value.eq_ignore_ascii_case("C:\\"),
                "TRANSFORMS" | "PATCH" | "TARGETDIR" | "INSTALLDIR" | "ROOTDRIVE" | "ALLUSERS"
                | "ADDSOURCE" | "ADVERTISE" | "ADDDEFAULT" | "COMPADDLOCAL" | "COMPADDSOURCE" => {
                    false
                }
                // A public property is package data for conditions and
                // callbacks. Installers forward their complete session, so
                // the value is free. It is never a command or host path.
                // Removal replays the stored selection and reads none of them.
                _ => true,
            };
            if !valid {
                return Some(match key.as_str() {
                    "ADDLOCAL" if value.is_empty() => "ADDLOCAL-empty",
                    "ADDLOCAL" if value.ends_with(',') => "ADDLOCAL-trailing-comma",
                    "ADDLOCAL" if value.contains(' ') => "ADDLOCAL-spaces",
                    "ADDLOCAL" if value.split(',').any(|v| v.len() > 128) => "ADDLOCAL-length",
                    _ => key.as_str(),
                });
            }
            None
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_directory_is_only_guest_metadata() {
        for dir in ["", "C:", "c:\\", "C:\\Setup Files\\Demo\\"] {
            let o = Options::parse(&alloc::format!(
                "SETUPEXEDIR=\"{dir}\" ARPSYSTEMCOMPONENT=1 ARPNOMODIFY=1 ARPNOREMOVE=1 ISSETUPDRIVEN=1"
            )).unwrap();
            assert_eq!(o.validate_install(false), Ok(()));
            assert_eq!(o.get("SETUPEXEDIR"), Some(dir));
            // Removal reads none of these properties.
            assert_eq!(o.validate_install(true), Ok(()));
        }
        for dir in [
            "C:relative",
            "C:\\..\\x",
            "C:\\a:b",
            "/tmp",
            "\\\\host\\x",
            "C:\\a//b",
        ] {
            let o = Options::parse(&alloc::format!("SETUPEXEDIR={dir}")).unwrap();
            assert_eq!(o.validate_install(false), Err(1639));
        }
    }

    #[test]
    fn other_values_leave_the_restart_manager_as_it_is() {
        let line = "REBOOT=ReallySuppress MSIDISABLERMRESTART=0 MSIRESTARTMANAGERCONTROL=0  ALLUSERS=1";
        assert_eq!(Options::parse(line).unwrap().validate_install(false), Ok(()));
    }

    #[test]
    fn names_are_read_as_uppercase() {
        let o = Options::parse(r#"SILENT=1 silent="true" NoReboot=Yes AddLocal=Main"#).unwrap();
        assert_eq!(o.get("SILENT"), Some("true"));
        assert_eq!(o.get("NOREBOOT"), Some("Yes"));
        assert_eq!((o.get("silent"), o.get("NoReboot")), (None, None));
        assert_eq!(o.validate_install(false), Ok(()));
        // The rules for known names hold in every spelling.
        let o = Options::parse("Transforms=file").unwrap();
        assert_eq!(o.invalid_key(false), Some("TRANSFORMS"));
    }

    #[test]
    fn feature_advertisement_and_validation_categories() {
        let options = Options::parse("ADDLOCAL=Main ADVERTISE=Tools,Extras").unwrap();
        assert_eq!(options.validate_install(false), Ok(()));
        assert_eq!(options.validate_install(true), Err(1639));
        let bad = Options::parse("ADVERTISE=Extra, TRANSFORMS=file CUSTOM=value").unwrap();
        assert!(bad
            .rejections(false)
            .eq(["ADVERTISE", "TRANSFORMS"]));
        assert!(bad.rejections(true).eq(["ADVERTISE", "TRANSFORMS"]));
    }

    #[test]
    fn public_assignments() {
        let o = Options::parse(r#"A="a ""quoted"" value" ADDLOCAL="Main,Extra" EMPTY="" A2=7"#)
            .unwrap();
        assert_eq!(o.get("EMPTY"), Some(""));
        assert_eq!(o.get("A"), Some("a \"quoted\" value"));
        assert_eq!(o.get("ADDLOCAL"), Some("Main,Extra"));
        assert_eq!(o.validate_install(false), Ok(()));
        let o = Options::parse(concat!(
            "PUBLIC_FLAG=1 REBOOT=ReallySuppress MSIRESTARTMANAGERCONTROL=Disable ",
            "MSIFASTINSTALL=7 ADDLOCAL=Main REINSTALLMODE=o"
        ))
        .unwrap();
        assert_eq!(o.validate_install(false), Ok(()));
        assert_eq!(o.validate_install(true), Err(1639));
        for (line, reason) in [
            (r"INSTALLDIR=C:\..\Demo", "INSTALLDIR"),
            (r"TARGETDIR=D:\Demo", "TARGETDIR"),
            ("ALLUSERS=yes", "ALLUSERS"),
            ("ROOTDRIVE=D:\\", "ROOTDRIVE"),
            ("ADDLOCAL=One,", "ADDLOCAL-trailing-comma"),
            (r#"ADDLOCAL="""#, "ADDLOCAL-empty"),
            (r#"ADDLOCAL="One, Two""#, "ADDLOCAL-spaces"),
        ] {
            let options = Options::parse(line).unwrap();
            assert_eq!(options.invalid_key(false), Some(reason));
            assert_eq!(options.validate_install(false), Err(1639));
        }
        for line in ["=a", "1FOO=x", "A-B=x", "A=\"unclosed", "B=1\nX"] {
            assert!(Options::parse(line).is_err());
        }
    }
}
