// SPDX-License-Identifier: MIT
#pragma once
static int test_rectangles(uintptr_t user) {
    typedef struct { int x, y; } TestPoint;
    int (__stdcall *set)(int *, int, int, int, int) = GetProcAddress(user, "SetRect");
    int (__stdcall *empty)(int *) = GetProcAddress(user, "IsRectEmpty");
    int (__stdcall *point)(int *, TestPoint) = GetProcAddress(user, "PtInRect");
    int (__stdcall *intersect)(int *, int *, int *) = GetProcAddress(user, "IntersectRect");
    int (__stdcall *merge)(int *, int *, int *) = GetProcAddress(user, "UnionRect");
    int (__stdcall *move)(int *, int, int) = GetProcAddress(user, "OffsetRect");
    int (__stdcall *inflate)(int *, int, int) = GetProcAddress(user, "InflateRect");
    int a[4], b[4];
    return set && empty && point && intersect && merge && move && inflate &&
           set(a, -2, 1, 8, 7) && point(a, (TestPoint){-2, 1}) && !point(a, (TestPoint){8, 1}) &&
           set(b, 5, 2, 11, 6) && intersect(a, a, b) && a[0] == 5 && a[2] == 8 &&
           move(a, -3, 0) && !intersect(a, a, b) && empty(a) && !a[0] && !a[2] &&
           merge(a, a, b) && inflate(a, 2, -1) && a[0] == 3 && a[1] == 3 && a[2] == 13 && a[3] == 5 &&
           set(a, 7, 0, 2, 4) && empty(a);
}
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
    if (!test_rectangles(user) || !set || !get || !drop || !set_a || !get_a || !drop_a || !add || !release)
        return 0;
    uint16_t *(__stdcall *upper)(uint16_t *) = GetProcAddress(user, "CharUpperW");
    uint16_t *(__stdcall *lower)(uint16_t *) = GetProcAddress(user, "CharLowerW");
    uint16_t word[] = {'z', 0x00fc, 0, 'k'};
    if (!upper || !lower || upper(word) != word || word[0] != 'Z' || word[1] != 0x00dc || word[3] != 'k' ||
        lower(word) != word || word[0] != 'z' || word[1] != 0x00fc ||
        (uintptr_t)upper((uint16_t *)'c') != 'C' || (uintptr_t)lower((uint16_t *)'X') != 'x')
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
