# System keyring

`keyringd` provides encrypted per-user, per-application secret storage. Clients
use `libkeyring`; applications never read the keyring files or master key.

## Security model

- The daemon resolves the caller's UID and immutable bundle/application ID from
  the kernel instead of accepting either value in the request. Child threads
  and forked processes inherit this identity; chosen thread names do not affect
  the namespace.
- Records use ChaCha20-Poly1305 with a fresh 96-bit nonce. UID, application and
  secret name are authenticated as additional data, so records cannot be moved
  between namespaces.
- The 256-bit master key is created from `random_strong` and stored below the
  root-only `/System/keyring` directory with mode `0600`.
- Failed authentication returns no plaintext and clears the temporary buffer.
- Secret names are metadata; secret values are never listed or logged.

This protects secrets from other unprivileged users and applications and makes
copied record files useless without the system master key. It does not claim
TPM-backed protection against an attacker who can read the complete system
volume as root. A future TPM or login-derived key can wrap the same master key
without changing the client API or record format.


## Client API

```rust
let mut keyring = libkeyring::Keyring::connect()?;
keyring.store("accounts/work/imap", b"secret")?;
let secret = keyring.load("accounts/work/imap")?;
keyring.delete("accounts/work/imap")?;
```

`Error::NotFound` means that there is no such record. `Error::Failed` means that
there is one that cannot be read, because the disk gave an error or the record
is damaged. A program must not take that for a missing one: it would write a new
record over the old one. Show that the password could not be read, and only store
again what the user typed. `delete` succeeds only if the record is gone.

`keyringd` makes a master key only where none was. If the file is there but
cannot be read, the service ends, because no record could ever be read with
another key. `tests/keyring/damaged.py` checks all this in a guest.

System settings applications may provision a root service secret with
`store_for(service, name, value)`. `keyringd` accepts this operation only when
the kernel-reported caller capability mask contains `SYSTEM`; ordinary clients
cannot select or cross application namespaces.

The service is started by `svc` from `/System/etc/svc/keyringd`.

## Lists

`names(prefix)` tells an application the names of its own records that begin
like this. Programs of other systems need it: their records are numbered, in a
folder for each program (`libs/libkeyring/src/records.rs`).

## Linux programs

Linux programs reach the keyring through the Secret Service interface. All of
them belong to the application `lxegui`, which separates them by name. See
`docs/lxe/cli.md`.

## Mac programs

The passwords that a Mac program keeps with `SecItemAdd` and the functions
before it are records of the application `mxe`, in a folder for each bundle in
`/Applications` (`libs/libkeyring/src/records.rs`, shared with `lxegui`).
`bin/mxe` asks the keyring for the program it has started itself, never for a
helper, and not if `MXE_ROOT` names other libraries. A program without a window,
one outside `/Applications` and one with other libraries keep their passwords
in memory until they end. The same holds for what a program keeps before it is
an application (`NSApplication`), and for its helpers.

A program hears that a password is missing only if all of its records could be
read. Otherwise it gets `errSecNotAvailable`, as it would make a new one, and the
next call tries again. After an error of a change the records are read again,
because the keyring may have made the change anyway. If the desktop does not
begin with a request in ten seconds, the program takes it back; once it has
begun, the program waits for the answer. A program reads its passwords once:
what a second instance changes meanwhile is seen after the next start.

`mxe-host` knows none of the `DYLD_` variables, so nobody can bring a library of
their own into an installed program with them.

`tests/compat/mxe_passwords.py` checks this in a guest with two accounts.

## anyMail migration

anyMail stores incoming and SMTP passwords and OAuth refresh tokens under its own application namespace.
When it finds an old plaintext confd value, it writes the value to the keyring,
reads it back, and only then replaces the plaintext with `keyring:v1`. New
credentials require successful keyring storage and readback. A failed
migration keeps the legacy confd account list available for a later retry.
Saving preferences while the keyring is unavailable preserves existing keyring
references. Reopen anyMail after the service recovers before editing those
accounts. JSON exports omit passwords and refresh tokens.

Run `python3 tests/anymail/migration.py --output build/mail-migration` in a
fresh directory to exercise both outages and the export in a disposable guest.

## anyMail mail keys

anyMail stores private mail keys under `mail/<id>` (`mail/sm-<fingerprint>` for S/MIME identities as PEM, `mail/pg-<fingerprint>` for OpenPGP secret keys with their passphrase). The 16 KiB value limit applies, so very large keys (e.g. RSA 4096 with many subkeys) may be refused on import. See `docs/anymail.md`.
