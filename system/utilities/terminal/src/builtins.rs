//! Commands that the shell carries out itself.

use anyos_std::{String, Vec, format, fs, process};
use libterminal::*;

use crate::shell::Shell;
use crate::style::COLOR_TITLE;

impl Shell {
    pub(crate) fn cmd_jobs(&mut self, buf: &mut TerminalBuffer) {
        // Update status of all jobs
        for job in &mut self.bg_jobs {
            if !job.finished {
                let status = process::try_waitpid(job.tid);
                if status == process::STOPPED {
                    job.stopped = true;
                } else if status != process::STILL_RUNNING {
                    job.finish(status);
                }
            }
        }
        if self.bg_jobs.is_empty() {
            buf.current_fg = COLOR_FG;
            buf.write_str("No jobs\n");
            return;
        }
        let last_id = self
            .bg_jobs
            .iter()
            .rev()
            .find(|j| !j.finished)
            .map(|j| j.job_id)
            .unwrap_or(0);
        for job in &self.bg_jobs {
            buf.current_fg = COLOR_FG;
            let marker = if job.job_id == last_id { "+" } else { "-" };
            let (status, suffix) = if job.finished {
                if job.exit_code == 0 {
                    (anyos_std::i18n::t("Done"), "")
                } else {
                    (anyos_std::i18n::t("Exited"), "")
                }
            } else if job.stopped {
                (anyos_std::i18n::t("Suspended"), "")
            } else {
                (anyos_std::i18n::t("Running"), " &")
            };
            let cmd_display = if job.command.is_empty() {
                format!("TID {}", job.tid)
            } else {
                format!("{}{}", job.command, suffix)
            };
            let line = format!(
                "[{}]{}  {:<20}{}\n",
                job.job_id, marker, status, cmd_display
            );
            buf.write_str(&line);
        }
        // Clean up finished jobs
        self.bg_jobs.retain(|j| !j.finished);
    }

    pub(crate) fn cmd_help(&self, buf: &mut TerminalBuffer) {
        buf.current_fg = COLOR_TITLE;
        buf.write_str(anyos_std::i18n::t(".anyOS Terminal - Commands:\n"));
        buf.current_fg = COLOR_FG;
        buf.write_str("\n");
        buf.write_str(anyos_std::i18n::t("  Built in:\n"));
        buf.write_str(anyos_std::i18n::t("    help     This help\n"));
        buf.write_str(anyos_std::i18n::t("    echo     Print text\n"));
        buf.write_str(anyos_std::i18n::t("    clear    Clear the screen\n"));
        buf.write_str(anyos_std::i18n::t("    cd       Change directory\n"));
        buf.write_str(anyos_std::i18n::t("    pwd      Current directory\n"));
        buf.write_str(anyos_std::i18n::t("    set      Set an environment variable\n"));
        buf.write_str(anyos_std::i18n::t("    export   Export a variable\n"));
        buf.write_str(anyos_std::i18n::t("    unset    Remove a variable\n"));
        buf.write_str(anyos_std::i18n::t("    sh       Run a shell script\n"));
        buf.write_str(anyos_std::i18n::t("    true     Return success\n"));
        buf.write_str(anyos_std::i18n::t("    false    Return failure\n"));
        buf.write_str(anyos_std::i18n::t("    alias    Define or list aliases\n"));
        buf.write_str(anyos_std::i18n::t("    eval     Run the arguments\n"));
        buf.write_str(anyos_std::i18n::t("    uname    System identification\n"));
        buf.write_str(anyos_std::i18n::t("    profile  Manage profiles\n"));
        buf.write_str(anyos_std::i18n::t("    theme    Change the colour scheme\n"));
        buf.write_str(anyos_std::i18n::t("    opacity  Set the opacity (0-100)\n"));
        buf.write_str(anyos_std::i18n::t("    jobs     List background jobs\n"));
        buf.write_str(anyos_std::i18n::t("    fg       Bring a job to the foreground\n"));
        buf.write_str(anyos_std::i18n::t("    bg       Resume a stopped job\n"));
        buf.write_str(anyos_std::i18n::t("    exit     Quit the terminal\n"));
        buf.write_str("\n");
        buf.write_str(anyos_std::i18n::t("  Shortcuts:\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Z        Suspend the process\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Shift+T  New tab\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Shift+W  Close tab\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Shift+R  Rename tab\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Shift+F  Find\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+R        Search the history\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Tab      Next tab\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Shift+O  Split horizontally\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Shift+E  Split vertically\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Shift+X  Close pane\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Plus     Larger text\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Minus    Smaller text\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+0        Reset text size\n"));
        buf.write_str(anyos_std::i18n::t("    PageUp/Down   Scroll back\n"));
        buf.write_str(anyos_std::i18n::t("    Alt+Click     Open file\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+,        Settings\n"));
        buf.write_str(anyos_std::i18n::t("    Ctrl+Click    Open URL\n"));
        buf.write_str(anyos_std::i18n::t("    Double-click  Rename tab\n"));
        buf.write_str("\n");
        buf.write_str(anyos_std::i18n::t("  Tip: & runs a command in the background\n"));
        buf.write_str(anyos_std::i18n::t("  Tip: | connects commands: ls | cat\n"));
        buf.write_str(anyos_std::i18n::t("  Tip: > writes to a file: echo hello > file\n"));
    }

