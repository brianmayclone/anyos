# crust / ccargo — Self-Hosted Rust Toolchain for anyOS

crust is a native Rust subset compiler that runs within anyOS, enabling self-hosted development. It compiles Rust source code directly to x86_64 machine code without external dependencies like LLVM or Cranelift.

## Overview

- **Language:** Rust subset (see [Supported Features](#supported-rust-subset))
- **Backend:** Custom x86_64 machine code emitter
- **Output:** ELF executables, object files, rlib archives
- **Borrow Checker:** Full NLL-style analysis
- **Targets:** `x86_64-anyos`, `x86_64-anyos-user`, `x86_64-linux`
- **Lines of Code:** ~14,800 (compiler library) + 250 (CLI)

## Project Structure

```
libs/anyrc/           Compiler library (14,812 lines)
├── src/
│   ├── lib.rs        Crate root
│   ├── lexer.rs      Tokenizer with symbol interning (531 lines)
│   ├── parser.rs     Recursive descent + Pratt expression parsing (2,471 lines)
│   ├── ast.rs        AST data structures (394 lines)
│   ├── hir.rs        High-Level IR (desugared AST) (336 lines)
│   ├── hir_lower.rs  AST → HIR lowering (593 lines)
│   ├── macros.rs     macro_rules! expansion + built-in macros (800+ lines)
│   ├── cfg.rs        Conditional compilation (#[cfg()] evaluation) (NEW)
│   ├── resolve.rs    Name resolution (type, value, macro namespaces) (1,132 lines)
│   ├── typeck.rs     Hindley-Milner type inference + trait resolution (1,435 lines)
│   ├── borrowck.rs   NLL borrow checker (235 lines)
│   ├── mir.rs        Mid-Level IR (CFG-based) (162 lines)
│   ├── mir_build.rs  HIR → MIR construction (2,004 lines)
│   ├── mir_opt.rs    MIR optimization passes (273 lines)
│   ├── mono.rs       Monomorphization (294 lines)
│   ├── codegen/
│   │   ├── emit.rs       x86-64 instruction emission (1,609 lines)
│   │   ├── x86asm.rs     Instruction encoding (473 lines)
│   │   └── regalloc.rs   Linear scan register allocator (111 lines)
│   ├── linker/
│   │   ├── elf.rs        ELF64 object/executable generation (641 lines)
│   │   └── link.rs       Symbol resolution, relocation, linker script support
│   ├── driver.rs     Compilation orchestration
│   ├── loader.rs     Module loading + rlib pack/unpack
│   ├── runtime.rs    Runtime stubs (alloc, Vec, memcpy, memset, etc.)
│   ├── diagnostics.rs Error reporting with source spans
│   └── intern.rs     Symbol interning
bin/anyrc/            CLI frontend for the `crust` binary
└── src/main.rs
libs/anyrc_tests/     Test suite (34 test modules)
```

## Compiler Pipeline

```
Source (.rs)
  → Lexer (tokenization, symbol interning)
  → Parser (recursive descent + Pratt parsing)
  → Macro Expansion (macro_rules!, #[derive], built-in macros)
  → Conditional Compilation (#[cfg()] stripping)
  → Module Resolution (mod foo; → file loading)
  → HIR Lowering (desugar for-loops, if let, ?, +=)
  → Name Resolution (3 namespaces, import fixpoint)
  → Type Checking (HM unification, trait resolution)
  → MIR Construction (CFG, basic blocks, explicit drops)
  → Borrow Checker (NLL lifetime inference, move checking)
  → MIR Optimizations (const prop, DCE, inlining, copy prop)
  → Monomorphization (worklist from main)
  → Codegen (linear scan regalloc, System V ABI)
  → ELF Generation (object files + linking)
```

## CLI Usage

```
crust [OPTIONS] <INPUT>

  -o <OUTPUT>              Output file (default: a.out)
  --emit <TYPE>            exe | obj | rlib | mir | hir | asm
  --opt-level <N>          Optimization level (0-3)
  --crate-type <TYPE>      bin | lib | staticlib
  --crate-name <NAME>      Crate name
  --src-dir <DIR>          Source directory for module resolution
  --extern <NAME=PATH>     Link against extern crate .rlib
  --cfg <SPEC>             Conditional compilation flag
  -T <SCRIPT>              Linker script path
  --link-arg <ARG>         Additional linker argument (.o file)
  --env <KEY=VALUE>        Set compile-time environment variable
  --feature <NAME>         Enable feature gate
  --version                Print version
  -h, --help               Print help
```

### Conditional Compilation

crust supports `#[cfg(...)]` attributes with the following predicates:

- `#[cfg(name)]` — true if `name` flag is set
- `#[cfg(name = "value")]` — true if `name` equals `value`
- `#[cfg(not(pred))]` — negation
- `#[cfg(any(pred, ...))]` — disjunction
- `#[cfg(all(pred, ...))]` — conjunction

Cfg flags are passed via `--cfg`:

```bash
crust --cfg 'target_arch="x86_64"' --cfg 'feature="kunit"' src/main.rs
```

### Linker Script Support

For kernel-level linking with custom memory layouts:

```bash
crust -T kernel/link.ld --link-arg kernel/asm/boot.o src/lib.rs -o kernel.elf
```

The linker script parser extracts:
- `ENTRY(symbol)` — entry point symbol
- `. = 0xFFFFFFFF80000000;` — base address

### Built-in Macros

| Macro | Description |
|-------|-------------|
| `println!()` / `eprintln!()` | Console output via SYS_WRITE |
| `format!()` | String formatting |
| `vec![]` | Vector construction |
| `assert!()` / `assert_eq!()` | Assertions (no-op in release) |
| `env!("VAR")` | Compile-time environment variable |
| `option_env!("VAR")` | Optional compile-time env var |
| `include_bytes!("path")` | Compile-time file inclusion (bytes) |
| `include_str!("path")` | Compile-time file inclusion (string) |
| `cfg!(pred)` | Compile-time cfg predicate check |
| `concat!("a", "b")` | Compile-time string concatenation |
| `stringify!(tokens)` | Token stringification |
| `line!()` / `column!()` / `file!()` | Source location |
| `module_path!()` | Module path |
| `compile_error!("msg")` | Compile-time error |

### Runtime Intrinsics

crust links the following runtime stubs into executables:

| Symbol | Purpose |
|--------|---------|
| `__anyrc_alloc` | Heap allocation (sbrk-based) |
| `__anyrc_dealloc` | Deallocation (no-op for sbrk) |
| `__anyrc_realloc` | Reallocation (copy-based) |
| `__anyrc_vec_push` | Vector growth + push |
| `__anyrc_vec_pop` | Vector pop |
| `__anyrc_vec_free` | Vector memory reclamation |
| `__anyrc_string_*` | String operations via Vec |
| `__anyrc_println` | Console output |
| `memcpy` | Memory copy (compiler_builtins) |
| `memmove` | Overlapping memory copy |
| `memset` | Memory fill |
| `memcmp` | Memory comparison |
| `bcmp` | Byte comparison |
| `strlen` | String length |

## Supported Rust Subset

**Included:**
- Functions, structs, enums (with data), impl blocks, traits
- Generics with trait bounds and where clauses
- Lifetimes (`'a`, `'static`, elision)
- Pattern matching (`match`, `if let`, `while let`)
- Closures (non-capturing)
- `unsafe` blocks, raw pointers, `as` casts
- `macro_rules!` declarative macros
- `#[derive(...)]` for built-in traits (Copy, Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)
- `#[repr(C)]`, `#[repr(C, packed)]`, `#[repr(transparent)]`
- `#[cfg(...)]` conditional compilation with `not`, `any`, `all`
- `#[no_mangle]`, `#![no_std]`, `#![no_main]`
- `#![feature(...)]` (accepted for compatibility)
- Inline assembly (`asm!`)
- Module system (`mod`, `use`, `pub`, `pub(crate)`, `crate`, `super`)
- `const`, `static`, `const fn`
- Operator overloading via traits
- `for` loops, ranges, labeled loops
- Associated constants, array indexing, `.len()`
- `dyn Trait` (trait objects with virtual dispatch)
- Atomic types (`AtomicU32`, `AtomicU64`, `AtomicBool`)
- `extern "C"` blocks and functions

**Not included:**
- `async`/`await`
- Proc macros
- GATs (Generic Associated Types)
- Const generics

## Output Formats

| Format | Flag | Description |
|--------|------|-------------|
| Executable | `--emit exe` | Linked ELF64 binary (default) |
| Object | `--emit obj` | Relocatable ELF64 .o file |
| Rlib | `--emit rlib` | Rust library (ELF + metadata) |
| MIR dump | `--emit mir` | Textual MIR for debugging |
| HIR dump | `--emit hir` | HIR text (stub) |
| Assembly | `--emit asm` | x86-64 assembly (stub) |

### Rlib Format

`.rlib` files are binary archives: `[obj_size:4][obj_bytes][metadata_bytes]`

Metadata contains: crate name, version, exported symbols, dependency list.
Format header: `ARCM` (crust metadata).

---

# ccargo — Rust Build System for anyOS

ccargo is a Cargo-compatible build tool for anyOS that wraps the crust compiler, providing dependency resolution, build scripts, feature management, incremental compilation, and project scaffolding.

## Project Structure

```
bin/acargo/src/
├── main.rs           CLI entry point and command dispatch
├── build.rs          Build engine with build script + fingerprint integration
├── manifest.rs       Cargo.toml parsing and manifest data model
├── toml.rs           Custom TOML parser (no external dependencies)
├── resolve.rs        Dependency resolution and topological sorting
├── build_script.rs   Build script (build.rs) execution and output parsing
├── workspace.rs      Workspace discovery and member resolution
├── fingerprint.rs    Incremental compilation via mtime fingerprinting
├── jobs.rs           Parallel job scheduling framework
├── scaffold.rs       Project scaffolding (new/init)
└── fs.rs             File system operations wrapper
```

## CLI Usage

```
ccargo <COMMAND> [OPTIONS]

Commands:
  build, b              Compile the current package
  run                   Build and run the binary
  check, c              Check for errors without producing output
  test, t               Build and run tests
  bench                 Build and run benchmarks
  new <name>            Create a new package
  init [dir]            Initialize package in existing directory
  clean                 Remove build artifacts
  fetch                 Download registry dependencies
  update                Update registry dependencies to latest
  search <query>        Search crates.io
  tree                  Display dependency tree
  metadata              Output package metadata as JSON
  doc                   Generate documentation
  help                  Print help

Options:
  --release, -r          Build with optimizations
  --verbose, -v          Show detailed output
  --features, -F <LIST>  Comma-separated features to enable
  --all-features         Enable all features
  --no-default-features  Disable default features
  --target <SPEC>        Target specification
  --jobs, -j <N>         Number of parallel jobs
  --lib                  Create a library project (with new/init)
  --                     Pass remaining args to the binary (with run)
```

## Package Registry (crates.io)

ccargo downloads dependencies from crates.io when no `path` is specified:

```toml
[dependencies]
serde = "1.0"                          # Fetched from crates.io
serde_json = { version = "1.0" }       # Also from crates.io
anyos_std = { path = "../../libs/stdlib" }  # Local path (preferred)
```

### How it works

1. **Sparse Index**: ccargo fetches crate metadata from `https://index.crates.io/` using the RFC 2789 sparse index protocol
2. **SemVer Resolution**: Finds the newest non-yanked version matching the requirement (`^1.0` → latest `1.x.y`)
3. **Download**: Fetches `.crate` files from `https://static.crates.io/crates/{name}/{name}-{version}.crate`
4. **Extract**: Decompresses gzip tar archives using libzip
5. **Cache**: All files cached in `/System/var/ccargo/registry/`
6. **Lock**: Resolved versions written to `Cargo.lock` for reproducible builds

### itoa 1.0.19 on anyOS

On 28 December 2026 the [guest test](../../tests/compat/anyrc_maybe_uninit.py)
ran in an x86-64 VM with anyOS 0.5.7397. The test replaced only the compiler
tool in the guest with `ccargo` 0.2.0 (invoked as `acargo`) and its built-in
`anyrc` 0.1.0, built from the 0.6.7867 sources with the
[#2492](https://github.com/brianmayclone/anyos/issues/2492) fixes.

- `acargo fetch` downloaded itoa 1.0.19 from crates.io. The build compiled
  the library and the caller separately. Earlier builds crashed or produced
  empty lines or missing digits. With the fixes, `acargo run --format elf`
  printed `-12345`, `0` and `-2147483648` on separate lines and exited with code 0.
- A second program verified that a `MaybeUninit<u8>` occupies one byte and
  that five elements occupy five bytes with a one-byte stride.

The test covers signed 32-bit formatting. Other integer widths, a full
0.6.7867 guest and physical hardware were outside this run.

### Primitive method checks on anyOS

On 28 December 2026 an x86-64 VM running anyOS 0.6.7900 used a test
build of `ccargo` 0.2.0 with `anyrc` 0.1.0 and the
[#2498](https://github.com/brianmayclone/anyos/issues/2498) changes.
The compiler ran through `acargo`. A program passed `u8::is_ascii_hexdigit`
to a generic function and correctly accepted `F` and rejected `g`.
A second build called `n.nonexistent()` on a `u8` and discarded the result.
The compiler reported the method name and receiver type and exited with code 1.

Two more programs ran on the same VM. One checked that `3u8.checked_shl(7)`
returned `Some(128)` and `(-8i32).checked_shr(2)` returned `Some(-2)`.
Shifts by 8 on a `u8`, 32 on an `i32` and 65 on a `u64` returned `None`.
A zero shift preserved the `u64` value. The other program verified that
`false.then_some(f())` evaluated `f` once and returned `None`, and that
`true.then_some((2, 3))` preserved both values.

A fifth program checked `saturating_add_unsigned`. Starting at `i8::MIN`,
adding 0, 200 or 255 returned -128, 72 or 127 respectively. Adding 2 to
`-3i32` returned -1. Adding `u32::MAX` to `-3i32` and adding
`9223372036854775807u64` to `1i64` each returned the signed type’s maximum.

A sixth program verified the floor square root for every `u8` value, for
`46340²` and its two neighbours as `i32`, and for `i64::MAX` and `u64::MAX`.
The two maxima gave 3037000499 and 4294967295 respectively.

A separate program called `(-1i64).isqrt()`. On x86-64, negative input
executes `ud2` without invoking a Rust panic handler or unwinding the stack.
Linux reported SIGILL. The anyOS VM recorded signal 132 (SIGILL) and
launched the crash dialog. The first test timed out looking for a normal
exit code. A repeat matched the thread ID and instruction address in the
fault and crash report.

Another guest program imported two variants inside a function with
`use device::State::{Ready as Active, Count as Total}`. It constructed
`Active` and `Total(7)` and verified that the two results added up to 17.
The [probe](../../tools/anyrc-hosttests/tests/patterns.rs) used qualified
names in the match arms.

Two further guest programs used aliases in the patterns themselves.
Matching `Idle`, `Ready` and `Count(7)` against `Active`, `Total(n)` and
the catch-all arm gave 1, 2 and 7 respectively. Before the fix, the first
arm handled all three inputs. A lowercase alias, `enabled`, matched
`Flag::On` and left `Flag::Off` to the catch-all arm.

Three [negative tests](../../libs/anyrc_tests/tests/05_typeck.rs) used
enums A and B with identically named variants. In the VM, `acargo build`
rejected A’s unit and tuple variants in patterns matching a B, and A’s
unit variant when matching a borrowed B. Each build reported
`expected B, found A` and exited with code 1. These checks cover known
enum types. Unresolved types still depend on inference.

The [host tests](../../tools/anyrc-hosttests/tests/number_methods.rs) also
check unknown methods on signed integers, characters, booleans and a borrowed
integer. The diagnostic covers receivers with a known integer, character or
boolean type. Floating-point methods and a full system library build remain
outside this check. No physical hardware was tested.

### Conditional callbacks on booleans

On 28 December 2026, `acargo run --format elf` in the anyOS 0.6.7900
x86-64 VM (22acbee0c433) ran the [lazy_then test](../../tools/anyrc-hosttests/tests/number_methods.rs)
with `ccargo` 0.2.0 and `anyrc` 0.1.0 for #2498. A counter stayed at zero
after `false.then(evaluated)` returned `None`. With `n = 5`,
`true.then(|| (evaluated(), n))` returned `Some((7, 5))` and the counter
reached one. The separate `false.then_some(evaluated())` test again
confirmed one call and a result of `None`.

### Unsigned conversions with a known target type

On 28 December 2026 the anyOS 0.6.7900 x86-64 VM (22acbee0c433)
ran the [conversion probes](../../tools/anyrc-hosttests/tests/number_methods.rs)
through `acargo` with `ccargo` 0.2.0 and `anyrc` 0.1.0 for #2498.
Array assignments converted `false` and `true` to bytes 0 and 1.
The function returning `true` ran once. A `u16` field preserved the
value 255 from a `u8`, and a `u64` variable preserved `u32::MAX`.
An explicit trait implementation on `u8` returned 13 for input 3.
A struct's own method returned 4 for input 3. The compiler rejected
a conversion from `u16` to `u8` during `acargo build`.

The built-in path requires a known target of `u8`, `u16`, `u32` or `u64`.
It accepts booleans and unsigned integers from the same list that fit
without narrowing. These probes do not establish general `Into` support.

### CPUID across crates on x86-64

On 28 December 2026, `acargo run --format elf` in the anyOS 0.6.7900 VM
built `core` 0.1.0 and a separate caller with `ccargo` 0.2.0 and `anyrc`
0.1.0 ([#2498](https://github.com/brianmayclone/anyos/issues/2498)).
The caller used `core::arch::x86_64::__cpuid_count` and verified that two
queries of leaf zero returned the same four nonzero values. It printed
`OK` and exited successfully using the normal guest linker.

The [Linux x86-64 test](../../tools/anyrc-hosttests/tests/cpuid.rs)
compared EAX, EBX, ECX and EDX with the host compiler’s CPUID helper for
leaf/subleaf pairs (0, 0), (7, 0) and (7, 1). It also checked that the
call preserved all 64 bits of RBX. The host linker required an explicit
`core::` prefix on the library symbols, added with `objcopy`. The register
comparison was a host test. No physical anyOS machine was tested.

### Array length diagnostics inside vector macros

On 29 December 2026 the anyOS 0.6.8375 x86-64 VM (6fe6ecbe7f40)
ran `acargo build` on three nested fixed arrays for #2618. The
[host test](../../libs/anyrc_tests/tests/05_typeck.rs)
checks the same expressions in `vec!` and `alloc::vec!`. A fixed array
inside a vector still needs a constant length. The guest marked
`cap` at line 2, column 24, `max` at line 3, column 31 and the full
`cap * max` at line 4, column 24. Replacing the lengths with 2, 3 and 4
allowed the build to finish. These checks cover source tokens in a
single file. The parser reconstructs nested delimiters without their
original positions. The guest did not run the resulting program.

### Repeating a vector element at run time

On 29 December 2026 the anyOS 0.6.8375 x86-64 VM (6fe6ecbe7f40)
built separate `core` and `alloc` crates for #2617. The
[vector test](../../tools/anyrc-hosttests/tests/vec_repeat.rs)
printed `OK` under `acargo run --format elf`. It checked that
`vec![value; count]` evaluates the value first and the count second,
once each, for lengths 0, 1 and 4. Changing the source variable
inside the count expression left the saved value intact. The test
also read signed and unsigned elements, changed a middle word and
checked both fields of repeated two-word arrays.

The guest rejected a boolean count, a 128-bit element and a fixed
array with a run-time length. Only the Linux host checked the x86-64
invalid-instruction trap for allocation size overflow and indexing
at the end of empty and nonempty vectors. The implementation covers
integers, booleans, characters and fixed arrays of those scalars
that occupy 1, 2, 4 or 8 bytes in total. General cloning and destruction
are outside this test. Building `pwd` still encounters the separate
`Vec::resize` type errors in `sys::threads` and `env::value` (#2573).

### Volatile integer reads and little-endian bytes

On 29 December 2026 the anyOS 0.6.7900 x86-64 VM (22acbee0c433)
used `ccargo` 0.2.0 and `anyrc` 0.1.0 with a separately built `core`
for #2498. Three programs printed `OK` under `acargo run --format elf`.
The [volatile read tests](../../tools/anyrc-hosttests/tests/volatile.rs)
read local values of types `u8`, `i16`, `u32` and `u64` and split
`0x67458312u32` into bytes 12, 83, 45 and 67 in hexadecimal order.
The [integer test](../../tools/anyrc-hosttests/tests/number_methods.rs)
checked `to_le_bytes` on an unsigned byte, a negative 16-bit value
and a 64-bit value with its high bit set.

With `acargo build`, the isolated [primary_work_area](../../libs/stdlib/src/display.rs)
function compiled. The compiler rejected returning a volatile `u32` read
as a boolean and matching its four bytes against a two-element pattern.
Only the Linux host tested one-, two- and four-byte reads immediately
before an inaccessible page. The guest did not read the compositor's
shared page. These checks cover neither hardware registers nor aggregate
or 128-bit reads.

### Selecting a function with an if expression

On 29 December 2026 the anyOS 0.6.7900 x86-64 VM (22acbee0c433)
ran [choose_function](../../tools/anyrc-hosttests/tests/calls.rs)
via `acargo run --format elf` with `ccargo` 0.2.0 and `anyrc` 0.1.0 for #2498.
Both branches selected a function taking two strings by reference and
two unsigned integers. The calls returned 12 and 34. The program printed
`OK` after checking the combined value 1234.

Four [negative cases](../../libs/anyrc_tests/tests/05_typeck.rs) used
`acargo build`. The compiler rejected mismatches in parameter type,
return type, argument count and calling convention. The first guest
fixture omitted `extern "C"` and compiled two compatible Rust functions.
All five checks passed after correcting the fixture with the same compiler.
Coverage is limited to safe, non-generic free functions using the default
Rust ABI. These tests did not start a shell job or run on physical hardware.

### Qualified return types from a separate crate

On 29 December 2026 the anyOS 0.6.7900 x86-64 VM (22acbee0c433)
used `acargo build` with `ccargo` 0.2.0 and `anyrc` 0.1.0 for #2498.
Three programs depended on a separately compiled `core` and defined
a local `Result<T>` with their own error type. A Display implementation
returning `fmt::Result` compiled with both `write_str` and `write!` in
its match arms. A second implementation returning `core::fmt::Result`
compiled with `write!`. Changing that return type to the local `Result<()>`
produced the expected mismatch between `error::Error` and `core::fmt::Error`.
These were compile checks only. Formatting at runtime and physical hardware
remain untested by these cases.

On the Linux host the compiler also accepted the original
[`error.rs`](../../libs/stdlib/src/error.rs) in an isolated module.
The [type checks](../../libs/anyrc_tests/tests/05_typeck.rs) cover a
later module's integer alias, a local boolean alias with the same name,
and a module import under another name.

### Borrowing the rest of a slice

On 29 December 2026 the anyOS 0.6.7900 x86-64 VM (22acbee0c433)
ran three [pattern probes](../../tools/anyrc-hosttests/tests/patterns.rs)
with `acargo run --format elf`, `ccargo` 0.2.0 and `anyrc` 0.1.0 for #2498.
All three printed `OK`. The recursive string test passed the remainder of
`["!", ref rest @ ..]` to the same function as a slice of strings.
Two integer tests checked explicit and implicit middle slices, including
an empty middle. The explicit test also took the fallback arm for a
one-element slice.

Eight [compile-only cases](../../libs/anyrc_tests/tests/05_typeck.rs)
used `acargo build`. A two-element array with an empty middle and a
mutable reborrow through `&mut &mut [u8]` compiled. The compiler rejected
two fixed elements on both `[u8; 1]` and `&&[u8; 1]`, an exact-length
mismatch, two rests, and mutable reborrows through `&&mut [u8]` and
`&mut &[u8]`. These checks leave const-generic lengths and the type of
a by-value array remainder open. No physical hardware was tested.

### Encoding a character into a UTF-8 buffer

On 29 December 2026 the anyOS 0.6.7900 x86-64 VM (22acbee0c433)
ran the [UTF-8 probes](../../tools/anyrc-hosttests/tests/encode_utf8.rs)
via `acargo run --format elf` with `ccargo` 0.2.0 and `anyrc` 0.1.0
for #2498. The first program checked NUL, Ä, €, and 😀 in an eight-byte
buffer, including the first untouched byte after each encoding.
The second passed a mutable slice of exactly four bytes for U+10FFFF.
Both printed `OK`. Encoding € into two bytes triggered `ud2` before
writing. The guest reported SIGILL (132) with matching user thread ID
and instruction address. This path has no Rust panic handler or unwinding.

A separate Linux host comparison against Rust nightly-2026-06-11 covered
all 1,112,064 Unicode scalar values. The bytes, returned length, starting
pointer and untouched suffix matched. No physical anyOS machine was tested.

### Unicode lowercase conversion

On 28 December 2026, the anyOS 0.6.7900 x86-64 VM (22acbee0c433)
ran three programs with `acargo run --format elf`, `ccargo` 0.2.0 and
`anyrc` 0.1.0 ([#2498](https://github.com/brianmayclone/anyos/issues/2498)).
The method, function argument and separately built library all produced
`i` followed by U+0307 for `İ`, mapped `Σ` to `σ` and preserved `中`.
Repeated calls to `next()` after the last character returned `None`.
All three programs printed `OK`. No physical anyOS machine was tested.

The [host tests](../../tools/anyrc-hosttests/tests/lowercase.rs) cover
these cases. A separate host comparison checked all 1,112,064 Unicode
scalar values against Rust nightly-2026-06-11 (Unicode 17.0.0). Two runs
of the generator produced identical files. The host build embeds the
mappings in the compiler. Rebuilding anyrc inside anyOS remains untested
because guest acargo emulates build scripts.

The original `sort_key("ÄÖÜß")` from `libs/stdlib/src/names.rs` compiled
in the VM but the test program faulted at address zero (SIGSEGV) before
printing the expected `aouss`. The command timed out. A separate host
probe of `"Ab".chars().flat_map(twice)` returned a sum of 0 instead of
326. Iteration through this chain remains open.

### Iterating over borrowed strings

On 29 December 2026 the anyOS 0.6.8375 x86-64 VM (6fe6ecbe7f40)
ran four [host test cases](../../tools/anyrc-hosttests/tests/chars.rs)
with `acargo run --format elf` and separately compiled `core` and `alloc`
([#2564](https://github.com/brianmayclone/anyos/issues/2564)).
All four printed `OK`. The loop over `"Ab".chars()` summed to 163.
The borrowed string `"Aä中🦀"` summed to 149714. Direct `next()` calls
returned each scalar in order and returned `None` on empty input and
repeatedly after exhaustion. A separate countdown iterator summed to 6.

The loop checks cover a concrete iterator passed by value with a
`next(&mut self)` method returning `Option<T>`. The host lexer tests
also check Unicode in ordinary and raw strings. The adapter and complete
sort key described above remain separate checks.

### Version Requirements (Cargo-compatible)

| Syntax | Meaning |
|--------|---------|
| `^1.2.3` or `1.2.3` | >=1.2.3, <2.0.0 (caret, default) |
| `^0.2.3` | >=0.2.3, <0.3.0 |
| `~1.2.3` | >=1.2.3, <1.3.0 (tilde) |
| `=1.2.3` | Exactly 1.2.3 |
| `>=1.0, <2.0` | Explicit range |
| `*` | Any version |

### Commands

```bash
ccargo fetch          # Download all registry dependencies
ccargo update         # Re-resolve to latest compatible versions
ccargo search serde   # Search crates.io
```

### Cache Layout

```
/System/var/ccargo/registry/
├── index/            # Sparse index cache (NDJSON per crate)
│   ├── se/rd/serde
│   └── to/ki/tokio
├── cache/            # Downloaded .crate archives
│   ├── serde-1.0.193.crate
│   └── tokio-1.35.0.crate
└── src/              # Extracted source directories
    ├── serde-1.0.193/
    │   ├── Cargo.toml
    │   └── src/
    └── tokio-1.35.0/
```

### Cargo.lock

ccargo generates and respects `Cargo.lock` for version pinning:

```toml
version = 3

[[package]]
name = "serde"
version = "1.0.193"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "abcdef..."
```

Use `ccargo update` to refresh locked versions.

## Feature Resolution

ccargo resolves features from `[features]` in Cargo.toml:

```toml
[features]
default = ["logging"]
logging = []
kunit = []
debug_verbose = []
```

```bash
ccargo build --features kunit,debug_verbose
ccargo build --all-features
ccargo build --no-default-features --features kunit
```

Features are translated to `--cfg feature="name"` flags for crust.

## Build Scripts

ccargo executes `build.rs` files, parsing `cargo:` directives:

| Directive | Effect |
|-----------|--------|
| `cargo:rustc-cfg=FLAG` | Add cfg flag to compilation |
| `cargo:rustc-link-arg=ARG` | Add linker argument |
| `cargo:rustc-link-lib=LIB` | Link against library |
| `cargo:rustc-link-search=PATH` | Add library search path |
| `cargo:rustc-env=KEY=VALUE` | Set compile-time environment variable |
| `cargo:rerun-if-changed=PATH` | Rebuild if file changes |
| `cargo:rerun-if-env-changed=VAR` | Rebuild if env var changes |
| `cargo:warning=MESSAGE` | Print warning during build |

Build scripts receive these environment variables:
- `CARGO_MANIFEST_DIR` — directory containing Cargo.toml
- `OUT_DIR` — output directory for build script artifacts
- `TARGET` — target triple (e.g. `x86_64-anyos`)
- `HOST` — host triple
- `PROFILE` — `debug` or `release`
- `OPT_LEVEL` — optimization level

## Incremental Compilation

ccargo uses mtime-based fingerprinting to skip unchanged crates:

1. Before compiling, checks if output artifact exists and is newer than all source files
2. Computes a hash of compile options (opt level, cfg flags, features)
3. Compares against stored fingerprint
4. If fresh, skips compilation and reports "Fresh" status

Fingerprint files are stored in `target/{profile}/.fingerprint/`.

## Conditional Compilation

ccargo automatically generates cfg flags:
- `target_arch="x86_64"` (or `"aarch64"` with `--target`)
- `target_pointer_width="64"`
- `target_endian="little"`
- `target_os="anyos"`
- `feature="name"` for each active feature

## Workspace Support

ccargo discovers workspace roots by walking up from the current directory:

```toml
[workspace]
members = ["kernel", "libs/*", "bin/*"]
exclude = ["third_party"]
```

Member directories are resolved via glob patterns (`*` expansion).

## Dependency Tree

```bash
ccargo tree
```

Output:
```
my_project v0.1.0
├── anyos_std v0.1.0
│   └── libheap v0.1.0
└── libanyui_client v0.1.0
    └── dynlink v0.1.0
```

## Building the Kernel

To build the anyOS kernel with ccargo from within anyOS:

```bash
cd /System/src/kernel
ccargo build --release --target x86_64-anyos \
  --features debug_verbose
```

The kernel build process:
1. ccargo resolves the kernel's Cargo.toml (no external dependencies)
2. Executes `build.rs` which emits:
   - `cargo:rustc-link-arg=<asm_object>` for assembly objects
   - `cargo:rustc-link-arg=-T<linker_script>` for the linker script
   - `cargo:rustc-env=ANYOS_VERSION=<version>`
3. Compiles all kernel modules with cfg flags for target architecture
4. Links with the linker script and assembly objects

## Self-Hosting

crust is designed to eventually compile itself and the anyOS kernel within anyOS:

| Milestone | Description | Status |
|-----------|-------------|--------|
| M1 | Compile "Hello World" to ELF | Done |
| M2 | Structs, enums, generics, traits | Done |
| M3 | Compile `core` library | In progress |
| M4 | Compile `alloc` (Vec, Box, String) | In progress |
| M5 | Self-hosting on Linux | Planned |
| M6 | Self-hosting on anyOS | Planned |
| M7 | Compile anyOS kernel on anyOS | Planned |

## Syntax Highlighting

anyrc source files use the `.rs` extension. The anyOS Studio editor provides full Rust syntax highlighting via `syntax/rust.syn`, including keywords, types, builtins, comments, strings, and number literals.
