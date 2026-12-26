//! Removable drives: list, erase, write and compare. Drives of the system are
//! never offered. The part with administrator rights looks at the drive again
//! and refuses everything that is not exactly the chosen one.
use crate::net::{Error, Result, Stop};
pub use libprep::stick::CHUNK;
use libprep::stick::{self, Step};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

#[cfg(target_os = "linux")]
#[path = "stick_linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "stick_macos.rs"]
mod system;
#[cfg(windows)]
#[path = "stick_windows.rs"]
mod system;
pub use system::{list, start_helper};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Name for the system
    pub id: String,
    /// Maker and model
    pub name: String,
    pub bytes: u64,
}

/// Memory at an address that unbuffered access accepts
pub struct Buffer(Vec<u8>, usize);
impl Buffer {
    pub fn new() -> Self {
        let b = vec![0; CHUNK + 4096];
        let at = b.as_ptr().align_offset(4096);
        Self(b, at)
    }
    pub fn get(&mut self) -> &mut [u8] {
        &mut self.0[self.1..self.1 + CHUNK]
    }
}

/// Adds to an error of the system where it happened.
pub fn at(place: impl std::fmt::Display) -> impl Fn(io::Error) -> io::Error {
    move |e| io::Error::new(e.kind(), format!("{e} [{place}]"))
}
struct Job<'a, I, D, S> {
    image: &'a mut I,
    drive: &'a mut D,
    settle: S,
    stop: &'a Stop,
    progress: Progress<'a>,
}
impl<I: Read + Seek, D: Read + Write + Seek, S: Fn(&mut D) -> io::Result<()>> stick::Job for Job<'_, I, D, S> {
    type Error = Error;
    fn image(&mut self, from: u64, b: &mut [u8]) -> Result<()> {
        self.image.seek(SeekFrom::Start(from)).and_then(|_| self.image.read_exact(b)).map_err(at("image")).map_err(Error::Disk)
    }
    fn write(&mut self, to: u64, b: &[u8]) -> Result<()> {
        self.drive.seek(SeekFrom::Start(to)).and_then(|_| self.drive.write_all(b)).map_err(at(format_args!("write {to}"))).map_err(Error::Disk)
    }
    fn read(&mut self, from: u64, b: &mut [u8]) -> Result<()> {
        self.drive.seek(SeekFrom::Start(from)).and_then(|_| self.drive.read_exact(b)).map_err(at(format_args!("read {from}"))).map_err(Error::Disk)
    }
    fn settle(&mut self) -> Result<()> {
        self.drive.flush().map_err(Error::Disk)?;
        (self.settle)(self.drive).map_err(at("settle")).map_err(Error::Disk)
    }
    fn check(&mut self) -> Result<()> {
        self.stop.check()
    }
    fn progress(&mut self, step: Step, bytes: u64) {
        (self.progress)(step, bytes)
    }
    fn differs() -> Error {
        Error::Damaged
    }
}
/// Write an image and compare, see `libprep::stick`. `settle` makes sure that
/// reading does not come from memory.
pub fn write<D: Read + Write + Seek>(
    image: &mut (impl Read + Seek),
    drive: &mut D,
    bytes: u64,
    settle: impl Fn(&mut D) -> io::Result<()>,
    stop: &Stop,
    progress: Progress,
) -> Result<()> {
    let (mut ours, mut theirs) = (Buffer::new(), Buffer::new());
    stick::write(&mut Job { image, drive, settle, stop, progress }, bytes, ours.get(), theirs.get())
}

/// Arguments for the part with administrator rights
pub struct Order {
    pub drive: Drive,
    pub image: String,
    pub port: u16,
    pub token: String,
}
pub const FLAG: &str = "--write-stick";
impl Order {
    pub fn arguments(&self) -> Vec<String> {
        let d = &self.drive;
        [FLAG, &d.id, &d.bytes.to_string(), &d.name, &self.image, &self.port.to_string(), &self.token].map(String::from).to_vec()
    }
    pub fn parse(a: &[String]) -> Option<Self> {
        let [flag, id, bytes, name, image, port, token] = a else { return None };
        (flag == FLAG).then_some(())?;
        let drive = Drive { id: id.clone(), name: name.clone(), bytes: bytes.parse().ok()? };
        Some(Self { drive, image: image.clone(), port: port.parse().ok()?, token: token.clone() })
    }
}

