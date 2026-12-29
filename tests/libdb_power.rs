//! The machine stops at every single moment of many changes to a database.
//! Each time, the next open must find the state before or after a change.
#![allow(dead_code, static_mut_refs)]
extern crate alloc;

#[path = "../libs/libdb/src/cache.rs"]
mod cache;
#[path = "../libs/libdb/src/engine.rs"]
mod engine;
#[path = "../libs/libdb/src/executor.rs"]
mod executor;
#[path = "../libs/libdb/src/index.rs"]
mod index;
#[path = "../libs/libdb/src/journal.rs"]
mod journal;
#[path = "../libs/libdb/src/optimizer.rs"]
mod optimizer;
#[path = "../libs/libdb/src/parser.rs"]
mod parser;
#[path = "../libs/libdb/src/schema.rs"]
mod schema;
#[path = "../libs/libdb/src/types.rs"]
mod types;

/// Files in memory that remember what has not reached the disk for sure.
mod syscall {
    use std::{cell::RefCell, collections::BTreeMap};

    pub const O_WRITE: u32 = 1;
    pub const O_CREATE: u32 = 4;
    pub const O_TRUNC: u32 = 8;
    pub const SEEK_SET: u32 = 0;
    const SECTOR: usize = 512;

    #[derive(Clone, Default)]
    pub struct File {
        // The large-file test stores only the tail, starting at this byte.
        pub start: usize,
        pub now: Vec<u8>,
        pub safe: Vec<u8>,
        /// Written since the last fsync: sector and its content
        pub loose: Vec<(usize, Vec<u8>)>,
    }
    #[derive(Default)]
    pub struct Disk {
        pub files: BTreeMap<String, File>,
        open: Vec<Option<(String, usize, bool)>>,
        /// Calls that change something, and at which of them the power fails
        pub calls: usize,
        pub stop_at: usize,
        /// Bytes that all files together may have
        pub room: usize,
        /// This write call fails.
        pub fail_at: usize,
    }
    thread_local!(pub static DISK: RefCell<Disk> = RefCell::new(Disk::new()));

