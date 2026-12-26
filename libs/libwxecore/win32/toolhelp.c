// SPDX-License-Identifier: MIT
// Tool Help for PE32 and PE32+: the narrow module entries and the heap list.
// The kernel takes the snapshots and copies the wide entries.
#include "dispatcher.h"
#define API __stdcall
DISPATCH_IMPORT int API WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#ifdef _M_IX86
u32 API GetProcessHeap(void);
static u32 heap_owner(uintptr_t snapshot, void *entry) { return wxe_call(0x2df, snapshot, U(entry), 9, 0); }
int WIN(Module32FirstW, 8) Module32FirstW(uintptr_t snapshot, void *entry) {
    return wxe_call(0x2df, snapshot, U(entry), 5, 0);
}
int WIN(Module32NextW, 8) Module32NextW(uintptr_t snapshot, void *entry) {
    return wxe_call(0x2df, snapshot, U(entry), 4, 0);
}
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT u32 WxeSnapshotHeap(uintptr_t, void *);
DISPATCH_IMPORT int Module32FirstW(uintptr_t, void *);
DISPATCH_IMPORT int Module32NextW(uintptr_t, void *);
#define heap_owner WxeSnapshotHeap
#endif

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
typedef struct {
    u32 size, id, pid, usage, users;
    void *base;
    u32 bytes;
    void *module;
} Fields;
typedef struct { Fields f; u16 name[256], path[260]; } Wide;   // MODULEENTRY32W
typedef struct { Fields f; char name[256], path[260]; } Narrow; // MODULEENTRY32
typedef struct { size_t size; u32 pid; uintptr_t heap; u32 flags; } HeapList;
_Static_assert(sizeof(Wide) == (sizeof(void *) == 8 ? 1080 : 1064), "MODULEENTRY32W");
_Static_assert(sizeof(Narrow) == (sizeof(void *) == 8 ? 568 : 548), "MODULEENTRY32");
_Static_assert(sizeof(HeapList) == (sizeof(void *) == 8 ? 32 : 16), "HEAPLIST32");

static void narrow(char *out, int size, const u16 *text) {
    if (!WideCharToMultiByte(0, 0, text, -1, out, size, NULL, NULL)) *out = 0;
}
static int module(uintptr_t snapshot, Narrow *out, int(API *step)(uintptr_t, void *)) {
    Wide wide;
    if (!out || out->f.size < sizeof *out) return fail(24); // ERROR_BAD_LENGTH
    wide.f.size = sizeof wide;
    if (!step(snapshot, &wide)) return 0;
    out->f = wide.f;
    out->f.size = sizeof *out;
    narrow(out->name, sizeof out->name, wide.name);
    narrow(out->path, sizeof out->path, wide.path);
    return 1;
}
int WIN(Module32First, 8) Module32First(uintptr_t snapshot, void *entry) { return module(snapshot, entry, Module32FirstW); }
int WIN(Module32Next, 8) Module32Next(uintptr_t snapshot, void *entry) { return module(snapshot, entry, Module32NextW); }

// Every process has one heap, see GetProcessHeaps.
int WIN(Heap32ListFirst, 8) Heap32ListFirst(uintptr_t snapshot, void *entry) {
    HeapList *list = entry;
    if (!list || list->size != sizeof *list) return fail(24);
    u32 pid = heap_owner(snapshot, entry);
    if (!pid) return 0;
    *list = (HeapList){sizeof *list, pid, GetProcessHeap(), 1}; // HF32_DEFAULT
    return 1;
}
int WIN(Heap32ListNext, 8) Heap32ListNext(uintptr_t snapshot, void *entry) {
    return heap_owner(snapshot, entry) ? fail(18) : 0;
}
// The allocator does not name its blocks, so the list of blocks is empty.
int WIN(Heap32First, 12) Heap32First(void *entry, u32 pid, uintptr_t heap) {
    return (void)entry, (void)pid, (void)heap, fail(18);
}
int WIN(Heap32Next, 4) Heap32Next(void *entry) { return (void)entry, fail(18); }
