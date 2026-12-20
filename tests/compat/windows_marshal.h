// SPDX-License-Identifier: MIT
// Query through the nondelegating entry point, then verify controlling
// IUnknown identity, a one-use in-process transfer and packet revocation.
static __declspec(noinline) void test_free_marshaler(void) {
    typedef unsigned (*Query)(void *, const void *, void **);
    typedef unsigned (*Release)(void *);
    typedef unsigned (*Class)(void *, const void *, void *, unsigned, void *, unsigned, void *);
    typedef unsigned (*Write)(void *, MemoryStream *, const void *, void *, unsigned, void *, unsigned);
    typedef unsigned (*Read)(void *, MemoryStream *, const void *, void **);
    typedef unsigned (*Revoke)(void *, MemoryStream *);
    static const unsigned unknown[] = {0, 0, 0xc0, 0x46000000};
    static const unsigned marshal[] = {3, 0, 0xc0, 0x46000000};
    HANDLE api = LoadLibraryA("api-ms-win-core-com-l1-1-0.dll");
    unsigned (*make)(void *, void **) = GetProcAddress(api, "CoCreateFreeThreadedMarshaler");
    unsigned (*guid)(void *) = GetProcAddress(api, "CoCreateGuid");
    unsigned (*backing)(MemoryStream *, void **) = GetProcAddress(api, "GetHGlobalFromStream");
    if (!make || !guid || !backing) ExitProcess(3430);
    MemoryStream *stream;
    void *inner, *iface, *obj, *storage;
    unsigned id[4], bytes;
    if (guid(id) || !(id[0] | id[1] | id[2] | id[3]) ||
        CreateStreamOnHGlobal(NULL, 1, &stream) || backing(stream, &storage) || !storage ||
        make(stream, &inner) || (*(Query **)inner)[0](inner, marshal, &iface) ||
        (*(Query **)iface)[0](iface, unknown, &obj) || obj != stream) ExitProcess(3431);
    (*(Release **)obj)[2](obj);
    if ((*(Class **)iface)[3](iface, unknown, stream, 3, NULL, 0, id) || id[0] != 0x33a ||
        (*(Class **)iface)[4](iface, unknown, stream, 3, NULL, 0, &bytes) || !bytes ||
        !(*(Write **)iface)[5](iface, stream, unknown, stream, 2, NULL, 0) ||
        (*(Write **)iface)[5](iface, stream, unknown, stream, 3, NULL, 0) ||
        stream->v->seek(stream, 0, 0, NULL) ||
        (*(Read **)iface)[6](iface, stream, unknown, &obj) || obj != stream)
        ExitProcess(3432);
    (*(Release **)obj)[2](obj);
    if (stream->v->seek(stream, 0, 0, NULL) ||
        !(*(Read **)iface)[6](iface, stream, unknown, &obj) || obj ||
        stream->v->seek(stream, 0, 0, NULL) ||
        (*(Write **)iface)[5](iface, stream, unknown, stream, 3, NULL, 0) ||
        stream->v->seek(stream, 0, 0, NULL) ||
        (*(Revoke **)iface)[7](iface, stream) ||
        (*(Release **)iface)[2](iface) != 1 || (*(Release **)inner)[2](inner) ||
        stream->v->release(stream)) ExitProcess(3433);
    if (make(NULL, &inner) || (*(Query **)inner)[0](inner, marshal, &iface) ||
        (*(Query **)iface)[0](iface, unknown, &obj) || obj != inner ||
        (*(Release **)obj)[2](obj) != 2 || (*(Release **)iface)[2](iface) != 1 ||
        (*(Release **)inner)[2](inner)) ExitProcess(3434);
}
