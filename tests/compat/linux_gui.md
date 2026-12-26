# Linux desktop binaries and large ELF images under LXE

These tests use an anyOS x86-64 guest. The host needs a built tree, KVM, QEMU,
OVMF, Python 3 and a C compiler with static glibc. All guest installations use
private 4 GiB images. The first boot downloads Debian packages. Verification
boots that image with QEMU snapshots and restricted networking. No host X
server, host browser profile or graphical host program is involved.

## Linux i386 compatibility mode

The offline i386 test needs NASM and GNU ld with the `elf_i386` emulation.
It assembles a small Linux executable and launches it directly and through
the 64-bit unprivileged user launcher. Both runs check the initial argument
and environment vectors, auxiliary vector, stack alignment, an unsupported
system call, anonymous mmap2, munmap, epoll, time32, futex, write and
exit status 37. The test also checks that unsupported ioctl, fcntl
and IPC_STAT structures leave a canary untouched.

```sh
python3 tests/compat/linux_i386.py --output build/lxe-i386
```

The same command builds [linux_ppoll.c](linux_ppoll.c) with `cc -m32`
and `cc -m64`. Both probes use raw Linux system calls without libc.
They check `ppoll` on x86-64 and both i386 time layouts, including
timeout writeback, temporary signal masks, invalid arguments and pipe
readiness after closing either end. The x86-64 probe also verifies that
a queued SIGUSR1 interrupts the wait and the old mask is restored after
the handler returns.

For the dynamic test, extract Debian Bookworm's `libc6:i386` into a local
scratch directory. Supply the directory containing `ld-linux.so.2` and
`libc.so.6`. The test uses a C compiler supporting `-m32`, links a PIE
against that libc and checks TLS, scheduling and heap allocation.

```sh
python3 tests/compat/linux_i386.py --output build/lxe-i386-glibc \
    --glibc /path/to/extracted/lib/i386-linux-gnu
```

The kernel loads both ELF classes through its segment mapper. The i386
process uses the x86 compatibility code selector, a low address space and
Linux INT 0x80 system calls. The socket probe passes a 32-bit argument
array to `socketcall`, sends through one end of an AF_UNIX stream pair
and reads the other end with the direct i386 `recvfrom` syscall.
With `--glibc`, the i386 and x86-64 probes compare filesystem geometry
and check `sendmsg`, `recvmsg`, descriptor passing, credentials and partial
`sendmmsg` batches. They also exercise the IPv4 UDP error queue with a
local MTU error and check `pselect6` descriptor limits and signal masks.
The i386 test covers both time32 and time64.
Both ABIs exercise per-thread robust futex list registration, fork reset,
signed offsets, pending operations, invalid pointers and bounded traversal
of a cyclic list. The probe waits on a shared lock across a process exit
and recovers a glibc robust mutex with `EOWNERDEAD` after a pthread exits.
Cleanup runs on ordinary exits, cooperative group retirement and successful
exec. Priority-inheritance futexes and forced teardown from a different
address space remain outside this coverage.

The [TCP table probe](linux_proc_tcp.c) compares socket inodes from
`/proc/self/fd` with the listener and both ends of a live connection in
`/proc/net/tcp` and `/proc/net/tcp6`. It checks IPv4 and IPv6 addresses,
ports, state, UID, duplicates and socket slot reuse. An additional guest
run used Debian's unprivileged `lsof` to identify a parent's loopback
connection after `fork` and `exec` with all TCP descriptors marked
close-on-exec.

The [device controller test](linux_devices.c) runs as root in a fresh LXE
guest before bootstrap. It checks cgroup v1 discovery, child device policy
across fork and exec, denied node creation, protection against wider grants
and cleanup. The parent keeps its own access to the same devices. The
launch owns two independent hierarchies. The devices controller enforces
access rules. The named `systemd` hierarchy tracks process and task
membership. The test moves processes through an `init.scope`, checks that
membership is inherited and confirms that device restrictions remain in
effect. It also checks relative lookup of the cgroup root, CPU lists on
read-only sysfs, and private devtmpfs mounting with real terminal and
zero-device I/O while preserving the shared memory tree.

The [descriptor test](linux_close_range.c) exercises growth up to 1024
slots on both ABIs. It fills the child's table, checks `EMFILE` for
`dup` and `open`, verifies that a failed create left no file in
`/dev/shm`, and checks that `close_range` and close-on-exec handle
descriptors above 255. The parent retains its own descriptors.

The [packet pipe test](linux_packet.c) calls `pipe2(O_DIRECT | O_CLOEXEC)`
on both Linux ABIs. Each write stores a separate record. Writes above
4096 bytes split at that boundary, and a short read discards only the
unread tail of its record. The test checks `readv` and `writev`, an empty
and a full nonblocking queue, inheritance through fork and dup, and EOF.
Mode selection at creation is supported. Changing packet mode on an
existing pipe via `F_SETFL` remains outside this implementation.

