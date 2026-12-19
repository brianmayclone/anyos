//! Signed private SMB mounts and explicitly approved public guest shares.
//! Referrals always open an empty form. No credentials follow a redirect.
use super::{app, end_edit, open_directory, read_entries, ui, unc::Share, FileEntry, Widget};
use anyos_std::{format, fs, net, process::Thread, sys, vec, Box, String, Vec};
use core::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use zeroize::Zeroizing;

type Outcome = Result<Connected, &'static str>;
enum Connected {
    Directory(String, String, Share, Vec<FileEntry>),
    Referral(Share, Vec<String>),
}
struct Login {
    account: String,
    password: Zeroizing<String>,
}
struct Job {
    login: Option<Login>,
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
    let Job {
        share,
        mut seen,
        login,
    } = job;
    let mut ip = [0; 4];
    if let Ok(addr) = share.host.parse::<core::net::Ipv4Addr>() {
        ip = addr.octets()
    } else if net::dns(&share.host, &mut ip) != 0 {
        return Err("The file server could not be found.");
    }
    let device = format!("//{}.{}.{}.{}/{}", ip[0], ip[1], ip[2], ip[3], share.share);
    let mut random = [0; 8];
    if !sys::random_strong(&mut random) {
        return Err("Cannot allocate a network location.");
    }
    let nonce = u64::from_le_bytes(random);
    let root = if login.is_some() {
        format!(
            "/Volumes/SMB-private-{}-{nonce:016x}",
            anyos_std::process::getuid()
        )
    } else {
        format!("/Volumes/{}-{:08x}", share.share, nonce as u32)
    };
    let path = format!("{root}{}", share.suffix);
    if device.len() > 255 || path.len() > 255 || root.len() > 64 {
        return Err("The path is too long for Finder.");
    }
    let private = login.is_some();
    let mounted = if let Some(login) = login {
        let mut req = Zeroizing::new(Vec::with_capacity(4096));
        req.extend_from_slice(&random);
        req.extend_from_slice(&ip);
        for field in [&share.host, &share.share, &login.account] {
            req.extend_from_slice(field.as_bytes());
            req.push(0);
        }
        req.extend_from_slice(login.password.as_bytes());
        fs::mount_private_smb(&req) == 0
    } else {
        fs::mount(&root, &device, 5) == 0
    };
    if mounted {
        if let Some(entries) = read_entries(&path) {
            return Ok(Connected::Directory(root, path, share, entries));
        }
        if fs::umount(&root) != 0 {
            return Err("Could not open the folder. Unmount the share from the sidebar.");
        }
    }
    if private {
        return Err("Cannot open a signed share. Check the account, folder and server. No guest retry was made.");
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
    Err("Cannot open this folder. Check the path and guest access.\nFor a private share, use your server account.")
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
        304,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    win.set_color(tc.window_bg);
    let label = |text: &str, y: i32, size: u32| {
        let l = ui::Label::new(text);
        l.set_position(20, y);
        l.set_size(448, size + 10);
        l.set_font_size(size);
        l.set_text_color(tc.text);
        win.add(&l);
    };
    let endpoint = format!(r"\\{}\{}", share.host, share.share);
    let field = |hint: &str, y: i32| {
        let f = ui::TextField::new();
        f.set_position(20, y);
        f.set_size(448, 34);
        f.set_placeholder(hint);
        win.add(&f);
        f
    };
    label(&endpoint, 14, 15);
    label(
        "Your account uses SMB signing. File data is not encrypted.",
        43,
        13,
    );
    let account = field(r"Username or DOMAIN\username", 76);
    let password = field("Password", 120);
    password.set_password_mode(true);
    label(
        "Guest access is unsigned and visible to all local users.",
        183,
        13,
    );
    let cancel = ui::Button::new("Cancel");
    cancel.set_position(242, 244);
    cancel.set_size(98, 34);
    cancel.on_click(move |_| {
        password.set_text("");
        win.destroy()
    });
    win.add(&cancel);
    let guest = ui::Button::new("Connect as Guest");
    guest.set_position(20, 244);
    guest.set_size(154, 34);
    let target = share.clone();
    let hops = seen.clone();
    guest.on_click(move |_| {
        let mut check = Zeroizing::new([0u8; 8]);
        if password.get_text(&mut check[..]) > 0 || account.get_text(&mut check[..]) > 0 {
            alert("Clear the account and password fields to use guest access.");
            return;
        }
        win.destroy();
        begin(Job {
            share: target.clone(),
            seen: hops.clone(),
            login: None,
        });
    });
    win.add(&guest);
    let button = ui::Button::new("Connect");
    button.set_position(348, 244);
    button.set_size(120, 34);
    button.set_color(tc.accent);
    let submit = move || {
        let mut username = [0u8; 514];
        let mut secret = Zeroizing::new([0u8; 1026]);
        let n = account.get_text(&mut username) as usize;
        let m = password.get_text(&mut secret[..]) as usize;
        if !(1..=512).contains(&n) || !(1..=1024).contains(&m) {
            alert("Enter an account and password.");
            return;
        }
        let (Ok(name), Ok(pass)) = (
            core::str::from_utf8(&username[..n]),
            core::str::from_utf8(&secret[..m]),
        ) else {
            return;
        };
        let login = Login {
            account: String::from(name),
            password: Zeroizing::new(String::from(pass)),
        };
        password.set_text("");
        win.destroy();
        begin(Job {
            share: share.clone(),
            seen: seen.clone(),
            login: Some(login),
        });
    };
    let enter = submit.clone();
    button.on_click(move |_| submit());
    password.on_submit(move |_| enter());
    win.add(&button);
    account.on_submit(move |_| password.focus());
    account.focus();
    win.on_key_down(move |k| {
        if k.keycode == ui::KEY_ESCAPE {
            password.set_text("");
            win.destroy()
        }
    });
}
fn begin(job: Job) {
    if app().network_task.is_some() {
        alert("A connection is already in progress.");
        return;
    }
    let request = Box::new(job);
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
        Ok(Connected::Directory(root, path, share, entries)) => {
            app().share_names.push((root, share.host, share.share));
            super::rebuild_sidebar();
            open_directory(&path, entries);
        }
        Ok(Connected::Referral(target, seen)) => confirm(target, seen),
        Err(message) => alert(message),
    }
}
