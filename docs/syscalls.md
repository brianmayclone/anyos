# anyOS Syscall Reference

This guide covers the native anyOS syscall interface. Syscalls are the interface between user-space programs and the kernel.

## Calling Conventions

Native programs are 64-bit and use `SYSCALL`:

| Register | Purpose |
|----------|---------|
| RAX | Syscall number (in) / return value (out) |
| RBX | Argument 1 |
| R10 | Argument 2 (not RCX — SYSCALL clobbers RCX) |
| RDX | Argument 3 |
| RSI | Argument 4 |
| RDI | Argument 5 |

Clobbers: RCX (user RIP), R11 (user RFLAGS). `INT 0x80` serves 32-bit Linux programs only.

### Return Values

- **0**: Success (for most syscalls)
- **Positive value**: Success with data (fd, tid, byte count, etc.)
- **0xFFFFFFFF** (`u32::MAX`): Error / not found
- **0xFFFFFFFE** (`u32::MAX - 1`): Special (e.g. `STILL_RUNNING` for `try_waitpid`)
- **0xFFFFFFFD** (`u32::MAX - 2`): `PERM_NEEDED` when starting an app, `STOPPED` when checking a specific TID without blocking

---

## Process Management

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 1 | `exit` | status | — | Terminate current process with exit code |
| 6 | `getpid` | — | tid | Get current thread ID |
| 7 | `yield` | — | 0 | Yield CPU time slice to scheduler |
| 8 | `sleep` | ms | 0 | Block the calling thread for the requested milliseconds, rounded down to timer ticks with a minimum of one tick. Zero returns immediately. |
| 9 | `sbrk` | increment (i32) | old_brk | Grow/shrink process heap; returns previous break address |
| 10 | `fork` | — | child_tid (parent) / 0 (child) | Fork current process. Child gets copy of address space, returns 0. Parent returns child TID |
| 11 | `exec` | path_ptr, args_ptr | never returns / 0xFFFFFFFF | Replace current process image with new program. On failure returns error |
| 12 | `waitpid` | tid, child_tid_ptr, options | exit code or status | Wait for a specific TID or use `0xFFFFFFFF` for any child. Only the latter writes the returned child TID to an optional `u32` buffer. Set bit 0 of `options` for a nonblocking check. |
| 13 | `kill` | tid, sig | 0 or error | Send signal to thread. sig=0 or 9→SIGKILL (force-kill), 20→SIGTSTP (stop), 18→SIGCONT (continue), others→queued for delivery. Only root reaches programs of other users. A program may always stop what it started |
| 29 | `try_waitpid` | tid | exit code or status | Check a specific TID without blocking. Reading an exit code consumes it. |
| 247 | `getppid` | — | parent_tid | Get parent process/thread ID |
| 713 | `task_limit` | operation, value | count, limit or status | Query or lower the caller's inherited task budget. |

For a specific TID, nonblocking `waitpid` and `try_waitpid` return
`0xFFFFFFFD` for a stopped thread, `0xFFFFFFFE` for a running thread and
`0xFFFFFFFF` if the TID or exit status is unavailable. When checking for
any child, nonblocking `waitpid` returns `0xFFFFFFFE` if children remain
but none has exited, or `0xFFFFFFFF` if there are no children left to
wait for. Neither result writes a child TID.

A native parent can register for a child's exit before a fault by blocking
in `waitpid` or polling a running child. A nonblocking any-child wait
that returns `0xFFFFFFFE` registers all its live child processes.
The parent can collect a fault status (`128 + signal`) once, even after
the normal cleanup interval for detached processes. A poll by another
thread does not register the parent. This applies to native user processes
and excludes shared-address-space threads and unwatched helpers.

For `task_limit`, operation 0 returns the current ceiling, or `u32::MAX` when unlimited.
Operations 1 and 2 return the group's live task count and denied creations,
both zero outside a group. Operation 3 enters a child group with the requested
positive, strictly lower ceiling. It returns zero on success or `u32::MAX`
on error. Up to 32 nested native groups are supported. Existing siblings and
children remain in their original groups. The caller and its future descendants
count against every ancestor, across native, LXE and WXE process creation.
Threads consume one slot each. Exec and detaching preserve group membership.

Operation 4 takes the rights of an administrator from the calling process and all
it starts, for good. As root it then only reaches files that belong to root or that
everybody may use, and cannot change its identity any more. It returns zero on
success.

LXE additionally exposes a per-launch cgroup v1 hierarchy at
`/sys/fs/cgroup/pids`. Non-root groups expose `pids.max`, `pids.current`
and `pids.events`. Administrators in the controller root can place tasks in
groups or set limits, including zero and `max`. Both native and LXE ceilings
apply to new tasks. Lowering a limit leaves existing tasks running.
These limits govern task creation only. CPU time and memory are separate
resources.

## Process Spawning

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 27 | `spawn` | path_ptr, stdout_pipe, args_ptr, stdin_pipe | TID or status | Start a program by path. Pass `0xFFFFFFFF` for `stdout_pipe` and 0 for `stdin_pipe` to inherit the caller’s streams. |
| 28 | `getargs` | buf_ptr, buf_size | bytes written | Copy up to `buf_size` bytes of the calling thread’s command line without adding a NUL. An empty command line or a failed copy returns zero. |
| 314 | `detach` | child_tid | 0, count or 0xFFFFFFFF | Detach a child process so it survives parent exit. Only the direct parent may detach. Sets the child's parent_tid to 0, exempting it from cascade-kill on parent termination. Returns 0 on success, 0xFFFFFFFF if child not found or not owned by caller. With child_tid 0 the caller gets the processes that its Linux programs leave behind from now on. Those it already has go on without it if they have a session of their own. The result is the number of the others, which end with the caller |
| 315 | `spawn_streams` | path_ptr, stdout_pipe, args_ptr, stdin_pipe | TID or status | Start a child with distinct nonzero stdout and stdin pipes. Binary streams bypass terminal echo and newline conversion. Requires both CAP_PROCESS and CAP_PIPE |
| 728 | `spawn_redirected` | path_ptr, terminal_pipe, args_ptr, stdin_pipe, fd << 32 \| pipe | TID or status | Start a child in a terminal. Its output 1 or 2 (`fd`), or both with 3, goes to `pipe` unchanged and is no terminal. Requires both CAP_PROCESS and CAP_PIPE |
| 735 | `spawn_files` | path_ptr, stdout_pipe, args_ptr, stdin_pipe, (out + 1) \| (err + 1) << 16 \| streams << 32 \| errors_pipe << 33 | TID or status | Start a child whose output 1, 2 or both go to files that the caller has open for writing. They share the position. The child gets no other descriptor of the caller. The rest goes through a terminal over both pipes, or through the pipes as they are with `streams` 1. With `streams` and errors_pipe, errors without a file go to a terminal that writes into this pipe, not to stdout_pipe. That is for a program whose output is the input of another one. With stdout_pipe 0xFFFFFFFF, streams 0 and errors_pipe 0, inherit the remaining standard streams from the caller. In this mode stdin_pipe 0 preserves stdin. Values 1 through 0xFFFF select a readable file descriptor plus one, even when both output slots are zero. Requires both CAP_PROCESS and CAP_PIPE |
| 710 | `lxe_spawn` | path_ptr, args_ptr | tid or 0xFFFFFFFF | Spawn a Linux x86_64 ELF through the LXE ABI layer |
| 711 | `wxe_spawn` | path_ptr, args_ptr | tid or 0xFFFFFFFF | Spawns a Windows x86_64 PE through WXE. Current tier supports PE32+ console image loading, WXE System32 DLL import mapping, fixed PEB/process parameters, name/ordinal export lookup, PE forwarders and first fd-backed console/file APIs; TLS callbacks still fail closed |
| 738 | `local_only` | set | 0 or 1 | With `set` 1 the process and everything that it starts from then on listen only for TCP connections of the same user on this computer. That cannot be taken back, also not by `exec`, `fork` or another user ID. It is no sandbox and restricts nothing else. Listening at any other address of the computer fails with `EACCES` for Linux programs, and listening at all addresses becomes 127.0.0.1 or ::1. A UDP port takes datagrams of the same user on this computer and answers from where the process has sent something before. The answer is 1 if the rule holds for the caller |
| 750 | `draw_only` | set | 0 or 1 | With `set` 1 the process and everything that it starts from then on have only their memory, the time, and the files and local connections that are already open. They open nothing by name or number, reach no network and start no programs. Refused calls return an error and do not end the process. That cannot be taken back. The permitted calls are in `kernel/src/task/draw_only.rs`. Used by programs that handle pages of others. The answer is 1 if the rule holds for the caller |
| 739 | `tcp_listen_local` | port, backlog | listener_id or 0xFFFFFFFF | `tcp_listen` for one listener that takes only connections of the same user on this computer. The caller itself stays unrestricted |
| 731 | `wxe_adopt` | counts_out (3 × u32) | 0 or error | Give files that older Windows installations closed for others to `windows-setup`: `Windows`, `Program Files`, `Program Files (x86)` and `ProgramData` on drive C:. Files with several names, symbolic links and the settings of users stay. Stores the number of changed files, of files with several names and of folders that could not be read. Root only. With 0 instead of the address anyone can ask how far the start of the system is with the libraries of Windows programs, this and the automatic services (0 not begun, 1 busy, 2 finished or its thread has ended), 3 says that the calling thread begins with it and 1 that it is finished (both root only), 2 asks whether Windows code takes the caller for an administrator (1 for root and `windows-setup`). |
| 734 | `wxe_registry` | call_ptr | Number, or bit 31 with an error of Windows | Reads and changes the registry of Windows programs for native parts of WXE. The structure and operations are in `kernel/src/syscall/windows/hives/mod.rs`, see [Registry](wxe/registry.md). |
| 727 | `mxe_spawn` | args_ptr, args_len, env_ptr, env_len | tid or 0xFFFFFFFF | Start a macOS program in `/System/mxe/bin/mxe-host` with the working directory and terminal or pipes of the caller. Both blocks hold NUL-terminated strings: program path and arguments (up to 64 KiB), NAME=VALUE entries (up to 32 KiB). Requires CAP_PROCESS |

