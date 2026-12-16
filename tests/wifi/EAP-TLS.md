# Offline EAP-TLS checks

The station client uses BearSSL with TLS 1.2, an explicit CA, a DNS server
name, and a client certificate and key. Supply a trusted Unix timestamp and
32 fresh bytes from a CSPRNG for each real association. The fixed client
entropy in these tests makes a single synthetic exchange reproducible.
The client never falls back to one-way TLS.

## Run on a Linux development host

The commands below assume a populated offline Cargo cache, a nightly Rust
toolchain with rust-src, clang, ar, cc, OpenSSL and libssl development headers.
The guest also requires a completed x86-64 anyOS build with its sysroot,
kernel, EFI loader, anyelf and mkimage, plus QEMU and OVMF. Run from the
repository root.

```sh
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
mkdir -p build/diagnose/eaptls
cargo test --release --locked --offline -p libwifi --features bearssl \
    --target-dir build/diagnose/eaptls/test --tests \
    >build/diagnose/eaptls/protocols.log 2>&1
python3 tests/wifi/guest_tls.py >build/diagnose/eaptls/guest-run.log 2>&1
```

The Python runner selects KVM when accessible. Use `--tcg` to force CPU
emulation. Pass `--qemu` to choose a KVM-capable binary or wrapper, and
`--ovmf` to override the firmware path. The default output directory is
`build/diagnose/eaptls/guest`. A successful run leaves nine PASS markers
and `GUEST_EAP_TLS_OK` in `serial.log`, plus `serial-eap-tls.png`.

## What runs

* The Linux integration tests generate temporary RSA and P-256 client
  identities, two unrelated CAs and a server certificate for radius.test.
  The independent OpenSSL peer exchanges only TLS records via pipes and
  memory BIOs. It requires a verified client certificate in the positive
  cases and computes the reference 64-byte exporter independently.
* The Python runner creates two isolated Cargo projects. The host recorder
  saves fresh RSA mutual TLS and server-only TLS flights in a private copy
  of the sysroot. The standalone anyOS test program reads those files at
  runtime. Only the disposable image contains the test fixtures. QEMU uses
  `-nic none` and a private monitor socket. Normal exit or a test failure
  removes the private sysroot, disk and one-use keys.
* The native client regenerates the ClientHello and CertificateVerify flight.
  The test checks their bytes against the recorded exchange, exercises EAP
  fragmentation in both directions, checks the 32-byte PMK after EAP-Success
  and compares the full 64-byte MSK with the OpenSSL exporter. It rejects a
  conflicting DNS name, unrelated CA, expired leaf, altered Finished and
  omitted client authentication. The test checks that failed or incomplete
  handshakes cannot export key material.

This checks the station protocol and native executable offline. It does
not exercise a radio driver, an access point, RADIUS transport, real time
synchronization or a production entropy provider.
