// SPDX-License-Identifier: MIT
// mscoree.dll, the part of .NET Framework that belongs to Windows itself. It
// finds the installed runtime through the registry and passes each call on to
// that runtime's mscoreei.dll. Without a runtime every function reports so.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API H __stdcall LoadLibraryExW(const W *, H, U);
API void *__stdcall GetProcAddress(H, const char *);
API U __stdcall GetCurrentThreadId(void);
API void __stdcall Sleep(U);
API int __stdcall GetVersionExW(void *);
API H __stdcall GetStdHandle(U);
API int __stdcall WriteFile(H, const void *, U, U *, void *);
API __declspec(noreturn) void __stdcall ExitProcess(U);
API long __stdcall RegOpenKeyExW(H, const W *, U, U, H *);
API long __stdcall RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long __stdcall RegEnumValueW(H, U, W *, U *, U *, U *, void *, U *);
API long __stdcall RegCloseKey(H);

enum { NO_RUNTIME = 0x80131700 }; // CLR_E_SHIM_RUNTIMELOAD
#define ROOT L"SOFTWARE\\Microsoft\\.NETFramework"

// InstallRoot names a directory for all versions. The policy key of version 4
// lists the build numbers that are installed.
static H find_runtime(void) {
    W path[260];
    H key;
    U type = 0, bytes = 200 * sizeof(W), best = 0;
    if (RegOpenKeyExW(0x80000002u, ROOT, 0, 0x20019, &key))
        return 0;
    long error = RegQueryValueExW(key, L"InstallRoot", 0, &type, path, &bytes);
    RegCloseKey(key);
    U n = bytes / sizeof(W);
    if (error || (type != 1 && type != 2) || !n || n > 200)
        return 0;
    while (n && !path[n - 1])
        --n;
    if (!n)
        return 0;
    if (path[n - 1] != '\\')
        path[n++] = '\\';
    if (RegOpenKeyExW(0x80000002u, ROOT L"\\Policy\\v4.0", 0, 0x20019, &key))
        return 0;
    for (U i = 0; i < 1000; ++i) {
        W name[16];
        U length = 16, build = 0;
        error = RegEnumValueW(key, i, name, &length, 0, 0, 0, 0);
        if (error == 259)
            break;
        if (error || !length || length > 6)
            continue;
        U k = 0;
        for (; k < length && name[k] >= '0' && name[k] <= '9'; ++k)
            build = build * 10 + name[k] - '0';
        if (k == length && build > best)
            best = build;
    }
    RegCloseKey(key);
    if (!best)
        return 0;
    for (const W *s = L"v4.0."; *s; ++s)
        path[n++] = *s;
    W digits[8];
    U count = 0;
    for (; best; best /= 10)
        digits[count++] = '0' + best % 10;
    while (count)
        path[n++] = digits[--count];
    const W *file = L"\\mscoreei.dll";
    do
        path[n++] = *file;
    while (*file++);
    return LoadLibraryExW(path, 0, 8); // LOAD_WITH_ALTERED_SEARCH_PATH
}

// The ordinal is also the index. These two do not have a fixed one.
enum { EXE_MAIN = 141, EXE_MAIN2, COUNT };
static const char *const functions[COUNT] = {
#define X(ordinal, name, bytes) [ordinal] = #name,
#include "mscoree_exports.h"
#undef X
    [EXE_MAIN] = "_CorExeMain",
    [EXE_MAIN2] = "_CorExeMain2",
};
static void *volatile target[COUNT];
static H self;
static volatile H runtime;
static volatile U owner, ready;
typedef int(__stdcall *Attach)(H, U, void *);
static Attach attach; // mscoreei.dll follows the life of this library

