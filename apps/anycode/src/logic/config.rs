use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::{Number, Value};
use libconf_schema::{default_bool, default_string, manifest, RegistryScope, ServiceSchema};

pub use super::rust_settings::migrate_rust_command;
use super::rust_settings::{rust_tool, rust_tool_path};
use crate::util::path;

/// User preferences and editor state persisted by ConfD.
#[derive(Clone)]
pub struct Config {
    // Display settings
    pub font_size: u32,
    pub line_height: u32,
    pub font_id: u32,
    pub tab_width: u32,
    pub show_line_numbers: bool,
    /// Spaces and tabs as faint signs.
    pub show_blanks: bool,
    pub word_wrap: bool,
    /// The first lines of the blocks around the text stay in view.
    pub block_headings: bool,
    /// Names of parameters and types within the text.
    pub inline_hints: bool,
    pub show_uses: bool,
    pub auto_save: bool,
    pub format_on_save: bool,
    pub reopen_last_project: bool,
    pub terminal_font_size: u32,
    pub sidebar_width: u32,
    pub output_height: u32,
    pub inspector_width: u32,
    pub inspector_visible: bool,
    // Path settings (auto-discovered on first launch)
    pub syntax_dir: String,
    /// Set for all users: false forbids to install extensions.
    pub allow_extensions: bool,
    /// Empty for a folder that only this user can look into.
    pub temp_dir: String,
    pub rustc_path: String,
    pub cargo_path: String,
    pub make_path: String,
    pub cc_path: String,
    pub cxx_path: String,
    pub git_path: String,
    pub node_path: String,
    pub npm_path: String,
    pub eslint_path: String,
    /// Used for repositories that name no author.
    pub git_name: String,
    pub git_email: String,
    pub node_auto_install_on_open: bool,
    pub last_project: String,
    pub recent_projects: Vec<String>,
    /// Folders whose programs extensions may run.
    pub trusted_projects: Vec<String>,
    pub session_project: String,
    pub snippets: Vec<super::snippets::Snippet>,
    /// Keys the user has chosen for commands.
    pub shortcuts: Vec<super::shortcuts::Own>,
    /// Those that a text leaves to the program because of them. Not stored.
    pub app_keys: Vec<[u32; 3]>,
    pub session_files: Vec<String>,
    pub session_pinned: Vec<String>,
    pub session_active_file: String,
    /// Written and read by `debugging`.
    pub breakpoints: Vec<String>,
    pub every_exception: bool,
    /// Written and read by `bookmarks`.
    pub bookmarks: Vec<String>,
    pub run_arguments: Vec<String>,
    pub rust_check_on_save: bool,
    pub rust_format_on_save: bool,
}

const LEGACY_SETTINGS_PATH: &str = "/Users/settings/anycode.json";
const SYSTEM_GIT_PATH: &str = "/System/bin/git";
const FONT_MONO: u32 = 4;
const ANYCODE_DIRS: &[&str] = &["config"];
const ANYCODE_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] =
    &[default_string("config/settings_json", "")];
const ANYCODE_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const ANYCODE_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/anycode",
    RegistryScope::User,
    1,
    ANYCODE_DIRS,
    ANYCODE_DEFAULTS,
    ANYCODE_MIGRATIONS,
);
const ANYCODE_SCHEMA: ServiceSchema<'static> = ServiceSchema::new("anycode", &ANYCODE_MANIFEST);

const ANYCODE_SYSTEM_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("config/allowed_ai_providers", "openai"),
    default_bool("config/allow_user_plugins", true),
];
const ANYCODE_SYSTEM_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/anycode",
    RegistryScope::System,
    1,
    &["config"],
    ANYCODE_SYSTEM_DEFAULTS,
    &[],
);
const ANYCODE_SYSTEM_SCHEMA: ServiceSchema<'static> =
    ServiceSchema::new("anycode", &ANYCODE_SYSTEM_MANIFEST);

const ANYCODE_RUST_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_bool("config/check_on_save", true),
    default_bool("config/format_on_save", false),
    default_string("config/check_command", "cargo check"),
];
const ANYCODE_RUST_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/anycode_rust",
    RegistryScope::User,
    1,
    &["config"],
    ANYCODE_RUST_DEFAULTS,
    &[],
);
const ANYCODE_RUST_SCHEMA: ServiceSchema<'static> =
    ServiceSchema::new("anycode", &ANYCODE_RUST_MANIFEST);

