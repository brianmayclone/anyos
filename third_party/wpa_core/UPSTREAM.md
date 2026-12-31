# Fuchsia source and changes

`wpa_core` follows numbered Fuchsia releases. [Cargo.toml](Cargo.toml) pins
`releases/f33` at [`08effcaa9f747b896c2a78b44aa2c939e53297c9`](https://fuchsia.googlesource.com/fuchsia/+/08effcaa9f747b896c2a78b44aa2c939e53297c9/src/connectivity/wlan/lib/).

The port began with verbatim copies of selected Rust modules and tests from
Fuchsia’s WLAN stack. They were adapted in place under
[src/connectivity/wlan/lib](src/connectivity/wlan/lib), preserving upstream
paths and copyright notices. See the
[source and API map](PORTING.md#source-and-api-map).

Modifications and original code contributed to `wpa_core` are distributed
under the [BSD-2-Clause license](LICENSE). The accompanying
[PATENTS file](PATENTS) reproduces Google’s upstream patent grant, subject
to its original scope and conditions.

Unit tests retain IEEE and RFC examples from Fuchsia. The project generates
[its own BSD-2-Clause fixtures](tests/vectors.txt) from synthetic inputs
with [tools/vectors.py](tools/vectors.py).

## Local changes from f33

- **Scope.** The port covers WPA/WPA2/WPA3-Personal and OWE clients.
  AP service and Enterprise authentication are omitted.
- **Runtime.** The `no_std` + `alloc` adapter replaces FIDL with caller-driven
  events and explicit driver confirmations. It bounds queues and key histories.
- **Cryptography.** RustCrypto replaces BoringSSL and Mundane. The port uses
  `zeroize` for secrets and adds cancellable PSK derivation.
- **Keys and roaming.** The application owns reusable, SSID-bound PSKs. The
  supplicant wipes its PMK after accepting message 3 (M3). Each roam gets
  a new association ID and handshake.
- **Driver SAE.** f33 supports driver-supplied PMKIDs ([29818d5b689]).
  The [portable API](INTEGRATION.md#driver-managed-sae-and-pmksa-caching)
  accepts one PMK and PMKID per attempt. The driver owns the PMKSA cache.
- **Software SAE.** Passwords are limited to 1–63 bytes without identifiers.
  Anti-clogging tokens are limited to 254 bytes. Hash-to-element (H2E)
  commits use a token container.
- **OWE.** The client retains f33’s group 19 exchange and limits data
  ciphers to CCMP-128. It requires the OWE RSNE and a fresh public key in
  each response, rejects reflected keys and checks an optional M1 PMKID
  against [RFC 8110](https://www.rfc-editor.org/rfc/rfc8110.html#section-4.4).
  OWE PMKSA caching is omitted.
- **Protection.** The port adds WPA2 PSK-SHA256 (AKM 6), requires confirmation
  of management key installation and extends f33’s M3 check to the AP’s RSNXE.
- **Recovery.** Authentication has a six-second deadline. The first applicable
  TKIP Michael MIC failure triggers a 60-second hold across associations.

- **Driver RSNE (anyOS only).** `Association::adopt_station_rsne` makes
  message 2 repeat an RSNE that a driver built itself for the same suites.
- **Mixed WPA and WPA2 networks (anyOS only).** `Mode::Wpa2TkipGroup` accepts
  TKIP for group frames beside CCMP. Message 3 may repeat the WPA element of
  the AP next to its RSNE.
- **Drivers without hash-to-element (anyOS only).** `Sae::new_looping` uses
  hunting and pecking even if the AP offers both methods. A driver RSNE may
  also belong to a profile with protected management frames.
- **Passphrases (anyOS only).** WPA2 passphrases may be UTF-8, 8–63 bytes
  without control characters. IEEE 802.11 names ASCII only.

## Backports

| Change carried into the f33 port | Fuchsia commits |
| --- | --- |
| Keep the pending PTK and ANonce after an M3 with a bad MIC. | [f4a27ce7735] |
| Send signed TKIP Michael MIC failure reports and distinguish reported from ignored failures. | [a1aa892e05a], [500aa049525] |
| Check SAE commit scalar length and range before group arithmetic. | [7bf73f99761] |
| Return paired AP and station `ProtectionInfo` values from the SME. | [2a870544dd1] |
| Carry the station RSNXE through negotiation and include it in message 2 only for SAE H2E. | [94d0f7be9f7] |
| Reject TKIP for WPA3. | [48bd8255021] |
| Enforce the declared EAPOL body length and reject truncated key data elements. | [2efc3674ed1], [637cafb9e48] |

Two local safeguards match later Fuchsia fixes. The port discards pending
EAPOL work on reset ([d491cfed079]) and clears the OCVC bit in the station
RSNE ([0cf3fa0457a]).

[29818d5b689]: https://fuchsia.googlesource.com/fuchsia/+/29818d5b6894617b44f340deda643fa4afe7437a
[f4a27ce7735]: https://fuchsia.googlesource.com/fuchsia/+/f4a27ce7735a88a8c0af14f36b64dd4bc7515145
[a1aa892e05a]: https://fuchsia.googlesource.com/fuchsia/+/a1aa892e05abf9392ea2767f4cbe81fcbf51cc60
[500aa049525]: https://fuchsia.googlesource.com/fuchsia/+/500aa049525d25b2e170ffe472e5e22d3c4b7518
[7bf73f99761]: https://fuchsia.googlesource.com/fuchsia/+/7bf73f99761d608ceef5d86e78135f65f5a6e000
[2a870544dd1]: https://fuchsia.googlesource.com/fuchsia/+/2a870544dd1dbfc74172628e1790b23c1dc90134
[94d0f7be9f7]: https://fuchsia.googlesource.com/fuchsia/+/94d0f7be9f7926c1de96d9f9f9b43ed78ad61679
[48bd8255021]: https://fuchsia.googlesource.com/fuchsia/+/48bd8255021c9809763049b190991936c712f2d5
[2efc3674ed1]: https://fuchsia.googlesource.com/fuchsia/+/2efc3674ed157bfed1f89e5a90ef48b2f6f7d1cf
[637cafb9e48]: https://fuchsia.googlesource.com/fuchsia/+/637cafb9e4877931192f1dc745e0b8d838648282
[d491cfed079]: https://fuchsia.googlesource.com/fuchsia/+/d491cfed079ee6ec941a638b3eb7715eed5de990
[0cf3fa0457a]: https://fuchsia.googlesource.com/fuchsia/+/0cf3fa0457a23559cd750a4803fcefbcff509e23
