// A Darwin program may ask for less stack than the AArch64 Linux host permits.
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <stdio.h>

static void *measure(void *arg) {
    *(size_t *)arg = pthread_get_stacksize_np(pthread_self());
    return NULL;
}

int main(void) {
    pthread_attr_t attr;
    if (pthread_attr_init(&attr)) return 1;
    if (pthread_attr_setstacksize(&attr, PTHREAD_STACK_MIN - 1) != EINVAL) return 2;
    if (pthread_attr_setstacksize(&attr, PTHREAD_STACK_MIN)) return 3;
    // The Node.js inspector watchdog requests 32 KiB.
    const size_t requested = 32 * 1024;
    if (pthread_attr_setstacksize(&attr, requested)) return 4;
    size_t size = 0;
    if (pthread_attr_getstacksize(&attr, &size) || size < requested) return 5;
    size_t measured = 0;
    pthread_t thread;
    if (pthread_create(&thread, &attr, measure, &measured)) return 6;
    if (pthread_join(thread, NULL) || measured < requested) return 7;
    if (pthread_attr_setstacksize(&attr, 1 << 20)) return 8;
    if (pthread_attr_getstacksize(&attr, &size) || size != 1 << 20) return 9;
    if (pthread_attr_destroy(&attr)) return 10;
    puts("MXE ARM64 stack sizes OK");
    return 0;
}
