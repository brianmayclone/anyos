// ARM64: programs may keep a mark in the top byte of an address, as the
// allocator of Android does. The processor ignores it. System calls refuse
// marked addresses, because PR_SET_TAGGED_ADDR_CTRL is not supported.
//   gcc -static -O2 -o marks linux_marked_address.c && lxe run /opt/marks
#define _GNU_SOURCE
#include <errno.h>
#include <linux/futex.h>
#include <setjmp.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define MARKED(p, mark) ((volatile int *)((uintptr_t)(p) | (uint64_t)(mark) << 56))
#define CHECK(ok) do { if (!(ok)) { printf("line %d: %s, errno %d\n", __LINE__, #ok, errno); return 1; } } while (0)

// Refused calls must leave the page as it is, however they fail.
static int refused(char *page) {
    void *marked = (void *)MARKED(page, 0x02);
    CHECK(munmap(marked, 4096) == -1);
    CHECK(mprotect(marked, 4096, PROT_NONE) == -1);
    CHECK(mremap(marked, 4096, 8192, MREMAP_MAYMOVE) == MAP_FAILED);
    CHECK(mmap(marked, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == MAP_FAILED);
    CHECK(mlock(marked, 4096) == -1);
    madvise(marked, 4096, MADV_DONTNEED);
    CHECK(syscall(SYS_futex, marked, FUTEX_WAIT_PRIVATE, 42, NULL, NULL, 0) == -1 && errno == EFAULT);
    CHECK(syscall(SYS_futex, marked, FUTEX_WAIT, 42, NULL, NULL, 0) == -1 && errno == EFAULT);
    CHECK(syscall(SYS_futex, marked, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0) <= 0);
    CHECK(*(int *)page == 42 && ++*(int *)page == 43 && --*(int *)page == 42);
    return 0;
}

static sigjmp_buf back;
static void *volatile seen;

static void fault(int sig, siginfo_t *info, void *context) {
    (void)sig, (void)context;
    seen = info->si_addr;
    siglongjmp(back, 1);
}

int main(void) {
    struct sigaction action = {.sa_sigaction = fault, .sa_flags = SA_SIGINFO};
    CHECK(!sigaction(SIGSEGV, &action, NULL));
    // The first access to a new page comes with a mark.
    char *page = mmap(NULL, 3 * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(page != MAP_FAILED);
    *MARKED(page, 0x02) = 41;
    CHECK(++*MARKED(page, 0xb4) == 42 && *MARKED(page, 0xff) == 42 && *(int *)page == 42);
    // Also a private copy after fork.
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) {
        *MARKED(page, 0x7f) = 7;
        _exit(*(int *)page == 7 ? 0 : 1);
    }
    int status;
    CHECK(wait(&status) == child && !status && *(int *)page == 42);
    // A handler gets the address without the mark.
    CHECK(!mprotect(page + 4096, 4096, PROT_NONE) && !munmap(page + 8192, 4096));
    for (int i = 1; i <= 2; i++) {
        seen = NULL;
        if (!sigsetjmp(back, 1)) *MARKED(page + i * 4096 + 8, 0x55) = 1;
        CHECK(seen == page + i * 4096 + 8);
    }
    // Bit 55 still selects the kernel's half.
    seen = NULL;
    if (!sigsetjmp(back, 1)) *(volatile int *)((uintptr_t)page | 0xffff000000000000) = 1;
    CHECK(seen);
    if (prctl(55 /* PR_SET_TAGGED_ADDR_CTRL */, 1, 0, 0, 0)) {
        CHECK(errno == EINVAL);
        int ends[2];
        CHECK(!pipe(ends));
        CHECK(write(ends[1], (void *)MARKED(page, 0x02), 4) == -1 && errno == EFAULT);
        if (refused(page)) return 1;
    }
    puts("LXE_MARKED_ADDRESS_OK");
    return 0;
}
