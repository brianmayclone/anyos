// SPDX-License-Identifier: MIT
//! API 77 managed station, 2.4 and 5 GHz, legacy rates in 20 MHz.
//! Layout references: Intel iwlwifi Linux v6.8 fw/api/{power,phy-ctxt,
//! datapath,mac,binding,sta,txq,tx}.h. No use of monitor-mode commands.
use super::{Info, Result};
use libwifi::{Beacon, WifiSecurity};

fn le32(out: &mut [u8], at: usize, n: u32) {
    out[at..at + 4].copy_from_slice(&n.to_le_bytes())
}

#[derive(Clone, Copy)]
pub(in super::super) struct Target {
    pub peer: [u8; 6],
    pub channel: u8,
    pub security: WifiSecurity,
    name: [u8; 32],
    len: usize,
    interval: u16,
    period: u8,
    count: u8,
    tsf: u64,
    gp2: u32,
    rates: u16,
    /// Every rate the AP receives, basic or not.
    supported: u16,
    pub(super) tx_rate: u32,
    caps: u16,
}

impl Target {
    // Caller has already checked RX CRC/overrun and the channel map.
    pub fn parse(frame: &[u8], channel: u8, gp2: u32) -> Option<Self> {
        if frame.len() < 36
            || frame[0] != 0x80
            || frame[1] & 0x47 != 0
            || frame[4..10] != [255; 6]
            || frame[10..16] != frame[16..22]
            || frame[10] & 1 != 0
            || frame[10..16] == [0; 6]
            || !libwifi::client_channel(channel)
        {
            return None;
        }
        let caps = u16::from_le_bytes([frame[34], frame[35]]);
        let interval = u16::from_le_bytes([frame[32], frame[33]]);
        let mut ies = &frame[36..];
        let beacon = Beacon::parse(caps, ies)?;
        let ssid = beacon.ssid?;
        if caps & 3 != 1
            || interval == 0
            || ssid.is_empty()
            || ssid.iter().all(|&b| b == 0)
            || beacon.channel.is_some_and(|c| c != channel)
        {
            return None;
        }
        let mut name = [0; 32];
        name[..ssid.len()].copy_from_slice(ssid);
        let mut tim = None;
        let mut supported = false;
        let mut rates = 0u16;
        let mut all = 0u16;
        const LEGACY: [u8; 12] = [2, 4, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108];
        while !ies.is_empty() {
            let item = ies.get(2..2 + usize::from(*ies.get(1)?))?;
            match ies[0] {
                5 => {
                    if tim.is_some() || item.len() < 4 || item[0] >= item[1] {
                        return None;
                    }
                    tim = Some((item[0], item[1]));
                }
                1 | 50 => {
                    if ies[0] == 1 {
                        if supported || !(1..=8).contains(&item.len()) {
                            return None;
                        }
                        supported = true;
                    }
                    for &r in item {
                        // Membership selectors such as "HT only" are no rates.
                        // A required one keeps a legacy station out.
                        let index = LEGACY.iter().position(|&rate| rate == r & 127);
                        if r & 128 != 0 {
                            rates |= 1 << index?;
                        }
                        all |= index.map_or(0, |i| 1 << i);
                    }
                }
                37 | 60 => return None, // channel switch pending
                61 if item.first() != Some(&channel) => return None,
                _ => {}
            }
            ies = &ies[item.len() + 2..];
        }
        let (count, period) = tim?;
        if channel > 14 {
            all &= !15;
        }
        rates &= all;
        if !supported || rates == 0 {
            return None;
        }
        // TX_CMD v9 encodes CCK and OFDM separately (fw/api/rs.h).
        // Select the lowest basic bitrate, not the lowest bitmap index:
        // 6 and 9 Mbps OFDM precede 11 Mbps CCK on the air.
        let index = (0..LEGACY.len())
            .filter(|&i| rates & (1 << i) != 0)
            .min_by_key(|&i| LEGACY[i])? as u32;
        let tx_rate = if index < 4 {
            index
        } else {
            (1 << 8) | (index - 4)
        };
        Some(Self {
            peer: frame[16..22].try_into().ok()?,
            channel,
            security: beacon.security(),
            name,
            len: ssid.len(),
            interval,
            period,
            count,
            tsf: u64::from_le_bytes(frame[24..32].try_into().ok()?),
            gp2,
            rates,
            supported: all,
            tx_rate,
            caps,
        })
    }

