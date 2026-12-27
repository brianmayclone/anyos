//! The addresses of scripts. `import()` in a classic script starts from its
//! own, and the `stack` of an error names the script of every call.
use super::Vm;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;
use core::fmt::Write;

#[derive(Default)]
pub(crate) struct ScriptAddresses {
    /// By length and checksum of the text. Functions run long after their
    /// script, and only know its text.
    known: BTreeMap<(usize, u64), Rc<str>>,
    /// The known texts that were asked for, by their place in memory.
    met: RefCell<BTreeMap<*const u8, (Rc<str>, Rc<str>)>>,
    /// The classic script that is running now, empty for an inline one.
    running: String,
}

impl ScriptAddresses {
    pub fn add(&mut self, text: &str, address: &str) {
        if !address.is_empty() {
            self.known.insert((text.len(), checksum(text)), address.into());
            self.met.get_mut().retain(|_, (known, _)| known.len() != text.len());
        }
    }

    /// The address of the functions in `source`.
    fn of(&self, source: &Rc<str>) -> Option<Rc<str>> {
        let place = source.as_ptr();
        if let Some((_, address)) = self.met.borrow().get(&place) {
            return Some(address.clone());
        }
        // Text a script made up itself mostly has a length of its own.
        self.known.range((source.len(), 0)..=(source.len(), u64::MAX)).next()?;
        let address = self.known.get(&(source.len(), checksum(source)))?.clone();
        self.met.borrow_mut().insert(place, (source.clone(), address.clone()));
        Some(address)
    }
}

fn checksum(text: &str) -> u64 {
    let mut sum = 0u64;
    let mut parts = text.as_bytes().chunks_exact(8);
    for part in &mut parts {
        let part = u64::from_le_bytes([part[0], part[1], part[2], part[3], part[4], part[5], part[6], part[7]]);
        sum = (sum.rotate_left(5) ^ part).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    parts.remainder().iter().fold(sum, |sum, &byte| (sum.rotate_left(5) ^ u64::from(byte)).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

/// A classic script starts. An inline one has the address "". Returns what
/// `leave_script` needs.
pub fn enter_script(vm: &mut Vm, address: &str, text: &str) -> String {
    vm.script_addresses.add(text, address);
    core::mem::replace(&mut vm.script_addresses.running, address.into())
}

pub fn leave_script(vm: &mut Vm, outer: String) {
    vm.script_addresses.running = outer;
}

impl Vm {
    /// The address of the code in a frame. Code outside of functions does not
    /// know its text and belongs to what is running.
    fn address_of_frame(&self, frame: &super::CallFrame) -> Option<Rc<str>> {
        match frame.chunk.source.whole() {
            Some(source) => self.script_addresses.of(source),
            None => {
                let module = self.module_base_stack.last().filter(|base| !base.is_empty());
                let address = module.unwrap_or(&self.script_addresses.running);
                (!address.is_empty()).then(|| address.as_str().into())
            }
        }
    }

    pub(super) fn running_address(&self) -> Option<Rc<str>> {
        self.address_of_frame(self.frames.last()?)
    }

    /// The `stack` of an error that is made now, in the form of V8. Scripts
    /// read their own address from it. The column is not known.
    pub(super) fn make_stack_trace(&self, name: &str, message: &str) -> String {
        let mut stack = String::from(name);
        if !message.is_empty() {
            stack.push_str(": ");
            stack.push_str(message);
        }
        for frame in self.frames.iter().rev().take(10) {
            let line = frame.chunk.line_map.get(frame.ip.saturating_sub(1)).copied().unwrap_or(0).max(1);
            let address = self.address_of_frame(frame);
            let address = address.as_deref().unwrap_or("<anonymous>");
            let _ = match &frame.chunk.name {
                Some(name) => write!(stack, "\n    at {name} ({address}:{line}:1)", name = name.as_str()),
                None => write!(stack, "\n    at {address}:{line}:1"),
            };
        }
        stack
    }
}

#[cfg(test)]
#[test]
fn imports_start_at_the_script() {
    let mut engine = crate::JsEngine::new();
    engine.register_module_source("https://cdn.test/v1/part.js", "export default 'one'");
    engine.register_module_source("https://cdn.test/v2/part.js", "export default 'two'");
    engine.eval("const show = m => console.log(m.default)");
    for (address, text) in [
        ("https://cdn.test/v1/main.js", "import('./part.js').then(show); const later = () => import('./part.js').then(show);"),
        ("https://cdn.test/v2/main.js", "import('./part.js').then(show); later();"),
    ] {
        let outer = enter_script(engine.vm(), address, text);
        engine.eval(text);
        leave_script(engine.vm(), outer);
    }
    engine.eval("later()");
    assert_eq!(engine.console_output(), ["one", "two", "one", "one"]);
}

#[cfg(test)]
#[test]
fn stacks_name_the_scripts() {
    let mut engine = crate::JsEngine::new();
    let text = "function make() { return new Error }\n\nconst own = Error().stack;";
    let outer = enter_script(engine.vm(), "https://cdn.test/a.js", text);
    engine.eval(text);
    leave_script(engine.vm(), outer);
    engine.register_module_source("https://cdn.test/m.js", "export const f = () => Error('x').stack; export const top = Error().stack;");
    engine.eval("import('https://cdn.test/m.js').then(m => console.log(own + '|' + make().stack + '|' + m.f() + '|' + m.top))");
    let out = engine.console_output().join("");
    let parts: alloc::vec::Vec<&str> = out.split('|').collect();
    assert_eq!(parts[0], "Error\n    at https://cdn.test/a.js:3:1");
    assert!(parts[1].starts_with("Error\n    at make (https://cdn.test/a.js:1:1)\n    at <anonymous>:1:1"), "{out}");
    assert!(parts[2].starts_with("Error: x\n    at f (https://cdn.test/m.js:1:1)"), "{out}");
    assert!(parts[3].starts_with("Error\n    at https://cdn.test/m.js:1:1"), "{out}");
}
