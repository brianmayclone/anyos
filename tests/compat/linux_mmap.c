// Regression for glibc's integer fd ABI, Linux exec credentials and
// decommit of pages reserved before the allocator requests write access.
#define _GNU_SOURCE
#include <fcntl.h>
#include <errno.h>
#include <sched.h>
#include <signal.h>
#include <grp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/mman.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/sysinfo.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)

static void guard_fault(int sig) {
    _exit(sig == SIGSEGV ? 77 : 1);
}

static long anon_kb(void) {
    char text[4096];
    int fd = open("/proc/self/status", O_RDONLY);
    if (fd < 0) return -1;
    ssize_t n = read(fd, text, sizeof(text) - 1);
    close(fd);
    if (n <= 0) return -1;
    text[n] = 0;
    char *rss = strstr(text, "VmRSS:"), *anon = strstr(text, "RssAnon:");
    char *file = strstr(text, "RssFile:"), *shmem = strstr(text, "RssShmem:");
    if (!rss || !anon || !file || !shmem || !strstr(text, "VmSwap:")) return -1;
    long a = atol(anon + 8);
    if (atol(rss + 6) != a + atol(file + 8) + atol(shmem + 9)) return -1;
    return a;
}

// Two unrelated opens of a large library should cost one copy of its
// contents, plus page tables. The last, short page must never leak bytes.
static int private_files(void) {
    enum { full = 8 * 1024 * 1024, len = full + 3, page = 4096 };
    char name[] = "/tmp/private-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0);
    unsigned char buf[64 * 1024];
    for (unsigned i = 0; i < full; i += sizeof(buf)) {
        memset(buf, 1 + i / sizeof(buf), sizeof(buf));
        CHECK(write(fd, buf, sizeof(buf)) == sizeof(buf));
    }
    CHECK(write(fd, "END", 3) == 3);
    int ro = open(name, O_RDONLY);
    CHECK(ro >= 0);
    unsigned char *a = mmap(NULL, len, PROT_READ, MAP_PRIVATE, fd, 0);
    CHECK(a != MAP_FAILED && a[0] == 1 && a[full - 1] == 128);
    struct sysinfo before, after;
    CHECK(sysinfo(&before) == 0);
    unsigned char *b = mmap(NULL, len, PROT_READ | PROT_WRITE, MAP_PRIVATE, ro, 0);
    CHECK(b != MAP_FAILED && b != a);
    CHECK(sysinfo(&after) == 0);
    // On larger systems the second read admits the file to the clean
    // block cache. Distinguish those reclaimable buffers from mapped pages.
    CHECK(before.mem_unit && after.mem_unit == before.mem_unit);
    long delta = ((long)before.freeram - (long)after.freeram) * before.mem_unit;
    long buffers = ((long)after.bufferram - (long)before.bufferram) * before.mem_unit;
    printf("private second map cost %ld KiB, block buffers %+ld KiB\n",
           (delta - buffers) / 1024, buffers / 1024);
    CHECK(delta - buffers < full / 2);
    // Repeat with a warm cache and enforce the raw free-memory limit too.
    CHECK(sysinfo(&before) == 0);
    unsigned char *c = mmap(NULL, len, PROT_READ, MAP_PRIVATE, ro, 0);
    CHECK(c != MAP_FAILED && c != b && c != a && !memcmp(c, a, len));
    CHECK(sysinfo(&after) == 0);
    delta = ((long)before.freeram - (long)after.freeram) * before.mem_unit;
    printf("private warm map cost %ld KiB\n", delta / 1024);
    CHECK(delta < full / 2 && !munmap(c, len));
    CHECK(!memcmp(a, b, len) && b[full + 3] == 0);
    b[page] = 'B';
    CHECK(a[page] == 1 && b[page] == 'B');
    CHECK(mprotect(a, page, PROT_NONE) == 0);
    CHECK(mprotect(a, page, PROT_READ | PROT_WRITE) == 0);
    a[0] = 'A';
    CHECK(b[0] == 1 && a[0] == 'A');

    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        unsigned char *offset = mmap(NULL, len - page, PROT_READ | PROT_WRITE,
                                     MAP_PRIVATE, ro, page);
        if (offset == MAP_FAILED || offset[0] != 1 || offset[page] != 1)
            _exit(1);
        b[page * 2] = 'C';
        offset[0] = 'X';
        _exit(b[page * 2] == 'C' && a[page * 2] == 1 && offset[page] == 1 &&
              a[page] == 1 && b[page] == 'B' ? 0 : 1);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(b[page * 2] == 1);
    CHECK(pwrite(fd, "NEW", 3, page * 2) == 3);
    CHECK(mmap(a, len, PROT_READ | PROT_EXEC, MAP_PRIVATE | MAP_FIXED, ro, 0) == a);
    CHECK(a[0] == 1 && a[page] == 1 && !memcmp(a + page * 2, "NEW", 3));
    CHECK(b[page * 2] == 1 && !memcmp(a + full, "END", 3));
    CHECK(munmap(a, len) == 0);
    // The exclusive-write fast path must remove the old immutable hint.
    b[page * 3] = 'D';
    a = mmap(NULL, len, PROT_READ, MAP_PRIVATE, ro, 0);
    CHECK(a != MAP_FAILED && a[page * 3] == 1 && b[page * 3] == 'D');
    CHECK(close(fd) == 0 && close(ro) == 0 && unlink(name) == 0);
    CHECK(a[page * 2] == 'N' && b[page * 2] == 1);
    CHECK(munmap(a, len) == 0 && munmap(b, len) == 0);
    puts("PRIVATE FILE COW PASS");
    return 0;
}

