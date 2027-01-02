// SPDX-License-Identifier: MIT
// Controls that are created in a message-only window and move to a visible
// page later, the way Windows Forms parks them. Both the control classes
// themselves and classes derived from them. The exit code is the failed line.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
typedef intptr_t(__stdcall *Proc)(H, U, uintptr_t, intptr_t);
typedef struct { U size, style; Proc proc; int extra, window_extra; H instance, icon, cursor, brush; const W *menu, *name; H small; } Class;
typedef struct { int left, top, right, bottom; } Rect;
API void ExitProcess(U);
API H GetModuleHandleW(const W *);
API uint16_t RegisterClassExW(const Class *);
API int GetClassInfoExW(H, const W *, Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API int IsWindow(H);
API int IsWindowVisible(H);
API int IsChild(H, H);
API H SetParent(H, H);
API H GetParent(H);
API int GetWindowRect(H, Rect *);
API intptr_t SendMessageW(H, U, uintptr_t, intptr_t);
API intptr_t CallWindowProcW(Proc, H, U, uintptr_t, intptr_t);
API intptr_t DefWindowProcW(H, U, uintptr_t, intptr_t);
enum { WM_GETTEXT = 13, CB_ADDSTRING = 0x143, CB_GETCURSEL = 0x147, CB_SETCURSEL = 0x14e, CB_GETCOUNT = 0x146, CONTROLS = 3 };
enum { WS_CHILD = 0x40000000, WS_VISIBLE = 0x10000000, CBS_DROPDOWNLIST = 3 };
#define WS_POPUP 0x80000000u
#define MESSAGE_ONLY ((H)-3)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static const W *const names[CONTROLS] = {L"COMBOBOX", L"BUTTON", L"EDIT"};
static const W *const derived[CONTROLS] = {L"Parked.COMBOBOX", L"Parked.BUTTON", L"Parked.EDIT"};
static Proc base[CONTROLS];
static intptr_t __stdcall combo(H h, U m, uintptr_t w, intptr_t l) { return CallWindowProcW(base[0], h, m, w, l); }
static intptr_t __stdcall button(H h, U m, uintptr_t w, intptr_t l) { return CallWindowProcW(base[1], h, m, w, l); }
static intptr_t __stdcall edit(H h, U m, uintptr_t w, intptr_t l) { return CallWindowProcW(base[2], h, m, w, l); }

// The control keeps its handle, its content and its place inside the page.
static void check_on_page(H control, int kind, H page) {
    Rect at, outer;
    W text[16] = {0};
    CHECK(IsWindow(control) && GetParent(control) == page && IsChild(page, control));
    CHECK(IsWindowVisible(control));
    CHECK(GetWindowRect(control, &at) && GetWindowRect(page, &outer));
    CHECK(at.left - outer.left == 12 && at.top - outer.top == 20 + 40 * kind);
    if (kind == 0) {
        CHECK(SendMessageW(control, CB_GETCOUNT, 0, 0) == 2);
        CHECK(SendMessageW(control, CB_GETCURSEL, 0, 0) == 1);
    } else {
        CHECK(SendMessageW(control, WM_GETTEXT, 16, (intptr_t)text) == 4 && text[0] == 'T' && text[3] == 't');
    }
}

static void run(H self, const W *const *classes) {
    H parking = CreateWindowExW(0, L"Parking", L"", 0, 0, 0, 0, 0, MESSAGE_ONLY, 0, self, NULL);
    CHECK(parking);
    H root = CreateWindowExW(0, L"Parking", L"", WS_POPUP | WS_VISIBLE, 40, 40, 300, 200, 0, 0, self, NULL);
    CHECK(root);
    H page = CreateWindowExW(0, L"Parking", L"", WS_CHILD | WS_VISIBLE, 10, 10, 260, 170, root, 0, self, NULL);
    CHECK(page);
    H control[CONTROLS];
    for (int i = 0; i < CONTROLS; i++) {
        control[i] = CreateWindowExW(0, classes[i], i ? L"Text" : L"", WS_CHILD | WS_VISIBLE | (i ? 0 : CBS_DROPDOWNLIST),
                                     12, 20 + 40 * i, 120, i ? 24 : 120, parking, 0, self, NULL);
        CHECK(control[i] && GetParent(control[i]) == parking);
    }
    CHECK(SendMessageW(control[0], CB_ADDSTRING, 0, (intptr_t)L"One") == 0);
    CHECK(SendMessageW(control[0], CB_ADDSTRING, 0, (intptr_t)L"Two") == 1);
    CHECK(SendMessageW(control[0], CB_SETCURSEL, 1, 0) == 1);
    // All of them at the same time, then back to the parking window and again.
    for (int round = 0; round < 2; round++) {
        for (int i = 0; i < CONTROLS; i++) CHECK(SetParent(control[i], page) == parking);
        for (int i = 0; i < CONTROLS; i++) check_on_page(control[i], i, page);
        for (int i = 0; !round && i < CONTROLS; i++) {
            CHECK(SetParent(control[i], parking) == page);
            CHECK(GetParent(control[i]) == parking);
        }
    }
    // They end with their new parent, and the parking window stays.
    CHECK(DestroyWindow(root));
    for (int i = 0; i < CONTROLS; i++) CHECK(!IsWindow(control[i]));
    CHECK(IsWindow(parking) && DestroyWindow(parking));
}

void mainCRTStartup(void) {
    H self = GetModuleHandleW(NULL);
    Class c = {.size = sizeof(Class), .proc = DefWindowProcW, .instance = self, .name = L"Parking"};
    CHECK(RegisterClassExW(&c));
    const Proc procs[CONTROLS] = {combo, button, edit};
    for (int i = 0; i < CONTROLS; i++) {
        Class d = {.size = sizeof(Class)};
        CHECK(GetClassInfoExW(0, names[i], &d));
        base[i] = d.proc;
        d.size = sizeof(Class), d.proc = procs[i], d.instance = self, d.name = derived[i];
        CHECK(RegisterClassExW(&d));
    }
    run(self, derived);
    run(self, names);
    ExitProcess(0);
}
