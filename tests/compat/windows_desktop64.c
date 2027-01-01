// SPDX-License-Identifier: MIT
// PE32+ services of desktop programs: task dialogs, WMI queries and C
// runtime functions. Runs without input; the exit code names the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t W;
typedef uint32_t U;
typedef uintptr_t H;
#define IMPORT __declspec(dllimport)
IMPORT __declspec(noreturn) void ExitProcess(U);
IMPORT U GetTickCount(void);
IMPORT U CoInitializeEx(void *, U);
IMPORT U CoCreateInstance(const void *, void *, U, const void *, void **);
IMPORT U CoSetProxyBlanket(void *, U, U, W *, U, U, void *, U);
IMPORT W *SysAllocString(const W *);
IMPORT void SysFreeString(W *);
IMPORT H SendMessageW(H, U, H, H);
IMPORT int PostMessageW(H, U, H, H);
IMPORT int IsWindow(H);
IMPORT U TaskDialogIndirect(const void *, int *, int *, int *);
IMPORT char *strpbrk(const char *, const char *);
IMPORT char *strtok(char *, const char *);
IMPORT W *wcspbrk(const W *, const W *);
IMPORT int strcmp(const char *, const char *);
IMPORT char *_itoa(int, char *, int);
IMPORT size_t mbstowcs(W *, const char *, size_t);
IMPORT double hypot(double, double), expm1(double), log1p(double), erf(double), rint(double);
IMPORT int fopen_s(void **, const char *, const char *);
IMPORT size_t fwrite(const void *, size_t, size_t, void *);
IMPORT int fflush(void *), fclose(void *), _fileno(void *), remove(const char *);
IMPORT long _filelength(int);
IMPORT int _chsize_s(int, long long);
int _fltused = 1;
#define CALL(o, n, ...) ((U(*)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])

