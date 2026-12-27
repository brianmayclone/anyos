/* Clang emits Darwin TLV descriptors for both initialized and zero-fill data. */
#include <pthread.h>

static _Thread_local volatile int initialized = 17;
static _Thread_local volatile int zero;

// Only the guest launcher passes a second argument. Linux has no MXTP.
static unsigned long main_block;

static unsigned long thread_block(void) {
    unsigned long p;
    __asm__ volatile ("mrs %0, TPIDRRO_EL0" : "=r"(p));
    return p;
}

static void *worker(void *token) {
    unsigned long block = thread_block();
    if (main_block && (!block || block == main_block))
        return 0;
    if (initialized != 17 || zero != 0)
        return 0;
    initialized = 23;
    zero = 19;
    return initialized + zero == 42 ? token : 0;
}

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        main_block = thread_block();
        if (!main_block) return 56;
    }
    pthread_t thread;
    int token;
    void *result = 0;
    if (initialized != 17 || zero != 0)
        return 51;
    initialized = 11;
    zero = 31;
    if (pthread_create(&thread, 0, worker, &token))
        return 52;
    if (pthread_join(thread, &result))
        return 53;
    if (result != &token)
        return 54;
    if (main_block && thread_block() != main_block) return 57;
    return initialized == 11 && zero == 31 ? 42 : 55;
}
