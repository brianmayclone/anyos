// SPDX-License-Identifier: MIT
// Texts that a program sends to its list boxes with SendMessageA. The
// procedure of the class takes UTF-16, as every built-in one does, so they are
// converted on the way. Included by controls64.h.
#pragma once
extern uintptr_t wxe_list_procedure(int wide);
extern int wxe_list_has_texts(u32 style);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
void *malloc(size_t);
void free(void *);
static uintptr_t control_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide);

static int list_ansi_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, uintptr_t *result) {
    enum { ADD = 0x180, INSERT, GET = 0x189, LENGTH, SELECT = 0x18c, FIND = 0x18f, FIND_EXACT = 0x1a2, ERROR = -1, NO_ROOM = -2 };
    const int text = m == ADD || m == INSERT || m == SELECT || m == FIND || m == FIND_EXACT;
    if ((!text && m != GET && m != LENGTH) || (m != LENGTH && !l)) return 0;
    if (GetWindowLongPtrW(h, -4) != wxe_list_procedure(1) || !wxe_list_has_texts((u32)GetWindowLongPtrW(h, -16))) return 0;
    int units = text ? MultiByteToWideChar(0, 0, (const char *)l, -1, NULL, 0) : (int)control_message(h, LENGTH, w, 0, 1) + 1;
    if (!text && units <= 0) return *result = (uintptr_t)(intptr_t)ERROR, 1;
    u16 *wide = units > 0 ? malloc((size_t)units * sizeof *wide) : NULL;
    if (!wide) return *result = (uintptr_t)(intptr_t)NO_ROOM, 1;
    if (text) {
        MultiByteToWideChar(0, 0, (const char *)l, -1, wide, units);
        *result = control_message(h, m, w, (uintptr_t)wide, 1);
    } else {
        *result = (uintptr_t)(intptr_t)ERROR;
        if ((int)control_message(h, GET, w, (uintptr_t)wide, 1) >= 0) {
            const int bytes = WideCharToMultiByte(0, 0, wide, -1, NULL, 0, NULL, NULL);
            if (m == GET) WideCharToMultiByte(0, 0, wide, -1, (char *)l, bytes, NULL, NULL);
            *result = (uintptr_t)(bytes - 1);
        }
    }
    free(wide);
    return 1;
}
