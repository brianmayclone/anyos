# wpa_core

**wpa_core** is a pure-Rust Wi-Fi supplicant for WPA/WPA2/WPA3-Personal
and Wi-Fi Enhanced Open (OWE). It follows upstream Fuchsia releases,
supports `no_std` with `alloc` and uses only Rust-native dependencies.

**This crate is experimental.** Treat it as unaudited.

## Using wpa_core

The application/device platform handles access point scanning/association and
packet encryption/transmission after installing keys. `wpa_core` runs the
authentication and key exchanges and indicates when the link is ready.

Start with the [WPA2 walkthrough](INTEGRATION.md). It shows how to prepare
an association, handle driver requests and decide when to allow traffic.
The guide also covers [roaming](INTEGRATION.md#roaming),
[protected management frames](INTEGRATION.md#protected-management-frames),
[WPA3 authentication](INTEGRATION.md#wpa3-authentication) and
[Enhanced Open](INTEGRATION.md#enhanced-open-owe).

## Supported configurations

| Cargo feature | Security mode | Data cipher |
| --- | --- | --- |
| Default | WPA or WPA2 with a pre-shared key (PSK) | CCMP-128 or TKIP |
| `pmf` | WPA2 with PSK or PSK-SHA256 and required PMF | CCMP-128 |
| `wpa3` | WPA3 with SAE group 19 and required PMF | CCMP-128 |
| `owe` | Enhanced Open with OWE group 19 and required PMF | CCMP-128 |

Choose one mode per connection. There is no automatic fallback on transition
networks. WPA1 and TKIP are available for legacy compatibility.

**PMF, WPA3 and OWE have synthetic test coverage only.** All three
still need hardware testing and require a driver that enforces
management frame protection. `wpa3` and `owe` each enable `pmf` and
require a 32-bit or 64-bit target for P-256.

OWE encrypts the wireless link without a password. It does not
[authenticate the access point](https://www.rfc-editor.org/rfc/rfc8110.html#section-7).

The client supports ordinary reassociation. With `wpa3`, a driver can
[supply a cached SAE key](INTEGRATION.md#driver-managed-sae-and-pmksa-caching)
that it owns.

## Out of scope

802.11r fast transition, Enterprise authentication and AP service remain
outside the current client port.

## Build and verify

Build and test the default configuration from the project root. Cargo uses
the dependencies in `Cargo.lock`. No Fuchsia checkout is required.

```sh
cargo fetch --locked
cargo build --release --locked --lib
cargo test --workspace --locked
```

## Optional features, resource limits and packaging

These additional checks use rustfmt and Clippy.

```sh
cargo test --workspace --locked --features pmf
cargo test --workspace --locked --features wpa3
cargo test --workspace --locked --features owe
cargo test --workspace --locked --all-features
cargo test --workspace --release --locked --all-features
cargo test --release --locked --all-features --test resources -- --nocapture
cargo fmt --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
cargo tree --locked -e normal,features
cargo package --locked --list
WPA_CORE_MUTATIONS=50000 cargo test --release --locked --all-features \
    --test host -- malformed::seeded_mutations --exact --nocapture
```

`tests/vectors.txt` is generated from this project's own deterministic
inputs and distributed under BSD-2-Clause. To verify it independently, use
`python3 tools/vectors.py`.

## Portable diagnostics

The source checkout includes `wpa_core_diagnostics`, an unpublished
`no_std` crate for [testing a target without a radio](INTEGRATION.md#portable-diagnostics).
The workspace tests run each case twice. The 12 default cases grow to 14
with `pmf`, 15 with `owe`, 16 with `wpa3` and 17 with all features.
Keep fixed nonces and synthetic credentials off real networks.

## Releases

**wpa_core follows upstream Fuchsia releases.** The current baseline is
[Fuchsia f33](UPSTREAM.md), with documented backports. The crate uses the
same [BSD-2-Clause license](LICENSE). See [PORTING.md](PORTING.md) for the
source layout and the release update procedure.