The [timerfd test](linux_timerfd.c) exercises both Linux ABIs, including
the i386 time32 and time64 layouts. LXE uses the native monotonic and
wall clocks for relative and absolute timers. Reads return a single
64-bit expiration count, including missed periods. The probe checks
one-shot and interval timers, disarming, `poll`, edge-triggered `epoll`,
descriptor sharing across dup and fork, and invalid arguments.
Wake alarms and cancellation on a realtime clock change remain unsupported.

The [accept4 probe](linux_accept4.c) exercises both Linux ABIs and
i386 `socketcall` on UNIX streams, with additional IPv4 and IPv6 TCP
loopback connections. Both `poll` and edge-triggered `epoll` watch the
listener before the first connection and after draining its queue.
The test covers a delayed connect, two consecutive readiness edges, and
reading data followed by EOF when the peer closes before `accept4`.
It checks that `SOCK_CLOEXEC` and `SOCK_NONBLOCK`
apply to the accepted descriptor, that a short address buffer returns
the full address length and that `SO_PEERCRED` identifies the original
peer across fork and exit. An offline Debian Bookworm guest also ran
`dbus-run-session` and `dbus-launch --exit-with-session` as UID 1000.
In both sessions `dbus-send` received replies to `ListNames` and `GetId`.
The daemons could set mode 0777 on their named UNIX sockets. The
[namespace probe](linux_namespace.c) checks the initial umask, mode
changes through symlinks, write permission at connect time, and denial
of mode changes by a second UID. Native launcher endpoints retain
their separate ancestry check.

The [memfd probe](linux_memfd.c) creates anonymous RAM files through
both Linux ABIs. It tests zero filling, independent names, offsets,
sharing across fork and dup, the lifetime of a mapping after close,
and `F_ADD_SEALS` with `F_GET_SEALS`. A file can be up to 1 TiB
long, of which 128 MiB can be occupied. LXE rejects shrinking mapped pages and requires all shared
mappings to be released before adding `F_SEAL_WRITE`. The
`F_SEAL_FUTURE_WRITE` seal preserves existing writable mappings while
preventing new ones. `MFD_NOEXEC_SEAL` creates a non-executable file with
`F_SEAL_EXEC` and permits additional seals. Explicitly adding `F_SEAL_EXEC`
to another file and huge pages remain unsupported.

The same run executes `/opt/modes32` and `/opt/modes64`. Both check
`open` with `O_CREAT`, `creat`, `chmod`, `fchmod`, `fchmodat`, `statx`,
rename and the effect of `umask` across pthread creation and fork.
An independent exFAT reboot test preserved the six-byte payload, UID
1000, mode 0755 and execute access. FUSE and SMB have only
been checked at build time for this change.

The scheduler probes `sched32` and `sched64` switch individual Linux
threads between `SCHED_OTHER` and `SCHED_BATCH`. They check
`sched_param`, the 48-byte and 56-byte versions of `sched_getattr`,
inheritance across fork and pthread creation, and rejection of
real-time elevation. A batch wake on a busy CPU queues
the worker for the next scheduling point without interrupting the
running task. An idle CPU still wakes immediately. The scheduler
KUnit test checks both cases. FIFO, round-robin real-time and
`SCHED_IDLE` policies remain unsupported.

