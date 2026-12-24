// SPDX-License-Identifier: MIT
// COM objects over a type library file: ITypeLib2 and ITypeInfo2 for PE32+.
// typelib_format.* reads the file, typelib_library.c and typelib_info.c hold
// the objects, typelib_register.c finds libraries.
#pragma once
#include "automation.h"
#include "typelib_format.h"

typedef struct { u32 a; u16 b, c; uint8_t d[8]; } TypeGuid;
enum {
    TL_BAD_ARG = 0x80070057u, TL_BAD_POINTER = 0x80004003u, TL_NO_INTERFACE = 0x80004002u,
    TL_NO_MEMORY = 0x8007000eu, TL_NOT_IMPLEMENTED = 0x80004001u, TL_NOT_FOUND = 0x8002802bu,
    TL_BAD_DATA = 0x80028ca0u, TL_UNREGISTERED = 0x8002801du, TL_UNREADABLE = 0x80029c4au,
    TL_BAD_KIND = 0x8002802au, TL_UNKNOWN_NAME = 0x80020006u, TL_NO_MEMBER = 0x80020003u,
    KIND_ENUM = 0, KIND_RECORD, KIND_MODULE, KIND_INTERFACE, KIND_DISPATCH, KIND_CLASS, KIND_ALIAS, KIND_UNION,
    FLAG_DUAL = 0x40, OTHER_VIEW = 0xfffffffeu, FOREIGN = 3
};

typedef struct TypeDesc {
    union { struct TypeDesc *type; struct ArrayDesc *array; u32 reference; uintptr_t bits; };
    u16 vt;
} TypeDesc;
typedef struct ArrayDesc { TypeDesc element; u16 dims; SafeBound bounds[]; } ArrayDesc;
typedef struct { u32 bytes; Variant value; } DefaultValue;
typedef struct { TypeDesc type; DefaultValue *initial; u16 flags; } ElemDesc;
typedef struct {
    int32_t id;
    int32_t *codes;
    ElemDesc *params;
    u32 kind, invoke, convention;
    int16_t count, optional, offset, code_count;
    ElemDesc result;
    u16 flags;
} FuncDesc;
typedef struct {
    int32_t id;
    u16 *schema;
    union { u32 offset; Variant *constant; };
    ElemDesc type;
    u16 flags;
    u32 kind;
} VarDesc;
typedef struct {
    TypeGuid guid;
    u32 locale, reserved;
    int32_t constructor, destructor;
    u16 *schema;
    u32 size, kind;
    u16 funcs, vars, bases, table, align, flags, major, minor;
    TypeDesc alias;
    struct { uintptr_t reserved; u16 flags; } idl;
} TypeAttr;
typedef struct { TypeGuid guid; u32 locale, system; u16 major, minor, flags; } LibAttr;
typedef struct { TypeGuid guid; Variant value; } CustomItem;
typedef struct { u32 count; CustomItem *items; } CustomData;
_Static_assert(sizeof(FuncDesc) == 88 && sizeof(VarDesc) == 64 && sizeof(TypeAttr) == 96 &&
               sizeof(LibAttr) == 32 && sizeof(ArrayDesc) == 24 && sizeof(CustomItem) == 40, "PE32+ type information");

typedef struct TypeLibrary TypeLibrary;
typedef struct TypeInfoFile TypeInfoFile;
struct TypeLibrary {
    void *const *vt, *const *comp;
    u32 refs, lock;
    TlbFile f;
    uint8_t *data;
    u16 *path;
    // References of other libraries which descriptions of this one mention.
    struct { TypeLibrary *library; u32 reference; } *foreign;
    u32 foreigners;
    // Imported libraries, opened when they are needed.
    struct { u32 file; TypeLibrary *library; } *imports;
    u32 imported;
};
struct TypeInfoFile {
    void *const *vt, *const *comp;
    u32 refs, number;
    TypeLibrary *library;
    TlbType t;
    int dispatch; // the dispinterface of a dual interface
};

void *malloc(size_t);
void free(void *);
u32 type_library_make(uint8_t *data, u32 bytes, const u16 *path, TypeLibrary **out); // takes data on success
u32 type_library_registered(const TypeGuid *id, u16 major, u16 minor, u32 locale, TypeLibrary **out);
u32 type_library_open(const u16 *path, TypeLibrary **out);
u32 type_library_import(TypeLibrary *l, u32 reference, TypeInfoFile **out);
u32 type_library_foreign(TypeLibrary *view, TypeLibrary *owner, u32 reference);
u32 type_library_add(TypeLibrary *l);
u32 type_library_release(TypeLibrary *l);
u16 *type_text(const TlbFile *f, u32 name);
u16 *type_string(const TlbFile *f, u32 string);
int type_name_is(const TlbFile *f, u32 name, const u16 *text);
u32 type_constant(const TlbFile *f, u32 code, Variant *out);
u32 type_custom(const TlbFile *f, u32 at, const TypeGuid *id, Variant *out);
u32 type_custom_all(const TlbFile *f, u32 at, CustomData *out);
u32 type_info_make(TypeLibrary *l, u32 number, TypeInfoFile **out);
u32 type_info_release(TypeInfoFile *i);
u32 type_info_base(TypeInfoFile *i, TypeInfoFile **out); // the interface that it extends
u32 type_info_function(TypeInfoFile *i, u32 index, FuncDesc **out);
u32 type_info_functions(const TypeInfoFile *i);
u32 type_info_reference(TypeInfoFile *i, u32 reference, TypeInfoFile **out);
void type_info_free_function(TypeInfoFile *i, FuncDesc *d);
u32 type_info_invoke(TypeInfoFile *, void *, int32_t, u16, void *, Variant *, void *, u32 *);
u32 type_info_bind(TypeInfoFile *i, const u16 *name, u16 flags, TypeInfoFile **info, u32 *kind, void **found);
