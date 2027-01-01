/* A bound Unix socket is an entry of its directory until it is unlinked. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

static int failed;
#define CHECK(x) do { if (!(x)) { printf("FAIL line %d: %s\n", __LINE__, #x); failed = 1; } } while (0)

/* How often a name is listed. Its type and inode go to the pointers. */
static int listed(const char *folder, const char *name, int *type, ino_t *inode)
{
    DIR *dir = opendir(folder);
    struct dirent *e;
    int found = 0;
    if (!dir) return -1;
    while ((e = readdir(dir))) {
        if (strcmp(e->d_name, name)) continue;
        found++;
        if (type) *type = e->d_type;
        if (inode) *inode = e->d_ino;
    }
    closedir(dir);
    return found;
}

/* Counts the names with this start, read through a buffer for few entries,
 * and again after going back to the start. */
static int through_small_buffer(const char *folder, const char *start)
{
    struct { ino_t ino; off_t off; unsigned short len; unsigned char type; char name[]; } *e;
    _Alignas(8) char buffer[256];
    int fd = open(folder, O_RDONLY | O_DIRECTORY), count[2] = {0, 0}, round;
    for (round = 0; round < 2; round++) {
        long n, at;
        while ((n = syscall(SYS_getdents64, fd, buffer, sizeof buffer)) > 0)
            for (at = 0; at < n; at += e->len) {
                e = (void *)(buffer + at);
                count[round] += !strncmp(e->name, start, strlen(start));
            }
        if (n < 0) count[round] = -1;
        lseek(fd, 0, SEEK_SET);
    }
    close(fd);
    return count[0] == count[1] ? count[0] : -1;
}

static int bound(const char *path)
{
    struct sockaddr_un a = { .sun_family = AF_UNIX };
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    strcpy(a.sun_path, path);
    return bind(fd, (struct sockaddr *)&a, sizeof a) ? -1 : fd;
}

static void check(const char *where)
{
    char base[64], path[160];
    struct stat st;
    int type = 0, fds[60], i;
    ino_t inode = 0;

    snprintf(base, sizeof base, "%s/socknamesXXXXXX", where);
    CHECK(mkdtemp(base));
    snprintf(path, sizeof path, "%s/inner", base);
    CHECK(!mkdir(path, 0700));
    snprintf(path, sizeof path, "%s/a.sock", base);
    CHECK((fds[0] = bound(path)) >= 0);
    CHECK(listed(base, "a.sock", &type, &inode) == 1);
    CHECK(type == DT_SOCK);
    CHECK(!lstat(path, &st) && S_ISSOCK(st.st_mode) && st.st_ino == inode);
    CHECK(listed(where, "a.sock", 0, 0) == 0);

    snprintf(path, sizeof path, "%s/inner/b.sock", base);
    CHECK((fds[1] = bound(path)) >= 0);
    CHECK(listed(base, "b.sock", 0, 0) == 0);
    snprintf(path, sizeof path, "%s/inner", base);
    CHECK(listed(path, "b.sock", 0, 0) == 1);

    /* More than one call of getdents64 returns. */
    for (i = 2; i < 60; i++) {
        snprintf(path, sizeof path, "%s/a-long-name-that-fills-the-buffer-quickly-to-need-a-second-call-%d", base, i);
        CHECK((fds[i] = bound(path)) >= 0);
    }
    CHECK(through_small_buffer(base, "a-long-name") == 58);
    CHECK(through_small_buffer(base, "a.sock") == 1);
    for (i = 2; i < 60; i += 7) {
        snprintf(path, sizeof path, "a-long-name-that-fills-the-buffer-quickly-to-need-a-second-call-%d", i);
        CHECK(listed(base, path, 0, 0) == 1);
    }
    for (i = 2; i < 60; i++) {
        snprintf(path, sizeof path, "%s/a-long-name-that-fills-the-buffer-quickly-to-need-a-second-call-%d", base, i);
        CHECK(!unlink(path));
        close(fds[i]);
    }

    snprintf(path, sizeof path, "%s/a.sock", base);
    CHECK(!unlink(path));
    CHECK(listed(base, "a.sock", 0, 0) == 0);
    snprintf(path, sizeof path, "%s/inner/b.sock", base);
    CHECK(!unlink(path));
    snprintf(path, sizeof path, "%s/inner", base);
    CHECK(!rmdir(path));
    CHECK(!rmdir(base));
}

