/* SPDX-License-Identifier: MIT
 * A program with hundreds of threads, like a large IDE. The native tools and
 * services have to work next to it.
 * Build: cc -static -O2 -pthread linux_many_threads.c -o linux_many_threads
 */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static int seconds;

static void *worker(void *unused) {
    sleep(seconds);
    return unused;
}

int main(int argc, char **argv) {
    // The kernel stacks share the kernel heap, about 530 fit at present.
    enum { COUNT = 500 };
    static pthread_t threads[COUNT];
    pthread_attr_t attr;
    seconds = argc > 1 ? atoi(argv[1]) : 1;
    pthread_attr_init(&attr);
    pthread_attr_setstacksize(&attr, 64 << 10);
    for (int i = 0; i < COUNT; i++)
        if (pthread_create(&threads[i], &attr, worker, 0)) { printf("linux_many_threads: FAIL thread %d\n", i); return 1; }
    puts("linux_many_threads: running");
    for (int i = 0; i < COUNT; i++)
        if (pthread_join(threads[i], 0)) { puts("linux_many_threads: FAIL join"); return 1; }
    puts("linux_many_threads: PASS");
    return 0;
}
