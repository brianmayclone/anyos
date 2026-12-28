/* posix_spawn of musl leaves whatever it finds in the arguments of clone that
 * its flags do not use. The kernel must not look at them, or no program that
 * is linked with musl can start another one. */
#define _GNU_SOURCE
#include <errno.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static _Alignas(16) char stack[65536];

static int child(void *name) {
    execl("/proc/self/exe", name, "child", NULL);
    return 9;
}

int main(int argc, char **argv) {
    if (argc > 1) return 7;
    void *junk[] = { NULL, (void *)1, stack, (void *)~0ul };
    for (int i = 0; i < 4; i++) {
        int status = 0;
        int pid = clone(child, stack + sizeof stack, CLONE_VM | CLONE_VFORK | SIGCHLD, argv[0], junk[i], junk[i], junk[i]);
        if (pid < 0 || waitpid(pid, &status, 0) != pid || !WIFEXITED(status) || WEXITSTATUS(status) != 7) {
            printf("linux_spawn_registers: FAIL %d: pid %d, %s, status %#x\n", i, pid, strerror(errno), status);
            return 1;
        }
    }
    puts("linux_spawn_registers: PASS");
    return 0;
}
