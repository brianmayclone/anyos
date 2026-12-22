// SPDX-License-Identifier: MIT
// Native Linux/i386 test of the actual PE32 BSTR implementation, no multilib libc:
// clang -m32 -std=c11 -ffreestanding -fshort-wchar -fno-stack-protector -fno-builtin \
//   -Os -ffunction-sections -fdata-sections -Wl,--gc-sections -nostdlib -static \
//   tests/compat/windows_automation_wire.c libs/libwxecore/win32/automation.c -o /tmp/wire
#include "../../libs/libwxecore/win32/automation.h"
#include "../../libs/libwxecore/automation_wire.h"

#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (0)
static uint8_t bytes[WXE_WIRE_MAX + 1];
static int allocations, fail_after = -1;
static uint32_t arena[32768], used;

void *malloc(size_t size) {
    unsigned words = (size + 3) / 4;
    if (fail_after == 0 || words + 1 > 32768 - used) return 0;
    if (fail_after > 0) --fail_after;
    ++allocations;
    arena[used++] = 1;
    void *result = &arena[used];
    used += words;
    return result;
}
void free(void *p) {
    if (!p) return;
    if (((uint32_t *)p)[-1] != 1) __builtin_trap();
    ((uint32_t *)p)[-1] = 0;
    --allocations;
}
void *memset(void *dst, int c, size_t n) {
    for (size_t i = 0; i < n; ++i) ((uint8_t *)dst)[i] = c;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    for (size_t i = 0; i < n; ++i) ((uint8_t *)dst)[i] = ((const uint8_t *)src)[i];
    return dst;
}

