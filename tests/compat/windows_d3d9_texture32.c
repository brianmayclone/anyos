// SPDX-License-Identifier: MIT
// COM calls use the PE32 stdcall ABI. No access to private renderer fields.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleHandleW(const W *);
API W RegisterClassExW(const U *);
API U DefWindowProcW(U, U, U, U);
API U CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, U);
API int DestroyWindow(U);
API Object *Direct3DCreate9(U);
int _fltused;

#define CALL(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define DROP(o) CALL(o, 2)(o)
#define CHECK(c)                                                                                   \
    do {                                                                                           \
        if (!(c))                                                                                  \
            ExitProcess(__LINE__);                                                                 \
    } while (0)
#define INVALID 0x8876086cu
typedef struct {
    U pitch;
    unsigned char *bits;
} Lock;

// Test all levels of a non-square chain, including sub-block DXT tails.
static void check_texture(Object *f, Object *d, U format, U block_size) {
    CHECK(!CALL(f, 10, U, U, U, U, U, U)(f, 0, 1, 22, 0, 3, format));
    Object *tex = 0, *bound = 0;
    CHECK(!CALL(d, 23, U, U, U, U, U, U, Object **, U)(d, 16, 8, 0, 0, format, 1, &tex, 0) && tex);
    CHECK(CALL(tex, 13)(tex) == 5);
    U desc[8], surface_desc[8];
    CHECK(CALL(tex, 17, U, U *)(tex, 5, desc) == INVALID);
    for (U level = 0; level < 5; level++) {
        U w = 16 >> level, h = level == 4 ? 1 : 8 >> level;
        CHECK(!CALL(tex, 17, U, U *)(tex, level, desc));
        CHECK(desc[0] == format && desc[1] == 1 && !desc[2] && desc[3] == 1 && !desc[4] &&
              !desc[5] && desc[6] == w && desc[7] == h);
        U bytes = block_size ? ((w + 3) / 4) * block_size : 4 * w;
        U rows = block_size ? (h + 3) / 4 : h;
        Lock lock;
        CHECK(!CALL(tex, 19, U, Lock *, U, U)(tex, level, &lock, 0, 0));
        CHECK(lock.bits && lock.pitch >= bytes);
        for (U y = 0; y < rows; y++)
            for (U x = 0; x < bytes; x++)
                lock.bits[lock.pitch * y + x] = (unsigned char)(format + level + 17 * y + x);
        CHECK(!CALL(tex, 20, U)(tex, level));
    }
    // Read through the corresponding surfaces after every level was written.
    for (U level = 0; level < 5; level++) {
        Object *s = 0;
        CHECK(!CALL(tex, 18, U, Object **)(tex, level, &s) && s);
        CHECK(!CALL(s, 12, U *)(s, surface_desc));
        CHECK(!CALL(tex, 17, U, U *)(tex, level, desc));
        for (U i = 0; i < 8; i++)
            CHECK(surface_desc[i] == desc[i]);
        U bytes = block_size ? ((desc[6] + 3) / 4) * block_size : 4 * desc[6];
        U rows = block_size ? (desc[7] + 3) / 4 : desc[7];
        Lock lock;
        CHECK(!CALL(s, 13, Lock *, U, U)(s, &lock, 0, 16));
        CHECK(lock.bits && lock.pitch >= bytes);
        for (U y = 0; y < rows; y++)
            for (U x = 0; x < bytes; x++)
                CHECK(lock.bits[lock.pitch * y + x] ==
                      (unsigned char)(format + level + 17 * y + x));
        CHECK(!CALL(s, 14)(s));
        DROP(s);
    }
    // A subrect starts at a pixel or a 4x4 compressed block. Both
    // interfaces operate on the same lock and the same underlying bytes.
    Object *surface = 0;
    CHECK(!CALL(tex, 18, U, Object **)(tex, 0, &surface));
    int rect[4] = {4, 4, 8, 8};
    Lock sub, other;
    if (block_size) {
        int misaligned[4] = {1, 0, 4, 4};
        CHECK(CALL(tex, 19, U, Lock *, int *, U)(tex, 0, &sub, misaligned, 0) == INVALID);
    }
    CHECK(!CALL(tex, 19, U, Lock *, int *, U)(tex, 0, &sub, rect, 0));
    CHECK(sub.bits &&
          sub.bits[0] == (unsigned char)(format + (block_size ? 17 + block_size : 4 * 17 + 16)));
    CHECK(CALL(surface, 13, Lock *, U, U)(surface, &other, 0, 0) == INVALID);
    CHECK(!CALL(tex, 20, U)(tex, 0));
    CHECK(CALL(tex, 20, U)(tex, 0) == INVALID);
    // Keep only the surface alive and recover the original texture from it.
    static const U iid[4] = {0x85c31227, 0x4f003de5, 0x1af13a9b, 0xb5188cc3};
    Object *parent = 0;
    DROP(tex);
    CHECK(!CALL(surface, 11, const U *, Object **)(surface, iid, &parent) && parent == tex);
    DROP(surface);
    CHECK(!CALL(d, 65, U, Object *)(d, 0, parent));
    CHECK(!CALL(d, 65, U, Object *)(d, 0, parent));
    DROP(parent);
    // Depth state is independent of texture binding.
    CHECK(!CALL(d, 39, Object *)(d, 0));
    CHECK(!CALL(d, 64, U, Object **)(d, 0, &bound) && bound == tex);
    CHECK(!CALL(d, 65, U, Object *)(d, 0, 0));
    CHECK(CALL(bound, 13)(bound) == 5);
    CHECK(!DROP(bound));
    bound = (Object *)1;
    CHECK(!CALL(d, 64, U, Object **)(d, 0, &bound) && !bound);
}
static U __stdcall proc(U hwnd, U msg, U w, U l) {
    return msg == 0x81 ? 1 : DefWindowProcW(hwnd, msg, w, l);
}
void mainCRTStartup(void) {
    static const W name[] = L"WXE32Texture";
    U module = GetModuleHandleW(0);
    U wc[12] = {sizeof wc, 0, (U)proc, [5] = module, [10] = (U)name};
    if (!module || !RegisterClassExW(wc))
        ExitProcess(1);
    U window = CreateWindowExW(0, name, L"D3D9 texture PE32", 0x90000000, 60, 60, 320, 240, 0, 0,
                               module, 0);
    if (!window)
        ExitProcess(2);
    Object *f = Direct3DCreate9(32);
    CHECK(f);
    U pp[14] = {32, 32, 22, 1, 0, 0, 1, window, 1, 0, 0, 0, 0, 0};
    Object *d = 0;
    CHECK(!CALL(f, 16, U, U, U, U, U *, Object **)(f, 0, 1, window, 36, pp, &d) && d);
    Object *bad = 0;
    CHECK(CALL(d, 23, U, U, U, U, U, U, Object **, U)(d, 16, 8, 6, 0, 21, 1, &bad, 0) == INVALID &&
          !bad);
    CHECK(CALL(d, 23, U, U, U, U, U, U, Object **, U)(d, 0, 8, 1, 0, 21, 1, &bad, 0) == INVALID &&
          !bad);
    check_texture(f, d, 21, 0);
    check_texture(f, d, 0x31545844, 8);
    check_texture(f, d, 0x33545844, 16);
    check_texture(f, d, 0x35545844, 16);
    CHECK(CALL(d, 23, U, U, U, U, U, U, Object **, U)(d, 5, 8, 1, 0, 0x31545844, 1, &bad, 0) ==
              INVALID &&
          !bad);
    CHECK(CALL(d, 23, U, U, U, U, U, U, Object **, U)(d, 8, 7, 1, 0, 0x35545844, 1, &bad, 0) ==
              INVALID &&
          !bad);
    // A surviving default-pool mip blocks Reset. A managed texture
    // survives Reset, but the device's old stage binding must disappear.
    Object *managed = 0, *local = 0, *mip = 0, *bound = 0;
    CHECK(!CALL(d, 23, U, U, U, U, U, U, Object **, U)(d, 8, 8, 1, 0, 21, 1, &managed, 0));
    CHECK(!CALL(d, 65, U, Object *)(d, 0, managed));
    CHECK(!CALL(d, 23, U, U, U, U, U, U, Object **, U)(d, 8, 8, 1, 0, 21, 0, &local, 0));
    CHECK(!CALL(local, 18, U, Object **)(local, 0, &mip));
    // Static default-pool storage is not CPU accessible through either
    // interface. DISCARD and unknown flags need dynamic storage.
    Lock denied = {0, 0};
    CHECK(CALL(local, 19, U, Lock *, U, U)(local, 0, &denied, 0, 0) == INVALID);
    CHECK(CALL(mip, 13, Lock *, U, U)(mip, &denied, 0, 16) == INVALID);
    CHECK(CALL(managed, 19, U, Lock *, U, U)(managed, 0, &denied, 0, 0x2000) == INVALID);
    CHECK(CALL(managed, 19, U, Lock *, U, U)(managed, 0, &denied, 0, 1) == INVALID);
    CHECK(!denied.bits);
    CHECK(!CALL(managed, 19, U, Lock *, U, U)(managed, 0, &denied, 0, 0x8810) && denied.bits);
    CHECK(!CALL(managed, 20, U)(managed, 0));
    DROP(local);
    CHECK(CALL(d, 16, U *)(d, pp) == INVALID);
    CHECK(!CALL(d, 64, U, Object **)(d, 0, &bound) && bound == managed);
    DROP(bound);
    DROP(mip);
    CHECK(!CALL(d, 16, U *)(d, pp));
    CHECK(!CALL(d, 64, U, Object **)(d, 0, &bound) && !bound);
    CHECK(CALL(managed, 13)(managed) == 1);
    CHECK(!DROP(managed));
    CHECK(!DROP(d));
    CHECK(!DROP(f));
    CHECK(DestroyWindow(window));
    ExitProcess(0);
}
