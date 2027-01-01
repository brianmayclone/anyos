// SPDX-License-Identifier: MIT
// MapVirtualKey and GetKeyNameText follow the keyboard layout, the Ex
// functions the one they are given. The exit code is the line of the first
// failed check. With "w" it waits until the layout of the session changes.
// With "k" it compares the keys that are pressed in its window with the
// functions. Escape ends it with 4000 and the number of keys.
typedef unsigned U;
typedef unsigned short W;
typedef __UINTPTR_TYPE__ P;
#define API __declspec(dllimport)
#define STD __stdcall
API U STD MapVirtualKeyW(U, U);
API U STD MapVirtualKeyA(U, U);
API U STD MapVirtualKeyExW(U, U, P);
API U STD MapVirtualKeyExA(U, U, P);
API short STD VkKeyScanExW(W, P);
API P STD GetKeyboardLayout(U);
API int STD ToUnicodeEx(U, U, const unsigned char *, W *, int, U, P);
API int STD GetKeyNameTextW(int, W *, int);
API U STD GetLastError(void);
API void STD SetLastError(U);
API void STD Sleep(U);
API W *STD GetCommandLineW(void);
typedef struct { U style; P proc; int extra, more; P instance, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { P window; U message; P w, l; U time; int x, y; } Message;
API W STD RegisterClassW(const Class *);
API P STD CreateWindowExW(U, const W *, const W *, U, int, int, int, int, P, P, P, void *);
API P STD DefWindowProcW(P, U, P, P);
API int STD GetMessageW(Message *, P, U, U);
API P STD DispatchMessageW(const Message *);
API __declspec(noreturn) void STD ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { TO_SCAN, TO_KEY, TO_CHARACTER, TO_KEY_SIDE, TO_SCAN_PREFIX };
enum { US = 0x04090409, GERMAN = 0x04070407, SWISS = 0x08070807, FRENCH = 0x040c040c, POLISH = 0x04150415, SPANISH = 0x040a040a };

static const struct { U layout, scan, key, character; } keys[] = {
    {SPANISH, 0x27, 0xc0, 0xf1}, {SPANISH, 0x2b, 0xbf, 0xe7}, {SPANISH, 0x0d, 0xdd, 0xa1},
    {US, 0x15, 'Y', 'Y'}, {US, 0x2c, 'Z', 'Z'}, {US, 0x0c, 0xbd, '-'}, {US, 0x1a, 0xdb, '['}, {US, 0x27, 0xba, ';'},
    {US, 0x35, 0xbf, '/'}, {US, 0x29, 0xc0, '`'}, {POLISH, 0x15, 'Y', 'Y'}, {POLISH, 0x35, 0xbf, '/'},
    {GERMAN, 0x15, 'Z', 'Z'}, {GERMAN, 0x2c, 'Y', 'Y'}, {GERMAN, 0x0c, 0xdb, 0xdf}, {GERMAN, 0x1a, 0xba, 0xfc},
    {GERMAN, 0x1b, 0xbb, '+'}, {GERMAN, 0x27, 0xc0, 0xf6}, {GERMAN, 0x28, 0xde, 0xe4}, {GERMAN, 0x29, 0xdc, '^'},
    {GERMAN, 0x2b, 0xbf, '#'}, {GERMAN, 0x35, 0xbd, '-'}, {GERMAN, 0x56, 0xe2, '<'},
    {SWISS, 0x15, 'Z', 'Z'}, {SWISS, 0x2c, 'Y', 'Y'}, {SWISS, 0x0d, 0xdd, '^'}, {SWISS, 0x1b, 0xc0, 0xa8},
    {SWISS, 0x27, 0xde, 0xf6}, {SWISS, 0x28, 0xdc, 0xe4}, {SWISS, 0x29, 0xbf, 0xa7}, {SWISS, 0x2b, 0xdf, '$'},
    {FRENCH, 0x10, 'A', 'A'}, {FRENCH, 0x1e, 'Q', 'Q'}, {FRENCH, 0x11, 'Z', 'Z'}, {FRENCH, 0x27, 'M', 'M'},
    {FRENCH, 0x02, '1', '&'}, {FRENCH, 0x32, 0xbc, ','}, {FRENCH, 0x33, 0xbe, ';'}, {FRENCH, 0x34, 0xbf, ':'},
    {FRENCH, 0x35, 0xdf, '!'}, {FRENCH, 0x1b, 0xba, '$'}};
// The same with every layout: with a prefix, what no prefix gives, sides
static const struct { U scan, key, side, back; } fixed[] = {
    {0x01, 27, 27, 1}, {0x0f, 9, 9, 0x0f}, {0x1c, 13, 13, 0x1c}, {0x39, 32, 32, 0x39}, {0x3b, 0x70, 0x70, 0x3b},
    {0x57, 0x7a, 0x7a, 0x57}, {0x58, 0x7b, 0x7b, 0x58}, {0x2a, 0x10, 0xa0, 0x2a}, {0x36, 0x10, 0xa1, 0x36},
    {0x1d, 0x11, 0xa2, 0x1d}, {0xe01d, 0x11, 0xa3, 0xe01d}, {0x38, 0x12, 0xa4, 0x38}, {0xe038, 0x12, 0xa5, 0xe038},
    {0xe04b, 0x25, 0x25, 0xe04b}, {0xe048, 0x26, 0x26, 0xe048}, {0xe035, 0x6f, 0x6f, 0xe035}, {0x37, 0x6a, 0x6a, 0x37},
    {0xe11d, 0x13, 0x13, 0xe11d}, {0xe05b, 0x5b, 0x5b, 0xe05b}, {0x45, 0x90, 0x90, 0x45}};

static int name_is(U scan, const W *wanted) {
    W name[32];
    int n = GetKeyNameTextW((int)(scan << 16), name, 32), i = 0;
    while (wanted[i] && name[i] == wanted[i]) ++i;
    return n == i && !wanted[i] && !name[i];
}
// What the functions without a layout say is what the current one gives.
static void session(void) {
    const P layout = GetKeyboardLayout(0);
    for (U type = 0; type < 5; ++type)
        for (U code = 0; code < 256; ++code) {
            CHECK(MapVirtualKeyW(code, type) == MapVirtualKeyExW(code, type, layout));
            CHECK(MapVirtualKeyA(code, type) == MapVirtualKeyExA(code, type, layout));
        }
    for (U i = 0; i < sizeof keys / sizeof *keys; ++i)
        if (keys[i].layout == (U)layout) CHECK(name_is(keys[i].scan, (W[]){(W)keys[i].character, 0}));
}
static P STD procedure(P window, U message, P w, P l) { return DefWindowProcW(window, message, w, l); }
static void pressed(void) {
    const Class kind = {.proc = (P)procedure, .name = L"key-map"};
    Message m;
    U count = 0;
    CHECK(RegisterClassW(&kind) && CreateWindowExW(0, L"key-map", L"Keys", 0x10cf0000, 100, 100, 300, 200, 0, 0, 0, 0));
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if (m.message == 0x100) {
            const U scan = (m.l >> 16 & 0xff) | (m.l >> 24 & 1 ? 0xe000 : 0);
            if (m.w == 27) ExitProcess(4000 + count);
            // Num Lock makes digits of the number pad, the table has its cursor keys.
            const int digit = m.w >= 0x60 && m.w <= 0x6e && MapVirtualKeyW((U)m.w, TO_SCAN) == scan;
            if (!digit && MapVirtualKeyW(scan, TO_KEY) != m.w) ExitProcess(0x10000 | scan << 8 | (U)m.w);
            ++count;
        }
        DispatchMessageW(&m);
    }
    ExitProcess(__LINE__);
}
void mainCRTStartup(void) {
    static unsigned char state[256];
    W ch[2];
    state[0x14] = 1;
    for (U shift = 0; shift <= 1; ++shift) {
        state[0x10] = (unsigned char)(shift << 7);
        CHECK(ToUnicodeEx(0xc0, 0x27, state, ch, 2, 0, SPANISH) == 1 && ch[0] == (shift ? 0xf1 : 0xd1));
        CHECK(ToUnicodeEx(0xbf, 0x2b, state, ch, 2, 0, SPANISH) == 1 && ch[0] == (shift ? 0xe7 : 0xc7));
        CHECK(ToUnicodeEx(0xdd, 0x0d, state, ch, 2, 0, SPANISH) == 1 && ch[0] == (shift ? 0xbf : 0xa1));
    }
    const W *line = GetCommandLineW();
    U length = 0;
    for (U i = 0; i < sizeof keys / sizeof *keys; ++i) {
        const P layout = keys[i].layout;
        CHECK(MapVirtualKeyExW(keys[i].scan, TO_KEY, layout) == keys[i].key);
        CHECK(MapVirtualKeyExA(keys[i].scan, TO_KEY_SIDE, layout) == keys[i].key);
        CHECK(MapVirtualKeyExW(keys[i].key, TO_SCAN, layout) == keys[i].scan);
        CHECK(MapVirtualKeyExW(keys[i].key, TO_SCAN_PREFIX, layout) == keys[i].scan);
        CHECK(MapVirtualKeyExW(keys[i].key, TO_CHARACTER, layout) == keys[i].character);
        const U letter = keys[i].character >= 'A' && keys[i].character <= 'Z' ? 0x20 : 0;
        CHECK((VkKeyScanExW((W)(keys[i].character | letter), layout) & 0xff) == (int)keys[i].key);
    }
    for (U i = 0; i < sizeof fixed / sizeof *fixed; ++i)
        for (U j = 0; j < sizeof keys / sizeof *keys; ++j) {
            const P layout = keys[j].layout;
            CHECK(MapVirtualKeyExW(fixed[i].scan, TO_KEY, layout) == fixed[i].key);
            CHECK(MapVirtualKeyExW(fixed[i].scan, TO_KEY_SIDE, layout) == fixed[i].side);
            CHECK(MapVirtualKeyExW(fixed[i].side, TO_SCAN_PREFIX, layout) == fixed[i].back);
        }
    CHECK(MapVirtualKeyW(0x10, TO_SCAN) == 0x2a && MapVirtualKeyW(0x67, TO_SCAN) == 0x47);
    CHECK(MapVirtualKeyW(0x25, TO_SCAN) == 0x4b && MapVirtualKeyW(0x13, TO_SCAN) == 0);
    CHECK(MapVirtualKeyW(0x61, TO_CHARACTER) == '1' && !MapVirtualKeyW(0x25, TO_CHARACTER));
    CHECK(!MapVirtualKeyW(0x70, TO_CHARACTER) && !MapVirtualKeyW(0, TO_SCAN) && !MapVirtualKeyW(300, TO_SCAN));
    SetLastError(0);
    CHECK(!MapVirtualKeyW('A', 5) && GetLastError() == 87);
    CHECK(name_is(0x148, L"Up") && name_is(0x48, L"Num 8") && name_is(0x1c, L"Enter") && name_is(0x44, L"F10"));
    session();
    while (line[length]) ++length;
    if (length > 2 && line[length - 1] == 'k' && line[length - 2] == ' ') pressed();
    if (length > 2 && line[length - 1] == 'w' && line[length - 2] == ' ') {
        const P before = GetKeyboardLayout(0);
        for (U i = 0; GetKeyboardLayout(0) == before; ++i) {
            CHECK(i < 600);
            Sleep(100);
        }
        CHECK(MapVirtualKeyW(0x15, TO_KEY) != MapVirtualKeyExW(0x15, TO_KEY, before));
        session();
        ExitProcess(4000);
    }
    ExitProcess(0);
}
