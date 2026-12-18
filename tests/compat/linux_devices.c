// Device cgroup regression for an isolated root LXE launch.
#define _GNU_SOURCE
#include <errno.h>
#include <time.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sched.h>
#include <pthread.h>
#include <sys/mount.h>
#include <dirent.h>
#include <sys/statfs.h>
#include <sys/sysmacros.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(2, "DEVICES FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)
#define ROOT "/sys/fs/cgroup/devices"
#define CHILD ROOT "/device-test"
#define SERVICE "/sys/fs/cgroup/systemd"
#define SCOPE SERVICE "/init.scope"

static int has(const char *file, const char *needle) {
    char text[8192];
    int fd = open(file, O_RDONLY);
    if (fd < 0) return 0;
    ssize_t n = read(fd, text, sizeof(text)-1);
    close(fd);
    if (n < 0) return 0;
    text[n] = 0;
    return strstr(text, needle) != NULL;
}

static int put(const char *path, const char *data) {
    int fd = open(path, O_WRONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    ssize_t n = write(fd, data, strlen(data));
    int err = errno;
    close(fd);
    errno = err;
    return n == (ssize_t)strlen(data) ? 0 : -1;
}

static int devtree(void) {
    CHECK(!unshare(CLONE_NEWNS));
    int shm = open("/dev/shm/devtest", O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(shm >= 0 && write(shm, "shared", 6) == 6 && !close(shm));
    CHECK(mount("devtmpfs", "/tmp", "devtmpfs", MS_NOSUID, "mode=755,size=4m") < 0);
    CHECK(!mount("devtmpfs", "/dev", "devtmpfs", MS_NOSUID | MS_STRICTATIME, "mode=755,size=4m"));
    CHECK(has("/proc/self/mountinfo", " - devtmpfs devtmpfs rw"));
    CHECK(has("/dev/shm/devtest", "shared") && !unlink("/dev/shm/devtest"));
    struct statfs fs;
    CHECK(!statfs("/dev", &fs) && fs.f_type == 0x01021994 && !(fs.f_flags & 4));
    DIR *dir = opendir("/dev");
    CHECK(dir);
    int seen = 0;
    for (struct dirent *entry; (entry = readdir(dir));)
        if (!strcmp(entry->d_name, "zero") || !strcmp(entry->d_name, "ptmx")) ++seen;
    CHECK(!closedir(dir) && seen == 2);
    int zero = open("/dev/zero", O_RDONLY);
    char byte = 1;
    CHECK(zero >= 0 && read(zero, &byte, 1) == 1 && byte == 0 && !close(zero));
    int tty = open("/dev/ptmx", O_RDWR | O_NOCTTY);
    CHECK(tty >= 0 && !close(tty));
    return 0;
}

static int sysfs_cpu(void) {
    struct statfs fs;
    CHECK(!statfs("/sys", &fs) && fs.f_type == 0x62656572 && (fs.f_flags & 15) == 15);
    CHECK(has("/proc/self/mountinfo", " /sys ro,nosuid,nodev,noexec - sysfs sysfs ro"));
    FILE *cpus = fopen("/proc/stat", "r");
    CHECK(cpus);
    char line[256];
    int count = 0;
    while (fgets(line, sizeof(line), cpus))
        if (!strncmp(line, "cpu", 3) && line[3] >= '0' && line[3] <= '9') ++count;
    CHECK(!fclose(cpus) && count > 0);
    if (count == 1) strcpy(line, "0\n");
    else snprintf(line, sizeof(line), "0-%d\n", count - 1);
    CHECK(has("/sys/devices/system/cpu/online", line));
    CHECK(has("/sys/devices/system/cpu/present", line));
    CHECK(has("/sys/devices/system/cpu/possible", line));
    CHECK(open("/sys/devices/system/cpu/online", O_WRONLY | O_TRUNC) < 0);
    CHECK(mkdir("/sys/extra", 0755) < 0);
    CHECK(has("/sys/devices/system/cpu/online", line));
    return 0;
}

static int service_groups(void) {
    struct stat dev, service;
    struct statfs fs;
    CHECK(!stat(ROOT, &dev) && !stat(SERVICE, &service) && dev.st_dev != service.st_dev);
    CHECK(!statfs(SERVICE, &fs) && fs.f_type == 0x27e0eb);
    CHECK(has("/proc/self/mountinfo", " - cgroup cgroup rw,name=systemd"));
    CHECK(has("/proc/self/cgroup", "2:name=systemd:/\n"));
    CHECK(!mkdir(SCOPE, 0755));
    CHECK(open(SCOPE "/devices.allow", O_WRONLY) < 0);
    CHECK(!put(SCOPE "/cgroup.procs", "0"));
    CHECK(has("/proc/self/cgroup", "2:name=systemd:/init.scope\n"));
    CHECK(has("/proc/self/cgroup", "1:devices:/\n"));
    CHECK(rmdir(SCOPE) == -1 && errno == EBUSY);
    int pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        char number[32];
        snprintf(number, sizeof(number), "%d\n", getpid());
        CHECK(has(SCOPE "/cgroup.procs", number));
        CHECK(has(SCOPE "/tasks", number));
        CHECK(!put(SERVICE "/cgroup.procs", "0"));
        CHECK(has("/proc/self/cgroup", "2:name=systemd:/\n"));
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(has("/proc/self/cgroup", "2:name=systemd:/init.scope\n"));
    CHECK(!put(SERVICE "/cgroup.procs", "0"));
    CHECK(!rmdir(SCOPE));
    return 0;
}

static int restricted(void) {
    CHECK(has("/proc/self/cgroup", "2:name=systemd:/\n"));
    CHECK(put(SERVICE "/cgroup.procs", "0") < 0);
    CHECK(has("/proc/self/cgroup", "1:devices:/device-test\n"));
    int allowed = open("/dev/null", O_WRONLY);
    CHECK(allowed >= 0 && !close(allowed));
    CHECK(open("/dev/null", O_RDONLY) == -1 && errno == EPERM);
    CHECK(open("/dev/urandom", O_RDONLY) == -1 && errno == EPERM);
    CHECK(open("/dev/zero", O_RDONLY) == -1 && errno == EPERM);
    CHECK(open("/dev/ptmx", O_RDWR) == -1 && errno == EPERM);
    CHECK(mknod("/tmp/denied-device", S_IFCHR | 0600, makedev(1,9)) == -1 && errno == EPERM);
    CHECK(put(CHILD "/devices.allow", "a") < 0);
    CHECK(put(ROOT "/cgroup.procs", "0") < 0);
    return 0;
}

#define PIDS "/sys/fs/cgroup/pids"
#define BUDGET PIDS "/budget"
#define LEAF BUDGET "/leaf"

static void *blocked_thread(void *arg) {
    return arg;
}

static int task_child(void) {
    CHECK(has("/proc/self/cgroup", "3:pids:/budget/leaf\n"));
    CHECK(has(BUDGET "/pids.current", "1\n") && has(LEAF "/pids.current", "1\n"));
    CHECK(put(BUDGET "/pids.max", "max") < 0 && put(PIDS "/cgroup.procs", "0") < 0);
    int status;
    for (int i = 0; i < 2; ++i) {
        pid_t pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            CHECK(has(BUDGET "/pids.current", "2\n") && has(LEAF "/pids.current", "2\n"));
            pid = fork();
            if (!pid) _exit(1);
            CHECK(pid < 0 && errno == EAGAIN);
            pthread_t t;
            CHECK(pthread_create(&t, NULL, blocked_thread, NULL) == EAGAIN);
            _exit(0);
        }
        CHECK(waitpid(pid, &status, 0) == pid && !status);
        CHECK(has(BUDGET "/pids.current", "1\n"));
    }
    CHECK(has(BUDGET "/pids.events", "max 4\n"));
    return 0;
}

static int task_groups(void) {
    CHECK(has("/proc/cgroups", "pids\t3\t1\t1"));
    CHECK(has("/proc/self/mountinfo", " - cgroup cgroup rw,pids"));
    CHECK(!mkdir(BUDGET, 0755) && !mkdir(LEAF, 0755));
    CHECK(has(BUDGET "/pids.max", "max\n"));
    CHECK(put(BUDGET "/pids.max", "-1") < 0 && errno == EINVAL);
    CHECK(put(BUDGET "/pids.current", "2") < 0);
    CHECK(!put(BUDGET "/pids.max", "2") && !put(LEAF "/pids.max", "8"));
    int status;
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!put(LEAF "/cgroup.procs", "0"));
        execl("/proc/self/exe", "devtest", "task-child", NULL);
        _exit(1);
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(has(BUDGET "/pids.current", "0\n"));
    CHECK(!put(BUDGET "/pids.max", "max"));
    CHECK(!rmdir(LEAF) && !rmdir(BUDGET));
    puts("PIDS CONTROLLER PASS");
    return 0;
}

