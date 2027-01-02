// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef uint32_t u32;
typedef uint16_t u16;
typedef unsigned char u8;
typedef void(__stdcall *Callback)(void *, u32, void *);
#define WIN(name, bytes) __pragma(comment(linker, "/export:" #name "=_" #name "@" #bytes)) __stdcall
#define CRT __declspec(dllexport)
#define U(p) ((u32)(uintptr_t)(p))
#define PTR(addr) ((void *)(uintptr_t)(addr))
#define DWORD(addr) (*(u32 *)PTR(addr))

extern u32 wxe_call(u32, u32, u32, u32, u32);
void __stdcall SetLastError(u32);
static inline u32 teb(void) {
    u32 t;
    __asm__ volatile("movl %%fs:0x18, %0" : "=r"(t));
    return t;
}
// Set while Wow64DisableWow64FsRedirection is active on this thread.
#define NATIVE_FOLDER (*(u32 *)PTR(teb() + 0x850))
// The Windows error behind errno, as __doserrno of the C runtime gives it.
#define SYSTEM_ERRNO (*(u32 *)PTR(teb() + 0x854))
void __stdcall Sleep(u32);
u32 __stdcall GetTickCount(void);
extern u32 wxe_call8(u32, u32, u32, u32, u32, u32, u32, u32, u32);
extern u32 wxe_call12(u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32);

// USER32 metadata shares the lifetime of the owning thread's message queue.
typedef struct {
    u32 proc, instance, parent, id, style, extended, dialog_proc, extra_size, rich_edit, button;
    const u16 *builtin_name; // Static storage, independent of the window procedure.
} WindowInfo;
const u16 *wxe_builtin_name(u32 h);
int bind_window(u32 h, WindowInfo info);
void wxe_owner_draw(u32 h, u32 type);
void wxe_draw_controls(u32 parent, u32 only);
u32 wxe_button_dc(u32 parent, u32 *pixels, u32 width, u32 height);
void wxe_end_button(const u32 *pixels);
// The picture of a control whose parent handles WM_DRAWITEM right now
int wxe_drawn_control(u32 h, u32 **pixels, u32 *width, u32 *height);
void unbind_window(u32 h);
void wxe_finish_input(u32 h, u32 token);
void wxe_radio_tab_stop(u32 h, u32 checked);
u32 wxe_button_dialog_code(u32 hwnd);
int wxe_dialog_target(u32 dialog, u32 target);
u32 __stdcall GetNextDlgTabItem(u32 dialog, u32 current, int back);

int wxe_read_image(void *stream, u8 **bytes, u32 *size);
int wxe_png(const u8 *p, u32 size, u32 max_side, u32 *width, u32 *height, u32 **pixels);

void wxe_release_dialog_font(u32 font);
void wxe_bind_font(u32 hwnd, u32 font);
u32 wxe_font_message(u32 hwnd, u32 msg, u32 font);
void wxe_release_window_dc(u32 hwnd);
enum { UPDATE_PARTS = 128 }; // Keep the PE32 snapshot below one stack page.
int wxe_update_parts(u32 hwnd, int *bounds, void *parts);
void wxe_owe_erase(u32 window, const int *rect); // see erase32.h
void wxe_window_drawn(u32 window);
int wxe_default_erase(u32 window, u32 dc);

u32 *wxe_dc_pixels(u32 handle, int *width, int *height);
void wxe_dc_resized(u32 window);
int wxe_dc_valid(u32 handle, const u32 *pixels, u32 width, u32 height);
void wxe_dc_dirty(u32 dc);
int __stdcall GdiFlush(void);

int wxe_richedit_target(u32 hwnd);
