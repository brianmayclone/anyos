// Race Linux exit_group with a sibling doing syscalls and faulting in new
// pages. Run under LXE on multiple CPUs and check both wait status and the
// kernel exception log. Each child has its own mapping and pthread group.
#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/futex.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static _Atomic unsigned ready;
static volatile unsigned char *region;

static void *fault_pages(void *unused) {
    (void)unused;
    atomic_store_explicit(&ready, 1, memory_order_release);
    for (unsigned i = 0; i < 256; ++i) {
        syscall(SYS_prctl, 15, "exit-worker", 0, 0, 0);
        region[i * 4096] = (unsigned char)i;
    }
    return NULL;
}

enum operation { COMPUTE, PIPE, FUTEX, SLEEP, WRITE, EXEC };
static int fds[2], file_fd;
static unsigned futex_word;
static unsigned char payload[256 * 1024];

static void *exit_worker(void *arg) {
    while (!atomic_load_explicit(&ready, memory_order_acquire))
        sched_yield();
    usleep(5000);
    syscall(SYS_exit_group, 70 + (int)(intptr_t)arg);
    return NULL;
}

static void *read_pipe(void *unused) {
    (void)unused;
    atomic_store_explicit(&ready, 1, memory_order_release);
    char ch;
    if (read(fds[0], &ch, 1) != 0)
        _exit(21);
    return NULL;
}

// The worker ends the process while the group leader is in a user loop,
// an interruptible wait or a kernel operation with a borrowed I/O buffer.
// In the last case the leader replaces its image with a blocked sibling.
static void exercise(enum operation op, const char *path) {
    pthread_t t;
    if (pipe(fds) != 0)
        _exit(10);
    if (op == EXEC) {
        if (pthread_create(&t, NULL, read_pipe, NULL) != 0)
            _exit(11);
        while (!atomic_load_explicit(&ready, memory_order_acquire))
            sched_yield();
        usleep(5000);
        execl(path, path, "replaced", (char *)NULL);
        _exit(12);
    }
    if (pthread_create(&t, NULL, exit_worker, (void *)(intptr_t)op) != 0)
        _exit(13);
    atomic_store_explicit(&ready, 1, memory_order_release);
    char ch;
    switch (op) {
    case COMPUTE:
        for (;;) __asm__ volatile ("pause");
    case PIPE:
        if (read(fds[0], &ch, 1) != 0)
            _exit(22);
        break;
    case FUTEX:
        syscall(SYS_futex, &futex_word, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0);
        break;
    case SLEEP:
        sleep(30);
        break;
    case WRITE:
        for (;;) {
            if (pwrite(file_fd, payload, sizeof(payload), 0) != sizeof(payload) || fsync(file_fd))
                _exit(14);
        }
    case EXEC:
        break;
    }
    _exit(15);
}

static int extra(const char *path) {
    char tmp[] = "/tmp/lxe-exitgroup-XXXXXX";
    file_fd = mkstemp(tmp);
    if (file_fd < 0)
        return 16;
    memset(payload, 0x7d, sizeof(payload));
    for (int op = COMPUTE; op <= EXEC; ++op) {
        pid_t child = fork();
        if (child < 0)
            return 17;
        if (!child)
            exercise(op, path);
        int status = 0;
        if (waitpid(child, &status, 0) != child || !WIFEXITED(status) ||
            WEXITSTATUS(status) != 70 + op) {
            fprintf(stderr, "exit extra failed op=%d status=%x\n", op, status);
            return 18;
        }
        // A stranded VFS or writeback guard prevents this from completing.
        if (pwrite(file_fd, payload, sizeof(payload), 0) != sizeof(payload) || fsync(file_fd))
            return 19;
    }
    if (close(file_fd) || unlink(tmp))
        return 20;
    puts("EXIT_GROUP_EXTRA_OK");
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "replaced"))
        return 70 + EXEC;
    if (argc > 1 && !strcmp(argv[1], "extra"))
        return extra(argv[0]);
    // A negative libc exit code must reach waitpid as an eight-bit
    // status, even though anyOS uses UINT32_MAX to signal wait failure.
    pid_t negative = fork();
    if (negative == 0)
        _exit(-1);
    int negative_status;
    if (negative < 0 || waitpid(negative, &negative_status, 0) != negative ||
        !WIFEXITED(negative_status) || WEXITSTATUS(negative_status) != 255)
        return 6;
    for (int i = 0; i < 64; ++i) {
        pid_t child = fork();
        if (child < 0)
            return 1;
        if (child == 0) {
            // LXE reserves large private mappings and faults them in on first access.
            region = mmap(NULL, 32 * 1024 * 1024, PROT_READ | PROT_WRITE,
                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
            if (region == MAP_FAILED)
                _exit(2);
            pthread_t t;
            if (pthread_create(&t, NULL, fault_pages, NULL) != 0)
                _exit(3);
            while (!atomic_load_explicit(&ready, memory_order_acquire))
                sched_yield();
            syscall(SYS_exit_group, 40 + i);
            _exit(4);
        }
        int status = 0;
        if (waitpid(child, &status, 0) != child || !WIFEXITED(status) ||
            WEXITSTATUS(status) != 40 + i) {
            fprintf(stderr, "exit_group failed at %d, status=%x\n", i, status);
            return 5;
        }
    }
    puts("EXIT_GROUP_OK rounds=64");
    return 0;
}
