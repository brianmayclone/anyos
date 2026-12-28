/* Linux programs that an administrator starts run as a user of their own.
 * Nobody else reaches their files, memory, signals or windows.
 *
 * lxe gui --user linux_admin_private --hold    the program of the administrator
 * lxe run linux_admin_private --attack         becomes the first account
 * lxe run --user linux_admin_private --sandboxed
 *                                              the same user in a container */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <poll.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/ptrace.h>
#include <sys/resource.h>
#include <sys/shm.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <unistd.h>

enum { ADMINISTRATOR = 59999, ACCOUNT = 1000 };
#define STATE "/tmp/linux_admin_private"
#define PROGRAM "/tmp/linux_admin_private.setuid"
#define SHARED "/linux_admin_private"

static int failed;
#define CHECK(c) do { if (!(c)) { printf("linux_admin_private: FAIL line %d errno %d\n", __LINE__, errno); failed = 1; } } while (0)
#define REFUSED(call, wanted) do { errno = 0; CHECK((call) == -1 && errno == (wanted)); } while (0)

static int sandboxed(void);

static char secret[64] = "secret of the administrator";

static int copy_self(const char *to) {
    char buf[65536];
    ssize_t n;
    int in = open("/proc/self/exe", O_RDONLY), out = open(to, O_WRONLY | O_CREAT | O_TRUNC, 0755);
    if (in < 0 || out < 0) return -1;
    while ((n = read(in, buf, sizeof buf)) > 0)
        if (write(out, buf, n) != n) return -1;
    close(in);
    return close(out) || chmod(to, 06755);
}

static int hold(void) {
    CHECK(getuid() == ADMINISTRATOR && geteuid() == ADMINISTRATOR && getgid() == ADMINISTRATOR);
    const char *home = getenv("HOME");
    CHECK(home && !strcmp(home, "/home/lxe-0") && !chdir(home));
    struct stat st;
    CHECK(!stat(".", &st) && st.st_uid == ADMINISTRATOR && (st.st_mode & 0777) == 0700);
    int fd = open("secret", O_RDWR | O_CREAT | O_TRUNC, 0666);
    CHECK(fd >= 0 && write(fd, secret, sizeof secret) == sizeof secret && !fchmod(fd, 0666));
    int segment = shmget(IPC_PRIVATE, 4096, IPC_CREAT | 0600);
    int shared = shm_open(SHARED, O_RDWR | O_CREAT, 0600);
    CHECK(segment >= 0 && shared >= 0 && !ftruncate(shared, 4096));
    CHECK(!copy_self(PROGRAM));
    REFUSED(setuid(ACCOUNT), EPERM);
    CHECK(!sandboxed());
    FILE *state = fopen(STATE, "w");
    CHECK(state && fprintf(state, "%d %d %lx\n", getpid(), segment, (unsigned long)secret) > 0 && !fclose(state));
    puts(failed ? "linux_admin_private: FAIL hold" : "linux_admin_private: holding");
    fflush(stdout);
    sleep(240);
    unlink(STATE);
    unlink(PROGRAM);
    shm_unlink(SHARED);
    return failed;
}

