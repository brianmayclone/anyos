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

/// A view of a Windows section in a process that is not running: read by
/// others, renewed after a change, given up half loaded.
fn views(path: &str) -> Result<(), String> {
    use crate::memory::{address::VirtAddr, virtual_mem, vma, vma::lazy_files};
    let fail = |e: FsError| format!("{e:?}");
    let expect = |ok: bool, what: &str| if ok { Ok(()) } else { Err(String::from(what)) };
    let page = FRAME_SIZE as u64;
    let size = PAGES as u64 * page;
    let fd = open(path, FileFlags::READ_ONLY).map_err(fail)?;
    let short = mapped::Viewed::new(fd, size - 1, None).is_none();
    let view = mapped::Viewed::new(fd, size, None);
    // The same file as an image: a head, a gap, and a part from the middle of a page.
    let parts = vec![(0, 0, 100), (page, 512, 2 * page - 7)];
    let bad = mapped::Layout::new(vec![(0, size - 5, 6)], page, size).is_none()
        && mapped::Layout::new(vec![(0, 0, 9), (8, 0, 9)], page, size).is_none();
    let image = mapped::Layout::new(parts, 4 * page, size).and_then(|layout| mapped::Viewed::new(fd, size, Some(layout)));
    close(fd).map_err(fail)?;
    expect(bad, "parts outside the file or on top of each other are refused")?;
    let image = image.ok_or("the file can be an image")?;
    let mut data = vec![1u8; 4 * FRAME_SIZE];
    expect(image.file().size() == 4 * page && image.file().read(0, 0, &mut data) == Some(data.len()), "the image is read")?;
    let filled = |at: usize| at < 100 || (FRAME_SIZE..3 * FRAME_SIZE - 7).contains(&at);
    expect(data.iter().enumerate().all(|(at, &b)| b == if filled(at) { 4 } else { 0 }), "each part is at its place")?;
    expect(image.file().read(4 * page, 4 * page, &mut data).is_none(), "nothing follows the image")?;
    drop(image);
    let view = view.ok_or("the file can be viewed")?;
    expect(short, "the size has to match")?;
    expect(mapped::viewed(path), "the file is known as viewed")?;
    let pd = virtual_mem::create_user_page_directory_no_low_identity().ok_or("an address space")?;
    vma::init_process(pd, 0x7000_0000);
    let start = vma::alloc_region64(pd, size).ok_or("room for the view")?;
    expect(lazy_files::insert(pd, start, start + size, 0, 1, true, view.file().clone()), "the view is known")?;
    let mut word = [0u8; 8];
    expect(lazy_files::peek(pd, start + 5 * page + 8, &mut word) == Some(true) && word == [4; 8], "others read pages that are not loaded")?;
    expect(lazy_files::peek(pd, start - page, &mut word).is_none(), "and nothing beside the view")?;
    let program = file_cow::Program::load(view.file()).ok_or("the pages are kept")?;
    expect(program.map(pd, start) == Ok(PAGES as u32), "all pages are mapped")?;
    // The end of page 6 and the start of page 7.
    let flags = FileFlags { write: true, ..FileFlags::READ_ONLY };
    let fd = open(path, flags).map_err(fail)?;
    let written = write_at(fd, 7 * page - 4, &[9; 8]);
    close(fd).map_err(fail)?;
    expect(matches!(written, Ok(8)), "a part of the file is written")?;
    let there = |n: u64| virtual_mem::is_mapped_in_pd(pd, VirtAddr::new(start + n * page));
    expect(!there(6) && !there(7), "the written pages are taken away")?;
    expect(there(5) && there(8), "their neighbours stay")?;
    expect(view.file().kept.lock().as_ref().map(file_cow::Kept::pages) == Some(PAGES - 2), "the others are still kept")?;
    expect(lazy_files::peek(pd, start + 7 * page - 8, &mut word) == Some(true) && word == [4, 4, 4, 4, 9, 9, 9, 9], "both contents are seen")?;
    create("library", 8).map_err(fail)?;
    expect(!virtual_mem::is_mapped_in_pd(pd, VirtAddr::new(start + page)), "a change takes old pages away")?;
    expect(lazy_files::peek(pd, start + page, &mut word) == Some(true) && word == [8; 8], "the view has the new content")?;
    // The mapping goes on without the section, as those of Linux programs do.
    drop(view);
    expect(!mapped::viewed(path), "without a section the file can be cut off")?;
    expect(lazy_files::bring(pd, start + page) == Some(true) && virtual_mem::is_mapped_in_pd(pd, VirtAddr::new(start + page)), "a page is loaded")?;
    vma::free_region64(pd, start + 3 * page, page);
    create("library", 3).map_err(fail)?;
    expect(!virtual_mem::is_mapped_in_pd(pd, VirtAddr::new(start + page)), "the rest of a mapping is renewed as well")?;
    expect(lazy_files::peek(pd, start + page, &mut word) == Some(true) && word == [3; 8], "and has the new content")?;
    vma::free_region64(pd, start, size);
    expect(lazy_files::peek(pd, start, &mut word).is_none(), "the view has ended")?;
    vma::destroy_process(pd);
    virtual_mem::destroy_user_page_directory(pd);
    Ok(())
}