    pub(crate) fn cmd_alias(&mut self, args: &str, buf: &mut TerminalBuffer) {
        let args = args.trim();
        if args.is_empty() {
            // List all aliases
            buf.current_fg = COLOR_FG;
            if self.aliases.is_empty() {
                buf.write_str(anyos_std::i18n::t("No aliases defined.\n"));
            } else {
                for (name, val) in &self.aliases {
                    buf.write_str("alias ");
                    buf.write_str(name);
                    buf.write_str("='");
                    buf.write_str(val);
                    buf.write_str("'\n");
                }
            }
            return;
        }
        // alias name=value or alias name='value with spaces'
        if let Some(eq) = args.find('=') {
            let name = args[..eq].trim();
            let mut val = args[eq + 1..].trim();
            // Strip surrounding quotes
            if (val.starts_with('\'') && val.ends_with('\''))
                || (val.starts_with('"') && val.ends_with('"'))
            {
                val = &val[1..val.len() - 1];
            }
            if name.is_empty() {
                buf.current_fg = COLOR_FG;
                buf.write_str(anyos_std::i18n::t("alias: invalid name\n"));
                return;
            }
            // Update existing or add new
            if let Some(existing) = self.aliases.iter_mut().find(|(n, _)| n == name) {
                existing.1 = String::from(val);
            } else {
                self.aliases.push((String::from(name), String::from(val)));
            }
        } else {
            // Show value of specific alias
            if let Some((_, val)) = self.aliases.iter().find(|(n, _)| n == args) {
                buf.current_fg = COLOR_FG;
                buf.write_str("alias ");
                buf.write_str(args);
                buf.write_str("='");
                buf.write_str(val);
                buf.write_str("'\n");
            } else {
                buf.current_fg = COLOR_FG;
                buf.write_str("alias: '");
                buf.write_str(args);
                buf.write_str(anyos_std::i18n::t("' not found\n"));
            }
        }
    }

    pub(crate) fn cmd_unalias(&mut self, args: &str, buf: &mut TerminalBuffer) {
        let name = args.trim();
        if name.is_empty() {
            buf.current_fg = COLOR_FG;
            buf.write_str("usage: unalias <name>\n");
            return;
        }
        if name == "-a" {
            // Remove all aliases
            self.aliases.clear();
            return;
        }
        let before = self.aliases.len();
        self.aliases.retain(|(n, _)| n != name);
        if self.aliases.len() == before {
            buf.current_fg = COLOR_FG;
            buf.write_str("unalias: '");
            buf.write_str(name);
            buf.write_str(anyos_std::i18n::t("' not found\n"));
        }
    }

