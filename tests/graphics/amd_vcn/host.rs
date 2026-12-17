//! Optional, explicit, user-mode hardware smoke test. See ../amd_vcn.md.
#[path = "../../../bin/gpuinfo/src/pattern.rs"]
mod pattern;
#[allow(dead_code)]
#[path = "../../../drivers/gpu/amd/vcn.rs"]
mod vcn;
use std::{
    ffi::{c_char, c_void, CString},
    fs::File,
    io::Write,
    time::Instant,
};
use vcn::{Device, Encoder, Error, Queue};

extern "C" {
    fn test_open(node: *const c_char, fw: *mut u32) -> *mut c_void;
    fn test_release(t: *mut c_void);
    fn test_bind(t: *mut c_void, size: u64, base: *mut u64) -> *mut u8;
    fn test_submit(t: *mut c_void, words: *const u32, count: u32) -> i32;
    fn test_wait(t: *mut c_void, timeout: u32) -> i32;
}

struct Local {
    handle: *mut c_void,
    firmware: u32,
    buffer: *mut u8,
    size: usize,
    pending: u32,
    lost: bool,
}

// The object exclusively owns both buffers and its DRM context.
unsafe impl Send for Local {}
impl Drop for Local {
    fn drop(&mut self) {
        unsafe { test_release(self.handle) }
    }
}
unsafe impl Queue for Local {
    fn device(&self) -> Device {
        Device {
            device: 0x13c0,
            ip: (3, 1, 2),
            firmware: self.firmware,
        }
    }
    fn bind(&mut self, n: usize) -> Result<u64, Error> {
        let mut va = 0;
        self.buffer = unsafe { test_bind(self.handle, n as u64, &mut va) };
        if self.buffer.is_null() {
            return Err(Error::Buffer);
        }
        self.size = n;
        Ok(va)
    }
    fn memory(&mut self) -> &mut [u8] {
        assert!(!self.lost && self.pending == 0 && !self.buffer.is_null());
        unsafe { std::slice::from_raw_parts_mut(self.buffer, self.size) }
    }
    unsafe fn submit(&mut self, words: &[u32], seq: u32) -> Result<(), Error> {
        assert!(!self.lost && self.pending == 0);
        let rc = unsafe { test_submit(self.handle, words.as_ptr(), words.len() as u32) };
        if rc != 0 {
            eprintln!("submit {seq} failed ({rc})");
            return Err(Error::Queue);
        }
        self.pending = seq;
        Ok(())
    }
    fn wait(&mut self, seq: u32, timeout: u32) -> Result<(), Error> {
        assert_eq!(self.pending, seq);
        let rc = unsafe { test_wait(self.handle, timeout) };
        if rc != 0 {
            eprintln!("fence {seq} failed ({rc})");
            return Err(Error::Timeout);
        }
        self.pending = 0;
        Ok(())
    }
    fn quarantine(&mut self) {
        self.lost = true;
    }
}
fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("expected render node");
    assert!(path
        .strip_prefix("/dev/dri/renderD")
        .and_then(|n| n.parse::<u16>().ok())
        .is_some());
    let mut stream = File::create_new(args.next().expect("expected new output file")).unwrap();
    let (w, h, count) = match args.next().as_deref() {
        None => (640, 368, 6),
        Some("wrap") => (640, 368, 66),
        Some("hd") => (1920, 1088, 6),
        _ => panic!("optional hd or wrap parameter"),
    };
    let node = CString::new(path).unwrap();
    let mut firmware = 0;
    let handle = unsafe { test_open(node.as_ptr(), &mut firmware) };
    assert!(
        !handle.is_null(),
        "expected AMD 13c0 VCN 3.1.2 with an accessible render node"
    );
    let device = Local {
        handle,
        firmware,
        buffer: std::ptr::null_mut(),
        size: 0,
        pending: 0,
        lost: false,
    };
    let mut enc = Encoder::new(device, w as u16, h as u16).expect("session initialization");
    let mut pixels = vec![0u32; w * h];
    let mut packet = vec![0u8; 2 * w * h];
    for frame in 0..count {
        pattern::fill(&mut pixels, w, h, frame);
        let start = Instant::now();
        let n = enc
            .encode(&pixels, w, frame == count / 2, &mut packet)
            .expect("encode and feedback");
        println!(
            "frame {frame} {w}x{h} {n} bytes {:?} including upload and wait",
            start.elapsed()
        );
        stream.write_all(&packet[..n]).unwrap();
    }
    enc.close().expect("close fence");
}
