/* The child of a fork sees the writes of each other thread up to one moment:
 * never a later write without the earlier ones. The C library repairs its
 * list of threads in the child and relies on this order. */
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { PAGES = 64, SPREAD = 2 << 20, WRITERS = 3 };
/* Each page lies in another page table. */
static char *area[WRITERS];
static _Atomic(unsigned *) fresh[WRITERS];
static _Atomic unsigned *slot(int id, int i) { return (void *)(area[id] + (size_t)i * SPREAD); }

/* One writer goes up, one goes down, one jumps. */
static int order(int id, int i) { return id == 0 ? i : id == 1 ? PAGES - 1 - i : i * 37 % PAGES; }

static void *run(void *arg) {
    int id = (int)(long)arg;
    for (unsigned n = 1;; n++) {
        for (int i = 0; i < PAGES; i++) atomic_store_explicit(slot(id, order(id, i)), n, memory_order_release);
        /* A new page: first its content, then the pointer to it. */
        unsigned *page = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (page == MAP_FAILED) continue;
        *page = 0x600d;
        unsigned *old = atomic_exchange(&fresh[id], page);
        if (old) munmap(old, 4096);
    }
    return NULL;
}

static int broken(void) {
    for (int id = 0; id < WRITERS; id++) {
        unsigned first = *slot(id, order(id, 0)), last = first;
        for (int i = 1; i < PAGES; i++) {
            unsigned now = *slot(id, order(id, i));
            if (now > last || first - now > 1) return 1;
            last = now;
        }
        unsigned *page = fresh[id];
        if (page && *page != 0x600d) return 2;
    }
    return 0;
}

int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 4;
    pthread_t thread;
    for (long i = 0; i < WRITERS; i++) {
        area[i] = mmap(NULL, (size_t)PAGES * SPREAD, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
        if (area[i] == MAP_FAILED) return 1;
        for (int p = 0; p < PAGES; p++) *slot(i, p) = 0;
    }
    for (long i = 0; i < WRITERS; i++)
        if (pthread_create(&thread, NULL, run, (void *)i)) return 1;
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    unsigned forks = 0, order_lost = 0, page_lost = 0, other = 0;
    do {
        int status;
        pid_t child = fork();
        if (!child) _exit(broken());
        if (child < 0 || waitpid(child, &status, 0) != child) return 1;
        forks++;
        if (status == 1 << 8) order_lost++;
        else if (status == 2 << 8) page_lost++;
        else if (status) other++;
        usleep(200);
        clock_gettime(CLOCK_MONOTONIC, &now);
    } while (now.tv_sec - start.tv_sec + (now.tv_nsec - start.tv_nsec) / 1e9 < seconds);
    printf("linux_fork_snapshot: %u forks, order lost %u, new page lost %u, other %u\nlinux_fork_snapshot: %s\n", forks,
           order_lost, page_lost, other, order_lost + page_lost + other ? "FAIL" : "PASS");
    fflush(stdout);
    _exit(order_lost + page_lost + other != 0);
}
