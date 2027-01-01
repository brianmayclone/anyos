// SPDX-License-Identifier: MIT
// The procedure of a program for the save dialog, as Windows Forms uses it.
// Confirm the suggested name twice: the program refuses the first answer.
// The exit code is 0 or the number of the line that failed.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define C __stdcall
typedef H(C *Proc)(H, U, H, H);
typedef struct {
    U size;
    H owner, instance;
    const W *filters;
    W *custom;
    U custom_capacity, index;
    W *file;
    U capacity;
    W *title;
    U title_capacity;
    const W *folder, *caption;
    U flags;
    W offset, dot;
    const W *extension;
    H data;
    Proc hook;
    const W *template_name;
    void *reserved;
    U reserved_size, more_flags;
} Request;
typedef struct {
    H from, id;
    U code;
    Request *request;
    const W *file;
} Notice;
_Static_assert(sizeof(Request) == (sizeof(H) == 8 ? 152 : 88), "OPENFILENAMEW");
API void C ExitProcess(U);
API H C GetModuleHandleW(const W *);
API H C CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H C GetParent(H);
API int C GetSaveFileNameW(Request *);
#define K(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static Request r;
static H dialog;
static int started, ready, asked, ended;
static H C hook(H h, U m, H w, H l) {
    (void)w;
    if (m == 0x110) { // WM_INITDIALOG
        K(l == (H)&r && r.data == 77 && !started++);
        dialog = GetParent(h);
        K(dialog && dialog != r.owner);
    }
    if (m == 0x4e) { // WM_NOTIFY
        const Notice *n = (const Notice *)l;
        K(started && !ended && n->request == &r && n->from == dialog);
        if (n->code == (U)-601) ++ready; // CDN_INITDONE
        if (n->code == (U)-606) {        // CDN_FILEOK
            K(r.file[0] && r.file[1] == ':' && r.offset > 2 && r.file[r.offset] == 'h');
            return ++asked == 1;
        }
    }
    if (m == 2) ++ended; // WM_DESTROY
    return 0;
}
void mainCRTStartup(void) {
    static W file[260] = L"hook-test.txt";
    H top = CreateWindowExW(0, L"STATIC", L"Hook", 0x10cf0000, 50, 50, 300, 200, 0, 0, GetModuleHandleW(0), 0);
    K(top);
    r = (Request){.size = sizeof r, .owner = top, .filters = L"Text\0*.txt\0", .index = 1, .file = file, .capacity = 260,
                  .flags = 0x80000 | 0x20, .data = 77, .hook = hook}; // OFN_EXPLORER | OFN_ENABLEHOOK
    K(GetSaveFileNameW(&r));
    K(started == 1 && ready == 1 && asked == 2 && ended == 1);
    // Without the flag nobody is asked. Confirm once more.
    r.flags = 0x80000;
    K(GetSaveFileNameW(&r) && asked == 2 && started == 1);
    ExitProcess(0);
}
