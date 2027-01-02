use super::driver_project::TESTER;
use crate::logic::config::Config;
use crate::logic::project::BuildType;
use crate::logic::tasks::{Task, TaskCategory};
use crate::logic::{subsystem, workspace};
use crate::util::path;
use alloc::format;
use alloc::string::String;
use alloc::{vec, vec::Vec};

fn close_input(pipe: u32) {
    if pipe != 0 {
        anyos_std::ipc::pipe_close(pipe);
    }
}

/// More than this waits for the next round, so that the window keeps working.
const READ_LIMIT: usize = 1024 * 1024;

/// A running build/run process with pipe output capture.
pub struct BuildProcess {
    pub tid: u32,
    pub pipe_id: u32,
    /// How the process ended. Known before the last output is read.
    status: Option<u32>,
    /// The beginning of a character.
    rest: Vec<u8>,
    all_read: bool,
    /// Input of a driver test, else 0.
    input: u32,
    asked: bool,
    pub finished: bool,
    pub windows: bool,
    output_filter: super::ansi::PlainOutput,
    pub launcher: super::workspace::LauncherLines,
}

impl BuildProcess {
    /// Spawn a build or run command with stdout piped.
    pub fn spawn(cmd: &str, args: &str) -> Option<Self> {
        let pipe_id = anyos_std::ipc::pipe_create("anycode:build");
        if pipe_id == 0 {
            return None;
        }
        let full_args = full_argv_string(cmd, args);
        if cmd == "/System/bin/wxe" {
            // One line per problem instead of a display drawn for terminals.
            for (name, value) in [("MSBUILDTERMINALLOGGER", "off"), ("DOTNET_NOLOGO", "1"), ("DOTNET_CLI_TELEMETRY_OPTOUT", "1")] {
                anyos_std::env::set(name, value);
            }
        }
        // Only the test of a driver listens to requests.
        let input = if cmd == TESTER { anyos_std::ipc::pipe_create("anycode:input") } else { 0 };
        let tid = match input {
            0 => anyos_std::process::spawn_piped(cmd, &full_args, pipe_id),
            _ => anyos_std::process::spawn_streams(cmd, &full_args, pipe_id, input),
        };
        if tid == u32::MAX {
            anyos_std::ipc::pipe_close(pipe_id);
            close_input(input);
            return None;
        }
        Some(Self {
            tid,
            pipe_id,
            status: None,
            rest: Vec::new(),
            all_read: false,
            input,
            asked: false,
            finished: false,
            windows: cmd == "/System/bin/wxe",
            output_filter: Default::default(),
            launcher: Default::default(),
        })
    }

    /// Spawn a task from the task manager.
    pub fn spawn_task(task: &Task) -> Option<Self> {
        if !task.working_dir.is_empty() {
            anyos_std::fs::chdir(&task.working_dir);
        }
        Self::spawn(&task.command, &task.args)
    }

