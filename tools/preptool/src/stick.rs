//! Removable drives: list, erase, write and compare. Drives of the system are
//! never offered. The part with administrator rights looks at the drive again
//! and refuses everything that is not exactly the chosen one.
use crate::net::{Error, Result, Stop};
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

/// Blocks as large as any stick writes at once. The size also satisfies the
/// alignment that unbuffered access needs.
pub const CHUNK: usize = 4 << 20;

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

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Writing,
    Checking,
}
/// Adds to an error of the system where it happened.
pub fn at(place: impl std::fmt::Display) -> impl Fn(io::Error) -> io::Error {
    move |e| io::Error::new(e.kind(), format!("{e} [{place}]"))
}
/// Read until the buffer is full or the source ends.
fn fill(from: &mut impl Read, b: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < b.len() {
        match from.read(&mut b[n..])? {
            0 => break,
            more => n += more,
        }
    }
    Ok(n)
}
/// Write an image and compare what the drive returns. The first block comes
/// last, so that an interrupted stick does not look like a usable one.
/// `settle` makes sure that reading does not come from memory.
pub fn write<D: Read + Write + Seek>(
    image: &mut (impl Read + Seek),
    drive: &mut D,
    bytes: u64,
    settle: impl FnOnce(&mut D) -> io::Result<()>,
    stop: &Stop,
    progress: &mut dyn FnMut(Step, u64),
) -> Result<()> {
    let disk = Error::Disk;
    let (mut ours, mut theirs) = (Buffer::new(), Buffer::new());
    let chunk = CHUNK as u64;
    // Clear the start, which removes the old partition table.
    drive.seek(SeekFrom::Start(0)).map_err(disk)?;
    drive.write_all(ours.get()).map_err(at("start")).map_err(disk)?;
    let blocks = bytes.div_ceil(chunk);
    for (n, block) in (1..blocks).chain([0]).enumerate() {
        stop.check()?;
        let b = ours.get();
        image.seek(SeekFrom::Start(block * chunk)).map_err(disk)?;
        let have = fill(image, b).map_err(disk)?;
        if have as u64 != chunk.min(bytes - block * chunk) {
            return Err(Error::Damaged);
        }
        // Whole sectors, also for drives with large ones
        let whole = have.next_multiple_of(4096);
        b[have..whole].fill(0);
        drive.seek(SeekFrom::Start(block * chunk)).map_err(disk)?;
        drive.write_all(&b[..whole]).map_err(at(format_args!("write {}", block * chunk))).map_err(disk)?;
        progress(Step::Writing, ((n as u64 + 1) * chunk).min(bytes));
    }
    drive.flush().map_err(disk)?;
    settle(drive).map_err(disk)?;
    image.seek(SeekFrom::Start(0)).map_err(disk)?;
    drive.seek(SeekFrom::Start(0)).map_err(disk)?;
    for block in 0..blocks {
        stop.check()?;
        let have = fill(image, ours.get()).map_err(disk)?;
        let whole = have.next_multiple_of(4096);
        drive.read_exact(&mut theirs.get()[..whole]).map_err(at(format_args!("read {}", block * chunk))).map_err(disk)?;
        if ours.get()[..have] != theirs.get()[..have] {
            return Err(Error::Damaged);
        }
        progress(Step::Checking, ((block + 1) * chunk).min(bytes));
    }
    Ok(())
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
    let text = match &result {
        Ok(()) => "OK".into(),
        Err(Error::Damaged) => "E damaged".into(),
        Err(Error::Stopped) => "E stopped".into(),
        Err(Error::Network(e)) => format!("E {e}"),
        Err(Error::Disk(e)) => format!("E {}", e.to_string().replace('\n', " ")),
    };
    let _ = writeln!(line, "{text}");
    i32::from(result.is_err())
}
fn run(order: &Order, line: &mut std::net::TcpStream) -> Result<()> {
    let gone = || Error::Network("drive".into());
    if !list().contains(&order.drive) {
        return Err(gone());
    }
    let mut image = fs::File::open(Path::new(&order.image)).map_err(Error::Disk)?;
    let bytes = image.metadata().map_err(Error::Disk)?.len();
    if bytes == 0 || bytes.next_multiple_of(4096) > order.drive.bytes {
        return Err(Error::Network("size".into()));
    }
    let mut drive = system::open(&order.drive).map_err(Error::Disk)?;
    let stop = Stop::default();
    let result = write(&mut image, &mut drive.file, bytes, system::settle, &stop, &mut |step, n| {
        // Without a listener nobody wants the result any more.
        let mark = if step == Step::Writing { 'W' } else { 'C' };
        if writeln!(line, "{mark} {n}").is_err() {
            stop.set();
        }
    });
    drive.finish();
    result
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
            d.get_mut()[CHUNK + 77] ^= 4;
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
