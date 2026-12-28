// SPDX-License-Identifier: MIT
//! Runs the same calls interpreted, as machine code, and with both mixed.

use libwasm::*;
use std::cell::RefCell;
use std::rc::Rc;

struct Embedder {
    ticks: u32,
}

impl Host for Embedder {
    fn call(&mut self, _: u32, args: &[u64], results: &mut Vec<u64>) -> Result<(), Trap> {
        if args[0] == 3 {
            return Err(Trap::Host);
        }
        results.push(args[0] + 1);
        Ok(())
    }

    fn tick(&mut self) -> Result<(), Trap> {
        self.ticks += 1;
        if self.ticks == 5 { Err(Trap::Host) } else { Ok(()) }
    }
}

/// The functions of the test module, called one after the other.
struct Machine {
    store: RefCell<Store>,
    instance: Rc<Instance>,
}

impl Machine {
    fn new(after: Option<u32>) -> Self {
        let module = Rc::new(Module::new(include_bytes!("both_ways.wasm")).unwrap());
        let store = RefCell::new(Store::default());
        let check = {
            let mut store = store.borrow_mut();
            match after {
                Some(calls) => store.machine_code_after(calls),
                None => store.without_machine_code(),
            }
            let kind = FuncType { params: vec![ValType::I32], results: vec![ValType::I32] };
            Extern::Function(store.add_host_function(kind, 0))
        };
        let instance = instantiate(&store, &module, &[check], &mut Embedder { ticks: 0 }).unwrap();
        Self { store, instance }
    }

    fn call(&self, name: &str, args: &[u64]) -> Result<u64, Trap> {
        let Some(Extern::Function(function)) = self.instance.export(name) else { panic!("{name}") };
        invoke(&self.store, function, args, &mut Embedder { ticks: 0 }).map(|results| results.first().copied().unwrap_or(0))
    }
}

/// What each call has to give, in this order.
fn check(machine: &Machine) {
    for _ in 0..3 {
        assert_eq!(machine.call("primes", &[30000]), Ok(45675864));
        assert_eq!(machine.call("states", &[0]), Ok(3));
        assert_eq!(machine.call("deep", &[2000]), Ok(2000));
        assert_eq!(machine.call("deep", &[u32::MAX as u64]), Err(Trap::StackExhausted));
        assert_eq!(machine.call("deep", &[5]), Ok(5));
        assert_eq!(machine.call("read", &[2]), Ok(0));
        assert_eq!(machine.call("smallest", &[1]), Ok(1 << 31));
        assert_eq!(machine.call("smallest", &[u32::MAX as u64]), Err(Trap::IntegerOverflow));
        assert_eq!(machine.call("smallest", &[0]), Err(Trap::DivideByZero));
        let number = |value: f64| value.to_bits();
        assert_eq!(machine.call("less", &[number(1.0), number(2.0)]), Ok(3));
        assert_eq!(machine.call("less", &[number(2.0), number(2.0)]), Ok(0));
        assert_eq!(machine.call("less", &[number(f64::NAN), number(2.0)]), Ok(2));
        // The embedder ends it in the middle of a loop, then `half` does.
        assert_eq!(machine.call("through", &[2, 40]), Err(Trap::Host));
        assert_eq!(machine.call("through", &[1, 40]), Err(Trap::DivideByZero));
        assert_eq!(machine.call("through", &[3, 40]), Err(Trap::UninitializedElement));
        assert_eq!(machine.call("through", &[4, 40]), Err(Trap::UndefinedElement));
        assert_eq!(machine.call("forever", &[]), Err(Trap::Host));
    }
    assert_eq!(machine.call("read", &[u32::MAX as u64]), Err(Trap::MemoryOutOfBounds));
    assert_eq!(machine.call("read", &[3]), Err(Trap::MemoryOutOfBounds));
    assert_eq!(machine.call("grow", &[2]), Ok(1082));
    assert_eq!(machine.call("read", &[3]), Ok(0));
    assert_eq!(machine.call("grow", &[2]), Ok((u32::MAX as u64 * 1000 + 82) as u32 as u64));
    assert_eq!(machine.call("grow", &[1]), Ok(3082));
}

#[test]
fn interpreted() {
    let machine = Machine::new(None);
    check(&machine);
    assert_eq!(machine.store.borrow().machine_code_count(), 0);
}

#[test]
fn machine_code_gives_the_same() {
    for calls in 1..5 {
        let machine = Machine::new(Some(calls));
        check(&machine);
        if cfg!(target_arch = "x86_64") {
            assert!(machine.store.borrow().machine_code_count() > 5);
        }
    }
}

#[test]
fn values_survive_calls_from_both_sides() {
    let expected: Vec<_> = {
        let machine = Machine::new(None);
        (0..200).map(|n| machine.call("through", &[0, n % 50])).collect()
    };
    for calls in [1, 2, 7, 60] {
        let machine = Machine::new(Some(calls));
        let got: Vec<_> = (0..200).map(|n| machine.call("through", &[0, n % 50])).collect();
        assert_eq!(got, expected);
    }
}
