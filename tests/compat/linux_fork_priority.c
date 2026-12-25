/* A thread of low priority forks while threads of higher priority change
 * memory. They wait for the fork and must not keep it from ending. */
#define _GNU_SOURCE
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { FORKS = 40, HEAP = 64 << 20 };
static atomic_int stop, forks;

static void *busy(void *unused)
{
    while (!atomic_load(&stop)) {
        char *p = mmap(0, 16 * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (p == MAP_FAILED) { puts("BAD mmap"); exit(1); }
        for (int i = 0; i < 16; i++) p[i * 4096] = 1;
        munmap(p, 16 * 4096);
    }
    return unused;
}

static void *forker(void *unused)
{
    if (setpriority(PRIO_PROCESS, syscall(SYS_gettid), 10)) { puts("BAD setpriority"); exit(1); }
    for (int i = 0; i < FORKS; i++) {
        pid_t child = fork();
        if (child == 0) _exit(0);
        int status;
        if (child < 0 || waitpid(child, &status, 0) != child || status) { puts("BAD fork"); exit(1); }
        atomic_fetch_add(&forks, 1);
    }
    atomic_store(&stop, 1);
    return unused;
}

int main(void)
{
    char *heap = malloc(HEAP);
    for (int i = 0; i < HEAP; i += 4096) heap[i] = 1;
    int count = 3 * (int)sysconf(_SC_NPROCESSORS_ONLN);
    pthread_t thread;
    for (int i = 0; i < count; i++)
        if (pthread_create(&thread, 0, busy, 0)) { puts("BAD thread"); return 1; }
    if (pthread_create(&thread, 0, forker, 0)) { puts("BAD thread"); return 1; }
    for (int i = 0; i < 600 && !atomic_load(&stop); i++) nanosleep(&(struct timespec){0, 100000000}, 0);
    printf("%s forks=%d of %d, busy threads=%d\n", atomic_load(&stop) ? "PASS" : "BAD hangs", atomic_load(&forks), FORKS, count);
    fflush(stdout);
    _exit(!atomic_load(&stop));
}
