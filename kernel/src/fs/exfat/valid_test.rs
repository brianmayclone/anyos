//! Files whose end was reserved but not written, compared with a model. Free
//! clusters contain garbage, so that a missing zero is noticed.
use super::links_test::{format, read, store, write, Disk, Random, DISK, MEDIUM};
use super::*;
use crate::kunit::TestContext;
use alloc::format;

const NAMES: [&str; 2] = ["a", "b"];
const LIMIT: usize = 900 * 1024;

struct File {
    name: &'static str,
    inode: u32,
    data: Vec<u8>,
}

fn dirty_disk() {
    format();
    let mut disk = MEDIUM.lock();
    // Behind the bitmap and the root directory.
    for byte in disk.stored[(super::links_test::HEAP as usize + 16) * 512..].iter_mut() { *byte = 0xa5; }
}

fn compare(fs: &ExFatFs, file: &File, random: &mut Random) -> Result<(), String> {
    let len = file.data.len();
    if len == 0 { return Ok(()); }
    let offset = random.below(len);
    let n = 1 + random.below((len - offset).min(70_000));
    let mut buf = vec![0x5a; n];
    let got = fs.read_file(file.inode, offset as u64, &mut buf).map_err(|e| format!("read {e:?}"))?;
    if got != n || buf != file.data[offset..offset + n] { return Err(format!("read_file {offset}+{n} of {len}")); }
    let plan = fs.get_file_read_plan_range(file.inode, len as u64, offset as u64, n, None);
    buf.fill(0x5a);
    let got = plan.execute_range(offset as u64, &mut buf).map_err(|e| format!("plan {e:?}"))?;
    if got != n || buf != file.data[offset..offset + n] { return Err(format!("plan {offset}+{n} of {len}")); }
    if random.below(8) == 0 {
        let all = fs.get_file_read_plan(file.inode, len as u64).execute().map_err(|e| format!("all {e:?}"))?;
        if all != file.data { return Err(format!("complete read of {len}")); }
    }
    Ok(())
}

fn round(seed: u64) -> Result<(), String> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let fail = |e: FsError| format!("{e:?}");
    dirty_disk();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let root = fs.root_cluster;
    let mut files = Vec::new();
    for name in NAMES {
        fs.create_file(root, name).map_err(fail)?;
        files.push(File { name, inode: 0, data: Vec::new() });
    }
    for step in 0..60 {
        let file = &mut files[random.below(2)];
        let old = file.data.len();
        match random.below(10) {
            // Reserve without writing, whatever the size is.
            0..=2 => {
                let new = old + random.below(LIMIT - old + 1);
                if new > old {
                    file.inode = fs.grow_unwritten(decode_inode(file.inode).0, old as u64, new as u64).map_err(fail)?;
                    file.data.resize(new, 0);
                    fs.update_entry(root, file.name, new as u64, file.inode).map_err(fail)?;
                }
            }
            3 | 4 => {
                let new = random.below(LIMIT);
                file.inode = fs.truncate_open_file_to(root, file.name, file.inode, old as u64, new as u64).map_err(fail)?;
                file.data.resize(new, 0);
            }
            5..=8 => {
                let offset = random.below((old + 20_000).min(LIMIT - 40_000));
                let len = 1 + random.below(40_000);
                let data: Vec<u8> = (0..len).map(|i| (i + step * 13) as u8 | 1).collect();
                if random.below(2) == 0 {
                    while fs.fill_step(file.inode, old as u64, offset as u64).map_err(fail)? {}
                }
                let (inode, size) = fs.write_file(file.inode, offset as u64, &data, old as u64).map_err(fail)?;
                file.inode = inode;
                file.data.resize(size as usize, 0);
                file.data[offset..offset + len].copy_from_slice(&data);
                if random.below(3) != 0 {
                    fs.update_entry(root, file.name, size, inode).map_err(fail)?;
                }
            }
            _ => {
                // Restart: only the directory entry knows the valid length.
                for file in &files {
                    fs.update_entry(root, file.name, file.data.len() as u64, file.inode).map_err(fail)?;
                }
                fs.flush_metadata().map_err(fail)?;
                drop(fs);
                crate::fs::blockcache::writeback_flush(DISK);
                store(|| true);
                crate::fs::blockcache::invalidate_disk(DISK);
                fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
                for file in &mut files {
                    let (inode, _, size, ..) = fs.lookup_in_dir(root, file.name).map_err(fail)?;
                    if size != file.data.len() as u64 { return Err(format!("size after restart, step {step}")); }
                    file.inode = inode;
                }
            }
        }
        for file in &files {
            compare(&fs, file, &mut random).map_err(|e| format!("step {step}, {}: {e}", file.name))?;
        }
    }
    // A second name keeps the valid length, and nothing is lost on the way.
    let file = &files[0];
    if !file.data.is_empty() {
        fs.update_entry(root, file.name, file.data.len() as u64, file.inode).map_err(fail)?;
        let (id, shard) = fs.move_to_store(root, file.name).map_err(fail)?.ok_or("not moved")?;
        fs.link_barrier().map_err(fail)?;
        drop(fs);
        crate::fs::blockcache::writeback_flush(DISK);
        store(|| true);
        crate::fs::blockcache::invalidate_disk(DISK);
        fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
        let (inode, _, size, ..) = fs.lookup_in_dir(shard, &links::object_name(id)).map_err(fail)?;
        let mut data = vec![0x5a; size as usize];
        fs.read_file(inode, 0, &mut data).map_err(fail)?;
        if data != file.data { return Err(String::from("content of the linked file")); }
    }
    for file in &files { fs.delete_file(root, file.name).map_err(fail)?; }
    let unused = fs.orphans().to_vec();
    fs.release_objects(&unused).map_err(fail)?;
    if !fs.valid.borrow().is_empty() { return Err(String::from("deleted files are remembered")); }
    Ok(())
}

