// SPDX-License-Identifier: MIT
// The MSFT file format of type libraries (.tlb, .olb, TYPELIB resources).
// This layer only reads: every offset of the file is checked, nothing is
// allocated and nothing is called. The COM objects are built on top of it.
#pragma once
#include <stddef.h>
#include <stdint.h>

enum {
    TLB_TYPES, TLB_IMPORTS, TLB_FILES, TLB_REFS, TLB_GUID_HASH, TLB_GUIDS, TLB_NAME_HASH, TLB_NAMES,
    TLB_STRINGS, TLB_DESCS, TLB_ARRAYS, TLB_VALUES, TLB_CUSTOM, TLB_SEGMENTS = 15,
    TLB_TYPE_BYTES = 100, TLB_MAX_TYPES = 65536, TLB_MAX_BYTES = 64 * 1024 * 1024
};
#define TLB_NONE UINT32_MAX

typedef struct { const uint8_t *data; uint32_t bytes; } TlbSpan;
typedef struct {
    TlbSpan file, part[TLB_SEGMENTS];
    uint32_t count, index, system; // system: 1 = Win32, 3 = Win64
    uint32_t guid, name, help, help_file, help_context, custom, locale, flags;
    uint16_t major, minor;
} TlbFile;
typedef struct {
    uint32_t kind, align, guid, flags, name, help, help_context, custom;
    uint32_t size, link, extra; // link: base type, first reference or alias
    uint16_t funcs, vars, bases, table;
    uint16_t major, minor;
    uint32_t members; // file offset of the member block
} TlbType;
typedef struct {
    const uint8_t *data;
    uint32_t bytes, id, name;
} TlbMember;
typedef struct {
    uint32_t result, flags, kind, invoke, convention, help, help_context, entry, custom;
    uint16_t offset, params, optional;
    int numeric; // the entry point of a module is an ordinal
    const uint8_t *arguments, *defaults;
} TlbFunction;
typedef struct { uint32_t type, name, flags, value; } TlbArgument;
typedef struct { uint32_t type, flags, kind, value, help, help_context, custom; } TlbVariable;
typedef struct { uint32_t vt, value; int immediate; } TlbDesc;
typedef struct { uint32_t element, dims; const uint8_t *bounds; } TlbArray;
typedef struct { uint32_t type, flags, custom, next; } TlbReference;
typedef struct {
    uint32_t kind, type; // type: GUID offset, or the index of a type
    int by_guid;
    uint32_t library, locale;
    uint16_t major, minor;
    const uint8_t *file;
    uint32_t file_bytes;
} TlbImport;
typedef struct { uint32_t vt; const uint8_t *data; uint32_t bytes, immediate; } TlbValue;

uint32_t tlb_u32(const uint8_t *p);
uint16_t tlb_u16(const uint8_t *p);
int tlb_open(TlbFile *f, const uint8_t *data, uint32_t bytes);
const uint8_t *tlb_guid(const TlbFile *f, uint32_t at);
// Counted characters in the code page of the library.
int tlb_name(const TlbFile *f, uint32_t at, TlbSpan *out);
int tlb_string(const TlbFile *f, uint32_t at, TlbSpan *out);
int tlb_type(const TlbFile *f, uint32_t number, TlbType *out);
// The number of the type that a reference inside the library names.
uint32_t tlb_local(const TlbFile *f, uint32_t reference);
int tlb_import(const TlbFile *f, uint32_t reference, TlbImport *out);
int tlb_reference(const TlbFile *f, uint32_t at, TlbReference *out);
// Functions come first, then the variables.
int tlb_member(const TlbFile *f, const TlbType *t, uint32_t number, TlbMember *out);
int tlb_function(const TlbMember *m, TlbFunction *out);
TlbArgument tlb_argument(const TlbFunction *fn, uint32_t number);
int tlb_variable(const TlbMember *m, TlbVariable *out);
int tlb_desc(const TlbFile *f, uint32_t code, TlbDesc *out);
int tlb_array(const TlbFile *f, uint32_t at, TlbArray *out);
int tlb_value(const TlbFile *f, uint32_t code, TlbValue *out);
