// SPDX-License-Identifier: MIT

/// SYS_WIFI scan result byte 41. Never interpret an unknown value as open.
/// Values 0 and 1 retain their original meaning.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurity {
    Open = 0,
    Wpa2Personal = 1,
    WpaPersonal = 2,
    Wpa3Personal = 3,
    Transition = 4,
    WpaEnterprise = 5,
    Wpa2Enterprise = 6,
    Wpa3Enterprise = 7,
    Owe = 8,
    Protected = 255,
}

impl WifiSecurity {
    pub fn from_wire(code: u8) -> Self {
        match code {
            0 => Self::Open,
            1 => Self::Wpa2Personal,
            2 => Self::WpaPersonal,
            3 => Self::Wpa3Personal,
            4 => Self::Transition,
            5 => Self::WpaEnterprise,
            6 => Self::Wpa2Enterprise,
            7 => Self::Wpa3Enterprise,
            8 => Self::Owe,
            _ => Self::Protected,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::WpaPersonal => "WPA-PSK",
            Self::Wpa2Personal => "WPA2-PSK",
            Self::Wpa3Personal => "WPA3-SAE",
            Self::Transition => "WPA2-PSK / WPA3-SAE",
            Self::WpaEnterprise => "WPA-Enterprise",
            Self::Wpa2Enterprise => "WPA2-Enterprise",
            Self::Wpa3Enterprise => "WPA3-Enterprise",
            Self::Owe => "Enhanced Open (OWE)",
            Self::Protected => "Protected (unknown)",
        }
    }

    pub fn accepts(self, credential: &[u8]) -> bool {
        match self {
            Self::Open | Self::Owe => credential.is_empty(),
            Self::Wpa2Personal | Self::WpaPersonal => {
                // The standard names ASCII only. Routers take umlauts as well,
                // and other systems send them as UTF-8.
                (8..=63).contains(&credential.len()) && text(credential) || raw_key(credential)
            }
            Self::Wpa3Personal => sae_password(credential),
            // Either way in, depending on what the adapter can do
            Self::Transition => sae_password(credential) || raw_key(credential),
            _ => false,
        }
    }

    /// Profiles offered by the interactive station clients. A radio must
    /// explicitly support the advertised mode, including transition mode.
    pub fn station_profile(self) -> bool {
        matches!(self, Self::Open | Self::Wpa2Personal | Self::Wpa3Personal | Self::Transition)
    }

    /// The transition profile uses SAE with an adapter that is capable of it,
    /// otherwise WPA2. Windows drivers stay with WPA2 there for now. A failed
    /// SAE exchange never continues with WPA2.
    pub fn personal(self) -> bool {
        matches!(
            self,
            Self::WpaPersonal | Self::Wpa2Personal | Self::Wpa3Personal | Self::Transition
        )
    }
}

fn text(credential: &[u8]) -> bool {
    !credential.iter().any(u8::is_ascii_control) && core::str::from_utf8(credential).is_ok()
}
fn raw_key(credential: &[u8]) -> bool {
    credential.len() == 64 && credential.iter().all(u8::is_ascii_hexdigit)
}
fn sae_password(credential: &[u8]) -> bool {
    (1..=63).contains(&credential.len())
        && !credential.contains(&0)
        && core::str::from_utf8(credential).is_ok()
}

/// Borrowed elements include tag and length for the association validator.
/// Classification describes the advertisement, never driver capabilities.
#[derive(Debug, Default)]
pub struct Beacon<'a> {
    pub ssid: Option<&'a [u8]>,
    pub channel: Option<u8>,
    pub rsn: Option<&'a [u8]>,
    pub rsnxe: Option<&'a [u8]>,
    pub wpa: Option<&'a [u8]>,
    privacy: bool,
}

impl<'a> Beacon<'a> {
    pub fn parse(capabilities: u16, mut ies: &'a [u8]) -> Option<Self> {
        let mut b = Self {
            privacy: capabilities & 0x10 != 0,
            ..Self::default()
        };
        while !ies.is_empty() {
            let end = 2 + usize::from(*ies.get(1)?);
            let ie = ies.get(..end)?;
            let body = &ie[2..];
            match ie[0] {
                0 if body.len() > 32 || b.ssid.replace(body).is_some() => return None,
                3 if body.len() != 1 || b.channel.replace(body[0]).is_some() => return None,
                48 if b.rsn.replace(ie).is_some() => return None,
                244 if body.is_empty() || b.rsnxe.replace(ie).is_some() => return None,
                221 if body.starts_with(&[0, 0x50, 0xf2, 1]) && b.wpa.replace(ie).is_some() => {
                    return None
                }
                _ => {}
            }
            ies = &ies[end..];
        }
        Some(b)
    }

