// Copyright 2018, 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// Black-box driver for the production supplicant. Inputs are synthetic.
use hmac::{Hmac, KeyInit, Mac};
use wpa_core::{
    AUTH_TIMEOUT_MS, Action, ActionId, Association, AssociationId, CONFIRM_TIMEOUT_MS, Cipher,
    ConfigError, Disposition, EntropyError, Error, Failure, GTK_HISTORY_CAPACITY, KeyType,
    MAX_EAPOL_LEN, MIC_HOLD_MS, MichaelMicFailureOutcome, Mode, NonceSource, Pmk, RETRY_MS,
    RX_CAPACITY, Status, Submission, Supplicant,
};

mod common;
use common::{AP, CCMP, MODES, STA, fixture, prefix, raw_pmk, roam_ap, vector};

fn config(mode: Mode) -> Association {
    Association::new(mode, STA, AP, raw_pmk(), &fixture(mode, "ie"), None).unwrap()
}

#[derive(Default)]
struct TestSource(u8);
impl NonceSource for TestSource {
    fn fill_nonce(&mut self, nonce: &mut [u8; 32]) -> Result<(), EntropyError> {
        nonce.copy_from_slice(&vector("snonce"));
        nonce[0] ^= self.0;
        self.0 = self.0.wrapping_add(1);
        Ok(())
    }
}

struct Driver {
    core: Supplicant<TestSource>,
    id: AssociationId,
    mode: Mode,
    trace: String,
    now: u64,
}

impl Driver {
    fn new(mode: Mode) -> Self {
        Self::with_config(mode, config(mode))
    }

    fn with_config(mode: Mode, config: Association) -> Self {
        let mut core = Supplicant::new(TestSource::default()).unwrap();
        let id = core.start(config, 0).unwrap();
        Self {
            core,
            id,
            mode,
            trace: prefix(mode).into(),
            now: 0,
        }
    }

    fn receive(&mut self, bytes: &[u8]) -> Result<Disposition, Error> {
        self.core.receive(self.id, bytes, self.now)
    }

    fn fixture(&self, name: &str) -> Vec<u8> {
        vector(&format!("{}_{name}", self.trace))
    }

    fn accept(&mut self, name: &str) {
        assert_eq!(
            self.receive(&self.fixture(name)),
            Ok(Disposition::Accepted),
            "{name} {:?}",
            self.mode
        );
    }

    fn discard(&mut self, data: &[u8]) {
        assert_eq!(self.receive(data), Ok(Disposition::Discarded));
        assert!(self.core.pending().is_none());
    }

    fn token(&self) -> ActionId {
        self.core.pending().unwrap().0
    }

    fn tx(&self) -> &[u8] {
        let (_, Action::Transmit(bytes)) = self.core.pending().expect("pending") else {
            panic!("expected TX")
        };
        bytes
    }

    fn confirm(&mut self) {
        assert!(!self.core.ready());
        self.core
            .confirm(self.token(), Submission::Submitted, self.now)
            .unwrap();
    }

    fn expect_tx(&mut self, name: &str) {
        assert_eq!(self.tx(), self.fixture(name), "{name} {:?}", self.mode);
        self.confirm();
    }

    fn expect_key(&mut self, kind: KeyType, slot: u8, key: &[u8], rsc: [u8; 8]) {
        let (_, Action::Install(action)) = self.core.pending().expect("pending") else {
            panic!("expected install")
        };
        assert_eq!(action.kind, kind);
        assert_eq!(action.cipher, self.mode.cipher());
        assert_eq!(action.index, slot);
        assert_eq!(action.rsc, rsc);
        assert_eq!(action.bytes().len(), key.len());
        assert_eq!(action.bytes()[..16], key[..16]);
        if action.cipher == Cipher::Tkip {
            assert_ne!(key[16..24], key[24..]);
            assert_eq!(action.bytes()[16..24], key[24..]);
            assert_eq!(action.bytes()[24..], key[16..24]);
        }
        self.confirm();
    }

    #[cfg(feature = "pmf")]
    fn expect_igtk(&mut self, slot: u16, name: &str, ipn: &str) {
        let (_, Action::InstallIgtk(key)) = self.core.pending().expect("pending") else {
            panic!("expected IGTK")
        };
        assert_eq!(key.key_id, slot);
        assert_eq!(key.ipn.as_slice(), self.fixture(ipn));
        assert_eq!(key.bytes().as_slice(), self.fixture(name));
        self.confirm();
    }

    fn start_exchange(&mut self) {
        self.accept("m1");
        self.expect_tx("m2");
        assert!(!self.core.ready());
    }

    fn complete(&mut self) {
        self.start_exchange();
        self.finish_exchange();
    }

    fn finish_exchange(&mut self) {
        self.accept("m3");
        let wpa1 = matches!(self.mode, Mode::Wpa1(_));
        assert_eq!(
            self.core.status(),
            if wpa1 {
                Status::Authenticating
            } else {
                Status::Established
            }
        );
        self.expect_tx("m4");
        let rsc = vector("initial_rsc").try_into().unwrap();
        self.expect_key(
            KeyType::Pairwise,
            0,
            &self.fixture("ptk")[32..],
            if wpa1 { rsc } else { [0; 8] },
        );
        if wpa1 {
            assert!(!self.core.ready());
            assert!(self.core.pending().is_none());
            self.accept("group");
        }
        self.expect_key(KeyType::Group, 1, &self.fixture("gtk"), rsc);
        #[cfg(feature = "pmf")]
        if self.mode.requires_pmf() {
            self.expect_igtk(4, "igtk", "ipn");
        }
        if wpa1 {
            self.expect_tx("group_reply");
        }
        assert!(self.core.ready());
        assert_eq!(self.core.status(), Status::Established);
    }

