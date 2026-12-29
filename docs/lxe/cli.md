# lxe CLI and Linux Base

`/System/bin/lxe` is the user-facing control tool for the Linux Experience
Extension. lxe intentionally manages one active Linux base, not a collection
of named root filesystems.

## Commands

```sh
lxe status
lxe setup
lxe init
lxe repair
lxe apps
lxe gui <program> [args...]
lxe run [--local-only] [--user] <linux-program> [args...]
lxe gui [--user] [--indirect | --software] <absolute-linux-path> [args...]
lxe gui [--user] --virgl <absolute-linux-path> [args...]
lxe gimp [--setup | --version | /absolute/path/to/image]
lxe blender [--setup | --version | --background | --virgl] [Blender arguments]
lxe libreoffice [--setup | --version | --writer | --calc | --draw | --impress | /document]
lxe vulkan [--setup | --cube | --compute [/path/to/program args...]]
lxe geekbench [--sysinfo | --help | --cpu | --gpu-list | --gpu [Vulkan|OpenCL|CUDA]]
lxe chrome [--virgl] [<absolute-linux-file> | file:///path/to/file]
lxe pkg install <file.deb>
lxe snap info <file.snap>
lxe snap ls <file.snap> [directory]
lxe desktop-install <claude-desktop|claude-code|chatgpt|code|slack-desktop|teams-web> [local.deb]
lxe desktop-remove <claude-desktop|claude-code|chatgpt|code|slack-desktop>
lxe apt install <package> [package...]
lxe apt plan <package> [package...]
lxe apt remove <package> [package...]
lxe toolchain <plan|install> <rust|node|coverage|dotnet|web|go|java|gradle>
```

## Services

A program that moves to the background with `setsid`, as database servers do,
goes on after `lxe run` has ended:

```sh
lxe apt install postgresql
lxe run /usr/sbin/runuser -u postgres -- /usr/lib/postgresql/15/bin/initdb -D /var/lib/postgresql/data
lxe run /usr/sbin/runuser -u postgres -- /usr/lib/postgresql/15/bin/pg_ctl -D /var/lib/postgresql/data -l /var/lib/postgresql/log start
```

- LXE creates the users, groups and folders that a package asks for in its
  installation script. It does not start services by itself, also not after a restart.
- `lxe run /bin/ps ax` and the task manager show them. End them with their
  own command, such as `pg_ctl stop`, or with `kill`.
- Jobs that stay in the session of the command still end with it. So does
  everything that a program started with `lxe gui` leaves behind.
- Services also go on when their user signs out, as under Linux. Other standard
  users cannot end them, an administrator can.
- Before anyOS switches off or restarts, it asks all Linux programs to end
  and waits up to 10 seconds for them, for services up to 30 seconds.

## Remove packages

`lxe apt remove galculator` removes a Debian package, as does **Remove** in the App Store. All Linux programs must be closed, and an administrator has to approve it. An account that is an administrator is not asked.

- Packages that LXE installed only as dependencies go as well, once no other package needs them.
- These stay: the Linux base system, packages you asked for by name, and packages from before LXE kept this record.
- LXE refuses if another installed package needs the first package named.
- Settings in `/etc`, data in `/var` and files in the home folders stay.
- Commands such as `editor` move to another installed program, or go if there is none.

LXE keeps the record in `auto-packages` in its database folder. Do not run `apt autoremove` in the Linux shell: the records that LXE writes for dpkg name no dependencies.

## Sizes before an installation

`lxe apt plan` and `lxe toolchain plan` print one line for frontends:
`LXE-PLAN <packages> <download> <cached> <installed>`, with sizes in bytes.
They neither download nor write and need no approval. `LXE-PLAN unknown`
means that there is no complete package list yet or a size is missing.

## Rust toolchain

`lxe toolchain install rust` installs a pinned nightly in `/opt/rust`: the
compiler, Cargo, the standard library with its sources, rust-analyzer,
Clippy and rustfmt. It is the version anyOS itself is built with. Size and
SHA-256 of the official archives are part of lxe. The new version is unpacked
beside the old one and replaces it only when complete. An existing `/opt/rust`
from another source is left alone. Linking needs `gcc` and `libc6-dev`.
Add `/opt/rust/bin` to `PATH` to use it in a shell.

## Node.js

`lxe toolchain install node` installs a pinned Node.js in `/opt/node` in the
same way, with npm. anyOS Studio runs extensions and projects with it. Add
`/opt/node/bin` to `PATH` to use `node`, `npm` and `npx` in a shell.

## Test coverage for Rust

`lxe toolchain install dotnet` installs in `/opt/dotnet` the .NET SDK, the
C# language server of Roslyn in `roslyn` and the debugger netcoredbg in
`debugger`. All three are under the MIT licence and come from their makers,
with pinned versions and hashes. .NET needs the Debian package `libicu72` as
well. A newer netcoredbg needs a newer C library than Debian 12 has.

`lxe toolchain install coverage` installs `llvm-cov` and `llvm-profdata` in
`/opt/rust-coverage`. They need the library in `/opt/rust/lib`, so start them
with `LD_LIBRARY_PATH=/opt/rust/lib`.

`lxe toolchain install web` installs in `/opt/web` the native TypeScript, which
also reads JavaScript, and the libraries of Visual Studio Code for HTML and
CSS. They come from the npm registry with pinned versions and hashes. Their
licences are Apache 2.0 and MIT.

`lxe toolchain install go` installs in `/opt/go` the official Go without its
own tests, and builds the language server gopls from its sources. Go compares
these with the public list of checksums at sum.golang.org. The build takes a
few minutes. Both have the same BSD licence. Add `/opt/go/bin` to `PATH` to use
`go` in a shell. LXE has no `ptrace`, so the debugger Delve cannot work. Use
`dbgserver` with GDB, for which Go brings the script `runtime-gdb.py` along.

`lxe toolchain install java` installs in `/opt/java` the Java 25 of Eclipse
Temurin in `jdk`, Apache Maven in `maven` and the Eclipse language server in
`server`, together with the debugger that belongs to it. All come from their
makers with pinned versions and hashes. Java is under the GPL 2 with the
Classpath Exception, Maven under Apache 2.0, the other two under the Eclipse
Public License. Set `JAVA_HOME=/opt/java/jdk` and add `/opt/java/jdk/bin` and
`/opt/java/maven/bin` to `PATH` to use them in a shell.