/// Power fails while a program fills reserved space. The old content of the
/// clusters never appears, and what was synchronized stays.
fn interrupted(seed: u64) -> Result<(), String> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let fail = |e: FsError| format!("{e:?}");
    dirty_disk();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let root = fs.root_cluster;
    let mut name = String::from("a");
    // So that the sets of a name can lie in two sectors.
    let others = random.below(16);
    for i in 0..others { fs.create_file(root, &format!("x{i}")).map_err(fail)?; }
    fs.create_file(root, &name).map_err(fail)?;
    let size = 1 + random.below(LIMIT);
    let inode = fs.grow_unwritten(0, 0, size as u64).map_err(fail)?;
    fs.update_entry(root, &name, size as u64, inode).map_err(fail)?;
    fs.link_barrier().map_err(fail)?;
    let mut synced = vec![0u8; size];
    let mut data = synced.clone();
    let mut touched = vec![false; size];
    let mut names = vec![name.clone()];
    for step in 0..random.below(14) {
        match random.below(6) {
            0..=2 => {
                let offset = random.below(size);
                let len = 1 + random.below((size - offset).min(40_000));
                // Never the byte that fills the disk.
                let part: Vec<u8> = (0..len).map(|i| (i + step * 13) as u8 & 0x7f | 1).collect();
                if random.below(2) == 0 {
                    while fs.fill_step(inode, size as u64, offset as u64).map_err(fail)? {}
                }
                fs.write_file(inode, offset as u64, &part, size as u64).map_err(fail)?;
                data[offset..offset + len].copy_from_slice(&part);
                touched[offset..offset + len].fill(true);
            }
            3 => fs.update_entry(root, &name, size as u64, inode).map_err(fail)?,
            4 => {
                let new = format!("a{step}{}", "x".repeat(random.below(30)));
                fs.rename_entry(root, &name, root, &new).map_err(fail)?;
                name = new;
                names.push(name.clone());
            }
            _ => {
                fs.update_entry(root, &name, size as u64, inode).map_err(fail)?;
                fs.link_barrier().map_err(fail)?;
                synced.copy_from_slice(&data);
                touched.fill(false);
                names = vec![name.clone()];
            }
        }
    }
    crate::fs::blockcache::writeback_flush(DISK);
    let share = random.below(9);
    store(|| random.below(8) < share);
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);
    let fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let mut found = 0;
    for name in &names {
        let (inode, _, len, ..) = match fs.lookup_in_dir(root, name) {
            Err(FsError::NotFound) => continue,
            other => other.map_err(fail)?,
        };
        found += 1;
        let mut stored = vec![0x5a; size];
        let n = fs.read_file(inode, 0, &mut stored).map_err(fail)?;
        if len != size as u64 || n != size { return Err(format!("{n} of {len} bytes, not {size}")); }
        for at in 0..size {
            if stored[at] == 0xa5 { return Err(format!("old content at {at} of {size}")); }
            if !touched[at] && stored[at] != synced[at] {
                return Err(format!("{:x} at {at} of {size}, not {:x}", stored[at], synced[at]));
            }
        }
    }
    // A rename that was interrupted is complete or undone.
    let entries = fs.read_dir(root).map_err(fail)?.len();
    if found == 1 && entries == 1 + others { Ok(()) } else { Err(format!("{found} names, {entries} entries beside {others}")) }
}

