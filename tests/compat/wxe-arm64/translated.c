// SPDX-License-Identifier: MIT
// The kernel call for x86-64 programs in the translator, made by hand: it
// takes the registers of the program, with the fifth argument at RSP + 40.
typedef unsigned short U16;
typedef unsigned int U32;
typedef unsigned long long U64;
typedef void *HANDLE;
typedef struct { U16 length, room; U32 pad; const U16 *text; } Name;
typedef struct { U32 size, pad; HANDLE root; const Name *name; U32 flags, pad2; void *security, *quality; } Attributes;
typedef struct { U64 status, information; } Status;
typedef struct { U64 rax, r10, rdx, r8, r9, rsp, rip; } Registers;

#define IMPORT __declspec(dllimport)
IMPORT U32 NtCreateFile(HANDLE *, U32, const Attributes *, Status *, const U64 *, U32, U32, U32, U32, void *, U32);
IMPORT U32 NtReadFile(HANDLE, HANDLE, void *, void *, Status *, void *, U32, const U64 *, const U32 *);
IMPORT U32 NtClose(HANDLE);
IMPORT U32 NtTerminateProcess(HANDLE, U32);

enum { OVERWRITE_IF = 5, SYNCHRONOUS = 0x20, DELETE_ON_CLOSE = 0x1000 };
enum { WRITE_FILE = 5, CLOSE = 3, TRANSLATED = 0x2000 };
static const U32 ACCESS = 0xc0110000, ACCESS_VIOLATION = 0xc0000005, INVALID_SERVICE = 0xc000001c;

static const U16 path[] = L"\\??\\C:\\test\\wxe-translated.tmp";
static const Name name = {sizeof path - 2, sizeof path, 0, path};
static const Attributes file = {sizeof(Attributes), 0, 0, &name, 0x40, 0, 0, 0};

static U32 translated(const Registers *registers) {
    register U64 x8 __asm__("x8") = TRANSLATED;
    register U64 x0 __asm__("x0") = (U64)registers;
    // What a native call would take as arguments must not count here.
    register U64 x4 __asm__("x4") = 1;
    register U64 x5 __asm__("x5") = 1;
    __asm__ volatile("svc #0" : "+r"(x0) : "r"(x8), "r"(x4), "r"(x5) : "memory");
    return (U32)x0;
}

static U32 test(void) {
    HANDLE handle;
    Status status;
    if (NtCreateFile(&handle, ACCESS, &file, &status, 0, 0x80, 7, OVERWRITE_IF, SYNCHRONOUS | DELETE_ON_CLOSE, 0, 0)) return 50;
    // Return address, room for four arguments, then the fifth to the ninth.
    static const char text[] = "translated";
    static char back[sizeof text];
    U64 start = 0;
    U64 stack[] = {1, 1, 1, 1, 1, (U64)&status, (U64)text, sizeof text, (U64)&start, 0};
    Registers write = {WRITE_FILE, (U64)handle, 0, 0, 0, (U64)stack, 0x1000};
    status.information = 0;
    if (translated(&write) || status.information != sizeof text) return 51;
    if (NtReadFile(handle, 0, 0, 0, &status, back, sizeof back, &start, 0) || status.information != sizeof text) return 52;
    for (U32 i = 0; i < sizeof text; i++)
        if (back[i] != text[i]) return 53;

    static const U64 bad[] = {0, 8, 0x600000000000, 0xffff000040080000, 0x1234567800000000, ~0ull, ~0ull - 40};
    for (U32 i = 0; i < sizeof bad / sizeof *bad; i++) {
        if (translated((void *)bad[i]) != ACCESS_VIOLATION) return 60 + i;
        write.rsp = bad[i];
        if (!translated(&write)) return 70 + i;
    }
    // Services that change registers have a way of their own, and there is no
    // call inside of a call.
    static const struct { U32 number, first, second; } own[] = {
        {0x13, 1, 1}, {0x14, 1, 1}, {0x319, 1, 1}, {0x27a, 1, 1}, {0x1000, 1, 1}, {0x1fff, 1, 1},
        {0x318, 1, 0}, {0x318, 1, 3}, {0x318, 1, 5}, {0x318, 1, 6}, {0x325, 5, 1},
    };
    for (U32 i = 0; i < sizeof own / sizeof *own; i++) {
        Registers other = {own[i].number, own[i].first, own[i].second, 1, 1, (U64)stack, 0};
        if (translated(&other) != INVALID_SERVICE) return 80 + i;
    }
    Registers again = {TRANSLATED, (U64)&write, 0, 0, 0, (U64)stack, 0};
    if (translated(&again) != 0xc0000002) return 90;

    Registers close = {CLOSE, (U64)handle, 0, 0, 0, (U64)stack, 0};
    if (translated(&close) || !NtClose(handle)) return 91;
    return 42;
}

void mainCRTStartup(void) {
    NtTerminateProcess((HANDLE)-1, test());
}
