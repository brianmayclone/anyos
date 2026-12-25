# Android Studio on LXE

This page records [compatibility testing for Android Studio](https://github.com/brianmayclone/anyos/issues/1962).
Use a private x86-64 guest. Android Studio, the SDK and the build cache
are separate downloads with their own terms. They are not included in anyOS.

## Tested build

The [official Linux archive](https://developer.android.com/studio) for
Android Studio Rabbit 3, 2026.2.3 Patch 1, contains build
`AI-262.10968.63.2623.17261753` and JetBrains Runtime
`25.0.4.1+-16960414-b635.79`. The archive was checked against SHA-256
`f2f7667e61226e0550d41f3382cd3da68774464b99146d5daa2e744bfda9cad9`.
The test machine used two virtual CPUs and the LXE image at
`56a54035ddea` with private kernel and X11 updates. The setup wizard
completed with 6 GiB of RAM. Running both Studio and Gradle exhausted
memory in that guest, so the build tests use 16 GiB.

Extract the archive into the Linux root at `/opt/android-studio`,
preserving executable modes. The test guest installed these Debian
packages from the anyOS Terminal.

~~~sh
lxe apt install -y base-files libc-bin coreutils bash sed grep findutils debianutils unzip libstdc++6 zlib1g libasound2 ca-certificates fonts-dejavu-core fontconfig
lxe apt install -y libgtk-3-0 libxrender1 libxtst6 libxi6 libxss1 libxt6 libnss3 libgl1 libxkbcommon0 dbus-daemon libatk-bridge2.0-0 libxkbfile1 libpulse0
lxe ldconfig
lxe run --user /opt/android-studio/jbr/bin/java -version
lxe gui --user /opt/android-studio/bin/studio
~~~

## First launch

Start with a new Linux home and no existing Android SDK. The first
window asks whether to share IDE usage data. The test selected **Don't
send**. In the **Android Studio Setup Wizard**, choose **Standard** and
review the SDK location and requested packages. Read the license before
deciding whether to continue.

The December 2026 run requested a 2.59 GB download into
`$HOME/Android/Sdk`. The wizard confirmed installation of
Android Emulator 37.3.10, the Google Play x86-64 system image for API 37.0
revision 8, SDK Platform 37.0 revision 2, its sources, Build-Tools 36.0.0
and Platform-Tools 37.0.3. It reported the SDK was up to date and created
`Medium_Phone_API_37.0`. See [Build and run](#build-and-run) for the emulator check.

After **Finish**, open **New Project** and select **Phone and large
screens → Empty Activity**. With the defaults (Jetpack Compose, minimum
API 24), the IDE created and opened **My Application**. The first launch
warned that password storage would use memory because no native keychain
was available.
The project opened in `MainActivity.kt`. The IDE downloaded Gradle
9.6.0 and synchronized the project with Android Gradle Plugin 9.5.3 and
Kotlin 2.2.10. The first Gradle sync reported **BUILD SUCCESSFUL in
5m 14s**. That time includes dependency downloads and varies by network.
Wait for the IDE to finish analyzing the project before choosing
**Build → Generate App Bundles or APKs → Generate APKs**.

## Build and run

The **Generate APKs** action, also available via **Ctrl+Shift+A**, built
the default project successfully in 2 minutes and 22 seconds. The
following sizes are observations from this test build.

| Output under `app/build/outputs/apk/` | Bytes |
|---|---:|
| `debug/app-debug.apk` | 11,726,565 |
| `androidTest/debug/app-debug-androidTest.apk` | 1,092,448 |

The SDK's `apksigner` verified the application APK with one signer and
APK Signature Scheme v2. To repeat the check with the default LXE home,
project name and SDK location, run this command in anyOS Terminal.

~~~sh
lxe run --user /opt/android-studio/jbr/bin/java -jar /home/lxe-0/Android/Sdk/build-tools/36.0.0/lib/apksigner.jar verify --verbose /home/lxe-0/AndroidStudioProjects/MyApplication/app/build/outputs/apk/debug/app-debug.apk
~~~

Choosing **Run** with `Medium_Phone_API_37.0` selected completed the
incremental build in 11 seconds. The emulator's preflight check then
reported `/dev/kvm is not found` and exited with status 8. On the follow-up x86-64 kernel
with AMD-V enabled, Studio's bundled `emulator-check accel` detected KVM
API 12 and returned status 0. The [Linux ABI test](../../tests/compat/linux_kvm.c)
also created an AVM machine, duplicated the machine descriptor, created a
vCPU, closed the parent descriptors and round-tripped all 18 general
register fields. The same test passed on Linux KVM.

### What the emulator tests cover

The [execution test](../../tests/compat/linux_kvm_run.c) runs small x86
programs through `KVM_RUN` on Linux KVM and on LXE with AMD-V. The
repeatable checks include the following.

| Area | Verified result |
| --- | --- |
| Execution | Code at the reset vector runs `MOV`, `WBINVD` and `HLT`. RAX is 42 at RIP 0xfff6. `immediate_exit` interrupts entry. |
| Guest RAM | Shared memfd and a 2 MiB + 4 KiB private mapping work. An overlapping slot is rejected. Adjacent slots can be split and joined on AMD-V. Forking before or after registration preserves the child's private copy. |
| CPU state | Guest `CPUID` and `RDMSR` read the supplied values. DS, GDT limit, CR2 and an XMM register survive a round trip. Disabled MTRR ranges survive a restore. Reserved PAT and fixed-range memory types are rejected. |
| Interrupts | After the guest enables interrupts and retires the next instruction, the VMM gets an interrupt window. Injecting vector 0x41 runs the guest handler at 0000:0200. |
| Clocks | Guest `RDMSR` and `RDTSC` see the vCPU timestamp offset. The [KVM clock records](https://docs.kernel.org/virt/kvm/x86/msr.html) contain versioned wall and per-vCPU time data. After setting the VM clock to 5 seconds, the published vCPU time falls between the set value and the following VM clock read. |
| Virtual devices | A guest writes 0x8f to virtual port 0x70 and reads 42 at 0x71. Another transfers 300 bytes via `REP INSB` and `REP OUTSB` with both guard bytes intact. A 16-bit MMIO read returns 42 and a write sends it back through an adjacent register. |

The tests access virtual devices only. On LXE, private guest pages remain
out of swap while mapped. Slot removal on Intel remains open. The AMD-V
string I/O path currently handles unpaged firmware. The MMIO path shares
its x86 MOV decoder with the native AVM monitor. It supports both unpaged
firmware and four-level x86-64 paging. A 64-bit test reads and writes a
device with a MOV instruction split across nonadjacent physical pages.

### Android device boot

The Studio-created AVD requested 12 GiB free on its own volume. With
`libpulse0` installed and the AVD directory on a separate 28 GiB test
volume, the headless emulator created its Android filesystems and started
its bundled QEMU with `-enable-kvm`. The BIOS entered 32-bit protected mode,
read its firmware configuration and accessed the virtual local APIC.
A later memory registration at 0xfeb80000 failed after a helper fork.
Resolving copy-on-write pages before pinning let the same BIOS reach
`WBINVD` at 0xec75e. The subsequent run with `-show-kernel` printed the
Android Linux 6.12.81 kernel banner and enumerated the APIC and HPET ACPI
tables. After interrupt delivery and the KVM clock had been added, the following
faults in the anyOS kernel kept Android from starting. All are fixed.

| What happened | Cause |
| --- | --- |
| The emulator ended before the guest started | `SO_REUSEADDR` of a TCP socket was read back as 0, so gRPC refused its port. |
| The emulator hung | `KVM_RUN` returned for exits the kernel had dealt with. Other threads never got QEMU's global lock. |
| Android waited for a timer forever | After an early return `KVM_RUN` left the APIC base in the run page at 0. QEMU then switched its local APIC off. |
| `/data` was damaged and Android restarted | `pwrite` moved the file position that all threads share, so parallel writes landed in wrong places. |
| The emulator ended when Android began to draw | Memory from the heap, and memory for a machine whose processors run, could not be mapped into the guest. |
| Android had one processor instead of two | A halted processor refused `KVM_RUN` until it got an interrupt. QEMU starts the second one without. |

In December 2026 Android 17 (API 37.0, kernel 6.12.81) started completely
in a guest with four virtual CPUs and 16 GiB of RAM on AMD-V, with
software graphics and without a window. `sys.boot_completed` was 1 after
1.5 to 3 minutes. `adb install -t` installed the APK built by Studio,
and the app ran and showed its text. With two processors the emulated
device is slow on a busy host, and Android can report that an app does not
respond. One start had a pause of 29 seconds without timer interrupts;
its cause is not known yet.

**Run** in Studio started the emulator, installed the app in 13 seconds and
showed the device in the **Running Devices** panel, about five minutes after
the click with the first start of the device included. Android reported at
that time that its launcher does not respond. This run had 16 GiB of memory.
With 10 GiB the same step failed with "The emulator process has terminated":
Studio, Gradle and Kotlin had left 63 MiB, and the memory of the device
was reserved at once.

On AMD processors the device now takes its memory when it uses it. With 10 GiB
Android starts next to Studio, but memory runs out while the app is installed
and the emulator ends with a segmentation fault. Plan 16 GiB for **Run**.
Without Studio the start left 3976 MiB in use instead of 5974 MiB. The time
until `sys.boot_completed` was 290 seconds instead of 517, one run each on a
busy host. Studio gives up after 5 minutes. The device goes on starting, and
**Run** can be pressed again. Intel processors still reserve everything at
once. The [test](../../tests/compat/linux_kvm_memory.c) gives a machine more
memory than the computer has free.
See [#1968](https://github.com/brianmayclone/anyos/issues/1968).

## Runtime checks

* The bundled JBR reports version 25.0.4.1. No replacement JDK is required
  for this test.
* AWT queries the mouse through XInput 1 before opening the first window.
  The [libXi test](../../tests/compat/linux_x11_xi2.c) now enumerates both
  legacy and XI2 devices. This resolved the crash in `getNumButtons`.
* The LXE kernel delivers caught [invalid instruction faults](kernel-extensions.md)
  to the Linux signal handler. This allows JIT runtimes to inspect the
  interrupted instruction and resume through their normal return path.
* The [Java runtime probe](../../tests/compat/java_runtime.java) confirms
  the default TLS context initializes with the original JBR files.
  Mapping native anyOS file permissions into Linux mode bits fixed the
  discrepancy between directory listings and `Files.isReadable`.
* A separate Linux home tested the Android command-line tools 24.0.
  Android CLI 1.1.17205650 installed Platform-Tools 37.0.3. Running
  `adb version` printed 1.0.41 and build 37.0.3-16887417. This test did
  not connect a phone or preconfigure the SDK used by the GUI.
* Java now enumerates IPv4 interfaces through `SIOCGIFCONF`. This lets
  the Gradle daemon start. The [network probe](../../tests/compat/linux_ifconf.c)
  checks record layouts, partial buffers and address lookup on both x86 ABIs.
* When several workers read hundreds of archives, the old system-wide
  file limit could interrupt Gradle with `Too many open files`. A
  [two-process test](../../tests/compat/linux_open_files.c) verifies 1,200
  concurrent opens while retaining the per-process limit of 1,024.
* Studio previously disabled file watching after exhausting the old
  128-watch limit. LXE now indexes watches by path and descriptor and
  allows up to 16,384 watches per native user and 32,768 system-wide.
  The [inotify test](../../tests/compat/inotify.c) follows a renamed file
  among 320 watches. On reopening the project, an externally created
  Kotlin file appeared in the Project tree after returning to the IDE.
  A second file created with `touch` in Studio's terminal appeared
  without switching windows. **Generate APKs** succeeded again.
* One separate reopen aborted in glibc's allocator. Its cause is still
  unknown. A separate division by zero in `AppIdleMemoryCleaner` occurred
  when switching windows. LXE now reports anonymous, file-backed, shared
  and swapped memory in `/proc/self/status`. Two switches to a separate
  Terminal and back completed without the exception on the next reopen.
