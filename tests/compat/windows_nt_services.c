// SPDX-License-Identifier: MIT
// Services of ntdll are system calls with the form that sandboxes expect,
// also those that run in user mode. A copy works at any address, and a
// redirected original reaches its replacement.
#define I __declspec(dllimport)
typedef unsigned char u8;
typedef unsigned long long P;
typedef unsigned u32;
I void ExitProcess(u32);
I P GetModuleHandleA(const char *);
I void *GetProcAddress(P, const char *);
I void *VirtualAlloc(void *, P, u32, u32);
I P CreateFileW(const unsigned short *, u32, u32, void *, u32, u32, P);
I int SetFilePointerEx(P, P, P *, u32);
I int CloseHandle(P);
I int VirtualProtect(void *, P, u32, u32 *);
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
enum { STUB = 32, PATCH = 12 };
static u32 step;
static P seen[3];

typedef u32 Close(P);
typedef u32 CreateSection(P *, u32, void *, P *, u32, u32, P);
typedef u32 MapView(P, P, void **, P, P, P *, P *, u32, u32, u32);
typedef u32 UnmapView(P, void *);

static void copy(volatile u8 *out, const u8 *in, u32 n) {
    while (n--) *out++ = *in++;
}
static u32 replacement(P a, P b, P c) {
    seen[0] = a;
    seen[1] = b;
    seen[2] = c;
    return 0x1234;
}

typedef struct { unsigned short length, capacity; const unsigned short *text; } String;
typedef struct { u32 size; P root; const String *name; u32 flags; void *security, *qos; } Attributes;
static u32 attributes(const char *service, const unsigned short *name, P *out) {
    unsigned short n = 0;
    while (name[n]) ++n;
    String s = {n * 2, n * 2, name};
    return ((u32 (*)(Attributes *, P *))GetProcAddress(GetModuleHandleA("ntdll.dll"), service))(
        &(Attributes){sizeof(Attributes), 0, &s, 64, 0, 0}, out);
}
static void files(void) {
    static const unsigned short path[] = L"\\??\\C:\\ntsvc64.tmp";
    u32 (*set)(P, P *, const void *, u32, u32) = GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtSetInformationFile");
    P out[7], io[2] = {9, 9}, position = 0;
    step = 20;
    CHECK(attributes("NtQueryAttributesFile", path, out) == 0xc0000034);
    CHECK(attributes("NtQueryAttributesFile", path + 4, out) == 0xc000003b); // not an NT name
    CHECK(attributes("NtQueryAttributesFile", L"\\??\\C:\\ntsvc64.dir\\x", out) == 0xc000003a);
    P file = CreateFileW(path + 4, 0xc0010000, 7, 0, 2, 0, 0); // with DELETE
    CHECK(file != (P)-1);
    CHECK(set(file, io, &(P){5000}, 8, 20) == 0 && !io[0] && !io[1]);
    CHECK(set(file, io, &(P){17}, 8, 14) == 0 && SetFilePointerEx(file, 0, &position, 1) && position == 17);
    CHECK(set(file, io, &(P){17}, 4, 14) == 0xc0000004 && set(file, io, out, 8, 99) == 0xc00000bb);
    CHECK(attributes("NtQueryFullAttributesFile", path, out) == 0);
    CHECK(out[5] == 5000 && out[4] == 8192 && out[2] && !(out[6] & 0x10));
    CHECK(attributes("NtQueryAttributesFile", L"\\??\\C:\\Windows", out) == 0 && (out[4] & 0x10));
    CHECK(set(file, io, &(u8){1}, 1, 13) == 0 && CloseHandle(file));
    CHECK(attributes("NtQueryAttributesFile", path, out) == 0xc0000034);
}

void mainCRTStartup(void) {
    static const char *const names[] = {
        "NtClose", "NtCreateFile", "NtOpenFile", "NtCreateSection", "NtMapViewOfSection", "NtUnmapViewOfSection",
        "NtOpenProcess", "NtOpenProcessToken", "NtOpenProcessTokenEx", "NtOpenThread", "NtOpenThreadToken",
        "NtOpenThreadTokenEx", "NtSetInformationThread", "NtSetInformationFile", "NtQueryAttributesFile",
        "NtQueryFullAttributesFile", "NtDuplicateObject", "NtQueryVirtualMemory", "NtProtectVirtualMemory",
    };
    enum { COUNT = sizeof names / sizeof *names };
    P ntdll = GetModuleHandleA("ntdll.dll");
    u8 *copies = VirtualAlloc(0, 4096, 0x3000, 0x40);
    CHECK(ntdll && copies);
    u32 numbers[COUNT];
    for (u32 i = 0; i < COUNT; ++i) {
        const u8 *code = GetProcAddress(ntdll, names[i]);
        step = 100 + i;
        if (!code || *(const u32 *)code != 0xb8d18b4c || code[8] != 0x0f || code[9] != 5 || code[10] != 0xc3)
            ExitProcess(step);
        numbers[i] = *(const u32 *)(code + 4);
        for (u32 k = 0; k < i; ++k) if (numbers[k] == numbers[i]) ExitProcess(step + 100);
        copy(copies + i * STUB, code, STUB);
    }
    step = 10;
    Close *close = (Close *)copies;
    CreateSection *create = (CreateSection *)(copies + 3 * STUB);
    MapView *map = (MapView *)(copies + 4 * STUB);
    UnmapView *unmap = (UnmapView *)(copies + 5 * STUB);
    P section = 0, size = 8192, view_size = 0;
    int *view = 0;
    CHECK(close(0x7654320) == 0xc0000008); // STATUS_INVALID_HANDLE
    CHECK(create(&section, 0xf001f, 0, &size, 4, 0x8000000, 0) == 0 && section);
    CHECK(map(section, (P)-1, (void **)&view, 0, 0, 0, &view_size, 2, 0, 4) == 0 && view && view_size == 8192);
    view[1000] = 7;
    CHECK(view[1000] == 7);
    CHECK(unmap((P)-1, view) == 0);

    // Redirect the original as a sandbox does. The neighbours stay intact.
    u8 *original = (u8 *)GetProcAddress(ntdll, "NtUnmapViewOfSection"), patch[PATCH] = {0x48, 0xb8};
    *(P *)(patch + 2) = (P)replacement;
    patch[10] = 0x50; // push rax; ret
    patch[11] = 0xc3;
    u32 old, writable;
    CHECK(VirtualProtect(original, PATCH, 8, &old) && old == 0x20); // PAGE_WRITECOPY, as image pages are
    copy(original, patch, PATCH);
    CHECK(VirtualProtect(original, PATCH, old, &writable) && writable != old);
    CHECK(((u32 (*)(P, P, P))original)(3, 4, 5) == 0x1234 && seen[0] == 3 && seen[1] == 4 && seen[2] == 5);
    for (u32 i = 0; i < COUNT; ++i) {
        if (i == 5) continue;
        const u8 *code = GetProcAddress(ntdll, names[i]);
        if (*(const u32 *)code != 0xb8d18b4c || *(const u32 *)(code + 4) != numbers[i]) ExitProcess(50 + i);
    }
    copy(copies + COUNT * STUB, copies, STUB);
    *(u32 *)(copies + COUNT * STUB + 4) = 0x1fff;
    CHECK(((Close *)(copies + COUNT * STUB))(0) == 0xc000001c); // STATUS_INVALID_SYSTEM_SERVICE
    CHECK(close(section) == 0 && close(section) == 0xc0000008);
    files();
    ExitProcess(0);
}
