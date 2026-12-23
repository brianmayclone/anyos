// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::frame::{MAX_TOKEN_LEN, token, write_commit, write_confirm};
use super::{
    AntiCloggingTokenMsg, AuthError, CommitMsg, ConfirmMsg, Key, PweMethod, RejectReason,
    SaeHandshake, SaeParameters, SaeUpdate, SaeUpdateSink, Timeout,
};
use crate::NonceSource;
use crate::wlan_fcg_crypto::{ecc::Group, fcg::FiniteCyclicGroup, hmac_utils};
use arrayvec::ArrayVec;
use p256::{ProjectivePoint, Scalar, elliptic_curve::PrimeField};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

struct SaeConfiguration {
    pwe_method: PweMethod,
    pwe: Zeroizing<ProjectivePoint>,
}

struct SerializedCommit {
    scalar: [u8; 32],
    element: [u8; 64],
}

type Kck = Zeroizing<[u8; 32]>;

struct SaeNew;

struct SaeCommitted {
    config: SaeConfiguration,
    rand: Zeroizing<Scalar>,
    commit: SerializedCommit,
    sync: u16,
    anti_clogging_token: ArrayVec<u8, MAX_TOKEN_LEN>,
}

struct SaeConfirmed {
    pwe_method: PweMethod,
    commit: SerializedCommit,
    peer_commit: SerializedCommit,
    kck: Kck,
    key: Option<Key>,
    sc: u16, // send confirm
    rc: u16, // receive confirm
    sync: u16,
}

// Keep the KCK and commits for a peer that missed our last confirm. The
// PMK is transferred exactly once to the caller when entering this state.
struct SaeAccepted(SaeConfirmed);

#[expect(clippy::enum_variant_names, reason = "preserve f33 SAE transition names")]
enum SaeHandshakeState {
    SaeNew(SaeCommitted),
    SaeCommitted(SaeCommitted),
    SaeConfirmed(SaeConfirmed),
    SaeAccepted(SaeAccepted),
    SaeFailed,
}

/// This enum is used in any place where an operation can either succeed, or result in silently
/// dropping the received frame.
enum FrameResult<T> {
    /// The frame was processed and the given output produced as a result.
    Proceed(T),
    /// The frame was incorrect and should be dropped silently.
    Drop,
}

// Fuchsia 7bf73f99761. Do not reduce a peer's scalar modulo the order.
// from_repr checks the upper bound and the array conversion checks the length.
fn parse_scalar(bytes: &[u8]) -> Option<Scalar> {
    let scalar = Scalar::from_repr(bytes.try_into().ok()?).into_option()?;
    (scalar != Scalar::ZERO && scalar != Scalar::ONE).then_some(scalar)
}

/// IEEE 802.11-2016 12.4.5.4
/// Returns the calculated pairwise key and peer commit, or Drop if the given peer scalar or
/// element is invalid.
fn process_commit(
    config: &SaeConfiguration,
    rand: &Scalar,
    commit: &SerializedCommit,
    peer_scalar: &[u8],
    peer_element: &[u8],
) -> FrameResult<(SerializedCommit, Kck, Key)> {
    let Some(scalar) = parse_scalar(peer_scalar) else {
        return FrameResult::Drop;
    };
    let Some(element) = Group.element_from_octets(peer_element) else {
        return FrameResult::Drop;
    };
    let Some(local_scalar) = parse_scalar(&commit.scalar) else {
        return FrameResult::Drop;
    };

    let multiple = Zeroizing::new(Group.scalar_op(&scalar, &config.pwe));
    let sum = Zeroizing::new(Group.elem_op(&multiple, &element));
    let element_k = Zeroizing::new(Group.scalar_op(rand, &sum));
    let Some(k) = Group.map_to_secret_value(&element_k) else {
        return FrameResult::Drop;
    };
    let keyseed = hmac_utils::hkdf_extract(&[0u8; 32], &k[..]);
    let sha_ctx = (scalar + local_scalar).to_bytes();
    let mut kck_and_pmk = Zeroizing::new([0; 64]);
    hmac_utils::kdf_hash_length(&keyseed[..], "SAE KCK and PMK", &sha_ctx, &mut kck_and_pmk[..]);
    let mut kck = Zeroizing::new([0; 32]);
    let mut pmk = Zeroizing::new([0; 32]);
    let mut pmkid = [0; 16];
    kck.copy_from_slice(&kck_and_pmk[..32]);
    pmk.copy_from_slice(&kck_and_pmk[32..]);
    pmkid.copy_from_slice(&sha_ctx[..16]);
    let peer_commit = SerializedCommit {
        scalar: scalar.to_bytes().into(),
        element: Group.element_to_octets(&element),
    };
    FrameResult::Proceed((peer_commit, kck, Key { pmk, pmkid }))
}

