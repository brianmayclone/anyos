//! A portable WPA/WPA2/WPA3-Personal and OWE supplicant that follows upstream Fuchsia releases.
//!
//! The protocol baseline is [Fuchsia f33](https://fuchsia.googlesource.com/fuchsia/+/08effcaa9f747b896c2a78b44aa2c939e53297c9/src/connectivity/wlan/lib/).
//! See `UPSTREAM.md` in the crate for the port's adaptations and backports.
//!
//! **This crate is experimental.** Treat it as unaudited.
//!
//! WPA and WPA2 PSK are enabled by default. The `pmf` feature
//! adds WPA2 with mandatory protected management frames. The optional
//! `wpa3` (SAE) and `owe` (Enhanced Open) features each enable `pmf`.
//! All three need management frame protection, BIP-CMAC-128, replay checks
//! and SA Query in the driver. SAE and OWE use group 19.
//!
//! Keep a single [`Supplicant`] for the lifetime of the event loop. Use
//! [`Association::station_ies`] during PSK or SAE association, or
//! `Owe::association_ies` for Enhanced Open. After association, pass the
//! negotiated parameters to [`Supplicant::start`]. The caller must check
//! that RX is from the associated peer and keep EAPOL reachable while the
//! ordinary data path is closed.
//!
//! Process each pending action once, with a bounded deadline. For example, a
//! synchronous adapter can use the following loop after a receive or timer event.
//!
//! ```
//! use wpa_core::{Action, Error, NonceSource, Submission, Supplicant};
//!
//! fn submit_pending(
//!     core: &mut Supplicant<impl NonceSource>,
//!     mut submit: impl FnMut(Action<'_>) -> Submission,
//!     mut clock_ms: impl FnMut() -> u64,
//! ) -> Result<bool, Error> {
//!     while let Some((id, request)) = core.pending() {
//!         let result = submit(request);
//!         core.confirm(id, result, clock_ms())?;
//!     }
//!     Ok(core.ready())
//! }
//! ```
//!
//! For asynchronous transport, retain the action ID until completion. Deliver
//! [`Supplicant::tick`] even while waiting. On [`Error::Recovery`], close the
//! data path, discard external work, remove driver keys and unwind the link.
//! On external link loss or cancellation, also call [`Supplicant::cancel`].
//!
//! # Reusing a PMK and roaming
//!
//! For PSK networks, keep a [`Pmk`] in the application's network profile. Derive it once with
//! [`Pmk::derive`] or [`Pmk::derive_while`]. For a raw PSK, bind the imported
//! key with `Pmk::new(key).for_ssid(ssid)?`. Pass the exact SSID bytes from
//! the selected network to [`Pmk::for_ssid`] for each association to skip
//! repeated PBKDF2 work. Drop the profile key when credentials change.
//! The core discards its copy after accepting M3, so it cannot compare the
//! new credential with the old one. Each AP must prove possession of the
//! supplied key in a fresh handshake. PSK reuse skips key derivation.
//! Only driver-managed SAE supports PMKSA caching. 802.11r is unsupported.
//!
//! For PSK or SAE, the application selects the target AP. Build an [`Association`] for each
//! candidate using its own advertised elements and the same network profile.
//! For example, a WPA2-CCMP profile can use this helper for both APs.
//!
//! ```
//! use wpa_core::{Association, Cipher, ConfigError, Mode, Pmk};
//!
//! fn candidate(
//!     pmk: &Pmk,
//!     station: [u8; 6],
//!     ssid: &[u8],
//!     bssid: [u8; 6],
//!     rsne: &[u8],
//!     rsnxe: Option<&[u8]>,
//! ) -> Result<Association, ConfigError> {
//!     let mode = Mode::Wpa2(Cipher::Ccmp128);
//!     Association::new(mode, station, bssid, pmk.for_ssid(ssid)?, rsne, rsnxe)
//! }
//! ```
//!
//! 1. Start the first association with [`Supplicant::start`]. Once the link
//!    is [`ready`](Supplicant::ready), call [`Supplicant::begin_roam`] before
//!    requesting reassociation. The checks require a different BSSID with
//!    the same SSID, station and mode, including the SAE method if used.
//! 2. On success, stop ordinary traffic, remove the old keys from the driver and use
//!    the new [`AssociationId`] for the target only. Keep checking the sender
//!    address before [`Supplicant::receive`]. Early EAPOL frames share the
//!    bounded receive queue. Keep polling [`Supplicant::tick`].
//! 3. On driver success, call [`Supplicant::confirm_roam`] with the actual
//!    BSSID. Service [`Supplicant::pending`] immediately and wait for
//!    [`Supplicant::ready`] before resuming traffic. On driver failure, cancel
//!    the new ID and clear the link. Returning to the first AP requires a
//!    fresh association.
#![cfg_attr(
    feature = "wpa3",
    doc = r#"
# WPA3 authentication before association

Call [`Sae::new`] with the AP's full RSNE and optional RSNXE. It selects
[`PweMethod::Direct`] if the AP advertises hash-to-element, otherwise
[`PweMethod::Loop`]. The CSPRNG must supply independent secret values.

```
use wpa_core::{NonceSource, Sae, SaeError, SaeUpdates};

fn begin_sae(
    station: [u8; 6], peer: [u8; 6], ssid: &[u8], password: &[u8],
    rsne: &[u8], rsnxe: Option<&[u8]>, rng: &mut impl NonceSource,
) -> Result<(Sae, SaeUpdates), SaeError> {
    let mut sae = Sae::new(station, peer, ssid, password, rsne, rsnxe, rng)?;
    let updates = sae.initiate_sae();
    Ok((sae, updates))
}
```

