//! The Claude session of a visit. It appears among the other sessions of
//! anyOS under the number of its ticket. It has no tools of its own, only
//! those of `mcp.rs`, so nothing leads from it to this computer.
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::json;

use crate::store::Saved;

const RULES: &str = include_str!("rules.md");

pub struct Sessions {
    /// A folder inside the project, so that the session belongs to it.
    pub folder: PathBuf,
    pub claude: PathBuf,
    /// Address of the desk.
    pub desk: String,
}

fn tmux(id: &str) -> String {
    format!("assist-{id}")
}
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

impl Sessions {
    pub fn runs(&self, id: &str) -> bool {
        Command::new("tmux").args(["has-session", "-t", &format!("={}", tmux(id))]).output().is_ok_and(|o| o.status.success())
    }

    pub fn arguments(&self, saved: &Saved, config: &Path) -> Vec<String> {
        // The number was used up before the session starts, so it is no
        // secret any more.
        let name = format!("Ticket {}", saved.ticket);
        [
            "--name", &name, "--remote-control", &name, "--model", "claude-opus-5-6", "--effort", "medium",
            // Nothing of its own, and nothing from the user's settings.
            "--tools", "", "--strict-mcp-config", "--mcp-config", &config.to_string_lossy(), "--setting-sources", "",
            "--disable-slash-commands", "--permission-mode", "dontAsk", "--allowedTools", "mcp__visit", "--system-prompt", RULES,
            "--", "A tester's computer is connected. Begin with the devices.",
        ]
        .map(String::from)
        .into()
    }

    /// `key` lets its tools speak for this visit alone.
    pub fn start(&self, saved: &Saved, key: &str) -> Result<(), String> {
        if self.runs(&saved.id) {
            return Ok(());
        }
        let folder = self.folder.join(&saved.id);
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder).map_err(|e| e.to_string())?;
        let own = std::env::current_exe().map_err(|e| e.to_string())?;
        let config = folder.join("mcp.json");
        let text = json!({ "mcpServers": { "visit": {
            "command": own, "args": ["tools"], "env": { "ASSIST_DESK": self.desk, "ASSIST_KEY": key }
        }}});
        let _ = fs::remove_file(&config);
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&config).map_err(|e| e.to_string())?;
        file.write_all(text.to_string().as_bytes()).map_err(|e| e.to_string())?;
        let mut line = String::from("env CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS=1 ");
        line.push_str(&quoted(&self.claude.to_string_lossy()));
        for argument in self.arguments(saved, &config) {
            line.push(' ');
            line.push_str(&quoted(&argument));
        }
        let done = Command::new("tmux")
            .args(["new-session", "-d", "-s", &tmux(&saved.id), "-x", "180", "-y", "50", "-c"])
            .arg(&folder)
            .arg(line)
            .output()
            .map_err(|e| format!("tmux: {e}"))?;
        if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).trim().into()) }
    }

    pub fn stop(&self, id: &str) {
        let _ = Command::new("tmux").args(["kill-session", "-t", &format!("={}", tmux(id))]).output();
    }
}
