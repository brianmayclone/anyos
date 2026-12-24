/* Threads create neighbouring folders the way mkdir -p does, while others
 * look for paths below them. A new folder must be found at once: a lookup that
 * began before it must not leave its miss behind. Then one thread creates a
 * folder that the others already use: whoever created something in it must
 * also find it, even before the first mkdir has returned.
 * linux_path_race FOLDER
 */
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define THREADS 6
#define ROUNDS 400
#define LATE_ROUNDS 3000

static const char *base;
static pthread_barrier_t start;
static atomic_int failed;

/* mkdir -p, from the last component upwards as Node.js does. */
static int make(char *path, int depth) {
    for (int tries = 0; tries < 3; tries++) {
        if (!mkdir(path, 0755) || errno == EEXIST) return 0;
        if (errno != ENOENT || !depth) return -1;
        char *slash = strrchr(path, '/');
        *slash = 0;
        int result = make(path, depth - 1);
        *slash = '/';
        if (result) return -1;
    }
    return -1; /* the parent exists and mkdir still reports ENOENT */
}

static void *work(void *arg) {
    int id = (int)(long)arg;
    char path[200];
    struct stat st;
    for (int round = 0; round < ROUNDS; round++) {
        pthread_barrier_wait(&start);
        snprintf(path, sizeof path, "%s/%d/nm/@t%d/node%d", base, round, id % 2, id);
        if (make(path, 3) || stat(path, &st)) {
            if (!atomic_exchange(&failed, 1))
                printf("linux_path_race: FAILED round %d %s: %s\n", round, path, strerror(errno));
        }
    }
    return 0;
}

static void *use(void *arg) {
    int id = (int)(long)arg;
    char folder[200], path[240];
    struct stat st;
    for (int round = 0; round < LATE_ROUNDS; round++) {
        snprintf(folder, sizeof folder, "%s/late%d", base, round);
        snprintf(path, sizeof path, "%s/%d", folder, id);
        pthread_barrier_wait(&start);
        if (!id) {
            for (volatile int i = 0; i < round % 50 * 400; i++) {}
            if (mkdir(folder, 0755)) {
                perror("linux_path_race: FAILED late folder");
                failed = 1;
            }
        } else {
            int result;
            while ((result = mkdir(path, 0755)) && errno == ENOENT && !failed);
            if ((result || stat(path, &st) || stat(folder, &st)) && !atomic_exchange(&failed, 1))
                printf("linux_path_race: FAILED late round %d %s: %s\n", round, path, strerror(errno));
        }
        pthread_barrier_wait(&start);
        if (id) rmdir(path);
        pthread_barrier_wait(&start);
        if (!id) rmdir(folder);
    }
    return 0;
}

int main(int argc, char **argv) {
    pthread_t threads[THREADS];
    char path[200];
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc != 2 || (mkdir(argv[1], 0755) && errno != EEXIST)) return perror("folder"), 2;
    base = argv[1];
    pthread_barrier_init(&start, 0, THREADS);
    for (long i = 0; i < THREADS; i++) pthread_create(&threads[i], 0, work, (void *)i);
    for (int i = 0; i < THREADS; i++) pthread_join(threads[i], 0);
    for (int round = 0; round < ROUNDS; round++) {
        for (int i = 0; i < THREADS; i++) {
            snprintf(path, sizeof path, "%s/%d/nm/@t%d/node%d", base, round, i % 2, i);
            rmdir(path);
        }
        for (int i = 0; i < 2; i++) {
            snprintf(path, sizeof path, "%s/%d/nm/@t%d", base, round, i);
            rmdir(path);
        }
        snprintf(path, sizeof path, "%s/%d/nm", base, round);
        rmdir(path);
        snprintf(path, sizeof path, "%s/%d", base, round);
        rmdir(path);
    }
    for (long i = 0; i < THREADS; i++) pthread_create(&threads[i], 0, use, (void *)i);
    for (int i = 0; i < THREADS; i++) pthread_join(threads[i], 0);
    if (rmdir(base)) {
        perror("linux_path_race: FAILED leftovers");
        return 1;
    }
    if (!failed) puts("linux_path_race: PASS");
    return failed;
}
