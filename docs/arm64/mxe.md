# Native ARM64 MXE in anyOS

Run from the repository root on AArch64 Linux with the cached dependencies
and toolchain for the ARM64 image, Rust stable for the static Linux host,
and Clang and ld64.lld for the Mach-O programs. The examples use the headers
and libraries in this checkout. No Apple SDK or external applications are needed.

```sh
export CARGO_NET_OFFLINE=true JOBS=2
python3 -B scripts/arm64/build-mxe-guest.py --jobs 2 --full --output .work/mxe-full
bash scripts/arm64/build-kernel.sh arm64
bash scripts/arm64/build-image.sh --mxe .work/mxe-full --output build/arm64/anyos-mxe.img
python3 -B tests/compat/mxe_native_arm64.py --full --log build/arm64/mxe.serial
```

Use `--kernel PATH` on the last command to reuse a compatible verbose ARM64
kernel. For just the six console cases omit both `--full` flags and use a
separate staging directory and disk. Both builders update existing contents.
Use `--reset` only with a disposable image, since it discards guest changes.

The first command also runs the programs on Linux. The final command boots
a temporary QEMU snapshot without networking, with four CPUs and `-cpu max`
for LSE and LRCPC instructions. It signs in as the standard desktop user
and runs the following commands in Terminal.

* `mxe-check` returns 42 on success. It checks thin ARM64 and universal
  Mach-O files, rejects an Intel-only image and a truncated universal image,
  and checks thread-local storage including the guest MXTP path.
* `mxe run /System/mxe/tests/pages-arm64` compares four page-size interfaces
  and runs 100 versions of a generated ARM64 function. It alternates write
  and execute access while keeping both adjacent pages writable.
* `mxe run /System/mxe/tests/foundation-arm64` exercises Foundation strings
  and Objective-C dispatch.
* `mxe run /System/mxe/tests/appkit-arm64` opens a window and closes it
  automatically. The test checks that the compositor presented a 320×100
  window belonging to that MXE process. Direct host execution checks window
  state alone.

The last three commands require the full tree and should each return zero.
The existing `tests/compat/mxe_arm64.py` exercises translation on x86-64.

## Undo while editing a table cell

Use the full MXE tree and disk above. Set `KERNEL` to an existing verbose
ARM64 kernel. Run each case in its own guest.

```sh
python3 -B tests/compat/mxe_frameworks_arm64.py .work/mxe-full/System/mxe --kernel "$KERNEL" --case sort-input
python3 -B tests/compat/mxe_frameworks_arm64.py .work/mxe-full/System/mxe --kernel "$KERNEL" --case cell-typing
```

The first case passes. It submits `oak` and checks undo and redo of the
committed model value. The second reproduces a failure in the active
editor. It types `oax`, sends Ctrl+Y twice and Ctrl+Shift+Y once, then
types `k` and presses Enter. The expected intermediate values are `oa`,
`o` and `oa`. The guest reports `cell mismatch: expected oak, got oaxk`
and the probe returns 212 in `tests/mxe/frameworks-arm64.m`.

In `libs/libanyui/src/controls/data_grid.rs`, `handle_key_down` keeps
unsubmitted text in `edit_buffer`. Its Ctrl shortcuts support
selection and clipboard operations. The handler consumes the undo and redo keys
without updating the buffer. Enter or Tab calls `commit_edit` and
returns `SUBMIT`. In `system/mxe/appkit/table.m`, the `ACTION_SUBMIT`
path stores the edited value in the model. The model's undo history
therefore cannot recover individual keystrokes inside that buffer.

## Optional Node checks

Use a local Darwin ARM64 Node executable and a full MXE build. The scripts do
not fetch Node. Each invocation checks file operations, a worker calculation,
a child Mach-O process returning 42 and an HTTP exchange on 127.0.0.1.

```sh
bash scripts/arm64/check-mxe-node.sh .work/mxe-full/System/mxe "$NODE"
python3 -B tests/compat/mxe_node_arm64.py --node "$NODE" --log build/arm64/node.serial
```

The Linux test runs each case under bubblewrap with a private network
namespace. The guest test copies the disk before adding Node and the test
script. It boots a QEMU snapshot without a network adapter and checks
`--version` before running the probes. Use `--host PATH` to replace the MXE
host only in that temporary guest. The Linux script takes this override as
its optional third argument.

Checked on 28 December 2026 with Node.js 26.15.1 for macOS on ARM64, in an
emulated ARM64 guest without network adapter: version, files, worker, child
process and HTTP on 127.0.0.1.
