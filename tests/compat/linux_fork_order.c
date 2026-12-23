/* After a fork the first write to a page copies it. A thread that learns of a
 * write must see it, also if it read the page before and another thread made
 * the copy. Heaps and locks break otherwise. */
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { PAGES = 256, READERS = 1, WRITERS = 2, THREADS = READERS + WRITERS };
static _Atomic unsigned (*page)[1024];
/* In shared memory, which a fork leaves writable. */
static struct { _Atomic unsigned round, at[THREADS], written[PAGES]; } *shared;
static atomic_ulong stale;

static void meet(unsigned long step, int id) {
    atomic_store(&shared->at[id], step);
    for (int i = 0; i < THREADS; i++)
        while (atomic_load(&shared->at[i]) < step) {}
}

static void *run(void *arg) {
    int id = (int)(long)arg;
    unsigned long step = 0;
    for (unsigned round = 1;; round++) {
        unsigned now;
        while ((now = atomic_load(&shared->round)) < round) usleep(20);
        if (now == ~0u) return NULL;
        for (int p = 0; p < PAGES; p++) {
            if (id < READERS) (void)atomic_load(&page[p][0]);
            meet(++step, id);
            if (id == READERS) {
                atomic_store(&page[p][0], round);
                atomic_store(&shared->written[p], round);
            } else if (id > READERS) {
                atomic_store(&page[p][id * 16], round);
            } else {
                while (atomic_load(&shared->written[p]) != round) {}
                if (atomic_load(&page[p][0]) != round) atomic_fetch_add(&stale, 1);
            }
            meet(++step, id);
        }
        if (!id) atomic_store(&page[PAGES][0], round);
    }
}

int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 4;
    page = mmap(NULL, (PAGES + 1) * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    shared = mmap(NULL, sizeof *shared, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (page == MAP_FAILED || (void *)shared == MAP_FAILED) return 1;
    for (int p = 0; p <= PAGES; p++) page[p][0] = 0;
    pthread_t thread[THREADS];
    for (long i = 0; i < THREADS; i++)
        if (pthread_create(&thread[i], NULL, run, (void *)i)) return 1;
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    unsigned round = 0;
    do {
        pid_t child = fork();
        if (!child) { pause(); _exit(0); }
        if (child < 0) return 1;
        atomic_store(&shared->round, ++round);
        while (atomic_load(&page[PAGES][0]) != round) usleep(50);
        kill(child, 9);
        if (waitpid(child, NULL, 0) != child) return 1;
        clock_gettime(CLOCK_MONOTONIC, &now);
    } while (now.tv_sec - start.tv_sec + (now.tv_nsec - start.tv_nsec) / 1e9 < seconds);
    atomic_store(&shared->round, ~0u);
    for (int i = 0; i < THREADS; i++) pthread_join(thread[i], NULL);
    printf("linux_fork_order: %u forks, %lu of %lu reads stale\nlinux_fork_order: %s\n", round, stale,
           (unsigned long)round * PAGES, stale ? "FAIL" : "PASS");
    return stale != 0;
}