static int roundtrip(void) {
    // Writable TypeInfo arguments never cross a proxy boundary, even
    // if a caller changes the metadata format tag.
    uint8_t meta[64] = {'W','X','T',2,1, [20]=8,1, [28]=7,1,2,2,
                        8,3,1,1, 12,10,1,1};
    WxeInterface shape;
    CHECK(wxe_abi_decode_for(&shape, meta+4, meta, sizeof meta, WXE_ABI_TYPEINFO));
    CHECK(!wxe_abi_decode_local(&shape, meta+4, meta, sizeof meta));
    CHECK(!wxe_abi_decode(&shape, meta+4, meta, sizeof meta));
    meta[2] = 'L';
    CHECK(!wxe_abi_decode_local(&shape, meta+4, meta, sizeof meta));
    meta[2] = 'A'; meta[3] = 1;
    CHECK(!wxe_abi_decode(&shape, meta+4, meta, sizeof meta));
    meta[2] = 'T'; meta[3] = 2;
    meta[32] = 12; meta[33] = 10; meta[37] = 3;
    CHECK(!wxe_abi_decode_for(&shape, meta+4, meta, sizeof meta, WXE_ABI_TYPEINFO));

    const uint16_t src[] = {'x', 'a', 0, 'b'};
    uint16_t *value = NULL;
    CHECK(SysReAllocStringLen(&value, src, 4));
    CHECK(SysReAllocStringLen(&value, value + 1, 3));
    CHECK(SysStringLen(value) == 3 && value[0] == 'a' && !value[1] && value[2] == 'b' && !value[3]);
    uint16_t *old = value;
    fail_after = 0;
    CHECK(!SysReAllocStringLen(&value, src, 4) && value == old);
    fail_after = -1;
    CHECK(!SysReAllocStringLen(&value, NULL, UINT32_MAX) && value == old);
    CHECK(SysReAllocStringLen(&value, NULL, 0) && value && !SysStringLen(value));
    SysFreeString(value);
    CHECK(!allocations);

    WxeMethod m = {-3, 7, 1, 8, 8, {
        {8,1,0,1}, {11,1,0,1}, {3,1,0,1}, {8,1,0,1},
        {8,1,0,1}, {11,2,1,1}, {3,2,1,1}, {8,10,1,1}
    }};
    uint16_t *input = SysAllocStringByteLen("a\0\0\0b",5), *empty = SysAllocStringLen(0,0);
    uint16_t *out = 0;
    uint32_t boolean = 0xaabb0000, number = 0;
    uint32_t args[] = {(uint32_t)input, 65535, 0x80000002, 0, (uint32_t)empty,
                       (uint32_t)&boolean, (uint32_t)&number, (uint32_t)&out};
    uint32_t len = sizeof(bytes), hr = 99;
    CHECK(wxe_wire_encode_request(&m, args, bytes, &len) == 0);
    CHECK(bytes[0] == 7 && len == 55);
    WxeDecodedArgs d;
    for (unsigned i = 0; i < len; ++i) {
        CHECK(wxe_wire_decode_request(&m, bytes, i, &d) != 0 && allocations == 2);
    }
    for (unsigned i = 0; i < 32; ++i) {
        bytes[i] ^= 1;
        CHECK(wxe_wire_decode_request(&m, bytes, len, &d) != 0 && allocations == 2);
        bytes[i] ^= 1;
    }
    CHECK(wxe_wire_decode_request(&m, bytes, len+1, &d) != 0 && allocations == 2);
    fail_after = 1;
    CHECK(wxe_wire_decode_request(&m, bytes, len, &d) == WXE_WIRE_MEMORY && allocations == 2);
    fail_after = -1;
    CHECK(wxe_wire_decode_request(&m, bytes, len, &d) == 0);
    CHECK(d.args[0] != args[0] && SysStringByteLen((uint16_t *)d.args[0]) == 5);
    CHECK(((char *)d.args[0])[4] == 'b' && d.args[1] == UINT32_MAX && d.args[2] == args[2]);
    CHECK(!d.args[3] && d.args[4] && !SysStringByteLen((uint16_t *)d.args[4]));
    *(uint16_t *)d.args[5] = 65535;
    *(uint32_t *)d.args[6] = 0x80000001;
    *(uint16_t **)d.args[7] = SysAllocStringByteLen("R\0\0Z",4);
    len = sizeof(bytes);
    CHECK(!wxe_wire_encode_reply(&m, &d, 1, bytes, &len));
    for (unsigned i = 0; i < len; ++i)
        CHECK(wxe_wire_decode_reply(&m, bytes, i, args, &hr) != 0);
    fail_after = 0;
    CHECK(wxe_wire_decode_reply(&m, bytes, len, args, &hr) == WXE_WIRE_MEMORY);
    fail_after = -1;
    CHECK(wxe_wire_decode_reply(&m, bytes, len+1, args, &hr) != 0);
    CHECK(hr == 99 && number == 0 && boolean == 0xaabb0000 && !out && allocations == 5);
    CHECK(!wxe_wire_decode_reply(&m, bytes, len, args, &hr));
    CHECK(hr == 1 && number == 0x80000001 && boolean == 0xaabbffff);
    CHECK(out && out != *(uint16_t **)d.args[7] && SysStringByteLen(out) == 4);
    SysFreeString(out);
    out = 0;
    number = 3;
    CHECK(!wxe_wire_encode_reply(&m, &d, 0x80004005, bytes, &len));
    CHECK(!wxe_wire_decode_reply(&m, bytes, len, args, &hr));
    CHECK(hr == 0x80004005 && number == 3 && !out);
    wxe_wire_free(&d);
    SysFreeString(input);
    SysFreeString(empty);
    CHECK(!allocations);
    return 0;
}

static int bounds(void) {
    WxeMethod m = {42, 63, 2, 1, 1, {{8,1,0,1}}};
    WxeDecodedArgs d;
    uint32_t len = sizeof(bytes), arg = (uint32_t)SysAllocStringByteLen(0, WXE_WIRE_MAX-15);
    CHECK(!wxe_wire_encode_request(&m, &arg, bytes, &len) && len == WXE_WIRE_MAX);
    CHECK(!wxe_wire_decode_request(&m, bytes, len, &d));
    wxe_wire_free(&d);
    CHECK(wxe_wire_decode_request(&m, bytes, len+1, &d) != 0);
    --len;
    CHECK(wxe_wire_encode_request(&m, &arg, bytes, &len) == WXE_WIRE_SHORT);
    SysFreeString((uint16_t *)arg);
    CHECK(!allocations);
    m.args[0] = (WxeParam){29,1,1,1};
    len = sizeof(bytes);
    arg = 1;
    CHECK(wxe_wire_encode_request(&m, &arg, bytes, &len) == WXE_WIRE_TYPE);
    arg = 0;
    len = sizeof(bytes);
    CHECK(!wxe_wire_encode_request(&m, &arg, bytes, &len));
    CHECK(!wxe_wire_decode_request(&m, bytes, len, &d) && d.args[0] == 0);
    bytes[len-1] = 1;
    CHECK(wxe_wire_decode_request(&m, bytes, len, &d) == WXE_WIRE_TYPE);
    m.args[0] = (WxeParam){3,2,1,1};
    CHECK(wxe_wire_encode_request(&m, &arg, bytes, &len) == WXE_WIRE_POINTER);
    m.args[1] = m.args[0];
    m.count = m.words = 2;
    uint32_t alias[] = {(uint32_t)&len, (uint32_t)&len+1};
    CHECK(wxe_wire_encode_request(&m, alias, bytes, &len) == WXE_WIRE_INVALID);
    return 0;
}

