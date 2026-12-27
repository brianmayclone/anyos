// SPDX-License-Identifier: MIT
// Services with stack arguments, addresses that no program may use and
// numbers that do not exist. NtCreateFile takes its ninth argument from SP.
typedef unsigned short U16;
typedef unsigned int U32;
typedef unsigned long long U64;
typedef void *HANDLE;
typedef struct { U16 length, room; U32 pad; const U16 *text; } Name;
typedef struct { U32 size, pad; HANDLE root; const Name *name; U32 flags, pad2; void *security, *quality; } Attributes;
typedef struct { U64 status, information; } Status;

#define IMPORT __declspec(dllimport)
IMPORT U32 NtCreateFile(HANDLE *, U32, const Attributes *, Status *, const U64 *, U32, U32, U32, U32, void *, U32);
IMPORT U32 NtWriteFile(HANDLE, HANDLE, void *, void *, Status *, const void *, U32, const U64 *, const U32 *);
IMPORT U32 NtClose(HANDLE);
IMPORT U32 NtQuerySystemTime(U64 *);
IMPORT U32 NtContinue(void *, U32);
IMPORT U32 NtRaiseException(void *, void *, U32);
IMPORT U32 NtTerminateProcess(HANDLE, U32);

enum { READ = 0x80100000, WRITE_DELETE = 0x40110000, OPEN = 1, OVERWRITE_IF = 5 };
enum { SYNCHRONOUS = 0x20, FILE_ONLY = 0x40, DELETE_ON_CLOSE = 0x1000 };
static const U32 ACCESS_VIOLATION = 0xc0000005, NOT_FOUND = 0xc0000034;

static const U16 path[] = L"\\??\\C:\\test\\wxe-calls.tmp";
static const Name name = {sizeof path - 2, sizeof path, 0, path};
static const Attributes file = {sizeof(Attributes), 0, 0, &name, 0x40, 0, 0, 0};

static U32 open(HANDLE *handle, U32 access, U32 how, U32 options) {
    Status status;
    return NtCreateFile(handle, access, &file, &status, 0, 0x80, 7, how, SYNCHRONOUS | FILE_ONLY | options, 0, 0);
}

static U32 unknown(U64 number) {
    register U64 x8 __asm__("x8") = number;
    register U64 x0 __asm__("x0") = 0;
    __asm__ volatile("svc #0" : "+r"(x0) : "r"(x8) : "memory");
    return (U32)x0;
}

static U32 test(void) {
    HANDLE handle;
    Status status;
    // Without the option the file stays, with it the file goes.
    if (open(&handle, WRITE_DELETE, OVERWRITE_IF, 0)) return 50;
    if (NtWriteFile(handle, 0, 0, 0, &status, "1234", 4, 0, 0) || status.information != 4) return 51;
    if (NtClose(handle) || open(&handle, READ, OPEN, 0) || NtClose(handle)) return 52;
    if (open(&handle, WRITE_DELETE, OPEN, DELETE_ON_CLOSE) || NtClose(handle)) return 53;
    if (open(&handle, READ, OPEN, 0) != NOT_FOUND) return 54;

    // The first page, no memory at all, the kernel, and no canonical address.
    static const U64 bad[] = {0, 8, 0x600000000000, 0xffff000040080000, 0x1234567800000000, ~0ull};
    for (U32 i = 0; i < sizeof bad / sizeof *bad; i++) {
        void *at = (void *)bad[i];
        if (NtQuerySystemTime(at) != ACCESS_VIOLATION) return 60 + i;
        if (NtContinue(at, 0) != ACCESS_VIOLATION) return 70 + i;
        if (NtRaiseException(at, at, 1) != ACCESS_VIOLATION) return 80 + i;
        if (!NtCreateFile(at, READ, &file, &status, 0, 0, 7, OPEN, SYNCHRONOUS, 0, 0)) return 90 + i;
        if (!NtCreateFile(&handle, READ, at, &status, 0, 0, 7, OPEN, SYNCHRONOUS, 0, 0)) return 100 + i;
    }
    // A program must not jump into the kernel this way either.
    static _Alignas(16) struct { U32 flags, cpsr; U64 x[31], sp, pc; char rest[640]; } context;
    context.flags = 0x400001;
    context.sp = (U64)&context;
    context.pc = 0xffff000040080000;
    if (NtContinue(&context, 0) != 0xc000000d) return 110;

    if (unknown(0xfff) != 0xc0000002 || unknown(0xffffffff) != 0xc0000002) return 111;
    return 42;
}

void mainCRTStartup(void) { NtTerminateProcess((HANDLE)-1, test()); }
