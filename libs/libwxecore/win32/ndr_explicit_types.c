// SPDX-License-Identifier: MIT
// NDR32 explicit MIDL stubs. The local stub selects the format. Only
// counts, referent markers and string data are written to the wire.
#include "ndr_explicit.h"

enum {
    STR_BAD_DATA = 1783, STR_BAD_BOUND = 1734, STR_BAD_TYPE = 1732,
    STR_NULL_REF = 1780, STR_NO_MEMORY = 14,
    STR_RP = 0x11, STR_UP = 0x12, STR_ANSI = 0x22, STR_WIDE = 0x25,
    STR_SIMPLE = 8, STR_STACK_DEREF = 0x14, STR_PAD = 0x5c
};

static unsigned string_width(const uint8_t *format) {
    if (!format || format[1] != STR_PAD) return 0;
    return format[0] == STR_ANSI ? 1 : format[0] == STR_WIDE ? 2 : 0;
}

static uint32_t string_read(const uint8_t *p) {
    uint32_t value;
    __builtin_memcpy(&value, p, 4);
    return value;
}

static void string_put(uint8_t *p, uint32_t value) {
    __builtin_memcpy(p, &value, 4);
}

// A unique pointer gets a four-byte referent, even when null. A ref
// pointer has no marker. Stage the complete length before changing Buffer.
static void string_write(MIDL_STUB_MESSAGE *stub, const uint8_t *text, unsigned width,
                         int unique, int sizing) {
    if (!stub) { wxe_ndr_raise(STR_BAD_DATA); return; }
    if (!width) { wxe_ndr_raise(STR_BAD_TYPE); return; }
    if (!text && !unique) { wxe_ndr_raise(STR_NULL_REF); return; }
    uint32_t pad = (0u - (sizing ? stub->BufferLength : (uintptr_t)stub->Buffer)) & 3u;
    uint32_t n = pad + (unique ? 4 : 0);
    uint32_t bytes = 0;
    if (text) {
        n += 12;
        do {
            if (bytes > WXE_RPC_MAX_BYTES - n - width) {
                wxe_ndr_raise(STR_BAD_BOUND);
                return;
            }
            bytes += width;
        } while (text[bytes - width] || (width == 2 && text[bytes - 1]));
        n += bytes;
    }
    if (sizing) {
        if (stub->BufferLength > WXE_RPC_MAX_BYTES - n) {
            wxe_ndr_raise(STR_BAD_BOUND);
            return;
        }
        stub->BufferLength += n;
        return;
    }
    if (!wxe_ndr_fits(stub, n)) { wxe_ndr_raise(STR_BAD_DATA); return; }
    uint8_t *p = stub->Buffer;
    for (unsigned i = 0; i < pad; ++i) *p++ = 0;
    if (unique) {
        string_put(p, text ? 0x20000u + 4u * stub->UniquePtrCount++ : 0);
        p += 4;
    }
    if (text) {
        string_put(p, bytes / width);
        string_put(p + 4, 0);
        string_put(p + 8, bytes / width);
        p += 12;
        for (uint32_t i = 0; i < bytes; ++i) *p++ = text[i];
    }
    stub->Buffer = p;
}

void WIN(NdrConformantStringBufferSize, 12)
NdrConformantStringBufferSize(MIDL_STUB_MESSAGE *stub, uint8_t *text, const uint8_t *format) {
    string_write(stub, text, string_width(format), 0, 1);
}

uint8_t *WIN(NdrConformantStringMarshall, 12)
NdrConformantStringMarshall(MIDL_STUB_MESSAGE *stub, uint8_t *text, const uint8_t *format) {
    string_write(stub, text, string_width(format), 0, 0);
    return NULL;
}

