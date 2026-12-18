// Stage the official amd64 hello-world revision 29 as /opt/hello.snap.
// No installation or execution of the Snap is required by this test.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(1, "SNAP_FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)

static unsigned char stack[65536] __attribute__((aligned(16)));
static const char image[] = "/opt/hello.snap";
static const char yaml[] = "/mnt/meta/snap.yaml";

static int child(void *arg) {
    (void)arg;
    CHECK(mount(image, "/mnt", "squashfs", 0, NULL) < 0);
    CHECK(mount("/opt/probe", "/mnt", "squashfs", MS_RDONLY, NULL) < 0);
    CHECK(mount(image, "/mnt", "squashfs", MS_RDONLY, NULL) == 0);
    struct statfs fs;
    CHECK(statfs("/mnt", &fs) == 0 && fs.f_type == 0x73717368 &&
          (fs.f_flags & 15) == 15 && !fs.f_bfree && !fs.f_ffree && fs.f_files == 10);
    int meta = open(yaml, O_RDONLY);
    CHECK(meta >= 0);
    struct stat st;
    CHECK(!fstat(meta, &st) && st.st_size == 598);
    CHECK(!fstatfs(meta, &fs) && fs.f_type == 0x73717368);
    CHECK(futimens(meta, NULL) < 0 && errno == EROFS);
    CHECK(open(yaml, O_WRONLY | O_TRUNC) < 0);
    CHECK(open("/mnt/test", O_CREAT | O_WRONLY, 0600) < 0);
    CHECK(chmod(yaml, 0777) < 0);
    CHECK(unlink(yaml) < 0);
    CHECK(!stat("/mnt/bin/echo", &st) && !(st.st_mode & 0111));
    CHECK(umount("/mnt") < 0 && errno == EBUSY);
    int icon = open("/mnt/meta/gui/icon.png", O_RDONLY);
    CHECK(icon >= 0);
    unsigned char buf[1024];
    uint32_t hash = 2166136261u;
    int count = 0, n;
    while ((n = read(icon, buf, sizeof(buf))) > 0) {
        count += n;
        for (int i = 0; i < n; ++i) hash = (hash ^ buf[i]) * 16777619u;
    }
    CHECK(!n && count == 18267 && hash == 0x0787244au && !close(icon));
    CHECK(!umount2("/mnt", MNT_DETACH));
    CHECK(stat(yaml, &st) < 0);
    CHECK(read(meta, buf, sizeof(buf)) == 598 && !memcmp(buf, "name: hello-world\n", 18));
    CHECK(!close(meta));
    CHECK(!mount(image, "/mnt", "squashfs", MS_RDONLY | MS_NOEXEC, NULL));
    CHECK(!umount("/mnt"));
    return 0;
}

int main(void) {
    CHECK(!setgroups(0, NULL) && !setgid(1000) && !setuid(1000));
    CHECK(!prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0));
    CHECK(mount(image, "/mnt", "squashfs", MS_RDONLY, NULL) < 0 && errno == EPERM);
    pid_t pid = clone(child, stack + sizeof(stack), CLONE_NEWUSER | CLONE_NEWNS | SIGCHLD, NULL);
    int status;
    CHECK(pid > 0 && waitpid(pid, &status, 0) == pid && !status);
    dprintf(1, "SNAP_OK read-only noexec metadata icon detach remount\n");
    return 0;
}
