//! Compatibility with settings saved before Rust tools ran under LXE.
use alloc::format;
use alloc::string::String;
use anyos_std::json::Value;

/// Rewrite only the executable of a saved command. Keep wrapper commands,
/// user-selected paths and all arguments intact.
pub fn migrate_rust_command(command: &str) -> String {
    let trimmed = command.trim_start();
    let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    let name = &trimmed[..end];
    let tool = match name.strip_prefix("/System/bin/").unwrap_or(name) {
        "ccargo" | "acargo" | "cargo" => "cargo",
        "crust" | "anyrc" | "rustc" => "rustc",
        _ => return String::from(command),
    };
    let leading = &command[..command.len() - trimmed.len()];
    format!("{}{}{}", leading, tool, &trimmed[end..])
}

pub(super) fn rust_tool(command: &str, default: &str) -> String {
    if command.trim().is_empty() {
        String::from(default)
    } else {
        migrate_rust_command(command)
    }
}

pub(super) fn rust_tool_path(val: &Value, key: &str, legacy: &str, default: &str) -> String {
    let command = val[key]
        .as_str()
        .or_else(|| val[legacy].as_str())
        .unwrap_or(default);
    rust_tool(command, default)
}

/// LXE tokenizes the command line on whitespace. A configured executable
/// must be one word and cannot be an option or assignment to env.
pub fn invocation(tool: &str, args: &str, cargo: &str, rustc: &str) -> Option<String> {
    let valid = |name: &str| {
        !name.is_empty()
            && !name.starts_with('-')
            && !name.contains('=')
            && !name.chars().any(|c| c.is_whitespace() || c.is_control())
    };
    if !valid(tool) {
        return None;
    }
    if tool == cargo && rustc != "rustc" {
        if !valid(rustc) || !rustc.starts_with('/') {
            return None;
        }
        return Some(format!("RUSTC={rustc} {tool} {args}"));
    }
    Some(format!("{tool} {args}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_uses_the_configured_linux_compiler() {
        let run = |cmd, compiler| invocation(cmd, "check", "/opt/my/cargo", compiler);
        assert_eq!(
            run("/opt/my/cargo", "/opt/my/rustc").unwrap(),
            "RUSTC=/opt/my/rustc /opt/my/cargo check"
        );
        assert!(run("/opt/my/cargo", "/bin/rustc --help").is_none());
        assert!(run("-C", "rustc").is_none());
        assert_eq!(run("cargo", "rustc").unwrap(), "cargo check");
    }

    #[test]
    fn migrates_saved_rust_commands_without_rewriting_arguments() {
        for name in [
            "ccargo",
            "acargo",
            "/System/bin/cargo",
            "/System/bin/ccargo",
        ] {
            let command = format!("  {}\tcheck --bin crust", name);
            assert_eq!(migrate_rust_command(&command), "  cargo\tcheck --bin crust");
        }
        for name in ["crust", "anyrc", "/System/bin/rustc", "/System/bin/anyrc"] {
            assert_eq!(migrate_rust_command(name), "rustc");
        }
        for custom in ["wrapper ccargo check", "/opt/bin/cargo", "crust-custom", ""] {
            assert_eq!(migrate_rust_command(custom), custom);
        }
    }

    #[test]
    fn loads_legacy_paths_and_prefers_new_settings() {
        let val = Value::parse(
            r#"{"ccargo_path":"/System/bin/acargo","crust_path":"crust","rustc_path":"/opt/rustc"}"#,
        ).unwrap();
        assert_eq!(
            rust_tool_path(&val, "cargo_path", "ccargo_path", "cargo"),
            "cargo"
        );
        assert_eq!(
            rust_tool_path(&val, "rustc_path", "crust_path", "rustc"),
            "/opt/rustc"
        );
        assert_eq!(rust_tool("", "cargo"), "cargo");
    }
}
