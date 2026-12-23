# Porting wpa_core

The [release pin and backports](UPSTREAM.md) apply to the Rust sources in
`src/connectivity/wlan/lib/`. Paths in the table are relative to that directory.
The portable crate wires the subtrees together with `#[path]` in `src/lib.rs`,
`src/ie.rs` and `src/driver.rs`. It needs no Fuchsia build tools or checkout.

## Source and API map

| Fuchsia module | Public entry points and local changes |
| --- | --- |
| `common/rust/src/ie/{rsn,wpa}/`, `sme/src/client/protection.rs` | `SecurityContext::authenticator_supplicant_protection` produces the AP and station `ProtectionInfo` values. Each suite list holds up to 16 entries. |
| `rsn/src/lib.rs`, `rsn/src/rsna/mod.rs`, `rsn/src/key/exchange/handshake/fourway/mod.rs` | `Mode::validate_ap` and the [association adapter](src/association.rs) share the RSNE subset and suite checks. The four-way configuration retains `NegotiatedProtection` and the exact [AP elements](src/ie.rs) for comparison in message 3. |
| `common/rust/src/ie/{fields,parse}.rs` | `parse_rsnxe` reads the extension body. [src/ie.rs](src/ie.rs) validates both lengths and uses the H2E bit to select the SAE method. `Mode::station_ies` includes the station RSNXE only for H2E. |
| `rsn/src/auth/psk.rs`, `rsn/src/key/pmk.rs` | `Pmk::new`, `derive`, `derive_while` and `for_ssid` import, derive and bind a 32-byte PSK. Passphrases use printable ASCII. |
| `fcg-crypto/src/{ecc,fcg,hmac_utils}.rs` | Group 19 uses RustCrypto P-256 and SHA-256. The SHA-256 KDF also serves PSK-SHA256. |
| `fcg-crypto/src/owe.rs`, `rsn/src/integrity/hmac_sha256.rs` | The group 19 client uses compact P-256 keys, HKDF-SHA-256 and a 16-byte HMAC-SHA-256 MIC. Only tests exercise the peer role. |
| `common/rust/src/ie/{id,reader,parse,owe_transition}.rs` | `IeSummaryIter` locates the response RSNE and Diffie-Hellman parameter. `OweTransition::parse` reads the partner BSS hint. |
| `rsn/src/auth/mod.rs` | `auth::Method` dispatches PSK, software SAE, driver SAE and OWE. `take_pmk` moves the key directly to `Ptksa::initialize`. The driver queue never holds a PMK. |
| `fcg-crypto/src/sae/`, `rsn/src/auth/mod.rs` | The [SAE adapter](src/sae.rs) maps `Sae` events to `on_sae_handshake_ind`, `on_sae_frame_rx` and `on_sae_timeout`. `SaeUpdates` holds at most two outgoing frames and one timer token. |
| `rsn/src/lib.rs`, `sme/src/client/state/mod.rs` | The [OWE adapter](src/owe.rs) uses `initiate_owe` and `on_owe_public_key_rx` on the pending PTKSA. A typed public key replaces the FIDL update. The DH element stays out of M2. |
| `rsn/src/rsna/esssa.rs`, `common/rust/src/ie/rsn/{pmkid,rsne}.rs` | With driver caching enabled, `Ptksa::initialize` uses `NegotiatedProtection::to_full_protection` to put the PMKID in the station RSNE before appending any RSNXE. `Association::station_ies` returns the complete elements. |
| `eapol/src/lib.rs`, `common/rust/src/{append,buffer_reader,buffer_writer,organization}.rs` | `Supplicant::receive` parses up to `MAX_EAPOL_LEN` bytes. RX borrows the declared body. Replies use fixed buffers. |
| `rsn/src/rsna/mod.rs`, `rsn/src/key/exchange/handshake/` | The client validates only AP messages. `NonceSource` supplies the SNonce. Four-way and group handshakes share the verified-frame types. `create_michael_mic_failure_report` signs TKIP reports. The driver adapter enforces the hold time. |
| `rsn/src/{prf.rs,integrity/,keywrap/,key_data/,key/}` | RustCrypto replaces native crypto. MIC verification precedes unwrap and exact comparison of the AP elements. `src/install.rs` exposes `InstallKey` with TKIP MIC keys in station order. `key/igtk.rs` supplies `Igtk` for BIP-CMAC-128. |
| `rsn/src/lib.rs`, `rsn/src/rsna/esssa.rs` | `Supplicant::start`, `receive`, `pending`, `confirm`, `tick` and `cancel` in `src/driver.rs` adapt one ESS-SA to a monotonic clock and a single outstanding driver operation. `status` reports protocol progress and `ready` gates traffic. |
| `sme/src/client/state/mod.rs` | `begin_roam` and `confirm_roam` keep the SME's negotiated-protection and BSSID checks. `begin_driver_sae_roam` binds `on_pmk_available` to the target ID. `begin_owe_roam` and `confirm_owe_roam` bind the target's fresh key exchange to that ID. |

## Backporting a change

