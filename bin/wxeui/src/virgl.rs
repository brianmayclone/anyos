//! Native side of the Mesa WGL vtest transport. Never borrow PE-owned bytes
//! across a decode. Cursor arithmetic is validated before every bounded copy.
use anyos_std::{ipc, process};
use core::sync::atomic::Ordering::{Acquire, Release};
use libvirpipe::{Session, Stream};
use libwxeui::virgl::{Transport, CLOSED, READY, SIZE};

struct Pipe<'a>(&'a Transport);

impl Stream for Pipe<'_> {
    fn read(&self, out: &mut [u8]) -> i32 {
        let ring = &self.0.requests;
        let head = ring.head.load(Acquire);
        let tail = ring.tail.load(Acquire);
        let available = head.wrapping_sub(tail) as usize;
        if available > SIZE {
            return -22;
        }
        if available == 0 {
            return -11;
        }
        let offset = tail as usize % SIZE;
        let n = available.min(out.len()).min(SIZE - offset);
        // Only copy to native scratch. A malicious producer may race the
        // copy but cannot change the private frame after validation.
        unsafe {
            core::ptr::copy_nonoverlapping(ring.bytes[offset].as_ptr(), out.as_mut_ptr(), n);
        }
        ring.tail.store(tail.wrapping_add(n as u32), Release);
        n as i32
    }

    fn write(&self, data: &[u8]) -> i32 {
        let ring = &self.0.replies;
        let head = ring.head.load(Acquire);
        let tail = ring.tail.load(Acquire);
        let used = head.wrapping_sub(tail) as usize;
        if used > SIZE {
            return -22;
        }
        if used == SIZE {
            return -11;
        }
        let offset = head as usize % SIZE;
        // Publish display data in chunks so the PE can start consuming
        // one while the producer copies the next into the same ring.
        let n = (SIZE - used).min(data.len()).min(SIZE - offset).min(64 * 1024);
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), ring.bytes[offset].as_ptr(), n);
        }
        ring.head.store(head.wrapping_add(n as u32), Release);
        n as i32
    }
}

fn serve(shared: &Transport) -> Result<(), &'static str> {
    let mut session = Session::new(Pipe(shared))?;
    let mut buf = anyos_std::Vec::new();
    buf.resize(64 * 1024, 0);
    shared
        .status
        .compare_exchange(0, READY, Release, Acquire)
        .map_err(|_| "closed")?;
    anyos_std::println!("wxeui: Mesa WGL on isolated VirGL context");
    let mut idle = 0;
    while shared.status.load(Acquire) == READY {
        if session.poll(&mut buf)? {
            idle = 0;
        } else if idle < 64 {
            idle += 1;
            process::yield_cpu();
        } else {
            process::sleep(1);
        }
    }
    Ok(())
}

pub(super) fn run(args: &str) {
    let Some((id, owner)) = args.split_once(' ') else {
        return;
    };
    let (Ok(id), Ok(owner)) = (id.parse::<u32>(), owner.parse::<u32>()) else {
        return;
    };
    let address = ipc::shm_map_transfer(id, owner, core::mem::size_of::<Transport>() as u32);
    if address == 0 {
        return;
    }
    let shared = unsafe { &*(address as *const Transport) };
    if let Err(reason) = serve(shared) {
        anyos_std::println!("wxeui: VirGL stopped ({})", reason);
    }
    shared.status.store(CLOSED, Release);
    ipc::shm_unmap(id);
}
