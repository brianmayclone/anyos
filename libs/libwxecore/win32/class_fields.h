// SPDX-License-Identifier: MIT
// Read the registered class, not the current per-window subclass procedure.
// The kernel supplies the owning class atom for regular and helper windows.
#pragma once
#include "desktop_window.h"
#include "window_table.h"
// Access metadata under the same lock as registration and GetClassInfo.
// A class's extra bytes are independent of every HWND's extra bytes.
static uintptr_t class_field(uintptr_t hwnd, int index, unsigned width, int write, uintptr_t value) {
    u32 atom = WxeWindowClassAtom(hwnd, 1);
    if (atom == 0x82 && !write && index == -32) return atom; // GCW_ATOM for STATIC
    if (atom - FIRST_ATOM >= COUNT) {
        SetLastError(1400); // ERROR_INVALID_WINDOW_HANDLE
        return 0;
    }
    lock();
    Class *slot = &classes[atom - FIRST_ATOM];
    Extended *wc = &slot->wc;
    uintptr_t result = 0;
    unsigned error = 0;
    if (!wc->proc) {
        error = 1411;
    } else if (index >= 0) {
        if ((unsigned)index + width > (unsigned)wc->class_extra) {
            error = 1413;
        } else {
            if (write && !slot->extra) {
                slot->extra = malloc(wc->class_extra);
                if (slot->extra)
                    __builtin_memset(slot->extra, 0, wc->class_extra);
                else
                    error = 8;
            }
            if (slot->extra) {
                // Class offsets are byte offsets, including unaligned fields.
                for (unsigned i = 0; i < width; ++i) {
                    result |= (uintptr_t)slot->extra[index + i] << (8 * i);
                    if (write)
                        slot->extra[index + i] = (unsigned char)(value >> (8 * i));
                }
            }
        }
    } else {
        Handle *field = NULL;
        switch (index) {
        case -32: result = atom; break;
        case -34: field = &wc->small_icon; break;
        case -26:
            result = wc->style;
            if (write) {
                // The namespace is fixed at registration, even for style changes.
                if ((wc->style ^ value) & 0x4000)
                    error = 87;
                else
                    wc->style = (u32)value;
            }
            break;
        case -24:
            if (write && value < 65536)
                error = 87;
            else
                field = &wc->proc;
            break;
        case -20: result = wc->class_extra; break;
        case -18: result = wc->window_extra; break;
        case -16: result = wc->instance; break;
        case -14: field = &wc->icon; break;
        case -12: field = &wc->cursor; break;
        case -10: field = &wc->background; break;
        case -8: result = wc->menu < 65536 ? wc->menu : (uintptr_t)slot->menu; break;
        default: error = 1413; break;
        }
        if (field) {
            result = *field;
            if (write && width != sizeof(Handle))
                error = 1413;
            else if (write)
                *field = value;
        } else if (write && index != -26 && !error) {
            error = 1413;
        }
    }
    unlock();
    if (error) {
        SetLastError(error);
        return 0;
    }
    return result;
}

u32 WIN(GetClassLongW, 8) GetClassLongW(uintptr_t hwnd, int index) {
    return (u32)class_field(hwnd, index, sizeof(u32), 0, 0);
}
u32 WIN(GetClassLongA, 8) GetClassLongA(uintptr_t hwnd, int index) {
    return GetClassLongW(hwnd, index);
}
u32 WIN(SetClassLongW, 12) SetClassLongW(uintptr_t hwnd, int index, u32 value) {
    return (u32)class_field(hwnd, index, sizeof(u32), 1, value);
}
u32 WIN(SetClassLongA, 12) SetClassLongA(uintptr_t hwnd, int index, u32 value) {
    return SetClassLongW(hwnd, index, value);
}
#ifndef _M_IX86
uintptr_t WIN(GetClassLongPtrW, 8) GetClassLongPtrW(uintptr_t hwnd, int index) {
    return class_field(hwnd, index, sizeof(uintptr_t), 0, 0);
}
uintptr_t WIN(GetClassLongPtrA, 8) GetClassLongPtrA(uintptr_t hwnd, int index) {
    return GetClassLongPtrW(hwnd, index);
}
uintptr_t WIN(SetClassLongPtrW, 12) SetClassLongPtrW(uintptr_t hwnd, int index, uintptr_t value) {
    return class_field(hwnd, index, sizeof(uintptr_t), 1, value);
}
uintptr_t WIN(SetClassLongPtrA, 12) SetClassLongPtrA(uintptr_t hwnd, int index, uintptr_t value) {
    return SetClassLongPtrW(hwnd, index, value);
}
#endif

