// Isolated Linux credential + /proc smoke test. Never needs a setuid helper.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <linux/capability.h>
#include <linux/futex.h>
#include <time.h>
#include <sched.h>
#include <poll.h>
#include <pthread.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(2, "NAMESPACE FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)
static unsigned char stack[65536] __attribute__((aligned(16)));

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
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(47);
    siginfo_t info;
    CHECK(waitid(P_ALL, 0, &info, WEXITED) == 0);
    CHECK(info.si_pid == pid && info.si_signo == SIGCHLD && info.si_status == 47 && info.si_code == CLD_EXITED);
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
    CHECK(bind(listener, (struct sockaddr *)&address, sizeof(address)) == 0);
    CHECK(stat(address.sun_path, &s) == 0 && S_ISSOCK(s.st_mode));
    CHECK(listen(listener, 4) == 0);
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
    CHECK(munmap(p, 12288) == 0);
    puts("PTHREAD MADVISE PASS");
    return 0;
}

int main(void) {
    struct stat before, after;
    CHECK(setgroups(0, NULL) == 0 && setgid(1000) == 0 && setuid(1000) == 0);
    CHECK(getgroups(0, NULL) == 0 && setgroups(0, NULL) == -1 && errno == EPERM);
    CHECK(stat("/proc/self/ns/user", &before) == 0);
    CHECK(prctl(PR_SET_NO_NEW_PRIVS,1,0,0,0) == 0);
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
    CHECK(local_socket() == 0);
    CHECK(credential_socket() == 0);
    CHECK(rights_socket() == 0);
    CHECK(channel_capacity() == 0);
    CHECK(threaded_memory() == 0);
    CHECK(timing() == 0);
    puts("NAMESPACE PASS");
    return 0;
}
