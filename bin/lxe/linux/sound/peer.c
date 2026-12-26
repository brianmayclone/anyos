// SPDX-License-Identifier: MIT
// The user allows one program to record. Every process of the user can open
// the socket, so a recording needs a look at who asks.
#define _GNU_SOURCE
#include "server.h"
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <unistd.h>

static pid_t program;
static char program_name[16] = "Linux";

// The session starts this server and then becomes the program itself.
void remember_program(const char *name) {
    program = getppid();
    if (name[0]) copy_text(program_name, sizeof program_name, name);
}

// anyOS shows the name of the thread that asks. It comes from the command
// that was started, never from what a client says about itself.
void show_program_name(void) { prctl(PR_SET_NAME, program_name, 0, 0, 0); }

// The usual functions would need a newer C library than Debian has.
static int number(const char *text) {
    int value = 0;
    while (*text == '\t' || *text == ' ') ++text;
    for (; *text >= '0' && *text <= '9' && value < 100000000; ++text) value = value * 10 + (*text - '0');
    return value;
}

// A thread can be the parent, so go on with its process.
static bool read_status(pid_t pid, int *process, int *parent) {
    char path[32], line[128];
    snprintf(path, sizeof path, "/proc/%d/status", (int)pid);
    FILE *status = fopen(path, "re");
    if (!status) return false;
    int found = 0;
    while (found != 3 && fgets(line, sizeof line, status)) {
        if (!strncmp(line, "Tgid:", 5)) *process = number(line + 5), found |= 1;
        else if (!strncmp(line, "PPid:", 5)) *parent = number(line + 5), found |= 2;
    }
    fclose(status);
    return found == 3;
}

bool belongs_to_program(int fd) {
    struct ucred peer;
    socklen_t size = sizeof peer;
    if (getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &peer, &size) || peer.uid != getuid()) return false;
    if (program <= 1 || getppid() != program) return false;
    int at = peer.pid;
    for (unsigned depth = 0; at > 1 && depth < 64; ++depth) {
        int process, parent;
        if (at == program) return true;
        if (!read_status(at, &process, &parent)) return false;
        if (process == program) return true;
        if (process != at && !read_status(process, &process, &parent)) return false;
        at = parent;
    }
    return false;
}
