// SPDX-License-Identifier: MIT
// An interface pointer in a stream that another process reads: this program
// starts itself, or with "other" the program of the other width (a file name
// that ends in 1.exe or 2.exe). Exit 0, or the line that failed.
#include "windows_com_calc.h"
API(u32) CoInitializeEx(void *, u32);
API(void) CoUninitialize(void);
API(u32) CoRegisterPSClsid(const void *, const void *);
API(u32) CoRegisterClassObject(const void *, void *, u32, u32, u32 *);
API(u32) CoMarshalInterface(void *, const void *, void *, u32, void *, u32);
API(u32) CoUnmarshalInterface(void *, const void *, void **);
API(u32) CoReleaseMarshalData(void *);
API(u32) CoGetMarshalSizeMax(u32 *, const void *, void *, u32, void *, u32);
API(u32) CreateStreamOnHGlobal(H, int, void **);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(const u16 *) GetCommandLineW(void);
API(H) CreateFileMappingW(H, void *, u32, u32, u32, const u16 *);
API(void *) MapViewOfFile(H, u32, u32, u32, H);
API(int) CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
API(u32) WaitForSingleObject(H, u32);
API(int) GetExitCodeProcess(H, u32 *);

static struct Shared { u32 bytes[2]; u8 data[2][1024]; } *shared;

static int has(const u16 *text, const char *word) {
    for (; *text; ++text) {
        int i = 0;
        while (word[i] && text[i] == (u8)word[i]) ++i;
        if (!word[i]) return 1;
    }
    return 0;
}
static void use_proxies(void) {
    void *factory;
    u32 cookie;
    CHECK(!NdrDllGetClassObject(class, psfactory, &factory, files, class, factory_space));
    CHECK(!CoRegisterClassObject(class, factory, 1, 1, &cookie) && !CoRegisterPSClsid(calc, class) &&
          !CoRegisterPSClsid(host, class));
}
static void rewind_stream(void *stream) {
    CHECK(!((u32(STD *)(void *, long long, u32, void *))((Object *)stream)->vt[5])(stream, 0, 0, 0));
}
// A stream with the bytes of the other process, at its start
static void *received(int i) {
    void *stream;
    u32 n = 0;
    CHECK(!CreateStreamOnHGlobal(0, 1, &stream));
    CHECK(!CALL(stream, 4, (void *, const void *, u32, u32 *), shared->data[i], shared->bytes[i], &n));
    CHECK(n == shared->bytes[i]);
    rewind_stream(stream);
    return stream;
}
static void send(int i, u32 flags) {
    void *stream;
    u32 most = 0;
    CHECK(!CoGetMarshalSizeMax(&most, calc, &server, 0, 0, flags) && most && most <= sizeof shared->data[i]);
    CHECK(!CreateStreamOnHGlobal(0, 1, &stream));
    CHECK(!CoMarshalInterface(stream, calc, &server, 0, 0, flags));
    rewind_stream(stream);
    CHECK(!(CALL(stream, 3, (void *, void *, u32, u32 *), shared->data[i], sizeof shared->data[i], &shared->bytes[i]) >> 31));
    CHECK(shared->bytes[i] && shared->bytes[i] <= most);
    RELEASE(stream);
}
static void use(Object *object) {
    int sum = 0;
    CHECK(!CALL(object, 3, (void *, int, int, int *), 40, 2, &sum) && sum == 42);
}
static void receiver(void) {
    Object *object, *again;
    void *stream = received(0);
    CHECK(!CoUnmarshalInterface(stream, calc, (void **)&object) && object);
    use(object);
    rewind_stream(stream);
    // The reference was for one receiver.
    CHECK(CoUnmarshalInterface(stream, calc, (void **)&again) && !again);
    RELEASE(stream);
    stream = received(1);
    for (int i = 0; i < 3; ++i) { // any number of them
        CHECK(!CoUnmarshalInterface(stream, i ? calc : unknown, (void **)&again) && again);
        if (i) use(again);
        RELEASE(again);
        rewind_stream(stream);
    }
    RELEASE(stream);
    RELEASE(object);
    CoUninitialize();
    ExitProcess(0);
}
void __stdcall start(void) {
    const u16 *line = GetCommandLineW();
    set_offsets();
    (void)check_dispatch; // of the shared header, for its other user
    H section = CreateFileMappingW((H)-1, 0, 4, 0, sizeof *shared, L"WxeComObjectStream");
    CHECK(section && (shared = MapViewOfFile(section, 6, 0, 0, sizeof *shared)));
    CHECK(!CoInitializeEx(0, 0));
    use_proxies();
    if (has(line, " receive")) receiver();
    server.refs = 1;
    send(0, 0); // MSHLFLAGS_NORMAL
    send(1, 1); // MSHLFLAGS_TABLESTRONG
    CHECK(server.refs > 1);

    static u16 command[340] = {'"'};
    static struct { u32 size; H more[16]; } startup = {.size = sizeof(H) == 8 ? 104 : 68};
    static struct { H process, thread; u32 ids[2]; } made;
    u32 n = 1 + GetModuleFileNameW(0, command + 1, 300), code = 1;
    if (has(line, " other")) command[n - 5] ^= '1' ^ '2';
    command[n++] = '"';
    for (const char *t = " receive"; *t; ++t) command[n++] = (u8)*t;
    CHECK(CreateProcessW(0, command, 0, 0, 0, 0, 0, 0, &startup, &made));
    CHECK(!WaitForSingleObject(made.process, 30000) && GetExitCodeProcess(made.process, &code));
    if (code) ExitProcess(code + 1000);

    // The table keeps the object until somebody releases it.
    void *stream = received(1);
    Object *object = NULL;
    CHECK(server.refs > 1 && !CoUnmarshalInterface(stream, calc, (void **)&object));
    use(object);
    RELEASE(object);
    rewind_stream(stream);
    CHECK(!CoReleaseMarshalData(stream));
    rewind_stream(stream);
    CHECK(CoUnmarshalInterface(stream, calc, (void **)&object) && !object);
    RELEASE(stream);
    for (int i = 0; i < 300 && server.refs > 1; ++i) WaitForSingleObject((H)-1, 10);
    CHECK(server.refs == 1);
    // A reference that nobody takes can be given back as well.
    send(0, 0);
    stream = received(0);
    CHECK(server.refs > 1 && !CoReleaseMarshalData(stream));
    for (int i = 0; i < 300 && server.refs > 1; ++i) WaitForSingleObject((H)-1, 10);
    CHECK(server.refs == 1);
    ExitProcess(0);
}