static int growing_file(void) {
    char name[] = "/tmp/pwrite-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && ftruncate(fd, 16384) == 0);
    CHECK(pwrite(fd, "AB", 2, 8191) == 2);
    volatile unsigned char *view = mmap(NULL, 4096, PROT_READ, MAP_SHARED, fd, 4096);
    CHECK(view != MAP_FAILED && view[4095] == 'A');
    view = mremap((void *)view, 4096, 8192, MREMAP_MAYMOVE);
    CHECK(view != MAP_FAILED && view[4095] == 'A' && view[4096] == 'B');
    int writer = dup(fd);
    CHECK(writer >= 0 && pwrite(writer, "CD", 2, 8191) == 2);
    CHECK(view[4095] == 'C' && view[4096] == 'D');
    CHECK(munmap((void *)view, 8192) == 0);
    CHECK(close(fd) == 0 && close(writer) == 0 && unlink(name) == 0);
    puts("PWRITE AND MREMAP PASS");
    return 0;
}

// The producer and consumer of a duplex stream may each need a large
// region at the same time. A failed resize must leave both channels intact.
static int shm_quota(void) {
    char first[] = "/dev/shm/source-XXXXXX", second[] = "/dev/shm/reply-XXXXXX";
    int a = mkstemp(first), b = mkstemp(second);
    CHECK(a >= 0 && b >= 0);
    struct statfs before, used, after;
    CHECK(fstatfs(a, &before) == 0 && before.f_type == 0x01021994 && before.f_bsize == 4096);
    const off_t size = (25 << 20) + 16;
    const unsigned long blocks = (size + 4095) / 4096;
    CHECK(before.f_bfree >= blocks * 2);
    CHECK(ftruncate(a, size) == 0 && ftruncate(b, size) == 0);
    CHECK(fstatfs(b, &used) == 0 && before.f_bfree - used.f_bfree == blocks * 2);
    CHECK(pwrite(a, "L", 1, size-1) == 1 && pwrite(b, "R", 1, size-1) == 1);
    CHECK(ftruncate(b, before.f_blocks * before.f_bsize) == -1 && errno == ENOSPC);
    char byte;
    CHECK(lseek(b, 0, SEEK_END) == size);
    CHECK(pread(a, &byte, 1, size-1) == 1 && byte == 'L');
    CHECK(pread(b, &byte, 1, size-1) == 1 && byte == 'R');
    CHECK(unlink(first) == 0 && unlink(second) == 0 && close(a) == 0 && close(b) == 0);
    CHECK(statfs("/dev/shm", &after) == 0 && after.f_bfree == before.f_bfree);
    puts("SHM DUPLEX QUOTA PASS");
    return 0;
}

