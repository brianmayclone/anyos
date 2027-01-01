// SPDX-License-Identifier: MIT
// A test-only libGL.so.1. The session parent must enforce its own deadline.
// Build with cc -fPIC -shared linux_zink_stall.c -o libGL.so.1
#include <signal.h>
#include <unistd.h>

__attribute__((constructor))
static void stuck(void) {
    signal(SIGALRM, SIG_IGN);
    write(2, "PROBE_STUCK\n", 12);
    for (;;) pause();
}
