//! Projects for the web: pages alone and services in Node.js.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::json::Value;

use crate::util::path;

/// The page of a project that nothing has to be started for.
pub const FIRST: &str = "index.html";

pub fn site(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("index.html", include_str!("../../templates/web/site/index.html").replace("@TITLE@", title)),
        ("style.css", include_str!("../../templates/web/site/style.css").into()),
        ("script.js", include_str!("../../templates/web/site/script.js").into()),
    ]
}

/// The pages lie in `public`, the test in `test`.
pub fn service(title: &str) -> Vec<(&'static str, String)> {
    let name = title.to_ascii_lowercase().replace(' ', "-");
    vec![
        ("server.js", include_str!("../../templates/web/service/server.js").into()),
        ("public/index.html", include_str!("../../templates/web/service/index.html").replace("@TITLE@", title)),
        ("public/style.css", include_str!("../../templates/web/site/style.css").into()),
        ("public/page.js", include_str!("../../templates/web/service/page.js").into()),
        ("test/server.test.js", include_str!("../../templates/web/service/server.test.js").into()),
        ("package.json", include_str!("../../templates/web/service/package.json").replace("@NAME@", &name)),
        ("jsconfig.json", include_str!("../../templates/web/service/jsconfig.json").into()),
        (".gitignore", "/node_modules/\n/.anycode-workspace\n".into()),
    ]
}

/// Whether a package that the project names is not there yet.
pub fn needs_packages(root: &str) -> bool {
    anyos_std::fs::read_to_string(&path::join(root, "package.json"))
        .is_ok_and(|text| names(&text).iter().any(|name| !path::is_directory(&format!("{root}/node_modules/{name}"))))
}

fn names(manifest: &str) -> Vec<String> {
    let Ok(manifest) = Value::parse(manifest) else {
        return Vec::new();
    };
    ["dependencies", "devDependencies"]
        .iter()
        .filter_map(|section| manifest[*section].as_object())
        .flat_map(|packages| packages.iter().map(|(name, _)| name.into()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_read_from_the_manifest() {
        let files = service("My Service");
        let text = |name| &files.iter().find(|f| f.0 == name).unwrap().1;
        assert_eq!(names(text("package.json")), ["@types/node"]);
        assert!(text("package.json").contains("\"my-service\""));
        assert!(text("public/index.html").contains("<title>My Service</title>"));
        assert!(names("{").is_empty() && names("{}").is_empty());
    }
}