    pub fn security(&self) -> WifiSecurity {
        use WifiSecurity::*;
        match (self.rsn, self.wpa) {
            (Some(ie), _) => ie
                .get(2..)
                .and_then(|body| classify(body, true))
                .unwrap_or(Protected),
            (None, Some(ie)) if self.rsnxe.is_none() => ie
                .get(6..)
                .and_then(|body| classify(body, false))
                .unwrap_or(Protected),
            (None, None) if !self.privacy && self.rsnxe.is_none() => Open,
            _ => Protected,
        }
    }
}

fn number(bytes: &mut &[u8]) -> Option<u16> {
    let (n, tail) = bytes.split_at_checked(2)?;
    *bytes = tail;
    Some(u16::from_le_bytes([n[0], n[1]]))
}

fn suites(bytes: &mut &[u8], oui: &[u8]) -> Option<u32> {
    let count = usize::from(number(bytes)?);
    let (list, tail) = bytes.split_at_checked(count * 4)?;
    *bytes = tail;
    let mut mask = 0;
    for suite in list.chunks_exact(4) {
        if &suite[..3] == oui {
            mask |= 1u32.checked_shl(u32::from(suite[3])).unwrap_or(0);
        }
    }
    (mask != 0).then_some(mask)
}

fn classify(mut data: &[u8], rsn: bool) -> Option<WifiSecurity> {
    use WifiSecurity::*;
    let oui = if rsn {
        [0, 0x0f, 0xac]
    } else {
        [0, 0x50, 0xf2]
    };
    if number(&mut data)? != 1 || data.get(..3)? != oui {
        return None;
    }
    let group = *data.get(3)?;
    data = &data[4..];
    let pairwise = suites(&mut data, &oui)?;
    let akm = suites(&mut data, &oui)?;
    let caps = if data.is_empty() {
        0
    } else {
        number(&mut data)?
    };
    if !rsn {
        return match (data.is_empty(), akm) {
            (true, 2) => Some(WpaEnterprise),
            (true, 4) => Some(WpaPersonal),
            _ => None,
        };
    }
    if !data.is_empty() {
        let pmkids = usize::from(number(&mut data)?);
        data = data.get(16 * pmkids..)?;
        if !data.is_empty() && (data.len() != 4 || data[..3] != oui) {
            return None;
        }
    }
    let has = |id: u32| akm & (1u32 << id) != 0;
    let psk = has(2) || has(4) || has(6);
    let sae = has(8) || has(9);
    let enterprise = has(1) || has(3) || has(5) || has(11) || has(12) || has(13);
    let capable = caps & (1 << 7) != 0;
    let required = caps & (1 << 6) != 0;
    let modern = capable
        && matches!(group, 4 | 8 | 9 | 10)
        && pairwise & ((1 << 4) | (1 << 8) | (1 << 9) | (1 << 10)) != 0;
    if required && !capable || enterprise && (psk || sae) {
        return None;
    }
    Some(if has(18) {
        if modern && required && !enterprise && !psk && !sae {
            Owe
        } else {
            Protected
        }
    } else if sae {
        match (modern, psk, required) {
            (true, true, _) => Transition,
            (true, false, true) => Wpa3Personal,
            // Nobody can use SAE there, but plain WPA2 is a complete offer.
            (false, true, false)
                if has(2) && matches!(group, 2 | 4) && pairwise & (1 << 4) != 0 =>
            {
                Wpa2Personal
            }
            _ => Protected,
        }
    } else if psk {
        Wpa2Personal
    } else if enterprise && modern && required && (has(5) || has(12) || has(13)) {
        Wpa3Enterprise
    } else if enterprise {
        Wpa2Enterprise
    } else {
        Protected
    })
}

/// Resolve a network name without guessing security from password length.
/// The caller filters by exact SSID and supplies (security, RSSI) in scan order.
/// A mixed set requires explicit selection of the BSSID in the Wi-Fi menu.
pub fn select_station(
    networks: impl Iterator<Item = (WifiSecurity, i8)>,
) -> Result<Option<usize>, AmbiguousProfile> {
    let mut best = None;
    for (index, (security, rssi)) in networks.enumerate() {
        if let Some((_, mode, signal)) = best {
            if mode != security {
                return Err(AmbiguousProfile);
            }
            if signal >= rssi {
                continue;
            }
        }
        best = Some((index, security, rssi));
    }
    Ok(best.map(|(index, _, _)| index))
}

#[derive(Debug, PartialEq, Eq)]
pub struct AmbiguousProfile;
