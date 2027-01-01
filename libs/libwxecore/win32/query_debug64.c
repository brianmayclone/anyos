// SPDX-License-Identifier: MIT
// RtlQueryProcessDebugInformation of ntdll.dll. The dbghelp.dll of Microsoft
// asks it for the modules of a process. Only these are answered.
#include "dispatcher.h"
#define NT __declspec(dllexport)
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT int CloseHandle(uintptr_t);
DISPATCH_IMPORT uintptr_t CreateToolhelp32Snapshot(u32, u32);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT void *VirtualAlloc(void *, size_t, u32, u32);
DISPATCH_IMPORT int VirtualFree(void *, size_t, u32);

typedef struct { // MODULEENTRY32W
    u32 size, id, process, global, local;
    uint8_t *base;
    u32 bytes;
    uintptr_t module;
    u16 name[256], path[260];
} Entry;
DISPATCH_IMPORT int Module32FirstW(uintptr_t, Entry *);
DISPATCH_IMPORT int Module32NextW(uintptr_t, Entry *);

typedef struct {
    uintptr_t section;
    void *mapped, *base;
    u32 bytes, flags;
    u16 load_order, init_order, uses, name_at;
    char path[256];
} Module;
typedef struct {
    u32 count;
    Module list[];
} Modules;
typedef struct {
    void *reserved[6];
    uintptr_t process, thread;
    u32 flags;
    size_t used, committed, size;
    Modules *modules;
    void *traces, *heaps, *locks, *more[16];
} Buffer;
_Static_assert(sizeof(Entry) == 1080 && sizeof(Module) == 296 && offsetof(Buffer, modules) == 0x60, "layout of Windows");
enum { MODULES = 1, NOT_INVASIVE = 0x80000000u, ROOM = 0x400000 };

NT Buffer *RtlCreateQueryDebugBuffer(u32 size, uint8_t pair) {
    (void)pair;
    if (size < ROOM) size = ROOM;
    Buffer *buffer = VirtualAlloc(NULL, size, 0x3000, 4);
    if (buffer) buffer->used = sizeof *buffer, buffer->committed = buffer->size = size;
    return buffer;
}
NT int RtlDestroyQueryDebugBuffer(Buffer *buffer) {
    return buffer && VirtualFree(buffer, 0, 0x8000) ? 0 : (int)0xc000000d;
}

NT int RtlQueryProcessDebugInformation(uintptr_t process, u32 flags, Buffer *buffer) {
    if (!buffer) return (int)0xc000000d;
    if (!(flags & MODULES) || flags & ~(MODULES | NOT_INVASIVE)) return (int)0xc0000002; // not implemented
    const uintptr_t snapshot = CreateToolhelp32Snapshot(8, (u32)process);
    if (snapshot == UINTPTR_MAX) return (int)(GetLastError() == 5 ? 0xc0000022 : 0xc000000b); // no access, no such process
    Modules *all = (Modules *)((uint8_t *)buffer + sizeof *buffer);
    const size_t most = (buffer->size - sizeof *buffer - sizeof *all) / sizeof(Module);
    Entry entry = {.size = sizeof entry};
    int status = 0;
    all->count = 0;
    for (int more = Module32FirstW(snapshot, &entry); more; more = Module32NextW(snapshot, &entry)) {
        if (all->count == most || all->count == 0xffff) {
            status = (int)0xc0000023; // too small
            break;
        }
        Module *out = &all->list[all->count];
        *out = (Module){.base = entry.base, .bytes = entry.bytes, .uses = 1};
        out->load_order = out->init_order = (u16)all->count++;
        // A longer path does not fit into the record, the name alone may.
        if (!WideCharToMultiByte(0, 0, entry.path, -1, out->path, sizeof out->path, NULL, NULL) &&
            !WideCharToMultiByte(0, 0, entry.name, -1, out->path, sizeof out->path, NULL, NULL))
            out->path[0] = 0;
        for (u32 i = 0; out->path[i]; ++i)
            if (out->path[i] == '\\') out->name_at = (u16)(i + 1);
    }
    CloseHandle(snapshot);
    buffer->process = process;
    buffer->flags = flags;
    buffer->modules = all;
    buffer->used = sizeof *buffer + sizeof *all + all->count * sizeof(Module);
    return status;
}
