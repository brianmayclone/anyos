// SPDX-License-Identifier: MIT
//! Ways into a network with a Windows driver. For WPA3 the driver sends the
//! frames of the SAE exchange and asks for their contents. Since WDI 1.1.8.
use super::{
    context, cx,
    wdf::Host,
    wdi::{find, nonce, word, words, Body, Source},
};
use crate::net::wifi::{self, BssInfo, Refusal};
use alloc::boxed::Box;
use libwifi::{
    station::{
        driver_sae::{DriverSae, Step},
        Error, Prepared, Target,
    },
    wpa_core::{Cipher, Igtk, Mode},
    WifiSecurity,
};

/// The driver needs something for the exchange.
pub(super) const NEEDED: u16 = 134;
/// The answer, over the entrance for urgent requests
pub(super) const ANSWER: u16 = 135;

const BSSID: u16 = 0x02;
const INDICATION: u16 = 0x14b;
const STATUS: u16 = 0x14c;
const COMMIT_FRAME: u16 = 0x14d;
const CONFIRM_FRAME: u16 = 0x14e;
const REQUEST: u16 = 0x14f;
const COMMIT: u16 = 0x150;
const CONFIRM: u16 = 0x151;

pub(super) enum Way {
    Open,
    /// As asked for, and with protected management frames in case that the
    /// driver settles on them with the access point by itself
    Key(Prepared, Option<Box<Prepared>>),
    Sae(Box<DriverSae>),
}
impl Way {
    pub(super) fn find(id: u64, bss: &BssInfo, target: Target, key: &[u8]) -> Result<Self, &'static str> {
        let (name, advert) = (target.ssid, target.beacon);
        let way = context::outside(|| match bss.security {
            WifiSecurity::Open => Ok(Self::Open),
            WifiSecurity::Wpa3Personal => DriverSae::start(target, key, &mut (nonce as Source))
                .map(|sae| Self::Sae(Box::new(sae))),
            _ => target.personal(key, || true).map(|asked| {
                let other = (!asked.protects_management())
                    .then(|| target.psk(Mode::Wpa2Pmf, key, || true).ok().map(Box::new))
                    .flatten();
                Self::Key(asked, other)
            }),
        });
        way.map_err(|why| {
            let (reason, text) = match why {
                _ if advert.ssid != Some(name) => {
                    (Refusal::Name, "network announces another name")
                }
                _ if advert.security() != bss.security => {
                    (Refusal::Protection, "network announces another protection")
                }
                Error::Credential => (Refusal::Password, "password does not fit the network"),
                _ => (Refusal::Unsupported, "network demands a protection that is not supported"),
            };
            wifi::refuse(id, reason);
            text
        })
    }
    /// Sign-in, cipher, cipher of group frames, protected management frames
    pub(super) fn profile(&self) -> (u32, u32, u32, bool) {
        match self {
            Self::Open => (1, 0, 0, false),
            Self::Key(p, _) => {
                (7, 4, if p.group_cipher() == Cipher::Tkip { 2 } else { 4 }, p.protects_management())
            }
            Self::Sae(_) => (9, 4, 4, true),
        }
    }
    /// The keys to exchange after the association. The handshake repeats the
    /// security element of the association request. The driver builds it, so
    /// take it from there.
    pub(super) fn finish(self, element: Option<&[u8]>) -> Result<Option<Prepared>, Error> {
        let (mut asked, other) = match self {
            Self::Open => return Ok(None),
            Self::Key(p, other) => (p, other),
            Self::Sae(sae) => (sae.finish()?, None),
        };
        let Some(element) = element else {
            crate::serial_println!("NT driver: association request without a security element");
            return Ok(Some(asked));
        };
        if element == asked.ies() {
            return Ok(Some(asked));
        }
        crate::serial_println!("NT driver: security element of the driver: {:02x?}", element);
        let Err(why) = asked.adopt(element) else { return Ok(Some(asked)) };
        let mut other = *other.ok_or(why)?;
        other.adopt(element)?;
        Ok(Some(other))
    }
    /// Answer one question of the driver.
    pub(super) unsafe fn serve(
        &mut self,
        h: &'static Host,
        id: u64,
        peer: &[u8; 6],
        message: &[u8],
    ) -> Result<(), &'static str> {
        let fields = message.get(16..).unwrap_or(&[]);
        let Self::Sae(sae) = self else { return Ok(()) };
        if find(fields, BSSID).is_some_and(|b| b != peer) {
            return Ok(());
        }
        let kind = find(fields, INDICATION).map_or(u32::MAX, |v| word(v, 0));
        let frame = |field| find(fields, field).unwrap_or(&[]);
        let step = context::outside(|| match kind {
            0 => Step::Commit(sae.commit()),
            1 => sae.receive(frame(COMMIT_FRAME)),
            2 => sae.receive(frame(CONFIRM_FRAME)),
            4 => sae.repeat_confirm(),
            3 => {
                let status = word(frame(STATUS), 0);
                crate::serial_println!("NT driver: Wi-Fi WPA3 exchange failed with {}", status);
                // Errors that the frame of the peer or our check of it names
                Step::Rejected { password: matches!(status, 32 | 35) }
            }
            _ => Step::Wait,
        });
        let start = |request: u32| Body::default().add(BSSID, peer).add(REQUEST, &words(&[request]));
        let body = match step {
            Step::Wait => {
                crate::serial_println!("NT driver: Wi-Fi WPA3 question {} without an answer", kind);
                return Ok(());
            }
            Step::Commit(c) => {
                let fields = Body::default()
                    .add(0x152, &c.group.to_le_bytes())
                    .add(0x153, &c.scalar)
                    .add(0x154, &c.element);
                let token = Some(&c.token[..]).filter(|t| !t.is_empty());
                start(0).nest(COMMIT, fields.some(0x155, token))
            }
            Step::Confirm { number, confirm } => {
                let fields = Body::default().add(0x156, &number.to_le_bytes()).add(0x157, &confirm);
                start(1).nest(CONFIRM, fields)
            }
            Step::Accepted => start(3).add(STATUS, &words(&[0])),
            Step::Rejected { password } => {
                wifi::refuse(id, if password { Refusal::Handshake } else { Refusal::Association });
                if kind != 3 {
                    let _ = cx::command(h, ANSWER, false, &start(2).add(STATUS, &words(&[1])).0);
                }
                return Err("access point refused the WPA3 exchange");
            }
        };
        match cx::command(h, ANSWER, false, &body.0) {
            Ok(_) => Ok(()),
            Err(code) => {
                crate::serial_println!("NT driver: Wi-Fi WPA3 answer refused ({:#x})", code);
                Err("driver refused the WPA3 exchange")
            }
        }
    }
}

/// Key for management frames to everyone
pub(super) fn management_key(key: &Igtk) -> Body {
    // BIP, for receiving, as such a key
    let mut kind = words(&[6, 1]);
    kind.push(0);
    kind.extend(words(&[3]));
    Body::default()
        .add(0x4d, &words(&[key.key_id.into()]))
        .add(0x4e, &kind)
        .add(0x4f, &key.ipn)
        .add(0x51, key.bytes())
}

/// Whether the driver protects management frames, and whether it can WPA3
pub(super) fn abilities(fields: &[u8]) -> (bool, bool) {
    let flag = |outer, inner, at| {
        find(fields, outer).and_then(|f| find(f, inner)).and_then(|f| f.get(at)) == Some(&1)
    };
    let protects = flag(0x22, 0x11, 34);
    (protects, protects && flag(0x21, 0x0f, 51))
}
