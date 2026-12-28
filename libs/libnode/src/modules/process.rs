use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use libjs::value::{JsObject, JsValue};
use libjs::vm::{native_fn, Vm};

use crate::options::NodeOptions;
use crate::VERSION;

use super::util::string_array;

pub fn module(options: &NodeOptions) -> JsValue {
    let mut process = JsObject::new();
    process.set(String::from("versions"), versions_object());
    process.set(
        String::from("platform"),
        JsValue::String(String::from(node_platform()).into()),
    );
    process.set(
        String::from("arch"),
        JsValue::String(String::from(node_arch()).into()),
    );
    process.set(
        String::from("pid"),
        JsValue::Number(anyos_std::process::getpid() as f64),
    );
    process.set(String::from("cwd"), native_fn("cwd", cwd));
    process.set(String::from("exit"), native_fn("exit", exit));
    process.set(String::from("kill"), native_fn("kill", kill));
    process.set(String::from("on"), native_fn("on", on));
    process.set(String::from("binding"), native_fn("binding", binding));
    process.set(String::from("nextTick"), native_fn("nextTick", next_tick));
    process.set(String::from("env"), env_object());
    process.set(String::from("stderr"), super::tty::for_fd(2.0));
    process.set(String::from("argv"), string_array(&options.argv));
    process.set(String::from("execArgv"), string_array(&options.exec_argv));
    process.set(
        String::from("argv0"),
        JsValue::String(
            options
                .argv
                .first()
                .cloned()
                .unwrap_or_else(|| String::from("node")).into(),
        ),
    );
    JsValue::Object(Rc::new(RefCell::new(process)))
}

fn exit(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let code = args
        .first()
        .map(|value| value.to_number() as u32)
        .unwrap_or(0);
    anyos_std::process::exit(code);
}

fn kill(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let pid = args
        .first()
        .map(|value| value.to_number() as u32)
        .unwrap_or(0);
    if pid == 0 {
        return JsValue::Bool(false);
    }
    JsValue::Bool(anyos_std::process::kill(pid) != u32::MAX)
}

fn on(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::new_object()
}

fn cwd(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::String(current_dir().into())
}

fn binding(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = args
        .first()
        .map(|value| value.to_js_string())
        .unwrap_or_default();
    match name.as_str() {
        "buffer" => {
            let out = JsValue::new_object();
            out.set_property(
                String::from("kStringMaxLength"),
                JsValue::Number((usize::MAX / 2) as f64),
            );
            out
        }
        "tty_wrap" => {
            let out = JsValue::new_object();
            out.set_property(
                String::from("guessHandleType"),
                native_fn("guessHandleType", guess_handle_type),
            );
            out
        }
        _ => {
            vm.pending_exception =
                Some(vm.make_type_error(&alloc::format!("No such module: {}", name)));
            JsValue::Undefined
        }
    }
}

fn guess_handle_type(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first().map(|value| value.to_number() as i32) {
        Some(0) => JsValue::String(String::from("TTY").into()),
        Some(1) | Some(2) => JsValue::String(String::from("TTY").into()),
        _ => JsValue::String(String::from("FILE").into()),
    }
}

fn versions_object() -> JsValue {
    let mut versions = JsObject::new();
    versions.set(String::from("node"), JsValue::String(String::from(VERSION).into()));
    versions.set(
        String::from("libnode"),
        JsValue::String(String::from(VERSION).into()),
    );
    versions.set(
        String::from("libjs"),
        JsValue::String(String::from("anyos").into()),
    );
    JsValue::Object(Rc::new(RefCell::new(versions)))
}

fn env_object() -> JsValue {
    let env = JsValue::new_object();
    env.set_property(
        String::from("NODE_ENV"),
        JsValue::String(String::from("development").into()),
    );
    env
}

fn next_tick(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(callback) = args.first().cloned() else {
        vm.pending_exception = Some(vm.make_type_error("process.nextTick requires a callback"));
        return JsValue::Undefined;
    };
    if !matches!(callback, JsValue::Function(_)) {
        vm.pending_exception = Some(vm.make_type_error("process.nextTick requires a callback"));
        return JsValue::Undefined;
    }
    let tick_args = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        Vec::new()
    };
    vm.enqueue_microtask(callback, tick_args);
    JsValue::Undefined
}

pub fn current_dir() -> String {
    let mut buf = [0u8; 512];
    let len = anyos_std::fs::getcwd(&mut buf);
    if len == u32::MAX {
        return String::from(".");
    }
    let len = (len as usize).min(buf.len());
    String::from(core::str::from_utf8(&buf[..len]).unwrap_or("."))
}

fn node_platform() -> &'static str {
    #[cfg(feature = "host")]
    {
        if cfg!(target_os = "linux") {
            "linux"
        } else if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(target_os = "windows") {
            "win32"
        } else {
            "anyos"
        }
    }
    #[cfg(not(feature = "host"))]
    {
        "anyos"
    }
}

fn node_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "unknown"
    }
}
