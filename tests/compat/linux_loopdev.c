// Private LXE loop devices, using the same read-only hello-world fixture
// as linux_squashfs.c. Do not execute anything from the mounted image.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/fs.h>
#include <linux/loop.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(1, "LOOP_FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)

static int isolated(int inherited) {
    CHECK(!unshare(CLONE_NEWNS));
    struct loop_info64 info;
    CHECK(ioctl(inherited, LOOP_GET_STATUS64, &info) == -1 && errno == EPERM);
    int fd = open("/dev/loop0", O_RDWR);
    CHECK(fd >= 0);
    CHECK(ioctl(fd, LOOP_GET_STATUS64, &info) == -1 && errno == ENXIO);
    int src = open("/opt/hello.snap", O_RDONLY);
    CHECK(src >= 0 && !ioctl(fd, LOOP_SET_FD, src));
    CHECK(!close(src));
    CHECK(!ioctl(fd, LOOP_CLR_FD));
    CHECK(!close(fd));
    return 0;
}

int main(void) {
    CHECK(!unshare(CLONE_NEWNS));
    int control = open("/dev/loop-control", O_RDWR);
    CHECK(control >= 0 && ioctl(control, LOOP_CTL_GET_FREE) == 0);
    int fd = open("/dev/loop0", O_RDWR);
    CHECK(fd >= 0);
    struct stat s;
    CHECK(!fstat(fd, &s) && S_ISBLK(s.st_mode) && major(s.st_rdev)==7 && !minor(s.st_rdev));
    int src = open("/opt/hello.snap", O_RDONLY);
    CHECK(src >= 0 && !fstat(src, &s));
    struct loop_config cfg = { .fd=src, .block_size=512,
        .info = { .lo_flags=LO_FLAGS_READ_ONLY|LO_FLAGS_AUTOCLEAR } };
    cfg.info.lo_offset=4096;
    CHECK(ioctl(fd, LOOP_CONFIGURE, &cfg)<0 && errno==EOPNOTSUPP);
    cfg.info.lo_offset=0;
    CHECK(!ioctl(fd, LOOP_CONFIGURE, &cfg));
    CHECK(ioctl(fd, LOOP_CONFIGURE, &cfg)<0 && errno==EBUSY);
    CHECK(ioctl(control, LOOP_CTL_GET_FREE) == 1 && !close(src));
    uint64_t size=0;
    CHECK(!ioctl(fd, BLKGETSIZE64, &size) && size==20480);
    struct loop_info64 info;
    CHECK(!ioctl(fd, LOOP_GET_STATUS64, &info) && info.lo_flags==cfg.info.lo_flags);
    CHECK(info.lo_device == s.st_dev && info.lo_inode == s.st_ino);
    char magic[4];
    CHECK(pread(fd, magic, 4, 0)==4 && !memcmp(magic,"hsqs",4));
    CHECK(write(fd,"test",4)<0);
    int copy = dup(fd);
    CHECK(copy>=0 && !close(fd));
    int child=fork(), status;
    if(child==0) _exit(isolated(copy));
    CHECK(child>0 && waitpid(child,&status,0)==child && !status);
    CHECK(!mount("/dev/loop0", "/mnt", "squashfs", MS_RDONLY, NULL));
    CHECK(ioctl(copy, LOOP_CLR_FD)<0 && errno==EBUSY);
    CHECK(!close(copy));
    CHECK(!stat("/mnt/meta/snap.yaml", &s) && s.st_size==598);
    FILE *mounts = fopen("/proc/self/mountinfo", "r");
    CHECK(mounts);
    char line[512];
    int found = 0;
    while (fgets(line, sizeof(line), mounts)) {
        if (strstr(line, " /mnt ro,nosuid,nodev,noexec - squashfs /dev/loop0 ro")) found = 1;
    }
    CHECK(!ferror(mounts) && !fclose(mounts) && found);
    CHECK(ioctl(control,LOOP_CTL_GET_FREE)==1);
    CHECK(!umount("/mnt"));
    CHECK(ioctl(control,LOOP_CTL_GET_FREE)==0);
    CHECK(!close(control));
    CHECK(!setuid(1000));
    CHECK(open("/dev/loop0", O_RDWR) < 0);
    CHECK(open("/dev/loop-control", O_RDWR) < 0);
    dprintf(1,"LOOP_OK configure read namespace mount autoclear\n");
    return 0;
}
