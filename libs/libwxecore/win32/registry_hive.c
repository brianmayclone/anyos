// SPDX-License-Identifier: MIT
// Registry files of other users, for PE32 and PE32+. Windows gives the right
// to load one to administrators and only after they enabled it. A program in
// WXE never has it, and hears so.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
enum { PRIVILEGE_NOT_HELD = 1314 };

long WIN(RegLoadKeyW, 12) API RegLoadKeyW(uintptr_t key, const u16 *name, const u16 *file) {
    return (void)key, (void)name, (void)file, PRIVILEGE_NOT_HELD;
}
long WIN(RegUnLoadKeyW, 8) API RegUnLoadKeyW(uintptr_t key, const u16 *name) {
    return (void)key, (void)name, PRIVILEGE_NOT_HELD;
}
#ifdef _M_IX86
// WXE keeps one registry view per key and never copies between them.
u32 WIN(RegDisableReflectionKey, 4) RegDisableReflectionKey(u32 key) { return key ? 0 : 6; }
u32 WIN(RegQueryReflectionKey, 8) RegQueryReflectionKey(u32 key, int *disabled) {
    if (!key) return 6;
    if (!disabled) return 87;
    *disabled = 1;
    return 0;
}
#endif
