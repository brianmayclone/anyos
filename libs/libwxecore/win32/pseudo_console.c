// SPDX-License-Identifier: MIT
// CreatePseudoConsole: the console of another program without a window. Two
// threads carry its bytes between the kernel and the pipes of the caller. The
// functions of conpty.dll, which programs bring along, are the same ones.
// PE32+ only: a PE32 program cannot name the console for its child.
#include "dispatcher.h"
#include "pseudo_console.h"

DISPATCH_IMPORT uintptr_t WxePseudoConsole(u32, uintptr_t, const void *, u32);
DISPATCH_IMPORT int DuplicateHandle(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
DISPATCH_IMPORT uintptr_t CreateThread(void *, uintptr_t, u32 (*)(void *), void *, u32, u32 *);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT int CloseHandle(uintptr_t);

enum { MAGIC = 0x43505857, CHUNK = 2048 }; // on the stack, below the size that needs __chkstk
enum { CREATE, OUTPUT, INPUT, SIZE, CLOSE, RELEASE = 6, TRY_WRITE, TRY_READ }; // see pseudo_console.rs
enum { S_OK = 0, E_INVALIDARG = 0x80070057u, E_HANDLE = 0x80070006u, E_OUTOFMEMORY = 0x8007000eu };
struct WxePseudo { u32 magic, id; };
typedef struct { uintptr_t pipe; u32 id; } Pump;

// A zero result means try later. Each retry checks the console lifetime
// before attempting another nonblocking transfer on the caller's pipe.
static u32 transfer(Pump *p, u32 op, const void *data, u32 count) {
    if (p->pipe > UINT32_MAX) return UINT32_MAX;
    return (u32)WxePseudoConsole(op, ((uintptr_t)p->id << 32) | p->pipe, data, count);
}

static u32 pump_input(void *context) {
    Pump *p = context;
    uint8_t data[CHUNK];
    for (;;) {
        u32 count = transfer(p, TRY_READ, data, sizeof data);
        if (count > sizeof data) break;
        if (!count) {
            Sleep(10);
            continue;
        }
        if (WxePseudoConsole(INPUT, p->id, data, count) != count) break;
    }
    CloseHandle(p->pipe);
    HeapFree(GetProcessHeap(), 0, p);
    return 0;
}

static u32 pump_output(void *context) {
    Pump *p = context;
    uint8_t data[CHUNK];
    u32 count, open = 1;
    // Reads on without a reader, or the programs would wait for ever.
    while ((count = (u32)WxePseudoConsole(OUTPUT, p->id, data, sizeof data)) != 0) {
        for (u32 at = 0; open && at < count;) {
            u32 done = transfer(p, TRY_WRITE, data + at, count - at);
            if (done > count - at) open = 0;
            else if (!done) Sleep(10);
            else at += done;
        }
    }
    CloseHandle(p->pipe);
    HeapFree(GetProcessHeap(), 0, p);
    return 0;
}

static int start(u32 (*work)(void *), uintptr_t pipe, u32 id) {
    Pump *p = HeapAlloc(GetProcessHeap(), 0, sizeof *p);
    if (!p) return 0;
    p->id = id;
    // The caller may close its handle at once.
    if (DuplicateHandle(UINTPTR_MAX, pipe, UINTPTR_MAX, &p->pipe, 0, 0, 2)) {
        uintptr_t thread = CreateThread(NULL, 0, work, p, 0, NULL);
        if (thread) return CloseHandle(thread), 1;
        CloseHandle(p->pipe);
    }
    HeapFree(GetProcessHeap(), 0, p);
    return 0;
}

u32 wxe_pseudo_id(const WxePseudo *console) {
    return console && console->magic == MAGIC ? console->id : 0;
}
// `size` is a COORD, the columns below the rows. The only flag asks for the
// position of an existing cursor, which starts at the top here as well.
__declspec(dllexport) u32 CreatePseudoConsole(u32 size, uintptr_t input, uintptr_t output, u32 flags, WxePseudo **out) {
    u32 columns = size & 0xffff, rows = size >> 16;
    if (!out) return E_INVALIDARG;
    *out = NULL;
    if (!columns || columns > 0x7fff || !rows || rows > 0x7fff || (flags & ~0xfu)) return E_INVALIDARG;
    if (!input || input == UINTPTR_MAX || !output || output == UINTPTR_MAX) return E_HANDLE;
    WxePseudo *console = HeapAlloc(GetProcessHeap(), 0, sizeof *console);
    if (!console) return E_OUTOFMEMORY;
    *console = (WxePseudo){MAGIC, (u32)WxePseudoConsole(CREATE, columns, (const void *)(uintptr_t)rows, 0)};
    if (console->id) {
        if (start(pump_output, output, console->id) && start(pump_input, input, console->id)) {
            *out = console;
            return S_OK;
        }
        WxePseudoConsole(CLOSE, console->id, NULL, 0);
    }
    HeapFree(GetProcessHeap(), 0, console);
    return E_OUTOFMEMORY;
}

__declspec(dllexport) u32 ResizePseudoConsole(WxePseudo *console, u32 size) {
    u32 id = wxe_pseudo_id(console);
    if (!id) return E_HANDLE;
    if (!(size & 0xffff) || !(size >> 16) || (size & 0x80008000u)) return E_INVALIDARG;
    return WxePseudoConsole(SIZE, id, (const void *)(uintptr_t)size, 0) ? S_OK : E_HANDLE;
}

// The programs there get CTRL_CLOSE_EVENT.
__declspec(dllexport) void ClosePseudoConsole(WxePseudo *console) {
    u32 id = wxe_pseudo_id(console);
    if (!id) return;
    console->magic = 0;
    WxePseudoConsole(CLOSE, id, NULL, 0);
    HeapFree(GetProcessHeap(), 0, console);
}

// The console ends with its last program and need not be closed for that.
__declspec(dllexport) u32 ReleasePseudoConsole(WxePseudo *console) {
    u32 id = wxe_pseudo_id(console);
    return id && WxePseudoConsole(RELEASE, id, NULL, 0) ? S_OK : E_HANDLE;
}

// Only for the window that the console of Windows has in secret.
__declspec(dllexport) u32 ConptyShowHidePseudoConsole(WxePseudo *console, int show) {
    (void)show;
    return wxe_pseudo_id(console) ? S_OK : E_HANDLE;
}
__declspec(dllexport) u32 ConptyReparentPseudoConsole(WxePseudo *console, uintptr_t window) {
    (void)window;
    return wxe_pseudo_id(console) ? S_OK : E_HANDLE;
}
__declspec(dllexport) u32 ConptyClearPseudoConsole(WxePseudo *console) {
    (void)console; // the terminal clears its own picture
    return wxe_pseudo_id(console) ? S_OK : E_HANDLE;
}