#ifndef _M_IX86
DISPATCH_IMPORT
#endif
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

// Copy under the registration lock. Conversion and writes to application
// buffers happen after releasing it, including on the truncation path.
static int window_class_name(Handle hwnd, void *out, int capacity, int wide) {
    if (!out || capacity <= 0) {
        SetLastError(87);
        return 0;
    }
    u16 name[256];
    int length = 0;
    const u16 *source = NULL;
#ifndef _M_IX86
    extern const u16 *wxe_builtin_name(uintptr_t);
#endif
    source = wxe_builtin_name(hwnd);
    lock();
    extern u32 wxe_departing_atom(uintptr_t);
    u32 atom = source ? 0 : WxeWindowClassAtom(hwnd, 1);
    if (!source && !atom) atom = wxe_departing_atom((uintptr_t)hwnd);
    u32 index = atom - FIRST_ATOM;
    if ((uintptr_t)hwnd == DESKTOP_WINDOW) source = DESKTOP_CLASS;
    else if (atom == 0x82) source = L"Static";
    else if (index < COUNT && classes[index].wc.proc) source = classes[index].name;
    static const u16 own_static[] = L"WxeStatic"; // without a parent, see static_box.c
    if (source && !__builtin_memcmp(source, own_static, sizeof own_static)) source = L"Static";
#ifndef _M_IX86
    static const u16 dialog[] = L"WXE64Dialog"; // see dialog_atom
    if (source && !__builtin_memcmp(source, dialog, sizeof dialog)) source = L"#32770";
#endif
    if (source) {
        while (length < 255 && source[length]) {
            name[length] = source[length];
            ++length;
        }
    }
    unlock();
#ifndef _M_IX86
    extern int wxe_peer_class(uintptr_t, u16 *);
    if (!length && wxe_peer_class((uintptr_t)hwnd, name))
        while (length < 255 && name[length]) ++length;
#endif
    if (!length) {
        SetLastError(1400);
        return 0;
    }
    if (wide) {
        u16 *dest = out;
        if (length >= capacity) length = capacity - 1;
        for (int i = 0; i < length; ++i) dest[i] = name[i];
        dest[length] = 0;
    } else {
        char bytes[1024], *dest = out;
        length = WideCharToMultiByte(0, 0, name, length, bytes, sizeof(bytes), NULL, NULL);
        if (!length) return 0;
        if (length >= capacity) length = capacity - 1;
        for (int i = 0; i < length; ++i) dest[i] = bytes[i];
        dest[length] = 0;
    }
    return length;
}

int WIN(GetClassNameA, 12) GetClassNameA(Handle hwnd, char *out, int capacity) {
    return window_class_name(hwnd, out, capacity, 0);
}
int WIN(GetClassNameW, 12) GetClassNameW(Handle hwnd, u16 *out, int capacity) {
    return window_class_name(hwnd, out, capacity, 1);
}

