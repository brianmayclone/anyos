# Linux calls that LXE does not have

State of 29 December 2026, compared with the 385 calls for x86-64 in the headers of Linux
7.0. LXE has an entry for 268 of them. An entry does not mean that every flag works.

## What Debian 13 needs

Debian 13.8 "trixie" is the current stable release. 33 programs and tools of it ran in a
container on Linux, where every call that LXE lacked answered "not implemented" (ENOSYS).
This shows which calls they ask for and whether they go on without them. It does not show
whether the calls that LXE does have behave well enough for them.

| Call | Who asks | Without it |
|---|---|---|
| `pidfd_open` | all of them, as the message bus and its launcher ask | go on |
| `fchmodat2` | `cp -a`, `rsync`, `tar`, `chmod -R` through the C library | go on. LXE has it now |
| `io_uring_setup` | Node.js, npm | go on with threads |
| `pkey_alloc` | Chromium, Node.js | go on |
| `landlock_create_ruleset` | Chromium | goes on |
| `openat2` | Epiphany | goes on |
| `quotactl`, `readahead` | Firefox | goes on |
| `personality` | GDB, Maxima 5.46 of Debian 12 | GDB warns, Maxima does not start. LXE has it now, but this Maxima then fails for lack of heap |
| `ptrace` | GDB, strace | **do not work** |

Installing a package with `apt`, compiling and running with Go, Cargo and Java, and
converting a text with LibreOffice succeeded. Firefox, Chromium, Thunderbird, GIMP,
Inkscape, Blender, Kate, Audacity, OBS Studio, OpenShot, qBittorrent, mpv, VLC and the
GNOME programs kept running until the test ended them. Nobody used them further.

## What is missing

| Group | Calls | Plan |
|---|---|---|
| Processes by descriptor | `pidfd_open`, `pidfd_send_signal`, `pidfd_getfd`, `process_madvise`, `process_mrelease` | next: used most |
| Paths | `openat2`, `name_to_handle_at`, `open_by_handle_at` | next: `openat2` |
| Moving data | `splice`, `tee`, `vmsplice`, `readahead`, `cachestat` | then |
| Waiting | `futex_waitv`, `futex_wait`, `futex_wake`, `futex_requeue` | then, for games |
| Asynchronous files | `io_uring_*`, `io_setup`, `io_submit`, `io_getevents`, `io_pgetevents`, `io_cancel`, `io_destroy` | own design |
| Debugging | `ptrace`, `kcmp`, `perf_event_open`, `uprobe`, `uretprobe` | `ptrace` needs an own design |
| Memory | `mlockall`, `munlockall`, `pkey_*`, `mseal`, `userfaultfd`, `memfd_secret`, `remap_file_pages`, `map_shadow_stack`, `*mempolicy*`, `mbind`, `move_pages`, `migrate_pages` | by need |
| Own restrictions | `landlock_*`, `lsm_*` | must really restrict, never only say so |
| Mounts | `fsopen`, `fsconfig`, `fsmount`, `fspick`, `open_tree`, `open_tree_attr`, `move_mount`, `statmount`, `listmount`, `listns` | for containers |
| Extended attributes | `setxattrat`, `getxattrat`, `listxattrat`, `removexattrat`, `file_getattr`, `file_setattr` | by need |
| Scheduling | `sched_rr_get_interval`, `ioprio_get`, `ioprio_set`, `rseq_slice_yield` | by need |
| Keys and watching files | `add_key`, `request_key`, `keyctl`, `fanotify_*` | by need |
| Administration | `settimeofday`, `clock_settime`, `clock_adjtime`, `adjtimex`, `reboot`, `syslog`, `acct`, `quotactl`, `quotactl_fd`, `vhangup`, `iopl`, `ioperm`, `init_module`, `finit_module`, `delete_module`, `kexec_*`, `bpf` | belongs to anyOS, mostly stays refused |
| Old or removed from Linux | `uselib`, `ustat`, `sysfs`, `_sysctl`, `modify_ldt`, `get_thread_area`, `set_thread_area`, `lookup_dcookie`, `create_module` and others | none |

A call that is missing answers ENOSYS. Programs then take another way, so a wrong
success would be worse than none.
