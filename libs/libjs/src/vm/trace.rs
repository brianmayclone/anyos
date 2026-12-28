//! What the engine tells about itself when something is wrong.
use super::*;

impl Vm {
    pub(super) fn property_key_error_hint(val: &JsValue) -> String {
        match val {
            JsValue::Empty => String::new(),
            JsValue::Undefined => String::from("undefined"),
            JsValue::Null => String::from("null"),
            JsValue::Bool(true) => String::from("true"),
            JsValue::Bool(false) => String::from("false"),
            JsValue::Number(n) => format_number(*n),
            JsValue::String(s) => s.clone().into(),
            JsValue::BigInt(bi) => {
                let mut s = bi.to_string_radix(10);
                s.push('n');
                s
            }
            JsValue::Object(_) | JsValue::Array(_) => String::from("[object Object]"),
            JsValue::Function(_) => String::from("[function]"),
        }
    }

    pub(super) fn frame_stack_summary(&self, max_frames: usize) -> String {
        let mut stack_info = String::new();
        for (fi, frame) in self.frames.iter().rev().take(max_frames).enumerate() {
            let fname = frame.chunk.name.as_ref().map_or("(anon)", |n| n.as_str());
            if fi > 0 {
                stack_info.push_str(" <- ");
            }
            stack_info.push_str(fname);
        }
        stack_info
    }

    pub(super) fn describe_exception(&self, val: &JsValue) -> String {
        match val {
            JsValue::Object(obj) => {
                let o = obj.borrow();
                let name = match o.get("name") {
                    JsValue::String(s) => s,
                    _ => String::from("Error").into(),
                };
                let msg = match o.get("message") {
                    JsValue::String(s) => s,
                    _ => String::from("(no message)").into(),
                };
                if let JsValue::String(stack) = o.get("stack") {
                    let first_stack_line = stack.lines().nth(1).unwrap_or("");
                    if !first_stack_line.is_empty() {
                        return format!("{}: {} [{}]", name, msg, first_stack_line.trim());
                    }
                }
                format!("{}: {}", name, msg)
            }
            JsValue::String(s) => format!("String throw: {}", s),
            JsValue::Bool(_) | JsValue::Number(_) | JsValue::Null => format!("{:?}", val),
            _ => val.to_js_string(),
        }
    }

    /// Append a diagnostic message to the engine log.
    pub fn log_engine(&mut self, msg: &str) {
        if self.engine_log.len() >= MAX_ENGINE_LOG_MESSAGES {
            let overflow = self.engine_log.len() + 1 - MAX_ENGINE_LOG_MESSAGES;
            self.engine_log.drain(0..overflow);
        }
        self.engine_log.push(String::from(msg));
    }

