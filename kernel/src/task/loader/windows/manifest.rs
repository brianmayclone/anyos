//! Bounded subset of Win32 side-by-side manifests: identities, dependencies,
//! files and publisher policy. Entities and DTDs are never expanded.
extern crate alloc;
use alloc::vec::Vec;

const MAX_DEPENDENCIES: usize = 16;
const MAX_FILES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Identity<'a> {
    pub name: &'a str,
    /// Missing in the dependency of a publisher policy.
    pub version: Option<[u16; 4]>,
    /// Empty for an unsigned, application-private assembly.
    pub token: &'a str,
}

pub(crate) type Range = ([u16; 4], [u16; 4], [u16; 4]);

pub(crate) fn component(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub(crate) fn version(text: &str) -> Option<[u16; 4]> {
    let mut parts = text.split('.');
    let mut out = [0; 4];
    for v in &mut out {
        *v = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn attributes(mut rest: &str) -> Option<Vec<(&str, &str)>> {
    let mut list: Vec<(&str, &str)> = Vec::new();
    while !rest.trim().is_empty() {
        let (key, value) = rest.trim_start().split_once('=')?;
        let key = key.trim_end();
        let value = value.trim_start();
        let quote = value.chars().next()?;
        if !matches!(quote, '\'' | '"') {
            return None;
        }
        let (v, tail) = value[1..].split_once(quote)?;
        if (!tail.is_empty() && !tail.starts_with(char::is_whitespace))
            || v.contains('&')
            || list.len() == 16
            || list.iter().any(|(k, _)| *k == key)
        {
            return None;
        }
        list.push((key, v));
        rest = tail;
    }
    Some(list)
}

fn get<'a>(list: &[(&str, &'a str)], key: &str) -> &'a str {
    list.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

/// The identity if it is of this type and architecture. A version that is
/// present must be complete.
fn identity<'a>(args: &'a str, kind: &str, arch: &str) -> Option<Identity<'a>> {
    let list = attributes(args)?;
    let name = get(&list, "name");
    let text = get(&list, "version");
    let token = get(&list, "publicKeyToken");
    let known = list.iter().all(|(key, _)| {
        matches!(
            *key,
            "name" | "version" | "type" | "processorArchitecture" | "publicKeyToken" | "language" | "xmlns"
        )
    });
    let cpu = get(&list, "processorArchitecture");
    if !known
        || !get(&list, "type").eq_ignore_ascii_case(kind)
        || !component(name)
        || !(cpu.is_empty() || cpu == "*" || cpu.eq_ignore_ascii_case(arch))
        || !(token.is_empty() || (token.len() == 16 && token.bytes().all(|c| c.is_ascii_hexdigit())))
    {
        return None;
    }
    let version = if text.is_empty() { None } else { Some(version(text)?) };
    Some(Identity { name, version, token })
}

/// Walk all elements as (parents, name, attributes).
fn walk<'a>(xml: &'a str, mut visit: impl FnMut(&[&str], &'a str, &'a str) -> Option<()>) -> Option<()> {
    let mut stack = [""; 16];
    let mut depth: usize = 0;
    let mut root = false;
    let mut rest = xml.trim_start_matches('\u{feff}');
    while let Some((_, tags)) = rest.split_once('<') {
        if let Some(comment) = tags.strip_prefix("!--") {
            rest = comment.split_once("-->")?.1;
            continue;
        }
        let (raw, next) = tags.split_once('>')?;
        rest = next;
        if raw.starts_with("?xml ") && !root && raw.ends_with('?') {
            continue;
        }
        if let Some(close) = raw.strip_prefix('/') {
            depth = depth.checked_sub(1)?;
            if stack[depth] != close.trim_end() {
                return None;
            }
            continue;
        }
        let raw = raw.trim_end();
        let tag = raw.trim_end_matches('/').trim_end();
        let (key, args) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        if key.is_empty() || key.starts_with(['!', '?']) || tag.contains('<') || depth >= stack.len() {
            return None;
        }
        if depth == 0 {
            if root || key != "assembly" {
                return None;
            }
            root = true;
        }
        visit(&stack[..depth], key, args)?;
        if !raw.ends_with('/') {
            stack[depth] = key;
            depth += 1;
        }
    }
    (root && depth == 0).then_some(())
}

