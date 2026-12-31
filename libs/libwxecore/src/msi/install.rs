use super::Package;
use alloc::format;
use anyos_std::{fs, println, process};
use core::sync::atomic::{AtomicU8, Ordering};
use libanyui_client as ui;

use super::transaction::*;
static ACTION: AtomicU8 = AtomicU8::new(0);

// Reuse the current position for sequential blocks within an extent.
fn reader(fd: u32) -> impl FnMut(usize, &mut [u8]) -> Option<()> {
    let mut position = 0;
    move |offset, mut buf| {
        if offset != position && fs::lseek64(fd, offset as i64, 0)? != offset as u64 {
            return None;
        }
        position = offset;
        while !buf.is_empty() {
            let n = fs::read(fd, buf) as usize;
            if n == 0 || n > buf.len() {
                return None;
            }
            buf = &mut buf[n..];
            position += n;
        }
        Some(())
    }
}

// The desktop already read the CFB header on this descriptor.
pub(crate) fn engine(fd: u32) -> &'static str {
    let size = fs::lseek64(fd, 0, fs::SEEK_END);
    if let Some(size) = size {
        if fs::lseek64(fd, 0, fs::SEEK_SET) == Some(0) && super::platform::is_x64(size as usize, reader(fd)) {
            return "Windows/System32/msiexec.exe";
        }
    }
    "Windows/SysWOW64/msiexec.exe"
}

pub fn verify(path: &str) -> Result<(), &'static str> {
    let size = check(path, 0).ok_or("Cannot stat MSI package.")?;
    let result = if size <= super::compound::MAX_INPUT {
        // Keep support for small LZX cabinets and exact file aliases.
        let input = read(path, super::compound::MAX_INPUT).ok_or("Cannot read MSI package.")?;
        super::verify_payload(&input)
    } else {
        let fd = fs::open(path, 0);
        if fd == u32::MAX {
            return Err("Cannot open MSI package.");
        }
        let mut read = reader(fd);
        let result = super::stream::stage(size, &mut read, usize::MAX, |_| Some(())).map(|payload| {
            if let Some(plan) = super::stream::destinations(&payload) {
                println!("MSI default file plan: {} active destinations.", plan.len());
            } else {
                println!("MSI default file plan unavailable.");
            }
            (payload.files.len(), payload.bytes, payload.hashes)
        });
        fs::close(fd);
        result
    };
    let (files, bytes, hashes) = result
        .ok_or("Embedded cabinet is unsupported or failed payload validation.")?;
    println!(
        "MSI payload verified: {} files, {} bytes, {} file hashes. No actions run.",
        files, bytes, hashes
    );
    Ok(())
}

pub fn inspect(path: &str) -> Result<(), &'static str> {
    let (path, properties) = path.split_once(" -- ").unwrap_or((path, ""));
    // Reading tables must not materialize the embedded media. Hold the same
    // file handle for every sector and reject short reads after a seek.
    let size = check(path, 0).ok_or("Cannot stat MSI package.")?;
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err("Cannot open MSI package.");
    }
    let db = super::compound::decode_metadata(size, reader(fd));
    fs::close(fd);
    let db = db.ok_or("Cannot read MSI database tables.")?;
    println!("MSI metadata only. {} bytes in package. Embedded files have not been verified.", size);
    for name in ["File", "Media", "ServiceInstall", "DuplicateFile", "CustomAction", "InstallExecuteSequence"] {
        if let Some(rows) = super::table_rows(&db, name) {
            println!("Table {}: {} rows", name, rows);
        }
    }
    super::preview_tables(&db, properties, |p| {
        println!("MSI preview only. No actions run. VersionNT=603, VersionNT64=603.");
        println!(
            "{} execute sequence rows, {} custom action definitions",
            p.actions, p.custom_actions
        );
        let selected = p.features.iter().filter(|(_, v)| *v == Some(true)).count();
        let unknown = p.features.iter().filter(|(_, v)| v.is_none()).count();
        println!(
            "MSI features: {} selected, {} unresolved, {} total",
            selected,
            unknown,
            p.features.len()
        );
        for (name, condition) in p.components {
            println!(
                "Component {} condition: {}",
                name,
                match condition {
                    Some(true) => "true",
                    Some(false) => "false",
                    None => "undetermined",
                }
            );
        }
    })
    .ok_or("Cannot inspect the installation sequence in this MSI.")
}

