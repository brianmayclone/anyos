//! Makes packages on the development machine, see `docs/packages.md`.
use libanypkg::{build, manifest::hex, unpack, Item, Manifest, Package};
use std::{collections::HashMap, error::Error, fs, io::Read, path::Path};

const USAGE: &str = "Usage: anypkg-make COMMAND
  key FILE                       make a new secret key and show its public key
  build APP.app KEY OUT --publisher NAME --system VERSION [--arch ARCH]
                                 pack and sign the folder of an application
  publishers LIST KEY OUT        sign a list of publishers with a root key
  show FILE                      check a package and show what it contains";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn new_key(path: &str) -> Result<()> {
    let mut seed = [0; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
    let mut file = fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    std::io::Write::write_all(&mut file.open(path)?, format!("{}\n", hex(&seed)).as_bytes())?;
    println!("{}", hex(&libtls::crypto::ed25519::public_key(&seed)));
    Ok(())
}
fn key(path: &str) -> Result<[u8; 32]> {
    Ok(libanypkg::manifest::unhex(fs::read_to_string(path)?.trim()).ok_or("the key file is damaged")?)
}
/// `exec` is a program without the mark of one: anyOS also starts plain code.
fn collect(dir: &Path, inside: &str, exec: &str, content: &mut build::Content) -> Result<()> {
    let mut all = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    all.sort_by_key(|e| e.file_name());
    for entry in all {
        let name = entry.file_name().into_string().map_err(|_| "a file name is not valid text")?;
        let path = format!("{inside}{name}");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            content.folder(&path);
            collect(&entry.path(), &format!("{path}/"), exec, content)?;
        } else if kind.is_file() {
            let data = fs::read(entry.path())?;
            content.file(&path, &data, path == exec || data.starts_with(b"\x7fELF"));
        } else {
            return Err(format!("{path} is a link. A package has only files and folders.").into());
        }
    }
    Ok(())
}
fn make(app: &str, secret: &str, out: &str, options: &[String]) -> Result<()> {
    let mut given = HashMap::new();
    for pair in options.chunks(2) {
        match pair {
            [name, value] if ["--publisher", "--system", "--arch"].contains(&name.as_str()) => given.insert(name.as_str(), value.clone()),
            _ => return Err(USAGE.into()),
        };
    }
    let mut option = |name: &str| given.remove(name);
    let info = fs::read_to_string(Path::new(app).join("Info.conf"))?;
    let value = |key: &str| {
        info.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string()).unwrap_or_default()
    };
    let manifest = Manifest {
        id: value("id"),
        name: value("name"),
        version: value("version"),
        publisher: option("--publisher").ok_or("--publisher is missing")?,
        arch: option("--arch").unwrap_or("x86_64".into()),
        system: option("--system").ok_or("--system is missing")?,
        rights: value("capabilities").split(',').map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect(),
        items: Vec::new(),
    };
    let mut content = build::Content::default();
    collect(Path::new(app), "", &value("exec"), &mut content)?;
    fs::write(out, build::package(manifest, content, &key(secret)?)?)?;
    show(out)
}
fn show(path: &str) -> Result<()> {
    let file = fs::read(path)?;
    let package = Package::open(&file[..])?;
    let mut info = Vec::new();
    unpack(&file[..], &package, &mut |item, part, _| {
        if item.path() == "Info.conf" {
            info.extend_from_slice(part);
        }
        Ok(())
    })?;
    let m = &package.manifest;
    m.agrees_with(std::str::from_utf8(&info)?)?;
    let files = m.items.iter().filter(|i| matches!(i, Item::File { .. })).count();
    println!("{} {} ({})", m.name, m.version, m.id);
    println!("Publisher: {}, not compared with a list", m.publisher);
    println!("Key:       {}", hex(&package.key));
    println!("Runs on:   {}, anyOS {} or newer", m.arch, m.system);
    println!("Rights:    {}", m.rights.join(", "));
    println!("Content:   {files} files, {} bytes, {} in the package", m.bytes(), file.len());
    Ok(())
}
fn run(args: &[String]) -> Result<()> {
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["key", path] => new_key(path),
        ["build", app, secret, out, ..] => make(app, secret, out, &args[4..]),
        ["publishers", list, secret, out] => Ok(fs::write(out, build::publishers(&fs::read_to_string(list)?, &key(secret)?)?)?),
        ["show", path] => show(path),
        _ => Err(USAGE.into()),
    }
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Err(error) = run(&args) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
