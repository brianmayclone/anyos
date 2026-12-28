# 2FAS Auth on AXE

[2FAS Auth 6.1.0](https://github.com/twofas/2fas-android/releases/tag/6.1.0) shows the codes for
signing in with a second factor. The Store downloads it from its publisher, because it is not in
the F-Droid catalog. AXE checks the pinned digest and the publisher before it installs it.

AXE is in alpha testing. Keep the recovery codes of your accounts in another place too.

## Try it

1. Search for **2FAS Auth** in the Android section of App Store, install it and choose **Open**.
2. Go through the first pages. Choose **I'll take the risk, no backup**: the backup needs
   Google Drive, which AXE does not have.
3. Choose **Pair new service** and **Enter the Secret Key manually**.

For tests use a public secret, such as `GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ` from RFC 6238.
The camera, the backup in Google Drive and unlocking by fingerprint were not tested.

## Where the accounts are

2FAS keeps its data like every other Android app, in a folder of its own that belongs to the user
and that other apps cannot see. The keys of Android's key store are files in the same folder. There
is no secure hardware behind them. Removing the app deletes everything.

## Accounts from the first versions of AXE

The first versions of AXE kept the data of 2FAS in one sealed file, `~/.axe-store/AXEStore2.dat`,
with its key in the keyring of anyOS. When 2FAS is opened for the first time after an update, AXE
opens the file (`bin/axe/src/store_import.rs`) and the app takes over the keys and files
(`Saved.java`). The sealed file and its key are deleted at the next start, once everything has
arrived. A transfer that is cut off begins again. If the sealed file cannot be opened, 2FAS does
not start and the file stays as it is.

`tests/axe/saved/pack.py` makes such an archive from the data of a test run.

## Test

```sh
python3 tests/compat/store_twofas.py --image build/anyos-uefi.img \
  --output build/axe/twofas-check --cold-restart
```

The test installs 2FAS in a guest with network access, adds an invented account, opens the app
again and looks for the line with the code, with `--cold-restart` also after a restart without a
network. The pictures stay in the output folder.

Track compatibility work in [issue #846](https://github.com/brianmayclone/anyos/issues/846).
