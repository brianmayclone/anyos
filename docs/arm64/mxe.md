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
