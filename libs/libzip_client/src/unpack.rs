//! Unpacks entries below one folder. An archive can come from anywhere, so
//! neither the names in it nor the links it brings may lead out of the folder.
//!
//! Used by everything that writes entries under the names of the archive.
//! The caller reports a refused entry and goes on with the others.
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;

pub type Result<T> = core::result::Result<T, &'static str>;

const OUTSIDE: &str = "the name leads out of the folder";
const THROUGH_LINK: &str = "a link is in the way";
const WRITE: &str = "cannot write";

/// The name of an entry as a relative path without `.` and empty parts. The
/// root is cut off, like `tar` on other systems does it. Empty: the folder itself.
pub fn inside(name: &str) -> Result<String> {
    if name.contains('\0') {
        return Err("the name is not valid");
    }
    let mut path = String::new();
    for part in name.split(['/', '\\']).filter(|part| !matches!(*part, "" | ".")) {
        // Also `C:` and `C:file`
        if part == ".." || (path.is_empty() && matches!(part.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])) {
            return Err(OUTSIDE);
        }
        if !path.is_empty() {
            path.push('/');
        }
        path.push_str(part);
    }
    Ok(path)
}

/// Whether a symbolic link at `path` (from `inside`) stays in the folder. After
/// the first name, `..` could follow another link and end somewhere else.
fn link_stays(path: &str, target: &str) -> bool {
    if target.is_empty() || target.starts_with(['/', '\\']) || target.contains(['\0', '\\']) {
        return false;
    }
    let parts = || target.split('/').filter(|part| !matches!(*part, "" | "."));
    let up = parts().take_while(|part| *part == "..").count();
    up <= path.matches('/').count()
        && parts().skip(up).all(|part| part != "..")
        && (up > 0 || inside(target).is_ok())
}

pub struct Unpacker<'a> {
    folder: &'a str,
}

impl<'a> Unpacker<'a> {
    /// `folder` exists or can be made. It may be a link itself.
    pub fn new(folder: &'a str) -> Self {
        fs::mkdir(folder);
        Self { folder }
    }

    fn path(&self, inside: &str) -> String {
        match self.folder {
            "" | "." => String::from(inside),
            folder => format!("{}/{}", folder.trim_end_matches('/'), inside),
        }
    }

    /// The system cuts off longer paths, that would be another file.
    fn fits(&self, inside: &str) -> Result<()> {
        if self.path(inside).len() > 255 { Err("the name is too long") } else { Ok(()) }
    }

    /// Makes the folders of `path`. None of them may be a link.
    fn folders(&self, path: &str) -> Result<()> {
        self.fits(path)?;
        let ends: Vec<usize> = path.match_indices('/').map(|(at, _)| at).chain([path.len()]).collect();
        for end in ends.into_iter().filter(|end| *end > 0) {
            let folder = self.path(&path[..end]);
            match kind(&folder) {
                Some(Kind::Folder) => {}
                Some(Kind::Link) => return Err(THROUGH_LINK),
                Some(Kind::Other) => return Err("a file is in the way"),
                None if fs::mkdir(&folder) == 0 => {}
                None => return Err(WRITE),
            }
        }
        Ok(())
    }

    pub fn folder(&self, name: &str) -> Result<()> {
        self.folders(&inside(name)?)
    }

    /// `write` gets the path of the new file.
    pub fn file(&self, name: &str, write: impl FnOnce(&str) -> bool) -> Result<()> {
        let path = self.place(&inside(name)?)?;
        if write(&path) { Ok(()) } else { Err(WRITE) }
    }

    pub fn symbolic_link(&self, name: &str, target: &str) -> Result<()> {
        let name = inside(name)?;
        if !link_stays(&name, target) {
            return Err("the link leads out of the folder");
        }
        let path = self.place(&name)?;
        if fs::symlink(target, &path) == 0 { Ok(()) } else { Err(WRITE) }
    }

    /// Another name for a file that was unpacked before. It gets a copy.
    pub fn hard_link(&self, name: &str, target: &str) -> Result<()> {
        let (name, target) = (inside(name)?, inside(target)?);
        if name == target {
            return Ok(());
        }
        for end in target.match_indices('/').map(|(at, _)| at).chain([target.len()]) {
            if matches!(kind(&self.path(&target[..end])), Some(Kind::Link)) {
                return Err(THROUGH_LINK);
            }
        }
        // An Option on the host, a Result on anyOS
        let data = fs::read_to_vec(&self.path(&target)).into_iter().next().ok_or("the file it refers to is missing")?;
        let path = self.place(&name)?;
        fs::write_bytes(&path, &data).map_err(|_| WRITE)
    }

    /// The path for a new file or link. A link that is there is replaced, so
    /// that nothing is written to where it leads.
    fn place(&self, inside: &str) -> Result<String> {
        let Some(last) = inside.rsplit('/').next().filter(|last| !last.is_empty()) else {
            return Err("the name is not valid");
        };
        self.fits(inside)?;
        if let Some(parent) = inside[..inside.len() - last.len()].strip_suffix('/') {
            self.folders(parent)?;
        }
        let path = self.path(inside);
        if matches!(kind(&path), Some(Kind::Link)) && fs::unlink(&path) != 0 {
            return Err(THROUGH_LINK);
        }
        Ok(path)
    }
}

enum Kind {
    Folder,
    Link,
    Other,
}

fn kind(path: &str) -> Option<Kind> {
    let mut stat = [0; 7];
    if fs::lstat(path, &mut stat) != 0 {
        return None;
    }
    Some(match stat {
        [_, _, flags, ..] if flags & 1 != 0 => Kind::Link,
        [1, ..] => Kind::Folder,
        _ => Kind::Other,
    })
}
