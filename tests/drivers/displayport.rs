// SPDX-License-Identifier: MIT
//! rustc --edition=2021 --test tests/drivers/displayport.rs -o /tmp/displayport-test
//! Optionally run the ignored test with ANYOS_TEST_EDID pointing at a local EDID.
#[path = "../../drivers/gpu/displayport.rs"]
mod dp;

use dp::{discover, Aux, Budget, Edid, Error, Tunnel};
use std::{cell::RefCell, collections::VecDeque};

enum Step {
    Generation(Result<u64, Error>),
    Transfer(u8, u32, usize, Result<Vec<u8>, Error>),
    Delay(u32),
}

#[derive(Default)]
struct Script(RefCell<VecDeque<Step>>);

impl Script {
    fn start() -> Self {
        Self(RefCell::new(VecDeque::from([Step::Generation(Ok(7))])))
    }

    fn dpcd(&mut self, addr: u32, data: &[u8]) {
        self.0
            .get_mut()
            .push_back(Step::Transfer(9, addr, data.len(), Ok(data.to_vec())));
    }

    fn offset(&mut self, offset: u8) {
        self.0
            .get_mut()
            .push_back(Step::Transfer(4, 0x50, 1, Ok(vec![offset])));
    }

    fn stop(&mut self) {
        self.0
            .get_mut()
            .push_back(Step::Transfer(1, 0x50, 0, Ok(vec![])));
    }

    fn block(&mut self, offset: u8, data: &[u8]) {
        assert_eq!(data.len(), 128);
        self.offset(offset);
        for chunk in data.chunks_exact(16) {
            self.0
                .get_mut()
                .push_back(Step::Transfer(5, 0x50, 16, Ok(chunk.to_vec())));
        }
        self.stop();
    }

    fn finish(mut self, end: Result<u64, Error>) -> Result<dp::Sink, Error> {
        self.0.get_mut().push_back(Step::Generation(end));
        let result = discover(&mut self);
        assert!(self.0.get_mut().is_empty(), "incomplete AUX sequence");
        result
    }

    fn expect_error(mut self, error: Error) {
        assert_eq!(discover(&mut self).err(), Some(error));
        assert!(self.0.get_mut().is_empty(), "incomplete AUX sequence");
    }
}

impl Aux for Script {
    fn generation(&self) -> Result<u64, Error> {
        // The driver queries the initial generation before any transaction
        // and checks it once more before publishing the sink.
        match self.0.borrow_mut().pop_front() {
            Some(Step::Generation(value)) => value,
            _ => panic!("unexpected generation query"),
        }
    }

    fn transfer(&mut self, req: u8, addr: u32, buf: &mut [u8]) -> Result<usize, Error> {
        let Some(Step::Transfer(r, a, len, data)) = self.0.get_mut().pop_front() else {
            panic!("unexpected AUX request {req} at {addr:x}");
        };
        assert_eq!((req, addr, buf.len()), (r, a, len));
        assert!(len <= 16);
        let data = data?;
        if req == 4 {
            assert_eq!(buf, data.as_slice());
        } else {
            buf[..data.len()].copy_from_slice(&data);
        }
        Ok(data.len())
    }

    fn delay_us(&mut self, us: u32) {
        assert!(matches!(self.0.get_mut().pop_front(),Some(Step::Delay(expected)) if us==expected));
    }
}

fn caps() -> [u8; 16] {
    let mut d = [0; 16];
    d[..3].copy_from_slice(&[0x14, 0x1e, 0x84]);
    d
}

