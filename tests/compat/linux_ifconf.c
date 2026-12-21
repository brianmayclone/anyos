// SPDX-License-Identifier: MIT
// Both Linux ABIs, without a guest libc. The kernel must respect the
// caller's pointer width and stride even for a short ifconf buffer.
#ifdef __i386__
enum { SOCKET = 359, IOCTL = 54, WRITE = 4, EXIT = 1 };
#else
enum { SOCKET = 41, IOCTL = 16, WRITE = 1, EXIT = 60 };
#endif
struct request { char name[16]; union { unsigned char addr[16]; long pad[3]; int index; } u; };
struct config { int len; struct request *buf; };
_Static_assert(sizeof(struct request) == (sizeof(long) == 4 ? 32 : 40), "ifreq");
_Static_assert(sizeof(struct config) == 2 * sizeof(long), "ifconf");

static long sys(long nr, long a, long b, long c) {
#ifdef __i386__
    __asm__ volatile ("int $0x80" : "+a"(nr) : "b"(a), "c"(b), "d"(c) : "memory", "cc");
#else
    __asm__ volatile ("syscall" : "+a"(nr) : "D"(a), "S"(b), "d"(c)
                      : "rcx", "r11", "memory", "cc");
#endif
    return nr;
}
#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
#define QUERY(cmd, addr) sys(IOCTL, fd, cmd, (long)(addr))

static int verify(void) {
    long fd = sys(SOCKET, 2, 2, 0);
    CHECK(fd >= 0);
    struct request records[8] = {0};
    struct config conf = {0};
    CHECK(!QUERY(0x8912, &conf) && conf.len >= (int)sizeof(*records));
    CHECK(conf.len % sizeof(*records) == 0);
    conf.buf = records;
    conf.len = sizeof(*records) - 1;
    CHECK(!QUERY(0x8912, &conf) && conf.len == 0 && !records[0].name[0]);
    records[1].name[0] = '!';
    conf.len = sizeof(*records) + 1;
    CHECK(!QUERY(0x8912, &conf) && conf.len == sizeof(*records) && records[1].name[0] == '!');
    conf.len = sizeof(records);
    CHECK(!QUERY(0x8912, &conf) && conf.len > 0 && conf.len <= (int)sizeof(records));
    int found = 0;
    for (unsigned i = 0; i < conf.len / sizeof(*records); ++i) {
        struct request r = records[i];
        CHECK(r.u.addr[0] == 2 && !r.u.addr[1]);
        CHECK(!QUERY(0x8933, &r) && r.u.index > 0);
        r.name[0] = 0;
        CHECK(!QUERY(0x8910, &r));
        CHECK(r.name[0] == records[i].name[0]);
        CHECK(!QUERY(0x8915, &r));
        for (int j = 4; j < 8; ++j) CHECK(r.u.addr[j] == records[i].u.addr[j]);
        if (r.u.addr[4] == 127 && r.u.addr[7] == 1) {
            CHECK(!QUERY(0x891b, &r) && r.u.addr[4] == 255 && !r.u.addr[5]);
            CHECK(!QUERY(0x8913, &r) && (r.u.addr[0] & 8));
            found = 1;
        }
    }
    CHECK(found);
    conf.buf = (void *)-1;
    CHECK(QUERY(0x8912, &conf) == -14);
    CHECK(QUERY(0x8912, 0) == -14);
    return 0;
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    int error = verify();
    static const char ok[] = "LXE_IFCONF_OK\n";
    if (!error) sys(WRITE, 1, (long)ok, sizeof(ok) - 1);
    sys(EXIT, error, 0, 0);
}
