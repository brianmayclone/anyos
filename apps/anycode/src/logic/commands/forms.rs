//! Forms and storyboards: new ones, the selection and its properties.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::app;
use crate::logic::{designer, project, storyboard};
use crate::util::path;
use super::open_file;

/// Makes a form that can be designed from the controls in the current file.
pub fn design_current_file() {
    let file = app().file_mgr.active_file().map(|f| f.path.clone());
    if file.as_deref().is_some_and(|f| crate::logic::design::show_window(f)) {
        return;
    }
    match file.and_then(|f| designer::try_create_designer_from_rust_ui(&f)) {
        Some(form) => open_file(&form),
        None => app().status.set_analysis_status(anyos_std::i18n::t("This file has no new form to design")),
    }
}

pub(super) fn refresh_inspector_for_file(file_path: &str) {
    let s = app();
    if s.editor_view.designer_surface(file_path).is_some() {
        return crate::logic::form_editor::enter(file_path);
    }
    if s.editor_view.window_surface(file_path).is_some() {
        return crate::logic::window_editor::enter(file_path);
    }
    s.inspector_panel.show_file(file_path);
}

pub fn select_storyboard_segue(file_path: &str, segue_id: &str) {
    let s = app();
    let Some(doc) = storyboard::load_storyboard(file_path) else {
        s.status.set_analysis_status("Could not load storyboard");
        return;
    };
    let Some(segue) = doc.segue_by_id(segue_id) else {
        s.status.set_analysis_status("Storyboard segue not found");
        return;
    };
    s.form_editor.leave();
    s.selected_storyboard_file = String::from(file_path);
    s.selected_storyboard_segue = String::from(segue_id);
    s.inspector_panel.show_storyboard_segue(&doc.name, segue);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Selected segue {}", &[&segue_id]));
}

pub fn clear_storyboard_selection(file_path: &str) {
    let s = app();
    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    s.inspector_panel.show_file(file_path);
}

/// The colour button beside a property.
pub fn open_designer_color_picker() {
    let Some((property, value)) = app().inspector_panel.chosen_property() else { return };
    libanyui_client::ColorPickerDialog::show(&value, move |color| {
        crate::logic::design::set_property(&property, &color);
        true
    });
}

pub fn apply_property_from_grid() {
    let s = app();
    if !s.selected_storyboard_file.is_empty() {
        return apply_storyboard_property_from_grid();
    }
    if let Some((property, value)) = s.inspector_panel.chosen_property() {
        crate::logic::design::set_property(&property, &value);
    }
}

pub fn apply_event_from_grid() {
    if let Some((event, handler)) = app().inspector_panel.chosen_event() {
        crate::logic::design::set_event(&event, &handler);
    }
}

pub fn delete_selected_element() {
    if !delete_selected_storyboard_segue() {
        crate::logic::design::delete_selected();
    }
}

pub fn apply_storyboard_property_from_grid() {
    let s = app();
    if s.selected_storyboard_file.is_empty() || s.selected_storyboard_segue.is_empty() {
        return;
    }
    let file_path = s.selected_storyboard_file.clone();
    let segue_id = s.selected_storyboard_segue.clone();
    let Some((property_name, value)) = s.inspector_panel.chosen_property() else { return };
    let mut doc = match storyboard::load_storyboard(&file_path) {
        Some(doc) => doc,
        None => {
            s.status.set_analysis_status("Could not load storyboard");
            return;
        }
    };
    if let Err(err) = doc.update_segue_property(&segue_id, &property_name, &value) {
        s.status.set_analysis_status(err);
        return;
    }
    if let Err(err) = storyboard::save_storyboard(&file_path, &doc) {
        s.status.set_analysis_status(err);
        return;
    }
    s.editor_view.refresh_storyboards();
    if let Some(segue) = doc.segue_by_id(&segue_id) {
        s.inspector_panel.show_storyboard_segue(&doc.name, segue);
    }
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Updated segue.{}", &[&property_name]));
}

