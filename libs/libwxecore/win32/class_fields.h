// SPDX-License-Identifier: MIT
// Read the registered class, not the current per-window subclass procedure.
// The kernel supplies the owning class atom for regular and helper windows.
#pragma once
static uintptr_t class_field(uintptr_t hwnd, int index, unsigned width) {
    u32 atom = WxeWindowClassAtom(hwnd, 1);
    if (atom - FIRST_ATOM >= COUNT) {
        SetLastError(1400); // ERROR_INVALID_WINDOW_HANDLE
        return 0;
    }
    lock();
    Class *slot = &classes[atom - FIRST_ATOM];
    const Extended *wc = &slot->wc;
    uintptr_t result = 0;
    unsigned error = 0;
    if (!wc->proc)
        error = 1411; // ERROR_CLASS_DOES_NOT_EXIST
    else switch (index) {
    case -32: result = atom; break;
    case -34: result = wc->small_icon; break;
    case -26: result = wc->style; break;
    case -24: result = wc->proc; break;
    case -20: result = wc->class_extra; break;
    case -18: result = wc->window_extra; break;
    case -16: result = wc->instance; break;
    case -14: result = wc->icon; break;
    case -12: result = wc->cursor; break;
    case -10: result = wc->background; break;
    case -8: result = wc->menu < 65536 ? wc->menu : (uintptr_t)slot->menu; break;
    default:
        // Class bytes are zero-initialized. WXE currently exposes no setter.
        if (index < 0 || (unsigned)index + width > (unsigned)wc->class_extra)
            error = 1413; // ERROR_INVALID_INDEX
    }
    unlock();
    if (error) SetLastError(error);
    return result;
}

u32 WIN(GetClassLongW, 8) GetClassLongW(uintptr_t hwnd, int index) {
    return (u32)class_field(hwnd, index, sizeof(u32));
}

#ifndef _M_IX86
uintptr_t WIN(GetClassLongPtrW, 8) GetClassLongPtrW(uintptr_t hwnd, int index) {
    return class_field(hwnd, index, sizeof(uintptr_t));
}
#endif
