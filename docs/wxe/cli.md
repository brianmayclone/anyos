# WXE CLI, Shell and Root

The Windows Experience Extension runs x64 PE executables in anyOS.
`wxe run`, `wxe shell`, `wxe gimp` and `wxe geekbench` prepare drive C and
generate the WXE libraries automatically. Use `wxe setup` for the same
offline preparation ahead of time. Microsoft payloads remain opt-in.

## Commands

```text
wxe status
wxe setup
wxe init
wxe init --bootstrap-ms --accept-microsoft-licenses
wxe repair
wxe bootstrap-ms --accept-microsoft-licenses
wxe run [--status] [--env NAME=VALUE]... [--compat-build 17763|19041|19045] <windows-pe> [args...]
wxe gimp [--version]
wxe libreoffice [--version | --writer | --calc | --draw | --impress]
wxe geekbench [--sysinfo | --help | --cpu | --gpu-list | --gpu]
wxe shell [--builtin]
wxe install-powershell
wxe apps
wxe uninstall [--name] <shortcut below drive C>
wxe package info|add <native-package-path>
wxe package remove <full-name>
wxe inspect <windows-pe>
wxe dlls
wxe import-ms <source>
```

### Per-launch Windows build

`wxe run --compat-build 17763 application.exe` selects the Windows 10
1809 build for this process and its Windows children. Use the option when
checking software whose prerequisites vary by Windows build. The next
ordinary launch uses 19045 (22H2), the last build of Windows 10. WXE also
accepts 19041 and rejects other values before launching.

An ordinary launch requests 19045. A launcher without permission to set
variables can request the inherited build explicitly. If a parent set
17763, pass `--compat-build 17763` to keep it. Missing and unrecognized
values have the kernel default of 19045. Changing the build and passing explicit
`--env` values require permission to set environment variables. WXE
reports an error before starting the program if either change fails.
When the launcher cannot list its full environment, Windows programs inherit
the loader defaults and the `WXE_ENV_*` entries in the first 8192 bytes
of the environment. The launcher
then skips additional environment values from the registry.

