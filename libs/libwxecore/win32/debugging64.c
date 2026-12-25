// SPDX-License-Identifier: MIT
// Debugging of other PE32+ processes. The kernel stops a process at each
// event and keeps the list of events. Handles that come with an event are
// opened here, in the process of the debugger.
#include "dispatcher.h"
#include "debugging64.h"
#define EXPORT __declspec(dllexport)

DISPATCH_IMPORT uintptr_t WxeDebug(uint64_t, uint64_t, uint64_t, uint64_t);
DISPATCH_IMPORT uintptr_t OpenProcess(u32, int, u32);
DISPATCH_IMPORT uintptr_t OpenThread(u32, int, u32);
DISPATCH_IMPORT uintptr_t CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT int CloseHandle(uintptr_t);
EXPORT u32 K32GetModuleFileNameExW(uintptr_t, uintptr_t, u16 *, u32);
EXPORT int ReadProcessMemory(uintptr_t, const void *, void *, size_t, size_t *);

enum { ATTACH, WAIT, CONTINUE, DETACH, KILL_ON_EXIT, REPORT, BREAK_IN, PRESENT };
enum { EXCEPTION = 1, CREATE_THREAD, CREATE_PROCESS, EXIT_THREAD, EXIT_PROCESS, LOAD_DLL, UNLOAD_DLL, OUTPUT_STRING };
enum { ALL_PROCESS = 0x1fffff, ALL_THREAD = 0x1fffff, PATH_UNITS = 1024 };

// The kernel's form of an event
typedef struct {
    u32 code, process, thread, first_chance;
    uint64_t data[19];
} KernelEvent;
_Static_assert(sizeof(KernelEvent) == 168, "event");

// DEBUG_EVENT
typedef struct {
    u32 code, process, thread;
    union {
        struct { uint64_t record[19]; u32 first_chance; } exception;
        struct { uintptr_t thread; uint64_t teb, start; } create_thread;
        struct {
            uintptr_t file, process, thread;
            uint64_t base;
            u32 debug_offset, debug_size;
            uint64_t teb, start, name;
            uint16_t unicode;
        } create_process;
        u32 exit_code;
        struct { uintptr_t file; uint64_t base; u32 debug_offset, debug_size; uint64_t name; uint16_t unicode; } load;
        uint64_t unload_base;
        struct { uint64_t text; uint16_t unicode, length; } output;
    };
} DebugEvent;
_Static_assert(sizeof(DebugEvent) == 176 && __builtin_offsetof(DebugEvent, exception) == 16, "DEBUG_EVENT");

static const uint8_t *peb(void) {
    const uint8_t *value;
    __asm__("movq %%gs:0x60, %0" : "=r"(value));
    return value;
}
int wxe_debugged(void) { return ((const volatile uint8_t *)peb())[2] != 0; }
int wxe_debug_exception(const void *record, void *context, int first_chance) {
    return (int)WxeDebug(REPORT, (uintptr_t)record, (uintptr_t)context, first_chance);
}

EXPORT int IsDebuggerPresent(void) { return wxe_debugged(); }
EXPORT int CheckRemoteDebuggerPresent(uintptr_t process, int *present) {
    if (!process || !present) {
        SetLastError(87);
        return 0;
    }
    uintptr_t state = process == UINTPTR_MAX ? 1u + wxe_debugged() : WxeDebug(PRESENT, process, 0, 0);
    if (state) *present = state == 2;
    return state != 0;
}

int wxe_debug_child(uintptr_t process) { return (int)WxeDebug(ATTACH, process, 0, 0); }

EXPORT int DebugActiveProcess(u32 id) {
    uintptr_t process = OpenProcess(ALL_PROCESS, 0, id);
    if (!process) return 0;
    int done = wxe_debug_child(process);
    u32 error = done ? 0 : GetLastError();
    CloseHandle(process);
    if (error) SetLastError(error);
    return done;
}
EXPORT int DebugActiveProcessStop(u32 id) { return (int)WxeDebug(DETACH, id, 0, 0); }
EXPORT int DebugSetProcessKillOnExit(int kill) { return (int)WxeDebug(KILL_ON_EXIT, kill != 0, 0, 0); }
EXPORT int DebugBreakProcess(uintptr_t process) { return (int)WxeDebug(BREAK_IN, process, 0, 0); }
EXPORT int ContinueDebugEvent(u32 process, u32 thread, u32 status) {
    return (int)WxeDebug(CONTINUE, process | (uint64_t)thread << 32, status, 0);
}

// The file of a program or library, 0 if it has none
static uintptr_t image_file(uintptr_t process, uint64_t base) {
    u16 path[PATH_UNITS];
    u32 n = K32GetModuleFileNameExW(process, base, path, PATH_UNITS);
    if (!n || n >= PATH_UNITS) return 0;
    uintptr_t file = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
    return file == UINTPTR_MAX ? 0 : file;
}
static uint64_t entry_point(uintptr_t process, uint64_t base) {
    u32 header = 0, entry = 0;
    if (!ReadProcessMemory(process, (void *)(base + 0x3c), &header, 4, NULL) ||
        !ReadProcessMemory(process, (void *)(base + header + 40), &entry, 4, NULL) || !entry) return 0;
    return base + entry;
}

static int wait_event(DebugEvent *out, u32 ms) {
    KernelEvent e;
    if (!out) {
        SetLastError(87);
        return 0;
    }
    if (!WxeDebug(WAIT, ms, (uintptr_t)&e, 0)) return 0;
    __builtin_memset(out, 0, sizeof *out);
    out->code = e.code, out->process = e.process, out->thread = e.thread;
    uintptr_t process = 0;
    switch (e.code) {
    case EXCEPTION:
        for (int i = 0; i < 19; ++i) out->exception.record[i] = e.data[i];
        out->exception.first_chance = e.first_chance;
        break;
    case CREATE_THREAD:
        out->create_thread.thread = OpenThread(ALL_THREAD, 0, e.thread);
        out->create_thread.teb = e.data[0], out->create_thread.start = e.data[1];
        break;
    case CREATE_PROCESS:
        process = OpenProcess(ALL_PROCESS, 0, e.process);
        out->create_process.process = process;
        out->create_process.thread = OpenThread(ALL_THREAD, 0, e.thread);
        out->create_process.file = image_file(process, 0);
        out->create_process.base = e.data[0], out->create_process.teb = e.data[1];
        out->create_process.start = entry_point(process, e.data[0]);
        out->create_process.unicode = 1;
        break;
    case EXIT_THREAD:
    case EXIT_PROCESS: out->exit_code = (u32)e.data[0]; break;
    case LOAD_DLL:
        process = OpenProcess(ALL_PROCESS, 0, e.process);
        out->load.file = image_file(process, e.data[0]);
        out->load.base = e.data[0], out->load.unicode = 1;
        if (process) CloseHandle(process);
        break;
    case UNLOAD_DLL: out->unload_base = e.data[0]; break;
    case OUTPUT_STRING:
        out->output.text = e.data[0];
        out->output.length = e.data[1] > 0xffff ? 0xffff : (uint16_t)e.data[1];
        out->output.unicode = (uint16_t)e.data[2];
        break;
    }
    return 1;
}
EXPORT int WaitForDebugEvent(DebugEvent *out, u32 ms) { return wait_event(out, ms); }
EXPORT int WaitForDebugEventEx(DebugEvent *out, u32 ms) { return wait_event(out, ms); }
