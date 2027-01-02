//! rustc --edition 2021 --test tests/init_retire_asl.rs -o /tmp/init-retire-asl
//! Run the actual init migration against isolated host directories.
extern crate self as anyos_std;
pub use std::{format, println, string::String, vec::Vec};

#[path = "../system/init/src/retire_asl.rs"]
mod retire_asl;
#[path = "../system/init/src/retire_code.rs"]
mod retire_code;
#[path = "../system/init/src/driver_staging.rs"]
mod driver_staging;

use std::fs as host;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

thread_local! {
    static ROOT: PathBuf = std::env::temp_dir().join(format!(
        "anyos-retire-{}-{:?}", std::process::id(),std::thread::current().id()));
}
fn path(name: &str) -> PathBuf {
    ROOT.with(|root| root.join(name.strip_prefix('/').unwrap()))
}

pub mod error {
    pub enum Error {
        NotFound,
        Io,
    }
}

mod fs {
    use super::*;
    pub fn readdir(name: &str, _: &mut [u8]) -> u32 {
        host::read_dir(path(name)).map_or(u32::MAX, |items| items.count() as u32)
    }
    pub fn lstat_result(name: &str, st: &mut [u32; 7]) -> Result<u32, error::Error> {
        if name == "/System/bin/asld" && path("/ioerror").exists() {
            return Err(error::Error::Io);
        }
        let meta = path(name).symlink_metadata().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => error::Error::NotFound,
            _ => error::Error::Io,
        })?;
        st[0] = meta.is_dir() as u32;
        st[1] = meta.len() as u32;
        st[2] = meta.is_symlink() as u32;
        Ok(0)
    }
    pub fn read_to_vec(name: &str) -> std::io::Result<Vec<u8>> {
        host::read(path(name))
    }
    pub fn mkdir(name: &str) -> u32 {
        host::create_dir(path(name)).is_err() as u32
    }
    pub fn rename(old: &str, new: &str) -> u32 {
        assert!(!path(new).exists());
        if path("/interrupt").exists() && old == "/System/bin/asld" {
            return u32::MAX;
        }
        host::rename(path(old), path(new)).is_err() as u32
    }
    pub fn sync() {}
    pub fn remove_tree(name: &str) -> bool {
        !path("/busy").exists() && host::remove_dir_all(path(name)).is_ok()
    }
}

struct Fixture;
impl Fixture {
    fn new() -> Self {
        host::create_dir(path("/")).unwrap();
        host::create_dir(path("/System")).unwrap();
        Self
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        host::remove_dir_all(path("/")).unwrap()
    }
}
fn write(name: &str, data: &str) {
    let dst = path(name);
    host::create_dir_all(dst.parent().unwrap()).unwrap();
    host::write(dst, data).unwrap();
}
fn check(name: &str, expected: &str) {
    assert_eq!(host::read_to_string(path(name)).unwrap(), expected);
}
const SAVE: &str = "/System/.retired-asl-v1/save-0";
const DONE: &str = "/System/.retired-asl-v1/complete";
const DAEMON: &str = "\0asld: ready (pipe='\0";