    pub fn matches(&self, peer: [u8; 6], ch: u8, name: &[u8], security: WifiSecurity) -> bool {
        self.peer == peer
            && self.channel == ch
            && &self.name[..self.len] == name
            && self.security == security
    }

    // MAC_CONTEXT v5, MAC0/TSF0. Association only after an accepted AID.
    pub fn mac(&self, local: [u8; 6], aid: Option<u16>) -> Result<[u8; 148]> {
        if local == [0; 6]
            || local[0] & 1 != 0
            || local == self.peer
            || aid.is_some_and(|n| !(1..=2007).contains(&n))
        {
            return Err("Intel WLAN invalid station identity");
        }
        let mut b = [0; 148];
        le32(&mut b, 4, if aid.is_some() { 2 } else { 1 });
        le32(&mut b, 8, 5); // infrastructure station
        b[16..22].copy_from_slice(&local);
        b[24..30].copy_from_slice(&self.peer);
        // Acknowledgement rates: every mandatory rate below the lowest basic
        // one has to be available as well.
        let cck = u32::from(self.rates & 15);
        let below = match cck.trailing_zeros() {
            0 | 1 => 1,
            2 => 3,
            3 => 7,
            _ => 15,
        };
        le32(&mut b, 32, cck | below);
        let ofdm = u32::from(self.rates >> 4);
        let mandatory = match ofdm.trailing_zeros() {
            0..=2 => 1,
            3..=4 => 5,
            _ => 21,
        };
        le32(&mut b, 36, ofdm | mandatory);
        le32(&mut b, 44, u32::from((self.caps >> 5) & 1));
        le32(&mut b, 48, u32::from((self.caps >> 10) & 1));
        // Host SoftMAC handles decryption. Keep multicast for ARP/DHCP.
        le32(&mut b, 52, if aid.is_some() { 0x1c } else { 0x5c });
        for ac in 0..4 {
            let base = 60 + ac * 8;
            b[base..base + 6].copy_from_slice(&[15, 0, 255, 3, 2, 2 << ac]);
        }
        let interval = u32::from(self.interval);
        le32(&mut b, 116, interval);
        le32(&mut b, 124, interval * u32::from(self.period));
        le32(&mut b, 132, 10); // matches net::wifi::build_assoc_request
        if let Some(id) = aid {
            let elapsed = u64::from(self.count) * u64::from(interval) * 1024;
            le32(&mut b, 100, 1);
            le32(&mut b, 104, self.gp2.wrapping_add(elapsed as u32));
            b[108..116].copy_from_slice(&self.tsf.wrapping_add(elapsed).to_le_bytes());
            le32(&mut b, 136, u32::from(id));
            le32(&mut b, 140, self.gp2);
        }
        Ok(b)
    }
}

/// Platform transmit policy copied out of ACPI. Without a profile the
/// firmware keeps the limits from its own NVM and regulatory database.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(in super::super) struct Board {
    /// Two chains of 11 sub-bands in units of 1/8 dBm.
    pub chains: Option<[u8; 22]>,
    /// Table revision word followed by eight profiles of three bands.
    pub regional: Option<(u32, [u8; 72])>,
}
impl Board {
    pub fn from_acpi(raw: &[u8; 95]) -> Self {
        let mut chains = [0; 22];
        chains.copy_from_slice(&raw[..22]);
        let mut table = [0; 72];
        table.copy_from_slice(&raw[23..]);
        Self {
            chains: Some(chains),
            regional: (raw[22] != 0).then_some((u32::from(raw[22] == 2), table)),
        }
    }
}

