// SPDX-License-Identifier: MIT
// Check ownership and access on two private Unix98 terminals.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "PTY attributes failed at %d: %s (errno %d)\n", __LINE__, #test, errno); \
    return 1; \
} } while (0)

enum { FLAGS = O_RDWR | O_NOCTTY | O_CLOEXEC };

struct terminal {
    int master, slave;
    char path[64];
    struct stat initial;
};

static int start(struct terminal *t) {
    t->master = posix_openpt(FLAGS);
    CHECK(t->master >= 0);
    CHECK(!grantpt(t->master) && !unlockpt(t->master));
    CHECK(!ptsname_r(t->master, t->path, sizeof(t->path)));
    t->slave = open(t->path, FLAGS);
    CHECK(t->slave >= 0 && !stat(t->path, &t->initial));
    CHECK(t->initial.st_uid == geteuid());
    return 0;
}

static int attributes(const struct terminal *t, uid_t uid, gid_t gid, mode_t mode) {
    struct stat path, fd;
    CHECK(!stat(t->path, &path) && !fstat(t->slave, &fd));
    CHECK(S_ISCHR(path.st_mode) && S_ISCHR(fd.st_mode));
    CHECK(path.st_uid == uid && fd.st_uid == uid);
    CHECK(path.st_gid == gid && fd.st_gid == gid);
    CHECK((path.st_mode & 0777) == mode && (fd.st_mode & 0777) == mode);
    return 0;
}

// Keep the master alive in the parent. The child has only the name,
// no inherited handle for this terminal and no supplementary groups.
static int other_user(const struct terminal *t) {
    CHECK(!close(t->master) && !close(t->slave));
    CHECK(!setgroups(0, NULL) && !setgid(1235) && !setuid(1235));
    CHECK(geteuid() == 1235 && getegid() == 1235 && getgroups(0, NULL) == 0);
    CHECK(chmod(t->path, 0666) == -1 && errno == EPERM);
    CHECK(chown(t->path, geteuid(), getegid()) == -1 && errno == EPERM);
    CHECK(access(t->path, W_OK) == -1 && errno == EACCES);
    CHECK(open(t->path, O_WRONLY | O_NOCTTY) == -1 && errno == EACCES);
    CHECK(open(t->path, O_RDONLY | O_NOCTTY) == -1 && errno == EACCES);
    CHECK(open(t->path, FLAGS) == -1 && errno == EACCES);
    return 0;
}

// Start both writers together. chown must preserve the latest mode, even
// when it observed a different one before the update. Never retry in userland.
static int concurrent(const struct terminal *a, const struct terminal *b) {
    enum { CHANGES = 255 };
    int ready[2], go[2], status;
    char token;
    CHECK(!pipe(ready) && !pipe(go));
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        close(ready[0]);
        close(go[1]);
        if (write(ready[1], "r", 1) != 1 || read(go[0], &token, 1) != 1)
            _exit(1);
        for (int i = 0; i < CHANGES; ++i) {
            if (chown(a->path, (uid_t)-1, (gid_t)-1)) {
                perror("concurrent PTY chown");
                _exit(2);
            }
        }
        _exit(0);
    }
    close(ready[1]);
    close(go[0]);
    CHECK(read(ready[0], &token, 1) == 1 && write(go[1], "g", 1) == 1);
    int failed = 0;
    for (int i = 0; i < CHANGES; ++i) {
        mode_t mode = i % 2 ? 0600 : 0400;
        struct stat st;
        if (chmod(a->path, mode) || fstat(a->slave, &st)) {
            perror("concurrent PTY chmod/fstat");
            failed = 1;
            break;
        }
        if ((st.st_mode & 0777) != mode) {
            failed = 1;
            break;
        }
    }
    close(ready[0]);
    close(go[1]);
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(!failed);
    CHECK(!attributes(a, geteuid(), getegid(), 0400));
    CHECK(!attributes(b, b->initial.st_uid, b->initial.st_gid, b->initial.st_mode & 0777));
    CHECK(!chmod(a->path, 0600) && !attributes(a, geteuid(), getegid(), 0600));
    return 0;
}

static int finish(const struct terminal *t) {
    struct stat st;
    CHECK(!close(t->master));
    CHECK(stat(t->path, &st) == -1 && errno == ENOENT);
    CHECK(open(t->path, FLAGS) == -1 && errno == ENOENT);
    CHECK(!close(t->slave));
    return 0;
}

int main(void) {
    struct terminal a, b;
    uid_t uid = geteuid();
    gid_t gid = getegid();
    CHECK(!start(&a) && !start(&b) && strcmp(a.path, b.path));
    CHECK(!chown(a.path, (uid_t)-1, (gid_t)-1));
    CHECK(!attributes(&a, uid, a.initial.st_gid, a.initial.st_mode & 0777));
    CHECK(!chown(a.path, (uid_t)-1, gid));
    CHECK(!chown(a.path, uid, (gid_t)-1));
    CHECK(!attributes(&a, uid, gid, a.initial.st_mode & 0777));
    CHECK(!chmod(a.path, 0600) && !attributes(&a, uid, gid, 0600));
    CHECK(!chmod(a.path, 0400) && !attributes(&a, uid, gid, 0400));
    if (uid != 0) {
        CHECK(!access(a.path, R_OK) && access(a.path, W_OK) == -1 && errno == EACCES);
        CHECK(open(a.path, FLAGS) == -1 && errno == EACCES);
        CHECK(chown(a.path, 0, (gid_t)-1) == -1 && errno == EPERM);
        CHECK(!attributes(&a, uid, gid, 0400));
    }
    CHECK(!attributes(&b, b.initial.st_uid, b.initial.st_gid, b.initial.st_mode & 0777));
    CHECK(!chmod(a.path, 0600) && !attributes(&a, uid, gid, 0600));
    int reopened = open(a.path, FLAGS);
    CHECK(reopened >= 0 && !close(reopened));
    CHECK(!concurrent(&a, &b));
    if (uid == 0) {
        CHECK(!chown(a.path, 0, 5));
        CHECK(!chmod(a.path, 0620) && !attributes(&a, 0, 5, 0620));
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) _exit(other_user(&a));
        int status;
        CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) && !WEXITSTATUS(status));
        CHECK(!attributes(&a, 0, 5, 0620));
        puts("LXE_PTS_ATTRS_OTHER_DENIED");
    }
    CHECK(!finish(&a));
    CHECK(!attributes(&b, b.initial.st_uid, b.initial.st_gid, b.initial.st_mode & 0777));
    CHECK(!finish(&b));
    puts(uid == 0 ? "LXE_PTS_ATTRS_ROOT_OK" : "LXE_PTS_ATTRS_USER_OK");
    return 0;
}
