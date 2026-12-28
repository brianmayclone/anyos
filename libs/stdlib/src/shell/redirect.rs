//! Files behind `>`, `>>` and `2>`.

use super::expand::expand_word;
use crate::shell_line::{self, InputRedirect, Redirect};
use crate::{format, fs, ipc, process, String};

/// Takes `>`, `>>`, `2>` and the like out of a line. The name of the file can
/// have quotes and variables.
pub fn parse_redirects(line: &str, cwd: &str) -> (String, Option<Redirect>) {
    shell_line::parse_redirects(line, cwd, &expand_word)
}

/// The same for one command of a pipeline, with what the next one reads.
pub(super) fn parse_stage(line: &str, cwd: &str) -> (String, Option<Redirect>, shell_line::StageOutputs) {
    shell_line::parse_stage(line, cwd, &expand_word)
}

/// The same for `< file`.
pub fn parse_input_redirect(line: &str, cwd: &str) -> (String, Option<InputRedirect>) {
    shell_line::parse_input_redirect(line, cwd, &expand_word)
}

/// Creates the file of a redirect. It is there even if nothing is printed.
/// The error is the path that cannot be written. The command must not run then.
pub fn open_redirect(redirect: &mut Option<Redirect>) -> Result<(), String> {
    let mut next = redirect.as_mut();
    while let Some(redirect) = next {
        if redirect.open().is_none() {
            return Err(redirect.target.clone());
        }
        next = redirect.other.as_deref_mut();
    }
    Ok(())
}

impl Redirect {
    /// Descriptor of the file. The first call opens it, and empties it for `>`.
    fn open(&mut self) -> Option<u32> {
        if self.file.is_none() {
            let mode = if self.append { fs::O_APPEND } else { fs::O_TRUNC };
            let flags = fs::O_WRITE | fs::O_CREATE | mode;
            self.file = fs::File::open_with(&self.target, flags).ok().map(alloc::rc::Rc::new);
        }
        self.file.as_ref().map(|file| file.fd())
    }

    /// Descriptors for output and errors of a program
    pub(super) fn descriptors(&mut self) -> [Option<u32>; 2] {
        let own = self.open();
        if self.both {
            return [own, own];
        }
        if self.errors {
            return [None, own];
        }
        [own, self.other.as_mut().and_then(|errors| errors.open())]
    }
}

/// Write data to a redirect target file. The first call opens it, and empties
/// it for `>`. It stays open until the redirect is dropped.
pub fn write_redirect(redirect: &mut Redirect, data: impl AsRef<[u8]>) {
    if redirect.target == "/dev/null" {
        return;
    }
    redirect.open();
    let Some(file) = &redirect.file else { return };
    let mut data = data.as_ref();
    while !data.is_empty() {
        match file.put(data) {
            Ok(0) => return,
            Ok(n) => data = &data[n.min(data.len())..],
            Err(error) => {
                redirect.lost.get_or_insert(error);
                return;
            }
        }
    }
}

/// Closes the file after the last output. The error is a message for the user
/// if something did not arrive. The command has failed then.
pub fn finish_redirect(redirect: &mut Redirect) -> Result<(), String> {
    // Some file systems only know now that the disk is full.
    let closed = redirect.file.take().and_then(alloc::rc::Rc::into_inner).map_or(Ok(()), fs::File::finish);
    match redirect.lost.take().map_or(closed, Err) {
        Ok(()) => Ok(()),
        Err(error) => Err(format!("cannot write '{}': {}", redirect.target, error)),
    }
}

/// Room of a pipe. More cannot be left of a program that has ended. Others can
/// still write into its pipe, nobody waits for them.
pub const PIPE_ROOM: usize = 256 * 1024;

/// Output of a running program on its way to a file. The pipe carries only
/// this output, the rest goes to the terminal.
pub struct FileOutput {
    pub(super) redirect: Redirect,
    pub(super) pipe: u32,
}

impl FileOutput {
    /// Writes all that is left, see [`finish_redirect`].
    pub fn finish(mut self) -> Result<(), String> {
        self.save(true);
        finish_redirect(&mut self.redirect)
    }

    /// Writes what is there. A program that prints a lot gets a part of each
    /// call, the window needs the rest. `last` takes all that is left.
    pub fn save(&mut self, last: bool) {
        let mut bytes = alloc::vec![0u8; 64 * 1024];
        let start = crate::sys::uptime_ms();
        let mut any = false;
        let mut left = PIPE_ROOM;
        while last && left > 0 || !last && crate::sys::uptime_ms().wrapping_sub(start) < 25 {
            match ipc::pipe_read(self.pipe, &mut bytes) {
                0 | u32::MAX if any && !last => {
                    any = false;
                    process::sleep(1);
                }
                0 | u32::MAX => return,
                n => {
                    any = true;
                    left = left.saturating_sub(n as usize);
                    write_redirect(&mut self.redirect, &bytes[..n as usize]);
                }
            }
        }
    }
}

impl Drop for FileOutput {
    fn drop(&mut self) {
        ipc::pipe_close(self.pipe);
    }
}
