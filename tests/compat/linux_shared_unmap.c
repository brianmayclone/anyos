// SPDX-License-Identifier: MIT
// One thread takes a shared file mapping away while another one ends or writes
// it back with msync(). The program goes on, the file gets every store made
// before, and nothing of what comes to the same address afterwards.
//
// Without a C library, so that the same source is the 64-bit and the 32-bit
// test. Build with cc [-m32] -static -O2 -nostdlib -ffreestanding -fno-pie
// -no-pie -fno-stack-protector -fno-builtin. Run with the folder for two files
// and, for a single step, its sign. The words speed and msync measure instead.

typedef unsigned char u8;
typedef unsigned long ulong;

#ifdef __x86_64__
#define NAME "linux_shared_unmap"
enum { OPEN = 2, CLOSE = 3, MUNMAP = 11, PREAD = 17, MSYNC = 26, EXIT = 60, TRUNCATE = 77, UNLINK = 87, RENAME = 82,
       MMAP = 9, WRITE = 1, FUTEX = 202, CLOCK = 228, EXIT_GROUP = 231, CLONE = 56, MREMAP = 25, FORK = 57, WAIT4 = 61, KILL = 62 };
static long call(long n, long a, long b, long c, long d, long e, long f) {
    register long r10 __asm__("r10") = d, r8 __asm__("r8") = e, r9 __asm__("r9") = f;
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9)
                     : "rcx", "r11", "memory");
    return r;
}
static long pread_(int fd, void *to, long n, long at) { return call(PREAD, fd, (long)to, n, at, 0, 0); }
// The new thread pops its function and the argument from its own stack.
__attribute__((naked)) static long start(__attribute__((unused)) long flags, __attribute__((unused)) void *stack,
                                         __attribute__((unused)) int *tid) {
    __asm__("mov %rdx, %r10\n mov $56, %eax\n xor %r8, %r8\n syscall\n test %rax, %rax\n jz 1f\n ret\n"
            "1: pop %rax\n pop %rdi\n call *%rax\n xor %edi, %edi\n mov $60, %eax\n syscall\n hlt");
}
#else
#define NAME "linux_shared_unmap32"
enum { OPEN = 5, CLOSE = 6, MUNMAP = 91, PREAD = 180, MSYNC = 144, EXIT = 1, TRUNCATE = 93, UNLINK = 10, RENAME = 38,
       MMAP = 192, WRITE = 4, FUTEX = 240, CLOCK = 265, EXIT_GROUP = 252, CLONE = 120, MREMAP = 163, FORK = 2, WAIT4 = 114, KILL = 37 };
static long call(long n, long a, long b, long c, long d, long e, long f) {
    long args[2] = { n, f }, r;
    __asm__ volatile("push %%ebp\n mov 4(%%eax), %%ebp\n mov (%%eax), %%eax\n int $0x80\n pop %%ebp"
                     : "=a"(r) : "0"(args), "b"(a), "c"(b), "d"(c), "S"(d), "D"(e) : "memory");
    return r;
}
static long pread_(int fd, void *to, long n, long at) { return call(PREAD, fd, (long)to, n, at, 0, 0); }
__attribute__((naked)) static long start(__attribute__((unused)) long flags, __attribute__((unused)) void *stack,
                                         __attribute__((unused)) int *tid) {
    __asm__("push %ebx\n push %esi\n push %edi\n mov 16(%esp), %ebx\n mov 20(%esp), %ecx\n mov 24(%esp), %edi\n"
            "mov %edi, %edx\n xor %esi, %esi\n mov $120, %eax\n int $0x80\n test %eax, %eax\n jz 1f\n"
            "pop %edi\n pop %esi\n pop %ebx\n ret\n"
            "1: pop %eax\n call *%eax\n xor %ebx, %ebx\n mov $1, %eax\n int $0x80\n hlt");
}
#endif

