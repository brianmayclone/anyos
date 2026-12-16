// Freestanding anyOS x86-64 scroll workload. Run on a disposable desktop
// with Terminal behind the test window. One outstanding frame at a time.
#include <sys/syscall.h>
#include <stdint.h>

enum { WIDTH = 900, HEIGHT = 600, FRAMES = 180 };
enum { CREATE = 0x1001, DESTROY = 0x1002, PRESENT = 0x1003,
       REGISTER = 0x100c, CREATED = 0x2001, FRAME_ACK = 0x300b };

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static uint32_t now(void) { return call(SYS_UPTIME_MS, 0, 0, 0); }

static void emit(uint32_t channel, uint32_t cmd, uint32_t a, uint32_t b,
                 uint32_t c, uint32_t d) {
    uint32_t event[] = { cmd, a, b, c, d };
    call(SYS_EVT_CHAN_EMIT, channel, (uintptr_t)event, 0);
}

static uint32_t wait_for(uint32_t channel, uint32_t sub, uint32_t kind) {
    uint32_t start = now(), event[5];
    while (now() - start < 3000) {
        while (call(SYS_EVT_CHAN_POLL, channel, sub, (uintptr_t)event)) {
            if (event[0] == kind)
                return event[1];
        }
        call(SYS_EVT_CHAN_WAIT, channel, sub, 50);
    }
    return 0;
}

static void report(uint32_t ms, uint32_t late) {
    char line[] = "SCROLL frames=180 total_ms=00000 over_20ms=000\n";
    for (int i = 0; i < 5; ++i, ms /= 10)
        line[31 - i] = '0' + ms % 10;
    for (int i = 0; i < 3; ++i, late /= 10)
        line[45 - i] = '0' + late % 10;
    call(SYS_WRITE, 1, (uintptr_t)line, sizeof(line) - 1);
}

static int exercise(void) {
    static const char name[] = "compositor", reply_name[] = "scroll.reply";
    uint32_t cmd = call(SYS_EVT_CHAN_CREATE, (uintptr_t)name, sizeof(name) - 1, 0);
    uint32_t reply = call(SYS_EVT_CHAN_CREATE, (uintptr_t)reply_name, sizeof(reply_name) - 1, 0);
    uint32_t sub = call(SYS_EVT_CHAN_SUBSCRIBE, reply, 0, 0);
    uint32_t tid = call(SYS_GETPID, 0, 0, 0);
    if (!cmd || !reply || !sub || !tid)
        return 1;
    emit(cmd, REGISTER, tid, sub, reply, 0);
    uint32_t shm = call(SYS_SHM_CREATE, WIDTH * HEIGHT * 4, 0, 0);
    uint32_t *p = (uint32_t *)call(SYS_SHM_MAP, shm, 0, 0);
    if (!shm || shm > 65535 || !p)
        return 2;
    emit(cmd, CREATE, tid, WIDTH << 16 | HEIGHT, 62 << 16 | 40, shm << 16);
    uint32_t win = wait_for(reply, sub, CREATED);
    if (!win)
        return 3;
    uint32_t start = 0, last = 0, late = 0;
    for (unsigned frame = 0; frame < FRAMES + 5; ++frame) {
        if (frame == 5)
            start = last = now();
#ifdef PARTIAL
        // Keep a large opaque background and animate a translucent tile.
        if (frame == 0) {
            for (unsigned i = 0; i < WIDTH * HEIGHT; ++i)
                p[i] = 0xff344863;
        }
        uint32_t alpha = 0xb0000000;
#ifdef PANEL
        enum { left = 16, right = 400, top = 33, bottom = 177 };
#else
        enum { left = 16, right = 208, top = 33, bottom = 145 };
#endif
#else
        // Alternate between opaque and translucent scenes. Advancing both
        // bands and columns exposes stale rows and misaligned copies.
        uint32_t alpha = frame < 5 + FRAMES / 2 ? 0xff000000 : 0xb0000000;
        enum { left = 0, right = WIDTH, top = 0, bottom = HEIGHT };
#endif
        for (unsigned y = top; y < bottom; ++y) {
            uint32_t color = alpha | (((y + 3 * frame) * 107121u) & 0x00ffffff);
            for (unsigned x = left; x < right; ++x)
                p[y * WIDTH + x] = color ^ ((x + frame) & 255);
        }
        emit(cmd, PRESENT, win, shm, 0, 0);
        if (wait_for(reply, sub, FRAME_ACK) != win)
            return 4;
        uint32_t time = now();
        if (frame >= 5 && time - last > 20)
            ++late;
        last = time;
    }
    // Leave the final client pixels visible for a monitor screenshot.
#ifdef PARTIAL
    report(last - start, late);
    call(SYS_SLEEP, 5000, 0, 0);
#else
    call(SYS_SLEEP, 2000, 0, 0);
#endif
    emit(cmd, DESTROY, win, tid, 0, 0);
    call(SYS_SHM_UNMAP, shm, 0, 0);
    call(SYS_SHM_DESTROY, shm, 0, 0);
#ifndef PARTIAL
    report(last - start, late);
#endif
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int result = exercise();
    if (result) {
        static const char fail[] = "SCROLL_FAILED\n";
        call(SYS_WRITE, 1, (uintptr_t)fail, sizeof(fail) - 1);
    }
    call(SYS_EXIT, result, 0, 0);
    __builtin_unreachable();
}
