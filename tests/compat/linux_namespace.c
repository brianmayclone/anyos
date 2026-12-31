// Isolated Linux credential + /proc smoke test. Never needs a setuid helper.
#define _GNU_SOURCE
#include <errno.h>
#include <dirent.h>
#include <fcntl.h>
#include <grp.h>
#include <linux/capability.h>
#include <linux/futex.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <linux/audit.h>
#include <linux/rtnetlink.h>
#include <net/if.h>
#include <mqueue.h>
#include <time.h>
#include <sched.h>
#include <signal.h>
#include <ucontext.h>
#include <poll.h>
#include <netinet/in.h>
#include <pthread.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <sys/wait.h>
#include <sys/utsname.h>
#include <sys/sem.h>
#include <sys/shm.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(2, "NAMESPACE FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)
static unsigned char stack[65536] __attribute__((aligned(16)));

static int read_boot_id(char id[38]) {
    int dir = open("/proc/sys/kernel/random", O_RDONLY | O_DIRECTORY);
    CHECK(dir >= 0);
    int fd = openat(dir, "boot_id", O_RDONLY);
    CHECK(fd >= 0);
    CHECK(read(fd, id, 11) == 11 && read(fd, id + 11, 27) == 26);
    CHECK(read(fd, id + 37, 1) == 0);
    CHECK(!close(fd) && !close(dir));
    id[37] = 0;
    for (int i = 0; i < 36; ++i) {
        if (i == 8 || i == 13 || i == 18 || i == 23) CHECK(id[i] == '-');
        else CHECK(id[i] && strchr("0123456789abcdef", id[i]));
    }
    CHECK(id[14] == '4' && strchr("89ab", id[19]) && id[36] == '\n');
    return 0;
}

struct binding {
    char boot_id[38];
    ino_t initial;
    char source[80], target[80], alias[80], original[96], bound[96], link[96];
};

static int private_mqueue(void) {
    CHECK(!unshare(CLONE_NEWIPC));
    CHECK(!mkdir("/tmp/queues", 0755));
    const unsigned long flags = MS_NOSUID | MS_NODEV | MS_NOEXEC;
    CHECK(mount("mqueue", "/tmp/queues", "mqueue", flags, "bogus=1") < 0);
    CHECK(!mount("mqueue", "/tmp/queues", "mqueue", flags, NULL));
    struct statfs fs;
    CHECK(!statfs("/tmp/queues", &fs) && fs.f_type == 0x19800202);
    struct mq_attr attrs = {.mq_maxmsg = 3, .mq_msgsize = 8}, saved;
    const char *name = "/messages";
    int mode = O_CREAT | O_EXCL | O_RDWR | O_NONBLOCK;
    mqd_t mq = mq_open(name, mode, 0600, &attrs);
    CHECK(mq >= 0 && mq_open(name, mode, 0600, &attrs) < 0 && errno == EEXIST);
    CHECK(!mq_send(mq, "a", 1, 2) && !mq_send(mq, "b", 1, 5) && !mq_send(mq, "c", 1, 5));
    CHECK(mq_send(mq, "d", 1, 0) < 0 && errno == EAGAIN);
    struct pollfd poller = {mq, POLLIN | POLLOUT, 0};
    CHECK(poll(&poller, 1, 0) == 1 && poller.revents == POLLIN);
    int alias = dup(mq);
    CHECK(alias >= 0 && !fcntl(alias, F_SETFL, 0) && !(fcntl(mq, F_GETFL) & O_NONBLOCK));
    CHECK(!fcntl(mq, F_SETFL, O_NONBLOCK) && (fcntl(alias, F_GETFL) & O_NONBLOCK) && !close(alias));
    CHECK(!mq_getattr(mq, &saved) && saved.mq_curmsgs == 3 && saved.mq_msgsize == 8);
    char buf[128] = {0};
    unsigned int priority;
    int fd = open("/tmp/queues/messages", O_RDONLY);
    CHECK(fd >= 0 && read(fd, buf, sizeof buf) > 0 && !strncmp(buf, "QSIZE:3", 7) && !close(fd));
    CHECK(mq_receive(mq, buf, 8, &priority) == 1 && buf[0] == 'b' && priority == 5);
    CHECK(mq_receive(mq, buf, 8, &priority) == 1 && buf[0] == 'c' && priority == 5);
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWIPC));
        CHECK(mq_open(name, O_RDONLY) < 0 && errno == ENOENT);
        CHECK(open("/tmp/queues/messages", O_RDONLY) < 0);
        mqd_t other = mq_open(name, mode, 0600, &attrs);
        CHECK(other >= 0 && mq_receive(other, buf, 8, NULL) < 0 && errno == EAGAIN);
        CHECK(!mq_close(other) && !mq_unlink(name));
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!setuid(1000));
        CHECK(mq_open(name, O_RDONLY) < 0 && errno == EACCES);
        CHECK(syscall(SYS_mq_unlink, name + 1) < 0 && errno == EPERM);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(!mq_unlink(name) && access("/tmp/queues/messages", F_OK) < 0);
    CHECK(mq_receive(mq, buf, 8, &priority) == 1 && buf[0] == 'a' && priority == 2);
    CHECK(mq_receive(mq, buf, 8, NULL) < 0 && errno == EAGAIN);
    attrs.mq_flags = 0;
    CHECK(!mq_setattr(mq, &attrs, &saved) && saved.mq_flags == O_NONBLOCK);
    struct timespec expired = {0, 0};
    CHECK(mq_timedreceive(mq, buf, 8, NULL, &expired) < 0 && errno == ETIMEDOUT);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        usleep(10000);
        _exit(mq_send(mq, "d", 1, 1) != 0);
    }
    struct timespec limit;
    CHECK(!clock_gettime(CLOCK_REALTIME, &limit));
    limit.tv_sec += 2;
    CHECK(mq_timedreceive(mq, buf, 8, &priority, &limit) == 1 && buf[0] == 'd');
    CHECK(waitpid(pid, &status, 0) == pid && !status && !mq_close(mq));
    CHECK(!umount("/tmp/queues") && !rmdir("/tmp/queues"));
    puts("PRIVATE MQUEUE PASS");
    return 0;
}

static int private_pts(void) {
    const char *opts = "newinstance,ptmxmode=0666,mode=0620,gid=5";
    int flags = O_RDWR | O_NOCTTY | O_NONBLOCK;
    CHECK(!mkdir("/tmp/pts-a", 0755) && !mkdir("/tmp/pts-b", 0755));
    CHECK(mount("devpts", "/tmp/pts-a", "devpts", MS_NOSUID | MS_NOEXEC, "mode=0600") < 0);
    CHECK(!mount("devpts", "/tmp/pts-a", "devpts", MS_NOSUID | MS_NOEXEC, opts));
    CHECK(!mount("devpts", "/tmp/pts-b", "devpts", MS_NOSUID | MS_NOEXEC, opts));
    struct statfs fs;
    CHECK(!statfs("/tmp/pts-b", &fs) && fs.f_type == 0x1cd1);
    int a = open("/tmp/pts-a/ptmx", flags), n;
    CHECK(a >= 0 && !ioctl(a, TIOCGPTN, &n) && n == 0 && !unlockpt(a));
    CHECK(open("/tmp/pts-b/0", flags) < 0 && errno == ENOENT);
    int b = open("/tmp/pts-b/ptmx", flags);
    CHECK(b >= 0 && !ioctl(b, TIOCGPTN, &n) && n == 0 && !unlockpt(b));
    int x = open("/tmp/pts-a/0", flags), y = open("/tmp/pts-b/0", flags);
    struct stat ax, by;
    CHECK(x >= 0 && y >= 0 && !fstat(x, &ax) && !stat("/tmp/pts-b/0", &by));
    CHECK(ax.st_dev != by.st_dev && ax.st_gid == 5 && (by.st_mode & 0777) == 0620);
    char buf[4];
    CHECK(write(a, "A\n", 2) == 2 && read(y, buf, sizeof buf) < 0 && errno == EAGAIN);
    CHECK(umount("/tmp/pts-a") < 0 && errno == EBUSY);
    CHECK(!umount2("/tmp/pts-a", MNT_DETACH) && open("/tmp/pts-a/0", flags) < 0);
    CHECK(read(x, buf, sizeof buf) == 2 && buf[0] == 'A');
    CHECK(write(b, "B\n", 2) == 2 && read(y, buf, sizeof buf) == 2 && buf[0] == 'B');
    CHECK(!close(x) && !close(y) && !close(a) && !close(b));
    CHECK(!umount("/tmp/pts-b") && !rmdir("/tmp/pts-a") && !rmdir("/tmp/pts-b"));
    puts("PRIVATE DEVPTS PASS");
    return 0;
}

static int mount_child(void *arg) {
    struct binding *b = arg;
    char current[38];
    CHECK(!read_boot_id(current) && !strcmp(current, b->boot_id));
    struct stat s;
    CHECK(stat("/proc/self/ns/mnt", &s) == 0 && s.st_ino != b->initial);
    ino_t first = s.st_ino;
    char link[64] = {0};
    CHECK(readlink("/proc/self/ns/mnt", link, sizeof(link) - 1) > 5);
    CHECK(!strncmp(link, "mnt:[", 5) && strtoul(link + 5, NULL, 10) == first);
    // SquashFS accepts regular images only, never a directory source.
    FILE *filesystems = fopen("/proc/filesystems", "r");
    CHECK(filesystems);
    char line[128];
    int tmpfs_seen = 0, squashfs_seen = 0;
    while (fgets(line, sizeof line, filesystems)) {
        if (!strcmp(line, "nodev\tsquashfs\n")) squashfs_seen = 1;
        if (!strcmp(line, "nodev\ttmpfs\n")) tmpfs_seen = 1;
    }
    CHECK(tmpfs_seen && squashfs_seen && !ferror(filesystems));
    CHECK(!fclose(filesystems));
    CHECK(mount(b->source, b->target, "squashfs", MS_RDONLY, NULL) == -1 && errno == EOPNOTSUPP);
    CHECK(mount("/proc", b->target, NULL, MS_BIND, NULL) == -1 && errno == EPERM);
    // A new bind inherits the source flags. readonly_bind_child checks
    // the separate remount that makes the alias read-only.
    CHECK(mount(b->source, b->target, NULL, MS_BIND | MS_RDONLY, NULL) == 0);
    struct statfs source_fs, bound_fs;
    CHECK(!statfs(b->original, &source_fs) && !statfs(b->bound, &bound_fs));
    CHECK(!(source_fs.f_flags & MS_RDONLY) && !(bound_fs.f_flags & MS_RDONLY));
    int writable = open(b->bound, O_WRONLY);
    CHECK(writable >= 0 && !close(writable));
    CHECK(!umount(b->target));
    CHECK(stat(b->bound, &s) == -1 && errno == ENOENT);
    CHECK(mount(b->source, b->target, NULL, MS_BIND, NULL) == 0);
    CHECK(mount(NULL, b->source, NULL, MS_SLAVE, NULL) == -1 && errno == EINVAL);
    CHECK(mount(NULL, "/nonexistent-mount", NULL, MS_SLAVE, NULL) == -1 && errno == ENOENT);
    CHECK(mount(NULL, "/", NULL, MS_SLAVE | MS_SHARED, NULL) == -1 && errno == EINVAL);
    CHECK(mount(NULL, "/", NULL, MS_SLAVE | MS_BIND, NULL) == -1 && errno == EINVAL);
    CHECK(mount(NULL, "/", NULL, MS_SHARED, NULL) == -1 && errno == EOPNOTSUPP);
    CHECK(mount(NULL, "/", NULL, MS_UNBINDABLE, NULL) == -1 && errno == EOPNOTSUPP);
    CHECK(mount(NULL, b->target, NULL, MS_PRIVATE | MS_SILENT, NULL) == 0);
    CHECK(mount(NULL, b->target, NULL, MS_SLAVE, NULL) == 0);
    CHECK(mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL) == 0);
    CHECK(rmdir(b->target) == -1 && errno == EBUSY);
    CHECK(rename(b->target, b->alias) == -1 && errno == EBUSY);
    CHECK(stat(b->original, &s) == 0);
    ino_t ino = s.st_ino;
    CHECK(stat(b->bound, &s) == 0 && s.st_ino == ino);
    CHECK(stat(b->link, &s) == 0 && s.st_ino == ino);
    int dir = open(b->target, O_DIRECTORY | O_RDONLY);
    CHECK(dir >= 0 && fstatat(dir, "marker", &s, 0) == 0 && s.st_ino == ino);
    CHECK(close(dir) == 0);
    int fd = open("/proc/self/mountinfo", O_RDONLY);
    char info[2048] = {0};
    CHECK(fd >= 0 && read(fd, info, sizeof(info)-1) > 0 && close(fd) == 0);
    char expected[256];
    snprintf(expected, sizeof expected, " %u:%u %s %s ",
             major(s.st_dev), minor(s.st_dev), b->source, b->target);
    CHECK(strstr(info, expected));
    CHECK(!strstr(info, " shared:") && !strstr(info, " master:"));
    int status;
    pid_t pid = fork();
    if (!pid) {
        if (unshare(CLONE_NEWNS) || stat("/proc/self/ns/mnt", &s) ||
            s.st_ino == first || stat(b->bound, &s) || s.st_ino != ino ||
            mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL) ||
            umount2(b->target, MNT_DETACH) || !stat(b->bound, &s))
            _exit(1);
        _exit(0);
    }
    CHECK(pid > 0 && waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(stat(b->bound, &s) == 0 && s.st_ino == ino);
    pid = fork();
    if (!pid) {
        struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
        struct __user_cap_data_struct cap[2] = {};
        if (syscall(SYS_capset, &h, cap) || !umount2(b->target, 0) || errno != EPERM ||
            !mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL) || errno != EPERM)
            _exit(1);
        _exit(0);
    }
    CHECK(pid > 0 && waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(stat(b->bound, &s) == 0 && s.st_ino == ino);
    pid = fork();
    if (!pid)
        _exit(umount2(b->target, 0) ? 1 : 0);
    CHECK(pid > 0 && waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(stat(b->bound, &s) == -1 && errno == ENOENT);
    // A final binding remains active when the child exits. The parent
    // must continue to see the original target.
    CHECK(mount(b->source, b->target, NULL, MS_BIND, NULL) == 0);
    return 0;
}

static int proc_descriptor_modes(void) {
    char home[] = "/tmp/modes-XXXXXX", path[96], alias[96], fd_path[64], number[24];
    CHECK(mkdtemp(home));
    snprintf(path, sizeof(path), "%s/file", home);
    snprintf(alias, sizeof(alias), "%s/link", home);
    int data = open(path, O_CREAT | O_EXCL | O_RDWR, 0600);
    int meta = open(path, O_PATH | O_NOFOLLOW);
    int dir = open("/proc/self/fd", O_DIRECTORY | O_RDONLY);
    CHECK(data >= 0 && meta >= 0 && dir >= 0);
    struct stat s;
    CHECK(fchmod(meta, 0600) < 0 && errno == EBADF);
    snprintf(fd_path, sizeof(fd_path), "/proc/self/fd/%d", meta);
    CHECK(!chmod(fd_path, 0400) && !stat(path, &s) && (s.st_mode & 0777) == 0400);
    CHECK(!fstat(meta, &s) && (s.st_mode & 0777) == 0400);
    CHECK(open(path, O_WRONLY) < 0 && errno == EACCES);
    CHECK(write(data, "x", 1) == 1);
    CHECK(open(path, O_WRONLY | O_TRUNC) < 0 && errno == EACCES);
    CHECK(!stat(path, &s) && s.st_size == 1);
    CHECK(!chmod(fd_path, 0200));
    CHECK(open(path, O_RDONLY) < 0 && errno == EACCES);
    CHECK(open(path, O_RDWR) < 0 && errno == EACCES);
    snprintf(number, sizeof(number), "%d", meta);
    CHECK(!fchmodat(dir, number, 0600, 0) && !stat(path, &s) && (s.st_mode & 0777) == 0600);
    snprintf(fd_path, sizeof(fd_path), "/dev/fd/%d", data);
    CHECK(!chmod(fd_path, 0640) && !stat(path, &s) && (s.st_mode & 0777) == 0640);
    CHECK(!symlink("file", alias));
    int link = open(alias, O_PATH | O_NOFOLLOW);
    CHECK(link >= 0);
    snprintf(fd_path, sizeof(fd_path), "/proc/self/fd/%d", link);
    CHECK(chmod(fd_path, 0777) < 0 && errno == EOPNOTSUPP);
    CHECK(!stat(path, &s) && (s.st_mode & 0777) == 0640);
    CHECK(!close(link) && !unlink(alias) && !close(data) && !unlink(path));
    CHECK(!close(open(path, O_CREAT | O_EXCL | O_RDWR, 0600)));
    snprintf(fd_path, sizeof(fd_path), "/proc/self/fd/%d", meta);
    CHECK(chmod(fd_path, 0777) < 0 && errno == ENOENT);
    CHECK(!stat(path, &s) && (s.st_mode & 0777) == 0600);
    CHECK(!close(dir) && !close(meta) && !unlink(path) && !rmdir(home));
    puts("PROC DESCRIPTOR MODES PASS");
    return 0;
}

static int tmpfs_maps(void) {
    const char *path = "/newroot/mapped";
    const char *name = "/newroot/mapped/user";
    CHECK(!mkdir(path, 0700));
    CHECK(!mount("tmpfs", path, "tmpfs", MS_NOSUID | MS_NODEV, "size=12k"));
    // dconf creates a two-byte state file and shares its first byte.
    int file = open(name, O_CREAT | O_RDWR, 0600);
    CHECK(file >= 0 && pwrite(file, "x", 1, 1) == 1);
    volatile unsigned char *flag = mmap(NULL, 1, PROT_READ, MAP_SHARED, file, 0);
    CHECK(flag != MAP_FAILED && !*flag && pwrite(file, "y", 1, 0) == 1 && *flag == 'y');
    int other = open(name, O_RDWR);
    CHECK(other >= 0 && !ftruncate(file, 12288));
    volatile unsigned char *rw = mmap(NULL, 12288, PROT_READ | PROT_WRITE, MAP_SHARED, other, 0);
    CHECK(rw != MAP_FAILED && rw[0] == 'y' && rw[1] == 'x');
    rw[0] = 42;
    rw[8192] = 25;
    char ch;
    CHECK(*flag == 42 && pread(file, &ch, 1, 8192) == 1 && ch == 25);
    int reader = open(name, O_RDONLY);
    CHECK(reader >= 0);
    volatile unsigned char *ro = mmap(NULL, 1, PROT_READ, MAP_SHARED, reader, 8192);
    CHECK(ro != MAP_FAILED && *ro == 25);
    CHECK(mprotect((void *)ro, 1, PROT_READ | PROT_WRITE) < 0 && errno == EACCES);
    CHECK(ftruncate(file, 0) < 0 && errno == EBUSY);
    CHECK(!unlink(name) && !close(file) && !close(other) && !close(reader));
    CHECK(!munmap((void *)ro, 1) && !munmap((void *)flag, 1));
    CHECK(!munmap((void *)(rw + 4096), 4096));
    CHECK(!munmap((void *)rw, 4096));
    struct statfs fs;
    struct mount_attr attr = {.attr_set = MOUNT_ATTR_RDONLY};
    CHECK(!statfs(path, &fs) && !fs.f_bfree);
    CHECK(syscall(SYS_mount_setattr, AT_FDCWD, path, 0, &attr, sizeof attr) < 0 && errno == EBUSY);
    int gate[2], status;
    CHECK(!pipe(gate));
    int child = fork();
    CHECK(child >= 0);
    if (!child) {
        close(gate[1]);
        _exit(read(gate[0], &ch, 1) != 1 || rw[8192] != 25 || munmap((void *)(rw + 8192), 4096));
    }
    CHECK(!close(gate[0]) && !munmap((void *)(rw + 8192), 4096));
    CHECK(!statfs(path, &fs) && !fs.f_bfree);
    CHECK(write(gate[1], "x", 1) == 1 && !close(gate[1]));
    CHECK(waitpid(child, &status, 0) == child && !status);
    CHECK(!statfs(path, &fs) && fs.f_bfree == 3);
    CHECK(!syscall(SYS_mount_setattr, AT_FDCWD, path, 0, &attr, sizeof attr));
    CHECK(!umount(path) && !rmdir(path));
    puts("TMPFS SHARED MAPS PASS");
    return 0;
}

static int tmpfs_child(const char *covered) {
    CHECK(unshare(CLONE_NEWUSER | CLONE_NEWNS) == 0);
    CHECK(mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL) == 0);
    CHECK(mount("tmpfs", "/proc", "tmpfs", 0, NULL) < 0 && errno == EPERM);
    CHECK(mount("tmpfs", "/tmp", "tmpfs", 0, "bogus=1") < 0 && errno == EINVAL);
    CHECK(mount("tmpfs", "/tmp", "tmpfs", MS_RDONLY, NULL) < 0);
    CHECK(mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, NULL) == 0);
    CHECK(mount("devpts", "/tmp", "devpts", MS_NOSUID | MS_NOEXEC, "newinstance") < 0 && errno == EPERM);
    CHECK(!proc_descriptor_modes());
    CHECK(access(covered, F_OK) < 0 && errno == ENOENT);
    CHECK(chdir("/tmp") == 0 && !mkdir("newroot", 0755) && !mkdir("oldroot", 0755));
    CHECK(!mount("newroot", "newroot", NULL, MS_BIND | MS_REC | MS_SILENT | 0xc0ed0000UL, NULL));
    CHECK(!mkdir("newroot/data", 0700));
    CHECK(!mount("tmpfs", "newroot/data", "tmpfs", MS_NOEXEC, "mode=0750,size=8k,nr_inodes=5"));
    // Container builders walk existing parents with mkdirat, including
    // the parent component that names the root of a nested tmpfs.
    int parent = open("newroot", O_DIRECTORY);
    CHECK(parent >= 0 && mkdirat(parent, "data", 0700) < 0 && errno == EEXIST);
    CHECK(!close(parent) && mkdir("/tmp", 0700) < 0 && errno == EEXIST);
    struct stat s;
    struct statfs fs;
    CHECK(!stat("/tmp", &s) && (s.st_mode & 01777) == 01777);
    CHECK(!stat("newroot/data", &s) && (s.st_mode & 0777) == 0750);
    CHECK(!statfs("newroot/data", &fs) && fs.f_type == 0x01021994 && fs.f_blocks == 2 &&
          fs.f_bfree == 2 && fs.f_files == 5 && fs.f_ffree == 4 && (fs.f_flags & 14) == 14);
    int dir = open("newroot/data", O_RDONLY | O_DIRECTORY);
    int file = openat(dir, "file", O_CREAT | O_EXCL | O_RDWR, 0700);
    CHECK(dir >= 0 && file >= 0 && write(file, "abcd", 4) == 4);
    CHECK(access("newroot/data/file", X_OK) < 0 && errno == EACCES);
    CHECK(ftruncate(file, 8193) < 0 && errno == ENOSPC);
    CHECK(!ftruncate(file, 2) && !ftruncate(file, 8192));
    // LXE rejects mappings from noexec tmpfs until it can enforce the
    // execute restriction on later mprotect calls too.
    CHECK(mmap(NULL, 4096, PROT_READ | PROT_EXEC, MAP_PRIVATE, file, 0) == MAP_FAILED &&
          errno == EACCES);
    CHECK(mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, file, 0) == MAP_FAILED &&
          errno == EACCES);
    char buf[4096] = {0};
    CHECK(pread(file, buf, 4, 0) == 4 && !memcmp(buf, "ab\0\0", 4));
    CHECK(!fstatfs(file, &fs) && fs.f_bfree == 0 && fs.f_ffree == 3);
    CHECK(!fstat(file, &s) && s.st_size == 8192 && s.st_dev != 0);
    ino_t ino = s.st_ino;
    dev_t dev = s.st_dev;
    CHECK(!rename("newroot/data/file", "newroot/data/renamed"));
    CHECK(!symlink("renamed", "newroot/data/link"));
    CHECK(!fstatat(dir, "link", &s, 0) && s.st_ino == ino && s.st_dev == dev);
    CHECK(rename("newroot/data/link", "other") < 0 && errno == EXDEV);
    int info = open("/proc/self/mountinfo", O_RDONLY);
    CHECK(info >= 0 && read(info, buf, sizeof(buf)-1) > 0 && !close(info));
    CHECK(strstr(buf, " /tmp/newroot/data rw,nosuid,nodev,noexec") && strstr(buf, " - tmpfs tmpfs "));
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        if (unshare(CLONE_NEWNS) || stat("newroot/data/link", &s) ||
            s.st_ino != ino || umount2("newroot/data", MNT_DETACH) ||
            !stat("newroot/data/link", &s) || pread(file, buf, 2, 0) != 2 || memcmp(buf, "ab", 2))
            _exit(1);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(!unlink("newroot/data/link") && !unlink("newroot/data/renamed"));
    CHECK(!fstatfs(dir, &fs) && fs.f_bfree == 0 && fs.f_ffree == 3);
    CHECK(!ftruncate(file, 1) && !fstatfs(dir, &fs) && fs.f_bfree == 1);
    CHECK(!close(file) && !fstatfs(dir, &fs) && fs.f_bfree == 2 && fs.f_ffree == 4);
    file = openat(dir, "again", O_CREAT | O_RDWR, 0600);
    CHECK(file >= 0 && write(file, "xyz", 3) == 3);
    int pinned = open("/tmp", O_PATH | O_DIRECTORY);
    CHECK(pinned >= 0 && umount("newroot/data") < 0 && errno == EBUSY);
    CHECK(!close(dir) && !chdir("/") && !umount2("/tmp", MNT_DETACH));
    CHECK(!fstatfs(pinned, &fs) && fs.f_type == 0x01021994);
    CHECK(openat(pinned, covered + 5, O_RDONLY) < 0 && !close(pinned));
    CHECK(!access(covered, F_OK));
    CHECK(pread(file, buf, 3, 0) == 3 && !memcmp(buf, "xyz", 3));
    CHECK(!fstatfs(file, &fs) && fs.f_bfree == 1 && !close(file));
    return 0;
}

