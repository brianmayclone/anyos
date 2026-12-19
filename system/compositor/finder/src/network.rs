//! Finder SMB guest connections. The kernel publishes a global mount, so
//! consent and the absence of private credentials are essential.
use super::{app, end_edit, open_directory, read_entries, ui, unc::Share, FileEntry, Widget};
use anyos_std::{format, fs, net, process::Thread, sys, vec, Box, String, Vec};
use core::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};

type Outcome = Result<Connected, &'static str>;
enum Connected {
    Directory(String, Vec<FileEntry>),
    Referral(Share, Vec<String>),
}
struct Job {
    share: Share,
    seen: Vec<String>,
}
static REQUEST: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());
static RESPONSE: AtomicPtr<Outcome> = AtomicPtr::new(ptr::null_mut());

fn worker() {
    // A single UI-owned thread handle gates this pair of ownership transfers.
    let p = REQUEST.swap(ptr::null_mut(), Ordering::Acquire);
    if p.is_null() {
        return;
    }
    let job = unsafe { Box::from_raw(p) };
    let result = connect(*job);
    RESPONSE.store(Box::into_raw(Box::new(result)), Ordering::Release);
}

fn connect(job: Job) -> Outcome {
    let Job { share, mut seen } = job;
    let mut ip = [0; 4];
    if let Ok(addr) = share.host.parse::<core::net::Ipv4Addr>() {
        ip = addr.octets()
    } else if net::dns(&share.host, &mut ip) != 0 {
        return Err("The file server could not be found.");
    }
    let device = format!("//{}.{}.{}.{}/{}", ip[0], ip[1], ip[2], ip[3], share.share);
    let mut random = [0; 4];
    if !sys::random_strong(&mut random) {
        return Err("Cannot allocate a network location.");
    }
    // Never adopt a pre-existing directory or another process's mount.
    let root = format!(
        "/Volumes/{}-{:08x}",
        share.share,
        u32::from_ne_bytes(random)
    );
    let path = format!("{root}{}", share.suffix);
    if device.len() > 255 || path.len() > 255 || root.len() > 64 {
        return Err("The path is too long for Finder.");
    }
    if fs::mount(&root, &device, 5) == 0 {
        if let Some(entries) = read_entries(&path) {
            return Ok(Connected::Directory(path, entries));
        }
        if fs::umount(&root) != 0 {
            return Err("Could not open the folder. Unmount the share from the sidebar.");
        }
    }
    let request = share.request();
    seen.push(request.to_ascii_lowercase());
    if seen.len() >= 5 {
        return Err("Too many DFS redirects.");
    }
    let mut response = vec![0; 65536];
    if let Some(n) = net::smb_dfs(ip, &request, &mut response) {
        if let Some(targets) = share.referrals(&response[..n]) {
            for target in targets {
                if !seen.contains(&target.request().to_ascii_lowercase()) {
                    return Ok(Connected::Referral(target, seen));
                }
            }
        }
    }
    Err("Cannot open this folder. Check the path and guest access.\nSigned or authenticated SMB shares are not supported yet.")
}

fn alert(text: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Alert, text, None)
}

pub fn open(text: &str) {
    let Some(share) = Share::parse(text) else {
        alert(r"Enter a path such as \\server\share\folder without credentials.");
        return;
    };
    end_edit();
    confirm(share, Vec::new());
}

fn confirm(share: Share, seen: Vec<String>) {
    let tc = ui::theme::colors();
    let title = if seen.is_empty() {
        "Connect to server"
    } else {
        "Follow DFS referral?"
    };
    let win = ui::Window::new_with_flags(
        title,
        -1,
        -1,
        488,
        194,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    win.set_color(tc.window_bg);
    let endpoint = format!("\\\\{}\\{}", share.host, share.share);
    let mut y = 20;
    for (text, size) in [
        (endpoint.as_str(), 15),
        ("Guest connections are unsigned and unencrypted.", 13),
        (
            "Mounted shares are visible to all users on this computer.",
            13,
        ),
    ] {
        let label = ui::Label::new(text);
        label.set_position(20, y);
        label.set_size(448, 24);
        label.set_font_size(size);
        label.set_text_color(tc.text);
        win.add(&label);
        y += if size == 15 { 40 } else { 24 };
    }
    let cancel = ui::Button::new("Cancel");
    cancel.set_position(206, 140);
    cancel.set_size(98, 32);
    cancel.on_click(move |_| win.destroy());
    win.add(&cancel);
    let button = ui::Button::new("Connect as Guest");
    button.set_position(312, 140);
    button.set_size(156, 32);
    button.set_color(tc.accent);
    button.on_click(move |_| {
        win.destroy();
        if app().network_task.is_some() {
            alert("A connection is already in progress.");
            return;
        }
        let request = Box::new(Job {
            share: share.clone(),
            seen: seen.clone(),
        });
        REQUEST.store(Box::into_raw(request), Ordering::Release);
        match Thread::spawn_with_stack(worker, 256 * 1024, "Finder SMB") {
            Ok(thread) => {
                app().network_task = Some(thread);
                app().sb_items_label.set_text("Connecting…");
            }
            Err(_) => {
                let p = REQUEST.swap(ptr::null_mut(), Ordering::Acquire);
                if !p.is_null() {
                    drop(unsafe { Box::from_raw(p) })
                }
                alert("Cannot start the connection.");
            }
        }
    });
    win.add(&button);
    win.on_key_down(move |k| {
        if k.keycode == ui::KEY_ESCAPE {
            win.destroy()
        }
    });
}

pub fn poll() {
    let p = RESPONSE.swap(ptr::null_mut(), Ordering::Acquire);
    if p.is_null() {
        return;
    }
    drop(app().network_task.take());
    let result = unsafe { Box::from_raw(p) };
    let count = app().entries.len();
    app().sb_items_label.set_text(&format!("{count} items"));
    match *result {
        Ok(Connected::Directory(path, entries)) => open_directory(&path, entries),
        Ok(Connected::Referral(target, seen)) => confirm(target, seen),
        Err(message) => alert(message),
    }
}