pub(super) struct Config {
    pub antenna: [u8; 4],
    pub power: Option<([u8; 112], usize)>,
    pub regional: Option<([u8; 104], usize)>,
    pub keepalive: [u8; 40],
    pub rates: [u8; 28],
    pub phy: [u8; 32],
    pub rlc: [u8; 32],
    pub mac: [u8; 148],
    pub binding: [u8; 28],
    pub station: [u8; 48],
}

impl Config {
    /// `tables`: fields for 6 GHz, and the number of regional profiles
    pub fn new(
        info: Info,
        board: Board,
        (six_ghz, regions): (bool, usize),
        local: [u8; 6],
        bss: &Target,
    ) -> Result<Self> {
        if !(1..=3).contains(&info.tx) || !(1..=3).contains(&info.rx) {
            return Err("Intel WLAN invalid chain limits");
        }
        let mut cmd = Self {
            antenna: info.tx.to_le_bytes(),
            power: None,
            regional: None,
            keepalive: [0; 40],
            rates: [0; 28],
            phy: [0; 32],
            rlc: [0; 32],
            mac: bss.mac(local, None)?,
            binding: [0; 28],
            station: [0; 48],
        };
        // REDUCE_TX_POWER mode SET_CHAINS, BIOS units of 1/8 dBm. Version 5
        // has five sub-bands, version 6 has eleven and a second table for
        // concurrent dual-band that stays empty.
        let (bands, size) = if six_ghz { (11, 112) } else { (5, 44) };
        cmd.power = board.chains.map(|limits| {
            let mut power = [0; 112];
            le32(&mut power, 0, 2);
            for (chain, limits) in limits.chunks_exact(11).enumerate() {
                for (i, &limit) in limits[..bands].iter().enumerate() {
                    power[16 + (chain * bands + i) * 2] = limit
                }
            }
            (power, size)
        });
        // PER_CHAIN_LIMIT_OFFSET v2, v4 and v5: SET_TABLES, three or eight
        // profiles of two or three bands (le16 maximum, chain A, chain B), then the
        // South Korea selector.
        cmd.regional = board.chains.and(board.regional).map(|(korea, table)| {
            let mut out = [0; 104];
            let bands = if six_ghz { 3 } else { 2 };
            for (profile, values) in table.chunks_exact(9).take(regions).enumerate() {
                for (i, band) in values.chunks_exact(3).take(bands).enumerate() {
                    let at = 4 + (profile * bands + i) * 4;
                    out[at] = band[0];
                    out[at + 2] = band[1];
                    out[at + 3] = band[2];
                }
            }
            let end = 4 + regions * bands * 4;
            le32(&mut out, end, korea);
            (out, end + 4)
        });
        // MAC_PM_POWER_TABLE v1, MAC 0, power save off. The firmware uses
        // the keep-alive period even for a constantly awake station.
        cmd.keepalive[6] = 25;
        // TLC_MNG_CONFIG v4: the firmware picks data rates among the legacy
        // rates of the AP. Station 0, 20 MHz, all valid transmit chains.
        cmd.rates[6] = info.tx as u8;
        cmd.rates[10..12].copy_from_slice(&bss.supported.to_le_bytes());
        // PHY_CONTEXT v4 uses a separate DATA_PATH RLC_CONFIG v2.
        le32(&mut cmd.phy, 4, 1);
        le32(&mut cmd.phy, 8, u32::from(bss.channel));
        cmd.phy[12] = u8::from(bss.channel <= 14); // PHY_BAND_24 or PHY_BAND_5
        let chains = info.rx.count_ones();
        le32(&mut cmd.rlc, 4, info.rx << 1 | chains << 10 | chains << 12);
        // Binding 0 connects MAC 0 and PHY 0. No second MAC or LMAC.
        le32(&mut cmd.binding, 4, 1);
        cmd.binding[12..20].fill(0xff);
        // ADD_STA v12. AP is link station zero, aggregation disabled.
        cmd.station[2..4].fill(0xff);
        cmd.station[8..14].copy_from_slice(&bss.peer);
        Ok(cmd)
    }
}
