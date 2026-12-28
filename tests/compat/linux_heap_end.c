/* SPDX-License-Identifier: MIT
 * All threads of a program share the end of its heap (brk). A thread that
 * starts while another one moves it has to see the new end, or it would hand
 * out memory that is in use already.
 * Build: cc -static -O2 -pthread linux_heap_end.c -o linux_heap_end
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

/* A kernel that logs every call is slow, so the time ends the test as well. */
enum { STARTERS = 4, EACH = 1500, SECONDS = 8 };

/* Held for each call, so the threads agree about the end that has to be there. */
static pthread_mutex_t heap = PTHREAD_MUTEX_INITIALIZER;
static long end;
static atomic_int wrong, failed, done, seen;
static time_t begin;

static void *look(void *unused) {
    pthread_mutex_lock(&heap);
    if (syscall(SYS_brk, 0) != end) wrong++;
    seen++;
    pthread_mutex_unlock(&heap);
    return unused;
}

static void *grow(void *unused) {
    /* 16 bytes each, at most 64 MiB. It holds the lock nearly always if the
     * kernel logs each call, so without an end the others might wait forever. */
    for (long i = 0; !done && time(0) - begin < SECONDS && i < 4 << 20; i++) {
        pthread_mutex_lock(&heap);
        if (syscall(SYS_brk, end + 16) == end + 16) end += 16;
        else failed++;
        pthread_mutex_unlock(&heap);
    }
    return unused;
}

static void *start(void *unused) {
    for (int i = 0; i < EACH && time(0) - begin < SECONDS; i++) {
        pthread_t thread;
        if (pthread_create(&thread, 0, look, 0)) failed++;
        else pthread_join(thread, 0);
    }
    return unused;
}

int main(void) {
    pthread_t grower, starters[STARTERS];
    begin = time(0);
    end = syscall(SYS_brk, 0);
    pthread_create(&grower, 0, grow, 0);
    for (int i = 0; i < STARTERS; i++) pthread_create(&starters[i], 0, start, 0);
    for (int i = 0; i < STARTERS; i++) pthread_join(starters[i], 0);
    done = 1;
    pthread_join(grower, 0);
    printf("linux_heap_end: %s, %d of %d threads saw an old end, %d calls failed\n",
           wrong || failed || !seen ? "FAIL" : "PASS", wrong, seen, failed);
    return wrong || failed || !seen;
}