static int inout_long(void) {
    WxeMethod m = {20, 26, 1, 4, 4, {
        {3,1,0,1}, {3,1,0,1}, {8,2,1,1}, {3,3,1,1}
    }};
    CHECK(!wxe_abi_method_valid_for(&m, 1));
    uint16_t *out = NULL;
    uint32_t count = 0x80000005, hr, len = sizeof(bytes);
    uint32_t args[] = {7, 8, (uint32_t)&out, 0};
    CHECK(wxe_wire_encode_request(&m, args, bytes, &len) == WXE_WIRE_POINTER);
    args[3] = args[2];
    CHECK(wxe_wire_encode_request(&m, args, bytes, &len) == WXE_WIRE_INVALID);
    args[3] = (uint32_t)&count;
    CHECK(!wxe_wire_encode_request(&m, args, bytes, &len));
    CHECK(len == 32 && wxe_wire_get(bytes + 28, 4) == count);
    WxeDecodedArgs d;
    CHECK(!wxe_wire_decode_request(&m, bytes, len, &d));
    CHECK(d.args[3] != args[3] && *(uint32_t *)d.args[3] == count);
    CHECK(!*(uint16_t **)d.args[2]);
    *(uint16_t **)d.args[2] = SysAllocStringByteLen("a\0b", 3);
    *(uint32_t *)d.args[3] = 3;
    len = sizeof(bytes);
    CHECK(!wxe_wire_encode_reply(&m, &d, 0x80004005, bytes, &len));
    CHECK(!wxe_wire_decode_reply(&m, bytes, len, args, &hr) && hr == 0x80004005);
    CHECK(!out && count == 0x80000005);
    len = sizeof(bytes);
    CHECK(!wxe_wire_encode_reply(&m, &d, 0, bytes, &len));
    wxe_wire_free(&d);
    CHECK(wxe_wire_decode_reply(&m, bytes, len - 1, args, &hr) == WXE_WIRE_INVALID);
    CHECK(!out && count == 0x80000005 && !allocations);
    CHECK(!wxe_wire_decode_reply(&m, bytes, len, args, &hr) && !hr);
    CHECK(count == 3 && SysStringByteLen(out) == 3 && ((char *)out)[2] == 'b');
    SysFreeString(out);
    CHECK(!allocations);
    return 0;
}

static int service_contract(void) {
    static unsigned char blob[144] = {
        'W','X','L',2,1, [20]=6,3,
        [28]=3,1,3,3, 72,1,1,1, 72,1,1,1, 24,2,2,1,
        [68]=4,1,4,4, 72,1,1,1, 72,1,1,1, 13,1,0,1, 3,2,1,1,
        [108]=5,1,1,1, 3,1,0,1,
    };
    WxeInterface shape;
    CHECK(wxe_abi_decode_local(&shape, blob+4, blob, sizeof blob));
    CHECK(!wxe_abi_decode(&shape, blob+4, blob, sizeof blob));
    blob[112] = 2; // Revoke must accept a LONG.
    CHECK(!wxe_abi_decode_local(&shape, blob+4, blob, sizeof blob));
    blob[20] = 5; blob[21] = 2;
    CHECK(!wxe_abi_decode_local(&shape, blob+4, blob, 104));
    blob[20] = 4; blob[21] = 1;
    CHECK(wxe_abi_decode_local(&shape, blob+4, blob, 64));
    blob[36] = 29; // An arbitrary typed pointer is not a requested IID.
    CHECK(!wxe_abi_decode_local(&shape, blob+4, blob, 64));
    return 0;
}

int main(void) {
    int result = roundtrip();
    if (!result) result = inout_long();
    if (!result) result = service_contract();
    return result ? result : bounds();
}
#ifdef __linux__
__attribute__((force_align_arg_pointer, noreturn)) void _start(void) {
    int rc = main();
    __asm__ volatile ("int $0x80" :: "a"(1), "b"(rc) : "memory");
    __builtin_unreachable();
}
#endif
