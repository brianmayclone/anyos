# lxe Kernel Extensions

This document describes the kernel-side Linux compatibility layer used by
`lxe`.

## ABI Personality

anyOS threads carry an ABI personality. The relevant values are:

| Personality | Meaning |
| --- | --- |
| `AnyOs` | Native anyOS syscall ABI and loader behavior. |
| `LinuxX86_64` | Linux x86_64 syscall ABI, Linux path translation and Linux ELF64 startup. |
| `LinuxI386` | Compatibility mode on x86-64 with Linux ELF32 startup and INT 0x80 dispatch. |

`SYS_LXE_SPAWN` selects the Linux personality from the executable. Forked
Linux children inherit the active Linux base path, FS base, mmap state and pipe
state through the scheduler fork snapshot.

Normal anyOS `spawn` is unchanged. The Linux path is explicit so native apps do
not accidentally enter Linux syscall semantics.

## Unix98 terminal permissions

A live Linux slave such as `/dev/pts/7` has its own owner, group and mode.
Path-based `chown` and `chmod` update that terminal. They leave the mount
defaults and other terminals alone. The i386 path includes `chown32`.
If another writer changes the owner, group or mode during a permission
check, the kernel checks the new values and retries the change. A pending
signal can interrupt the retry with `EINTR`.
If the group changes while an open is checking group membership, the caller
can retry after `EAGAIN`. Closing the master removes the slave name.

The [attribute probe](../../tests/compat/linux_pts_attrs.c) checks the
owner and permissions through a name and a descriptor. It runs once as
an ordinary user and once as root. Descriptor-based attribute changes
and native Terminal windows are outside this test.

## Fork and shared memory on x86-64

Fork normally shares private user frames until the first write. A child
gets its own page tables. The kernel preserves read-only text permissions
and shares the contents of writable private pages using copy-on-write.
When only one reference remains, a write can reuse the existing frame.

`madvise(MADV_DONTFORK)` keeps private memory from the child, whose addresses
are free there. `MADV_DOFORK` ends that. Emulators use it for the memory of
their guest: pages registered with KVM cannot be shared, so without it each
fork copies all of them.

`MAP_SHARED` anonymous pages are allocated when mapped, including pages
that no process has touched yet. A fork keeps the same backing pages in the
parent and child. Shared file mappings also inherit the write-back path
and file offsets. Removing part of a mapping cuts the corresponding hole
out of that process's write-back metadata. The metadata expires when the
address space is destroyed, even if its root frame is reused immediately.

Private file mappings (`MAP_PRIVATE`) on exFAT volumes load their
pages on first access. All processes share the pages of a file until one of
them writes. Changing the file ends the sharing: new accesses read the new
content, pages that are already mapped stay as they are. An access behind the
end of a file that was cut off raises `SIGBUS`. `MAP_POPULATE`, `MAP_LOCKED`,
files open for writing and other file systems still load at once.

All shared mappings of a file on an exFAT volume use the same pages, whichever
process or `mmap` call made them. `read` and `write` see and change these pages
as well. A background task writes changes to the disk about once a second. They
also reach the disk if the program ends without `msync`, for example by
`SIGKILL`. Only `msync` and `fsync` tell a program when they are there, which
matters if the computer loses power. On other file systems each `mmap` call
gets its own buffer, and a program should use `msync` before a forced exit.
Moving a mapping through the copying `mremap` path does not preserve shared
backing.

When the last program with a library ends, its pages stay for up to five
minutes, so the next program does not read them from the disk again. They use
at most a sixteenth of the memory, only while a quarter of it is free, and the
allocator takes them back first when memory gets short. Changing, replacing or
removing the file and unmounting its volume end this at once.
`tests/compat/linux_kept_file.c` checks it.

Open LXE `/dev/shm` objects survive unlink. An application can create
an empty object, unlink its name, size it once with `ftruncate` and map
the resulting zero-filled frames. A new file at the old path has a
separate identity. Resizing an already populated unlinked object remains
unsupported.

