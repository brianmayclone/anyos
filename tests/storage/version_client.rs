//! Exercise the real versions command on an isolated guest disk (#3203).
#![no_std]
#![no_main]

use alloc::{format, vec, vec::Vec};
use anyos_std::{
    args::quoted,
    fs::{self, versions, File, Read, Write},
    println, process,
};

anyos_std::entry!(main);

const ROOT: &str = "/Users/root/Client3203";
const FILE: &str = "/Users/root/Client3203/Über Datei.txt";
const COPY: &str = "/Users/root/Client3203/Saved copy.txt";
const STDOUT: &str = "/Users/root/Client3203/stdout.txt";
const STDERR: &str = "/Users/root/Client3203/stderr.txt";
const PROGRAM: &str = "/System/bin/versions";
const LARGE: usize = 17 * 1024 * 1024;

fn old() -> Vec<u8> {
    let mut data = b"First page of the saved version\n".to_vec();
    data.resize(8191, b' ');
    data.extend_from_slice("🦀 Second page of the saved version.\n".as_bytes());
    data
}

fn write(path: &str, data: &[u8]) {
    let mut file = File::create(path).unwrap();
    file.write_all(data).unwrap();
    file.finish().unwrap();
}

fn command(args: &str, expected: u32) -> Vec<u8> {
    let out = File::create(STDOUT).unwrap();
    let err = File::create(STDERR).unwrap();
    let child = process::spawn_files(
        PROGRAM,
        &format!("versions {args}"),
        u32::MAX,
        0,
        Some(out.fd()),
        Some(err.fd()),
        false,
    );
    assert_ne!(child, u32::MAX);
    let status = process::waitpid(child);
    out.finish().unwrap();
    err.finish().unwrap();
    let error = fs::read_to_string(STDERR).unwrap();
    println!("VC3203 {args} exit {status} {error}");
    assert_eq!(status, expected);
    if expected == 3 {
        assert!(error.contains("The file is in use."));
    }
    fs::read_to_vec(STDOUT).unwrap()
}

fn run() {
    versions::configure(&versions::Settings {
        enabled: true,
        merge_seconds: 0,
        largest_file: 1 << 30,
    })
    .unwrap();
    assert_eq!(fs::mkdir(ROOT), 0);
    let original = old();
    write(FILE, &original);
    fs::sync();
    let large = vec![b'X'; LARGE];
    write(FILE, &large);
    fs::sync();
    let rows = versions::list(FILE).unwrap();
    assert_eq!(rows.len(), 1);
    let id = rows[0].id;
    let path = quoted(FILE);
    let list = command(&format!("list {path}"), 0);
    assert!(core::str::from_utf8(&list)
        .unwrap()
        .contains(&format!("{id}\t{}\t", original.len())));
    assert_eq!(command(&format!("cat {path} {id}"), 0), original);
    let mut preview = versions::open(FILE, id).unwrap();
    assert_eq!(fs::lseek64(preview.fd(), 8189, fs::SEEK_SET), Some(8189));
    let mut bytes = [0; 10];
    assert_eq!(preview.read(&mut bytes).unwrap(), bytes.len());
    assert_eq!(bytes, original[8189..8199]);
    drop(preview);
    let save = format!("save {path} {id} {}", quoted(COPY));
    command(&save, 0);
    assert_eq!(fs::read_to_vec(COPY).unwrap(), original);
    write(COPY, b"preserve");
    command(&save, 1);
    assert_eq!(fs::read_to_vec(COPY).unwrap(), b"preserve");
    let held = File::open(FILE).unwrap();
    let restore = format!("restore {path} {id}");
    command(&restore, 3);
    assert!(fs::read_to_vec(FILE).unwrap() == large);
    assert_eq!(versions::list(FILE).unwrap(), rows);
    drop(held);
    command(&restore, 0);
    assert_eq!(fs::read_to_vec(FILE).unwrap(), original);
    let restored = versions::list(FILE).unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[0].size, LARGE as u64);
    assert!(command(&format!("cat {path} {}", restored[0].id), 0) == large);
    command(&format!("delete {path} 0"), 2);
    assert_eq!(versions::list(FILE).unwrap(), restored);
    command(&format!("delete {path} {id}"), 0);
    assert_eq!(versions::list(FILE).unwrap(), &restored[..1]);
    assert_eq!(fs::read_to_vec(FILE).unwrap(), original);
    println!("VC3203 COMMANDS_OK");
}

fn main() {
    run();
    // An independent file for a manual Finder pass.
    let folder = "/Users/root/Client3203/Preview";
    assert_eq!(fs::mkdir(folder), 0);
    let sample = format!("{folder}/Pages.txt");
    write(&sample, &old());
    fs::sync();
    write(&sample, b"Current version\n");
    fs::sync();
    assert_eq!(versions::list(&sample).unwrap().len(), 1);
    println!("VC3203 PREVIEW_READY");
}
