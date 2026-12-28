# anyOS roadmap

**December 2026 · x86-64**

We want more people to be able to install anyOS on a computer they already own,
connect their everyday devices and finish real work in the apps they know.
The windows below guide development. They can overlap or move as hardware
testing and compatibility work uncover new dependencies.

[Try anyOS](../../README.md#try-anyos) · [Tested apps](../app-compatibility.md) · [Hardware support](../notebook-hardware.md) · [Open issues](https://github.com/brianmayclone/anyos/issues)

## Where we are today

The desktop runs selected Linux, Windows and Android apps alongside native
software. Our [compatibility table](../app-compatibility.md) records installation
and usability separately. A working installer can still lead to an unusable
app. For example, Word shows its ribbon, but opening a document still fails
in the recorded test. Hardware results also depend on the machine. A working
virtual GPU tells us little about an external display on a physical laptop.

## January–March 2027 · A shorter path to the desktop

- **Simpler setup.** Make the target disk, partitions and consequences of each
  choice clear before writing. Test USB installation with UEFI and legacy BIOS,
  then restart without the installer. Check that the selected language,
  keyboard and administrator account survive the reboot. On a shared disk,
  verify that the previous operating system still boots.
- **Faster first launch.** Measure time from booting the installer to the
  first desktop and from selecting an app in the Store to its first usable
  window. Reuse verified downloads and resume interrupted work. Compare
  fresh installs on the same hardware, with network waits reported separately.
- **Reliable essentials.** Prioritize storage controllers, wired networking,
  Wi-Fi and touchpads that block installation on everyday laptops. Record
  which devices work from the installation image alone.

## April–June 2027 · More apps that finish the job

| Platform | Focus | How we'll check |
| --- | --- | --- |
| [Linux · LXE](../lxe/README.md) · Release candidate | Editors, browsers and desktop productivity | Install from the Store, open a project, edit and save a file, then reopen it after reboot. Test window movement, maximize and clean exit under load. |
| [Windows · WXE](../wxe/README.md) · Beta | Document handling, text and graphics in desktop apps | Open an existing document, change it and verify the saved copy in another reader. Track missing icons, broken text and time to the first responsive window. |
| [Android · AXE](../axe/README.md) · Beta | More apps and games that work without Google Play services | Install a package, use mouse and keyboard, close the window and recover the same app state after restart. Check that separate apps keep their data apart. |

We'll expand the test set across all three platforms. Each result should name
the tested version, the completed task and any remaining limits. A regression
in a previously working task deserves the same attention as a new app.

## July–December 2027 · Wider hardware coverage

- **More native drivers.** Broaden coverage across Intel, AMD and NVIDIA
  graphics, network adapters, Bluetooth input and audio, cameras and printers.
  Target devices common in both older and current notebooks and desktops.
  Track a working task for each device, such as transferring a file over
  Wi-Fi or recording and replaying audio.
- **Hybrid graphics.** First verify [native driver operations](../notebook-hardware.md#graphics-on-multi-gpu-systems)
  on physical GPUs. Then test [switching render adapters](https://github.com/brianmayclone/anyos/issues/1959)
  while keeping the desktop visible. Follow with [per-GPU monitoring](https://github.com/brianmayclone/anyos/issues/1960)
  in Task Manager, including memory and video engines.
- **USB-C docks and external displays.** Test USB hubs, Ethernet, keyboards
  and displays together. Verify DisplayPort output and USB4 tunnelling on
  compatible physical machines, including unplugging and reconnecting a dock
  while applications remain open.
- **Driver updates.** Make it easier to find a matching driver in
  [Device Manager](../device-manager.md), install it through
  [System Update](../system-updates.md) and activate it without a restart
  where the device allows. Test recovery from an unsuccessful update.

## Paused · Virtual machines

Work on [AVM](../avm.md) pauses since 26 December 2026. When it goes on, these
come first. The [full list](../avm/open-points.md) says whom they affect.

- **Intel processors.** Windows Server stopped at once on an Intel computer
  ([#1114](https://github.com/brianmayclone/anyos/issues/1114)). Verify the
  corrections there, then let the processors of a guest run at the same time.
- **Real computers.** All tests so far ran inside another virtual machine.
  Repeat them with anyOS installed directly, with real USB devices and sleep.
- **Windows 10 and 11.** Install both and check network, sound, restart and
  shutdown, as with Windows Server 2022.
- **Safe data.** Add snapshots, and test a full disk and a power loss while a
  guest writes.

## How we track progress

For each release, compare the same workflows on a clean installation and an
updated system. Record the build and test environment, distinguish virtual
machines from physical devices and flag anything still unverified. Report
slowdowns alongside failures, especially during concurrent downloads,
application launches and file copies.

The [compatibility table](../app-compatibility.md) and
[hardware notes](../notebook-hardware.md) describe tested behavior.
[GitHub Issues](https://github.com/brianmayclone/anyos/issues) tracks individual
blockers. We'll revisit these priorities as those results change.
