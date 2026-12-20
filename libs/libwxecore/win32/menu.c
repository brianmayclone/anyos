// SPDX-License-Identifier: MIT
// Process-local USER32 menus. Each handle names one live generation,
// so destroying a stale handle cannot release a newly allocated menu.
#include "dispatcher.h"

static u32 menus[256], sequence;

uintptr_t WIN(CreateMenu, 0) CreateMenu(void) {
    u32 generation = __atomic_add_fetch(&sequence, 1, __ATOMIC_RELAXED);
    for (u32 i = 0; i < 256; i++) {
        u32 handle = 0x6d000000u | ((generation & 0xffffu) << 8) | i;
        u32 empty = 0;
        if (__atomic_compare_exchange_n(&menus[i], &empty, handle, 0,
                                        __ATOMIC_RELAXED, __ATOMIC_RELAXED))
            return handle;
    }
    SetLastError(1158); // ERROR_NO_MORE_USER_HANDLES
    return 0;
}

int WIN(IsMenu, 4) IsMenu(uintptr_t menu) {
    return menu && __atomic_load_n(&menus[menu & 255], __ATOMIC_RELAXED) == menu;
}

int WIN(DestroyMenu, 4) DestroyMenu(uintptr_t menu) {
    u32 expected = (u32)menu;
    if (menu && expected == menu &&
        __atomic_compare_exchange_n(&menus[menu & 255], &expected, 0, 0,
                                    __ATOMIC_RELAXED, __ATOMIC_RELAXED))
        return 1;
    SetLastError(1401); // ERROR_INVALID_MENU_HANDLE
    return 0;
}

#ifdef _M_X64
// Store generation and command flags together so a stale menu cannot
// mutate a newly allocated slot. Ordinary empty menus have no such entry.
static uint64_t system_state[256];
static const u32 commands[] = {0xf120, 0xf010, 0xf000, 0xf020, 0xf030, 0, 0xf060};
#define COMMANDS (sizeof commands / sizeof commands[0])

void wxe_init_system_menu(uintptr_t menu, u32 style) {
    // Restore, move, size, minimize, maximize, separator, close.
    u32 state = 0;
    if (!(style & 0x21000000)) state |= 3;
    if (style & 0x01000000) state |= 3 << 2;
    if (!(style & 0x40000) || (style & 0x21000000)) state |= 3 << 4;
    if (!(style & 0x20000) || (style & 0x20000000)) state |= 3 << 6;
    if (!(style & 0x10000) || (style & 0x01000000)) state |= 3 << 8;
    __atomic_store_n(&system_state[menu & 255], (menu << 32) | state, __ATOMIC_RELEASE);
}

static int is_system_menu(uintptr_t menu) {
    return (__atomic_load_n(&system_state[menu & 255], __ATOMIC_ACQUIRE) >> 32) == menu;
}

u32 WIN(GetMenuItemID, 8) GetMenuItemID(uintptr_t menu, int index) {
    if (IsMenu(menu) && is_system_menu(menu) && (u32)index < COMMANDS)
        return commands[index];
    return ~0u;
}

int WIN(EnableMenuItem, 12) EnableMenuItem(uintptr_t menu, u32 command, u32 flags) {
    if (!IsMenu(menu)) return -1;
    unsigned index = command;
    if (!(flags & 0x400))
        for (index = 0; index < COMMANDS && commands[index] != command; ++index) {}
    if (index >= COMMANDS) return -1;
    unsigned shift = 2 * index;
    uint64_t *slot = &system_state[menu & 255];
    uint64_t old = __atomic_load_n(slot, __ATOMIC_ACQUIRE);
    while ((old >> 32) == menu) {
        uint64_t next = (old & ~((uint64_t)3 << shift)) | ((flags & 3) << shift);
        if (__atomic_compare_exchange_n(slot, &old, next, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            return (old >> shift) & 3;
    }
    return -1;
}
#endif

int WIN(GetMenuItemCount, 4) GetMenuItemCount(uintptr_t menu) {
    if (IsMenu(menu)) {
#ifdef _M_X64
        if (is_system_menu(menu)) return COMMANDS;
#endif
        return 0;
    }
    SetLastError(1401);
    return -1;
}

#ifdef _M_X64
u32 wxe_menu_count(void) {
    u32 count = 0;
    for (unsigned i = 0; i < 256; ++i)
        count += __atomic_load_n(&menus[i], __ATOMIC_RELAXED) != 0;
    return count;
}
#endif
