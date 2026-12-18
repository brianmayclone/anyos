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

## Protected resources

| Purpose shown in the prompt | Kernel write scope |
|---|---|
| Linux setup, repair, package maintenance or removal | Shared LXE runtime files, package databases and metadata |
| Windows setup, update or repair | Shared WXE database, Windows system libraries in System32 and SysWOW64 |

The distinct purposes share one filesystem boundary per runtime. A grant
covers the corresponding protected tree for its lifetime. It does not
validate the contents of individual package transactions. Home directories,
temporary data, download staging and ordinary Windows application data keep
their existing access rules. File writes are rechecked even on descriptors
opened before release. Approved native LXE package work may launch Debian
cache builders with narrowly scoped access to their own generated files.

LXE Manager, the welcome offer, the Store and the CLI use the shared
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
setup. See [the LXE welcome test](../tests/compat/lxe_welcome.md) for a
fresh online installation through the original prompt.