    fn with<T>(f: impl FnOnce(&mut Disk) -> T) -> T {
        DISK.with(|d| f(&mut d.borrow_mut()))
    }
    impl Disk {
        pub fn new() -> Self {
            Disk { stop_at: usize::MAX, room: usize::MAX, fail_at: usize::MAX, ..Default::default() }
        }
        fn step(&mut self) -> bool {
            self.calls += 1;
            self.calls <= self.stop_at
        }
        pub fn on(&self) -> bool {
            self.calls < self.stop_at
        }
        /// After a power failure each loose sector is there or not.
        pub fn restart(&mut self, mut dice: u64) {
            for file in self.files.values_mut() {
                for (sector, data) in std::mem::take(&mut file.loose) {
                    dice = dice.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    if dice >> 63 == 1 {
                        let at = sector * SECTOR;
                        if file.safe.len() < at + data.len() {
                            file.safe.resize(at + data.len(), 0xEE);
                        }
                        file.safe[at..at + data.len()].copy_from_slice(&data);
                    }
                }
                file.now = file.safe.clone();
            }
            self.open.clear();
            self.calls = 0;
            self.stop_at = usize::MAX;
        }
    }
    pub fn open(path: &str, flags: u32) -> u32 {
        with(|d| {
            if !d.files.contains_key(path) {
                if flags & O_CREATE == 0 {
                    return u32::MAX;
                }
                d.files.insert(path.into(), File::default());
            }
            if flags & O_TRUNC != 0 {
                *d.files.get_mut(path).unwrap() = File::default();
            }
            d.open.push(Some((path.into(), 0, flags & O_WRITE != 0)));
            d.open.len() as u32 + 2
        })
    }
    pub fn close(fd: u32) {
        with(|d| if let Some(slot) = d.open.get_mut(fd as usize - 3) { *slot = None });
    }
    pub fn lseek(fd: u32, offset: i32, _: u32) -> u32 {
        with(|d| match d.open.get_mut(fd as usize - 3) {
            Some(Some(o)) if offset >= 0 => { o.1 = offset as usize; offset as u32 }
            _ => u32::MAX,
        })
    }
    pub fn file_size(fd: u32) -> u32 {
        with(|d| match d.open.get(fd as usize - 3) {
            Some(Some(o)) => {
                let file = &d.files[&o.0];
                (file.start + file.now.len()) as u32
            }
            _ => 0,
        })
    }
    pub fn read(fd: u32, buf: &mut [u8]) -> u32 {
        with(|d| {
            let Some(Some((path, at, _))) = d.open.get_mut(fd as usize - 3) else { return u32::MAX };
            let file = &d.files[path];
            let Some(pos) = at.checked_sub(file.start) else { return u32::MAX };
            let Some(tail) = file.now.get(pos..) else { return 0 };
            let n = buf.len().min(tail.len());
            buf[..n].copy_from_slice(&tail[..n]);
            *at += n;
            n as u32
        })
    }
    pub fn write(fd: u32, buf: &[u8]) -> u32 {
        with(|d| {
            if !d.step() {
                return buf.len() as u32;
            }
            if d.calls == d.fail_at {
                return u32::MAX;
            }
            let used: usize = d.files.values().map(|f| f.now.len()).sum();
            let Some(Some((path, at, true))) = d.open.get_mut(fd as usize - 3) else { return u32::MAX };
            let file = d.files.get_mut(path).unwrap();
            let Some(pos) = at.checked_sub(file.start) else { return u32::MAX };
            let end = pos + buf.len();
            if end > file.now.len() {
                if used + end - file.now.len() > d.room {
                    return u32::MAX;
                }
                file.now.resize(end, 0);
            }
            file.now[pos..end].copy_from_slice(buf);
            for sector in pos / SECTOR..end.div_ceil(SECTOR) {
                let from = sector * SECTOR;
                file.loose.push((sector, file.now[from..file.now.len().min(from + SECTOR)].to_vec()));
            }
            *at += buf.len();
            buf.len() as u32
        })
    }
    pub fn fsync(fd: u32) -> u32 {
        with(|d| {
            if !d.step() {
                return 0;
            }
            if let Some(Some(o)) = d.open.get(fd as usize - 3) {
                let file = d.files.get_mut(&o.0).unwrap();
                file.safe = file.now.clone();
                file.loose.clear();
            }
            0
        })
    }
    pub fn sleep(_: u32) {}
    pub fn log(_: &[u8]) {}
}

use engine::Database;
use syscall::DISK;
use types::Value;

const FILE: &str = "/config.db";

fn run(db: &mut Database, sql: &str) -> bool {
    executor::exec(db, parser::parse_sql(sql).unwrap()).and_then(|_| db.statement_done()).is_ok()
}

fn content(db: &mut Database) -> Vec<(i64, String)> {
    let found = executor::query(db, parser::parse_sql("SELECT id, body FROM t").unwrap()).unwrap();
    let mut rows: Vec<_> = found.rows.iter().map(|r| match (&r.values[0], &r.values[1]) {
        (Value::Integer(n), Value::Text(s)) => (*n, s.clone()),
        _ => panic!("damaged row"),
    }).collect();
    rows.sort();
    rows
}

fn text(n: usize) -> String {
    let long = [3, 40, 700, 9000][n % 4];
    format!("{n}-").repeat(long / 3 + 1)
}

/// One change that has to be there completely or not at all.
fn change(db: &mut Database, n: usize) -> bool {
    let group = n % 3 == 0;
    let mut good = !group || run(db, "BEGIN");
    for k in 0..if group { 12 } else { 1 } {
        let id = n * 20 + k;
        good &= run(db, &format!("INSERT INTO t (id, body) VALUES ({id}, '{}')", text(id)));
        if n > 0 && id % 5 == 4 {
            good &= run(db, &format!("DELETE FROM t WHERE id = {}", id - 20));
        }
        if id % 7 == 3 {
            good &= run(db, &format!("UPDATE t SET body = '{}' WHERE id = {}", text(id + 1), id));
        }
    }
    if n % 6 == 5 {
        good &= run(db, &format!("ALTER TABLE t ADD COLUMN c{n} INTEGER"));
    }
    good & if group { run(db, "COMMIT") } else { db.flush().is_ok() }
}

fn fresh() -> Database {
    let mut db = Database::open(FILE).ok().unwrap();
    assert!(run(&mut db, "CREATE TABLE t (id INTEGER, body TEXT)"));
    db.flush().ok().unwrap();
    db
}