// The first caller loads the runtime, others wait for it. The runtime can
// call back into this library from the same thread while it starts.
static H load_runtime(void) {
    U me = GetCurrentThreadId(), none = 0;
    if (__atomic_load_n(&ready, __ATOMIC_ACQUIRE) || owner == me)
        return runtime;
    while (!__atomic_compare_exchange_n(&owner, &none, me, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
        none = 0;
        Sleep(1);
    }
    if (!ready && (runtime = find_runtime())) {
        Attach start = (Attach)GetProcAddress(runtime, "OnShimDllMainCalled");
        if (start)
            start(self, 1, 0);
        attach = start;
        __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    }
    __atomic_store_n(&owner, 0, __ATOMIC_RELEASE);
    return runtime;
}

// Two threads may do the same work here. Both get the same answer.
__attribute__((used)) void *__cdecl shim_resolve(U index) {
    void *result = target[index];
    if (result)
        return result;
    H module = load_runtime();
    if (!module)
        return 0;
    result = GetProcAddress(module, index == 24 ? (const char *)24 : functions[index]);
    return target[index] = result;
}

// Each function looks up its target once and then jumps there with the
// caller's registers, stack and return address unchanged.
#define TEXT_(x) #x
#define TEXT(x) TEXT_(x)
#ifdef _M_IX86
#define X(ordinal, name, bytes)                                                     \
    __asm__(".text\n.globl _shim_" #name "\n_shim_" #name ":\n"                     \
            "pushl %ecx\n pushl %edx\n pushl $" TEXT(ordinal) "\n"                  \
            "calll _shim_resolve\n addl $4, %esp\n"                                 \
            "popl %edx\n popl %ecx\n testl %eax, %eax\n"                            \
            "je 1f\n jmpl *%eax\n"                                                  \
            "1: movl $0x80131700, %eax\n retl $" TEXT(bytes) "\n");
#else
#define X(ordinal, name, bytes)                                                     \
    __asm__(".text\n.globl shim_" #name "\nshim_" #name ":\n"                       \
            "movl $" TEXT(ordinal) ", %eax\n jmp shim_common\n");
__asm__(".text\n"
        ".globl shim_common\n"
        ".def shim_common; .scl 2; .type 32; .endef\n"
        ".seh_proc shim_common\n"
        "shim_common:\n"
        "subq $0x68, %rsp\n"
        ".seh_stackalloc 0x68\n"
        ".seh_endprologue\n"
        "movq %rcx, 0x20(%rsp)\n movq %rdx, 0x28(%rsp)\n"
        "movq %r8, 0x30(%rsp)\n movq %r9, 0x38(%rsp)\n"
        "movups %xmm0, 0x40(%rsp)\n movups %xmm1, 0x50(%rsp)\n"
        "movl %eax, %ecx\n"
        "callq shim_resolve\n"
        "movups 0x50(%rsp), %xmm1\n movups 0x40(%rsp), %xmm0\n"
        "movq 0x38(%rsp), %r9\n movq 0x30(%rsp), %r8\n"
        "movq 0x28(%rsp), %rdx\n movq 0x20(%rsp), %rcx\n"
        "addq $0x68, %rsp\n"
        "testq %rax, %rax\n"
        "je 1f\n"
        "rex64 jmpq *%rax\n"
        "1: movl $0x80131700, %eax\n"
        "retq\n"
        ".seh_endproc\n");
#endif
#include "mscoree_exports.h"
#undef X

static __declspec(noreturn) void missing(void) {
    static const char text[] = "This program needs Microsoft .NET Framework 4, which is not installed.\r\n";
    U sent;
    WriteFile(GetStdHandle(-12), text, sizeof text - 1, &sent, 0);
    ExitProcess(NO_RUNTIME);
}

// Start of every program without native code.
int __stdcall shim_CorExeMain(void) {
    int(__stdcall * main)(void) = shim_resolve(EXE_MAIN);
    if (!main)
        missing();
    return main();
}
int __stdcall shim_CorExeMain2(uint8_t *image, U bytes, W *name, W *loader, W *line) {
    int(__stdcall * main)(uint8_t *, U, W *, W *, W *) = shim_resolve(EXE_MAIN2);
    if (!main)
        missing();
    return main(image, bytes, name, loader, line);
}
// Ordinal 142, without a name. The runtime asks for the system version here.
int __stdcall shim_version(void *info) { return GetVersionExW(info); }
// The loader checks images itself before it maps them.
long __stdcall shim_CorValidateImage(void **base, const W *name) {
    (void)name;
    return base && *base ? 0 : 0xc000000d;
}
void __stdcall shim_CorImageUnloading(void *base) { (void)base; }

int __stdcall DllMain(H module, U reason, void *reserved) {
    if (reason == 1)
        self = module;
    else if (attach)
        attach(module, reason, reserved);
    return 1;
}
