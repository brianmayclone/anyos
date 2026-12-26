//! Network of anyOS with cancellation and resumed downloads
use super::{disk::File, Error, Result, Stop};
use crate::{release::LATEST, Net};
use alloc::{format, string::String, vec::Vec};
use anyos_std::process;

const FORM: &str = "application/x-www-form-urlencoded";
/// Pauses before a lost connection is tried again, in seconds
const PAUSES: [u64; 4] = [1, 3, 6, 10];

fn fine() -> bool {
    (200..300).contains(&libhttp_client::last_status())
}
/// Value of a header in the last answer
fn header(all: &str, name: &str) -> Option<String> {
    let line = all.lines().filter_map(|l| l.split_once(':')).filter(|(n, _)| n.trim().eq_ignore_ascii_case(name)).last()?;
    Some(line.1.trim().into())
}

impl Net for Stop {
    type Error = Error;
    fn text(&self, url: &str, form: Option<&str>) -> Result<String> {
        // A second attempt helps against short interruptions.
        for pause in [0, 1, 4] {
            self.wait(pause)?;
            let answer = match form {
                Some(f) => libhttp_client::post(url, f.as_bytes(), FORM),
                None => libhttp_client::get(url),
            };
            match answer {
                Some(b) if fine() => return String::from_utf8(b).map_err(|_| Error::Damaged),
                _ if (400..500).contains(&libhttp_client::last_status()) => break,
                _ => {}
            }
        }
        self.check()?;
        Err(Error::Network)
    }
    fn bytes(&self, url: &str, limit: usize, progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>> {
        for pause in [0, 1, 4] {
            self.wait(pause)?;
            let mut out = Vec::new();
            let mut full = false;
            let whole = libhttp_client::stream_to(url, "Accept-Encoding: identity", &mut |part, total| {
                full |= out.len() + part.len() > limit || out.try_reserve(part.len()).is_err();
                if full || self.check().is_err() {
                    return false;
                }
                out.extend_from_slice(part);
                progress(out.len() as u64, total.into());
                true
            });
            self.check()?;
            if full {
                return Err(Error::Damaged);
            }
            if whole && fine() {
                return Ok(out);
            }
        }
        Err(Error::Network)
    }
    fn look(&self, url: &str) -> Result<(String, u64, String)> {
        self.check()?;
        if url == LATEST {
            // The library follows redirections by itself. The page names its
            // own address.
            let page = self.text(url, None)?;
            let at = page.split("<meta property=\"og:url\" content=\"").nth(1).and_then(|p| p.split('"').next());
            let at = at.ok_or(Error::Network)?;
            let at = if at.starts_with('/') { format!("https://github.com{at}") } else { at.into() };
            return Ok((at, 0, String::new()));
        }
        libhttp_client::request_with_headers(url, "HEAD", &[], "", "Accept-Encoding: identity").ok_or(Error::Network)?;
        if !fine() {
            return Err(Error::Network);
        }
        let all = libhttp_client::last_headers();
        let bytes = header(&all, "content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
        Ok((url.into(), bytes, header(&all, "last-modified").unwrap_or_default()))
    }
    fn wait(&self, seconds: u64) -> Result<()> {
        for _ in 0..seconds * 10 {
            self.check()?;
            process::sleep(100);
        }
        self.check()
    }
    fn odd(_: &str) -> Error {
        Error::Network
    }
    fn damaged() -> Error {
        Error::Damaged
    }
}

/// Load a file, continuing one that is there. The checksum is up to the caller.
pub fn file(url: &str, to: &str, size: u64, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let mut have = super::disk::size(to);
    if have > size {
        have = 0;
    }
    let mut misses = 0;
    while have < size {
        stop.check()?;
        let start = have;
        part(url, to, &mut have, size, stop, progress)?;
        misses = if have > start { 0 } else { misses + 1 };
        if have < size {
            stop.wait(*PAUSES.get(misses).ok_or(Error::Network)?)?;
        }
    }
    Ok(())
}
/// Load from `have` until the end or an interruption.
fn part(url: &str, to: &str, have: &mut u64, size: u64, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let headers = match *have {
        0 => String::from("Accept-Encoding: identity"),
        n => format!("Accept-Encoding: identity\r\nRange: bytes={n}-"),
    };
    let mut out: Option<File> = None;
    let mut waiting = Vec::with_capacity(1 << 20);
    let mut end = Ok(());
    libhttp_client::stream_to(url, &headers, &mut |part, total| {
        let step = (|| {
            stop.check()?;
            if out.is_none() {
                // The length tells whether this is the rest, everything, or
                // the page of an error.
                let total = u64::from(total);
                if total == size {
                    *have = 0;
                } else if total != size - *have {
                    return Err(Error::Network);
                }
                out = Some(if *have == 0 { File::create(to)? } else { File::change(to)? });
            }
            if *have + (waiting.len() + part.len()) as u64 > size {
                return Err(Error::Damaged);
            }
            waiting.extend_from_slice(part);
            if waiting.len() >= 1 << 20 {
                out.as_mut().unwrap().write_at(*have, &waiting)?;
                *have += waiting.len() as u64;
                waiting.clear();
                progress(*have, size);
            }
            Ok(())
        })();
        end = step;
        end.is_ok()
    });
    // Also after an interruption or a cancellation: what arrived is kept.
    if let Some(mut out) = out {
        if !matches!(end, Err(Error::Disk | Error::Full)) {
            out.write_at(*have, &waiting)?;
            *have += waiting.len() as u64;
        }
        out.finish()?;
    }
    match end {
        // Another attempt may help, the caller counts them.
        Err(Error::Network) => Ok(()),
        end => end,
    }
}