static int stacked_pivot_child(const char *covered) {
    CHECK(!unshare(CLONE_NEWNS));
    int oldroot = open("/", O_DIRECTORY | O_RDONLY);
    int oldpath = open("/", O_DIRECTORY | O_PATH);
    CHECK(oldroot >= 0 && oldpath >= 0 && !mkdir("stage-only", 0700));
    CHECK(!chdir("/newroot") && !syscall(SYS_pivot_root, ".", "."));
    struct stat s;
    CHECK(!stat(covered, &s) && stat("/stage-only", &s) < 0);
    CHECK(!fchdir(oldpath) && !fchdir(oldroot));
    CHECK(!stat("stage-only", &s) && stat("/stage-only", &s) < 0);
    CHECK(!umount2(".", MNT_DETACH) && !chdir("/"));
    CHECK(!stat(covered, &s) && !stat("/proc/self", &s));
    CHECK(open("/dev/null", O_RDONLY) < 0 && fchdir(oldroot) < 0 && !close(oldroot));
    CHECK(fchdir(oldpath) < 0 && !close(oldpath));
    puts("STACKED PIVOT PASS");
    return 0;
}

static int nested_tmpfs_child(void) {
    CHECK(!unshare(CLONE_NEWNS));
    char source[] = "/oldroot/tmp/overlay-XXXXXX", disk[96], moved[96], fd_name[64];
    CHECK(mkdtemp(source));
    snprintf(disk, sizeof(disk), "%s/covered", source);
    snprintf(moved, sizeof(moved), "%s/moved", source);
    CHECK(!mkdir(disk, 0700));
    CHECK(!mkdir("newroot/parent", 0700));
    CHECK(!mount(source, "newroot/parent", NULL, MS_BIND | MS_REC, NULL));
    const char *path = "/newroot/parent/covered";
    int target = open(path, O_PATH | O_DIRECTORY);
    CHECK(target >= 0);
    snprintf(fd_name, sizeof(fd_name), "/proc/self/fd/%d", target);
    CHECK(!mount("tmpfs", fd_name, "tmpfs", MS_NOSUID | MS_NODEV, "size=4096,mode=0700"));
    CHECK(!close(target));
    // Stacking must preserve the namespace root and bring back child mounts.
    CHECK(mount("tmpfs", "/", "tmpfs", 0, NULL) == -1 && errno == EPERM);
    CHECK(!mount("tmpfs", "/newroot/parent", "tmpfs", 0, NULL));
    CHECK(access(path, F_OK) == -1 && errno == ENOENT);
    CHECK(!umount2("/newroot/parent", MNT_DETACH) && !access(path, F_OK));
    CHECK(rename(disk, moved) < 0 && errno == EBUSY);
    CHECK(rmdir(disk) < 0 && errno == EBUSY);
    const char *data = "/newroot/parent/covered/data";
    int file = open(data, O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(file >= 0 && write(file, "r", 1) == 1);
    CHECK(ftruncate(file, 4097) < 0 && errno == ENOSPC);

    // A second tmpfs at the same path hides the first until one detach.
    const char *upper = "/newroot/parent/covered/upper";
    CHECK(!mount("tmpfs", path, "tmpfs", 0, NULL));
    CHECK(access(data, F_OK) == -1 && errno == ENOENT);
    int top = open(upper, O_CREAT | O_EXCL | O_WRONLY, 0600);
    CHECK(top >= 0 && write(top, "u", 1) == 1 && !close(top));
    CHECK(!umount2(path, MNT_DETACH));
    CHECK(access(upper, F_OK) == -1 && errno == ENOENT);
    int lower = open(data, O_RDONLY);
    char restored;
    CHECK(lower >= 0 && read(lower, &restored, 1) == 1 && restored == 'r' && !close(lower));

    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWNS) && !umount2(path, MNT_DETACH));
        CHECK(access(data, F_OK) < 0 && errno == ENOENT);
        CHECK(rename(disk, moved) < 0 && errno == EBUSY);
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(!access(data, F_OK) && !umount2(path, MNT_DETACH));
    CHECK(access(data, F_OK) < 0 && errno == ENOENT);
    CHECK(!rename(disk, moved) && !rmdir(moved));
    char byte;
    CHECK(pread(file, &byte, 1, 0) == 1 && byte == 'r' && !close(file));
    CHECK(!umount2("newroot/parent", MNT_DETACH) && !rmdir(source));
    puts("NESTED TMPFS PASS");
    return 0;
}

static int shm_alias_child(void) {
    CHECK(!unshare(CLONE_NEWNS));
    struct statfs fs;
    CHECK(!statfs("/oldroot/dev/shm", &fs) && fs.f_type == 0x01021994 && (fs.f_flags & 6) == 6);
    CHECK(!mkdir("/newroot/shm-alias", 0700));
    CHECK(!mount("/oldroot/dev/shm", "/newroot/shm-alias", NULL, MS_BIND | MS_REC, NULL));
    char name[] = "/oldroot/dev/shm/test-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && write(fd, "A", 1) == 1 && !close(fd));
    char alias[96];
    snprintf(alias, sizeof(alias), "/newroot/shm-alias/%s", strrchr(name, '/') + 1);
    struct stat a, b;
    CHECK(!stat(name, &a) && !stat(alias, &b) && a.st_dev == b.st_dev && a.st_ino == b.st_ino);
    CHECK(!mount("none", "/newroot/shm-alias", NULL,
                 MS_BIND | MS_REMOUNT | MS_RDONLY | MS_NODEV | MS_NOSUID, NULL));
    CHECK(!statfs(alias, &fs) && (fs.f_flags & 7) == 7);
    CHECK(open(alias, O_WRONLY) < 0 && errno == EROFS);
    fd = open(name, O_WRONLY);
    CHECK(fd >= 0 && write(fd, "B", 1) == 1 && !close(fd));
    fd = open(alias, O_RDONLY);
    char data;
    CHECK(fd >= 0 && read(fd, &data, 1) == 1 && data == 'B' && !close(fd));
    CHECK(!umount2("/newroot/shm-alias", MNT_DETACH));
    CHECK(stat(alias, &a) < 0 && errno == ENOENT && !unlink(name));
    puts("SHM MOUNT ALIAS PASS");
    return 0;
}

static int recursive_bind_child(const char *covered) {
    CHECK(!unshare(CLONE_NEWNS));
    int source = open("oldroot", O_PATH | O_DIRECTORY);
    int target = open("newroot", O_PATH | O_DIRECTORY);
    CHECK(source >= 0 && target >= 0);
    char src[64], dst[64], path[128];
    snprintf(src, sizeof(src), "/proc/self/fd/%d", source);
    snprintf(dst, sizeof(dst), "/proc/self/fd/%d", target);
    CHECK(!mount(src, dst, NULL, MS_SILENT | MS_BIND | MS_REC, NULL));
    CHECK(!close(source) && !close(target));
    struct stat s;
    snprintf(path, sizeof(path), "/newroot%s", covered);
    CHECK(!stat(path, &s) && !stat("/newroot/proc/self", &s));
    unsigned long flags = MS_BIND | MS_REMOUNT | MS_SILENT | MS_NOSUID | MS_NODEV | MS_RELATIME;
    CHECK(mount("none", "newroot", NULL, flags | MS_NOEXEC, NULL) < 0);
    CHECK(!mount("none", "newroot", NULL, flags, NULL));
    CHECK(mount("none", "newroot", NULL, flags & ~MS_NODEV, NULL) < 0);
    struct statfs fs;
    CHECK(!statfs("newroot", &fs) && (fs.f_flags & 6) == 6);
    CHECK(open("/newroot/dev/null", O_RDONLY) < 0);
    CHECK(!umount2("oldroot", MNT_DETACH));
    CHECK(!stat(path, &s) && !stat("/newroot/proc/self", &s));
    CHECK(!statfs("/newroot/dev/shm", &fs) && fs.f_type == 0x01021994);
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(stacked_pivot_child(covered));
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(!umount2("newroot", MNT_DETACH));
    CHECK(stat(path, &s) < 0 && !statfs("newroot", &fs) && fs.f_type == 0x01021994);
    puts("RECURSIVE BIND PASS");
    return 0;
}

static int mount_attributes(void) {
    const unsigned recursive = 0x8000; // AT_RECURSIVE
    char source[] = "/oldroot/tmp/attrs-XXXXXX", child[128];
    CHECK(mkdtemp(source));
    snprintf(child, sizeof(child), "/newroot/etc%s", strrchr(source, '/'));
    CHECK(!mount("/oldroot/tmp", child, NULL, MS_BIND, NULL));
    int parent = open("/newroot/etc", O_PATH | O_DIRECTORY);
    unsigned flags = AT_EMPTY_PATH | recursive;
    struct {
        struct mount_attr attr;
        unsigned long long extra;
    } buf = { .attr.attr_set = MOUNT_ATTR_NOSUID, .extra = 1 };
    CHECK(parent >= 0);
    CHECK(syscall(SYS_mount_setattr, -1, "", flags, &buf.attr, 32) == -1 && errno == EBADF);
    CHECK(syscall(SYS_mount_setattr, parent, "", 0, &buf.attr, 32) == -1 && errno == ENOENT);
    CHECK(syscall(SYS_mount_setattr, parent, "", flags, &buf.attr, 31) == -1 && errno == EINVAL);
    CHECK(syscall(SYS_mount_setattr, parent, "", flags, &buf, sizeof(buf)) == -1 && errno == E2BIG);
    buf.extra = 0;
    CHECK(!syscall(SYS_mount_setattr, AT_FDCWD, child, 0, &buf, sizeof(buf)));
    struct statfs fs;
    CHECK(!statfs(child, &fs) && (fs.f_flags & 7) == 2);
    CHECK(!statfs("/newroot/etc", &fs) && !(fs.f_flags & 7));
    buf.attr.attr_set = MOUNT_ATTR_RDONLY;
    buf.attr.attr_clr = MOUNT_ATTR_NOSUID;
    CHECK(syscall(SYS_mount_setattr, parent, "", flags, &buf.attr, 32) == -1 && errno == EPERM);
    CHECK(!statfs("/newroot/etc", &fs) && !(fs.f_flags & 7));
    buf.attr.attr_set = MOUNT_ATTR_NOSUID | MOUNT_ATTR_NODEV | MOUNT_ATTR_RDONLY;
    buf.attr.attr_clr = 0;
    CHECK(!syscall(SYS_mount_setattr, parent, "", flags, &buf.attr, 32));
    CHECK(!statfs("/newroot/etc", &fs) && (fs.f_flags & 7) == 7);
    CHECK(!statfs(child, &fs) && (fs.f_flags & 7) == 7);
    CHECK(!close(parent) && !umount2(child, MNT_DETACH) && !rmdir(source));
    puts("MOUNT ATTRIBUTES PASS");
    return 0;
}

static int mount_capacity_child(void) {
    CHECK(!unshare(CLONE_NEWNS));
    char name[64];
    int count = 0;
    for (; count < 512; ++count) {
        snprintf(name, sizeof name, "/newroot/slot-%d", count);
        CHECK(!mkdir(name, 0700));
        if (mount("/oldroot/tmp", name, NULL, MS_BIND, NULL)) break;
    }
    // Include the existing pivot roots and proc mounts in the quota.
    CHECK(count > 128 && count < 512 && errno == ENOMEM);
    CHECK(!umount2("/newroot/slot-0", MNT_DETACH));
    CHECK(!mount("/oldroot/tmp", name, NULL, MS_BIND, NULL));
    // procfs children under disk roots must never collide with bind IDs.
    int fd = open("/proc/self/mountinfo", O_RDONLY);
    CHECK(fd >= 0);
    static char lines[128 * 1024];
    size_t off = 0;
    ssize_t n;
    while ((n = read(fd, lines + off, sizeof lines - off - 1)) > 0) off += n;
    CHECK(!n && off < sizeof lines - 1 && !close(fd));
    unsigned char seen[2048] = {0};
    int mounts = 0;
    for (char *line = strtok(lines, "\n"); line; line = strtok(NULL, "\n")) {
        unsigned long id = strtoul(line, NULL, 10);
        CHECK(id && id < sizeof seen && !seen[id]);
        seen[id] = 1;
        if (strstr(line, " /newroot/slot-")) ++mounts;
    }
    CHECK(mounts == count && !rmdir("/newroot/slot-0"));
    while (count) {
        snprintf(name, sizeof name, "/newroot/slot-%d", count--);
        CHECK(!umount2(name, MNT_DETACH) && !rmdir(name));
    }
    puts("MOUNT CAPACITY PASS");
    return 0;
}

static int file_bind_child(const char *covered) {
    CHECK(!unshare(CLONE_NEWNS));
    char source[128], src[64], dst[64];
    snprintf(source, sizeof source, "/oldroot%s", covered);
    const char *target = "/newroot/mounted-file";
    int from = open(source, O_PATH);
    int to = open(target, O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(from >= 0 && to >= 0 && write(to, "Z", 1) == 1 && !close(to));
    to = open(target, O_PATH);
    CHECK(to >= 0);
    snprintf(src, sizeof src, "/proc/self/fd/%d", from);
    snprintf(dst, sizeof dst, "/proc/self/fd/%d", to);
    CHECK(mount(src, "/newroot", NULL, MS_BIND, NULL) < 0 && errno == ENOTDIR);
    CHECK(!mount(src, dst, NULL, MS_SILENT | MS_BIND | MS_REC, NULL));
    CHECK(!close(from) && !close(to));
    struct stat a, b;
    CHECK(!stat(target, &a) && !stat(source, &b) && S_ISREG(a.st_mode));
    CHECK(a.st_dev == b.st_dev && a.st_ino == b.st_ino);
    int fd = open(target, O_WRONLY);
    CHECK(fd >= 0 && write(fd, "F", 1) == 1 && !close(fd));
    char value;
    fd = open(source, O_RDONLY);
    CHECK(fd >= 0 && read(fd, &value, 1) == 1 && value == 'F' && !close(fd));
    CHECK(unlink(target) < 0 && errno == EBUSY);
    CHECK(!mount("none", target, NULL, MS_BIND | MS_REMOUNT | MS_RDONLY | MS_NODEV, NULL));
    CHECK(open(target, O_WRONLY) < 0 && errno == EROFS);
    CHECK(truncate(target, 0) < 0 && errno == EROFS);
    fd = open(source, O_WRONLY);
    CHECK(fd >= 0 && write(fd, "G", 1) == 1 && !close(fd));
    fd = open(target, O_RDONLY);
    CHECK(fd >= 0 && read(fd, &value, 1) == 1 && value == 'G' && !close(fd));
    // Drop a namespace copy. The parent's binding still pins the file.
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWNS) && !umount2(target, MNT_DETACH));
        CHECK(unlink(source) < 0 && errno == EBUSY);
        char replacement[160];
        snprintf(replacement, sizeof replacement, "%s-new", source);
        fd = open(replacement, O_CREAT | O_EXCL | O_RDWR, 0600);
        CHECK(fd >= 0 && !close(fd));
        CHECK(rename(replacement, source) < 0 && errno == EBUSY);
        CHECK(!unlink(replacement));
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(!umount2(target, MNT_DETACH));
    fd = open(target, O_RDONLY);
    CHECK(fd >= 0 && read(fd, &value, 1) == 1 && value == 'Z' && !close(fd));
    CHECK(!unlink(target));
    puts("REGULAR FILE BIND PASS");
    return 0;
}

static int readonly_bind_child(const char *covered) {
    CHECK(!unshare(CLONE_NEWNS));
    CHECK(!mkdir("newroot/etc", 0755) && !mkdir("newroot/proc", 0755));
    CHECK(!symlink("etc", "newroot/through"));
    int source = open("oldroot/tmp", O_PATH | O_DIRECTORY);
    int target = open("newroot/etc", O_PATH | O_DIRECTORY);
    CHECK(source >= 0 && target >= 0);
    char src[64], dst[64], path[128], through[128];
    snprintf(src, sizeof(src), "/proc/self/fd/%d", source);
    snprintf(dst, sizeof(dst), "/proc/self/fd/%d", target);
    CHECK(!mount(src, dst, NULL, MS_SILENT | MS_BIND | MS_REC, NULL));
    CHECK(!close(source) && !close(target));
    CHECK(!mount_attributes());
    unsigned long flags = MS_BIND | MS_REMOUNT | MS_SILENT | MS_NOSUID | MS_NODEV | MS_RELATIME;
    CHECK(!mount("none", "newroot/etc", NULL, flags | MS_RDONLY, NULL));
    CHECK(mount("none", "newroot/etc", NULL, flags, NULL) < 0 && errno == EPERM);
    source = open("oldroot/proc", O_PATH | O_DIRECTORY);
    target = open("newroot/proc", O_PATH | O_DIRECTORY);
    CHECK(source >= 0 && target >= 0);
    snprintf(src, sizeof(src), "/proc/self/fd/%d", source);
    snprintf(dst, sizeof(dst), "/proc/self/fd/%d", target);
    CHECK(!mount(src, dst, NULL, MS_BIND | MS_REC | MS_SILENT, NULL));
    CHECK(!close(source) && !close(target));
    snprintf(path, sizeof(path), "/newroot/etc/%s", covered + 5);
    snprintf(through, sizeof(through), "/newroot/through/%s", covered + 5);
    struct statfs fs;
    CHECK(!statfs(path, &fs) && (fs.f_flags & 7) == 7);
    CHECK(access(path, W_OK) < 0 && errno == EROFS);
    CHECK(open(path, O_WRONLY) < 0 && errno == EROFS);
    CHECK(open(through, O_RDWR) < 0 && errno == EROFS);
    CHECK(unlink(through) < 0 && errno == EROFS);
    CHECK(rename(path, "/newroot/etc/renamed") < 0 && errno == EROFS);
    CHECK(chmod(path, 0777) < 0 && errno == EROFS);
    CHECK(chown(through, -1, -1) < 0 && errno == EROFS);
    CHECK(truncate(path, 0) < 0 && errno == EROFS);
    CHECK(mkdir("newroot/etc/d", 0700) < 0 && errno == EROFS);
    CHECK(mkfifo("newroot/etc/p", 0600) < 0 && errno == EROFS);
    CHECK(symlink("p", "newroot/through/l") < 0 && errno == EROFS);
    int dir = open("/newroot/etc", O_RDONLY | O_DIRECTORY);
    CHECK(dir >= 0 && openat(dir, covered + 5, O_WRONLY) < 0 && errno == EROFS);
    int fd = open(path, O_RDONLY);
    CHECK(fd >= 0 && fchmod(fd, 0777) < 0 && errno == EROFS);
    CHECK(fd >= 0 && mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0) == MAP_FAILED &&
          errno == EACCES);
    void *view = mmap(NULL, 4096, PROT_READ, MAP_SHARED, fd, 0);
    CHECK(view != MAP_FAILED && mprotect(view, 4096, PROT_READ | PROT_WRITE) < 0 && errno == EACCES);
    view = mremap(view, 4096, 8192, MREMAP_MAYMOVE);
    CHECK(view != MAP_FAILED && mprotect(view, 8192, PROT_WRITE) < 0 && errno == EACCES);
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        if (syscall(SYS_pivot_root, "/newroot", "/newroot") != -1 || errno != EBUSY)
            _exit(1);
        _exit(mprotect(view, 4096, PROT_WRITE) < 0 && errno == EACCES ? 0 : 1);
    }
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(!munmap(view, 8192) && !close(fd));
    snprintf(src, sizeof(src), "/oldroot%s", covered);
    fd = open(src, O_WRONLY);
    CHECK(fd >= 0 && write(fd, "Z", 1) == 1 && !close(fd));
    CHECK(!umount2("oldroot", MNT_DETACH));
    int old = open("/", O_DIRECTORY | O_RDONLY);
    CHECK(old >= 0 && !chdir("newroot") && !syscall(SYS_pivot_root, ".", "."));
    CHECK(!fchdir(old) && !umount2(".", MNT_DETACH) && !close(old) && !chdir("/"));
    snprintf(path, sizeof(path), "/etc/%s", covered + 5);
    CHECK(openat(dir, covered + 5, O_WRONLY) < 0 && errno == EROFS && !close(dir));
    fd = open(path, O_RDONLY);
    char value = 0;
    CHECK(fd >= 0 && read(fd, &value, 1) == 1 && value == 'Z' && !close(fd));
    CHECK(open(path, O_WRONLY) < 0 && errno == EROFS);
    CHECK(!statfs("/", &fs) && fs.f_type == 0x01021994);
    fd = open("/proc/self/mountinfo", O_RDONLY);
    char info[2048] = {0};
    CHECK(fd >= 0 && read(fd, info, sizeof(info)-1) > 0 && !close(fd));
    CHECK(strstr(info, " /tmp /etc ro,nosuid,nodev"));
    puts("READONLY SUBTREE PASS");
    return 0;
}

static int readonly_tmpfs_child(void) {
    CHECK(!unshare(CLONE_NEWNS));
    CHECK(!tmpfs_maps());
    const char *path = "/newroot/cache";
    CHECK(!mkdir(path, 0700) && !mount("tmpfs", path, "tmpfs", 0, NULL));
    int parent = open(path, O_PATH | O_DIRECTORY);
    CHECK(parent >= 0 && !mkdirat(parent, "nested", 0700));
    CHECK(!mkdirat(parent, "alias", 0700));
    CHECK(!mount("tmpfs", "/newroot/cache/nested", "tmpfs", MS_NOEXEC, NULL));
    int write_fd = openat(parent, "nested/item", O_CREAT | O_WRONLY, 0600);
    CHECK(write_fd >= 0 && write(write_fd, "X", 1) == 1);
    int read_fd = openat(parent, "nested/item", O_RDONLY);
    CHECK(read_fd >= 0);
    int duplicate = dup(write_fd);
    CHECK(duplicate >= 0 && !close(write_fd));
    struct mount_attr attr = {.attr_set = MOUNT_ATTR_RDONLY};
    int flags = AT_EMPTY_PATH | AT_RECURSIVE;
    CHECK(syscall(SYS_mount_setattr, parent, "", flags, &attr, sizeof attr) < 0 && errno == EBUSY);
    // The failed recursive operation must leave even the first mount writable.
    struct statfs fs;
    CHECK(!fstatfs(parent, &fs) && !(fs.f_flags & 1) && !close(duplicate));
    CHECK(!syscall(SYS_mount_setattr, parent, "", flags, &attr, sizeof attr));
    CHECK(!fstatfs(parent, &fs) && (fs.f_flags & 7) == 7);
    CHECK(!fstatfs(read_fd, &fs) && (fs.f_flags & 15) == 15);
    CHECK(!statfs("/newroot/cache/nested", &fs) && (fs.f_flags & 15) == 15);
    const char *alias = "/newroot/cache/alias";
    CHECK(!mount(alias, alias, NULL, MS_BIND, NULL));
    CHECK(!statfs(alias, &fs) && (fs.f_flags & 7) == 7);
    CHECK(access(alias, W_OK) < 0 && errno == EROFS);
    CHECK(mkdirat(parent, "alias/new", 0755) < 0 && errno == EROFS);
    CHECK(mkdirat(parent, "other", 0700) < 0 && errno == EROFS);
    CHECK(symlinkat("nested", parent, "link") < 0 && errno == EROFS);
    CHECK(openat(parent, "nested/item", O_WRONLY) < 0 && errno == EROFS);
    CHECK(openat(parent, "new", O_CREAT | O_TRUNC | O_RDWR, 0600) < 0 && errno == EROFS);
    CHECK(unlinkat(parent, "nested/item", 0) < 0 && errno == EROFS);
    CHECK(renameat(parent, "nested/item", parent, "nested/renamed") < 0 && errno == EROFS);
    CHECK(fchmod(read_fd, 0700) < 0 && errno == EROFS);
    CHECK(truncate("/newroot/cache/nested/item", 0) < 0 && errno == EROFS);
    CHECK(access("/newroot/cache/nested/item", W_OK) < 0 && errno == EROFS);
    attr.attr_set = 0;
    attr.attr_clr = MOUNT_ATTR_RDONLY;
    CHECK(syscall(SYS_mount_setattr, parent, "", flags, &attr, sizeof attr) < 0 && errno == EPERM);
    int info = open("/proc/self/mountinfo", O_RDONLY);
    char lines[4096] = {0};
    CHECK(info >= 0 && read(info, lines, sizeof lines - 1) > 0 && !close(info));
    CHECK(strstr(lines, " /newroot/cache ro,nosuid,nodev"));
    CHECK(strstr(lines, " /newroot/cache/nested ro,nosuid,nodev,noexec"));
    CHECK(!close(parent) && !umount2(path, MNT_DETACH) && !rmdir(path));
    char value;
    CHECK(read(read_fd, &value, 1) == 1 && value == 'X' && !close(read_fd));
    puts("READONLY TMPFS PASS");
    return 0;
}