const ANYCODE_NODE_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("config/node_path", ""),
    default_string("config/npm_path", ""),
    default_string("config/eslint_path", ""),
    default_string("config/package_manager", "npm"),
    default_bool("config/lint_on_save", true),
    default_bool("config/auto_install_on_open", true),
];
const ANYCODE_NODE_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/anycode_node",
    RegistryScope::User,
    1,
    &["config"],
    ANYCODE_NODE_DEFAULTS,
    &[],
);
const ANYCODE_NODE_SCHEMA: ServiceSchema<'static> =
    ServiceSchema::new("anycode", &ANYCODE_NODE_MANIFEST);

const ANYCODE_LAYOUT_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("config/dock_layout_json", ""),
    default_bool("config/inspector_visible", false),
];
const ANYCODE_LAYOUT_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/anycode_layout",
    RegistryScope::User,
    1,
    &["config"],
    ANYCODE_LAYOUT_DEFAULTS,
    &[],
);
const ANYCODE_LAYOUT_SCHEMA: ServiceSchema<'static> =
    ServiceSchema::new("anycode", &ANYCODE_LAYOUT_MANIFEST);

impl Config {
    /// An existing ConfD record always takes precedence over the old file.
    pub fn load() -> Self {
        let _ = ANYCODE_SCHEMA.register();
        let _ = ANYCODE_SYSTEM_SCHEMA.register();
        let _ = ANYCODE_RUST_SCHEMA.register();
        if let Some(command) = ANYCODE_RUST_SCHEMA.read_string("config/check_command") {
            let migrated = migrate_rust_command(&command);
            if migrated != command {
                let _ = ANYCODE_RUST_SCHEMA.write_string("config/check_command", &migrated);
            }
        }
        let _ = ANYCODE_NODE_SCHEMA.register();
        let _ = ANYCODE_LAYOUT_SCHEMA.register();
        let defaults = Self::defaults();
        let stored = ANYCODE_SCHEMA.read_string("config/settings_json");
        let importing = stored.as_deref() == Some("");
        // Only import when ConfD confirmed an empty profile. A temporary
        // connection failure must never overwrite established preferences.
        let data = if importing {
            anyos_std::fs::read_to_string(LEGACY_SETTINGS_PATH).unwrap_or_default()
        } else {
            stored.unwrap_or_default()
        };
        let val = match Value::parse(&data) {
            Ok(v) => v,
            Err(_) => {
                let mut cfg = defaults;
                cfg.apply_scoped_confd();
                cfg.normalize();
                cfg.auto_discover();
                if importing && data.is_empty() {
                    cfg.save_workspace();
                }
                return cfg;
            }
        };
        let mut cfg = Self {
            font_size: json_u32(&val, "font_size", defaults.font_size),
            line_height: json_u32(&val, "line_height", defaults.line_height),
            font_id: json_u32(&val, "font_id", defaults.font_id),
            tab_width: json_u32(&val, "tab_width", defaults.tab_width),
            show_line_numbers: json_bool(&val, "show_line_numbers", defaults.show_line_numbers),
            show_blanks: json_bool(&val, "show_blanks", false),
            word_wrap: json_bool(&val, "word_wrap", false),
            block_headings: json_bool(&val, "block_headings", true),
            inline_hints: json_bool(&val, "inline_hints", true),
            show_uses: json_bool(&val, "show_uses", true),
            auto_save: json_bool(&val, "auto_save", defaults.auto_save),
            format_on_save: json_bool(&val, "format_on_save", defaults.format_on_save),
            reopen_last_project: json_bool(
                &val,
                "reopen_last_project",
                defaults.reopen_last_project,
            ),
            terminal_font_size: json_u32(&val, "terminal_font_size", defaults.terminal_font_size),
            sidebar_width: json_u32(&val, "sidebar_width", defaults.sidebar_width),
            output_height: json_u32(&val, "output_height", defaults.output_height),
            inspector_width: json_u32(&val, "inspector_width", defaults.inspector_width),
            inspector_visible: json_bool(&val, "inspector_visible", defaults.inspector_visible),
            // Always derive syntax_dir from current bundle (path changes between installs)
            syntax_dir: defaults.syntax_dir,
            allow_extensions: true,
            // "/tmp" was once written for everybody. Nobody chose it.
            temp_dir: Some(json_str(&val, "temp_dir", "")).filter(|f| f.trim_end_matches('/') != "/tmp").unwrap_or_default(),
            rustc_path: rust_tool_path(&val, "rustc_path", "crust_path", "rustc"),
            cargo_path: rust_tool_path(&val, "cargo_path", "ccargo_path", "cargo"),
            make_path: json_str(&val, "make_path", ""),
            cc_path: json_str(&val, "cc_path", ""),
            cxx_path: json_str(&val, "cxx_path", ""),
            git_path: json_str(&val, "git_path", SYSTEM_GIT_PATH),
            node_path: json_str(&val, "node_path", ""),
            npm_path: json_str(&val, "npm_path", ""),
            eslint_path: json_str(&val, "eslint_path", ""),
            git_name: json_str(&val, "git_name", ""),
            git_email: json_str(&val, "git_email", ""),
            node_auto_install_on_open: json_bool(
                &val,
                "node_auto_install_on_open",
                defaults.node_auto_install_on_open,
            ),
            last_project: json_str(&val, "last_project", ""),
            recent_projects: json_str_array(&val, "recent_projects"),
            trusted_projects: json_str_array(&val, "trusted_projects"),
            session_project: json_str(&val, "session_project", ""),
            snippets: super::snippets::read(&val["snippets"]),
            shortcuts: super::shortcuts::read(&val["shortcuts"]),
            app_keys: Vec::new(),
            session_files: json_str_array(&val, "session_files"),
            session_pinned: json_str_array(&val, "session_pinned"),
            session_active_file: json_str(&val, "session_active_file", ""),
            breakpoints: json_str_array(&val, "breakpoints"),
            every_exception: json_bool(&val, "every_exception", false),
            bookmarks: json_str_array(&val, "bookmarks"),
            run_arguments: json_str_array(&val, "run_arguments"),
            rust_check_on_save: json_bool(&val, "rust_check_on_save", defaults.rust_check_on_save),
            rust_format_on_save: json_bool(
                &val,
                "rust_format_on_save",
                defaults.rust_format_on_save,
            ),
        };
        if !importing {
            cfg.apply_scoped_confd();
        }
        cfg.normalize();
        cfg.auto_discover();
        if importing {
            cfg.save();
        }
        cfg
    }

