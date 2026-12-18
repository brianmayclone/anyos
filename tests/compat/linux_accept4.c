// SPDX-License-Identifier: MIT
// Both Linux ABIs use a 12-byte ucred, 32-bit socklen_t and int flags.
extern int socket(int, int, int);
extern int socketpair(int, int, int, int *);
extern int bind(int, const void *, unsigned);
extern int listen(int, int);
extern int connect(int, const void *, unsigned);
extern int getsockname(int, void *, unsigned *);
extern int getpeername(int, void *, unsigned *);
extern int unlink(const char *);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern int close(int);
extern int pipe2(int *, int);
extern int fcntl(int, int, ...);
extern int getsockopt(int, int, int, void *, unsigned *);
extern int getpid(void);
extern unsigned geteuid(void), getegid(void);
extern int fork(void);
extern int waitpid(int, int *, int);
extern int *__errno_location(void);
extern long syscall(long, ...);
extern long read(int, void *, unsigned long), write(int, const void *, unsigned long);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));
extern int puts(const char *);
extern int usleep(unsigned);
struct pollfd { int fd; short events, revents; };
struct epoll_event { unsigned events; unsigned long long data; } __attribute__((packed));
extern int poll(struct pollfd *, unsigned long, int);
extern int epoll_create1(int);
extern int epoll_ctl(int, int, int, struct epoll_event *);
extern int epoll_wait(int, struct epoll_event *, int, int);

enum { unix_domain = 1, stream = 1, cloexec = 0x80000, nonblock = 0x800,
       getfd = 1, getfl = 3, peercred = 17 };
#ifdef __i386__
enum { accept_nr = 364, sendto_nr = 369, sendmsg_nr = 370, recvfrom_nr = 371, recvmsg_nr = 372 };
#else
enum { accept_nr = 288, sendto_nr = 44, sendmsg_nr = 46, recvfrom_nr = 45, recvmsg_nr = 47 };
#endif

// Wakeup pipes use send(MSG_NOSIGNAL) first and fall back to write on
// ENOTSOCK only. A closed descriptor must still report EBADF.
static int non_socket(void) {
    enum { nosignal = 0x4000, not_socket = 88, bad_fd = 9 };
    int pair[2];
    char byte = 0;
    unsigned long msg[7] = {0};
    if (pipe2(pair, nonblock)) return 0;
    if (syscall(sendto_nr, pair[1], "w", 1, nosignal, 0, 0) != -1 || *__errno_location() != not_socket ||
        write(pair[1], "w", 1) != 1 ||
        syscall(recvfrom_nr, pair[0], &byte, 1, 0, 0, 0) != -1 || *__errno_location() != not_socket ||
        read(pair[0], &byte, 1) != 1 || byte != 'w' ||
        syscall(sendmsg_nr, pair[1], msg, 0) != -1 || *__errno_location() != not_socket ||
        syscall(recvmsg_nr, pair[0], msg, 0) != -1 || *__errno_location() != not_socket)
        return 0;
#ifdef __i386__
    unsigned args[] = {pair[1], (unsigned)&byte, 1, nosignal};
    if (syscall(102, 9, args) != -1 || *__errno_location() != not_socket) return 0;
#endif
    return !close(pair[0]) && !close(pair[1]) &&
        syscall(sendto_nr, pair[1], "w", 1, nosignal, 0, 0) == -1 && *__errno_location() == bad_fd;
}

static int credentials(int fd, int pid) {
    struct { int pid; unsigned uid, gid, guard; } c = {0, 0, 0, 42};
    unsigned size = sizeof(c);
    if (getsockopt(fd, 1, peercred, &c, &size) || size != 12 || c.pid != pid ||
        c.uid != geteuid() || c.gid != getegid() || c.guard != 42)
        return 0;
    c.pid = -1;
    c.uid = 42;
    size = 4;
    return !getsockopt(fd, 1, peercred, &c, &size) && size == 4 && c.pid == pid && c.uid == 42;
}