static int ram_file_bind_child(void) {
    CHECK(!unshare(CLONE_NEWNS));
    char tmp[] = "/payload-XXXXXX", src[64], dst[64], data[8] = {0};
    const char *path = "/newroot/payload";
    int file = mkstemp(tmp);
    CHECK(file >= 0 && write(file, "abcd", 4) == 4);
    struct stat s, alias;
    struct statfs fs;
    CHECK(!fstat(file, &s));
    CHECK(!close(open(path, O_CREAT | O_EXCL | O_RDWR, 0600)));
    int target = open(path, O_PATH);
    CHECK(target >= 0);
    snprintf(src, sizeof(src), "/proc/self/fd/%d", file);
    snprintf(dst, sizeof(dst), "/proc/self/fd/%d", target);
    CHECK(!mount(src, dst, NULL, MS_SILENT | MS_BIND | MS_REC, NULL));
    CHECK(!close(target));
    CHECK(!stat(path, &alias) && alias.st_dev == s.st_dev && alias.st_ino == s.st_ino);
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWNS));
        struct mount_attr attr = {.attr_set = MOUNT_ATTR_RDONLY};
        int fd = open(path, O_PATH);
        CHECK(fd >= 0 && !syscall(SYS_mount_setattr, fd, "", AT_EMPTY_PATH, &attr, sizeof(attr)));
        CHECK(!close(fd) && open(path, O_RDWR) < 0 && errno == EROFS);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    int writable = open(path, O_WRONLY);
    CHECK(writable >= 0 && write(writable, "P", 1) == 1);
    CHECK(pread(file, data, 4, 0) == 4 && !memcmp(data, "Pbcd", 4));
    const unsigned long flags = MS_BIND | MS_REMOUNT | MS_NOSUID | MS_NODEV;
    int duplicate = dup(writable);
    CHECK(duplicate >= 0 && !close(writable));
    CHECK(mount("none", path, NULL, flags | MS_RDONLY, NULL) < 0 && errno == EBUSY);
    CHECK(!close(duplicate));
    CHECK(!mount("none", path, NULL, flags | MS_RDONLY, NULL));
    CHECK(mount("none", path, NULL, flags, NULL) < 0 && errno == EPERM);
    CHECK(open(path, O_RDWR) < 0 && errno == EROFS);
    CHECK(open(path, O_RDONLY | O_TRUNC) < 0 && errno == EROFS);
    CHECK(truncate(path, 0) < 0 && errno == EROFS);
    CHECK(chmod(path, 0777) < 0 && errno == EROFS);
    CHECK(utimensat(AT_FDCWD, path, NULL, 0) < 0 && errno == EROFS);
    CHECK(!statfs(path, &fs) && (fs.f_flags & 7) == 7);
    int reader = open(path, O_RDONLY);
    CHECK(reader >= 0 && !fstatfs(reader, &fs) && (fs.f_flags & 7) == 7);
    CHECK(fchmod(reader, 0777) < 0 && errno == EROFS);
    CHECK(!unlink(tmp) && write(file, "x", 1) == 1 && !close(file));
    CHECK(!close(open(tmp, O_CREAT | O_EXCL | O_RDWR, 0600)) && !unlink(tmp));
    CHECK(!stat(path, &alias) && alias.st_ino == s.st_ino && alias.st_size == 5);
    CHECK(!umount2(path, MNT_DETACH));
    CHECK(!stat(path, &alias) && alias.st_ino != s.st_ino && alias.st_size == 0);
    CHECK(read(reader, data, 5) == 5 && !memcmp(data, "Pbcdx", 5));
    CHECK(!close(reader) && !unlink(path));
    puts("TMPFS FILE BIND PASS");
    return 0;
}

static int socket_bind_child(void) {
    CHECK(!unshare(CLONE_NEWNS));
    char home[] = "/oldroot/tmp/bind-ipc-XXXXXX";
    CHECK(mkdtemp(home));
    struct sockaddr_un a = {.sun_family=AF_UNIX};
    snprintf(a.sun_path, sizeof(a.sun_path), "%s/bus", home);
    int listener = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0);
    CHECK(listener >= 0 && !bind(listener, (struct sockaddr *)&a, sizeof(a)));
    CHECK(!listen(listener, 3));
    char resolved[4096], src[64], dst[64];
    CHECK(readlink(a.sun_path, resolved, sizeof(resolved)) < 0 && errno == EINVAL);
    CHECK(realpath(a.sun_path, resolved) && !strcmp(resolved, a.sun_path));
    CHECK(open(a.sun_path, O_DIRECTORY | O_PATH) < 0 && errno == ENOTDIR);
    int source = open(a.sun_path, O_PATH | O_CLOEXEC);
    struct stat s;
    CHECK(source >= 0 && !fstat(source, &s) && S_ISSOCK(s.st_mode));
    ino_t ino = s.st_ino;
    const char *path = "/newroot/bus";
    CHECK(!close(open(path, O_CREAT | O_EXCL | O_RDWR, 0600)));
    int target = open(path, O_PATH | O_CLOEXEC);
    CHECK(target >= 0);
    snprintf(src, sizeof(src), "/proc/self/fd/%d", source);
    snprintf(dst, sizeof(dst), "/proc/self/fd/%d", target);
    CHECK(mount(src, "/newroot", NULL, MS_BIND, NULL) < 0 && errno == ENOTDIR);
    CHECK(!mount(src, dst, NULL, MS_SILENT | MS_BIND | MS_REC, NULL));
    CHECK(!close(target));
    CHECK(!stat(path, &s) && S_ISSOCK(s.st_mode) && s.st_ino == ino);
    CHECK(!chmod(path, 0600) && !fstat(source, &s) && (s.st_mode & 0777) == 0600);
    CHECK(!chown(path, -1, -1));
    CHECK(!fstat(source, &s) && s.st_ino == ino);
    CHECK(chown(path, 65536, -1) < 0 && errno == EINVAL);
    CHECK(chown(path, 0, -1) < 0 && errno == EPERM);
    CHECK(!mount("none", path, NULL, MS_BIND | MS_REMOUNT | MS_RDONLY | MS_NODEV | MS_NOSUID, NULL));
    CHECK(chmod(path, 0777) < 0 && errno == EROFS);
    CHECK(chown(path, -1, -1) < 0 && errno == EROFS);
    CHECK(!unlink(a.sun_path));
    int other = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0);
    CHECK(other >= 0 && !bind(other, (struct sockaddr *)&a, sizeof(a)));
    CHECK(!listen(other, 2));
    CHECK(!stat(a.sun_path, &s) && s.st_ino != ino);
    CHECK(!fstat(source, &s) && s.st_ino == ino);
    CHECK(mount(src, path, NULL, MS_BIND, NULL) < 0 && errno == ENOENT);
    CHECK(!unlink(a.sun_path) && !rmdir(home));
    CHECK(!close(source) && !umount2("/oldroot", MNT_DETACH));
    CHECK(!chdir("/newroot") && !syscall(SYS_pivot_root, ".", "."));
    strcpy(a.sun_path, "/bus");
    int client = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(client >= 0 && !connect(client, (struct sockaddr *)&a, sizeof(a)));
    CHECK(accept(other, NULL, NULL) < 0 && errno == EAGAIN);
    int peer = accept(listener, NULL, NULL);
    CHECK(peer >= 0 && !close(other) && !close(listener));
    CHECK(write(client, "bus", 3) == 3 && read(peer, resolved, 3) == 3 && !memcmp(resolved, "bus", 3));
    CHECK(!close(peer) && !close(client));
    CHECK(!stat("/bus", &s) && S_ISSOCK(s.st_mode) && s.st_ino == ino);
    client = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(client >= 0 && connect(client, (struct sockaddr *)&a, sizeof(a)) < 0 && errno == ECONNREFUSED);
    CHECK(!close(client) && !umount2("/bus", MNT_DETACH));
    CHECK(!stat("/bus", &s) && S_ISREG(s.st_mode));
    puts("SOCKET BIND PASS");
    return 0;
}

static int pivot_child(const char *covered) {
    CHECK(syscall(SYS_pivot_root, "/tmp", "/tmp/old") < 0 && errno == EPERM);
    CHECK(!unshare(CLONE_NEWUSER | CLONE_NEWNS));
    int disk = open("/tmp", O_DIRECTORY | O_RDONLY);
    int proc = open("/proc", O_PATH);
    CHECK(disk >= 0 && proc >= 0);
    CHECK(!mount("tmpfs", "/tmp", "tmpfs", MS_NODEV | MS_NOSUID, NULL));
    CHECK(!chdir("/tmp") && !mkdir("newroot", 0755) && !mkdir("oldroot", 0755));
    CHECK(!mount("newroot", "newroot", NULL, MS_BIND | MS_REC | MS_SILENT | 0xc0ed0000UL, NULL));
    struct stat s;
    CHECK(!stat(".", &s));
    dev_t dev = s.st_dev;
    CHECK(syscall(SYS_pivot_root, "/tmp", "/") < 0);
    CHECK(syscall(SYS_pivot_root, "/tmp", "newroot") < 0 && errno == EINVAL);
    CHECK(syscall(SYS_pivot_root, "/tmp", "oldroot") == 0);
    char path[128];
    CHECK(getcwd(path, sizeof(path)) && !strcmp(path, "/") && !chdir("/"));
    CHECK(!stat("/", &s) && s.st_dev == dev && !stat("/newroot", &s) && s.st_dev == dev);
    CHECK(stat(covered, &s) < 0 && stat("/proc/self", &s) < 0 && stat("/dev/null", &s) < 0);
    snprintf(path, sizeof(path), "/oldroot%s", covered);
    CHECK(!stat(path, &s) && s.st_dev != dev);
    int fd = openat(disk, covered + 5, O_RDONLY);
    CHECK(fd >= 0 && !close(fd));
    CHECK(!stat("oldroot/proc/self", &s));
    int current = open("/", O_DIRECTORY | O_RDONLY);
    CHECK(current >= 0 && openat(current, "proc", O_PATH) < 0 && errno == ENOENT);
    int old = open("/oldroot", O_PATH | O_DIRECTORY);
    CHECK(old >= 0);
    int source = openat(old, "proc", O_PATH | O_CLOEXEC);
    CHECK(source >= 0 && !fstat(source, &s) && S_ISDIR(s.st_mode));
    CHECK(!fstatat(old, "proc/sys", &s, 0) && S_ISDIR(s.st_mode));
    struct statx sx;
    CHECK(!statx(old, "proc/sys", 0, STATX_BASIC_STATS, &sx) && sx.stx_ino == s.st_ino);
    CHECK(faccessat(old, "proc/sys", W_OK, 0) < 0 && errno == EACCES);
    char link[128], fd_path[64];
    CHECK(readlinkat(old, "proc/self", link, sizeof(link)) > 0);
    CHECK(!close(old));
    int mounted = openat(proc, "self/mountinfo", O_CLOEXEC | O_RDONLY);
    CHECK(mounted >= 0 && !close(mounted) && !close(proc));
    CHECK(!mkdir("proc", 0755));
    CHECK(!mount("oldroot/proc", "proc", NULL, MS_SILENT | MS_BIND | MS_REC, NULL));
    CHECK(!stat("/proc/self", &s));
    int alias = openat(current, "proc", O_PATH);
    CHECK(alias >= 0 && !close(current));
    CHECK(!faccessat(alias, "sys", R_OK | X_OK, 0));
    CHECK(faccessat(alias, "sys", W_OK, 0) < 0 && errno == EACCES);
    snprintf(fd_path, sizeof(fd_path), "/proc/self/fd/%d", alias);
    CHECK(readlink(fd_path, link, sizeof(link)) == 5 && !memcmp(link, "/proc", 5));
    snprintf(fd_path, sizeof(fd_path), "/proc/self/fd/%d", source);
    CHECK(readlink(fd_path, link, sizeof(link)) == 13 && !memcmp(link, "/oldroot/proc", 13));
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(nested_tmpfs_child());
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(shm_alias_child());
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(recursive_bind_child(covered));
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(mount_capacity_child());
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(file_bind_child(covered));
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(readonly_bind_child(covered));
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(readonly_tmpfs_child());
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(ram_file_bind_child());
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(socket_bind_child());
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(!mount("oldroot", "oldroot", NULL, MS_SILENT | MS_REC | MS_PRIVATE, NULL));
    CHECK(!umount2("oldroot", MNT_DETACH));
    CHECK(readlink(fd_path, link, sizeof(link)) < 0 && errno == ENOENT);
    CHECK(!faccessat(alias, "sys", R_OK, 0));
    CHECK(!close(source) && !close(alias));
    puts("PROC DIRECTORY FD PASS");
    CHECK(stat(path, &s) < 0 && openat(disk, covered + 5, O_RDONLY) < 0 && !close(disk));
    CHECK(!stat("/proc/self", &s));
    char info[2048] = {0};
    fd = open("/proc/self/mountinfo", O_RDONLY);
    CHECK(fd >= 0 && read(fd, info, sizeof(info)-1) > 0 && !close(fd));
    CHECK(strstr(info, " / / rw,nosuid,nodev") && strstr(info, " / /proc rw,nosuid,nodev"));
    CHECK(!strstr(info, "oldroot") && !strstr(info, " / / rw,relatime - rootfs"));
    puts("PIVOT ROOT PASS");
    return 0;
}

static int isolated_shm(void) {
    char name[] = "/dev/shm/shared-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && !close(fd));
    struct stat orig, now;
    CHECK(!stat(name, &orig));
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWUSER | CLONE_NEWNS));
        CHECK(!mount("tmpfs", "/dev/shm", "tmpfs", MS_NODEV | MS_NOSUID, "mode=01777"));
        CHECK(stat(name, &now) < 0 && errno == ENOENT);
        fd = open(name, O_RDWR | O_CREAT | O_EXCL, 0600);
        CHECK(fd >= 0 && !fstat(fd, &now) && now.st_dev != orig.st_dev && !close(fd));
        CHECK(!umount2("/dev/shm", MNT_DETACH));
        CHECK(!stat(name, &now) && now.st_dev == orig.st_dev && now.st_ino == orig.st_ino);
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(!stat(name, &now) && now.st_dev == orig.st_dev && now.st_ino == orig.st_ino);
    CHECK(!unlink(name));
    puts("PRIVATE SHM OVERLAY PASS");
    return 0;
}

static int isolated_tmpfs(void) {
    CHECK(!proc_descriptor_modes());
    CHECK(!isolated_shm());
    char path[] = "/tmp/covered-XXXXXX";
    int fd = mkstemp(path);
    CHECK(fd >= 0 && !close(fd));
    CHECK(mount("tmpfs", "/tmp", "tmpfs", 0, NULL) < 0 && errno == EPERM);
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child)
        _exit(tmpfs_child(path));
    int status;
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    child = fork();
    CHECK(child >= 0);
    if (!child)
        _exit(pivot_child(path));
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    CHECK(!unlink(path));
    puts("PRIVATE TMPFS PASS");
    return 0;
}

static int isolated_mounts(void) {
    struct stat s;
    struct binding b;
    CHECK(!read_boot_id(b.boot_id));
    CHECK(stat("/proc/self/ns/mnt", &s) == 0);
    b.initial = s.st_ino;
    CHECK(unshare(CLONE_NEWNS) == -1 && errno == EPERM);
    struct mount_attr attr = {.attr_set = MOUNT_ATTR_NODEV};
    CHECK(syscall(SYS_mount_setattr, AT_FDCWD, "/", 0, &attr, sizeof(attr)) == -1 && errno == EPERM);
    CHECK(mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL) == -1 && errno == EPERM);
    char base[] = "/tmp/mounts-XXXXXX";
    CHECK(mkdtemp(base));
    snprintf(b.source, sizeof b.source, "%s/source", base);
    snprintf(b.target, sizeof b.target, "%s/target", base);
    snprintf(b.alias, sizeof b.alias, "%s/alias", base);
    snprintf(b.original, sizeof b.original, "%s/marker", b.source);
    snprintf(b.bound, sizeof b.bound, "%s/marker", b.target);
    snprintf(b.link, sizeof b.link, "%s/link", base);
    CHECK(!mkdir(b.source, 0700) && !mkdir(b.target, 0700));
    CHECK(!symlink(b.bound, b.link));
    CHECK(!close(open(b.original, O_CREAT | O_EXCL | O_RDWR, 0600)));
    CHECK(mount(b.source, b.target, NULL, MS_BIND, NULL) == -1 && errno == EPERM);
    CHECK(stat(b.bound, &s) == -1 && errno == ENOENT);
    int status;
    pid_t pid = clone(mount_child, stack + sizeof(stack), CLONE_NEWUSER | CLONE_NEWNS | SIGCHLD, &b);
    CHECK(pid > 0 && waitpid(pid, &status, 0) == pid && status == 0);
    CHECK(stat("/proc/self/ns/mnt", &s) == 0 && s.st_ino == b.initial);
    CHECK(stat(b.bound, &s) == -1 && errno == ENOENT);
    CHECK(stat(b.link, &s) == -1 && errno == ENOENT);
    CHECK(!unlink(b.original) && !unlink(b.link));
    CHECK(!rmdir(b.source) && !rmdir(b.target) && !rmdir(base));
    puts("PRIVATE MOUNTS PASS");
    return 0;
}

static int write_file(const char *path, const char *s) {
    int fd = open(path, O_WRONLY);
    if (fd < 0) return -1;
    int n = write(fd, s, strlen(s));
    int err = errno;
    close(fd);
    errno = err;
    return n;
}

static int child(void *p) {
    struct stat s;
    CHECK(stat("/proc/self/ns/user", &s) == 0 && s.st_ino != *(ino_t *)p);
    CHECK(getuid() == 65534 && getgid() == 65534);
    int kernel = open("/proc/sys/kernel", O_RDONLY | O_DIRECTORY);
    CHECK(kernel >= 0);
    for (int i = 0; i < 2; i++) {
        const char *name = i ? "overflowgid" : "overflowuid";
        char actual[24], expected[24];
        int n = snprintf(expected, sizeof expected, "%u\n", i ? getgid() : getuid());
        int fd = openat(kernel, name, O_RDONLY);
        CHECK(fd >= 0 && read(fd, actual, 1) == 1);
        CHECK(read(fd, actual + 1, sizeof actual - 1) == n - 1);
        CHECK(!memcmp(actual, expected, n) && read(fd, actual, 1) == 0);
        CHECK(close(fd) == 0 && openat(kernel, name, O_WRONLY) == -1 && errno == EACCES);
    }
    CHECK(close(kernel) == 0);
    CHECK(write_file("/proc/self/gid_map", "1000 1000 1\n") == -1 && errno == EPERM);
    CHECK(write_file("/proc/self/setgroups", "deny") == 4);
    CHECK(write_file("/proc/self/gid_map", "1000 1000 1\n") == 12);
    CHECK(write_file("/proc/self/uid_map", "1000 1000 1\n") == 12);
    CHECK(getuid() == 1000 && getgid() == 1000);
    CHECK(write_file("/proc/self/uid_map", "1000 1000 1\n") == -1 && errno == EPERM);
    CHECK(setgroups(0, NULL) == -1 && errno == EPERM);
    int proc = open("/proc", O_RDONLY | O_DIRECTORY);
    CHECK(proc >= 0);
    CHECK(fstatat(proc, "self/task/", &s, 0) == 0 && s.st_nlink == 3);
    close(proc);
    struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
    struct __user_cap_data_struct cap[2] = {};
    CHECK(syscall(SYS_capget, &h, cap) == 0 && cap[0].permitted != 0);
    memset(cap, 0, sizeof(cap));
    CHECK(syscall(SYS_capset, &h, cap) == 0);
    CHECK(syscall(SYS_capget, &h, cap) == 0 && cap[0].permitted == 0);
    CHECK(prctl(PR_GET_NO_NEW_PRIVS,0,0,0,0) == 1);
    CHECK(unshare(CLONE_NEWUSER) == 0 && getuid() == 65534);
    return 0;
}

// Every duplex channel consumes two independent directions. Repeatedly
// exceed the old global cap of 32 pairs and wrap the slot index.
static int channel_capacity(void) {
    enum { PAIRS = 96 };
    int pair[PAIRS][2];
    for (int round = 0; round < 4; round++) {
        for (int i = 0; i < PAIRS; i++) {
            CHECK(socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair[i]) == 0);
            unsigned char payload[] = {round, i};
            CHECK(write(pair[i][0], payload, sizeof(payload)) == 2);
        }
        for (int i = PAIRS - 1; i >= 0; i--) {
            unsigned char payload[2];
            CHECK(close(pair[i][0]) == 0);
            CHECK(read(pair[i][1], payload, sizeof(payload)) == 2);
            CHECK(payload[0] == round && payload[1] == i);
            CHECK(read(pair[i][1], payload, sizeof(payload)) == 0);
            CHECK(close(pair[i][1]) == 0);
        }
    }
    puts("UNIX CHANNEL CAPACITY PASS");
    return 0;
}

static int rights_socket(void) {
    int sockets[2], pipefd[2];
    CHECK(socketpair(AF_UNIX, SOCK_SEQPACKET, 0, sockets) == 0);
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pipefd) == 0);
    char file[] = "/tmp/payload-XXXXXX";
    int fd = mkstemp(file);
    CHECK(fd >= 0 && write(fd, "test", 4) == 4);
    union { struct cmsghdr align; char data[CMSG_SPACE(2 * sizeof(int))]; } buf = {0};
    char first[] = "a", last[] = "bc";
    struct iovec io[] = { { first, 1 }, { last, 2 } };
    struct msghdr msg = { .msg_iov=io, .msg_iovlen=2,
                          .msg_control=buf.data, .msg_controllen=sizeof(buf.data) };
    struct cmsghdr *c = CMSG_FIRSTHDR(&msg);
    c->cmsg_len = CMSG_LEN(2 * sizeof(int));
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    int *fds = (int *)CMSG_DATA(c);
    fds[0] = pipefd[1];
    fds[1] = -1;
    CHECK(sendmsg(sockets[0], &msg, 0) == -1 && errno == EBADF);
    fds[1] = fd;
    CHECK(sendmsg(sockets[0], &msg, 0) == 3);
    CHECK(close(fd) == 0 && close(pipefd[1]) == 0);
    memset(&buf, 0, sizeof(buf));
    first[0] = last[0] = last[1] = 0;
    CHECK(recvmsg(sockets[1], &msg, MSG_CMSG_CLOEXEC) == 3);
    CHECK(first[0] == 'a' && !memcmp(last, "bc", 2) && !(msg.msg_flags & (MSG_TRUNC | MSG_CTRUNC)));
    CHECK(c->cmsg_level == SOL_SOCKET && c->cmsg_type == SCM_RIGHTS && c->cmsg_len == CMSG_LEN(2 * sizeof(int)));
    CHECK((fcntl(fds[0], F_GETFD) & FD_CLOEXEC) != 0 && (fcntl(fds[1], F_GETFD) & FD_CLOEXEC) != 0);
    char word[4];
    CHECK(pread(fds[1], word, 4, 0) == 4 && !memcmp(word, "test", 4));
    CHECK(write(fds[0], "ipc", 3) == 3);
    CHECK(read(pipefd[0], word, 3) == 3 && !memcmp(word, "ipc", 3));
    CHECK(sendmsg(sockets[0], &msg, 0) == 3);
    CHECK(close(fds[0]) == 0 && close(fds[1]) == 0);
    msg.msg_controllen = 0;
    CHECK(recvmsg(sockets[1], &msg, 0) == 3 && msg.msg_flags & MSG_CTRUNC);
    CHECK(read(pipefd[0], word, 1) == 0);
    CHECK(close(sockets[0]) == 0 && close(sockets[1]) == 0 && close(pipefd[0]) == 0);
    CHECK(unlink(file) == 0);
    // A newer stream may pass an older socket, but an unread cycle
    // must not keep both queues alive indefinitely.
    int old[2], stream[2];
    CHECK(socketpair(AF_UNIX, SOCK_SEQPACKET, 0, old) == 0);
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, stream) == 0);
    msg.msg_controllen = CMSG_SPACE(sizeof(int));
    c->cmsg_len = CMSG_LEN(sizeof(int));
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    fds[0] = old[0];
    CHECK(write(stream[0], "p", 1) == 1);
    CHECK(sendmsg(stream[0], &msg, 0) == 3);
    fds[0] = stream[1];
    CHECK(sendmsg(old[0], &msg, 0) == -1 && errno == ETOOMANYREFS);
    CHECK(read(stream[1], word, 1) == 1 && word[0] == 'p');
    msg.msg_iovlen = 1;
    CHECK(recvmsg(stream[1], &msg, MSG_CMSG_CLOEXEC) == 1);
    CHECK(msg.msg_controllen >= CMSG_LEN(sizeof(int)) && c->cmsg_type == SCM_RIGHTS);
    CHECK(write(fds[0], "s", 1) == 1);
    CHECK(read(old[1], word, 1) == 1 && word[0] == 's');
    CHECK(close(fds[0]) == 0);
    msg.msg_iovlen = 2;
    CHECK(recvmsg(stream[1], &msg, 0) == 2 && msg.msg_controllen == 0);
    CHECK(close(old[0]) == 0 && close(old[1]) == 0);
    CHECK(close(stream[0]) == 0 && close(stream[1]) == 0);
    puts("UNIX RIGHTS PASS");
    return 0;
}

