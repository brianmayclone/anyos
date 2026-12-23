// A page moved over another one with MREMAP_FIXED replaces it in one step:
// threads that read the target see the old or the new content, never zeros.
#define _GNU_SOURCE
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("FAILED line %d\n", __LINE__); return 1; } } while (0)

static volatile unsigned char *target;
static atomic_int stop, torn;

static void *reader(void *arg) {
    size_t at = (size_t)arg;
    while (!stop)
        if (target[at] == 0) torn++;
    return NULL;
}

static unsigned char *page(int value) {
    unsigned char *p = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) return NULL;
    memset(p, value, 4096);
    return mprotect(p, 4096, PROT_READ) ? NULL : p;
}

int main(void) {
    pthread_t threads[3];
    target = page(1);
    CHECK(target);
    for (size_t i = 0; i < 3; i++) CHECK(!pthread_create(&threads[i], NULL, reader, (void *)(i * 1365)));
    for (int i = 0; i < 6000; i++) {
        int value = i % 250 + 2;
        unsigned char *p = page(value);
        CHECK(p);
        // From here on both pages are shared with a child for a while.
        if (i % 1000 == 500) {
            pid_t child = fork();
            CHECK(child >= 0);
            if (!child) {
                CHECK(mremap(p, 4096, 4096, MREMAP_MAYMOVE | MREMAP_FIXED, (void *)target) == target);
                _exit(target[0] == value && target[4095] == value ? 0 : 1);
            }
            int status;
            CHECK(p[0] == value && waitpid(child, &status, 0) == child && status == 0);
            CHECK(p[0] == value);
        }
        CHECK(mremap(p, 4096, 4096, MREMAP_MAYMOVE | MREMAP_FIXED, (void *)target) == target);
        CHECK(target[0] == value && target[4095] == value);
        unsigned char in_use;
        CHECK(mincore(p, 4096, &in_use) == -1);
    }
    stop = 1;
    for (int i = 0; i < 3; i++) pthread_join(threads[i], NULL);
    printf("%d empty reads\n", torn);
    CHECK(!torn);
    // The new page keeps its protection and can be opened again.
    CHECK(!mprotect((void *)target, 4096, PROT_READ | PROT_WRITE));
    target[7] = 9;
    CHECK(target[7] == 9 && target[8] == target[9]);
    puts("MREMAP SWAP PASS");
    return 0;
}
