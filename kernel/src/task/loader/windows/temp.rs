//! WXE temporary-directory policy. Selection of a path never changes identity
//! or access checks. The WXE installer provisions the two default directories.
extern crate alloc;
use self::alloc::{format, string::String, vec::Vec};

pub(crate) const MACHINE: &str = r"C:\Windows\Temp";

pub(crate) fn defaults(entries: &mut Vec<String>, profile: Option<&str>) {
    let path = profile.map_or(MACHINE.into(), |profile| format!(r"{profile}\AppData\Local\Temp"));
    entries.push(format!("TEMP={path}"));
    entries.push(format!("TMP={path}"));
}

/// Process-local to the execution host. Detached workers share overrides,
/// but changes must not affect the interactive installer.
#[derive(Clone)]
pub(crate) struct ExecutionTemp {
    pub tmp: Option<String>,
    pub temp: Option<String>,
}

impl Default for ExecutionTemp {
    fn default() -> Self {
        Self {
            tmp: Some(MACHINE.into()),
            temp: Some(MACHINE.into()),
        }
    }
}

impl ExecutionTemp {
    pub fn apply(&self, entries: &mut Vec<String>) {
        entries.retain(|entry| {
            !entry.split_once('=').is_some_and(|(key, _)| {
                key.eq_ignore_ascii_case("TEMP") || key.eq_ignore_ascii_case("TMP")
            })
        });
        if let Some(value) = &self.temp {
            entries.push(format!("TEMP={value}"));
        }
        if let Some(value) = &self.tmp {
            entries.push(format!("TMP={value}"));
        }
    }
}

pub(crate) fn directory(mut get: impl FnMut(&str) -> Option<String>) -> String {
    let mut path = ["TMP", "TEMP", "USERPROFILE"]
        .into_iter()
        .find_map(|name| get(name).filter(|v| !v.is_empty()))
        .unwrap_or_else(|| String::from(r"C:\Windows"));
    if path.ends_with('/') {
        path.pop();
    }
    if !path.ends_with('\\') {
        path.push('\\');
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    const USER: &str = r"C:\Users\anna\AppData\Local\Temp";
    #[test]
    fn environments_do_not_alias() {
        let mut user = Vec::new();
        defaults(&mut user, Some(r"C:\Users\anna"));
        let mut service = user.clone();
        service.push(String::from("Temp=override"));
        service.push(String::from("TMPDIR=preserved"));
        let mut scope = ExecutionTemp::default();
        scope.apply(&mut service);
        assert_eq!(
            service,
            [
                "TMPDIR=preserved",
                r"TEMP=C:\Windows\Temp",
                r"TMP=C:\Windows\Temp"
            ]
        );
        scope.tmp = None;
        scope.temp = Some(USER.into());
        scope.apply(&mut service);
        assert_eq!(
            service,
            [String::from("TMPDIR=preserved"), format!("TEMP={USER}")]
        );
        assert_eq!(user, [format!("TEMP={USER}"), format!("TMP={USER}")]);
    }

    #[test]
    fn path_priority_and_trailing_separator() {
        assert_eq!(directory(|_| None), r"C:\Windows\");
        assert_eq!(
            directory(|k| (k == "USERPROFILE").then(|| USER.into())),
            format!("{USER}\\")
        );
        assert_eq!(
            directory(|k| Some(if k == "TMP" { "" } else { "C:\\é/" }.into())),
            "C:\\é\\"
        );
        assert_eq!(directory(|k| Some(format!("C:\\{k}\\"))), "C:\\TMP\\");
    }
}