pub fn delete_selected_storyboard_segue() -> bool {
    let s = app();
    if s.selected_storyboard_file.is_empty() || s.selected_storyboard_segue.is_empty() {
        return false;
    }
    let file_path = s.selected_storyboard_file.clone();
    let segue_id = s.selected_storyboard_segue.clone();
    let mut doc = match storyboard::load_storyboard(&file_path) {
        Some(doc) => doc,
        None => {
            s.status.set_analysis_status("Could not load storyboard");
            return true;
        }
    };
    let Some(segue) = doc.remove_segue(&segue_id) else {
        s.status.set_analysis_status("Storyboard segue not found");
        s.selected_storyboard_file.clear();
        s.selected_storyboard_segue.clear();
        s.editor_view.refresh_storyboards();
        s.inspector_panel.show_file(&file_path);
        return true;
    };
    if let Err(err) = storyboard::save_storyboard(&file_path, &doc) {
        s.status.set_analysis_status(err);
        return true;
    }

    if let Some((designer_path, form)) = clear_storyboard_source_event_hook(&doc, &segue) {
        if let Some(surface) = s.editor_view.designer_surface(&designer_path) {
            surface.show(form, &[]);
        }
    }

    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    s.editor_view.refresh_storyboards();
    s.inspector_panel.show_file(&file_path);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Deleted segue {}", &[&segue_id]));
    true
}

fn clear_storyboard_source_event_hook(
    doc: &storyboard::StoryboardDocument,
    segue: &storyboard::StoryboardSegue,
) -> Option<(String, designer::DesignerDocument)> {
    let scene = doc
        .scenes
        .iter()
        .find(|scene| scene.form_name == segue.from_form)?;
    let mut form = designer::load_designer(&scene.designer_path)?;
    if form.control_property_value(&segue.from_control, &segue.trigger_event) != segue.handler {
        return None;
    }
    if form
        .update_control_property(&segue.from_control, &segue.trigger_event, "")
        .is_err()
    {
        return None;
    }
    if crate::logic::form_editor::save(&scene.designer_path, &mut form).is_err() {
        return None;
    }
    Some((scene.designer_path.clone(), form))
}

pub fn toggle_inspector() {
    let s = app();
    s.config.inspector_visible = !s.config.inspector_visible;
    s.fit_workspace();
    s.config.save_layout();
}

pub fn show_new_ui_form_dialog() {
    let s = app();
    let root = match s.current_project.as_ref() {
        Some(project) => project.root.clone(),
        None => {
            s.status.set_analysis_status("Open a project first");
            return;
        }
    };
    let default_name = designer::next_form_name(&root, "MainForm");
    crate::ui::input_dialog::show(
        crate::ui::input_dialog::Text {
            title: anyos_std::i18n::t("New UI Form"),
            label: anyos_std::i18n::t("Form name"),
            value: &default_name,
            accept: anyos_std::i18n::t("Create"),
        },
        |name| {
            create_ui_form_named(String::from(name));
        },
    );
}

pub fn show_new_storyboard_dialog() {
    let s = app();
    let root = match s.current_project.as_ref() {
        Some(project) => project.root.clone(),
        None => {
            s.status.set_analysis_status("Open a project first");
            return;
        }
    };
    let default_name = next_storyboard_name(&root, "Main");
    crate::ui::input_dialog::show(
        crate::ui::input_dialog::Text {
            title: anyos_std::i18n::t("New Storyboard"),
            label: anyos_std::i18n::t("Storyboard name"),
            value: &default_name,
            accept: anyos_std::i18n::t("Create"),
        },
        |name| {
            create_storyboard_named(String::from(name), false);
        },
    );
}

pub fn create_storyboard() {
    let s = app();
    let root = match s.current_project.as_ref() {
        Some(project) => project.root.clone(),
        None => {
            s.status.set_analysis_status("Open a project first");
            return;
        }
    };
    let name = next_storyboard_name(&root, "Main");
    let _ = create_storyboard_named(name, false);
}

pub fn create_storyboard_named(storyboard_name: String, set_startup: bool) -> bool {
    let s = app();
    let (root, target) = match s.current_project.as_ref() {
        Some(project) => (
            project.root.clone(),
            if project.project_type == project::ProjectType::NodeJS {
                designer::UiCodeTarget::Node
            } else {
                designer::UiCodeTarget::Rust
            },
        ),
        None => {
            s.status.set_analysis_status("Open a project first");
            return false;
        }
    };
    let storyboard_name = storyboard_name.trim();
    if !is_valid_storyboard_name(storyboard_name) {
        s.status
            .set_analysis_status("The name contains characters that a file name cannot have");
        return false;
    }
    let ui_dir = format!("{}/src/ui", root);
    let _ = anyos_std::fs::mkdir(&format!("{}/src", root));
    let _ = anyos_std::fs::mkdir(&ui_dir);
    let path = format!("{}/{}.Storyboard", ui_dir, storyboard_name);
    if crate::util::path::exists(&path) {
        s.status.set_analysis_status("Storyboard already exists");
        return false;
    }
    let doc = storyboard::StoryboardDocument {
        name: String::from(storyboard_name),
        scenes: Vec::new(),
        segues: Vec::new(),
    };
    if let Err(err) = storyboard::save_storyboard_for_target(&path, &doc, target) {
        s.status.set_analysis_status(err);
        return false;
    }
    if set_startup {
        set_startup_storyboard(path.clone());
    } else if let Some(project) = s.current_project.as_ref() {
        s.sidebar.populate_project(project, &s.task_mgr);
    }
    open_file(&path);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Created Storyboard {}", &[&storyboard_name]));
    true
}

