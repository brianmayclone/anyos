//! Bridge between validated cabinet staging and the installer worker.
//! The caller owns an immutable package and a private, flushed scratch
//! stream for the entire transaction, including any rollback.
#[cfg(test)]
use super::sha256;
use super::transaction::{apply_inputs, Input, Mode, RECEIPT};
use super::{Content, Package};
use alloc::{format, string::String, vec, vec::Vec};
#[cfg(not(test))]
use libtls::crypto::sha256;

impl Content for Input<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Memory(bytes) => bytes.len(),
            Self::Staged { len, .. } => *len,
        }
    }

    fn read_at(&self, offset: usize, out: &mut [u8]) -> Option<()> {
        if offset.checked_add(out.len())? > self.len() {
            return None;
        }
        match self {
            Self::Memory(bytes) => out.copy_from_slice(&bytes[offset..offset + out.len()]),
            Self::Staged { at, read_at, .. } => {
                read_at(at.checked_add(offset)?, out).then_some(())?;
            }
        }
        Some(())
    }

    // Re-check the actual scratch content, never just the hash observed
    // while decompressing the cabinet before the caller flushed the spool.
    fn digest(&self) -> Option<[u8; 16]> {
        let mut md5 = anyos_std::crypto::Md5::new();
        let mut buf = vec![0; self.len().min(32768)];
        let mut at = 0;
        while at < self.len() {
            let n = buf.len().min(self.len() - at);
            self.read_at(at, &mut buf[..n])?;
            md5.update(&buf[..n]);
            at += n;
        }
        Some(md5.finish())
    }
}

// Keep the worker receipt byte-compatible for memory and disk-backed
// sources. Multiple features bind the exact selection to the package hash.
pub(super) fn receipt(source: Input<'_>, selection: &str) -> Option<Vec<u8>> {
    let digest = match source {
        Input::Memory(data) => sha256::sha256(data),
        Input::Staged { len, .. } => {
            let mut hash = sha256::Sha256::new();
            let mut chunk = vec![0; len.min(32768)];
            let mut at = 0;
            while at < len {
                let n = chunk.len().min(len - at);
                source.read_at(at, &mut chunk[..n])?;
                hash.update(&chunk[..n]);
                at += n;
            }
            hash.finalize()
        }
    };
    let mut result = digest.to_vec();
    if !selection.is_empty() {
        result.extend_from_slice(selection.as_bytes());
        let hash = sha256::sha256(&result);
        result[..32].copy_from_slice(&hash);
    }
    Some(result)
}

pub(super) fn cache_name(code: &str) -> String {
    format!("wxe-{}.msi", code[1..37].to_ascii_lowercase())
}

pub(crate) trait Source {
    fn input(&self) -> Input<'_>;
}

impl Source for Vec<u8> {
    fn input(&self) -> Input<'_> {
        Input::Memory(self)
    }
}

impl Source for Input<'_> {
    fn input(&self) -> Input<'_> {
        *self
    }
}

// Both input forms must use the exact same receipt, private cache,
// collision checks, ownership manifest and rollback scope. Publish is
// the worker's registry and deferred-action phase. Verify never runs it.
pub(crate) fn apply<T: Source>(
    package: &Package<T>,
    drive: &str,
    selection: &str,
    source: Input<'_>,
    mode: Mode,
    publish: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    let dir = format!("Program Files (x86)/{}", package.directory);
    let root = format!("{drive}/{dir}");
    let cache = package.multi_root.then_some(dir.as_str());
    let in_cache = |name: &str| match cache {
        Some(dir) => format!("{dir}/{name}"),
        None => name.into(),
    };
    let receipt = receipt(source, selection).ok_or(super::transaction::IO)?;
    let record = in_cache(RECEIPT);
    let cached = in_cache(&cache_name(&package.code));
    let mut files: Vec<_> = package
        .files
        .iter()
        .map(|(name, data)| (name, data.input()))
        .collect();
    files.push((&record, Input::Memory(&receipt)));
    files.push((&cached, source));
    apply_inputs(
        if package.multi_root { drive } else { &root },
        cache,
        &files,
        &package.folders,
        mode,
        |_| true,
        publish,
    )
}
