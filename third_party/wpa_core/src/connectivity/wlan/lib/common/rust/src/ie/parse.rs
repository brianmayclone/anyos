// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#[cfg(feature = "owe")]
use super::fields::DiffieHellmanParamView;
use super::fields::RsnxeView;
use crate::buffer_reader::BufferReader;
use zerocopy::SplitByteSlice;

pub fn parse_rsnxe<B: SplitByteSlice>(raw_body: B) -> RsnxeView<B> {
    let mut reader = BufferReader::new(raw_body);
    let rsnxe_octet_1 = reader.read();
    RsnxeView { rsnxe_octet_1, remaining: reader.into_remaining() }
}

#[cfg(feature = "owe")]
pub fn parse_diffie_hellman_param<B: SplitByteSlice>(
    raw_body: B,
) -> Option<DiffieHellmanParamView<B>> {
    let mut reader = BufferReader::new(raw_body);
    let group = u16::from_le(reader.read_value()?);
    let public_key = reader.into_remaining();
    Some(DiffieHellmanParamView { group, public_key })
}

#[cfg(test)]
mod tests {
    use super::*;
    use assert_matches::assert_matches;

    #[cfg(feature = "owe")]
    #[test]
    fn diffie_hellman_param_ok() {
        let raw_body = [
            0xaa, 0x00, // group
            0xde, 0xad, 0xbe, 0xef, // public key (truncated)
        ];
        let dh_param =
            parse_diffie_hellman_param(&raw_body[..]).expect("failed to parse DH param ie");
        assert_eq!(dh_param.group, 0xaa);
        assert_eq!(dh_param.public_key, &raw_body[2..]);
    }

    #[cfg(feature = "owe")]
    #[test]
    fn diffie_hellman_param_truncated_group() {
        assert!(parse_diffie_hellman_param(&[19][..]).is_none());
    }

    #[test]
    fn rsnxe_ok() {
        let data = [0b0010_0001, 0x00, 0x00, 0x40];
        let rsnxe = parse_rsnxe(&data[..]);
        assert_matches!(rsnxe.rsnxe_octet_1, Some(oct1) => {
            assert_eq!(oct1.field_length(), 1);
            assert!(!oct1.protected_twt_operations_support());
            assert!(oct1.sae_hash_to_element());
        });
        assert_eq!(rsnxe.remaining, &[0x00, 0x00, 0x40]);
    }
}