static int near(double a, double b) { double d = a - b; return d < 1e-12 && d > -1e-12; }
IMPORT H CreateFileW(const W *, U, U, void *, U, U, H);
IMPORT int CloseHandle(H), GetFileInformationByHandle(H, U *);
IMPORT U NtQueryVolumeInformationFile(H, uint64_t *, void *, U, U), NtQueryInformationFile(H, uint64_t *, void *, U, U);
IMPORT void *VirtualAlloc(void *, uint64_t, U, U);
IMPORT int VirtualFree(void *, uint64_t, U);
IMPORT U GetLastError(void);
// A place that is taken is not a lack of memory.
static U occupied(void) {
    char *p = VirtualAlloc(NULL, 0x20000, 0x3000, 4);
    if (!p || VirtualAlloc(p + 0x5000, 0x1000, 0x3000, 4) || GetLastError() != 487) return 70;
    return VirtualFree(p, 0, 0x8000) && VirtualAlloc(p, 0x1000, 0x3000, 4) == p && VirtualFree(p, 0, 0x8000) ? 0 : 71;
}
// Programs import the task dialogs by number as well.
IMPORT H LoadLibraryW(const W *);
IMPORT void *GetProcAddress(H, const char *);
static U ordinals(void) {
    H m = LoadLibraryW(L"comctl32.dll");
    const char *names[] = {"TaskDialog", "TaskDialogIndirect"};
    for (uintptr_t i = 0; i < 2; ++i) {
        void *named = m ? GetProcAddress(m, names[i]) : NULL;
        if (!named || GetProcAddress(m, (const char *)(344 + i)) != named) return 72;
    }
    return 0;
}
static U volume(void) {
    U data[16] = {0}, info[13];
    uint64_t io[2];
    H f = CreateFileW(L"C:\\Windows\\System32\\kernel32.dll", 0x80000000u, 1, NULL, 3, 0, 0);
    if (f == UINTPTR_MAX || !GetFileInformationByHandle(f, info)) return 60;
    if (NtQueryVolumeInformationFile(f, io, data, sizeof data, 1) || data[2] != info[7]) return 61;
    if (NtQueryVolumeInformationFile(f, io, data, 8, 4) || data[0] != 7 || io[1] != 8) return 62;
    uint64_t size[3];
    if (NtQueryVolumeInformationFile(f, io, size, sizeof size, 3) || !size[0] || size[1] > size[0]) return 63;
    if (NtQueryVolumeInformationFile(f, io, data, 16, 5) != 0x80000005u || data[2] != 8) return 64;
    if (NtQueryVolumeInformationFile(f, io, data, 4, 1) != 0xc0000004u) return 65;
    // Node.js asks for all at once and takes a name that is cut off as success.
    U all[80], cut[27];
    all[79] = cut[26] = 0x55aa;
    if (NtQueryInformationFile(f, io, all, 316, 18) || all[8] != info[0] || all[12] != info[9] || all[13] != info[8] ||
        all[14] != info[10] || all[15] >> 8 || all[16] != info[12] || all[24] != 60 || io[1] != 160 ||
        *(W *)(all + 25) != '\\' || all[79] != 0x55aa) return 67;
    if (NtQueryInformationFile(f, io, cut, 104, 18) != 0x80000005u || cut[24] != 60 || cut[26] != 0x55aa) return 68;
    if (NtQueryInformationFile(f, io, all, 103, 18) != 0xc0000004u || NtQueryInformationFile(f, io, all, 40, 4) ||
        all[8] != info[0] || NtQueryInformationFile(f, io, all, 24, 5) || all[2] != info[9]) return 69;
    CloseHandle(f);
    if (NtQueryInformationFile(f, io, all, 316, 18) >> 30 != 3) return 74;
    f = CreateFileW(L"C:\\Windows", 0x80, 7, NULL, 3, 0x2000000, 0);
    if (f == UINTPTR_MAX || NtQueryInformationFile(f, io, all, 316, 18) || !(all[8] & 16) || all[15] >> 8 != 1) return 75;
    CloseHandle(f);
    return NtQueryVolumeInformationFile(f, io, data, sizeof data, 1) >> 30 == 3 ? 0 : 66;
}
static U runtime(void) {
    char text[] = "one, two;three", number[36];
    W wide[8];
    if (*strpbrk(text, ";,") != ',' || strpbrk(text, "!")) return 10;
    if (*wcspbrk(L"key=value", L"=:") != '=') return 11;
    if (strcmp(strtok(text, ", ;"), "one") || strcmp(strtok(NULL, ", ;"), "two") ||
        strcmp(strtok(NULL, ", ;"), "three") || strtok(NULL, ", ;")) return 12;
    if (strcmp(_itoa(-42, number, 10), "-42") || strcmp(_itoa(255, number, 16), "ff")) return 13;
    if (mbstowcs(wide, "abc", 8) != 3 || wide[2] != 'c' || wide[3]) return 14;
    if (!near(hypot(3, 4), 5) || !near(expm1(1), 1.718281828459045) || !near(log1p(1), 0.6931471805599453) ||
        !near(erf(1), 0.8427007929497149) || rint(2.5) != 2) return 15;
    void *f = NULL;
    static const char name[] = "C:\\Windows\\Temp\\wxe-desktop64.tmp";
    if (fopen_s(&f, name, "wb") || !f) return 16;
    int bad = fwrite("0123456789", 1, 10, f) != 10 || fflush(f) || _filelength(_fileno(f)) != 10 ||
              _chsize_s(_fileno(f), 4) || _filelength(_fileno(f)) != 4;
    if (fclose(f) || remove(name) || bad) return 17;
    return 0;
}

