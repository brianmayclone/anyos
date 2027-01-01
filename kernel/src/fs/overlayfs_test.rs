//! The overlay on a small read-only layer that lives in the test
use super::*;
use crate::kunit::{TestCase, TestContext, TestSuite};

pub static SUITE: TestSuite = TestSuite {
    name: "overlay",
    cases: &[
        TestCase { name: "handles_share_one_copy", run: handles },
        TestCase { name: "deleted_files_stay_deleted", run: deleted },
        TestCase { name: "directories_move_with_content", run: directories },
        TestCase { name: "full_layer_keeps_files", run: full },
    ],
};

/// (path, content), a directory has none. The inode is the position.
const FILES: &[(&str, Option<&[u8]>)] = &[
    ("/", None),
    ("/System", None),
    ("/System/a.conf", Some(b"alpha")),
    ("/System/sub", None),
    ("/System/sub/b.conf", Some(b"beta")),
];

struct Medium;

impl Lower for Medium {
    fn lookup(&self, path: &str) -> Result<(u32, FileType, u32), FsError> {
        let i = FILES.iter().position(|f| f.0.eq_ignore_ascii_case(path)).ok_or(FsError::NotFound)?;
        Ok(match FILES[i].1 {
            Some(data) => (i as u32, FileType::Regular, data.len() as u32),
            None => (i as u32, FileType::Directory, 0),
        })
    }
    fn read_file(&self, inode: u32, offset: u32, buf: &mut [u8], _: u32) -> Result<usize, FsError> {
        let data = FILES[inode as usize].1.ok_or(FsError::IsADirectory)?;
        let data = data.get(offset as usize..).unwrap_or(&[]);
        let count = data.len().min(buf.len());
        buf[..count].copy_from_slice(&data[..count]);
        Ok(count)
    }
    fn read_dir(&self, inode: u32, _: u32) -> Result<Vec<DirEntry>, FsError> {
        let dir = FILES[inode as usize].0.trim_end_matches('/');
        Ok(FILES
            .iter()
            .filter_map(|(path, data)| {
                let name = path.strip_prefix(dir)?.strip_prefix('/')?;
                (!name.is_empty() && !name.contains('/')).then(|| DirEntry {
                    atime: 0,
                    mtime_nsec: 0,
                    mtime: 0,
                    dos_attrs: 0,
                    name: String::from(name),
                    file_type: if data.is_some() { FileType::Regular } else { FileType::Directory },
                    size: 0,
                    is_symlink: false,
                    uid: 0,
                    gid: 0,
                    mode: 0xFFF,
                })
            })
            .collect())
    }
}

fn read(fs: &OverlayFs, (inode, size): (u32, u64), path: &str) -> Vec<u8> {
    let (inode, size) = fs.current(inode, path, size);
    let mut data = alloc::vec![0; size as usize];
    let count = fs.read_file(&Medium, inode, 0, &mut data, size).unwrap_or(0);
    data.truncate(count);
    data
}

fn open(fs: &OverlayFs, path: &str) -> Option<(u32, u64)> {
    fs.lookup(&Medium, path).ok().map(|(inode, _, size)| (inode, size))
}

fn content(fs: &OverlayFs, path: &str) -> Option<Vec<u8>> {
    open(fs, path).map(|handle| read(fs, handle, path))
}

fn write(fs: &mut OverlayFs, (inode, size): (u32, u64), at: u64, data: &[u8], path: &str) -> Result<(u32, u64), FsError> {
    fs.write_file(&Medium, inode, at, data, size, path)
}

fn handles(ctx: &mut TestContext) {
    const PATH: &str = "/System/a.conf";
    let mut fs = OverlayFs::new(1 << 20);
    let first = open(&fs, PATH).unwrap();
    let second = open(&fs, "/system/A.CONF").unwrap();
    // Writers switch to the RAM inode. Keep other handles on the ISO.
    let reader = open(&fs, PATH).unwrap();
    let late = open(&fs, PATH).unwrap();
    let writer = open(&fs, "/system/A.CONF").unwrap();
    ctx.expect_true(write(&mut fs, first, 0, b"X", PATH).is_ok(), "first handle writes");
    ctx.expect_true(write(&mut fs, second, 4, b"Y!", "/system/A.CONF").is_ok(), "second handle writes");
    ctx.expect_eq(content(&fs, PATH), Some(b"XlphY!".to_vec()), "both changes are there");
    ctx.expect_eq(read(&fs, reader, PATH), b"XlphY!".to_vec(), "an old handle reads the copy");
    ctx.expect_true(fs.rename(&Medium, PATH, "/c.conf").is_ok(), "rename");
    // VFS keeps the original inode and path on handles opened on the ISO.
    ctx.expect_eq(read(&fs, reader, PATH), b"XlphY!".to_vec(), "a moved copy keeps both writes");
    ctx.expect_true(write(&mut fs, writer, 0, b"Z", "/system/A.CONF").is_ok(), "write after the rename");
    ctx.expect_eq(content(&fs, "/c.conf"), Some(b"ZlphY!".to_vec()), "old handle follows the name");
    ctx.expect_eq(content(&fs, PATH), None, "old name is gone");
    let new = fs.create_file(PATH).unwrap();
    ctx.expect_true(write(&mut fs, (new, 0), 0, b"new", PATH).is_ok(), "reuse old name");
    ctx.expect_true(write(&mut fs, late, 1, b"L", PATH).is_ok(), "write through second handle");
    ctx.expect_eq(content(&fs, "/c.conf"), Some(b"ZLphY!".to_vec()), "write reaches the moved copy");
    ctx.expect_eq(content(&fs, PATH), Some(b"new".to_vec()), "reused name stays separate");
    ctx.expect_true(fs.delete(&Medium, "/c.conf").is_ok(), "unlink the moved copy");
    fs.reclaim([(reader.0, PATH)].into_iter());
    ctx.expect_eq(read(&fs, reader, PATH), b"ZLphY!".to_vec(), "old handle keeps the unlinked copy alive");
}

