// Disposable test compositor on a private BIOS disk. Compare the same live
// RV100 surface with the CPU and SYS_GPU_COMMAND. No privileged test ABI.
#include <sys/syscall.h>
#include <stdint.h>

enum { WIDTH = 1024, HEIGHT = 768, REPEATS = 7 };
typedef struct { uint32_t type, a, b, c, d, e, f, g, h; } Cmd;
static uint32_t *screen;
static uint32_t *golden;
static uint32_t call(uint64_t nr, uint64_t a, uint64_t b) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}
static void emit(const char *s, uint32_t len) {
    register uint64_t r10 __asm__("r10") = (uintptr_t)s;
    uint64_t nr = SYS_WRITE;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(1), "r"(r10), "d"(len)
                     : "memory", "cc", "rcx", "r11");
}
#define PRINT(s) emit(s, sizeof(s) - 1)
static uint64_t cycles(void) {
    uint32_t lo, hi;
    __asm__ volatile("mfence;lfence;rdtsc;lfence" : "=a"(lo), "=d"(hi) :: "memory");
    return ((uint64_t)hi << 32) | lo;
}
static unsigned submit(const Cmd *cmd, unsigned count) {
    return call(SYS_GPU_COMMAND, (uintptr_t)cmd, count);
}
static void cpu(uint32_t *p, const Cmd *c) {
    if (c->type == 2) {
        for (unsigned y = 0; y < c->d; ++y) {
            uint32_t *dst = p + (c->b + y) * WIDTH + c->a;
            unsigned n = c->c;
            __asm__ volatile("rep stosl" : "+D"(dst), "+c"(n) : "a"(c->e) : "memory");
        }
    } else {
        for (unsigned i = 0; i < c->f; ++i) {
            unsigned y = c->d > c->b ? c->f - 1 - i : i;
            uint32_t *src = p + (c->b + y) * WIDTH + c->a;
            uint32_t *dst = p + (c->d + y) * WIDTH + c->c;
            unsigned n = c->e;
            if (dst > src && dst < src + n) {
                while (n) { --n; dst[n] = src[n]; }
            } else {
                __asm__ volatile("rep movsl" : "+S"(src), "+D"(dst), "+c"(n) :: "memory");
            }
        }
    }
}
static unsigned check_pixels(void) {
    __asm__ volatile("mfence" ::: "memory");
    for (unsigned i = 0; i < WIDTH * HEIGHT; ++i)
        if (screen[i] != golden[i]) return 0;
    return 1;
}
// Same copy pattern as copy_rotated_to_fb with rotation zero and a RAM
// back buffer. Both commands are compared to an already composed region.
static void from_ram(const Cmd *c) {
    uint32_t base = c->type == 2 ? c->b * WIDTH + c->a : c->d * WIDTH + c->c;
    uint32_t w = c->type == 2 ? c->c : c->e;
    uint32_t h = c->type == 2 ? c->d : c->f;
    for (unsigned y = 0; y < h; ++y) {
        uint32_t *src = golden + base + y * WIDTH;
        uint32_t *dst = screen + base + y * WIDTH;
        unsigned n = w;
        __asm__ volatile("rep movsl" : "+S"(src), "+D"(dst), "+c"(n) :: "memory");
    }
}
static void num(uint64_t n) {
    char buf[21];
    int i = sizeof(buf);
    do { buf[--i] = '0' + n % 10; n /= 10; } while (n);
    emit(buf + i, sizeof(buf) - i);
}
static uint64_t median(uint64_t *a) {
    for (int i = 1; i < REPEATS; ++i)
        for (int j = i; j > 0 && a[j] < a[j-1]; --j) {
            uint64_t t = a[j]; a[j] = a[j-1]; a[j-1] = t;
        }
    return a[REPEATS/2];
}
static int exercise(void) {
    uint32_t fb[4];
    if (call(SYS_REGISTER_COMPOSITOR, 0, 0)) return 1;
    call(SYS_CURSOR_TAKEOVER, 0, 0);
    if (call(SYS_MAP_FRAMEBUFFER, (uintptr_t)fb, 0) || fb[1] != WIDTH ||
        fb[2] != HEIGHT || fb[3] != WIDTH * 4) return 2;
    screen = (uint32_t *)(uintptr_t)fb[0];
    uint32_t reference[HEIGHT * WIDTH];
    golden = reference;
    if (!call(SYS_GPU_HAS_ACCEL, 0, 0)) return 3;
    static const Cmd cases[] = {
        {2, 0, 0, WIDTH, HEIGHT, 0xffc7c7c7},
        {2, 11, 12, 309, 240, 0xff393949},
        {2, 1019, 764, 5, 4, 0xffff4030},
        {2, 76, 80, 57, 48, 0xff0299fc},
        {3, 0, 0, 5, 3, 311, 221},
        {3, 5, 3, 1, 1, 300, 228},
        {3, 1, 1, 4, 1, 300, 221},
        {3, 4, 1, 1, 5, 300, 213},
        {3, 0, 0, 704, 528, 320, 240},
    };
    static const Cmd invalid[] = {
        {2, WIDTH, 0, 1, 1, 1}, {2, 0, 1, 1, 0, 1}, {2, 1, 0, ~0u, 1, 1},
        {3, ~0u, 0, 1, 1, 4, 4}, {3, 0, 6, 0, 7, 5, HEIGHT - 6},
    };
    unsigned count = sizeof(cases) / sizeof(*cases);
    for (unsigned i = 0; i < count; ++i) cpu(golden, cases+i);
    if (submit(cases, count) != count || submit(invalid, 5) != 0) return 4;
    if (!check_pixels()) return 5;
    for (unsigned width = 64; width <= 1024; width *= 4) {
        const Cmd ops[] = {
            {2, 0, 8, width, width / 4, 0xff804010},
            {3, 0, 8, 0, 390, width, width / 4}
        };
        for (unsigned op = 0; op < 2; ++op) {
            uint64_t host[REPEATS], gpu[REPEATS], ram[REPEATS];
            cpu(golden, &ops[op]);
            for (int i = -1; i < REPEATS; ++i) {
                uint64_t a = cycles();
                cpu(screen, &ops[op]);
                uint64_t b = cycles();
                if (submit(&ops[op], 1) != 1) return 6;
                uint64_t c = cycles();
                from_ram(&ops[op]);
                uint64_t d = cycles();
                if (i >= 0) { host[i] = b - a; gpu[i] = c - b; ram[i] = d - c; }
            }
            PRINT("AMD_BLT op="); num(op+2); PRINT(" width="); num(width);
            PRINT(" cpu_tsc="); num(median(host)); PRINT(" device_tsc="); num(median(gpu));
            PRINT(" ram_tsc="); num(median(ram)); PRINT("\n");
        }
    }
    return check_pixels() ? 0 : 7;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int result = exercise();
    if (result) { PRINT("AMD_BLIT_FAILED "); num(result); PRINT("\n"); }
    else PRINT("AMD_BLIT_PASS pixels=786432\n");
    for (;;) call(SYS_SLEEP, 1000, 0);
}