// A broker may transfer a renderer's read-only memory statistics. Reject
// other procfs nodes and never hand a receiver another process's files.
static int statm_rights(void) {
    int pair[2];
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    char byte = 'm';
    struct iovec io = { &byte, 1 };
    union { struct cmsghdr align; char data[CMSG_SPACE(2 * sizeof(int))]; } buf = {0};
    struct msghdr msg = { .msg_iov=&io, .msg_iovlen=1,
                          .msg_control=buf.data, .msg_controllen=sizeof(buf.data) };
    struct cmsghdr *c = CMSG_FIRSTHDR(&msg);
    c->cmsg_len = CMSG_LEN(sizeof(int));
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    int *fd = (int *)CMSG_DATA(c);
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        close(pair[0]);
        CHECK(recvmsg(pair[1], &msg, 0) == 1 && (msg.msg_flags & MSG_CTRUNC));
        CHECK(msg.msg_controllen == 0);
        msg.msg_controllen = sizeof(buf.data);
        CHECK(recvmsg(pair[1], &msg, MSG_CMSG_CLOEXEC) == 1 && !(msg.msg_flags & MSG_CTRUNC));
        CHECK(msg.msg_controllen >= CMSG_LEN(2 * sizeof(int)) && c->cmsg_type == SCM_RIGHTS);
        for (int i = 0; i < 2; ++i) {
            int flags = fcntl(fd[i], F_GETFD);
            CHECK(flags >= 0 && (flags & FD_CLOEXEC));
            // Status can grow as new fields precede VmRSS. Exercise explicit
            // offsets through EOF, including a field split between reads.
            char stats[8192];
            size_t used = 0;
            for (;;) {
                size_t room = sizeof(stats) - used;
                CHECK(room > 0);
                size_t count = room < 255 ? room : 255;
                ssize_t n = pread(fd[i], stats + used, count, (off_t)used);
                CHECK(n >= 0 && (size_t)n <= count);
                if (!n) break;
                used += (size_t)n;
            }
            CHECK(used > 0);
            stats[used] = 0;
            if (i == 0) {
                CHECK(strtoul(stats, NULL, 10) > 0);
            } else {
                CHECK(strstr(stats, "\nVmRSS:") != NULL);
            }
            CHECK(write(fd[i], "x", 1) == -1 && errno == EBADF);
            close(fd[i]);
        }
        close(pair[1]);
        _exit(0);
    }
    close(pair[1]);
    *fd = open("/proc/self/cmdline", O_RDONLY);
    CHECK(*fd >= 0 && sendmsg(pair[0], &msg, 0) == -1 && errno == EOPNOTSUPP);
    close(*fd);
    *fd = open("/proc/self/statm", O_RDONLY);
    CHECK(*fd >= 0 && sendmsg(pair[0], &msg, 0) == 1);
    close(*fd);
    char path[64];
    snprintf(path, sizeof(path), "/proc/%d/statm", pid);
    fd[0] = open(path, O_RDONLY);
    snprintf(path, sizeof(path), "/proc/%d/status", pid);
    fd[1] = open(path, O_RDONLY);
    c->cmsg_len = CMSG_LEN(2 * sizeof(int));
    CHECK(fd[0] >= 0 && fd[1] >= 0 && sendmsg(pair[0], &msg, 0) == 1);
    close(fd[0]);
    close(fd[1]);
    close(pair[0]);
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    puts("UNIX STATM RIGHTS PASS");
    return 0;
}

static int credential_socket(void) {
    // Match Linux's double-fork launch idiom. The queued record must carry
    // the sender's own credentials after the intermediate process exits.
    int sockets[2];
    CHECK(socketpair(AF_UNIX, SOCK_SEQPACKET, 0, sockets) == 0);
    int enable = 1;
    CHECK(setsockopt(sockets[0], SOL_SOCKET, SO_PASSCRED, &enable, sizeof(enable)) == 0);
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        close(sockets[0]);
        pid_t grandchild = fork();
        CHECK(grandchild >= 0);
        if (grandchild) _exit(0);
        usleep(20000);
        pid_t me = getpid();
        CHECK(write(sockets[1], &me, sizeof(me)) == sizeof(me));
        _exit(0);
    }
    close(sockets[1]);
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    struct pollfd ready = {sockets[0], POLLIN, 0};
    CHECK(poll(&ready, 1, 2000) == 1 && (ready.revents & POLLIN));
    pid_t sender = 0;
    struct iovec io = { &sender, sizeof(sender) };
    union { struct cmsghdr align; char data[CMSG_SPACE(sizeof(struct ucred))]; } buf;
    struct msghdr msg = { .msg_iov=&io, .msg_iovlen=1,
                          .msg_control=buf.data, .msg_controllen=sizeof(buf.data) };
    CHECK(recvmsg(sockets[0], &msg, 0) == sizeof(sender));
    struct cmsghdr *c = CMSG_FIRSTHDR(&msg);
    CHECK(c && c->cmsg_level == SOL_SOCKET && c->cmsg_type == SCM_CREDENTIALS);
    struct ucred *cred = (struct ucred *)CMSG_DATA(c);
    CHECK(sender != pid && sender == cred->pid && cred->uid == 1000 && cred->gid == 1000);
    close(sockets[0]);
    int random = open("/dev/urandom", O_RDONLY | O_CLOEXEC);
    char bytes[16];
    CHECK(random >= 0 && read(random, bytes, sizeof(bytes)) == sizeof(bytes));
    close(random);
    puts("UNIX CREDENTIALS PASS");
    return 0;
}

static unsigned char helper_stack[32768] __attribute__((aligned(16)));
static int seal(void *p) {
    (void)p;
    CHECK(chroot("/proc/self/fdinfo/") == 0);
    CHECK(chdir("/") == 0);
    return 0;
}

static int init_process(void *arg) {
    (void)arg;
    CHECK(getpid() == 1 && getppid() == 0 && syscall(SYS_gettid) == 1);
    struct stat s;
    CHECK(stat("/proc/1/task", &s) == 0 && s.st_nlink == 3);
    CHECK(write_file("/proc/self/setgroups", "deny") == 4);
    CHECK(write_file("/proc/self/gid_map", "1000 1000 1\n") == 12);
    CHECK(write_file("/proc/self/uid_map", "1000 1000 1\n") == 12);
    int proc = open("/proc", O_RDONLY | O_DIRECTORY);
    CHECK(proc >= 0);
    pid_t pid = clone(seal, helper_stack + sizeof(helper_stack), CLONE_FS | SIGCHLD, NULL);
    CHECK(pid > 1);
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(stat("/proc", &s) < 0 && errno == ENOENT);
    CHECK(open("/dev/urandom", O_RDONLY) < 0 && errno == ENOENT);
    CHECK(fstatat(proc, "self/task/", &s, 0) == 0 && s.st_nlink == 3);
    int duplicate = openat(proc, ".", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    CHECK(duplicate >= 0 && (fcntl(duplicate, F_GETFD) & FD_CLOEXEC));
    CHECK(close(proc) == 0);
    CHECK(fstatat(duplicate, "self/task/", &s, 0) == 0 && s.st_nlink == 3);
    CHECK(openat(duplicate, "..", O_RDONLY | O_DIRECTORY) < 0 && errno == ENOENT);
    CHECK(openat(duplicate, "self/exe", O_RDONLY) < 0 && errno == ENOENT);
    CHECK(close(duplicate) == 0);
    // A renderer can allocate a non-executable anonymous buffer after
    // sealing its root, without obtaining any new path-based access.
    enum { noexec_seal = 8, seal_exec = 32 };
    int buffer = syscall(SYS_memfd_create, "ipc", MFD_CLOEXEC | MFD_ALLOW_SEALING | noexec_seal);
    CHECK(buffer >= 0 && fcntl(buffer, F_GET_SEALS) == seal_exec);
    CHECK(!ftruncate(buffer, 4096));
    char *shared = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, buffer, 0);
    CHECK(shared != MAP_FAILED);
    shared[0] = 42;
    CHECK(!munmap(shared, 4096) && !close(buffer));
    CHECK(syscall(SYS_memfd_create, "ipc", 0) < 0 && errno == ENOENT);
    CHECK(open("/dev/shm/ipc", O_CREAT | O_RDWR, 0600) < 0 && errno == ENOENT);
    puts("SEALED MEMFD PASS");
    // Private PID creation is independent of the filesystem seal.
    pid = syscall(SYS_clone, CLONE_NEWPID | SIGCHLD, 0, 0, 0, 0);
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(getpid() == 1 && getppid() == 0);
        CHECK(open("/dev/urandom", O_RDONLY) == -1 && errno == ENOENT);
        CHECK(open("/proc/self/status", O_RDONLY) == -1 && errno == ENOENT);
        struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
        struct __user_cap_data_struct cap[2] = {0};
        CHECK(!syscall(SYS_capset, &h, cap));
        CHECK(syscall(SYS_clone, CLONE_NEWPID | SIGCHLD, 0, 0, 0, 0) == -1 && errno == EPERM);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    puts("SEALED PID PASS");
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(47);
    siginfo_t info;
    CHECK(waitid(P_PID, pid, &info, WEXITED | WNOWAIT) == 0);
    CHECK(info.si_pid == pid && info.si_signo == SIGCHLD && info.si_status == 47);
    CHECK(waitid(P_ALL, 0, &info, WEXITED | WNOWAIT | WNOHANG) == 0);
    CHECK(info.si_pid == pid && info.si_status == 47);
    CHECK(waitid(P_ALL, 0, &info, WEXITED) == 0);
    CHECK(info.si_pid == pid && info.si_signo == SIGCHLD && info.si_status == 47 && info.si_code == CLD_EXITED);
    return 0;
}

// A process watcher can be a different pthread from the one that forked.
static void *observe_child(void *arg) {
    pid_t pid = *(pid_t *)arg;
    siginfo_t info;
    if (waitid(P_PID, pid, &info, WEXITED | WNOWAIT) != 0
            || info.si_pid != pid || info.si_code != CLD_EXITED || info.si_status != 54)
        return (void *)1;
    return NULL;
}

static int observe_exit(void) {
    int gate[2];
    CHECK(pipe(gate) == 0);
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        char c;
        close(gate[1]);
        _exit(read(gate[0], &c, 1) == 1 ? 54 : 55);
    }
    close(gate[0]);
    siginfo_t info;
    memset(&info, 0xff, sizeof(info));
    CHECK(waitid(P_PID, pid, &info, WEXITED | WNOWAIT | WNOHANG) == 0);
    CHECK(info.si_pid == 0 && info.si_signo == 0);
    pthread_t watcher;
    CHECK(pthread_create(&watcher, NULL, observe_child, &pid) == 0);
    CHECK(write(gate[1], "x", 1) == 1);
    close(gate[1]);
    void *result;
    CHECK(pthread_join(watcher, &result) == 0 && result == NULL);
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 54);
    CHECK(waitid(P_PID, pid, &info, WEXITED | WNOWAIT | WNOHANG) == -1 && errno == ECHILD);
    puts("WAITID OBSERVE PASS");
    return 0;
}

static int socket_owner(void) {
    char home[] = "/tmp/ipc-owner-XXXXXX";
    CHECK(mkdtemp(home) != NULL && chmod(home, 0755) == 0);
    int listener = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0);
    struct sockaddr_un a = {.sun_family=AF_UNIX};
    snprintf(a.sun_path, sizeof(a.sun_path), "%s/notify", home);
    mode_t mask = umask(0077);
    CHECK(listener >= 0 && bind(listener, (struct sockaddr *)&a, sizeof(a)) == 0);
    umask(mask);
    CHECK(listen(listener, 4) == 0);
    for (int allowed = 0; allowed < 2; ++allowed) {
        if (allowed)
            CHECK(chmod(a.sun_path, 0777) == 0);
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) {
            CHECK(close(listener) == 0 && setgroups(0, NULL) == 0);
            CHECK(setgid(1000) == 0 && setuid(1000) == 0);
            CHECK(chmod(a.sun_path, 0777) == -1 && errno == EPERM);
            int client = socket(AF_UNIX, SOCK_STREAM, 0);
            CHECK(client >= 0);
            int rc = connect(client, (struct sockaddr *)&a, sizeof(a));
            CHECK(allowed ? rc == 0 : rc == -1 && errno == EACCES);
            _exit(0);
        }
        int status;
        CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 0);
        int peer = accept(listener, NULL, NULL);
        if (allowed) {
            struct ucred who;
            socklen_t len = sizeof(who);
            CHECK(peer >= 0 && getsockopt(peer, SOL_SOCKET, SO_PEERCRED, &who, &len) == 0);
            CHECK(who.uid == 1000 && who.gid == 1000 && who.pid == child);
            CHECK(close(peer) == 0);
        } else {
            CHECK(peer < 0 && errno == EAGAIN);
        }
    }
    CHECK(unlink(a.sun_path) == 0 && close(listener) == 0 && rmdir(home) == 0);
    puts("UNIX SOCKET OWNER PASS");
    return 0;
}

static int named_seqpacket(void) {
    char home[] = "/tmp/packet-XXXXXX";
    CHECK(mkdtemp(home));
    int dir = open(home, O_PATH | O_DIRECTORY);
    int listener = socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    CHECK(dir >= 0 && listener >= 0);
    CHECK((fcntl(listener, F_GETFD) & FD_CLOEXEC) && (fcntl(listener, F_GETFL) & O_NONBLOCK));
    struct sockaddr_un address = {.sun_family=AF_UNIX};
    snprintf(address.sun_path, sizeof(address.sun_path), "/proc/self/fd/%d/attach", dir);
    int duplicate = dup(listener);
    struct stat attr;
    CHECK(duplicate >= 0 && !fchmod(duplicate, 0700) && !close(duplicate));
    CHECK(!fstat(listener, &attr) && (attr.st_mode & 0777) == 0700);
    CHECK(!bind(listener, (struct sockaddr *)&address, sizeof(address)));
    CHECK(!close(dir) && !listen(listener, 4));
    CHECK(accept(listener, NULL, NULL) < 0 && errno == EAGAIN);
    snprintf(address.sun_path, sizeof(address.sun_path), "%s/attach", home);
    CHECK(!fchmod(listener, 0500) && !fstat(listener, &attr) && (attr.st_mode & 0777) == 0500);
    CHECK(!stat(address.sun_path, &attr) && (attr.st_mode & 0777) == 0700);
    int wrong = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(wrong >= 0 && connect(wrong, (struct sockaddr *)&address, sizeof(address)) < 0);
    CHECK(errno == EPROTOTYPE && !close(wrong));
    int client = socket(AF_UNIX, SOCK_SEQPACKET, 0);
    int handle = open(address.sun_path, O_PATH | O_CLOEXEC);
    CHECK(handle >= 0);
    struct sockaddr_un pinned = {.sun_family=AF_UNIX};
    snprintf(pinned.sun_path, sizeof(pinned.sun_path), "/proc/self/fd/%d", handle);
    CHECK(client >= 0 && !connect(client, (struct sockaddr *)&pinned, sizeof(pinned)));
    int peer = accept4(listener, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
    int kind = 0;
    socklen_t len = sizeof(kind);
    CHECK(peer >= 0 && !getsockopt(peer, SOL_SOCKET, SO_TYPE, &kind, &len));
    CHECK(kind == SOCK_SEQPACKET && (fcntl(peer, F_GETFD) & FD_CLOEXEC));
    CHECK(!unlink(address.sun_path) && !close(listener));
    int replacement = socket(AF_UNIX, SOCK_SEQPACKET, 0);
    int probe = socket(AF_UNIX, SOCK_SEQPACKET, 0);
    CHECK(replacement >= 0 && probe >= 0 && !bind(replacement, (struct sockaddr *)&address, sizeof(address)));
    CHECK(!listen(replacement, 1));
    CHECK(connect(probe, (struct sockaddr *)&pinned, sizeof(pinned)) < 0 && errno == ENOENT);
    CHECK(!close(handle) && !close(probe));
    CHECK(!unlink(address.sun_path) && !close(replacement) && !rmdir(home));
    CHECK(write(client, "abc", 3) == 3 && write(client, "next", 4) == 4);
    char bytes[8];
    CHECK(read(peer, bytes, 2) == 2 && !memcmp(bytes, "ab", 2));
    CHECK(read(peer, bytes, sizeof(bytes)) == 4 && !memcmp(bytes, "next", 4));
    CHECK(read(peer, bytes, sizeof(bytes)) < 0 && errno == EAGAIN);
    CHECK(write(peer, "yes", 3) == 3 && read(client, bytes, sizeof(bytes)) == 3);
    CHECK(!memcmp(bytes, "yes", 3));
    CHECK(!close(client) && !close(peer));
    puts("UNIX SEQPACKET PASS");
    return 0;
}

static int unix_shutdown(void) {
    for (int i = 0; i < 2; ++i) {
        int fds[2];
        CHECK(!socketpair(AF_UNIX, (i ? SOCK_SEQPACKET : SOCK_STREAM) | SOCK_NONBLOCK, 0, fds));
        int alias = dup(fds[0]);
        CHECK(alias >= 0);
        int ep = epoll_create1(0);
        struct epoll_event event = { .events = EPOLLIN | EPOLLRDHUP | EPOLLET };
        CHECK(ep >= 0 && !epoll_ctl(ep, EPOLL_CTL_ADD, fds[1], &event));
        CHECK(write(alias, "a", 1) == 1 && epoll_wait(ep, &event, 1, 1000) == 1);
        CHECK((event.events & EPOLLIN) && !(event.events & EPOLLRDHUP));
        CHECK(!shutdown(alias, SHUT_WR) && !shutdown(fds[0], SHUT_WR));
        CHECK(epoll_wait(ep, &event, 1, 1000) == 1 && (event.events & EPOLLRDHUP));
        CHECK(!(event.events & EPOLLHUP));
        char c;
        CHECK(read(fds[1], &c, 1) == 1 && c == 'a' && !read(fds[1], &c, 1));
        CHECK(send(fds[0], "x", 1, MSG_NOSIGNAL) == -1 && errno == EPIPE);
        CHECK(write(fds[1], "b", 1) == 1 && read(alias, &c, 1) == 1 && c == 'b');
        CHECK(!shutdown(fds[0], SHUT_RD) && !read(alias, &c, 1));
        CHECK(send(fds[1], "x", 1, MSG_NOSIGNAL) == -1 && errno == EPIPE);
        CHECK(!close(alias) && !close(fds[0]) && !close(fds[1]) && !close(ep));
    }
    puts("UNIX SHUTDOWN PASS");
    return 0;
}

static int local_socket(void) {
    char home[] = "/tmp/ipctest-XXXXXX";
    CHECK(mkdtemp(home) != NULL);
    struct stat s;
    CHECK(stat(home, &s) == 0 && (s.st_mode & 0777) == 0700);
    int listener = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0);
    int client = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    struct sockaddr_un address = {.sun_family=AF_UNIX};
    snprintf(address.sun_path, sizeof(address.sun_path), "%s/notify", home);
    CHECK(listener >= 0 && client >= 0);
    mode_t mask = umask(0077);
    CHECK(bind(listener, (struct sockaddr *)&address, sizeof(address)) == 0);
    umask(mask);
    CHECK(stat(address.sun_path, &s) == 0 && S_ISSOCK(s.st_mode));
    CHECK((s.st_mode & 0777) == 0700 && s.st_uid == getuid() && s.st_gid == getgid());
    CHECK(access(address.sun_path, W_OK) == 0);
    CHECK(open(address.sun_path, O_CREAT | O_EXCL, 0666) == -1 && errno == EEXIST);
    CHECK(open(address.sun_path, O_RDONLY) == -1 && errno == ENXIO);
    CHECK(chmod(address.sun_path, 0400) == 0);
    struct statx sx;
    CHECK(statx(AT_FDCWD, address.sun_path, 0, STATX_BASIC_STATS, &sx) == 0);
    CHECK(S_ISSOCK(sx.stx_mode) && (sx.stx_mode & 0777) == 0400 && s.st_ino == sx.stx_ino);
    CHECK(access(address.sun_path, W_OK) == -1 && errno == EACCES);
    CHECK(listen(listener, 4) == 0);
    CHECK(connect(client, (struct sockaddr *)&address, sizeof(address)) == -1 && errno == EACCES);
    char alias[108];
    snprintf(alias, sizeof(alias), "%s/alias", home);
    CHECK(symlink("notify", alias) == 0);
    CHECK(fchmodat(AT_FDCWD, alias, 0777, 0) == 0);
    CHECK(stat(address.sun_path, &s) == 0 && (s.st_mode & 0777) == 0777);
    CHECK(unlink(alias) == 0);
    CHECK(accept(listener, NULL, NULL) == -1 && errno == EAGAIN);
    CHECK(connect(client, (struct sockaddr *)&address, sizeof(address)) == 0);
    struct pollfd ready = {listener, POLLIN, 0};
    CHECK(poll(&ready, 1, 200) == 1 && (ready.revents & POLLIN));
    int peer = accept(listener, NULL, NULL);
    CHECK(peer >= 0);
    CHECK(unlink(address.sun_path) == 0 && close(listener) == 0);
    CHECK(write(client, "abc", 3) == 3 && write(peer, "def", 3) == 3);
    char buf[16];
    CHECK(read(peer, buf, sizeof(buf)) == 3 && !memcmp(buf, "abc", 3));
    CHECK(read(client, buf, sizeof(buf)) == 3 && !memcmp(buf, "def", 3));
    CHECK(close(peer) == 0 && close(client) == 0 && rmdir(home) == 0);
    puts("UNIX STREAM PASS");
    return 0;
}

static void *decommit(void *page) {
    return madvise(page, 8192, MADV_DONTNEED) == 0 ? NULL : page;
}

static int timing(void) {
    struct timespec thread, process, early;
    CHECK(clock_gettime(CLOCK_THREAD_CPUTIME_ID, &thread) == 0);
    CHECK(clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &process) == 0);
    CHECK(process.tv_sec > thread.tv_sec ||
          (process.tv_sec == thread.tv_sec && process.tv_nsec >= thread.tv_nsec));
    int word = 0;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &early) == 0);
    CHECK(syscall(SYS_futex, &word, FUTEX_WAIT_BITSET_PRIVATE, 0, &early, NULL, 1)
          == -1 && errno == ETIMEDOUT);
    CHECK(syscall(SYS_futex, &word, FUTEX_WAKE_BITSET_PRIVATE, 1, NULL, NULL, 0)
          == -1 && errno == EINVAL);
    CHECK(clock_gettime(CLOCK_REALTIME, &early) == 0);
    CHECK(syscall(SYS_futex, &word, FUTEX_WAIT_BITSET | FUTEX_CLOCK_REALTIME, 0, &early, NULL, 1)
          == -1 && errno == ETIMEDOUT);
    puts("CPU CLOCK AND FUTEX PASS");
    return 0;
}

