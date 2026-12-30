// SPDX-License-Identifier: MIT
// German layout. After MENUKEY ready send F10, Alt, Alt+X twice in that order,
// then AltGr+Q, F10 twice, Alt+X, Enter, R and Q. Separate chords by at least 600 ms.
// Result bits 0..6 identify the first seven chords. Bit 7 checks popup, 8 and 9 split F10.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U size, style; void *proc; int extra, window; H instance, icon, cursor, back; const W *menu, *name; H small; } Class;
typedef struct { H window; U message; H w, l; U time; int x, y; U extra; } Message;
#define I __declspec(dllimport) __stdcall
I void ExitProcess(U);
I H GetStdHandle(U);
I int WriteFile(H, const char *, U, U *, void *);
I H GetModuleHandleW(const W *);
I unsigned short RegisterClassExW(const Class *);
I H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
I H DefWindowProcW(H, U, H, H);
I int DestroyWindow(H);
I int GetMessageW(Message *, H, U, U);
I int TranslateMessage(const Message *);
I H DispatchMessageW(const Message *);
I H SetTimer(H, H, U, void *);
I H CreateMenu(void);
I H CreatePopupMenu(void);
I int AppendMenuW(H, U, H, const W *);
I int SetMenu(H, H);
I H GetMenu(H);
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)
enum { DOWN = 0x100, UP, CHAR, SYSDOWN = 0x104, SYSUP, SYSCHAR,
       COMMAND = 0x111, SYSCOMMAND, TIMER, CTRL = 17, ALT = 18, F10 = 0x79, KEYMENU = 0xf100 };
static U step, pos, menus, errors, commands;
static const char *const labels[] = {
    "MENUKEY F10\n", "MENUKEY ALT\n", "MENUKEY ALT-X\n", "MENUKEY consumed F10\n",
    "MENUKEY consumed ALT\n", "MENUKEY consumed ALT-X\n", "MENUKEY ALTGR\n",
    "MENUKEY consumed release\n", "MENUKEY consumed press\n"
};
static void say(const char *text) {
    U n = 0, written;
    while (text[n]) ++n;
    CHECK(WriteFile(GetStdHandle((U)-11), text, n, &written, 0) && written == n);
}

typedef struct { U message, key; } Key;
static const Key f10[] = {{SYSDOWN,F10}, {SYSUP,F10}, {0,0}};
static const Key alt[] = {{SYSDOWN,ALT}, {SYSUP,ALT}, {0,0}};
static const Key chord[] = {{SYSDOWN,ALT}, {SYSDOWN,'X'}, {SYSCHAR,'x'}, {SYSUP,'X'}, {UP,ALT}, {0,0}};
static const Key altgr[] = {{DOWN,CTRL}, {DOWN,ALT}, {DOWN,'Q'}, {CHAR,'@'}, {UP,'Q'}, {UP,CTRL}, {UP,ALT}, {0,0}};
static const Key *const strokes[] = {f10, alt, chord, f10, alt, chord, altgr, f10, f10};

static H __stdcall proc(H h, U msg, H w, H l) {
    if (msg == SYSCOMMAND && (w & 0xfff0) == KEYMENU) {
        ++menus;
        if (step < 9) {
            // A handled SC_KEYMENU must not open the menu. F10 and Alt
            // trigger on release, the mnemonic on its translated character.
            if (step >= 3 || l != (step == 2 ? 'x' : 0) || pos != (step == 2 ? 3u : 2u))
                errors |= 1u << (step >= 7 ? step + 1 : step);
            return 0;
        }
        if (l != 'x' || menus != 1) errors |= 128;
        say("MENUKEY popup\n");
        return DefWindowProcW(h, msg, w, l);
    }
    if (msg == COMMAND) {
        if (step != 9 || menus != 1 || w != 77 || l || ++commands != 1) errors |= 128;
        say("MENUKEY command\n");
        return 0;
    }
    if (msg >= DOWN && msg <= SYSCHAR && step < 9) {
        const Key *expected = strokes[step];
        CHECK(expected[pos].message == msg && expected[pos].key == w);
        ++pos;
        int consume = (step >= 3 && step < 6) || (step == 7 && msg == SYSUP) ||
                      (step == 8 && msg == SYSDOWN);
        H result = consume ? 0 : DefWindowProcW(h, msg, w, l);
        if (!expected[pos].message) {
            if (menus != (step < 3)) errors |= 1u << (step >= 7 ? step + 1 : step);
            say(labels[step]);
            ++step;
            pos = menus = 0;
        }
        return result;
    }
    return DefWindowProcW(h, msg, w, l);
}

void mainCRTStartup(void) {
    Class cls = {.size = sizeof(Class), .proc = proc, .instance = GetModuleHandleW(0),
                 .back = 6, .name = L"MenuKeys"};
    CHECK(RegisterClassExW(&cls));
    H h = CreateWindowExW(0, cls.name, L"Menu keys", 0x10cf0000, 100, 100, 400, 240, 0, 0, cls.instance, 0);
    H bar = CreateMenu(), sub = CreatePopupMenu();
    CHECK(h && bar && sub && AppendMenuW(sub, 0, 77, L"First") && AppendMenuW(sub, 0, 78, L"Second"));
    CHECK(AppendMenuW(bar, 0x10, sub, L"&X menu") && SetMenu(h, bar) && GetMenu(h) == bar);
    CHECK(SetTimer(h, 1, 60000, 0));
    say("MENUKEY ready\n");
    int removed = 0;
    Message m;
    for (;;) {
        CHECK(GetMessageW(&m, 0, 0, 0) > 0);
        CHECK(m.message != TIMER || m.window != h || m.w != 1);
        if (m.window == h && m.message == UP && m.w == 13 && !step && !pos) continue;
        if (m.window == h && step == 9 && m.message == DOWN) {
            if (m.w == 'Q') break;
            if (m.w == 'R') {
                CHECK(SetMenu(h, 0) && !GetMenu(h));
                removed = 1;
                say("MENUKEY removed\n");
            }
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    CHECK(removed);
    if (menus != 1 || commands != 1) errors |= 128;
    CHECK(DestroyWindow(h));
    say("MENUKEY done\n");
    ExitProcess(errors);
}
