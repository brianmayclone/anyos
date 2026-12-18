# WXE Documentation

`wxe` is the Windows Experience Extension for anyOS. It is the direct
Windows PE/COFF compatibility path and runs selected Windows x86_64
applications on the anyOS kernel without starting a Windows VM.

## Running a program

On x86-64, anyOS prepares the standard WXE drive and bundled libraries
in the background during startup. This step works offline and does not
run any user programs. If preparation fails, WXE retries on first launch
with the usual permission checks.

Double-click an **EXE** in Finder to start it under your own account.
The full file name is preserved, including spaces. An explicit choice
in **Open With** takes precedence.

Finder also passes **MSI** files to WXE. WXE checks the compound storage
header and installer package identifier. When a compatible `msiexec.exe`
is present in the Windows System32 directory, WXE requests installation
with `/i`. The standard image [does not yet ship an MSI engine](https://github.com/brianmayclone/anyos/issues/577)
and displays a notice. Use an EXE installer if the publisher offers one.

To check the runtime and start the [Mosaic example](../../examples/compat/mosaic/)
from the [guest suite](../../tests/compat/README.md), use a terminal.

```text
wxe status
wxe run /system/bin/mosaic.exe
```

The [Finder regression test](../../tests/compat/windows_finder.py) uses a
fresh offline guest, a locally supplied MSI and the Windows Mosaic build.

A normal image can also run `wxe shell` and use the default drive directory
`/System/var/wxe/drive_c`. Supply your own compatible PE application.
The [desktop runner](../../tests/compat/windows_apps.md) describes the
separate test inputs for Wine Notepad, Wine WordPad and a calculator.
The [Microsoft Office installer diagnostic](office.md) covers the PE32
bootstrapper and separate x64 Click-to-Run components. The German x64 deployment
completed staging and reached 66% during package configuration.
Installation and application launch remain unverified.

## Current scope

The kernel loads PE32+ processes and resolves imports from generated WXE
DLLs. The user-space runtime in `libs/libwxecore/` provides a subset of
Win32, including GDI drawing. The window bridge in `bin/wxeui/` connects
selected GUI programs to the anyOS desktop. See the [editor example](../../examples/compat/mosaic/)
for a small reproducible workload. Exact support depends on the imports,
messages and drawing operations used by each program.

[PE32 support](pe32.md) is experimental and covers a smaller set of APIs.
Windows kernel drivers and full COM desktop integration remain out of scope. Check the serial log for loader, import, NT and
handle errors when testing a new program. The design documents below also
cover planned components.

## Documents

- [Kernel Extensions](kernel-extensions.md)
  describes the kernel-side ABI personality, Windows NT syscall dispatch,
  PE/COFF loader, handle model, memory layout and path translation.
- [CLI, Shell and WXE Root](cli.md)
  describes `/System/bin/wxe`, the WXE root layout, drive-letter mapping,
  shell behavior and initialization flow.
- [DLL Surface](dlls.md)
  describes the initial Windows DLL set, export routing rules and the split
  between user-mode Win32 wrappers and kernel NT services.
- [Win32 UI Surface](ui.md)
  describes the `user32.dll`, `gdi32.dll` and `win32u.dll` route plan and the
  staged bridge through `libanyui` to the anyOS compositor.
- [Debugging](debugging.md)
  describes tracing, loader diagnostics, missing DLL/export reporting and
  smoke-test expectations.
- [Microsoft Payload Policy](microsoft-payloads.md)
  describes the license boundary for optional Microsoft-provided tools.
- [Roadmap](roadmap.md)
  tracks the intended compatibility tiers and next milestones.