#[test]
fn moves_only_known_components_and_keeps_guest_images() {
    let _fixture = Fixture::new();
    for app in ["Manager", "Console"] {
        let root = format!("/Applications/ASL {app}.app");
        write(
            &format!("{root}/Info.conf"),
            &format!(
                "id=com.anyos.asl{}\nexec=ASL {app}\n",
                app.to_ascii_lowercase()
            ),
        );
        write(&format!("{root}/ASL {app}"), "executable");
        write(&format!("{root}/Other"), "personal");
    }
    for name in ["asld", "aslconsoled", "aslfsd", "aslnetd", "aslobsd"] {
        write(
            &format!("/System/bin/{name}"),
            &format!("\0{name}: ready (pipe='\0"),
        );
    }
    write("/System/bin/aslctl", "aslctl - control ASL distros");
    write(
        "/System/etc/svc/asld",
        "exec=/System/bin/asld\nargs=\ndepends=confd\nstartup_timeout_ms=5000\n",
    );
    let keep = [
        "/System/var/asl/distros/d/images/overlay.img",
        "/System/etc/asl/config",
        "/System/bin/avm",
        "/System/firmware/avm/seabios.bin",
        "/System/bin/lxe",
        "/System/bin/wxe",
        "/System/bin/axe",
        "/Users/User/ASL Manager.app/Info.conf",
    ];
    for name in keep {
        write(name, "personal");
    }
    retire_asl::migrate(false);
    assert_eq!(host::read_dir(path(SAVE)).unwrap().count(), 9);
    assert!(path(DONE).is_dir());
    for name in keep {
        check(name, "personal");
    }
    check(&format!("{SAVE}/ASL Manager.app/Other"), "personal");
    assert!(!path("/Applications/ASL Manager.app").exists());
    assert!(!path("/System/etc/svc/asld").exists());
    write("/System/bin/asld", DAEMON);
    retire_asl::migrate(false);
    check("/System/bin/asld", DAEMON);
}

#[test]
fn skip_recovery_and_retry_partial_migration_without_overwrite() {
    let _fixture = Fixture::new();
    write("/System/bin/aslctl", "aslctl - control ASL distros");
    write("/System/bin/asld", DAEMON);
    retire_asl::migrate(true);
    assert!(!path(SAVE).exists());
    check("/System/bin/asld", DAEMON);
    write("/interrupt", "");
    retire_asl::migrate(false);
    check(&format!("{SAVE}/aslctl"), "aslctl - control ASL distros");
    assert!(!path(DONE).exists());
    host::remove_file(path("/interrupt")).unwrap();
    retire_asl::migrate(false);
    check("/System/.retired-asl-v1/save-1/asld", DAEMON);
    check(&format!("{SAVE}/aslctl"), "aslctl - control ASL distros");
    assert!(path(DONE).is_dir());
}

#[test]
fn leave_clean_images_local_replacements_and_links_alone() {
    let _fixture = Fixture::new();
    retire_asl::migrate(false);
    assert_eq!(host::read_dir(path("/System")).unwrap().count(), 0);
    write("/System/bin/aslctl", "custom tool");
    write("/System/etc/svc/asld", "exec=/custom");
    write(
        "/Applications/ASL Manager.app/Info.conf",
        "id=org.local.asl\nexec=ASL Manager",
    );
    write("/Applications/ASL Manager.app/ASL Manager", "custom");
    write("/Users/test", DAEMON);
    symlink(path("/Users/test"), path("/System/bin/asld")).unwrap();
    retire_asl::migrate(false);
    assert!(!path(SAVE).exists());
    assert!(path("/System/bin/asld").is_symlink());
    check("/System/bin/aslctl", "custom tool");
    check("/System/etc/svc/asld", "exec=/custom");
    check("/Applications/ASL Manager.app/ASL Manager", "custom");
}

#[test]
fn retry_metadata_and_rename_failures_without_exhausting_backups() {
    let _fixture = Fixture::new();
    write("/System/bin/asld", DAEMON);
    write("/System/bin/aslctl", "aslctl - control ASL distros");
    write("/ioerror", "");
    retire_asl::migrate(false);
    assert!(!path(DONE).exists());
    host::remove_file(path("/ioerror")).unwrap();
    write("/interrupt", "");
    for _ in 0..40 {
        retire_asl::migrate(false);
    }
    host::remove_file(path("/interrupt")).unwrap();
    retire_asl::migrate(false);
    assert!(path(DONE).exists());
    check("/System/.retired-asl-v1/save-1/asld", DAEMON);
}

fn bundle(name: &str, id: &str) {
    write(&format!("/Applications/{name}.app/Info.conf"), &format!("id={id}\nname={name}\nexec={name}\n"));
    write(&format!("/Applications/{name}.app/{name}"), "program");
}
const CODE: &str = "/Applications/anyOS Code.app";
const STUDIO: &str = "/Applications/anyOS Studio.app/anyOS Studio";

