// SPDX-License-Identifier: MIT
// A folder becomes a link to a native path while other processes open files in
// it. The link must not lead out of the Linux base. See linux_late_link.py.
//   late_link NATIVE_HOME
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { READERS = 3, SECONDS = 20 };
struct counts { int read_out, written_out, inside, missing; };

static const char *home;

static void look(struct counts *c) {
    int fd = open("race/secret.txt", O_RDONLY);
    if (fd >= 0) { ++c->read_out; close(fd); }
    fd = open("race/inside", O_RDONLY);
    if (fd >= 0) { ++c->inside; close(fd); } else ++c->missing;
    fd = open("race/planted", O_CREAT | O_WRONLY, 0600);
    if (fd < 0) return;
    char self[64], name[4096] = "";
    snprintf(self, sizeof self, "/proc/self/fd/%d", fd);
    ssize_t size = readlink(self, name, sizeof name - 1);
    c->written_out += size > 0 && strncmp(name, home, strlen(home));
    close(fd);
}

int main(int argc, char **argv) {
    home = getenv("HOME");
    if (argc != 2 || chdir(home) || mkdir("race", 0700)) return 2;
    // In the Linux base this name does not exist.
    if (!access(argv[1], F_OK)) return 3;
    // Only the right folder has this file, so the swaps are seen to work.
    close(open("race/inside", O_CREAT | O_WRONLY, 0600));
    if (symlink(argv[1], "link")) return 2;
    struct counts *all = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    pid_t child[READERS + 1];
    for (int i = 0; i <= READERS; ++i) {
        child[i] = fork();
        if (child[i]) continue;
        // The folder stays long enough to be found, the link only for a moment.
        if (i == READERS) for (;;) {
            if (rename("race", "spare")) continue;
            rename("link", "race");
            nanosleep(&(struct timespec){.tv_nsec = 100000}, NULL);
            rename("race", "link");
            rename("spare", "race");
            nanosleep(&(struct timespec){.tv_nsec = 100000}, NULL);
        }
        for (;;) look(&all[i]);
    }
    sleep(SECONDS);
    struct counts sum = {0};
    for (int i = 0; i <= READERS; ++i) kill(child[i], SIGKILL);
    for (int i = 0; i <= READERS; ++i) {
        waitpid(child[i], NULL, 0);
        sum.read_out += all[i].read_out;
        sum.written_out += all[i].written_out;
        sum.inside += all[i].inside;
        sum.missing += all[i].missing;
    }
    int leak = sum.read_out || sum.written_out;
    printf("late link: inside %d missing %d read outside %d created outside %d\n",
           sum.inside, sum.missing, sum.read_out, sum.written_out);
    puts(!sum.inside || !sum.missing ? "late link: NO RACE" : leak ? "late link: LEAK" : "late link: PASS");
    return leak;
}
