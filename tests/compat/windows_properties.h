// SPDX-License-Identifier: MIT
#pragma once
static int test_properties(uintptr_t h, uintptr_t peer) {
    uintptr_t user = GetModuleHandleA("user32.dll"), kernel = GetModuleHandleA("kernel32.dll");
    int (__stdcall *set)(uintptr_t, const uint16_t *, uintptr_t) = GetProcAddress(user, "SetPropW");
    int (__stdcall *set_a)(uintptr_t, const char *, uintptr_t) = GetProcAddress(user, "SetPropA");
    uintptr_t (__stdcall *get)(uintptr_t, const uint16_t *) = GetProcAddress(user, "GetPropW");
    uintptr_t (__stdcall *get_a)(uintptr_t, const char *) = GetProcAddress(user, "GetPropA");
    uintptr_t (__stdcall *drop)(uintptr_t, const uint16_t *) = GetProcAddress(user, "RemovePropW");
    uintptr_t (__stdcall *drop_a)(uintptr_t, const char *) = GetProcAddress(user, "RemovePropA");
    uint16_t (__stdcall *add)(const uint16_t *) = GetProcAddress(kernel, "GlobalAddAtomW");
    uint16_t (__stdcall *release)(uint16_t) = GetProcAddress(kernel, "GlobalDeleteAtom");
    if (!set || !get || !drop || !set_a || !get_a || !drop_a || !add || !release)
        return 0;
    uint16_t id = add(L"WXE.Test.Prop");
    const uint16_t *key = (const uint16_t *)(uintptr_t)id;
    uintptr_t value = UINTPTR_MAX - 100;
    int ok = id && !get(h, key) && set_a(h, "wxe.TEST.prop", 2) && get(h, key) == 2 &&
             set(h, key, value) && get_a(h, "WXE.test.Prop") == value &&
             (!peer || (!get(peer, key) && set(peer, key, 3) && drop(peer, key) == 3)) &&
             drop_a(h, "wxe.test.prop") == value && !drop(h, key) && !get(h, key) &&
             !set(0, key, value) && GetLastError() == 1400 &&
             set(h, L"WXE.ReleaseOnDestroy", value);
    return id && !release(id) && ok;
}