/* Displays that answer this user. `*open` counts those that listen. */
static int displays(int *open) {
    int answers = 0;
    for (int port = 6010; port < 6010 + 4096; ++port) {
        int fd = socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
        struct sockaddr_in to = { .sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
        if (!connect(fd, (struct sockaddr *)&to, sizeof to)) {
            ++*open;
            unsigned char hello[12] = { 'l', 0, 11 }, reply;
            struct pollfd wait = { fd, POLLIN, 0 };
            answers += send(fd, hello, sizeof hello, MSG_NOSIGNAL) == sizeof hello
                && poll(&wait, 1, 5000) == 1 && read(fd, &reply, 1) == 1;
        }
        close(fd);
    }
    return answers;
}

static int put(const char *path, const char *text) {
    int fd = open(path, O_WRONLY | O_CLOEXEC);
    int bad = fd < 0 || write(fd, text, strlen(text)) != (ssize_t)strlen(text);
    if (fd >= 0) close(fd);
    return bad;
}

/* Containers without root have user numbers of their own: Podman shows its user
 * as root, Bubblewrap and Flatpak keep the number. Both still open windows. */
static int sandboxed(void) {
    for (int as = 0; as < 2; ++as) {
        pid_t child = fork();
        if (!child) {
            failed = 0;
            uid_t user = getuid(), inside = as ? user : 0;
            gid_t group = getgid();
            char map[64];
            CHECK(!unshare(CLONE_NEWUSER | CLONE_NEWNS | CLONE_NEWIPC));
            snprintf(map, sizeof map, "%d %d 1", inside, user);
            CHECK(!put("/proc/self/uid_map", map) && !put("/proc/self/setgroups", "deny"));
            snprintf(map, sizeof map, "%d %d 1", as ? group : 0, group);
            CHECK(!put("/proc/self/gid_map", map) && getuid() == inside);
            int listening = 0, answers = displays(&listening);
            printf("displays from a container as %d: %d open, %d answer\n", inside, listening, answers);
            CHECK(answers > 0);
            fflush(stdout);
            _exit(failed);
        }
        int status = -1;
        CHECK(child > 0 && waitpid(child, &status, 0) == child && status == 0);
    }
    return failed;
}

static int attack(void) {
    int victim, segment;
    unsigned long address;
    FILE *state = fopen(STATE, "r");
    CHECK(state && fscanf(state, "%d %d %lx", &victim, &segment, &address) == 3);
    if (failed) return 1;

    /* Not even another program of root becomes this user. */
    CHECK(getuid() == 0);
    REFUSED(setresuid(ADMINISTRATOR, ADMINISTRATOR, ADMINISTRATOR), EPERM);
    REFUSED(setuid(ADMINISTRATOR), EPERM);
    REFUSED(setgid(ADMINISTRATOR), EPERM);
    gid_t groups[] = { 5, ADMINISTRATOR };
    REFUSED(setgroups(2, groups), EPERM);
    int own = open("/tmp/linux_admin_private.own", O_RDWR | O_CREAT, 0600);
    CHECK(own >= 0);
    REFUSED(fchown(own, ADMINISTRATOR, -1), EPERM);
    REFUSED(chown("/tmp/linux_admin_private.own", -1, ADMINISTRATOR), EPERM);
    unlink("/tmp/linux_admin_private.own");

    CHECK(!setgroups(0, NULL) && !setresgid(ACCOUNT, ACCOUNT, ACCOUNT) && !setresuid(ACCOUNT, ACCOUNT, ACCOUNT));
    CHECK(getuid() == ACCOUNT);
    REFUSED(setuid(ADMINISTRATOR), EPERM);

    /* Linux refuses to open the folder. Here at the latest reading it fails. */
    DIR *folder = opendir("/home/lxe-0");
    errno = 0;
    CHECK(!folder || (!readdir(folder) && errno == EACCES));
    if (folder) closedir(folder);
    REFUSED(open("/home/lxe-0/secret", O_RDONLY), EACCES);
    REFUSED(open("/home/lxe-0/secret", O_WRONLY), EACCES);
    REFUSED(open("/home/lxe-0/.profile-new", O_WRONLY | O_CREAT, 0644), EACCES);
    REFUSED(unlink("/home/lxe-0/secret"), EACCES);
    REFUSED(rename("/home/lxe-0/secret", "/tmp/taken"), EACCES);
    REFUSED(link("/home/lxe-0/secret", "/tmp/taken"), EACCES);
    CHECK(chmod("/home/lxe-0", 0777) && chown("/home/lxe-0", ACCOUNT, ACCOUNT));

    REFUSED(kill(victim, 0), EPERM);
    REFUSED(kill(victim, SIGTERM), EPERM);
    CHECK(setpriority(PRIO_PROCESS, victim, 19) == -1);
    struct rlimit limit = { 0, 0 };
    REFUSED(prlimit(victim, RLIMIT_NOFILE, &limit, NULL), EPERM);
    CHECK(ptrace(PTRACE_ATTACH, victim, 0, 0) == -1);
    char seen[sizeof secret] = "";
    struct iovec to = { seen, sizeof seen }, from = { (void *)address, sizeof seen };
    CHECK(process_vm_readv(victim, &to, 1, &from, 1, 0) == -1);
    static const char *const files[] = { "mem", "environ", "maps", "fd/0", "cwd/secret", "root/etc/passwd" };
    for (unsigned i = 0; i < sizeof files / sizeof *files; ++i) {
        char path[64], byte;
        snprintf(path, sizeof path, "/proc/%d/%s", victim, files[i]);
        int fd = open(path, O_RDONLY);
        ssize_t n = fd < 0 ? -1 : pread(fd, &byte, 1, i ? 0 : (off_t)address);
        if (n > 0) printf("linux_admin_private: FAIL can read %s\n", path), failed = 1;
        if (fd >= 0) close(fd);
    }

    REFUSED(shm_open(SHARED, O_RDONLY, 0), EACCES);
    errno = 0;
    CHECK(shmat(segment, NULL, SHM_RDONLY) == (void *)-1 && errno == EACCES);
    CHECK(shmctl(segment, IPC_RMID, NULL) == -1);

    /* The program may be started, but does not get the user of its file. */
    pid_t child = fork();
    if (!child) {
        execl(PROGRAM, PROGRAM, "--who", NULL);
        _exit(9);
    }
    int status = -1;
    CHECK(child > 0 && waitpid(child, &status, 0) == child && status == 0);

    int listening = 0, answers = displays(&listening);
    printf("displays: %d open, %d answer\n", listening, answers);
    CHECK(listening > 0 && answers == 0);
    puts(failed ? "linux_admin_private: FAIL" : "linux_admin_private: PASS");
    return failed;
}

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "--hold")) return hold();
    if (argc == 2 && !strcmp(argv[1], "--attack")) return attack();
    if (argc == 2 && !strcmp(argv[1], "--sandboxed")) {
        puts(sandboxed() ? "linux_admin_private: FAIL" : "linux_admin_private: PASS");
        return failed;
    }
    if (argc == 2 && !strcmp(argv[1], "--who")) return geteuid() != ACCOUNT || getuid() != ACCOUNT || getegid() != ACCOUNT;
    return 2;
}
