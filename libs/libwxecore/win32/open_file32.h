// SPDX-License-Identifier: MIT
// OPENFILENAME for 32-bit programs. The native picker reads the 64-bit
// layout, so widen the structure and copy the results back.
#pragma once
#include "dialog_owner.h"
#include "file_hook.h"
typedef struct {
    u32 size, owner, instance, filters, custom, custom_capacity, index, file, capacity, title_buffer,
        title_capacity, initial_dir, title, flags;
    u16 offset, extension_offset;
    u32 default_extension, data, hook, template_name;
} OpenName32;
_Static_assert(sizeof(OpenName32) == 76, "OPENFILENAMEW without the Windows 2000 fields");
static u32 choose_error;
static int choose_file(u32 service, OpenName32 *n) {
    choose_error = 1; // CDERR_STRUCTSIZE
    if (!n || (n->size != 76 && n->size != 88)) return 0;
    DialogOwner owner;
    uint64_t wide[19] = {152, wxe_dialog_owner(n->owner, &owner), n->instance, n->filters, n->custom,
                         n->custom_capacity | (uint64_t)n->index << 32, n->file, n->capacity, n->title_buffer,
                         n->title_capacity, n->initial_dir, n->title, n->flags, n->default_extension};
    choose_error = 0;
    FileHook hook;
    wxe_file_hook_start(&hook, n, n->flags, (FileHookProc)n->hook, (u32)wide[1]);
    u32 chosen;
    do {
        chosen = wxe_call(service, U(wide), 0, 0, 0);
        if (!chosen) {
            choose_error = wxe_call(0x138, 0, 0, 0, 0);
            break;
        }
        n->index = wide[5] >> 32;
        n->offset = wide[12] >> 32;
        n->extension_offset = wide[12] >> 48;
    } while (!wxe_file_hook_accepts(&hook));
    wxe_file_hook_end(&hook);
    wxe_dialog_owner_done(&owner);
    return chosen != 0;
}
int WIN(GetOpenFileNameW, 4) GetOpenFileNameW(OpenName32 *n) { return choose_file(0x136, n); }
int WIN(GetSaveFileNameW, 4) GetSaveFileNameW(OpenName32 *n) { return choose_file(0x137, n); }
u32 WIN(CommDlgExtendedError, 0) CommDlgExtendedError(void) { return choose_error; }
