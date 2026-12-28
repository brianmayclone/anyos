/* An open file keeps its owner and its rights after its name is gone, and
 * both can be changed, as package tools and Flatpak do. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_nameless: FAIL line %d: %s, errno %d\n", __LINE__, #x, errno); return 1; } } while (0)

static int mode(int fd)
{
    struct stat st;
    return fstat(fd, &st) ? -1 : (int)(st.st_mode & 07777);
}

static int change(int fd)
{
    struct stat before, after;
    int copy = dup(fd);
    CHECK(copy >= 0 && !fstat(fd, &before));
    CHECK(!fchmod(fd, 0640) && mode(fd) == 0640 && mode(copy) == 0640);
    CHECK(!fchmod(fd, 0755) && mode(fd) == 0755 && mode(copy) == 0755);
    CHECK(!fchown(fd, before.st_uid, before.st_gid) && !fchown(fd, -1, -1));
    CHECK(!fstat(fd, &after) && after.st_uid == before.st_uid && after.st_gid == before.st_gid);
    CHECK(write(fd, "text", 4) == 4 && !fstat(copy, &after) && after.st_size == 4);
    close(copy);
    return 0;
}

int main(void)
{
    char name[] = "/var/tmp/namelessXXXXXX", other[] = "/var/tmp/namelessXXXXXX";
    char link_name[80];
    struct stat st;

    /* Removed */
    int fd = mkstemp(name);
    CHECK(fd >= 0);
    int again = open(name, O_RDONLY);
    CHECK(again >= 0 && !unlink(name) && !change(fd));
    CHECK(mode(again) == 0755 && !fchmod(again, 0711) && mode(fd) == 0711);
    CHECK(stat(name, &st) && errno == ENOENT);
    close(fd);
    close(again);

    /* One of two hard links removed: the other name shows the change. */
    fd = mkstemp(strcpy(name, "/var/tmp/namelessXXXXXX"));
    snprintf(link_name, sizeof link_name, "%s-link", name);
    CHECK(fd >= 0 && !link(name, link_name) && !unlink(name) && !change(fd));
    CHECK(!stat(link_name, &st) && (st.st_mode & 07777) == 0755 && !unlink(link_name) && !fchmod(fd, 0600) && mode(fd) == 0600);
    close(fd);

    /* Too large to keep in memory */
    fd = mkstemp(strcpy(name, "/var/tmp/namelessXXXXXX"));
    CHECK(fd >= 0 && !ftruncate(fd, 200 << 20) && !unlink(name));
    CHECK(!fchmod(fd, 0750) && mode(fd) == 0750);
    close(fd);

    /* Replaced: the file that now has the name stays as it is. */
    fd = mkstemp(strcpy(name, "/var/tmp/namelessXXXXXX"));
    int second = mkstemp(other);
    CHECK(fd >= 0 && second >= 0 && !fchmod(second, 0604) && !rename(other, name));
    CHECK(!change(fd));
    CHECK(!stat(name, &st) && (st.st_mode & 07777) == 0604 && mode(second) == 0604);
    close(fd);
    close(second);
    CHECK(!unlink(name));

    /* Never had a name */
    fd = memfd_create("nameless", 0);
    CHECK(fd >= 0 && !change(fd));
    close(fd);

    /* The same owner with and without the name, as sudo and ssh compare it */
    fd = open("/etc/passwd", O_RDONLY);
    struct stat path;
    CHECK(fd >= 0 && !fstat(fd, &st) && !stat("/etc/passwd", &path));
    CHECK(st.st_uid == path.st_uid && st.st_gid == path.st_gid && st.st_mode == path.st_mode);
    close(fd);

    /* Files of others are shown with their owner, and stay closed. */
    if (!getuid()) {
        fd = mkstemp(strcpy(name, "/var/tmp/namelessXXXXXX"));
        int kept = mkstemp(strcpy(other, "/var/tmp/namelessXXXXXX"));
        CHECK(fd >= 0 && kept >= 0 && !fchmod(kept, 0644) && !fchown(kept, 1234, 1234));
        CHECK(!fstat(kept, &st) && st.st_uid == 1234 && st.st_gid == 1234);
        CHECK(!fchown(fd, 1234, 1234) && !unlink(name) && !unlink(other));
        CHECK(!fstat(kept, &st) && st.st_uid == 1234);
        pid_t child = fork();
        if (!child) {
            if (setgid(1235) || setuid(1235)) _exit(2);
            int own = mkstemp(strcpy(name, "/var/tmp/namelessXXXXXX"));
            /* The disk does not store the set-ID bits, so only the others count. */
            if (own < 0 || fchmod(own, 02755) || (mode(own) & 0777) != 0755) _exit(3);
            if (unlink(name) || fchmod(own, 02711) || (mode(own) & 0777) != 0711) _exit(4);
            _exit(!(fchmod(fd, 0777) == -1 && errno == EPERM && fchown(fd, 1235, 1235) == -1 && errno == EPERM));
        }
        int status;
        CHECK(waitpid(child, &status, 0) == child);
        if (status) printf("linux_nameless: FAIL another user, status %x\n", status);
        CHECK(!status);
        close(fd);
        close(kept);
    }
    puts("linux_nameless: PASS");
    return 0;
}