pub fn run(drive: &str, path: &str, remove: bool, desktop: bool) -> Result<(), &'static str> {
    let input = read(path, super::compound::MAX_INPUT).ok_or(UNSUPPORTED)?;
    let Package {
        name,
        directory,
        mut files,
        folders,
        ..
    } = super::parse(&input).ok_or(UNSUPPORTED)?;
    let base = format!("{drive}/Program Files (x86)");
    let dir = format!("{base}/{directory}");
    if dir.len() + 56 > 255 || check(drive, 1).is_none() || check(&base, 1).is_none() {
        return Err(IO);
    }
    files.push((
        RECEIPT.into(),
        libtls::crypto::sha256::sha256(&input).to_vec(),
    ));
    let action = if remove { "Remove" } else { "Install" };
    println!("WXE MSI: {} {} in {}", action, name, dir);
    if !desktop {
        transaction_with_publish(
            &dir,
            &files,
            &folders,
            remove,
            |i| {
                println!("WXE MSI: {} / {}", i + 1, files.len());
                true
            },
            || true,
        )?;
        println!("WXE MSI: completed");
        return Ok(());
    }
    if !ui::init() {
        return Err("Cannot open the Windows Installer window.");
    }
    let win = ui::Window::new("Windows Installer", -1, -1, 468, 210);
    let title = ui::Label::new(&name);
    title.set_position(24, 22);
    title.set_size(420, 26);
    title.set_font_size(18);
    win.add(&title);
    let message = ui::Label::new(&format!(
        "{} {} files in {}",
        action,
        files.len() - 1,
        directory
    ));
    message.set_position(24, 62);
    message.set_size(420, 22);
    win.add(&message);
    let bar = ui::ProgressBar::new(0);
    bar.set_position(24, 112);
    bar.set_size(420, 10);
    win.add(&bar);
    let start = ui::Button::new(action);
    start.set_position(330, 151);
    start.set_size(114, 34);
    win.add(&start);
    let cancel = ui::Button::new("Cancel");
    cancel.set_position(204, 151);
    cancel.set_size(114, 34);
    win.add(&cancel);
    ACTION.store(0, Ordering::Release);
    start.on_click(|_| ACTION.store(1, Ordering::Release));
    cancel.on_click(|_| ACTION.store(2, Ordering::Release));
    win.on_close(|_| ACTION.store(2, Ordering::Release));
    while ACTION.load(Ordering::Acquire) == 0 {
        ui::run_once();
        process::sleep(12);
    }
    if ACTION.load(Ordering::Acquire) != 1 {
        return Ok(());
    }
    start.set_enabled(false);
    let result = transaction_with_publish(
        &dir,
        &files,
        &folders,
        remove,
        |i| {
            bar.set_state((100 * i / files.len()) as u32);
            message.set_text(if i + 1 == files.len() {
                "Finishing…"
            } else {
                &files[i].0
            });
            ui::run_once();
            ACTION.load(Ordering::Acquire) == 1
        },
        || true,
    );
    if result == Err(CANCEL) {
        return Ok(());
    }
    result?;
    println!("WXE MSI: completed");
    bar.set_state(100);
    message.set_text(if remove {
        "Application removed."
    } else {
        "Installation complete."
    });
    cancel.set_text("Close");
    while ACTION.load(Ordering::Acquire) == 1 {
        ui::run_once();
        process::sleep(12);
    }
    Ok(())
}
