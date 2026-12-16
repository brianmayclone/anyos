# Linux desktop binaries and large ELF images under LXE

These tests use an anyOS x86-64 guest. The host needs a built tree, KVM, QEMU,
OVMF, Python 3 and a C compiler with static glibc. All guest installations use
private 4 GiB images. The first boot downloads Debian packages. Verification
boots that image with QEMU snapshots and restricted networking. No host X
server, host browser profile or graphical host program is involved.

## Debian X11 clients

From the repository root, run

```sh
python3 tests/compat/linux_gui.py --output build/lxe-proof
python3 tests/compat/linux_gui.py --image build/lxe-proof/guest.img --namespace-test --output build/lxe-replay
rustc --edition 2021 --test tests/compat/x11_protocol.rs -o build/x11_protocol
build/x11_protocol
```

Use `--qemu build/diagnose/kvm` if that local KVM wrapper is available, or
supply `--ovmf`, `--build` and `--kernel` as needed for a fresh image.
The image includes two 448 × 256 test pictures and statically linked Linux
probes. `--viewer feh` or `--viewer xloadimage` runs one viewer in isolation.

* `linux_mmap.c` asks the eager ELF loader to execute `elf_reserve.c`,
  whose BSS alone requires 8 GiB. It checks for `ENOMEM` in the 6 GiB guest
  and immediately retries exec with a normal binary. It also checks UID
  and GID across exec, the x86-64 file descriptor ABI, discarding private
  anonymous memory after a protection change and rejection of unsupported
  namespace flags. Revisit the reservation test when PT_LOAD becomes lazy.
* The mapped-file checks exercise `pwrite` visibility after `mremap`
  and the lifetime of an unlinked shared memory object. For the optional
  [SQLite regression](linux_sqlite.c), install the static SQLite development
  library on the build host and add `--sqlite-test` when creating the image.
  Run it with the same option on replay. The guest runs with and without
  file mapping, reopens each database and requires `PRAGMA integrity_check`
  to return `ok`.
* `linux_namespace.c` runs without a Chrome package. It verifies
  unprivileged user and PID scopes, one-time UID/GID mappings, rejection
  of remapping, capability drops, a shared sealed root, waitid, Unix
  stream sockets, packet credentials, transfer of live descriptors,
  control-message truncation, decommit from a second thread, CPU clocks
  and absolute futex timeouts. The channel capacity test opens 96 concurrent
  Unix stream pairs, writes a distinct two-byte payload to each, then closes
  and drains them in reverse order. It repeats this four times to exercise
  slot reuse. Fresh images run it automatically.
  Pass `--namespace-test` to replay it on an existing image that contains
  `/opt/testns`.
* `inotify.c` checks directory and one-shot watches, readiness and a shared
  queue across duplicated descriptors, short reads, rename cookies and removal.
* The guest installs the unmodified Debian viewers with LXE. Each must
  display the red checkerboard, accept a key to switch to blue, switch back
  and exit normally on **Q**. The test checks each frame on the actual
  desktop for 57,344 pixels of each required color. It verifies the Linux
  child exit independently of the launcher exit.

Screenshots and serial output appear in the chosen output directory.
The X11 implementation handles up to eight loopback connections for
a launch. Each connection owns a separate window tree, sequence numbers,
atoms and resources. Each tree supports one visible TrueColor top-level
window, additional hidden leaders, direct children, pixmap backgrounds,
window properties, focus changes, pointer and keyboard events.
ConfigureWindow can resize native windows and canvases. Resizing preserves
overlapping rows and fills new areas with the window background.
Unknown windows and unsupported core opcodes return protocol errors.
The server does not yet share selections or window hierarchies between
clients. X11 extensions and arbitrary toolkit hierarchies remain out of scope.

Inotify currently observes selected LXE file operations by path. It does not track arbitrary native writes,
hard-link aliases or watches through all renames.

## Google Chrome and ELF allocation regression

Provide an original locally downloaded Google Chrome Debian amd64 package.
The package is only unpacked inside the private guest. The launcher drops
UID and GID to 1000 and uses a new temporary profile. It loads a local
file containing two colored blocks. The test checks their presence on
the actual desktop and sends Space to change the red block to blue via
JavaScript. Old images with an empty `/opt/blank.html` must be restaged
to verify this interaction. The launch uses no sandbox opt-out flags.

```sh
python3 tests/compat/linux_chrome.py --chrome-deb /path/to/google-chrome-stable_current_amd64.deb \
    --output build/lxe-chrome --namespace-test --version-only --repeat 4
python3 tests/compat/linux_chrome.py --image build/lxe-chrome/guest.img \
    --output build/lxe-chrome-gui --namespace-test
cargo test --manifest-path libs/libzip/Cargo.toml --features host --offline --locked \
    --target-dir build/lxe-zip --lib
```

The measured package was Google Chrome 159.0.8154.107-1, SHA-256
`eba0cc859cf5a41516fc74caffcfda5630da3a44cb89742500fd172424685fb2`.
LXE extracted 262 files. Chrome's 311,565,640-byte ELF previously exhausted
the kernel heap during repeated execution. The loader now retains one open
VFS handle, validates a bounded program header table and transfers PT_LOAD
contents to the new address space in chunks of at most 256 KiB. File reads
happen outside the temporary address-space switch. Archive file I/O is
chunked separately at 1 MiB.

