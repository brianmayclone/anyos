// SPDX-License-Identifier: MIT
// Link directly to an i386 libc without requiring multilib development headers.
#ifdef __i386__
// Bookworm i386 large-file ABI. The companion amd64 probe below uses
// the system headers so both programs exercise glibc's public interface.
struct statvfs64 {
    unsigned long f_bsize, f_frsize;
    unsigned long long f_blocks, f_bfree, f_bavail, f_files, f_ffree, f_favail;
    unsigned long f_fsid, unused, f_flag, f_namemax;
    int spare[6];
};
_Static_assert(sizeof(struct statvfs64) == 96, "i386 struct statvfs64");
extern int statvfs64(const char *, struct statvfs64 *);
extern int fstatvfs64(int, struct statvfs64 *);
extern int open(const char *, int, ...);
extern int close(int);
extern int read(int, void *, unsigned);
extern int write(int, const void *, unsigned);
extern int printf(const char *, ...);
extern long syscall(long, ...);
extern int getpid(void);
extern unsigned getuid(void);
extern unsigned getgid(void);
extern int socket(int, int, int);
extern int socketpair(int, int, int, int *);
extern int setsockopt(int, int, int, const void *, unsigned);
extern int getsockopt(int, int, int, void *, unsigned *);
extern int *__errno_location(void);
#define errno (*__errno_location())
struct iovec { void *base; unsigned len; };
struct msghdr {
    void *name;
    unsigned namelen;
    struct iovec *iov;
    unsigned count;
    void *control;
    unsigned controllen;
    int flags;
};
_Static_assert(sizeof(struct msghdr) == 28, "i386 struct msghdr");
struct mmsghdr { struct msghdr msg_hdr; unsigned msg_len; };
_Static_assert(sizeof(struct mmsghdr) == 32, "i386 struct mmsghdr");
extern int sendmsg(int, const struct msghdr *, int);
extern int recvmsg(int, struct msghdr *, int);
#else
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/statvfs.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <unistd.h>
#endif

// Exercise the resolver's socket option without a network or DNS service.
// The LXE IPv4 MTU is 1500. A UDP datagram cannot be sent in pieces.
static int check_udp_errors(void) {
    enum { ip_recverr = 11, msg_errqueue = 0x2000, msg_ctrunc = 8 };
    int fd = socket(2, 2, 0), enabled = 1, state = -1;
    unsigned len = sizeof state;
    if (fd < 0 || setsockopt(fd, 0, ip_recverr, &enabled, sizeof enabled) ||
        getsockopt(fd, 0, ip_recverr, &state, &len) || len != 4 || state != 1)
        return 40;
    unsigned char peer[16] = {2, 0, 0x23, 0x45, 127, 0, 0, 1};
    char payload[1472] = {0};
    struct iovec pieces[] = {{payload, sizeof payload}, {"!", 1}};
    struct msghdr tx = {peer, sizeof peer, pieces, 2, 0, 0, 0};
    if (sendmsg(fd, &tx, 0) != -1 || errno != 90 || sendmsg(fd, &tx, 0) != -1 || errno != 90)
        return 41;
    struct {
        unsigned long length;
        int level, type, error;
        unsigned char origin, kind, code, padding;
        unsigned info, data;
        unsigned char offender[16];
    } ctrl = {0};
    unsigned char addr[16] = {0};
    struct msghdr rx = {addr, sizeof addr, 0, 0, &ctrl, sizeof ctrl, 0};
    if (recvmsg(fd, &rx, msg_errqueue) || ctrl.length != sizeof ctrl ||
        ctrl.level || ctrl.type != ip_recverr || ctrl.error != 90 ||
        ctrl.origin != 1 || ctrl.info != 1500 || addr[3] != 0x45 || addr[4] != 127)
        return 42;
    struct msghdr truncated = {0};
    if (recvmsg(fd, &truncated, msg_errqueue))
        return 43;
#ifdef __i386__
    int flags = truncated.flags;
#else
    int flags = truncated.msg_flags;
#endif
    if (flags != (msg_errqueue | msg_ctrunc) ||
        recvmsg(fd, &rx, msg_errqueue) != -1 || errno != 11)
        return 44;
    enabled = 0;
    if (sendmsg(fd, &tx, 0) != -1 || errno != 90 ||
        setsockopt(fd, 0, ip_recverr, &enabled, sizeof enabled) ||
        recvmsg(fd, &rx, msg_errqueue) != -1 || errno != 11 || close(fd))
        return 45;
    return 0;
}