1. Set `CHECKOUT` to a Fuchsia checkout at the pin and `NEW` to the
   candidate revision. Compare the release change and the local edits
   using the same relative path in both repositories. For example, for
   the four-way handshake, run these commands from the crate root.

   ~~~sh
   python3 tools/check_upstream.py "$CHECKOUT"
   OLD=$(git -C "$CHECKOUT" rev-parse HEAD)
   file=src/connectivity/wlan/lib/rsn/src/key/exchange/handshake/fourway/supplicant.rs
   git -C "$CHECKOUT" diff --function-context "$OLD" "$NEW" -- "$file"
   git diff --no-index -- "$CHECKOUT/$file" "$file"
   ~~~

   The last command returns 1 when the files differ. Both comparisons are
   read-only. Matching paths help locate changes, but Fuchsia patches
   often touch omitted tests, platform code or behavior already backported.

   For a partial port, use the original function names to narrow the
   review. For example, these are the SME functions behind `begin_roam`
   and `confirm_roam`. Drop `--no-patch` to see the changes.

   ~~~sh
   state=src/connectivity/wlan/lib/sme/src/client/state/mod.rs
   git -C "$CHECKOUT" log --oneline --no-patch -L ":roam_internal:$state" \
       -L ":roam_handle_result:$state" "$OLD..$NEW"
   ~~~

   To preview a three-way merge for `$file`, compare the port, f33 and
   the candidate in that order. The following optional preview skips only
   standalone `result_large_err` allowances already removed in the port.
   Inspect the unfiltered diff above first. Even a clean merge can pull in
   platform dependencies through upstream tests.

   ~~~sh
   (
     set -eu
     tmp=$(mktemp -d)
     trap 'rm -f "$tmp/base" "$tmp/candidate" "$tmp/filtered" && rmdir "$tmp"' EXIT
     git -C "$CHECKOUT" show "$NEW:$file" > "$tmp/candidate"
     omit='/^[[:space:]]*#\[allow(clippy::result_large_err, reason = "[^"]*")\]$/d'
     sed "$omit" "$CHECKOUT/$file" > "$tmp/base"
     sed "$omit" "$tmp/candidate" > "$tmp/filtered"
     git merge-file -p --diff3 -L port -L base -L candidate "$file" "$tmp/base" "$tmp/filtered"
   )
   ~~~

   The preview writes the proposed source to stdout and returns a nonzero
   status for conflicts. It leaves both worktrees unchanged. Use
   `--zdiff3` in place of `--diff3` to trim matching lines from the
   edges of conflict blocks.

2. Check [the backports](UPSTREAM.md#backports)
   for overlap. Apply the relevant changes and their tests in place.
   Omit AP service, FIDL and other unused paths. Keep the local
   bounds and secret cleanup. Update the pin only when adopting a numbered
   release.
3. Preserve interoperability cases. M1 may carry unused MIC bytes. M3
   accepts a nonzero IV with 802.1X-2001 and 2004. WPA1 replies carry the
   negotiated key length. GTK slot zero is valid. Group rekeys install
   before the reply, while the initial M4 precedes installation. PMF adds a
   separately confirmed IGTK. Verify both SAE methods, PMKID matching, the
   driver caching flag in both states and the station RSNXE in H2E M2.
   For OWE, check both public keys, the PMKID and the group 19 MIC.
   SAE and OWE both use descriptor version 0 with different MIC algorithms.
   Check defaults and each feature separately to catch changes that
   accidentally couple PSK to the P-256 backend.

## Updating the release pin

Compare the ported paths, tests, `LICENSE` and `PATENTS` against the new
`releases/fNN` revision. Remove backport entries covered by the release
and keep their regression tests. Update `[package.metadata.fuchsia]` in
`Cargo.toml`, the README, the crate docs and [UPSTREAM.md](UPSTREAM.md)
together. Run `python3 tools/check_upstream.py "$CHECKOUT"` against the
new checkout to verify the revision, release branch, sources and notices.

## Verification

Parser, PRF, key hierarchy, HMAC and unwrap examples live beside the ported
functions. The Fuchsia authenticator and SME test infrastructure are omitted.
The public tests in `tests/cases/protocol.rs` cover replay, nonce, IV and
key identity cases. `lifecycle.rs` covers confirmations, retries and Michael
reports. `malformed.rs` covers parser limits and mutations. `roaming.rs`
covers handoffs. `pmf.rs` tests management key delivery, rotation and
history. `wpa3.rs` covers both SAE methods through EAPOL and roaming.
`owe.rs` adapts the SME connection cases and verifies the request, response,
key exchange, rekey and roam against independent Python ECDH and HKDF fixtures.
`tests/resources.rs` checks the allocation contract.

The f33 RSNE subset and authentication tests live beside their respective
modules. `sae_handles_current_timeouts` uses the real state machine with a
deterministic test nonce source. The driver tests in `wpa3.rs` adapt the
SME's connecting and roaming events to the public API and compare complete
signed frames with independent fixtures. A compile-fail example also checks
that software SAE cannot be started on a `DriverSae` request.

Run `cargo test --workspace --locked --all-features` in debug and release,
then follow the [verification commands](README.md#build-and-verify).
The portable diagnostics use the same synthetic fixtures.
