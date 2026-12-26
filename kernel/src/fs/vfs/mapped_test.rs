//! Files that nobody maps any more: how long their pages stay, and that they
//! never get in the way of somebody who changes or removes the file.
use super::extent_test::{on_test_volume, MOUNT};
use super::*;
use crate::kunit::TestContext;
use crate::memory::{physical, virtual_mem::file_cow, FRAME_SIZE};
use alloc::{format, vec};

const PAGES: usize = 200;

fn create(name: &str, value: u8) -> Result<String, FsError> {
    let path = format!("{MOUNT}/{name}");
    let fd = open(&path, FileFlags { read: true, write: true, create: true, truncate: true, ..FileFlags::READ_ONLY })?;
    for _ in 0..PAGES { write_back(fd, &vec![value; FRAME_SIZE])?; }
    close(fd)?;
    Ok(path)
}

fn open_files() -> usize {
    vfs_lock().as_ref().map_or(0, |state| state.open_files.iter().flatten().filter(|f| {
        f.path.starts_with(MOUNT) || f.name().starts_with(MOUNT)
    }).count())
}

/// Remove a file while the last program with it is just ending.
fn remove_in_use(large: bool) -> Result<usize, FsError> {
    let path = create("in-use", 6)?;
    run(&path)?;
    let fd = open(&path, FileFlags::READ_ONLY)?;
    let file = mapped::of(fd);
    close(fd)?;
    // This is what `unlink` does for files that are too large for a copy.
    if large { links::keep_open(&path)?; delete(&path)?; } else { shm::unlink(&path)?; }
    drop(file);
    mapped::age();
    Ok(open_files())
}

/// What a program does that maps the file, reads all of it and ends.
/// Returns the first byte and how many pages it did not have to load.
fn run(path: &str) -> Result<(u8, usize), FsError> {
    let fd = open(path, FileFlags::READ_ONLY)?;
    let file = mapped::of(fd);
    close(fd)?;
    let file = file.ok_or(FsError::NotSupported)?;
    let mut data = vec![0; PAGES * FRAME_SIZE];
    file.read(0, 0, &mut data).ok_or(FsError::IoError)?;
    let mut frames = physical::UserFrames::new(PAGES as u64);
    let mut kept = file.kept.lock();
    let kept = kept.as_mut().ok_or(FsError::NotFound)?;
    let known = kept.pages();
    for (i, page) in data.chunks_exact(FRAME_SIZE).enumerate() {
        kept.add(i as u64, PAGES as u64, 0x5a00_0000 + i as u32 + ((data[0] as u32) << 16), page, &mut frames);
    }
    Ok((data[0], known))
}

fn space() -> u64 {
    let vfs = vfs_lock();
    let state = vfs.as_ref();
    let driver = state.and_then(|s| s.mounted_exfat.iter().find(|(path, _)| path == MOUNT)).map(|(_, d)| d.clone());
    drop(vfs);
    driver.map_or(0, |driver| driver.lock_inner().fs_stats().1)
}

/// Two processes run the program at `path`, then somebody replaces it.
fn programs(path: &str) -> Result<(), String> {
    use crate::memory::{address::VirtAddr, virtual_mem};
    const START: u64 = 0x0800_0000;
    let fail = |e: FsError| format!("{e:?}");
    let expect = |ok: bool, what: &str| if ok { Ok(()) } else { Err(String::from(what)) };
    let fd = open(path, FileFlags::READ_ONLY).map_err(fail)?;
    let file = mapped::of(fd);
    close(fd).map_err(fail)?;
    let file = file.ok_or("the program can be kept")?;
    let start = || {
        let program = file_cow::Program::load(&file)?;
        let space = virtual_mem::create_user_page_directory_no_low_identity()?;
        let free = physical::free_frame_count();
        let mapped = program.map(space, START);
        Some((space, mapped, free - physical::free_frame_count()))
    };
    let (one, two) = (start().ok_or("the first process starts")?, start().ok_or("the second process starts")?);
    let last = VirtAddr::new(START + ((PAGES - 1) * FRAME_SIZE) as u64);
    for (space, mapped, tables) in [one, two] {
        expect(mapped == Ok(PAGES as u32) && virtual_mem::is_mapped_in_pd(space, last), "all pages are mapped")?;
        expect(tables < 8, "a process takes only page tables of its own")?;
    }
    expect(file_cow::Program::load(&file).is_some_and(|p| p.map(one.0, START).is_err()), "nothing is mapped twice")?;
    virtual_mem::destroy_user_page_directory(one.0);
    virtual_mem::destroy_user_page_directory(two.0);
    create("library", 7).map_err(fail)?;
    expect(file_cow::Program::load(&file).is_none(), "a changed program is not started from old pages")?;
    drop(file);
    expect(run(path).map_err(fail)?.0 == 7, "its next start has the new content")
}

fn all() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let expect = |ok: bool, what: &str| if ok { Ok(()) } else { Err(String::from(what)) };
    mapped::sweep();
    let before = physical::free_frame_count();
    let empty = space();
    let path = create("library", 1).map_err(fail)?;
    expect(run(&path).map_err(fail)? == (1, 0), "a new file has no pages yet")?;
    mapped::age();
    expect(run(&path).map_err(fail)? == (1, PAGES), "the second program finds all pages")?;

    let free = physical::free_frame_count();
    let mut rounds = 0;
    while mapped::reclaim() { rounds += 1; }
    expect(rounds > 1 && physical::free_frame_count() >= free + PAGES, "all pages go back when memory is short")?;
    expect(run(&path).map_err(fail)? == (1, 0), "they are loaded again")?;

    create("library", 2).map_err(fail)?;
    expect(run(&path).map_err(fail)? == (2, 0), "an overwritten file has its new content")?;
    let other = create("new", 3).map_err(fail)?;
    run(&other).map_err(fail)?;
    shm::rename(&other, &path).map_err(fail)?;
    expect(run(&path).map_err(fail)?.0 == 3, "a replaced file has its new content")?;
    truncate(&path).map_err(fail)?;
    expect(run(&path).is_err(), "a file that was cut off has no old pages")?;
    create("library", 4).map_err(fail)?;
    expect(run(&path).map_err(fail)? == (4, 0), "a file that was written again has its new content")?;

    programs(&path)?;

    shm::unlink(&path).map_err(fail)?;
    expect(open(&path, FileFlags::READ_ONLY).is_err(), "the file is gone")?;
    expect(space() == empty, "its space on the disk is free at once")?;

    for large in [false, true] {
        expect(remove_in_use(large).map_err(fail)? == 0, "a removed file is closed after its last program")?;
    }

    let path = create("last", 5).map_err(fail)?;
    run(&path).map_err(fail)?;
    for _ in 0..400 { mapped::age(); }
    expect(run(&path).map_err(fail)? == (5, 0), "nothing stays for ever")?;
    mapped::forget_volume("/Volumes/other");
    expect(run(&path).map_err(fail)? == (5, PAGES), "the end of another volume does not matter")?;
    mapped::forget_volume(MOUNT);
    expect(open_files() == 0, "nothing on the volume is open, so that it can be removed")?;
    expect(physical::free_frame_count() + 64 >= before, "no memory is lost")
}

pub(crate) fn test(ctx: &mut TestContext) {
    ctx.expect_true(file_cow::prepare(), "file index allocated");
    let result = on_test_volume(all);
    if let Some(Err(e)) = &result { crate::serial_println!("    kept files: {}", e); }
    ctx.expect_true(matches!(result, Some(Ok(()))), "files that nobody maps are kept and given up as they should");
}
