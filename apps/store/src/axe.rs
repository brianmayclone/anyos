//! Inspect untrusted local APKs separately from the fixed system test activity.
use alloc::format;
use anyos_std::process;
use libanyui_client::{FileDialog, MessageBox, MessageBoxType};

pub fn inspect() {
    let Some(path) = FileDialog::open_file() else {
        return;
    };
    let report = libaxe::inspect_file(&path);
    let summary = report.as_deref().unwrap_or_else(|e| *e);
    MessageBox::show(
        MessageBoxType::Info,
        &format!("AXE (experimental)\n{summary}\nSignature unverified. APK installation and launch unavailable."),
        None,
    );
}

pub fn play() {
    let tid = process::spawn("/System/bin/axe", "axe play");
    if tid == 0 || tid == u32::MAX {
        MessageBox::show(MessageBoxType::Alert, "AXE could not start Orbit.", None);
    } else {
        process::detach(tid);
    }
}
