// SPDX-License-Identifier: MIT
// The part of the documented Automation interfaces that the tests use.
#pragma once
#include <stddef.h>
#define WINAPI __stdcall
#define CONST_VTBL const
typedef int BOOL, LONG, HRESULT, INT;
typedef unsigned int DWORD, ULONG, UINT;
typedef unsigned short WCHAR, USHORT, VARTYPE;
typedef WCHAR *BSTR;
typedef LONG MEMBERID;
typedef DWORD HREFTYPE;
typedef struct { DWORD Data1; USHORT Data2, Data3; unsigned char Data4[8]; } GUID, IID;
typedef const GUID *REFIID;
enum {
    VT_EMPTY = 0, VT_I2 = 2, VT_I4 = 3, VT_R8 = 5, VT_BSTR = 8, VT_VARIANT = 12, VT_UNKNOWN = 13, VT_PTR = 26, VT_CARRAY = 28,
    VT_USERDEFINED = 29, VT_RECORD = 36, VT_ARRAY = 0x2000, VT_BYREF = 0x4000,
    FADF_RECORD = 0x20, FADF_HAVEVARTYPE = 0x80, TKIND_RECORD = 1, TKIND_INTERFACE = 3, VAR_PERINSTANCE = 0, INVOKE_PROPERTYPUT = 4
};
#define S_OK 0
#define E_NOINTERFACE ((HRESULT)0x80004002)
#define E_INVALIDARG ((HRESULT)0x80070057)
#define DISP_E_BADINDEX ((HRESULT)0x8002000b)
#define DISP_E_UNKNOWNNAME ((HRESULT)0x80020006)
#define TYPE_E_UNSUPFORMAT ((HRESULT)0x80028019)
#define TYPE_E_LIBNOTREGISTERED ((HRESULT)0x8002801d)

typedef struct { ULONG cElements; LONG lLbound; } SAFEARRAYBOUND;
typedef struct {
    USHORT cDims, fFeatures;
    ULONG cbElements, cLocks;
    void *pvData;
    SAFEARRAYBOUND rgsabound[1];
} SAFEARRAY;
typedef struct {
    VARTYPE vt;
    USHORT reserved[3];
    union { LONG number; double real; void *pointer; BSTR text; SAFEARRAY *array; struct { void *data, *info; } record; };
} VARIANT;
#define V_VT(v) ((v)->vt)
#define V_ARRAY(v) ((v)->array)
#define V_BSTR(v) ((v)->text)
#define V_RECORD(v) ((v)->record.data)
#define V_RECORDINFO(v) ((v)->record.info)
#define V_R8REF(v) ((double *)(v)->pointer)

typedef struct IRecordInfo IRecordInfo;
typedef struct {
    HRESULT (WINAPI *QueryInterface)(IRecordInfo *, REFIID, void **);
    ULONG (WINAPI *AddRef)(IRecordInfo *);
    ULONG (WINAPI *Release)(IRecordInfo *);
    HRESULT (WINAPI *RecordInit)(IRecordInfo *, void *);
    HRESULT (WINAPI *RecordClear)(IRecordInfo *, void *);
    HRESULT (WINAPI *RecordCopy)(IRecordInfo *, void *, void *);
    HRESULT (WINAPI *GetGuid)(IRecordInfo *, GUID *);
    HRESULT (WINAPI *GetName)(IRecordInfo *, BSTR *);
    HRESULT (WINAPI *GetSize)(IRecordInfo *, ULONG *);
    HRESULT (WINAPI *GetTypeInfo)(IRecordInfo *, void **);
    HRESULT (WINAPI *GetField)(IRecordInfo *, void *, const WCHAR *, VARIANT *);
    HRESULT (WINAPI *GetFieldNoCopy)(IRecordInfo *, void *, const WCHAR *, VARIANT *, void **);
    HRESULT (WINAPI *PutField)(IRecordInfo *, ULONG, void *, const WCHAR *, VARIANT *);
    HRESULT (WINAPI *PutFieldNoCopy)(IRecordInfo *, ULONG, void *, const WCHAR *, VARIANT *);
    HRESULT (WINAPI *GetFieldNames)(IRecordInfo *, ULONG *, BSTR *);
    BOOL (WINAPI *IsMatchingType)(IRecordInfo *, IRecordInfo *);
    void *(WINAPI *RecordCreate)(IRecordInfo *);
    HRESULT (WINAPI *RecordCreateCopy)(IRecordInfo *, void *, void **);
    HRESULT (WINAPI *RecordDestroy)(IRecordInfo *, void *);
} IRecordInfoVtbl;
struct IRecordInfo { IRecordInfoVtbl *lpVtbl; };

