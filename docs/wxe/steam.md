# Testing the Steam bootstrapper on WXE

Use the [shared anyOS baseline](../compat-vms.md) and a private online
overlay. Keep installers, packages, screenshots, logs and credentials out
of version control. The goal of [#1175](https://github.com/brianmayclone/anyos/issues/1175)
is an interactive sign-in window. Stop there without submitting credentials.

## Reproduction

1. Download the Windows installer from [Steam](https://store.steampowered.com/about/).
   Record its SHA-256 and the baseline commit. The installer used for this
   run had SHA-256 `7d3654531c32d941b8cae81c4137fc542172bfa9635f169cb392f245a0a12bcb`.
2. Inject that file into the overlay at `/System/bin/steamsetup.exe`.
   Boot with network access. Run `wxe setup` followed by
   `wxe run /system/bin/steamsetup.exe`.
3. Check the welcome text, Steam bitmap, controls and keyboard focus.
   Choose a language, verify only that radio button is checked and check
   the folder page. Use the default destination, install and keep
   **Run Steam** checked. Click **Finish**.
4. Save screenshots of each page, progress dialog and any error. Record
   the last updater phase from the guest log before dismissing an error.
   Check the button states, progress bar fill, clipping and focus after
   switching windows. A successful setup exit alone covers the installer.
5. For a retry, boot a new private overlay over the stopped test snapshot.
   Run `wxe run -- /system/var/wxe/drive_c/program files/steam/steam.exe`.
   Record whether a pending update was reused. Client versions and sizes
   change over time.

## Interpreting the offline dialog

In the tested build, two independent errors produced the same message.

| Last successful stage | What to check | Regression |
|---|---|---|
| DNS, TCP and TLS peer chain delivery | Requested certificate policies and revocation status before HTTP begins | `windows_tls_chain.h`, `windows_tls_crl.py` |
| All bytes downloaded | Destination creation, cursor and last error on a seek before byte zero | `windows_i386.c` |
| Package extraction started | Availability of contiguous low address ranges in the PE32 process | `windows_heap32.c` |
| Installing the Win64 update | PE32 updater calling file replacement services | `windows_i386.c` |

For the online certificate probe, supply public DER certificates from
a verified connection, leaf first and then issuers. Set `WXE_CHECK_CRL=1`
when invoking `tests/compat/build-pe-root-store.sh` with the two output
paths, DNS name and DER files. Run both generated probes in the guest.
The expected exit code is zero. The separate host test
`python3 tests/compat/windows_tls_crl.py` generates temporary test credentials
and exercises valid, expired, future, damaged, scoped and revoked lists.
Unsupported or unavailable revocation data must fail verification.

## Win64 handoff

The reference run on baseline `06f15fd3c489` downloaded 241,937 KiB for
the first update and 256,681 KiB for the next. The updater replaced files
and launched a Win64 process. Verify the process type, completion of
installation verification and the first visible client window separately.
A message that a DLL failed to load also warrants checking the loader's
dependency diagnostics.

For local TCP and UDP coverage build both widths with
`bash tests/compat/build-pe-winsock32.sh net32.exe` and
`bash tests/compat/build-pe-winsock32.sh net64.exe x64`. Each should exit
with zero in the guest. The standard Win64 compatibility probe built by
`tests/compat/build-pe.sh` exercises provider lifetime and random output.
Its expected success exit is 37.

## Key storage boundary

Win64 WXE has no registered key storage provider. Provider enumeration
returns an empty list. Opening a provider fails and no key creation,
import, export or persistence is available. The [NCrypt APIs](https://learn.microsoft.com/en-us/windows/win32/api/ncrypt/nf-ncrypt-ncryptenumstorageproviders)
use a zero success status. The PE loader therefore rejects missing NCrypt
imports instead of binding a generic zero-returning fallback.

Run `bash tests/compat/build-pe-ncrypt.sh <output-directory>` and install
both generated files in the same guest directory. Running `keycheck.exe`
must return zero. The test verifies that the fixture DLL is present before
checking its rejection. The regular Win64 test also checks the provider
list, invalid parameters and untouched output buffers on invalid handles.
