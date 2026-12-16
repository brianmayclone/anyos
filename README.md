<div align="center">

<img src="assets/images/logo_bw.png" alt="anyOS" width="240">

**An experimental x86-64 operating system written in Rust and assembly**

[Build and boot](#build-and-boot) · [Desktop](#desktop) · [Test results](#what-runs-today) · [Developer guides](#developer-guides)

</div>

![The anyOS desktop in QEMU with its menu bar, system tray and dock](assets/screenshots/anyos-desktop.png)

anyOS has its own kernel, drivers, window compositor, UI toolkit and applications.
The same desktop hosts native programs, selected Linux ELF binaries through LXE
and Windows PE applications through WXE. The current development and test
target is x86-64. The experimental AArch64 port is on hold.

## Desktop

| Forger on a shared GeForce RTX 5090 | Assistant running Qwen locally |
|:---:|:---:|
| [![Forger with reflected scenery and water on the anyOS desktop](assets/screenshots/anyos-forger.png)](assets/screenshots/anyos-forger.png) | [![Assistant answering a question using a local GGUF model](assets/screenshots/anyos-assistant.png)](assets/screenshots/anyos-assistant.png) |

[Forger](tests/graphics/forger.md) uses a fragment shader for water reflections
when available. [Assistant](docs/ai-inferenz.md) runs in user space. The image
ships with a tiny English story model. The Qwen model shown above is installed separately.

| Mosaic Studio · Linux x86-64 | Mosaic Studio · Windows x64 |
|:---:|:---:|
| [![Linux build of Mosaic Studio displaying a pixel-art sunset via LXE](assets/screenshots/anyos-mosaic-linux.png)](assets/screenshots/anyos-mosaic-linux.png) | [![Windows build of Mosaic Studio displaying the same canvas via WXE](assets/screenshots/anyos-mosaic-windows.png)](assets/screenshots/anyos-mosaic-windows.png) |

These are separate guest captures of the [same editor](examples/compat/mosaic/).
The compatibility tests draw on the canvas, save the image and check the result.

## Build and boot

Use a Linux host with Git, rustup, CMake, Ninja, Make, NASM, a C/C++ toolchain,
Clang, LLD, LLVM including `llvm-dlltool`, Python 3, Pillow, QEMU for x86 and OVMF.
Keep [CoreFS](https://github.com/corevm-team/corefs) next to the anyOS checkout.
The example uses the CoreFS revision and Rust nightly used for the x86-64 tests.

```bash
git clone https://github.com/corevm-team/corefs.git
git -C corefs checkout --detach 75e0d8a
git clone https://github.com/brianmayclone/anyos.git
cd anyos
rustup toolchain install nightly-2026-06-11 --component rust-src --component llvm-tools-preview
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
cmake -S . -B build -G Ninja -DANYOS_OVMF_CODE=/usr/share/qemu/OVMF.fd -DRUSTUP_EXECUTABLE=OFF
ninja -C build -j 6 image bios-image
bash scripts/run.sh --uefi --kvm --std --snapshot
```

Adjust the firmware path for your distribution. The last command requires
access to KVM and runs with standard VGA. Snapshot mode discards guest writes
on exit. Omit `--snapshot` to keep installed packages. Start with a virtual
machine and keep backups of data you care about.

## What runs today

Results below come from QEMU guests across this revision. Hardware and guest
settings vary by test. See the [x86-64 test report](docs/revision-x86_64.md)
for workloads and limitations.

| Area | Tested behavior and limits |
|---|---|
| Kernel | SMP scheduling up to 64 logical CPUs, NUMA topology, copy-on-write and swap for eligible pages. Sparse high-address tests do not establish operation under a full 1 TiB workload. [Memory and I/O tests](tests/compat/README.md) |
| Graphics | [VirGL](tests/graphics/virgl.md) can share a host GPU. Forger ran in a window and fullscreen. Shader reflections use no dedicated ray-tracing cores. Direct [AMD](tests/graphics/amd.md) and [NVIDIA](tests/graphics/nvidia.md) support is experimental. |
| Browser | [Surf](docs/surf.md) completed Speedometer 3.1 in the guest with **1.57 ± 0.082** points on four vCPUs and standard VGA. The score gauge still clips. Complex layouts and JavaScript performance remain active work. |
| Linux | [LXE](docs/lxe/README.md) bootstraps Debian and runs selected command-line and [X11 applications](tests/compat/linux_gui.md). Smoke tests cover Node.js, gh, rustc and Cargo. Chrome still lacks a usable rendered window. |
| Windows | [WXE](docs/wxe/README.md) runs selected PE32+ programs. [Desktop tests](tests/compat/windows_apps.md) cover Wine builds of Notepad and WordPad and a calculator example. Compatibility with arbitrary Windows applications is limited. |
| Local inference | [libinfer](libs/libinfer/README.md) runs supported Llama and Qwen2 GGUF models. Qwen2.5-Coder 1.5B produced matching CPU and shared GPU output in the short guest test. The CPU finished sooner. |
| Media | [External codecs](docs/video-codecs.md) provide user-space decoding. See [playback tests](tests/graphics/video.md) for codec and performance limits. |
| Drivers | [External PCI drivers](docs/externe-treiber.md) carry their own match rules. The [example module](examples/drivers/pci_identity/README.md) builds on the host and under LXE. Many drivers still live in the kernel. |

## Developer guides

The kernel lives in `kernel/`, user-space libraries in `libs/`, system
services and the compositor in `system/`, graphical apps in `apps/` and
command-line tools in `bin/`. The build assembles the guest filesystem from
`sysroot/` and the compiled artifacts.

- [Guest compatibility suite](tests/compat/README.md) · [Graphics](tests/graphics/README.md) · [GPU compute](tests/graphics/compute.md) · [Browser tests](tests/browser/README.md)
- [Assistant and MCP](docs/ai-inferenz.md) · [JavaScript execution](libs/libjs/EXECUTION.md) · [Surf and WebView](docs/surf.md)

<details>
<summary>Kernel, service and library references</summary>

- [Syscall Reference](docs/syscalls.md) · [Standard Library API](docs/stdlib-api.md) · [confd](docs/confd.md)
- [Kernel Configuration](docs/kernel-config.md) · [LXE](docs/lxe/README.md) · [WXE](docs/wxe/README.md)
- [libimage API](docs/libimage-api.md) · [libfont API](docs/libfont-api.md) · [librender API](docs/librender-api.md)
- [libcompositor API](docs/libcompositor-api.md) · [libgl API](docs/libgl-api.md) · [libm API](docs/libm-api.md)
- [libdb API](docs/libdb-api.md) · [libzip API](docs/libzip-api.md) · [libsvg API](docs/libsvg-api.md)
- [libjs API](docs/libjs-api.md) · [libwebview API](docs/libwebview-api.md) · [Services](docs/services.md)
- [CoreFS](docs/corefs.md)

</details>

## Contributing

Build your change, run the relevant guest tests and include the guest configuration
and results in your pull request. Use rustfmt for Rust and NASM syntax for x86 assembly.
Include a screenshot for visible desktop changes.

## License

anyOS is distributed under the [MIT License](LICENSE). Third-party software
and model data retain their own licenses, including
[FFmpeg](third_party/ffmpeg/COPYING.LGPLv2.1) and
[TinyStories](sysroot/System/Library/Models/README.txt).

## Contact

**Christian Moeller** — [c.moeller.ffo@gmail.com](mailto:c.moeller.ffo@gmail.com) · [brianmayclone@googlemail.com](mailto:brianmayclone@googlemail.com)

---

<div align="center">
<sub>Built with curiosity and a lot of coffee. If you're learning OS development, I hope this codebase helps you on your journey.</sub>
</div>
