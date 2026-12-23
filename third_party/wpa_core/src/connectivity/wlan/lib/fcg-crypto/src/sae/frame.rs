// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::{AuthFrameRx, AuthFrameTx, PweMethod};
use crate::buffer_reader::BufferReader;
use arrayvec::ArrayVec;

pub const SUCCESS: u16 = 0;
pub const ANTI_CLOGGING_TOKEN_REQUIRED: u16 = 76;
pub const SAE_HASH_TO_ELEMENT: u16 = 126;
pub const MAX_TOKEN_LEN: usize = 254;
const TOKEN_CONTAINER: u8 = 93;
const CONTAINER_HEADER: usize = 3;
pub const MAX_BODY_LEN: usize = 2 + 32 + 64 + CONTAINER_HEADER + MAX_TOKEN_LEN;

#[derive(Debug, PartialEq)]
pub enum Error {
    UnsupportedGroup,
    Truncated,
    TooLong,
    InvalidToken,
    InvalidStatus,
}

/// IEEE Std 802.11-2016, 12.4.6
/// An anticlogging token sent to a peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntiCloggingTokenMsg<'a> {
    pub group_id: u16,
    pub anti_clogging_token: &'a [u8],
}

/// IEEE Std 802.11-2016, 12.4.7.4
/// An SAE Commit message received or sent to a peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitMsg<'a> {
    pub group_id: u16,
    pub anti_clogging_token: Option<&'a [u8]>,
    pub scalar: &'a [u8],
    pub element: &'a [u8],
}

/// IEEE Std 802.11-2016, 12.4.7.5
/// An SAE Confirm message received or sent to a peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmMsg<'a> {
    pub send_confirm: u16,
    pub confirm: &'a [u8],
}

#[derive(Debug)]
pub enum ParseSuccess<'a> {
    Commit(CommitMsg<'a>),
    Confirm(ConfirmMsg<'a>),
    AntiCloggingToken(AntiCloggingTokenMsg<'a>),
}

fn get_scalar_and_element_len_bytes(group_id: u16) -> Result<(usize, usize), Error> {
    match group_id {
        19 => Ok((32, 64)),
        _ => Err(Error::UnsupportedGroup),
    }
}

pub fn parse<'a>(frame: &AuthFrameRx<'a>) -> Result<ParseSuccess<'a>, Error> {
    // IEEE 802.11 9.3.3.12 Table 9-36 specifies all SAE auth frame formats.
    match (frame.seq, frame.status_code) {
        (1, SUCCESS) => parse_commit(frame.body, PweMethod::Loop).map(ParseSuccess::Commit),
        (1, SAE_HASH_TO_ELEMENT) => {
            parse_commit(frame.body, PweMethod::Direct).map(ParseSuccess::Commit)
        }
        (1, ANTI_CLOGGING_TOKEN_REQUIRED) => {
            parse_anti_clogging_token(frame.body).map(ParseSuccess::AntiCloggingToken)
        }
        (2, SUCCESS) => parse_confirm(frame.body).map(ParseSuccess::Confirm),
        _ => Err(Error::InvalidStatus),
    }
}

fn parse_anti_clogging_token(body: &[u8]) -> Result<AntiCloggingTokenMsg<'_>, Error> {
    let mut reader = BufferReader::new(body);
    let group_id = reader.read_value::<u16>().map(u16::from_le).ok_or(Error::Truncated)?;
    get_scalar_and_element_len_bytes(group_id)?;
    let len = reader.bytes_remaining();
    if !(1..=MAX_TOKEN_LEN + CONTAINER_HEADER).contains(&len) {
        return Err(Error::InvalidToken);
    }
    let anti_clogging_token = reader.into_remaining();
    Ok(AntiCloggingTokenMsg { group_id, anti_clogging_token })
}

