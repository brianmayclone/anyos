# Linux calls missing from LXE

Linux 7.0.14 x86-64 on 30 December 2026: 385 numbers, 275 entries, 110 missing entries.
Two more calls always return `ENOSYS`. An entry only counts a route through
`dispatch_checked`. Individual arguments, flags and restrictions may still change
the result. This count excludes i386, x32 and the private LXE extensions.

Run `python3 tests/compat/linux_calls.py` with Linux 7.0 headers to check the
tables against the kernel. Use `--header PATH` for another location of
`asm/unistd_64.h`. The check includes the second dispatch in `mqueue.rs`.
It does not run guest programs.

## What Debian 13 needs

The Debian 13.8 "trixie" survey used 33 Linux container runs with a filter
requesting ENOSYS for calls missing from LXE at the time. Each trace includes
helpers and child processes. Node.js and npm can share a runtime. A call in
two traces need not affect two independent implementations. These runs
cannot establish that the programs work in an LXE guest.

| Call | Who asks | Without it |
|---|---|---|
| `pidfd_open` | all of them, as the message bus and its launcher ask | go on |
| `fchmodat2` | `cp -a`, `rsync`, `tar`, `chmod -R` through the C library | go on. LXE has it now |
| `io_uring_setup` | Node.js, npm | go on with threads |
| `pkey_alloc` | Chromium, Node.js, npm | go on |
| `landlock_create_ruleset` | Chromium | goes on |
| `openat2` | Epiphany run | The single request used `O_PATH` with `IN_ROOT \| NO_MAGICLINKS`. It received ENOSYS. The run reported sandboxing disabled. |
| `quotactl`, `readahead` | Firefox | goes on. LXE now has `readahead` |
| `personality` | GDB, Maxima 5.46 of Debian 12 | GDB warns, Maxima does not start. LXE has it now, and Maxima gets the large heap it needs |
| `ptrace` | GDB under strace | GDB failed. The traced request returned EPERM, so this run cannot establish the effect of ENOSYS. |

Installing a package with `apt`, compiling and running with Go, Cargo and Java, and
converting a text with LibreOffice succeeded. Firefox, Chromium, Thunderbird, GIMP,
Inkscape, Blender, Kate, Audacity, OBS Studio, OpenShot, qBittorrent, mpv, VLC and the
GNOME programs kept running until the test ended them. Nobody used them further.

## IPv4 options

On IPv4 and IPv6 sockets, LXE returns an empty byte string for
`getsockopt(IPPROTO_IP, IP_OPTIONS)`. This leaves the value buffer alone
and sets the returned length to zero. Four zero bytes would tell programs
such as OpenSSH that options were present. Clearing the options succeeds.
LXE cannot send options and rejects a nonempty value with `ENOPROTOOPT`.

The [socket probe](../../tests/compat/linux_ip_options.c) covers x86-64
and i386, including the older i386 `socketcall` query.

## Process descriptors

`pidfd_open` (434 on x86-64 and i386) opens an LXE process in the caller's
PID namespace. It accepts `PIDFD_NONBLOCK` and `PIDFD_THREAD`. The latter
tracks an individual thread. The descriptor starts with `FD_CLOEXEC`.
LXE currently treats a clone sharing memory without `CLONE_THREAD` or
`CLONE_VFORK` as a worker. Opening its TID without `PIDFD_THREAD` returns
`ENOENT`.

`poll` and `epoll` report readability once the process exits and a hangup
after its status is consumed. They use the existing periodic readiness
check. Observing an exit leaves the status available for `waitpid`.
`waitid(P_PIDFD)` selects a child by its stable process or thread identity.
With `PIDFD_NONBLOCK`, a live child without a reportable event yields
`EAGAIN` unless the caller requested `WNOHANG`. See
`tests/compat/linux_pidfd_open.c` and `tests/compat/linux_pidwait.c`.
Creating a descriptor through `clone3` remains unsupported.

## Opening files

`openat2` (437 on x86-64 and i386) checks the three 64-bit fields of
`open_how` and accepts zero-filled extensions up to one page. Unknown bits, incompatible
`RESOLVE_BENEATH` and `RESOLVE_IN_ROOT`, and malformed `O_TMPFILE` requests
return `EINVAL`. GNU tar 1.35 opens each subdirectory relative to the
previous directory with `RESOLVE_BENEATH`, `O_PATH | O_DIRECTORY | O_NOFOLLOW`
and optional `O_CLOEXEC`. LXE supports this single-component lookup on
native exFAT directories inside the Linux root with no private mounts.
It rejects absolute names, parent traversal and symlinks, including links
with a trailing slash. `linux_i386.py` exercises both ABIs and checks
that replacing a renamed directory does not redirect an open handle.

Other valid path restrictions, `O_TMPFILE` or
access mode 3 still return `ENOSYS` before lookup so callers can keep
their existing fallback. Ordinary requests use `openat` with its existing
permission checks.
The restricted namespace keeps its existing syscall filter.
Run `tests/compat/linux_openat2.c` without arguments on Linux. In LXE pass
`--lxe` to check the explicit refusal of the directory-root request seen in
the Epiphany trace. Both modes also verify that a refused creation leaves
the parent directory unchanged.

## File read hints

On regular exFAT files, `readahead` and `posix_fadvise(..., POSIX_FADV_WILLNEED)`
ask the existing block cache to read ahead without moving the file position.
The request covers the boundary pages up to EOF and the sequential read budget.
Pending writes, low memory or a full queue can suppress the hint. Other filesystems
may ignore it. The other valid advice modes remain hints without a cache action.
The restricted namespace keeps its existing syscall filter.