/// IEEE 802.11-2016 12.4.5.{5,6}
/// Computes the confirm value for sending or validating a confirm message.
fn compute_confirm(
    kck: &Kck,
    send_confirm: u16,
    commit1: &SerializedCommit,
    commit2: &SerializedCommit,
) -> Zeroizing<[u8; 32]> {
    hmac_utils::confirm(
        &kck[..],
        send_confirm,
        &[&commit1.scalar[..], &commit1.element[..], &commit2.scalar[..], &commit2.element[..]],
    )
}

/// Helper function to reject the authentication after too many retries.
fn check_sync(sync: u16) -> Result<(), RejectReason> {
    // IEEE says we should only fail if sync exceeds our limit, but failing on equality as well gives
    // MAX_RETRIES_PER_EXCHANGE slightly more obvious behavior.
    if sync >= super::MAX_RETRIES_PER_EXCHANGE { Err(RejectReason::TooManyRetries) } else { Ok(()) }
}

/// IEEE 802.11-2016 12.4.5.3
impl SaeNew {
    fn commit(
        config: SaeConfiguration,
        source: &mut impl NonceSource,
    ) -> Result<SaeCommitted, AuthError> {
        // Rejection sampling avoids modulo bias. Bound retries even for a
        // faulty entropy source. Never substitute deterministic randomness.
        let mut bytes = Zeroizing::new([0u8; 32]);
        let mut sample = || {
            source.fill_nonce(&mut bytes).map_err(|_| AuthError::Entropy)?;
            Ok::<_, AuthError>(parse_scalar(&bytes[..]).map(Zeroizing::new))
        };
        for _ in 0..4 {
            let Some(rand) = sample()? else { continue };
            let Some(mask) = sample()? else { continue };
            if *rand == *mask {
                return Err(AuthError::Entropy);
            }
            let scalar = *rand + *mask;
            if scalar == Scalar::ZERO || scalar == Scalar::ONE {
                continue;
            }
            let element = Group.inverse_op(Group.scalar_op(&mask, &config.pwe));
            let commit = SerializedCommit {
                scalar: scalar.to_bytes().into(),
                element: Group.element_to_octets(&element),
            };
            return Ok(SaeCommitted {
                config,
                rand,
                commit,
                sync: 0,
                anti_clogging_token: ArrayVec::new(),
            });
        }
        Err(AuthError::Entropy)
    }
}

/// IEEE 802.11-2016 12.4.8.6.4
impl SaeCommitted {
    fn send_first_commit(&self, sink: &mut SaeUpdateSink) {
        sink.push(SaeUpdate::SendFrame(write_commit(
            Group.group_id(),
            &self.commit.scalar,
            &self.commit.element,
            &self.anti_clogging_token,
            self.config.pwe_method,
        )));
        sink.push(SaeUpdate::ResetTimeout(Timeout::Retransmission));
    }

