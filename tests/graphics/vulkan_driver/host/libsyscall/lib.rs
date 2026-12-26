//! What the driver takes from the kernel.
pub use libgpu_abi::texture;

#[macro_export]
macro_rules! serial_println {
    ($($any:tt)*) => { $crate::say(format_args!($($any)*)) };
}

pub fn say(what: std::fmt::Arguments) {
    println!("{what}");
}