fn calls() -> usize {
    DISK.with(|d| d.borrow().calls)
}

fn set(f: impl FnOnce(&mut syscall::Disk)) {
    DISK.with(|d| f(&mut d.borrow_mut()));
}

const CHANGES: usize = 14;

#[test]
fn later_groups_delete_matching_ids_from_the_previous_range() {
    let mut db = fresh();
    assert!(change(&mut db, 0));
    assert_eq!(content(&mut db).len(), 12);
    // Group 2 normally inserts only ID 40. Seed both targets of group 3.
    for id in [44, 45, 49] {
        assert!(run(&mut db, &format!("INSERT INTO t (id, body) VALUES ({id}, 'seed')")));
    }
    assert!(change(&mut db, 3));
    let kept: Vec<_> = content(&mut db).into_iter()
        .filter(|(_, body)| body == "seed")
        .map(|(id, _)| id)
        .collect();
    assert_eq!(kept, [45]);
}

#[test]
fn every_moment_of_a_power_failure() {
    // Without a failure: the state after each change and the calls it took
    let mut db = fresh();
    let mut states = vec![(calls(), content(&mut db))];
    for n in 0..CHANGES {
        assert!(change(&mut db, n));
        states.push((calls(), content(&mut db)));
    }
    let total = calls();
    for stop in states[0].0..total {
        for dice in 0..6 {
            set(|d| *d = syscall::Disk::new());
            let mut db = fresh();
            set(|d| d.stop_at = stop);
            for n in 0..CHANGES {
                change(&mut db, n);
                if !DISK.with(|d| d.borrow().on()) {
                    break;
                }
            }
            core::mem::forget(db);
            set(|d| d.restart(stop as u64 * 97 + dice));
            let mut db = Database::open(FILE).unwrap_or_else(|_| panic!("damaged after call {stop}"));
            let after = states.iter().position(|s| s.0 > stop).unwrap();
            let now = content(&mut db);
            assert!(now == states[after - 1].1 || now == states[after].1, "mixed state after call {stop}");
            // It must be usable, too.
            assert!(change(&mut db, 50));
            let then = content(&mut db);
            db.close();
            assert_eq!(content(&mut Database::open(FILE).ok().unwrap()), then);
        }
    }
}

#[test]
fn a_failure_while_finishing_is_finished_later() {
    let mut db = fresh();
    let before = calls();
    assert!(change(&mut db, 3));
    let (after, wanted) = (calls(), content(&mut db));
    // Stop in the middle of writing into the database, then again and again.
    for stop in before..after {
        set(|d| *d = syscall::Disk::new());
        let mut db = fresh();
        let old = content(&mut db);
        set(|d| d.stop_at = stop);
        change(&mut db, 3);
        core::mem::forget(db);
        for again in 1..12 {
            set(|d| { d.restart(stop as u64 + again); d.stop_at = again as usize; });
            if let Ok(db) = Database::open(FILE) { core::mem::forget(db) }
        }
        set(|d| d.restart(1));
        let now = content(&mut Database::open(FILE).ok().unwrap());
        assert!(now == old || now == wanted);
    }
}

#[test]
fn a_full_disk_leaves_the_database_as_it_was() {
    let mut db = fresh();
    for n in 0..4 {
        assert!(change(&mut db, n));
    }
    let old = content(&mut db);
    db.close();
    let used = DISK.with(|d| d.borrow().files.values().map(|f| f.now.len()).sum::<usize>());
    for room in (used..used + 90_000).step_by(1500) {
        let saved = DISK.with(|d| d.borrow().files.clone());
        set(|d| d.room = room);
        let mut db = Database::open(FILE).ok().unwrap();
        let good = change(&mut db, 6);
        let new = content(&mut db);
        core::mem::forget(db);
        set(|d| { d.room = usize::MAX; d.restart(room as u64) });
        let now = content(&mut Database::open(FILE).ok().unwrap());
        assert!(now == if good { new } else { old.clone() }, "room {room} {good}");
        set(|d| d.files = saved);
    }
}

