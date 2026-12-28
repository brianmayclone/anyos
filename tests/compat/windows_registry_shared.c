// SPDX-License-Identifier: MIT
// One process changes a registry value while another one reads it. The reader
// must always see a whole value: one type, one size, one text. The first one
// also hears of changes that another program makes, and of its own.
// usage: windows_registry_shared.exe OTHER.exe   Exit code 0 if all is right.
// For #57 use @OTHER.exe for subkeys or @@OTHER.exe for value names. No spaces.
// @=OTHER.exe keeps the name B but changes its string data from B to D.
// The second process replaces a key while the first holds an enumeration cursor.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
API(long) RegCreateKeyExW(uintptr_t, const W *, U, W *, U, U, const void *, uintptr_t *, U *);
API(long) RegSetValueExW(uintptr_t, const W *, U, U, const void *, U);
API(long) RegQueryValueExW(uintptr_t, const W *, U *, U *, void *, U *);
API(long) RegNotifyChangeKeyValue(uintptr_t, int, U, uintptr_t, int);
API(long) RegFlushKey(uintptr_t);
API(long) RegOpenKeyExW(uintptr_t, const W *, U, U, uintptr_t *);
API(long) RegQueryInfoKeyW(uintptr_t, W *, U *, U *, U *, U *, U *, U *, U *, U *, U *, uint64_t *);
API(long) RegEnumValueW(uintptr_t, U, W *, U *, U *, U *, void *, U *);
API(long) RegEnumKeyExW(uintptr_t, U, W *, U *, U *, W *, U *, uint64_t *);
API(uintptr_t) GetStdHandle(U);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
API(void) Sleep(U);
API(uintptr_t) CreateThread(void *, size_t, U(__stdcall *)(void *), void *, U, U *);
API(int) CloseHandle(uintptr_t);
API(long) RegDeleteTreeW(uintptr_t, const W *);
API(long) RegCloseKey(uintptr_t);
API(U) GetTickCount(void);
API(uintptr_t) CreateEventW(void *, int, int, const W *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeProcess(uintptr_t, U *);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(W *) GetCommandLineW(void);
API(void) ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { BYTES = 508, SHORT = 40, TIME = 4000 };
static const uintptr_t user = (uintptr_t)(intptr_t)(int32_t)0x80000001;
static const W folder[] = L"Software\\WxeShared";
static unsigned char value[600];

// Kind 0 and 1 have one type and size, kind 2 another size, kind 3 another type.
static long put(uintptr_t h, unsigned kind) {
    volatile unsigned char *p = value;
    for (U i = 0; i < BYTES; ++i) p[i] = (unsigned char)('a' + kind);
    return RegSetValueExW(h, L"Value", 0, kind == 3 ? 7 : 3, value, kind == 2 ? SHORT : BYTES);
}

static void reader(uintptr_t h) {
    U seen = 0, start = GetTickCount(), reads = 0;
    while (GetTickCount() - start < TIME) {
        U type = 0, bytes = sizeof value;
        CHECK(!RegQueryValueExW(h, L"Value", 0, &type, value, &bytes));
        unsigned kind = value[0] - 'a';
        CHECK(kind < 4 && type == (kind == 3 ? 7u : 3u) && bytes == (kind == 2 ? (U)SHORT : (U)BYTES));
        for (U i = 1; i < bytes; ++i) CHECK(value[i] == value[0]);
        seen |= 1u << kind;
        ++reads;
    }
    CHECK(reads > 50 && (seen & 3) == 3);
    ExitProcess(0);
}

// What the other program does while the first one listens, in this order.
enum { SAME_KEY, NEW_KEY, BELOW, BELOW_UNHEARD, REMOVED, STEPS };
static void change(uintptr_t h, U step) {
    uintptr_t inner;
    if (step == SAME_KEY) CHECK(!put(h, 1));
    if (step == REMOVED) CHECK(!RegDeleteTreeW(h, L"Inner"));
    if (step == SAME_KEY || step == REMOVED) return;
    CHECK(!RegCreateKeyExW(h, L"Inner", 0, 0, 0, 0xf003f, 0, &inner, 0));
    if (step != NEW_KEY) CHECK(!put(inner, step == BELOW ? 0 : 1));
    RegCloseKey(inner);
}
static uintptr_t start(const W *program, W order, uintptr_t *thread) {
    static W line[300];
    static struct { U size; W *a, *b, *c; U d[8]; W e, f; unsigned char *g; uintptr_t std[3]; } startup;
    struct { uintptr_t process, thread; U ids[2]; } child;
    startup.size = sizeof startup;
    U n = 0;
    for (; program[n] && n < 290; ++n) line[n] = program[n];
    line[n] = ' ', line[n + 1] = order, line[n + 2] = 0;
    CHECK(CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, &startup, &child));
    *thread = child.thread;
    return child.process;
}
static uintptr_t shared_event;
static U __stdcall listen(void *key) { // and end without having heard anything
    return (U)RegNotifyChangeKeyValue((uintptr_t)key, 0, 4, shared_event, 1);
}
static U __stdcall listen_until(void *key) {
    return (U)RegNotifyChangeKeyValue((uintptr_t)key, 0, 4, 0, 0);
}
static void notifications(uintptr_t h, const W *program) {
    static const struct { U filter; int subtree, heard; } steps[STEPS] = {
        [SAME_KEY] = {4, 0, 1}, [NEW_KEY] = {1, 0, 1}, [BELOW] = {4, 1, 1}, [BELOW_UNHEARD] = {4, 0, 0}, [REMOVED] = {1, 0, 1}};
    uintptr_t event = CreateEventW(0, 0, 0, 0), thread, process, other;
    // A watcher hears of a new value, of a changed one and of the same again.
    static const unsigned char kinds[] = {1, 1, 2, 3, 0};
    for (U i = 0; i < sizeof kinds; ++i) {
        CHECK(!RegNotifyChangeKeyValue(h, 0, 4, event, 1));
        CHECK(!put(h, kinds[i]));
        CHECK(!WaitForSingleObject(event, 5000));
    }
    CHECK(WaitForSingleObject(event, 0) == 258);
    CHECK(!put(h, 1) && WaitForSingleObject(event, 50) == 258); // one watch, one change
    for (U i = 0; i < STEPS; ++i) {
        CHECK(!RegNotifyChangeKeyValue(h, steps[i].subtree, steps[i].filter, event, 1));
        process = start(program, (W)('0' + i), &thread);
        U code = 1;
        CHECK(!WaitForSingleObject(process, 20000) && GetExitCodeProcess(process, &code) && !code);
        CHECK(WaitForSingleObject(event, 0) == (steps[i].heard ? 0u : 258u));
        CloseHandle(process), CloseHandle(thread);
        if (!steps[i].heard) { // Its own change ends the watch.
            CHECK(!put(h, 0) && !WaitForSingleObject(event, 5000));
        }
    }
    // Closing the key and the end of the thread end a watch with a signal.
    CHECK(!RegCreateKeyExW(user, folder, 0, 0, 0, 0xf003f, 0, &other, 0));
    CHECK(!RegNotifyChangeKeyValue(other, 0, 4, event, 1) && !RegCloseKey(other));
    CHECK(!WaitForSingleObject(event, 0));
    shared_event = event;
    thread = CreateThread(0, 0, listen, (void *)h, 0, 0);
    CHECK(!WaitForSingleObject(thread, 5000) && !WaitForSingleObject(event, 5000));
    CloseHandle(thread);
    // Without an event the call itself waits.
    thread = CreateThread(0, 0, listen_until, (void *)h, 0, 0);
    CHECK(WaitForSingleObject(thread, 200) == 258 && !put(h, 2) && !WaitForSingleObject(thread, 5000));
    CloseHandle(thread);
    CHECK(RegNotifyChangeKeyValue(h, 0, 4, 0, 1) && RegNotifyChangeKeyValue(h, 0, 0, event, 1) == 87);
    CloseHandle(event);
}