// Class metadata is local to the PE process. Keep converted strings alive
// until the slot is reused, including when the lookup key was an atom.
static char ansi_name[COUNT][1024], ansi_menu[COUNT][1024];
static int query_class(Handle instance, const void *key, void *out, int wide, int extended) {
    u16 name[256];
    if (!key || !out) {
        SetLastError(87);
        return 0;
    }
    if (!wide && (Handle)key >= 65536) {
        if (!copy_name(name, (Handle)key, 0)) {
            SetLastError(1411);
            return 0;
        }
        key = name;
    }
#ifdef _M_IX86
    int base = builtin_index((Handle)key, 1);
    if (base >= 0) {
        // The arrow cursor, no icon, no background: controls paint themselves.
        Extended info = {.size = sizeof info, .style = builtin_classes[base].style,
                         .proc = U(wide ? builtin_classes[base].proc : builtin_classes[base].proc_a),
                         .window_extra = CONTROL_EXTRA,
                         .instance = instance, .cursor = LoadCursorW(0, (const u16 *)32512),
                         .name = wide ? (Handle)builtin_classes[base].name : (Handle)builtin_classes[base].ansi};
        __atomic_store_n(&queried_control, base + 1, __ATOMIC_RELAXED);
        __builtin_memcpy(out, extended ? &info.size : &info.style, extended ? sizeof info : 40);
        return 1;
    }
    if ((Handle)key == LISTBOX_ATOM) key = L"ListBox";
    if ((Handle)key == SCROLLBAR_ATOM) key = L"ScrollBar";
    if ((Handle)key >= 65536) wxe_classic_class(key);
#else
    Extended control;
    if (query_control(instance, (Handle)key, wide, &control)) {
        if (!extended) control.size = control.style, control.style = 0;
        __builtin_memcpy(out, &control, extended ? sizeof control : 72);
        return 1;
    }
    if ((Handle)key >= 65536) wxe_classic_class(key);
#endif
    lock();
    u32 index = WxeLookupClassW(key, instance) - FIRST_ATOM;
    if (index >= COUNT || !classes[index].wc.proc ||
        (classes[index].wc.instance != instance && !(classes[index].wc.style & 0x4000))) {
        unlock();
        SetLastError(1411);
        return 0;
    }
    Class *slot = &classes[index];
    Extended result = slot->wc;
    if (!wide && (!WideCharToMultiByte(0, 0, slot->name, -1, ansi_name[index], 1024, NULL, NULL) ||
        (result.menu >= 65536 && !WideCharToMultiByte(0, 0, slot->menu, -1, ansi_menu[index], 1024, NULL, NULL)))) {
        unlock();
        SetLastError(1113);
        return 0;
    }
#ifdef _M_IX86
    if (!wide) result.proc = wxe_ansi_proc(result.proc);
#endif
    result.name = wide ? (Handle)slot->name : (Handle)ansi_name[index];
    if (result.menu >= 65536)
        result.menu = wide ? (Handle)slot->menu : (Handle)ansi_menu[index];
    unlock();
    if (extended) {
        *(Extended *)out = result;
    } else {
        // WNDCLASS lacks cbSize and hIconSm. Win64 retains four padding
        // bytes between style and the first pointer, Win32 has none.
#ifdef _M_IX86
        __builtin_memcpy(out, &result.style, 40);
#else
        result.size = result.style;
        result.style = 0;
        __builtin_memcpy(out, &result, 72);
#endif
    }
    return 1;
}

int WIN(GetClassInfoA, 12) GetClassInfoA(Handle instance, const char *key, void *out) {
    return query_class(instance, key, out, 0, 0);
}
int WIN(GetClassInfoW, 12) GetClassInfoW(Handle instance, const u16 *key, void *out) {
    return query_class(instance, key, out, 1, 0);
}
int WIN(GetClassInfoExA, 12) GetClassInfoExA(Handle instance, const char *key, Extended *out) {
    return query_class(instance, key, out, 0, 1);
}
int WIN(GetClassInfoExW, 12) GetClassInfoExW(Handle instance, const u16 *key, Extended *out) {
    return query_class(instance, key, out, 1, 1);
}

u32 __stdcall GetWindowThreadProcessId(Handle, u32 *);

// The A/W choice belongs to the registered procedure. Applications can
// create a window using either spelling of CreateWindowEx with the same atom.
// A procedure set later decides anew.
int WIN(IsWindowUnicode, 4) IsWindowUnicode(Handle hwnd) {
    wxe_window_lock();
    int kind = wxe_window_text_kind(hwnd);
    wxe_window_unlock();
    if (kind != TEXT_OF_CLASS) return kind == TEXT_WIDE;
    lock();
    u32 index = WxeWindowClassAtom(hwnd, 1) - FIRST_ATOM;
    if (index < COUNT && classes[index].wc.proc) {
        int wide = classes[index].unicode;
        unlock();
        return wide;
    }
    unlock();
    // Native controls have no PE class binding and use Unicode internally.
    if (hwnd && GetWindowThreadProcessId(hwnd, NULL))
        return 1;
    SetLastError(1400);
    return 0;
}
