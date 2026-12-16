//! Line-oriented progress and completion messages emitted by sysupdate.
//! Accept fragmented reads and ignore unrelated diagnostic lines.
extern crate alloc;

use alloc::string::String;

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub version: String,
    pub files: u64,
    pub download: u64,
    pub changed: u64,
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Available(Plan),
    Current(String),
    NoRelease,
    Done(String),
    Error(String),
}

#[derive(Default)]
pub struct Decoder {
    line: String,
    overflow: bool,
    result: Option<Reply>,
    pub progress: Option<u32>,
}

fn version(value: &str) -> Option<String> {
    // The selected version is passed back as a single command-line argument.
    if value.len() > 48
        || !value.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
    {
        return None;
    }
    Some(String::from(value))
}

impl Decoder {
    pub fn push(&mut self, data: &[u8]) {
        for &b in data {
            if b == b'\n' {
                self.end_line();
            } else if self.line.len() >= 256 || !b.is_ascii() {
                self.overflow = true;
            } else if !self.overflow {
                self.line.push(b as char);
            }
        }
    }

    fn end_line(&mut self) {
        if !self.overflow && self.line.starts_with("UPDATE ") && self.parse().is_none() {
            self.result = Some(Reply::Error("protocol".into()));
        }
        self.line.clear();
        self.overflow = false;
    }

    fn parse(&mut self) -> Option<()> {
        let mut fields = self.line.split_ascii_whitespace().skip(1);
        let reply = match fields.next()? {
            "PLAN" => Reply::Available(Plan {
                version: version(fields.next()?)?,
                files: fields.next()?.parse().ok()?,
                download: fields.next()?.parse().ok()?,
                changed: fields.next()?.parse().ok()?,
            }),
            "LATEST" => Reply::Current(version(fields.next()?)?),
            "NONE" => Reply::NoRelease,
            "ERROR" => Reply::Error(String::from(fields.next()?)),
            "DONE" => Reply::Done(version(fields.next()?)?),
            "PROGRESS" => {
                let progress: u32 = fields.next()?.parse().ok()?;
                if progress > 100 || fields.next().is_some() {
                    return None;
                }
                self.progress = Some(progress);
                return Some(());
            }
            _ => return None,
        };
        if fields.next().is_some() {
            return None;
        }
        if !matches!(self.result, Some(Reply::Error(_))) {
            self.result = Some(reply);
        }
        Some(())
    }

    /// The completion message must match the operation that was started.
    pub fn finish(mut self, install: Option<&str>, exit: u32) -> Reply {
        self.end_line();
        match self.result {
            Some(error @ Reply::Error(_)) => error,
            Some(Reply::Done(v)) if install == Some(v.as_str()) && exit == 0 => Reply::Done(v),
            Some(result @ (Reply::Available(_) | Reply::Current(_) | Reply::NoRelease))
                if install.is_none() && exit == 0 =>
            {
                result
            }
            _ => Reply::Error(
                if install.is_some() {
                    "install"
                } else {
                    "protocol"
                }
                .into(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_plan() {
        let mut d = Decoder::default();
        for b in b"trace\nUPDATE PLAN 0.4.99 12 4294967297 256\r\n" {
            d.push(&[*b]);
        }
        assert_eq!(
            d.finish(None, 0),
            Reply::Available(Plan {
                version: "0.4.99".into(),
                files: 12,
                download: 4294967297,
                changed: 256
            })
        );
    }
    #[test]
    fn verify_completion() {
        for (msg, exit, success) in [
            ("UPDATE DONE 1.0", 0, true),
            ("UPDATE DONE 2.0", 0, false),
            ("UPDATE DONE 1.0", 1, false),
            ("UPDATE PROGRESS 100", 0, false),
        ] {
            let mut d = Decoder::default();
            d.push(b"UPDATE PROGRESS 71\n");
            assert_eq!(d.progress, Some(71));
            d.push(msg.as_bytes());
            assert_eq!(
                matches!(d.finish(Some("1.0"), exit), Reply::Done(_)),
                success
            );
        }
    }
    #[test]
    fn invalid_plan_never_presents_install() {
        for msg in [
            "UPDATE PLAN 1.0 0 -12 90",
            "UPDATE PLAN /dev 1 4 5",
            "UPDATE PLAN --other 1 4 5",
            "UPDATE PLAN 1.0 1 2 3 extra",
            "UPDATE DONE 1.0",
            "UPDATE PROGRESS 101",
        ] {
            let mut d = Decoder::default();
            d.push(msg.as_bytes());
            assert!(matches!(d.finish(None, 0), Reply::Error(_)));
        }
    }
    #[test]
    fn final_error_and_empty_results() {
        for (msg, reply) in [
            ("UPDATE LATEST 1.1", Reply::Current("1.1".into())),
            ("UPDATE NONE", Reply::NoRelease),
            (
                "UPDATE ERROR storage\nUPDATE NONE",
                Reply::Error("storage".into()),
            ),
        ] {
            let mut d = Decoder::default();
            d.push(&[b'a'; 4096]);
            d.push(b"\n");
            d.push(msg.as_bytes());
            assert_eq!(d.finish(None, 0), reply);
        }
    }
}
