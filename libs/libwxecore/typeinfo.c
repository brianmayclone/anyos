// SPDX-License-Identifier: MIT
// VCRUNTIME exception and type_info helpers. All allocations belong
// to the PE process. The caller passes the part after the vtable pointer.
#include <stddef.h>
#include <stdint.h>

#ifdef WXE_HOST_TEST
#define EXPORT
#define IMPORT
#elif defined(_M_IX86)
#define EXPORT __declspec(dllexport)
#define IMPORT __stdcall
#else
#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
#endif

IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);

#ifndef _M_IX86
// An MSVC catchable type describes its subobject with three signed byte
// offsets. A nonvirtual base uses only the fixed member displacement.
// Virtual-base entries are relative to the location of the vbptr itself.
struct MemberDisplacement {
    int32_t member, vbptr, vbtable;
};

EXPORT void *__AdjustPointer(void *object, const struct MemberDisplacement *where) {
    if (!object || !where)
        return NULL;
    unsigned char *base = object;
    if (where->vbptr >= 0) {
        const unsigned char *table;
        int32_t distance;
        base += where->vbptr;
        __builtin_memcpy(&table, base, sizeof table);
        __builtin_memcpy(&distance, table + where->vbtable, sizeof distance);
        base += distance;
    }
    return base + where->member;
}

#endif

// std::exception stores this pair immediately after the vfptr. A borrowed
// string may be a static literal. An owned message needs its own lifetime
// in each copy so either exception may be destroyed first.
struct ExceptionData {
    const char *what;
    unsigned char owns;
};

EXPORT void __std_exception_copy(const struct ExceptionData *src, struct ExceptionData *dst) {
    if (src == dst)
        return;
    if (!src->what || !src->owns) {
        dst->what = src->what;
        dst->owns = 0;
        return;
    }
    size_t size = 1;
    while (src->what[size - 1])
        ++size;
    char *message = HeapAlloc(GetProcessHeap(), 0, size);
    if (message)
        __builtin_memcpy(message, src->what, size);
    dst->what = message;
    dst->owns = message != NULL;
}

EXPORT void __std_exception_destroy(struct ExceptionData *data) {
    if (data->owns && data->what)
        HeapFree(GetProcessHeap(), 0, (void *)data->what);
    data->what = NULL;
    data->owns = 0;
}

struct TypeData {
    const char *name;
    char decorated[];
};

struct Name {
    struct Name *next;
    char text[];
};

// MSVC uses FNV-1a on the decorated spelling after its leading
// marker. The cached display name and its allocation address are unrelated.
EXPORT size_t __std_type_info_hash(const struct TypeData *type) {
    const unsigned char *p = (const unsigned char *)type->decorated;
    if (*p) ++p;
#if SIZE_MAX == UINT32_MAX
    uint32_t value = UINT32_C(2166136261);
    while (*p)
        value = (value ^ *p++) * UINT32_C(16777619);
    return value;
#else
    uint64_t value = UINT64_C(14695981039346656037);
    while (*p)
        value = (value ^ *p++) * UINT64_C(1099511628211);
    return value ^ (value >> 32);
#endif
}

EXPORT int __std_type_info_compare(const struct TypeData *a, const struct TypeData *b) {
    if (a == b) return 0;
    const unsigned char *x = (const unsigned char *)a->decorated;
    const unsigned char *y = (const unsigned char *)b->decorated;
    while (*x && *x == *y) {
        x++;
        y++;
    }
    return (int)*x - (int)*y;
}

static const char *primitive(const char *p) {
    if (*p == '_' && p[1] && !p[2]) {
        switch (p[1]) {
        case 'J': return "__int64";
        case 'K': return "unsigned __int64";
        case 'N': return "bool";
        case 'W': return "wchar_t";
        }
    }
    if (!*p || p[1]) return NULL;
    switch (*p) {
    case 'C': return "signed char";
    case 'D': return "char";
    case 'E': return "unsigned char";
    case 'F': return "short";
    case 'G': return "unsigned short";
    case 'H': return "int";
    case 'I': return "unsigned int";
    case 'J': return "long";
    case 'K': return "unsigned long";
    case 'M': return "float";
    case 'N': return "double";
    case 'O': return "long double";
    case 'X': return "void";
    default: return NULL;
    }
}

// Named non-template types encode their scopes from inner to outer,
// e.g. .?AVWidget@ui@@ is "class ui::Widget". Preserve the original
// spelling for templates, back-references and other unsupported grammars.
static struct Name *named_type(const char *p) {
    if (*p++ != '?' || *p++ != 'A') return NULL;
    const char *prefix;
    switch (*p++) {
    case 'T': prefix = "union "; break;
    case 'U': prefix = "struct "; break;
    case 'V': prefix = "class "; break;
    case 'W':
        if (*p++ != '4') return NULL;
        prefix = "enum ";
        break;
    default: return NULL;
    }
    const char *end = p;
    for (;;) {
        if (!*end || *end == '@' || (*end >= '0' && *end <= '9')) return NULL;
        while (*end != '@') {
            if (!*end || *end == '?' || end - p >= 4096) return NULL;
            end++;
        }
        if (end[1] == '@') break;
        end++;
    }
    if (end[2]) return NULL;
    struct Name *node = HeapAlloc(GetProcessHeap(), 0, sizeof *node + 8 + 2 * (end - p));
    if (!node) return NULL;
    char *out = node->text;
    while (*prefix) *out++ = *prefix++;
    for (;;) {
        const char *start = end;
        while (start != p && start[-1] != '@') start--;
        for (const char *it = start; it != end; it++) *out++ = *it;
        if (start == p) break;
        *out++ = ':';
        *out++ = ':';
        end = start - 1;
    }
    *out = 0;
    return node;
}

// The module owns a zero-initialized list head. Only publish one name per
// descriptor, even when two threads first inspect a type at the same time.
EXPORT const char *__std_type_info_name(struct TypeData *data, struct Name **head) {
    const char *cached = __atomic_load_n(&data->name, __ATOMIC_ACQUIRE);
    if (cached) return cached;
    const char *raw = data->decorated;
    if (*raw != '.') return raw;
    const char *simple = primitive(raw + 1);
    if (simple) return simple;
    struct Name *node = head ? named_type(raw + 1) : NULL;
    if (!node) return raw;
    if (!__atomic_compare_exchange_n(&data->name, &cached, node->text, 0,
                                     __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
        HeapFree(GetProcessHeap(), 0, node);
        return cached;
    }
    node->next = __atomic_load_n(head, __ATOMIC_RELAXED);
    while (!__atomic_compare_exchange_n(head, &node->next, node, 0,
                                         __ATOMIC_RELEASE, __ATOMIC_RELAXED)) {}
    return node->text;
}

// Invoked during CRT module teardown, when its type descriptors expire.
EXPORT void __std_type_info_destroy_list(struct Name **head) {
    struct Name *node = __atomic_exchange_n(head, NULL, __ATOMIC_ACQUIRE);
    while (node) {
        struct Name *next = node->next;
        HeapFree(GetProcessHeap(), 0, node);
        node = next;
    }
}
