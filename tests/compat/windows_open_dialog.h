// SPDX-License-Identifier: MIT
// Build with build-pe-placement.sh output.exe --open. Stage "original text"
// in /Desktop/zzx.txt, cancel the first dialog and select zzx.txt in the next.
typedef uint16_t W;
typedef unsigned char B;
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoCreateInstance(const B *, void *, U, const B *, void **);
API void CoTaskMemFree(void *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int ReadFile(H, void *, U, U *, void *);
API int CloseHandle(H);

typedef struct {
    U (*query)(void *, const B *, void **);
    void *add;
    U (*release)(void *);
    U (*show)(void *, H);
    U (*types)(void *, U, const W *const *);
    U (*set_index)(void *, U);
    U (*index)(void *, U *);
    void *events[2];
    U (*set_options)(void *, U);
    U (*options)(void *, U *);
    void *unused[9];
    U (*result)(void *, void **);
    void *state[6];
    U (*results)(void *, void **);
} OpenDialog;
typedef struct {
    U (*query)(void *, const B *, void **);
    void *add;
    U (*release)(void *);
    void *unused[10];
    U (*state)(void *, U, U *);
    void *set_state;
    U (*edit_text)(void *, U, W **);
} CustomDialog;
typedef struct {
    U (*query)(void *, const B *, void **);
    void *add;
    U (*release)(void *);
    void *unused[3];
    U (*attributes)(void *, U, U, U *);
    U (*count)(void *, U *);
    U (*at)(void *, U, void **);
} ItemArray;
typedef struct {
    void *unknown[2];
    U (*release)(void *);
    U (*bind)(void *, void *, const B *, const B *, void **);
    U (*parent)(void *, void **);
    U (*name)(void *, U, W **);
} Item;
typedef struct {
    void *unknown[2];
    U (*release)(void *);
    U (*read)(void *, void *, U, U *);
} ItemStream;
static void check_open(H owner) {
    static const B cls[] = {0x9c,0x5a,0x1c,0xdc,0x8a,0xe8,0xde,0x4d,
                            0xa5,0xa1,0x60,0xf8,0x2a,0x20,0xae,0xf7};
    static const B open[] = {0x88,0x72,0x7c,0xd5,0xad,0xd4,0x68,0x47,
                             0xbe,0x02,0x9d,0x96,0x95,0x32,0xd9,0x60};
    static const B dialog[] = {0x36,0x51,0xf8,0x42,0x7e,0xdb,0x9c,0x43,
                               0x85,0xf1,0xe4,0x07,0x5d,0x13,0x5f,0xc8};
    static const W *const types[] = {L"All", L"*.*", L"Text", L"*.txt"};
    OpenDialog **d, **base;
    ItemArray **array, **again;
    Item **selected, **parent;
    U flags, index;
    if (CoInitializeEx(0, 2) > 1 || CoCreateInstance(cls, 0, 1, open, (void **)&d)) ExitProcess(11);
    if ((*d)->query(d, dialog, (void **)&base) || base != d || (*base)->release(base) != 1)
        ExitProcess(12);
    static const B customize[] = {0x1a,0xd2,0xfd,0xe6,0x3f,0x16,0x75,0x49,
                                  0x9c,0x8c,0xa6,0x9f,0x1b,0xa3,0x70,0x34};
    static const B unknown[16] = {[8] = 0xc0, [15] = 0x46};
    CustomDialog **controls;
    W *edit = (W *)1;
    U state = 3;
    if ((*d)->query(d, customize, (void **)&controls) || !controls || (void *)controls == d ||
        !(*controls)->state(controls, 7, &state) || state ||
        !(*controls)->edit_text(controls, 7, &edit) || edit ||
        (*controls)->query(controls, unknown, (void **)&base) || base != d ||
        (*base)->release(base) != 2 || (*controls)->release(controls) != 1)
        ExitProcess(27);
    if ((*d)->options(d, &flags) || !(*d)->set_options(d, flags | 0x200) ||
        (*d)->set_options(d, flags | 0x40) || (*d)->types(d, 2, types) ||
        (*d)->set_index(d, 1)) ExitProcess(13);
    if ((*d)->show(d, owner) != 0x800704c7 ||
        !(*d)->result(d, (void **)&selected) || selected ||
        !(*d)->results(d, (void **)&array) || array) ExitProcess(14);
    if ((*d)->show(d, owner) || (*d)->result(d, (void **)&selected) ||
        (*d)->index(d, &index) || index != 2) ExitProcess(15);
    static const B array_iid[] = {0x6d,0xa7,0x3e,0xb6,0x85,0x1f,0x6f,0x45,
                                  0xa1,0x9c,0x48,0x15,0x9e,0xfa,0x85,0x8b};
    if ((*d)->results(d, (void **)&array) || !array) ExitProcess(21);
    (*selected)->release(selected);
    (*d)->release(d);
    if ((*array)->query(array, array_iid, (void **)&again) || again != array ||
        (*again)->release(again) != 1 || (*array)->count(array, &index) || index != 1 ||
        (*array)->attributes(array, 1, 0x40000000, &flags) || flags != 0x40000000)
        ExitProcess(22);
    if (!(*array)->at(array, 1, (void **)&selected) || selected ||
        (*array)->at(array, 0, (void **)&selected) || (*array)->release(array))
        ExitProcess(23);
    W *path;
    if ((*selected)->name(selected, 0x80058000, &path) ||
        (*selected)->parent(selected, (void **)&parent)) ExitProcess(16);
    static const B stream_handler[] = {0xab,0xb3,0xeb,0x1c,0x10,0x7c,0x9a,0x49,
                                       0xa4,0x17,0x92,0xca,0x16,0xc4,0xcb,0x83};
    static const B stream_iid[16] = {0x0c, [8] = 0xc0, [15] = 0x46};
    ItemStream **stream;
    if (!(*parent)->bind(parent, 0, stream_handler, stream_iid, (void **)&stream) || stream ||
        !(*selected)->bind(selected, 0, stream_handler, dialog, (void **)&stream) || stream ||
        (*selected)->bind(selected, 0, stream_handler, stream_iid, (void **)&stream))
        ExitProcess(24);
    (*selected)->release(selected);
    W *dir;
    if ((*parent)->name(parent, 0x80058000, &dir)) ExitProcess(17);
    (*parent)->release(parent);
    for (U i = 0; i < sizeof L"/Desktop"/2; ++i)
        if (dir[i] != L"/Desktop"[i]) ExitProcess(18);
    CoTaskMemFree(dir);
    H f = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    CoTaskMemFree(path);
    char data[16];
    U count;
    if ((*stream)->read(stream, data, 13, &count) || count != 13 ||
        (*stream)->release(stream)) ExitProcess(25);
    for (U i = 0; i < count; ++i)
        if (data[i] != "original text"[i]) ExitProcess(26);
    if (f == (H)-1 || !ReadFile(f, data, sizeof data, &count, 0) || count != 13 ||
        !CloseHandle(f)) ExitProcess(19);
    for (U i = 0; i < count; ++i)
        if (data[i] != "original text"[i]) ExitProcess(20);
    CoUninitialize();
}
