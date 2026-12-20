// cc -O2 -static linux_clone_detached.c -o checkdetached
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <linux/sched.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <unistd.h>

static _Alignas(16) char stack[65536];
static atomic_int ran;

static int child(void *unused) {
    (void)unused;
    atomic_store(&ran, 1);
    return 0;
}

int main(void) {
    // Match the legacy musl thread flags. The child uses no libc or TLS.
    int tid = -1;
    int flags = CLONE_VM | CLONE_FS | CLONE_FILES | CLONE_SIGHAND |
                CLONE_THREAD | CLONE_SYSVSEM | CLONE_SETTLS | CLONE_PARENT_SETTID |
                CLONE_CHILD_CLEARTID | CLONE_DETACHED;
    int result = clone(child, stack + sizeof(stack), flags, NULL,
                       &tid, __builtin_thread_pointer(), &tid);
    if (result < 0) {
        perror("legacy clone");
        return 1;
    }
    for (int i = 0; i < 2000 && __atomic_load_n(&tid, __ATOMIC_ACQUIRE); i++)
        usleep(1000);
    assert(atomic_load(&ran) && __atomic_load_n(&tid, __ATOMIC_ACQUIRE) == 0);

    struct clone_args args = { .flags = CLONE_DETACHED };
    long pid = syscall(SYS_clone3, &args, sizeof(args));
    if (pid == 0) _exit(1);
    assert(pid == -1 && errno == EINVAL);
    puts("legacy clone and clone3 detached checks passed");
    return 0;
}
