/* Threads read and write different places of a file through one descriptor, as
 * databases and the disks of virtual machines do. pread, pwrite and their
 * vector forms take the place as an argument: they neither use nor move the
 * position of the descriptor, so no call may land where another one works. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/uio.h>
#include <unistd.h>

enum { THREADS = 4, BLOCK = 4096, BLOCKS = 256, ROUNDS = 6 };
static int fd, wrong, failed, stop, moved;

static void fill(unsigned char *p, int block, int round) {
    for (int i = 0; i < BLOCK; i += 8) {
        unsigned long v = (unsigned long)round << 48 | (unsigned long)block << 16 | i | 1;
        memcpy(p + i, &v, 8);
    }
}

static void *worker(void *arg) {
    int me = (long)arg;
    unsigned char out[BLOCK], in[BLOCK];
    for (int round = 1; round <= ROUNDS; round++)
        for (int block = me; block < BLOCKS; block += THREADS) {
            off_t at = (off_t)block * BLOCK;
            struct iovec o[2] = {{out, 1000}, {out + 1000, BLOCK - 1000}};
            struct iovec i[2] = {{in, 3000}, {in + 3000, BLOCK - 3000}};
            fill(out, block, round);
            ssize_t w = block / THREADS & 1 ? pwritev(fd, o, 2, at) : pwrite(fd, out, BLOCK, at);
            ssize_t r = block / THREADS & 1 ? preadv(fd, i, 2, at) : pread(fd, in, BLOCK, at);
            if (w != BLOCK || r != BLOCK) __atomic_add_fetch(&failed, 1, __ATOMIC_SEQ_CST);
            else if (memcmp(in, out, BLOCK)) __atomic_add_fetch(&wrong, 1, __ATOMIC_SEQ_CST);
        }
    return NULL;
}

static void *position(void *arg) {
    while (!__atomic_load_n(&stop, __ATOMIC_SEQ_CST))
        if (lseek(fd, 0, SEEK_CUR) != 12345) moved++;
    return arg;
}

int main(int argc, char **argv) {
    const char *name = argc > 1 ? argv[1] : "/var/tmp/pwrite-shared";
    pthread_t t[THREADS], p;
    unsigned char in[BLOCK], want[BLOCK];
    int final = 0;
    unlink(name);
    if ((fd = open(name, O_RDWR | O_CREAT, 0600)) < 0) return perror(name), 1;
    if (ftruncate(fd, BLOCK * BLOCKS) || lseek(fd, 12345, SEEK_SET) != 12345) return perror("prepare"), 1;
    pthread_create(&p, NULL, position, NULL);
    for (long i = 0; i < THREADS; i++) pthread_create(&t[i], NULL, worker, (void *)i);
    for (int i = 0; i < THREADS; i++) pthread_join(t[i], NULL);
    __atomic_store_n(&stop, 1, __ATOMIC_SEQ_CST);
    pthread_join(p, NULL);
    for (int block = 0; block < BLOCKS; block++) {
        fill(want, block, ROUNDS);
        if (pread(fd, in, BLOCK, (off_t)block * BLOCK) != BLOCK || memcmp(in, want, BLOCK)) final++;
    }
    struct iovec one = {in, BLOCK};
    int negative = preadv(fd, &one, 1, -1) == -1 && errno == EINVAL && pwritev(fd, &one, 1, -1) == -1 && errno == EINVAL;
    int end = preadv(fd, &one, 1, (off_t)BLOCK * BLOCKS) == 0;
    unlink(name);
    printf("failed %d, wrong %d, wrong at the end %d, position moved %d, negative %d, end %d\n", failed, wrong, final, moved, negative, end);
    int good = !failed && !wrong && !final && !moved && negative && end;
    puts(good ? "linux_pwrite_shared: PASS" : "linux_pwrite_shared: FAIL");
    return !good;
}