fn block(extension: bool, more: bool) -> [u8; 128] {
    let mut b = [0; 128];
    if extension {
        b[..4].copy_from_slice(&[2, 3, 4, 0]);
    } else {
        b[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        b[18..20].copy_from_slice(&[1, 4]);
        b[126] = u8::from(more);
    }
    b[127] = b[..127].iter().fold(0u8, |sum, v| sum.wrapping_sub(*v));
    b
}

fn direct() -> Script {
    let mut script = Script::start();
    script.dpcd(0, &caps());
    script.dpcd(0xe000d, &[0]);
    script
}

#[test]
fn extended_dpcd_overrides_base_and_ddc_uses_mot_and_stop() {
    let mut s = Script::start();
    let mut initial = caps();
    initial[14] = 0x80;
    initial[2] = 1;
    s.dpcd(0, &initial);
    s.dpcd(0x2200, &caps());
    s.dpcd(0xe000d, &[0]);
    let ext = block(true, false);
    s.block(0, &block(false, true));
    s.block(128, &ext);
    let sink = s.finish(Ok(7)).unwrap();
    assert_eq!((sink.revision, sink.rate_code, sink.lanes), (0x14, 0x1e, 4));
    assert_eq!(sink.tunnel, Tunnel::NoAdapter);
    assert_eq!(sink.edid.len, 256);
    assert_eq!(&sink.edid.data[128..], &ext);
}

#[test]
fn invalid_receiver_or_base_is_never_published() {
    for (revision, lanes) in [(0, 4), (0x14, 0), (0x14, 3), (0x14, 8)] {
        let mut s = Script::start();
        let mut d = caps();
        d[0] = revision;
        d[2] = lanes;
        s.dpcd(0, &d);
        s.expect_error(Error::Invalid);
    }
    let mut b = block(false, false);
    for n in 0..128 {
        assert!(Edid::from_bytes(&b[..n]).is_none());
    }
    b[34] ^= 1;
    let mut s = direct();
    s.block(0, &b);
    s.expect_error(Error::Invalid);
    assert!(Edid::from_bytes(&[0; 128]).is_none());
}

#[test]
fn bad_or_missing_extension_preserves_only_checked_base() {
    for corrupt in [false, true] {
        let mut s = direct();
        s.block(0, &block(false, true));
        if corrupt {
            let mut ext = block(true, false);
            ext[7] ^= 1;
            s.block(128, &ext);
        } else {
            s.offset(128);
            s.0.get_mut()
                .push_back(Step::Transfer(5, 0x50, 16, Err(Error::Nack)));
            s.stop();
        }
        let edid = s.finish(Ok(7)).unwrap().edid;
        assert_eq!(edid.len, 128);
        assert_eq!(&edid.data[128..], &[0; 128]);
    }
}

#[test]
fn transient_and_persistent_defers_have_bounded_retries() {
    for recover in [true, false] {
        let mut s = Script::start();
        for _ in 0..6 {
            s.0.get_mut()
                .push_back(Step::Transfer(9, 0, 16, Err(Error::Defer)));
            s.0.get_mut().push_back(Step::Delay(400));
        }
        if recover {
            s.dpcd(0, &caps());
            s.dpcd(0xe000d, &[0]);
            s.block(0, &block(false, false));
            assert_eq!(s.finish(Ok(7)).unwrap().edid.len, 128);
        } else {
            s.0.get_mut()
                .push_back(Step::Transfer(9, 0, 16, Err(Error::Defer)));
            s.expect_error(Error::Defer);
        }
    }
}

#[test]
fn ddc_short_and_timeout_release_bus() {
    for (reply, error) in [
        (Ok(vec![0; 15]), Error::Short),
        (Err(Error::Timeout), Error::Timeout),
    ] {
        let mut s = direct();
        s.offset(0);
        s.0.get_mut().push_back(Step::Transfer(5, 0x50, 16, reply));
        s.stop();
        s.expect_error(error);
    }
}

#[test]
fn unplug_or_replacement_invalidates_completed_probe() {
    for (end, err) in [
        (Ok(8), Error::Changed),
        (Err(Error::Disconnected), Error::Disconnected),
    ] {
        let mut s = direct();
        s.block(0, &block(false, false));
        assert_eq!(s.finish(end).err(), Some(err));
    }
}

#[test]
fn bandwidth_needs_active_allocation_and_valid_granularity() {
    for (driver, mode, scale, unit) in [
        (0, 128, 0, 0),
        (128, 0, 0, 0),
        (128, 128, 0, 250),
        (128, 128, 1, 500),
        (128, 128, 2, 1000),
        (128, 128, 3, 0),
    ] {
        let mut s = Script::start();
        s.dpcd(0, &caps());
        s.dpcd(0xe000d, &[0x81]);
        s.dpcd(0xe0020, &[driver, 9, scale, 20, 7]);
        s.dpcd(0xe0030, &[mode]);
        s.block(0, &block(false, false));
        let expected = if scale == 3 {
            Tunnel::Unknown
        } else if unit == 0 {
            Tunnel::AllocationInactive
        } else {
            Tunnel::Managed(Budget {
                estimated_mbps: 20 * unit,
                allocated_mbps: 7 * unit,
            })
        };
        assert_eq!(s.finish(Ok(7)).unwrap().tunnel, expected);
    }
}

#[test]
#[ignore = "set ANYOS_TEST_EDID to a local EDID file"]
fn local_display_edid() {
    let data = std::fs::read(std::env::var_os("ANYOS_TEST_EDID").unwrap()).unwrap();
    let edid = Edid::from_bytes(&data).expect("invalid base block");
    assert_eq!(
        edid.len,
        if data[126] > 0 && data.len() >= 256 {
            256
        } else {
            128
        }
    );
    assert!(edid.data[..edid.len] == data[..edid.len]);
}

#[test]
fn live_sst_checks_only_active_lanes_and_distinguishes_sink_sync() {
    for (lanes, status, clock, eq, sync) in [
        (1, [7, 0, 1, 1], true, true, true),
        (2, [0x77, 0, 1, 0], true, true, false),
        (4, [0x77, 0x17, 1, 0], true, false, false),
        (4, [0x77, 0x70, 1, 0], false, false, false),
        (4, [0x77, 0x77, 0, 0], true, false, false),
    ] {
        let mut bus = Script::start();
        let setup = [20, 128 | lanes, 0, 0, 0, 0, 0, 0, 1];
        bus.dpcd(0x100, &setup);
        bus.dpcd(0x202, &status);
        bus.dpcd(0x100, &setup);
        bus.0.get_mut().push_back(Step::Generation(Ok(7)));
        let link = dp::link_status(&mut bus).unwrap();
        assert_eq!(
            (
                link.lanes,
                link.clock_recovered,
                link.equalized,
                link.sink_in_sync
            ),
            (lanes, clock, eq, sync)
        );
    }
}

#[test]
fn live_sst_rejects_retrained_or_replaced_link() {
    for generation in [7, 8] {
        let mut bus = Script::start();
        let mut setup = [20, 4, 0, 0, 0, 0, 0, 0, 1];
        bus.dpcd(0x100, &setup);
        bus.dpcd(0x202, &[0x77, 0x77, 1, 1]);
        if generation == 7 {
            setup[1] = 2;
        }
        bus.dpcd(0x100, &setup);
        bus.0.get_mut().push_back(Step::Generation(Ok(generation)));
        assert_eq!(dp::link_status(&mut bus), Err(Error::Changed));
    }
}