The Linux mapping registry keeps ELF load segments, the stack, the heap,
file offsets and mapping protections for `/proc/self/maps`. It follows
fork, protection changes, remapping and partial unmaps. `/proc/PID/maps`
of another process can be read by the same user in the same namespaces with
at least the same rights, unless the process withdrew the permission with
`PR_SET_DUMPABLE`. Debuggers look there for the libraries of a program. The
rule is checked again on every read. `auxv` and `root` stay limited to
threads sharing the address space.

## Linux thread teardown and demand faults

On x86-64 each Linux `CLONE_THREAD` worker gets a 1 MiB kernel stack,
including the guard page and canary. Process startup keeps the standard
2 MiB kernel stack. glibc still controls the user stack. The
[worker test](../../tests/compat/linux_workers.c) holds 320 pthreads open
at once, wakes them with a futex and checks every join result.

Threads created with `CLONE_SIGHAND` see changes to signal handlers made
after the thread starts. Each thread keeps its own blocked and pending
sets. On Linux, glibc uses signal 32 to cancel a thread in a blocking
operation such as `pselect`. The [cancellation test](../../tests/compat/lxe_cancel.py)
checks that the cleanup handler runs once, `pthread_join` reports
`PTHREAD_CANCELED` and the Debian `libusbmuxd6` device monitor can stop.