// Like a D-Bus client, send an explicit ucred with the initial NUL byte.
// Rejected control data must not enqueue even a single byte on the stream.
static int check_credentials(void) {
    int pair[2], yes = 1;
    enum { unix_domain = 1, stream = 1, socket_level = 1, passcred = 16,
           deny = 1, invalid = 22, dontwait = 0x40, nosignal = 0x4000 };
    if (socketpair(unix_domain, stream, 0, pair) ||
        setsockopt(pair[1], socket_level, passcred, &yes, sizeof yes))
        return 60;
    struct credentials {
        unsigned long length;
        int level, kind;
        unsigned id[3];
    } cred = {sizeof(long) + 20, socket_level, 2, {getpid(), getuid(), getgid()}};
    struct iovec byte = {"!", 1};
    struct msghdr tx = {0, 0, &byte, 1, &cred, sizeof cred, 0};
    for (int i = 0; i < 3; ++i) {
        ++cred.id[i];
        if (sendmsg(pair[0], &tx, dontwait | nosignal) != -1 || errno != deny)
            return 61 + i;
        --cred.id[i];
    }
    cred.length -= 4;
    if (sendmsg(pair[0], &tx, dontwait) != -1 || errno != invalid)
        return 64;
    cred.length += 4;
    char nul = 0;
    struct iovec payload = {&nul, 1};
    struct msghdr good = {0, 0, &payload, 1, &cred, sizeof cred, 0};
    if (sendmsg(pair[0], &good, dontwait | nosignal) != 1)
        return 65;
    char received = '!';
    struct iovec in = {&received, 1};
    struct credentials peer = {0};
    struct msghdr rx = {0, 0, &in, 1, &peer, sizeof peer, 0};
    if (recvmsg(pair[1], &rx, dontwait) != 1 || received ||
        peer.length != cred.length || peer.level != socket_level || peer.kind != 2 ||
        peer.id[0] != cred.id[0] || peer.id[1] != cred.id[1] || peer.id[2] != cred.id[2])
        return 66;
    // Implicit credentials must also survive a partial stream read.
    if (write(pair[0], "AB", 2) != 2)
        return 68;
    for (int i = 0; i < 2; ++i) {
        peer.id[0] = 0;
        if (recvmsg(pair[1], &rx, dontwait) != 1 || received != 'A' + i ||
            peer.id[0] != cred.id[0] || peer.id[1] != cred.id[1] || peer.id[2] != cred.id[2])
            return 69;
    }
    return close(pair[0]) || close(pair[1]) ? 67 : 0;
}