#define ACCT "/sys/fs/cgroup/cpuacct"
#define JOB ACCT "/job"
#define UNIT JOB "/unit"

static long long cpu_ns(const char *path) {
    FILE *f = fopen(path, "r");
    long long n = -1;
    if (f) {
        if (fscanf(f, "%lld", &n) != 1) n = -1;
        fclose(f);
    }
    return n;
}

static int account_worker(void) {
    CHECK(has("/proc/self/cgroup", "4:cpuacct:/job/unit\n"));
    CHECK(has("/proc/self/cgroup", "1:devices:/\n"));
    CHECK(put(UNIT "/cpuacct.usage", "1") < 0);
    long long before = cpu_ns(UNIT "/cpuacct.usage");
    CHECK(before >= 0);
    // Burn CPU, not wall time. A sleeping member must not accrue the
    // CPU time of an unrelated task outside this hierarchy.
    volatile unsigned long v = 1;
    for (unsigned i = 0; i < 256 && cpu_ns(UNIT "/cpuacct.usage") < before + 30000000; ++i)
        for (unsigned j = 0; j < 1000000; ++j) v = v * 3 + j;
    CHECK(cpu_ns(UNIT "/cpuacct.usage") >= before + 30000000);
    return 0;
}

static int cpu_accounting(void) {
    CHECK(has("/proc/cgroups", "cpuacct\t4\t1\t1"));
    CHECK(has("/proc/self/mountinfo", " - cgroup cgroup rw,cpuacct"));
    CHECK(!mkdir(JOB, 0755) && !mkdir(UNIT, 0755));
    CHECK(cpu_ns(UNIT "/cpuacct.usage") == 0);
    CHECK(access(UNIT "/pids.max", F_OK) < 0);
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!put(UNIT "/cgroup.procs", "0"));
        pid_t worker = fork();
        CHECK(worker >= 0);
        if (!worker) {
            execl("/proc/self/exe", "devtest", "account-worker", NULL);
            _exit(1);
        }
        int status;
        CHECK(waitpid(worker, &status, 0) == worker && !status);
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    long long usage = cpu_ns(UNIT "/cpuacct.usage");
    CHECK(usage >= 30000000 && usage == cpu_ns(JOB "/cpuacct.usage"));
    CHECK(usage <= cpu_ns(ACCT "/cpuacct.usage"));
    CHECK(has(UNIT "/cpuacct.stat", "user ") && has(UNIT "/cpuacct.stat", "\nsystem "));
    CHECK(!rmdir(UNIT) && usage == cpu_ns(JOB "/cpuacct.usage") && !rmdir(JOB));
    puts("CPUACCT CONTROLLER PASS");
    return 0;
}