// H2E carries the token in an extension element. Looping SAE uses raw bytes.
pub fn token(bytes: &[u8], method: PweMethod) -> Result<&[u8], Error> {
    match (method, bytes) {
        (PweMethod::Loop, token) if (1..=MAX_TOKEN_LEN).contains(&token.len()) => Ok(token),
        (PweMethod::Direct, [255, length, TOKEN_CONTAINER, token @ ..])
            if !token.is_empty() && usize::from(*length) == token.len() + 1 =>
        {
            Ok(token)
        }
        _ => Err(Error::InvalidToken),
    }
}

fn parse_commit(body: &[u8], method: PweMethod) -> Result<CommitMsg<'_>, Error> {
    let mut reader = BufferReader::new(body);
    let group_id = reader.read_value::<u16>().map(u16::from_le).ok_or(Error::Truncated)?;
    let (scalar_size, element_size) = get_scalar_and_element_len_bytes(group_id)?;
    let extra =
        reader.bytes_remaining().checked_sub(scalar_size + element_size).ok_or(Error::Truncated)?;
    let mut anti_clogging_token = None;
    if method == PweMethod::Loop && extra > 0 {
        anti_clogging_token =
            Some(token(reader.read_bytes(extra).ok_or(Error::Truncated)?, method)?);
    }
    let scalar = reader.read_bytes(scalar_size).ok_or(Error::Truncated)?;
    let element = reader.read_bytes(element_size).ok_or(Error::Truncated)?;
    if method == PweMethod::Direct && extra > 0 {
        anti_clogging_token =
            Some(token(reader.read_bytes(extra).ok_or(Error::Truncated)?, method)?);
    }

    Ok(CommitMsg { group_id, scalar, element, anti_clogging_token })
}

const CONFIRM_BYTES: usize = 32;

fn parse_confirm(body: &[u8]) -> Result<ConfirmMsg<'_>, Error> {
    let mut reader = BufferReader::new(body);
    let send_confirm = reader.read_value::<u16>().map(u16::from_le).ok_or(Error::Truncated)?;
    let confirm = reader.read_bytes(CONFIRM_BYTES).ok_or(Error::Truncated)?;
    match reader.bytes_remaining() {
        0 => Ok(ConfirmMsg { send_confirm, confirm }),
        _ => Err(Error::TooLong),
    }
}

pub fn write_commit(
    group_id: u16,
    scalar: &[u8; 32],
    element: &[u8; 64],
    anti_clogging_token: &[u8],
    pwe_method: PweMethod,
) -> AuthFrameTx {
    let mut body = ArrayVec::new();
    body.extend(group_id.to_le_bytes());
    if pwe_method == PweMethod::Loop {
        body.extend(anti_clogging_token.iter().copied());
    }
    body.extend(*scalar);
    body.extend(*element);
    if pwe_method == PweMethod::Direct && !anti_clogging_token.is_empty() {
        let length = u8::try_from(anti_clogging_token.len() + 1).expect("bounded token");
        body.extend([255, length, TOKEN_CONTAINER]);
        body.extend(anti_clogging_token.iter().copied());
    }
    let status_code = match pwe_method {
        PweMethod::Direct => SAE_HASH_TO_ELEMENT,
        PweMethod::Loop => SUCCESS,
    };
    AuthFrameTx { seq: 1, status_code, body }
}

