// SPDX-License-Identifier: MIT
// Nice values: a program starts with 0, gets back what it has set, and can
// return to 0. su sets again what it reads and refuses to go on if that fails.
// Run as an administrator. cc -O2 -static linux_nice.c -o linux_nice
#include <errno.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_nice: FAIL line %d: %s (errno %d)\n", __LINE__, #x, errno); return 1; } } while (0)

static int is(int which, int who) { errno = 0; int n = getpriority(which, who); return errno ? -100 : n; }

int main(void)
{
    int status;
    CHECK(is(PRIO_PROCESS, 0) == 0 && is(PRIO_PROCESS, getpid()) == 0 && is(PRIO_PGRP, 0) == 0);
    CHECK(!setpriority(PRIO_PROCESS, 0, is(PRIO_PROCESS, 0)) && is(PRIO_PROCESS, 0) == 0);
    CHECK(!setpriority(PRIO_PROCESS, 0, 5) && is(PRIO_PROCESS, 0) == 5);
    errno = 0;
    CHECK(nice(3) == 8 && !errno && is(PRIO_PROCESS, 0) == 8);
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) _exit(is(PRIO_PROCESS, 0));
    CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 8);
    CHECK(!setpriority(PRIO_PROCESS, 0, 100) && is(PRIO_PROCESS, 0) == 19);
    CHECK(!setpriority(PRIO_PROCESS, 0, 0) && is(PRIO_PROCESS, 0) == 0);
    CHECK(getpriority(3, 0) == -1 && errno == EINVAL && setpriority(3, 0, 0) == -1 && errno == EINVAL);
    CHECK(getpriority(PRIO_PROCESS, 0x3fffffff) == -1 && errno == ESRCH);
    puts("linux_nice: PASS");
    return 0;
}
