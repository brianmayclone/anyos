//! Carries saved games between the game and files the player chooses. The
//! window for that comes from `zenity`, beside the game, which goes on.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use libanysky::play::parcel::{Parcel, Reply, KIND, LARGEST};
use libanysky::words::t;

pub struct Courier {
    program: &'static str,
    out: Option<(Child, Parcel)>,
}

impl Courier {
    pub fn new(program: &'static str) -> Courier {
        Courier { program, out: None }
    }

    /// Ask the player. An answer comes at once only if that is not possible.
    pub fn go(&mut self, parcel: Parcel) -> Option<Reply> {
        let mut ask = Command::new(self.program);
        ask.arg("--file-selection").arg(format!("--title={}", parcel.title()));
        match &parcel {
            // Version 4 of zenity does not show a proposal for a new name, so
            // the player only chooses the folder. It begins at home, because
            // among what was used last there may be no folder to choose.
            Parcel::Send { .. } => {
                let home = std::env::var("HOME").unwrap_or_default();
                ask.arg("--directory").arg(format!("--filename={}/", home.trim_end_matches('/')))
            }
            Parcel::Fetch => ask.arg(format!("--file-filter=anySky | *.{KIND}")).arg(format!("--file-filter={} | *", t("Alle Dateien"))),
        };
        match ask.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(child) => {
                self.out = Some((child, parcel));
                None
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Some(Reply::Nowhere),
            Err(_) => Some(Reply::Failed),
        }
    }

    /// Whether the player has chosen in the meantime.
    pub fn back(&mut self) -> Option<Reply> {
        let done = self.out.as_mut()?.0.try_wait();
        if matches!(done, Ok(None)) {
            return None;
        }
        let (mut child, parcel) = self.out.take()?;
        let mut path = String::new();
        let read = child.stdout.take().map(|mut o| o.read_to_string(&mut path));
        let path = path.strip_suffix('\n').unwrap_or(&path);
        Some(match done {
            // 1 is what it says when nothing was chosen.
            Ok(Some(status)) if status.code() == Some(1) => Reply::Cancelled,
            Ok(Some(status)) if status.success() && !path.is_empty() && matches!(read, Some(Ok(_))) => carry(parcel, Path::new(path)),
            _ => Reply::Failed,
        })
    }
}

impl Drop for Courier {
    fn drop(&mut self) {
        if let Some((mut child, _)) = self.out.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn carry(parcel: Parcel, path: &Path) -> Reply {
    match parcel {
        Parcel::Send { name, data } => {
            let plain = name.trim_end_matches(&format!(".{KIND}")).to_string();
            for n in 1..1000 {
                let name = if n == 1 { name.clone() } else { format!("{plain} {n}.{KIND}") };
                let path = path.join(&name);
                // What is there already stays.
                match File::create_new(&path) {
                    Ok(mut file) => {
                        if file.write_all(&data).and_then(|()| file.sync_all()).is_ok() {
                            return Reply::Sent(name);
                        }
                        // Half a game is of no use to anybody.
                        let _ = fs::remove_file(&path);
                        return Reply::Failed;
                    }
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                    Err(_) => return Reply::Failed,
                }
            }
            Reply::Failed
        }
        Parcel::Fetch => match fs::metadata(path) {
            Ok(m) if m.is_file() && m.len() <= LARGEST => fs::read(path).map_or(Reply::Failed, Reply::Fetched),
            _ => Reply::Failed,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A program in place of zenity that does what this script says.
    fn ask(name: &str, script: &str, parcel: Parcel) -> Reply {
        let folder = std::env::temp_dir().join(format!("anysky-courier-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("zenity");
        fs::write(&program, format!("#!/bin/sh\ncd '{}'\n{script}\n", folder.display())).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let mut c = Courier::new(program.to_str().unwrap().to_string().leak());
        let mut reply = c.go(parcel);
        while reply.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            reply = c.back();
        }
        fs::remove_dir_all(&folder).unwrap();
        reply.unwrap()
    }

    #[test]
    fn files_go_out_and_come_in() {
        let send = || Parcel::Send { name: "Insel über Bern.anysky".into(), data: b"all of it".to_vec() };
        assert_eq!(ask("in", "printf abc > 'a b'; echo \"$PWD/a b\"", Parcel::Fetch), Reply::Fetched(b"abc".to_vec()));
        assert_eq!(ask("out", "echo \"$PWD\"", send()), Reply::Sent("Insel über Bern.anysky".into()));
        assert_eq!(ask("twice", "touch 'Insel über Bern.anysky'; echo \"$PWD\"", send()), Reply::Sent("Insel über Bern 2.anysky".into()));
        assert_eq!(ask("no", "exit 1", send()), Reply::Cancelled);
        assert_eq!(ask("folder", "echo \"$PWD\"", Parcel::Fetch), Reply::Failed);
        assert_eq!(ask("large", "truncate -s 17M big; echo \"$PWD/big\"", Parcel::Fetch), Reply::Failed);
        assert_eq!(ask("lost", "echo /nowhere/at/all", send()), Reply::Failed);
        assert_eq!(Courier::new("/nowhere/zenity").go(Parcel::Fetch), Some(Reply::Nowhere));
    }
}
