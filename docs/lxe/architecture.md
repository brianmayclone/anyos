# LXE architecture

LXE runs Linux programs on the anyOS kernel, without a virtual machine and
without a Linux kernel. This page shows how it is built and where to change it.
To use LXE, read the [README](README.md). LXE is a release candidate.

## Purpose and limits

- LXE offers the system calls of Linux for x86-64 and i386. A call that is
  missing returns `ENOSYS`, as on an older Linux.
- Programs, libraries and the C library come from Debian 12, unchanged.
- The kernel knows nothing about Debian, packages or windows. That is the task of
  `liblxecore` and `lxegui`.
- There is no Linux kernel, so there are no Linux kernel modules and no `systemd`.

## Parts

| Part | Where | Task |
|---|---|---|
| Command | [`bin/lxe`](../../bin/lxe) | Only passes its arguments to the library |
| Library | [`libs/liblxecore`](../../libs/liblxecore) | Setup, packages, program entries in the Finder, settings |
| Service | [`system/daemons/lxed`](../../system/daemons/lxed) | Decides who may use or change the Linux tree at a time, prepares home folders |
| Window host | [`bin/lxegui`](../../bin/lxegui) | X11 server for one program, draws into anyOS windows |
| Window for opened files | [`bin/lxeopen`](../../bin/lxeopen) | Asks before a `.deb` or a program is used |
| Starter | [`bin/lxelaunch`](../../bin/lxelaunch) | Lies in each `Name.app` of a Linux program |
| Managing, terminal | [`apps/lxemanager`](../../apps/lxemanager), [`apps/lxeshell`](../../apps/lxeshell) | LXE Manager and LXE Shell |
| Helpers inside Linux | [`bin/lxe/linux`](../../bin/lxe/linux) | Small Linux programs that LXE places in the tree: sound, keyring, menu bar symbols |
| Loader | [`kernel/src/task/loader/linux.rs`](../../kernel/src/task/loader/linux.rs) | Maps ELF files, builds the first stack |
| Calls | [`kernel/src/syscall/linux`](../../kernel/src/syscall/linux) | The Linux system calls |

The parts of `liblxecore`:

| Files in `libs/liblxecore/src` | Task |
|---|---|
| `cli.rs`, `config.rs`, `daemon.rs` | Commands, settings, talking to `lxed` |
| `package.rs`, `index.rs`, `apt_*.rs`, `deb_tar.rs` | Finding, checking and unpacking Debian packages |
| `package_remove.rs`, `removal.rs` | Removing packages |
| `alternatives.rs`, `system_users.rs`, `accounts.rs` | What the scripts of a package would set up |
| `rootfs.rs`, `rootfs/`, `homes.rs`, `system_folders.rs` | The Linux tree and its folders |
| `desktop.rs`, `desktop_entry.rs` | Linux programs as `Name.app` |
| `vendor*.rs`, `toolchain*.rs` | Programs and toolchains straight from their makers |

## How a program starts