pub fn write_confirm(send_confirm: u16, confirm: &[u8; 32]) -> AuthFrameTx {
    let mut body = ArrayVec::new();
    body.extend(send_confirm.to_le_bytes());
    body.extend(*confirm);
    AuthFrameTx { seq: 2, status_code: SUCCESS, body }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assert_matches::assert_matches;

    #[rustfmt::skip]
    const ECC_COMMIT_BODY: &[u8] = &[
        // group id
        19, 00,
        // scalar [0x1; 32]
        1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,
        // element [0x2; 64]
        2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,
        2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,
    ];

    #[rustfmt::skip]
    const ECC_COMMIT_BODY_WITH_ANTI_CLOGGING_TOKEN: &[u8] = &[
        // group id
        19, 00,
        // anti-clogging token
        4, 4, 4, 4, 4, 4, 4, 4,
        // scalar [0x1; 32]
        1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,
        // element [0x2; 64]
        2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,
        2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,
    ];

    #[rustfmt::skip]
    const ECC_CONFIRM_BODY: &[u8] = &[
        // send-confirm
        0x01, 0x00,
        // confirm [0x3; 32]
        3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,
    ];

    #[rustfmt::skip]
    const ECC_ACT_REQUIRED_BODY: &[u8] = &[
        // group id
        19, 00,
        // anti-clogging token [0x4; 8]
        4,4,4,4,4,4,4,4
    ];

    #[test]
    fn test_parse_commit() {
        let commit_msg = AuthFrameRx { seq: 1, status_code: SUCCESS, body: ECC_COMMIT_BODY };
        let parse_result = parse(&commit_msg);
        let commit = assert_matches!(parse_result, Ok(ParseSuccess::Commit(commit)) => commit);
        assert_eq!(commit.group_id, 19);
        assert_eq!(commit.scalar, &[1u8; 32][..]);
        assert_eq!(commit.element, &[2u8; 64][..]);
        assert!(commit.anti_clogging_token.is_none());
    }

    #[test]
    fn commit_with_anti_clogging_token() {
        let commit_msg = AuthFrameRx {
            seq: 1,
            status_code: SUCCESS,
            body: ECC_COMMIT_BODY_WITH_ANTI_CLOGGING_TOKEN,
        };
        let parse_result = parse(&commit_msg);
        let commit = assert_matches!(parse_result, Ok(ParseSuccess::Commit(commit)) => commit);
        assert_eq!(commit.group_id, 19);
        let anti_clogging_token = assert_matches!(commit.anti_clogging_token, Some(token) => token);
        assert_eq!(anti_clogging_token, &[0x4; 8]);
        assert_eq!(commit.scalar, &[1u8; 32][..]);
        assert_eq!(commit.element, &[2u8; 64][..]);
    }

    #[test]
    fn unknown_group_id_commit() {
        let mut body = ECC_COMMIT_BODY.to_vec();
        body[0] = 0xff; // not a real group
        let commit_msg = AuthFrameRx { seq: 1, status_code: SUCCESS, body: &body[..] };
        assert_matches!(parse(&commit_msg), Err(Error::UnsupportedGroup));
    }

    #[test]
    fn truncated_commit() {
        let commit_msg = AuthFrameRx { seq: 1, status_code: SUCCESS, body: &ECC_COMMIT_BODY[..20] };
        assert_matches!(parse(&commit_msg), Err(Error::Truncated));

        let commit_msg = AuthFrameRx { seq: 1, status_code: SUCCESS, body: &[] };
        assert_matches!(parse(&commit_msg), Err(Error::Truncated));
    }

    #[test]
    fn test_parse_confirm() {
        let confirm_msg = AuthFrameRx { seq: 2, status_code: SUCCESS, body: ECC_CONFIRM_BODY };
        let parse_result = parse(&confirm_msg);
        let confirm = assert_matches!(parse_result, Ok(ParseSuccess::Confirm(confirm)) => confirm);
        assert_eq!(confirm.send_confirm, 1);
        assert_eq!(confirm.confirm, &[3u8; 32][..]);
    }

    #[test]
    fn truncated_confirm() {
        let confirm_msg =
            AuthFrameRx { seq: 2, status_code: SUCCESS, body: &ECC_CONFIRM_BODY[..20] };
        assert_matches!(parse(&confirm_msg), Err(Error::Truncated));

        let confirm_msg = AuthFrameRx { seq: 2, status_code: SUCCESS, body: &[] };
        assert_matches!(parse(&confirm_msg), Err(Error::Truncated));
    }

    #[test]
    fn padded_confirm() {
        let mut body = ECC_CONFIRM_BODY.to_vec();
        body.push(0xff);
        let confirm_msg = AuthFrameRx { seq: 2, status_code: SUCCESS, body: &body[..] };
        assert_matches!(parse(&confirm_msg), Err(Error::TooLong));
    }

    #[test]
    fn test_parse_anti_clogging_token_required() {
        let act_required = AuthFrameRx {
            seq: 1,
            status_code: ANTI_CLOGGING_TOKEN_REQUIRED,
            body: ECC_ACT_REQUIRED_BODY,
        };
        let parse_result = parse(&act_required);
        let act = assert_matches!(parse_result, Ok(ParseSuccess::AntiCloggingToken(act)) => act);
        assert_eq!(act.group_id, 19);
        assert_eq!(act.anti_clogging_token, &[0x4; 8][..]);
    }

    #[test]
    fn truncated_anti_clogging_token() {
        let act_required =
            AuthFrameRx { seq: 1, status_code: ANTI_CLOGGING_TOKEN_REQUIRED, body: &[19, 00] };
        assert_matches!(parse(&act_required), Err(Error::InvalidToken));

        let act_required =
            AuthFrameRx { seq: 1, status_code: ANTI_CLOGGING_TOKEN_REQUIRED, body: &[19] };
        assert_matches!(parse(&act_required), Err(Error::Truncated));

        let act_required =
            AuthFrameRx { seq: 1, status_code: ANTI_CLOGGING_TOKEN_REQUIRED, body: &[] };
        assert_matches!(parse(&act_required), Err(Error::Truncated));
    }

    #[test]
    fn test_write_commit() {
        let auth_frame = write_commit(19, &[1u8; 32], &[2u8; 64], &[], PweMethod::Loop);
        assert_eq!(auth_frame.seq, 1);
        assert_eq!(auth_frame.status_code, SUCCESS);
        assert_eq!(&auth_frame.body[..], ECC_COMMIT_BODY);
    }

    #[test]
    fn test_write_commit_direct() {
        let auth_frame = write_commit(19, &[1u8; 32], &[2u8; 64], &[], PweMethod::Direct);
        assert_eq!(auth_frame.seq, 1);
        assert_eq!(auth_frame.status_code, SAE_HASH_TO_ELEMENT);
        assert_eq!(&auth_frame.body[..], ECC_COMMIT_BODY);
    }

    #[test]
    fn test_write_commit_with_anti_clogging_token() {
        let auth_frame = write_commit(19, &[1u8; 32], &[2u8; 64], &[4u8; 8], PweMethod::Loop);
        assert_eq!(auth_frame.seq, 1);
        assert_eq!(auth_frame.status_code, SUCCESS);
        assert_eq!(&auth_frame.body[..], ECC_COMMIT_BODY_WITH_ANTI_CLOGGING_TOKEN);
    }

    #[test]
    fn test_write_confirm() {
        let auth_frame = write_confirm(1, &[3u8; 32]);
        assert_eq!(auth_frame.seq, 2);
        assert_eq!(auth_frame.status_code, SUCCESS);
        assert_eq!(&auth_frame.body[..], ECC_CONFIRM_BODY);
    }

    #[test]
    fn test_h2e_token_container() {
        let auth_frame = write_commit(19, &[1; 32], &[2; 64], &[4; 8], PweMethod::Direct);
        assert_eq!(&auth_frame.body[..98], ECC_COMMIT_BODY);
        assert_eq!(&auth_frame.body[98..101], &[255, 9, 93]);
        let msg = assert_matches!(parse(&auth_frame.as_rx()), Ok(ParseSuccess::Commit(msg)) => msg);
        assert_eq!(msg.anti_clogging_token, Some(&[4; 8][..]));
        for bad in [&[255, 1, 93][..], &[255, 3, 93, 0], &[255, 2, 92, 0]] {
            assert_eq!(token(bad, PweMethod::Direct), Err(Error::InvalidToken));
        }
        assert_eq!(token(&[0; 255], PweMethod::Loop), Err(Error::InvalidToken));
    }
}
