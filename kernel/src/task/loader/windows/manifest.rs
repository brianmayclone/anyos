//! Bounded Win32 private assembly manifest subset.
extern crate alloc;
use alloc::vec::Vec;

fn component(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

#[derive(Default)]
struct Tag<'a> {
    name: &'a str,
    version: &'a str,
    kind: &'a str,
    arch: &'a str,
    strong: bool,
}

// Only the UTF-8 manifest subset needed for private assemblies. Reject
// entities, declarations and malformed attributes instead of expanding XML.
fn attrs(mut rest: &str) -> Option<Tag<'_>> {
    let mut tag = Tag::default();
    while !rest.trim().is_empty() {
        let (key, value) = rest.trim_start().split_once('=')?;
        let value = value.trim_start();
        let quote = value.chars().next()?;
        if !matches!(quote, '\'' | '"') {
            return None;
        }
        let (v, tail) = value[1..].split_once(quote)?;
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            return None;
        }
        match key.trim_end() {
            "name" if tag.name.is_empty() => tag.name = v,
            "version" if tag.version.is_empty() => tag.version = v,
            "type" if tag.kind.is_empty() => tag.kind = v,
            "processorArchitecture" if tag.arch.is_empty() => tag.arch = v,
            "publicKeyToken" => tag.strong = true,
            "language" | "xmlns" => (),
            _ => return None,
        }
        rest = tail;
    }
    Some(tag)
}

pub(crate) fn parse<'a>(
    xml: &'a str,
    target: Option<(&str, &str)>,
) -> Option<Vec<(&'a str, &'a str)>> {
    if xml.contains("<!") || xml.contains('&') {
        return None;
    }
    let mut stack = [""; 16];
    let mut depth: usize = 0;
    let mut matched = false;
    let mut root = false;
    let mut result = Vec::new();
    let mut rest = xml.trim_start_matches('\u{feff}');
    while let Some((_, tags)) = rest.split_once('<') {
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
        if key.is_empty() || tag.contains('<') || depth >= stack.len() {
            return None;
        }
        if depth == 0 {
            if root || key != "assembly" {
                return None;
            }
            root = true;
        }
        match (&stack[..depth], key, target) {
            (["assembly", "dependency", "dependentAssembly"], "assemblyIdentity", None)
            | (["assembly"], "assemblyIdentity", Some(_)) => {
                let t = attrs(args)?;
                let valid = t.kind == "win32"
                    && !t.strong
                    && component(t.name)
                    && matches!(t.arch, "" | "*" | "amd64")
                    && t.version.split('.').count() == 4
                    && t.version.split('.').all(|v| v.parse::<u16>().is_ok());
                if let Some((name, version)) = target {
                    if matched
                        || !valid
                        || !name.eq_ignore_ascii_case(t.name)
                        || version != t.version
                    {
                        return None;
                    }
                    matched = true;
                } else if valid {
                    if result.len() >= 16 {
                        return None;
                    }
                    result.push((t.name, t.version));
                }
            }
            (["assembly"], "file", Some(_)) if matched => {
                let name = attrs(args)?.name;
                if component(name) && name.to_ascii_lowercase().ends_with(".dll") {
                    if result.len() >= 256 {
                        return None;
                    }
                    result.push((name, ""));
                }
            }
            _ => (),
        }
        if !raw.ends_with('/') {
            stack[depth] = key;
            depth += 1;
        }
    }
    (root && depth == 0 && (target.is_none() || matched)).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    const APP: &str = r#"<assembly><dependency><dependentAssembly><assemblyIdentity
        name="demo.crt" type="win32" version="1.0.0.0" />
        </dependentAssembly></dependency></assembly>"#;
    const LOCAL: &str = r#"<assembly><assemblyIdentity name='Demo.CRT'
        type='win32' version='1.0.0.0'/><file name='stream.dll'/></assembly>"#;

    #[test]
    fn identity_and_files() {
        let deps = parse(APP, None).unwrap();
        assert_eq!(deps, [("demo.crt", "1.0.0.0")]);
        assert_eq!(parse(LOCAL, Some(deps[0])).unwrap(), [("stream.dll", "")]);
        assert!(parse(LOCAL, Some(("other", "1.0.0.0"))).is_none());
        assert!(parse(LOCAL, Some(("demo.crt", "2.0.0.0"))).is_none());
    }

    #[test]
    fn no_redirects_or_shared_assemblies() {
        for name in ["..", "../outside", "C:outside", "dir\\sub", "/absolute"] {
            assert!(parse(&APP.replace("demo.crt", name), None)
                .unwrap()
                .is_empty());
            assert!(parse(
                &LOCAL.replace("stream", name),
                Some(("demo.crt", "1.0.0.0"))
            )
            .unwrap()
            .is_empty());
        }
        for attr in ["publicKeyToken='1234'", "processorArchitecture='x86'"] {
            assert!(parse(&APP.replace("name=", &format!("{attr} name=")), None)
                .unwrap()
                .is_empty());
        }
    }

    #[test]
    fn malformed_or_oversized_input() {
        for bad in [
            "<!DOCTYPE assembly>",
            "<assembly></wrong>",
            "<assembly><file",
            "<assembly>&bad;</assembly>",
        ] {
            assert!(parse(bad, None).is_none());
        }
        assert!(parse(&"<assembly>".repeat(18), None).is_none());
        assert!(parse(
            &LOCAL.replace(
                "<file name='stream.dll'/>",
                &"<file name='a.dll'/>".repeat(257)
            ),
            Some(("demo.crt", "1.0.0.0"))
        )
        .is_none());
    }
}
