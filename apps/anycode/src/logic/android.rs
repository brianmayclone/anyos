//! Apps for Android devices, built by Gradle. The SDK belongs to Google and is
//! only installed after the user has accepted its license.
use alloc::{format, string::String, vec, vec::Vec};

use super::workspace::LINUX;
use crate::util::path;

const ROOT: &str = "/opt/android";
/// The word of `lxe toolchain`.
pub const TOOLCHAIN: &str = "android";
/// Google's list of its packages, which has the license, too.
pub const LIST: &str = "https://dl.google.com/android/repository/repository2-3.xml";
pub const MAIN: &str = "app/src/main/java/app/example/MainActivity.java";
/// Folders of a new project, those above first.
pub const FOLDERS: &[&str] = &[
    "app",
    "app/src",
    "app/src/main",
    "app/src/main/java",
    "app/src/main/java/app",
    "app/src/main/java/app/example",
    "app/src/main/res",
    "app/src/main/res/layout",
    "app/src/main/res/values",
    "app/src/test",
    "app/src/test/java",
    "app/src/test/java/app",
    "app/src/test/java/app/example",
];
const IGNORED: &str = "build/\n.gradle/\nlocal.properties\n.classpath\n.project\n.settings/\n/.anycode-workspace\n";

pub fn installed() -> bool {
    ["platforms/android-34/android.jar", "build-tools/36.0.0/aapt2"].iter().all(|file| path::exists(&format!("{LINUX}{ROOT}/{file}")))
}

/// The license of the SDK in Google's list. It is shown as it is.
pub fn license(list: &str) -> Option<String> {
    let start = list.find("<license id=\"android-sdk-license\"")?;
    let rest = &list[start..];
    let text = &rest[rest.find('>')? + 1..rest.find("</license>")?];
    // "&amp;" comes last, or "&amp;lt;" would become a bracket.
    let text = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&#13;", ""), ("&amp;", "&")]
        .iter()
        .fold(String::from(text), |text, (from, to)| text.replace(from, to));
    let text = text.trim();
    // Anything short is not the license.
    (text.len() > 2000).then(|| text.into())
}

/// Text between the tags of a resource.
fn resource(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('\\', "\\\\");
    text.replace('\'', "\\'").replace('"', "\\\"")
}

/// Files of a new app with one page and a test.
pub fn files(title: &str) -> Vec<(&'static str, String)> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let name: String = title.chars().map(|c| if plain(c) { c } else { '-' }).collect();
    vec![
        ("settings.gradle", include_str!("../../templates/android/settings.gradle").replace("@NAME@", &name)),
        ("build.gradle", "plugins {\n    id 'com.android.application' version '9.5.3' apply false\n}\n".into()),
        ("app/build.gradle", include_str!("../../templates/android/app.gradle").into()),
        ("app/src/main/AndroidManifest.xml", include_str!("../../templates/android/AndroidManifest.xml").into()),
        (MAIN, include_str!("../../templates/android/MainActivity.java").into()),
        ("app/src/main/java/app/example/Counter.java", include_str!("../../templates/android/Counter.java").into()),
        ("app/src/main/res/layout/main.xml", include_str!("../../templates/android/main.xml").into()),
        ("app/src/main/res/values/strings.xml", include_str!("../../templates/android/strings.xml").replace("@TITLE@", &resource(title))),
        ("app/src/test/java/app/example/CounterTest.java", include_str!("../../templates/android/CounterTest.java").into()),
        (".gitignore", IGNORED.into()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_is_found_and_complete() {
        let body = "1.1 \"SDK\" &amp;lt; &lt;b&gt; ".repeat(200);
        let list = format!("<r><license id=\"other\">no</license><license id=\"android-sdk-license\" type=\"text\">\n{body}</license></r>");
        let text = license(&list).unwrap();
        assert!(text.starts_with("1.1 \"SDK\" &lt; <b>") && text.ends_with("<b>"));
        assert_eq!(license("<license id=\"android-sdk-license\">short</license>"), None);
        assert_eq!(license(""), None);
    }

    #[test]
    fn new_app_is_for_android() {
        let files = files("Tom's App");
        let text = |name: &str| files.iter().find(|f| f.0 == name).unwrap().1.as_str();
        assert!(text("settings.gradle").contains("'Tom-s-App'"));
        assert!(text("app/src/main/res/values/strings.xml").contains("Tom\\'s App"));
        assert!(super::super::gradle::for_android([text("app/build.gradle")].into_iter()));
        for (name, _) in &files {
            let folder = name.rsplit_once('/').map_or("", |f| f.0);
            assert!(folder.is_empty() || FOLDERS.contains(&folder), "{name}");
        }
    }
}
