// Exercise a real signed core revision 17292 as inert filesystem data.
// Reference FNV-1a values are from unsquashfs -cat core_17292.snap bin/bash.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(1, "BASE_FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)

static int sample(int fd, off_t offset, uint32_t expected) {
    unsigned char buf[1024];
    CHECK(pread(fd, buf, sizeof(buf), offset) == sizeof(buf));
    uint32_t hash = 2166136261u;
    for (size_t i = 0; i < sizeof(buf); ++i) hash = (hash ^ buf[i]) * 16777619u;
    CHECK(hash == expected);
    return 0;
}

int main(void) {
    CHECK(!unshare(CLONE_NEWNS));
    CHECK(!mount("/opt/core.snap", "/mnt", "squashfs", MS_RDONLY, NULL));
    struct statfs fs;
    CHECK(!statfs("/mnt", &fs) && fs.f_type == 0x73717368 && fs.f_files == 13011);
    CHECK((fs.f_flags & 15) == 15 && !fs.f_bfree);
    struct stat st;
    CHECK(!lstat("/mnt/bin/sh", &st) && S_ISLNK(st.st_mode));
    char target[16] = {0};
    CHECK(readlink("/mnt/bin/sh", target, sizeof(target)) == 4 && !strcmp(target,"dash"));
    CHECK(!stat("/mnt/bin/sh", &st) && S_ISREG(st.st_mode));
    CHECK(open("/mnt/dev/null", O_RDONLY) < 0);
    int fd = open("/mnt/bin/bash", O_RDONLY);
    CHECK(fd >= 0);
    CHECK(!fstat(fd, &st) && st.st_size == 1037528 && !(st.st_mode & 0111));
    CHECK(!sample(fd, 0, 0xa334b1fb));
    CHECK(!sample(fd, 131070, 0x56cbd876));
    CHECK(!umount2("/mnt", MNT_DETACH));
    CHECK(!sample(fd, 1036504, 0x8ac4afec));
    CHECK(!close(fd));
    dprintf(1, "BASE_OK core-17292 index links nodev block reads detach\n");
    return 0;
}
