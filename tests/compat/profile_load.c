/* Work with a known distribution for the profiler: three quarters of the time
 * in hot(), one quarter in warm(), 500 ms of waiting, 20000 writes. */
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

static volatile unsigned long sink;

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

__attribute__((noinline)) static void spin(double seconds) {
    double end = now() + seconds;
    while (now() < end)
        for (int i = 0; i < 100000; i++) sink += i;
}

__attribute__((noinline)) static void hot(void) { spin(0.075); sink++; }
__attribute__((noinline)) static void warm(void) { spin(0.025); sink++; }

static void *work(void *arg) {
    for (int i = 0; i < 20; i++) { hot(); warm(); }
    return arg;
}

int main(void) {
    pthread_t other;
    struct timespec pause = { 0, 500000000 };
    char *memory;
    int null = open("/dev/null", O_WRONLY);
    pthread_create(&other, NULL, work, NULL);
    work(NULL);
    pthread_join(other, NULL);
    nanosleep(&pause, NULL);
    memory = malloc(64 << 20);
    for (long i = 0; i < 64 << 20; i += 4096) memory[i] = 1;
    for (int i = 0; i < 20000; i++) if (write(null, "x", 1) != 1) return 1;
    printf("profile_load: done %lu\n", sink & 1);
    return 0;
}