    pub fn normalize(&mut self) {
        self.font_size = self.font_size.clamp(9, 40);
        self.line_height = self.line_height.clamp(self.font_size + 4, 72);
        self.tab_width = self.tab_width.clamp(1, 16);
        self.terminal_font_size = self.terminal_font_size.clamp(9, 40);
        self.sidebar_width = self.sidebar_width.clamp(18, 40);
        self.output_height = self.output_height.clamp(15, 50);
        self.inspector_width = self.inspector_width.clamp(16, 45);
    }

    /// Opening a file changes only the workspace record, never the
    /// independent toolchain, AI or layout settings.
    pub fn save_workspace(&self) {
        let mut obj = Value::new_object();
        obj.set(
            "font_size",
            Value::Number(Number::Int(self.font_size as i64)),
        );
        obj.set(
            "line_height",
            Value::Number(Number::Int(self.line_height as i64)),
        );
        obj.set("font_id", Value::Number(Number::Int(self.font_id as i64)));
        obj.set(
            "tab_width",
            Value::Number(Number::Int(self.tab_width as i64)),
        );
        obj.set("show_line_numbers", Value::Bool(self.show_line_numbers));
        obj.set("auto_save", Value::Bool(self.auto_save));
        obj.set("format_on_save", Value::Bool(self.format_on_save));
        obj.set("reopen_last_project", Value::Bool(self.reopen_last_project));
        obj.set(
            "terminal_font_size",
            Value::Number(Number::Int(self.terminal_font_size as i64)),
        );
        obj.set(
            "sidebar_width",
            Value::Number(Number::Int(self.sidebar_width as i64)),
        );
        obj.set(
            "output_height",
            Value::Number(Number::Int(self.output_height as i64)),
        );
        obj.set(
            "inspector_width",
            Value::Number(Number::Int(self.inspector_width as i64)),
        );
        obj.set("inspector_visible", Value::Bool(self.inspector_visible));
        obj.set("syntax_dir", Value::String(self.syntax_dir.clone()));
        obj.set("temp_dir", Value::String(self.temp_dir.clone()));
        obj.set("rustc_path", Value::String(self.rustc_path.clone()));
        obj.set("cargo_path", Value::String(self.cargo_path.clone()));
        obj.set("make_path", Value::String(self.make_path.clone()));
        obj.set("cc_path", Value::String(self.cc_path.clone()));
        obj.set("cxx_path", Value::String(self.cxx_path.clone()));
        obj.set("git_path", Value::String(self.git_path.clone()));
        obj.set("node_path", Value::String(self.node_path.clone()));
        obj.set("npm_path", Value::String(self.npm_path.clone()));
        obj.set("eslint_path", Value::String(self.eslint_path.clone()));
        obj.set("git_name", Value::String(self.git_name.clone()));
        obj.set("git_email", Value::String(self.git_email.clone()));
        obj.set(
            "node_auto_install_on_open",
            Value::Bool(self.node_auto_install_on_open),
        );
        obj.set("last_project", Value::String(self.last_project.clone()));
        obj.set("recent_projects", json_string_array(&self.recent_projects));
        obj.set("trusted_projects", json_string_array(&self.trusted_projects));
        obj.set(
            "session_project",
            Value::String(self.session_project.clone()),
        );
        obj.set("snippets", super::snippets::write(&self.snippets));
        obj.set("shortcuts", super::shortcuts::write(&self.shortcuts));
        obj.set("session_files", json_string_array(&self.session_files));
        obj.set("session_pinned", json_string_array(&self.session_pinned));
        obj.set(
            "session_active_file",
            Value::String(self.session_active_file.clone()),
        );
        obj.set("breakpoints", json_string_array(&self.breakpoints));
        obj.set("show_blanks", Value::Bool(self.show_blanks));
        obj.set("word_wrap", Value::Bool(self.word_wrap));
        obj.set("block_headings", Value::Bool(self.block_headings));
        obj.set("inline_hints", Value::Bool(self.inline_hints));
        obj.set("show_uses", Value::Bool(self.show_uses));
        obj.set("bookmarks", json_string_array(&self.bookmarks));
        obj.set("every_exception", Value::Bool(self.every_exception));
        obj.set("run_arguments", json_string_array(&self.run_arguments));
        obj.set("rust_check_on_save", Value::Bool(self.rust_check_on_save));
        obj.set("rust_format_on_save", Value::Bool(self.rust_format_on_save));
        let json = obj.to_json_string();
        let _ = ANYCODE_SCHEMA.write_string("config/settings_json", &json);
    }

