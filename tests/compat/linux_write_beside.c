/* Threads that write one file next to each other, without any agreement but
 * also without an overlap. Nothing may be lost, and nothing may reach another
 * file, also while the file is cut, renamed, removed or made longer.
 * linux_write_beside [SECONDS per part] [rate] */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

enum { CLUSTER = 4096, SPOTS = 16, WRITERS = 4, FRESH = 24 << 10, BLOCK = 64 << 10 };
static const char *folder = "/var/tmp";
static char name[128], moved[128], upper[128];
static int stop, lost, foreign, failed, broken, seconds = 3;
static long done;

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}
static void fail(const char *what) {
    if (!__atomic_exchange_n(&failed, 1, __ATOMIC_SEQ_CST)) printf("linux_write_beside: %s: %s\n", what, strerror(errno));
}

/* Each writer has a sector of every cluster. Odd ones write whole sectors,
 * even ones a few bytes, which makes the system read and write around them. */
static void *beside(void *arg) {
    long id = (long)arg, round = 0;
    int fd = open(name, O_RDWR), part = id % 2 ? 512 : 100;
    unsigned char data[512], back[512];
    if (fd < 0) return fail("open"), NULL;
    while (!stop) {
        off_t at = (off_t)(round % SPOTS) * CLUSTER + id * 512 + (id % 2 ? 0 : 30);
        memset(data, 1 + (round * 7 + id) % 250, part);
        if (pwrite(fd, data, part, at) != part) return fail("write"), NULL;
        /* The neighbours go on. What is here must still be the own data. */
        for (int i = 0; i < 2; i++) {
            if (pread(fd, back, part, at) != part) return fail("read"), NULL;
            if (memcmp(data, back, part)) { __atomic_add_fetch(&lost, 1, __ATOMIC_SEQ_CST); break; }
            sched_yield();
        }
        round++;
        __atomic_add_fetch(&done, 1, __ATOMIC_SEQ_CST);
    }
    close(fd);
    return NULL;
}
static void *append(void *arg) {
    int fd = open(name, O_RDWR);
    unsigned char data[700], back[700];
    off_t at = SPOTS * CLUSTER;
    if (fd < 0) return fail("open"), arg;
    for (int i = 0; !stop; i++, at += sizeof data) {
        if (at > 8 << 20) at = SPOTS * CLUSTER;
        memset(data, 1 + i % 250, sizeof data);
        if (pwrite(fd, data, sizeof data, at) != sizeof data) return fail("append"), arg;
        if (pread(fd, back, sizeof back, at) != sizeof back) return fail("read"), arg;
        if (memcmp(data, back, sizeof data)) __atomic_add_fetch(&lost, 1, __ATOMIC_SEQ_CST);
    }
    close(fd);
    return arg;
}

/* Whole sectors of 0xEE into a file that others cut meanwhile. */
static void *into_cut(void *arg) {
    unsigned char *data = aligned_alloc(4096, FRESH);
    memset(data, 0xee, FRESH);
    int fd;
    /* It may have its other name just now. */
    while ((fd = open(name, O_RDWR)) < 0 && errno == ENOENT && !stop) sched_yield();
    if (fd < 0 && stop) return arg;
    if (fd < 0) return fail("open"), arg;
    while (!stop) if (pwrite(fd, data, FRESH, 0) != FRESH) return fail("write into a cut file"), arg;
    close(fd);
    free(data);
    return arg;
}
/* Cut the file and give its space to a new one, which has other content. */
static void *cut(void *arg) {
    unsigned char data[FRESH], back[FRESH];
    char other[160];
    for (int i = 0; !stop; i++) {
        const char *path = name;
        if (arg && i % 2) {
            if (rename(i % 4 == 1 ? upper : name, moved) && rename(name, moved)) return fail("rename"), NULL;
            path = moved;
        }
        if (truncate(path, 0)) return fail("truncate"), NULL;
        snprintf(other, sizeof other, "%s.%d", name, i % 8);
        memset(data, 1 + i % 200, sizeof data);
        int fd = open(other, O_RDWR | O_CREAT | O_TRUNC, 0600);
        if (fd < 0 || write(fd, data, sizeof data) != sizeof data || fsync(fd)) return fail("other file"), NULL;
        if (path == moved && rename(moved, name)) return fail("rename back"), NULL;
        usleep(1000);
        if (pread(fd, back, sizeof back, 0) != sizeof back) return fail("read other file"), NULL;
        if (memcmp(data, back, sizeof data)) __atomic_add_fetch(&foreign, 1, __ATOMIC_SEQ_CST);
        close(fd);
        __atomic_add_fetch(&done, 1, __ATOMIC_SEQ_CST);
    }
    return NULL;
}