    fn handle_commit(
        &mut self,
        sink: &mut SaeUpdateSink,
        commit_msg: &CommitMsg<'_>,
        first: bool,
    ) -> Result<FrameResult<(SerializedCommit, Kck, Key)>, RejectReason> {
        if commit_msg.scalar == self.commit.scalar && commit_msg.element == self.commit.element {
            // Reflections must not advance state or reset the timer indefinitely.
            if !first {
                check_sync(self.sync)?;
                self.sync += 1;
                sink.push(SaeUpdate::ResetTimeout(Timeout::Retransmission));
            }
            return Ok(FrameResult::Drop);
        }
        let (peer_commit, kck, key) = match process_commit(
            &self.config,
            &self.rand,
            &self.commit,
            commit_msg.scalar,
            commit_msg.element,
        ) {
            FrameResult::Proceed(res) => res,
            FrameResult::Drop => return Ok(FrameResult::Drop),
        };
        let confirm = compute_confirm(&kck, 1, &self.commit, &peer_commit);
        if first {
            // We do not send our own commit unless we process the peer's successfully.
            sink.push(SaeUpdate::SendFrame(write_commit(
                Group.group_id(),
                &self.commit.scalar,
                &self.commit.element,
                &[],
                self.config.pwe_method,
            )));
        }
        sink.push(SaeUpdate::SendFrame(write_confirm(1, &confirm)));
        sink.push(SaeUpdate::ResetTimeout(Timeout::Retransmission));
        Ok(FrameResult::Proceed((peer_commit, kck, key)))
    }

    fn resend_last_frame(&mut self, sink: &mut SaeUpdateSink) -> Result<(), RejectReason> {
        check_sync(self.sync)?;
        self.sync += 1;
        self.send_first_commit(sink);
        Ok(())
    }

    fn handle_confirm(
        &mut self,
        sink: &mut SaeUpdateSink,
        _confirm_msg: &ConfirmMsg<'_>,
    ) -> Result<(), RejectReason> {
        self.resend_last_frame(sink)
    }

    fn handle_anti_clogging_token(
        &mut self,
        sink: &mut SaeUpdateSink,
        act_msg: &AntiCloggingTokenMsg<'_>,
    ) -> Result<(), RejectReason> {
        let Ok(token) = token(act_msg.anti_clogging_token, self.config.pwe_method) else {
            return Ok(());
        };
        self.anti_clogging_token.clear();
        self.anti_clogging_token
            .try_extend_from_slice(token)
            .map_err(|_| RejectReason::AuthFailed)?;
        self.resend_last_frame(sink)
    }

    fn handle_timeout(
        &mut self,
        sink: &mut SaeUpdateSink,
        timeout: Timeout,
    ) -> Result<(), RejectReason> {
        match timeout {
            Timeout::Retransmission => self.resend_last_frame(sink),
            Timeout::KeyExpiration => Err(RejectReason::KeyExpiration),
        }
    }
}

/// IEEE 802.11-2016 12.4.8.6.5
impl SaeConfirmed {
    fn handle_commit(
        &mut self,
        sink: &mut SaeUpdateSink,
        _commit_msg: &CommitMsg<'_>,
    ) -> Result<(), RejectReason> {
        // The peer did not receive our previous commit or confirm.
        check_sync(self.sync)?;
        // IEEE Std 802.11 does *not* specify that we verify the peer sent the same commit. We just
        // assume this to be the case.
        self.sync += 1;
        self.sc += 1;
        let confirm = compute_confirm(&self.kck, self.sc, &self.commit, &self.peer_commit);
        let group_id = Group.group_id();
        sink.push(SaeUpdate::SendFrame(write_commit(
            group_id,
            &self.commit.scalar,
            &self.commit.element,
            &[],
            self.pwe_method,
        )));
        sink.push(SaeUpdate::SendFrame(write_confirm(self.sc, &confirm)));
        sink.push(SaeUpdate::ResetTimeout(Timeout::Retransmission));
        Ok(())
    }

