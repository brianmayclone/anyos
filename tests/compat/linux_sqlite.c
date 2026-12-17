// Optional Linux guest regression. SQLite grows a mapped database repeatedly,
// then reads a result row after every insert and validates all database pages.
#define _GNU_SOURCE
#include <grp.h>
#include <sqlite3.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "SQLite FAIL line %d: %s (%s)\n", __LINE__, #expr, \
            db ? sqlite3_errmsg(db) : "setup"); return 1; } } while (0)

static int history(int mapped) {
    sqlite3 *db = NULL;
    sqlite3_stmt *st = NULL;
    char path[] = "/tmp/history-XXXXXX";
    int fd = mkstemp(path);
    CHECK(fd >= 0 && close(fd) == 0);
    CHECK(sqlite3_open(path, &db) == SQLITE_OK);
    CHECK(sqlite3_prepare_v2(db, mapped ? "PRAGMA mmap_size=67108864"
                                        : "PRAGMA mmap_size=0", -1, &st, NULL) == SQLITE_OK);
    CHECK(sqlite3_step(st) == SQLITE_ROW && (sqlite3_column_int(st, 0) > 0) == mapped);
    CHECK(sqlite3_finalize(st) == SQLITE_OK);
    CHECK(sqlite3_exec(db, "PRAGMA page_size=4096;PRAGMA locking_mode=EXCLUSIVE;"
                      "PRAGMA journal_mode=TRUNCATE;PRAGMA cache_size=2;BEGIN;"
                      "CREATE TABLE downloads(id INTEGER PRIMARY KEY, msg BLOB);",
                      NULL, NULL, NULL) == SQLITE_OK);
    for (int i = 0; i < 55; i++) {
        char sql[96];
        snprintf(sql, sizeof(sql), "CREATE TABLE filler%d(x integer primary key,y text);", i);
        CHECK(sqlite3_exec(db, sql, NULL, NULL, NULL) == SQLITE_OK);
    }
    CHECK(sqlite3_exec(db, "COMMIT", NULL, NULL, NULL) == SQLITE_OK);
    for (int i = 0; i <= 8; i++) {
        CHECK(sqlite3_prepare_v2(db, "SELECT max(id) FROM downloads", -1, &st, NULL) == SQLITE_OK);
        CHECK(sqlite3_step(st) == SQLITE_ROW && sqlite3_column_int(st, 0) == i);
        CHECK(sqlite3_finalize(st) == SQLITE_OK);
        if (i < 8) {
            CHECK(sqlite3_exec(db, "INSERT INTO downloads VALUES(NULL, zeroblob(9072));",
                               NULL, NULL, NULL) == SQLITE_OK);
        }
    }
    CHECK(sqlite3_close(db) == SQLITE_OK);
    db = NULL;
    CHECK(sqlite3_open(path, &db) == SQLITE_OK);
    CHECK(sqlite3_prepare_v2(db, "PRAGMA integrity_check", -1, &st, NULL) == SQLITE_OK);
    CHECK(sqlite3_step(st) == SQLITE_ROW && !strcmp((const char *)sqlite3_column_text(st, 0), "ok"));
    CHECK(sqlite3_step(st) == SQLITE_DONE && sqlite3_finalize(st) == SQLITE_OK);
    CHECK(sqlite3_close(db) == SQLITE_OK);
    db = NULL;
    CHECK(unlink(path) == 0);
    printf("SQLite history mmap=%d PASS\n", mapped);
    return 0;
}

// Keep the checkpoint handle open while the other connection grows its
// initially empty WAL. A stale size used to cause SQLITE_IOERR_SHORT_READ.
static int checkpoint(void) {
    sqlite3 *db = NULL, *reader = NULL;
    char path[] = "/tmp/checkpoint-XXXXXX";
    int fd = mkstemp(path);
    CHECK(fd >= 0 && close(fd) == 0);
    const char *config = "PRAGMA synchronous=NORMAL;PRAGMA journal_mode=WAL;"
                         "PRAGMA wal_autocheckpoint=0;";
    CHECK(sqlite3_open(path, &db) == SQLITE_OK);
    CHECK(sqlite3_exec(db, "PRAGMA page_size=65536", NULL, NULL, NULL) == SQLITE_OK);
    CHECK(sqlite3_exec(db, config, NULL, NULL, NULL) == SQLITE_OK);
    CHECK(sqlite3_open(path, &reader) == SQLITE_OK);
    CHECK(sqlite3_exec(reader, config, NULL, NULL, NULL) == SQLITE_OK);
    CHECK(sqlite3_exec(db, "CREATE TABLE samples(y BLOB)", NULL, NULL, NULL) == SQLITE_OK);
    for (int i = 0; i < 5; i++) {
        CHECK(sqlite3_exec(db, "INSERT INTO samples VALUES(zeroblob(470000))",
                           NULL, NULL, NULL) == SQLITE_OK);
        int pages, copied;
        CHECK(sqlite3_wal_checkpoint_v2(reader, NULL, SQLITE_CHECKPOINT_PASSIVE,
                                        &pages, &copied) == SQLITE_OK);
        CHECK(pages > 0 && pages == copied);
    }
    CHECK(sqlite3_close(reader) == SQLITE_OK);
    CHECK(sqlite3_close(db) == SQLITE_OK);
    db = NULL;
    CHECK(unlink(path) == 0);
    puts("SQLite checkpoint PASS");
    return 0;
}

int main(void) {
    sqlite3 *db = NULL;
    CHECK(setgroups(0, NULL) == 0 && setgid(1000) == 0 && setuid(1000) == 0);
    CHECK(history(0) == 0 && history(1) == 0);
    CHECK(checkpoint() == 0);
    puts("LXE_SQLITE_OK");
    return 0;
}
