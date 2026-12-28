# How anyOS works

A short tour. The [architecture overview](../architecture.md) has the details.

```text
 Native programs      Linux    Windows   Android    macOS
 anyos_std, libanyui   LXE       WXE       AXE       MXE
 ────────────────────── system calls ─────────────────────
 Kernel     processes · memory · files · network
 Drivers    storage · graphics · input · sound
```

- **Kernel.** One kernel for x86-64 with processes, memory, file systems and network.
  See [Kernel architecture](../architecture.md#kernel-architecture).
- **Start.** The bootloader loads the kernel, the kernel starts `init`, then the services
  and the desktop follow. See [Boot process](../architecture.md#boot-process).
- **Desktop.** The compositor draws all windows into one picture. Every program draws
  into shared memory. See
  [Graphics and compositor](../architecture.md#graphics--compositor).
- **Rights.** Every program names the rights it needs. anyOS asks the user for them. See
  [App permissions](../architecture.md#app-permissions) and
  [Recording sound, camera and screen](../capture.md).
- **Other systems.** LXE, WXE, AXE and MXE translate the calls of a program. They do not
  start a virtual machine. The
  [map of the layers](../architecture.md#programs-from-other-systems) shows where each part
  is and how a program starts. [LXE](../lxe/README.md) · [WXE](../wxe/README.md) ·
  [AXE](../axe/README.md) · [MXE](../mxe/architecture.md)
- **Files.** The system lives on exFAT. See [Filesystem](../architecture.md#filesystem).
- **Graphics cards.** All 3D programs use one interface of the kernel. See
  [Graphics](../graphics-api.md).
