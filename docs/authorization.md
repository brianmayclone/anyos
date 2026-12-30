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

## Running one program as root

`sudo` starts one program as root after an administrator has agreed at this computer. An
administrator is root or a member of group 0. The own password counts, not that of root.
Other users enter the name and password of an administrator.

The caller does not become root. The kernel copies the program and its arguments, shows
them to the compositor and starts exactly them. Environment, open files and limits of the
caller do not go along. The question shows the whole command, characters that cannot be
seen appear as `<U+202E>`, and long commands scroll. What the command is for is derived
from the command, never from the program that asks.

Programs of the desktop use `anyos_std::authorization::as_admin(program, args)`. It
returns what to start: the program itself for root, otherwise `sudo`. An end with
`NOT_ALLOWED` (126) means that nobody agreed.

A page of Settings never runs as root as a whole. It shows everything to every account and
starts one command per change, so that the question says exactly what changes:

| Change | Command |
| --- | --- |
| Default printer, remote access, addresses of an adapter | `settingsctl`, through `change.rs` in Settings |
| Partitions and formatting | `fdisk ... --expect ID --apply`, from Disk Utility |
| Releases and drivers | `sysupdate`, several of them with `install-all` |

`--expect` holds the number, model, place and size of the disk that the user saw. `fdisk` stops if
any of them is different, so the model and size in the question are right. Accounts other than root get no preview by
`fdisk`, because it reads the disk itself. The check then happens together with the change.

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