enum { PAGE = 4096, PAGES = 64, SIZE = PAGES * PAGE, ROUNDS = 1000, ENOMEM = 12, ENOSYS = 38 };
enum { RW = 3, SHARED = 1, PRIVATE = 2, FIXED = 16, ANONYMOUS = 32 };
// VM, FS, FILES, SIGHAND, THREAD, SYSVSEM, CHILD_CLEARTID
enum { THREAD_FLAGS = 0x250f00 };

static int failed_round;
static void print(const char *s) {
    long n = 0;
    while (s[n]) n++;
    call(WRITE, 1, (long)s, n, 0, 0, 0);
}
static void number(long n) {
    char s[24], *p = s + sizeof s - 1;
    *p = 0;
    do *--p = '0' + n % 10; while (n /= 10);
    print(p);
}
__attribute__((noreturn)) static void leave(int code) { for (;;) call(EXIT_GROUP, code, 0, 0, 0, 0, 0); }
#define CHECK(x) do { if (!(x)) { print(NAME ": FAIL line "); number(__LINE__); print(" round "); \
    number(failed_round); print(": " #x "\n"); leave(1); } } while (0)

static int refused(long r) { return (ulong)r > (ulong)-4096; }
static ulong now(void) {
    long t[2];
    call(CLOCK, 1, (long)t, 0, 0, 0, 0);
    return (ulong)t[0] * 1000000 + t[1] / 1000;
}
static u8 *map(long at, long size, int flags, int fd) {
    long p = call(MMAP, at, size, RW, flags, fd, 0);
    CHECK(!refused(p));
    return (u8 *)p;
}
static void fill(u8 *p, long size, u8 value) {
    for (long i = 0; i < size; i += 8) {
        *(volatile unsigned *)(p + i) = value * 0x01010101u;
        *(volatile unsigned *)(p + i + 4) = value * 0x01010101u;
    }
}

static long stacks[2][4096] __attribute__((aligned(16)));
static volatile int tids[2];
static void begin(int i, void (*run)(void *), void *arg) {
    long *top = stacks[i] + 4096 - 4;
    top[0] = (long)run;
    top[1] = (long)arg;
    tids[i] = 1;
    CHECK(!refused(start(THREAD_FLAGS, top, (int *)&tids[i])));
}
// As pthread_join does it.
static void join(int i) {
    while (tids[i]) call(FUTEX, (long)&tids[i], 0, 1, 0, 0, 0);
}

static u8 *area, want;
static volatile int ready, stop, answer;
static u8 data[SIZE];
static const char *paths[2];

static int create(const char *path, long size) {
    int fd = call(OPEN, (long)path, 02 | 0100 | 01000, 0600, 0, 0, 0);
    CHECK(fd >= 0 && !refused(call(TRUNCATE, fd, size, 0, 0, 0, 0)));
    return fd;
}
static void holds(int fd, u8 value, int line) {
    CHECK(pread_(fd, data, SIZE, 0) == SIZE);
    for (int i = 0; i < SIZE; i++) {
        if (data[i] == value) continue;
        print("called from line "); number(line); print(", byte "); number(i);
        print(" is "); number(data[i]); print(" and not "); number(value); print("\n");
        CHECK(!"the file has what was stored");
    }
}

static void store(void *arg) { (void)arg; fill(area, SIZE, want); }
static void write_back(void *arg) {
    (void)arg;
    ready = 1;
    while (!stop) {
        long r = call(MSYNC, (long)area, SIZE, 1, 0, 0, 0);
        if (r && r != -ENOMEM) answer = -r;
        if (r == -ENOMEM) break;
    }
}
static void store_and_wait(void *arg) {
    (void)arg;
    fill(area, SIZE, want);
    ready = 1;
    while (!stop) __asm__ volatile("pause");
}

// What a thread stored is in the file once it has been joined.
static void after_join(int fd) {
    for (int round = 0; round < ROUNDS; round++) {
        failed_round = round;
        area = map(0, SIZE, SHARED, fd);
        want = 1 + round % 200;
        begin(0, store, 0);
        join(0);
        // Before the unmap, which writes back itself.
        if (round % 8 == 0) holds(fd, want, __LINE__);
        CHECK(!call(MUNMAP, (long)area, SIZE, 0, 0, 0, 0));
    }
}

// kind 0: nothing follows, 1: other memory, 2: another file at the address
static void against(int fd, int other, int kind, int ends) {
    for (int round = 0; round < ROUNDS / 2; round++) {
        failed_round = round;
        u8 *p = area = map(0, SIZE, SHARED, fd);
        want = 1 + round % 100;
        ready = stop = answer = 0;
        if (ends) {
            // The thread has changed pages to write back while it ends.
            begin(0, store_and_wait, 0);
            while (!ready) __asm__ volatile("pause");
            stop = 1;
        } else {
            fill(p, SIZE, want);
            begin(0, write_back, 0);
            while (!ready) __asm__ volatile("pause");
        }
        for (volatile int i = 0; i < round % 50 * 400; i++);
        if (kind == 0) {
            CHECK(!call(MUNMAP, (long)p, SIZE, 0, 0, 0, 0));
        } else {
            u8 *q = kind == 1 ? map((long)p, SIZE, PRIVATE | ANONYMOUS | FIXED, -1)
                              : map((long)p, SIZE, SHARED | FIXED, other);
            CHECK(q == p);
            fill(q, SIZE, 101 + round % 100);
            if (kind == 2) {
                stop = 1;
                join(0);
            }
            CHECK(!call(MUNMAP, (long)q, SIZE, 0, 0, 0, 0));
        }
        stop = 1;
        join(0);
        CHECK(answer == 0);
        holds(fd, want, __LINE__);
        if (kind == 2) holds(other, 101 + round % 100, __LINE__);
    }
}

// A store while another thread writes the page back is not lost.
static void count(void *arg) {
    (void)arg;
    unsigned n = 0;
    ready = 1;
    while (!stop) {
        n++;
        for (int i = 0; i < 8; i++) *(volatile unsigned *)(area + i * PAGE) = n;
    }
    answer = n;
}
static void stores_meanwhile(int fd) {
    for (int round = 0; round < 200; round++) {
        failed_round = round;
        area = map(0, SIZE, SHARED, fd);
        ready = stop = answer = 0;
        begin(0, count, 0);
        while (!ready) __asm__ volatile("pause");
        for (int i = 0; i < 20; i++) CHECK(!call(MSYNC, (long)area, SIZE, 1, 0, 0, 0));
        stop = 1;
        join(0);
        CHECK(!call(MUNMAP, (long)area, SIZE, 0, 0, 0, 0));
        CHECK(pread_(fd, data, SIZE, 0) == SIZE);
        for (int i = 0; i < 8; i++) CHECK(*(int *)(data + i * PAGE) == answer);
    }
}

// The end of a mapping that moves without it reaches the file as well.
static void moves_in_part(int fd) {
    for (int round = 0; round < 100; round++) {
        failed_round = round;
        want = 1 + round;
        u8 *p = map(0, SIZE, SHARED, fd), *to = map(0, SIZE, PRIVATE | ANONYMOUS, -1);
        long part = (1 + round % (PAGES - 1)) * PAGE;
        fill(p, SIZE, want);
        CHECK(call(MREMAP, (long)p, SIZE, part, 3, (long)to, 0) == (long)to);
        CHECK(pread_(fd, data, SIZE, 0) == SIZE);
        for (long i = part; i < SIZE; i++) CHECK(data[i] == want);
        CHECK(!call(MUNMAP, (long)to, SIZE, 0, 0, 0, 0));
        holds(fd, want, __LINE__);
    }
}

// A mapping moves while another thread writes it back.
static void moves(int fd) {
    for (int round = 0; round < ROUNDS / 2; round++) {
        failed_round = round;
        area = map(0, SIZE, SHARED, fd);
        u8 *to = map(0, SIZE, PRIVATE | ANONYMOUS, -1);
        want = 1 + round % 200;
        fill(area, SIZE, want);
        ready = stop = answer = 0;
        begin(0, write_back, 0);
        while (!ready) __asm__ volatile("pause");
        for (volatile int i = 0; i < round % 50 * 400; i++);
        // MAYMOVE and FIXED
        CHECK(call(MREMAP, (long)area, SIZE, SIZE, 3, (long)to, 0) == (long)to);
        stop = 1;
        join(0);
        CHECK(answer == 0);
        CHECK(!call(MUNMAP, (long)to, SIZE, 0, 0, 0, 0));
        holds(fd, want, __LINE__);
    }
}

// A process is killed while it writes back a mapping that it has inherited.
static void killed(int fd) {
    area = map(0, SIZE, SHARED, fd);
    for (int round = 0; round < 200; round++) {
        failed_round = round;
        int status = 0;
        long child = call(FORK, 0, 0, 0, 0, 0, 0);
        CHECK(!refused(child));
        if (!child) {
            for (u8 value = 1;; value++) {
                fill(area, SIZE, value);
                call(MSYNC, (long)area, SIZE, 4, 0, 0, 0);
            }
        }
        for (volatile int i = 0; i < 400000 + round % 50 * 40000; i++);
        CHECK(!call(KILL, child, 9, 0, 0, 0, 0));
        // Does not wait for the end of the child.
        want = 1 + round % 200;
        fill(area, PAGE, want);
        CHECK(!call(MSYNC, (long)area, SIZE, 4, 0, 0, 0));
        CHECK(call(WAIT4, child, (long)&status, 0, 0, 0, 0) == child && status == 9);
        fill(area, SIZE, want);
        CHECK(!call(MSYNC, (long)area, SIZE, 4, 0, 0, 0));
        holds(fd, want, __LINE__);
    }
    CHECK(!call(MUNMAP, (long)area, SIZE, 0, 0, 0, 0));
}

// A file without its old name is no error while nothing has changed.
static void without_name(const char *path, const char *other) {
    // FAT does not remove a file that is open.
    call(UNLINK, (long)path, 0, 0, 0, 0, 0);
    call(UNLINK, (long)other, 0, 0, 0, 0, 0);
    for (int round = 0; round < 40; round++) {
        failed_round = round;
        int fd = create(path, SIZE);
        u8 *p = map(0, SIZE, SHARED, fd);
        if (round & 2) {
            fill(p, SIZE, 1 + round);
            CHECK(!call(MSYNC, (long)p, SIZE, round & 4 ? 4 : 1, 0, 0, 0));
        }
        CHECK(!call(CLOSE, fd, 0, 0, 0, 0, 0));
        CHECK(!(round & 1 ? call(RENAME, (long)path, (long)other, 0, 0, 0, 0) : call(UNLINK, (long)path, 0, 0, 0, 0, 0)));
        CHECK(!call(MSYNC, (long)p, SIZE, 4, 0, 0, 0));
        CHECK(!call(MUNMAP, (long)p, SIZE, 0, 0, 0, 0));
    }
}

static void nothing(void *arg) { (void)arg; }
// Many short threads next to a large mapping, changed anew before each of them.
static void speed(int fd) {
    const long sizes[] = { 0, 1 << 20, 64 << 20 };
    for (int s = 0; s < 3; s++) {
        u8 *p = 0;
        if (sizes[s]) {
            CHECK(!refused(call(TRUNCATE, fd, sizes[s], 0, 0, 0, 0)));
            p = map(0, sizes[s], SHARED, fd);
            fill(p, sizes[s], 1);
        }
        for (int changed = 0; changed < (p ? 3 : 1); changed++) {
            // 0: what is left from before, 1: one page, 2: 256 pages
            long longest = 0, began = now();
            const int threads = changed == 2 ? 200 : 1000;
            for (int i = 0; i < threads; i++) {
                if (changed) for (int k = 0; k < (changed == 1 ? 1 : 256); k++) p[(long)k * PAGE] = i;
                long t = now();
                begin(0, nothing, 0);
                join(0);
                t = now() - t;
                if (t > longest) longest = t;
            }
            print("speed: MiB "); number(sizes[s] >> 20); print(" kind "); number(changed);
            print(" us per thread "); number((now() - began) / threads);
            print(" longest "); number(longest); print("\n");
        }
        if (p) call(MUNMAP, (long)p, sizes[s], 0, 0, 0, 0);
    }
}

// What msync costs: 0: nothing has changed, 1: one page has
static void speed_of_sync(int fd) {
    u8 *p = map(0, SIZE, SHARED, fd);
    for (int changed = 0; changed < 2; changed++) {
        for (int flags = 1; flags <= 4; flags += 3) {
            const int calls = 500;
            long began = now();
            for (int i = 0; i < calls; i++) {
                if (changed) *p = i;
                CHECK(!call(MSYNC, (long)p, SIZE, flags, 0, 0, 0));
            }
            print(flags == 1 ? "speed: MS_ASYNC kind " : "speed: MS_SYNC kind "); number(changed);
            print(" us per call "); number((now() - began) / calls); print("\n");
        }
    }
    // MS_ASYNC has written, MS_SYNC still has to bring it to the disk.
    long spent = 0;
    for (int i = 0; i < 500; i++) {
        *p = i;
        CHECK(!call(MSYNC, (long)p, SIZE, 1, 0, 0, 0));
        long began = now();
        CHECK(!call(MSYNC, (long)p, SIZE, 4, 0, 0, 0));
        spent += now() - began;
    }
    print("speed: MS_SYNC after MS_ASYNC us per call "); number(spent / 500); print("\n");
}

static char names[2][300];
__attribute__((used, noreturn)) static void begin_here(long *stack) {
    long argc = stack[0];
    char **argv = (char **)(stack + 1);
    const char *folder = argc > 1 ? argv[1] : "/var/tmp";
    for (int i = 0; i < 2; i++) {
        char *to = names[i];
        for (const char *p = folder; *p && to < names[i] + 250; p++) *to++ = *p;
        for (const char *p = "/" NAME "."; *p; p++) *to++ = *p;
        *to++ = 'a' + i;
        paths[i] = names[i];
    }
    int fd = create(paths[0], SIZE), other = create(paths[1], SIZE);
    const char only = argc > 2 ? argv[2][0] : 0;
    if (only == 's') {
        speed(fd);
    } else if (only == 'm') {
        speed_of_sync(fd);
    } else {
        static const char *steps[] = { "msync and munmap", "msync and other memory", "msync and another file",
                                       "end and munmap", "end and other memory", "end and another file" };
        if (!only || only == '0') {
            print(NAME ": join\n");
            after_join(fd);
        }
        for (int i = 0; i < 6; i++) {
            if (only && only != '1' + i) continue;
            print(NAME ": "); print(steps[i]); print("\n");
            against(fd, other, i % 3, i >= 3);
        }
        if (!only || only == '7') {
            print(NAME ": stores\n");
            stores_meanwhile(fd);
        }
        if (!only || only == '8') {
            // LXE has no mremap for 32-bit programs yet.
            if (call(MREMAP, 1, 0, 0, 0, 0, 0) == -ENOSYS) {
                print(NAME ": move left out, no mremap\n");
            } else {
                print(NAME ": move\n");
                moves_in_part(fd);
                moves(fd);
            }
        }
        if (!only || only == '9') {
            print(NAME ": kill\n");
            killed(fd);
        }
        // Last, because it replaces the two files.
        if (!only || only == 'n') {
            print(NAME ": no name\n");
            call(CLOSE, fd, 0, 0, 0, 0, 0);
            call(CLOSE, other, 0, 0, 0, 0, 0);
            without_name(paths[0], paths[1]);
        }
    }
    for (int i = 0; i < 2; i++) call(UNLINK, (long)paths[i], 0, 0, 0, 0, 0);
    print(NAME ": PASS\n");
    leave(0);
}

#ifdef __x86_64__
__asm__(".global _start\n_start: mov %rsp, %rdi\n and $-16, %rsp\n call begin_here\n");
#else
__asm__(".global _start\n_start: mov %esp, %eax\n and $-16, %esp\n sub $12, %esp\n push %eax\n call begin_here\n");
#endif
