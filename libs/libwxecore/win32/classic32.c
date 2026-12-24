// SPDX-License-Identifier: MIT
// List box, header, tree, track bar, up-down and hot key controls for PE32. A class is
// registered when a program first asks for it by name.
#include "runtime.h"
extern void *malloc(size_t);
extern void free(void *);
u32 __stdcall CreateCompatibleDC(u32);
u32 __stdcall CreateCompatibleBitmap(u32, int, int);
u32 __stdcall SelectObject(u32, u32);
int __stdcall DeleteDC(u32);
int __stdcall DeleteObject(u32);
int __stdcall BitBlt(u32, int, int, int, int, u32, int, int, u32);
int __stdcall SetBkMode(u32, int);
u32 __stdcall SetBkColor(u32, u32);
u32 __stdcall SetTextColor(u32, u32);
u32 __stdcall GetSysColor(int);
u32 __stdcall GetSysColorBrush(int);
int __stdcall FillRect(u32, const int *, u32);
int __stdcall FrameRect(u32, const int *, u32);
int __stdcall IsWindowEnabled(u32);
u32 __stdcall GetFocus(void);
u32 __stdcall SetFocus(u32);
short __stdcall GetKeyState(int);
int __stdcall ExtTextOutW(u32, int, int, u32, const int *, const u16 *, u32, const int *);
int __stdcall DrawTextW(u32, const u16 *, int, int *, u32);
u32 __stdcall BeginPaint(u32, void *);
int __stdcall EndPaint(u32, const void *);
int __stdcall GetClientRect(u32, int *);
int __stdcall InvalidateRect(u32, const int *, int);
int __stdcall SendMessageW(u32, u32, u32, u32);
int __stdcall DefWindowProcW(u32, u32, u32, u32);
u32 __stdcall GetWindowLongW(u32, int);
u32 __stdcall SetWindowLongW(u32, int, u32);
u16 __stdcall RegisterClassExW(const u32 *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#define GetWindowLongPtrW GetWindowLongW
#define SetWindowLongPtrW SetWindowLongW
#include "classic64.h"

// Programs that use the A functions get a procedure that takes such strings.
u32 wxe_ansi_proc(u32 proc) { return proc == (u32)list_proc_w ? (u32)list_proc_a : proc; }
void wxe_classic_class(const u16 *name) {
    static const char *const names[] = {"sysheader32", "systreeview32", "msctls_trackbar32", NULL, "msctls_updown32", NULL,
                                        "msctls_hotkey32", [16] = "listbox"};
    for (unsigned i = 0; i < sizeof names / sizeof *names; ++i)
        for (unsigned j = 0; names[i]; ++j) {
            u32 c = name[j];
            if (c >= 'A' && c <= 'Z') c += 32;
            if (c != (u8)names[i][j]) break;
            if (!c) {
                legacy_register(1u << i);
                return;
            }
        }
}