SAFEARRAY *WINAPI SafeArrayCreateEx(VARTYPE, UINT, SAFEARRAYBOUND *, void *);
SAFEARRAY *WINAPI SafeArrayCreateVector(VARTYPE, LONG, ULONG);
HRESULT WINAPI SafeArrayAllocDescriptorEx(VARTYPE, UINT, SAFEARRAY **);
HRESULT WINAPI SafeArrayAllocData(SAFEARRAY *);
HRESULT WINAPI SafeArrayGetVartype(SAFEARRAY *, VARTYPE *);
HRESULT WINAPI SafeArrayGetRecordInfo(SAFEARRAY *, IRecordInfo **);
HRESULT WINAPI SafeArraySetRecordInfo(SAFEARRAY *, IRecordInfo *);
HRESULT WINAPI SafeArrayGetIID(SAFEARRAY *, GUID *);
HRESULT WINAPI SafeArrayPutElement(SAFEARRAY *, LONG *, void *);
HRESULT WINAPI SafeArrayGetElement(SAFEARRAY *, LONG *, void *);
HRESULT WINAPI SafeArrayCopy(SAFEARRAY *, SAFEARRAY **);
HRESULT WINAPI SafeArrayDestroy(SAFEARRAY *);
void WINAPI VariantInit(VARIANT *);
HRESULT WINAPI VariantClear(VARIANT *);
HRESULT WINAPI VariantCopy(VARIANT *, const VARIANT *);
HRESULT WINAPI VariantCopyInd(VARIANT *, const VARIANT *);
BSTR WINAPI SysAllocString(const WCHAR *);
void WINAPI SysFreeString(BSTR);
void *WINAPI CoTaskMemAlloc(size_t);
void WINAPI CoTaskMemFree(void *);
int WINAPI lstrcmpW(const WCHAR *, const WCHAR *);

#ifdef _WIN64
typedef struct TYPEDESC { union { struct TYPEDESC *lptdesc; void *lpadesc; HREFTYPE hreftype; }; VARTYPE vt; } TYPEDESC;
typedef struct { TYPEDESC tdesc; void *initial; USHORT flags; } ELEMDESC;
typedef struct {
    GUID guid;
    DWORD lcid, reserved;
    MEMBERID memidConstructor, memidDestructor;
    WCHAR *schema;
    ULONG cbSizeInstance, typekind;
    USHORT cFuncs, cVars, cImplTypes, cbSizeVft, cbAlignment, wTypeFlags, major, minor;
    TYPEDESC tdescAlias;
    struct { size_t reserved; USHORT flags; } idl;
} TYPEATTR;
typedef struct {
    MEMBERID memid;
    WCHAR *schema;
    union { ULONG oInst; VARIANT *value; };
    ELEMDESC elemdescVar;
    USHORT flags;
    ULONG varkind;
} VARDESC;
_Static_assert(sizeof(TYPEATTR) == 96 && sizeof(VARDESC) == 64, "type information");
typedef struct ITypeInfo ITypeInfo;
typedef struct {
    HRESULT (WINAPI *QueryInterface)(ITypeInfo *, REFIID, void **);
    ULONG (WINAPI *AddRef)(ITypeInfo *);
    ULONG (WINAPI *Release)(ITypeInfo *);
    HRESULT (WINAPI *GetTypeAttr)(ITypeInfo *, TYPEATTR **);
    void *GetTypeComp, *GetFuncDesc;
    HRESULT (WINAPI *GetVarDesc)(ITypeInfo *, UINT, VARDESC **);
    void *GetNames, *GetRefTypeOfImplType, *GetImplTypeFlags, *GetIDsOfNames, *Invoke;
    HRESULT (WINAPI *GetDocumentation)(ITypeInfo *, MEMBERID, BSTR *, BSTR *, DWORD *, BSTR *);
    void *GetDllEntry;
    HRESULT (WINAPI *GetRefTypeInfo)(ITypeInfo *, HREFTYPE, ITypeInfo **);
    void *AddressOfMember, *CreateInstance, *GetMops, *GetContainingTypeLib;
    void (WINAPI *ReleaseTypeAttr)(ITypeInfo *, TYPEATTR *);
    void *ReleaseFuncDesc;
    void (WINAPI *ReleaseVarDesc)(ITypeInfo *, VARDESC *);
} ITypeInfoVtbl;
struct ITypeInfo { ITypeInfoVtbl *lpVtbl; };
typedef struct ITypeLib ITypeLib;
struct ITypeLib {
    struct {
        void *QueryInterface, *AddRef;
        ULONG (WINAPI *Release)(ITypeLib *);
        void *GetTypeInfoCount;
        HRESULT (WINAPI *GetTypeInfo)(ITypeLib *, UINT, ITypeInfo **);
    } *lpVtbl;
};
HRESULT WINAPI GetRecordInfoFromTypeInfo(ITypeInfo *, IRecordInfo **);
HRESULT WINAPI GetRecordInfoFromGuids(const GUID *, ULONG, ULONG, DWORD, const GUID *, IRecordInfo **);
HRESULT WINAPI LoadRegTypeLib(const GUID *, USHORT, USHORT, DWORD, ITypeLib **);
#endif
