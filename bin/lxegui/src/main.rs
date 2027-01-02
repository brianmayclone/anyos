//! Each launch owns its listener and all loopback X11 connections.
//! Toolkits may open a second connection in addition to the application's.
#![no_std]
#![no_main]

use anyos_std::{net, process, sys};
use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as ui;
use liblxecore::{homes::administrator::explanation, config::LxeConfig, daemon};

use libvirpipe as virpipe;
mod transport;
mod x11;
anyos_std::entry!(main);

struct Socket(u32);
impl Socket {
    fn accept_local(&self) -> Option<Socket> {
        if transport::is_local(self.0) {
            return transport::accept(self.0).map(Socket).filter(Self::is_welcome);
        }
        let (id, ip, _) = net::tcp_accept_nowait(self.0);
        if id == u32::MAX {
            return None;
        }
        let socket = Socket(id);
        (ip == [127, 0, 0, 1]).then_some(socket).filter(Self::is_welcome)
    }

    fn is_welcome(&self) -> bool {
        let same = transport::is_same_user(self.0);
        if !same {
            anyos_std::println!("lxegui: refused a connection of another user");
        }
        same
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        transport::close(self.0);
    }
}

struct Client {
    tid: u32,
    exit: Option<u32>,
}

impl Client {
    // try_waitpid consumes an exit status. Store it exactly once so a
    // console-only launch can report success or request a restart.
    fn exited(&mut self) -> bool {
        if self.exit.is_none() {
            match process::try_waitpid(self.tid) {
                process::STILL_RUNNING | process::STOPPED => return false,
                status => self.exit = Some(status),
            }
        }
        true
    }
}

/// In a process of its own: the start of a browser can take a while, and the
/// display must go on.
fn open_page(address: &str) -> bool {
    // A program must not fill the screen with windows.
    static LAST: AtomicU32 = AtomicU32::new(0);
    let now = sys::uptime_ms().max(1);
    let last = LAST.load(Ordering::Relaxed);
    if last != 0 && now.wrapping_sub(last) < 1000 {
        return false;
    }
    LAST.store(now, Ordering::Relaxed);
    let tid = process::spawn("/System/bin/open", &alloc::format!("open --address {address}"));
    tid != u32::MAX && process::detach(tid)
}

/// Whether a card draws for the Vulkan library of anyOS, and Mesa can translate
/// OpenGL to it. Without a card Mesa's own renderer needs fewer steps.
/// A program may be of 32 bits or start one, so that side needs the library too.
fn opengl_through_vulkan(rootfs: &str) -> bool {
    let exists = |path: &str| anyos_std::fs::stat(&alloc::format!("{rootfs}{path}"), &mut [0; 7]) == 0;
    const LIBRARIES: &str = "/usr/local/share/vulkan/icd.d";
    let wide = exists("/usr/lib/x86_64-linux-gnu/dri/zink_dri.so") && exists(&alloc::format!("{LIBRARIES}/anyos.x86_64.json"));
    let narrow = !exists("/usr/lib/i386-linux-gnu/dri") ||
        (exists("/usr/lib/i386-linux-gnu/dri/zink_dri.so") && exists(&alloc::format!("{LIBRARIES}/anyos.i686.json")));
    wide && narrow && exists("/usr/local/bin/lxe-tray-session") && libgpu::card_with_vulkan()
}

