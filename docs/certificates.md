# Certificates of servers

Every program that uses `libs/libtls` checks who it talks to: Surf, anyMail,
wget, [curl](curl.md), Git, Node, the App Store, System Update and everything on `libhttp`.
`libtls::connect` succeeds only if the server

1. proves that it holds the key of its certificate, in TLS 1.2 and 1.3,
2. has a certificate that leads to a known authority,
3. which is valid today and
4. names the server that was asked for.

Windows programs get the same answer, see [below](#windows-programs). Linux and
Android programs bring their own check.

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

## Windows programs

WinHTTP, WinINet, `Windows.Web.Http`, Schannel, `CertGetCertificateChain` and the
TLS policy of `CertVerifyCertificateChainPolicy` all ask `libtls::check_server`,
so exceptions, own authorities and revoked certificates count for them, too.
The check does not run inside of the Windows program: its native helper
(`libs/libwxecore/src/http_certificate.rs`) answers through a pipe. Without an
answer the server is refused. BearSSL still proves that the server owns its key.

| Code | WinHTTP callback | WinINet | Schannel | Chain and policy |
| --- | --- | --- | --- | --- |
| -16, -17 | `CERT_DATE_INVALID` | 12037 | `SEC_E_CERT_EXPIRED` | `CERT_E_EXPIRED` |
| -18 | `CERT_CN_INVALID` | 12038 | `SEC_E_WRONG_PRINCIPAL` | `CERT_E_CN_NO_MATCH` |
| -19, -20 | `INVALID_CA` | 12045 | `SEC_E_UNTRUSTED_ROOT` | `CERT_E_UNTRUSTEDROOT` |
| -21 | `CERT_REVOKED` | 12170 | `CRYPT_E_REVOKED` | `CERT_E_REVOKED` |
| other | `INVALID_CERT` | 12169 | `SEC_E_CERT_UNKNOWN` | `CERT_E_CHAINING` |

- A chain is built before the program names a server. A certificate for another
  server is therefore an error of the policy, not of the chain.
- A program that asks for revocation gets an error if there is no signed list.
  It can allow that with the usual flags.
- A chain for another day than today uses the list of the build, without
  exceptions and own authorities.
- A program that judges certificates itself can do so, as in Windows.

`tests/compat/windows_server_certificates.c` compares these ways.

Windows programs trust one more authority than all others: "Microsoft Root
Certificate Authority 2011". Servers that deliver Windows software use it, for
example for WebView2. It is part of Windows, but not of Mozilla's list. Only the
native helper of WXE switches it on for its own process
(`libs/libtls/src/windows_root.rs`), a Windows program cannot change that. The
lists of anyOS and of Linux, Mac and Android programs stay as they were: unless
you or a program added this authority there yourself, they do not trust it.
Dates, names and revoked certificates count as for any other authority. The store `ROOT` contains
the certificate, and Settings > Certificates names it. It cannot be switched off
yet. A chain for another day than today does not use it.

## Mac programs

`SecTrustEvaluateWithError` and its older forms in the framework `Security` ask
`libtls::check_server` (`system/mxe/runtime/src/sys/certificates.rs`). Programs
written in Go check every server this way. It runs inside of the Mac program with
the list of the build, so these things do not count there yet: exceptions, own
authorities, and lists of revoked certificates. A server that needs one of the
first two is refused. A date other than today and authorities that the program
brings along are refused, too. Browsers and `NSURLSession` bring their own check.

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
- Keys below 2048 bits RSA and signatures with SHA-1 are refused.