    fn renew(&mut self) {
        self.accept("rekey");
        let rsc = vector("rotated_rsc").try_into().unwrap();
        self.expect_key(KeyType::Group, 2, &self.fixture("newgtk"), rsc);
        #[cfg(feature = "pmf")]
        if self.mode.requires_pmf() {
            self.expect_igtk(5, "newigtk", "newipn");
        }
        self.expect_tx("rekey_reply");
        assert!(self.core.ready());
    }
}

// Re-sign public fixtures for replay and authenticated mutation tests.
fn resign(mode: Mode, bytes: &mut [u8], replay: u64) {
    let ptk = fixture(mode, "ptk");
    bytes[9..17].copy_from_slice(&replay.to_be_bytes());
    bytes[81..97].fill(0);
    let mic: [u8; 16] = match mode.cipher() {
        #[cfg(feature = "owe")]
        Cipher::Ccmp128 if mode == Mode::Owe => {
            let mut mac = Hmac::<sha2::Sha256>::new_from_slice(&ptk[..16]).unwrap();
            mac.update(bytes);
            mac.finalize().into_bytes()[..16].try_into().unwrap()
        }
        #[cfg(feature = "pmf")]
        Cipher::Ccmp128 if matches!(bytes[6] & 7, 0 | 3) => {
            let mut mac = cmac::Cmac::<aes::Aes128>::new_from_slice(&ptk[..16]).unwrap();
            mac.update(bytes);
            mac.finalize().into_bytes().into()
        }
        Cipher::Ccmp128 => {
            let mut mac = Hmac::<sha1::Sha1>::new_from_slice(&ptk[..16]).unwrap();
            mac.update(bytes);
            mac.finalize().into_bytes()[..16].try_into().unwrap()
        }
        Cipher::Tkip => {
            let mut mac = Hmac::<md5::Md5>::new_from_slice(&ptk[..16]).unwrap();
            mac.update(bytes);
            mac.finalize().into_bytes().into()
        }
    };
    bytes[81..97].copy_from_slice(&mic);
}

#[test]
fn recovery_preserves_the_typed_failure() {
    use core::error::Error as _;

    fn check_error<E: core::error::Error + Send + Sync + 'static>() {}
    check_error::<ConfigError>();
    check_error::<EntropyError>();
    check_error::<Failure>();
    check_error::<Error>();

    let mut d = Driver::new(CCMP);
    let error = d.core.tick(AUTH_TIMEOUT_MS).unwrap_err();
    let cause = error.source().unwrap();
    assert_eq!(
        cause.downcast_ref::<Failure>(),
        Some(&Failure::AuthenticationTimeout)
    );
    assert!(cause.source().is_none());
    assert!(d.core.cancel(d.id).unwrap_err().source().is_none());
}

#[test]
fn all_modes_initial_exchange_and_group_renewal() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        d.complete();
        d.discard(&fixture(mode, "m3"));
        d.renew();
        d.discard(&fixture(mode, "rekey"));
        let mut retry = fixture(mode, "rekey");
        retry[65] += 1;
        resign(mode, &mut retry, 5);
        assert_eq!(d.receive(&retry), Ok(Disposition::Accepted));
        assert_eq!(d.tx()[16], 5);
        d.confirm();
        assert!(d.core.ready());
    }
}

#[test]
fn passphrase_path() {
    let config = Association::new(
        CCMP,
        STA,
        AP,
        Pmk::derive(b"password", b"IEEE").unwrap(),
        &vector("derived_ie"),
        None,
    )
    .unwrap();
    let mut d = Driver::with_config(CCMP, config);
    d.trace = "derived".into();
    d.complete();
}

#[test]
fn wrong_credential_does_not_install() {
    let config =
        Association::new(CCMP, STA, AP, Pmk::new([5; 32]), &fixture(CCMP, "ie"), None).unwrap();
    let mut d = Driver::with_config(CCMP, config);
    d.accept("m1");
    assert_ne!(d.tx(), fixture(CCMP, "m2"));
    d.confirm();
    d.discard(&fixture(CCMP, "m3"));
    assert_eq!(
        d.core.tick(AUTH_TIMEOUT_MS),
        Err(Error::Recovery(Failure::AuthenticationTimeout))
    );
    assert!(!d.core.ready());
}

#[path = "cases/lifecycle.rs"]
mod lifecycle;
#[path = "cases/malformed.rs"]
mod malformed;
#[cfg(feature = "owe")]
#[path = "cases/owe.rs"]
mod owe;
#[cfg(feature = "pmf")]
#[path = "cases/pmf.rs"]
mod pmf;
#[path = "cases/protocol.rs"]
mod protocol;
#[path = "cases/roaming.rs"]
mod roaming;
#[cfg(feature = "wpa3")]
#[path = "cases/wpa3.rs"]
mod wpa3;
