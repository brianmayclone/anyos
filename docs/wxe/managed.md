# Running the WXE managed-code probe

WXE can launch a validated IL-only AnyCPU EXE through a Win64 Mono runtime
installed separately in the guest. The process receives the original program
path, command line and exit status. Windows API calls from C# use WXE's normal
PE imports. This path does not install or advertise Microsoft .NET Framework.

## Reproduce the test

1. On the build machine, run `tests/compat/build-pe-managed.sh build/managed`
   with Mono's C# compiler, Clang, llvm-dlltool and lld-link available.
2. In a private WXE overlay, place the generated files in `C:\managed`.
   Use the Windows binaries from [Wine Mono 11.3.0](https://github.com/wine-mono/wine-mono/releases/tag/wine-mono-11.3.0).
   Preserve the distribution layout under `C:\Windows\Mono`. The probe uses
   `bin\libmono-2.0-x86_64.dll`, `etc\mono\config` and
   `lib\mono\4.5\mscorlib.dll`. The project ships no Mono binaries.
3. Run `wxe setup` and then the commands below. Read the exit status reported
   by WXE for each Windows process.

| Guest command | Expected result |
| --- | --- |
| `wxe run /System/var/wxe/drive_c/managed/imagecheck.exe` | 0 after checking metadata protection and rejecting incompatible images |
| `wxe run /System/var/wxe/drive_c/managed/managed.exe` | 42 after two matching, nonzero process IDs from P/Invoke |
| `wxe run /System/var/wxe/drive_c/managed/managed.exe alpha beta` | 43 with both arguments intact |
| `wxe run /System/var/wxe/drive_c/managed/managed.exe wrong` | 14 from the managed argument check |

A guest without the runtime should report 126 when launching the probe.
The startup host does not implement the public CLR hosting interfaces.
Mixed-mode or 32-bit-only executables cannot use this Win64 path.
[Managed runtime support](https://github.com/brianmayclone/anyos/issues/141)
and [Visual Studio installation](https://github.com/brianmayclone/anyos/issues/570)
remain open.

## CoreCLR and the .NET SDK

Unmodified .NET 10 files run without an installer or registration: place the
Win64 SDK in `C:\Program Files\dotnet` and start `dotnet.exe` with WXE. The
downloaded files are not part of anyOS. A guest run covered these commands of
SDK 10.0.405:

```sh
wxe run -- "/System/var/wxe/drive_c/Program Files/dotnet/dotnet.exe" -- new console -o C:/t1 --no-restore
wxe run -- "/System/var/wxe/drive_c/Program Files/dotnet/dotnet.exe" -- build C:/t1/t1.csproj
wxe run -- "/System/var/wxe/drive_c/Program Files/dotnet/dotnet.exe" -- run --project C:/t1/t1.csproj
```

The build restores the project, compiles it with `csc.exe` in a child process
and writes `t1.exe`, which then starts. The compiler server stays alive between
builds and errors in the source are reported with file, line and column.
Packages from a server, ASP.NET and debugging have not been checked. Only x64
is supported.

A WPF window with text, gradients, a text box, a check box, a button and a
progress bar was built and used in a guest: the button counts clicks and the
check box changes. Keys reach the text box, but what they typed has not been
seen on screen yet. Windows Forms has not been checked with .NET 10.

`tests/compat/windows_coreclr.c` checks the Windows services behind this:
function tables from callbacks, unwinding from prologues and epilogues, leaving
an exception for good, directory queries by handle, maximum access rights,
redirected children, sort keys and hashes.

`NtCreateFile` and `NtOpenFile` accept a name below an open directory
(`OBJECT_ATTRIBUTES.RootDirectory`). .NET lists directory trees this way.
`FILE_DIRECTORY_FILE` and `FILE_NON_DIRECTORY_FILE` refuse the other kind, and
the first one makes a missing directory
([test](../../tests/compat/windows_nt_open_options.c)).
`GetFileInformationByHandleEx` lists an open directory
([test](../../tests/compat/windows_handle_listing.c)). 32-bit programs do not
have these lists yet.

## .NET Framework 4.8

The unmodified offline setup of .NET Framework 4.8 installs in a guest. It
expects Windows 10 version 1809 and needs an existing licence for Windows:

```sh
wxe run --compat-build 17763 C:/ndp48.exe /q /norestart
```

Its Windows package goes through the built-in `dism.exe`, which copies the
files, registers the assemblies and writes the registry entries. WXE supplies
what Windows itself brings along: `mscoree.dll` for both widths and the
registration of its classes. A program for .NET Framework then starts in the
installed runtime. Without one, the Mono host above is used.

The 64-bit C# compiler of that runtime writes programs, including the
resources that it hands to `cvtres.exe`. Console programs made with it run as
32-bit and 64-bit processes: P/Invoke, exceptions, tasks, regular expressions,
files and garbage collection. 64-bit programs also abort computing threads,
unload application domains and calculate with `decimal`. HTTPS works through
`HttpWebRequest`, `WebClient` and `HttpClient`, and refuses servers with a
wrong name, an expired or an unknown certificate.

64-bit WPF programs open windows, react to clicks and may draw their own title
bar with `WindowChrome`. 32-bit programs have no TLS through SSPI yet.

64-bit Windows Forms programs show menus, tool bars, tabs, labels, check
boxes, lists and tooltips, and save through the file dialog. They were checked
with KeePass 2.61. Drop-down lists are missing on a page that
did not exist yet when the program filled them. In 32-bit programs labels and
check boxes that the program draws itself are still missing (#3202). A double click on the setup of .NET
Framework 4.8 does not install it, because anyOS reports a Windows version
that contains it. Use the command above, with `sudo` from a normal account.

Installers order native images of their assemblies from .NET Framework.
Without these images .NET compiles the assemblies anew at every start.
As in Windows, anyOS has the orders carried out in the background: when
nothing was ordered for two minutes and the computer is not on battery,
`C:\Windows\System32\nativeimages.exe` starts the original generator with
`ngen executeQueuedItems`. All its processes run in the idle priority class.
Orders of earlier installations are carried out too. An interrupted run goes
on after the next start of the system. If the generator fails, for example
because the disk is full, it is started again after an hour, at most twice.
This covers 64-bit images. The workers
of the 32-bit `ngen` need calls through a type library between PE32 processes,
which WXE does not have yet, so these orders stay in the list.

The worker of `ngen` runs as a protected process. Only programs that Microsoft signed for this purpose can start so.
Other processes may wait for them, ask for their name and exit code, suspend
and end them. `ngen queue` and `ngen update /queue` fail, because the COM
interface of the task scheduler is missing.

These results come from own test programs in a virtual machine.

A runtime maps its assemblies with `SEC_IMAGE`. Such views are read-only here
and cannot run native code.
