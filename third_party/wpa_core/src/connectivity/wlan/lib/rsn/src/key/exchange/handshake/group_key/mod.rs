// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::eapol;
use crate::ie::ApIes;
use crate::rsna::{Dot11VerifiedKeyFrame, NegotiatedProtection, ProtectionType};
use crate::wlan_rsn::{Error, rsn_ensure};
use zerocopy::SplitByteSlice;

mod supplicant;
pub use supplicant::Supplicant;

// Struct which carries EAPOL key frames which comply with IEEE Std 802.11-2016, 12.7.2 and
// IEEE Std 802.11-2016, 12.7.7.
pub struct GroupKeyHandshakeFrame<B: SplitByteSlice> {
    frame: Dot11VerifiedKeyFrame<B>,
}

impl<B: SplitByteSlice> GroupKeyHandshakeFrame<B> {
    pub fn from_verified(
        frame: Dot11VerifiedKeyFrame<B>,
        protection: &NegotiatedProtection,
    ) -> Result<Self, Error> {
        // Safe since the frame will be wrapped again in a `Dot11VerifiedKeyFrame` when being accessed.
        let raw_frame = frame.unsafe_get_raw();

        let key_info = raw_frame.key_frame_fields.key_info();

        // IEEE Std 802.11-2016, 12.7.7.2 & IEEE Std 802.11-2016, 12.7.7.3
        rsn_ensure!(
            key_info.key_type() == eapol::KeyType::GROUP_SMK,
            "only group key messages are allowed in Group Key Handshake"
        );
        rsn_ensure!(
            !key_info.install(),
            "install bit must not be set in Group Key Handshake messages"
        );
        rsn_ensure!(key_info.key_mic(), "MIC bit must be set in Group Key Handshake messages");
        rsn_ensure!(key_info.secure(), "secure bit must be set in Group Key Handshake messages");

        // IEEE Std 802.11-2016, 12.7.7.2 requires the key length to be set to 0 in
        // group key handshakes messages. Some routers, such as Apple Airport Extreme
        // violate this specification and do send the pairwise cipher key length in group
        // key messages as well. WPA1 uses the negotiated length.
        let legacy = protection.protection_type == ProtectionType::LegacyWpa1;
        let len = usize::from(raw_frame.key_frame_fields.key_len.get());
        let tk_len =
            usize::from(protection.group_data.tk_bytes().ok_or(Error::UnsupportedCipherSuite)?);
        rsn_ensure!(len == tk_len || (!legacy && len == 0), Error::InvalidKeyLength(len, tk_len));

        // IEEE Std 802.11-2016, 12.7.7.2 requires the nonce to be zeroed in group key handshakes
        // messages. Some routers, such as Apple Airport Extreme violate this specification and do
        // send a nonce other than zero. To support interoperability, the nonce is allowed to
        // be an arbitrary value as it's not used in the Group Key handshake.

        // IEEE Std 802.11-2016, 12.7.7.2
        rsn_ensure!(
            key_info.key_ack(),
            "ACK bit must be set in 1st message of Group Key Handshake"
        );

        // WFA, WPA1 Spec. 3.1, Chapter 2.2.4
        // WPA1 encrypts group key data with the encrypted bit clear.
        rsn_ensure!(
            key_info.encrypted_key_data() != legacy,
            "invalid encrypted data bit in 1st message of Group Key Handshake"
        );
        rsn_ensure!(!raw_frame.key_data.is_empty(), Error::InvalidKeyDataLength);

        // Some APs send a nonzero IV even with 802.1X-2004.
        Ok(GroupKeyHandshakeFrame { frame })
    }

    pub fn get(self) -> Dot11VerifiedKeyFrame<B> {
        self.frame
    }
}

pub struct Config<'a> {
    pub protection: &'a NegotiatedProtection,
    pub ap_ies: &'a ApIes,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protection::SecurityContext;
    use crate::{Cipher, Mode};

    fn verify_group_key_frame(key_frame: eapol::KeyFrameBuf) {
        let mode = Mode::Wpa2(Cipher::Ccmp128);
        let protection = SecurityContext { mode, ie: mode.station_ie(), rsnxe: None }
            .negotiate()
            .expect("error getting RSNE");
        let parsed_frame = eapol::KeyFrameRx::parse(eapol::MIC_LEN, &key_frame[..])
            .expect("failed to parse group key frame");
        let frame = Dot11VerifiedKeyFrame::from_frame(parsed_frame, &protection, None)
            .expect("couldn't verify frame");
        GroupKeyHandshakeFrame::from_verified(frame, &protection)
            .expect("error verifying group frame");
    }

    // Only structural validation is exercised here, before MIC verification.
    fn fake_key_frame() -> eapol::KeyFrameTx<'static> {
        let key_frame_fields = eapol::KeyFrameFields::new(
            eapol::KeyDescriptor::IEEE802DOT11,
            eapol::KeyInformation(0b01001110000010),
            0,
            1,
            [0; 32],
            [0; 16],
            0,
        );
        eapol::KeyFrameTx::new(
            eapol::ProtocolVersion::IEEE802DOT1X2004,
            key_frame_fields,
            &[0; 24],
            eapol::MIC_LEN,
        )
    }

    #[test]
    fn zeroed_iv_8021x2004() {
        let mut key_frame = fake_key_frame();
        key_frame.protocol_version = eapol::ProtocolVersion::IEEE802DOT1X2004;
        let key_frame = key_frame
            .serialize()
            .unwrap()
            .finalize_with_mic(&[0u8; eapol::MIC_LEN])
            .expect("failed to construct key frame");
        verify_group_key_frame(key_frame);
    }

    #[test]
    fn random_iv_8021x2004() {
        let mut key_frame = fake_key_frame();
        key_frame.protocol_version = eapol::ProtocolVersion::IEEE802DOT1X2004;
        // IEEE does not allow random IV in combination with 802.1X-2004.
        key_frame.key_frame_fields.key_iv.copy_from_slice(&[1; 16]);
        let key_frame = key_frame
            .serialize()
            .unwrap()
            .finalize_with_mic(&[0u8; eapol::MIC_LEN])
            .expect("failed to construct key frame");
        verify_group_key_frame(key_frame);
    }

    #[test]
    fn zeroed_iv_8021x2001() {
        let mut key_frame = fake_key_frame();
        key_frame.protocol_version = eapol::ProtocolVersion::IEEE802DOT1X2001;
        let key_frame = key_frame
            .serialize()
            .unwrap()
            .finalize_with_mic(&[0u8; eapol::MIC_LEN])
            .expect("failed to construct key frame");
        verify_group_key_frame(key_frame);
    }

    #[test]
    fn random_iv_8021x2001() {
        let mut key_frame = fake_key_frame();
        key_frame.protocol_version = eapol::ProtocolVersion::IEEE802DOT1X2001;
        key_frame.key_frame_fields.key_iv.copy_from_slice(&[1; 16]);
        let key_frame = key_frame
            .serialize()
            .unwrap()
            .finalize_with_mic(&[0u8; eapol::MIC_LEN])
            .expect("failed to construct key frame");
        verify_group_key_frame(key_frame);
    }
}
