// SPDX-License-Identifier: MIT
// Build with build-pe-placement.sh output.exe --open. Stage "original text"
// in /Users/root/Desktop/zzx.txt and "second file" in /Users/root/Desktop/zza.txt. Cancel the first
// dialog. In the next one choose the file type "Text", then open zzx.txt. In
// the last one, which begins with "Text", open both files.
typedef uint16_t W;
typedef unsigned char B;
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CreateBindCtx(U, void **);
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
    U (*walk)(void *, void **);
} ItemArray;
typedef struct {
    void *unknown[2];
    U (*release)(void *);
    U (*next)(void *, U, void **, U *);
    U (*skip)(void *, U);
    U (*reset)(void *);
    U (*clone)(void *, void **);
} ItemWalk;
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
// Two files at once, all in the same folder.
static void check_several(OpenDialog **d, H owner) {
    ItemArray **array;
    ItemWalk **walk, **copy;
    Item **item, **two[3];
    W *names[2];
    U n, index;
    if ((*d)->show(d, owner)) ExitProcess(30);
    // One item is no answer for several files.
    if (!(*d)->result(d, (void **)&item) || item) ExitProcess(31);
    if ((*d)->index(d, &index) || index != 2 || (*d)->results(d, (void **)&array) || (*array)->count(array, &n) || n != 2 ||
        (*array)->attributes(array, 1, 0x40000000, &n) || n != 0x40000000) ExitProcess(32);
    if ((*array)->walk(array, (void **)&walk) || (*walk)->next(walk, 3, (void **)two, &n) != 1 || n != 2) ExitProcess(33);
    if ((*walk)->reset(walk) || (*walk)->skip(walk, 1) || (*walk)->clone(walk, (void **)&copy) ||
        (*copy)->next(copy, 1, (void **)&item, 0) || item != two[1] || (*copy)->skip(copy, 1) != 1) ExitProcess(34);
    (*item)->release(item);
    (*copy)->release(copy);
    (*walk)->release(walk);
    // The picker may return either order. Match each path to its own bytes.
    U seen = 0;
    for (U i = 0; i < 2; ++i) {
        if ((*two[i])->name(two[i], 0x80058000, &names[i]) || !names[i]) ExitProcess(35);
        U which = 0;
        for (U k = 0; k < 2; ++k) {
            const W *path = k ? L"C:\\Users\\root\\Desktop\\zzx.txt" : L"C:\\Users\\root\\Desktop\\zza.txt";
            U j = 0;
            while (path[j] && path[j] == names[i][j]) ++j;
            if (!path[j] && !names[i][j]) which = 1u << k;
        }
        if (!which || (seen & which)) ExitProcess(37);
        seen |= which;
        H f = CreateFileW(names[i], 0x80000000, 1, 0, 3, 0, 0);
        CoTaskMemFree(names[i]);
        char data[16] = {0};
        if (f == (H)-1 || !ReadFile(f, data, sizeof data, &n, 0) || !CloseHandle(f)) ExitProcess(36);
        const char *expected = which == 1 ? "second file" : "original text";
        if (n != (which == 1 ? 11u : 13u)) ExitProcess(39);
        for (U j = 0; j < n; ++j)
            if (data[j] != expected[j]) ExitProcess(40);
        (*two[i])->release(two[i]);
    }
    if ((*array)->release(array)) ExitProcess(37);
}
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
    if ((*d)->options(d, &flags) || (*d)->set_options(d, flags | 0x240) ||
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
    Item **direct = selected;
    if (!direct) ExitProcess(41);
    if ((*d)->set_options(d, flags | 0x240)) ExitProcess(38); // FORCEFILESYSTEM | ALLOWMULTISELECT
    check_several(d, owner);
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
    // GetResult must survive reuse and release of the dialog, just like GetResults.
    W *original;
    if ((*direct)->name(direct, 0x80058000, &original) || !original) ExitProcess(42);
    for (U i = 0; i < sizeof L"C:\\Users\\root\\Desktop\\zzx.txt" / sizeof(W); ++i)
        if (original[i] != L"C:\\Users\\root\\Desktop\\zzx.txt"[i]) ExitProcess(43);
    CoTaskMemFree(original);
    ItemStream **first = 0;
    if ((*direct)->bind(direct, 0, stream_handler, stream_iid, (void **)&first) || !first)
        ExitProcess(44);
    (*direct)->release(direct);
    // A real IBindCtx is unsupported even for an otherwise valid file.
    typedef struct { void *unknown[2]; U (*release)(void *); } Binding;
    Binding **context = 0;
    if (CreateBindCtx(0, (void **)&context) || !context) ExitProcess(28);
    ItemStream **stream = (ItemStream **)selected;
    U result = (*selected)->bind(selected, context, stream_handler, stream_iid, (void **)&stream);
    (*context)->release(context);
    if (result != 0x80004001u || stream) ExitProcess(29);
    if (!(*parent)->bind(parent, 0, stream_handler, stream_iid, (void **)&stream) || stream ||
        !(*selected)->bind(selected, 0, stream_handler, dialog, (void **)&stream) || stream ||
        (*selected)->bind(selected, 0, stream_handler, stream_iid, (void **)&stream))
        ExitProcess(24);
    (*selected)->release(selected);
    W *dir;
    if ((*parent)->name(parent, 0x80058000, &dir)) ExitProcess(17);
    (*parent)->release(parent);
    for (U i = 0; i < sizeof L"C:\\Users\\root\\Desktop"/2; ++i)
        if (dir[i] != L"C:\\Users\\root\\Desktop"[i]) ExitProcess(18);
    CoTaskMemFree(dir);
    H f = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    CoTaskMemFree(path);
    char data[16] = {0}, from_array[13] = {0}, from_file[16] = {0};
    U count;
    // Reading the direct result must not advance the array item's stream.
    if ((*first)->read(first, data, 5, &count) || count != 5 ||
        (*first)->read(first, data + 5, 8, &count) || count != 8) ExitProcess(45);
    for (U i = 0; i < 13; ++i)
        if (data[i] != "original text"[i]) ExitProcess(46);
    data[13] = '!';
    if ((*first)->read(first, data + 13, 1, &count) != 1 || count || data[13] != '!' ||
        (*first)->release(first)) ExitProcess(47);
    if ((*stream)->read(stream, from_array, sizeof from_array, &count) || count != 13 ||
        (*stream)->release(stream)) ExitProcess(25);
    for (U i = 0; i < count; ++i)
        if (from_array[i] != "original text"[i]) ExitProcess(26);
    if (f == (H)-1 || !ReadFile(f, from_file, sizeof from_file, &count, 0) || count != 13 ||
        !CloseHandle(f)) ExitProcess(19);
    for (U i = 0; i < count; ++i)
        if (from_file[i] != "original text"[i]) ExitProcess(20);
    CoUninitialize();
}
