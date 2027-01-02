# System maintenance approval

A standard user can approve shared runtime maintenance with another administrator's
account. The compositor draws the dialog and sends the account and password
directly to the kernel. Applications never receive the credentials. Use Tab to
change fields, Enter to submit and Escape to cancel. Three failed attempts end
a request. The dialog expires after 90 seconds.

Administration here means native UID 0 or membership in native group 0.
Existing administrators skip the prompt. A passwordless administrator on a
development image can approve by explicit confirmation with an empty password.
Set an administrator password before sharing an installation.

Debian tools that LXE starts, such as `ldconfig`, may rebuild only their own cache.
The kernel looks for the approval of the LXE process that started them. Since nobody
asks an administrator, LXE tells the kernel when its work begins and ends
(`authorization::LinuxWork`). `lxe run` does not do that, so an ordinary Linux
program cannot change the caches of all accounts.

## What the dialog shows

The dialog opens with one sentence that everybody understands, the account and the password.
Everything technical is behind "Details": the whole command, its folder, who asks and with which
rights it runs. It comes from the kernel, long text scrolls. Tab reaches the switch, Space or
Enter open and close it there, and that never agrees to anything.

| Always visible | Rule |
| --- | --- |
| Names | In quotes, because a program chooses its own. Long ones lose their middle and keep the ending, characters that cannot be seen appear as `<U+202E>` |
| Windows packages | The name of the package or batch file instead of `msiexec.exe` or `cmd.exe`, only if the command leaves no doubt which file it is |
| What is lost | A command that erases a disk, a partition or files says so with a sign, and its button is called Delete or Erase. The name of the program decides, in any spelling and folder |
| Shells and the like | That they run further commands, which are in the details |
| Unknown commands | Their name, and that they want administrator rights |
| `aos` | Which program asks |

The sentences are in `purpose.rs` and `question.rs`, the handling of names in `wording.rs`, all in
`system/compositor/compositor/src/desktop/authorization/`. `tests/authorization_text.rs` checks them.

## Native applications

Use `anyos_std::authorization::Action` in the thread doing the maintenance.
Call `allowed()` for a non-interactive check. Call `request()` before taking
locks or changing shared files. It checks existing rights and waits for
interactive approval if necessary. Keep the returned guard in scope only
during the operation. In a GUI application use a worker thread.

```rust
use anyos_std::authorization::Action;

fn repair() -> Result<(), &'static str> {
    let _approval = Action::WindowsRepair.request()?;
    repair_shared_runtime()
}
```

The kernel binds the approval to the requesting thread, address space,
native user and foreground session. It expires after ten minutes even if the
guard is still alive. Release, logout or changing the foreground session
invalidates access. A child process cannot inherit the guard. UID, group
membership, ordinary filesystem permissions and application capabilities
stay unchanged.

Only the registered compositor can retrieve and answer requests. The
kernel supplies an action identifier and loader-derived identity. Known
system programs have fixed names and artwork. Other callers appear as
unknown applications. Trusted identities depend on the integrity of the
installed system images. This mechanism provides no package signing or
attestation of arbitrary installed software.

`Action::Applications.ask(path)` names one place in `/Applications` or `/Library`. The dialog
shows it, and the kernel allows changes only there, or with `/` at the end only to what is in that
folder. This approval does not expire after ten minutes, so a long copy is not cut off. It ends
with the guard, the thread or the session. Finder asks this way. `ask` also tells a refusal
(`Denied`) from a question that nobody answered (`Expired`) and a full queue (`Busy`).

When the destination requires approval, Finder copies the item, compares the copy and only then
deletes the original. This also applies to sources inside a maker’s folder in `/Library`, where
ordinary permissions apply. Renaming would keep the old owner and any open writers.

## Running one program as root

`sudo` starts one program as root after an administrator has agreed at this computer. An
administrator is root or a member of group 0. The own password counts, not that of root.
Other users enter the name and password of an administrator.

The caller does not become root. The kernel copies the program and its arguments, shows
them to the compositor and starts exactly them. Environment, open files and limits of the
caller do not go along. The details of the question show the whole command. What the command is for is derived
from the command, never from the program that asks.

Programs of the desktop use `anyos_std::authorization::as_admin(program, args)`. It
returns what to start: the program itself for root, otherwise `sudo`. An end with
`NOT_ALLOWED` (126) means that nobody agreed.

A page of Settings or a tool never runs as root as a whole. It shows everything to every account
and starts one command per change, so that the question says exactly what changes:

| Change | Command |
| --- | --- |
| Name of the computer, earlier versions of files, default printer, remote access, addresses of an adapter | `settingsctl`, from Settings |
| Configuration of a service, websites, web server on or off | `settingsctl`, from the service and web managers |
| Start, stop, restart or remove a service | `svc` |
| Partitions and formatting | `fdisk ... --expect ID --apply`, from Disk Utility |
| Releases and drivers | `sysupdate`, several of them with `install-all`, a driver from a folder with `driver-add` |

Windows start the command with `ui::admin::run` of `libanyui_client`. It returns at once and calls
back with the result, so the window keeps working while the question is open.

`--expect` holds the number, model, place and size of the disk that the user saw. `fdisk` stops if
any of them is different, so the model and size in the question are right. Accounts other than root get no preview by
`fdisk`, because it reads the disk itself. The check then happens together with the change.