static uint64_t written(uintptr_t h) {
    uint64_t alone = 0, all = 0;
    U keys, values;
    CHECK(!RegQueryInfoKeyW(h, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &alone) && alone);
    CHECK(!RegQueryInfoKeyW(h, 0, 0, 0, &keys, 0, 0, &values, 0, 0, 0, &all) && all == alone);
    return alone;
}

// The time of a key follows its values, also one that keeps its type and size.
static void times(uintptr_t h) {
    CHECK(!put(h, 0));
    uint64_t before = written(h), listed = 0;
    Sleep(1100);
    CHECK(!put(h, 0) && written(h) == before); // nothing new
    CHECK(!put(h, 1));
    uint64_t after = written(h);
    CHECK(after - before >= 10000000 && after - before < 600000000);
    uintptr_t parent;
    CHECK(!RegOpenKeyExW(user, L"Software", 0, 0x20019, &parent));
    for (U i = 0; !listed; ++i) {
        W name[256];
        U n = 256, same = 0;
        uint64_t time;
        CHECK(!RegEnumKeyExW(parent, i, name, &n, 0, 0, 0, &time));
        while (name[same] && (name[same] | 32) == (folder[9 + same] | 32)) ++same;
        if (same == n && !folder[9 + n]) listed = time;
    }
    CHECK(!RegCloseKey(parent) && listed == after);
}