For Linux x86-64 and i386 processes, a caught invalid instruction (#UD)
delivers synchronous `SIGILL` with `ILL_ILLOPN`, the instruction address
and trap number 6. The kernel leaves the saved instruction pointer at
the fault. A runtime can update it through the signal context before
returning. The [x86-64](../../tests/compat/linux_sigfault.c) and
[i386](../../tests/compat/linux_signal32.c) tests handle two consecutive
`UD2` instructions on an alternate stack and also exercise page faults.

`INT3` and a single step that the program asked for with the trap flag give
`SIGTRAP` with the codes `SI_KERNEL` and `TRAP_TRACE`. The debugger inside of
.NET works with both.

`sigaltstack` checks only size and flags of a stack, as Linux does: .NET puts a
guard page into it. If the frame of a signal cannot be written, the whole
program ends by `SIGSEGV`.

LXE currently coalesces repeated pending instances of signal 32 in each
queue. Delivery of signals 33 through 64 remains unsupported.

`waitid` accepts `P_PID`, `P_PGID`, `P_PIDFD` or `P_ALL` with `WEXITED`. A monitoring thread
can inspect a sibling thread's child with `WNOWAIT` and leave the status
for a later `waitpid` or `waitid`. With `WNOHANG`, a live child yields
a zeroed result. The guest regression checks both cases and verifies
that a consumed status cannot be claimed again.

A Linux leader calling raw `SYS_exit` clears its child TID and releases its
descriptors before waiting for surviving workers. The parent can collect
the group status only after the workers finish. The
[leader exit probe](../../tests/compat/linux_exit_leader.c) uses a pipe to
hold a worker while the parent checks `waitid` and `wait4`.

`exit_group` and `execve` choose a single owner for teardown under the
scheduler lock. A sibling finishes pending kernel work, including any
borrowed I/O buffer, and exits before returning to user code. The reaper
waits for the final switch away from the old address space before freeing
its page tables. This can delay cleanup while a device completes an I/O.

On x86-64, a CPU must clear each newly allocated paging structure through
the kernel's direct map before setting the parent entry's present bit.
Hardware walkers on other CPUs can read that entry even while the kernel
holds its page-table lock. Demand faults check and install a missing leaf
under the same lock as fork and unmap. A reserved-bit fault reports the
faulting address and a snapshot of all four paging levels.

## Repeated positional reads on exFAT

Large `pread` and file-mapping reads can reuse clean data from a repeated
contiguous disk extent. The first read records its key. A repeat can fill
64 KiB cache lines. The cache uses ordinary RAM frames, grows only when
needed and skips small machines with less than 2 GiB of managed RAM.
The limit is one eighth of managed RAM, rounded down in 64 MiB steps and
capped at 512 MiB. Allocation stops below 256 MiB of free normal memory.
Below 96 MiB the physical allocator starts reclaiming unpinned cache lines.

Buffered and direct writes invalidate overlapping lines. An in-progress
reader pins its data, and a fill racing a write cannot publish stale bytes.
The cache bypasses zero-filled exFAT streams and direct swap transfers.
It holds clean bytes only. File write-back and durability still use the
normal filesystem paths.

## Memory regression checks

The compatibility runner stages the test binaries in `/opt` inside LXE.
Use a disposable guest. The stress variant runs 60 forks in groups of up
to 32 children, checks page contents and prints elapsed times. Compare
runs with the same virtual CPU count, memory size and acceleration mode.

```sh
lxe run /opt/cow
lxe run /opt/readcache
lxe run /opt/sched stress
lxe run /opt/exitgroup
lxe run /opt/exitgroup extra
lxe run /opt/ptwalk 1024
```

The expected completion markers are `FORK_SHARED_OK`, `COW_OK`,
`READCACHE_OK`, `SCHED_DONE`, `EXIT_GROUP_OK`, `EXIT_GROUP_EXTRA_OK` and
`PT_WALK_OK`. The extra cases cover a busy loop, a pipe read, a futex,
sleep, write-back and self-exec. For the page-table race, use KVM with
at least four virtual CPUs. Each round starts four threads' first reads
and writes in 32 freshly mapped 2 MiB spans after recycling nonzero RAM.
This tests concurrent page faults. Linux `mprotect` still accepts the
requested permission change without enforcing it.

The host command
`python3 tests/compat/run.py --tcg --swap-recovery` additionally checks
native SHM inheritance and swap under memory pressure across a reboot.

## Syscall Entry and Dispatch

x86_64 `SYSCALL` still enters the common kernel syscall path. In
`syscall_dispatch_64`, the current thread personality decides which dispatcher
is used:

- `AnyOs` goes to the normal anyOS syscall table.
- `LinuxX86_64` goes to `kernel/src/syscall/linux/`.

Linux syscall arguments follow the Linux x86_64 convention:

| Register | Meaning |
| --- | --- |
| `RAX` | Linux syscall number |
| `RDI` | arg1 |
| `RSI` | arg2 |
| `RDX` | arg3 |
| `R10` | arg4 |
| `R8` | arg5 |
| `R9` | arg6 |
| return `RAX` | success value or negative Linux errno |

Unsupported syscall numbers are logged on the serial console and return
`-ENOSYS`:

```text
lxe linux: unsupported syscall nr=<nr> rip=<rip> args=<a1>,<a2>,<a3>,<a4>,<a5>,<a6>
```

`rseq` is intentionally quiet and returns `-ENOSYS`, because glibc commonly
probes it and treats `ENOSYS` as acceptable.

The Linux syscall layer is split by responsibility:

| File | Responsibility |
| --- | --- |
| `kernel/src/syscall/linux/mod.rs` | syscall constants and dispatch table |
| `kernel/src/syscall/linux/abi.rs` | user-copy helpers and errno conversion |
| `kernel/src/syscall/linux/path.rs` | Linux base translation and symlink resolution |
| `kernel/src/syscall/linux/procfs.rs` | small pseudo `/proc` files |
| `kernel/src/syscall/linux/fs.rs` | path, metadata and directory syscalls |
| `kernel/src/syscall/linux/io.rs` | fd I/O, polling, fcntl and ioctl |
| `kernel/src/syscall/linux/data_wait.rs` | Waiting that ends as soon as a TCP connection has data |
| `kernel/src/syscall/linux/picture_memory.rs` | Shared memory of Linux programs for the X11 server |
| `kernel/src/syscall/linux/memory.rs` | `brk`, `mmap`, `mprotect` and `arch_prctl` |
| `kernel/src/syscall/linux/process.rs` | identity, time, signals, rlimits and process shims |

## Implemented Linux Syscall Surface

The current table covers the startup and package bootstrap path for dynamic
glibc binaries. It includes:

- Process basics: `exit`, `exit_group`, `getpid`, `getppid`, `gettid`,
  `set_tid_address`, `set_robust_list`.
- File I/O: `read`, `write`, `close`, `open`, `openat`, `lseek`, `pread64`,
  `readv`, `writev`, `fsync`, `fdatasync`.
- Metadata: `stat`, `lstat`, `fstat`, `newfstatat`, `statfs`, `fstatfs`,
  `access`, `faccessat`, `readlink`, `readlinkat`, `getdents64`.
- Filesystem mutation: `mkdir`, `mkdirat`, `unlink`, `unlinkat`, `rename`,
  `renameat`, `creat`, `truncate`, `ftruncate`, `chmod`, `fchmod`,
  `fchmodat`, `chown`, `lchown`, `fchown`, `fchownat`, `utimensat`.
- Memory: `brk`, `mmap`, `munmap`, `mprotect`, `madvise`.
- Identity/capability stubs: `getuid`, `geteuid`, `getgid`, `getegid`,
  `setuid`, `setgid`, `getgroups`, `setgroups`, `setresuid`, `getresuid`,
  `setresgid`, `getresgid`, `setfsuid`, `setfsgid`, `capget`, `capset`.
- Runtime support: `arch_prctl`, `futex`, `clock_gettime`, `gettimeofday`,
  `time`, `sysinfo`, `uname`, `getrandom`, `getrlimit`, `setrlimit`,
  `prlimit64`, `fcntl`, `ioctl`, `poll`, `nanosleep`.
- Pipes and fd duplication: `pipe`, `pipe2`, `dup`, `dup2`, `dup3`.
- Socket support includes Unix streams, local sequenced packets, TCP, UDP
  and selected read-only netlink operations. `SO_SNDBUF` and `SO_RCVBUF`
  report actual queue capacities for connected Unix pairs and the TCP
  buffer limits for TCP sockets. A short output buffer limits the copy.
- Both Linux ABIs support `sendmmsg` batches, including the i386
  `socketcall` form used by some resolvers. IPv4 UDP payloads above
  1472 bytes fail with `EMSGSIZE`. With `IP_RECVERR` enabled, up to four
  local MTU errors per socket are available through `MSG_ERRQUEUE` and
  signal `POLLERR`. The queue does not yet include remote ICMP errors.

See the [Linux guest probes](../../tests/compat/linux_namespace.c) for
tested socket, thread and process behavior. Individual syscall options
can still be missing.

## Errno Mapping

Linux handlers must return Linux errno values, not anyOS sentinel values.
Helpers translate anyOS `u32::MAX` style failures into Linux negative errno
where possible.

The dispatcher rule is:

```text
success: non-negative RAX
error:   -errno in RAX
```

Examples:

| Condition | Linux errno |
| --- | --- |
| invalid pointer | `EFAULT` |
| bad fd | `EBADF` |
| not found | `ENOENT` |
| permission denied | `EACCES` / `EPERM` |
| unsupported syscall or unsupported mode | `ENOSYS` |
| allocation failure | `ENOMEM` |

## Linux Path Translation

Each Linux thread stores the active lxe Linux base path. Absolute Linux paths
are translated by prefixing that base:

```text
/usr/bin/passwd
  -> /System/var/lxe/rootfs/usr/bin/passwd
```

The kernel currently uses one Linux base:

```text
/System/var/lxe/rootfs
```

Relative paths are resolved against the Linux thread CWD, then translated. At
spawn time the Linux CWD is set to `/`.

Symlinks inside the Linux base are resolved with Linux-rooted semantics:

- relative symlink targets are resolved relative to the symlink's parent
  directory.
- absolute symlink targets such as `/lib/...` stay inside
  `/System/var/lxe/rootfs`, not the anyOS root.

The ELF loader applies the same rule while resolving `PT_INTERP`, so
`/lib64/ld-linux-x86-64.so.2` may be a real Debian symlink.

Special path handling currently includes:

- `/dev/null` and common terminal paths map to safe anyOS fd behavior.
- `/proc` and `/sys` are limited; they are not complete virtual filesystems.
- `AT_FDCWD`, `AT_EMPTY_PATH`, `AT_SYMLINK_NOFOLLOW` and `AT_REMOVEDIR` are
  handled where needed by the implemented `*at` syscalls.

## ELF Loading

The Linux loader is `kernel/src/task/loader/linux.rs`.

Supported inputs:

- Linux x86-64 ELF64 and i386 ELF32 static or dynamic binaries.
- `ET_EXEC` and `ET_DYN`/PIE.
- `PT_INTERP` with a single dynamic loader.

Rejected inputs:

- A mismatched interpreter architecture or a fixed-address i386 interpreter.
- Nested interpreters.
- Invalid or out-of-bounds program headers.
- Segments outside canonical low-half user space.

### Load Bias

Dynamic objects are mapped with fixed load biases:

| Object | Base |
| --- | --- |
| x86-64 main `ET_DYN` binary | `0x0000_5555_0000_0000` |
| x86-64 dynamic interpreter | `0x0000_7000_0000_0000` |
| i386 main `ET_DYN` binary | `0x5655_0000` |
| i386 dynamic interpreter | `0xe000_0000` |

This gives glibc and the main executable separate, predictable regions while
the rest of the kernel gradually grows Linux-like address-space behavior.

### Initial Stack

The Linux initial stack contains:

- `argc`
- `argv[]`
- `envp[]`
- `auxv[]`
- strings
- 16 bytes for `AT_RANDOM`
- `AT_PLATFORM = "x86_64"` or `"i686"`, with the corresponding pointer width

Current default environment:

```text
PATH=/usr/bin:/bin
HOME=/root            for root, otherwise /home/lxe-UID
PWD=/
TERM=xterm-256color
SHELL=/bin/bash
USER=root             or lxe-UID
LOGNAME=root          or lxe-UID
PS1=#<space>          or $<space>
LXE=1
```

If other accounts can change the home folder, `HOME` is `/dev/null`.

Auxiliary vector entries include:

| Entry | Purpose |
| --- | --- |
| `AT_PHDR` | program header table address |
| `AT_PHENT` | program header entry size |
| `AT_PHNUM` | program header count |
| `AT_PAGESZ` | page size |
| `AT_BASE` | interpreter base |
| `AT_ENTRY` | main executable entry |
| `AT_UID`, `AT_EUID`, `AT_GID`, `AT_EGID` | identity |
| `AT_PLATFORM` | platform string |
| `AT_RANDOM` | random bytes |
| `AT_EXECFN` | executable path |

## Memory Layout

Native anyOS keeps historical low user-space regions. Linux processes use the
same kernel VM infrastructure but omit the low identity window so Linux
`ET_EXEC` binaries around `0x400000` can be mapped safely.

Important Linux-related regions:

| Region | Address |
| --- | --- |
| Linux main PIE bias | `0x0000_5555_0000_0000` |
| Linux interpreter bias | `0x0000_7000_0000_0000` |
| high mmap base | `0x0000_0001_0000_0000` |
| user stack top | `0x0000_7FFF_FFFF_F000` |

### `brk`

`brk` uses the thread's current break. Low legacy heaps keep the normal anyOS
guards around DLIB and low mmap regions. High Linux PIE heaps can grow in the
canonical-low half, but are stopped before the fixed interpreter region at
`0x0000_7000_0000_0000`.

### `mmap`

Anonymous and file-backed private mappings are routed through the VMA
allocator. Linux `MAP_ANONYMOUS` accepts `fd = -1` in both common forms:

```text
0xffffffffffffffff
0x00000000ffffffff
```

The second form matters because some call sites pass an `int` `-1` through a
32-bit register write before the syscall.

## Terminal and Pipes

`SYS_LXE_SPAWN` inherits stdin/stdout pipe state from the caller. This lets
Linux children started from Terminal participate in interactive flows such as
`passwd`.

TTY support is still minimal. `isatty`, selected `ioctl` requests and
stdin/stdout/stderr `fstat` behavior are implemented only to the degree needed
by the current bootstrap path.

## Crash Recovery Notes

Linux binaries stress syscall and interrupt paths differently than native
apps. The x86 interrupt entry now detects user-stack RSP use before the first
push and switches to a recovery stack instead of escalating to double fault.
This protects against malformed or user-mode frames during Linux process
startup and syscall return paths.

## Compatibility Boundaries

Current known limitations:

- No complete `/proc`, `/sys` or `/dev`.
- No full signal model.
- No full pthread/futex implementation.
- Supported `clone` flags cover common pthread operations. Some Linux
  namespace and process-management combinations remain unsupported.
- No maintainer script execution for Debian packages.
- `ioctl`, `termios`, `mprotect`, `futex`, `prctl` and capability syscalls are
  partial shims.
- Linux security semantics are mapped onto existing anyOS users, permissions
  and capabilities only where currently needed.