    fn handle_confirm(
        &mut self,
        sink: &mut SaeUpdateSink,
        confirm_msg: &ConfirmMsg<'_>,
    ) -> Result<FrameResult<()>, RejectReason> {
        let verifier =
            compute_confirm(&self.kck, confirm_msg.send_confirm, &self.peer_commit, &self.commit);
        if bool::from(confirm_msg.confirm.ct_eq(&verifier[..])) {
            sink.push(SaeUpdate::CancelTimeout(Timeout::Retransmission));
            sink.push(SaeUpdate::ResetTimeout(Timeout::KeyExpiration));
            self.rc = confirm_msg.send_confirm;
            // We use u16::MAX where IEEE specifies 2^16 - 1.
            self.sc = u16::MAX;
            sink.push(SaeUpdate::Success(self.key.take().ok_or(RejectReason::AuthFailed)?));
            Ok(FrameResult::Proceed(()))
        } else {
            Ok(FrameResult::Drop)
        }
    }

    fn handle_timeout(
        &mut self,
        sink: &mut SaeUpdateSink,
        timeout: Timeout,
    ) -> Result<(), RejectReason> {
        match timeout {
            Timeout::Retransmission => {
                // Resend our confirm message.
                check_sync(self.sync)?;
                self.sync += 1;
                self.sc += 1;
                let confirm = compute_confirm(&self.kck, self.sc, &self.commit, &self.peer_commit);
                sink.push(SaeUpdate::SendFrame(write_confirm(self.sc, &confirm)));
                sink.push(SaeUpdate::ResetTimeout(Timeout::Retransmission));
                Ok(())
            }
            Timeout::KeyExpiration => Err(RejectReason::KeyExpiration),
        }
    }
}

/// IEEE 802.11-2016 12.4.8.6.6
impl SaeAccepted {
    // This function does not return a FrameResult because there is no state transition in the
    // successful case.
    fn handle_confirm(
        &mut self,
        sink: &mut SaeUpdateSink,
        confirm_msg: &ConfirmMsg<'_>,
    ) -> Result<(), RejectReason> {
        check_sync(self.0.sync)?;
        // We use u16::MAX where IEEE specifies 2^16 - 1.
        if confirm_msg.send_confirm <= self.0.rc || confirm_msg.send_confirm == u16::MAX {
            return Ok(());
        }
        // If we fail to verify, the message is dropped silently.
        let verifier = compute_confirm(
            &self.0.kck,
            confirm_msg.send_confirm,
            &self.0.peer_commit,
            &self.0.commit,
        );
        if bool::from(confirm_msg.confirm.ct_eq(&verifier[..])) {
            self.0.rc = confirm_msg.send_confirm;
            self.0.sync += 1;
            let confirm =
                compute_confirm(&self.0.kck, self.0.sc, &self.0.commit, &self.0.peer_commit);
            sink.push(SaeUpdate::SendFrame(write_confirm(self.0.sc, &confirm)));
        }
        Ok(())
    }

    fn handle_timeout(&mut self, timeout: Timeout) -> Result<(), RejectReason> {
        match timeout {
            Timeout::Retransmission => Ok(()),
            Timeout::KeyExpiration => Err(RejectReason::KeyExpiration),
        }
    }
}

impl SaeHandshakeState {
    // Fuchsia's StateMachine owns the old state during a transition.
    // A failed exchange is terminal and holds no key material.
    fn replace_state(&mut self, f: impl FnOnce(Self) -> Self) {
        *self = f(core::mem::replace(self, Self::SaeFailed));
    }

    fn failed(sink: &mut SaeUpdateSink, reject: RejectReason) -> Self {
        sink.push(SaeUpdate::Reject(reject));
        Self::SaeFailed
    }

    fn initiate_sae(self, sink: &mut SaeUpdateSink) -> Self {
        match self {
            Self::SaeNew(state) => {
                state.send_first_commit(sink);
                Self::SaeCommitted(state)
            }
            _ => self,
        }
    }

