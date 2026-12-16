//! Keep the document fragment for JavaScript and history. Only the path and
//! query belong in the origin-form request target (RFC 9112, section 3.2.1).
extern crate alloc;

use alloc::string::String;

pub(crate) fn split_authority(rest: &str) -> (&str, String) {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let mut resource = String::new();
    if !path.starts_with('/') {
        resource.push('/');
    }
    resource.push_str(path);
    (authority, resource)
}

pub(crate) fn request_target(resource: &str) -> &str {
    let path = resource.split_once('#').map_or(resource, |(path, _)| path);
    if path.is_empty() {
        "/"
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragments_stay_in_the_browser() {
        let (host, path) = split_authority("example.org:8080/a/index.html?q=%23#/route");
        assert_eq!(host, "example.org:8080");
        assert_eq!(request_target(&path), "/a/index.html?q=%23");
        assert_eq!(path, "/a/index.html?q=%23#/route");
    }

    #[test]
    fn missing_path_uses_slash() {
        for (resource, expected) in [("", "/"), ("#/home", "/"), ("?a=b#c", "/?a=b")] {
            let input = alloc::format!("example.org{resource}");
            let (host, path) = split_authority(&input);
            assert_eq!(host, "example.org");
            assert_eq!(request_target(&path), expected);
        }
    }
}
