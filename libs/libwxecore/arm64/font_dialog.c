// SPDX-License-Identifier: MIT
// The native compositor supplies buttons and edits. The font picker also
// needs the process-local Win64 ListBox with one pointer of window data.
#include "../win32/common_dialog.h"
void *malloc(size_t);
void free(void *);
int IsWindowEnabled(uintptr_t);
#define LEGACY_CALL
#include "list_helpers.h"
static void legacy_box(uintptr_t dc, int x, int y, int width, int height, u32 color) {
    const int rect[] = {x, y, x + width, y + height};
    paint_box(dc, rect, color, -1);
}
#include "../win32/list_box.h"

static void font_classes(const u16 *name, DialogProc proc) {
    const struct {
        u32 style;
        DialogProc proc;
        int extra, more;
        uintptr_t module, icon, cursor, brush;
        const u16 *menu, *name;
    } list = {0x4008, list_proc_w, 0, sizeof(uintptr_t), GetModuleHandleW(NULL),
              0, LoadCursorW(0, (const u16 *)32512), 16, NULL, L"ListBox"};
    RegisterClassW(&list);
    field_class(name, proc);
}

#define field_class font_classes
#include "../win32/font_dialog.c"
