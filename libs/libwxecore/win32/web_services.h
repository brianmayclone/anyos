// SPDX-License-Identifier: MIT
// Declarations of the Windows Web Services API as documented by Microsoft.
// Only the parts that webservices.dll implements here are declared.
#pragma once
#include "dispatcher.h"
typedef uint8_t u8;
typedef int64_t i64;
typedef uint64_t u64;
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
double __cdecl wxe_strtod_c(const char *, char **);
int __cdecl _snprintf(char *, size_t, const char *, ...);
#define API(name, bytes) u32 WIN(name, bytes)
#define TRY(op) do { u32 status_ = (op); if (failed(status_)) return status_; } while (0)
#define COUNT(a) (sizeof(a) / sizeof *(a))

enum {
    WS_FALSE = 1, WS_FORMAT = 0x803d0000, WS_FAULTED = 0x803d0001, WS_RANGE = 0x803d0002,
    WS_OPERATION = 0x803d0003, WS_ACCESS = 0x803d0005, WS_TIMEOUT = 0x803d0006, WS_ABANDONED = 0x803d0007,
    WS_QUOTA = 0x803d0008, WS_SECURITY = 0x803d000a, WS_NOT_FOUND = 0x803d000d,
    WS_NOT_AVAILABLE = 0x803d000e, WS_FAILURE = 0x803d000f, WS_UNREACHABLE = 0x803d0010,
    WS_ACTION = 0x803d0011, WS_BUSY = 0x803d0012, WS_FAULT = 0x803d0013, WS_DISCONNECTED = 0x803d0014,
    WS_PROXY_AUTH = 0x803d0016, WS_UNSUPPORTED = 0x803d0017, WS_BASIC_AUTH = 0x803d001c,
    WS_URL = 0x803d0020, WS_OTHER = 0x803d0021, WS_ARG = 0x80070057, WS_MEMORY = 0x8007000e
};
static inline int failed(u32 hr) { return (int)hr < 0; }

typedef struct { u32 length; u8 *bytes; void *dictionary; u32 id; } Name;  // WS_XML_STRING, UTF-8
typedef struct { u32 length; u16 *chars; } Wide;                            // WS_STRING
typedef struct { u32 length; u8 *bytes; } Bytes;
typedef struct { u32 count; Bytes *buffers; } Buffers;
typedef struct { u32 id; void *value; u32 size; } Property;
typedef struct { u32 a; u16 b, c; u8 d[8]; } Guid;
typedef struct { u64 ticks; u32 format; } DateTime;
typedef struct { int negative; u32 years, months, days, hours, minutes, seconds, milliseconds, ticks; } Duration;
typedef struct { Name local, ns; } QName;
typedef struct { Wide uri; Guid guid; } UniqueId;
typedef struct WebError WebError;
typedef struct WebHeap WebHeap;
typedef struct XmlBuffer XmlBuffer;
typedef struct Reader Reader;
typedef struct Writer Writer;
typedef struct { void (*callback)(u32 hr, u32 model, void *state); void *state; } Async;

enum { NODE_ELEMENT = 1, NODE_TEXT = 2, NODE_END = 3, NODE_COMMENT = 4, NODE_CDATA = 6, NODE_END_CDATA = 7,
       NODE_EOF = 8, NODE_BOF = 9 };
typedef struct { u32 type; Name value; } Utf8Text;
typedef struct { u8 single_quote, is_xmlns; Name *prefix, *local, *ns; Utf8Text *value; } Attribute;
typedef struct {
    u32 type;
    union {
        struct { Name *prefix, *local, *ns; u32 count; Attribute **attributes; int empty; } element;
        Utf8Text *text;
        Name comment;
    };
} Node;

enum { MAP_ELEMENT = 1, MAP_ATTRIBUTE, MAP_CONTENT, MAP_ANY_ELEMENT };
enum {
    T_BOOL, T_INT8, T_INT16, T_INT32, T_INT64, T_UINT8, T_UINT16, T_UINT32, T_UINT64, T_FLOAT, T_DOUBLE,
    T_DECIMAL, T_DATETIME, T_TIMESPAN, T_GUID, T_UNIQUE_ID, T_STRING, T_WSZ, T_BYTES, T_XML_STRING,
    T_QNAME, T_XML_BUFFER, T_CHAR_ARRAY, T_UTF8_ARRAY, T_BYTE_ARRAY, T_DESCRIPTION, T_STRUCT, T_CUSTOM,
    T_ENDPOINT, T_FAULT, T_VOID, T_ENUM, T_DURATION, T_UNION, T_ANY_ATTRIBUTES
};
enum { READ_VALUE = 1, READ_POINTER, READ_OPTIONAL, READ_NILLABLE_POINTER, READ_NILLABLE_VALUE };
enum { WRITE_VALUE = 1, WRITE_POINTER, WRITE_NILLABLE_VALUE, WRITE_NILLABLE_POINTER };
enum {
    F_TYPE, F_ATTRIBUTE, F_ELEMENT, F_REPEATING, F_TEXT, F_NONE, F_XML_ATTRIBUTE, F_CHOICE,
    F_REPEATING_CHOICE, F_ANY, F_REPEATING_ANY, F_ANY_CONTENT, F_ANY_ATTRIBUTES
};
enum { F_POINTER = 1, F_OPTIONAL = 2, F_NILLABLE = 4, F_NILLABLE_ITEM = 8 };
enum { STRUCT_ABSTRACT = 1, STRUCT_IGNORE_TRAILING = 2, STRUCT_IGNORE_ATTRIBUTES = 4 };
typedef struct { void *value; u32 size; } Default;
typedef struct { u32 min, max; } Range;
typedef struct {
    u32 mapping;
    Name *local, *ns;
    u32 type;
    const void *description;
    u32 offset, options;
    Default *initial;
    u32 count_offset;
    Name *item_local, *item_ns;
    Range *range;
} Field;
typedef struct Struct {
    u32 size, alignment;
    Field **fields;
    u32 count;
    Name *type_local, *type_ns;
    const struct Struct *parent;
    const struct Struct **subtypes;
    u32 subtype_count, options;
} Struct;
typedef struct { int value; Field field; } UnionField;
typedef struct { u32 size, alignment; UnionField **fields; u32 count, enum_offset; int none; u32 *indices; } Union;
typedef struct { int value; Name *name; } EnumValue;
typedef struct { EnumValue *values; u32 count, max_bytes; u32 *indices; } Enum;
typedef struct {
    u32 size, alignment;
    u32 (*read)(Reader *, u32 mapping, const void *data, WebHeap *, void *, u32 size, WebError *);
    u32 (*write)(Writer *, u32 mapping, const void *data, const void *, u32 size, WebError *);
    void *data;
} Custom;
typedef struct { Name *local, *ns; u32 type; const void *description; } Element;
typedef struct { Name local, ns; Utf8Text *value; } AnyAttribute;
typedef struct { AnyAttribute *attributes; u32 count; } AnyAttributes;
typedef struct { Wide url; XmlBuffer *headers, *extensions; void *identity; } Endpoint;
typedef struct FaultCode { QName value; struct FaultCode *sub; } FaultCode;
typedef struct { Wide text, language; } FaultReason;
typedef struct Fault { FaultCode *code; FaultReason *reasons; u32 count; Wide actor, node; XmlBuffer *detail; } Fault;