/// A folder beside the file has grown, and the medium does not know its size
/// yet. Storing the valid length of the file must not bring the old size back.
fn beside_grown_folder(case: usize) -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    dirty_disk();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let root = fs.root_cluster;
    let dir = fs.create_dir(root, "d").map_err(fail)?;
    fs.create_file(root, "a").map_err(fail)?;
    fs.create_file(root, "target").map_err(fail)?;
    let size = 200_000u64;
    let inode = fs.grow_unwritten(0, 0, size).map_err(fail)?;
    fs.update_entry(root, "a", size, inode).map_err(fail)?;
    fs.link_barrier().map_err(fail)?;
    drop(fs);
    store(|| true);
    crate::fs::blockcache::invalidate_disk(DISK);
    // Now the folder is no new one, which would get its size at once.
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    fs.lookup("/d").map_err(fail)?; // remembers where its entry is
    let (inode, ..) = fs.lookup_in_dir(root, "a").map_err(fail)?;
    let mut count = 0;
    while !fs.has_growth() {
        fs.create_file(dir, &format!("f{count}")).map_err(fail)?;
        count += 1;
        if count > 200 { return Err(String::from("the folder did not grow")); }
    }
    fs.write_file(inode, 0, &[7; 9000], size).map_err(fail)?;
    let name = ["a", "b", "a name that needs more entries than before", "target"][case];
    if case == 0 {
        fs.update_entry(root, name, size, inode).map_err(fail)?;
    } else {
        fs.rename_entry(root, "a", root, name).map_err(fail)?;
    }
    fs.link_barrier().map_err(fail)?;
    drop(fs);
    store(|| true);
    crate::fs::blockcache::invalidate_disk(DISK);
    let fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let chain = fs.dir_cluster_chain(dir).map_err(fail)?.len() as u64 * fs.cluster_size() as u64;
    let stored = fs.place(root, "d").map_err(fail)?.found.data_length;
    if chain < 2 * fs.cluster_size() as u64 || stored != chain { return Err(format!("folder has {stored} of {chain} bytes")); }
    if fs.read_dir(dir).map_err(fail)?.len() != count { return Err(String::from("files of the folder are missing")); }
    let (inode, _, len, ..) = fs.lookup_in_dir(root, name).map_err(fail)?;
    let mut data = vec![0x5a; size as usize];
    fs.read_file(inode, 0, &mut data).map_err(fail)?;
    let right = len == size && data[..9000].iter().all(|&b| b == 7) && data[9000..].iter().all(|&b| b == 0);
    if right { Ok(()) } else { Err(String::from("content of the file")) }
}

pub(crate) fn test(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    let mut failed = 0;
    for seed in 1..=300 {
        if let Err(e) = round(seed) {
            crate::serial_println!("    unwritten end, seed {}: {}", seed, e);
            failed += 1;
            if failed == 5 { break; }
        }
    }
    let mut lost = 0;
    for seed in 1..=600 {
        if let Err(e) = interrupted(seed) {
            crate::serial_println!("    interrupted write, seed {}: {}", seed, e);
            lost += 1;
            if lost == 8 { break; }
        }
    }
    let mut shrunk = 0;
    for case in 0..4 {
        if let Err(e) = beside_grown_folder(case) {
            crate::serial_println!("    beside a grown folder, case {}: {}", case, e);
            shrunk += 1;
        }
    }
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    ctx.expect_eq(failed, 0, "reserved space reads as zeros");
    ctx.expect_eq(lost, 0, "an interruption shows no old content");
    ctx.expect_eq(shrunk, 0, "a folder beside the file keeps its new size");
}