[The map of the layers](../architecture.md#from-the-double-click-to-the-first-instruction)
shows the way from the double click to the first instruction. In short: `lxe` or
`lxegui` asks `lxed` for permission to use the Linux tree, then calls `lxe_spawn`. The
kernel maps the program and its dynamic linker, builds the first stack and marks the process as
`LinuxX86_64` or `LinuxI386`. Children of the process keep this mark.

`lxe` waits for the program and passes on its exit status. Output of the program goes to
the standard output, messages of `lxe` about problems to the error output, so that a pipe
gets only what the program prints.

## How a call travels

1. The program executes `syscall`. 32-bit programs use `int 0x80` and enter through
   [`i386.rs`](../../kernel/src/syscall/linux/i386.rs).
2. `dispatch_user_syscall` in [`syscall/mod.rs`](../../kernel/src/syscall/mod.rs) looks at
   the mark of the process and calls `linux::dispatch`.
3. [`linux/mod.rs`](../../kernel/src/syscall/linux/mod.rs) first asks the filter that the
   program may have set for itself (`seccomp.rs`). Then it picks the function for the
   number.
4. The function copies its arguments from the memory of the program, translates paths
   and uses the same kernel services as native programs: files, memory, network,
   scheduler.
5. The result goes back in `RAX`, an error as a negative Linux number.
6. Before the program continues, the kernel delivers waiting signals.

| Subject | Files in `kernel/src/syscall/linux` |
|---|---|
| Files and folders | `fs.rs`, `io.rs`, `path.rs`, `opath.rs`, `case_names.rs` |
| `/proc` and parts of `/sys` | `procfs.rs`, `procfs/` |
| Memory | `memory.rs`, `shared_mmap.rs`, `ipc.rs` |
| Processes, signals, time | `process.rs`, `scheduling.rs`, `itimer.rs`, `sigwait.rs` |
| Waiting | `event.rs`, `data_wait.rs`, `futex_pi.rs`, `robust.rs` |
| Network | `socket.rs`, `socket/` |
| Containers and sandboxes | `namespace.rs`, `mounts.rs`, `netns.rs`, `seccomp.rs` |
| Devices | `devices.rs`, `module_dev.rs`, `ptmx.rs`, `kvm.rs`, `loopdev.rs` |

`android.rs` in the same folder serves AXE.
[Kernel extensions](kernel-extensions.md) has the details of calls, memory and stack.

## Who may do what

| Who | May | May not |
|---|---|---|
| Linux program | Use the calls of LXE, change its own files | Leave the Linux tree through a path |
| `lxe` and the App Store | Change packages after an administrator has agreed | Change the tree while another change runs |
| `lxed` | Hand out the tree, prepare the home folder, report whether Linux is ready | Install packages by itself |
| Kernel | Check rights for every call | Read packages or settings of LXE |

`lxed` knows three kinds of use:

| Use | For | At the same time |
|---|---|---|
| Run | Starting a program | Any number |
| Install | Adding, updating, removing packages | One change. Programs keep running and can start |
| Write | Setting up, repairing, deleting Linux | Alone, without any Linux program |

If a program ends without giving its use back, `lxed` notices and frees it. It also
writes the state of the environment to the registry, see the
[design rules](README.md#design-rules).

## Files and paths

Linux lives in `/System/var/lxe/rootfs`, an ordinary folder on the system volume. There
is no partition and no disk image. All programs of anyOS share one file system. The aim is
that a Windows program and a Linux program can work on the same document without hidden
copies. So LXE evens out the differences to a Linux disk itself.

- `/usr/bin/id` in Linux is `/System/var/lxe/rootfs/usr/bin/id` in anyOS. `path.rs`
  translates each path and follows links inside the tree, so that `/lib` never means a
  folder of anyOS.
- `/proc`, `/dev` and parts of `/sys` are made by the kernel.
- Mounts of a Linux program exist only for Linux (`mounts.rs`). They never change the
  mounts of anyOS.
- Named pipes exist only in memory (`fifo.rs`). They are gone after a restart.
- exFAT treats `A` and `a` as the same name, Linux does not. `case_names.rs` stores
  such second names with a suffix and hides it from Linux programs.
- Results of path lookups are kept. Each change of a name must remove them, use
  `NameChange` in `path.rs`.
- The scripts of Debian packages do not run. LXE reads them and does the known steps
  itself: accounts, groups, folders, alternatives.
- Debian signs its package lists. `apt_release.rs` checks the signature, and each package
  from Debian must match the digest in the signed list.

## Windows, sound and graphics

- **Windows:** each start of a program gets its own X11 server in `lxegui`. It draws
  the content into an anyOS window. Clipboard, menu bar symbols and scaling are in
  `bin/lxegui/src/x11/`. Windows that are not rectangular (SHAPE) show the desktop
  where they are cut out, if they have no frame of anyOS. Each connection has its own
  tree of windows. If a program puts a window into the window of another connection, as
  mpv and VLC do for a film, `embed.rs` keeps a mirror of it in the tree of the parent.
  Only programs of the same user may connect. Containers without root, such as
  Bubblewrap, Flatpak and Podman, count as the user who started them, whatever number
  they show inside. A program that runs in a container under a further mapped number
  may connect only if the window host started it, directly or through other programs.
- **Sound:** ALSA programs use a plug-in, PulseAudio programs talk to `lxe-sound`.
  Both send 48 kHz stereo to the mixer of anyOS. A recording waits until the user
  agrees.
- **Graphics:** OpenGL and Vulkan come from Mesa inside Linux. `lxegui` chooses the way
  to the graphics card or to the processor. LXE contains no code for a certain
  card. See [GLX](glx.md), [Vulkan](vulkan.md) and the [graphics interface](../graphics-api.md).

## Rules for changes

- **Follow Linux.** Return the Linux error number and the Linux result, also for wrong
  arguments. Fix the cause, never add a special case for one program.
- **A missing call fails with `ENOSYS`.** Do not pretend success, unless ignoring the
  call is harmless and the reason stands in the code.
- **Copy arguments once** and check them before use. Another thread can change the memory
  of the program at any time.
- **Hold no lock of the scheduler, the files or an event while copying** from or to the
  program. Its memory may have to be loaded first. The only exception is code that has made
  sure that the pages are present, as `try_read_user` in `fs/vfs/mod.rs` does.
- **No Debian in the kernel, no kernel knowledge in the packages.** What the App Store or
  LXE Manager needs as well belongs in `liblxecore`.
- **Keep `linux/mod.rs` a list.** The code of a call goes to the file of its subject.
- **Native calls stay apart.** If Linux needs something else than native programs, add it
  in `syscall/linux`, not as a branch in the native handler.

[Debugging](debugging.md#adding-a-new-syscall) shows step by step how to add a call.

## Shared with other layers

A change to a Linux call can affect three layers, so test all of them:

- **MXE:** its host is a Linux program for the kernel.
  [`syscall/macos.rs`](../../kernel/src/syscall/macos.rs) lists the calls that it may use. See [the design of MXE](../mxe/architecture.md).
- **AXE:** Android apps run as Linux processes and use the same calls.

## Tests

| What | How |
|---|---|
| Library without a guest | `scripts/test-lxe-host.sh` and the tests of `liblxecore` in `scripts/ci-tests.sh` |
| Single calls | Small C programs `tests/compat/linux_*.c`, run in a guest |
| Programs and windows | [Guest tests](../../tests/compat/README.md), [windows](../../tests/compat/linux_gui.md) |

A new call needs a small C program that gives the same result on a real Linux.
Results with real programs belong in the compatibility list, also failures.