    /// `LIBJS_SAMPLE=<ms>` prints the running functions at that interval.
    #[cfg(feature = "host")]
    pub(super) fn sample_frames(&self) {
        use std::sync::{Mutex, OnceLock};
        use std::time::{Duration, Instant};
        static INTERVAL: OnceLock<Option<Duration>> = OnceLock::new();
        static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
        let interval = INTERVAL.get_or_init(|| std::env::var("LIBJS_SAMPLE").ok()?.parse().ok().map(Duration::from_millis));
        let Some(interval) = *interval else { return };
        let Ok(mut next) = NEXT.lock() else { return };
        let now = Instant::now();
        if next.is_some_and(|next| now < next) {
            return;
        }
        *next = Some(now + interval);
        let frames: Vec<String> = self.frames.iter().rev().take(10).map(|frame| {
            let name = frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str());
            let text = frame.chunk.source.text().unwrap_or("");
            alloc::format!("{name}@{} `{}`", frame.ip, text.chars().take(160).collect::<String>().replace('\n', " "))
        }).collect();
        std::eprintln!("[libjs-sample] {}", frames.join(" <- "));
    }

    #[cfg(feature = "host")]
    pub(super) fn dump_step_limit_profile(&self) {
        std::eprintln!(
            "[libjs-profile] step_limit={} steps={} frames={} stack={}",
            self.step_limit,
            self.steps,
            self.frames.len(),
            self.stack.len()
        );
        for (depth, frame) in self.frames.iter().enumerate().rev().take(8) {
            let chunk = &frame.chunk;
            let ip = frame.ip.min(chunk.code.len());
            let name = chunk.name.as_ref().map_or("<script>", |n| n.as_str());
            let line = if ip == 0 {
                chunk.line_map.get(0).copied().unwrap_or(0)
            } else {
                chunk
                    .line_map
                    .get(ip.saturating_sub(1))
                    .copied()
                    .unwrap_or(0)
            };
            std::eprintln!(
                "[libjs-profile] frame depth={} name={} ip={}/{} line={} locals={} base={}",
                depth,
                name,
                ip,
                chunk.code.len(),
                line,
                frame.locals.len(),
                frame.stack_base
            );
            let start = ip.saturating_sub(8);
            let end = (ip + 8).min(chunk.code.len());
            for idx in start..end {
                let marker = if idx == ip { "=>" } else { "  " };
                let line = chunk.line_map.get(idx).copied().unwrap_or(0);
                std::eprintln!(
                    "[libjs-profile] {} {:06} line={} {}",
                    marker,
                    idx,
                    line,
                    self.describe_frame_op(frame, chunk.code[idx])
                );
            }
        }
    }

    #[cfg(feature = "host")]
    pub(super) fn debug_stack_op(&self, frame_idx: usize, ip: usize, label: &str) {
        let Some(frame) = self.frames.get(frame_idx) else {
            return;
        };
        let code = &frame.chunk.code;
        let start = ip.saturating_sub(4);
        let end = (ip + 5).min(code.len());
        let interesting = (start..end).any(|idx| match code[idx] {
            Op::LoadGlobal(ci) => {
                matches!(frame.chunk.constants.get(ci as usize), Some(Constant::String(s)) if s == "__import__" || s == "__dynamic_import__")
            }
            Op::LoadConst(ci) => {
                matches!(frame.chunk.constants.get(ci as usize), Some(Constant::String(s)) if s.contains("chunk-BTZNkQMO") || s.contains("chunk-D2EXcC4W") || s.contains("chunk-C07D3bSM"))
            }
            _ => false,
        });
        if !interesting {
            return;
        }
        let op = code.get(ip).copied().unwrap_or(Op::Nop);
        let tail = self
            .stack
            .iter()
            .enumerate()
            .rev()
            .take(8)
            .map(|(idx, value)| {
                alloc::format!("{}:{}:{}", idx, value.type_of(), value.to_js_string())
            })
            .collect::<Vec<_>>()
            .join(",");
        std::eprintln!(
            "[libjs-stack] {} frame={} ip={} base={} len={} op={} tail=[{}]",
            label,
            frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str()),
            ip,
            frame.stack_base,
            self.stack.len(),
            self.describe_frame_op(frame, op),
            tail
        );
    }

    #[cfg(feature = "host")]
    pub(super) fn describe_frame_op(&self, frame: &CallFrame, op: Op) -> String {
        match op {
            Op::LoadLocal(slot) => {
                return format!(
                    "LoadLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            Op::InitLocal(slot) => {
                return format!(
                    "InitLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            Op::StoreLocal(slot) => {
                return format!(
                    "StoreLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            Op::CloneLocal(slot) => {
                return format!(
                    "CloneLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            _ => {}
        }
        self.describe_op(&frame.chunk, op)
    }

    #[cfg(feature = "host")]
    pub(super) fn describe_op(&self, chunk: &Chunk, op: Op) -> String {
        let const_str = |idx: u32| -> Option<&str> {
            match chunk.constants.get(idx as usize) {
                Some(Constant::String(s)) => Some(s.as_str()),
                _ => None,
            }
        };
        match op {
            Op::LoadConst(idx) => match chunk.constants.get(idx as usize) {
                Some(Constant::String(s)) => format!("LoadConst({}) \"{}\"", idx, s),
                Some(Constant::Number(n)) => format!("LoadConst({}) {}", idx, n),
                Some(Constant::Function(f)) => {
                    format!(
                        "LoadConst({}) <fn {}>",
                        idx,
                        f.name.as_ref().map_or("<anon>", |n| n.as_str())
                    )
                }
                Some(_) => format!("LoadConst({}) <const>", idx),
                None => format!("LoadConst({}) <missing>", idx),
            },
            Op::LoadGlobal(idx) => format!(
                "LoadGlobal({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::LoadGlobalSafe(idx) => format!(
                "LoadGlobalSafe({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::StoreGlobal(idx) => format!(
                "StoreGlobal({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::StoreGlobalDirect(idx) => format!(
                "StoreGlobalDirect({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::GetPropNamed(idx) => format!(
                "GetPropNamed({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::SetPropNamed(idx) => format!(
                "SetPropNamed({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::LoadUpvalue(idx) => format!(
                "LoadUpvalue({}) {}",
                idx,
                chunk
                    .upvalue_names
                    .get(idx as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("<unnamed>")
            ),
            Op::StoreUpvalue(idx) => format!(
                "StoreUpvalue({}) {}",
                idx,
                chunk
                    .upvalue_names
                    .get(idx as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("<unnamed>")
            ),
            Op::DefineMethod(idx) => format!(
                "DefineMethod({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::DefineGetter(idx) => format!(
                "DefineGetter({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::DefineSetter(idx) => format!(
                "DefineSetter({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::NewRegExp(pattern, flags) => format!(
                "NewRegExp({},{}) /{}/{}",
                pattern,
                flags,
                const_str(pattern).unwrap_or("<non-string>"),
                const_str(flags).unwrap_or("<non-string>")
            ),
            _ => format!("{:?}", op),
        }
    }
}
