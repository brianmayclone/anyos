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
| -21 | the authority revoked it | no |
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

Only the dialog can add exceptions and authorities. Settings lists and removes
them. The assistant cannot operate the dialog. The kernel recognizes both by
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

A user can add authorities, for example that of a company, in Settings >
Certificates or by opening a `.crt`, `.cer`, `.der` or `.pem` file in Finder.
Settings only starts `/System/certdialog` with the path. The dialog reads the
file itself with `libtls::authority`, shows the name, validity and fingerprint
and stores exactly that with `Keyring::add_authority`. They count for all programs of this user,
but only after the list of the system did not help.

## Missing and revoked certificates

The service `certd` loads the files that a check needs and keeps them in
`/System/var/certificates` for everybody. The addresses are in the certificates.

- If a server leaves out a certificate of its chain, libtls gets it, up to three
  in a row. It waits six seconds at most.
- For each certificate of the chain libtls gets the list of revoked ones and
  waits 2.5 seconds. `certd` goes on loading, so the next connection finds the
  list. If there is none, the connection goes on. A list counts for twelve
  hours. If no newer one can be loaded, the old one stays in use.

`certd` speaks HTTP only with public addresses on port 80. Anybody can ask it
who may use the network. What it stores is not trusted: libtls checks the
signature of every file.

## Limits

- Authorities that offer no list of revoked certificates, only OCSP, are not asked.
- Windows programs do not see own authorities, exceptions and revoked
  certificates yet. `libtls::check_server` is there for them.
- Keys below 2048 bits RSA and signatures with SHA-1 are refused.
