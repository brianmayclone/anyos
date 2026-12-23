// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::eapol::{self, KeyFrameBuf};
use crate::key::exchange::handshake::fourway::{self, Config, FourwayHandshakeFrame};
use crate::key::exchange::{Key, compute_mic_from_buf};
use crate::key::gtk::GtkIdentity;
use crate::key::ptk::Ptk;
use crate::rsna::{
    Dot11VerifiedKeyFrame, NegotiatedProtection, ProtectionType, SecAssocUpdate, UnverifiedKeyData,
    UpdateSink,
};
use crate::wlan_rsn::key_data::GroupKeys;
use crate::wlan_rsn::{Error, key_data, psk::Psk, rsn_ensure};
use crate::{Failure, InstallKey, KeyType, NonceSource};
use zerocopy::SplitByteSlice;
use zeroize::Zeroizing;

type Nonce = Zeroizing<[u8; 32]>;

// IEEE Std 802.11-2016, 12.7.6.2
fn handle_message_1<B: SplitByteSlice>(
    cfg: &Config,
    pmk: &[u8],
    snonce: &[u8; 32],
    msg1: FourwayHandshakeFrame<B>,
) -> Result<(KeyFrameBuf, Ptk, Nonce), Error> {
    let frame = match msg1.get() {
        // Note: This is only true if PTK re-keying is not supported.
        Dot11VerifiedKeyFrame::WithUnverifiedMic(_) => {
            return Err(Error::GenericError("msg1 of 4-Way Handshake cannot carry a MIC"));
        }
        Dot11VerifiedKeyFrame::WithoutMic(frame) => frame,
    };
    let anonce = Zeroizing::new(frame.key_frame_fields.key_nonce);
    let protection = &cfg.protection;

    let pairwise = protection.pairwise;
    let ptk = Ptk::new(pmk, &cfg.a_addr, &cfg.s_addr, &anonce, snonce, &protection.akm, pairwise)?;
    let msg2 = create_message_2(cfg, ptk.kck(), protection, &frame, snonce)?;

    Ok((msg2, ptk, anonce))
}

// IEEE Std 802.11-2016, 12.7.6.3
fn create_message_2<B: SplitByteSlice>(
    cfg: &Config,
    kck: &[u8],
    protection: &NegotiatedProtection,
    msg1: &eapol::KeyFrameRx<B>,
    snonce: &[u8; 32],
) -> Result<KeyFrameBuf, Error> {
    let key_info = eapol::KeyInformation(0)
        .with_key_descriptor_version(msg1.key_frame_fields.key_info().key_descriptor_version())
        .with_key_type(msg1.key_frame_fields.key_info().key_type())
        .with_key_mic(true);

    let key_data = cfg.station_ies();

    let msg2 = eapol::KeyFrameTx::new(
        msg1.eapol_fields.version,
        eapol::KeyFrameFields::new(
            msg1.key_frame_fields.descriptor_type,
            key_info,
            protection.reply_key_len(msg1.key_frame_fields.key_len.get()),
            msg1.key_frame_fields.key_replay_counter.get(),
            *snonce,
            [0u8; 16], // IV
            0,         // RSC
        ),
        key_data,
        msg1.key_mic.len(),
    )
    .serialize()?;

    let mic = compute_mic_from_buf(kck, protection, msg2.unfinalized_buf())?;
    msg2.finalize_with_mic(&mic[..]).map_err(Error::from)
}