static int threaded_memory(void) {
    unsigned char *p = mmap(NULL, 12288, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    memset(p, 31, 12288);
    pthread_t tid;
    void *result;
    CHECK(pthread_create(&tid, NULL, decommit, p) == 0);
    CHECK(pthread_join(tid, &result) == 0 && result == NULL);
    CHECK(p[0] == 0 && p[8191] == 0 && p[8192] == 31);
    // Allocators protect idle spans before asking the kernel to discard
    // them. A sibling may decommit without making these pages writable.
    memset(p, 47, 8192);
    int child = fork();
    CHECK(child >= 0);
    if (!child) {
        CHECK(mprotect(p, 4096, PROT_NONE) == 0);
        CHECK(mprotect(p + 4096, 4096, PROT_READ) == 0);
        CHECK(pthread_create(&tid, NULL, decommit, p) == 0);
        CHECK(pthread_join(tid, &result) == 0 && result == NULL);
        CHECK(syscall(SYS_prlimit64, 0, 6, NULL, p) < 0 && errno == EFAULT);
        CHECK(syscall(SYS_prlimit64, 0, 6, NULL, p + 4096) < 0 && errno == EFAULT);
        CHECK(mprotect(p, 8192, PROT_READ | PROT_WRITE) == 0);
        CHECK(p[0] == 0 && p[8191] == 0 && p[8192] == 31);
        p[0] = 45;
        _exit(0);
    }
    int status;
    CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(p[0] == 47 && p[8191] == 47 && p[8192] == 31);
    CHECK(munmap(p, 12288) == 0);
    puts("PTHREAD MADVISE PASS");
    return 0;
}

static int nested_epoll(void) {
    int outer = epoll_create1(0), inner = epoll_create1(0), pair[2];
    CHECK(outer >= 0 && inner >= 0 && !pipe(pair));
    int alias = dup(outer);
    struct epoll_event event = {.events = EPOLLIN, .data.u64 = 10}, out;
    CHECK(alias >= 0 && epoll_ctl(outer, EPOLL_CTL_ADD, alias, &event) == -1 && errno == EINVAL);
    CHECK(!epoll_ctl(outer, EPOLL_CTL_ADD, inner, &event));
    CHECK(epoll_ctl(inner, EPOLL_CTL_ADD, alias, &event) == -1 && errno == ELOOP);
    event.events |= EPOLLONESHOT;
    event.data.u64 = 20;
    CHECK(!epoll_ctl(inner, EPOLL_CTL_ADD, pair[0], &event));
    struct pollfd watch = { .fd = outer, .events = POLLIN };
    CHECK(!poll(&watch, 1, 0) && write(pair[1], "x", 1) == 1);
    CHECK(poll(&watch, 1, 0) == 1 && watch.revents == POLLIN);
    CHECK(epoll_wait(outer, &out, 1, 100) == 1 && out.data.u64 == 10);
    CHECK(epoll_wait(inner, &out, 1, 100) == 1 && out.data.u64 == 20);
    CHECK(!poll(&watch, 1, 0) && !epoll_wait(outer, &out, 1, 0));
    CHECK(!epoll_ctl(inner, EPOLL_CTL_MOD, pair[0], &event));
    CHECK(epoll_wait(outer, &out, 1, 100) == 1);
    CHECK(!epoll_ctl(outer, EPOLL_CTL_DEL, inner, NULL));
    CHECK(!poll(&watch, 1, 0));
    CHECK(!close(alias) && !close(outer) && !close(inner) && !close(pair[0]) && !close(pair[1]));
    puts("NESTED EPOLL PASS");
    return 0;
}

// Producers may refill a queue before the next epoll_wait. Merely
// comparing its current readiness to the last sample drops that edge.
static int edge_notifications(void) {
    for (int kind = 0; kind < 3; ++kind) {
        int fds[2], ep = epoll_create1(EPOLL_CLOEXEC);
        CHECK(ep >= 0);
        if (!kind) {
            CHECK(pipe2(fds, O_NONBLOCK) == 0);
        } else {
            int type = kind == 1 ? SOCK_STREAM : SOCK_SEQPACKET;
            CHECK(socketpair(AF_UNIX, type | SOCK_NONBLOCK, 0, fds) == 0);
            int snd = 0, rcv = 0;
            socklen_t len = sizeof(snd);
            CHECK(getsockopt(fds[1], SOL_SOCKET, SO_SNDBUF, &snd, &len) == 0);
            CHECK(len == sizeof(snd) && snd > 0);
            CHECK(getsockopt(fds[0], SOL_SOCKET, SO_RCVBUF, &rcv, &len) == 0);
            CHECK(len == sizeof(rcv) && rcv > 0);
            unsigned char shortval[4] = {0, 1, 2, 3};
            len = 1;
            CHECK(getsockopt(fds[1], SOL_SOCKET, SO_SNDBUF, shortval, &len) == 0);
            CHECK(len == 1 && shortval[0] == (unsigned char)snd);
            CHECK(shortval[1] == 1 && shortval[2] == 2 && shortval[3] == 3);
        }
        struct epoll_event event = {.events = EPOLLIN | EPOLLET};
        CHECK(epoll_ctl(ep, EPOLL_CTL_ADD, fds[0], &event) == 0);
        for (char c = 'a'; c <= 'f'; ++c) {
            char readback = 0;
            CHECK(write(fds[1], &c, 1) == 1);
            CHECK(epoll_wait(ep, &event, 1, 100) == 1 && event.events == EPOLLIN);
            CHECK(epoll_wait(ep, &event, 1, 0) == 0);
            CHECK(read(fds[0], &readback, 1) == 1 && readback == c);
        }
        // LXE byte capacities. A packet queue holds four maximum messages.
        enum { PACKET = 16384 };
        // Leave space to detect an oversized final packet without truncating it.
        static char block[65536], received[sizeof(block) + 1];
        size_t full = kind == 1 ? 61440 : sizeof(block);
        for (size_t j = 0; j < full; ++j) block[j] = (char)(1 + j % 89);
        event.events = EPOLLOUT | EPOLLET;
        CHECK(epoll_ctl(ep, EPOLL_CTL_DEL, fds[0], NULL) == 0);
        CHECK(epoll_ctl(ep, EPOLL_CTL_ADD, fds[1], &event) == 0);
        CHECK(epoll_wait(ep, &event, 1, 0) == 1 && event.events == EPOLLOUT);
        CHECK(write(fds[1], "x", 1) == 1);
        if (kind == 2) {
            for (int j = 0; j < 3; ++j)
                CHECK(write(fds[1], block + j * PACKET, PACKET) == PACKET);
            // The fourth message must fit whole or leave the queue untouched.
            CHECK(write(fds[1], block, PACKET) == -1 && errno == EAGAIN);
            CHECK(write(fds[1], block + 3 * PACKET, PACKET - 1) == PACKET - 1);
        } else {
            // The pipe request exceeds PIPE_BUF. Like the stream it can be short.
            CHECK(write(fds[1], block, full) == (ssize_t)full - 1);
        }
        CHECK(write(fds[1], "!", 1) == -1 && errno == EAGAIN);
        CHECK(epoll_wait(ep, &event, 1, 0) == 0);

        size_t used = 0;
        while (used < full) {
            ssize_t n = read(fds[0], received + used, sizeof(received) - used);
            CHECK(n > 0 && (size_t)n <= full - used);
            if (kind == 2) {
                size_t expected = !used ? 1 : (used == 1 + 3 * PACKET ? PACKET - 1 : PACKET);
                CHECK((size_t)n == expected);
            }
            used += (size_t)n;
        }
        CHECK(received[0] == 'x' && !memcmp(received + 1, block, full - 1));
        CHECK(read(fds[0], received, 1) == -1 && errno == EAGAIN);
        CHECK(epoll_wait(ep, &event, 1, 100) == 1 && event.events == EPOLLOUT);
        CHECK(epoll_wait(ep, &event, 1, 0) == 0);
        CHECK(write(fds[1], "z", 1) == 1);
        CHECK(read(fds[0], received, 1) == 1 && received[0] == 'z');
        close(fds[0]);
        close(fds[1]);
        close(ep);
    }
    puts("EPOLL IPC EDGES PASS");
    return 0;
}

// QEMU's restricted user network can supply an address without a
// default gateway. A failed off-link UDP route is permanent, not EAGAIN.
static int udp_route(void) {
    int fd = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, 0);
    CHECK(fd >= 0);
    struct sockaddr_in dst = { .sin_family = AF_INET, .sin_port = htons(9),
                               .sin_addr.s_addr = htonl(0xc0000201) };
    if (connect(fd, (struct sockaddr *)&dst, sizeof(dst)) == -1) {
        CHECK(errno == ENETUNREACH);
        CHECK(sendto(fd, "x", 1, 0, (struct sockaddr *)&dst, sizeof(dst)) == -1 &&
              errno == ENETUNREACH);
        struct iovec io = { .iov_base = "x", .iov_len = 1 };
        struct msghdr msg = { .msg_name=&dst, .msg_namelen=sizeof(dst),
                              .msg_iov=&io, .msg_iovlen=1 };
        CHECK(sendmsg(fd, &msg, 0) == -1 && errno == ENETUNREACH);
        puts("UDP OFFLINK PASS");
    }
    dst.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(connect(fd, (struct sockaddr *)&dst, sizeof(dst)) == 0);
    CHECK(close(fd) == 0);
    puts("UDP LOOPBACK PASS");
    return 0;
}

enum socket_scope { VISIBLE, DROP_UID, NON_DUMPABLE, NEW_USER, NEW_MOUNT };

// Inspect the parent's socket as lsof does. No regular file name, pipe
// number or open file description may cross the address-space boundary.
static int inspect_sockets(int mode, int sock, int file, int held, ino_t ino) {
    char path[80], number[16], target[80], expected[80];
    snprintf(path, sizeof(path), "/proc/%d/fd", getppid());
    snprintf(number, sizeof(number), "%d", sock);
    CHECK(!close(sock));
    if (mode == DROP_UID) CHECK(!setuid(1000));
    if (mode == NEW_USER) CHECK(!unshare(CLONE_NEWUSER));
    if (mode == NEW_MOUNT) CHECK(!unshare(CLONE_NEWNS));
    int directory = open(path, O_RDONLY | O_DIRECTORY);
    if (mode != VISIBLE) {
        CHECK(directory < 0 && (errno == ENOENT || errno == EACCES));
        CHECK(readlinkat(held, number, target, sizeof(target)) < 0);
        char data[4096];
        long n = syscall(SYS_getdents64, held, data, sizeof(data));
        CHECK(n < 0 && errno == EACCES);
        return 0;
    }
    CHECK(directory >= 0);
    snprintf(expected, sizeof(expected), "socket:[%llu]", (unsigned long long)ino);
    long length = readlinkat(directory, number, target, sizeof(target));
    CHECK(length == (long)strlen(expected) && !memcmp(target, expected, length));
    struct stat s;
    CHECK(!fstatat(directory, number, &s, AT_SYMLINK_NOFOLLOW) && S_ISLNK(s.st_mode));
    CHECK(!fstatat(directory, number, &s, 0) && S_ISSOCK(s.st_mode) && s.st_ino == ino);
    struct statx sx;
    CHECK(!statx(directory, number, 0, STATX_BASIC_STATS, &sx));
    CHECK(S_ISSOCK(sx.stx_mode) && sx.stx_ino == ino);
    CHECK(openat(directory, number, O_RDONLY) < 0 && errno == EACCES);
    CHECK(openat(directory, number, O_PATH) < 0 && errno == EACCES);
    char blocked[16];
    snprintf(blocked, sizeof(blocked), "%d", file);
    CHECK(readlinkat(directory, blocked, target, sizeof(target)) < 0);
    CHECK(fstatat(directory, blocked, &s, 0) < 0 && openat(directory, blocked, O_RDONLY) < 0);
    DIR *dir = fdopendir(directory);
    CHECK(dir);
    int found = 0;
    for (struct dirent *entry; (entry = readdir(dir)); ) {
        if (entry->d_name[0] == '.') continue;
        CHECK(entry->d_type == DT_LNK && strcmp(entry->d_name, blocked));
        if (!strcmp(entry->d_name, number)) ++found;
    }
    CHECK(found == 1 && !closedir(dir));
    return 0;
}

static int proc_start_time(unsigned long long *start) {
    char text[1024] = {};
    int fd = open("/proc/self/stat", O_RDONLY);
    CHECK(fd >= 0 && read(fd, text, sizeof text - 1) > 0 && !close(fd));
    char *end = strrchr(text, ')');
    CHECK(end);
    char *save = NULL, *word = strtok_r(end + 1, " \n", &save);
    unsigned long long bytes = 0, pages = 0;
    for (int field = 3; field <= 52; ++field) {
        CHECK(word);
        if (field == 20) CHECK(atoi(word) >= 1);
        if (field == 22) *start = strtoull(word, NULL, 10);
        if (field == 23) bytes = strtoull(word, NULL, 10);
        if (field == 24) pages = strtoull(word, NULL, 10);
        word = strtok_r(NULL, " \n", &save);
    }
    CHECK(!word && *start && bytes >= pages * 4096 && pages);
    return 0;
}

static int fifo_directory(void) {
    char dir[] = "/tmp/fifo-dir-XXXXXX", old[96], moved[96], path[128];
    CHECK(mkdtemp(dir));
    snprintf(old, sizeof old, "%s/bundle", dir);
    snprintf(moved, sizeof moved, "%s/.bundle", dir);
    CHECK(!mkdir(old, 0700));
    snprintf(path, sizeof path, "%s/log", old);
    CHECK(!mkfifo(path, 0600));
    int meta = open(path, O_PATH);
    struct stat s;
    CHECK(meta >= 0 && !fstat(meta, &s));
    CHECK(!rename(old, moved));
    CHECK(access(path, F_OK) == -1 && errno == ENOENT);
    CHECK(rmdir(moved) == -1 && errno == ENOTEMPTY);
    DIR *d = opendir(moved);
    CHECK(d);
    int seen = 0;
    for (struct dirent *e; (e = readdir(d)); ) {
        if (strcmp(e->d_name, "log")) continue;
        CHECK(e->d_type == DT_FIFO && e->d_ino == s.st_ino);
        ++seen;
    }
    CHECK(seen == 1);
    int reader = openat(dirfd(d), "log", O_RDONLY | O_NONBLOCK);
    snprintf(path, sizeof path, "/proc/self/fd/%d", meta);
    int writer = open(path, O_WRONLY | O_NONBLOCK);
    char c;
    CHECK(reader >= 0 && writer >= 0 && write(writer, "x", 1) == 1 && read(reader, &c, 1) == 1 && c == 'x');
    CHECK(!close(reader) && !close(writer) && !close(meta));
    CHECK(!unlinkat(dirfd(d), "log", 0) && !closedir(d));
    CHECK(!rmdir(moved) && !rmdir(dir));
    puts("FIFO DIRECTORY PASS");
    return 0;
}

static int proc_lifetime(void) {
    unsigned long long before = 0, after = 0;
    CHECK(!proc_start_time(&before));
    void *p = mmap(NULL, 1048576, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    memset(p, 1, 1048576);
    usleep(30000);
    CHECK(!proc_start_time(&after) && before == after && !munmap(p, 1048576));
    int pid = fork(), status;
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!proc_start_time(&after) && after > before);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    puts("PROC START TIME PASS");
    return 0;
}

static int proc_sockets(int mode) {
    int sock = socket(AF_INET, SOCK_STREAM, 0);
    int file = open("/proc/self/stat", O_RDONLY);
    int held = open("/proc/self/fd", O_DIRECTORY | O_RDONLY);
    struct stat s;
    CHECK(sock >= 0 && file >= 0 && held >= 0 && !fstat(sock, &s) && S_ISSOCK(s.st_mode));
    if (mode == NON_DUMPABLE) CHECK(!prctl(PR_SET_DUMPABLE, 0, 0, 0, 0));
    int pid = fork(), status;
    CHECK(pid >= 0);
    if (!pid) _exit(inspect_sockets(mode, sock, file, held, s.st_ino));
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    if (mode == NON_DUMPABLE) CHECK(!prctl(PR_SET_DUMPABLE, 1, 0, 0, 0));
    CHECK(!close(sock) && !close(file) && !close(held));
    return 0;
}

static int proc_socket_init(void *arg) {
    int *fds = arg;
    char name[16], data[256];
    snprintf(name, sizeof(name), "%d", fds[1]);
    CHECK(getpid() == 1 && getppid() == 0);
    CHECK(readlinkat(fds[0], name, data, sizeof(data)) < 0 && errno == EACCES);
    CHECK(syscall(SYS_getdents64, fds[0], data, sizeof(data)) < 0 && errno == EACCES);
    CHECK(!close(fds[0]) && !close(fds[1]));
    // Its own child can still use /proc/1/fd with *at calls.
    return proc_sockets(VISIBLE);
}

static int proc_socket_scopes(void) {
    CHECK(!proc_sockets(VISIBLE) && !proc_sockets(NON_DUMPABLE) && !proc_sockets(NEW_USER));
    int pid = fork(), status;
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWUSER | CLONE_NEWNS));
        CHECK(!proc_sockets(VISIBLE) && !proc_sockets(NEW_MOUNT));
        int fds[] = {open("/proc/self/fd", O_DIRECTORY | O_RDONLY), socket(AF_INET, SOCK_STREAM, 0)};
        CHECK(fds[0] >= 0 && fds[1] >= 0);
        int init = clone(proc_socket_init, stack + sizeof(stack), CLONE_NEWPID | SIGCHLD, fds);
        CHECK(init > 1 && waitpid(init, &status, 0) == init && !status);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    puts("PROC SOCKET VISIBILITY PASS");
    return 0;
}

static int network_mount(void) {
    char dir[] = "/tmp/netns-XXXXXX", path[96];
    CHECK(mkdtemp(dir));
    snprintf(path, sizeof(path), "%s/stack", dir);
    int target = open(path, O_RDONLY | O_CREAT | O_EXCL, 0600);
    CHECK(target >= 0 && !close(target));
    CHECK(!mount(dir, dir, NULL, MS_BIND | MS_REC, NULL));
    CHECK(!mount(NULL, dir, NULL, MS_SHARED | MS_REC, NULL));
    int original = open("/proc/self/ns/net", O_RDONLY), status;
    CHECK(original >= 0);
    int pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWNS | CLONE_NEWNET));
        char source[80];
        snprintf(source, sizeof(source), "/proc/%d/task/%ld/ns/net", getpid(), syscall(SYS_gettid));
        CHECK(!mount(source, path, NULL, MS_BIND | MS_SHARED | MS_REC, NULL));
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    int saved = open(path, O_RDONLY | O_CLOEXEC);
    struct stat a, b;
    struct statfs fs;
    CHECK(saved >= 0 && !fstat(saved, &a) && !fstat(original, &b));
    CHECK(a.st_ino != b.st_ino);
    CHECK(!statfs(path, &fs) && fs.f_type == 0x6e736673);
    CHECK(unlink(path) == -1 && errno == EBUSY);
    CHECK(!umount2(path, MNT_DETACH));
    CHECK(!unlink(path) && !umount(dir) && !rmdir(dir));
    CHECK(!setns(saved, CLONE_NEWNET));
    CHECK(!stat("/proc/self/ns/net", &b) && a.st_ino == b.st_ino);
    CHECK(!setns(original, CLONE_NEWNET) && !close(original) && !close(saved));
    puts("NETWORK MOUNT PASS");
    return 0;
}

static const char ping_range[] = "/proc/sys/net/ipv4/ping_group_range";

static int ping_groups(void) {
    CHECK(socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP) < 0 && errno == EACCES);
    CHECK(write_file(ping_range, "10 20") == 5);
    CHECK(socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP) < 0 && errno == EACCES);
    CHECK(write_file(ping_range, "0 bad") == -1 && errno == EINVAL);
    CHECK(write_file(ping_range, "0 2147483647") == 12);
    int echo = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, IPPROTO_ICMP);
    int other = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, IPPROTO_ICMP);
    CHECK(echo >= 0 && other >= 0);
    struct sockaddr_in dst = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    unsigned char req[] = {8, 0, 0, 0, 0, 1, 0, 7, 'L', 'X', 'E'}, reply[64];
    CHECK(sendto(echo, req, sizeof req, 0, (struct sockaddr *)&dst, sizeof dst) == sizeof req);
    CHECK(read(other, reply, sizeof reply) == -1 && errno == EAGAIN);
    int own = open("/proc/self/ns/net", O_RDONLY);
    CHECK(own >= 0 && !unshare(CLONE_NEWNET));
    CHECK(socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP) < 0 && errno == EACCES);
    CHECK(write_file(ping_range, "0 0") == 3);
    int isolated = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, IPPROTO_ICMP);
    CHECK(isolated >= 0 && read(isolated, reply, sizeof reply) == -1 && errno == EAGAIN);
    CHECK(!close(isolated) && !setns(own, CLONE_NEWNET) && !close(own));
    CHECK(recv(echo, reply, sizeof reply, MSG_PEEK) == sizeof req);
    CHECK(read(echo, reply, sizeof reply) == sizeof req);
    CHECK(!reply[0] && !reply[1] && (reply[4] || reply[5] > 1));
    CHECK(!memcmp(reply + 6, req + 6, sizeof req - 6));
    CHECK(!close(echo) && !close(other));
    CHECK(write_file(ping_range, "1 0") == 3);
    CHECK(socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP) < 0 && errno == EACCES);
    return 0;
}

static int loopback_flags(int admin) {
    int fd = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, 0);
    struct ifreq req = { .ifr_name = "lo" };
    CHECK(fd >= 0 && !ioctl(fd, SIOCGIFFLAGS, &req));
    CHECK(req.ifr_flags == (IFF_UP | IFF_RUNNING | IFF_LOOPBACK));
    req.ifr_flags = 0;
    if (!admin) {
        CHECK(ioctl(fd, SIOCSIFFLAGS, &req) == -1 && errno == EPERM);
    } else {
        struct sockaddr_in addr = { .sin_family = AF_INET, .sin_port = htons(29717),
                                    .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
        CHECK(!bind(fd, (struct sockaddr *)&addr, sizeof(addr)));
        CHECK(!ioctl(fd, SIOCSIFFLAGS, &req));
        CHECK(!ioctl(fd, SIOCGIFFLAGS, &req) && req.ifr_flags == IFF_LOOPBACK);
        CHECK(sendto(fd, "X", 1, 0, (struct sockaddr *)&addr, sizeof(addr)) == -1 && errno == ENETUNREACH);
        req.ifr_flags = IFF_UP;
        CHECK(!ioctl(fd, SIOCSIFFLAGS, &req));
        CHECK(sendto(fd, "Y", 1, 0, (struct sockaddr *)&addr, sizeof(addr)) == 1);
        char c;
        CHECK(read(fd, &c, 1) == 1 && c == 'Y');
        req.ifr_flags = 0;
        CHECK(!ioctl(fd, SIOCSIFFLAGS, &req)); // Restore through RTM_NEWLINK.
    }
    strcpy(req.ifr_name, "missing");
    CHECK(ioctl(fd, SIOCGIFFLAGS, &req) < 0 && errno == ENODEV);
    CHECK(!close(fd));
    return 0;
}

static int network_loopback(void) {
    int route = socket(AF_NETLINK, SOCK_RAW, NETLINK_ROUTE);
    CHECK(route >= 0);
    struct sockaddr_nl kernel = { .nl_family = AF_NETLINK };
    struct {
        struct nlmsghdr h;
        struct ifinfomsg link;
    } req = {
        .h = { .nlmsg_len = sizeof(req), .nlmsg_type = RTM_NEWLINK,
               .nlmsg_flags = NLM_F_REQUEST | NLM_F_ACK, .nlmsg_seq = 79 },
        .link = { .ifi_index = 1, .ifi_flags = IFF_UP, .ifi_change = IFF_UP },
    };
    CHECK(sendto(route, &req, sizeof(req), 0, (struct sockaddr *)&kernel,
                 sizeof(kernel)) == sizeof(req));
    struct { struct nlmsghdr h; struct nlmsgerr ack; } reply;
    CHECK(recv(route, &reply, sizeof(reply), MSG_DONTWAIT) == sizeof(reply));
    CHECK(reply.h.nlmsg_type == NLMSG_ERROR && !reply.h.nlmsg_flags);
    CHECK(reply.h.nlmsg_seq == 79 && !reply.ack.error);
    CHECK(!memcmp(&reply.ack.msg, &req.h, sizeof(req.h)));
    req.link.ifi_flags = 0;
    CHECK(sendto(route, &req, sizeof(req), 0, (struct sockaddr *)&kernel,
                 sizeof(kernel)) == -1 && errno == EOPNOTSUPP);
    CHECK(!close(route));
    return 0;
}

static int check_forwarding(int active, int admin) {
    const char *path = "/proc/sys/net/ipv4/ip_forward";
    char state[4];
    int fd = open(path, O_RDONLY);
    CHECK(fd >= 0);
    CHECK(read(fd, state, sizeof state) == 2 && !memcmp(state, active ? "1\n" : "0\n", 2));
    CHECK(!close(fd));
    if (!admin) CHECK(open(path, O_WRONLY) == -1 && errno == EACCES);
    return 0;
}

