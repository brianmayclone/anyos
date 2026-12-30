# Classic Windows packages in the Store

Run the library tests from a workspace that includes the Store dependency.

```sh
cargo +stable test -p libmsstore --lib --features host,installation --target x86_64-unknown-linux-gnu
```

The host suite covers installer selection, receipt parsing, competing catalog
entries, fixed arguments, cancellation and MSI cache verification. It never
launches WXE. Use a disposable copy of an ISO installation for the checks
below. Record the build, account role, package ID, source, version and full
digest. Keep the system prompt and final Store state in separate screenshots.
Do not include account details or credentials in reports.

## Install and reopen

1. Choose a classic EXE from WinGet, such as 7-Zip. Install it and check the
   actual version and launcher in the menu. Reopen the Store offline and
   check that Open starts the intended application.
2. Select the same product from another source, if available. Check that the
   first installation remains intact and no second setup starts.
3. For an MSI such as PuTTY, verify the launcher, WXE receipt and original
   cached package after a restart. Confirm the full SHA-256 digest matches
   the download. Check that an unrelated launcher in the same folder does
   not appear as a second installation of this product.

## Cancel and remove

1. Run each cancellation case on a fresh copy. Cancel the system prompt for
   an EXE requiring approval and check WXE status 1223. For a machine MSI
   the Windows Installer status should be 1602. Check for one Store attempt
   and no new receipt or staging folder. An unavailable authorization path
   (1925 or 740) is a separate error.
2. With an authorized installation, remove the product. Confirm that the
   launcher and corresponding registration are gone, then reopen the Store
   offline. A menu shortcut alone must never authorize an EXE uninstaller.
3. On a disposable copy only, change the cached MSI bytes. The Store should
   reject this installation as unverified and refuse removal by product code.

## Evidence boundaries

Only programs with matching local Store receipts are listed. A successful
setup exit without a matching launcher is inconclusive. The worker keeps
the verified installer in a unique, owner-only folder under the account's
`.msstore` directory until WXE returns. Another process of that same user
can still change files between verification and execution. Treat a full
progress bar, a launcher alone and a privileged technical run as separate
observations from a completed installation on a personal account.
