// SPDX-License-Identifier: MIT
// Exercise the isolation-aware code path with real embedded manifests.
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef struct {
    uint32_t size, flags;
    const uint16_t *source;
    uint16_t arch, lang;
    const uint16_t *dir, *resource, *app;
    uintptr_t module;
} TestActivation;
typedef struct {
    uintptr_t id;
    uint32_t flags;
} TestActInfo;
typedef struct {
    uint32_t size, version;
    void *data;
    uint32_t length;
    void *global;
    uint32_t global_length;
    void *section;
    uint32_t section_length;
    uintptr_t context;
    uint32_t roster, flags;
    uintptr_t metadata[5];
} TestActSection;
#define ACT_API __declspec(dllimport) __stdcall
ACT_API uintptr_t GetModuleHandleA(const char *);
ACT_API int QueryActCtxW(unsigned, uintptr_t, const void *, unsigned, void *, size_t, size_t *);
ACT_API uintptr_t CreateActCtxW(const TestActivation *);
ACT_API void AddRefActCtx(uintptr_t);
ACT_API void ReleaseActCtx(uintptr_t);
ACT_API int ActivateActCtx(uintptr_t, uintptr_t *);
ACT_API int DeactivateActCtx(unsigned, uintptr_t);
ACT_API int GetCurrentActCtx(uintptr_t *);
ACT_API int FindActCtxSectionStringW(unsigned, const void *, unsigned, const uint16_t *, TestActSection *);
#undef ACT_API

static unsigned __stdcall act_worker(void *arg) {
    uintptr_t cookie;
    // Let thread teardown unwind this frame.
    return !ActivateActCtx((uintptr_t)arg, &cookie);
}

static int test_activation(void) {
    uintptr_t module = GetModuleHandleA(0), address = (uintptr_t)&act_worker;
    TestActInfo info;
    size_t size = 0;
    if (!module || QueryActCtxW(0x80000010, address, 0, 1, &info, sizeof info - 1, &size) ||
        GetLastError() != 122 || size != sizeof info ||
        !QueryActCtxW(0x80000010, address, 0, 1, &info, sizeof info, 0) || !info.id || info.flags)
        return 1;
    uintptr_t cached = info.id;
    if (!QueryActCtxW(8, module, 0, 1, &info, sizeof info, 0) || info.id != cached)
        return 2;
    ReleaseActCtx(info.id);
    if (QueryActCtxW(8, address, 0, 1, &info, sizeof info, 0) || GetLastError() != 126 ||
        QueryActCtxW(24, module, 0, 1, &info, sizeof info, 0) || GetLastError() != 87 ||
        QueryActCtxW(8, module, 0, 2, &info, sizeof info, 0) || GetLastError() != 50)
        return 3;
    TestActivation a;
    a.size = sizeof a;
    a.flags = 0x88;
    a.module = module;
    a.source = 0;
    a.resource = (const uint16_t *)3;
    if (CreateActCtxW(&a) != UINTPTR_MAX || GetLastError() != 1814)
        return 4;
    a.resource = (const uint16_t *)4;
    if (CreateActCtxW(&a) != UINTPTR_MAX || GetLastError() != 14005)
        return 5;
    a.resource = (const uint16_t *)2;
    uintptr_t id = CreateActCtxW(&a), first, second, current;
    if (!id || id == UINTPTR_MAX || !GetCurrentActCtx(&current) || current)
        return 6;
    AddRefActCtx(id);
    ReleaseActCtx(id);
    if (!ActivateActCtx(id, &first) || !GetCurrentActCtx(&current) || current != id)
        return 7;
    ReleaseActCtx(current);
    if (!QueryActCtxW(4, 0, 0, 1, &info, sizeof info, 0) || info.id != id)
        return 8;
    ReleaseActCtx(info.id);
    TestActSection result;
    result.size = sizeof result;
    if (!FindActCtxSectionStringW(1, 0, 2, L"WIDGET.DLL", &result) ||
        result.context != id || result.version != 1 || result.roster != 1 || !result.data ||
        !result.length || result.length > result.section_length)
        return 9;
    ReleaseActCtx(result.context);
    if (!ActivateActCtx(0, &second) || second == first ||
        FindActCtxSectionStringW(0, 0, 2, L"Widget.dll", &result) || GetLastError() != 14007 ||
        !FindActCtxSectionStringW(0, 0, 2, L"Default.dll", &result) || result.context ||
        !DeactivateActCtx(0, second) || !FindActCtxSectionStringW(0, 0, 2, L"Widget.dll", &result))
        return 10;
    if (!ActivateActCtx(0, &second) || !DeactivateActCtx(1, first) ||
        !GetCurrentActCtx(&current) || current)
        return 11;
    unsigned tid, code;
    uintptr_t thread = CreateThread(0, 0, act_worker, (void *)id, 0, &tid);
    if (!thread || WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code || !CloseHandle(thread))
        return 12;
    ReleaseActCtx(id);
    if (QueryActCtxW(0, id, 0, 1, &info, sizeof info, 0) || GetLastError() != 6)
        return 13;
    return 0;
}
