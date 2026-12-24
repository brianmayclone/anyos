//! Puts the app of the open project beside the other apps of this computer.
//! Settings > Apps removes it again.
use alloc::{format, string::String};
use anyos_std::{
    fs,
    i18n::{t, tf},
    process,
};
use libanyui_client::{MessageBox, MessageBoxType};

use super::{app_project, commands};
use crate::{app, ui::confirm_dialog, util::path};

const APPS: &str = "/Applications";
/// Mode 0755 as the kernel stores it, the same as in bin/mxe/src/install.rs.
const PROGRAM: u16 = 0xF311;

/// Asks and then builds and installs.
pub fn request() {
    let s = app();
    let project = s.current_project.as_ref();
    let Some((root, name)) = project.and_then(|p| Some((p.root.clone(), p.app.clone()?))) else {
        return notice(t("Only an app in Rust can be installed so far. Open its project, or create one with the template for apps."));
    };
    let target = place(&name);
    let old = path::exists(&target);
    if old && id(&target).is_none_or(|old| Some(old) != id(&root)) {
        let text = "Another app is already called {}. Choose another name for yours: NAME in the Makefile, name and exec in Info.conf.";
        return notice(&tf(text, &[&name.as_str()]));
    }
    let question = if old { "Replace the installed {}?" } else { "Install {}?" };
    let detail = t("After the build it is with the other apps.");
    confirm_dialog::ask(t("Install App"), &tf(question, &[&name.as_str()]), detail, t("Install"), move || {
        if commands::offer_missing_tools() {
            return;
        }
        app().install_after_build = Some((root.clone(), name.clone()));
        if !commands::build_step() {
            build_finished(false);
        }
    });
}

/// Goes on after the build that `request` started.
pub fn build_finished(good: bool) {
    let Some((root, name)) = app().install_after_build.take() else { return };
    if !good {
        return app().status.set_analysis_status(t("The build failed, so nothing was installed"));
    }
    let target = place(&name);
    match install(&app_project::bundle(&root, &name), &target) {
        Ok(()) => {
            app().status.set_analysis_status(&tf("{} is installed", &[&name.as_str()]));
            notice(&tf("{} is installed. You find it with the other apps, and Settings removes it again.", &[&name.as_str()]));
        }
        Err(reason) => {
            app().status.set_analysis_status(t("The app was not installed"));
            MessageBox::show(MessageBoxType::Warning, t(reason), Some(t("OK")));
        }
    }
}

fn notice(text: &str) {
    MessageBox::show(MessageBoxType::Info, text, Some(t("OK")));
}

fn place(name: &str) -> String {
    format!("{APPS}/{name}.app")
}

/// What tells an app from another one with the same name.
fn id(folder: &str) -> Option<String> {
    let info = fs::read_to_string(&format!("{folder}/Info.conf")).ok()?;
    let id = info.lines().find_map(|l| l.trim().strip_prefix("id="))?.trim();
    (!id.is_empty()).then(|| String::from(id))
}

/// The new app is complete before the old one goes.
fn install(from: &str, to: &str) -> Result<(), &'static str> {
    let new = format!("{APPS}/.anycode-{}", process::getpid());
    let old = format!("{new}-old");
    // Left over if anyOS Studio was ended in the middle.
    fs::remove_tree(&new);
    if fs::mkdir(&new) != 0 {
        return Err("This account may not change the apps of this computer.");
    }
    if !copy(from, &new, 0) {
        fs::remove_tree(&new);
        return Err("The app could not be copied. The disk may be full.");
    }
    let replaced = path::exists(to);
    let moved = (!replaced || fs::rename(to, &old) == 0) && {
        let done = fs::rename(&new, to) == 0;
        if !done && replaced {
            fs::rename(&old, to);
        }
        done
    };
    if !moved {
        fs::remove_tree(&new);
        return Err("The old app could not be replaced. Quit it and try again.");
    }
    if replaced {
        fs::remove_tree(&old);
    }
    Ok(())
}

/// Copies what is in a folder. Links are left out.
fn copy(from: &str, to: &str, depth: u32) -> bool {
    let Ok(entries) = fs::read_dir(from) else { return false };
    depth < 16
        && entries.into_iter().filter(|e| e.name != "." && e.name != ".." && !e.is_symlink).all(|entry| {
            let (from, to) = (format!("{from}/{}", entry.name), format!("{to}/{}", entry.name));
            if entry.file_type == 1 {
                return fs::mkdir(&to) == 0 && copy(&from, &to, depth + 1);
            }
            let Ok(data) = fs::read_to_vec(&from) else { return false };
            // A path without an ending is the program.
            fs::write_bytes(&to, &data).is_ok() && (entry.name.contains('.') || fs::chmod(&to, PROGRAM) == 0)
        })
}