// IEEE Std 802.11-2016, 12.7.6.4
// This function will never return an empty GTK unless the protection is WPA1, in which case this is
// not set until a subsequent GroupKey handshake.
fn handle_message_3<B: SplitByteSlice>(
    cfg: &Config,
    kck: &[u8],
    kek: &[u8; 16],
    msg3: FourwayHandshakeFrame<B>,
) -> Result<(KeyFrameBuf, Option<GroupKeys>), Error> {
    let negotiated_protection = &cfg.protection;
    let mut scratch = Zeroizing::new([0; eapol::MAX_KEY_DATA_LEN]);
    let (frame, keys) = match msg3.get() {
        Dot11VerifiedKeyFrame::WithUnverifiedMic(unverified_mic) => {
            match unverified_mic.verify_mic(kck, negotiated_protection)? {
                UnverifiedKeyData::Encrypted(encrypted) => {
                    let (frame, data) =
                        encrypted.decrypt(kek, negotiated_protection, &mut scratch[..])?;
                    let keys = key_data::extract_key_data(
                        data,
                        negotiated_protection,
                        &cfg.ap_ies,
                        KeyType::Pairwise,
                        frame.key_frame_fields.key_rsc.get(),
                    )?;
                    (frame, keys)
                }
                UnverifiedKeyData::NotEncrypted(keyframe) => {
                    // WFA, WPA1 Spec. 3.1, Chapter 2.2.4
                    // WPA1 does not encrypt the key data field during a 4-way handshake.
                    rsn_ensure!(
                        negotiated_protection.protection_type == ProtectionType::LegacyWpa1,
                        Error::InvalidKeyDataContent
                    );
                    key_data::extract_key_data(
                        &keyframe.key_data,
                        negotiated_protection,
                        &cfg.ap_ies,
                        KeyType::Pairwise,
                        0,
                    )?;
                    (keyframe, None)
                }
            }
        }
        Dot11VerifiedKeyFrame::WithoutMic(_) => return Err(Error::InvalidMic),
    };

    // Proceed only after checking the Authenticator's announced protection.
    let msg4 = create_message_4(negotiated_protection, kck, &frame)?;
    Ok((msg4, keys))
}

// IEEE Std 802.11-2016, 12.7.6.5
fn create_message_4<B: SplitByteSlice>(
    protection: &NegotiatedProtection,
    kck: &[u8],
    msg3: &eapol::KeyFrameRx<B>,
) -> Result<KeyFrameBuf, Error> {
    // WFA, WPA1 Spec. 3.1, Chapter 2 seems to imply that the secure bit should not be set for WPA1
    // supplicant messages, and in practice this seems to be the case.
    let secure_bit = msg3.key_frame_fields.descriptor_type != eapol::KeyDescriptor::LEGACY_WPA1;
    let key_info = eapol::KeyInformation(0)
        .with_key_descriptor_version(msg3.key_frame_fields.key_info().key_descriptor_version())
        .with_key_type(msg3.key_frame_fields.key_info().key_type())
        .with_key_mic(true)
        .with_secure(secure_bit);

    let msg4 = eapol::KeyFrameTx::new(
        msg3.eapol_fields.version,
        eapol::KeyFrameFields::new(
            msg3.key_frame_fields.descriptor_type,
            key_info,
            protection.reply_key_len(msg3.key_frame_fields.key_len.get()),
            msg3.key_frame_fields.key_replay_counter.get(),
            [0u8; 32], // nonce
            [0u8; 16], // iv
            0,         // rsc
        ),
        &[],
        msg3.key_mic.len(),
    )
    .serialize()?;

    let mic = compute_mic_from_buf(kck, protection, msg4.unfinalized_buf())?;
    msg4.finalize_with_mic(&mic[..]).map_err(Error::from)
}

enum State {
    AwaitingMsg1,
    AwaitingMsg3 { ptk: Ptk, snonce: Nonce, anonce: Nonce },
    KeysInstalled { ptk: Ptk, anonce: Nonce },
}

pub struct Fourway {
    pub cfg: Config,
    pmk: Option<Psk>,
    state: State,
}

impl Fourway {
    pub fn new(cfg: Config, pmk: Psk) -> Self {
        Self { cfg, pmk: Some(pmk), state: State::AwaitingMsg1 }
    }