/* The name stays after the socket is closed, until somebody removes it. */
static void check_closed(const char *where)
{
    char base[64], path[160], moved[80];
    struct sockaddr_un a = { .sun_family = AF_UNIX };
    struct stat st;
    int fd, other, i;

    snprintf(base, sizeof base, "%s/sockleftXXXXXX", where);
    CHECK(mkdtemp(base));
    snprintf(path, sizeof path, "%s/a.sock", base);
    CHECK((fd = bound(path)) >= 0);
    CHECK(!listen(fd, 1));
    close(fd);
    CHECK(!lstat(path, &st) && S_ISSOCK(st.st_mode));
    CHECK(listed(base, "a.sock", 0, 0) == 1);
    errno = 0;
    CHECK(bound(path) < 0 && errno == EADDRINUSE);
    other = socket(AF_UNIX, SOCK_STREAM, 0);
    strcpy(a.sun_path, path);
    errno = 0;
    CHECK(connect(other, (struct sockaddr *)&a, sizeof a) && errno == ECONNREFUSED);
    close(other);
    errno = 0;
    CHECK(rmdir(base) && errno == ENOTEMPTY);

    /* It goes with its folder. */
    snprintf(moved, sizeof moved, "%s-moved", base);
    CHECK(!rename(base, moved));
    CHECK(lstat(path, &st) && errno == ENOENT);
    snprintf(path, sizeof path, "%s/a.sock", moved);
    CHECK(!lstat(path, &st) && S_ISSOCK(st.st_mode));
    CHECK(!unlink(path));
    errno = 0;
    CHECK(unlink(path) && errno == ENOENT);

    /* The usual start of a server that found an old name */
    for (i = 0; i < 3; i++) {
        CHECK((fd = bound(path)) >= 0);
        CHECK(!listen(fd, 1));
        other = socket(AF_UNIX, SOCK_STREAM, 0);
        strcpy(a.sun_path, path);
        CHECK(!connect(other, (struct sockaddr *)&a, sizeof a));
        close(other);
        close(fd);
        CHECK(!unlink(path));
    }

    /* Nobody gets a message to the name of a closed socket. */
    fd = socket(AF_UNIX, SOCK_DGRAM, 0);
    other = socket(AF_UNIX, SOCK_DGRAM, 0);
    CHECK(!bind(fd, (struct sockaddr *)&a, sizeof a));
    CHECK(sendto(other, "x", 1, 0, (struct sockaddr *)&a, sizeof a) == 1);
    close(fd);
    errno = 0;
    CHECK(sendto(other, "x", 1, 0, (struct sockaddr *)&a, sizeof a) == -1 && errno == ECONNREFUSED);
    close(other);
    CHECK(!unlink(path));
    CHECK(!rmdir(moved));
}

/* A name without a file belongs to no directory. */
static void check_abstract(void)
{
    struct sockaddr_un a = { .sun_family = AF_UNIX, .sun_path = "\0/tmp/abstract.sock" };
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(!bind(fd, (struct sockaddr *)&a, sizeof(sa_family_t) + 19));
    CHECK(listed("/tmp", "abstract.sock", 0, 0) == 0);
    close(fd);
}

int main(void)
{
    check("/tmp");
    check("/var/tmp");
    check("/dev/shm");
    check_closed("/tmp");
    check_closed("/var/tmp");
    check_abstract();
    puts(failed ? "linux_socket_names: FAIL" : "linux_socket_names: PASS");
    return failed;
}