/* Files that lose their name while others write into them. */
static pthread_rwlock_t swap = PTHREAD_RWLOCK_INITIALIZER;
static int removed = -1;
static void *into_removed(void *arg) {
    unsigned char *data = aligned_alloc(4096, FRESH);
    memset(data, 0xee, FRESH);
    while (!stop) {
        pthread_rwlock_rdlock(&swap);
        ssize_t n = removed < 0 ? FRESH : pwrite(removed, data, FRESH, 0);
        pthread_rwlock_unlock(&swap);
        if (n != FRESH) return fail("write into a removed file"), arg;
        sched_yield();
    }
    free(data);
    return arg;
}
static void *take_name(void *arg) {
    unsigned char data[FRESH], back[FRESH];
    char other[160];
    for (int i = 0; !stop; i++) {
        memset(data, 1 + i % 200, sizeof data);
        int fd = open(name, O_RDWR | O_CREAT | O_TRUNC, 0600);
        if (fd < 0 || write(fd, data, sizeof data) != sizeof data) return fail("new file"), arg;
        pthread_rwlock_wrlock(&swap);
        int old = removed;
        removed = fd;
        pthread_rwlock_unlock(&swap);
        if (old >= 0) close(old);
        usleep(300);
        /* The volume knows the file by every spelling, Linux only by one. */
        if ((i % 2 == 0 || unlink(upper)) && unlink(name)) return fail("unlink"), arg;
        snprintf(other, sizeof other, "%s.%d", name, i % 8);
        int next = open(other, O_RDWR | O_CREAT | O_TRUNC, 0600);
        if (next < 0 || write(next, data, sizeof data) != sizeof data || fsync(next)) return fail("other file"), arg;
        if (pread(next, back, sizeof back, 0) != sizeof back) return fail("read other file"), arg;
        if (memcmp(data, back, sizeof data)) __atomic_add_fetch(&foreign, 1, __ATOMIC_SEQ_CST);
        close(next);
        /* What was written is in the file without a name, too. */
        if (pread(fd, back, sizeof back, 0) != sizeof back) return fail("read a removed file"), arg;
        __atomic_add_fetch(&done, 1, __ATOMIC_SEQ_CST);
    }
    return arg;
}

static void *overwrite(void *arg) {
    long id = (long)arg;
    unsigned char *data = aligned_alloc(4096, BLOCK);
    memset(data, id + 1, BLOCK);
    int fd = open(name, O_RDWR);
    if (fd < 0) return fail("open"), NULL;
    for (long i = 0; !stop; i++) {
        if (pwrite(fd, data, BLOCK, ((off_t)id * 128 + i % 128) * BLOCK) != BLOCK) return fail("overwrite"), NULL;
        __atomic_add_fetch(&done, 1, __ATOMIC_SEQ_CST);
    }
    close(fd);
    free(data);
    return NULL;
}

static double run(int count, void *(*body[])(void *), void *args[]) {
    pthread_t threads[8];
    stop = 0;
    done = 0;
    double start = now();
    for (int i = 0; i < count; i++) pthread_create(&threads[i], NULL, body[i], args[i]);
    while (now() - start < seconds && !failed) usleep(50000);
    stop = 1;
    for (int i = 0; i < count; i++) pthread_join(threads[i], NULL);
    double time = now() - start;
    /* An error ends this part, the others still run. */
    broken += failed;
    failed = 0;
    return time;
}
static void fill(size_t size) {
    char *zero = calloc(1, 1 << 20);
    int fd = open(name, O_RDWR | O_CREAT | O_TRUNC, 0600);
    if (fd < 0) fail("create");
    for (size_t at = 0; at < size; at += 1 << 20)
        if (write(fd, zero, size - at < 1 << 20 ? size - at : 1 << 20) < 0) fail("fill");
    fsync(fd);
    close(fd);
    free(zero);
}

int main(int argc, char **argv) {
    if (argc > 1) seconds = atoi(argv[1]);
    if (getenv("WRITE_FOLDER")) folder = getenv("WRITE_FOLDER");
    snprintf(name, sizeof name, "%s/beside-%d", folder, getpid());
    snprintf(upper, sizeof upper, "%s/BESIDE-%d", folder, getpid());
    snprintf(moved, sizeof moved, "%s/other-%d", folder, getpid());
    setvbuf(stdout, NULL, _IOLBF, 0);

    fill(SPOTS * CLUSTER);
    void *(*neighbours[])(void *) = { beside, beside, beside, beside, append };
    void *ids[] = { (void *)0, (void *)1, (void *)2, (void *)3, NULL };
    run(5, neighbours, ids);
    printf("linux_write_beside: %ld writes side by side, %d lost\n", done, lost);
    for (int names = 0; names < 2; names++) {
        int before = foreign;
        fill(FRESH);
        void *(*cutting[])(void *) = { into_cut, into_cut, cut };
        void *flags[] = { NULL, NULL, names ? (void *)1 : NULL };
        run(3, cutting, flags);
        printf("linux_write_beside: cut %ld times%s, %d files damaged\n", done, names ? " and renamed" : "", foreign - before);
    }
    int before = foreign;
    void *(*removing[])(void *) = { into_removed, into_removed, take_name };
    void *none[3] = { 0 };
    run(3, removing, none);
    if (removed >= 0) close(removed);
    printf("linux_write_beside: removed %ld times, %d files damaged\n", done, foreign - before);
    if (argc > 2) for (int count = 1; count <= WRITERS; count += WRITERS - 1) {
        fill((size_t)WRITERS * 128 * BLOCK);
        void *(*writers[])(void *) = { overwrite, overwrite, overwrite, overwrite };
        double time = run(count, writers, ids);
        printf("linux_write_beside: rate %d writers %.0f MiB/s\n", count, done * (double)BLOCK / time / (1 << 20));
    }
    unlink(name);
    unlink(moved);
    for (int i = 0; i < 8; i++) {
        char other[160];
        snprintf(other, sizeof other, "%s.%d", name, i);
        unlink(other);
    }
    if (lost || foreign || broken || failed) return puts("linux_write_beside: FAIL"), 1;
    return puts("linux_write_beside: PASS"), 0;
}