uint8_t *WIN(NdrConformantStringUnmarshall, 16)
NdrConformantStringUnmarshall(MIDL_STUB_MESSAGE *stub, uint8_t **out,
                             const uint8_t *format, uint8_t must_alloc) {
    unsigned width = string_width(format);
    if (!width) { wxe_ndr_raise(STR_BAD_TYPE); return NULL; }
    if (!stub || !out) { wxe_ndr_raise(STR_BAD_DATA); return NULL; }
    uint32_t pad = (0u - (uintptr_t)stub->Buffer) & 3u;
    if (!wxe_ndr_fits(stub, pad + 12)) { wxe_ndr_raise(STR_BAD_DATA); return NULL; }
    uint8_t *p = stub->Buffer + pad;
    uint32_t count = string_read(p + 8);
    // These are unsized strings, with no size_is or first_is correlation.
    if (!count || count > WXE_RPC_MAX_BYTES / width || string_read(p) != count ||
        string_read(p + 4) != 0) {
        wxe_ndr_raise(STR_BAD_BOUND);
        return NULL;
    }
    uint32_t bytes = count * width;
    p += 12;
    if (!wxe_ndr_fits(stub, pad + 12 + bytes) || p[bytes - 1] ||
        (width == 2 && p[bytes - 2])) {
        wxe_ndr_raise(STR_BAD_DATA);
        return NULL;
    }

    // Only the server can borrow from a request buffer. Client responses
    // must survive NdrFreeBuffer.
    uint8_t *dest = p;
    if (must_alloc || stub->IsClient) {
        // Unsized strings carry no capacity for a caller-provided destination.
        dest = NULL;
        if (stub->pfnAllocate) dest = stub->pfnAllocate(bytes);
        if (!dest) { wxe_ndr_raise(STR_NO_MEMORY); return NULL; }
        for (uint32_t i = 0; i < bytes; ++i) dest[i] = p[i];
    }
    stub->MaxCount = stub->ActualCount = count;
    stub->Offset = 0;
    *out = dest;
    stub->Buffer = p + bytes;
    return NULL;
}

// [out] string ** has a stack-allocated reference to a nullable string
// pointer. Follow the local type's signed relative link, never a wire offset.
static void string_pointer(MIDL_STUB_MESSAGE *stub, uint8_t *memory,
                           const uint8_t *fmt, int sizing, int release) {
    if (!stub || !fmt) { wxe_ndr_raise(STR_BAD_DATA); return; }
    if (!memory && release) return;
    if (fmt[0] == STR_RP && fmt[1] == STR_STACK_DEREF) {
        if (!memory) { wxe_ndr_raise(STR_NULL_REF); return; }
        int16_t offset;
        __builtin_memcpy(&offset, fmt + 2, 2);
        fmt += 2 + offset;
        if (*fmt != STR_UP) { wxe_ndr_raise(STR_BAD_TYPE); return; }
        uint8_t *referent;
        __builtin_memcpy(&referent, memory, sizeof referent);
        memory = referent;
    }
    if ((fmt[0] != STR_RP && fmt[0] != STR_UP) || fmt[1] != STR_SIMPLE ||
        !string_width(fmt + 2)) {
        wxe_ndr_raise(STR_BAD_TYPE);
        return;
    }
    if (!release) {
        string_write(stub, memory, string_width(fmt + 2), fmt[0] == STR_UP, sizing);
        return;
    }
    if (!memory) return;
    uintptr_t addr = (uintptr_t)memory;
    if (addr >= (uintptr_t)stub->BufferStart && addr < (uintptr_t)stub->BufferEnd) return;
    if (!stub->pfnFree) { wxe_ndr_raise(STR_BAD_DATA); return; }
    stub->pfnFree(memory);
}

void WIN(NdrPointerBufferSize, 12)
NdrPointerBufferSize(MIDL_STUB_MESSAGE *stub, uint8_t *memory, const uint8_t *format) {
    string_pointer(stub, memory, format, 1, 0);
}

uint8_t *WIN(NdrPointerMarshall, 12)
NdrPointerMarshall(MIDL_STUB_MESSAGE *stub, uint8_t *memory, const uint8_t *format) {
    string_pointer(stub, memory, format, 0, 0);
    return NULL;
}

void WIN(NdrPointerFree, 12)
NdrPointerFree(MIDL_STUB_MESSAGE *stub, uint8_t *memory, const uint8_t *format) {
    string_pointer(stub, memory, format, 0, 1);
}
