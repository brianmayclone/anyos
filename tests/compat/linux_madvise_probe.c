// SPDX-License-Identifier: MIT
// Accept unsupported WIPEONFORK only when it is explicitly rejected.
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <sys/syscall.h>
#include <unistd.h>

static int inherited(volatile unsigned char *p) {
    pid_t pid = fork();
    if (!pid) _exit(p[0]);
    int status;
    if (pid < 0 || waitpid(pid, &status, 0) != pid || !WIFEXITED(status)) return -1;
    return WEXITSTATUS(status);
}

int main(void) {
    volatile unsigned char *p = mmap(NULL, 4096, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) return 2;
    p[0] = 77;
    int bad = madvise((void *)p, 4096, -1);
    int bad_errno = bad < 0 ? errno : 0;
    int wipe = madvise((void *)p, 4096, MADV_WIPEONFORK);
    int wipe_errno = wipe < 0 ? errno : 0;
    int child = inherited(p);
    printf("advice invalid=%d/%d wipe=%d/%d child=%d parent=%d\n",
           bad,bad_errno,wipe,wipe_errno,child,p[0]);
    int keep = madvise((void *)p, 4096, MADV_KEEPONFORK);
    int keep_errno = keep < 0 ? errno : 0;
    int restored = inherited(p);
    int unknown = madvise((void *)p, 4096, 7);
    int unknown_errno = unknown < 0 ? errno : 0;
    // The third argument has type int even in the 64-bit syscall ABI.
    long normal = syscall(SYS_madvise, p, 4096, (1ULL << 32) | MADV_NORMAL);
    int normal_errno = normal < 0 ? errno : 0;
    printf("advice keep=%d/%d child=%d unknown=%d/%d normal=%ld/%d\n",
           keep,keep_errno,restored,unknown,unknown_errno,normal,normal_errno);
    if (bad != -1 || bad_errno != EINVAL || p[0] != 77) return 1;
    if (wipe ? (wipe_errno != EINVAL || child != 77) : child != 0) return 1;
    if (keep != wipe || keep_errno != wipe_errno || restored != 77) return 1;
    if (unknown != -1 || unknown_errno != EINVAL || normal != 0) return 1;
    puts("ADVICE_PROBE_OK");
    return 0;
}
