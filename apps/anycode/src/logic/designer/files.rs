//! The files of a form: names, loading, saving, generating.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum UiCodeTarget {
    Rust,
    Node,
}

pub fn is_designer_file(file_path: &str) -> bool {
    file_path.ends_with(".Designer")
}

/// Also forms in C#; whether such a file holds one shows its content.
pub fn may_be_form(file_path: &str) -> bool {
    is_designer_file(file_path) || windows_forms::is_form_file(file_path)
}

pub fn load_designer(file_path: &str) -> Option<DesignerDocument> {
    let data = anyos_std::fs::read_to_string(file_path).ok()?;
    if windows_forms::is_form_file(file_path) {
        return windows_forms::read(&data);
    }
    Some(DesignerDocument::parse(&data))
}

pub fn save_designer(file_path: &str, doc: &DesignerDocument) -> Result<(), &'static str> {
    if doc.toolkit == Toolkit::WindowsForms {
        return Err("Could not write designer metadata");
    }
    let mut normalized = doc.clone();
    normalized.normalize_layout();
    anyos_std::fs::write_bytes(file_path, normalized.to_designer_metadata().as_bytes())
        .map_err(|_| "Could not write designer metadata")?;
    regenerate_generated_files(file_path, &normalized)
}

pub fn regenerate_generated_files(
    designer_file_path: &str,
    doc: &DesignerDocument,
) -> Result<(), &'static str> {
    regenerate_generated_files_for_target(designer_file_path, doc, infer_target(designer_file_path))
}

pub fn regenerate_generated_files_for_target(
    designer_file_path: &str,
    doc: &DesignerDocument,
    target: UiCodeTarget,
) -> Result<(), &'static str> {
    let form_dir = match designer_file_path.rfind('/') {
        Some(pos) => &designer_file_path[..pos],
        None => return Err("Invalid designer path"),
    };
    match target {
        UiCodeTarget::Rust => {
            anyos_std::fs::write_bytes(
                &format!("{}/designer.rs", form_dir),
                doc.designer_rs().as_bytes(),
            )
            .map_err(|_| "Could not update generated designer")?;
            anyos_std::fs::write_bytes(
                &format!("{}/view.rs", form_dir),
                doc.codebehind_rs().as_bytes(),
            )
            .map_err(|_| "Could not update codebehind")?;
            ensure_event_stubs(&format!("{}/events.rs", form_dir), doc)?;
            anyos_std::fs::write_bytes(&format!("{}/mod.rs", form_dir), doc.module_rs().as_bytes())
                .map_err(|_| "Could not update form module")?;
        }
        UiCodeTarget::Node => {
            anyos_std::fs::write_bytes(
                &format!("{}/designer.js", form_dir),
                doc.designer_js().as_bytes(),
            )
            .map_err(|_| "Could not update generated designer")?;
            anyos_std::fs::write_bytes(
                &format!("{}/view.js", form_dir),
                doc.codebehind_js().as_bytes(),
            )
            .map_err(|_| "Could not update codebehind")?;
            let events_path = format!("{}/events.js", form_dir);
            if !crate::util::path::exists(&events_path) {
                anyos_std::fs::write_bytes(&events_path, doc.events_js().as_bytes())
                    .map_err(|_| "Could not update event handlers")?;
            } else {
                ensure_event_stubs_js(&events_path, doc)?;
            }
            anyos_std::fs::write_bytes(
                &format!("{}/index.js", form_dir),
                doc.module_js().as_bytes(),
            )
            .map_err(|_| "Could not update form module")?;
        }
    }
    Ok(())
}

pub fn create_form_files(project_root: &str, form_name: &str) -> Result<(), &'static str> {
    create_form_files_for_target(project_root, form_name, UiCodeTarget::Rust)
}