// A single fd and SCM_CREDENTIALS have different cmsg sizes and
// alignment on the two ABIs. Exercise both i386 entry points explicitly.
static int check_messages(int multiplexed) {
    int credentials = check_credentials();
    if (credentials)
        return credentials;
    int pair[2], yes = 1;
    enum { unix_domain = 1, seqpacket = 5, socket_level = 1, passcred = 16 };
    if (socketpair(unix_domain, seqpacket, 0, pair) ||
        setsockopt(pair[1], socket_level, passcred, &yes, sizeof yes))
        return 30;
    // Two packets followed by an invalid vector must return a partial
    // batch, write only the two lengths, and keep packet boundaries.
    struct iovec parts[] = {{"AB", 2}, {"C", 1}};
    struct mmsghdr batch[] = {
        {{0, 0, parts, 1, 0, 0, 0}, 0},
        {{0, 0, parts + 1, 1, 0, 0, 0}, 0},
        {{0, 0, 0, 1, 0, 0, 0}, 0xabcdef01},
    };
#ifdef __i386__
    unsigned batch_args[] = {pair[0], (unsigned)batch, 3, 0};
    long count = multiplexed ? syscall(102, 20, batch_args) : syscall(345, pair[0], batch, 3, 0);
#else
    long count = sendmmsg(pair[0], batch, 3, 0);
#endif
    char bytes[3];
    if (count != 2 || batch[0].msg_len != 2 || batch[1].msg_len != 1 ||
        batch[2].msg_len != 0xabcdef01 || read(pair[1], bytes, 3) != 2 ||
        bytes[0] != 'A' || bytes[1] != 'B' || read(pair[1], bytes, 3) != 1 || bytes[0] != 'C')
        return 36;
    int file = open("/opt/elf32", 0);
    if (file < 0)
        return 31;
    struct rights {
        unsigned long length;
        int level, kind, fd;
    } send_fd = {sizeof(long) + 12, 1, 1, file};
    struct {
        unsigned long length;
        int level, kind, pid, uid, gid;
        struct rights file;
    } control = {0};
    struct iovec out[] = {{"AB", 2}, {"C", 1}};
    struct msghdr tx = {0, 0, out, 2, &send_fd, sizeof send_fd, 0};
    char dst[4] = "xxx";
    struct iovec in[] = {{dst, 1}, {dst + 1, 2}};
    struct {
        struct msghdr msg;
        unsigned canary;
    } rx = {{0, 0, in, 2, &control, sizeof control, 0}, 0x3210abef};
#ifdef __i386__
    unsigned send_args[] = {pair[0], (unsigned)&tx, 0};
    long sent = multiplexed ? syscall(102, 16, send_args) : syscall(370, pair[0], &tx, 0);
#else
    (void)multiplexed;
    long sent = sendmsg(pair[0], &tx, 0);
#endif
    if (sent != 3 || close(file))
        return 32;
#ifdef __i386__
    unsigned recv_args[] = {pair[1], (unsigned)&rx.msg, 0x40};
    long got = multiplexed ? syscall(102, 17, recv_args) : syscall(372, pair[1], &rx.msg, 0x40);
    unsigned used = rx.msg.controllen;
    int flags = rx.msg.flags;
#else
    long got = recvmsg(pair[1], &rx.msg, 0x40);
    unsigned used = rx.msg.msg_controllen;
    int flags = rx.msg.msg_flags;
#endif
    if (got != 3 || dst[0] != 'A' || dst[1] != 'B' || dst[2] != 'C' || dst[3])
        return 33;
    if (rx.canary != 0x3210abef || flags || used != sizeof control ||
        control.length != sizeof(long) + 20 || control.level != 1 || control.kind != 2 ||
        control.pid <= 0 || control.file.length != send_fd.length ||
        control.file.level != 1 || control.file.kind != 1)
        return 34;
    struct statvfs64 info;
    if (fstatvfs64(control.file.fd, &info) || !info.f_blocks || close(control.file.fd)
        || close(pair[0]) || close(pair[1]))
        return 35;
    return 0;
}

static int check_capacity(void) {
    int udp = check_udp_errors();
    if (udp)
        return udp;
    struct statvfs64 path, handle, proc;
    if (statvfs64("/opt/elf32", &path) || !path.f_blocks || !path.f_bsize ||
        !path.f_frsize || path.f_bfree > path.f_blocks || path.f_bavail > path.f_bfree ||
        path.f_namemax != 255)
        return 20;
    int fd = open("/opt/elf32", 0);
    if (fd < 0 || fstatvfs64(fd, &handle) || close(fd) ||
        handle.f_blocks != path.f_blocks || handle.f_frsize != path.f_frsize ||
        handle.f_fsid != path.f_fsid || handle.f_bavail > handle.f_blocks)
        return 21;
    if (statvfs64("/proc/self/status", &proc) || proc.f_blocks ||
        !statvfs64("/opt/nonexistent-capacity-directory", &proc))
        return 22;
    printf("LXE_SPACE_OK %lu %llu %llu\n", path.f_frsize,
           (unsigned long long)path.f_blocks, (unsigned long long)path.f_bavail);
    return 0;
}

#ifndef __i386__
int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "--tls-child"))
        return 43;
    int messages = check_messages(0);
    return messages ? messages : check_capacity();
}
#else
extern int puts(const char *);
extern int snprintf(char *, unsigned, const char *, ...);
extern int memcmp(const void *, const void *, unsigned);
extern int getppid(void);
extern int fork(void);
extern int execl(const char *, const char *, ...);
extern int usleep(unsigned);
extern int waitpid(int, int *, int);
extern void _exit(int) __attribute__((noreturn));
extern int sched_yield(void);
extern void *malloc(unsigned);
extern void free(void *);
extern void exit(int) __attribute__((noreturn));
typedef unsigned long pthread_t;
extern int pthread_create(pthread_t *, const void *, void *(*)(void *), void *);
extern int pthread_join(pthread_t, void **);

