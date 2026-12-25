#![no_std]
#![no_main]

use anyos_std::prelude::*;
use anyos_std::ipc;
use anyos_std::process;

anyos_std::entry!(main);

mod crash;
mod launch;
#[path = "../../shared/src/program_start.rs"]
mod program_start;

/// IPC channel name — Dock/Finder send launch requests here.
const CHANNEL_NAME: &str = "sessionhost";

/// IPC commands
const CMD_LAUNCH_APP: u32 = 0x5001;
/// IPC responses
const EVT_LAUNCH_RESULT: u32 = 0x5002;

/// System event: process exited.
const EVT_PROCESS_EXITED: u32 = 0x0021;
/// EVT_PROCESS_EXITED arg3: native anyOS ABI. Linux/WXE exits are CLI/runtime
/// semantics and must not raise the graphical anyOS CrashDialog.
const ABI_ANYOS: u32 = 0;

fn main() {
    anyos_std::println!("[sessionhost] starting");

    // Register as the session host — enables .app spawning privilege
    if ipc::register_sessionhost() != 0 {
        anyos_std::println!("[sessionhost] FAILED — another sessionhost is already registered");
        return;
    }

    // System events (crash detection)
    let sys_sub = ipc::evt_sys_subscribe(0);

    // Launch request channel
    let chan = ipc::evt_chan_create(CHANNEL_NAME);
    let chan_sub = ipc::evt_chan_subscribe(chan, 0);

    anyos_std::println!("[sessionhost] channel '{}' ready", CHANNEL_NAME);

    // Other programs must start while a permission dialog is open.
    let mut asking: Vec<launch::Asking> = Vec::new();

    // What the Dock is told about the latest starts.
    let mut announced: Vec<program_start::Published> = Vec::new();

    loop {
        let mut evt = [0u32; 5];

        if let Some(failed) = launch::ask_next(&mut asking) {
            answer(chan, failed, 1, &mut announced);
        }

        // Poll launch requests from Dock/Finder
        if ipc::evt_chan_poll(chan, chan_sub, &mut evt) {
            anyos_std::println!(
                "[sessionhost] evt={} req_sub={} shm_id={}",
                evt[0],
                evt[1],
                evt[2]
            );
            if evt[0] == CMD_LAUNCH_APP {
                // evt[1] = requester sub_id, evt[2] = shm_id with path
                let requester_sub = evt[1];
                let shm_id = evt[2];
                anyos_std::println!(
                    "[sessionhost] launch request requester_sub={} shm_id={}",
                    requester_sub,
                    shm_id
                );
                // Nobody has to stand still while the user is being asked.
                // The final answer follows for those who wait for it.
                let tid = launch::launch_app(shm_id, requester_sub, &mut asking, &mut announced)
                    .unwrap_or(process::LAUNCH_ASKING);
                reply(chan, requester_sub, tid);
                // A second request for the same program gets no start of its own.
                if tid == process::LAUNCH_ASKING && !asking.iter().any(|a| a.requester == requester_sub) {
                    reply(chan, requester_sub, u32::MAX);
                }
            }
            continue;
        }

        // Poll system events (crash detection)
        if ipc::evt_sys_poll(sys_sub, &mut evt) {
            if evt[0] == EVT_PROCESS_EXITED {
                let exited_tid = evt[1];
                // Keep live apps attached for session shutdown. Once they
                // exit we have the status here and will never call waitpid.
                // The kernel accepts detach only for our direct children.
                process::detach(exited_tid);
                let exit_code = evt[2];
                if let Some(i) = asking.iter().position(|a| a.dialog == exited_tid) {
                    answer(chan, asking.remove(i), exit_code, &mut announced);
                }
                let abi = evt[3];
                if exit_code > 128 && exit_code < 256 && abi == ABI_ANYOS {
                    let _ = crash::launch_crash_dialog(exited_tid, exit_code);
                }
            }
            continue;
        }

        // In case the exit event was lost.
        if let Some((i, code)) = asking.iter().enumerate().filter(|(_, a)| a.dialog != 0).find_map(|(i, a)| {
            match process::try_waitpid(a.dialog) {
                process::STILL_RUNNING => None,
                code => Some((i, code)),
            }
        }) {
            answer(chan, asking.remove(i), code, &mut announced);
        }

        process::sleep(50);
    }
}

fn answer(chan: u32, asking: launch::Asking, exit_code: u32, announced: &mut Vec<program_start::Published>) {
    let requester = asking.requester;
    reply(chan, requester, asking.finish(exit_code, announced));
}

/// Send the result back to the requester.
fn reply(chan: u32, requester: u32, tid: u32) {
    ipc::evt_chan_emit_to(chan, requester, &[EVT_LAUNCH_RESULT, tid, 0, 0, 0]);
    anyos_std::println!("[sessionhost] reply emitted requester_sub={} tid={}", requester, tid);
}