    pub fn save(&self) {
        self.save_workspace();
        let _ = ANYCODE_RUST_SCHEMA.write_bool("config/check_on_save", self.rust_check_on_save);
        let _ = ANYCODE_RUST_SCHEMA.write_bool("config/format_on_save", self.rust_format_on_save);
        let _ = ANYCODE_NODE_SCHEMA.write_string("config/node_path", &self.node_path);
        let _ = ANYCODE_NODE_SCHEMA.write_string("config/npm_path", &self.npm_path);
        let _ = ANYCODE_NODE_SCHEMA.write_string("config/eslint_path", &self.eslint_path);
        let _ = ANYCODE_NODE_SCHEMA.write_bool(
            "config/auto_install_on_open",
            self.node_auto_install_on_open,
        );
        self.save_layout();
    }

    pub fn save_layout(&self) {
        let layout = self.layout_json();
        let _ = ANYCODE_LAYOUT_SCHEMA.write_string("config/dock_layout_json", &layout);
        let _ =
            ANYCODE_LAYOUT_SCHEMA.write_bool("config/inspector_visible", self.inspector_visible);
    }

    pub fn defaults() -> Self {
        // Syntax files ship inside the .app bundle — use CWD (= bundle dir)
        let syntax_dir = bundle_path("syntax");

        Self {
            font_size: 15,
            line_height: 23,
            font_id: FONT_MONO,
            tab_width: 4,
            show_line_numbers: true,
            auto_save: false,
            format_on_save: false,
            reopen_last_project: true,
            terminal_font_size: 13,
            sidebar_width: 27,
            output_height: 32,
            inspector_width: 30,
            inspector_visible: false,
            syntax_dir,
            allow_extensions: true,
            temp_dir: String::new(),
            rustc_path: String::from("rustc"),
            cargo_path: String::from("cargo"),
            make_path: String::new(),
            cc_path: String::new(),
            cxx_path: String::new(),
            git_path: String::from(SYSTEM_GIT_PATH),
            node_path: String::new(),
            npm_path: String::new(),
            eslint_path: String::new(),
            git_name: String::new(),
            git_email: String::new(),
            node_auto_install_on_open: true,
            last_project: String::new(),
            recent_projects: Vec::new(),
            trusted_projects: Vec::new(),
            session_project: String::new(),
            snippets: Vec::new(),
            shortcuts: Vec::new(),
            app_keys: Vec::new(),
            session_files: Vec::new(),
            session_pinned: Vec::new(),
            session_active_file: String::new(),
            breakpoints: Vec::new(),
            every_exception: false,
            bookmarks: Vec::new(),
            show_blanks: false,
            word_wrap: false,
            block_headings: true,
            inline_hints: true,
            show_uses: true,
            run_arguments: Vec::new(),
            rust_check_on_save: true,
            rust_format_on_save: false,
        }
    }

