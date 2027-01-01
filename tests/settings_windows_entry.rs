//! Settings distinguishes Windows menu entries from package-owned applications.
extern crate alloc;
extern crate self as anyos_std;

mod hashmap {
    pub use std::collections::HashMap;
}
#[allow(dead_code)]
#[path = "../libs/stdlib/src/json.rs"]
mod json;
#[path = "../system/compositor/settings/src/page_apps/ownership.rs"]
mod ownership;
#[path = "../libs/libwxecore/src/start_menu/version.rs"]
mod version;

#[path = "../libs/libopen/src/launcher.rs"]
mod launcher;
use launcher::{launcher_version, windows_launcher};
use ownership::owning_package;

const ID: &str = "org.wxe.Example-lnk";
const LINK: &str = "ProgramData/Microsoft/Windows/Start Menu/Programs/Example.lnk";
const BUNDLE: &str = "/Applications/Example.app";

#[test]
fn published_shortcuts_accept_mixed_case_link_extensions() {
    for extension in ["lnk", "LNK", "Lnk"] {
        let link = LINK.replace(".lnk", &format!(".{extension}"));
        let info = format!("id={ID}\nname=Example\nexec=Launch\nversion=1.0\nwxe_link={link}\n");
        assert!(windows_launcher(ID, &info));
    }
}

#[test]
fn a_prefix_or_a_link_alone_is_not_a_windows_launcher() {
    for id in ["org.wxe.", "org.wxeother.Example", "org.lxe.Example", ""] {
        let info = format!("id={id}\nexec=Launch\nwxe_link={LINK}\n");
        assert!(!windows_launcher(id, &info), "{id}");
    }
    for fields in [
        "exec=Launch",
        "exec=Launch\nwxe_link=",
        "exec=Launch\nwxe_link=Example.lnk.exe",
        "wxe_link=Example.lnk",
        "exec=Launcher\nwxe_link=Example.lnk",
        "exec=Launch\nother_wxe_link=Example.lnk",
    ] {
        let info = format!("id={ID}\n{fields}\n");
        assert!(!windows_launcher(ID, &info), "{fields}");
    }
}

#[test]
fn package_may_own_the_bundle_or_one_of_its_files() {
    for path in [BUNDLE, "/Applications/Example.app/Launch"] {
        let records = json::Value::parse(&format!(
            r#"{{"packages":{{"example":{{"files":["/Other","{path}"]}}}}}}"#
        ))
        .unwrap();
        assert_eq!(owning_package(&records, BUNDLE).as_deref(), Some("example"));
    }
}

#[test]
fn a_similar_sibling_does_not_own_the_launcher() {
    for data in [
        r#"{"packages":{}}"#,
        r#"{"packages":{"other":{"files":["/Applications/Example.app.old/Launch"]}}}"#,
    ] {
        let records = json::Value::parse(data).unwrap();
        assert_eq!(owning_package(&records, BUNDLE), None);
    }
}

#[test]
fn a_new_owner_cannot_turn_a_menu_confirmation_into_package_removal() {
    use ownership::confirmed_owner;
    assert!(confirmed_owner(true, Some("new-owner".into())).is_err());
    assert_eq!(confirmed_owner(true, None), Ok(None));
    assert_eq!(confirmed_owner(false, Some("app".into())), Ok(Some("app".into())));
    assert_eq!(confirmed_owner(false, None), Ok(None));
}

#[test]
fn legacy_windows_version_is_not_a_product_version() {
    assert_eq!(launcher_version(true, "", "1.0".into()), "");
    assert_eq!(launcher_version(true, "version_source=ProductVersion\r\n", "1.0".into()), "1.0");
    assert_eq!(launcher_version(false, "", "1.0".into()), "1.0");
    assert_eq!(launcher_version(true, "", "0.85".into()), "0.85");
}

#[test]
fn refresh_marks_an_actual_one_point_zero_for_settings() {
    let info = format!("id={}\nexec=Launch\nversion=1.0\nwxe_link={LINK}\n", version::launcher_id(LINK));
    let refreshed = version::revised(&info, LINK, "1.0").unwrap();
    assert_eq!(launcher_version(true, &info, "1.0".into()), "");
    assert_eq!(launcher_version(true, &refreshed, "1.0".into()), "1.0");
}

#[test]
fn refreshed_version_requires_the_selected_launcher() {
    use launcher::refreshed_version;
    let info = format!("id={ID}\nexec=Launch\nwxe_link={LINK}\nversion_source=ProductVersion\n");
    let new = format!("{info}version=0.85\n");
    assert_eq!(refreshed_version(ID, &new).as_deref(), Some("0.85"));
    assert_eq!(refreshed_version(ID, &format!("{info}version=\n")).as_deref(), Some(""));
    assert_eq!(refreshed_version(ID, &info), None);
    assert_eq!(refreshed_version("org.wxe.Other", &new), None);
    assert_eq!(refreshed_version(ID, &format!("{new}id={ID}\n")), None);
    assert_eq!(refreshed_version(ID, &format!("{new}version=2\n")), None);
    for extra in ["exec=Other", "wxe_link=Other.lnk", "version_source=Other", " version =2"] {
        assert_eq!(refreshed_version(ID, &format!("{new}{extra}\n")), None);
    }
    assert_eq!(refreshed_version(ID, &new.replace("exec=Launch", "exec=Other")), None);
    assert_eq!(refreshed_version(ID, &new.replace("ProductVersion", "Other")), None);
}