static int socket_name(int fd, int peer, const unsigned char *expected, unsigned n) {
    int (*query)(int, void *, unsigned *) = peer ? getpeername : getsockname;
    unsigned char result[112] = {0, 42};
    unsigned size = 1;
    if (query(fd, result, &size) || size != n || result[0] != unix_domain || result[1] != 42)
        return 0;
    size = sizeof(result);
    result[n] = 42;
    if (query(fd, result, &size) || size != n || result[n] != 42)
        return 0;
    for (unsigned i = 0; i < n; ++i)
        if (result[i] != expected[i])
            return 0;
    return 1;
}

static int path_names(void) {
    unsigned char address[110] = {unix_domain};
    char *path = (char *)address + 2;
    unsigned length = 3 + snprintf(path, 108, "/tmp/lxe-bind-%d", getpid());
    int server = socket(unix_domain, stream, 0), client = socket(unix_domain, stream, 0);
    unsigned size = 0;
    if (server < 0 || client < 0 || !socket_name(server, 0, address, 2)
        || getpeername(server, 0, &size) != -1 || *__errno_location() != 107
        || bind(server, address, sizeof(address)) || listen(server, 1)
        || !socket_name(server, 0, address, length) || connect(client, address, length))
        return 0;
    int peer = syscall(accept_nr, server, 0, 0, 0);
    if (peer < 0 || unlink(path) || close(server)
        || !socket_name(peer, 0, address, length) || !socket_name(peer, 1, address, 2)
        || close(peer) || !socket_name(client, 0, address, 2)
        || !socket_name(client, 1, address, length) || close(client))
        return 0;
    return 1;
}

static int tcp_name(int fd, int peer, const unsigned char *expected, unsigned n) {
    int (*query)(int, void *, unsigned *) = peer ? getpeername : getsockname;
    unsigned char result[32] = {0, 0, 0, 0, 42};
    unsigned size = 4;
    if (query(fd, result, &size) || size != n || result[4] != 42)
        return 0;
    for (unsigned i = 0; i < 4; ++i)
        if (result[i] != expected[i])
            return 0;
    size = sizeof result;
    result[n] = 42;
    if (query(fd, result, &size) || size != n || result[n] != 42)
        return 0;
    for (unsigned i = 0; i < n; ++i)
        if (result[i] != expected[i])
            return 0;
    return 1;
}

static int tcp_loopback(unsigned family) {
    unsigned char addr[28] = {family}, peer[28] = {0};
    unsigned size = family == 2 ? 16 : 28;
    if (family == 2) {
        addr[4] = 127;
        addr[7] = 1;
    } else {
        addr[23] = 1;
    }
    int server = socket(family, stream | nonblock, 0), client = socket(family, stream, 0);
    int ep = epoll_create1(cloexec);
    struct epoll_event interest = {0x80000001u, 42}, event; // EPOLLET | EPOLLIN
    struct pollfd readable = {server, 1, 0};
    unsigned char unbound[28] = {family};
    if (server < 0 || client < 0 || !tcp_name(client, 0, unbound, size) || bind(server, addr, size) ||
        getsockname(server, addr, &size) || listen(server, 1) || ep < 0 ||
        epoll_ctl(ep, 1, server, &interest) || poll(&readable, 1, 0) != 0 ||
        epoll_wait(ep, &event, 1, 0) != 0 || connect(client, addr, size) ||
        poll(&readable, 1, 2000) != 1 || readable.revents != 1 ||
        epoll_wait(ep, &event, 1, 2000) != 1 || event.events != 1 || event.data != 42 ||
        epoll_wait(ep, &event, 1, 0) != 0)
        return 0;
    unsigned count = sizeof peer;
    int fd = syscall(accept_nr, server, peer, &count, cloexec | nonblock);
    if (fd < 0 || count != size || peer[0] != family || !(peer[2] | peer[3]) ||
        fcntl(fd, getfd) != 1 || !(fcntl(fd, getfl) & nonblock))
        return 0;
    if (!tcp_name(fd, 0, addr, size) || !tcp_name(client, 0, peer, size) ||
        !tcp_name(fd, 1, peer, size) || !tcp_name(client, 1, addr, size))
        return 0;
    close(fd);
    close(client);
    if (poll(&readable, 1, 0) != 0)
        return 0;

    // Let another connection arrive before epoll has sampled an empty
    // queue. Its FIN also arrives before accept. Both bytes and EOF must
    // survive, without leaving the listener permanently readable.
    client = socket(family, stream, 0);
    if (client < 0 || connect(client, addr, size) || write(client, "a", 1) != 1 ||
        close(client) || epoll_wait(ep, &event, 1, 2000) != 1 || event.events != 1)
        return 0;
    fd = syscall(accept_nr, server, 0, 0, 0);
    char ch;
    if (fd < 0 || read(fd, &ch, 1) != 1 || ch != 'a' || read(fd, &ch, 1) != 0 ||
        close(fd) || poll(&readable, 1, 0) || epoll_wait(ep, &event, 1, 0))
        return 0;

    int child = fork(), status;
    if (!child) {
        close(ep);
        close(server);
        usleep(80000);
        int c = socket(family, stream, 0);
        _exit(c < 0 || connect(c, addr, size) || close(c));
    }
    if (child < 0 || poll(&readable, 1, 2000) != 1 || readable.revents != 1 ||
        waitpid(child, &status, 0) != child || status)
        return 0;
    fd = syscall(accept_nr, server, 0, 0, 0);
    return fd >= 0 && !close(fd) && !poll(&readable, 1, 0) && !close(ep) && !close(server);
}

