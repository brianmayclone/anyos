// SPDX-License-Identifier: MIT
//! Cross-check the generated progressive AVC chain, including frame_num wrap.
use anyos_std::{fs, println};
use libvideo_gpu::{config::Config, sequence::AvcChain};

type Result<T> = core::result::Result<T, &'static str>;

fn take<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let [a, b, c, d, rest @ ..] = *input else {
        return Err("short AVC sample header");
    };
    let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
    let (sample, tail) = rest.split_at_checked(len).ok_or("short AVC sample")?;
    *input = tail;
    Ok(sample)
}

pub fn check() -> Result<()> {
    let cfg = fs::read_to_vec("/System/bin/avcp.cfg").map_err(|_| "missing avcp.cfg")?;
    let data = fs::read_to_vec("/System/bin/avcp.gop").map_err(|_| "missing avcp.gop")?;
    let config = Config::avcc(&cfg)?;
    let mut input = data.as_slice();
    let (mut chain, first) = AvcChain::start(&config, take(&mut input)?, 96)?;
    if first.previous.is_some() || first.setup != 0 || first.picture.flags.IdrPicFlag() != 1 {
        return Err("unexpected AVC IDR");
    }
    let mut wraps = 0;
    for i in 1..19u16 {
        let sample = take(&mut input)?;
        if i == 15 {
            // A skipped frame before wrap must not replace the reference.
            let mut ahead = input;
            if chain.push(take(&mut ahead)?, 96).is_ok() {
                return Err("accepted AVC frame gap");
            }
        }
        let frame = chain.push(sample, 96)?;
        let pic = frame.picture;
        let (slot, reference) = frame.previous.ok_or("missing AVC reference")?;
        if pic.frame_num != i % 16
            || pic.PicOrderCnt != [2 * i32::from(i); 2]
            || pic.flags.is_reference() != 1
            || pic.flags.is_intra() != 0
            || pic.flags.IdrPicFlag() != 0
            || frame.setup != (i % 2) as u8
            || slot == frame.setup
            || reference.FrameNum != (i - 1) % 16
            || reference.PicOrderCnt != [2 * i32::from(i - 1); 2]
            || frame.packet.bytes.len() % 96 != 0
        {
            return Err("wrong AVC prediction or picture order");
        }
        wraps += usize::from(pic.frame_num == 0);
    }
    if !input.is_empty() || wraps != 1 {
        return Err("wrong AVC sequence length or wrap count");
    }
    println!("VIDEO AVC chain frames=19 wraps={} decoded=0", wraps);
    Ok(())
}