    pub fn on_eapol_key_frame<B: SplitByteSlice>(
        &mut self,
        update_sink: &mut UpdateSink,
        frame: FourwayHandshakeFrame<B>,
        nonce_rdr: &mut impl NonceSource,
        expected_gtk: Option<&GtkIdentity>,
        #[cfg(feature = "pmf")] expected_igtk: Option<&crate::Igtk>,
    ) -> Result<(), Error> {
        let cfg = &self.cfg;
        match (&self.state, frame.message_number()) {
            (State::KeysInstalled { .. }, fourway::MessageNumber::Message1) => {
                return Err(Failure::PairwiseRekey.into());
            }
            (_, fourway::MessageNumber::Message1) => {
                // Some APs ignore a new SNonce when resending their first
                // message. Reuse it only with the same ANonce before M3.
                let raw = frame.unsafe_get_raw();
                let actual_anonce = &raw.key_frame_fields.key_nonce;
                if let State::AwaitingMsg3 { ptk, snonce, anonce } = &self.state
                    && **anonce == *actual_anonce
                {
                    let msg2 = create_message_2(cfg, ptk.kck(), &cfg.protection, raw, snonce)?;
                    update_sink.push(SecAssocUpdate::TxEapolKeyFrame {
                        frame: msg2,
                        expect_response: true,
                    });
                    return Ok(());
                }

                let mut snonce = Zeroizing::new([0u8; 32]);
                nonce_rdr.fill_nonce(&mut snonce).map_err(|_| Failure::Entropy)?;
                if *snonce == [0; 32]
                    || *snonce == *actual_anonce
                    || matches!(&self.state, State::AwaitingMsg3 {snonce: old, ..} if old == &snonce)
                {
                    return Err(Failure::Entropy.into());
                }

                let pmk = self.pmk.as_ref().expect("PMK retained until M3");
                let (msg2, ptk, anonce) = handle_message_1(cfg, &pmk[..], &snonce, frame)?;
                update_sink
                    .push(SecAssocUpdate::TxEapolKeyFrame { frame: msg2, expect_response: true });
                self.state = State::AwaitingMsg3 { ptk, snonce, anonce };
            }
            (State::AwaitingMsg3 { ptk, .. }, fourway::MessageNumber::Message3) => {
                let rsc = if cfg.protection.protection_type == ProtectionType::LegacyWpa1 {
                    frame.unsafe_get_raw().key_frame_fields.key_rsc.get().to_be_bytes()
                } else {
                    [0; 8]
                };
                // Fuchsia f4a27ce7735 backport. Keep the pending PTK and
                // expected ANonce on a rejected M3, including a bad MIC.
                let (msg4, keys) = handle_message_3(cfg, ptk.kck(), ptk.kek(), frame)?;
                let pairwise =
                    InstallKey::new(KeyType::Pairwise, cfg.mode.cipher(), 0, rsc, ptk.tk());
                update_sink
                    .push(SecAssocUpdate::TxEapolKeyFrame { frame: msg4, expect_response: false });
                update_sink.push(SecAssocUpdate::Key(Key::Ptk(pairwise)));
                if let Some(keys) = keys {
                    keys.install(update_sink);
                }

                // Group rekeys and M3 retransmissions need just KCK and KEK.
                let State::AwaitingMsg3 { mut ptk, anonce, .. } =
                    core::mem::replace(&mut self.state, State::AwaitingMsg1)
                else {
                    unreachable!("a verified first M3 requires a pending PTK")
                };
                ptk.clear_tk();
                self.pmk = None;
                self.state = State::KeysInstalled { ptk, anonce };
            }
            (State::KeysInstalled { ptk, .. }, fourway::MessageNumber::Message3) => {
                // Allow message 3 replays for robustness but never reinstall PTK, GTK or IGTK.
                let (msg4, keys) = handle_message_3(cfg, ptk.kck(), ptk.kek(), frame)?;
                // Compare against the original keys even after a group rotation.
                // WPA1 only supplies the GTK in the separate group exchange.
                if let Some(ref keys) = keys {
                    rsn_ensure!(
                        Some(&keys.gtk.identity) == expected_gtk,
                        Error::InvalidKeyDataContent
                    );
                    #[cfg(feature = "pmf")]
                    rsn_ensure!(keys.igtk.as_ref() == expected_igtk, Error::InvalidKeyDataContent);
                }
                update_sink
                    .push(SecAssocUpdate::TxEapolKeyFrame { frame: msg4, expect_response: false });
            }
            (_, unexpected_msg) => {
                return Err(Error::UnexpectedHandshakeMessage(unexpected_msg.into()));
            }
        }
        Ok(())
    }

    pub fn anonce(&self) -> Option<&[u8]> {
        match &self.state {
            State::AwaitingMsg1 => None,
            State::AwaitingMsg3 { anonce, .. } | State::KeysInstalled { anonce, .. } => {
                Some(&anonce[..])
            }
        }
    }

    pub fn ptk(&self) -> Option<&Ptk> {
        match &self.state {
            State::KeysInstalled { ptk, .. } => Some(ptk),
            _ => None,
        }
    }
}
