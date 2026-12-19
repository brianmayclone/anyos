// Concurrent readers of a shared open file description must consume each
// record exactly once. Positional reads must not advance the shared cursor.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "CURSOR_FAIL line=%d errno=%d\n", __LINE__, errno); _exit(1); } } while (0)
enum { RECORDS = 2048, WORDS = 1024 };
static unsigned record[WORDS];

static void consume(int fd, unsigned *seen) {
    for (;;) {
        ssize_t n = read(fd, record, sizeof record);
        if (!n) break;
        CHECK(n == sizeof record);
        unsigned id = record[0];
        CHECK(id < RECORDS);
        for (unsigned j = 1; j < WORDS; ++j)
            CHECK(record[j] == (id ^ j));
        CHECK(__atomic_fetch_add(&seen[id], 1, __ATOMIC_RELAXED) == 0);
        if ((id & 31) == 0) {
            CHECK(pread(fd, record, sizeof record, 0) == sizeof record);
            CHECK(record[0] == 0 && record[WORDS-1] == WORDS-1);
        }
    }
}

int main(void) {
    char path[] = "/tmp/vfs-shared-XXXXXX";
    int fd = mkstemp(path);
    CHECK(fd >= 0);
    for (unsigned i = 0; i < RECORDS; ++i) {
        for (unsigned j = 0; j < WORDS; ++j) record[j] = i ^ j;
        CHECK(write(fd, record, sizeof record) == sizeof record);
    }
    CHECK(fsync(fd) == 0);
    CHECK(lseek(fd, 0, SEEK_SET) == 0);
    size_t bytes = RECORDS * sizeof(unsigned);
    unsigned *seen = mmap(NULL, bytes, PROT_READ | PROT_WRITE,
                          MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    CHECK(seen != MAP_FAILED);
    pid_t pid = fork();
    CHECK(pid >= 0);
    consume(fd, seen);
    if (!pid) _exit(0);
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(lseek(fd, 0, SEEK_CUR) == RECORDS * sizeof record);
    for (int i = 0; i < RECORDS; ++i) CHECK(seen[i] == 1);
    CHECK(munmap(seen, bytes) == 0);
    CHECK(close(fd) == 0 && unlink(path) == 0);
    puts("CURSOR_OK");
}
