use super::{
    manifest,
    tests::{ID, SAMPLE},
};
use alloc::format;

const ROW: &str = r#"{"DisplayName":"Example Suite","DisplayVersion":"4.2",
    "Publisher":"Example Software","InstallerType":"exe","ProductCode":"Example-Setup64"}"#;

fn selected(rows: Option<&str>) -> Option<crate::Registration> {
    let (_, tail) = SAMPLE.split_once(r#""Installers":["#).unwrap();
    let entry = tail
        .strip_suffix("}]}}")
        .unwrap()
        .trim_end()
        .strip_suffix(']')
        .unwrap();
    let x86 = entry.replace("x64", "x86").replacen(
        '{',
        &format!(
            r#"{{"AppsAndFeaturesEntries":[{}],"#,
            ROW.replace("64", "32")
        ),
        1,
    );
    let x64 = match rows {
        Some(rows) => entry.replacen('{', &format!(r#"{{"AppsAndFeaturesEntries":[{rows}],"#), 1),
        None => entry.into(),
    };
    let input = SAMPLE.replace(entry, &format!("{x86},{x64}"));
    let product = manifest(ID, "DE", input.as_bytes()).unwrap();
    assert_eq!(product.publisher, "Example");
    let file = product.installer.unwrap();
    assert_eq!(file.arch, "x64");
    file.registration
}

#[test]
fn registration_belongs_to_the_selected_installer() {
    let registration = selected(Some(ROW)).unwrap();
    assert_eq!(registration.name, "Example Suite");
    assert_eq!(registration.version, "4.2");
    assert_eq!(registration.publisher, "Example Software");
    assert_eq!(registration.code, "Example-Setup64");
    assert!(selected(None).is_none());
    assert!(selected(Some("")).is_none());
}

#[test]
fn ambiguous_registrations_do_not_pick_the_first_complete_row() {
    for other in [
        ROW.replace("64", "Other"),
        r#"{"DisplayName":"Helper"}"#.into(),
    ] {
        for rows in [format!("{ROW},{other}"), format!("{other},{ROW}")] {
            assert!(selected(Some(&rows)).is_none());
        }
    }
}

#[test]
fn incomplete_or_invalid_registration_does_not_inherit_catalog_fields() {
    for row in [
        ROW.replace(r#""DisplayName":"Example Suite","#, ""),
        ROW.replace(r#""DisplayVersion":"4.2","#, ""),
        ROW.replace(r#""Publisher":"Example Software","#, ""),
        ROW.replace(r#","ProductCode":"Example-Setup64""#, ""),
        ROW.replace("Example Suite", "  "),
        ROW.replace(r#""4.2""#, "42"),
        ROW.replace("Example Software", r#"Example\nSoftware"#),
        ROW.replace("Example-Setup64", ".."),
        ROW.replace("Example-Setup64", " Example-Setup64"),
        ROW.replace("Setup64", "/Setup64"),
        ROW.replace("Setup64", r#"\\Setup64"#),
        ROW.replace("exe", "msi"),
    ] {
        assert_ne!(row, ROW);
        assert!(selected(Some(&row)).is_none(), "{row}");
    }
}