fn deleted(ctx: &mut TestContext) {
    const PATH: &str = "/System/sub/b.conf";
    let mut fs = OverlayFs::new(1 << 20);
    let old = open(&fs, PATH).unwrap();
    ctx.expect_true(matches!(fs.delete(&Medium, "/System/sub"), Err(FsError::DirectoryNotEmpty)), "directory with a file");
    ctx.expect_true(fs.delete(&Medium, "/SYSTEM/sub/B.conf").is_ok(), "delete in another case");
    ctx.expect_eq(content(&fs, PATH), None, "deleted");
    ctx.expect_true(matches!(fs.delete(&Medium, PATH), Err(FsError::NotFound)), "delete twice");
    let new = fs.create_file(PATH).unwrap();
    ctx.expect_true(write(&mut fs, (new, 0), 0, b"new", PATH).is_ok(), "write the new file");
    ctx.expect_true(write(&mut fs, old, 0, b"B", PATH).is_ok(), "write the deleted file");
    ctx.expect_eq(content(&fs, PATH), Some(b"new".to_vec()), "the new file is untouched");
    ctx.expect_eq(read(&fs, old, PATH), b"Beta".to_vec(), "the deleted one is usable");
    let used = fs.used();
    fs.reclaim([(old.0, PATH)].into_iter());
    ctx.expect_eq(read(&fs, old, PATH), b"Beta".to_vec(), "an open file is kept");
    fs.reclaim(core::iter::empty());
    ctx.expect_true(fs.used() < used, "a closed one is freed");
    ctx.expect_eq(content(&fs, PATH), Some(b"new".to_vec()), "a file with a name is kept");

    ctx.expect_true(fs.delete(&Medium, PATH).is_ok(), "delete the new file");
    ctx.expect_true(fs.delete(&Medium, "/System/sub").is_ok(), "delete the empty directory");
    ctx.expect_true(fs.mkdir(&Medium, "/System/sub").is_ok(), "create it again");
    ctx.expect_true(matches!(fs.read_dir(&Medium, "/System/sub").map(|e| e.len()), Ok(0)), "it is empty");
    ctx.expect_eq(content(&fs, PATH), None, "nothing of the medium comes back");
    ctx.expect_true(matches!(fs.mkdir(&Medium, "/System"), Err(FsError::AlreadyExists)), "directory of the medium");
}

fn directories(ctx: &mut TestContext) {
    let mut fs = OverlayFs::new(1 << 20);
    let handle = open(&fs, "/System/a.conf").unwrap();
    let own = fs.create_file("/System/sub/own").unwrap();
    ctx.expect_true(write(&mut fs, (own, 0), 0, b"own", "/System/sub/own").is_ok(), "write");
    ctx.expect_true(matches!(fs.rename(&Medium, "/System", "/System/sub/x"), Err(FsError::InvalidPath)), "into itself");
    ctx.expect_true(matches!(fs.rename(&Medium, "/System", "/New"), Ok(())), "rename");
    ctx.expect_eq(content(&fs, "/New/a.conf"), Some(b"alpha".to_vec()), "file of the medium");
    ctx.expect_eq(content(&fs, "/New/sub/b.conf"), Some(b"beta".to_vec()), "file further below");
    ctx.expect_eq(content(&fs, "/New/sub/own"), Some(b"own".to_vec()), "own file");
    ctx.expect_true(open(&fs, "/System").is_none() && open(&fs, "/System/sub/b.conf").is_none(), "old names");
    ctx.expect_true(write(&mut fs, handle, 0, b"A", "/System/a.conf").is_ok(), "write by an old handle");
    ctx.expect_eq(content(&fs, "/New/a.conf"), Some(b"Alpha".to_vec()), "reaches the moved file");
    ctx.expect_true(matches!(fs.mkdir(&Medium, "/empty"), Ok(())), "mkdir");
    ctx.expect_true(matches!(fs.rename(&Medium, "/empty", "/New"), Err(FsError::DirectoryNotEmpty)), "over a full one");
    ctx.expect_true(matches!(fs.rename(&Medium, "/New/a.conf", "/empty"), Err(FsError::IsADirectory)), "file over directory");
}

fn full(ctx: &mut TestContext) {
    let mut fs = OverlayFs::new(4096);
    let inode = fs.create_file("/big").unwrap();
    let handle = write(&mut fs, (inode, 0), 0, &[7; 1000], "/big").unwrap();
    ctx.expect_true(matches!(write(&mut fs, handle, 1000, &[7; 8000], "/big"), Err(FsError::NoSpace)), "too much");
    ctx.expect_true(matches!(write(&mut fs, handle, u64::MAX, &[7], "/big"), Err(FsError::NoSpace)), "end beyond all numbers");
    ctx.expect_eq(content(&fs, "/big"), Some(alloc::vec![7; 1000]), "the content before is whole");
    let before = fs.used();
    for _ in 0..10 {
        ctx.expect_true(fs.create_file("/t").is_ok() && fs.delete(&Medium, "/t").is_ok(), "create and delete");
        fs.reclaim(core::iter::empty());
    }
    ctx.expect_true(fs.used() < before + 1000, "deleted files give their memory back");
    ctx.expect_true(fs.used() <= 4096, "limit");
}
