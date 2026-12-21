// SPDX-License-Identifier: MIT
// Each static WNDPROC in gate.asm replaces HWND with its slot index.
// The target and object are data only. Never write instructions into a heap.
#pragma once
typedef u32 (__stdcall *AtlProc)(u32, u32, u32, u32);
typedef struct {
    AtlProc proc;
    u32 object;
    int allocated;
} AtlBinding;

extern const u8 wxe_atl_entries[][16];
static AtlBinding atl_bindings[1024];
static u32 atl_lock;
static void atl_enter(void) {
    while (__atomic_exchange_n(&atl_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void atl_leave(void) { __atomic_store_n(&atl_lock, 0, __ATOMIC_RELEASE); }

static int atl_valid(AtlBinding *p) {
    u32 offset = U(p) - U(atl_bindings);
    return offset < sizeof atl_bindings && offset % sizeof(*p) == 0;
}

AtlBinding *WIN(AtlThunk_AllocateData, 0) AtlThunk_AllocateData(void) {
    atl_enter();
    for (unsigned i = 0; i < sizeof atl_bindings / sizeof *atl_bindings; ++i) {
        if (!atl_bindings[i].allocated) {
            atl_bindings[i].allocated = 1;
            atl_leave();
            return &atl_bindings[i];
        }
    }
    atl_leave();
    SetLastError(8);
    return NULL;
}
void WIN(AtlThunk_InitData, 12) AtlThunk_InitData(AtlBinding *p, AtlProc proc, u32 object) {
    if (!atl_valid(p)) return;
    atl_enter();
    if (p->allocated) {
        p->proc = proc;
        p->object = object;
    }
    atl_leave();
}
AtlProc WIN(AtlThunk_DataToCode, 4) AtlThunk_DataToCode(AtlBinding *p) {
    if (!atl_valid(p)) return NULL;
    atl_enter();
    AtlProc entry = p->allocated ? (AtlProc)wxe_atl_entries[p - atl_bindings] : NULL;
    atl_leave();
    return entry;
}
void WIN(AtlThunk_FreeData, 4) AtlThunk_FreeData(AtlBinding *p) {
    if (!atl_valid(p)) return;
    atl_enter();
    *p = (AtlBinding){0};
    atl_leave();
}
u32 __stdcall wxe_atl_dispatch(u32 index, u32 message, u32 wparam, u32 lparam) {
    if (index >= sizeof atl_bindings / sizeof *atl_bindings) return 0;
    atl_enter();
    AtlBinding binding = atl_bindings[index];
    atl_leave();
    // Call outside the lock. A window procedure may rebind or free itself.
    return binding.proc ? binding.proc(binding.object, message, wparam, lparam) : 0;
}