The version-only test passed twice in one VM with Linux exit code zero.
The sandboxed launch now progresses through the user/PID namespace
handshake, the Zygote helper, profile initialization and connection
to the LXE X11 display. With `LXE_X11_TRACE=1` at build time, the guest
log records CreateWindow, MapWindow, first presentation of a 1004 × 748
window titled `Untitled - Google Chrome`, ConfigureWindow and SetInputFocus.
The version, namespace and SQLite checks passed in subsequent runs. The
window still lacked page content. The GPU subprocess reached ANGLE, which
reported a missing `libGL.so.1` on the standard VGA test image. A separate
failure during channel creation coincided with exhaustion of all 64
anonymous pipes. An isolated socket-pair test reproduced that ceiling at
32 duplex pairs. These observations refer to the guest with the original
64-pipe table.

The updated kernel has a shared limit of 320 directions. The four rounds
of 96 simultaneous pairs passed. A separate three-round saturation test
held 101 ordinary pipes open while a child created 109 duplex pairs. An
attempt to allocate one more pair failed, and the final single pipe still
succeeded. After cleanup the parent opened 126 new pairs in each round.
The first Chrome retest with the larger table timed out waiting for the
colored page marker.
The GUI test **still fails**. It checks crash reports even
after the compositor first presents and requires rendered content plus
keyboard interaction. Full Linux sandbox compatibility remains unverified.

### Current isolation limits

* LXE supports a subset of [Linux user namespaces](https://man7.org/linux/man-pages/man7/user_namespaces.7.html)
  with one self-mapped non-root UID/GID pair. GID mapping requires
  an irreversible setgroups denial.
  Scope-local capabilities cannot change native credentials. A nested
  PID namespace maps its initial process to PID 1 and hides outsiders.
* The only supported chroot target is the procfs fdinfo root used by
  [Chromium's credentials helper](https://github.com/chromium/chromium/blob/main/sandbox/linux/services/credentials.cc).
  LXE exposes it as an empty root and permanently restricts pathname
  operations for the shared filesystem context. The helper uses a
  private address-space snapshot. General CLONE_VM semantics remain
  unsupported. Unimplemented namespace combinations are rejected.
  Linux seccomp filters, network namespaces and setuid sandbox helpers
  remain unsupported. Keep these tests in the isolated guest.
* SCM_RIGHTS supports a maximum of 32 descriptors per Unix SEQPACKET
  message. Only newer packet socketpairs may travel over an older pair
  to avoid cyclic references. Stream sockets may be passed as resources
  but cannot carry ancillary data themselves.
* A multithreaded private anonymous MADV_DONTNEED operation clears live
  pages in place. It does not release those frames while sibling threads
  are active. Single-threaded reclamation still releases private pages.

## Linux llama.cpp CPU reference in the guest

Use the GGUF files and the extracted Debian packages described in
[libinfer's test instructions](../../libs/libinfer/README.md).
The test builds [llama_cpu.c](../../libs/libinfer/tests/llama_cpu.c)
as a Linux ELF and runs that ELF under LXE. A copy of the Linux dynamic
loader, libc and companion libraries stays under `/opt/ggml-test` in the
disposable image. If the matching glibc runtime is outside
`/usr/lib/x86_64-linux-gnu`, pass `--runtime` pointing to its library directory.
Use a host CPU supporting the requested plugin. The guest uses KVM host CPU
passthrough.

```sh
python3 tests/compat/linux_infer.py --models "$ANYOS_TINYLLAMAS" \
    --backend haswell --output build/lxe-avx
python3 tests/compat/linux_infer.py --models "$ANYOS_TINYLLAMAS" \
    --backend sse42 --output build/lxe-sse
```

Measured on a Ryzen 9 9950X with 4 KVM vCPUs and 6 GiB guest RAM, anyOS
x86-64 with XSAVE enabled and XCR0=7, Debian libllama 8681+dfsg-1,
libggml 0.9.11-1 and a private glibc 2.43 runtime. Each run uses one
inference thread, context 128, the prompt `Once upon a time` and 24
greedy output tokens. After five warmups, 31 samples include context
reset, tokenization, prompt decoding, generation and text conversion.
Model loading is excluded. Both backends reproduced all 24 expected
token IDs on both models. The guest clock reports integer milliseconds.
Throughput uses the sum of the 31 measured durations, 744 tokens in all.

| Linux CPU backend | TinyStories model | Median | Sum | Tokens/s |
| --- | --- | ---: | ---: | ---: |
| SSE4.2 | 260K F32 | 3 ms | 102 ms | 7,294.1 |
| Haswell AVX2 | 260K F32 | 2 ms | 70 ms | 10,628.6 |
| SSE4.2 | 15M Q8_0 | 28 ms | 871 ms | 854.2 |
| Haswell AVX2 | 15M Q8_0 | 12 ms | 387 ms | 1,922.5 |

These figures measure Linux userspace under LXE. Each is one 31-sample
series. Scheduling and timer granularity particularly affect the small
model. Host and native anyOS results should be reported separately.
