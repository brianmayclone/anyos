// SPDX-License-Identifier: MIT
// Native ARM64 bindings for the shared list box window procedure.
#include "../win32/dispatcher.h"
typedef uintptr_t H;
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT H CreateCompatibleDC(H);
DISPATCH_IMPORT H CreateCompatibleBitmap(H, int, int);
DISPATCH_IMPORT H SelectObject(H, H);
DISPATCH_IMPORT int DeleteDC(H);
DISPATCH_IMPORT int DeleteObject(H);
DISPATCH_IMPORT u32 SetTextColor(H, u32);
DISPATCH_IMPORT u32 SetBkColor(H, u32);
DISPATCH_IMPORT int SetBkMode(H, int);
DISPATCH_IMPORT int BitBlt(H, int, int, int, int, H, int, int, u32);
DISPATCH_IMPORT H CreateSolidBrush(u32);
u16 RegisterClassExW(const void *);
H GetWindowLongPtrW(H, int);
H SetWindowLongPtrW(H, int, H);
H SendMessageW(H, u32, H, H);
H DefWindowProcW(H, u32, H, H);
int GetClientRect(H, void *);
int InvalidateRect(H, const void *, int);
int IsWindowEnabled(H);
H GetFocus(void);
H SetFocus(H);
short GetKeyState(int);
H BeginPaint(H, void *);
int EndPaint(H, const void *);
u32 GetSysColor(int);
H GetSysColorBrush(int);
int FillRect(H, const int *, H);
int FrameRect(H, const int *, H);
int DrawTextW(H, const u16 *, int, int *, u32);

static int legacy_scale(int position, int low, int high, double length) {
    return (int)(((double)position - low) * length / ((double)high - low));
}
static void legacy_box(H dc, int x, int y, int w, int h, u32 color) {
    int rect[] = {x, y, x + w, y + h};
    H brush = CreateSolidBrush(color);
    if (brush) {
        FillRect(dc, rect, brush);
        DeleteObject(brush);
    }
}
#define LEGACY_CALL
#include "../win32/list_box.h"

int wxe_list_is_ansi(H);
static H list_receiver(H h, u32 m, H w, H l) {
    if (m >= 0x180 && m <= 0x1a9 && wxe_list_is_ansi(h))
        return list_proc_a(h, m, w, l);
    return list_proc_w(h, m, w, l);
}

void wxe_register_list_box(void) {
    static u32 registered;
    if (__atomic_load_n(&registered, __ATOMIC_ACQUIRE)) return;
    // CS_GLOBALCLASS | CS_DBLCLKS, one pointer of instance storage.
    H wc[10] = {80 | ((H)0x4008 << 32), (H)list_receiver, (H)8 << 32,
                0, 0, 0, 16, 0, (H)L"ListBox", 0};
    if (RegisterClassExW(wc)) __atomic_store_n(&registered, 1, __ATOMIC_RELEASE);
}

H wxe_list_proc(void) { return (H)list_receiver; }
