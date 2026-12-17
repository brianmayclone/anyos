//! Each launch owns its listener and all loopback X11 connections.
//! Toolkits may open a second connection in addition to the application's.
#![no_std]
#![no_main]

use anyos_std::{net, process, sys};
use libanyui_client as ui;
use liblxecore::{config::LxeConfig, daemon};

mod virpipe;
mod x11;
anyos_std::entry!(main);

struct Socket(u32);
impl Socket {
    fn accept_local(&self) -> Option<Socket> {
        let (id, ip, _) = net::tcp_accept_nowait(self.0);
        if id == u32::MAX {
            return None;
        }
        let socket = Socket(id);
        (ip == [127, 0, 0, 1]).then_some(socket)
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        net::tcp_close(self.0);
    }
}

struct Client {
    tid: u32,
    exit: Option<u32>,
}

fn accept(listener: &Socket, client: &mut Client) -> Result<Socket, &'static str> {
    let start = sys::uptime_ms();
    // Java and browser-based apps may initialize their runtime before XOpenDisplay.
    while sys::uptime_ms().wrapping_sub(start) < 120_000 {
        if let Some(socket) = listener.accept_local() {
            return Ok(socket);
        }
        let code = process::try_waitpid(client.tid);
        if code != process::STILL_RUNNING {
            client.exit = Some(code);
            return Err("client exited before connecting");
        }
        process::sleep(10);
    }
    Err("timed out waiting for the local X11 client")
}

fn launch(args: &str) -> Result<(), &'static str> {
    let (mode, args) = args.split_once(' ')
        .filter(|(mode, _)| matches!(*mode, "--virgl" | "--indirect" | "--software"))
        .map_or(("", args), |(mode, rest)| (mode, rest.trim_start()));
    if !args.starts_with('/') || !ui::init() {
        return Err("expected an absolute Linux path and a running desktop");
    }
    let mut config = LxeConfig::load();
    let lease = daemon::acquire_run(&mut config, "gui").map_err(|_| "lxed unavailable")?;
    let display = 10 + process::getpid() % 4096;
    // Keep normal Mesa/Vulkan discovery on physical cards. Only select
    // virpipe when the native anyOS driver offers an isolated VirGL context
    // and the Linux root actually has the Gallium DRI module.
    let mesa = match mode {
        "--virgl" => Some(virpipe::Server::new()?),
        "" if libsyscall::gpu_3d_isolated() && anyos_std::fs::stat(
            &alloc::format!("{}/usr/lib/x86_64-linux-gnu/dri/swrast_dri.so", config.rootfs),
            &mut [0; 7]) == 0 => virpipe::Server::new().ok(),
        _ => None,
    };
    let render = match mode {
        "--software" => "LIBGL_ALWAYS_SOFTWARE=1 ",
        "--indirect" => "LIBGL_ALWAYS_INDIRECT=1 ",
        _ if mesa.is_some() => "GALLIUM_DRIVER=virpipe ",
        _ => "",
    };
    let cmd = alloc::format!("DISPLAY=127.0.0.1:{} {}{}", display, render, args);
    if cmd.len() > 255 {
        return Err("argument list too long");
    }
    if mesa.is_some() {
        anyos_std::println!("lxe gui: Mesa virpipe on isolated VirGL context");
    }
    let listener = net::tcp_listen((6000 + display) as u16, 8);
    if listener == u32::MAX {
        return Err("display unavailable");
    }
    let listener = Socket(listener);
    let path = alloc::format!("{}/usr/bin/env", config.rootfs);
    let tid = process::lxe_spawn(&path, &cmd);
    if tid == u32::MAX {
        return Err("cannot launch /usr/bin/env, run lxe init first");
    }
    let _ = daemon::track_process(tid);
    let mut client = Client { tid, exit: None };
    let result = accept(&listener, &mut client)
        .and_then(|socket| x11::serve(listener, socket, mesa, &mut client));
    let code = client.exit.unwrap_or_else(|| {
        if result.is_err() {
            let code = process::try_waitpid(tid);
            if code != process::STILL_RUNNING {
                return code;
            }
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
    let mut buf = [0; 256];
    if let Err(message) = launch(process::args(&mut buf)) {
        anyos_std::println!("lxe gui: {}", message);
        process::exit(1);
    }
}
