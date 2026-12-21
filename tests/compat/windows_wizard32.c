// SPDX-License-Identifier: MIT
// Resource-backed property pages. No third-party application or SDK needed.
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
U API CreatePropertySheetPageW(U *);
int API DestroyPropertySheetPage(U);
int API PropertySheetW(U *);
U API GetParent(U);
U API SetWindowLongW(U, int, U);
int API PostMessageW(U, U, U, U);
U API GetModuleHandleW(void *);
void API ExitProcess(U);

U API SendDlgItemMessageW(U, U, U, U, U);
U API GetDlgItemTextW(U, U, unsigned short *, U);
static U offset;
static U __stdcall stream(U cookie, char *buf, U size, U *count) {
    const char data[] = "{\\rtf1 Test\\u252?}";
    if (cookie) return cookie;
    *count = 0;
    while (*count < 3 && *count < size && offset + 1 < sizeof data)
        buf[(*count)++] = data[offset++];
    return 0;
}
static void check_stream(U hwnd) {
    U source[] = {0, 0, (U)stream};
    unsigned short s[16];
    offset = 0;
    SendDlgItemMessageW(hwnd, 11, 0x449, 2, (U)source);
    if (offset) ExitProcess(21);
    if (SendDlgItemMessageW(hwnd, 12, 0x449, 2, (U)source) != 5 || source[1]) ExitProcess(22);
    source[0] = 123;
    if (SendDlgItemMessageW(hwnd, 12, 0x449, 2, (U)source) || source[1] != 123) ExitProcess(23);
    if (GetDlgItemTextW(hwnd, 12, s, 16) != 5 || s[0] != 'T' || s[4] != 252 || s[5])
        ExitProcess(24);
}

static int refs, created, released, activations, finished, cancel, resets, veto;
static U __stdcall callback(U hwnd, U message, U *desc) {
    (void)hwnd;
    if (desc[7] != 123) ExitProcess(10);
    if (!message) refs++;
    if (message == 1) released++;
    if (message == 2) created++;
    return 1;
}
static int __stdcall page(U hwnd, U message, U w, U l) {
    (void)w;
    if (message == 0x110 && ((U *)l)[7] != 123) ExitProcess(11);
    if (message == 0x110) check_stream(hwnd);
    if (message != 0x4e) return 0;
    int event = ((int *)l)[2];
    if (event == -200) {
        const U press[] = {1, 0, 1, 2}; // next, back, next, finish
        if (activations > 3) ExitProcess(12);
        U key = cancel ? 5 : press[activations];
        activations++;
        if (!PostMessageW(GetParent(hwnd), 0x471, key, 0)) ExitProcess(13);
    }
    if (event == -207 && !veto++) {
        SetWindowLongW(hwnd, 0, (U)-1);
        PostMessageW(GetParent(hwnd), 0x471, 1, 0);
        return 1;
    }
    if (event == -208) finished++;
    if (event == -203) resets++;
    return 0;
}
void mainCRTStartup(void) {
    U inst = GetModuleHandleW(0);
    U count = 0;
    U desc[10] = {40, 0xc0, inst, 101, 0, 0, (U)page, 123, (U)callback, (U)&count};
    U handle = CreatePropertySheetPageW(desc);
    if (!handle || count != 1 || !DestroyPropertySheetPage(handle) || count) ExitProcess(14);
    // A callback-only descriptor must work even when pcRefParent is null.
    desc[1] = 0x80;
    desc[9] = 0;
    for (cancel = 0; cancel < 2; ++cancel) {
        activations = 0;
        U handles[2];
        for (U i = 0; i < 2; ++i) {
            desc[3] = 101 + i;
            handles[i] = CreatePropertySheetPageW(desc);
            if (!handles[i]) ExitProcess(15);
        }
        U header[10] = {40, 0x20, 0, inst, 0, (U)L"Wizard", 2, 0, (U)handles, 0};
        if (PropertySheetW(header) != !cancel || count) ExitProcess(16);
        if (activations != (cancel ? 1 : 4)) ExitProcess(17);
    }
    if (refs != 5 || released != 5 || created != 3 || finished != 1 || resets != 1 || veto != 3)
        ExitProcess(18);
    ExitProcess(0);
}
