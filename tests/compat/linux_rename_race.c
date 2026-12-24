/* Several threads replace the same file at the same time. Every rename()
 * succeeds on Linux, and readers always see one complete file. npm fills its
 * cache like this when two installations run side by side.
 *   lxe run /opt/linux_rename_race /tmp/rename
 */
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

enum { WRITERS = 4, READERS = 2, ROUNDS = 250, SIZE = 6000 };
static const char *base;
static char target[256];
static volatile int failures, done;
static pthread_barrier_t barrier;

static void fail(const char *what) {
    if (__sync_fetch_and_add(&failures, 1) < 5)
        printf("linux_rename_race: FAILED %s (%s)\n", what, strerror(errno));
}

static void *writer(void *arg) {
    int me = (int)(long)arg;
    char temp[256], data[SIZE];
    snprintf(temp, sizeof temp, "%s/temp%d", base, me);
    memset(data, 'a' + me, sizeof data);
    for (int i = 0; i < ROUNDS; i++) {
        int fd = open(temp, O_WRONLY | O_CREAT | O_EXCL, 0644);
        if (fd < 0 || write(fd, data, sizeof data) != SIZE || close(fd)) fail("write");
        pthread_barrier_wait(&barrier);
        if (rename(temp, target)) {
            fail("rename");
            unlink(temp);
        }
    }
    return 0;
}

static void *reader(void *arg) {
    char data[SIZE + 1];
    (void)arg;
    while (!done) {
        int fd = open(target, O_RDONLY);
        if (fd < 0) {
            fail("the file is missing");
            continue;
        }
        ssize_t n = read(fd, data, sizeof data);
        int whole = n == SIZE;
        for (ssize_t i = 1; i < n; i++) whole &= data[i] == data[0];
        if (!whole) fail("a reader saw an incomplete file");
        close(fd);
    }
    return 0;
}

int main(int argc, char **argv) {
    pthread_t threads[WRITERS + READERS];
    char data[SIZE];
    setvbuf(stdout, 0, _IOLBF, 0);
    base = argc > 1 ? argv[1] : "/tmp/rename";
    if (mkdir(base, 0755) && errno != EEXIST) fail("mkdir");
    snprintf(target, sizeof target, "%s/target", base);
    memset(data, 'z', sizeof data);
    int fd = open(target, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0 || write(fd, data, sizeof data) != SIZE || close(fd)) fail("first file");
    pthread_barrier_init(&barrier, 0, WRITERS);
    for (long i = 0; i < WRITERS + READERS; i++)
        pthread_create(&threads[i], 0, i < WRITERS ? writer : reader, (void *)i);
    for (int i = 0; i < WRITERS; i++) pthread_join(threads[i], 0);
    done = 1;
    for (int i = WRITERS; i < WRITERS + READERS; i++) pthread_join(threads[i], 0);
    if (unlink(target) || rmdir(base)) fail("something was left over");
    if (failures) {
        printf("linux_rename_race: %d failures\n", failures);
        return 1;
    }
    puts("linux_rename_race: PASS");
    return 0;
}
