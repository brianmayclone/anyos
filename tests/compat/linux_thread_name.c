// SPDX-License-Identifier: MIT
// A thread reads its name back, also a short one. Linux writes 16 bytes.
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed: %s at %d (errno %d)\n", #x, __LINE__, errno); exit(1); } } while (0)

static void same(const char *set, const char *expected) {
    char name[17];
    memset(name, 'x', sizeof name);
    if (set) CHECK(prctl(PR_SET_NAME, set, 0, 0, 0) == 0);
    CHECK(prctl(PR_GET_NAME, name, 0, 0, 0) == 0);
    CHECK(!strcmp(name, expected) && name[15] == 0 && name[16] == 'x');
}

static void *thread(void *unused) {
    (void)unused;
    same(NULL, "main name"); // inherited
    same("GLThread 22", "GLThread 22");
    same("abcdefghijklmnopqrstuvwxyz", "abcdefghijklmno");
    same("", "");
    return NULL;
}

int main(void) {
    pthread_t t;
    same("main name", "main name");
    CHECK(pthread_create(&t, NULL, thread, NULL) == 0 && pthread_join(t, NULL) == 0);
    same(NULL, "main name");
    errno = 0;
    CHECK(prctl(PR_GET_NAME, NULL, 0, 0, 0) == -1 && errno == EFAULT);
    puts("linux_thread_name OK");
    return 0;
}