The selection changes the PEB build, Windows version APIs and the registry
values `CurrentBuild` and `CurrentBuildNumber` in both Windows ABIs. Installed
DLL files, the WXE system call ABI and the shared configuration stay unchanged.
Selecting a build neither installs Windows components nor registers a .NET
Framework version. [Microsoft's compatibility table](https://learn.microsoft.com/en-us/dotnet/framework/install/on-windows-and-server)
lists the framework releases supplied by each Windows version.

To check inheritance, build both probes with
`tests/compat/build-pe-compat-profile.sh build/wxe-build-test`. Place both files at the
root of drive C. Run `wxe run --compat-build 17763 C:\build64.exe` and then
`wxe run C:\build64.exe`. The process should return 17763 and then 19045.
The 64-bit probe checks the 32-bit child even with a replacement environment.

### Optional applications

The [staging helper](../../scripts/stage-compat-apps.py) extracts the vendor
packages into a private image tree. You can also copy an installed Windows
x64 application directory to the mapped C drive. Keep all subdirectories
together. The [PE32 runtime](pe32.md) can start selected x86 installers.

| Application | Directory on C | Current coverage |
| --- | --- | --- |
| GIMP 2.10.34 | `GIMP` or `Program Files/GIMP 2` | `wxe gimp --version` runs the console executable. The GUI reads `gimprc` and stops at Pango's DirectWrite initialization. The setup of GIMP 3.2.8 installs a version whose GUI works, but [without its plug-ins](https://github.com/brianmayclone/anyos/issues/2519). |
| Geekbench 7.1.2 | `Geekbench` or `Program Files/Geekbench 7` | `wxe geekbench` checks for the required x64 `MSVCP140.dll` and `VCRUNTIME140_1.dll` beside the executable or in System32. The desktop program `Geekbench 7.exe` (start it with `wxe run`) shows its windows, menu and dialogs and runs the CPU benchmark to the end. It uploads the result and then opens its web page. The page itself and the GPU benchmark are unverified, see #2243. |

`wxe geekbench --cpu` requests a CPU run. The free edition can publish
results and system information to Geekbench Browser automatically.

### LibreOffice

The Windows x64 build runs its original `program/soffice.bin`. The console
test prints `LibreOffice 26.8.3.1` and exits with status 0. The desktop
path is experimental. See [issue #7](https://github.com/brianmayclone/anyos/issues/7)
for the latest launch result. Use [LXE](../lxe/cli.md#libreoffice) for the
tested Writer and Calc workflows.

The original installer (`.msi`) does not work yet. It ends with the message
that the package needs features of Windows Installer that anyOS does not
support, and leaves nothing behind.

Stage a private installation with `msiextract` from msitools and
`cabextract`. The optional `--vc-redist` argument accepts a locally supplied
[Microsoft x64 redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist).
Use a package you are licensed to use. The script checks the exact installer
hashes before extraction and selects the English (US) and German registry
resources. Place the resulting overlay into the private image before boot.

```sh
python3 scripts/stage-compat-apps.py --sysroot build/private-office \
  --vc-redist /path/to/vc_redist.x64.exe libreoffice-windows
```

Alternatively, copy an installed Windows tree into `C:\LibreOffice` or
`C:\Program Files\LibreOffice` on WXE's drive C. Keep `program` and `share`
together. Install the matching x64 `msvcp140`, `msvcp140_1`, `msvcp140_2`
and `vcruntime140_1` DLLs beside `soffice.bin` or in System32.
Run `wxe libreoffice --version` to check the installation. The launcher
creates a missing user registry in the WXE Default profile on first use.

### Command reference

| Command | Purpose |
| --- | --- |
| `wxe status` | Show WXE profile, root path, drive mappings and DLL health |
| `wxe init` | Create root layout, install WXE DLLs and seed default files |
| `wxe init --bootstrap-ms --accept-microsoft-licenses` | Download, unpack and install Microsoft-provided bootstrap payloads from official sources |
| `wxe repair` | Reinstall missing WXE DLLs and repair default drive directories |
| `wxe repair --registry` | The same, and begin an empty registry if the file is damaged. The damaged file is kept |
| `wxe bootstrap-ms` | Download, unpack and install Microsoft-provided bootstrap payloads after explicit license acceptance |
| `wxe install-powershell` | Download PowerShell 7 (MIT licence) from its project page, compare it with the known hash and unpack it to `C:\Program Files\PowerShell\7`. Asks for an administrator |
| `wxe run` | Start an x64 Windows console or GUI executable through `SYS_WXE_SPAWN` |
| `wxe schtasks` | Manage user tasks and import authorized system tasks |
| `wxe shell` | Open the command prompt in this terminal. `--builtin` always uses the one inside `wxe` |
| `wxe inspect` | Show PE32 or PE32+ architecture, subsystem, import, relocation and TLS directory metadata |
| `wxe dlls` | List installed WXE DLLs and exported API subsets |
| `wxe import-ms` | Future opt-in import path for Microsoft payloads after license acceptance |

`wxe run` returns status 1 if it cannot prepare WXE, read the file, validate
the image or start the process. Otherwise it returns the exit code of the
Windows program. -1, -2 and -3 become 255, 254 and 253, because anyOS uses
these numbers itself. In a terminal it also prints the full code. In a pipe or
a file there is only what the program writes, unless you add `--status`. For PE32 programs, WXE installs its own runtime in
`C:\Windows\SysWOW64`. A `WXE32: missing` diagnostic identifies the first
unresolved import called by the program. The process then exits with 127.

## Scheduled tasks

WXE installs an x64 console program at `C:\Windows\System32\schtasks.exe`.
Windows processes can launch it with `CreateProcessW`. The native terminal
offers the same commands through `wxe schtasks`. For example, with a Windows
reporting tool already installed in `C:\Tools`, use the following commands.

```text
wxe schtasks /create /tn Reports /sc daily /st 09:00 /tr 'C:\Tools\Report.exe'
wxe schtasks /query /tn Reports
wxe schtasks /run /tn Reports
wxe schtasks /change /tn Reports /disable
wxe schtasks /change /tn Reports /enable
wxe schtasks /delete /tn Reports /f
```

Task names are case insensitive and may include folders and spaces.
`/Create` accepts MINUTE, HOURLY, DAILY and ONCE. Use `/MO` for the
repetition interval and `/ST HH:MM` for the start time on the current
day. ONCE requires a start time. Use `/F` to replace an existing task or
confirm deletion. A missing task, a disabled manual run or an unsupported
option returns a nonzero exit code.

The desktop session starts one runner under the authenticated identity.
CONFD stores each user's definitions under `jobs/wxe/tasks` and the last
dispatch minute under `jobs/wxe/state`. The runner checks the guest clock
every 15 seconds. It launches absolute C-drive executables via
`SYS_WXE_SPAWN` without invoking a shell. A successful manual run confirms
process creation. User tasks require an active session.

An administrator with Windows Runtime permission can import a LocalSystem
definition from a local UTF-8 or UTF-16LE XML file. For example, a test
definition on drive C can be imported with the following command.

```text
wxe schtasks /create /tn Maintenance /xml 'C:\Tasks\Maintenance.xml'
```

The system runner starts after WXE prepares its default runtime at boot.
It reads the system scope of CONFD independently of the desktop user.
Only a single Exec action under Windows System32 or the Common Files
directories is accepted. WXE checks the protected executable path at
registration and again at launch. System tasks can run without a login.
They run as the account of approved Windows installations, not as root. The
Terminal takes a backslash for itself, so put Windows paths in quotes.

The XML subset covers one-time, daily and weekly schedules, minute-based
repetition, delayed logon and the transition to ten minutes of inactivity.
Random delay is chosen once at import. Missed times are skipped. The runner
does not implement restart policies, power management, execution deadlines,
remote administration or COM registration. The native process argument
limit is 255 UTF-8 bytes including the launcher prefix.

The [guest regression](../../tests/compat/windows_tasks.py) builds a PE
test client, checks a real scheduled state change, restarts the guest
and verifies persistence and deletion. Use a fresh output directory for
each run. Add `--standard-user` to repeat the checks under UID 1000.

```sh
python3 tests/compat/windows_tasks.py --build build --output build/test-wxe-tasks
```

## Config

WXE reads policy and paths from `confd` through a `services/wxe` manifest.
Built-in defaults must be enough to bootstrap a fresh system.

Initial defaults:

```text
paths/root=/System/var/wxe
paths/drive_c=/System/var/wxe/drive_c
paths/cache=/System/var/wxe/cache
paths/db=/System/var/wxe/db
profile/nt=win10_19041
drives/c=/System/var/wxe/drive_c
drives/z=
shell/default_drive=C:
shell/default_cwd=\Users\Default
shell/comspec=C:\Windows\System32\cmd.exe
```

`Z:` and other host mappings are empty by default. Enabling a host-root drive
should require an explicit config setting.

## Root Layout

Default filesystem layout:

```text
/System/var/wxe/
  drive_c/
    Windows/
      System32/
        ntdll.dll
        kernel32.dll
        kernelbase.dll
        msvcrt.dll
        ucrtbase.dll
        user32.dll
        gdi32.dll
        win32u.dll
        api-ms-win-core-*.dll
      Temp/
    Users/
      Default/
    Program Files/
    ProgramData/
  cache/
  db/
    dll-manifest
    dll-routes
    nt-services
    ui-routes
    anyui-bindings
    drive-map
    init-state
```

The root contains WXE-owned compatibility files, not copied Microsoft Windows
system files. Plain `wxe init` generates WXE PE DLLs from the route manifests
but must not download Microsoft binaries. If the user explicitly runs
`wxe init --bootstrap-ms --accept-microsoft-licenses`, WXE downloads the
bootstrap payloads listed in
[`microsoft-payloads.md`](microsoft-payloads.md) into `cache/microsoft`, then
extracts installable archives into `Program Files` inside the WXE `C:` drive.

## Drive Letters

WXE shell and path translation must support:

- `C:` drive switching.
- `C:\absolute\path`.
- `C:relative\path`, relative to `C:`'s remembered current directory.
- `\rooted\on\current\drive`.
- `/` as a tolerated input alias in `wxe run`, normalized to backslashes before
  WXE execution.

Per-drive current directories are part of the WXE process environment, not the
native anyOS CWD. The shell should keep them in its own state and pass the
current directory to `SYS_WXE_SPAWN`.

## WXE Shell

The target shell process is WXE's own command processor exposed through the
Windows `COMSPEC` convention. WXE must not ship Microsoft's `cmd.exe`.

WXE has its own `cmd.exe` for both widths, see [batch files](#batch-files).
`/System/bin/wxe shell` is the shell to type in. It is part of `wxe` itself.

`command.com` is intentionally out of scope for the x86_64 WXE layer. It is
the DOS/Windows 9x command interpreter and, on old 32-bit NT systems, belonged
to NTVDM-style DOS compatibility. WXE's first ABI target is the NT x86_64
console world, so `cmd.exe` is the right command processor.

The built-in shell and `cmd.exe` must share command semantics, drive-letter
state and executable lookup rules.

### Batch files

`CreateProcess`, `wxe run` and `cmd.exe /c` run files that end with `.cmd` or
`.bat`. Setup programs use them, and so does Steam for the Visual C++ packages.
The source is [`cmd.c`](../../libs/libwxecore/win32/cmd.c).

- Commands: `call`, `cd`, `copy`, `del`, `echo`, `endlocal`, `exit`, `for`
  (lists, `/d`, `/l`), `goto`, `if`, `md`, `move`, `path`, `pause`, `popd`,
  `pushd`, `rd`, `rem`, `ren`, `set` (with `/a` and `/p`), `setlocal`, `shift`,
  `start`, `type`, `ver`.
- `&`, `&&`, `||`, blocks in parentheses, `^`, redirection with `<`, `>`, `>>`,
  `2>` and `2>&1`, `%name:~1,2%`, `%name:a=b%`, `%~dpnx1`, `!name!`.
- Not available: pipes, `for /f`, `for /r`, `del /s`, `dir`. They end the batch
  file or set `ERRORLEVEL`, and say so. They are never skipped without a word.

For cleanup scripts that run after an installer closes, the shell first looks
for `timeout` on the normal command search path. If it finds no command,
it handles finite waits such as `timeout /t 2 /nobreak >nul`. The fallback
accepts 0 to 99,999 seconds and checks for Ctrl+C while waiting. Positive
delays require `/nobreak`. The fallback does not implement a countdown,
an indefinite wait or early return on an ordinary keypress.

In a batch file, `(goto) 2>nul & del "%~f0"` stops reading new lines
and executes the deletion on the already expanded line. A named jump,
`goto :eof` and `exit /b` still skip the remaining commands on that line.

A `cmd.exe` of Windows that you place in `System32` or `SysWOW64` stays there
and is used instead.
[`windows_batch.cmd`](../../tests/compat/windows_batch.cmd) runs five child commands
and ends with 42. Run it under both command processors with a kernel and
WXE built from the same revision. An older kernel can start a PE32 child
without returning the process handle its parent expects ([#3165](https://github.com/brianmayclone/anyos/issues/3165)).

```sh
python3 tests/compat/windows_batch.py --base build/common-base/clean \
  --kernel-elf build/kernel/x86_64-anyos/release/anyos_kernel.elf \
  --wxe build/sysroot/System/bin/wxe --output build/batch-check
```

The runner records input hashes in `inputs.json` and saves a log for each
architecture. It matches the five child exit codes (3010, 7, 7, 0, 9) to
the parent before checking the final batch output and launcher status.

Required built-ins:

- `C:`, `D:` etc. for drive switching.
- `cd`, `chdir`
- `dir`
- `type`
- `echo`
- `copy`
- `del`, `erase`
- `mkdir`, `md`
- `path`
- `where`
- `set`
- `cls`
- `exit`
- executable lookup through `PATH`
- `.exe` extension probing

The command prompt shows the Windows folder:

```text
C:\Users\Default>
```

## `wxe run`

`wxe run` accepts either an anyOS path or a Windows path:

```sh
wxe run /Users/Default/Downloads/hello.exe
wxe run C:\Tools\hello.exe
wxe run C:/Tools/hello.exe
wxe run -- C:/Program Files/Example/App.exe -- /a
```

Use the first `--` to start a path containing spaces. A second `--` surrounded
by spaces separates the path from the Windows command line. Omit the second
separator when there are no arguments.

`--env NAME=VALUE` adds a variable to the environment of this launch. Repeat
it for several variables, before the other options.

`--env WXE_ERRORS=1` makes a 64-bit program and its children name every call
that the WXE library refuses. The serial log then has lines such as
`wxe error: wxegdi+00030099 000003e5`, with the place in the library and the
error. The linker map of the library, `wxegdi.map`, tells which function that is.

The CLI resolves obvious anyOS paths before calling `SYS_WXE_SPAWN`, but the
kernel still validates the PE image, subsystem and import graph.

Arguments are passed to the process as a Windows command line. WXE DLLs derive
`argv` for CRTs from that command line using Windows quoting rules.

## Ctrl+C and closing the window

Ctrl+C in a terminal goes to every Windows console program in it. Programs with
windows are not part of the console. Started directly with `wxe run`, they end
with Ctrl+C as before.

- The handlers of `SetConsoleCtrlHandler` run in a thread of their own, the
  latest first, until one returns TRUE. Without one the program ends with
  0xC000013A. A read from the console ends without data
  (`ERROR_OPERATION_ABORTED`).
- `SetConsoleCtrlHandler(NULL, TRUE)` ignores Ctrl+C, and children inherit it.
  Without `ENABLE_PROCESSED_INPUT` it is an ordinary key.
- `GenerateConsoleCtrlEvent` reaches the programs of the same terminal and user,
  or one group of them (`CREATE_NEW_PROCESS_GROUP`). Without a terminal it only
  reaches the caller's own group and its children.
  A program with limits, such as one with a restricted token, only reaches
  programs with the same limits and otherwise gets `ERROR_ACCESS_DENIED`.
- When the window, tab or pane closes, programs get CTRL_CLOSE_EVENT and up to
  5 seconds.

WXE's own `cmd.exe` stays open. Ctrl+C ends the program that runs in it and what
is left of the line. In a batch file it asks whether to stop the file.

Unlike on Windows, a handler that has been busy for 5 seconds no longer protects
its program from the next Ctrl+C. CTRL_LOGOFF_EVENT and CTRL_SHUTDOWN_EVENT are
not sent.

`tests/compat/build-pe-console-events.sh` builds the test for 32 and 64 bit.
