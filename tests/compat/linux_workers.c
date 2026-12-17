// Keep a browser-sized set of pthreads resident at once. A create/join
// loop with one live worker would miss kernel stack exhaustion.
#define _GNU_SOURCE
#include <limits.h>
#include <linux/futex.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <unistd.h>

enum { WORKERS = 320 };
static _Atomic int release;

static void *job(void *token) {
    while (!atomic_load(&release))
        syscall(SYS_futex, &release, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0);
    return token;
}

int main(void) {
    pthread_t threads[WORKERS];
    char tokens[WORKERS] = {0};
    pthread_attr_t attr;
    if (pthread_attr_init(&attr) || pthread_attr_setstacksize(&attr, 65536))
        return 1;
    int n = 0;
    for (; n < WORKERS; ++n) {
        int err = pthread_create(&threads[n], &attr, job, &tokens[n]);
        if (err) {
            fprintf(stderr, "pthread_create failed at worker %d with error %d\n", n, err);
            break;
        }
    }
    pthread_attr_destroy(&attr);
    atomic_store(&release, 1);
    syscall(SYS_futex, &release, FUTEX_WAKE_PRIVATE, INT_MAX, NULL, NULL, 0);
    for (int j = 0; j < n; ++j) {
        void *ret = NULL;
        if (pthread_join(threads[j], &ret) || ret != &tokens[j])
            return 2;
    }
    if (n != WORKERS)
        return 3;
    puts("LXE_WORKERS_OK");
    return 0;
}
