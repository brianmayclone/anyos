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

/// HTML GET form submission replaces the action query before its fragment.
/// Repeated names in the newly encoded entry list are intentional.
pub(crate) fn form_get_url(action: &str, encoded: &str) -> String {
    let (base, fragment) = action.split_at(action.find('#').unwrap_or(action.len()));
    let mut url = String::from(base.split_once('?').map_or(base, |(path, _)| path));
    url.push('?');
    url.push_str(encoded);
    url.push_str(fragment);
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_submission_replaces_the_query_and_keeps_the_fragment() {
        let url = form_get_url("/search?q=prior#section?top", "q=rust&lang=en&lang=de");
        assert_eq!(url, "/search?q=rust&lang=en&lang=de#section?top");
        assert_eq!(request_target(&url), "/search?q=rust&lang=en&lang=de");
        assert_eq!(form_get_url("/search#top", "q=a%23b"), "/search?q=a%23b#top");
        assert_eq!(form_get_url("/search?old", ""), "/search?");
    }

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
