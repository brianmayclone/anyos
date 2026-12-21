// SPDX-License-Identifier: MIT
// Build on Debian Bookworm: cc -Wall -Wextra -Werror -pthread linux_cancel.c -ldl -o cancel
#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/select.h>
#include <time.h>
#include <unistd.h>

struct task {
    int ready[2];
    int wait[2];
    int cleaned;
};

static void cleanup(void *arg) {
    ((struct task *)arg)->cleaned++;
}

static void *worker(void *opaque) {
    struct task *task = opaque;
    fd_set readers;
    FD_ZERO(&readers);
    FD_SET(task->wait[0], &readers);
    struct timespec limit = {8, 0};
    pthread_cleanup_push(cleanup, task);
    if (write(task->ready[1], "!", 1) == 1) {
        pselect(task->wait[0] + 1, &readers, NULL, NULL, &limit, NULL);
        puts("FAIL pselect returned normally");
    }
    pthread_cleanup_pop(0);
    return NULL;
}

static int cancel_wait(void) {
    struct task task = {0};
    if (pipe(task.ready) || pipe(task.wait) || task.wait[0] >= FD_SETSIZE) return 2;
    pthread_t tid;
    if (pthread_create(&tid, NULL, worker, &task)) return 3;
    char byte;
    if (read(task.ready[0], &byte, 1) != 1) return 4;
    usleep(300000); // Allow the worker to enter its blocking syscall.
    puts("requesting cancellation");
    if (pthread_cancel(tid)) return 5;
    puts("joining worker");
    void *status = NULL;
    if (pthread_join(tid, &status) || status != PTHREAD_CANCELED || task.cleaned != 1) return 6;
    puts("PASS cancelled pselect");
    return 0;
}

// KDE Solid uses libimobiledevice to monitor changes. Exercise its lower
// layer with no phone connected, independent of Qt and the editor.
struct usbmuxd_event;
static void event(const struct usbmuxd_event *change, void *user) {
    (void)change;
    (void)user;
}

static int monitor(void) {
    void *lib = dlopen("libusbmuxd-2.0.so.6", RTLD_NOW);
    if (!lib) { puts(dlerror()); return 7; }
    int (*subscribe)(void (*)(const struct usbmuxd_event *, void *), void *) =
        dlsym(lib, "usbmuxd_subscribe");
    int (*unsubscribe)(void) = dlsym(lib, "usbmuxd_unsubscribe");
    if (!subscribe || !unsubscribe || subscribe(event, NULL)) return 8;
    sleep(1);
    puts("unsubscribing device monitor");
    if (unsubscribe()) return 9;
    puts("PASS device monitor stopped");
    return 0;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc == 2 && !strcmp(argv[1], "monitor")) return monitor();
    if (argc == 2 && !strcmp(argv[1], "cancel")) return cancel_wait();
    return 1;
}
