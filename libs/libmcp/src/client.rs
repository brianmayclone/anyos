//! Synchronous stdio client. One outstanding request on a pair of dedicated
//! anyOS pipes. Only the embedding application can choose the executable.
use super::*;
use alloc::format;
use anyos_std::{ipc, process, sys};
type Result<T> = core::result::Result<T, &'static str>;
pub struct Client {
    cancelled: fn() -> bool,
    tid: u32,
    input: u32,
    output: u32,
    id: i64,
    unread: Vec<u8>,
}
impl Client {
    pub fn spawn(path: &str, args: &str) -> Result<Self> {
        Self::spawn_cancellable(path, args, || false)
    }
    /// Stop waiting promptly even during initialization. Drop the failed
    /// connection so child processes cannot outlive a cancelled job.
    pub fn spawn_cancellable(path: &str, args: &str, cancelled: fn() -> bool) -> Result<Self> {
        if cancelled() {
            return Err("MCP cancelled");
        }
        if path.len() > 255
            || args.len() > 255
            || !path.starts_with('/')
            || path.contains('\0')
            || args.contains('\0')
        {
            return Err("Invalid MCP program path or arguments");
        }
        let mut nonce = [0u8; 8];
        if sys::random(&mut nonce) != 8 {
            return Err("MCP pipe creation failed");
        }
        let name = format!("mcp-{}-{:x}", process::getpid(), u64::from_le_bytes(nonce));
        let mut client = Self {
            cancelled,
            tid: 0,
            id: 0,
            unread: Vec::new(),
            input: ipc::pipe_create(&format!("{name}-in")),
            output: ipc::pipe_create(&format!("{name}-out")),
        };
        if [client.input, client.output]
            .iter()
            .any(|&p| p == 0 || p == u32::MAX)
        {
            return Err("MCP pipes unavailable");
        }
        let argv = format!("\"{path}\" {args}");
        if argv.len() > 255 || path.contains('"') {
            return Err("Invalid MCP program name or arguments");
        }
        let tid = process::spawn_streams(path, &argv, client.output, client.input);
        if tid == 0 || tid >= 0x8000_0000 {
            return Err("MCP server did not start");
        }
        client.tid = tid;
        let info = client.request(
            "initialize",
            object([
                ("protocolVersion", string(VERSION)),
                ("capabilities", Value::new_object()),
                (
                    "clientInfo",
                    object([
                        ("name", string("anyOS")),
                        ("version", string(env!("CARGO_PKG_VERSION"))),
                    ]),
                ),
            ]),
        )?;
        if info["protocolVersion"].as_str() != Some(VERSION)
            || !info["capabilities"]["tools"].is_object()
        {
            return Err("Unsupported MCP server");
        }
        client.write(object([
            ("jsonrpc", string("2.0")),
            ("method", string("notifications/initialized")),
        ]))?;
        Ok(client)
    }
    fn write(&self, v: Value) -> Result<()> {
        let mut line = v.to_json_string();
        if line.len() > MAX_LINE {
            return Err("MCP request too large");
        }
        line.push('\n');
        let mut bytes = line.as_bytes();
        let start = sys::uptime_ms();
        while !bytes.is_empty() {
            if (self.cancelled)() {
                return Err("MCP cancelled");
            }
            let n = ipc::pipe_write(self.input, &bytes[..bytes.len().min(4096)]) as usize;
            if n > bytes.len() || sys::uptime_ms().wrapping_sub(start) > 5000 {
                return Err("MCP write failed");
            }
            if n == 0 {
                process::sleep(5)
            }
            bytes = &bytes[n..];
        }
        Ok(())
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        self.write(object([
            ("jsonrpc", string("2.0")),
            ("method", string(method)),
            ("id", int(self.id)),
            ("params", params),
        ]))?;
        let start = sys::uptime_ms();
        let mut buf = [0u8; 4096];
        loop {
            if (self.cancelled)() {
                return Err("MCP cancelled");
            }
            if sys::uptime_ms().wrapping_sub(start) > 60000 {
                return Err("MCP response timeout");
            }
            if let Some(i) = self.unread.iter().position(|&b| b == b'\n') {
                if i > MAX_LINE {
                    return Err("MCP response too large");
                }
                let mut reply = core::str::from_utf8(&self.unread[..i])
                    .ok()
                    .and_then(parse)
                    .ok_or("Malformed MCP response")?;
                self.unread.drain(..=i);
                if reply["jsonrpc"].as_str() != Some("2.0") {
                    return Err("Bad RPC version");
                }
                if reply["method"].is_string() && reply["id"].is_null() {
                    continue;
                }
                if reply["id"].as_i64() != Some(self.id) {
                    return Err("Wrong MCP response id");
                }
                return reply
                    .as_object_mut()
                    .and_then(|o| o.remove("result"))
                    .ok_or("MCP request failed");
            }
            if self.unread.len() > MAX_LINE {
                return Err("MCP response too large");
            }
            let n = ipc::pipe_read(self.output, &mut buf) as usize;
            if n == 0 {
                if process::try_waitpid(self.tid) != process::STILL_RUNNING {
                    self.tid = 0;
                    return Err("MCP server exited early");
                }
                process::sleep(5);
            } else {
                self.unread
                    .extend_from_slice(buf.get(..n).ok_or("MCP read failed")?);
            }
        }
    }
    pub fn list(&mut self) -> Result<Value> {
        self.request("tools/list", Value::new_object())
    }
    pub fn call(&mut self, name: &str, args: Value) -> Result<Value> {
        self.request(
            "tools/call",
            object([("name", string(name)), ("arguments", args)]),
        )
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        ipc::pipe_close(self.input);
        if self.tid != 0 {
            for _ in 0..20 {
                if process::try_waitpid(self.tid) != process::STILL_RUNNING {
                    self.tid = 0;
                    break;
                }
                process::sleep(5);
            }
            if self.tid != 0 {
                process::kill(self.tid);
                process::waitpid(self.tid);
            }
        }
        ipc::pipe_close(self.output);
    }
}