static int network_stacks(void) {
    CHECK(!loopback_flags(0));
    CHECK(!check_forwarding(0, 1));
    int sysctl = open("/proc/sys/net/ipv4/ip_forward", O_CREAT | O_WRONLY | O_TRUNC, 0644);
    CHECK(sysctl >= 0);
    CHECK(write(sysctl, "2", 1) == -1 && errno == EINVAL);
    CHECK(write(sysctl, "1\n", 2) == 2 && !check_forwarding(1, 1));
    int bridge_status;
    int observer = fork();
    CHECK(observer >= 0);
    if (!observer) {
        CHECK(!setuid(1000));
        CHECK(write(sysctl, "0", 1) == -1 && errno == EPERM);
        CHECK(!check_forwarding(1, 0));
        _exit(0);
    }
    CHECK(waitpid(observer, &bridge_status, 0) == observer && !bridge_status);
    int initial = open("/proc/self/ns/net", O_RDONLY | O_CLOEXEC);
    int handles[2], udp[2], tcp[2], local[2], control[2];
    CHECK(!socketpair(AF_UNIX, SOCK_STREAM, 0, control));
    CHECK(write(control[0], "C", 1) == 1);
    struct stat identity[2], original, observed;
    struct sockaddr_in addr = { .sin_family = AF_INET, .sin_port = htons(29663),
                                .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    struct sockaddr_un abstract = { .sun_family = AF_UNIX, .sun_path = "\0netns-test" };
    CHECK(initial >= 0 && !fstat(initial, &original));
    CHECK(setns(initial, CLONE_NEWNS) == -1 && errno == EINVAL);
    CHECK(setns(-1, CLONE_NEWNET) == -1 && errno == EBADF);
    for (int i = 0; i < 2; i++) {
        CHECK(!unshare(CLONE_NEWNET));
        CHECK(!loopback_flags(1));
        CHECK(!network_loopback());
        CHECK(!ping_groups());
        CHECK(!check_forwarding(0, 0));
        CHECK(write(sysctl, "0", 1) == -1 && errno == EPERM);
        int handle = open("/proc/self/ns/net", O_RDONLY);
        CHECK(handle >= 0 && !fstat(handle, identity+i));
        CHECK(identity[i].st_ino != original.st_ino);
        handles[i] = dup(handle);
        CHECK(handles[i] >= 0 && !close(handle));
        udp[i] = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, 0);
        tcp[i] = socket(AF_INET, SOCK_STREAM, 0);
        local[i] = socket(AF_UNIX, SOCK_STREAM, 0);
        CHECK(udp[i] >= 0 && !bind(udp[i], (struct sockaddr *)&addr, sizeof(addr)));
        CHECK(tcp[i] >= 0 && !bind(tcp[i], (struct sockaddr *)&addr, sizeof(addr)));
        CHECK(!listen(tcp[i], 4));
        CHECK(local[i] >= 0 && !bind(local[i], (struct sockaddr *)&abstract, sizeof(abstract)));
        char byte = 'A' + i;
        CHECK(sendto(udp[i], &byte, 1, 0, (struct sockaddr *)&addr, sizeof(addr)) == 1);
    }
    CHECK(identity[0].st_ino != identity[1].st_ino);
    char token;
    CHECK(read(control[1], &token, 1) == 1 && token == 'C');
    CHECK(!close(control[0]) && !close(control[1]));
    CHECK(!setns(initial, CLONE_NEWNET));
    for (int i = 0; i < 2; i++) {
        CHECK(!setns(handles[i], 0));
        CHECK(!stat("/proc/self/ns/net", &observed) && observed.st_ino == identity[i].st_ino);
        char byte;
        CHECK(recv(udp[i], &byte, 1, 0) == 1 && byte == 'A'+i);
        CHECK(recv(udp[i], &byte, 1, 0) < 0 && errno == EAGAIN);
        int client = socket(AF_INET, SOCK_STREAM, 0);
        CHECK(client >= 0 && !connect(client, (struct sockaddr *)&addr, sizeof(addr)));
        int server = accept(tcp[i], NULL, NULL);
        CHECK(server >= 0);
        byte = 'X' + i;
        CHECK(send(client, &byte, 1, 0) == 1);
        CHECK(recv(server, &byte, 1, 0) == 1 && byte == 'X'+i);
        CHECK(!close(server) && !close(client));
    }
    // Close foreign descriptors while their slot and port numbers
    // are also in use in the current stack.
    CHECK(!close(udp[0]) && !close(tcp[0]) && !close(local[0]));
    CHECK(sendto(udp[1], "Z", 1, 0, (struct sockaddr *)&addr, sizeof(addr)) == 1);
    char last;
    CHECK(recv(udp[1], &last, 1, 0) == 1 && last == 'Z');
    CHECK(!close(udp[1]) && !close(tcp[1]) && !close(local[1]));
    CHECK(!setns(initial, 0));
    CHECK(!check_forwarding(1, 1));
    CHECK(write(sysctl, "0", 1) == 1 && !close(sysctl) && !check_forwarding(0, 1));
    int status;
    long pid = syscall(SYS_clone, CLONE_NEWNET | SIGCHLD, 0, 0, 0, 0);
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!stat("/proc/self/ns/net", &observed) && observed.st_ino != original.st_ino);
        CHECK(!setns(handles[0], CLONE_NEWNET));
        CHECK(!stat("/proc/self/ns/net", &observed) && observed.st_ino == identity[0].st_ino);
        CHECK(!setuid(1000));
        CHECK(!loopback_flags(0));
        CHECK(write_file(ping_range, "0 1") < 0 && errno == EACCES);
        CHECK(unshare(CLONE_NEWNET) < 0 && errno == EPERM);
        CHECK(setns(initial, CLONE_NEWNET) < 0 && errno == EPERM);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(!close(initial) && !close(handles[0]) && !close(handles[1]));
    puts("NETWORK STACKS PASS");
    return 0;
}

static int network_handle(void) {
    char name[96], link[96], target[96] = {}, opened[96] = {};
    snprintf(name, sizeof(name), "/proc/%d/task/%ld/ns/net", getpid(), syscall(SYS_gettid));
    struct statfs fs;
    struct stat a, b;
    CHECK(!statfs(name, &fs) && fs.f_type == 0x6e736673);
    CHECK(!stat("/proc/self/ns/net", &a));
    int fd = open(name, O_RDONLY | O_CLOEXEC);
    CHECK(fd >= 0 && !fstat(fd, &b) && a.st_ino == b.st_ino);
    CHECK(!fstatfs(fd, &fs) && fs.f_type == 0x6e736673);
    CHECK(ioctl(fd, 0xb703) == CLONE_NEWNET);
    CHECK(readlink(name, target, sizeof(target)-1) > 5 && !strncmp(target, "net:[", 5));
    snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
    CHECK(readlink(link, opened, sizeof(opened)-1) > 5 && !strcmp(target, opened));
    CHECK(!close(fd));
    puts("NETWORK HANDLE PASS");
    return 0;
}

static void *worker_fork(void *arg) {
    if (network_handle()) return (void *)1;
    pid_t parent = getpid();
    if (getppid() != *(pid_t *)arg)
        return (void *)1;
    pid_t child = fork();
    if (!child)
        _exit(getppid() == parent ? 0 : 1);
    int status;
    if (child < 0 || waitpid(child, &status, 0) != child || status)
        return (void *)1;
    return NULL;
}

/* A worker starts a separate process, then wins the exit_group race.
   The grandchild must still be waitable by the supervising process. */
static void *worker_exit_group(void *arg) {
    int *fds = arg;
    pid_t pid = fork();
    if (!pid) {
        char c;
        _exit(read(fds[0], &c, 1) == 1 ? 39 : 38);
    }
    _exit(pid > 0 && write(fds[1], &pid, sizeof pid) == sizeof pid ? 0 : 1);
}

static int worker_adoption(int subreaper) {
    int gate[2], ready[2], status;
    CHECK(!prctl(PR_SET_CHILD_SUBREAPER, subreaper, 0, 0, 0));
    CHECK(!pipe(gate) && !pipe(ready));
    pid_t pid = fork(), child;
    CHECK(pid >= 0);
    if (!pid) {
        pthread_t thread;
        int fds[] = {gate[0], ready[1]};
        if (pthread_create(&thread, NULL, worker_exit_group, fds)) _exit(1);
        for (;;) usleep(10000);
    }
    CHECK(!close(gate[0]) && !close(ready[1]));
    CHECK(read(ready[0], &child, sizeof child) == sizeof child);
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(write(gate[1], "x", 1) == 1);
    CHECK(waitpid(child, &status, 0) == child && status == (39 << 8));
    CHECK(!close(gate[1]) && !close(ready[0]));
    CHECK(!prctl(PR_SET_CHILD_SUBREAPER, 0, 0, 0, 0));
    puts("WORKER ADOPTION PASS");
    return 0;
}

static int worker_ppid(void) {
    pid_t parent = getppid();
    pthread_t thread;
    void *result;
    CHECK(!pthread_create(&thread, NULL, worker_fork, &parent));
    CHECK(!pthread_join(thread, &result) && !result);
    puts("PARENT PROCESS ID PASS");
    return 0;
}

static int shared_mounts(void) {
    char dir[] = "/tmp/peer-XXXXXX", child[128], path[144];
    CHECK(mkdtemp(dir));
    snprintf(child, sizeof(child), "%s/child", dir);
    snprintf(path, sizeof(path), "%s/visible", child);
    CHECK(!mkdir(child, 0700));
    CHECK(mount(NULL, dir, NULL, MS_SHARED | MS_REC, NULL) < 0 && errno == EINVAL);
    CHECK(!mount(dir, dir, NULL, MS_BIND | MS_REC, NULL));
    CHECK(!mount(NULL, dir, NULL, MS_SHARED | MS_REC, NULL));
    int fd = open("/proc/self/mountinfo", O_RDONLY);
    char info[4096] = {};
    CHECK(fd >= 0 && read(fd, info, sizeof(info)-1) > 0 && !close(fd));
    CHECK(strstr(info, " shared:"));
    int status;
    for (int step = 0; step < 3; step++) {
        pid_t pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            CHECK(!unshare(CLONE_NEWNS));
            if (!step) {
                CHECK(!mount("tmpfs", child, "tmpfs", MS_NODEV | MS_NOSUID, "size=4096"));
                CHECK(!mkdir(path, 0700));
            } else {
                if (step == 1) CHECK(!mount(NULL, dir, NULL, MS_PRIVATE | MS_REC, NULL));
                CHECK(!umount2(child, MNT_DETACH));
                CHECK(access(path, F_OK) < 0 && errno == ENOENT);
                if (step == 1) {
                    CHECK(!mount("tmpfs", child, "tmpfs", MS_NODEV, "size=4096"));
                    CHECK(!access(child, F_OK) && access(path, F_OK) < 0 && errno == ENOENT);
                }
            }
            _exit(0);
        }
        CHECK(waitpid(pid, &status, 0) == pid && !status);
        if (step < 2) CHECK(!access(path, F_OK));
    }
    CHECK(access(path, F_OK) < 0 && errno == ENOENT);

    int sync[2];
    CHECK(!socketpair(AF_UNIX, SOCK_STREAM, 0, sync));
    pid_t slave = fork();
    CHECK(slave >= 0);
    char token = 's';
    if (!slave) {
        close(sync[0]);
        CHECK(!unshare(CLONE_NEWNS));
        CHECK(!mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL));
        int mounts = open("/proc/self/mountinfo", O_RDONLY);
        char view[4096] = {};
        CHECK(mounts >= 0 && read(mounts, view, sizeof view - 1) > 0 && !close(mounts));
        CHECK(strstr(view, " master:"));
        CHECK(write(sync[1], &token, 1) == 1 && read(sync[1], &token, 1) == 1);
        CHECK(!access(path, F_OK));
        CHECK(write(sync[1], &token, 1) == 1 && read(sync[1], &token, 1) == 1);
        CHECK(access(path, F_OK) < 0 && errno == ENOENT);
        CHECK(!mount("tmpfs", child, "tmpfs", MS_NODEV, "size=4096"));
        CHECK(!mkdir(path, 0700));
        CHECK(write(sync[1], &token, 1) == 1 && read(sync[1], &token, 1) == 1);
        CHECK(!umount2(child, MNT_DETACH));
        _exit(0);
    }
    close(sync[1]);
    CHECK(read(sync[0], &token, 1) == 1);
    CHECK(!mount("tmpfs", child, "tmpfs", MS_NODEV, "size=4096"));
    CHECK(!mkdir(path, 0700));
    CHECK(write(sync[0], &token, 1) == 1 && read(sync[0], &token, 1) == 1);
    CHECK(!umount2(child, MNT_DETACH));
    CHECK(write(sync[0], &token, 1) == 1 && read(sync[0], &token, 1) == 1);
    CHECK(access(path, F_OK) < 0 && errno == ENOENT);
    CHECK(write(sync[0], &token, 1) == 1 && !close(sync[0]));
    CHECK(waitpid(slave, &status, 0) == slave && !status);
    CHECK(umount2(child, MNT_DETACH) == -1 && errno == EINVAL);
    CHECK(!umount(dir) && !rmdir(child) && !rmdir(dir));
    puts("SHARED MOUNTS PASS");
    return 0;
}

static int launch_tmpfs(void) {
    char dir[] = "/tmp/launch-shm-XXXXXX", path[128];
    CHECK(mkdtemp(dir));
    snprintf(path, sizeof(path), "%s/visible", dir);
    struct stat before, after;
    CHECK(!stat("/proc/self/ns/mnt", &before));
    CHECK(!mount("shm", dir, "tmpfs", MS_NOSUID | MS_NODEV | MS_NOEXEC,
                 "mode=1777,size=67108864"));
    CHECK(!stat("/proc/self/ns/mnt", &after) && before.st_ino == after.st_ino);
    int pid = fork(), status;
    CHECK(pid >= 0);
    if (!pid) {
        struct statfs fs;
        CHECK(!statfs(dir, &fs) && fs.f_type == 0x01021994);
        CHECK(fs.f_blocks * fs.f_bsize == 64 * 1024 * 1024);
        CHECK(!mkdir(path, 0700));
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(!access(path, F_OK) && !umount2(dir, MNT_DETACH));
    CHECK(access(path, F_OK) == -1 && errno == ENOENT);
    CHECK(!rmdir(dir));
    puts("LAUNCH TMPFS PASS");
    return 0;
}

static int proc_container(void) {
    char dir[] = "/tmp/pid-proc-XXXXXX", source[] = "/tmp/config-XXXXXX";
    CHECK(mkdtemp(dir));
    char shm[] = "/tmp/pid-shm-XXXXXX";
    CHECK(mkdtemp(shm));
    char barrier[96];
    snprintf(barrier, sizeof barrier, "%s.fifo", dir);
    CHECK(!mkfifo(barrier, 0600));
    int meta = open(barrier, O_PATH);
    int reader = open(barrier, O_RDONLY | O_NONBLOCK);
    CHECK(meta >= 0 && reader >= 0);
    int config = mkstemp(source);
    CHECK(config >= 0 && write(config, "cfg", 3) == 3 && !close(config));
    int status;
    long pid = syscall(SYS_clone, CLONE_NEWNS | CLONE_NEWPID | SIGCHLD, 0, 0, 0, 0);
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(getpid() == 1 && !mount(NULL, "/", NULL, MS_PRIVATE | MS_REC, NULL));
        CHECK(!mount(dir, dir, NULL, MS_BIND | MS_REC, NULL));
        CHECK(!chdir(dir) && !mkdir("proc", 0700) && !mkdir("old", 0700));
        int hidden = open("proc/secret", O_CREAT | O_WRONLY, 0600);
        CHECK(hidden >= 0 && !close(hidden));
        int target = open("proc", O_PATH | O_DIRECTORY);
        CHECK(target >= 0);
        char link[64];
        snprintf(link, sizeof link, "/proc/self/fd/%d", target);
        CHECK(mount("proc", link, "proc", 0, NULL) < 0 && errno == EOPNOTSUPP);
        CHECK(!mount("proc", link, "proc", MS_NOSUID | MS_NODEV | MS_NOEXEC, NULL));
        CHECK(!close(target));
        target = open("config", O_CREAT | O_WRONLY, 0600);
        CHECK(target >= 0 && write(target, "old", 3) == 3 && !close(target));
        target = open("config", O_PATH);
        CHECK(target >= 0);
        snprintf(link, sizeof link, "/proc/self/fd/%d", target);
        CHECK(!mount(source, link, NULL, MS_BIND | MS_REC, NULL));
        CHECK(!mount(NULL, link, NULL, MS_PRIVATE | MS_REC, NULL));
        CHECK(!mount(NULL, link, NULL, MS_REMOUNT | MS_BIND | MS_RDONLY, NULL));
        CHECK(!close(target));
        CHECK(unlink(source) < 0 && unlink("config") < 0);
        CHECK(!mkdir("sys", 0700));
        CHECK(!mount("sysfs", "sys", "sysfs", MS_RDONLY | MS_NOSUID | MS_NODEV | MS_NOEXEC, NULL));
        CHECK(!access("sys/devices/system/cpu/online", R_OK));
        target = open("sys/fs/cgroup", O_PATH | O_DIRECTORY);
        CHECK(target >= 0);
        snprintf(link, sizeof link, "/proc/self/fd/%d", target);
        unsigned long flags = MS_NOSUID | MS_NODEV | MS_NOEXEC;
        CHECK(mount("tmpfs", "sys/devices", "tmpfs", flags, "mode=755") < 0);
        CHECK(!mount("cgroup", link, "tmpfs", flags | MS_REC | MS_RELATIME, "size=1024k") && !close(target));
        struct statfs cgfs;
        CHECK(!statfs("sys/fs/cgroup", &cgfs) && cgfs.f_blocks * cgfs.f_bsize == 1024 * 1024);
        CHECK(!mkdir("sys/fs/cgroup/test", 0755));
        CHECK(!umount("sys/fs/cgroup") && access("sys/fs/cgroup/test", F_OK) < 0);
        CHECK(mkdir("sys/fs/cgroup/test", 0755) < 0 && errno == EROFS);
        CHECK(!mkdir("dev", 0755));
        CHECK(!mount("tmpfs", "dev", "tmpfs", MS_NOEXEC | MS_NOSUID, "size=1m,mode=755"));
        mode_t saved = umask(0);
        CHECK(!mknod("dev/null", S_IFCHR | 0666, makedev(1,3)));
        CHECK(!mknod("dev/zero", S_IFCHR | 0644, makedev(1,5)));
        CHECK(!mknod("dev/entropy", S_IFCHR | 0600, makedev(1,9)));
        umask(saved);
        CHECK(mknod("dev/null", S_IFCHR | 0600, makedev(1,3)) < 0 && errno == EEXIST);
        CHECK(mknod("dev/block", S_IFBLK | 0600, makedev(8,0)) < 0);
        CHECK(mknod("dev/raw", S_IFCHR | 0600, makedev(1,1)) < 0);
        struct stat devstat;
        CHECK(!stat("dev/null", &devstat) && S_ISCHR(devstat.st_mode)
            && (devstat.st_mode & 0777) == 0666 && devstat.st_rdev == makedev(1,3));
        struct statx devx;
        CHECK(!statx(AT_FDCWD, "dev/zero", 0, STATX_BASIC_STATS, &devx)
            && devx.stx_rdev_major == 1 && devx.stx_rdev_minor == 5);
        int held_dev = open("dev/null", O_PATH | O_NOFOLLOW);
        CHECK(held_dev >= 0);
        snprintf(link, sizeof link, "/proc/self/fd/%d", held_dev);
        CHECK(!chown(link, 0, 0) && !chmod(link, 0666));
        CHECK(chown(link, 1, 0) < 0 && errno == EPERM);
        CHECK(lchown(link, 0, 0) < 0 && !close(held_dev));
        int entropy = open("dev/entropy", O_RDONLY);
        char random[16];
        CHECK(entropy >= 0 && read(entropy, random, sizeof random) == sizeof random && !close(entropy));
        CHECK(!mkdir("dev/shm", 01777) && !mkdir("dev/shm/covered", 0700));
        CHECK(!mount("shm", shm, "tmpfs", flags, "mode=1777,size=8k"));
        char origin[128];
        snprintf(origin, sizeof origin, "%s/before", shm);
        CHECK(!mkdir(origin, 0700) && !mkdir("dev/alias", 0700));
        CHECK(!mount("tmpfs", origin, "tmpfs", flags, "size=4k"));
        CHECK(mount(shm, "dev/alias", NULL, flags | MS_BIND | MS_REC, NULL) < 0 && errno == EBUSY);
        CHECK(!umount(origin));
        CHECK(!mount(shm, "dev/alias", NULL, flags | MS_BIND | MS_REC, NULL));
        int retained = open("dev/alias/message", O_CREAT | O_RDWR, 0600);
        CHECK(retained >= 0 && write(retained, "x", 1) == 1);
        CHECK(!umount2("dev/alias", MNT_DETACH) && access("dev/alias/message", F_OK) < 0);
        char byte;
        CHECK(pread(retained, &byte, 1, 0) == 1 && byte == 'x' && !close(retained));
        CHECK(!mount(shm, "dev/alias", NULL, flags | MS_BIND | MS_REC, NULL));
        CHECK(!mount(NULL, "dev/alias", NULL, flags | MS_REMOUNT | MS_BIND, NULL));
        CHECK(!access("dev/alias/before", F_OK) && !mkdir("dev/alias/after", 0700));
        snprintf(origin, sizeof origin, "%s/after", shm);
        CHECK(!access(origin, F_OK));
        target = open("dev/shm", O_PATH | O_DIRECTORY);
        CHECK(target >= 0);
        snprintf(link, sizeof link, "/proc/self/fd/%d", target);
        CHECK(!mount("shm", link, "tmpfs", flags, "mode=1777,size=67108864") && !close(target));
        CHECK(access("dev/shm/covered", F_OK) < 0 && errno == ENOENT);
        CHECK(!mkdir("dev/shm/private", 0700) && access("/dev/shm/private", F_OK) < 0);
        CHECK(mknod("dev/shm/forbidden", S_IFCHR | 0600, makedev(1,3)) < 0 && errno == EPERM);
        CHECK(!mount("tmpfs", "sys/fs/cgroup", "tmpfs", flags, "mode=755"));
        CHECK(!mkdir("sys/fs/cgroup/test", 0755));
        const char *group = "/sys/fs/cgroup/devices/test-bind";
        CHECK(!mkdir(group, 0755));
        int deny = open("/sys/fs/cgroup/devices/test-bind/devices.deny", O_WRONLY);
        CHECK(deny >= 0 && write(deny, "c 1:9 rwm", 9) == 9 && !close(deny));
        int tasks = open("/sys/fs/cgroup/devices/test-bind/cgroup.procs", O_WRONLY);
        CHECK(tasks >= 0 && write(tasks, "0", 1) == 1 && !close(tasks));
        CHECK(open("dev/entropy", O_RDONLY) < 0 && access("dev/entropy", R_OK) < 0);
        CHECK(mknod("dev/again", S_IFCHR | 0600, makedev(1,9)) < 0 && errno == EPERM);
        CHECK(!mkdir("sys/fs/cgroup/devices", 0755));
        flags |= MS_BIND | MS_REC | MS_RDONLY;
        CHECK(mount("/sys/fs/cgroup/devices", "sys/fs/cgroup/devices", NULL, flags, NULL) < 0 && errno == EPERM);
        target = open("sys/fs/cgroup/devices", O_PATH | O_DIRECTORY);
        CHECK(target >= 0);
        snprintf(link, sizeof link, "/proc/self/fd/%d", target);
        unsigned long initial = (flags & ~MS_RDONLY) | MS_RELATIME;
        CHECK(mount("/sys/fs/cgroup/devices", link, NULL, initial, NULL) < 0 && errno == EPERM);
        CHECK(!mount(group, link, NULL, initial, NULL));
        CHECK(open("sys/fs/cgroup/devices/devices.allow", O_WRONLY) < 0 && errno == EROFS);
        CHECK(!mount(group, link, NULL, flags | MS_REMOUNT | MS_RELATIME, NULL));
        CHECK(mount(group, link, NULL, (flags | MS_REMOUNT) & ~MS_RDONLY, NULL) < 0);
        CHECK(!close(target));
        target = open("sys/fs/cgroup/devices", O_PATH | O_DIRECTORY);
        CHECK(target >= 0);
        snprintf(link, sizeof link, "/proc/self/fd/%d", target);
        CHECK(!mount(group, link, NULL, flags | MS_REMOUNT, NULL) && !close(target));
        int view = open("sys/fs/cgroup/devices", O_RDONLY | O_DIRECTORY);
        CHECK(view >= 0 && openat(view, "devices.allow", O_WRONLY) < 0 && errno == EROFS);
        CHECK(access("proc/secret", F_OK) == -1 && errno == ENOENT);
        int fd = open("proc", O_RDONLY | O_DIRECTORY);
        CHECK(fd >= 0 && !faccessat(fd, "1/status", F_OK, 0));
        int sysctl = open("proc/sys", O_PATH | O_DIRECTORY);
        CHECK(sysctl >= 0);
        snprintf(link, sizeof link, "/proc/self/fd/%d", sysctl);
        CHECK(!mount(link, link, NULL, MS_BIND | MS_REC, NULL));
        CHECK(!mount(NULL, link, NULL, MS_BIND | MS_REC | MS_REMOUNT | MS_RDONLY, NULL));
        CHECK(!close(sysctl));
        CHECK(open("proc/sys/net/ipv4/ip_forward", O_WRONLY) < 0 && errno == EROFS);
        CHECK(!syscall(SYS_pivot_root, ".", "old") && !chdir("/"));
        CHECK(!umount2("/old", MNT_DETACH) && !rmdir("/old"));
        // The metadata descriptor is the only link to the original FIFO.
        CHECK(!close(reader) && access(barrier, F_OK) == -1 && errno == ENOENT);
        snprintf(link, sizeof link, "/proc/self/fd/%d", meta);
        int writer = open(link, O_WRONLY | O_CLOEXEC);
        CHECK(writer >= 0 && write(writer, "x", 1) == 1 && !close(writer));
        CHECK(openat(meta, "..", O_RDONLY | O_DIRECTORY) < 0 && !close(meta));
        int stat = openat(fd, "self/status", O_RDONLY);
        CHECK(stat >= 0 && !close(stat) && !close(fd));
        CHECK(!access("/proc/1/status", F_OK));
        struct statfs fs;
        CHECK(!statfs("/sys", &fs) && fs.f_type == 0x62656572 && (fs.f_flags & 15) == 15);
        CHECK(mount("/dev/null", "/sys/firmware", NULL, MS_BIND, NULL) < 0 && errno == ENOENT);
        CHECK(mount("/dev/null", "/sys/devices", NULL, MS_BIND, NULL) < 0 && errno == ENOTDIR);
        CHECK(mount("/dev/null", "/sys/devices/system/cpu/online", NULL, MS_BIND, NULL) < 0 && errno == EPERM);
        CHECK(!access("/sys/devices/system/cpu/online", R_OK));
        puts("SYSFS BIND TARGET PASS");
        CHECK(!access("/sys/fs/cgroup/test", F_OK));
        CHECK(access("/sys/fs/cgroup/devices/test-bind/cgroup.procs", F_OK) < 0);
        CHECK(access("/sys/fs/cgroup/devices/tasks", W_OK) < 0 && errno == EROFS);
        int policy = openat(view, "devices.list", O_RDONLY);
        char rule[64];
        CHECK(policy >= 0 && read(policy, rule, sizeof rule) > 0 && !close(policy) && !close(view));
        CHECK(mkdir("/sys/fs/cgroup/devices/sub", 0755) < 0 && errno == EROFS);
        puts("READONLY CGROUP BIND PASS");
        puts("PRIVATE CGROUP TMPFS PASS");
        int nullfd = open("/dev/null", O_RDWR);
        CHECK(nullfd >= 0 && write(nullfd, "a", 1) == 1 && !read(nullfd, &byte, 1));
        CHECK(!fstat(nullfd, &devstat) && devstat.st_rdev == makedev(1,3) && !close(nullfd));
        int zero = open("/dev/zero", O_RDONLY);
        CHECK(zero >= 0 && !unlink("/dev/zero"));
        byte = 1;
        CHECK(read(zero, &byte, 1) == 1 && byte == 0 && !close(zero));
        struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
        struct __user_cap_data_struct cap[2] = {};
        CHECK(!syscall(SYS_capget, &h, cap));
        cap[0].effective &= ~(1U << CAP_MKNOD);
        CHECK(!syscall(SYS_capset, &h, cap));
        CHECK(mknod("/dev/again", S_IFCHR | 0600, makedev(1,3)) < 0 && errno == EPERM);
        puts("PRIVATE CHARACTER DEVICES PASS");
        CHECK(mount("/proc/bus", "/proc/bus", NULL, MS_BIND | MS_REC, NULL) < 0 && errno == ENOENT);
        CHECK(access("/proc/sys/net/ipv4/ip_forward", W_OK) < 0 && errno == EROFS);
        CHECK(!access("/proc/sys/net/ipv4/ip_forward", R_OK));
        CHECK(!umount2("/proc/sys", MNT_DETACH));
        CHECK(!mount("/proc/sys", "/proc/sys", NULL, MS_BIND | MS_REC, NULL));
        CHECK(!mount(NULL, "/proc/sys", NULL, MS_BIND | MS_REMOUNT | MS_RDONLY, NULL));
        CHECK(open("/proc/sys/net/ipv4/ip_forward", O_WRONLY) < 0 && errno == EROFS);
        puts("READONLY SYSCTL PASS");
        CHECK(!statfs("/dev/shm", &fs) && fs.f_type == 0x01021994);
        CHECK((unsigned long long)fs.f_blocks * fs.f_bsize == 67108864);
        CHECK(!access("/dev/shm/private", F_OK) && !umount("/dev/shm"));
        CHECK(!access("/dev/shm/covered", F_OK) && access("/dev/shm/private", F_OK) < 0);
        puts("NESTED SHM PASS");
        CHECK(!statfs("/dev/alias", &fs) && fs.f_blocks * fs.f_bsize == 8192);
        CHECK(!access("/dev/alias/before", F_OK) && !access("/dev/alias/after", F_OK));
        puts("PRIVATE SHM BIND PASS");
        int data = open("/config", O_RDONLY);
        char value[3];
        CHECK(data >= 0 && read(data, value, 3) == 3 && !memcmp(value, "cfg", 3) && !close(data));
        CHECK(open("/config", O_WRONLY) < 0 && errno == EROFS);
        CHECK(!umount("/config"));
        data = open("/config", O_RDONLY);
        CHECK(data >= 0 && read(data, value, 3) == 3 && !memcmp(value, "old", 3) && !close(data));
        CHECK(!unlink("/config"));
        puts("PINNED CONFIG PASS");
        CHECK(open("/sys/devices/system/cpu/online", O_WRONLY) < 0 && errno == EROFS);
        CHECK(!umount2("/sys", MNT_DETACH));
        CHECK(!umount2("/proc", MNT_DETACH));
        CHECK(access("/proc/1/status", F_OK) == -1 && errno == ENOENT);
        CHECK(!unlink("/proc/secret"));
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    char token;
    CHECK(read(reader, &token, 1) == 1 && token == 'x');
    CHECK(!close(reader) && !close(meta) && !unlink(barrier));
    puts("PIVOT FIFO PASS");
    // Top-level /proc remains protected. Clean up from the original namespace.
    char path[128];
    snprintf(path, sizeof path, "%s/proc", dir);
    CHECK(!rmdir(path));
    snprintf(path, sizeof path, "%s/dev", dir);
    CHECK(!rmdir(path));
    snprintf(path, sizeof path, "%s/sys", dir);
    CHECK(!rmdir(path) && !rmdir(dir));
    CHECK(!unlink(source) && !rmdir(shm));
    puts("PRIVATE PROC MOUNT PASS");
    return 0;
}

static void *stacked_cwd_worker(void *arg) {
    char token, cwd[256];
    if (read(*(int *)arg, &token, 1) != 1 || !getcwd(cwd, sizeof cwd) ||
        strcmp(cwd, "/") || !access("/tmp", F_OK))
        return (void *)1;
    return NULL;
}

static int threaded_disk_root(void) {
    char dir[] = "/tmp/pivot-threaded-XXXXXX";
    CHECK(mkdtemp(dir));
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWNS));
        CHECK(!mount(NULL, "/", NULL, MS_PRIVATE | MS_REC, NULL));
        int old = open("/", O_RDONLY | O_DIRECTORY);
        CHECK(old >= 0 && !mount(dir, dir, NULL, MS_BIND | MS_REC, NULL));
        CHECK(!chdir(dir));
        int fds[2];
        pthread_t thread;
        CHECK(!pipe(fds) && !pthread_create(&thread, NULL, stacked_cwd_worker, &fds[0]));
        CHECK(!syscall(SYS_pivot_root, ".", "."));
        CHECK(!fchdir(old));
        CHECK(!mount(NULL, ".", NULL, MS_SLAVE | MS_REC, NULL));
        CHECK(!umount2(".", MNT_DETACH));
        CHECK(umount2(".", MNT_DETACH) < 0 && errno == EINVAL);
        CHECK(!chdir("/"));
        CHECK(fchdir(old) < 0 && !close(old) && access("/tmp", F_OK) < 0);
        CHECK(write(fds[1], "x", 1) == 1);
        void *result;
        CHECK(!pthread_join(thread, &result) && !result);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status && !rmdir(dir));
    puts("THREADED DISK ROOT PASS");
    return 0;
}

