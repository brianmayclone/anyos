//! Exercise the actual kernel queue code against private RAM. No device I/O.
//! rustc +stable --edition 2021 --test tests/graphics/video_queues.rs
#![allow(dead_code, unused_imports)]
extern crate alloc;
use std::{
    ptr::NonNull,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};
#[path = "../../kernel/src/drivers/gpu/video/gsp_queue.rs"]
mod gsp_queue;
#[path = "../../drivers/gpu/nvidia/encode.rs"]
mod nvenc;
#[path = "../../kernel/src/drivers/gpu/video/nvenc_queue.rs"]
mod nvenc_queue;
#[path = "../../drivers/gpu/amd/vcn.rs"]
mod vcn;
#[path = "../../kernel/src/drivers/gpu/video/vcn_queue.rs"]
mod vcn_queue;

mod arch {
    pub mod x86 {
        pub mod pit {
            use std::cell::Cell;
            thread_local! { static TICK:Cell<u64> = const {Cell::new(0)}; }
            pub fn real_ms_since_boot() -> u64 {
                TICK.with(|v| v.replace(v.get() + 1))
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn schedule() {}
    }
}

struct Pinned {
    mem: Box<[u32]>,
    lost: Arc<AtomicU32>,
}

unsafe impl vcn_queue::Owner for Pinned {
    fn device(&self) -> vcn::Device {
        vcn::Device {
            device: 0x13c0,
            ip: (3, 1, 2),
            firmware: 0x0412100e,
        }
    }
    fn pin(&mut self, n: usize) -> Result<vcn_queue::Mapping, vcn::Error> {
        assert_eq!(n, 8192);
        let base = NonNull::new(self.mem.as_mut_ptr()).unwrap();
        let loc = |i| unsafe { base.add(i) };
        Ok(vcn_queue::Mapping {
            binding: vcn::ring::Binding {
                vmid: 3,
                client_va: 0x400000,
                completion_gpu_addr: 0x700000,
                ring_dwords: 128,
            },
            workspace: base.cast(),
            workspace_size: n,
            ring: loc(2048),
            read: loc(2176),
            write_shadow: loc(2177),
            doorbell: loc(2178),
            fence: loc(2179),
        })
    }
    fn quarantine(&mut self) {
        self.lost.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn vcn_dma_shadow_fence_and_quarantine() {
    use vcn::Queue;
    let mut mem = vec![0u32; 2180].into_boxed_slice();
    let p = mem.as_mut_ptr();
    let lost = Arc::new(AtomicU32::new(0));
    let mut q = vcn_queue::Mapped::queue(Pinned {
        mem,
        lost: lost.clone(),
    });
    assert_eq!(q.bind(4096), Ok(0x401000));
    // Fake the device side of the handshake with no CPU references live.
    unsafe {
        q.submit(&[42], 1).unwrap();
        assert_eq!(p.read(), 42);
        assert_eq!(p.add(2048).read(), 2);
        assert_eq!(p.add(2177).read(), 64);
        assert_eq!(p.add(2178).read(), 64);
        p.add(2176).write(64);
        p.add(2179).write(1);
        q.wait(1, 1000).unwrap();
        q.submit(&[88], 2).unwrap();
        assert_eq!(p.add(2178).read(), 0);
    }
    assert_eq!(q.wait(2, 1000), Err(vcn::Error::Timeout));
    q.quarantine();
    assert!(q.memory().is_empty());
    drop(q);
    assert_eq!(lost.load(Ordering::Relaxed), 1);
}

#[test]
fn nvenc_waits_for_get_and_fence_and_rejects_notifier() {
    use nvenc::{Binding, Error, Submit, ENTRIES, FENCE};
    let mut buf = vec![0u32; 4096];
    let mut userd = [0u32; 1024];
    let mut bell = 0;
    let mut error = 0;
    let map = nvenc_queue::Mapping {
        binding: Binding {
            vendor: 0x10de,
            device: 0x2684,
            instance: 0,
            device_handle: 1,
            subdevice: 2,
            group: 3,
            channel: 4,
            encoder: 5,
            context_share: 6,
            vaspace: 7,
            userd: 8,
            notifier: 9,
            workspace_va: 0x800000,
        },
        workspace: NonNull::new(buf.as_mut_ptr()).unwrap().cast(),
        bytes: buf.len() * 4,
        userd: NonNull::new(userd.as_mut_ptr()).unwrap(),
        doorbell: NonNull::from(&mut bell),
        error_status: NonNull::from(&mut error),
    };
    let get = 0x88 / 4;
    let job = Submit {
        token: 0xdead,
        put: 0,
        sequence: ENTRIES,
        fence_offset: FENCE,
        timeout_us: 5,
    };
    unsafe {
        let regs = map.userd.as_ptr();
        let done = map.workspace.as_ptr().add(FENCE).cast::<u32>();
        let reset = || {
            regs.add(get).write(63);
            regs.add(get + 1).write(63);
            done.write(0);
        };
        reset();
        let mut steps = 0;
        nvenc_queue::publish(
            &map,
            63,
            job,
            || 0,
            || {
                assert_eq!(regs.add(get + 1).read(), 0);
                assert_eq!(map.doorbell.as_ptr().read(), job.token);
                steps += 1;
                match steps {
                    1 => done.write(64),
                    2 => regs.add(get).write(0),
                    _ => unreachable!(),
                }
            },
        )
        .unwrap();
        assert_eq!(steps, 2);
        reset();
        let mut tick = 0;
        assert_eq!(
            nvenc_queue::publish(
                &map,
                63,
                job,
                || {
                    tick += 1;
                    tick
                },
                || regs.add(get).write(0)
            ),
            Err(Error::Timeout)
        );
        reset();
        assert_eq!(
            nvenc_queue::publish(&map, 63, job, || 0, || map.error_status.as_ptr().write(1)),
            Err(Error::Device)
        );
        reset();
        assert_eq!(
            nvenc_queue::publish(&map, 63, job, || 0, || panic!()),
            Err(Error::Device)
        );
        assert_eq!(regs.add(get + 1).read(), 63);
    }
}

struct Gsp {
    pages: Box<[std::cell::UnsafeCell<u32>]>,
    lost: Arc<AtomicU32>,
}
unsafe impl Sync for Gsp {}
unsafe impl gsp_queue::Owner for Gsp {
    fn buffers(&self) -> (gsp_queue::Area, gsp_queue::Area) {
        let area = |i: usize| gsp_queue::Area {
            base: NonNull::new(self.pages[i].get()).unwrap(),
            bytes: 12288,
        };
        (area(0), area(3072))
    }
    fn notify(&self) -> Result<(), nvenc::Error> {
        Ok(())
    }
    fn event(&self, _: u32, _: &[u8]) -> Result<(), nvenc::Error> {
        Ok(())
    }
    fn quarantine(&self) {
        self.lost.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn gsp_swapped_cursors_exclusive_sequence_and_poison() {
    use nvenc::{
        rpc::{Counters, Ring, Side, PAGE},
        Error,
    };
    let lost = Arc::new(AtomicU32::new(0));
    let gsp = Gsp {
        pages: (0..6144).map(|_| std::cell::UnsafeCell::new(0)).collect(),
        lost: lost.clone(),
    };
    let dev = gsp_queue::Device::attach(gsp, Counters { tx: 7, rx: 9 }).unwrap();
    let mut a = dev.endpoint();
    let mut b = dev.endpoint();
    assert!(a.write(16, &[0; 4]).is_err());
    let seq = a.acquire().unwrap();
    assert_eq!((seq.tx, seq.rx), (7, 9));
    assert_eq!(b.acquire().unwrap_err(), Error::Timeout);
    assert!(a.write(0, &[0; 4]).is_err());
    assert!(a.write(3 * PAGE, &[0; PAGE]).is_err());
    a.write(PAGE, &[42; PAGE]).unwrap();
    a.write(16, &1u32.to_le_bytes()).unwrap();
    a.notify().unwrap();
    let mut dst = [0; 4];
    a.read(Side::Command, PAGE, &mut dst).unwrap();
    assert_eq!(dst, [42; 4]);
    a.read(Side::Status, PAGE, &mut dst).unwrap();
    assert_eq!(dst, [0; 4]);
    a.release(Counters { tx: 8, rx: 10 });
    assert_eq!(b.acquire().unwrap().tx, 8);
    drop(b);
    assert_eq!(a.acquire().unwrap_err(), Error::Closed);
    assert_eq!(lost.load(Ordering::Relaxed), 1);
}
