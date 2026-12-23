/* A sandbox maps itself to user 0 while it mounts, and back in a second
 * user namespace. Bubblewrap does so for WebKitGTK and Flatpak. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/mount.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/swap.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(c) do { errno = 0; if (!(c)) { \
    printf("linux_userns_root: FAIL line %d: %s (%s)\n", __LINE__, #c, strerror(errno)); fflush(stdout); _exit(1); } } while (0)

static int put(const char *name, const char *text) {
    int fd = open(name, O_WRONLY);
    if (fd < 0) return -1;
    int n = write(fd, text, strlen(text));
    int saved = errno;
    close(fd);
    errno = saved;
    return n;
}

static int holds(const char *name, int a, int b) {
    char buf[64] = {0};
    int fd = open(name, O_RDONLY), x = -1, y = -1, n = -1;
    if (fd < 0) return 0;
    if (read(fd, buf, 63) < 0) return 0;
    close(fd);
    return sscanf(buf, "%d %d %d", &x, &y, &n) == 3 && x == a && y == b && n == 1;
}

static int peer(void) {
    int s[2];
    struct ucred c;
    socklen_t n = sizeof c;
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, s) == 0);
    CHECK(getsockopt(s[0], SOL_SOCKET, SO_PEERCRED, &c, &n) == 0);
    return c.uid;
}

int main(int argc, char **argv) {
    if (argc > 1) return !(getauxval(AT_EUID) == 0 && getauxval(AT_EGID) == 0 && geteuid() == 0);
    setvbuf(stdout, 0, _IONBF, 0);
    char name[] = "/tmp/usernsXXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && fchown(fd, 1000, 1000) == 0);
    pid_t pid = fork();
    if (!pid) {
        struct stat st;
        uid_t r, e, s;
        CHECK(setresgid(1000, 1000, 1000) == 0 && setresuid(1000, 1000, 1000) == 0);
        CHECK(unshare(CLONE_NEWUSER | CLONE_NEWNS) == 0 && getuid() == 65534);
        CHECK(put("/proc/self/uid_map", "0 0 1\n") == -1 && errno == EPERM);
        CHECK(put("/proc/self/gid_map", "0 1000 1\n") == -1 && errno == EPERM);
        CHECK(put("/proc/self/uid_map", "0 1000 1\n") == 9);
        CHECK(put("/proc/self/uid_map", "1000 1000 1\n") == -1 && errno == EPERM);
        CHECK(put("/proc/self/setgroups", "deny") == 4);
        CHECK(put("/proc/self/gid_map", "0 1000 1\n") == 9);
        CHECK(holds("/proc/self/uid_map", 0, 1000) && holds("/proc/self/gid_map", 0, 1000));
        CHECK(getuid() == 0 && geteuid() == 0 && getgid() == 0 && getegid() == 0);
        CHECK(getresuid(&r, &e, &s) == 0 && !r && !e && !s && peer() == 0);
        CHECK(fstat(fd, &st) == 0 && st.st_uid == 0 && st.st_gid == 0);
        CHECK(setuid(0) == 0 && setuid(1000) == -1); /* unmapped */
        /* It is not the real root. */
        CHECK(chown(name, 5, 5) == -1);
        CHECK(sethostname("x", 1) == -1 && errno == EPERM);
        CHECK(swapon("/nothing", 0) == -1 && errno == EPERM);
        CHECK(mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0);
        pid_t child = fork();
        if (!child) { execl("/proc/self/exe", "x", "auxv", NULL); _exit(9); }
        int status;
        CHECK(waitpid(child, &status, 0) == child && status == 0);
        CHECK(unshare(CLONE_NEWUSER) == 0 && getuid() == 65534);
        CHECK(put("/proc/self/uid_map", "1000 1000 1\n") == -1 && errno == EPERM);
        CHECK(put("/proc/self/uid_map", "1000 0 1\n") == 9);
        CHECK(put("/proc/self/setgroups", "deny") == 4 && put("/proc/self/gid_map", "1000 0 1\n") == 9);
        CHECK(getuid() == 1000 && getegid() == 1000 && peer() == 1000);
        CHECK(fstat(fd, &st) == 0 && st.st_uid == 1000);
        puts("linux_userns_root: PASS");
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    unlink(name);
    return 0;
}
