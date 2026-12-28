//! Builds a driver from its sources. The compiler runs without a network and
//! sees nothing but itself and these sources, because a source can name any
//! file (#include, .incbin) and print it in an error.
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use crate::rules::Wanted;

const HEADER: &str = "drivers/module/include/anyos_module.h";
const FLAGS: &str = "--target=x86_64-unknown-none -std=gnu11 -O2 -ffreestanding -fno-pic -mno-red-zone -mgeneral-regs-only \
                     -mcmodel=kernel -fno-stack-protector -fno-ident -Wall -Wextra -Werror";
/// Longest text of the compiler
const NOTES: usize = 20_000;

pub struct Builder {
    project: PathBuf,
    work: PathBuf,
}
pub struct Built {
    pub file: Vec<u8>,
    pub sum: [u8; 32],
    pub notes: String,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn folder(path: &Path) -> std::io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
}
fn shortened(out: &Output) -> String {
    let text = [&out.stdout[..], &out.stderr].concat();
    String::from_utf8_lossy(&text[..text.len().min(NOTES)]).into_owned()
}

impl Builder {
    pub fn new(project: PathBuf, work: PathBuf) -> Result<Self, String> {
        folder(&work.join("signed")).map_err(|e| format!("{}: {e}", work.display()))?;
        Ok(Self { project, work })
    }

    /// The header of the version that the tester runs.
    fn header(&self, kernel: &str) -> Result<Vec<u8>, String> {
        let commit = kernel.split('+').next().unwrap_or("");
        let out = Command::new("git").arg("-C").arg(&self.project).args(["show", &format!("{commit}:{HEADER}")]).output();
        let out = out.map_err(|e| format!("git: {e}"))?;
        if out.status.success() { Ok(out.stdout) } else { Err("The sources of the tester's version are not here".into()) }
    }

    pub fn build(&self, wanted: &Wanted) -> Result<Built, String> {
        let error = |e: std::io::Error| format!("The driver cannot be built: {e}");
        let place = self.work.join("build");
        let _ = fs::remove_dir_all(&place);
        let (input, output) = (place.join("in"), place.join("out"));
        folder(&input).and_then(|()| folder(&output)).map_err(error)?;
        fs::write(input.join("anyos_module.h"), self.header(&wanted.kernel)?).map_err(error)?;
        for (name, text) in &wanted.sources {
            fs::write(input.join(name), text).map_err(error)?;
        }
        // Names of files were checked, they need no quotes.
        let mut script = String::from("set -e\n");
        let mut objects = String::new();
        for (name, _) in wanted.sources.iter().filter(|s| s.0.ends_with(".c")) {
            script += &format!("clang {FLAGS} -I. '-DANYOS_MODULE=\"{}\"' '-DANYOS_KERNEL=\"{}\"' -c {name} -o /out/{name}.o\n", wanted.name, wanted.kernel);
            objects += &format!(" /out/{name}.o");
        }
        script += &format!("ld -r -d{objects} -o /out/driver.mod\n");
        let mut run = Command::new("bwrap");
        run.args(["--unshare-all", "--die-with-parent", "--new-session", "--clearenv", "--setenv", "PATH", "/usr/bin", "--setenv", "LC_ALL", "C"])
            .args(["--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64"])
            .args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"])
            .arg("--ro-bind").arg(&input).arg("/in").arg("--bind").arg(&output).arg("/out").args(["--chdir", "/in"])
            .args(["timeout", "60", "prlimit", "--as=4294967296", "--fsize=67108864", "--nproc=4096", "sh", "-c", &script]);
        let out = run.output().map_err(|e| format!("bwrap: {e}"))?;
        let notes = shortened(&out);
        if !out.status.success() {
            return Err(format!("It does not build:\n{notes}"));
        }
        let made = output.join("driver.mod");
        // Whatever ran in there could have left something else.
        if !fs::symlink_metadata(&made).map_err(error)?.is_file() {
            return Err("The linker made no file".into());
        }
        let file = fs::read(&made).map_err(error)?;
        let sum = self.sum(&made)?;
        if file.len() > 8 << 20 {
            return Err("The driver is too large".into());
        }
        Ok(Built { file, sum, notes })
    }

    fn sum(&self, path: &Path) -> Result<[u8; 32], String> {
        let out = Command::new("sha256sum").arg("--").arg(path).output().map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let bytes: Vec<u8> = (0..32).filter_map(|i| u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()).collect();
        bytes.try_into().map_err(|_| "There is no checksum".into())
    }

    /// Whether this permission was signed for the visit.
    pub fn signed(&self, visit: &str, permit: &str) -> bool {
        let folders = fs::read_dir(self.work.join("signed").join(visit)).into_iter().flatten().flatten();
        folders.into_iter().any(|f| fs::read(f.path().join("permit")).is_ok_and(|text| text == permit.as_bytes()))
    }

    pub fn keep(&self, visit: &str, number: u32, wanted: &Wanted, permit: &str) -> std::io::Result<()> {
        let place = self.work.join("signed").join(visit).join(format!("{number:03}-{}", wanted.name));
        folder(&place)?;
        fs::write(place.join("permit"), permit)?;
        wanted.sources.iter().try_for_each(|(name, text)| fs::write(place.join(name), text))
    }
}
