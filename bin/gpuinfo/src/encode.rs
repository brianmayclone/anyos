//! Hardware-only Annex B capture for offline decoder verification.
use anyos_std::{
    fs::{File, Write},
    println, sys, Vec,
};
use libgpu::compute::{encode::Shape, encoder::Stream};

pub fn run(path: &str) -> Result<(), &'static str> {
    let shape = Shape::new(640, 368).unwrap();
    let mut stream = Stream::open(640, 368).ok_or("no available native AVC420 encoder")?;
    if path.is_empty() || path.len() > 255 || File::open(path).is_ok() {
        return Err("specify a new output file");
    }
    let mut pixels = Vec::new();
    pixels.resize(shape.pixels(), 0u32);
    let mut packet = Vec::new();
    packet.resize(shape.max_packet(), 0u8);
    let mut file = None;
    let mut elapsed = 0u32;
    let mut total = 0usize;
    // Cross a 64-entry FIFO wrap and request an IDR mid-stream.
    for i in 0..66 {
        super::pattern::fill(&mut pixels, 640, 368, i);
        let start = sys::uptime_ms();
        let data = stream
            .encode(&pixels, i == 0 || i == 33, &mut packet)
            .ok_or("hardware encode failed")?;
        elapsed = elapsed.wrapping_add(sys::uptime_ms().wrapping_sub(start));
        if file.is_none() {
            file = Some(File::create(path).map_err(|_| "cannot create video file")?);
        }
        file.as_mut()
            .unwrap()
            .write_all(data)
            .map_err(|_| "video write failed")?;
        total += data.len();
    }
    println!(
        "Hardware AVC420 frames=66 640x368 bytes={} encode_ms={}",
        total, elapsed
    );
    Ok(())
}