    pub(crate) fn cmd_set(&self, args: &str, buf: &mut TerminalBuffer) {
        let args = args.trim();
        if args.is_empty() {
            // List all variables
            let mut env_buf = [0u8; 4096];
            let total = anyos_std::env::list(&mut env_buf);
            let len = (total as usize).min(env_buf.len());
            let mut offset = 0;
            buf.current_fg = COLOR_FG;
            while offset < len {
                let end = env_buf[offset..len]
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(len - offset);
                if end == 0 {
                    break;
                }
                if let Ok(entry) = core::str::from_utf8(&env_buf[offset..offset + end]) {
                    buf.write_str(entry);
                    buf.write_char('\n');
                }
                offset += end + 1;
            }
            return;
        }
        if let Some(eq_pos) = args.find('=') {
            let key = &args[..eq_pos];
            let value = &args[eq_pos + 1..];
            if key.is_empty() {
                buf.current_fg = COLOR_FG;
                buf.write_str(anyos_std::i18n::t("set: invalid variable name\n"));
                return;
            }
            anyos_std::env::set(key, value);
        } else {
            // Show value of a single variable
            let mut val_buf = [0u8; 256];
            let len = anyos_std::env::get(args, &mut val_buf);
            buf.current_fg = COLOR_FG;
            if len != u32::MAX {
                let val = core::str::from_utf8(&val_buf[..len as usize]).unwrap_or("");
                buf.write_str(args);
                buf.write_char('=');
                buf.write_str(val);
                buf.write_char('\n');
            } else {
                buf.write_str("set: '");
                buf.write_str(args);
                buf.write_str(anyos_std::i18n::t("' not set\n"));
            }
        }
    }

    pub(crate) fn cmd_export(&self, args: &str, buf: &mut TerminalBuffer) {
        let args = args.trim();
        if args.is_empty() {
            // List all with "export" prefix
            let mut env_buf = [0u8; 4096];
            let total = anyos_std::env::list(&mut env_buf);
            let len = (total as usize).min(env_buf.len());
            let mut offset = 0;
            buf.current_fg = COLOR_FG;
            while offset < len {
                let end = env_buf[offset..len]
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(len - offset);
                if end == 0 {
                    break;
                }
                if let Ok(entry) = core::str::from_utf8(&env_buf[offset..offset + end]) {
                    buf.write_str("export ");
                    buf.write_str(entry);
                    buf.write_char('\n');
                }
                offset += end + 1;
            }
            return;
        }
        // Same as set — all env vars are "exported" (inherited by child processes)
        if let Some(eq_pos) = args.find('=') {
            let key = &args[..eq_pos];
            let value = &args[eq_pos + 1..];
            if !key.is_empty() {
                anyos_std::env::set(key, value);
            }
        } else {
            // Mark existing var as exported (no-op since all are exported)
            let mut val_buf = [0u8; 256];
            let len = anyos_std::env::get(args, &mut val_buf);
            if len == u32::MAX {
                anyos_std::env::set(args, "");
            }
        }
    }

    pub(crate) fn cmd_unset(&self, args: &str, buf: &mut TerminalBuffer) {
        let key = args.trim();
        if key.is_empty() {
            buf.current_fg = COLOR_FG;
            buf.write_str(anyos_std::i18n::t("Usage: unset VARIABLE\n"));
            return;
        }
        anyos_std::env::unset(key);
    }

