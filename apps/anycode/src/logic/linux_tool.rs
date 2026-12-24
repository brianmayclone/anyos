//! A program in LXE that anyOS Studio talks to over its input and output.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{ipc, process};
use core::sync::atomic::{AtomicBool, Ordering};

const READ_LIMIT: usize = 1024 * 1024;

pub struct LinuxTool {
    tid: u32,
    input: u32,
    output: u32,
}

impl LinuxTool {
    /// `command` is what follows `lxe`. The name keeps the pipes apart.
    pub fn start(name: &str, command: &str) -> Option<Self> {
        let args = format!("lxe {command}");
        if args.len() > 255 {
            return None;
        }
        // A second pipe of the same name would replace the first.
        let owner = format!("anycode:{}:{name}", process::getpid());
        let input = ipc::pipe_create(&format!("{owner}:in"));
        let output = ipc::pipe_create(&format!("{owner}:out"));
        let tid = if input == 0 || output == 0 {
            u32::MAX
        } else {
            process::spawn_streams("/System/bin/lxe", &args, output, input)
        };
        if tid == u32::MAX {
            for pipe in [input, output] {
                if pipe != 0 {
                    ipc::pipe_close(pipe);
                }
            }
            return None;
        }
        Some(Self { tid, input, output })
    }

    pub fn read(&self) -> Vec<u8> {
        let mut data = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        while data.len() < READ_LIMIT {
            let n = ipc::pipe_read(self.output, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
        data
    }

    /// The pipe takes what fits. The rest stays for the next call.
    pub fn write(&self, data: &mut Vec<u8>) {
        let mut sent = 0;
        while sent < data.len() {
            let end = (sent + 32 * 1024).min(data.len());
            let n = ipc::pipe_write(self.input, &data[sent..end]);
            if n == 0 || n == u32::MAX {
                break;
            }
            sent += n as usize;
        }
        data.drain(..sent);
    }

    /// Read what is left before asking.
    pub fn ended(&self) -> bool {
        process::try_waitpid(self.tid) != process::STILL_RUNNING
    }

    pub fn kill(&self) {
        ipc::pipe_set_eof(self.input);
        process::kill(self.tid);
    }
}

impl Drop for LinuxTool {
    fn drop(&mut self) {
        ipc::pipe_close(self.input);
        ipc::pipe_close(self.output);
    }
}

/// The folder of the user in the Linux environment.
pub fn user_home() -> String {
    format!("/home/lxe-{}", process::getuid())
}

/// Programs of the user start only if this folder belongs to them alone. LXE
/// makes it that way, so it has to come first.
pub fn home_ready() -> bool {
    static READY: AtomicBool = AtomicBool::new(false);
    let run = |name: &str, command: &str| {
        let Some(tool) = LinuxTool::start(name, &format!("run {command}")) else { return false };
        for _ in 0..500 {
            tool.read();
            match process::try_waitpid(tool.tid) {
                process::STILL_RUNNING => process::sleep(20),
                status => return status == 0,
            }
        }
        tool.kill();
        false
    };
    let starts = || run("home", "--user /usr/bin/env");
    let home = user_home();
    let ready = READY.load(Ordering::Relaxed) || starts() || {
        // Something else has made it.
        if process::getuid() == 0 {
            run("owner", &format!("/bin/chown -R 1000:1000 {home}"));
        }
        run("rights", &format!("/bin/chmod 700 {home}"));
        starts()
    };
    READY.store(ready, Ordering::Relaxed);
    ready
}
