use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::logic::config::{self, Config};
use crate::logic::diagnostics::Diagnostic;
use crate::logic::language::{self, LanguageId};
use crate::logic::live_analysis::{self, CheckCommand};
use crate::logic::project::Project;
use crate::logic::tasks::{TaskCategory, TaskManager};
use crate::util::path;

pub struct ServiceContext<'a> {
    pub config: &'a Config,
    pub project: Option<&'a Project>,
    pub task_mgr: &'a TaskManager,
}

pub fn analyze_document(file_path: &str, text: &str) -> Vec<Diagnostic> {
    let filename = path::basename(file_path);
    let lang = language::language_for_filename(filename);
    live_analysis::analyze_buffer(file_path, text, lang.id)
}

pub fn check_command(file_path: &str, ctx: &ServiceContext<'_>) -> Option<CheckCommand> {
    let filename = path::basename(file_path);
    let lang = language::language_for_filename(filename);
    if matches!(lang.id, LanguageId::JavaScript | LanguageId::TypeScript) {
        return eslint_check_command(file_path, ctx);
    }

    if lang.id == LanguageId::Rust && !ctx.config.rust_check_on_save {
        return None;
    }
    if let Some(task) = ctx
        .task_mgr
        .tasks
        .iter()
        .find(|task| task.category == TaskCategory::Check)
    {
        return Some(CheckCommand {
            command: task.command.clone(),
            args: task.args.clone(),
            working_dir: task.working_dir.clone(),
            label: task.display_label.clone(),
        });
    }

    match lang.id {
        LanguageId::Rust => {
            let root = project_root_or_parent(file_path, ctx.project);
            let task = super::subsystem::rust_task(ctx.config,
                &root, TaskCategory::Check, "Check", &ctx.config.cargo_path, "check",
            )?;
            Some(CheckCommand {
                command: task.command,
                args: task.args,
                working_dir: root,
                label: task.display_label,
            })
        }
        LanguageId::Python => {
            let python = find_first_tool(&["python3", "python"]);
            if python.is_empty() {
                return None;
            }
            Some(CheckCommand {
                command: python,
                args: format!("-m py_compile {}", file_path),
                working_dir: project_root_or_parent(file_path, ctx.project),
                label: String::from("python py_compile"),
            })
        }
        LanguageId::Shell => {
            let shell = find_first_tool(&["sh", "bash"]);
            if shell.is_empty() {
                return None;
            }
            Some(CheckCommand {
                command: shell,
                args: format!("-n {}", file_path),
                working_dir: project_root_or_parent(file_path, ctx.project),
                label: String::from("shell syntax"),
            })
        }
        LanguageId::C | LanguageId::Cpp | LanguageId::JavaScript | LanguageId::TypeScript => None,
        _ => None,
    }
}

fn eslint_check_command(file_path: &str, ctx: &ServiceContext<'_>) -> Option<CheckCommand> {
    let working_dir = project_root_or_parent(file_path, ctx.project);
    let local_eslint = format!("{}/node_modules/.bin/eslint", working_dir);
    let configured = if !ctx.config.eslint_path.is_empty() {
        ctx.config.eslint_path.clone()
    } else if crate::util::path::exists(&local_eslint) {
        local_eslint
    } else {
        find_first_tool(&["eslint", "npx"])
    };
    if configured.is_empty() {
        return None;
    }

    let command_name = path::basename(&configured);
    let args = if command_name == "npx" {
        format!("eslint --format json {}", file_path)
    } else {
        format!("--format json {}", file_path)
    };
    Some(CheckCommand {
        command: configured,
        args,
        working_dir,
        label: String::from("eslint"),
    })
}

fn find_first_tool(names: &[&str]) -> String {
    for name in names {
        let path = config::find_tool(name);
        if !path.is_empty() {
            return path;
        }
    }
    String::new()
}

fn project_root_or_parent(file_path: &str, project: Option<&Project>) -> String {
    if let Some(project) = project {
        return project.root.clone();
    }
    String::from(path::parent(file_path))
}