const DEPENDENT: [&str; 3] = ["assembly", "dependency", "dependentAssembly"];

/// Versioned Win32 dependencies for this architecture. Others are skipped.
pub(crate) fn dependencies<'a>(xml: &'a str, arch: &str) -> Option<Vec<Identity<'a>>> {
    let mut found = Vec::new();
    walk(xml, |parents, key, args| {
        if parents == DEPENDENT && key == "assemblyIdentity" {
            if let Some(id) = identity(args, "win32", arch).filter(|id| id.version.is_some()) {
                if found.len() == MAX_DEPENDENCIES {
                    return None;
                }
                found.push(id);
            }
        }
        Some(())
    })?;
    Some(found)
}

/// The DLL a file element names.
fn library(args: &str) -> Option<Option<&str>> {
    let name = get(&attributes(args)?, "name");
    Some((component(name) && name.to_ascii_lowercase().ends_with(".dll")).then_some(name))
}

/// DLLs a program's own manifest names. They belong to the program's folder.
pub(crate) fn own_files(xml: &str) -> Option<Vec<&str>> {
    let mut found = Vec::new();
    walk(xml, |parents, key, args| {
        if parents == ["assembly"] && key == "file" {
            if let Some(name) = library(args)? {
                if found.len() == MAX_FILES {
                    return None;
                }
                found.push(name);
            }
        }
        Some(())
    })?;
    Some(found)
}

/// DLLs of an assembly manifest, only if it declares exactly this identity.
pub(crate) fn files<'a>(xml: &'a str, wanted: &Identity, arch: &str) -> Option<Vec<&'a str>> {
    let mut found = Vec::new();
    let mut matched = false;
    walk(xml, |parents, key, args| {
        if parents != ["assembly"] {
            return Some(());
        }
        if key == "assemblyIdentity" {
            let id = identity(args, "win32", arch)?;
            if matched
                || !id.name.eq_ignore_ascii_case(wanted.name)
                || !id.token.eq_ignore_ascii_case(wanted.token)
                || id.version != wanted.version
            {
                return None;
            }
            matched = true;
        } else if key == "file" {
            if let Some(name) = library(args)? {
                if found.len() == MAX_FILES {
                    return None;
                }
                found.push(name);
            }
        }
        Some(())
    })?;
    matched.then_some(found)
}