#[test]
fn the_former_studio_goes_only_when_the_new_one_is_complete() {
    let _fixture = Fixture::new();
    bundle("anyOS Code", "com.anyos.code");
    bundle("Notes", "com.anyos.notes");
    retire_code::migrate(false);
    assert!(path(CODE).exists());
    bundle("anyOS Studio", "com.anyos.code");
    write(STUDIO, "");
    retire_code::migrate(false);
    assert!(path(CODE).exists());
    write(STUDIO, "program");
    retire_code::migrate(true);
    assert!(path(CODE).exists());
    retire_code::migrate(false);
    assert!(!path(CODE).exists());
    check(STUDIO, "program");
    check("/Applications/Notes.app/Notes", "program");
    assert_eq!(host::read_dir(path("/System")).unwrap().count(), 0);
    retire_code::migrate(false);
    check(STUDIO, "program");
}

#[test]
fn the_former_studio_is_out_of_sight_until_it_can_be_deleted() {
    let _fixture = Fixture::new();
    bundle("anyOS Code", "com.anyos.code");
    bundle("anyOS Studio", "com.anyos.code");
    write("/busy", "");
    retire_code::migrate(false);
    assert!(!path(CODE).exists() && path("/System/.retired-code").exists());
    host::remove_file(path("/busy")).unwrap();
    retire_code::migrate(false);
    assert!(!path("/System/.retired-code").exists());
}

#[test]
fn other_programs_under_the_former_name_and_links_stay() {
    let _fixture = Fixture::new();
    bundle("anyOS Studio", "com.anyos.code");
    bundle("anyOS Code", "org.example.code");
    retire_code::migrate(false);
    check(&format!("{CODE}/anyOS Code"), "program");
    host::remove_dir_all(path(CODE)).unwrap();
    symlink(path("/Applications/anyOS Studio.app"), path(CODE)).unwrap();
    retire_code::migrate(false);
    assert!(path(CODE).is_symlink());
}

const STAGED: &str = "/System/Drivers/download/sub/driver.sys";

#[test]
fn abandoned_driver_download_goes_before_login_only() {
    let _fixture = Fixture::new();
    write(STAGED, "partial");
    let keep = [
        "/System/Drivers/download-old/package.cab",
        "/System/Drivers/nt/installed/driver.sys",
        "/Users/test/.cache/drivers/package.cab",
    ];
    for name in keep {
        write(name, "keep");
    }
    symlink(path("/System/Drivers/nt"), path("/System/Drivers/download/link")).unwrap();
    write("/System/live", "");
    driver_staging::clean(false);
    check(STAGED, "partial");
    host::remove_file(path("/System/live")).unwrap();
    driver_staging::clean(true);
    check(STAGED, "partial");
    write("/busy", "");
    driver_staging::clean(false);
    check(STAGED, "partial");
    host::remove_file(path("/busy")).unwrap();
    driver_staging::clean(false);
    assert!(!path("/System/Drivers/download").exists());
    driver_staging::clean(false);
    for name in keep {
        check(name, "keep");
    }
}

#[test]
fn driver_download_requires_real_directories() {
    let _fixture = Fixture::new();
    write("/other/download/sub/driver.sys", "keep");
    symlink(path("/other"), path("/System/Drivers")).unwrap();
    driver_staging::clean(false);
    check(STAGED, "keep");
    host::remove_file(path("/System/Drivers")).unwrap();
    host::create_dir(path("/System/Drivers")).unwrap();
    symlink(path("/other/download"), path("/System/Drivers/download")).unwrap();
    driver_staging::clean(false);
    check(STAGED, "keep");
    host::remove_file(path("/System/Drivers/download")).unwrap();
    write("/System/Drivers/download", "file");
    driver_staging::clean(false);
    check("/System/Drivers/download", "file");
}