typedef struct { U a; W b, c; uint8_t d[8]; } Guid;
static const Guid locator_class = {0x4590f811, 0x1d3a, 0x11d0, {0x89, 0x1f, 0, 0xaa, 0, 0x4b, 0x2e, 0x24}};
static const Guid locator_id = {0xdc12a687, 0x737f, 0x11cf, {0x88, 0x4d, 0, 0xaa, 0, 0x4b, 0x2e, 0x24}};
typedef struct { W type, pad[3]; union { W *text; int number; }; void *more; } Variant;
static U connect(void *locator, const W *name, void **out) {
    W *s = SysAllocString(name);
    U hr = CALL(locator, 3, W *, W *, W *, W *, int, W *, void *, void **)(locator, s, NULL, NULL, NULL, 0, NULL, NULL, out);
    SysFreeString(s);
    return hr;
}
static U query(void *services, const W *text, void **out) {
    W *language = SysAllocString(L"WQL"), *s = SysAllocString(text);
    U hr = CALL(services, 20, W *, W *, int, void *, void **)(services, language, s, 0x30, NULL, out);
    SysFreeString(language);
    SysFreeString(s);
    return hr;
}
static U management(void) {
    void *locator = NULL, *services = NULL, *drivers = NULL, *rows = NULL, *row = NULL;
    U got = 0;
    if (CoInitializeEx(NULL, 0)) return 20;
    if (CoCreateInstance(&locator_class, NULL, 1, &locator_id, &locator) || !locator) return 21;
    if (connect(locator, L"ROOT\\CIMV2", &services) || !services) return 22;
    if (CoSetProxyBlanket(services, 10, 0, NULL, 3, 3, NULL, 0)) return 23;
    if (query(services, L"SELECT Name FROM Win32_Processor", &rows) || !rows) return 24;
    if (CALL(rows, 4, int, U, void **, U *)(rows, -1, 1, &row, &got) || got != 1 || !row) return 25;
    Variant v = {0};
    if (CALL(row, 4, const W *, int, Variant *, int *, int *)(row, L"Name", 0, &v, NULL, NULL) || v.type != 8 || !v.text ||
        !*v.text) return 26;
    SysFreeString(v.text);
    CALL(row, 2)(row);
    row = NULL;
    if (CALL(rows, 4, int, U, void **, U *)(rows, -1, 1, &row, &got) != 1 || got) return 27; // WBEM_S_FALSE at the end
    CALL(rows, 2)(rows);
    // Unity reads the maker of the graphics card from here without a check.
    if (query(services, L"SELECT * FROM Win32_VideoController", &rows) || !rows) return 34;
    if (CALL(rows, 4, int, U, void **, U *)(rows, -1, 1, &row, &got) || got != 1 || !row) return 35;
    v = (Variant){0};
    if (CALL(row, 4, const W *, int, Variant *, int *, int *)(row, L"PNPDeviceID", 0, &v, NULL, NULL) || v.type != 8 ||
        !v.text) return 36;
    static const W place[] = L"PCI\\VEN_";
    for (U i = 0; place[i]; ++i) if (v.text[i] != place[i]) return 37;
    SysFreeString(v.text);
    CALL(row, 2)(row);
    CALL(rows, 2)(rows);
    row = rows = NULL;
    // The namespace of the drivers has the firmware tables and nothing else.
    if (connect(locator, L"ROOT\\WMI", &drivers) || !drivers) return 28;
    if (query(drivers, L"SELECT * FROM MSSMBios_RawSMBiosTables", &rows) || !rows) return 31;
    if (CALL(rows, 4, int, U, void **, U *)(rows, -1, 1, &row, &got) || got != 1 || !row) return 32;
    v = (Variant){0};
    if (CALL(row, 4, const W *, int, Variant *, int *, int *)(row, L"SMBiosData", 0, &v, NULL, NULL) || v.type != 0x2011) return 33;
    CALL(row, 2)(row);
    row = NULL;
    CALL(rows, 2)(rows);
    rows = NULL;
    if (!query(drivers, L"SELECT * FROM Win32_Processor", &rows)) {
        got = 1;
        if (rows && !CALL(rows, 4, int, U, void **, U *)(rows, -1, 1, &row, &got)) return 29;
        if (rows) CALL(rows, 2)(rows);
    }
    void *none = NULL;
    if (connect(locator, L"ROOT\\NoSuchNamespace", &none) != 0x8004100eu || none) return 30;
    CALL(drivers, 2)(drivers);
    CALL(services, 2)(services);
    CALL(locator, 2)(locator);
    return 0;
}