    /// Programs inherit the folder of this process, which all tabs and panes
    /// share. Before each command it has to be the one that the prompt shows.
    /// If that folder is gone or closed, only `cd` and `exit` go on: anything
    /// else could work in the folder of another tab.
    pub(crate) fn enter_folder(&mut self, command: &str, buf: &mut TerminalBuffer) -> bool {
        anyos_std::env::set("PWD", &self.cwd);
        if fs::chdir(&self.cwd) == 0
            || matches!(command.split_whitespace().next(), Some("cd" | "exit"))
        {
            return true;
        }
        buf.current_fg = COLOR_FG;
        buf.write_str(&anyos_std::i18n::tf("Cannot open {}\n", &[&self.cwd]));
        self.status = 1;
        false
    }

    pub(crate) fn cmd_cd(&mut self, args: &str, buf: &mut TerminalBuffer) {
        let home = anyos_std::shell::home_folder();
        let target = match args.trim() {
            "" => home.as_str(),
            target => target,
        };
        if target == "/" {
            self.cwd = String::from("/");
            anyos_std::env::set("PWD", "/");
            fs::chdir("/");
            buf.cwd_title = Some(String::from("/ - /"));
            return;
        }

        // Resolve path relative to cwd
        let new_path = if target.starts_with('/') {
            String::from(target)
        } else if target == ".." {
            // Go up one level
            if self.cwd == "/" {
                return;
            }
            let trimmed = self.cwd.trim_end_matches('/');
            match trimmed.rfind('/') {
                Some(0) => String::from("/"),
                Some(pos) => String::from(&trimmed[..pos]),
                None => String::from("/"),
            }
        } else {
            if self.cwd == "/" {
                format!("/{}", target)
            } else {
                format!("{}/{}", self.cwd, target)
            }
        };

        // Verify directory exists via stat
        let mut stat_buf = [0u32; 7];
        let ret = fs::stat(&new_path, &mut stat_buf);
        if ret != 0 {
            buf.current_fg = COLOR_FG;
            buf.write_str("cd: ");
            buf.write_str(&new_path);
            buf.write_str(anyos_std::i18n::t(": No such directory\n"));
            self.status = 1;
            return;
        }
        // stat_buf[0] = type: 0=regular file, 1=directory
        if stat_buf[0] != 1 {
            buf.current_fg = COLOR_FG;
            buf.write_str("cd: ");
            buf.write_str(&new_path);
            buf.write_str(": Not a directory\n");
            self.status = 1;
            return;
        }

        self.cwd = new_path;
        anyos_std::env::set("PWD", &self.cwd);
        fs::chdir(&self.cwd);
        let short = self.cwd.rsplit('/').next().unwrap_or(&self.cwd);
        buf.cwd_title = Some(activity::caption(&format!("{} - {}", short, self.cwd)));
    }

    /// Execute `su`. If password is given as argument, authenticate immediately.
    /// Otherwise, return the target username so the caller can prompt for a password.
    pub(crate) fn cmd_su(&self, args: &str, buf: &mut TerminalBuffer) -> Option<String> {
        let parts: Vec<&str> = args.split_whitespace().collect();
        let username = if parts.is_empty() { "root" } else { parts[0] };

        if parts.len() > 1 {
            // Password given as argument — authenticate immediately
            let password = parts[1];
            Self::do_su(username, password, buf);
            None
        } else {
            // Need to prompt for password interactively
            buf.current_fg = COLOR_FG;
            buf.write_str("Password: ");
            Some(String::from(username))
        }
    }

    pub(crate) fn do_su(username: &str, password: &str, buf: &mut TerminalBuffer) {
        buf.current_fg = COLOR_FG;
        if process::authenticate(username, password) {
            anyos_std::env::set("USER", username);
            let uid = process::getuid();
            if uid == 0 {
                anyos_std::env::set("HOME", "/");
            } else {
                let home = format!("/Users/{}", username);
                anyos_std::env::set("HOME", &home);
            }
            buf.write_str(anyos_std::i18n::t("Switched to user '"));
            buf.write_str(username);
            buf.write_str("'.\n");
        } else {
            buf.write_str(anyos_std::i18n::t("su: authentication failed for '"));
            buf.write_str(username);
            buf.write_str("'\n");
        }
    }
}
