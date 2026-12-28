// SPDX-License-Identifier: MIT
// Build with build-pe-placement.sh output.exe --save. Cancel once, then
// confirm the suggested filename in a folder without a file of that name.
typedef uint16_t W;
typedef unsigned char B;
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoCreateInstance(const B *, void *, U, const B *, void **);
API void CoTaskMemFree(void *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int CloseHandle(H);
API U GetFullPathNameW(const W *, U, W *, W **);

typedef struct {
    U (*query)(void *, const B *, void **);
    void *add;
    U (*release)(void *);
    U (*show)(void *, H);
    U (*types)(void *, U, const W *const *);
    void *index[2];
    U (*advise)(void *, void *, U *);
    U (*unadvise)(void *, U);
    U (*set_options)(void *, U);
    U (*options)(void *, U *);
    void *folders[4];
    U (*set_name)(void *, const W *);
    U (*name)(void *, W **);
    U (*title)(void *, const W *);
    void *labels[2];
    U (*result)(void *, void **);
    void *place;
    U (*extension)(void *, const W *);
} SaveDialog;
typedef struct {
    void *unknown[2];
    U (*release)(void *);
    void *unused[2];
    U (*name)(void *, U, W **);
    U (*attributes)(void *, U, U *);
} Item;
static int same_name(const W *s, const W *expected) {
    if (!s) return 0;
    while (*s && *s == *expected) { ++s; ++expected; }
    return *s == *expected;
}
typedef struct {
    const void *const *vt;
    U refs, cookie, calls;
} Events;
static U retain(Events *sink) { return ++sink->refs; }
static U release(Events *sink) { return --sink->refs; }
static U file_ok(Events *sink, SaveDialog **d) {
    Item **selected;
    if ((*d)->result(d, (void **)&selected) || !selected) ExitProcess(24);
    (*selected)->release(selected);
    if ((*d)->unadvise(d, sink->cookie) || sink->refs != 2) ExitProcess(25);
    ++sink->calls;
    return 0;
}
static void check_save(H owner) {
    static const B cls[] = {0xf3,0xe2,0xb4,0xc0,0x21,0xba,0x73,0x47,
                            0x8d,0xba,0x33,0x5e,0xc9,0x46,0xeb,0x8b};
    static const B save[] = {0x23,0xcd,0xbc,0x84,0xde,0x5f,0xdb,0x4c,
                             0xae,0xa4,0xaf,0x64,0xb8,0x3d,0x78,0xab};
    static const B open[] = {0x88,0x72,0x7c,0xd5,0xad,0xd4,0x68,0x47,
                             0xbe,0x02,0x9d,0x96,0x95,0x32,0xd9,0x60};
    SaveDialog **d;
    Item **selected = (Item **)1;
    U flags;
    W *name;
    // Editors register dozens of language filters before opening the picker.
    const W *types[160];
    for (U i = 0; i < 80; ++i) {
        types[2*i] = L"Text";
        types[2*i+1] = L"*.txt";
    }
    if (CoInitializeEx(0, 2) > 1 || CoCreateInstance(cls, 0, 1, save, (void **)&d)) ExitProcess(11);
    if ((*d)->query(d, open, (void **)&selected) != 0x80004002u || selected) ExitProcess(12);
    if ((*d)->options(d, &flags) || !(flags & 2) || (*d)->set_options(d, flags | 64)) ExitProcess(13);
    if ((*d)->title(d, L"Text speichern – WXE") ||
        (*d)->types(d, 257, types) != 0x80070057u || (*d)->types(d, 80, types) || (*d)->set_name(d, L"WXE-Save-800") ||
        (*d)->extension(d, L"txt") || (*d)->name(d, &name) || !same_name(name, L"WXE-Save-800"))
        ExitProcess(14);
    CoTaskMemFree(name);
    static const void *const methods[] = {0, retain, release, file_ok};
    Events sink = {methods, 1, 0, 0};
    if ((*d)->advise(d, &sink, &sink.cookie) || !sink.cookie || sink.refs != 2) ExitProcess(23);
    if ((*d)->show(d, owner) != 0x800704c7u || sink.calls) ExitProcess(15);
    if (!(*d)->result(d, (void **)&selected) || selected) ExitProcess(16);
    if ((*d)->show(d, owner)) ExitProcess(17);
    if (sink.calls != 1 || sink.refs != 1 || !(*d)->unadvise(d, sink.cookie)) ExitProcess(26);
    if ((*d)->result(d, (void **)&selected) || !selected || (*d)->release(d)) ExitProcess(18);
    if ((*selected)->name(selected, 0, &name) || !same_name(name, L"WXE-Save-800.txt")) ExitProcess(19);
    CoTaskMemFree(name);
    if ((*selected)->name(selected, 0x80058000u, &name) || !name || !*name) ExitProcess(20);
    // A native picker result must not silently become a separate C: path.
    W full[260], *part;
    U n = GetFullPathNameW(name, 260, full, &part);
    if (!n || n >= 260 || !same_name(full, name) || !same_name(part, L"WXE-Save-800.txt"))
        ExitProcess(27);
    if (GetFullPathNameW(L"C:\\Test.txt", 260, full, &part) != 11 ||
        !same_name(full, L"C:\\Test.txt") || part != full + 3) ExitProcess(28);
    // Choosing a destination must not create it or truncate existing data.
    H file = CreateFileW(name, 0x80000000u, 7, 0, 3, 0, 0);
    if (file != ~(H)0) { CloseHandle(file); ExitProcess(21); }
    CoTaskMemFree(name);
    // SFGAO_FILESYSTEM without the file, SFGAO_VALIDATE only with it.
    if ((*selected)->attributes(selected, 0x40000000u, &flags) || flags != 0x40000000u) ExitProcess(29);
    if ((*selected)->attributes(selected, 0x60000000u, &flags) != 1 || flags != 0x40000000u) ExitProcess(30);
    if ((*selected)->attributes(selected, 0x41000000u, &flags) != 0x80070002u) ExitProcess(31);
    if ((*selected)->release(selected)) ExitProcess(22);
    CoUninitialize();
}