#pragma pack(push, 1)
typedef struct { int id; const W *text; } Choice;
typedef struct {
    U size; H parent, instance; U flags, common; const W *title, *icon, *heading, *content; U buttons; const Choice *button;
    int first; U radios; const Choice *radio; int first_radio; const W *check, *expanded, *more, *less, *footer_icon, *footer;
    U (*callback)(H, U, H, H, H); H data; U width;
} Config;
#pragma pack(pop)
static U seen, vetoed;
static H window;
static U notify(H h, U what, H w, H l, H data) {
    (void)l;
    if (data != 0x1234) seen |= 0x80000000u;
    if (what < 31) seen |= 1u << what;
    if (!what) { // created: choose, tick and press like a user
        window = h;
        PostMessageW(h, 0x400 + 110, 31, 0);
        PostMessageW(h, 0x400 + 113, 1, 0);
        PostMessageW(h, 0x400 + 102, 21, 0);
        PostMessageW(h, 0x400 + 102, 22, 0);
    }
    if (what == 2 && w == 21) return vetoed = 1; // S_FALSE keeps the dialog open
    return 0;
}
static U dialog(void) {
    static const Choice buttons[] = {{21, L"Stay"}, {22, L"Go"}}, radios[] = {{30, L"First"}, {31, L"Second"}};
    Config c = {.size = sizeof c, .title = L"WXE task dialog", .heading = L"Heading", .icon = (const W *)0xfffd,
                .content = L"Text with <a href=\"x\">a link</a>.", .buttons = 2, .button = buttons, .radios = 2, .radio = radios,
                .check = L"Remember", .footer = L"Footer", .callback = notify, .data = 0x1234};
    int pressed = 0, radio = 0, checked = 0;
    U size = c.size;
    c.size = 1;
    if (TaskDialogIndirect(&c, &pressed, &radio, &checked) != 0x80070057u) return 40;
    c.size = size;
    if (TaskDialogIndirect(&c, &pressed, &radio, &checked)) return 41;
    if (pressed != 22 || !vetoed) return 42;
    if (radio != 31) return 43;
    if (checked != 1) return 44;
    // created, clicked, destroyed, radio, constructed, check box
    if ((seen & 0x800001e5u) != 0x1e5u) return 45;
    return IsWindow(window) ? 46 : 0;
}
typedef struct { U size, style; H (*proc)(H, U, H, H); int extra[2]; H instance, icon, cursor, back; const W *menu, *name; H small; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; } Message;
IMPORT W RegisterClassExW(const Class *);
IMPORT H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
IMPORT H DefWindowProcW(H, U, H, H);
IMPORT int DestroyWindow(H), ShowWindow(H, int), GetClientRect(H, int *), PeekMessageW(Message *, H, U, U, U);
IMPORT H DispatchMessageW(const Message *);
IMPORT H CreateMenu(void), CreatePopupMenu(void), GetMenu(H), GetSubMenu(H, int);
IMPORT int AppendMenuW(H, U, H, const W *), SetMenu(H, H), IsMenu(H);
IMPORT H CreateDialogIndirectParamW(H, const void *, H, intptr_t (*)(H, U, H, H), H);
IMPORT int MapDialogRect(H, int *);
IMPORT void Sleep(U);
static H opened, bar, popup;
static U told;
static H menu_proc(H h, U m, H w, H l) {
    if (m == 1) opened = GetMenu(h); // already there in WM_CREATE
    if (m == 0x116 && w == bar) told |= 1;
    if (m == 0x117 && w == popup && !(l & 0xffff)) told |= 2;
    return DefWindowProcW(h, m, w, l);
}
static void pump(U ms) {
    Message m;
    for (U start = GetTickCount(); GetTickCount() - start < ms; Sleep(1))
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
static intptr_t dialog_message(H h, U m, H w, H l) { return (void)h, (void)w, (void)l, m == 0x110; }
static U menus(void) {
    Class c = {.size = sizeof c, .proc = menu_proc, .name = L"WxeMenuProbe"};
    if (!RegisterClassExW(&c)) return 50;
    bar = CreateMenu();
    popup = CreatePopupMenu();
    if (!AppendMenuW(popup, 0, 100, L"&Open\tCtrl+O") || !AppendMenuW(popup, 0x800, 0, NULL) ||
        !AppendMenuW(popup, 9, 101, L"Gr\u00f6\u00dfe && more") || !AppendMenuW(bar, 0x10, popup, L"&File")) return 51;
    H h = CreateWindowExW(0, c.name, L"Menu probe", 0x00cf0000, 40, 60, 400, 300, 0, bar, 0, NULL);
    if (!h || opened != bar || GetMenu(h) != bar || GetSubMenu(bar, 0) != popup) return 52;
    ShowWindow(h, 5);
    pump(600);
    if (told != 3) return 53;
    if (!SetMenu(h, 0) || GetMenu(h) || !IsMenu(bar) || !SetMenu(h, bar)) return 54;
    pump(300);
    if (!DestroyWindow(h) || IsMenu(bar) || IsMenu(popup)) return 55; // the window owns its menu
    // A dialog with a caption but without WS_POPUP: the template is the client.
    static const struct { U style, extended; W count; short x, y, w, h; W menu, class, title; } __attribute__((packed, aligned(4)))
        shape = {.style = 0x00c80080, .x = 10, .y = 10, .w = 200, .h = 80};
    H d = CreateDialogIndirectParamW(0, &shape, 0, dialog_message, 0);
    int client[4], units[4] = {0, 0, 200, 80};
    if (!d || !GetClientRect(d, client) || !MapDialogRect(d, units)) return 56;
    if (client[2] != units[2] || client[3] != units[3]) return 57;
    return DestroyWindow(d) ? 0 : 58;
}
void mainCRTStartup(void) {
    U bad = runtime();
    if (!bad) bad = volume();
    if (!bad) bad = occupied();
    if (!bad) bad = ordinals();
    if (!bad) bad = management();
    if (!bad) bad = dialog();
    if (!bad) bad = menus();
    ExitProcess(bad);
}
