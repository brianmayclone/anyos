/* The child of a fork sees the writes of each other thread up to one moment:
 * never a later write without the earlier ones. The C library repairs its
 * list of threads in the child and relies on this order.
 * linux_fork_snapshot SECONDS MB: another program leaves only so much memory
 * free, less than all children need together. They end one after the other,
 * so the memory of the ended ones has to be enough (#2447). */
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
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

static long free_mb(void) {
    char text[512] = "";
    FILE *f = fopen("/proc/meminfo", "r");
    size_t n = f ? fread(text, 1, sizeof text - 1, f) : 0;
    if (f) fclose(f);
    char *at = n ? strstr(text, "MemFree:") : NULL;
    return at ? atol(at + 8) >> 10 : -1;
}

/* Fill the memory in another process, so that no child shares it. The byte
 * comes only if the memory is really short, else the parent sees the end. */
static pid_t fill(long left) {
    int ready[2];
    if (pipe(ready)) return -1;
    pid_t filler = fork();
    if (!filler) {
        long now;
        close(ready[0]);
        while ((now = free_mb()) > left) {
            char *block = mmap(NULL, 1 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
            if (block == MAP_FAILED) _exit(1);
            memset(block, 1, 1 << 20);
        }
        if (now >= 0 && write(ready[1], "", 1) == 1) pause();
        _exit(1);
    }
    close(ready[1]);
    char byte;
    int short_now = filler > 0 && read(ready[0], &byte, 1) == 1;
    close(ready[0]);
    if (filler > 0 && !short_now) {
        kill(filler, SIGKILL);
        waitpid(filler, NULL, 0);
        return -1;
    }
    return filler;
}

int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 4;
    pthread_t thread;
    pid_t filler = argc > 2 ? fill(atol(argv[2])) : 0;
    if (filler < 0) {
        printf("linux_fork_snapshot: could not fill the memory\nlinux_fork_snapshot: FAIL\n");
        return 1;
    }
    if (filler) {
        printf("%ld MB free\n", free_mb());
        fflush(stdout);
    }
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
    if (filler) kill(filler, SIGKILL);
    printf("linux_fork_snapshot: %u forks, order lost %u, new page lost %u, other %u\nlinux_fork_snapshot: %s\n", forks,
           order_lost, page_lost, other, order_lost + page_lost + other ? "FAIL" : "PASS");
    fflush(stdout);
    _exit(order_lost + page_lost + other != 0);
}
