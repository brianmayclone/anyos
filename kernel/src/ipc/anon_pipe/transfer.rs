//! Atomic prefix transfers between two byte pipes. A short transfer must
//! leave every byte that did not fit in the source.
use super::*;

pub(crate) enum Error {
    Gone,
    Unsupported,
    Broken,
    Empty,
    Full,
    NoMemory,
}

fn byte_pipe(slot: &mut Option<Box<AnonPipe>>, id: u32) -> Result<&mut AnonPipe, Error> {
    let pipe = slot
        .as_deref_mut()
        .filter(|p| p.id == id)
        .ok_or(Error::Gone)?;
    // Socket ancillary data and packet boundaries cannot be copied as bytes.
    if !matches!(
        pipe.endpoint.as_deref(),
        Some(Endpoint::Anonymous(_) | Endpoint::Fifo(_))
    ) || pipe.stream
        || pipe.packets.is_some()
        || !pipe.stream_rights.is_empty()
    {
        return Err(Error::Unsupported);
    }
    Ok(pipe)
}

pub(crate) fn prefix(src: u32, dst: u32, count: usize, keep: bool) -> Result<usize, Error> {
    let mut larger = VecDeque::new();
    let mut readers = [0; MAX_BLOCKED];
    let mut writers = [0; MAX_BLOCKED];
    loop {
        let mut table = PIPES.lock();
        let indices = [src as usize % MAX_PIPES, dst as usize % MAX_PIPES];
        let [a, b] = table.get_disjoint_mut(indices).map_err(|_| Error::Gone)?;
        let input = byte_pipe(a, src)?;
        let output = byte_pipe(b, dst)?;
        if input.read_refs == 0 || output.write_refs == 0 {
            return Err(Error::Gone);
        }
        if input.buffer.is_empty() && input.write_refs != 0 {
            return Err(Error::Empty);
        }
        // At input EOF Linux still checks whether the destination can accept data.
        if output.read_refs == 0 {
            return Err(Error::Broken);
        }
        if output.buffer.len() >= output.capacity {
            return Err(Error::Full);
        }
        let n = count
            .min(input.buffer.len())
            .min(output.capacity - output.buffer.len())
            .min(LINUX_CAPACITY);
        if n == 0 {
            return Ok(0);
        }
        let wanted = output.buffer.len() + n;
        if wanted > output.buffer.capacity() {
            if larger.capacity() < wanted {
                let size = wanted.next_power_of_two().min(output.capacity);
                drop(table);
                larger
                    .try_reserve_exact(size)
                    .map_err(|_| Error::NoMemory)?;
                continue;
            }
            larger.extend(output.buffer.drain(..));
            core::mem::swap(&mut larger, &mut output.buffer);
        }
        let (front, back) = input.buffer.as_slices();
        let first = n.min(front.len());
        output.buffer.extend(&front[..first]);
        output.buffer.extend(&back[..n - first]);
        output.writes = output.writes.wrapping_add(1);
        let nr = drain_waiters(
            &mut output.blocked_readers,
            &mut output.blocked_reader_count,
            &mut readers,
        );
        let nw = if keep {
            0
        } else {
            input.buffer.drain(..n);
            input.reads = input.reads.wrapping_add(1);
            drain_waiters(
                &mut input.blocked_writers,
                &mut input.blocked_writer_count,
                &mut writers,
            )
        };
        drop(table);
        wake_all(&readers[..nr]);
        wake_all(&writers[..nw]);
        notify(Source::Data(dst));
        if !keep {
            notify(Source::Room(src));
        }
        return Ok(n);
    }
}
