# JavaScript execution on anyOS x86-64

## What runs today

`JsEngine::execute_source` tokenizes and parses JavaScript. The bytecode
compiler in `src/compiler.rs` then produces a `Chunk` containing
`Op` instructions, constants, line information and inline caches.
`Vm::execute` installs the frame and `Vm::run` dispatches the instructions.
Calls can also enter native Rust built-ins. The small arithmetic templates
in `src/vm/call/numeric.rs` are compiled into the program ahead of time.
They match existing bytecode and numeric operands. There is no JavaScript
machine-code emitter, executable code cache or JavaScript AOT binary format.

The interpreter now recognizes short sequences while dispatching them.
The original bytecode and branch destinations remain intact.

* Direct local reads can consume one or two ordinary data properties, a
  plain array length, or a numeric subscript held in another local.
* An assignment followed by Pop can move the value into a writable data
  descriptor or a new ordinary property. New properties still use
  `JsObject::set`, which maintains property order and shape IDs.
* Numeric comparisons immediately followed by a conditional jump can
  compute the branch without creating temporary operand-stack entries.

The guards in `src/vm/fusion.rs` check current values and descriptors.
Accessors, proxies, write hooks, non-extensible receivers, captured cells,
special array descriptors and conversions use the existing interpreter
whenever the shortcut would change observable behavior. The guards in
`Vm::can_fuse` reject a shortcut across a step-limit poll or while tracing
individual stack operations. Logical steps include the consumed instructions.

## Measuring dispatch

The optional Cargo feature `dispatch-profile` adds per-VM counters.
With the feature disabled, the VM has neither the counters nor the
instrumentation branch. With it enabled, only a VM that opts in allocates
the table. For 112 instruction kinds the table occupies 100,352 bytes.
No source, property names or operand values are recorded.

```rust
engine.vm().profile = Some(Default::default());
let result = engine.eval(source);
let profile = engine.vm().profile.take().unwrap();
let dispatches = profile.dispatches;
let pairs = profile.pairs();
```

Pairs are successive dispatches, including transitions across calls,
returns and reentry. A frequent pair is a lead for investigation. It can
straddle two different frames, so it need not describe adjacent code in a
single chunk. The separate host variable `LIBJS_PROFILE_STEPS` prints a
stack and bytecode excerpt when execution reaches the step limit.

Run from the repository root with the project's nightly toolchain. These
commands run library tests only. The first run measures elapsed time and
the second gathers dispatch counts. Keep timing and counting separate.

```sh
out="$PWD/build/diagnose/libjs-dispatch"
mkdir -p "$out"
export CARGO_TARGET_DIR="$out/target" RUST_MIN_STACK=16777216
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libjs/Cargo.toml" \
    --release --locked --features anyos_std/host --test dispatch \
    -- --include-ignored --nocapture --test-threads=1 >"$out/time.log" 2>&1
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libjs/Cargo.toml" \
    --release --locked --features anyos_std/host,dispatch-profile --test dispatch \
    -- --include-ignored --nocapture --test-threads=1 >"$out/counts.log" 2>&1
```

### Isolated comparison

The measurements below are medians from 15 alternating runs of two x86-64
release builds using rustc 1.98.0-nightly (485ec3fbc). Both copies shared
the same library sources except for the interpreter shortcuts. The comparison
excluded concurrent changes to the call path. The workloads in
`tests/dispatch.rs` time compilation and execution, then validate the
return value outside the timed interval. Each logical step count
was identical in both builds.

| Probe | Logical steps | Dispatches before | Dispatches after | Before, ms | After, ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rebuild and compare rows | 1,684,163 | 1,624,646 | 1,027,715 | 42.285 | 32.196 |
| Scan and total row fields | 4,112,250 | 3,228,110 | 1,944,279 | 29.692 | 17.195 |
| Repeated input handler | 2,580,071 | 2,340,826 | 1,801,813 | 25.642 | 20.338 |

The median per-run total fell from 97.651 to 69.838 ms (28.5%).
The existing seven `interpreter_mix` probes fell from 122.972 to 99.755 ms
(18.9%). The tests exercise synthetic JavaScript operations. End-to-end
Speedometer measurements require a separate guest run and include rendering,
scheduling and other costs.

## Indexed properties

`JsArray` keeps its logical length separate from the number of present
indices. The `Elements` container starts with a deque of consecutive
index/value pairs. Direct lookup subtracts the first index. This handles
leading holes, front removal during enumeration and large isolated
indices without reserving the full logical length. An interior hole
switches storage to an ordered sparse map. Clearing the array resets
the storage. All storage modes expose only present entries in ascending
index order, including explicitly stored `undefined`.

The DOM bindings edit dense lists of children with `remove_and_shift`
and `insert_and_shift`. These operations move elements in place and
renumber the suffix. Arrays with holes retain the sparse algorithm.
The `push` built-in can append directly when the array has no special
properties, its prototypes have the initial shapes, and the final length
fits in 32 bits. Other receivers use ordinary property assignment so
setters, non-writable length descriptors and partial writes remain visible.

Run the isolated consistency checks and two manual probes from the
repository root. These tests run only the library.

```sh
export CARGO_TARGET_DIR="$PWD/build/diagnose/array-tests" RUST_MIN_STACK=16777216
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libjs/Cargo.toml" \
    --release --locked --features host --test array_storage \
    -- --include-ignored --nocapture --test-threads=1
```

In 15 alternating x86-64 release runs, the median time for 500 passes
over 512 indexed values fell from 133.039 ms to 76.243 ms. Both runs
executed 10,273,250 logical VM steps. A separate direct library test
of 10,000 remove/insert pairs on a 100-element list fell from 58.425 ms
to 0.498 ms. This latter test isolates the storage used by the DOM.
It excludes JS dispatch, DOM event delivery, layout and painting.

## Native execution boundary

The native API in `libs/stdlib/src/process.rs` exposes size-based mappings.
It currently has no supported transition from writable non-executable
memory to read-only executable memory. The separate LXE entry point
`linux_mprotect` in `kernel/src/syscall/linux/memory.rs` currently checks
length without applying the requested permissions. It cannot provide such
a transition for Surf.

For now, extend the statically compiled Rust templates only where dispatch
measurements and differential tests justify them. Keep dynamic source as
data. Any future x86-64 JIT needs a validated W^X publication API, no
writable alias of published code, cross-CPU permission synchronization,
and safe retirement after the last active invocation. Before executing a
generated block the runtime must also validate the input types, preserve
exception and step-limit boundaries, and know the bytecode position and
stack state for every fallback. Without that contract, keep running the
ordinary interpreter.