static uintptr_t make_pair(uintptr_t parent, const W *first, const W *second, int values) {
    uintptr_t key, child;
    U made;
    CHECK(!RegCreateKeyExW(parent, L"Cursor", 0, 0, 0, 0xf003f, 0, &key, &made) && made == 1);
    if (values) {
        CHECK(!RegSetValueExW(key, first, 0, 1, first, 2 * sizeof(W)));
        CHECK(!RegSetValueExW(key, second, 0, 1, second, 2 * sizeof(W)));
    } else {
        CHECK(!RegCreateKeyExW(key, first, 0, 0, 0, 0xf003f, 0, &child, 0) && !RegCloseKey(child));
        CHECK(!RegCreateKeyExW(key, second, 0, 0, 0, 0xf003f, 0, &child, 0) && !RegCloseKey(child));
    }
    return key;
}

static long item(uintptr_t key, U index, W *name, int values) {
    U n = 16;
    if (values) return RegEnumValueW(key, index, name, &n, 0, 0, 0, 0);
    return RegEnumKeyExW(key, index, name, &n, 0, 0, 0, 0);
}

// Only the synthetic single-letter names are meaningful on success.
static void report(U index, U status, const W *name) {
    char line[] = "index 0 status 0000000000 name -\n";
    line[6] += index;
    if (!status) line[31] = name[0] >= 'A' && name[0] <= 'D' && !name[1] ? (char)name[0] : '?';
    for (U i = 25; i > 15; --i) {
        line[i - 1] += status % 10;
        status /= 10;
    }
    U written;
    WriteFile(GetStdHandle((U)-11), line, sizeof line - 1, &written, 0);
}

static long second_value(uintptr_t key, W *name, W *data) {
    U n = 16, type = 0, bytes = 2 * sizeof(W);
    long status = RegEnumValueW(key, 1, name, &n, 0, &type, data, &bytes);
    if (!status) CHECK(type == 1 && bytes == 2 * sizeof(W) && !data[1]);
    return status;
}