static __thread volatile int marker = 37;
static unsigned short initial_gs;

// SWAPGS alone can preserve the TLS data while leaving the selector that
// glibc uses for the next CLONE_SETTLS pointing at another task's segment.
static unsigned short tls_selector(void) {
    unsigned short selector;
    __asm__ volatile ("mov %%gs,%0" : "=r"(selector) :: "memory");
    return selector;
}

// Exercise the direct symlink and the directory-relative symlinkat ABI.
// The target string must survive unchanged and resolve from the link's
// directory even when the caller's working directory differs.
static int check_links(void) {
    char name[48], path[64], bytes[32];
    static const char target[] = "../opt/elf32";
    snprintf(name, sizeof name, "lxe-elf-link-%d", getpid());
    snprintf(path, sizeof path, "/tmp/%s", name);
    int dir = open("/tmp", 0x10000); // O_DIRECTORY
    if (dir < 0)
        return 50;
    for (int relative = 0; relative < 2; ++relative) {
        long rc = relative ? syscall(304, target, dir, name) : syscall(83, target, path);
        if (rc)
            return 51 + relative;
        long len = syscall(305, dir, name, bytes, sizeof bytes);
        if (len != sizeof target - 1 || memcmp(bytes, target, len))
            return 53;
        int file = open(path, 0);
        if (file < 0 || read(file, bytes, 4) != 4 || memcmp(bytes, "\177ELF", 4) || close(file))
            return 54;
        if (syscall(301, dir, name, 0))
            return 55;
    }
    return close(dir) ? 56 : 0;
}

static void *worker(void *data) {
    volatile unsigned char *p = data;
    if (marker != 37 || p[32767] != 42)
        return 0;
    marker = 99;
    p[32767] = 17;
    for (int i = 0; i < 10; ++i) {
        if (sched_yield() || marker != 99 || tls_selector() != initial_gs)
            return 0;
    }
    return data;
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    initial_gs = tls_selector();
    if (!initial_gs || initial_gs == 0x23)
        exit(57);
    int links = check_links();
    if (links)
        exit(links);
    for (int multiplexed = 0; multiplexed < 2; ++multiplexed) {
        int messages = check_messages(multiplexed);
        if (messages)
            exit(messages);
    }
    int capacity = check_capacity();
    if (capacity)
        exit(capacity);
    if (marker != 37 || getpid() < 1)
        exit(11);
    volatile unsigned char *p = malloc(32768);
    if (!p)
        exit(12);
    p[32767] = 42;
    marker = 19;
    for (int i = 0; i < 10; ++i) {
        if (sched_yield() || marker != 19 || p[32767] != 42)
            exit(13);
    }
    int parent = getpid();
    int child = fork();
    if (child < 0)
        exit(14);
    if (child == 0) {
        if (getppid() != parent || getpid() == parent || marker != 19 || p[32767] != 42)
            _exit(15);
        marker = 23;
        p[32767] = 9;
        if (sched_yield() || marker != 23 || p[32767] != 9)
            _exit(16);
        _exit(43);
    }
    int status = 0;
    if (waitpid(child, &status, 0) != child || status != (43 << 8)
        || marker != 19 || p[32767] != 42)
        exit(17);
    // Alternate a 64-bit exec with 32-bit thread creation. Both a delayed
    // return from the timer and a yield must restore the original selector.
    for (int i = 0; i < 20; ++i) {
        child = fork();
        if (child == 0) {
            execl("/opt/space64", "space64", "--tls-child", (void *)0);
            _exit(58);
        }
        if (child < 0 || waitpid(child, &status, 0) != child || status != (43 << 8))
            exit(59);
        if (usleep(3000) || sched_yield() || tls_selector() != initial_gs)
            exit(60);
        pthread_t thread;
        void *result = 0;
        p[32767] = 42;
        if (pthread_create(&thread, 0, worker, (void *)p))
            exit(18);
        if (pthread_join(thread, &result) || result != p || marker != 19 ||
            p[32767] != 17 || tls_selector() != initial_gs)
            exit(19);
    }
    free((void *)p);
    puts("LXE_I386_LIBC_OK");
    exit(0);
}
#endif