#[test]
fn a_write_error_never_mixes_two_changes() {
    for fail in 1..60 {
        set(|d| *d = syscall::Disk::new());
        let mut db = fresh();
        assert!(change(&mut db, 0));
        let old = content(&mut db);
        set(|d| d.fail_at = d.calls + fail);
        let good = run(&mut db, "BEGIN") && run(&mut db, "DELETE FROM t WHERE id = 3")
            && run(&mut db, &format!("INSERT INTO t (id, body) VALUES (900, '{}')", text(3))) && run(&mut db, "COMMIT");
        if !good {
            run(&mut db, "ROLLBACK");
        }
        let now = content(&mut db);
        assert!(good || now == old || (now.len() == old.len() && now.last().unwrap().0 == 900));
        assert!(change(&mut db, 9) || change(&mut db, 10));
        let then = content(&mut db);
        db.close();
        assert!(content(&mut Database::open(FILE).ok().unwrap()) == then);
    }
}

#[test]
fn a_database_in_memory_keeps_everything_and_rolls_back() {
    let mut db = Database::open(":memory:").ok().unwrap();
    assert!(run(&mut db, "CREATE TABLE t (id INTEGER, body TEXT)"));
    for n in 0..300 {
        assert!(run(&mut db, &format!("INSERT INTO t (id, body) VALUES ({n}, '{}')", text(3))));
    }
    let all = content(&mut db);
    assert_eq!(all.len(), 300);
    assert!(run(&mut db, "BEGIN") && run(&mut db, "DELETE FROM t WHERE id < 200") && run(&mut db, "ROLLBACK"));
    assert!(content(&mut db) == all);
}

#[test]
fn a_new_database_does_not_take_over_an_old_journal() {
    let mut db = fresh();
    assert!(change(&mut db, 0));
    let last = calls();
    set(|d| d.stop_at = last + 8);
    change(&mut db, 3);
    core::mem::forget(db);
    set(|d| { d.restart(3); d.files.remove(FILE); });
    let mut db = Database::open(FILE).ok().unwrap();
    assert!(db.tables.is_empty());
    assert!(run(&mut db, "CREATE TABLE t (id INTEGER, body TEXT)"));
}

#[test]
fn quoted_preview_updates_only_the_selected_message() {
    let mut db = Database::open(":memory:").unwrap();
    assert!(run(&mut db, "CREATE TABLE messages (folder TEXT, uid INTEGER, preview TEXT)"));
    for (folder, uid, preview) in [("Inbox", 3, "old"), ("Inbox", 2, "neighbor"), ("Archive", 3, "saved")] {
        assert!(run(&mut db, &format!(
            "INSERT INTO messages (folder, uid, preview) VALUES ('{folder}', {uid}, '{preview}')"
        )));
    }
    let sql = "UPDATE messages SET preview = 'It''s Tuesday' WHERE folder = 'Inbox' AND uid = 3";
    assert_eq!(executor::exec(&mut db, parser::parse_sql(sql).unwrap()).unwrap(), 1);
    db.statement_done().unwrap();
    let query = parser::parse_sql("SELECT folder, uid, preview FROM messages").unwrap();
    let result = executor::query(&mut db, query).unwrap();
    let mut rows: Vec<_> = result.rows.iter().map(|r| match &r.values[..] {
        [Value::Text(folder), Value::Integer(uid), Value::Text(preview)] =>
            (folder.as_str(), *uid, preview.as_str()),
        _ => panic!("unexpected message row"),
    }).collect();
    rows.sort();
    assert_eq!(rows, [("Archive", 3, "saved"), ("Inbox", 2, "neighbor"), ("Inbox", 3, "It's Tuesday")]);
}

#[test]
fn opening_a_table_must_not_wrap_its_first_data_page() {
    let mut db = fresh();
    assert!(run(&mut db, "INSERT INTO t (id, body) VALUES (7, 'original')"));
    db.flush().unwrap();
    let dir = db.tables[0].dir_page as usize * types::PAGE_SIZE;
    let page = db.tables[0].first_data_page;
    db.close();

    // A wrapped byte offset would point back at the real data page.
    let alias = page + ((1_u64 << 32) / types::PAGE_SIZE as u64) as u32;
    let point_to = |number: u32| set(|disk| {
        let bytes = &mut disk.files.get_mut(FILE).unwrap().now;
        bytes[dir + 8..dir + 12].copy_from_slice(&number.to_le_bytes());
    });
    for invalid in [alias, 0xeeee_eeee, u32::MAX] {
        point_to(invalid);
        assert!(Database::open(FILE).is_err(), "accepted page {invalid}");
    }
    point_to(page);
    let mut db = Database::open(FILE).unwrap();
    assert_eq!(content(&mut db), [(7, String::from("original"))]);
}