// An IPC peer can open by name after the producer closes its descriptor.
// Neither peer calls msync. A new generation must remain independent.
static int named_shm(void) {
    char name[] = "/dev/shm/named-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && ftruncate(fd, 8193) == 0);
    volatile unsigned char *p = mmap(NULL, 8193, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    CHECK(p != MAP_FAILED && close(fd) == 0);
    p[4103] = 77;
    p[8192] = 13;
    int pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        // Discard the inherited VMA before opening an independent description.
        if (munmap((void *)p, 8193)) _exit(10);
        int peer = open(name, O_RDWR);
        if (peer < 0) _exit(11);
        volatile unsigned char *q = mmap(NULL, 4097, PROT_READ | PROT_WRITE, MAP_SHARED, peer, 4096);
        if (q == MAP_FAILED || q[7] != 77 || q[4096] != 13) _exit(12);
        q[7] = 91;
        if (pwrite(peer, "Z", 1, 8192) != 1 || q[4096] != 'Z') _exit(13);
        if (close(peer) || munmap((void *)q, 4097)) _exit(14);
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(p[4103] == 91 && p[8192] == 'Z');
    int reader = open(name, O_RDONLY);
    CHECK(reader >= 0);
    volatile unsigned char *r = mmap(NULL, 4097, PROT_READ, MAP_SHARED, reader, 4096);
    CHECK(r != MAP_FAILED && r[7] == 91);
    CHECK(mprotect((void *)r, 4097, PROT_READ | PROT_WRITE) == -1 && errno == EACCES);
    CHECK(unlink(name) == 0);
    int replacement = open(name, O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(replacement >= 0 && ftruncate(replacement, 8193) == 0);
    p[4103] = 51;
    unsigned char byte;
    CHECK(r[7] == 51 && pread(reader, &byte, 1, 4103) == 1 && byte == 51);
    CHECK(pread(replacement, &byte, 1, 4103) == 1 && byte == 0);
    CHECK(close(replacement) == 0 && unlink(name) == 0 && close(reader) == 0);
    CHECK(munmap((void *)r, 4097) == 0 && munmap((void *)p, 8193) == 0);
    puts("NAMED SHM PASS");
    return 0;
}

static int size_after_unlink(void) {
    char name[] = "/dev/shm/ipc-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0);
    int ro = open(name, O_RDONLY);
    CHECK(ro >= 0 && unlink(name) == 0);
    int other = open(name, O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(other >= 0 && write(other, "X", 1) == 1);
    CHECK(ftruncate(fd, 8192) == 0);
    unsigned char *p = mmap(NULL, 8192, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    CHECK(p != MAP_FAILED && p[0] == 0 && p[8191] == 0);
    p[8191] = 'Z';
    char v;
    CHECK(pread(ro, &v, 1, 8191) == 1 && v == 'Z');
    CHECK(pread(other, &v, 1, 0) == 1 && v == 'X');
    CHECK(close(fd) == 0 && close(ro) == 0 && close(other) == 0);
    CHECK(p[8191] == 'Z' && munmap(p, 8192) == 0 && unlink(name) == 0);
    puts("SHM RESIZE AFTER UNLINK PASS");
    return 0;
}

static int large_unlink(void) {
    // Too large to be kept in memory. Its descriptors go on with the data on
    // the disk, and the name is free for another file.
    const off_t size = (128LL << 20) + 1;
    char name[] = "/tmp/unlink-large-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && ftruncate(fd, size) == 0);
    CHECK(pwrite(fd, "Z", 1, size - 1) == 1);
    int reader = open(name, O_RDONLY);
    CHECK(reader >= 0 && unlink(name) == 0);
    CHECK(open(name, O_RDONLY) == -1 && errno == ENOENT);
    int other = open(name, O_RDWR | O_CREAT | O_EXCL, 0600);
    CHECK(other >= 0 && pwrite(other, "X", 1, size - 1) == 1);
    char c = 0;
    CHECK(lseek(reader, 0, SEEK_END) == size);
    CHECK(pread(reader, &c, 1, size - 1) == 1 && c == 'Z');
    CHECK(pwrite(fd, "Y", 1, 4153) == 1);
    CHECK(pread(reader, &c, 1, 4153) == 1 && c == 'Y');
    CHECK(pread(other, &c, 1, 4153) == 1 && c == 0);
    CHECK(close(reader) == 0 && close(fd) == 0 && close(other) == 0 && unlink(name) == 0);
    return 0;
}

static int unlinked_shm(void) {
    char name[] = "/dev/shm/shared-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0);
    int ro = open(name, O_RDONLY);
    CHECK(ro >= 0 && ftruncate(fd, 8192) == 0);
    CHECK(pwrite(fd, "A", 1, 4153) == 1 && unlink(name) == 0);
    CHECK(open(name, O_RDONLY) == -1 && errno == ENOENT);
    int other = open(name, O_RDWR | O_CREAT | O_EXCL, 0600);
    CHECK(other >= 0 && pwrite(other, "X", 1, 4153) == 1);
    volatile unsigned char *rw = mmap(NULL, 8192, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    CHECK(rw != MAP_FAILED && rw[4153] == 'A');
    rw[4153] = 'B';
    CHECK(mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, ro, 4096) == MAP_FAILED && errno == EACCES);
    volatile unsigned char *r = mmap(NULL, 4096, PROT_READ, MAP_SHARED, ro, 4096);
    CHECK(r != MAP_FAILED && r[57] == 'B');
    char v = 0;
    CHECK(pread(ro, &v, 1, 4153) == 1 && v == 'B');
    int pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        volatile unsigned char *second = mmap(NULL, 4096, PROT_READ, MAP_SHARED, ro, 4096);
        if (second == MAP_FAILED || second[57] != 'B') _exit(1);
        rw[4153] = 'C';
        _exit(second[57] != 'C');
    }
    int status;
    CHECK(close(ro) == 0 && close(fd) == 0);
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(r[57] == 'C' && munmap((void *)rw, 8192) == 0);
    CHECK(r[57] == 'C' && munmap((void *)r, 4096) == 0);
    CHECK(pread(other, &v, 1, 4153) == 1 && v == 'X');
    CHECK(close(other) == 0 && unlink(name) == 0);
    puts("SHM UNLINK PASS");
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 1) {
        CHECK(setgroups(0, NULL) == 0);
        CHECK(setgid(1000) == 0 && setuid(1000) == 0);
        // The guest has 6 GiB, and the loader eagerly backs PT_LOAD.
        // A failed 8 GiB request must leave our old executable intact.
        CHECK(execl("/opt/reserve", "/opt/reserve", (char *)NULL) == -1 && errno == ENOMEM);
        // Browser helpers relaunch the current executable by procfs link.
        execl("/proc/self/exe", "alias", "check", (char *)NULL);
        perror("execl");
        return 1;
    }
    CHECK(argc == 2 && !strcmp(argv[0], "alias") && !strcmp(argv[1], "check"));
    CHECK(getuid() == 1000 && getgid() == 1000);
    CHECK(getauxval(AT_UID) == getuid() && getauxval(AT_EUID) == geteuid());
    CHECK(getauxval(AT_GID) == getgid() && getauxval(AT_EGID) == getegid());
    errno = 0;
    CHECK(getauxval(AT_SECURE) == 0 && errno == 0);
    CHECK(getgroups(0, NULL) == 0);
    char name[] = "/dev/shm/mapping-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0);
    CHECK(ftruncate(fd, 4096) == 0);
    uint64_t reg = (UINT64_C(5) << 32) | (unsigned) fd;
    unsigned char *p = (void *)syscall(SYS_mmap, NULL, 4096, PROT_READ | PROT_WRITE,
                                       MAP_SHARED, reg, 0);
    CHECK(p != MAP_FAILED);
    p[139] = 71;
    CHECK(msync(p, 4096, MS_SYNC) == 0);
    CHECK(munmap(p, 4096) == 0);
    unsigned char byte = 0;
    CHECK(pread(fd, &byte, 1, 139) == 1 && byte == 71);
    CHECK(close(fd) == 0 && unlink(name) == 0);
    p = mmap(NULL, 16384, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, 99, 0);
    CHECK(p != MAP_FAILED);
    CHECK(mprotect(p, 16384, PROT_READ | PROT_WRITE) == 0);
    p[0] = 29;
    p[8192] = 31;
    CHECK(madvise(p, 8192, MADV_DONTNEED) == 0);
    CHECK(p[0] == 0 && p[8192] == 31);
    CHECK(munmap(p, 16384) == 0);
    // A fixed anonymous PROT_NONE replacement decommits the previous
    // contents. Neither end of the V8-sized reservation should be resident.
    const size_t arena = (size_t)4 << 30;
    p = mmap(NULL, arena, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    // Place real leaves on both sides of missing PTs and PDs.
    const size_t offsets[] = {0, (1ul << 21) + 4096, (3ul << 30), arena - 4096};
    for (size_t i = 0; i < sizeof(offsets) / sizeof(*offsets); i++) {
        CHECK(!mprotect(p + offsets[i], 4096, PROT_READ | PROT_WRITE));
        p[offsets[i]] = 77;
    }
    CHECK(mmap(p, arena, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == p);
    for (size_t i = 0; i < sizeof(offsets) / sizeof(*offsets); i++) {
        CHECK(!mincore(p + offsets[i], 4096, &byte) && !(byte & 1));
    }
    pid_t probe = fork();
    CHECK(probe >= 0);
    if (!probe) {
        CHECK(signal(SIGSEGV, guard_fault) != SIG_ERR);
        (void)*(volatile unsigned char *)p;
        _exit(0);
    }
    int status;
    CHECK(waitpid(probe, &status, 0) == probe);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 77);
    CHECK(!mprotect(p, 4096, PROT_READ | PROT_WRITE) && p[0] == 0);
    p[0] = 46;
    CHECK(p[0] == 46 && !munmap(p, arena));
    puts("FIXED RESERVATION PASS");
    // JVM heaps and thread stacks reserve more space than they touch.
    // A replacement must discard the previous bytes and fault independently.
    // A first touch can populate a whole 2 MiB block. Keep the page for
    // uname outside that block so it still needs an independent fault.
    const size_t stack = 2 * 1024 * 1024 + 4096;
    p = mmap(NULL, stack, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    CHECK(!mincore(p, 4096, &byte) && !(byte & 1));
    p[0] = 81;
    CHECK(!mincore(p, 4096, &byte) && (byte & 1));
    CHECK(mmap(p, stack, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED,
               -1, 0) == p);
    CHECK(!mincore(p, 4096, &byte) && !(byte & 1));
    CHECK(p[0] == 0);
    CHECK(!mincore(p + stack - 4096, 4096, &byte) && !(byte & 1));
    CHECK(syscall(SYS_uname, p + stack - 4096) == 0 && p[stack - 4096] == 'L');
    CHECK(!mincore(p + stack - 4096, 4096, &byte) && (byte & 1));
    CHECK(mmap(p, stack, PROT_READ | PROT_WRITE,
               MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_POPULATE, -1, 0) == p);
    CHECK(!mincore(p, 4096, &byte) && (byte & 1) && p[0] == 0);
    CHECK(!munmap(p, stack));
    puts("DEMAND ZERO PASS");
    // /proc/self/status must count resident pages, not reservations.
    long before = anon_kb();
    CHECK(before > 0);
    p = mmap(NULL, stack, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    long reserved = anon_kb();
    CHECK(reserved >= before && reserved < before + 512);
    for (size_t i = 0; i < stack; i += 4096) p[i] = 1;
    CHECK(anon_kb() >= reserved + (long)stack / 1024);
    CHECK(!munmap(p, stack) && anon_kb() < reserved + 512);
    puts("RESIDENT BREAKDOWN PASS");
    // Private namespaces require privileges in the owning user namespace.
    // Their positive cases are exercised by linux_namespace.c.
    CHECK(syscall(SYS_clone, CLONE_NEWPID | SIGCHLD, 0, 0, 0, 0) == -1 && errno == EPERM);
    CHECK(syscall(SYS_clone, CLONE_NEWNS | SIGCHLD, 0, 0, 0, 0) == -1 && errno == EPERM);
    CHECK(syscall(SYS_clone, CLONE_NEWNET | SIGCHLD, 0, 0, 0, 0) == -1 && errno == EPERM);
    CHECK(syscall(SYS_clone, CLONE_NEWUTS | SIGCHLD, 0, 0, 0, 0) == -1 && errno == EPERM);
    CHECK(syscall(SYS_clone, CLONE_NEWIPC | SIGCHLD, 0, 0, 0, 0) == -1 && errno == EPERM);
    // Firefox creates private IPC and sometimes network namespaces in
    // the same operation as NEWUSER. The child cannot rejoin parent IPC.
    int parent_ipc = open("/proc/self/ns/ipc", O_RDONLY);
    CHECK(parent_ipc >= 0);
    for (int i = 0; i < 3; ++i) {
        int flags = CLONE_NEWUSER | CLONE_NEWIPC;
        if (i == 1) flags |= CLONE_NEWNET;
        if (i == 2) flags |= CLONE_NEWUTS;
        probe = syscall(SYS_clone, (i == 2 ? 0 : flags) | SIGCHLD, 0, 0, 0, 0);
        CHECK(probe >= 0);
        if (!probe) {
            if (i == 2) CHECK(unshare(flags) == 0);
            CHECK(setns(parent_ipc, CLONE_NEWIPC) == -1 && errno == EPERM);
            _exit(0);
        }
        CHECK(waitpid(probe, &status, 0) == probe);
        CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    }
    CHECK(close(parent_ipc) == 0);
    puts("PRIVATE IPC PASS");
    // Unsupported namespaces must fail before creating an unisolated child.
    CHECK(syscall(SYS_clone, CLONE_NEWCGROUP | SIGCHLD, 0, 0, 0, 0) == -1 && errno == EINVAL);
    CHECK(shm_quota() == 0 && named_shm() == 0);
    CHECK(private_files() == 0);
    CHECK(growing_file() == 0);
    CHECK(size_after_unlink() == 0);
    CHECK(large_unlink() == 0);
    CHECK(unlinked_shm() == 0);
    puts("LXE_MMAP_OK");
    return 0;
}
