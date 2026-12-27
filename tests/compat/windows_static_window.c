// SPDX-License-Identifier: MIT
// A program uses a STATIC window without a parent as the receiver of its
// messages, with a window procedure of its own. Another thread closes it.
// The exit code names the line of the first failed check.
typedef unsigned U;
typedef unsigned long long U64;
#ifdef _M_IX86
typedef unsigned P;
#define STD __stdcall
#define SetWindowLongPtrA SetWindowLongA
#define GetWindowLongPtrA GetWindowLongA
#else
typedef unsigned long long P;
#define STD
#endif
#define API __declspec(dllimport)
typedef struct { P window; U message; P w, l; U time; int x, y; U more[2]; } Msg;
API P STD CreateWindowExA(U, const char *, const char *, U, int, int, int, int, P, P, P, void *);
API P STD SetWindowLongPtrA(P, int, P);
API P STD GetWindowLongPtrA(P, int);
API int STD GetMessageA(Msg *, P, U, U);
API int STD PostMessageA(P, U, P, P);
API int STD IsWindow(P);
API P STD DispatchMessageA(const Msg *);
API P STD DefWindowProcA(P, U, P, P);
API void STD PostQuitMessage(int);
API int STD ToUnicode(U, U, const unsigned char *, unsigned short *, int, U);
API U STD MapVirtualKeyA(U, U);
API P STD CreateThread(void *, P, U (STD *)(void *), void *, U, U *);
API U STD WaitForSingleObject(P, U);
API int STD GetExitCodeThread(P, U *);
API void STD Sleep(U);
API __declspec(noreturn) void STD ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
API int STD GetClassNameA(P, char *, int);
API P STD SendMessageA(P, U, P, P);
static volatile P window;
static volatile int closes, destroys;
static P STD procedure(P h, U message, P w, P l) {
    if (message == 0x10) ++closes;
    if (message != 2) return DefWindowProcA(h, message, w, l);
    ++destroys;
    PostQuitMessage(7);
    return 0;
}
static U STD receive(void *parent) {
    P h = CreateWindowExA(0, "STATIC", "receiver", 0, 0, 0, 0, 0, (P)parent, 0, 0, 0);
    CHECK(h);
    char name[16];
    CHECK(GetClassNameA(h, name, 16) == 6 && name[0] == 'S' && name[5] == 'c');
    CHECK(!SendMessageA(h, 0x172, 0, 0x55) && SendMessageA(h, 0x173, 0, 0) == 0x55); // STM_SETIMAGE, STM_GETIMAGE
    CHECK(SetWindowLongPtrA(h, -4, (P)procedure));
    CHECK(GetWindowLongPtrA(h, -4) == (P)procedure);
    SetWindowLongPtrA(h, -21, 0x1234);
    CHECK(GetWindowLongPtrA(h, -21) == 0x1234);
    window = h;
    Msg m;
    while (GetMessageA(&m, 0, 0, 0)) DispatchMessageA(&m);
    CHECK(m.message == 0x12 && m.w == 7 && closes == destroys && !IsWindow(h));
    return 5;
}
void __cdecl mainCRTStartup(void) {
    for (int only_messages = 0; only_messages < 2; ++only_messages) {
        window = 0;
        P thread = CreateThread(0, 0, receive, only_messages ? (void *)(P)-3 : 0, 0, 0);
        for (int i = 0; i < 500 && !window; ++i) Sleep(10);
        CHECK(window && PostMessageA(window, 0x10, 0, 0));
        CHECK(!WaitForSingleObject(thread, 5000));
        U code = 0;
        CHECK(GetExitCodeThread(thread, &code) && code == 5 && closes == only_messages + 1);
    }
    // The character of a key with and without Ctrl, as toolkits look up shortcuts.
    static unsigned char keys[256];
    unsigned short text[4] = {0};
    CHECK((MapVirtualKeyA('O', 2) & 0xffff) == 'O');
    CHECK(ToUnicode('O', MapVirtualKeyA('O', 0), keys, text, 4, 0) == 1 && text[0] == 'o');
    keys[0x11] = keys[0xa2] = 0x80;
    CHECK(ToUnicode('O', MapVirtualKeyA('O', 0), keys, text, 4, 0) == 1 && text[0] == 15);
    ExitProcess(0);
}