static int check(void) {
    if (!non_socket()) return 17;
    int pair[2], pid = getpid();
    if (socketpair(unix_domain, stream, 0, pair) || !credentials(pair[0], pid) ||
        !credentials(pair[1], pid))
        return 1;
    // Use an abstract address to avoid external files or a stale endpoint.
    unsigned char address[] = {1, 0, 0, 'l', 'x', 'e', 0, 0, 0, 0};
    for (int i = 0; i < 4; ++i) address[6+i] = (unsigned)pid >> (8*i);
    if (!socket_name(pair[0], 0, address, 2) || !socket_name(pair[0], 1, address, 2))
        return 14;
    int server = socket(unix_domain, stream | nonblock, 0);
    if (server < 0 || bind(server, address, sizeof(address)) || listen(server, 4))
        return 2;
    if (syscall(accept_nr, server, 0, 0, cloexec) != -1 || *__errno_location() != 11)
        return 3;
    int child = fork(), status;
    char byte;
    if (!child) {
        close(server);
        close(pair[0]);
        int client = socket(unix_domain, stream, 0);
        if (client < 0 || connect(client, address, sizeof(address)) ||
            !credentials(client, pid) || !credentials(pair[1], pid))
            _exit(4);
        if (write(pair[1], "x", 1) != 1 || read(client, &byte, 1) != 1 || byte != 'y')
            _exit(5);
        _exit(0);
    }
    close(pair[1]);
    if (child < 0 || read(pair[0], &byte, 1) != 1) return 6;
    if (syscall(accept_nr, server, 0, 0, 1) != -1 || *__errno_location() != 22)
        return 7;
    unsigned char out[2] = {0, 42};
    unsigned size = 1;
    int peer = syscall(accept_nr, server, out, &size, cloexec | nonblock);
    if (peer < 0 || size != 2 || out[0] != unix_domain || out[1] != 42 ||
        fcntl(peer, getfd) != 1 || !(fcntl(peer, getfl) & nonblock) ||
        read(peer, &byte, 1) != -1 || *__errno_location() != 11)
        return 8;
    if (!credentials(peer, child) || write(peer, "y", 1) != 1 ||
        waitpid(child, &status, 0) != child || status || !credentials(peer, child))
        return 9;
    close(peer);
    close(pair[0]);
    int client = socket(unix_domain, stream, 0);
    if (client < 0 || connect(client, address, sizeof(address))) return 10;
#ifdef __i386__
    unsigned args[] = {server, 0, 0, cloexec};
    peer = syscall(102, 18, args); // socketcall(SYS_ACCEPT4)
#else
    peer = syscall(accept_nr, server, 0, 0, cloexec);
#endif
    if (peer < 0 || fcntl(peer, getfd) != 1 || (fcntl(peer, getfl) & nonblock))
        return 11;
    if (!socket_name(peer, 0, address, sizeof address) ||
        !socket_name(client, 1, address, sizeof address))
        return 15;
    close(peer);
    close(client);
    close(server);
    if (!tcp_loopback(2)) return 12;
    if (!tcp_loopback(10)) return 13;
    if (!path_names()) return 16;
    puts("LXE_ACCEPT4_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