    fn handle_commit(self, sink: &mut SaeUpdateSink, commit_msg: &CommitMsg<'_>) -> Self {
        let first = matches!(self, Self::SaeNew(_));
        match self {
            Self::SaeNew(mut state) | Self::SaeCommitted(mut state) => {
                match state.handle_commit(sink, commit_msg, first) {
                    Ok(FrameResult::Proceed((peer_commit, kck, key))) => {
                        let confirmed = SaeConfirmed {
                            pwe_method: state.config.pwe_method,
                            commit: state.commit,
                            peer_commit,
                            kck,
                            key: Some(key),
                            sc: 1,
                            rc: 0,
                            sync: state.sync,
                        };
                        Self::SaeConfirmed(confirmed)
                    }
                    // We always reject the authentication if the first commit is invalid.
                    Ok(FrameResult::Drop) if first => Self::failed(sink, RejectReason::AuthFailed),
                    Ok(FrameResult::Drop) => Self::SaeCommitted(state),
                    Err(reject) => Self::failed(sink, reject),
                }
            }
            Self::SaeConfirmed(mut state) => match state.handle_commit(sink, commit_msg) {
                Ok(()) => Self::SaeConfirmed(state),
                Err(reject) => Self::failed(sink, reject),
            },
            _ => self,
        }
    }

    fn handle_confirm(self, sink: &mut SaeUpdateSink, confirm_msg: &ConfirmMsg<'_>) -> Self {
        match self {
            Self::SaeCommitted(mut state) => match state.handle_confirm(sink, confirm_msg) {
                Ok(()) => Self::SaeCommitted(state),
                Err(reject) => Self::failed(sink, reject),
            },
            Self::SaeConfirmed(mut state) => match state.handle_confirm(sink, confirm_msg) {
                Ok(FrameResult::Proceed(())) => Self::SaeAccepted(SaeAccepted(state)),
                Ok(FrameResult::Drop) => Self::SaeConfirmed(state),
                Err(reject) => Self::failed(sink, reject),
            },
            Self::SaeAccepted(mut state) => match state.handle_confirm(sink, confirm_msg) {
                Ok(()) => Self::SaeAccepted(state),
                Err(reject) => Self::failed(sink, reject),
            },
            _ => self,
        }
    }

    fn handle_anti_clogging_token(
        mut self,
        sink: &mut SaeUpdateSink,
        act_msg: &AntiCloggingTokenMsg<'_>,
    ) -> Self {
        if let Self::SaeCommitted(state) = &mut self
            && let Err(reject) = state.handle_anti_clogging_token(sink, act_msg)
        {
            return Self::failed(sink, reject);
        }
        self
    }

    fn handle_timeout(mut self, sink: &mut SaeUpdateSink, timeout: Timeout) -> Self {
        let result = match &mut self {
            Self::SaeCommitted(state) => state.handle_timeout(sink, timeout),
            Self::SaeConfirmed(state) => state.handle_timeout(sink, timeout),
            Self::SaeAccepted(state) => state.handle_timeout(timeout),
            _ => Ok(()),
        };
        match result {
            Ok(()) => self,
            Err(reject) => Self::failed(sink, reject),
        }
    }
}

pub struct SaeHandshakeImpl(SaeHandshakeState, [u8; 16]);

impl SaeHandshakeImpl {
    pub fn new(
        params: SaeParameters<'_>,
        source: &mut impl NonceSource,
    ) -> Result<Self, AuthError> {
        let pwe = Group.generate_pwe(&params)?;
        let config = SaeConfiguration { pwe_method: params.pwe_method, pwe };
        let state = SaeNew::commit(config, source)?;
        // Public commit material distinguishes timer tokens across live attempts.
        let mut exchange = [0; 16];
        exchange.copy_from_slice(&state.commit.scalar[..16]);
        Ok(Self(SaeHandshakeState::SaeNew(state), exchange))
    }

    pub fn exchange_id(&self) -> [u8; 16] {
        self.1
    }

    pub fn reject(&mut self, sink: &mut SaeUpdateSink, reason: RejectReason) {
        if !matches!(self.0, SaeHandshakeState::SaeFailed) {
            self.0 = SaeHandshakeState::failed(sink, reason);
        }
    }
}