    /// The new output as plain text.
    pub fn read(&mut self) -> String {
        if self.finished {
            return String::new();
        }
        if self.status.is_none() {
            let status = anyos_std::process::try_waitpid(self.tid);
            self.status = (status != anyos_std::process::STILL_RUNNING && status != u32::MAX).then_some(status);
        }
        let mut data = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        self.all_read = false;
        while data.len() < READ_LIMIT {
            let n = anyos_std::ipc::pipe_read(self.pipe_id, &mut buf);
            if n == 0 || n == u32::MAX {
                self.all_read = true;
                break;
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
        let visible = self.output_filter.filter(&mut data);
        self.rest.extend_from_slice(&data[..visible]);
        super::ansi::take_text(&mut self.rest, self.status.is_some() && self.all_read)
    }

    /// The exit code, once the process has ended and [`read`](Self::read) has
    /// returned everything.
    pub fn check_finished(&mut self) -> Option<u32> {
        if self.finished {
            return Some(0);
        }
        let status = self.status.filter(|_| self.all_read)?;
        self.finished = true;
        anyos_std::ipc::pipe_close(self.pipe_id);
        close_input(core::mem::take(&mut self.input));
        Some(status)
    }

    /// Lets a driver test unload the driver. False if there is nothing to ask,
    /// or it was asked already.
    pub fn ask_to_end(&mut self) -> bool {
        if self.input == 0 || self.asked || self.finished {
            return false;
        }
        // The input stays open, or the request could be lost.
        self.asked = anyos_std::ipc::pipe_write(self.input, &[3]) == 1;
        self.asked
    }

    /// Kill the running process.
    pub fn kill(&mut self) {
        if !self.finished {
            anyos_std::process::kill(self.tid);
            self.finished = true;
            close_input(core::mem::take(&mut self.input));
            anyos_std::ipc::pipe_close(self.pipe_id);
        }
    }
}

fn full_argv_string(cmd: &str, args: &str) -> String {
    let argv0 = path::basename(cmd);
    if args.trim().is_empty() {
        String::from(argv0)
    } else {
        format!("{} {}", argv0, args)
    }
}

/// A single build rule: pattern → command.
///
/// Pattern syntax:
///   `Makefile**` — file named "Makefile" exists in the project (glob)
///   `*.c` — active file has .c extension
///   `*.rs` — active file has .rs extension
struct BuildRule {
    pattern: String,
    build_cmd: String,
    run_cmd: String,
}

/// Build rule set loaded from build.conf.
pub struct BuildRules {
    rules: Vec<BuildRule>,
}

impl BuildRules {
    /// Load rules from the build.conf file in the app bundle.
    pub fn load(conf_path: &str) -> Self {
        let mut rules = Vec::new();
        if let Ok(data) = anyos_std::fs::read_to_string(conf_path) {
            for line in data.split('\n') {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let parts: Vec<&str> = line.splitn(3, ':').collect();
                if parts.len() >= 2 {
                    rules.push(BuildRule {
                        pattern: String::from(parts[0]),
                        build_cmd: String::from(parts[1]),
                        run_cmd: if parts.len() > 2 {
                            String::from(parts[2])
                        } else {
                            String::new()
                        },
                    });
                }
            }
        }
        Self { rules }
    }

    /// Find a matching build rule for the given active file.
    fn find_match(&self, active_file: &str, project_root: &str) -> Option<&BuildRule> {
        let filename = path::basename(active_file);
        let ext = path::extension(active_file).unwrap_or("");

        for rule in &self.rules {
            if rule.pattern.ends_with("**") {
                let name = &rule.pattern[..rule.pattern.len() - 2];
                let check_path = path::join(project_root, name);
                if path::exists(&check_path) {
                    return Some(rule);
                }
            } else if rule.pattern.starts_with("*.") {
                let pat_ext = &rule.pattern[2..];
                if ext == pat_ext {
                    return Some(rule);
                }
            } else if filename == rule.pattern {
                return Some(rule);
            }
        }
        None
    }

    /// Expand variables in a command template.
    fn expand_cmd(template: &str, active_file: &str) -> String {
        let filename = path::basename(active_file);
        let out_name = match filename.rfind('.') {
            Some(i) if i > 0 => &filename[..i],
            _ => filename,
        };
        let mut result = String::from(template);
        if result.contains("$FILE") {
            result = String::from(result.replace("$FILE", active_file).as_str());
        }
        if result.contains("$OUT") {
            result = String::from(result.replace("$OUT", out_name).as_str());
        }
        result
    }

    /// Get the build command based on rules and active file.
    pub fn build_command(
        &self,
        active_file: &str,
        project_root: &str,
        config: &Config,
    ) -> Option<(String, String)> {
        let rule = self.find_match(active_file, project_root)?;
        rule.command(TaskCategory::Build, active_file, project_root, config)
    }

    /// Get the run command based on rules and active file.
    pub fn run_command(
        &self,
        active_file: &str,
        project_root: &str,
        config: &Config,
    ) -> Option<(String, String)> {
        let rule = self.find_match(active_file, project_root)?;
        rule.command(TaskCategory::Run, active_file, project_root, config)
    }
}

impl BuildRule {
    fn command(
        &self,
        category: TaskCategory,
        active_file: &str,
        root: &str,
        config: &Config,
    ) -> Option<(String, String)> {
        let template = if category == TaskCategory::Run {
            &self.run_cmd
        } else {
            &self.build_cmd
        };
        let template = super::config::migrate_rust_command(template.trim());
        let tool = template.split_ascii_whitespace().next()?;
        // A binary built with rustc must also run inside LXE.
        let rust_output = tool.starts_with("./")
            && super::config::migrate_rust_command(&self.build_cmd)
                .split_ascii_whitespace()
                .next()
                == Some("rustc");
        let linux = matches!(tool, "cargo" | "rustc") || rust_output;
        let file = if linux && (template.contains("$FILE") || template.contains("$OUT")) {
            workspace::rust_path(active_file)?
        } else {
            active_file
        };
        let expanded = BuildRules::expand_cmd(&template, file);
        let (cmd, args) = expanded
            .split_once(char::is_whitespace)
            .unwrap_or((&expanded, ""));
        if linux {
            let program = match cmd {
                "cargo" => &config.cargo_path,
                "rustc" => &config.rustc_path,
                _ => cmd,
            };
            let task = subsystem::rust_task(config, root, category, cmd, program, args)?;
            return Some((task.command, task.args));
        }
        let cmd_path = resolve_tool(cmd, config);
        if cmd_path.is_empty() {
            return None;
        }
        Some((cmd_path, String::from(args)))
    }
}

/// Resolve a tool name to a full path using known config paths.
fn resolve_tool(name: &str, config: &Config) -> String {
    match name {
        "make" => config.make_path.clone(),
        "cc" | "gcc" | "clang" => config.cc_path.clone(),
        "c++" | "g++" | "clang++" => config.cxx_path.clone(),
        "git" => config.git_path.clone(),
        "node" => config.node_path.clone(),
        "npm" => config.npm_path.clone(),
        "eslint" => config.eslint_path.clone(),
        _ => {
            if name.starts_with('/') || name.starts_with("./") {
                String::from(name)
            } else {
                crate::logic::config::find_tool(name)
            }
        }
    }
}

/// Legacy build_command fallback (when no build rules match).
pub fn build_command(bt: BuildType, config: &Config) -> (String, String) {
    match bt {
        BuildType::Make => (config.make_path.clone(), String::new()),
        BuildType::SingleFile => (config.cc_path.clone(), String::from("main.c -o main")),
    }
}

/// Legacy run_command fallback.
pub fn run_command(bt: BuildType, config: &Config) -> (String, String) {
    match bt {
        BuildType::Make => (config.make_path.clone(), String::from("run")),
        BuildType::SingleFile => (String::from("./main"), String::new()),
    }
}

// ════════════════════════════════════════════════════════════════
//  Prerequisite check — verify required tools are available
// ════════════════════════════════════════════════════════════════

/// Tool availability info for the splash screen check.
pub struct ToolStatus {
    pub name: &'static str,
    pub description: &'static str,
    pub path: String,
    pub available: bool,
}

/// Check which development tools are installed.
pub fn check_prerequisites() -> Vec<ToolStatus> {
    let mut results = Vec::new();
    let tools: [(&str, &str, &[&str]); 8] = [
        ("cc", "C Compiler", &["cc", "gcc", "clang"]),
        ("c++", "C++ Compiler", &["c++", "g++", "clang++"]),
        ("make", "Make Build Tool", &["make"]),
        ("git", "Git Version Control", &["git", "agit"]),
        ("node", "Node.js Runtime", &["node"]),
        ("npm", "NPM Package Manager", &["npm"]),
        ("eslint", "JavaScript Linter", &["eslint", "npx"]),
        ("nasm", "NASM Assembler", &["nasm"]),
    ];

    for (name, desc, aliases) in tools {
        let path = find_first_available_tool(aliases);
        let available = !path.is_empty();
        results.push(ToolStatus {
            name,
            description: desc,
            path,
            available,
        });
    }
    results
}

fn find_first_available_tool(names: &[&str]) -> String {
    for name in names {
        let path = crate::logic::config::find_tool(name);
        if !path.is_empty() {
            return path;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_rules_use_linux_source_paths() {
        let file = workspace::rust_path("/System/var/lxe/rootfs/home/src/main.rs").unwrap();
        assert_eq!(
            BuildRules::expand_cmd("rustc $FILE -o $OUT", file),
            "rustc /home/src/main.rs -o main"
        );
        assert_eq!(
            workspace::rust_path("/Users/test/main.rs"),
            Some("/Users/test/main.rs")
        );
        for invalid in [
            "/UsersElse/main.rs",
            "/Users/../main.rs",
            "/Users/test/my file.rs",
            "/System/bin/main.rs",
        ] {
            assert_eq!(workspace::rust_path(invalid), None);
        }
    }
}
