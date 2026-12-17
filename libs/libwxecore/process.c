// SPDX-License-Identifier: MIT
// Win64 current-process inspection. The loader owns the module paths,
// including DOS filenames of images launched under the WXE drive.
#include <stdint.h>
#include <stddef.h>
#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)

IMPORT uintptr_t GetCurrentProcess(void);
IMPORT unsigned GetCurrentProcessId(void);
IMPORT const uint8_t *RtlGetCurrentPeb(void);
IMPORT void SetLastError(unsigned);
IMPORT unsigned GetModuleFileNameW(uintptr_t, uint16_t *, unsigned);
IMPORT unsigned GetModuleFileNameA(uintptr_t, char *, unsigned);

static int reject(unsigned error) {
    SetLastError(error);
    return 0;
}

// Only the current process has a Win64 PEB available in this address
// space. A request for another process must not expose our session.
EXPORT int ProcessIdToSessionId(unsigned pid, unsigned *out) {
    if (!pid || !out)
        return reject(87);
    if (pid != GetCurrentProcessId())
        return reject(5);
    const uint8_t *peb = RtlGetCurrentPeb();
    if (!peb)
        return reject(31);
    *out = *(const unsigned *)(peb + 0x2c0);
    return 1;
}

static unsigned module_path(uintptr_t process, uintptr_t module, void *out, unsigned cap, int wide) {
    if (process != GetCurrentProcess())
        return reject(6);
    if (!out || !cap)
        return reject(87);
    unsigned count = wide ? GetModuleFileNameW(module, out, cap) : GetModuleFileNameA(module, out, cap);
    if (!count)
        return reject(6);
    if (count >= cap)
        SetLastError(122);
    return count;
}

EXPORT unsigned K32GetModuleFileNameExW(uintptr_t process, uintptr_t module, uint16_t *out, unsigned cap) {
    return module_path(process, module, out, cap, 1);
}
EXPORT unsigned K32GetModuleFileNameExA(uintptr_t process, uintptr_t module, char *out, unsigned cap) {
    return module_path(process, module, out, cap, 0);
}

static int image_path(uintptr_t process, unsigned flags, void *out, unsigned *size, int wide) {
    if (!size || !out || flags > 1)
        return reject(87);
    if (flags)
        return reject(50); // No NT device namespace for PROCESS_NAME_NATIVE.
    unsigned count = module_path(process, 0, out, *size, wide);
    if (!count || count >= *size)
        return 0;
    *size = count;
    return 1;
}

EXPORT int QueryFullProcessImageNameW(uintptr_t process, unsigned flags, uint16_t *out, unsigned *size) {
    return image_path(process, flags, out, size, 1);
}
EXPORT int QueryFullProcessImageNameA(uintptr_t process, unsigned flags, char *out, unsigned *size) {
    return image_path(process, flags, out, size, 0);
}

// WXE currently has no per-process affinity restriction. Return the same
// active logical processor mask that anyOS reports to GetSystemInfo.
typedef struct {
    unsigned architecture, page_size;
    uintptr_t minimum, maximum, mask;
    unsigned count, type, granularity;
    uint16_t level, revision;
} SystemInfo;
_Static_assert(sizeof(SystemInfo) == 48 && offsetof(SystemInfo, mask) == 24, "SYSTEM_INFO ABI");
IMPORT void GetSystemInfo(SystemInfo *);
EXPORT int GetProcessAffinityMask(uintptr_t process, uintptr_t *allowed, uintptr_t *active) {
    if (process != GetCurrentProcess())
        return reject(6);
    if (!allowed || !active)
        return reject(87);
    SystemInfo info = {0};
    GetSystemInfo(&info);
    if (!info.mask)
        return reject(31);
    *allowed = *active = info.mask;
    return 1;
}

// The generated DLL has private writable data in each Windows process.
// CoCreateGuid uses the native entropy provider. Publish only one cookie
// if two threads initialize pointer encoding at the same time.
IMPORT unsigned CoCreateGuid(void *);
extern void RaiseException(unsigned, unsigned, unsigned, const uintptr_t *);
static uintptr_t cookie;
static uintptr_t pointer_cookie(void) {
    uintptr_t current = __atomic_load_n(&cookie, __ATOMIC_ACQUIRE);
    if (!current) {
        uint64_t random[2];
        unsigned status = CoCreateGuid(random);
        if (status) {
            // EncodePointer has no error return. Never replace a failed
            // entropy request by an identity transform or a fixed value.
            RaiseException(status, 1, 0, NULL);
            __builtin_unreachable();
        }
        uintptr_t candidate = (random[0] ^ random[1]) | 1;
        if (__atomic_compare_exchange_n(&cookie, &current, candidate, 0, __ATOMIC_ACQ_REL,
                                        __ATOMIC_ACQUIRE))
            current = candidate;
    }
    return current;
}
EXPORT uintptr_t EncodePointer(uintptr_t value) {
    uintptr_t key = pointer_cookie();
    unsigned shift = key & 63;
    value ^= key;
    return (value >> shift) | (value << (64 - shift));
}
EXPORT uintptr_t DecodePointer(uintptr_t value) {
    uintptr_t key = pointer_cookie();
    unsigned shift = key & 63;
    return ((value << shift) | (value >> (64 - shift))) ^ key;
}