static void cursor(uintptr_t parent, const W *program, W mode) {
    int values = mode != 'c';
    W data[2], observed[2];
    W name[16], repeat[16], restart[16];
    uintptr_t old = make_pair(parent, L"A", L"B", values);
    CHECK(!item(old, 0, name, values) && name[0] == 'A' && !name[1]);
    CHECK(!item(old, 1, name, values) && name[0] == 'B' && !name[1]);
    if (mode == 'b') CHECK(!second_value(old, name, data) && name[0] == 'B' && !name[1] && data[0] == 'B');
    uintptr_t thread, process = start(program, mode, &thread);
    U code;
    CHECK(!WaitForSingleObject(process, 20000) && GetExitCodeProcess(process, &code) && !code);
    CloseHandle(process), CloseHandle(thread);

    long again = mode == 'b' ? second_value(old, repeat, observed) : item(old, 1, repeat, values);
    long first = item(old, 0, restart, values);
    CHECK(!RegCloseKey(old));
    uintptr_t fresh;
    CHECK(!RegOpenKeyExW(parent, L"Cursor", 0, 0x20019, &fresh));
    CHECK(!item(fresh, 0, name, values) && name[0] == 'C' && !name[1]);
    if (mode == 'b') {
        CHECK(!second_value(fresh, name, data) && name[0] == 'B' && !name[1] && data[0] == 'D');
    } else CHECK(!item(fresh, 1, name, values) && name[0] == 'D' && !name[1]);
    CHECK(!RegCloseKey(fresh) && !RegDeleteTreeW(parent, L"Cursor"));
    if (again != 1018 || first != 1018) {
        report(1, again, repeat);
        report(0, first, restart);
        if (mode == 'b' && !again) {
            char line[] = "data -\n";
            if (observed[0] >= 'A' && observed[0] <= 'D') line[5] = (char)observed[0];
            U written;
            WriteFile(GetStdHandle((U)-11), line, sizeof line - 1, &written, 0);
        }
    }
    char marker[] = "registry cursor ?\n";
    marker[sizeof marker - 3] = (char)mode;
    U written;
    WriteFile(GetStdHandle((U)-11), marker, sizeof marker - 1, &written, 0);
    // Distinguish a cached old name followed by a name from the replacement.
    if (!again && repeat[0] == 'B' && !repeat[1] && !first && restart[0] == 'C' && !restart[1])
        ExitProcess(mode == 'b' && observed[0] == 'D' ? 1003 : values ? 1002 : 1001);
    CHECK(again == 1018 && first == 1018);
}

void mainCRTStartup(void) {
    uintptr_t h;
    CHECK(!RegCreateKeyExW(user, folder, 0, 0, 0, 0xf003f, 0, &h, 0));
    W *p = GetCommandLineW(), *last = p;
    for (; *p; ++p) if (*p == ' ' && p[1] && p[1] != ' ') last = p + 1;
    if ((last[0] == 'c' || last[0] == 'v' || last[0] == 'b') && !last[1]) {
        CHECK(!RegDeleteTreeW(h, L"Cursor"));
        uintptr_t key = make_pair(h, L"C", last[0] == 'b' ? L"B" : L"D", last[0] != 'c');
        if (last[0] == 'b') CHECK(!RegSetValueExW(key, L"B", 0, 1, L"D", 2 * sizeof(W)));
        CHECK(!RegCloseKey(key));
        ExitProcess(0);
    }
    if (last[0] == '@' && last[1]) {
        W mode = last[1] == '=' ? 'b' : last[1] == '@' ? 'v' : 'c';
        const W *program = last + (mode == 'c' ? 1 : 2);
        CHECK(*program);
        cursor(h, program, mode);
        CHECK(!RegCloseKey(h));
        ExitProcess(0);
    }
    if (last[0] == 'r' && !last[1]) reader(h);
    if (last[0] >= '0' && last[0] < '0' + STEPS && !last[1]) {
        change(h, last[0] - '0');
        ExitProcess(0);
    }

    CHECK(!put(h, 0));
    notifications(h, last);
    times(h);
    CHECK(!put(h, 0));
    CHECK(!RegFlushKey(h));

    uintptr_t thread, process = start(last, 'r', &thread);
    U code = 259;
    // Mostly the same type and size, sometimes another one.
    for (U i = 0; WaitForSingleObject(process, 0) == 258; ++i) CHECK(!put(h, i % 16 < 14 ? i & 1 : i % 16 - 12));
    CHECK(GetExitCodeProcess(process, &code));
    if (code) ExitProcess(1000 + code);
    RegCloseKey(h);
    CHECK(!RegDeleteTreeW(user, folder));
    ExitProcess(0);
}