`lxe toolchain install gradle` installs in `/opt/gradle` the official Gradle
with a pinned version and hash, under Apache 2.0. It needs the Java above and
runs as `/opt/gradle/bin/gradle`.

`lxe toolchain install android` installs in `/opt/android` two packages of
Google's Android SDK: the platform for API level 34 and the build tools
36.0.0. The SDK is not free software and not part of anyOS. The command only
names its [license](https://developer.android.com/studio/terms) and stops. Read
it, and if you agree, add `--accept-license`. The license allows the SDK for
apps for compatible Android devices. Google publishes SHA-1 values; the pinned
SHA-256 values were taken from files that matched them. Set
`ANDROID_HOME=/opt/android` to use the SDK in a shell.

## Inspect a local Snap

Run `lxe snap info /Users/Default/Downloads/example.snap` with an anyOS
path. It prints the unverified `meta/snap.yaml` in the archive. Check
the declared architecture, base, confinement, apps and plugs there.
This works without a Debian installation. No Linux process runs.

Use `lxe snap ls /Users/Default/Downloads/example.snap` to list the
package root. Append `meta/gui` to inspect its desktop entries and
icons. A single listing accepts up to 4096 entries. It identifies links
without following them, escapes non-ASCII and control bytes, and rejects
absolute paths and dot components.

The read-only [SquashFS](https://docs.kernel.org/filesystems/squashfs.html)
reader follows directory records to a regular file. It accepts version 4.0
with XZ, LZO, zlib or raw blocks, including shared fragments. It rejects links
and limits the manifest to 256 KiB. A read does not authenticate a publisher.

Installing and launching a [Snap](https://snapcraft.io/docs/reference/development/yaml-schemas/the-snap-format/)
is still [in progress](https://github.com/brianmayclone/anyos/issues/80).
Store assertion checks, revision management, bases, interface
connections and [application confinement](https://documentation.ubuntu.com/security/security-features/privilege-restriction/snap-confinement/)
are separate requirements. LXE does not register inspected packages in
Applications or run their commands.

### Snap runtime status

An offline x86-64 anyOS guest read the original `hello-world` revision 29
archive via `info` and `ls`. Both `lxe snap install` and `lxe snap run`
still exit with status 1.

The native kernel can mount a SquashFS 4.0 image in a **regular file**.
As root, use an existing empty directory immediately under `/mnt` and
an absolute image path.

```sh
mount -t squashfs /hello.snap /mnt/snap
cat /mnt/snap/meta/snap.yaml
umount /mnt/snap
```

In an LXE private mount namespace, a process with mount privileges can
use `mount("/opt/hello.snap", "/mnt", "squashfs", MS_RDONLY, NULL)`.
The image path and target are both relative to the LXE root filesystem.
LXE lists this service as `nodev squashfs` in `/proc/filesystems`.
The direct syscall needs no loop device. For programs like Debian
util-linux, a privileged LXE process can use `/dev/loop-control` and
`/dev/loop0` through `/dev/loop7` inside its own mount namespace.
Only sector-aligned whole regular files up to 128 MiB are accepted. Devices
are read-only and detach after the last open descriptor and mount close.
They do not expose physical drives. Offset mappings, encryption, direct
I/O and partition scans are unsupported.

The kernel snapshots the compressed image into memory, indexes directory
records and decodes file data blocks on demand. Mounts are immutable under
later changes to the image file. File owners are mapped to the mounting
user. Both interfaces force read-only, noexec, nodev and nosuid access.
Symbolic links retain their text. The kernel refuses to open device
entries supplied by an image.

Compressed images share a global memory budget of 128 MiB or one eighth
of RAM, whichever is smaller. Each mount supports up to 16,384 directory
entries, 32 directory levels, 4 MiB of name and link strings, and 32 MiB
per uncompressed file. All mounts together can hold 32,768 entries.
These limits cover the amd64 `core` revision 17292 base in the tested VM.

The [guest regression](../../tests/compat/linux_squashfs.c) takes the
unmodified revision 29 archive at `/opt/hello.snap`, the static test
binary at `/opt/probe`, and an empty `/mnt`. It checks the metadata,
icon bytes, write rejection, non-executable file mode, mount lifetime
and a second mount after detach.

Run the [offline VM test](../../tests/compat/linux_squashfs.py) after a
full build, using a local copy of the public amd64 sample.

```sh
python3 tests/compat/linux_squashfs.py --build build --output build/squashfs-test --sample hello-world_29.snap
```

Add `--core core_17292.snap` to test an original amd64 base image in
the same guest. This optional probe checks link resolution, denied device
access, reads across compressed block boundaries and another read after
lazy detach. The [descriptor probe](../../tests/compat/linux_fdinfo.c)
checks mount IDs against the guest mount table and exercises runtime
directory quotas. Percentage sizes and scaled inode counts are bounded
by the private tmpfs ceilings of 64 MiB and 2048 inodes.

With the normal LXE `/sys/fs/cgroup` directory in place, Debian Bookworm
`snapd` 2.57.6 started in a separate guest and the original `snap` client
connected over `/run/snapd.socket`. Debian util-linux 2.38.1 successfully
mounted and unmounted the daemon test image through a private loop device.
`snap ack` accepted the revision 29 assertion bundle. With
[`rt_sigtimedwait`](https://github.com/brianmayclone/anyos/issues/383)
available, the original Debian `unsquashfs` completed its checks.
`snap install --no-wait` queued a change. The queue entry alone does not
confirm installation. The daemon reported devmode and `snap list` showed
no installed applications. No confined Snap launch was verified.
The signed core base reached the mount task. Its request for
`systemctl daemon-reload` failed because the guest lacks systemd as PID 1
and the corresponding bus connection.

A separate isolated Debian init test reached the machine ID setup stage
with a private PID and mount namespace. PID 1 recognized the read-only
sysfs CPU tree and the existing cgroup mounts. It mounted devtmpfs on
`/dev` and tmpfs on both `/run` and `/run/lock`. The control socket is
still unavailable. See [service activation](https://github.com/brianmayclone/anyos/issues/396)
for the remaining work. These tests do not activate systemd during a
normal LXE launch.

The [signal tests](../../tests/compat/signalfd.c) cover synchronous waits
on the same per-thread queue as `signalfd`, including sender identity,
child status and both i386 timeout layouts. This queue currently handles
classic signals 1–31. Realtime signal queuing remains unsupported.

## `lxe status`

Prints the current configuration:

- ABI tier.
- lxe root directory.
- active Linux base path.
- configured Debian package index URL.
- config source.
- supported package archive payloads.
- daemon status, active runs, tracked processes, current writer and sync count.

An `lxed-writer` value other than zero identifies the thread updating the
shared Linux base. Linux programs keep running and can be started while
packages are installed, updated or removed, as on any Linux. A program that
has a replaced or deleted file open keeps the old content until it closes it.
Restart a program that was updated to use the new version. A second package
change waits until the first one is finished.

Only setting up (`lxe init`), repairing (`lxe repair`) and deleting the
environment need it for themselves. They wait up to two minutes until no
Linux program runs, and programs started meanwhile wait for them. A pending
graphical launch opens automatically afterwards. **Cancel launch** or closing
the waiting window cancels just that launch.

## Quick start

`lxe setup` installs the configured base packages without asking for a root
password. When root runs `lxe init` in Terminal, it also asks for one. For
other accounts both commands do the same, they cannot set it.
If the base installs but the password prompt cannot run or `passwd` fails,
`lxe init` exits with status 1. The installed base remains available.
Retry password configuration with `lxe run /usr/bin/passwd root`.
LXE takes its DNS server from the active anyOS interface. If DHCP completes
after setup, the next application launch picks up the server. LXE updates
only its unchanged fallback or a resolver file with the exact generated
format. Remove the `# Generated by LXE` line to manage `/etc/resolv.conf`
yourself. Other custom entries and symbolic links are preserved.

### Setup and a program with one approval

`lxe --with-setup apt install -y NAME` sets up LXE and then runs the command.
The administrator answers one question that names both. The approval belongs
to this process and ends after ten minutes. `lxe setup` alone does not cover
packages. The App Store uses this for the first Linux program.

### What the question names

The question for `lxe apt install`, `lxe apt remove`, `lxe desktop-install` and
`lxe gimp --setup` says whether packages are installed or removed and shows their
names, up to about 55 characters. Then it counts the others: `krita gimp +3`. Packages that these need are not listed. If
something is not a plain package name, such as a downloaded file, the question
stays general. The kernel takes the names from the tools of LXE only, and only
small letters, digits, spaces and `+ . -`.

### Desktop applications in Finder

Install a Debian desktop package by name. These examples use the same
dependency resolver and desktop integration.

```sh
lxe apt install -y audacity
lxe apt install -y blender
```

Open **Applications** in Finder and double-click **Audacity** or **Blender**.
The first launch uses the usual anyOS permission dialog. LXE runs the
application through the unprivileged user helper. You can rename the bundle
or move it into a folder you create. The bundle records the desktop file ID
and looks up the current command on every launch.

- LXE imports earlier installations at daemon startup. Run `lxe apps` to
  restore missing bundles. It looks for existing entries in Applications
  and its subfolders and leaves native apps and custom names alone.
- `lxe gui audacity /opt/tone.wav` resolves a command inside the Linux base
  and runs it as the Linux user. Absolute paths still support `--user`.
- Both `lxe apt install` and `lxe pkg install` inspect system entries in
  `/usr/share/applications`. Only visible `Type=Application` entries with
  an installed executable qualify. The launcher skips hidden entries,
  terminal commands and desktop-specific helpers, and imports available
  PNG and SVG icons. It uses the primary action, without a document.
- The launcher parses the argument list directly. Arguments containing
  embedded whitespace, shell syntax and unsupported field codes are skipped
  with their entry. A package without a usable desktop file can still be
  started from the terminal.
- The LXE package manager resolves Debian dependencies, adds runtime tools
  for X11, GTK and Mesa, and builds the installed toolkit caches. It does
  not run arbitrary Debian maintainer scripts. If packages of LaTeX came,
  went or got another version, it sets LaTeX up again. Some packages need additional
  configuration. A visible icon establishes that the package is installed.
  Consult the Store for the tested functionality of each app.

### Clipboard

Linux programs and anyOS share one clipboard. `lxegui` takes part in it for
each program:

- Text goes both ways, with its formatting if the program offers HTML.
- What a program copied stays after the program has ended.
- A program sees what was copied elsewhere when its window gets the focus, a
  click or a key. In the background it keeps seeing the older text.
- Text that a password manager marks with `x-kde-passwordManagerHint` can be
  pasted, but the clipboard history leaves it out.

Limits:

- If the bridge receives more than 1 MiB of text, it shows a notification
  and keeps the previous clipboard contents.
- Formatting over 1 MB is left out, the text arrives without it.
- Pictures and other formats stay within the Linux program.

`tests/compat/lxe_transfer.py --only large` copies 200 KiB of UTF-8 text,
closes the sender and tries to copy 1 MiB plus one byte from another program.
A third program compares every byte with the original 200 KiB. The
sample places a four-byte character across the former 64 KiB boundary.
Use `--build` with the installed LXE base and `--output` with a fresh folder.

`tests/compat/clipboard_probe.py` copies in difficult ways, for tests in a
guest.

### Debian archive names

For ordinary Debian archives LXE expands GNU tar long names and link
targets before extraction. It never publishes the GNU metadata records
as files.

exFAT and FAT16 fold letter case, Linux does not. When two regular files
of a package differ only in ASCII letter case, such as `Xpaint.h` and
`xpaint.h`, LXE keeps both on the shared volume. The first in byte order
keeps its name, the other is stored with a suffix: `xpaint.h.~00~`. Linux
programs see both under their real names. anyOS and Windows programs see the
stored name. `/var/lib/lxe/case-names` in the Linux root lists the
directories that contain such names. The prebuilt image treats directories
the same way, for example `Sys` and `sys` of Perl.

Files that a Linux program makes itself are kept apart too, such as those of
`apt-get`, `git` or `make`: writing `readme` beside a `README` makes a second
file, and `README` keeps its content. The folder then carries a mark on the
volume, which moves with it. Other programs of anyOS see the stored name.

Folders in which others may make files too, such as `/tmp`, get no mark, and
neither does the top folder of the Linux root. There the second name fails with
EEXIST. The mark stays when the owner opens the folder to others later. They
could then make the stored name of a file, and Linux programs would open theirs
instead. Use a new folder to share.

Only the letters A to Z fold, `Ä` and `ä` always were two names. If two programs
rename or link to two such names at the same moment, one can still replace the
other. Creating files does not have this limit. The package tool does not know
the mark: if a package has a file whose name differs only in letter case from
one that a program made, it can still replace it. The separate streaming path
for large data-only archives does not separate names either.

Android programs get a second file only where making it would otherwise fail:
symbolic and hard links and `open` with `O_CREAT | O_EXCL`, as used by the setup
of Termux. A plain `open` still finds the file with the other spelling.

To check the long icon links in Bookworm, run

```sh
lxe apt install -y breeze-icon-theme
lxe run /bin/readlink /usr/share/icons/breeze/mimetypes/16/application-vnd.openxmlformats-officedocument.spreadsheetml.sheet.svg
```

With version `4:5.103.0-1` the target is
`application-vnd.ms-excel.addin.macroenabled.12.svg`.

### Claude Desktop and ChatGPT

Run `lxe desktop-install claude-desktop` or `lxe desktop-install chatgpt`.
LXE checks the package hash and registers the application in Finder.
See [tested versions, disk requirements and launch limitations](vendor-desktops.md).
`lxe desktop-remove` followed by the same name [removes the application](vendor-desktops.md#update-and-remove).

### Claude Code

Run `lxe desktop-install claude-code`, or choose **Get** in the App Store.
Open **Claude Code** in Finder, or type `lxe run --user /usr/bin/claude` in
Terminal. The program shows a link for the sign-in. Open it in any browser and
paste the code into the Terminal. Press Ctrl+C twice to quit.
The installer of Anthropic works as well: open **LXE Shell**, or type `lxe shell`,
and run the command from its web page. `claude` is found at once.
See [tested versions and updates](vendor-desktops.md#claude-code).

### Audacity

The x86-64 Debian Bookworm package uses the same desktop path as other
applications. The first launch scans plug-ins and opens the welcome dialog.
The main editor can open, play, cut and export PCM WAV audio. The plug-in
helper of version 3.2.4 faults while it ends, even when the editor runs and
exits cleanly. The same package does so on Linux.
[Issue #11](https://github.com/brianmayclone/anyos/issues/11) tracks the
remaining work.

The optional [ALSA plug-in](../../bin/lxe/linux/alsa/pcm.c) uses the normal
Linux ALSA default playback device. Install `libasound2-dev` on a Linux
x86-64 build host before configuring CMake. The driver accepts stereo
16-bit PCM at 48 kHz. ALSA converts other rates and formats. Playback
requires audio permission and an active anyOS audio driver. AC’97 and
Intel HDA expose queued frames from the DMA cursor. The guest test covers
AC’97 playback.

Programs that use PulseAudio talk to [`lxe-sound`](../../bin/lxe/linux/sound/server.h).
It starts with each graphical program and offers the native protocol,
version 22, on a socket in the private runtime directory of the user.
`PULSE_SERVER` names it. The server has one output, its monitor and one
microphone. It converts formats, rates and channels to 48 kHz stereo and
mixes the streams of the program, so that anyOS shows the program once in
its volume list. A recording from the microphone opens the usual question
of anyOS. Until it is answered, and after a refusal, the program hears
silence. Only the program that was started and its descendants can record,
others that find the socket are refused. A process that detaches from
its parent while it starts is refused as well. Linux programs of a signed-in
administrator run as another user than the desktop. The kernel notes the
sign-in that started them, so that anyOS can ask for them too, but not for
other processes of that user. A recording from the monitor asks as well. Once
the user has allowed it, the monitor has the sound of all programs of anyOS.
Before, and after a refusal, it only has the sound of the same program. One
program at a time can record the system: while it does, a second one also hears
only itself, and there is no question or message about it. Level meters never
ask. Uploaded samples, modules, shared memory and moving a stream
do not exist.

The [host test](../../tests/audio/lxe_sound.py) runs the server with
replaced devices against the PulseAudio library of the build computer:

```sh
python3 tests/audio/lxe_sound.py
```

Run the [guest test](../../tests/compat/audacity.py) with a new output directory.
It downloads the distribution packages to a disposable image and checks the
waveform export and recorded output. The host needs Python, a C compiler
with static libc, QEMU, OVMF and KVM access.

```sh
python3 tests/compat/audacity.py --output build/lxe-audacity
```

Programs that record the screen read the root window. The first picture makes
anyOS ask the user, and until then all of them are black. The question shows
the name of the program, and an indicator stays visible while it records. After a
refusal, a program is only asked about again once it has stopped reading for
ten seconds. Only the program that was started and its descendants get the
picture, others that connect to the display see black. A program that takes a
single picture without waiting gets a black one. Copying from the root window
to another drawable is not possible.
Each program has an X11 display of its own, so it cannot find the windows of
other programs. [`linux_screen_record.c`](../../tests/compat/linux_screen_record.c)
checks this in a test machine.

### GIMP

Run `lxe gimp` to install and launch Debian Bookworm GIMP 2.10. The first
launch needs network access and enough space for the archives, packages and
caches. A clean installation took about 144 MiB of downloads. LXE prepares
the font, image loader, MIME and dynamic linker caches under the rootfs write
lease. The editor runs as the non-root Linux user on a private X display.
The first plugin scan can take a while. Subsequent launches work offline.

```sh
lxe gimp --setup
lxe gimp --version
lxe gimp /opt/red.ppm
```

All three commands work independently. Use `--setup` to refresh the caches
after an interrupted setup. File names refer to the Linux base. For example,
`/opt/red.ppm` corresponds to `/System/var/lxe/rootfs/opt/red.ppm` with the
default configuration. The CLI currently splits arguments at whitespace.

### Blender

Run `lxe blender` in the anyOS terminal. The first launch installs Debian
Bookworm Blender, its data files, Python, NumPy, Mesa and fonts. A clean
test downloaded 278.6 MiB across 373 packages. Allow extra space for the
unpacked files, package cache and projects. The launcher can also prepare
the system without opening a window.

```sh
lxe blender --setup
lxe blender --version
lxe blender
lxe blender /home/lxe-0/cube.blend
lxe blender -b /home/lxe-0/cube.blend -f 1
```

Use the Linux path to an existing project. The example uses the test
account's home. Each anyOS user has a separate `/home/lxe-<uid>`. Keep
filenames free of spaces and the command line under 255 bytes. Blender
processes arguments in order. Place the project before the frame number.
`--background` and `-b` run without opening an X11 display. A prepared
installation can run offline.

The [desktop test](../../tests/compat/blender.py) ran Blender 3.4.1 on
standard VGA with Mesa 22.3.6, OpenGL 4.5 core and llvmpipe. The
[VirGL retest](everyday-apps.md#blender-341) also verified editing,
zooming and rotating the viewport with OpenGL 4.3. Pass `--virgl`
immediately after `lxe blender` to request [accelerated OpenGL](glx.md).
Cycles rendered the startup scene on the guest CPU in both tests.
GPU rendering in Cycles and audio playback remain untested.

To reproduce the [keyboard render](../../assets/screenshots/anyos-blender-cycles.png),
place [keycaps.py](../../examples/compat/blender/keycaps.py) at
`/System/var/lxe/rootfs/opt/keycaps.py` on anyOS. Run the following in
Terminal. Blender writes `keycaps.png` in the Linux user's home directory.

```sh
lxe blender -b --factory-startup --python-exit-code 1 --python /opt/keycaps.py
```

### LibreOffice

Run `lxe libreoffice` to install the Debian Bookworm packages and start
Writer. The first run needs network access. The launcher installs fonts,
copies missing Debian registry defaults and leaves existing files in place.
It starts the office process through `lxe-user` with a profile under
`/home/lxe-<uid>/.config/libreoffice/4`. Creating a profile may cause one
automatic restart. Later launches work offline.

```sh
lxe libreoffice --setup
lxe libreoffice --version
lxe libreoffice --writer
lxe libreoffice --calc
lxe libreoffice --draw
lxe libreoffice --impress
```

Use `--setup` to install without opening a window or to retry an interrupted
installation. Open a file by passing an absolute Linux path without spaces.
For example, the UID 0 test account can reopen its saved document with
`lxe libreoffice /home/lxe-0/roundtrip.odt`. Writer and Calc have
[desktop tests](../../tests/compat/libreoffice.py). Draw and Impress have
startup coverage only.

### Vulkan

`lxe vulkan` installs the runtime on first use and lists the usual devices.
`lxe vulkan --cube` opens an X11 window. Use `gpuinfo --grid` to check the
active anyOS driver and `lxe vulkan --compute` to select the experimental
[anyOS compute driver](vulkan.md) for one process. Its limited integer
shader support is insufficient for Geekbench GPU or Resolve.

### Geekbench 7

Extract the Linux x64 package directly into `/opt/geekbench` inside the Linux
base. The [staging helper](../../scripts/stage-compat-apps.py) can do this for
private disk images. The first launch installs missing Debian runtime packages.
`lxe geekbench` prints system information. Use `lxe geekbench --cpu` for the
CPU workloads. The free edition automatically submits results and system
details to Geekbench Browser when connected. With networking disabled the
workloads can finish but the upload fails and no score is displayed.
For online use make sure the Linux base can resolve
`browser.geekbench.com` and has a current CA bundle. The staging helper
only installs the application files.

Run [`lxe vulkan`](vulkan.md) to install the Vulkan loader and inspect the
physical device type, then `lxe geekbench --gpu-list` to see which devices
Geekbench accepts. `lxe geekbench --gpu` selects Vulkan explicitly because
the default API in Geekbench 7.1.2 can be OpenCL even on a Vulkan-only
system. A Vulkan score from llvmpipe measures CPU software rendering.
Use `--gpu OpenCL` or `--gpu CUDA` only if that API appears in the device
list. The same publication rules apply to GPU runs.

## `lxe init`

Creates the configured Linux base, writes minimal apt configuration,
bootstraps the configured seed packages. If root runs it in an interactive
terminal, it then starts `passwd root`.

```sh
lxe init
```

Default Linux base:

```text
/System/var/lxe/rootfs
```

Created directories include:

```text
bin/
lib/
lib64/
usr/
usr/bin/
etc/
etc/apt/
etc/apt/apt.conf.d/
```

Generated apt files:

```text
etc/apt/sources.list
etc/apt/apt.conf.d/99lxe
```

`99lxe` disables valid-until checks for compatibility with archived or
mirrored Debian package indexes.

After package installation, `lxe init` verifies that the Linux base contains
an executable shell candidate (`/bin/bash`, `/bin/dash` or `/bin/sh`) and a
`passwd` binary before it reports bootstrap success. Missing paths are printed
with path probes so stale package markers cannot silently turn into a false
`bootstrap complete`.

## `lxe repair`

Recreates the base directory layout, repairs runtime links and syncs the
filesystem.

```sh
lxe repair
```

Repair currently:

- ensures `/lib64` exists.
- recreates `/lib64/ld-linux-x86-64.so.2` as a symlink to a known loader
  candidate when it is missing.
- recreates missing common SONAME aliases as symlinks in:
  - `/lib/x86_64-linux-gnu`
  - `/usr/lib/x86_64-linux-gnu`

Package symlinks are installed as symlinks when the filesystem supports them.
If symlink creation or verification fails during package extraction, the
package install fails. Runtime libraries must keep their package metadata and
SONAME symlinks intact; lxe no longer copies a library over a broken symlink
to "repair" it.

## `lxe run`

Starts an x86-64 or i386 Linux ELF binary through `SYS_LXE_SPAWN`.

```sh
lxe run /usr/bin/passwd root
lxe run /System/var/lxe/rootfs/usr/bin/passwd root
```

Linux-style absolute paths such as `/usr/bin/passwd` are resolved inside the
active Linux base. anyOS paths under `/System`, `/Applications` and `/Users`
are passed through unchanged.

Before spawning, the CLI diagnoses the ELF header:

- validates the x86-64 ELF64 or i386 ELF32 header.
- warns for `ET_DYN` / PIE.
- prints `PT_INTERP` and resolved interpreter path.
- reports missing interpreter paths.

Scripts whose first line names their interpreter (`#!`) start as well.

The spawned Linux process inherits Terminal stdin/stdout pipes. `lxe run`
waits for the child and returns its exit status to the caller. Invalid
arguments, failed launches and failed waits return 1.

With `--local-only` the program and everything that it starts take only TCP
connections of the same user on this computer. That fits tools that open a port
without a password, for example debuggers. All addresses then become 127.0.0.1
or ::1. Connections that the program opens itself are not restricted. With UDP
it also gets answers from where it has sent something before. If the
rule cannot be set, the program does not start.

## Running Linux applications without root

Use `--user` before an absolute Linux executable path to start a command
or an X11 program with a separate home. For example, after installing
Debian's `feh` and placing a picture inside the Linux base, run

```sh
lxe run --user /usr/bin/id
lxe gui --user /usr/bin/feh /opt/photo.png
```

The x86-64 system image includes a freestanding Linux executable at
`/usr/local/bin/lxe-user` in the default Linux base. For the desktop
root account it clears supplementary groups, sets the real, effective and
saved Linux UID and GID to 1000 and verifies the result. A non-root
caller keeps its nonzero UID and GID. The launcher sets
`PR_SET_NO_NEW_PRIVS` before executing the application. It refuses to
launch if the credential checks or home directory setup fail.

For graphical user launches, LXE starts a private D-Bus session after
dropping privileges when Debian provides dbus-run-session, dbus-daemon
and the session configuration. An existing session address takes precedence.
Console launches without a display and bases without D-Bus keep the direct
launch path. The private bus shuts down when the application exits.

The LXE tray helper presents up to eight KDE StatusNotifierItem pixmaps
per private bus in the anyOS menu bar. It accepts object paths and owned
service names, handles a left click via `Activate`, updates artwork on
`NewIcon` and removes the icon when the owner leaves. Passive items stay
registered but hidden until they become active again. A click with the
secondary button opens the menu of the program (`com.canonical.dbusmenu`)
as a native menu below the icon, usually with an entry to quit. A row with
an arrow opens its submenu in the same place. A program that has no action
for a left click shows its menu for it, and one without such a menu gets
`ContextMenu`. The helper passes the rows and the choice through the
property and the client message `_ANYOS_TRAY_MENU` of the icon's window.
Icon names without pixmaps and the separate freedesktop namespace remain
unsupported. Native XEmbed clients continue to work independently.

A program can go on after its last window has closed. If the user closed
it, anyOS shows a notification once per start. It names the program and
says how to open it again: with its icon in the menu bar, or, without an
icon, that Activity Monitor can end it. Dark or light icons of one tone get
the text color of the menu bar if they would be hard to see there.

The optional helper builds on x86-64 Linux hosts with XCB headers, libxcb
and libsystemd.so.0. Install `libxcb1` and the D-Bus packages in Debian.
To run the tray checks in a disposable guest, build with these libraries
and add `--tray-test --sni-test` to the usual `tests/compat/linux_gui.py` invocation.

Linux programs keep passwords and tokens in the anyOS keyring. The
session bus starts `lxe-secrets` when a program asks for
`org.freedesktop.secrets`. The service has one collection, `login`, which
is open while the user is signed in. It hands the records to `lxegui`
through the private X11 extension `ANYOS-KEYRING`, and `lxegui` stores them
with `keyringd` under `lxe/<program>-<hash of its path>/`. A program
therefore finds its own secrets again, also after a restart, but not those
of another program. This separation keeps programs apart that use the
Secret Service. It does not protect against a hostile program of the same
user, which could connect to the private display of another one. A secret
and its attributes together take at most 16 KiB. Sessions on the bus are
plain; prompts and further collections do not exist.

`XDG_CURRENT_DESKTOP` is `anyOS:XFCE` for graphical user launches unless
the caller sets it. Chromium and Electron only use the Secret Service on a
desktop that they know.

`tests/compat/linux_secrets.py` checks the service on the host with
libsecret, `tests/compat/linux_secrets_guest.py` with the real keyring in a
guest.

A graphical user launch with no application arguments starts in the Linux
home directory when its initial directory is `/`. This gives file dialogs
a writable starting point. Commands with arguments keep their initial
directory so relative file names still resolve.

The home directory is `/home/lxe-<original UID>` inside the Linux base.
For example, the desktop root account uses `/home/lxe-0`, separate
from `/root` and `/home/lxe-1000`. `lxed` creates the folder
before a program starts, because only root may create names in `/home`.
Programs without `--user` use the same folder, only those of root use
`/root`. After an update from a version that used `/root` for everybody,
`lxed` moves files of other accounts to their own home folders and keeps
the rest in `/root/older-files`. These directories separate profiles.
LXE's partial Linux permissions and sandbox support limit isolation.

On x86-64 Linux builds with glibc NSS headers, the default Debian base
includes `libnss_lxe.so.2`. Local Debian accounts take precedence. When
an account of anyOS has no local entry, glibc can look up the current
unprivileged user and primary group through this module, in the shell as
well as in programs with a window. The user, its group and
`USER` have the name of the account, or `lxe-UID` if Debian has a user or group
with that name or it has other characters than
letters, digits, `_`, `-` and `.`. This lets services such as
`dbus-run-session` identify their caller. The fallback requires matching real
and effective IDs and the home folder of the account. It tells nothing about
other accounts and grants no group memberships or login access.

On an existing base with the module installed, run `lxe repair` to update
the stock `/etc/nsswitch.conf`. Custom configurations are preserved.
To enable the module in a custom policy, place `lxe` after `files` on
the `passwd` and `group` lines.

Use `--indirect` for compatible legacy [GLX applications](glx.md).
The experimental `--virgl` option requests Mesa virpipe on VirGL.
It cannot be combined with `--indirect` and requires a compatible
graphics driver. `lxe chrome --virgl` also uses the non-root launcher.

## Firefox ESR and Thunderbird

Find **Firefox ESR** and **Thunderbird** in the App Store or run
these commands from the anyOS terminal after setting up LXE.

```sh
lxe apt install -y firefox-esr
lxe apt install -y thunderbird
```

Both use Debian's normal desktop entries. Their launchers and icons
appear directly in **Applications**. For a local Firefox test, copy a
trusted HTML file to `/System/var/lxe/rootfs/opt/page.html` on anyOS.
The terminal equivalents for opening that file and starting Thunderbird
are shown below.

```sh
lxe gui firefox-esr /opt/page.html
lxe gui thunderbird
```

Both Debian packages reported version **140.12.0esr** on LXE x86-64.
Firefox rendered local pages and responded to JavaScript keyboard events.
Two cold starts passed after reducing the memory used by LXE worker
threads. Firefox still [warns of reduced protection](https://github.com/brianmayclone/anyos/issues/32).
Keep tests offline with disposable profiles.
Thunderbird opened the account setup form, accepted a sample name and
exited cleanly. The test stopped before configuring an account. Sending,
receiving and storing messages remain unverified.

See the [guest test](../../tests/compat/linux_gui.md#firefox-esr-and-thunderbird)
for the exact checks and artifacts.

## Starting an installed Google Chrome

Use an isolated x86-64 guest for local files. The [Chrome guest
tests](../../tests/compat/linux_gui.md) document current sandbox and WebGL
limitations. Copy the original Google Chrome Debian amd64 package to
`/chrome.deb` on the anyOS filesystem. After `lxe init`, install the
runtime dependencies and the package from an anyOS terminal.

```sh
lxe apt install -y libgtk-3-0 libnss3 libgbm1 libasound2 libvulkan1 libxkbcommon0 libgl1 libglx-mesa0 fontconfig libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libudev1
lxe apt install -y fonts-liberation ca-certificates libcups2 libatk-bridge2.0-0 libatspi2.0-0 libcurl4 libdbus-1-3 libexpat1 libnspr4 libpango-1.0-0 wget xdg-utils
lxe ldconfig
lxe run /usr/bin/fc-cache
lxe pkg install /chrome.deb
lxe run --user /opt/google/chrome/chrome --version
```

Place a local HTML file at `/System/var/lxe/rootfs/opt/page.html` on
anyOS. Either command below opens that file in the installed Chrome.

```sh
lxe chrome /opt/page.html
lxe chrome file:///opt/page.html
```

Without an argument Chrome opens `about:blank`. Use a short local path
and URL-encode spaces as `%20`. The LXE command line is limited to 255
bytes including the launcher and display options. The shortcut launches
`/opt/google/chrome/chrome` through the same unprivileged X11 path,
disables background networking and skips first-run prompts. It keeps
Chrome's default graphics policy. The persistent browser profile lives
under `$HOME/.config/google-chrome`. This path needs no test launcher.

## Bootstrap Seed

The Store, LXE Manager and `lxe setup` use this default desktop package list.

```text
base-files
base-passwd
libc-bin
libc6
libgcc-s1
libstdc++6
zlib1g
apt
apt-utils
debian-archive-keyring
ca-certificates
dash
bash
coreutils
diffutils
dialog
findutils
grep
gzip
sed
tar
xz-utils
ncurses-base
libpam-runtime
login
passwd
libcom-err2
mc
procps
htop
```

The prebuilt offline LXE image also includes GCC, Make, C headers and
startup objects. Desktop setup leaves existing development tools in place.

Otherwise install the C toolchain with
`lxe apt install -y gcc libc6-dev make`.

The seed is configurable through:

```text
services/lxe/bootstrap/packages_csv
```

## `lxe /PATH`

A double click on a Linux package or program in the Finder runs `lxe` with the
full path of the file. A window says what the file is and asks first:

| File | What happens |
|---|---|
| `.deb` | It is installed with `lxe pkg install`, with progress. The window then offers to open the application. |
| AppImage | It starts and unpacks itself for as long as it runs. |
| Linux program | It starts in a window, or in the Terminal if it uses no library for windows. |
| `.rpm`, programs for other processors, damaged files | The window says why that does not work and what to look for instead. |

anyOS decides by the content of the file, not by its name. Linux programs do not
see the folders in `/Users`. After the user agreed, an AppImage or a program is
therefore copied to `~/.local/share/anyos-opened` in the Linux home folder of
the account and starts from there. The next start of the same file replaces the
copy. A program that needs other files beside it does not find them that way.
Documents cannot be opened with Linux programs from the Finder yet, see
[#2369](https://github.com/brianmayclone/anyos/issues/2369).

## `lxe pkg install`

Installs a local `.deb` and the Debian packages it needs into the active
Linux base. The path may contain spaces:

```sh
lxe pkg install /path/to/package.deb
```

Behavior:

- ensures the Linux base exists.
- opens the Debian `ar` container through `libzip_client`.
- reads name, version, processor and dependencies from the `control` file of
  the package. The name of the file does not matter.
- downloads and installs missing dependencies. If one is not available, nothing
  of the package itself is installed.
- finds `data.tar.gz` or `data.tar.xz`.
- extracts files into the Linux base.
- installs package symlinks as symlinks.
- materializes package hardlinks by copying the already extracted target.
- records the package as installed, so that `dpkg`, `lxe apt` and the removal
  know its name and version.

Maintainer scripts are not executed.

Because maintainer scripts are not executed, `lxe init` seeds a tiny account
database when the files are missing. The seed includes `/etc/passwd`,
`/etc/group`, `/etc/shadow`, `/etc/gshadow`, `/etc/nsswitch.conf`, and `/root`.
It also creates minimal PAM `common-*` include files in `/etc/pam.d` so tools
such as `passwd` can reach the local `pam_unix` path, plus `/etc/pam.d/other`
as the PAM fallback service file. The runtime repair also creates a conservative
UTC timezone setup: `/etc/timezone`, `/etc/localtime`, and
`/usr/share/zoneinfo/Etc/UTC`. Existing files are preserved so `passwd`, later
package installs, or manual edits are not overwritten.

## `lxe apt install`

Downloads and installs packages from the configured Debian archive:

```sh
lxe apt install mawk
lxe apt install apt passwd
```

Behavior:

- ensures the Linux base exists.
- ensures the package index exists and is valid.
- parses Debian `Packages` paragraphs.
- supports exact package matches and basic `Provides`.
- resolves simple `Pre-Depends` and `Depends` recursively.
- downloads `.deb` files into the cache.
- verifies the size and the SHA-256 digest of each package and unpacks exactly the checked bytes.
- extracts package data.

Dependency alternatives are tried in order. Some virtual packages are mapped to
preferred concrete packages; currently `awk` resolves to `mawk`.

## Package Index

LXE first reads the signed list of files of the suite, then the package index
that it names:

```text
http://deb.debian.org/debian/dists/bookworm/InRelease
http://deb.debian.org/debian/dists/bookworm/main/binary-amd64/by-hash/SHA256/<digest>
```

Cache paths:

```text
/System/var/lxe/cache/bookworm/debian-bookworm-InRelease
/System/var/lxe/cache/bookworm/debian-bookworm-amd64-Packages
```

The index is accepted only when:

- one of the Debian keys in `libs/liblxecore/keys` signed `InRelease`.
- `InRelease` belongs to the configured suite.
- size and SHA-256 digest of the index are those in `InRelease`.
- required bootstrap entries are present.

LXE checks this again whenever it uses the index from the cache. A mirror in
`apt/base_url` works if it offers Debian's own signed files. Only an approved
change of the Linux environment can write to the cache.

## Downloads

Download order:

1. use `libhttp_client` when available.
2. fall back to configured `wget`.

Several packages at a time are always loaded with `wget`. It writes to a folder
in `/System/var/lxe/staging`, and LXE copies checked packages to the cache.

Retries are controlled by:

```text
services/lxe/apt/download_attempts
```

Download errors are only reported after all retries fail.

## Config Schema

The CLI registers the `services/lxe` config manifest with `confd`.

Defaults:

| Key | Default |
| --- | --- |
| `paths/root` | `/System/var/lxe` |
| `paths/rootfs` | `/System/var/lxe/rootfs` |
| `paths/cache` | `/System/var/lxe/cache/bookworm` |
| `paths/db` | `/System/var/lxe/db/bookworm` |
| `paths/installed_db` | `/System/var/lxe/db/bookworm/installed` |
| `apt/base_url` | `http://deb.debian.org/debian` |
| `apt/suite` | `bookworm` |
| `apt/component` | `main` |
| `apt/arch` | `amd64` |
| `apt/index_required_packages_csv` | `apt,apt-utils,base-files,base-passwd,bash,ca-certificates,coreutils,dash,debian-archive-keyring,diffutils,dialog,findutils,grep,gzip,libc-bin,libc6,libgcc-s1,libpam-runtime,libstdc++6,login,ncurses-base,passwd,sed,tar,xz-utils,zlib1g` |
| `apt/download_attempts` | `4` |
| `apt/download_jobs` | `4` |
| `bootstrap/packages_csv` | `base-files,base-passwd,libc-bin,libc6,libgcc-s1,libstdc++6,zlib1g,apt,apt-utils,debian-archive-keyring,ca-certificates,dash,bash,coreutils,diffutils,dialog,findutils,grep,gzip,sed,tar,xz-utils,ncurses-base,libpam-runtime,login,passwd,libcom-err2,mc,procps,htop` |
| `tools/wget` | `/System/bin/wget` |

All path values are normalized by trimming trailing slashes.

Fresh LXE installations include Debian's `ca-certificates` package. When
`/etc/ssl/certs/ca-certificates.crt` is missing, LXE builds it from the
package's Mozilla trust anchors and honors `/etc/ca-certificates.conf` if
present. An existing bundle is preserved. On an older installation without
the package, run `lxe apt install ca-certificates`. This leaves custom
bootstrap lists unchanged.

## Installed Package Database

Installed package markers are stored under:

```text
<paths/installed_db>/<rootfs-key>/<package>
```

The rootfs key is a filesystem-safe encoding of the active Linux base path.
Each marker records the package version, source filename, file count and the
extracted payload paths. A marker is accepted only when at least one payload
path is recorded and all recorded files or links still exist in the active
Linux base. The check does not follow the final symlink, because Debian
packages can contain Linux-absolute links that must be resolved relative to the
Linux base at runtime. Invalid or legacy markers are ignored and the package is
installed again. This is still not a full dpkg database; it is a bootstrap
integrity cache.

Bootstrap progress is also written to:

```text
<paths/db>/bootstrap-state
```

The state file is recomputed during `lxe init` and records `Status`,
`Installed`, `Missing` and `Failed` package lines for the configured bootstrap
seed. Re-running `lxe init` uses the package markers above, ignores stale
markers, downloads the missing seed packages and updates this state file after
each package.

## After a Restart

Files of running programs do not outlive the computer. Before the first Linux
program starts, `lxed` empties `/tmp` and `/dev/shm` and deletes old files in
`/run`. Folders and links in `/run` stay, because packages create them only
once. Use `/var/tmp` for temporary files that have to survive.

Process numbers begin at a different place after each start. A lock file that
a program left behind when the power went off would otherwise soon name a
running program again and keep others from starting
([#2330](https://github.com/brianmayclone/anyos/issues/2330)).

## Current Operational Notes

- `lxe init` is expected to be run from Terminal when root password setup is
  desired.
- A successful package install does not imply maintainer scripts have run.
- Some packages require `/proc`, `/sys`, PAM, NSS, terminal or signal behavior
  that is still incomplete.
- Dynamic loader failures often point to kernel ABI gaps rather than package
  extraction problems.
- If a binary exits with status `127`, inspect loader output and serial logs.
