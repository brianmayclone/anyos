// SPDX-License-Identifier: MIT
// PE32 dynamic imports through suffixless API sets, using LOAD_LIBRARY_SEARCH_SYSTEM32.
#include <stdint.h>

typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
API __declspec(noreturn) void ExitProcess(U);
API H LoadLibraryExA(const char *, H, U);
API void *GetProcAddress(H, const char *);

static H load(const char *contract) {
    return LoadLibraryExA(contract, 0, 0x800);
}

static void fibers(const char *contract, U base) {
    H module = load(contract);
    CHECK(base, module);
    U (__stdcall *alloc)(void (__stdcall *)(void *)) = GetProcAddress(module, "FlsAlloc");
    int (__stdcall *set)(U, void *) = GetProcAddress(module, "FlsSetValue");
    void *(__stdcall *get)(U) = GetProcAddress(module, "FlsGetValue");
    int (__stdcall *dispose)(U) = GetProcAddress(module, "FlsFree");
    CHECK(base + 1, alloc && set && get && dispose);
    U slot = alloc(0);
    CHECK(base + 2, slot != UINT32_MAX && !get(slot));
    CHECK(base + 3, set(slot, &base) && get(slot) == &base);
    CHECK(base + 4, dispose(slot));
}

void mainCRTStartup(void) {
    fibers("api-ms-win-core-fibers-l1-1-0", 10);
    fibers("api-ms-win-core-fibers-l1-1-1", 20);
    fibers("api-ms-win-core-fibers-l1-1-2", 30);
    CHECK(35, !load("api-ms-win-core-fibers-l1-1-99"));

    H synch = load("api-ms-win-core-synch-l1-2-0");
    CHECK(40, synch);
    int (__stdcall *wait)(const volatile void *, const void *, U, U) = GetProcAddress(synch, "WaitOnAddress");
    CHECK(41, wait);
    volatile U current = 17;
    U other = 18;
    CHECK(42, wait(&current, &other, sizeof current, 0));

    H locale = load("api-ms-win-core-localization-l1-2-1");
    CHECK(50, locale);
    int (__stdcall *info)(const W *, U, W *, int) = GetProcAddress(locale, "GetLocaleInfoEx");
    CHECK(51, info);
    static const W name[] = L"en-US";
    W result[6];
    CHECK(52, info(name, 0x5c, result, 6) == 6); // LOCALE_SNAME
    for (U i = 0; i < 6; ++i) CHECK(53, result[i] == name[i]);

    H app = load("api-ms-win-appmodel-runtime-l1-1-2");
    CHECK(60, app);
    int (__stdcall *policy)(H, int *) = GetProcAddress(app, "AppPolicyGetThreadInitializationType");
    CHECK(61, policy);
    int type = -1;
    CHECK(62, !policy((H)-4, &type) && type == 0);
    ExitProcess(0);
}