/// Runs with administrator rights. Reports to the program that asked for it
/// over a local connection: `W bytes`, `C bytes`, then `OK` or `E reason`.
pub fn helper(order: &Order) -> i32 {
    let Ok(mut line) = std::net::TcpStream::connect(("127.0.0.1", order.port)) else { return 2 };
    if writeln!(line, "{}", order.token).is_err() {
        return 2;
    }
    let result = run(order, &mut line);
    report(&result, &mut line);
    i32::from(result.is_err())
}
/// The last line, which `job::follow` understands
fn report(result: &Result<()>, line: &mut impl Write) {
    let text = match result {
        Ok(()) => "OK".into(),
        Err(Error::Damaged) => "E damaged".into(),
        Err(Error::Stopped) => "E stopped".into(),
        Err(Error::Network(e)) => format!("E {e}"),
        Err(Error::Disk(e)) if e.kind() == io::ErrorKind::ResourceBusy => "E busy".into(),
        Err(Error::Disk(e)) => format!("E {}", e.to_string().replace('\n', " ")),
    };
    let _ = writeln!(line, "{text}");
}
fn run(order: &Order, line: &mut impl Write) -> Result<()> {
    perform(order, line, &list, |image, bytes, stop, progress| {
        let mut drive = system::open(&order.drive).map_err(Error::Disk)?;
        let result = write(image, &mut drive.file, bytes, system::settle, stop, progress);
        drive.finish();
        result
    })
}
type Progress<'a> = &'a mut dyn FnMut(Step, u64);
/// Everything around the access of the system: `offered` lists the drives,
/// `put` opens the chosen one and writes.
fn perform(
    order: &Order,
    line: &mut impl Write,
    offered: &dyn Fn() -> Vec<Drive>,
    put: impl FnOnce(&mut fs::File, u64, &Stop, Progress) -> Result<()>,
) -> Result<()> {
    let gone = || Error::Network("drive".into());
    if !offered().contains(&order.drive) {
        return Err(gone());
    }
    let mut image = fs::File::open(Path::new(&order.image)).map_err(Error::Disk)?;
    let bytes = image.metadata().map_err(Error::Disk)?.len();
    if bytes == 0 || bytes.next_multiple_of(4096) > order.drive.bytes {
        return Err(Error::Network("size".into()));
    }
    let stop = Stop::default();
    let result = put(&mut image, bytes, &stop, &mut |step, n| {
        // Without a listener nobody wants the result any more.
        let mark = if step == Step::Writing { 'W' } else { 'C' };
        if writeln!(line, "{mark} {n}").is_err() {
            stop.set();
        }
    });
    // Each system has other errors for a drive that was pulled out, and needs
    // a moment to notice.
    if matches!(&result, Err(Error::Disk(e)) if e.kind() != io::ErrorKind::ResourceBusy) {
        for _ in 0..10 {
            if !offered().contains(&order.drive) {
                return Err(gone());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    result
}

/// A drive in memory with one fault, for the way from the writing part to the
/// message that the user sees
#[cfg(test)]
pub mod fake {
    use super::*;
    #[derive(Clone, Copy, PartialEq, Debug)]
    pub enum Fault {
        None,
        /// Pulled out after so many bytes were written
        PulledWriting(u64),
        /// Pulled out after so many bytes were read back
        PulledReading(u64),
        /// Accepts everything and forgets one bit, like a forged stick
        Forgets,
        /// Fails at this place but stays connected
        Broken(u64),
        /// Another program has it
        Busy,
        /// Pulled out before the writing part looks
        Missing,
    }
    struct Fake {
        data: io::Cursor<Vec<u8>>,
        fault: Fault,
        read: u64,
        written: u64,
        here: std::rc::Rc<std::cell::Cell<bool>>,
    }
    impl Fake {
        fn pass(&mut self, moved: u64, limit: Option<u64>) -> io::Result<()> {
            if limit.is_some_and(|l| moved > l) {
                self.here.set(false);
            }
            if self.here.get() { Ok(()) } else { Err(io::Error::other("no such device")) }
        }
    }
    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            let limit = if let Fault::PulledReading(n) = self.fault { Some(n) } else { None };
            self.read += b.len() as u64;
            self.pass(self.read, limit)?;
            self.data.read(b)
        }
    }
    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let limit = if let Fault::PulledWriting(n) = self.fault { Some(n) } else { None };
            self.written += b.len() as u64;
            self.pass(self.written, limit)?;
            if matches!(self.fault, Fault::Broken(at) if self.data.position() + b.len() as u64 > at) {
                return Err(io::Error::other("input/output error"));
            }
            self.data.write(b)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Seek for Fake {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.data.seek(to)
        }
    }
    /// What `helper` does, on the drive in memory. Returns what is on it.
    pub fn helper(order: &Order, fault: Fault) -> Vec<u8> {
        let mut line = std::net::TcpStream::connect(("127.0.0.1", order.port)).unwrap();
        writeln!(line, "{}", order.token).unwrap();
        let here = std::rc::Rc::new(std::cell::Cell::new(fault != Fault::Missing));
        let mut left = Vec::new();
        let offered = || if here.get() { vec![order.drive.clone()] } else { Vec::new() };
        let result = perform(order, &mut line, &offered, |image, bytes, stop, progress| {
            if fault == Fault::Busy {
                return Err(Error::Disk(io::Error::from(io::ErrorKind::ResourceBusy)));
            }
            let data = io::Cursor::new(vec![0xee; order.drive.bytes as usize]);
            let mut drive = Fake { data, fault, read: 0, written: 0, here: here.clone() };
            let settle = |d: &mut Fake| {
                if fault == Fault::Forgets {
                    d.data.get_mut()[CHUNK + 77] = 0;
                }
                Ok(())
            };
            let result = write(image, &mut drive, bytes, settle, stop, progress);
            left = drive.data.into_inner();
            result
        });
        report(&result, &mut line);
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn image(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 31 >> 3) as u8 | 1).collect()
    }
    #[test]
    fn writes_and_compares() {
        for n in [2048, CHUNK, CHUNK * 2 + 2048] {
            let source = image(n);
            let mut drive = Cursor::new(vec![0xee; CHUNK * 4]);
            let mut steps = Vec::new();
            write(&mut Cursor::new(&source), &mut drive, n as u64, |_| Ok(()), &Stop::default(), &mut |s, b| steps.push((s, b))).unwrap();
            let drive = drive.into_inner();
            assert!(drive[..n] == source[..]);
            assert_eq!(steps.last(), Some(&(Step::Checking, n as u64)));
        }
    }
    #[test]
    fn notices_a_drive_that_forgets() {
        let source = image(CHUNK * 2);
        let mut drive = Cursor::new(vec![0; CHUNK * 3]);
        let broken = |d: &mut Cursor<Vec<u8>>| {
            d.get_mut()[CHUNK + 77] = 0;
            Ok(())
        };
        let end = write(&mut Cursor::new(&source), &mut drive, source.len() as u64, broken, &Stop::default(), &mut |_, _| {});
        assert!(matches!(end, Err(Error::Damaged)));
    }
    #[test]
    fn an_interrupted_stick_has_no_start() {
        let source = image(CHUNK * 3);
        let mut drive = Cursor::new(vec![0xee; CHUNK * 3]);
        let stop = Stop::default();
        let halt = stop.clone();
        let end = write(&mut Cursor::new(&source), &mut drive, source.len() as u64, |_| Ok(()), &stop, &mut |_, _| halt.set());
        assert!(matches!(end, Err(Error::Stopped)));
        assert!(drive.get_ref()[..CHUNK].iter().all(|b| *b == 0));
    }
    #[test]
    fn orders_survive_the_command_line() {
        let drive = Drive { id: "sdz".into(), name: "Some \"Stick\" 3.0".into(), bytes: 9 };
        let o = Order { drive, image: "/tmp/a b.iso".into(), port: 7, token: "t".into() };
        let back = Order::parse(&o.arguments()).unwrap();
        assert_eq!((back.drive, back.image, back.port), (o.drive, o.image, 7));
    }
    /// The access of this system, on a virtual drive that the caller made:
    /// `ANYOS_PREP_TEST_DRIVE=id,bytes`. It is erased. Not a part of the
    /// program, which offers removable drives only.
    #[test]
    fn writes_a_virtual_drive() {
        let Ok(text) = std::env::var("ANYOS_PREP_TEST_DRIVE") else { return };
        let (id, bytes) = text.split_once(',').unwrap();
        let drive = Drive { id: id.into(), name: String::new(), bytes: bytes.parse().unwrap() };
        assert!(!list().iter().any(|d| d.id == drive.id), "a virtual drive is not removable");
        let source = image(CHUNK * 5 + 2048);
        let mut open = system::open(&drive).unwrap();
        write(&mut Cursor::new(&source), &mut open.file, source.len() as u64, system::settle, &Stop::default(), &mut |_, _| {}).unwrap();
        // Look again through a new access. macOS ejects at the end, and a
        // virtual drive is gone then.
        if cfg!(target_os = "macos") {
            drop(open);
        } else {
            open.finish();
        }
        let mut open = system::open(&drive).unwrap();
        let mut b = Buffer::new();
        open.file.seek(SeekFrom::Start(0)).unwrap();
        open.file.read_exact(b.get()).unwrap();
        assert!(b.get()[..] == source[..CHUNK]);
        open.finish();
    }
}