    fn apply_scoped_confd(&mut self) {
        if let Some(allowed) = ANYCODE_SYSTEM_SCHEMA.read_bool("config/allow_user_plugins") {
            self.allow_extensions = allowed;
        }
        if let Some(v) = ANYCODE_RUST_SCHEMA.read_bool("config/check_on_save") {
            self.rust_check_on_save = v;
        }
        if let Some(v) = ANYCODE_RUST_SCHEMA.read_bool("config/format_on_save") {
            self.rust_format_on_save = v;
        }
        if let Some(path) = ANYCODE_NODE_SCHEMA.read_string("config/node_path") {
            if !path.is_empty() {
                self.node_path = path;
            }
        }
        if let Some(path) = ANYCODE_NODE_SCHEMA.read_string("config/npm_path") {
            if !path.is_empty() {
                self.npm_path = path;
            }
        }
        if let Some(path) = ANYCODE_NODE_SCHEMA.read_string("config/eslint_path") {
            if !path.is_empty() {
                self.eslint_path = path;
            }
        }
        if let Some(v) = ANYCODE_NODE_SCHEMA.read_bool("config/auto_install_on_open") {
            self.node_auto_install_on_open = v;
        }
        if let Some(layout) = ANYCODE_LAYOUT_SCHEMA.read_string("config/dock_layout_json") {
            self.apply_layout_json(&layout);
        }
        if let Some(v) = ANYCODE_LAYOUT_SCHEMA.read_bool("config/inspector_visible") {
            self.inspector_visible = v;
        }
    }

    fn layout_json(&self) -> String {
        format!(
            "{{\"sidebar_width\":{},\"output_height\":{},\"inspector_width\":{},\"inspector_visible\":{}}}",
            self.sidebar_width,
            self.output_height,
            self.inspector_width,
            if self.inspector_visible { "true" } else { "false" }
        )
    }

    fn apply_layout_json(&mut self, data: &str) {
        if data.is_empty() {
            return;
        }
        if let Ok(value) = Value::parse(data) {
            self.sidebar_width = json_u32(&value, "sidebar_width", self.sidebar_width);
            self.output_height = json_u32(&value, "output_height", self.output_height);
            self.inspector_width = json_u32(&value, "inspector_width", self.inspector_width);
            self.inspector_visible = json_bool(&value, "inspector_visible", self.inspector_visible);
        }
    }

    /// Auto-discover paths for tools via PATH environment variable.
    pub fn auto_discover(&mut self) {
        // Rust tools resolve in the LXE environment, outside the anyOS PATH.
        self.rustc_path = rust_tool(&self.rustc_path, "rustc");
        self.cargo_path = rust_tool(&self.cargo_path, "cargo");
        if self.make_path.is_empty() {
            self.make_path = find_in_path("make");
        }
        if self.cc_path.is_empty() {
            self.cc_path = find_first_in_path(&["cc", "gcc", "clang"]);
        }
        if self.cxx_path.is_empty() {
            self.cxx_path = find_first_in_path(&["c++", "g++", "clang++"]);
        }
        if self.node_path.is_empty() {
            self.node_path = find_in_path("node");
        }
        if self.npm_path.is_empty() {
            self.npm_path = find_in_path("npm");
        }
        if self.eslint_path.is_empty() {
            self.eslint_path = find_first_in_path(&["eslint", "npx"]);
        }
        self.git_path = String::from(SYSTEM_GIT_PATH);
    }

