// SPDX-License-Identifier: MIT
// cc -O2 -static linux_socket_rename.c -o socket_rename
// Java makes its socket for jstack and jcmd under a temporary name, sets the
// rights and renames it. Tools look for the working directory of the program.
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_socket_rename: FAIL line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); return 1; } } while (0)

static int reach(const char *path) {
    struct sockaddr_un a = {.sun_family = AF_UNIX};
    strcpy(a.sun_path, path);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    int rc = connect(s, (struct sockaddr *)&a, sizeof a);
    int e = errno;
    close(s);
    errno = e;
    return rc;
}

int main(void) {
    struct sockaddr_un a = {.sun_family = AF_UNIX};
    struct stat st;
    char target[64], link[256], here[256], c = 0;
    snprintf(a.sun_path, sizeof a.sun_path, "/tmp/.sockren%d.tmp", getpid());
    snprintf(target, sizeof target, "/tmp/.sockren%d", getpid());
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(s >= 0 && !bind(s, (struct sockaddr *)&a, sizeof a));
    CHECK(!listen(s, 5));
    CHECK(!chmod(a.sun_path, 0600));
    CHECK(!chown(a.sun_path, geteuid(), getegid()));
    CHECK(!rename(a.sun_path, target));
    CHECK(!lstat(target, &st) && S_ISSOCK(st.st_mode) && (st.st_mode & 0777) == 0600 && st.st_uid == geteuid());
    CHECK(lstat(a.sun_path, &st) == -1 && errno == ENOENT);
    CHECK(reach(a.sun_path) == -1 && errno == ENOENT);
    CHECK(!reach(target));
    // A file and a socket replace each other.
    FILE *f = fopen(a.sun_path, "w");
    CHECK(f && !fclose(f) && !rename(target, a.sun_path));
    CHECK(!reach(a.sun_path) && reach(target) == -1 && errno == ENOENT);
    CHECK((f = fopen(target, "w")) && !fclose(f) && !rename(target, a.sun_path));
    CHECK(!lstat(a.sun_path, &st) && S_ISREG(st.st_mode) && reach(a.sun_path) == -1 && errno == ECONNREFUSED);
    CHECK(!unlink(a.sun_path));
    close(s);
    s = socket(AF_UNIX, SOCK_STREAM, 0);
    strcpy(a.sun_path, target);
    CHECK(s >= 0 && !bind(s, (struct sockaddr *)&a, sizeof a) && !listen(s, 5) && !reach(target));
    CHECK(!unlink(target) && reach(target) == -1 && errno == ENOENT);
    close(s);

    // The working directory of another process
    int go[2], ready[2], status;
    CHECK(!pipe(go) && !pipe(ready));
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) {
        close(go[1]);
        if (chdir("/usr/bin") || write(ready[1], &c, 1) != 1) _exit(1);
        if (read(go[0], &c, 1)) _exit(1);
        _exit(0);
    }
    CHECK(read(ready[0], &c, 1) == 1);
    snprintf(link, sizeof link, "/proc/%d/cwd", child);
    ssize_t n = readlink(link, here, sizeof here - 1);
    CHECK(n > 0);
    here[n] = 0;
    CHECK(!strcmp(here, "/usr/bin"));
    CHECK(!stat(link, &st) && S_ISDIR(st.st_mode) && !lstat(link, &st) && S_ISLNK(st.st_mode));
    CHECK(!stat("/usr/bin", &st) && !chdir(link) && getcwd(here, sizeof here) && !strcmp(here, "/usr/bin") && !chdir("/"));
    strcat(link, "/env");
    CHECK(!stat(link, &st) && S_ISREG(st.st_mode));
    snprintf(link, sizeof link, "/proc/%d/root", child);
    CHECK(readlink(link, here, sizeof here) == 1 && here[0] == '/');
    close(go[1]);
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    puts("linux_socket_rename: PASS");
    return 0;
}
