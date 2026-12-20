// SPDX-License-Identifier: MIT
//! One versioned, authenticated keyring record per user. Device details and
//! reconnection policy are bound to the corresponding controller and key.
use super::{BluetoothDevice, BluetoothPairing, Vec};
use anyos_std::sys::BluetoothSaved;
use libkeyring::{Error, Keyring};

const KEY: &str = "bluetooth/bonds-v1";
const SIZE: usize = 104;

pub struct Bond {
    pub info: BluetoothSaved,
    record: [u8; 30],
}
impl Drop for Bond {
    fn drop(&mut self) {
        wipe(&mut self.record)
    }
}
fn wipe(bytes: &mut [u8]) {
    for b in bytes {
        unsafe { core::ptr::write_volatile(b, 0) }
    }
}
struct Secret(Vec<u8>);
impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0)
    }
}
pub struct List {
    entries: Vec<Bond>,
    pub loaded: bool,
    pub failed: bool,
    next: usize,
    deadline: u32,
}
impl List {
    pub fn new(now: u32) -> Self {
        Self {
            entries: Vec::new(),
            loaded: false,
            failed: false,
            next: 0,
            deadline: now,
        }
    }
    pub fn publish(&self, active: Option<BluetoothPairing>) {
        let rows: Vec<_> = self
            .entries
            .iter()
            .map(|b| {
                let mut item = b.info.clone();
                item.phase = active
                    .filter(|p| p.address() == item.device.address)
                    .map_or(0, |p| p.phase());
                item
            })
            .collect();
        BluetoothSaved::publish(&rows);
    }
    pub fn devices(&self) -> Vec<BluetoothDevice> {
        self.entries.iter().map(|b| b.info.device.clone()).collect()
    }
    pub fn get(&self, addr: [u8; 6]) -> Option<&BluetoothSaved> {
        self.entries
            .iter()
            .find(|b| b.info.device.address == addr)
            .map(|b| &b.info)
    }
    fn load(&mut self) -> Option<()> {
        let mut keys = Keyring::connect().ok()?;
        let data = Secret(match keys.load(KEY) {
            Ok(v) => v,
            Err(Error::NotFound) => Vec::new(),
            _ => return None,
        });
        if data.0.len() % SIZE != 0 || data.0.len() > 8 * SIZE {
            return None;
        }
        let mut entries = Vec::new();
        for row in data.0.chunks_exact(SIZE) {
            let trusted = row[13] == 1;
            let name = core::str::from_utf8(row.get(36..36 + row[35] as usize)?)
                .ok()?
                .into();
            entries.push(Bond {
                record: row[..30].try_into().ok()?,
                info: BluetoothSaved {
                    device: BluetoothDevice {
                        name,
                        address: row[6..12].try_into().ok()?,
                        rssi: 0,
                        class_of_device: u32::from_le_bytes(row[30..34].try_into().ok()?),
                    },
                    trusted,
                    automatic: trusted && row[34] & 1 != 0,
                    favorite: row[34] & 2 != 0,
                    phase: 0,
                },
            });
        }
        self.entries = entries;
        Some(())
    }
    fn store(&self) -> Option<()> {
        if !self.loaded {
            return None;
        }
        let mut keys = Keyring::connect().ok()?;
        if self.entries.is_empty() {
            return keys.delete(KEY).ok();
        }
        let mut data = Secret(Vec::with_capacity(SIZE * self.entries.len()));
        data.0.resize(SIZE * self.entries.len(), 0);
        for (row, bond) in data.0.chunks_exact_mut(SIZE).zip(&self.entries) {
            let info = &bond.info;
            row[..30].copy_from_slice(&bond.record);
            row[30..34].copy_from_slice(&info.device.class_of_device.to_le_bytes());
            row[34] = info.automatic as u8 | (info.favorite as u8) << 1;
            let name = &info.device.name;
            let mut n = name.len().min(SIZE - 36);
            while !name.is_char_boundary(n) {
                n -= 1
            }
            row[35] = n as u8;
            row[36..36 + n].copy_from_slice(&name.as_bytes()[..n]);
        }
        keys.store(KEY, &data.0).ok()?;
        let check = Secret(keys.load(KEY).ok()?);
        (check.0 == data.0).then_some(())
    }
    fn changed(&mut self) {
        self.entries.sort_by_key(|e| !e.info.favorite);
        self.failed = self.store().is_none();
        if self.failed {
            self.loaded = false
        }
    }
    pub fn remember(&mut self, device: &BluetoothDevice) {
        if !self.loaded {
            return;
        }
        let mut record = [0; 30];
        if !BluetoothPairing::save_bond(&mut record) || record[6..12] != device.address {
            wipe(&mut record);
            return;
        }
        let trusted = record[13] == 1;
        let old = self.get(device.address);
        let favorite = old.is_some_and(|e| e.favorite);
        let automatic = trusted && old.map_or(record[12] != 4, |e| e.automatic);
        self.entries
            .retain(|e| e.info.device.address != device.address);
        if self.entries.len() >= 8 {
            wipe(&mut record);
            self.failed = true;
            return;
        }
        self.entries.insert(
            0,
            Bond {
                record,
                info: BluetoothSaved {
                    device: device.clone(),
                    trusted,
                    automatic,
                    favorite,
                    phase: 0,
                },
            },
        );
        wipe(&mut record);
        self.changed();
        self.next = 0;
    }
    pub fn edit(&mut self, action: u8, address: [u8; 6]) -> bool {
        let Some(i) = self
            .entries
            .iter()
            .position(|b| b.info.device.address == address)
        else {
            return false;
        };
        let info = &mut self.entries[i].info;
        match action {
            1 => return BluetoothPairing::reconnect(&self.entries[i].record),
            2 | 7 => info.automatic = false,
            3 if info.trusted => info.automatic = true,
            4 => info.favorite = true,
            5 => info.favorite = false,
            6 => {
                self.entries.remove(i);
            }
            _ => return false,
        }
        self.changed();
        !self.failed
    }
    pub fn tick(&mut self, now: u32, idle: bool) -> bool {
        if (now.wrapping_sub(self.deadline) as i32) < 0 {
            return false;
        }
        if !self.loaded {
            self.loaded = self.load().is_some();
            self.deadline = now.wrapping_add(if self.loaded { 2000 } else { 30000 });
            return self.loaded;
        }
        if !idle {
            self.deadline = now.wrapping_add(3000);
            return false;
        }
        self.deadline = now.wrapping_add(30000);
        for _ in 0..self.entries.len() {
            let i = self.next % self.entries.len();
            self.next = i + 1;
            let b = &self.entries[i];
            if b.info.trusted && b.info.automatic {
                return BluetoothPairing::reconnect(&b.record);
            }
        }
        false
    }
}
