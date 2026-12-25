// The threads of a program have one working directory, as if made with
// CLONE_FS. A forked child and a thread after unshare(CLONE_FS) have their own.
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static void at(const char *want, const char *what) {
    char path[4096];
    if (getcwd(path, sizeof path) && !strcmp(path, want)) return;
    printf("linux_shared_folder: FAIL %s: %s instead of %s\n", what, path, want);
    exit(1);
}

static void go(const char *path) {
    if (chdir(path)) { perror(path); exit(1); }
}

static void *change(void *path) { go(path); return NULL; }

static void *apart(void *unused) {
    if (unshare(CLONE_FS)) { perror("unshare"); exit(1); }
    go("/etc");
    at("/etc", "thread of its own");
    return unused;
}

static pthread_barrier_t step;

static void *wait_for_change(void *unused) {
    pthread_barrier_wait(&step);
    pthread_barrier_wait(&step);
    at("/var", "running thread after a change by main");
    return unused;
}

static void run(void *(*task)(void *), void *arg) {
    pthread_t thread;
    if (pthread_create(&thread, NULL, task, arg)) exit(1);
    pthread_join(thread, NULL);
}

int main(void) {
    int status;
    go("/");
    run(change, "/usr");
    at("/usr", "main after a change by a thread");
    if (access("bin/env", F_OK)) { puts("linux_shared_folder: FAIL relative path"); return 1; }

    pthread_t thread;
    pthread_barrier_init(&step, NULL, 2);
    if (pthread_create(&thread, NULL, wait_for_change, NULL)) return 1;
    pthread_barrier_wait(&step);
    go("/var");
    pthread_barrier_wait(&step);
    pthread_join(thread, NULL);

    pid_t child = fork();
    if (!child) { go("/etc"); _exit(0); }
    if (waitpid(child, &status, 0) != child || status) return 1;
    at("/var", "parent after a change by its child");

    run(apart, NULL);
    at("/var", "main after a change by a thread of its own");
    puts("linux_shared_folder: PASS");
    return 0;
}
