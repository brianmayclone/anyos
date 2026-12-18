// SPDX-License-Identifier: MIT
// Verify the Linux TCP text tables against actual loopback endpoints.
extern int socket(int, int, int);
extern int bind(int, const void *, unsigned);
extern int listen(int, int);
extern int connect(int, const void *, unsigned);
extern int accept(int, void *, unsigned *);
extern int getsockname(int, void *, unsigned *);
extern int open(const char *, int, ...), close(int), dup(int);
extern long read(int, void *, unsigned long), readlink(const char *, char *, unsigned long);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern int sscanf(const char *, const char *, ...);
extern int strcmp(const char *, const char *);
extern char *strchr(const char *, int);
extern unsigned geteuid(void);
extern int puts(const char *);
extern void exit(int) __attribute__((noreturn));

#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
typedef unsigned long long ino;

static ino socket_inode(int fd) {
    char path[64], target[64];
    snprintf(path, sizeof(path), "/proc/self/fd/%d", fd);
    long len = readlink(path, target, sizeof(target) - 1);
    if (len <= 0) return 0;
    target[len] = 0;
    ino id = 0;
    return sscanf(target, "socket:[%llu]", &id) == 1 ? id : 0;
}

static int rows(const char *path, ino inode, const char *local, const char *remote, int state) {
    static char buf[65536];
    int fd = open(path, 0), count = 0;
    if (fd < 0) return -1;
    long used = 0, n;
    while ((n = read(fd, buf + used, sizeof(buf) - 1 - used)) > 0) used += n;
    close(fd);
    if (n < 0 || !used || used == sizeof(buf) - 1) return -1;
    buf[used] = 0;
    char *p = buf;
    while ((p = strchr(p, '\n'))) {
        char src[40], dst[40];
        unsigned kind, owner;
        ino id;
        if (sscanf(++p, " %*u: %39s %39s %x %*s %*s %*s %u %*u %llu",
                   src, dst, &kind, &owner, &id) == 5 && id == inode) {
            if (strcmp(src, local) || strcmp(dst, remote) || kind != (unsigned)state ||
                owner != geteuid()) return -1;
            count++;
        }
    }
    return count;
}

static int loopback(int family) {
    int ipv4 = family == 2;
    const char *path = ipv4 ? "/proc/net/tcp" : "/proc/net/tcp6";
    const char *alias = ipv4 ? "/proc/self/net/tcp" : "/proc/self/net/tcp6";
    const char *ip = ipv4 ? "0100007F" : "00000000000000000000000001000000";
    const char *none = ipv4 ? "00000000:0000" : "00000000000000000000000000000000:0000";
    unsigned char addr[28] = {family}, client_addr[28];
    unsigned len = ipv4 ? 16 : 28;
    if (ipv4) { addr[4] = 127; addr[7] = 1; }
    else addr[23] = 1;
    int server = socket(family, 1, 0), client = socket(family, 1, 0);
    CHECK(server >= 0 && client >= 0);
    CHECK(!bind(server, addr, len) && !listen(server, 2));
    CHECK(!getsockname(server, addr, &len));
    char local[40], remote[40];
    snprintf(local, sizeof(local), "%s:%02X%02X", ip, addr[2], addr[3]);
    ino listener = socket_inode(server);
    CHECK(listener && rows(path, listener, local, none, 10) == 1);
    CHECK(!connect(client, addr, len) && !getsockname(client, client_addr, &len));
    int peer = accept(server, 0, 0);
    CHECK(peer >= 0);
    snprintf(remote, sizeof(remote), "%s:%02X%02X", ip, client_addr[2], client_addr[3]);
    ino a = socket_inode(client), b = socket_inode(peer);
    CHECK(a && b && a != b && a != listener && b != listener);
    CHECK(rows(path, b, local, remote, 1) == 1);
    int copy = dup(client);
    CHECK(copy >= 0 && socket_inode(copy) == a);
    CHECK(rows(alias, a, remote, local, 1) == 1);
    CHECK(!close(client) && rows(path, a, remote, local, 1) == 1);
    close(copy);
    close(peer);
    close(server);
    server = socket(family, 1, 0);
    CHECK(server >= 0 && socket_inode(server) != listener);
    CHECK(rows(path, listener, local, none, 10) == 0);
    close(server);
    return 0;
}

static int check(void) {
    int result = loopback(2);
    if (!result) result = loopback(10);
    if (!result) puts("LXE_PROC_TCP_OK");
    return result;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
