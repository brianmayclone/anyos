// SPDX-License-Identifier: MIT
// The TLS cipher suites CNG names. Qt's TLS module asks for them at its start.
typedef struct { U count; const W **names; } CngFunctions;
API U BCryptEnumContextFunctions(U, const W *, U, U *, CngFunctions **);
API void BCryptFreeBuffer(void *);

static int test_cng_functions(void) {
    static Byte own[8192] __attribute__((aligned(16)));
    CngFunctions *list = NULL;
    U size = 0, same = 0;
    if (BCryptEnumContextFunctions(1, L"SSL", 0x10002, &size, &list) || !list || size < sizeof *list || !list->count)
        return 230;
    // Every name is complete, inside of the buffer and one of TLS
    for (U i = 0; i < list->count; ++i) {
        const W *name = list->names[i];
        if ((const Byte *)name < (Byte *)list || (const Byte *)name >= (Byte *)list + size) return 231;
        if (name[0] != 'T' || name[1] != 'L' || name[2] != 'S' || name[3] != '_') return 232;
        static const W wanted[] = L"TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256";
        U n = 0;
        while (wanted[n] && wanted[n] == name[n]) ++n;
        same += wanted[n] == name[n];
    }
    if (same != 1) return 233;
    // A caller may bring its own memory
    CngFunctions *mine = (CngFunctions *)own;
    U room = 4;
    if (BCryptEnumContextFunctions(1, L"SSL", 0x10002, &room, &mine) != 0xc0000023 || room != size || room > sizeof own)
        return 234;
    if (BCryptEnumContextFunctions(1, L"SSL", 0x10002, &room, &mine) || mine != (CngFunctions *)own ||
        mine->count != list->count || (const Byte *)mine->names[0] < own)
        return 235;
    BCryptFreeBuffer(list);
    list = NULL;
    if (BCryptEnumContextFunctions(1, L"SSL", 0x10002, NULL, &list) != 0xc000000d ||
        BCryptEnumContextFunctions(1, NULL, 0x10002, &size, &list) != 0xc000000d ||
        BCryptEnumContextFunctions(1, L"No such context", 0x10002, &size, &list) != 0xc0000225 || list)
        return 236;
    return 0;
}