`tests/compat/linux_readahead.c` checks descriptor errors, contents and file
position. The `vfs_readahead` kernel tests cover range selection.

## Pipe transfers

`splice` and `tee` transfer a prefix between two Linux stream pipes or FIFOs.
Only `splice` removes the transferred bytes from the input. A single call
can return a short count, up to 64 KiB. Pipe offsets return `ESPIPE`.
File and socket splice and packet pipes still return `ENOSYS`.
Run `tests/compat/linux_i386.py` to check both ABIs with `linux_splice.c`.
With Python 3.10 or later, run `linux_splice_python.py` inside LXE to check
`os.splice` with short reads, a nonblocking destination and end of input.

## Scheduling interval

`ioprio_get(IOPRIO_WHO_PROCESS, tid)` reports the default class NONE and
data zero for the calling thread (tid zero) or a visible live Linux thread.
Group and user queries and `ioprio_set` remain unavailable.

`sched_rr_get_interval` reports one scheduler tick for OTHER and BATCH.
The x86-64 call (148) and i386 time64 (423) use two 64-bit fields,
while i386 time32 (161) uses two 32-bit fields. Querying the interval
does not enable real-time policies or guarantee a minimum runtime.

## Always ENOSYS

| Call | Where |
|---|---|
| `mq_notify` (244) | The range 240–245 leads to `mqueue::syscall`, where 244 takes the default branch. |
| `rseq` (334) | The dispatcher returns the error directly. |

## No dispatch entry

The default branch returns `ENOSYS` so programs can use a fallback.
Numbers in parentheses are x86-64 syscall numbers. The table includes obsolete
numbers still assigned in the headers.

| Group | Calls | Plan |
|---|---|---|
| Processes by descriptor | `pidfd_send_signal` (424), `pidfd_getfd` (438), `process_madvise` (440), `process_mrelease` (448) | pidfd_open now supports polling for exit and reap |
| Paths | `name_to_handle_at` (303), `open_by_handle_at` (304) | File handles still missing |
| Moving data | `vmsplice` (278), `cachestat` (451) | File and pipe operations |
| Waiting | `futex_waitv` (449), `futex_wake` (454), `futex_wait` (455), `futex_requeue` (456) | For games |
| Asynchronous files | `io_setup` (206), `io_destroy` (207), `io_getevents` (208), `io_submit` (209), `io_cancel` (210), `io_pgetevents` (333), `io_uring_setup` (425), `io_uring_enter` (426), `io_uring_register` (427) | Needs a separate design |
| Debugging | `ptrace` (101), `perf_event_open` (298), `kcmp` (312), `uretprobe` (335), `uprobe` (336) | Separate design for ptrace |
| Memory | `mlockall` (151), `munlockall` (152), `remap_file_pages` (216), `userfaultfd` (323), `pkey_mprotect` (329), `pkey_alloc` (330), `pkey_free` (331), `memfd_secret` (447), `map_shadow_stack` (453), `mseal` (462) | As needed |
| Memory placement | `mbind` (237), `set_mempolicy` (238), `get_mempolicy` (239), `migrate_pages` (256), `move_pages` (279), `set_mempolicy_home_node` (450) | As needed |
| Own restrictions | `landlock_create_ruleset` (444), `landlock_add_rule` (445), `landlock_restrict_self` (446), `lsm_get_self_attr` (459), `lsm_set_self_attr` (460), `lsm_list_modules` (461) | Must enforce the restrictions |
| Mounts | `open_tree` (428), `move_mount` (429), `fsopen` (430), `fsconfig` (431), `fsmount` (432), `fspick` (433), `statmount` (457), `listmount` (458), `open_tree_attr` (467), `listns` (470) | For containers |
| Extended attributes | `setxattrat` (463), `getxattrat` (464), `listxattrat` (465), `removexattrat` (466), `file_getattr` (468), `file_setattr` (469) | As needed |
| Scheduling | `ioprio_set` (251), `rseq_slice_yield` (471) | As needed |
| Keys and watching files | `add_key` (248), `request_key` (249), `keyctl` (250), `fanotify_init` (300), `fanotify_mark` (301) | As needed |
| System time | `adjtimex` (159), `settimeofday` (164), `clock_settime` (227), `clock_adjtime` (305) | Controlled by anyOS |
| Administration | `syslog` (103), `vhangup` (153), `acct` (163), `reboot` (169), `iopl` (172), `ioperm` (173), `init_module` (175), `delete_module` (176), `quotactl` (179), `kexec_load` (246), `finit_module` (313), `kexec_file_load` (320), `bpf` (321), `quotactl_fd` (443) | Mostly reserved to anyOS |
| Interrupted calls | `restart_syscall` (219) | Check restart handling |
| Legacy interfaces | `uselib` (134), `ustat` (136), `sysfs` (139), `modify_ldt` (154), `_sysctl` (156), `create_module` (174), `get_kernel_syms` (177), `query_module` (178), `nfsservctl` (180), `getpmsg` (181), `putpmsg` (182), `afs_syscall` (183), `tuxcall` (184), `security` (185), `set_thread_area` (205), `get_thread_area` (211), `lookup_dcookie` (212), `epoll_ctl_old` (214), `epoll_wait_old` (215), `vserver` (236) | No current plans |
