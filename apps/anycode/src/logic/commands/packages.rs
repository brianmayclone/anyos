//! Libraries, packages and services that a project uses.
use alloc::format;
use alloc::string::String;

use crate::app;
use crate::logic::{build, designer, project, tasks};
use crate::util::path;
use super::{execute_task_direct, refresh_run_config_selector};

pub fn manage_crates() {
    if app().current_project.is_none() {
        app().status.set_analysis_status("Open a project first");
        return;
    }
    crate::ui::packages_dialog::show();
}

pub fn restore_node_packages() {
    spawn_node_package_task("install", tasks::TaskCategory::Custom, "Install Packages");
}

pub fn repair_node_generated_files_on_open() {
    let s = app();
    let Some(ref project) = s.current_project else {
        return;
    };
    if crate::logic::subsystem::managed(project) || project.project_type != project::ProjectType::NodeJS {
        return;
    }
    let changed = designer::regenerate_node_forms_for_project(&project.root);
    if changed > 0 {
        s.output.append_line(&format!(
            "[Node] Regenerated {} generated UI file set(s)",
            changed
        ));
    }
}

pub fn auto_restore_node_packages_on_open() {
    let s = app();
    if !s.config.node_auto_install_on_open {
        return;
    }
    if s.build_process.is_some() {
        return;
    }
    let Some(ref project) = s.current_project else {
        return;
    };
    if project.project_type != project::ProjectType::NodeJS {
        return;
    }
    if !path::exists(&format!("{}/package.json", project.root)) {
        return;
    }
    // Those of anyOS are always there, and tools are not needed to run it.
    let mut deps = crate::logic::packages::list(project);
    deps.retain(|p| p.section == 0 && !p.name.starts_with("@anyos/"));
    if deps.is_empty() {
        return;
    }
    if path::is_directory(&format!("{}/node_modules", project.root)) {
        s.output.append_line(&format!(
            "[Node] {} package dependency/dependencies declared; node_modules already present",
            deps.len()
        ));
        return;
    }

    s.status
        .set_analysis_status("Node dependencies missing. Choose Install/Restore in Node Packages.");
    s.output.append_line(
        "[Node] Dependencies missing. Choose Install/Restore in Node Packages to run npm install.",
    );
}

fn spawn_node_package_task(args: &str, category: tasks::TaskCategory, label: &str) {
    let s = app();
    let Some(ref project) = s.current_project else {
        s.status.set_analysis_status("Open a Node project first");
        return;
    };
    if crate::logic::subsystem::managed(project) {
        if project.project_type == project::ProjectType::NodeJS && crate::logic::subsystem::node() {
            let verb = args;
            // Its moving bar is meant for a terminal.
            let args = format!("{} {args} --no-progress --no-fund", crate::logic::workspace::NPM);
            if let Some(args) = crate::logic::workspace::node_command(&project.root, &args) {
                let mut task =
                    tasks::Task::new(label, category, "/System/bin/lxe", &args, &project.root);
                task.display_label = format!("Linux · npm {verb}");
                execute_task_direct(&task);
                return;
            }
        }
        s.status
            .set_analysis_status("Node.js or npm is missing in the Linux environment.");
        return;
    }
    let cmd = if s.config.npm_path.is_empty() {
        crate::logic::config::find_tool("npm")
    } else {
        s.config.npm_path.clone()
    };
    if !cmd.is_empty() {
        anyos_std::fs::chdir(&project.root);
        s.output.show_output();
        s.output.append_line(&format!("$ {}", label));
        s.build_process = build::BuildProcess::spawn(&cmd, args);
        s.active_task_category = Some(category);
        if s.build_process.is_some() {
            crate::start_build_timer();
        }
    } else {
        s.status
            .set_analysis_status("npm was not found. Install the tools for Node.js first.");
    }
}

pub fn manage_connected_services() {
    let s = app();
    if s.current_project.is_none() {
        s.status.set_analysis_status("Open a Rust project first");
        return;
    }
    crate::ui::connected_services_dialog::show();
}

pub fn add_connected_service(
    name: String,
    endpoint: String,
    module_name: String,
    kind_index: u32,
) -> Result<String, String> {
    let s = app();
    let Some(ref project) = s.current_project else {
        return Err(String::from("Open a Rust project first"));
    };
    let kind = crate::logic::connected_services::ConnectedServiceKind::from_index(kind_index);
    match crate::logic::connected_services::add_service(
        project,
        &name,
        &endpoint,
        &module_name,
        kind,
    ) {
        Ok(service) => {
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
            s.status
                .set_analysis_status(&anyos_std::i18n::tf("Generated connected service {}", &[&service.name]));
            s.output.append_line(&format!(
                "[Connected Services] Generated {} in {}",
                service.name, service.output_dir
            ));
            Ok(format!("Generated {}", service.name))
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            Err(String::from(err))
        }
    }
}

pub fn regenerate_connected_services() -> Result<String, String> {
    let s = app();
    let Some(ref project) = s.current_project else {
        return Err(String::from("Open a Rust project first"));
    };
    let services = crate::logic::connected_services::services_for_project(project);
    let mut count = 0usize;
    for service in &services {
        match crate::logic::connected_services::regenerate_service(project, &service.module_name) {
            Ok(_) => count += 1,
            Err(err) => {
                s.status.set_analysis_status(err);
                return Err(String::from(err));
            }
        }
    }
    match crate::logic::connected_services::regenerate_all(project) {
        Ok(_) => {
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
            let msg = format!("Regenerated {} connected services", count);
            s.status.set_analysis_status(&msg);
            s.output
                .append_line(&format!("[Connected Services] {}", msg));
            Ok(msg)
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            Err(String::from(err))
        }
    }
}

pub fn remove_first_connected_service() -> Result<String, String> {
    let s = app();
    let Some(ref project) = s.current_project else {
        return Err(String::from("Open a Rust project first"));
    };
    let Some(module_name) = crate::logic::connected_services::first_service_module(project) else {
        return Err(String::from("No connected service to remove"));
    };
    match crate::logic::connected_services::remove_service(project, &module_name) {
        Ok(()) => {
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
            let msg = format!("Removed connected service {}", module_name);
            s.status.set_analysis_status(&msg);
            s.output
                .append_line(&format!("[Connected Services] {}", msg));
            Ok(msg)
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            Err(String::from(err))
        }
    }
}

pub fn show_project_properties() {
    let s = app();
    if s.current_project.is_none() {
        s.status.set_analysis_status("Open a Rust project first");
        return;
    }
    crate::ui::project_properties_dialog::show();
}

pub fn refresh_project_metadata() {
    let s = app();
    if let Some(ref mut project) = s.current_project {
        project.refresh();
        s.task_mgr.detect_from_project(project, &s.config);
        s.run_panel.update(&s.task_mgr);
        s.sidebar.populate_project(project, &s.task_mgr);
        s.status.set_project_type(&project.display_context());
        refresh_run_config_selector();
        crate::logic::testing::changed();
    }
}
