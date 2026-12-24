// SPDX-License-Identifier: MIT
// SAX of MSXML 6: SAXXMLReader, MXXMLWriter and SAXAttributes. The reader
// checks the whole document first and then reports it, so a damaged one
// causes no events. DTDs stay disabled, as MSXML 6 has them by default.
// The IDispatch and IVBSAX interfaces for scripts are not there.
#pragma once
#include "automation.h"
#include "xml_parser.h"
#include "dispatcher.h"
#define API __stdcall
void *malloc(size_t);
void *realloc(void *, size_t);
void free(void *);

enum {
    POINTER = 0x80004003u, BAD_ARG = 0x80070057u, NO_INTERFACE = 0x80004002u, UNSUPPORTED = 0x80004001u,
    NOMEM = 0x8007000eu, FAILED = 0x80004005u, WRITE_ERROR = 0x8003001du, NOT_REGISTERED = 0x80040154u
};
#define TRY(op) do { u32 status_ = (op); if (status_ >> 31) return status_; } while (0)
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Id;
typedef struct Unknown {
    const struct {
        u32 (API *query)(void *, const void *, void **);
        u32 (API *add)(void *);
        u32 (API *release)(void *);
        void *more[13];
    } *vt;
} Unknown;
// Call method `slot` of a foreign object.
#define CALL(object, slot, types, ...) \
    ((u32(API *) types)((void **)((Unknown *)(object))->vt)[slot])(object, ##__VA_ARGS__)

typedef struct { XmlSlice uri, local, qname, type, value; } Attribute;
typedef struct {
    const void *sax, *mx; // two interfaces
    u32 refs, count, room;
    int owned;
    Attribute *list;
} Attributes;

// The interfaces, and helpers that all three classes use
extern const Id sax_unknown_id, sax_factory_id, sax_dispatch_id, sax_stream_id, sax_sequential_id, sax_attributes_id, sax_content_id, sax_decl_id, sax_dtd_id, sax_error_id, sax_lexical_id, sax_locator_id, sax_reader_id, sax_mx_attributes_id, sax_writer_id;
extern const u16 sax_empty[1];
int sax_same(const void *a, const Id *b);
u32 sax_length(const u16 *s);
int sax_is(XmlSlice s, const u16 *text);
void sax_drop(void *object);
u32 sax_set_string(u16 **slot, const u16 *s);

// IDispatch without names
u32 API sax_type_info_count(void *o, u32 *count);
u32 API sax_type_info(void *o, u32 i, u32 locale, void **out);
u32 API sax_names(void *o, const void *iid, u16 **names, u32 n, u32 locale, int *ids);
u32 API sax_invoke(void *o, int id, const void *iid, u32 locale, u16 flags, void *args, void *out, void *info, u32 *bad);

Attributes *sax_attributes_new(int owned);
int sax_attributes_grow(Attributes *a);
u32 API sax_attributes_release(Attributes *a);
u32 sax_writer_new(void **out);
void *sax_reader_new(void);
