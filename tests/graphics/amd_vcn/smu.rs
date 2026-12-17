//! CPU-only traces at the NBIF port, including the indirect byte addresses.
use super::vcn::smu::{self, Error, Info, Port, Register, Register::*};
const SAVED: u32 = 0x214;
const MSG: u32 = 0x03b10508;
const RESP: u32 = 0x03b10984;
const ARG: u32 = 0x03b10988;
const FW: u32 = 0x00550002;

struct Trace {
    index: u32,
    message: u32,
    response: u32,
    argument: u32,
    writes: Vec<(u32, u32)>,
    ticks: u64,
    hz: u64,
    fail: Option<(u32, u32)>,
    abi: u32,
    features: u32,
    steal_index: bool,
    steal_message: bool,
    stale_response: bool,
}
impl Default for Trace {
    fn default() -> Self {
        Self {
            index: SAVED,
            message: 0,
            response: 1,
            argument: 0,
            writes: Vec::new(),
            ticks: u64::MAX - 300_000,
            hz: 1_000_000,
            fail: None,
            abi: 5,
            features: 0x10,
            steal_index: false,
            steal_message: false,
            stale_response: false,
        }
    }
}

// SAFETY: this transport only accesses private in-memory test state.
unsafe impl Port for Trace {
    fn read(&mut self, reg: Register) -> u32 {
        match reg {
            Index => self.index,
            Data => match self.index {
                MSG => self.message,
                RESP => {
                    self.ticks = self.ticks.wrapping_add(100_000);
                    self.response
                }
                ARG => self.argument,
                _ => panic!("unexpected register read"),
            },
        }
    }
    fn write(&mut self, reg: Register, value: u32) {
        if reg == Index {
            self.index = if self.steal_index { 0x234 } else { value };
            return;
        }
        self.writes.push((self.index, value));
        match self.index {
            RESP => {
                if !self.stale_response {
                    self.response = value;
                }
            }
            ARG => self.argument = value,
            MSG => {
                assert_eq!(self.response, 0);
                self.message = if self.steal_message { 13 } else { value };
                self.response = 1;
                if let Some((id, status)) = self.fail {
                    if id == value {
                        self.response = status;
                        return;
                    }
                }
                self.argument = match (value, self.argument) {
                    (2, 0) => FW,
                    (25, 0) => self.abi,
                    (16, 1) => self.features,
                    (6, 0) => 0,
                    _ => panic!("unexpected message or argument"),
                }
            }
            _ => panic!("unexpected register write"),
        }
    }
    fn ticks(&self) -> u64 {
        self.ticks
    }
    fn ticks_per_second(&self) -> u64 {
        self.hz
    }
}

#[test]
fn amd_smu_probe_and_power_sequence() {
    assert_eq!((Index as usize, Data as usize), (14, 15));
    let info = Info {
        firmware: FW,
        interface: 5,
        vcn_dpm: true,
    };
    let mut device = Trace::default();
    assert_eq!(smu::probe(&mut device), Ok(info));
    assert_eq!(device.index, SAVED);
    let mut expected = vec![
        (RESP, 0),
        (ARG, 0),
        (MSG, 2),
        (RESP, 0),
        (ARG, 0),
        (MSG, 25),
        (RESP, 0),
        (ARG, 1),
        (MSG, 16),
    ];
    assert_eq!(device.writes, expected);
    device.writes.clear();
    // Only the in-memory trace exercises a power command.
    assert_eq!(unsafe { smu::power_up_vcn(&mut device) }, Ok(info));
    expected.extend([(RESP, 0), (ARG, 0), (MSG, 6)]);
    assert_eq!(device.writes, expected);
    assert_eq!(device.index, SAVED);
}

#[test]
fn amd_smu_fails_closed() {
    for response in [0, 0xfc, 0xfe, 0xffff_ffff] {
        let mut d = Trace {
            response,
            ..Trace::default()
        };
        assert!(smu::probe(&mut d).is_err());
        assert_eq!(d.index, SAVED);
        assert!(d.writes.is_empty());
    }
    let mut d = Trace {
        steal_index: true,
        ..Trace::default()
    };
    assert_eq!(smu::probe(&mut d), Err(Error::Owner));
    assert_eq!(d.index, 0x234);
    assert!(d.writes.is_empty());
    let mut d = Trace {
        steal_message: true,
        ..Trace::default()
    };
    assert_eq!(smu::probe(&mut d), Err(Error::Owner));
    assert_eq!(d.writes.len(), 3);
    let mut d = Trace {
        stale_response: true,
        ..Trace::default()
    };
    assert_eq!(smu::probe(&mut d), Err(Error::Transfer));
    assert_eq!(d.writes, [(RESP, 0)]);
    let mut d = Trace {
        hz: 0,
        ..Trace::default()
    };
    assert_eq!(smu::probe(&mut d), Err(Error::Clock));
    assert!(d.writes.is_empty());
}

#[test]
fn amd_smu_require_interface_and_dpm() {
    let mut d = Trace {
        abi: 6,
        ..Trace::default()
    };
    assert_eq!(
        unsafe { smu::power_up_vcn(&mut d) },
        Err(Error::Interface(6))
    );
    assert_eq!(d.writes.len(), 6);
    let mut d = Trace {
        features: 0x2f,
        ..Trace::default()
    };
    assert!(!smu::probe(&mut d).unwrap().vcn_dpm);
    assert_eq!(
        unsafe { smu::power_up_vcn(&mut d) },
        Err(Error::DpmDisabled)
    );
    assert!(!d.writes.contains(&(MSG, 6)));
}

#[test]
fn amd_smu_timeout_and_rejections() {
    for (status, error) in [
        (0, Error::Timeout),
        (0xfc, Error::Busy),
        (0xfd, Error::Prerequisite),
        (0xfe, Error::UnknownCommand),
        (0xff, Error::Failed),
        (u32::MAX, Error::Offline),
        (0x1234, Error::Response(0x1234)),
    ] {
        for (command, len) in [(2, 3), (25, 6), (16, 9), (6, 12)] {
            let mut d = Trace {
                fail: Some((command, status)),
                ..Trace::default()
            };
            assert_eq!(unsafe { smu::power_up_vcn(&mut d) }, Err(error));
            assert_eq!(d.writes.len(), len);
            assert_eq!(d.index, SAVED);
        }
    }
}