static int nested_disk_root(void) {
    char dir[] = "/tmp/pivot-parent-XXXXXX", layer[128], path[192], outside[128];
    CHECK(mkdtemp(dir));
    snprintf(layer, sizeof layer, "%s/layer", dir);
    snprintf(outside, sizeof outside, "%s/outside", dir);
    CHECK(!mkdir(layer, 0700) && !mkdir(outside, 0700));
    CHECK(!mount(dir, dir, NULL, MS_BIND, NULL));
    CHECK(!mount(NULL, dir, NULL, MS_SHARED, NULL));
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        int prior = open(dir, O_RDONLY | O_DIRECTORY);
        CHECK(prior >= 0 && !unshare(CLONE_NEWNS));
        CHECK(mount(layer, layer, NULL, MS_BIND | MS_REC, NULL) < 0 && errno == EBUSY);
        CHECK(!mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL));
        CHECK(!mount(layer, layer, NULL, MS_BIND | MS_REC, NULL));
        snprintf(path, sizeof path, "%s/old", layer);
        CHECK(!mkdir(path, 0700));
        CHECK(!syscall(SYS_pivot_root, layer, path));
        CHECK(!chdir("/"));
        CHECK(!mount(NULL, "/old", NULL, MS_PRIVATE | MS_REC, NULL));
        CHECK(!umount2("/old", MNT_DETACH) && !rmdir("/old"));
        CHECK(access("/tmp", F_OK) < 0 && errno == ENOENT);
        CHECK(access("/../outside", F_OK) < 0 && errno == ENOENT);
        CHECK(openat(prior, "outside", O_RDONLY | O_DIRECTORY) < 0 && !close(prior));
        int fd = open("/payload", O_CREAT | O_EXCL | O_WRONLY, 0600);
        CHECK(fd >= 0 && write(fd, "Y", 1) == 1 && !close(fd));
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    snprintf(path, sizeof path, "%s/payload", layer);
    int fd = open(path, O_RDONLY);
    char c;
    CHECK(fd >= 0 && read(fd, &c, 1) == 1 && c == 'Y' && !close(fd));
    CHECK(!access(outside, F_OK) && !umount(dir));
    CHECK(!unlink(path) && !rmdir(layer) && !rmdir(outside) && !rmdir(dir));
    puts("NESTED DISK ROOT PASS");
    return 0;
}

static int disk_root(void) {
    char dir[] = "/tmp/pivot-disk-XXXXXX", path[128];
    CHECK(mkdtemp(dir));
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!unshare(CLONE_NEWNS));
        CHECK(!mount(NULL, "/", NULL, MS_PRIVATE | MS_REC, NULL));
        CHECK(!mount(dir, dir, NULL, MS_BIND | MS_REC, NULL));
        CHECK(!chdir(dir) && !mkdir("old", 0700));
        CHECK(!syscall(SYS_pivot_root, ".", "old"));
        CHECK(!chdir("/") && !umount2("/old", MNT_DETACH));
        CHECK(!rmdir("/old"));
        CHECK(access("/tmp", F_OK) == -1 && errno == ENOENT);
        int fd = open("/layer", O_CREAT | O_EXCL | O_WRONLY, 0600);
        CHECK(fd >= 0 && write(fd, "X", 1) == 1 && !close(fd));
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    snprintf(path, sizeof(path), "%s/layer", dir);
    int fd = open(path, O_RDONLY);
    char c;
    CHECK(fd >= 0 && read(fd, &c, 1) == 1 && c == 'X' && !close(fd));
    CHECK(!unlink(path) && !rmdir(dir));
    puts("DISK ROOT PASS");
    return 0;
}

static void *private_mount_worker(void *arg) {
    if (unshare(CLONE_NEWUSER) != -1 || errno != EINVAL ||
        unshare(CLONE_FS | CLONE_NEWNS) ||
        mount("tmpfs", arg, "tmpfs", MS_NODEV | MS_NOSUID, "size=4096") ||
        chdir(arg) || mkdir("private", 0700) || access("private", F_OK))
        return (void *)1;
    umask(0077);
    return NULL;
}

static int private_worker_mount(void) {
    char dir[] = "/tmp/mount-worker-XXXXXX", hidden[96];
    pthread_t thread;
    void *result;
    CHECK(mkdtemp(dir));
    snprintf(hidden, sizeof(hidden), "%s/private", dir);
    mode_t old = umask(0022);
    CHECK(!pthread_create(&thread, NULL, private_mount_worker, dir));
    CHECK(!pthread_join(thread, &result) && !result);
    CHECK(umask(old) == 0022);
    CHECK(access(hidden, F_OK) == -1 && errno == ENOENT);
    CHECK(!rmdir(dir));
    puts("PRIVATE WORKER MOUNT PASS");
    return 0;
}

static int check_ipc_exec(void) {
    struct utsname ns;
    CHECK(!uname(&ns));
    CHECK(!strcmp(ns.nodename, "lxe-child") && !strcmp(ns.domainname, "private"));
    int sem = semget(7189, 0, 0);
    CHECK(sem >= 0 && semctl(sem, 0, GETVAL) == 71);
    int id = shmget(7189, 0, 0);
    CHECK(id >= 0);
    int *data = shmat(id, NULL, 0);
    CHECK(data != (void *)-1 && *data == 71);
    CHECK(!shmdt(data));
    return 0;
}

static int object_namespaces(void) {
    const int flags = IPC_CREAT | IPC_EXCL | 0600;
    int original_uts = open("/proc/self/ns/uts", O_RDONLY);
    int original_ipc = open("/proc/self/ns/ipc", O_RDONLY);
    CHECK(original_uts >= 0 && original_ipc >= 0);
    struct utsname previous, ns;
    CHECK(!uname(&previous));
    int sem = semget(7189, 1, flags);
    int id = shmget(7189, 4096, flags);
    CHECK(sem >= 0 && id >= 0);
    CHECK(!semctl(sem, 0, SETVAL, 35));
    int status;
    long pid = syscall(SYS_clone, CLONE_NEWNET | CLONE_NEWNS | CLONE_NEWPID |
        CLONE_NEWUTS | CLONE_NEWIPC | SIGCHLD, 0, 0, 0, 0);
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(getpid() == 1);
        CHECK(!uname(&ns) && !strcmp(ns.nodename, previous.nodename));
        CHECK(!sethostname("lxe-child", 9) && !setdomainname("private", 7));
        CHECK(semget(7189, 0, 0) < 0 && errno == ENOENT);
        CHECK(shmget(7189, 0, 0) < 0 && errno == ENOENT);
        CHECK(semctl(sem, 0, GETVAL) < 0 && errno == EINVAL);
        CHECK(shmat(id, NULL, 0) == (void *)-1 && errno == EINVAL);
        CHECK(shmctl(id, IPC_RMID, NULL) < 0 && errno == EINVAL);
        int own = semget(7189, 1, flags);
        int mem = shmget(7189, 4096, flags);
        CHECK(own >= 0 && mem >= 0 && !semctl(own, 0, SETVAL, 71));
        int *data = shmat(mem, NULL, 0);
        CHECK(data != (void *)-1);
        *data = 71;
        int uts = open("/proc/self/ns/uts", O_RDONLY);
        int ipc = open("/proc/self/ns/ipc", O_RDONLY);
        CHECK(uts >= 0 && ipc >= 0);
        int saved = dup(ipc);
        CHECK(saved >= 0 && !close(ipc));
        CHECK(!unshare(CLONE_NEWUTS | CLONE_NEWIPC));
        CHECK(!sethostname("other", 5));
        CHECK(semget(7189, 0, 0) < 0 && errno == ENOENT);
        CHECK(*data == 71 && !shmdt(data));
        CHECK(setns(saved, CLONE_NEWUTS) < 0 && errno == EINVAL);
        CHECK(!setns(saved, 0) && !setns(uts, CLONE_NEWUTS));
        CHECK(!close(saved) && !close(uts));
        CHECK(!check_ipc_exec());
        int worker = fork();
        CHECK(worker >= 0);
        if (!worker) {
            execl("/proc/self/exe", "testns", "ipc-exec", (char *)NULL);
            _exit(2);
        }
        CHECK(waitpid(worker, &status, 0) == worker && !status);
        CHECK(!setns(original_uts, CLONE_NEWUTS) && !setns(original_ipc, CLONE_NEWIPC));
        CHECK(semctl(sem, 0, GETVAL) == 35);
        CHECK(!uname(&ns) && !strcmp(ns.nodename, previous.nodename));
        // Exceed the shared limit to catch leaked namespace references.
        for (int i = 0; i < 260; ++i) {
            CHECK(!unshare(CLONE_NEWIPC));
            CHECK(semget(7189, 1, flags) >= 0 && shmget(7189, 4096, flags) >= 0);
        }
        CHECK(!setuid(1000));
        CHECK(setns(original_ipc, CLONE_NEWIPC) < 0 && errno == EPERM);
        CHECK(unshare(CLONE_NEWUTS) < 0 && errno == EPERM);
        CHECK(sethostname("outer", 5) < 0 && errno == EPERM);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(!uname(&ns) && !strcmp(ns.nodename, previous.nodename));
    CHECK(!strcmp(ns.domainname, previous.domainname));
    CHECK(semctl(sem, 0, GETVAL) == 35);
    CHECK(!semctl(sem, 0, IPC_RMID) && !shmctl(id, IPC_RMID, NULL));
    CHECK(!close(original_uts) && !close(original_ipc));
    puts("UTS IPC PASS");
    return 0;
}

static int pipe_owners(void) {
    for (int packet = 0; packet < 2; packet++) {
        int fds[2];
        CHECK(!pipe2(fds, packet ? O_DIRECT : 0));
        int copy = dup(fds[1]);
        struct stat left, right;
        CHECK(copy >= 0 && !close(fds[1]));
        CHECK(!fstat(copy, &left) && S_ISFIFO(left.st_mode) && (left.st_mode & 0777) == 0600);
        CHECK(!fchown(copy, 0, 0));
        CHECK(fchown(copy, 65536, 0) < 0 && errno == EINVAL);
        CHECK(!fchown(copy, 1010, 1011));
        CHECK(!fstat(fds[0], &right) && left.st_ino == right.st_ino);
        CHECK(right.st_uid == 1010 && right.st_gid == 1011);
        pid_t pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            CHECK(!fchown(fds[0], -1, 2020));
            CHECK(!setuid(1000));
            CHECK(fchown(copy, 1000, -1) == -1 && errno == EPERM);
            _exit(0);
        }
        int status;
        CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && !WEXITSTATUS(status));
        CHECK(!fstat(copy, &right) && right.st_uid == 1010 && right.st_gid == 2020);
        CHECK(!close(fds[0]) && !close(copy));
    }
    char path[64];
    snprintf(path, sizeof(path), "/tmp/owner-%d", getpid());
    CHECK(!mkfifo(path, 0600));
    int meta = open(path, O_PATH);
    int end = open(path, O_RDWR | O_NONBLOCK);
    struct stat s;
    CHECK(meta >= 0 && end >= 0);
    CHECK(!chown(path, 1030, 1031));
    CHECK(!fstat(meta, &s) && s.st_uid == 1030 && s.st_gid == 1031);
    CHECK(!fstat(end, &s) && s.st_uid == 1030 && s.st_gid == 1031);
    CHECK(!fchown(end, -1, 2021));
    CHECK(!stat(path, &s) && s.st_uid == 1030 && s.st_gid == 2021);
    CHECK(!unlink(path) && !mkfifo(path, 0600));
    char pinned[64];
    snprintf(pinned, sizeof pinned, "/proc/self/fd/%d", meta);
    CHECK(open(pinned, O_WRONLY | O_NONBLOCK) == -1 && errno == ENOENT);
    CHECK(!fchown(end, 3030, -1));
    CHECK(!fstat(meta, &s) && s.st_uid == 3030 && s.st_gid == 2021);
    CHECK(!stat(path, &s) && s.st_uid == 0 && s.st_gid == 0);
    CHECK(!close(end) && !close(meta) && !unlink(path));
    puts("PIPE OWNERS PASS");
    return 0;
}

static const char oom_path[] = "/proc/self/oom_score_adj";

static int check_score(const char *path, const char *want) {
    char text[16] = {0};
    int fd = open(path, O_RDONLY);
    CHECK(fd >= 0 && read(fd, text, sizeof text - 1) == (ssize_t)strlen(want));
    CHECK(!strcmp(text, want) && !close(fd));
    return 0;
}

static int oom_scores(void) {
    CHECK(!check_score(oom_path, "0\n"));
    CHECK(write_file(oom_path, "-1001") == -1 && errno == EINVAL);
    CHECK(write_file(oom_path, "1001") == -1 && errno == EINVAL);
    CHECK(write_file(oom_path, "1x") == -1 && errno == EINVAL);
    int score = open(oom_path, O_WRONLY);
    CHECK(score >= 0 && write(score, "0", 2) == 2);
    CHECK(write(score, "0\0x", 3) < 0 && errno == EINVAL);
    CHECK(!close(score));
    CHECK(write_file(oom_path, "-12\n") == 4);
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        char path[64];
        snprintf(path, sizeof path, "/proc/%d/oom_score_adj", getppid());
        CHECK(!check_score(path, "-12\n") && !check_score(oom_path, "-12\n"));
        CHECK(write_file(oom_path, "4") == 1);
        CHECK(!check_score(path, "-12\n"));
        int fd = open(oom_path, O_WRONLY);
        CHECK(fd >= 0 && !setuid(1000));
        CHECK(write(fd, "3", 1) == -1 && errno == EPERM);
        CHECK(write(fd, "5", 1) == 1 && !close(fd));
        execl("/proc/self/exe", "testns", "oom-exec", NULL);
        _exit(1);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && !WEXITSTATUS(status));
    CHECK(!check_score(oom_path, "-12\n") && write_file(oom_path, "0") == 1);
    puts("OOM ADJUSTMENT PASS");
    return 0;
}

/* Only the supervisor can inspect a child's anonymous standard streams.
   A link never grants a duplicate or exposes additional inherited FDs. */
static int child_streams(void) {
    int ready[2], gate[2], status;
    char path[64], link[128], byte;
    CHECK(!pipe(ready) && !pipe(gate));
    pid_t pid = syscall(SYS_clone, CLONE_NEWPID | CLONE_NEWNS | SIGCHLD, 0, 0, 0, 0);
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!close(ready[0]) && !close(gate[1]));
        CHECK(!dup2(gate[0], 0));
        int nullfd = open("/dev/null", O_RDWR);
        int file = open("/proc/self/exe", O_RDONLY);
        CHECK(nullfd >= 0 && file >= 0 && dup2(nullfd, 1) == 1 && dup2(file, 2) == 2);
        CHECK(write(ready[1], "r", 1) == 1 && read(0, &byte, 1) == 1);
        CHECK(!prctl(PR_SET_DUMPABLE, 0, 0, 0, 0));
        CHECK(write(ready[1], "r", 1) == 1 && read(0, &byte, 1) == 1);
        _exit(0);
    }
    CHECK(!close(ready[1]) && !close(gate[0]));
    CHECK(read(ready[0], &byte, 1) == 1);
    snprintf(path, sizeof path, "/proc/%d/fd/%d", pid, gate[0]);
    CHECK(readlink(path, link, sizeof link) < 0);
    snprintf(path, sizeof path, "/proc/%d/fd/2", pid);
    CHECK(readlink(path, link, sizeof link) < 0 && errno == ENOENT);
    snprintf(path, sizeof path, "/proc/%d/fd/1", pid);
    CHECK(readlink(path, link, sizeof link) == 9 && !memcmp(link, "/dev/null", 9));
    CHECK(open(path, O_WRONLY) < 0 && errno == EACCES);
    snprintf(path, sizeof path, "/proc/%d/fd/0", pid);
    CHECK(readlink(path, link, sizeof link) > 6 && !memcmp(link, "pipe:[", 6));
    CHECK(open(path, O_RDONLY | O_NONBLOCK) < 0 && errno == EACCES);
    CHECK(write(gate[1], "x", 1) == 1 && read(ready[0], &byte, 1) == 1);
    CHECK(readlink(path, link, sizeof link) < 0 && errno == ENOENT);
    CHECK(write(gate[1], "x", 1) == 1);
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(!close(ready[0]) && !close(gate[1]));
    puts("CHILD STREAMS PASS");
    return 0;
}

static int deferred_pids(void) {
    int status;
    int channel[2];
    CHECK(!pipe(channel));
    pid_t stage = fork();
    CHECK(stage >= 0);
    if (!stage) {
        pid_t self = getpid();
        CHECK(!unshare(CLONE_NEWNS | CLONE_NEWUTS | CLONE_NEWIPC | CLONE_NEWNET | CLONE_NEWPID));
        CHECK(getpid() == self && !close(channel[0]));
        CHECK(unshare(CLONE_NEWPID) < 0 && errno == EINVAL);
        long init = syscall(SYS_clone, CLONE_PARENT | SIGCHLD, 0, 0, 0, 0);
        CHECK(init >= 0);
        if (!init) {
            CHECK(getpid() == 1 && getppid() == 0);
            CHECK(syscall(SYS_clone, CLONE_PARENT | SIGCHLD, 0, 0, 0, 0) < 0 && errno == EINVAL);
            CHECK(!access("/proc/1/status", F_OK));
            _exit(0);
        }
        CHECK(init > 1 && write(channel[1], &init, sizeof init) == sizeof init);
        CHECK(waitpid(init, &status, WNOHANG) < 0 && errno == ECHILD);
        _exit(0);
    }
    long init;
    CHECK(!close(channel[1]));
    CHECK(read(channel[0], &init, sizeof init) == sizeof init && !close(channel[0]));
    CHECK(waitpid(stage, &status, 0) == stage && !status);
    CHECK(waitpid(init, &status, 0) == init && !status);
    puts("DEFERRED PIDS PASS");
    return 0;
}