pub fn set_startup_storyboard(storyboard_path: String) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        s.status.set_analysis_status("Open a project first");
        return;
    };
    let project_root = project.root.clone();
    let target = if project.project_type == project::ProjectType::NodeJS {
        storyboard::UiCodeTarget::Node
    } else {
        storyboard::UiCodeTarget::Rust
    };
    if storyboard_path.is_empty() {
        if let Some(solution) = s.solution.as_mut() {
            solution.startup_storyboard.clear();
            let _ = solution.save();
        }
        if let Some(project) = s.current_project.as_ref() {
            s.sidebar.populate_project(project, &s.task_mgr);
        }
        s.status.set_analysis_status("Startup Storyboard cleared");
        return;
    }

    match storyboard::ensure_startup_main_for_target(&project_root, &storyboard_path, target) {
        Ok(created_main) => {
            if s.solution.is_none() {
                s.solution = s
                    .current_project
                    .as_ref()
                    .map(crate::logic::solution::SolutionMetadata::load);
            }
            if let Some(solution) = s.solution.as_mut() {
                solution.startup_storyboard = storyboard_path;
                if let Err(err) = solution.save() {
                    s.status.set_analysis_status(err);
                    return;
                }
            }
            if let Some(project) = s.current_project.as_ref() {
                s.sidebar.populate_project(project, &s.task_mgr);
            }
            if created_main {
                s.status
                    .set_analysis_status("Startup Storyboard saved; startup source generated");
            } else {
                s.status
                    .set_analysis_status("Startup Storyboard saved; existing src/main.rs kept");
            }
        }
        Err(err) => s.status.set_analysis_status(err),
    }
}

pub fn create_ui_form_named(form_name: String) -> bool {
    let s = app();
    let (root, target) = match s.current_project.as_ref() {
        Some(project) => (
            project.root.clone(),
            if project.project_type == project::ProjectType::NodeJS {
                designer::UiCodeTarget::Node
            } else {
                designer::UiCodeTarget::Rust
            },
        ),
        None => {
            s.status.set_analysis_status("Open a project first");
            return false;
        }
    };
    if !designer::is_valid_form_name(&form_name) {
        s.status
            .set_analysis_status("Use a valid type name, for example MainForm");
        return false;
    }
    if designer::form_exists(&root, &form_name) {
        s.status
            .set_analysis_status("A UI form with this name already exists");
        return false;
    }
    match designer::create_form_files_for_target(&root, &form_name, target) {
        Ok(()) => {
            let designer_path = designer::designer_file_path(&root, &form_name);
            let synced_storyboards = storyboard::sync_storyboards_for_project(&root);
            if synced_storyboards > 0 {
                s.status.set_analysis_status(&anyos_std::i18n::tf("Created Rust UI form and added it to {} storyboard(s)", &[&synced_storyboards]));
            } else {
                s.status
                    .set_analysis_status("Created Rust UI form and designer files");
            }
            open_file(&designer_path);
            if let Some(ref project) = s.current_project {
                s.sidebar.populate_project(project, &s.task_mgr);
            }
            s.editor_view.refresh_storyboards();
            true
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            false
        }
    }
}

fn next_storyboard_name(project_root: &str, base_name: &str) -> String {
    if !storyboard_exists(project_root, base_name) {
        return String::from(base_name);
    }
    let mut index = 2u32;
    loop {
        let candidate = format!("{}{}", base_name, index);
        if !storyboard_exists(project_root, &candidate) {
            return candidate;
        }
        index = index.saturating_add(1);
    }
}

fn storyboard_exists(project_root: &str, name: &str) -> bool {
    path::exists(&format!("{}/src/ui/{}.Storyboard", project_root, name))
}

pub(super) fn is_valid_storyboard_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx == 0 && ch.is_ascii_digit() {
            return false;
        }
        if !(ch.is_ascii_alphanumeric() || ch == '_') {
            return false;
        }
    }
    true
}