impl SaeHandshake for SaeHandshakeImpl {
    fn initiate_sae(&mut self, sink: &mut SaeUpdateSink) {
        self.0.replace_state(|state| state.initiate_sae(sink));
    }

    fn handle_commit(&mut self, sink: &mut SaeUpdateSink, commit_msg: &CommitMsg<'_>) {
        self.0.replace_state(|state| state.handle_commit(sink, commit_msg));
    }

    fn handle_confirm(&mut self, sink: &mut SaeUpdateSink, confirm_msg: &ConfirmMsg<'_>) {
        self.0.replace_state(|state| state.handle_confirm(sink, confirm_msg));
    }

    fn handle_anti_clogging_token(
        &mut self,
        sink: &mut SaeUpdateSink,
        act_msg: &AntiCloggingTokenMsg<'_>,
    ) {
        self.0.replace_state(|state| state.handle_anti_clogging_token(sink, act_msg));
    }

    fn handle_timeout(&mut self, sink: &mut SaeUpdateSink, timeout: Timeout) {
        self.0.replace_state(|state| state.handle_timeout(sink, timeout));
    }
}

// Most testing is done in sae/mod.rs, so we only test internal functions here.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::wlan_fcg_crypto::sae::{MacAddr, p256_order};
    use alloc::{vec, vec::Vec};
    use hex::FromHex;

    // IEEE Std 802.11-18/1104r0: "New Test Vectors for SAE" provides all of these values.
    // TEST_PWD is slightly modified by concatenating the password identifier field; IEEE Std
    // 802.11-2020 specifies that a password identifier may not be used with PWE generation by
    // looping.
    const TEST_STA_A: MacAddr = [0x82, 0x7b, 0x91, 0x9d, 0xd4, 0xb9];
    const TEST_STA_B: MacAddr = [0x1e, 0xec, 0x49, 0xea, 0x64, 0x88];

    const TEST_SSID: &str = "SSID in from 802.11-18/r1104r0";
    const TEST_PWD: &str = "mekmitasdigoatpsk4internet";
    const TEST_RAND_A: &str = "a906f61e4d3a5d4eb2965ff34cf917dd044445c878c17ca5d5b93786da9f83cf";
    const TEST_SCALAR_A: &str = "eb3bab1964e4a0ab05925ddf3339519138bc65d6cdc0f813dd6fd4344eb4bfe4";
    const TEST_ELEMENT_A: &str = "4b5c21597658f4e3eddfb4b99f25b4d6540f32ff1fd5c530c60a794448610bc6de3d92bdbbd47d935980ca6cf8988ab6630be6764c885ceb9793970f695217ee";
    const TEST_CONFIRM_A: &str = "12d9d5c78c500526d36c41dbc56aedf2914cedddd7cad4a58c48f83dbde9fc77";
    const TEST_RAND_B: &str = "a47d07bbd3d1b618b325dfde02413a450a90fd1ee1ac35f4d3856cc9cb77128c";
    const TEST_SCALAR_B: &str = "5564f045b2ea1e566cf1dd741f70d9be35d2df5b9a5502946ee03cf8dae27e1e";
    const TEST_ELEMENT_B: &str = "05b8430eb7a99e24877ce69baf3dc580e309633d6b385f83ee1c3ec3591f1a5393c06e805ddceb2fde50930dd7cfebb987c6ff9666af164eb5184d8e6662ed6a";
    const TEST_CONFIRM_B: &str = "02871cf906898b8060ec184143be77b8c08a8019b13eb6d0aef0d8383dfac2fd";
    const KEY_PMK: &str = "7aead86fba4c3221fc437f5f14d70d854ea5d5aac1690116793081eda4d557c5";
    const KEY_KCK: &str = "599d6f1e27548be8499dceed2feccf94818ce1c79f1b4eb3d6a53228a09bf3ed";
    const KEY_PMKID: &str = "40a09b6017cebf0072843b5352aa2b4f";

    fn make_ecc_config() -> SaeConfiguration {
        let params = SaeParameters {
            pwe_method: PweMethod::Loop,
            ssid: TEST_SSID.as_bytes(),
            password: TEST_PWD.as_bytes(),
            password_id: None,
            sta_a_mac: TEST_STA_A,
            sta_b_mac: TEST_STA_B,
        };
        SaeConfiguration { pwe_method: PweMethod::Loop, pwe: Group.generate_pwe(&params).unwrap() }
    }

    fn make_commit(scalar: &str, element: &str) -> SerializedCommit {
        SerializedCommit {
            scalar: FromHex::from_hex(scalar).unwrap(),
            element: FromHex::from_hex(element).unwrap(),
        }
    }

    fn expected_kck() -> Kck {
        Zeroizing::new(FromHex::from_hex(KEY_KCK).unwrap())
    }

    fn expected_key() -> Key {
        Key {
            pmk: Zeroizing::new(FromHex::from_hex(KEY_PMK).unwrap()),
            pmkid: FromHex::from_hex(KEY_PMKID).unwrap(),
        }
    }

    #[test]
    fn process_commit_success_sta_a() {
        let config = make_ecc_config();
        let commit_a = make_commit(TEST_SCALAR_A, TEST_ELEMENT_A);

        let rand_a = parse_scalar(&Vec::from_hex(TEST_RAND_A).unwrap()).unwrap();
        let scalar_b = Vec::from_hex(TEST_SCALAR_B).unwrap();
        let element_b = Vec::from_hex(TEST_ELEMENT_B).unwrap();

        let result = process_commit(&config, &rand_a, &commit_a, &scalar_b[..], &element_b[..]);
        let FrameResult::Proceed((_, kck, key)) = result else { panic!("invalid test commit") };

        assert_eq!(kck, expected_kck());
        assert_eq!(key, expected_key());
    }

    #[test]
    fn process_commit_success_sta_b() {
        let config = make_ecc_config();
        let commit_b = make_commit(TEST_SCALAR_B, TEST_ELEMENT_B);

        let rand_b = parse_scalar(&Vec::from_hex(TEST_RAND_B).unwrap()).unwrap();
        let scalar_a = Vec::from_hex(TEST_SCALAR_A).unwrap();
        let element_a = Vec::from_hex(TEST_ELEMENT_A).unwrap();

        let result = process_commit(&config, &rand_b, &commit_b, &scalar_a[..], &element_a[..]);
        let FrameResult::Proceed((_, kck, key)) = result else { panic!("invalid test commit") };

        assert_eq!(kck, expected_kck());
        assert_eq!(key, expected_key());
    }

    #[test]
    fn process_commit_fails_bad_peer_element() {
        let config = make_ecc_config();
        let commit_a = make_commit(TEST_SCALAR_A, TEST_ELEMENT_A);

        let rand_a = parse_scalar(&Vec::from_hex(TEST_RAND_A).unwrap()).unwrap();
        let scalar_b = Vec::from_hex(TEST_SCALAR_B).unwrap();
        let mut element_b = Vec::from_hex(TEST_ELEMENT_B).unwrap();
        element_b[0] += 1;

        let result = process_commit(&config, &rand_a, &commit_a, &scalar_b[..], &element_b[..]);
        assert!(matches!(result, FrameResult::Drop));
    }

    fn padded_valid_scalar() -> Vec<u8> {
        let mut scalar = vec![0u8];
        scalar.extend_from_slice(&Vec::from_hex(TEST_SCALAR_B).unwrap());
        scalar
    }

    #[test]
    fn process_commit_fails_out_of_range_or_malformed_peer_scalar() {
        let config = make_ecc_config();
        let commit_a = make_commit(TEST_SCALAR_A, TEST_ELEMENT_A);
        let rand_a = parse_scalar(&Vec::from_hex(TEST_RAND_A).unwrap()).unwrap();
        let element_b = Vec::from_hex(TEST_ELEMENT_B).unwrap();
        let mut order_plus_one = p256_order();
        order_plus_one[31] += 1;
        for bad_scalar in [
            &[][..],
            &[0; 31],
            &padded_valid_scalar(),
            &[0; 32],
            &Scalar::ONE.to_bytes(),
            &p256_order(),
            &order_plus_one,
            &[0xff; 32],
        ] {
            let result = process_commit(&config, &rand_a, &commit_a, bad_scalar, &element_b);
            assert!(matches!(result, FrameResult::Drop));
        }
    }

    #[test]
    fn process_commit_accepts_boundary_valid_peer_scalars() {
        let config = make_ecc_config();
        let commit_a = make_commit(TEST_SCALAR_A, TEST_ELEMENT_A);
        let rand_a = parse_scalar(&Vec::from_hex(TEST_RAND_A).unwrap()).unwrap();
        let element_b = Vec::from_hex(TEST_ELEMENT_B).unwrap();
        for valid_scalar in [Scalar::from(2u32), -Scalar::ONE] {
            let result =
                process_commit(&config, &rand_a, &commit_a, &valid_scalar.to_bytes(), &element_b);
            assert!(matches!(result, FrameResult::Proceed(_)));
        }
    }

    #[test]
    fn process_commit_rejects_identity_secret() {
        let config = make_ecc_config();
        let commit_a = make_commit(TEST_SCALAR_A, TEST_ELEMENT_A);
        let rand_a = parse_scalar(&Vec::from_hex(TEST_RAND_A).unwrap()).unwrap();
        let scalar = Scalar::from(2u32);
        let element = Group.inverse_op(Group.scalar_op(&scalar, &config.pwe));
        let result = process_commit(
            &config,
            &rand_a,
            &commit_a,
            &scalar.to_bytes(),
            &Group.element_to_octets(&element),
        );
        assert!(matches!(result, FrameResult::Drop));
    }

    #[test]
    fn committed_drops_unreduced_reflected_scalar_plus_order() {
        let config = make_ecc_config();
        // Construct a valid local commit with small scalar = 5 (rand = 2, mask = 3) so that
        // scalar + order < 2^256 still fits in 32 bytes while differing from commit.scalar.
        let mut scalar = 1u32;
        let state = SaeNew::commit(config, &mut |bytes: &mut [u8; 32]| {
            scalar += 1;
            *bytes = Scalar::from(scalar).to_bytes().into();
            Ok(())
        })
        .unwrap();
        let mut unreduced_scalar_bytes = p256_order();
        unreduced_scalar_bytes[31] += 5;
        assert_ne!(unreduced_scalar_bytes, state.commit.scalar);
        let reflected_element = state.commit.element;
        let forged_commit = CommitMsg {
            group_id: 19,
            scalar: &unreduced_scalar_bytes[..],
            element: &reflected_element[..],
            anti_clogging_token: None,
        };
        let mut handshake = SaeHandshakeImpl(SaeHandshakeState::SaeCommitted(state), [0; 16]);
        let mut sink = SaeUpdateSink::new();
        handshake.handle_commit(&mut sink, &forged_commit);
        assert!(sink.is_empty());
        assert!(matches!(handshake.0, SaeHandshakeState::SaeCommitted(_)));
    }

    #[test]
    fn test_compute_confirm() {
        let commit_a = make_commit(TEST_SCALAR_A, TEST_ELEMENT_A);
        let commit_b = make_commit(TEST_SCALAR_B, TEST_ELEMENT_B);
        let kck = expected_kck();

        let confirm_a = compute_confirm(&kck, 1, &commit_a, &commit_b);
        let expected_confirm_a = Vec::from_hex(TEST_CONFIRM_A).unwrap();
        assert_eq!(&confirm_a[..], expected_confirm_a);

        let confirm_b = compute_confirm(&kck, 1, &commit_b, &commit_a);
        let expected_confirm_b = Vec::from_hex(TEST_CONFIRM_B).unwrap();
        assert_eq!(&confirm_b[..], expected_confirm_b);
    }
}