    /// Check whether the system git binary is available.
    pub fn has_git(&self) -> bool {
        self.git_path == SYSTEM_GIT_PATH && path::exists(SYSTEM_GIT_PATH)
    }

    pub fn push_recent_project(&mut self, project: &str) {
        self.recent_projects.retain(|p| p != project);
        self.recent_projects.insert(0, String::from(project));
        if self.recent_projects.len() > 10 {
            self.recent_projects.truncate(10);
        }
    }
}

/// The folder of the app. A start as an app begins there. A start in a terminal
/// begins anywhere, but names the program.
fn bundle_dir() -> String {
    let mut buf = [0u8; 512];
    let len = anyos_std::fs::getcwd(&mut buf) as usize;
    let begun = buf.get(..len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
    if begun.trim_end_matches('/').ends_with(".app") {
        return String::from(begun);
    }
    let mut buf = [0u8; 512];
    let len = anyos_std::process::getargs(&mut buf).min(512);
    let all = core::str::from_utf8(&buf[..len]).unwrap_or("");
    let program = all.strip_prefix('"').and_then(|rest| rest.split('"').next()).unwrap_or(all);
    match program.find(".app/") {
        Some(end) if program.starts_with('/') => String::from(&program[..end + 4]),
        _ => String::from("/Applications/anyOS Studio.app"),
    }
}

/// Build a path relative to the app bundle directory.
pub fn bundle_path(relative: &str) -> String {
    let base = bundle_dir();
    if base.ends_with('/') {
        format!("{}{}", base, relative)
    } else {
        format!("{}/{}", base, relative)
    }
}

/// Well-known system directories to search for binaries.
const SYSTEM_DIRS: &[&str] = &["/bin", "/System/bin", "/usr/bin"];

/// Public wrapper for find_in_path (used by build rules).
pub fn find_tool(name: &str) -> String {
    find_in_path(name)
}

/// Search for a binary by name using the PATH environment variable
/// and well-known system directories.
fn find_in_path(name: &str) -> String {
    // First: search PATH
    let mut path_buf = [0u8; 256];
    let len = anyos_std::env::get("PATH", &mut path_buf);
    if len != u32::MAX && (len as usize) < path_buf.len() {
        if let Ok(path_str) = core::str::from_utf8(&path_buf[..len as usize]) {
            for dir in path_str.split(':') {
                let dir = dir.trim();
                if dir.is_empty() {
                    continue;
                }
                let candidate = format!("{}/{}", dir, name);
                if path::exists(&candidate) {
                    return candidate;
                }
            }
        }
    }
    // Fallback: check well-known system directories
    for dir in SYSTEM_DIRS {
        let candidate = format!("{}/{}", dir, name);
        if path::exists(&candidate) {
            return candidate;
        }
    }
    String::new()
}

fn find_first_in_path(names: &[&str]) -> String {
    for name in names {
        let path = find_in_path(name);
        if !path.is_empty() {
            return path;
        }
    }
    String::new()
}

fn json_u32(val: &Value, key: &str, default: u32) -> u32 {
    match &val[key] {
        Value::Number(Number::Int(n)) => *n as u32,
        Value::Number(Number::Float(f)) => *f as u32,
        _ => default,
    }
}

fn json_bool(val: &Value, key: &str, default: bool) -> bool {
    match &val[key] {
        Value::Bool(b) => *b,
        _ => default,
    }
}

fn json_str(val: &Value, key: &str, default: &str) -> String {
    match &val[key] {
        Value::String(s) => s.clone(),
        _ => String::from(default),
    }
}

fn json_str_array(val: &Value, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(arr) = val[key].as_array() {
        for item in arr {
            if let Some(s) = item.as_str() {
                out.push(String::from(s));
            }
        }
    }
    out
}

fn json_string_array(values: &[String]) -> Value {
    let mut arr = Value::new_array();
    for value in values {
        arr.push(Value::String(value.clone()));
    }
    arr
}
