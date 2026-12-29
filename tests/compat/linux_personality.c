// SPDX-License-Identifier: MIT
// personality(2) as GCL (Maxima) and setarch use it: no random addresses and
// executable memory. Passes on Linux.
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/personality.h>
#include <sys/utsname.h>
#include <sys/wait.h>
#include <unistd.h>

#define QUERY 0xffffffffUL
static int failed;
#define check(ok, what) do { if (!(ok)) failed = 1, printf("linux_personality: FAILED %s (%s)\n", what, strerror(errno)); } while (0)

static void *of_thread(void *arg) { return arg = (void *)(long)personality(QUERY); }

/// Runs code in memory that was only asked to be readable and writable.
static int runs(int protect) {
    pid_t child = fork();
    if (!child) {
        unsigned char *p = mmap(0, 4096, protect ? PROT_NONE : PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (protect) mprotect(p, 4096, PROT_READ | PROT_WRITE);
        *p = 0xc3; // ret
        ((void (*)(void))p)();
        _exit(0);
    }
    int status;
    waitpid(child, &status, 0);
    return WIFEXITED(status) && !WEXITSTATUS(status);
}

int main(int argc, char **argv) {
    int local;
    setbuf(stdout, NULL);
    if (argc > 1) { // after execve
        printf("%p %p %x\n", (void *)&local, mmap(0, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0), personality(QUERY));
        return 0;
    }
    int start = personality(QUERY);
    check(start == 0, "starts without flags");
    check(!runs(1), "data does not run");
    check(personality(ADDR_NO_RANDOMIZE | READ_IMPLIES_EXEC) == start, "the old value");
    check(personality(QUERY) == (ADDR_NO_RANDOMIZE | READ_IMPLIES_EXEC), "the new value");
    check(runs(0), "readable memory of mmap runs");
    check(runs(1), "readable memory of mprotect runs");
    pthread_t t;
    void *seen = NULL;
    check(!pthread_create(&t, NULL, of_thread, NULL) && !pthread_join(t, &seen) &&
              (long)seen == (ADDR_NO_RANDOMIZE | READ_IMPLIES_EXEC), "a thread has it, too");

    char text[4][64] = {0};
    for (int i = 0; i < 4; i++) {
        int out[2];
        check(!pipe(out), "pipe");
        if (!fork()) {
            if (i > 1) personality(0);
            dup2(out[1], 1);
            execl("/proc/self/exe", argv[0], "again", NULL);
            _exit(1);
        }
        close(out[1]);
        check(read(out[0], text[i], 63) > 0, "read");
        close(out[0]);
        wait(NULL);
    }
    check(!strcmp(text[0], text[1]), "the same addresses twice");
    check(strstr(text[0], " 40000\n") != NULL, "execve keeps only the first flag");
    check(strcmp(text[2], text[3]), "random addresses again");

    struct utsname name;
    check(personality(PER_LINUX32) >= 0 && !uname(&name) && !strcmp(name.machine, "i686"), "i686");
    check(personality(PER_LINUX) == PER_LINUX32 && !uname(&name) && !strcmp(name.machine, "x86_64"), "x86_64 again");
    puts(failed ? "linux_personality: FAIL" : "linux_personality: PASS");
    return failed;
}
