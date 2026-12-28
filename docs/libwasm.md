# libwasm: WebAssembly

`libs/libwasm` reads, validates and runs WebAssembly modules, without an
operating system. Surf uses it for the `WebAssembly` object of pages
(`libs/libwebview/src/js/webapi/wasm.js` and `wasm.rs`).

```rust
let module = Rc::new(Module::new(&bytes)?);
let store = RefCell::new(Store::default());
let instance = instantiate(&store, &module, &imports, &mut host)?;
if let Some(Extern::Function(run)) = instance.export("run") {
    let results = invoke(&store, run, &[5], &mut host)?;
}
```

Values are 64 bits without a type. Numbers of 32 bits have zeros in the upper
half, and a reference is the number of what it refers to plus one. `host` gets
the calls to imported functions. Its `tick` is asked from time to time and can
end code that runs too long.

## Structure

| Module | Content |
|---|---|
| `reader`, `module` | The binary format and the sections of a module |
| `translate` | Checks a function and translates it to instructions on slots |
| `code`, `numeric`, `float` | These instructions, and the operations on numbers |
| `store` | Functions, memories, tables and variables; how a module becomes an instance |
| `run` | The interpreter |
| `native` | Machine code for x86-64: which slots stay in registers, and the compiler |

A function is checked with its module and translated at its first call. After 60
calls, or in the middle of a long loop, it gets machine code. The assembler and
the memory for code are in `libs/libmachine`, which `libjs` uses as well. Without
permission for such memory, and on other processors, everything is interpreted.

## Limits

- WebAssembly 2.0 without vector instructions (SIMD). Threads, exceptions and
  tail calls are missing, too. Modules that need them are refused.
- One memory for each module, at most 2 GB. Tables have up to 10 million entries.
- What a store holds is released only with the store.

## Tests

`cargo test --features host` in `libs/libwasm` runs the same calls interpreted,
as machine code and with both mixed. The official tests of WebAssembly 2.0
without those for vectors pass in all of these ways (28018 checks). They are not
part of the repository.