The separate [Steam test](https://github.com/brianmayclone/anyos/issues/81)
used an unprivileged 32-bit Valve updater from the Debian package. It
opened an X11 window offline. In the online guest, DHCP supplied the DNS
server, glibc resolved the update host and Steam fetched its manifest and
downloaded all 504,927 KB over HTTPS for manifest 1792618285. Extraction
initially stopped at a relative symbolic link. After LXE added i386
`symlink` and `symlinkat`, the updater reused its cached download,
extracted 13,352 files and completed the first update on an 8 GiB
guest volume. The updated build restarted, verified the local files
and completed the second update to `steam_client_steamrt64` version
1797451042. Both stages requested a restart with code 42. The original
launcher then rejected the new executable because it had mode 0644.
The [file creation fix](https://github.com/brianmayclone/anyos/issues/117)
preserves requested permissions for new files and leaves existing files
unchanged. A subsequent launch reached file verification, `steamsysinfo`
and `steamwebhelper.sh`. With i386 Mesa installed, the client progressed
from visual selection to [GLX context creation #137](https://github.com/brianmayclone/anyos/issues/137).
Separate 32-bit and 64-bit GLX probes exercised the anyOS software renderer.
After [executable path resolution #136](https://github.com/brianmayclone/anyos/issues/136),
the unprivileged launcher and the original `steam-runtime-check-requirements`
both reached Bubblewrap. The latest guest passed user and mount namespace
creation, the `MS_SLAVE` request and [signalfd #143](https://github.com/brianmayclone/anyos/issues/143).
The requirements checker in the Debian bootstrap runtime and an independent
`srt-bwrap --bind / / /bin/true` test both exit 0. In that run the
unmodified launcher reported that client requirements were satisfied.
The [GUI launcher #171](https://github.com/brianmayclone/anyos/issues/171)
keeps the display available while the child runs console updates. The
official updater finished after about 158 seconds and restarted with
the downloaded runtime. Its newer checker also exits 0 after
[directory subtree binds #175](https://github.com/brianmayclone/anyos/issues/175)
added separate read-only attachments for `/etc`, `/usr` and installed
library directories. Both sandbox checks reported success. The updated
Bubblewrap completed 16 recursive [`mount_setattr` calls #182](https://github.com/brianmayclone/anyos/issues/182)
through directory descriptors in the unprivileged guest.

- [Private tmpfs #146](https://github.com/brianmayclone/anyos/issues/146)
  stores data in bounded anyOS memory. The namespace test verifies
  quotas, mode bits, open file lifetimes and lazy unmounts.
- [The initial pivot #157](https://github.com/brianmayclone/anyos/issues/157)
  moves the original root under the temporary tree. [Recursive binds
  and a second pivot #164](https://github.com/brianmayclone/anyos/issues/164)
  preserve the visible submounts, procfs and open directory handles. Both
  switches require a private namespace with a single task. Disk bind
  remounts can tighten `ro`, `nosuid` and `nodev`. They cannot relax an
  established restriction. The `mount_setattr` implementation validates
  the entire visible subtree before it changes any mount. Disk `noexec`
  remounts, ID mappings and changes to fixed procfs flags remain
  unsupported. [Private tmpfs #212](https://github.com/brianmayclone/anyos/issues/212)
  can now be made read-only without changing a writable sibling bind.
- The launcher uses [descriptor links #159](https://github.com/brianmayclone/anyos/issues/159)
  for Bash process substitution and [parent symlinks #162](https://github.com/brianmayclone/anyos/issues/162)
  to create its log directory. The [named pipe #85](https://github.com/brianmayclone/anyos/issues/85)
  now connects the logger to native pipe endpoints. FIFO names are
  transient and support stat and unlink. Directory enumeration and
  renaming a FIFO are still missing.

The updated client captures Debian libraries for both architectures,
binds its D-Bus socket, exposes the host files inside the private guest
namespace and switches root. The [mount table](https://github.com/brianmayclone/anyos/issues/207)
holds up to 512 entries per namespace. The real Valve sandbox can
read its [file-backed payload](https://github.com/brianmayclone/anyos/issues/202)
and remount its font cache read-only. Reopening regular `O_PATH` descriptors
through procfs removed two runtime copy errors.

The Unix socket probes check both `getsockname` and `getpeername`
for unnamed, pathname and abstract addresses. A bound address stays
available to connected sockets after unlink and listener shutdown.
This lets D-Bus negotiate file descriptor passing. In a separate
unprivileged guest, an unmodified `steam-runtime-launch-client` inside
`srt-bwrap` reached Valve's launcher service over a bound session bus
socket. The service returned exit codes 0 and 42. A shell read from
the forwarded input file and wrote to both forwarded output files.
The same launcher pair also forwarded a terminal in an unprivileged
D-Bus session. The shell recognized all three terminal descriptors,
wrote to stdout and stderr, and returned 42. The Unix98 multiplexer
uses the native anyOS terminal line discipline and bounded queues.
`linux_ptmx.c` checks glibc allocation and unlocking, `/dev/pts/N`,
canonical and raw I/O, window size, fork, poll and last-close hangup
on both ABIs. A new session leader can acquire a controlling slave on
open or via `TIOCSCTTY`. The test checks `O_NOCTTY`, reopening `/dev/tty`,
foreground group queries and updates, and rejection of a claim from a
different session. Stealing another session's terminal remains unsupported.

For the Store regression in [#485](https://github.com/brianmayclone/anyos/issues/485),
install UXTerm as a standard user, launch it and run `echo uxterm42`,
`tty` and `exit`. Verify the echoed line, a `/dev/pts/N` path and a clean
window close. The X11 protocol tests cover the fixed font alias, glyph
cursors and passive asynchronous button grabs. Synchronous input freezes
and pointer confinement for passive grabs remain unsupported.

An unprivileged `pv-adverb` probe inside anyOS propagated exit statuses 0
and 42. The full launcher reached Valve's 64-bit `steamrt64/steam` inside
SteamRT3. Its SDL updater opened a window, verified the client and closed
before GTK initialization. With [robust futex support](https://github.com/brianmayclone/anyos/issues/230)
and [GLX vendor selection](https://github.com/brianmayclone/anyos/issues/235),
the updated client displayed the [Steam splash screen](../../assets/screenshots/anyos-steam-rt3.png).
The web helper started Chromium children including its GPU process.
The standard VGA test used Mesa llvmpipe for rendering. GPU acceleration,
sign-in, game rendering, sound and controller input remain unverified.

Before [private file page sharing](https://github.com/brianmayclone/anyos/issues/240),
the 2560 MiB guest failed to map large Mesa and Chromium libraries.
A 5120 MiB guest passed those mappings. A separate 1 GiB guest measured
8212 KiB of extra memory for a second private mapping of an 8 MiB + 3 byte
file before the change and 20 KiB afterward. This measures the test mapping
alone. The full client's working set also includes modified pages and heaps.
The same 2560 MiB configuration subsequently launched several Chromium
processes. [Packet-mode pipes](https://github.com/brianmayclone/anyos/issues/244)
let the client initialize its controller and display an
[animated loading screen](../../assets/screenshots/anyos-steam-progress.png).
The client reported network connectivity and initialized its WebUI transport.
After about 145 seconds it reported an [unresponsive web helper](https://github.com/brianmayclone/anyos/issues/249).
The test kept the sandbox enabled.

In a later run, Steam and the Chromium helper reopened both 26,214,416-byte
channels on the [same physical pages](https://github.com/brianmayclone/anyos/issues/252).
The [POSIX shared memory limit](https://github.com/brianmayclone/anyos/issues/257)
is one eighth of RAM per LXE root, capped at 256 MiB. All roots together can
use up to one quarter of RAM, capped at 512 MiB. Ordinary tmpfs mounts
have a separate budget. Both glibc ABIs now report semaphore
[waiter counts](https://github.com/brianmayclone/anyos/issues/259) and
[operator PIDs](https://github.com/brianmayclone/anyos/issues/262).

The [startup wait](https://github.com/brianmayclone/anyos/issues/270)
involved a PulseAudio worker whose pipe wakeup was lost. Returning
[`ENOTSOCK`](https://github.com/brianmayclone/anyos/issues/285) for a
socket call on a pipe allows libpulse to retry with `write`. The updated
guest reached `BrowserReady`. Chromium then exhausted its 256 descriptors
while creating shared memory files. [Growing the table on demand](https://github.com/brianmayclone/anyos/issues/286)
allowed the helper to continue.

Steam uses `lsof` to check the processes behind two loopback WebSockets.
Its checks now see [live TCP endpoints](https://github.com/brianmayclone/anyos/issues/278)
and the matching [socket links](https://github.com/brianmayclone/anyos/issues/279)
of permitted processes. Both checks exited successfully. The original
[WebUI](https://github.com/brianmayclone/anyos/issues/267) reported a
connected transport and initialized localization. The original dconf
library then mapped its two-byte state file on a
[private tmpfs mount](https://github.com/brianmayclone/anyos/issues/289).
The helper exited with status 0. A subsequent process raised a
[descriptor error](https://github.com/brianmayclone/anyos/issues/292).
The guest also reported missing [route notifications](https://github.com/brianmayclone/anyos/issues/293)
and a [32-bit X visual](https://github.com/brianmayclone/anyos/issues/294)
while requesting a 700 × 440 window. This test stopped before sign-in
or game launch.

The RandR test needs `libxrandr-dev` and `libx11-dev` on the build host.
A fresh guest installs `libxrandr2`. The unprivileged Debian Xlib client
checks the current private root, primary output, CRTC and mode. The test
guest reported 1024 × 768. Physical mode changes belong to anyOS.

```sh
python3 tests/compat/linux_gui.py --output build/lxe-randr --randr-test
```

Reading a local Steam Snap is a separate
[package inspection test](../../docs/lxe/cli.md#inspect-a-local-snap).

## Cold block reads under CPU load

The [storage scheduling test](https://github.com/brianmayclone/anyos/issues/260)
boots a fresh 6 GiB anyOS guest with one virtual CPU. An unprivileged LXE
process maps 64 separate 16 KiB regions of a 16 MiB file and verifies each
region's first byte. Two children repeatedly query the clock for four
seconds. Using one CPU makes both children compete with the block worker.

```sh
python3 tests/compat/linux_storage.py --output build/lxe-storage
```

In a paired KVM run the longest open, map, read and close sequence took
4,011 ms with the block worker at priority 96 and 4 ms at priority 100.
At 100 the worker participates in the same FIFO rotation as the busy
applications. The test fails at 2,000 ms to catch a worker waiting for
the load to end. These measurements cover a scheduling delay in this
guest configuration. Physical disk latency depends on the device.

## Firefox ESR and Thunderbird

```sh
python3 tests/compat/mozilla.py --output /tmp/anyos-mozilla
```

The test uses the standard LXE package manager, runs both original
executables with `--version` as an unprivileged user, then checks each
Finder bundle for its desktop ID, launcher and icon. It also checks that
320 pthreads can coexist and join successfully. Use `--install-only`
to stop there. To repeat only the offline checks, pass
`--image /tmp/anyos-mozilla/guest.img` and a fresh output directory.

Each application boots in its own snapshot. Firefox opens a local HTML
page, changes its color on Space and follows a link to a local chart.
The test types a filter and scrolls to the summary. Thunderbird opens
the initial setup form. The test checks its illustration, types a sample
name, checks that the field changed, then quits without adding an account.
The `firefox/` and `thunderbird/` output directories contain screenshots
and serial logs. The pixel checks expect the default 1024 × 768 desktop.

The [executable link regression](linux_proc_exe.c) opens `/proc/self/exe`
directly and relative to a procfs directory descriptor. It compares ELF
bytes, file identity, size and seek position with the loaded executable.
It also checks that `lstat` and `O_PATH | O_NOFOLLOW` preserve the link.

The kernel regressions in `linux_gui.py` cover Linux process maps,
shared memory resized after unlink, socket buffer sizes and inspecting
a child exit status before reaping it. They apply
to all LXE applications. No Mozilla-specific syscall path is required.

## Slack Desktop and Microsoft Teams web

Use separate disposable LXE guests for these online checks. The Store uses
the same package IDs as the commands below. Inspect the installed launchers
in Finder and start each application without entering credentials.

```sh
lxe desktop-install slack-desktop
lxe desktop-run slack.desktop
```

```sh
lxe desktop-install teams-web
lxe desktop-run teams-web.desktop
```

On shared LXE baseline `06f15fd3c489` with the updated kernel and LXE
launcher, the Slack 4.53.304 Debian package passed SHA-256 verification
and installed. The desktop entry displayed the Slack welcome screen
and the **Sign In to Slack** button. Two regressions cover the original
startup failures. The memfd test in `linux_i386.py` checks that reopening
a shared file read-only through procfs gives it a separate offset and
rejects writable shared mappings. The `x11_protocol.rs` tests check that
`ParentRelative` follows the parent window's background when clearing
and resizing a child. Looking up this value as a pixmap ID previously
disconnected Slack's X11 client.

Teams installs a Firefox ESR shortcut. After enabling seccomp thread
synchronization and allowing non-executable anonymous memory files in
sealed namespaces, Firefox displayed the Teams logo and a cookie prompt
for Microsoft sign-in. The guest namespace test verifies that shared
buffers work while path access and executable memfds stay blocked.
The `linux_gui.py` seccomp test checks filter enforcement and rejection of
divergent thread filters. Sign-in, messaging and calls remain unverified
for both applications.

## Dock icons

The Dock uses the installed bundle icon for LXE applications. For a
client without packaged artwork, the X11 bridge can supply an ARGB
icon from `_NET_WM_ICON`. The client may update it while running.
For the regression test, install the host XCB development headers and run

```sh
python3 tests/compat/linux_dock.py --output /tmp/anyos-dock
```

The unbundled X11 client sends a wide icon and then a tall one, both
with asymmetric transparent borders. The test measures position and
aspect ratio in the guest framebuffer at rest and under magnification.
Use `--image /tmp/anyos-dock/guest.img` with a fresh output directory to
repeat verification offline.

## Debian X11 clients

From the repository root, run

```sh
python3 tests/compat/linux_gui.py --output build/lxe-proof
python3 tests/compat/linux_gui.py --image build/lxe-proof/guest.img --namespace-test --output build/lxe-replay
rustc --edition 2021 --test tests/compat/x11_protocol.rs -o build/x11_protocol
build/x11_protocol
```

[linux_x11_shm.c](linux_x11_shm.c) checks pictures in shared memory
(MIT-SHM) in the guest: drawing, reading back, wrong offsets and numbers,
two connections to one window, and a program that is killed. It ends with
`X11SHM_OK`. Run it with `lxe gui --user`, and once without `--user`: the
program then also tries a segment of another user, which must be refused.
`speed WIDTH HEIGHT COUNT` measures a picture with and without shared
memory. Build it with `cc -O2 -static`, also with `-m32`.

[linux_wake.c](linux_wake.c) asks a second program 1000 questions over TCP
and waits for each answer with `read`, `poll`, `select` and `epoll`. It ends
with `WAKE_OK` and prints the time for one question. On the same computer
this must stay well below one millisecond.

[linux_vulkan_call.c](linux_vulkan_call.c) checks the kernel calls below the
Vulkan library: memory of several sizes, two instances, rejected values and a
child process. Build it with `cc -O2 -static`, for 32 bits with `-m32` too, and
start it with `lxe gui`. It ends with `VKCALL_OK`.

[linux_fallocate.c](linux_fallocate.c) reserves room in files, in both widths.
It ends with `FALLOC_OK`.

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
* The private-file test opens an 8 MiB file with a three-byte tail twice.
  It checks the second mapping's memory cost, changes on disk, private
  writes, offsets, fork, `mprotect`, `MAP_FIXED` and unlink. On x86-64
  both LXE ABIs can share unchanged full pages from large disk mappings
  through the native copy-on-write path. A bounded index contains weak
  references only. The loader still reads the file and verifies every
  byte before sharing. Short pages have independent zero-filled tails.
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
  slot reuse. It also checks edge-triggered readiness after draining and
  immediately refilling a pipe or Unix socket. A nonblocking stream write
  uses the remaining queue space, while pipes and packets retain atomic
  writes. A restricted guest without a default route must report
  `ENETUNREACH` for off-link UDP connect, sendto and sendmsg. A subsequent
  loopback connect must succeed.
  The network namespace probe creates two independent loopback stacks.
  Both bind TCP and UDP port 29663 and the same abstract Unix socket name.
  It checks distinct payloads, duplicate handles, switching back with
  `setns`, closing a socket from a different stack, and denial after
  dropping root privileges. A child mounts its network namespace on a file.
  The parent opens the handle after the child exits, detaches the mount,
  and enters the stack through the open descriptor.
  The private mount tests cover tmpfs page
  and inode quotas, mode and mount flags, lazy detach with open files,
  and isolation across a mount namespace copy. Two root switches exercise
  recursive binds through directory descriptors, remount restrictions,
  procfs visibility and the lifetime of the old root. Tests also check
  that read-only directory binds reject changes through symlinks, prevent
  writable shared mappings and keep the original writable mount separate.
  The named socket test binds two `O_PATH` descriptors and replaces the
  original socket name. Across the second root switch the mounted name
  must still connect to the first listener. Closing the listener leaves
  the metadata visible and new connections must fail with `ECONNREFUSED`.
  The procfs test opens `proc` relative to the old root descriptor, then
  compares the two names returned through `/proc/self/fd` before and
  after detaching the old root. Only the surviving alias remains usable
  by name. A write access probe on `/proc/sys` must fail with `EACCES`.
  The tmpfs file test binds a temporary inode by descriptor, changes
  the mount to read-only and unlinks the source. It checks writer
  lifetime across dup, namespace isolation and data after detach.
  An unmodified Valve `srt-bwrap --ro-bind-data` probe read its payload
  from inside the container as UID 1000.
  The nested tmpfs test mounts RAM storage under a disk directory
  bind. It verifies the page limit and checks that another namespace
  cannot rename the covered directory until the last mount detaches.
  The RAM file remains readable through its open descriptor.
  The descriptor mode test follows `/proc/self/fd/N` and `/dev/fd/N`
  on exFAT and tmpfs. It changes permissions through an `O_PATH`
  handle, checks that a denied truncate preserves the data and verifies
  that an existing writer keeps its access. An unmodified Valve
  `srt-bwrap --file 3 /run/host/payload/list --chmod 0400 /run/host/payload/list`
  probe read the payload as UID 1000. It could write a sibling file
  and received `EACCES` when overwriting the protected payload.
  Direct `fchmod` of an `O_PATH` descriptor returns `EBADF`. A held
  symlink or deleted name cannot be used to change a replacement.
  The combined mount, network, PID, UTS and IPC clone runs a private
  hostname and domain alongside separate System V memory and semaphores.
  It checks duplicate keys, denied cross-namespace ID lookups, namespace
  handles across unshare and setns, fork, exec and 260 teardown cycles.
  LXE still lacks System V message queues.
  Fresh images run the test automatically.
  Pass `--namespace-test` to replay it on an existing image that contains
  `/opt/testns`.
* `inotify.c` checks directory and one-shot watches, readiness and a shared
  queue across duplicated descriptors, short reads, rename cookies and removal.
* Pass `--startup-test` on image creation and replay to run the
  [X11 startup probe](linux_x11_startup.c). Install XCB headers and
  libxcb on the build host. The test checks console exits with status 0
  and 42, then interrupts a waiting launcher with Ctrl+C. The delayed launch
  waits 122 seconds before opening its first display. Both immediate and
  delayed probes complete a round trip, disconnect without mapping a
  window and repeat the round trip on a new XCB connection.
  The `many` probe opened 48 connections over two passes and checked
  two capacity rejections. From the first loopback connect to process
  exit, the same anyOS guest took 25.94 seconds before the TCP close
  fix and 3.47 and 3.46 seconds in two runs after it. Those times
  include three seconds of deliberate pauses. A full close now keeps
  the TCP state needed to acknowledge the peer's FIN. An orphaned
  `FIN_WAIT_2` entry expires after 60 seconds. A write-only shutdown
  still leaves the read half open.
  The `argb` probe checks that RGB24 remains the default and finds a
  separate 32-bit TrueColor visual. It creates a matching colormap and
  window as an ordinary user, uploads a 32-bit pixmap with four alpha
  levels, copies it to the window and compares all four returned pixels
  byte-for-byte. The success marker is `LXE_X11_ARGB_OK`.
* Pass `--bulk-test` on image creation and replay to run
  [the XCB presenter test](linux_x11_bulk.c). The build host needs XCB
  headers and libxcb. The guest uses Debian's libxcb from the viewers'
  dependencies. The primary connection creates a 960 × 640 window and
  receives keyboard input. Two connections exchange UTF-8 text via the
  X11 CLIPBOARD selection. The test checks the transfer, SelectionClear
  on an ownership change, and SelectionNotify with no property after
  destroying the new owner window. The selection is local to this X server.
  The second connection then sends a synthetic
  ClientMessage and unmaps the window twice. The owner checks the
  payload, receiving sequence and a single UnmapNotify, remaps the
  window and checks MapNotify. The second connection then
  delivers three 2,457,600-byte frames over loopback. Each frame exceeds
  the TCP receive buffer. The desktop must show at least 98% of each
  frame in red, blue and red order. The remaining area accounts for
  rounded corners and the desktop dock.
* The guest installs the unmodified Debian viewers with LXE. Each must
  display the red checkerboard, accept a key to switch to blue, switch back
  and exit normally on **Q**. The test checks each frame on the actual
  desktop for 57,344 pixels of each required color. It verifies the Linux
  child exit independently of the launcher exit.

Screenshots and serial output appear in the chosen output directory.
The X11 implementation handles up to 32 simultaneous loopback connections
per launch. The next client gets an X11 setup failure until a slot opens.
Each connection owns its window tree, sequence numbers and resources.
Connections on the same display share atom names. Closing a splash window
keeps the connection open. Disconnecting also destroys any remaining native
windows owned by that connection. Each tree supports multiple TrueColor top-level
windows, hidden leaders, direct children, pixmap backgrounds,
window properties, focus changes, pointer and keyboard events.
TrueColor colormaps share immutable RGB ramps. Windows inherit their
parent's map unless the client explicitly selects another one.
QueryKeymap reports down keys. WarpPointer moves the pointer inside the
private X display and keeps subsequent grabbed motion relative to that
position. It leaves the global anyOS pointer alone.
ConfigureWindow can resize native windows and canvases. Resizing preserves
overlapping rows and fills new areas with the window background.
Unknown windows and unsupported core opcodes return protocol errors.
A helper connection can query a window and paint rectangles or upload
images to another connection's drawable. The server routes by XID and
retains the requester's reply sequence and graphics context. Selections
and window hierarchies remain separate. GLX has a dedicated test below.
Other X11 extensions and arbitrary toolkit hierarchies have limited support.

Inotify currently observes selected LXE file operations by path. It does not track arbitrary native writes,
hard-link aliases or watches through all renames.

## Linux GLX under LXE

The [GLX client](linux_glx.c) needs Xlib and OpenGL development headers
and libraries on the build host (`libx11-dev libgl-dev libglx-dev` on
Debian). It runs only in the guest, using Debian's `libgl1`,
`libglx-mesa0` and `libgl1-mesa-dri`.

```sh
python3 tests/compat/linux_glx.py --pbuffer --output build/lxe-glx
python3 tests/compat/linux_glx.py --image build/lxe-glx/guest.img --pbuffer \
    --output build/lxe-glx-replay
```

The LXE display exposes `GLX_EXT_libglvnd` and names `mesa` as its
screen-zero GLX module. This lets GLVND load `libGLX_mesa.so.0` in a
runtime that omits the `libGLX_indirect.so.0` compatibility link.
Driver selection within Mesa still follows the chosen rendering path.

The client queries GLX and its extension string, selects a visual and creates a double-buffered
context. It clears the back buffer to red, checks a pixel with
`glReadPixels`, swaps, then checks the front buffer using `XGetImage`.
The harness checks the color of the visible desktop window, sends Space,
repeats the checks in blue and verifies a clean exit. The `--pbuffer`
option also draws into a 64 × 48 offscreen surface and checks its last
pixel. The standard VGA guest reported GLX 1.4 and Mesa llvmpipe with
LLVM 15.0.6. This is CPU rendering even when `glXIsDirect` returns true.

A separate [indirect GLX test](../../docs/lxe/glx.md) sends OpenGL
commands from Linux Mesa to the anyOS driver and verifies a colored
triangle, front-buffer readback and keyboard handling on shared VirGL.

## Google Chrome and ELF allocation regression

Provide an original locally downloaded Google Chrome Debian amd64 package.
The package is only unpacked inside the private guest. The test launcher drops
UID and GID to 1000 and uses a new temporary profile. It loads a local
file containing two colored blocks. The test checks their presence on
the actual desktop and sends Space to change the red block to blue via
JavaScript. With `--demo`, the test follows a link to a second local page
in the same tab, types `lxe` into a project search field, checks a canvas
redraw, scrolls to the totals and returns to the filtered chart. Restage
older images to update `/opt/launch`, `/opt/blank.html`, `/opt/demo.html`
and `/opt/webgl.html`.
The launch uses no sandbox opt-out flags. The default allows Chrome to
choose its graphics backend. Use `--software` to explicitly request
`--disable-gpu` for a separate diagnostic run.

```sh
python3 tests/compat/linux_chrome.py --chrome-deb /path/to/google-chrome-stable_current_amd64.deb \
    --output build/lxe-chrome --namespace-test --version-only --repeat 4
python3 tests/compat/linux_chrome.py --image build/lxe-chrome/guest.img \
    --output build/lxe-chrome-gui --namespace-test --demo
python3 tests/compat/linux_chrome.py --image build/lxe-chrome/guest.img \
    --output build/lxe-chrome-installed --installed --namespace-test --demo --reopen
cargo test --manifest-path libs/libzip/Cargo.toml --features host --offline --locked \
    --target-dir build/lxe-zip --lib
```

The `--installed` run exercises the [normal LXE commands](../../docs/lxe/cli.md#starting-an-installed-google-chrome).
It checks `lxe run --user /usr/bin/id`, executes the installed Chrome
binary with `--version` and opens the interactive page with
`lxe chrome /opt/blank.html`. This run uses the image's generic
`/usr/local/bin/lxe-user` helper and Chrome's default profile inside
`/home/lxe-0`. It never executes `/opt/launch`. Creating an image with
`--installed` omits this test launcher entirely. With `--reopen`, the test
closes the window with Ctrl+W, checks its exit status and History file,
reopens the browser with a `file:///` URL and checks keyboard input and
exit again. The QEMU snapshot keeps profile changes local to each run.
Use `--installed --virgl` only with a configured VirGL guest. The
`--software` diagnostic requires the test launcher.

The measured package was Google Chrome 159.0.8154.107-1, SHA-256
`eba0cc859cf5a41516fc74caffcfda5630da3a44cb89742500fd172424685fb2`.
LXE extracted 262 files. Chrome's 311,565,640-byte ELF previously exhausted
the kernel heap during repeated execution. The loader now retains one open
VFS handle, validates a bounded program header table and transfers PT_LOAD
contents to the new address space in chunks of at most 256 KiB. File reads
happen outside the temporary address-space switch. Archive file I/O is
chunked separately at 1 MiB.

On x86-64 the ELF loader maps and protects up to 64 pages per page
table switch. Overlapping segment boundaries retain their original
contents and combine permissions. The [memfd probe](linux_memfd.c)
checks Chromium's read-only renderer descriptors, including a sealed
buffer that remains readable after the writer closes. An earlier kernel
returned a writable duplicate and Chrome repeatedly faulted after
checking its access mode with `fcntl`. A visible first-run window alone
does not establish that the renderer works. Use the local color and
keyboard checks above to verify it.

The version-only test passed twice in one VM with Linux exit code zero.
With a 4-vCPU, 6 GiB standard VGA guest, Chrome also completed the local
page, keyboard, navigation, canvas and scrolling checks. The guest installed
Debian's libGL, Mesa GLX and fontconfig packages and ran `fc-cache`.
The log from a build with `LXE_X11_TRACE=1` shows ANGLE issuing GLX
requests. These checks cover local pages in a disposable guest. They do
not measure hardware acceleration or browsing external sites.

For a separate WebGL diagnostic, run

```sh
python3 tests/compat/linux_chrome.py --image build/lxe-chrome/guest.img \
    --output build/lxe-chrome-webgl --webgl
```

The [WebGL page](chrome_webgl.html) requests WebGL 2 and falls back to
WebGL 1, reports the renderer, checks red and blue pixels with
`gl.readPixels` and presents both colors on the desktop. On the standard
VGA guest, ANGLE identified Mesa llvmpipe and OpenGL 4.5. Chrome 159
reported `WebGL2 blocklisted` and `WebGL1 blocklisted` before context
creation, so this diagnostic **fails** before drawing. The separate
Linux GLX client still passed. The test keeps Chrome's default graphics
policy and records any context creation failure on the desktop.

On a prepared image, run the direct Mesa test with the same graphics
policy and an explicitly selected shared render node. The image must
contain the current test page in the LXE root filesystem.

```sh
python3 tests/compat/linux_chrome.py --installed --virgl --host-gpu nvidia \
    --image build/lxe-chrome/guest.img --output build/lxe-chrome-virgl --webgl
```

The test checks the renderer reported by WebGL, compiles a vertex and
fragment shader, draws a triangle and reads a pixel inside and outside
it. A key event changes the triangle color. Both images must reach the
guest desktop. The VirGL option requires WebGL 2 and a VirGL renderer.
The test requires 6 GiB of available shared memory for the virtual machine.

An earlier Chrome launch stalled after opening its window. Diagnostics
showed blocked IPC, an exhausted 64-pipe table and repeated DNS datagram
attempts with no route in the restricted guest. The latter triggered
ARP resolution for 0.0.0.0 and returned a retryable error. LXE now
reports the unreachable route immediately.

The updated kernel has a shared limit of 320 directions. The four rounds
of 96 simultaneous pairs passed. A separate three-round saturation test
held 101 ordinary pipes open while a child created 109 duplex pairs. An
attempt to allocate one more pair failed, and the final single pipe still
succeeded. After cleanup the parent opened 126 new pairs in each round.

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
  Network namespace creation and entry require root outside a restricted
  user scope. The private network exposes only loopback. An Internet socket
  opened before switching stacks must be used back in its original stack.
  Existing connected Unix socket pairs still work after a switch.
  Linux seccomp filters and setuid sandbox helpers remain unsupported. Chrome's graphics context diagnostic reported
  `Sandboxed = no`. Keep these tests in the isolated guest.
* SCM_RIGHTS supports up to 32 descriptors per Unix stream or SEQPACKET
  message. The kernel checks queued socket dependencies for cycles.
  On stream sockets, descriptors accompany the first byte of a sendmsg.
  Read-only procfs memory statistics (`statm` and `status`) are transferable
  only to the process they describe.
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