fn launch(args: &str) -> Result<(), &'static str> {
    let (mode, args) = args.split_once(' ')
        .filter(|(mode, _)| matches!(*mode, "--virgl" | "--indirect" | "--software"))
        .map_or(("", args), |(mode, rest)| (mode, rest.trim_start()));
    if !args.starts_with('/') || !ui::init() {
        return Err("expected an absolute Linux path and a running desktop");
    }
    use anyos_std::i18n::{self, t};
    i18n::init();
    let mut config = LxeConfig::launch_paths();
    let mut wait_window = None;
    let lease = daemon::acquire_gui(&mut config, |preparing| {
        use ui::Widget;
        wait_window.get_or_insert_with(|| {
            let win = ui::Window::new(t("Linux application"), -1, -1, 396, 120);
            let label = ui::Label::new(if preparing { t("Your Linux folder is being prepared once.") } else { t("The Linux environment is being updated.") });
            label.set_position(16, 12);
            label.set_size(364, 22);
            win.add(&label);
            let next = ui::Label::new(if preparing { t("Your app will open afterwards.") } else { t("Your app will open when the update finishes.") });
            next.set_position(16, 36);
            next.set_size(364, 22);
            win.add(&next);
            let cancel = ui::Button::new(t("Cancel launch"));
            cancel.set_position(242, 74);
            cancel.set_size(138, 30);
            cancel.on_click(|_| ui::quit());
            win.add(&cancel);
            win.on_close(|_| ui::quit());
            win
        });
        ui::run_once()
    });
    if let Some(win) = wait_window {
        win.destroy();
    }
    let lease = match lease {
        Ok(lease) => lease,
        Err(message) if message == "launch cancelled" => return Ok(()),
        Err(message) => {
            let Some(text) = explanation(&message) else { return Err("lxed unavailable") };
            ui::MessageBox::show(ui::MessageBoxType::Warning, t(text), Some(t("OK")));
            return Err(text);
        }
    };
    let display = 10 + process::getpid() % 4096;
    // Keep normal Mesa/Vulkan discovery on physical cards. Only select
    // virpipe when the native anyOS driver offers an isolated VirGL context
    // and the Linux root actually has the Gallium DRI module.
    // A card with a driver of ours is better than either. Its buffers need
    // a local socket.
    const NETWORK: u32 = 1 << 1;
    let offline = process::get_capabilities() & NETWORK == 0;
    let card = mode.is_empty() && net::open_render_node().map(|fd| {
        anyos_std::fs::close(fd);
    }).is_ok();
    let local = if card || offline { transport::listen(&config.rootfs, display).map(Socket) } else { None };
    if offline && local.is_none() {
        return Err("local display unavailable");
    }
    let direct = card && local.is_some();
    let mesa = match mode {
        _ if direct => None,
        "--virgl" => Some(virpipe::Server::new()?),
        "" if libsyscall::gpu_3d_isolated() && anyos_std::fs::stat(
            &alloc::format!("{}/usr/lib/x86_64-linux-gnu/dri/swrast_dri.so", config.rootfs),
            &mut [0; 7]) == 0 => virpipe::Server::new().ok(),
        _ => None,
    };
    let via_card = mode.is_empty() && !direct && mesa.is_none() && opengl_through_vulkan(&config.rootfs);
    let render = match mode {
        "--software" => "LIBGL_ALWAYS_SOFTWARE=1 ",
        "--indirect" => "LIBGL_ALWAYS_INDIRECT=1 ",
        _ if mesa.is_some() => "GALLIUM_DRIVER=virpipe ",
        "" if via_card => "LXE_TRY_ZINK=1 ",
        _ => "",
    };
    let program = args.strip_prefix("/usr/local/bin/lxe-user ").unwrap_or(args)
        .split_ascii_whitespace().next().unwrap_or("");
    // Debian puts games and their helper programs outside the default
    // shell PATH. Keep existing precedence and allow long argv as before.
    let mut cmd = alloc::format!("DISPLAY={}:{} {}", if local.is_some() { "" } else { "127.0.0.1" }, display, render);
    if via_card {
        let generation = libgpu::card_generation();
        if generation != 0 {
            cmd.push_str(&alloc::format!("LXE_ZINK_SERVICE={generation} "));
        }
    }
    const GAME_PATH: &str = "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/games ";
    if program.starts_with("/usr/games/") {
        cmd.push_str(GAME_PATH);
    }
    // Older GDK versions dereference a missing modifier map on the
    // first XI2 key event without XKB. Keep their core input backend
    // until XKB is available. GTK 4 continues to use XI2.
    //
    // The display cannot blend pictures. GTK 3 would fetch the pixels below
    // each one, blend and send them back. So it draws a frame in its own
    // memory and only sends the result.
    cmd.push_str("GDK_CORE_DEVICE_EVENTS=1 GDK_RENDERING=image ");
    // Since version 23.3 Mesa refuses Zink on a display without DRI3, and then the
    // processor draws instead of the card. Older versions do not know the variable.
    cmd.push_str("LIBGL_KOPPER_DRI2=1 ");
    // lxe-user already starts the session helper after dropping privileges.
    // Other launches need only its GL check, without the desktop helpers.
    if via_card && !args.starts_with("/usr/local/bin/lxe-user ") {
        cmd.push_str("LXE_GL_ONLY=1 /usr/local/bin/lxe-tray-session ");
    }
    cmd.push_str(args);
    if cmd.len() >= process::ARGS_MAX {
        return Err("argument list too long");
    }
    if mesa.is_some() {
        anyos_std::println!("lxe gui: Mesa virpipe on isolated VirGL context");
    }
    let listener = match local {
        Some(listener) => listener,
        None => match net::tcp_listen((6000 + display) as u16, 8) {
            u32::MAX => return Err("display unavailable"),
            listener => Socket(listener),
        },
    };
    anyos_std::user_dirs::ensure(); // The home folder leads to them.
    let path = alloc::format!("{}/usr/bin/env", config.rootfs);
    liblxecore::running::clear(&config, display.into());
    let tid = process::lxe_spawn(&path, &cmd);
    if tid == u32::MAX {
        return Err("cannot launch /usr/bin/env, run lxe init first");
    }
    let _ = daemon::track_process(tid);
    let mut client = Client { tid, exit: None };
    let name = liblxecore::application_name(&config, program);
    let application = name.as_deref().unwrap_or_else(|| {
        program.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("Linux")
    });
    let screen = alloc::format!("{}:{}", if transport::is_local(listener.0) { "" } else { "127.0.0.1" }, display);
    liblxecore::running::announce(&config, program, &screen);
    let result = x11::serve(listener, direct, mesa, &mut client, application, program);
    liblxecore::running::forget(&config, program, &screen);
    let code = client.exit.unwrap_or_else(|| {
        if let Err(message) = &result {
            let code = process::try_waitpid(tid);
            if !matches!(code, process::STILL_RUNNING | process::STOPPED) {
                return code;
            }
            // The forced exit status below cannot describe the display error.
            anyos_std::println!("lxe gui: display server failed ({})", message);
            process::kill(tid);
        }
        process::waitpid(tid)
    });
    daemon::untrack_process(tid);
    lease.release();
    // A toolkit can request a restart before mapping any window.
    // Preserve the child's actual status for its launcher.
    if code != 0 && code != u32::MAX {
        process::exit(code);
    }
    result?;
    if code != 0 {
        anyos_std::println!("lxe gui: Linux client exited with {}", code);
        return Err("client did not exit successfully");
    }
    Ok(())
}

fn main() {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    if let Err(message) = launch(process::args(&mut buf)) {
        anyos_std::println!("lxe gui: {}", message);
        process::exit(1);
    }
}
