//! Bridge between validated cabinet staging and the installer worker.
//! The caller owns an immutable package and a private, flushed scratch
//! stream for the entire transaction, including any rollback.
#[cfg(test)]
use super::sha256;
pub(crate) use super::transaction::Phase;
use super::transaction::{apply_inputs_phased, publish_only, Input, Mode, RECEIPT};
use super::{Content, Package};
use alloc::{format, string::String, vec, vec::Vec};
#[cfg(not(test))]
use libtls::crypto::sha256;

impl Content for Input<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Memory(bytes) => bytes.len(),
            Self::Staged { len, .. } | Self::External { len, .. } => *len,
            Self::Manifest(_) | Self::Edited => 0,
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
            Self::External { .. } | Self::Manifest(_) | Self::Edited => return None,
        }
        Some(())
    }

    fn verify_image(&self) -> Option<()> {
        if let Self::External { id, files, .. } = self {
            // Loose, streamed external and already installed files have no
            // cabinet bytes in the preflight index.
            return files.memory(id).map_or(Some(()), super::pe_checksum::verify);
        }
        super::pe_checksum::verify(self)
    }

    fn whole(&self, path: &str) -> Option<Vec<u8>> {
        if let Self::External { id, files, .. } = self {
            return files.load(id).or_else(|| files.installed(id, path));
        }
        let mut data = vec![0; self.len()];
        self.read_at(0, &mut data)?;
        Some(data)
    }

    // Re-check the actual scratch content, never just the hash observed
    // while decompressing the cabinet before the caller flushed the spool.
    fn digest(&self) -> Option<[u8; 16]> {
        // Checked against the recorded hash while the file is written.
        if let Self::External { id, files, .. } = self {
            return files.hash(id);
        }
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
        _ => return None,
    };
    let mut result = digest.to_vec();
    if !selection.is_empty() {
        result.extend_from_slice(selection.as_bytes());
        let hash = sha256::sha256(&result);
        result[..32].copy_from_slice(&hash);
    }
    Some(result)
}

pub(super) const MANIFEST: &str = "wxe-files.txt";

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
    apply_phased(
        package,
        drive,
        selection,
        source,
        mode,
        publish_only(publish),
    )
}

/// Hooks run inside the file transaction. A false return rolls back its
/// filesystem changes. The caller owns rollback of external action effects.
pub(crate) fn apply_phased<T: Source>(
    package: &Package<T>,
    drive: &str,
    selection: &str,
    source: Input<'_>,
    mode: Mode,
    hook: impl FnMut(Phase) -> bool,
) -> Result<(), &'static str> {
    let dir = format!("{}/{}", super::store::current(), package.directory);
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
        .map(|(name, data)| {
            let path = if package.multi_root { name.clone() } else { format!("{dir}/{name}") };
            let edited = matches!(mode, Mode::Verify) && package.ini.iter().any(|change| {
                change.path.get(3..).is_some_and(|p| p.replace('\\', "/").eq_ignore_ascii_case(&path))
            });
            (name, if edited { Input::Edited } else { data.input() })
        })
        .collect();
    for (name, data) in &package.generated {
        files.push((name, Input::Memory(data)));
    }
    let manifest = in_cache(MANIFEST);
    let external = package.files.iter().find_map(|(_, data)| match data.input() {
        Input::External { files, .. } => Some(files),
        _ => None,
    });
    if let Some(external) = external {
        // Written last among the payloads, when every digest is known.
        files.push((&manifest, Input::Manifest(external)));
    }
    files.push((&record, Input::Memory(&receipt)));
    files.push((&cached, source));
    apply_inputs_phased(
        if package.multi_root { drive } else { &root },
        cache,
        &files,
        &package.folders,
        &package.versions,
        mode,
        |_| true,
        hook,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn install_boundaries_rollback_verify_and_remove() {
        use Phase::*;
        let drive = std::env::temp_dir().join(format!("wxe-phases-{}", std::process::id()));
        fs::create_dir(&drive).unwrap();
        let base = drive.join("Program Files (x86)");
        fs::create_dir(&base).unwrap();
        let root = base.join("Demo");
        let file = root.join("sub/data");
        let package = Package {
            multi_root: false,
            selfreg: vec![],
            readonly: vec![],
            fonts: Vec::new(),
            services: Vec::new(),
            started: Vec::new(),
            obsolete: Vec::new(),
            lasting: Vec::new(),
            ini: Vec::new(),
            script: vec![],
            registry: vec![],
            name: "Demo".into(),
            code: "{11111111-2222-3333-4444-555555555555}".into(),
            features: vec![],
            advertised: vec![],
            overrides: vec![],
            source: None,
            scope: None,
            rows: vec![],
            kept: Default::default(),
            directory: "Demo".into(),
            folders: vec!["Empty".into()],
            files: vec![("sub/data".into(), b"payload".to_vec())],
            versions: vec![],
            generated: vec![],
        };
        let run = |mode, hook: &mut dyn FnMut(Phase) -> bool| {
            apply_phased(
                &package,
                drive.to_str().unwrap(),
                "",
                Input::Memory(b"source"),
                mode,
                hook,
            )
        };
        // Filesystem collisions must fail before any callback can run.
        fs::write(&root, b"existing").unwrap();
        assert!(run(Mode::Install, &mut |_| panic!()).is_err());
        assert_eq!(fs::read(&root).unwrap(), b"existing");
        fs::remove_file(&root).unwrap();

        let phases = [BeforeFolders, BeforeFiles, AfterFiles];
        for (i, &abort) in phases.iter().enumerate() {
            let mut observed = Vec::new();
            assert_eq!(
                run(Mode::Install, &mut |phase| {
                    observed.push(phase);
                    assert_eq!(root.join("Empty").is_dir(), phase != BeforeFolders);
                    assert_eq!(root.join("sub").is_dir(), phase != BeforeFolders);
                    assert_eq!(file.exists(), phase == AfterFiles);
                    assert_eq!(root.join(RECEIPT).exists(), phase == AfterFiles);
                    assert_eq!(
                        root.join(cache_name(&package.code)).exists(),
                        phase == AfterFiles
                    );
                    phase != abort
                }),
                Err(super::super::transaction::IO)
            );
            assert_eq!(observed, phases[..=i]);
            assert!(!root.exists());
        }
        let mut observed = Vec::new();
        run(Mode::Install, &mut |phase| {
            observed.push(phase);
            true
        })
        .unwrap();
        assert_eq!(observed, phases);
        run(Mode::Verify, &mut |_| panic!()).unwrap();
        observed.clear();
        assert!(run(Mode::Remove, &mut |phase| {
            observed.push(phase);
            assert!(!root.exists());
            false
        })
        .is_err());
        assert_eq!(observed, [AfterFiles]);
        assert_eq!(fs::read(file).unwrap(), b"payload");
        run(Mode::Verify, &mut |_| panic!()).unwrap();
        observed.clear();
        run(Mode::Remove, &mut |phase| {
            observed.push(phase);
            true
        })
        .unwrap();
        assert_eq!(observed, [AfterFiles]);
        fs::remove_dir(base).unwrap();
        fs::remove_dir(drive).unwrap();
    }
}