static int capability_keep(void) {
    CHECK(!prctl(PR_GET_KEEPCAPS));
    CHECK(prctl(PR_SET_KEEPCAPS, 2) == -1 && errno == EINVAL);
    for (int keep = 0; keep < 2; ++keep) {
        pid_t pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
            struct __user_cap_data_struct cap[2] = {};
            CHECK(!syscall(SYS_capget, &h, cap));
            unsigned allowed = cap[0].permitted;
            CHECK(allowed & (1U << CAP_SETUID));
            CHECK(!prctl(PR_SET_KEEPCAPS, keep) && prctl(PR_GET_KEEPCAPS) == keep);
            CHECK(!setresuid(-1, 1000, -1));
            CHECK(!syscall(SYS_capget, &h, cap) && !cap[0].effective && cap[0].permitted == allowed);
            allowed &= ~(1U << CAP_SETGID);
            cap[0].permitted = allowed;
            CHECK(!syscall(SYS_capset, &h, cap));
            CHECK(!setresuid(-1, 0, -1));
            CHECK(!syscall(SYS_capget, &h, cap) && cap[0].effective == allowed);
            CHECK(!setuid(1000));
            CHECK(!syscall(SYS_capget, &h, cap) && !cap[0].effective);
            CHECK(cap[0].permitted == (keep ? allowed : 0));
            cap[0].permitted |= 1U << CAP_SETGID;
            CHECK(syscall(SYS_capset, &h, cap) == -1 && errno == EPERM);
            CHECK(setuid(0) == -1 && errno == EPERM);
            _exit(0);
        }
        int status;
        CHECK(waitpid(pid, &status, 0) == pid && !status);
    }
    puts("CAPABILITY KEEP PASS");
    return 0;
}

static int capability_exec(void) {
    CHECK(!prctl(PR_GET_KEEPCAPS));
    struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
    struct __user_cap_data_struct cap[2] = {};
    CHECK(prctl(PR_CAPBSET_READ, CAP_SYS_ADMIN) == 0);
    CHECK(!syscall(SYS_capget, &h, cap));
    CHECK(!(cap[0].permitted & (1U << CAP_SYS_ADMIN)));
    CHECK(unshare(CLONE_NEWNS) == -1 && errno == EPERM);
    CHECK(unshare(CLONE_NEWNET) == -1 && errno == EPERM);
    CHECK(setgid(1001) == -1 && errno == EPERM);
    cap[0].permitted |= 1U << CAP_SYS_ADMIN;
    CHECK(syscall(SYS_capset, &h, cap) == -1 && errno == EPERM);
    return 0;
}

static int container_capabilities(void) {
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (pid) {
        int status;
        CHECK(waitpid(pid, &status, 0) == pid && !status);
        puts("CONTAINER CAPABILITIES PASS");
        return 0;
    }
    struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
    struct __user_cap_data_struct cap[2] = {};
    CHECK(!syscall(SYS_capget, &h, cap));
    // Default container set. Dropping all other rights must be possible.
    cap[0].effective = cap[0].permitted = 0xa80425fbU;
    CHECK(!syscall(SYS_capset, &h, cap));

    int ready[2], done[2];
    CHECK(!pipe(ready) && !pipe(done));
    pid_t other = fork();
    CHECK(other >= 0);
    char c;
    if (!other) {
        close(ready[0]);
        close(done[1]);
        CHECK(!setuid(1234));
        CHECK(write(ready[1], "!", 1) == 1);
        CHECK(read(done[0], &c, 1) == 1);
        _exit(0);
    }
    close(ready[1]);
    close(done[0]);
    CHECK(read(ready[0], &c, 1) == 1 && !kill(other, 0));

    struct sockaddr_un path = { .sun_family = AF_UNIX };
    snprintf(path.sun_path, sizeof path.sun_path, "/tmp/testns-cap-%d", getpid());
    int sock = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(sock >= 0 && !bind(sock, (void *)&path, sizeof path));
    CHECK(!chown(path.sun_path, 333, 444));
    CHECK(!chmod(path.sun_path, 02640));
    struct stat st;
    CHECK(!stat(path.sun_path, &st) && (st.st_mode & S_ISGID));
    CHECK(!access(path.sun_path, R_OK));

    struct sockaddr_in addr = { .sin_family = AF_INET, .sin_port = htons(1019),
        .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    int tcp = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(tcp >= 0 && !bind(tcp, (void *)&addr, sizeof addr) && !close(tcp));

    int audit = socket(AF_NETLINK, SOCK_RAW, NETLINK_AUDIT);
    CHECK(audit >= 0);
    struct sockaddr_nl kernel = { .nl_family = AF_NETLINK };
    struct { struct nlmsghdr h; char msg[4]; } record = {
        .h = { .nlmsg_len = sizeof record, .nlmsg_type = AUDIT_USER,
               .nlmsg_flags = NLM_F_REQUEST }, .msg = "abc"
    };
    CHECK(sendto(audit, &record, sizeof record, 0, (void *)&kernel, sizeof kernel) == sizeof record);
    // libaudit pads the text to four bytes: "ab" and "a" end with more zeros.
    for (int length = 2; length; length--) {
        record.msg[length] = 0;
        CHECK(sendto(audit, &record, sizeof record, 0, (void *)&kernel, sizeof kernel) == sizeof record);
    }
    // libaudit asks for a kernel acknowledgment after a successful PAM
    // update. A missing ACK would report failure even after the rename.
    struct pollfd ackfd = {audit, POLLIN, 0};
    CHECK(poll(&ackfd, 1, 0) == 0);
    record.h.nlmsg_type = 1108; // AUDIT_USER_CHAUTHTOK
    record.h.nlmsg_flags = NLM_F_REQUEST | NLM_F_ACK;
    record.h.nlmsg_seq = 123;
    CHECK(sendto(audit, &record, sizeof record, 0, (void *)&kernel, sizeof kernel) == sizeof record);
    CHECK(poll(&ackfd, 1, 0) == 1 && ackfd.revents == POLLIN);
    struct { struct nlmsghdr h; struct nlmsgerr ack; } reply;
    CHECK(recv(audit, &reply, sizeof reply, MSG_PEEK | MSG_DONTWAIT) == sizeof reply);
    CHECK(reply.h.nlmsg_len == sizeof reply && reply.h.nlmsg_type == NLMSG_ERROR);
    CHECK(reply.h.nlmsg_seq == 123 && !reply.ack.error);
    CHECK(!memcmp(&record.h, &reply.ack.msg, sizeof record.h));
    CHECK(recv(audit, &reply, sizeof reply, MSG_DONTWAIT) == sizeof reply);
    CHECK(recv(audit, &reply, sizeof reply, MSG_DONTWAIT) == -1 && errno == EAGAIN);
    record.h.nlmsg_type = AUDIT_SET;
    CHECK(sendto(audit, &record, sizeof record, 0, (void *)&kernel, sizeof kernel) == -1 && errno == EOPNOTSUPP);

    cap[0].effective &= ~(1U << CAP_FSETID);
    CHECK(!syscall(SYS_capset, &h, cap));
    CHECK(!chmod(path.sun_path, 02640));
    CHECK(!stat(path.sun_path, &st) && !(st.st_mode & S_ISGID));

    cap[0].effective = cap[0].permitted = 0;
    CHECK(!syscall(SYS_capset, &h, cap));
    CHECK(kill(other, 0) == -1 && errno == EPERM);
    CHECK(write(done[1], "!", 1) == 1);
    int status;
    CHECK(waitpid(other, &status, 0) == other && !status);
    CHECK(chmod(path.sun_path, 0600) == -1 && errno == EPERM);
    CHECK(access(path.sun_path, R_OK) == -1 && errno == EACCES);
    CHECK(!close(sock));
    tcp = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(tcp >= 0 && bind(tcp, (void *)&addr, sizeof addr) == -1 && errno == EACCES);
    CHECK(socket(AF_INET, SOCK_RAW, IPPROTO_ICMP) == -1 && errno == EPERM);
    record.h.nlmsg_type = AUDIT_USER;
    CHECK(sendto(audit, &record, sizeof record, 0, (void *)&kernel, sizeof kernel) == -1 && errno == EPERM);
    CHECK(poll(&ackfd, 1, 0) == 0);
    CHECK(chroot("/proc/self/fdinfo") == -1 && errno == EPERM);
    _exit(0);
}

static int capability_bounds(void) {
    char text[16] = {};
    int fd = open("/proc/sys/kernel/cap_last_cap", O_RDONLY);
    CHECK(fd >= 0 && read(fd, text, sizeof text - 1) > 0 && !close(fd));
    CHECK(atoi(text) == CAP_SETFCAP);
    CHECK(open("/proc/sys/kernel/cap_last_cap", O_WRONLY) == -1 && errno == EACCES);
    CHECK(prctl(PR_CAPBSET_READ, CAP_SETFCAP + 1) == -1 && errno == EINVAL);
    CHECK(prctl(PR_CAPBSET_DROP, CAP_SETFCAP + 1) == -1 && errno == EINVAL);
    CHECK(prctl(PR_CAPBSET_READ, CAP_SYS_TIME) == 0);
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
        struct __user_cap_data_struct cap[2] = {};
        CHECK(!syscall(SYS_capget, &h, cap) && !cap[1].permitted);
        CHECK(!(cap[0].effective & (1U << CAP_SYS_TIME)));
        cap[0].permitted |= 1U << CAP_SYS_TIME;
        CHECK(syscall(SYS_capset, &h, cap) == -1 && errno == EPERM);
        CHECK(!syscall(SYS_capget, &h, cap));
        CHECK(syscall(SYS_setxattr, "/", "security.capability", NULL, 0, 0) == -1 && errno == EOPNOTSUPP);
        cap[0].effective &= ~(1U << CAP_SETFCAP);
        cap[0].effective &= ~(1U << CAP_SETGID);
        cap[0].permitted &= ~(1U << CAP_SETGID);
        CHECK(!syscall(SYS_capset, &h, cap));
        CHECK(syscall(SYS_setxattr, "/", "security.capability", NULL, 0, 0) == -1 && errno == EPERM);
        CHECK(setgid(1001) == -1 && errno == EPERM);
        CHECK(!prctl(PR_CAPBSET_DROP, CAP_SYS_ADMIN));
        CHECK(!prctl(PR_CAPBSET_READ, CAP_SYS_ADMIN));
        CHECK(!syscall(SYS_capget, &h, cap) && (cap[0].effective & (1U << CAP_SYS_ADMIN)));
        CHECK(!prctl(PR_SET_KEEPCAPS, 1));
        execl("/proc/self/exe", "testns", "cap-exec", NULL);
        _exit(1);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && !WEXITSTATUS(status));
    CHECK(prctl(PR_CAPBSET_READ, CAP_SYS_ADMIN) == 1);
    puts("CAPABILITY BOUNDS PASS");
    return 0;
}

static int groups_exec(void) {
    gid_t out[3];
    CHECK(getgroups(0, NULL) == 3);
    CHECK(getgroups(2, out) == -1 && errno == EINVAL);
    CHECK(getgroups(3, out) == 3);
    CHECK(out[0] == 1234 && out[1] == 4321 && out[2] == 4321);
    return 0;
}

static int supplementary_groups(void) {
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        gid_t groups[] = {4321, 1234, 4321}, invalid[] = {1111, 65536};
        CHECK(!setgroups(3, groups) && !groups_exec());
        CHECK(setgroups(2, invalid) == -1 && errno == EINVAL);
        CHECK(syscall(SYS_setgroups, 2, NULL) == -1 && errno == EFAULT);
        CHECK(!groups_exec());
        pid_t exec_child = fork();
        CHECK(exec_child >= 0);
        if (!exec_child) {
            execl("/proc/self/exe", "testns", "groups-exec", NULL);
            _exit(1);
        }
        CHECK(waitpid(exec_child, &status, 0) == exec_child && !status);
        char name[64];
        snprintf(name, sizeof(name), "/tmp/group-%d", getpid());
        umask(0);
        CHECK(!mkfifo(name, 0640) && !chown(name, 0, 1234));
        for (int clear = 0; clear <= 1; ++clear) {
            pid_t reader = fork();
            CHECK(reader >= 0);
            if (!reader) {
                if (clear) CHECK(!setgroups(0, NULL));
                CHECK(!setgid(1000) && !setuid(1000));
                CHECK(setgroups(3, groups) == -1 && errno == EPERM);
                int fd = open(name, O_RDONLY | O_NONBLOCK);
                if (clear) CHECK(fd == -1 && errno == EACCES);
                else CHECK(fd >= 0 && !close(fd));
                _exit(0);
            }
            CHECK(waitpid(reader, &status, 0) == reader && !status);
        }
        CHECK(!unlink(name) && !groups_exec());
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    puts("SUPPLEMENTARY GROUPS PASS");
    return 0;
}

static int filter_exec(void) {
    CHECK(prctl(PR_GET_SECCOMP, 0, 0, 0, 0) == 2);
    CHECK(syscall(SYS_getppid) == -1 && errno == EACCES);
    CHECK(syscall(SYS_getuid) == -1 && errno == EPERM);
    return 0;
}

/* Like a runtime exporting a policy, use one blocking write across
   PIPE_BUF. Truncation makes the forward jump out of bounds. */
static int seccomp_pipe(void) {
    enum { count = 640 };
    struct sock_filter code[count], received[count];
    for (int i = 0; i < count; ++i)
        code[i] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    code[0] = (struct sock_filter)BPF_STMT(BPF_JMP | BPF_JA, count - 5);
    code[count-4] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 0);
    code[count-3] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_getegid, 0, 1);
    code[count-2] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES);
    int fds[2], status;
    CHECK(!pipe(fds));
    pid_t writer = fork();
    CHECK(writer >= 0);
    if (!writer) {
        close(fds[0]);
        _exit(write(fds[1], code, sizeof code) == sizeof code ? 0 : 1);
    }
    CHECK(!close(fds[1]));
    size_t off = 0;
    while (off < sizeof received) {
        ssize_t n = read(fds[0], (char *)received + off, sizeof received - off);
        CHECK(n > 0);
        off += n;
    }
    CHECK(!close(fds[0]) && waitpid(writer, &status, 0) == writer && !status);
    CHECK(!memcmp(code, received, sizeof code));
    struct sock_fprog prog = { 512, received };
    CHECK(syscall(SYS_seccomp, 1, 0, &prog) < 0 && errno == EINVAL);
    prog.len = count;
    CHECK(!syscall(SYS_seccomp, 1, 0, &prog));
    CHECK(syscall(SYS_getegid) == -1 && errno == EACCES);
    return 0;
}

static volatile sig_atomic_t deliveries;
static void count_delivery(int sig) {
    if (sig == SIGTERM) ++deliveries;
}

static int signal_dispositions(void) {
    for (int once = 0; once <= 1; ++once) {
        pid_t pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            struct sigaction action = {.sa_handler = count_delivery,
                                       .sa_flags = once ? SA_RESETHAND : 0};
            CHECK(!sigaction(SIGTERM, &action, NULL));
            CHECK(!raise(SIGTERM) && deliveries == 1);
            CHECK(!sigaction(SIGTERM, NULL, &action));
            CHECK(action.sa_handler == (once ? SIG_DFL : count_delivery));
            CHECK(!raise(SIGTERM) && deliveries == 2);
            _exit(0);
        }
        int status;
        CHECK(waitpid(pid, &status, 0) == pid);
        CHECK(once ? WIFSIGNALED(status) && WTERMSIG(status) == SIGTERM : !status);
    }
    return 0;
}

static volatile sig_atomic_t trapped;
static void handle_trap(int sig, siginfo_t *info, void *frame) {
    ucontext_t *uc = frame;
    if (sig == SIGSYS && info->si_code == 1 && info->si_errno == 42 &&
        info->si_arch == AUDIT_ARCH_X86_64 && info->si_syscall == SYS_close &&
        (uintptr_t)info->si_call_addr == (uintptr_t)uc->uc_mcontext.gregs[REG_RIP] &&
        uc->uc_mcontext.gregs[REG_RAX] == SYS_close)
        trapped++;
    uc->uc_mcontext.gregs[REG_RAX] = -EACCES;
}

static int seccomp_trap(void) {
    for (int handled = 0; handled < 2; ++handled) {
        pid_t pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            struct sigaction action = {.sa_sigaction = handle_trap, .sa_flags = SA_SIGINFO};
            if (handled) CHECK(!sigaction(SIGSYS, &action, NULL));
            int fd = open("/dev/null", O_RDONLY);
            CHECK(fd >= 0);
            struct sock_filter code[] = {
                BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 0),
                BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_close, 0, 1),
                BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_TRAP | 42),
                BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
            };
            struct sock_fprog prog = { sizeof code / sizeof code[0], code };
            CHECK(!prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0));
            CHECK(!syscall(SYS_seccomp, 1, 0, &prog));
            CHECK(close(fd) == -1 && errno == EACCES && trapped == 1);
            CHECK(fcntl(fd, F_GETFD) >= 0);
            _exit(0);
        }
        int status;
        CHECK(waitpid(pid, &status, 0) == pid);
        CHECK(handled ? !status : WIFSIGNALED(status) && WTERMSIG(status) == SIGSYS);
    }
    puts("SECCOMP TRAP PASS");
    return 0;
}

static int seccomp_filter(void) {
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        struct sock_filter code[] = {
            BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 4),
            BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
            BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
            BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 0),
            BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_getppid, 0, 1),
            BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES),
            BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_close, 0, 3),
            BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 16),
            BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 777, 0, 1),
            BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
            BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
        };
        struct sock_fprog prog = { sizeof code / sizeof code[0], code };
        CHECK(!prctl(PR_GET_SECCOMP, 0, 0, 0, 0));
        CHECK(!prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0));
        CHECK(!seccomp_pipe());
        code[1].jt = 32;
        CHECK(syscall(SYS_seccomp, 1, 0, &prog) < 0 && errno == EINVAL);
        code[1].jt = 1;
        CHECK(!syscall(SYS_seccomp, 1, 0, &prog));
        code[4].k = SYS_getuid;
        code[5].k = SECCOMP_RET_ERRNO | EPERM;
        CHECK(!prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog));
        CHECK(!filter_exec());
        pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            execl("/proc/self/exe", "testns", "filter-exec", NULL);
            _exit(1);
        }
        CHECK(waitpid(pid, &status, 0) == pid && !status);
        syscall(SYS_close, 777);
        _exit(1);
    }
    CHECK(waitpid(pid, &status, 0) == pid && WIFSIGNALED(status) && WTERMSIG(status) == SIGSYS);
    CHECK(!prctl(PR_GET_SECCOMP, 0, 0, 0, 0));
    puts("SECCOMP FILTER PASS");
    return 0;
}

// A fresh user namespace may own a private stack, never join the parent's.
struct private_network_context { int initial, socket; pid_t parent; struct sockaddr_in local; };

static int private_network_child(void *arg) {
    struct private_network_context *ctx = arg;
    int initial = ctx->initial;
    CHECK(!close(ctx->socket));
    CHECK(getppid() == 0 && kill(ctx->parent, 0) == -1 && errno == ESRCH);
    char path[64];
    snprintf(path, sizeof(path), "/proc/%d/task", ctx->parent);
    struct stat hidden;
    CHECK(stat(path, &hidden) == -1 && errno == ENOENT);
    CHECK(!check_forwarding(0, 0) && !loopback_flags(1)); /* The creator owns it. */
    int fd = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, 0);
    CHECK(fd >= 0 && !bind(fd, (struct sockaddr *)&ctx->local, sizeof(ctx->local)));
    struct sockaddr_in dst = ctx->local;
    dst.sin_addr.s_addr = htonl(0xc0000201);
    CHECK(connect(fd, (struct sockaddr *)&dst, sizeof(dst)) == -1 && errno == ENETUNREACH);
    CHECK(!close(fd));
    struct stat own, parent;
    CHECK(getpid() == 1);
    CHECK(!fstat(initial, &parent) && !stat("/proc/self/ns/net", &own));
    CHECK(own.st_ino != parent.st_ino);
    CHECK(setns(initial, CLONE_NEWNET) == -1 && errno == EPERM);
    return 0;
}

static int private_network(void) {
    int initial = open("/proc/self/ns/net", O_RDONLY);
    CHECK(initial >= 0);
    CHECK(unshare(CLONE_NEWNET) == -1 && errno == EPERM);
    struct private_network_context ctx = {
        .initial = initial, .parent = getpid(), .socket = socket(AF_INET, SOCK_DGRAM, 0),
        .local = { .sin_family = AF_INET, .sin_port = htons(38351), .sin_addr.s_addr = htonl(INADDR_LOOPBACK) },
    };
    CHECK(ctx.socket >= 0 && !bind(ctx.socket, (struct sockaddr *)&ctx.local, sizeof(ctx.local)));
    pid_t pid = clone(private_network_child, stack + sizeof(stack),
                      CLONE_NEWUSER | CLONE_NEWPID | CLONE_NEWNET | SIGCHLD, &ctx);
    int status;
    CHECK(pid > 1 && waitpid(pid, &status, 0) == pid && !status);
    CHECK(!close(ctx.socket));
    struct stat before, after;
    CHECK(!fstat(initial, &before) && !stat("/proc/self/ns/net", &after));
    CHECK(before.st_ino == after.st_ino && !close(initial));
    CHECK(!unshare(CLONE_NEWUSER | CLONE_NEWNET));
    CHECK(!stat("/proc/self/ns/net", &after) && before.st_ino != after.st_ino);
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "ipc-exec")) return check_ipc_exec();
    if (argc == 2 && !strcmp(argv[1], "groups-exec")) return groups_exec();
    if (argc == 2 && !strcmp(argv[1], "filter-exec")) return filter_exec();
    if (argc == 2 && !strcmp(argv[1], "cap-exec")) return capability_exec();
    if (argc == 2 && !strcmp(argv[1], "oom-exec")) return check_score(oom_path, "5\n");
    CHECK(!deferred_pids());
    CHECK(!child_streams());
    pid_t pts = fork();
    CHECK(pts >= 0);
    if (!pts) {
        CHECK(!unshare(CLONE_NEWNS));
        CHECK(!mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, NULL));
        CHECK(!private_mqueue());
        _exit(private_pts());
    }
    int pts_status;
    CHECK(waitpid(pts, &pts_status, 0) == pts && !pts_status);
    CHECK(!pipe_owners());
    CHECK(!oom_scores());
    CHECK(!capability_keep());
    CHECK(!container_capabilities());
    CHECK(!capability_bounds());
    CHECK(!supplementary_groups());
    CHECK(!seccomp_filter());
    CHECK(!seccomp_trap());
    CHECK(!signal_dispositions());
    CHECK(!object_namespaces());
    CHECK(network_stacks() == 0);
    CHECK(network_mount() == 0);
    CHECK(launch_tmpfs() == 0);
    CHECK(shared_mounts() == 0);
    CHECK(worker_ppid() == 0);
    CHECK(worker_adoption(0) == 0);
    CHECK(worker_adoption(1) == 0);
    CHECK(disk_root() == 0);
    CHECK(nested_disk_root() == 0);
    CHECK(threaded_disk_root() == 0);
    CHECK(!fifo_directory());
    CHECK(!proc_lifetime());
    CHECK(!proc_container());
    CHECK(private_worker_mount() == 0);
    struct stat before, after;
    CHECK(socket_owner() == 0);
    CHECK(!proc_sockets(DROP_UID));
    CHECK(setgroups(0, NULL) == 0 && setgid(1000) == 0 && setuid(1000) == 0);
    CHECK(prctl(PR_CAPBSET_DROP, CAP_SYS_ADMIN) == -1 && errno == EPERM);
    CHECK(!proc_socket_scopes());
    CHECK(getgroups(0, NULL) == 0 && setgroups(0, NULL) == -1 && errno == EPERM);
    CHECK(stat("/proc/self/ns/user", &before) == 0);
    CHECK(prctl(PR_SET_NO_NEW_PRIVS,1,0,0,0) == 0);
    pid_t net = fork();
    CHECK(net >= 0);
    if (!net) _exit(private_network());
    int net_status;
    CHECK(waitpid(net, &net_status, 0) == net && !net_status);
    puts("PRIVATE NETWORK PASS");
    CHECK(isolated_mounts() == 0);
    CHECK(isolated_tmpfs() == 0);
    pid_t pid = clone(child, stack + sizeof(stack), CLONE_NEWUSER | SIGCHLD, &before.st_ino);
    CHECK(pid > 0);
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(stat("/proc/self/ns/user", &after) == 0 && before.st_ino == after.st_ino);
    CHECK(getuid() == 1000 && getgid() == 1000);
    pid = clone(init_process, stack + sizeof(stack), CLONE_NEWUSER | CLONE_NEWPID | SIGCHLD, NULL);
    CHECK(pid > 1);
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(stat("/proc/self/task", &before) == 0 && getpid() != 1);
    puts("PID AND SHARED ROOT PASS");
    CHECK(observe_exit() == 0);
    CHECK(nested_epoll() == 0);
    CHECK(edge_notifications() == 0);
    CHECK(udp_route() == 0);
    CHECK(unix_shutdown() == 0);
    CHECK(local_socket() == 0);
    CHECK(named_seqpacket() == 0);
    CHECK(credential_socket() == 0);
    CHECK(rights_socket() == 0);
    CHECK(statm_rights() == 0);
    CHECK(channel_capacity() == 0);
    CHECK(threaded_memory() == 0);
    CHECK(timing() == 0);
    puts("NAMESPACE PASS");
    return 0;
}
