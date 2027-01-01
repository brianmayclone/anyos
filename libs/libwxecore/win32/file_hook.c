// SPDX-License-Identifier: MIT
// The procedure that a program gives a file dialog (OFN_ENABLEHOOK), for PE32
// and PE32+. The desktop shows the dialog, so the procedure belongs to a
// hidden window in its place. It hears of the start, of the chosen file, which
// it may refuse, and of the end. Windows Forms reads the chosen name only when
// its procedure is asked.
#include "dispatcher.h"
#include "file_hook.h"
typedef struct {
    u32 size, style;
    void *proc;
    int class_extra, window_extra;
    uintptr_t instance, icon, cursor, background;
    const u16 *menu, *name;
    uintptr_t small_icon;
} HookClass;
typedef struct {
    uintptr_t from, id;
    u32 code;
    void *request;
    const u16 *file;
} Notice;
DISPATCH_IMPORT unsigned short __stdcall RegisterClassExW(const HookClass *);
uintptr_t __stdcall CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, uintptr_t, uintptr_t, uintptr_t, void *);
int __stdcall DestroyWindow(uintptr_t);
uintptr_t __stdcall DefWindowProcW(uintptr_t, u32, uintptr_t, uintptr_t);
enum { ENABLE_HOOK = 0x20, TEMPLATES = 0xc0, EXPLORER = 0x80000, CHILD = 0x40000000, POPUP = (int)0x80000000,
       INIT_DIALOG = 0x110, NOTIFY = 0x4e, DESTROY = 2 };
#define CDN_INITDONE ((u32)-601)
#define CDN_FILEOK ((u32)-606)

static uintptr_t notify(const FileHook *f, u32 code) {
    Notice n = {.from = f->dialog, .code = code, .request = f->request};
    return f->proc(f->window, NOTIFY, 0, (uintptr_t)&n);
}
void wxe_file_hook_start(FileHook *f, void *request, u32 flags, FileHookProc proc, uintptr_t owner) {
    *f = (FileHook){.request = request, .proc = proc};
    // A template adds controls that this dialog does not show.
    if (!proc || (flags & (ENABLE_HOOK | EXPLORER | TEMPLATES)) != (ENABLE_HOOK | EXPLORER)) return;
    static const u16 name[] = L"WxeFileHook";
    static int registered;
    if (!__atomic_exchange_n(&registered, 1, __ATOMIC_ACQ_REL)) {
        const HookClass c = {.size = sizeof c, .proc = (void *)DefWindowProcW, .window_extra = 32, .name = name};
        RegisterClassExW(&c);
    }
    // A hidden popup of no size with a child. The procedure takes the parent
    // of its window for the dialog, and may move or end that one.
    f->dialog = CreateWindowExW(0, name, NULL, (u32)POPUP, 0, 0, 0, 0, owner, 0, 0, NULL);
    f->window = f->dialog ? CreateWindowExW(0, name, NULL, CHILD, 0, 0, 0, 0, f->dialog, 0, 0, NULL) : 0;
    if (!f->window) return;
    f->proc(f->window, INIT_DIALOG, 0, (uintptr_t)request);
    notify(f, CDN_INITDONE);
}
int wxe_file_hook_accepts(const FileHook *f) {
    return !f->window || !notify(f, CDN_FILEOK);
}
void wxe_file_hook_end(const FileHook *f) {
    if (f->window) {
        f->proc(f->window, DESTROY, 0, 0);
        DestroyWindow(f->window);
    }
    if (f->dialog) DestroyWindow(f->dialog);
}
