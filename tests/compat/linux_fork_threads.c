/* Threads write to memory while another thread forks. After each fork the
 * first write to a page copies it. No such write may end the program. */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { THREADS = 6, PAGES = 512, WORDS = 512 };
static _Atomic unsigned long (*page)[WORDS];
static unsigned long added[THREADS];
static atomic_int stop;

#define CHECK(c) do { if (!(c)) { \
    printf("linux_fork_threads: FAIL line %d: %s (%s)\n", __LINE__, #c, strerror(errno)); \
    fflush(stdout); _exit(1); } } while (0)

static void fault(int sig, siginfo_t *info, void *context) {
    char text[120];
    (void)context;
    int n = snprintf(text, sizeof text, "linux_fork_threads: FAIL signal %d code %d at %p (page %ld)\n",
                     sig, info->si_code, info->si_addr, ((char *)info->si_addr - (char *)page) / 4096);
    if (write(1, text, n)) {}
    _exit(1);
}

/* All threads use the same pages, so that their first writes collide. */
static void *writer(void *arg) {
    long id = (long)arg;
    while (!atomic_load(&stop))
        for (int i = 0; i < PAGES && !atomic_load(&stop); i++, added[id]++)
            atomic_fetch_add(&page[i][id * 8], 1);
    return NULL;
}

/* Changes the mappings and the protection next to the shared pages. */
static void *mapper(void *arg) {
    (void)arg;
    while (!atomic_load(&stop)) {
        char *p = mmap(NULL, 1 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        CHECK(p != MAP_FAILED);
        for (int i = 0; i < 1 << 20; i += 4096)
            p[i] = i >> 12;
        CHECK(mprotect(p, 1 << 19, PROT_READ) == 0 && mprotect(p, 1 << 19, PROT_READ | PROT_WRITE) == 0);
        for (int i = 0; i < 1 << 20; i += 4096)
            CHECK(p[i]++ == (char)(i >> 12));
        CHECK(munmap(p, 1 << 20) == 0);
    }
    return NULL;
}

int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 5;
    struct sigaction action = {.sa_sigaction = fault, .sa_flags = SA_SIGINFO};
    sigaction(SIGSEGV, &action, NULL);
    sigaction(SIGBUS, &action, NULL);
    page = mmap(NULL, PAGES * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(page != MAP_FAILED);
    pthread_t thread[THREADS + 1];
    for (long i = 0; i < THREADS; i++)
        CHECK(pthread_create(&thread[i], NULL, writer, (void *)i) == 0);
    CHECK(pthread_create(&thread[THREADS], NULL, mapper, NULL) == 0);
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    int forks = 0;
    do {
        pid_t child[3];
        for (int i = 0; i < 3; i++, forks++) {
            CHECK((child[i] = fork()) >= 0);
            if (!child[i]) {
                /* The copy must not change while the parent keeps writing. */
                unsigned long sum = 0, again = 0;
                for (int j = i; j < PAGES; j += 3) sum += page[j][0];
                if (i == 1) usleep(2000);
                for (int j = i; j < PAGES; j += 3) again += page[j][0];
                _exit(sum != again);
            }
        }
        for (int i = 0; i < 3; i++) {
            int status = -1;
            CHECK(waitpid(child[i], &status, 0) == child[i]);
            if (status) {
                printf("linux_fork_threads: FAIL child status %#x\n", status);
                return 1;
            }
        }
        clock_gettime(CLOCK_MONOTONIC, &now);
    } while (now.tv_sec - start.tv_sec + (now.tv_nsec - start.tv_nsec) / 1e9 < seconds);
    atomic_store(&stop, 1);
    for (int i = 0; i <= THREADS; i++)
        CHECK(pthread_join(thread[i], NULL) == 0);
    for (int id = 0; id < THREADS; id++) {
        unsigned long sum = 0;
        for (int i = 0; i < PAGES; i++) sum += page[i][id * 8];
        if (sum != added[id]) {
            printf("linux_fork_threads: FAIL thread %d lost writes: %lu of %lu\n", id, added[id] - sum, added[id]);
            return 1;
        }
    }
    printf("linux_fork_threads: %d forks\nlinux_fork_threads: PASS\n", forks);
    return 0;
}
