//! rustc --edition 2021 --test tests/named_pipes.rs -o build/named-pipes
//! Model interleavings between checking the inline buffer and a larger read.
#![allow(dead_code)]
extern crate alloc;

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(data: T) -> Self {
                Self(std::sync::Mutex::new(data))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
            pub fn is_locked(&self) -> bool {
                self.0.try_lock().is_err()
            }
        }
    }
}

mod ipc {
    pub mod pty {
        pub fn notify_input_pipe_written(_: u32) {
            assert!(!crate::pipe::is_pipe_locked());
        }
    }
}

#[path = "../kernel/src/ipc/pipe.rs"]
mod pipe;

#[test]
fn retry_preserves_bytes_and_checks_current_pipe_identity() {
    let id = pipe::create("commands");
    let mut scratch = [0xaa; 4];
    let mut larger = [0; 20];
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), Some(0));
    assert_eq!(pipe::write(id, b"reply"), 5);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), None);
    assert_eq!(scratch, [0xaa; 4]);
    // Another reader wins, then a different message arrives. Read the
    // current contents up to the caller's limit, even if they grew.
    assert_eq!(pipe::read(id, &mut larger), 5);
    assert_eq!(&larger[..5], b"reply");
    assert_eq!(pipe::write(id, b"another line"), 12);
    assert_eq!(pipe::read(id, &mut larger), 12);
    assert_eq!(&larger[..12], b"another line");

    assert_eq!(pipe::write(id, b"abcdefgh"), 8);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 2), Some(2));
    assert_eq!(&scratch, b"ab\xaa\xaa");
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), None);
    pipe::clear(id);
    assert_eq!(pipe::read(id, &mut larger), 0);

    assert_eq!(pipe::write(id, b"old message"), 11);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), None);
    let replacement = pipe::create("commands");
    assert_eq!(pipe::write(replacement, b"new"), 3);
    assert_eq!(pipe::read(id, &mut larger), u32::MAX);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), Some(u32::MAX));
    assert_eq!(pipe::read_if_fits(replacement, &mut scratch, 20), Some(3));
    assert_eq!(&scratch[..3], b"new");
    pipe::close(replacement);
}