#[test]
fn page_seek_requires_a_nonnegative_i32_byte_offset() {
    let fd = syscall::open(FILE, syscall::O_CREATE | syscall::O_WRITE);
    let last = i32::MAX as u32 / types::PAGE_SIZE as u32;
    assert!(journal::seek_page(fd, last).is_ok());
    assert!(journal::seek_page(fd, last + 1).is_err());
    assert!(journal::seek_page(fd, u32::MAX).is_err());
    syscall::close(fd);
}

#[test]
fn consecutive_writes_stop_at_the_last_seekable_page() {
    use types::PAGE_SIZE;
    let last = i32::MAX as u32 / PAGE_SIZE as u32;
    let fd = syscall::open(FILE, syscall::O_CREATE | syscall::O_WRITE);
    set(|disk| disk.files.get_mut(FILE).unwrap().start = last as usize * PAGE_SIZE);
    let mut journal = journal::Journal::new(FILE);
    let data = [1; PAGE_SIZE];
    let other = [2; PAGE_SIZE];
    let result = journal.commit(fd, &[(last, &data), (last + 1, &other)], last + 2);
    assert!(result.is_err(), "accepted two pages across the seek limit");
    assert!(journal.commit(fd, &[(last, &data)], last + 2).is_err());
    assert!(journal.commit(fd, &[(last + 1, &other)], last + 1).is_err());
    assert!(journal.commit(fd, &[(u32::MAX, &other)], 0).is_err());
    assert_eq!(calls(), 0);
    set(|disk| assert!(!disk.files.contains_key("/config.db-journal")));
    assert!(!journal.unfinished());
    journal.commit(fd, &[(last, &data)], last + 1).unwrap();
    set(|disk| assert_eq!(disk.files[FILE].safe, data));
    journal::seek_page(fd, last).unwrap();
    let mut stored = [0; PAGE_SIZE];
    assert_eq!(syscall::read(fd, &mut stored), PAGE_SIZE as u32);
    assert_eq!(stored, data);
    journal.close();
    syscall::close(fd);
}

#[test]
fn sort_by_source_columns_without_returning_them() {
    let mut db = Database::open_in_memory().unwrap();
    assert!(run(&mut db, "CREATE TABLE t (id INTEGER, body TEXT)"));
    for (id, body) in [(2, "alpha"), (1, "zulu"), (2, "beta")] {
        assert!(run(&mut db, &format!("INSERT INTO t VALUES ({id}, '{body}')")));
    }

    for (clause, expected) in [
        ("ORDER BY ID ASC, body DESC", &["zulu", "beta", "alpha"][..]),
        ("ORDER BY id DESC, body ASC", &["alpha", "beta", "zulu"][..]),
        ("WHERE id = 2 ORDER BY id, body LIMIT 1 OFFSET 1", &["beta"][..]),
    ] {
        let sql = format!("SELECT body FROM t {clause}");
        let result = executor::query(&mut db, parser::parse_sql(&sql).unwrap()).unwrap();
        assert_eq!(result.col_names, ["body"]);
        assert_eq!(result.col_types.len(), 1);
        assert_eq!(result.rows.len(), expected.len());
        for (row, text) in result.rows.iter().zip(expected) {
            assert_eq!(row.values, [Value::Text(String::from(*text))]);
        }
    }

    let sql = parser::parse_sql("SELECT DISTINCT id FROM t ORDER BY id DESC").unwrap();
    let result = executor::query(&mut db, sql).unwrap();
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0].values, [Value::Integer(2)]);
    assert_eq!(result.rows[1].values, [Value::Integer(1)]);

    for sql in [
        "SELECT body FROM t WHERE id = 0 ORDER BY missing",
        "SELECT DISTINCT body FROM t ORDER BY id",
    ] {
        let result = executor::query(&mut db, parser::parse_sql(sql).unwrap());
        assert!(matches!(result, Err(types::DbError::ColumnNotFound(_))));
    }
}
