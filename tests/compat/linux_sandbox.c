/* The sandbox of WebKitGTK and Flatpak: bubblewrap as a normal user, with
 * its own root, processes, devices, terminals and loopback. */
#define _GNU_SOURCE
#include <limits.h>
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/rtnetlink.h>
#include <net/if.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static const char *phase;

#define CHECK(c) do { errno = 0; if (!(c)) { \
    printf("linux_sandbox: FAIL [%s] line %d: %s (%s)\n", phase, __LINE__, #c, strerror(errno)); fflush(stdout); _exit(1); } } while (0)

static int proc;

static int put(const char *name, const char *text) {
    int fd = openat(proc, name, O_RDWR | O_CLOEXEC);
    if (fd < 0) return -1;
    int n = write(fd, text, strlen(text));
    close(fd);
    return n;
}

/* Send one request and expect the acknowledgement. */
static int request(int fd, struct nlmsghdr *h, unsigned seq) {
    struct sockaddr_nl to = {.nl_family = AF_NETLINK};
    char buf[1024];
    h->nlmsg_seq = seq;
    if (sendto(fd, h, h->nlmsg_len, 0, (void *)&to, sizeof to) != h->nlmsg_len) return -1;
    int n = recv(fd, buf, sizeof buf, 0);
    struct nlmsghdr *r = (void *)buf;
    if (n < (int)NLMSG_LENGTH(sizeof(struct nlmsgerr)) || r->nlmsg_type != NLMSG_ERROR) return -2;
    if (r->nlmsg_seq != seq || r->nlmsg_pid != (unsigned)getpid()) return -3;
    return ((struct nlmsgerr *)NLMSG_DATA(r))->error;
}

static void loopback(void) {
    int fd = socket(AF_NETLINK, SOCK_RAW | SOCK_CLOEXEC, NETLINK_ROUTE);
    struct sockaddr_nl own = {.nl_family = AF_NETLINK};
    CHECK(fd >= 0 && bind(fd, (void *)&own, sizeof own) == 0);
    struct { struct nlmsghdr h; struct ifaddrmsg a; struct { struct rtattr r; in_addr_t ip; } at[2]; } add = {
        {sizeof add, RTM_NEWADDR, NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL, 0, 0},
        {AF_INET, 8, IFA_F_PERMANENT, RT_SCOPE_HOST, 1},
        {{{8, IFA_LOCAL}, htonl(INADDR_LOOPBACK)}, {{8, IFA_ADDRESS}, htonl(INADDR_LOOPBACK)}}};
    CHECK(request(fd, &add.h, 1) == 0);
    struct { struct nlmsghdr h; struct ifinfomsg i; } up = {
        {sizeof up, RTM_NEWLINK, NLM_F_REQUEST | NLM_F_ACK, 0, 0}, {.ifi_index = 1, .ifi_flags = IFF_UP, .ifi_change = IFF_UP}};
    CHECK(request(fd, &up.h, 2) == 0);
    close(fd);
    struct sockaddr_in at = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t n = sizeof at;
    int s = socket(AF_INET, SOCK_STREAM, 0), c = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(bind(s, (void *)&at, n) == 0 && listen(s, 1) == 0 && getsockname(s, (void *)&at, &n) == 0);
    CHECK(connect(c, (void *)&at, n) == 0);
    close(s); close(c);
}

/* Tighten a bind as listed in mountinfo. */
static void restrict_bind(const char *at, unsigned long flags) {
    char line[1024], point[512], link[64], name[512];
    /* bwrap asks for the real path first. */
    struct stat st;
    char real[PATH_MAX];
    CHECK(lstat(at, &st) == 0 && !S_ISLNK(st.st_mode));
    CHECK(readlink(at, name, sizeof name) == -1 && errno == EINVAL);
    CHECK(realpath(at, real) && !strcmp(real, at));
    int held = open(at, O_PATH | O_CLOEXEC);
    CHECK(held >= 0);
    snprintf(link, sizeof link, "/oldroot/proc/self/fd/%d", held);
    int n = readlink(link, name, sizeof name - 1);
    CHECK(n > 0);
    name[n] = 0;
    if (strcmp(name, at)) {
        printf("linux_sandbox: FAIL [%s] %s is shown as %s\n", phase, at, name);
        _exit(1);
    }
    close(held);
    int found = 0, fd = openat(proc, "self/mountinfo", O_RDONLY | O_CLOEXEC);
    CHECK(fd >= 0);
    FILE *f = fdopen(fd, "r");
    while (fgets(line, sizeof line, f))
        found |= sscanf(line, "%*s %*s %*s %*s %511s", point) == 1 && !strcmp(point, at);
    fclose(f);
    CHECK(found);
    CHECK(mount("none", at, NULL, MS_SILENT | MS_BIND | MS_REMOUNT | MS_NOSUID | MS_RELATIME | flags, NULL) == 0);
}

static char terminal[64]; /* where this program was started, if anywhere */
static int root; /* Without a user namespace, as Bubblewrap of root. */
static int multiplexer = -1; /* the other end, if it is one like those of tmux */

static void bind_to(const char *from, const char *to, unsigned long flags) {
    if (mount(from, to, NULL, MS_SILENT | MS_BIND | MS_REC, NULL) != 0) {
        printf("linux_sandbox: FAIL [%s] bind %s to %s: %s\n", phase, from, to, strerror(errno));
        _exit(1);
    }
    restrict_bind(to, flags);
}

/* One file system on top of another, and on one that has mounts inside. */
static void stacked(void) {
    struct stat st;
    phase = "stacked tmpfs /pile";
    CHECK(mkdir("/pile", 0755) == 0);
    CHECK(mount("tmpfs", "/pile", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0);
    CHECK(mkdir("/pile/first", 0755) == 0);
    CHECK(mount("tmpfs", "/pile", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0);
    CHECK(stat("/pile/first", &st) == -1 && errno == ENOENT);
    CHECK(mkdir("/pile/second", 0755) == 0 && umount2("/pile", 0) == 0);
    CHECK(stat("/pile/first", &st) == 0 && stat("/pile/second", &st) == -1);
    phase = "preserve submount /pile/first";
    CHECK(mount("tmpfs", "/pile/first", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0);
    CHECK(mkdir("/pile/first/deep", 0755) == 0);
    /* Linux restores submounts on unmount. An implementation which cannot
     * restore them must reject the covering mount without losing them. */
    if (mount("tmpfs", "/pile", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0) {
        CHECK(stat("/pile/first", &st) == -1 && errno == ENOENT);
        CHECK(umount2("/pile", 0) == 0);
    } else {
        int error = errno;
        CHECK(error == EBUSY);
    }
    CHECK(stat("/pile/first/deep", &st) == 0);
    CHECK(umount2("/pile/first", 0) == 0 && umount2("/pile", 0) == 0);
}

/* `empty`: the new root is a file system of its own, as with bwrap --tmpfs /. */
static int inside(int empty) {
    struct stat st;
    char name[64];
    static const char *devices[] = {"null", "zero", "full", "random", "urandom", "tty"};
    CHECK(getpid() == 1);
    loopback();
    CHECK(root || put("self/uid_map", "0 1000 1\n") == 9);
    if (!root) CHECK(put("self/setgroups", "deny\n") == 5 && put("self/gid_map", "0 1000 1\n") == 9);
    CHECK(mount(NULL, "/", NULL, MS_REC | MS_SILENT | MS_SLAVE, NULL) == 0);
    CHECK(mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, NULL) == 0);
    CHECK(chdir("/tmp") == 0 && mkdir("newroot", 0755) == 0);
    CHECK(mount("newroot", "newroot", NULL, MS_MGC_VAL | MS_SILENT | MS_BIND | MS_REC, NULL) == 0);
    CHECK(mkdir("oldroot", 0755) == 0);
    CHECK(syscall(SYS_pivot_root, "/tmp", "oldroot") == 0 && chdir("/") == 0);
    if (empty) {
        /* Reproduce #2481 before testing other stacked mounts. */
        phase = "bwrap --tmpfs / at /newroot";
        CHECK(mount("tmpfs", "/newroot", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0);
        stacked();
        phase = "tmpfs root";
    }
    CHECK(mkdir("/newroot/usr", 0755) == 0);
    bind_to("/oldroot/usr", "/newroot/usr", MS_RDONLY | MS_NODEV);
    CHECK(symlink("usr/bin", "/newroot/bin") == 0);
    CHECK(mkdir("/newroot/proc", 0755) == 0);
    CHECK(mount("proc", "/newroot/proc", "proc", MS_NOSUID | MS_NODEV | MS_NOEXEC, NULL) == 0);
    CHECK(mkdir("/newroot/dev", 0755) == 0);
    CHECK(mount("tmpfs", "/newroot/dev", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0);
    for (int i = 0; i < 6; i++) {
        char from[64];
        snprintf(from, sizeof from, "/oldroot/dev/%s", devices[i]);
        snprintf(name, sizeof name, "/newroot/dev/%s", devices[i]);
        int fd = creat(name, 0444);
        CHECK(fd >= 0 && close(fd) == 0);
        bind_to(from, name, 0);
    }
    if (terminal[0]) { /* bwrap offers its terminal as the console. */
        char from[96];
        snprintf(from, sizeof from, "/oldroot%s", terminal);
        int fd = creat("/newroot/dev/console", 0444);
        CHECK(fd >= 0 && close(fd) == 0);
        bind_to(from, "/newroot/dev/console", 0);
    }
    CHECK(mkdir("/newroot/dev/pts", 0755) == 0);
    CHECK(mount("devpts", "/newroot/dev/pts", "devpts", MS_NOSUID | MS_NOEXEC, "newinstance,ptmxmode=0666,mode=620") == 0);
    CHECK(symlink("pts/ptmx", "/newroot/dev/ptmx") == 0);
    static const char *system[] = {"block", "bus", "class", "dev", "devices"};
    CHECK(mkdir("/newroot/sys", 0755) == 0);
    for (int i = 0; i < 5; i++) {
        char from[64];
        snprintf(from, sizeof from, "/oldroot/sys/%s", system[i]);
        snprintf(name, sizeof name, "/newroot/sys/%s", system[i]);
        CHECK(mkdir(name, 0755) == 0);
        bind_to(from, name, MS_RDONLY | MS_NODEV);
    }
    CHECK(mkdir("/newroot/tmp", 0755) == 0);
    CHECK(mount("tmpfs", "/newroot/tmp", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755") == 0);
    /* Covering a directory hides what was mounted in it before. */
    CHECK(mkdir("/newroot/tmp/a", 0755) == 0 && mkdir("/newroot/tmp/a/lib", 0755) == 0);
    bind_to("/oldroot/usr/lib", "/newroot/tmp/a/lib", 0);
    CHECK(stat("/newroot/tmp/a/lib/x86_64-linux-gnu", &st) == 0);
    /* LXE refuses this to root: its containers count on the mounts below. */
    if (!root) bind_to("/oldroot/usr", "/newroot/tmp/a", MS_RDONLY);
    CHECK(root || (stat("/newroot/tmp/a/bin", &st) == 0 && stat("/newroot/tmp/a/lib/x86_64-linux-gnu", &st) == 0));
    CHECK(mount("oldroot", "oldroot", NULL, MS_SILENT | MS_REC | MS_PRIVATE, NULL) == 0);
    CHECK(umount2("oldroot", MNT_DETACH) == 0);
    CHECK(chdir("/newroot") == 0 && syscall(SYS_pivot_root, ".", ".") == 0);
    CHECK(umount2(".", MNT_DETACH) == 0 && chdir("/") == 0);
    if (!root) {
        CHECK(unshare(CLONE_NEWUSER) == 0);
        int own = openat(proc, "self", O_PATH | O_CLOEXEC), map = openat(own, "uid_map", O_RDWR | O_CLOEXEC);
        CHECK(own >= 0 && map >= 0 && write(map, "1000 0 1\n", 9) == 9 && close(map) == 0 && close(own) == 0);
        CHECK(put("self/setgroups", "deny\n") == 5 && put("self/gid_map", "1000 0 1\n") == 9);
        CHECK(getuid() == 1000 && getgid() == 1000);
    }
    /* What a program finds, and what it does not. */
    CHECK(stat("/usr/bin", &st) == 0 && stat("/bin/", &st) == 0);
    CHECK(stat("/oldroot/usr", &st) == -1 && stat("/etc", &st) == -1 && stat("/newroot", &st) == -1);
    CHECK(stat("/sys/devices/system/cpu", &st) == 0 && stat("/sys/fs", &st) == -1);
    CHECK(open("/usr/linux_sandbox", O_CREAT | O_WRONLY, 0644) == -1);
    CHECK(readlink("/proc/self", name, sizeof name) == 1 && name[0] == '1');
    int fd = open("/dev/null", O_RDWR);
    CHECK(fd >= 0 && write(fd, "x", 1) == 1 && fstat(fd, &st) == 0 && S_ISCHR(st.st_mode));
    CHECK(!terminal[0] || ((fd = open("/dev/console", O_RDWR | O_NOCTTY)) >= 0 && isatty(fd)));
    if (multiplexer >= 0) {
        CHECK(stat("/dev/console", &st) == 0 && S_ISCHR(st.st_mode));
        CHECK(write(fd, "x", 1) == 1 && read(multiplexer, name, 1) == 1 && name[0] == 'x');
        CHECK(close(fd) == 0 && close(multiplexer) == 0);
        /* The name goes with its terminal, once the parent has closed it too. */
        for (int i = 0; i < 200 && (fd = open("/dev/console", O_RDWR | O_NOCTTY)) >= 0; i++) {
            close(fd);
            usleep(10000);
        }
        CHECK(fd == -1);
    }
    CHECK((fd = open("/dev/urandom", O_RDONLY)) >= 0 && read(fd, name, 8) == 8);
    CHECK((fd = open("/tmp/file", O_CREAT | O_RDWR, 0600)) >= 0 && write(fd, "x", 1) == 1);
    CHECK((fd = posix_openpt(O_RDWR | O_NOCTTY)) >= 0 && unlockpt(fd) == 0);
    CHECK(ptsname_r(fd, name, sizeof name) == 0 && open(name, O_RDWR | O_NOCTTY) >= 0);
    pid_t child = fork();
    if (!child) _exit(getppid() == 1 && getpid() > 1 ? 7 : 8);
    int status;
    CHECK(waitpid(child, &status, 0) == child && WEXITSTATUS(status) == 7);
    return 0;
}

/* Whether Bubblewrap may ask for a user namespace. */
static int limited(void) {
    char text[16] = {0};
    int fd = open("/proc/sys/user/max_user_namespaces", O_RDONLY);
    CHECK(fd >= 0 && read(fd, text, 15) > 1 && close(fd) == 0);
    return atoi(text) == 0;
}

static int run(int empty, int own) {
    phase = root ? "sandbox of root" : own ? "terminal of a Linux program" : empty ? "tmpfs root setup" : "bind root";
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        if (getuid() == 0 && !root) CHECK(setresgid(1000, 1000, 1000) == 0 && setresuid(1000, 1000, 1000) == 0);
        CHECK(root || !limited());
        CHECK((proc = open("/proc", O_PATH)) >= 0);
        if (own) {
            CHECK((multiplexer = posix_openpt(O_RDWR | O_NOCTTY)) >= 0 && unlockpt(multiplexer) == 0);
            CHECK(ptsname_r(multiplexer, terminal, sizeof terminal) == 0);
            /* A descriptor for the name alone must not transfer data. */
            char byte;
            int name = open(terminal, O_PATH);
            CHECK(name >= 0 && read(name, &byte, 1) == -1 && errno == EBADF && close(name) == 0);
            name = ioctl(multiplexer, TIOCGPTPEER, O_PATH);
            CHECK(name == -1 || (write(name, "x", 1) == -1 && close(name) == 0));
        }
        pid_t child = syscall(SYS_clone, CLONE_NEWNS | CLONE_NEWUTS | (root ? 0 : CLONE_NEWUSER) | CLONE_NEWPID
            | CLONE_NEWNET | CLONE_NEWIPC | SIGCHLD, 0, 0, 0, 0);
        CHECK(child >= 0);
        if (!child) _exit(inside(empty));
        int status;
        if (own) CHECK(close(multiplexer) == 0);
        CHECK(waitpid(child, &status, 0) == child);
        _exit(WIFEXITED(status) ? WEXITSTATUS(status) : 1);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid);
    return !(WIFEXITED(status) && WEXITSTATUS(status) == 0);
}

int main(void) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (isatty(1)) CHECK(ttyname_r(1, terminal, sizeof terminal) == 0);
    if (run(0, 0) || run(1, 0) || run(0, 1)) return 1;
    if (getuid() == 0 && limited()) {
        root = 1;
        if (run(0, 0) || run(0, 1)) return 1; /* A second tmpfs over a mount is not for root, either. */
    }
    puts("linux_sandbox: PASS");
    return 0;
}