## Windows programs that need an administrator

A Windows program can want the rights of an administrator: its manifest says
`requireAdministrator`, or `highestAvailable` for the account of an administrator, somebody
starts it with the verb `runas`, or it is an old 32-bit setup program that only its name gives
away. A package for all users is one as well. The question is the one of `sudo`, with the
same accounts, passwords and pauses. No agreement is ERROR_CANCELLED (1223). CreateProcess
does not ask, it fails with 740 as on Windows.

The program does not run as root, but as `windows-setup`, see
[Windows layer](wxe/architecture.md).

| Topic | Rule |
| --- | --- |
| Who may ask | A program of the user at this computer with all rights of this user. No sandbox, service or thread that acts for somebody |
| What starts | The image whose SHA-256 the kernel took before the question, compared with the bytes that the loader uses. Once per answer |
| What the digest leaves out | What is attached behind the image, such as the archive of a setup program, and the libraries beside it. For a batch file or a package the image is `cmd.exe` or `msiexec.exe`. The user can still change these files after the answer |
| What it gets | Program, arguments and folder. No handles, streams, jobs or variables of the caller, except its language and the settings of WXE (`WXE_...`). None of those may ever be a path |
| Files of the user | It reads what belongs to whoever has asked, also in private folders. Apart from that it has the rights that everybody has there |
| Files that it moves | A file of the user is copied and the old one deleted. A renamed one would still belong to the user, who could change what the installation has already checked. An existing file with the new name is deleted first, so it is lost if the copy fails |
| The caller | Can wait for the program and read its exit code. It cannot end, open or debug it, or send it messages. The program can open a pipe that the caller offers |
| End | Signing out ends the program and all that it has started. Services go on |

The question always says that the publisher is not verified. Nothing in that place can check a
signature yet, and what a program claims about itself proves nothing.

`wxe run`, and with it Finder and App Store, uses
`anyos_std::authorization::run_windows_as_admin`. Windows programs reach the same code through
`libs/libwxecore/win32/elevate.h`.

Before a setup asks, it often looks at its own token. For an account that manages the
computer, `TokenElevationType` is `Limited`, Administrators counts for denials only, and
`TokenLinkedToken` gives a second token for queries. That one starts nothing and acts for
nobody: the kernel does not know it, and the rights still come from the question alone. An
account without administrator rights gets `Default` and no second token
([test](../tests/compat/windows_split_token.c)).

Checked on 30 December 2026 in a virtual machine with an account without
administrator rights: PuTTY 0.85 (MSI, also its removal), 7-Zip 26.06, Inno Setup
6.4.3 and the Visual C++ 2015-2022 runtime 14.44 for x64 and x86.

## The first account

The installer writes `v2` to `/System/settings/introduction`. As long as no account from
1000 exists, the compositor then starts `Settings --first-start` in place of the sign-in
screen. It creates the account with `SYS_FIRST_ACCOUNT`, signs in as it and ends with its
number. Any other end is no sign-in: the guide starts again, and after three failures the
sign-in screen offers root. Installations with a directory, older ones (`v1` or no file)
and images without the file go to the sign-in screen as before.

The kernel writes the folder, then the group, then the account. After a loss of power the
account is there completely or not at all.

## Protected resources

| Purpose shown in the prompt | Kernel write scope |
|---|---|
| Linux setup, repair, package maintenance or removal | Shared LXE runtime files, package databases and metadata |
| Windows setup, update or repair | Shared WXE database, Windows system libraries in System32 and SysWOW64 |
| Keep drivers after a visit of Remote Driver Assistance | The drivers that the question names, see `docs/remote-driver-assistance.md`. The only question while nobody is signed in |
| Applications for all users | `/Applications`, without the system programs that the kernel identifies |

What lies directly in `/`, and the folders `/boot`, `/Libraries`, `/media`,
`/install`, `/src` and most of `/System` belong to administrators. No approval
opens them. Below `/Users`, `/tmp` and on other volumes the rights of the folder
decide. LXE Manager, the App Store and LXE may also publish the programs of an
approved Linux installation in `/Applications`. WXE brings the start menu of
Windows there without a question, because an account can run an installer for
itself.

The distinct purposes share one filesystem boundary per runtime. A grant
covers the corresponding protected tree for its lifetime. It does not
validate the contents of individual package transactions. Home directories,
temporary data, download staging and ordinary Windows application data keep
their existing access rules. File writes are rechecked even on descriptors
opened before release. Approved native LXE package work may launch Debian
cache builders with narrowly scoped access to their own generated files.

LXE Manager, the Store and the CLI use the shared
writer lease. The Store requests the installation of a missing runtime and
the subsequent package change separately. The WXE launcher checks for a
ready runtime before asking. Custom WXE layouts retain the caller's existing
permissions. Running a Windows executable does not acquire a native approval.

## Regression tests

Run `python3 tests/compat/authorization.py` after building the UEFI image
and user programs. This creates a temporary probe image and boots separate
offline snapshots for an administrator and a standard account. The test
uses the stock test accounts, a 1024×768 display, the German keymap, KVM
and OVMF. It checks cancellation, an invalid password followed by a retry,
direct filesystem access, cross-runtime isolation, guard release and WXE
setup. See [the on-demand LXE installation test](../tests/compat/lxe_welcome.md) for a
fresh online installation through LXE Manager.
