// SPDX-License-Identifier: MIT
// Counted strings, name patterns and NT paths of ntdll.
#include "dispatcher.h"

typedef void *Pointer; // an exported declarator cannot follow a star
typedef struct {
    u16 length, capacity; // in bytes
    u16 *buffer;
} String;

enum { INVALID_ARGUMENT = 0xc000000d, TOO_SMALL = 0x80000005, NO_MEMORY = 0xc0000017 };

#ifdef _M_IX86
extern void *malloc(size_t);
extern void free(void *);
#else
typedef uint8_t u8;
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
// RtlFreeUnicodeString releases the names from here.
static void *malloc(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif
extern u16 wxe_uppercase(u16);
DISPATCH_IMPORT u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
extern void __stdcall RaiseException(u32, u32, u32, const uintptr_t *);

static u16 fold(u16 c, int ignore_case) {
    return ignore_case ? wxe_uppercase(c) : c;
}

void WIN(RtlInitUnicodeString, 8) RtlInitUnicodeString(String *s, const u16 *source) {
    unsigned n = 0;
    // A counted string holds at most 65532 bytes and its terminator.
    while (source && n < 0x7ffe && source[n])
        ++n;
    s->length = (u16)(2 * n);
    s->capacity = source ? (u16)(2 * n + 2) : 0;
    s->buffer = (u16 *)source;
}

void WIN(RtlCopyUnicodeString, 8) RtlCopyUnicodeString(String *to, const String *from) {
    unsigned bytes = from ? from->length : 0;
    if (bytes > to->capacity)
        bytes = to->capacity;
    unsigned n = bytes / 2;
    // The two buffers may overlap.
    if (n && to->buffer < from->buffer)
        for (unsigned i = 0; i < n; ++i)
            ((volatile u16 *)to->buffer)[i] = from->buffer[i];
    else
        for (unsigned i = n; i--;)
            ((volatile u16 *)to->buffer)[i] = from->buffer[i];
    to->length = (u16)bytes;
    if (bytes + 2 <= to->capacity)
        to->buffer[n] = 0;
}

int WIN(RtlCompareUnicodeString, 12) RtlCompareUnicodeString(const String *a, const String *b, u8 ignore_case) {
    unsigned n = (a->length < b->length ? a->length : b->length) / 2;
    for (unsigned i = 0; i < n; ++i) {
        int diff = (int)fold(a->buffer[i], ignore_case) - (int)fold(b->buffer[i], ignore_case);
        if (diff)
            return diff;
    }
    return (int)a->length - (int)b->length;
}

int WIN(RtlPrefixUnicodeString, 12) RtlPrefixUnicodeString(const String *a, const String *b, u8 ignore_case) {
    if (a->length > b->length)
        return 0;
    for (unsigned i = 0; i < a->length / 2u; ++i)
        if (fold(a->buffer[i], ignore_case) != fold(b->buffer[i], ignore_case))
            return 0;
    return 1;
}

int WIN(RtlEqualUnicodeString, 12) RtlEqualUnicodeString(const String *a, const String *b, u8 ignore_case) {
    return a->length == b->length && RtlPrefixUnicodeString(a, b, ignore_case);
}

u32 WIN(RtlIntegerToUnicodeString, 12) RtlIntegerToUnicodeString(u32 value, u32 base, String *s) {
    if (!base)
        base = 10;
    if (base != 2 && base != 8 && base != 10 && base != 16)
        return INVALID_ARGUMENT;
    u16 digits[32];
    unsigned n = 0;
    do {
        digits[n++] = (u16)("0123456789ABCDEF"[value % base]);
        value /= base;
    } while (value);
    if (2 * n > s->capacity)
        return TOO_SMALL;
    s->length = (u16)(2 * n);
    if (2 * n + 2 <= s->capacity)
        s->buffer[n] = 0;
    for (unsigned i = 0; i < n; ++i)
        s->buffer[i] = digits[n - 1 - i];
    return 0;
}

// '<' stops at the last period, '>' also matches nothing before a period or
// at the end, '"' matches a period or the end.
static void advance(u8 *state, const u16 *pattern, unsigned count, int period, int end) {
    for (unsigned i = 0; i < count; ++i)
        if (state[i] && (pattern[i] == '*' || pattern[i] == '<' || (pattern[i] == '>' && (period || end)) ||
                         (pattern[i] == '"' && end)))
            state[i + 1] = 1;
}

int WIN(RtlIsNameInExpression, 16) RtlIsNameInExpression(const String *pattern, const String *name,
                                                         u8 ignore_case, const u16 *upcase) {
    unsigned count = pattern->length / 2, n = name->length / 2, last = n;
    if (!count || !n)
        return count == n;
    u8 *state = malloc(count + 1);
    if (!state) {
        RaiseException(NO_MEMORY, 1, 0, NULL);
        return 0;
    }
    for (unsigned i = 0; i <= count; ++i)
        ((volatile u8 *)state)[i] = !i;
    for (unsigned i = 0; i < n; ++i)
        if (name->buffer[i] == '.')
            last = i;
    for (unsigned i = 0; i < n; ++i) {
        u16 c = name->buffer[i];
        advance(state, pattern->buffer, count, c == '.', 0);
        if (ignore_case)
            c = upcase ? upcase[c] : wxe_uppercase(c);
        u8 before = 0; // the previous state consumes this character
        for (unsigned j = 0; j <= count; ++j) {
            u16 p = j < count ? pattern->buffer[j] : 0;
            u8 here = state[j];
            u8 stay = here && j < count && (p == '*' || (p == '<' && i != last));
            state[j] = stay || before;
            before = here && j < count &&
                     (p == '?' || (p == '>' && c != '.') || (p == '"' && c == '.') ||
                      (p == c && p != '*' && p != '<' && p != '>' && p != '"'));
        }
    }
    advance(state, pattern->buffer, count, 0, 1);
    int match = state[count];
    free(state);
    return match;
}

#ifdef _M_IX86 // Win64 has it in ntdll itself
Pointer WIN(RtlGetCurrentPeb, 0) RtlGetCurrentPeb(void) {
    return PTR(DWORD(teb() + 0x30));
}
#endif

static int separator(u16 c) {
    return c == '\\' || c == '/';
}

// The caller releases the name with RtlFreeUnicodeString.
int WIN(RtlDosPathNameToNtPathName_U, 16) RtlDosPathNameToNtPathName_U(const u16 *path, String *result,
                                                                      u16 **part, void *reserved) {
    (void)reserved;
    if (!path || !*path || !result)
        return 0;
    // \\?\ names an object directly. \\.\ is a device, \\server a share.
    int literal = path[0] == '\\' && path[1] == '\\' && path[2] == '?' && path[3] == '\\';
    unsigned size = 0;
    if (literal)
        while (path[size++])
            ;
    else
        size = GetFullPathNameW(path, 0, NULL, NULL);
    if (!size || size > 0x7ff0)
        return 0;
    // Up to eight units in front: \??\UNC\ replaces the two of a share.
    u16 *buffer = malloc(2 * (size + 8));
    u16 *full = buffer ? buffer + 8 : NULL;
    if (!full)
        return 0;
    if (literal) {
        for (unsigned i = 0; i < size; ++i)
            ((volatile u16 *)full)[i] = path[i];
    } else {
        unsigned n = GetFullPathNameW(path, size, full, NULL);
        if (!n || n >= size) {
            free(buffer);
            return 0;
        }
        size = n + 1;
    }
    unsigned skip = 0, prefix = 4;
    if (literal || (separator(full[0]) && separator(full[1]) && full[2] == '.' && separator(full[3])))
        skip = 4;
    else if (separator(full[0]) && separator(full[1]))
        skip = 2, prefix = 8;
    for (unsigned i = 0; i < prefix; ++i)
        ((volatile u16 *)buffer)[i] = L"\\??\\UNC\\"[i];
    unsigned n = prefix;
    u16 *file = NULL;
    for (unsigned i = skip; i < size; ++i) {
        u16 c = full[i];
        ((volatile u16 *)buffer)[n++] = c;
        if (c == '\\')
            file = buffer + n;
    }
    result->length = (u16)(2 * n - 2);
    result->capacity = (u16)(2 * n);
    result->buffer = buffer;
    if (part)
        *part = file && *file ? file : NULL;
    return 1;
}