/// Version ranges a publisher policy redirects for one assembly.
pub(crate) fn redirects(xml: &str, wanted: &Identity, arch: &str) -> Option<Vec<Range>> {
    let mut found = Vec::new();
    let (mut policy, mut current) = (false, false);
    walk(xml, |parents, key, args| {
        if parents == ["assembly"] && key == "assemblyIdentity" {
            policy = identity(args, "win32-policy", arch)?.token.eq_ignore_ascii_case(wanted.token);
        } else if parents == DEPENDENT && key == "assemblyIdentity" {
            current = identity(args, "win32", arch).is_some_and(|id| {
                id.name.eq_ignore_ascii_case(wanted.name) && id.token.eq_ignore_ascii_case(wanted.token)
            });
        } else if parents == DEPENDENT && key == "bindingRedirect" && current {
            let list = attributes(args)?;
            let old = get(&list, "oldVersion");
            let (low, high) = old.split_once('-').unwrap_or((old, old));
            if found.len() == MAX_FILES {
                return None;
            }
            found.push((version(low)?, version(high)?, version(get(&list, "newVersion"))?));
        }
        Some(())
    })?;
    policy.then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOKEN: &str = "0123456789abcdef";

    #[test]
    fn dependencies_of_an_application() {
        let xml = "<?xml version='1.0'?><!-- a > b --><assembly manifestVersion=\"1.0\"><dependency>\
            <dependentAssembly><assemblyIdentity type=\"win32\" name=\"Shared.CRT\" version=\"8.0.50727.762\" \
            processorArchitecture=\"x86\" publicKeyToken=\"0123456789abcdef\"></assemblyIdentity></dependentAssembly>\
            </dependency><dependency><dependentAssembly><assemblyIdentity type='win32' name='Other' version='1.0.0.0' \
            processorArchitecture='amd64'/></dependentAssembly></dependency></assembly>";
        let id = Identity { name: "Shared.CRT", version: Some([8, 0, 50727, 762]), token: TOKEN };
        assert_eq!(dependencies(xml, "x86").unwrap(), [id]);
        assert_eq!(dependencies(xml, "amd64").unwrap()[0].name, "Other");
        assert!(dependencies(&xml.replace("</assembly>", ""), "x86").is_none());
        assert!(dependencies("<!DOCTYPE x><assembly/>", "x86").is_none());
    }

    #[test]
    fn files_need_the_exact_identity() {
        let xml = "\u{feff}<assembly><noInheritable></noInheritable><assemblyIdentity type=\"win32\" \
            name=\"shared.crt\" version=\"8.0.1.2\" processorArchitecture=\"x86\" publicKeyToken=\"0123456789ABCDEF\"/>\
            <file name=\"a.dll\" hash=\"00\" hashalg=\"SHA1\"><asmv2:hash xmlns:asmv2=\"u\">x=</asmv2:hash></file>\
            <file name=\"..\\b.dll\"/><file name=\"c.txt\"/></assembly>";
        let mut id = Identity { name: "Shared.CRT", version: Some([8, 0, 1, 2]), token: TOKEN };
        assert_eq!(files(xml, &id, "x86").unwrap(), ["a.dll"]);
        assert!(files(xml, &id, "amd64").is_none());
        id.version = Some([8, 0, 1, 3]);
        assert!(files(xml, &id, "x86").is_none());
        id = Identity { token: "", version: Some([8, 0, 1, 2]), ..id };
        assert!(files(xml, &id, "x86").is_none());
    }

    #[test]
    fn files_of_the_program() {
        let xml = "<assembly><assemblyIdentity type='win32' name='App' version='16.0.0.0'/>\
            <asmv3:application><file name='inner.dll'/></asmv3:application><file name=\"Stream.dll\" />\
            <file name='com.dll'><comClass clsid='{0}'/></file><file name='sub\\x.dll'/><file name='a.exe'/></assembly>";
        assert_eq!(own_files(xml).unwrap(), ["Stream.dll", "com.dll"]);
        assert!(own_files("<assembly><file name='a.dll'></assembly>").is_none());
    }

    #[test]
    fn publisher_policy() {
        let xml = "<assembly><assemblyIdentity type='win32-policy' name='policy.8.0.Shared.CRT' version='8.0.5.0' \
            processorArchitecture='x86' publicKeyToken='0123456789abcdef'/><dependency><dependentAssembly>\
            <assemblyIdentity type='win32' name='Shared.CRT' processorArchitecture='x86' publicKeyToken='0123456789abcdef'/>\
            <bindingRedirect oldVersion='8.0.1.0-8.0.4.9' newVersion='8.0.5.0'/>\
            <bindingRedirect oldVersion='8.0.0.7' newVersion='8.0.5.0'/></dependentAssembly></dependency></assembly>";
        let id = Identity { name: "Shared.CRT", version: Some([8, 0, 2, 0]), token: TOKEN };
        let new = [8, 0, 5, 0];
        assert_eq!(redirects(xml, &id, "x86").unwrap(), [([8, 0, 1, 0], [8, 0, 4, 9], new), ([8, 0, 0, 7], [8, 0, 0, 7], new)]);
        assert!(redirects(xml, &Identity { name: "Else", ..id }, "x86").unwrap().is_empty());
        assert!(redirects(&xml.replace("win32-policy", "win32"), &id, "x86").is_none());
    }
}
