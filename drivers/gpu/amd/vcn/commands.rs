//! VCN 3.x firmware interface 1.30. The session packet precedes a
//! byte-counted task. Firmware arguments use high, low VA order, unlike
//! the outer ring. See tests/graphics/amd_vcn.md for the AMD references.
use super::{avc, Layout, FEEDBACK};
const SESSION: u32 = 1;
const TASK: u32 = 2;
const INIT: u32 = 3;
const LAYERS: u32 = 4;
const LAYER: u32 = 5;
const RC_SESSION: u32 = 6;
const RC_LAYER: u32 = 7;
const QUALITY: u32 = 9;
const SLICE: u32 = 0xb;
const INPUT: u32 = 0xc;
const OUTPUT: u32 = 0xd;
const PICTURE: u32 = 0xf;
const INTRA_REFRESH: u32 = 0x10;
const RECON: u32 = 0x11;
const STREAM: u32 = 0x12;
const QP_MAP: u32 = 0x14;
const REPORT: u32 = 0x15;
const LATENCY: u32 = 0x18;
const RC_PICTURE: u32 = 0x1d;
const AVC_SLICE: u32 = 0x200001;
const AVC_MISC: u32 = 0x200002;
const AVC_PICTURE: u32 = 0x200003;
const AVC_FILTER: u32 = 0x200004;
const OPEN: u32 = 0x01000001;
const CLOSE: u32 = 0x01000002;
const ENCODE: u32 = 0x01000003;
const START_RC: u32 = 0x01000004;
const START_VBV: u32 = 0x01000005;
const SPEED: u32 = 0x01000006;

pub(super) enum Job {
    Start,
    Frame { index: u8, idr_id: u8 },
    Close,
}

pub(super) struct Commands {
    data: [u32; 384],
    used: usize,
}

impl Commands {
    // All lengths are fixed independently of user input.
    fn packet(&mut self, command: u32, args: &[u32]) {
        let n = args.len() + 2;
        let dst = &mut self.data[self.used..self.used + n];
        dst[0] = (4 * n) as u32;
        dst[1] = command;
        dst[2..].copy_from_slice(args);
        self.used += n;
    }

    pub(super) fn words(&self) -> &[u32] {
        &self.data[..self.used]
    }

    fn picture(&mut self, l: Layout, base: u64, index: u8, idr_id: u8) {
        let (y, pitch) = (l.rec_y, l.pitch);
        let idr = index == 0;
        let target = u32::from(index & 1);
        let reference = if idr { u32::MAX } else { 1 - target };
        let poc = u32::from(index) * 2;
        let src = base + l.input as u64;
        let slice = [0, l.width * l.height / 256];
        self.packet(AVC_SLICE, &slice);
        self.packet(LAYER, &[0]);
        self.packet(QUALITY, &[0; 5]);
        self.packet(AVC_SLICE, &slice);
        self.packet(AVC_MISC, &[0, 0, 0, 1, 1, 66, l.level(), 0, 0]);
        self.packet(AVC_FILTER, &[0; 5]);
        self.packet(SLICE, &avc::template(index, idr_id));
        self.packet(
            PICTURE,
            &[
                if idr { 2 } else { 1 },
                l.capacity as u32,
                hi(src),
                src as u32,
                hi(src),
                src as u32,
                pitch,
                pitch,
                0,
                reference,
                target,
            ],
        );
        // Progressive input. One short-term L0 reference, no L1, no B frames.
        let ref_type = match index {
            0 => 0,
            1 => 2,
            _ => 1,
        };
        self.packet(
            AVC_PICTURE,
            &[
                0,
                poc,
                0,
                ref_type,
                0,
                0,
                poc.saturating_sub(2),
                u32::MAX,
                0,
                0,
                0,
                0,
                u32::MAX,
                0,
                0,
                0,
                0,
                1,
            ],
        );
        // Context layout for VCN 3.x. Two arrays of 34 pairs of offsets
        // followed by the pre-encode input fields. Pre-encode is disabled.
        let dpb = base + l.dpb as u64;
        let mut ctx = [0; 6 + 34 * 2 + 3 + 34 * 2 + 6];
        ctx[..10].copy_from_slice(&[
            hi(dpb),
            dpb as u32,
            1,
            pitch,
            pitch,
            2,
            0,
            y,
            y * 3 / 2,
            y * 5 / 2,
        ]);
        self.packet(RECON, &ctx);
        let bs = base + l.stream as u64;
        self.packet(STREAM, &[0, hi(bs), bs as u32, l.capacity as u32, 0]);
        let fb = base + FEEDBACK as u64;
        self.packet(REPORT, &[0, hi(fb), fb as u32, 16, 40]);
        self.packet(INTRA_REFRESH, &[0; 3]);
        self.packet(QP_MAP, &[0; 4]);
        // RGB, full range, 4:4:4, 8 bit, A8R8G8B8 -> BT.709 full range.
        self.packet(INPUT, &[0, 1, 0, 1, 0, 0, 4]);
        self.packet(OUTPUT, &[0; 4]);
        self.packet(SPEED, &[]);
        self.packet(ENCODE, &[]);
    }
}

fn hi(a: u64) -> u32 {
    (a >> 32) as u32
}

pub(super) fn build(l: Layout, base: u64, seq: u32, job: Job) -> Commands {
    let mut ib = Commands {
        data: [0; 384],
        used: 0,
    };
    ib.packet(SESSION, &[0x1001e, hi(base), base as u32, 0]);
    let start = ib.used;
    ib.packet(TASK, &[0, seq, matches!(job, Job::Frame { .. }) as u32]);
    match job {
        Job::Start => {
            ib.packet(OPEN, &[]);
            ib.packet(INIT, &[1, l.width, l.height, 0, 0, 0, 0, 0, 0]);
            ib.packet(LAYERS, &[1, 1]);
            ib.packet(RC_SESSION, &[0, 48]);
            ib.packet(LATENCY, &[0]);
            ib.packet(LAYER, &[0]);
            ib.packet(RC_LAYER, &[0, 0, 60, 1, 20_000_000, 0, 0, 0]);
            ib.packet(LAYER, &[0]);
            ib.packet(
                RC_PICTURE,
                &[26, 26, 26, 1, 51, 1, 51, 1, 51, 0, 0, 0, 0, 0, 0, 0],
            );
            ib.packet(START_RC, &[]);
            ib.packet(START_VBV, &[]);
        }
        Job::Frame { index, idr_id } => ib.picture(l, base, index, idr_id),
        Job::Close => ib.packet(CLOSE, &[]),
    }
    ib.data[start + 2] = ((ib.used - start) * 4) as u32;
    ib
}