/// A library that was moved: its addresses, also one across two pages, and what
/// a program sees when somebody overwrites the file.
fn libraries(path: &str) -> Result<(), String> {
    use crate::memory::{address::VirtAddr, virtual_mem, vma, vma::lazy_files};
    let fail = |e: FsError| format!("{e:?}");
    let expect = |ok: bool, what: &str| if ok { Ok(()) } else { Err(String::from(what)) };
    let page = FRAME_SIZE as u64;
    let size = PAGES as u64 * page;
    let layout = |places| mapped::Layout::new(vec![(0, 0, size)], size, size).and_then(|l| l.library(1 << 8, places));
    expect(layout(vec![16, 20]).is_none() && layout(vec![size as u32 - 4]).is_none(), "wrong addresses are refused")?;
    let places = layout(vec![16, page as u32 - 3, 3 * page as u32]).ok_or("a layout")?;
    let open_library = || {
        let fd = open(path, FileFlags::READ_ONLY)?;
        let file = mapped::library(fd, size, places.clone());
        close(fd)?;
        Ok(file)
    };
    let file = open_library().map_err(fail)?.ok_or("the library can be read later")?;
    let word = u64::from_le_bytes([4; 8]);
    let moved = (word + (1 << 8)).to_le_bytes();
    let mut data = vec![0u8; 2 * FRAME_SIZE];
    expect(file.read(0, 0, &mut data).is_some() && data[16..24] == moved && data[24] == 4, "an address moves")?;
    let across = FRAME_SIZE - 3;
    expect(data[across..across + 8] == moved, "one across two pages as well")?;
    let mut single = vec![0u8; FRAME_SIZE];
    expect(file.read(0, 0, &mut single).is_some() && single[across..] == moved[..3], "its first part alone")?;
    expect(file.read(page, page, &mut single).is_some() && single[..5] == moved[3..], "its second part alone")?;

    let pd = virtual_mem::create_user_page_directory_no_low_identity().ok_or("an address space")?;
    vma::init_process(pd, 0x7000_0000);
    let start = vma::alloc_region64(pd, size).ok_or("room for the library")?;
    expect(lazy_files::insert(pd, start, start + size, 0, 5, false, file.clone()), "the library is mapped")?;
    expect(lazy_files::next(pd, start + page) == Some((start, start + size, 5)), "its protection is known before its pages")?;
    let there = |n: u64| virtual_mem::is_mapped_in_pd(pd, VirtAddr::new(start + n * page));
    expect(lazy_files::settle_other(pd, start + 8 * page, start + 10 * page), "two pages become ordinary ones")?;
    expect(there(8) && there(9) && !there(7) && !there(10), "only these are loaded")?;
    expect(lazy_files::next(pd, start + 8 * page).is_some_and(|next| next.0 == start + 10 * page), "their protection can change")?;
    expect(lazy_files::next(pd, start) == Some((start, start + 8 * page, 5)), "the part in front stays")?;
    expect(lazy_files::next(pd, start + 10 * page) == Some((start + 10 * page, start + size, 5)), "the part behind stays")?;

    create("library", 9).map_err(fail)?;
    expect(file.kept.lock().as_ref().map(file_cow::Kept::pages) == Some(PAGES), "the old content was loaded first")?;
    expect(file.read(0, 0, &mut single).is_none(), "nothing new is mixed with it")?;
    mapped::age();
    while mapped::reclaim() {}
    expect(file.kept.lock().as_ref().map(file_cow::Kept::pages) == Some(PAGES), "and stays while a program needs it")?;
    vma::free_region64(pd, start, size);
    vma::destroy_process(pd);
    virtual_mem::destroy_user_page_directory(pd);
    drop(file);
    mapped::sweep();
    let file = open_library().map_err(fail)?.ok_or("the new library can be read")?;
    expect(file.read(0, 0, &mut single).is_some() && single[0] == 9, "a new program sees the new content")
}

fn all() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let expect = |ok: bool, what: &str| if ok { Ok(()) } else { Err(String::from(what)) };
    mapped::sweep();
    let (before, heap) = (physical::free_frame_count(), crate::memory::heap::heap_stats().1);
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

    views(&path)?;
    create("library", 4).map_err(fail)?;
    programs(&path)?;
    create("library", 4).map_err(fail)?;
    libraries(&path)?;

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
    // The kernel heap grows in large parts and keeps them. That can happen at
    // any time and is no page of a file.
    let grown = crate::memory::heap::heap_stats().1.saturating_sub(heap) / FRAME_SIZE;
    let now = physical::free_frame_count() + grown;
    expect(now + 64 >= before, "no memory is lost")
}

pub(crate) fn test(ctx: &mut TestContext) {
    ctx.expect_true(file_cow::prepare(), "file index allocated");
    let result = on_test_volume(all);
    if let Some(Err(e)) = &result { crate::serial_println!("    kept files: {}", e); }
    ctx.expect_true(matches!(result, Some(Ok(()))), "files that nobody maps are kept and given up as they should");
}
