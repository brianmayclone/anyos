// SPDX-License-Identifier: MIT
// Encryption of secrets that stay in memory, changed in place. The key lasts
// as long as the process, or is the one of the user for other processes.
#include "dispatcher.h"
#include <bearssl.h>
#ifdef _M_IX86
#define fail(error) (SetLastError(error), 0)
#else
DISPATCH_IMPORT u32 WxeUserKey(void *, u32);
static int fail(u32 error) { SetLastError(error); return 0; }
#endif
uint8_t __stdcall SystemFunction036(void *, u32);
enum { SAME_PROCESS, CROSS_PROCESS, SAME_LOGON };

static void wipe(void *data, size_t size) {
    volatile uint8_t *at = data;
    while (size--) *at++ = 0;
}
static u32 memory_key(u32 scope, uint8_t key[32]) {
    static uint8_t own[32];
    static volatile int state; // 0 new, 1 in work, 2 ready
    if (scope != SAME_PROCESS)
#ifdef _M_IX86
        return 50; // The key of the user is not available to PE32 programs yet.
#else
        return WxeUserKey(key, scope == SAME_LOGON ? 0 : 1) ? 1312 : 0;
#endif
    int none = 0;
    if (__atomic_compare_exchange_n(&state, &none, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE))
        __atomic_store_n(&state, SystemFunction036(own, sizeof own) ? 2 : 0, __ATOMIC_RELEASE);
    while (__atomic_load_n(&state, __ATOMIC_ACQUIRE) == 1) __asm__ volatile("pause");
    if (__atomic_load_n(&state, __ATOMIC_ACQUIRE) != 2) return 1312;
    __builtin_memcpy(key, own, sizeof own);
    return 0;
}

// CryptProtectMemory: whole AES blocks.
static int crypt_memory(void *data, u32 size, u32 scope, int encrypt) {
    if (!data || size % 16 || scope > SAME_LOGON) return fail(87);
    uint8_t key[32], iv[16] = {0};
    u32 error = memory_key(scope, key);
    if (error) return fail(error);
    if (encrypt) {
        br_aes_ct_cbcenc_keys aes;
        br_aes_ct_cbcenc_init(&aes, key, sizeof key);
        br_aes_ct_cbcenc_run(&aes, iv, data, size);
        wipe(&aes, sizeof aes);
    } else {
        br_aes_ct_cbcdec_keys aes;
        br_aes_ct_cbcdec_init(&aes, key, sizeof key);
        br_aes_ct_cbcdec_run(&aes, iv, data, size);
        wipe(&aes, sizeof aes);
    }
    wipe(key, sizeof key);
    return 1;
}
int WIN(CryptProtectMemory, 12) CryptProtectMemory(void *data, u32 size, u32 scope) {
    return crypt_memory(data, size, scope, 1);
}
int WIN(CryptUnprotectMemory, 12) CryptUnprotectMemory(void *data, u32 size, u32 scope) {
    return crypt_memory(data, size, scope, 0);
}

// RtlEncryptMemory and RtlDecryptMemory take multiples of eight bytes, the
// block size of Triple DES.
static u32 rtl_memory(void *data, u32 size, u32 scope, int encrypt) {
    if (!data || size % 8 || scope > SAME_LOGON) return 0xc000000d; // STATUS_INVALID_PARAMETER
    uint8_t key[32], iv[8] = {0};
    if (memory_key(scope, key)) return 0xc00000bb; // STATUS_NOT_SUPPORTED
    if (encrypt) {
        br_des_ct_cbcenc_keys des;
        br_des_ct_cbcenc_init(&des, key, 24);
        br_des_ct_cbcenc_run(&des, iv, data, size);
        wipe(&des, sizeof des);
    } else {
        br_des_ct_cbcdec_keys des;
        br_des_ct_cbcdec_init(&des, key, 24);
        br_des_ct_cbcdec_run(&des, iv, data, size);
        wipe(&des, sizeof des);
    }
    wipe(key, sizeof key);
    return 0;
}
u32 WIN(SystemFunction040, 12) SystemFunction040(void *data, u32 size, u32 scope) {
    return rtl_memory(data, size, scope, 1);
}
u32 WIN(SystemFunction041, 12) SystemFunction041(void *data, u32 size, u32 scope) {
    return rtl_memory(data, size, scope, 0);
}

// ---- The memory functions that kernel32 and ntdll export beside the macros
void WIN(RtlFillMemory, 12) RtlFillMemory(void *target, size_t count, int value) {
    volatile uint8_t *p = target;
    while (count--) *p++ = (uint8_t)value;
}
void WIN(RtlZeroMemory, 8) RtlZeroMemory(void *target, size_t count) { RtlFillMemory(target, count, 0); }
void WIN(RtlMoveMemory, 12) RtlMoveMemory(void *target, const void *source, size_t count) {
    uint8_t *to = target;
    const uint8_t *from = source;
    if ((uintptr_t)to - (uintptr_t)from >= count) {
        __asm__ volatile("rep movsb" : "+D"(to), "+S"(from), "+c"(count) : : "memory");
    } else {
        while (count--) to[count] = from[count];
    }
}