`spawn`, `spawn_streams`, `spawn_redirected` and `spawn_files` return
`0xFFFFFFFF` on error. For an app bundle they can also return
`0xFFFFFFFD` when a [permission dialog](#permission-flow) is needed.
If a single-instance app is already running for the same user, the
kernel requests focus and returns its existing TID. Its parent and
streams stay unchanged.

Numbers 715–717 are reserved. Earlier versions used them to start Android programs.
AXE now starts its launcher through [`lxe_spawn`](architecture.md#from-the-double-click-to-the-first-instruction).

## Threading

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 170 | `thread_create` | entry_rip, user_rsp, name_ptr, name_len, priority | tid or 0 | Create new thread in current process address space |
| 171 | `set_priority` | tid (0=self), priority (0–127) | 0 or error | Change thread scheduling priority (0=lowest/idle, 127=highest/real-time) |
| 725 | `cpu_affinity` | 0, writable u64 pointer or 1, mask low u32, mask high u32 | 0 or error | Read or replace the calling process CPU set. Bit 0 selects CPU 0. Reject empty sets and offline CPUs. |
| 726 | `power` | op, value | value, 0 or error | Built-in display and sleep. 0 brightness in percent, 1 set it, 2 lid (0 none, 1 closed, 2 open), 3 sleep and 4 display dark (desktop or root only), 5/6 read and 7/8 replace the two settings words of `anyos_std::power::Policy`. 9 tells whether the I²C touchpads are on, 10 switches them on (1) or off (0) until the next start (desktop or root only), both with an error if there is none |
| 736 | `driver_visit` | op, ptr, len | value, 0 on error | The visit of Remote Driver Assistance, only in versions built with `ANYOS_DRIVER_ASSISTANCE`, otherwise always 0. 0 answers 1 + restarts that are left (0 without a visit). 1 begins one with up to 4096 bytes of data (only the app, after `Action::DriverVisit`). 2 reads and 3 replaces the data, 5 restarts the computer (only the program of the visit). 4 ends it (that program, or the desktop before a sign-in); for the desktop it returns when the drivers of the visit are gone, and restarts the computer if one of them stays). 6 starts the program with the account `driver-visit` and answers its TID (only the desktop before a sign-in). Only the program of the visit: 7 text that a permission for a driver has to name, 8 tries a signed driver, 9 states of the drivers, 10 what one of them printed, 11 unloads one, 12 the developer is connected, so that restarts count anew. 14 reads the configuration space of the PCI device whose bus, slot and function the data begin with, 15 an ACPI table (signature and number), 16 lets the next start test the graphics driver with this name, once. 17 text that a permission to stay has to name, 18 offers a driver that runs to stay, 19 the answer of the person (length 1 keeps them, once an administrator has agreed), 23 asks an administrator for that (1 waiting, 2 allowed, 3 denied). For all: 20 the drivers that stayed (name, device, state, reason). Only `driverctl` once an administrator has agreed: 21 removes the one with this name, 22 lets a blocked one load again. 7 to 11 and 16 to 18 only with `ANYOS_VISIT_DRIVERS`, 13 answers 1 with it, 17 to 23 only with `ANYOS_KEPT_DRIVERS` |
| 172 | `set_critical` | — | 0 or 0xFFFFFFFF | Mark the calling thread as critical. During stack pointer recovery the scheduler puts it back on the ready queue. This does not detach it from its process. |

## Memory Management

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 14 | `mmap` | size | vaddr or 0xFFFFFFFF | Allocate anonymous pages (returns address from `0x70000000`) |
| 15 | `munmap` | addr, size | 0 or error | Free mapped pages; addr must be page-aligned |
| 631 | `mmap64` | size | vaddr or 0xFFFFFFFFFFFFFFFF | Allocate anonymous pages above 4 GiB, for large buffers of 64-bit programs |
| 632 | `munmap64` | addr, size | 0 or error | Free pages of `mmap64` and `mmap_pageable` |
| 635 | `mmap_pageable` | size | vaddr or 0xFFFFFFFFFFFFFFFF | Reserve private memory above 4 GiB that gets pages on first use and can be swapped out. Not for buffers of devices. x86-64 only |
| 636 | `protect_code` | addr, size, execute | 0 or error | Switch pages from `mmap` between writable (0) and executable (1), never both. x86-64 only |

## File I/O

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 2 | `write` | fd, buf_ptr, len | bytes_written | Write to file descriptor (1=stdout, 2=stderr, 3+=files) |
| 3 | `read` | fd, buf_ptr, len | bytes_read | Read from file descriptor (0=stdin, 3+=files) |
| 4 | `open` | path_ptr, flags, — | fd or error | Combine flags for write (1), append (2), create (4), truncate (8), close on exec (16), synchronous writes (32) and a nonblocking exclusive advisory lock (64). The lock requires an existing file and cannot be combined with create or truncate. |
| 5 | `close` | fd | 0 or error | Close file descriptor |
| 105 | `lseek` | fd, offset (i32), whence | new_position or error | Seek from the start (0), current position (1) or end (2). Positions above `u32::MAX` return `u32::MAX`. Use `lseek64` for the full position. |
| 106 | `fstat` | fd, buf_ptr | 0 or error | Writes type, size, position and modification time as four little-endian `u32` values (16 bytes total). Size and position saturate at `u32::MAX`. |
| 107 | `ftruncate` | fd, length | 0 or error | Truncate open file to given length |
| 108 | `isatty` | fd | 1 or 0 | Returns 1 for a terminal and 0 for a file or pipe, including redirected standard streams. With no descriptor table entry, descriptors 0 through 2 default to 1. |

## Desktop and native video

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 211 | `random_strong` | destination, bytes | bytes copied or 0 | At most 256 bytes. Requires a complete read from a hardware or VirtIO random source. |
| 522 | `gpu_video` | op, index or handle, x, y, flags | operation result or 0xffffffff | x86-64 native H.264. Only query is available without display permission. |
| 523 | `gpu_venus` | operation | result or zero | Operation 0 opens one Venus protocol context per address space. The kernel releases it at process teardown. Operation 1 returns the renderer Vulkan instance version or zero. Operation 2 takes the adapter index as its second argument and verifies the graphics queue, returning one on success. |
| 708 | `desktop_session` | op | token, frame serial or 0 | Query active session (0) or frame serial (3). Only the compositor may publish login (1), logout (2) or a frame (4) or that somebody uses the computer (9), and ask for the place of a window embedded in another process (7, host, 40-byte result; see wxe/ui.md). Everybody may ask for the thread of the running desktop (8), which changes when a standard user signs out. Root may ask for the milliseconds since somebody used the computer, also from remote (10), and allow that every program is asked to close (11), which the compositor takes back (12). |

The desktop token combines generation in the high half and UID in the low
half. Zero means no session. The frame serial grants no capture permission.
[Remote Desktop](rdp.md) checks both account policy and the current token.

The [video ABI](../libs/libgpu_abi/src/encode.rs) has four operations.
The [Rust client](../libs/libsyscall/src/encoder.rs) closes streams on drop.
Handles are scoped to one address space and expire at process exit.

| Op | Second argument | x | y | flags | Result |
|---|---|---|---|---|---|
| 0 query | adapter index | output pointer | 32 | version 1 | descriptor length |
| 0 query | `0xffffffff` | output pointer | 8 | version 1 | RAM test status length, only after `gpu=stage` |
| 1 open | descriptor location | width | height | version 1 | stream handle |
| 2 submit | stream handle | packed XRGB pointer | Annex B output pointer | capacity in high 32 bits and force-IDR bit 0 | packet bytes |
| 3 close | stream handle | 0 | 0 | 0 | 0 |

Use macroblock-aligned dimensions and the exact capacity returned by
`Shape::max_packet`. Each stream uses private kernel buffers. Only a
successful device probe can expose hardware capability bits. The final
descriptor word records chip verification (bit 0) and firmware format
validation (bit 1) independently of the active capabilities.
The [firmware RAM test](gpu-initialisierung.md) returns two little-endian
32-bit status words, AMD first and NVIDIA second. Both use the same
status layout as the adapter descriptor.

| Bits | Meaning in ascending bit order |
|---|---|
| 0–2 | chip verified, firmware format checked, buffers staged |
| 3–6 | PSP responded, VCN CPU ready, FSP responded, GSP ready |
| 7–9 | timeout, validation or device error, resources quarantined |
| 10–13 | firmware missing, allocation failed, device in use or ambiguous, unsupported state |
| 14–15 | initialization requested, MMIO unavailable |
| 16–31 | reserved, must be zero |

## Filesystem Operations

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 23 | `readdir` | path_ptr, buf_ptr, buf_size | entry_count or error | Each 64-byte entry contains type (u8), name length (u8), flags (u8), one padding byte, size (u32) and a 56-byte field holding up to 55 name bytes plus NUL. |
| 89 | `readdir_long` | path_ptr, buf_ptr, buf_size | entry_count or error | Each 264-byte entry contains type (u8), flags (u8), name length (u16), size (u32) and up to 256 name bytes. A full name field has no trailing NUL. |
| 24 | `stat` | path_ptr, buf_ptr | 0 or error | Follow symlinks. Supply 28 bytes for type, size, flags, uid, gid, mode and modification time, each a little-endian `u32`. A null buffer skips the output. |
| 25 | `getcwd` | buf_ptr, buf_size | length or error | Get the current thread’s working directory. Allow space for the trailing NUL, which the length excludes. The kernel uses at most 4096 bytes including the NUL. |
| 26 | `chdir` | path_ptr | 0 or error | Set the current thread’s working directory. |
| 90 | `mkdir` | path_ptr | 0 or error | Create directory |
| 91 | `unlink` | path_ptr | 0 or error | Delete file |
| 92 | `truncate` | path_ptr | 0 or error | Truncate file to zero bytes |
| 96 | `symlink` | target_ptr, link_path_ptr | 0 or error | Create symbolic link |
| 97 | `readlink` | path_ptr, buf_ptr, buf_size | bytes_read or error | Copy up to `buf_size` bytes of the symlink target. The kernel adds a NUL only if space remains. The count excludes it. |
| 98 | `lstat` | path_ptr, buf_ptr | 0 or error | Use the same 28-byte layout as `stat`. Leave the final symlink unresolved. Bit 0 of flags identifies a symlink. |
| 99 | `rename` | old_path_ptr, new_path_ptr | 0 or error | Rename/move file or directory |
| 747 | `rename_new` | old_path_ptr, new_path_ptr | 0 or error | Like `rename`, but the new name has to be free (EEXIST), and no link is followed, also none on the way. A link itself can be moved. Only on one exFAT volume, else EXDEV: the caller copies |
| 109 | `statfs` | path_ptr, unused, buf_ptr | 0 or error | Pass a NUL-terminated path. Output: 24 bytes [total_bytes:u64, used_bytes:u64, free_bytes:u64] LE |
| 224 | `chmod` | path_ptr, mode (u16) | 0 or error | Change file permission mode (owner or root only) |
| 225 | `chown` | path_ptr, uid, gid | 0 or error | Change file owner/group (root only) |
| 732 | `window_news` | op, seen, ms | number or 0 | For the window host of a Windows program. `op`: 0 = number of news of this thread, 1 = sleep until that is no longer `seen` or `ms` have passed (100 at most), 2 = wake the thread that owns the window of this host, 3 = 1 if all windows that the program created earlier are on the desktop, 4 = the desktop has the window of this host. A caller that hosts no window wakes nobody |
| 730 | `file_size` | path_ptr or fd, how, size_out | 0 or error | Store the size of a file as u64. `how`: 0 = path, 1 = path without following a symbolic link at its end, 2 = fd. `stat`, `lstat`, `fstat` and `readdir` say 0xFFFFFFFF for larger files |
| 729 | `set_file_time` | path_ptr, seconds (u32) | 0 or error | Set when a file was last changed and read, in seconds since 1970 UTC. 0 means now. Owner or root only. A symbolic link at the end of the path is not followed |

`readdir` and `readdir_long` return the number of complete entries written. A null
buffer or a buffer too small for one entry requests the total count instead.
Denied read permission returns zero. Name lengths count bytes. Multi-byte
fields are little-endian. Type 0 means a regular file, 1 a directory and 2
a device. Bit 0 of flags identifies a symlink.

## Mount System

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 93 | `mount` | mount_path_ptr, device_path_ptr, fs_type | 0 or error | Mount filesystem. fs_type: 0=FAT/exFAT, 1=ISO9660, 4=NTFS, 5=SMB, 6=removed, never use it again, 8=SquashFS, 9=iSCSI, 10=NVMe/TCP. Types 9/10 take target URIs and require network and filesystem capabilities; see [network block mounts](network-block-storage.md). FAT/exFAT accepts a numeric device ID or device path. ISO9660 accepts an absolute path to an image file. Use `//ip/share` for SMB. |
| 94 | `umount` | mount_path_ptr | 0 or error | Unmount filesystem |
| 95 | `list_mounts` | buf_ptr, buf_len | bytes_written or error | Each row is `mount_path\tfs_type\tdev_id\n` with a decimal device ID. The count excludes the final NUL. A short buffer can end mid-row. |
| 721 | `smb_dfs` | input, len, output, capacity | bytes or error | Request [DFS referrals](smb.md) from an IPv4 server. Input is four address bytes followed by a UTF-8 path starting with one backslash. Output is a raw MS-DFSC response up to 65536 bytes. Requires network. |
| 723 | `smb_mount_private` | request, len, [output, capacity] | 0 mounted, referral length or error | Mount a signed SMB share for the calling UID. Input is a little-endian u64 nonce, four IPv4 bytes, then NUL-separated UTF-8 host, share, login and password without a final NUL. For a folder, append NUL and the UTF-8 suffix beginning with / and supply an output buffer of 8 to 65536 bytes. A signed referral returns data without mounting or connecting to the target. Input limit 4096 bytes. Requires network and filesystem. The reserved suffix `@shares` instead queries IPC$/SRVSVC without mounting and returns newline-separated UTF-8 share names plus a final NUL in the output buffer (32 to 65536 bytes). Guest login may be empty. Wipe the buffer after the call. |

## Networking — Configuration & Diagnostics

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 40 | `net_config` | cmd, buf_ptr | status | Capability `network`. Root only: 1, 6, 8, 11, 13, 14–17, 26, 27; root or the owner of the active desktop session: 2, 3 (a caller without the right gets 0xFFFFFFFF); everything else is open to users within the limits below. cmd: 0=get, 1=set (root), 2=disable (root or desktop user), 3=enable (root or desktop user), 4=query_enabled, 5=query_available, 6=reload_hosts (root), 13=flush_dns_cache (root), 14–17=packet trace on/off/clear/read (root), 22=traceroute probe (12-byte in/out: [ip:4, ttl:u8, proto:u8 0=ICMP echo/1=UDP to 33434–33533/2=TCP SYN to 443/3=TCP SYN to 80, seq:u16, timeout_ms:u32] → [from:4, kind:u8 0=reached/1=ttl expired/2=unreachable, pad:3, rtt_us:u32]; reached = echo reply, "port unreachable" from the target (UDP) or SYN-ACK/RST of the target (TCP; both alike, so it reveals no port state, and the stack resets the half-open attempt); returns 0, 0xFFFFFFFF on timeout/error, 0xFFFFFFFE throttled; the echo identifier or source port (42000–42999) is a random kernel-chosen value per probe, UDP probes also check the random destination port and TCP probes the random initial sequence number quoted back, so answers are only delivered to the probing thread and unsolicited answers are dropped; limits: users 40 probes/s and 4 in flight, root 200/s and 16; never the host itself, loopback, multicast or broadcast), 23=ARP sweep ([start_ip:4, count:u32≤256], returns requests sent; budget of 768 requests per 10 s for users and 3072 for root, a sweep is cut short when it is used up and returns 0 once exhausted), 24=ARP table with ages (256×16 bytes [ip:4, mac:6, pad:2, age_ms:u32], returns count). 25=OS-fingerprint probe (56-byte in/out: [ip:4, port:u16, variant:u8 0..=3, pad, timeout_ms:u32] → one record [ip:4, ttl, ip_flags (bit0 DF, bit1 options truncated), ip_id:u16, window:u16, src_port:u16, ip_len:u16, tcp_flags, opt_len, seq:u32, ack:u32, ms:u32, options:28]; returns 0, or 0xFFFFFFFE throttled / 0xFFFFFFFD target not allowed / 0xFFFFFFFC no answer / 0xFFFFFFFF error; users may probe the local subnet at 8 per second, root any unicast address at 32 per second, nobody broadcast, multicast, loopback or the host itself), 26=passive OS-fingerprint control (1 byte: 0 off and forget, 1 on, 2 query; root only), 27=read and clear passive records (16×56 bytes, returns count; root only). 28=SYN scan of one port (12-byte in: [ip:4, port:u16, pad:2, timeout_ms:u32]; returns 0 open (SYN-ACK), 1 closed (RST), 0xFFFFFFFE throttled, 0xFFFFFFFD target not allowed, 0xFFFFFFFC no answer (filtered), 0xFFFFFFFF error; same target rules as 25, own rate bucket of 200 per second for users and 1000 for root, no connection is established). 22-28 only in the initial namespace. Buffer: 24 bytes [ip:4, mask:4, gw:4, dns:4, mac:6, link:1, pad:1] |
| 41 | `net_ping` | ip_ptr, seq, timeout_ticks | rtt_ticks or 0xFFFFFFFF | ICMP echo request; returns round-trip time in PIT ticks |
| 42 | `net_dhcp` | buf_ptr | 0 or error | DHCP discovery and auto-configuration. Root only |
| 43 | `net_dns` | hostname_ptr, result_ptr | 0 or error | DNS name resolution; writes 4-byte IPv4 address to result_ptr |
| 159 | `net_ping6` | ip6_ptr, seq, timeout_ticks | rtt_ticks or 0xFFFFFFFF | ICMPv6 echo request. ip6_ptr points to 16 bytes |
| 160 | `net_dns6` | hostname_ptr, result_ptr | 0 or error | Resolve an AAAA record; writes a 16-byte IPv6 address |
| 44 | `net_arp` | buf_ptr, buf_size | entry_count | Get ARP table. Each entry: 12 bytes [ip:4, mac:6, pad:2] |
| 50 | `net_poll` | — | 0 | Process pending network packets (triggers RX ring processing and TCP dispatch) |

## Networking — TCP

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 100 | `tcp_connect` | params_ptr, —, — | socket_id or 0xFFFFFFFF | Connect to remote host. Params: 12 bytes [ip:4, port:u32, timeout:u32] |
| 101 | `tcp_send` | socket_id, buf_ptr, len | bytes accepted or error | Send data on TCP socket. Accepted bytes are delivered also after `tcp_close` |
| 102 | `tcp_recv` | socket_id, buf_ptr, len | bytes_received (0=EOF) | Receive data from TCP socket |
| 103 | `tcp_close` | socket_id | 0 | Close TCP connection |
| 104 | `tcp_status` | socket_id | state_enum | Get TCP connection state |
| 130 | `tcp_recv_available` | socket_id | bytes or 0xFFFFFFFE (EOF) | Check bytes available without blocking |
| 131 | `tcp_shutdown_wr` | socket_id | 0 | Half-close: send FIN, can still receive |
| 132 | `tcp_listen` | port, backlog | listener_id or 0xFFFFFFFF | Listen for incoming TCP connections on port. Ports below 1024 need root |
| 133 | `tcp_accept` | listener_id, result_ptr | 0 or 0xFFFFFFFF | Accept connection. Writes to result_ptr: [socket_id:u32, ip:u8[4], port:u16, pad:u16] |
| 134 | `tcp_list` | buf_ptr, max_entries | entry_count | List all active TCP connections. Each entry: 16 bytes [local_ip:4, local_port:u16, remote_ip:4, remote_port:u16, state:u8, owner_tid_low:u8, recv_buf_len:u16] |
| 751 | `tcp_list_ext` | buf_ptr, max_entries, entry_size | entry_count | Same connections and visibility as 134. Each 20-byte record contains the original 16 bytes followed by the full little-endian owner TID (u32). Other entry sizes return u32::MAX without writing. |
| 752 | `file_versions` | op, a, b, c | depends on op | Earlier versions of a file. 7 to 9: copies for an update. See [File versions](filesystem-versions.md#interface) |
| 136 | `tcp_accept_nowait` | listener_id, result_ptr | 0 or 0xFFFFFFFF | Non-blocking accept. Returns immediately: connection if pending, or 0xFFFFFFFF if none ready. Same result format as `tcp_accept` |
| 163 | `tcp_connect_v6` | params_ptr | socket_id or 0xFFFFFFFF | Connect over IPv6. Params: 24 bytes [ip6:16, port:u16, pad:u16, timeout:u32] |
| 165 | `tcp_accept_v6` | listener_id, result_ptr | 0 or 0xFFFFFFFF | Accept an IPv6 connection. Result: 24 bytes [socket_id:u32, ip6:16, port:u16, pad:u16] |

## Networking — UDP

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 150 | `udp_bind` | port | 0 or error | Bind to UDP port, create receive queue. Ports below 1024 need root; port 68 (kernel DHCP client) is refused for everyone. Until it is released, only programs of the same user can receive from it, send from it, change its options or release it |
| 151 | `udp_unbind` | port | 0 or error | Release UDP port binding |
| 152 | `udp_sendto` | params_ptr | bytes_sent or error | Send datagram. Params: 20 bytes [dst_ip:4, dst_port:u16, src_port:u16, data_ptr:u32, data_len:u32, flags:u32]; flags bit 0 = force broadcast, bit 31 (`UDP_SEND_PTR64`) = 24-byte block with the upper 32 bits of data_ptr at offset 20 |
| 153 | `udp_recvfrom` | port, buf_ptr, buf_len | total_bytes | Receive datagram. Header: [src_ip:4, src_port:u16, payload_len:u16] + payload |
| 154 | `udp_set_opt` | port, opt, val | 0 or error | Set socket option. opt: 1=SO_BROADCAST, 2=SO_RCVTIMEO (ms, 0=non-blocking) |
| 155 | `udp_list` | buf_ptr, max_entries | entry_count | List all bound UDP ports. Each entry: 8 bytes [port:u16, owner_tid_low:u16, recv_queue_len:u16, owner_tid_high:u16] |
| 162 | `udp_sendto_v6` | params_ptr | bytes_sent or error | Send a datagram over IPv6. Params: 28 bytes [dst_ip6:16, dst_port:u16, src_port:u16, data_ptr:u32, data_len:u32] |
| 164 | `udp_recvfrom_v6` | port, buf_ptr, buf_len | total_bytes | Receive a datagram over IPv6. Header: [src_ip6:16, src_port:u16, payload_len:u16] + payload |
| 156 | `net_stats` | buf_ptr, buf_size | 0 or error | Get network protocol statistics. Output: 104 bytes [rx/tx packets, bytes, errors (each u64), TCP counters] |

## Networking — WiFi

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 158 | `wifi` | cmd, buf_ptr, buf_len | varies | WiFi management. Capability `network` for every command; 4=connect, 5=disconnect and 8=join need root or the owner of the active desktop session (like a Linux desktop's network-control); other users and the login screen are refused. cmd: 0=is_available (returns 1/0), 1=get_state (0=disconnected, 1=scanning, 2=associating, 3=authenticating, 4=connected), 2=start_scan, 3=read_scan_results (each entry 48 bytes: [bssid:6, ssid:32, ssid_len:1, channel:1, rssi:1, security:1, pad:6]), 4=connect (buf: [ssid_len:1, ssid:32, pw_len:1, pw:64]), 5=disconnect, 6=get_connection_status (48-byte struct), 7=radio availability, 8=join, 9=security capability, 10=Intel diagnostics (zero-based index in buf_ptr, zero if absent, model in bits 0–15, packaged digest and layout valid in bit 16, switch in bits 17–18 with 0 unknown, 1 unblocked, 2 blocked), 14=why the last attempt to join ended (0=none, 1=password cannot belong to the network, 2=network announces another name, 3=another protection, 4=demands an unsupported protection, 5=access point did not answer or refused, 6=ended during the key exchange) |

## Pipes / Named IPC

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 45 | `pipe_create` | name_ptr | pipe_id or 0 | Create a pipe or replace one with the same stored name. A name reserved for another program returns 0. |
| 46 | `pipe_read` | pipe_id, buf_ptr, len | bytes read or `u32::MAX` | Read without blocking. An empty pipe returns 0 even if more data may arrive. |
| 47 | `pipe_close` | pipe_id | 0 | Destroy the pipe and discard buffered data if the caller has read access. |
| 48 | `pipe_write` | pipe_id, buf_ptr, len | bytes written or `u32::MAX` | Write up to 64 KiB. Check the count before sending the rest. |
| 49 | `pipe_open` | name_ptr | pipe_id or 0 | Look up an existing pipe by its exact stored name. |
| 180 | `pipe_list` | buf_ptr, buf_size | total pipe count | Copy as many complete 80-byte records as fit. The total includes records that did not fit. |
| 331 | `pipe_set_eof` | pipe_id | 0 | Mark a named pipe as finished. Blocking stdin readers (streams/pipeline stages) get EOF (0) once buffered data is drained. Also set automatically for a thread's stdout pipe when it exits |
| 332 | `pipe_wait_readable` | pipe_id | 1, 0 or `u32::MAX` | Wait without consuming data. Returns 1 for buffered data, 0 when empty after EOF or reader exit, and `u32::MAX` if closed or replaced. Another reader may consume the data first. |

Use NUL-terminated names of at most 63 bytes. Each `pipe_list` record
starts with two little-endian `u32` values, the pipe ID and the buffered
byte count. A 64-byte NUL-padded name and eight zero bytes follow.
A null buffer requests the count alone.

Named pipes hold up to 256 KiB. Each native `pipe_read` or `pipe_write`
transfers at most 64 KiB. An atomic write that would exceed the available
space returns zero and leaves the FIFO intact. For a valid nonempty buffer
both calls return `u32::MAX` if the pipe no longer exists or access is denied.

With a null buffer or a length of zero, both calls return 0 before
checking the pipe ID.

The kernel stages short messages of up to 256 bytes on the stack. Polling an
empty pipe needs no heap allocation, even with a large destination. For a
larger read, the kernel releases the lock before allocating and rechecks the
pipe by ID. Another reader may have drained the pipe in the meantime.

## Shared Memory

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 140 | `shm_create` | size | shm_id (>0) or 0 | Create shared memory region. The number is random, 31 bits long; whoever is told it may map the region |
| 141 | `shm_map` | shm_id | vaddr or 0 | Map shared memory into current process. After many unknown numbers the call waits |
| 142 | `shm_unmap` | shm_id | 0 or error | Unmap shared memory from current process |
| 143 | `shm_destroy` | shm_id | 0 or error | Destroy shared memory (creator only) |

On x86-64, threads in one address space share a single SHM mapping.
Fork inherits that mapping at the same virtual address. The creator
retains the right to destroy the region. Destroy releases the ownership
reference. Existing mappings remain valid until each address space
unmaps the region or exits.

## Event Bus

Each event contains five native-endian `u32` words (20 bytes). The first
word identifies the event type. A subscription filter of 0 accepts every
broadcast type. Any other filter matches that word exactly. Each subscription
queues up to 512 events in arrival order and drops the oldest on overflow.

Both poll calls remove the next event before copying it. They return 0 when
there is no event, 1 on success and `u32::MAX` if the copy fails. Passing a
null buffer discards the event and returns 1 if one was available.

### System Events

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 60 | `evt_sys_subscribe` | filter | sub_id | Subscribe to system events |
| 61 | `evt_sys_poll` | sub_id, buf_ptr | 1, 0 or u32::MAX | Remove the next system event |
| 62 | `evt_sys_unsubscribe` | sub_id | 0 | Unsubscribe from system events |

### Module Channels

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 63 | `evt_chan_create` | name_ptr, name_len | channel_id or 0 on copy failure | Create or reuse a channel. The ID is the djb2 hash of up to 256 bytes from the start of the name |
| 64 | `evt_chan_subscribe` | chan_id, filter | sub_id | Subscribe to channel events |
| 65 | `evt_chan_emit` | chan_id, event_ptr | 0 or u32::MAX | Broadcast to matching subscribers. On `compositor`, `dock`, `displayd`, `fontd` and `sessionhost` only service subscriptions receive client broadcasts |
| 66 | `evt_chan_poll` | chan_id, sub_id, buf_ptr | 1, 0 or u32::MAX | Remove the next event from a subscription of this process |
| 67 | `evt_chan_unsubscribe` | chan_id, sub_id | 0 | Remove this process's subscription |
| 68 | `evt_chan_destroy` | chan_id | 0 | Remove the subscriptions of this process. The channel ends with the last one |
| 69 | `evt_chan_emit_to` | chan_id, sub_id, event_ptr | 0 or u32::MAX | Send directly to one subscriber regardless of its broadcast filter |
| 70 | `evt_chan_wait` | chan_id, sub_id, timeout_ms | 1 or 0 | Check readiness without consuming an event |

Both emit calls return `u32::MAX` for an unreadable or refused event.
A return of 0 does not guarantee delivery, even if a target was specified.

Pass 0 to `evt_chan_wait` for an immediate check. A timeout of `u32::MAX`
requests a single 60-second wait. The call returns 1 when events are queued
and 0 on timeout, an unavailable subscription or a wake with an empty queue.
Use `evt_chan_poll` to retrieve events. Another reader may have drained the
queue by the time you poll.

## Display / GPU

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 72 | `screen_size` | buf_ptr | 0 | Get screen dimensions. Output: 2 u32s [width, height] |
| 110 | `set_resolution` | width, height | 0 or error | Change display resolution |
| 111 | `list_resolutions` | buf_ptr, buf_len | mode_count | List supported modes. Each: 8 bytes [width:u32, height:u32] |
| 112 | `gpu_info` | buf_ptr, buf_len | name_length | Get GPU driver name string |
| 135 | `gpu_has_accel` | — | 1 or 0 | Query if GPU acceleration is available |
| 137 | `boot_ready` | — | 0 | Signal desktop is fully loaded (boot timing marker) |
| 138 | `gpu_has_hw_cursor` | — | 1 or 0 | Query if GPU hardware cursor is available |
| 161 | `capture_screen` | buf_ptr, buf_size, info_ptr | 0, 1 (no GPU), 2 (too small) or 3 (not allowed) | Capture framebuffer to user buffer. Only Screenshot and the servers for VNC and RDP get a picture. Others only get the size in `info` and use `screen_record`, which asks the user. |
| 258 | `gpu_register_backbuffer` | buf_ptr, buf_size | 0 or error | Register GPU backbuffer for DMA write (compositor-only) |
| 700 | `display_list` | buf_ptr, entry_count | output_count | Read connector state. Each `DisplayInfo` includes current and preferred dimensions, a stable monitor or connector key and a primary flag. |
| 701 | `display_set_layout` | entries_ptr, entry_count | 0 or layout error | Apply up to 32 layout entries. Requires the compositor or registered display owner. Error 5 indicates an unsupported or failed mode. |
| 702 | `display_map_fb` | output_id, info_ptr | 0 or error | Map a scanout for the compositor. The result holds the user address, width, height and byte pitch. |
| 703 | `display_flush` | output_id, xy, wh | 0 or error | Flush a physical rectangle. The high 16 bits hold X and width. |
| 704 | `display_poll_event` | format | event | Drain a compositor event. The low byte is 0 for idle, 1 for hotplug, 2 for a preferred-mode change or 3 for a committed layout. Layout bits 8–23 carry the primary scale in percent. Pass `0x31495044` (DPI1) to receive bit 24 when the existing primary mapping is reusable. |
| 705 | `register_display_owner` | — | 0 or error | Register the layout daemon. Only root, one at a time. |
| 706 | `display_get_rotation` | output_id | quarter turns | Read the currently committed output rotation. |
| 707 | `display_modes` | output_id, buf_ptr, capacity | pairs written | Read 1–64 physical mode pairs of two little-endian u32 values, width then height. Capacity counts pairs. An absent connector returns 0. |

On x86-64 each entry returned by `display_list` occupies 72 bytes. Clients use
`edid_hash` at offset 40 as the live settings key. Two existing 32-bit words at
offsets 60 and 64 carry the original EDID hash, low word first. This lets
`displayd` recognize identical panels while their live keys stay distinct.
Zero means the information is unavailable, including on older kernels and
outputs with a synthetic connector key. Disconnected outputs report both
keys as zero.

## Audio

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 120 | `audio_write` | buf_ptr, buf_len | bytes_written | Write PCM data to audio output (48kHz 16-bit stereo) |
| 121 | `audio_ctl` | cmd, arg, value | result | 0 stop caller, 1 set master, 2 get master, 3 global playback, 4 available, 5 caller frames pending, 6 PID by slot, 7 gain by PID, 8 set gain by PID, 9 read input gain, 10 set input gain (arg 0–100). Both input commands return (source << 8) OR actual level, where 1 = microphone, 2 = line in and 0 level = mute. Unsupported returns u32::MAX. Commands 11–17 and 29–31 handle recording (see [capture protocol](../tests/audio/README.md#aufnahmefreigabe)). |

Both calls require `CAP_AUDIO`. The output is interleaved S16_LE at 48 kHz. A write accepts up to 16 KiB, always in complete stereo frames. Retry only the remaining suffix. Command 6 takes a slot from 0 through 15 in `arg`. Commands 7 and 8 take a PID in `arg`, and 8 takes a gain from 0 through 100 in `value`. These three commands only expose streams owned by the current UID and return `u32::MAX` for invalid or inaccessible targets. The kernel selects the stream for write, stop and drain using the calling process leader.

## Screen recording

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 733 | `screen_record` | operation, buf_ptr, buf_size, info_ptr | status | Requires `display` and the foreground desktop session. Operation 0 asks the user, 1 reads a picture, 2 ends the recording |

Reading returns 0 until the user has answered, 1 with a picture, 2 if the
buffer is too small and `u32::MAX` once the recording was refused or ended.
Buffer and info are those of `capture_screen`. The grant belongs to the thread
that asked. The desktop shows an indicator while it records. A recording that
is not read for 5 seconds ends.

Questions about the screen, a microphone or a camera name the file that the
kernel has loaded for the program, never a name of a thread or a title. If
administrators have not installed the program, the question also shows its
folder. Only the hosts of programs of other systems (`lxegui`, `mxe`, `axe`)
can ask for one of those programs. For everybody else the arguments that say
for whom have no effect.

## Camera

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 719 | `camera` | operation, output, capacity | bytes or status | Requires `camera` and the foreground desktop session. Operation 4 describes the camera without opening it. [Native camera API](../tests/media/README.md#native-camera-api) |

Operation 0 requests one-time access. Operation 1 reads a 16-byte mode.
Byte 0 selects MJPEG (1) or YUY2 (2). Bytes 1–3 are reserved. Width and
height are u16 at offsets 4 and 6. The frame interval in 100 ns units and
maximum frame bytes are u32 at offsets 8 and 12. All fields are little
endian. Operation 2 consumes one USB payload and returns a complete frame
only when ready. Operation 3 cancels a pending request or stops the
caller's stream. Success for 0 and 3 returns zero. Operations 1 and 2
return zero while pending. All errors return `u32::MAX`.

## Printing

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 718 | `print_rpc` | operation, ticket, buffer, length | ticket, length or status | Local print service. Requires the print capability. |

Operation 1 submits up to 32773 bytes and returns a ticket. The originating
thread can poll with 4 or abandon the reply with 5. Poll returns zero while
pending. Only the protected root spooler uses 3 to dequeue a request prefixed
by a little-endian ticket and UID, and 6 to reply. Failure returns
`u32::MAX`. Applications should use the [printing API](printing.md).

## System Information

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 30 | `time` | buf_ptr (8 bytes) | 0 or 0xFFFFFFFF | Write UTC as `[year_lo, year_hi, month, day, hour, min, sec, ahead]`. The signed byte `ahead` gives the hardware clock offset from UTC in 15-minute units. A null pointer succeeds without writing. |
| 31 | `uptime` | — | ticks (u32) | Read the timer tick count. Divide by `tick_hz` to convert ticks to seconds. |
| 32 | `sysinfo` | cmd, buf_ptr, buf_size | varies | 0 writes total/free frames, heap used/total, swap total/free pages and swap areas as u32 words. 1 returns the total thread count and writes as many 80-byte entries as fit. 2 returns the CPU count directly and ignores the buffer. 3 reports CPU load. 4 writes a hardware record. Commands 7 and 8 report NUMA and unmatched PCI types. Command 9 accepts a TID in the first four bytes of a 72-byte buffer and writes its immutable 64-byte application ID, UID at offset 64 and capability mask at offset 68; unknown TIDs return `u32::MAX`. Command 10 returns 1 for a caller whose direct, live parent is the protected system AI executable with the same UID and 0 otherwise. On x86-64, 11 returns USB media modes, 12 returns [ACPI power sources](../tests/power/README.md), and 13 returns up to 256 default USB interfaces depending on buffer size. Command 21 requires setup mode and system access on x86-64. Bits 0–6 report PS/2 polling, keyboard data, invalid status, discarded AUX, IRQ1 activity, keyboard enabled and AUX enabled. Bit 7 reports a keyboard make byte since the first query. Bits 19–21 report that an I²C touchpad was found, is ready and has moved the pointer, bits 22 and 23 a USB keyboard and a USB pointer, and bit 24 a key or movement from any device since the first query. Command 22 writes the commit the kernel was built from in hexadecimal, followed by `+` and a checksum when its sources were changed, and returns the length, or 0 when it is unknown. Command 26 does the same with the version of the kernel. Kernels up to 0.6.8798 do not know it. Command 27 writes [what keeps the processors from resting](#what-keeps-the-processors-from-resting). Command 20 returns the USB inventory revision without writing a buffer. Compare revisions for equality only. Command 24 counts as activity once: bit 0 of the second argument keeps the display on and bit 1 the computer awake, until the next idle time ends. Commands 11, 13 and 20 require device access. Command 13 returns the record count. Each 32-byte record contains little-endian vendor and product IDs at offsets 0 and 2, address, port, interface number, class, subclass, protocol and controller at 4–10, driver binding at 11 (1 for bound), then the NUL-padded class name at 12. |
| 33 | `dmesg` | buf_ptr, buf_size | bytes_written | Read kernel log ring buffer |
| 34 | `tick_hz` | — | Hz | Return the number of timer ticks per second, currently 1000 on x86-64 and AArch64. |
| 35 | `uptime_ms` | — | ms (u32) | Read elapsed time in whole milliseconds. The counter wraps after about 49.7 days. |
| 36 | `sleep_us` | microseconds | 0 | Block for the whole milliseconds. For any remaining microseconds, busy-wait on x86-64 with a calibrated TSC or yield otherwise. Zero returns immediately. |
| 526 | `word` | address, op, value, ms | see text | Sleep on a 32-bit word in memory. Op 0 waits while the word contains `value`, for at most `ms` milliseconds, or without a limit for `0xFFFFFFFF`. It returns 0 if the word changed or another thread woke it, 1 when the time is over and 2 after a signal. Callers read the word again in every case. Op 1 wakes up to `value` waiting threads, `ms` is 0, and returns how many. A word in shared memory is the same for every program that maps it, Linux programs with `futex` included. An invalid address or argument returns `u64::MAX`. 64-bit programs only |
| 37 | `set_time` | buf_ptr (8 bytes) | 0 or 0xFFFFFFFF | Use the eight-byte UTC record from `time`, with year 2000–2099 and `ahead` from −48 to 56. This call leaves uptime unchanged. |

On x86-64, `set_time` adds the signed offset to UTC to obtain the target
hardware clock reading. It rewrites the clock only when the difference
exceeds one second. On AArch64, `time` currently returns 1970-01-01
00:00:00 UTC with zero offset. A successful `set_time` on that platform
validates the input but leaves the clock unchanged.

### What keeps the processors from resting

`sysinfo(27, buf, size)` on x86-64 returns the length of a record and writes
it if it fits. It requires the device capability and returns `u32::MAX`
without it, as the times of keys and threads would tell when somebody types.
`anyos_std::wakeups` reads it, and `sysinfo --power` compares
two records for the numbers per second. Reading it does not access the
hardware. All words are little-endian and have 64 bits. The counters start
with the computer, and those of the firmware have 32 bits and start again at
zero.

| Part | Words |
|------|-------|
| Head | Version 1, milliseconds since the start, number of firmware sources, of interrupt owners, of threads and of CPUs, words per CPU without the first, MWAIT number of the deeper idle state or 0 |
| Firmware | Event interrupts, those that nobody claimed, rounds of the thread that serves them, questions to the embedded controller, answers without a number, missing answers, thread ID, then the last eight answers, newest first (milliseconds in the upper 56 bits, number in the lower 8) |
| Firmware sources | Number in the lower 16 bits (256 power button, 257 sleep button) and kind above (1 method for a level, 2 method for an edge, 3 embedded controller, 4 other, 5 button), then the count |
| Interrupt owners | Interrupt number, then PCI address in the upper half (bus in bits 40–47, device in 35–39, function in 32–34), vendor in bits 16–31 and device number in 0–15 |
| Threads | Thread ID in the lower half and its last CPU in the upper half, then how often it ended the rest of a CPU |
| Each CPU | 1 while it rests with a slow timer, microseconds in HLT and MWAIT C1 to C7, then how often each interrupt ended a rest, and last the ends without a known interrupt |

Interrupt 16 is the timer of the CPU, 20 to 22 are calls between CPUs (memory,
halt, run the scheduler).

### CPU power information

`sysinfo(25, buf, 40)` returns 40 bytes on success. The `sysinfo --power`
command requires that exact return value and exits with status 1 if the
record is unavailable. Commands 5 and 6 retain their existing formats.
The record contains ten little-endian 32-bit words, unsigned except for
the temperature.

| Word | Meaning | Values |
|------|---------|--------|
| 0 | User profile | 0 saver, 1 balanced, 2 performance |
| 1 | Active driver | 0 passive, 1 Intel HWP, 2 Intel legacy, 3 AMD P-state, 4 hypervisor, 5 AMD CPPC |
| 2 | Requested profile | Same codes as word 0, or `u32::MAX` without clock control. Driver 2: 0 lowest clock, 1 highest without turbo, 2 highest. Driver 3: 0 low, 1 normal, 2 high, what the policy wants |
| 3 | Power source | 0 unknown, 1 mains, 2 battery |
| 4 | Busiest CPU load | 0–100 percent, or `u32::MAX` when unavailable |
| 5 | CPU temperature | Signed tenths of a degree Celsius, or `i32::MIN` when unavailable |
| 6 | Software thermal limit | 1 while heat takes back speed that would be requested otherwise, else 0 |
| 7 | Load band | 0 normal, 1 idle, 2 sustained |
| 8 | CPU 0 frequency | MHz over the last APERF/MPERF interval, or 0 when unavailable |
| 9 | Capabilities | Bit 0 HWP, bit 1 CPPC, bit 2 APERF/MPERF, bit 3 hypervisor |

Word 2 describes the policy requested from the processor. With driver 3 the
processor may have fewer steps: of two states, normal is the fastest one, and
before family 17h all three are. Words 2 and 6 can then differ although the
requested state stays the same. Only word 8
reports a frequency measurement. The capability bits alone cannot establish
whether a valid interval was sampled.

## Swap Control

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 633 | `swapon` | path_ptr, flags | 0 or error | Enable an existing swap file or request native boot-time preparation |
| 634 | `swapoff` | path_ptr | 0 or error | Disable a swap file when no swap slots are in use |

`swapon(path, 0)` attaches an existing regular file. During boot, `/System/init`
reads `system/kernel/swap/*` from `confd` and requests preparation with native
flags `0x80000000 | size_mb` (root, 8 through 2047 MiB). The root exFAT driver
reserves private extents and supplies zeros to ordinary file readers.
See [Kernel Configuration](kernel-config.md).

## Device Management

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 16 | `devlist` | buf_ptr, buf_size | device_count | List devices. Each entry: 64 bytes [path, driver_name, type] |
| 17 | `devopen` | path_ptr, flags | 0 or error | Check if device exists |
| 18 | `devclose` | handle | 0 | Close device handle (no-op) |
| 19 | `devread` | handle, buf_ptr, len | error | Read from device (stub) |
| 20 | `devwrite` | handle, buf_ptr, len | error | Write to device (stub) |
| 21 | `devioctl` | dtype, cmd, arg | result or error | Send ioctl command to driver by type |
| 22 | `irqwait` | irq | 0 | Wait for IRQ (stub) |

### PCI driver activation on x86-64

`devioctl(9, 0x0710, arg)` requires UID 0 and `CAP_DEVICE`. The argument
points to a 24-byte little-endian record. Vendor and device are two u16
values followed by a u32 catalog size and two u64 user pointers to the
signed catalog and detached 384-byte signature. Local activation sets
size and both pointers to zero and requires the system's paired hashes
in `/System/Drivers/approved.sha256`. The caller cannot supply a path.
The kernel caps the catalog at 1 MiB and the package at 4 MiB.

The result is 0 for immediate activation of all matching devices, 1 for
partial activation, -16 for a busy device or failed probe, -19 for missing
hardware, -13 for rejected authorization, -95 for a boot-only driver,
-14 for invalid input pointers or -22 for an invalid package. There is no
live unload operation. Use `anyos_std::sys::activate_pci_driver` after
the managed package has been committed.

### Windows driver packages on x86-64

These `devioctl(9, …)` commands require `CAP_DEVICE`.

| Command | Argument | Result |
| --- | --- | --- |
| `0x0711` | Pointer to bus, device and function, one byte each | Starts the installed package. UID 0 only. 0 started, -95 at the next start, -19 no package or device |
| `0x0712` | Pointer to 16 bytes: bus, device, function, 0, u32 size, u64 buffer | Length of the text: device name, line break, state. 0 without a package |
| `0x0713` | 0 | Number that changes with every state change |

### Driver development on x86-64

These `devioctl(9, …)` commands load and unload modules from
`/System/Drivers/modules/NAME.mod` while the system runs. They need UID 0 and
`CAP_DEVICE`, and return -38 unless the system runs in a virtual machine whose
host passes the fw_cfg file `opt/org.anyos/driver-development` with `1`
(QEMU: `-fw_cfg name=opt/org.anyos/driver-development,string=1`). The argument
points to 24 bytes: u32 length of the name, u32 size of the text buffer, u64
name, u64 text buffer.

The host can also pass a module in `opt/org.anyos/driver` and its name in
`opt/org.anyos/driver-name`. It starts with the system. With an I/O port in
`opt/org.anyos/driver-port` (two bytes, little endian) the kernel writes lines
to this port: `load NAME ADDRESS,…` with the sections in the order of the file
before the module runs, `unload NAME`, `fault` with the registers, and `panic`.
A 1 read from the port unloads the module and switches the machine off. This
also happens when the module does not start. `avm driver` uses all of this.

| Command | Result |
| --- | --- |
| `0x0714` | Loads. 0 started, -2 no file, -17 loaded already, -22 rejected, also when it was built for another kernel |
| `0x0715` | Unloads. 0 begun, -16 programs use its files or it is defective, -95 the module has no `anyos_module_exit` |
| `0x0716` | Length of the text: state, line break, details. 0 for an unknown name |

`/System/bin/driverctl load FILE.mod`, `unload NAME` and `status NAME` use them.
A module that leaves threads, interrupts, devices, DMA or callbacks behind
stays in memory as `defective`. Memory and semaphores that were not released
are named after unloading, if no other module was loaded meanwhile.

**Own drivers** start with the system. These requests work on every computer.
The 40-byte buffer holds the lengths of name, file and reply room (u32 each),
4 unused bytes, and the addresses of name, file and reply (u64 each).

| Command | Result |
| --- | --- |
| `0x0717` | Installs a driver for the next start. 0, or an error with a sentence in the reply |
| `0x0718` | Removes a driver. A running one stays until the next start |
| `0x0719` | Length of the list: name, state, reason and `awake` if it prevents sleep, separated by tabs. For everybody |
| `0x071A` | Length of the last lines that a driver printed: milliseconds and text, separated by a tab. For everybody |

Only `/System/bin/driverctl` may use the first two. Unless it runs as root, each
change needs an approval of `Action::InstallDriver` or `Action::RemoveDriver`
for the name of this driver, which an administrator confirms with a password.
An approval is good for one change. See [own drivers](externe-treiber.md).

### One Wi-Fi test boot on x86-64

`devioctl(9, 0x071B, arg)` requires `CAP_DEVICE`. The four bytes at `arg`
are PCI bus, slot, function and operation. Use 0 to query, 1 to request
a test on the next boot or 2 to cancel it. Only driverctl may change
the selection, using the same approval as above for `WiFi-Test-bb-ss-f`
(hexadecimal, lower case). Results are 0 for unsupported, 1 for available,
2 for pending, 3 for selected on this boot, or a negative error.
Selection says nothing about a successful connection.

Operations 3 and 4 switch the driver on and off for every start, with the
approval `WiFi-Always-bb-ss-f`. Operation 3 returns −16 unless the built-in
driver runs on this boot and is connected. Operation 5 returns 0 if this was
never switched on, 1 if it is on, 2 if this start has not proved itself yet
and 3 if it went off because the driver did not work.

### One local i915 test boot on x86-64

`devioctl(9, 0x071C, arg)` requires `CAP_DEVICE` and a 12-byte buffer.
Bytes 0–2 are the PCI bus, slot and function. Byte 3 is the operation.
Bytes 4–11 hold an unsigned little-endian request number.

* Query with all bytes zero. Result 0 means unavailable. Results 1, 2 and
  3 also return the PCI address and the result in byte 3. They mean available,
  pending and selected for this boot respectively. Only pending has a nonzero
  request number. Selection precedes linking and does not prove display output.
* Operation 1 requests one test with number zero. Operation 2 cancels only
  the stored address and number, even after the card disappears. Both return
  0 on success. Only driverctl may change the choice, with install or removal
  approval respectively for `i915-Test-bb-ss-f-nnnnnnnnnnnnnnnn` in lower-case hex.
* Negative results include −16 for a conflicting or stale request and −5 for
  uncertain storage. Recheck the selection after an error.

The only candidate is a single Intel display function 8086:9B41, function 0.
The next persistent boot must durably clear the request before the trial.
A changed board, revision, address, module or conflicting boot option skips it.
Setup and temporary overlays leave the stored request alone.

### Bluetooth on x86-64

`devioctl(9, cmd, arg)` requires `CAP_DEVICE`. The read-only status command
does not start discovery. `devlist --bluetooth` and the Bluetooth tray use
this interface. Unsupported commands or scalar arguments return `-EINVAL`.

| Command | Argument | Result |
| --- | --- | --- |
| `0x0700` | 0 | 0 detached, 1 resetting, 2 reading address, 3 ready, 4 starting inquiry, 5 inquiring, 6 cancelling, 7 controller failure, 8 inquiry failure |
| `0x0701` | 0 | Request classic inquiry. Returns 0 when accepted or `-EBUSY` |
| `0x0702` | 0 | Cancel active inquiry. Returns 0 when accepted or `-EBUSY` |
| `0x0703` | 64-bit pointer to 1,040 writable bytes | Fetch up to four entries. Returns the current total (0–256) or `-EFAULT` |
| `0x0704` | 12 bytes | Initiate pairing with a discovered peer |
| `0x0705` | 12 writable bytes | Read the caller's current pairing snapshot |
| `0x0706…0x0708` | Exact 12-byte snapshot | Accept, reject or disconnect |
| `0x0709…0x070A` | Opaque 30-byte bond | Save to keyring or restore, restricted to btmon |
| `0x070B…0x070C` | 640-byte inventory | Publish from btmon or read from Settings |
| `0x070D…0x070E` | 7-byte management request | Send from Settings or consume in btmon |

For `0x0703`, put the zero-based start index in the first little-endian
u32 before calling. The kernel overwrites the buffer with four zero-padded
260-byte rows. Each row has six address bytes in HCI order, one signed RSSI
byte (0 when unavailable), one byte of name length, the little-endian u32
class of device and 248 bytes for the name. Discovery results describe
nearby devices only. The pairing snapshot includes a phase byte, six HCI
address bytes, one profile byte and a little-endian u32 comparison value.
Only the initiating thread may read it and respond. An audio offer requires
a separate acceptance before routing playback.

For bond management, use `BluetoothPairing` and `BluetoothSaved` in the
standard library. The kernel checks the application identity and `CAP_SYSTEM`
in addition to device permissions. Settings can request connection,
disconnection, automatic connection, favorites and removal for the same
UID. Its inventory contains only public device metadata and connection
preferences. The desktop agent retains ownership of the encrypted records.

## DLL System

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 80 | `dll_load` | path_ptr, path_len | base_vaddr or 0 | Load/map DLL into current process, returns base address. A library has one place for all processes, so only files that administrators can change are accepted, such as those in `/Libraries` |
| 190 | `set_dll_u32` | dll_base_lo, offset, value | 0 or error | Change one of the display settings in the header of `uisys.dlib` (theme, font smoothing, scale, insets, glass) |

## Compositor-Privileged

These syscalls require prior `register_compositor()` call (only root, first caller wins until its process has ended).

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 144 | `map_framebuffer` | out_info_ptr (16 bytes) | 0 or error | Map GPU framebuffer to 0x20000000. Output: [vaddr, width, height, pitch] |
| 145 | `gpu_command` | cmd_buf_ptr, cmd_count | cmds_executed | Submit GPU commands: UPDATE, FILL_RECT, COPY_RECT, CURSOR, DEFINE_CURSOR, FLIP |
| 146 | `input_poll` | buf_ptr, max_events | event_count | Poll raw keyboard/mouse events. Each: 20 bytes [type, args[4]] |
| 147 | `register_compositor` | — | 0 or error | Register as compositor (only root, first caller wins until its process has ended, sets priority 127) |
| 148 | `cursor_takeover` | — | (x<<16)\|(y&0xFFFF) | Take cursor control from boot splash; returns splash cursor position |
| 256 | `gpu_vram_size` | — | bytes | Get total GPU VRAM size in bytes (compositor only) |
| 257 | `vram_map` | target_tid, vram_offset, num_bytes | 0x18000000 or 0 | Map VRAM into target process at 0x18000000 with Write-Through caching (compositor only) |
| 259 | `grant_framebuffer` | target_tid, out_info_ptr | 0 or error | Map GPU framebuffer into target app's address space at 0x19000000 for fullscreen direct access. Writes [fb_va, width, height, pitch] to out_info_ptr (compositor only) |
| 261 | `revoke_framebuffer` | target_tid | 0 or error | Unmap the framebuffer from a target app's address space (compositor only). Removes mapping created by `grant_framebuffer` |

## Session Host

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 255 | `register_sessionhost` | — | 0 or error | Register as session host (first caller wins). Session host manages app launching and permission dialogs |

## Environment Variables

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 182 | `setenv` | key_ptr, val_ptr (0 to unset) | 0 | Set or remove environment variable |
| 183 | `getenv` | key_ptr, val_buf_ptr, val_buf_size | length or error | Get environment variable value |
| 184 | `listenv` | buf_ptr, buf_size | bytes_needed | List all env vars as "KEY=VALUE\0" entries |

## Keyboard Layout

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 200 | `kbd_get_layout` | — | layout_id | Get active keyboard layout ID |
| 201 | `kbd_set_layout` | layout_id | 0 or error | Set keyboard layout |
| 202 | `kbd_list_layouts` | buf_ptr, max_entries | entry_count | List available layouts. Each: LayoutInfo struct |

## Random Number Generation

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 210 | `random` | buf_ptr, len (max 256) | bytes_written | Fill buffer with random bytes (RDRAND or TSC-based fallback) |

## Capabilities

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 220 | `get_capabilities` | — | bitmask | Get calling thread's capability flags |

## User Identity & Management

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 221 | `getuid` | — | uid | Get calling process user ID |
| 222 | `getgid` | — | gid | Get calling process group ID |
| 223 | `authenticate` | username_ptr, password_ptr | 0 or error | Verify credentials, set uid/gid on process |
| 226 | `adduser` | data_ptr | uid or error | Add user. data_ptr: 4 u64 pointers [username, password, fullname, homedir]. Root only |
| 227 | `deluser` | uid | 0 or error | Delete user by UID. Root only |
| 228 | `listusers` | buf_ptr, buf_len | bytes_written | List all users ("uid:username\n" format) |
| 229 | `addgroup` | data_ptr (name_ptr, gid) | 0 or error | Add group. Root only |
| 230 | `delgroup` | gid | 0 or error | Delete group by GID. Root only |
| 231 | `listgroups` | buf_ptr, buf_len | bytes_written | List all groups |
| 232 | `getusername` | uid, buf_ptr, buf_len | bytes_written | Get username for UID |
| 235 | `gethomedir` | uid, buf_ptr, buf_len | bytes or -1 | Read the entire configured absolute home path, without a terminator |
| 236 | `lseek64` | fd, offset (i64), whence, position_out | 0 or error | Seek with a full-width offset and store the resulting u64 position |
| 237 | `shm_size` | shm_id | bytes or 0 | Query the capacity of a shared memory region |
| 238 | `shm_map_transfer` | shm_id, creator_tid, bytes | address or 0 | Map a temporary IPC region if the creator and page-rounded capacity match and the caller has no existing mapping. Unmap once after a successful call. |
| 233 | `set_identity` | uid | 0 or error | Set uid/gid on calling process. Root only |
| 234 | `chpasswd` | data_ptr | 0 or error | Change password. `u32::MAX - 1`: allowed, but not saved. data_ptr: 3 u64 pointers [username, old_pass, new_pass] |
| 722 | `directory_profile` | uid, output, capacity | bytes or error | Root only. Read the verified active login profile. A null output and zero capacity query active directory status. |
| 724 | `configure_directory` | uid, domain, domain_len, data, size | UID, zero, bytes or error | Root and system capability required. Enroll with UID zero or update the same identity with an existing UID. Pass a UTF-8 [directory profile](directory-login.md) up to 4096 bytes. Zero all arguments after a nonzero UID to disable without releasing its home or UID. With null domain and a writable buffer, domain_len zero reads a disabled profile and one reads the NetBIOS domain. With UID zero, null domain and domain_len two, data contains NUL-separated DNS domain, NetBIOS domain, controller, pin and rights suffix without a trailing NUL. The return value is the number of updated profiles or an error. |
| 749 | `first_account` | data, size | State, UID or error | Size zero returns bit 2 if the caller is an administrator and, for root only, bit 0 if the guided start has to make an account (new installation, no account from 1000) and bit 1 if somebody else than root can manage the computer. With data, only Settings as root may call: `name NUL password NUL full name` makes the first administrator, once. |

## App Permissions

Runtime per-user, per-app permission management. Apps declare capabilities in their `Info.conf`; sensitive capabilities require user consent via a permission dialog on first launch. Permissions are stored in `/System/users/perm/{uid}/{app_id}`. For a bundle outside `/Applications` and `/System`, pass its path instead of its ID.

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 250 | `perm_check` | app_id_ptr, uid (0=caller) | granted_bitmask or 0xFFFFFFFF | Check stored permissions for an app. Returns granted capability bitmask, or `u32::MAX` if no permission file exists |
| 251 | `perm_store` | app_id_ptr, granted (upper 32 bits: what the user was asked about), uid (0=caller) | 0 or error | Store granted permissions for an app. Requires `CAP_MANAGE_PERMS` |
| 252 | `perm_list` | buf_ptr, buf_size | entry_count | List all apps with stored permissions for caller's uid. Format: `"app_id\x1Fgranted_hex\n"` per entry. Requires `CAP_MANAGE_PERMS` |
| 253 | `perm_delete` | app_id_ptr | 0 or error | Delete stored permissions for an app. Requires `CAP_MANAGE_PERMS` |
| 254 | `perm_pending_info` | buf_ptr, buf_size | bytes_written | Read pending permission info from current thread. Format: `"app_id\x1Fapp_name\x1Fcaps_hex\x1Fbundle_path"`. After an earlier decision `caps_hex` is `declared,granted,asked`. Set by kernel when `spawn()` returns `PERM_NEEDED` |

### Capability Bits

| Bit | Name | Sensitive | Description |
|-----|------|-----------|-------------|
| 0 | `FILESYSTEM` | Yes | Read and write files |
| 1 | `NETWORK` | Yes | Send and receive network data |
| 2 | `AUDIO` | Yes | Play sounds and music |
| 3 | `DISPLAY` | Yes | Control display settings |
| 4 | `DEVICE` | Yes | Access hardware devices |
| 5 | `PROCESS` | Yes | Start and stop processes |
| 6 | `PIPE` | No | Named pipes (auto-granted) |
| 7 | `SHM` | No | Shared memory (auto-granted) |
| 8 | `EVENT` | No | Event bus (auto-granted) |
| 9 | `COMPOSITOR` | Yes | Direct compositor access |
| 10 | `SYSTEM` | Yes | Manage system settings |
| 11 | `DLL` | No | Load shared libraries (auto-granted) |
| 12 | `THREAD` | No | Create threads (auto-granted) |
| 13 | `MANAGE_PERMS` | — | Manage permission files (kernel allowlist only) |
| 14 | `DEBUG` | — | Debug other programs |
| 15 | `HYPERVISOR` | Yes | Create and run virtual machines |
| 16 | `PRINT` | Yes | Print |
| 17 | `CAMERA` | — | Ask for the camera. The desktop asks the user each time |

### Permission Flow

1. `SYS_SPAWN` for a `.app` bundle → kernel reads `Info.conf` → checks `/System/users/perm/{uid}/{app_id}`
2. If the app requests sensitive capabilities the user was not asked about yet → returns `PERM_NEEDED` (`0xFFFFFFFD`). After an earlier decision only sessionhost gets this answer. For other callers the app starts without the new rights
3. sessionhost (Dock, Finder, `open`) reads pending info via `perm_pending_info`, launches `/System/permdialog`. Direct callers of `spawn()` have to handle the value themselves
4. PermissionDialog shows user-friendly consent dialog → user grants/denies → calls `perm_store`
5. sessionhost retries `spawn()` — kernel finds permission file, intersects declared caps with granted caps

---

## POSIX File Descriptor Operations

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 157 | `pipe_bytes_available` | fd | bytes, 0, `u32::MAX-1`, or `u32::MAX` | Non-blocking pipe poll by FD number. Returns: `>0`=bytes ready, `0`=pipe open but empty, `u32::MAX-1`=EOF (write end closed + empty), `u32::MAX`=FD is not a pipe read-end (regular file/Tty, libc `poll()` treats these as always readable) |
| 240 | `pipe2` | pipefd_ptr (int[2]), flags | 0 or error | Create anonymous pipe. Writes [read_fd, write_fd] to pipefd_ptr. Flags: 0x10=O_CLOEXEC |
| 241 | `dup` | old_fd | new_fd or error | Duplicate file descriptor, returns lowest available FD |
| 242 | `dup2` | old_fd, new_fd | new_fd or error | Duplicate old_fd to new_fd; closes new_fd first if open |
| 243 | `fcntl` | fd, cmd, arg | result or error | File control. cmd: 0=F_DUPFD, 1=F_GETFD, 2=F_SETFD, 3=F_GETFL, 4=F_SETFL, 1030=F_DUPFD_CLOEXEC |

> **FD limits**: Each process has up to **256** open file descriptors (FDs 0–255). Socket FDs start at 256 (`SOCKET_FD_BASE`) to avoid namespace collision with file FDs. The global open-file table supports **1024** concurrent open slots across all processes.

## POSIX Signals

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 244 | `sigaction` | sig, handler_addr | old_handler | Set or query signal handler. handler: 0=SIG_DFL, 1=SIG_IGN, or user function address. SIGKILL/SIGSTOP cannot be caught |
| 245 | `sigprocmask` | how, set | old_mask | Modify signal mask. how: 0=SIG_BLOCK, 1=SIG_UNBLOCK, 2=SIG_SETMASK. SIGKILL/SIGSTOP cannot be blocked |
| 246 | `sigreturn` | — | — | Return from signal handler (called by trampoline, not user code). Restores saved register context |

### Signal Numbers

| Signal | # | Default Action | Description |
|--------|---|---------------|-------------|
| SIGHUP | 1 | Terminate | Hangup |
| SIGINT | 2 | Terminate | Interrupt (Ctrl+C) |
| SIGQUIT | 3 | Terminate | Quit |
| SIGKILL | 9 | Terminate | Force kill (cannot be caught/blocked) |
| SIGPIPE | 13 | Terminate | Broken pipe |
| SIGALRM | 14 | Terminate | Alarm clock |
| SIGTERM | 15 | Terminate | Termination request |
| SIGCHLD | 17 | Ignore | Child status changed |
| SIGCONT | 18 | Continue | Resume stopped process (clears pending SIGTSTP/SIGSTOP) |
| SIGSTOP | 19 | Stop | Force stop (cannot be caught/blocked) |
| SIGTSTP | 20 | Stop | Terminal stop (Ctrl+Z) |
| SIGTTIN | 21 | Stop | Background read from terminal |
| SIGTTOU | 22 | Stop | Background write to terminal |

### Job Control Flow

```
Terminal Ctrl+Z → send_signal(tid, SIGTSTP=20)
  → Kernel sets ThreadState::Stopped, thread removed from scheduler
  → try_waitpid() returns STOPPED (0xFFFFFFFD)
  → Terminal moves process to stopped job list

Terminal "fg" → send_signal(tid, SIGCONT=18)
  → Kernel sets ThreadState::Ready, re-enqueues in run queue
  → Terminal re-attaches process as foreground

Terminal "bg" → send_signal(tid, SIGCONT=18)
  → Process resumes in background
```

### Thread States

| State | Value | Description |
|-------|-------|-------------|
| Ready | 0 | Eligible for scheduling |
| Running | 1 | Currently on CPU |
| Blocked | 2 | Waiting for event (waitpid, sleep) |
| Terminated | 3 | Exited, awaiting reaping |
| Stopped | 4 | Stopped by signal, not schedulable until SIGCONT |

## Crash Diagnostics

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 260 | `get_crash_info` | tid, buf_ptr, buf_size | bytes_written or 0 | Get crash report for a terminated thread. Copies raw CrashReport struct to user buffer |

## Disk / Partition Management

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 270 | `disk_list` | buf_ptr, buf_size | device_count | List disk devices |
| 271 | `disk_partitions` | disk_id, buf_ptr, buf_size | partition_count | List partitions on a disk |
| 272 | `disk_read` | device_id, lba, count, buf_ptr, buf_size | bytes_read or error | Read sectors by LBA. Root; other accounts read the first sector and a disc image |
| 273 | `disk_write` | device_id, lba, count, buf_ptr, buf_size | bytes_written or error | Write sectors by LBA. Root |
| 274 | `partition_create` | disk_id, entry_ptr, entry_size | 0 or error | Create a new partition entry. Root |
| 275 | `partition_delete` | disk_id, index | 0 or error | Delete a partition. Root |
| 276 | `partition_rescan` | disk_id | 0 or error | Rescan disk partitions. Root |
| 277 | `disk_eject` | disk_id | 0 or error | Safely eject a removable disk: flush all dirty data, unmount all partitions, remove block device. 255 takes out the disc of the optical drive and opens the tray |

## Filesystem Sync

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 284 | `sync` | — | 0 | Flush all deferred filesystem metadata and dirty buffers to disk |
| 285 | `fsync` | fd | 0 or error | Flush deferred metadata for a specific open file descriptor to disk |

## Hostname

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 280 | `get_hostname` | buf_ptr, buf_size | bytes_written or error | Get system hostname. Copies null-terminated hostname string to buffer |
| 281 | `set_hostname` | name_ptr, name_len | 0 or error | Set system hostname. Max 63 bytes |

## Power Management

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 282 | `shutdown` | cmd | — | Power management. cmd: 0=shutdown, 1=reboot. Add 2 if the caller has drawn the last picture itself |
| 283 | `set_serial_verbose` | enable | 0 | Enable (1) or disable (0) verbose serial output, or ask (2) whether it is enabled. Mode 0 also clears WXE tracing, so enabling verbosity with 1 does not restore it. Mode 3 enables verbosity and sampled individual WXE service records. Mode 4 ends those records without changing verbosity. The x86 boot option `wxe_trace` also enables mode 3. Routine `wxe svc` lines default to off. Verbose summaries and error diagnostics keep their previous behavior. |

## Debug / Trace

A debugger controls a whole process, with all of its threads. Threads stop only
where they would return to user mode, so a stopped thread holds no kernel lock.
`tid` may be any thread of the process. All calls need `CAP_DEBUG`, and a
process can have one debugger. When the debugger ends, the process runs on.
`dbgserver` offers this interface to GDB, and `profiler` writes recordings to a
file; without arguments both explain their use.

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 300 | `debug_attach` | tid | first thread or error | Take control and ask the process to stop. The stop is reported as event 5 |
| 301 | `debug_detach` | tid | 0 or error | Remove all breakpoints and let the process run |
| 302 | `debug_suspend` | tid | 0 or error | Ask the process to stop, also while one thread is stepped |
| 303 | `debug_resume` | tid, flags | 0 or error | Go on. Flag 1: only this thread. Flag 2: retry after a fault instead of handing it to the program |
| 304 | `debug_get_regs` | tid, buf_ptr, size | 0 or error | Registers of a thread that is stopped or waits in a system call |
| 305 | `debug_set_regs` | tid, buf_ptr, size | 0 or error | Change the registers of a stopped thread. Segments and system flags stay |
| 306 | `debug_read_mem` | tid, addr, len, buf_ptr | bytes_read | Read memory. Breakpoints show the original bytes |
| 307 | `debug_write_mem` | tid, addr, len, buf_ptr | bytes_written | Write memory, also program code. Shared pages are copied first |
| 308 | `debug_set_breakpoint` | tid, addr | 0 or error | Set a software breakpoint |
| 309 | `debug_clr_breakpoint` | tid, addr | 0 or error | Remove a breakpoint |
| 310 | `debug_single_step` | tid, flags | 0 or error | Like `debug_resume`, but this thread stops after one instruction |
| 311 | `debug_get_mem_map` | tid, buf_ptr, buf_size | entry_count | Memory map of the process |
| 312 | `debug_wait_event` | tid, buf_ptr, timeout_ms | event type or 0 | Next event: 1 breakpoint, 2 step, 3 exit, 4 program start, 5 paused, 6 fault, 7 breakpoint of the program itself, 8 watched memory |
| 313 | `thread_info_ex` | tid, buf_ptr, buf_size | bytes_written | Get extended thread information (name, state, priority, CPU time) |
| 316 | `debug_threads` | tid, buf_ptr, buf_size | count | Pairs of thread and state: 0 running, 1 stopped, 2 waiting in the kernel |
| 317 | `debug_get_fpu` | tid, buf_ptr | 0 or error | x87 and SSE registers, 512 bytes as FXSAVE stores them |
| 318 | `debug_await` | op, name_ptr, name_len, linux | 0, thread or error | Op 0: catch the next program of this name that a descendant starts, before its first instruction. Op 1: the caught thread |
| 319 | `debug_set_fpu` | tid, buf_ptr | 0 or error | Counterpart of 317, for a stopped thread |
| 333 | `debug_record` | tid, what, buf_ptr, buf_size | 0, bytes or error | Record what the process spends its time on. 0: stop, 1: start, 2: take samples, 3: totals of the system calls, 4: mapped files of a Linux process, 5: names of the system calls, 6: take the system calls one by one, 7: those that have not returned yet, 8: number and name of the threads that have ended. A sample is one millisecond of processor time with its calls. Without a recording nothing is measured. x86-64 only |
| 334 | `debug_watch` | tid, addr, len, flags | 0 or error | Stop when memory is written, reported as event 8 with its address. `len` is 1, 2, 4 or 8 and `addr` a multiple of it. Flag 1: set, else remove. Flag 2: also stop when it is read. A process has four places. What a system call writes counts too, then the stop is at its end. If system calls of two threads write at the same moment, only one is reported. x86-64 only. Not verified on real hardware, after sleep, and for a process that runs a virtual machine |

## GPU 3D Acceleration (SVGA3D / virgl)

Hardware-accelerated 3D graphics via VMware SVGA3D or virgl. Requires `gpu_has_accel`.

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 512 | `gpu_3d_submit` | cmd_buf_ptr, word_count | 0 or error | Submit a complete little-endian u32 stream. SVGA3D accepts up to 16,384 words. For VirGL use query 5 (at most 65,536 words). Overlong submissions fail without sending a prefix |
| 513 | `gpu_3d_query` | query_type, optional dst, len | result | Query 3D support (0), driver hardware version (1), isolated contexts (2), VirGL capsets (3, 4), VirGL payload capacity in words (5), the Venus protocol capset (6) or Vulkan device records (7). Queries 6 and 7 take a 256-byte buffer and return bytes copied. Older kernels return zero for query 5. Use at most 16,376 VirGL words in that case |
| 514 | `gpu_3d_sync` | — | 0 or error | Synchronize GPU: wait for all submitted 3D commands to complete |
| 515 | `gpu_3d_surface_dma` | sid, buf_ptr, buf_len, width, height | 0 or error | DMA upload from system memory to GPU surface |
| 516 | `gpu_3d_surface_dma_read` | sid, buf_ptr, buf_len, width, height | 0 or error | DMA transfer from GPU surface to system memory (readback) |
| 524 | `gpu_3d_surface_write` | write_ptr, 32, data_ptr, data_len | 0 or error | Write a rectangle of one level or layer (`libgpu_abi::SurfaceWrite`). The kernel passes it on in pieces of at most 1 MB and releases the card in between. There is no limit per texture. Fails if the driver only knows whole surfaces |
| 517 | `gpu_query_type` | buf_ptr, buf_len | name_length | Get GPU driver type name string (e.g. "svga3d", "virgl", "none"). Writes null-terminated string to buffer |
| 518 | `gpu_3d_resource_create` | target, format, bind, width, height | resource_id or error | Create a VirGL resource attached to the caller’s context. Defaults are depth=1, array_size=1, last_level=0, nr_samples=0, flags=0 |
| 519 | `gpu_3d_resource_destroy` | resource_id | 0 or error | Destroy a VirGL resource owned by this address space. The kernel retires remaining resources with the context before page-directory reuse |
| 520 | `gpu_compute` | op, handle, x, out, shape | varies, u32::MAX on error | On x86-64 op 0 queries the feature mask. Ops 1 (FP32) and 2 (Q8_0) multiply resident weights by a float vector at x, writing floats at out. The upper and lower halves of shape encode rows and columns. Op 4 submits a fragment stream (handle is the word pointer and x the word count). Dispatch returns 0 on success. Op 8 takes (buffer, capacity, version 1, 0) and writes a 32-byte device record. See [compute ABI](../tests/graphics/compute.md) |
| 521 | `gpu_3d_resource_create_ext` | desc_ptr, 36 | resource_id or `u32::MAX` | On x86-64, create a 3D resource from nine little-endian `u32` values specifying target, format, bind, width, height, depth, layers, last mip level and sample count. |
| 525 | `gpu_vulkan` | a, b, c, instance, operation | operation-specific `u64` | On x86-64, use the [Vulkan interface](../libs/libgpu_abi/src/vulkan.rs). To open an instance, pass five zeros. The result is the instance number or zero on failure. To close it, pass `0, 0, 0, instance, 1`. |

## Text Console I/O

Text-mode console syscalls for headless / nogui mode. These bypass the compositor and render directly to the framebuffer using a built-in font. Only functional on x86_64.

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 290 | `con_write` | buf_ptr, len | bytes_written or error | Write UTF-8 text string to the text console. Max 64 KB per call |
| 291 | `con_read` | buf_ptr, buf_len | bytes_read or error | Read a line from keyboard with echo. Blocks until Enter. buf_len high bit (0x80000000): suppress echo (password mode). Max 4 KB. Error on the desktop |
| 292 | `con_poll_key` | — | codepoint, 0 or error | Non-blocking keyboard poll. Returns Unicode codepoint of next key press, or 0 if none pending. Bit 29 set = Ctrl modifier. Special: 0x03=Ctrl+C, 0x04=Ctrl+D. Error on the desktop |
| 293 | `con_get_size` | — | cols<<16 \| rows | Get console dimensions. High 16 bits = columns, low 16 bits = rows |
| 294 | `con_set_mode` | flags | previous_flags | Set console mode flags. Bit 0 (0x01): hide cursor. Bit 1 (0x02): disable auto-scroll. Returns previous flags |
| 295 | `con_resize` | cols<<16 \| rows | new_packed_size or 0 | Resize the text console. Recomputes cell width/height and repaints. Returns new packed size (same format as `con_get_size`), or 0 on error |

## Pseudoterminals (PTYs)

A terminal frontend identifies a PTY by its named input pipe. A program
running inside the terminal uses `pty_keys` on its own PTY. Packed sizes
store columns in the high 16 bits and rows in the low 16 bits.

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 296 | `pty_set_winsize` | input_pipe_id, packed_size | packed_size or 0 | Return the requested size even if unchanged. A change triggers `SIGWINCH`. A missing PTY or a zero pipe ID, row count or column count returns 0 |
| 297 | `pty_takes_interrupt` | input_pipe_id | 1 or 0 | Return 1 when a Linux program or Windows console program runs in the PTY or single-key mode is active |
| 298 | `pty_keys` | on | packed_size or 0 without a PTY | A nonzero value enables single-key input without echo. The owning thread can disable it with 0. The mode also ends when that thread exits |
| 737 | `pty_hang_up` | input_pipe_id, tell | Windows program count or u32::MAX | Requires `CAP_PIPE`. A missing PTY or a caller that does not own its master returns `u32::MAX`. On x86-64, a nonzero `tell` also sends `CTRL_CLOSE_EVENT` to the counted programs |

The [shell](../bin/sh/src/terminal.rs) forwards Ctrl+C as byte `0x03` when
`pty_takes_interrupt` returns 1. Otherwise it ends the running program.
On window closure the shell calls `pty_hang_up` once with `tell = 1`, then
checks with `tell = 0` at 50 ms intervals for up to 100 iterations before
calling `kill`. The syscall itself returns the count taken before notification.

## Platform / Thermal / ACPI / I2C

Hardware platform syscalls. Only functional on x86_64.

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 320 | `thermal_read` | buf_ptr, max_count | entry_count | Read all thermal sensors. Each entry: 8 bytes [source_type:u8 (0=IntelCpu, 1=AmdCpu, 2=Lm75, 3=Smbus, 4=IntelPch, 5=IntelProcessor, 6=Nvme, 7=AcpiZone, the thermal zones of the firmware as of their last reading, 8=GraphicsCard as its driver reported in the last 20 s), source_id:u8, pad:u16, temp_c_x10:i32 LE (0.1 C units)] |
| 321 | `thermal_cpu` | — | temp or 0xFFFFFFFF | Read CPU temperature in 0.1 C units. Returns `u32::MAX` if no CPU thermal sensor |
| 322 | `acpi_sleep` | state | 0 or error | 0=nothing, 3=sleep in the deepest state this computer can leave again, 5=power off |
| 323 | `acpi_perf` | cmd, arg | result | Read the Intel ratio or AMD P-state index with cmd 0. Root can set it with cmd 1 and arg, only with drivers 2 and 3 of `sysinfo(25)` and only to a value that the processor states. Speeds from a list of the firmware cannot be set. A successful write returns 0. An unavailable register, invalid command or denied write returns 0xFFFFFFFF. |
| 324 | `i2c_read` | addr, reg | byte_value or error | Read byte from I2C device at 7-bit address, register offset. Returns 0-255 or `u32::MAX` on error |
| 325 | `i2c_write` | addr, reg, value | 0 or error | Write byte to I2C device at 7-bit address, register offset |
| 326 | `i2c_detect` | addr | 1 or 0 | Probe I2C device presence at 7-bit address. Returns 1 if ACK, 0 if absent |

## Monitor Detection

Monitor EDID and display mode enumeration. Only functional on x86_64.

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 327 | `monitor_count` | — | count | Get number of detected monitors |
| 328 | `monitor_info` | monitor_id, buf_ptr | 0 or error | Get packed monitor info (92 bytes). Fields: id, gpu_output, manufacturer, model_name, serial, dimensions_mm, gamma, native resolution, color depth, chromaticity |
| 329 | `monitor_edid` | monitor_id, buf_ptr, buf_len | bytes_written or 0 | Copy raw EDID bytes to user buffer |
| 330 | `monitor_modes` | monitor_id, buf_ptr, buf_len | mode_count | List supported display modes. Each mode: 16 bytes [width:u32, height:u32, refresh_hz_100:u32, flags:u32]. flags bit 0=preferred, bit 1=interlaced |

## Hardware Virtualization (VT-x / AMD-V)

Hardware-assisted virtualization syscalls for creating and managing virtual machines. Only functional on x86_64 with VT-x (Intel) or SVM (AMD-V) support.

### VM Lifecycle

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 600 | `vm_create` | — | vm_id or 0 | Create a new virtual machine. Returns VM ID, or 0 on failure |
| 601 | `vm_destroy` | vm_id | 0 or error | Destroy a virtual machine and free all resources |
| 602 | `vm_set_memory` | vm_id, slot, desc_ptr | 0 or error | Map a memory region into guest physical address space. desc_ptr points to {guest_phys:u64, size:u64, host_vaddr:u64}. Pages are translated UVA-to-HPA and programmed into EPT/NPT. Slots 0 to 511, changes are recorded for 0 to 31. A descriptor of zeros removes the slot. This works only on AMD, on Intel a slot stays until the machine ends. Ask for the extension 8 (`AVM_EXT_REMOVE_MEMORY`) first |
| 612 | `vm_set_cpuid` | vm_id, entries_ptr, count | 0 or error | Set CPUID emulation table. entries_ptr = array of CpuidEntry structs |
| 613 | `vm_hw_info` | — | type | Query hardware virtualization type: 0=none, 1=VMX (Intel VT-x), 2=SVM (AMD-V) |
| 614 | `vm_get_dirty_log` | vm_id, req_ptr | 0 or error | Get dirty-page bitmap for a memory slot. req_ptr points to {slot:u32, pad:u32, bitmap_ptr:u64, bitmap_size:u64}. One bit per 4 KB page |

### vCPU Management

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 603 | `vcpu_create` | vm_id, vcpu_id | 0 or error | Create a vCPU within a VM |
| 604 | `vcpu_run` | vm_id, vcpu_id, exit_info_ptr | 0 or error | Run vCPU until VM-exit. Writes VmExitInfo struct to exit_info_ptr |
| 615 | `vcpu_pause` | vm_id, vcpu_id | 0 or error | Pause a vCPU (stop execution until resumed) |
| 616 | `vcpu_resume` | vm_id, vcpu_id | 0 or error | Resume a previously paused vCPU |

### vCPU Register Access

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 605 | `vcpu_get_regs` | vm_id, vcpu_id, regs_ptr | 0 or error | Get guest general-purpose registers (GuestGprs struct) |
| 606 | `vcpu_set_regs` | vm_id, vcpu_id, regs_ptr | 0 or error | Set guest general-purpose registers from GuestGprs struct |
| 607 | `vcpu_get_sregs` | vm_id, vcpu_id, sregs_ptr | 0 or error | Get guest segment/control registers (GuestSregs struct) |
| 608 | `vcpu_set_sregs` | vm_id, vcpu_id, sregs_ptr | 0 or error | Set guest segment/control registers from GuestSregs struct |
| 617 | `vcpu_get_fpu` | vm_id, vcpu_id, fpu_ptr | 0 or error | Get guest FPU/SSE/AVX state (512 bytes, FXSAVE layout) |
| 618 | `vcpu_set_fpu` | vm_id, vcpu_id, fpu_ptr | 0 or error | Set guest FPU/SSE/AVX state from GuestFpuState struct |

### USB devices

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 624 | `avm_usb` | operation, which, data_ptr, length | depends on the operation | Lists the USB devices that a virtual machine could have, asks for one and moves its data. The person at the desktop has to agree. See [USB devices](avm/usb.md#system-call-624) |

### vCPU Event Injection

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 609 | `vcpu_inject_irq` | vm_id, vcpu_id, vector | 0 or error | Inject external interrupt into vCPU |
| 610 | `vcpu_inject_exception` | vm_id, vcpu_id, info | 0 or error | Inject exception into vCPU. info: low 8 bits = vector, bits 8-31 = error code |
| 611 | `vcpu_inject_nmi` | vm_id, vcpu_id | 0 or error | Inject NMI (non-maskable interrupt) into vCPU |

### vCPU Multi-Processor State

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 619 | `vcpu_get_mp_state` | vm_id, vcpu_id | state or error | Get vCPU MP state: 0=runnable, 1=uninitialized, 2=halted, 3=init. Returns `u32::MAX` on error |
| 620 | `vcpu_set_mp_state` | vm_id, vcpu_id, state | 0 or error | Set vCPU MP state value |

### Guest Virtual Address Translation

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 621 | `vcpu_translate` | vm_id, vcpu_id, req_ptr | 0 | Translate guest virtual address to guest physical address. req_ptr points to {gva:u64, out_gpa:u64, out_valid:u32}. Always returns 0; caller checks out_valid (1=mapped, 0=not mapped) |

### Virtual machines of AVM

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 622 | `avm_lan` | operation, port, ptr, len | depends on the operation | Network between virtual machines. 0 opens a port (`port` = number of the network), 1 closes it, 2 sends a frame, 3 receives one of up to 1518 bytes |
| 623 | `avm_gamepad` | operation, token, ptr, len | depends on the operation | Gamepads for a virtual machine. 0 lists free ones, 1 takes one, 2 reads a report, 3 gives it back |
| 630 | `avm_ioctl` | handle, request, arg, flags | depends on the request | Interface in the style of KVM. `libs/libavm` uses it |

## Calls for system services

| # | Name | Args | Return | Description |
|---|------|------|--------|-------------|
| 709 | `authorize` | operation, action, ptr | state | Ask an administrator for one fixed action. Use `anyos_std::authorization` |
| 712 | `lxe_unix` | operation, fd, ptr, len | value or negative Linux error | Local sockets between native programs and Linux programs. Use `LxeStream` in `anyos_std::net`. Operation 21 sleeps until a connection has something to read or has ended, for at most `len` milliseconds (up to 1000): 1 for both, 0 after the time |
| 748 | `run_as_admin` | operation, text_ptr, len | state or TID | Start one program of the system as root after a question on the desktop. 1 asks with "PROGRAM\0ARGUMENTS" (1 waiting, 2 allowed, 3 denied, 4 busy, 5 later, 6 sudo names a program that others can change), 2 tells the state, 3 starts it once and returns the TID, 4 withdraws. For a Windows program 5 asks in place of 1 (7: it cannot be started) and 6 tells with 1 whether it needs an administrator. Only from a sign-in at this computer. The caller gets no rights. Use `anyos_std::authorization::run_as_admin` |
| 714 | `account_rpc` | operation, key, ptr, len | length or 0xFFFFFFFF | Messages between fixed programs of the system for the accounts. Closed to all others |

## Scoped IPv6 diagnostics

`SYS_NET_CONFIG` operations 29–33 add explicit runtime interface selection for
IPv6 ping, TCP, UDP and traceroute. Operation 12 retains its 28-byte NDP record
size and now fills the reserved bytes with neighbor age and interface ID.
See [anySonar IPv6](anysonar-ipv6.md#scoped-kernel-api) for layouts, bounds and
the current single-physical-backend limitation. Existing IPv6 syscalls keep their
original ABI.

`SYS_NET_CONFIG` operation 37 lists all adapters (up to 8 rows of 96 bytes: the
fields of operation 34, then preferred, fixed address, enabled, and the names of
interface and driver). Operation 38 switches one adapter by its hardware address,
for root and the desktop user. See [network-adapters.md](network-adapters.md).

`SYS_NET_CONFIG` operations 41 and 42 change only the router or the name server
(4 bytes), for root only. The address stays and is still renewed. Operation 1
sets everything by hand and ends the renewal.

`SYS_NET_CONFIG` operation 40 renews the DHCP address of the adapter with the
given generation (8 bytes, little-endian) if it is time for that, for root only.
0: nothing to do or renewed, 1: other settings than before, 2: the address ended
and is removed. It waits up to about a second for the server.

`SYS_NET_CONFIG` operation 39 writes 80 little-endian `u32` about the health of
the network, open to all because it has no addresses or names. 0 is the version
of this layout (2), then: frames received, milliseconds since the last one,
frames sent, milliseconds since the last one, frames that no adapter took,
whether somebody delivers right now, frames that wait for it, deliveries taken
back from ended programs, known neighbours, milliseconds since the router
answered, milliseconds since the last DHCP lease, failed DHCP attempts.
`0xFFFFFFFF` means never. From 16 on there are 8 numbers for each adapter whose
driver reports any: 1, interrupts, received frames nobody fetched, frames
waiting to be sent, three registers of the chip, and the low half of the
generation from operation 37, which tells the adapter. Use `anyos_std::net::health`.
