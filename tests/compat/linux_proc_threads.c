// SPDX-License-Identifier: MIT
// /proc lists processes only. A thread names its process in status.
#define _GNU_SOURCE
#include <dirent.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_proc_threads: FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)

static _Atomic int tid;
static pthread_barrier_t hold;

static void *thread(void *arg) {
    tid = syscall(SYS_gettid);
    pthread_barrier_wait(&hold);
    pthread_barrier_wait(&hold);
    return arg;
}

static int listed(int pid) {
    DIR *dir = opendir("/proc");
    struct dirent *entry;
    int found = 0;
    while ((entry = readdir(dir))) found |= atoi(entry->d_name) == pid;
    closedir(dir);
    return found;
}

static long field(int pid, const char *name) {
    char path[64], line[256];
    long value = -1;
    snprintf(path, sizeof path, "/proc/%d/status", pid);
    FILE *file = fopen(path, "r");
    if (!file) return -2;
    while (fgets(line, sizeof line, file))
        if (!strncmp(line, name, strlen(name))) value = atol(line + strlen(name));
    fclose(file);
    return value;
}

int main(void) {
    pthread_t t;
    pthread_barrier_init(&hold, NULL, 2);
    CHECK(pthread_create(&t, NULL, thread, NULL) == 0);
    pthread_barrier_wait(&hold);
    int me = getpid();
    CHECK(listed(me) && !listed(tid));
    CHECK(field(tid, "Tgid:") == me && field(tid, "Pid:") == tid);
    CHECK(field(me, "Tgid:") == me && field(me, "Threads:") == 2 && field(me, "PPid:") == getppid());
    int ppid, group, session, threads;
    char path[64];
    snprintf(path, sizeof path, "/proc/%d/stat", me);
    FILE *file = fopen(path, "r");
    CHECK(file && fscanf(file, "%*d (%*[^)]) %*c %d %d %d %*d %*d %*u %*u %*u %*u %*u %*u %*u %*d %*d %*d %*d %d",
                         &ppid, &group, &session, &threads) == 4);
    CHECK(ppid == getppid() && group == getpgrp() && session == getsid(0) && threads == 2);
    pthread_barrier_wait(&hold);
    pthread_join(t, NULL);
    // The join ends when the thread clears its ID, shortly before it is gone.
    for (int i = 0; i < 200 && field(me, "Threads:") != 1; i++) usleep(10000);
    CHECK(field(me, "Threads:") == 1);
    puts("linux_proc_threads: PASS");
    return 0;
}