#define CPU "/sys/fs/cgroup/cpu"
#define PARENT CPU "/pool"
#define LIMITED PARENT "/worker"

static int cpu_bandwidth(void) {
    CHECK(has("/proc/cgroups", "cpu\t5\t1\t1"));
    CHECK(!mkdir(PARENT, 0755) && !mkdir(LIMITED, 0755));
    CHECK(has(PARENT "/cpu.cfs_quota_us", "-1\n"));
    CHECK(put(CPU "/cpu.cfs_quota_us", "1000") < 0);
    CHECK(put(PARENT "/cpu.cfs_quota_us", "0") < 0 && errno == EINVAL);
    CHECK(put(LIMITED "/cpu.cfs_period_us", "1000001") < 0 && errno == EINVAL);
    CHECK(!put(PARENT "/cpu.cfs_period_us", "50000"));
    CHECK(!put(PARENT "/cpu.cfs_quota_us", "5000"));
    CHECK(has(PARENT "/cpu.cfs_period_us", "50000\n"));
    CHECK(!mkdir(JOB, 0755) && !mkdir(UNIT, 0755));
    int control = open(PARENT "/cpu.cfs_quota_us", O_WRONLY);
    CHECK(control >= 0);
    struct timespec start, end;
    CHECK(!clock_gettime(CLOCK_MONOTONIC, &start));
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!put(UNIT "/cgroup.procs", "0"));
        CHECK(!put(LIMITED "/cgroup.procs", "0"));
        CHECK(has("/proc/self/cgroup", "5:cpu:/pool/worker\n"));
        CHECK(write(control, "-1", 2) == -1 && errno == EPERM);
        CHECK(put(CPU "/cgroup.procs", "0") < 0);
        pid_t worker = fork();
        CHECK(worker >= 0);
        if (!worker) _exit(account_worker());
        CHECK(!account_worker());
        int status;
        CHECK(waitpid(worker, &status, 0) == worker && !status);
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    CHECK(!clock_gettime(CLOCK_MONOTONIC, &end));
    long long elapsed = (end.tv_sec - start.tv_sec) * 1000000000LL + end.tv_nsec - start.tv_nsec;
    long long used = cpu_ns(UNIT "/cpuacct.usage");
    // All workers share 5 ms every 50 ms. Allow two boundary periods
    // and concurrent timer samples. The child itself has no local cap.
    printf("CPU bandwidth elapsed_ns=%lld used_ns=%lld\n", elapsed, used);
    CHECK(used >= 30000000 && used <= elapsed / 10 + 12000000);
    CHECK(!has(PARENT "/cpu.stat", "nr_throttled 0\n"));
    CHECK(has(LIMITED "/cpu.stat", "nr_throttled 0\n"));
    CHECK(!close(control) && !put(PARENT "/cpu.cfs_quota_us", "-1"));
    CHECK(!rmdir(LIMITED) && !rmdir(PARENT) && !rmdir(UNIT) && !rmdir(JOB));
    puts("CPU BANDWIDTH PASS");
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "account-worker")) return account_worker();
    if (argc == 2 && !strcmp(argv[1], "after-exec")) return restricted();
    if (argc == 2 && !strcmp(argv[1], "task-child")) return task_child();
    CHECK(!devtree());
    CHECK(!task_groups());
    CHECK(!cpu_accounting());
    CHECK(!cpu_bandwidth());
    CHECK(!sysfs_cpu());
    CHECK(!service_groups());
    // A runtime can ask to keep both fields on inherited streams.
    int device = open("/dev/null", O_RDONLY);
    struct stat before, after;
    CHECK(device >= 0 && !fstat(device, &before) && S_ISCHR(before.st_mode));
    int copy = dup(device);
    CHECK(copy >= 0 && !fchown(copy, -1, -1));
    CHECK(fchown(copy, 123, 123) == -1 && errno == EPERM);
    CHECK(!fstat(device, &after) && before.st_uid == after.st_uid && before.st_gid == after.st_gid);
    CHECK(!close(copy) && !close(device));
    CHECK(fchown(copy, -1, -1) == -1 && errno == EBADF);
    int meta = open("/dev/null", O_PATH);
    CHECK(meta >= 0 && fchown(meta, -1, -1) == -1 && errno == EBADF && !close(meta));
    int channel[2];
    CHECK(!pipe(channel));
    CHECK(!fchown(channel[0], -1, -1) && !fchown(channel[1], -1, -1));
    CHECK(!fchown(channel[0], 123, 123));
    CHECK(!fstat(channel[1], &after) && after.st_uid == 123 && after.st_gid == 123);
    CHECK(!close(channel[0]) && !close(channel[1]));
    struct statfs fs;
    int parent = open("/sys/fs", O_PATH | O_DIRECTORY | O_CLOEXEC);
    struct statx root;
    CHECK(parent >= 0);
    CHECK(!statx(parent, "cgroup", AT_SYMLINK_NOFOLLOW, STATX_BASIC_STATS, &root));
    CHECK(S_ISDIR(root.stx_mode));
    CHECK(!fstatat(parent, "cgroup", &after, AT_SYMLINK_NOFOLLOW) && S_ISDIR(after.st_mode));
    CHECK(!close(parent));
    CHECK(!statfs("/sys/fs/cgroup", &fs) && fs.f_type == 0x01021994);
    CHECK(!statfs(ROOT, &fs) && fs.f_type == 0x27e0eb);
    CHECK(has("/proc/self/mountinfo", " - cgroup cgroup rw,devices"));
    CHECK(has("/proc/cgroups", "devices\t1\t1\t1"));
    CHECK(has("/proc/self/cgroup", "1:devices:/\n"));
    CHECK(!mkdir(CHILD, 0755));
    CHECK(!put(CHILD "/devices.deny", "a\n"));
    CHECK(!put(CHILD "/devices.allow", "c 1:3 w\n"));
    CHECK(put(CHILD "/devices.allow", "c 1:3 xyz") < 0 && errno == EINVAL);
    CHECK(has(CHILD "/devices.list", "c 1:3 w"));
    CHECK(!mkdir(CHILD "/nested", 0755));
    CHECK(put(CHILD "/nested/devices.allow", "c 1:3 rw") < 0 && errno == EPERM);
    CHECK(!rmdir(CHILD "/nested"));
    CHECK(!mkdir(CHILD "/nested", 0755));
    CHECK(!unlinkat(AT_FDCWD, CHILD "/nested", AT_REMOVEDIR));
    int inherited = open(CHILD "/devices.allow", O_WRONLY);
    CHECK(inherited >= 0);
    int status;
    int pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(!put(CHILD "/cgroup.procs", "0"));
        CHECK(write(inherited, "a", 1) == -1 && errno == EPERM);
        CHECK(!restricted());
        int child = fork();
        CHECK(child >= 0);
        if (!child) {
            execl("/proc/self/exe", "test", "after-exec", (char *)NULL);
            _exit(2);
        }
        CHECK(waitpid(child, &status, 0) == child && !status);
        _exit(0);
    }
    CHECK(!close(inherited));
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    int fd = open("/dev/urandom", O_RDONLY);
    CHECK(fd >= 0 && !close(fd));
    CHECK(has("/proc/self/cgroup", "1:devices:/\n"));
    // A runtime assigns a stopped worker through its PID before allowing
    // the worker to access devices. It can later restore the worker.
    int start[2], done[2];
    CHECK(!pipe(start) && !pipe(done));
    pid = fork();
    CHECK(pid >= 0);
    char token = 'x';
    if (!pid) {
        close(start[1]);
        close(done[0]);
        CHECK(read(start[0], &token, 1) == 1 && !restricted());
        CHECK(write(done[1], &token, 1) == 1);
        CHECK(read(start[0], &token, 1) == 1);
        CHECK(has("/proc/self/cgroup", "1:devices:/\n"));
        CHECK(open("/dev/urandom", O_RDONLY) >= 0);
        _exit(0);
    }
    close(start[0]);
    close(done[1]);
    char member[32];
    snprintf(member, sizeof member, "%d\n", pid);
    CHECK(!put(CHILD "/cgroup.procs", member));
    CHECK(has(CHILD "/tasks", member));
    CHECK(rmdir(CHILD) == -1 && errno == EBUSY);
    CHECK(write(start[1], &token, 1) == 1 && read(done[0], &token, 1) == 1);
    CHECK(!put(ROOT "/cgroup.procs", member));
    CHECK(write(start[1], &token, 1) == 1);
    CHECK(waitpid(pid, &status, 0) == pid && !status);
    close(start[1]);
    close(done[0]);
    CHECK(!rmdir(CHILD));
    CHECK(!mkdir(CHILD, 0755) && has(CHILD "/devices.list", "a *:* rwm"));
    CHECK(!rmdir(CHILD));
    CHECK(!umount("/dev"));
    puts("LXE_DEVICES_OK");
    return 0;
}
