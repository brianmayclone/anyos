# Certificates of servers

Every program that uses `libs/libtls` checks who it talks to: Surf, anyMail,
wget, Git, Node, the App Store, System Update and everything on `libhttp`.
`libtls::connect` succeeds only if the server

1. proves that it holds the key of its certificate, in TLS 1.2 and 1.3,
2. has a certificate that leads to a known authority,
3. which is valid today and
4. names the server that was asked for.

Windows programs use the same list of authorities through Schannel. Linux and
Android programs bring their own.

## Exceptions

| Code | Reason | Exception possible |
| --- | --- | --- |
| -16 | expired | yes |
| -17 | not valid yet, or the clock is wrong | yes |
| -18 | belongs to another server | yes |
| -19 | unknown authority, or a part of the chain is missing | yes |
| -20 | the server issued it itself | yes |
| -9 | the chain is wrong or damaged | no |
| -10 | the server could not prove its key | no |

`libtls::may_be_trusted(code)` tells whether to ask, `libtls::reason(code)` says
why. `libtls::ask(host)` opens the dialog of the system (`/System/certdialog`)
and waits for the answer, so call it from a worker and connect again after a
yes. `libhttp` does that itself, once for each server, if an app with windows
uses it. Programs in a terminal only print the reason.

An exception is for one user, one server name and exactly one certificate, for
an hour or for good. The keyring stores it encrypted. Settings > Certificates
shows and removes exceptions. If the server later shows another certificate,
the system asks again.

Only the dialog and Settings can add exceptions. The kernel recognizes both by
their protected files. It also accepts a request to the keyring only from the
thread that the request names, and only the process that asked can read the
answer (`kernel/src/ipc/pipe.rs`).

## Authorities

`/System/etc/ssl/roots.bin` is Mozilla's list. Programs also carry the list of
their build and use the newer one. `crond` starts `sysupdate roots` every hour,
which looks for a newer list once a day. It takes one only with the signature
of a release and never an older one.

To publish a new list:

```bash
cargo update -p webpki-roots
cd libs/libtls
cargo run --example roots --features host --target x86_64-unknown-linux-gnu \
    YYYYMMDD ../../sysroot/System/etc/ssl/roots.bin
scripts/sign-roots.sh DIRECTORY    # anyos-roots.bin and .sig
```

Both files belong to the assets of the latest release.

## Limits

- Own authorities cannot be added yet. Trust the single servers instead.
- Missing intermediate certificates are not fetched.
- Revoked certificates are not recognized.
- Keys below 2048 bits RSA and signatures with SHA-1 are refused.
