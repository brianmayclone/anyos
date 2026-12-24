//! Offline provisioning for fresh installations only. No user profiles or
//! application downloads. Boot-time repair remains available for upgrades.
use super::{log_raw, present, set_progress};
use anyos_std::{
    format,
    fs::{self, File, Read, Write},
    process,
};

fn run(path: &str, args: &str) -> bool {
    let pid = process::spawn(path, args);
    pid != 0 && pid != u32::MAX && process::waitpid(pid) == 0
}

pub(super) fn prepare(start: u32) -> Result<(), &'static str> {
    log_raw("Checking AXE");
    if !run("/System/bin/axe", "axe prepare-install") {
        return Err("Could not prepare Android applications.");
    }
    log_raw("Preparing WXE");
    if !run("/System/bin/wxe", "wxe --prepare-install") {
        return Err("Could not prepare Windows applications.");
    }
    let mut info = [0; 7];
    if fs::stat("/lxe.tar", &mut info) == 0 {
        log_raw("Installing offline LXE base");
        if unpack(info[1] as usize, start).is_none()
            || !present("/mnt/target/System/var/lxe/rootfs/bin/bash")
            || !present("/mnt/target/System/var/lxe/db/bookworm/bootstrap-state")
        {
            return Err("Could not prepare Linux applications.");
        }
    }
    log_raw("Application preparation complete");
    Ok(())
}

fn exact(file: &mut File, mut bytes: &mut [u8]) -> Option<()> {
    while !bytes.is_empty() {
        let n = file.read(bytes).ok()?;
        if n == 0 {
            return None;
        }
        bytes = &mut bytes[n..];
    }
    Some(())
}

fn field(bytes: &[u8]) -> Option<&str> {
    core::str::from_utf8(bytes.split(|b| *b == 0).next()?).ok()
}

fn octal(bytes: &[u8]) -> Option<usize> {
    usize::from_str_radix(field(bytes)?.trim(), 8).ok()
}

// Only the USTAR subset emitted by lxe-base.py. All real directories and
// files precede symlinks. No writes may follow a symlink through an ancestor.
fn unpack(total: usize, start: u32) -> Option<()> {
    let mut src = File::open("/lxe.tar").ok()?;
    let mut header = [0u8; 512];
    let mut buf = [0u8; 65536];
    let mut offset = 0usize;
    let mut links = false;
    let mut last = start;
    loop {
        exact(&mut src, &mut header)?;
        offset += 512;
        if header == [0; 512] {
            exact(&mut src, &mut header)?;
            return (header == [0; 512] && links && total.checked_sub(offset)? <= 10240)
                .then_some(());
        }
        let sum = octal(&header[148..156])?;
        header[148..156].fill(b' ');
        if &header[257..263] != b"ustar\0"
            || header.iter().map(|b| *b as usize).sum::<usize>() != sum
        {
            log_raw("Invalid LXE archive header");
            return None;
        }
        let prefix = field(&header[345..500])?;
        let name = field(&header[..100])?.trim_end_matches('/');
        let rel = if prefix.is_empty() {
            format!("{}", name)
        } else {
            format!("{}/{}", prefix, name)
        };
        let parts = rel.split('/');
        if !["System/var/lxe", "System/share/lxe"]
            .iter()
            .any(|root| rel == *root || rel.strip_prefix(*root).is_some_and(|s| s.starts_with('/')))
            || parts
                .clone()
                .any(|s| matches!(s, "" | "." | "..") || s.contains('\\'))
        {
            return None;
        }
        let path = format!("/mnt/target/{}", rel);
        let mut size = octal(&header[124..136])?;
        let kind = header[156];
        if (links && kind != b'2')
            || (kind != b'0' && size != 0)
            || size > total.checked_sub(offset)?
        {
            return None;
        }
        let mut st = [0; 7];
        let exists = fs::lstat(&path, &mut st) == 0;
        if exists && st[2] & 1 != 0 {
            return None;
        }
        let ok = match kind {
            b'5' => {
                if exists {
                    st[0] == 1
                } else {
                    fs::mkdir(&path) == 0
                }
            }
            b'2' => {
                links = true;
                let target = field(&header[157..257])?;
                if !rel.starts_with("System/var/lxe/rootfs/")
                    || target.is_empty()
                    || target.starts_with('/')
                    || target.contains('\\')
                {
                    return None;
                }
                let mut depth = parts.count().checked_sub(5)?;
                for component in target.split('/') {
                    match component {
                        ".." => depth = depth.checked_sub(1)?,
                        "." | "" => (),
                        _ => depth += 1,
                    }
                }
                // A symlink in an earlier entry cannot become the parent
                // of another link, even on a case-insensitive volume.
                for (i, _) in path.match_indices('/').skip(4) {
                    let mut parent = [0; 7];
                    if fs::lstat(&path[..i], &mut parent) != 0
                        || parent[0] != 1
                        || parent[2] & 1 != 0
                    {
                        return None;
                    }
                }
                if exists {
                    // Debian ships pam.7.gz -> PAM.7.gz. On exFAT the
                    // original already resolves through both spellings.
                    let (dir, leaf) = path.rsplit_once('/')?;
                    st[0] == 0
                        && leaf != target
                        && leaf.eq_ignore_ascii_case(target)
                        && fs::read_dir(dir)
                            .ok()?
                            .any(|e| e.name == target && e.is_file() && !e.is_symlink)
                } else {
                    fs::symlink(target, &path) == 0
                }
            }
            b'0' => {
                let mut dst = File::create(&path).map_err(|_| log_raw(&path)).ok()?;
                while size > 0 {
                    let n = size.min(buf.len());
                    let padded = (n + 511) & !511;
                    exact(&mut src, &mut buf[..padded])?;
                    dst.write_all(&buf[..n]).map_err(|_| log_raw(&path)).ok()?;
                    offset += padded;
                    size -= n;
                }
                drop(dst);
                fs::chmod_unix(&path, (octal(&header[100..108])? & 0o777) as u16);
                true
            }
            _ => false,
        };
        if !ok {
            log_raw(&path);
            return None;
        }
        let progress = start + ((99 - start) as usize * offset / total) as u32;
        if progress > last {
            set_progress(progress);
            last = progress;
        }
    }
}
