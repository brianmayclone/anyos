// SPDX-License-Identifier: MIT
// The source of debug events in a process: a program can create it, and
// nobody listens. Exit 0, or the line that failed.
#include <stdint.h>
typedef uint32_t u32;
#define IMPORT(type) __declspec(dllimport) type __stdcall
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)
#define CALL(o, slot, types, ...) (((u32(__stdcall *) types)(o)->vt[slot])(__VA_ARGS__))
typedef struct { void *const *vt; } Object;
typedef struct { u32 a; uint16_t b, c; uint8_t d[8]; } Guid;
IMPORT(void) ExitProcess(u32);
IMPORT(u32) CoInitializeEx(void *, u32);
IMPORT(void) CoUninitialize(void);
IMPORT(u32) CoCreateInstance(const Guid *, void *, u32, const Guid *, void **);

static const Guid class = {0x6c736db1, 0xbd94, 0x11d0, {0x8a, 0x23, 0, 0xaa, 0, 0xb5, 0x8e, 0x10}},
                  fire = {0x6c736dc1, 0xab0d, 0x11d0, {0xa2, 0xad, 0, 0xa0, 0xc9, 0x0f, 0x27, 0xe8}},
                  unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
                  persist = {0x10c, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
                  own = {0x5d1f0a11, 0x7c3e, 0x4b52, {0x91, 0x0a, 0x3c, 0x55, 0x12, 0x9e, 0x40, 0x77}};

void __stdcall start(void) {
    CHECK(!CoInitializeEx(0, 0));
    Object *source = 0, *same = 0;
    CHECK(CoCreateInstance(&class, 0, 1, &persist, (void **)&source) == 0x80004002u && !source);
    CHECK(!CoCreateInstance(&class, 0, 1, &fire, (void **)&source) && source);
    CHECK(CoCreateInstance(&class, source, 1, &unknown, (void **)&same) == 0x80040110u && !same);
    CHECK(!CALL(source, 0, (void *, const Guid *, void **), source, &unknown, (void **)&same) && same == source);
    CHECK(CALL(source, 2, (void *), source) == 1);
    CHECK(!CALL(source, 3, (void *, const Guid *, const uint16_t *), source, &own, L"test"));
    CHECK(CALL(source, 3, (void *, const Guid *, const uint16_t *), source, &own, L"again") >> 31);
    CHECK(CALL(source, 5, (void *), source) == 1); // S_FALSE
    u32 key = 0x4002, type = 0;
    uintptr_t value = (uintptr_t)L"text";
    // Every method removes its arguments, or the 32-bit program loses its stack.
    for (int i = 0; i < 1000; ++i)
        CHECK(!CALL(source, 6, (void *, const Guid *, int, u32 *, uintptr_t *, u32 *, u32, int, u32), source, &own, 1, &key,
                    &value, &type, 0, 0, 3));
    CHECK(!CALL(source, 4, (void *), source));
    CHECK(!CALL(source, 2, (void *), source));
    CoUninitialize();
    ExitProcess(0);
}