pub fn create_form_files_for_target(
    project_root: &str,
    form_name: &str,
    target: UiCodeTarget,
) -> Result<(), &'static str> {
    if !is_valid_form_name(form_name) {
        return Err("Use a valid type name, for example MainForm");
    }
    let ui_dir = format!("{}/src/ui", project_root);
    let _ = anyos_std::fs::mkdir(&format!("{}/src", project_root));
    let _ = anyos_std::fs::mkdir(&ui_dir);

    let module_name = to_module_name(form_name);
    let form_dir = format!("{}/{}", ui_dir, module_name);
    let _ = anyos_std::fs::mkdir(&form_dir);
    if target == UiCodeTarget::Node {
        crate::logic::node_project::ensure_support_files(project_root)?;
    }
    let doc = DesignerDocument::default_form(form_name);
    let designer_path = designer_file_path(project_root, form_name);
    write_new(&designer_path, &doc.to_designer_metadata())?;
    match target {
        UiCodeTarget::Rust => {
            write_new(&format!("{}/designer.rs", form_dir), &doc.designer_rs())?;
            write_new(&format!("{}/events.rs", form_dir), &doc.events_rs())?;
            write_new(&format!("{}/view.rs", form_dir), &doc.codebehind_rs())?;
            write_new(&format!("{}/mod.rs", form_dir), &doc.module_rs())?;
        }
        UiCodeTarget::Node => {
            write_new(&format!("{}/designer.js", form_dir), &doc.designer_js())?;
            write_new(&format!("{}/events.js", form_dir), &doc.events_js())?;
            write_new(&format!("{}/view.js", form_dir), &doc.codebehind_js())?;
            write_new(&format!("{}/index.js", form_dir), &doc.module_js())?;
        }
    }
    Ok(())
}

pub fn regenerate_node_forms_for_project(project_root: &str) -> usize {
    let ui_dir = format!("{}/src/ui", project_root);
    let mut changed = 0usize;
    regenerate_node_forms_in_dir(&ui_dir, &mut changed, 0);
    changed
}

pub(super) fn regenerate_node_forms_in_dir(dir: &str, changed: &mut usize, depth: u32) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = anyos_std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let full = crate::util::path::join(dir, &entry.name);
        if entry.is_dir() {
            regenerate_node_forms_in_dir(&full, changed, depth + 1);
        } else if is_designer_file(&full) {
            if let Some(doc) = load_designer(&full) {
                if regenerate_generated_files_for_target(&full, &doc, UiCodeTarget::Node).is_ok() {
                    *changed += 1;
                }
            }
        }
    }
}

pub fn next_form_name(project_root: &str, base_name: &str) -> String {
    if !form_exists(project_root, base_name) {
        return String::from(base_name);
    }
    let mut index = 2u32;
    loop {
        let candidate = format!("{}{}", base_name, index);
        if !form_exists(project_root, &candidate) {
            return candidate;
        }
        index = index.saturating_add(1);
    }
}

pub fn is_valid_form_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    for (i, b) in trimmed.bytes().enumerate() {
        let valid = match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => true,
            b'0'..=b'9' => i > 0,
            _ => false,
        };
        if !valid {
            return false;
        }
    }
    true
}

pub fn designer_file_path(project_root: &str, form_name: &str) -> String {
    format!(
        "{}/src/ui/{}/{}.Designer",
        project_root,
        to_module_name(form_name),
        form_name
    )
}

pub fn form_exists(project_root: &str, form_name: &str) -> bool {
    crate::util::path::exists(&designer_file_path(project_root, form_name))
}

pub fn events_file_for_designer(designer_file_path: &str) -> String {
    if windows_forms::is_form_file(designer_file_path) {
        return windows_forms::code_file(designer_file_path);
    }
    let extension = match infer_target(designer_file_path) {
        UiCodeTarget::Rust => "rs",
        UiCodeTarget::Node => "js",
    };
    match designer_file_path.rfind('/') {
        Some(pos) => format!("{}/events.{extension}", &designer_file_path[..pos]),
        None => format!("events.{extension}"),
    }
}

pub(super) fn write_new(path: &str, data: &str) -> Result<(), &'static str> {
    if crate::util::path::exists(path) {
        return Err("Designer file already exists");
    }
    anyos_std::fs::write_bytes(path, data.as_bytes()).map_err(|_| "Could not write designer file")
}

pub(super) fn infer_target(designer_file_path: &str) -> UiCodeTarget {
    let mut dir = designer_file_path;
    for _ in 0..4 {
        let Some(pos) = dir.rfind('/') else {
            break;
        };
        dir = &dir[..pos];
        if crate::util::path::exists(&format!("{}/package.json", dir)) {
            return UiCodeTarget::Node;
        }
        if crate::util::path::exists(&format!("{}/Cargo.toml", dir)) {
            return UiCodeTarget::Rust;
        }
    }
    UiCodeTarget::Rust
}

pub(super) fn to_module_name(name: &str) -> String {
    let mut out = String::new();
    for (i, b) in name.bytes().enumerate() {
        let c = match b {
            b'a'..=b'z' | b'0'..=b'9' => b as char,
            b'A'..=b'Z' => {
                if i > 0 {
                    out.push('_');
                }
                (b + 32) as char
            }
            _ => '_',
        };
        if c == '_' && out.ends_with('_') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('_').into()
}
