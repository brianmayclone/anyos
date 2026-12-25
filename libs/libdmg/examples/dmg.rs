//! `dmg list|verify FILE` and `dmg extract FILE FOLDER` for development.
use libdmg::{udif, Error, Kind, Result, Source};
use std::{fs, io::Write, os::unix::fs::FileExt, os::unix::fs::PermissionsExt, path::Path};

struct File(fs::File);
impl Source for File {
    fn len(&self) -> u64 {
        self.0.metadata().map_or(0, |m| m.len())
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        self.0.read_exact_at(buf, at).map_err(|_| Error::Io)
    }
}

/// Unpacked parts of a package, in a file without a name.
struct Room(File);
impl Room {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("dmg-{}", std::process::id()));
        let file = fs::File::options().read(true).write(true).create_new(true).open(&path).expect("temporary file");
        fs::remove_file(path).expect("temporary file");
        Room(File(file))
    }
}
impl Source for Room {
    fn len(&self) -> u64 {
        self.0.len()
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        self.0.read_at(at, buf)
    }
}
impl libdmg::pkg::Scratch for Room {
    fn append(&mut self, data: &[u8]) -> Result<()> {
        self.0 .0.write_all(data).map_err(|_| Error::Io)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let open = || Box::new(File(fs::File::open(&args[1]).expect("image")));
    if args[0] == "verify" {
        match udif::Image::open(open()) {
            Ok(udif::Opened::Image(i)) => println!("{:?}", i.verify()),
            Ok(_) => println!("no container"),
            Err(e) => println!("{e}"),
        }
        return;
    }
    let v = if libdmg::xar::Archive::is(&*open()) {
        let archive = libdmg::xar::Archive::open(open()).unwrap_or_else(|e| panic!("{e}"));
        let package = libdmg::pkg::open(&archive, Room::new(), &mut |_| Ok(())).unwrap_or_else(|e| panic!("{e}"));
        println!("signed {} scripts {}", archive.signature.is_some(), package.scripts);
        package.volume
    } else if libdmg::archive::is(&*open()) {
        libdmg::archive::open(&*open(), Room::new(), &mut |_| Ok(())).unwrap_or_else(|e| panic!("{e}"))
    } else {
        libdmg::open(open()).unwrap_or_else(|e| panic!("{e}"))
    };
    println!("{}: {} entries", v.name, v.nodes.len() - 1);
    for (i, n) in v.nodes.iter().enumerate().skip(1) {
        let path = v.path(i);
        if args[0] == "list" {
            println!("{:?} {:o} {} {path}", n.kind, n.mode, n.size);
            continue;
        }
        let to = Path::new(&args[2]).join(&path);
        match n.kind {
            Kind::Folder => fs::create_dir_all(&to).expect("folder"),
            Kind::Link => {
                let target = String::from_utf8(v.content(i, 4096).expect("link")).expect("link");
                std::os::unix::fs::symlink(target, &to).expect("link");
            }
            Kind::File => {
                let (mut out, mut part) = (fs::File::create(&to).expect("write"), vec![0; 1 << 22]);
                for at in (0..n.size).step_by(part.len()) {
                    let len = part.len().min((n.size - at) as usize);
                    v.read(i, at, &mut part[..len]).unwrap_or_else(|e| panic!("{path}: {e}"));
                    out.write_all(&part[..len]).expect("write");
                }
                fs::set_permissions(&to, fs::Permissions::from_mode(n.mode as u32 | 0o600)).expect("mode");
            }
        }
    }
}
