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

## Linux programs

Linux programs reach the keyring through the Secret Service interface. All of
them belong to the application `lxegui`, which separates them by name. See
`docs/lxe/cli.md`.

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