Send [`SaeUpdates::frames`] in order as authentication algorithm 3 frames.
Feed the peer's replies into [`Sae::handle_frame`]. Schedule a new timer
when [`SaeUpdates::timeout`] changes and call [`Sae::handle_timeout`] with
that token when due. The caller sets both timer durations and an overall
SAE deadline. Discard the exchange on transmission failure or rejection.

Once [`SaeStatus::Accepted`], cancel the SAE timer and take the one-use
[`Association`] with [`Sae::take_association`]. With software SAE, run a
fresh exchange for each roaming target. Confirm [`Action::InstallIgtk`]
only after the device has installed the management key and initial IPN.

## Driver-managed SAE and PMKSA caching

When a trusted driver performs SAE or selects a valid PMKSA for this peer,
use [`DriverSae`]. The driver owns cache lookup, expiry and invalidation.
Choose [`PmksaCaching::Enabled`] when the station's association request
will carry the PMKID. Keep the request with its driver operation.

```
use wpa_core::{Association, ConfigError, DriverSae, PmksaCaching};

fn cached_association(
    station: [u8; 6], peer: [u8; 6], ssid: &[u8], rsne: &[u8], rsnxe: Option<&[u8]>,
    pmk: &[u8; 32], pmkid: &[u8; 16],
) -> Result<Association, ConfigError> {
    let request = DriverSae::new(station, peer, ssid, rsne, rsnxe, PmksaCaching::Enabled)?;
    Ok(request.on_pmk_available(pmk, pmkid))
}
```

Use [`Association::station_ies`] for the complete request. If firmware
adds the PMKID itself, give it the base `request.mode().station_ies()`
before the callback. The core sends the resulting elements in message 2.
If the PMK arrives during a roam, use [`Supplicant::begin_driver_sae_roam`]
and [`Supplicant::on_pmk_available`] before [`Supplicant::confirm_roam`].
"#
)]
#![cfg_attr(
    feature = "owe",
    doc = r"
# Wi-Fi Enhanced Open

[`Owe`] encrypts the wireless link without authenticating the AP.
Use a fresh attempt for every connection and keep its private key in
the attempt until the radio reports success. In this example the driver
returns the actual BSSID and complete response IE list on success.

```
use wpa_core::{Association, NonceSource, Owe, OweError};

fn join<'a>(
    station: [u8; 6], peer: [u8; 6], ssid: &[u8],
    rsne: &[u8], rsnxe: Option<&[u8]>, rng: &mut impl NonceSource,
    associate: impl FnOnce(&[u8]) -> Option<([u8; 6], &'a [u8])>,
) -> Result<Option<Association>, OweError> {
    let attempt = Owe::new(station, peer, ssid, rsne, rsnxe, rng)?;
    let Some((bssid, ies)) = associate(attempt.association_ies()) else {
        return Ok(None);
    };
    attempt.on_association_response(bssid, ies).map(Some)
}
```

Pass the successful association to [`Supplicant::start`]. For a roam,
use [`Supplicant::begin_owe_roam`] and [`Supplicant::confirm_owe_roam`].
[`OweTransition::parse`] can identify a partner BSS during scanning.
Validate that BSS independently. The core never retries in open mode.
"
)]
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

#[path = "connectivity/wlan/lib/common/rust/src/organization.rs"]
mod organization;
#[path = "connectivity/wlan/lib/sme/src/client/protection.rs"]
mod protection;
#[cfg(feature = "pmf")]
#[path = "connectivity/wlan/lib/fcg-crypto/src/lib.rs"]
mod wlan_fcg_crypto;
#[path = "connectivity/wlan/lib/rsn/src/lib.rs"]
mod wlan_rsn;
use wlan_rsn::{key, rsna};

#[path = "connectivity/wlan/lib/common/rust/src/append.rs"]
mod append;
mod association;
#[path = "connectivity/wlan/lib/common/rust/src/buffer_reader.rs"]
mod buffer_reader;
#[path = "connectivity/wlan/lib/common/rust/src/buffer_writer.rs"]
mod buffer_writer;
mod driver;
#[path = "connectivity/wlan/lib/eapol/src/lib.rs"]
mod eapol;
mod ie;
mod install;
#[cfg(feature = "owe")]
mod owe;
#[cfg(feature = "wpa3")]
mod sae;

pub use association::Association;
pub use driver::{
    AUTH_TIMEOUT_MS, Action, ActionId, AssociationId, CONFIRM_TIMEOUT_MS, Disposition,
    EntropyError, Error, Failure, MIC_HOLD_MS, NonceSource, RETRY_MS, RX_CAPACITY, Status,
    Submission, Supplicant,
};
pub use eapol::MAX_EAPOL_LEN;
#[cfg(feature = "owe")]
pub use ie::owe_transition::OweTransition;
pub use ie::{Cipher, ConfigError, Mode};
pub use install::{GTK_HISTORY_CAPACITY, InstallKey, KeyType};
pub use key::Pmk;
#[cfg(feature = "pmf")]
pub use key::igtk::Igtk;
#[cfg(feature = "owe")]
pub use owe::{Owe, OweError};
#[cfg(feature = "wpa3")]
pub use sae::{DriverSae, PmksaCaching, Sae, SaeStatus, SaeTimeout, SaeUpdates};
#[cfg(feature = "wpa3")]
pub use wlan_fcg_crypto::sae::{
    AuthError as SaeError, AuthFrameRx, AuthFrameTx, PweMethod, RejectReason as SaeRejectReason,
    Timeout as SaeTimeoutKind,
};
pub use wlan_rsn::MichaelMicFailureOutcome;
