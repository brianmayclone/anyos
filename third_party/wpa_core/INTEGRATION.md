# Integrating wpa_core

Follow the five steps below for WPA2-Personal with CCMP-128.
For [WPA3](#wpa3-authentication), replace step 2 with SAE authentication.
For [Enhanced Open](#enhanced-open-owe), replace steps 2 and 3 with OWE.
All [supported modes](#choosing-a-mode) use the same event loop after
association.

For an existing integration, see [recovery](#disconnect-and-recover),
[roaming](#roaming) and [timing and resource limits](#timing-and-resource-limits).

## Set up the station

Add `wpa_core` to your application's `Cargo.toml`.

```toml
[dependencies]
wpa_core = "33.0.0"
```

Your platform owns the radio, packet protection and key installation.
Give one event loop exclusive access to the supplicant.

1. Initialize the platform allocator. The crate uses `no_std` with `alloc`.
2. Implement `NonceSource` with a cryptographically secure random number
   generator. Fill all 32 bytes with fresh randomness or return `EntropyError`.
3. Create one supplicant with `Supplicant::new(source)`. It takes ownership
   of the source and returns `Error::Allocation` if it cannot reserve the
   receive queue.

Keep the same supplicant and monotonic clock across reconnects. Pass time
as `u64` milliseconds. This keeps event IDs distinct and preserves TKIP holds.

## Connect with WPA2

### 1. Read the access point's security settings

Select an access point (AP) from the scan results. Save its MAC address
(BSSID) and the exact SSID bytes. Reject duplicate or truncated security
information elements (IEs).

The four-way handshake uses two sets of security elements.

| Source | How to use it |
| --- | --- |
| AP scan result | Save the complete RSN element (RSNE) and any RSN extension (RSNXE), including ID and length bytes. The core checks message 3 against both, including whether the RSNXE was present. |
| `mode.station_ies()` | Send these station IEs in the association request. The core sends the same bytes in message 2. |

### 2. Prepare the association

Use distinct, nonzero unicast addresses, a 1–32 byte SSID and an 8–63 byte
printable ASCII passphrase. This helper checks the AP before deriving the
pairwise master key (PMK). It returns the station IEs and an `Association`
to keep until the driver connects.

```rust
use wpa_core::{Association, Cipher, ConfigError, Mode, Pmk};

fn prepare_wpa2(
    station: [u8; 6],
    bssid: [u8; 6],
    ssid: &[u8],
    passphrase: &[u8],
    ap_rsne: &[u8],
    ap_rsnxe: Option<&[u8]>,
) -> Result<(&'static [u8], Association), ConfigError> {
    let mode = Mode::Wpa2(Cipher::Ccmp128);
    mode.validate_ap(ap_rsne, ap_rsnxe)?;
    let pmk = Pmk::derive(passphrase, ssid)?;
    let config = Association::new(mode, station, bssid, pmk, ap_rsne, ap_rsnxe)?;
    Ok((mode.station_ies(), config))
}
```

- For cancellation, use `Pmk::derive_while`. Its callback runs every
  64 PBKDF2 rounds. Return `false` to stop.
- For a 32-byte pre-shared key (PSK), use `Pmk::new(key).for_ssid(ssid)?`.
- For repeated connections, [keep the PMK in the network profile](#roaming).

### 3. Wait for the radio to associate

Unpack the result of `prepare_wpa2` as `(station_ies, config)`. Ask the
driver to associate with the selected BSSID using `station_ies`. Block
ordinary traffic, but allow EAPOL handshake frames.

**Once the radio confirms association with that BSSID**, call
`supplicant.start(config, now_ms)`. If the radio fails to associate,
discard `config` and leave traffic blocked.

Tag incoming frames and disconnect events with the returned `AssociationId`.
Keep the original ID on delayed events, even across reconnects.

### 4. Process events and complete driver actions

After each event, check `pending()` for work and `ready()` for permission
to pass data. Keep doing this after the initial handshake so the AP can
rotate keys. Handle [recovery errors](#disconnect-and-recover) immediately.

| Event | What to do |
| --- | --- |
| EAPOL frame | Verify the link header and sender. Strip the link header and call `receive(id, eapol, now_ms)` with the full EAPOL packet. |
| Timer | Call `tick(now_ms)` regularly, even while waiting for the driver. It handles retries and deadlines. |
| Driver completion | Call `confirm(action_id, result, now_ms)`. This can release queued frames and produce another action immediately. |
| Link loss or cancellation | [Disconnect and clear the keys](#disconnect-and-recover). |

On success, `receive` returns a `Disposition` of `Accepted`, `Queued` or
`Discarded`. You can release the packet in each case. The core processes
queued packets automatically.

`pending()` returns `Some((action_id, action))` or `None`. Submit each
action once. Until you confirm its `ActionId`, repeated calls return the
same borrowed request. **Confirm each action in under one second.**

| Action | When to report `Submission::Submitted` |
| --- | --- |
| `Action::Transmit(packet)` | The driver has submitted the EAPOL packet. Queuing it locally is too early. No over-air acknowledgment is required. |
| `Action::Install(key)` | The driver has installed the [data key](#key-installation-and-replay) and finished synchronizing. |
| `Action::InstallIgtk(key)` with `pmf` | The driver has installed the management key and initial packet number and is enforcing [PMF](#protected-management-frames). |

Another dependency can enable features that add variants to `Action`,
`Mode` and `Failure`. Include a wildcard arm when matching these enums.
Report `Submission::Failed` for failed or unsupported actions, reject
unsupported modes and [clear the link](#disconnect-and-recover) for every
failure, including ones you don't recognize.

A **synchronous driver** can use this loop after each event. Read the
clock after each operation so its duration counts toward the deadline.

```rust
use wpa_core::{Action, Error, NonceSource, Submission, Supplicant};

fn submit_pending(
    supplicant: &mut Supplicant<impl NonceSource>,
    mut submit: impl FnMut(Action<'_>) -> Submission,
    mut now_ms: impl FnMut() -> u64,
) -> Result<(), Error> {
    while let Some((action_id, action)) = supplicant.pending() {
        let result = submit(action);
        supplicant.confirm(action_id, result, now_ms())?;
    }
    Ok(())
}
```

For an **asynchronous driver**, keep the `ActionId` and copy any bytes the
driver needs before releasing the borrow. Continue handling receive and
timer events while waiting for completion. Wipe the copies on completion
or cancellation.

### 5. Allow ordinary traffic

**Open the data path only while the radio is associated and
`supplicant.ready()` is true.** `Status::Established` can appear while
the driver still has keys to install. An empty action queue can also mean
the core is waiting for another frame.

For example, a successful WPA2 exchange without PMF proceeds in this order.

| AP sends | Driver actions, each confirmed in order | Data allowed |
| --- | --- | --- |
| Message 1 (M1) | Send message 2 (M2) | No |
| Message 3 (M3) | Send message 4 (M4), install the pairwise key, then install the group key | Once `ready()` is true |
| Later group key change | Install the changed key, then send the reply | Pause until `ready()` is true again |

With PMF, install the management key after the group key. WPA1 delivers
its first group key in a separate exchange. As with later group key changes,
install it before sending the reply. Always follow the order from `pending()`.

## Disconnect and recover

**Driver cleanup** means blocking ordinary traffic, cancelling outstanding
work, clearing driver keys and disconnecting. Keep the same supplicant
for the next attempt.

| Event or result | Next step |
| --- | --- |
| Link loss or cancellation | Block traffic, call `cancel(id)` for the active association and finish driver cleanup. |
| `Error::Recovery(reason)` from any call | Perform driver cleanup immediately. The core has already discarded the association. Skip `cancel`. |
| `Error::StaleEvent` | Ignore the old event. Leave the current connection alone. IDs belong to one supplicant instance. |
| `Error::HoldUntil(until)` | Wait until the indicated time on the same millisecond clock before connecting again. |

Report local TKIP Michael MIC failures with `michael_mic_failure(id, kind, now_ms)`.
An applicable failure blocks traffic and queues a signed report. Submit and
confirm the report as usual. Even a successful report leads to recovery.
Honor the 60-second hold from `hold_until_ms()`. Cancellation, timeouts and
errors preserve it. Further applicable failures extend it.

## Roaming

For Enhanced Open, use the [OWE handoff](#roaming-with-owe) below.

For PSK networks, keep the derived or SSID-bound `Pmk` in the profile.
Pass `pmk.for_ssid(ssid)?` to `Association::new` for each connection,
including the first. This gives the association its own copy after checking
the exact SSID bytes. Drop the profile key when credentials change.
Each AP still completes a fresh handshake.

1. While the current link is ready, build a new `Association` from the
   target AP's own elements. The BSSID must change. Keep the SSID, station
   address, mode and negotiated protection the same. For WPA3, keep the
   same password element method. Run SAE with the target or use its own
   [driver-managed key](#driver-managed-sae-and-pmksa-caching).
2. Call `begin_roam(id, target, now_ms)` **before** requesting reassociation.
   `Error::NotReady` and `Error::InvalidRoamTarget` leave the old link
   intact. `Error::Recovery` requires [driver cleanup](#disconnect-and-recover).
3. If `begin_roam` returns a new ID, block ordinary traffic, clear the old
   driver keys and request reassociation. The old ID is invalid. Use the
   new ID only for the target. Keep calling `tick` and pass early EAPOL
   frames from the target to `receive`.
4. When the radio connects, call `confirm_roam(new_id, actual_bssid, now_ms)`
   with the BSSID reported by the driver. Check `pending()` immediately and
   wait for `ready()`. If the radio fails to reassociate, cancel the new ID
   and clear the link. Returning to the old AP requires a fresh association.

## Choosing a mode

Choose one mode per connection. Pairwise and group data ciphers must match.
There is no automatic fallback, including on WPA2/WPA3 transition networks.

| Cargo feature | Mode | AP elements |
| --- | --- | --- |
| Default | `Mode::Wpa2(Cipher::Ccmp128)` or `Mode::Wpa2(Cipher::Tkip)` | RSNE and optional RSNXE |
| Default | `Mode::Wpa1(Cipher::Ccmp128)` or `Mode::Wpa1(Cipher::Tkip)` | WPA IE only, pass `None` for the RSNXE |
| `pmf` | `Mode::Wpa2Pmf` (PSK) or `Mode::Wpa2PmfSha256` (PSK-SHA256) | RSNE and optional RSNXE |
| `wpa3` | `Mode::Wpa3(PweMethod::Loop)` or `Mode::Wpa3(PweMethod::Direct)`, selected by `Sae::new` or `DriverSae::new` | RSNE and optional RSNXE |
| `owe` | `Mode::Owe`, prepared by `Owe::new` | RSNE and optional RSNXE |

For PSK, use the selected mode and AP elements in
[step 2](#2-prepare-the-association). For WPA3, obtain the `Association`
from [SAE](#wpa3-authentication). For Enhanced Open, obtain it from
the [OWE association response](#enhanced-open-owe). Neither accepts a raw PSK.

## Protected management frames

Enable `pmf` for WPA2 with required protected management frames (PMF).
Both `wpa3` and `owe` include `pmf`. These three experimental features use
CCMP-128 and have only been tested with synthetic peers.

When `mode.requires_pmf()` is true, your driver must protect robust unicast
management frames, apply BIP-CMAC-128 and replay checks to group management
frames, and handle SA Query. The platform handles all management traffic
after association.

The AP must advertise PMF capability. A WPA3-only or OWE AP must also set
the PMF Required bit. This includes the OWE side of a transition network.
An AP advertising both PSK and SAE may omit that bit. The station still
requires PMF. BIP-CMAC-128 must be advertised or implied by the RSNE default.

For `Action::InstallIgtk(key)`, install the 16 bytes from `key.bytes()` in
`key.key_id` (4 or 5). Set the initial integrity packet number (IPN) from
`key.ipn`, six bytes in wire order. Confirm only after synchronization
and activation of management frame protection.

## WPA3 authentication

Add `features = ["wpa3"]` to the dependency entry on a 32-bit or 64-bit
target with [PMF support](#protected-management-frames).
WPA3 uses Simultaneous Authentication of Equals (SAE) before association.
The crate supports group 19 (P-256) without password identifiers.
If the driver performs SAE, skip to [driver-managed SAE](#driver-managed-sae-and-pmksa-caching).

### Run SAE in wpa_core

Call `Sae::new(station, bssid, ssid, password, ap_rsne, ap_rsnxe, &mut rng)`
with a 1–32 byte SSID and a 1–63 byte password. Give SAE its own handle
to a `NonceSource` that supplies independent random values. The core selects
hash-to-element (`Direct`) when advertised, otherwise hunting and pecking
(`Loop`).

Call `sae.initiate_sae()` for the first `SaeUpdates`. Repeat the following
steps for every update, including those from `handle_frame` and `handle_timeout`.

1. **Send frames.** Send `updates.frames()` in order as 802.11 authentication
   frames with algorithm 3. Encode `seq` and `status_code` as little-endian
   16-bit fields, then append `body()`.
2. **Update the timer.** A new `updates.timeout` token replaces the timer.
   An unchanged token keeps its original deadline. `None` cancels the timer.
   Use `token.kind()` to choose the retransmission or key expiration interval.
   Your platform sets both intervals and an overall SAE deadline.
3. **Check `updates.status`.** While `Authenticating`, wait for the next
   peer frame or timer. On `Rejected`, discard the exchange and cancel
   the timer. Do the same on transmission failure, cancellation, a change
   of peer or expiry of the overall deadline.

| Input | How to obtain the next update |
| --- | --- |
| Peer frame | Check the MAC header, addresses and algorithm. Decode the sequence and status. Pass the remaining bytes as `body` in `sae.handle_frame(peer, AuthFrameRx { seq, status_code, body })`. |
| Timer fires | Call `sae.handle_timeout(token)` with the token that armed the timer. |

On `SaeStatus::Accepted`, get the station IEs from `sae.mode().station_ies()`.
These include the RSNXE for hash-to-element. Call `sae.take_association()`
once and cancel the timer. With `Some(config)`, [continue at step 3](#3-wait-for-the-radio-to-associate)
or use `config` with `begin_roam`. With `None`, restart SAE.

### Driver-managed SAE and PMKSA caching

Use this path when a trusted driver or firmware performs SAE or selects a
cached pairwise master key security association (PMKSA). The driver owns
the cache. It must check the station, BSSID, SSID, credential, SAE method
and lifetime of the entry. On a miss, perform SAE with the target.
Never reuse a key from a different peer or a cancelled request.

Choose `caching` based on whether the driver sends a PMK identifier (PMKID)
**on the air**. Message 2 must carry the same station security elements as
the association request.

| Driver behavior | Setting | Station elements to give the driver |
| --- | --- | --- |
| Omits the PMKID | `PmksaCaching::Disabled` (default) | `request.mode().station_ies()` before the callback or `config.station_ies()` afterward |
| Accepts a complete request including the PMKID | `PmksaCaching::Enabled` | `config.station_ies()` after the callback |
| Appends the PMKID itself | `PmksaCaching::Enabled` | `request.mode().station_ies()` before the callback |

1. Create `request` with `DriverSae::new(station, bssid, ssid, ap_rsne, ap_rsnxe, caching)?`.
   Keep it with the matching driver operation. Check `request.mode()` against
   the driver's SAE method. If the firmware needs the base elements now,
   give it the bytes listed above.
2. When the driver supplies the 32-byte PMK and 16-byte PMKID, call
   `let config = request.on_pmk_available(&pmk, &pmkid);` once. This consumes
   the request. Wipe temporary key buffers. On failure, timeout or
   cancellation, drop the request and ignore late callbacks.
3. Use `config.station_ies()` as the expected final bytes. With caching
   enabled, the RSNE carries one PMKID after the capabilities and leaves
   the default management cipher implicit. The H2E extension follows the
   RSNE. If the firmware sends different elements, abort the attempt.
4. After the radio confirms the selected BSSID,
   [start the supplicant](#3-wait-for-the-radio-to-associate). With either
   setting, the core checks the PMKID in message 1 when present. A cached
   PMK still requires the full four-way handshake and key installation.

The core does not export software SAE keys, store entries across attempts
or enable PMKSA caching for PSK modes.

**Roaming with a driver key** follows the [normal handoff](#roaming) when
the PMK is already available. If firmware reports it during reassociation,
call `begin_driver_sae_roam(id, request, now_ms)` in place of `begin_roam`.
Use the returned ID for `on_pmk_available(new_id, &pmk, &pmkid, now_ms)`
before `confirm_roam`. The callback returns the expected on-air elements.
The core discards EAPOL before the key arrives, then queues eligible frames
until confirmation. An early `confirm_roam` returns `Error::NotReady`.
Keep polling `tick` throughout. The same six-second deadline covers all steps.

## Enhanced Open (OWE)

Add `features = ["owe"]` on a 32-bit or 64-bit target with
[PMF support](#protected-management-frames). You can enable this feature
independently of `wpa3`. Opportunistic Wireless Encryption (OWE) protects
the wireless link against passive listening. It uses no password and
[does not authenticate the AP](https://www.rfc-editor.org/rfc/rfc8110.html#section-7).

On a transition network, `OweTransition::parse(ie)` accepts one complete
vendor IE, including ID and length. Treat the partner BSSID, SSID and
optional operating class and channel as scan hints. Check the OWE AP's
own advertisement. Never retry an OWE failure as an open connection.

1. **Prepare a fresh exchange.** Call
   `Owe::new(station, bssid, ssid, ap_rsne, ap_rsnxe, &mut rng)?` and keep
   the returned `attempt`. Use the selected AP's exact 1–32 byte SSID and
   [complete elements](#1-read-the-access-points-security-settings). Give
   the attempt a `NonceSource` backed by a CSPRNG.
2. **Request association.** Use 802.11 Open System authentication. Send
   `attempt.association_ies()` unchanged in the association request. These
   59 bytes contain the station RSNE and one Diffie-Hellman parameter
   element for group 19 (P-256). Keep ordinary traffic blocked.
3. **Check the response.** On driver success, call
   `let config = attempt.on_association_response(actual_bssid, response_ies)?;`
   with the reported BSSID and the complete response IE list, excluding
   fixed fields. The response must contain an OWE RSNE and one group 19
   public key. On rejection, timeout or error, discard the attempt and
   [clean up the link](#disconnect-and-recover).
4. **Start the four-way handshake.** Call
   `let id = supplicant.start(config, now_ms)?;` and
   [process events](#4-process-events-and-complete-driver-actions) with
   that ID. Only the station RSNE goes into message 2. Wait for `ready()`
   before allowing data.

### Roaming with OWE

Each association needs a fresh key exchange. OWE does not use the SAE
PMKSA cache. Keep the station address and SSID and select a new BSSID.

1. Prepare `target` with `Owe::new`. Copy the request with
   `let ies = *target.association_ies();` before moving the attempt into
   `supplicant.begin_owe_roam(old_id, target, now_ms)`.
2. On success, use the returned `new_id`, block data, clear the old
   driver keys and request reassociation with `&ies`. Keep calling `tick`.
   The core discards early EAPOL until it receives the target's public key.
3. On driver success, call
   `supplicant.confirm_owe_roam(new_id, actual_bssid, response_ies, now_ms)?;`
   and resume the event loop. On driver failure, cancel the new ID and
   [clean up](#disconnect-and-recover). The usual [roaming](#roaming)
   preflight checks and recovery rules apply.

## Timing and resource limits

Bound driver waits so that the event loop can service timers and confirmations.

| Limit | Behavior |
| --- | --- |
| Authentication | Finish before 6 seconds elapse from `start`, `begin_roam`, `begin_driver_sae_roam` or `begin_owe_roam`, including reassociation. A clock regression forces recovery. |
| Driver confirmation | Confirm each action in under 1 second. A missed deadline forces recovery. |
| M2 retries | Each accepted M1 permits one M2 and two retries, 1 second apart. A new M1 resets the count without extending the deadline. |
| EAPOL | The core discards packets over 512 bytes, non-Key packets, malformed input and bad message integrity codes (MICs). An authenticated mismatch with the AP's advertised security settings forces recovery. |
| Deferred input | Four packets can wait during reassociation or driver work. Overflow forces recovery. |
| Actions | Three actions fit inline, or four with `pmf`. Only one can be in flight. SAE, OWE and protocol events need no further heap allocation. |
| Key history | Each association retains 16 group keys (GTKs) and, with PMF, 16 management keys (IGTKs). A new identity beyond either limit forces recovery and reassociation. |

### Key installation and replay

- **Data keys.** For `Action::Install(key)` use `kind`, `cipher`, `index`,
  `bytes()` and the receive sequence counter (`rsc`) in wire order.
  The pairwise key uses slot 0. Group keys can use slots 0–3. For TKIP,
  `bytes()` contains the temporal key, station transmit MIC key and station
  receive MIC key, in that order.
- **Key changes.** The core identifies group keys by material and slot.
  Changing only the RSC or IPN never triggers a reinstall. New material in
  an existing slot counts as a new identity. History spans the initial
  exchange and all renewals. Entries are never evicted.
- **Replay counters.** Only accepted, authenticated M3 and group frames
  advance the counter. The first authenticated counter can be zero even
  after a higher M1. Subsequent authenticated counters must increase.
- **Retransmissions.** A bad M3 MIC leaves the station waiting for a valid
  M3. Before M3, a repeated M1 with the same AP nonce reuses the station
  nonce. A changed AP nonce requires fresh randomness. After pairwise key
  installation, a fresh M1 forces recovery because PTK0 rekey is unsupported.
  A permitted repeat of M3 must match the original AP nonce, GTK and any
  negotiated IGTK. The only response is M4.

### Handling secrets

Wipe application credentials and copies in transport buffers when finished.
The core uses `zeroize` for owned credentials, nonces, key material,
decrypted buffers, queued frames and commands. Secret-bearing types omit
public `Debug` output. Compiler temporaries, registers and crash dumps can
still contain sensitive data.

## Portable diagnostics

To test without a radio, add the source checkout's `diagnostics/` crate
to a separate test runner. Once its allocator is ready, iterate over
`wpa_core_diagnostics::CASES`. Report each case's `label` and the result
of `run()`, which returns `Result<(), &'static str>`.

These cases check transmitted bytes, key commands and readiness against
a synthetic peer. With `wpa3`, each SAE case also checks an exchange with
a simulated driver cache. With `owe`, the additional case checks the
association exchange and four-way handshake. Keep the fixed test nonces
and credentials off live networks.
