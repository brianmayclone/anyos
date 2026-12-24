// SPDX-License-Identifier: MIT
// Arrays and VARIANTs of structures. A counting IRecordInfo shows who owns
// what in both widths; PE32+ also builds one from type information.
#include "windows_automation.h"

int printf(const char *, ...);
void *calloc(size_t, size_t);
void free(void *);
__declspec(noreturn) void WINAPI ExitProcess(UINT);
static const IID IID_IDispatch = {0x20400, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
#define ZeroMemory(p, n) __builtin_memset(p, 0, n)
#define SAME(a, b) (!__builtin_memcmp(a, b, 16))

typedef struct { BSTR name; LONG number; } Item;
typedef struct { IRecordInfoVtbl *vt; LONG refs, clears, copies, made, freed; } Fake;
int _fltused;
static int failed;
#define CHECK(x) do { if (!(x)) { printf("RECORDS line %d: %s\n", __LINE__, #x); ++failed; } } while (0)

static HRESULT WINAPI f_query(IRecordInfo *p, REFIID id, void **out) { (void)id; *out = p; p->lpVtbl->AddRef(p); return S_OK; }
static ULONG WINAPI f_add(IRecordInfo *p) { return ++((Fake *)p)->refs; }
static ULONG WINAPI f_release(IRecordInfo *p) { return --((Fake *)p)->refs; }
static HRESULT WINAPI f_clear(IRecordInfo *p, void *data) {
    Item *i = data;
    ++((Fake *)p)->clears;
    SysFreeString(i->name);
    i->name = NULL;
    i->number = 0;
    return S_OK;
}
static HRESULT WINAPI f_copy(IRecordInfo *p, void *from, void *to) {
    Item *a = from, *b = to;
    ++((Fake *)p)->copies;
    SysFreeString(b->name);
    b->name = SysAllocString(a->name);
    b->number = a->number;
    return S_OK;
}
static HRESULT WINAPI f_size(IRecordInfo *p, ULONG *out) { (void)p; *out = sizeof(Item); return S_OK; }
static void *WINAPI f_create(IRecordInfo *p) { ++((Fake *)p)->made; return CoTaskMemAlloc(sizeof(Item)); }
static HRESULT WINAPI f_create_copy(IRecordInfo *p, void *from, void **out) {
    *out = f_create(p);
    ZeroMemory(*out, sizeof(Item));
    return f_copy(p, from, *out);
}
static HRESULT WINAPI f_destroy(IRecordInfo *p, void *data) {
    ++((Fake *)p)->freed;
    f_clear(p, data);
    CoTaskMemFree(data);
    return S_OK;
}

static void arrays(void) {
    IRecordInfoVtbl vt = {0};
    vt.QueryInterface = f_query; vt.AddRef = f_add; vt.Release = f_release;
    vt.RecordClear = f_clear; vt.RecordCopy = f_copy; vt.GetSize = f_size;
    vt.RecordCreate = f_create; vt.RecordCreateCopy = f_create_copy; vt.RecordDestroy = f_destroy;
    Fake fake = {&vt, 1, 0, 0, 0, 0};
    IRecordInfo *info = (IRecordInfo *)&fake, *seen = NULL;
    SAFEARRAYBOUND bound = {3, 2};
    CHECK(!SafeArrayCreateEx(VT_RECORD, 1, &bound, NULL));
    SAFEARRAY *a = SafeArrayCreateEx(VT_RECORD, 1, &bound, info), *b = NULL;
    CHECK(a && a->cbElements == sizeof(Item) && a->fFeatures & FADF_RECORD && !(a->fFeatures & FADF_HAVEVARTYPE));
    if (!a) return;
    CHECK(fake.refs == 2 && ((IRecordInfo **)a)[-1] == info);
    VARTYPE type = 0;
    CHECK(!SafeArrayGetVartype(a, &type) && type == VT_RECORD);
    CHECK(!SafeArrayGetRecordInfo(a, &seen) && seen == info && fake.refs == 3);
    f_release(info);
    Item one = {SysAllocString(L"one"), 7}, got = {0};
    LONG at = 3;
    CHECK(!SafeArrayPutElement(a, &at, &one));
    CHECK(!SafeArrayGetElement(a, &at, &got) && got.number == 7 && got.name != one.name && !lstrcmpW(got.name, L"one"));
    at = 5;
    CHECK(SafeArrayPutElement(a, &at, &one) == DISP_E_BADINDEX);
    CHECK(!SafeArrayCopy(a, &b) && b && fake.refs == 3 && ((Item *)b->pvData)[1].number == 7);
    CHECK(((Item *)b->pvData)[1].name != ((Item *)a->pvData)[1].name);
    CHECK(!SafeArrayDestroy(a) && fake.refs == 2);

    VARIANT v, w;
    VariantInit(&v), VariantInit(&w);
    V_VT(&v) = VT_ARRAY | VT_RECORD;
    V_ARRAY(&v) = b;
    CHECK(!VariantCopy(&w, &v) && V_ARRAY(&w) != b && fake.refs == 3);
    CHECK(!VariantClear(&v) && !VariantClear(&w) && fake.refs == 1);

    V_VT(&v) = VT_RECORD;
    V_RECORD(&v) = &one;
    V_RECORDINFO(&v) = info;
    CHECK(!VariantCopy(&w, &v) && V_VT(&w) == VT_RECORD && V_RECORD(&w) != &one && fake.refs == 2);
    CHECK(((Item *)V_RECORD(&w))->number == 7);
    CHECK(!VariantClear(&w) && fake.refs == 1 && fake.freed == 1);
    V_VT(&v) = VT_RECORD | VT_BYREF;
    CHECK(!VariantCopyInd(&w, &v) && V_VT(&w) == VT_RECORD && fake.refs == 2);
    CHECK(!VariantClear(&v) && !VariantClear(&w) && fake.refs == 1 && one.number == 7);

    // The way in which .NET builds an array.
    CHECK(!SafeArrayAllocDescriptorEx(VT_RECORD, 1, &a));
    CHECK(SafeArrayAllocData(a) != S_OK); // the size is not known yet
    CHECK(!SafeArraySetRecordInfo(a, info) && a->cbElements == sizeof(Item) && fake.refs == 2);
    a->rgsabound[0].cElements = 2;
    CHECK(!SafeArrayAllocData(a) && !((Item *)a->pvData)[1].name);
    at = 1;
    CHECK(!SafeArrayPutElement(a, &at, &one));
    CHECK(!SafeArrayDestroy(a) && fake.refs == 1);

    a = SafeArrayCreateVector(VT_I4, 0, 1);
    CHECK(SafeArrayGetRecordInfo(a, &seen) == E_INVALIDARG && SafeArraySetRecordInfo(a, info) == E_INVALIDARG);
    CHECK(!SafeArrayDestroy(a));
    a = SafeArrayCreateEx(VT_UNKNOWN, 1, &bound, (void *)&IID_IDispatch);
    IID id;
    CHECK(!SafeArrayGetIID(a, &id) && SAME(&id, &IID_IDispatch) && !SafeArrayDestroy(a));
    f_clear(info, &got), f_clear(info, &one);
}

#ifdef _WIN64
typedef struct { BSTR text; short few[3]; double real; VARIANT any; void *object; } Full;
static const GUID FULL = {0x2b7c5a10, 0x31d4, 0x4f0e, {0x8a, 0x11, 0x5c, 0x0d, 0x77, 0x21, 0x90, 0x01}};
static struct { TYPEDESC element; USHORT dims; SAFEARRAYBOUND bound; } few = {{{0}, VT_I2}, 1, {3, 0}};
static TYPEDESC interface_type = {{0}, VT_USERDEFINED};
static int held; // descriptions and references that were not given back
static HRESULT WINAPI t_query(ITypeInfo *p, REFIID id, void **out) { (void)p, (void)id; *out = NULL; return E_NOINTERFACE; }
static ULONG WINAPI t_add(ITypeInfo *p) { (void)p; return ++held; }
static ULONG WINAPI t_release(ITypeInfo *p) { (void)p; return --held; }
static ITypeInfoVtbl record_vt, object_vt;
static ITypeInfo record_type = {&record_vt}, object_type = {&object_vt};
static HRESULT WINAPI t_attr(ITypeInfo *p, TYPEATTR **out) {
    TYPEATTR *a = calloc(1, sizeof *a);
    a->guid = FULL;
    a->typekind = p == &record_type ? TKIND_RECORD : TKIND_INTERFACE;
    a->cbSizeInstance = p == &record_type ? sizeof(Full) : 8;
    a->cVars = p == &record_type ? 5 : 0;
    ++held;
    *out = a;
    return S_OK;
}
static void WINAPI t_free_attr(ITypeInfo *p, TYPEATTR *a) { (void)p; --held; free(a); }
static HRESULT WINAPI t_var(ITypeInfo *p, UINT i, VARDESC **out) {
    static const VARTYPE types[] = {VT_BSTR, VT_CARRAY, VT_R8, VT_VARIANT, VT_PTR};
    static const ULONG offsets[] = {offsetof(Full, text), offsetof(Full, few), offsetof(Full, real), offsetof(Full, any), offsetof(Full, object)};
    (void)p;
    VARDESC *v = calloc(1, sizeof *v);
    v->memid = 100 + i;
    v->varkind = VAR_PERINSTANCE;
    v->oInst = offsets[i];
    v->elemdescVar.tdesc.vt = types[i];
    if (i == 1) v->elemdescVar.tdesc.lpadesc = &few;
    if (i == 4) v->elemdescVar.tdesc.lptdesc = &interface_type;
    ++held;
    *out = v;
    return S_OK;
}
static void WINAPI t_free_var(ITypeInfo *p, VARDESC *v) { (void)p; --held; free(v); }
static HRESULT WINAPI t_docs(ITypeInfo *p, MEMBERID id, BSTR *name, BSTR *help, DWORD *context, BSTR *file) {
    static const WCHAR *const names[] = {L"text", L"few", L"real", L"any", L"object"};
    (void)p, (void)help, (void)context, (void)file;
    *name = SysAllocString(id < 100 ? L"Full" : names[id - 100]);
    return S_OK;
}
static HRESULT WINAPI t_reference(ITypeInfo *p, HREFTYPE r, ITypeInfo **out) { (void)p, (void)r; ++held; *out = &object_type; return S_OK; }

static void described(void) {
    record_vt.QueryInterface = t_query; record_vt.AddRef = t_add; record_vt.Release = t_release;
    record_vt.GetTypeAttr = t_attr; record_vt.ReleaseTypeAttr = t_free_attr;
    record_vt.GetVarDesc = t_var; record_vt.ReleaseVarDesc = t_free_var;
    record_vt.GetDocumentation = t_docs; record_vt.GetRefTypeInfo = t_reference;
    object_vt = record_vt;
    IRecordInfo *r = NULL;
    CHECK(GetRecordInfoFromTypeInfo(&object_type, &r) == TYPE_E_UNSUPFORMAT && !r && !held);
    CHECK(!GetRecordInfoFromTypeInfo(&record_type, &r) && r && held == 1);
    if (!r) return;
    ULONG n = 0;
    BSTR name = NULL, names[8];
    GUID id;
    CHECK(!r->lpVtbl->GetSize(r, &n) && n == sizeof(Full));
    CHECK(!r->lpVtbl->GetName(r, &name) && !lstrcmpW(name, L"Full"));
    SysFreeString(name);
    CHECK(!r->lpVtbl->GetGuid(r, &id) && SAME(&id, &FULL) && r->lpVtbl->IsMatchingType(r, r));
    n = 0;
    CHECK(!r->lpVtbl->GetFieldNames(r, &n, NULL) && n == 5);
    n = 8;
    CHECK(!r->lpVtbl->GetFieldNames(r, &n, names) && n == 5 && !lstrcmpW(names[3], L"any"));
    for (ULONG i = 0; i < n; ++i) SysFreeString(names[i]);

    Full *a = r->lpVtbl->RecordCreate(r), *b = NULL;
    CHECK(a && !a->text && !a->object && !V_VT(&a->any));
    VARIANT v;
    VariantInit(&v);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(L"12");
    CHECK(!r->lpVtbl->PutField(r, INVOKE_PROPERTYPUT, a, L"text", &v));
    CHECK(!r->lpVtbl->PutField(r, INVOKE_PROPERTYPUT, a, L"real", &v) && a->real == 12.0); // converted
    CHECK(!r->lpVtbl->PutField(r, INVOKE_PROPERTYPUT, a, L"any", &v) && V_VT(&a->any) == VT_BSTR);
    CHECK(r->lpVtbl->PutField(r, INVOKE_PROPERTYPUT, a, L"none", &v) == DISP_E_UNKNOWNNAME);
    VariantClear(&v);
    ITypeInfo *object = &object_type; // any object that counts
    a->object = object;
    ++held;
    a->few[2] = 5;
    int before = held;
    CHECK(!r->lpVtbl->RecordCreateCopy(r, a, (void **)&b) && b && held == before + 1);
    CHECK(b->few[2] == 5 && b->real == 12.0 && b->text != a->text && !lstrcmpW(b->text, L"12"));
    CHECK(V_BSTR(&b->any) != V_BSTR(&a->any));
    CHECK(!r->lpVtbl->GetField(r, b, L"text", &v) && V_VT(&v) == VT_BSTR && V_BSTR(&v) != b->text);
    VariantClear(&v);
    void *data = NULL;
    CHECK(!r->lpVtbl->GetFieldNoCopy(r, b, L"real", &v, &data) && V_VT(&v) == (VT_BYREF | VT_R8) && V_R8REF(&v) == &b->real);
    CHECK(!r->lpVtbl->RecordDestroy(r, b) && held == before);
    CHECK(!r->lpVtbl->RecordClear(r, a) && !a->text && !a->object && held == before - 1);
    CHECK(!r->lpVtbl->RecordDestroy(r, a));
    CHECK(!r->lpVtbl->Release(r) && !held);

    // A structure of the standard library, with an array in it.
    static const GUID standard = {0x20430, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
    ITypeLib *l = NULL;
    ITypeInfo *t = NULL;
    CHECK(!LoadRegTypeLib(&standard, 2, 0, 0, &l));
    if (!l) return;
    CHECK(!l->lpVtbl->GetTypeInfo(l, 0, &t)); // GUID
    CHECK(t && !GetRecordInfoFromTypeInfo(t, &r) && !r->lpVtbl->GetSize(r, &n) && n == 16);
    GUID copy = {0};
    CHECK(!r->lpVtbl->RecordCopy(r, (void *)&FULL, &copy) && SAME(&copy, &FULL));
    r->lpVtbl->Release(r);
    if (t) t->lpVtbl->Release(t);
    l->lpVtbl->Release(l);
    CHECK(GetRecordInfoFromGuids(&FULL, 1, 0, 0, &FULL, &r) == TYPE_E_LIBNOTREGISTERED);
}
#endif

int mainCRTStartup(void) {
    arrays();
#ifdef _WIN64
    described();
#endif
    printf("RECORDS %d failed\n", failed);
    ExitProcess(failed != 0);
}
