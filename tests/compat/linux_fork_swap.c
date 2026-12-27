// A thread gets pages back from the swap file through system calls while
// another one forks. The child must see the content of every page.
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_fork_swap: FAILED line %d\n", __LINE__); return 1; } } while (0)
enum { PAGES = 2048, SIZE = 4096 };
static unsigned char *memory;
static int zero;
static atomic_int started;

static void *toucher(void *arg) {
    started = 1;
    // The kernel writes one byte, so the kernel takes the page fault.
    for (int i = 0; i < PAGES; i++)
        if (read(zero, memory + i * (size_t)SIZE, 1) != 1) return (void *)1;
    return arg;
}

static size_t swapped_out(void) {
    char line[128];
    size_t kb = 0;
    FILE *f = fopen("/proc/self/status", "r");
    while (f && fgets(line, sizeof line, f)) sscanf(line, "VmSwap: %zu", &kb);
    if (f) fclose(f);
    return kb;
}

int main(int argc, char **argv) {
    int rounds = argc > 1 ? atoi(argv[1]) : 40, lost = 0;
    size_t most = 0;
    zero = open("/dev/zero", O_RDONLY);
    memory = mmap(NULL, PAGES * (size_t)SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(zero >= 0 && memory != MAP_FAILED);
    for (int round = 0; round < rounds; round++) {
        pthread_t thread;
        void *failed;
        int status;
        for (int i = 0; i < PAGES; i++) memset(memory + i * (size_t)SIZE, 1 + (i + round) % 250, SIZE);
        madvise(memory, PAGES * (size_t)SIZE, MADV_PAGEOUT);
        size_t out = swapped_out();
        if (out > most) most = out;
        started = 0;
        CHECK(!pthread_create(&thread, NULL, toucher, NULL));
        while (!started) {}
        usleep(rand() % 3000);
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) {
            int wrong = 0;
            for (int i = 0; i < PAGES; i++) wrong += memory[i * (size_t)SIZE + 100] != 1 + (i + round) % 250;
            _exit(wrong > 200 ? 200 : wrong);
        }
        CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status));
        lost += WEXITSTATUS(status);
        CHECK(!pthread_join(thread, &failed) && !failed);
        for (int i = 0; i < PAGES; i++) CHECK(memory[i * (size_t)SIZE + 100] == 1 + (i + round) % 250);
    }
    printf("linux_fork_swap: %zu KiB swapped out, %d pages lost\n", most, lost);
    CHECK(!lost);
    puts("linux_fork_swap: PASS");
    return 0;
}
