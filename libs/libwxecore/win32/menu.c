// SPDX-License-Identifier: MIT
// Process-local empty USER32 menus. Each handle names one live generation,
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

int WIN(GetMenuItemCount, 4) GetMenuItemCount(uintptr_t menu) {
    if (IsMenu(menu)) return 0;
    SetLastError(1401);
    return -1;
}
